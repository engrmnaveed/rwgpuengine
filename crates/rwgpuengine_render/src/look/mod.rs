//! The look of an open world (ADR 0037), in the CPU reference: textures made
//! by rule, the sun and its shadows, a sky, a dark night lit by lamps and
//! windows, glass that shows the sky, fog, and a filmic curve with an
//! exposure for each hour: the open-world study's look at its level 4, as
//! the owner chose it (Q29).
//!
//! The look is a stage after the structure. [`crate::reference::project`]
//! takes the list to the screen as always, and for a list with a look it also
//! keeps, for every flat face it draws, a [`Face`]: its plane, its color
//! before any light, its texture and its glow. The rasterizer then records
//! which face shows at each pixel, as it records the owner. The look pass
//! ([`paint`]) finds the point of that face's plane the pixel sees and lights
//! it. So the structure, the owners and the frame report are the same with
//! the look as without it.
//!
//! Only `+ - * /`, `sqrt` and comparisons are used, and the owned sine and
//! cosine for the sun's path, so every machine computes the same bytes. The
//! GPU's shader is the same formulas written again, held to these pixels by
//! the template's tolerance.

pub mod env;
pub mod tex;

use rwgpuengine_core::color::Rgba;

pub use env::Env;

use crate::chunk::{ChunkMesh, ChunkRef};
use crate::list::{Look, Mesh, RenderList};
use crate::model::Baked;

/// Maximum horizontal distance (metres) from the camera center within which
/// streamed district chunks cast shadows into the sun's map.
pub const SHADOW_REACH_METRES: f32 = 220.0;

/// The face buffer's value where nothing of the world shows: the sky.
pub const SKY: u32 = u32::MAX;
/// Where something without a face shows (a card): its color is kept.
pub const FLAT: u32 = u32::MAX - 1;

/// The side of the sun's depth map, in texels.
pub const SHADOW_SIZE: usize = 2048;
/// The side of a square of the lamps' grid, in metres.
pub const LAMP_SQUARE: f32 = 8.0;
/// The most lamps a square lights a pixel with: the first ones met.
pub const LAMPS_PER_SQUARE: usize = 12;
/// A shape's glow lights this many metres around it a step of glow...
pub const LAMP_REACH: f32 = 1.2;
/// ...this strongly (the study's lamp: glow 14, 17 m, strength 5.5).
pub const LAMP_STRENGTH: f32 = 0.4;

/// One flat face as the look sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// Outward, of length 1, and `normal · p` for every point `p` of it.
    pub normal: [f64; 3],
    pub d: f64,
    /// Its texture's coordinates at a point `p` (in cells) are `(u · p,
    /// v · p)`, one repeat from 0 to 1.
    pub u: [f64; 3],
    pub v: [f64; 3],
    /// Its color before any light.
    pub color: Rgba,
    pub texture: u8,
    pub glow: f32,
    /// Glass: smooth, and it shows the sky.
    pub glass: bool,
}

/// A light at night: where a glowing shape's box has its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// In cells.
    pub pos: [f32; 3],
    /// How far it reaches, in metres.
    pub radius: f32,
    /// Its light, linear.
    pub color: [f32; 3],
}

impl Lamp {
    /// The light of a shape of `color` with `glow` whose box has its middle
    /// at `pos`, in a scene of `cell` metres a cell.
    pub fn of(pos: [f32; 3], color: Rgba, glow: f32, cell: f32) -> Lamp {
        let k = LAMP_STRENGTH * glow;
        let lin = |c: u8| (c as f32 / 255.0) * (c as f32 / 255.0) * k;
        let _ = cell;
        Lamp { pos, radius: LAMP_REACH * glow, color: [lin(color.r), lin(color.g), lin(color.b)] }
    }
}

/// Everything the look of one frame needs, gathered by `project`.
#[derive(Clone, Debug)]
pub struct Frame {
    pub look: Look,
    pub env: Env,
    /// The faces the frame's triangles name.
    pub faces: Vec<Face>,
    /// What casts a shadow: every face of every box and model, seen or not,
    /// as polygons over `corners` (start and length).
    pub corners: Vec<[f32; 3]>,
    pub polygons: Vec<[u32; 2]>,
    /// Streamed chunks that cast shadows in this frame (within [`SHADOW_REACH_METRES`]).
    pub shadow_chunks: Vec<ChunkRef>,
    /// Precomputed shadow map rows shared with the GPU renderer.
    pub shadow_rows: Option<([[f64; 4]; 3], f32, f32)>,
    pub lamps: Vec<Lamp>,
    /// The projector's rows, and the eye of a perspective camera.
    pub rows: [[f64; 4]; 4],
    pub eye: Option<[f64; 3]>,
    /// Toward the camera, for an iso view.
    pub toward: [f64; 3],
}

impl Frame {
    pub fn new(look: Look, rows: [[f64; 4]; 4], eye: Option<[f64; 3]>, toward: [f64; 3]) -> Frame {
        Frame {
            look,
            env: Env::at(look.hour),
            faces: Vec::new(),
            corners: Vec::new(),
            polygons: Vec::new(),
            shadow_chunks: Vec::new(),
            shadow_rows: None,
            lamps: Vec::new(),
            rows,
            eye,
            toward,
        }
    }

    /// Keep a face; its number for the triangles.
    pub fn face(
        &mut self,
        normal: [f64; 3],
        on: [f64; 3],
        color: Rgba,
        (texture, glow, glass): (u8, f32, bool),
    ) -> u32 {
        let (u, v) = axes(normal, texture, self.look.cell);
        let d = dot(normal, on);
        self.faces.push(Face { normal, d, u, v, color, texture, glow, glass });
        (self.faces.len() - 1) as u32
    }
}

/// What casts a shadow in a list: every face of every opaque box and of
/// every model, seen or not, as polygons over corners (start and length).
/// Flat things lie on what is under them and cast none. Both renderers ask
/// this, so the sun's map covers the same ground in both.
pub fn casters(list: &RenderList, baked: &[Baked]) -> (Vec<[f32; 3]>, Vec<[u32; 2]>) {
    let (mut corners, mut polygons) = (Vec::new(), Vec::new());
    let mut polygon = |corners: &mut Vec<[f32; 3]>, points: &mut dyn Iterator<Item = [f32; 3]>| {
        let start = corners.len() as u32;
        corners.extend(points);
        polygons.push([start, corners.len() as u32 - start]);
    };
    for inst in list.instances.iter().filter(|i| i.enabled) {
        match inst.mesh {
            Mesh::Box if inst.color.a == 255 && inst.top.a == 255 => {
                let (p, s) = (inst.pos, inst.size);
                let corner = |i: usize| {
                    [
                        p[0] + if i & 1 != 0 { s[0] } else { 0.0 },
                        p[1] + if i & 2 != 0 { s[1] } else { 0.0 },
                        p[2] + if i & 4 != 0 { s[2] } else { 0.0 },
                    ]
                };
                for (_, idx) in crate::reference::BOX_FACES {
                    polygon(&mut corners, &mut idx.iter().map(|i| corner(*i)));
                }
            }
            Mesh::Model(n) => {
                let Some(model) = baked.get(n as usize) else { continue };
                let at = inst.pos.map(f64::from);
                let world = |i: &u32| {
                    let q = model.points[*i as usize];
                    [
                        (at[0] + f64::from(q[0])) as f32,
                        (at[1] + f64::from(q[1])) as f32,
                        (at[2] + f64::from(q[2])) as f32,
                    ]
                };
                for face in &model.faces {
                    polygon(
                        &mut corners,
                        &mut model.corners[face.corners.start as usize..face.corners.end as usize].iter().map(world),
                    );
                }
            }
            _ => {}
        }
    }
    (corners, polygons)
}

/// Does streamed `chunk` cast shadows into the sun's map for `list`? Both
/// renderers ask this so their shadow maps hold the exact same casters.
pub fn chunk_casts_shadow(list: &RenderList, chunk: &ChunkMesh) -> bool {
    if !chunk.casts_shadow || chunk.faces.is_empty() {
        return false;
    }
    let cell = list.look.map_or(1.0, |l| l.cell).max(1e-3);
    let reach = SHADOW_REACH_METRES / cell;
    let [lo, hi] = chunk.bounds;
    let cx = list.camera.center[0];
    let cy = list.camera.center[1];
    let dx = (lo[0] - cx).max(0.0).max(cx - hi[0]);
    let dy = (lo[1] - cy).max(0.0).max(cy - hi[1]);
    dx * dx + dy * dy <= reach * reach
}

/// Streamed chunks of `list` that cast shadows into the sun's map.
pub fn shadow_chunks(list: &RenderList) -> Vec<ChunkRef> {
    list.chunks.iter().filter(|c| chunk_casts_shadow(list, &c.0)).cloned().collect()
}

/// The sun's shadow map rows for `list`, including both entity casters and
/// streamed chunks within [`SHADOW_REACH_METRES`]. Without chunks this runs
/// the exact existing [`casters`] path so older scenes stay bit-identical.
pub fn shadow_rows(list: &RenderList, baked: &[Baked], sun: [f32; 3]) -> Option<([[f64; 4]; 3], f32, f32)> {
    let (mut corners, _) = casters(list, baked);
    if !list.chunks.is_empty() {
        for c in list.chunks.iter().filter(|c| chunk_casts_shadow(list, &c.0)) {
            let [lo, hi] = c.0.bounds;
            for i in 0..8 {
                corners.push([
                    if i & 1 != 0 { hi[0] } else { lo[0] },
                    if i & 2 != 0 { hi[1] } else { lo[1] },
                    if i & 4 != 0 { hi[2] } else { lo[2] },
                ]);
            }
        }
    }
    ShadowMap::rows(sun, &corners)
}

/// The lamps of a list: every shape that glows, of every model, lit at the
/// middle of its box, in the order of the list, followed by every streamed
/// chunk's street lamps.
pub fn lamps(list: &RenderList, baked: &[Baked]) -> Vec<Lamp> {
    let cell = list.look.map_or(1.0, |l| l.cell);
    let mut out = Vec::new();
    for inst in list.instances.iter().filter(|i| i.enabled) {
        let Mesh::Model(n) = inst.mesh else { continue };
        let (Some(model), Some(of)) = (baked.get(n as usize), list.models.get(n as usize)) else { continue };
        let at = inst.pos.map(f64::from);
        for (solid, shape) in model.solids.iter().zip(of.shapes.iter()) {
            let glow = shape.more().glow;
            if glow <= 0.0 {
                continue;
            }
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for i in solid.points.clone() {
                let q = model.points[i as usize];
                for a in 0..3 {
                    let v = at[a] + f64::from(q[a]);
                    lo[a] = lo[a].min(v);
                    hi[a] = hi[a].max(v);
                }
            }
            let middle = std::array::from_fn(|a| ((lo[a] + hi[a]) / 2.0) as f32);
            out.push(Lamp::of(middle, shape.color, glow, cell));
        }
    }
    for chunk in &list.chunks {
        for lamp in &chunk.0.lamps {
            out.push(Lamp::of(lamp.pos, lamp.color, lamp.glow, cell));
        }
    }
    out
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot32(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A face's texture axes: on a level face, x and y; on any other, along the
/// face level (to the right as one looks at it) and down it, so a wall's
/// windows stand upright. Scaled so one repeat of the texture is 0 to 1.
pub fn axes(n: [f64; 3], texture: u8, cell: f32) -> ([f64; 3], [f64; 3]) {
    let k = f64::from(cell) / f64::from(tex::TILE_METRES[(texture as usize).min(tex::COUNT - 1)]);
    let h = (n[0] * n[0] + n[1] * n[1]).sqrt();
    if h < 0.05 {
        return ([k, 0.0, 0.0], [0.0, k, 0.0]);
    }
    let t = [-n[1] / h, n[0] / h, 0.0];
    let b = cross(n, t);
    (t.map(|v| v * k), b.map(|v| -v * k))
}

/// The point of the plane `n · p = d` that the pixel point (sx, sy) sees.
#[inline]
pub fn on_plane(m: &[[f64; 4]; 4], sx: f64, sy: f64, n: [f64; 3], d: f64) -> Option<[f64; 3]> {
    // Two planes through the line of sight, and the face's.
    let a = [m[0][0] - sx * m[3][0], m[0][1] - sx * m[3][1], m[0][2] - sx * m[3][2]];
    let ra = -(m[0][3] - sx * m[3][3]);
    let b = [m[1][0] - sy * m[3][0], m[1][1] - sy * m[3][1], m[1][2] - sy * m[3][2]];
    let rb = -(m[1][3] - sy * m[3][3]);
    let bc = cross(b, n);
    let det = dot(a, bc);
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let (ca, ab) = (cross(n, a), cross(a, b));
    Some(std::array::from_fn(|k| (ra * bc[k] + rb * ca[k] + d * ab[k]) / det))
}

/// The sun's depth map over everything that casts a shadow.
#[derive(Clone, Debug)]
pub struct ShadowMap {
    /// A point (in cells) to the map: texel x, texel y (y down) and depth
    /// from 0 (nearest the sun) to 1.
    pub rows: [[f64; 4]; 3],
    pub depth: Vec<f32>,
    /// The side of a texel in cells, and one cell of depth in the map's units.
    pub texel: f32,
    pub per_cell: f32,
}

impl ShadowMap {
    /// The map's rows for a sun toward `sun` over the corners `corners`
    /// (`None` when nothing casts a shadow).
    pub fn rows(sun: [f32; 3], corners: &[[f32; 3]]) -> Option<([[f64; 4]; 3], f32, f32)> {
        let l = sun.map(f64::from);
        let h = (l[0] * l[0] + l[1] * l[1]).sqrt();
        let r = if h < 1.0e-6 { [1.0, 0.0, 0.0] } else { [-l[1] / h, l[0] / h, 0.0] };
        let u = cross(l, r);
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for c in corners {
            let p = c.map(f64::from);
            let q = [dot(p, r), dot(p, u), -dot(p, l)];
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        if corners.is_empty() {
            return None;
        }
        // A margin of a hundredth all round, and at least a cell.
        let pad: [f64; 3] = std::array::from_fn(|k| ((hi[k] - lo[k]) * 0.01).max(1.0));
        let (lo, hi): ([f64; 3], [f64; 3]) =
            (std::array::from_fn(|k| lo[k] - pad[k]), std::array::from_fn(|k| hi[k] + pad[k]));
        let s = SHADOW_SIZE as f64;
        let (kx, ky, kz) = (s / (hi[0] - lo[0]), s / (hi[1] - lo[1]), 1.0 / (hi[2] - lo[2]));
        let rows = [
            [r[0] * kx, r[1] * kx, r[2] * kx, -lo[0] * kx],
            [-u[0] * ky, -u[1] * ky, -u[2] * ky, hi[1] * ky],
            [-l[0] * kz, -l[1] * kz, -l[2] * kz, -lo[2] * kz],
        ];
        Some((rows, (1.0 / kx.min(ky)) as f32, kz as f32))
    }

    /// Draw the map: for every texel, the depth of what is nearest the sun.
    pub fn build(frame: &Frame) -> Option<ShadowMap> {
        let (rows, texel, per_cell) =
            frame.shadow_rows.or_else(|| ShadowMap::rows(frame.env.sun_dir, &frame.corners))?;
        let n = SHADOW_SIZE;
        let mut depth = vec![1.0f32; n * n];
        let at = |p: [f32; 3]| {
            let p = p.map(f64::from);
            let row = |r: &[f64; 4]| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3];
            (row(&rows[0]), row(&rows[1]), row(&rows[2]))
        };
        let clip = crate::draw::Rect { x0: 0, y0: 0, x1: n as i32, y1: n as i32 };
        let mut raster = |tri: [[f64; 3]; 3]| {
            crate::reference::scan_depth(tri, clip, |y, from, to, d| {
                let row = &mut depth[y as usize * n..y as usize * n + n];
                for x in from..to {
                    let z = d(x);
                    if z < row[x as usize] {
                        row[x as usize] = z;
                    }
                }
            });
        };
        for [start, len] in &frame.polygons {
            let poly = &frame.corners[*start as usize..(*start + *len) as usize];
            let (x0, y0, z0) = at(poly[0]);
            for k in 1..poly.len().saturating_sub(1) {
                let ((x1, y1, z1), (x2, y2, z2)) = (at(poly[k]), at(poly[k + 1]));
                raster([[x0, y0, z0], [x1, y1, z1], [x2, y2, z2]]);
            }
        }
        for chunk in &frame.shadow_chunks {
            let pts = &chunk.0.points;
            for face in &chunk.0.faces {
                let (x0, y0, z0) = at(pts[face.corners[0] as usize]);
                let (x1, y1, z1) = at(pts[face.corners[1] as usize]);
                let (x2, y2, z2) = at(pts[face.corners[2] as usize]);
                raster([[x0, y0, z0], [x1, y1, z1], [x2, y2, z2]]);
                if face.corners[3] != u32::MAX {
                    let (x3, y3, z3) = at(pts[face.corners[3] as usize]);
                    raster([[x0, y0, z0], [x2, y2, z2], [x3, y3, z3]]);
                }
            }
        }
        Some(ShadowMap { rows, depth, texel, per_cell })
    }

    /// How much of the sun reaches a point of a surface whose outward normal
    /// is `n`: 1 in the open, 0 in shadow, nine taps in between.
    pub fn lit(&self, pos: [f64; 3], n: [f32; 3], sun: [f32; 3]) -> f32 {
        let ndl = dot32(n, sun).max(0.0);
        // Step off the surface along its normal, more where the sun grazes it.
        let off = f64::from(self.texel * (1.0 + 2.0 * (1.0 - ndl)));
        let p = [pos[0] + f64::from(n[0]) * off, pos[1] + f64::from(n[1]) * off, pos[2] + f64::from(n[2]) * off];
        let row = |r: &[f64; 4]| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3];
        let (fx, fy, d) = (row(&self.rows[0]) as f32, row(&self.rows[1]) as f32, row(&self.rows[2]) as f32);
        let bias = 0.6 * self.texel * self.per_cell;
        let (cx, cy) = (fx.floor() as i64, fy.floor() as i64);
        let n = SHADOW_SIZE as i64;
        let mut open = 0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= n || y >= n || d - bias <= self.depth[(y * n + x) as usize] {
                    open += 1;
                }
            }
        }
        open as f32 / 9.0
    }
}

/// Which lamps reach each square of the ground, so that a pixel asks only
/// for those.
#[derive(Clone, Debug, Default)]
pub struct LampGrid {
    pub origin: [f32; 2],
    /// The side of a square, in cells.
    pub square: f32,
    pub nx: u32,
    pub ny: u32,
    /// Per square: where its lamps start in `index`, and how many.
    pub squares: Vec<[u32; 2]>,
    pub index: Vec<u32>,
}

impl LampGrid {
    pub fn build(lamps: &[Lamp], cell: f32) -> LampGrid {
        let square = LAMP_SQUARE / cell;
        let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for l in lamps {
            for k in 0..2 {
                lo[k] = lo[k].min(l.pos[k] - l.radius / cell);
                hi[k] = hi[k].max(l.pos[k] + l.radius / cell);
            }
        }
        if lamps.is_empty() {
            return LampGrid { square, ..LampGrid::default() };
        }
        let count = |k: usize| (((hi[k] - lo[k]) / square).floor() as u32 + 1).min(4096);
        let (nx, ny) = (count(0), count(1));
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); (nx * ny) as usize];
        for (i, l) in lamps.iter().enumerate() {
            let r = l.radius / cell;
            let span = |k: usize, n: u32| {
                let a = ((l.pos[k] - r - lo[k]) / square).floor().max(0.0) as u32;
                let b = (((l.pos[k] + r - lo[k]) / square).floor().max(0.0) as u32).min(n - 1);
                a..=b
            };
            for y in span(1, ny) {
                for x in span(0, nx) {
                    let list = &mut lists[(y * nx + x) as usize];
                    if list.len() < LAMPS_PER_SQUARE {
                        list.push(i as u32);
                    }
                }
            }
        }
        let mut g = LampGrid { origin: lo, square, nx, ny, squares: Vec::new(), index: Vec::new() };
        for list in lists {
            g.squares.push([g.index.len() as u32, list.len() as u32]);
            g.index.extend(list);
        }
        g
    }

    /// The lamps that may reach a point.
    pub fn at(&self, x: f32, y: f32) -> &[u32] {
        let (fx, fy) = (((x - self.origin[0]) / self.square).floor(), ((y - self.origin[1]) / self.square).floor());
        if self.squares.is_empty() || fx < 0.0 || fy < 0.0 || fx >= self.nx as f32 || fy >= self.ny as f32 {
            return &[];
        }
        let [start, len] = self.squares[(fy as u32 * self.nx + fx as u32) as usize];
        &self.index[start as usize..(start + len) as usize]
    }
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

fn unit32(v: [f64; 3]) -> [f32; 3] {
    let l = dot(v, v).sqrt();
    [(v[0] / l) as f32, (v[1] / l) as f32, (v[2] / l) as f32]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sc(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn norm(v: [f32; 3]) -> [f32; 3] {
    let l = dot32(v, v).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The color of the sky in a direction of unit length: the horizon's toward
/// the zenith's, the sun's halo (Henyey and Greenstein's forward scattering
/// with g = 0.8) and its disc.
pub fn sky(env: &Env, dir: [f32; 3]) -> [f32; 3] {
    let h = dir[2].max(0.0);
    let c = lerp3(env.horizon, env.zenith, h.sqrt());
    let cosd = dot32(dir, env.sun_dir);
    let d = cosd.max(0.0);
    let k = 1.64 - 1.6 * cosd;
    let mie = 0.36 / (k * k.sqrt());
    let disc = ((d - 0.9994) / 0.0003).clamp(0.0, 1.0) * 6.0;
    let sunlit = 1.0 - env.night;
    add(c, sc(env.sun, mie * 0.006 * sunlit + disc))
}

/// What glass reflects: the sky, and below the horizon and just above it the
/// street and its far side.
pub fn reflected(env: &Env, r: [f32; 3]) -> [f32; 3] {
    let street = sc(add(sc(env.sun, 0.22 * (1.0 - env.night)), env.sky), 0.32);
    let up = smooth(-0.02, 0.2, r[2]);
    let sky = if up > 0.0 { sky(env, norm([r[0], r[1], r[2].max(0.001)])) } else { street };
    lerp3(street, sky, up)
}

/// The fog's color: the horizon's, and a share of the sun's toward the sun.
pub fn haze(env: &Env, v: [f32; 3]) -> [f32; 3] {
    let toward = (-dot32(v, env.sun_dir)).max(0.0);
    let t2 = toward * toward;
    add(env.horizon, sc(env.sun, 0.06 * t2 * t2 * (1.0 - env.night)))
}

/// What lights one point of a face, besides the face itself.
pub struct Light<'a> {
    pub env: &'a Env,
    pub lamps: &'a [Lamp],
    pub grid: &'a LampGrid,
    /// The eye of a perspective camera; `None` for iso, which is seen along
    /// `toward` (toward the camera, of unit length) and has no fog.
    pub eye: Option<[f64; 3]>,
    pub toward: [f32; 3],
    /// Metres a cell.
    pub cell: f32,
}

/// A rough surface's roughness, and glass's (shapes have no key for it).
const ROUGH: f32 = 0.8;
const GLASS_ROUGH: f32 = 0.1;

/// One point of a face to linear light (before the exposure). `texel` is its
/// texture as sampled, `lit` how much of the sun reaches it.
pub fn shade(l: &Light, face: &Face, texel: [f32; 4], pos: [f64; 3], lit: f32) -> [f32; 3] {
    let env = l.env;
    let n = face.normal.map(|v| v as f32);
    let tint = [face.color.r as f32 / 255.0, face.color.g as f32 / 255.0, face.color.b as f32 / 255.0];
    // Alpha: above 0 the texture keeps its own color; above a half it shines at night.
    let own = (texel[3] * 2.0).min(1.0);
    let shine = (texel[3] * 2.0 - 1.0).max(0.0);
    let glassy = if face.glass { 1.0 } else { own };
    // A window that is lit at night is dark glass by day.
    let dim = 1.0 - shine * (1.0 - env.night) * 0.8;
    let albedo: [f32; 3] = std::array::from_fn(|k| {
        let base = texel[k] * (tint[k] + (1.0 - tint[k]) * own) * dim;
        base * base
    });
    let (v, dist) = match l.eye {
        Some(eye) => {
            let to = [eye[0] - pos[0], eye[1] - pos[1], eye[2] - pos[2]];
            let dist = dot(to, to).sqrt();
            ([(to[0] / dist) as f32, (to[1] / dist) as f32, (to[2] / dist) as f32], dist as f32 * l.cell)
        }
        None => (l.toward, 0.0),
    };
    let ndl = dot32(n, env.sun_dir).max(0.0);
    // Light from the sky and the ground, from the sunlit ground onto faces
    // that look down or sideways, and more of the sky where the sun does not reach.
    let mut amb = lerp3(env.ground, env.sky, n[2] * 0.5 + 0.5);
    let bounce = 0.28 * env.sun_dir[2].max(0.0) * (0.5 - 0.5 * n[2]) * (1.0 - env.night);
    amb = add(amb, sc(env.sun, bounce));
    amb = sc(amb, 1.0 + 0.25 * (1.0 - lit) * (1.0 - env.night));
    // The sun's shine: a power that follows the roughness, with Schlick's Fresnel.
    let rough = if face.glass { GLASS_ROUGH } else { ROUGH };
    let half = norm(add(env.sun_dir, v));
    let s = dot32(n, half).max(0.0);
    let gloss = 1.0 - rough;
    let p = gloss * gloss * 9.0;
    let k0 = (p.floor() as usize).min(9);
    let fr = p - k0 as f32;
    let mut pw = [0.0f32; 11];
    let mut q = s;
    for slot in pw.iter_mut() {
        q *= q;
        *slot = q;
    }
    let sp = pw[k0] + (pw[k0 + 1] - pw[k0]) * fr;
    let e = (2u32 << k0) as f32 * (1.0 + fr);
    let vh = (1.0 - dot32(v, half).max(0.0)).max(0.0);
    let vh2 = vh * vh;
    let fres = 0.04 + 0.96 * vh2 * vh2 * vh;
    let spec = (e + 2.0) / 8.0 * sp * fres * ndl * lit;
    let mut c: [f32; 3] = std::array::from_fn(|k| albedo[k] * (env.sun[k] * ndl * lit + amb[k]) + env.sun[k] * spec);
    if glassy > 0.0 {
        // The sky in the glass; below the horizon, the street.
        let nv = dot32(n, v);
        let r = add(sc(n, 2.0 * nv), sc(v, -1.0));
        let cv = (1.0 - nv.max(0.0)).max(0.0);
        let cv2 = cv * cv;
        let fr = 0.04 + 0.96 * cv2 * cv2 * cv;
        let k = glassy * (0.14 + 0.86 * fr) * (1.0 - 0.7 * shine * env.night);
        c = lerp3(c, reflected(env, r), k);
    }
    if env.night > 0.0 {
        // Pools of light: the light falls off as the square of the distance,
        // inside a window that ends at the lamp's reach, and mostly downward
        // from the lamp's head.
        let p = pos.map(|v| v as f32);
        for &i in l.grid.at(p[0], p[1]) {
            let lamp = &l.lamps[i as usize];
            let d = sc([lamp.pos[0] - p[0], lamp.pos[1] - p[1], lamp.pos[2] - p[2]], l.cell);
            let d2 = dot32(d, d);
            let r2 = lamp.radius * lamp.radius;
            if d2 < r2 {
                let x = d2 / r2;
                let w = (1.0 - x * x) * (1.0 - x * x);
                let dl = d2.sqrt().max(1.0e-4);
                let down = d[2] / dl;
                let cone = ((down - 0.25) / 0.55).clamp(0.0, 1.0);
                let facing = (dot32(n, d) / dl).max(0.0);
                let k = w / (d2 + 1.0) * (0.12 + 0.88 * cone * cone) * facing * env.lamp_gain;
                for ch in 0..3 {
                    c[ch] += albedo[ch] * lamp.color[ch] * k * env.night;
                }
            }
        }
    }
    let glow = (face.glow + shine * env.window_glow) * env.night;
    for k in 0..3 {
        c[k] += albedo[k] * glow;
    }
    if l.eye.is_some() {
        let fo = dist * env.fog;
        let keep = 1.0 / (1.0 + fo * fo * 3.0);
        let hz = haze(env, v);
        for k in 0..3 {
            c[k] = hz[k] + (c[k] - hz[k]) * keep;
        }
    }
    c
}

/// Linear light, already exposed, to the stored byte: Hill's fit of the ACES
/// curve with its two matrices, then the display's curve from three square
/// roots (within 0.003 of the exact one).
pub fn encode(x: [f32; 3]) -> [u8; 3] {
    let i = [
        0.59719 * x[0] + 0.35458 * x[1] + 0.04823 * x[2],
        0.07600 * x[0] + 0.90834 * x[1] + 0.01566 * x[2],
        0.02840 * x[0] + 0.13383 * x[1] + 0.83777 * x[2],
    ];
    let fit = |v: f32| {
        let v = v.max(0.0);
        (v * (v + 0.0245786) - 0.000090537) / (v * (0.983729 * v + 0.432951) + 0.238081)
    };
    let m = [fit(i[0]), fit(i[1]), fit(i[2])];
    let o = [
        1.60475 * m[0] - 0.53108 * m[1] - 0.07367 * m[2],
        -0.10208 * m[0] + 1.10813 * m[1] - 0.00605 * m[2],
        -0.00327 * m[0] - 0.07276 * m[1] + 1.07602 * m[2],
    ];
    o.map(|v| {
        let t = v.clamp(0.0, 1.0);
        let s1 = t.sqrt();
        let s2 = s1.sqrt();
        let s3 = s2.sqrt();
        let e = (0.585_122_4 * s1 + 0.783_140_3 * s2 - 0.368_262_7 * s3).clamp(0.0, 1.0);
        (e * 255.0 + 0.5).floor() as u8
    })
}

/// The look pass: every pixel of `faces` (a face's number, [`SKY`] or
/// [`FLAT`]) lit into `rgba`.
pub fn paint(frame: &Frame, width: usize, height: usize, faces: &[u32], rgba: &mut [u8]) {
    let shadows = ShadowMap::build(frame);
    let grid = LampGrid::build(&frame.lamps, frame.look.cell);
    let toward = unit32(frame.toward);
    let light =
        Light { env: &frame.env, lamps: &frame.lamps, grid: &grid, eye: frame.eye, toward, cell: frame.look.cell };
    let m = &frame.rows;
    let exposure = frame.env.exposure;
    let iso_sky = sky(&frame.env, toward.map(|v| -v));
    for y in 0..height {
        let sy = y as f64 + 0.5;
        for x in 0..width {
            let i = y * width + x;
            let sx = x as f64 + 0.5;
            let linear = match faces[i] {
                FLAT => continue,
                SKY => match frame.eye {
                    // The line of sight: across both planes through it, away from the eye.
                    Some(_) => {
                        let a = [m[0][0] - sx * m[3][0], m[0][1] - sx * m[3][1], m[0][2] - sx * m[3][2]];
                        let b = [m[1][0] - sy * m[3][0], m[1][1] - sy * m[3][1], m[1][2] - sy * m[3][2]];
                        let mut d = cross(a, b);
                        if dot(d, [m[3][0], m[3][1], m[3][2]]) < 0.0 {
                            d = d.map(|v| -v);
                        }
                        sky(&frame.env, unit32(d))
                    }
                    None => iso_sky,
                },
                id => {
                    let face = &frame.faces[id as usize];
                    let Some(pos) = on_plane(m, sx, sy, face.normal, face.d) else { continue };
                    let uv = |p: [f64; 3]| [dot(face.u, p), dot(face.v, p)];
                    let at = uv(pos);
                    // How many texels the pixel covers: the next pixel across and down, on the same plane.
                    let s = tex::SIZE as f64;
                    let step = |p: Option<[f64; 3]>| {
                        p.map_or(0.0, |p| {
                            let q = uv(p);
                            let (du, dv) = ((q[0] - at[0]) * s, (q[1] - at[1]) * s);
                            (du * du + dv * dv) as f32
                        })
                    };
                    let rho2 = step(on_plane(m, sx + 1.0, sy, face.normal, face.d)).max(step(on_plane(
                        m,
                        sx,
                        sy + 1.0,
                        face.normal,
                        face.d,
                    )));
                    let (u, v) = ((at[0] - at[0].floor()) as f32, (at[1] - at[1].floor()) as f32);
                    let texel = tex::sample(face.texture as usize, u, v, rho2);
                    let n = face.normal.map(|v| v as f32);
                    let lit = shadows.as_ref().map_or(1.0, |s| s.lit(pos, n, frame.env.sun_dir));
                    shade(&light, face, texel, pos, lit)
                }
            };
            let out = encode(sc(linear, exposure));
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[out[0], out[1], out[2], 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_of_a_plane_is_found_from_its_pixel() {
        // A made-up perspective: x = (2 wx + wz + 3) / w, y = (wy - wz + 1) / w, w = wx + wy + 10.
        let m = [[2.0, 0.0, 1.0, 3.0], [0.0, 1.0, -1.0, 1.0], [0.0, 0.0, 0.0, -1.0], [1.0, 1.0, 0.0, 10.0]];
        let p = [1.5, -2.25, 0.75];
        let w = p[0] + p[1] + 10.0;
        let (sx, sy) = ((2.0 * p[0] + p[2] + 3.0) / w, (p[1] - p[2] + 1.0) / w);
        let n = [0.0, 0.6, 0.8];
        let got = on_plane(&m, sx, sy, n, dot(n, p)).unwrap();
        assert!((0..3).all(|k| (got[k] - p[k]).abs() < 1.0e-12), "{got:?}");
    }

    #[test]
    fn a_wall_shows_its_texture_upright_and_unmirrored() {
        // Looking at the +x face of a wall from +x: right is +y, down is −z.
        let (u, v) = axes([1.0, 0.0, 0.0], 5, 1.0);
        assert!(u[1] > 0.0 && u[0] == 0.0 && u[2] == 0.0, "{u:?}");
        assert!(v[2] < 0.0 && v[0] == 0.0 && v[1] == 0.0, "{v:?}");
        // One repeat of the windows is 12.8 m; with 2 m cells, 6.4 cells.
        let (u, _) = axes([0.0, -1.0, 0.0], 5, 2.0);
        assert!((u.iter().map(|x| x * x).sum::<f64>().sqrt() - 2.0 / 12.8).abs() < 1.0e-6);
        let (u, v) = axes([0.0, 0.0, 1.0], 4, 1.0);
        assert_eq!((u, v), ([0.25, 0.0, 0.0], [0.0, 0.25, 0.0]));
    }

    #[test]
    fn the_curve_is_black_at_nothing_and_white_well_above_one() {
        assert_eq!(encode([0.0, 0.0, 0.0]), [0, 0, 0]);
        assert_eq!(encode([40.0, 40.0, 40.0]), [255, 255, 255]);
        let mid = encode([0.18, 0.18, 0.18])[0];
        // A mid grey, 0.18, is 91 on the display: Hill's fit is darker in the
        // middle than a plain curve, and each hour's exposure lifts it.
        assert_eq!(mid, 91);
    }

    #[test]
    fn a_lamp_lights_only_its_squares_and_at_most_a_dozen_each() {
        let lamp = |x: f32| Lamp::of([x, 0.0, 5.0], Rgba::WHITE, 14.0, 1.0);
        let lamps: Vec<Lamp> = (0..20).map(|_| lamp(0.0)).chain([lamp(100.0)]).collect();
        let g = LampGrid::build(&lamps, 1.0);
        assert_eq!(g.at(0.0, 0.0).len(), LAMPS_PER_SQUARE);
        assert_eq!(g.at(100.0, 0.0), &[20]);
        assert!(g.at(50.0, 0.0).is_empty());
        assert!(g.at(-1000.0, 0.0).is_empty());
    }
}
