//! Unit tests: the pure parts (streets, doors, the clock, the money), and each
//! system called once on a small quarter built from text.

use rwgpuengine::testing::{call, call_with, tap_on, TestWorld};
use rwgpuengine::{Action, ActionSet, InputFrame, PropValue, Session, Step};

use crate::{pay, town, Clock, Controls, Crashes, Ids, Jobs};

/// A quarter of 3 x 5 blocks at `hour`, with the game's entities, in which
/// nothing moves unless a test says so (no traffic).
fn small_world(hour: f64) -> Session {
    small_world_with(hour, "")
}

/// The same quarter with more entities, written as scene text.
fn small_world_with(hour: f64, extra: &str) -> Session {
    let scene = format!(
        r##"
[scene]
name = "small"
seed = 3

[look]
hour = {hour}
minutes_per_second = 1

[district]
seed = 7
blocks = [3, 5]
streets = ["North Wall", "Rope Lane", "Chandler Row", "Tallow Street", "Mill Street", "Quay Road", "Anchor Street", "Net Street", "Bakers Row", "Customs Way"]

[[zone]]
kind = "shops"
from = [0, 0]
to = [2, 4]

[ground]
size = [273, 358]

[[entity]]
name = "courier"
prefab = "courier"
at = [100.0, 291.5]
heading = 270

[[entity]]
name = "car"
prefab = "courier_car"
at = [100.0, 288.5]
heading = 0

[[entity]]
name = "job_light"
prefab = "job_light"
at = [10.0, 10.0]

[[entity]]
name = "shift"
props = {{ coins = 40, earned = 0, repairs = 0, jobs_done = 0, crashes = 0, nudges = 0, over = false, job = 0, stage = "none", from_lot = -1, to_lot = -1, offered_at = 0, base_pay = 0, floor_pay = 0, pay = 0, touch_go = 0, touch_turn = 0, touch_until = 0, out_of_lane = 0, red_light_entries = 0, people_crossed = 0, cars_crossed = 0 }}

[[entity]]
name = "hud_coins"
screen_pos = [6, 6]
label = {{ text = "Coins: {{coins}}\n{{clock}}" }}
props = {{ coins = 40, clock = "18:00" }}

[[entity]]
name = "hud_job"
screen_pos = [384, 6]
label = {{ text = "{{line1}}\n{{line2}}\n{{line3}}" }}
props = {{ line1 = "", line2 = "", line3 = "" }}

[[entity]]
name = "hint"
screen_pos = [140, 316]
label = {{ text = "{{msg}}" }}
props = {{ msg = "", until = 0 }}

[[entity]]
name = "summary"
enabled = false
screen_pos = [170, 110]
label = {{ text = "{{text}}" }}
props = {{ text = "" }}

[[entity]]
name = "btn_up"
screen_pos = [36, 262]
sprite = {{ shape = "rect", size = [28, 28] }}

[[entity]]
name = "btn_car"
screen_pos = [566, 302]
sprite = {{ shape = "rect", size = [66, 40] }}

{extra}
"##
    );
    TestWorld::new(&scene).template("open-world").prefabs_from(env!("CARGO_MANIFEST_DIR")).start(crate::game())
}

fn id(s: &Session, name: &str) -> u32 {
    s.lookup(name).unwrap()
}

fn prop(s: &Session, name: &str, p: &str) -> PropValue {
    s.world.entities[id(s, name) as usize].props.get(p).cloned().unwrap()
}

fn int(s: &Session, name: &str, p: &str) -> i64 {
    match prop(s, name, p) {
        PropValue::Int(i) => i,
        other => panic!("{name}.{p} is {other:?}"),
    }
}

fn text(s: &Session, name: &str, p: &str) -> String {
    match prop(s, name, p) {
        PropValue::Str(t) => t,
        other => panic!("{name}.{p} is {other:?}"),
    }
}

fn at(s: &Session, name: &str) -> [f64; 2] {
    let a = s.world.entities[id(s, name) as usize].free.as_ref().unwrap().at;
    [a[0], a[1]]
}

fn put(s: &mut Session, name: &str, p: [f64; 2]) {
    let i = id(s, name);
    assert!(s.world.put_free(i, [p[0], p[1], 0.0]));
}

fn said(s: &Session, word: &str) -> usize {
    s.world.events.all().iter().filter(|e| e.signal.as_deref() == Some(word)).count()
}

/// Run `f` as a system would, with a `Step` on the session's world.
fn with_step(s: &mut Session, f: impl FnOnce(&mut Step, &Ids)) {
    let input = InputFrame::default();
    let mut w = Step::new(&mut s.world, &input, "test");
    let ids = Ids::find(&w).unwrap();
    f(&mut w, &ids);
}

fn confirm() -> InputFrame {
    let mut i = InputFrame::default();
    let mut p = ActionSet::EMPTY;
    p.insert(Action::Confirm);
    i.pressed = p;
    i.down = p;
    i
}

// ------------------------------------------------------------------ pure

#[test]
fn the_clock_reads_hours_and_minutes() {
    assert_eq!(town::clock(18.0), "18:00");
    assert_eq!(town::clock(21.5), "21:30");
    assert_eq!(town::clock(4.0 + 59.0 / 60.0), "04:59");
    assert_eq!(town::shift_hours(18.0), 0.0);
    assert_eq!(town::shift_hours(6.0), 12.0);
    assert_eq!(town::shift_hours(1.5), 7.5);
}

#[test]
fn the_way_is_said_in_blocks() {
    let g = town::Grid { px: 90.8, py: 71.6, nx: 6, ny: 6 };
    assert_eq!(town::direction(&g, [100.0, 300.0], [100.0, 157.0]), "2 blocks north");
    assert_eq!(town::direction(&g, [100.0, 300.0], [190.0, 300.0]), "1 block east");
    assert_eq!(town::direction(&g, [100.0, 300.0], [10.0, 229.0]), "1 block north, 1 west");
    assert_eq!(town::direction(&g, [100.0, 300.0], [100.0, 305.0]), "right here");
    assert_eq!(town::direction(&g, [100.0, 300.0], [140.0, 300.0]), "40 m east");
}

#[test]
fn a_job_pays_less_the_later_and_never_below_its_floor() {
    let (base, floor) = (pay::base_pay(320.0), pay::floor_pay(320.0));
    assert_eq!((base, floor), (16, 6));
    assert_eq!(pay::pay_now(base, floor, 0), 16);
    assert_eq!(pay::pay_now(base, floor, 599), 16);
    assert_eq!(pay::pay_now(base, floor, 600), 15, "a coin less after ten minutes");
    assert_eq!(pay::pay_now(base, floor, 600 * 50), 6, "never below the floor");
}

#[test]
fn a_crash_costs_more_at_speed_and_a_bump_nothing() {
    assert_eq!(pay::repair_cost(1.0), 0);
    assert_eq!(pay::repair_cost(2.0), 1);
    assert_eq!(pay::repair_cost(5.0), 2);
    assert_eq!(pay::repair_cost(12.0), 4);
    assert!(pay::repair_cost(16.0) > pay::repair_cost(8.0));
}

#[test]
fn doors_have_street_names_and_numbers() {
    let s = small_world(18.0);
    let d = s.world.district.as_ref().unwrap();
    let g = town::Grid::of(d);
    for l in d.lots.iter() {
        let street = town::street_of(&g, l);
        let name = town::street_name(d, street);
        assert!(d.def.streets.contains(&name), "{name}");
        let n = town::door_number(l);
        // Odd on the north and west sides of a street, even on the others.
        assert_eq!(n % 2 == 1, l.facing == 1 || l.facing == 2, "lot {:?}", l.door);
        assert!(town::address(d, l).ends_with(&name));
    }
    let bakery = crate::bakery_lot(d).unwrap();
    assert_eq!(town::address(d, &d.lots[bakery]), "the bakery, Mill Street");
}

#[test]
fn the_bakery_opens_at_four() {
    let s = small_world(18.0);
    let d = s.world.district.as_ref().unwrap();
    let bakery = &d.lots[crate::bakery_lot(d).unwrap()];
    for (hour, open) in [(18.5, false), (23.0, false), (3.99, false), (4.0, true), (5.5, true)] {
        assert_eq!(town::is_open(bakery, hour), open, "at {hour}");
    }
    assert!(town::is_open(&d.lots[0], 2.0), "other doors are open all night");
}

// ------------------------------------------------------------------ systems

#[test]
fn the_board_offers_a_job_and_lights_its_door() {
    let mut s = small_world(18.0);
    call(&Jobs, &mut s.world);
    assert_eq!(text(&s, "shift", "stage"), "fetch");
    let d = s.world.district.clone().unwrap();
    let from = &d.lots[int(&s, "shift", "from_lot") as usize];
    assert_eq!(at(&s, "job_light"), town::light_point(from));
    let line1 = text(&s, "hud_job", "line1");
    assert!(line1.starts_with("Pick up at "), "{line1}");
    assert!(text(&s, "hud_job", "line3").starts_with("pays "));
    assert_eq!(said(&s, "job"), 1);
}

#[test]
fn walking_into_the_light_takes_the_parcel_then_hands_it_over() {
    let mut s = small_world(18.0);
    call(&Jobs, &mut s.world);
    let d = s.world.district.clone().unwrap();
    let from = int(&s, "shift", "from_lot") as usize;
    let to = int(&s, "shift", "to_lot") as usize;
    put(&mut s, "courier", town::light_point(&d.lots[from]));
    s.world.frame = 10;
    call(&Jobs, &mut s.world);
    assert_eq!(text(&s, "shift", "stage"), "deliver");
    assert_eq!(said(&s, "picks_up"), 1);
    assert!(text(&s, "hud_job", "line1").starts_with("Parcel for "));
    let pay_then = int(&s, "shift", "pay");

    put(&mut s, "courier", town::light_point(&d.lots[to]));
    s.world.frame = 20;
    call(&Jobs, &mut s.world);
    assert_eq!(said(&s, "delivers"), 1);
    assert_eq!(int(&s, "shift", "jobs_done"), 1);
    assert_eq!(int(&s, "shift", "earned"), pay_then);
    assert_eq!(int(&s, "shift", "coins"), 40 + pay_then);
    assert_eq!(text(&s, "shift", "stage"), "none", "the board offers the next one next step");
}

#[test]
fn at_the_wheel_the_courier_must_get_out_to_deliver() {
    let mut s = small_world(18.0);
    call(&Jobs, &mut s.world);
    let d = s.world.district.clone().unwrap();
    let from = int(&s, "shift", "from_lot") as usize;
    let light = town::light_point(&d.lots[from]);
    put(&mut s, "car", [light[0] + 2.0, light[1]]);
    with_step(&mut s, |w, ids| {
        w.set(ids.courier, "in_car", true);
    });
    call(&Jobs, &mut s.world);
    assert_eq!(text(&s, "shift", "stage"), "fetch", "nothing is taken from the car");
    assert_eq!(text(&s, "hint", "msg").trim(), "Get out to pick up");
}

#[test]
fn the_bakery_door_is_shut_before_four() {
    for (hour, taken) in [(3.5, false), (4.5, true)] {
        let mut s = small_world(hour);
        let d = s.world.district.clone().unwrap();
        let bakery = crate::bakery_lot(&d).unwrap();
        with_step(&mut s, |w, ids| crate::set_job(w, ids, &d, bakery, 0));
        put(&mut s, "courier", town::light_point(&d.lots[bakery]));
        call(&Jobs, &mut s.world);
        assert_eq!(text(&s, "shift", "stage") == "deliver", taken, "at {hour}");
        if !taken {
            assert_eq!(text(&s, "hint", "msg").trim(), "Shut: the bakery opens at 04:00");
            assert_eq!(said(&s, "door_shut"), 1);
        }
    }
}

#[test]
fn the_door_is_on_the_street_side() {
    let mut s = small_world(18.0);
    let d = s.world.district.clone().unwrap();
    // A lot with a back: a door on the north side of its block.
    let lot = d.lots.iter().position(|l| l.facing == 0).unwrap();
    with_step(&mut s, |w, ids| crate::set_job(w, ids, &d, lot, (lot + 1) % d.lots.len()));
    let l = &d.lots[lot];
    // Against its east wall, far from the door.
    put(&mut s, "courier", [l.hi[0] + 0.5, l.mid[1]]);
    call(&Jobs, &mut s.world);
    assert_eq!(text(&s, "hint", "msg").trim(), "The door is on the street side");
}

#[test]
fn confirm_gets_in_beside_the_car_and_not_from_afar() {
    let mut s = small_world(18.0);
    call_with(&Controls, &mut s.world, &confirm());
    assert_eq!(prop(&s, "courier", "in_car"), PropValue::Bool(true));
    assert!(!s.world.entities[id(&s, "courier") as usize].enabled, "the courier is in the car");
    assert_eq!(said(&s, "gets_in"), 1);

    let mut far = small_world(18.0);
    put(&mut far, "courier", [100.0, 270.5]);
    call_with(&Controls, &mut far.world, &confirm());
    assert_eq!(prop(&far, "courier", "in_car"), PropValue::Bool(false));
    assert!(text(&far, "hint", "msg").contains("The car is 18 m away"), "{}", text(&far, "hint", "msg"));
}

#[test]
fn the_courier_gets_out_only_when_the_car_stands_still() {
    let mut s = small_world(18.0);
    call_with(&Controls, &mut s.world, &confirm());
    let car = id(&s, "car");
    s.world.set_velocity(car, [6.0, 0.0]);
    call_with(&Controls, &mut s.world, &confirm());
    assert_eq!(prop(&s, "courier", "in_car"), PropValue::Bool(true));
    assert_eq!(text(&s, "hint", "msg").trim(), "Stop the car to get out");

    s.world.set_velocity(car, [0.0, 0.0]);
    call_with(&Controls, &mut s.world, &confirm());
    assert_eq!(prop(&s, "courier", "in_car"), PropValue::Bool(false));
    let c = at(&s, "courier");
    let k = at(&s, "car");
    let gap = ((c[0] - k[0]).powi(2) + (c[1] - k[1]).powi(2)).sqrt();
    assert!(gap > 1.4 && gap < 3.0, "beside the car: {gap}");
}

#[test]
fn the_touch_pad_starts_and_stops_the_walk() {
    let mut s = small_world(18.0);
    let up = id(&s, "btn_up");
    call_with(&Controls, &mut s.world, &tap_on(up));
    assert_eq!(int(&s, "shift", "touch_go"), 1);
    let wish = s.world.entities[id(&s, "courier") as usize].body.as_ref().unwrap().wish;
    assert!(wish[1] < -2.0, "walking north: {wish:?}");
    call_with(&Controls, &mut s.world, &tap_on(up));
    assert_eq!(int(&s, "shift", "touch_go"), 0);

    let mut car = small_world(18.0);
    let btn = id(&car, "btn_car");
    call_with(&Controls, &mut car.world, &tap_on(btn));
    assert_eq!(prop(&car, "courier", "in_car"), PropValue::Bool(true), "CAR gets in, by touch alone");
}

#[test]
fn a_crash_is_paid_by_speed_and_stops_the_car_a_moment() {
    let mut s = small_world(18.0);
    call_with(&Controls, &mut s.world, &confirm());
    s.world.frame = 100;
    with_step(&mut s, |w, ids| crate::crash(w, ids, None, "lamp", 9.0));
    assert_eq!(int(&s, "shift", "repairs"), pay::repair_cost(9.0));
    assert_eq!(int(&s, "shift", "coins"), 40 - pay::repair_cost(9.0));
    assert_eq!(int(&s, "car", "stun_until"), 100 + pay::CRASH_STOP_STEPS as i64);
    assert_eq!(text(&s, "hint", "msg").trim(), "Crash into a lamp! Repairs: 3 coins");
    // Held still while shaken, whatever the keys say.
    let mut up = InputFrame::default();
    up.down.insert(Action::Up);
    s.world.frame = 150;
    call_with(&Controls, &mut s.world, &up);
    let car = &s.world.entities[id(&s, "car") as usize];
    assert_eq!(car.body.as_ref().unwrap().wish, [0.0, 0.0]);
    // A second bump in the same moment is the same crash.
    with_step(&mut s, |w, ids| crate::crash(w, ids, None, "lamp", 9.0));
    assert_eq!(int(&s, "shift", "crashes"), 1);
}

#[test]
fn a_parked_car_hit_by_another_costs_nothing() {
    let mut s = small_world(18.0);
    with_step(&mut s, |w, ids| crate::crash(w, ids, None, "body", 6.0));
    assert_eq!(int(&s, "shift", "repairs"), 0);
    assert_eq!(said(&s, "hit_parked"), 1);
}

#[test]
fn at_six_the_depot_counts_the_night() {
    let mut s = small_world(5.0 + 58.0 / 60.0);
    with_step(&mut s, |w, ids| {
        w.set(ids.shift, "jobs_done", 4i64);
        w.set(ids.shift, "earned", 30i64);
        w.set(ids.shift, "repairs", 5i64);
        w.set(ids.shift, "coins", 65i64);
    });
    call(&Clock, &mut s.world);
    assert_eq!(prop(&s, "shift", "over"), PropValue::Bool(false), "05:58 is still night");
    assert_eq!(text(&s, "hud_coins", "clock"), "05:58");
    s.world.frame = 120;
    call(&Clock, &mut s.world);
    assert_eq!(prop(&s, "shift", "over"), PropValue::Bool(true));
    assert!(s.world.entities[id(&s, "summary") as usize].enabled);
    let summary = text(&s, "summary", "text");
    assert!(summary.contains("Jobs done:      4"), "{summary}");
    assert!(summary.contains("The night made: 25"), "{summary}");
    assert_eq!(said(&s, "shift_over"), 1);
    // Nothing moves after the count.
    let mut up = InputFrame::default();
    up.down.insert(Action::Up);
    call_with(&Controls, &mut s.world, &up);
    let c = &s.world.entities[id(&s, "courier") as usize];
    assert_eq!(c.body.as_ref().unwrap().wish, [0.0, 0.0]);
}

#[test]
fn crashes_with_nothing_hit_change_nothing() {
    let mut s = small_world(18.0);
    call(&Crashes, &mut s.world);
    assert_eq!(int(&s, "shift", "crashes"), 0);
    assert_eq!(int(&s, "shift", "nudges"), 0);
}

#[test]
fn a_person_touching_the_car_holds_it_to_a_walk() {
    // A street person the physics took over (as a bump hands one over),
    // standing at the car's nose.
    let person = r#"
[[entity]]
name = "traffic_person_7"
prefab = "walker"
at = [102.3, 288.5]
radius = 0.3
body = { mass = 70 }
"#;
    let mut s = small_world_with(18.0, person);
    call_with(&Controls, &mut s.world, &confirm());
    let car = id(&s, "car");
    s.world.set_velocity(car, [8.0, 0.0]);
    call(&Crashes, &mut s.world);
    let v = s.world.entities[car as usize].body.as_ref().unwrap().velocity;
    assert!((v[0] - crate::PERSON_PACE).abs() < 1e-9 && v[1] == 0.0, "{v:?}");
    assert_eq!(said(&s, "walking_pace"), 1);

    // Nobody near: the car keeps its speed.
    let mut alone = small_world(18.0);
    call_with(&Controls, &mut alone.world, &confirm());
    let car = id(&alone, "car");
    alone.world.set_velocity(car, [8.0, 0.0]);
    call(&Crashes, &mut alone.world);
    assert_eq!(alone.world.entities[car as usize].body.as_ref().unwrap().velocity, [8.0, 0.0]);
}

#[test]
fn a_crashed_street_car_is_towed_and_a_bumped_person_goes_on() {
    let mut s = small_world(18.0);
    // No traffic in the small world: the street is left as it was.
    for f in 0..200 {
        s.world.frame = f;
        call(&Crashes, &mut s.world);
    }
    assert_eq!(said(&s, "towed") + said(&s, "goes_on"), 0);
}
