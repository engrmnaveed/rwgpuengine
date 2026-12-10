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
