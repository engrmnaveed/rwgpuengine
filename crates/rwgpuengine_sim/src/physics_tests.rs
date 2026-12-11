//! Bodies on the ground plane (ADR 0038): driving, walking, what stops
//! them, what the event log says, the limit on contacts, and the index's
//! answers held to a scan on random worlds.

use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{SceneLoader, Vfs};

use crate::events::EventKind;
use crate::input::InputFrame;
use crate::world::{EntityId, NoSystems, World};

fn world(scene: &str) -> World {
    let mut vfs = Vfs::new();
    vfs.insert("scenes/main.toml", scene);
    let mut loader = SceneLoader::new(&vfs);
    let def = loader.load_scene("scenes/main.toml").unwrap_or_else(|| panic!("{:#?}", loader.diags));
    assert!(loader.diags.iter().all(|d| !d.is_error()), "{:#?}", loader.diags);
    World::new(&def, 1)
}

fn steps(w: &mut World, n: usize) {
    for _ in 0..n {
        w.tick(&InputFrame::default(), &mut NoSystems);
    }
}

fn at(w: &World, id: EntityId) -> [f64; 2] {
    let f = w.get(id).unwrap().free.unwrap();
    [f.at[0], f.at[1]]
}

fn velocity(w: &World, id: EntityId) -> [f64; 2] {
    w.get(id).unwrap().body.as_ref().unwrap().velocity
}

fn hits(w: &World, id: EntityId) -> Vec<(Option<EntityId>, String)> {
    w.events
        .all()
        .iter()
        .filter(|e| e.kind == EventKind::Hit && e.entity == Some(id))
        .map(|e| (e.other, e.message.clone()))
        .collect()
}

/// A yard of 30 by 12 cells of a metre with a wall across x = 20 to 21.
const YARD: &str = "[ground]\nsize = [30, 12]\n\n[[entity]]\nname = \"wall\"\npos = [20, 0]\nfootprint = [2, 12]\nblock = {}\nsolid = true\n";

#[test]
fn a_car_driven_into_a_wall_stops_there_and_the_log_says_what_stopped_it() {
    let mut w = world(&format!(
        "{YARD}\n[[entity]]\nname = \"car\"\nat = [3, 5]\nbody = {{ length = 4.4, width = 1.8, mass = 1200 }}\ndrive = {{}}\n"
    ));
    let (car, wall) = (w.find("car").unwrap(), w.find("wall").unwrap());
    assert!(w.wish_by_code(car, [1.0, 0.0], true), "full throttle along +x");
    steps(&mut w, 300);
    // The wall's face is at x = 19.5; the car's nose is 2.2 m ahead of its middle.
    let x = at(&w, car)[0];
    assert!(x <= 19.5 - 2.2 + 1e-9 && x > 19.5 - 2.2 - 0.01, "pressed against the wall: {x}");
    // It bounces back a fifth of its speed, and hits again slower, until it rests.
    let hit = hits(&w, car);
    assert!(hit.iter().all(|(other, _)| *other == Some(wall)), "{hit:?}");
    assert!(hit[0].1.starts_with("'car' (#1) hit 'wall' (#0) at "), "{}", hit[0].1);
    let speeds: Vec<f64> = w
        .events
        .all()
        .iter()
        .filter(|e| e.kind == EventKind::Hit)
        .map(|e| e.data.get("speed").and_then(|v| v.as_f64()).unwrap())
        .collect();
    assert!(speeds[0] > 10.0 && speeds.windows(2).all(|p| p[1] < p[0]), "each hit slower: {speeds:?}");
    let e = w.events.all().iter().find(|e| e.kind == EventKind::Hit).unwrap();
    assert_eq!(e.data.get("against").and_then(|v| v.as_str()), Some("thing"));
    // Pressed against it, it goes no further and writes nothing more.
    let written = speeds.len();
    steps(&mut w, 60);
    assert!(at(&w, car)[0] <= 19.5 - 2.2 + 1e-9);
    assert_eq!(hits(&w, car).len(), written, "resting against a wall is not a hit");
    w.verify_index().unwrap();
}

#[test]
fn a_car_brakes_reverses_and_steers_toward_plus_y() {
    let mut w = world(
        "[ground]\nsize = [200, 200]\n\n[[entity]]\nname = \"car\"\nat = [100, 100]\nbody = { length = 4, width = 2 }\ndrive = { top = 10 }\n",
    );
    let car = w.find("car").unwrap();
    w.wish_by_code(car, [1.0, 0.0], true);
    steps(&mut w, 300);
    assert!((velocity(&w, car)[0] - 10.0).abs() < 1e-9, "held at its top speed: {:?}", velocity(&w, car));
    // Full brake: 12 m/s each second and drag, so stopped within a second,
    // exactly, at the step it would have passed zero.
    w.wish_by_code(car, [-1.0, 0.0], true);
    let mut stopped = None;
    for step in 0..60 {
        steps(&mut w, 1);
        if velocity(&w, car) == [0.0, 0.0] {
            stopped = Some(step);
            break;
        }
        assert!(velocity(&w, car)[0] > 0.0, "braking, not reversing yet");
    }
    assert!(stopped.is_some_and(|s| s < 55), "stopped in {stopped:?} steps");
    steps(&mut w, 30);
    assert!(velocity(&w, car)[0] < 0.0, "then the same pedal reverses it");
    // Forward with full lock to +y: its heading goes up from 0.
    w.wish_by_code(car, [1.0, 1.0], true);
    steps(&mut w, 120);
    let heading = w.get(car).unwrap().free.unwrap().heading;
    assert!(heading > 20.0, "turned toward +y: {heading}");
}

#[test]
fn a_person_is_stopped_by_a_wall_and_rests_against_it_quietly() {
    let mut w =
        world(&format!("{YARD}\n[[entity]]\nname = \"ann\"\nat = [17, 5]\nradius = 0.3\nbody = {{ mass = 80 }}\n"));
    let ann = w.find("ann").unwrap();
    w.wish_by_code(ann, [1.4, 0.0], false);
    steps(&mut w, 240);
    let x = at(&w, ann)[0];
    assert!(x <= 19.5 - 0.3 + 1e-9 && x > 19.0, "{x}");
    // Walking into it at 1.4 m/s is a hit; leaning on it after is not.
    assert_eq!(hits(&w, ann).len(), 1, "{:?}", hits(&w, ann));
    assert_eq!(w.get(ann).unwrap().free.unwrap().heading, 0.0, "facing where it walks");
}

#[test]
fn of_two_bodies_the_lighter_gives_way() {
    let mut w = world(
        "[ground]\nsize = [40, 10]\n\n[[entity]]\nname = \"car\"\nat = [2, 5]\nbody = { length = 4, width = 2, mass = 1200 }\ndrive = {}\n\n\
         [[entity]]\nname = \"bob\"\nat = [12, 5]\nradius = 0.3\nbody = { mass = 80 }\n",
    );
    let (car, bob) = (w.find("car").unwrap(), w.find("bob").unwrap());
    w.wish_by_code(car, [1.0, 0.0], true);
    let mut met = None;
    for step in 0..200 {
        let before = velocity(&w, car)[0];
        steps(&mut w, 1);
        if met.is_none() && !hits(&w, car).is_empty() {
            met = Some((step, before, velocity(&w, car)[0], velocity(&w, bob)[0]));
        }
    }
    let (_, before, after, bob_v) = met.expect("the car hit bob");
    assert!(after > before * 0.8, "the car hardly slows: {before} -> {after}");
    assert!(bob_v > after, "bob is knocked ahead of it: {bob_v} > {after}");
    let hit = hits(&w, car);
    assert_eq!(hit[0].0, Some(bob), "the car is the one that hit");
    w.verify_index().unwrap();
}

#[test]
fn the_ground_edge_stops_a_body_and_says_so() {
    let mut w =
        world("[ground]\nsize = [10, 10]\n\n[[entity]]\nname = \"ann\"\nat = [5, 5]\nradius = 0.25\nbody = {}\n");
    let ann = w.find("ann").unwrap();
    w.wish_by_code(ann, [0.0, -2.0], false);
    steps(&mut w, 300);
    assert_eq!(at(&w, ann)[1], -0.5 + 0.25, "on the edge of cell row 0");
    let e = w.events.all().iter().find(|e| e.kind == EventKind::Hit).unwrap();
    assert_eq!((e.other, e.data.get("against").and_then(|v| v.as_str())), (None, Some("edge")));
    assert!(e.message.contains("the ground's edge"), "{}", e.message);
}

#[test]
fn a_crowd_in_one_place_stops_at_the_limit_on_contacts() {
    // 800 bodies on one point: 319,600 pairs a pass, two passes.
    let mut s = String::from("[ground]\nsize = [4, 4]\n\n");
    for _ in 0..800 {
        s.push_str("[[entity]]\nat = [1, 1]\nradius = 0.1\nbody = {}\n\n");
    }
    let mut w = world(&s);
    steps(&mut w, 1);
    let hit = &w.limits_hit()[0];
    assert_eq!(hit.limit.code.map(|c| c.code), Some("E0308"));
    assert!(w.events.all().iter().any(|e| e.kind == EventKind::Error && e.message.contains("E0308")));
    w.verify_index().unwrap();
    // The next step starts again.
    steps(&mut w, 1);
    assert_eq!(w.limits_hit()[0].steps, 2);
}

/// Cars and people with random wishes among walls, posts and crates on
/// cells of `cell` metres.
fn yard(rng: &mut Rng, size: i32, cell: f64, cars: usize, people: usize) -> World {
    let mut s = format!("[scene]\nname = \"yard\"\ncell = {cell}\n\n[ground]\nsize = [{size}, {size}]\n\n");
    for i in 0..size * size / 12 {
        let (x, y) = (rng.below(size as u32), rng.below(size as u32));
        let what = ["block = {}\nsolid = true", "block = {}\npushable = true", "tile = {}", "sprite = {}\nwander = {}"]
            [(i % 4) as usize];
        // Only things that stay put cover several cells.
        let fp = if i % 2 == 0 && i % 5 == 0 { "\nfootprint = [2, 1]" } else { "" };
        s.push_str(&format!("[[entity]]\npos = [{x}, {y}]\n{what}{fp}\n\n"));
    }
    for k in 0..cars + people {
        let p = [rng.below(size as u32 * 10) as f64 / 10.0 * cell, rng.below(size as u32 * 10) as f64 / 10.0 * cell];
        let heading = rng.below(360);
        let body = if k < cars {
            "body = { length = 2.2, width = 1.0, mass = 1000 }\ndrive = {}".to_string()
        } else {
            format!("radius = {}\nbody = {{ mass = 70 }}", [0.2, 0.3, 0.5][k % 3])
        };
        s.push_str(&format!("[[entity]]\nat = [{}, {}]\nheading = {heading}\n{body}\n\n", p[0], p[1]));
    }
    world(&s)
}

#[test]
fn what_a_body_touches_is_what_a_scan_finds_on_random_worlds() {
    let mut rng = Rng::new(38);
    let mut contacts = 0;
    for (size, cell) in [(16, 1.0), (24, 0.5), (10, 4.0)] {
        let mut w = yard(&mut rng, size, cell, 12, 20);
        assert!(w.check_against_scans(true));
        let bodies: Vec<EntityId> = w.entities.iter().filter(|e| e.body.is_some()).map(|e| e.id).collect();
        for step in 0..150 {
            if step % 20 == 0 {
                for &id in &bodies {
                    let driving = w.get(id).unwrap().body.as_ref().unwrap().drive.is_some();
                    let wish = if driving {
                        [rng.range_i32(-1000, 1000) as f64 / 1000.0, rng.range_i32(-1000, 1000) as f64 / 1000.0]
                    } else {
                        [rng.range_i32(-2000, 2000) as f64 / 1000.0, rng.range_i32(-2000, 2000) as f64 / 1000.0]
                    };
                    assert!(w.wish_by_code(id, wish, driving));
                }
            }
            if step % 37 == 0 {
                let id = bodies[rng.below(bodies.len() as u32) as usize];
                w.get_mut(id).unwrap().enabled = step % 2 == 0;
            }
            steps(&mut w, 1);
            w.verify_index().unwrap();
        }
        contacts += w.events.all().iter().filter(|e| e.kind == EventKind::Hit).count();
    }
    assert!(contacts > 20, "the worlds were crowded enough to collide: {contacts} hits");
}

#[test]
fn the_same_bodies_reach_the_same_state_and_a_world_without_them_hashes_as_before() {
    let run = || {
        let mut rng = Rng::new(7);
        let mut w = yard(&mut rng, 16, 1.0, 10, 10);
        let ids: Vec<EntityId> = w.entities.iter().filter(|e| e.body.is_some()).map(|e| e.id).collect();
        for (i, id) in ids.iter().enumerate() {
            let driving = w.get(*id).unwrap().body.as_ref().unwrap().drive.is_some();
            w.wish_by_code(*id, if driving { [0.8, 0.3] } else { [1.0 - i as f64 * 0.1, 0.5] }, driving);
        }
        steps(&mut w, 200);
        w.state_hash()
    };
    assert_eq!(run(), run());
    // A body changes the hash; its absence does not.
    let plain = world("[ground]\nsize = [4, 4]\n\n[[entity]]\nat = [1, 1]\nsprite = {}\n");
    let with = world("[ground]\nsize = [4, 4]\n\n[[entity]]\nat = [1, 1]\nsprite = {}\nbody = {}\n");
    assert_ne!(plain.state_hash(), with.state_hash());
    // Body::moved_velocity is read by game code (Step::velocity), so it must affect the state hash.
    let mut moved = with.clone();
    moved.get_mut(0).unwrap().body.as_mut().unwrap().moved_velocity = [1.5, -0.5];
    assert_ne!(with.state_hash(), moved.state_hash());
}

#[cfg(feature = "district")]
#[test]
fn edge_streets_are_reachable_when_ground_and_district_coexist() {
    // A 1x1 district (pitch 34 x 34 m, street 14 m -> outer edge streets span -7..41)
    // paired with a [ground] that extends further south for a depot yard ([0..60]).
    // Bodies must reach the north (y = -2) and west (x = -2) edge streets as well as the south yard (y = 50).
    let scene = r#"
[scene]
name = "edge_streets"

[district]
name = "EdgeTest"
seed = 1
blocks = [1, 1]
block = [20.0, 20.0]
street = 14.0
pavement = 3.0

[ground]
size = [60, 60]

[[entity]]
name = "north_car"
at = [17.0, -2.0]
heading = 0
body = { length = 4.4, width = 1.8, mass = 1200 }
drive = {}

[[entity]]
name = "west_car"
at = [-2.0, 17.0]
heading = 270
body = { length = 4.4, width = 1.8, mass = 1200 }
drive = {}

[[entity]]
name = "yard_walker"
at = [20.0, 50.0]
radius = 0.35
body = { mass = 75 }
"#;
    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"edge\"\ntemplate = \"open-world\"\n");
    vfs.insert("scenes/main.toml", scene);
    let mut loader = SceneLoader::new(&vfs);
    let def = loader.load_scene("scenes/main.toml").unwrap_or_else(|| panic!("{:#?}", loader.diags));
    assert!(loader.diags.iter().all(|d| !d.is_error()), "{:#?}", loader.diags);
    let mut w = World::new(&def, 1);

    let north = w.find("north_car").unwrap();
    let west = w.find("west_car").unwrap();
    let walker = w.find("yard_walker").unwrap();
    w.wish_by_code(north, [0.5, 0.0], true);
    w.wish_by_code(west, [0.5, 0.0], true);
    w.wish_by_code(walker, [0.0, 1.5], false);
    steps(&mut w, 60);

    // North edge street car stays in its lane y = -2.0 (not pushed to y >= +0.4 by [ground]) and drives east.
    let np = at(&w, north);
    assert!((np[1] - (-2.0)).abs() < 1e-6 && np[0] > 18.0, "north edge street car blocked: {np:?}");
    // West edge street car stays in its lane x = -2.0 (not pushed to x >= +0.4 by [ground]) and drives north.
    let wp = at(&w, west);
    assert!((wp[0] - (-2.0)).abs() < 1e-6 && wp[1] < 16.0, "west edge street car blocked: {wp:?}");
    // Walker in the south [ground] yard beyond the district (y = 50 > 41) walks south freely.
    let yp = at(&w, walker);
    assert!(yp[1] > 51.0, "south yard walker blocked: {yp:?}");
    // Zero edge hits occurred.
    assert!(hits(&w, north).is_empty() && hits(&w, west).is_empty() && hits(&w, walker).is_empty());
}

#[test]
fn body_pushing_a_wall_reports_zero_speed() {
    let mut w = world(
        r#"
[ground]
size = [20, 12]

[[entity]]
name = "wall"
pos = [12, 0]
footprint = [1, 12]
solid = true
block = {}

[[entity]]
name = "car"
at = [9.2, 4.0]
heading = 0
body = { length = 4.4, width = 1.8, mass = 1200, bounce = 0.25 }
drive = { power = 8, brake = 12, top = 18, reverse = 6, steer = 30, grip = 0.85, drag = 0.25 }

[[entity]]
name = "walker"
at = [11.1, 8.0]
radius = 0.35
body = { mass = 75, bounce = 0.2 }
"#,
    );
    let car = w.find("car").unwrap();
    let walker = w.find("walker").unwrap();
    w.wish_by_code(car, [1.0, 0.0], true);
    w.wish_by_code(walker, [4.0, 0.0], false);
    // Let initial impact settle into resting contact against the wall.
    steps(&mut w, 120);
    for step in 0..60 {
        steps(&mut w, 1);
        let cb = w.get(car).unwrap().body.as_ref().unwrap();
        let wb = w.get(walker).unwrap().body.as_ref().unwrap();
        assert_eq!(cb.speed(), 0.0, "step {step}: car pushing wall must report 0 m/s, got {:?}", cb.moved_velocity);
        assert_eq!(wb.speed(), 0.0, "step {step}: walker pushing wall must report 0 m/s, got {:?}", wb.moved_velocity);
    }
}
