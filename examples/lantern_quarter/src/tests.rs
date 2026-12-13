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
    let depot = d.empty_lot("depot").expect("named empty depot lot");
    assert_eq!(depot.block, [2, 0]);
    assert_eq!(depot.index, 4);
    assert!(d.lots.iter().all(|l| !(l.block == [2, 0] && l.index == 4)), "depot lot must have no procedural building");
    let look = s.scene.look.expect("look");
    assert_eq!(look.sunrise, 6.0);
    assert_eq!(look.sunset, 20.0);
    for name in ["depot", "depot_board", "depot_bench", "depot_bin", "depot_postbox", "depot_tree"] {
        let id = s.world.find(name).unwrap_or_else(|| panic!("missing {name}"));
        let e = s.world.get(id).unwrap();
        let x0 = f64::from(e.pos[0]) - 0.5;
        let y0 = f64::from(e.pos[1]) - 0.5;
        let x1 = x0 + f64::from(e.footprint[0]);
        let y1 = y0 + f64::from(e.footprint[1]);
        assert!(
            x0 >= depot.lo[0] && x1 <= depot.hi[0] && y0 >= depot.lo[1] && y1 <= depot.hi[1],
            "{name} footprint [{x0}..{x1}, {y0}..{y1}] must lie inside depot lot [{:?}..{:?}]",
            depot.lo,
            depot.hi
        );
    }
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

fn assert_eye_outside_buildings(s: &Session, label: &str) {
    let Some(eye) = s.camera_eye() else { return };
    let Some(district) = s.world.district.as_ref() else { return };
    let cell = s.world.cell;
    let ex = eye[0] * cell;
    let ey = eye[1] * cell;
    let ez = eye[2] * cell;
    for lot in &district.lots {
        let inside =
            ex > lot.lo[0] && ex < lot.hi[0] && ey > lot.lo[1] && ey < lot.hi[1] && ez >= 0.0 && ez < lot.height();
        assert!(
            !inside,
            "{label} frame {}: camera eye [{ex:.2}, {ey:.2}, {ez:.2}] entered building lot {:?}#{} [{:?}..{:?}, h={:.2}] (cam={:?})",
            s.frame(),
            lot.block,
            lot.index,
            lot.lo,
            lot.hi,
            lot.height(),
            s.camera
        );
    }
}

#[test]
fn camera_never_enters_a_building_across_lantern_quarter_playtests_and_orbits() {
    // 1. Check every single frame of walk, drive, deliver, touch_drive and night playtests.
    let cases: [(&str, &str, &str); 5] = [
        ("tests/walk.toml", include_str!("../scenes/quarter.toml"), include_str!("../tests/walk.toml")),
        ("tests/drive.toml", include_str!("../scenes/quarter.toml"), include_str!("../tests/drive.toml")),
        ("tests/deliver.toml", include_str!("../scenes/quarter.toml"), include_str!("../tests/deliver.toml")),
        ("tests/touch_drive.toml", include_str!("../scenes/quarter.toml"), include_str!("../tests/touch_drive.toml")),
        ("tests/night.toml", include_str!("../scenes/night_shots.toml"), include_str!("../tests/night.toml")),
    ];
    for (label, scene_toml, playtest_toml) in cases {
        let mut s = TestWorld::new(scene_toml)
            .template("open-world")
            .prefabs_from(env!("CARGO_MANIFEST_DIR"))
            .start_playtest(playtest_toml, game());
        let frames = s.script_frames().unwrap_or(0);
        let idle = LiveInput::default();
        assert_eye_outside_buildings(&s, label);
        for _ in 0..frames {
            s.step(&idle);
            assert_eye_outside_buildings(&s, label);
        }
    }

    // 2. Stand right beside a building wall and orbit 360 degrees: camera pulls in
    // whenever a building sits behind the courier and never enters any building.
    let mut s = load_quarter();
    let courier = s.world.find("courier").unwrap();
    let wall_lot =
        *s.world.district.as_ref().unwrap().lots.iter().find(|l| l.block == [2, 0] && l.facing == 0).unwrap();
    // Place courier 0.6 m south of block (2,0)'s south wall, facing south so the camera wants to sit inside the building.
    s.world.put_free(courier, [wall_lot.mid[0], wall_lot.lo[1] - 0.6, 0.0]);
    s.world.get_mut(courier).unwrap().free.as_mut().unwrap().heading = 270.0;
    let mut min_dist = f32::INFINITY;
    for step_idx in 0..36 {
        s.move_camera(&rwgpuengine::CameraMove { view: None, turn: 10.0, zoom: 1.0, pan: [0.0, 0.0] });
        steps(&mut s, 1);
        assert_eye_outside_buildings(&s, &format!("wall_orbit_{step_idx}"));
        if let Some(d) = s.camera.distance {
            min_dist = min_dist.min(d);
        }
    }
    assert!(min_dist < 4.0, "camera should pull inward when wall is behind actor: min_dist={min_dist}");
}

mod shift_autopilot {
    use rwgpuengine::math::{atan2_deg, sin_cos_deg64};
    use rwgpuengine::{Action, DistrictWorld, LiveInput, PropValue, Session};

    use super::Recorder;
    use crate::{ALIGHT_MAX_SPEED, BOARD_DIST};

    const SHIFT_FRAMES: u64 = 43_200;
    const REGEN_CMD: &str = "cargo test -p lantern_quarter regenerate_shift_playtests -- --ignored --nocapture";

    /// Cardinal street directions: 0 = +x (East), 1 = +y (North), 2 = -x (West), 3 = -y (South).
    const DIRS: [[f64; 2]; 4] = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];
    const DIR_STEP: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

    struct Driver {
        s: Session,
        rec: Recorder,
    }

    #[derive(Clone, Copy, Debug)]
    struct Segment {
        from: [f64; 2],
        to: [f64; 2],
        dir: [f64; 2],
        len: f64,
    }

    impl Segment {
        fn new(from: [f64; 2], to: [f64; 2]) -> Option<Self> {
            let dx = to[0] - from[0];
            let dy = to[1] - from[1];
            let len = (dx * dx + dy * dy).sqrt();
            if len < 0.25 {
                return None;
            }
            Some(Segment { from, to, dir: [dx / len, dy / len], len })
        }
    }

    fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
        let dx = a[0] - b[0];
        let dy = a[1] - b[1];
        (dx * dx + dy * dy).sqrt()
    }

    fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
        a[0] * b[0] + a[1] * b[1]
    }

    /// Signed shortest angular difference `target - cur` in `[-180, 180]`.
    fn angle_diff(target: f64, cur: f64) -> f64 {
        let mut d = (target - cur) % 360.0;
        if d > 180.0 {
            d -= 360.0;
        } else if d < -180.0 {
            d += 360.0;
        }
        d
    }

    fn lane_offset(d: &DistrictWorld) -> f64 {
        (d.def.street - 2.0 * d.def.pavement).max(2.0) * 0.25
    }

    fn nearest_dir(heading: f64) -> usize {
        let h = heading.rem_euclid(360.0);
        (((h + 45.0) / 90.0).floor() as usize) % 4
    }

    /// Find the street-grid point, orientation (`horiz = true` on `y = iy * py`,
    /// `horiz = false` on `x = ix * px`), and preferred curb-side travel direction
    /// (`Some(dir)`) so the courier steps out directly onto the door's pavement.
    fn door_street(d: &DistrictWorld, door: [f64; 2]) -> (bool, u32, f64, usize) {
        let [nx, ny] = d.def.blocks;
        let [px, py] = d.def.pitch();
        let iy = ((door[1] / py).round().clamp(0.0, f64::from(ny))) as u32;
        let ix = ((door[0] / px).round().clamp(0.0, f64::from(nx))) as u32;
        let y_st = f64::from(iy) * py;
        let x_st = f64::from(ix) * px;
        let dy = (door[1] - y_st).abs();
        let dx = (door[0] - x_st).abs();
        let pad = d.def.street * 0.5 + 3.0;
        if dy <= dx {
            // Door north of street (+y) -> westbound (2, lane at +loff); door south (-y) -> eastbound (0, lane at -loff).
            let want_dir = if door[1] >= y_st { 2 } else { 0 };
            (true, iy, door[0].clamp(pad, f64::from(nx) * px - pad), want_dir)
        } else {
            // Door east of avenue (+x) -> northbound (1, lane at +loff); door west (-x) -> southbound (3, lane at -loff).
            let want_dir = if door[0] >= x_st { 1 } else { 3 };
            (false, ix, door[1].clamp(pad, f64::from(ny) * py - pad), want_dir)
        }
    }

    /// Shortest forward-only street-grid route from `(start_x, start_y, start_dir)` to
    /// the target street segment in direction `want_dir` (when `Some`), avoiding 180-degree U-turns.
    fn plan_grid_route(
        d: &DistrictWorld,
        car_pos: [f64; 2],
        car_heading: f64,
        dst_horiz: bool,
        dst_idx: u32,
        dst_coord: f64,
        want_dir: Option<usize>,
    ) -> Vec<Segment> {
        let [nx, ny] = d.def.blocks;
        let [px, py] = d.def.pitch();
        let loff = lane_offset(d);
        let cx_n = (nx + 1) as usize;
        let cy_n = (ny + 1) as usize;
        let total = cx_n * cy_n * 4;
        let encode = |ix: u32, iy: u32, dir: usize| -> usize { ((iy as usize) * cx_n + (ix as usize)) * 4 + dir };
        let decode = |st: usize| -> (u32, u32, usize) {
            let dir = st % 4;
            let cell = st / 4;
            ((cell % cx_n) as u32, (cell / cx_n) as u32, dir)
        };

        // Determine the forward intersection the car first reaches along its current street.
        let (cur_horiz, cur_idx, _, _) = door_street(d, car_pos);
        let cur_dir = nearest_dir(car_heading);
        let (start_ix, start_iy, start_dir, entry_pt) = if cur_horiz {
            let dir = if cur_dir == 2 { 2 } else { 0 };
            let ix = if dir == 0 {
                ((car_pos[0] + 6.0) / px).ceil().clamp(0.0, f64::from(nx)) as u32
            } else {
                ((car_pos[0] - 6.0) / px).floor().clamp(0.0, f64::from(nx)) as u32
            };
            let y = f64::from(cur_idx) * py + if dir == 0 { -loff } else { loff };
            let x = f64::from(ix) * px;
            // If car is already ahead of the target on the exact same street and lane direction, drive straight!
            if dst_horiz && dst_idx == cur_idx && want_dir.is_none_or(|w| w == dir) {
                let ahead = if dir == 0 { dst_coord > car_pos[0] + 4.0 } else { dst_coord < car_pos[0] - 4.0 };
                if ahead {
                    return Segment::new(car_pos, [dst_coord, y]).into_iter().collect();
                }
            }
            (ix, cur_idx, dir, [x, y])
        } else {
            let dir = if cur_dir == 3 { 3 } else { 1 };
            let iy = if dir == 1 {
                ((car_pos[1] + 6.0) / py).ceil().clamp(0.0, f64::from(ny)) as u32
            } else {
                ((car_pos[1] - 6.0) / py).floor().clamp(0.0, f64::from(ny)) as u32
            };
            let x = f64::from(cur_idx) * px + if dir == 1 { loff } else { -loff };
            let y = f64::from(iy) * py;
            if !dst_horiz && dst_idx == cur_idx && want_dir.is_none_or(|w| w == dir) {
                let ahead = if dir == 1 { dst_coord > car_pos[1] + 4.0 } else { dst_coord < car_pos[1] - 4.0 };
                if ahead {
                    return Segment::new(car_pos, [x, dst_coord]).into_iter().collect();
                }
            }
            (cur_idx, iy, dir, [x, y])
        };

        // Candidate goal edges `(ix, iy, dir)` that traverse the street block holding `dst_coord`.
        let mut goals: Vec<(usize, [f64; 2])> = Vec::new();
        if dst_horiz {
            let block_ix = ((dst_coord / px).floor() as i32).clamp(0, nx as i32 - 1) as u32;
            let y_e = f64::from(dst_idx) * py - loff;
            let y_w = f64::from(dst_idx) * py + loff;
            if want_dir.is_none_or(|w| w == 0) {
                goals.push((encode(block_ix, dst_idx, 0), [dst_coord, y_e]));
            }
            if want_dir.is_none_or(|w| w == 2) {
                goals.push((encode(block_ix + 1, dst_idx, 2), [dst_coord, y_w]));
            }
        } else {
            let block_iy = ((dst_coord / py).floor() as i32).clamp(0, ny as i32 - 1) as u32;
            let x_n = f64::from(dst_idx) * px + loff;
            let x_s = f64::from(dst_idx) * px - loff;
            if want_dir.is_none_or(|w| w == 1) {
                goals.push((encode(dst_idx, block_iy, 1), [x_n, dst_coord]));
            }
            if want_dir.is_none_or(|w| w == 3) {
                goals.push((encode(dst_idx, block_iy + 1, 3), [x_s, dst_coord]));
            }
        }

        // Plain deterministic Dijkstra over `total <= 168` states (zero HashMap).
        let start_st = encode(start_ix, start_iy, start_dir);
        let mut best = vec![f64::INFINITY; total];
        let mut prev: Vec<Option<usize>> = vec![None; total];
        let mut used = vec![false; total];
        best[start_st] = 0.0;

        for _ in 0..total {
            let mut u = None;
            let mut u_cost = f64::INFINITY;
            for st in 0..total {
                if !used[st] && best[st] < u_cost {
                    u_cost = best[st];
                    u = Some(st);
                }
            }
            let Some(u) = u else { break };
            used[u] = true;
            let (ix, iy, dir) = decode(u);

            // Allow staying at `(ix, iy)` and rotating 90 deg only when entering the final block,
            // and moving one block forward along any non-180-deg direction.
            for (ndir, &[sx, sy]) in DIR_STEP.iter().enumerate() {
                if (ndir + 2) % 4 == dir {
                    continue;
                }
                let nix = ix as i32 + sx;
                let niy = iy as i32 + sy;
                if nix < 0 || nix > nx as i32 || niy < 0 || niy > ny as i32 {
                    continue;
                }
                let seg_cost = if ndir % 2 == 0 { px } else { py };
                let turn_pen = if ndir == dir { 0.0 } else { 18.0 };
                let v = encode(nix as u32, niy as u32, ndir);
                let cand = u_cost + seg_cost + turn_pen;
                if cand < best[v] {
                    best[v] = cand;
                    prev[v] = Some(u);
                }
            }
        }

        // Pick the cheapest goal state reachable without a 180-degree turn into the final block.
        let mut best_goal: Option<(usize, usize, [f64; 2], f64)> = None;
        for &(gst, stop_pt) in &goals {
            let (gix, giy, gdir) = decode(gst);
            for arrive_dir in 0..4 {
                if (arrive_dir + 2) % 4 == gdir {
                    continue;
                }
                let ast = encode(gix, giy, arrive_dir);
                if !best[ast].is_finite() {
                    continue;
                }
                let corner = [f64::from(gix) * px, f64::from(giy) * py];
                let extra = dist(corner, stop_pt) + if arrive_dir == gdir { 0.0 } else { 18.0 };
                let total_cost = best[ast] + extra;
                if best_goal.is_none_or(|(_, _, _, c)| total_cost < c) {
                    best_goal = Some((ast, gdir, stop_pt, total_cost));
                }
            }
        }

        let (goal_ast, goal_dir, stop_pt, _) = best_goal.expect("grid route must reach every district street");
        let mut states = Vec::new();
        let mut cur = goal_ast;
        states.push(cur);
        while let Some(p) = prev[cur] {
            cur = p;
            states.push(cur);
        }
        states.reverse();

        // Build exact lane-to-lane waypoints: at every 90-degree turn between perpendicular
        // lanes, the corner is `intersection + prev_right + next_right`, which is the exact
        // point where the two right-hand lanes cross (zero overshoot into oncoming lanes).
        let lane_right = |dir: usize| -> [f64; 2] {
            let dvec = DIRS[dir];
            [dvec[1] * loff, -dvec[0] * loff]
        };
        let mut pts: Vec<[f64; 2]> = Vec::new();
        pts.push(car_pos);
        // Merge the consecutive state sequence with the final goal block direction.
        let mut leg_dirs: Vec<usize> = Vec::new();
        for w in states.windows(2) {
            let (_, _, bdir) = decode(w[1]);
            leg_dirs.push(bdir);
        }
        leg_dirs.push(goal_dir);

        // First corner is `(start_ix, start_iy)` entering `leg_dirs[0]` from `start_dir`.
        let first_dir = leg_dirs[0];
        let c0 = if first_dir % 2 != start_dir % 2 {
            let r0 = lane_right(start_dir);
            let r1 = lane_right(first_dir);
            [f64::from(start_ix) * px + r0[0] + r1[0], f64::from(start_iy) * py + r0[1] + r1[1]]
        } else {
            entry_pt
        };
        pts.push(c0);

        for k in 1..states.len() {
            let (ix, iy, prev_dir) = decode(states[k]);
            let next_dir = leg_dirs[k];
            if prev_dir == next_dir {
                continue;
            }
            let r0 = lane_right(prev_dir);
            let r1 = lane_right(next_dir);
            pts.push([f64::from(ix) * px + r0[0] + r1[0], f64::from(iy) * py + r0[1] + r1[1]]);
        }
        pts.push(stop_pt);

        let mut segs: Vec<Segment> = Vec::new();
        for w in pts.windows(2) {
            if let Some(s) = Segment::new(w[0], w[1]) {
                segs.push(s);
            }
        }
        segs
    }

    impl Driver {
        fn new() -> Self {
            // Load the real project (matching `[sim] seed = 7`, `[display]`, and `scenes/quarter.toml`)
            // so recorded playtests replay identically in `lantern-quarter test`, wasm32, and the GPU players.
            let s = super::TestWorld::from_project(env!("CARGO_MANIFEST_DIR")).start(super::game());
            Driver { s, rec: Recorder::new() }
        }

        fn courier_id(&self) -> rwgpuengine::EntityId {
            self.s.world.find("courier").unwrap()
        }

        fn car_id(&self) -> rwgpuengine::EntityId {
            self.s.world.find("courier_car").unwrap()
        }

        fn marker_pos(&self) -> [f64; 2] {
            let m = self.s.world.find("marker").unwrap();
            let at = self.s.world.get(m).unwrap().free.unwrap().at;
            [at[0], at[1]]
        }

        fn courier_pos(&self) -> [f64; 2] {
            let at = self.s.world.get(self.courier_id()).unwrap().free.unwrap().at;
            [at[0], at[1]]
        }

        fn courier_heading(&self) -> f64 {
            self.s.world.get(self.courier_id()).unwrap().free.unwrap().heading
        }

        fn car_pos(&self) -> [f64; 2] {
            let at = self.s.world.get(self.car_id()).unwrap().free.unwrap().at;
            [at[0], at[1]]
        }

        fn car_heading(&self) -> f64 {
            self.s.world.get(self.car_id()).unwrap().free.unwrap().heading
        }

        fn car_vel(&self) -> [f64; 2] {
            self.s.world.get(self.car_id()).unwrap().body.as_ref().unwrap().velocity
        }

        fn car_speed(&self) -> f64 {
            let v = self.car_vel();
            (v[0] * v[0] + v[1] * v[1]).sqrt()
        }

        fn int_prop(&self, name: &str) -> i64 {
            match self.s.world.get(self.courier_id()).unwrap().props.get(name) {
                Some(PropValue::Int(i)) => *i,
                other => panic!("expected int prop {name}, got {other:?}"),
            }
        }

        fn bool_prop(&self, name: &str) -> bool {
            match self.s.world.get(self.courier_id()).unwrap().props.get(name) {
                Some(PropValue::Bool(b)) => *b,
                other => panic!("expected bool prop {name}, got {other:?}"),
            }
        }

        fn step_keys(&mut self, down: &[Action], press: &[Action]) {
            self.rec.step_down(&mut self.s, down, press);
        }

        fn step_idle(&mut self, n: u64) {
            let empty = LiveInput::default();
            for _ in 0..n {
                self.s.step(&empty);
            }
        }

        /// True when any traffic car (on-lane or handed over) or pedestrian lies in
        /// our car's forward braking corridor over the next 1.25 s.
        fn traffic_hazard_ahead(&self, speed: f64, seg_dir: [f64; 2], turning: bool, wait_frames: u32) -> bool {
            let Some(d) = self.s.world.district.as_ref() else { return false };
            let Some(t) = self.s.world.traffic.as_ref() else { return false };
            let cp = self.car_pos();
            let (sn, cs) = sin_cos_deg64(self.car_heading());
            let fwd = [cs, sn];
            let right = [sn, -cs];
            let seg_right = [seg_dir[1], -seg_dir[0]];
            let stop_dist = (speed * speed / 16.5 + speed * 0.7 + 7.5).clamp(7.5, 27.0);
            let our_v = speed.max(2.0);
            // If we have waited > 2 s, shrink lateral padding slightly to clear a stopped side car.
            let car_lat_lim = if wait_frames > 120 { 2.0 } else { 2.4 };

            let threatens = |op: [f64; 2], ov: [f64; 2], is_car: bool| -> bool {
                let lat_lim = if is_car { car_lat_lim } else { 1.35 };
                let fwd_lim =
                    if is_car { if turning { stop_dist.min(4.8) } else { stop_dist } } else { stop_dist.min(8.5) };
                let rel0 = [op[0] - cp[0], op[1] - cp[1]];
                let d2 = dot(rel0, rel0);
                if d2 > (stop_dist + 22.0) * (stop_dist + 22.0) {
                    return false;
                }
                let f0 = dot(rel0, fwd);
                let l0 = dot(rel0, right).abs();
                if f0 > 0.5 && f0 < fwd_lim && l0 < lat_lim {
                    return true;
                }
                // While turning into `seg_dir`, also guard the target lane corridor just ahead.
                if is_car && turning {
                    let fs = dot(rel0, seg_dir);
                    let ls = dot(rel0, seg_right).abs();
                    if fs > 0.5 && fs < stop_dist.min(10.0) && ls < 2.2 {
                        return true;
                    }
                }
                if !is_car {
                    return false;
                }
                // Check predicted intersection/crossing paths over t in 0.25..1.25 s.
                let pred_dir = if turning { seg_dir } else { fwd };
                let pred_right = if turning { seg_right } else { right };
                for step_i in 1..=5 {
                    let dt = f64::from(step_i) * 0.25;
                    let mp = [cp[0] + pred_dir[0] * (our_v * dt), cp[1] + pred_dir[1] * (our_v * dt)];
                    let tp = [op[0] + ov[0] * dt, op[1] + ov[1] * dt];
                    let rel = [tp[0] - mp[0], tp[1] - mp[1]];
                    let f = dot(rel, pred_dir);
                    let l = dot(rel, pred_right).abs();
                    if f > -2.2 && f < 5.0 && l < car_lat_lim + 0.15 {
                        return true;
                    }
                }
                false
            };

            for c in &t.cars {
                let (op, ov) = if let Some(eid) = c.handed_over {
                    let Some(e) = self.s.world.get(eid) else { continue };
                    let Some(f) = e.free else { continue };
                    let v = e.body.as_ref().map_or([0.0, 0.0], |b| b.velocity);
                    ([f.at[0], f.at[1]], v)
                } else {
                    let lane = &d.lanes[c.lane as usize];
                    (lane.point_at(c.s), [lane.dir[0] * c.v, lane.dir[1] * c.v])
                };
                if threatens(op, ov, true) {
                    return true;
                }
            }
            for p in &t.people {
                let (op, ov) = if let Some(eid) = p.handed_over {
                    let Some(e) = self.s.world.get(eid) else { continue };
                    let Some(f) = e.free else { continue };
                    let v = e.body.as_ref().map_or([0.0, 0.0], |b| b.velocity);
                    ([f.at[0], f.at[1]], v)
                } else {
                    let lane = &d.lanes[p.lane as usize];
                    (lane.pavement_point_at(p.s), [lane.dir[0] * p.v, lane.dir[1] * p.v])
                };
                if threatens(op, ov, false) {
                    return true;
                }
            }
            false
        }

        /// True when `courier_car` does not laterally overlap any traffic lane corridor.
        fn car_clears_all_lanes(&self) -> bool {
            let Some(d) = self.s.world.district.as_ref() else { return true };
            let cp = self.car_pos();
            let (sn, cs) = sin_cos_deg64(self.car_heading());
            let (hl, hw) = (2.2, 0.9);
            const CAR_SLOT_LAT: f64 = 1.15;
            for lane in &d.lanes {
                let ld = lane.dir;
                let r = [ld[1], -ld[0]];
                let rel = [cp[0] - lane.from[0], cp[1] - lane.from[1]];
                let s_mid = dot(rel, ld);
                let lat = dot(rel, r);
                let cos_d = (cs * ld[0] + sn * ld[1]).abs();
                let sin_d = (-sn * ld[0] + cs * ld[1]).abs();
                let half_s = hl * cos_d + hw * sin_d;
                let half_lat = hl * sin_d + hw * cos_d;
                if lat.abs() < half_lat + CAR_SLOT_LAT && s_mid + half_s > -0.5 && s_mid - half_s < lane.length + 2.0 {
                    return false;
                }
            }
            true
        }

        /// Walk cleanly on foot to `target` until `stop(self)` returns true (or `dist <= stop_dist`).
        fn walk_until(&mut self, target_fn: impl Fn(&Self) -> [f64; 2], stop: impl Fn(&Self) -> bool, max_steps: u64) {
            let mut steer: i8 = 0;
            let mut last_check_pos = self.courier_pos();
            let mut stuck_frames = 0u32;
            let mut sidestep_frames = 0u32;
            for _ in 0..max_steps {
                if stop(self) {
                    return;
                }
                let cp = self.courier_pos();
                let tp = target_fn(self);
                let want = atan2_deg(tp[1] - cp[1], tp[0] - cp[0]);
                let h = self.courier_heading();
                let mut err = angle_diff(want, h);

                // Simple obstacle-detour kick if a kerbside post blocks a straight walk.
                if sidestep_frames > 0 {
                    sidestep_frames -= 1;
                    err = angle_diff(want + 65.0, h);
                } else {
                    if dist(cp, last_check_pos) < 0.08 {
                        stuck_frames += 1;
                        if stuck_frames >= 18 {
                            sidestep_frames = 24;
                            stuck_frames = 0;
                        }
                    } else {
                        last_check_pos = cp;
                        stuck_frames = 0;
                    }
                }

                if steer == 0 {
                    if err > 4.0 {
                        steer = 1;
                    } else if err < -4.0 {
                        steer = -1;
                    }
                } else if (steer > 0 && err < 1.5) || (steer < 0 && err > -1.5) {
                    steer = 0;
                }

                let mut keys: Vec<Action> = Vec::with_capacity(2);
                if steer > 0 {
                    keys.push(Action::Right);
                } else if steer < 0 {
                    keys.push(Action::Left);
                }
                if err.abs() < 32.0 {
                    keys.push(Action::Up);
                }
                self.step_keys(&keys, &[]);
            }
            panic!(
                "walk_until timed out at frame {}: courier={:?}, target={:?}",
                self.s.frame(),
                self.courier_pos(),
                target_fn(self)
            );
        }

        fn walk_to_car_and_board(&mut self) {
            self.walk_until(|d| d.car_pos(), |d| dist(d.courier_pos(), d.car_pos()) <= BOARD_DIST - 0.6, 1_200);
            self.step_keys(&[], &[Action::Confirm]);
            assert!(self.bool_prop("in_car"), "failed to board car at frame {}", self.s.frame());
        }

        fn brake_to_stop(&mut self, max_steps: u64) {
            for _ in 0..max_steps {
                let v = self.car_vel();
                let (sn, cs) = sin_cos_deg64(self.car_heading());
                let along = dot(v, [cs, sn]);
                if along.abs() <= 0.25 && self.car_speed() <= ALIGHT_MAX_SPEED * 0.5 {
                    return;
                }
                if along > 0.25 {
                    self.step_keys(&[Action::Down], &[]);
                } else if along < -0.25 {
                    self.step_keys(&[Action::Up], &[]);
                } else {
                    self.step_keys(&[], &[]);
                }
            }
        }

        /// Drive the car along `segs` with hysteresis steering/throttle and traffic look-ahead.
        fn drive_segments(&mut self, segs: &[Segment], check_zero_repairs: bool, max_steps: u64) {
            if segs.is_empty() {
                self.brake_to_stop(120);
                return;
            }
            let mut idx = 0usize;
            let mut steer: i8 = 0;
            let mut gas: i8 = 0;
            let mut wait_frames = 0u32;
            let mut hazard_hold = 0u8;
            for _ in 0..max_steps {
                if check_zero_repairs {
                    let rep = self.int_prop("repairs_paid");
                    assert_eq!(
                        rep,
                        0,
                        "careful autopilot incurred repairs={rep} at frame {} pos={:?} h={:.1} seg={idx}/{}",
                        self.s.frame(),
                        self.car_pos(),
                        self.car_heading(),
                        segs.len()
                    );
                }
                let cp = self.car_pos();
                let h = self.car_heading();
                let (sn, cs) = sin_cos_deg64(h);
                let v = self.car_vel();
                let along = dot(v, [cs, sn]);

                // Advance segment close to the corner (3.4 m) so turns stay in our own lane.
                while idx + 1 < segs.len() {
                    let seg = segs[idx];
                    let s = dot([cp[0] - seg.from[0], cp[1] - seg.from[1]], seg.dir);
                    if s >= seg.len - 3.4 || dist(cp, seg.to) <= 3.4 {
                        idx += 1;
                    } else {
                        break;
                    }
                }

                let seg = segs[idx];
                let is_last = idx + 1 == segs.len();
                let s = dot([cp[0] - seg.from[0], cp[1] - seg.from[1]], seg.dir);
                let lat_err = dot([cp[0] - seg.from[0], cp[1] - seg.from[1]], [seg.dir[1], -seg.dir[0]]).abs();
                let rem_seg = (seg.len - s).max(0.0);
                let dist_end = dist(cp, seg.to);
                if is_last && (dist_end <= 2.4 || (rem_seg <= 1.8 && lat_err <= 1.5)) {
                    self.brake_to_stop(160);
                    return;
                }

                // Pure-pursuit aim point ahead along current segment; closer lookahead when off-lane.
                let look_ahead = if lat_err > 1.2 { 5.5 } else { 8.5 };
                let look = (s + look_ahead).clamp(0.0, seg.len);
                let aim = [seg.from[0] + seg.dir[0] * look, seg.from[1] + seg.dir[1] * look];
                let want_h = atan2_deg(aim[1] - cp[1], aim[0] - cp[0]);
                let err = angle_diff(want_h, h);

                // Hysteresis steering avoids single-frame left/right chatter.
                if steer == 0 {
                    if err > 3.2 {
                        steer = 1;
                    } else if err < -3.2 {
                        steer = -1;
                    }
                } else if (steer > 0 && err < 0.7) || (steer < 0 && err > -0.7) {
                    steer = 0;
                }

                // Target speed slows for turns, final approach, and traffic hazards.
                let turning = err.abs() > 16.0;
                let raw_hazard = self.traffic_hazard_ahead(along.max(0.0), seg.dir, turning, wait_frames);
                if raw_hazard {
                    hazard_hold = 18;
                } else {
                    hazard_hold = hazard_hold.saturating_sub(1);
                }
                let hazard = raw_hazard || hazard_hold > 0;
                if hazard && along < 0.5 {
                    wait_frames = wait_frames.saturating_add(1);
                } else {
                    wait_frames = 0;
                }
                let target_v = if hazard {
                    0.0
                } else if is_last && dist_end < 22.0 {
                    (dist_end * 0.75).clamp(2.6, 7.5)
                } else if !is_last && rem_seg < 22.0 {
                    5.0
                } else if err.abs() > 20.0 {
                    4.6
                } else {
                    16.5
                };

                if hazard {
                    gas = if along > 0.3 { -1 } else { 0 };
                } else if gas == 1 {
                    if along > target_v + 1.5 {
                        gas = 0;
                    }
                } else if gas == -1 {
                    if along < target_v + 0.25 {
                        gas = 0;
                    }
                } else if along < target_v - 2.5 {
                    gas = 1;
                } else if along > target_v + 2.2 {
                    gas = -1;
                }

                let mut keys: Vec<Action> = Vec::with_capacity(2);
                if gas > 0 {
                    keys.push(Action::Up);
                } else if gas < 0 {
                    keys.push(Action::Down);
                }
                // Only steer while rolling forward so reverse braking never twists the heading.
                if along > 0.35 && steer != 0 {
                    keys.push(if steer > 0 { Action::Right } else { Action::Left });
                }
                self.step_keys(&keys, &[]);
            }
            panic!(
                "drive_segments timed out at frame {}: pos={:?} h={:.1} v={:.2} jobs={} stage={} rep={} seg={idx}/{}, cur_seg={:?}, dest={:?}",
                self.s.frame(),
                self.car_pos(),
                self.car_heading(),
                self.car_speed(),
                self.int_prop("jobs_done"),
                self.int_prop("job_stage"),
                self.int_prop("repairs_paid"),
                segs.len(),
                segs[idx],
                segs.last().map(|s| s.to)
            );
        }

        fn drive_to_door(&mut self, door: [f64; 2], check_zero_repairs: bool) {
            let d = self.s.world.district.clone().expect("district");
            let (horiz, idx, coord, want_dir) = door_street(&d, door);
            let segs = plan_grid_route(&d, self.car_pos(), self.car_heading(), horiz, idx, coord, Some(want_dir));
            self.drive_segments(&segs, check_zero_repairs, 6_000);
        }

        fn deliver_current_job_by_car(&mut self, check_zero_repairs: bool) {
            let start_done = self.int_prop("jobs_done");
            // Stage 0: drive to pickup door, alight, walk into beacon, re-board.
            let pickup = self.marker_pos();
            self.drive_to_door(pickup, check_zero_repairs);
            self.step_keys(&[], &[Action::Confirm]);
            assert!(!self.bool_prop("in_car"), "failed to alight at pickup frame {}", self.s.frame());
            self.walk_until(|d| d.marker_pos(), |d| d.int_prop("job_stage") == 1, 1_500);
            self.walk_to_car_and_board();

            // Stage 1: drive to dropoff door, alight, walk into beacon, re-board.
            let dropoff = self.marker_pos();
            self.drive_to_door(dropoff, check_zero_repairs);
            self.step_keys(&[], &[Action::Confirm]);
            assert!(!self.bool_prop("in_car"), "failed to alight at dropoff frame {}", self.s.frame());
            self.walk_until(|d| d.marker_pos(), |d| d.int_prop("jobs_done") > start_done, 1_500);
            self.walk_to_car_and_board();
        }

        /// Pull smoothly onto the south Harbour Walk apron (`y = -road_half - 0.20`,
        /// clear of both car lanes and pedestrians) facing east, either near `prefer_x`
        /// or on the nearest clear Harbour Walk block.
        fn park_clear_of_traffic(&mut self, prefer_x: Option<f64>, check_zero_repairs: bool) {
            let d = self.s.world.district.clone().expect("district");
            let [nx, _] = d.def.blocks;
            let [px, _] = d.def.pitch();
            let road_half = (d.def.street - 2.0 * d.def.pavement).max(2.0) * 0.5;
            let apron_y = -(road_half + 0.20);
            let park_x = prefer_x.unwrap_or_else(|| {
                let bx = ((self.car_pos()[0] / px).floor() as i32).clamp(0, nx as i32 - 1) as u32;
                f64::from(bx) * px + px * 0.5
            });
            let approach_x = (park_x - 24.0).max(16.0);
            let mut segs = plan_grid_route(&d, self.car_pos(), self.car_heading(), true, 0, approach_x, Some(0));
            let from = segs.last().map_or(self.car_pos(), |s| s.to);
            if let Some(s1) = Segment::new(from, [park_x - 8.0, apron_y]) {
                segs.push(s1);
            }
            if let Some(s2) = Segment::new([park_x - 8.0, apron_y], [park_x + 5.0, apron_y]) {
                segs.push(s2);
            }
            self.drive_segments(&segs, check_zero_repairs, 6_000);
            assert!(
                self.car_clears_all_lanes(),
                "parked car still overlaps a traffic lane at {:?} h={:.1}",
                self.car_pos(),
                self.car_heading()
            );
        }

        /// Deliver opening job 0 on foot, board the car, and deliver jobs 1..=3 cleanly.
        /// Returns `(job0_check_frame, job0_earned, four_jobs_frame, four_jobs_earned, four_jobs_coins)`.
        fn drive_first_four_jobs(&mut self) -> (u64, i64, u64, i64, i64) {
            // Step 1 frame so Jobs places marker at job 0 pickup.
            self.step_idle(1);

            // Job 0 on foot across Harbour Walk.
            self.walk_until(|d| d.marker_pos(), |d| d.int_prop("job_stage") == 1, 1_200);
            self.walk_until(|d| d.marker_pos(), |d| d.int_prop("jobs_done") == 1, 1_200);
            let job0_frame = self.s.frame() + 10;
            let job0_earned = self.int_prop("earned");
            assert_eq!(self.int_prop("repairs_paid"), 0);

            self.walk_to_car_and_board();

            for _ in 1..4 {
                self.deliver_current_job_by_car(true);
            }
            assert_eq!(self.int_prop("jobs_done"), 4);
            assert_eq!(self.int_prop("repairs_paid"), 0);
            let four_frame = self.s.frame() + 10;
            (job0_frame, job0_earned, four_frame, self.int_prop("earned"), self.int_prop("coins"))
        }

        /// After delivering 4 jobs cleanly, repeatedly crash the car into a block's
        /// south wall until `>= 5` crashes have brought coins within a few of 40.
        fn crash_until_about_even(&mut self) -> (u64, i64, i64, i64) {
            let d = self.s.world.district.clone().expect("district");
            // Pick a south-facing lot on block [2, 0] whose wall centre is clear of kerbside posts.
            let target_lot = d
                .lots
                .iter()
                .filter(|l| l.block == [2, 0] && l.facing == 0)
                .find(|l| {
                    let wall_x = l.mid[0];
                    d.posts.iter().all(|p| (p.at[0] - wall_x).abs() > 2.2 || (p.at[1] - l.lo[1]).abs() > 5.0)
                })
                .expect("south-facing crash wall on block [2, 0]");
            let wall_x = target_lot.mid[0];
            let wall_y = target_lot.lo[1];

            // Drive onto Harbour Walk south of the chosen wall, then turn north facing the wall.
            let segs =
                plan_grid_route(&d, self.car_pos(), self.car_heading(), true, 0, (wall_x - 14.0).max(16.0), Some(0));
            self.drive_segments(&segs, false, 6_000);
            let turn_segs = [Segment::new(self.car_pos(), [wall_x, wall_y - 4.2]).unwrap()];
            self.drive_segments(&turn_segs, false, 1_500);

            let mut crashes = 0i64;
            while crashes < 5 || self.int_prop("coins") > 43 {
                // Wait out any crash stall.
                while self.int_prop("stall") > 0 {
                    self.step_keys(&[], &[]);
                }
                // Reverse away from the wall until ~7.5 m clear (staying inside Harbour Walk).
                for _ in 0..85 {
                    if wall_y - self.car_pos()[1] >= 7.8 {
                        break;
                    }
                    self.step_keys(&[Action::Down], &[]);
                }
                self.brake_to_stop(60);

                // Calibrate impact speed so >= 5 crashes land coins right near starting 40.
                let coins_before = self.int_prop("coins");
                let repairs_before = self.int_prop("repairs_paid");
                let rem_crashes = (5 - crashes).max(1);
                let excess = (coins_before - 41).max(0);
                let target_cost = (excess / rem_crashes).clamp(4, 18) as f64;
                let target_speed = (target_cost / 1.6).clamp(2.6, 11.5);

                // Ram straight into the wall.
                for _ in 0..240 {
                    if self.int_prop("repairs_paid") > repairs_before {
                        crashes += 1;
                        break;
                    }
                    let cp = self.car_pos();
                    let err = angle_diff(atan2_deg(wall_y - cp[1], wall_x - cp[0]), self.car_heading());
                    let spd = self.car_speed();
                    let mut keys = Vec::with_capacity(2);
                    if spd < target_speed {
                        keys.push(Action::Up);
                    }
                    if spd > 0.5 && err > 3.0 {
                        keys.push(Action::Right);
                    } else if spd > 0.5 && err < -3.0 {
                        keys.push(Action::Left);
                    }
                    self.step_keys(&keys, &[]);
                }
                assert!(
                    self.int_prop("repairs_paid") > repairs_before,
                    "expected crash repair increase at frame {} pos={:?} h={:.1}",
                    self.s.frame(),
                    self.car_pos(),
                    self.car_heading()
                );
            }

            // Wait out final stall, then reverse cleanly onto the south apron (`y = -4.2`)
            // while swinging heading clockwise toward 0 deg (eastbound) clear of both lanes.
            while self.int_prop("stall") > 0 {
                self.step_keys(&[], &[]);
            }
            let road_half = (d.def.street - 2.0 * d.def.pavement).max(2.0) * 0.5;
            let apron_y = -(road_half + 0.20);
            for _ in 0..220 {
                let cp = self.car_pos();
                let h = self.car_heading();
                if cp[1] <= apron_y + 0.15 && angle_diff(0.0, h).abs() <= 6.0 {
                    break;
                }
                let err = angle_diff(0.0, h);
                let mut keys = vec![Action::Down];
                // While reversing (`along < 0`), Right decreases heading (90 -> 0) and Left increases it.
                if err < -4.0 {
                    keys.push(Action::Right);
                } else if err > 4.0 {
                    keys.push(Action::Left);
                }
                self.step_keys(&keys, &[]);
            }
            self.brake_to_stop(80);
            if !self.car_clears_all_lanes() {
                self.park_clear_of_traffic(None, false);
            }
            assert!(
                self.car_clears_all_lanes(),
                "reckless parked car still overlaps a traffic lane at {:?} h={:.1}",
                self.car_pos(),
                self.car_heading()
            );

            let check_frame = self.s.frame() + 60;
            (check_frame, self.int_prop("earned"), self.int_prop("repairs_paid"), self.int_prop("coins"))
        }
    }

    pub fn generate_careful_shift() -> String {
        let mut drv = Driver::new();
        let (job0_frame, job0_earned, four_frame, four_earned, four_coins) = drv.drive_first_four_jobs();

        // Park clear of traffic near the depot while waiting for the 04:00 bakery on Mill Street.
        let depot_x =
            drv.s.world.district.as_ref().and_then(|d| d.empty_lot("depot")).map(|l| (l.lo[0] + l.hi[0]) * 0.5);
        drv.park_clear_of_traffic(depot_x, true);
        assert!(drv.s.frame() < SHIFT_FRAMES, "careful shift must finish parking before 06:00: f={}", drv.s.frame());
        while !drv.bool_prop("bakery_open") {
            drv.step_idle(1);
        }
        // Step one more frame so `Jobs` (which runs before `Clock`) moves `marker` to the bakery.
        drv.step_idle(1);
        // Deliver job 4 (the 04:00 bakery on Mill Street) and park clear until 06:00.
        drv.deliver_current_job_by_car(true);
        assert_eq!(drv.int_prop("jobs_done"), 5);
        assert_eq!(drv.int_prop("repairs_paid"), 0);
        drv.park_clear_of_traffic(None, true);
        assert!(drv.s.frame() < SHIFT_FRAMES, "careful shift must finish parking before 06:00: f={}", drv.s.frame());

        let final_earned = drv.int_prop("earned");
        let final_coins = drv.int_prop("coins");
        assert!(final_coins > 40, "careful shift must earn a profit: coins={final_coins}");

        let doc = "Careful night shift from 18:00 to 06:00: five deliveries (foot, car, and 04:00 bakery), zero repairs, clean traffic, and net profit at dawn.";
        let mut toml = format!(
            "# Lantern Quarter playtest 6: generated by `shift_autopilot` through `testing::Recorder`.\n\
             # Regenerate with: `{REGEN_CMD}`\n\
             # Careful full night shift (18:00 to 06:00, 43,200 steps): five parcels across the quarter\n\
             # (including the 04:00 bakery on Mill Street) with zero repairs, clean traffic, and clear profit.\n\n"
        );
        toml.push_str(&drv.rec.to_playtest_toml("scenes/quarter.toml", doc, SHIFT_FRAMES));
        toml.push_str(&format!(
            "\n# Opening delivery completed on foot cleanly (+{job0_earned} coins, 0 repairs).\n\
             [[expect]]\n\
             frame = {job0_frame}\n\
             entity = \"courier\"\n\
             props = {{ jobs_done = 1, coins = {}, earned = {job0_earned}, repairs_paid = 0 }}\n\
             \n\
             # Four jobs delivered across the quarter cleanly before the bakery opens (+{four_earned} earned, 0 repairs).\n\
             [[expect]]\n\
             frame = {four_frame}\n\
             entity = \"courier\"\n\
             props = {{ jobs_done = 4, coins = {four_coins}, earned = {four_earned}, repairs_paid = 0 }}\n\
             \n\
             # At 04:00 (frame 36,000), the bakery on Mill Street opens.\n\
             [[expect]]\n\
             frame = 36100\n\
             entity = \"courier\"\n\
             props = {{ bakery_open = true }}\n\
             \n\
             [[expect]]\n\
             frame = 36100\n\
             event = \"custom\"\n\
             entity = \"courier\"\n\
             signal = \"bakery_open\"\n\
             at_least = 1\n\
             \n\
             # At 06:00 (frame 43,200), the depot counts five careful jobs (+{final_earned} earned, 0 repairs -> {final_coins} coins) and clean streets.\n\
             [[expect]]\n\
             frame = 43200\n\
             entity = \"courier\"\n\
             props = {{ shift_done = true, jobs_done = 5, earned = {final_earned}, repairs_paid = 0, coins = {final_coins}, traffic_out_of_lane = 0, traffic_red_lights = 0, traffic_overlaps = 0, traffic_crossings_ok = true }}\n\
             \n\
             [[expect]]\n\
             frame = 43200\n\
             event = \"custom\"\n\
             entity = \"courier\"\n\
             signal = \"shift_end\"\n\
             at_least = 1\n",
            40 + job0_earned
        ));
        toml
    }

    pub fn generate_reckless_shift() -> String {
        let mut drv = Driver::new();
        drv.drive_first_four_jobs();
        let (check_frame, earned, repairs_paid, coins) = drv.crash_until_about_even();
        assert!(repairs_paid >= 50, "reckless shift must incur substantial repairs: {repairs_paid}");
        assert!((35..=45).contains(&coins), "reckless shift must barely break even near 40: coins={coins}");

        let doc = "Reckless night shift from 18:00 to 06:00: four deliveries offset by crash repairs, ending within a few coins of starting 40 at dawn.";
        let mut toml = format!(
            "# Lantern Quarter playtest 7: generated by `shift_autopilot` through `testing::Recorder`.\n\
             # Regenerate with: `{REGEN_CMD}`\n\
             # Reckless full night shift (18:00 to 06:00, 43,200 steps): four deliveries offset by\n\
             # repeated wall crashes so repair bills leave the courier barely breaking even at 06:00.\n\n"
        );
        toml.push_str(&drv.rec.to_playtest_toml("scenes/quarter.toml", doc, SHIFT_FRAMES));
        toml.push_str(&format!(
            "\n# Four deliveries earned +{earned} coins, then reckless wall crashes cost -{repairs_paid} coins in repairs ({coins} coins left).\n\
             [[expect]]\n\
             frame = {check_frame}\n\
             entity = \"courier\"\n\
             props = {{ jobs_done = 4, earned = {earned}, repairs_paid = {repairs_paid}, coins = {coins} }}\n\
             props_at_least = {{ repairs_paid = 50 }}\n\
             props_at_most = {{ coins = 45 }}\n\
             \n\
             [[expect]]\n\
             frame = {check_frame}\n\
             event = \"custom\"\n\
             entity = \"courier_car\"\n\
             signal = \"crash\"\n\
             at_least = 5\n\
             \n\
             [[expect]]\n\
             frame = {check_frame}\n\
             event = \"hit\"\n\
             entity = \"courier_car\"\n\
             against = \"building\"\n\
             at_least = 4\n\
             \n\
             # At 06:00 (frame 43,200), the depot count ends near starting 40 (barely breaks even).\n\
             [[expect]]\n\
             frame = 43200\n\
             entity = \"courier\"\n\
             props = {{ shift_done = true, jobs_done = 4, earned = {earned}, repairs_paid = {repairs_paid}, coins = {coins}, bakery_open = true, traffic_out_of_lane = 0, traffic_red_lights = 0, traffic_overlaps = 0, traffic_crossings_ok = true }}\n\
             \n\
             [[expect]]\n\
             frame = 43200\n\
             event = \"custom\"\n\
             entity = \"courier\"\n\
             signal = \"shift_end\"\n\
             at_least = 1\n"
        ));
        toml
    }

    pub fn first_diff(expected: &str, actual: &str) -> String {
        for (i, (a, b)) in expected.lines().zip(actual.lines()).enumerate() {
            if a != b {
                return format!("first diff at line {}:\n  committed: {a:?}\n  autopilot: {b:?}", i + 1);
            }
        }
        format!(
            "line count differs (committed {} lines vs autopilot {} lines)",
            expected.lines().count(),
            actual.lines().count()
        )
    }

    pub fn regen_command() -> &'static str {
        REGEN_CMD
    }
}

#[test]
#[ignore = "regenerates tests/shift.toml and tests/shift_reckless.toml from the autopilot"]
fn regenerate_shift_playtests() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let careful = shift_autopilot::generate_careful_shift();
    let reckless = shift_autopilot::generate_reckless_shift();
    std::fs::write(dir.join("shift.toml"), &careful).expect("write tests/shift.toml");
    std::fs::write(dir.join("shift_reckless.toml"), &reckless).expect("write tests/shift_reckless.toml");
    eprintln!(
        "wrote tests/shift.toml ({} bytes, {} lines) and tests/shift_reckless.toml ({} bytes, {} lines)",
        careful.len(),
        careful.lines().count(),
        reckless.len(),
        reckless.lines().count()
    );
}

#[test]
fn shift_playtests_match_autopilot() {
    let cases = [
        ("tests/shift.toml", include_str!("../tests/shift.toml"), shift_autopilot::generate_careful_shift()),
        (
            "tests/shift_reckless.toml",
            include_str!("../tests/shift_reckless.toml"),
            shift_autopilot::generate_reckless_shift(),
        ),
    ];
    for (path, committed, generated) in cases {
        assert!(
            committed == generated,
            "{path} differs from what the autopilot generates ({}).\nRegenerate with:\n  {}",
            shift_autopilot::first_diff(committed, &generated),
            shift_autopilot::regen_command()
        );
    }
}
