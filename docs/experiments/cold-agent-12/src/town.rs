//! The quarter as the courier reads it: streets with names, doors with
//! numbers, places with names and hours, and the way to a door in blocks.
//! Pure functions of the district the engine built from the scene's text.

use rwgpuengine::{DistrictWorld, LotCollider, ZoneKind};

/// The bakery: the sixth lot of block (2, 4), on Mill Street. Its door opens
/// at 04:00 (the rolls for the morning).
pub const BAKERY_BLOCK: [u32; 2] = [2, 4];
pub const BAKERY_LOT: u32 = 5;
pub const BAKERY_OPENS: f64 = 4.0;

const SHOPS: [&str; 12] = [
    "the chandler",
    "the florist",
    "the tailor",
    "the grocer",
    "the bookshop",
    "the ironmonger",
    "the tobacconist",
    "the fishmonger",
    "the pharmacy",
    "the cafe",
    "the toy shop",
    "the watchmaker",
];

const OFFICES: [&str; 8] = [
    "the shipping office",
    "the customs house",
    "the bank",
    "the insurers",
    "the newspaper",
    "the harbour board",
    "the solicitors",
    "the telegraph office",
];

/// The streets' grid: the pitch between block origins and the number of blocks.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub px: f64,
    pub py: f64,
    pub nx: u32,
    pub ny: u32,
}

impl Grid {
    pub fn of(d: &DistrictWorld) -> Grid {
        let p = d.def.pitch();
        Grid { px: p[0], py: p[1], nx: d.def.blocks[0], ny: d.def.blocks[1] }
    }

    /// The block a point lies in (clamped to the district).
    pub fn block_at(&self, p: [f64; 2]) -> [u32; 2] {
        let clamp = |v: f64, n: u32| {
            if v < 0.0 {
                0
            } else {
                (v as u32).min(n - 1)
            }
        };
        [clamp(p[0] / self.px, self.nx), clamp(p[1] / self.py, self.ny)]
    }
}

/// The street a lot's door gives onto, as an index in `[district] streets`:
/// the east-west streets from north to south (0..=ny), then the north-south
/// streets from west to east.
pub fn street_of(g: &Grid, lot: &LotCollider) -> usize {
    let ew = g.ny as usize + 1;
    match lot.facing {
        0 => lot.block[1] as usize,
        2 => lot.block[1] as usize + 1,
        3 => ew + lot.block[0] as usize,
        _ => ew + lot.block[0] as usize + 1,
    }
}

pub fn street_name(d: &DistrictWorld, street: usize) -> String {
    d.def.streets.get(street).cloned().unwrap_or_else(|| format!("Street {street}"))
}

/// A door's number on its street: counted in 3.2 m bays along the street,
/// odd on the north and west sides, even on the south and east.
pub fn door_number(lot: &LotCollider) -> u32 {
    let along = match lot.facing {
        0 | 2 => lot.door[0],
        _ => lot.door[1],
    };
    let bay = (along / 3.2) as u32;
    let side = if lot.facing == 2 || lot.facing == 1 { 1 } else { 2 };
    bay * 2 + side
}

/// The unit step outward from a lot's front, toward its street.
pub fn outward(facing: u8) -> [f64; 2] {
    match facing {
        0 => [0.0, -1.0],
        1 => [1.0, 0.0],
        2 => [0.0, 1.0],
        _ => [-1.0, 0.0],
    }
}

/// Where the job's light stands: on the pavement, 0.8 m out from the door.
pub fn light_point(lot: &LotCollider) -> [f64; 2] {
    let o = outward(lot.facing);
    [lot.door[0] + 0.8 * o[0], lot.door[1] + 0.8 * o[1]]
}

/// Is this lot the bakery?
pub fn is_bakery(lot: &LotCollider) -> bool {
    lot.block == BAKERY_BLOCK && lot.index == BAKERY_LOT
}

/// The place behind a door, as the job board names it: "the bakery",
/// "the florist", "the bank" or "No. 14".
pub fn place_name(lot: &LotCollider) -> String {
    if is_bakery(lot) {
        return "the bakery".to_string();
    }
    let pick = (lot.block[0] * 7 + lot.block[1] * 13 + lot.index) as usize;
    match lot.zone {
        ZoneKind::Shops => SHOPS[pick % SHOPS.len()].to_string(),
        ZoneKind::Offices => OFFICES[pick % OFFICES.len()].to_string(),
        _ => format!("No. {}", door_number(lot)),
    }
}

/// "the bakery, Mill Street" or "No. 14, Rope Lane".
pub fn address(d: &DistrictWorld, lot: &LotCollider) -> String {
    let g = Grid::of(d);
    format!("{}, {}", place_name(lot), street_name(d, street_of(&g, lot)))
}

/// The hour a door opens, if it is shut for part of the night.
pub fn opens_at(lot: &LotCollider) -> Option<f64> {
    if is_bakery(lot) { Some(BAKERY_OPENS) } else { None }
}

/// Is the door open at `hour` (0..24)? The bakery is shut from 18:00 to 04:00.
pub fn is_open(lot: &LotCollider, hour: f64) -> bool {
    match opens_at(lot) {
        Some(opens) => (opens..18.0).contains(&hour),
        None => true,
    }
}

/// The way to a point in blocks, as a courier says it: "2 blocks north",
/// "1 block east", "2 blocks north, 1 east", or "40 m west" within a block.
/// North is -y.
pub fn direction(g: &Grid, from: [f64; 2], to: [f64; 2]) -> String {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let bx = round(dx / g.px);
    let by = round(dy / g.py);
    let ns = if dy < 0.0 { "north" } else { "south" };
    let ew = if dx < 0.0 { "west" } else { "east" };
    let blocks = |n: i64| if n == 1 { "block" } else { "blocks" };
    match (bx.abs(), by.abs()) {
        (0, 0) => {
            let d = (dx * dx + dy * dy).sqrt();
            if d < 12.0 {
                "right here".to_string()
            } else {
                let way = if dy.abs() >= dx.abs() { ns } else { ew };
                format!("{} m {}", (d / 10.0).round() as i64 * 10, way)
            }
        }
        (0, n) => format!("{n} {} {ns}", blocks(n)),
        (n, 0) => format!("{n} {} {ew}", blocks(n)),
        (x, y) => format!("{y} {} {ns}, {x} {ew}", blocks(y)),
    }
}

fn round(v: f64) -> i64 {
    v.round() as i64
}

/// Metres along the streets from one point to another (east-west plus
/// north-south): what a job's pay is reckoned from.
pub fn street_metres(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs()
}

/// How far a point is from a lot's walls (0 inside).
pub fn from_walls(lot: &LotCollider, p: [f64; 2]) -> f64 {
    let dx = (lot.lo[0] - p[0]).max(p[0] - lot.hi[0]).max(0.0);
    let dy = (lot.lo[1] - p[1]).max(p[1] - lot.hi[1]).max(0.0);
    (dx * dx + dy * dy).sqrt()
}

/// "21:30" for an hour of the day.
pub fn clock(hour: f64) -> String {
    let minutes = (hour * 60.0 + 1e-6) as i64 % (24 * 60);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// Hours since the shift began at 18:00 (0 at 18:00, 12 at 06:00).
pub fn shift_hours(hour: f64) -> f64 {
    let h = hour - 18.0;
    if h < 0.0 { h + 24.0 } else { h }
}
