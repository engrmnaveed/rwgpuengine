//! A district from a few lines of text: streets on a grid, blocks of lots, a rule per zone for
//! what stands on a lot, lamps and trees along the pavements, parked cars, people.
//!
//! Every block is made from the plan and the block's own two numbers alone, so any block can be
//! made (or made again) without its neighbours: that is what lets a large world stream.
use crate::mesh::{Kind, Mesh, Shape, Xf};
use crate::modeltext::{Material, Model, Problem, Value, color, nums, parse_tables};
use crate::scene::{Camera, Chunk, Inst, Lamp, LampGrid, Scene};
use crate::tex::TEXTURES;
use rwgpuengine_core::rng::Rng;

pub const DISTRICT: &str = include_str!("../../models/district.toml");
pub const LAMP: &str = include_str!("../../models/lamp.toml");
pub const TREE: &str = include_str!("../../models/tree.toml");
pub const CAR: &str = include_str!("../../models/car.toml");
pub const PERSON: &str = include_str!("../../models/person.toml");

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
}

impl Kit {
    pub fn standard() -> Kit {
        let m = |t: &str| Model::parse(t).expect("the spike's own model");
        Kit { lamp: m(LAMP), tree: m(TREE), car: m(CAR), person: m(PERSON) }
    }
    /// The four models from a folder that holds `car.toml`, `lamp.toml`, `tree.toml` and
    /// `person.toml` (the person with parts leg_l, leg_r, arm_l, arm_r, in that order).
    pub fn from_dir(dir: &str) -> Result<Kit, String> {
        let m = |name: &str| {
            let path = format!("{dir}/{name}.toml");
            let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {path}: {e}"))?;
            Model::parse(&text).map_err(|p| format!("{path}:{}: {}", p.line, p.message))
        };
        Ok(Kit { lamp: m("lamp")?, tree: m("tree")?, car: m("car")?, person: m("person")? })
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
}

impl Out<'_> {
    fn mat(&mut self, hex: &str, texture: &str, rough: f32, glow: f32) -> u32 {
        let texture = TEXTURES.iter().position(|(n, _)| *n == texture).expect("a texture of the list") as u32;
        self.scene.material(&Material { color: color(hex).expect("a color"), texture, rough, glow })
    }
    fn add(&mut self, kind: Kind, at: [f32; 3], size: [f32; 3], mat: u32) {
        self.turned(kind, at, size, mat, [0.0; 3]);
    }
    fn turned(&mut self, kind: Kind, at: [f32; 3], size: [f32; 3], mat: u32, turn: [f32; 3]) {
        let tile = TEXTURES[self.scene.materials[mat as usize].texture as usize].1;
        self.mesh.shape(&Shape { kind, at, size, turn, mat, sides: 10, outline: Vec::new(), part: 0 }, tile);
    }
}

fn pick<'a>(rng: &mut Rng, list: &[&'a str]) -> &'a str {
    list[rng.below(list.len() as u32) as usize]
}

/// One building in its own space: the front is the plane y = 0 and looks toward -y.
/// `detail` 0 is the whole building, 1 the bare volumes for far away.
fn building(scene: &mut Scene, lot: &Lot, detail: u32) -> Mesh {
    let mut o = Out { mesh: Mesh::default(), scene };
    let mut rng = Rng::new(lot.seed as u64);
    let (w, d) = (lot.width, lot.depth);
    let h = lot.floors as f32 * BAY;
    match lot.zone {
        Zone::Rowhouses => {
            let wall = o.mat(pick(&mut rng, &["#d9c7a8", "#c98f72", "#e2dccb", "#b98068", "#d0b48c", "#a9b4bb", "#e6d3b3"]), "windows", 0.9, 0.0);
            let roof = o.mat(pick(&mut rng, &["#9a5342", "#5f646b", "#84463a"]), "tiles", 0.8, 0.0);
            let door_bay = rng.below((w / BAY) as u32) as f32;
            let door = o.mat(pick(&mut rng, &["#3d2a20", "#27412f", "#5a2424", "#2a3550"]), "planks", 0.6, 0.0);
            o.add(Kind::Box, [0.0, 0.0, 0.0], [w, d, h], wall);
            o.add(Kind::Roof, [0.0, -0.35, h], [w, d + 0.7, 2.3], roof);
            if detail == 0 {
                let brick = o.mat("#a8644e", "brick", 0.9, 0.0);
                let stone = o.mat("#b9b5ad", "concrete", 0.9, 0.0);
                o.add(Kind::Box, [0.0, -0.06, 0.0], [w, d + 0.12, 0.55], brick);
                o.add(Kind::Box, [door_bay * BAY + 0.72, -0.14, 0.0], [1.76, 0.2, 2.78], door);
                o.add(Kind::Box, [door_bay * BAY + 0.5, -0.75, 0.0], [2.2, 0.75, 0.16], stone);
                o.add(Kind::Box, [w * 0.25 + rng.below(3) as f32, d * 0.5, h + 1.0], [0.7, 0.7, 1.9], brick);
            }
        }
        Zone::Shops => {
            let wall = o.mat(pick(&mut rng, &["#d8cdb8", "#c7b9a2", "#b9c2c4", "#dfd2c2", "#c9a48c"]), "windows", 0.9, 0.0);
            let front = o.mat(pick(&mut rng, &["#3f4a52", "#5b4636", "#2f4f45", "#6a3030", "#3a3f66"]), "shopfront", 0.5, 0.0);
            let cap = o.mat("#8c8c88", "concrete", 0.9, 0.0);
            o.add(Kind::Box, [0.0, 0.0, 0.0], [w, d, BAY], front);
            o.add(Kind::Box, [0.0, 0.0, BAY], [w, d, h - BAY], wall);
            o.add(Kind::Box, [0.0, -0.15, h], [w, d + 0.3, 0.35], cap);
            if detail == 0 {
                let sign = o.mat(pick(&mut rng, &["#e04a3a", "#2e8fd0", "#f0b429", "#39a86b", "#d95fa5", "#f2f2f2"]), "plain", 0.5, 1.6);
                let awning = o.mat(pick(&mut rng, &["#b33a2e", "#2f6f9a", "#2f7a55", "#c98a1e"]), "stripes", 0.8, 0.0);
                let metal = o.mat("#9aa0a4", "metal", 0.4, 0.0);
                o.add(Kind::Box, [0.5, -0.2, BAY - 0.5], [w - 1.0, 0.2, 0.62], sign);
                o.turned(Kind::Box, [0.3, -1.45, 2.45], [w - 0.6, 1.4, 0.07], awning, [0.0, 0.0, 14.0]);
                o.add(Kind::Box, [w * 0.2, d * 0.3, h + 0.35], [1.4, 1.0, 0.8], metal);
                if rng.below(2) == 0 {
                    o.add(Kind::Cylinder, [w * 0.6, d * 0.55, h + 0.35], [1.5, 1.5, 1.7], metal);
                }
            }
        }
        _ => {
            let wall = o.mat(pick(&mut rng, &["#a9bac7", "#c2bcb0", "#93a0ac", "#cfd3d6", "#b0a595"]), "windows", 0.6, 0.0);
            let lobby = o.mat("#2c3338", "shopfront", 0.3, 0.0);
            let cap = o.mat("#7d7f80", "concrete", 0.9, 0.0);
            o.add(Kind::Box, [0.0, 0.0, 0.0], [w, d, BAY], lobby);
            o.add(Kind::Box, [0.0, 0.0, BAY], [w, d, h - BAY], wall);
            o.add(Kind::Box, [-0.2, -0.2, h], [w + 0.4, d + 0.4, 0.5], cap);
            if detail == 0 {
                let metal = o.mat("#9aa0a4", "metal", 0.4, 0.0);
                let dark = o.mat("#3a3f44", "metal", 0.4, 0.0);
                o.add(Kind::Box, [w * 0.5 - 2.4, -1.8, BAY - 0.25], [4.8, 1.8, 0.22], dark);
                o.add(Kind::Box, [w * 0.15, d * 0.2, h + 0.5], [2.2, 1.4, 1.1], metal);
                o.add(Kind::Box, [w * 0.55, d * 0.5, h + 0.5], [3.2, 3.2, 2.6], cap);
                o.add(Kind::Cylinder, [w * 0.8, d * 0.3, h + 0.5], [0.12, 0.12, 5.0], dark);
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
}

pub const CAR_COLORS: [&str; 6] = ["#b3272d", "#2c4f8c", "#d8d8d4", "#2a2d31", "#3c7a56", "#c9a227"];

pub fn install_kit(scene: &mut Scene, kit: &Kit) -> Installed {
    let (lamp, tree) = (install(scene, &kit.lamp), install(scene, &kit.tree));
    let car0 = scene.models.len() as u32;
    let paint = kit.car.materials[0].color;
    for c in CAR_COLORS {
        let mut car = kit.car.clone();
        for m in &mut car.materials {
            if m.color == paint {
                m.color = color(c).expect("a color");
            }
        }
        let mesh = install(scene, &car);
        scene.models.push(mesh);
    }
    let person0 = scene.models.len() as u32;
    let parts = install_parts(scene, &kit.person);
    scene.models.extend(parts);
    Installed { lamp, tree, lamp_light: kit.lamp.light, car0, person0, person_parts: kit.person.parts.iter().map(|p| p.1).collect() }
}

/// One block: its slab, its buildings, its lamps and trees, as one mesh. Lamps' lights are
/// added to `lamps`.
pub fn block(plan: &Plan, scene: &mut Scene, kit: &Installed, bx: u32, by: u32, detail: u32, lamps: &mut Vec<Lamp>) -> Chunk {
    let lo = plan.block_lo(bx, by);
    let [bw, bh] = plan.block;
    let zone = plan.zone(bx, by);
    let mut mesh = Mesh::default();
    let ground = {
        let mut o = Out { mesh: Mesh::default(), scene };
        let pavers = o.mat("#bdb8ae", "pavers", 0.9, 0.0);
        o.add(Kind::Box, [lo[0] - PAVEMENT, lo[1] - PAVEMENT, -0.3], [bw + 2.0 * PAVEMENT, bh + 2.0 * PAVEMENT, 0.3 + KERB], pavers);
        if zone == Zone::Park {
            let grass = o.mat("#5f9440", "grass", 1.0, 0.0);
            o.add(Kind::Box, [lo[0] + 1.0, lo[1] + 1.0, KERB], [bw - 2.0, bh - 2.0, 0.05], grass);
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
        if detail == 0 {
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
        if detail == 0 || n % 2 == 0 {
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
    let (clo, chi) = mesh.bounds();
    Chunk { mesh, lo: clo, hi: chi }
}

/// The roads: asphalt under everything, lines along the streets, stripes where people cross.
pub fn roads(plan: &Plan, scene: &mut Scene) -> Chunk {
    let [sx, sy] = plan.size();
    let [px, py] = plan.pitch();
    let mut o = Out { mesh: Mesh::default(), scene };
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
    let mut mesh = o.mesh;
    let owner = scene.owner("roads");
    for v in &mut mesh.v {
        v.owner = owner - 1;
    }
    let (lo, hi) = mesh.bounds();
    Chunk { mesh, lo, hi }
}

/// The five moving parts of a walking person at a point of its stride (`phase` in turns).
pub fn person(kit: &Installed, at: [f32; 3], yaw: f32, phase: f32, owner: u32) -> [Inst; 5] {
    let body = Xf::yaw_at(yaw, at);
    let (s, _) = crate::mesh::sc(phase * 360.0);
    let swing = 32.0 * s;
    let part = |k: usize, angle: f32| Inst { model: kit.person0 + k as u32, xf: body.after(&Xf::turn(0.0, angle, 0.0).about(kit.person_parts[k])), owner };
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
    for by in 0..plan.blocks[1] {
        for bx in 0..plan.blocks[0] {
            let c = block(plan, &mut scene, &installed, bx, by, detail, &mut lamps);
            scene.chunks.push(c);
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
                    scene.insts.extend(person(&installed, [k.at[0], k.at[1], KERB], yaw, phase, owner - 1));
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
    Some(match name {
        "day" => crate::scene::Env::day(),
        "dusk" => crate::scene::Env::dusk(),
        "night" => crate::scene::Env::night(),
        _ => return None,
    })
}
