use rwgpuengine::testing::{Recorder, TestWorld, hold, press, steps, tap_on};
use rwgpuengine::{Action, InputFrame, LiveInput, Session, System};

use crate::{Clock, Controls, Jobs, Repairs, game};

fn load_quarter() -> Session {
    TestWorld::new(include_str!("../scenes/quarter.toml"))
        .template("open-world")
        .prefabs_from(env!("CARGO_MANIFEST_DIR"))
        .start(game())
}

#[test]
fn quarter_loads_with_expected_district_and_job0() {
    let mut s = load_quarter();
    let lot_count = {
        let d = s.world.district.as_ref().expect("district");
        let t = s.world.traffic.as_ref().expect("traffic");
        assert_eq!(d.def.blocks, [6, 5]);
        assert!(d.lots.len() > 500 && d.lots.len() < 800, "unexpected building count: {}", d.lots.len());
        assert_eq!(t.cars.len(), 120);
        assert_eq!(t.people.len(), 300);
        d.lots.len()
    };

    // Step 1 frame so Jobs places marker at job 0 pickup.
    steps(&mut s, 1);
    let courier = s.world.find("courier").unwrap();
    let marker = s.world.find("marker").unwrap();
    let c_at = s.world.get(courier).unwrap().free.unwrap().at;
    let m_at = s.world.get(marker).unwrap().free.unwrap().at;
    assert!(c_at[1] < m_at[1], "job 0 pickup door should lie north of depot: courier={c_at:?}, marker={m_at:?}");
    let d = s.world.district.as_ref().unwrap();
    let south_depot: Vec<_> = d.lots.iter().filter(|l| l.block == [2, 0] && l.facing == 0).collect();
    assert!(south_depot.len() >= 4, "block (2,0) must have south-facing street doors");
    assert_eq!(lot_count, d.lots.len());
    assert_eq!(s.world.music(), Some("night_harbour"));
}

#[test]
fn board_by_tap_and_confirm_and_refuse_fast_exit() {
    let mut s = load_quarter();
    let courier = s.world.find("courier").unwrap();
    let car = s.world.find("courier_car").unwrap();
    let btn = s.world.find("btn_car").unwrap();

    // Tap the on-screen Drive button to board (touch-reachable rule).
    let tap = tap_on(btn);
    rwgpuengine::testing::call_with(&Controls, &mut s.world, &tap);
    assert_eq!(s.world.get(courier).unwrap().props.get("in_car"), Some(&rwgpuengine::PropValue::Bool(true)));
    assert!(!s.world.get(courier).unwrap().enabled);

    // Accelerate so car is moving too fast to exit.
    hold(&mut s, &[Action::Up], 40);
    let spd = {
        let v = s.world.get(car).unwrap().body.as_ref().unwrap().velocity;
        (v[0] * v[0] + v[1] * v[1]).sqrt()
    };
    assert!(spd > 3.0, "car should accelerate: spd={spd}");

    // Confirm while moving fast is refused.
    let mut press = InputFrame::default();
    press.pressed.insert(Action::Confirm);
    rwgpuengine::testing::call_with(&Controls, &mut s.world, &press);
    assert_eq!(s.world.get(courier).unwrap().props.get("in_car"), Some(&rwgpuengine::PropValue::Bool(true)));

    // Brake to a stop (~22 frames at brake=14), then Confirm exits cleanly.
    hold(&mut s, &[Action::Down], 22);
    rwgpuengine::testing::call_with(&Controls, &mut s.world, &press);
    assert_eq!(s.world.get(courier).unwrap().props.get("in_car"), Some(&rwgpuengine::PropValue::Bool(false)));
    assert!(s.world.get(courier).unwrap().enabled);
}

#[test]
fn pedestrian_contact_caps_speed_with_zero_harm() {
    let scene = r#"
[scene]
name = "nudge"
systems = ["controls", "repairs"]

[ground]
size = [40, 40]

[[entity]]
name = "courier"
at = [10.0, 10.0]
heading = 0.0
radius = 0.35
body = { mass = 75 }
props = { coins = 40, in_car = true, stall = 0, repairs_paid = 0, nudges = 0, shift_done = false, hint = "" }

[[entity]]
name = "courier_car"
at = [10.0, 10.0]
heading = 0.0
body = { length = 4.4, width = 1.8, mass = 1200, bounce = 0.1 }
drive = { power = 8.0, brake = 14.0, top = 20.0, reverse = 7.0, steer = 24.0, grip = 0.25, drag = 0.2 }

[[entity]]
name = "traffic_person_0"
at = [16.5, 10.0]
heading = 180.0
radius = 0.35
body = { mass = 75 }
"#;
    let mut s = TestWorld::new(scene).template("open-world").start(game());
    let courier = s.world.find("courier").unwrap();
    s.world.get_mut(courier).unwrap().enabled = false;
    hold(&mut s, &[Action::Up], 90);

    let coins = match s.world.get(courier).unwrap().props.get("coins") {
        Some(rwgpuengine::PropValue::Int(i)) => *i,
        _ => -1,
    };
    let repairs = match s.world.get(courier).unwrap().props.get("repairs_paid") {
        Some(rwgpuengine::PropValue::Int(i)) => *i,
        _ => -1,
    };
    let nudges = match s.world.get(courier).unwrap().props.get("nudges") {
        Some(rwgpuengine::PropValue::Int(i)) => *i,
        _ => 0,
    };
    assert_eq!(coins, 40, "nudging a pedestrian must cost zero coins (L2)");
    assert_eq!(repairs, 0, "nudging a pedestrian must incur zero repairs (L2)");
    assert!(nudges >= 1, "pedestrian nudge must be recorded");
}

#[test]
fn careful_courier_out_earns_reckless_driver() {
    let scene = r##"
[scene]
name = "crash"
systems = ["controls", "repairs"]

[ground]
size = [40, 20]

[[entity]]
name = "courier"
at = [10.0, 10.0]
heading = 0.0
radius = 0.35
body = { mass = 75 }
props = { coins = 40, in_car = true, stall = 0, repairs_paid = 0, nudges = 0, shift_done = false, hint = "" }

[[entity]]
name = "courier_car"
at = [10.0, 10.0]
heading = 0.0
body = { length = 4.4, width = 1.8, mass = 1200, bounce = 0.1 }
drive = { power = 8.0, brake = 14.0, top = 20.0, reverse = 7.0, steer = 24.0, grip = 0.25, drag = 0.2 }

[[entity]]
name = "post"
pos = [22, 10]
solid = true
block = { color = "#555555", height = 3.0 }
"##;
    let mut s = TestWorld::new(scene).template("open-world").start(game());
    let courier = s.world.find("courier").unwrap();
    let car = s.world.find("courier_car").unwrap();
    s.world.get_mut(courier).unwrap().enabled = false;
    hold(&mut s, &[Action::Up], 140);

    let coins = match s.world.get(courier).unwrap().props.get("coins") {
        Some(rwgpuengine::PropValue::Int(i)) => *i,
        _ => 999,
    };
    let repairs = match s.world.get(courier).unwrap().props.get("repairs_paid") {
        Some(rwgpuengine::PropValue::Int(i)) => *i,
        _ => 0,
    };
    assert!(
        coins < 40 && repairs > 0,
        "crashing into solid post must cost repair coins: coins={coins} repairs={repairs}"
    );
    let v = s.world.get(car).unwrap().body.as_ref().unwrap().velocity;
    let spd = (v[0] * v[0] + v[1] * v[1]).sqrt();
    assert!(spd < 1.5, "car should be stopped/stalled after crash: spd={spd}");
}

#[test]
fn bakery_opens_at_four_am_and_shift_ends_at_six_am() {
    // Fast clock: 180 game minutes per second -> 10 hours (18:00 -> 04:00) in 200 frames,
    // 12 hours (18:00 -> 06:00) in 240 frames.
    let scene = r#"
[scene]
name = "night_clock"
systems = ["clock", "jobs"]

[look]
hour = 18.0
minutes_per_second = 180.0

[ground]
size = [20, 20]

[[entity]]
name = "courier"
at = [5.0, 5.0]
heading = 0.0
radius = 0.35
body = { mass = 75 }
props = { coins = 40, in_car = false, job_index = 1, job_stage = 0, job_start = 0, job_pay = 18, jobs_done = 0, earned = 0, repairs_paid = 0, shift_done = false, bakery_open = false, clock = "18:00", job_text = "", job_sub = "", hint = "" }

[[entity]]
name = "courier_car"
at = [8.0, 5.0]
heading = 0.0
body = { length = 4.4, width = 1.8, mass = 1200 }
drive = {}
"#;
    let mut s = TestWorld::new(scene).template("open-world").start(game());
    let courier = s.world.find("courier").unwrap();

    // Before 04:00 (frame 180 -> 03:00)
    steps(&mut s, 180);
    assert_eq!(s.world.get(courier).unwrap().props.get("bakery_open"), Some(&rwgpuengine::PropValue::Bool(false)));
    assert_eq!(s.world.get(courier).unwrap().props.get("shift_done"), Some(&rwgpuengine::PropValue::Bool(false)));

    // After 04:00 (frame 210 -> 04:30)
    steps(&mut s, 30);
    assert_eq!(s.world.get(courier).unwrap().props.get("bakery_open"), Some(&rwgpuengine::PropValue::Bool(true)));
    assert_eq!(s.world.get(courier).unwrap().props.get("shift_done"), Some(&rwgpuengine::PropValue::Bool(false)));

    // At 06:00 (frame 245 -> past 06:00)
    steps(&mut s, 35);
    assert_eq!(s.world.get(courier).unwrap().props.get("shift_done"), Some(&rwgpuengine::PropValue::Bool(true)));
}

#[test]
fn walking_into_own_car_does_not_charge_repairs() {
    let scene = r#"
[scene]
name = "walk_to_car"
systems = ["controls", "repairs"]

[ground]
size = [20, 20]

[[entity]]
name = "courier"
at = [5.0, 5.0]
heading = 0.0
radius = 0.35
body = { mass = 75 }
props = { coins = 40, in_car = false, stall = 0, repairs_paid = 0, nudges = 0, shift_done = false, hint = "" }

[[entity]]
name = "courier_car"
at = [8.5, 5.0]
heading = 0.0
body = { length = 4.4, width = 1.8, mass = 1200 }
drive = {}
"#;
    let mut s = TestWorld::new(scene).template("open-world").start(game());
    let courier = s.world.find("courier").unwrap();
    hold(&mut s, &[Action::Up], 45);
    assert_eq!(s.world.get(courier).unwrap().props.get("coins"), Some(&rwgpuengine::PropValue::Int(40)));
    assert_eq!(s.world.get(courier).unwrap().props.get("repairs_paid"), Some(&rwgpuengine::PropValue::Int(0)));
}

#[test]
fn system_names_match_scene_contract() {
    let g = game();
    let names: Vec<&str> = g.systems().into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, vec![Controls::NAME, Repairs::NAME, Jobs::NAME, Clock::NAME, crate::Hud::NAME]);
}

#[test]
fn recorder_replays_boarding_and_driving_to_identical_hash() {
    let mut live = load_quarter();
    let mut rec = Recorder::new();
    // Board with press, drive east, steer north, and come to a stop.
    rec.press(&mut live, &[Action::Confirm]);
    rec.idle(&mut live, 4);
    rec.hold(&mut live, &[Action::Up], 90);
    for _ in 0..20 {
        rec.step_down(&mut live, &[Action::Up, Action::Right], &[]);
    }
    rec.hold(&mut live, &[Action::Down], 40);
    let end_frame = live.frame();
    let live_hash = live.hash_hex();
    let live_cam = live.camera;

    let toml = rec.to_playtest_toml("scenes/test.toml", "Recorded drive", end_frame);
    let mut replay = TestWorld::new(include_str!("../scenes/quarter.toml"))
        .template("open-world")
        .prefabs_from(env!("CARGO_MANIFEST_DIR"))
        .start_playtest(&toml, game());
    replay.run_to(end_frame);
    assert_eq!(replay.hash_hex(), live_hash);
    assert_eq!(replay.camera, live_cam);

    // Confirm press() and LiveInput work directly too.
    let mut s = load_quarter();
    press(&mut s, &[Action::Confirm]);
    let mut input = LiveInput::default();
    input.down.insert(Action::Up);
    s.step(&input);
    let courier = s.world.find("courier").unwrap();
    assert_eq!(s.world.get(courier).unwrap().props.get("in_car"), Some(&rwgpuengine::PropValue::Bool(true)));
}
