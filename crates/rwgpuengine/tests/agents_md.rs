//! The examples of the section "Game code in Rust" of the AGENTS.md that
//! `rwgpu new` writes into a project: `rwgpuengine_cli::docs` takes the text
//! between the markers from this file, which `cargo test` compiles and runs,
//! so the code an agent copies from there builds and passes.

// agents-md: system
use rwgpuengine::{Game, Phase, Step, System, Way};

/// Every enabled `walker` walks along the roads to the market, a cell every 10 steps.
pub struct Walkers;

impl System for Walkers {
    const NAME: &'static str = "walkers"; // what [scene] systems lists
    const RUNS: Phase = Phase::AfterMovement; // AfterInput, AfterMovement or AfterSignals

    fn step(&self, world: &mut Step) {
        if !world.frame().is_multiple_of(10) {
            return; // a cell every 10 steps
        }
        let Some(market) = world.find("market") else { return };
        let doors = world.roads().beside(market); // the road cells beside the market
        for id in world.with("walker") {
            // enabled copies of a prefab, in id order
            let here = world.cell(id); // read first: `roads()` holds `world` while it answers
            match world.roads().toward(here, &doors) {
                Way::Next(cell) => world.put(id, cell),
                Way::Here => world.say(id, "arrives"), // a `custom` event a playtest can expect
                Way::NoWay | Way::Cut => world.say(id, "waits"),
            }
        }
    }
}

pub fn game() -> Game {
    Game::new("my-game").roads(&["road"]).system(Walkers)
}

rwgpuengine::web_module!(game); // the game's web module runs this code
// agents-md: end

// agents-md: test
#[test]
fn a_walker_steps_toward_the_market() {
    use rwgpuengine::testing::{TestWorld, call};
    let scene = r##"
[scene]
name = "street"
systems = ["walkers"]

[ground]
size = [8, 3]

[[entity]]
prefab = "road"
cells = [[0, 1], [1, 1], [2, 1], [3, 1], [4, 1]]

[[entity]]
name = "market"
prefab = "market"
pos = [5, 0]

[[entity]]
name = "ann"
prefab = "walker"
pos = [0, 1]
"##;
    // Prefabs written here; `.prefabs_from(env!("CARGO_MANIFEST_DIR"))` takes the project's own.
    let mut s = TestWorld::new(scene)
        .prefab("road", "tile = { color = \"#9a9488\" }")
        .prefab("market", "footprint = [2, 3]\nblock = { color = \"#c0533a\", height = 1.0 }")
        .prefab("walker", "sprite = { shape = \"circle\", color = \"#2f6fb0\", size = [12, 16] }")
        .start(game());
    let ann = s.world.find("ann").unwrap();
    call(&Walkers, &mut s.world); // one system, once, at frame 0
    assert_eq!(s.world.get(ann).unwrap().cell(), [1, 1]);
    for frame in [10, 20, 30] {
        s.world.frame = frame;
        call(&Walkers, &mut s.world);
    }
    assert_eq!(s.world.get(ann).unwrap().cell(), [4, 1], "at the market's door");
    s.world.frame = 40;
    call(&Walkers, &mut s.world);
    let said = s.world.events.all().iter().any(|e| e.entity == Some(ann) && e.signal.as_deref() == Some("arrives"));
    assert!(said, "ann says `arrives` at the door");
}
// agents-md: end
