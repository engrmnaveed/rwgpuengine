//! A district from a few lines of text: streets on a grid, blocks of lots, a rule per zone for
//! what stands on a lot, lamps and trees along the pavements, parked cars, people.
//!
//! Every block is made from the plan and the block's own two numbers alone, so any block can be
//! made (or made again) without its neighbours: that is what lets a large world stream.
use crate::mesh::{Kind, Mesh, Shape, Xf};
use crate::modeltext::{Material, Model, Problem, Value, color, nums, parse_tables};
use crate::scene::{Camera, Chunk, Inst, Lamp, LampGrid, Scene};
use rwgpuengine_core::rng::Rng;

pub const DISTRICT: &str = include_str!("../../models/district.toml");
pub const LAMP: &str = include_str!("../../models/lamp.toml");
pub const TREE: &str = include_str!("../../models/tree.toml");
pub const CAR: &str = include_str!("../../models/car.toml");
pub const PERSON: &str = include_str!("../../models/person.toml");
/// Level 3 (piece E9): the cars, the people and the tree written again with more shapes.
pub const CAR3: &str = include_str!("../../models/l3/car.toml");
pub const HATCH3: &str = include_str!("../../models/l3/hatchback.toml");
pub const PERSON3: &str = include_str!("../../models/l3/person.toml");
pub const TREE3: &str = include_str!("../../models/l3/tree.toml");
/// Level 4 (piece E10): the person on a skeleton.
pub const PERSON4: &str = include_str!("../../models/l4/person.toml");

/// A bay of a facade and the height of a floor: the window texture repeats in these.
pub const BAY: f32 = 3.2;
pub const PAVEMENT: f32 = 3.0;
pub const KERB: f32 = 0.15;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Zone {
    Rowhouses,
    Shops,
    Offices,
    Park,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub name: String,
    pub seed: u64,
    pub blocks: [u32; 2],
    pub block: [f32; 2],
    pub street: f32,
    pub zones: Vec<(Zone, [u32; 2], [u32; 2])>,
}

impl Plan {
    pub fn parse(text: &str) -> Result<Plan, Problem> {
        let mut p = Plan { name: String::new(), seed: 1, blocks: [1, 1], block: [76.8, 57.6], street: 14.0, zones: Vec::new() };
        for (name, line, t) in parse_tables(text)? {
            let err = |message: String| Problem { line, message };
            let pair = |key: &str| t.get(key).and_then(|(v, _)| nums::<2>(v));
            match name.as_str() {
                "" => {}
                "district" => {
                    if let Some((Value::Str(n), _)) = t.get("name") {
                        p.name = n.clone();
                    }
                    if let Some((Value::Num(n), _)) = t.get("seed") {
                        p.seed = *n as u64;
                    }
                    if let Some((Value::Num(n), _)) = t.get("street") {
                        p.street = *n as f32;
                    }
                    if let Some(b) = pair("blocks") {
                        p.blocks = [b[0] as u32, b[1] as u32];
                    }
                    if let Some(b) = pair("block") {
                        p.block = b;
                    }
                }
                "zone" => {
                    let kind = match t.get("kind") {
                        Some((Value::Str(k), _)) => match k.as_str() {
                            "rowhouses" => Zone::Rowhouses,
                            "shops" => Zone::Shops,
                            "offices" => Zone::Offices,
                            "park" => Zone::Park,
                            other => return Err(err(format!("no zone kind `{other}`; the kinds are rowhouses, shops, offices, park"))),
                        },
                        _ => return Err(err("a [[zone]] needs `kind`".into())),
                    };
                    let (from, to) = (pair("from").ok_or_else(|| err("a [[zone]] needs `from = [x, y]`".into()))?, pair("to").ok_or_else(|| err("a [[zone]] needs `to = [x, y]`".into()))?);
                    p.zones.push((kind, [from[0] as u32, from[1] as u32], [to[0] as u32, to[1] as u32]));
                }
                other => return Err(err(format!("no table `[{other}]`; a district has [district] and [[zone]]"))),
            }
        }
        Ok(p)
    }
    pub fn standard() -> Plan {
        Plan::parse(DISTRICT).expect("the spike's own district")
    }
    /// The same rules over more blocks: zones repeat every six blocks by five.
    pub fn city(blocks: [u32; 2]) -> Plan {
        Plan { blocks, ..Plan::standard() }
    }
    pub fn pitch(&self) -> [f32; 2] {
        [self.block[0] + self.street, self.block[1] + self.street]
    }
    pub fn size(&self) -> [f32; 2] {
        [self.blocks[0] as f32 * self.pitch()[0], self.blocks[1] as f32 * self.pitch()[1]]
    }
    pub fn zone(&self, bx: u32, by: u32) -> Zone {
        let (x, y) = (bx % 6, by % 5);
        self.zones.iter().rev().find(|(_, f, t)| x >= f[0] && x <= t[0] && y >= f[1] && y <= t[1]).map_or(Zone::Rowhouses, |z| z.0)
    }
    /// The low corner of a block's lots.
    pub fn block_lo(&self, bx: u32, by: u32) -> [f32; 2] {
        [bx as f32 * self.pitch()[0] + self.street / 2.0, by as f32 * self.pitch()[1] + self.street / 2.0]
    }
    fn rng(&self, bx: u32, by: u32, salt: u64) -> Rng {
        Rng::new(self.seed.wrapping_mul(1_000_003).wrapping_add((by as u64) << 20 | bx as u64).wrapping_add(salt << 44))
    }
}

/// One building's place: its low corner, its size along the street and away from it, which way
/// its front looks (0 toward -y, 1 toward +x, 2 toward +y, 3 toward -x) and its floors.
#[derive(Clone, Copy, Debug)]
pub struct Lot {
    pub zone: Zone,
    pub lo: [f32; 2],
    pub width: f32,
    pub depth: f32,
    pub facing: u32,
    pub floors: u32,
    pub seed: u32,
}

impl Lot {
    /// The lot's corner and turn in the world: local x runs along the front, local y goes in.
    pub fn xf(&self) -> Xf {
        let [x, y] = self.lo;
        match self.facing {
            0 => Xf::yaw_at(0.0, [x, y, KERB]),
            1 => Xf::yaw_at(90.0, [x, y, KERB]),
            2 => Xf::yaw_at(180.0, [x, y, KERB]),
            _ => Xf::yaw_at(270.0, [x, y, KERB]),
        }
    }
    /// The rectangle of ground the building covers: its middle and half its size.
    pub fn rect(&self) -> ([f32; 2], [f32; 2]) {
        let xf = self.xf();
        let (a, b) = (xf.point([0.0, 0.0, 0.0]), xf.point([self.width, self.depth, 0.0]));
        ([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], [(a[0] - b[0]).abs() / 2.0, (a[1] - b[1]).abs() / 2.0])
    }
}

/// The lots of one block, the same every time for the same plan and block.
pub fn lots(plan: &Plan, bx: u32, by: u32) -> Vec<Lot> {
    let zone = plan.zone(bx, by);
    if zone == Zone::Park {
        return Vec::new();
    }
    let mut rng = plan.rng(bx, by, 1);
    let lo = plan.block_lo(bx, by);
    let [bw, bh] = plan.block;
    let (bays, floors, depth, gap): ((u32, u32), (u32, u32), f32, u32) = match zone {
        Zone::Rowhouses => ((2, 3), (2, 3), 3.0 * BAY, 0),
        Zone::Shops => ((3, 4), (2, 4), 4.0 * BAY, 0),
        _ => ((5, 7), (5, 12), 4.0 * BAY, 1),
    };
    let mut out = Vec::new();
    // South and north run the whole width; west and east fill what is left between them.
    let edges = [(0u32, bw, [lo[0], lo[1]]), (2, bw, [lo[0] + bw, lo[1] + bh]), (1, bh - 2.0 * depth, [lo[0] + bw, lo[1] + depth]), (3, bh - 2.0 * depth, [lo[0], lo[1] + bh - depth])];
    for (facing, length, start) in edges {
        let total = (length / BAY + 0.5).floor() as u32;
        let mut used = 0;
        while used < total {
            let mut n = bays.0 + rng.below(bays.1 - bays.0 + 1);
            if total - used < n + bays.0 + gap {
                n = total - used;
            }
            let along = used as f32 * BAY;
            // Walk along the front: for facing 0 that is +x, for 1 +y, for 2 -x, for 3 -y.
            let corner = match facing {
                0 => [start[0] + along, start[1]],
                1 => [start[0], start[1] + along],
                2 => [start[0] - along, start[1]],
                _ => [start[0], start[1] - along],
            };
            let wide = if gap > 0 && n > bays.0 { n - gap } else { n };
            out.push(Lot { zone, lo: corner, width: wide as f32 * BAY, depth, facing, floors: floors.0 + rng.below(floors.1 - floors.0 + 1), seed: rng.next_u32() });
            used += n;
        }
    }
    out
}

/// The text models the district is furnished with, turned into meshes once.
pub struct Kit {
    pub lamp: Model,
    pub tree: Model,
    pub car: Model,
    pub person: Model,
    /// Level 3: a second body for every other car color.
    pub car2: Option<Model>,
}

impl Kit {
    pub fn standard() -> Kit {
        let m = |t: &str| Model::parse(t).expect("the spike's own model");
        if crate::level::get().models() {
            let person = if crate::level::get().has(crate::level::SKIN) { PERSON4 } else { PERSON3 };
            return Kit { lamp: m(LAMP), tree: m(TREE3), car: m(CAR3), person: m(person), car2: Some(m(HATCH3)) };
        }
        Kit { lamp: m(LAMP), tree: m(TREE), car: m(CAR), person: m(PERSON), car2: None }
    }
    /// The four models from a folder that holds `car.toml`, `lamp.toml`, `tree.toml` and
    /// `person.toml` (the person with parts leg_l, leg_r, arm_l, arm_r, in that order).
    pub fn from_dir(dir: &str) -> Result<Kit, String> {
        let m = |name: &str| {
            let path = format!("{dir}/{name}.toml");
            let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {path}: {e}"))?;
            Model::parse(&text).map_err(|p| format!("{path}:{}: {}", p.line, p.message))
        };
        Ok(Kit { lamp: m("lamp")?, tree: m("tree")?, car: m("car")?, person: m("person")?, car2: None })
    }
}

/// A model's mesh with its materials entered in the scene's list.
pub fn install(scene: &mut Scene, model: &Model) -> Mesh {
    let map: Vec<u32> = model.materials.iter().map(|m| scene.material(m)).collect();
    let mut mesh = model.mesh();
    for v in &mut mesh.v {
        v.mat = map[v.mat as usize];
    }
    mesh
}

/// A model's mesh cut into its moving parts (part 0 first).
pub fn install_parts(scene: &mut Scene, model: &Model) -> Vec<Mesh> {
    let whole = install(scene, model);
    (0..model.parts.len() as u32)
        .map(|part| {
            let mut m = Mesh::default();
            for tri in whole.i.chunks_exact(3) {
                if whole.v[tri[0] as usize].owner == part {
                    for &i in tri {
                        m.i.push(m.v.len() as u32);
                        m.v.push(whole.v[i as usize]);
                    }
                }
            }
            m
        })
        .collect()
}

struct Out<'a> {
    mesh: Mesh,
    scene: &'a mut Scene,
    /// An office: from level 1 up its facade is faced with tiles.
    office: bool,
}

impl Out<'_> {
    fn mat(&mut self, hex: &str, texture: &str, rough: f32, glow: f32) -> u32 {
        let texture = if crate::level::get().photos() { crate::photo::layer_for(texture, hex, self.office) } else { texture };
        let texture = crate::tex::index(texture).expect("a texture of the list") as u32;
        self.scene.material(&Material { color: color(hex).expect("a color"), texture, rough, glow })
    }
    /// The color of `mat` on another layer (level 4's panels of plain wall).
    fn same_colour(&mut self, mat: u32, texture: &str) -> u32 {
        let m = Material { texture: crate::tex::index(texture).expect("a texture of the list") as u32, ..self.scene.materials[mat as usize].clone() };
        self.scene.material(&m)
    }
    fn add(&mut self, kind: Kind, at: [f32; 3], size: [f32; 3], mat: u32) {
        self.turned(kind, at, size, mat, [0.0; 3]);
    }
    fn turned(&mut self, kind: Kind, at: [f32; 3], size: [f32; 3], mat: u32, turn: [f32; 3]) {
        let tile = crate::tex::tile(self.scene.materials[mat as usize].texture as usize);
        self.mesh.shape(&Shape { kind, at, size, turn, mat, sides: 10, outline: Vec::new(), sections: Vec::new(), part: 0 }, tile);
    }
    /// A box whose faces' texture lines up with a wall whose corner is at `wall`: a piece of a
    /// facade shows the part of the facade's texture where it stands.
    fn piece(&mut self, at: [f32; 3], size: [f32; 3], mat: u32, wall: [f32; 3]) {
        let tile = crate::tex::tile(self.scene.materials[mat as usize].texture as usize);
        let off = [at[0] - wall[0], at[1] - wall[1], at[2] - wall[2]];
        self.mesh.shape_uv(&Shape { kind: Kind::Box, at, size, turn: [0.0; 3], mat, sides: 10, outline: Vec::new(), sections: Vec::new(), part: 0 }, tile, off);
    }
    fn round(&mut self, kind: Kind, at: [f32; 3], size: [f32; 3], mat: u32, sides: u32) {
        let tile = crate::tex::tile(self.scene.materials[mat as usize].texture as usize);
        self.mesh.shape(&Shape { kind, at, size, turn: [0.0; 3], mat, sides, outline: Vec::new(), sections: Vec::new(), part: 0 }, tile);
    }
    /// A loft along x (level 4's mansard roofs): rings in y and z at stations along x.
    fn loft(&mut self, sections: Vec<(f32, Vec<[f32; 2]>)>, mat: u32) {
        let tile = crate::tex::tile(self.scene.materials[mat as usize].texture as usize);
        self.mesh.shape(&Shape { kind: Kind::Loft, at: [0.0; 3], size: [1.0; 3], turn: [0.0; 3], mat, sides: 3, outline: Vec::new(), sections, part: 0 }, tile);
    }
    /// A prism (level 4's arches): an outline in x and z, fractions of the box, pushed along y.
    fn prism(&mut self, at: [f32; 3], size: [f32; 3], outline: Vec<[f32; 2]>, mat: u32) {
        let tile = crate::tex::tile(self.scene.materials[mat as usize].texture as usize);
        self.mesh.shape(&Shape { kind: Kind::Prism, at, size, turn: [0.0; 3], mat, sides: 3, outline, sections: Vec::new(), part: 0 }, tile);
    }
}

/// Level 4: a band of an arch over an opening, as a prism's outline (counter-clockwise).
fn arch() -> Vec<[f32; 2]> {
    let mut o = Vec::new();
    // The outer half-ellipse from the right foot over the top to the left foot, then the inner
    // one back from left to right, 15 % of the width in from each foot.
    for k in 0..=8 {
        let (s, c) = crate::mesh::sc(k as f32 * 22.5);
        o.push([0.5 + 0.5 * c, s]);
    }
    for k in (0..=8).rev() {
        let (s, c) = crate::mesh::sc(k as f32 * 22.5);
        o.push([0.5 + 0.35 * c, 0.55 * s]);
    }
    o.dedup();
    o
}

/// Level 4's additions to a building (part `buildings`, near only): what makes it not a box. The
/// building's style is a number of its seed, so no draw of the rule's own stream moves.
struct Beyond {
    on: bool,
    style: u32,
}

impl Beyond {
    fn of(lot: &Lot, detail: u32) -> Beyond {
        Beyond { on: crate::level::get().has(crate::level::BUILDINGS) && detail == 0, style: (lot.seed >> 3) % 4 }
    }
}

/// The parts of a floor's front between its openings, along x (level 4's banded ground floors).
fn piers(w: f32) -> Vec<(f32, f32)> {
    let bays = (w / BAY + 0.5) as u32;
    (0..=bays)
        .map(|b| (if b == 0 { 0.0 } else { b as f32 * BAY - (BAY - HOLE[1]) }, if b == bays { w } else { b as f32 * BAY + HOLE[0] }))
        .filter(|(a, b)| b > a)
        .collect()
}

/// Level 4: the openings' surrounds by style and floor. Style 0 arches over the windows above the
/// ground floor, 1 nothing more (its roof differs), 2 bay windows, 3 shutters; on every style the
/// top floor's windows are shorter, a panel of wall closing their upper part.
#[allow(clippy::too_many_arguments)]
fn surrounds(o: &mut Out, w: f32, z0: f32, floors: u32, style: u32, wall: u32, plain_wall: u32, stone: u32, colour: u32, roof: u32, skip: Option<u32>) {
    let bays = (w / BAY + 0.5) as u32;
    for f in 0..floors {
        let zf = z0 + f as f32 * BAY;
        for b in 0..bays {
            if f == 0 && skip == Some(b) {
                continue;
            }
            let (x0, x1) = (b as f32 * BAY + HOLE[0], b as f32 * BAY + HOLE[1]);
            if f + 1 == floors && floors > 1 {
                o.add(Kind::Box, [x0, REC - 0.03, zf + HOLE[3] - 0.55], [x1 - x0, 0.02, 0.55], plain_wall);
            }
            match style {
                0 if f > 0 => o.prism([x0 - 0.16, -0.07, zf + HOLE[3] + 0.2], [x1 - x0 + 0.32, 0.07, 0.6], arch(), stone),
                3 => {
                    o.add(Kind::Box, [x0 - 0.66, -0.05, zf + HOLE[2]], [0.62, 0.05, HOLE[3] - HOLE[2]], colour);
                    o.add(Kind::Box, [x1 + 0.04, -0.05, zf + HOLE[2]], [0.62, 0.05, HOLE[3] - HOLE[2]], colour);
                }
                _ => {}
            }
        }
    }
    if style == 2 && floors > 1 {
        // A bay window over one bay in three, from the first floor to the top, its front showing
        // the facade's own windows.
        let origin = [0.0, REC, z0];
        for b in (0..bays).filter(|b| (b + 1) % 3 == 0 || bays == 1) {
            let x0 = b as f32 * BAY + 0.45;
            let (zb, zt) = (z0 + BAY - 0.1, z0 + floors as f32 * BAY - 0.35);
            o.piece([x0, -0.62, zb], [2.3, 0.62, zt - zb], wall, origin);
            o.add(Kind::Box, [x0 - 0.06, -0.7, zt], [2.42, 0.7, 0.14], roof);
            o.add(Kind::Box, [x0 + 0.25, -0.48, zb - 0.32], [1.8, 0.48, 0.32], stone);
        }
    }
}

/// Level 2: how deep a window sits in its wall, and where its opening is in a bay of 3.2 m by a
/// floor of 3.2 m (the painted window of `tex::pixel` with its frame: 0.75 to 2.45 along, 0.65
/// to 2.75 up), so that the painted glass shows through the opening.
const REC: f32 = 0.2;
const HOLE: [f32; 4] = [0.75, 2.45, 0.65, 2.75];

/// What a facade's openings get, by the kind of building.
#[derive(Clone, Copy, PartialEq)]
enum Trim {
    /// Stone sills and lintels; the ground floor's door in bay `door`.
    Rows { door: u32 },
    /// Stone sills and hoods over the windows; some windows with a railing across.
    Shops,
    /// Plain openings; fins between the bays.
    Offices,
}

/// Level 2: the front of a building as a wall with openings. The building's own box stands
/// `REC` behind the front, and its painted windows show through the openings; the wall is made
/// of pieces between them: below and above each floor's windows, and between the windows.
#[allow(clippy::too_many_arguments)]
fn openings(o: &mut Out, w: f32, z0: f32, floors: u32, wall: u32, stone: u32, dark: u32, trim: Trim, rng: &mut Rng) {
    let bays = (w / BAY + 0.5) as u32;
    let origin = [0.0, REC, z0];
    for f in 0..floors {
        let zf = z0 + f as f32 * BAY;
        let door = match trim {
            Trim::Rows { door } if f == 0 => Some(door),
            _ => None,
        };
        // Below the windows: the whole width, or around the door.
        match door {
            Some(b) => {
                let (x0, x1) = (b as f32 * BAY + HOLE[0], b as f32 * BAY + HOLE[1]);
                o.piece([0.0, 0.0, zf], [x0, REC, HOLE[2]], wall, origin);
                o.piece([x1, 0.0, zf], [w - x1, REC, HOLE[2]], wall, origin);
            }
            None => o.piece([0.0, 0.0, zf], [w, REC, HOLE[2]], wall, origin),
        }
        o.piece([0.0, 0.0, zf + HOLE[3]], [w, REC, BAY - HOLE[3]], wall, origin);
        for b in 0..=bays {
            let x0 = if b == 0 { 0.0 } else { b as f32 * BAY - (BAY - HOLE[1]) };
            let x1 = if b == bays { w } else { b as f32 * BAY + HOLE[0] };
            if x1 > x0 {
                o.piece([x0, 0.0, zf + HOLE[2]], [x1 - x0, REC, HOLE[3] - HOLE[2]], wall, origin);
            }
        }
        for b in 0..bays {
            let (x0, x1) = (b as f32 * BAY + HOLE[0], b as f32 * BAY + HOLE[1]);
            if door == Some(b) {
                // The door at the back of its opening, a stone surround and a step.
                o.add(Kind::Box, [x0, REC - 0.07, zf], [x1 - x0, 0.07, HOLE[3]], dark);
                o.add(Kind::Box, [x0 - 0.18, -0.06, zf], [0.18, 0.06, HOLE[3] + 0.2], stone);
                o.add(Kind::Box, [x1, -0.06, zf], [0.18, 0.06, HOLE[3] + 0.2], stone);
                o.add(Kind::Box, [x0 - 0.18, -0.06, zf + HOLE[3]], [x1 - x0 + 0.36, 0.06, 0.2], stone);
                continue;
            }
            match trim {
                Trim::Offices => {
                    o.add(Kind::Box, [x0 - 0.02, -0.03, zf + HOLE[2] - 0.06], [x1 - x0 + 0.04, REC + 0.03, 0.06], stone);
                }
                _ => {
                    // A sill that stands out, and a lintel or a hood above.
                    o.add(Kind::Box, [x0 - 0.1, -0.09, zf + HOLE[2] - 0.08], [x1 - x0 + 0.2, REC + 0.09, 0.1], stone);
                    let hood = if trim == Trim::Shops { 0.12 } else { 0.05 };
                    o.add(Kind::Box, [x0 - 0.14, -hood, zf + HOLE[3]], [x1 - x0 + 0.28, hood, 0.22], stone);
                    if trim == Trim::Shops {
                        o.add(Kind::Box, [x0 - 0.2, -hood - 0.05, zf + HOLE[3] + 0.22], [x1 - x0 + 0.4, hood + 0.05, 0.06], stone);
                        if rng.below(4) == 0 {
                            // A railing across the window.
                            let rail_z = zf + HOLE[2] + 0.05;
                            o.add(Kind::Box, [x0, -0.14, rail_z + 0.9], [x1 - x0, 0.05, 0.04], dark);
                            o.add(Kind::Box, [x0, -0.14, rail_z], [x1 - x0, 0.05, 0.04], dark);
                            for k in 0..7 {
                                o.add(Kind::Box, [x0 + 0.05 + k as f32 * (x1 - x0 - 0.12) / 6.0, -0.13, rail_z], [0.025, 0.025, 0.9], dark);
                            }
                        }
                    }
                }
            }
        }
    }
    if trim == Trim::Offices {
        // Fins between the bays, the height of the offices' floors.
        for b in 0..=bays {
            let x = (b as f32 * BAY - 0.09).clamp(0.0, w - 0.18);
            o.add(Kind::Box, [x, -0.32, z0], [0.18, 0.32, floors as f32 * BAY], stone);
        }
    }
}


fn pick<'a>(rng: &mut Rng, list: &[&'a str]) -> &'a str {
    list[rng.below(list.len() as u32) as usize]
}

/// One building in its own space: the front is the plane y = 0 and looks toward -y.
/// `detail` 0 is the whole building, 1 the bare volumes for far away.
fn building(scene: &mut Scene, lot: &Lot, detail: u32) -> Mesh {
    let mut o = Out { mesh: Mesh::default(), scene, office: lot.zone == Zone::Offices };
    let mut rng = Rng::new(lot.seed as u64);
    let (w, d) = (lot.width, lot.depth);
    let h = lot.floors as f32 * BAY;
    match lot.zone {
        Zone::Rowhouses => {
            let wall = o.mat(pick(&mut rng, &["#d9c7a8", "#c98f72", "#e2dccb", "#b98068", "#d0b48c", "#a9b4bb", "#e6d3b3"]), "windows", 0.9, 0.0);
            let roof = o.mat(pick(&mut rng, &["#9a5342", "#5f646b", "#84463a"]), "tiles", 0.8, 0.0);
            let door_bay = rng.below((w / BAY) as u32) as f32;
            let door = o.mat(pick(&mut rng, &["#3d2a20", "#27412f", "#5a2424", "#2a3550"]), "planks", 0.6, 0.0);
            let l2 = crate::level::get().look() && detail != 1;
            let l4 = Beyond::of(lot, detail);
            o.add(Kind::Box, if l2 { [0.0, REC, 0.0] } else { [0.0, 0.0, 0.0] }, if l2 { [w, d - REC, h] } else { [w, d, h] }, wall);
            if l4.on && l4.style == 1 {
                // A mansard: a steep lower slope all round the front and back, a flat top, dormers.
                let ring = vec![[-0.3, h], [0.55, h + 2.5], [d - 0.55, h + 2.5], [d + 0.3, h]];
                o.loft(vec![(0.0, ring.clone()), (w, ring)], roof);
                let bays = (w / BAY + 0.5) as u32;
                for b in 0..bays {
                    let x0 = b as f32 * BAY + 0.7;
                    // A dormer stands out of the slope; its front shows one of the facade's windows.
                    o.piece([x0, -0.22, h + 0.4], [1.8, 1.4, 1.85], wall, [0.0, REC, h - 0.25]);
                    o.turned(Kind::Roof, [x0 + 0.9 - 0.75, 0.45 - 1.0, h + 2.25], [1.5, 2.0, 0.6], roof, [90.0, 0.0, 0.0]);
                }
            } else {
                o.add(Kind::Roof, [0.0, -0.35, h], [w, d + 0.7, 2.3], roof);
            }
            if detail != 1 {
                let brick = o.mat("#a8644e", "brick", 0.9, 0.0);
                let stone = o.mat("#b9b5ad", "concrete", 0.9, 0.0);
                if l2 {
                    // The plinth around the door's opening, a little short of it.
                    let (x0, x1) = (door_bay * BAY + HOLE[0] - 0.02, door_bay * BAY + HOLE[1] + 0.02);
                    o.add(Kind::Box, [0.0, REC, 0.0], [w, d + 0.06 - REC, 0.55], brick);
                    o.add(Kind::Box, [0.0, -0.06, 0.0], [x0, REC + 0.06, 0.55], brick);
                    o.add(Kind::Box, [x1, -0.06, 0.0], [w - x1, REC + 0.06, 0.55], brick);
                } else {
                    o.add(Kind::Box, [0.0, -0.06, 0.0], [w, d + 0.12, 0.55], brick);
                    o.add(Kind::Box, [door_bay * BAY + 0.72, -0.14, 0.0], [1.76, 0.2, 2.78], door);
                }
                o.add(Kind::Box, [door_bay * BAY + 0.5, -0.75, 0.0], [2.2, 0.75, 0.16], stone);
                let cx = w * 0.25 + rng.below(3) as f32;
                o.add(Kind::Box, [cx, d * 0.5, h + 1.0], [0.7, 0.7, 1.9], brick);
                if l2 {
                    let mut extra = Rng::new(lot.seed as u64 ^ 0x5eed_0e9);
                    let sill = o.mat("#e3ddd0", "concrete", 0.85, 0.0);
                    let trim = o.mat("#ece7dc", "plaster", 0.85, 0.0);
                    openings(&mut o, w, 0.0, lot.floors, wall, sill, door, Trim::Rows { door: door_bay as u32 }, &mut extra);
                    if l4.on {
                        let plain = o.same_colour(wall, "plaster");
                        let colour = o.mat(["#3f5f4a", "#40506a", "#6b4a3a", "#55595c"][(lot.seed % 4) as usize], "planks", 0.6, 0.0);
                        surrounds(&mut o, w, 0.0, lot.floors, l4.style, wall, plain, sill, colour, roof, Some(door_bay as u32));
                        // A ground floor unlike the floors above: bands of stone across its piers.
                        for (a, b) in piers(w) {
                            for z in [0.95, 1.55, 2.15] {
                                o.add(Kind::Box, [a, -0.03, z], [b - a, 0.03, 0.06], sill);
                            }
                        }
                    }
                    // A string course over the ground floor and a cornice under the eaves.
                    o.add(Kind::Box, [0.0, -0.06, BAY - 0.16], [w, 0.06, 0.16], trim);
                    o.add(Kind::Box, [0.0, -0.22, h - 0.32], [w, 0.22, 0.32], trim);
                    o.add(Kind::Box, [0.0, -0.32, h - 0.1], [w, 0.32, 0.1], trim);
                    // Pots on the chimney, an aerial on some roofs.
                    let pot = o.mat("#a0583c", "brick", 0.8, 0.0);
                    o.round(Kind::Cylinder, [cx + 0.1, d * 0.5 + 0.25, h + 2.9], [0.2, 0.2, 0.4], pot, 8);
                    o.round(Kind::Cylinder, [cx + 0.4, d * 0.5 + 0.25, h + 2.9], [0.2, 0.2, 0.33], pot, 8);
                    if extra.below(2) == 0 {
                        let metal = o.mat("#5a5f63", "metal", 0.4, 0.0);
                        let ax = w * 0.55 + extra.below(2) as f32;
                        o.round(Kind::Cylinder, [ax, d * 0.5, h + 1.6], [0.04, 0.04, 2.0], metal, 5);
                        o.add(Kind::Box, [ax - 0.5, d * 0.5, h + 3.2], [1.0, 0.03, 0.03], metal);
                        o.add(Kind::Box, [ax - 0.35, d * 0.5, h + 3.45], [0.7, 0.03, 0.03], metal);
                    }
                }
            }
        }
        Zone::Shops => {
            let wall = o.mat(pick(&mut rng, &["#d8cdb8", "#c7b9a2", "#b9c2c4", "#dfd2c2", "#c9a48c"]), "windows", 0.9, 0.0);
            let front = o.mat(pick(&mut rng, &["#3f4a52", "#5b4636", "#2f4f45", "#6a3030", "#3a3f66"]), "shopfront", 0.5, 0.0);
            let cap = o.mat("#8c8c88", "concrete", 0.9, 0.0);
            let l2 = crate::level::get().look() && detail != 1;
            let l4 = Beyond::of(lot, detail);
            o.add(Kind::Box, [0.0, 0.0, 0.0], [w, d, BAY], front);
            o.add(Kind::Box, if l2 { [0.0, REC, BAY] } else { [0.0, 0.0, BAY] }, if l2 { [w, d - REC, h - BAY] } else { [w, d, h - BAY] }, wall);
            let cap = if l2 { o.mat(["#8c8c88", "#7a746c", "#9a958c", "#6f7276", "#857a6e"][(lot.seed % 5) as usize], "concrete", 0.9, 0.0) } else { cap };
            o.add(Kind::Box, [0.0, -0.15, h], [w, d + 0.3, 0.35], cap);
            if detail != 1 {
                let sign = o.mat(pick(&mut rng, &["#e04a3a", "#2e8fd0", "#f0b429", "#39a86b", "#d95fa5", "#f2f2f2"]), "plain", 0.5, 1.6);
                let awning = o.mat(pick(&mut rng, &["#b33a2e", "#2f6f9a", "#2f7a55", "#c98a1e"]), "stripes", 0.8, 0.0);
                let metal = o.mat("#9aa0a4", "metal", 0.4, 0.0);
                o.add(Kind::Box, [0.5, -0.2, BAY - 0.5], [w - 1.0, 0.2, 0.62], sign);
                o.turned(Kind::Box, [0.3, -1.45, 2.45], [w - 0.6, 1.4, 0.07], awning, [0.0, 0.0, 14.0]);
                o.add(Kind::Box, [w * 0.2, d * 0.3, h + 0.35], [1.4, 1.0, 0.8], metal);
                if rng.below(2) == 0 {
                    o.add(Kind::Cylinder, [w * 0.6, d * 0.55, h + 0.35], [1.5, 1.5, 1.7], metal);
                }
                if l2 {
                    let mut extra = Rng::new(lot.seed as u64 ^ 0x5eed_0e9);
                    let stone = o.mat("#e6e0d3", "concrete", 0.85, 0.0);
                    let dark = o.mat("#202224", "metal", 0.45, 0.0);
                    openings(&mut o, w, BAY, lot.floors - 1, wall, stone, dark, Trim::Shops, &mut extra);
                    // A cornice under the roof's cap; pilasters between the shop windows.
                    o.add(Kind::Box, [0.0, -0.3, h - 0.45], [w, 0.3, 0.45], stone);
                    o.add(Kind::Box, [0.0, -0.2, h - 0.62], [w, 0.2, 0.17], stone);
                    let pier = o.mat("#3a3c3f", "planks", 0.55, 0.0);
                    let bays = (w / BAY + 0.5) as u32;
                    for b in 0..=bays {
                        let x = (b as f32 * BAY - 0.14).clamp(0.0, w - 0.28);
                        o.add(Kind::Box, [x, -0.12, 0.0], [0.28, 0.12, BAY - 0.52], pier);
                    }
                    // A sign out over the pavement on half the shops, lit at night.
                    if extra.below(2) == 0 {
                        let blade = o.mat(pick(&mut extra, &["#f2f2f2", "#e04a3a", "#2e8fd0", "#f0b429"]), "plain", 0.5, 2.2);
                        let x = w - 0.6;
                        o.add(Kind::Box, [x, -1.15, BAY + 1.05], [0.05, 1.15, 0.05], dark);
                        o.add(Kind::Box, [x - 0.04, -1.05, BAY + 0.3], [0.13, 0.85, 0.65], blade);
                    }
                    // On the roof: machines, a pipe, a low wall at the front.
                    o.add(Kind::Box, [w * 0.55, d * 0.25, h + 0.35], [1.0, 0.8, 0.7], metal);
                    o.round(Kind::Cylinder, [w * 0.35, d * 0.7, h + 0.35], [0.25, 0.25, 1.2], metal, 8);
                    o.add(Kind::Box, [0.0, -0.15, h + 0.35], [w, 0.2, 0.55], stone);
                    if l4.on {
                        let slate = o.mat("#5f646b", "tiles", 0.8, 0.0);
                        let plain = o.same_colour(wall, "plaster");
                        let colour = o.mat("#2f3a40", "planks", 0.6, 0.0);
                        // Window kinds by style: arches, bays (an oriel over the shop), or shutters.
                        surrounds(&mut o, w, BAY, lot.floors - 1, [0, 3, 2, 0][l4.style as usize], wall, plain, stone, colour, slate, None);
                        match l4.style {
                            // A pitched roof of slates behind the parapet.
                            0 | 2 => o.add(Kind::Roof, [0.0, -0.05, h + 0.35], [w, d + 0.2, 2.4], slate),
                            // A water tank on legs.
                            _ => {
                                for (lx, ly) in [(0.0, 0.0), (1.6, 0.0), (0.0, 1.6), (1.6, 1.6)] {
                                    o.add(Kind::Box, [w * 0.7 + lx, d * 0.55 + ly, h + 0.35], [0.12, 0.12, 1.6], metal);
                                }
                                o.round(Kind::Cylinder, [w * 0.7 - 0.1, d * 0.55 - 0.1, h + 1.95], [1.9, 1.9, 1.8], metal, 12);
                                o.round(Kind::Cone, [w * 0.7 - 0.15, d * 0.55 - 0.15, h + 3.75], [2.0, 2.0, 0.6], metal, 12);
                            }
                        }
                    }
                }
            }
        }
        _ => {
            let wall = o.mat(pick(&mut rng, &["#a9bac7", "#c2bcb0", "#93a0ac", "#cfd3d6", "#b0a595"]), "windows", 0.6, 0.0);
            let lobby = o.mat("#2c3338", "shopfront", 0.3, 0.0);
            let cap = o.mat("#7d7f80", "concrete", 0.9, 0.0);
            let l2 = crate::level::get().look() && detail != 1;
            let l4 = Beyond::of(lot, detail);
            // Level 4: the top two floors of a tall office stand back, behind a terrace.
            let back = if l4.on && lot.floors >= 7 { 2.6 } else { 0.0 };
            let low = h - 2.0 * BAY;
            o.add(Kind::Box, [0.0, 0.0, 0.0], [w, d, BAY], lobby);
            if back > 0.0 {
                o.add(Kind::Box, [0.0, REC, BAY], [w, d - REC, low - BAY], wall);
                o.add(Kind::Box, [0.0, REC + back, low], [w, d - REC - back, h - low], wall);
            } else {
                o.add(Kind::Box, if l2 { [0.0, REC, BAY] } else { [0.0, 0.0, BAY] }, if l2 { [w, d - REC, h - BAY] } else { [w, d, h - BAY] }, wall);
            }
            let cap = if l2 { o.mat(["#7d7f80", "#6c6964", "#8e8a84", "#62666a", "#77706a"][(lot.seed % 5) as usize], "concrete", 0.9, 0.0) } else { cap };
            o.add(Kind::Box, [-0.2, back - 0.2, h], [w + 0.4, d - back + 0.4, 0.5], cap);
            if detail != 1 {
                let metal = o.mat("#9aa0a4", "metal", 0.4, 0.0);
                let dark = o.mat("#3a3f44", "metal", 0.4, 0.0);
                o.add(Kind::Box, [w * 0.5 - 2.4, -1.8, BAY - 0.25], [4.8, 1.8, 0.22], dark);
                o.add(Kind::Box, [w * 0.15, d * 0.2, h + 0.5], [2.2, 1.4, 1.1], metal);
                o.add(Kind::Box, [w * 0.55, d * 0.5, h + 0.5], [3.2, 3.2, 2.6], cap);
                o.add(Kind::Cylinder, [w * 0.8, d * 0.3, h + 0.5], [0.12, 0.12, 5.0], dark);
                if l2 {
                    let mut extra = Rng::new(lot.seed as u64 ^ 0x5eed_0e9);
                    let fin = o.mat("#c9ccce", "concrete", 0.7, 0.0);
                    if back > 0.0 {
                        openings(&mut o, w, BAY, lot.floors - 3, wall, fin, dark, Trim::Offices, &mut extra);
                        // The top floors' front, made where it would stand and moved back.
                        let mut top = Out { mesh: Mesh::default(), scene: &mut *o.scene, office: true };
                        openings(&mut top, w, low, 2, wall, fin, dark, Trim::Offices, &mut extra);
                        let m = top.mesh;
                        o.mesh.append(&m, &Xf::at([0.0, back, 0.0]), u32::MAX);
                        // The terrace's slab edge and its rail.
                        o.add(Kind::Box, [-0.2, -0.35, low], [w + 0.4, 0.35, 0.25], cap);
                        o.add(Kind::Box, [0.0, -0.25, low + 1.05], [w, 0.06, 0.06], dark);
                        let posts = (w / 1.6) as u32;
                        for k in 0..=posts {
                            o.add(Kind::Box, [(k as f32 * 1.6).min(w - 0.05), -0.24, low + 0.25], [0.05, 0.05, 0.8], dark);
                        }
                    } else {
                        openings(&mut o, w, BAY, lot.floors - 1, wall, fin, dark, Trim::Offices, &mut extra);
                    }
                    // A parapet round the roof, machines on it.
                    o.add(Kind::Box, [-0.2, back - 0.2, h + 0.5], [w + 0.4, 0.2, 0.9], cap);
                    // At level 4 the back parapet stands 2 cm into the lot behind: where a taller
                    // neighbour's side wall runs along the lot's back, the parapet's face lay in that
                    // wall's plane, and the two renderers broke the tie apart (two pixels at the roof).
                    o.add(Kind::Box, [-0.2, if l4.on { d + 0.02 } else { d }, h + 0.5], [w + 0.4, 0.2, 0.9], cap);
                    for k in 0..(2 + extra.below(3)) {
                        o.add(Kind::Box, [w * 0.1 + k as f32 * 2.1, d * 0.62, h + 0.5], [1.4, 1.1, 0.9], metal);
                    }
                }
            }
        }
    }
    o.mesh
}

/// What stands along one side of a block's pavement: the place and the way the road lies.
struct Kerbside {
    at: [f32; 2],
    /// Degrees: the model's +x after this turn points out over the road.
    yaw: f32,
}

fn kerbside(plan: &Plan, bx: u32, by: u32, every: f32, offset: f32, inset: f32) -> Vec<Kerbside> {
    let lo = plan.block_lo(bx, by);
    let [bw, bh] = plan.block;
    let out = PAVEMENT - inset;
    let mut v = Vec::new();
    let mut run = |length: f32, f: &dyn Fn(f32) -> Kerbside| {
        let mut s = offset;
        while s < length {
            v.push(f(s));
            s += every;
        }
    };
    run(bw, &|s| Kerbside { at: [lo[0] + s, lo[1] - out], yaw: 270.0 });
    run(bw, &|s| Kerbside { at: [lo[0] + bw - s, lo[1] + bh + out], yaw: 90.0 });
    run(bh, &|s| Kerbside { at: [lo[0] + bw + out, lo[1] + s], yaw: 0.0 });
    run(bh, &|s| Kerbside { at: [lo[0] - out, lo[1] + bh - s], yaw: 180.0 });
    v
}

/// The furniture of a kit, entered once in a scene.
pub struct Installed {
    pub lamp: Mesh,
    pub tree: Mesh,
    pub lamp_light: Option<([f32; 3], f32, [f32; 3])>,
    /// Models in `scene.models`: the first car (there are `CAR_COLORS.len()`), the first part of a person.
    pub car0: u32,
    pub person0: u32,
    pub person_parts: Vec<[f32; 3]>,
    /// How many sets of colors people come in (1 below level 3); each set is five models.
    pub person_variants: u32,
    /// Level 4 (part `skin`): people are one skinned model per set of colors (from `person0`),
    /// with these bones: each bone's parent (u32::MAX for the root) and the joint it turns about.
    pub skeleton: Option<Vec<(u32, [f32; 3], String)>>,
}

/// How near a joint a vertex must be, in metres, to belong to both bones there.
const BLEND: f32 = 0.12;

/// Level 4: each vertex of a skinned model gets its own bone (the part of its shape) and, near a
/// joint, the bone on the other side of it, weighted by how near (at most a half at the joint).
pub fn skin_weights(mesh: &mut Mesh, parents: &[u32], pivots: &[[f32; 3]]) {
    for v in &mut mesh.v {
        let b = v.owner as usize;
        // The joints of this bone: its own (shared with its parent) and its children's.
        let mut best: Option<(f32, u32)> = None;
        let mut consider = |pivot: [f32; 3], other: u32| {
            let d = crate::mesh::sub(v.p, pivot);
            let d = crate::mesh::dot(d, d).sqrt();
            if d < BLEND && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, other));
            }
        };
        if parents[b] != u32::MAX {
            consider(pivots[b], parents[b]);
        }
        for (c, &p) in parents.iter().enumerate() {
            if p as usize == b {
                consider(pivots[c], c as u32);
            }
        }
        v.owner = match best {
            Some((d, other)) => crate::scene::skin_code(b as u32, other, 0.5 * (1.0 - d / BLEND)),
            None => crate::scene::skin_code(b as u32, b as u32, 0.0),
        };
    }
}

/// The bones' places for a pose: each bone turned about its joint by (yaw, pitch, roll), after its
/// parent's place; the root moved up by `lift` first.
pub fn pose(skeleton: &[(u32, [f32; 3], String)], angles: &dyn Fn(&str) -> [f32; 3], lift: f32) -> Vec<Xf> {
    let mut out: Vec<Xf> = Vec::with_capacity(skeleton.len());
    for (parent, pivot, name) in skeleton {
        let a = angles(name);
        let local = Xf::turn(a[0], a[1], a[2]).about(*pivot);
        let place = if *parent == u32::MAX { Xf::at([0.0, 0.0, lift]).after(&local) } else { out[*parent as usize].after(&local) };
        out.push(place);
    }
    out
}

/// Level 4: a walk by rule at a point of its stride (`phase` in turns). The legs swing from the
/// hips and bend at the knee as they come forward; the arms swing against the legs and bend at the
/// elbow; the shoulders turn against the hips; the body rises twice a stride and sways.
pub fn walk(skeleton: &[(u32, [f32; 3], String)], phase: f32) -> Vec<Xf> {
    let (s, c) = crate::mesh::sc(phase * 360.0);
    let (s2, c2) = crate::mesh::sc(phase * 720.0);
    let _ = s2;
    let angles = |name: &str| -> [f32; 3] {
        let side = if name.ends_with("_l") { 1.0 } else { -1.0 };
        let (ls, lc) = (s * side, c * side);
        match name {
            "body" => [0.0, 0.0, 2.0 * s],
            "spine" => [5.0 * s, 3.0, 0.0],
            "head" => [-4.0 * s, -2.0, 0.0],
            "thigh_l" | "thigh_r" => [0.0, -24.0 * ls, 0.0],
            "shin_l" | "shin_r" => [0.0, 6.0 + 32.0 * lc.max(0.0), 0.0],
            "foot_l" | "foot_r" => [0.0, -8.0 * lc.max(0.0) + 6.0 * ls, 0.0],
            "arm_l" | "arm_r" => [0.0, 18.0 * ls, 0.0],
            "fore_l" | "fore_r" => [0.0, -(12.0 + 10.0 * (-ls).max(0.0)), 0.0],
            _ => [0.0; 3],
        }
    };
    pose(skeleton, &angles, 0.02 * c2)
}

/// Level 4: standing by rule (`t` in seconds): breathing, the weight moving from foot to foot, the
/// head turning slowly, the arms hanging a little out from the body, the knees soft.
pub fn idle(skeleton: &[(u32, [f32; 3], String)], t: f32) -> Vec<Xf> {
    let (breathe, _) = crate::mesh::sc(t * 100.0);
    let (shift, _) = crate::mesh::sc(t * 51.0);
    let (look, _) = crate::mesh::sc(t * 40.0);
    let angles = |name: &str| -> [f32; 3] {
        match name {
            "body" => [0.0, 0.0, 2.0 * shift],
            "spine" => [0.0, 1.0 + 1.2 * breathe, -1.5 * shift],
            "head" => [10.0 * look, 0.0, 0.0],
            "arm_l" => [0.0, -2.0, 5.0],
            "arm_r" => [0.0, -2.0, -5.0],
            "fore_l" | "fore_r" => [0.0, -10.0, 0.0],
            "shin_l" | "shin_r" => [0.0, 3.0, 0.0],
            "thigh_l" | "thigh_r" => [0.0, -1.5, 0.0],
            _ => [0.0; 3],
        }
    };
    pose(skeleton, &angles, -0.005)
}

/// Level 3: people's top, trousers, skin and hair (the first four materials of the person's text).
pub const PEOPLE: [[&str; 4]; 6] = [
    ["#3b6ea8", "#2d3038", "#d8a987", "#3a2a1e"],
    ["#a8322e", "#3a4a5e", "#8d5a3b", "#1a1412"],
    ["#e8e2d4", "#5a4a3a", "#f0c8a8", "#c9a46a"],
    ["#2f5a3c", "#222428", "#c08a64", "#4a3020"],
    ["#6a4a8a", "#2a3a5a", "#5a3a28", "#101010"],
    ["#c9a227", "#3d3d40", "#e0b090", "#6a4a2a"],
];

pub const CAR_COLORS: [&str; 6] = ["#b3272d", "#2c4f8c", "#d8d8d4", "#2a2d31", "#3c7a56", "#c9a227"];

/// Level 4 (part `leaves`): the tree's trunk and boughs, and in place of its lumps of leaves about
/// a hundred cards of leaves, cut out by their texture, around the same crown. Each card is two
/// faces back to back; every corner takes the crown's outward direction as its normal, so the
/// crown is lit as one round mass with ragged edges.
fn leafy_tree(scene: &mut Scene, model: &Model) -> Mesh {
    let leaves = crate::tex::index("leaves").expect("the leaves' layer") as u32;
    let mut bare = model.clone();
    bare.shapes.retain(|s| bare.materials[s.mat as usize].texture != leaves);
    let mut mesh = install(scene, &bare);
    let layer = crate::tex::LEAFCARD as u32;
    let light = scene.material(&Material { color: [118, 160, 84], texture: layer, rough: 0.9, glow: 0.0 });
    let dark = scene.material(&Material { color: [84, 124, 62], texture: layer, rough: 0.9, glow: 0.0 });
    let (centre, radii) = ([-0.4f32, -0.3, 5.6], [2.7f32, 2.9, 2.0]);
    let n = 112;
    let half = crate::tex::CARD / 2.0;
    for k in 0..n {
        let h = crate::tex::hash(k, 3, 977);
        // Spread over the crown by the golden angle, some cards inside it.
        let z = 1.0 - 2.0 * (k as f32 + 0.5) / n as f32;
        let ring = (1.0 - z * z).max(0.0).sqrt();
        let (s, c) = crate::mesh::sc(k as f32 * 137.508);
        let dir = [ring * c, ring * s, z];
        let depth = 0.55 + (h % 46) as f32 / 100.0;
        let p = [centre[0] + dir[0] * radii[0] * depth, centre[1] + dir[1] * radii[1] * depth, centre[2] + dir[2] * radii[2] * depth];
        // The card faces out, tilted and turned in its plane by the hash.
        let (ts, _) = crate::mesh::sc(((h >> 8) % 60) as f32 - 30.0);
        let fwd = crate::mesh::norm([dir[0] + ts * 0.4, dir[1] - ts * 0.3, dir[2] + 0.2]);
        let up = if fwd[2].abs() > 0.95 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
        let u0 = crate::mesh::norm(crate::mesh::cross(up, fwd));
        let v0 = crate::mesh::cross(fwd, u0);
        let (rs, rc) = crate::mesh::sc(((h >> 16) % 360) as f32);
        let u = [u0[0] * rc + v0[0] * rs, u0[1] * rc + v0[1] * rs, u0[2] * rc + v0[2] * rs];
        let v = crate::mesh::cross(fwd, u);
        let at = |a: f32, b: f32| [p[0] + (u[0] * a + v[0] * b) * half, p[1] + (u[1] * a + v[1] * b) * half, p[2] + (u[2] * a + v[2] * b) * half];
        let corners = [(at(-1.0, -1.0), [0.0, 0.0]), (at(1.0, -1.0), [1.0, 0.0]), (at(1.0, 1.0), [1.0, 1.0]), (at(-1.0, 1.0), [0.0, 1.0])];
        let mat = if depth < 0.75 { dark } else { light };
        for back in [false, true] {
            let base = mesh.v.len() as u32;
            for (p, uv) in corners {
                mesh.v.push(crate::mesh::Vertex { p, n: dir, uv, mat, owner: 0 });
            }
            // u x v is the card's face: front faces wound that way, back faces the other.
            if back {
                mesh.i.extend([base, base + 2, base + 1, base, base + 3, base + 2]);
            } else {
                mesh.i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
    }
    mesh
}

pub fn install_kit(scene: &mut Scene, kit: &Kit) -> Installed {
    let lamp = install(scene, &kit.lamp);
    let tree = if crate::level::get().has(crate::level::LEAVES) { leafy_tree(scene, &kit.tree) } else { install(scene, &kit.tree) };
    let car0 = scene.models.len() as u32;
    for (k, c) in CAR_COLORS.iter().enumerate() {
        // Level 3: every other color is the second body.
        let mut car = match &kit.car2 {
            Some(two) if k % 2 == 1 => two.clone(),
            _ => kit.car.clone(),
        };
        let paint = car.materials[0].color;
        for m in &mut car.materials {
            if m.color == paint {
                m.color = color(c).expect("a color");
            }
        }
        let mesh = install(scene, &car);
        scene.models.push(mesh);
    }
    let person0 = scene.models.len() as u32;
    let variants = if crate::level::get().models() { PEOPLE.len() } else { 1 };
    let skinned = crate::level::get().has(crate::level::SKIN);
    let pivots: Vec<[f32; 3]> = kit.person.parts.iter().map(|p| p.1).collect();
    for set in PEOPLE.iter().take(variants) {
        let mut person = kit.person.clone();
        if variants > 1 {
            let first: Vec<[u8; 3]> = person.materials.iter().map(|m| m.color).collect();
            for m in &mut person.materials {
                if let Some(k) = first.iter().take(4).position(|c| *c == m.color) {
                    m.color = color(set[k]).expect("a color");
                }
            }
        }
        if skinned {
            // One mesh, every vertex on its bones.
            let mut mesh = install(scene, &person);
            skin_weights(&mut mesh, &person.parents, &pivots);
            scene.models.push(mesh);
        } else {
            let parts = install_parts(scene, &person);
            scene.models.extend(parts);
        }
    }
    let skeleton = skinned.then(|| kit.person.parts.iter().enumerate().map(|(k, p)| (kit.person.parents[k], p.1, p.0.clone())).collect());
    Installed { lamp, tree, lamp_light: kit.lamp.light, car0, person0, person_parts: pivots, person_variants: variants as u32, skeleton }
}

/// One block: its slab, its buildings, its lamps and trees, as one mesh. Lamps' lights are
/// added to `lamps`.
pub fn block(plan: &Plan, scene: &mut Scene, kit: &Installed, bx: u32, by: u32, detail: u32, lamps: &mut Vec<Lamp>) -> Chunk {
    let lo = plan.block_lo(bx, by);
    let [bw, bh] = plan.block;
    let zone = plan.zone(bx, by);
    let mut mesh = Mesh::default();
    let ground = {
        let mut o = Out { mesh: Mesh::default(), scene, office: false };
        let pavers = o.mat("#bdb8ae", "pavers", 0.9, 0.0);
        o.add(Kind::Box, [lo[0] - PAVEMENT, lo[1] - PAVEMENT, -0.3], [bw + 2.0 * PAVEMENT, bh + 2.0 * PAVEMENT, 0.3 + KERB], pavers);
        if zone == Zone::Park {
            let grass = o.mat("#5f9440", "grass", 1.0, 0.0);
            o.add(Kind::Box, [lo[0] + 1.0, lo[1] + 1.0, KERB], [bw - 2.0, bh - 2.0, 0.05], grass);
            if crate::level::get().look() && detail != 1 {
                // Level 2: paths across the park, crossing in its middle.
                let path = o.mat("#b8a684", "dirt", 1.0, 0.0);
                o.add(Kind::Box, [lo[0] + 1.0, lo[1] + bh / 2.0 - 1.5, KERB], [bw - 2.0, 3.0, 0.07], path);
                o.add(Kind::Box, [lo[0] + bw / 2.0 - 1.5, lo[1] + 1.0, KERB], [3.0, bh / 2.0 - 2.5, 0.07], path);
                o.add(Kind::Box, [lo[0] + bw / 2.0 - 1.5, lo[1] + bh / 2.0 + 1.5, KERB], [3.0, bh / 2.0 - 2.5, 0.07], path);
            }
        } else if zone == Zone::Rowhouses {
            let grass = o.mat("#6c9a4a", "grass", 1.0, 0.0);
            o.add(Kind::Box, [lo[0] + 3.0 * BAY, lo[1] + 3.0 * BAY, KERB], [bw - 6.0 * BAY, bh - 6.0 * BAY, 0.04], grass);
        }
        o.mesh
    };
    let owner = scene.owner(format!("ground of block {bx}.{by}"));
    mesh.append(&ground, &Xf::ID, owner - 1);
    for (n, lot) in lots(plan, bx, by).iter().enumerate() {
        let b = building(scene, lot, detail);
        let owner = scene.owner(format!("{:?} {bx}.{by}.{n}", lot.zone).to_lowercase());
        mesh.append(&b, &lot.xf(), owner - 1);
    }
    for (n, k) in kerbside(plan, bx, by, 25.6, 6.4, 0.7).iter().enumerate() {
        let xf = Xf::yaw_at(k.yaw, [k.at[0], k.at[1], KERB]);
        if let Some((at, radius, c)) = kit.lamp_light {
            lamps.push(Lamp { pos: xf.point(at), radius, color: c });
        }
        if detail != 1 {
            let owner = scene.owner(format!("lamp {bx}.{by}.{n}"));
            mesh.append(&kit.lamp, &xf, owner - 1);
        }
    }
    let mut rng = plan.rng(bx, by, 2);
    let tree = |mesh: &mut Mesh, scene: &mut Scene, at: [f32; 2], rng: &mut Rng, n: usize| {
        let k = 0.8 + rng.below(50) as f32 / 100.0;
        let mut xf = Xf::yaw_at(rng.below(360) as f32, [at[0], at[1], KERB]);
        for row in &mut xf.m {
            for v in row {
                *v *= k;
            }
        }
        let owner = scene.owner(format!("tree {bx}.{by}.{n}"));
        if detail != 1 || n % 2 == 0 {
            mesh.append(&kit.tree, &xf, owner - 1);
        }
    };
    if zone == Zone::Park {
        for n in 0..16 {
            let at = [lo[0] + 5.0 + rng.below((bw - 10.0) as u32) as f32, lo[1] + 5.0 + rng.below((bh - 10.0) as u32) as f32];
            tree(&mut mesh, scene, at, &mut rng, n);
        }
    } else if zone != Zone::Offices {
        for (n, k) in kerbside(plan, bx, by, 25.6, 19.2, 0.9).iter().enumerate() {
            if rng.below(4) != 0 {
                tree(&mut mesh, scene, k.at, &mut rng, n);
            }
        }
    }
    if crate::level::get().has(crate::level::BUILDINGS) && detail == 0 && matches!(zone, Zone::Shops | Zone::Offices) {
        let towers = turrets(plan, scene, bx, by);
        let owner = scene.owner(format!("corner towers {bx}.{by}"));
        mesh.append(&towers, &Xf::ID, owner - 1);
    }
    if crate::level::get().look() && detail != 1 {
        let things = street_things(plan, scene, bx, by);
        let owner = scene.owner(format!("street things {bx}.{by}"));
        mesh.append(&things, &Xf::ID, owner - 1);
    }
    let (clo, chi) = mesh.bounds();
    Chunk { mesh, lo: clo, hi: chi, band: 0 }
}

/// Level 4: a turret at each corner of a block of shops or offices, a floor higher than the
/// building it stands on, eight-sided, with the facade's windows and a roof of copper.
fn turrets(plan: &Plan, scene: &mut Scene, bx: u32, by: u32) -> Mesh {
    let lo = plan.block_lo(bx, by);
    let [bw, bh] = plan.block;
    let lots = lots(plan, bx, by);
    let mut o = Out { mesh: Mesh::default(), scene, office: false };
    let wall = o.mat("#d6cdbd", "windows", 0.85, 0.0);
    let copper = o.mat("#5f8f7f", "metal", 0.45, 0.0);
    let stone = o.mat("#e3ddd0", "concrete", 0.85, 0.0);
    let r = 3.1;
    for (cx, cy) in [(lo[0] + 2.4, lo[1] + 2.4), (lo[0] + bw - 2.4, lo[1] + 2.4), (lo[0] + 2.4, lo[1] + bh - 2.4), (lo[0] + bw - 2.4, lo[1] + bh - 2.4)] {
        // The floors of the building whose ground holds the turret's middle.
        let floors = lots.iter().find(|l| {
            let (m, half) = l.rect();
            (cx - m[0]).abs() <= half[0] && (cy - m[1]).abs() <= half[1]
        });
        let Some(lot) = floors else { continue };
        let h = (lot.floors + 1) as f32 * BAY;
        o.round(Kind::Cylinder, [cx - r, cy - r, KERB], [2.0 * r, 2.0 * r, h], wall, 8);
        o.round(Kind::Cylinder, [cx - r - 0.25, cy - r - 0.25, KERB + h], [2.0 * r + 0.5, 2.0 * r + 0.5, 0.45], stone, 8);
        o.round(Kind::Cone, [cx - r - 0.1, cy - r - 0.1, KERB + h + 0.45], [2.0 * r + 0.2, 2.0 * r + 0.2, 4.8], copper, 8);
    }
    o.mesh
}

/// Level 2: what stands on a block's pavement besides lamps and trees, made by rule: kerb stones,
/// the soil round each tree, bins, benches by the shops, bollards and traffic lights at corners.
fn street_things(plan: &Plan, scene: &mut Scene, bx: u32, by: u32) -> Mesh {
    let lo = plan.block_lo(bx, by);
    let [bw, bh] = plan.block;
    let zone = plan.zone(bx, by);
    let mut o = Out { mesh: Mesh::default(), scene, office: false };
    let kerb = o.mat("#c4c1b9", "granite", 0.8, 0.0);
    let soil = o.mat("#4a3b2c", "dirt", 1.0, 0.0);
    let iron = o.mat("#26292c", "metal", 0.45, 0.0);
    let bin = o.mat("#2e4436", "metal", 0.5, 0.0);
    let wood = o.mat("#8a6440", "planks", 0.7, 0.0);
    let (x0, y0, x1, y1) = (lo[0] - PAVEMENT, lo[1] - PAVEMENT, lo[0] + bw + PAVEMENT, lo[1] + bh + PAVEMENT);
    // Kerb stones on the pavement's edge, a little proud of it.
    let (kw, kz, kh) = (0.22, -0.3, 0.3 + KERB + 0.006);
    o.add(Kind::Box, [x0 - 0.01, y0 - 0.01, kz], [x1 - x0 + 0.02, kw, kh], kerb);
    o.add(Kind::Box, [x0 - 0.01, y1 - kw + 0.01, kz], [x1 - x0 + 0.02, kw, kh], kerb);
    o.add(Kind::Box, [x0 - 0.01, y0 - 0.01 + kw, kz], [kw, y1 - y0 - 2.0 * kw + 0.02, kh], kerb);
    o.add(Kind::Box, [x1 - kw + 0.01, y0 - 0.01 + kw, kz], [kw, y1 - y0 - 2.0 * kw + 0.02, kh], kerb);
    // The soil round each street tree: the trees' own draw, made again from the same numbers.
    if zone != Zone::Park && zone != Zone::Offices {
        let mut rng = plan.rng(bx, by, 2);
        for k in kerbside(plan, bx, by, 25.6, 19.2, 0.9) {
            if rng.below(4) != 0 {
                rng.below(50);
                rng.below(360);
                o.add(Kind::Box, [k.at[0] - 0.7, k.at[1] - 0.7, KERB], [1.4, 1.4, 0.012], soil);
                for (at, size) in [([-0.78, -0.78], [1.56, 0.08]), ([-0.78, 0.7], [1.56, 0.08]), ([-0.78, -0.7], [0.08, 1.4]), ([0.7, -0.7], [0.08, 1.4])] {
                    o.add(Kind::Box, [k.at[0] + at[0], k.at[1] + at[1], KERB], [size[0], size[1], 0.03], kerb);
                }
            }
        }
    }
    let mut rng = plan.rng(bx, by, 4);
    // A bin by every second lamp, a little along the street.
    for (n, k) in kerbside(plan, bx, by, 25.6, 6.4, 0.7).iter().enumerate() {
        if n % 2 == 1 {
            continue;
        }
        let (s, c) = crate::mesh::sc(k.yaw + 90.0);
        let p = [k.at[0] + c * 1.2, k.at[1] + s * 1.2];
        o.round(Kind::Cylinder, [p[0] - 0.28, p[1] - 0.28, KERB], [0.56, 0.56, 0.92], bin, 12);
        o.round(Kind::Cylinder, [p[0] - 0.31, p[1] - 0.31, KERB + 0.92], [0.62, 0.62, 0.06], iron, 12);
    }
    // Benches along the shops, facing the road.
    if zone == Zone::Shops {
        for k in kerbside(plan, bx, by, 25.6, 12.8, 1.6) {
            if rng.below(3) == 0 {
                continue;
            }
            let xf = Xf::yaw_at(k.yaw, [k.at[0], k.at[1], KERB]);
            let mut b = Out { mesh: Mesh::default(), scene: o.scene, office: false };
            b.add(Kind::Box, [-0.25, -0.85, 0.42], [0.45, 1.7, 0.06], wood);
            b.add(Kind::Box, [-0.3, -0.85, 0.5], [0.06, 1.7, 0.42], wood);
            for y in [-0.8, 0.72] {
                b.add(Kind::Box, [-0.3, y, 0.0], [0.5, 0.08, 0.42], iron);
            }
            let m = b.mesh;
            o.mesh.append(&m, &xf, u32::MAX);
        }
    }
    // Bollards by the crossings, and a traffic light at each corner.
    let corners = [([x0, y0], 0.0), ([x1, y0], 90.0), ([x1, y1], 180.0), ([x0, y1], 270.0)];
    let lit = rng.below(2);
    for (k, (at, yaw)) in corners.iter().enumerate() {
        let xf = Xf::yaw_at(*yaw, [at[0], at[1], KERB]);
        let mut t = Out { mesh: Mesh::default(), scene: o.scene, office: false };
        for (x, y) in [(0.45, 3.8), (0.45, 5.2), (3.8, 0.45), (5.2, 0.45)] {
            t.round(Kind::Cylinder, [x - 0.08, y - 0.08, 0.0], [0.16, 0.16, 0.9], iron, 10);
        }
        // Red on two corners and green on the other two; the lamp that is lit glows.
        let red_on = (k as u32 + lit) % 2 == 0;
        let red = t.mat(if red_on { "#ff2a1a" } else { "#3a1210" }, "plain", 0.3, if red_on { 5.0 } else { 0.0 });
        let amber = t.mat("#3a2a0c", "plain", 0.3, 0.0);
        let green = t.mat(if red_on { "#0c3a1c" } else { "#20ff6a" }, "plain", 0.3, if red_on { 0.0 } else { 5.0 });
        t.round(Kind::Cylinder, [0.55, 0.55, 0.0], [0.13, 0.13, 3.3], iron, 8);
        t.add(Kind::Box, [0.46, 0.46, 3.3], [0.32, 0.32, 0.95], iron);
        for (j, m) in [red, amber, green].iter().enumerate() {
            let z = 3.95 - j as f32 * 0.29;
            t.add(Kind::Box, [0.42, 0.53, z], [0.04, 0.18, 0.18], *m);
            t.add(Kind::Box, [0.53, 0.42, z], [0.18, 0.04, 0.18], *m);
        }
        let m = t.mesh;
        o.mesh.append(&m, &xf, u32::MAX);
    }
    o.mesh
}

/// The roads: asphalt under everything, lines along the streets, stripes where people cross.
pub fn roads(plan: &Plan, scene: &mut Scene) -> Chunk {
    let [sx, sy] = plan.size();
    let [px, py] = plan.pitch();
    let mut o = Out { mesh: Mesh::default(), scene, office: false };
    let asphalt = o.mat("#4a4c50", "asphalt", 0.75, 0.0);
    let land = o.mat("#77804f", "grass", 1.0, 0.0);
    let line = o.mat("#e6e2d4", "plain", 0.8, 0.0);
    o.add(Kind::Box, [-1500.0, -1500.0, -0.6], [sx + 3000.0, sy + 3000.0, 0.5], land);
    o.add(Kind::Box, [-4.0, -4.0, -0.4], [sx + 8.0, sy + 8.0, 0.4], asphalt);
    let road = plan.street - 2.0 * PAVEMENT;
    for i in 0..=plan.blocks[0] {
        let x = i as f32 * px;
        for j in 0..plan.blocks[1] {
            let y0 = j as f32 * py + plan.street / 2.0;
            let mut s = 4.0;
            while s + 3.0 < plan.block[1] {
                o.add(Kind::Box, [x - 0.07, y0 + s, 0.0], [0.14, 3.0, 0.012], line);
                s += 9.0;
            }
            // Stripes to cross by, at both ends of the block.
            for end in [y0 + 0.6, y0 + plan.block[1] - 3.0] {
                let mut k = -road / 2.0 + 0.4;
                while k + 0.5 < road / 2.0 {
                    o.add(Kind::Box, [x + k, end, 0.0], [0.5, 2.4, 0.012], line);
                    k += 1.0;
                }
            }
        }
    }
    for j in 0..=plan.blocks[1] {
        let y = j as f32 * py;
        for i in 0..plan.blocks[0] {
            let x0 = i as f32 * px + plan.street / 2.0;
            let mut s = 4.0;
            while s + 3.0 < plan.block[0] {
                o.add(Kind::Box, [x0 + s, y - 0.07, 0.0], [3.0, 0.14, 0.012], line);
                s += 9.0;
            }
            for end in [x0 + 0.6, x0 + plan.block[0] - 3.0] {
                let mut k = -road / 2.0 + 0.4;
                while k + 0.5 < road / 2.0 {
                    o.add(Kind::Box, [end, y + k, 0.0], [2.4, 0.5, 0.012], line);
                    k += 1.0;
                }
            }
        }
    }
    if crate::level::get().look() {
        // Level 2: covers in the road and drains at its edges.
        let iron = o.mat("#3a3b3c", "metal", 0.5, 0.0);
        let half = road / 2.0;
        for i in 0..=plan.blocks[0] {
            let x = i as f32 * px;
            for j in 0..plan.blocks[1] {
                let y0 = j as f32 * py + plan.street / 2.0;
                o.round(Kind::Cylinder, [x + 1.2, y0 + 17.0, 0.0], [0.7, 0.7, 0.014], iron, 16);
                let mut s = 6.0;
                while s < plan.block[1] - 4.0 {
                    o.add(Kind::Box, [x - half + 0.05, y0 + s, 0.0], [0.35, 0.7, 0.01], iron);
                    o.add(Kind::Box, [x + half - 0.4, y0 + s + 7.0, 0.0], [0.35, 0.7, 0.01], iron);
                    s += 18.0;
                }
            }
        }
        for j in 0..=plan.blocks[1] {
            let y = j as f32 * py;
            for i in 0..plan.blocks[0] {
                let x0 = i as f32 * px + plan.street / 2.0;
                o.round(Kind::Cylinder, [x0 + 23.0, y - 1.9, 0.0], [0.7, 0.7, 0.014], iron, 16);
                let mut s = 6.0;
                while s < plan.block[0] - 4.0 {
                    o.add(Kind::Box, [x0 + s, y - half + 0.05, 0.0], [0.7, 0.35, 0.01], iron);
                    o.add(Kind::Box, [x0 + s + 7.0, y + half - 0.4, 0.0], [0.7, 0.35, 0.01], iron);
                    s += 18.0;
                }
            }
        }
    }
    let mut mesh = o.mesh;
    let owner = scene.owner("roads");
    for v in &mut mesh.v {
        v.owner = owner - 1;
    }
    let (lo, hi) = mesh.bounds();
    Chunk { mesh, lo, hi, band: 0 }
}

/// The five moving parts of a walking person at a point of its stride (`phase` in turns).
pub fn person(kit: &Installed, at: [f32; 3], yaw: f32, phase: f32, owner: u32) -> [Inst; 5] {
    let body = Xf::yaw_at(yaw, at);
    let (s, _) = crate::mesh::sc(phase * 360.0);
    let swing = 32.0 * s;
    let first = kit.person0 + (owner % kit.person_variants.max(1)) * 5;
    let part = |k: usize, angle: f32| Inst { model: first + k as u32, xf: body.after(&Xf::turn(0.0, angle, 0.0).about(kit.person_parts[k])), owner };
    [part(0, 0.0), part(1, swing), part(2, -swing), part(3, -swing * 0.8), part(4, swing * 0.8)]
}

/// The whole district as a scene: every block, the roads, parked cars and people.
pub fn build(plan: &Plan, kit: &Kit, detail: u32) -> Scene {
    build_with(plan, kit, detail).0
}

/// [`build`], and the kit as entered in the scene (to pose more people later).
pub fn build_with(plan: &Plan, kit: &Kit, detail: u32) -> (Scene, Installed) {
    let mut scene = Scene::default();
    let installed = install_kit(&mut scene, kit);
    let mut lamps = Vec::new();
    let r = roads(plan, &mut scene);
    scene.chunks.push(r);
    let by_distance = crate::level::get().has(crate::level::DISTANCE) && detail == 0;
    for by in 0..plan.blocks[1] {
        for bx in 0..plan.blocks[0] {
            if !by_distance {
                let c = block(plan, &mut scene, &installed, bx, by, detail, &mut lamps);
                scene.chunks.push(c);
                continue;
            }
            // Level 4: the block three times, near (detail 0), full (2) and bare (1), each drawn
            // only at its distance; the three name their things alike, so an owner is one thing.
            let start = scene.owners.len();
            let mut near = block(plan, &mut scene, &installed, bx, by, 0, &mut lamps);
            let named = scene.owners.clone();
            near.band = 1;
            scene.chunks.push(near);
            for (detail, band) in [(2, 2), (1, 3)] {
                scene.owners.truncate(start);
                let mut c = block(plan, &mut scene, &installed, bx, by, detail, &mut Vec::new());
                c.band = band;
                scene.chunks.push(c);
            }
            scene.owners = named;
        }
    }
    for by in 0..plan.blocks[1] {
        for bx in 0..plan.blocks[0] {
            let mut rng = plan.rng(bx, by, 3);
            // Parked cars: on the road, beside the kerb, nose along the street.
            for k in kerbside(plan, bx, by, 6.2, 9.0, -1.1) {
                if rng.below(100) < 38 {
                    let owner = scene.owner("parked car");
                    let model = installed.car0 + rng.below(CAR_COLORS.len() as u32);
                    scene.insts.push(Inst { model, xf: Xf::yaw_at(k.yaw + 90.0, [k.at[0], k.at[1], 0.0]), owner: owner - 1 });
                }
            }
            for k in kerbside(plan, bx, by, 11.0, 3.0, PAVEMENT - 1.5) {
                if rng.below(100) < 45 {
                    let owner = scene.owner("person");
                    let phase = rng.below(100) as f32 / 100.0;
                    let yaw = k.yaw + if rng.below(2) == 0 { 90.0 } else { 270.0 };
                    match &installed.skeleton {
                        // Level 4: one skinned copy; two in three walk, the others stand.
                        Some(sk) => {
                            let at = [k.at[0], k.at[1], KERB];
                            let model = installed.person0 + (owner - 1) % installed.person_variants;
                            let pose = if (owner - 1) % 3 == 0 { idle(sk, phase * 7.0) } else { walk(sk, phase) };
                            scene.poses.resize(scene.insts.len(), None);
                            scene.insts.push(Inst { model, xf: Xf::yaw_at(yaw, at), owner: owner - 1 });
                            scene.poses.push(Some(pose));
                        }
                        None => scene.insts.extend(person(&installed, [k.at[0], k.at[1], KERB], yaw, phase, owner - 1)),
                    }
                }
            }
        }
    }
    let [sx, sy] = plan.size();
    scene.grid = LampGrid::build(&lamps, [0.0, 0.0], [sx, sy], 16.0);
    scene.lamps = lamps;
    (scene, installed)
}

/// The cameras the spikes look through.
pub const CAMERAS: [&str; 3] = ["street", "corner", "roof"];

pub fn camera(plan: &Plan, name: &str, w: u32, h: u32) -> Option<Camera> {
    let [px, py] = plan.pitch();
    Some(match name {
        "street" => Camera::look_at([px * 1.05, py * 2.0 - 1.6, 1.7], [px * 3.2, py * 2.0 + 1.5, 5.5], 0.5, w, h),
        "corner" => Camera::look_at([px * 2.0 + 2.5, py * 2.0 - 2.0, 9.0], [px * 2.6, py * 2.65, 6.0], 0.5, w, h),
        "roof" => Camera::look_at([px * 0.4, py * 0.3, 62.0], [px * 3.0, py * 2.8, 0.0], 0.5, w, h),
        _ => return None,
    })
}

pub fn time_of_day(name: &str) -> Option<crate::scene::Env> {
    use crate::scene::Env;
    let level = crate::level::get();
    if level.look() {
        let mut env = match name {
            "day" => Env::day2(),
            "dusk" => Env::dusk2(),
            "night" => Env::night2(),
            // Level 4: a night after rain.
            "wet" if level.n >= 4 => Env { flags: Env::night2().flags | crate::scene::WET, wet: 1.0, ..Env::night2() },
            _ => return None,
        };
        if level.has(crate::level::REFLECT) {
            env.flags |= crate::scene::REFLECT;
        }
        if level.has(crate::level::WEAR) {
            env.flags |= crate::scene::WEAR;
        }
        if level.has(crate::level::LIGHT) {
            env.flags |= crate::scene::LIGHT;
        }
        return Some(env);
    }
    Some(match name {
        "day" => crate::scene::Env::day(),
        "dusk" => crate::scene::Env::dusk(),
        "night" => crate::scene::Env::night(),
        _ => return None,
    })
}
