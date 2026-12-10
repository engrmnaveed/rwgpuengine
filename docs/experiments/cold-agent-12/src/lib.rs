//! The Lantern Run: a courier's night in the old quarter of a port city.
//!
//! The quarter, its traffic and its look are data (`scenes/main.toml`); the
//! game's code is five systems (AGENTS.md, "Game code in Rust"):
//!
//! - `controls` (after input): walking, driving, getting in and out, touch.
//! - `crashes` (after movement): what a crash costs, people stepping aside.
//! - `jobs` (after movement): the board's job, its light, taking and handing over.
//! - `clock` (after signals): the hour, the HUD, the traffic's books, 06:00.
//! - `follow` (after signals): the camera behind the courier or the car.

pub mod pay;
pub mod town;

use std::sync::Arc;

use rwgpuengine::math::sin_cos_deg64;
use rwgpuengine::{Action, DistrictWorld, Game, Phase, Step, System};

use town::Grid;

/// Walking pace forward, and backward, in metres a second.
pub const WALK: f64 = 2.2;
pub const WALK_BACK: f64 = 1.2;
/// Degrees the courier turns each step while left or right is held.
pub const TURN_STEP: f64 = 2.5;
/// How near the courier must be to the car to get in (metres, centre to centre).
pub const REACH_CAR: f64 = 3.2;
/// Slower than this (metres a second) the car stands still: the courier may get out.
pub const STILL: f64 = 0.5;
/// How near the light the courier must walk to take or hand over a parcel.
pub const REACH_LIGHT: f64 = 1.5;
/// Steps a hint stays on screen.
pub const HINT_STEPS: u64 = 240;
/// Steps a tap on < or > keeps turning (a third of a second).
pub const TOUCH_TURN_STEPS: i64 = 20;
/// Characters across the hint's box (360 pixels at 6 a character).
const HINT_WIDTH: usize = 60;

/// The entities the systems work on, by their names in the scene.
#[derive(Clone, Copy, Debug)]
pub struct Ids {
    pub courier: u32,
    pub car: u32,
    pub shift: u32,
    pub light: Option<u32>,
    pub hud_coins: Option<u32>,
    pub hud_job: Option<u32>,
    pub hint: Option<u32>,
    pub summary: Option<u32>,
}

impl Ids {
    pub fn find(w: &Step) -> Option<Ids> {
        Some(Ids {
            courier: w.find("courier")?,
            car: w.find("car")?,
            shift: w.find("shift")?,
            light: w.find("job_light"),
            hud_coins: w.find("hud_coins"),
            hud_job: w.find("hud_job"),
            hint: w.find("hint"),
            summary: w.find("summary"),
        })
    }
}

fn in_car(w: &Step, ids: &Ids) -> bool {
    w.flag(ids.courier, "in_car") == Some(true)
}

fn over(w: &Step, ids: &Ids) -> bool {
    w.flag(ids.shift, "over") == Some(true)
}

/// Where the courier is: at the wheel, the car's point; on foot, its own.
pub fn courier_point(w: &Step, ids: &Ids) -> [f64; 2] {
    if in_car(w, ids) { w.at(ids.car) } else { w.at(ids.courier) }
}

fn speed(v: [f64; 2]) -> f64 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    speed([a[0] - b[0], a[1] - b[1]])
}

fn wrap(deg: f64) -> f64 {
    let mut d = deg % 360.0;
    if d < 0.0 {
        d += 360.0;
    }
    d
}

fn unit(deg: f64) -> [f64; 2] {
    let (s, c) = sin_cos_deg64(deg);
    [c, s]
}

fn district(w: &Step) -> Option<Arc<DistrictWorld>> {
    w.world().district.clone()
}

fn int(w: &Step, id: u32, prop: &str) -> i64 {
    w.int(id, prop).unwrap_or(0)
}

fn add(w: &mut Step, id: u32, prop: &str, by: i64) {
    let v = int(w, id, prop) + by;
    w.set(id, prop, v);
}

/// Put a message in the hint at the bottom, centred, for a few seconds. The
/// same message again only keeps it up.
pub fn hint(w: &mut Step, ids: &Ids, msg: &str) {
    let Some(h) = ids.hint else { return };
    let msg: String = msg.chars().take(HINT_WIDTH).collect();
    let pad = (HINT_WIDTH - msg.len()) / 2;
    let text = format!("{}{}", " ".repeat(pad), msg);
    if w.text(h, "msg") != Some(text.as_str()) {
        w.set(h, "msg", text);
    }
    let until = (w.frame() + HINT_STEPS) as i64;
    w.set(h, "until", until);
}

/// The hint as it reads, without its padding.
pub fn hint_text(w: &Step, ids: &Ids) -> String {
    ids.hint.and_then(|h| w.text(h, "msg")).unwrap_or("").trim().to_string()
}

// ---------------------------------------------------------------- controls

/// Walking and driving, getting in and out, and the touch pad. Keys: the
/// arrows (or W A S D) walk and turn the courier, or speed up, brake, reverse
/// and steer the car; Space or Enter (or the CAR button) gets in and out.
/// Touch: ^ and v start and stop going forward or back, < and > turn.
pub struct Controls;

impl System for Controls {
    const NAME: &'static str = "controls";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, w: &mut Step) {
        let Some(ids) = Ids::find(w) else { return };
        if over(w, &ids) {
            w.walk(ids.courier, [0.0, 0.0]);
            w.drive(ids.car, 0.0, 0.0);
            return;
        }
        let frame = w.frame() as i64;
        let input = w.input();
        let down = input.down;
        let pressed = input.pressed;
        let hits: Vec<u32> = input.taps.iter().filter_map(|t| t.hit).collect();
        let tapped = |w: &Step, name: &str| w.find(name).is_some_and(|id| hits.contains(&id));

        // The touch pad: ^ and v are sticky, < and > turn for a moment.
        let keys_go = down.contains(Action::Up) as i64 - down.contains(Action::Down) as i64;
        let keys_turn = down.contains(Action::Right) as i64 - down.contains(Action::Left) as i64;
        let mut go = int(w, ids.shift, "touch_go");
        if tapped(w, "btn_up") {
            go = if go == 1 { 0 } else { 1 };
        }
        if tapped(w, "btn_down") {
            go = if go == -1 { 0 } else { -1 };
        }
        for (name, way) in [("btn_left", -1i64), ("btn_right", 1)] {
            if tapped(w, name) {
                w.set(ids.shift, "touch_turn", way);
                w.set(ids.shift, "touch_until", frame + TOUCH_TURN_STEPS);
            }
        }
        if keys_go != 0 || keys_turn != 0 {
            go = 0;
        }
        if go != int(w, ids.shift, "touch_go") {
            w.set(ids.shift, "touch_go", go);
        }
        let fwd = if keys_go != 0 { keys_go } else { go };
        let turn = if keys_turn != 0 {
            keys_turn
        } else if frame < int(w, ids.shift, "touch_until") {
            int(w, ids.shift, "touch_turn")
        } else {
            0
        };
        let toggle = pressed.contains(Action::Confirm) || tapped(w, "btn_car");

        if in_car(w, &ids) {
            let stunned = frame < int(w, ids.car, "stun_until");
            if stunned {
                w.drive(ids.car, 0.0, 0.0);
                w.set_velocity(ids.car, [0.0, 0.0]);
            } else {
                w.drive(ids.car, fwd as f64, turn as f64);
            }
            if toggle {
                if speed(w.velocity(ids.car)) < STILL {
                    get_out(w, &ids);
                } else {
                    hint(w, &ids, "Stop the car to get out");
                }
            }
        } else {
            let aim = wrap(w.number(ids.courier, "aim").unwrap_or(270.0) + turn as f64 * TURN_STEP);
            w.set(ids.courier, "aim", aim);
            let pace = match fwd {
                1.. => WALK,
                0 => 0.0,
                _ => -WALK_BACK,
            };
            let u = unit(aim);
            w.walk(ids.courier, [u[0] * pace, u[1] * pace]);
            if toggle {
                let d = dist(w.at(ids.courier), w.at(ids.car));
                if d <= REACH_CAR {
                    get_in(w, &ids);
                } else {
                    hint(w, &ids, &format!("The car is {} m away", d.round() as i64));
                }
            }
        }
    }
}

/// Into the car: the courier leaves the street (disabled) and drives.
pub fn get_in(w: &mut Step, ids: &Ids) {
    w.walk(ids.courier, [0.0, 0.0]);
    w.enable(ids.courier, false);
    w.set(ids.courier, "in_car", true);
    w.drive(ids.car, 0.0, 0.0);
    w.say(ids.courier, "gets_in");
    w.play_sound("door", 0.7, 1.0, Some(ids.car));
    hint(w, ids, "At the wheel: Space or CAR to get out");
}

/// Out of the car, on whichever side has room: left, right, behind, in front.
pub fn get_out(w: &mut Step, ids: &Ids) -> bool {
    let p = w.at(ids.car);
    let h = w.heading(ids.car);
    let d = district(w);
    for (side, reach) in [(-90.0, 1.6), (90.0, 1.6), (180.0, 2.7), (0.0, 2.7)] {
        let u = unit(h + side);
        let spot = [p[0] + u[0] * reach, p[1] + u[1] * reach];
        if clear(w, d.as_deref(), spot, ids) {
            w.drive(ids.car, 0.0, 0.0);
            w.set_velocity(ids.car, [0.0, 0.0]);
            w.put_at(ids.courier, spot);
            w.face(ids.courier, h);
            w.set(ids.courier, "aim", wrap(h));
            w.set(ids.courier, "in_car", false);
            w.enable(ids.courier, true);
            w.walk(ids.courier, [0.0, 0.0]);
            w.say(ids.courier, "gets_out");
            w.play_sound("door", 0.7, 1.0, Some(ids.car));
            hint(w, ids, "On foot: walk into the light");
            return true;
        }
    }
    hint(w, ids, "No room to get out here");
    false
}

/// Is there room for the courier at `p`: on the ground, clear of buildings,
/// lamps, trees and every body?
fn clear(w: &mut Step, d: Option<&DistrictWorld>, p: [f64; 2], ids: &Ids) -> bool {
    let cell = w.world().cell_at(p);
    if !w.inside(cell) || w.blocker(cell, ids.courier).is_some() {
        return false;
    }
    if let Some(d) = d {
        let (xs, ys) = d.blocks_overlapping([p[0] - 1.0, p[1] - 1.0], [p[0] + 1.0, p[1] + 1.0]);
        for bx in xs {
            for by in ys.clone() {
                if d.block_lots(bx, by).1.iter().any(|l| town::from_walls(l, p) < 0.45) {
                    return false;
                }
                if d.block_posts(bx, by).1.iter().any(|q| dist(q.at, p) < q.radius + 0.45) {
                    return false;
                }
            }
        }
    }
    match w.near(p, 0.45) {
        // The car is a circle of half its diagonal to `near`: the side of the
        // car it is getting out of is room enough.
        Some(near) => near.iter().all(|&id| id == ids.courier || id == ids.car || Some(id) == ids.light),
        None => false,
    }
}

// ----------------------------------------------------------------- crashes

/// Steps a bumped person stands still before going on their way.
pub const GONE_AFTER: i64 = 60;
/// Steps a crashed street car stands still before it is towed away.
pub const TOWED_AFTER: i64 = 90;
/// Steps between two looks at the street's crashed cars and bumped people.
pub const CLEAR_STEPS: u64 = 10;

/// Street cars and people the physics took over (by a crash or a bump) are
/// never taken back by the traffic, and the traffic does not see them: the
/// next car in the lane would run into the first. So a bumped person stands a
/// moment and goes on their way (indoors), and a crashed car that stands
/// still is towed away: both leave the street (disabled).
fn clear_the_street(w: &mut Step) {
    let Some(t) = w.traffic() else { return };
    let cars: Vec<u32> = t.cars.iter().filter_map(|c| c.handed_over).collect();
    let people: Vec<u32> = t.people.iter().filter_map(|p| p.handed_over).collect();
    let frame = w.frame() as i64;
    for (list, after, word) in [(cars, TOWED_AFTER, "towed"), (people, GONE_AFTER, "goes_on")] {
        for id in list {
            if !w.enabled(id) {
                continue;
            }
            let until = int(w, id, "aside_until");
            if until > 0 && frame >= until {
                w.walk(id, [0.0, 0.0]);
                w.set(id, "aside_until", 0i64);
            }
            let still = if speed(w.velocity(id)) < 0.3 { int(w, id, "still") + CLEAR_STEPS as i64 } else { 0 };
            w.set(id, "still", still);
            if still >= after {
                w.enable(id, false);
                w.say(id, word);
            }
        }
    }
}

/// What a hit means. The car into anything but a person: a crash, paid for
/// by speed, and both cars stand still a moment. Anyone into a person: they
/// step aside and say so, and nobody pays.
pub struct Crashes;

/// A person of the street, handed to the physics when bumped.
fn is_person(w: &Step, id: u32) -> bool {
    let e = w.entity(id);
    e.name.as_deref().is_some_and(|n| n.starts_with("traffic_person")) || e.prefab.as_deref() == Some("walker")
}

fn is_traffic_car(w: &Step, id: u32) -> bool {
    w.entity(id).name.as_deref().is_some_and(|n| n.starts_with("traffic_car"))
}

impl System for Crashes {
    const NAME: &'static str = "crashes";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, w: &mut Step) {
        let Some(ids) = Ids::find(w) else { return };
        let frame = w.frame();
        if frame.is_multiple_of(CLEAR_STEPS) {
            clear_the_street(w);
        }
        walking_pace_by_people(w, &ids);
        let hits: Vec<(u32, Option<u32>, &'static str, f64)> =
            w.hits().iter().map(|h| (h.entity, h.other, h.against, h.speed)).collect();
        for (entity, other, against, speed) in hits {
            let mine = if entity == ids.car || other == Some(ids.car) {
                ids.car
            } else if entity == ids.courier || other == Some(ids.courier) {
                ids.courier
            } else {
                continue;
            };
            let them = if entity == mine { other } else { Some(entity) };
            if mine == ids.car && them == Some(ids.courier) {
                w.say_with(ids.courier, Some(ids.car), "bumps_car", |_| format!("walked into the car at {speed:.1} m/s"));
                continue;
            }
            if let Some(person) = them.filter(|&t| is_person(w, t)) {
                step_aside(w, &ids, person, mine);
                continue;
            }
            if mine == ids.courier {
                if them.is_some_and(|t| is_traffic_car(w, t)) {
                    hint(w, &ids, "Mind the traffic!");
                    w.say(ids.courier, "knocked");
                } else {
                    // On foot into a wall, a lamp, a tree, the car or the
                    // quarter's edge: stopped, and nothing else.
                    let word = match (them, against) {
                        (Some(t), _) if t == ids.car => "bumps_car",
                        (Some(_), _) => "bumps_thing",
                        (None, "building") => "bumps_wall",
                        (None, "lamp") => "bumps_lamp",
                        (None, "tree") => "bumps_tree",
                        _ => "bumps_edge",
                    };
                    w.say_with(ids.courier, them, word, |_| format!("walked into it at {speed:.1} m/s"));
                }
                continue;
            }
            crash(w, &ids, them, against, speed);
        }
    }
}

/// No faster than a walk while a person touches the car: the people the
/// physics holds (bumped ones) that stand within reach of its sides.
pub const PERSON_PACE: f64 = 2.0;
/// Metres from the car's middle within which a person touches it.
pub const TOUCH_REACH: f64 = 2.2;

fn walking_pace_by_people(w: &mut Step, ids: &Ids) {
    let v = w.velocity(ids.car);
    let sp = speed(v);
    if sp <= PERSON_PACE {
        return;
    }
    // `near` measures from the car's middle to the edge of each body: a
    // person within half the car's diagonal (2.08 m), and a little more,
    // touches its side or its nose.
    let Some(near) = w.near(w.at(ids.car), TOUCH_REACH) else { return };
    if near.iter().any(|&id| id != ids.car && w.enabled(id) && is_person(w, id)) {
        let k = PERSON_PACE / sp;
        w.set_velocity(ids.car, [v[0] * k, v[1] * k]);
        w.say(ids.car, "walking_pace");
    }
}

fn step_aside(w: &mut Step, ids: &Ids, person: u32, by: u32) {
    let p = w.at(person);
    let q = w.at(by);
    let away = [p[0] - q[0], p[1] - q[1]];
    let n = speed(away).max(1e-9);
    w.walk(person, [away[0] / n * 1.2, away[1] / n * 1.2]);
    w.set(person, "aside_until", (w.frame() + 45) as i64);
    add(w, ids.shift, "nudges", 1);
    w.say_with(person, Some(by), "steps_aside", |_| "a person steps aside: \"Careful there!\"".to_string());
    w.play_sound("excuse_me", 0.6, 1.1, Some(person));
    hint(w, ids, "\"Careful there!\" - someone steps aside");
}

/// The courier's car hit something at `speed`: pay the repair, stand still.
pub fn crash(w: &mut Step, ids: &Ids, other: Option<u32>, against: &str, speed: f64) {
    let cost = pay::repair_cost(speed);
    if cost == 0 {
        return;
    }
    // A car that runs into the parked car pays its own repair.
    if !in_car(w, ids) {
        w.say_with(ids.car, other, "hit_parked", |_| format!("hit while parked at {speed:.1} m/s: the other driver pays"));
        hint(w, ids, "Someone ran into your parked car: they pay");
        return;
    }
    // Bumps while the car is still shaken from a crash are the same crash.
    if (w.frame() as i64) < int(w, ids.car, "stun_until") + pay::CRASH_GRACE_STEPS {
        return;
    }
    add(w, ids.shift, "coins", -cost);
    add(w, ids.shift, "repairs", cost);
    add(w, ids.shift, "crashes", 1);
    let until = (w.frame() + pay::CRASH_STOP_STEPS) as i64;
    w.set(ids.car, "stun_until", until);
    w.set_velocity(ids.car, [0.0, 0.0]);
    w.drive(ids.car, 0.0, 0.0);
    if let Some(o) = other
        && w.has_body(o)
    {
        w.set_velocity(o, [0.0, 0.0]);
    }
    let what = match (other, against) {
        (Some(_), "body") => "a car",
        (_, "lamp") => "a lamp",
        (_, "tree") => "a tree",
        (_, "building") => "a wall",
        (_, "edge") => "the edge",
        _ => "something",
    };
    w.say_with(ids.car, other, "crash", |_| format!("hit {what} at {speed:.1} m/s: repairs {cost}"));
    hint(w, ids, &format!("Crash into {what}! Repairs: {cost} coins"));
}

// -------------------------------------------------------------------- jobs

/// The depot's board: one job at a time, fetched at one door and handed over
/// at another, both on foot, paying more the sooner it is done.
pub struct Jobs;

impl System for Jobs {
    const NAME: &'static str = "jobs";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, w: &mut Step) {
        let Some(ids) = Ids::find(w) else { return };
        let Some(d) = district(w) else { return };
        if over(w, &ids) {
            return;
        }
        if !matches!(w.text(ids.shift, "stage"), Some("fetch" | "deliver")) {
            offer_job(w, &ids, &d);
        }
        let stage = w.text(ids.shift, "stage").unwrap_or("none").to_string();
        if stage != "fetch" && stage != "deliver" {
            return;
        }
        let fetch = stage == "fetch";
        let from = int(w, ids.shift, "from_lot") as usize;
        let to = int(w, ids.shift, "to_lot") as usize;
        let lot = &d.lots[if fetch { from } else { to }];
        let light = town::light_point(lot);
        let here = courier_point(w, &ids);
        let elapsed = w.frame().saturating_sub(int(w, ids.shift, "offered_at") as u64);
        let pay_now = pay::pay_now(int(w, ids.shift, "base_pay"), int(w, ids.shift, "floor_pay"), elapsed);
        if pay_now != int(w, ids.shift, "pay") {
            w.set(ids.shift, "pay", pay_now);
        }
        board(w, &ids, &d, fetch, (from, to), here, light, pay_now);

        let walking = !in_car(w, &ids);
        let near = dist(here, light);
        if walking && near <= REACH_LIGHT {
            let hour = w.look_hour().unwrap_or(18.0);
            if fetch {
                if !town::is_open(lot, hour) {
                    let opens = town::clock(town::opens_at(lot).unwrap_or(0.0));
                    let msg = format!("Shut: {} opens at {opens}", town::place_name(lot));
                    if hint_text(w, &ids) != msg {
                        w.say(ids.courier, "door_shut");
                    }
                    hint(w, &ids, &msg);
                    return;
                }
                w.set(ids.shift, "stage", "deliver");
                w.say(ids.courier, "picks_up");
                w.play_sound("pickup", 0.8, 1.0, Some(ids.courier));
                let to_addr = town::address(&d, &d.lots[to]);
                hint(w, &ids, &format!("Parcel taken: now to {to_addr}"));
                let next = town::light_point(&d.lots[to]);
                if let Some(l) = ids.light {
                    w.put_at(l, next);
                }
                board(w, &ids, &d, false, (from, to), here, next, pay_now);
            } else {
                add(w, ids.shift, "coins", pay_now);
                add(w, ids.shift, "earned", pay_now);
                add(w, ids.shift, "jobs_done", 1);
                w.set(ids.shift, "stage", "none");
                w.say(ids.courier, "delivers");
                w.play_sound("deliver", 0.85, 1.25, Some(ids.courier));
                hint(w, &ids, &format!("Delivered: +{pay_now} coins"));
            }
        } else if !walking && near < 10.0 {
            hint(w, &ids, if fetch { "Get out to pick up" } else { "Get out to deliver" });
        } else if walking && near > 3.0 && town::from_walls(lot, here) < 0.9 {
            hint(w, &ids, "The door is on the street side");
        }
    }
}

/// Offer the next job: a pickup within a block of the courier, a drop
/// within two blocks of the pickup; from 04:00, often rolls from the bakery.
pub fn offer_job(w: &mut Step, ids: &Ids, d: &DistrictWorld) {
    let g = Grid::of(d);
    let here = courier_point(w, ids);
    let hour = w.look_hour().unwrap_or(18.0);
    let from = match bakery_lot(d) {
        Some(b) if town::is_open(&d.lots[b], hour) && w.random(2) == 0 => Some(b),
        _ => pick_lot(w, d, &g, g.block_at(here), 1, None),
    };
    let Some(from) = from else { return };
    let Some(to) = pick_lot(w, d, &g, d.lots[from].block, 2, Some(from)) else { return };
    set_job(w, ids, d, from, to);
}

/// Put a job on the board: fetch at lot `from`, hand over at lot `to`.
pub fn set_job(w: &mut Step, ids: &Ids, d: &DistrictWorld, from: usize, to: usize) {
    let here = courier_point(w, ids);
    let a = town::light_point(&d.lots[from]);
    let b = town::light_point(&d.lots[to]);
    let metres = town::street_metres(here, a) + town::street_metres(a, b);
    let base = pay::base_pay(metres);
    w.set(ids.shift, "stage", "fetch");
    w.set(ids.shift, "from_lot", from as i64);
    w.set(ids.shift, "to_lot", to as i64);
    w.set(ids.shift, "offered_at", w.frame() as i64);
    w.set(ids.shift, "base_pay", base);
    w.set(ids.shift, "floor_pay", pay::floor_pay(metres));
    w.set(ids.shift, "pay", base);
    add(w, ids.shift, "job", 1);
    if let Some(l) = ids.light {
        w.put_at(l, a);
    }
    let what = format!("{} to {}", town::address(d, &d.lots[from]), town::address(d, &d.lots[to]));
    w.say_with(ids.courier, None, "job", |_| what);
}

/// The bakery's lot, by its place in the district.
pub fn bakery_lot(d: &DistrictWorld) -> Option<usize> {
    let [bx, by] = town::BAKERY_BLOCK;
    if bx >= d.def.blocks[0] || by >= d.def.blocks[1] {
        return None;
    }
    let (start, lots) = d.block_lots(bx, by);
    lots.iter().position(town::is_bakery).map(|i| start as usize + i)
}

/// A lot in a block up to `reach` blocks from `block`, by the world's chance;
/// never the bakery (its jobs are its own) nor `not`.
fn pick_lot(w: &mut Step, d: &DistrictWorld, g: &Grid, block: [u32; 2], reach: u32, not: Option<usize>) -> Option<usize> {
    for _ in 0..16 {
        let ox = w.random(2 * reach + 1) as i64 - reach as i64;
        let oy = w.random(2 * reach + 1) as i64 - reach as i64;
        let bx = (block[0] as i64 + ox).clamp(0, g.nx as i64 - 1) as u32;
        let by = (block[1] as i64 + oy).clamp(0, g.ny as i64 - 1) as u32;
        let (start, lots) = d.block_lots(bx, by);
        if lots.is_empty() {
            continue;
        }
        let i = w.random(lots.len() as u32) as usize;
        let idx = start as usize + i;
        if Some(idx) != not && !town::is_bakery(&lots[i]) {
            return Some(idx);
        }
    }
    None
}

/// The job on the board, top right: what, which way, what it pays.
#[allow(clippy::too_many_arguments)]
fn board(w: &mut Step, ids: &Ids, d: &DistrictWorld, fetch: bool, (from, to): (usize, usize), here: [f64; 2], light: [f64; 2], pay_now: i64) {
    let Some(b) = ids.hud_job else { return };
    let g = Grid::of(d);
    let line1 = if fetch {
        format!("Pick up at {}", town::address(d, &d.lots[from]))
    } else {
        format!("Parcel for {}", town::address(d, &d.lots[to]))
    };
    let lines = [line1, town::direction(&g, here, light), format!("pays {pay_now}")];
    for (prop, text) in ["line1", "line2", "line3"].iter().zip(lines) {
        if w.text(b, prop) != Some(text.as_str()) {
            w.set(b, prop, text);
        }
    }
}

// ------------------------------------------------------------------- clock

/// The hour on the HUD, the coins, the hint's time, the traffic's books, and
/// at 06:00 the depot's count.
pub struct Clock;

/// Steps between two audits of the traffic.
pub const AUDIT_STEPS: u64 = 60;

impl System for Clock {
    const NAME: &'static str = "clock";
    const RUNS: Phase = Phase::AfterSignals;

    fn step(&self, w: &mut Step) {
        let Some(ids) = Ids::find(w) else { return };
        let frame = w.frame();
        if frame == 0 {
            w.set_music(Some("night_harbour"));
        }
        let hour = w.look_hour_at(frame + 1).unwrap_or(18.0);
        if let Some(hud) = ids.hud_coins {
            let text = town::clock(hour);
            if w.text(hud, "clock") != Some(text.as_str()) {
                w.set(hud, "clock", text);
            }
            let coins = int(w, ids.shift, "coins");
            if int(w, hud, "coins") != coins {
                w.set(hud, "coins", coins);
            }
        }
        if let Some(h) = ids.hint
            && frame as i64 >= int(w, h, "until")
            && w.text(h, "msg") != Some("")
        {
            w.set(h, "msg", "");
        }
        if frame.is_multiple_of(AUDIT_STEPS) {
            audit(w, &ids);
        }
        let minutes = (town::shift_hours(hour) * 60.0 + 1e-6) as i64;
        if !over(w, &ids) && minutes >= 12 * 60 {
            end_of_shift(w, &ids);
        }
    }
}

/// The traffic's books, as props a playtest can expect.
fn audit(w: &mut Step, ids: &Ids) {
    let (Some(d), Some(t)) = (w.district(), w.traffic()) else { return };
    let a = t.audit(d);
    let values = [
        ("out_of_lane", a.out_of_lane as i64),
        ("red_light_entries", a.red_light_entries as i64),
        ("people_crossed", a.people_crossed as i64),
        ("cars_crossed", a.crossed as i64),
    ];
    for (prop, v) in values {
        if int(w, ids.shift, prop) != v {
            w.set(ids.shift, prop, v);
        }
    }
}

/// 06:00: the depot counts what the night earned.
pub fn end_of_shift(w: &mut Step, ids: &Ids) {
    w.set(ids.shift, "over", true);
    w.walk(ids.courier, [0.0, 0.0]);
    w.drive(ids.car, 0.0, 0.0);
    let jobs = int(w, ids.shift, "jobs_done");
    let earned = int(w, ids.shift, "earned");
    let repairs = int(w, ids.shift, "repairs");
    let coins = int(w, ids.shift, "coins");
    let net = earned - repairs;
    let text = format!(
        "06:00 - the depot counts the night\n\nJobs done:      {jobs}\nCoins earned:   {earned}\nRepairs paid:   {repairs}\nThe night made: {net}\n\nCoins now:      {coins}"
    );
    if let Some(s) = ids.summary {
        w.set(s, "text", text);
        w.enable(s, true);
    }
    if let Some(b) = ids.hud_job {
        w.set(b, "line1", "The shift is over");
        w.set(b, "line2", "");
        w.set(b, "line3", "");
    }
    if let Some(l) = ids.light {
        w.enable(l, false);
    }
    w.say(ids.shift, "shift_over");
    w.play_sound("bell", 0.9, 1.0, None);
    hint(w, ids, "Dawn: the shift is over");
}

// ------------------------------------------------------------------ follow

/// The camera behind the courier on foot, behind the car at the wheel; a
/// drag looks around and it swings back once they move.
pub struct Follow;

impl System for Follow {
    const NAME: &'static str = "follow";
    const RUNS: Phase = Phase::AfterSignals;

    fn step(&self, w: &mut Step) {
        let Some(ids) = Ids::find(w) else { return };
        let (p, h, moving) = if in_car(w, &ids) {
            (w.at(ids.car), w.heading(ids.car), speed(w.velocity(ids.car)) > 0.3)
        } else {
            let aim = w.number(ids.courier, "aim").unwrap_or(270.0);
            (w.at(ids.courier), aim, speed(w.velocity(ids.courier)) > 0.2)
        };
        w.follow_camera(p, Some(wrap(225.0 - h)), moving);
    }
}

/// The game's code: every system, in the order they run within a phase.
pub fn game() -> Game {
    Game::new(env!("CARGO_PKG_NAME"))
        .system(Controls)
        .system(Crashes)
        .system(Jobs)
        .system(Clock)
        .system(Follow)
}

// The game's web module (wasm32) runs this game's code.
rwgpuengine::web_module!(game);

#[cfg(test)]
pub mod autopilot;
#[cfg(test)]
mod tests;
