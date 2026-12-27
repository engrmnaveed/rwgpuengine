//! From a render list to the bytes the GPU reads. No GPU is needed here.
//!
//! Everything that decides *where* something is drawn to the pixel, or in
//! which order, comes from the reference renderer's own code: the
//! [`Projector`], a card's place and shapes, the far-to-near order of
//! see-through things, a face's color under the light. The GPU projects the
//! corners of boxes and fills pixels.

use std::ops::Range;
use std::sync::OnceLock;

use rwgpuengine_core::color::Rgba;
use rwgpuengine_render::camera::to_fixed;
use rwgpuengine_render::font::lit;
use rwgpuengine_render::reference::{BOX_FACES, card_shapes, middle_depth, shade};
use rwgpuengine_render::{Instance, Light, Mesh, Model, Projector, Rect, RenderList, Shape, bake};

use crate::{FaceColor, Options, Origin};

/// Bytes of one instance: position, size, two colors, the rank.
pub(crate) const INSTANCE_BYTES: usize = 36;
/// Bytes of one flat shape.
pub(crate) const SHAPE_BYTES: usize = 88;
pub(crate) const GLOBALS_BYTES: usize = 1744;

/// The iso view's depth scale (`held` in the shader): 60 halvings from the
/// nearest depth to the middle of the range and 60 more to the farthest.
const ISO_DEPTH_SCALE: f32 = 60.0;

/// Bytes of one instance's corner columns (the iso view).
pub(crate) const COLUMNS_BYTES: usize = 16;

/// Bytes of one corner of a model's mesh: where it is from the instance
/// (three floats), its face's color under the light, and four bytes: the
/// rank of a level face, then the corner's column, low and high. Then what
/// the look needs of its face (ADR 0037): its outward normal (three floats),
/// its shape's color before light, and four bytes: its texture, whether it
/// is glass, and its glow in thousandths (low and high byte).
pub(crate) const MODEL_VERTEX_BYTES: usize = 40;
/// Bytes of one instance of a model: where it stands, and where its corner
/// columns begin among all of them.
pub(crate) const MODEL_INSTANCE_BYTES: usize = 16;

/// Shader flags (`shader.wgsl`).
const SHADE_IN_SHADER: u32 = 1;
const CARD_ONE_DEPTH: u32 = 4;
const ISO_COLUMNS: u32 = 8;

/// The highest rank a level face can have: what lies in one plane is told
/// apart by a few steps of depth, and a card that lies there is above them.
const MAX_RANK: u8 = 6;

fn f32s(out: &mut Vec<u8>, v: &[f32]) {
    for f in v {
        out.extend_from_slice(&f.to_le_bytes());
    }
}

fn i32s(out: &mut Vec<u8>, v: &[i32]) {
    for i in v {
        out.extend_from_slice(&i.to_le_bytes());
    }
}

fn rgba(out: &mut Vec<u8>, c: Rgba) {
    out.extend_from_slice(&[c.r, c.g, c.b, c.a]);
}

/// The corners of the unit box, face by face, two triangles each: x, y, z
/// and the face. `faces` picks from the reference's own table.
pub(crate) fn mesh(faces: Range<usize>) -> Vec<u8> {
    let mut out = Vec::new();
    for (face, (_, quad)) in BOX_FACES.iter().enumerate().take(faces.end).skip(faces.start) {
        for k in [0, 1, 2, 0, 2, 3] {
            let i = quad[k] as u8;
            out.extend_from_slice(&[i & 1, (i >> 1) & 1, (i >> 2) & 1, face as u8]);
        }
    }
    out
}

/// The solid instances of a list, ready to upload. They do not depend on
/// the camera.
#[derive(Debug, Default)]
pub(crate) struct Instances {
    pub bytes: Vec<u8>,
    /// Opaque flat rectangles, then opaque boxes, each in list order.
    pub flats: Range<u32>,
    pub boxes: Range<u32>,
    /// Opaque boxes that cast shadows, excluding distant city buildings (ADR 0051).
    pub shadow_boxes: Vec<Range<u32>>,
    /// See-through instances: (index in the list, index in `bytes`).
    pub glass: Vec<(usize, u32)>,
    /// The index in the list of each instance in `bytes`, in that order.
    pub order: Vec<u32>,
}

pub(crate) fn see_through(i: &Instance) -> bool {
    i.color.a < 255 || i.top.a < 255
}

pub(crate) fn instances(list: &[Instance]) -> Instances {
    let mut out = Instances::default();
    let push = |bytes: &mut Vec<u8>, i: &Instance| {
        f32s(bytes, &i.pos);
        f32s(bytes, &i.size);
        rgba(bytes, i.color);
        rgba(bytes, i.top);
        bytes.extend_from_slice(&[i.layer.saturating_add(1).min(MAX_RANK), i.texture, 0, 0]);
    };
    let drawn = |(_, i): &(usize, &Instance)| i.enabled;
    let mut n = 0;
    for (k, i) in list.iter().enumerate().filter(drawn).filter(|(_, i)| !see_through(i) && i.mesh == Mesh::Flat) {
        push(&mut out.bytes, i);
        out.order.push(k as u32);
        n += 1;
    }
    out.flats = 0..n;
    for (k, i) in list.iter().enumerate().filter(drawn).filter(|(_, i)| !see_through(i) && i.mesh == Mesh::Box) {
        push(&mut out.bytes, i);
        out.order.push(k as u32);
        n += 1;
    }
    out.boxes = out.flats.end..n;
    for i in out.boxes.clone() {
        if !list[out.order[i as usize] as usize].far_building() {
            match out.shadow_boxes.last_mut() {
                Some(run) if run.end == i => run.end += 1,
                _ => out.shadow_boxes.push(i..i + 1),
            }
        }
    }
    for (k, i) in list.iter().enumerate().filter(|(_, i)| i.enabled && see_through(i)) {
        push(&mut out.bytes, i);
        out.order.push(k as u32);
        out.glass.push((k, n));
        n += 1;
    }
    out
}

/// The iso view: the pixel column of each instance's four corners (x, y), in
/// the order of the instance buffer, as whole sub-pixel steps.
///
/// A box's upright edges are exactly upright in this view: one column from
/// top to bottom. The reference snaps that column to 1/256 of a pixel from a
/// double-precision sum. The GPU's single-precision sum can land one step
/// beside it, and where one of the two steps is a pixel center, a whole edge
/// is then drawn one pixel off. So these four numbers come from the
/// reference's own arithmetic.
pub(crate) fn columns(list: &[Instance], solid: &Instances, proj: &Projector) -> Vec<u8> {
    let row = proj.rows()[0];
    let mut out = Vec::with_capacity(solid.order.len() * COLUMNS_BYTES);
    for k in &solid.order {
        let inst = &list[*k as usize];
        let (p, s) = (inst.pos.map(f64::from), inst.size.map(f64::from));
        for corner in 0..4 {
            let x = p[0] + if corner & 1 != 0 { s[0] } else { 0.0 };
            let y = p[1] + if corner & 2 != 0 { s[1] } else { 0.0 };
            // The projector's own sum for a point's x (`Projector::hom`); in this view w is 1.
            let px = row[0] * x + row[1] * y + row[2] * p[2] + row[3];
            let fixed = to_fixed(px).clamp(-(1 << 23), 1 << 23) as i32;
            out.extend_from_slice(&fixed.to_le_bytes());
        }
    }
    out
}

/// One model as a mesh: its vertices in [`Models::vertices`], level faces and
/// the others apart (they are drawn by different rules), and where its
/// corners stand.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct ModelMesh {
    pub levels: Range<u32>,
    pub sides: Range<u32>,
    /// The x and y of each upright line a corner of the model is on, from
    /// the instance's place: a corner's column is its place here.
    pub columns: Vec<[f32; 2]>,
    /// XY bounds of the actual baked vertices, including free headings
    /// and any shapes that extend past their nominal footprint.
    bounds: [[f32; 2]; 2],
    /// True when baked with per-vertex skin codes (drawn by `vs_model_skinned`).
    pub skinned: bool,
}

/// The models of a list as meshes, ready to upload. They do not depend on
/// the camera, nor on where their instances are.
#[derive(Debug, Default)]
pub(crate) struct Models {
    pub vertices: Vec<u8>,
    pub meshes: Vec<ModelMesh>,
    /// The faces as the reference baked them: the look asks them what casts
    /// a shadow and what glows.
    pub baked: Vec<rwgpuengine_render::Baked>,
}

/// The faces the reference renderer bakes for each model ([`bake`]: corners,
/// and each face's color under the light), as triangles. A face is a fan
/// from its first corner, as the reference cuts it.
pub(crate) fn models(list: &[Model], light: &Light) -> Models {
    let mut out = Models::default();
    for model in list {
        let baked = bake(model, light);
        // The shape of each face, for the look: a solid's faces are its shape's.
        let mut shape_of = vec![0usize; baked.faces.len()];
        for (k, solid) in baked.solids.iter().enumerate() {
            shape_of[solid.faces.start as usize..solid.faces.end as usize].fill(k);
        }
        let skinned = model.skin_cell > 0.0 && !baked.skin.is_empty();
        let mut mesh = ModelMesh { skinned, ..ModelMesh::default() };
        let column: Vec<u16> = if skinned {
            Vec::new()
        } else {
            baked
                .points
                .iter()
                .map(|p| {
                    let at = [p[0], p[1]];
                    let found = mesh.columns.iter().position(|c| c.map(f32::to_bits) == at.map(f32::to_bits));
                    found.unwrap_or_else(|| {
                        mesh.columns.push(at);
                        mesh.columns.len() - 1
                    }) as u16
                })
                .collect()
        };
        if skinned {
            let start = (out.vertices.len() / MODEL_VERTEX_BYTES) as u32;
            for (f, face) in baked.faces.iter().enumerate() {
                let corners = &baked.corners[face.corners.start as usize..face.corners.end as usize];
                let shape = &model.shapes[shape_of[f].min(model.shapes.len() - 1)];
                let more = shape.more();
                for k in 1..corners.len() - 1 {
                    for corner in [corners[0], corners[k], corners[k + 1]] {
                        f32s(&mut out.vertices, &baked.points[corner as usize]);
                        rgba(&mut out.vertices, face.color);
                        // Skinned vertices carry `(b0, b1, w1_lo, w1_hi)` in `extra`.
                        out.vertices.extend_from_slice(&baked.skin[corner as usize].to_le_bytes());
                        f32s(&mut out.vertices, &face.normal.map(|v| v as f32));
                        rgba(&mut out.vertices, shape.color);
                        let [low, high] = glow_milli(more.glow).to_le_bytes();
                        out.vertices.extend_from_slice(&[more.texture, u8::from(more.glass), low, high]);
                    }
                }
            }
            mesh.sides = start..(out.vertices.len() / MODEL_VERTEX_BYTES) as u32;
        } else {
            for level in [true, false] {
                let start = (out.vertices.len() / MODEL_VERTEX_BYTES) as u32;
                for (f, face) in baked.faces.iter().enumerate().filter(|(_, f)| f.level.is_some() == level) {
                    let corners = &baked.corners[face.corners.start as usize..face.corners.end as usize];
                    let shape = &model.shapes[shape_of[f].min(model.shapes.len() - 1)];
                    let more = shape.more();
                    for k in 1..corners.len() - 1 {
                        for corner in [corners[0], corners[k], corners[k + 1]] {
                            f32s(&mut out.vertices, &baked.points[corner as usize]);
                            rgba(&mut out.vertices, face.color);
                            let [low, high] = column[corner as usize].to_le_bytes();
                            // A model's level faces have the rank of a box's top.
                            out.vertices.extend_from_slice(&[u8::from(level), low, high, 0]);
                            f32s(&mut out.vertices, &face.normal.map(|v| v as f32));
                            rgba(&mut out.vertices, shape.color);
                            let [low, high] = glow_milli(more.glow).to_le_bytes();
                            out.vertices.extend_from_slice(&[more.texture, u8::from(more.glass), low, high]);
                        }
                    }
                }
                let range = start..(out.vertices.len() / MODEL_VERTEX_BYTES) as u32;
                if level {
                    mesh.levels = range;
                } else {
                    mesh.sides = range;
                }
            }
        }
        for &[x, y] in &mesh.columns {
            for (axis, v) in [x, y].into_iter().enumerate() {
                mesh.bounds[0][axis] = mesh.bounds[0][axis].min(v);
                mesh.bounds[1][axis] = mesh.bounds[1][axis].max(v);
            }
        }
        out.meshes.push(mesh);
        out.baked.push(baked);
    }
    out
}

/// One streamed district chunk packed into `MODEL_VERTEX_BYTES` triangles,
/// level faces first and the rest after.
pub(crate) struct PackedChunk {
    pub vertices: Vec<u8>,
    pub levels: Range<u32>,
    pub sides: Range<u32>,
}

/// Pack a [`ChunkMesh`](rwgpuengine_render::ChunkMesh) for the GPU's model
/// pipelines (same vertex format and face fan cut as models).
pub(crate) fn chunk(mesh: &rwgpuengine_render::ChunkMesh) -> PackedChunk {
    let mut vertices = Vec::with_capacity(mesh.faces.len() * 6 * MODEL_VERTEX_BYTES);
    let mut levels = 0..0;
    let mut sides = 0..0;
    for level in [true, false] {
        let start = (vertices.len() / MODEL_VERTEX_BYTES) as u32;
        for face in mesh.faces.iter().filter(|f| f.level.is_some() == level) {
            let glow = glow_milli(face.glow).to_le_bytes();
            let push_v = |out: &mut Vec<u8>, c: u32| {
                f32s(out, &mesh.points[c as usize]);
                rgba(out, face.shaded);
                out.extend_from_slice(&[if level { face.rank } else { 0 }, 0, 0, 0]);
                f32s(out, &face.normal);
                rgba(out, face.color);
                out.extend_from_slice(&[face.texture, u8::from(face.glass), glow[0], glow[1]]);
            };
            push_v(&mut vertices, face.corners[0]);
            push_v(&mut vertices, face.corners[1]);
            push_v(&mut vertices, face.corners[2]);
            if face.corners[3] != u32::MAX {
                push_v(&mut vertices, face.corners[0]);
                push_v(&mut vertices, face.corners[2]);
                push_v(&mut vertices, face.corners[3]);
            }
        }
        let range = start..(vertices.len() / MODEL_VERTEX_BYTES) as u32;
        if level {
            levels = range;
        } else {
            sides = range;
        }
    }
    PackedChunk { vertices, levels, sides }
}

/// Instances in draw order. A model can recur across ordered batches
/// when drawing it earlier would reverse a depth tie.
#[derive(Debug, Default)]
pub(crate) struct ModelInstances {
    pub bytes: Vec<u8>,
    /// Each unskinned model that has instances, with their places in `bytes`.
    pub runs: Vec<(u32, Range<u32>)>,
    /// Each skinned model that has instances, with their places in `bytes`.
    pub skinned_runs: Vec<(u32, Range<u32>)>,
    /// The index in the list of each instance in `bytes`, in that order.
    pub order: Vec<u32>,
    /// Corner columns of all unskinned instances together.
    pub columns: u32,
}

// Equal-height, equal-rank faces belong to the first instance in the
// reference list. Order overlapping models by (batch, model, list index).
// A bucket remembers the last (batch, model) that touched it. Choose the
// earliest batch that keeps every such key nondecreasing. Reusing buckets
// across the world can only add ordering constraints, never lose a tie.
struct ModelOrder {
    cells: Vec<(u32, u32)>,
    floor: u32,
    highest: u32,
}

impl ModelOrder {
    const SIDE: usize = 64;

    fn batch(&mut self, mesh: &ModelMesh, pos: [f32; 3], model: u32) -> u32 {
        let [[x0, y0], [x1, y1]] = mesh.bounds.map(|[x, y]| [(pos[0] + x).floor() as i32, (pos[1] + y).floor() as i32]);
        // Large models are barriers. Never walk a map-sized rectangle.
        if x1.abs_diff(x0) >= 8 || y1.abs_diff(y0) >= 8 {
            self.highest += 1;
            self.floor = self.highest + 1;
            return self.highest;
        }
        let bins = || {
            (y0..=y1)
                .flat_map(|y| (x0..=x1).map(move |x| (y as usize % Self::SIDE) * Self::SIDE + x as usize % Self::SIDE))
        };
        let mut batch = self.floor;
        for i in bins() {
            let (previous, other) = self.cells[i];
            batch = batch.max(previous + u32::from(other > model));
        }
        for i in bins() {
            self.cells[i] = (batch, model);
        }
        self.highest = self.highest.max(batch);
        batch
    }
}

pub(crate) fn model_instances(list: &[Instance], models: &Models) -> ModelInstances {
    let mut out = ModelInstances::default();
    let mut order = ModelOrder {
        cells: vec![(0, 0); if models.meshes.len() > 1 { ModelOrder::SIDE.pow(2) } else { 0 }],
        floor: 0,
        highest: 0,
    };
    let mut found: Vec<_> = list
        .iter()
        .enumerate()
        .filter_map(|(k, i)| match i.mesh {
            Mesh::Model(m) if i.enabled => {
                let skinned = i.skin_base != u32::MAX && models.meshes[m as usize].skinned;
                let batch = if skinned || order.cells.is_empty() {
                    0
                } else {
                    order.batch(&models.meshes[m as usize], i.pos, m)
                };
                Some((skinned, batch, m, k as u32))
            }
            _ => None,
        })
        .collect();
    found.sort_unstable();
    for (n, (skinned, _, model, k)) in found.into_iter().enumerate() {
        let inst = &list[k as usize];
        f32s(&mut out.bytes, &inst.pos);
        if skinned {
            out.bytes.extend_from_slice(&inst.skin_base.to_le_bytes());
        } else {
            out.bytes.extend_from_slice(&out.columns.to_le_bytes());
            out.columns += models.meshes[model as usize].columns.len() as u32;
        }
        out.order.push(k);
        let target = if skinned { &mut out.skinned_runs } else { &mut out.runs };
        match target.last_mut() {
            Some((last, run)) if *last == model => run.end += 1,
            _ => target.push((model, n as u32..n as u32 + 1)),
        }
    }
    out
}

/// Pack flat per-instance skin bone transforms (3 `vec4<f32>` = 48 bytes per bone)
/// for GPU storage buffers. Writes one identity bone when empty.
pub(crate) fn skin_bones(bones: &[rwgpuengine_render::skin::BoneMat]) -> Vec<u8> {
    if bones.is_empty() {
        let mut out = Vec::with_capacity(48);
        for row in &rwgpuengine_render::skin::BoneMat::IDENTITY.rows {
            f32s(&mut out, row);
        }
        return out;
    }
    let mut out = Vec::with_capacity(bones.len() * 48);
    for b in bones {
        for row in &b.rows {
            f32s(&mut out, row);
        }
    }
    out
}

/// The iso view: the pixel column of every corner of every instance of a
/// model, as whole sub-pixel steps, in the order of [`ModelInstances`] and
/// of each model's columns. From the reference's own projection of the same
/// point, for the reason [`columns`] gives: a model has upright edges too,
/// and its corners must meet a neighbor's in the same column.
pub(crate) fn model_columns(list: &[Instance], inst: &ModelInstances, models: &Models, proj: &Projector) -> Vec<u8> {
    let mut out = Vec::with_capacity(inst.columns as usize * 4);
    for k in &inst.order {
        let i = &list[*k as usize];
        let Mesh::Model(model) = i.mesh else { continue };
        let base = i.pos.map(f64::from);
        for c in &models.meshes[model as usize].columns {
            // A point's column does not depend on its height in this view.
            let h = proj.hom([base[0] + c[0] as f64, base[1] + c[1] as f64, base[2]], 0);
            let fixed = to_fixed(h[0] / h[3]).clamp(-(1 << 23), 1 << 23) as i32;
            out.extend_from_slice(&fixed.to_le_bytes());
        }
    }
    out
}

/// The camera's numbers for one frame.
pub(crate) struct View {
    pub proj: Projector,
    /// The farthest depth that is drawn; the nearest is −1.
    far: f64,
}

impl View {
    pub fn new(list: &RenderList) -> View {
        let proj = Projector::new(&list.view, &list.camera);
        View { far: proj.far_depth(), proj }
    }

    /// Does every line of sight run the same way (the iso view)?
    pub fn iso(&self) -> bool {
        let w = self.proj.rows()[3];
        w[0] == 0.0 && w[1] == 0.0 && w[2] == 0.0
    }
}

/// The uniform block (`Globals` in the shader).
pub(crate) fn globals(list: &RenderList, view: &View, options: &Options) -> Vec<u8> {
    let m = view.proj.rows();
    let (w, h) = (list.view.width as f64, list.view.height as f64);
    let f = view.far;
    // Pixel space (x, y, depth, w) to clip space: x and y to −1..1 with y up,
    // depth to 1 (nearest) .. 0 (farthest), all still times w.
    let mut rows = [[0.0f64; 4]; 4];
    for j in 0..4 {
        rows[0][j] = 2.0 / w * m[0][j] - m[3][j];
        rows[1][j] = m[3][j] - 2.0 / h * m[1][j];
        rows[2][j] = (f * m[3][j] - m[2][j]) / (f + 1.0);
        rows[3][j] = m[3][j];
    }
    // Positions are taken from the camera's center, where the picture needs
    // its precision.
    let origin = match options.origin {
        Origin::Camera => [list.camera.center[0], list.camera.center[1], 0.0],
        Origin::World => [0.0; 3],
    };
    for row in &mut rows {
        row[3] += row[0] * origin[0] as f64 + row[1] * origin[1] as f64 + row[2] * origin[2] as f64;
    }
    let mut out = Vec::with_capacity(GLOBALS_BYTES);
    for j in 0..4 {
        f32s(&mut out, &[rows[0][j] as f32, rows[1][j] as f32, rows[2][j] as f32, rows[3][j] as f32]);
    }
    f32s(&mut out, &[origin[0], origin[1], origin[2], 0.0]);

    // The depth of a level plane over the screen: the reference's own equation.
    let p = view.proj.level_planes();
    f32s(&mut out, &[(p.a[0] / p.beta) as f32, (p.a[1] / p.beta) as f32, (p.a[2] / p.beta) as f32, 0.0]);
    f32s(&mut out, &[(p.b[0] / p.beta) as f32, (p.b[1] / p.beta) as f32, (p.b[2] / p.beta) as f32, 0.0]);
    let scale = if view.iso() && options.iso_depth == crate::IsoDepth::Exponent { ISO_DEPTH_SCALE } else { 0.0 };
    f32s(&mut out, &[(p.alpha / p.beta) as f32, scale, f as f32, (1.0 / (f + 1.0)) as f32]);
    f32s(&mut out, &[(2.0 / w) as f32, (2.0 / h) as f32, w as f32, h as f32]);
    // The reference's depth of a point taken from the origin (used in the iso view).
    let z = m[2];
    let at_origin = z[3] + z[0] * origin[0] as f64 + z[1] * origin[1] as f64 + z[2] * origin[2] as f64;
    f32s(&mut out, &[z[0] as f32, z[1] as f32, z[2] as f32, at_origin as f32]);

    // The light on each face, and each level's color under it from the
    // reference's own function.
    let light: [f32; 6] = std::array::from_fn(|face| list.light.shade(BOX_FACES[face].0));
    f32s(&mut out, &light);
    f32s(&mut out, &[0.0, 0.0]);
    let mut flags = 0;
    if options.color == FaceColor::Shader {
        flags |= SHADE_IN_SHADER;
    }
    if options.cards == crate::CardDepth::Anchor {
        flags |= CARD_ONE_DEPTH;
    }
    if view.iso() && options.columns == crate::Columns::Reference {
        flags |= ISO_COLUMNS;
    }
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&[0; 12]);
    for k in light {
        for level in 0..=255u8 {
            out.push(shade(Rgba::rgb(level, level, level), k).r);
        }
    }
    debug_assert_eq!(out.len(), GLOBALS_BYTES);
    out
}

/// A glow in thousandths, as the GPU's look reads it back (`f32(milli) / 1000`).
pub(crate) fn glow_milli(glow: f32) -> u16 {
    (glow * 1000.0 + 0.5).floor().clamp(0.0, 65_535.0) as u16
}

/// Bytes of the look's uniform block (`Look` in `look.wgsl`).
pub(crate) const LOOK_BYTES: usize = 320;

/// What the look of a frame needs on the GPU (ADR 0037, ADR 0041), worked out
/// by the reference's own functions: the hour's light, the lamps and their
/// grid, the sun's map, and which part-2 passes are active.
pub(crate) struct LookPack {
    pub uniform: Vec<u8>,
    pub lamps: Vec<u8>,
    pub squares: Vec<u8>,
    pub index: Vec<u8>,
    /// The sun's map, (x, y, depth) over (point from the origin, 1): `None`
    /// when nothing casts a shadow.
    pub shadow: Option<[[f32; 4]; 3]>,
    pub ao: bool,
    pub bloom: bool,
    pub reflect: bool,
    pub reflect_half: bool,
}

pub(crate) fn look(
    list: &RenderList,
    view: &View,
    origin: [f32; 3],
    baked: &[rwgpuengine_render::Baked],
) -> Option<LookPack> {
    use rwgpuengine_render::LookCurve;
    use rwgpuengine_render::look::{LampGrid, lamps, px_angle, shadow_rows};
    let look = list.look?;
    let env = look.environment();
    let o = origin.map(f64::from);
    let from_origin =
        |r: &[f64; 4]| [r[0] as f32, r[1] as f32, r[2] as f32, (r[3] + r[0] * o[0] + r[1] * o[1] + r[2] * o[2]) as f32];
    let mut u = Vec::with_capacity(LOOK_BYTES);
    for r in view.proj.rows() {
        f32s(&mut u, &from_origin(r));
    }
    f32s(&mut u, &[origin[0], origin[1], origin[2], look.cell]);
    let eye = view.proj.eye();
    let ref_pt = eye.unwrap_or([f64::from(list.camera.center[0]), f64::from(list.camera.center[1]), 0.0]);
    f32s(
        &mut u,
        &[
            (ref_pt[0] - o[0]) as f32,
            (ref_pt[1] - o[1]) as f32,
            (ref_pt[2] - o[2]) as f32,
            f32::from(u8::from(eye.is_some())),
        ],
    );
    let t = view.proj.toward_eye();
    let l = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
    let (w, h) = (list.view.width as f32, list.view.height as f32);
    f32s(&mut u, &[(t[0] / l) as f32, (t[1] / l) as f32, (t[2] / l) as f32, w]);
    let v4 = |u: &mut Vec<u8>, c: [f32; 3], w: f32| f32s(u, &[c[0], c[1], c[2], w]);
    v4(&mut u, env.sun_dir, h);
    v4(&mut u, env.sun, env.fog);
    v4(&mut u, env.sky, env.night);
    let exposure = match look.curve {
        LookCurve::Aces => env.exposure,
        LookCurve::Reinhard => 1.0,
    };
    v4(&mut u, env.ground, exposure);
    v4(&mut u, env.horizon, env.lamp_gain);
    v4(&mut u, env.zenith, env.window_glow);
    let shadow = shadow_rows(list, baked, env.sun_dir);
    let rows = shadow.map(|(rows, _, _)| rows.map(|r| from_origin(&r)));
    for r in rows.unwrap_or([[0.0; 4]; 3]) {
        f32s(&mut u, &r);
    }
    let (texel, per_cell) = shadow.map_or((0.0, 0.0), |(_, t, p)| (t, p));
    f32s(&mut u, &[texel, per_cell, f32::from(u8::from(shadow.is_some())), f32::from(u8::from(look.sparse_shadows))]);
    let lamps = lamps(list, baked);
    let grid = LampGrid::build(&lamps, look.cell);
    f32s(&mut u, &[grid.origin[0], grid.origin[1], grid.square, 0.0]);
    let flags: u32 = u32::from(look.ao)
        | (u32::from(look.curve == LookCurve::Reinhard) << 1)
        | (u32::from(look.reflect) << 2)
        | (u32::from(look.light) << 3)
        | (u32::from(look.reflect_half) << 4);
    for v in [grid.nx, grid.ny, lamps.len() as u32, flags] {
        u.extend_from_slice(&v.to_le_bytes());
    }
    let px = px_angle(view.proj.rows(), list.view.width, list.view.height, eye);
    f32s(&mut u, &[look.clouds, look.bloom, px, look.wet]);
    debug_assert_eq!(u.len(), LOOK_BYTES);
    let mut lamp_bytes = Vec::with_capacity(lamps.len() * 32);
    for lamp in &lamps {
        f32s(&mut lamp_bytes, &[lamp.pos[0], lamp.pos[1], lamp.pos[2], lamp.radius]);
        f32s(&mut lamp_bytes, &[lamp.color[0], lamp.color[1], lamp.color[2], 0.0]);
    }
    let mut squares = Vec::with_capacity(grid.squares.len() * 8);
    for [start, len] in &grid.squares {
        squares.extend_from_slice(&start.to_le_bytes());
        squares.extend_from_slice(&len.to_le_bytes());
    }
    let index = grid.index.iter().flat_map(|i| i.to_le_bytes()).collect();
    Some(LookPack {
        uniform: u,
        lamps: lamp_bytes,
        squares,
        index,
        shadow: rows,
        ao: look.ao,
        bloom: look.bloom > 0.0,
        reflect: look.reflect,
        reflect_half: look.reflect_half,
    })
}

/// The 40 pixels of each glyph as bits: bit `row * 5 + col`.
fn glyph_bits(index: u8) -> [i32; 2] {
    static BITS: OnceLock<Vec<[i32; 2]>> = OnceLock::new();
    let table = BITS.get_or_init(|| {
        (0..=255u8)
            .map(|index| {
                let mut bits = 0u64;
                for row in 0..8 {
                    for col in 0..5 {
                        if lit(index, col, row) {
                            bits |= 1 << (row * 5 + col);
                        }
                    }
                }
                [bits as u32 as i32, (bits >> 32) as u32 as i32]
            })
            .collect()
    });
    table[index as usize]
}

/// How a card's depth runs over its rows, in the reference's depth.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CardDepth {
    /// The anchor's row, the depth there, its change per row above the
    /// anchor, the anchor's height.
    pub d0: [f32; 4],
    /// What the lift adds at the anchor, per row above and per row below;
    /// and the change per row below the anchor.
    pub d1: [f32; 4],
    pub lift: u8,
}

fn push_shape(out: &mut Vec<u8>, shape: &Shape, color: Rgba, depth: &CardDepth) {
    let b = shape.bbox();
    i32s(out, &[b.x0, b.y0, b.x1, b.y1]);
    let kind = match shape {
        Shape::Rect(_) => {
            i32s(out, &[0; 8]);
            0
        }
        Shape::Ellipse(_) => {
            i32s(out, &[0; 8]);
            1
        }
        Shape::Quad(p) => {
            i32s(out, &[p[0][0], p[0][1], p[1][0], p[1][1], p[2][0], p[2][1], p[3][0], p[3][1]]);
            2
        }
        Shape::Glyph { scale, index, .. } => {
            let bits = glyph_bits(*index);
            i32s(out, &[*scale, bits[0], bits[1], 0, 0, 0, 0, 0]);
            3
        }
    };
    rgba(out, color);
    out.extend_from_slice(&[kind, depth.lift, 0, 0]);
    f32s(out, &depth.d0);
    f32s(out, &depth.d1);
}

/// One see-through thing of the world.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Glass {
    /// An instance: its index in the instance buffer.
    Flat(u32),
    Box(u32),
    /// A card: its shapes.
    Card(Range<u32>),
}

/// Everything of a frame that depends on the camera.
#[derive(Debug, Default)]
pub(crate) struct Shapes {
    pub bytes: Vec<u8>,
    /// The opaque cards' shapes, in list order.
    pub cards: Range<u32>,
    /// See-through things of the world, far to near, each with the pixels
    /// it may touch.
    pub glass: Vec<(Glass, Rect)>,
    /// The 2D layer in list order: a shape, its pixels, is it see-through.
    pub overlay: Vec<(u32, Rect, bool)>,
}

/// The pixels a see-through instance may touch.
fn instance_bounds(proj: &Projector, inst: &Instance, frame: Rect) -> Rect {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for i in 0..8 {
        let corner =
            |axis: usize| inst.pos[axis] as f64 + if i >> axis & 1 != 0 { inst.size[axis] as f64 } else { 0.0 };
        let h = proj.hom([corner(0), corner(1), corner(2)], 0);
        if !proj.inside(&h) {
            // Cut by the camera's range: anywhere.
            return frame;
        }
        for (axis, v) in [h[0] / h[3], h[1] / h[3]].into_iter().enumerate() {
            lo[axis] = lo[axis].min(v);
            hi[axis] = hi[axis].max(v);
        }
    }
    let r = Rect {
        x0: lo[0].floor() as i32 - 1,
        y0: lo[1].floor() as i32 - 1,
        x1: hi[0].ceil() as i32 + 1,
        y1: hi[1].ceil() as i32 + 1,
    };
    r.intersect(&frame)
}

pub(crate) fn shapes(list: &RenderList, view: &View, solid: &Instances) -> Shapes {
    let proj = &view.proj;
    let frame = Rect { x0: 0, y0: 0, x1: list.view.width as i32, y1: list.view.height as i32 };
    let mut out = Shapes::default();
    let mut glass_bytes = Vec::new();
    // See-through things in the reference's order: instances and cards as
    // the list interleaves them, then far to near (a stable sort).
    let mut glass: Vec<(f32, Glass, Rect)> = Vec::new();
    let mut scratch = Vec::new();
    let mut next_glass = solid.glass.iter().peekable();
    let (mut i, mut c) = (0, 0);
    let mut cards = 0u32;
    let mut glass_shapes = 0u32;
    while i < list.instances.len() || c < list.cards.len() {
        let solid_next =
            c >= list.cards.len() || (i < list.instances.len() && list.instances[i].seq <= list.cards[c].seq);
        if solid_next {
            if let Some(&(_, at)) = next_glass.next_if(|(k, _)| *k == i) {
                let inst = &list.instances[i];
                let what = if inst.mesh == Mesh::Flat { Glass::Flat(at) } else { Glass::Box(at) };
                glass.push((middle_depth(proj, inst).1, what, instance_bounds(proj, inst, frame)));
            }
            i += 1;
            continue;
        }
        let card = &list.cards[c];
        c += 1;
        if !card.enabled {
            continue;
        }
        let anchor = card.anchor.map(f64::from);
        // Out of the camera's range: not drawn.
        let Some(place) = proj.card(anchor, card.lift) else { continue };
        let flat = if card.lift == 0 { place } else { proj.card(anchor, 0).unwrap_or(place) };
        let depth = CardDepth {
            d0: [place.y as f32, flat.at as f32, flat.up as f32, card.anchor[2]],
            d1: [
                (place.at - flat.at) as f32,
                (place.up - flat.up) as f32,
                (place.down - flat.down) as f32,
                flat.down as f32,
            ],
            lift: card.lift,
        };
        scratch.clear();
        card_shapes(card, &place, &mut scratch);
        let see_through = card.color.a < 255;
        let bytes = if see_through { &mut glass_bytes } else { &mut out.bytes };
        for s in &scratch {
            push_shape(bytes, s, card.color, &depth);
        }
        let n = scratch.len() as u32;
        if see_through {
            let bounds = scratch.iter().fold(Rect::EMPTY, |acc, s| acc.union(&s.bbox())).intersect(&frame);
            glass.push((place.at as f32, Glass::Card(glass_shapes..glass_shapes + n), bounds));
            glass_shapes += n;
        } else {
            cards += n;
        }
    }
    out.cards = 0..cards;
    out.bytes.append(&mut glass_bytes);
    glass.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.glass = glass
        .into_iter()
        .map(|(_, what, bounds)| match what {
            Glass::Card(r) => (Glass::Card(r.start + cards..r.end + cards), bounds),
            other => (other, bounds),
        })
        .collect();
    for (at, item) in (cards + glass_shapes..).zip(list.overlay.iter().filter(|d| d.enabled)) {
        push_shape(&mut out.bytes, &item.shape, item.color, &CardDepth::default());
        out.overlay.push((at, item.shape.bbox().intersect(&frame), item.color.a < 255));
    }
    out
}

#[cfg(test)]
mod tests {
    use rwgpuengine_core::color::Rgba;

    use super::*;

    /// `held` of the shader for the iso view, operation for operation.
    fn held_iso(d: f32) -> f32 {
        let u = ISO_DEPTH_SCALE * d.clamp(-1.0, 1.0);
        let n = u.floor();
        f32::from_bits((2.0 - (u - n)).to_bits() - (((n as i32 + ISO_DEPTH_SCALE as i32 + 1) as u32) << 23))
    }

    #[test]
    fn the_iso_depth_is_stored_in_order_and_finely_around_the_scene() {
        // The whole range fits: 1 at the nearest depth, a small positive number at the farthest.
        assert_eq!(held_iso(-1.0), 1.0);
        assert!(held_iso(1.0) > 0.0 && held_iso(1.0) < 1e-35);
        // Nearer is larger, all the way through, also across the steps of the exponent.
        let mut last = held_iso(-1.0);
        for k in 1..=400_000 {
            let d = -1.0 + k as f32 / 200_000.0;
            let h = held_iso(d);
            assert!(h <= last, "{d}: {h} after {last}");
            last = h;
        }
        for step in [-2.0f32 / 60.0, -1.0 / 60.0, 0.0, 1.0 / 60.0, 2.0 / 60.0] {
            let (before, after) = (f32::from_bits(step.to_bits().wrapping_sub(1)), f32::from_bits(step.to_bits() + 1));
            let (lo, hi) = if before < after { (before, after) } else { (after, before) };
            assert!(held_iso(lo) >= held_iso(step) && held_iso(step) >= held_iso(hi), "around {step}");
        }
        // Around the scene, of 1,000 depths 5e-9 apart nearly all are told
        // apart. A straight line to 1..0 tells fewer than a tenth apart.
        for start in [0.0f32, 0.003, -0.003, 0.02, -0.02] {
            let depths = (0..1000).map(|k| start + k as f32 * 5e-9);
            let distinct = |held: &dyn Fn(f32) -> f32| {
                let mut v: Vec<u32> = depths.clone().map(|d| held(d).to_bits()).collect();
                v.dedup();
                v.len()
            };
            assert!(distinct(&held_iso) > 800, "{start}: {}", distinct(&held_iso));
            assert!(distinct(&|d| (1.0 - d) / 2.0) < 100, "{start}: the straight line");
        }
    }

    #[test]
    fn the_meshes_are_the_reference_faces() {
        // Four sides and two level faces, six corners each.
        assert_eq!(mesh(0..4).len(), 4 * 6 * 4);
        let level = mesh(4..6);
        assert_eq!(level.len(), 2 * 6 * 4);
        // The top comes first: a flat rectangle draws only those six.
        assert!(level.chunks(4).take(6).all(|v| v[2] == 1 && v[3] == 4));
        assert!(level.chunks(4).skip(6).all(|v| v[2] == 0 && v[3] == 5));
    }

    #[test]
    fn instances_are_packed_by_how_they_are_drawn() {
        use rwgpuengine_render::Part;
        let inst = |mesh: Mesh, alpha: u8, enabled: bool, layer: u8| Instance {
            entity: Some(1),
            part: Part::Block,
            cell: [0, 0],
            enabled,
            mesh,
            pos: [1.0, 2.0, 3.0],
            size: [1.0, 1.0, 0.5],
            color: Rgba { r: 10, g: 20, b: 30, a: alpha },
            top: Rgba::rgb(40, 50, 60),
            layer,
            seq: 1,
            texture: 0,
            skin_base: u32::MAX,
        };
        let list = [
            inst(Mesh::Box, 255, true, 0),
            inst(Mesh::Flat, 255, true, 1),
            inst(Mesh::Box, 128, true, 0),
            inst(Mesh::Flat, 255, false, 2),
            inst(Mesh::Flat, 255, true, 200),
        ];
        let packed = instances(&list);
        // Opaque flat rectangles, then opaque boxes, then the see-through one; the disabled one is left out.
        assert_eq!((packed.flats.clone(), packed.boxes.clone()), (0..2, 2..3));
        assert_eq!(packed.glass, vec![(2, 3)]);
        assert_eq!(packed.shadow_boxes, std::slice::from_ref(&packed.boxes));
        let far = Instance { entity: None, ..list[0] };
        let city = instances(&[list[0], far, list[0]]);
        assert_eq!(city.boxes, 0..3);
        assert_eq!(city.shadow_boxes, [0..1, 2..3]);
        assert_eq!(packed.bytes.len(), 4 * INSTANCE_BYTES);
        // The rank is the layer plus one, and no more than the three depth bits hold.
        let rank = |k: usize| packed.bytes[k * INSTANCE_BYTES + 32];
        assert_eq!([rank(0), rank(1), rank(2), rank(3)], [2, 6, 1, 1]);
        assert_eq!(&packed.bytes[24..28], &[10, 20, 30, 255]);
    }

    fn house() -> Model {
        use rwgpuengine_data::{ShapeDef, ShapeKind};
        let shape = |kind, at, size, turn| ShapeDef {
            kind,
            at,
            size,
            color: Rgba::rgb(200, 120, 60),
            turn,
            more: None,
            source: 0,
        };
        Model {
            shapes: vec![
                shape(ShapeKind::Box, [0.125, 0.125, 0.0], [1.75, 1.75, 1.25], 0),
                shape(ShapeKind::Roof, [0.0, 0.0, 1.25], [2.0, 2.0, 0.875], 1),
                shape(ShapeKind::Cylinder, [1.25, 0.375, 1.25], [0.25, 0.25, 1.0], 0),
            ]
            .into(),
            footprint: [2, 2],
            turn: 0,
            heading: None,
            pose: None,
            skin_cell: 0.0,
        }
    }

    fn tower() -> Model {
        use rwgpuengine_data::{ShapeDef, ShapeKind};
        let shape = ShapeDef {
            kind: ShapeKind::Cone,
            at: [0.0; 3],
            size: [1.0, 1.0, 2.0],
            color: Rgba::rgb(10, 200, 30),
            turn: 0,
            more: None,
            source: 0,
        };
        Model { shapes: vec![shape].into(), footprint: [1, 1], turn: 0, heading: None, pose: None, skin_cell: 0.0 }
    }

    #[test]
    fn a_model_is_packed_as_the_faces_the_reference_bakes() {
        let light = rwgpuengine_render::Light::DEFAULT;
        let list = [house(), tower()];
        let packed = models(&list, &light);
        assert_eq!(packed.meshes.len(), 2);
        let mut next = 0;
        for (model, mesh) in list.iter().zip(&packed.meshes) {
            let baked = bake(model, &light);
            // Level faces first, then the rest; each face a fan of triangles from its first corner.
            let triangles = |level: bool| -> u32 {
                baked.faces.iter().filter(|f| f.level.is_some() == level).map(|f| f.corners.len() as u32 - 2).sum()
            };
            assert_eq!(mesh.levels, next..next + 3 * triangles(true));
            assert_eq!(mesh.sides, mesh.levels.end..mesh.levels.end + 3 * triangles(false));
            next = mesh.sides.end;
            // Every vertex is a corner of the model, in its face's color, on the column it says.
            for v in mesh.levels.start..mesh.sides.end {
                let b = &packed.vertices[v as usize * MODEL_VERTEX_BYTES..][..MODEL_VERTEX_BYTES];
                let at: [f32; 3] = std::array::from_fn(|k| f32::from_le_bytes(b[4 * k..4 * k + 4].try_into().unwrap()));
                assert!(baked.points.contains(&at), "{at:?}");
                assert!(baked.faces.iter().any(|f| [f.color.r, f.color.g, f.color.b, f.color.a] == b[12..16]));
                assert_eq!(b[16], u8::from(mesh.levels.contains(&v)), "the rank of a level face, 0 for the others");
                let column = u16::from_le_bytes([b[17], b[18]]) as usize;
                assert_eq!(mesh.columns[column], [at[0], at[1]]);
            }
            // A column for each place a corner stands on, each once.
            for (i, c) in mesh.columns.iter().enumerate() {
                assert!(!mesh.columns[..i].contains(c));
            }
        }
        assert_eq!(next as usize * MODEL_VERTEX_BYTES, packed.vertices.len());
        // The house: 4 corners of its walls, 4 of its roof and 2 ridge ends, 16 round its chimney.
        // The cone: 16 round its base and its point in the middle.
        assert_eq!((packed.meshes[0].columns.len(), packed.meshes[1].columns.len()), (26, 17));
    }

    #[test]
    fn the_instances_of_models_go_together_and_their_columns_are_the_reference_s() {
        use rwgpuengine_data::CameraView;
        use rwgpuengine_render::{Camera, Part, View as Frame};
        let light = rwgpuengine_render::Light::DEFAULT;
        let list_models = [house(), tower()];
        let packed = models(&list_models, &light);
        let inst = |model: u32, pos: [f32; 3], enabled: bool| Instance {
            entity: Some(1),
            part: Part::Block,
            cell: [0, 0],
            enabled,
            mesh: Mesh::Model(model),
            pos,
            size: [1.0, 1.0, 1.0],
            color: Rgba::WHITE,
            top: Rgba::WHITE,
            layer: 0,
            seq: 1,
            texture: 0,
            skin_base: u32::MAX,
        };
        let overlap = [inst(0, [-90., -30., 0.], true), inst(1, [0., 0., 0.], true), inst(0, [-0.5, -0.5, 0.], true)];
        let tied = model_instances(&overlap, &packed);
        assert_eq!(tied.order, [0, 1, 2]);
        assert_eq!(tied.runs, [(0, 0..1), (1, 1..2), (0, 2..3)]);
        let mut a_box = inst(0, [9.0, 9.0, 0.0], true);
        a_box.mesh = Mesh::Box;
        let list = [
            inst(1, [3.5, -0.5, 0.0], true),
            inst(0, [0.5, 1.5, 0.25], true),
            a_box,
            inst(0, [7.5, 2.5, 0.0], false),
            inst(1, [-2.5, 4.5, 1.0], true),
            inst(0, [5.5, 5.5, 0.0], true),
        ];
        let of = model_instances(&list, &packed);
        // By model, each model's in list order; the disabled one and the box are not among them.
        assert_eq!(of.order, [1, 5, 0, 4]);
        assert_eq!(of.runs, [(0, 0..2), (1, 2..4)]);
        assert_eq!(of.bytes.len(), 4 * MODEL_INSTANCE_BYTES);
        let first = |k: usize| u32::from_le_bytes(of.bytes[k * MODEL_INSTANCE_BYTES + 12..][..4].try_into().unwrap());
        assert_eq!([first(0), first(1), first(2), first(3)], [0, 26, 52, 69]);
        assert_eq!(of.columns, 86);
        assert_eq!(of.bytes[..12], [0.5f32, 1.5, 0.25].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()[..]);

        // Under an iso camera, each corner's column is where the reference draws that corner,
        // whatever its height.
        let frame = Frame {
            width: 640,
            height: 480,
            background: Rgba::BLACK,
            tile_w: 64,
            tile_h: 32,
            z_h: 32,
            pivot: [320.0, 240.0],
            look: None,
        };
        for turn in [0.0, 33.3, 217.0] {
            let camera = Camera {
                view: CameraView::Iso,
                center: [3.0, 2.5],
                turn,
                zoom: 1.75,
                tilt: rwgpuengine_render::camera::DEFAULT_TILT,
                distance: None,
            };
            let proj = Projector::new(&frame, &camera);
            let columns = model_columns(&list, &of, &packed, &proj);
            assert_eq!(columns.len(), 86 * 4);
            let column = |k: usize| i32::from_le_bytes(columns[4 * k..4 * k + 4].try_into().unwrap());
            for (slot, k) in of.order.iter().enumerate() {
                let i = &list[*k as usize];
                let Mesh::Model(m) = i.mesh else { unreachable!() };
                let (baked, mesh) = (bake(&list_models[m as usize], &light), &packed.meshes[m as usize]);
                for p in &baked.points {
                    let world: [f64; 3] = std::array::from_fn(|a| i.pos[a] as f64 + p[a] as f64);
                    let h = proj.hom(world, 0);
                    let at = mesh.columns.iter().position(|c| *c == [p[0], p[1]]).expect("its column");
                    assert_eq!(column(first(slot) as usize + at) as i64, to_fixed(h[0] / h[3]), "turn {turn}: {p:?}");
                }
            }
        }
    }

    #[test]
    fn glyph_bits_are_the_font() {
        for index in [0u8, 1, 33, 65, 94, 95, 200] {
            let bits = glyph_bits(index);
            for row in 0..8 {
                for col in 0..5 {
                    let bit = (row * 5 + col) as u32;
                    let word = if bit >= 32 { bits[1] } else { bits[0] } as u32;
                    assert_eq!((word >> (bit & 31)) & 1 == 1, lit(index, col, row), "glyph {index} ({col}, {row})");
                }
            }
        }
    }
}
