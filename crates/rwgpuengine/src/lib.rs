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
#[cfg(feature = "city")]
pub use rwgpuengine_sim::{
    CityCarView, CityLot, CityLots, CityRoute, CityTraffic, CityTrafficAudit, CityTrafficStats, CityZone,
    ComponentInfo, DEFAULT_DRAWN_CAP, DEFAULT_GREEN_SECONDS, DEFAULT_ROUTES_PER_STEP, LaneKey, MAX_DRAWN_CAP,
    Population, PopulationStats, PopulationUse, ROAD_DIRS, RoadEdge, RoadGraph, RoadLane, RoadNode, RouteOutcome,
    RouteTicket, TimedTrip, TripStart, edge_cost,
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

        /// Load a project's `rwgpu.toml`, `scenes/*.toml`, and `prefabs/*.toml`
        /// from `project` (`env!("CARGO_MANIFEST_DIR")` in a game's own tests),
        /// preserving its `[sim] seed`, `[display]`, and `main_scene` without
        /// reading `tests/`.
        #[cfg(not(target_arch = "wasm32"))]
        pub fn from_project(project: &str) -> TestWorld {
            let root = std::path::Path::new(project);
            let mut vfs = Vfs::new();
            let rwgpu = root.join("rwgpu.toml");
            let text = std::fs::read_to_string(&rwgpu).unwrap_or_else(|e| panic!("{}: {e}", rwgpu.display()));
            vfs.insert("rwgpu.toml", text);
            for sub in ["scenes", "prefabs"] {
                let dir = root.join(sub);
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    let mut paths: Vec<_> = rd
                        .filter_map(Result::ok)
                        .map(|f| f.path())
                        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
                        .collect();
                    paths.sort();
                    for path in paths {
                        let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or_default();
                        let body = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                        vfs.insert(format!("{sub}/{name}.toml"), body);
                    }
                }
            }
            TestWorld { vfs }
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

    /// Hold a touch at frame pixel `(x, y)` for `n` steps (`held_taps`) and
    /// release on the next step (firing `taps` on release, matching the
    /// players and playtest `tap = [x, y], for = n`). Takes `n + 1` steps for
    /// `n >= 1`.
    pub fn hold_tap(session: &mut Session, x: f32, y: f32, n: u64) {
        if n == 0 {
            return;
        }
        for _ in 0..n {
            session.step(&LiveInput { held_taps: vec![(x, y)], ..LiveInput::default() });
        }
        session.step(&LiveInput { taps: vec![(x, y)], ..LiveInput::default() });
    }

    pub use rwgpuengine_runtime::Recorder;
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
                let sum = world.int(p, "tap_frames").unwrap_or(0) + (world.frame() as i64 + 1);
                world.set(p, "tap_frames", sum);
            }
            if !world.input().held_taps.is_empty() {
                let n = world.int(p, "held_taps").unwrap_or(0) + world.input().held_taps.len() as i64;
                world.set(p, "held_taps", n);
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
props = { confirms = 0, up_presses = 0, up_down = 0, right_down = 0, taps = 0, tap_frames = 0, held_taps = 0 }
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

    #[test]
    fn hold_tap_taps_on_release_and_recorder_replays_it_identically() {
        let mut s = TestWorld::new(SCENE).start(Game::new("t").system(CountPresses));
        let mut rec = Recorder::new();
        rec.idle(&mut s, 2);
        // Frames 2..6 hold (4 steps), frame 6 releases and fires the tap.
        rec.hold_tap(&mut s, 120.0, 90.0, 4);
        rec.idle(&mut s, 2);
        let p = s.world.find("player").unwrap();
        let e = s.world.get(p).unwrap();
        assert_eq!(e.props.get("held_taps"), Some(&crate::PropValue::Int(4)));
        assert_eq!(e.props.get("taps"), Some(&crate::PropValue::Int(1)));
        // Release occurred on frame 6 (stored as frame + 1 = 7), NOT on start frame 2.
        assert_eq!(e.props.get("tap_frames"), Some(&crate::PropValue::Int(7)));

        let end_frame = s.frame();
        let live_hash = s.hash_hex();
        let toml = rec.to_playtest_toml("scenes/test.toml", "Held tap release", end_frame);
        assert_eq!(toml.matches("tap = [120, 90]").count(), 1, "release tap must not duplicate:\n{toml}");
        assert!(toml.contains("frame = 2\ntap = [120, 90]\nfor = 4"), "{toml}");

        let mut direct = TestWorld::new(SCENE).start(Game::new("t").system(CountPresses));
        super::testing::steps(&mut direct, 2);
        super::testing::hold_tap(&mut direct, 120.0, 90.0, 4);
        super::testing::steps(&mut direct, 2);
        assert_eq!(direct.hash_hex(), live_hash);

        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"test\"\nmain_scene = \"scenes/test.toml\"\n");
        vfs.insert("scenes/test.toml", SCENE);
        vfs.insert("tests/held.toml", &toml);
        let run = run_playtest(&vfs, "tests/held.toml", Game::new("t").system(CountPresses)).unwrap();
        assert!(run.failures.is_empty(), "{:#?}", run.failures);
        assert_eq!(run.state_hash, live_hash);
    }
}
