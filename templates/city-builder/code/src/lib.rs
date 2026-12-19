//! Meadow Lane. Tap a tool, then a cell. The building system gives each
//! connected lot a first floor. To experiment, change the growth rule or
//! the number of people and jobs per building, then run `cargo run -- test .`.
use rwgpuengine::{CityZone, Game, Phase, PopulationUse, Step, System};

pub fn game() -> Game {
    Game::new("meadow").spawns(&["road"]).system(Meadow)
}

rwgpuengine::web_module!(game);

struct Meadow;

impl System for Meadow {
    const NAME: &'static str = "meadow";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, step: &mut Step) {
        let Some(town) = step.find("town") else { return };
        if step.frame() == 0 {
            step.paint_lot([4, 14], CityZone::Homes);
            step.paint_lot([6, 14], CityZone::Homes);
        }
        for i in 0..step.input().taps.len() {
            let tap = &step.input().taps[i];
            if let Some(id) = tap.hit {
                if let Some(tool @ ("Road" | "Homes" | "Shops" | "Works")) = step.entity(id).name.as_deref() {
                    step.set(town, "tool", tool.to_owned());
                }
            } else if let Some(cell) = tap.ground {
                let zone = match step.text(town, "tool") {
                    Some("Homes") => CityZone::Homes,
                    Some("Shops") => CityZone::Shops,
                    Some("Works") => CityZone::Works,
                    _ => {
                        if step.city_lots().at(cell).is_none() {
                            let _ = step.spawn("road", cell);
                        }
                        continue;
                    }
                };
                step.paint_lot(cell, zone);
            }
        }

        // At 60 ticks a second, one minute per ten ticks makes a four-minute day.
        let minute = 360 + step.frame() / 10;
        step.advance_population(minute);
        let changes = step.grow_lots([0, 16], minute, 1440, |lot, _, _| lot.level == 0);
        for lot in changes {
            let (use_, capacity) = match lot.zone {
                CityZone::Homes => (PopulationUse::Homes, 4),
                CityZone::Shops => (PopulationUse::Shops, 2),
                CityZone::Works => (PopulationUse::Works, 4),
                CityZone::Park => continue,
            };
            step.set_premises(lot.id, lot.road, use_, if lot.level == 0 { 0 } else { capacity });
        }
        let stats = step.population().stats();
        step.set(town, "residents", i64::from(stats.residents));
        step.set(town, "jobs", i64::from(stats.jobs));
        for (key, zone) in [("homes", CityZone::Homes), ("shops", CityZone::Shops), ("works", CityZone::Works)] {
            step.set(town, key, i64::from(step.city_lots().count(zone, 1)));
        }
    }
}
