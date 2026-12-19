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
use rwgpuengine_data::LookCurve;

pub use env::Env;

/// Cloud deck altitude and repeat span in metres (E9 `look2.rs`).
pub const CLOUD_HEIGHT: f32 = 1500.0;
pub const CLOUD_SPAN: f32 = 6000.0;
/// Corner shadow (ambient occlusion) base radius in metres and sample count (E9 `look2.rs`).
pub const AO_RADIUS: f32 = 0.6;
pub const AO_SAMPLES: usize = 12;
/// Bloom pyramid depth and luminance threshold after exposure (E9 `look2.rs`).
pub const BLOOM_LEVELS: usize = 5;
pub const BLOOM_FROM: f32 = 1.0;

/// Twelve directions in a half ball about +z and sample fractions (E9 `look2.rs`).
pub const AO_KERNEL: [[f32; 4]; AO_SAMPLES] = [
    [0.263778, 0.000000, 0.964583, 0.079102],
    [-0.330758, 0.303002, 0.893750, 0.516602],
    [0.049672, -0.565987, 0.822917, 0.165039],
    [0.401003, 0.523037, 0.752083, 0.711914],
    [-0.720860, -0.127510, 0.681250, 0.282227],
    [0.668322, -0.425132, 0.610417, 0.938477],
    [-0.218569, 0.813067, 0.539583, 0.430664],
    [-0.407133, -0.783911, 0.468750, 0.118164],
    [0.861754, 0.314711, 0.397917, 0.610352],
    [-0.873502, 0.360569, 0.327083, 0.219727],
    [0.409694, -0.875492, 0.256250, 0.821289],
    [0.294094, 0.937619, 0.185417, 0.352539],
];

/// Sixteen rotations about the surface normal across a 4 x 4 tile (E9 `look2.rs`).
pub const AO_ROT: [[f32; 2]; 16] = [
    [0.980795, 0.195042],
    [0.831497, 0.555529],
    [0.555611, 0.831442],
    [0.195139, 0.980776],
    [-0.195042, 0.980795],
    [-0.555529, 0.831497],
    [-0.831442, 0.555611],
    [-0.980776, 0.195139],
    [-0.980795, -0.195042],
    [-0.831497, -0.555529],
    [-0.555611, -0.831442],
    [-0.195139, -0.980776],
    [0.195042, -0.980795],
    [0.555529, -0.831497],
    [0.831442, -0.555611],
    [0.980776, -0.195139],
];

/// Bayer-like permutation over a 4 x 4 tile so neighbouring pixels pick distant rotations.
pub const AO_TILE: [usize; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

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
    /// Reference ground origin `[camera.center.x, camera.center.y, 0]` for iso depth & clouds.
    pub ref_origin: [f64; 3],
}

impl Look {
    /// Identical light and atmospheric density in the reference and GPU uniforms.
    pub fn environment(self) -> Env {
        let mut env = Env::at_schedule(self.hour, self.sunrise, self.sunset);
        env.fog *= self.fog_scale;
        env
    }
}

impl Frame {
    pub fn new(
        look: Look,
        rows: [[f64; 4]; 4],
        eye: Option<[f64; 3]>,
        toward: [f64; 3],
        ref_origin: [f64; 3],
    ) -> Frame {
        Frame {
            look,
            env: look.environment(),
            faces: Vec::new(),
            corners: Vec::new(),
            polygons: Vec::new(),
            shadow_chunks: Vec::new(),
            shadow_rows: None,
            lamps: Vec::new(),
            rows,
            eye,
            toward,
            ref_origin,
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
#[inline(never)]
pub fn casters(list: &RenderList, baked: &[Baked]) -> (Vec<[f32; 3]>, Vec<[u32; 2]>) {
    let (mut corners, mut polygons) = (Vec::new(), Vec::new());
    let mut polygon = |corners: &mut Vec<[f32; 3]>, points: &mut dyn Iterator<Item = [f32; 3]>| {
        let start = corners.len() as u32;
        corners.extend(points);
        polygons.push([start, corners.len() as u32 - start]);
    };
    for inst in list.instances.iter().filter(|i| i.enabled) {
        match inst.mesh {
            Mesh::Box if inst.color.a == 255 && inst.top.a == 255 && !inst.far_building() => {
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
                if inst.skin_base != u32::MAX {
                    let bones = &list.skin_bones[inst.skin_base as usize..];
                    let world = |i: &u32| {
                        let q = crate::skin::skin_point(bones, model.skin[*i as usize], model.points[*i as usize]);
                        [
                            (at[0] + f64::from(q[0])) as f32,
                            (at[1] + f64::from(q[1])) as f32,
                            (at[2] + f64::from(q[2])) as f32,
                        ]
                    };
                    for face in &model.faces {
                        polygon(
                            &mut corners,
                            &mut model.corners[face.corners.start as usize..face.corners.end as usize]
                                .iter()
                                .map(world),
                        );
                    }
                } else {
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
                            &mut model.corners[face.corners.start as usize..face.corners.end as usize]
                                .iter()
                                .map(world),
                        );
                    }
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
#[inline(never)]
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
    pub sparse: bool,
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
    #[inline(never)]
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
        Some(ShadowMap { rows, depth, texel, per_cell, sparse: frame.look.sparse_shadows })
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
        // A city can extend past its local sun map. Depth 1 is the clear
        // value, so a ray through an empty texel always reaches the sun.
        let receiver = if self.sparse { (d - bias).min(1.0) } else { d - bias };
        let (cx, cy) = (fx.floor() as i64, fy.floor() as i64);
        let n = SHADOW_SIZE as i64;
        let mut open = 0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= n || y >= n || receiver <= self.depth[(y * n + x) as usize] {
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
    #[inline(never)]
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

/// Angular height (radians) covered by one vertical pixel at the frame's
/// center, shared by both renderers for the cloud layer's mip selection.
pub fn px_angle(rows: &[[f64; 4]; 4], width: u32, height: u32, eye: Option<[f64; 3]>) -> f32 {
    if eye.is_none() || height == 0 {
        return 0.001;
    }
    let ray = |sx: f64, sy: f64| -> [f64; 3] {
        let a = [rows[0][0] - sx * rows[3][0], rows[0][1] - sx * rows[3][1], rows[0][2] - sx * rows[3][2]];
        let b = [rows[1][0] - sy * rows[3][0], rows[1][1] - sy * rows[3][1], rows[1][2] - sy * rows[3][2]];
        let mut d = cross(a, b);
        if dot(d, [rows[3][0], rows[3][1], rows[3][2]]) < 0.0 {
            d = d.map(|v| -v);
        }
        let l = dot(d, d).sqrt().max(1e-12);
        [d[0] / l, d[1] / l, d[2] / l]
    };
    let cx = f64::from(width) * 0.5;
    let cy = f64::from(height) * 0.5;
    let r0 = ray(cx, cy);
    let r1 = ray(cx, cy + 1.0);
    let diff = [r1[0] - r0[0], r1[1] - r0[1], r1[2] - r0[2]];
    dot(diff, diff).sqrt().max(1e-6) as f32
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

/// Sky with optional E9 procedural cloud deck at [`CLOUD_HEIGHT`] metres.
/// When `clouds <= 0.0`, equals [`sky`] bit for bit.
#[inline(never)]
pub fn sky_with_clouds(env: &Env, dir: [f32; 3], clouds: f32, eye_m: [f32; 2], px: f32) -> [f32; 3] {
    let mut c = sky(env, dir);
    if clouds > 0.0 && dir[2] > 0.0 {
        let cosd = dot32(dir, env.sun_dir);
        let k = 1.64 - 1.6 * cosd;
        let mie = 0.36 / (k * k.sqrt());
        let sunlit = 1.0 - env.night;
        let z = dir[2].max(0.02);
        let t = CLOUD_HEIGHT / z;
        let u = (eye_m[0] + dir[0] * t) / CLOUD_SPAN;
        let v = (eye_m[1] + dir[1] * t) / CLOUD_SPAN;
        let texels = t * px / z.max(0.05) * tex::SIZE as f32 / CLOUD_SPAN;
        let dens = tex::sample_lod(tex::CLOUDS, u - u.floor(), v - v.floor(), tex::log2(texels.max(1e-6)))[0];
        let a = ((dens * 1.6 - (1.0 - clouds) * 0.6).clamp(0.0, 1.0)) * smooth(0.0, 0.22, dir[2]);
        let bright = add(sc(env.sun, 0.34 * sunlit), sc(env.sky, 0.9));
        let grey = add(sc(env.sun, 0.12 * sunlit), sc(env.sky, 0.75));
        let mut cloud = lerp3(bright, grey, (dens * 1.4).min(1.0));
        cloud = add(cloud, sc(env.sun, mie * 0.02 * sunlit * (1.0 - dens)));
        cloud = add(cloud, sc(env.horizon, 1.5 * env.night));
        c = lerp3(c, cloud, a);
    }
    c
}

/// What glass reflects: the sky (with clouds if enabled), and below the
/// horizon and just above it the street and its far side.
pub fn reflected(env: &Env, r: [f32; 3], clouds: f32, eye_m: [f32; 2], px: f32) -> [f32; 3] {
    let street = sc(add(sc(env.sun, 0.22 * (1.0 - env.night)), env.sky), 0.32);
    let up = smooth(-0.02, 0.2, r[2]);
    let s = if up > 0.0 {
        let d = norm([r[0], r[1], r[2].max(0.001)]);
        if clouds > 0.0 { sky_with_clouds(env, d, clouds, eye_m, px) } else { sky(env, d) }
    } else {
        street
    };
    lerp3(street, s, up)
}

/// The fog's color: the horizon's, and with `light` a share of the sun's toward the sun.
pub fn haze(env: &Env, v: [f32; 3]) -> [f32; 3] {
    haze_with_light(env, v, true)
}

pub fn haze_with_light(env: &Env, v: [f32; 3], light: bool) -> [f32; 3] {
    if !light {
        return env.horizon;
    }
    let toward = (-dot32(v, env.sun_dir)).max(0.0);
    let t2 = toward * toward;
    add(env.horizon, sc(env.sun, 0.06 * t2 * t2 * (1.0 - env.night)))
}

/// Smooth value noise in `0..=1` from whole-number hashes at unit grid corners (E10 `look2::noise2`).
#[inline(never)]
pub fn noise2(fx: f32, fy: f32, seed: u32) -> f32 {
    let (ix, iy) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - ix, fy - iy);
    let h = |a: f32, b: f32| (tex::hash(a as i32 as u32, b as i32 as u32, seed) & 1023) as f32 / 1023.0;
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let top = h(ix, iy) + (h(ix + 1.0, iy) - h(ix, iy)) * sx;
    let bot = h(ix, iy + 1.0) + (h(ix + 1.0, iy + 1.0) - h(ix, iy + 1.0)) * sx;
    top + (bot - top) * sy
}

/// Procedural puddles in `0..=1` over 2.5 m cells (`look2::puddles`).
#[inline(never)]
pub fn puddles(x_m: f32, y_m: f32) -> f32 {
    noise2(x_m / 2.5, y_m / 2.5, 733)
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
    /// Cloud deck coverage (`0` = off, `0..=1`).
    pub clouds: f32,
    /// Camera x/y in metres (for cloud UV parallax).
    pub eye_m: [f32; 2],
    /// Angular size of one vertical pixel (for cloud mip LOD).
    pub px_angle: f32,
    /// Wet ground after rain (`0` = dry, `0..=1`).
    pub wet: f32,
    /// Defer reflections to the screen-space reflection pass (returning `kr`).
    pub reflect: bool,
    /// Shadow-filling light (ground bounce, shadow sky boost, sun-ward haze).
    pub light: bool,
}

/// A rough surface's roughness, and glass's (shapes have no key for it).
const ROUGH: f32 = 0.8;
const GLASS_ROUGH: f32 = 0.1;

/// One point of a face to linear light (before the exposure). `texel` is its
/// texture as sampled, `lit` how much of the sun reaches it, `ao` the corner
/// shadow factor (`1.0` open).
pub fn shade(l: &Light, face: &Face, texel: [f32; 4], pos: [f64; 3], lit: f32, ao: f32) -> [f32; 3] {
    shade_kr(l, face, texel, pos, lit, ao).0
}

/// Like [`shade`], also returning the reflectivity factor `kr` when `l.reflect`
/// defers reflection mixing to the screen-space reflection pass.
#[inline(never)]
pub fn shade_kr(l: &Light, face: &Face, texel: [f32; 4], pos: [f64; 3], lit: f32, ao: f32) -> ([f32; 3], f32) {
    let env = l.env;
    let n = face.normal.map(|v| v as f32);
    let tint = [face.color.r as f32 / 255.0, face.color.g as f32 / 255.0, face.color.b as f32 / 255.0];
    // Alpha: above 0 the texture keeps its own color; above a half it shines at night.
    let own = (texel[3] * 2.0).min(1.0);
    let shine = (texel[3] * 2.0 - 1.0).max(0.0);
    let glassy = if face.glass { 1.0 } else { own };
    // A window that is lit at night is dark glass by day.
    let dim = 1.0 - shine * (1.0 - env.night) * 0.8;
    let mut albedo: [f32; 3] = std::array::from_fn(|k| {
        let base = texel[k] * (tint[k] + (1.0 - tint[k]) * own) * dim;
        base * base
    });
    // E10 wet ground: darkens and turns glossy, more in procedural puddles.
    let pos_m = [pos[0] as f32 * l.cell, pos[1] as f32 * l.cell, pos[2] as f32 * l.cell];
    let wet = if l.wet > 0.0 && n[2] > 0.9 && pos_m[2] < 0.4 { l.wet } else { 0.0 };
    let pud = if wet > 0.0 { smooth(0.5, 0.7, puddles(pos_m[0], pos_m[1])) } else { 0.0 };
    if wet > 0.0 {
        albedo = sc(albedo, 1.0 - 0.5 * wet);
    }
    let (v, dist) = match l.eye {
        Some(eye) => {
            let to = [eye[0] - pos[0], eye[1] - pos[1], eye[2] - pos[2]];
            let dist = dot(to, to).sqrt();
            ([(to[0] / dist) as f32, (to[1] / dist) as f32, (to[2] / dist) as f32], dist as f32 * l.cell)
        }
        None => (l.toward, 0.0),
    };
    let ndl = dot32(n, env.sun_dir).max(0.0);
    // Light from the sky and the ground; with `l.light`, bounce from the sunlit
    // ground onto faces that look down or sideways and extra sky in shadow.
    let mut amb = sc(lerp3(env.ground, env.sky, n[2] * 0.5 + 0.5), ao);
    if l.light {
        let bounce = 0.28 * env.sun_dir[2].max(0.0) * (0.5 - 0.5 * n[2]) * (1.0 - env.night);
        amb = add(amb, sc(env.sun, bounce * ao));
        amb = sc(amb, 1.0 + 0.25 * (1.0 - lit) * (1.0 - env.night));
    }
    // The sun's shine: a power that follows the roughness, with Schlick's Fresnel.
    let mut rough = if face.glass { GLASS_ROUGH } else { ROUGH };
    if wet > 0.0 {
        rough = (rough * (1.0 - wet * (0.6 + 0.4 * pud))).max(0.04);
    }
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
    let mut kr = 0.0f32;
    if glassy > 0.0 || wet > 0.0 {
        // The sky in the glass or wet ground; below the horizon, the street.
        let nv = dot32(n, v);
        let r = add(sc(n, 2.0 * nv), sc(v, -1.0));
        let cv = (1.0 - nv.max(0.0)).max(0.0);
        let cv2 = cv * cv;
        let fr = 0.04 + 0.96 * cv2 * cv2 * cv;
        let k_glass = glassy * (0.14 + 0.86 * fr) * (1.0 - 0.7 * shine * env.night);
        let k_wet = wet * (0.06 + 0.46 * pud) * (0.25 + 0.75 * fr);
        let k = k_glass.max(k_wet);
        if l.reflect {
            kr = k;
        } else {
            c = lerp3(c, reflected(env, r, l.clouds, l.eye_m, l.px_angle), k);
        }
    }
    if env.night > 0.0 {
        // Pools of light: the light falls off as the square of the distance,
        // inside a window that ends at the lamp's reach, and mostly downward
        // from the lamp's head.
        let p = pos.map(|v| v as f32);
        let lamp_occ = 0.5 + 0.5 * ao;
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
                let k = w / (d2 + 1.0) * (0.12 + 0.88 * cone * cone) * facing * env.lamp_gain * lamp_occ;
                for ch in 0..3 {
                    c[ch] += albedo[ch] * lamp.color[ch] * k * env.night;
                }
                if wet > 0.0 {
                    // Sharp lamp specular in wet streets and puddles (cone-weighted so lamps
                    // and low headlights gleam crisply in puddles without blowing out bloom).
                    let hl = norm(add(sc(d, 1.0 / dl), v));
                    let mut sp2 = dot32(n, hl).max(0.0);
                    for _ in 0..7 {
                        sp2 *= sp2;
                    }
                    let wet_shine = sp2
                        * (1.5 + 4.5 * pud)
                        * wet
                        * w
                        * (0.12 + 0.88 * cone * cone)
                        * env.night
                        * env.lamp_gain
                        * 0.35
                        / (d2 + 6.0);
                    for ch in 0..3 {
                        c[ch] += lamp.color[ch] * wet_shine;
                    }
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
        let hz = haze_with_light(env, v, l.light);
        for k in 0..3 {
            c[k] = hz[k] + (c[k] - hz[k]) * keep;
        }
    }
    (c, kr)
}

/// Display sRGB transfer from linear 0..1 using three square roots (within 0.003 of exact).
#[inline]
fn srgb_u8(v: f32) -> u8 {
    let t = v.clamp(0.0, 1.0);
    let s1 = t.sqrt();
    let s2 = s1.sqrt();
    let s3 = s2.sqrt();
    let e = (0.585_122_4 * s1 + 0.783_140_3 * s2 - 0.368_262_7 * s3).clamp(0.0, 1.0);
    (e * 255.0 + 0.5).floor() as u8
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
    o.map(srgb_u8)
}

/// Encode exposed linear light using `curve`: Hill's ACES (`Aces`) or simple
/// Reinhard `x / (1 + x)` (`Reinhard`).
pub fn encode_curve(x: [f32; 3], curve: LookCurve) -> [u8; 3] {
    match curve {
        LookCurve::Aces => encode(x),
        LookCurve::Reinhard => x.map(|v| {
            let v = v.max(0.0);
            srgb_u8(v / (1.0 + v))
        }),
    }
}

/// Quantize `0..=1` as an 8-bit normalized GPU texture (`R8Unorm`) stores it.
#[inline]
pub fn q8(x: f32) -> f32 {
    (x.clamp(0.0, 1.0) * 255.0 + 0.5).floor() / 255.0
}

/// Surface tangent frame `(u, v)` for hemisphere AO sampling (E9 `look2.rs`).
#[inline]
fn ao_axes(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let up = if n[2].abs() > 0.99 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let u = norm([up[1] * n[2] - up[2] * n[1], up[2] * n[0] - up[0] * n[2], up[0] * n[1] - up[1] * n[0]]);
    let v = [n[1] * u[2] - n[2] * u[1], n[2] * u[0] - n[0] * u[2], n[0] * u[1] - n[1] * u[0]];
    (u, v)
}

/// Distance along the camera's forward axis in metres (`0.0` for sky/cards).
#[inline]
fn along_of(pos: [f64; 3], ref_pt: [f64; 3], fwd: [f32; 3], cell: f32, is_persp: bool) -> f32 {
    let d = [(pos[0] - ref_pt[0]) as f32, (pos[1] - ref_pt[1]) as f32, (pos[2] - ref_pt[2]) as f32];
    let raw = dot32(d, fwd) * cell + if is_persp { 0.0 } else { 1000.0 };
    raw.max(0.01)
}

/// Full-res distance along the view axis in metres (`0.0` for sky and flat cards),
/// shared between corner shadow (AO) and screen-space reflections (SSR).
#[inline(never)]
fn compute_along(frame: &Frame, width: usize, height: usize, faces: &[u32]) -> Vec<f32> {
    let m = &frame.rows;
    let toward = unit32(frame.toward);
    let fwd = [-toward[0], -toward[1], -toward[2]];
    let is_persp = frame.eye.is_some();
    let ref_pt = frame.eye.unwrap_or(frame.ref_origin);
    let cell = frame.look.cell;
    let mut along = vec![0.0f32; width * height];
    for y in 0..height {
        let sy = y as f64 + 0.5;
        for x in 0..width {
            let i = y * width + x;
            let id = faces[i];
            if id == SKY || id == FLAT {
                continue;
            }
            let face = &frame.faces[id as usize];
            if let Some(pos) = on_plane(m, x as f64 + 0.5, sy, face.normal, face.d) {
                along[i] = along_of(pos, ref_pt, fwd, cell, is_persp);
            }
        }
    }
    along
}

/// Half-size corner shadow (12-sample SSAO + 4 x 4 depth-aware bilateral blur,
/// quantized to 8 bits to match GPU `R8Unorm` targets; E9 `look2.rs`).
#[inline(never)]
fn ssao_half(frame: &Frame, width: usize, height: usize, faces: &[u32], along: &[f32]) -> (usize, Vec<f32>) {
    let m = &frame.rows;
    let toward = unit32(frame.toward);
    let fwd = [-toward[0], -toward[1], -toward[2]];
    let is_persp = frame.eye.is_some();
    let ref_pt = frame.eye.unwrap_or(frame.ref_origin);
    let cell = frame.look.cell;

    let hw = width.div_ceil(2);
    let hh = height.div_ceil(2);
    let mut raw = vec![1.0f32; hw * hh];
    let mut small = vec![0.0f32; hw * hh];
    let inv_cell = 1.0 / cell.max(1e-6);

    for hy in 0..hh {
        let fy = hy * 2;
        for hx in 0..hw {
            let fx = hx * 2;
            let fi = fy * width + fx;
            let a = along[fi];
            small[hy * hw + hx] = a;
            if a <= 0.0 {
                continue;
            }
            let id = faces[fi];
            let face = &frame.faces[id as usize];
            let Some(p) = on_plane(m, fx as f64 + 0.5, fy as f64 + 0.5, face.normal, face.d) else {
                continue;
            };
            let n = face.normal.map(|v| v as f32);
            let radius_m = AO_RADIUS * (1.0 + a * 0.02);
            let radius_c = radius_m * inv_cell;
            let bias_m = 0.03 + a * 0.002;
            let (u0, v0) = ao_axes(n);
            let rot = AO_ROT[AO_TILE[(hy % 4) * 4 + (hx % 4)]];
            let t = add(sc(u0, rot[0]), sc(v0, rot[1]));
            let b = [n[1] * t[2] - n[2] * t[1], n[2] * t[0] - n[0] * t[2], n[0] * t[1] - n[1] * t[0]];
            let mut hidden = 0.0f32;
            for kk in AO_KERNEL {
                let off = sc(add(add(sc(t, kk[0]), sc(b, kk[1])), sc(n, kk[2])), radius_c * kk[3]);
                let s = [p[0] + f64::from(off[0]), p[1] + f64::from(off[1]), p[2] + f64::from(off[2])];
                let sw = m[3][0] * s[0] + m[3][1] * s[1] + m[3][2] * s[2] + m[3][3];
                if sw <= 1.0e-4 {
                    continue;
                }
                let qx = ((m[0][0] * s[0] + m[0][1] * s[1] + m[0][2] * s[2] + m[0][3]) / sw).floor();
                let qy = ((m[1][0] * s[0] + m[1][1] * s[1] + m[1][2] * s[2] + m[1][3]) / sw).floor();
                if qx < 0.0 || qy < 0.0 || qx >= width as f64 || qy >= height as f64 {
                    continue;
                }
                let sa = along_of(s, ref_pt, fwd, cell, is_persp);
                let scene = along[qy as usize * width + qx as usize];
                if scene > 0.0 && scene < sa - bias_m {
                    hidden += (2.0 - (sa - scene) / radius_m).clamp(0.0, 1.0);
                }
            }
            raw[hy * hw + hx] = q8(1.0 - hidden / AO_SAMPLES as f32);
        }
    }

    // 4 x 4 depth-aware bilateral blur over the half-size grid.
    let mut blurred = vec![1.0f32; hw * hh];
    for hy in 0..hh {
        for hx in 0..hw {
            let i = hy * hw + hx;
            let a = small[i];
            if a <= 0.0 {
                continue;
            }
            let (mut sum, mut count) = (0.0f32, 0.0f32);
            for dy in -1i32..=2 {
                for dx in -1i32..=2 {
                    let (xx, yy) = (hx as i32 + dx, hy as i32 + dy);
                    if xx < 0 || yy < 0 || xx >= hw as i32 || yy >= hh as i32 {
                        continue;
                    }
                    let j = yy as usize * hw + xx as usize;
                    if (small[j] - a).abs() <= 0.05 * a + 0.1 {
                        sum += raw[j];
                        count += 1.0;
                    }
                }
            }
            blurred[i] = q8(sum / count.max(1.0));
        }
    }
    (hw, blurred)
}

/// Trace one screen-space reflection ray from pixel `(x, y)` through `along`
/// (40 growing steps + 4 halvings, sky+clouds fallback, then distance fog).
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn trace_ssr(
    frame: &Frame,
    light: &Light,
    faces: &[u32],
    along: &[f32],
    hdr: &[[f32; 3]],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
    exposure: f32,
) -> [f32; 3] {
    let i = y * width + x;
    let id = faces[i];
    if id == SKY || id == FLAT {
        return hdr[i];
    }
    let m = &frame.rows;
    let face = &frame.faces[id as usize];
    let Some(pos) = on_plane(m, x as f64 + 0.5, y as f64 + 0.5, face.normal, face.d) else {
        return hdr[i];
    };
    let n = face.normal.map(|v| v as f32);
    let cell = frame.look.cell;
    let inv_cell = 1.0 / cell.max(1e-6);
    let toward = light.toward;
    let fwd = [-toward[0], -toward[1], -toward[2]];
    let is_persp = frame.eye.is_some();
    let ref_pt = frame.eye.unwrap_or(frame.ref_origin);
    let (v, dist) = match frame.eye {
        Some(eye) => {
            let to = [eye[0] - pos[0], eye[1] - pos[1], eye[2] - pos[2]];
            let l = dot(to, to).sqrt();
            ([(to[0] / l) as f32, (to[1] / l) as f32, (to[2] / l) as f32], l as f32 * cell)
        }
        None => (toward, 0.0),
    };
    let nv = dot32(n, v);
    let r = add(sc(n, 2.0 * nv), sc(v, -1.0));
    let mut refl = sc(reflected(&frame.env, r, light.clouds, light.eye_m, light.px_angle), exposure);

    let probe = |t: f32| -> Option<(usize, f32, f32, f32)> {
        let step_c = f64::from(t * inv_cell);
        let s =
            [pos[0] + f64::from(r[0]) * step_c, pos[1] + f64::from(r[1]) * step_c, pos[2] + f64::from(r[2]) * step_c];
        let sw = m[3][0] * s[0] + m[3][1] * s[1] + m[3][2] * s[2] + m[3][3];
        if sw <= 1.0e-4 {
            return None;
        }
        let qx = ((m[0][0] * s[0] + m[0][1] * s[1] + m[0][2] * s[2] + m[0][3]) / sw).floor();
        let qy = ((m[1][0] * s[0] + m[1][1] * s[1] + m[1][2] * s[2] + m[1][3]) / sw).floor();
        if qx < 0.0 || qy < 0.0 || qx >= width as f64 || qy >= height as f64 {
            return None;
        }
        let (ix, iy) = (qx as usize, qy as usize);
        let ex = (((ix as f32 + 0.5) / width as f32) * 2.0 - 1.0).abs();
        let ey = (((iy as f32 + 0.5) / height as f32) * 2.0 - 1.0).abs();
        let sa = along_of(s, ref_pt, fwd, cell, is_persp);
        Some((iy * width + ix, sa, ex.max(ey), along[iy * width + ix]))
    };
    let behind = |sa: f32, scene: f32, t: f32| scene > 0.0 && sa > scene + 0.02 && sa - scene < (t * 0.08).max(0.4);
    let (mut prev, mut t) = (0.0f32, 0.25f32);
    for _ in 0..40 {
        let Some((_, sa, _, scene)) = probe(t) else { break };
        if behind(sa, scene, t) {
            let (mut lo, mut hi) = (prev, t);
            for _ in 0..4 {
                let mid = (lo + hi) * 0.5;
                match probe(mid) {
                    Some((_, sa, _, scene)) if behind(sa, scene, mid) => hi = mid,
                    _ => lo = mid,
                }
            }
            if let Some((hit_i, _, edge, _)) = probe(hi)
                && faces[hit_i] != FLAT
            {
                let hit = hdr[hit_i];
                let w = 1.0 - smooth(0.85, 1.0, edge);
                refl = lerp3(refl, hit, w);
            }
            break;
        }
        prev = t;
        t = t * 1.15 + 0.05;
    }

    if is_persp {
        let fo = dist * frame.env.fog;
        let keep = 1.0 / (1.0 + fo * fo * 3.0);
        let hz = sc(haze_with_light(&frame.env, v, frame.look.light), exposure);
        for ch in 0..3 {
            refl[ch] = hz[ch] + (refl[ch] - hz[ch]) * keep;
        }
    }
    refl
}

/// Apply screen-space reflections (full-res or half-res) over the exposed HDR frame.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn apply_ssr(
    frame: &Frame,
    light: &Light,
    faces: &[u32],
    along: &[f32],
    hdr: &[[f32; 3]],
    kr: &[f32],
    width: usize,
    height: usize,
    exposure: f32,
) -> Vec<[f32; 3]> {
    let mut out = hdr.to_vec();
    if frame.look.reflect_half {
        let (hw, hh) = (width.div_ceil(2), height.div_ceil(2));
        let mut half = vec![[0.0f32; 3]; hw * hh];
        for hy in 0..hh {
            for hx in 0..hw {
                let (mut found, mut bx, mut by) = (false, hx * 2, hy * 2);
                for dy in 0..2 {
                    let fy = hy * 2 + dy;
                    if found || fy >= height {
                        continue;
                    }
                    for dx in 0..2 {
                        let fx = hx * 2 + dx;
                        if found || fx >= width {
                            continue;
                        }
                        if kr[fy * width + fx] > 0.0 {
                            found = true;
                            bx = fx;
                            by = fy;
                        }
                    }
                }
                if found {
                    half[hy * hw + hx] = trace_ssr(frame, light, faces, along, hdr, width, height, bx, by, exposure);
                }
            }
        }
        for y in 0..height {
            for x in 0..width {
                let i = y * width + x;
                let k = kr[i];
                if k > 0.0 {
                    let refl = half[(y / 2) * hw + (x / 2)];
                    out[i] = lerp3(hdr[i], refl, k);
                }
            }
        }
    } else {
        for y in 0..height {
            for x in 0..width {
                let i = y * width + x;
                let k = kr[i];
                if k > 0.0 {
                    let refl = trace_ssr(frame, light, faces, along, hdr, width, height, x, y, exposure);
                    out[i] = lerp3(hdr[i], refl, k);
                }
            }
        }
    }
    out
}

/// 5-level bloom glow pyramid over exposed linear HDR pixels (E9 `look2.rs`).
#[inline(never)]
fn apply_bloom(x: &mut [[f32; 3]], w: usize, h: usize, strength: f32) {
    if strength <= 0.0 || w == 0 || h == 0 {
        return;
    }
    let bright: Vec<[f32; 3]> = x
        .iter()
        .map(|c| {
            let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            let k = (l - BLOOM_FROM).max(0.0) / l.max(1.0e-4);
            sc(*c, k)
        })
        .collect();
    let mut levels: Vec<(Vec<[f32; 3]>, usize, usize)> = Vec::with_capacity(BLOOM_LEVELS);
    let (mut src, mut sw, mut sh) = (bright, w, h);
    for _ in 0..BLOOM_LEVELS {
        let (dw, dh) = ((sw / 2).max(1), (sh / 2).max(1));
        let d = bloom_down(&src, sw, sh, dw, dh);
        levels.push((d.clone(), dw, dh));
        (src, sw, sh) = (d, dw, dh);
    }
    let (mut acc, mut aw, mut ah) = levels.pop().expect("a bloom level");
    while let Some((d, dw, dh)) = levels.pop() {
        let u = bloom_up(&acc, aw, ah, dw, dh);
        acc = d.iter().zip(&u).map(|(a, b)| add(*a, *b)).collect();
        (aw, ah) = (dw, dh);
    }
    let full = bloom_up(&acc, aw, ah, w, h);
    let k = strength / BLOOM_LEVELS as f32;
    for (c, b) in x.iter_mut().zip(&full) {
        *c = add(*c, sc(*b, k));
    }
}

#[inline(never)]
fn bloom_down(src: &[[f32; 3]], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<[f32; 3]> {
    const WT: [f32; 4] = [0.125, 0.375, 0.375, 0.125];
    let mut out = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        for x in 0..dw {
            let mut c = [0.0; 3];
            for (j, wy) in WT.iter().enumerate() {
                let yy = (2 * y + j).saturating_sub(1).min(sh - 1);
                for (i, wx) in WT.iter().enumerate() {
                    let xx = (2 * x + i).saturating_sub(1).min(sw - 1);
                    c = add(c, sc(src[yy * sw + xx], wx * wy));
                }
            }
            out.push(c);
        }
    }
    out
}

#[inline(never)]
fn bloom_up(src: &[[f32; 3]], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<[f32; 3]> {
    let taps = |x: usize, n: usize| -> (usize, usize, f32) {
        let m = x / 2;
        if x.is_multiple_of(2) {
            (m.saturating_sub(1).min(n - 1), m.min(n - 1), 0.75)
        } else {
            (m.min(n - 1), (m + 1).min(n - 1), 0.25)
        }
    };
    let mut out = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        let (y0, y1, fy) = taps(y, sh);
        for x in 0..dw {
            let (x0, x1, fx) = taps(x, sw);
            let top = add(sc(src[y0 * sw + x0], 1.0 - fx), sc(src[y0 * sw + x1], fx));
            let bot = add(sc(src[y1 * sw + x0], 1.0 - fx), sc(src[y1 * sw + x1], fx));
            out.push(add(sc(top, 1.0 - fy), sc(bot, fy)));
        }
    }
    out
}

/// The look pass: every pixel of `faces` (a face's number, [`SKY`] or
/// [`FLAT`]) lit into `rgba`.
pub fn paint(frame: &Frame, width: usize, height: usize, faces: &[u32], rgba: &mut [u8]) {
    let shadows = ShadowMap::build(frame);
    let grid = LampGrid::build(&frame.lamps, frame.look.cell);
    let toward = unit32(frame.toward);
    let clouds = frame.look.clouds;
    let ref_pt = frame.eye.unwrap_or(frame.ref_origin);
    let eye_m = [(ref_pt[0] as f32) * frame.look.cell, (ref_pt[1] as f32) * frame.look.cell];
    let px = px_angle(&frame.rows, width as u32, height as u32, frame.eye);
    let light = Light {
        env: &frame.env,
        lamps: &frame.lamps,
        grid: &grid,
        eye: frame.eye,
        toward,
        cell: frame.look.cell,
        clouds,
        eye_m,
        px_angle: px,
        wet: frame.look.wet,
        reflect: frame.look.reflect,
        light: frame.look.light,
    };
    let m = &frame.rows;
    let exposure = match frame.look.curve {
        LookCurve::Aces => frame.env.exposure,
        LookCurve::Reinhard => 1.0,
    };
    let along = (frame.look.ao || frame.look.reflect).then(|| compute_along(frame, width, height, faces));
    let ao_buf = frame.look.ao.then(|| ssao_half(frame, width, height, faces, along.as_deref().expect("along built")));
    let iso_dir = toward.map(|v| -v);
    let iso_sky =
        if clouds > 0.0 { sky_with_clouds(&frame.env, iso_dir, clouds, eye_m, px) } else { sky(&frame.env, iso_dir) };
    let use_bloom = frame.look.bloom > 0.0;
    let use_reflect = frame.look.reflect;
    let need_hdr = use_bloom || use_reflect;
    let mut hdr = if need_hdr { vec![[0.0f32; 3]; width * height] } else { Vec::new() };
    let mut kr_buf = if use_reflect { vec![0.0f32; width * height] } else { Vec::new() };

    for y in 0..height {
        let sy = y as f64 + 0.5;
        for x in 0..width {
            let i = y * width + x;
            let sx = x as f64 + 0.5;
            let (linear, kr) = match faces[i] {
                FLAT => continue,
                SKY => {
                    let sky_c = match frame.eye {
                        // The line of sight: across both planes through it, away from the eye.
                        Some(_) => {
                            let a = [m[0][0] - sx * m[3][0], m[0][1] - sx * m[3][1], m[0][2] - sx * m[3][2]];
                            let b = [m[1][0] - sy * m[3][0], m[1][1] - sy * m[3][1], m[1][2] - sy * m[3][2]];
                            let mut d = cross(a, b);
                            if dot(d, [m[3][0], m[3][1], m[3][2]]) < 0.0 {
                                d = d.map(|v| -v);
                            }
                            let dir = unit32(d);
                            if clouds > 0.0 {
                                sky_with_clouds(&frame.env, dir, clouds, eye_m, px)
                            } else {
                                sky(&frame.env, dir)
                            }
                        }
                        None => iso_sky,
                    };
                    (sky_c, 0.0)
                }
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
                    let ao = ao_buf.as_ref().map_or(1.0, |(hw, buf)| buf[(y / 2) * hw + (x / 2)]);
                    shade_kr(&light, face, texel, pos, lit, ao)
                }
            };
            let exposed = sc(linear, exposure);
            if need_hdr {
                hdr[i] = exposed;
                if use_reflect {
                    kr_buf[i] = kr;
                }
            } else {
                let out = encode_curve(exposed, frame.look.curve);
                rgba[i * 4..i * 4 + 4].copy_from_slice(&[out[0], out[1], out[2], 255]);
            }
        }
    }

    if use_reflect {
        hdr = apply_ssr(
            frame,
            &light,
            faces,
            along.as_deref().expect("along built"),
            &hdr,
            &kr_buf,
            width,
            height,
            exposure,
        );
    }
    if use_bloom {
        apply_bloom(&mut hdr, width, height, frame.look.bloom);
    }
    if need_hdr {
        for (i, &c) in hdr.iter().enumerate() {
            if faces[i] == FLAT {
                continue;
            }
            let out = encode_curve(c, frame.look.curve);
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

    #[test]
    fn part2_curve_clouds_bloom_and_quantization_follow_their_rules() {
        // Reinhard vs ACES tone curve.
        assert_eq!(encode_curve([0.0; 3], LookCurve::Reinhard), [0, 0, 0]);
        assert_eq!(encode_curve([0.0; 3], LookCurve::Aces), [0, 0, 0]);
        assert_eq!(encode_curve([0.18; 3], LookCurve::Aces), encode([0.18; 3]));
        let r_mid = encode_curve([0.18; 3], LookCurve::Reinhard)[0];
        let a_mid = encode_curve([0.18; 3], LookCurve::Aces)[0];
        assert!(r_mid > a_mid, "Reinhard lifts midtones compared to unexposed ACES ({r_mid} vs {a_mid})");

        // Cloud deck: off equals sky bit for bit; on changes an upward sky ray.
        let env = Env::at(14.0);
        let up = norm([0.3, 0.4, 0.5]);
        assert_eq!(sky_with_clouds(&env, up, 0.0, [0.0, 0.0], 0.001), sky(&env, up));
        let with_c = sky_with_clouds(&env, up, 0.7, [100.0, 200.0], 0.001);
        assert_ne!(with_c, sky(&env, up));

        // Bloom: pixels under 1.0 stay unchanged; a bright pixel (> 1.0) spreads glow to neighbors.
        let mut dim = vec![[0.4f32, 0.4, 0.4]; 16 * 16];
        let before = dim.clone();
        apply_bloom(&mut dim, 16, 16, 0.3);
        assert_eq!(dim, before);

        let mut bright = vec![[0.0f32; 3]; 16 * 16];
        bright[8 * 16 + 8] = [6.0, 4.0, 2.0];
        apply_bloom(&mut bright, 16, 16, 0.3);
        assert!(bright[8 * 16 + 9][0] > 0.01, "glow should spread to neighbor: {:?}", bright[8 * 16 + 9]);
        assert!(bright[8 * 16 + 9][0] > bright[8 * 16 + 9][2], "warm tint preserved");

        // 8-bit quantization matches R8Unorm rounding.
        assert_eq!(q8(0.0), 0.0);
        assert_eq!(q8(1.0), 1.0);
        assert_eq!(q8(0.5), 128.0 / 255.0);
    }

    #[test]
    fn part3_wet_puddles_fill_light_and_ssr_follow_their_rules() {
        // Puddles are deterministic and bounded in [0, 1], varying across metres.
        let p0 = puddles(1.2, 3.4);
        let p1 = puddles(1.2, 3.4);
        let p2 = puddles(14.7, 29.1);
        assert_eq!(p0, p1);
        assert!((0.0..=1.0).contains(&p0) && (0.0..=1.0).contains(&p2));
        assert_ne!(p0, p2);

        // Shadow-filling light toggle changes haze toward sun.
        let env = Env::at(14.0);
        let sun = env.sun_dir;
        let toward_sun = [-sun[0], -sun[1], -sun[2]];
        let hz_off = haze_with_light(&env, toward_sun, false);
        let hz_on = haze_with_light(&env, toward_sun, true);
        assert_eq!(hz_off, env.horizon);
        assert!(hz_on[0] > hz_off[0], "sun-ward haze should warm with light=true");

        // Wet ground darkens albedo and returns nonzero deferred kr when reflect=true.
        let grid = LampGrid::default();
        let face = Face {
            normal: [0.0, 0.0, 1.0],
            d: 0.0,
            u: [0.25, 0.0, 0.0],
            v: [0.0, 0.25, 0.0],
            color: Rgba::rgb(120, 120, 120),
            texture: 4,
            glow: 0.0,
            glass: false,
        };
        let dry_light = Light {
            env: &env,
            lamps: &[],
            grid: &grid,
            eye: Some([0.0, -10.0, 6.0]),
            toward: [0.0, -0.8, 0.6],
            cell: 1.0,
            clouds: 0.0,
            eye_m: [0.0, -10.0],
            px_angle: 0.001,
            wet: 0.0,
            reflect: true,
            light: true,
        };
        let wet_light = Light { wet: 1.0, ..dry_light };
        let (dry_c, dry_kr) = shade_kr(&dry_light, &face, [0.5, 0.5, 0.5, 0.0], [2.0, 2.0, 0.0], 1.0, 1.0);
        let (wet_c, wet_kr) = shade_kr(&wet_light, &face, [0.5, 0.5, 0.5, 0.0], [2.0, 2.0, 0.0], 1.0, 1.0);
        assert_eq!(dry_kr, 0.0);
        assert!(wet_kr > 0.0, "wet ground should produce positive kr");
        assert!(wet_c[0] < dry_c[0], "wet ground darkens base diffuse light");
    }
}
