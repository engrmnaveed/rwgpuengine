//! Unit tests: a small world from text, one system called on it.

use super::*;
use rwgpuengine::testing::{TestWorld, call, call_with, hold, steps};
use rwgpuengine::{InputFrame, PropValue, Session, Tap};

/// The props of the scene's `shift` entity, as `scenes/quarter.toml` declares them.
const SHIFT_PROPS: &str = r#"props = { coins = 40, start_coins = 40, jobs_done = 0, jobs_offered = 0, earned = 0, repairs = 0, crashes = 0, nudges = 0, takings = 0, driving = false, touched = false, over = false, stage = 0, job_from = -1, job_to = -1, job_base = 0, job_floor = 0, job_grace = 0, job_start = 0, pay = 0, next_offer = 1, stun_until = 0, crash_with = -1, other_speed = 0.0, aim = 90.0, hint = "", hint_until = 0, bakery = -1, owl = -1, out_of_lane = 0, red_light_entries = 0, overlapping = 0, cars_crossed = 0, people_crossed = 0 }"#;

/// A district of 2 x 2 blocks (shops in the south row), the van and the courier,
/// the HUD and one touch button.
fn street(courier: [f64; 2], car: [f64; 2], driving: bool) -> Session {
    let scene = format!(
        r##"
[scene]
name = "test street"
systems = ["controls", "crashes", "jobs", "shift"]
seed = 3

[look]
hour = 18
minutes_per_second = 1
sunset = 20

[district]
seed = 7
blocks = [2, 2]
streets = ["North Road", "Mill Street", "South Road", "West Lane", "Middle Lane", "East Lane"]

[[zone]]
kind = "shops"
from = [0, 1]
to = [1, 1]

[[entity]]
name = "shift"
{SHIFT_PROPS}

[[entity]]
name = "car"
prefab = "car"
at = [{}, {}]
heading = 0

[[entity]]
name = "courier"
prefab = "courier"
at = [{}, {}]
heading = 90
enabled = {}

[[entity]]
name = "beacon"
prefab = "beacon"
at = [5, 5]
enabled = false

[[entity]]
name = "hud"
screen_pos = [6, 6]
label = {{ text = "Coins: {{coins}}  {{clock}}" }}
props = {{ coins = 40, clock = "18:00" }}

[[entity]]
name = "job"
screen_pos = [340, 6]
label = {{ text = "{{l1}}/{{l2}}/{{l3}}" }}
props = {{ l1 = "", l2 = "", l3 = "" }}

[[entity]]
name = "hint"
screen_pos = [134, 318]
label = {{ text = "{{msg}}" }}
props = {{ msg = "" }}

[[entity]]
name = "summary"
screen_pos = [200, 90]
enabled = false
label = {{ text = "{{text}}" }}
props = {{ text = "" }}

[[entity]]
name = "btn_up"
prefab = "button"
screen_pos = [40, 252]
"##,
        car[0], car[1], courier[0], courier[1], !driving
    );
    let scene = if driving {
        scene.replace("driving = false", "driving = true")
    } else {
        scene
    };
    TestWorld::new(&scene)
        .template("open-world")
        .prefabs_from(env!("CARGO_MANIFEST_DIR"))
        .start(game())
}

fn id(s: &Session, name: &str) -> u32 {
    s.world
        .find(name)
        .unwrap_or_else(|| panic!("no entity {name}"))
}

fn prop_i(s: &Session, name: &str, prop: &str) -> i64 {
    match s.world.get(id(s, name)).unwrap().props.get(prop) {
        Some(PropValue::Int(v)) => *v,
        other => panic!("{name}.{prop} is {other:?}"),
    }
}

fn prop_b(s: &Session, name: &str, prop: &str) -> bool {
    match s.world.get(id(s, name)).unwrap().props.get(prop) {
        Some(PropValue::Bool(v)) => *v,
        other => panic!("{name}.{prop} is {other:?}"),
    }
}

fn prop_s(s: &Session, name: &str, prop: &str) -> String {
    match s.world.get(id(s, name)).unwrap().props.get(prop) {
        Some(PropValue::Str(v)) => v.clone(),
        other => panic!("{name}.{prop} is {other:?}"),
    }
}

fn at(s: &Session, name: &str) -> [f64; 2] {
    let f = s.world.get(id(s, name)).unwrap().free.as_ref().unwrap().at;
    [f[0], f[1]]
}

fn keys(down: &[Action], pressed: &[Action]) -> InputFrame {
    let mut i = InputFrame::default();
    for a in down {
        i.down.insert(*a);
    }
    for a in pressed {
        i.pressed.insert(*a);
        i.down.insert(*a);
    }
    i
}

// The middle east-west street of the test district runs at y = 71.6; its north
// pavement is y 64.6 .. 67.6. The courier stands there, the van in the lane.
const ON_PAVEMENT: [f64; 2] = [40.0, 66.0];
const IN_LANE: [f64; 2] = [41.5, 68.5];

#[test]
fn up_walks_the_courier_forward_at_walking_pace() {
    let mut s = street(ON_PAVEMENT, [150.0, 69.6], false);
    let courier = id(&s, "courier");
    call_with(&Controls, &mut s.world, &keys(&[Action::Up], &[Action::Up]));
    let wish = s.world.get(courier).unwrap().body.as_ref().unwrap().wish;
    // aim 90: south, at 1.6 m/s.
    assert!(
        wish[0].abs() < 1e-9 && (wish[1] - WALK).abs() < 1e-9,
        "wish {wish:?}"
    );
}

#[test]
fn left_and_right_turn_the_courier_on_the_spot() {
    let mut s = street(ON_PAVEMENT, [150.0, 69.6], false);
    for _ in 0..10 {
        call_with(&Controls, &mut s.world, &keys(&[Action::Left], &[]));
    }
    let shift = id(&s, "shift");
    let aim = s
        .world
        .get(shift)
        .unwrap()
        .props
        .get("aim")
        .unwrap()
        .as_num()
        .unwrap();
    assert_eq!(aim, 90.0 - 10.0 * TURN_STEP);
    let wish = s
        .world
        .get(id(&s, "courier"))
        .unwrap()
        .body
        .as_ref()
        .unwrap()
        .wish;
    assert_eq!(wish, [0.0, 0.0], "turning on the spot does not walk");
}

#[test]
fn a_held_touch_on_the_up_button_walks_like_the_key() {
    let mut s = street(ON_PAVEMENT, [150.0, 69.6], false);
    let btn = id(&s, "btn_up");
    let mut input = InputFrame::default();
    input.held_taps.push(Tap {
        x: 50.0,
        y: 260.0,
        hit: Some(btn),
        under_disabled: vec![],
        ground: None,
    });
    call_with(&Controls, &mut s.world, &input);
    let wish = s
        .world
        .get(id(&s, "courier"))
        .unwrap()
        .body
        .as_ref()
        .unwrap()
        .wish;
    assert!((wish[1] - WALK).abs() < 1e-9, "wish {wish:?}");
}

#[test]
fn confirm_beside_the_van_gets_in_and_far_from_it_says_why_not() {
    let mut far = street(ON_PAVEMENT, [150.0, 69.6], false);
    call_with(&Controls, &mut far.world, &keys(&[], &[Action::Confirm]));
    assert!(!prop_b(&far, "shift", "driving"));
    assert_eq!(
        prop_s(&far, "shift", "hint"),
        "Walk up to the van to get in"
    );

    let mut near = street(ON_PAVEMENT, IN_LANE, false);
    call_with(&Controls, &mut near.world, &keys(&[], &[Action::Confirm]));
    assert!(prop_b(&near, "shift", "driving"));
    assert!(
        !near.world.get(id(&near, "courier")).unwrap().enabled,
        "the courier is in the van"
    );
}

#[test]
fn the_van_lets_the_courier_out_only_when_it_stands_still() {
    let mut s = street(ON_PAVEMENT, IN_LANE, true);
    let car = id(&s, "car");
    s.world.set_velocity(car, [6.0, 0.0]);
    call_with(&Controls, &mut s.world, &keys(&[], &[Action::Confirm]));
    assert!(prop_b(&s, "shift", "driving"));
    assert_eq!(prop_s(&s, "shift", "hint"), "Stop the van to get out");

    s.world.set_velocity(car, [0.0, 0.0]);
    call_with(&Controls, &mut s.world, &keys(&[], &[Action::Confirm]));
    assert!(!prop_b(&s, "shift", "driving"));
    let courier = s.world.get(id(&s, "courier")).unwrap();
    assert!(courier.enabled);
    // Out of the driver's door, on the left of a van facing east: 1.7 m north (no job
    // yet, so no side is nearer its light).
    let p = courier.free.as_ref().unwrap().at;
    assert!(
        (p[0] - IN_LANE[0]).abs() < 1e-9 && (p[1] - (IN_LANE[1] - 1.7)).abs() < 1e-9,
        "{p:?}"
    );
}

#[test]
fn up_at_the_wheel_is_throttle_and_left_steers() {
    let mut s = street(ON_PAVEMENT, IN_LANE, true);
    call_with(
        &Controls,
        &mut s.world,
        &keys(&[Action::Up, Action::Left], &[]),
    );
    let wish = s
        .world
        .get(id(&s, "car"))
        .unwrap()
        .body
        .as_ref()
        .unwrap()
        .wish;
    assert_eq!(wish, [1.0, -1.0]);
}

fn offer_first_job(s: &mut Session) {
    s.world.frame = 1;
    call(&Jobs, &mut s.world);
}

#[test]
fn the_board_offers_one_job_and_lights_its_first_door() {
    let mut s = street(ON_PAVEMENT, [150.0, 69.6], false);
    offer_first_job(&mut s);
    assert_eq!(prop_i(&s, "shift", "stage"), 1);
    let from = prop_i(&s, "shift", "job_from") as usize;
    let to = prop_i(&s, "shift", "job_to") as usize;
    assert_ne!(from, to);
    let d = s.world.district.clone().unwrap();
    let door = Door::of(&d, from);
    assert_eq!(
        at(&s, "beacon"),
        door.light,
        "the light hangs over the pickup door"
    );
    assert!(s.world.get(id(&s, "beacon")).unwrap().enabled);
    let base = prop_i(&s, "shift", "job_base");
    let floor = prop_i(&s, "shift", "job_floor");
    assert!(base > floor && floor >= 3, "base {base} floor {floor}");
}

#[test]
fn walking_into_the_lights_collects_then_delivers_and_pays() {
    let mut s = street(ON_PAVEMENT, [150.0, 69.6], false);
    offer_first_job(&mut s);
    let d = s.world.district.clone().unwrap();
    let from = Door::of(&d, prop_i(&s, "shift", "job_from") as usize);
    let to = Door::of(&d, prop_i(&s, "shift", "job_to") as usize);
    let courier = id(&s, "courier");
    s.world
        .put_free(courier, [from.light[0], from.light[1] + 0.5, 0.0]);
    s.world.frame = 2;
    call(&Jobs, &mut s.world);
    assert_eq!(prop_i(&s, "shift", "stage"), 2, "collected");
    s.world.frame = 3;
    call(&Jobs, &mut s.world);
    assert_eq!(
        at(&s, "beacon"),
        to.light,
        "the light moves over the drop door"
    );
    let pay = prop_i(&s, "shift", "pay");
    s.world.put_free(courier, [to.light[0], to.light[1], 0.0]);
    s.world.frame = 4;
    call(&Jobs, &mut s.world);
    assert_eq!(prop_i(&s, "shift", "stage"), 0);
    assert_eq!(prop_i(&s, "shift", "jobs_done"), 1);
    assert_eq!(prop_i(&s, "shift", "coins"), START_COINS + pay);
    assert_eq!(prop_i(&s, "shift", "earned"), pay);
}

#[test]
fn behind_the_right_building_the_hint_says_the_door_is_on_the_street_side() {
    let mut s = street(ON_PAVEMENT, [150.0, 69.6], false);
    offer_first_job(&mut s);
    let d = s.world.district.clone().unwrap();
    let from = Door::of(&d, prop_i(&s, "shift", "job_from") as usize);
    // Half a metre off the building's back wall, far from its door.
    let o = doors::outward(from.facing);
    let mid = [
        (from.lo[0] + from.hi[0]) / 2.0,
        (from.lo[1] + from.hi[1]) / 2.0,
    ];
    let half = [
        (from.hi[0] - from.lo[0]) / 2.0,
        (from.hi[1] - from.lo[1]) / 2.0,
    ];
    let back = [
        mid[0] - o[0] * (half[0] + 0.5),
        mid[1] - o[1] * (half[1] + 0.5),
    ];
    s.world.put_free(id(&s, "courier"), [back[0], back[1], 0.0]);
    s.world.frame = 2;
    call(&Jobs, &mut s.world);
    assert_eq!(
        prop_i(&s, "shift", "stage"),
        1,
        "nothing collected through the back wall"
    );
    assert_eq!(
        prop_s(&s, "shift", "hint"),
        "The door is on the street side"
    );
}

#[test]
fn at_the_wheel_the_light_says_get_out() {
    let mut s = street(ON_PAVEMENT, [150.0, 69.6], true);
    offer_first_job(&mut s);
    let d = s.world.district.clone().unwrap();
    let from = Door::of(&d, prop_i(&s, "shift", "job_from") as usize);
    let car = id(&s, "car");
    s.world.put_free(car, [from.light[0], from.light[1], 0.0]);
    s.world.frame = 2;
    call(&Jobs, &mut s.world);
    assert_eq!(
        prop_i(&s, "shift", "stage"),
        1,
        "nothing is collected from the van"
    );
    assert_eq!(prop_s(&s, "shift", "hint"), "Get out to deliver");
}

#[test]
fn a_job_pays_less_as_the_night_goes_but_never_below_its_floor() {
    let mut s = street(ON_PAVEMENT, [150.0, 69.6], false);
    offer_first_job(&mut s);
    let base = prop_i(&s, "shift", "job_base");
    let floor = prop_i(&s, "shift", "job_floor");
    let grace = prop_i(&s, "shift", "job_grace") as u64;
    s.world.frame = 1 + grace;
    call(&Jobs, &mut s.world);
    assert_eq!(
        prop_i(&s, "shift", "pay"),
        base,
        "full pay until the job is late"
    );
    s.world.frame = 1 + grace + 3 * PAY_STEP as u64;
    call(&Jobs, &mut s.world);
    assert_eq!(prop_i(&s, "shift", "pay"), (base - 3).max(floor));
    s.world.frame = 1 + 1000 * PAY_STEP as u64;
    call(&Jobs, &mut s.world);
    assert_eq!(prop_i(&s, "shift", "pay"), floor);
}

#[test]
fn the_bakery_opens_at_four() {
    let mut s = street(ON_PAVEMENT, [150.0, 69.6], false);
    offer_first_job(&mut s);
    let shift = id(&s, "shift");
    let bakery = prop_i(&s, "shift", "bakery");
    assert!(
        bakery >= 0,
        "the test district has a shop on its third east-west street"
    );
    let d = s.world.district.clone().unwrap();
    let door = Door::of(&d, bakery as usize);
    let courier = id(&s, "courier");
    let set = |s: &mut Session, k: &str, v: i64| {
        s.world
            .get_mut(shift)
            .unwrap()
            .props
            .insert(k.to_string(), PropValue::Int(v));
    };
    set(&mut s, "stage", 2);
    set(&mut s, "job_to", bakery);
    s.world
        .put_free(courier, [door.light[0], door.light[1], 0.0]);
    // 03:00 is nine hours after 18:00.
    s.world.frame = 9 * 3600;
    call(&Jobs, &mut s.world);
    assert_eq!(prop_i(&s, "shift", "stage"), 2, "not handed over");
    assert_eq!(prop_s(&s, "shift", "hint"), "The bakery opens at 04:00");
    s.world.frame = 10 * 3600 + 60;
    call(&Jobs, &mut s.world);
    assert_eq!(prop_i(&s, "shift", "stage"), 0, "handed over after 04:00");
}

#[test]
fn a_crash_into_a_shop_front_at_speed_costs_a_repair_and_stops_the_van() {
    // The van, in the middle street's lane, is pointed south at the shops (their north
    // face at y 78.6) and floored: the whole session runs, physics and all.
    let mut s = street(ON_PAVEMENT, [40.0, 60.0], true);
    let car = id(&s, "car");
    s.world.set_heading(car, 90.0);
    hold(&mut s, &[Action::Up], 240);
    let crashes = prop_i(&s, "shift", "crashes");
    let repairs = prop_i(&s, "shift", "repairs");
    assert!(crashes >= 1, "the van hit the shop front");
    assert!(repairs >= Crashes::repair(SCRAPE), "repairs {repairs}");
    assert_eq!(prop_i(&s, "shift", "coins"), START_COINS - repairs);
    let said = s
        .world
        .events
        .all()
        .iter()
        .any(|e| e.entity == Some(car) && e.signal.as_deref() == Some("crash"));
    assert!(said, "the van says `crash`");
}

#[test]
fn repairs_cost_more_at_speed_and_a_scrape_is_free() {
    assert_eq!(Crashes::repair(1.0), 0);
    assert!(Crashes::repair(4.0) < Crashes::repair(12.0));
    assert_eq!(Crashes::repair(10.0), 13);
}

#[test]
fn the_clock_reads_the_look_and_dawn_ends_the_shift() {
    let mut s = street(ON_PAVEMENT, [150.0, 69.6], false);
    s.world.frame = 3 * 3600 + 30 * 60 - 1; // the step that reaches 21:30
    call(&Shift, &mut s.world);
    assert_eq!(prop_s(&s, "hud", "clock"), "21:30");
    assert!(!prop_b(&s, "shift", "over"));
    s.world.frame = 12 * 3600 - 1; // the step that reaches 06:00
    call(&Shift, &mut s.world);
    assert!(prop_b(&s, "shift", "over"));
    let summary = s.world.get(id(&s, "summary")).unwrap();
    assert!(summary.enabled);
    let text = prop_s(&s, "summary", "text");
    assert!(
        text.contains("Jobs done:     0") && text.contains("Repairs paid:  0"),
        "{text}"
    );
}

#[test]
fn the_board_says_where_the_job_is_in_blocks() {
    let pitch = [90.8, 71.6];
    assert_eq!(
        Shift::direction(pitch, [100.0, 300.0], [100.0, 157.0]),
        "2 blocks north"
    );
    assert_eq!(
        Shift::direction(pitch, [100.0, 300.0], [190.0, 371.0]),
        "1 block south, 1 east"
    );
    assert_eq!(
        Shift::direction(pitch, [100.0, 300.0], [70.0, 300.0]),
        "30 m west"
    );
    assert_eq!(
        Shift::direction(pitch, [100.0, 300.0], [101.0, 300.0]),
        "here"
    );
    assert_eq!(Shift::right("pays 12", 10), "   pays 12");
    assert_eq!(Shift::centre("ab", 6), "  ab");
}

#[test]
fn doors_have_numbers_and_names_and_the_night_owl_keeps_night_hours() {
    let s = street(ON_PAVEMENT, [150.0, 69.6], false);
    let d = s.world.district.clone().unwrap();
    let door = Door::of(&d, 0);
    assert_eq!(
        door.facing, 0,
        "the first lot of the first block opens north"
    );
    assert_eq!(
        door.number() % 2,
        0,
        "a door facing north is on the south side: even"
    );
    assert_eq!(doors::street_name(&d, &door), "North Road");
    let specials = Specials { bakery: 5, owl: 9 };
    assert_eq!(specials.closed(9, 19 * 60), Some(20 * 60));
    assert_eq!(specials.closed(9, 23 * 60), None);
    assert_eq!(specials.closed(9, 5 * 60), Some(20 * 60));
    assert_eq!(specials.closed(5, 3 * 60), Some(4 * 60));
    assert_eq!(specials.closed(5, 4 * 60 + 1), None);
    assert_eq!(specials.closed(7, 3 * 60), None);
}

#[test]
fn the_whole_project_loads_and_a_step_offers_the_first_job() {
    let mut s = TestWorld::from_project(env!("CARGO_MANIFEST_DIR")).start(game());
    steps(&mut s, 3);
    assert_eq!(prop_i(&s, "shift", "stage"), 1);
    assert_eq!(prop_s(&s, "hud", "clock"), "18:00");
    assert!(prop_s(&s, "job", "l3").trim().starts_with("pays "));
}

/// Play a whole careful night by keys and write `tests/shift_careful.toml` (run with
/// `cargo test --release -- --ignored record_`; the playtest then replays it).
#[test]
#[ignore]
fn record_careful_shift() {
    let (s, summary) = crate::autopilot::record_shift(
        "shift_careful",
        crate::autopilot::CAREFUL,
        "A careful night, played by keys alone: the van at 9 m/s, slowing for corners, waiting at red lights and behind cars. Recorded by src/autopilot.rs.",
    );
    println!("{summary}");
    assert!(prop_b(&s, "shift", "over"));
}

/// The same for a reckless night: `tests/shift_reckless.toml`.
#[test]
#[ignore]
fn record_reckless_shift() {
    let (s, summary) = crate::autopilot::record_shift(
        "shift_reckless",
        crate::autopilot::RECKLESS,
        "A reckless night, played by keys alone: the van flat out, through red lights, never braking for traffic. Recorded by src/autopilot.rs.",
    );
    println!("{summary}");
    assert!(prop_b(&s, "shift", "over"));
}

/// Search for the timings of the scripted crash and nudge playtests (run by hand:
/// `cargo test --release -- --ignored search_ --nocapture`).
#[test]
#[ignore]
fn search_timings() {
    use rwgpuengine::testing::{press, steps};
    let fresh = || {
        let mut s = TestWorld::from_project(env!("CARGO_MANIFEST_DIR")).start(game());
        hold(&mut s, &[Action::Left], 30);
        hold(&mut s, &[Action::Up], 30);
        steps(&mut s, 2);
        press(&mut s, &[Action::Confirm]);
        s
    };
    let said = |s: &Session, word: &str| -> Vec<(u64, String)> {
        s.world
            .events
            .all()
            .iter()
            .filter(|e| e.signal.as_deref() == Some(word))
            .map(|e| (e.frame, e.message.clone()))
            .collect()
    };
    // The van, straight out of the yard into the side of a passing car.
    for t in (63..900).step_by(9) {
        let mut s = fresh();
        let wait = t - s.frame();
        steps(&mut s, wait);
        hold(&mut s, &[Action::Up], 150);
        let c = said(&s, "crash");
        if !c.is_empty() {
            println!("crash at start {t}: {c:?}");
        }
    }
    // The van parked across the pavement: who walks into it?
    let mut s = fresh();
    hold(&mut s, &[Action::Up], 40);
    steps(&mut s, 3600);
    let car = s.world.find("car").unwrap();
    println!(
        "van at {:?}",
        s.world.get(car).unwrap().free.as_ref().unwrap().at
    );
    println!("nudges {:?}", said(&s, "steps_aside"));
    println!("pace {:?}", said(&s, "walking_pace"));
    for e in s
        .world
        .events
        .all()
        .iter()
        .filter(|e| e.message.contains("traffic_person"))
        .take(10)
    {
        println!("  {} {}", e.frame, e.message);
    }
}

/// Play the first job and write `tests/first_job.toml`.
#[test]
#[ignore]
fn record_first_job() {
    println!("{}", crate::autopilot::record_first_job());
}

/// Drive to the heart of the quarter and look from above: `tests/tour.toml`.
#[test]
#[ignore]
fn record_tour() {
    println!("{}", crate::autopilot::record_tour());
}
