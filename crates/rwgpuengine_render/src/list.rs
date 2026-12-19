//! The render list: what is drawn, where, seen from which camera.
//!
//! The render list is the renderer's central artifact. The simulation's
//! world goes in; a camera, a light, solid instances, cards and a 2D layer
//! come out. Nothing in it depends on a GPU, and every consumer reads the
//! same list: the CPU reference renderer for `shot`, `test`, the frame report
//! and picking, and a GPU renderer for players. So "what you see", "what the
//! report says" and "what a tap hits" cannot disagree.
//!
//! - An [`Instance`] is a solid thing in the world: a box, a flat rectangle
//!   lying on a surface, or a [`Model`]. A `block`, a `tile` and the ground
//!   cells are boxes and rectangles; a `[[shape]]` list is a model, and every
//!   entity with that list is an instance of it.
//! - A [`Card`] is a flat picture that faces the camera and stands at a world
//!   point: a world entity's `sprite` or `label`.
//! - The overlay is the 2D layer of screen entities, drawn last.

use std::sync::Arc;

use rwgpuengine_core::color::Rgba;
use rwgpuengine_data::SpriteDef;
use rwgpuengine_sim::{EntityId, World};

use crate::camera::{Camera, Projector};
use crate::chunk::ChunkRef;
use crate::draw::{self, DrawItem, Part};
use crate::model::Model;
use crate::view::View;

/// The shapes an [`Instance`] can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mesh {
    /// A box from `pos` to `pos + size`.
    Box,
    /// A rectangle at height `pos[2]`, facing up; `size[2]` is 0.
    Flat,
    /// The model [`RenderList::models`]`[n]`, with the corner of its
    /// footprint at `pos`. `size` is the box around it; it has no colors of
    /// its own (they are its shapes').
    Model(u32),
}

/// One light for the whole scene. A face whose outward unit normal is `n` is
/// drawn at `base + n · toward` of its color, kept within 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub base: f32,
    pub toward: [f32; 3],
}

impl Light {
    /// The light of the 2.5D engine, extended to every direction: faces that
    /// look up keep their color, +y faces get 0.8 of it, +x faces 0.65, and
    /// the two sides that view never showed get 0.5 (−x) and 0.35 (−y).
    pub const DEFAULT: Light = Light { base: 0.575, toward: [0.075, 0.225, 0.425] };

    /// How bright a face with this outward unit normal is, 0..1.
    pub fn shade(&self, n: [f32; 3]) -> f32 {
        (self.base + n[0] * self.toward[0] + n[1] * self.toward[1] + n[2] * self.toward[2]).clamp(0.0, 1.0)
    }
}

/// A solid thing in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    /// `None` for ground cells, distant city blocks and simulated traffic.
    pub entity: Option<EntityId>,
    pub part: Part,
    /// Grid cell, for ground cells and reports.
    pub cell: [i32; 2],
    /// Disabled instances are only present in lists built for picking;
    /// nothing draws them.
    pub enabled: bool,
    pub mesh: Mesh,
    /// The corner with the smallest x, y and z.
    pub pos: [f32; 3],
    pub size: [f32; 3],
    /// Color of the sides.
    pub color: Rgba,
    /// Color of faces that look up or down (a [`Mesh::Flat`] is only this).
    pub top: Rgba,
    /// Flat things lie *on* a level surface, at exactly its height. Where
    /// two level faces are in one plane, the one with the higher layer
    /// shows: the ground and the tops of boxes have 0, a tile 1, a block of
    /// height 0 has 2. Between equal layers the earlier one in the list shows.
    pub layer: u8,
    /// Position in the drawing order: 0 for the ground, then one per entity.
    pub seq: u32,
    /// The texture made by rule its colors tint in the look (a place in
    /// `schema::TEXTURES`; 0 is plain): a ground cell's terrain's. A model's
    /// shapes have their own.
    pub texture: u8,
    /// Starting index in [`RenderList::skin_bones`] for a skinned model
    /// instance, or `u32::MAX` for unskinned instances (ADR 0043).
    pub skin_base: u32,
}

impl Instance {
    /// Distant buildings have no entity, model or shadows. They come
    /// after all ordinary boxes, including those that cast shadows.
    pub fn far_building(&self) -> bool {
        self.entity.is_none() && self.part == Part::Block && self.mesh == Mesh::Box
    }
}

/// The look a frame is drawn with (ADR 0037, ADR 0041, ADR 0042): only in an
/// open world's scene with a `[look]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The overview sees across a whole city. Scale atmospheric density to its extent.
    pub fog_scale: f32,
    /// City blocks are deliberately omitted from the sun map at distance.
    /// An empty shadow texel must remain sunlit even beyond the caster range.
    pub sparse_shadows: bool,
    /// The hour of the day, 0 to 24.
    pub hour: f32,
    /// Hour of sunrise (default 6.0).
    pub sunrise: f32,
    /// Hour of sunset (default 18.0).
    pub sunset: f32,
    /// Metres a cell: textures repeat and lamps reach in metres.
    pub cell: f32,
    /// Half-size corner shadow (ambient occlusion).
    pub ao: bool,
    /// Procedural cloud cover at 1,500 m (`0` = off, `0..=1`).
    pub clouds: f32,
    /// Bloom glow strength around bright lights (`0` = off, `0..=2`).
    pub bloom: f32,
    /// Tone curve (`Aces` or `Reinhard`).
    pub curve: rwgpuengine_data::LookCurve,
    /// Wet ground after rain (`0` = dry, `0..=1`).
    pub wet: f32,
    /// Screen-space reflections of the street in glass and wet ground.
    pub reflect: bool,
    /// Trace screen-space reflections at half resolution (measurement / comparison mode).
    pub reflect_half: bool,
    /// Shadow-filling light (ground bounce, sky boost in shadow, sun-ward haze).
    pub light: bool,
}

/// What a [`Card`] shows.
#[derive(Clone, Debug, PartialEq)]
pub enum CardBody {
    /// The sprite's size is in pixels of the scene's starting view; it grows
    /// and shrinks with the camera like the world around it.
    Sprite(SpriteDef),
    /// Text in the built-in font: (x, y, glyph) from the text's top-left
    /// corner. Text keeps its pixel size whatever the camera does.
    Text { glyphs: Vec<(i32, i32, u8)>, scale: i32 },
}

/// A flat picture that faces the camera, standing at a world point.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub entity: EntityId,
    pub part: Part,
    pub cell: [i32; 2],
    pub enabled: bool,
    /// The world point the card stands at: above it the card is upright,
    /// below it the card lies on the level surface toward the viewer.
    pub anchor: [f32; 3],
    /// Top-left corner of the picture, in pixels from where `anchor` is
    /// drawn. For a sprite the offset scales with the camera.
    pub origin: [f32; 2],
    pub color: Rgba,
    pub body: CardBody,
    /// The card is drawn this many small steps (1/1024 of a world unit)
    /// nearer the camera than it stands: a sprite has 0 and a label 1, so a
    /// label is in front of its own sprite.
    pub lift: u8,
    pub seq: u32,
}

/// Everything one frame draws. Two equal lists give the same picture, so a
/// player can skip a frame whose list did not change.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderList {
    pub view: View,
    pub camera: Camera,
    pub light: Light,
    /// The ground, then every world entity's tile and block, in file order.
    pub instances: Vec<Instance>,
    /// Every world entity's sprite and label, in file order.
    pub cards: Vec<Card>,
    /// The 2D layer of screen entities, back to front.
    pub overlay: Vec<DrawItem>,
    /// The models the instances are of: each shape list in each footprint
    /// and turn it is drawn in, once, in the order first drawn.
    pub models: Vec<Model>,
    /// Streamed chunks of a `[district]` (blocks and bent roads, in deterministic
    /// [`ChunkId`](crate::ChunkId) order; ADR 0039). Empty without a district.
    pub chunks: Vec<ChunkRef>,
    /// The look, or `None`: drawn as the grid builder always has.
    pub look: Option<Look>,
    /// Flat per-instance bone transforms for every skinned instance
    /// (`Instance::skin_base != u32::MAX`; ADR 0043). Empty when no skinned
    /// models are drawn.
    #[cfg(feature = "look")]
    pub skin_bones: Vec<crate::skin::BoneMat>,
}

impl RenderList {
    /// Turn the parts of every model that has them (ADR 0036): each part
    /// `pose` names, by its degrees about its pivot. The names no model has
    /// are returned, so a command can say so.
    #[inline(never)]
    pub fn pose(&mut self, pose: &crate::model::Pose) -> Vec<String> {
        let pose = std::sync::Arc::new(pose.clone());
        let mut seen = vec![false; pose.0.len()];
        for m_idx in 0..self.models.len() {
            let m = &mut self.models[m_idx];
            let has = |name: &str| m.shapes.iter().any(|s| s.more().parts.iter().any(|p| &*p.name == name));
            let mut any = false;
            for (k, (name, _)) in pose.0.iter().enumerate() {
                if has(name) {
                    seen[k] = true;
                    any = true;
                }
            }
            if any {
                #[cfg(feature = "look")]
                if m.skin_cell > 0.0 {
                    if let Some(skel) = crate::skin::Skeleton::from_shapes(&m.shapes, m.footprint) {
                        let mut tmp = Vec::with_capacity(skel.len());
                        for inst in &self.instances {
                            if inst.mesh == Mesh::Model(m_idx as u32) && inst.skin_base != u32::MAX {
                                let base = inst.skin_base as usize;
                                let r = self.skin_bones[base].rows;
                                let heading = rwgpuengine_core::math::atan2_deg(f64::from(r[1][0]), f64::from(r[0][0]));
                                tmp.clear();
                                crate::skin::pose_explicit_into(&skel, &pose, heading, &mut tmp);
                                self.skin_bones[base..base + tmp.len()].copy_from_slice(&tmp);
                            }
                        }
                    }
                    continue;
                }
                m.pose = Some(pose.clone());
            }
        }
        pose.0.iter().zip(seen).filter(|(_, s)| !s).map(|((n, _), _)| n.clone()).collect()
    }
}

pub const LAYER_TILE: u8 = 1;
pub const LAYER_FLAT_BLOCK: u8 = 2;
pub const LIFT_SPRITE: u8 = 0;
pub const LIFT_LABEL: u8 = 1;

/// Build the list for the world as it is now. With `include_disabled`,
/// disabled entities are in the list too, marked: picking uses that to say
/// "the button under your finger is disabled".
pub fn build(world: &World, view: &View, camera: &Camera, include_disabled: bool) -> RenderList {
    #[cfg(any(feature = "district", feature = "city"))]
    {
        build_with_stream(world, view, camera, include_disabled, None)
    }
    #[cfg(not(any(feature = "district", feature = "city")))]
    {
        build_inner(world, view, camera, include_disabled, Vec::new(), [0.0; 3])
    }
}

/// Build the list using a persistent [`DistrictStream`](crate::DistrictStream)
/// so district block chunks stay cached across frames and drop when out of reach.
#[cfg(any(feature = "district", feature = "city"))]
pub fn build_with_stream(
    world: &World,
    view: &View,
    camera: &Camera,
    include_disabled: bool,
    stream: Option<&mut crate::district::DistrictStream>,
) -> RenderList {
    #[cfg(feature = "district")]
    let district = world.district.is_some();
    #[cfg(not(feature = "district"))]
    let district = false;
    #[cfg(feature = "city")]
    if !district && (!world.city_lots().is_empty() || !world.network().is_empty()) {
        let mut temporary;
        let stream = match stream {
            Some(s) => s,
            None => {
                temporary = crate::district::DistrictStream::default();
                &mut temporary
            }
        };
        let proj = Projector::new(view, camera);
        let eye = proj.eye().unwrap_or([f64::from(camera.center[0]), f64::from(camera.center[1]), 0.0]);
        let eye_m = eye.map(|x| x * world.cell);
        let (chunks, far) = stream.city(world, eye_m, &proj, view, camera);
        let mut list = build_inner(world, view, camera, include_disabled, chunks, eye);
        let mut seq = world.entities.len() as u32;
        list.instances.extend(far.into_iter().map(|mut i| {
            seq += 1;
            i.seq = seq;
            i
        }));
        crate::city_mobility::append(
            world,
            eye_m,
            stream.bands,
            &mut seq,
            &mut list.instances,
            &mut list.models,
            &mut list.skin_bones,
        );
        return list;
    }
    #[cfg(not(feature = "district"))]
    let (chunks, eye) = (Vec::new(), [0.0; 3]);
    #[cfg(feature = "district")]
    let (chunks, eye) = if district {
        let proj = Projector::new(view, camera);
        let eye = proj.eye().unwrap_or([f64::from(camera.center[0]), f64::from(camera.center[1]), 0.0]);
        let chunks = match stream {
            Some(s) => s.stream(world, eye, &Light::DEFAULT),
            None => crate::district::DistrictStream::default().stream(world, eye, &Light::DEFAULT),
        };
        (chunks, eye)
    } else {
        if let Some(s) = stream {
            s.stream(world, [0.0; 3], &Light::DEFAULT);
        }
        (Vec::new(), [0.0; 3])
    };
    build_inner(world, view, camera, include_disabled, chunks, eye)
}

#[inline(never)]
fn build_inner(
    world: &World,
    view: &View,
    camera: &Camera,
    include_disabled: bool,
    chunks: Vec<ChunkRef>,
    eye: [f64; 3],
) -> RenderList {
    let _ = (Projector::new, eye); // used when feature = "district" is enabled
    let mut instances = Vec::new();
    let mut cards = Vec::new();
    if let Some(g) = &world.ground {
        // A uniformly lit plain underneath a city has one material.
        // Picking still needs individual cell owners.
        #[cfg(feature = "city")]
        let merge = !include_disabled && view.look.is_some() && g.terrains.len() == 1 && !world.city_lots().is_empty();
        #[cfg(not(feature = "city"))]
        let merge = false;
        let [sx, sy] = if merge { [1, 1] } else { g.size };
        for y in 0..sy {
            for x in 0..sx {
                let Some(t) = g.terrain_at([x, y]) else { continue };
                // The grid builder's checkerboard; a looked ground is its texture.
                let color = if (x + y) % 2 == 0 || view.look.is_some() { t.color } else { t.alt_color };
                instances.push(Instance {
                    entity: None,
                    part: Part::Ground,
                    cell: [x, y],
                    enabled: true,
                    mesh: Mesh::Flat,
                    pos: [x as f32 - 0.5, y as f32 - 0.5, 0.0],
                    size: if merge { [g.size[0] as f32, g.size[1] as f32, 0.0] } else { [1.0, 1.0, 0.0] },
                    color,
                    top: color,
                    layer: 0,
                    seq: 0,
                    texture: t.texture,
                    skin_base: u32::MAX,
                });
            }
        }
    }
    let mut models: Vec<Model> = Vec::new();
    // The model of each shape list at each turn, once it is in the list.
    let mut model_of = vec![[u32::MAX; 4]; world.shapes.len()];
    // The model of each shape list in each footprint at each heading, for
    // free things: as many as there are headings, so looked up, not searched.
    let mut free_models = FreeModels::new();
    #[cfg(feature = "look")]
    let mut skin_bones: Vec<crate::skin::BoneMat> = Vec::new();
    #[cfg(feature = "look")]
    let mut skel_cache: Vec<Option<Option<crate::skin::Skeleton>>> = vec![None; world.shapes.len()];
    let mut seq = 0;
    for e in &world.entities {
        if !draw::in_world(e) || !(e.enabled || include_disabled) {
            continue;
        }
        seq += 1;
        if e.free.is_some() {
            free_thing(
                world,
                e,
                seq,
                &mut instances,
                &mut cards,
                &mut models,
                &mut free_models,
                #[cfg(feature = "look")]
                &mut skin_bones,
                #[cfg(feature = "look")]
                &mut skel_cache,
            );
            continue;
        }
        let [x, y, z] = e.pos;
        let cell = e.cell();
        let [fw, fh] = e.footprint;
        // The footprint runs from (x − 0.5, y − 0.5) to (x + w − 0.5, y + h − 0.5).
        let pos = [x - 0.5, y - 0.5, z];
        let mut solid = |part: Part, mesh: Mesh, height: f32, color: Rgba, top: Rgba, layer: u8| {
            instances.push(Instance {
                entity: Some(e.id),
                part,
                cell,
                enabled: e.enabled,
                mesh,
                pos,
                size: [fw as f32, fh as f32, height],
                color,
                top,
                layer,
                seq,
                texture: 0,
                skin_base: u32::MAX,
            });
        };
        if let Some(t) = &e.tile {
            solid(Part::Tile, Mesh::Flat, 0.0, t.color, t.color, LAYER_TILE);
        }
        let mut top = z;
        if let Some(b) = &e.block {
            if b.height > 0.0 {
                solid(Part::Block, Mesh::Box, b.height, b.color, b.top, 0);
                top += b.height;
            } else {
                solid(Part::Block, Mesh::Flat, 0.0, b.top, b.top, LAYER_FLAT_BLOCK);
            }
        }
        if let Some(shapes) = e.shapes.and_then(|n| world.shapes.get(n as usize)) {
            let turn = e.turn % 4;
            let slot = &mut model_of[e.shapes.unwrap_or(0) as usize][turn as usize];
            // The same list in another footprint is another model (rare: one more is looked for).
            let fits = |m: &Model| {
                Arc::ptr_eq(&m.shapes, shapes)
                    && m.footprint == e.footprint
                    && m.turn == turn
                    && m.heading.is_none()
                    && m.skin_cell == 0.0
            };
            if !models.get(*slot as usize).is_some_and(fits) {
                *slot = models.iter().position(fits).unwrap_or_else(|| {
                    models.push(Model {
                        shapes: shapes.clone(),
                        footprint: e.footprint,
                        turn,
                        heading: None,
                        pose: None,
                        skin_cell: 0.0,
                    });
                    models.len() - 1
                }) as u32;
            }
            let height = models[*slot as usize].height();
            solid(Part::Shape(shapes[0].kind), Mesh::Model(*slot), height, Rgba::WHITE, Rgba::WHITE, 0);
            top = top.max(z + height);
        }
        // A sprite and a label stand at the middle of the entity's footprint,
        // on top of its block and its shapes (inside them they could not be seen).
        let anchor = [x + (fw - 1) as f32 / 2.0, y + (fh - 1) as f32 / 2.0, top];
        cards_of(e, cell, anchor, seq, &mut cards);
    }
    #[cfg(feature = "district")]
    if world.traffic.is_some() {
        traffic_things(
            world,
            eye,
            &mut seq,
            &mut instances,
            &mut models,
            &mut free_models,
            #[cfg(feature = "look")]
            &mut skin_bones,
            #[cfg(feature = "look")]
            &mut skel_cache,
        );
    }
    RenderList {
        view: *view,
        camera: *camera,
        light: Light::DEFAULT,
        instances,
        cards,
        overlay: draw::overlay(world, include_disabled),
        models,
        chunks,
        look: view.look.map(|l| Look {
            fog_scale: 1.0,
            #[cfg(feature = "city")]
            sparse_shadows: !world.network().is_empty() || !world.city_lots().is_empty(),
            #[cfg(not(feature = "city"))]
            sparse_shadows: false,
            #[cfg(feature = "city")]
            hour: world.city_hour().map_or_else(|| l.hour_at(world.frame), |hour| hour as f32),
            #[cfg(not(feature = "city"))]
            hour: l.hour_at(world.frame),
            sunrise: l.sunrise,
            sunset: l.sunset,
            cell: l.cell,
            ao: l.ao,
            clouds: l.clouds,
            bloom: l.bloom,
            curve: l.curve,
            wet: l.wet,
            reflect: l.reflect,
            reflect_half: false,
            light: l.light,
        }),
        #[cfg(feature = "look")]
        skin_bones,
    }
}

/// A free thing (ADR 0035): its shapes as a model turned to its heading,
/// in the square about its point that holds them at every heading, and its
/// sprite and label standing on its point.
/// A free model's slot by its shape list, its footprint and its heading's bits.
/// Kept as a small sorted Vec (frames have tens of distinct free models) to
/// avoid monomorphizing `BTreeMap` at `opt-level = 3` in the web module.
type FreeKey = (u32, [i32; 2], u64);

#[derive(Default)]
struct FreeModels(Vec<(FreeKey, usize)>);

impl FreeModels {
    fn new() -> FreeModels {
        FreeModels(Vec::new())
    }

    #[inline(never)]
    fn get_or_insert(&mut self, key: FreeKey, models: &mut Vec<Model>, make: &mut dyn FnMut() -> Model) -> usize {
        match self.0.binary_search_by_key(&key, |e| e.0) {
            Ok(i) => self.0[i].1,
            Err(i) => {
                let slot = models.len();
                models.push(make());
                self.0.insert(i, (key, slot));
                slot
            }
        }
    }
}

#[cfg(feature = "look")]
fn cached_skeleton<'a>(
    cache: &'a mut [Option<Option<crate::skin::Skeleton>>],
    idx: u32,
    shapes: &[rwgpuengine_data::ShapeDef],
    footprint: [i32; 2],
) -> Option<&'a crate::skin::Skeleton> {
    let slot = cache.get_mut(idx as usize)?;
    slot.get_or_insert_with(|| crate::skin::Skeleton::from_shapes(shapes, footprint)).as_ref()
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn free_thing(
    world: &World,
    e: &rwgpuengine_sim::Entity,
    seq: u32,
    instances: &mut Vec<Instance>,
    cards: &mut Vec<Card>,
    models: &mut Vec<Model>,
    free_models: &mut FreeModels,
    #[cfg(feature = "look")] skin_bones: &mut Vec<crate::skin::BoneMat>,
    #[cfg(feature = "look")] skel_cache: &mut [Option<Option<crate::skin::Skeleton>>],
) {
    let Some(f) = &e.free else { return };
    let [x, y, z] = e.pos;
    let cell = e.cell();
    let mut top = z;
    if let Some((n, shapes)) = e.shapes.and_then(|n| Some((n, world.shapes.get(n as usize)?))) {
        let half = crate::model::free_half(e.footprint) as f32;
        #[cfg(feature = "look")]
        if let Some(skel) = cached_skeleton(skel_cache, n, shapes, e.footprint) {
            let slot = free_models.get_or_insert((n, e.footprint, u64::MAX), models, &mut || Model {
                shapes: shapes.clone(),
                footprint: e.footprint,
                turn: 0,
                heading: None,
                pose: None,
                skin_cell: world.cell as f32,
            });
            let walk_prop = e.props.get("walk_phase").and_then(|v| match *v {
                rwgpuengine_data::PropValue::Float(p) => Some(p),
                rwgpuengine_data::PropValue::Int(p) => Some(p as f64),
                _ => None,
            });
            let skin_base = if let Some(phase) = walk_prop {
                crate::skin::pose_walk_into(skel, phase, f.heading, skin_bones)
            } else if let Some(b) = e.body.as_deref().filter(|b| {
                b.drive.is_none() && (b.velocity[0] * b.velocity[0] + b.velocity[1] * b.velocity[1]) >= 0.01
            }) {
                crate::skin::pose_walk_into(skel, b.stride / crate::skin::STRIDE_METRES, f.heading, skin_bones)
            } else {
                let t = world.frame as f64 * world.step_seconds + f64::from(e.id) * 0.7;
                crate::skin::pose_idle_into(skel, t, f.heading, skin_bones)
            };
            let height = models[slot].height();
            instances.push(Instance {
                entity: Some(e.id),
                part: Part::Shape(shapes[0].kind),
                cell,
                enabled: e.enabled,
                mesh: Mesh::Model(slot as u32),
                pos: [x, y, z],
                size: [2.0 * half, 2.0 * half, height],
                color: Rgba::WHITE,
                top: Rgba::WHITE,
                layer: 0,
                seq,
                texture: 0,
                skin_base,
            });
            top = z + height;
            cards_of(e, cell, [x, y, top], seq, cards);
            return;
        }
        let heading = Some(f.heading);
        // In the order first met, as the models of things on cells are.
        let slot = free_models.get_or_insert((n, e.footprint, f.heading.to_bits()), models, &mut || Model {
            shapes: shapes.clone(),
            footprint: e.footprint,
            turn: 0,
            heading,
            pose: None,
            skin_cell: 0.0,
        });
        let height = models[slot].height();
        instances.push(Instance {
            entity: Some(e.id),
            part: Part::Shape(shapes[0].kind),
            cell,
            enabled: e.enabled,
            mesh: Mesh::Model(slot as u32),
            pos: [x - half, y - half, z],
            size: [2.0 * half, 2.0 * half, height],
            color: Rgba::WHITE,
            top: Rgba::WHITE,
            layer: 0,
            seq,
            texture: 0,
            skin_base: u32::MAX,
        });
        top = z + height;
    }
    cards_of(e, cell, [x, y, top], seq, cards);
}

#[cfg(feature = "district")]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn push_traffic_model(
    key: (u32, [i32; 2], u64),
    shapes: &Arc<[rwgpuengine_data::ShapeDef]>,
    footprint: [i32; 2],
    heading: f64,
    x: f32,
    y: f32,
    z: f32,
    half: f32,
    seq: &mut u32,
    instances: &mut Vec<Instance>,
    models: &mut Vec<Model>,
    free_models: &mut FreeModels,
) {
    let slot = free_models.get_or_insert(key, models, &mut || Model {
        shapes: shapes.clone(),
        footprint,
        turn: 0,
        heading: Some(heading),
        pose: None,
        skin_cell: 0.0,
    });
    let height = models[slot].height();
    *seq += 1;
    instances.push(Instance {
        entity: None,
        part: Part::Shape(shapes[0].kind),
        cell: [x.round() as i32, y.round() as i32],
        enabled: true,
        mesh: Mesh::Model(slot as u32),
        pos: [x - half, y - half, z],
        size: [2.0 * half, 2.0 * half, height],
        color: Rgba::WHITE,
        top: Rgba::WHITE,
        layer: 0,
        seq: *seq,
        texture: 0,
        skin_base: u32::MAX,
    });
}

/// Active street traffic cars, pedestrians and live crossing signals (ADR 0040).
/// Culled to the camera's draw bands (`260 m` cars, `160 m` people, `90 m` signals)
/// and instanced via `free_models` so grid traffic shares ~20 baked models.
#[cfg(feature = "district")]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn traffic_things(
    world: &World,
    eye: [f64; 3],
    seq: &mut u32,
    instances: &mut Vec<Instance>,
    models: &mut Vec<Model>,
    free_models: &mut FreeModels,
    #[cfg(feature = "look")] skin_bones: &mut Vec<crate::skin::BoneMat>,
    #[cfg(feature = "look")] skel_cache: &mut [Option<Option<crate::skin::Skeleton>>],
) {
    let (Some(dw), Some(traffic)) = (world.district.as_deref(), world.traffic.as_ref()) else { return };
    let cell = world.cell.max(1e-6);

    // 1. Active traffic cars within the Full band (260 m).
    let car_reach2 = 260.0 * 260.0;
    let car_fp = traffic.car_footprint;
    let car_half = crate::model::free_half(car_fp) as f32;
    for car in &traffic.cars {
        if car.handed_over.is_some() {
            continue;
        }
        let lane = &dw.lanes[car.lane as usize];
        let p = lane.point_at(car.s);
        let (dx, dy) = (p[0] - eye[0], p[1] - eye[1]);
        if dx * dx + dy * dy > car_reach2 {
            continue;
        }
        let n = traffic.car_shapes[usize::from(car.palette) % traffic.car_shapes.len()];
        let Some(shapes) = world.shapes.get(n as usize) else { continue };
        push_traffic_model(
            (n, car_fp, lane.heading.to_bits()),
            shapes,
            car_fp,
            lane.heading,
            (p[0] / cell) as f32,
            (p[1] / cell) as f32,
            0.0,
            car_half,
            seq,
            instances,
            models,
            free_models,
        );
    }

    // 2. Active pedestrians on pavements within 160 m.
    let person_reach2 = 160.0 * 160.0;
    let person_fp = traffic.person_footprint;
    let person_half = crate::model::free_half(person_fp) as f32;
    let kerb_z = (rwgpuengine_data::district::KERB / cell) as f32;
    let time_s = world.frame as f64 * world.step_seconds;
    for person in &traffic.people {
        if person.handed_over.is_some() {
            continue;
        }
        let lane = &dw.lanes[person.lane as usize];
        let p = lane.pavement_point_at(person.s);
        let (dx, dy) = (p[0] - eye[0], p[1] - eye[1]);
        if dx * dx + dy * dy > person_reach2 {
            continue;
        }
        let n = traffic.person_shapes[usize::from(person.palette) % traffic.person_shapes.len()];
        let Some(shapes) = world.shapes.get(n as usize) else { continue };
        let px = (p[0] / cell) as f32;
        let py = (p[1] / cell) as f32;
        #[cfg(feature = "look")]
        if let Some(skel) = cached_skeleton(skel_cache, n, shapes, person_fp) {
            let slot = free_models.get_or_insert((n, person_fp, u64::MAX), models, &mut || Model {
                shapes: shapes.clone(),
                footprint: person_fp,
                turn: 0,
                heading: None,
                pose: None,
                skin_cell: cell as f32,
            });
            let skin_base = if person.v > 0.05 {
                crate::skin::pose_walk_into(
                    skel,
                    person.walk_phase / crate::skin::STRIDE_METRES,
                    lane.heading,
                    skin_bones,
                )
            } else {
                crate::skin::pose_idle_into(skel, time_s + f64::from(person.id) * 0.7, lane.heading, skin_bones)
            };
            let height = models[slot].height();
            *seq += 1;
            instances.push(Instance {
                entity: None,
                part: Part::Shape(shapes[0].kind),
                cell: [px.round() as i32, py.round() as i32],
                enabled: true,
                mesh: Mesh::Model(slot as u32),
                pos: [px, py, kerb_z],
                size: [2.0 * person_half, 2.0 * person_half, height],
                color: Rgba::WHITE,
                top: Rgba::WHITE,
                layer: 0,
                seq: *seq,
                texture: 0,
                skin_base,
            });
            continue;
        }
        let _ = time_s;
        push_traffic_model(
            (n, person_fp, lane.heading.to_bits()),
            shapes,
            person_fp,
            lane.heading,
            px,
            py,
            kerb_z,
            person_half,
            seq,
            instances,
            models,
            free_models,
        );
    }

    // 3. Dynamic glowing traffic signal lenses on Band::Near blocks (matching Crossing::green).
    let def = &dw.def;
    let [nx, ny] = def.blocks;
    let [px, py] = def.pitch();
    let [bw, bh] = def.block;
    let pav = def.pavement;
    let near_r = rwgpuengine_data::template::OPEN_WORLD_BANDS[0];
    let bx0 = (((eye[0] - near_r) / px).floor() as i64).clamp(0, i64::from(nx)) as u32;
    let bx1 = (((eye[0] + near_r) / px).floor() as i64 + 1).clamp(0, i64::from(nx)) as u32;
    let by0 = (((eye[1] - near_r) / py).floor() as i64).clamp(0, i64::from(ny)) as u32;
    let by1 = (((eye[1] + near_r) / py).floor() as i64 + 1).clamp(0, i64::from(ny)) as u32;
    let sig_fp = [1, 1];
    let sig_half = crate::model::free_half(sig_fp) as f32;
    let mut red_shapes: Option<Arc<[rwgpuengine_data::ShapeDef]>> = None;
    let mut green_shapes: Option<Arc<[rwgpuengine_data::ShapeDef]>> = None;
    for by in by0..by1 {
        for bx in bx0..bx1 {
            let blo = [f64::from(bx) * px, f64::from(by) * py];
            let bhi = [blo[0] + px, blo[1] + py];
            if rwgpuengine_data::district::band_for(eye, blo, bhi, rwgpuengine_data::template::OPEN_WORLD_BANDS)
                != Some(rwgpuengine_data::district::Band::Near)
            {
                continue;
            }
            let lo = def.block_lo(bx, by);
            let (x0, y0, x1, y1) = (lo[0] - pav, lo[1] - pav, lo[0] + bw + pav, lo[1] + bh + pav);
            let corners: [([f64; 2], f64, u32, u8); 4] = [
                ([x0, y0], 0.0, by * (nx + 1) + bx, 0),
                ([x1, y0], 90.0, by * (nx + 1) + (bx + 1), 1),
                ([x1, y1], 180.0, (by + 1) * (nx + 1) + (bx + 1), 0),
                ([x0, y1], 270.0, (by + 1) * (nx + 1) + bx, 1),
            ];
            for (at, yaw, cid, phase) in corners {
                let Some(crossing) = dw.crossings.get(cid as usize) else { continue };
                let is_green = crossing.green(world.frame, traffic.green_frames, phase);
                let (s, c) = rwgpuengine_core::math::sin_cos_deg64(yaw);
                // Local (0.40, 0.57) sits 1 cm proud of the signal head's -x face.
                let wx = at[0] + 0.40 * c - 0.57 * s;
                let wy = at[1] + 0.40 * s + 0.57 * c;
                let key_id = if is_green { u32::MAX } else { u32::MAX - 1 };
                let shapes = if is_green {
                    green_shapes.get_or_insert_with(|| signal_lens_shapes(true))
                } else {
                    red_shapes.get_or_insert_with(|| signal_lens_shapes(false))
                };
                push_traffic_model(
                    (key_id, sig_fp, yaw.to_bits()),
                    shapes,
                    sig_fp,
                    yaw,
                    (wx / cell) as f32,
                    (wy / cell) as f32,
                    kerb_z,
                    sig_half,
                    seq,
                    instances,
                    models,
                    free_models,
                );
            }
        }
    }
}

#[cfg(feature = "district")]
#[inline(never)]
fn signal_lens_shapes(green: bool) -> Arc<[rwgpuengine_data::ShapeDef]> {
    let red_c = Rgba::parse_hex(if green { "#3a1210" } else { "#ff2a1a" }).unwrap();
    let green_c = Rgba::parse_hex(if green { "#20ff6a" } else { "#0c3a1c" }).unwrap();
    let mk = |z: f32, color: Rgba, glow: f32| rwgpuengine_data::ShapeDef {
        kind: rwgpuengine_data::ShapeKind::Box,
        at: [0.47, 0.42, z],
        size: [0.04, 0.16, 0.16],
        color,
        turn: 0,
        source: 0,
        more: Some(Arc::new(rwgpuengine_data::ShapeMore {
            angle: 0.0,
            axis: rwgpuengine_data::Axis::Z,
            top: 0.0,
            outline: Vec::new(),
            sections: Vec::new(),
            mirror: 0,
            glass: false,
            parts: Vec::new(),
            texture: 0,
            glow,
        })),
    };
    Arc::from(vec![mk(3.92, red_c, if green { 0.0 } else { 5.0 }), mk(3.42, green_c, if green { 5.0 } else { 0.0 })])
}

/// An entity's sprite and label, standing at `anchor`.
#[inline(never)]
fn cards_of(e: &rwgpuengine_sim::Entity, cell: [i32; 2], anchor: [f32; 3], seq: u32, cards: &mut Vec<Card>) {
    {
        if let Some(s) = &e.sprite {
            // The sprite stands on the anchor: bottom edge there, centered.
            cards.push(Card {
                entity: e.id,
                part: Part::Sprite,
                cell,
                enabled: e.enabled,
                anchor,
                origin: [-s.size[0] / 2.0 + s.offset[0], -s.size[1] + s.offset[1]],
                color: s.color,
                body: CardBody::Sprite(*s),
                lift: LIFT_SPRITE,
                seq,
            });
        }
        if let (Some(l), Some(text)) = (&e.label, e.label_text()) {
            let scale = l.scale.max(1) as i32;
            let [w, h] = rwgpuengine_data::font::text_size(&text).map(|v| v * scale);
            cards.push(Card {
                entity: e.id,
                part: Part::Label,
                cell,
                enabled: e.enabled,
                anchor,
                origin: [-(w as f32) / 2.0 + l.offset[0], -(h as f32) + l.offset[1]],
                color: l.color,
                body: CardBody::Text { glyphs: draw::glyphs(&text, scale), scale },
                lift: LIFT_LABEL,
                seq,
            });
        }
    }
}
