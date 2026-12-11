//! The quarter's doors: where each lot's door and its light are, what the door is
//! called (a shop's name, a house's number), the street it opens on, and the hours of
//! the doors that keep them (the bakery from 04:00, the Night Owl only at night).

use rwgpuengine::{DistrictWorld, Step, ZoneKind};

/// One lot's door, as the depot's board names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Door {
    pub lot: usize,
    /// The door on the pavement, as the district has it.
    pub door: [f64; 2],
    /// The job's light: 0.8 m further out on the pavement.
    pub light: [f64; 2],
    pub zone: ZoneKind,
    /// 0 = opens north (-y), 1 = east (+x), 2 = south (+y), 3 = west (-x).
    pub facing: u8,
    pub block: [u32; 2],
    pub lo: [f64; 2],
    pub hi: [f64; 2],
}

/// The way out of a building that faces `facing`.
pub fn outward(facing: u8) -> [f64; 2] {
    match facing {
        0 => [0.0, -1.0],
        1 => [1.0, 0.0],
        2 => [0.0, 1.0],
        _ => [-1.0, 0.0],
    }
}

impl Door {
    pub fn of(d: &DistrictWorld, lot: usize) -> Door {
        let l = &d.lots[lot];
        let o = outward(l.facing);
        Door {
            lot,
            door: l.door,
            light: [l.door[0] + o[0] * 0.8, l.door[1] + o[1] * 0.8],
            zone: l.zone,
            facing: l.facing,
            block: l.block,
            lo: l.lo,
            hi: l.hi,
        }
    }

    /// The street it opens on: `(true, iy)` for the iy-th east-west street, `(false, ix)`
    /// for the ix-th north-south street.
    pub fn street(&self) -> (bool, u32) {
        match self.facing {
            0 => (true, self.block[1]),
            2 => (true, self.block[1] + 1),
            1 => (false, self.block[0] + 1),
            _ => (false, self.block[0]),
        }
    }

    /// Its number on the street: counted along the street every 6.4 m, odd on the
    /// north and west sides, even on the south and east.
    pub fn number(&self) -> i64 {
        let (ew, _) = self.street();
        let along = if ew { self.door[0] } else { self.door[1] };
        let n = (along / 6.4).floor() as i64;
        let odd = matches!(self.facing, 2 | 1);
        2 * n + if odd { 1 } else { 2 }
    }
}

/// The name of the street a door opens on, from the scene's `[district] streets`.
pub fn street_name(d: &DistrictWorld, door: &Door) -> String {
    let (ew, i) = door.street();
    let idx = if ew {
        i as usize
    } else {
        (d.def.blocks[1] + 1 + i) as usize
    };
    d.def
        .streets
        .get(idx)
        .cloned()
        .unwrap_or_else(|| "the street".to_string())
}

const SHOPS: [&str; 16] = [
    "the chandler",
    "the bookshop",
    "the tailor",
    "the florist",
    "the grocer",
    "the ironmonger",
    "the tobacconist",
    "the chemist",
    "the cafe",
    "the clockmaker",
    "the fishmonger",
    "the hatter",
    "the cobbler",
    "the print shop",
    "the tea merchant",
    "the bicycle shop",
];

const OFFICES: [&str; 8] = [
    "the shipping office",
    "the insurers",
    "the customs broker",
    "the harbour board",
    "the bank",
    "the notary",
    "the newspaper",
    "the telegraph office",
];

fn mix(lot: usize) -> usize {
    ((lot as u64).wrapping_mul(2_654_435_761) >> 7) as usize
}

/// What the board calls a door: `the bakery`, `the tailor`, `No. 14`.
pub fn door_name(world: &Step, shift: u32, door: &Door) -> String {
    let s = Specials::read(world, shift);
    if door.lot as i64 == s.bakery {
        return "the bakery".to_string();
    }
    if door.lot as i64 == s.owl {
        return "the Night Owl".to_string();
    }
    match door.zone {
        ZoneKind::Shops => SHOPS[mix(door.lot) % SHOPS.len()].to_string(),
        ZoneKind::Offices => OFFICES[mix(door.lot) % OFFICES.len()].to_string(),
        _ => format!("No. {}", door.number()),
    }
}

/// `the bakery` -> `The bakery`.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

/// Is `p` within `margin` metres of the rectangle `lo..hi`?
pub fn near_rect(p: [f64; 2], lo: [f64; 2], hi: [f64; 2], margin: f64) -> bool {
    p[0] >= lo[0] - margin
        && p[0] <= hi[0] + margin
        && p[1] >= lo[1] - margin
        && p[1] <= hi[1] + margin
}

/// Is `p` inside a building of the district, or within `margin` of one? Asks only the
/// blocks around the point.
pub fn inside_building(world: &Step, p: [f64; 2], margin: f64) -> bool {
    let Some(d) = world.district() else {
        return false;
    };
    let (xs, ys) = d.blocks_overlapping(
        [p[0] - margin, p[1] - margin],
        [p[0] + margin, p[1] + margin],
    );
    for by in ys {
        for bx in xs.clone() {
            let (_, lots) = d.block_lots(bx, by);
            if lots.iter().any(|l| near_rect(p, l.lo, l.hi, margin)) {
                return true;
            }
        }
    }
    false
}

/// The doors that keep hours, found once from the plan and kept in the shift's props
/// (`bakery`, `owl`: lot indices, -1 before the first step).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Specials {
    pub bakery: i64,
    pub owl: i64,
}

impl Specials {
    pub fn read(world: &Step, shift: u32) -> Specials {
        Specials {
            bakery: world.int(shift, "bakery").unwrap_or(-1),
            owl: world.int(shift, "owl").unwrap_or(-1),
        }
    }

    /// The shop lot opening on east-west street `street` whose door is nearest `x`.
    pub fn find(d: &DistrictWorld, street: u32, x: f64) -> i64 {
        let mut best: Option<(f64, usize)> = None;
        for (i, l) in d.lots.iter().enumerate() {
            if l.zone != ZoneKind::Shops {
                continue;
            }
            let door = Door::of(d, i);
            if door.street() != (true, street) {
                continue;
            }
            let r = (door.door[0] - x).abs();
            if best.is_none_or(|(b, _)| r < b) {
                best = Some((r, i));
            }
        }
        best.map(|(_, i)| i as i64).unwrap_or(-1)
    }

    /// Find the bakery (on Mill Street, the third east-west street) and the Night Owl
    /// (on Lantern Lane, the fourth) at the first step.
    pub fn ensure(world: &mut Step, shift: u32) {
        if world.int(shift, "bakery").unwrap_or(-1) >= 0 {
            return;
        }
        let Some(d) = world.district() else { return };
        let bakery = Specials::find(d, 2, 230.0);
        let owl = Specials::find(d, 3, 140.0);
        world.set(shift, "bakery", bakery);
        world.set(shift, "owl", owl);
    }

    pub fn is_special(&self, lot: usize) -> bool {
        lot as i64 == self.bakery || lot as i64 == self.owl
    }

    /// Jobs for the bakery are offered from 02:30, so they arrive after it opens.
    pub fn bakery_wanted(&self, minute: i64) -> bool {
        self.bakery >= 0 && (150..300).contains(&minute)
    }

    /// Jobs for the Night Owl are offered from 19:00 to 03:30.
    pub fn owl_wanted(&self, minute: i64) -> bool {
        self.owl >= 0 && !(210..19 * 60).contains(&minute)
    }

    /// When a closed door opens (minute of the day), or None if it is open now.
    pub fn closed(&self, lot: usize, minute: i64) -> Option<i64> {
        if lot as i64 == self.bakery && !(240..1080).contains(&minute) {
            return Some(240);
        }
        if lot as i64 == self.owl && !!(240..1200).contains(&minute) {
            return Some(1200);
        }
        None
    }
}
