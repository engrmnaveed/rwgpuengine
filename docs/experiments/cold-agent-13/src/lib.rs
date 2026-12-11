//! Lantern Night: a courier's shift in a port city's old quarter, from 18:00 to 06:00.
//!
//! The quarter (blocks, lots, buildings, lamps, trees, lanes) comes from the scene's
//! `[district]`; the street traffic from its `[traffic]`; the dusk and the night from its
//! `[look]`. This code is what no data rule can say: walking and driving by keys and
//! touch, getting in and out of the van, the depot's jobs and their pay, the doors'
//! hours, crashes and their repairs, the clock, the heads-up display and the camera.
//!
//! Every number the game keeps is a prop of the scene's `shift` entity (what `inspect`
//! shows, the state hash covers and a playtest expects); the labels' entities (`hud`,
//! `job`, `hint`, `summary`) hold only the text they show.

pub mod doors;

use doors::{Door, Specials};
use rwgpuengine::math::sin_cos_deg64;
use rwgpuengine::{Action, Game, Phase, Step, System};

/// Walking pace, metres a second.
pub const WALK: f64 = 1.6;
/// Stepping back, metres a second.
pub const BACK: f64 = 0.7;
/// Degrees the courier turns each step while Left or Right is held.
pub const TURN_STEP: f64 = 3.0;
/// From the courier's middle to the van's middle, at most, to get in.
pub const REACH_VAN: f64 = 3.4;
/// From the courier's middle to the middle of a job's light, at most, to be in it.
pub const LIGHT_REACH: f64 = 1.4;
/// The van may be left only below this speed (m/s).
pub const STILL: f64 = 0.4;
/// While a person touches the van it goes no faster than this (m/s): a walk.
pub const WALK_CAP: f64 = 1.4;
/// Hits slower than this cost nothing (m/s): a scrape.
pub const SCRAPE: f64 = 2.0;
/// With no pedal, the share of full brake the engine holds the van back with.
pub const ENGINE_BRAKE: f64 = 0.25;
/// Steps both cars stand after a crash.
pub const STUN_STEPS: i64 = 90;
/// The shift: 12 hours from 18:00, an hour a minute.
pub const SHIFT_START: i64 = 18 * 60;
pub const SHIFT_MINUTES: i64 = 12 * 60;
/// Coins in the courier's pocket when the shift starts.
pub const START_COINS: i64 = 40;
/// Once a job is late, its pay drops one coin every this many steps (5 minutes of the
/// night). It is late after the time a van at 8 m/s takes to go the straight way, and
/// ten minutes for the doors (`Jobs::offer`).
pub const PAY_STEP: i64 = 300;
/// Steps from a delivery to the next job on the board.
pub const NEXT_JOB: i64 = 120;
/// The view from above while Cancel (or the map button) is held: metres from the
/// courier and degrees above the horizon.
pub const MAP_DISTANCE: f64 = 170.0;
pub const MAP_TILT: f64 = 58.0;
/// Steps a hint stays on screen.
pub const HINT_STEPS: i64 = 240;

/// The minute of the day (0..1440) the scene's clock shows at this step: from `[look]`,
/// as the renderer's sun and lamps have it; without a look, 18:00 plus a minute a second.
pub fn minute_of_day(world: &Step) -> i64 {
    match world.look_hour() {
        Some(h) => ((h * 60.0 + 1e-6).floor() as i64).rem_euclid(1440),
        None => (SHIFT_START + world.frame() as i64 / 60).rem_euclid(1440),
    }
}

/// Minutes since the shift began at 18:00 (720 at 06:00).
pub fn shift_minutes(minute: i64) -> i64 {
    (minute - SHIFT_START).rem_euclid(1440)
}

/// `21:30`.
pub fn clock_text(minute: i64) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// A unit vector at `deg` degrees from +x toward +y.
pub fn dir(deg: f64) -> [f64; 2] {
    let (s, c) = sin_cos_deg64(deg);
    [c, s]
}

pub fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    (dx * dx + dy * dy).sqrt()
}

pub fn wrap360(deg: f64) -> f64 {
    let mut d = deg % 360.0;
    if d < 0.0 {
        d += 360.0;
    }
    d
}

fn int(world: &Step, id: u32, name: &str) -> i64 {
    world.int(id, name).unwrap_or(0)
}

fn flag(world: &Step, id: u32, name: &str) -> bool {
    world.flag(id, name).unwrap_or(false)
}

/// Put a hint at the bottom of the screen for a few seconds (and a `custom` event
/// `hint` on the shift, whose detail is the text, for `inspect --events`). True when
/// it is news: not the hint already on screen.
pub fn hint(world: &mut Step, text: &str) -> bool {
    let Some(shift) = world.find("shift") else {
        return false;
    };
    let now = world.frame() as i64;
    let same = world.text(shift, "hint") == Some(text) && now < int(world, shift, "hint_until");
    world.set(shift, "hint", text);
    world.set(shift, "hint_until", now + HINT_STEPS);
    if !same {
        let t = text.to_string();
        world.say_with(shift, None, "hint", move |_| t);
    }
    !same
}

/// The names of the scene's actors, looked up once a step.
pub struct Cast {
    pub shift: u32,
    pub courier: u32,
    pub car: u32,
    pub beacon: Option<u32>,
}

impl Cast {
    pub fn find(world: &Step) -> Option<Cast> {
        Some(Cast {
            shift: world.find("shift")?,
            courier: world.find("courier")?,
            car: world.find("car")?,
            beacon: world.find("beacon"),
        })
    }
}

/// What the player asks for this step, from keys and the on-screen buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wish {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    /// Get in or out (Confirm, or a tap on the van button).
    pub toggle: bool,
    /// Look at the quarter from above while held (Cancel, or the map button).
    pub map: bool,
}

impl Wish {
    pub fn read(world: &Step) -> Wish {
        let input = world.input();
        let held = |name: &str| -> bool {
            match world.find(name) {
                Some(b) => input.held_taps.iter().any(|t| t.hit == Some(b)),
                None => false,
            }
        };
        let tapped = |name: &str| -> bool {
            match world.find(name) {
                Some(b) => input.taps.iter().any(|t| t.hit == Some(b)),
                None => false,
            }
        };
        Wish {
            up: input.down.contains(Action::Up) || held("btn_up"),
            down: input.down.contains(Action::Down) || held("btn_down"),
            left: input.down.contains(Action::Left) || held("btn_left"),
            right: input.down.contains(Action::Right) || held("btn_right"),
            toggle: input.pressed.contains(Action::Confirm) || tapped("btn_van"),
            map: input.down.contains(Action::Cancel) || held("btn_map"),
        }
    }

    pub fn moving(&self) -> bool {
        self.up || self.down || self.left || self.right
    }
}

/// Where the courier steps out of the van: by the door nearer the job's light (`toward`),
/// else by the other door, else behind or in front of it; never inside a building.
pub fn exit_point(world: &Step, car: u32, toward: Option<[f64; 2]>) -> [f64; 2] {
    let at = world.at(car);
    let h = world.heading(car);
    let mut tries = [(h - 90.0, 1.7), (h + 90.0, 1.7), (h + 180.0, 3.1), (h, 3.1)];
    if let Some(t) = toward {
        let side = |deg: f64| {
            let d = dir(deg);
            dist([at[0] + d[0] * 1.7, at[1] + d[1] * 1.7], t)
        };
        if side(h + 90.0) < side(h - 90.0) {
            tries.swap(0, 1);
        }
    }
    for (deg, r) in tries {
        let d = dir(deg);
        let p = [at[0] + d[0] * r, at[1] + d[1] * r];
        if !doors::inside_building(world, p, 0.5) {
            return p;
        }
    }
    let d = dir(h - 90.0);
    [at[0] + d[0] * 1.7, at[1] + d[1] * 1.7]
}

/// Keys and touch move the courier on foot and the van at the wheel; Confirm or the
/// van button gets in beside the van and out when it stands still.
pub struct Controls;

impl System for Controls {
    const NAME: &'static str = "controls";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, world: &mut Step) {
        let Some(cast) = Cast::find(world) else {
            return;
        };
        let wish = Wish::read(world);
        if flag(world, cast.shift, "over") {
            world.drive(cast.car, 0.0, 0.0);
            world.walk(cast.courier, [0.0, 0.0]);
            return;
        }
        let driving = flag(world, cast.shift, "driving");
        if wish.toggle {
            if driving {
                let v = world.velocity(cast.car);
                if (v[0] * v[0] + v[1] * v[1]).sqrt() < STILL {
                    let p = exit_point(world, cast.car, Jobs::light(world, &cast));
                    let h = world.heading(cast.car);
                    world.drive(cast.car, 0.0, 0.0);
                    world.set_velocity(cast.car, [0.0, 0.0]);
                    world.put_at(cast.courier, p);
                    world.face(cast.courier, h);
                    world.set(cast.shift, "aim", h);
                    world.walk(cast.courier, [0.0, 0.0]);
                    world.enable(cast.courier, true);
                    world.set(cast.shift, "driving", false);
                    world.say(cast.courier, "gets_out");
                    world.play_sound("door", 0.7, 1.0, Some(cast.car));
                    hint(world, "On foot. Walk into the light to collect or deliver");
                } else {
                    hint(world, "Stop the van to get out");
                }
                return;
            }
            let d = dist(world.at(cast.courier), world.at(cast.car));
            if d <= REACH_VAN {
                world.walk(cast.courier, [0.0, 0.0]);
                world.enable(cast.courier, false);
                world.set(cast.shift, "driving", true);
                world.say(cast.courier, "gets_in");
                world.play_sound("door", 0.7, 1.0, Some(cast.car));
                hint(world, "At the wheel. Up to go, Down to brake and reverse");
            } else {
                hint(world, "Walk up to the van to get in");
            }
            return;
        }
        if driving {
            let stunned = (world.frame() as i64) < int(world, cast.shift, "stun_until");
            let pedal = (wish.up as i32 - wish.down as i32) as f64;
            // With no pedal the engine brakes the van to a stand.
            let v = world.velocity(cast.car);
            let f = dir(world.heading(cast.car));
            let rolling = v[0] * f[0] + v[1] * f[1];
            let throttle = if stunned {
                0.0
            } else if pedal != 0.0 {
                pedal
            } else if rolling.abs() > 1.0 {
                -ENGINE_BRAKE * rolling.signum()
            } else {
                0.0
            };
            let steering = (wish.right as i32 - wish.left as i32) as f64;
            world.drive(cast.car, throttle, steering);
            if stunned || (pedal == 0.0 && rolling.abs() <= 1.0 && rolling != 0.0) {
                world.set_velocity(cast.car, [0.0, 0.0]);
            }
            // The other car of a crash stands as long as the van does.
            let other = int(world, cast.shift, "crash_with");
            if stunned && other >= 0 && world.has_body(other as u32) {
                world.set_velocity(other as u32, [0.0, 0.0]);
            }
        } else {
            let mut aim = world.number(cast.shift, "aim").unwrap_or(0.0);
            let turn = (wish.right as i32 - wish.left as i32) as f64;
            if turn != 0.0 {
                aim = wrap360(aim + turn * TURN_STEP);
                world.set(cast.shift, "aim", aim);
            }
            let d = dir(aim);
            let speed = if wish.up {
                WALK
            } else if wish.down {
                -BACK
            } else {
                0.0
            };
            world.walk(cast.courier, [d[0] * speed, d[1] * speed]);
            world.face(cast.courier, aim);
        }
    }
}

/// The depot's board: one job at a time, a parcel fetched at one door and handed over
/// at another, both on foot, in the light over each door. A job pays more the sooner
/// it is done, never less than its floor. Some doors keep hours.
pub struct Jobs;

impl Jobs {
    /// The next job from where the courier is: a pickup 40 to 230 m away, a drop 90 to
    /// 320 m from it, and the pay of the way between them: (from, to, base, floor, grace).
    pub fn offer(
        world: &mut Step,
        cast: &Cast,
        minute: i64,
    ) -> Option<(usize, usize, i64, i64, i64)> {
        let here = if flag(world, cast.shift, "driving") {
            world.at(cast.car)
        } else {
            world.at(cast.courier)
        };
        let specials = Specials::read(world, cast.shift);
        let n = world.district()?.lots.len();
        if n < 2 {
            return None;
        }
        let pick = |world: &mut Step,
                    from: [f64; 2],
                    lo: f64,
                    hi: f64,
                    not: Option<usize>|
         -> Option<usize> {
            for _ in 0..64 {
                let i = world.random(n as u32) as usize;
                if Some(i) == not || specials.is_special(i) {
                    continue;
                }
                let d = Door::of(world.district()?, i);
                let r = dist(from, d.light);
                if r >= lo && r <= hi {
                    return Some(i);
                }
            }
            None
        };
        let a = pick(world, here, 40.0, 230.0, None)?;
        let la = Door::of(world.district()?, a).light;
        // The bakery takes its parcels before dawn; the Night Owl while it is open.
        let b = if specials.bakery_wanted(minute) && world.random(3) == 0 {
            specials.bakery as usize
        } else if specials.owl_wanted(minute) && world.random(4) == 0 {
            specials.owl as usize
        } else {
            pick(world, la, 90.0, 320.0, Some(a))?
        };
        let lb = Door::of(world.district()?, b).light;
        let total = dist(here, la) + dist(la, lb);
        let base = 8 + (total / 18.0).round() as i64;
        let floor = 4 + (total / 60.0).round() as i64;
        let grace = (total * 7.5).round() as i64 + 600;
        Some((a, b, base, floor, grace))
    }
}

impl Jobs {
    /// The light the job names now, if there is a job.
    pub fn light(world: &Step, cast: &Cast) -> Option<[f64; 2]> {
        let lot = match int(world, cast.shift, "stage") {
            1 => int(world, cast.shift, "job_from"),
            2 => int(world, cast.shift, "job_to"),
            _ => return None,
        };
        let d = world.district()?;
        (lot >= 0 && (lot as usize) < d.lots.len()).then(|| Door::of(d, lot as usize).light)
    }
}

impl System for Jobs {
    const NAME: &'static str = "jobs";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, world: &mut Step) {
        let Some(cast) = Cast::find(world) else {
            return;
        };
        if world.district().is_none() {
            return;
        }
        Specials::ensure(world, cast.shift);
        if flag(world, cast.shift, "over") {
            return;
        }
        let frame = world.frame() as i64;
        let minute = minute_of_day(world);
        let mut stage = int(world, cast.shift, "stage");
        if stage == 0
            && frame >= int(world, cast.shift, "next_offer")
            && let Some((a, b, base, floor, grace)) = Jobs::offer(world, &cast, minute)
        {
            world.set(cast.shift, "job_grace", grace);
            world.set(cast.shift, "job_from", a as i64);
            world.set(cast.shift, "job_to", b as i64);
            world.set(cast.shift, "job_base", base);
            world.set(cast.shift, "job_floor", floor);
            world.set(cast.shift, "job_start", frame);
            world.set(cast.shift, "pay", base);
            world.set(cast.shift, "stage", 1_i64);
            world.set(
                cast.shift,
                "jobs_offered",
                int(world, cast.shift, "jobs_offered") + 1,
            );
            stage = 1;
            world.say(cast.shift, "job_offered");
            world.play_sound("bell", 0.6, 1.0, None);
        }
        if stage == 0 {
            if let Some(b) = cast.beacon
                && world.enabled(b)
            {
                world.enable(b, false);
            }
            return;
        }
        // The pay falls as the night goes, down to the job's floor.
        let base = int(world, cast.shift, "job_base");
        let floor = int(world, cast.shift, "job_floor");
        let start = int(world, cast.shift, "job_start");
        let grace = int(world, cast.shift, "job_grace");
        let pay = (base - (frame - start - grace).max(0) / PAY_STEP).max(floor);
        if int(world, cast.shift, "pay") != pay {
            world.set(cast.shift, "pay", pay);
        }
        let target = if stage == 1 {
            int(world, cast.shift, "job_from")
        } else {
            int(world, cast.shift, "job_to")
        } as usize;
        let Some(district) = world.district() else {
            return;
        };
        let door = Door::of(district, target);
        let name = doors::door_name(world, cast.shift, &door);
        if let Some(b) = cast.beacon {
            if !world.enabled(b) {
                world.enable(b, true);
            }
            let at = world.at(b);
            if at != door.light {
                world.put_at(b, door.light);
            }
        }
        if flag(world, cast.shift, "driving") {
            // Pulled up beside the light, still at the wheel.
            let v = world.velocity(cast.car);
            if dist(world.at(cast.car), door.light) < 8.0 && v[0] * v[0] + v[1] * v[1] < 1.0 {
                hint(world, "Get out to deliver");
            }
            return;
        }
        let me = world.at(cast.courier);
        let r = dist(me, door.light);
        if r <= LIGHT_REACH {
            let specials = Specials::read(world, cast.shift);
            if let Some(opens) = specials.closed(target, minute) {
                if hint(
                    world,
                    &format!("{} opens at {}", doors::capital(&name), clock_text(opens)),
                ) {
                    world.say(cast.courier, "door_closed");
                }
                return;
            }
            if stage == 1 {
                world.set(cast.shift, "stage", 2_i64);
                world.say(cast.courier, "collected");
                world.play_sound("pickup", 0.8, 1.0, Some(cast.courier));
                let to = Door::of(
                    world.district().unwrap(),
                    int(world, cast.shift, "job_to") as usize,
                );
                let to_name = doors::door_name(world, cast.shift, &to);
                hint(world, &format!("Parcel collected. Now to {to_name}"));
            } else {
                let coins = int(world, cast.shift, "coins") + pay;
                world.set(cast.shift, "coins", coins);
                world.set(cast.shift, "earned", int(world, cast.shift, "earned") + pay);
                world.set(
                    cast.shift,
                    "jobs_done",
                    int(world, cast.shift, "jobs_done") + 1,
                );
                world.set(cast.shift, "stage", 0_i64);
                world.set(cast.shift, "next_offer", frame + NEXT_JOB);
                world.say(cast.courier, "delivered");
                world.play_sound("deliver", 0.85, 1.25, Some(cast.courier));
                hint(world, &format!("Delivered to {name}: +{pay} coins"));
                if let Some(b) = cast.beacon {
                    world.enable(b, false);
                }
            }
            return;
        }
        // At the right building, but not at its door.
        if r > 3.0 && doors::near_rect(me, door.lo, door.hi, 1.0) {
            hint(world, "The door is on the street side");
        }
    }
}

/// Crashes cost coins for the repair (more at speed) and stop both cars for a moment
/// (the van pays when it is the one that hit, the faster into the other);
/// a person in the way steps aside and says so; while a person touches the van it goes
/// no faster than a walk.
pub struct Crashes;

impl Crashes {
    /// What a crash at `speed` m/s costs.
    pub fn repair(speed: f64) -> i64 {
        if speed < SCRAPE {
            0
        } else {
            2 + (speed * 1.1).round() as i64
        }
    }

    pub fn is_person(world: &Step, id: u32) -> bool {
        world
            .entity(id)
            .name
            .as_deref()
            .is_some_and(|n| n.starts_with("traffic_person"))
    }
}

impl System for Crashes {
    const NAME: &'static str = "crashes";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, world: &mut Step) {
        let Some(cast) = Cast::find(world) else {
            return;
        };
        let hits: Vec<(u32, Option<u32>, &'static str, f64)> = world
            .hits()
            .iter()
            .map(|h| (h.entity, h.other, h.against, h.speed))
            .collect();
        let frame = world.frame() as i64;
        let mut cost_now = 0;
        for (entity, other, against, speed) in hits {
            let (us, them) = if entity == cast.car {
                (cast.car, other)
            } else if other == Some(cast.car) {
                (cast.car, Some(entity))
            } else if entity == cast.courier {
                (cast.courier, other)
            } else if other == Some(cast.courier) {
                (cast.courier, Some(entity))
            } else {
                continue;
            };
            if let Some(p) = them.filter(|&t| Crashes::is_person(world, t)) {
                // Nobody is hurt: the person steps aside and says so.
                world.set(cast.shift, "nudges", int(world, cast.shift, "nudges") + 1);
                world.say_with(p, Some(us), "steps_aside", |_| {
                    "Mind the parcel!".to_string()
                });
                world.play_sound("excuse_me", 0.7, 1.1, Some(p));
                hint(world, "\"Mind out!\" A walker steps aside");
                continue;
            }
            if us != cast.car {
                continue; // the courier on foot bumping a wall costs nothing
            }
            if entity != cast.car {
                // Another car ran into the van (the faster of the two is the one that
                // hit): both stand for a moment, and its driver pays.
                if speed >= SCRAPE {
                    world.set_velocity(cast.car, [0.0, 0.0]);
                    world.set_velocity(entity, [0.0, 0.0]);
                    world.set(cast.shift, "stun_until", frame + STUN_STEPS);
                    world.set(cast.shift, "crash_with", entity as i64);
                    world.say_with(cast.car, Some(entity), "bumped", |_| {
                        "another car ran into the van".to_string()
                    });
                    world.play_sound("crash", 0.7, 1.0, Some(cast.car));
                    hint(world, "A car runs into the van. Its driver pays");
                }
                continue;
            }
            let cost = Crashes::repair(speed);
            if cost == 0 {
                continue;
            }
            cost_now += cost;
            world.set(cast.shift, "crashes", int(world, cast.shift, "crashes") + 1);
            world.set_velocity(cast.car, [0.0, 0.0]);
            let other_body = them.filter(|&t| world.has_body(t));
            if let Some(t) = other_body {
                world.set_velocity(t, [0.0, 0.0]);
            }
            world.set(
                cast.shift,
                "crash_with",
                other_body.map_or(-1, |t| t as i64),
            );
            world.set(cast.shift, "stun_until", frame + STUN_STEPS);
            let what = match against {
                "body" => "another car".to_string(),
                "building" => "a wall".to_string(),
                "lamp" => "a lamp post".to_string(),
                "tree" => "a tree".to_string(),
                "edge" => "the edge of the quarter".to_string(),
                _ => match them.and_then(|t| world.entity(t).name.clone()) {
                    Some(n) => format!("the {n}"),
                    None => "something".to_string(),
                },
            };
            world.say_with(cast.car, them, "crash", move |_| {
                format!("{what}, {cost} coins")
            });
            world.play_sound("crash", 0.9, 0.9, Some(cast.car));
        }
        if cost_now > 0 {
            world.set(
                cast.shift,
                "coins",
                int(world, cast.shift, "coins") - cost_now,
            );
            world.set(
                cast.shift,
                "repairs",
                int(world, cast.shift, "repairs") + cost_now,
            );
            hint(world, &format!("Crash! Repairs cost {cost_now} coins"));
        }
        // A person touching the van holds it to a walk.
        if flag(world, cast.shift, "driving") {
            let at = world.at(cast.car);
            let close = world.near(at, 2.5).unwrap_or_default();
            let touched = close
                .iter()
                .any(|&id| id != cast.car && Crashes::is_person(world, id) && world.enabled(id));
            if touched {
                let v = world.velocity(cast.car);
                let s = (v[0] * v[0] + v[1] * v[1]).sqrt();
                if s > WALK_CAP {
                    world.set_velocity(cast.car, [v[0] * WALK_CAP / s, v[1] * WALK_CAP / s]);
                }
                if !flag(world, cast.shift, "touched") {
                    world.set(cast.shift, "touched", true);
                    world.say(cast.car, "walking_pace");
                }
            } else if flag(world, cast.shift, "touched") {
                world.set(cast.shift, "touched", false);
            }
        }
    }
}

/// The clock, the end of the shift, the heads-up display, the music and the camera.
pub struct Shift;

impl Shift {
    /// The direction from `from` to `to` in blocks of the quarter: `2 blocks north`,
    /// `1 block south, 3 east`, or metres when it is on this block.
    pub fn direction(pitch: [f64; 2], from: [f64; 2], to: [f64; 2]) -> String {
        let dx = to[0] - from[0];
        let dy = to[1] - from[1];
        let bx = (dx / pitch[0]).round() as i64;
        let by = (dy / pitch[1]).round() as i64;
        let blocks = |n: i64| if n == 1 { "block" } else { "blocks" };
        let ns = if by < 0 { "north" } else { "south" };
        let ew = if bx > 0 { "east" } else { "west" };
        match (bx, by) {
            (0, 0) => {
                let m = (dx * dx + dy * dy).sqrt().round() as i64;
                if m < 3 {
                    "here".to_string()
                } else if dx.abs() > dy.abs() {
                    format!("{m} m {}", if dx > 0.0 { "east" } else { "west" })
                } else {
                    format!("{m} m {}", if dy < 0.0 { "north" } else { "south" })
                }
            }
            (0, n) => format!("{} {} {ns}", n.abs(), blocks(n.abs())),
            (n, 0) => format!("{} {} {ew}", n.abs(), blocks(n.abs())),
            (x, y) => format!("{} {} {ns}, {} {ew}", y.abs(), blocks(y.abs()), x.abs()),
        }
    }

    /// The middle of the street nearest `at`, and the way along it nearest `heading`.
    pub fn street_view(world: &Step, at: [f64; 2], heading: f64) -> ([f64; 2], f64) {
        let Some(d) = world.district() else {
            return (at, heading);
        };
        let px = d.def.block[0] + d.def.street;
        let py = d.def.block[1] + d.def.street;
        let ly = (at[1] / py).round() * py;
        let lx = (at[0] / px).round() * px;
        let f = dir(heading);
        if (at[1] - ly).abs() <= (at[0] - lx).abs() {
            ([at[0], ly], if f[0] >= 0.0 { 0.0 } else { 180.0 })
        } else {
            ([lx, at[1]], if f[1] >= 0.0 { 90.0 } else { 270.0 })
        }
    }

    /// Right-align `s` in `width` characters (cut if longer).
    pub fn right(s: &str, width: usize) -> String {
        let s: String = s.chars().take(width).collect();
        format!("{s:>width$}")
    }

    /// Centre `s` in `width` characters (cut if longer).
    pub fn centre(s: &str, width: usize) -> String {
        let s: String = s.chars().take(width).collect();
        let pad = (width - s.chars().count()) / 2;
        format!("{}{s}", " ".repeat(pad))
    }

    fn set_text(world: &mut Step, name: &str, prop: &str, value: &str) {
        if let Some(id) = world.find(name)
            && world.text(id, prop) != Some(value)
        {
            world.set(id, prop, value);
        }
    }

    fn end(world: &mut Step, cast: &Cast) {
        world.set(cast.shift, "over", true);
        world.set(cast.shift, "stage", 0_i64);
        world.drive(cast.car, 0.0, 0.0);
        world.set_velocity(cast.car, [0.0, 0.0]);
        world.walk(cast.courier, [0.0, 0.0]);
        if let Some(b) = cast.beacon {
            world.enable(b, false);
        }
        let jobs = int(world, cast.shift, "jobs_done");
        let earned = int(world, cast.shift, "earned");
        let repairs = int(world, cast.shift, "repairs");
        let coins = int(world, cast.shift, "coins");
        let takings = earned - repairs;
        world.set(cast.shift, "takings", takings);
        let verdict = if takings >= 40 {
            "A fine night."
        } else if takings > 5 {
            "A fair night."
        } else {
            "The van ate the night's pay."
        };
        let text = format!(
            "06:00  Dawn at the depot\n\nJobs done:     {jobs}\nCoins earned:  {earned}\nRepairs paid:  {repairs}\nThe night:     {takings:+}\nCoins:         {coins}\n\n{verdict}"
        );
        if let Some(s) = world.find("summary") {
            world.set(s, "text", text.as_str());
            world.enable(s, true);
        }
        world.say_with(cast.shift, None, "dawn", move |_| text);
        world.set_music(Some("dawn"));
        world.play_sound("depot_bell", 0.9, 1.0, None);
    }
}

impl System for Shift {
    const NAME: &'static str = "shift";
    const RUNS: Phase = Phase::AfterSignals;

    fn step(&self, world: &mut Step) {
        let Some(cast) = Cast::find(world) else {
            return;
        };
        let frame = world.frame() as i64;
        // The clock of the frame this step reaches.
        let minute = match world.look_hour_at(world.frame() + 1) {
            Some(h) => ((h * 60.0 + 1e-6).floor() as i64).rem_euclid(1440),
            None => (SHIFT_START + (frame + 1) / 60).rem_euclid(1440),
        };
        if !flag(world, cast.shift, "over") && shift_minutes(minute) >= SHIFT_MINUTES {
            Shift::end(world, &cast);
        }
        let over = flag(world, cast.shift, "over");
        if !over {
            let track = if !(5 * 60..20 * 60).contains(&minute) {
                "night_harbour"
            } else {
                "dusk"
            };
            if world.music() != Some(track) {
                world.set_music(Some(track));
            }
        }
        // The heads-up display.
        let coins = int(world, cast.shift, "coins");
        if let Some(hud) = world.find("hud")
            && world.int(hud, "coins") != Some(coins)
        {
            world.set(hud, "coins", coins);
        }
        Shift::set_text(world, "hud", "clock", &clock_text(minute));
        let stage = int(world, cast.shift, "stage");
        let (l1, l2, l3) = if over {
            (
                "The shift is over".to_string(),
                String::new(),
                String::new(),
            )
        } else if stage == 0 || world.district().is_none() {
            (
                "The depot's board".to_string(),
                "next job coming".to_string(),
                String::new(),
            )
        } else {
            let target = if stage == 1 {
                int(world, cast.shift, "job_from")
            } else {
                int(world, cast.shift, "job_to")
            } as usize;
            let district = world.district().unwrap();
            let pitch = [
                district.def.block[0] + district.def.street,
                district.def.block[1] + district.def.street,
            ];
            let door = Door::of(district, target);
            let street = doors::street_name(district, &door);
            let name = doors::door_name(world, cast.shift, &door);
            let here = if flag(world, cast.shift, "driving") {
                world.at(cast.car)
            } else {
                world.at(cast.courier)
            };
            let line1 = if stage == 1 {
                format!("Collect a parcel at {name}, {street}")
            } else {
                format!("Parcel for {name}, {street}")
            };
            let pay = int(world, cast.shift, "pay");
            (
                line1,
                Shift::direction(pitch, here, door.light),
                format!("pays {pay}"),
            )
        };
        Shift::set_text(world, "job", "l1", &Shift::right(&l1, 48));
        Shift::set_text(world, "job", "l2", &Shift::right(&l2, 48));
        Shift::set_text(world, "job", "l3", &Shift::right(&l3, 48));
        let hint_on = frame < int(world, cast.shift, "hint_until");
        let msg = if hint_on {
            world.text(cast.shift, "hint").unwrap_or("").to_string()
        } else {
            String::new()
        };
        Shift::set_text(world, "hint", "msg", &Shift::centre(&msg, 60));
        if let Some(h) = world.find("hint")
            && world.enabled(h) != hint_on
        {
            world.enable(h, hint_on);
        }
        let driving = flag(world, cast.shift, "driving");
        Shift::set_text(world, "btn_van", "t", if driving { "OUT" } else { " IN" });
        // The other car of the last crash: how fast it goes (for playtests).
        let other = int(world, cast.shift, "crash_with");
        if other >= 0 {
            let v = world.velocity(other as u32);
            let speed = (v[0] * v[0] + v[1] * v[1]).sqrt();
            if world.number(cast.shift, "other_speed") != Some(speed) {
                world.set(cast.shift, "other_speed", speed);
            }
        }
        // The traffic's own audit, twice a second, for playtests.
        if frame % 30 == 0 {
            let audit = match (world.traffic(), world.district()) {
                (Some(t), Some(d)) => Some(t.audit(d)),
                _ => None,
            };
            if let Some(a) = audit {
                let worst =
                    |world: &Step, name: &str, v: u64| int(world, cast.shift, name).max(v as i64);
                let o = worst(world, "out_of_lane", a.out_of_lane);
                let r = worst(world, "red_light_entries", a.red_light_entries);
                let v = worst(world, "overlapping", a.overlapping);
                world.set(cast.shift, "out_of_lane", o);
                world.set(cast.shift, "red_light_entries", r);
                world.set(cast.shift, "overlapping", v);
                world.set(cast.shift, "cars_crossed", a.crossed as i64);
                world.set(cast.shift, "people_crossed", a.people_crossed as i64);
            }
        }
        // The camera: over the shoulder on foot, wider behind the van.
        let wish = Wish::read(world);
        let (at, heading, ahead, distance, tilt) = if driving {
            (world.at(cast.car), world.heading(cast.car), 6.0, 19.0, 24.0)
        } else {
            (
                world.at(cast.courier),
                world.number(cast.shift, "aim").unwrap_or(0.0),
                3.0,
                10.5,
                20.0,
            )
        };
        let d = dir(heading);
        let look = [at[0] + d[0] * ahead, at[1] + d[1] * ahead];
        if wish.map {
            // From above: the blocks, the streets and the job's light around you. The
            // camera stands over the nearest street and looks along it, so that no
            // building comes between it and you (the engine pulls a camera in front
            // of a building whatever its height).
            let (centre, along) = Shift::street_view(world, at, heading);
            world.follow_camera_view(
                centre,
                Some(wrap360(225.0 - along)),
                false,
                Some(MAP_DISTANCE),
                Some(MAP_TILT),
            );
        } else {
            world.follow_camera_view(
                look,
                Some(wrap360(225.0 - heading)),
                wish.moving(),
                Some(distance),
                Some(tilt),
            );
        }
    }
}

/// The game's code: every system, in the order they run within a phase.
pub fn game() -> Game {
    Game::new(env!("CARGO_PKG_NAME"))
        .system(Controls)
        .system(Crashes)
        .system(Jobs)
        .system(Shift)
}

// The game's web module (wasm32) runs this game's code.
rwgpuengine::web_module!(game);

#[cfg(test)]
mod tests;

#[cfg(test)]
mod autopilot;
