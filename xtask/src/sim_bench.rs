//! `cargo xtask sim-bench`: what one simulation step costs as the world
//! grows (ADR 0026). Four generated worlds, each asking one kind of
//! question many times:
//!
//! - `town`: the 3D study's town (proposal 3.5), `n` actors on every other
//!   cell that each try one step per frame. "Is this cell free?"
//! - `bare`: the same town with no ground.
//! - `plates`: `n / 2` plates and `n / 2` wanderers. "Who stands on me?",
//!   and a signal for every answer that changed.
//! - `wired`: the same plates, each with a name and a `[[connect]]` of its
//!   own instead of one `from_prefab` for all. "Who listens to this signal?"
//! - `build`: `n` trees, a job that counts them, and 64 taps on the ground
//!   every frame that each try to place a hut. "Is there room?" and "how
//!   many are there?"
//! - `bodies`: `n` bodies (ADR 0038), half cars and half people, on the
//!   streets of a district of solid blocks, as the study's spike drove them:
//!   what each wants drawn again every 40 steps, outside the timed step.
//!   "What does this body touch?"
//!
//! The worlds are built from definitions. With `--loader` they are made from
//! their scene text instead, through the loader (`load-bench` writes the same
//! scenes): the state hash printed is then the same (ADR 0028).
//!
//! Events are written as a game runs by default (ADR 0027): the first 256 of
//! each per-actor kind in a step, the rest counted. `--all` writes every
//! event, as the engine did before. `events/step` is what happened,
//! `written/step` what the log wrote.

use std::time::Instant;

use rwgpuengine_core::hash;
use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{ConnectDef, ConnectFrom, EntityDef, SceneDef, SceneLoader, Vfs};
use rwgpuengine_sim::{InputFrame, NoSystems, Tap, Watch, World};

use crate::Result;

const KINDS: [&str; 6] = ["town", "bare", "plates", "wired", "build", "bodies"];
const SIZES: [usize; 4] = [1_000, 5_000, 20_000, 50_000];
/// Ground taps per frame in the `build` world.
const TAPS: usize = 64;

/// The smallest even side whose every other cell holds `n` things.
fn side_for(n: usize) -> usize {
    let mut side = 2;
    while (side / 2) * (side / 2) < n {
        side += 2;
    }
    side
}

/// A small scene through the loader, for its ground, its connections and one
/// definition of each kind of entity. The entities are then copied.
pub(crate) fn load(scene: String, prefabs: &[(&str, &str)]) -> Result<SceneDef> {
    let mut vfs = Vfs::new();
    vfs.insert("scenes/main.toml", scene);
    for (name, text) in prefabs {
        vfs.insert(format!("prefabs/{name}.toml"), *text);
    }
    let mut loader = SceneLoader::new(&vfs);
    loader.load_scene("scenes/main.toml").ok_or_else(|| format!("the bench scene does not load: {:?}", loader.diags))
}

pub(crate) fn at(def: &EntityDef, x: usize, y: usize) -> EntityDef {
    EntityDef { pos: [x as f32, y as f32, 0.0], ..def.clone() }
}

/// `n` wanderers on every other cell. The world of the oracle's `town-*`
/// (`crates/rwgpuengine_sim/src/oracle.rs`): same cells, same seed.
pub fn town(n: usize) -> Result<(SceneDef, u64)> {
    let side = side_for(n);
    let mut scene = load(
        format!("[ground]\nsize = [{side}, {side}]\n\n[[entity]]\npos = [0, 0]\nwander = {{ step_frames = 1 }}\n"),
        &[],
    )?;
    let actor = scene.entities[0].clone();
    scene.entities = (0..n).map(|i| at(&actor, 2 * (i % (side / 2)), 2 * (i / (side / 2)))).collect();
    Ok((scene, 7))
}

/// The town of [`town`] with no ground: every cell is open, none is an edge.
pub fn bare(n: usize) -> Result<(SceneDef, u64)> {
    let (mut scene, seed) = town(n)?;
    scene.ground = None;
    Ok((scene, seed))
}

/// `n / 2` plates on every other cell, each with a wanderer beside it.
pub fn plates(n: usize) -> Result<(SceneDef, u64)> {
    let pairs = n / 2;
    let side = side_for(pairs);
    let mut scene = load(
        format!(
            r#"[ground]
size = [{side}, {side}]

[[entity]]
name = "hud"
props = {{ on = 0, off = 0 }}

[[entity]]
prefab = "plate"
pos = [0, 0]

[[entity]]
pos = [1, 0]
wander = {{ step_frames = 1 }}

[[connect]]
from_prefab = "plate"
signal = "pressed"
to = "hud"
action = "add"
prop = "on"

[[connect]]
from_prefab = "plate"
signal = "released"
to = "hud"
action = "add"
prop = "off"
"#
        ),
        &[("plate", "tile = {}\ntrigger = {}\n")],
    )?;
    let (hud, plate, actor) = (scene.entities[0].clone(), scene.entities[1].clone(), scene.entities[2].clone());
    scene.entities = vec![hud];
    for i in 0..pairs {
        let (x, y) = (2 * (i % (side / 2)), 2 * (i / (side / 2)));
        scene.entities.push(at(&plate, x, y));
        scene.entities.push(at(&actor, x + 1, y));
    }
    Ok((scene, 21))
}

/// The plates of [`plates`], wired one by one: every plate has a name and a
/// `[[connect]]` that listens to it alone.
pub fn wired(n: usize) -> Result<(SceneDef, u64)> {
    let (mut scene, seed) = plates(n)?;
    let pressed: ConnectDef = scene.connections[0].clone();
    scene.connections.truncate(1);
    scene.connections[0].signal = "released".into();
    for (i, e) in scene.entities.iter_mut().filter(|e| e.trigger.is_some()).enumerate() {
        let name = format!("p_{i}");
        scene.connections.push(ConnectDef { from: ConnectFrom::Entity(name.clone()), ..pressed.clone() });
        e.name = Some(name);
    }
    Ok((scene, seed))
}

/// `n` trees on every other cell and a job that counts trees and huts. The
/// input taps the ground [`TAPS`] times a frame; each tap tries to place a hut.
pub fn build(n: usize) -> Result<(SceneDef, u64)> {
    let side = side_for(n);
    let mut scene = load(
        format!(
            r#"[ground]
size = [{side}, {side}]

[[entity]]
name = "bank"
props = {{ coins = 1000000000, tries = 0 }}

[[entity]]
name = "job"
counts = {{ huts = "hut", trees = "tree" }}

[[entity]]
prefab = "tree"
pos = [0, 0]

[[connect]]
from = "ground"
signal = "tapped"
action = "spawn"
prefab = "hut"
cost = {{ entity = "bank", prop = "coins", amount = 1 }}

[[connect]]
from = "ground"
signal = "refused"
to = "bank"
action = "add"
prop = "tries"
"#
        ),
        &[("tree", "sprite = {}\nsolid = true\n"), ("hut", "block = {}\nsolid = true\n")],
    )?;
    let tree = scene.entities[2].clone();
    scene.entities.truncate(2);
    scene.entities.extend((0..n).map(|i| at(&tree, 2 * (i % (side / 2)), 2 * (i / (side / 2)))));
    Ok((scene, 33))
}

/// Cells of a block of the `bodies` district, and of a street between two.
const BLOCK: usize = 4;
const STREET: usize = 3;

/// `n` bodies on the streets of a district of solid blocks, cells of 2 m:
/// cars of 4.4 by 1.8 m along the streets, people of 0.3 m on their sides.
pub fn bodies(n: usize) -> Result<(SceneDef, u64)> {
    let pitch = BLOCK + STREET;
    let blocks = ((n as f64 / 8.0).sqrt().ceil() as usize).max(1);
    let side = blocks * pitch + STREET;
    let mut scene = load(
        format!(
            "[scene]\nname = \"district\"\ncell = 2\n\n[ground]\nsize = [{side}, {side}]\n\n\
             [[entity]]\npos = [0, 0]\nfootprint = [{BLOCK}, {BLOCK}]\nblock = {{}}\nsolid = true\n\n\
             [[entity]]\nat = [0, 0]\nbody = {{ length = 4.4, width = 1.8, mass = 1200 }}\ndrive = {{}}\n\n\
             [[entity]]\nat = [0, 0]\nradius = 0.3\nbody = {{ mass = 80 }}\n"
        ),
        &[],
    )?;
    let (block, car, person) = (scene.entities[0].clone(), scene.entities[1].clone(), scene.entities[2].clone());
    scene.entities.clear();
    for by in 0..blocks {
        for bx in 0..blocks {
            scene.entities.push(at(&block, bx * pitch + STREET, by * pitch + STREET));
        }
    }
    let mut rng = Rng::new(20_261_206);
    let cell = 2.0;
    for i in 0..n {
        // A street: along x or along y, between two rows of blocks; a lane on it.
        let line = rng.below(blocks as u32 + 1) as f64 * pitch as f64 + 1.0;
        let along = rng.below((side * 10) as u32) as f64 / 10.0;
        let lane = if i % 2 == 0 { 0.4 } else { 1.1 } * if rng.below(2) == 0 { 1.0 } else { -1.0 };
        let (x, y, heading) = if rng.below(2) == 0 { (along, line + lane, 0.0) } else { (line + lane, along, 90.0) };
        let mut def = if i % 2 == 0 { car.clone() } else { person.clone() };
        def.at = Some([x * cell, y * cell, 0.0]);
        def.heading = Some(if lane < 0.0 { heading + 180.0 } else { heading });
        scene.entities.push(def);
    }
    Ok((scene, 41))
}

/// What the `bodies` world's drivers and walkers want, drawn again: a car's
/// throttle and steering, a person's velocity. Outside the timed step.
fn draw_wishes(world: &mut World, rng: &mut Rng) {
    for id in 0..world.entities.len() as u32 {
        let Some(body) = world.get(id).and_then(|e| e.body.as_deref().copied()) else { continue };
        if body.drive.is_some() {
            let (t, s) = (rng.range_i32(-300, 1000), rng.range_i32(-1000, 1000));
            world.drive(id, f64::from(t) / 1000.0, f64::from(s) / 1000.0);
        } else {
            let (vx, vy) = (rng.range_i32(-1400, 1400), rng.range_i32(-1400, 1400));
            world.walk(id, [f64::from(vx) / 1000.0, f64::from(vy) / 1000.0]);
        }
    }
}

fn scene(kind: &str, n: usize) -> Result<(SceneDef, u64)> {
    match kind {
        "bodies" => bodies(n),
        "town" => town(n),
        "bare" => bare(n),
        "plates" => plates(n),
        "wired" => wired(n),
        "build" => build(n),
        other => Err(format!("unknown world `{other}` (one of: {})", KINDS.join(", "))),
    }
}

/// One measured world.
struct Row {
    kind: String,
    n: usize,
    entities: usize,
    steps: u32,
    median_ms: f64,
    fastest_ms: f64,
    events_per_step: f64,
    written_per_step: f64,
    hash: u64,
    /// Bytes the world's index holds at the end.
    index_bytes: usize,
}

/// Step a world `steps` times (or, without a number, for about two seconds
/// and at least five steps) and time each step.
fn measure(kind: &str, n: usize, steps: Option<u32>, all: bool, loader: bool) -> Result<Row> {
    let (def, seed) = if loader { through_the_loader(kind, n)? } else { scene(kind, n)? };
    let size = def.ground.as_ref().map(|g| g.size).unwrap_or([1, 1]);
    let mut world = World::new(&def, seed);
    if all {
        world.events.set_watch(Watch::everything());
    }
    let mut taps = Rng::new(seed ^ 0xbead);
    let mut times: Vec<f64> = Vec::new();
    let mut total = 0.0;
    let written_before = world.events.len() as u64 + world.events.dropped();
    let events_before = world.events.happened();
    loop {
        let done = times.len() as u32;
        match steps {
            Some(s) if done >= s => break,
            None if done >= 400 || (done >= 5 && total >= 2000.0) => break,
            _ => {}
        }
        let mut input = InputFrame::default();
        if kind == "build" {
            input.taps = (0..TAPS)
                .map(|_| {
                    let cell = [taps.range_i32(0, size[0] - 1), taps.range_i32(0, size[1] - 1)];
                    Tap {
                        x: cell[0] as f32,
                        y: cell[1] as f32,
                        hit: None,
                        under_disabled: Vec::new(),
                        ground: Some(cell),
                    }
                })
                .collect();
        }
        if kind == "bodies" && done.is_multiple_of(40) {
            draw_wishes(&mut world, &mut taps);
        }
        let start = Instant::now();
        world.tick(&input, &mut NoSystems);
        let ms = start.elapsed().as_secs_f64() * 1e3;
        total += ms;
        times.push(ms);
    }
    let written = world.events.len() as u64 + world.events.dropped() - written_before;
    let events = world.events.happened() - events_before;
    let steps = times.len() as u32;
    times.sort_by(|a, b| a.total_cmp(b));
    Ok(Row {
        kind: kind.to_string(),
        n,
        entities: world.entities.len(),
        steps,
        median_ms: times[times.len() / 2],
        fastest_ms: times[0],
        events_per_step: events as f64 / steps.max(1) as f64,
        written_per_step: written as f64 / steps.max(1) as f64,
        hash: world.state_hash(),
        index_bytes: world.index_stats().bytes,
    })
}

/// Write the town of [`town`] as a project folder, each wanderer named
/// `walker_<i>`: the world of ADR 0027's worked example, for `rwgpu run` and
/// `rwgpu inspect`. The same cells and seed as the town measured here.
fn write_town(n: usize, dir: &std::path::Path) -> Result {
    let side = side_for(n);
    let mut scene = format!("[scene]\nname = \"Town of {n}\"\nseed = 7\n\n[ground]\nsize = [{side}, {side}]\n");
    for i in 0..n {
        let (x, y) = (2 * (i % (side / 2)), 2 * (i / (side / 2)));
        scene.push_str(&format!(
            "\n[[entity]]\nname = \"walker_{i}\"\npos = [{x}, {y}]\nwander = {{ step_frames = 1 }}\n"
        ));
    }
    let project = format!(
        "[project]\nname = \"town-{n}\"\nengine = \"0.1\"\nmain_scene = \"scenes/main.toml\"\n\n[sim]\ntick_rate = 60\nseed = 7\n"
    );
    std::fs::create_dir_all(dir.join("scenes")).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("rwgpu.toml"), project).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("scenes/main.toml"), scene).map_err(|e| e.to_string())?;
    println!("wrote {} ({n} wanderers on a {side} x {side} ground)", dir.display());
    Ok(())
}

/// The `time.sim_step_us` budget: microseconds for one step of the town of
/// 50,000 wanderers, events as a game writes them by default; the median of
/// 200 steps after 20. Meant for a release build (`budgets` runs it so).
pub fn budget_step_us() -> Result<i64> {
    let (def, seed) = town(50_000)?;
    let mut world = World::new(&def, seed);
    let input = InputFrame::default();
    for _ in 0..20 {
        world.tick(&input, &mut NoSystems);
    }
    let mut times: Vec<u128> = (0..200)
        .map(|_| {
            let start = Instant::now();
            world.tick(&input, &mut NoSystems);
            start.elapsed().as_micros()
        })
        .collect();
    times.sort_unstable();
    Ok(times[times.len() / 2] as i64)
}

/// The world `kind` of `n` from its scene text, through the loader.
fn through_the_loader(kind: &str, n: usize) -> Result<(SceneDef, u64)> {
    let project = crate::load_bench::project(kind, n)?;
    let vfs = project.vfs();
    let mut loader = SceneLoader::new(&vfs);
    let def = loader
        .load_scene("scenes/main.toml")
        .ok_or_else(|| format!("{kind} {n} does not load: {:?}", loader.diags.first()))?;
    Ok((def, project.seed))
}

/// `cargo xtask sim-bench [town|bare|plates|wired|build|bodies ...] [N ...] [--steps S] [--all] [--loader]`,
/// or `sim-bench town N --write DIR` to write that town as a project.
/// Without names it measures every world; without numbers, at 1,000,
/// 5,000, 20,000 and 50,000. `--steps` fixes the number of steps, so that
/// two engines can be compared at the same frame: the state hash printed
/// must then be equal. `--loader` makes each world from its scene text,
/// through the loader; the state hash is the same as without it.
pub fn run(args: &[String]) -> Result {
    if cfg!(debug_assertions) {
        eprintln!("sim-bench: this is a debug build; run `cargo run --release -p xtask -- sim-bench` for times");
    }
    let mut kinds: Vec<String> = Vec::new();
    let mut sizes: Vec<usize> = Vec::new();
    let mut steps = None;
    let mut all = false;
    let mut loader = false;
    let mut write = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--write" {
            write = Some(it.next().ok_or("--write needs a folder")?);
        } else if a == "--all" {
            all = true;
        } else if a == "--loader" {
            loader = true;
        } else if a == "--steps" {
            let v = it.next().ok_or("--steps needs a number")?;
            steps = Some(v.parse::<u32>().map_err(|e| format!("--steps {v}: {e}"))?);
        } else if let Ok(n) = a.replace('_', "").parse::<usize>() {
            sizes.push(n);
        } else {
            kinds.push(a.clone());
        }
    }
    if let Some(dir) = write {
        let (["town"], &[n]) = (kinds.iter().map(String::as_str).collect::<Vec<_>>().as_slice(), sizes.as_slice())
        else {
            return Err("--write writes one town: `sim-bench town N --write DIR`".into());
        };
        return write_town(n, std::path::Path::new(dir));
    }
    if kinds.len() == 1 && kinds[0] == "population" {
        return crate::city_population::run();
    }
    if kinds.len() == 1 && kinds[0] == "lots" {
        return crate::city_lots::run();
    }
    if kinds.len() == 1 && kinds[0] == "traffic" {
        return run_traffic_bench();
    }
    if kinds.len() == 1 && kinds[0] == "network" {
        return run_network_bench();
    }
    if kinds.len() == 1 && kinds[0] == "routes" {
        return run_routes_bench();
    }
    if kinds.len() == 1 && kinds[0] == "city-traffic" {
        return run_city_traffic_bench();
    }
    if kinds.is_empty() {
        kinds = KINDS.iter().map(|k| k.to_string()).collect();
    }
    if sizes.is_empty() {
        sizes = SIZES.to_vec();
    }
    println!("an entity is {} bytes", std::mem::size_of::<rwgpuengine_sim::Entity>());
    println!("events: {}", if all { "every one written (--all)" } else { "as a game writes them by default" });
    println!(
        "{:<7} {:>8} {:>9} {:>6} {:>12} {:>12} {:>10} {:>12} {:>13} {:>10}  state hash at the last frame",
        "world",
        "n",
        "entities",
        "steps",
        "median ms",
        "fastest ms",
        "ns per n",
        "events/step",
        "written/step",
        "index KB"
    );
    for kind in &kinds {
        for &n in &sizes {
            let r = measure(kind, n, steps, all, loader)?;
            println!(
                "{:<7} {:>8} {:>9} {:>6} {:>12.4} {:>12.4} {:>10.1} {:>12.0} {:>13.0} {:>10.0}  {}",
                r.kind,
                r.n,
                r.entities,
                r.steps,
                r.median_ms,
                r.fastest_ms,
                r.median_ms * 1e6 / r.n as f64,
                r.events_per_step,
                r.written_per_step,
                r.index_bytes as f64 / 1024.0,
                hash::hex(r.hash)
            );
        }
    }
    Ok(())
}

/// Measure traffic at 1x (120 cars, 300 people), 10x (1,200 cars, 3,000 people on 19x16 blocks),
/// combined open-world step (6x5 district + 120 cars + 300 people + 100 active bodies), and the
/// 1-hour (216,000-frame) invariant audit (ADR 0040, piece N3).
fn run_traffic_bench() -> Result {
    fn build(blocks: [u32; 2], cars: u32, people: u32, extra_bodies: usize) -> Result<World> {
        let mut scene = format!(
            "[scene]\nname = \"traffic_bench\"\n\n\
             [district]\nname = \"Bench\"\nseed = 7\nblocks = [{}, {}]\nblock = [76.8, 57.6]\nstreet = 14.0\npavement = 3.0\n\n\
             [[zone]]\nkind = \"rowhouses\"\nfrom = [0, 0]\nto = [{}, {}]\n\n\
             [traffic]\ncars = {cars}\npeople = {people}\ngreen_seconds = 12.0\nspeed = 9.0\nwalk_speed = 1.4\nseed = 19\n",
            blocks[0],
            blocks[1],
            blocks[0] - 1,
            blocks[1] - 1
        );
        let [px, py] = [76.8 + 14.0, 57.6 + 14.0];
        for i in 0..extra_bodies {
            let bx = (i % (blocks[0] as usize)) as f64;
            let by = ((i / (blocks[0] as usize)) % (blocks[1] as usize)) as f64;
            let x = bx * px + 18.0 + ((i * 7) % 40) as f64;
            let y = by * py + 1.0 + if i % 2 == 0 { 1.5 } else { -1.5 };
            if i % 2 == 0 {
                scene.push_str(&format!(
                    "\n[[entity]]\nat = [{x:.2}, {y:.2}]\nheading = 0\n\
                     body = {{ length = 4.4, width = 1.8, mass = 1200 }}\ndrive = {{}}\n"
                ));
            } else {
                scene.push_str(&format!("\n[[entity]]\nat = [{x:.2}, {y:.2}]\nbody = {{ mass = 70 }}\n"));
            }
        }
        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"traffic_bench\"\ntemplate = \"open-world\"\n");
        vfs.insert("scenes/main.toml", scene);
        let mut loader = SceneLoader::new(&vfs);
        let def = loader
            .load_scene("scenes/main.toml")
            .ok_or_else(|| format!("traffic bench scene failed: {:?}", loader.diags))?;
        Ok(World::new(&def, 7))
    }

    let input = InputFrame::default();
    let bench = |label: &str, mut w: World, steps: usize| {
        for _ in 0..60 {
            w.tick(&input, &mut NoSystems);
        }
        let mut times = Vec::with_capacity(steps);
        for _ in 0..steps {
            let t0 = Instant::now();
            w.tick(&input, &mut NoSystems);
            times.push(t0.elapsed().as_nanos() as f64 * 1e-3); // microseconds
        }
        times.sort_by(|a, b| a.total_cmp(b));
        let med = times[times.len() / 2];
        let min = times[0];
        let p99 = times[(times.len() * 99) / 100];
        println!(
            "{label:<42} median={med:>7.2} us  fastest={min:>7.2} us  p99={p99:>7.2} us  hash={}",
            hash::hex(w.state_hash())
        );
    };

    println!("--- street traffic & open-world step benchmark (ADR 0040) ---");
    bench("1x traffic (6x5, 120 cars, 300 people)", build([6, 5], 120, 300, 0)?, 1000);
    bench("10x traffic (19x16, 1200 cars, 3000 ppl)", build([19, 16], 1_200, 3_000, 0)?, 1000);
    bench("combined (6x5 + 1x traffic + 100 bodies)", build([6, 5], 120, 300, 100)?, 1000);

    // Full 1-hour (216,000 frames at 60 Hz) invariant check at 1x traffic.
    let mut w = build([6, 5], 120, 300, 0)?;
    let t0 = Instant::now();
    let mut max_out = 0u64;
    let mut max_overlap = 0u64;
    for f in 0..216_000u64 {
        w.tick(&input, &mut NoSystems);
        if f % 6_000 == 5_999 || f == 215_999 {
            let dw = w.district.as_ref().unwrap();
            let a = w.traffic.as_ref().unwrap().audit(dw);
            max_out = max_out.max(a.out_of_lane);
            max_overlap = max_overlap.max(a.overlapping);
        }
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let dw = w.district.as_ref().unwrap();
    let a = w.traffic.as_ref().unwrap().audit(dw);
    println!(
        "1h audit (216,000 frames, {elapsed_ms:.1} ms total, {:.2} us/step): crossed={} people_crossed={} out_of_lane={} overlapping={} red_light={} hash={}",
        elapsed_ms * 1000.0 / 216_000.0,
        a.crossed,
        a.people_crossed,
        max_out,
        max_overlap,
        a.red_light_entries,
        hash::hex(w.state_hash())
    );
    Ok(())
}

/// Generate the city-builder study's road grid of `blocks x blocks` blocks
/// (pitch 8 cells of 8 m, avenue every 4th line at 75 km/h, street at 50 km/h,
/// ~1 in 12 street segments omitted for dead ends, Ts and bends; seed 7).
pub(crate) fn city_road_grid(blocks: i32, seed: u64) -> (i32, Vec<u16>) {
    const PITCH: i32 = 8;
    let side = blocks * PITCH + 1;
    let mut speeds = vec![0u16; (side * side) as usize];
    for y in 0..side {
        let y_ave = y % (PITCH * 4) == 0;
        let y_road = y % PITCH == 0;
        for x in 0..side {
            let x_ave = x % (PITCH * 4) == 0;
            let x_road = x % PITCH == 0;
            if x_road || y_road {
                speeds[(y * side + x) as usize] = if x_ave || y_ave { 75 } else { 50 };
            }
        }
    }
    let mut rng = Rng::new(seed);
    for line in 0..=blocks {
        for seg in 0..blocks {
            for horizontal in [true, false] {
                if line % 4 == 0 || rng.below(12) != 0 {
                    continue;
                }
                for k in 1..PITCH {
                    let along = seg * PITCH + k;
                    let [x, y] = if horizontal { [along, line * PITCH] } else { [line * PITCH, along] };
                    speeds[(y * side + x) as usize] = 0;
                }
            }
        }
    }
    (side, speeds)
}

/// Measure E8.1 road graph derivation from cells on 1 km, 2 km, 4 km and 8 km
/// city grids, plus `O(cars log lanes)` lane-key re-lookup and a full `World`
/// edit + `sync_network` step on the 8 km map (ADR 0046).
fn run_network_bench() -> Result {
    use rwgpuengine_sim::{BuildScratch, LaneKey, RoadGraph};

    println!("--- city road graph from cells benchmark (E8.1, ADR 0046) ---");
    println!(
        "{:<6} {:>7} {:>9} {:>8} {:>8} {:>8} {:>6} {:>10} {:>10} {:>11} {:>11}",
        "map",
        "side",
        "road_cells",
        "nodes",
        "edges",
        "lanes",
        "comps",
        "median ms",
        "fastest ms",
        "16k keys ms",
        "100k keys ms"
    );

    let mut scratch = BuildScratch::default();
    for (label, blocks) in [("1 km", 16), ("2 km", 32), ("4 km", 64), ("8 km", 128)] {
        let (side, speeds) = city_road_grid(blocks, 7);
        // Warm up once.
        let graph = RoadGraph::from_grid_with_scratch(side, side, &speeds, 8.0, &mut scratch);
        let mut times = Vec::with_capacity(15);
        for _ in 0..15 {
            let t0 = Instant::now();
            let g = RoadGraph::from_grid_with_scratch(side, side, &speeds, 8.0, &mut scratch);
            std::hint::black_box(&g);
            times.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(|a, b| a.total_cmp(b));
        let med_ms = times[times.len() / 2];
        let min_ms = times[0];

        // Measure O(cars log lanes) lane-key re-lookup after a rebuild.
        let lookup_ms = |n_cars: usize| -> f64 {
            let mut rng = Rng::new(99);
            let n_lanes = graph.lanes.len() as u32;
            let keys: Vec<LaneKey> = (0..n_cars).map(|_| graph.lanes[rng.below(n_lanes) as usize].key).collect();
            let mut runs = Vec::with_capacity(9);
            for _ in 0..9 {
                let t0 = Instant::now();
                let mut found = 0usize;
                for &k in &keys {
                    if graph.lane_by_key(k).is_some() {
                        found += 1;
                    }
                }
                std::hint::black_box(found);
                assert_eq!(found, n_cars);
                runs.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            runs.sort_by(|a, b| a.total_cmp(b));
            runs[runs.len() / 2]
        };
        let keys_16k = lookup_ms(16_384);
        let keys_100k = lookup_ms(100_000);
        println!(
            "{label:<6} {:>7} {:>9} {:>8} {:>8} {:>8} {:>6} {:>10.3} {:>10.3} {:>11.3} {:>11.3}",
            format!("{side}x{side}"),
            graph.road_cells,
            graph.nodes.len(),
            graph.edges.len(),
            graph.lanes.len(),
            graph.component_count,
            med_ms,
            min_ms,
            keys_16k,
            keys_100k
        );
    }

    // Also measure a real World with 8 km road entities (~233,634 entities) rebuilding on a 1-cell edit.
    let (side, speeds) = city_road_grid(128, 7);
    let mut scene = load(
        format!(
            "[scene]\ncell = 8.0\n\n[ground]\nsize = [{side}, {side}]\n\n\
             [[entity]]\nprefab = \"street\"\npos = [0, 0]\n\n\
             [[entity]]\nprefab = \"avenue\"\npos = [0, 0]\n"
        ),
        &[
            ("street", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n"),
            ("avenue", "tile = { color = \"#333\" }\nroad = { speed = 75 }\n"),
        ],
    )?;
    let street_def = scene.entities[0].clone();
    let avenue_def = scene.entities[1].clone();
    scene.entities.clear();
    for y in 0..side {
        for x in 0..side {
            let s = speeds[(y * side + x) as usize];
            if s != 0 {
                let tpl = if s == 75 { &avenue_def } else { &street_def };
                scene.entities.push(at(tpl, x as usize, y as usize));
            }
        }
    }
    let mut world = World::new(&scene, 7);
    let input = InputFrame::default();
    let edit_id = (world.entities.len() / 2) as u32;
    let mut edit_times = Vec::with_capacity(9);
    for _ in 0..9 {
        if let Some(mut e) = world.get_mut(edit_id) {
            e.enabled = !e.enabled;
        }
        let t0 = Instant::now();
        world.tick(&input, &mut NoSystems);
        edit_times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    edit_times.sort_by(|a, b| a.total_cmp(b));
    println!(
        "8 km World edit + tick ({} road entities): median={:.3} ms  fastest={:.3} ms  nodes={} edges={} lanes={} comps={}",
        world.entities.len(),
        edit_times[edit_times.len() / 2],
        edit_times[0],
        world.network().nodes.len(),
        world.network().edges.len(),
        world.network().lanes.len(),
        world.network().component_count,
    );
    Ok(())
}

/// Measure E8.2 A* single-trip time (2,000 random reachable trips per map),
/// 16-route per-step budget cost, and Dijkstra field time across 1 km to 8 km
/// city grids (ADR 0047).
fn run_routes_bench() -> Result {
    use rwgpuengine_sim::{PathResult, RoadGraph, Router};

    println!("--- city A* routes & Dijkstra benchmark (E8.2, ADR 0047) ---");
    println!(
        "{:<6} {:>8} {:>8} {:>10} {:>10} {:>10} {:>10} {:>11} {:>11}",
        "map", "nodes", "edges", "mean us", "median us", "p99 us", "16/step ms", "mean exp", "field ms"
    );

    let mut router = Router::new();
    let mut path_buf = Vec::new();
    let mut field_buf = Vec::new();
    let mut dijkstra = Router::new();

    for (label, blocks) in [("1 km", 16), ("2 km", 32), ("4 km", 64), ("8 km", 128)] {
        let (side, speeds) = city_road_grid(blocks, 7);
        let graph = RoadGraph::from_grid(side, side, &speeds, 8.0);
        let n_nodes = graph.nodes.len() as u32;
        router.reserve_for(graph.nodes.len());

        // Pre-pick 2,000 random reachable node pairs on the main component.
        let mut rng = Rng::new(42);
        let mut pairs = Vec::with_capacity(2_000);
        while pairs.len() < 2_000 {
            let a = rng.below(n_nodes);
            let b = rng.below(n_nodes);
            if a != b && graph.connected(a, b) {
                pairs.push((a, b));
            }
        }

        // Warm up once.
        for &(a, b) in &pairs[..32] {
            let _ = router.path_nodes(&graph, a, b, usize::MAX, &mut path_buf);
        }

        let mut times_us = Vec::with_capacity(pairs.len());
        let mut expanded_sum = 0u64;
        for &(a, b) in &pairs {
            let t0 = Instant::now();
            let res = router.path_nodes(&graph, a, b, usize::MAX, &mut path_buf);
            let dt_us = t0.elapsed().as_nanos() as f64 * 1e-3;
            match res {
                PathResult::Found { expanded, .. } => {
                    expanded_sum += expanded as u64;
                    times_us.push(dt_us);
                }
                other => return Err(format!("expected connected pair ({a}, {b}) to route, got {other:?}")),
            }
        }
        let mean_us = times_us.iter().sum::<f64>() / times_us.len() as f64;
        times_us.sort_by(|a, b| a.total_cmp(b));
        let med_us = times_us[times_us.len() / 2];
        let p99_us = times_us[(times_us.len() * 99) / 100];
        let mean_exp = expanded_sum as f64 / pairs.len() as f64;

        // Time a 16-route per-step budget batch (median of 15 batches).
        let mut batch_ms = Vec::with_capacity(15);
        for b_idx in 0..15 {
            let start = b_idx * 16;
            let t0 = Instant::now();
            for &(a, b) in &pairs[start..start + 16] {
                let res = router.path_nodes(&graph, a, b, usize::MAX, &mut path_buf);
                std::hint::black_box(res);
            }
            batch_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        batch_ms.sort_by(|a, b| a.total_cmp(b));
        let budget_16_ms = batch_ms[batch_ms.len() / 2];

        // Dijkstra field from the middle node (median of 5) + verify A* == Dijkstra on 50 random starts.
        let center = (n_nodes / 2).min(n_nodes - 1);
        let mut field_times = Vec::with_capacity(5);
        for _ in 0..5 {
            let t0 = Instant::now();
            dijkstra.dijkstra_field(&graph, center, &mut field_buf);
            field_times.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        field_times.sort_by(|a, b| a.total_cmp(b));
        let field_ms = field_times[field_times.len() / 2];
        for &(from, _) in pairs.iter().take(50) {
            let expected = (field_buf[from as usize] != i64::MAX).then_some(field_buf[from as usize]);
            let got = match router.cost_nodes(&graph, from, center, usize::MAX) {
                PathResult::Found { cost, .. } => Some(cost),
                _ => None,
            };
            if got != expected {
                return Err(format!("A* ({got:?}) != Dijkstra ({expected:?}) for {from} -> {center}"));
            }
        }

        println!(
            "{label:<6} {:>8} {:>8} {:>10.2} {:>10.2} {:>10.2} {:>10.3} {:>11.1} {:>11.3}",
            graph.nodes.len(),
            graph.edges.len(),
            mean_us,
            med_us,
            p99_us,
            budget_16_ms,
            mean_exp,
            field_ms
        );
    }
    Ok(())
}

/// Routed city traffic benchmark (E8.3, ADR 0048):
/// 1. Flow at 4 km (20,000 cars), 8 km (50,000 cars), and 8 km (100,000 cars)
/// 2. Removing the busiest road segment under 100,000 cars on 8 km (eager scan vs lazy re-routing)
/// 3. Full 1-hour (216,000-step) invariant audit on 1 km city (2,000 cars + mid-run road edit)
fn run_city_traffic_bench() -> Result {
    use std::collections::VecDeque;

    use rwgpuengine_core::hash::Hasher64;
    use rwgpuengine_sim::{CityTraffic, PathResult, RoadGraph, Router, TripStart};

    struct FlowHarness {
        side: i32,
        speeds: Vec<u16>,
        graph: RoadGraph,
        router: Router,
        traffic: CityTraffic,
        rng: Rng,
        frame: u64,
        waiting: VecDeque<(u32, Vec<u32>, [i32; 2], f64)>,
        path_buf: Vec<u32>,
    }

    impl FlowHarness {
        fn new(blocks: i32, cars: u32, seed: u64) -> FlowHarness {
            let (side, speeds) = city_road_grid(blocks, seed);
            let graph = RoadGraph::from_grid(side, side, &speeds, 8.0);
            let mut router = Router::new();
            router.reserve_for(graph.nodes.len());
            let mut traffic = CityTraffic::new(60);
            traffic.set_drawn_cap(cars.max(16_384) as usize);
            traffic.sync_to_network(&graph);
            let mut h = FlowHarness {
                side,
                speeds,
                graph,
                router,
                traffic,
                rng: Rng::new(seed ^ 0xF10E),
                frame: 0,
                waiting: VecDeque::new(),
                path_buf: Vec::new(),
            };
            let n = h.graph.nodes.len() as u32;
            for who in 0..cars {
                let from = h.rng.below(n);
                h.ask(who, from);
            }
            h
        }

        fn ask(&mut self, who: u32, from: u32) {
            let n = self.graph.nodes.len() as u32;
            for _ in 0..16 {
                let to = self.rng.below(n);
                if to == from || !self.graph.connected(from, to) {
                    continue;
                }
                if let PathResult::Found { cost, .. } =
                    self.router.path_nodes(&self.graph, from, to, usize::MAX, &mut self.path_buf)
                    && !self.path_buf.is_empty()
                {
                    let dest_cell = self.graph.nodes[to as usize].cell;
                    let travel_s = (cost as f64) * self.graph.cell_m * 1e-6;
                    match self.traffic.spawn_from_lane_ids(&self.graph, &self.path_buf, dest_cell, travel_s, who) {
                        TripStart::Driving(_) | TripStart::Timed | TripStart::ArrivedImmediately => return,
                        TripStart::WaitingRoom => {
                            self.waiting.push_back((who, self.path_buf.clone(), dest_cell, travel_s));
                            return;
                        }
                        TripStart::NoRoute | TripStart::Cut => {}
                    }
                }
            }
        }

        fn drain_waiting(&mut self) {
            let mut left = self.waiting.len();
            while left > 0 {
                left -= 1;
                let (who, lanes, dest_cell, travel_s) = self.waiting.pop_front().unwrap();
                let valid = !lanes.is_empty() && lanes.iter().all(|&l| (l as usize) < self.graph.lanes.len());
                if !valid {
                    continue;
                }
                if self.traffic.spawn_from_lane_ids(&self.graph, &lanes, dest_cell, travel_s, who)
                    == TripStart::WaitingRoom
                {
                    self.waiting.push_back((who, lanes, dest_cell, travel_s));
                }
            }
        }

        /// Step ONLY `CityTraffic::step` (timed) plus harness respawns on arrival (separate).
        fn step_traffic_timed(&mut self, route_budget: usize) -> f64 {
            self.drain_waiting();
            let t0 = Instant::now();
            let _ = self.traffic.step(&self.graph, &mut self.router, self.frame, 1.0 / 60.0, route_budget, 250_000);
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let arrivals: Vec<(u32, [i32; 2])> = self.traffic.arrivals().to_vec();
            for (who, cell) in arrivals {
                if let Some(node) = self.graph.resolve_cell(cell) {
                    self.ask(who, node);
                }
            }
            self.frame += 1;
            ms
        }

        fn remove_segment_cells(&mut self, edge_id: u32) -> (Vec<(usize, u16)>, f64, f64) {
            let e = self.graph.edges[edge_id as usize];
            let a = self.graph.nodes[e.a as usize].cell;
            let b = self.graph.nodes[e.b as usize].cell;
            let dx = (b[0] - a[0]).signum();
            let dy = (b[1] - a[1]).signum();
            let mut saved = Vec::new();
            let mut x = a[0] + dx;
            let mut y = a[1] + dy;
            while [x, y] != b {
                let idx = (y * self.side + x) as usize;
                saved.push((idx, self.speeds[idx]));
                self.speeds[idx] = 0;
                x += dx;
                y += dy;
            }
            let t_graph0 = Instant::now();
            let mut next = RoadGraph::from_grid(self.side, self.side, &self.speeds, 8.0);
            next.version = self.graph.version + 1;
            let graph_ms = t_graph0.elapsed().as_secs_f64() * 1000.0;
            self.graph = next;
            let t_sync0 = Instant::now();
            self.traffic.sync_to_network(&self.graph);
            let sync_ms = t_sync0.elapsed().as_secs_f64() * 1000.0;
            self.waiting.clear();
            (saved, graph_ms, sync_ms)
        }

        fn restore_segment_cells(&mut self, saved: &[(usize, u16)]) {
            for &(idx, spd) in saved {
                self.speeds[idx] = spd;
            }
            let mut next = RoadGraph::from_grid(self.side, self.side, &self.speeds, 8.0);
            next.version = self.graph.version + 1;
            self.graph = next;
            self.traffic.sync_to_network(&self.graph);
        }

        fn busiest_edge(&self) -> u32 {
            self.traffic.busiest_edge(&self.graph).unwrap_or(0)
        }
    }

    println!("--- city routed traffic benchmark (E8.3, ADR 0048) ---");
    println!(
        "{:<6} {:>8} {:>9} {:>10} {:>10} {:>10} {:>10} {:>10} {:>8}",
        "map", "cars", "on_roads", "median ms", "fastest ms", "p99 ms", "turns/step", "arrived", "clean"
    );

    let mut eight_km_100k: Option<FlowHarness> = None;
    for &(label, blocks, cars, warm) in
        &[("4 km", 64, 20_000u32, 1_200usize), ("8 km", 128, 50_000, 1_200), ("8 km", 128, 100_000, 1_800)]
    {
        let mut h = FlowHarness::new(blocks, cars, 7);
        for _ in 0..warm {
            h.step_traffic_timed(16);
        }
        let turns0 = h.traffic.stats.turns;
        let steps = 300usize;
        let mut times = Vec::with_capacity(steps);
        for _ in 0..steps {
            times.push(h.step_traffic_timed(16));
        }
        times.sort_by(|a, b| a.total_cmp(b));
        let med = times[times.len() / 2];
        let min = times[0];
        let p99 = times[(times.len() * 99) / 100];
        let turns_per_step = (h.traffic.stats.turns - turns0) as f64 / steps as f64;
        let audit = h.traffic.audit(&h.graph);
        if !audit.is_clean() {
            return Err(format!("flow audit failed for {label} {cars} cars: {audit:?}"));
        }
        println!(
            "{label:<6} {:>8} {:>9} {:>10.3} {:>10.3} {:>10.3} {:>10.1} {:>10} {:>8}",
            cars,
            h.traffic.driving(),
            med,
            min,
            p99,
            turns_per_step,
            h.traffic.stats.arrived,
            audit.is_clean()
        );
        if blocks == 128 && cars == 100_000 {
            eight_km_100k = Some(h);
        }
    }

    // 2. Edit under 100,000 cars on 8 km: eager scan vs lazy re-routing over 600 steps.
    if let Some(mut h) = eight_km_100k {
        let edge = h.busiest_edge();
        // Build the post-edit graph first to time an eager route scan before mutating traffic.
        let e = h.graph.edges[edge as usize];
        let a = h.graph.nodes[e.a as usize].cell;
        let b = h.graph.nodes[e.b as usize].cell;
        let dx = (b[0] - a[0]).signum();
        let dy = (b[1] - a[1]).signum();
        let mut speeds_after = h.speeds.clone();
        let (mut x, mut y) = (a[0] + dx, a[1] + dy);
        while [x, y] != b {
            speeds_after[(y * h.side + x) as usize] = 0;
            x += dx;
            y += dy;
        }
        let probe_graph = RoadGraph::from_grid(h.side, h.side, &speeds_after, 8.0);
        let t_eager0 = Instant::now();
        let eager_dead = h.traffic.count_routes_missing_lane(&probe_graph);
        let eager_ms = t_eager0.elapsed().as_secs_f64() * 1000.0;

        let ev0 = h.traffic.stats.evicted;
        let rr0 = h.traffic.stats.rerouted;
        let (_saved, graph_ms, sync_ms) = h.remove_segment_cells(edge);
        let evicted = h.traffic.stats.evicted - ev0;
        let a_imm = h.traffic.audit(&h.graph);
        if !a_imm.is_clean() {
            return Err(format!("post-edit immediate audit failed: {a_imm:?}"));
        }
        let mut after_times = Vec::with_capacity(600);
        for _ in 0..600 {
            after_times.push(h.step_traffic_timed(16));
        }
        after_times.sort_by(|a, b| a.total_cmp(b));
        let med_after = after_times[after_times.len() / 2];
        let max_after = *after_times.last().unwrap();
        let rerouted = h.traffic.stats.rerouted - rr0;
        let a_after = h.traffic.audit(&h.graph);
        if !a_after.is_clean() {
            return Err(format!("post-edit 600-step audit failed: {a_after:?}"));
        }
        println!(
            "edit 8 km / 100k cars: evicted={evicted} future_routes_using_it={eager_dead} eager_scan={eager_ms:.2} ms \
             graph_rebuild={graph_ms:.2} ms sync={sync_ms:.2} ms lazy_rerouted_600={rerouted} \
             after_median={med_after:.3} ms after_slowest={max_after:.3} ms clean={}",
            a_after.is_clean()
        );
    }

    // 3. Full 1-hour (216,000-step) invariant audit on 1 km city (16x16 blocks, 2,000 cars + mid-run edit).
    let mut h1 = FlowHarness::new(16, 2_000, 11);
    let edit_edge = h1.graph.edges.len() as u32 / 2;
    let mut saved_cells = Vec::new();
    let t0 = Instant::now();
    for f in 0..216_000u64 {
        if f == 54_000 {
            let (saved, _, _) = h1.remove_segment_cells(edit_edge);
            saved_cells = saved;
        } else if f == 108_000 {
            h1.restore_segment_cells(&saved_cells);
        }
        h1.step_traffic_timed(16);
        if f % 20_000 == 19_999 || f == 54_000 || f == 108_000 || f == 215_999 {
            let a = h1.traffic.audit(&h1.graph);
            if !a.is_clean() {
                return Err(format!("1h city-traffic audit failed at frame {f}: {a:?}"));
            }
        }
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let a = h1.traffic.audit(&h1.graph);
    let mut hasher = Hasher64::new();
    h1.traffic.hash_into(&mut hasher);
    println!(
        "1h city audit (1 km, 2,000 cars, 216,000 frames, {elapsed_ms:.1} ms total, {:.2} us/step): \
         arrived={} turns={} rerouted={} evicted={} out_of_lane={} overlapping={} on_removed={} red_light={} hash={}",
        elapsed_ms * 1000.0 / 216_000.0,
        a.arrived,
        h1.traffic.stats.turns,
        a.rerouted,
        a.evicted,
        a.out_of_lane,
        a.overlapping,
        a.on_removed_segment,
        a.red_light_entries,
        hash::hex(hasher.finish())
    );
    Ok(())
}
