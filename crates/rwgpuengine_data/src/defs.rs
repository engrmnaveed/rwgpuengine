//! Typed definitions decoded from validated tables.
//!
//! These are plain data: what the files say, with defaults applied. The
//! simulation builds its world from them; nothing here changes at runtime.

use std::sync::Arc;

use rwgpuengine_core::color::Rgba;
use rwgpuengine_core::diag::{SourceFile, Span};

use crate::node::{Node, NodeKind, Table};
use crate::schema::{self, Fields};

/// Abstract input actions. Keyboards, touch and scripts all map onto these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Cancel,
}

impl Action {
    pub const ALL: [Action; 6] =
        [Action::Up, Action::Down, Action::Left, Action::Right, Action::Confirm, Action::Cancel];
    /// Directions in the order movers check them when several are held.
    pub const DIRECTIONS: [Action; 4] = [Action::Up, Action::Down, Action::Left, Action::Right];

    pub fn name(self) -> &'static str {
        match self {
            Action::Up => "up",
            Action::Down => "down",
            Action::Left => "left",
            Action::Right => "right",
            Action::Confirm => "confirm",
            Action::Cancel => "cancel",
        }
    }

    pub fn parse(s: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.name() == s)
    }

    /// Bit in an action mask (used by the web player's C ABI).
    pub fn bit(self) -> u32 {
        1 << (self as u32)
    }

    /// Grid step for direction actions: up = -y, down = +y, left = -x, right = +x.
    pub fn delta(self) -> Option<(i32, i32)> {
        match self {
            Action::Up => Some((0, -1)),
            Action::Down => Some((0, 1)),
            Action::Left => Some((-1, 0)),
            Action::Right => Some((1, 0)),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct ProjectDef {
    pub name: String,
    pub engine: Option<String>,
    pub main_scene: String,
    pub display: DisplayDef,
    pub iso: IsoDef,
    pub sim: SimDef,
    /// The template it is made from (`[project] template`).
    pub template: String,
}

impl ProjectDef {
    /// Is it an open world, whose scenes may have a `[look]` (ADR 0037)?
    pub fn open_world(&self) -> bool {
        self.template == "open-world"
    }
}

/// As derived, with `template` only where it is not the grid builder: the
/// loader's oracle pins hash this text.
impl std::fmt::Debug for ProjectDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("ProjectDef");
        d.field("name", &self.name).field("engine", &self.engine).field("main_scene", &self.main_scene);
        d.field("display", &self.display).field("iso", &self.iso).field("sim", &self.sim);
        if self.template != schema::TEMPLATES[0] {
            d.field("template", &self.template);
        }
        d.finish()
    }
}

/// Tone curve for bright light in `[look]` (ADR 0037, ADR 0041).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LookCurve {
    /// Hill's fit of the ACES curve with the hour's exposure.
    #[default]
    Aces,
    /// Simple `x / (1 + x)` curve without exposure.
    Reinhard,
}

impl LookCurve {
    pub fn parse(s: &str) -> Option<LookCurve> {
        match s {
            "aces" => Some(LookCurve::Aces),
            "reinhard" => Some(LookCurve::Reinhard),
            _ => None,
        }
    }
}

/// A scene's `[look]` (ADR 0037, ADR 0041, ADR 0042).
#[derive(Clone, Copy, PartialEq)]
pub struct LookDef {
    /// The hour the scene starts at, 0 to 24.
    pub hour: f32,
    /// Minutes of the day a second of steps takes.
    pub minutes_per_second: f32,
    /// Hour of sunrise (default 6.0).
    pub sunrise: f32,
    /// Hour of sunset (default 18.0).
    pub sunset: f32,
    /// Half-size corner shadow (ambient occlusion).
    pub ao: bool,
    /// Procedural cloud cover (0 = off, 0..=1).
    pub clouds: f32,
    /// Bloom glow strength around bright lights (0 = off, 0..=2).
    pub bloom: f32,
    /// Display tone curve for bright light.
    pub curve: LookCurve,
    /// Wet ground after rain (0 = dry, 0..=1).
    pub wet: f32,
    /// Screen-space reflections of the street in glass and wet ground.
    pub reflect: bool,
    /// Shadow-filling light (ground bounce, sky boost in shadow, sun-ward haze).
    pub light: bool,
    /// Where the table is written.
    pub span: Span,
}

impl std::fmt::Debug for LookDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Print part-2, part-3 and sun-schedule fields only when non-default so earlier corpus pins hold unchanged.
        let mut d = f.debug_struct("LookDef");
        d.field("hour", &self.hour).field("minutes_per_second", &self.minutes_per_second);
        if (self.sunrise - 6.0).abs() >= 1e-6 {
            d.field("sunrise", &self.sunrise);
        }
        if (self.sunset - 18.0).abs() >= 1e-6 {
            d.field("sunset", &self.sunset);
        }
        if self.ao {
            d.field("ao", &self.ao);
        }
        if self.clouds != 0.0 {
            d.field("clouds", &self.clouds);
        }
        if self.bloom != 0.0 {
            d.field("bloom", &self.bloom);
        }
        if self.curve != LookCurve::Aces {
            d.field("curve", &self.curve);
        }
        if self.wet != 0.0 {
            d.field("wet", &self.wet);
        }
        if self.reflect {
            d.field("reflect", &self.reflect);
        }
        if !self.light {
            d.field("light", &self.light);
        }
        d.field("span", &self.span).finish()
    }
}

/// Kind of block in a `[district]` (ADR 0039).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ZoneKind {
    Rowhouses = 0,
    Shops = 1,
    Offices = 2,
    Park = 3,
}

impl ZoneKind {
    pub fn name(self) -> &'static str {
        match self {
            ZoneKind::Rowhouses => "rowhouses",
            ZoneKind::Shops => "shops",
            ZoneKind::Offices => "offices",
            ZoneKind::Park => "park",
        }
    }

    pub fn parse(s: &str) -> Option<ZoneKind> {
        match s {
            "rowhouses" => Some(ZoneKind::Rowhouses),
            "shops" => Some(ZoneKind::Shops),
            "offices" => Some(ZoneKind::Offices),
            "park" => Some(ZoneKind::Park),
            _ => None,
        }
    }
}

/// One `[[zone]]` rectangle of blocks (`from..=to`, inclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneDef {
    /// Building/park zone kind applied to blocks in this rectangle.
    pub kind: ZoneKind,
    /// Inclusive low block coordinate `[bx, by]` (0-indexed).
    pub from: [u32; 2],
    /// Inclusive high block coordinate `[bx, by]` (0-indexed).
    pub to: [u32; 2],
}

/// A named ground point in metres (`[[point]]`).
#[derive(Clone, Debug, PartialEq)]
pub struct PointDef {
    /// Unique point name referenced by `[[road]] points`.
    pub name: String,
    /// Ground position `[x, y]` in metres.
    pub at: [f64; 2],
}

/// A road as a polyline through named `[[point]]`s (`[[road]]`).
#[derive(Clone, Debug, PartialEq)]
pub struct RoadDef {
    /// Display name of the bent road.
    pub name: String,
    /// Indices into [`DistrictDef::points`] (at least 2).
    pub points: Vec<usize>,
    /// Carriageway width in metres.
    pub width: f64,
    /// Pavement width on each side in metres.
    pub pavement: f64,
}

/// A named lot reserved for the game's own entities (`[[lot]]`).
#[derive(Clone, Debug, PartialEq)]
pub struct LotDef {
    /// Unique name used to look up this lot via `DistrictWorld::empty_lot`.
    pub name: String,
    /// Block coordinate `[bx, by]` containing the lot.
    pub block: [u32; 2],
    /// Lot slot index within that block (`0..` around the block's perimeter).
    pub index: u32,
    /// When `true`, suppresses the procedural building so game prefabs sit here.
    pub empty: bool,
}

/// A district plan (`[district]`, `[[zone]]`, `[[point]]`, `[[road]]`, `[[lot]]`; ADR 0039).
#[derive(Clone, PartialEq)]
pub struct DistrictDef {
    /// Display name of the district.
    pub name: String,
    /// Deterministic RNG seed controlling building widths, heights, colours, and door layouts.
    pub seed: u64,
    /// Grid dimensions `[columns, rows]` in blocks.
    pub blocks: [u32; 2],
    /// Interior buildable size `[width, depth]` of one block in metres (excluding streets).
    pub block: [f64; 2],
    /// Grid street width (carriageway + both pavements) in metres.
    pub street: f64,
    /// Pavement strip width along each block edge in metres.
    pub pavement: f64,
    /// Zone coordinates wrap modulo `repeat` (defaults to `blocks`).
    pub repeat: [u32; 2],
    /// Grid street names: `blocks[1] + 1` east-west streets (south to north), then `blocks[0] + 1` north-south streets (west to east).
    pub streets: Vec<String>,
    /// Zone rectangles (`[[zone]]`); later rectangles override earlier ones on overlap.
    pub zones: Vec<ZoneDef>,
    /// Named ground points (`[[point]]`) referenced by bent roads.
    pub points: Vec<PointDef>,
    /// Bent polyline roads (`[[road]]`) laid across the grid.
    pub roads: Vec<RoadDef>,
    /// Reserved game-owned lots (`[[lot]]`), e.g. empty yards or depots.
    pub lots: Vec<LotDef>,
    /// Source span of the `[district]` table in the scene file.
    pub span: Span,
}

impl std::fmt::Debug for DistrictDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Print `lots` only when non-empty so earlier corpus pins hold unchanged.
        let mut d = f.debug_struct("DistrictDef");
        d.field("name", &self.name)
            .field("seed", &self.seed)
            .field("blocks", &self.blocks)
            .field("block", &self.block)
            .field("street", &self.street)
            .field("pavement", &self.pavement)
            .field("repeat", &self.repeat)
            .field("streets", &self.streets)
            .field("zones", &self.zones)
            .field("points", &self.points)
            .field("roads", &self.roads);
        if !self.lots.is_empty() {
            d.field("lots", &self.lots);
        }
        d.field("span", &self.span).finish()
    }
}

impl DistrictDef {
    /// Distance between consecutive block origins [x, y], in metres.
    pub fn pitch(&self) -> [f64; 2] {
        [self.block[0] + self.street, self.block[1] + self.street]
    }

    /// Total district size [x, y], in metres.
    pub fn size(&self) -> [f64; 2] {
        let p = self.pitch();
        [f64::from(self.blocks[0]) * p[0], f64::from(self.blocks[1]) * p[1]]
    }

    /// Low corner [x, y] of block `(bx, by)`'s lots, in metres.
    pub fn block_lo(&self, bx: u32, by: u32) -> [f64; 2] {
        let p = self.pitch();
        [f64::from(bx) * p[0] + self.street * 0.5, f64::from(by) * p[1] + self.street * 0.5]
    }

    /// Zone of block `(bx, by)`.
    pub fn zone(&self, bx: u32, by: u32) -> ZoneKind {
        let x = bx % self.repeat[0].max(1);
        let y = by % self.repeat[1].max(1);
        self.zones
            .iter()
            .rev()
            .find(|z| x >= z.from[0] && x <= z.to[0] && y >= z.from[1] && y <= z.to[1])
            .map_or(ZoneKind::Rowhouses, |z| z.kind)
    }

    /// Name of east-west grid street `iy` (`0..=blocks[1]`, north to south at
    /// `y = iy * pitch[1]`), from `[district] streets`.
    pub fn ew_street_name(&self, iy: u32) -> Option<&str> {
        self.streets.get(iy as usize).map(String::as_str)
    }

    /// Name of north-south grid street `ix` (`0..=blocks[0]`, west to east at
    /// `x = ix * pitch[0]`), following the `blocks[1] + 1` east-west names in
    /// `[district] streets`.
    pub fn ns_street_name(&self, ix: u32) -> Option<&str> {
        let offset = (self.blocks[1] as usize).saturating_add(1);
        self.streets.get(offset.saturating_add(ix as usize)).map(String::as_str)
    }

    /// Deterministic hash of the plan's geometry and rules.
    pub fn hash(&self) -> u64 {
        let mut h = rwgpuengine_core::hash::Hasher64::new();
        h.u64(self.seed)
            .u32(self.blocks[0])
            .u32(self.blocks[1])
            .f64(self.block[0])
            .f64(self.block[1])
            .f64(self.street)
            .f64(self.pavement)
            .u32(self.repeat[0])
            .u32(self.repeat[1]);
        h.u64(self.zones.len() as u64);
        for z in &self.zones {
            h.u8(z.kind as u8).u32(z.from[0]).u32(z.from[1]).u32(z.to[0]).u32(z.to[1]);
        }
        h.u64(self.points.len() as u64);
        for p in &self.points {
            h.str(&p.name).f64(p.at[0]).f64(p.at[1]);
        }
        h.u64(self.roads.len() as u64);
        for r in &self.roads {
            h.str(&r.name).f64(r.width).f64(r.pavement).u64(r.points.len() as u64);
            for &i in &r.points {
                h.u64(i as u64);
            }
        }
        if !self.lots.is_empty() {
            h.u64(self.lots.len() as u64);
            for l in &self.lots {
                h.str(&l.name).u32(l.block[0]).u32(l.block[1]).u32(l.index).bool(l.empty);
            }
        }
        h.finish()
    }

    /// Name of a reserved empty lot at `(block, index)`, if any.
    pub fn empty_lot_name(&self, block: [u32; 2], index: u32) -> Option<&str> {
        self.lots.iter().find(|l| l.empty && l.block == block && l.index == index).map(|l| l.name.as_str())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DisplayDef {
    pub width: u32,
    pub height: u32,
    pub background: Rgba,
}

#[derive(Clone, Copy, Debug)]
pub struct IsoDef {
    pub tile_width: i32,
    pub tile_height: i32,
    pub z_height: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct SimDef {
    pub tick_rate: u32,
    pub seed: u64,
}

/// Traffic and pedestrians on a district's road network (`[traffic]`, ADR 0040).
#[derive(Clone, Debug, PartialEq)]
pub struct TrafficDef {
    /// Number of street traffic cars spawned on eligible lanes (`traffic_car_0..cars`).
    pub cars: u32,
    /// Number of pavement pedestrians spawned along lanes (`traffic_person_0..people`).
    pub people: u32,
    /// Optional prefab name supplying the traffic car model (`[[shape]]` + palettes).
    pub car_prefab: Option<String>,
    /// Optional prefab name supplying the pedestrian model (`[[shape]]` + walk parts).
    pub person_prefab: Option<String>,
    /// Traffic signal green phase duration in seconds.
    pub green_seconds: f64,
    /// Target cruising speed of street cars in metres per second.
    pub speed: f64,
    /// Base walking speed of pedestrians in metres per second.
    pub walk_speed: f64,
    /// Distance in metres around the camera within which traffic models render in full detail.
    pub near_radius: f64,
    /// Optional RNG seed override for deterministic traffic placement and turns.
    pub seed: Option<u64>,
    /// Source span of the `[traffic]` table in the scene file.
    pub span: Span,
}

impl TrafficDef {
    /// True when `name` is a runtime entity name `[traffic]` can create on
    /// handover: `traffic_car_<id>` (`0..cars`) or `traffic_person_<id>`
    /// (`0..people`), with no leading zeros.
    pub fn owns_entity_name(&self, name: &str) -> bool {
        let in_range = |rest: &str, max: u32| {
            !rest.is_empty()
                && rest.bytes().all(|b| b.is_ascii_digit())
                && (rest.len() == 1 || !rest.starts_with('0'))
                && rest.parse::<u32>().is_ok_and(|id| id < max)
        };
        name.strip_prefix("traffic_car_").is_some_and(|r| in_range(r, self.cars))
            || name.strip_prefix("traffic_person_").is_some_and(|r| in_range(r, self.people))
    }
}

#[derive(Clone)]
pub struct SceneDef {
    pub path: String,
    pub name: String,
    pub doc: Option<String>,
    pub seed: Option<u64>,
    pub camera: CameraDef,
    pub ground: Option<GroundDef>,
    pub entities: Vec<EntityDef>,
    pub connections: Vec<ConnectDef>,
    /// Prefabs named by `spawn` actions, decoded at [0, 0, 0], in first-use order.
    pub templates: Vec<EntityDef>,
    /// The systems of game code that run in this scene (`[scene] systems`).
    pub systems: Vec<String>,
    /// Where `systems` is written, for diagnostics.
    pub systems_span: Span,
    /// Metres a cell (`[scene] cell`; 1 when not written).
    pub cell: f64,
    /// The open world's look (`[look]`, ADR 0037).
    pub look: Option<LookDef>,
    /// The open world's district plan (`[district]`, ADR 0039).
    pub district: Option<Arc<DistrictDef>>,
    /// Street traffic and pedestrians on `[district]` (`[traffic]`, ADR 0040).
    pub traffic: Option<TrafficDef>,
}

/// As derived, with `systems` only where there are some: the loader's oracle
/// pins (`corpus`) hash this text, and a scene with no game code reads as it
/// always did.
impl std::fmt::Debug for SceneDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("SceneDef");
        d.field("path", &self.path)
            .field("name", &self.name)
            .field("doc", &self.doc)
            .field("seed", &self.seed)
            .field("camera", &self.camera)
            .field("ground", &self.ground)
            .field("entities", &self.entities)
            .field("connections", &self.connections)
            .field("templates", &self.templates);
        if !self.systems.is_empty() {
            d.field("systems", &self.systems).field("systems_span", &self.systems_span);
        }
        if self.cell != 1.0 {
            d.field("cell", &self.cell);
        }
        if let Some(look) = &self.look {
            d.field("look", look);
        }
        if let Some(district) = &self.district {
            d.field("district", district);
        }
        if let Some(traffic) = &self.traffic {
            d.field("traffic", traffic);
        }
        d.finish()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CameraDef {
    pub center: Option<[f32; 2]>,
    pub offset: [f32; 2],
    pub view: CameraView,
    /// Degrees turned about the vertical axis through `center`.
    pub turn: f32,
    pub zoom: f32,
}

/// How the world is projected onto the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraView {
    /// The isometric view set by `[iso]`: parallel lines stay parallel.
    Iso,
    /// A camera 30 degrees above the horizon; far things are drawn smaller.
    Perspective,
}

impl CameraView {
    pub const NAMES: &'static [&'static str] = &["iso", "perspective"];

    pub fn name(self) -> &'static str {
        match self {
            CameraView::Iso => "iso",
            CameraView::Perspective => "perspective",
        }
    }

    pub fn parse(s: &str) -> Option<CameraView> {
        match s {
            "iso" => Some(CameraView::Iso),
            "perspective" => Some(CameraView::Perspective),
            _ => None,
        }
    }
}

/// One move of the camera: a playtest's `[[input]] camera`, or a player's
/// gesture. The parts are applied together: view, then turn, zoom and pan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraMove {
    pub view: Option<CameraView>,
    /// Degrees to turn by.
    pub turn: f32,
    /// Factor to multiply the zoom by.
    pub zoom: f32,
    /// Cells [x, y] to move the center by.
    pub pan: [f32; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroundDef {
    pub size: [i32; 2],
    /// At least one. Without `map`, a single buildable terrain from `color`.
    pub terrains: Vec<TerrainDef>,
    /// Terrain index of every cell, row by row: `cells[y * size_x + x]`.
    pub cells: Vec<u8>,
    /// The ground was written as a `map` (it is then part of the state hash
    /// and of `inspect`).
    pub has_map: bool,
}

/// A kind of ground cell (`[[terrain]]`).
#[derive(Clone, PartialEq)]
pub struct TerrainDef {
    pub ch: char,
    pub name: String,
    pub color: Rgba,
    pub alt_color: Rgba,
    /// Spawned entities can be placed on it.
    pub build: bool,
    /// The texture its color tints in the open world's look (a place in
    /// `schema::TEXTURES`; 0 is plain).
    pub texture: u8,
}

/// As derived, with `texture` only where it is set: the loader's oracle pins
/// hash this text.
impl std::fmt::Debug for TerrainDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("TerrainDef");
        d.field("ch", &self.ch).field("name", &self.name).field("color", &self.color);
        d.field("alt_color", &self.alt_color).field("build", &self.build);
        if self.texture != 0 {
            d.field("texture", &self.texture);
        }
        d.finish()
    }
}

/// The place of a texture's name in `schema::TEXTURES` (0, plain, when none is written).
pub(crate) fn texture_of(name: Option<String>) -> u8 {
    name.and_then(|t| schema::TEXTURES.iter().position(|n| *n == t)).unwrap_or(0) as u8
}

impl GroundDef {
    /// Plain ground of one buildable terrain.
    pub fn plain(size: [i32; 2], color: Rgba, alt_color: Rgba) -> GroundDef {
        let terrain = TerrainDef { ch: '.', name: "ground".into(), color, alt_color, build: true, texture: 0 };
        let n = (size[0].max(0) as usize) * (size[1].max(0) as usize);
        GroundDef { size, terrains: vec![terrain], cells: vec![0; n], has_map: false }
    }

    pub fn contains(&self, c: [i32; 2]) -> bool {
        c[0] >= 0 && c[1] >= 0 && c[0] < self.size[0] && c[1] < self.size[1]
    }

    /// The terrain of a cell, `None` outside the ground.
    pub fn terrain_at(&self, c: [i32; 2]) -> Option<&TerrainDef> {
        self.terrains.get(self.terrain_index(c)? as usize)
    }

    /// The place in `terrains` of a cell's terrain, `None` outside the ground.
    pub fn terrain_index(&self, c: [i32; 2]) -> Option<u8> {
        if !self.contains(c) {
            return None;
        }
        self.cells.get(c[1] as usize * self.size[0] as usize + c[0] as usize).copied()
    }

    /// The map rows as text (`inspect`).
    pub fn rows(&self) -> Vec<String> {
        (0..self.size[1])
            .map(|y| (0..self.size[0]).map(|x| self.terrain_at([x, y]).map_or('?', |t| t.ch)).collect())
            .collect()
    }
}

/// Where a definition came from, for messages.
#[derive(Clone, Debug, Default)]
pub struct Origin {
    pub file: String,
    pub line: usize,
    pub span: Span,
}

#[derive(Clone)]
pub struct EntityDef {
    pub name: Option<String>,
    pub prefab: Option<String>,
    pub pos: [f32; 3],
    /// Cells covered along +x and +y from `pos` (at least [1, 1]).
    pub footprint: [i32; 2],
    pub enabled: bool,
    pub solid: bool,
    /// Movers push it; triggers count it.
    pub pushable: bool,
    pub tile: Option<TileDef>,
    pub block: Option<BlockDef>,
    pub sprite: Option<SpriteDef>,
    pub mover: Option<MoverDef>,
    pub patrol: Option<PatrolDef>,
    pub wander: Option<WanderDef>,
    pub trigger: Option<TriggerDef>,
    pub label: Option<LabelDef>,
    /// Drawn on the screen at this pixel (top-left) instead of in the world.
    pub screen_pos: Option<[f32; 2]>,
    /// Declared props, then one integer prop per `counts` entry.
    pub props: Vec<(String, PropValue)>,
    /// `counts`: (prop, prefab). The engine keeps each prop equal to the
    /// number of enabled copies of the prefab.
    pub counts: Vec<(String, String)>,
    /// Warning codes intended for this entity (not reported).
    pub allow: Vec<String>,
    pub origin: Origin,
    /// Its `[[shape]]` list, if it has one with shapes in it. Every entity
    /// made from one prefab shares the prefab's list.
    pub shapes: Option<Arc<[ShapeDef]>>,
    /// Quarter turns about the vertical, from +x toward +y (0 to 3).
    pub turn: u8,
    /// Its prefab's `place` rules: where a `spawn` may put a copy. Every
    /// one must hold. Decoded once per prefab and shared by its entities.
    pub place: Option<Arc<[PlaceDef]>>,
    /// `at`: it stands free, off the grid, at this point in metres (ADR 0035).
    pub at: Option<[f64; 3]>,
    /// `heading`, as written (degrees; a free thing's).
    pub heading: Option<f64>,
    /// `radius`, as written (metres; a free thing's body).
    pub radius: Option<f64>,
    /// `body`: the physics moves it (ADR 0038).
    pub body: Option<BodyDef>,
    /// `drive`: its body drives like a car (ADR 0038).
    pub drive: Option<DriveDef>,
    /// `road`: its prefab marks enabled copies as road cells for the city road graph (ADR 0046).
    #[cfg(feature = "city")]
    pub road: Option<RoadPrefabDef>,
}

/// A prefab's `road` table: marks enabled copies as road cells for the city
/// road graph (ADR 0046).
#[cfg(feature = "city")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RoadPrefabDef {
    /// Speed limit in km/h (5..=200, default 50).
    pub speed: u16,
}

/// A free thing's physical body (`body`, ADR 0038).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyDef {
    /// `length` and `width` in metres, as written: a box turned with its
    /// heading when both are; the circle of the entity's `radius` when neither.
    pub length: Option<f64>,
    pub width: Option<f64>,
    pub mass: f64,
    pub bounce: f64,
}

impl BodyDef {
    /// A box's `[length, width]`, if it is one.
    pub fn size(&self) -> Option<[f64; 2]> {
        Some([self.length?, self.width?])
    }

    /// How far it reaches from its point: half a box's diagonal, else `radius`.
    pub fn reach(&self, radius: f64) -> f64 {
        self.size().map_or(radius, |[l, w]| (l * l + w * w).sqrt() / 2.0)
    }
}

/// How a body drives (`drive`, ADR 0038): metres, seconds and degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriveDef {
    pub power: f64,
    pub brake: f64,
    pub top: f64,
    pub reverse: f64,
    pub steer: f64,
    pub grip: f64,
    pub drag: f64,
}

/// A free thing's body when its `radius` is not written, in metres.
pub const DEFAULT_RADIUS: f64 = 0.25;

/// The farthest a free thing may stand from the origin, in cells: its cells
/// stay well inside the integers.
pub const FREE_FARTHEST: f64 = (1u32 << 30) as f64;

/// The cell a point in metres lies in, with cells of `cell` metres: cell
/// [x, y] is the square whose middle is at [x, y] times `cell` (ADR 0035).
pub fn cell_of(point: [f64; 2], cell: f64) -> [i32; 2] {
    point.map(|v| (v / cell + 0.5).floor().clamp(-FREE_FARTHEST, FREE_FARTHEST) as i32)
}

/// The most cells along x, or along y, that a free body of `radius` metres
/// can touch wherever it stands: a span of `2 radius` metres lies on one cell
/// more than it is long in cells, rounded up. The body's cells are at most
/// this squared, at any `at` (the limit `FREE_BODY_CELLS` holds it).
pub fn free_side(radius: f64, cell: f64) -> i64 {
    ((2.0 * radius / cell).ceil() as i64).saturating_add(1)
}

/// The cells a free body touches, the circle of `radius` metres about `at`:
/// the lowest cell and how many along x and y.
pub fn free_cells(at: [f64; 3], radius: f64, cell: f64) -> ([i32; 2], [i32; 2]) {
    let lo = cell_of([at[0] - radius, at[1] - radius], cell);
    let hi = cell_of([at[0] + radius, at[1] + radius], cell);
    (lo, [hi[0] - lo[0] + 1, hi[1] - lo[1] + 1])
}

/// One rule of a prefab's `place`, its names as written (resolved against
/// the scene's ground and prefabs where it is spawned).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaceDef {
    /// Terrains every covered cell must be one of; empty: those with `build`.
    pub on: Vec<String>,
    /// Prefabs or terrains of which one must be beside it; empty: no rule.
    pub touching: Vec<String>,
}

/// As `#[derive(Debug)]` writes it, with the keys that came after the
/// loader's oracle (`corpus/`) only where they are set: the definition of
/// a file that does not use them reads as it did, so its pin holds.
impl std::fmt::Debug for EntityDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("EntityDef");
        d.field("name", &self.name)
            .field("prefab", &self.prefab)
            .field("pos", &self.pos)
            .field("footprint", &self.footprint)
            .field("enabled", &self.enabled)
            .field("solid", &self.solid)
            .field("pushable", &self.pushable)
            .field("tile", &self.tile)
            .field("block", &self.block)
            .field("sprite", &self.sprite)
            .field("mover", &self.mover)
            .field("patrol", &self.patrol)
            .field("wander", &self.wander)
            .field("trigger", &self.trigger)
            .field("label", &self.label)
            .field("screen_pos", &self.screen_pos)
            .field("props", &self.props)
            .field("counts", &self.counts)
            .field("allow", &self.allow)
            .field("origin", &self.origin);
        if let Some(shapes) = &self.shapes {
            d.field("shapes", shapes);
        }
        if self.turn != 0 {
            d.field("turn", &self.turn);
        }
        if let Some(place) = &self.place {
            d.field("place", place);
        }
        // Only where written: an entity on cells reads as it always did.
        if let Some(at) = &self.at {
            d.field("at", at);
        }
        if let Some(h) = &self.heading {
            d.field("heading", h);
        }
        if let Some(r) = &self.radius {
            d.field("radius", r);
        }
        if let Some(b) = &self.body {
            d.field("body", b);
        }
        if let Some(v) = &self.drive {
            d.field("drive", v);
        }
        #[cfg(feature = "city")]
        if let Some(r) = &self.road {
            d.field("road", r);
        }
        d.finish()
    }
}

impl EntityDef {
    pub fn prop(&self, name: &str) -> Option<&PropValue> {
        self.props.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    /// Its prefab's `place` rules (none: only the cells are checked).
    pub fn place_rules(&self) -> &[PlaceDef] {
        self.place.as_deref().unwrap_or(&[])
    }

    /// The prefab a `counts` prop counts, if `name` is one.
    pub fn counted(&self, name: &str) -> Option<&str> {
        self.counts.iter().find(|(k, _)| k == name).map(|(_, p)| p.as_str())
    }

    /// The grid cell the entity stands on.
    pub fn cell(&self) -> [i32; 2] {
        [round_cell(self.pos[0]), round_cell(self.pos[1])]
    }

    /// Actors are what triggers notice and what blocks other movers.
    pub fn is_actor(&self) -> bool {
        self.mover.is_some() || self.patrol.is_some() || self.wander.is_some()
    }

    /// Blocks movement like a solid (pushables do too, unless pushed).
    pub fn blocks(&self) -> bool {
        self.solid || self.pushable
    }

    /// The cells it covers along x and y as it stands: its footprint, the
    /// other way round after an odd number of quarter turns.
    pub fn covered(&self) -> [i32; 2] {
        turned_footprint(self.footprint, self.turn)
    }

    /// Every cell the entity covers, x first then y.
    pub fn cells(&self) -> Vec<[i32; 2]> {
        footprint_cells(self.cell(), self.covered())
    }
}

/// A footprint after `turn` quarter turns: `[w, h]` covers `[h, w]` cells
/// after an odd number. The cell it is counted from stays the one with the
/// lowest x and y.
pub fn turned_footprint(footprint: [i32; 2], turn: u8) -> [i32; 2] {
    if turn.is_multiple_of(2) { footprint } else { [footprint[1], footprint[0]] }
}

/// The cells of a `footprint` whose back corner (lowest x and y) is `at`;
/// none when its far edge, `at + footprint`, would pass the largest integer:
/// the last cell an entity can cover is [`LAST_CELL`] (the cell index's rule,
/// ADR 0026). The loader refuses such an entity and a spawn there is
/// refused, alike in every build (ADR 0031).
pub fn footprint_cells(at: [i32; 2], footprint: [i32; 2]) -> Vec<[i32; 2]> {
    let [w, h] = [footprint[0].max(1), footprint[1].max(1)];
    if at[0].checked_add(w).is_none() || at[1].checked_add(h).is_none() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(w as usize * h as usize);
    for dy in 0..h {
        for dx in 0..w {
            out.push([at[0] + dx, at[1] + dy]);
        }
    }
    out
}

/// The last cell, along x or y, that an entity can cover: a footprint's far
/// edge is one past it.
pub const LAST_CELL: i32 = i32::MAX - 1;

/// Round half up with exact float ops (deterministic on every platform).
pub fn round_cell(v: f32) -> i32 {
    (v + 0.5).floor() as i32
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileDef {
    pub color: Rgba,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockDef {
    pub color: Rgba,
    /// Top face color (defaults to `color`).
    pub top: Rgba,
    pub height: f32,
}

/// The solids a `[[shape]]` can be. Each fills its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShapeKind {
    Box,
    /// A gable roof: two slopes that meet in a ridge along x.
    Roof,
    /// A ramp or a lean-to roof: one slope that rises toward +x.
    Wedge,
    /// Round and upright.
    Cylinder,
    /// Round, with its point up (or a flat top: `ShapeMore::top`).
    Cone,
    /// Round all over: the solid inside its box.
    Sphere,
    /// An outline in x and z pushed through along y (`ShapeMore::outline`).
    Prism,
    /// Upright and round, with round ends.
    Capsule,
    /// Sections along x joined into one solid (`ShapeMore::sections`).
    Loft,
}

impl ShapeKind {
    pub const ALL: [ShapeKind; 9] = [
        ShapeKind::Box,
        ShapeKind::Roof,
        ShapeKind::Wedge,
        ShapeKind::Cylinder,
        ShapeKind::Cone,
        ShapeKind::Sphere,
        ShapeKind::Prism,
        ShapeKind::Capsule,
        ShapeKind::Loft,
    ];

    pub fn name(self) -> &'static str {
        schema::SHAPE_KINDS[self as usize]
    }

    pub fn parse(s: &str) -> Option<ShapeKind> {
        ShapeKind::ALL.into_iter().find(|k| k.name() == s)
    }
}

/// One `[[shape]]`: a solid in one flat color that fills the box from `at`
/// to `at + size`. `at` is counted from the corner of the entity's footprint
/// with the lowest x and y, at the entity's height. A model's groups,
/// repeats, mirrors and palettes are already counted out: each `ShapeDef` is
/// one solid.
#[derive(Clone, PartialEq)]
pub struct ShapeDef {
    pub kind: ShapeKind,
    pub at: [f32; 3],
    pub size: [f32; 3],
    pub color: Rgba,
    /// Quarter turns of the solid inside its box, from +x toward +y (0 to 3).
    pub turn: u8,
    /// What ADR 0036 added, for a shape that uses it.
    pub more: Option<Arc<ShapeMore>>,
    /// The written `[[shape]]` table of the list it comes from (a group's
    /// shapes come from the table that placed the group), for problems.
    pub source: u16,
}

/// As ADR 0029 printed a shape, with what ADR 0036 added only when a shape
/// has it (`source` is a place for problems, not part of the shape).
impl std::fmt::Debug for ShapeDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("ShapeDef");
        d.field("kind", &self.kind).field("at", &self.at).field("size", &self.size);
        d.field("color", &self.color).field("turn", &self.turn);
        if let Some(more) = &self.more {
            d.field("more", more);
        }
        d.finish()
    }
}

/// An axis of a model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    #[default]
    Z,
}

impl Axis {
    pub fn parse(s: &str) -> Option<Axis> {
        Some([Axis::X, Axis::Y, Axis::Z][schema::AXES.iter().position(|a| *a == s)?])
    }
}

/// A part of a model, as a shape's chain of parts holds it: where it turns.
#[derive(Clone, Debug, PartialEq)]
pub struct PartLink {
    pub name: Arc<str>,
    pub pivot: [f32; 3],
    pub axis: Axis,
}

/// What a shape has beyond ADR 0029's five keys (ADR 0036). Points are in
/// fractions of the shape's box, as its corners are.
#[derive(Clone, Default, PartialEq)]
pub struct ShapeMore {
    /// Degrees about `axis`, through the middle of its box, from the second
    /// axis toward the third (z: from +x toward +y, as `turn` goes).
    pub angle: f32,
    pub axis: Axis,
    /// A cone's top, as a part of its base (0: a point).
    pub top: f32,
    /// A prism's outline: corners `[x, z]`, counter-clockwise seen from -y.
    pub outline: Vec<[f32; 2]>,
    /// A loft's sections along x: each an `x` and its corners `[y, z]`,
    /// counter-clockwise seen from -x, as many in each.
    pub sections: Vec<(f32, Vec<[f32; 2]>)>,
    /// Reflected across the middle of the footprint: 1 along x, 2 along y.
    pub mirror: u8,
    /// Its material is glass (drawn as its color until the look, E7.3).
    pub glass: bool,
    /// Its part first, then the part that one hangs from, up to the body.
    pub parts: Vec<PartLink>,
    /// The open world's look (ADR 0037): the texture made by rule its color
    /// tints (a place in `schema::TEXTURES`; 0 is plain), and how brightly it
    /// shines at night.
    pub texture: u8,
    pub glow: f32,
}

/// As derived before the look (ADR 0036's pins hash this text), with
/// `texture` and `glow` only where a shape has them.
impl std::fmt::Debug for ShapeMore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("ShapeMore");
        d.field("angle", &self.angle).field("axis", &self.axis).field("top", &self.top);
        d.field("outline", &self.outline).field("sections", &self.sections).field("mirror", &self.mirror);
        d.field("glass", &self.glass).field("parts", &self.parts);
        if self.texture != 0 {
            d.field("texture", &self.texture);
        }
        if self.glow != 0.0 {
            d.field("glow", &self.glow);
        }
        d.finish()
    }
}

impl ShapeDef {
    /// What ADR 0036 added, or nothing.
    pub fn more(&self) -> &ShapeMore {
        static NONE: ShapeMore = ShapeMore {
            angle: 0.0,
            axis: Axis::Z,
            top: 0.0,
            outline: Vec::new(),
            sections: Vec::new(),
            mirror: 0,
            glass: false,
            parts: Vec::new(),
            texture: 0,
            glow: 0.0,
        };
        self.more.as_deref().unwrap_or(&NONE)
    }

    /// The box the solid reaches, turned its `angle` and reflected, in a
    /// footprint of `fw` by `fh` cells before the model turns: its lowest and
    /// highest corner. A shape with neither is its own box.
    pub fn reach(&self, fw: f32, fh: f32) -> ([f32; 3], [f32; 3]) {
        let m = self.more();
        if m.angle == 0.0 {
            // A box as ADR 0029 summed it, in single precision.
            let (mut lo, mut hi): ([f32; 3], [f32; 3]) = (self.at, std::array::from_fn(|k| self.at[k] + self.size[k]));
            for (k, side) in [(0, fw), (1, fh)] {
                if m.mirror >> k & 1 == 1 {
                    (lo[k], hi[k]) = (side - hi[k], side - lo[k]);
                }
            }
            return (lo, hi);
        }
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let (sin, cos) = rwgpuengine_core::math::sin_cos_deg64(f64::from(m.angle));
        let mid: [f64; 3] = std::array::from_fn(|k| f64::from(self.at[k]) + f64::from(self.size[k]) / 2.0);
        for c in 0..8 {
            let mut p: [f64; 3] = std::array::from_fn(|k| {
                f64::from(self.at[k]) + if c >> k & 1 == 1 { f64::from(self.size[k]) } else { 0.0 }
            });
            if m.angle != 0.0 {
                p = turn_about(p, mid, m.axis, sin, cos);
            }
            for (k, side) in [(0, fw), (1, fh)] {
                if m.mirror >> k & 1 == 1 {
                    p[k] = f64::from(side) - p[k];
                }
            }
            for k in 0..3 {
                lo[k] = lo[k].min(p[k] as f32);
                hi[k] = hi[k].max(p[k] as f32);
            }
        }
        (lo, hi)
    }
}

/// `p` turned about the line through `mid` along `axis`, by the angle whose
/// sine and cosine these are, from the second axis toward the third.
pub fn turn_about(p: [f64; 3], mid: [f64; 3], axis: Axis, sin: f64, cos: f64) -> [f64; 3] {
    let (a, b) = match axis {
        Axis::X => (1, 2),
        Axis::Y => (2, 0),
        Axis::Z => (0, 1),
    };
    let (da, db) = (p[a] - mid[a], p[b] - mid[b]);
    let mut out = p;
    out[a] = mid[a] + da * cos - db * sin;
    out[b] = mid[b] + da * sin + db * cos;
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpriteShape {
    Circle,
    Rect,
    Diamond,
}

impl SpriteShape {
    pub fn name(self) -> &'static str {
        match self {
            SpriteShape::Circle => "circle",
            SpriteShape::Rect => "rect",
            SpriteShape::Diamond => "diamond",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteDef {
    pub shape: SpriteShape,
    pub color: Rgba,
    pub size: [f32; 2],
    pub offset: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverDef {
    pub step_frames: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatrolMode {
    Loop,
    PingPong,
}

impl PatrolMode {
    pub fn name(self) -> &'static str {
        match self {
            PatrolMode::Loop => "loop",
            PatrolMode::PingPong => "pingpong",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PatrolDef {
    pub path: Vec<[i32; 2]>,
    pub step_frames: u32,
    pub mode: PatrolMode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WanderDef {
    pub step_frames: u32,
    /// Inclusive corners, normalized so min <= max.
    pub area: Option<[[i32; 2]; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TriggerDef {
    pub on_enter: String,
    pub on_exit: String,
    pub only: Option<String>,
}

/// Text drawn with the built-in pixel font.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelDef {
    /// The template, with `{prop}` placeholders.
    pub text: String,
    pub color: Rgba,
    pub scale: u32,
    pub offset: [f32; 2],
}

/// Metrics of the built-in pixel font, in font pixels (multiply by `scale`).
pub mod font {
    /// Glyph cell: 5 columns, 8 rows (row 7 holds descenders).
    pub const GLYPH_W: i32 = 5;
    pub const GLYPH_H: i32 = 8;
    /// Distance from one character to the next.
    pub const ADVANCE: i32 = 6;
    /// Distance from one line to the next.
    pub const LINE: i32 = 10;

    /// Characters the font can draw (others are drawn as a hollow box).
    pub fn supports(c: char) -> bool {
        c == '\n' || (' '..='~').contains(&c)
    }

    /// Size of the text box in font pixels: `[width, height]`.
    pub fn text_size(text: &str) -> [i32; 2] {
        let lines: Vec<&str> = text.split('\n').collect();
        let widest = lines.iter().map(|l| l.chars().count() as i32).max().unwrap_or(0);
        let w = if widest == 0 { 0 } else { widest * ADVANCE - (ADVANCE - GLYPH_W) };
        let h = lines.len() as i32 * LINE - (LINE - GLYPH_H);
        [w, h]
    }
}

/// One piece of a label template.
#[derive(Clone, Debug, PartialEq)]
pub enum LabelPart {
    Text(String),
    Prop(String),
}

/// Split a label template into literal text and `{prop}` placeholders.
/// `{{` and `}}` are literal braces. Errors describe the first problem.
pub fn parse_label(template: &str) -> Result<Vec<LabelPart>, String> {
    let mut parts = Vec::new();
    let mut lit = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                lit.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                lit.push('}');
            }
            '{' => {
                let mut name = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(c) => name.push(c),
                        None => return Err(format!("`{{{name}` is never closed; write `{{{{` for a literal brace")),
                    }
                }
                let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c));
                if !valid {
                    return Err(format!("`{{{name}}}` is not a prop name; write `{{{{` for a literal brace"));
                }
                if !lit.is_empty() {
                    parts.push(LabelPart::Text(std::mem::take(&mut lit)));
                }
                parts.push(LabelPart::Prop(name));
            }
            '}' => return Err("a single `}` must be written `}}`".to_string()),
            c => lit.push(c),
        }
    }
    if !lit.is_empty() {
        parts.push(LabelPart::Text(lit));
    }
    Ok(parts)
}

/// A value in an entity's `props` table. Its type is fixed by the declared
/// starting value.
#[derive(Clone, Debug, PartialEq)]
pub enum PropValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl PropValue {
    pub fn type_name(&self) -> &'static str {
        match self {
            PropValue::Bool(_) => "a boolean",
            PropValue::Int(_) => "an integer",
            PropValue::Float(_) => "a number",
            PropValue::Str(_) => "a string",
        }
    }

    pub fn as_num(&self) -> Option<f64> {
        match self {
            PropValue::Int(i) => Some(*i as f64),
            PropValue::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// Can a prop of this type hold `v`? Integers fit number props.
    pub fn accepts(&self, v: &PropValue) -> bool {
        matches!(
            (self, v),
            (PropValue::Bool(_), PropValue::Bool(_))
                | (PropValue::Int(_), PropValue::Int(_))
                | (PropValue::Float(_), PropValue::Float(_) | PropValue::Int(_))
                | (PropValue::Str(_), PropValue::Str(_))
        )
    }

    /// Convert `v` to this prop's type (call after [`PropValue::accepts`]).
    pub fn coerce(&self, v: &PropValue) -> PropValue {
        match (self, v) {
            (PropValue::Float(_), PropValue::Int(i)) => PropValue::Float(*i as f64),
            _ => v.clone(),
        }
    }

    /// Equal values; an integer equals the same whole number.
    pub fn same(&self, v: &PropValue) -> bool {
        match (self, v) {
            (PropValue::Int(x), PropValue::Float(y)) | (PropValue::Float(y), PropValue::Int(x)) => (*x as f64) == *y,
            _ => self == v,
        }
    }

    /// As shown in labels: `3`, `0.5`, `true`, text without quotes.
    pub fn display(&self) -> String {
        match self {
            PropValue::Bool(b) => b.to_string(),
            PropValue::Int(i) => i.to_string(),
            PropValue::Float(f) => f.to_string(),
            PropValue::Str(s) => s.clone(),
        }
    }

    /// As written in TOML: strings quoted.
    pub fn literal(&self) -> String {
        match self {
            PropValue::Str(s) => format!("{s:?}"),
            v => v.display(),
        }
    }
}

// Values game code sets (`Step::set(id, "load", 3)`).
impl From<bool> for PropValue {
    fn from(b: bool) -> PropValue {
        PropValue::Bool(b)
    }
}

impl From<i64> for PropValue {
    fn from(i: i64) -> PropValue {
        PropValue::Int(i)
    }
}

impl From<i32> for PropValue {
    fn from(i: i32) -> PropValue {
        PropValue::Int(i64::from(i))
    }
}

impl From<u32> for PropValue {
    fn from(i: u32) -> PropValue {
        PropValue::Int(i64::from(i))
    }
}

impl From<f64> for PropValue {
    fn from(f: f64) -> PropValue {
        PropValue::Float(f)
    }
}

impl From<&str> for PropValue {
    fn from(s: &str) -> PropValue {
        PropValue::Str(s.to_string())
    }
}

impl From<String> for PropValue {
    fn from(s: String) -> PropValue {
        PropValue::Str(s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectAction {
    Enable,
    Disable,
    Toggle,
    /// Add `value` to the target's number prop.
    Add,
    /// Set the target's prop to `value`.
    Set,
    /// Place a new copy of a prefab where the signal happened.
    Spawn,
}

impl ConnectAction {
    pub fn name(self) -> &'static str {
        match self {
            ConnectAction::Enable => "enable",
            ConnectAction::Disable => "disable",
            ConnectAction::Toggle => "toggle",
            ConnectAction::Add => "add",
            ConnectAction::Set => "set",
            ConnectAction::Spawn => "spawn",
        }
    }

    pub fn changes_prop(self) -> bool {
        matches!(self, ConnectAction::Add | ConnectAction::Set)
    }
}

/// Who a `[[connect]]` listens to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectFrom {
    /// One entity, by name.
    Entity(String),
    /// Every entity made from this prefab.
    Prefab(String),
    /// Taps on ground cells that hit no entity.
    Ground,
}

impl ConnectFrom {
    /// `'plate'`, `every 'coin'`, `the ground`, for messages.
    pub fn describe(&self) -> String {
        match self {
            ConnectFrom::Entity(n) => format!("'{n}'"),
            ConnectFrom::Prefab(p) => format!("every '{p}'"),
            ConnectFrom::Ground => "the ground".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ConnectDef {
    pub from: ConnectFrom,
    pub signal: String,
    /// One (`action = ...`) or several (`actions = [...]`), run in order.
    pub actions: Vec<ActionDef>,
    /// All must hold when the signal arrives (checked once, before the first action).
    pub when: Vec<ConditionDef>,
}

/// One action of a `[[connect]]`.
#[derive(Clone, PartialEq)]
pub struct ActionDef {
    pub action: ConnectAction,
    /// `None` for `spawn`; `Some("self")` targets the emitter.
    pub to: Option<String>,
    /// With add/set: the target's prop.
    pub prop: Option<String>,
    /// With add/set: the value (add defaults to 1).
    pub value: Option<PropValue>,
    /// With spawn: the prefab to place.
    pub prefab: Option<String>,
    /// With spawn: the price, paid only if the copy is placed.
    pub cost: Option<CostDef>,
    /// With spawn: how far the copy is turned (default: as its prefab is).
    pub turn: Option<TurnDef>,
}

/// As `#[derive(Debug)]` writes it, with `turn` only where it is set: an
/// action without one reads as it did before there was the key, so the pins
/// of the loader's oracle hold (see `EntityDef`).
impl std::fmt::Debug for ActionDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("ActionDef");
        d.field("action", &self.action)
            .field("to", &self.to)
            .field("prop", &self.prop)
            .field("value", &self.value)
            .field("prefab", &self.prefab)
            .field("cost", &self.cost);
        if let Some(turn) = &self.turn {
            d.field("turn", turn);
        }
        d.finish()
    }
}

/// `turn` on a spawn: a quarter turn, or where to read one when the copy is
/// placed.
#[derive(Clone, Debug, PartialEq)]
pub enum TurnDef {
    /// Quarter turns, 0 to 3.
    Fixed(u8),
    /// `{ entity = "tool", prop = "facing" }`: an integer prop, in degrees.
    Prop { entity: String, prop: String },
}

/// A number of degrees as quarter turns from +x toward +y, 0 to 3: whole
/// quarter turns count, and the number wraps (360 is 0, -90 is 270).
pub fn quarter_turns(degrees: i64) -> u8 {
    degrees.div_euclid(90).rem_euclid(4) as u8
}

/// `cost = { entity = "town", prop = "coins", amount = 3 }` on a spawn.
#[derive(Clone, Debug, PartialEq)]
pub struct CostDef {
    pub entity: String,
    pub prop: String,
    /// Int or Float, as written.
    pub amount: PropValue,
}

impl ActionDef {
    /// The target entity's name, unless it is `self` or absent.
    pub fn to_name(&self) -> Option<&str> {
        self.to.as_deref().filter(|t| *t != "self")
    }
}

/// The tables that hold a `[[connect]]`'s actions, with their spans: the
/// items of `actions`, or the [[connect]] table itself.
pub fn action_tables(t: &Table, span: Span) -> Vec<(&Table, Span)> {
    match t.get("actions").and_then(Node::as_array) {
        Some(items) => items.iter().filter_map(|n| Some((n.as_table()?, n.span))).collect(),
        None => vec![(t, span)],
    }
}

/// One `when` item.
#[derive(Clone, Debug, PartialEq)]
pub struct ConditionDef {
    /// Empty for a `reason` condition.
    pub entity: String,
    pub test: CondTest,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CondTest {
    Occupied(bool),
    Enabled(bool),
    Prop {
        prop: String,
        equals: Option<PropValue>,
        at_least: Option<f64>,
        at_most: Option<f64>,
    },
    /// A `refused` signal's reason (no entity).
    Reason(String),
    /// A refusal for `touching` whose failed rule names this (no entity).
    Missing(String),
}

impl ConditionDef {
    /// `'plate_b' occupied`, `'hud'.coins >= 3`, for messages.
    pub fn describe(&self) -> String {
        let e = &self.entity;
        match &self.test {
            CondTest::Occupied(true) => format!("'{e}' occupied"),
            CondTest::Occupied(false) => format!("'{e}' not occupied"),
            CondTest::Enabled(true) => format!("'{e}' enabled"),
            CondTest::Enabled(false) => format!("'{e}' disabled"),
            CondTest::Reason(r) => format!("reason '{r}'"),
            CondTest::Missing(m) => format!("reason 'touching', missing '{m}'"),
            CondTest::Prop { prop, equals, at_least, at_most } => {
                let mut tests = Vec::new();
                if let Some(v) = equals {
                    tests.push(format!("== {}", v.literal()));
                }
                if let Some(v) = at_least {
                    tests.push(format!(">= {v}"));
                }
                if let Some(v) = at_most {
                    tests.push(format!("<= {v}"));
                }
                format!("'{e}'.{prop} {}", tests.join(" and "))
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct PlaytestDef {
    pub path: String,
    /// File stem, e.g. `smoke` for tests/smoke.toml.
    pub name: String,
    pub doc: Option<String>,
    pub scene: Option<String>,
    /// Span of the `scene` value, for messages.
    pub scene_span: Span,
    pub frames: u64,
    pub seed: Option<u64>,
    pub inputs: Vec<InputDef>,
    pub expects: Vec<ExpectDef>,
    pub shots: Vec<ShotDef>,
    /// The parsed file, kept so later checks can point into it.
    pub src: SourceFile,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InputDef {
    pub frame: u64,
    pub kind: InputKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputKind {
    Press(Action),
    Hold(Action, u64),
    Tap(f32, f32),
    HoldTap(f32, f32, u64),
    TapCell([i32; 2]),
    Camera(CameraMove),
}

#[derive(Clone)]
pub struct ExpectDef {
    pub frame: Option<u64>,
    pub entity: Option<String>,
    pub pos: Option<[f32; 3]>,
    pub enabled: Option<bool>,
    pub solid: Option<bool>,
    pub props: Vec<(String, PropValue)>,
    /// Expected label text as shown.
    pub text: Option<String>,
    /// Count enabled entities of this prefab (at `pos`, if given).
    pub prefab: Option<String>,
    pub count: Option<u64>,
    pub event: Option<String>,
    pub signal: Option<String>,
    /// With `event = "blocked"`: solid, actor, edge, area or cooldown.
    pub reason: Option<String>,
    /// With `event = "hit"`: thing, body, edge, building, lamp, tree, traffic_car or traffic_person.
    pub against: Option<String>,
    /// With `event`: the event's other party (blocker, actor, emitter).
    pub other: Option<String>,
    /// With `event = "action"`: only actions that changed something (or not).
    pub changed: Option<bool>,
    pub at_least: u64,
    pub at_most: Option<u64>,
    /// Span of the `other` value, for messages.
    pub other_span: Span,
    /// Span of the `entity` value (or the table), for messages.
    pub span: Span,
    pub line: usize,
    /// A free thing's expected point in metres, exactly (ADR 0035).
    pub at: Option<[f64; 3]>,
    /// A free thing's expected heading in degrees, exactly.
    pub heading: Option<f64>,
    /// Expected sound name in the sound list at `frame` (ADR 0043).
    pub sound: Option<String>,
    pub volume_min: Option<f64>,
    pub volume_max: Option<f64>,
    pub pitch_min: Option<f64>,
    pub pitch_max: Option<f64>,
    /// Expected active background music track name (`""` for none).
    pub music: Option<String>,
    /// Lower bounds on numeric props of `entity`.
    pub props_at_least: Vec<(String, PropValue)>,
    /// Upper bounds on numeric props of `entity`.
    pub props_at_most: Vec<(String, PropValue)>,
    /// Minimum/maximum ground speed of `entity`'s body in m/s.
    pub speed_min: Option<f64>,
    pub speed_max: Option<f64>,
    /// Expected camera center `[x, y]`, turn in degrees, and tolerance (default 1.0).
    pub camera_center: Option<[f64; 2]>,
    pub camera_turn: Option<f64>,
    pub camera_tol: Option<f64>,
}

/// As derived, with optional newer fields only where written: the loader's
/// oracle pins hash this text.
impl std::fmt::Debug for ExpectDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("ExpectDef");
        d.field("frame", &self.frame)
            .field("entity", &self.entity)
            .field("pos", &self.pos)
            .field("enabled", &self.enabled)
            .field("solid", &self.solid)
            .field("props", &self.props)
            .field("text", &self.text)
            .field("prefab", &self.prefab)
            .field("count", &self.count)
            .field("event", &self.event)
            .field("signal", &self.signal)
            .field("reason", &self.reason)
            .field("other", &self.other)
            .field("changed", &self.changed)
            .field("at_least", &self.at_least)
            .field("at_most", &self.at_most)
            .field("other_span", &self.other_span)
            .field("span", &self.span)
            .field("line", &self.line);
        if let Some(at) = &self.at {
            d.field("at", at);
        }
        if let Some(h) = &self.heading {
            d.field("heading", h);
        }
        if let Some(s) = &self.sound {
            d.field("sound", s);
        }
        if let Some(v) = &self.volume_min {
            d.field("volume_min", v);
        }
        if let Some(v) = &self.volume_max {
            d.field("volume_max", v);
        }
        if let Some(v) = &self.pitch_min {
            d.field("pitch_min", v);
        }
        if let Some(v) = &self.pitch_max {
            d.field("pitch_max", v);
        }
        if let Some(m) = &self.music {
            d.field("music", m);
        }
        if !self.props_at_least.is_empty() {
            d.field("props_at_least", &self.props_at_least);
        }
        if !self.props_at_most.is_empty() {
            d.field("props_at_most", &self.props_at_most);
        }
        if let Some(v) = &self.speed_min {
            d.field("speed_min", v);
        }
        if let Some(v) = &self.speed_max {
            d.field("speed_max", v);
        }
        if let Some(c) = &self.camera_center {
            d.field("camera_center", c);
        }
        if let Some(t) = &self.camera_turn {
            d.field("camera_turn", t);
        }
        if let Some(tol) = &self.camera_tol {
            d.field("camera_tol", tol);
        }
        if let Some(a) = &self.against {
            d.field("against", a);
        }
        d.finish()
    }
}

#[derive(Clone)]
pub struct ShotDef {
    pub downsample: u32,
    pub frame: Option<u64>,
    pub reference: String,
    pub max_diff_pixels: u64,
    pub line: usize,
}

// Keep the corpus representation of existing full-size shots stable.
impl std::fmt::Debug for ShotDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("ShotDef");
        d.field("frame", &self.frame)
            .field("reference", &self.reference)
            .field("max_diff_pixels", &self.max_diff_pixels)
            .field("line", &self.line);
        if self.downsample != 1 {
            d.field("downsample", &self.downsample);
        }
        d.finish()
    }
}

// ---------------------------------------------------------------------------
// Decoding (tables are already validated; Fields fills in defaults)

pub(crate) fn decode_project(root: &Table) -> ProjectDef {
    let empty = Table::default();
    let p = Fields::new(root.table("project").unwrap_or(&empty), &schema::PROJECT);
    let d = Fields::new(root.table("display").unwrap_or(&empty), &schema::DISPLAY);
    let i = Fields::new(root.table("iso").unwrap_or(&empty), &schema::ISO);
    let s = Fields::new(root.table("sim").unwrap_or(&empty), &schema::SIM);
    ProjectDef {
        name: p.str("name"),
        engine: p.opt_str("engine"),
        main_scene: p.str("main_scene"),
        display: DisplayDef {
            width: d.int("width") as u32,
            height: d.int("height") as u32,
            background: d.color("background"),
        },
        iso: IsoDef {
            tile_width: i.int("tile_width") as i32,
            tile_height: i.int("tile_height") as i32,
            z_height: i.int("z_height") as i32,
        },
        sim: SimDef { tick_rate: s.int("tick_rate") as u32, seed: s.int("seed") as u64 },
        template: p.str("template"),
    }
}

/// A scene's `[look]`, from its table.
pub(crate) fn decode_look(t: &Table, span: Span) -> LookDef {
    let f = Fields::new(t, &schema::LOOK);
    LookDef {
        hour: f.num("hour") as f32,
        minutes_per_second: f.num("minutes_per_second") as f32,
        sunrise: f.num("sunrise") as f32,
        sunset: f.num("sunset") as f32,
        ao: f.bool("ao"),
        clouds: f.num("clouds") as f32,
        bloom: f.num("bloom") as f32,
        curve: f.opt_str("curve").and_then(|s| LookCurve::parse(&s)).unwrap_or(LookCurve::Aces),
        wet: f.num("wet") as f32,
        reflect: f.bool("reflect"),
        light: f.bool("light"),
        span,
    }
}

pub(crate) fn decode_camera(t: Option<&Table>) -> CameraDef {
    let empty = Table::default();
    let c = Fields::new(t.unwrap_or(&empty), &schema::CAMERA);
    CameraDef {
        center: c.opt_vec2("center"),
        offset: c.vec2("offset"),
        view: c.opt_str("view").and_then(|v| CameraView::parse(&v)).unwrap_or(CameraView::Iso),
        turn: c.num("turn") as f32,
        zoom: c.num("zoom") as f32,
    }
}

/// Plain ground from `size` and `color` (maps are built by the loader).
pub(crate) fn decode_plain_ground(t: &Table) -> GroundDef {
    let g = Fields::new(t, &schema::GROUND);
    let color = g.color("color");
    let mut ground = GroundDef::plain(g.cell("size"), color, g.opt_color("alt_color").unwrap_or(color.scale(9, 10)));
    ground.terrains[0].texture = texture_of(g.opt_str("texture"));
    ground
}

pub(crate) fn decode_terrain(t: &Table) -> TerrainDef {
    let f = Fields::new(t, &schema::TERRAIN);
    let ch = f.str("char").chars().next().unwrap_or('?');
    let color = f.color("color");
    TerrainDef {
        ch,
        name: f.opt_str("name").unwrap_or_else(|| ch.to_string()),
        color,
        alt_color: f.opt_color("alt_color").unwrap_or(color.scale(9, 10)),
        build: f.bool("build"),
        texture: texture_of(f.opt_str("texture")),
    }
}

/// A prefab's `place`: one table or a list of them; `None` without rules.
pub(crate) fn decode_place(n: Option<&Node>) -> Option<Arc<[PlaceDef]>> {
    let rules = place_rules(n);
    (!rules.is_empty()).then(|| rules.into())
}

fn place_rules(n: Option<&Node>) -> Vec<PlaceDef> {
    let rule = |t: &Table| {
        let f = Fields::new(t, &schema::PLACE);
        PlaceDef { on: f.strs("on"), touching: f.strs("touching") }
    };
    match n {
        Some(n) => match n.as_table() {
            Some(t) => vec![rule(t)],
            None => n.as_array().unwrap_or(&[]).iter().filter_map(Node::as_table).map(rule).collect(),
        },
        None => Vec::new(),
    }
}

/// A prefab's `road` table: speed limit in km/h (ADR 0046).
#[cfg(feature = "city")]
pub(crate) fn decode_prefab_road(t: Option<&Table>) -> Option<RoadPrefabDef> {
    let t = t?;
    let f = Fields::new(t, &schema::PREFAB_ROAD);
    Some(RoadPrefabDef { speed: f.int("speed").clamp(5, 200) as u16 })
}

/// Decode an entity from its merged (prefab + overrides) table. `shapes` is
/// its shape list and `place` its prefab's rules, each decoded once for
/// every entity that shares it.
pub(crate) fn decode_entity(
    t: &Table,
    pos: [f32; 3],
    origin: Origin,
    shapes: Option<Arc<[ShapeDef]>>,
    place: Option<Arc<[PlaceDef]>>,
    #[cfg(feature = "city")] road: Option<RoadPrefabDef>,
) -> EntityDef {
    let f = Fields::new(t, &schema::ENTITY);
    let comp = |key: &str| f.table(key);
    let counts: Vec<(String, String)> = f
        .table("counts")
        .map(|c| c.entries.iter().filter_map(|e| Some((e.key.clone(), e.value.as_str()?.to_string()))).collect())
        .unwrap_or_default();
    EntityDef {
        name: f.opt_str("name"),
        prefab: f.opt_str("prefab"),
        pos,
        footprint: {
            let [w, h] = f.cell("footprint");
            [w.max(1), h.max(1)]
        },
        enabled: f.bool("enabled"),
        solid: f.bool("solid"),
        pushable: f.bool("pushable"),
        tile: comp("tile").map(|t| TileDef { color: Fields::new(t, &schema::TILE).color("color") }),
        block: comp("block").map(|t| {
            let b = Fields::new(t, &schema::BLOCK);
            let color = b.color("color");
            BlockDef { color, top: b.opt_color("top").unwrap_or(color), height: b.num("height") as f32 }
        }),
        sprite: comp("sprite").map(|t| {
            let s = Fields::new(t, &schema::SPRITE);
            let shape = match s.str("shape").as_str() {
                "rect" => SpriteShape::Rect,
                "diamond" => SpriteShape::Diamond,
                _ => SpriteShape::Circle,
            };
            SpriteDef { shape, color: s.color("color"), size: s.vec2("size"), offset: s.vec2("offset") }
        }),
        mover: comp("mover")
            .map(|t| MoverDef { step_frames: Fields::new(t, &schema::MOVER).int("step_frames") as u32 }),
        patrol: comp("patrol").map(|t| {
            let p = Fields::new(t, &schema::PATROL);
            let mode = if p.str("mode") == "pingpong" { PatrolMode::PingPong } else { PatrolMode::Loop };
            PatrolDef { path: p.cells("path"), step_frames: p.int("step_frames") as u32, mode }
        }),
        wander: comp("wander").map(|t| {
            let w = Fields::new(t, &schema::WANDER);
            let cells = w.cells("area");
            let area = match cells.as_slice() {
                [a, b] => Some([[a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]]),
                _ => None,
            };
            WanderDef { step_frames: w.int("step_frames") as u32, area }
        }),
        trigger: comp("trigger").map(|t| {
            let tr = Fields::new(t, &schema::TRIGGER);
            TriggerDef { on_enter: tr.str("on_enter"), on_exit: tr.str("on_exit"), only: tr.opt_str("only") }
        }),
        label: comp("label").map(|t| {
            let l = Fields::new(t, &schema::LABEL);
            LabelDef {
                text: l.str("text"),
                color: l.color("color"),
                scale: l.int("scale") as u32,
                offset: l.vec2("offset"),
            }
        }),
        screen_pos: f.opt_vec2("screen_pos"),
        props: {
            let mut props = f.table("props").map(decode_props).unwrap_or_default();
            // A clash with a declared prop stays visible (two entries) for
            // `rwgpu check`; the declared one comes first.
            for (k, _) in &counts {
                props.push((k.clone(), PropValue::Int(0)));
            }
            props
        },
        counts,
        allow: f.strs("allow"),
        origin,
        shapes,
        turn: quarter_turns(f.int("turn")),
        place,
        at: f.opt_point("at"),
        heading: f.opt_num("heading"),
        radius: f.opt_num("radius"),
        body: comp("body").map(|t| {
            let b = Fields::new(t, &schema::BODY);
            BodyDef {
                length: b.opt_num("length"),
                width: b.opt_num("width"),
                mass: b.num("mass"),
                bounce: b.num("bounce"),
            }
        }),
        drive: comp("drive").map(|t| {
            let d = Fields::new(t, &schema::DRIVE);
            DriveDef {
                power: d.num("power"),
                brake: d.num("brake"),
                top: d.num("top"),
                reverse: d.num("reverse"),
                steer: d.num("steer"),
                grip: d.num("grip"),
                drag: d.num("drag"),
            }
        }),
        #[cfg(feature = "city")]
        road,
    }
}

pub(crate) fn decode_props(t: &Table) -> Vec<(String, PropValue)> {
    t.entries.iter().filter_map(|e| Some((e.key.clone(), scalar(&e.value)?))).collect()
}

/// A scalar node as a prop value.
pub(crate) fn scalar(n: &Node) -> Option<PropValue> {
    Some(match &n.kind {
        NodeKind::Bool(b) => PropValue::Bool(*b),
        NodeKind::Int(i) => PropValue::Int(*i),
        NodeKind::Float(f) => PropValue::Float(*f),
        NodeKind::Str(s) => PropValue::Str(s.clone()),
        _ => return None,
    })
}

pub(crate) fn decode_connect(t: &Table) -> ConnectDef {
    let c = Fields::new(t, &schema::CONNECT);
    let when = t
        .get("when")
        .and_then(Node::as_array)
        .map(|items| items.iter().filter_map(|n| n.as_table().map(decode_condition)).collect())
        .unwrap_or_default();
    let from = match (c.opt_str("from"), c.opt_str("from_prefab")) {
        (Some(f), _) if f == "ground" => ConnectFrom::Ground,
        (Some(f), _) => ConnectFrom::Entity(f),
        (None, Some(p)) => ConnectFrom::Prefab(p),
        (None, None) => ConnectFrom::Entity(String::new()),
    };
    let actions = action_tables(t, Span::default()).into_iter().map(|(a, _)| decode_action(a)).collect();
    ConnectDef { from, signal: c.str("signal"), actions, when }
}

/// One action from a [[connect]] table or an `actions` item (same keys).
pub(crate) fn decode_action(t: &Table) -> ActionDef {
    let c = Fields::new(t, &schema::ACTION);
    let action = match c.str("action").as_str() {
        "enable" => ConnectAction::Enable,
        "disable" => ConnectAction::Disable,
        "add" => ConnectAction::Add,
        "set" => ConnectAction::Set,
        "spawn" => ConnectAction::Spawn,
        _ => ConnectAction::Toggle,
    };
    let mut value = t.get("value").and_then(scalar);
    if action == ConnectAction::Add && value.is_none() {
        value = Some(PropValue::Int(1));
    }
    let cost = t.table("cost").map(|k| {
        let f = Fields::new(k, &schema::COST);
        CostDef {
            entity: f.str("entity"),
            prop: f.str("prop"),
            amount: k.get("amount").and_then(scalar).unwrap_or(PropValue::Int(0)),
        }
    });
    let turn = match t.get("turn") {
        Some(n) => match n.as_table() {
            Some(from) => {
                let f = Fields::new(from, &schema::TURN_FROM);
                Some(TurnDef::Prop { entity: f.str("entity"), prop: f.str("prop") })
            }
            None => n.as_int().map(|degrees| TurnDef::Fixed(quarter_turns(degrees))),
        },
        None => None,
    };
    ActionDef { action, to: c.opt_str("to"), prop: c.opt_str("prop"), value, prefab: c.opt_str("prefab"), cost, turn }
}

pub(crate) fn decode_condition(t: &Table) -> ConditionDef {
    let c = Fields::new(t, &schema::CONDITION);
    let test = if let Some(b) = t.bool("occupied") {
        CondTest::Occupied(b)
    } else if let Some(m) = c.opt_str("missing") {
        CondTest::Missing(m)
    } else if let Some(r) = c.opt_str("reason") {
        CondTest::Reason(r)
    } else if let Some(b) = t.bool("enabled") {
        CondTest::Enabled(b)
    } else {
        CondTest::Prop {
            prop: c.str("prop"),
            equals: t.get("equals").and_then(scalar),
            at_least: t.get("at_least").and_then(Node::as_num),
            at_most: t.get("at_most").and_then(Node::as_num),
        }
    };
    ConditionDef { entity: c.str("entity"), test }
}

pub(crate) fn decode_input(t: &Table) -> Option<InputDef> {
    let i = Fields::new(t, &schema::INPUT);
    let frame = i.int("frame") as u64;
    let kind = if let Some(a) = i.opt_str("press").and_then(|s| Action::parse(&s)) {
        InputKind::Press(a)
    } else if let Some(a) = i.opt_str("hold").and_then(|s| Action::parse(&s)) {
        InputKind::Hold(a, i.int("for") as u64)
    } else if let Some(cell) = i.opt_cell("tap_cell") {
        InputKind::TapCell(cell)
    } else if let Some(c) = t.table("camera") {
        let c = Fields::new(c, &schema::INPUT_CAMERA);
        InputKind::Camera(CameraMove {
            view: c.opt_str("view").and_then(|v| CameraView::parse(&v)),
            turn: c.num("turn") as f32,
            zoom: c.num("zoom") as f32,
            pan: c.vec2("pan"),
        })
    } else {
        let [x, y] = i.opt_vec2("tap")?;
        if t.has("for") { InputKind::HoldTap(x, y, i.int("for") as u64) } else { InputKind::Tap(x, y) }
    };
    Some(InputDef { frame, kind })
}

pub(crate) fn decode_expect(t: &Table, span: Span, line: usize) -> ExpectDef {
    let e = Fields::new(t, &schema::EXPECT);
    ExpectDef {
        frame: e.opt_int("frame").map(|v| v as u64),
        entity: e.opt_str("entity"),
        pos: e.opt_pos("pos"),
        enabled: e.table.bool("enabled"),
        solid: e.table.bool("solid"),
        props: e.table("props").map(decode_props).unwrap_or_default(),
        text: e.opt_str("text"),
        prefab: e.opt_str("prefab"),
        count: e.opt_int("count").map(|v| v as u64),
        event: e.opt_str("event"),
        signal: e.opt_str("signal"),
        reason: e.opt_str("reason"),
        against: e.opt_str("against"),
        changed: e.table.bool("changed"),
        other: e.opt_str("other"),
        at_most: e.opt_int("at_most").map(|v| v as u64),
        // An explicit at_least wins; otherwise 1, or 0 when only at_most is given.
        at_least: match (t.int("at_least"), t.has("at_most")) {
            (Some(v), _) => v as u64,
            (None, true) => 0,
            (None, false) => 1,
        },
        other_span: t.value_span("other", span),
        span: t.value_span("entity", span),
        line,
        at: e.opt_point("at"),
        heading: e.opt_num("heading"),
        sound: e.opt_str("sound"),
        volume_min: e.opt_num("volume_min"),
        volume_max: e.opt_num("volume_max"),
        pitch_min: e.opt_num("pitch_min"),
        pitch_max: e.opt_num("pitch_max"),
        music: e.opt_str("music"),
        props_at_least: e.table("props_at_least").map(decode_props).unwrap_or_default(),
        props_at_most: e.table("props_at_most").map(decode_props).unwrap_or_default(),
        speed_min: e.opt_num("speed_min"),
        speed_max: e.opt_num("speed_max"),
        camera_center: e.opt_vec2_f64("camera_center"),
        camera_turn: e.opt_num("camera_turn"),
        camera_tol: e.opt_num("camera_tol"),
    }
}

pub(crate) fn decode_shot(t: &Table, line: usize) -> ShotDef {
    let s = Fields::new(t, &schema::SHOT);
    ShotDef {
        frame: s.opt_int("frame").map(|v| v as u64),
        reference: s.str("reference"),
        max_diff_pixels: s.int("max_diff_pixels") as u64,
        downsample: s.int("downsample") as u32,
        line,
    }
}

/// Cells listed in a `cells` key, with an optional z from `pos`.
pub(crate) fn cells_of(n: &Node) -> Vec<[i32; 2]> {
    n.as_array().map(|items| items.iter().filter_map(schema::node_cell).collect()).unwrap_or_default()
}
