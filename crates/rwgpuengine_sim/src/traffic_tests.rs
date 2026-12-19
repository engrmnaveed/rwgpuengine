//! Tests for street traffic and pedestrians on a district's road network (ADR 0040):
//! - 1-hour (216,000-frame) zero-violation invariant test on a 6x5 district
//! - Player-car collision handover to ADR 0038 physics (verified against full scans)
//! - Pedestrian gentle nudge & walking-speed cap (Lantern Quarter L2)
//! - Step-work limit (`E0309`, `TRAFFIC_UPDATES_PER_STEP`)
//! - Determinism across independent runs and tick-rate updates

use rwgpuengine_core::limits;
use rwgpuengine_data::{SceneLoader, Vfs};

use crate::code::{Phase, Step};
use crate::events::EventKind;
use crate::{InputFrame, NoSystems, Systems, World};

fn traffic_scene(blocks: [u32; 2], cars: u32, people: u32, extra_entities: &str) -> String {
    format!(
        r##"
[scene]
name = "streets"

[district]
name = "Lantern Quarter"
seed = 7
blocks = [{bx}, {by}]
block = [76.8, 57.6]
street = 14.0
pavement = 3.0

[[zone]]
kind = "rowhouses"
from = [0, 0]
to = [{bx1}, {by1}]

[[zone]]
kind = "shops"
from = [1, 1]
to = [{bx2}, {by2}]

[[zone]]
kind = "park"
from = [{bx2}, {by2}]
to = [{bx2}, {by2}]

[traffic]
cars = {cars}
people = {people}
green_seconds = 12.0
speed = 9.0
walk_speed = 1.4
seed = 19

{extra_entities}
"##,
        bx = blocks[0],
        by = blocks[1],
        bx1 = blocks[0] - 1,
        by1 = blocks[1] - 1,
        bx2 = (blocks[0] - 1).min(3),
        by2 = (blocks[1] - 1).min(2),
    )
}

const PLAYER_CAR_PREFAB: &str = r##"
footprint = [5, 5]
body = { length = 4.4, width = 1.8, mass = 1200, bounce = 0.25 }
drive = { power = 12, brake = 18, top = 22, reverse = 6, steer = 40, grip = 0.85, drag = 1.5 }

[[shape]]
kind = "box"
at = [0.4, 1.6, 0.3]
size = [4.2, 1.8, 0.9]
color = "#2080d0"
"##;

fn load_world(scene: &str, seed: u64) -> World {
    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"traffic_test\"\ntemplate = \"open-world\"\n");
    vfs.insert("prefabs/player_car.toml", PLAYER_CAR_PREFAB);
    vfs.insert("scenes/main.toml", scene);
    let mut loader = SceneLoader::new(&vfs);
    let def = loader.load_scene("scenes/main.toml").unwrap_or_else(|| {
        panic!("traffic scene failed to load: {:?}", loader.diags);
    });
    World::new(&def, seed)
}

#[test]
fn district_traffic_keeps_invariants_and_is_deterministic() {
    let scene = traffic_scene([6, 5], 120, 300, "");
    let mut w1 = load_world(&scene, 7);
    let mut w2 = load_world(&scene, 7);
    let empty = InputFrame::default();
    let frames = if cfg!(debug_assertions) { 7_200 } else { 216_000 };

    for f in 0..frames {
        w1.tick(&empty, &mut NoSystems);
        if f < 600 {
            w2.tick(&empty, &mut NoSystems);
        }
        if f == 599 {
            assert_eq!(w1.state_hash(), w2.state_hash(), "traffic state hash must be deterministic");
        }
        // Audit periodically during the run, plus at the very end.
        if f % 1_800 == 1_799 || f + 1 == frames {
            let dw = w1.district.as_ref().unwrap();
            let audit = w1.traffic.as_ref().unwrap().audit(dw);
            assert_eq!(audit.out_of_lane, 0, "frame {f}: car left its lane");
            assert_eq!(audit.overlapping, 0, "frame {f}: cars overlapped on a lane");
            assert_eq!(audit.red_light_entries, 0, "frame {f}: car entered on a red light");
        }
    }

    let dw = w1.district.as_ref().unwrap();
    let audit = w1.traffic.as_ref().unwrap().audit(dw);
    assert!(audit.crossed > 200, "cars should cross intersections steadily, got {}", audit.crossed);
    assert!(
        audit.people_crossed > 200,
        "pedestrians should cross intersections steadily, got {}",
        audit.people_crossed
    );
    assert!(w1.limits_hit().is_empty(), "normal traffic must not hit any limit: {:?}", w1.limits_hit());
}

#[test]
#[ignore = "full 1-hour (216,000 frames) run — run in --release for N3 gate"]
fn one_hour_traffic_zero_violations() {
    let scene = traffic_scene([6, 5], 120, 300, "");
    let mut world = load_world(&scene, 7);
    let empty = InputFrame::default();
    let total = 216_000u64; // 1 hour at 60 Hz
    for f in 0..total {
        world.tick(&empty, &mut NoSystems);
        if f % 6_000 == 5_999 || f + 1 == total {
            let dw = world.district.as_ref().unwrap();
            let audit = world.traffic.as_ref().unwrap().audit(dw);
            assert_eq!(audit.out_of_lane, 0, "frame {f}: out_of_lane");
            assert_eq!(audit.overlapping, 0, "frame {f}: overlapping");
            assert_eq!(audit.red_light_entries, 0, "frame {f}: red_light_entries");
        }
    }
    let dw = world.district.as_ref().unwrap();
    let audit = world.traffic.as_ref().unwrap().audit(dw);
    assert!(audit.crossed > 10_000, "1 hour should have > 10,000 car crossings, got {}", audit.crossed);
    assert!(
        audit.people_crossed > 5_000,
        "1 hour should have > 5,000 pedestrian crossings, got {}",
        audit.people_crossed
    );
    eprintln!(
        "1h traffic audit (216,000 frames): crossed={} people_crossed={} out_of_lane={} overlapping={} red_light={} hash={:016x}",
        audit.crossed,
        audit.people_crossed,
        audit.out_of_lane,
        audit.overlapping,
        audit.red_light_entries,
        world.state_hash()
    );
}

struct StraightDrive {
    throttle: f64,
}

impl Systems for StraightDrive {
    fn run(&mut self, phase: Phase, world: &mut World, input: &InputFrame) {
        if phase != Phase::AfterInput {
            return;
        }
        let mut s = Step::new(world, input, "drive");
        if let Some(id) = s.find("player_car") {
            s.drive(id, self.throttle, 0.0);
        }
    }
}

#[test]
fn player_car_hits_traffic_car_and_hands_over_to_physics() {
    // First probe where traffic car 0 starts so we can place the player car directly ahead of it on the same lane.
    let probe = load_world(&traffic_scene([6, 5], 120, 120, ""), 7);
    let dw = probe.district.as_ref().unwrap();
    let target = probe.traffic.as_ref().unwrap().cars[0];
    let lane = &dw.lanes[target.lane as usize];
    // Place the player car 10 m ahead of car 0, facing car 0 head-on!
    let ahead_s = (target.s + 10.0).min(lane.length - 4.0);
    let p = lane.point_at(ahead_s);
    let opposite_heading = (lane.heading + 180.0) % 360.0;

    let player_toml = format!(
        r##"
[[entity]]
name = "player_car"
prefab = "player_car"
at = [{x:.3}, {y:.3}]
heading = {h:.3}
"##,
        x = p[0],
        y = p[1],
        h = opposite_heading,
    );

    let mut world = load_world(&traffic_scene([6, 5], 120, 120, &player_toml), 7);
    // ADR 0026: verify O(1) block-lane broad-phase against a full scan on every step.
    world.check_against_scans(true);

    let mut driver = StraightDrive { throttle: 1.0 };
    let empty = InputFrame::default();
    let mut handed_id = None;
    for _ in 0..180 {
        world.tick(&empty, &mut driver);
        if let Some(eid) = world.traffic.as_ref().unwrap().cars[0].handed_over {
            handed_id = Some(eid);
            break;
        }
    }
    let eid = handed_id.expect("head-on player car should strike traffic_car_0 and trigger handover");
    assert!(world.traffic.as_ref().unwrap().stats.handovers >= 1);
    let entity = world.get(eid).unwrap();
    assert_eq!(entity.name.as_deref(), Some("traffic_car_0"));
    assert!(entity.body.is_some(), "handed-over car must become a physics body");

    // Verify a Hit event recorded the handover.
    let saw_hit = world.events.all().iter().any(|ev| {
        ev.kind == EventKind::Hit && ev.message.contains("traffic_car_0") && ev.message.contains("left lane")
    });
    assert!(saw_hit, "event log should record the traffic_car_0 handover hit");

    // Coast both cars for 120 frames under ADR 0038 physics (no throttle).
    let pos_before = world.get(eid).unwrap().free.unwrap().at;
    driver.throttle = 0.0;
    for _ in 0..120 {
        world.tick(&empty, &mut driver);
    }
    let pos_after = world.get(eid).unwrap().free.unwrap().at;
    let moved = ((pos_after[0] - pos_before[0]).powi(2) + (pos_after[1] - pos_before[1]).powi(2)).sqrt();
    assert!(moved > 0.05, "handed-over car should coast under ADR 0038 physics (moved {moved:.3} m)");
    let final_speed = {
        let v = world.get(eid).unwrap().body.as_ref().unwrap().velocity;
        (v[0] * v[0] + v[1] * v[1]).sqrt()
    };
    assert!(final_speed < 0.5, "handed-over car should decelerate toward rest, got {final_speed:.3} m/s");
}

#[test]
fn player_car_nudges_pedestrian_gently_and_caps_speed() {
    let probe = load_world(&traffic_scene([6, 5], 10, 120, ""), 7);
    let dw = probe.district.as_ref().unwrap();
    let traffic = probe.traffic.as_ref().unwrap();
    // Pick a pedestrian away from lane ends and with a clear 5 m run-up along the kerb.
    let person = traffic
        .people
        .iter()
        .copied()
        .find(|p| {
            let l = &dw.lanes[p.lane as usize];
            if p.s < 12.0 || p.s + 12.0 > l.length {
                return false;
            }
            let start = l.pavement_point_at(p.s + 6.0);
            let mid = l.pavement_point_at(p.s + 3.0);
            dw.posts.iter().all(|post| {
                let d1 = (post.at[0] - start[0]).hypot(post.at[1] - start[1]);
                let d2 = (post.at[0] - mid[0]).hypot(post.at[1] - mid[1]);
                d1 > 2.5 && d2 > 2.5
            }) && dw.lots.iter().all(|lot| {
                !(start[0] >= lot.lo[0] - 1.5
                    && start[0] <= lot.hi[0] + 1.5
                    && start[1] >= lot.lo[1] - 1.5
                    && start[1] <= lot.hi[1] + 1.5)
            })
        })
        .expect("should find a pedestrian with a clear 6 m run-up");
    let lane = &dw.lanes[person.lane as usize];
    let start_s = person.s + 6.0;
    let p = lane.pavement_point_at(start_s);
    let opposite_heading = (lane.heading + 180.0) % 360.0;

    let player_toml = format!(
        r##"
[[entity]]
name = "player_car"
prefab = "player_car"
at = [{x:.3}, {y:.3}]
heading = {h:.3}
"##,
        x = p[0],
        y = p[1],
        h = opposite_heading,
    );

    let mut world = load_world(&traffic_scene([6, 5], 10, 120, &player_toml), 7);
    world.check_against_scans(true);
    let mut driver = StraightDrive { throttle: 1.0 };
    let empty = InputFrame::default();
    let mut handed_person = None;
    let mut car_speed_at_hit = f64::INFINITY;
    for _ in 0..180 {
        world.tick(&empty, &mut driver);
        if let Some(eid) = world.traffic.as_ref().unwrap().people[person.id as usize].handed_over {
            handed_person = Some(eid);
            let v = world.by_name("player_car").unwrap().body.as_ref().unwrap().velocity;
            car_speed_at_hit = (v[0] * v[0] + v[1] * v[1]).sqrt();
            break;
        }
    }
    let eid = handed_person.expect("car driving along kerb should reach the pedestrian");
    let expected_name = format!("traffic_person_{}", person.id);
    assert_eq!(world.get(eid).unwrap().name.as_deref(), Some(expected_name.as_str()));
    assert!(
        car_speed_at_hit <= 2.05,
        "Lantern Quarter L2: car touching a pedestrian must slow to <= 2 m/s, got {car_speed_at_hit:.3}"
    );
    let saw_hit = world.events.all().iter().any(|ev| {
        ev.kind == EventKind::Hit && ev.message.contains(&expected_name) && ev.message.contains("stepped aside")
    });
    assert!(saw_hit, "event log should record pedestrian nudge handover");
}

#[test]
fn traffic_step_limit_e0309_cuts_step_cleanly() {
    // 20,000 cars + 35,000 people = 55,000 > TRAFFIC_UPDATES_PER_STEP (50,000),
    // while each individual count stays within its load limit.
    let scene = traffic_scene([30, 30], 20_000, 35_000, "");
    let mut world = load_world(&scene, 7);
    let empty = InputFrame::default();
    world.tick(&empty, &mut NoSystems);
    assert!(
        world.limits_hit().iter().any(|h| h.limit.name == limits::TRAFFIC_UPDATES_PER_STEP.name),
        "exceeding 50,000 traffic updates must record TRAFFIC_UPDATES_PER_STEP: {:?}",
        world.limits_hit()
    );
    let saw_err = world.events.all().iter().any(|ev| ev.kind == EventKind::Error && ev.message.contains("E0309"));
    assert!(saw_err, "hitting TRAFFIC_UPDATES_PER_STEP must write an E0309 error event");
}

#[test]
fn traffic_car_brakes_and_waits_for_parked_body_in_lane() {
    // Use a dense 3x3 district and park the player's car mid-lane clear of initial spawns.
    let probe = load_world(&traffic_scene([3, 3], 180, 60, ""), 7);
    let dw = probe.district.as_ref().unwrap();
    let t0 = probe.traffic.as_ref().unwrap();
    let clear_lane = dw
        .lanes
        .iter()
        .find(|l| {
            l.length >= 50.0
                && l.end_crossing != u32::MAX
                && t0.lane_cars[l.id as usize].iter().all(|&cid| (t0.cars[cid as usize].s - 28.0).abs() > 8.0)
        })
        .expect("lane >= 50 m with open spot at s = 28");
    let lane_id = clear_lane.id;
    let park_s = 28.0;
    let p = clear_lane.point_at(park_s);

    let parked_toml = format!(
        r##"
[[entity]]
name = "player_car"
prefab = "player_car"
at = [{x:.3}, {y:.3}]
heading = {h:.3}
"##,
        x = p[0],
        y = p[1],
        h = clear_lane.heading,
    );

    let mut world = load_world(&traffic_scene([3, 3], 180, 60, &parked_toml), 7);
    world.check_against_scans(true);
    let empty = InputFrame::default();
    let mut saw_waiting_car = false;
    for _ in 0..1200 {
        world.tick(&empty, &mut NoSystems);
        let t = world.traffic.as_ref().unwrap();
        if t.lane_cars[lane_id as usize].iter().any(|&cid| {
            let c = t.cars[cid as usize];
            c.s < park_s - 3.5 && c.s > park_s - 10.0 && c.v < 0.1
        }) {
            saw_waiting_car = true;
        }
    }
    let t = world.traffic.as_ref().unwrap();
    assert_eq!(t.stats.handovers, 0, "traffic must stop behind a parked car, never rear-end it");
    assert!(saw_waiting_car, "at least one traffic car should have approached and waited behind the parked car");
    let audit = t.audit(world.district.as_ref().unwrap());
    assert_eq!(audit.out_of_lane, 0);
    assert_eq!(audit.overlapping, 0);
    assert_eq!(audit.red_light_entries, 0);
}

#[test]
fn handed_over_car_and_person_return_to_clear_lanes() {
    // 1. Hand over a traffic car via head-on collision, then stop the player car and wait:
    //    the traffic car settles and rejoins a clear lane automatically, disabling its body.
    let probe = load_world(&traffic_scene([6, 5], 120, 120, ""), 7);
    let dw = probe.district.as_ref().unwrap();
    let target = probe.traffic.as_ref().unwrap().cars[0];
    let lane = &dw.lanes[target.lane as usize];
    let ahead_s = (target.s + 10.0).min(lane.length - 4.0);
    let p = lane.point_at(ahead_s);
    let player_toml = format!(
        "[[entity]]\nname = \"player_car\"\nprefab = \"player_car\"\nat = [{:.3}, {:.3}]\nheading = {:.3}\n",
        p[0],
        p[1],
        (lane.heading + 180.0) % 360.0,
    );
    let mut world = load_world(&traffic_scene([6, 5], 120, 120, &player_toml), 7);
    world.check_against_scans(true);
    let mut driver = StraightDrive { throttle: 1.0 };
    let empty = InputFrame::default();
    let mut car_eid = None;
    for _ in 0..180 {
        world.tick(&empty, &mut driver);
        if let Some(eid) = world.traffic.as_ref().unwrap().cars[0].handed_over {
            car_eid = Some(eid);
            break;
        }
    }
    let car_eid = car_eid.expect("head-on player car should hand over traffic_car_0");
    // Coast to a stop and wait for traffic_car_0 to settle and return to a clear lane.
    driver.throttle = 0.0;
    for _ in 0..420 {
        world.tick(&empty, &mut driver);
    }
    let t = world.traffic.as_ref().unwrap();
    assert!(t.cars[0].handed_over.is_none(), "handed-over traffic_car_0 should return to its lane");
    assert!(!world.get(car_eid).unwrap().enabled, "temporary physics body must be disabled after returning");
    let audit = t.audit(world.district.as_ref().unwrap());
    assert_eq!(audit.out_of_lane, 0);
    assert_eq!(audit.overlapping, 0);
    assert_eq!(audit.red_light_entries, 0);

    // 2. Hand over a pedestrian via kerb nudge, then move away: the pedestrian returns to the pavement.
    let probe2 = load_world(&traffic_scene([6, 5], 10, 120, ""), 7);
    let dw2 = probe2.district.as_ref().unwrap();
    let person = probe2
        .traffic
        .as_ref()
        .unwrap()
        .people
        .iter()
        .copied()
        .find(|p| {
            let l = &dw2.lanes[p.lane as usize];
            if p.s < 12.0 || p.s + 12.0 > l.length {
                return false;
            }
            let start = l.pavement_point_at(p.s + 6.0);
            let mid = l.pavement_point_at(p.s + 3.0);
            dw2.posts.iter().all(|post| {
                (post.at[0] - start[0]).hypot(post.at[1] - start[1]) > 2.5
                    && (post.at[0] - mid[0]).hypot(post.at[1] - mid[1]) > 2.5
            }) && dw2.lots.iter().all(|lot| {
                !(start[0] >= lot.lo[0] - 1.5
                    && start[0] <= lot.hi[0] + 1.5
                    && start[1] >= lot.lo[1] - 1.5
                    && start[1] <= lot.hi[1] + 1.5)
            })
        })
        .expect("pedestrian with clear run-up");
    let plane = &dw2.lanes[person.lane as usize];
    let pt = plane.pavement_point_at(person.s + 6.0);
    let p_toml = format!(
        "[[entity]]\nname = \"player_car\"\nprefab = \"player_car\"\nat = [{:.3}, {:.3}]\nheading = {:.3}\n",
        pt[0],
        pt[1],
        (plane.heading + 180.0) % 360.0,
    );
    let mut w2 = load_world(&traffic_scene([6, 5], 10, 120, &p_toml), 7);
    w2.check_against_scans(true);
    let mut driver2 = StraightDrive { throttle: 1.0 };
    let mut person_eid = None;
    for _ in 0..180 {
        w2.tick(&empty, &mut driver2);
        if let Some(eid) = w2.traffic.as_ref().unwrap().people[person.id as usize].handed_over {
            person_eid = Some(eid);
            break;
        }
    }
    let person_eid = person_eid.expect("car should nudge pedestrian into handover");
    // Reverse away briefly so the pavement is clear, then wait for automatic return.
    driver2.throttle = -1.0;
    for _ in 0..60 {
        w2.tick(&empty, &mut driver2);
    }
    driver2.throttle = 0.0;
    for _ in 0..360 {
        w2.tick(&empty, &mut driver2);
    }
    let t2 = w2.traffic.as_ref().unwrap();
    assert!(t2.people[person.id as usize].handed_over.is_none(), "handed-over pedestrian should return to pavement");
    assert!(!w2.get(person_eid).unwrap().enabled, "temporary pedestrian body must be disabled after returning");
    let audit2 = t2.audit(w2.district.as_ref().unwrap());
    assert_eq!(audit2.out_of_lane, 0);
    assert_eq!(audit2.overlapping, 0);
}

fn run_parked_and_handover_traffic_for(total_frames: u64) {
    // Place the player's car ahead of traffic_car_0 (head-on) on a 6x5 district with 120 cars and 300 people.
    let probe = load_world(&traffic_scene([6, 5], 120, 300, ""), 7);
    let dw = probe.district.as_ref().unwrap();
    let target_car = probe.traffic.as_ref().unwrap().cars[0];
    let lane = &dw.lanes[target_car.lane as usize];
    let ahead_s = (target_car.s + 10.0).min(lane.length - 4.0);
    let p_car = lane.point_at(ahead_s);

    // Pick a pedestrian with a clear 6 m run-up and place a second helper body (`nudger`) to knock them aside,
    // then park `player_car` squarely on an active traffic lane for the entire remaining run.
    let target_person = probe
        .traffic
        .as_ref()
        .unwrap()
        .people
        .iter()
        .copied()
        .find(|p| {
            let l = &dw.lanes[p.lane as usize];
            if p.s < 12.0 || p.s + 12.0 > l.length || p.lane == target_car.lane {
                return false;
            }
            let start = l.pavement_point_at(p.s + 6.0);
            let mid = l.pavement_point_at(p.s + 3.0);
            dw.posts.iter().all(|post| {
                (post.at[0] - start[0]).hypot(post.at[1] - start[1]) > 2.5
                    && (post.at[0] - mid[0]).hypot(post.at[1] - mid[1]) > 2.5
            }) && dw.lots.iter().all(|lot| {
                !(start[0] >= lot.lo[0] - 1.5
                    && start[0] <= lot.hi[0] + 1.5
                    && start[1] >= lot.lo[1] - 1.5
                    && start[1] <= lot.hi[1] + 1.5)
            })
        })
        .expect("pedestrian with clear run-up");
    let plane = &dw.lanes[target_person.lane as usize];
    let p_nudger = plane.pavement_point_at(target_person.s + 6.0);

    let extra = format!(
        r##"
[[entity]]
name = "player_car"
prefab = "player_car"
at = [{cx:.3}, {cy:.3}]
heading = {ch:.3}

[[entity]]
name = "nudger"
prefab = "player_car"
at = [{nx:.3}, {ny:.3}]
heading = {nh:.3}
"##,
        cx = p_car[0],
        cy = p_car[1],
        ch = (lane.heading + 180.0) % 360.0,
        nx = p_nudger[0],
        ny = p_nudger[1],
        nh = (plane.heading + 180.0) % 360.0,
    );

    let mut world = load_world(&traffic_scene([6, 5], 120, 300, &extra), 7);
    let empty = InputFrame::default();
    let player_id = world.find("player_car").unwrap();
    let nudger_id = world.find("nudger").unwrap();

    // Drive player_car into traffic_car_0 and nudger into target_person until both hand over.
    let (mut car_eid, mut person_eid) = (None, None);
    let mut car_done = false;
    let mut person_done = false;
    for _ in 0..180 {
        world.wish_by_code(player_id, [if car_done { 0.0 } else { 1.0 }, 0.0], true);
        world.wish_by_code(nudger_id, [if person_done { -1.0 } else { 1.0 }, 0.0], true);
        world.tick(&empty, &mut NoSystems);
        let t = world.traffic.as_ref().unwrap();
        if !car_done && let Some(eid) = t.cars[target_car.id as usize].handed_over {
            car_eid = Some(eid);
            car_done = true;
        }
        if !person_done && let Some(eid) = t.people[target_person.id as usize].handed_over {
            person_eid = Some(eid);
            person_done = true;
        }
        if car_done && person_done {
            break;
        }
    }
    let car_eid = car_eid.expect("traffic_car_0 should hand over");
    let person_eid = person_eid.expect("target_person should hand over");

    // Disable nudger (leaving only player_car parked squarely in the active lane) and let player_car stop.
    world.enable_by_code(nudger_id, false, "test");
    world.wish_by_code(player_id, [0.0, 0.0], true);

    // Wait 480 frames for player_car to stop and both handed-over actors to return, then run the remaining hour.
    for _ in 0..480 {
        world.tick(&empty, &mut NoSystems);
    }
    let t_mid = world.traffic.as_ref().unwrap();
    assert!(t_mid.cars[target_car.id as usize].handed_over.is_none(), "knocked-out car must return to lane");
    assert!(
        t_mid.people[target_person.id as usize].handed_over.is_none(),
        "knocked-out person must return to pavement"
    );
    assert!(!world.get(car_eid).unwrap().enabled, "returned car physics body must be disabled");
    assert!(!world.get(person_eid).unwrap().enabled, "returned person physics body must be disabled");
    let handovers_after_return = t_mid.stats.handovers;

    let remaining = total_frames.saturating_sub(world.frame);
    for f in 0..remaining {
        world.tick(&empty, &mut NoSystems);
        if f % 3_600 == 3_599 || f + 1 == remaining {
            let dw = world.district.as_ref().unwrap();
            let audit = world.traffic.as_ref().unwrap().audit(dw);
            assert_eq!(audit.out_of_lane, 0, "frame {}: out_of_lane", world.frame);
            assert_eq!(audit.overlapping, 0, "frame {}: overlapping", world.frame);
            assert_eq!(audit.red_light_entries, 0, "frame {}: red_light_entries", world.frame);
        }
    }
    let dw = world.district.as_ref().unwrap();
    let t = world.traffic.as_ref().unwrap();
    assert!(t.cars.iter().all(|c| c.handed_over.is_none()), "no cars left detached after parked-car run");
    assert!(t.people.iter().all(|p| p.handed_over.is_none()), "no people left detached after parked-car run");
    assert_eq!(
        t.stats.handovers, handovers_after_return,
        "parked player_car must not be rear-ended during the remaining run"
    );
    let audit = t.audit(dw);
    assert_eq!(audit.out_of_lane, 0);
    assert_eq!(audit.overlapping, 0);
    assert_eq!(audit.red_light_entries, 0);
    if total_frames >= 216_000 {
        assert!(audit.crossed > 5_000, "1h run should keep steady crossings, got {}", audit.crossed);
        assert!(
            audit.people_crossed > 5_000,
            "1h run should keep steady people crossings, got {}",
            audit.people_crossed
        );
        eprintln!(
            "1h parked+handover audit ({total_frames} frames): crossed={} people_crossed={} handovers={} out_of_lane=0 overlapping=0 red_light=0 hash={:016x}",
            audit.crossed,
            audit.people_crossed,
            t.stats.handovers,
            world.state_hash()
        );
    }
}

#[test]
fn traffic_parked_car_and_returned_handovers_stay_clean() {
    run_parked_and_handover_traffic_for(if cfg!(debug_assertions) { 7_200 } else { 216_000 });
}

#[test]
#[ignore = "full 1-hour (216,000 frames) run with parked car and handovers — run in --release for N14 gate"]
fn one_hour_traffic_with_parked_car_and_handovers() {
    run_parked_and_handover_traffic_for(216_000);
}

#[test]
fn returning_traffic_index_matches_scan_on_grid_and_diagonal_roads() {
    // A 3x3 district with a diagonal [[road]] and parked bodies along both grid
    // and diagonal lanes: checking mode verifies every car-slot and person-slot
    // index query against the full body scan.
    let diag_extra = r##"
[[point]]
name = "sw"
at = [10.0, 10.0]

[[point]]
name = "ne"
at = [170.0, 170.0]

[[road]]
name = "diag"
points = ["sw", "ne"]
width = 14.0
"##;
    let probe = load_world(&traffic_scene([3, 3], 60, 120, diag_extra), 7);
    let dw = probe.district.as_ref().unwrap();
    let t0 = probe.traffic.as_ref().unwrap();
    let mut extras = diag_extra.to_string();
    // Park cars right on the first 6 traffic cars and 6 pedestrians so they hand
    // over and have to search around parked blockers to find free return slots.
    for (k, c) in t0.cars.iter().take(6).enumerate() {
        let l = &dw.lanes[c.lane as usize];
        let p = l.point_at(c.s);
        extras.push_str(&format!(
            "\n[[entity]]\nname = \"blocker_c{k}\"\nprefab = \"player_car\"\nat = [{:.3}, {:.3}]\nheading = {:.3}\n",
            p[0], p[1], l.heading
        ));
    }
    for (k, p) in t0.people.iter().take(6).enumerate() {
        let l = &dw.lanes[p.lane as usize];
        let pt = l.pavement_point_at(p.s);
        extras.push_str(&format!(
            "\n[[entity]]\nname = \"blocker_p{k}\"\nat = [{:.3}, {:.3}]\nradius = 1.2\nbody = {{ mass = 500 }}\n",
            pt[0], pt[1]
        ));
    }
    let mut world = load_world(&traffic_scene([3, 3], 60, 120, &extras), 7);
    world.check_against_scans(true);
    let empty = InputFrame::default();
    for _ in 0..240 {
        world.tick(&empty, &mut NoSystems);
    }
    let t = world.traffic.as_ref().unwrap();
    assert!(t.stats.handovers >= 6, "expected multiple handovers, got {}", t.stats.handovers);
    assert!(world.limits_hit().is_empty(), "small test must not hit any limit: {:?}", world.limits_hit());
}

#[test]
fn handed_over_car_enters_index_with_body_reach_and_near_finds_it() {
    let probe = load_world(&traffic_scene([6, 5], 120, 60, ""), 7);
    let dw = probe.district.as_ref().unwrap();
    let target = probe.traffic.as_ref().unwrap().cars[0];
    let lane = &dw.lanes[target.lane as usize];
    let ahead_s = (target.s + 10.0).min(lane.length - 4.0);
    let p = lane.point_at(ahead_s);
    let player_toml = format!(
        "[[entity]]\nname = \"player_car\"\nprefab = \"player_car\"\nat = [{:.3}, {:.3}]\nheading = {:.3}\n",
        p[0],
        p[1],
        (lane.heading + 180.0) % 360.0,
    );
    let mut world = load_world(&traffic_scene([6, 5], 120, 60, &player_toml), 7);
    world.check_against_scans(true);
    let mut driver = StraightDrive { throttle: 1.0 };
    let empty = InputFrame::default();
    let mut car_eid = None;
    for _ in 0..180 {
        world.tick(&empty, &mut driver);
        if let Some(eid) = world.traffic.as_ref().unwrap().cars[0].handed_over {
            car_eid = Some(eid);
            break;
        }
    }
    let car_eid = car_eid.expect("head-on player car should hand over traffic_car_0");
    let e = world.get(car_eid).unwrap();
    let f = e.free.expect("handed-over car is free");
    let b = e.body.as_ref().expect("handed-over car has a body");
    assert_eq!(b.def.size(), Some([4.4, 1.8]));
    let reach = b.def.reach(0.0);
    assert_eq!(f.radius, reach, "handed-over car must enter the index with its half-diagonal reach");
    assert!((reach - (4.4_f64.hypot(1.8) * 0.5)).abs() < 1e-12);
    // Query 1.8 m from the car's centre with a 0.5 m radius: a wrong 0.25 m index
    // radius would miss the car here, whereas its real ~2.38 m reach finds it.
    let near = world.near([f.at[0] + 1.8, f.at[1]], 0.5).expect("near query within limit");
    assert!(near.contains(&car_eid), "near() must find handed-over traffic car #{car_eid} across its full reach");
}

#[test]
fn district_audit_catches_crossings_with_an_inverted_signal_phase() {
    let mut w = load_world(&traffic_scene([3, 3], 12, 0, ""), 7);
    // Give the drivers the opposite signal for every street. The audit
    // observes actual crossings independently of this cached phase.
    for lane in &mut std::sync::Arc::make_mut(w.district.as_mut().unwrap()).lanes {
        lane.phase ^= 1;
    }
    for _ in 0..1800 {
        w.tick(&InputFrame::default(), &mut NoSystems);
    }
    let audit = w.traffic.as_ref().unwrap().audit(w.district.as_ref().unwrap());
    assert!(audit.crossed > 0);
    assert_eq!(audit.red_light_entries, audit.crossed);
}
