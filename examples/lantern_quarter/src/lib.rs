//! Lantern Quarter — reference game 3 (docs/games/lantern-quarter.md, ADR 0044).
//!
//! Five deterministic systems run in the quarter's fixed step:
//! - [`Controls`] (`AfterInput`): walking on foot, entering/exiting the courier's car
//!   (by `Confirm` or tapping the on-screen button), driving, crash stall, and L2
//!   pedestrian speed capping.
//! - [`Repairs`] (`AfterMovement`): reads `Step::hits()`; car crashes deduct speed-scaled
//!   repair coins and stop both cars for a moment; pedestrian contacts gently nudge aside
//!   with zero harm (L2); walking into a wall reminds the courier doors face the street.
//! - [`Jobs`] (`AfterMovement`): deterministic parcel jobs across the district's street-side
//!   doors (including the bakery on Mill Street from 04:00), pickup & delivery on foot with
//!   time-scaled pay above a floor, door beacon placement, and chime sounds.
//! - [`Clock`] (`AfterMovement`): tracks the `[look]` hour (18:00 to 06:00, one hour per
//!   minute), unlocks the bakery at 04:00, plays `night_harbour` music, and closes the
//!   shift at 06:00 with the depot's final count.
//! - [`Hud`] (`AfterSignals`): updates the HUD panels and requests the behind-the-actor
//!   follow camera (`Step::follow_camera`).

use rwgpuengine::math::sin_cos_deg64;
use rwgpuengine::{Action, ActionSet, EntityId, Game, LotCollider, Phase, Step, System, ZoneKind};

#[cfg(test)]
mod tests;

/// Walking speed on foot, metres a second.
const WALK_SPEED: f64 = 4.2;
/// Reversing speed on foot, metres a second.
const BACK_SPEED: f64 = 2.2;
/// Turning rate on foot, degrees per step (60 Hz -> 180 deg/s).
const WALK_TURN_DEG: f64 = 3.0;
/// Maximum distance from courier to car to board, metres.
const BOARD_DIST: f64 = 3.8;
/// Maximum car speed to get out safely, metres a second.
const ALIGHT_MAX_SPEED: f64 = 1.2;
/// Walking speed cap while touching a pedestrian (L2), metres a second.
const NUDGE_SPEED_CAP: f64 = 2.0;
/// Distance from a door beacon to pick up or hand over a parcel on foot, metres.
const DOOR_DIST: f64 = 3.2;
/// Distance from a door beacon at which driving hints "Get out to deliver", metres.
const CAR_DOOR_HINT_DIST: f64 = 6.5;
/// Crash stall duration after a car collision, steps (60 Hz).
const CRASH_STALL_STEPS: i64 = 25;
/// Shift length in game hours (18:00 -> 06:00).
const SHIFT_HOURS: f64 = 12.0;

/// Lantern Quarter's game code.
pub fn game() -> Game {
    Game::new("lantern-quarter")
        .with_version(env!("CARGO_PKG_VERSION"))
        .system(Controls)
        .system(Repairs)
        .system(Jobs)
        .system(Clock)
        .system(Hud)
}

rwgpuengine::web_module!(game);

/// -1, 0 or 1: `plus` held, neither or both, `minus` held.
fn axis(down: ActionSet, plus: Action, minus: Action) -> f64 {
    f64::from(i8::from(down.contains(plus)) - i8::from(down.contains(minus)))
}

fn wrap_deg(d: f64) -> f64 {
    let w = d - (d / 360.0).floor() * 360.0;
    if (0.0..360.0).contains(&w) { w } else { 0.0 }
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    (dx * dx + dy * dy).sqrt()
}

fn speed_of(v: [f64; 2]) -> f64 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

fn is_pedestrian(world: &Step, id: EntityId) -> bool {
    let e = world.entity(id);
    if e.body.as_ref().is_some_and(|b| b.drive.is_some()) {
        return false;
    }
    e.prefab.as_deref() == Some("walker") || e.name.as_deref().is_some_and(|n| n.starts_with("traffic_person_"))
}

/// One parcel job: pickup door, dropoff door, label, base pay and floor pay.
struct JobSpec {
    pickup: [f64; 2],
    dropoff: [f64; 2],
    pickup_place: String,
    dropoff_place: String,
    base_pay: i64,
    floor_pay: i64,
}

/// Pick the active job deterministically from the district's street-side doors.
fn job_for(world: &Step, index: i64, bakery_open: bool) -> JobSpec {
    let Some(d) = world.district() else {
        return JobSpec {
            pickup: [222.0, 6.0],
            dropoff: [250.0, 6.0],
            pickup_place: "12 Harbour Walk".into(),
            dropoff_place: "24 Harbour Walk".into(),
            base_pay: 18,
            floor_pay: 8,
        };
    };

    // Street names from the district definition (with safe fallbacks).
    let street = |k: usize| -> &str {
        if d.def.streets.is_empty() { "Harbour Walk" } else { d.def.streets[k % d.def.streets.len()].as_str() }
    };

    // Collect street-facing doors along south face of block (2, 0) for opening job 0
    // so the first delivery is a brisk walk across Harbour Walk from the depot.
    let south_depot: Vec<&LotCollider> = d.lots.iter().filter(|l| l.block == [2, 0] && l.facing == 0).collect();

    if index == 0 && south_depot.len() >= 4 {
        let pick_lot = south_depot[south_depot.len() / 2];
        let drop_lot = south_depot[(south_depot.len() / 2 + 2).min(south_depot.len() - 1)];
        return JobSpec {
            pickup: [pick_lot.door[0], pick_lot.door[1] - 0.8],
            dropoff: [drop_lot.door[0], drop_lot.door[1] - 0.8],
            pickup_place: format!("{} Harbour Walk", 10 + pick_lot.index * 2),
            dropoff_place: format!("{} Harbour Walk", 10 + drop_lot.index * 2),
            base_pay: 18,
            floor_pay: 8,
        };
    }

    // Special night-only door (Rule 6): the bakery on Mill Street opens from 04:00.
    if bakery_open && index > 0 && index % 3 == 1 {
        let mill_lot = d.lots.iter().find(|l| l.block == [2, 1] && l.facing == 0).or_else(|| d.lots.first());
        let drop_lot = d.lots.iter().find(|l| l.block == [3, 1] && l.facing == 0).or_else(|| d.lots.last());
        if let (Some(a), Some(b)) = (mill_lot, drop_lot) {
            return JobSpec {
                pickup: door_outside(a),
                dropoff: door_outside(b),
                pickup_place: "the bakery, Mill Street".into(),
                dropoff_place: format!("{} {}", 12 + b.index * 2, street(2)),
                base_pay: 24,
                floor_pay: 12,
            };
        }
    }

    // General roster across all lots in the quarter. Index in full district lot
    // order (counting empty game-owned lots) so reserving a named depot lot does
    // not shift street addresses across the quarter.
    let total = (d.lots.len() + d.empty_lots.len()).max(1);
    let i_pick = ((index.max(0) as usize).wrapping_mul(37).wrapping_add(11)) % total;
    let i_drop = ((index.max(0) as usize).wrapping_mul(83).wrapping_add(53)) % total;
    let lot_at_slot = |slot: usize| -> &LotCollider {
        d.lots
            .iter()
            .enumerate()
            .find(|&(k, lot)| {
                let empty_before = d
                    .empty_lots
                    .iter()
                    .filter(|e| (e.block[1], e.block[0], e.index) < (lot.block[1], lot.block[0], lot.index))
                    .count();
                k + empty_before >= slot
            })
            .map(|(_, lot)| lot)
            .unwrap_or(&d.lots[slot % d.lots.len().max(1)])
    };
    let a = lot_at_slot(i_pick);
    let b = lot_at_slot(if i_drop == i_pick { (i_pick + 7) % total } else { i_drop });
    let st_a = street((a.block[1] as usize) % d.def.streets.len().max(1));
    let st_b = street((b.block[1] as usize) % d.def.streets.len().max(1));
    let label_a = match a.zone {
        ZoneKind::Shops => format!("the shop, {st_a}"),
        ZoneKind::Offices => format!("{} {st_a} offices", 100 + a.index * 4),
        _ => format!("{} {st_a}", 10 + a.index * 2),
    };
    let label_b = match b.zone {
        ZoneKind::Shops => format!("the shop, {st_b}"),
        ZoneKind::Offices => format!("{} {st_b} offices", 100 + b.index * 4),
        _ => format!("{} {st_b}", 10 + b.index * 2),
    };
    let span = dist(a.door, b.door);
    let base_pay = (14.0 + span / 24.0).round().clamp(14.0, 32.0) as i64;
    let floor_pay = (base_pay / 2).max(6);
    JobSpec {
        pickup: door_outside(a),
        dropoff: door_outside(b),
        pickup_place: label_a,
        dropoff_place: label_b,
        base_pay,
        floor_pay,
    }
}

/// Step 0.8 m onto the pavement outside a lot's door so the courier can stand in the light.
fn door_outside(lot: &LotCollider) -> [f64; 2] {
    match lot.facing {
        0 => [lot.door[0], lot.door[1] - 0.8],
        1 => [lot.door[0] + 0.8, lot.door[1]],
        2 => [lot.door[0], lot.door[1] + 0.8],
        _ => [lot.door[0] - 0.8, lot.door[1]],
    }
}

/// Cardinal compass & block count from `from` to `to`, e.g. `"2 blocks north"`.
fn direction_text(from: [f64; 2], to: [f64; 2]) -> String {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let meters = (dx * dx + dy * dy).sqrt();
    if meters < 12.0 {
        return "right here".into();
    }
    let blocks = ((meters / 80.0).round() as i64).max(1);
    let dir = if dx.abs() > dy.abs() * 1.5 {
        if dx > 0.0 { "east" } else { "west" }
    } else if dy.abs() > dx.abs() * 1.5 {
        if dy > 0.0 { "north" } else { "south" }
    } else if dy > 0.0 {
        if dx > 0.0 { "northeast" } else { "northwest" }
    } else if dx > 0.0 {
        "southeast"
    } else {
        "southwest"
    };
    if blocks == 1 { format!("1 block {dir}") } else { format!("{blocks} blocks {dir}") }
}

/// Walking on foot, boarding/alighting the car, driving, and L2 pedestrian speed cap.
pub struct Controls;

impl System for Controls {
    const NAME: &'static str = "controls";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, world: &mut Step) {
        let (Some(courier), Some(car)) = (world.find("courier"), world.find("courier_car")) else { return };
        let btn_car = world.find("btn_car");

        if world.flag(courier, "shift_done").unwrap_or(false) {
            world.walk(courier, [0.0, 0.0]);
            world.drive(car, 0.0, 0.0);
            return;
        }

        let input = world.input().clone();
        let mut in_car = world.flag(courier, "in_car").unwrap_or(false);
        let toggle = input.pressed.contains(Action::Confirm)
            || btn_car.is_some_and(|btn| input.taps.iter().any(|t| t.hit == Some(btn)));

        if toggle {
            if !in_car {
                let d = dist(world.at(courier), world.at(car));
                if d <= BOARD_DIST {
                    in_car = true;
                    world.set(courier, "in_car", true);
                    world.walk(courier, [0.0, 0.0]);
                    world.enable(courier, false);
                    let cp = world.at(car);
                    world.put_at(courier, cp);
                    world.set(courier, "hint", "At the wheel: arrows drive, Enter gets out");
                    world.play_sound("door", 0.55, 1.0, Some(car));
                    world.say(courier, "boarded");
                } else {
                    world.set(courier, "hint", "Walk closer to your car to get in");
                }
            } else {
                let spd = speed_of(world.velocity(car));
                if spd <= ALIGHT_MAX_SPEED {
                    in_car = false;
                    world.set(courier, "in_car", false);
                    world.drive(car, 0.0, 0.0);
                    world.set_velocity(car, [0.0, 0.0]);
                    let cp = world.at(car);
                    let h = world.heading(car);
                    let (sn, cs) = sin_cos_deg64(h);
                    // Step out 1.9 m to the side of the car, staying inside district bounds.
                    let mut exit = [cp[0] + sn * 1.9, cp[1] - cs * 1.9];
                    if let Some(d) = world.district() {
                        let sz = d.size();
                        let pad = d.def.street * 0.5 - 0.6;
                        exit[0] = exit[0].clamp(-pad, sz[0] + pad);
                        exit[1] = exit[1].clamp(-pad, sz[1] + pad);
                    }
                    world.put_at(courier, exit);
                    world.face(courier, h);
                    world.enable(courier, true);
                    world.walk(courier, [0.0, 0.0]);
                    world.set(courier, "hint", "On foot: walk into the light at the door");
                    world.play_sound("door", 0.55, 0.9, Some(courier));
                    world.say(courier, "alighted");
                } else {
                    world.set(courier, "hint", "Slow down before getting out");
                }
            }
        }

        let mut down = input.down;
        for &(name, action) in &[
            ("btn_up", Action::Up),
            ("btn_down", Action::Down),
            ("btn_left", Action::Left),
            ("btn_right", Action::Right),
        ] {
            if let Some(id) = world.find(name)
                && input.held_taps.iter().any(|t| t.hit == Some(id))
            {
                down.insert(action);
            }
        }
        if in_car {
            // Keep disabled courier co-located with the car for proximity checks.
            let cp = world.at(car);
            world.put_at(courier, cp);

            let stall = world.int(courier, "stall").unwrap_or(0);
            if stall > 0 {
                world.set(courier, "stall", stall - 1);
                world.drive(car, 0.0, 0.0);
                world.set_velocity(car, [0.0, 0.0]);
                return;
            }
            let throttle = axis(down, Action::Up, Action::Down);
            let steering = axis(down, Action::Right, Action::Left);
            world.drive(car, throttle, steering);

            // Rule 5 / L2: a car cannot go faster than a walk while a person touches it.
            if let Some(nearby) = world.near(cp, 2.8) {
                let touching_person = nearby.iter().any(|&id| id != car && id != courier && is_pedestrian(world, id));
                if touching_person {
                    let v = world.velocity(car);
                    let spd = speed_of(v);
                    if spd > NUDGE_SPEED_CAP {
                        let scale = NUDGE_SPEED_CAP / spd;
                        world.set_velocity(car, [v[0] * scale, v[1] * scale]);
                    }
                }
            }
        } else {
            world.drive(car, 0.0, 0.0);
            let turn = axis(down, Action::Right, Action::Left);
            let mut h = world.heading(courier);
            if turn != 0.0 {
                h = wrap_deg(h + turn * WALK_TURN_DEG);
                world.face(courier, h);
            }
            let move_axis = axis(down, Action::Up, Action::Down);
            let spd = if move_axis > 0.0 {
                WALK_SPEED
            } else if move_axis < 0.0 {
                -BACK_SPEED
            } else {
                0.0
            };
            let (sn, cs) = sin_cos_deg64(h);
            world.walk(courier, [cs * spd, sn * spd]);
        }
    }
}

/// Crash repair costs, car stalls, and gentle pedestrian nudges (Rule 5, L2).
pub struct Repairs;

impl System for Repairs {
    const NAME: &'static str = "repairs";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, world: &mut Step) {
        let (Some(courier), Some(car)) = (world.find("courier"), world.find("courier_car")) else { return };
        let hits: Vec<rwgpuengine::Hit> = world.hits().to_vec();
        if hits.is_empty() {
            return;
        }
        let in_car = world.flag(courier, "in_car").unwrap_or(false);

        for hit in hits {
            if hit.entity == car || hit.other == Some(car) {
                let other_id = if hit.entity == car { hit.other } else { Some(hit.entity) };
                if other_id == Some(courier) {
                    continue;
                }
                if let Some(oid) = other_id
                    && is_pedestrian(world, oid)
                {
                    // L2: nobody is hurt; pedestrian steps aside, car slows to a walk.
                    let v = world.velocity(car);
                    let spd = speed_of(v);
                    if spd > NUDGE_SPEED_CAP {
                        let s = NUDGE_SPEED_CAP / spd;
                        world.set_velocity(car, [v[0] * s, v[1] * s]);
                    }
                    let nudges = world.int(courier, "nudges").unwrap_or(0) + 1;
                    world.set(courier, "nudges", nudges);
                    world.set(courier, "hint", "A passer-by stepped aside — take it easy!");
                    world.say(car, "nudged_person");
                    continue;
                }
                if hit.speed < 1.0 {
                    continue;
                }
                // Car crash: deduct repair coins scaled by speed, stop both cars briefly.
                let cost = (hit.speed * 1.6).round().clamp(3.0, 20.0) as i64;
                let coins = world.int(courier, "coins").unwrap_or(0);
                let paid = cost.min(coins);
                world.set(courier, "coins", coins - paid);
                let total_repairs = world.int(courier, "repairs_paid").unwrap_or(0) + paid;
                world.set(courier, "repairs_paid", total_repairs);
                world.set(courier, "stall", CRASH_STALL_STEPS);
                world.set_velocity(car, [0.0, 0.0]);
                world.drive(car, 0.0, 0.0);
                if let Some(oid) = other_id
                    && world.has_body(oid)
                {
                    world.set_velocity(oid, [0.0, 0.0]);
                }
                let what = match other_id.and_then(|oid| world.entity(oid).name.clone()) {
                    Some(name) => name,
                    None => hit.against.to_string(),
                };
                world.set(courier, "hint", format!("Crash with {what}: repair -{paid} coins"));
                world.say(car, "crash");
            } else if hit.entity == courier && !in_car {
                if hit.against == "building" {
                    world.set(courier, "hint", "The door is on the street side");
                } else if hit.against == "edge" {
                    world.set(courier, "hint", "Edge of Lantern Quarter");
                }
            }
        }
    }
}

/// Parcel pickup and delivery on foot with time-scaled pay and door beacon (Rule 3).
pub struct Jobs;

impl System for Jobs {
    const NAME: &'static str = "jobs";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, world: &mut Step) {
        let (Some(courier), Some(car)) = (world.find("courier"), world.find("courier_car")) else { return };
        if world.flag(courier, "shift_done").unwrap_or(false) {
            return;
        }
        let marker = world.find("marker");
        let in_car = world.flag(courier, "in_car").unwrap_or(false);
        let bakery_open = world.flag(courier, "bakery_open").unwrap_or(false);
        let mut job_index = world.int(courier, "job_index").unwrap_or(0);
        let mut stage = world.int(courier, "job_stage").unwrap_or(0);
        let mut job_start = world.int(courier, "job_start").unwrap_or(0);
        let frame = world.frame() as i64;

        let mut spec = job_for(world, job_index, bakery_open);
        let target = if stage == 0 { spec.pickup } else { spec.dropoff };

        if !in_car {
            let p = world.at(courier);
            if dist(p, target) <= DOOR_DIST {
                if stage == 0 {
                    stage = 1;
                    world.set(courier, "job_stage", 1i64);
                    world.set(courier, "hint", format!("Parcel taken! Bring it to {}", spec.dropoff_place));
                    world.play_sound("pickup", 0.75, 1.15, Some(courier));
                    world.say(courier, "picked_up");
                } else {
                    let elapsed_sec = ((frame - job_start).max(0)) / 60;
                    let pay = (spec.base_pay - elapsed_sec / 15).max(spec.floor_pay);
                    let coins = world.int(courier, "coins").unwrap_or(0) + pay;
                    let earned = world.int(courier, "earned").unwrap_or(0) + pay;
                    let done = world.int(courier, "jobs_done").unwrap_or(0) + 1;
                    job_index += 1;
                    stage = 0;
                    job_start = frame;
                    world.set(courier, "coins", coins);
                    world.set(courier, "earned", earned);
                    world.set(courier, "jobs_done", done);
                    world.set(courier, "job_index", job_index);
                    world.set(courier, "job_stage", 0i64);
                    world.set(courier, "job_start", job_start);
                    world.set(courier, "hint", format!("Delivered! Earned {pay} coins"));
                    world.play_sound("deliver", 0.85, 1.25, Some(courier));
                    world.say(courier, "delivered");
                    spec = job_for(world, job_index, bakery_open);
                }
            }
        } else {
            let cp = world.at(car);
            if dist(cp, target) <= CAR_DOOR_HINT_DIST {
                world.set(courier, "hint", "Get out to deliver");
            }
        }

        let active_target = if stage == 0 { spec.pickup } else { spec.dropoff };
        if let Some(m) = marker {
            world.put_at(m, active_target);
        }

        let elapsed_sec = ((frame - job_start).max(0)) / 60;
        let current_pay = (spec.base_pay - elapsed_sec / 15).max(spec.floor_pay);
        let actor_pos = if in_car { world.at(car) } else { world.at(courier) };
        let where_text = direction_text(actor_pos, active_target);
        let title = if stage == 0 {
            format!("Fetch at {}", spec.pickup_place)
        } else {
            format!("Parcel for {}", spec.dropoff_place)
        };
        let detail = format!("{where_text} - pays {current_pay}");
        if world.text(courier, "job_text") != Some(title.as_str()) {
            world.set(courier, "job_text", title);
        }
        if world.text(courier, "job_sub") != Some(detail.as_str()) {
            world.set(courier, "job_sub", detail);
        }
        if world.int(courier, "job_pay") != Some(current_pay) {
            world.set(courier, "job_pay", current_pay);
        }
    }
}

/// Day/night clock (18:00 to 06:00), night-only bakery door, ambient music and depot count (Rules 6 & 7).
pub struct Clock;

impl System for Clock {
    const NAME: &'static str = "clock";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, world: &mut Step) {
        if world.music().is_none() {
            world.set_music(Some("night_harbour"));
        }
        let Some(courier) = world.find("courier") else { return };
        let next_frame = world.frame() + 1;
        let hour = world.look_hour_at(next_frame).unwrap_or(18.0);
        let total_min = (hour * 60.0 + 1e-6).floor() as i64;
        let hh = (total_min / 60).rem_euclid(24);
        let mm = total_min.rem_euclid(60);
        let clock_str = format!("{hh:02}:{mm:02}");
        if world.text(courier, "clock") != Some(clock_str.as_str()) {
            world.set(courier, "clock", clock_str);
        }

        // Hourly traffic audit (3,600 steps = 1 game hour at 60 Hz): exposes lane,
        // red-light, overlap and crossing invariants directly for `tests/streets.toml`.
        if next_frame.is_multiple_of(3600)
            && let (Some(d), Some(t)) = (world.district(), world.traffic())
        {
            let a = t.audit(d);
            let hours = next_frame / 3600;
            let crossings_ok = a.crossed >= 50 * hours && a.crossed <= 5_000 * hours && a.people_crossed >= 20 * hours;
            world.set(courier, "traffic_out_of_lane", a.out_of_lane as i64);
            world.set(courier, "traffic_red_lights", a.red_light_entries as i64);
            world.set(courier, "traffic_overlaps", a.overlapping as i64);
            world.set(courier, "traffic_crossings_ok", crossings_ok);
        }

        // Rule 6: the bakery on Mill Street opens from 04:00.
        let open_now = (4.0..6.0).contains(&hour);
        let was_open = world.flag(courier, "bakery_open").unwrap_or(false);
        if open_now && !was_open {
            world.set(courier, "bakery_open", true);
            world.set(courier, "hint", "04:00 — the bakery on Mill Street is open!");
            world.play_sound("bell", 0.7, 1.1, Some(courier));
            world.say(courier, "bakery_open");
        }

        // Rule 7: shift starts at 18:00 and ends at 06:00 (12 game hours elapsed).
        let elapsed_hours = elapsed_shift_hours(hour, next_frame);
        let done = world.flag(courier, "shift_done").unwrap_or(false);
        if !done && elapsed_hours >= SHIFT_HOURS {
            world.set(courier, "shift_done", true);
            let jobs = world.int(courier, "jobs_done").unwrap_or(0);
            let earned = world.int(courier, "earned").unwrap_or(0);
            let repairs = world.int(courier, "repairs_paid").unwrap_or(0);
            let coins = world.int(courier, "coins").unwrap_or(0);
            world.set(
                courier,
                "hint",
                format!("06:00 depot count: {jobs} jobs, +{earned} earned, -{repairs} repairs, {coins} coins"),
            );
            world.play_sound("bell", 0.9, 1.0, Some(courier));
            world.say(courier, "shift_end");
            if let Some(car) = world.find("courier_car") {
                world.drive(car, 0.0, 0.0);
                world.set_velocity(car, [0.0, 0.0]);
            }
            world.walk(courier, [0.0, 0.0]);
        }
    }
}

/// Elapsed game hours since the 18:00 shift start (handles wrapping midnight cleanly).
fn elapsed_shift_hours(hour: f64, frame: u64) -> f64 {
    if frame == 0 {
        return 0.0;
    }
    let delta = (hour - 18.0).rem_euclid(24.0);
    // At exactly 06:00, delta == 12.0; guard against wrapping past 18:00 on huge frame counts.
    if delta < 0.001 && frame > 1000 { 24.0 } else { delta }
}

/// Syncs HUD labels from the courier's props and guides the follow camera.
pub struct Hud;

impl System for Hud {
    const NAME: &'static str = "hud";
    const RUNS: Phase = Phase::AfterSignals;

    fn step(&self, world: &mut Step) {
        let Some(courier) = world.find("courier") else { return };
        let coins = world.int(courier, "coins").unwrap_or(40);
        let clock = world.text(courier, "clock").unwrap_or("18:00").to_string();
        let job_text = world.text(courier, "job_text").unwrap_or("").to_string();
        let job_sub = world.text(courier, "job_sub").unwrap_or("").to_string();
        let hint = world.text(courier, "hint").unwrap_or("").to_string();
        let in_car = world.flag(courier, "in_car").unwrap_or(false);

        if let Some(hud) = world.find("hud_top_left") {
            if world.int(hud, "coins") != Some(coins) {
                world.set(hud, "coins", coins);
            }
            if world.text(hud, "clock") != Some(clock.as_str()) {
                world.set(hud, "clock", clock);
            }
        }
        if let Some(hud) = world.find("hud_job") {
            if world.text(hud, "title") != Some(job_text.as_str()) {
                world.set(hud, "title", job_text);
            }
            if world.text(hud, "detail") != Some(job_sub.as_str()) {
                world.set(hud, "detail", job_sub);
            }
        }
        if let Some(hud) = world.find("hud_hint")
            && world.text(hud, "msg") != Some(hint.as_str())
        {
            world.set(hud, "msg", hint);
        }
        if let Some(btn) = world.find("btn_car") {
            let label = if in_car { "Get out" } else { "Drive" };
            if world.text(btn, "act") != Some(label) {
                world.set(btn, "act", label);
            }
        }

        // Camera follows over the courier's shoulder on foot and wider behind the car at the wheel,
        // unless the scene marks `fixed_camera = true` (e.g. `night_shots.toml`).
        if !world.flag(courier, "fixed_camera").unwrap_or(false) {
            let focus_id = if in_car { world.find("courier_car").unwrap_or(courier) } else { courier };
            let pos = world.at(focus_id);
            let h = world.heading(focus_id);
            let vel = world.velocity(focus_id);
            let moving = speed_of(vel) > 0.25
                || world.input().down.contains(Action::Left)
                || world.input().down.contains(Action::Right)
                || !world.input().held_taps.is_empty();
            // Perspective camera looks along `225 - turn`, so `turn = wrap(225 - heading)` sits behind.
            let target_turn = wrap_deg(225.0 - h);
            let (distance, tilt) = if in_car { (19.0, 29.0) } else { (10.5, 22.0) };
            world.follow_camera_view(pos, Some(target_turn), moving, Some(distance), Some(tilt));
        }
    }
}
