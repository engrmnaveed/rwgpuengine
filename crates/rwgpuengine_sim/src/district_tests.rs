//! Whole-district simulation tests (ADR 0039): colliders, road lanes and
//! crossings exist across the entire district with no camera required.

#![cfg(all(test, feature = "district", feature = "physics"))]

use rwgpuengine_data::{SceneLoader, Vfs};

use crate::events::EventKind;
use crate::input::InputFrame;
use crate::world::{NoSystems, World};

const OPEN_WORLD: &str = "[project]\nname = \"dtest\"\ntemplate = \"open-world\"\n";

fn load_world(scene_toml: &str) -> World {
    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", OPEN_WORLD);
    vfs.insert("scenes/main.toml", scene_toml);
    let mut loader = SceneLoader::new(&vfs);
    let scene = loader.load_scene("scenes/main.toml").unwrap_or_else(|| {
        panic!("scene failed to load: {:?}", loader.diags);
    });
    assert!(loader.diags.iter().all(|d| !d.is_error()), "errors: {:?}", loader.diags);
    let mut world = World::new(&scene, 7);
    world.check_against_scans(true);
    world
}

#[test]
fn whole_district_collides_in_far_corner_without_a_camera() {
    // 6x5 blocks = 544.8 x 358.0 m (Lantern Quarter's size), plus a car in the
    // far corner block (5, 4) heading straight into its first building lot.
    let base_scene = r#"
[scene]
name = "quarter"

[district]
name = "Lantern Quarter"
seed = 7
blocks = [6, 5]
block = [76.8, 57.6]
street = 14.0
pavement = 3.0

[[zone]]
kind = "rowhouses"
from = [0, 0]
to = [5, 4]

[[zone]]
kind = "shops"
from = [1, 1]
to = [4, 2]

[[zone]]
kind = "offices"
from = [2, 2]
to = [3, 3]

[[zone]]
kind = "park"
from = [4, 3]
to = [4, 3]

[[point]]
name = "west"
at = [20, 260]

[[point]]
name = "bend"
at = [240, 300]

[[point]]
name = "east"
at = [520, 250]

[[road]]
name = "Quay Road"
points = ["west", "bend", "east"]
width = 8.0
pavement = 3.0
"#;
    let probe = load_world(base_scene);
    let dw = probe.district.as_ref().expect("district world built");
    assert!(dw.lots.len() >= 550 && dw.lots.len() <= 850, "expected ~690 buildings, got {}", dw.lots.len());
    assert!(!dw.posts.is_empty(), "expected kerb posts/lamps/trees");
    assert!(!dw.lanes.is_empty(), "expected road lanes");
    assert!(!dw.crossings.is_empty(), "expected crossings");
    // Find a building lot in the far corner block (5, 4) on its south edge.
    let far_lot = dw
        .lots
        .iter()
        .filter(|l| l.block == [5, 4])
        .min_by(|a, b| a.mid[1].total_cmp(&b.mid[1]))
        .expect("far corner block (5, 4) has buildings");
    // Place a driven car 4 metres south of that building's south face (in the
    // street outside it) and drive it straight into the building (+y).
    let start_x = far_lot.mid[0];
    let start_y = far_lot.mid[1] - far_lot.half[1] - 4.0;
    let scene_with_car = format!(
        r#"{base_scene}
[[entity]]
name = "car"
at = [{start_x:.3}, {start_y:.3}]
heading = 90
body = {{ length = 4.4, width = 1.8, mass = 1200 }}
drive = {{}}
"#
    );
    let mut world = load_world(&scene_with_car);
    let car_id = world.find("car").expect("car exists");
    assert!(world.wish_by_code(car_id, [1.0, 0.0], true));
    for _ in 0..120 {
        world.tick(&InputFrame::default(), &mut NoSystems);
    }
    let hit_seen = world.events.all().iter().any(|e| e.kind == EventKind::Hit && e.entity == Some(car_id));
    assert!(hit_seen, "car in far corner (5, 4) must hit the district building with no camera");
    let pos = world.get(car_id).unwrap().free.as_ref().unwrap().at;
    let wall_y = far_lot.mid[1] - far_lot.half[1];
    assert!(pos[1] < wall_y, "car must stay outside the far-corner building wall (car y={}, wall y={wall_y})", pos[1]);
}

#[test]
fn multi_district_city_builds_and_steps_deterministically() {
    let scene = r#"
[scene]
name = "city"

[district]
name = "Metro"
seed = 11
blocks = [24, 20]
repeat = [6, 5]
block = [76.8, 57.6]
street = 14.0
pavement = 3.0

[[zone]]
kind = "rowhouses"
from = [0, 0]
to = [5, 4]

[[zone]]
kind = "shops"
from = [1, 1]
to = [4, 2]

[[zone]]
kind = "offices"
from = [2, 2]
to = [3, 3]

[[zone]]
kind = "park"
from = [4, 3]
to = [4, 3]

[[entity]]
name = "runner"
at = [2150.0, 1400.0]
heading = 0
body = { length = 4.4, width = 1.8, mass = 1200 }
drive = {}
"#;
    let mut a = load_world(scene);
    let mut b = load_world(scene);
    assert!(a.district.as_ref().unwrap().lots.len() > 8000, "24x20 city should have >8000 buildings");
    let ca = a.find("runner").unwrap();
    let cb = b.find("runner").unwrap();
    assert!(a.wish_by_code(ca, [1.0, 0.0], true));
    assert!(b.wish_by_code(cb, [1.0, 0.0], true));
    for _ in 0..20 {
        a.tick(&InputFrame::default(), &mut NoSystems);
        b.tick(&InputFrame::default(), &mut NoSystems);
    }
    assert_eq!(a.state_hash(), b.state_hash());
}

#[test]
fn named_empty_lot_leaves_space_for_game_and_preserves_neighbors() {
    let base = r#"
[scene]
name = "quarter"

[district]
name = "Quarter"
seed = 7
blocks = [2, 2]
block = [76.8, 57.6]
street = 14.0
pavement = 3.0
"#;
    let full = load_world(base);
    let dw_full = full.district.as_ref().expect("district built");
    assert!(dw_full.empty_lots.is_empty());
    let target = dw_full.lots.iter().find(|l| l.block == [0, 0] && l.index == 1).expect("block [0, 0] lot 1 exists");

    let with_depot = format!(
        r#"{base}
[[lot]]
name = "depot"
block = [0, 0]
index = 1
empty = true

[[entity]]
name = "car"
at = [{:.3}, {:.3}]
heading = 90
body = {{ length = 4.4, width = 1.8, mass = 1200 }}
drive = {{}}
"#,
        target.mid[0],
        target.lo[1] - 4.0,
    );
    let mut world = load_world(&with_depot);
    let dw = world.district.as_ref().expect("district with empty lot");
    assert_eq!(dw.lots.len() + 1, dw_full.lots.len());
    assert!(dw.lots.iter().all(|l| !(l.block == [0, 0] && l.index == 1)));
    // Every remaining lot keeps its exact footprint, door, and floors.
    let mut full_rest = dw_full.lots.iter().filter(|l| !(l.block == [0, 0] && l.index == 1));
    for lot in &dw.lots {
        let orig = full_rest.next().expect("same count");
        assert_eq!(lot.block, orig.block);
        assert_eq!(lot.index, orig.index);
        assert_eq!(lot.lo, orig.lo);
        assert_eq!(lot.hi, orig.hi);
        assert_eq!(lot.door, orig.door);
        assert_eq!(lot.floors, orig.floors);
    }
    let depot = dw.empty_lot("depot").expect("depot empty lot recorded");
    assert_eq!(depot.block, [0, 0]);
    assert_eq!(depot.index, 1);
    assert_eq!(depot.lo, target.lo);
    assert_eq!(depot.hi, target.hi);
    assert_eq!(depot.door, target.door);

    let depot_lo_y = depot.lo[1];

    // JSON dump exposes `empty_lots`.
    let json = crate::dump::district_json(&world);
    let empty_arr = json.get("empty_lots").and_then(|v| v.as_array()).expect("empty_lots in json");
    assert_eq!(empty_arr.len(), 1);
    assert_eq!(empty_arr[0].get("name").and_then(|v| v.as_str()), Some("depot"));

    // A car can drive straight across the empty lot's south boundary with no building hit.
    let car_id = world.find("car").expect("car exists");
    assert!(world.wish_by_code(car_id, [1.0, 0.0], true));
    for _ in 0..90 {
        world.tick(&InputFrame::default(), &mut NoSystems);
    }
    let hit_seen = world.events.all().iter().any(|e| e.kind == EventKind::Hit && e.entity == Some(car_id));
    assert!(!hit_seen, "car should drive into empty lot without hitting removed building");
    let pos = world.get(car_id).unwrap().free.as_ref().unwrap().at;
    assert!(pos[1] > depot_lo_y + 2.0, "car must enter the empty lot (y={}, lot lo y={depot_lo_y})", pos[1],);
}

#[test]
fn district_hits_name_buildings_lamps_and_trees() {
    use rwgpuengine_data::district::PostKind;

    let base = r#"
[scene]
name = "posts"

[district]
name = "Posts"
seed = 7
blocks = [2, 2]
block = [51.2, 38.4]
street = 14.0
pavement = 3.0

[[zone]]
kind = "rowhouses"
from = [0, 0]
to = [1, 1]

[[zone]]
kind = "park"
from = [1, 1]
to = [1, 1]
"#;
    let probe = load_world(base);
    let dw = probe.district.as_ref().expect("district");
    let lot = dw.lots.iter().find(|l| l.facing == 0).expect("south-facing building lot");
    let lamp = dw.posts.iter().find(|p| p.kind == PostKind::Lamp).expect("lamp post");
    let tree = dw.posts.iter().find(|p| p.kind == PostKind::Tree).expect("tree post");

    let run_hit = |start: [f64; 2], heading: f64| -> Vec<crate::Event> {
        let toml = format!(
            "{base}\n[[entity]]\nname = \"runner\"\nat = [{:.3}, {:.3}]\nheading = {heading:.1}\nradius = 0.35\nbody = {{ mass = 75 }}\n",
            start[0], start[1]
        );
        let mut w = load_world(&toml);
        let id = w.find("runner").unwrap();
        let (sn, cs) = rwgpuengine_core::math::sin_cos_deg64(heading);
        for _ in 0..40 {
            w.wish_by_code(id, [cs * 4.0, sn * 4.0], false);
            w.tick(&InputFrame::default(), &mut NoSystems);
        }
        w.events.all().iter().filter(|e| e.kind == EventKind::Hit && e.entity == Some(id)).cloned().collect()
    };

    // 1. Building hit: names building bx.by#index with against = "building".
    let b_hits = run_hit([lot.mid[0], lot.lo[1] - 1.5], 90.0);
    let b_want = format!("building {}.{}#{}", lot.block[0], lot.block[1], lot.index);
    assert!(
        b_hits.iter().any(|e| {
            e.data.get("against").and_then(|v| v.as_str()) == Some("building")
                && e.data.get("what").and_then(|v| v.as_str()) == Some(b_want.as_str())
                && e.message.contains(&b_want)
        }),
        "expected building hit naming `{b_want}`, got {b_hits:#?}"
    );

    // 2. Lamp post hit: names lamp bx.by#idx with against = "lamp".
    let l_hits = run_hit([lamp.at[0] - 1.5, lamp.at[1]], 0.0);
    let l_prefix = format!("lamp {}.{}#", lamp.block[0], lamp.block[1]);
    assert!(
        l_hits.iter().any(|e| {
            e.data.get("against").and_then(|v| v.as_str()) == Some("lamp")
                && e.data.get("what").and_then(|v| v.as_str()).is_some_and(|w| w.starts_with(&l_prefix))
                && e.message.contains(&l_prefix)
        }),
        "expected lamp hit naming `{l_prefix}...`, got {l_hits:#?}"
    );

    // 3. Tree post hit: names tree bx.by#idx with against = "tree".
    let t_hits = run_hit([tree.at[0] - 1.5, tree.at[1]], 0.0);
    let t_prefix = format!("tree {}.{}#", tree.block[0], tree.block[1]);
    assert!(
        t_hits.iter().any(|e| {
            e.data.get("against").and_then(|v| v.as_str()) == Some("tree")
                && e.data.get("what").and_then(|v| v.as_str()).is_some_and(|w| w.starts_with(&t_prefix))
                && e.message.contains(&t_prefix)
        }),
        "expected tree hit naming `{t_prefix}...`, got {t_hits:#?}"
    );
}
