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

use std::collections::BTreeMap;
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
    /// `None` for ground cells.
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
}

/// The look a frame is drawn with (ADR 0037): only in an open world's scene
/// with a `[look]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The hour of the day, 0 to 24.
    pub hour: f32,
    /// Metres a cell: textures repeat and lamps reach in metres.
    pub cell: f32,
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
}

impl RenderList {
    /// Turn the parts of every model that has them (ADR 0036): each part
    /// `pose` names, by its degrees about its pivot. The names no model has
    /// are returned, so a command can say so.
    pub fn pose(&mut self, pose: &crate::model::Pose) -> Vec<String> {
        let pose = std::sync::Arc::new(pose.clone());
        let mut seen = vec![false; pose.0.len()];
        for m in &mut self.models {
            let has = |name: &str| m.shapes.iter().any(|s| s.more().parts.iter().any(|p| &*p.name == name));
            let mut any = false;
            for (k, (name, _)) in pose.0.iter().enumerate() {
                if has(name) {
                    seen[k] = true;
                    any = true;
                }
            }
            if any {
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
    #[cfg(feature = "district")]
    {
        build_with_stream(world, view, camera, include_disabled, None)
    }
    #[cfg(not(feature = "district"))]
    {
        build_inner(world, view, camera, include_disabled, Vec::new())
    }
}

/// Build the list using a persistent [`DistrictStream`](crate::DistrictStream)
/// so district block chunks stay cached across frames and drop when out of reach.
#[cfg(feature = "district")]
pub fn build_with_stream(
    world: &World,
    view: &View,
    camera: &Camera,
    include_disabled: bool,
    stream: Option<&mut crate::district::DistrictStream>,
) -> RenderList {
    let chunks = if world.district.is_some() {
        let proj = Projector::new(view, camera);
        let eye = proj.eye().unwrap_or([f64::from(camera.center[0]), f64::from(camera.center[1]), 0.0]);
        match stream {
            Some(s) => s.stream(world, eye, &Light::DEFAULT),
            None => crate::district::DistrictStream::default().stream(world, eye, &Light::DEFAULT),
        }
    } else {
        if let Some(s) = stream {
            s.stream(world, [0.0; 3], &Light::DEFAULT);
        }
        Vec::new()
    };
    build_inner(world, view, camera, include_disabled, chunks)
}

fn build_inner(
    world: &World,
    view: &View,
    camera: &Camera,
    include_disabled: bool,
    chunks: Vec<ChunkRef>,
) -> RenderList {
    let _ = Projector::new; // used when feature = "district" is enabled
    let mut instances = Vec::new();
    let mut cards = Vec::new();
    if let Some(g) = &world.ground {
        for y in 0..g.size[1] {
            for x in 0..g.size[0] {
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
                    size: [1.0, 1.0, 0.0],
                    color,
                    top: color,
                    layer: 0,
                    seq: 0,
                    texture: t.texture,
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
    let mut seq = 0;
    for e in &world.entities {
        if !draw::in_world(e) || !(e.enabled || include_disabled) {
            continue;
        }
        seq += 1;
        if e.free.is_some() {
            free_thing(world, e, seq, &mut instances, &mut cards, &mut models, &mut free_models);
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
                Arc::ptr_eq(&m.shapes, shapes) && m.footprint == e.footprint && m.turn == turn && m.heading.is_none()
            };
            if !models.get(*slot as usize).is_some_and(fits) {
                *slot = models.iter().position(fits).unwrap_or_else(|| {
                    models.push(Model {
                        shapes: shapes.clone(),
                        footprint: e.footprint,
                        turn,
                        heading: None,
                        pose: None,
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
    RenderList {
        view: *view,
        camera: *camera,
        light: Light::DEFAULT,
        instances,
        cards,
        overlay: draw::overlay(world, include_disabled),
        models,
        chunks,
        look: view.look.map(|l| Look { hour: l.hour_at(world.frame), cell: l.cell }),
    }
}

/// A free thing (ADR 0035): its shapes as a model turned to its heading,
/// in the square about its point that holds them at every heading, and its
/// sprite and label standing on its point.
/// A free model's slot by its shape list, its footprint and its heading's bits.
type FreeModels = BTreeMap<(u32, [i32; 2], u64), usize>;

fn free_thing(
    world: &World,
    e: &rwgpuengine_sim::Entity,
    seq: u32,
    instances: &mut Vec<Instance>,
    cards: &mut Vec<Card>,
    models: &mut Vec<Model>,
    free_models: &mut FreeModels,
) {
    let Some(f) = &e.free else { return };
    let [x, y, z] = e.pos;
    let cell = e.cell();
    let mut top = z;
    if let Some((n, shapes)) = e.shapes.and_then(|n| Some((n, world.shapes.get(n as usize)?))) {
        let heading = Some(f.heading);
        // In the order first met, as the models of things on cells are.
        let slot = *free_models.entry((n, e.footprint, f.heading.to_bits())).or_insert_with(|| {
            models.push(Model { shapes: shapes.clone(), footprint: e.footprint, turn: 0, heading, pose: None });
            models.len() - 1
        });
        let half = crate::model::free_half(e.footprint) as f32;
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
        });
        top = z + height;
    }
    cards_of(e, cell, [x, y, top], seq, cards);
}

/// An entity's sprite and label, standing at `anchor`.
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
