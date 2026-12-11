//! `engine_today [roads|traffic|all]`: what the engine gives a city builder today, at its sizes.
//!
//! - roads: a grid builder's city (ADR 0031, ADR 0034): road prefabs on 8 m cells as a player lays
//!   them, game code's road fields (`World::way`), houses spawned with `place = { touching = ["road"] }`,
//!   and a step of a world of still entities.
//! - traffic: the open world's lane traffic (ADR 0040) on a district at a city builder's counts.

use std::time::Instant;

use rwgpuengine_core::hash::hex;
use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{SceneDef, SceneLoader, Vfs};
use rwgpuengine_sim::{InputFrame, NoSystems, Step, Way, World};

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

const PITCH: i32 = 8;

/// A grid builder's project: roads drawn every 8 cells over `side` x `side` cells, as entities.
fn road_city(blocks: i32) -> (Vfs, i32, usize) {
    let side = blocks * PITCH + 1;
    let mut scene = format!("[scene]\nname = \"city\"\n\n[ground]\nsize = [{side}, {side}]\n");
    let mut roads = 0;
    for y in 0..side {
        for x in 0..side {
            if x % PITCH == 0 || y % PITCH == 0 {
                scene.push_str(&format!("\n[[entity]]\nprefab = \"road\"\npos = [{x}, {y}]\n"));
                roads += 1;
            }
        }
    }
    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"city\"\n");
    vfs.insert("scenes/main.toml", scene);
    vfs.insert(
        "prefabs/road.toml",
        "doc = \"A road cell.\"\n\n[[shape]]\nkind = \"box\"\nsize = [1, 1, 0.0625]\ncolor = \"#9a9488\"\n",
    );
    vfs.insert(
        "prefabs/house.toml",
        "doc = \"A house of 2 x 2 cells beside a road.\"\nfootprint = [2, 2]\nsolid = true\nplace = { touching = [\"road\"] }\n\n[[shape]]\nkind = \"box\"\nsize = [2, 2, 1]\ncolor = \"#e8d8b0\"\n",
    );
    (vfs, side, roads)
}

fn load(vfs: &Vfs, code_prefabs: &[String]) -> SceneDef {
    let mut loader = SceneLoader::new(vfs);
    let mut scene = loader.load_scene("scenes/main.toml").unwrap_or_else(|| panic!("{:?}", loader.diags));
    assert!(loader.code_templates(&mut scene, code_prefabs), "{:?}", loader.diags);
    scene
}

fn roads_part() {
    println!("\n## the grid builder's roads, at a city's size (cells of 8 m)");
    println!(
        "| blocks | cells | road entities | load and check | world built | first road field | the same field, kept | a field after a road changes | fields a step can make (E0306 at 200,000 cells) | houses spawned / tried | a spawn tried | a step, still world | entities | state hash |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for blocks in [16, 32, 64] {
        let (vfs, side, roads) = road_city(blocks);
        let t = Instant::now();
        let scene = load(&vfs, &["house".to_string(), "road".to_string()]);
        let t_load = ms(t);
        let t = Instant::now();
        let mut world = World::new(&scene, 7);
        let t_world = ms(t);
        world.set_roads(&["road"]);
        let goal = [[side - 1, side - 1]];
        let t = Instant::now();
        let first = world.way([0, 0], &goal);
        let t_first = ms(t);
        assert!(matches!(first, Way::Next(_)), "{first:?}");
        let t = Instant::now();
        for _ in 0..1000 {
            world.way([PITCH, 0], &goal);
        }
        let t_kept = ms(t) / 1000.0;
        // Houses on lots beside the roads, as a growth rule would spawn them.
        let input = InputFrame::default();
        let mut rng = Rng::new(3);
        let tries = 20_000;
        let mut built = 0;
        let t = Instant::now();
        {
            let mut step = Step::new(&mut world, &input, "spike");
            for _ in 0..tries {
                let bx = rng.below(blocks as u32) as i32;
                let by = rng.below(blocks as u32) as i32;
                let k = rng.below(3) as i32;
                let cell = [bx * PITCH + 1 + k * 2, by * PITCH + 1];
                if step.spawn("house", cell).is_ok() {
                    built += 1;
                }
            }
        }
        let t_spawn = ms(t) * 1e3 / tries as f64;
        // A road laid: every field is made again when next asked.
        {
            let mut step = Step::new(&mut world, &input, "spike");
            let _ = step.spawn_unchecked("road", [1, 0]);
        }
        let t = Instant::now();
        world.way([0, 0], &goal);
        let t_changed = ms(t);
        let mut v = Vec::new();
        for _ in 0..200 {
            let t = Instant::now();
            world.tick(&input, &mut NoSystems);
            v.push(ms(t));
        }
        let t_step = median(v);
        println!(
            "| {blocks} x {blocks} | {side} x {side} | {roads} | {t_load:.0} ms | {t_world:.1} ms | {t_first:.2} ms | {:.1} us | {t_changed:.2} ms | {} | {built} / {tries} | {t_spawn:.1} us | {t_step:.3} ms | {} | {} |",
            t_kept * 1e3,
            200_000 / roads,
            world.entities.len(),
            hex(world.state_hash())
        );
    }
}

fn traffic_part() {
    println!("\n## the open world's traffic (ADR 0040), on a district at a city builder's counts");
    println!(
        "| blocks | lots (buildings) | lanes | cars | people | load and build | a step: median | slowest of 300 | state hash |"
    );
    println!("|---|---|---|---|---|---|---|---|---|");
    for (blocks, cars, people) in [
        ([6u32, 5u32], 120u32, 300u32),
        ([40, 30], 10_000, 10_000),
        ([40, 30], 20_000, 50_000),
        ([96, 80], 20_000, 50_000),
    ] {
        let scene = format!(
            "[scene]\nname = \"traffic\"\n\n[district]\nname = \"City\"\nseed = 7\nblocks = [{}, {}]\nrepeat = [6, 5]\nblock = [76.8, 57.6]\nstreet = 14.0\npavement = 3.0\n\n[[zone]]\nkind = \"rowhouses\"\nfrom = [0, 0]\nto = [5, 4]\n\n[[zone]]\nkind = \"shops\"\nfrom = [1, 1]\nto = [4, 2]\n\n[[zone]]\nkind = \"offices\"\nfrom = [2, 2]\nto = [3, 3]\n\n[traffic]\ncars = {cars}\npeople = {people}\ngreen_seconds = 12.0\nspeed = 9.0\nwalk_speed = 1.4\nseed = 19\n",
            blocks[0], blocks[1]
        );
        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"traffic\"\ntemplate = \"open-world\"\n");
        vfs.insert("scenes/main.toml", scene);
        let t = Instant::now();
        let def = load(&vfs, &[]);
        let mut w = World::new(&def, 7);
        let t_build = ms(t);
        let input = InputFrame::default();
        for _ in 0..60 {
            w.tick(&input, &mut NoSystems);
        }
        let mut v = Vec::new();
        for _ in 0..300 {
            let t = Instant::now();
            w.tick(&input, &mut NoSystems);
            v.push(ms(t));
        }
        let slowest = v.iter().cloned().fold(0.0, f64::max);
        let dw = w.district.as_ref().unwrap();
        let tw = w.traffic.as_ref().unwrap();
        println!(
            "| {} x {} | {} | {} | {} | {} | {t_build:.0} ms | {:.3} ms | {slowest:.3} ms | {} |",
            blocks[0],
            blocks[1],
            dw.lots.len(),
            dw.lanes.len(),
            tw.cars.len(),
            tw.people.len(),
            median(v),
            hex(w.state_hash())
        );
    }
}

fn main() {
    let what = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    if what == "all" || what == "roads" {
        roads_part();
    }
    if what == "all" || what == "traffic" {
        traffic_part();
    }
}
