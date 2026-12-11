//! A district from text (ADR 0039): deterministic block layout, bent roads,
//! lots, kerbside furniture, building solids per distance band and the
//! coplanar-buildings check (`W0210`).
//!
//! Pure data and exact arithmetic (`f64`, `+ - * /`, `sqrt`, owned trig and
//! `Rng`): both the simulation (colliders, lanes) and both renderers
//! (streaming chunk meshes) read the same functions here, so where a building,
//! lamp, tree or road stands has one home.

use rwgpuengine_core::color::Rgba;
use rwgpuengine_core::math::sin_cos_deg64;
use rwgpuengine_core::rng::Rng;

use crate::defs::{DistrictDef, ZoneKind};
use crate::schema;

/// A facade bay and one floor's height, in metres.
pub const BAY: f64 = 3.2;
/// Height of pavements above the asphalt road, in metres.
pub const KERB: f64 = 0.15;
/// Small margin kept inside every lot's sides and back so neighbouring
/// buildings never share a plane (`W0210`).
pub const LOT_INSET: f64 = 0.02;
/// Depth a near-band window opening is recessed into its wall, in metres.
pub const REC: f64 = 0.2;
/// Window opening inside a 3.2 m bay: `[x0, x1, z0, z1]`, in metres.
pub const HOLE: [f64; 4] = [0.75, 2.45, 0.65, 2.75];

/// Detail band for a streaming district block (E10 `distance`, ADR 0039).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Band {
    /// Nearest blocks (`dist < bands[0]`, 90 m): recessed openings, styles,
    /// mansards, dormers, bays, shutters, arches, setbacks, turrets, street
    /// furniture.
    Near = 0,
    /// Midground blocks (`bands[0] <= dist < bands[1]`, 260 m): building
    /// volumes with procedural window/shopfront textures, roofs, awnings,
    /// lamps, trees.
    Full = 1,
    /// Distant blocks (`bands[1] <= dist < bands[2]`, 900 m): bare volumes,
    /// roofs, ground slab, half of the trees.
    Bare = 2,
}

/// Which detail band a box `[lo, hi]` on the ground falls into from `eye`,
/// given the template's `[near, full, far]` thresholds in metres (`None`
/// beyond `far`: drop the chunk). Shared by the CPU reference and the GPU
/// renderer.
pub fn band_for(eye: [f64; 3], lo: [f64; 2], hi: [f64; 2], bands: [f64; 3]) -> Option<Band> {
    let dx = (lo[0] - eye[0]).max(0.0).max(eye[0] - hi[0]);
    let dy = (lo[1] - eye[1]).max(0.0).max(eye[1] - hi[1]);
    let d2 = dx * dx + dy * dy;
    if d2 < bands[0] * bands[0] {
        Some(Band::Near)
    } else if d2 < bands[1] * bands[1] {
        Some(Band::Full)
    } else if d2 < bands[2] * bands[2] {
        Some(Band::Bare)
    } else {
        None
    }
}

/// One straight segment of a street (a grid street or part of a bent `[[road]]`).
#[derive(Clone, Debug, PartialEq)]
pub struct RoadSegment {
    pub from: [f64; 2],
    pub to: [f64; 2],
    /// Carriageway width in metres.
    pub width: f64,
    /// Pavement width on each side in metres.
    pub pavement: f64,
    pub name: String,
    /// True for a `[[road]]` polyline segment; false for a regular grid street.
    pub bent: bool,
}

impl RoadSegment {
    /// Total corridor half-width (half carriageway + pavement).
    pub fn half_corridor(&self) -> f64 {
        self.width * 0.5 + self.pavement
    }

    /// Distance squared from point `p` to this segment.
    pub fn dist_sq(&self, p: [f64; 2]) -> f64 {
        let ab = [self.to[0] - self.from[0], self.to[1] - self.from[1]];
        let ap = [p[0] - self.from[0], p[1] - self.from[1]];
        let len2 = ab[0] * ab[0] + ab[1] * ab[1];
        if len2 <= 1e-12 {
            return ap[0] * ap[0] + ap[1] * ap[1];
        }
        let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / len2).clamp(0.0, 1.0);
        let q = [self.from[0] + ab[0] * t, self.from[1] + ab[1] * t];
        let d = [p[0] - q[0], p[1] - q[1]];
        d[0] * d[0] + d[1] * d[1]
    }

    /// Does this segment's corridor (expanded by `pad` metres) intersect an
    /// axis-aligned rectangle `[lo, hi]`?
    pub fn hits_rect(&self, lo: [f64; 2], hi: [f64; 2], pad: f64) -> bool {
        let r = self.half_corridor() + pad;
        let min_x = self.from[0].min(self.to[0]) - r;
        let max_x = self.from[0].max(self.to[0]) + r;
        let min_y = self.from[1].min(self.to[1]) - r;
        let max_y = self.from[1].max(self.to[1]) + r;
        if hi[0] < min_x || lo[0] > max_x || hi[1] < min_y || lo[1] > max_y {
            return false;
        }
        // Sample the segment densely enough that no lot can slip between samples.
        let dx = self.to[0] - self.from[0];
        let dy = self.to[1] - self.from[1];
        let len = (dx * dx + dy * dy).sqrt();
        let steps = ((len / 2.0).ceil() as usize).max(1);
        let r2 = r * r;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let px = self.from[0] + dx * t;
            let py = self.from[1] + dy * t;
            let cx = px.clamp(lo[0], hi[0]);
            let cy = py.clamp(lo[1], hi[1]);
            let ex = px - cx;
            let ey = py - cy;
            if ex * ex + ey * ey <= r2 {
                return true;
            }
        }
        false
    }
}

/// Every bent `[[road]]` segment resolved from `def`.
pub fn bent_road_segments(def: &DistrictDef) -> Vec<RoadSegment> {
    let mut out = Vec::new();
    for road in &def.roads {
        for pair in road.points.windows(2) {
            let a = def.points[pair[0]].at;
            let b = def.points[pair[1]].at;
            out.push(RoadSegment {
                from: a,
                to: b,
                width: road.width,
                pavement: road.pavement,
                name: road.name.clone(),
                bent: true,
            });
        }
    }
    out
}

/// Deterministic RNG for block `(bx, by)` with a `salt` stream.
pub fn block_rng(def: &DistrictDef, bx: u32, by: u32, salt: u64) -> Rng {
    Rng::new(def.seed.wrapping_mul(1_000_003).wrapping_add(((by as u64) << 20) | (bx as u64)).wrapping_add(salt << 44))
}

/// One building lot of a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lot {
    pub block: [u32; 2],
    pub index: u32,
    pub zone: ZoneKind,
    /// World origin [x, y] of the lot's front-left corner in metres.
    pub lo: [f64; 2],
    /// Width along the street (local +x), in metres.
    pub width: f64,
    /// Depth into the block (local +y), in metres.
    pub depth: f64,
    /// Which way its front looks: 0 toward -y, 1 toward +x, 2 toward +y, 3 toward -x.
    pub facing: u8,
    pub floors: u8,
    pub seed: u32,
    /// True when reserved empty by a `[[lot]]` table for game-owned prefabs.
    pub empty: bool,
}

impl Lot {
    /// Transform a lot-local point `[lx, ly, lz]` to world metres (with `z = 0` at pavement top `KERB`).
    pub fn world_point(&self, p: [f64; 3]) -> [f64; 3] {
        let [ox, oy] = self.lo;
        match self.facing {
            0 => [ox + p[0], oy + p[1], KERB + p[2]],
            1 => [ox - p[1], oy + p[0], KERB + p[2]],
            2 => [ox - p[0], oy - p[1], KERB + p[2]],
            _ => [ox + p[1], oy - p[0], KERB + p[2]],
        }
    }

    /// Transform a lot-local direction vector `[vx, vy, vz]` to world space.
    pub fn world_dir(&self, v: [f64; 3]) -> [f64; 3] {
        match self.facing {
            0 => [v[0], v[1], v[2]],
            1 => [-v[1], v[0], v[2]],
            2 => [-v[0], -v[1], v[2]],
            _ => [v[1], -v[0], v[2]],
        }
    }

    /// World-space `[lo, hi]` rectangle of the lot's building footprint (with `LOT_INSET` on sides and back).
    pub fn footprint_rect(&self) -> ([f64; 2], [f64; 2]) {
        let a = self.world_point([LOT_INSET, 0.0, 0.0]);
        let b = self.world_point([self.width - LOT_INSET, self.depth - LOT_INSET, 0.0]);
        ([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])])
    }

    /// World-space point just in front of the lot's door on the pavement.
    pub fn door_point(&self) -> [f64; 2] {
        let bays = (self.width / BAY).floor().max(1.0) as u32;
        let door_bay = (self.seed % bays) as f64;
        let p = self.world_point([door_bay * BAY + BAY * 0.5, -1.2, 0.0]);
        [p[0], p[1]]
    }

    /// Total building height in world metres (pavement kerb, stories, and roof envelope).
    pub fn height(&self) -> f64 {
        lot_height(self.zone, self.floors)
    }
}

/// Conservative roof-top height in world metres for a building of `zone` and `floors`.
pub fn lot_height(zone: ZoneKind, floors: u8) -> f64 {
    let roof = match zone {
        ZoneKind::Rowhouses => 2.75,
        ZoneKind::Shops => 1.5,
        ZoneKind::Offices => 3.1,
        ZoneKind::Park => 0.0,
    };
    KERB + f64::from(floors) * BAY + roof
}

/// All building lots of block `(bx, by)`, clearing any lot overlapped by a bent `[[road]]`.
pub fn lots_of_block(def: &DistrictDef, bx: u32, by: u32, bent_roads: &[RoadSegment]) -> Vec<Lot> {
    let zone = def.zone(bx, by);
    if zone == ZoneKind::Park {
        return Vec::new();
    }
    let mut rng = block_rng(def, bx, by, 1);
    let lo = def.block_lo(bx, by);
    let [bw, bh] = def.block;
    let (bays, floors, depth, gap): ((u32, u32), (u32, u32), f64, u32) = match zone {
        ZoneKind::Rowhouses => ((2, 3), (2, 3), 3.0 * BAY, 0),
        ZoneKind::Shops => ((3, 4), (2, 4), 4.0 * BAY, 0),
        ZoneKind::Offices => ((5, 7), (5, 12), 4.0 * BAY, 1),
        ZoneKind::Park => return Vec::new(),
    };
    let mut out = Vec::new();
    let side_len = (bh - 2.0 * depth).max(0.0);
    let edges = [
        (0u8, bw, [lo[0], lo[1]]),
        (2, bw, [lo[0] + bw, lo[1] + bh]),
        (1, side_len, [lo[0] + bw, lo[1] + depth]),
        (3, side_len, [lo[0], lo[1] + bh - depth]),
    ];
    for (facing, length, start) in edges {
        let total = (length / BAY + 0.5).floor() as u32;
        if total < bays.0 {
            continue;
        }
        let mut used = 0u32;
        while used < total {
            let mut n = bays.0 + rng.below(bays.1 - bays.0 + 1);
            if total - used < n + bays.0 + gap {
                n = total - used;
            }
            let along = f64::from(used) * BAY;
            let corner = match facing {
                0 => [start[0] + along, start[1]],
                1 => [start[0], start[1] + along],
                2 => [start[0] - along, start[1]],
                _ => [start[0], start[1] - along],
            };
            let wide = if gap > 0 && n > bays.0 { n - gap } else { n };
            let fl = (floors.0 + rng.below(floors.1 - floors.0 + 1)) as u8;
            let seed = rng.next_u32();
            let idx = out.len() as u32;
            let lot = Lot {
                block: [bx, by],
                index: idx,
                zone,
                lo: corner,
                width: f64::from(wide) * BAY,
                depth,
                facing,
                floors: fl,
                seed,
                empty: def.empty_lot_name([bx, by], idx).is_some(),
            };
            let (rlo, rhi) = lot.footprint_rect();
            let blocked = bent_roads.iter().any(|seg| seg.hits_rect(rlo, rhi, 0.5));
            if !blocked {
                out.push(lot);
            }
            used += n;
        }
    }
    out
}

/// Kind of kerbside or park post placed by rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostKind {
    Lamp,
    Tree,
}

/// One street lamp or tree placed by rule on a block (collider + mesh).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KerbPost {
    pub block: [u32; 2],
    pub index: u32,
    pub kind: PostKind,
    pub at: [f64; 2],
    /// Degrees: for a lamp, +x points out over the road.
    pub yaw: f64,
    /// Trunk/pole collision radius in metres.
    pub radius: f64,
    /// Scale factor (1.0 for lamps; 0.8..1.3 for trees).
    pub scale: f64,
}

/// Points along all four pavements of block `(bx, by)`, at `every` metres from `offset`, `inset` metres from kerb.
pub fn kerbside_points(
    def: &DistrictDef,
    bx: u32,
    by: u32,
    every: f64,
    offset: f64,
    inset: f64,
) -> Vec<([f64; 2], f64)> {
    let lo = def.block_lo(bx, by);
    let [bw, bh] = def.block;
    let out = (def.pavement - inset).max(0.2);
    let mut v = Vec::new();
    let mut run = |length: f64, f: &dyn Fn(f64) -> ([f64; 2], f64)| {
        let mut s = offset;
        while s < length {
            v.push(f(s));
            s += every;
        }
    };
    run(bw, &|s| ([lo[0] + s, lo[1] - out], 270.0));
    run(bw, &|s| ([lo[0] + bw - s, lo[1] + bh + out], 90.0));
    run(bh, &|s| ([lo[0] + bw + out, lo[1] + s], 0.0));
    run(bh, &|s| ([lo[0] - out, lo[1] + bh - s], 180.0));
    v
}

/// Every lamp and tree of block `(bx, by)`, skipping posts inside a bent `[[road]]` corridor.
pub fn posts_of_block(def: &DistrictDef, bx: u32, by: u32, bent_roads: &[RoadSegment]) -> Vec<KerbPost> {
    let mut out = Vec::new();
    let clear = |p: [f64; 2], rad: f64| {
        !bent_roads.iter().any(|seg| {
            let lim = seg.half_corridor() + rad + 0.3;
            seg.dist_sq(p) < lim * lim
        })
    };
    for (at, yaw) in kerbside_points(def, bx, by, 25.6, 6.4, 0.7) {
        if clear(at, 0.18) {
            out.push(KerbPost {
                block: [bx, by],
                index: out.len() as u32,
                kind: PostKind::Lamp,
                at,
                yaw,
                radius: 0.16,
                scale: 1.0,
            });
        }
    }
    let zone = def.zone(bx, by);
    let lo = def.block_lo(bx, by);
    let [bw, bh] = def.block;
    let mut rng = block_rng(def, bx, by, 2);
    if zone == ZoneKind::Park {
        let span_x = (bw - 10.0).max(1.0) as u32;
        let span_y = (bh - 10.0).max(1.0) as u32;
        for _ in 0..16 {
            let at = [lo[0] + 5.0 + f64::from(rng.below(span_x)), lo[1] + 5.0 + f64::from(rng.below(span_y))];
            let scale = 0.8 + f64::from(rng.below(50)) / 100.0;
            let yaw = f64::from(rng.below(360));
            if clear(at, 0.35) {
                out.push(KerbPost {
                    block: [bx, by],
                    index: out.len() as u32,
                    kind: PostKind::Tree,
                    at,
                    yaw,
                    radius: 0.28,
                    scale,
                });
            }
        }
    } else if zone != ZoneKind::Offices {
        for (at, _) in kerbside_points(def, bx, by, 25.6, 19.2, 0.9) {
            if rng.below(4) != 0 {
                let scale = 0.8 + f64::from(rng.below(50)) / 100.0;
                let yaw = f64::from(rng.below(360));
                if clear(at, 0.35) {
                    out.push(KerbPost {
                        block: [bx, by],
                        index: out.len() as u32,
                        kind: PostKind::Tree,
                        at,
                        yaw,
                        radius: 0.28,
                        scale,
                    });
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Building solids (shared by the coplanar check W0210 and the chunk builder)

/// Look texture index by name (`schema::TEXTURES`).
pub fn tex_id(name: &str) -> u8 {
    schema::TEXTURES.iter().position(|t| *t == name).unwrap_or(0) as u8
}

/// Material of a district solid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat {
    pub color: Rgba,
    pub texture: u8,
    pub glass: bool,
    pub glow: f32,
}

impl Mat {
    #[inline(never)]
    pub fn of(hex: &str, texture: &str, glass: bool, glow: f32) -> Mat {
        Mat { color: Rgba::parse_hex(hex).unwrap_or(Rgba::WHITE), texture: tex_id(texture), glass, glow }
    }
}

/// Kind of primitive solid used by district buildings.
#[derive(Clone, Debug, PartialEq)]
pub enum SolidKind {
    /// Axis-aligned box in lot-local space (optional pitch `tilt_x` in degrees about x).
    Box { tilt_x: f64 },
    /// Near-band recessed building core behind `push_near_facade`: same box as
    /// `Box { tilt_x: 0.0 }` except its `-y` face is inset 0.20 m from the outer
    /// side walls (`x0` / `x1`, strictly inside the 0.67 m corner piers) so the
    /// buried front face never touches the `(x0, REC)` / `(x1, REC)` side-wall seams.
    CoreBox,
    /// Gable roof (`ridge_y`: false = ridge along x, true = ridge along y).
    Roof { ridge_y: bool },
    /// Upright cylinder with `sides` faces.
    Cylinder { sides: u8 },
    /// Upright cone with `sides` faces.
    Cone { sides: u8 },
    /// 2D convex outline in `[x, z]` (fractions 0..1 of `size[0], size[2]`) pushed along `y`.
    Prism { outline: Vec<[f64; 2]> },
    /// Arch band: 6 convex prism segments over an opening.
    Arch,
    /// Mansard roof: ring `[y, z]` swept along `x` from `at[0]` to `at[0] + size[0]`.
    Mansard { ring: Vec<[f64; 2]> },
}

/// One primitive of a district building in lot-local coordinates (metres,
/// `z = 0` at pavement top).
#[derive(Clone, Debug, PartialEq)]
pub struct BuildingSolid {
    pub kind: SolidKind,
    pub at: [f64; 3],
    pub size: [f64; 3],
    pub mat: Mat,
}

fn pick<'a>(rng: &mut Rng, list: &[&'a str]) -> &'a str {
    list[rng.below(list.len() as u32) as usize]
}

/// The 6 convex 4-corner segments of an arch band (in fractions of `[size_x, size_z]`,
/// counter-clockwise in `(x, z)` seen from `-y`).
pub fn arch_segments() -> [[[f64; 2]; 4]; 6] {
    std::array::from_fn(|k| {
        let (s0, c0) = sin_cos_deg64(k as f64 * 30.0);
        let (s1, c1) = sin_cos_deg64((k + 1) as f64 * 30.0);
        [[0.5 + 0.5 * c0, s0], [0.5 + 0.5 * c1, s1], [0.5 + 0.35 * c1, 0.55 * s1], [0.5 + 0.35 * c0, 0.55 * s0]]
    })
}

#[inline(never)]
fn push_box(out: &mut Vec<BuildingSolid>, at: [f64; 3], size: [f64; 3], mat: Mat) {
    if size[0] > 1e-4 && size[1] > 1e-4 && size[2] > 1e-4 {
        out.push(BuildingSolid { kind: SolidKind::Box { tilt_x: 0.0 }, at, size, mat });
    }
}

#[inline(never)]
fn push_core_box(out: &mut Vec<BuildingSolid>, at: [f64; 3], size: [f64; 3], mat: Mat) {
    if size[0] > 1e-4 && size[1] > 1e-4 && size[2] > 1e-4 {
        out.push(BuildingSolid { kind: SolidKind::CoreBox, at, size, mat });
    }
}

struct NearFacade {
    x_lo: f64,
    x_hi: f64,
    y_front: f64,
    z0: f64,
    floors: u32,
    style: u32,
    wall: Mat,
    trim: Mat,
    dark: Mat,
    shutter: Mat,
    roof: Mat,
    door_bay: Option<u32>,
    kind: ZoneKind,
}

/// Recessed front wall with actual openings, window panes (reflective glass by
/// day, warm/cool glow at night), sills, lintels, arches, shutters, bays and
/// office fins. Every piece stays strictly within `x in [x_lo, x_hi]`.
#[inline(never)]
fn push_near_facade(out: &mut Vec<BuildingSolid>, lot: &Lot, cfg: &NearFacade, rng: &mut Rng) {
    let &NearFacade { x_lo, x_hi, y_front, z0, floors, style, wall, trim, dark, shutter, roof, door_bay, kind } = cfg;
    let is_office = kind == ZoneKind::Offices;
    let is_shop = kind == ZoneKind::Shops;
    let bays = (lot.width / BAY + 0.5).floor() as u32;
    let glass_dark = Mat::of("#22303c", "plain", true, 0.0);
    // Lit pane: dark reflective glass by day, warm golden (or cool office) glow at night.
    let glass_warm = Mat::of("#5e4f38", "plain", true, 22.0);
    let glass_cool = Mat::of("#485662", "plain", true, 18.0);
    let clamp_x = |x: f64| x.clamp(x_lo, x_hi);

    // Full-height vertical piers between window bays (zero horizontal interior seams).
    let total_h = f64::from(floors) * BAY;
    for b in 0..=bays {
        let px0 = if b == 0 { x_lo } else { clamp_x(f64::from(b) * BAY - (BAY - HOLE[1])) };
        let px1 = if b == bays { x_hi } else { clamp_x(f64::from(b) * BAY + HOLE[0]) };
        if px1 > px0 + 1e-4 {
            push_box(out, [px0, y_front, z0], [px1 - px0, REC, total_h], wall);
        }
    }
    // Per-bay spandrels (below floor 0, merged between consecutive floors, and above top floor).
    for b in 0..bays {
        let hx0 = clamp_x(f64::from(b) * BAY + HOLE[0]);
        let hx1 = clamp_x(f64::from(b) * BAY + HOLE[1]);
        let hw = hx1 - hx0;
        if hw < 1e-4 {
            continue;
        }
        if door_bay != Some(b) {
            push_box(out, [hx0, y_front, z0], [hw, REC, HOLE[2]], wall);
        }
        for f in 0..floors {
            let zf = z0 + f64::from(f) * BAY;
            let sh = if f + 1 < floors { BAY - HOLE[3] + HOLE[2] } else { BAY - HOLE[3] };
            push_box(out, [hx0, y_front, zf + HOLE[3]], [hw, REC, sh], wall);
        }
    }
    for f in 0..floors {
        let zf = z0 + f64::from(f) * BAY;
        let door = if f == 0 { door_bay } else { None };
        // Each opening: door or recessed window pane + trim.
        for b in 0..bays {
            let hx0 = clamp_x(f64::from(b) * BAY + HOLE[0]);
            let hx1 = clamp_x(f64::from(b) * BAY + HOLE[1]);
            let hw = hx1 - hx0;
            if hw < 0.2 {
                continue;
            }
            if door == Some(b) {
                push_box(out, [hx0, y_front + REC - 0.08, zf], [hw, 0.08, HOLE[3]], dark);
                let sx0 = clamp_x(hx0 - 0.16);
                let sx1 = clamp_x(hx1 + 0.16);
                push_box(out, [sx0, y_front - 0.06, zf], [hx0 - sx0, 0.06, HOLE[3] + 0.18], trim);
                push_box(out, [hx1, y_front - 0.06, zf], [sx1 - hx1, 0.06, HOLE[3] + 0.18], trim);
                push_box(out, [sx0, y_front - 0.06, zf + HOLE[3]], [sx1 - sx0, 0.06, 0.18], trim);
                continue;
            }
            // Top floor attic windows slightly shorter (E10 detail).
            let top_cut = if !is_office && f + 1 == floors && floors > 1 { 0.45 } else { 0.0 };
            if top_cut > 0.0 {
                push_box(out, [hx0, y_front + REC - 0.04, zf + HOLE[3] - top_cut], [hw, 0.04, top_cut], wall);
            }
            // Recessed glass pane (inset 2 cm ahead of inner box at y_front + REC).
            let lit_hash = lot.seed.wrapping_mul(31).wrapping_add(f * 131 + b * 17);
            let pane_mat = if lit_hash % 5 < 2 { if is_office { glass_cool } else { glass_warm } } else { glass_dark };
            push_box(out, [hx0, y_front + REC - 0.03, zf + HOLE[2]], [hw, 0.03, HOLE[3] - HOLE[2] - top_cut], pane_mat);
            // Mullion bar across window middle.
            push_box(
                out,
                [hx0 + hw * 0.5 - 0.03, y_front + REC - 0.06, zf + HOLE[2]],
                [0.06, 0.03, HOLE[3] - HOLE[2] - top_cut],
                trim,
            );
            if is_office {
                push_box(out, [hx0, y_front - 0.03, zf + HOLE[2] - 0.06], [hw, REC + 0.03, 0.06], trim);
            } else {
                let sill0 = clamp_x(hx0 - 0.08);
                let sill1 = clamp_x(hx1 + 0.08);
                push_box(out, [sill0, y_front - 0.09, zf + HOLE[2] - 0.08], [sill1 - sill0, REC + 0.09, 0.1], trim);
                let hood = if is_shop { 0.12 } else { 0.05 };
                let l0 = clamp_x(hx0 - 0.12);
                let l1 = clamp_x(hx1 + 0.12);
                push_box(out, [l0, y_front - hood, zf + HOLE[3]], [l1 - l0, hood, 0.2], trim);
                if is_shop && rng.below(4) == 0 {
                    // Window balcony railing.
                    let rz = zf + HOLE[2] + 0.06;
                    push_box(out, [hx0, y_front - 0.14, rz + 0.85], [hw, 0.05, 0.04], dark);
                    push_box(out, [hx0, y_front - 0.14, rz], [hw, 0.05, 0.04], dark);
                }
                // Style 0: arch over upper windows; style 3: side shutters.
                if style == 0 && f > 0 {
                    let a0 = clamp_x(hx0 - 0.14);
                    let a1 = clamp_x(hx1 + 0.14);
                    out.push(BuildingSolid {
                        kind: SolidKind::Arch,
                        at: [a0, y_front - 0.07, zf + HOLE[3] + 0.2],
                        size: [a1 - a0, 0.07, 0.55],
                        mat: trim,
                    });
                } else if style == 3 {
                    let sl0 = clamp_x(hx0 - 0.62);
                    let sl1 = clamp_x(hx0 - 0.03);
                    let sr0 = clamp_x(hx1 + 0.03);
                    let sr1 = clamp_x(hx1 + 0.62);
                    let sh = HOLE[3] - HOLE[2] - top_cut;
                    push_box(out, [sl0, y_front - 0.05, zf + HOLE[2]], [sl1 - sl0, 0.05, sh], shutter);
                    push_box(out, [sr0, y_front - 0.05, zf + HOLE[2]], [sr1 - sr0, 0.05, sh], shutter);
                }
            }
        }
    }
    if is_office {
        // Vertical fins between bays.
        for b in 0..=bays {
            let fx = (f64::from(b) * BAY - 0.09).clamp(x_lo, x_hi - 0.18);
            push_box(out, [fx, y_front - 0.30, z0], [0.18, 0.30, f64::from(floors) * BAY], trim);
        }
    } else if style == 2 && floors > 1 {
        // E10 bay window projecting forward over one bay in three.
        for b in (0..bays).filter(|b| (b + 1) % 3 == 0 || bays == 1) {
            let bx0 = clamp_x(f64::from(b) * BAY + 0.45);
            let bx1 = clamp_x(f64::from(b) * BAY + 2.75);
            let bw = bx1 - bx0;
            if bw < 1.2 {
                continue;
            }
            let zb = z0 + BAY - 0.1;
            let zt = z0 + f64::from(floors) * BAY - 0.35;
            push_box(out, [bx0, y_front - 0.60, zb], [bw, 0.60, zt - zb], wall);
            // Front glass pane on each floor of the bay.
            for f in 1..floors {
                let zf = z0 + f64::from(f) * BAY;
                let lit = (lot.seed.wrapping_add(f * 29 + b * 7)).is_multiple_of(3);
                push_box(
                    out,
                    [bx0 + 0.25, y_front - 0.62, zf + HOLE[2]],
                    [bw - 0.5, 0.02, (HOLE[3] - HOLE[2]).min(zt - zf - HOLE[2] - 0.1).max(0.5)],
                    if lit { glass_warm } else { glass_dark },
                );
            }
            push_box(
                out,
                [clamp_x(bx0 - 0.06), y_front - 0.68, zt],
                [clamp_x(bx1 + 0.06) - clamp_x(bx0 - 0.06), 0.68, 0.14],
                roof,
            );
            push_box(out, [bx0 + 0.2, y_front - 0.46, zb - 0.30], [bw - 0.4, 0.46, 0.30], trim);
        }
    }
}

/// All solids making up one building on `lot` in `band`. Every solid stays
/// strictly inside `x in [LOT_INSET, lot.width - LOT_INSET]` and
/// `y <= lot.depth - LOT_INSET`, so no face of one building ever shares a
/// plane with another building.
pub fn building_solids(lot: &Lot, band: Band) -> Vec<BuildingSolid> {
    let mut out = Vec::new();
    let mut rng = Rng::new(u64::from(lot.seed));
    let x0 = LOT_INSET;
    let x1 = (lot.width - LOT_INSET).max(x0 + 0.1);
    let w = x1 - x0;
    let d = (lot.depth - LOT_INSET).max(0.5);
    let h = f64::from(lot.floors) * BAY;
    let near = band == Band::Near;
    let full = band != Band::Bare;
    let style = (lot.seed >> 3) % 4;

    match lot.zone {
        ZoneKind::Rowhouses => {
            let wall_hex =
                pick(&mut rng, &["#d9c7a8", "#c98f72", "#e2dccb", "#b98068", "#d0b48c", "#a9b4bb", "#e6d3b3"]);
            let roof_hex = pick(&mut rng, &["#9a5342", "#5f646b", "#84463a"]);
            let door_bay = rng.below((lot.width / BAY).floor().max(1.0) as u32);
            let door_hex = pick(&mut rng, &["#3d2a20", "#27412f", "#5a2424", "#2a3550"]);
            let wall_tex = Mat::of(wall_hex, "windows", false, 0.0);
            let wall_solid =
                Mat::of(wall_hex, if lot.seed.is_multiple_of(3) { "brick" } else { "plaster" }, false, 0.0);
            let roof = Mat::of(roof_hex, "tiles", false, 0.0);
            let door = Mat::of(door_hex, "planks", false, 0.0);

            if !near {
                push_box(&mut out, [x0, 0.0, 0.0], [w, d, h], wall_tex);
            }
            if near && style == 1 {
                // E10 mansard roof + dormers.
                let ring = vec![[-0.25, h], [0.55, h + 2.5], [d - 0.55, h + 2.5], [d - 0.02, h]];
                out.push(BuildingSolid {
                    kind: SolidKind::Mansard { ring },
                    at: [x0, 0.0, 0.0],
                    size: [w, d, 2.5],
                    mat: roof,
                });
                let bays = (lot.width / BAY + 0.5).floor() as u32;
                let glass = Mat::of("#22303c", "plain", true, 0.0);
                for b in 0..bays {
                    let dx0 = (f64::from(b) * BAY + 0.7).clamp(x0 + 0.05, x1 - 1.85);
                    push_box(&mut out, [dx0, -0.20, h + 0.4], [1.8, 1.35, 1.80], wall_solid);
                    push_box(&mut out, [dx0 + 0.35, -0.22, h + 0.7], [1.1, 0.02, 1.15], glass);
                    out.push(BuildingSolid {
                        kind: SolidKind::Roof { ridge_y: true },
                        at: [dx0 + 0.05, -0.25, h + 2.20],
                        size: [1.7, 1.5, 0.55],
                        mat: roof,
                    });
                }
            } else {
                out.push(BuildingSolid {
                    kind: SolidKind::Roof { ridge_y: false },
                    at: [x0, -0.30, h],
                    size: [w, d + 0.30, 2.3],
                    mat: roof,
                });
            }
            if full {
                let brick = Mat::of("#a8644e", "brick", false, 0.0);
                let stone = Mat::of("#b9b5ad", "concrete", false, 0.0);
                let sill = Mat::of("#e3ddd0", "concrete", false, 0.0);
                let trim = Mat::of("#ece7dc", "plaster", false, 0.0);
                let step_x = (f64::from(door_bay) * BAY + 0.5).clamp(x0, x1 - 2.2);
                push_box(&mut out, [step_x, -0.75, 0.0], [2.2, 0.75, 0.16], stone);
                let cx = (x0 + w * 0.25 + f64::from(rng.below(3))).min(x1 - 0.8);
                push_box(&mut out, [cx, d * 0.5, h + 1.0], [0.7, 0.7, 1.9], brick);
                if near {
                    let mut extra = Rng::new(u64::from(lot.seed) ^ 0x05ee_d0e9);
                    let shutter = Mat::of(
                        ["#3f5f4a", "#40506a", "#6b4a3a", "#55595c"][(lot.seed % 4) as usize],
                        "planks",
                        false,
                        0.0,
                    );
                    push_near_facade(
                        &mut out,
                        lot,
                        &NearFacade {
                            x_lo: x0,
                            x_hi: x1,
                            y_front: 0.0,
                            z0: 0.0,
                            floors: u32::from(lot.floors),
                            style,
                            wall: wall_solid,
                            trim: sill,
                            dark: door,
                            shutter,
                            roof,
                            door_bay: Some(door_bay),
                            kind: ZoneKind::Rowhouses,
                        },
                        &mut extra,
                    );
                    // Core stands `REC` behind front; pushed after the facade piers so an
                    // exposed outer side wall (`-x`/`+x`) wins any depth tie along the
                    // `(x0, REC)` / `(x1, REC)` seam against the hidden core `-y` face.
                    push_core_box(&mut out, [x0, REC, 0.0], [w, d - REC, h], wall_solid);
                    // String course and eaves cornice.
                    push_box(&mut out, [x0, -0.06, BAY - 0.16], [w, 0.06, 0.16], trim);
                    push_box(&mut out, [x0, -0.22, h - 0.32], [w, 0.22, 0.32], trim);
                    push_box(&mut out, [x0, -0.32, h - 0.10], [w, 0.32, 0.10], trim);
                    // Chimney pots.
                    let pot = Mat::of("#a0583c", "brick", false, 0.0);
                    out.push(BuildingSolid {
                        kind: SolidKind::Cylinder { sides: 8 },
                        at: [cx + 0.1, d * 0.5 + 0.25, h + 2.9],
                        size: [0.2, 0.2, 0.4],
                        mat: pot,
                    });
                    out.push(BuildingSolid {
                        kind: SolidKind::Cylinder { sides: 8 },
                        at: [cx + 0.4, d * 0.5 + 0.25, h + 2.9],
                        size: [0.2, 0.2, 0.33],
                        mat: pot,
                    });
                } else {
                    push_box(&mut out, [x0, -0.06, 0.0], [w, 0.06, 0.55], brick);
                    let dx = (f64::from(door_bay) * BAY + 0.72).clamp(x0, x1 - 1.76);
                    push_box(&mut out, [dx, -0.14, 0.0], [1.76, 0.14, 2.78], door);
                }
            }
        }
        ZoneKind::Shops => {
            let wall_hex = pick(&mut rng, &["#d8cdb8", "#c7b9a2", "#b9c2c4", "#dfd2c2", "#c9a48c"]);
            let front_hex = pick(&mut rng, &["#3f4a52", "#5b4636", "#2f4f45", "#6a3030", "#3a3f66"]);
            let wall_tex = Mat::of(wall_hex, "windows", false, 0.0);
            let wall_solid = Mat::of(wall_hex, "plaster", false, 0.0);
            let front = Mat::of(front_hex, "shopfront", false, 0.0);
            let cap = Mat::of(
                ["#8c8c88", "#7a746c", "#9a958c", "#6f7276", "#857a6e"][(lot.seed % 5) as usize],
                "concrete",
                false,
                0.0,
            );

            push_box(&mut out, [x0, 0.0, 0.0], [w, d, BAY], front);
            if !near {
                push_box(&mut out, [x0, 0.0, BAY], [w, d, h - BAY], wall_tex);
            }
            push_box(&mut out, [x0, -0.15, h], [w, d + 0.15, 0.35], cap);
            if full {
                let sign = Mat::of(
                    pick(&mut rng, &["#e04a3a", "#2e8fd0", "#f0b429", "#39a86b", "#d95fa5", "#f2f2f2"]),
                    "plain",
                    false,
                    2.2,
                );
                let awning =
                    Mat::of(pick(&mut rng, &["#b33a2e", "#2f6f9a", "#2f7a55", "#c98a1e"]), "stripes", false, 0.0);
                let metal = Mat::of("#9aa0a4", "metal", false, 0.0);
                push_box(&mut out, [x0 + 0.45, -0.20, BAY - 0.50], [(w - 0.90).max(0.5), 0.20, 0.62], sign);
                out.push(BuildingSolid {
                    kind: SolidKind::Box { tilt_x: 14.0 },
                    at: [x0 + 0.28, -1.45, 2.45],
                    size: [(w - 0.56).max(0.5), 1.40, 0.07],
                    mat: awning,
                });
                push_box(&mut out, [x0 + w * 0.2, d * 0.3, h + 0.35], [1.4, 1.0, 0.8], metal);
                if near {
                    let mut extra = Rng::new(u64::from(lot.seed) ^ 0x05ee_d0e9);
                    let stone = Mat::of("#e6e0d3", "concrete", false, 0.0);
                    let dark = Mat::of("#202224", "metal", false, 0.0);
                    let slate = Mat::of("#5f646b", "tiles", false, 0.0);
                    let shutter = Mat::of("#2f3a40", "planks", false, 0.0);
                    push_near_facade(
                        &mut out,
                        lot,
                        &NearFacade {
                            x_lo: x0,
                            x_hi: x1,
                            y_front: 0.0,
                            z0: BAY,
                            floors: u32::from(lot.floors).saturating_sub(1),
                            style: [0, 3, 2, 0][style as usize],
                            wall: wall_solid,
                            trim: stone,
                            dark,
                            shutter,
                            roof: slate,
                            door_bay: None,
                            kind: ZoneKind::Shops,
                        },
                        &mut extra,
                    );
                    push_core_box(&mut out, [x0, REC, BAY], [w, d - REC, h - BAY], wall_solid);
                    push_box(&mut out, [x0, -0.30, h - 0.45], [w, 0.30, 0.45], stone);
                    push_box(&mut out, [x0, -0.15, h + 0.35], [w, 0.20, 0.55], stone);
                    let pier = Mat::of("#3a3c3f", "planks", false, 0.0);
                    let bays = (lot.width / BAY + 0.5).floor() as u32;
                    for b in 0..=bays {
                        let px = (f64::from(b) * BAY - 0.14).clamp(x0, x1 - 0.28);
                        push_box(&mut out, [px, -0.12, 0.0], [0.28, 0.12, BAY - 0.52], pier);
                    }
                    if extra.below(2) == 0 {
                        let blade = Mat::of(
                            pick(&mut extra, &["#f2f2f2", "#e04a3a", "#2e8fd0", "#f0b429"]),
                            "plain",
                            false,
                            2.8,
                        );
                        let bx = (x1 - 0.65).max(x0 + 0.2);
                        push_box(&mut out, [bx, -1.15, BAY + 1.05], [0.05, 1.15, 0.05], dark);
                        push_box(&mut out, [bx - 0.04, -1.05, BAY + 0.30], [0.13, 0.85, 0.65], blade);
                    }
                    match style {
                        0 | 2 => out.push(BuildingSolid {
                            kind: SolidKind::Roof { ridge_y: false },
                            at: [x0, 0.06, h + 0.35],
                            size: [w, (d - 0.08).max(1.0), 2.4],
                            mat: slate,
                        }),
                        _ => {
                            // Roof water tank on legs.
                            let tx = (x0 + w * 0.65).min(x1 - 2.1);
                            let ty = (d * 0.50).min(d - 2.1);
                            for (lx, ly) in [(0.0, 0.0), (1.6, 0.0), (0.0, 1.6), (1.6, 1.6)] {
                                push_box(&mut out, [tx + lx, ty + ly, h + 0.35], [0.12, 0.12, 1.6], metal);
                            }
                            out.push(BuildingSolid {
                                kind: SolidKind::Cylinder { sides: 10 },
                                at: [tx - 0.1, ty - 0.1, h + 1.95],
                                size: [1.9, 1.9, 1.8],
                                mat: metal,
                            });
                            out.push(BuildingSolid {
                                kind: SolidKind::Cone { sides: 10 },
                                at: [tx - 0.15, ty - 0.15, h + 3.75],
                                size: [2.0, 2.0, 0.6],
                                mat: metal,
                            });
                        }
                    }
                }
            }
        }
        ZoneKind::Offices => {
            let wall_hex = pick(&mut rng, &["#a9bac7", "#c2bcb0", "#93a0ac", "#cfd3d6", "#b0a595"]);
            let wall_tex = Mat::of(wall_hex, "windows", false, 0.0);
            let wall_solid = Mat::of(wall_hex, "concrete", false, 0.0);
            let lobby = Mat::of("#2c3338", "shopfront", false, 0.0);
            let cap = Mat::of(
                ["#7d7f80", "#6c6964", "#8e8a84", "#62666a", "#77706a"][(lot.seed % 5) as usize],
                "concrete",
                false,
                0.0,
            );
            // E10 setback on tall offices (>= 7 floors): top two floors step back 2.6 m.
            let back = if near && lot.floors >= 7 { 2.6 } else { 0.0 };
            let low = h - 2.0 * BAY;

            push_box(&mut out, [x0, 0.0, 0.0], [w, d, BAY], lobby);
            if !near {
                push_box(&mut out, [x0, 0.0, BAY], [w, d, h - BAY], wall_tex);
            }
            push_box(&mut out, [x0, back - 0.20, h], [w, d - back + 0.20, 0.50], cap);
            if full {
                let metal = Mat::of("#9aa0a4", "metal", false, 0.0);
                let dark = Mat::of("#3a3f44", "metal", false, 0.0);
                let cx = (x0 + w * 0.5 - 2.4).clamp(x0, x1 - 4.8);
                push_box(&mut out, [cx, -1.80, BAY - 0.25], [4.8f64.min(w), 1.80, 0.22], dark);
                push_box(&mut out, [x0 + w * 0.15, d * 0.25, h + 0.50], [2.2, 1.4, 1.1], metal);
                push_box(&mut out, [x0 + w * 0.55, d * 0.50, h + 0.50], [3.2, 3.2, 2.6], cap);
                out.push(BuildingSolid {
                    kind: SolidKind::Cylinder { sides: 8 },
                    at: [x0 + w * 0.8, d * 0.35, h + 0.50],
                    size: [0.14, 0.14, 5.0],
                    mat: dark,
                });
                if near {
                    let mut extra = Rng::new(u64::from(lot.seed) ^ 0x05ee_d0e9);
                    let fin = Mat::of("#c9ccce", "concrete", false, 0.0);
                    if back > 0.0 {
                        push_near_facade(
                            &mut out,
                            lot,
                            &NearFacade {
                                x_lo: x0,
                                x_hi: x1,
                                y_front: 0.0,
                                z0: BAY,
                                floors: u32::from(lot.floors) - 3,
                                style,
                                wall: wall_solid,
                                trim: fin,
                                dark,
                                shutter: dark,
                                roof: cap,
                                door_bay: None,
                                kind: ZoneKind::Offices,
                            },
                            &mut extra,
                        );
                        push_near_facade(
                            &mut out,
                            lot,
                            &NearFacade {
                                x_lo: x0,
                                x_hi: x1,
                                y_front: back,
                                z0: low,
                                floors: 2,
                                style,
                                wall: wall_solid,
                                trim: fin,
                                dark,
                                shutter: dark,
                                roof: cap,
                                door_bay: None,
                                kind: ZoneKind::Offices,
                            },
                            &mut extra,
                        );
                        push_core_box(&mut out, [x0, REC, BAY], [w, d - REC, low - BAY], wall_solid);
                        push_core_box(&mut out, [x0, REC + back, low], [w, d - REC - back, h - low], wall_solid);
                        // Terrace slab and rail.
                        push_box(&mut out, [x0, -0.35, low], [w, 0.35, 0.25], cap);
                        push_box(&mut out, [x0, -0.25, low + 1.05], [w, 0.06, 0.06], dark);
                        let posts = (w / 1.8) as u32;
                        for k in 0..=posts {
                            let px = (x0 + f64::from(k) * 1.8).min(x1 - 0.05);
                            push_box(&mut out, [px, -0.24, low + 0.25], [0.05, 0.05, 0.80], dark);
                        }
                    } else {
                        push_near_facade(
                            &mut out,
                            lot,
                            &NearFacade {
                                x_lo: x0,
                                x_hi: x1,
                                y_front: 0.0,
                                z0: BAY,
                                floors: u32::from(lot.floors) - 1,
                                style,
                                wall: wall_solid,
                                trim: fin,
                                dark,
                                shutter: dark,
                                roof: cap,
                                door_bay: None,
                                kind: ZoneKind::Offices,
                            },
                            &mut extra,
                        );
                        push_core_box(&mut out, [x0, REC, BAY], [w, d - REC, h - BAY], wall_solid);
                    }
                    // Front and back parapets (kept inside `d - 0.22` so never coplanar with lot behind!).
                    push_box(&mut out, [x0, back - 0.20, h + 0.50], [w, 0.20, 0.90], cap);
                    push_box(&mut out, [x0, d - 0.22, h + 0.50], [w, 0.20, 0.90], cap);
                }
            }
        }
        ZoneKind::Park => {}
    }
    out
}

/// Corner turrets for a `Shops` or `Offices` block in `Band::Near` (world space).
/// Each tuple is `(lot_index, BuildingSolid in world coordinates with z from 0)`.
pub fn corner_turrets(def: &DistrictDef, bx: u32, by: u32, lots: &[Lot]) -> Vec<(u32, BuildingSolid)> {
    let zone = def.zone(bx, by);
    if !matches!(zone, ZoneKind::Shops | ZoneKind::Offices) {
        return Vec::new();
    }
    let lo = def.block_lo(bx, by);
    let [bw, bh] = def.block;
    let wall = Mat::of("#d6cdbd", "windows", false, 0.0);
    let copper = Mat::of("#5f8f7f", "metal", false, 0.0);
    let stone = Mat::of("#e3ddd0", "concrete", false, 0.0);
    let r = 2.4;
    let mut out = Vec::new();
    for (cx, cy) in [
        (lo[0] + 2.6, lo[1] + 2.6),
        (lo[0] + bw - 2.6, lo[1] + 2.6),
        (lo[0] + 2.6, lo[1] + bh - 2.6),
        (lo[0] + bw - 2.6, lo[1] + bh - 2.6),
    ] {
        let Some(lot) = lots.iter().find(|l| {
            if l.empty {
                return false;
            }
            let (rlo, rhi) = l.footprint_rect();
            cx >= rlo[0] && cx <= rhi[0] && cy >= rlo[1] && cy <= rhi[1]
        }) else {
            continue;
        };
        let h = f64::from(lot.floors + 1) * BAY;
        // Start turret at `KERB + 0.02` so its base never lies in the pavement plane.
        out.push((
            lot.index,
            BuildingSolid {
                kind: SolidKind::Cylinder { sides: 8 },
                at: [cx - r, cy - r, KERB + 0.02],
                size: [2.0 * r, 2.0 * r, h - 0.02],
                mat: wall,
            },
        ));
        out.push((
            lot.index,
            BuildingSolid {
                kind: SolidKind::Cylinder { sides: 8 },
                at: [cx - r - 0.22, cy - r - 0.22, KERB + h],
                size: [2.0 * r + 0.44, 2.0 * r + 0.44, 0.45],
                mat: stone,
            },
        ));
        out.push((
            lot.index,
            BuildingSolid {
                kind: SolidKind::Cone { sides: 8 },
                at: [cx - r - 0.1, cy - r - 0.1, KERB + h + 0.45],
                size: [2.0 * r + 0.2, 2.0 * r + 0.2, 4.5],
                mat: copper,
            },
        ));
    }
    out
}

// ---------------------------------------------------------------------------
// Coplanar-buildings check (W0210, E10 section 5) — native linter only (not in wasm player).

#[cfg(not(target_arch = "wasm32"))]
mod coplanar {
    use super::*;

    /// One flat face of a building in world space, used by [`find_coplanar_faces`].
    #[derive(Clone, Debug)]
    pub struct PlaneFace {
        pub building: u32,
        pub normal: [f64; 3],
        pub d: f64,
        pub aabb: [f64; 6],
        pub corners: Vec<[f64; 3]>,
    }

    /// A detected pair of overlapping coplanar faces from two different buildings.
    #[derive(Clone, Debug, PartialEq)]
    pub struct CoplanarHit {
        pub block: [u32; 2],
        pub band: Band,
        pub a: u32,
        pub b: u32,
        pub normal: [f64; 3],
        pub d: f64,
    }

    fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }

    fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn unit3(v: [f64; 3]) -> Option<[f64; 3]> {
        let l = dot3(v, v).sqrt();
        (l > 1e-9).then_some([v[0] / l, v[1] / l, v[2] / l])
    }

    /// Extract world-space flat faces from a `BuildingSolid` placed via `to_world`.
    pub fn solid_world_faces(
        building: u32,
        s: &BuildingSolid,
        to_world: &dyn Fn([f64; 3]) -> [f64; 3],
        out: &mut Vec<PlaneFace>,
    ) {
        let mut push_poly = |pts: Vec<[f64; 3]>| {
            if pts.len() < 3 {
                return;
            }
            let e1 = sub3(pts[1], pts[0]);
            let e2 = sub3(pts[2], pts[0]);
            if let Some(n) = unit3(cross3(e1, e2)) {
                let d = dot3(n, pts[0]);
                let mut aabb = [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ];
                for &p in &pts {
                    aabb[0] = aabb[0].min(p[0]);
                    aabb[1] = aabb[1].min(p[1]);
                    aabb[2] = aabb[2].min(p[2]);
                    aabb[3] = aabb[3].max(p[0]);
                    aabb[4] = aabb[4].max(p[1]);
                    aabb[5] = aabb[5].max(p[2]);
                }
                out.push(PlaneFace { building, normal: n, d, aabb, corners: pts });
            }
        };
        let [ax, ay, az] = s.at;
        let [sx, sy, sz] = s.size;
        match &s.kind {
            SolidKind::Box { .. } | SolidKind::CoreBox => {
                let tilt = match &s.kind {
                    SolidKind::Box { tilt_x } => *tilt_x,
                    _ => 0.0,
                };
                let (sn, cs) = if tilt != 0.0 { sin_cos_deg64(tilt) } else { (0.0, 1.0) };
                let my = ay + sy * 0.5;
                let mz = az + sz * 0.5;
                let corner = |i: usize| {
                    let x = ax + if i & 1 != 0 { sx } else { 0.0 };
                    let y0 = ay + if i & 2 != 0 { sy } else { 0.0 } - my;
                    let z0 = az + if i & 4 != 0 { sz } else { 0.0 } - mz;
                    to_world([x, my + y0 * cs - z0 * sn, mz + y0 * sn + z0 * cs])
                };
                let c: [[f64; 3]; 8] = std::array::from_fn(corner);
                for quad in [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]] {
                    push_poly(quad.iter().map(|&i| c[i]).collect());
                }
            }
            SolidKind::Roof { ridge_y } => {
                let p = |x, y, z| to_world([ax + x * sx, ay + y * sy, az + z * sz]);
                if !ridge_y {
                    let (b0, b1, b2, b3) = (p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(1.0, 1.0, 0.0), p(0.0, 1.0, 0.0));
                    let (r0, r1) = (p(0.0, 0.5, 1.0), p(1.0, 0.5, 1.0));
                    push_poly(vec![b0, b1, r1, r0]);
                    push_poly(vec![b2, b3, r0, r1]);
                    push_poly(vec![b3, b0, r0]);
                    push_poly(vec![b1, b2, r1]);
                    push_poly(vec![b0, b3, b2, b1]);
                } else {
                    let (b0, b1, b2, b3) = (p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(1.0, 1.0, 0.0), p(0.0, 1.0, 0.0));
                    let (r0, r1) = (p(0.5, 0.0, 1.0), p(0.5, 1.0, 1.0));
                    push_poly(vec![b1, b2, r1, r0]);
                    push_poly(vec![b3, b0, r0, r1]);
                    push_poly(vec![b0, b1, r0]);
                    push_poly(vec![b2, b3, r1]);
                    push_poly(vec![b0, b3, b2, b1]);
                }
            }
            SolidKind::Cylinder { sides } => {
                let n = (*sides).max(3) as usize;
                let (rx, ry) = (sx * 0.5, sy * 0.5);
                let (cx, cy) = (ax + rx, ay + ry);
                let mut bot = Vec::with_capacity(n);
                let mut top = Vec::with_capacity(n);
                for i in 0..n {
                    let (sn, cs) = sin_cos_deg64(360.0 * i as f64 / n as f64);
                    bot.push(to_world([cx + rx * cs, cy + ry * sn, az]));
                    top.push(to_world([cx + rx * cs, cy + ry * sn, az + sz]));
                }
                for i in 0..n {
                    let j = (i + 1) % n;
                    push_poly(vec![bot[i], bot[j], top[j], top[i]]);
                }
                push_poly(top);
                bot.reverse();
                push_poly(bot);
            }
            SolidKind::Cone { sides } => {
                let n = (*sides).max(3) as usize;
                let (rx, ry) = (sx * 0.5, sy * 0.5);
                let (cx, cy) = (ax + rx, ay + ry);
                let apex = to_world([cx, cy, az + sz]);
                let mut bot = Vec::with_capacity(n);
                for i in 0..n {
                    let (sn, cs) = sin_cos_deg64(360.0 * i as f64 / n as f64);
                    bot.push(to_world([cx + rx * cs, cy + ry * sn, az]));
                }
                for i in 0..n {
                    let j = (i + 1) % n;
                    push_poly(vec![bot[i], bot[j], apex]);
                }
                bot.reverse();
                push_poly(bot);
            }
            SolidKind::Prism { outline } => {
                let n = outline.len();
                if n < 3 {
                    return;
                }
                let front: Vec<[f64; 3]> =
                    outline.iter().map(|c| to_world([ax + c[0] * sx, ay, az + c[1] * sz])).collect();
                let back: Vec<[f64; 3]> =
                    outline.iter().map(|c| to_world([ax + c[0] * sx, ay + sy, az + c[1] * sz])).collect();
                for i in 0..n {
                    let j = (i + 1) % n;
                    push_poly(vec![front[i], back[i], back[j], front[j]]);
                }
                push_poly(front);
                let mut back_rev = back;
                back_rev.reverse();
                push_poly(back_rev);
            }
            SolidKind::Arch => {
                for seg in arch_segments() {
                    let sub = BuildingSolid {
                        kind: SolidKind::Prism { outline: seg.to_vec() },
                        at: s.at,
                        size: s.size,
                        mat: s.mat,
                    };
                    solid_world_faces(building, &sub, to_world, out);
                }
            }
            SolidKind::Mansard { ring } => {
                let n = ring.len();
                if n < 3 {
                    return;
                }
                let left: Vec<[f64; 3]> = ring.iter().map(|c| to_world([ax, c[0], c[1]])).collect();
                let right: Vec<[f64; 3]> = ring.iter().map(|c| to_world([ax + sx, c[0], c[1]])).collect();
                for i in 0..n {
                    let j = (i + 1) % n;
                    push_poly(vec![left[i], right[i], right[j], left[j]]);
                }
                push_poly(left);
                let mut right_rev = right;
                right_rev.reverse();
                push_poly(right_rev);
            }
        }
    }

    /// Project a face onto its plane's orthonormal basis `(u, v)` and return its 2D AABB `[umin, vmin, umax, vmax]`.
    fn plane_basis(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        let ref_v = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let u = unit3(cross3(ref_v, n)).unwrap_or([1.0, 0.0, 0.0]);
        let v = cross3(n, u);
        (u, v)
    }

    /// Sutherland-Hodgman clip of convex polygon `subject` against convex polygon `clip`, returning the overlap area.
    fn convex_overlap_area(subject: &[[f64; 2]], clip: &[[f64; 2]]) -> f64 {
        if subject.len() < 3 || clip.len() < 3 {
            return 0.0;
        }
        let mut poly: Vec<[f64; 2]> = subject.to_vec();
        let cross2 =
            |a: [f64; 2], b: [f64; 2], p: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        // Ensure clip is counter-clockwise.
        let mut signed = 0.0;
        for i in 0..clip.len() {
            let j = (i + 1) % clip.len();
            signed += clip[i][0] * clip[j][1] - clip[j][0] * clip[i][1];
        }
        let sign = if signed >= 0.0 { 1.0 } else { -1.0 };
        for i in 0..clip.len() {
            let a = clip[i];
            let b = clip[(i + 1) % clip.len()];
            let mut next = Vec::with_capacity(poly.len() + 1);
            for k in 0..poly.len() {
                let p0 = poly[k];
                let p1 = poly[(k + 1) % poly.len()];
                let d0 = sign * cross2(a, b, p0);
                let d1 = sign * cross2(a, b, p1);
                if d0 >= 0.0 {
                    next.push(p0);
                }
                if (d0 >= 0.0) != (d1 >= 0.0) {
                    let t = d0 / (d0 - d1);
                    next.push([p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t]);
                }
            }
            poly = next;
            if poly.len() < 3 {
                return 0.0;
            }
        }
        let mut area = 0.0;
        for i in 0..poly.len() {
            let j = (i + 1) % poly.len();
            area += poly[i][0] * poly[j][1] - poly[j][0] * poly[i][1];
        }
        area.abs() * 0.5
    }

    type BucketEntry = (i16, i16, i16, i64, u32);

    /// Find the first pair of overlapping coplanar faces belonging to two different
    /// buildings (`W0210`). Buckets faces by quantized normal and plane offset so
    /// checking a block runs in near-linear time.
    #[inline(never)]
    pub fn find_coplanar_faces(faces: &[PlaneFace]) -> Option<(u32, u32, [f64; 3], f64)> {
        const EPS_D: f64 = 0.005;
        const EPS_AREA: f64 = 1.0e-4;
        // Bucket by quantized normal direction (1/100) and plane offset (1 cm) via an in-place heapsort
        // (avoids `BTreeMap` and `slice::sort_unstable` code bloat while keeping O(n log n) speed).
        let mut keys: Vec<BucketEntry> = Vec::with_capacity(faces.len() * 2);
        for (idx, f) in faces.iter().enumerate() {
            let qn0 = (f.normal[0] * 100.0).round() as i16;
            let qn1 = (f.normal[1] * 100.0).round() as i16;
            let qn2 = (f.normal[2] * 100.0).round() as i16;
            let qd = (f.d / 0.01).floor() as i64;
            let i = idx as u32;
            // Enter in qd and qd+1 so pairs straddling a 1 cm bucket boundary are still compared.
            keys.push((qn0, qn1, qn2, qd, i));
            keys.push((qn0, qn1, qn2, qd + 1, i));
        }
        let n = keys.len();
        let sift_keys = |s: &mut [BucketEntry], mut root: usize, end: usize| {
            loop {
                let left = root * 2 + 1;
                if left >= end {
                    break;
                }
                let right = left + 1;
                let best = if right < end && s[right] > s[left] { right } else { left };
                if s[best] <= s[root] {
                    break;
                }
                s.swap(root, best);
                root = best;
            }
        };
        for start in (0..n / 2).rev() {
            sift_keys(&mut keys, start, n);
        }
        for end in (1..n).rev() {
            keys.swap(0, end);
            sift_keys(&mut keys, 0, end);
        }
        let mut group: Vec<usize> = Vec::new();
        let mut pos = 0usize;
        while pos < keys.len() {
            let (k0, k1, k2, k3, _) = keys[pos];
            group.clear();
            while pos < keys.len() && keys[pos].0 == k0 && keys[pos].1 == k1 && keys[pos].2 == k2 && keys[pos].3 == k3 {
                group.push(keys[pos].4 as usize);
                pos += 1;
            }
            if group.len() < 2 {
                continue;
            }
            let first_b = faces[group[0]].building;
            if group.iter().all(|&idx| faces[idx].building == first_b) {
                continue;
            }
            // Sweep-and-prune along the axis with the widest spread (x, unless plane is normal to x).
            let axis = if faces[group[0]].normal[0].abs() > 0.9 { 1 } else { 0 };
            let gn = group.len();
            let gt = |a: usize, b: usize| {
                faces[a].aabb[axis].total_cmp(&faces[b].aabb[axis]).then(a.cmp(&b)) == std::cmp::Ordering::Greater
            };
            let sift_group = |s: &mut [usize], mut root: usize, end: usize| {
                loop {
                    let left = root * 2 + 1;
                    if left >= end {
                        break;
                    }
                    let right = left + 1;
                    let best = if right < end && gt(s[right], s[left]) { right } else { left };
                    if !gt(s[best], s[root]) {
                        break;
                    }
                    s.swap(root, best);
                    root = best;
                }
            };
            for start in (0..gn / 2).rev() {
                sift_group(&mut group, start, gn);
            }
            for end in (1..gn).rev() {
                group.swap(0, end);
                sift_group(&mut group, 0, end);
            }
            for i in 0..group.len() {
                let fa = &faces[group[i]];
                let max_a = fa.aabb[axis + 3] - 1e-4;
                for &j_idx in &group[i + 1..] {
                    let fb = &faces[j_idx];
                    if fb.aabb[axis] >= max_a {
                        break;
                    }
                    if fa.building == fb.building {
                        continue;
                    }
                    // 3D AABB overlap filter (with 1 cm slack along the plane normal).
                    if fa.aabb[3] <= fb.aabb[0] - 0.01
                        || fb.aabb[3] <= fa.aabb[0] - 0.01
                        || fa.aabb[4] <= fb.aabb[1] - 0.01
                        || fb.aabb[4] <= fa.aabb[1] - 0.01
                        || fa.aabb[5] <= fb.aabb[2] - 0.01
                        || fb.aabb[5] <= fa.aabb[2] - 0.01
                    {
                        continue;
                    }
                    if dot3(fa.normal, fb.normal) < 0.9995 || (fa.d - fb.d).abs() >= EPS_D {
                        continue;
                    }
                    let (u, v) = plane_basis(fa.normal);
                    let proj = |pts: &[[f64; 3]]| -> (Vec<[f64; 2]>, [f64; 4]) {
                        let mut p2 = Vec::with_capacity(pts.len());
                        let mut bb = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
                        for &p in pts {
                            let q = [dot3(p, u), dot3(p, v)];
                            bb[0] = bb[0].min(q[0]);
                            bb[1] = bb[1].min(q[1]);
                            bb[2] = bb[2].max(q[0]);
                            bb[3] = bb[3].max(q[1]);
                            p2.push(q);
                        }
                        (p2, bb)
                    };
                    let (pa, ba) = proj(&fa.corners);
                    let (pb, bb) = proj(&fb.corners);
                    if ba[2] <= bb[0] + 1e-4 || bb[2] <= ba[0] + 1e-4 || ba[3] <= bb[1] + 1e-4 || bb[3] <= ba[1] + 1e-4
                    {
                        continue;
                    }
                    if convex_overlap_area(&pa, &pb) > EPS_AREA {
                        return Some((fa.building.min(fb.building), fa.building.max(fb.building), fa.normal, fa.d));
                    }
                }
            }
        }
        None
    }

    /// Check every unique block of `def` (its `repeat` tile, plus any block touched
    /// by a bent road) across all three bands for coplanar faces between different
    /// buildings (`W0210`).
    #[inline(never)]
    pub fn check_coplanar_district(def: &DistrictDef) -> Vec<CoplanarHit> {
        let bent = bent_road_segments(def);
        let rx = def.repeat[0].min(def.blocks[0]);
        let ry = def.repeat[1].min(def.blocks[1]);
        let [bw, bh] = def.block;
        let check_beyond = !bent.is_empty() && (rx < def.blocks[0] || ry < def.blocks[1]);
        let nx = if check_beyond { def.blocks[0] } else { rx };
        let ny = if check_beyond { def.blocks[1] } else { ry };
        let mut hits = Vec::new();
        for bx in 0..nx {
            for by in 0..ny {
                if !(bx < rx && by < ry) {
                    let lo = def.block_lo(bx, by);
                    let hi = [lo[0] + bw, lo[1] + bh];
                    if !bent.iter().any(|s| s.hits_rect(lo, hi, 1.0)) {
                        continue;
                    }
                }
                let lots = lots_of_block(def, bx, by, &bent);
                if lots.len() < 2 {
                    continue;
                }
                for band in [Band::Near, Band::Full, Band::Bare] {
                    let mut faces = Vec::new();
                    for lot in &lots {
                        if lot.empty {
                            continue;
                        }
                        let solids = building_solids(lot, band);
                        for s in &solids {
                            solid_world_faces(lot.index, s, &|p| lot.world_point(p), &mut faces);
                        }
                    }
                    if band == Band::Near {
                        for (lot_idx, s) in corner_turrets(def, bx, by, &lots) {
                            solid_world_faces(lot_idx, &s, &|p| p, &mut faces);
                        }
                    }
                    if let Some((a, b, normal, d)) = find_coplanar_faces(&faces) {
                        hits.push(CoplanarHit { block: [bx, by], band, a, b, normal, d });
                        break;
                    }
                }
            }
        }
        hits
    }

    /// World-space plane faces of a placed shaped entity in a district scene, for
    /// the coplanar-buildings check (`W0210`). Returns its faces and its XY AABB
    /// `[min_x, min_y, max_x, max_y]` in metres.
    pub fn entity_world_faces(
        building_id: u32,
        e: &crate::defs::EntityDef,
        cell: f64,
        out: &mut Vec<PlaneFace>,
    ) -> Option<[f64; 4]> {
        let shapes = e.shapes.as_deref()?;
        if shapes.is_empty() || !e.enabled || e.screen_pos.is_some() {
            return None;
        }
        let fp = e.covered();
        let (ox, oy, oz, heading_deg) = if let Some([mx, my, mz]) = e.at {
            let half = 0.5 * f64::from(fp[0].max(fp[1])) * cell;
            (mx - half, my - half, mz, e.heading.unwrap_or(0.0))
        } else {
            (
                f64::from(e.pos[0]) * cell,
                f64::from(e.pos[1]) * cell,
                f64::from(e.pos[2]) * cell,
                f64::from(e.turn) * 90.0,
            )
        };
        let (cx, cy) = if let Some([mx, my, _]) = e.at {
            (mx, my)
        } else {
            (ox + 0.5 * f64::from(fp[0]) * cell, oy + 0.5 * f64::from(fp[1]) * cell)
        };
        let (sn, cs) = rwgpuengine_core::math::sin_cos_deg64(heading_deg);
        let to_world = |p: [f64; 3]| -> [f64; 3] {
            let wx = ox + p[0];
            let wy = oy + p[1];
            let wz = oz + p[2];
            if heading_deg == 0.0 {
                [wx, wy, wz]
            } else {
                let dx = wx - cx;
                let dy = wy - cy;
                [cx + dx * cs - dy * sn, cy + dx * sn + dy * cs, wz]
            }
        };
        let mat = Mat::of("#808080", "concrete", false, 0.0);
        let mut bb = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        let start = out.len();
        for s in shapes {
            if s.more.is_some() {
                continue;
            }
            let kind = match s.kind {
                crate::defs::ShapeKind::Box => SolidKind::Box { tilt_x: 0.0 },
                _ => continue,
            };
            let bs = BuildingSolid {
                kind,
                at: [f64::from(s.at[0]) * cell, f64::from(s.at[1]) * cell, f64::from(s.at[2]) * cell],
                size: [f64::from(s.size[0]) * cell, f64::from(s.size[1]) * cell, f64::from(s.size[2]) * cell],
                mat,
            };
            solid_world_faces(building_id, &bs, &to_world, out);
        }
        if out.len() == start {
            return None;
        }
        for f in &out[start..] {
            for &c in &f.corners {
                bb[0] = bb[0].min(c[0]);
                bb[1] = bb[1].min(c[1]);
                bb[2] = bb[2].max(c[0]);
                bb[3] = bb[3].max(c[1]);
            }
        }
        Some(bb)
    }

    /// A coplanar hit involving a placed entity in a district scene (`W0210`).
    #[derive(Clone, Debug)]
    pub enum EntityCoplanarHit {
        /// Entity `entity_idx` shares a plane with earlier entity `other_idx`.
        WithEntity { entity_idx: usize, other_idx: usize },
        /// Entity `entity_idx` shares a plane with a generated building in `block`.
        WithDistrict { entity_idx: usize, block: [u32; 2], building: u32 },
    }

    /// Check placed shaped entities in a district scene against each other and
    /// against any district blocks their AABB overlaps (`W0210`). Entities that
    /// allow `W0210` are skipped.
    pub fn check_entities_in_district(
        entities: &[crate::defs::EntityDef],
        def: &DistrictDef,
        cell: f64,
    ) -> Vec<EntityCoplanarHit> {
        let allows = |e: &crate::defs::EntityDef| e.allow.iter().any(|a| a.eq_ignore_ascii_case("W0210"));
        let mut entity_faces: Vec<(usize, [f64; 4], Vec<PlaneFace>)> = Vec::new();
        for (i, e) in entities.iter().enumerate() {
            if allows(e) {
                continue;
            }
            let mut faces = Vec::new();
            if let Some(bb) = entity_world_faces(i as u32, e, cell, &mut faces) {
                entity_faces.push((i, bb, faces));
            }
        }
        if entity_faces.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        // 1. Entity vs earlier entity (check only pairs whose XY AABBs are within 1 cm).
        for a in 0..entity_faces.len() {
            let (ia, bba, fa) = &entity_faces[a];
            for (ib, bbb, fb) in &entity_faces[..a] {
                if bba[2] < bbb[0] - 0.01 || bbb[2] < bba[0] - 0.01 || bba[3] < bbb[1] - 0.01 || bbb[3] < bba[1] - 0.01
                {
                    continue;
                }
                let mut combined = Vec::with_capacity(fa.len() + fb.len());
                combined.extend_from_slice(fb);
                combined.extend_from_slice(fa);
                if find_coplanar_faces(&combined).is_some() {
                    hits.push(EntityCoplanarHit::WithEntity { entity_idx: *ia, other_idx: *ib });
                    break;
                }
            }
        }
        // 2. Entity vs overlapping district blocks.
        let bent = bent_road_segments(def);
        let [px, py] = def.pitch();
        let mut block_cache: Vec<((u32, u32), Vec<PlaneFace>)> = Vec::new();
        for (ie, bb, fe) in &entity_faces {
            if hits.iter().any(|h| matches!(h, EntityCoplanarHit::WithEntity { entity_idx, .. } if entity_idx == ie)) {
                continue;
            }
            let bx0 = ((bb[0] - def.street * 0.5 - 0.05) / px).floor().max(0.0) as u32;
            let by0 = ((bb[1] - def.street * 0.5 - 0.05) / py).floor().max(0.0) as u32;
            let bx1 =
                (((bb[2] - def.street * 0.5 + 0.05) / px).floor().max(0.0) as u32).min(def.blocks[0].saturating_sub(1));
            let by1 =
                (((bb[3] - def.street * 0.5 + 0.05) / py).floor().max(0.0) as u32).min(def.blocks[1].saturating_sub(1));
            'blocks: for by in by0..=by1 {
                for bx in bx0..=bx1 {
                    let slot = match block_cache.binary_search_by_key(&(bx, by), |e| e.0) {
                        Ok(i) => i,
                        Err(i) => {
                            let lots = lots_of_block(def, bx, by, &bent);
                            let mut out = Vec::new();
                            for lot in &lots {
                                if lot.empty {
                                    continue;
                                }
                                // Offset district building IDs away from entity IDs.
                                let id = 0x8000_0000u32 | lot.index;
                                for s in building_solids(lot, Band::Near) {
                                    solid_world_faces(id, &s, &|p| lot.world_point(p), &mut out);
                                }
                            }
                            block_cache.insert(i, ((bx, by), out));
                            i
                        }
                    };
                    let block_faces = &block_cache[slot].1;
                    let mut combined = Vec::with_capacity(block_faces.len() + fe.len());
                    combined.extend_from_slice(block_faces);
                    combined.extend_from_slice(fe);
                    if let Some((a, b, _, _)) = find_coplanar_faces(&combined) {
                        let other = if a == *ie as u32 { b } else { a };
                        if other & 0x8000_0000 != 0 {
                            hits.push(EntityCoplanarHit::WithDistrict {
                                entity_idx: *ie,
                                block: [bx, by],
                                building: other & 0x7fff_ffff,
                            });
                            break 'blocks;
                        }
                    }
                }
            }
        }
        hits
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use coplanar::*;

#[cfg(test)]
mod tests {
    use rwgpuengine_core::diag::Span;

    use super::*;
    use crate::defs::{PointDef, RoadDef, ZoneDef};

    fn sample_district() -> DistrictDef {
        DistrictDef {
            name: "Lantern Quarter".into(),
            seed: 7,
            blocks: [6, 5],
            block: [76.8, 57.6],
            street: 14.0,
            pavement: 3.0,
            repeat: [6, 5],
            streets: Vec::new(),
            zones: vec![
                ZoneDef { kind: ZoneKind::Rowhouses, from: [0, 0], to: [5, 4] },
                ZoneDef { kind: ZoneKind::Shops, from: [1, 1], to: [4, 2] },
                ZoneDef { kind: ZoneKind::Offices, from: [2, 2], to: [3, 3] },
                ZoneDef { kind: ZoneKind::Park, from: [4, 3], to: [4, 3] },
            ],
            points: vec![
                PointDef { name: "west".into(), at: [20.0, 260.0] },
                PointDef { name: "bend".into(), at: [240.0, 300.0] },
                PointDef { name: "east".into(), at: [520.0, 250.0] },
            ],
            roads: vec![RoadDef { name: "Quay Road".into(), points: vec![0, 1, 2], width: 8.0, pavement: 3.0 }],
            lots: Vec::new(),
            span: Span::default(),
        }
    }

    #[test]
    fn sample_district_has_zero_coplanar_buildings() {
        let def = sample_district();
        let hits = check_coplanar_district(&def);
        assert!(hits.is_empty(), "expected zero coplanar faces between buildings, got {hits:?}");
    }

    #[test]
    fn flush_buildings_in_one_plane_are_caught() {
        let mut faces = Vec::new();
        let mat = Mat::of("#cccccc", "concrete", false, 0.0);
        // Two buildings sharing the plane y = 10.0 facing -y with overlapping x/z.
        let a =
            BuildingSolid { kind: SolidKind::Box { tilt_x: 0.0 }, at: [0.0, 10.0, 0.0], size: [6.0, 4.0, 8.0], mat };
        let b =
            BuildingSolid { kind: SolidKind::Box { tilt_x: 0.0 }, at: [4.0, 10.0, 2.0], size: [5.0, 4.0, 6.0], mat };
        solid_world_faces(0, &a, &|p| p, &mut faces);
        solid_world_faces(1, &b, &|p| p, &mut faces);
        let hit = find_coplanar_faces(&faces);
        assert!(hit.is_some(), "flush overlapping faces of two buildings must be detected");
        let (b0, b1, _, _) = hit.unwrap();
        assert_eq!((b0, b1), (0, 1));
    }

    #[test]
    fn band_for_matches_open_world_thresholds() {
        let bands = [90.0, 260.0, 900.0];
        let eye = [0.0, 0.0, 50.0];
        assert_eq!(band_for(eye, [10.0, 0.0], [20.0, 10.0], bands), Some(Band::Near));
        assert_eq!(band_for(eye, [100.0, 0.0], [150.0, 10.0], bands), Some(Band::Full));
        assert_eq!(band_for(eye, [300.0, 0.0], [350.0, 10.0], bands), Some(Band::Bare));
        assert_eq!(band_for(eye, [950.0, 0.0], [1000.0, 10.0], bands), None);
    }
}
