//! City simulation fixture shared by the runtime tests and `xtask wasm-check`.
//! It is game code for tests only, never part of either template's module.

use rwgpuengine_data::PropValue;
use rwgpuengine_sim::{Game, Phase, Step, System, TripStart};

pub fn game() -> Game {
    Game::new("city").system(CityEditDemo).system(RouteDemo)
}

struct RouteDemo;

impl System for RouteDemo {
    const NAME: &'static str = "route_demo";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, w: &mut Step) {
        if w.frame() == 0 {
            // Leave both solved lane keys and a pending request in the hashed queue.
            w.set_route_budget(1);
            w.request_route([0, 0], [16, 0]);
            w.request_route([16, 0], [0, 0]);
            w.request_route([4, 6], [12, 0]);
        } else {
            let hud = w.find("hud").unwrap();
            let route = w.route([0, 0], [16, 0]).into_route().unwrap();
            w.set(hud, "distance", PropValue::Int(i64::from(route.cells)));
            w.set(hud, "pending", PropValue::Int(w.route_queue_len() as i64));
        }
    }
}

struct CityEditDemo;
impl System for CityEditDemo {
    const NAME: &'static str = "city_edit_demo";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, w: &mut Step) {
        let f = w.frame();
        if f == 0 {
            // Cap drawn cars at 2 so trips 3 & 4 run as timed trips alongside drawn cars.
            w.set_city_traffic_cap(2);
            w.set_city_traffic_green_seconds(2.0);
            let _ = w.spawn_city_trip([0, 0], [16, 0], 1);
        }
        // Spawn car 2 on the approach stem just before the bridge is bulldozed on frame 480
        // (after car 1 has crossed onto the bridge around frame 380).
        if f == 460 {
            let _ = w.spawn_city_trip([0, 0], [16, 0], 2);
            // Trips 3 and 4 exceed drawn_cap=2 and become timed trips.
            assert_eq!(w.spawn_city_trip([0, 0], [16, 0], 3), TripStart::Timed);
            assert_eq!(w.spawn_city_trip([0, 0], [16, 0], 4), TripStart::Timed);
        }
        // Input action "confirm" bulldozes the fast 75 km/h bridge under active traffic.
        if w.input().pressed.contains(rwgpuengine_data::Action::Confirm) {
            for x in 5..=11 {
                if let Some(id) = w.find(&format!("b{x}")) {
                    w.enable(id, false);
                }
            }
        }
        if f == 481 {
            // The intermediate hash must exercise both forms of active trip.
            assert!(w.city_traffic().driving() > 0);
            assert_eq!(w.city_traffic().timed_count(), 2);
        }
        if let Some(hud) = w.find("hud") {
            let s = w.city_traffic().stats;
            let a = w.audit_city_traffic();
            let violations = a.out_of_lane + a.overlapping + a.on_removed_segment + a.red_light_entries;
            w.set(hud, "rerouted", PropValue::Int(s.rerouted as i64));
            w.set(hud, "evicted", PropValue::Int(s.evicted as i64));
            w.set(hud, "arrived", PropValue::Int(s.arrived as i64));
            w.set(hud, "timed_arrived", PropValue::Int(s.timed_arrived as i64));
            w.set(hud, "violations", PropValue::Int(violations as i64));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn project() -> rwgpuengine_data::Vfs {
    use rwgpuengine_data::Vfs;
    use std::fmt::Write;

    let mut scene = String::from(
        "[scene]\nname = \"city_edit\"\ncell = 8.0\nsystems = [\"city_edit_demo\"]\n\n[[entity]]\nname = \"hud\"\npos = [0, 2]\n",
    );
    for x in 0..=4 {
        let _ = writeln!(scene, "\n[[entity]]\nprefab = \"street\"\npos = [{x}, 0]");
    }
    for x in 5..=11 {
        let _ = writeln!(scene, "\n[[entity]]\nname = \"b{x}\"\nprefab = \"avenue\"\npos = [{x}, 0]");
    }
    for x in 12..=16 {
        let _ = writeln!(scene, "\n[[entity]]\nprefab = \"street\"\npos = [{x}, 0]");
    }
    for y in 1..=6 {
        let _ = writeln!(scene, "\n[[entity]]\nprefab = \"street\"\npos = [4, {y}]");
        let _ = writeln!(scene, "\n[[entity]]\nprefab = \"street\"\npos = [12, {y}]");
    }
    for x in 5..=11 {
        let _ = writeln!(scene, "\n[[entity]]\nprefab = \"street\"\npos = [{x}, 6]");
    }

    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"city_edit\"\ntemplate = \"grid-builder\"\n");
    vfs.insert("prefabs/street.toml", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n");
    vfs.insert("prefabs/avenue.toml", "tile = { color = \"#333\" }\nroad = { speed = 75 }\n");
    vfs.insert("scenes/routes.toml", scene.replace("city_edit_demo", "route_demo"));
    vfs.insert("scenes/main.toml", scene);
    vfs.insert(
        "tests/routes.toml",
        r#"
[test]
scene = "scenes/routes.toml"
frames = 2

[[expect]]
entity = "hud"
props = { distance = 16, pending = 2 }
"#,
    );
    // Compare cars, their active routes and timed trips just after the edit,
    // before the arrivals in the full playtest empty the lanes.
    vfs.insert(
        "tests/bridge_removed.toml",
        r#"
[test]
scene = "scenes/main.toml"
frames = 482

[[input]]
frame = 480
press = "confirm"

[[expect]]
entity = "hud"
props = { violations = 0, arrived = 0, timed_arrived = 0 }
props_at_least = { evicted = 1 }
"#,
    );
    vfs.insert(
        "tests/edit_under_traffic.toml",
        r#"
[test]
scene = "scenes/main.toml"
frames = 2200

[[input]]
frame = 480
press = "confirm"

[[expect]]
frame = 2200
event = "custom"
signal = "rerouted"
at_least = 2

[[expect]]
frame = 2200
entity = "hud"
props = { violations = 0, arrived = 2, timed_arrived = 2 }
props_at_least = { rerouted = 2, evicted = 1 }
"#,
    );

    vfs
}
