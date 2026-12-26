//! `rwgpuengine_sim` — the deterministic core. Runs without a screen.
//!
//! The world advances in fixed steps ([`World::tick`]). Given the same scene,
//! seed and input, every step produces bit-identical state on every platform,
//! native or wasm, with or without a GPU (ADR 0005). [`World::state_hash`]
//! makes that checkable in one comparison.
//!
//! Built-in behaviors (components): `mover`, `patrol`, `wander`, `trigger`.
//! Signals flow through `[[connect]]` wiring; every step of that, including
//! refusals, is written to the [`events::EventLog`].

pub mod code;
pub mod dump;
pub mod events;
pub mod input;
pub mod sound;
pub mod world;

pub use code::{Game, Phase, Roads, Step, System};
pub use events::{EVENT_DOCS, Event, EventDoc, EventKind, EventLog, Watch, events_markdown};
pub use input::{ActionSet, InputFrame, Tap};
pub use sound::{SoundItem, SoundList};
#[cfg(feature = "city")]
pub use world::city_traffic::{
    ACCEL_MPS2, CAR_LENGTH_M, CityCarView, CityTraffic, CityTrafficAudit, CityTrafficStats, DEFAULT_DRAWN_CAP,
    DEFAULT_GREEN_SECONDS, ENTRY_CLEAR_M, HEADWAY_S, MAX_DRAWN_CAP, MIN_GAP_M, TimedTrip, TripStart,
};
#[cfg(feature = "district")]
pub use world::district::{Crossing, DistrictWorld, EmptyLot, Lane, LotCollider, PostCollider};
#[cfg(feature = "city")]
pub use world::lots::{CityLot, CityLots, CityZone};
#[cfg(feature = "city")]
pub use world::network::{
    BuildScratch, CELL_COST_NUM, ComponentInfo, LaneKey, NONE_NODE, ROAD_DIRS, RoadEdge, RoadGraph, RoadLane, RoadNode,
    edge_cost,
};
#[cfg(feature = "city")]
pub use world::population::{Population, PopulationStats, PopulationUse};
#[cfg(feature = "city")]
pub use world::routes::{CityRoute, DEFAULT_ROUTES_PER_STEP, PathResult, RouteOutcome, RouteTicket, Router};
#[cfg(feature = "district")]
pub use world::traffic::{TrafficAudit, TrafficCar, TrafficPerson, TrafficStats, TrafficWorld};
pub use world::{
    CameraFollow, Condition, Connection, ConnectionCoverage, Entity, EntityId, Hit, LimitHit, NoSystems, Refusal,
    Systems, Way, World,
};

/// Rebuild probe for `cargo xtask budgets`: changing this env var makes
/// cargo recompile this crate (and its dependents) exactly as an edit would,
/// without touching any source file.
#[doc(hidden)]
pub const REBUILD_PROBE: Option<&str> = option_env!("RWGPU_REBUILD_PROBE");

#[cfg(all(test, feature = "city"))]
mod city_traffic_tests;
#[cfg(test)]
mod district_tests;
#[cfg(test)]
mod equivalence;
#[cfg(test)]
mod free_tests;
#[cfg(all(test, feature = "city"))]
mod network_tests;
#[cfg(test)]
mod oracle;
#[cfg(all(test, feature = "physics"))]
mod physics_tests;
#[cfg(test)]
mod place_tests;
#[cfg(all(test, feature = "city"))]
mod route_tests;
#[cfg(test)]
mod scale_tests;
#[cfg(test)]
mod tests;
#[cfg(all(test, feature = "district", feature = "physics"))]
mod traffic_tests;
