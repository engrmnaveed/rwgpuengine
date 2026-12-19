use super::*;

pub struct Council;
impl System for Council {
    const NAME: &'static str = "council";
    const RUNS: Phase = Phase::AfterInput;
    fn step(&self, s: &mut Step) {
        let town = s.find("town").unwrap();
        if s.frame() == 0 {
            s.set_worker_share(50);
            s.set_city_traffic_cap(2000);
            for x in 0..12 {
                verge(s, [x, 64]);
            }
        }
        // A drag gives two successive ground taps. A single tap places one item.
        let mut start = None;
        for i in 0..s.input().taps.len() {
            let tap = &s.input().taps[i];
            let cell = if let Some(id) = tap.hit {
                if let Some(name) = s.entity(id).name.clone() {
                    if let Some(a) = start.take() {
                        edit(s, town, a, a);
                    }
                    hud::press(s, town, &name);
                    continue;
                }
                s.cell(id)
            } else if let Some(cell) = tap.ground {
                cell
            } else {
                continue;
            };
            if let Some(a) = start.take() {
                edit(s, town, a, cell);
            } else {
                start = Some(cell);
            }
        }
        if let Some(a) = start {
            edit(s, town, a, a);
        }
        let speed = if s.flag(town, "hold") == Some(true) {
            0
        } else {
            get(s, "speed")
        };
        s.set_commute_speed(speed as u32);
    }
}

fn line(a: Cell, b: Cell) -> Vec<Cell> {
    let k = usize::from((a[1] - b[1]).abs() > (a[0] - b[0]).abs());
    let mut c = a;
    let mut out = vec![a];
    while c[k] != b[k] {
        c[k] += (b[k] - c[k]).signum();
        out.push(c);
    }
    out
}

fn dry(s: &Step, c: Cell) -> bool {
    s.inside(c) && s.terrain(c) != Some("brook")
}

fn edit(s: &mut Step, town: u32, a: Cell, b: Cell) {
    let tool = s.text(town, "tool").unwrap().to_owned();
    let msg = match tool.as_str() {
        "Bulldoze" => bulldoze(s, a, b),
        _ if get(s, "money") < 0 => "Debt. Wait for tax income or remove roads.".into(),
        "Road" => road(s, a, b),
        "Park" => paint(s, a, a, Zone::Park),
        "Homes" => paint(s, a, b, Zone::Homes),
        "Shops" => paint(s, a, b, Zone::Shops),
        "Works" => paint(s, a, b, Zone::Works),
        _ => return,
    };
    hud::hint(s, msg);
}

fn road(s: &mut Step, a: Cell, b: Cell) -> String {
    let mut build = Vec::new();
    for c in line(a, b) {
        if !dry(s, c) {
            return "Keep the brook clear.".into();
        }
        if s.city_lots().at(c).is_some() {
            return "A lot is in the way. Try another street.".into();
        }
        if s.copy_on(c, &["road"]).is_none() {
            build.push(c);
        }
    }
    let cost = build.len() as i64 * 8;
    if cost > get(s, "money") {
        return format!("Not enough money for {} road cells: {cost}", build.len());
    }
    if build.is_empty() {
        return "Already a road.".into();
    }
    for &c in &build {
        if s.spawn("road", c).is_err() {
            return "Road stopped at an occupied cell.".into();
        }
        change(s, "money", -8);
    }
    for c in build.iter().copied() {
        refresh(s, c);
    }
    format!("Street extended by {}. Spent {cost}.", build.len())
}

fn bulldoze(s: &mut Step, a: Cell, b: Cell) -> String {
    let minute = get(s, "ticks") as u64 / 10;
    let (mut roads, mut lots, mut highway) = (0, 0, false);
    for c in line(a, b) {
        if c[1] == 64 && c[0] < 12 {
            highway = true;
            continue;
        }
        if let Some(id) = s.copy_on(c, &["road"]) {
            s.enable(id, false);
            refresh(s, c);
            change(s, "money", 4);
            roads += 1;
        } else if let Some(lot) = s.bulldoze_lot(c, minute) {
            if lot.zone == Zone::Park {
                change(s, "lots", -1);
                if let Some(id) = s.copy_on(c, &["park"]) {
                    s.enable(id, false);
                }
            }
            clear(s, &lot);
            lots += 1;
        }
    }
    if roads + lots > 0 {
        format!(
            "Cleared roads {roads}   Buildings {lots}   Refund {}",
            roads * 4
        )
    } else if highway {
        "The western highway is protected.".into()
    } else {
        "Tap a road or developed lot to clear it.".into()
    }
}

fn paint(s: &mut Step, a: Cell, b: Cell, z: Zone) -> String {
    if z == Zone::Park && get(s, "money") < 400 {
        return "A park costs 400. Wait for taxes.".into();
    }
    let mut n = 0;
    let mut water = false;
    let mut value = 0;
    // Paint a rectangle in whole 2x2 sites, reporting partial success.
    for y in (a[1].min(b[1])..=a[1].max(b[1])).step_by(2) {
        for x in (a[0].min(b[0])..=a[0].max(b[0])).step_by(2) {
            let c = [x, y];
            let corners = [c, [x + 1, y], [x, y + 1], [x + 1, y + 1]];
            if !corners.into_iter().all(|p| dry(s, p)) {
                water = true;
                continue;
            }
            if s.paint_lot(c, z).is_some() {
                if z == Zone::Park {
                    change(s, "money", -400);
                }
                let _ = s.spawn_unchecked(PLOTS[kind(z)], c);
                n += 1;
                value = s.land_value(c);
            }
        }
    }
    if n == 0 {
        if water {
            return "Keep the brook clear.".into();
        }
        return "Zones need a road beside them and a clear 2 x 2 site.".into();
    }
    let town = s.find("town").unwrap();
    s.set(town, "value", i64::from(value));
    change(s, "lots", n);
    if z == Zone::Park {
        "Park opened for 400. Nearby lots gain value.".into()
    } else {
        format!("{n} lots zoned. Last value {value}. Connect to the highway.")
    }
}

// Keep crossroads open for the automatic crossings. Editing a road changes
// the orientation of at most the cell itself and its four neighbours.
fn refresh(s: &mut Step, [x, y]: Cell) {
    for c in [[x, y], [x - 1, y], [x + 1, y], [x, y - 1], [x, y + 1]] {
        if s.inside(c) {
            verge(s, c);
        }
    }
}
fn verge(s: &mut Step, c @ [x, y]: Cell) {
    let road = |p| s.copy_on(p, &["road"]).is_some();
    let horiz = road([x - 1, y]) || road([x + 1, y]);
    let vert = road([x, y - 1]) || road([x, y + 1]);
    let existing = s.copy_on(c, &["verge"]);
    if !road(c) || (horiz && vert) {
        if let Some(id) = existing {
            s.enable(id, false);
        }
        return;
    }
    if let Some(id) = existing.or_else(|| s.spawn_unchecked("verge", c).ok()) {
        s.turn(id, u8::from(vert));
    }
}
