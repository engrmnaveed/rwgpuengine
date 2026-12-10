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
pub use rwgpuengine_data::{Action, PropValue};
pub use rwgpuengine_runtime::Session;
pub use rwgpuengine_sim::code::{Game, Phase, Roads, Step, System};
pub use rwgpuengine_sim::world::{Body, Free};
pub use rwgpuengine_sim::{
    ActionSet, Entity, EntityId, EventKind, Hit, InputFrame, Refusal, SoundItem, SoundList, Tap, Way, World,
};
#[cfg(feature = "open-world")]
pub use rwgpuengine_sim::{
    Crossing, DistrictWorld, Lane, LotCollider, PostCollider, TrafficAudit, TrafficCar, TrafficPerson, TrafficStats,
    TrafficWorld,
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

    /// `n` steps of the whole session with `keys` held down, as a playtest's
    /// `[[input]] hold` holds them (a car driven by the arrow keys).
    pub fn hold(session: &mut Session, keys: &[crate::Action], n: u64) {
        let mut down = crate::ActionSet::EMPTY;
        for k in keys {
            down.insert(*k);
        }
        let live = LiveInput { down, ..LiveInput::default() };
        for _ in 0..n {
            session.step(&live);
        }
    }
}
