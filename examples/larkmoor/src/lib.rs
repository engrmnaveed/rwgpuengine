//! Larkmoor, the city builder reference game (docs/games/larkmoor.md).
//! Street edits run before the graph rebuild. Growth, trips and the accounts
//! use the new graph after movement. One game minute is ten ticks at 60 Hz.

#[cfg(test)]
mod tests;
mod tools;

use rwgpuengine::{CityLot, CityZone, EntityId, Game, Phase, PopulationStats, PopulationUse, Step, System};

const ENTRY: [i32; 2] = [0, 64];
const DAY: u64 = 24 * 60;
const TICKS: u64 = 10;

pub fn game() -> Game {
    Game::new("larkmoor")
        .with_version(env!("CARGO_PKG_VERSION"))
        .spawns(&["road", "homes", "works", "shops", "park", "pavement", "lantern"])
        .system(tools::Tools)
        .system(Town)
}

rwgpuengine::web_module!(game);

fn speed(step: &Step, town: EntityId) -> u64 {
    match step.text(town, "speed") {
        Some("Paused") => 0,
        Some("4x") => 4,
        _ => 1,
    }
}

fn ticks(step: &Step, town: EntityId) -> u64 {
    step.int(town, "ticks").unwrap_or(0).max(0) as u64
}

/// Half of all residents are of working age. The first household gets the
/// town started. After that jobs attract homes and people attract businesses.
fn demand(stats: &PopulationStats) -> [bool; 3] {
    [
        stats.residents == 0 || stats.jobs > stats.workers,
        stats.shop_jobs * 5 < stats.residents,
        stats.works_jobs * 5 < 2 * stats.residents,
    ]
}

/// Houses and works each start with four places, shops with two. Each
/// additional floor doubles capacity. Empty lots withdraw their places.
fn premises(step: &mut Step, lot: CityLot) {
    let (use_, base) = match lot.zone {
        CityZone::Homes => (PopulationUse::Homes, 4),
        CityZone::Shops => (PopulationUse::Shops, 2),
        CityZone::Works => (PopulationUse::Works, 4),
        CityZone::Park => return,
    };
    let capacity = match lot.level {
        0 => 0,
        n => base << (n - 1),
    };
    step.set_premises(lot.id, lot.road, use_, capacity);
}

fn grow(step: &mut Step, town: EntityId, minute: u64) {
    // One permit of each kind per round. Only a developed lot needs the
    // park bonus. Levels two and three require progressively shorter walks.
    // A town in debt can still lose disconnected buildings.
    let mut wanted =
        if step.int(town, "money").is_some_and(|n| n < 0) { [false; 3] } else { demand(&step.population().stats()) };
    let changed = step.grow_lots(ENTRY, minute, DAY, |lot, value, people| {
        let index = match lot.zone {
            CityZone::Homes => 0,
            CityZone::Shops => {
                if lot.level > 0 && !people.shop_supplied(lot.id, minute) {
                    return false;
                }
                1
            }
            CityZone::Works => 2,
            CityZone::Park => return false,
        };
        let required = match lot.level {
            0 => 0,
            1 => 1,
            _ => 201,
        };
        value >= required && std::mem::take(&mut wanted[index])
    });
    for lot in changed {
        premises(step, lot);
    }
}

fn accounts(step: &mut Step, town: EntityId, stats: &PopulationStats, parks: u32) {
    let taxes = i64::from(stats.residents) * 2 + i64::from(stats.jobs) * 3;
    let upkeep = i64::from(step.network().road_cells) + i64::from(parks) * 40;
    let money = step.int(town, "money").unwrap_or_default();
    step.set(town, "taxes", taxes);
    step.set(town, "upkeep", upkeep);
    step.set(town, "money", money + taxes - upkeep);
    step.say(town, "midnight");
}

fn census(step: &mut Step, town: EntityId, minute: u64, midnight: bool) {
    let stats = step.population().stats();
    let lots = step.city_lots();
    let parks = lots.count(CityZone::Park, 1);
    let buildings = |zone| (1..=3).map(|level| lots.count(zone, level)).sum::<u32>();
    let shops = buildings(CityZone::Shops);
    let homes = buildings(CityZone::Homes);
    let works = buildings(CityZone::Works);
    let shop_level = (1..=3).rev().find(|&level| lots.count(CityZone::Shops, level) > 0).unwrap_or(0);
    if midnight {
        accounts(step, town, &stats, parks);
    }
    for (key, value) in [
        ("residents", stats.residents),
        ("jobs", stats.jobs),
        ("employed", stats.employed),
        ("workers", stats.workers),
        ("at_work", stats.at_work),
        ("driving", stats.driving),
        ("waiting", stats.waiting),
        ("walking", stats.walking),
        ("timed", stats.timed),
        ("trucks", stats.trucks),
        ("deliveries", stats.deliveries),
        ("walked", stats.walked),
        ("drove", stats.drove),
        ("parks", parks),
        ("homes", homes),
        ("shops", shops),
        ("works", works),
    ] {
        step.set(town, key, i64::from(value));
    }
    step.set(town, "shop_level", i64::from(shop_level));
    step.set(town, "rerouted", step.city_traffic().stats.rerouted as i64);
    step.set(town, "evicted", step.city_traffic().stats.evicted as i64);
    for (bar, wanted) in ["homes_bar", "shops_bar", "works_bar"].into_iter().zip(demand(&stats)) {
        step.set(town, bar, if wanted { "+++" } else { "---" });
    }
    step.set(town, "day", (minute / DAY + 1) as i64);
    step.set(town, "clock", format!("{:02}:{:02}", minute / 60 % 24, minute % 60));
}

struct Town;

impl System for Town {
    const NAME: &'static str = "town";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, step: &mut Step) {
        let Some(town) = step.find("town") else { return };
        let before = ticks(step, town);
        let after = before + speed(step, town);
        let minute = after / TICKS;
        step.set_look_hour((after % (DAY * TICKS)) as f64 / (60 * TICKS) as f64);
        let changed = minute != before / TICKS;
        if after != before {
            step.set(town, "ticks", after as i64);
            step.advance_population(minute);
            if changed {
                grow(step, town, minute);
            }
        }
        if !step.input().taps.is_empty() || step.frame() == 0 {
            step.set(town, "roads", i64::from(step.network().road_cells));
            step.set(town, "segments", step.network().edges.len() as i64);
            step.set(town, "nodes", step.network().nodes.len() as i64);
            step.set(town, "signals", step.network().signal_count() as i64);
        }
        if changed || !step.input().taps.is_empty() || step.frame() == 0 {
            census(step, town, minute, changed && minute.is_multiple_of(DAY));
        }
    }
}
