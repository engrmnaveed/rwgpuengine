//! The two ends of a line arrive as two taps. The same tool stays selected.
use rwgpuengine::{CityZone, EntityId, Phase, Step, System};

use super::{TICKS, premises, speed, ticks};

pub struct Tools;
type Cell = [i32; 2];

fn hint(step: &mut Step, text: impl Into<String>) {
    if let Some(id) = step.find("hint") {
        step.set(id, "msg", text.into());
    }
}

fn select(step: &mut Step, town: EntityId, button: EntityId) {
    let name = step.entity(button).name.as_deref().unwrap_or("");
    let state = step.text(town, "speed");
    match name {
        "Up" => step.city_zoom(0.5),
        "Down" => step.city_zoom(2.0),
        "Pause" => {
            step.set(town, "speed", if state == Some("Paused") { "1x" } else { "Paused" });
        }
        "Faster" => {
            step.set(town, "speed", if state == Some("4x") { "1x" } else { "4x" });
        }
        "Road" | "Bulldoze" | "Homes" | "Shops" | "Works" | "Park" => {
            let help = match name {
                "Road" => "Choose both ends of a straight road. New cells cost 8 each.",
                "Bulldoze" => "Choose both ends to clear. Roads refund 4 each. Zones stay.",
                "Park" => "Tap a free 2 x 2 lot near a road. A park costs 400.",
                _ => "Choose two corners beside a road. Lots are 2 x 2, up to four cells deep.",
            };
            let tool = name.to_owned();
            if let Some(last) = step.text(town, "tool").and_then(|t| step.find(t)) {
                step.set(last, "pick", " ");
            }
            step.set(button, "pick", ">");
            step.set(town, "tool", tool);
            step.set(town, "anchor_x", -1);
            hint(step, help);
        }
        _ => {}
    }
}

/// Streets meet without a stripe or kerb through the junction. A road edit
/// can only change the markings on its own cells and immediate neighbours.
fn dress(step: &mut Step, cells: &[Cell]) {
    // Every stroke is a single row or column. Visit its two side strips
    // and end caps in coordinate order, independent of stroke direction.
    let (Some(&[ax, ay]), Some(&[bx, by])) = (cells.first(), cells.last()) else { return };
    for x in ax.min(bx) - 1..=ax.max(bx) + 1 {
        for y in ay.min(by) - 1..=ay.max(by) + 1 {
            if (x < ax.min(bx) || x > ax.max(bx)) && (y < ay.min(by) || y > ay.max(by)) {
                continue;
            }
            let pos = [x, y];
            let road = |c| step.copy_on(c, &["road", "highway"]).is_some();
            let horizontal = road([x - 1, y]) || road([x + 1, y]);
            let vertical = road([x, y - 1]) || road([x, y + 1]);
            let straight = horizontal != vertical && step.copy_on(pos, &["road"]).is_some();
            let along = if horizontal { x } else { y };
            for (part, wanted) in [("pavement", straight), ("lantern", straight && along % 4 == 1)] {
                let old = step.copy_on(pos, &[part]);
                if wanted {
                    let turn = u8::from(vertical) + if part == "lantern" && along % 8 == 5 { 2 } else { 0 };
                    if let Some(id) = old.or_else(|| step.spawn_unchecked(part, pos).ok())
                        && step.entity(id).turn != turn
                    {
                        step.turn(id, turn);
                    }
                } else if let Some(id) = old {
                    step.enable(id, false);
                }
            }
        }
    }
}

fn road(step: &mut Step, town: EntityId, tap: usize, cells: &[Cell]) {
    let mut fresh = Vec::new();
    for &cell in cells {
        if step.copy_on(cell, &["road", "highway"]).is_some() {
            continue;
        }
        if step.city_lots().at(cell).is_some() || step.taken(cell).is_some() {
            return hint(step, "A lot occupies this route");
        }
        if !step.inside(cell) || matches!(step.terrain(cell), Some("brook" | "pool")) {
            return hint(step, "Keep streets on the moor");
        }
        fresh.push(cell);
    }
    let money = step.int(town, "money").unwrap_or_default();
    if money < fresh.len() as i64 * 8 {
        let unit = if fresh.len() == 1 { "cell" } else { "cells" };
        return hint(step, format!("Not enough money for {} road {unit}: {}", fresh.len(), fresh.len() * 8));
    }
    let mut made = 0;
    for cell in fresh {
        if step.spawn("road", cell).is_ok() {
            made += 1;
        }
    }
    dress(step, cells);
    step.set(town, "money", money - made * 8);
    if made > 0 {
        step.built(tap);
    }
    hint(step, format!("Built {made} road cells for {}", made * 8));
}

fn clear(step: &mut Step, town: EntityId, tap: usize, cells: &[Cell]) {
    let mut refund = 0;
    let mut cleared_lot = false;
    let now = ticks(step, town) / TICKS;
    let mut protected = false;
    for &cell in cells {
        let Some(id) = step.copy_on(cell, &["road", "highway"]).or_else(|| step.taken(cell)) else { continue };
        match step.entity(id).prefab.as_deref() {
            Some("highway") => protected = true,
            Some("road") => {
                refund += 4;
                step.enable(id, false);
            }
            _ => {
                if let Some(mut lot) = step.bulldoze_lot(cell, now) {
                    cleared_lot = true;
                    if lot.zone == CityZone::Park {
                        step.enable(id, false);
                    } else {
                        lot.level = 0;
                        premises(step, lot);
                    }
                }
            }
        }
    }
    dress(step, cells);
    step.set(town, "money", step.int(town, "money").unwrap_or_default() + refund);
    if refund > 0 || cleared_lot {
        step.built(tap);
    }
    if protected {
        hint(step, "The west highway stays open");
    } else {
        hint(step, format!("Cleared. Road refund: {refund}"));
    }
}

fn paint(step: &mut Step, town: EntityId, tap: usize, start: Cell, end: Cell, zone: CityZone) {
    let money = step.int(town, "money").unwrap_or_default();
    if money < 0 || (zone == CityZone::Park && money < 400) {
        return hint(step, "Not enough money to build");
    }
    let prefab = match zone {
        CityZone::Park => "park",
        CityZone::Homes => "homes",
        CityZone::Works => "works",
        CityZone::Shops => "shops",
    };
    // A single cell is a 2 x 2 stamp. Clip the short axis to a four-cell
    // strip, counting from the first tap, even on a stroke in reverse.
    let mut end = end;
    let short = usize::from((end[0] - start[0]).abs() >= (end[1] - start[1]).abs());
    end[short] = end[short].clamp(start[short] - 3, start[short] + 3);
    let extent = |a: i32, b: i32| (a.min(b)..=a.max(b) - i32::from(a != b)).step_by(2);
    let mut count = 0;
    for y in extent(start[1], end[1]) {
        for x in extent(start[0], end[0]) {
            let pos = [x, y];
            if step.paint_lot(pos, zone).is_some() {
                let _ = step.spawn(prefab, pos);
                count += 1;
                let value = step.land_value(pos);
                step.set(town, "land_value", i64::from(value));
            }
        }
    }
    if count == 0 {
        return hint(step, "Zones need a free 2 x 2 lot beside a road");
    }
    step.built(tap);
    if zone == CityZone::Park {
        step.set(town, "money", money - 400);
        hint(step, "Park opened. Coverage: 600 m by road.");
    } else {
        hint(step, format!("Painted {count} {prefab} lots"));
    }
}

fn apply(step: &mut Step, town: EntityId, tap: usize, cell: Cell) {
    if !step.inside(cell) {
        return hint(step, "Build on the lighter ground inside the moor");
    }
    if step.text(town, "tool") == Some("Park") {
        if step.construction_enabled(tap) {
            paint(step, town, tap, cell, cell, CityZone::Park);
        }
        return;
    }
    let x = step.int(town, "anchor_x").unwrap_or(-1);
    if x < 0 {
        step.set(town, "anchor_x", i64::from(cell[0]));
        step.set(town, "anchor_y", i64::from(cell[1]));
        return hint(step, format!("Start [{}, {}]. Tap the other end.", cell[0], cell[1]));
    }
    let start = [x as i32, step.int(town, "anchor_y").unwrap_or_default() as i32];
    step.set(town, "anchor_x", -1);
    // Suppress only the transaction. Leaving its anchor set would pair
    // the first tap of the next stroke with the previous stroke's start.
    if !step.construction_enabled(tap) {
        return hint(step, "Choose the start of the next stroke.");
    }
    let zone = match step.text(town, "tool") {
        Some("Homes") => Some(CityZone::Homes),
        Some("Shops") => Some(CityZone::Shops),
        Some("Works") => Some(CityZone::Works),
        _ => None,
    };
    if let Some(z) = zone {
        return paint(step, town, tap, start, cell, z);
    }
    // Snap streets to the longer axis of the stroke.
    let dx = cell[0] - start[0];
    let dy = cell[1] - start[1];
    let cells: Vec<_> = (0..=dx.abs().max(dy.abs()))
        .map(|i| {
            if dx.abs() >= dy.abs() {
                [start[0] + i * dx.signum(), start[1]]
            } else {
                [start[0], start[1] + i * dy.signum()]
            }
        })
        .collect();
    if step.text(town, "tool") == Some("Road") {
        road(step, town, tap, &cells);
    } else {
        clear(step, town, tap, &cells);
    }
}

impl System for Tools {
    const NAME: &'static str = "tools";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, step: &mut Step) {
        let Some(town) = step.find("town") else { return };
        if step.frame() == 0 {
            step.set_city_traffic_cap(2_000);
            step.set_city_traffic_green_seconds(3.0);
            step.set_worker_share(50);
        }
        for i in 0..step.input().taps.len() {
            let tap = &step.input().taps[i];
            if let Some(id) = tap.hit {
                if step.entity(id).in_world() {
                    apply(step, town, i, step.cell(id));
                } else {
                    select(step, town, id);
                }
            } else if let Some(cell) = tap.ground {
                apply(step, town, i, cell);
            }
        }
        step.set_commute_speed((speed(step, town) * 15) as u32);
    }
}
