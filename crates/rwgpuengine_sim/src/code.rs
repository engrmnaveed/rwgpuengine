//! Game code in Rust (ADR 0034): systems that run at named places of the
//! step, and the one view of the world they get, [`Step`].
//!
//! A game with code is a crate that gives the engine a [`Game`]: its systems,
//! each at a [`Phase`], and what the systems need from the world (the road
//! network's prefabs, the prefabs they spawn). A scene names the systems that
//! run in it (`[scene] systems`); a system named nowhere does not run.
//!
//! A system reads through [`Step`]: entities by id, name or prefab, props,
//! the cell index's questions, the road network, this step's input. It
//! changes things only through it too (a place, a prop, enabled, a spawn, a
//! signal, an event), so the index follows, limits hold and the state hash
//! covers what changed. A system keeps no state of its own (`step` takes
//! `&self`): what it knows is in the world, where `rwgpu inspect` shows it.
//!
//! Places: a thing on cells stands on a cell, a free thing (`at`, ADR 0035)
//! at a point in metres with any heading. Both answer the same calls:
//! [`Step::at`] is a point in metres (a free thing's, or the middle of the
//! cells a thing on cells covers), [`Step::cell`] the cell it stands on,
//! [`Step::put`] and [`Step::put_at`] move either kind, [`Step::face`] turns
//! either, and [`Step::near`] asks the cell index who is near a point.

use rwgpuengine_core::json::Json;
use rwgpuengine_data::PropValue;

use crate::events::EventKind;
use crate::input::InputFrame;
use crate::world::{CameraFollow, Entity, EntityId, Hit, Refusal, Systems, Way, World};

/// A named place in the fixed order of the step (docs/architecture.md#the-step).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// After this step's input (taps resolved, `tapped` queued), before
    /// movers, patrols and wanderers.
    AfterInput,
    /// After movers, patrols and wanderers, before triggers: a thing moved
    /// here is on its plate this step.
    AfterMovement,
    /// After signal dispatch, at the end of the step. A signal emitted here is
    /// dispatched in the next step.
    AfterSignals,
}

impl Phase {
    pub const ALL: [Phase; 3] = [Phase::AfterInput, Phase::AfterMovement, Phase::AfterSignals];

    pub fn name(self) -> &'static str {
        match self {
            Phase::AfterInput => "after_input",
            Phase::AfterMovement => "after_movement",
            Phase::AfterSignals => "after_signals",
        }
    }
}

/// A system of game code: one rule the data cannot express.
///
/// ```
/// use rwgpuengine_sim::code::{Phase, Step, System};
///
/// /// Every enabled copy of `drifter` moves one cell along +x every 10 steps.
/// struct Drift;
///
/// impl System for Drift {
///     const NAME: &'static str = "drift";
///     const RUNS: Phase = Phase::AfterMovement;
///     fn step(&self, world: &mut Step) {
///         if world.frame() % 10 != 0 {
///             return;
///         }
///         for id in world.with("drifter") {
///             let [x, y] = world.cell(id);
///             if world.blocker([x + 1, y], id).is_none() {
///                 world.put(id, [x + 1, y]);
///             }
///         }
///     }
/// }
/// ```
pub trait System: 'static {
    /// Its name: what a scene's `systems` lists, and what its events say.
    const NAME: &'static str;
    /// Where in the step it runs.
    const RUNS: Phase;
    /// One step of the rule.
    fn step(&self, world: &mut Step);
}

/// A system with its type forgotten, so a game can hold several.
trait Run {
    fn run(&self, step: &mut Step);
}

impl<S: System> Run for S {
    fn run(&self, step: &mut Step) {
        System::step(self, step);
    }
}

struct Registered {
    name: &'static str,
    phase: Phase,
    system: Box<dyn Run>,
    /// Named by the scene being played.
    running: bool,
}

/// A game's code: its systems in the order they were added, and what they
/// need from the world. Build one with [`Game::new`] and [`Game::system`].
pub struct Game {
    name: String,
    version: Option<&'static str>,
    systems: Vec<Registered>,
    roads: Vec<String>,
    spawns: Vec<String>,
}

impl std::fmt::Debug for Game {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.systems.iter().map(|s| s.name).collect();
        f.debug_struct("Game").field("name", &self.name).field("systems", &names).finish()
    }
}

impl Default for Game {
    fn default() -> Game {
        Game::data_only()
    }
}

impl Game {
    /// A game with no systems yet.
    pub fn new(name: &str) -> Game {
        Game { name: name.to_string(), version: None, systems: Vec::new(), roads: Vec::new(), spawns: Vec::new() }
    }

    /// No game code: everything comes from the files (what `rwgpu` runs).
    pub fn data_only() -> Game {
        Game::new("data-only")
    }

    /// Pin the game's own save compatibility independently of the engine.
    /// Usually called with `env!("CARGO_PKG_VERSION")` in the game crate.
    pub fn with_version(mut self, version: &'static str) -> Game {
        self.version = Some(version);
        self
    }

    pub fn version(&self) -> Option<&'static str> {
        self.version
    }

    /// Add a system. Within a phase, systems run in the order they are added.
    ///
    /// # Panics
    /// If the game has a system of that name already.
    pub fn system<S: System>(mut self, system: S) -> Game {
        assert!(
            self.systems.iter().all(|s| s.name != S::NAME),
            "game `{}` has two systems named `{}`",
            self.name,
            S::NAME
        );
        self.systems.push(Registered { name: S::NAME, phase: S::RUNS, system: Box::new(system), running: false });
        self
    }

    /// Name the prefabs that are roads: the cells their enabled copies take
    /// up are the road network ([`Step::roads`]).
    pub fn roads(mut self, prefabs: &[&str]) -> Game {
        self.roads = prefabs.iter().map(|p| p.to_string()).collect();
        self
    }

    /// Name the prefabs the systems spawn ([`Step::spawn`]): a scene that
    /// runs the game's systems loads them, as it loads those its `spawn`
    /// actions name.
    pub fn spawns(mut self, prefabs: &[&str]) -> Game {
        self.spawns = prefabs.iter().map(|p| p.to_string()).collect();
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Does it have no systems at all?
    pub fn is_data_only(&self) -> bool {
        self.systems.is_empty()
    }

    /// Every system's name and phase, in the order they were added.
    pub fn systems(&self) -> Vec<(&'static str, Phase)> {
        self.systems.iter().map(|s| (s.name, s.phase)).collect()
    }

    /// The prefabs its systems spawn ([`Game::spawns`]).
    pub fn spawned_prefabs(&self) -> &[String] {
        &self.spawns
    }

    /// Run the systems a scene names, and no other. `Err` lists the names
    /// this game does not have.
    pub fn select(&mut self, names: &[String]) -> Result<(), Vec<String>> {
        let unknown: Vec<String> =
            names.iter().filter(|n| !self.systems.iter().any(|s| s.name == n.as_str())).cloned().collect();
        if !unknown.is_empty() {
            return Err(unknown);
        }
        for s in &mut self.systems {
            s.running = names.iter().any(|n| n == s.name);
        }
        Ok(())
    }

    /// Does any system run in the scene being played?
    pub fn runs_any(&self) -> bool {
        self.systems.iter().any(|s| s.running)
    }

    /// Before the first step: what the running systems need from the world.
    pub fn start(&self, world: &mut World) {
        world.set_code_runs(self.runs_any());
        if self.runs_any() && !self.roads.is_empty() {
            let roads: Vec<&str> = self.roads.iter().map(String::as_str).collect();
            world.set_roads(&roads);
        }
    }

    /// The game's code as `rwgpu inspect` and `run` show it.
    pub fn to_json(&self) -> Json {
        let systems: Vec<Json> = self
            .systems
            .iter()
            .map(|s| Json::object().with("name", s.name).with("runs", s.phase.name()).with("running", s.running))
            .collect();
        let mut j = Json::object().with("name", self.name.as_str()).with("systems", systems);
        if !self.roads.is_empty() {
            j.set("roads", self.roads.iter().map(|r| Json::from(r.as_str())).collect::<Vec<_>>());
        }
        j
    }
}

impl Systems for Game {
    fn run(&mut self, phase: Phase, world: &mut World, input: &InputFrame) {
        for s in self.systems.iter().filter(|s| s.running && s.phase == phase) {
            let mut step = Step { world, input, system: s.name };
            s.system.run(&mut step);
        }
    }
}

/// The world as one system sees it during one step: everything it may read,
/// and the only ways it may change anything.
pub struct Step<'w> {
    pub(crate) world: &'w mut World,
    input: &'w InputFrame,
    system: &'static str,
}

impl std::fmt::Debug for Step<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Step").field("system", &self.system).field("frame", &self.world.frame).finish()
    }
}

impl<'w> Step<'w> {
    /// A step of `system` on `world`, for a test that calls one system
    /// directly (a game's systems are called by [`Game`]).
    pub fn new(world: &'w mut World, input: &'w InputFrame, system: &'static str) -> Step<'w> {
        Step { world, input, system }
    }

    /// Run `system` once on `world`, as a step would at its phase: for a
    /// unit test of one system.
    pub fn run<S: System>(system: &S, world: &mut World, input: &InputFrame) {
        system.step(&mut Step { world, input, system: S::NAME });
    }

    // ---- the step

    /// The frame being stepped: the step from frame N to N + 1 sees N.
    pub fn frame(&self) -> u64 {
        self.world.frame
    }

    /// This step's input: actions pressed and held, taps resolved.
    pub fn input(&self) -> &InputFrame {
        self.input
    }

    /// Check the index of the tap that finishes an edit after consuming
    /// its endpoints. A replay can suppress the edit while keeping later
    /// taps in the same order.
    pub fn construction_enabled(&self, tap: usize) -> bool {
        tap < self.input.taps.len() && self.world.construction_enabled(tap)
    }

    /// Mark an edit that changed at least one cell. A stroke is a single
    /// undo unit even when it changes several cells.
    pub fn built(&mut self, tap: usize) {
        if tap < self.input.taps.len() {
            self.world.built(tap);
        }
    }

    /// A random number in `0..n` from the world's one generator, the only
    /// source of chance (its state is in the state hash). `n` must be > 0.
    pub fn random(&mut self, n: u32) -> u32 {
        self.world.rng.below(n)
    }

    /// The whole world, read-only: for what the calls below do not cover.
    pub fn world(&self) -> &World {
        self.world
    }

    // ---- entities

    /// The entity of this name.
    pub fn find(&self, name: &str) -> Option<EntityId> {
        self.world.find(name)
    }

    /// The enabled copies of `prefab`, in id order, from the index.
    pub fn with(&self, prefab: &str) -> Vec<EntityId> {
        self.world.enabled_copies(prefab)
    }

    /// Every copy of `prefab`, enabled or not, in id order: a walker indoors
    /// is disabled and still walks out later.
    pub fn copies(&self, prefab: &str) -> Vec<EntityId> {
        self.world.all_copies(prefab)
    }

    /// An entity, read-only.
    ///
    /// # Panics
    /// If there is no entity `id` (ids come from the world).
    pub fn entity(&self, id: EntityId) -> &Entity {
        &self.world.entities[id as usize]
    }

    pub fn enabled(&self, id: EntityId) -> bool {
        self.entity(id).enabled
    }

    /// The scene's `[district]` (colliders, lots, road lanes), if any.
    #[cfg(feature = "district")]
    pub fn district(&self) -> Option<&crate::DistrictWorld> {
        self.world.district.as_deref()
    }

    /// The scene's `[traffic]` state (cars, pedestrians, counters), if any.
    #[cfg(feature = "district")]
    pub fn traffic(&self) -> Option<&crate::TrafficWorld> {
        self.world.traffic.as_ref()
    }

    /// The derived city road graph from enabled `road` prefabs (ADR 0046).
    #[cfg(feature = "city")]
    pub fn network(&self) -> &crate::RoadGraph {
        self.world.network()
    }

    /// Solve the fastest route from cell `from` to cell `to` on the city road
    /// graph using A* (ADR 0047), bounded by `ROUTE_NODES_PER_STEP` (`E0310`).
    #[cfg(feature = "city")]
    pub fn route(&mut self, from: [i32; 2], to: [i32; 2]) -> crate::RouteOutcome {
        self.world.route(from, to)
    }

    /// Whole-number travel cost of the fastest route from cell `from` to cell
    /// `to` on the city road graph, or `None` if unreachable or cut (ADR 0047).
    #[cfg(feature = "city")]
    pub fn route_cost(&mut self, from: [i32; 2], to: [i32; 2]) -> Option<i64> {
        self.world.route_cost(from, to)
    }

    /// Queue an asynchronous route request solved in FIFO order up to
    /// [`Step::route_budget`] routes per step (ADR 0047).
    #[cfg(feature = "city")]
    pub fn request_route(&mut self, from: [i32; 2], to: [i32; 2]) -> crate::RouteTicket {
        self.world.request_route(from, to)
    }

    /// Claim the solved outcome of a queued [`RouteTicket`](crate::RouteTicket),
    /// or `None` if still waiting in the queue.
    #[cfg(feature = "city")]
    pub fn take_route(&mut self, ticket: crate::RouteTicket) -> Option<crate::RouteOutcome> {
        self.world.take_route(ticket)
    }

    /// Number of route requests waiting in the FIFO queue.
    #[cfg(feature = "city")]
    pub fn route_queue_len(&self) -> usize {
        self.world.route_queue_len()
    }

    /// Per-step route budget for the FIFO queue (default 16).
    #[cfg(feature = "city")]
    pub fn route_budget(&self) -> usize {
        self.world.route_budget()
    }

    /// Configure the per-step route budget for the FIFO queue (at least 1).
    #[cfg(feature = "city")]
    pub fn set_route_budget(&mut self, budget: usize) {
        self.world.set_route_budget(budget);
    }

    /// Routed city traffic on `network()` (ADR 0048).
    #[cfg(feature = "city")]
    pub fn city_traffic(&self) -> &crate::CityTraffic {
        self.world.city_traffic()
    }

    /// Configure the drawn-car cap for city traffic (`0..=100,000`, default 16,384).
    #[cfg(feature = "city")]
    pub fn set_city_traffic_cap(&mut self, cap: usize) {
        self.world.set_city_traffic_cap(cap);
    }

    /// Configure the green-phase duration at signalled city crossings (seconds, default 12.0).
    #[cfg(feature = "city")]
    pub fn set_city_traffic_green_seconds(&mut self, seconds: f64) {
        self.world.set_city_traffic_green_seconds(seconds);
    }

    /// Route from `from` to `to` and start a city trip (drawn car while under
    /// `drawn_cap`, timed trip above it; ADR 0048). Returns `Cut` at the
    /// route search limit (E0310) or the limit on trips in transit (E0311).
    #[cfg(feature = "city")]
    pub fn spawn_city_trip(&mut self, from: [i32; 2], to: [i32; 2], who: u32) -> crate::TripStart {
        self.world.spawn_city_trip(from, to, who)
    }

    /// Start a city trip on an already-solved [`CityRoute`](crate::CityRoute).
    /// Returns `Cut` at the limit on trips in transit (E0311).
    #[cfg(feature = "city")]
    pub fn spawn_city_trip_on_route(&mut self, route: &crate::CityRoute, who: u32) -> crate::TripStart {
        self.world.spawn_city_trip_on_route(route, who)
    }

    /// City trips that arrived during the latest step: `(who, dest_cell)`.
    #[cfg(feature = "city")]
    pub fn city_traffic_arrivals(&self) -> &[(u32, [i32; 2])] {
        self.world.city_traffic_arrivals()
    }

    /// Run the invariant audit on city traffic against the current road graph.
    #[cfg(feature = "city")]
    pub fn audit_city_traffic(&self) -> crate::CityTrafficAudit {
        self.world.audit_city_traffic()
    }

    // ---- props

    pub fn prop(&self, id: EntityId, name: &str) -> Option<&PropValue> {
        self.world.get(id)?.props.get(name)
    }

    /// An integer prop.
    pub fn int(&self, id: EntityId, name: &str) -> Option<i64> {
        match self.prop(id, name)? {
            PropValue::Int(i) => Some(*i),
            _ => None,
        }
    }

    /// A number prop (integer or float).
    pub fn number(&self, id: EntityId, name: &str) -> Option<f64> {
        self.prop(id, name)?.as_num()
    }

    /// A text prop.
    pub fn text(&self, id: EntityId, name: &str) -> Option<&str> {
        match self.prop(id, name)? {
            PropValue::Str(s) => Some(s),
            _ => None,
        }
    }

    /// A true-or-false prop.
    pub fn flag(&self, id: EntityId, name: &str) -> Option<bool> {
        match self.prop(id, name)? {
            PropValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Set a prop. A prop keeps its type: setting another type is refused
    /// with an `error` event (E0207) and returns false. A prop the entity
    /// does not have is added. A value that really changes makes the entity
    /// emit `changed`, if a `[[connect]]` listens (labels show it at once).
    pub fn set(&mut self, id: EntityId, name: &str, value: impl Into<PropValue>) -> bool {
        self.world.set_by_code(id, name, value.into(), self.system)
    }

    // ---- places and the cell index

    /// The cell it stands on (for a footprint, the covered cell with the
    /// lowest x and y).
    pub fn cell(&self, id: EntityId) -> [i32; 2] {
        let e = self.entity(id);
        match &e.free {
            Some(f) => self.world.cell_at([f.at[0], f.at[1]]),
            None => e.cell(),
        }
    }

    /// Where it is, in metres: a free thing's point, or the middle of the
    /// cells a thing on cells covers (cell [x, y]'s middle is [x, y] times
    /// [`Step::cell_size`]).
    pub fn at(&self, id: EntityId) -> [f64; 2] {
        let e = self.entity(id);
        if let Some(f) = &e.free {
            return [f.at[0], f.at[1]];
        }
        let [x, y] = e.cell();
        let [w, h] = e.footprint;
        let s = self.world.cell;
        [(f64::from(x) + f64::from(w.max(1) - 1) / 2.0) * s, (f64::from(y) + f64::from(h.max(1) - 1) / 2.0) * s]
    }

    /// Metres a cell (`[scene] cell`, 1 when not written).
    pub fn cell_size(&self) -> f64 {
        self.world.cell
    }

    /// Does it stand free (`at`), off the grid?
    pub fn is_free(&self, id: EntityId) -> bool {
        self.entity(id).free.is_some()
    }

    /// Its heading in degrees from +x toward +y: a free thing's heading
    /// normalised into `(-180.0, 180.0]` (e.g. `270.0` reads back as `-90.0`),
    /// or a thing on cells' quarter turns times 90.
    pub fn heading(&self, id: EntityId) -> f64 {
        let e = self.entity(id);
        e.free.map_or(f64::from(e.turn) * 90.0, |f| f.heading)
    }

    /// Stand it on `cell` (its height stays), and log `moved` if the event
    /// is wanted. A free thing stands on the cell's middle. Nothing is
    /// checked: ask [`Step::blocker`] or [`Step::near`] first if it matters.
    /// The index follows.
    pub fn put(&mut self, id: EntityId, cell: [i32; 2]) {
        if self.is_free(id) {
            let s = self.world.cell;
            self.put_at(id, [f64::from(cell[0]) * s, f64::from(cell[1]) * s]);
        } else {
            self.world.put_by_code(id, cell, self.system);
        }
    }

    /// Stand it at `point` in metres (its height stays): a free thing there,
    /// a thing on cells on the cell the point lies in. Logs `moved` if the
    /// event is wanted; the index follows. A point more than 2^30 cells out
    /// is refused with an `error` event.
    pub fn put_at(&mut self, id: EntityId, point: [f64; 2]) {
        if self.is_free(id) {
            self.world.put_free_by_code(id, point, self.system);
        } else {
            let cell = self.world.cell_at(point);
            self.world.put_by_code(id, cell, self.system);
        }
    }

    /// Turn it to face `degrees` from +x toward +y: a free thing to that
    /// heading, normalised into `(-180.0, 180.0]` (so `face(id, 270.0)` reads
    /// back from [`Step::heading`] and playtest `heading` expects as `-90.0`),
    /// or a thing on cells to the nearest quarter turn (as [`Step::turn`]).
    /// `rwgpuengine::math::atan2_deg` gives the heading toward a point.
    pub fn face(&mut self, id: EntityId, degrees: f64) {
        if self.is_free(id) {
            self.world.set_heading(id, degrees);
        } else if degrees.is_finite() {
            let quarters = (degrees / 90.0 + 0.5).floor().rem_euclid(4.0) as u8;
            self.world.turn_by_code(id, quarters);
        }
    }

    /// Drive body `id` (one with `drive`, ADR 0038): `throttle` -1 to 1 pushes
    /// it along its heading, or brakes it when it opposes the way it rolls;
    /// `steering` -1 to 1 turns it toward +y (positive) as it rolls. Kept until
    /// changed. False for anything else (a body without `drive`: [`Step::walk`]).
    pub fn drive(&mut self, id: EntityId, throttle: f64, steering: f64) -> bool {
        self.world.drive(id, throttle, steering)
    }

    /// Walk body `id` (one without `drive`): the velocity to reach, metres a
    /// second; it goes a share of the way each step, faces that way, and is
    /// stopped by what it walks into. `[0.0, 0.0]` stops it. Kept until
    /// changed. False for anything else (a car: [`Step::drive`]).
    pub fn walk(&mut self, id: EntityId, velocity: [f64; 2]) -> bool {
        self.world.walk(id, velocity)
    }

    /// Its actual ground velocity in metres a second from the last step
    /// (`0` when blocked against a wall); 0 for anything without a body.
    pub fn velocity(&self, id: EntityId) -> [f64; 2] {
        self.entity(id).body.as_ref().map_or([0.0, 0.0], |b| b.moved_velocity)
    }

    /// Set body `id`'s instantaneous velocity in metres a second.
    pub fn set_velocity(&mut self, id: EntityId, velocity: [f64; 2]) -> bool {
        self.world.set_velocity(id, velocity)
    }

    /// New physics collisions above `HIT_SPEED` during this step (read in
    /// [`Phase::AfterMovement`] or [`Phase::AfterSignals`]).
    pub fn hits(&self) -> &[Hit] {
        self.world.step_hits()
    }

    /// Multiply the city camera zoom after input, just like a pinch.
    #[cfg(feature = "city")]
    pub fn city_zoom(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.world.city_zoom = Some(self.world.city_zoom.unwrap_or(1.0) * factor);
        }
    }

    /// Set the hour of the city's lighting to match the game's calendar.
    #[cfg(feature = "city")]
    pub fn set_look_hour(&mut self, hour: f64) {
        if hour.is_finite() {
            self.world.city_hour = Some(hour.rem_euclid(24.0));
        }
    }

    /// Current hour of the day (`0.0..24.0`) from the scene's `[look]` clock,
    /// matching the renderer's sun/lamp hour bit-for-bit.
    pub fn look_hour(&self) -> Option<f64> {
        self.world.look_hour()
    }

    /// Hour of the day (`0.0..24.0`) from the scene's `[look]` clock at `frame`.
    pub fn look_hour_at(&self, frame: u64) -> Option<f64> {
        self.world.look_hour_at(frame)
    }

    /// Ask the session camera to follow `center_m` (world metres) and, optionally,
    /// settle to `turn_deg` (camera turn degrees; `225.0 - heading` sits behind an
    /// actor facing `heading`). When `moving` is true, any manual drag look-around
    /// swings smoothly back behind the actor. The camera automatically pulls inward
    /// if a building or tall wall stands between the actor and the eye.
    pub fn follow_camera(&mut self, center_m: [f64; 2], turn_deg: Option<f64>, moving: bool) {
        self.follow_camera_view(center_m, turn_deg, moving, None, None);
    }

    /// Like [`Step::follow_camera`], with an optional desired perspective
    /// `distance_m` (metres from target, e.g. over the shoulder on foot, wider
    /// behind a car) and `tilt_deg` (degrees above the horizon, clamped to
    /// `10..=75`). Building occlusion pulls distance inward automatically.
    pub fn follow_camera_view(
        &mut self,
        center_m: [f64; 2],
        turn_deg: Option<f64>,
        moving: bool,
        distance_m: Option<f64>,
        tilt_deg: Option<f64>,
    ) {
        let s = self.world.cell;
        let center = [(center_m[0] / s) as f32, (center_m[1] / s) as f32];
        let turn = turn_deg.filter(|t| t.is_finite()).map(|t| t as f32);
        let distance = distance_m.filter(|d| d.is_finite() && *d > 0.0).map(|d| (d / s) as f32);
        let tilt = tilt_deg.filter(|t| t.is_finite()).map(|t| t as f32);
        self.world.set_camera_follow(CameraFollow { center, turn, moving, distance, tilt });
    }

    /// Does the physics move it (a free thing with `body`)?
    pub fn has_body(&self, id: EntityId) -> bool {
        self.entity(id).body.is_some()
    }

    /// Who is within `distance` metres of `point`, measured to the edge of
    /// each one's body (a free thing's circle, the cells a thing on cells
    /// covers), in id order: a question to the cell index. `None` past the
    /// step's limit on such questions (E0307); ask again in the next step.
    pub fn near(&mut self, point: [f64; 2], distance: f64) -> Option<Vec<EntityId>> {
        self.world.near(point, distance)
    }

    /// What stops `mover` entering `cell`: an enabled solid, pushable or
    /// actor covering it (the cell index's answer).
    pub fn blocker(&self, cell: [i32; 2], mover: EntityId) -> Option<EntityId> {
        self.world.blocker_at(cell, mover).map(|(id, _)| id)
    }

    /// What takes up `cell` for placement, if anything.
    pub fn taken(&self, cell: [i32; 2]) -> Option<EntityId> {
        self.world.taken_by(cell)
    }

    /// The first enabled copy of one of `prefabs` that takes up `cell`.
    pub fn copy_on(&self, cell: [i32; 2], prefabs: &[&str]) -> Option<EntityId> {
        let names: Vec<String> = prefabs.iter().map(|p| p.to_string()).collect();
        self.world.copy_on(cell, &names)
    }

    /// Is `cell` on the ground (always, in a world without one)?
    pub fn inside(&self, cell: [i32; 2]) -> bool {
        self.world.ground.as_ref().is_none_or(|g| g.contains(cell))
    }

    /// The terrain of `cell`, in a scene with a ground map.
    pub fn terrain(&self, cell: [i32; 2]) -> Option<&str> {
        let g = self.world.ground.as_ref().filter(|g| g.has_map)?;
        g.terrain_at(cell).map(|t| t.name.as_str())
    }

    /// The road network: the cells of the prefabs the game named as roads.
    pub fn roads(&mut self) -> Roads<'_, 'w> {
        Roads { step: self }
    }

    // ---- changes

    /// Switch an entity on or off (an `action` event, as `enable` writes).
    pub fn enable(&mut self, id: EntityId, on: bool) {
        self.world.enable_by_code(id, on, self.system);
    }

    /// Place a new copy of `prefab` with its back corner on `cell`, turned as
    /// the prefab is, if it fits as a `spawn` would (inside the ground, a
    /// terrain it may stand on, nothing in the way, its `place` rules). The
    /// prefab must be one the game spawns ([`Game::spawns`]) or a scene's
    /// `spawn` names. `Err` says why not; nothing is paid.
    pub fn spawn(&mut self, prefab: &str, cell: [i32; 2]) -> Result<EntityId, Refusal> {
        let turn = self.world.template(prefab).map_or(0, |t| t.turn);
        self.world.spawn_by_code(prefab, cell, turn, self.system)
    }

    /// [`Step::spawn`], turned `quarter_turns` quarter turns.
    pub fn spawn_turned(&mut self, prefab: &str, cell: [i32; 2], quarter_turns: u8) -> Result<EntityId, Refusal> {
        self.world.spawn_by_code(prefab, cell, quarter_turns % 4, self.system)
    }

    /// Add a copy of `prefab` on `cell` with no placement rule checked (as
    /// [`Step::put`] checks nothing): for a walker or a cart, which stands on
    /// a road cell that a road takes up. Counts, `spawned` and the event log
    /// follow as for a spawn.
    pub fn spawn_unchecked(&mut self, prefab: &str, cell: [i32; 2]) -> Result<EntityId, Refusal> {
        self.world.spawn_unchecked_by_code(prefab, cell, self.system)
    }

    /// Turn `id` to face `quarter_turns` quarter turns from +x toward +y
    /// (0 to 3), as `turn` in a file does: its shapes turn about the middle
    /// of its cells, and a footprint of w x h covers h x w at an odd turn.
    pub fn turn(&mut self, id: EntityId, quarter_turns: u8) {
        self.world.turn_by_code(id, quarter_turns);
    }

    /// Emit a signal from `id`, as a data rule would: the `[[connect]]`
    /// tables that listen run in this step's dispatch (or the next step's,
    /// from [`Phase::AfterSignals`]).
    pub fn emit(&mut self, id: EntityId, signal: &str) {
        self.world.emit_by_code(id, signal);
    }

    /// Say something about `id`: a `custom` event, written only if asked for
    /// (the first 256 of a step, or a watch on it). `word` is what a playtest
    /// matches: `[[expect]] event = "custom", entity = "ana", signal = "waits"`.
    pub fn say(&mut self, id: EntityId, word: &str) {
        self.say_with(id, None, word, |_| String::new());
    }

    /// [`Step::say`] with another party and a detail, built only if the
    /// event is written.
    pub fn say_with(
        &mut self,
        id: EntityId,
        other: Option<EntityId>,
        word: &str,
        detail: impl FnOnce(&World) -> String,
    ) {
        let system = self.system;
        self.world.log_with(EventKind::Custom, Some(id), other, |w| {
            let who = w.get(id).map_or_else(|| format!("#{id}"), Entity::describe);
            let detail = detail(w);
            let detail = if detail.is_empty() { String::new() } else { format!(": {detail}") };
            let mut data = Json::object().with("signal", word).with("system", system);
            if let Some(o) = other {
                data.set("other", o);
            }
            (format!("{who} {word}{detail} ({system})"), data)
        });
    }

    /// Queue a one-shot sound for this step's [`SoundList`](crate::SoundList).
    /// When `entity` is `Some`, the sound carries that entity's id, name and
    /// world position so players can place it spatially.
    pub fn play_sound(&mut self, name: &str, volume: f32, pitch: f32, entity: Option<EntityId>) {
        self.world.push_sound(name, volume, pitch, entity, false);
    }

    /// Queue a continuous looping sound for this step's [`SoundList`](crate::SoundList).
    pub fn loop_sound(&mut self, name: &str, volume: f32, pitch: f32, entity: Option<EntityId>) {
        self.world.push_sound(name, volume, pitch, entity, true);
    }

    /// Set or clear the active background music track in the sound list.
    pub fn set_music(&mut self, track: Option<&str>) {
        self.world.set_music(track);
    }

    /// The active background music track, if any.
    pub fn music(&self) -> Option<&str> {
        self.world.music()
    }
}

/// The road network, asked from a [`Step`] ([`Step::roads`]).
pub struct Roads<'s, 'w> {
    step: &'s mut Step<'w>,
}

impl std::fmt::Debug for Roads<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Roads").field("prefabs", &self.step.world.road_prefabs()).finish()
    }
}

impl Roads<'_, '_> {
    /// The way from `from` toward `goal` (cells; those that are road cells
    /// count) along the roads: the next cell, [`Way::Here`] on a goal cell,
    /// [`Way::NoWay`], or [`Way::Cut`] past the step's limit on searches.
    pub fn toward(&mut self, from: [i32; 2], goal: &[[i32; 2]]) -> Way {
        self.step.world.way(from, goal)
    }

    /// How many cells along the roads `from` is from `goal`.
    pub fn distance(&mut self, from: [i32; 2], goal: &[[i32; 2]]) -> Option<u32> {
        self.step.world.road_distance(from, goal)
    }

    /// The road cells beside entity `id`: its doors.
    pub fn beside(&self, id: EntityId) -> Vec<[i32; 2]> {
        self.step.world.roads_beside(id)
    }

    /// Is `cell` a road cell?
    pub fn is_road(&self, cell: [i32; 2]) -> bool {
        self.step.world.is_road(cell)
    }
}
