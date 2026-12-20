//! River Town's people and carts (docs/games/river-town.md, choice T3): the
//! life of the town as game code, because walking along roads needs the way
//! along them, and no data rule says it (decision D4).
//!
//! The systems run in a scene that names them (`[scene] systems`); the valley
//! names none and plays as data alone. In `scenes/streets.toml`:
//!
//! - **settle** (after signals): a house beside a road gets one person, who
//!   works at the farm, mill, market or workshop with the fewest workers that
//!   the roads reach from the house's door. A house the roads join to no
//!   workplace says `no_work` and stays empty.
//! - **walkers** (after movement): a person's day. Out of the door, along the
//!   roads and bridges to work, a shift inside, back home, a rest inside. One
//!   cell every [`PACE`] steps.
//! - **carts** (after movement): a cart shuttles goods between two named
//!   buildings: it waits at one for a full load ([`CART_LOAD`]), drives to
//!   the other, unloads, and drives back. One cell every [`CART_PACE`] steps.
//! - **work** (after movement): what the people inside make. A farm grows
//!   grain, a mill grinds grain into flour, a market sells flour, a workshop
//!   makes tools; each only while someone works there.
//! - **tally** (after signals): the numbers on the screen.
//!
//! What the systems say (`custom` events, the word in `signal`): `moves_in`,
//! `no_work` (a house), `arrives` (at work), `leaves` (work), `home`,
//! `sets_out` (from home), `no_way`, `loads` and `unloads` (a cart), `grinds`
//! (a mill) and `sells` (a market).
//!
//! Everything the systems know is in props, where `rwgpu inspect` shows it: a
//! person's `home`, `work` (entity ids), `state` and `until` (a frame); a
//! cart's `load` and `state`; a house's `residents` and `no_work`; a
//! workplace's `workers`, `working` and goods. A scene declares those it
//! names in a playtest (`rwgpu check` knows declared props only); on a copy
//! the player builds, the systems add them.

use rwgpuengine::{EntityId, Game, Phase, Step, System, Way};

#[cfg(test)]
mod tests;

/// What people work at.
pub const WORKPLACES: [&str; 4] = ["farm", "mill", "market", "workshop"];
/// Steps a person takes to walk one cell.
pub const PACE: u64 = 10;
/// Steps a cart takes to drive one cell.
pub const CART_PACE: u64 = 15;
/// Steps a person works before going home.
pub const WORK_TIME: i64 = 420;
/// Steps a person rests at home before going to work again.
pub const HOME_TIME: i64 = 240;
/// Goods a cart carries at most.
pub const CART_LOAD: i64 = 3;
/// Steps a farm takes to grow one grain for each person working there.
pub const GROW_TIME: u64 = 60;
/// Grain a farm holds at most.
pub const GRAIN_MAX: i64 = 12;
/// Steps a mill takes to grind one grain into one flour.
pub const GRIND_TIME: u64 = 45;
/// Steps a market takes to sell one flour.
pub const SELL_TIME: u64 = 60;
/// Steps a workshop takes to make one tool.
pub const TOOL_TIME: u64 = 120;

/// River Town's game code.
pub fn game() -> Game {
    Game::new("river-town")
        .with_version(env!("CARGO_PKG_VERSION"))
        .roads(&["road", "bridge"])
        .spawns(&["person"])
        .system(Settle)
        .system(Walkers)
        .system(Carts)
        .system(Work)
        .system(Tally)
}

rwgpuengine::web_module!(game);

/// Add `n` to an integer prop (0 when it has none yet).
fn add(world: &mut Step, id: EntityId, prop: &str, n: i64) {
    let now = world.int(id, prop).unwrap_or(0);
    world.set(id, prop, now + n);
}

/// The quarter turn that faces from `from` toward the cell beside it, `to`.
fn facing(from: [i32; 2], to: [i32; 2]) -> u8 {
    match [to[0] - from[0], to[1] - from[1]] {
        [0, 1] => 1,
        [-1, 0] => 2,
        [0, -1] => 3,
        _ => 0,
    }
}

/// An entity named by a text prop, as `from` and `to` of a cart.
fn named(world: &Step, id: EntityId, prop: &str) -> Option<EntityId> {
    world.text(id, prop).and_then(|name| world.find(name))
}

/// A house beside a road gets one person.
pub struct Settle;

impl System for Settle {
    const NAME: &'static str = "settle";
    const RUNS: Phase = Phase::AfterSignals;

    fn step(&self, world: &mut Step) {
        for house in world.with("house") {
            // Settled already, or found no work: a house is looked at once.
            if world.int(house, "residents").unwrap_or(0) > 0 || world.flag(house, "no_work") == Some(true) {
                continue;
            }
            let doors = world.roads().beside(house);
            let Some(&door) = doors.first() else { continue };
            // The workplace with the fewest workers that the roads reach.
            let mut best: Option<(i64, EntityId)> = None;
            for kind in WORKPLACES {
                for place in world.with(kind) {
                    let goal = world.roads().beside(place);
                    if goal.is_empty() || world.roads().distance(door, &goal).is_none() {
                        continue;
                    }
                    let workers = world.int(place, "workers").unwrap_or(0);
                    if best.is_none_or(|(fewest, _)| workers < fewest) {
                        best = Some((workers, place));
                    }
                }
            }
            let Some((workers, place)) = best else {
                world.set(house, "residents", 0);
                world.set(house, "no_work", true);
                world.say(house, "no_work");
                continue;
            };
            let Ok(person) = world.spawn_unchecked("person", door) else { continue };
            world.set(person, "home", i64::from(house));
            world.set(person, "work", i64::from(place));
            world.set(person, "state", "to_work");
            world.set(house, "residents", 1);
            world.set(place, "workers", workers + 1);
            world.say_with(person, Some(place), "moves_in", |w| {
                let at = |id: EntityId| w.get(id).map_or_else(String::new, |e| e.describe());
                format!("lives in {} and works at {}", at(house), at(place))
            });
        }
    }
}

/// A person's day: to work, a shift, home, a rest.
pub struct Walkers;

impl System for Walkers {
    const NAME: &'static str = "walkers";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, world: &mut Step) {
        let frame = world.frame();
        for person in world.copies("person") {
            let state = world.text(person, "state").unwrap_or_default().to_string();
            let to_work = state == "to_work" || state == "at_home";
            let Some(target) = world.int(person, if to_work { "work" } else { "home" }) else { continue };
            let target = target as EntityId;
            match state.as_str() {
                "to_work" | "to_home" => {
                    if !(frame + u64::from(person)).is_multiple_of(PACE) {
                        continue;
                    }
                    let goal = world.roads().beside(target);
                    let here = world.cell(person);
                    match world.roads().toward(here, &goal) {
                        Way::Next(next) => {
                            world.turn(person, facing(here, next));
                            world.put(person, next);
                        }
                        Way::Here => {
                            world.enable(person, false);
                            if to_work {
                                world.set(person, "state", "at_work");
                                world.set(person, "until", frame as i64 + WORK_TIME);
                                add(world, target, "working", 1);
                                world.say_with(person, Some(target), "arrives", |w| {
                                    w.get(target).map_or_else(String::new, |e| format!("at {}", e.describe()))
                                });
                            } else {
                                world.set(person, "state", "at_home");
                                world.set(person, "until", frame as i64 + HOME_TIME);
                                world.say(person, "home");
                            }
                        }
                        Way::NoWay => world.say(person, "no_way"),
                        Way::Cut => {}
                    }
                }
                "at_work" | "at_home" => {
                    if (frame as i64) < world.int(person, "until").unwrap_or(0) {
                        continue;
                    }
                    let inside = target_of_stay(world, person, &state);
                    let Some(&door) = world.roads().beside(inside).first() else { continue };
                    world.put(person, door);
                    world.enable(person, true);
                    if state == "at_work" {
                        world.set(person, "state", "to_home");
                        add(world, inside, "working", -1);
                        world.say(person, "leaves");
                    } else {
                        world.set(person, "state", "to_work");
                        world.say(person, "sets_out");
                    }
                }
                _ => {}
            }
        }
    }
}

/// Where a person inside is: its work at work, its home at home.
fn target_of_stay(world: &Step, person: EntityId, state: &str) -> EntityId {
    let prop = if state == "at_work" { "work" } else { "home" };
    world.int(person, prop).unwrap_or(0) as EntityId
}

/// Carts shuttle goods between two buildings.
pub struct Carts;

impl System for Carts {
    const NAME: &'static str = "carts";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, world: &mut Step) {
        let frame = world.frame();
        for cart in world.with("cart") {
            let (Some(from), Some(to)) = (named(world, cart, "from"), named(world, cart, "to")) else { continue };
            let goods = world.text(cart, "goods").unwrap_or_default().to_string();
            let state = world.text(cart, "state").unwrap_or_default().to_string();
            match state.as_str() {
                "load" => {
                    let stock = world.int(from, &goods).unwrap_or(0);
                    if stock >= CART_LOAD {
                        let n = CART_LOAD;
                        world.set(from, &goods, stock - n);
                        world.set(cart, "load", n);
                        world.set(cart, "state", "going");
                        world.say_with(cart, Some(from), "loads", |_| format!("{n} {goods}"));
                    }
                }
                "going" | "back" => {
                    if !(frame + u64::from(cart)).is_multiple_of(CART_PACE) {
                        continue;
                    }
                    let going = state == "going";
                    let goal = world.roads().beside(if going { to } else { from });
                    let here = world.cell(cart);
                    match world.roads().toward(here, &goal) {
                        Way::Next(next) => {
                            world.turn(cart, facing(here, next));
                            world.put(cart, next);
                        }
                        Way::Here if going => {
                            let n = world.int(cart, "load").unwrap_or(0);
                            add(world, to, &goods, n);
                            world.set(cart, "load", 0);
                            world.set(cart, "state", "back");
                            world.say_with(cart, Some(to), "unloads", |_| format!("{n} {goods}"));
                        }
                        Way::Here => {
                            world.set(cart, "state", "load");
                        }
                        Way::NoWay => world.say(cart, "no_way"),
                        Way::Cut => {}
                    }
                }
                _ => {}
            }
        }
    }
}

/// What the people inside a building make.
pub struct Work;

impl System for Work {
    const NAME: &'static str = "work";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, world: &mut Step) {
        let frame = world.frame();
        let working = |world: &Step, id: EntityId| world.int(id, "working").unwrap_or(0);
        if frame.is_multiple_of(GROW_TIME) {
            for farm in world.with("farm") {
                let n = working(world, farm);
                if n > 0 {
                    let grain = world.int(farm, "grain").unwrap_or(0);
                    world.set(farm, "grain", (grain + n).min(GRAIN_MAX));
                }
            }
        }
        if frame.is_multiple_of(GRIND_TIME) {
            for mill in world.with("mill") {
                let grain = world.int(mill, "grain").unwrap_or(0);
                if working(world, mill) > 0 && grain > 0 {
                    world.set(mill, "grain", grain - 1);
                    add(world, mill, "flour", 1);
                    world.say(mill, "grinds");
                }
            }
        }
        if frame.is_multiple_of(SELL_TIME) {
            for market in world.with("market") {
                let flour = world.int(market, "flour").unwrap_or(0);
                if working(world, market) > 0 && flour > 0 {
                    world.set(market, "flour", flour - 1);
                    add(world, market, "sold", 1);
                    world.say(market, "sells");
                }
            }
        }
        if frame.is_multiple_of(TOOL_TIME) {
            for shop in world.with("workshop") {
                if working(world, shop) > 0 {
                    add(world, shop, "tools", 1);
                }
            }
        }
    }
}

/// The numbers on the screen: the `tally` entity's props.
pub struct Tally;

impl System for Tally {
    const NAME: &'static str = "tally";
    const RUNS: Phase = Phase::AfterSignals;

    fn step(&self, world: &mut Step) {
        let Some(tally) = world.find("tally") else { return };
        let sum = |world: &Step, prefab: &str, prop: &str| -> i64 {
            world.with(prefab).iter().map(|id| world.int(*id, prop).unwrap_or(0)).sum()
        };
        let people = world.copies("person");
        let at_work = people.iter().filter(|p| world.text(**p, "state") == Some("at_work")).count();
        let out = world.with("person").len();
        let numbers = [
            ("grain", sum(world, "farm", "grain") + sum(world, "mill", "grain")),
            ("flour", sum(world, "mill", "flour") + sum(world, "market", "flour")),
            ("sold", sum(world, "market", "sold")),
            ("tools", sum(world, "workshop", "tools")),
            ("people", people.len() as i64),
            ("working", at_work as i64),
            ("walking", out as i64),
        ];
        for (prop, n) in numbers {
            if world.int(tally, prop) != Some(n) {
                world.set(tally, prop, n);
            }
        }
    }
}
