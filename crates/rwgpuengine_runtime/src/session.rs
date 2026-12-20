//! A session: one project + one scene + an optional input script, stepped
//! frame by frame. Every command is a pure function of (files, script, seed,
//! frame): `shot --frame 300` simply replays 300 steps.

mod journal;

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::Diagnostic;
use rwgpuengine_core::hash;
use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits::TAPS_PER_STEP;
use rwgpuengine_core::text::did_you_mean;
use rwgpuengine_data::{
    CameraMove, InputDef, InputKind, PlaytestDef, ProjectDef, SceneDef, SceneLoader, Vfs, load_playtest, load_project,
};
use rwgpuengine_render::camera::Bound;
use rwgpuengine_render::{
    Camera, Frame, FrameReport, Painter, Projected, Projector, RenderList, View, build_report, list, pick, project,
    render,
};
use rwgpuengine_sim::{ActionSet, EventKind, Game, InputFrame, Tap, World, dump};

/// What to load.
#[derive(Clone, Debug, Default)]
pub struct SessionConfig {
    /// Scene path; defaults to the playtest's scene, then main_scene.
    pub scene: Option<String>,
    /// Playtest whose `[[input]]` drives the session.
    pub script: Option<String>,
    /// Seed override (beats playtest, scene and project seeds).
    pub seed: Option<u64>,
}

/// Input from a live player (web, windowed player), merged with the script.
#[derive(Clone, Debug, Default)]
pub struct LiveInput {
    pub pressed: ActionSet,
    pub down: ActionSet,
    pub taps: Vec<(f32, f32)>,
    /// Screen points held down this step (touch or mouse held still on an on-screen control).
    pub held_taps: Vec<(f32, f32)>,
}

/// Scripted input, indexed by frame.
#[derive(Clone, Debug, Default)]
pub struct Script {
    inputs: Vec<InputDef>,
}

impl Script {
    pub fn new(inputs: Vec<InputDef>) -> Script {
        Script { inputs }
    }

    /// Camera moves for the step taken at `frame`, in file order.
    pub fn camera_at(&self, frame: u64) -> impl Iterator<Item = &CameraMove> {
        self.inputs.iter().filter(move |i| i.frame == frame).filter_map(|i| match &i.kind {
            InputKind::Camera(m) => Some(m),
            _ => None,
        })
    }

    /// Scripted input for the step taken at `frame`.
    pub fn at(&self, frame: u64) -> LiveInput {
        self.at_with_cells(frame, |_| None)
    }

    /// Cell taps need the session's camera and visible pixels. Resolve at
    /// most the same number of inputs that simulation will accept.
    fn at_with_cells(&self, frame: u64, mut point: impl FnMut([i32; 2]) -> Option<(f32, f32)>) -> LiveInput {
        let mut out = LiveInput::default();
        for i in &self.inputs {
            match i.kind {
                InputKind::Press(a) if i.frame == frame => {
                    out.pressed.insert(a);
                    out.down.insert(a);
                }
                InputKind::Hold(a, n) if frame >= i.frame && frame < i.frame + n => {
                    if frame == i.frame {
                        out.pressed.insert(a);
                    }
                    out.down.insert(a);
                }
                InputKind::TapCell(cell) if i.frame == frame => {
                    if out.taps.len() >= TAPS_PER_STEP.get() {
                        out.taps.push((0.0, 0.0));
                    } else if let Some(pixel) = point(cell) {
                        out.taps.push(pixel);
                    }
                }
                InputKind::Tap(x, y) if i.frame == frame => out.taps.push((x, y)),
                InputKind::HoldTap(x, y, n) if frame >= i.frame && frame < i.frame + n => {
                    out.held_taps.push((x, y));
                }
                InputKind::HoldTap(x, y, n) if frame == i.frame + n => {
                    out.taps.push((x, y));
                }
                _ => {}
            }
        }
        out
    }
}

pub struct Session {
    pub project: ProjectDef,
    pub scene: SceneDef,
    pub playtest: Option<PlaytestDef>,
    pub world: World,
    pub view: View,
    /// Where the picture is taken from. It is part of the session's state:
    /// moves arrive as input ([`Session::move_camera`], a playtest's
    /// `[[input]] camera`) and are replayed with it, because what a tap hits
    /// depends on the camera. It is not part of the world, so not of the
    /// state hash either; `inspect` and `run` report it next to that.
    pub camera: Camera,
    /// Where the camera's center may go, fixed when the session starts: the
    /// ground's cells (ADR 0030). Every move keeps the center inside it.
    pub camera_bound: Bound,
    /// Warnings found while loading (the session still runs).
    pub warnings: Vec<Diagnostic>,
    /// Parts turned in every picture (`rwgpu shot --pose`, ADR 0036). Not
    /// part of the world: a view of its models.
    pub pose: Option<rwgpuengine_render::model::Pose>,
    script: Script,
    journal: journal::Journal,
    input_error: Option<Diagnostic>,
    /// The game's code: its systems, of which the scene names those that run.
    game: Game,
    /// Persistent streaming chunk cache for a scene's `[district]` (ADR 0039).
    #[cfg(any(feature = "district", feature = "city-builder"))]
    stream: std::cell::RefCell<rwgpuengine_render::DistrictStream>,
    /// Manual look-around turn offset (degrees) from player gestures; swings
    /// back toward 0 when a followed actor moves (`Step::follow_camera`).
    camera_look_offset: f32,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").field("scene", &self.scene.path).field("frame", &self.world.frame).finish()
    }
}

impl Session {
    /// Load project, optional playtest and scene. On failure, returns every
    /// diagnostic (errors and warnings).
    pub fn load(vfs: &Vfs, cfg: &SessionConfig, mut game: Game) -> Result<Session, Vec<Diagnostic>> {
        let (project, mut diags) = load_project(vfs);
        let Some(project) = project else {
            return Err(diags);
        };

        let playtest = match &cfg.script {
            None => None,
            Some(path) if !vfs.contains(path) => {
                diags.push(
                    Diagnostic::new(&codes::FILE_NOT_FOUND, format!("input script `{path}` not found"))
                        .maybe_hint(did_you_mean(path, vfs.paths_under("tests", ".toml"))),
                );
                return Err(diags);
            }
            Some(path) => {
                let (def, d) = load_playtest(vfs, path);
                diags.extend(d);
                match def {
                    Some(def) => Some(def),
                    None => return Err(diags),
                }
            }
        };

        let scene_path = cfg
            .scene
            .clone()
            .or_else(|| playtest.as_ref().and_then(|p| p.scene.clone()))
            .unwrap_or_else(|| project.main_scene.clone());
        if !vfs.contains(&scene_path) {
            let mut d = Diagnostic::new(&codes::UNKNOWN_SCENE, format!("scene `{scene_path}` not found"))
                .maybe_hint(did_you_mean(&scene_path, vfs.paths_under("scenes", ".toml")));
            if let Some(p) = playtest.as_ref().filter(|p| p.scene.as_deref() == Some(scene_path.as_str())) {
                d = d.at(&p.src, p.scene_span);
            }
            diags.push(d);
            return Err(diags);
        }
        let mut loader = SceneLoader::new(vfs);
        let scene = loader.load_scene(&scene_path);
        let Some(mut scene) = scene else {
            diags.extend(loader.diags);
            return Err(diags);
        };
        diags.extend(std::mem::take(&mut loader.diags));
        let outside = rwgpuengine_data::in_template(vfs, &project, &scene);
        if !outside.is_empty() {
            diags.extend(outside);
            return Err(diags);
        }
        // A program built without the open world's parts (the grid builder's
        // web module, or a game crate built without `features = ["open-world"]`)
        // does not play an open world: it would draw it without the look and
        // leave its bodies still.
        #[cfg(not(all(feature = "look", feature = "physics", feature = "district")))]
        if project.open_world() {
            diags.push(missing_open_world_parts());
            return Err(diags);
        }
        #[cfg(not(feature = "city-builder"))]
        if project.template == "city-builder" {
            diags.push(
                Diagnostic::new(&codes::TEMPLATE_FEATURE_MISSING, "this program lacks the city-builder features")
                    .in_file("rwgpu.toml")
                    .hint("enable the city-builder feature on rwgpuengine in Cargo.toml"),
            );
            return Err(diags);
        }
        // The game's code: the systems the scene names, and what they spawn.
        let found = attach_game(&mut loader, &mut scene, &mut game, vfs);
        let failed = found.iter().any(Diagnostic::is_error);
        diags.extend(found);
        if failed {
            return Err(diags);
        }

        let seed =
            cfg.seed.or_else(|| playtest.as_ref().and_then(|p| p.seed)).or(scene.seed).unwrap_or(project.sim.seed);
        let mut world = World::new(&scene, seed);
        world.set_tick_rate(project.sim.tick_rate);
        game.start(&mut world);
        let view = View::new(&project, &scene);
        let camera = Camera::new(&scene);
        #[cfg(feature = "city-builder")]
        let camera = if project.template == "city-builder" {
            let mut city = camera;
            city.city_view();
            city
        } else {
            camera
        };
        let camera_bound = Bound::new(&world, camera.center);
        let script = Script::new(playtest.as_ref().map(|p| p.inputs.clone()).unwrap_or_default());
        #[cfg(any(feature = "district", feature = "city-builder"))]
        let stream = {
            use rwgpuengine_data::template::{CITY_BUILDER_BANDS, OPEN_WORLD_BANDS};
            let bands = if project.template == "city-builder" { CITY_BUILDER_BANDS } else { OPEN_WORLD_BANDS };
            std::cell::RefCell::new(rwgpuengine_render::DistrictStream::new(bands))
        };
        Ok(Session {
            journal: journal::Journal::new(vfs, &scene.path, cfg.script.as_deref()),
            project,
            scene,
            playtest,
            world,
            view,
            camera,
            camera_bound,
            warnings: diags,
            pose: None,
            script,
            input_error: None,
            game,
            #[cfg(any(feature = "district", feature = "city-builder"))]
            stream,
            camera_look_offset: 0.0,
        })
    }

    pub fn frame(&self) -> u64 {
        self.world.frame
    }

    /// An entity by its name, or by `#ID` (a copy spawned with no name).
    pub fn lookup(&self, name: &str) -> Option<rwgpuengine_sim::EntityId> {
        self.world.find(name).or_else(|| {
            let id = name.strip_prefix('#')?.parse::<u32>().ok()?;
            self.world.get(id).map(|e| e.id)
        })
    }

    /// Frames the script wants to run (playtest `frames`), if any.
    pub fn script_frames(&self) -> Option<u64> {
        self.playtest.as_ref().map(|p| p.frames)
    }

    /// Take one fixed step with scripted plus live input. The script's
    /// camera moves for this frame happen first, so its taps see the moved
    /// camera.
    pub fn step(&mut self, live: &LiveInput) {
        self.step_count(live);
    }

    // The combined tap count also validates construction indices on restore.
    fn step_count(&mut self, live: &LiveInput) -> usize {
        let frame = self.world.frame;
        let moves: Vec<CameraMove> = self.script.camera_at(frame).copied().collect();
        for m in &moves {
            self.apply_camera(m);
        }
        let mut seen = None;
        let mut surface = None;
        let mut missed = None;
        let mut scripted = self.script.at_with_cells(frame, |cell| {
            let p = seen.get_or_insert_with(|| self.projected(true));
            let pixels = surface.get_or_insert_with(|| {
                // Only ownership matters. Lighting never changes pixel owners.
                #[cfg(feature = "look")]
                {
                    p.look = None;
                }
                render(p)
            });
            if let Some([x, y]) = pick::cell_tap_point(p, pixels, cell) {
                Some((x as f32, y as f32))
            } else {
                missed.get_or_insert(cell);
                None
            }
        });
        if let Some(cell) = missed
            && self.input_error.is_none()
        {
            let path = self.playtest.as_ref().map_or(&self.scene.path, |p| &p.path);
            self.input_error = Some(
                Diagnostic::new(
                    &codes::CELL_NOT_VISIBLE,
                    format!("frame {frame}: no visible pixel for tap_cell {cell:?}"),
                )
                .in_file(path)
                .hint("move the camera or uncover the cell before this step"),
            );
        }
        scripted.taps.extend(live.taps.iter().copied());
        scripted.held_taps.extend(live.held_taps.iter().copied());
        let (resolved, resolved_held) = if scripted.taps.is_empty() && scripted.held_taps.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            // The world applies the first taps up to its limit and says how
            // many more came (E0305); those are not picked.
            // Check the 2D overlay layer first: HUD controls sit in front of
            // the world, so held touch pedals and HUD taps avoid rebuilding and
            // projecting the 3D world on every frame.
            let overlay = rwgpuengine_render::draw::overlay(&self.world, true);
            let (w, h) = (self.view.width, self.view.height);
            let most = TAPS_PER_STEP.get();
            let mut pick_all = |pts: &[(f32, f32)]| -> Vec<Tap> {
                pts.iter()
                    .enumerate()
                    .map(|(i, &(x, y))| {
                        if i >= most {
                            return Tap { x, y, ..Tap::default() };
                        }
                        if let Some(tap) = pick::pick_overlay(&overlay, w, h, x, y) {
                            return tap;
                        }
                        let p = seen.get_or_insert_with(|| self.projected(true));
                        pick::pick(p, x, y)
                    })
                    .collect()
            };
            (pick_all(&scripted.taps), pick_all(&scripted.held_taps))
        };
        let input = InputFrame {
            pressed: scripted.pressed.union(live.pressed),
            down: scripted.down.union(live.down).union(live.pressed),
            taps: resolved,
            held_taps: resolved_held,
        };
        self.world.tick(&input, &mut self.game);
        #[cfg(feature = "city-builder")]
        if let Some(zoom) = self.world.city_zoom()
            && self.project.template == "city-builder"
        {
            self.apply_camera(&CameraMove { zoom, turn: 0.0, pan: [0.0; 2], view: None });
        }
        if let Some(follow) = self.world.camera_follow() {
            self.apply_camera_follow(follow);
        }
        self.journal.step(frame, live, self.world.construction());
        input.taps.len()
    }

    /// Apply game code's per-step camera follow target: center, heading swing,
    /// perspective tilt/distance, and building occlusion pullback.
    fn apply_camera_follow(&mut self, follow: rwgpuengine_sim::CameraFollow) {
        use rwgpuengine_render::camera::{DEFAULT_TILT, clamp_distance, clamp_tilt};

        self.camera.center = self.camera_bound.clamp(follow.center);
        if let Some(target_turn) = follow.turn {
            if follow.moving && self.camera_look_offset != 0.0 {
                let decay = 3.0_f32;
                if self.camera_look_offset.abs() <= decay {
                    self.camera_look_offset = 0.0;
                } else if self.camera_look_offset > 0.0 {
                    self.camera_look_offset -= decay;
                } else {
                    self.camera_look_offset += decay;
                }
            }
            let desired = wrap_deg_f32(target_turn + self.camera_look_offset);
            let diff = wrap_signed_f32(desired - self.camera.turn);
            let step = if self.world.frame <= 1 { diff } else { diff.clamp(-4.0, 4.0) };
            self.camera.turn = wrap_deg_f32(self.camera.turn + step);
        }
        if self.camera.view == rwgpuengine_data::CameraView::Perspective {
            let target_tilt = clamp_tilt(follow.tilt.unwrap_or(DEFAULT_TILT));
            self.camera.tilt = if self.world.frame <= 1 {
                target_tilt
            } else {
                clamp_tilt(self.camera.tilt + (target_tilt - self.camera.tilt).clamp(-1.5, 1.5))
            };
            let zoom_dist = {
                let mut base = self.camera;
                base.distance = None;
                base.perspective_distance(&self.view)
            };
            let desired = follow.distance.map_or(zoom_dist, |d| f64::from(clamp_distance(d).max(2.0)));
            let prev = self.camera.distance.map_or(zoom_dist, f64::from);
            let stepped = if self.world.frame <= 1 { desired } else { prev + (desired - prev).clamp(-0.6, 0.6) };
            let clear = self.clear_follow_distance(stepped);
            let actual = stepped.min(clear);
            if follow.distance.is_none() && (actual - zoom_dist).abs() < 1e-4 {
                self.camera.distance = None;
            } else {
                self.camera.distance = Some(clamp_distance(actual as f32));
            }
        }
    }

    /// Maximum distance along the current perspective follow ray before hitting
    /// any building lot or tall solid wall, keeping the eye outside buildings.
    fn clear_follow_distance(&self, max_dist: f64) -> f64 {
        use rwgpuengine_core::math::{COS_30, SIN_30, SQRT_2, sin_cos_deg64};
        use rwgpuengine_render::camera::{DEFAULT_TILT, clamp_tilt};

        let (sn, cs) = sin_cos_deg64(f64::from(self.camera.turn));
        let (sin_t, cos_t) = if (self.camera.tilt - DEFAULT_TILT).abs() < 1e-6 {
            (SIN_30, COS_30)
        } else {
            sin_cos_deg64(f64::from(clamp_tilt(self.camera.tilt)))
        };
        let inv_s2 = 1.0 / SQRT_2;
        let dir = [cos_t * (cs + sn) * inv_s2, cos_t * (cs - sn) * inv_s2, sin_t];
        let origin = [f64::from(self.camera.center[0]), f64::from(self.camera.center[1]), 0.0];
        let cell = self.world.cell;
        let pad = 0.45 / cell;
        let mut best = max_dist;

        #[cfg(feature = "district")]
        if let Some(district) = &self.world.district {
            let end = [origin[0] + dir[0] * max_dist, origin[1] + dir[1] * max_dist];
            let pad_m = 0.5;
            let lo_m = [origin[0].min(end[0]) * cell - pad_m, origin[1].min(end[1]) * cell - pad_m];
            let hi_m = [origin[0].max(end[0]) * cell + pad_m, origin[1].max(end[1]) * cell + pad_m];
            let (bxs, bys) = district.blocks_overlapping(lo_m, hi_m);
            for by in bys {
                for bx in bxs.clone() {
                    for lot in district.block_lots(bx, by).1 {
                        let lo = [lot.lo[0] / cell, lot.lo[1] / cell, 0.0];
                        let hi = [lot.hi[0] / cell, lot.hi[1] / cell, lot.height() / cell];
                        best = clip_ray_box(origin, dir, lo, hi, pad, best);
                    }
                }
            }
        }

        // Solid wall blocks and multi-cell solid buildings on the cell grid (via index, O(ray)).
        let horiz = dir[0].hypot(dir[1]);
        let steps = ((max_dist * horiz.max(0.25) * 2.0).ceil() as usize).clamp(1, 256);
        let mut last_cell = [i32::MIN, i32::MIN];
        for i in 1..=steps {
            let t = max_dist * (i as f64) / (steps as f64);
            if t > best + pad {
                break;
            }
            let cx = (origin[0] + dir[0] * t).round() as i32;
            let cy = (origin[1] + dir[1] * t).round() as i32;
            if [cx, cy] == last_cell {
                continue;
            }
            last_cell = [cx, cy];
            let Some((id, _)) = self.world.blocker_at([cx, cy], u32::MAX) else { continue };
            let Some(e) = self.world.get(id) else { continue };
            if !e.solid || e.free.is_some() {
                continue;
            }
            let height = if let Some(b) = &e.block {
                f64::from(b.height)
            } else if e.footprint[0].max(e.footprint[1]) >= 2
                && let Some(si) = e.shapes
                && let Some(list) = self.world.shapes.get(si as usize)
            {
                let (w, h) = if e.turn.is_multiple_of(2) {
                    (e.footprint[0] as f32, e.footprint[1] as f32)
                } else {
                    (e.footprint[1] as f32, e.footprint[0] as f32)
                };
                list.iter().fold(0.0_f64, |acc, s| {
                    let top = if s.more.is_none() { s.at[2] + s.size[2] } else { s.reach(w, h).1[2] };
                    acc.max(f64::from(top))
                })
            } else {
                0.0
            };
            if height < 2.0 {
                continue;
            }
            let ([ex, ey], [fw, fh]) = (e.cell(), e.footprint);
            let lo = [f64::from(ex) - 0.5, f64::from(ey) - 0.5, 0.0];
            let hi = [lo[0] + f64::from(fw.max(1)), lo[1] + f64::from(fh.max(1)), height];
            best = clip_ray_box(origin, dir, lo, hi, pad, best);
        }

        best
    }

    /// Name what the event log writes in full from now on (ADR 0027): each
    /// name is an entity's name, `#ID`, an event kind (`moved`, `blocked`,
    /// ...) or `all`. An entity of that name wins over a kind. Set it before
    /// stepping: what was not written is not written later. `Err` is an E0202
    /// for a name that is none of these.
    #[cold]
    #[inline(never)]
    pub fn watch(&mut self, names: &[&str]) -> Result<(), Diagnostic> {
        let mut watch = self.world.events.watch().clone();
        for &name in names {
            if let Some(id) = self.world.find(name) {
                watch.entity(id);
            } else if let Some(id) = name.strip_prefix('#').and_then(|n| n.parse::<u32>().ok()) {
                if self.world.get(id).is_none() {
                    let n = self.world.entities.len();
                    return Err(Diagnostic::new(&codes::UNKNOWN_ENTITY, format!("no entity #{id} to watch"))
                        .hint(format!("ids are 0 to {} at frame 0", n.saturating_sub(1))));
                }
                watch.entity(id);
            } else if let Some(kind) = EventKind::parse(name) {
                watch.kind(kind);
            } else if name == "all" {
                watch.all = true;
            } else {
                let names: Vec<String> = self.world.entities.iter().filter_map(|e| e.name.clone()).collect();
                let known = names.iter().map(String::as_str).chain(EventKind::ALL.iter().map(|k| k.name()));
                let hint = did_you_mean(name, known).unwrap_or_else(|| {
                    "watch an entity by name or `#ID`, an event kind (moved, blocked, trigger, hit), or `all`".into()
                });
                return Err(
                    Diagnostic::new(&codes::UNKNOWN_ENTITY, format!("no entity named `{name}` to watch")).hint(hint)
                );
            }
        }
        self.world.events.set_watch(watch);
        Ok(())
    }

    /// The names of what the log writes in full, as `watch` takes them.
    pub fn watched(&self) -> Vec<String> {
        let w = self.world.events.watch();
        let mut out: Vec<String> = if w.all { vec!["all".into()] } else { Vec::new() };
        for &id in w.entities() {
            out.push(self.world.get(id).and_then(|e| e.name.clone()).unwrap_or_else(|| format!("#{id}")));
        }
        out.extend(w.kinds().iter().map(|k| k.name().to_string()));
        out
    }

    /// One diagnostic for each limit on work the world reached while it ran
    /// (`rwgpuengine_core::limits`): what it cut off, and where to look.
    pub fn limit_diagnostics(&self) -> Vec<Diagnostic> {
        let input = self.playtest.as_ref().map(|p| format!(" --input {}", p.path)).unwrap_or_default();
        let mut out: Vec<_> = self.input_error.iter().cloned().collect();
        for hit in self.world.limits_hit() {
            let Some(code) = hit.limit.code else { continue };
            // The event's sentence, without the code the diagnostic shows.
            let what = hit.message.trim_end_matches(&format!(" ({})", code.code));
            let mut d =
                Diagnostic::new(code, format!("step {}: {what}", hit.first)).in_file(&self.scene.path).hint(format!(
                    "see that step: `rwgpu inspect{input} --frame {} --since {} --events`; `rwgpu explain {}`",
                    hit.first + 1,
                    hit.first,
                    code.code
                ));
            d = d.note(format!("the limit is {} {} (`rwgpu explain limits`)", hit.limit.value, hit.limit.name));
            if hit.steps > 1 {
                d = d.note(format!("{} steps reached it, the last one step {}", hit.steps, hit.last));
            }
            out.push(d);
        }
        out
    }

    /// Step until `frame` (no-op if already there or past it).
    pub fn run_to(&mut self, frame: u64) {
        let idle = LiveInput::default();
        while self.world.frame < frame {
            self.step(&idle);
        }
    }

    /// Keep the ground under the pointer stationary through a pinch or turn.
    pub fn grab_move(&self, from: [f32; 2], to: [f32; 2], zoom: f32, turn: f32) -> Option<CameraMove> {
        use rwgpuengine_render::camera::ground_at;
        let mut then = self.camera;
        then.apply(&CameraMove { view: None, zoom, turn, pan: [0., 0.] });
        #[cfg(feature = "city-builder")]
        if self.project.template == "city-builder" {
            then.city_view();
        }
        let p = ground_at(&self.view, &self.camera, from)?;
        let q = ground_at(&self.view, &then, to)?;
        let pan = [p[0] - q[0], p[1] - q[1]];
        pan.iter().all(|v| v.is_finite()).then_some(CameraMove { view: None, turn, zoom, pan })
    }

    /// Move the camera, as a player's gesture would. Taps from now on are
    /// resolved against the new picture. The center stays inside
    /// [`Session::camera_bound`]: a pan past the edge of the ground stops at
    /// the edge.
    pub fn move_camera(&mut self, m: &CameraMove) {
        self.journal.camera(self.world.frame, m);
        self.apply_camera(m);
    }

    fn apply_camera(&mut self, m: &CameraMove) {
        self.camera.apply_within(m, &self.camera_bound);
        #[cfg(feature = "city-builder")]
        if self.project.template == "city-builder" {
            self.camera.city_view();
        }
        if m.turn.is_finite() && m.turn != 0.0 {
            self.camera_look_offset = wrap_signed_f32(self.camera_look_offset + m.turn);
        }
    }

    /// The screen pixel a world point is drawn at now, or `None` if it is
    /// behind the camera.
    pub fn screen_point(&self, p: [f32; 3]) -> Option<[f32; 2]> {
        Projector::new(&self.view, &self.camera).screen(p)
    }

    /// World-unit eye position of a perspective camera (`None` for iso).
    pub fn camera_eye(&self) -> Option<[f64; 3]> {
        Projector::new(&self.view, &self.camera).eye()
    }

    /// What the current frame draws: the list every renderer reads.
    pub fn render_list(&self, include_disabled: bool) -> RenderList {
        #[cfg(any(feature = "district", feature = "city-builder"))]
        let mut list = list::build_with_stream(
            &self.world,
            &self.view,
            &self.camera,
            include_disabled,
            Some(&mut self.stream.borrow_mut()),
        );
        #[cfg(not(any(feature = "district", feature = "city-builder")))]
        let mut list = list::build(&self.world, &self.view, &self.camera, include_disabled);
        #[cfg(feature = "city-builder")]
        if self.project.template == "city-builder"
            && let Some(look) = &mut list.look
        {
            look.fog_scale = self.camera.zoom.min(1.0);
        }
        if let Some(pose) = &self.pose {
            list.pose(pose);
        }
        list
    }

    /// The sound list beside the render list for the current step (ADR 0043).
    pub fn sound_list(&self) -> rwgpuengine_sim::SoundList {
        self.world.sound_list()
    }

    /// Streaming statistics for a scene's `[district]` chunk cache.
    #[cfg(any(feature = "district", feature = "city-builder"))]
    pub fn stream_stats(&self) -> rwgpuengine_render::StreamStats {
        self.stream.borrow().stats
    }

    /// The parts of `pose` that no model of the current frame has.
    pub fn unknown_parts(&self, pose: &rwgpuengine_render::model::Pose) -> Vec<String> {
        list::build(&self.world, &self.view, &self.camera, true).pose(pose)
    }

    /// The render list seen from the camera: what picking and the reference
    /// renderer work on.
    pub fn projected(&self, include_disabled: bool) -> Projected {
        project(&self.render_list(include_disabled))
    }

    /// Render the current frame and describe it: the reference pixels plus
    /// the frame report (`rwgpu shot`, playtest `[[shot]]`s).
    pub fn render(&self) -> (Frame, FrameReport) {
        let seen = self.projected(false);
        let frame = render(&seen);
        let report = build_report(&self.world, &seen, &frame);
        (frame, report)
    }

    /// Paint the current frame's colors into `rgba`: the same pixels as
    /// [`Session::render`], without the report, for showing the game. A
    /// player that paints every frame should use a
    /// [`Presenter`](crate::Presenter), which skips frames that did not change.
    pub fn paint(&self, rgba: &mut Vec<u8>) {
        Painter::new().paint(&self.render_list(false), rgba);
    }

    pub fn state_hash(&self) -> u64 {
        self.world.state_hash()
    }

    /// The world as JSON: summary, entities (with screen rectangles) and,
    /// optionally, events.
    #[cold]
    #[inline(never)]
    pub fn inspect(&self, opts: &InspectOptions) -> Json {
        let seen = self.projected(false);
        let frame = render(&seen);
        let ids: Option<Vec<u32>> = opts.entity.as_ref().map(|n| self.lookup(n).map(|id| vec![id]).unwrap_or_default());
        let mut entities = Vec::new();
        for e in &self.world.entities {
            if ids.as_ref().is_some_and(|ids| !ids.contains(&e.id)) {
                continue;
            }
            let mut j = dump::entity_json(&self.world, e);
            if opts.component.as_ref().is_some_and(|c| j.get(c).is_none()) {
                continue;
            }
            j.set("screen", screen_json(&seen, e.id));
            // A pixel where a tap is guaranteed to hit this entity.
            j.set("tap", pick::tap_point(&seen, &frame, e.id).map(Json::from));
            entities.push(j);
        }
        let mut out = dump::world_summary(&self.world)
            .with("scene", self.scene.path.as_str())
            .with("input", self.playtest.as_ref().map(|p| p.path.clone()))
            .with("camera", self.camera_json())
            .with("ground", dump::ground_json(&self.world))
            .with("entities", entities);
        let district = dump::district_json(&self.world);
        if !district.is_null() {
            out.set("district", district);
        }
        #[cfg(feature = "city")]
        {
            let network = dump::network_json(&self.world);
            if !network.is_null() {
                out.set("network", network);
            }
            if let Some((from, to)) = opts.route {
                out.set("route", dump::route_json(&self.world, from, to));
            }
        }
        if let Some(q) = &opts.place {
            out.set("place", self.place_json(q, &seen, &frame));
        }
        if !self.game.is_data_only() {
            out.set("game", self.game.to_json());
        }
        if opts.events {
            let filter_id = opts.entity.as_ref().and_then(|n| self.lookup(n));
            let events: Vec<Json> = self
                .world
                .events
                .all()
                .iter()
                .filter(|e| e.frame >= opts.since)
                .filter(|e| filter_id.is_none_or(|id| e.entity == Some(id) || e.other == Some(id)))
                .map(|e| dump::event_json(&self.world, e))
                .collect();
            out.set("events", events);
            if self.world.events.dropped() > 0 {
                out.set("events_dropped", self.world.events.dropped());
            }
        }
        if opts.sounds {
            out.set("sounds", self.sound_list().to_json());
        }
        out
    }

    /// Short summary used by `run`.
    pub fn summary(&self) -> Json {
        dump::world_summary(&self.world)
            .with("scene", self.scene.path.as_str())
            .with("input", self.playtest.as_ref().map(|p| p.path.clone()))
            .with("camera", self.camera_json())
            .with("game", self.game.name())
            .with("systems", self.running_systems().iter().map(|s| Json::from(s.as_str())).collect::<Vec<_>>())
    }

    /// The game's code.
    pub fn game(&self) -> &Game {
        &self.game
    }

    /// The names of the systems that run in this scene, in the order they run
    /// within a phase.
    pub fn running_systems(&self) -> Vec<String> {
        self.scene.systems.iter().filter(|n| self.game.systems().iter().any(|(s, _)| s == n)).cloned().collect()
    }

    /// The camera as it is now: `{ view, center, turn, zoom, bound }`, plus
    /// `tilt` / `distance` when non-default.
    pub fn camera_json(&self) -> Json {
        let (c, b) = (&self.camera, &self.camera_bound);
        let mut obj = Json::object()
            .with("view", c.view.name())
            .with("center", c.center)
            .with("turn", c.turn as f64)
            .with("zoom", c.zoom as f64);
        if (c.tilt - rwgpuengine_render::camera::DEFAULT_TILT).abs() >= 1e-6 {
            obj = obj.with("tilt", c.tilt as f64);
        }
        if let Some(d) = c.distance {
            obj = obj.with("distance", d as f64);
        }
        obj.with("bound", [b.min[0], b.min[1], b.max[0], b.max[1]])
    }

    pub fn hash_hex(&self) -> String {
        hash::hex(self.state_hash())
    }

    /// "Can I build here?": where `prefab` can be spawned right now, or
    /// whether it fits at one cell and why not. `seen` and `frame` are the
    /// current picture (`projected(false)` and its rendering).
    pub fn place_json(&self, q: &PlaceQuery, seen: &Projected, frame: &Frame) -> Json {
        let w = &self.world;
        let tap = |cell: [i32; 2]| pick::ground_tap_point(seen, frame, cell).map(Json::from);
        if w.template(&q.prefab).is_none() {
            let mut known: Vec<&str> = w.templates.iter().filter_map(|t| t.prefab.as_deref()).collect();
            known.sort_unstable();
            return Json::object().with("prefab", q.prefab.as_str()).with("ok", false).with(
                "message",
                format!(
                    "no [[connect]] in this scene spawns `{}` (spawned prefabs: {})",
                    q.prefab,
                    if known.is_empty() { "none".to_string() } else { known.join(", ") }
                ),
            );
        }
        // The copy as a `spawn` would turn it: by the query, or as the prefab is.
        let turn = q.turn.unwrap_or_else(|| w.template(&q.prefab).map_or(0, |t| t.turn));
        let turned = if turn == 0 { String::new() } else { format!(", turned {}", turn as u32 * 90) };
        let mut out = Json::object().with("prefab", q.prefab.as_str());
        if turn != 0 {
            out.set("turn", turn as u32 * 90);
        }
        match q.at {
            Some(cell) => match w.can_place_turned(&q.prefab, cell, turn) {
                Ok(cells) => out
                    .with("at", cell)
                    .with("ok", true)
                    .with("cells", Json::Arr(cells.into_iter().map(Json::from).collect()))
                    .with("tap", tap(cell))
                    .with("message", format!("`{}` fits at ({}, {}){turned}", q.prefab, cell[0], cell[1])),
                Err(r) => out
                    .with("at", cell)
                    .with("ok", false)
                    .with("reason", r.reason)
                    .with("missing", {
                        let names = r.rule.and_then(|k| w.template(&q.prefab)?.place_rules().get(k));
                        Json::Arr(
                            names.map_or(&[][..], |p| &p.touching).iter().map(|n| Json::from(n.as_str())).collect(),
                        )
                    })
                    .with("cell", r.cell)
                    .with("blocked_by", r.by.and_then(|id| w.get(id)).map(rwgpuengine_sim::Entity::label))
                    .with("tap", tap(cell))
                    .with(
                        "message",
                        format!("`{}` does not fit at ({}, {}){turned}: {}", q.prefab, cell[0], cell[1], r.why),
                    ),
            },
            None => {
                let size = w.bounds.unwrap_or([0, 0]);
                let mut free = Vec::new();
                for y in 0..size[1] {
                    for x in 0..size[0] {
                        if w.can_place_turned(&q.prefab, [x, y], turn).is_ok() {
                            free.push(Json::object().with("cell", [x, y]).with("tap", tap([x, y])));
                        }
                    }
                }
                out.with("ok", !free.is_empty()).with("count", free.len()).with("free", free).with(
                    "message",
                    "cells where the prefab's back corner can go right now; `tap` is a screen pixel that taps \
                     that ground cell (a playtest `[[input]] tap`)",
                )
            }
        }
    }
}

/// Select the systems `scene` names and load the prefabs they spawn. Returns
/// what was found: E0210 for a system the game does not have, and the
/// prefabs' problems.
fn attach_game(loader: &mut SceneLoader, scene: &mut SceneDef, game: &mut Game, vfs: &Vfs) -> Vec<Diagnostic> {
    if let Err(unknown) = game.select(&scene.systems) {
        return vec![unknown_systems(vfs, scene, game, &unknown)];
    }
    if game.runs_any() {
        loader.code_templates(scene, game.spawned_prefabs());
    }
    std::mem::take(&mut loader.diags)
}

/// What a scene asks of a game's code, for `check` run by the game's own
/// command: the problems [`Session::load`] would report about the game (none
/// when the scene itself does not load: the data check reports that).
pub fn check_game(vfs: &Vfs, scene_path: &str, mut game: Game) -> Vec<Diagnostic> {
    let mut loader = SceneLoader::new(vfs);
    let Some(mut scene) = loader.load_scene(scene_path) else { return Vec::new() };
    loader.diags.clear();
    attach_game(&mut loader, &mut scene, &mut game, vfs)
}

/// E0010: this program was built without the open-world template's features.
#[cfg_attr(all(feature = "look", feature = "physics", feature = "district"), allow(dead_code))]
pub(crate) fn missing_open_world_parts() -> Diagnostic {
    Diagnostic::new(
        &codes::TEMPLATE_FEATURE_MISSING,
        "this program was built without the open-world template's parts (the look, the physics, districts)",
    )
    .hint(
        "add `features = [\"open-world\"]` to `rwgpuengine` in Cargo.toml, or run with `rwgpu`, the players, or \
         rwgpuengine_web_open_world.wasm",
    )
}

/// E0210: the scene names systems this program does not have.
fn unknown_systems(vfs: &Vfs, scene: &SceneDef, game: &Game, unknown: &[String]) -> Diagnostic {
    let src = rwgpuengine_core::diag::SourceFile::new(scene.path.clone(), vfs.get(&scene.path).unwrap_or_default());
    let names = unknown.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
    let have: Vec<&str> = game.systems().iter().map(|(n, _)| *n).collect();
    let (message, hint) = if game.is_data_only() {
        (
            format!("scene `{}` runs game code ({names}), and this program has none", scene.path),
            "a project with Rust code is run by its own command, the engine's command line with the game's \
             systems inside: `cargo run -- test .` in the folder with the game's Cargo.toml"
                .to_string(),
        )
    } else {
        let hint = match did_you_mean(&unknown[0], have.iter().copied()) {
            Some(h) => h,
            None => format!("`{}` has the systems {}", game.name(), have.join(", ")),
        };
        (format!("scene `{}` runs {names}, which game `{}` does not have", scene.path, game.name()), hint)
    };
    Diagnostic::new(&codes::UNKNOWN_SYSTEM, message).at(&src, scene.systems_span).hint(hint)
}

/// `inspect --place <prefab>[@x,y[,turn]]`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceQuery {
    pub prefab: String,
    pub at: Option<[i32; 2]>,
    /// Quarter turns of the copy asked about; `None`: as the prefab is.
    pub turn: Option<u8>,
}

impl PlaceQuery {
    /// `house`, `house@3,4`, and turned: `house@3,4,90`, `house@90`.
    pub fn parse(s: &str) -> Result<PlaceQuery, String> {
        let (prefab, rest) = s.split_once('@').unwrap_or((s, ""));
        if prefab.is_empty() {
            return Err("missing prefab name; write `house` or `house@3,4`".into());
        }
        let nums: Vec<Option<i32>> =
            if rest.is_empty() { Vec::new() } else { rest.split(',').map(|v| v.trim().parse().ok()).collect() };
        let quarter = |degrees: i32| match degrees {
            0 | 90 | 180 | 270 => Ok(Some((degrees / 90) as u8)),
            _ => Err(format!("`{degrees}` is not a quarter turn; write 0, 90, 180 or 270")),
        };
        let (at, turn) = match nums.as_slice() {
            [] if !s.contains('@') => (None, None),
            [Some(turn)] => (None, quarter(*turn)?),
            [Some(x), Some(y)] => (Some([*x, *y]), None),
            [Some(x), Some(y), Some(turn)] => (Some([*x, *y]), quarter(*turn)?),
            _ => return Err(format!("`{rest}` is not a cell; write `{prefab}@3,4`, or `{prefab}@3,4,90` turned")),
        };
        Ok(PlaceQuery { prefab: prefab.to_string(), at, turn })
    }
}

/// Filters for [`Session::inspect`].
#[derive(Clone, Debug, Default)]
pub struct InspectOptions {
    /// Only this entity (by name); also filters events.
    pub entity: Option<String>,
    /// Only entities with this component (`sprite`, `trigger`, ...).
    pub component: Option<String>,
    pub events: bool,
    /// Only events from this frame on.
    pub since: u64,
    /// Answer "can I build here?" for a spawned prefab.
    pub place: Option<PlaceQuery>,
    /// Include the current step's sound list (ADR 0043).
    pub sounds: bool,
    /// Solve a single city route from cell `from` to cell `to` (ADR 0047).
    #[cfg(feature = "city")]
    pub route: Option<([i32; 2], [i32; 2])>,
}

fn screen_json(list: &Projected, id: u32) -> Json {
    let r = list.bounds_of(id);
    if r.is_empty() { Json::Null } else { Json::from(r.xywh()) }
}

fn wrap_deg_f32(d: f32) -> f32 {
    if !d.is_finite() {
        return 0.0;
    }
    let w = d - (d / 360.0).floor() * 360.0;
    if (0.0..360.0).contains(&w) { w } else { 0.0 }
}

fn wrap_signed_f32(d: f32) -> f32 {
    if !d.is_finite() {
        return 0.0;
    }
    d - 360.0 * ((d + 180.0) / 360.0).floor()
}

/// First intersection distance `t` in `[0, max_t]` of `origin + t * dir` with
/// axis-aligned box `[lo, hi]`, or `None` if it misses.
fn ray_hit_box(origin: [f64; 3], dir: [f64; 3], lo: [f64; 3], hi: [f64; 3], max_t: f64) -> Option<f64> {
    let mut tmin = 0.0_f64;
    let mut tmax = max_t;
    for i in 0..3 {
        if dir[i].abs() <= 1e-12 {
            if origin[i] < lo[i] || origin[i] > hi[i] {
                return None;
            }
        } else {
            let inv = 1.0 / dir[i];
            let mut t0 = (lo[i] - origin[i]) * inv;
            let mut t1 = (hi[i] - origin[i]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            tmin = tmin.max(t0);
            tmax = tmax.min(t1);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

/// Clamp `best` so the eye along `origin + t * dir` never enters `[lo, hi]`
/// and pulls in front of a building that actually stands on the 3D segment
/// between `origin` and `origin + best * dir`.
///
/// Tests the real building box `[lo, hi]` first so a short building on the
/// ground behind the target does not pull in a high camera whose line of sight
/// clears the roof; `pad` only keeps the eye clear of the building when the
/// ray hits `[lo, hi]` or the eye itself would sit within `pad` of it.
fn clip_ray_box(origin: [f64; 3], dir: [f64; 3], lo: [f64; 3], hi: [f64; 3], pad: f64, best: f64) -> f64 {
    let lo_p = [lo[0] - pad, lo[1] - pad, lo[2]];
    let hi_p = [hi[0] + pad, hi[1] + pad, hi[2] + pad];
    if let Some(exact) = ray_hit_box(origin, dir, lo, hi, best) {
        if let Some(t) = ray_hit_box(origin, dir, lo_p, hi_p, exact)
            && t > 1e-6
        {
            return best.min(t);
        }
        if exact > 1e-6 {
            return best.min(exact * 0.5);
        }
        return best;
    }
    let eye = [origin[0] + dir[0] * best, origin[1] + dir[1] * best, origin[2] + dir[2] * best];
    if (0..3).all(|i| eye[i] >= lo_p[i] && eye[i] <= hi_p[i])
        && let Some(t) = ray_hit_box(origin, dir, lo_p, hi_p, best)
        && t > 1e-6
    {
        return best.min(t);
    }
    best
}
