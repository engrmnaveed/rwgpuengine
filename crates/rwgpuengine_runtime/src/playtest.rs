//! Running playtests: step the scripted session, check `[[expect]]`s at
//! their frames and capture `[[shot]]` frames for comparison.
//!
//! Image comparison against reference files happens in the CLI (it owns the
//! disk); everything else lives here so the web player could run tests too.

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::Diagnostic;
use rwgpuengine_data::{ExpectDef, PlaytestDef, ShotDef, Vfs};
use rwgpuengine_render::{Frame, FrameReport};
use rwgpuengine_sim::{ConnectionCoverage, EventKind, Watch};

use crate::session::{Session, SessionConfig};
use rwgpuengine_sim::Game;

/// A frame captured for a `[[shot]]`.
#[derive(Debug)]
pub struct ShotCapture {
    pub def: ShotDef,
    pub frame_no: u64,
    pub frame: Frame,
    pub report: FrameReport,
}

#[derive(Debug)]
pub struct PlaytestRun {
    pub name: String,
    pub path: String,
    pub scene: String,
    pub frames: u64,
    pub seed: u64,
    pub state_hash: String,
    pub expects_checked: usize,
    /// One `E0401` per failed expectation.
    pub failures: Vec<Diagnostic>,
    pub shots: Vec<ShotCapture>,
    pub warnings: Vec<Diagnostic>,
}

/// Run a playtest to its last frame. `Err` if it cannot be loaded.
pub fn run_playtest(vfs: &Vfs, path: &str, game: Game) -> Result<PlaytestRun, Vec<Diagnostic>> {
    run(vfs, path, game, false).map(|(result, _)| result)
}

/// Run the same playtest with one counter row per `[[connect]]` in the
/// loaded scene's file order. Rows are present even for untouched rules.
pub fn run_playtest_with_coverage(
    vfs: &Vfs,
    path: &str,
    game: Game,
) -> Result<(PlaytestRun, Vec<ConnectionCoverage>), Vec<Diagnostic>> {
    run(vfs, path, game, true)
}

#[inline(never)]
fn run(
    vfs: &Vfs,
    path: &str,
    game: Game,
    coverage: bool,
) -> Result<(PlaytestRun, Vec<ConnectionCoverage>), Vec<Diagnostic>> {
    let cfg = SessionConfig { script: Some(path.to_string()), ..SessionConfig::default() };
    let mut session = Session::load(vfs, &cfg, game)?;
    let def = session.playtest.clone().expect("playtest session");
    session.world.events.set_watch(watched_by(&session, &def));
    if coverage {
        session.world.start_connection_coverage();
    }
    let frames = def.frames;
    let mut failures = Vec::new();
    let mut shots = Vec::new();
    let mut checked = 0;
    // By frame, and within a frame in file order: each frame looks at its
    // own tables only. One after the last frame is never reached.
    let mut expects: Vec<(u64, &ExpectDef)> = def.expects.iter().map(|e| (e.frame.unwrap_or(frames), e)).collect();
    expects.sort_by_key(|e| e.0);
    let mut wanted: Vec<(u64, &ShotDef)> = def.shots.iter().map(|s| (s.frame.unwrap_or(frames), s)).collect();
    wanted.sort_by_key(|s| s.0);
    let (mut next_expect, mut next_shot) = (0, 0);
    loop {
        let f = session.frame();
        while let Some(&(_, exp)) = expects.get(next_expect).filter(|e| e.0 == f) {
            next_expect += 1;
            checked += 1;
            if let Some(d) = check_expect(&session, &def, exp, f) {
                failures.push(d);
            }
        }
        while let Some(&(_, shot)) = wanted.get(next_shot).filter(|s| s.0 == f) {
            next_shot += 1;
            let (frame, report) = session.render();
            shots.push(ShotCapture { def: shot.clone(), frame_no: f, frame, report });
        }
        if f >= frames {
            break;
        }
        session.step(&Default::default());
    }
    failures.extend(session.limit_diagnostics());
    let result = PlaytestRun {
        name: def.name.clone(),
        path: def.path.clone(),
        scene: session.scene.path.clone(),
        frames,
        seed: session.world.seed,
        state_hash: session.hash_hex(),
        expects_checked: checked,
        failures,
        shots,
        warnings: session.warnings.clone(),
    };
    let counts = if coverage { session.world.take_connection_coverage() } else { Vec::new() };
    Ok((result, counts))
}

/// What a playtest's expectations ask about, written in full whatever the
/// step's budget (ADR 0027): every entity an `[[expect]]` names, and the kind
/// of an `event` expectation that names no entity. Expectations then count
/// every event they ask for, at any scale.
fn watched_by(session: &Session, def: &PlaytestDef) -> Watch {
    let mut watch = Watch::default();
    for exp in &def.expects {
        let mut unresolved = false;
        for n in [&exp.entity, &exp.other].into_iter().flatten() {
            match session.world.find(n) {
                Some(id) => watch.entity(id),
                None => unresolved = true,
            }
        }
        if let Some(kind) = exp.event.as_deref().and_then(EventKind::parse)
            && (unresolved || (exp.entity.is_none() && exp.other.is_none()))
        {
            watch.kind(kind);
        }
    }
    watch
}

fn fmt_pos(p: [f32; 3]) -> String {
    let n = |v: f32| {
        if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }
    };
    format!("[{}, {}, {}]", n(p[0]), n(p[1]), n(p[2]))
}

/// A point in metres as `inspect` prints it: each number the shortest text
/// that reads back as the same `f64`.
fn fmt_point(p: [f64; 3]) -> String {
    format!("[{}, {}, {}]", p[0], p[1], p[2])
}

/// `None` if the expectation holds, else an E0401 with notes.
#[cold]
#[inline(never)]
fn check_expect(session: &Session, def: &PlaytestDef, exp: &ExpectDef, frame: u64) -> Option<Diagnostic> {
    let world = &session.world;
    let inspect_hint = |entity: Option<&str>| {
        let mut cmd = format!("rwgpu inspect --input {} --frame {frame} --events", def.path);
        if let Some(e) = entity {
            cmd.push_str(&format!(" --entity {e}"));
        }
        format!("see what happened: `{cmd}`")
    };

    if exp.camera_center.is_some() || exp.camera_turn.is_some() {
        let tol = exp.camera_tol.unwrap_or(1.0);
        let cam = &session.camera;
        let mut problems = Vec::new();
        if let Some(want) = exp.camera_center {
            let dx = f64::from(cam.center[0]) - want[0];
            let dy = f64::from(cam.center[1]) - want[1];
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > tol {
                problems.push(format!(
                    "camera_center = [{}, {}] +/- {tol} (found [{:.3}, {:.3}], dist {dist:.3})",
                    want[0], want[1], cam.center[0], cam.center[1]
                ));
            }
        }
        if let Some(want) = exp.camera_turn {
            let mut diff = (f64::from(cam.turn) - want).rem_euclid(360.0);
            if diff > 180.0 {
                diff = 360.0 - diff;
            }
            if diff > tol {
                problems.push(format!("camera_turn = {want} +/- {tol} (found {:.3}, diff {diff:.3})", cam.turn));
            }
        }
        if problems.is_empty() {
            return None;
        }
        return Some(
            Diagnostic::new(&codes::EXPECT_FAILED, format!("expected {} at frame {frame}", problems.join(", ")))
                .at(&def.src, exp.span)
                .hint(format!("see camera: `rwgpu inspect --input {} --frame {frame}`", def.path)),
        );
    }

    if exp.sound.is_some() || exp.music.is_some() {
        let sl = session.sound_list();
        if let Some(want_music) = &exp.music {
            let got = sl.music.as_deref().unwrap_or("");
            if got != want_music.as_str() {
                return Some(
                    Diagnostic::new(
                        &codes::EXPECT_FAILED,
                        format!("expected music '{want_music}' at frame {frame}, found '{got}'"),
                    )
                    .at(&def.src, exp.span)
                    .hint(format!("see sounds: `rwgpu inspect --input {} --frame {frame} --sounds`", def.path)),
                );
            }
        }
        if let Some(sound_name) = &exp.sound {
            let entity_id = exp.entity.as_ref().and_then(|n| world.find(n));
            let matching: Vec<_> = sl
                .sounds
                .iter()
                .filter(|s| s.name == *sound_name)
                .filter(|s| {
                    exp.entity.as_ref().is_none_or(|en| {
                        entity_id.is_some_and(|id| s.entity == Some(id))
                            || s.entity_name.as_deref() == Some(en.as_str())
                    })
                })
                .filter(|s| exp.volume_min.is_none_or(|lo| f64::from(s.volume) >= lo))
                .filter(|s| exp.volume_max.is_none_or(|hi| f64::from(s.volume) <= hi))
                .filter(|s| exp.pitch_min.is_none_or(|lo| f64::from(s.pitch) >= lo))
                .filter(|s| exp.pitch_max.is_none_or(|hi| f64::from(s.pitch) <= hi))
                .collect();
            let n = matching.len() as u64;
            let held = match exp.count {
                Some(want) => n == want,
                None => n >= 1,
            };
            if !held {
                let want = match exp.count {
                    Some(c) => format!("{c}"),
                    None => "at least 1".to_string(),
                };
                let mut d = Diagnostic::new(
                    &codes::EXPECT_FAILED,
                    format!("expected {want} sound `{sound_name}` matching filters at frame {frame}, found {n}"),
                )
                .at(&def.src, exp.span)
                .hint(format!("see sounds: `rwgpu inspect --input {} --frame {frame} --sounds`", def.path));
                for s in sl.sounds.iter().take(4) {
                    d = d.note(format!(
                        "sound `{}` entity={:?} vol={:.3} pitch={:.3}",
                        s.name, s.entity_name, s.volume, s.pitch
                    ));
                }
                return Some(d);
            }
        }
        return None;
    }

    if let Some(kind) = &exp.event {
        let kind = EventKind::parse(kind)?;
        let id = exp.entity.as_ref().and_then(|n| world.find(n));
        let other = exp.other.as_ref().and_then(|n| world.find(n));
        let matching: Vec<_> = world
            .events
            .all()
            .iter()
            .filter(|e| e.kind == kind && e.frame < frame)
            .filter(|e| exp.entity.as_ref().is_none_or(|_| id.is_some_and(|id| e.entity == Some(id))))
            .filter(|e| exp.other.as_ref().is_none_or(|_| other.is_some_and(|o| e.other == Some(o))))
            .filter(|e| exp.signal.as_ref().is_none_or(|s| e.signal.as_ref() == Some(s)))
            .filter(|e| exp.reason.as_ref().is_none_or(|r| e.data.get("reason").and_then(|v| v.as_str()) == Some(r)))
            .filter(|e| exp.against.as_ref().is_none_or(|a| e.data.get("against").and_then(|v| v.as_str()) == Some(a)))
            .filter(|e| exp.changed.is_none_or(|c| e.data.get("changed").and_then(|v| v.as_bool()) == Some(c)))
            .filter(|e| {
                exp.prefab.as_ref().is_none_or(|p| {
                    e.data.get("prefab").and_then(|v| v.as_str()) == Some(p.as_str())
                        || e.entity.and_then(|id| world.get(id)).and_then(|x| x.prefab.as_deref()) == Some(p.as_str())
                })
            })
            .collect();
        let n = matching.len() as u64;
        if n >= exp.at_least && exp.at_most.is_none_or(|hi| n <= hi) {
            return None;
        }
        let mut what = format!("`{}` event(s)", kind.name());
        if let Some(e) = &exp.entity {
            what.push_str(&format!(" whose subject is `{e}`"));
        }
        if let Some(o) = &exp.other {
            what.push_str(&format!(" with other party `{o}`"));
        }
        if let Some(s) = &exp.signal {
            what.push_str(&format!(" with signal '{s}'"));
        }
        if let Some(r) = &exp.reason {
            what.push_str(&format!(" with reason '{r}'"));
        }
        if let Some(a) = &exp.against {
            what.push_str(&format!(" against '{a}'"));
        }
        if let Some(p) = &exp.prefab {
            what.push_str(&format!(" about prefab `{p}`"));
        }
        match exp.changed {
            Some(true) => what.push_str(" that changed something"),
            Some(false) => what.push_str(" that changed nothing"),
            None => {}
        }
        let bound = match exp.at_most {
            Some(0) => "no".to_string(),
            Some(hi) if exp.at_least == 0 => format!("at most {hi}"),
            Some(hi) => format!("{} to {hi}", exp.at_least),
            None => format!("at least {}", exp.at_least),
        };
        let mut d =
            Diagnostic::new(&codes::EXPECT_FAILED, format!("expected {bound} {what} before frame {frame}, found {n}"))
                .at(&def.src, exp.span)
                .hint(inspect_hint(exp.entity.as_deref()));
        for ev in matching.iter().take(3) {
            d = d.note(format!("[{}] {}", ev.frame, ev.message));
        }
        return Some(d);
    }

    if let Some(prefab) = &exp.prefab {
        let copies: Vec<&rwgpuengine_sim::Entity> =
            world.entities.iter().filter(|e| e.enabled && e.prefab.as_deref() == Some(prefab.as_str())).collect();
        let at = exp.pos.map(|p| [rwgpuengine_data::round_cell(p[0]), rwgpuengine_data::round_cell(p[1])]);
        let matching: Vec<&&rwgpuengine_sim::Entity> =
            copies.iter().filter(|e| at.is_none_or(|c| e.cell() == c)).collect();
        let n = matching.len() as u64;
        let held = match exp.count {
            Some(want) => n == want,
            None => n >= 1,
        };
        if held {
            return None;
        }
        let want = match exp.count {
            Some(c) => format!("{c}"),
            None => "at least 1".to_string(),
        };
        let place = at.map_or(String::new(), |c| format!(" at ({}, {})", c[0], c[1]));
        let mut d = Diagnostic::new(
            &codes::EXPECT_FAILED,
            format!("expected {want} enabled `{prefab}`{place} at frame {frame}, found {n}"),
        )
        .at(&def.src, exp.span)
        .hint(inspect_hint(None));
        let cells: Vec<String> =
            copies.iter().map(|e| format!("{} at ({}, {})", e.label(), e.cell()[0], e.cell()[1])).collect();
        if cells.is_empty() {
            d = d.note(format!("no enabled `{prefab}` exists at frame {frame}"));
        } else {
            d = d.note(format!("enabled `{prefab}`: {}", cells.join(", ")));
        }
        let refused: Vec<_> = world
            .events
            .all()
            .iter()
            .filter(|e| {
                e.frame < frame
                    && e.kind == EventKind::Blocked
                    && e.data.get("prefab").and_then(|v| v.as_str()) == Some(prefab.as_str())
            })
            .collect();
        for ev in refused.iter().rev().take(3).rev() {
            d = d.note(format!("[{}] {}", ev.frame, ev.message));
        }
        return Some(d);
    }

    let name = exp.entity.as_deref()?;
    let Some(e) = world.by_name(name) else {
        if session.scene.traffic.as_ref().is_some_and(|t| t.owns_entity_name(name)) {
            return Some(
                Diagnostic::new(
                    &codes::EXPECT_FAILED,
                    format!("expected traffic entity `{name}` at frame {frame}, but it has not handed over to physics"),
                )
                .at(&def.src, exp.span)
                .hint(inspect_hint(None)),
            );
        }
        return Some(
            Diagnostic::new(&codes::UNKNOWN_ENTITY, format!("[[expect]] names unknown entity `{name}`"))
                .at(&def.src, exp.span),
        );
    };
    let mut problems = Vec::new();
    if let Some(p) = exp.pos
        && (0..3).any(|i| (p[i] - e.pos[i]).abs() > 1e-4)
    {
        problems.push(format!("pos = {} (found {})", fmt_pos(p), fmt_pos(e.pos)));
    }
    // A free thing's point and heading, exactly (ADR 0035): the numbers
    // `inspect` prints read back as the same `f64`.
    if let Some(want) = exp.at {
        match &e.free {
            Some(f) if f.at == want => {}
            Some(f) => problems.push(format!("at = {} (found {})", fmt_point(want), fmt_point(f.at))),
            None => problems.push(format!("at = {} (it stands on cells, at pos {})", fmt_point(want), fmt_pos(e.pos))),
        }
    }
    if let Some(want) = exp.heading {
        match &e.free {
            Some(f) if f.heading == want => {}
            Some(f) => problems.push(format!("heading = {want} (found {})", f.heading)),
            None => problems.push(format!("heading = {want} (it stands on cells, turned {})", u32::from(e.turn) * 90)),
        }
    }
    if let Some(v) = exp.enabled
        && v != e.enabled
    {
        problems.push(format!("enabled = {v} (found {})", e.enabled));
    }
    if let Some(v) = exp.solid
        && v != e.solid
    {
        problems.push(format!("solid = {v} (found {})", e.solid));
    }
    for (k, v) in &exp.props {
        match e.props.get(k) {
            Some(actual) if actual.same(v) => {}
            Some(actual) => problems.push(format!("props.{k} = {} (found {})", v.literal(), actual.literal())),
            None => problems.push(format!("props.{k} = {} (not set)", v.literal())),
        }
    }
    for (k, v) in &exp.props_at_least {
        let Some(want) = v.as_num() else { continue };
        match e.props.get(k) {
            Some(actual) => match actual.as_num() {
                Some(got) if got >= want => {}
                _ => problems.push(format!("props.{k} >= {} (found {})", v.literal(), actual.literal())),
            },
            None => problems.push(format!("props.{k} >= {} (not set)", v.literal())),
        }
    }
    for (k, v) in &exp.props_at_most {
        let Some(want) = v.as_num() else { continue };
        match e.props.get(k) {
            Some(actual) => match actual.as_num() {
                Some(got) if got <= want => {}
                _ => problems.push(format!("props.{k} <= {} (found {})", v.literal(), actual.literal())),
            },
            None => problems.push(format!("props.{k} <= {} (not set)", v.literal())),
        }
    }
    if exp.speed_min.is_some() || exp.speed_max.is_some() {
        match &e.body {
            Some(b) => {
                let speed = b.speed();
                if let Some(lo) = exp.speed_min
                    && speed < lo
                {
                    problems.push(format!("speed >= {lo} (found {speed:.3})"));
                }
                if let Some(hi) = exp.speed_max
                    && speed > hi
                {
                    problems.push(format!("speed <= {hi} (found {speed:.3})"));
                }
            }
            None => problems.push("speed (it has no body)".to_string()),
        }
    }
    if let Some(want) = &exp.text {
        match e.label_text() {
            Some(shown) if &shown == want => {}
            Some(shown) => problems.push(format!("text = {want:?} (shown: {shown:?})")),
            None => problems.push(format!("text = {want:?} (it has no label)")),
        }
    }
    if problems.is_empty() {
        return None;
    }
    let mut d =
        Diagnostic::new(&codes::EXPECT_FAILED, format!("expected `{name}` {} at frame {frame}", problems.join(", ")))
            .at(&def.src, exp.span)
            .hint(inspect_hint(Some(name)));
    let recent: Vec<_> = world.events.about(e.id).filter(|ev| ev.frame < frame).collect();
    for ev in recent.iter().rev().take(3).rev() {
        d = d.note(format!("frame {}: {}", ev.frame, ev.message));
    }
    if recent.is_empty() {
        d = d.note(format!("no events involve `{name}` before frame {frame}"));
    }
    Some(d)
}
