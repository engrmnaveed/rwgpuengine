//! Tests for routed city traffic (piece E8.3, ADR 0048): car-following,
//! timed signals, drawn-car cap + timed fallback, lazy re-routing on road
//! edits, mid-edge splits, determinism, and 1-hour invariant audits.

use std::fmt::Write;

use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{SceneLoader, Vfs};

use crate::code::{Game, Phase, Step, System};
use crate::events::EventKind;
use crate::world::city_traffic::TripStart;
use crate::world::network::LaneKey;
use crate::{InputFrame, NoSystems, Watch, World};

/// Build a world from `(name_or_empty, x, y, speed_kmh, enabled)` road cells via `SceneLoader`.
fn world_from_roads(cell_m: f64, systems: &[&str], roads: &[(&str, i32, i32, u16, bool)]) -> World {
    let mut scene = format!("[scene]\nname = \"city_traffic\"\ncell = {cell_m}\n");
    if !systems.is_empty() {
        let joined: Vec<String> = systems.iter().map(|s| format!("\"{s}\"")).collect();
        let _ = writeln!(scene, "systems = [{}]", joined.join(", "));
    }
    for &(name, x, y, speed, enabled) in roads {
        let prefab = if speed >= 75 { "avenue" } else { "street" };
        let _ = writeln!(scene, "\n[[entity]]");
        if !name.is_empty() {
            let _ = writeln!(scene, "name = \"{name}\"");
        }
        let _ = writeln!(scene, "prefab = \"{prefab}\"");
        let _ = writeln!(scene, "pos = [{x}, {y}]");
        if !enabled {
            let _ = writeln!(scene, "enabled = false");
        }
    }
    let mut vfs = Vfs::new();
    vfs.insert("prefabs/street.toml", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n");
    vfs.insert("prefabs/avenue.toml", "tile = { color = \"#333\" }\nroad = { speed = 75 }\n");
    vfs.insert("scenes/main.toml", scene);
    let mut loader = SceneLoader::new(&vfs);
    let def = loader.load_scene("scenes/main.toml").unwrap_or_else(|| panic!("scene failed: {:?}", loader.diags));
    World::new(&def, 1)
}

fn set_enabled(w: &mut World, name: &str, enabled: bool) {
    let id = w.find(name).unwrap_or_else(|| panic!("missing entity `{name}`"));
    w.get_mut(id).unwrap().enabled = enabled;
}

#[test]
fn car_follows_ahead_without_overlapping() {
    let roads: Vec<(&str, i32, i32, u16, bool)> = (0..=12).map(|x| ("", x, 0, 50, true)).collect();
    let mut w = world_from_roads(8.0, &[], &roads);
    let inp = InputFrame::default();
    let r = w.route([0, 0], [12, 0]).into_route().unwrap();
    assert!(matches!(w.spawn_city_trip_on_route(&r, 1), TripStart::Driving(_)));
    // Second car immediately has no entry room while car 1 is at s = 0.
    assert_eq!(w.spawn_city_trip_on_route(&r, 2), TripStart::WaitingRoom);

    let mut second_spawned = false;
    for _ in 0..900 {
        w.tick(&inp, &mut NoSystems);
        if !second_spawned && matches!(w.spawn_city_trip_on_route(&r, 2), TripStart::Driving(_)) {
            second_spawned = true;
        }
        assert!(w.audit_city_traffic().is_clean());
    }
    assert!(second_spawned, "second car should enter once lead car clears entry");
    assert_eq!(w.city_traffic().driving(), 0);
    assert_eq!(w.city_traffic().stats.arrived, 2);
}

#[test]
fn signal_stops_car_on_red_and_crosses_only_on_green() {
    // 4-way crossing at (8, 8) -> degree 4 -> signal = true.
    let mut roads = Vec::new();
    for x in 0..=16 {
        roads.push(("", x, 8, 50, true));
    }
    for y in 0..=16 {
        if y != 8 {
            roads.push(("", 8, y, 50, true));
        }
    }
    let mut w = world_from_roads(8.0, &[], &roads);
    w.set_city_traffic_green_seconds(16.0); // 960 frames (16.0 s) per phase at 60 Hz.
    let inp = InputFrame::default();

    let route = w.route([0, 8], [16, 8]).into_route().unwrap();
    assert_eq!(route.keys.len(), 2);
    let first_lane = w.network().lane_by_key(route.keys[0]).unwrap();
    let second_lane = w.network().lane_by_key(route.keys[1]).unwrap();
    let cross_node = w.network().lanes[first_lane as usize].to;
    assert!(w.network().nodes[cross_node as usize].signal, "4-way crossing must have a light");

    // Advance to the start of a 16 s RED phase for East-West so the car reaches the 64 m crossing
    // (~7 s later), comes to a full stop at the stop line, and waits for green.
    while w.city_traffic().is_green(w.network(), first_lane, w.frame) {
        w.tick(&inp, &mut NoSystems);
    }
    let TripStart::Driving(cid) = w.spawn_city_trip_on_route(&route, 7) else {
        panic!("expected car to spawn");
    };

    let mut stopped_at_red = false;
    let mut crossed_on_frame = None;
    for _ in 0..2000 {
        let frame_before = w.frame;
        let green_this_step = w.city_traffic().is_green(w.network(), first_lane, frame_before);
        let prev_lane = w.city_traffic().car(cid).map(|c| c.lane);
        w.tick(&inp, &mut NoSystems);
        if let Some(car) = w.city_traffic().car(cid) {
            if prev_lane == Some(first_lane) && car.lane == second_lane {
                assert!(green_this_step, "car crossed onto second lane during red on frame {frame_before}!");
                crossed_on_frame = Some(frame_before);
            }
            if car.lane == first_lane
                && !green_this_step
                && (car.s - w.network().lanes[first_lane as usize].length_m).abs() <= 0.10
                && car.v == 0.0
            {
                stopped_at_red = true;
            }
        }
        assert!(w.audit_city_traffic().is_clean());
    }
    assert!(stopped_at_red, "car should wait stopped at the red light stop line");
    assert!(crossed_on_frame.is_some(), "car should cross once the light turns green");
    assert_eq!(w.city_traffic().stats.arrived, 1);
    assert_eq!(w.city_traffic().stats.red_light_entries, 0);
}

#[test]
fn drawn_cap_routes_excess_trips_as_timed_and_counts_both() {
    let mut roads = Vec::new();
    for x in 0..=8 {
        roads.push(("", x, 0, 50, true));
    }
    for y in 1..=4 {
        roads.push(("", 0, y, 50, true));
        roads.push(("", 8, y, 50, true));
    }
    let mut w = world_from_roads(8.0, &[], &roads);
    w.set_city_traffic_cap(2);
    let inp = InputFrame::default();

    // Two distinct starting lanes so both drawn cars enter immediately without WaitingRoom.
    assert!(matches!(w.spawn_city_trip([0, 4], [8, 4], 1), TripStart::Driving(_)));
    assert!(matches!(w.spawn_city_trip([8, 4], [0, 4], 2), TripStart::Driving(_)));
    assert_eq!(w.city_traffic().driving(), 2);

    // Trips 3, 4, 5 exceed drawn_cap=2 and become timed trips.
    assert_eq!(w.spawn_city_trip([0, 4], [8, 4], 3), TripStart::Timed);
    assert_eq!(w.spawn_city_trip([0, 4], [8, 4], 4), TripStart::Timed);
    assert_eq!(w.spawn_city_trip([8, 4], [0, 4], 5), TripStart::Timed);
    assert_eq!(w.city_traffic().driving(), 2);
    assert_eq!(w.city_traffic().timed_count(), 3);

    for _ in 0..1800 {
        w.tick(&inp, &mut NoSystems);
        assert!(w.audit_city_traffic().is_clean());
    }
    assert_eq!(w.city_traffic().driving(), 0);
    assert_eq!(w.city_traffic().timed_count(), 0);
    assert_eq!(w.city_traffic().stats.arrived, 2);
    assert_eq!(w.city_traffic().stats.timed_arrived, 3);
}

#[test]
fn road_removal_evicts_cars_on_segment_and_lazily_reroutes_approaching_cars() {
    // Two routes from (0, 0) to (16, 0):
    //   - Approach stem: (0, 0) .. (4, 0) [50 km/h]
    //   - Fast bridge:   (4, 0) .. (12, 0) [75 km/h] — cells (5..=11, 0) named "b5".."b11"
    //   - Detour loop:   (4, 0) -> (4, 6) -> (12, 6) -> (12, 0) [50 km/h]
    //   - Exit stem:     (12, 0) .. (16, 0) [50 km/h]
    let mut owned: Vec<(String, i32, i32, u16, bool)> = Vec::new();
    for x in 0..=4 {
        owned.push((String::new(), x, 0, 50, true));
    }
    for x in 5..=11 {
        owned.push((format!("b{x}"), x, 0, 75, true));
    }
    for x in 12..=16 {
        owned.push((String::new(), x, 0, 50, true));
    }
    for y in 1..=6 {
        owned.push((String::new(), 4, y, 50, true));
        owned.push((String::new(), 12, y, 50, true));
    }
    for x in 5..=11 {
        owned.push((String::new(), x, 6, 50, true));
    }
    let refs: Vec<(&str, i32, i32, u16, bool)> =
        owned.iter().map(|(n, x, y, s, e)| (n.as_str(), *x, *y, *s, *e)).collect();
    let mut w = world_from_roads(8.0, &[], &refs);
    w.events.set_watch(Watch::everything());
    let inp = InputFrame::default();

    let fast_route = w.route([0, 0], [16, 0]).into_route().unwrap();
    let bridge_key = LaneKey { start: [4, 0], dir: 0 }; // 0 = East
    assert!(fast_route.keys.contains(&bridge_key), "initial route must use the fast bridge: {:?}", fast_route.keys);

    // Spawn car 1 and step until it has crossed onto the bridge (wait for the T-junction light).
    let bridge_lane = w.network().lane_by_key(bridge_key).unwrap();
    assert!(matches!(w.spawn_city_trip_on_route(&fast_route, 1), TripStart::Driving(0)));
    for _ in 0..1200 {
        w.tick(&inp, &mut NoSystems);
        if w.city_traffic().car(0).is_some_and(|c| c.lane == bridge_lane && c.s > 8.0) {
            break;
        }
    }
    let car1 = w.city_traffic().car(0).expect("car 1 should still be driving");
    assert_eq!(car1.lane, bridge_lane, "car 1 must be on the bridge before edit");

    // Spawn car 2 now on the approach stem (0,0)->(4,0); its future route still plans to take the bridge!
    assert!(matches!(w.spawn_city_trip_on_route(&fast_route, 2), TripStart::Driving(_)));

    // Bulldoze the entire bridge (5..=11, 0).
    for x in 5..=11 {
        set_enabled(&mut w, &format!("b{x}"), false);
    }
    w.tick(&inp, &mut NoSystems);
    let a0 = w.audit_city_traffic();
    assert!(a0.is_clean(), "audit must be clean immediately after road edit: {a0:?}");
    assert_eq!(a0.on_removed_segment, 0);
    assert_eq!(w.city_traffic().stats.evicted, 1, "car 1 on the bridge must be evicted");

    // Step until both cars arrive via the bottom detour.
    for _ in 0..2400 {
        w.tick(&inp, &mut NoSystems);
        assert!(w.audit_city_traffic().is_clean());
    }
    assert_eq!(w.city_traffic().driving(), 0);
    assert_eq!(w.city_traffic().evicted_waiting(), 0);
    assert_eq!(w.city_traffic().stats.arrived, 2, "both cars must arrive via the detour");
    assert!(
        w.city_traffic().stats.rerouted >= 2,
        "both evicted car 1 and lazily re-routed car 2 must count as rerouted, got {}",
        w.city_traffic().stats.rerouted
    );
    assert_eq!(w.city_traffic().stats.stranded, 0);

    let reroute_events = w
        .events
        .all()
        .iter()
        .filter(|e| e.kind == EventKind::Custom && e.data.get("signal").and_then(|v| v.as_str()) == Some("rerouted"))
        .count();
    assert!(reroute_events >= 2, "expected >= 2 custom rerouted events, got {reroute_events}");
}

#[test]
fn mid_edge_split_preserves_cars_and_reroutes_cleanly() {
    let mut roads: Vec<(&str, i32, i32, u16, bool)> = (0..=12).map(|x| ("", x, 0, 50, true)).collect();
    // Disabled perpendicular branch at (6, 1) that we enable mid-run to split the lane at (6, 0).
    roads.push(("branch", 6, 1, 50, false));
    let mut w = world_from_roads(8.0, &[], &roads);
    let inp = InputFrame::default();
    let r = w.route([0, 0], [12, 0]).into_route().unwrap();
    assert_eq!(r.keys.len(), 1);

    // Spawn 3 cars spaced along the 96 m lane (> 2.61 s = 157 frames apart so each clears 6.8 m).
    assert!(matches!(w.spawn_city_trip_on_route(&r, 1), TripStart::Driving(_)));
    for _ in 0..180 {
        w.tick(&inp, &mut NoSystems);
    }
    assert!(matches!(w.spawn_city_trip_on_route(&r, 2), TripStart::Driving(_)));
    for _ in 0..180 {
        w.tick(&inp, &mut NoSystems);
    }
    assert!(matches!(w.spawn_city_trip_on_route(&r, 3), TripStart::Driving(_)));
    for _ in 0..30 {
        w.tick(&inp, &mut NoSystems);
    }

    // Enable the branch -> splits (0,0)->(12,0) into (0,0)->(6,0) and (6,0)->(12,0).
    set_enabled(&mut w, "branch", true);
    w.tick(&inp, &mut NoSystems);
    assert!(w.audit_city_traffic().is_clean());
    assert_eq!(w.network().nodes.len(), 4);

    let mut arrived_cells = Vec::new();
    for _ in 0..1800 {
        w.tick(&inp, &mut NoSystems);
        for &(_, cell) in w.city_traffic_arrivals() {
            arrived_cells.push(cell);
        }
        assert!(w.audit_city_traffic().is_clean());
    }
    assert_eq!(w.city_traffic().driving(), 0);
    assert_eq!(w.city_traffic().stats.arrived, 3);
    assert_eq!(arrived_cells, vec![[12, 0], [12, 0], [12, 0]], "all 3 cars must reach the real destination [12, 0]");
    assert_eq!(w.city_traffic().stats.stranded, 0);
}

#[test]
fn isolated_road_removal_strands_cleanly_without_violation() {
    let roads: Vec<(&str, i32, i32, u16, bool)> =
        (0..=8).map(|x| (if x == 4 { "cut" } else { "" }, x, 0, 50, true)).collect();
    let mut w = world_from_roads(8.0, &[], &roads);
    let inp = InputFrame::default();
    assert!(matches!(w.spawn_city_trip([0, 0], [8, 0], 1), TripStart::Driving(_)));
    for _ in 0..60 {
        w.tick(&inp, &mut NoSystems);
    }
    // Cut the only connection at (4, 0).
    set_enabled(&mut w, "cut", false);
    for _ in 0..600 {
        w.tick(&inp, &mut NoSystems);
        assert!(w.audit_city_traffic().is_clean());
    }
    assert_eq!(w.city_traffic().driving(), 0);
    assert_eq!(w.city_traffic().stats.stranded, 1);
}

#[test]
fn determinism_and_pristine_hash_invariance() {
    let make = || {
        let mut roads = Vec::new();
        for x in 0..=8 {
            roads.push((if x == 4 { "cut" } else { "" }, x, 0, 75, true));
            roads.push(("", x, 4, 50, true));
        }
        for y in 1..4 {
            roads.push(("", 0, y, 50, true));
            roads.push(("", 8, y, 50, true));
        }
        world_from_roads(8.0, &[], &roads)
    };

    let run = || {
        let mut w = make();
        assert!(w.city_traffic().is_pristine());
        let h_pristine = w.state_hash();
        let inp = InputFrame::default();
        assert!(matches!(w.spawn_city_trip([0, 0], [8, 0], 1), TripStart::Driving(_)));
        assert_ne!(w.state_hash(), h_pristine);
        for f in 0..1400 {
            if f == 40 {
                set_enabled(&mut w, "cut", false);
            }
            w.tick(&inp, &mut NoSystems);
        }
        (w.state_hash(), w.city_traffic().stats, w.audit_city_traffic())
    };

    let (h1, s1, a1) = run();
    let (h2, s2, a2) = run();
    assert_eq!(h1, h2);
    assert_eq!(s1, s2);
    assert!(a1.is_clean() && a2.is_clean());
    assert_eq!(s1.arrived, 1);
    assert!(s1.rerouted >= 1);
}

#[test]
fn one_hour_invariant_audit_zero_violations() {
    // 3x3 block grid (pitch 4 cells of 8 m = 32 m per block, 16 crossings, 4 interior 4-way lights).
    // Runs 216,000 steps (1 full hour at 60 Hz) with continuous routed traffic plus a mid-run
    // road removal and restoration.
    struct TrafficLoop;
    impl System for TrafficLoop {
        const NAME: &'static str = "traffic_loop";
        const RUNS: Phase = Phase::AfterInput;

        fn step(&self, w: &mut Step) {
            let nodes: Vec<[i32; 2]> = w.network().nodes.iter().map(|n| n.cell).collect();
            if nodes.len() < 2 {
                return;
            }
            let frame = w.frame();
            let mut tries = 0u32;
            while w.city_traffic().driving() < 24 && tries < 8 {
                let mut rng = Rng::new(
                    frame.wrapping_mul(6364136223846793005) ^ u64::from(tries).wrapping_mul(1442695040888963407) ^ 99,
                );
                let a = rng.below(nodes.len() as u32) as usize;
                let mut b = rng.below(nodes.len() as u32) as usize;
                if a == b {
                    b = (b + 1) % nodes.len();
                }
                let _ = w.spawn_city_trip(nodes[a], nodes[b], tries);
                tries += 1;
            }
        }
    }

    let mut roads = Vec::new();
    for y in 0..=12 {
        for x in 0..=12 {
            if x % 4 == 0 || y % 4 == 0 {
                let name = if x == 6 && y == 4 { "mid_bridge" } else { "" };
                let spd = if x % 8 == 0 || y % 8 == 0 { 75 } else { 50 };
                roads.push((name, x, y, spd, true));
            }
        }
    }
    let mut w = world_from_roads(8.0, &["traffic_loop"], &roads);
    // Keep scan cross-checks off inside the tight loop; we run `audit_city_traffic` explicitly.
    w.check_against_scans(false);
    let mut game = Game::new("hour_test").system(TrafficLoop);
    game.select(&["traffic_loop".to_string()]).unwrap();
    game.start(&mut w);

    // 7,200 frames (2 min) in debug CI; full 1 hour (216,000 frames) in release builds.
    let frames = if cfg!(debug_assertions) { 7_200u64 } else { 216_000u64 };
    let remove_at = frames / 4;
    let restore_at = frames / 2;
    let inp = InputFrame::default();
    for f in 0..frames {
        if f == remove_at {
            set_enabled(&mut w, "mid_bridge", false);
        } else if f == restore_at {
            set_enabled(&mut w, "mid_bridge", true);
        }
        w.tick(&inp, &mut game);
        if f % 1_800 == 1_799 || f == remove_at || f == restore_at || f + 1 == frames {
            let a = w.audit_city_traffic();
            assert!(a.is_clean(), "audit failed at frame {f}: {a:?}");
        }
    }
    let final_audit = w.audit_city_traffic();
    assert!(final_audit.is_clean(), "final audit failed: {final_audit:?}");
    let min_arrived = if cfg!(debug_assertions) { 40 } else { 2_000 };
    let min_turns = if cfg!(debug_assertions) { 100 } else { 5_000 };
    assert!(final_audit.arrived >= min_arrived, "expected steady arrivals, got {final_audit:?}");
    assert!(w.city_traffic().stats.turns >= min_turns, "expected steady turns, got {:?}", w.city_traffic().stats);
}

#[test]
fn audit_detects_an_actual_red_light_turn_even_when_the_driver_sees_green() {
    use crate::world::{city_traffic::CityTraffic, routes::Router};
    let roads: Vec<_> = (0..=4)
        .flat_map(|x| (0..=4).map(move |y| (x, y)))
        .filter(|&(x, y)| x == 2 || y == 2)
        .map(|(x, y)| ("", x, y, 50, true))
        .collect();
    let mut w = world_from_roads(8.0, &[], &roads);
    let route = w.route([0, 2], [4, 2]).into_route().unwrap();
    let lane = route.lanes[0];
    let mut traffic = CityTraffic::new(60);
    let mut router = Router::new();
    let mut net = w.network().clone();
    let red = if traffic.is_green(&net, lane, 0) { traffic.green_frames } else { 0 };
    assert!(!traffic.is_green(&net, lane, red));
    // Inject a bad cached approach axis. The signal observer must still use
    // the actual incoming direction and retain the violation after arrival.
    net.lanes[lane as usize].horizontal = false;
    assert!(traffic.is_green(&net, lane, red));
    assert!(matches!(traffic.spawn_on_route(&net, &route, 7), TripStart::Driving(_)));
    for frame in red..red + traffic.green_frames {
        traffic.step(&net, &mut router, frame, 1.0 / 60.0, 0, 0);
    }
    assert_eq!(traffic.stats.arrived, 1);
    let audit = traffic.audit(&net);
    assert_eq!(audit.red_light_entries, 1);
    assert!(!audit.is_clean());
}

#[test]
fn state_hash_distinguishes_different_turns_beyond_the_next_lane() {
    // Two equally long branches around a block. Cache a route via each side,
    // then use them on identical maps with equal speeds.
    fn map(fast_row: i32) -> World {
        let mut roads = Vec::new();
        for x in 0..=12 {
            for y in 0..=4 {
                if x == 4
                    || x == 10
                    || (x == 2 && y <= 2)
                    || ((4..=10).contains(&x) && (y == 0 || y == 4))
                    || (y == 2 && !(4..=10).contains(&x))
                {
                    roads.push(("", x, y, if y == fast_row { 75 } else { 50 }, true));
                }
            }
        }
        world_from_roads(8.0, &[], &roads)
    }
    let via = |row| map(row).route([0, 2], [12, 2]).into_route().unwrap();
    let (north, south) = (via(0), via(4));
    assert_eq!(north.keys.len(), south.keys.len());
    assert_eq!(north.keys[..2], south.keys[..2]);
    assert_ne!(north.keys[2], south.keys[2]);
    let (mut a, mut b) = (map(-1), map(-1));
    assert_eq!(a.state_hash(), b.state_hash());
    assert_eq!(a.spawn_city_trip_on_route(&north, 42), TripStart::Driving(0));
    assert_eq!(b.spawn_city_trip_on_route(&south, 42), TripStart::Driving(0));
    assert_eq!(a.city_traffic().car(0), b.city_traffic().car(0));
    assert_ne!(a.state_hash(), b.state_hash());
}
