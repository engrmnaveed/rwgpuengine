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
fn load(scene: String, prefabs: &[(&str, &str)]) -> Result<SceneDef> {
    let mut vfs = Vfs::new();
    vfs.insert("scenes/main.toml", scene);
    for (name, text) in prefabs {
        vfs.insert(format!("prefabs/{name}.toml"), *text);
    }
    let mut loader = SceneLoader::new(&vfs);
    loader.load_scene("scenes/main.toml").ok_or_else(|| format!("the bench scene does not load: {:?}", loader.diags))
}

fn at(def: &EntityDef, x: usize, y: usize) -> EntityDef {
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
    if kinds.len() == 1 && kinds[0] == "traffic" {
        return run_traffic_bench();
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
