//! Routed city traffic on [`RoadGraph`](super::network::RoadGraph) with `f64`
//! exact operations, timed signals, lazy re-routing on road edits, and a drawn-car
//! cap with timed fallback (piece E8.3, ADR 0048).
//!
//! - Hot per-car motion state (`CarMotion`: 24 bytes — `lane`, `next_lane`,
//!   `s`, `v`) is stored separately from cold route metadata (`CarMeta`) so
//!   following cars touch only 24 bytes per car in the hot loop.
//! - Every lane carries a `VecDeque<u32>` of car indices front-to-back (largest
//!   `s` first). Once warm, stepping allocates nothing.
//! - Each car stores its route as stable [`LaneKey`]s (`(start_cell, dir)`).
//!   When a road edit rebuilds `RoadGraph`, only active cars remap their
//!   *current* lane by `LaneKey`: cars on a removed segment are evicted and
//!   re-routed from its start cell, while cars whose *future* lane disappeared
//!   are never scanned eagerly — they discover it lazily at the crossing before
//!   that lane and re-route there (bounded by `ROUTE_NODES_PER_STEP`).
//! - Trips beyond `drawn_cap` (default 16,384; configurable up to 100,000) are
//!   scheduled at the first tick covering their route's travel time,
//!   and both kinds are counted for playtests.

use std::collections::VecDeque;

use rwgpuengine_core::hash::Hasher64;
use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits::{CITY_DRAWN_CARS, CITY_TRIPS, ROUTE_NODES_PER_STEP};

use super::World;
use super::network::{LaneKey, NONE_NODE, RoadGraph};
use super::routes::{CityRoute, PathResult, Router};
use crate::events::EventKind;

mod timed;
use timed::TimedTrips;

/// Standard vehicle length in metres.
pub const CAR_LENGTH_M: f64 = 4.8;
/// Minimum bumper-to-bumper gap in metres.
pub const MIN_GAP_M: f64 = 2.0;
/// Free space required at the start of a lane for a vehicle to enter (metres).
pub const ENTRY_CLEAR_M: f64 = CAR_LENGTH_M + MIN_GAP_M;
/// Vehicle acceleration in metres per second squared.
pub const ACCEL_MPS2: f64 = 2.0;
/// Desired time headway to the car ahead or stop line (seconds).
pub const HEADWAY_S: f64 = 1.0;
/// Default duration of each green phase at signalled crossings (seconds).
pub const DEFAULT_GREEN_SECONDS: f64 = 12.0;
/// Default cap of drawn cars on lanes (city-builder study C2 / C3 / 4.4).
pub const DEFAULT_DRAWN_CAP: usize = 16_384;
/// Maximum configurable drawn-car cap (study reach, 4.1).
pub const MAX_DRAWN_CAP: usize = CITY_DRAWN_CARS.value as usize;

/// Sentinel in `CarMotion::next_lane` meaning the car is on the final lane of
/// its route and will arrive at the end of this lane.
const LAST_LANE: u32 = u32::MAX - 1;
/// Sentinel in `CarMotion::next_lane` meaning the car's destination is no longer
/// reachable from this lane's end and it will despawn as stranded at the crossing.
const STRANDED_LANE: u32 = u32::MAX - 2;

/// Hot per-step motion state (24 bytes; 2.6 cars per 64-byte cache line).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct CarMotion {
    lane: u32,
    next_lane: u32,
    s: f64,
    v: f64,
}

/// Cold per-car routing metadata (touched only on spawn, lane transitions,
/// road edits, and lazy re-routes).
#[derive(Clone, Debug, Default)]
struct CarMeta {
    keys: Vec<LaneKey>,
    at: u32,
    who: u32,
    dest_cell: [i32; 2],
    alive: bool,
}

/// Read-only snapshot of one active routed car (for rendering, inspection, tests).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CityCarView {
    pub id: u32,
    pub who: u32,
    pub lane: u32,
    pub s: f64,
    pub v: f64,
    pub at: u32,
    pub route_len: usize,
    pub dest_cell: [i32; 2],
}

/// A trip above `drawn_cap` that advances by its route's free-flow travel time
/// instead of occupying a lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedTrip {
    pub who: u32,
    pub dest_cell: [i32; 2],
    pub remaining_s: f64,
}

/// Pending re-route for a car evicted from a bulldozed segment (re-routed on
/// the next step from `from_cell` — or `alt_cell` if `from_cell` was itself
/// removed — to `dest_cell` within the route node limit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EvictedTrip {
    who: u32,
    from_cell: [i32; 2],
    alt_cell: Option<[i32; 2]>,
    dest_cell: [i32; 2],
}

/// Result of attempting to start a routed city trip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TripStart {
    /// Placed as a drawn vehicle on the road network (`car_id`).
    Driving(u32),
    /// Over `drawn_cap`: accepted as a timed trip (not drawn).
    Timed,
    /// Immediate arrival (`from` and `to` resolved to the same node).
    ArrivedImmediately,
    /// Under `drawn_cap`, but the first lane currently has no entry room; caller may retry.
    WaitingRoom,
    /// No connected road route exists between origin and destination.
    NoRoute,
    /// Cut by `ROUTE_NODES_PER_STEP` (`E0310`) or `CITY_TRIPS` (`E0311`).
    Cut,
}

/// Cumulative counters of [`CityTraffic`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CityTrafficStats {
    pub arrived: u64,
    pub timed_arrived: u64,
    pub turns: u64,
    pub rerouted: u64,
    pub evicted: u64,
    pub stranded: u64,
    pub held_at_entry: u64,
    pub red_light_entries: u64,
}

/// Invariant check summary returned by [`CityTraffic::audit`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CityTrafficAudit {
    pub driving: usize,
    pub timed: usize,
    pub out_of_lane: u64,
    pub overlapping: u64,
    pub on_removed_segment: u64,
    pub red_light_entries: u64,
    pub rerouted: u64,
    pub evicted: u64,
    pub stranded: u64,
    pub arrived: u64,
    pub timed_arrived: u64,
}

impl CityTrafficAudit {
    /// True when every traffic invariant holds with zero violations.
    pub fn is_clean(&self) -> bool {
        self.out_of_lane == 0 && self.overlapping == 0 && self.on_removed_segment == 0 && self.red_light_entries == 0
    }
}

/// Details of one lazy or post-eviction re-route event emitted during a step.
#[derive(Clone, Copy, Debug)]
pub(super) struct RerouteNotice {
    pub car_id: u32,
    pub who: u32,
    pub at: [i32; 2],
    pub to: [i32; 2],
    pub lanes: usize,
}

#[derive(Clone, Copy, Debug)]
enum PendingMove {
    Arrive(u32),
    Strand(u32),
    Turn(u32),
}

/// City traffic on the player's [`RoadGraph`] (ADR 0048).
#[derive(Clone, Debug)]
pub struct CityTraffic {
    motion: Vec<CarMotion>,
    meta: Vec<CarMeta>,
    free: Vec<u32>,
    /// Active cars on each lane of `RoadGraph`, front (largest `s`) first.
    lanes: Vec<VecDeque<u32>>,
    /// Number of active drawn cars on lanes.
    active: usize,
    /// Maximum drawn cars on lanes; trips above this run as `timed`.
    pub drawn_cap: usize,
    /// Duration of each green phase in seconds (default 12.0).
    pub green_seconds: f64,
    /// Duration of each green phase in frames (`max(1)`).
    pub green_frames: u64,
    /// Trips over `drawn_cap` grouped by arrival tick.
    timed: TimedTrips,
    /// Cars evicted from bulldozed segments, waiting to re-route from their
    /// removed segment's start cell.
    evicted_queue: VecDeque<EvictedTrip>,
    /// Graph version that `lanes` is currently synced to.
    synced_version: u64,
    /// Cumulative statistics.
    pub stats: CityTrafficStats,
    /// Arrivals during the latest step: `(who, dest_cell)`.
    arrivals: Vec<(u32, [i32; 2])>,
    pub(super) stranded: Vec<u32>,
    /// Re-routes during the latest step (converted to `EventKind::Custom` via `World::wants`).
    reroute_notices: Vec<RerouteNotice>,
    /// Reusable per-step move buffer (zero allocations once warm).
    moves: Vec<PendingMove>,
    /// Reusable scratch buffer for A* lane output during lazy re-routing.
    reroute_lanes: Vec<u32>,
}

impl Default for CityTraffic {
    fn default() -> Self {
        CityTraffic::new(60)
    }
}

impl CityTraffic {
    pub fn new(tick_rate: u32) -> CityTraffic {
        let hz = tick_rate.max(1);
        CityTraffic {
            motion: Vec::new(),
            meta: Vec::new(),
            free: Vec::new(),
            lanes: Vec::new(),
            active: 0,
            drawn_cap: DEFAULT_DRAWN_CAP,
            green_seconds: DEFAULT_GREEN_SECONDS,
            green_frames: ((DEFAULT_GREEN_SECONDS * f64::from(hz)).round() as u64).max(1),
            timed: TimedTrips::new(1.0 / f64::from(hz)),
            evicted_queue: VecDeque::new(),
            synced_version: 0,
            stats: CityTrafficStats::default(),
            arrivals: Vec::new(),
            stranded: Vec::new(),
            reroute_notices: Vec::new(),
            moves: Vec::new(),
            reroute_lanes: Vec::new(),
        }
    }

    /// True when no city traffic has been configured or spawned (so non-city
    /// worlds keep their exact state hashes).
    pub fn is_pristine(&self) -> bool {
        self.active == 0
            && self.timed.is_empty()
            && self.evicted_queue.is_empty()
            && self.drawn_cap == DEFAULT_DRAWN_CAP
            && self.green_seconds == DEFAULT_GREEN_SECONDS
            && self.stats == CityTrafficStats::default()
    }

    /// Update `green_frames` when the world's tick rate changes.
    pub fn set_tick_rate(&mut self, tick_rate: u32) {
        let hz = tick_rate.max(1);
        self.timed.set_interval(1.0 / f64::from(hz));
        self.green_frames = ((self.green_seconds * f64::from(hz)).round() as u64).max(1);
    }

    /// Configure the green phase duration in seconds (at least 1.0 s).
    pub fn set_green_seconds(&mut self, seconds: f64, tick_rate: u32) {
        self.green_seconds = seconds.max(1.0);
        self.set_tick_rate(tick_rate);
    }

    /// Configure the drawn-car cap (`0..=MAX_DRAWN_CAP`).
    pub fn set_drawn_cap(&mut self, cap: usize) {
        self.drawn_cap = cap.min(MAX_DRAWN_CAP);
    }

    /// Number of drawn cars currently driving on lanes.
    pub fn driving(&self) -> usize {
        self.active
    }

    /// Number of timed trips currently in transit above `drawn_cap`.
    pub fn timed_count(&self) -> usize {
        self.timed.len()
    }

    /// Number of cars evicted from bulldozed segments awaiting re-route.
    pub fn evicted_waiting(&self) -> usize {
        self.evicted_queue.len()
    }

    /// Active timed trips in arrival order. Remaining seconds are calculated
    /// only when requested, once per change or step.
    pub fn timed_trips(&self) -> &[TimedTrip] {
        self.timed.snapshot()
    }

    /// Trips that arrived during the latest step: `(who, dest_cell)`.
    pub fn arrivals(&self) -> &[(u32, [i32; 2])] {
        &self.arrivals
    }

    /// Snapshot of active car `id`, if alive.
    pub fn car(&self, id: u32) -> Option<CityCarView> {
        let meta = self.meta.get(id as usize)?;
        if !meta.alive {
            return None;
        }
        let m = self.motion[id as usize];
        Some(CityCarView {
            id,
            who: meta.who,
            lane: m.lane,
            s: m.s,
            v: m.v,
            at: meta.at,
            route_len: meta.keys.len(),
            dest_cell: meta.dest_cell,
        })
    }

    /// Iterate over all active drawn cars in deterministic lane order (front to back).
    pub fn iter_cars(&self) -> impl Iterator<Item = CityCarView> + '_ {
        self.lanes.iter().flat_map(|q| q.iter().copied()).map(|id| {
            let m = self.motion[id as usize];
            let meta = &self.meta[id as usize];
            CityCarView {
                id,
                who: meta.who,
                lane: m.lane,
                s: m.s,
                v: m.v,
                at: meta.at,
                route_len: meta.keys.len(),
                dest_cell: meta.dest_cell,
            }
        })
    }

    /// Minimum entry clearance on a lane of length `len` (6.8 m on standard 8 m
    /// city cells; scaled safely if a unit test uses tiny cells).
    #[inline]
    fn entry_clear(len: f64) -> f64 {
        ENTRY_CLEAR_M.min(len)
    }

    /// Minimum bumper-to-bumper body length on a lane of length `len`.
    #[inline]
    fn car_body_len(len: f64) -> f64 {
        CAR_LENGTH_M.min(len * 0.5)
    }

    /// True when `lane` has room at its entry for another vehicle.
    #[inline]
    pub fn has_room(&self, net: &RoadGraph, lane: u32) -> bool {
        let Some(q) = self.lanes.get(lane as usize) else {
            return false;
        };
        let clear = Self::entry_clear(net.lanes[lane as usize].length_m);
        q.back().is_none_or(|&cid| self.motion[cid as usize].s >= clear)
    }

    /// Ensure `self.lanes` matches `net.lanes.len()` and `net.version`.
    /// When `net.version` changed (a road edit rebuilt `RoadGraph`), remaps
    /// every active car's *current* lane by `LaneKey` without scanning future
    /// routes: cars on removed segments leave them and enqueue for re-routing
    /// from the removed segment's start cell; cars on split segments whose
    /// `s > new_len` advance onto the continuation lane or clamp safely.
    pub fn sync_to_network(&mut self, net: &RoadGraph) {
        if self.synced_version == net.version && self.lanes.len() == net.lanes.len() {
            return;
        }
        let mut new_lanes: Vec<VecDeque<u32>> = (0..net.lanes.len()).map(|_| VecDeque::new()).collect();
        if self.active > 0 {
            let old_lanes = std::mem::take(&mut self.lanes);
            for mut q in old_lanes {
                let Some(&front_cid) = q.front() else {
                    continue;
                };
                // Every car in `q` shares the same current `LaneKey`: look it up ONCE per lane.
                let lane_key = self.meta[front_cid as usize].keys[self.meta[front_cid as usize].at as usize];
                let Some(new_lid) = net.lane_by_key(lane_key) else {
                    // The entire segment was removed: evict every car on it without extra lookups.
                    while let Some(cid) = q.pop_front() {
                        let meta = &self.meta[cid as usize];
                        if !meta.alive {
                            continue;
                        }
                        let who = meta.who;
                        let dest_cell = meta.dest_cell;
                        let alt_cell = meta.keys.get((meta.at as usize) + 1).map(|k| k.start);
                        self.despawn_inner(cid);
                        self.stats.evicted += 1;
                        self.evicted_queue.push_back(EvictedTrip {
                            who,
                            from_cell: lane_key.start,
                            alt_cell,
                            dest_cell,
                        });
                    }
                    continue;
                };

                let new_len = net.lanes[new_lid as usize].length_m;
                // Fast path: surviving lane not shortened past its lead car — move the entire
                // `VecDeque` with zero heap reallocations and update only 24-byte `CarMotion`.
                if new_lanes[new_lid as usize].is_empty() && self.motion[front_cid as usize].s <= new_len {
                    let body = Self::car_body_len(new_len);
                    let mut prev_s: Option<f64> = None;
                    let mut ok = true;
                    for &cid in &q {
                        let s = self.motion[cid as usize].s;
                        if !self.meta[cid as usize].alive || prev_s.is_some_and(|ps| ps - s < body) {
                            ok = false;
                            break;
                        }
                        prev_s = Some(s);
                    }
                    if ok {
                        for &cid in &q {
                            let m = &mut self.motion[cid as usize];
                            m.lane = new_lid;
                            m.next_lane = NONE_NODE;
                        }
                        new_lanes[new_lid as usize] = q;
                        continue;
                    }
                }

                // Slow path: lane shortened by a mid-edge split or needs per-car clamping/eviction.
                while let Some(cid) = q.pop_front() {
                    let meta = &self.meta[cid as usize];
                    if !meta.alive {
                        continue;
                    }
                    let cur_key = meta.keys[meta.at as usize];
                    let alt_cell = meta.keys.get((meta.at as usize) + 1).map(|k| k.start);
                    let mut placed_lid = new_lid;
                    let mut placed_s = self.motion[cid as usize].s;
                    let mut placed_v = self.motion[cid as usize].v;

                    // If a mid-edge T-junction shortened this lane behind the car, try to place it
                    // onto the continuation lane in the same direction (or clamp to the new stop line).
                    if placed_s > new_len {
                        let cont_key = LaneKey {
                            start: net.nodes[net.lanes[new_lid as usize].to as usize].cell,
                            dir: cur_key.dir,
                        };
                        if let Some(cont_lid) = net.lane_by_key(cont_key) {
                            let cont_len = net.lanes[cont_lid as usize].length_m;
                            let rem_s = (placed_s - new_len).min(cont_len);
                            let clear = Self::entry_clear(cont_len);
                            let fits = new_lanes[cont_lid as usize]
                                .back()
                                .is_none_or(|&b| self.motion[b as usize].s >= rem_s + clear);
                            if fits {
                                placed_lid = cont_lid;
                                placed_s = rem_s;
                                let at = self.meta[cid as usize].at as usize;
                                self.meta[cid as usize].keys[at] = cont_key;
                            } else {
                                placed_s = new_len;
                                placed_v = 0.0;
                            }
                        } else {
                            placed_s = new_len;
                            placed_v = 0.0;
                        }
                    }

                    // Keep strict front-to-back non-overlapping order on `placed_lid`.
                    let placed_len = net.lanes[placed_lid as usize].length_m;
                    let body = Self::car_body_len(placed_len);
                    if let Some(&ahead_id) = new_lanes[placed_lid as usize].back() {
                        let ahead_s = self.motion[ahead_id as usize].s;
                        let max_s = (ahead_s - body - MIN_GAP_M.min(placed_len * 0.25)).max(0.0);
                        if placed_s > max_s {
                            placed_s = max_s;
                            placed_v = 0.0;
                        }
                        if ahead_s - placed_s < body {
                            // Too crowded after shortening: evict cleanly and re-route from start.
                            let who = self.meta[cid as usize].who;
                            let dest_cell = self.meta[cid as usize].dest_cell;
                            self.despawn_inner(cid);
                            self.stats.evicted += 1;
                            self.evicted_queue.push_back(EvictedTrip {
                                who,
                                from_cell: cur_key.start,
                                alt_cell,
                                dest_cell,
                            });
                            continue;
                        }
                    }
                    let m = &mut self.motion[cid as usize];
                    m.lane = placed_lid;
                    m.s = placed_s.clamp(0.0, placed_len);
                    m.v = placed_v;
                    // Force lazy resolution of `next_lane` only when this car approaches its crossing.
                    m.next_lane = NONE_NODE;
                    new_lanes[placed_lid as usize].push_back(cid);
                }
            }
        }
        self.lanes = new_lanes;
        self.synced_version = net.version;
    }

    /// An evicted car holds its slot until it is taken off the queue to
    /// restart, so a full city can always re-route without losing a trip.
    fn admit_trip(&mut self, who: u32, dest_cell: [i32; 2], seconds: f64) -> Option<TripStart> {
        if self.active + self.evicted_queue.len() + self.timed.len() >= CITY_TRIPS.get() {
            return Some(TripStart::Cut);
        }
        if self.active >= self.drawn_cap.min(MAX_DRAWN_CAP) {
            self.timed.schedule(TimedTrip { who, dest_cell, remaining_s: seconds.max(0.0) });
            return Some(TripStart::Timed);
        }
        None
    }

    /// Spawn a trip using a pre-solved [`CityRoute`] (zero routing work).
    /// Respects `drawn_cap`: trips beyond `drawn_cap` become [`TimedTrip`]s.
    pub fn spawn_on_route(&mut self, net: &RoadGraph, route: &CityRoute, who: u32) -> TripStart {
        self.sync_to_network(net);
        if route.keys.is_empty() {
            self.stats.arrived += 1;
            self.arrivals.push((who, route.to_cell));
            return TripStart::ArrivedImmediately;
        }
        if let Some(outcome) = self.admit_trip(who, route.to_cell, route.travel_seconds) {
            return outcome;
        }
        let Some(first_lid) = net.lane_by_key(route.keys[0]) else {
            return TripStart::NoRoute;
        };
        if !self.has_room(net, first_lid) {
            return TripStart::WaitingRoom;
        }
        let cid = self.alloc_car();
        let next_lane = if route.keys.len() > 1 {
            match net.lane_by_key(route.keys[1]) {
                Some(lid) if net.lanes[lid as usize].from == net.lanes[first_lid as usize].to => lid,
                _ => NONE_NODE,
            }
        } else {
            LAST_LANE
        };
        self.motion[cid as usize] = CarMotion { lane: first_lid, next_lane, s: 0.0, v: 0.0 };
        let meta = &mut self.meta[cid as usize];
        meta.keys.clear();
        meta.keys.extend_from_slice(&route.keys);
        meta.at = 0;
        meta.who = who;
        meta.dest_cell = route.to_cell;
        meta.alive = true;
        self.lanes[first_lid as usize].push_back(cid);
        self.active += 1;
        TripStart::Driving(cid)
    }

    /// Spawn a car directly from lane ids on `net` (used by benches & bulk setup).
    /// Respects `drawn_cap`.
    pub fn spawn_from_lane_ids(
        &mut self,
        net: &RoadGraph,
        lane_ids: &[u32],
        dest_cell: [i32; 2],
        travel_seconds: f64,
        who: u32,
    ) -> TripStart {
        self.sync_to_network(net);
        let Some(&first_lid) = lane_ids.first() else {
            self.stats.arrived += 1;
            self.arrivals.push((who, dest_cell));
            return TripStart::ArrivedImmediately;
        };
        if let Some(outcome) = self.admit_trip(who, dest_cell, travel_seconds) {
            return outcome;
        }
        if !self.has_room(net, first_lid) {
            return TripStart::WaitingRoom;
        }
        let cid = self.alloc_car();
        let next_lane = if lane_ids.len() > 1 { lane_ids[1] } else { LAST_LANE };
        self.motion[cid as usize] = CarMotion { lane: first_lid, next_lane, s: 0.0, v: 0.0 };
        let meta = &mut self.meta[cid as usize];
        meta.keys.clear();
        meta.keys.reserve(lane_ids.len());
        for &lid in lane_ids {
            meta.keys.push(net.lanes[lid as usize].key);
        }
        meta.at = 0;
        meta.who = who;
        meta.dest_cell = dest_cell;
        meta.alive = true;
        self.lanes[first_lid as usize].push_back(cid);
        self.active += 1;
        TripStart::Driving(cid)
    }

    fn alloc_car(&mut self) -> u32 {
        match self.free.pop() {
            Some(id) => id,
            None => {
                let id = self.motion.len() as u32;
                self.motion.push(CarMotion::default());
                self.meta.push(CarMeta::default());
                id
            }
        }
    }

    fn despawn_inner(&mut self, id: u32) {
        self.meta[id as usize].alive = false;
        self.free.push(id);
        self.active -= 1;
    }

    /// True when `lane` has a green light at its ending node on `frame`.
    /// Crossings of 3+ segments alternate E-W and N-S every `green_frames`;
    /// nodes with fewer than 3 edges have no light and are always open.
    #[inline]
    pub fn is_green(&self, net: &RoadGraph, lane: u32, frame: u64) -> bool {
        let l = &net.lanes[lane as usize];
        let end = l.to;
        if !net.nodes[end as usize].signal {
            return true;
        }
        let phase = (frame / self.green_frames + u64::from(end)) % 2;
        (phase == 0) == l.horizontal
    }

    /// Audit committed turns, including any that slipped past the movement
    /// guards. Read the approach axis from the stable lane key independently
    /// of the cached horizontal flag used by the driving rule.
    fn record_turn(&mut self, net: &RoadGraph, approach: u32, frame: u64) {
        self.stats.turns += 1;
        let lane = &net.lanes[approach as usize];
        if net.nodes[lane.to as usize].signal {
            let green_axis = ((frame / self.green_frames) ^ u64::from(lane.to)) & 1;
            if u64::from(lane.key.dir & 1) != green_axis {
                self.stats.red_light_entries += 1;
            }
        }
    }

    /// Count how many active cars have a future lane in their route that no
    /// longer exists in `net`. Used ONLY for benchmarking eager scanning vs
    /// lazy re-routing (`sim-bench city-traffic`); never called during a step.
    pub fn count_routes_missing_lane(&self, net: &RoadGraph) -> usize {
        let mut count = 0usize;
        for meta in &self.meta {
            if !meta.alive {
                continue;
            }
            let next_start = (meta.at as usize) + 1;
            if next_start < meta.keys.len() && meta.keys[next_start..].iter().any(|&k| net.lane_by_key(k).is_none()) {
                count += 1;
            }
        }
        count
    }

    /// Find the road edge in `net` used by the most active cars' remaining
    /// routes (one pass over active routes; used by `sim-bench city-traffic`).
    pub fn busiest_edge(&self, net: &RoadGraph) -> Option<u32> {
        if net.edges.is_empty() {
            return None;
        }
        let mut counts = vec![0u32; net.edges.len()];
        for meta in &self.meta {
            if !meta.alive {
                continue;
            }
            for &k in &meta.keys[meta.at as usize..] {
                if let Some(lid) = net.lane_by_key(k) {
                    counts[net.lanes[lid as usize].edge as usize] += 1;
                }
            }
        }
        let mut best = 0usize;
        for (eid, &c) in counts.iter().enumerate() {
            if c > counts[best] {
                best = eid;
            }
        }
        Some(best as u32)
    }

    /// Advance all drawn cars, timed trips, and queued evicted re-routes by one
    /// fixed step (`dt` seconds). Returns `(nodes_expanded, hit_node_limit)`.
    pub fn step(
        &mut self,
        net: &RoadGraph,
        router: &mut Router,
        frame: u64,
        dt: f64,
        route_budget: usize,
        node_budget: usize,
    ) -> (usize, bool) {
        self.arrivals.clear();
        self.stranded.clear();
        self.substep(net, router, frame, dt, route_budget, node_budget)
    }

    // The world consumes arrivals and strandings after *all* traffic substeps.
    fn substep(
        &mut self,
        net: &RoadGraph,
        router: &mut Router,
        frame: u64,
        dt: f64,
        route_budget: usize,
        node_budget: usize,
    ) -> (usize, bool) {
        self.sync_to_network(net);
        self.moves.clear();
        self.reroute_notices.clear();

        let mut expanded_total = 0usize;
        let mut cut = false;

        // 1. Visit only this tick's arrivals, FIFO for ties.
        self.stats.timed_arrived += self.timed.advance(dt, &mut self.arrivals) as u64;

        // 2. Re-route evicted cars (those whose segment was bulldozed) up to `route_budget`.
        let mut reroutes_used = 0usize;
        while reroutes_used < route_budget && !cut {
            let Some(ev) = self.evicted_queue.pop_front() else {
                break;
            };
            let Some((from_node, from_cell)) = net
                .resolve_cell(ev.from_cell)
                .map(|n| (n, ev.from_cell))
                .or_else(|| ev.alt_cell.and_then(|c| net.resolve_cell(c).map(|n| (n, c))))
            else {
                self.stranded.push(ev.who);
                self.stats.stranded += 1;
                continue;
            };
            let Some(to_node) = net.resolve_cell(ev.dest_cell) else {
                self.stranded.push(ev.who);
                self.stats.stranded += 1;
                continue;
            };
            let rem_nodes = node_budget.saturating_sub(expanded_total);
            let mut buf = std::mem::take(&mut self.reroute_lanes);
            reroutes_used += 1;
            let res = router.path_nodes(net, from_node, to_node, rem_nodes, &mut buf);
            match res {
                PathResult::Found { cost, expanded } => {
                    expanded_total = expanded_total.saturating_add(expanded);
                    let travel_s = (cost as f64) * net.cell_m * 1e-6;
                    match self.spawn_from_lane_ids(net, &buf, ev.dest_cell, travel_s, ev.who) {
                        TripStart::Driving(cid) => {
                            self.stats.rerouted += 1;
                            self.reroute_notices.push(RerouteNotice {
                                car_id: cid,
                                who: ev.who,
                                at: from_cell,
                                to: ev.dest_cell,
                                lanes: buf.len(),
                            });
                        }
                        TripStart::Timed => {
                            self.stats.rerouted += 1;
                            self.reroute_notices.push(RerouteNotice {
                                car_id: u32::MAX,
                                who: ev.who,
                                at: from_cell,
                                to: ev.dest_cell,
                                lanes: buf.len(),
                            });
                        }
                        TripStart::ArrivedImmediately => {
                            self.stats.rerouted += 1;
                        }
                        TripStart::WaitingRoom => {
                            // Keep waiting for room on the next step.
                            self.evicted_queue.push_back(ev);
                        }
                        TripStart::Cut => {
                            self.evicted_queue.push_front(ev);
                            self.reroute_lanes = buf;
                            break;
                        }
                        TripStart::NoRoute => {
                            self.stranded.push(ev.who);
                            self.stats.stranded += 1;
                        }
                    }
                }
                PathResult::NoRoute { expanded } => {
                    expanded_total = expanded_total.saturating_add(expanded);
                    self.stranded.push(ev.who);
                    self.stats.stranded += 1;
                }
                PathResult::Cut { expanded } => {
                    expanded_total = expanded_total.saturating_add(expanded);
                    self.evicted_queue.push_front(ev);
                    cut = true;
                }
            }
            self.reroute_lanes = buf;
        }

        if self.active == 0 {
            return (expanded_total, cut);
        }

        // 3. Car-following pass across every non-empty lane (zero allocations).
        let dv_max = ACCEL_MPS2 * dt;
        let can_fast_cruise = dt < HEADWAY_S;
        let n_lanes = self.lanes.len();
        for lane_idx in 0..n_lanes {
            let n = self.lanes[lane_idx].len();
            if n == 0 {
                continue;
            }
            let lane_id = lane_idx as u32;
            let lane_info = &net.lanes[lane_idx];
            let len = lane_info.length_m;
            let vmax = lane_info.speed_mps;
            let body_len = Self::car_body_len(len);
            let min_gap = MIN_GAP_M.min(len * 0.25);

            // Lead car (k = 0): far from the stop line (> vmax * HEADWAY_S away) the
            // braking curve exceeds `vmax` identically regardless of signal or next lane,
            // so we touch only its 24-byte `CarMotion`. Inside the approach zone we
            // check signal, next-lane room, and (if `next_lane == NONE_NODE`) lazily
            // resolve or re-route.
            let lead_id = self.lanes[lane_idx][0];
            let lead_s0 = self.motion[lead_id as usize].s;
            let ahead_s = if can_fast_cruise && len - lead_s0 > vmax * HEADWAY_S {
                let m = &mut self.motion[lead_id as usize];
                let next_v = (m.v + dv_max).min(vmax);
                m.v = next_v;
                m.s += next_v * dt;
                m.s
            } else {
                let mut next_lid = self.motion[lead_id as usize].next_lane;
                if next_lid == NONE_NODE {
                    next_lid = self.resolve_or_reroute_lead(
                        net,
                        router,
                        lane_id,
                        lead_id,
                        route_budget,
                        node_budget,
                        &mut reroutes_used,
                        &mut expanded_total,
                        &mut cut,
                    );
                }
                let can_pass = if next_lid == LAST_LANE || next_lid == STRANDED_LANE {
                    true
                } else if next_lid == NONE_NODE {
                    false
                } else {
                    self.is_green(net, lane_id, frame) && self.has_room(net, next_lid)
                };
                let m = &mut self.motion[lead_id as usize];
                let target_v = if can_pass { vmax } else { ((len - m.s) / HEADWAY_S).max(0.0) };
                let next_v = (m.v + dv_max).min(vmax).min(target_v);
                let next_s = m.s + next_v * dt;
                if can_pass {
                    m.v = next_v;
                    m.s = next_s;
                    if next_s >= len {
                        let kind = if next_lid == LAST_LANE {
                            PendingMove::Arrive(lead_id)
                        } else if next_lid == STRANDED_LANE {
                            PendingMove::Strand(lead_id)
                        } else {
                            PendingMove::Turn(lead_id)
                        };
                        self.moves.push(kind);
                    }
                } else if next_s >= len {
                    m.s = len;
                    m.v = 0.0;
                } else if next_v < 0.05 && len - m.s <= 0.10 {
                    m.v = 0.0;
                } else {
                    m.v = next_v;
                    m.s = next_s;
                }
                // Clamp the following car's reference to `len` so a lead car held back at
                // entry during pass 4 can never overlap the car right behind it.
                m.s.min(len)
            };

            // Following cars (k = 1..n): contiguous slice traversal touching ONLY 24-byte `CarMotion`.
            if n > 1 {
                let mut prev_s = ahead_s;
                let (s1, s2) = self.lanes[lane_idx].as_slices();
                let motion = &mut self.motion;
                let (first_tail, second_tail) = if s1.is_empty() { (&[][..], &s2[1..]) } else { (&s1[1..], s2) };
                for &cid in first_tail.iter().chain(second_tail.iter()) {
                    let mc = &mut motion[cid as usize];
                    let gap = prev_s - body_len - min_gap - mc.s;
                    let target_v = (gap / HEADWAY_S).max(0.0);
                    let next_v = (mc.v + dv_max).min(vmax).min(target_v);
                    let ceiling = (prev_s - body_len).min(len);
                    let mut next_s = mc.s + next_v * dt;
                    if next_s > ceiling {
                        next_s = ceiling.max(mc.s);
                        mc.v = 0.0;
                    } else {
                        mc.v = next_v;
                    }
                    mc.s = next_s.min(len);
                    prev_s = mc.s;
                }
            }
        }

        // 4. Commit arrivals and crossing turns (re-checking green & entry room to handle
        // two lanes converging on the same outgoing lane in the same step).
        let moves = std::mem::take(&mut self.moves);
        for mv in &moves {
            match *mv {
                PendingMove::Arrive(cid) => {
                    let lane_id = self.motion[cid as usize].lane;
                    let popped = self.lanes[lane_id as usize].pop_front();
                    debug_assert_eq!(popped, Some(cid));
                    let who = self.meta[cid as usize].who;
                    let end_cell = net.nodes[net.lanes[lane_id as usize].to as usize].cell;
                    self.arrivals.push((who, end_cell));
                    self.despawn_inner(cid);
                    self.stats.arrived += 1;
                }
                PendingMove::Strand(cid) => {
                    let lane_id = self.motion[cid as usize].lane;
                    let popped = self.lanes[lane_id as usize].pop_front();
                    debug_assert_eq!(popped, Some(cid));
                    self.despawn_inner(cid);
                    self.stranded.push(self.meta[cid as usize].who);
                    self.stats.stranded += 1;
                }
                PendingMove::Turn(cid) => {
                    let m = self.motion[cid as usize];
                    let lane_id = m.lane;
                    let next_lid = m.next_lane;
                    let len = net.lanes[lane_id as usize].length_m;
                    if next_lid >= net.lanes.len() as u32
                        || !self.is_green(net, lane_id, frame)
                        || !self.has_room(net, next_lid)
                    {
                        let mc = &mut self.motion[cid as usize];
                        mc.s = len;
                        mc.v = 0.0;
                        self.stats.held_at_entry += 1;
                        continue;
                    }
                    let popped = self.lanes[lane_id as usize].pop_front();
                    debug_assert_eq!(popped, Some(cid));
                    let next_len = net.lanes[next_lid as usize].length_m;
                    let clear = Self::entry_clear(next_len);
                    let max_enter = match self.lanes[next_lid as usize].back() {
                        Some(&back_id) => (self.motion[back_id as usize].s - clear).max(0.0),
                        None => next_len,
                    };
                    let enter_s = (m.s - len).max(0.0).min(max_enter).min(next_len);
                    let meta = &mut self.meta[cid as usize];
                    meta.at += 1;
                    let at = meta.at as usize;
                    let new_next = if at + 1 >= meta.keys.len() {
                        LAST_LANE
                    } else {
                        // Resolve next lane against `net`; if missing/split it stays `NONE_NODE`
                        // and will be lazily re-routed when this car approaches the next crossing.
                        let nk = meta.keys[at + 1];
                        match net.lane_by_key(nk) {
                            Some(lid) if net.lanes[lid as usize].from == net.lanes[next_lid as usize].to => lid,
                            _ => NONE_NODE,
                        }
                    };
                    let mc = &mut self.motion[cid as usize];
                    mc.lane = next_lid;
                    mc.next_lane = new_next;
                    mc.s = enter_s;
                    self.lanes[next_lid as usize].push_back(cid);
                    self.record_turn(net, lane_id, frame);
                }
            }
        }
        self.moves = moves;

        (expanded_total, cut)
    }

    /// Cold path: called only when a lead car approaches a crossing with an
    /// unresolved `next_lane` (after a road edit or broken route). Resolves the
    /// next `LaneKey` against `net` or lazily re-routes from `lane.to` to
    /// `dest_cell` within `route_budget` / `node_budget`.
    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn resolve_or_reroute_lead(
        &mut self,
        net: &RoadGraph,
        router: &mut Router,
        lane_id: u32,
        cid: u32,
        route_budget: usize,
        node_budget: usize,
        reroutes_used: &mut usize,
        expanded_total: &mut usize,
        cut: &mut bool,
    ) -> u32 {
        let cur_end = net.lanes[lane_id as usize].to;
        let at = self.meta[cid as usize].at as usize;
        let rlen = self.meta[cid as usize].keys.len();
        let dest_cell = self.meta[cid as usize].dest_cell;
        if at + 1 >= rlen {
            if net.resolve_cell(dest_cell) == Some(cur_end) {
                self.motion[cid as usize].next_lane = LAST_LANE;
                return LAST_LANE;
            }
        } else {
            let next_key = self.meta[cid as usize].keys[at + 1];
            if let Some(lid) = net.lane_by_key(next_key)
                && net.lanes[lid as usize].from == cur_end
            {
                self.motion[cid as usize].next_lane = lid;
                return lid;
            }
        }
        // Lazy re-routing: future lane disappeared (or this final lane was split/shortened
        // before reaching `dest_cell`) — re-route right here!
        if *cut || *reroutes_used >= route_budget {
            // Hold cleanly at stop line until the next step's route budget.
            return NONE_NODE;
        }
        let Some(dest_node) = net.resolve_cell(dest_cell) else {
            self.meta[cid as usize].keys.truncate(at + 1);
            self.motion[cid as usize].next_lane = STRANDED_LANE;
            return STRANDED_LANE;
        };
        if cur_end == dest_node {
            self.meta[cid as usize].keys.truncate(at + 1);
            self.motion[cid as usize].next_lane = LAST_LANE;
            return LAST_LANE;
        }
        let rem_nodes = node_budget.saturating_sub(*expanded_total);
        let mut buf = std::mem::take(&mut self.reroute_lanes);
        *reroutes_used += 1;
        let res = router.path_nodes(net, cur_end, dest_node, rem_nodes, &mut buf);
        let out = match res {
            PathResult::Found { expanded, .. } => {
                *expanded_total = expanded_total.saturating_add(expanded);
                if buf.is_empty() {
                    self.meta[cid as usize].keys.truncate(at + 1);
                    self.motion[cid as usize].next_lane = LAST_LANE;
                    LAST_LANE
                } else {
                    let cur_key = net.lanes[lane_id as usize].key;
                    let new_next = buf[0];
                    let new_len = buf.len();
                    let who = self.meta[cid as usize].who;
                    let meta = &mut self.meta[cid as usize];
                    meta.keys.clear();
                    meta.keys.push(cur_key);
                    for &lid in &buf {
                        meta.keys.push(net.lanes[lid as usize].key);
                    }
                    meta.at = 0;
                    self.motion[cid as usize].next_lane = new_next;
                    self.stats.rerouted += 1;
                    self.reroute_notices.push(RerouteNotice {
                        car_id: cid,
                        who,
                        at: net.nodes[cur_end as usize].cell,
                        to: dest_cell,
                        lanes: new_len,
                    });
                    new_next
                }
            }
            PathResult::NoRoute { expanded } => {
                *expanded_total = expanded_total.saturating_add(expanded);
                self.meta[cid as usize].keys.truncate(at + 1);
                self.motion[cid as usize].next_lane = STRANDED_LANE;
                STRANDED_LANE
            }
            PathResult::Cut { expanded } => {
                *expanded_total = expanded_total.saturating_add(expanded);
                *cut = true;
                NONE_NODE
            }
        };
        self.reroute_lanes = buf;
        out
    }

    /// Audit every active car on every lane against `net`: verifies zero cars
    /// out of lane, zero overlapping cars, zero cars on a removed segment, and
    /// zero red-light entries.
    pub fn audit(&self, net: &RoadGraph) -> CityTrafficAudit {
        let mut out_of_lane = 0u64;
        let mut overlapping = 0u64;
        let mut on_removed_segment = 0u64;
        let mut seen = 0usize;

        for (lane_idx, q) in self.lanes.iter().enumerate() {
            let Some(lane) = net.lanes.get(lane_idx) else {
                on_removed_segment += q.len() as u64;
                seen += q.len();
                continue;
            };
            let len = lane.length_m;
            let body = Self::car_body_len(len);
            let mut prev_s: Option<f64> = None;
            for &cid in q {
                seen += 1;
                let m = self.motion[cid as usize];
                let meta = &self.meta[cid as usize];
                if !meta.alive || m.lane != lane_idx as u32 || meta.keys.get(meta.at as usize) != Some(&lane.key) {
                    on_removed_segment += 1;
                }
                if !m.s.is_finite() || m.s < -1e-9 || m.s > len + 1e-9 {
                    out_of_lane += 1;
                }
                if let Some(ahead_s) = prev_s
                    && ahead_s - m.s < body - 1e-6
                {
                    overlapping += 1;
                }
                prev_s = Some(m.s);
            }
        }
        if seen != self.active {
            out_of_lane += (seen.abs_diff(self.active)) as u64;
        }

        CityTrafficAudit {
            driving: self.active,
            timed: self.timed.len(),
            out_of_lane,
            overlapping,
            on_removed_segment,
            red_light_entries: self.stats.red_light_entries,
            rerouted: self.stats.rerouted,
            evicted: self.stats.evicted,
            stranded: self.stats.stranded,
            arrived: self.stats.arrived,
            timed_arrived: self.stats.timed_arrived,
        }
    }

    /// Deterministically hash live city-traffic state into `h`.
    pub fn hash_into(&self, h: &mut Hasher64) {
        let s = self.stats;
        h.u64(self.drawn_cap as u64)
            .u64(self.green_frames)
            .u64(self.active as u64)
            .u64(self.timed.len() as u64)
            .u64(self.evicted_queue.len() as u64)
            .u64(s.arrived)
            .u64(s.timed_arrived)
            .u64(s.turns)
            .u64(s.rerouted)
            .u64(s.evicted)
            .u64(s.stranded)
            .u64(s.held_at_entry)
            .u64(s.red_light_entries);
        for (lane_idx, q) in self.lanes.iter().enumerate() {
            if q.is_empty() {
                continue;
            }
            h.u32(lane_idx as u32).u64(q.len() as u64);
            for &cid in q {
                let m = self.motion[cid as usize];
                let meta = &self.meta[cid as usize];
                h.u32(cid)
                    .u32(meta.who)
                    .u32(m.next_lane)
                    .f64(m.s)
                    .f64(m.v)
                    .u32(meta.at)
                    .u64(meta.keys.len() as u64)
                    .i64(i64::from(meta.dest_cell[0]))
                    .i64(i64::from(meta.dest_cell[1]));
                // Two routes can share the car's current lane, next turn,
                // destination and length but diverge many crossings later.
                for key in &meta.keys[meta.at as usize..] {
                    h.i64(i64::from(key.start[0])).i64(i64::from(key.start[1])).u8(key.dir);
                }
            }
        }
        // Free slots determine the observable ids returned by future spawns.
        h.u64(self.free.len() as u64);
        for &id in &self.free {
            h.u32(id);
        }
        self.timed.hash_into(h);
        for ev in &self.evicted_queue {
            h.u32(ev.who)
                .i64(i64::from(ev.from_cell[0]))
                .i64(i64::from(ev.from_cell[1]))
                .u64(u64::from(ev.alt_cell.is_some()));
            if let Some(a) = ev.alt_cell {
                h.i64(i64::from(a[0])).i64(i64::from(a[1]));
            }
            h.i64(i64::from(ev.dest_cell[0])).i64(i64::from(ev.dest_cell[1]));
        }
    }
}

impl World {
    /// City traffic state on the player's road network (ADR 0048).
    pub fn city_traffic(&self) -> &CityTraffic {
        &self.city_traffic
    }

    /// Configure the drawn-car cap for city traffic (`0..=100,000`, default 16,384).
    pub fn set_city_traffic_cap(&mut self, cap: usize) {
        self.city_traffic.set_drawn_cap(cap);
    }

    /// Configure the green-phase duration at signalled crossings (seconds, default 12.0).
    pub fn set_city_traffic_green_seconds(&mut self, seconds: f64) {
        self.city_traffic.set_green_seconds(seconds, self.tick_rate);
    }

    /// Route from `from` to `to` and start a city trip (drawn car while under
    /// `drawn_cap`, timed trip above it). Bounded by `ROUTE_NODES_PER_STEP`.
    pub fn spawn_city_trip(&mut self, from: [i32; 2], to: [i32; 2], who: u32) -> TripStart {
        if self.work.cut {
            return TripStart::Cut;
        }
        match self.route(from, to) {
            super::routes::RouteOutcome::Found(route) => self.spawn_city_trip_on_route(&route, who),
            super::routes::RouteOutcome::NoRoute => TripStart::NoRoute,
            super::routes::RouteOutcome::Cut => TripStart::Cut,
        }
    }

    /// Start a city trip along an already-solved [`CityRoute`] (zero routing cost).
    pub fn spawn_city_trip_on_route(&mut self, route: &CityRoute, who: u32) -> TripStart {
        if self.work.cut {
            return TripStart::Cut;
        }
        let result = self.city_traffic.spawn_on_route(&self.network, route, who);
        if result == TripStart::Cut {
            let msg = format!(
                "city trip for {who} to {:?} refused in frame {}: already {} trips in transit",
                route.to_cell, self.frame, CITY_TRIPS.value
            );
            let data = Json::object()
                .with("code", CITY_TRIPS.code.map_or("", |c| c.code))
                .with("limit", CITY_TRIPS.name)
                .with("max", CITY_TRIPS.value)
                .with("who", who);
            self.cut_step(&CITY_TRIPS, None, None, msg, data);
        }
        result
    }

    /// Trips that arrived during the latest step: `(who, dest_cell)`.
    pub fn city_traffic_arrivals(&self) -> &[(u32, [i32; 2])] {
        self.city_traffic.arrivals()
    }

    /// Run the invariant audit on city traffic against the current `RoadGraph`.
    pub fn audit_city_traffic(&self) -> CityTrafficAudit {
        self.city_traffic.audit(&self.network)
    }

    /// Remap active city traffic cars to the newly rebuilt `RoadGraph`.
    pub(super) fn sync_city_traffic_to_network(&mut self) {
        if !self.city_traffic.is_pristine() || self.city_traffic.active > 0 {
            self.city_traffic.sync_to_network(&self.network);
        }
    }

    /// Advance city traffic by one fixed step (`World::tick`).
    pub(super) fn run_city_traffic(&mut self) {
        self.city_traffic.arrivals.clear();
        self.city_traffic.stranded.clear();
        self.city_traffic.reroute_notices.clear();
        for tick in self.population.traffic_steps(self.frame) {
            if self.city_traffic.active == 0
                && self.city_traffic.timed.is_empty()
                && self.city_traffic.evicted_queue.is_empty()
            {
                break;
            }
            self.city_substep(tick);
        }
    }

    fn city_substep(&mut self, tick: u64) {
        let limit = ROUTE_NODES_PER_STEP.get();
        let remaining_nodes = if self.work.routes_cut { 0 } else { limit.saturating_sub(self.work.route_nodes) };
        let route_budget = self.route_queue.budget_per_step.saturating_sub(self.route_queue.solved_this_step);
        let before = self.router.searches_total;
        let (expanded, cut) = self.city_traffic.substep(
            &self.network,
            &mut self.router,
            tick,
            self.step_seconds,
            if self.work.routes_cut { 0 } else { route_budget },
            remaining_nodes,
        );
        self.route_queue.solved_this_step += (self.router.searches_total - before) as usize;
        self.work.route_nodes = self.work.route_nodes.saturating_add(expanded);
        if cut && !self.work.routes_cut {
            self.work.routes_cut = true;
            let msg = format!(
                "city traffic re-routing expanded more than {} nodes in step {}; remaining re-routes wait for the next step",
                ROUTE_NODES_PER_STEP.value, self.frame
            );
            self.reached(&rwgpuengine_core::limits::ROUTE_NODES_PER_STEP, &msg);
            let data = Json::object()
                .with("code", ROUTE_NODES_PER_STEP.code.map_or("", |c| c.code))
                .with("limit", ROUTE_NODES_PER_STEP.name)
                .with("max", ROUTE_NODES_PER_STEP.value);
            self.write(EventKind::Error, None, None, msg, data);
        }
        // Emit per-actor `custom` events with signal `"rerouted"` via `World::wants` (ADR 0027).
        if !self.city_traffic.reroute_notices.is_empty() {
            let notices = std::mem::take(&mut self.city_traffic.reroute_notices);
            for n in &notices {
                if n.car_id == u32::MAX {
                    self.population.rerouted_timed(n.who);
                }
                if self.wants(EventKind::Custom, None, None) {
                    let msg = format!(
                        "city car #{} (who={}) rerouted at {:?} toward {:?} ({} lanes)",
                        n.car_id, n.who, n.at, n.to, n.lanes
                    );
                    let data = Json::object()
                        .with("signal", "rerouted")
                        .with("kind", "rerouted")
                        .with("car", n.car_id)
                        .with("who", n.who)
                        .with("at", n.at)
                        .with("to", n.to)
                        .with("lanes", n.lanes);
                    self.write(EventKind::Custom, None, None, msg, data);
                }
            }
            self.city_traffic.reroute_notices = notices;
        }
        #[cfg(any(test, debug_assertions))]
        if self.checking() {
            let a = self.city_traffic.audit(&self.network);
            assert!(a.is_clean(), "city traffic invariant violated after step {}: {a:?}", self.frame);
        }
    }
}
