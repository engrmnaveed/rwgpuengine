//! `rwgpuengine` — the one crate a game with Rust code depends on (ADR 0034).
//!
//! A game's code is systems, each at a named place of the step, gathered in
//! a [`Game`]. The game's crate keeps its `Cargo.toml` in the project's
//! folder, beside `rwgpu.toml`, and has three parts:
//!
//! ```no_run
//! // src/lib.rs: the systems, and the game that gathers them.
//! use rwgpuengine::{Game, Phase, Step, System};
//!
//! pub struct Drift;
//!
//! impl System for Drift {
//!     const NAME: &'static str = "drift";
//!     const RUNS: Phase = Phase::AfterMovement;
//!     fn step(&self, world: &mut Step) {
//!         for id in world.with("leaf") {
//!             let [x, y] = world.cell(id);
//!             if world.frame() % 30 == 0 && world.inside([x + 1, y]) {
//!                 world.put(id, [x + 1, y]);
//!             }
//!         }
//!     }
//! }
//!
//! pub fn game() -> Game {
//!     Game::new("leaves").system(Drift)
//! }
//!
//! // The web module: the page calls this first (`cargo build --target wasm32-unknown-unknown`).
//! rwgpuengine::web_module!(game);
//!
//! // src/main.rs: the game's own command, `rwgpu` with the game inside.
//! fn main() {
//!     rwgpuengine::main(game)
//! }
//! ```
//!
//! A scene runs the systems it names: `[scene] systems = ["drift"]`. The
//! game's command is the whole of `rwgpu` (`cargo run -- test .`), and its
//! `test` also runs every playtest in the game's web module and compares the
//! state hashes. [`testing`] builds a small world from text for a unit test.

pub use rwgpuengine_core::math;
pub use rwgpuengine_core::rng::Rng;
#[cfg(feature = "open-world")]
pub use rwgpuengine_data::ZoneKind;
pub use rwgpuengine_data::{Action, CameraMove, CameraView, PropValue};
pub use rwgpuengine_runtime::{LiveInput, Session};
pub use rwgpuengine_sim::code::{Game, Phase, Roads, Step, System};
pub use rwgpuengine_sim::world::{Body, Free};
pub use rwgpuengine_sim::{
    ActionSet, Entity, EntityId, EventKind, Hit, InputFrame, Refusal, SoundItem, SoundList, Tap, Way, World,
};
#[cfg(feature = "open-world")]
pub use rwgpuengine_sim::{
    Crossing, DistrictWorld, EmptyLot, Lane, LotCollider, PostCollider, TrafficAudit, TrafficCar, TrafficPerson,
    TrafficStats, TrafficWorld,
};

/// The game's own command: the engine's whole command line (`rwgpu`) with
/// the game's systems in every session. Call it from `main`.
#[cfg(not(target_arch = "wasm32"))]
pub fn main(game: fn() -> Game) -> ! {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(rwgpuengine_cli::main_with(args, &game))
}

/// The game's web module (wasm32): the CPU web player with the game's
/// systems. The page calls `rwgpu_use_game`, which [`web_module!`] writes.
#[cfg(target_arch = "wasm32")]
pub mod web {
    pub use rwgpuengine_web::use_game;
}

/// Write the function a game's web module exports so that the page runs the
/// game's code: `rwgpuengine::web_module!(game);` in the game's `lib.rs`. It
/// is compiled only for wasm32.
#[macro_export]
macro_rules! web_module {
    ($game:path) => {
        /// Called by the page before anything else: every session runs the
        /// game's code.
        #[cfg(target_arch = "wasm32")]
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub extern "C" fn rwgpu_use_game() {
            $crate::web::use_game($game);
        }
    };
}

/// For a game's unit tests: a small world from text, with the game's code,
/// and one system called on it.
pub mod testing {
    use rwgpuengine_data::Vfs;
    use rwgpuengine_runtime::{LiveInput, Session, SessionConfig};

    use crate::{Game, InputFrame, Step, System, World};

    /// A project in memory: a scene's text, the prefabs it uses, and the
    /// game's code. [`TestWorld::start`] loads it as `rwgpu` would.
    #[derive(Debug, Default)]
    pub struct TestWorld {
        vfs: Vfs,
    }

    impl TestWorld {
        /// A project whose main scene is `scene` (a scene file's text).
        pub fn new(scene: &str) -> TestWorld {
            let mut vfs = Vfs::new();
            vfs.insert("rwgpu.toml", "[project]\nname = \"test\"\nmain_scene = \"scenes/test.toml\"\n");
            vfs.insert("scenes/test.toml", scene);
            TestWorld { vfs }
        }

        /// The project's template (ADR 0033), for a game of another than the
        /// grid builder: `template("open-world")` for one with bodies or a
        /// `[look]` (ADR 0037).
        pub fn template(mut self, name: &str) -> TestWorld {
            let project =
                format!("[project]\nname = \"test\"\nmain_scene = \"scenes/test.toml\"\ntemplate = \"{name}\"\n");
            self.vfs.insert("rwgpu.toml", project);
            self
        }

        /// Add a prefab file: `prefab("house", "footprint = [2, 2]\n...")`.
        pub fn prefab(mut self, name: &str, text: &str) -> TestWorld {
            self.vfs.insert(format!("prefabs/{name}.toml"), text);
            self
        }

        /// Add every prefab of a project's folder (`env!("CARGO_MANIFEST_DIR")`
        /// in a game's own tests), so a test scene uses the game's buildings.
        #[cfg(not(target_arch = "wasm32"))]
        pub fn prefabs_from(mut self, project: &str) -> TestWorld {
            let dir = std::path::Path::new(project).join("prefabs");
            let mut names: Vec<_> = std::fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
                .filter_map(Result::ok)
                .map(|f| f.path())
                .filter(|p| p.extension().is_some_and(|x| x == "toml"))
                .collect();
            names.sort();
            for path in names {
                let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or_default().to_string();
                let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                self.vfs.insert(format!("prefabs/{name}.toml"), text);
            }
            self
        }

        /// Load it with the game's code, as the game's command would.
        ///
        /// # Panics
        /// With every diagnostic, when it does not load.
        pub fn start(self, game: Game) -> Session {
            match Session::load(&self.vfs, &SessionConfig::default(), game) {
                Ok(s) => s,
                Err(diags) => {
                    let text: Vec<String> = diags.iter().map(|d| d.render_human()).collect();
                    panic!("the test world does not load:\n{}", text.join("\n"))
                }
            }
        }

        /// Load a playtest TOML script (such as one emitted by [`Recorder::to_playtest_toml`]
        /// targeting `"scenes/test.toml"`) against this test world.
        ///
        /// # Panics
        /// With every diagnostic, when the world or playtest does not load.
        pub fn start_playtest(mut self, playtest_toml: &str, game: Game) -> Session {
            self.vfs.insert("tests/_recorded.toml", playtest_toml);
            let cfg = SessionConfig {
                scene: Some("scenes/test.toml".into()),
                script: Some("tests/_recorded.toml".into()),
                ..SessionConfig::default()
            };
            match Session::load(&self.vfs, &cfg, game) {
                Ok(s) => s,
                Err(diags) => {
                    let text: Vec<String> = diags.iter().map(|d| d.render_human()).collect();
                    panic!("the test playtest does not load:\n{}", text.join("\n"))
                }
            }
        }
    }

    /// Call one system once on `world`, as the step would at its phase, with
    /// no input.
    pub fn call<S: System>(system: &S, world: &mut World) {
        Step::run(system, world, &InputFrame::default());
    }

    /// [`call`] with this step's input: a system that reads taps or actions.
    pub fn call_with<S: System>(system: &S, world: &mut World, input: &InputFrame) {
        Step::run(system, world, input);
    }

    /// The input of one tap that hit entity `id` (what a tap on its picture
    /// gives a system).
    pub fn tap_on(id: crate::EntityId) -> InputFrame {
        InputFrame { taps: vec![crate::Tap { hit: Some(id), ..crate::Tap::default() }], ..InputFrame::default() }
    }

    /// The input of one tap on the ground cell `cell`, where no entity was hit.
    pub fn tap_ground(cell: [i32; 2]) -> InputFrame {
        InputFrame { taps: vec![crate::Tap { ground: Some(cell), ..crate::Tap::default() }], ..InputFrame::default() }
    }

    /// Take `n` whole steps: every running system at its phase, and the rules.
    pub fn steps(session: &mut Session, n: u64) {
        for _ in 0..n {
            session.step(&LiveInput::default());
        }
    }

    /// Take one step with `keys` pressed (and down), as a playtest's
    /// `[[input]] press` does (e.g. pressing `Confirm` to board or exit a car).
    pub fn press(session: &mut Session, keys: &[crate::Action]) {
        let mut set = crate::ActionSet::EMPTY;
        for k in keys {
            set.insert(*k);
        }
        session.step(&LiveInput { pressed: set, down: set, ..LiveInput::default() });
    }

    /// `n` steps of the whole session with `keys` held down, pressing them on
    /// the first step just as a playtest's `[[input]] hold` with `for = n` does.
    pub fn hold(session: &mut Session, keys: &[crate::Action], n: u64) {
        let mut down = crate::ActionSet::EMPTY;
        for k in keys {
            down.insert(*k);
        }
        for i in 0..n {
            let pressed = if i == 0 { down } else { crate::ActionSet::EMPTY };
            session.step(&LiveInput { pressed, down, ..LiveInput::default() });
        }
    }

    /// `n` steps holding a touch at frame pixel `(x, y)` (firing a tap on the
    /// first step and `held_taps` across all `n` steps, as `tap = [x, y], for = n`).
    pub fn hold_tap(session: &mut Session, x: f32, y: f32, n: u64) {
        for i in 0..n {
            let taps = if i == 0 { vec![(x, y)] } else { Vec::new() };
            session.step(&LiveInput { taps, held_taps: vec![(x, y)], ..LiveInput::default() });
        }
    }

    #[derive(Clone, Debug)]
    struct RecordedStep {
        frame: u64,
        pressed: crate::ActionSet,
        down: crate::ActionSet,
        taps: Vec<(f32, f32)>,
        held_taps: Vec<(f32, f32)>,
    }

    /// Records inputs played against a [`Session`] (by keys, taps, camera moves,
    /// or a game's own test autopilot) and emits valid playtest `[[input]]` TOML
    /// that replays to the exact same state hash and camera.
    #[derive(Clone, Debug, Default)]
    pub struct Recorder {
        frames: Vec<RecordedStep>,
        cameras: Vec<(u64, crate::CameraMove)>,
        prev_down: crate::ActionSet,
        prev_frame: Option<u64>,
    }

    impl Recorder {
        /// Start a fresh recording.
        pub fn new() -> Recorder {
            Recorder::default()
        }

        /// Step `session` with `live` and record this step's input.
        pub fn step(&mut self, session: &mut Session, live: &LiveInput) {
            let frame = session.frame();
            let down = live.down.union(live.pressed);
            self.frames.push(RecordedStep {
                frame,
                pressed: live.pressed,
                down,
                taps: live.taps.clone(),
                held_taps: live.held_taps.clone(),
            });
            self.prev_down = down;
            self.prev_frame = Some(frame);
            session.step(live);
        }

        /// Convenience for key-driven loops and autopilots: hold `down` (pressing
        /// any key that was not down on the immediately preceding recorded step)
        /// plus any explicit one-step `extra_press` actions.
        pub fn step_down(&mut self, session: &mut Session, down: &[crate::Action], extra_press: &[crate::Action]) {
            let frame = session.frame();
            let contiguous = self.prev_frame.is_some_and(|pf| pf + 1 == frame);
            let mut d = crate::ActionSet::EMPTY;
            let mut p = crate::ActionSet::EMPTY;
            for &a in down {
                d.insert(a);
                if !contiguous || !self.prev_down.contains(a) {
                    p.insert(a);
                }
            }
            for &a in extra_press {
                d.insert(a);
                p.insert(a);
            }
            self.step(session, &LiveInput { pressed: p, down: d, ..LiveInput::default() });
        }

        /// Record one step with `keys` pressed (and down).
        pub fn press(&mut self, session: &mut Session, keys: &[crate::Action]) {
            let mut set = crate::ActionSet::EMPTY;
            for &k in keys {
                set.insert(k);
            }
            self.step(session, &LiveInput { pressed: set, down: set, ..LiveInput::default() });
        }

        /// Record `n` steps holding `keys` (pressed on the first step).
        pub fn hold(&mut self, session: &mut Session, keys: &[crate::Action], n: u64) {
            let mut down = crate::ActionSet::EMPTY;
            for &k in keys {
                down.insert(k);
            }
            for i in 0..n {
                let pressed = if i == 0 { down } else { crate::ActionSet::EMPTY };
                self.step(session, &LiveInput { pressed, down, ..LiveInput::default() });
            }
        }

        /// Record `n` idle steps with no input.
        pub fn idle(&mut self, session: &mut Session, n: u64) {
            let empty = LiveInput::default();
            for _ in 0..n {
                self.step(session, &empty);
            }
        }

        /// Record one step with a tap at frame pixel `(x, y)`.
        pub fn tap(&mut self, session: &mut Session, x: f32, y: f32) {
            self.step(session, &LiveInput { taps: vec![(x, y)], ..LiveInput::default() });
        }

        /// Record `n` steps holding a touch at frame pixel `(x, y)`.
        pub fn hold_tap(&mut self, session: &mut Session, x: f32, y: f32, n: u64) {
            for i in 0..n {
                let taps = if i == 0 { vec![(x, y)] } else { Vec::new() };
                self.step(session, &LiveInput { taps, held_taps: vec![(x, y)], ..LiveInput::default() });
            }
        }

        /// Apply and record a camera move at `session.frame()`.
        pub fn camera(&mut self, session: &mut Session, m: &crate::CameraMove) {
            self.cameras.push((session.frame(), *m));
            session.move_camera(m);
        }

        /// Format all recorded inputs as `[[input]]` TOML tables in frame order,
        /// coalescing consecutive held frames into `hold` / `for` tables.
        pub fn to_inputs_toml(&self) -> String {
            // (frame, order_within_frame, text)
            let mut entries: Vec<(u64, u8, String)> = Vec::new();
            for &(frame, m) in &self.cameras {
                let mut fields = Vec::new();
                if let Some(v) = m.view {
                    fields.push(format!("view = \"{}\"", v.name()));
                }
                if m.pan != [0.0, 0.0] {
                    fields.push(format!("pan = [{}, {}]", m.pan[0], m.pan[1]));
                }
                if m.turn != 0.0 {
                    fields.push(format!("turn = {}", m.turn));
                }
                if m.zoom != 1.0 {
                    fields.push(format!("zoom = {}", m.zoom));
                }
                if !fields.is_empty() {
                    entries.push((
                        frame,
                        0,
                        format!("[[input]]\nframe = {frame}\ncamera = {{ {} }}\n", fields.join(", ")),
                    ));
                }
            }
            for (ai, action) in crate::Action::ALL.into_iter().enumerate() {
                let name = action.name();
                let mut run: Option<(u64, u64)> = None; // (start_frame, len)
                let flush = |run: &mut Option<(u64, u64)>, out: &mut Vec<(u64, u8, String)>| {
                    if let Some((start, len)) = run.take() {
                        let text = if len == 1 {
                            format!("[[input]]\nframe = {start}\npress = \"{name}\"\n")
                        } else {
                            format!("[[input]]\nframe = {start}\nhold = \"{name}\"\nfor = {len}\n")
                        };
                        out.push((start, 1 + ai as u8, text));
                    }
                };
                for step in &self.frames {
                    if step.down.contains(action) {
                        match run {
                            Some((start, len)) if start + len == step.frame && !step.pressed.contains(action) => {
                                run = Some((start, len + 1));
                            }
                            _ => {
                                flush(&mut run, &mut entries);
                                run = Some((step.frame, 1));
                            }
                        }
                    } else {
                        flush(&mut run, &mut entries);
                    }
                }
                flush(&mut run, &mut entries);
            }
            let mut held_runs: Vec<(u64, u64, f32, f32)> = Vec::new();
            for step in &self.frames {
                let frame = step.frame;
                for &(x, y) in &step.held_taps {
                    if let Some(run) = held_runs
                        .iter_mut()
                        .rev()
                        .find(|r| r.0 + r.1 == frame && r.2.to_bits() == x.to_bits() && r.3.to_bits() == y.to_bits())
                    {
                        run.1 += 1;
                    } else {
                        held_runs.push((frame, 1, x, y));
                    }
                }
                for &(x, y) in &step.taps {
                    let covered = step
                        .held_taps
                        .iter()
                        .any(|&(hx, hy)| hx.to_bits() == x.to_bits() && hy.to_bits() == y.to_bits());
                    if !covered {
                        entries.push((frame, 10, format!("[[input]]\nframe = {frame}\ntap = [{x}, {y}]\n")));
                    }
                }
            }
            for (start, len, x, y) in held_runs {
                entries.push((start, 10, format!("[[input]]\nframe = {start}\ntap = [{x}, {y}]\nfor = {len}\n")));
            }
            entries.sort_by_key(|(f, ord, _)| (*f, *ord));
            let mut out = String::new();
            for (i, (_, _, block)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                out.push_str(&block);
            }
            out
        }

        /// Format a complete playtest TOML file (`[test]` header plus all recorded
        /// `[[input]]` tables).
        pub fn to_playtest_toml(&self, scene: &str, doc: &str, frames: u64) -> String {
            let mut out = format!("[test]\ndoc = {doc:?}\nscene = {scene:?}\nframes = {frames}\n");
            let inputs = self.to_inputs_toml();
            if !inputs.is_empty() {
                out.push('\n');
                out.push_str(&inputs);
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use rwgpuengine_data::Vfs;
    use rwgpuengine_runtime::run_playtest;

    use super::testing::{Recorder, TestWorld, hold, press};
    use super::{Action, CameraMove, CameraView, Game, LiveInput, Phase, Step, System};

    struct CountPresses;

    impl System for CountPresses {
        const NAME: &'static str = "count_presses";
        const RUNS: Phase = Phase::AfterInput;

        fn step(&self, world: &mut Step) {
            let Some(p) = world.find("player") else { return };
            if world.input().pressed.contains(Action::Confirm) {
                let n = world.int(p, "confirms").unwrap_or(0) + 1;
                world.set(p, "confirms", n);
            }
            if world.input().pressed.contains(Action::Up) {
                let n = world.int(p, "up_presses").unwrap_or(0) + 1;
                world.set(p, "up_presses", n);
            }
            if world.input().down.contains(Action::Up) {
                let n = world.int(p, "up_down").unwrap_or(0) + 1;
                world.set(p, "up_down", n);
            }
            if world.input().down.contains(Action::Right) {
                let n = world.int(p, "right_down").unwrap_or(0) + 1;
                world.set(p, "right_down", n);
            }
            if !world.input().taps.is_empty() {
                let n = world.int(p, "taps").unwrap_or(0) + world.input().taps.len() as i64;
                world.set(p, "taps", n);
            }
        }
    }

    const SCENE: &str = r##"
[scene]
name = "rec"
systems = ["count_presses"]

[ground]
size = [6, 6]

[[entity]]
name = "player"
pos = [2, 2]
block = { color = "#3090e0", height = 1 }
props = { confirms = 0, up_presses = 0, up_down = 0, right_down = 0, taps = 0 }
"##;

    #[test]
    fn press_and_hold_fire_pressed_edges_like_playtests() {
        let mut s = TestWorld::new(SCENE).start(Game::new("t").system(CountPresses));
        press(&mut s, &[Action::Confirm]);
        hold(&mut s, &[Action::Up], 5);
        // LiveInput is re-exported at the crate root.
        let mut live = LiveInput::default();
        live.pressed.insert(Action::Confirm);
        s.step(&live);
        let p = s.world.find("player").unwrap();
        let e = s.world.get(p).unwrap();
        assert_eq!(e.props.get("confirms"), Some(&crate::PropValue::Int(2)));
        assert_eq!(e.props.get("up_presses"), Some(&crate::PropValue::Int(1)));
        assert_eq!(e.props.get("up_down"), Some(&crate::PropValue::Int(5)));
    }

    #[test]
    fn recorder_emits_playtest_toml_that_replays_to_identical_state_and_camera() {
        let mut s = TestWorld::new(SCENE).start(Game::new("t").system(CountPresses));
        let mut rec = Recorder::new();
        rec.press(&mut s, &[Action::Confirm]);
        rec.hold(&mut s, &[Action::Up], 4);
        // Autopilot-style step_down overlapping Right while Up is already held, then re-pressing Confirm.
        for _ in 0..3 {
            rec.step_down(&mut s, &[Action::Up, Action::Right], &[]);
        }
        rec.step_down(&mut s, &[Action::Up], &[Action::Confirm]);
        rec.camera(
            &mut s,
            &CameraMove { view: Some(CameraView::Perspective), turn: 30.0, zoom: 1.5, pan: [1.0, -0.5] },
        );
        rec.tap(&mut s, 320.0, 240.0);
        rec.idle(&mut s, 3);
        let end_frame = s.frame();
        let live_hash = s.hash_hex();
        let live_cam = s.camera;

        let toml = rec.to_playtest_toml("scenes/test.toml", "Recorded round-trip", end_frame);
        assert!(toml.contains("press = \"confirm\""), "{toml}");
        assert!(toml.contains("hold = \"up\""), "{toml}");
        assert!(toml.contains("for = 8"), "contiguous Up across hold(4)+step_down(4) should coalesce:\n{toml}");
        assert!(toml.contains("hold = \"right\""), "{toml}");
        assert!(toml.contains("tap = [320, 240]"), "{toml}");
        assert!(toml.contains("camera = { view = \"perspective\", pan = [1, -0.5], turn = 30, zoom = 1.5 }"), "{toml}");

        // Replay the generated playtest TOML through the engine's real playtest runner.
        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"test\"\nmain_scene = \"scenes/test.toml\"\n");
        vfs.insert("scenes/test.toml", SCENE);
        vfs.insert("tests/recorded.toml", &toml);
        let run = run_playtest(&vfs, "tests/recorded.toml", Game::new("t").system(CountPresses))
            .unwrap_or_else(|d| panic!("recorded playtest failed to load: {d:#?}"));
        assert!(run.failures.is_empty(), "{:#?}", run.failures);
        assert_eq!(run.state_hash, live_hash, "recorded playtest must reach identical state hash");

        // Also check the session camera matches identically after replay.
        let mut replay = rwgpuengine_runtime::Session::load(
            &vfs,
            &rwgpuengine_runtime::SessionConfig { script: Some("tests/recorded.toml".into()), ..Default::default() },
            Game::new("t").system(CountPresses),
        )
        .unwrap();
        replay.run_to(end_frame);
        assert_eq!(replay.camera, live_cam);
    }
}
