//! Models: the solids a `[[shape]]` list is drawn as.
//!
//! A [`Model`] is a shape list in a footprint, turned a number of quarter
//! turns. [`bake`] makes it into flat faces: where their corners are from
//! the corner of the footprint, which way each face looks, and its color
//! under the light. Both renderers draw exactly these faces: the reference
//! renderer projects their corners, and the GPU renderer loads them as a
//! mesh and draws every entity of the model as an instance of it. Nothing
//! about a shape is decided anywhere else.
//!
//! Every number here comes from exact operations in a fixed order (ADR
//! 0005): corners are single-precision sums and products of what the file
//! says, a face's normal is the cross product of two of its edges divided by
//! its length (one square root), and the round shapes take their corners
//! from the engine's own sine and cosine. So a face has the same color on
//! every platform, to the bit.

use std::ops::Range;
use std::sync::Arc;

use rwgpuengine_core::color::Rgba;
use rwgpuengine_core::math::sin_cos_deg64;
use rwgpuengine_data::{Axis, ShapeDef, ShapeKind, turn_about};

use crate::list::Light;
use crate::reference::shade;

/// The sides a cylinder and a cone are drawn with (ADR 0029 has the
/// measurement). A multiple of four, so that a quarter turn of a round
/// shape is the same shape: the engine's sine and cosine are exact at
/// quarter turns and mirror each other in between.
pub const ROUND_SIDES: usize = 16;

/// What a shape list is drawn as: its shapes, in the cells its entity
/// covers, turned `turn` quarter turns from +x toward +y about the middle of
/// those cells; or, for a free thing (ADR 0035), turned `heading` degrees
/// about the middle of its footprint, which stands on its point. A `pose`
/// turns its parts (ADR 0036).
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub shapes: Arc<[ShapeDef]>,
    /// The cells covered along x and y, as the entity stands (turned).
    pub footprint: [i32; 2],
    pub turn: u8,
    /// A free thing's heading in degrees. Its points are then from the corner
    /// of the square of side `2 * free_half(footprint)` about the footprint's
    /// middle, which holds it at every heading.
    pub heading: Option<f64>,
    pub pose: Option<Arc<Pose>>,
    /// When `> 0.0`, the model is baked once at rest centered at `[0, 0, 0]`
    /// with per-vertex two-bone skin codes for a cell size of `skin_cell` metres
    /// (ADR 0043). `0.0` for all unskinned models.
    pub skin_cell: f32,
}

/// Degrees each named part is turned about its pivot, from its rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose(pub Vec<(String, f64)>);

impl Pose {
    /// `name=degrees` pairs joined by commas: `thigh_l=30,arm_r=-20`.
    pub fn parse(text: &str) -> Result<Pose, String> {
        let mut out = Vec::new();
        for item in text.split(',').map(str::trim).filter(|i| !i.is_empty()) {
            let (name, deg) = item.split_once('=').ok_or_else(|| format!("`{item}` is not `part=degrees`"))?;
            let deg: f64 = deg.trim().parse().map_err(|_| format!("`{deg}` in `{item}` is not a number of degrees"))?;
            if !deg.is_finite() || deg.abs() > 360.0 {
                return Err(format!("`{item}`: a part turns from -360 to 360 degrees"));
            }
            out.push((name.trim().to_string(), deg));
        }
        Ok(Pose(out))
    }

    fn get(&self, part: &str) -> Option<f64> {
        self.0.iter().rev().find(|(n, _)| n == part).map(|(_, d)| *d)
    }
}

/// Half the side of the square a free thing's model is drawn in: half the
/// diagonal of its footprint, so the model fits at every heading.
pub fn free_half(footprint: [i32; 2]) -> f64 {
    let [w, h] = footprint.map(f64::from);
    (w * w + h * h).sqrt() / 2.0
}

impl Model {
    /// How high the model reaches above the entity's own height (at rest).
    pub fn height(&self) -> f32 {
        let [fw, fh] = self.footprint.map(|v| v as f32);
        let (w, h) = if self.turn.is_multiple_of(2) { (fw, fh) } else { (fh, fw) };
        // ADR 0029's sum for a plain shape: the render list asks this of every instance.
        let top = |s: &ShapeDef| if s.more.is_none() { s.at[2] + s.size[2] } else { s.reach(w, h).1[2] };
        self.shapes.iter().map(top).fold(0.0, f32::max)
    }
}

/// One flat face of a baked model.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// Its corners are `Baked::corners[corners]`, counter-clockwise seen from
    /// outside (clockwise on the screen, where y runs down).
    pub corners: Range<u32>,
    /// Outward, of length 1.
    pub normal: [f64; 3],
    /// Its color under the light.
    pub color: Rgba,
    /// For a face that looks straight up or down: its height above the
    /// instance's `pos`. Such a face is drawn by its plane and has a rank.
    pub level: Option<f32>,
}

/// The faces of one shape of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    pub kind: ShapeKind,
    /// Its part of [`Baked::points`] and of [`Baked::faces`].
    pub points: Range<u32>,
    pub faces: Range<u32>,
}

/// A model as flat faces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Baked {
    /// Corner positions, from the instance's `pos` (the corner of the
    /// footprint with the lowest x and y, at the entity's height; or centered
    /// at `[0, 0, 0]` for a skinned model).
    pub points: Vec<[f32; 3]>,
    /// The corners of every face, one face after the other, as places in
    /// `points`.
    pub corners: Vec<u32>,
    pub faces: Vec<Face>,
    /// One per shape, in the order of the list.
    pub solids: Vec<Solid>,
    /// Per-vertex two-bone skin codes (`b0 | (b1 << 8) | (w1_u16 << 16)`) for
    /// skinned models (`Model::skin_cell > 0.0`); empty for unskinned models.
    #[cfg(feature = "look")]
    pub skin: Vec<u32>,
}

/// The corners of the shapes with flat sides, each in its own box (every
/// coordinate from 0 to 1): the eight of a box, numbered as the reference
/// renderer numbers them (x, then y, then z), and the two ends of a roof's
/// ridge, which runs along x above the middle.
const CORNERS: [[f32; 3]; 10] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [1.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [1.0, 0.0, 1.0],
    [0.0, 1.0, 1.0],
    [1.0, 1.0, 1.0],
    [0.0, 0.5, 1.0],
    [1.0, 0.5, 1.0],
];

/// The faces of a shape with flat sides at `turn = 0`, as corners of
/// [`CORNERS`], counter-clockwise seen from outside.
fn flat_faces(kind: ShapeKind) -> &'static [&'static [u8]] {
    match kind {
        // The six of the reference renderer's box, in its order.
        ShapeKind::Box => &[&[1, 3, 7, 5], &[0, 4, 6, 2], &[2, 6, 7, 3], &[0, 1, 5, 4], &[4, 5, 7, 6], &[0, 2, 3, 1]],
        // The slope that looks toward -y, the one toward +y, the gable ends at -x and +x, the floor.
        ShapeKind::Roof => &[&[0, 1, 9, 8], &[3, 2, 8, 9], &[0, 8, 2], &[1, 3, 9], &[0, 2, 3, 1]],
        // It rises toward +x: the slope, the high side, the flanks at -y and +y, the floor.
        _ => &[&[0, 5, 7, 2], &[1, 3, 7, 5], &[0, 1, 5], &[2, 7, 3], &[0, 2, 3, 1]],
    }
}

/// A quarter turn of a point of the rectangle `w` by `h`, from +x toward +y,
/// `turn` times: where it is in the rectangle as it then lies (`h` by `w`
/// after an odd number).
fn turned(p: [f32; 2], turn: u8, w: f32, h: f32) -> [f32; 2] {
    match turn % 4 {
        0 => p,
        1 => [h - p[1], p[0]],
        2 => [w - p[0], h - p[1]],
        _ => [p[1], w - p[0]],
    }
}

impl Baked {
    /// Add the face with these corners (places in `points`,
    /// counter-clockwise seen from outside), in `color` under `light`.
    #[inline(never)]
    fn face(&mut self, corners: &[u32], color: Rgba, light: &Light) {
        let at = |k: usize| self.points[corners[k] as usize].map(f64::from);
        let (a, b, c) = (at(0), at(1), at(2));
        let (e, f) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let n = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]];
        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        // A face with no area (a size too small to hold next to its place) is not drawn.
        if length == 0.0 || !length.is_finite() {
            return;
        }
        let normal = n.map(|v| v / length);
        // Level: every corner at one height.
        let height = a[2] as f32;
        let level = corners.iter().all(|c| self.points[*c as usize][2] == height);
        let start = self.corners.len() as u32;
        self.corners.extend_from_slice(corners);
        self.faces.push(Face {
            corners: start..self.corners.len() as u32,
            normal,
            color: shade(color, light.shade(normal.map(|v| v as f32))),
            level: level.then_some(height),
        });
    }
}

/// The model as flat faces, each with its color under `light`.
#[inline(never)]
pub fn bake(model: &Model, light: &Light) -> Baked {
    let mut out = Baked::default();
    // The footprint before the model was turned.
    let [fw, fh] = model.footprint.map(|v| v as f32);
    let (w, h) = if model.turn.is_multiple_of(2) { (fw, fh) } else { (fh, fw) };
    const N: u32 = ROUND_SIDES as u32;
    // A free thing's turn: the owned sine and cosine of its heading, exact
    // operations after them (ADR 0035). Skinned models bake once at rest
    // centered at [0, 0, 0]; heading and pose live in their per-instance bones.
    #[cfg(feature = "look")]
    let skel =
        (model.skin_cell > 0.0).then(|| crate::skin::Skeleton::from_shapes(&model.shapes, model.footprint)).flatten();
    #[cfg(feature = "look")]
    let mut vertex_bones: Vec<u8> = Vec::new();
    #[cfg(feature = "look")]
    let is_skinned = skel.is_some();
    #[cfg(not(feature = "look"))]
    let is_skinned = false;

    let heading = if is_skinned {
        None
    } else {
        model.heading.map(|h| {
            let (sin, cos) = sin_cos_deg64(h);
            (sin, cos, free_half(model.footprint))
        })
    };
    // The corners of one shape in its own box (every coordinate from 0 to 1).
    let mut unit: Vec<[f32; 3]> = Vec::new();
    // The faces of a shape of ADR 0036, as places in `unit`.
    let mut faces: Vec<Vec<u32>> = Vec::new();
    for s in model.shapes.iter() {
        let first = out.points.len() as u32;
        let first_face = out.faces.len() as u32;
        let more = s.more();
        let flat_top = s.kind == ShapeKind::Cone && more.top > 0.0;
        let round = matches!(s.kind, ShapeKind::Cylinder | ShapeKind::Cone) && !flat_top;
        let top = s.kind == ShapeKind::Cylinder;
        // Where each of `CORNERS` is among the shape's corners.
        let mut places = [u32::MAX; CORNERS.len()];
        unit.clear();
        faces.clear();
        match s.kind {
            ShapeKind::Box | ShapeKind::Roof | ShapeKind::Wedge => {
                // Only the corners its faces use, in the order first used.
                for c in flat_faces(s.kind).iter().flat_map(|f| f.iter()) {
                    if places[*c as usize] == u32::MAX {
                        places[*c as usize] = first + unit.len() as u32;
                        unit.push(CORNERS[*c as usize]);
                    }
                }
            }
            _ if round => {
                // The base: N corners on the circle that touches the four sides of the box,
                // counter-clockwise from the middle of the +x side. Then the top, or the point.
                for i in 0..if top { 2 * N } else { N } {
                    let (sin, cos) = sin_cos_deg64((i % N) as f64 * 360.0 / N as f64);
                    unit.push([(0.5 + 0.5 * cos) as f32, (0.5 + 0.5 * sin) as f32, (i / N) as f32]);
                }
                if !top {
                    unit.push([0.5, 0.5, 1.0]);
                }
            }
            _ => solid(s, &mut unit, &mut faces),
        }
        // Its turn in its box (a round shape is the same at every turn), its
        // box, then ADR 0036's angle, pose and mirror, then the whole model;
        // a free thing's then turned its heading about the footprint's
        // middle, from the square's corner.
        let symmetric = round || matches!(s.kind, ShapeKind::Sphere | ShapeKind::Capsule) || flat_top;
        let moved = Moved::of(s, if is_skinned { None } else { model.pose.as_deref() }, [w, h]);
        out.points.extend(unit.iter().map(|u| {
            let [u0, u1] = turned([u[0], u[1]], if symmetric { 0 } else { s.turn }, 1.0, 1.0);
            let mut p = [s.at[0] + s.size[0] * u0, s.at[1] + s.size[1] * u1, s.at[2] + s.size[2] * u[2]];
            if let Some(m) = &moved {
                p = m.apply(p);
            }
            if is_skinned {
                return [p[0] - fw * 0.5, p[1] - fh * 0.5, p[2]];
            }
            let [x, y] = turned([p[0], p[1]], model.turn, w, h);
            let [x, y] = match heading {
                Some((sin, cos, half)) => {
                    let (dx, dy) = (f64::from(x) - f64::from(fw) / 2.0, f64::from(y) - f64::from(fh) / 2.0);
                    [(half + dx * cos - dy * sin) as f32, (half + dx * sin + dy * cos) as f32]
                }
                None => [x, y],
            };
            [x, y, p[2]]
        }));
        #[cfg(feature = "look")]
        if let Some(skel) = &skel {
            let bone = skel.shape_bone(s);
            vertex_bones.resize(out.points.len(), bone);
        }
        // A reflection turns every face's corners the other way round.
        let flip = moved.as_ref().is_some_and(|m| m.mirror.count_ones() % 2 == 1);
        let emit = |out: &mut Baked, corners: &mut [u32]| {
            if flip {
                corners.reverse();
            }
            out.face(corners, s.color, light);
        };
        if round {
            for i in 0..N {
                let next = (i + 1) % N;
                let side = if top { [i, next, N + next, N + i] } else { [i, next, N, N] };
                emit(&mut out, &mut side.map(|c| first + c)[..if top { 4 } else { 3 }]);
            }
            // The level faces: a cylinder's top looks up, the base looks down.
            for up in [true, false] {
                if up && !top {
                    continue;
                }
                let mut ring: [u32; ROUND_SIDES] =
                    std::array::from_fn(|i| first + if up { N + i as u32 } else { N - 1 - i as u32 });
                emit(&mut out, &mut ring);
            }
        } else if !faces.is_empty() {
            for face in &mut faces {
                face.iter_mut().for_each(|c| *c += first);
                emit(&mut out, face);
            }
        } else {
            for face in flat_faces(s.kind) {
                let mut corners = [0; 4];
                for (k, c) in face.iter().enumerate() {
                    corners[k] = places[*c as usize];
                }
                emit(&mut out, &mut corners[..face.len()]);
            }
        }
        out.solids.push(Solid {
            kind: s.kind,
            points: first..out.points.len() as u32,
            faces: first_face..out.faces.len() as u32,
        });
    }
    #[cfg(feature = "look")]
    if let Some(skel) = &skel {
        out.skin = crate::skin::skin_weights(&out.points, &vertex_bones, skel, model.skin_cell);
    }
    out
}

/// A shape's angle, pose and mirror (ADR 0036): the sines and cosines worked
/// out once, then applied to each corner of its box in double precision.
struct Moved {
    angle: Option<([f64; 3], Axis, f64, f64)>,
    parts: Vec<([f64; 3], Axis, f64, f64)>,
    mirror: u8,
    size: [f64; 2],
}

impl Moved {
    fn of(s: &ShapeDef, pose: Option<&Pose>, [w, h]: [f32; 2]) -> Option<Moved> {
        let m = s.more.as_deref()?;
        let angle = (m.angle != 0.0).then(|| {
            let (sin, cos) = sin_cos_deg64(f64::from(m.angle));
            let mid = std::array::from_fn(|k| f64::from(s.at[k]) + f64::from(s.size[k]) / 2.0);
            (mid, m.axis, sin, cos)
        });
        let parts = match pose {
            Some(pose) => m
                .parts
                .iter()
                .filter_map(|p| {
                    let (sin, cos) = sin_cos_deg64(pose.get(&p.name)?);
                    Some((p.pivot.map(f64::from), p.axis, sin, cos))
                })
                .collect(),
            None => Vec::new(),
        };
        (angle.is_some() || !parts.is_empty() || m.mirror != 0).then_some(Moved {
            angle,
            parts,
            mirror: m.mirror,
            size: [f64::from(w), f64::from(h)],
        })
    }

    fn apply(&self, p: [f32; 3]) -> [f32; 3] {
        let mut q = p.map(f64::from);
        if let Some((mid, axis, sin, cos)) = self.angle {
            q = turn_about(q, mid, axis, sin, cos);
        }
        // Its own part first, then each part it hangs from.
        for (pivot, axis, sin, cos) in &self.parts {
            q = turn_about(q, *pivot, *axis, *sin, *cos);
        }
        for k in 0..2 {
            if self.mirror >> k & 1 == 1 {
                q[k] = self.size[k] - q[k];
            }
        }
        q.map(|v| v as f32)
    }
}

/// The corners and faces of a shape ADR 0036 added, in its own box: a
/// sphere, a capsule, a cone with a flat top, a prism or a loft. Every face is
/// flat and convex, its corners counter-clockwise seen from outside.
#[inline(never)]
fn solid(s: &ShapeDef, unit: &mut Vec<[f32; 3]>, faces: &mut Vec<Vec<u32>>) {
    const N: u32 = ROUND_SIDES as u32;
    let more = s.more();
    // Round kinds: rings of N corners from the bottom up, each (height, how far out, 0 to 0.5).
    let mut rings: Vec<(f32, f64)> = Vec::new();
    // Each pole: one corner on the axis.
    let (mut low, mut high) = (false, false);
    match s.kind {
        ShapeKind::Sphere | ShapeKind::Capsule => {
            // A capsule's ends are half a sphere as high as it is narrow, at most half its height.
            let end = if s.kind == ShapeKind::Sphere {
                0.5
            } else {
                (f64::from(s.size[0].min(s.size[1])) / 2.0 / f64::from(s.size[2])).min(0.5)
            };
            let bands = if s.kind == ShapeKind::Sphere { N / 2 } else { N / 4 };
            let mut at = |deg: f64, from_top: bool| {
                let (sin, cos) = sin_cos_deg64(deg);
                let z = end * (1.0 - cos);
                rings.push((if from_top { 1.0 - z } else { z } as f32, 0.5 * sin));
            };
            if s.kind == ShapeKind::Sphere {
                for j in 1..bands {
                    at(180.0 * f64::from(j) / f64::from(bands), false);
                }
            } else {
                for j in 1..=bands {
                    at(90.0 * f64::from(j) / f64::from(bands), false);
                }
                // With ends of half its height the two equators are one ring.
                let upper = if end >= 0.5 { bands - 1 } else { bands };
                for j in (1..=upper).rev() {
                    at(90.0 * f64::from(j) / f64::from(bands), true);
                }
            }
            (low, high) = (true, true);
        }
        ShapeKind::Cone => {
            rings.push((0.0, 0.5));
            rings.push((1.0, 0.5 * f64::from(more.top)));
        }
        ShapeKind::Prism => {
            let o = &more.outline;
            let m = o.len() as u32;
            for y in [0.0, 1.0] {
                unit.extend(o.iter().map(|c| [c[0], y, c[1]]));
            }
            for k in 0..m {
                let next = (k + 1) % m;
                faces.push(vec![k, m + k, m + next, next]);
            }
            // The cap at -y as written, the one at +y the other way round.
            for (tri, back) in caps(o).into_iter().flat_map(|t| [(t.clone(), false), (t, true)]) {
                faces.push(if back { tri.iter().rev().map(|c| m + c).collect() } else { tri });
            }
            return;
        }
        _ => {
            // A loft: each section's corners at its x, then the quads between two
            // sections as two triangles each, then the two ends.
            let sections = &more.sections;
            let m = sections[0].1.len() as u32;
            for (x, ring) in sections {
                unit.extend(ring.iter().map(|c| [*x, c[0], c[1]]));
            }
            for a in 0..sections.len() as u32 - 1 {
                for k in 0..m {
                    let next = (k + 1) % m;
                    let (p, q, r, t) = (a * m + k, a * m + next, (a + 1) * m + next, (a + 1) * m + k);
                    faces.push(vec![p, q, r]);
                    faces.push(vec![p, r, t]);
                }
            }
            let last = (sections.len() as u32 - 1) * m;
            for tri in caps(&sections[0].1) {
                faces.push(tri.iter().rev().copied().collect());
                faces.push(tri.iter().map(|c| last + c).collect());
            }
            return;
        }
    }
    // Round kinds: the poles and rings as corners, then the bands between them.
    let first_ring = u32::from(low);
    if low {
        unit.push([0.5, 0.5, 0.0]);
    }
    for (z, r) in &rings {
        for i in 0..N {
            let (sin, cos) = sin_cos_deg64(f64::from(i) * 360.0 / f64::from(N));
            unit.push([(0.5 + r * cos) as f32, (0.5 + r * sin) as f32, *z]);
        }
    }
    let ring = |j: u32, i: u32| first_ring + j * N + i % N;
    let count = rings.len() as u32;
    for i in 0..N {
        if low {
            faces.push(vec![0, ring(0, i + 1), ring(0, i)]);
        }
        for j in 0..count - 1 {
            faces.push(vec![ring(j, i), ring(j, i + 1), ring(j + 1, i + 1), ring(j + 1, i)]);
        }
    }
    if high {
        let pole = unit.len() as u32;
        unit.push([0.5, 0.5, 1.0]);
        for i in 0..N {
            faces.push(vec![ring(count - 1, i), ring(count - 1, i + 1), pole]);
        }
    } else {
        // A flat top that looks up, and the base that looks down.
        faces.push((0..N).map(|i| ring(count - 1, i)).collect());
        faces.push((0..N).rev().map(|i| ring(0, i)).collect());
    }
}

/// An outline cut into convex faces: itself when it is convex, else
/// triangles cut off one corner at a time (each counter-clockwise, as the
/// outline is).
#[inline(never)]
fn caps(outline: &[[f32; 2]]) -> Vec<Vec<u32>> {
    let n = outline.len();
    let turn = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (f64::from(b[0]) - f64::from(a[0])) * (f64::from(c[1]) - f64::from(a[1]))
            - (f64::from(b[1]) - f64::from(a[1])) * (f64::from(c[0]) - f64::from(a[0]))
    };
    if (0..n).all(|k| turn(outline[k], outline[(k + 1) % n], outline[(k + 2) % n]) >= 0.0) {
        return vec![(0..n as u32).collect()];
    }
    let mut left: Vec<u32> = (0..n as u32).collect();
    let mut out = Vec::new();
    let p = |k: u32| outline[k as usize];
    while left.len() > 3 {
        let m = left.len();
        // The first corner that turns left with no other corner inside its triangle.
        let ear = (0..m).find(|&k| {
            let (a, b, c) = (left[(k + m - 1) % m], left[k], left[(k + 1) % m]);
            turn(p(a), p(b), p(c)) > 0.0
                && left.iter().all(|&d| {
                    d == a || d == b || d == c || {
                        let inside = turn(p(a), p(b), p(d)) >= 0.0
                            && turn(p(b), p(c), p(d)) >= 0.0
                            && turn(p(c), p(a), p(d)) >= 0.0;
                        !inside
                    }
                })
        });
        // An outline the loader passed is simple and has an ear; if rounding hides it, cut a corner.
        let k = ear.unwrap_or(0);
        out.push(vec![left[(k + m - 1) % m], left[k], left[(k + 1) % m]]);
        left.remove(k);
    }
    out.push(left);
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    use rwgpuengine_data::{PartLink, ShapeMore};

    /// A square section inset by `i` of its box, counter-clockwise in (y, z).
    fn ring(i: f32) -> Vec<[f32; 2]> {
        vec![[i, i], [1.0 - i, i], [1.0 - i, 1.0 - i], [i, 1.0 - i]]
    }

    fn with(more: ShapeMore) -> Option<Arc<ShapeMore>> {
        Some(Arc::new(more))
    }

    fn shape(kind: ShapeKind, at: [f32; 3], size: [f32; 3], turn: u8) -> ShapeDef {
        // A prism and a loft need their corners; every other kind is as plain as ADR 0029's.
        let more = match kind {
            ShapeKind::Prism => with(ShapeMore {
                outline: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.6], [0.5, 1.0], [0.0, 0.6]],
                ..ShapeMore::default()
            }),
            ShapeKind::Loft => with(ShapeMore {
                sections: vec![(0.0, ring(0.1)), (0.5, ring(0.0)), (1.0, ring(0.2))],
                ..ShapeMore::default()
            }),
            _ => None,
        };
        ShapeDef { kind, at, size, color: Rgba::rgb(200, 100, 50), turn, more, source: 0 }
    }

    /// Every edge walked once each way, and the solid's volume above 0: closed,
    /// with every face looking out. For solids that are not convex.
    fn closed_and_outward(b: &Baked, what: &str) {
        let mut edges: BTreeMap<(u32, u32), i32> = BTreeMap::new();
        let mut volume = 0.0;
        for f in &b.faces {
            let ids = &b.corners[f.corners.start as usize..f.corners.end as usize];
            for (i, a) in ids.iter().enumerate() {
                let z = ids[(i + 1) % ids.len()];
                *edges.entry((*a.min(&z), *a.max(&z))).or_insert(0) += if *a < z { 1 } else { -1 };
            }
            let p = |k: usize| b.points[ids[k] as usize].map(f64::from);
            for k in 1..ids.len() - 1 {
                let (a, c, d) = (p(0), p(k), p(k + 1));
                volume += a[0] * (c[1] * d[2] - c[2] * d[1]) - a[1] * (c[0] * d[2] - c[2] * d[0])
                    + a[2] * (c[0] * d[1] - c[1] * d[0]);
            }
        }
        assert!(edges.values().all(|n| *n == 0), "{what}: an edge is open");
        assert!(volume > 0.0, "{what}: its faces look inward ({volume})");
    }

    #[test]
    fn the_new_kinds_close_turned_reflected_and_posed() {
        let light = Light::DEFAULT;
        let arm = PartLink { name: "arm".into(), pivot: [1.0, 1.0, 1.5], axis: rwgpuengine_data::Axis::Y };
        let mut cases: Vec<(String, ShapeDef)> = Vec::new();
        for kind in ShapeKind::ALL {
            for (name, change) in [
                ("plain", ShapeMore::default()),
                ("at an angle", ShapeMore { angle: 30.0, axis: rwgpuengine_data::Axis::X, ..ShapeMore::default() }),
                ("reflected", ShapeMore { mirror: 1, ..ShapeMore::default() }),
                ("reflected twice", ShapeMore { mirror: 3, ..ShapeMore::default() }),
                ("in a part", ShapeMore { parts: vec![arm.clone()], ..ShapeMore::default() }),
            ] {
                let mut s = shape(kind, [0.5, 0.25, 0.5], [2.0, 1.5, 1.25], 1);
                let own = s.more().clone();
                s.more = with(ShapeMore { outline: own.outline, sections: own.sections, ..change });
                cases.push((format!("{kind:?} {name}"), s));
            }
        }
        // A cone with a flat top, and a prism with a notch (not convex).
        let mut cone = shape(ShapeKind::Cone, [0.0; 3], [1.0, 1.0, 2.0], 0);
        cone.more = with(ShapeMore { top: 0.4, ..ShapeMore::default() });
        cases.push(("a cone with a flat top".into(), cone.clone()));
        let mut notch = shape(ShapeKind::Prism, [0.0; 3], [3.0, 1.0, 2.0], 0);
        notch.more = with(ShapeMore {
            outline: vec![
                [0.0, 0.0],
                [1.0, 0.0],
                [1.0, 1.0],
                [0.6, 1.0],
                [0.6, 0.4],
                [0.3, 0.4],
                [0.3, 1.0],
                [0.0, 1.0],
            ],
            ..ShapeMore::default()
        });
        cases.push(("a prism with a notch".into(), notch.clone()));
        let pose = Pose(vec![("arm".into(), 45.0)]);
        for (what, s) in &cases {
            for posed in [None, Some(Arc::new(pose.clone()))] {
                let b = bake(&Model { pose: posed, ..model(vec![s.clone()], [3, 2], 0) }, &light);
                closed_and_outward(&b, what);
                for f in &b.faces {
                    let first = corners(&b, f).next().expect("a corner");
                    for p in corners(&b, f) {
                        let off: f64 = (0..3).map(|k| (p[k] as f64 - first[k] as f64) * f.normal[k]).sum();
                        assert!(off.abs() < 1e-5, "{what}: a face is not flat ({off})");
                    }
                }
            }
        }
        // A cone's flat top is level and as wide as `top` says.
        let b = bake(&model(vec![cone], [1, 1], 0), &light);
        let top: Vec<[f32; 3]> = b.points.iter().filter(|p| p[2] == 2.0).copied().collect();
        assert_eq!(top.len(), ROUND_SIDES);
        let widest = top.iter().map(|p| p[0]).fold(0.0, f32::max);
        assert!((widest - 0.7).abs() < 1e-6, "{widest}");
        assert!(b.faces.iter().filter(|f| f.level == Some(2.0)).count() == 1);
        // The notch is cut into triangles that do not cover it: nothing is drawn over it.
        let b = bake(&model(vec![notch], [3, 1], 0), &light);
        let front: Vec<&Face> = b.faces.iter().filter(|f| f.normal == [0.0, -1.0, 0.0]).collect();
        let area: f64 = front
            .iter()
            .map(|f| {
                let c: Vec<[f32; 3]> = corners(&b, f).collect();
                (1..c.len() - 1)
                    .map(|k| {
                        let (a, p, q) = (c[0], c[k], c[k + 1]);
                        ((p[0] - a[0]) as f64 * (q[2] - a[2]) as f64 - (q[0] - a[0]) as f64 * (p[2] - a[2]) as f64)
                            / 2.0
                    })
                    .sum::<f64>()
            })
            .sum();
        assert!((area - (6.0 - 0.9 * 1.2)).abs() < 1e-5, "{area}");
    }

    #[test]
    fn a_pose_turns_a_part_about_its_pivot_and_the_parts_below_with_it() {
        let light = Light::DEFAULT;
        let hip = PartLink { name: "leg".into(), pivot: [0.5, 0.5, 2.0], axis: rwgpuengine_data::Axis::Y };
        let knee = PartLink { name: "shin".into(), pivot: [0.5, 0.5, 1.0], axis: rwgpuengine_data::Axis::Y };
        let mut shin = shape(ShapeKind::Box, [0.4, 0.4, 0.0], [0.2, 0.2, 1.0], 0);
        shin.more = with(ShapeMore { parts: vec![knee, hip], ..ShapeMore::default() });
        let lowest = |pose: &[(&str, f64)]| {
            let pose = Pose(pose.iter().map(|(n, d)| (n.to_string(), *d)).collect());
            let b = bake(&Model { pose: Some(Arc::new(pose)), ..model(vec![shin.clone()], [1, 1], 0) }, &light);
            let low = b.points.iter().map(|p| p[2]).fold(f32::INFINITY, f32::min);
            let x = b.points.iter().filter(|p| p[2] == low).map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
            (low, x)
        };
        // At rest the foot is on the ground; a quarter turn of the hip lifts the whole leg
        // level with the hip, toward -x (about y, from +z toward +x).
        assert_eq!(lowest(&[]).0, 0.0);
        let (z, x) = lowest(&[("leg", 90.0)]);
        assert!((z - 1.9).abs() < 1e-5 && x < -0.4, "{z} {x}");
        // The knee alone turns only the shin, about the knee.
        let (z, _) = lowest(&[("shin", 90.0)]);
        assert!((z - 0.9).abs() < 1e-5, "{z}");
        // A pose that names no part of the model changes nothing, to the bit.
        let rest = bake(&model(vec![shin.clone()], [1, 1], 0), &light);
        let other = Model { pose: Some(Arc::new(Pose(vec![("arm".into(), 30.0)]))), ..model(vec![shin], [1, 1], 0) };
        assert_eq!(bake(&other, &light), rest);
    }

    fn model(shapes: Vec<ShapeDef>, footprint: [i32; 2], turn: u8) -> Model {
        Model { shapes: shapes.into(), footprint, turn, heading: None, pose: None, skin_cell: 0.0 }
    }

    fn corners<'a>(b: &'a Baked, f: &Face) -> impl Iterator<Item = [f32; 3]> + 'a {
        b.corners[f.corners.start as usize..f.corners.end as usize].iter().map(|c| b.points[*c as usize])
    }

    #[test]
    fn every_shape_is_closed_and_its_faces_look_outward() {
        for kind in ShapeKind::ALL {
            for own in 0..4 {
                for turn in 0..4 {
                    // A box of its own in a footprint of 3 by 2 cells (2 by 3 when turned).
                    let footprint = if turn % 2 == 0 { [3, 2] } else { [2, 3] };
                    let s = shape(kind, [0.5, 0.25, 0.5], [2.0, 1.5, 1.25], own);
                    let b = bake(&model(vec![s.clone()], footprint, turn), &Light::DEFAULT);
                    let what = format!("{kind:?} turned {own}, model turned {turn}");
                    // Every edge is walked once each way: the solid has no hole.
                    let mut edges: BTreeMap<(u32, u32), i32> = BTreeMap::new();
                    let middle: [f64; 3] = {
                        let n = b.points.len() as f64;
                        std::array::from_fn(|k| b.points.iter().map(|p| p[k] as f64).sum::<f64>() / n)
                    };
                    for f in &b.faces {
                        let ids = &b.corners[f.corners.start as usize..f.corners.end as usize];
                        assert!(ids.len() >= 3, "{what}");
                        for (i, a) in ids.iter().enumerate() {
                            let z = ids[(i + 1) % ids.len()];
                            *edges.entry((*a.min(&z), *a.max(&z))).or_insert(0) += if *a < z { 1 } else { -1 };
                        }
                        // The normal has length 1 and points away from the middle of the solid.
                        let length: f64 = f.normal.iter().map(|v| v * v).sum::<f64>().sqrt();
                        assert!((length - 1.0).abs() < 1e-12, "{what}: {:?}", f.normal);
                        for p in corners(&b, f) {
                            let out: f64 = (0..3).map(|k| (p[k] as f64 - middle[k]) * f.normal[k]).sum();
                            assert!(out > 0.0, "{what}: a face looks inward");
                        }
                        // Every corner of a face is in the face's plane.
                        let first = corners(&b, f).next().expect("a corner");
                        for p in corners(&b, f) {
                            let off: f64 = (0..3).map(|k| (p[k] as f64 - first[k] as f64) * f.normal[k]).sum();
                            assert!(off.abs() < 1e-6, "{what}: a face is not flat ({off})");
                        }
                        // A level face is exactly level, at the height it says.
                        if let Some(h) = f.level {
                            assert!(f.normal[0] == 0.0 && f.normal[1] == 0.0 && f.normal[2].abs() == 1.0, "{what}");
                            assert!(corners(&b, f).all(|p| p[2] == h), "{what}");
                        } else {
                            assert!(f.normal[2].abs() < 1.0, "{what}: a level face is not marked");
                        }
                    }
                    assert!(edges.values().all(|n| *n == 0), "{what}: an edge is open");
                    // It stays in its footprint, and in its box's height.
                    for p in &b.points {
                        assert!((0.0..=footprint[0] as f32).contains(&p[0]), "{what}: {p:?}");
                        assert!((0.0..=footprint[1] as f32).contains(&p[1]), "{what}: {p:?}");
                        assert!((0.5..=1.75).contains(&p[2]), "{what}: {p:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_free_thing_at_a_right_angle_is_the_thing_on_cells_at_that_quarter_turn() {
        // Heading and `turn` both go from +x toward +y (ADR 0035): heading 90 k
        // is k quarter turns, its square's middle on the footprint's middle.
        for kind in ShapeKind::ALL {
            for own in 0..4 {
                let s = shape(kind, [0.5, 0.25, 0.5], [2.0, 1.5, 1.25], own);
                for turn in 0..4u8 {
                    let covered = if turn % 2 == 0 { [3, 2] } else { [2, 3] };
                    let on_cells = bake(&model(vec![s.clone()], covered, turn), &Light::DEFAULT);
                    let free = Model { heading: Some(f64::from(turn) * 90.0), ..model(vec![s.clone()], [3, 2], 0) };
                    let half = free_half([3, 2]);
                    let off = [half - f64::from(covered[0]) / 2.0, half - f64::from(covered[1]) / 2.0];
                    let free = bake(&free, &Light::DEFAULT);
                    let what = format!("{kind:?} turned {own}, at {turn} quarter turns");
                    assert_eq!(
                        (free.points.len(), free.corners, free.faces.len()),
                        (on_cells.points.len(), on_cells.corners.clone(), on_cells.faces.len()),
                        "{what}"
                    );
                    for (p, q) in free.points.iter().zip(&on_cells.points) {
                        let moved = [f64::from(p[0]) - off[0], f64::from(p[1]) - off[1], f64::from(p[2])];
                        assert!(
                            moved.iter().zip(q).all(|(a, b)| (a - f64::from(*b)).abs() < 1e-5),
                            "{what}: {moved:?} {q:?}"
                        );
                    }
                    for (f, g) in free.faces.iter().zip(&on_cells.faces) {
                        let (a, b) = ([f.color.r, f.color.g, f.color.b], [g.color.r, g.color.g, g.color.b]);
                        assert!(a.iter().zip(&b).all(|(x, y)| x.abs_diff(*y) <= 1), "{what}: {a:?} {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_box_has_the_faces_and_colors_of_a_block() {
        let light = Light::DEFAULT;
        let s = shape(ShapeKind::Box, [0.25, 0.5, 0.0], [1.5, 1.0, 2.0], 0);
        let b = bake(&model(vec![s.clone()], [2, 2], 0), &light);
        assert_eq!((b.faces.len(), b.points.len(), b.solids.len()), (6, 8, 1));
        for (f, (normal, _)) in b.faces.iter().zip(crate::reference::BOX_FACES) {
            assert_eq!(f.normal, normal.map(f64::from));
            assert_eq!(f.color, shade(s.color, light.shade(normal)));
            assert_eq!(f.level.is_some(), normal[2] != 0.0);
        }
        assert_eq!(b.faces[4].level, Some(2.0));
        assert_eq!(b.faces[5].level, Some(0.0));
    }

    #[test]
    fn turns_put_ridges_and_slopes_where_the_format_says() {
        let light = Light::DEFAULT;
        // The highest points of a shape of 2 by 1 cells, 1 high.
        let top = |kind: ShapeKind, own: u8| {
            let b = bake(&model(vec![shape(kind, [0.0; 3], [2.0, 1.0, 1.0], own)], [2, 1], 0), &light);
            let mut high: Vec<[f32; 2]> = b.points.iter().filter(|p| p[2] == 1.0).map(|p| [p[0], p[1]]).collect();
            high.sort_by(|a, b| a.partial_cmp(b).expect("numbers"));
            high
        };
        // A roof's ridge runs along x, and along y after a quarter turn.
        assert_eq!(top(ShapeKind::Roof, 0), [[0.0, 0.5], [2.0, 0.5]]);
        assert_eq!(top(ShapeKind::Roof, 1), [[1.0, 0.0], [1.0, 1.0]]);
        assert_eq!(top(ShapeKind::Roof, 2), top(ShapeKind::Roof, 0));
        // A wedge rises toward +x, then +y, -x and -y.
        assert_eq!(top(ShapeKind::Wedge, 0), [[2.0, 0.0], [2.0, 1.0]]);
        assert_eq!(top(ShapeKind::Wedge, 1), [[0.0, 1.0], [2.0, 1.0]]);
        assert_eq!(top(ShapeKind::Wedge, 2), [[0.0, 0.0], [0.0, 1.0]]);
        assert_eq!(top(ShapeKind::Wedge, 3), [[0.0, 0.0], [2.0, 0.0]]);

        // The whole model turns about the middle of its footprint, from +x toward +y: a
        // tower in the +x, low-y corner of a 3 by 2 footprint goes round its four corners.
        let tower = shape(ShapeKind::Box, [2.0, 0.0, 0.0], [1.0, 1.0, 3.0], 0);
        let corner = |turn: u8, footprint: [i32; 2]| {
            let b = bake(&model(vec![tower.clone()], footprint, turn), &light);
            let lo = |k: usize| b.points.iter().map(|p| p[k]).fold(f32::INFINITY, f32::min);
            [lo(0), lo(1)]
        };
        assert_eq!(corner(0, [3, 2]), [2.0, 0.0]);
        assert_eq!(corner(1, [2, 3]), [1.0, 2.0]);
        assert_eq!(corner(2, [3, 2]), [0.0, 1.0]);
        assert_eq!(corner(3, [2, 3]), [0.0, 0.0]);
    }

    #[test]
    fn a_face_is_lit_by_its_own_normal_and_its_tone_is_pinned() {
        let light = Light::DEFAULT;
        let white = |kind: ShapeKind, size: [f32; 3], own: u8| {
            let s = ShapeDef { kind, at: [0.0; 3], size, color: Rgba::WHITE, turn: own, more: None, source: 0 };
            bake(&model(vec![s.clone()], [2, 2], 0), &light)
        };
        // A roof 2 wide and 1 high has slopes at 45 degrees. The one that looks toward +y
        // (the lit side) is as bright as a top, the other is between a top and a -y side.
        let roof = white(ShapeKind::Roof, [2.0, 2.0, 1.0], 0);
        let tones: Vec<u8> = roof.faces.iter().map(|f| f.color.r).collect();
        assert_eq!(tones, [183, 255, 128, 166, 38], "-y slope, +y slope, -x gable, +x gable, bottom");
        // Turned a quarter, its slopes look toward +x and -x.
        let tones: Vec<u8> = white(ShapeKind::Roof, [2.0, 2.0, 1.0], 1).faces.iter().map(|f| f.color.r).collect();
        assert_eq!(tones, [237, 210, 89, 204, 38], "+x slope, -x slope, -y gable, +y gable, bottom");
        // A steeper roof is darker on its far side, a flatter one lighter: the tone follows the slope.
        let far = |height: f32| white(ShapeKind::Roof, [2.0, 2.0, height], 0).faces[0].color.r;
        assert!(far(2.0) < far(1.0) && far(1.0) < far(0.5), "{} {} {}", far(2.0), far(1.0), far(0.5));
        // A cylinder's sides go round from the tone of a +x side through +y, -x and -y.
        let side = |i: usize| white(ShapeKind::Cylinder, [1.0, 1.0, 1.0], 0).faces[i].color.r;
        let n = ROUND_SIDES;
        assert!(side(n / 4 - 1) > side(0) && side(n / 2) < side(0) && side(3 * n / 4) < side(n / 2));
        assert_eq!((side(n), side(n + 1)), (255, 38), "its top and its bottom");
        // The same list gives the same faces, to the bit.
        assert_eq!(white(ShapeKind::Cone, [1.0, 1.0, 2.0], 0), white(ShapeKind::Cone, [1.0, 1.0, 2.0], 3));
    }
}
