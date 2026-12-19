//! Larkmoor. The council edits the map before routing, then the districts
//! grow and pay taxes against the rebuilt network.
use rwgpuengine::{
    CityLot, CityZone as Zone, Game, Phase, PopulationStats, PopulationUse, Step, System,
};

mod council;
mod hud;

type Cell = [i32; 2];
const ENTRY: Cell = [0, 64];
const DAY: u64 = 1440;
const PLOTS: [&str; 4] = ["homes", "shops", "works", "park"];

pub fn game() -> Game {
    Game::new("larkmoor")
        .spawns(&["road", "verge", "homes", "shops", "works", "park"])
        .system(council::Council)
        .system(Districts)
}
rwgpuengine::web_module!(game);

fn get(s: &Step, key: &str) -> i64 {
    s.int(s.find("town").unwrap(), key).unwrap()
}

fn change(s: &mut Step, key: &str, delta: i64) {
    let town = s.find("town").unwrap();
    s.set(town, key, get(s, key) + delta);
}

// One job lot anchors an empty settlement. After that every decision follows
// actual worker and job counts. Bars show deficits in people or job slots.
fn demand(p: PopulationStats) -> [u32; 3] {
    [
        p.jobs.saturating_sub(p.workers),
        p.residents.div_ceil(5).saturating_sub(p.shop_jobs),
        (2 * p.residents)
            .div_ceil(5)
            .max(1)
            .saturating_sub(p.works_jobs),
    ]
}

fn kind(z: Zone) -> usize {
    match z {
        Zone::Homes => 0,
        Zone::Shops => 1,
        Zone::Works => 2,
        Zone::Park => 3,
    }
}

fn premises(s: &mut Step, lot: &CityLot, level: u8) {
    let (use_, capacity) = match lot.zone {
        Zone::Homes => (PopulationUse::Homes, [0, 4, 12, 24]),
        Zone::Shops => (PopulationUse::Shops, [0, 2, 5, 12]),
        Zone::Works => (PopulationUse::Works, [0, 6, 14, 30]),
        Zone::Park => return,
    };
    s.set_premises(lot.id, lot.road, use_, capacity[level as usize]);
}

fn clear(s: &mut Step, lot: &CityLot) {
    premises(s, lot, 0);
    if lot.zone != Zone::Park {
        let _ = s.spawn_unchecked(PLOTS[kind(lot.zone)], lot.pos);
    }
}

struct Districts;
impl System for Districts {
    const NAME: &'static str = "districts";
    const RUNS: Phase = Phase::AfterMovement;
    fn step(&self, s: &mut Step) {
        let town = s.find("town").unwrap();
        let speed = if s.flag(town, "hold") == Some(true) {
            0
        } else {
            get(s, "speed")
        };
        let old = get(s, "ticks") as u64 / 10;
        change(s, "ticks", speed);
        let now = get(s, "ticks") as u64 / 10;
        if speed != 0 {
            s.advance_population(now);
            // The engine visits lots in rotation. Issue at most one permit per
            // twelve minutes, so each permit sees the result of the last one.
            let mut permit = get(s, "money") >= 0 && now >= get(s, "next") as u64;
            let wanted = demand(s.population().stats());
            let mut issued = false;
            let changes = s.grow_lots(ENTRY, now, DAY, |lot, value, p| {
                if !permit || lot.zone == Zone::Park || wanted[kind(lot.zone)] == 0 {
                    return false;
                }
                if lot.level > 0 {
                    if value < if lot.level == 1 { 100 } else { 300 } {
                        return false;
                    }
                    // A new shop gets a two-day grace period. Its first
                    // expansion is the only upgrade possible in that span.
                    if lot.zone == Zone::Shops
                        && !p.shop_supplied(lot.id, now)
                        && (lot.level >= 2
                            || lot.changed.is_none_or(|opening| now - opening >= 2 * DAY))
                    {
                        return false;
                    }
                }
                issued = true;
                permit = false;
                true
            });
            for lot in changes {
                if lot.level == 0 {
                    clear(s, &lot);
                } else {
                    if let Some(id) = s.copy_on(lot.pos, &PLOTS) {
                        s.enable(id, false);
                    }
                    premises(s, &lot, lot.level);
                }
            }
            if issued {
                s.set(town, "next", (now + 12) as i64);
            }
        }
        let p = s.population().stats();
        let roads = i64::from(s.network().road_cells);
        let parks = i64::from(s.city_lots().count(Zone::Park, 1));
        let net = i64::from(2 * p.residents + 3 * p.jobs) - roads - 40 * parks;
        if old / DAY != now / DAY {
            change(s, "money", net);
            s.say(town, "midnight");
            hud::hint(
                s,
                format!("Midnight balance {net:+}. Taxes in, road and park bills paid."),
            );
        }
        for (k, v) in [("net", net), ("roads", roads), ("parks", parks)] {
            s.set(town, k, v);
        }
        s.set_look_hour((now % DAY) as f64 / 60.);
        hud::update(s, town, now, p, speed);
    }
}
