//! The world: entities, connections, the RNG and the event log, advanced one
//! fixed step at a time.
//!
//! The rules live in the modules below, one per responsibility; this file
//! holds the world itself, how it is built and the order of a step.
//!
//! No rule looks at every entity. Questions about space ("what stops a
//! move onto this cell?", "who stands on this plate?", "is there room?")
//! are answered from the cell index (`index.rs`, ADR 0026), which the world
//! keeps up to date as entities move, spawn and are switched on and off.
//! The index is derived: it can be rebuilt from the entities at any time and
//! is not part of the state hash. `scan.rs` holds the same questions
//! answered by looking at everything, as the definition the index is held to.

use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits::{self, Limit};
use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{EntityDef, GroundDef, SceneDef, ShapeDef};

use crate::code::Phase;
use crate::events::{Event, EventKind, EventLog};
use crate::input::InputFrame;

mod actions;
mod by_code;
mod cells;
#[cfg(feature = "city")]
pub mod city_traffic;
mod counting;
#[cfg(feature = "district")]
pub mod district;
mod entity;
mod hashing;
mod index;
#[cfg(feature = "city")]
pub mod lots;
mod movement;
mod near;
#[cfg(feature = "city")]
pub mod network;
mod payment;
#[cfg(feature = "physics")]
mod physics;
mod placement;
#[cfg(feature = "city")]
pub mod population;
mod roads;
#[cfg(feature = "city")]
pub mod routes;
mod scan;
mod signals;
mod taps;
#[cfg(feature = "district")]
pub mod traffic;
mod triggers;
mod wiring;

pub use entity::{Body, Entities, Entity, EntityMut, Free, Mover, Patrol, Trigger, Wander};
pub use index::IndexStats;
#[cfg(feature = "physics")]
pub use physics::HIT_SPEED;
pub use placement::Refusal;
pub use roads::Way;
pub use wiring::{Act, Condition, Connection, Cost, Source, Target, Turn};

use counting::Stale;
use entity::make_entity;
use index::{Index, Kind};
use signals::Pending;
use wiring::Routes;

/// Entities are numbered in scene order, starting at 0. Ids are stable for a
/// given scene file, so they can be used in scripts and tests.
pub type EntityId = u32;

/// Optional playtest counts for one `[[connect]]` in scene file order.
/// A signal reaching a list of actions counts once for the whole list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConnectionCoverage {
    /// Number of times dispatch evaluated the connection's conditions.
    pub evaluated: u64,
    /// The first action was attempted, even if refused or a no-op.
    pub fired: u64,
    /// At least one `when` condition failed.
    pub skipped: u64,
}

/// Maximum signals dispatched in one step before it is treated as a loop
/// ([`limits::SIGNALS_PER_STEP`]; the engine's limits are all there).
pub const SIGNAL_LIMIT: usize = limits::SIGNALS_PER_STEP.value as usize;

/// One new physics collision above `HIT_SPEED` during the current step,
/// readable by game code via [`Step::hits`](crate::code::Step::hits).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// The moving body involved.
    pub entity: EntityId,
    /// The other scene entity hit, if any (`None` for district buildings, posts or edge).
    pub other: Option<EntityId>,
    /// What category was hit (`"thing"`, `"body"`, `"edge"`, `"building"`, `"lamp"`, `"tree"`).
    pub against: &'static str,
    /// Impact speed into the contact, in metres a second.
    pub speed: f64,
}

/// Camera follow target requested by game code for this step (applied by
/// `Session::step`, derived and not part of the state hash).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraFollow {
    /// Ground point `[x, y]` in world units (cells).
    pub center: [f32; 2],
    /// Desired camera turn in degrees (0..360), if following heading.
    pub turn: Option<f32>,
    /// True when the followed actor moved or steered this step (swings
    /// manual look-around back behind the actor).
    pub moving: bool,
    /// Optional desired perspective distance in world units (cells).
    pub distance: Option<f32>,
    /// Optional desired perspective elevation tilt in degrees (10..=75).
    pub tilt: Option<f32>,
}

/// Cap on `World::step_hits` recorded per step so nothing unbounded can grow.
const MAX_STEP_HITS: usize = 256;

/// A limit of [`limits`] that a running world reached.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitHit {
    pub limit: &'static Limit,
    /// The first step that reached it, and the last.
    pub first: u64,
    pub last: u64,
    /// How many steps reached it.
    pub steps: u64,
    /// What the first one cut off (the `error` event's message).
    pub message: String,
}

/// The work done so far in the current step, against the step's limits.
#[derive(Clone, Debug, Default)]
struct Work {
    actions: usize,
    count_changes: usize,
    /// A limit was reached: the step dispatches nothing more.
    cut: bool,
    /// Road cells the road network's searches reached ([`limits::ROAD_CELLS_PER_STEP`]).
    road_cells: usize,
    /// The road searches reached their limit: the road network answers
    /// nothing more in this step.
    roads_cut: bool,
    /// Cells the questions "who is near" looked at ([`limits::NEAR_CELLS_PER_STEP`]).
    near_cells: usize,
    /// They reached their limit: they answer nothing more in this step.
    near_cut: bool,
    /// Contacts the physics tested ([`limits::CONTACT_TESTS_PER_STEP`]).
    // Read by the physics only: a program without it (the grid builder's web module) keeps them empty.
    #[cfg_attr(not(feature = "physics"), allow(dead_code))]
    contact_tests: usize,
    /// They reached their limit: no more collisions in this step.
    // Read by the physics only: a program without it (the grid builder's web module) keeps them empty.
    #[cfg_attr(not(feature = "physics"), allow(dead_code))]
    contacts_cut: bool,
    /// Road-graph nodes expanded by city A* route searches in this step (`E0310`).
    #[cfg(feature = "city")]
    route_nodes: usize,
    /// City route searches reached [`limits::ROUTE_NODES_PER_STEP`] (`E0310`).
    #[cfg(feature = "city")]
    routes_cut: bool,
    #[cfg(feature = "city")]
    coverage_cells: usize,
    #[cfg(feature = "city")]
    lots_visited: bool,
}

/// Game code: what the world calls at each [`Phase`] of a step
/// ([`crate::code::Game`] is the one a game gives; ADR 0034).
pub trait Systems {
    fn run(&mut self, _phase: Phase, _world: &mut World, _input: &InputFrame) {}
}

/// No custom systems (data-only projects).
#[derive(Debug, Default)]
pub struct NoSystems;
impl Systems for NoSystems {}

#[derive(Clone, Debug)]
pub struct World {
    /// Number of steps taken. Frame N is the state after N steps.
    pub frame: u64,
    pub seed: u64,
    pub rng: Rng,
    /// Every entity, in id order. Read it like a slice; change an entity
    /// through [`World::get_mut`], so that the index follows.
    pub entities: Entities,
    /// Ground size: movement is limited to 0..size on each axis.
    pub bounds: Option<[i32; 2]>,
    /// Metres a cell (`[scene] cell`): how free things' points lie on the
    /// cells (ADR 0035). Part of the world's state.
    pub cell: f64,
    /// Seconds a step takes (`1 / [sim] tick_rate`; 1/60 unless the session
    /// says): what the physics multiplies speeds by (ADR 0038).
    pub step_seconds: f64,
    /// Fixed ticks per second (`[sim] tick_rate`; 60 by default).
    tick_rate: u32,
    /// `[look]` clock `(start_hour, minutes_per_second)` when the scene has `[look]`.
    look_clock: Option<(f64, f64)>,
    /// What the physics asked the index for, kept so that a step allocates
    /// it once.
    // Read by the physics only: a program without it (the grid builder's web module) keeps them empty.
    #[cfg_attr(not(feature = "physics"), allow(dead_code))]
    near_buffer: Vec<EntityId>,
    /// The contacts of the last step and of this one, each a body and what it
    /// touched in one number, the body in the high half (two bodies: the
    /// lower id there; the ground's edge: `EntityId::MAX` in the low). Each
    /// pass notes them body by body in id order, so a pass's run is grouped
    /// by its high half, ascending: the last step's first pass is
    /// `contacts[..contacts_split]`, this step's current pass starts at
    /// `contacts_pass`. Only the event log reads them: a `hit` is a contact
    /// that was not there a step before. Not part of the state.
    // Read by the physics only: a program without it (the grid builder's web module) keeps them empty.
    #[cfg_attr(not(feature = "physics"), allow(dead_code))]
    contacts: Vec<u64>,
    // Read by the physics only: a program without it (the grid builder's web module) keeps them empty.
    #[cfg_attr(not(feature = "physics"), allow(dead_code))]
    contacts_split: usize,
    // Read by the physics only: a program without it (the grid builder's web module) keeps them empty.
    #[cfg_attr(not(feature = "physics"), allow(dead_code))]
    contacts_now: Vec<u64>,
    // Read by the physics only: a program without it (the grid builder's web module) keeps them empty.
    #[cfg_attr(not(feature = "physics"), allow(dead_code))]
    contacts_pass: usize,
    /// The ground with its terrain (placement rules read it).
    pub ground: Option<GroundDef>,
    /// The whole district (colliders and road lanes), when the scene has `[district]` (ADR 0039).
    #[cfg(feature = "district")]
    pub district: Option<Arc<district::DistrictWorld>>,
    /// Street traffic and pedestrians on the district's road network (ADR 0040).
    #[cfg(feature = "district")]
    pub traffic: Option<traffic::TrafficWorld>,
    /// The scene's `[[connect]]` tables, in file order ([`World::connections`]).
    /// Shared, so that dispatching a signal does not copy them.
    connections: Rc<[Connection]>,
    /// Indexed by the same source indices as `routes`. Empty unless opted
    /// in, independent of the event log, and excluded from the state hash.
    connection_coverage: Vec<ConnectionCoverage>,
    pub events: EventLog,
    /// Prefabs that `spawn` actions place (their `prefab` is the name).
    pub templates: Vec<EntityDef>,
    /// The `[[shape]]` lists of the scene, each once, in the order first
    /// used: its entities' in file order, then the spawn templates'.
    /// [`Entity::shapes`] is a place in it. Part of the world's state.
    pub shapes: Vec<Arc<[ShapeDef]>>,
    /// The place in `shapes` of each template's list.
    template_shapes: Vec<Option<u32>>,
    /// Each template's `place` rules, resolved against the ground.
    template_place: Vec<placement::Placing>,
    pending: VecDeque<Pending>,
    names: BTreeMap<String, EntityId>,
    /// Entities with `counts` props (derived; not hashed).
    counters: Vec<EntityId>,
    /// For each prefab that `counts` props count, the entities with such a
    /// prop, in id order (derived; not hashed).
    counted_by: BTreeMap<String, Vec<EntityId>>,
    /// The work of this step so far.
    work: Work,
    /// Tap indices suppressed on the next tick and committed on the last
    /// tick. Like resolved input, neither belongs to the state hash.
    skip_construction: Vec<usize>,
    construction: Vec<usize>,
    /// The limits reached so far, in the order first reached.
    limits_hit: Vec<LimitHit>,
    /// [`limits::ENTITIES`]; lower in tests, which cannot step a million
    /// entities in a debug build.
    max_entities: usize,
    /// Where the entities are and what they are, for the rules (derived; not hashed).
    index: Index,
    /// Which connections listen to which signal (derived; not hashed).
    routes: Routes,
    /// The road network's distance fields (derived; not hashed).
    roads: roads::RoadNet,
    /// City road graph derived from enabled `road` prefabs (ADR 0046; derived, not hashed).
    #[cfg(feature = "city")]
    network: network::RoadGraph,
    /// `index.city_road_changes()` at the time `network` was last built.
    #[cfg(feature = "city")]
    network_at: u64,
    /// Reusable scratch buffers for rebuilding `network`.
    #[cfg(feature = "city")]
    network_scratch: network::BuildScratch,
    /// Reusable A* scratch buffers (derived, not hashed; ADR 0047).
    #[cfg(feature = "city")]
    router: routes::Router,
    /// Per-step route budget and deterministic FIFO queue (hashed when active; ADR 0047).
    #[cfg(feature = "city")]
    route_queue: routes::RouteQueue,
    /// Routed city traffic on `network` (hashed when active; ADR 0048).
    #[cfg(feature = "city")]
    city_traffic: city_traffic::CityTraffic,
    #[cfg(feature = "city")]
    pub(super) city_lots: lots::CityLots,
    #[cfg(feature = "city")]
    pub(super) population: population::Population,
    /// Game code runs in this scene ([`World::set_code_runs`]): messages say
    /// that a signal no `[[connect]]` hears may be the code's.
    code_runs: bool,
    /// Compare every answer of the index with a scan ([`World::check_against_scans`]).
    check: bool,
    /// Driven bodies (`drive`) for O(cars) engine sound building (derived; not hashed).
    drivers: Vec<EntityId>,
    /// One-shot and game-code sounds queued during the latest step (not hashed).
    step_sounds: Vec<crate::sound::SoundItem>,
    /// New physics collisions above `HIT_SPEED` recorded during the latest step (not hashed).
    step_hits: Vec<Hit>,
    /// Camera follow target requested by game code for this step (not hashed).
    camera_follow: Option<CameraFollow>,
    #[cfg(feature = "city")]
    pub(crate) city_zoom: Option<f32>,
    #[cfg(feature = "city")]
    pub(crate) city_hour: Option<f64>,
    /// Active background music track name, if any (hashed only when `Some`).
    music: Option<String>,
}

impl World {
    /// Build the world for frame 0. The scene must have passed validation.
    pub fn new(scene: &SceneDef, seed: u64) -> World {
        let mut entities = Vec::with_capacity(scene.entities.len());
        let mut names = BTreeMap::new();
        let mut lists = ShapeLists::new(scene.entities.iter().chain(&scene.templates));
        for (i, def) in scene.entities.iter().enumerate() {
            let id = i as EntityId;
            if let Some(n) = &def.name {
                names.insert(n.clone(), id);
            }
            entities.push(make_entity(id, def, lists.place(def), scene.cell));
        }
        let template_shapes: Vec<Option<u32>> = scene.templates.iter().map(|def| lists.place(def)).collect();
        let connections = wiring::resolve(scene, &names);
        let templates = scene.templates.clone();
        let template_place = templates.iter().map(|t| placement::Placing::of(t, scene.ground.as_ref())).collect();
        let bounds = scene.ground.as_ref().map(|g| g.size);
        #[cfg(feature = "district")]
        let district = scene.district.as_ref().map(|d| Arc::new(district::DistrictWorld::build(d.clone())));
        #[cfg_attr(not(feature = "district"), allow(unused_mut))]
        let mut shapes = lists.lists;
        #[cfg(feature = "district")]
        let traffic = match (&district, &scene.traffic) {
            (Some(dw), Some(tdef)) => {
                let mut resolve_shapes =
                    |prefab: Option<&str>, fallback: fn() -> Vec<Arc<[ShapeDef]>>, default_fp: [i32; 2]| {
                        if let Some(name) = prefab
                            && let Some(ti) = templates.iter().position(|t| t.prefab.as_deref() == Some(name))
                            && let Some(si) = template_shapes[ti]
                        {
                            return (vec![si], templates[ti].footprint);
                        }
                        let mut out = Vec::new();
                        for list in fallback() {
                            let idx = shapes.len() as u32;
                            shapes.push(list);
                            out.push(idx);
                        }
                        (out, default_fp)
                    };
                let (car_shapes, car_fp) =
                    resolve_shapes(tdef.car_prefab.as_deref(), traffic::default_car_shapes, [5, 5]);
                let (person_shapes, person_fp) =
                    resolve_shapes(tdef.person_prefab.as_deref(), traffic::default_person_shapes, [1, 1]);
                Some(traffic::TrafficWorld::build(
                    tdef.clone(),
                    dw,
                    60,
                    seed,
                    car_shapes,
                    car_fp,
                    person_shapes,
                    person_fp,
                ))
            }
            _ => None,
        };
        let mut world = World {
            frame: 0,
            seed,
            rng: Rng::new(seed),
            index: Index::build(&entities, bounds, scene.cell),
            cell: scene.cell,
            step_seconds: 1.0 / 60.0,
            tick_rate: 60,
            look_clock: scene.look.map(|l| (f64::from(l.hour), f64::from(l.minutes_per_second))),
            near_buffer: Vec::new(),
            contacts: Vec::new(),
            contacts_split: 0,
            contacts_now: Vec::new(),
            contacts_pass: 0,
            routes: Routes::build(&connections),
            entities: Entities(entities),
            bounds,
            ground: scene.ground.clone(),
            #[cfg(feature = "district")]
            district,
            #[cfg(feature = "district")]
            traffic,
            connections: connections.into(),
            connection_coverage: Vec::new(),
            events: EventLog::default(),
            templates,
            shapes,
            template_shapes,
            template_place,
            pending: VecDeque::new(),
            names,
            counters: Vec::new(),
            counted_by: BTreeMap::new(),
            work: Work::default(),
            skip_construction: Vec::new(),
            construction: Vec::new(),
            limits_hit: Vec::new(),
            max_entities: limits::ENTITIES.get(),
            roads: roads::RoadNet::default(),
            #[cfg(feature = "city")]
            network: network::RoadGraph::empty(scene.cell),
            #[cfg(feature = "city")]
            network_at: 0,
            #[cfg(feature = "city")]
            network_scratch: network::BuildScratch::default(),
            #[cfg(feature = "city")]
            router: routes::Router::new(),
            #[cfg(feature = "city")]
            route_queue: routes::RouteQueue::default(),
            #[cfg(feature = "city")]
            city_traffic: city_traffic::CityTraffic::new(60),
            #[cfg(feature = "city")]
            city_lots: lots::CityLots::default(),
            #[cfg(feature = "city")]
            population: population::Population::default(),
            code_runs: false,
            check: false,
            drivers: Vec::new(),
            step_sounds: Vec::new(),
            step_hits: Vec::new(),
            camera_follow: None,
            #[cfg(feature = "city")]
            city_zoom: None,
            #[cfg(feature = "city")]
            city_hour: None,
            music: None,
        };
        for e in &world.entities {
            if e.body.as_ref().is_some_and(|b| b.drive.is_some()) {
                world.drivers.push(e.id);
            }
        }
        for id in scan::ids_with(&world.entities, |e| !e.counts.is_empty()) {
            world.add_counter(id);
        }
        // Count props start at the scene's numbers, without events.
        for (id, prop, _, _, n) in world.count_changes(Stale::All) {
            world.set_count(id, &prop, n);
        }
        // Initial trigger occupancy, without emitting: a plate that starts
        // occupied does not fire at frame 0.
        for id in world.index.all_with(Kind::Trigger).to_vec() {
            let occ = world.occupants_of(id);
            if let Some(t) = world.entities.0[id as usize].trigger.as_mut() {
                t.occupants = occ;
            }
        }
        #[cfg(feature = "city")]
        if !world.index.city_roads().is_empty() {
            world.sync_network();
        }
        world
    }

    pub fn find(&self, name: &str) -> Option<EntityId> {
        self.names.get(name).copied()
    }

    /// World-space `[lo, hi]` bounds of the scene's `[district]` in metres, if any.
    pub fn district_bounds(&self) -> Option<([f64; 2], [f64; 2])> {
        #[cfg(feature = "district")]
        {
            self.district.as_ref().map(|d| {
                let s = d.size();
                let pad = d.def.street * 0.5;
                ([-pad, -pad], [s[0] + pad, s[1] + pad])
            })
        }
        #[cfg(not(feature = "district"))]
        {
            None
        }
    }

    pub fn get(&self, id: EntityId) -> Option<&Entity> {
        self.entities.get(id as usize)
    }

    /// Build the deterministic [`SoundList`](crate::SoundList) for this frame.
    pub fn sound_list(&self) -> crate::sound::SoundList {
        crate::sound::build(self)
    }

    pub(crate) fn drivers(&self) -> &[EntityId] {
        &self.drivers
    }

    pub(crate) fn step_sounds(&self) -> &[crate::sound::SoundItem] {
        &self.step_sounds
    }

    /// New physics collisions above `HIT_SPEED` recorded during the current step.
    pub fn step_hits(&self) -> &[Hit] {
        &self.step_hits
    }

    #[cfg_attr(not(feature = "physics"), allow(dead_code))]
    pub(super) fn push_hit(&mut self, entity: EntityId, other: Option<EntityId>, against: &'static str, speed: f64) {
        if self.step_hits.len() < MAX_STEP_HITS {
            self.step_hits.push(Hit { entity, other, against, speed });
        }
    }

    /// Current hour of the day (`0.0..24.0`) from the scene's `[look]` clock,
    /// matching `LookClock::hour_at` bit-for-bit.
    pub fn look_hour(&self) -> Option<f64> {
        #[cfg(feature = "city")]
        if let Some(hour) = self.city_hour {
            return Some(hour);
        }
        self.look_hour_at(self.frame)
    }

    /// Hour of the day (`0.0..24.0`) from the scene's `[look]` clock at `frame`.
    pub fn look_hour_at(&self, frame: u64) -> Option<f64> {
        let (start_hour, mps) = self.look_clock?;
        let h = start_hour + frame as f64 * (mps / f64::from(self.tick_rate.max(1))) / 60.0;
        Some(h - (h / 24.0).floor() * 24.0)
    }

    /// Camera gesture requested by a city game's controls this step.
    #[cfg(feature = "city")]
    pub fn city_zoom(&self) -> Option<f32> {
        self.city_zoom
    }

    /// Time on the city's simulation clock, including paused and accelerated play.
    #[cfg(feature = "city")]
    pub fn city_hour(&self) -> Option<f64> {
        self.city_hour
    }

    /// Camera follow target requested by game code during the latest step.
    pub fn camera_follow(&self) -> Option<CameraFollow> {
        self.camera_follow
    }

    pub(crate) fn set_camera_follow(&mut self, follow: CameraFollow) {
        self.camera_follow = Some(follow);
    }

    pub fn music(&self) -> Option<&str> {
        self.music.as_deref()
    }

    pub(crate) fn set_music(&mut self, track: Option<&str>) {
        self.music = track.filter(|s| !s.is_empty()).map(str::to_string);
    }

    pub(super) fn register_driver(&mut self, id: EntityId) {
        if self.entities.get(id as usize).is_some_and(|e| e.body.as_ref().is_some_and(|b| b.drive.is_some())) {
            self.drivers.push(id);
        }
    }

    pub(crate) fn push_sound(&mut self, name: &str, volume: f32, pitch: f32, entity: Option<EntityId>, looping: bool) {
        if self.step_sounds.len() >= crate::sound::MAX_SOUNDS {
            return;
        }
        let (at, entity_name) = match entity.and_then(|id| self.get(id)) {
            Some(e) => {
                let p = match &e.free {
                    Some(f) => f.at,
                    None => [
                        f64::from(e.pos[0]) * self.cell,
                        f64::from(e.pos[1]) * self.cell,
                        f64::from(e.pos[2]) * self.cell,
                    ],
                };
                (Some(p), e.name.clone())
            }
            None => (None, None),
        };
        self.step_sounds.push(crate::sound::SoundItem {
            name: name.to_string(),
            volume: volume.clamp(0.0, 1.0),
            pitch: pitch.clamp(0.05, 16.0),
            at,
            entity,
            entity_name,
            looping,
        });
    }

    /// An entity to change, for Rust game code and tests: use the result
    /// like `&mut Entity`. The world's index is brought up to date when the
    /// result is let go, at the end of the statement in
    /// `world.get_mut(id)?.enabled = false`.
    pub fn get_mut(&mut self, id: EntityId) -> Option<EntityMut<'_>> {
        ((id as usize) < self.entities.len()).then(|| EntityMut { world: self, id })
    }

    pub fn by_name(&self, name: &str) -> Option<&Entity> {
        self.find(name).and_then(|id| self.get(id))
    }

    /// Steps of `1 / rate` seconds (`[sim] tick_rate`): what the physics
    /// multiplies speeds by. The session sets it from the project.
    pub fn set_tick_rate(&mut self, rate: u32) {
        let hz = rate.max(1);
        self.tick_rate = hz;
        self.step_seconds = 1.0 / f64::from(hz);
        #[cfg(feature = "district")]
        if let Some(t) = self.traffic.as_mut() {
            t.green_frames = ((t.def.green_seconds * f64::from(hz)).round() as u64).max(1);
        }
        #[cfg(feature = "city")]
        self.city_traffic.set_tick_rate(hz);
    }

    /// Say that game code runs in this scene (`Game::start`). It changes only
    /// what messages say.
    pub fn set_code_runs(&mut self, on: bool) {
        self.code_runs = on;
    }

    /// The scene's `[[connect]]` tables with their names resolved, in file order.
    pub fn connections(&self) -> &[Connection] {
        &self.connections
    }

    /// Start a fresh measurement, including a zero row for each connection
    /// that receives no signal. No per-step scan or reset is needed.
    pub fn start_connection_coverage(&mut self) {
        self.connection_coverage = vec![ConnectionCoverage::default(); self.connections.len()];
    }

    /// Stop measuring and return the counts in [`Self::connections`] order.
    /// Returns an empty vector when measurement was off.
    pub fn take_connection_coverage(&mut self) -> Vec<ConnectionCoverage> {
        std::mem::take(&mut self.connection_coverage)
    }

    /// Lower the entity limit, for a test.
    #[cfg(test)]
    pub(crate) fn limit_entities(&mut self, n: usize) {
        self.max_entities = n;
    }

    /// The limits this world has reached, in the order first reached: each
    /// stopped a step there (`rwgpu run` reports them as diagnostics).
    pub fn limits_hit(&self) -> &[LimitHit] {
        &self.limits_hit
    }

    /// A step reached `limit`: write the `error` event that says what was
    /// cut off, drop the signals still queued, and dispatch nothing more in
    /// this step.
    pub(super) fn cut_step(
        &mut self,
        limit: &'static Limit,
        entity: Option<EntityId>,
        other: Option<EntityId>,
        message: String,
        data: Json,
    ) {
        self.reached(limit, &message);
        self.write(EventKind::Error, entity, other, message, data);
        self.pending.clear();
        self.work.cut = true;
    }

    /// Remember that this step reached `limit`.
    pub(super) fn reached(&mut self, limit: &'static Limit, message: &str) {
        let frame = self.frame;
        match self.limits_hit.iter_mut().find(|h| h.limit == limit) {
            Some(h) => {
                if h.last != frame {
                    h.last = frame;
                    h.steps += 1;
                }
            }
            None => self.limits_hit.push(LimitHit {
                limit,
                first: frame,
                last: frame,
                steps: 1,
                message: message.to_string(),
            }),
        }
    }

    /// Tell the index that entity `id` changed in any way.
    fn resync(&mut self, id: EntityId) {
        if let Some(e) = self.entities.0.get(id as usize) {
            self.index.resync(id, e);
        }
    }

    /// The enabled entities with a behavior, in id order: who takes a turn
    /// in that part of the step.
    fn enabled_with(&self, kind: Kind) -> Vec<EntityId> {
        let mut ids = Vec::new();
        self.enabled_with_into(kind, &mut ids);
        ids
    }

    /// Fill `out` with the enabled entities with a behavior, in id order,
    /// reusing its allocation and checking against a scan in checking builds.
    fn enabled_with_into(&self, kind: Kind, out: &mut Vec<EntityId>) {
        self.index.enabled_with_into(kind, out);
        if self.checking() {
            let scanned = scan::ids_with(&self.entities, |e| {
                e.enabled
                    && match kind {
                        Kind::Mover => e.mover.is_some(),
                        Kind::Patrol => e.patrol.is_some(),
                        Kind::Wander => e.wander.is_some(),
                        Kind::Trigger => e.trigger.is_some(),
                        Kind::Body => e.body.is_some() && e.free.is_some(),
                    }
            });
            assert_eq!(out, &scanned, "the index and the scan disagree on the enabled entities with a {kind:?}");
        }
    }

    /// Hold the index to the scans. While on, every answer the index gives
    /// (what blocks a cell, who stands on a plate, what takes a cell, how
    /// many copies, who listens, whose turn it is) is also worked out by
    /// looking at every entity, and the world panics where the two differ.
    /// As slow as the engine was before the index; for tests, and for
    /// finding a fault.
    ///
    /// Returns whether the check is on now. A release build leaves the
    /// check out (it would be 8 KB of the web module) and answers `false`.
    pub fn check_against_scans(&mut self, on: bool) -> bool {
        self.check = on;
        self.checking()
    }

    /// Is every answer of the index to be compared with a scan? Never in a
    /// release build: the comparisons are then not compiled.
    fn checking(&self) -> bool {
        cfg!(any(test, debug_assertions)) && self.check
    }

    /// Is the index what a rebuild from the entities gives? `Err` says where
    /// it is not. Debug builds ask this at the end of every step.
    pub fn verify_index(&self) -> Result<(), String> {
        match self.index.differs_from(&Index::build(&self.entities, self.bounds, self.cell)) {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }

    /// Throw the index away and build it again from the entities. A world
    /// answers the same before and after.
    pub fn rebuild_index(&mut self) {
        let changes = self.index.road_changes();
        #[cfg(feature = "city")]
        let city_changes = self.index.city_road_changes();
        self.index = Index::build(&self.entities, self.bounds, self.cell);
        self.keep_roads(changes);
        #[cfg(feature = "city")]
        self.index.continue_city_road_changes(city_changes);
    }

    /// The derived city road graph (ADR 0046). Rebuilt automatically after any
    /// step in which a `road` entity changed.
    #[cfg(feature = "city")]
    pub fn network(&self) -> &network::RoadGraph {
        &self.network
    }

    /// Rebuild the city road graph if any `road` entity changed since it was
    /// last built. Returns `true` when a rebuild ran.
    ///
    /// Called automatically at the end of [`World::tick`]. In debug and
    /// checking builds, compares the rebuilt graph against a fresh scan of
    /// every entity.
    #[cfg(feature = "city")]
    pub fn sync_network(&mut self) -> bool {
        let changes = self.index.city_road_changes();
        if self.network_at == changes {
            return false;
        }
        self.network.rebuild_from_index(&self.index, self.bounds, self.cell, &mut self.network_scratch);
        self.network_at = changes;
        self.sync_city_traffic_to_network();
        self.sync_lot_network();
        #[cfg(any(test, debug_assertions))]
        if self.checking() || cfg!(debug_assertions) {
            let mut fresh = network::RoadGraph::empty(self.cell);
            let mut scratch = network::BuildScratch::default();
            let all_ids: Vec<EntityId> = (0..self.entities.len() as EntityId).collect();
            fresh.rebuild_from_entities(&self.entities, &all_ids, self.bounds, self.cell, &mut scratch);
            fresh.version = self.network.version;
            assert_eq!(
                self.network, fresh,
                "city road graph after rebuild disagrees with a fresh scan of all entities"
            );
        }
        true
    }

    /// How large the index is.
    pub fn index_stats(&self) -> IndexStats {
        self.index.stats()
    }

    fn describe(&self, id: EntityId) -> String {
        self.get(id).map_or_else(|| format!("#{id}"), Entity::describe)
    }

    /// Append an event for the current frame, for Rust game code. Events of
    /// the per-actor kinds (`moved`, `blocked`, `trigger`, `custom`, `hit`) count
    /// against the step's budget for their kind: past it they are counted,
    /// not written, unless the log's [`Watch`](crate::Watch) covers them.
    /// [`World::log_with`] builds the message only when it is written.
    pub fn log(
        &mut self,
        kind: EventKind,
        entity: Option<EntityId>,
        other: Option<EntityId>,
        message: String,
        data: Json,
    ) {
        if Self::per_actor(kind) && !self.wants(kind, entity, other) {
            return;
        }
        self.write(kind, entity, other, message, data);
    }

    /// [`World::log`], with the message and fields built by `build` only if
    /// the event is written.
    pub fn log_with(
        &mut self,
        kind: EventKind,
        entity: Option<EntityId>,
        other: Option<EntityId>,
        build: impl FnOnce(&World) -> (String, Json),
    ) {
        if Self::per_actor(kind) && !self.wants(kind, entity, other) {
            return;
        }
        let (message, data) = build(self);
        self.write(kind, entity, other, message, data);
    }

    fn per_actor(kind: EventKind) -> bool {
        matches!(kind, EventKind::Moved | EventKind::Blocked | EventKind::Trigger | EventKind::Custom | EventKind::Hit)
    }

    /// Will an event of a per-actor kind about `entity` (and `other`) be
    /// written in this step? If not, it has been counted: build nothing. If
    /// so, build it and [`World::write`] it. Ask once per event: each yes
    /// takes a place in the step's budget.
    pub(super) fn wants(&mut self, kind: EventKind, entity: Option<EntityId>, other: Option<EntityId>) -> bool {
        self.events.admit(self.frame, kind, entity, other)
    }

    /// Append an event that has been admitted, or of a kind that is always
    /// written.
    pub(super) fn write(
        &mut self,
        kind: EventKind,
        entity: Option<EntityId>,
        other: Option<EntityId>,
        message: String,
        data: Json,
    ) {
        let signal = data.get("signal").and_then(Json::as_str).map(str::to_string);
        self.events.push(Event { frame: self.frame, kind, entity, other, signal, message, data });
    }

    /// Advance one fixed step: input, game code after input, movers,
    /// patrols, wanderers, game code after movement, triggers, signal
    /// dispatch, game code after signals. The order is part of the
    /// determinism contract (docs/architecture.md#the-step).
    pub fn tick(&mut self, input: &InputFrame, systems: &mut dyn Systems) {
        self.work = Work::default();
        self.construction.clear();
        self.step_sounds.clear();
        self.step_hits.clear();
        self.camera_follow = None;
        #[cfg(feature = "city")]
        {
            self.city_zoom = None;
        }
        self.apply_input(input);
        systems.run(Phase::AfterInput, self, input);
        #[cfg(feature = "city")]
        {
            self.sync_network();
            self.process_route_queue();
        }
        self.run_movers(input);
        self.run_patrols();
        self.run_wanders();
        // Traffic on the district's road network (ADR 0040), before physics bodies so
        // nearby traffic meets bodies in the same step and hands over on contact.
        #[cfg(feature = "district")]
        self.run_traffic();
        // Routed traffic on the city road graph (ADR 0048).
        #[cfg(feature = "city")]
        self.run_city_traffic();
        // Bodies (ADR 0038): a program without the physics plays no body
        // (`rwgpuengine_data::in_template` keeps them in open worlds).
        #[cfg(feature = "physics")]
        self.run_bodies();
        systems.run(Phase::AfterMovement, self, input);
        self.run_triggers();
        self.dispatch_signals();
        systems.run(Phase::AfterSignals, self, input);
        self.skip_construction.clear();
        #[cfg(feature = "city")]
        self.sync_network();
        self.events.close_step();
        #[cfg(debug_assertions)]
        if let Err(why) = self.verify_index() {
            panic!("the cell index is not what the entities say after step {}: {why}", self.frame);
        }
        self.frame += 1;
    }
}

/// The shape lists of a scene, each once. Entities made from one prefab hold
/// the same list (the loader decodes a prefab's once), so a list is known by
/// where it is: a table from that to its place, with no order of its own.
struct ShapeLists {
    lists: Vec<Arc<[ShapeDef]>>,
    /// (where a list is, its place in `lists` + 1), or (0, 0); open
    /// addressing, at most half full.
    seen: Vec<(usize, u32)>,
}

impl ShapeLists {
    fn new<'a>(defs: impl Iterator<Item = &'a EntityDef>) -> ShapeLists {
        let with_shapes = defs.filter(|d| d.shapes.is_some()).count();
        let size = if with_shapes == 0 { 0 } else { (with_shapes * 2).next_power_of_two() };
        ShapeLists { lists: Vec::new(), seen: vec![(0, 0); size] }
    }

    /// The place of `def`'s list, which is added if it is new.
    fn place(&mut self, def: &EntityDef) -> Option<u32> {
        let list = def.shapes.as_ref()?;
        let at = Arc::as_ptr(list) as *const ShapeDef as usize;
        let mask = self.seen.len() - 1;
        // Lists are at least 8 bytes apart; the low bits say nothing.
        let mut slot = (at >> 3).wrapping_mul(0x9E37_79B9) & mask;
        loop {
            match self.seen[slot] {
                (0, _) => {
                    self.lists.push(list.clone());
                    self.seen[slot] = (at, self.lists.len() as u32);
                    return Some(self.lists.len() as u32 - 1);
                }
                (found, place) if found == at => return Some(place - 1),
                _ => slot = (slot + 1) & mask,
            }
        }
    }
}

pub fn fmt_cell(c: [i32; 2]) -> String {
    format!("({}, {})", c[0], c[1])
}
