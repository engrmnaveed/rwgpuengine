//! Street traffic and pedestrians on a district's road network (ADR 0040, piece N3 / E7.6).
//!
//! Not physics: each active car stores `(lane, s, v, next)` and asks only its own
//! lane who is ahead and its crossing whose turn it is (O(1) per car). Pedestrians
//! walk along the right-hand pavement strip of each lane and wait at red lights.
//!
//! Near a physics body (e.g. the player's car), `world/physics.rs` queries only the
//! lanes overlapping the body's blocks (verified against a full scan in checking
//! builds; ADR 0026). On contact, the struck car or person leaves its lane and is
//! handed over as a real `Body` entity moved by ADR 0038 physics.

use std::collections::VecDeque;
use std::sync::Arc;

use rwgpuengine_core::color::Rgba;
use rwgpuengine_core::limits;
use rwgpuengine_core::math::sin_cos_deg64;
use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{Axis, ShapeDef, ShapeKind, ShapeMore, TrafficDef};

use super::district::{DistrictWorld, Lane};
use super::index::Kind;
use super::{Entity, EntityId, World};

/// Sentinel for "no next lane chosen yet".
pub const NO_NEXT: u32 = u32::MAX;

/// Physical car length (m) along its lane; matches ADR 0038 car body (4.4 m) plus bumper margin.
pub const CAR_LEN: f64 = 4.8;
/// Physical car width (m) across its lane.
pub const CAR_WIDTH: f64 = 1.9;
/// Minimum clear distance (m) kept behind the car ahead or stop line.
const KEEP_GAP: f64 = 2.0;
/// Minimum clear distance (m) required at the start of the next lane before entering.
const ENTRY_CLEAR: f64 = 7.0;
/// Car acceleration (m/s^2) along a lane.
const CAR_ACCEL: f64 = 2.2;
/// Car braking deceleration (m/s^2) along a lane.
const CAR_BRAKE: f64 = 6.0;
/// Pedestrian collision circle radius (m).
pub const PERSON_RADIUS: f64 = 0.35;
/// Speed threshold (m/s) below which a handed-over traffic actor counts as standing still.
const RETURN_STILL_SPEED: f64 = 0.25;
/// Consecutive still steps (2.0 s at 60 Hz) before a handed-over actor returns to a clear lane.
const RETURN_STILL_STEPS: u16 = 120;
/// Minimum clear spacing along a lane when reinserting a returned car.
const RETURN_CAR_CLEAR: f64 = CAR_LEN + KEEP_GAP;
/// Minimum clear radial distance from other bodies when reinserting a returned pedestrian.
const RETURN_PERSON_CLEAR: f64 = 1.5;

/// One traffic car moving along a lane, or handed over to ADR 0038 physics.
#[derive(Clone, Copy, Debug)]
pub struct TrafficCar {
    pub id: u32,
    pub lane: u32,
    pub s: f64,
    pub v: f64,
    pub next: u32,
    pub palette: u8,
    /// `None` while on its lane; `Some(entity_id)` once struck and handed over to physics.
    pub handed_over: Option<EntityId>,
    /// Consecutive steps standing still while handed over to physics.
    pub still_steps: u16,
}

/// One pedestrian walking along a lane's right-hand pavement, or handed over to physics.
#[derive(Clone, Copy, Debug)]
pub struct TrafficPerson {
    pub id: u32,
    pub lane: u32,
    pub s: f64,
    pub v: f64,
    pub next: u32,
    pub palette: u8,
    /// Accumulated walk distance in metres (drives limb swing in rendering / N6).
    pub walk_phase: f64,
    /// `None` while walking on the pavement; `Some(entity_id)` once nudged/handed over.
    pub handed_over: Option<EntityId>,
    /// Consecutive steps standing still while handed over to physics.
    pub still_steps: u16,
}

/// Runtime counters for verification and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrafficStats {
    pub crossed: u64,
    pub people_crossed: u64,
    pub handovers: u64,
    pub red_light_entries: u64,
}

/// Audit outcome checking traffic invariants at a step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrafficAudit {
    pub out_of_lane: u64,
    pub overlapping: u64,
    pub red_light_entries: u64,
    pub crossed: u64,
    pub people_crossed: u64,
}

/// All traffic and pedestrian state for a district scene.
#[derive(Clone, Debug)]
pub struct TrafficWorld {
    pub def: TrafficDef,
    pub rng: Rng,
    pub green_frames: u64,
    /// Active cars on each lane, strictly ordered front-to-back (highest `s` first).
    pub lane_cars: Vec<VecDeque<u32>>,
    /// Active pedestrians on each lane (for O(1) block broad-phase queries).
    pub lane_people: Vec<Vec<u32>>,
    pub cars: Vec<TrafficCar>,
    pub people: Vec<TrafficPerson>,
    pub stats: TrafficStats,
    /// Indices into `World::shapes` for traffic car palettes (length >= 1).
    pub car_shapes: Vec<u32>,
    /// Footprint (in cells) of each traffic car model.
    pub car_footprint: [i32; 2],
    /// Indices into `World::shapes` for traffic person palettes (length >= 1).
    pub person_shapes: Vec<u32>,
    /// Footprint (in cells) of each traffic person model.
    pub person_footprint: [i32; 2],
    /// Reused scratch list for crossing transitions (zero allocation per step).
    moves_buf: Vec<(u32, u32)>,
    /// Reused scratch list of `(lane_id, s_back, s_front)` intervals where enabled
    /// physics bodies obstruct a lane on the current step, sorted by `(lane_id, s_back)`.
    body_blocks: Vec<(u32, f64, f64)>,
    /// IDs of traffic cars currently handed over to physics (usually empty).
    handed_cars: Vec<u32>,
    /// IDs of pedestrians currently handed over to physics (usually empty).
    handed_people: Vec<u32>,
}

impl TrafficWorld {
    /// Populate cars and pedestrians deterministically across `district`'s lanes.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        def: TrafficDef,
        district: &DistrictWorld,
        tick_rate: u32,
        world_seed: u64,
        car_shapes: Vec<u32>,
        car_footprint: [i32; 2],
        person_shapes: Vec<u32>,
        person_footprint: [i32; 2],
    ) -> TrafficWorld {
        let seed = def.seed.unwrap_or(district.def.seed ^ world_seed ^ 0x7472_6166);
        let mut rng = Rng::new(seed);
        let green_frames = ((def.green_seconds * f64::from(tick_rate.max(1))).round() as u64).max(1);
        let n_lanes = district.lanes.len();
        let mut lane_cars: Vec<VecDeque<u32>> = (0..n_lanes).map(|_| VecDeque::new()).collect();
        let mut lane_people: Vec<Vec<u32>> = (0..n_lanes).map(|_| Vec::new()).collect();
        let mut cars = Vec::with_capacity(def.cars as usize);
        let mut people = Vec::with_capacity(def.people as usize);

        // Eligible lanes for cars: long enough to hold at least one car (>= 8 m).
        let eligible: Vec<u32> =
            district.lanes.iter().filter(|l| l.length >= 8.0 && l.end_crossing != u32::MAX).map(|l| l.id).collect();

        if !eligible.is_empty() {
            let n = eligible.len();
            let mut per = vec![0u32; n];
            let spacing = 8.0;
            for k in 0..def.cars {
                let start = ((k as usize).wrapping_mul(7919)) % n;
                let mut chosen = None;
                for off in 0..n {
                    let idx = (start + off) % n;
                    let li = eligible[idx];
                    let cap = ((district.lanes[li as usize].length - 2.0) / spacing).floor().max(0.0) as u32;
                    if per[idx] < cap {
                        chosen = Some((idx, li));
                        break;
                    }
                }
                let Some((idx, li)) = chosen else { break };
                per[idx] += 1;
                let len = district.lanes[li as usize].length;
                // Placed front-to-back so `lane_cars[li]` is strictly decreasing in `s`.
                let s = (len - (f64::from(per[idx]) * spacing - 4.0)).clamp(0.0, len);
                let palette = (k % car_shapes.len().max(1) as u32) as u8;
                let id = cars.len() as u32;
                lane_cars[li as usize].push_back(id);
                cars.push(TrafficCar {
                    id,
                    lane: li,
                    s,
                    v: (def.speed * 0.5).min(6.0),
                    next: NO_NEXT,
                    palette,
                    handed_over: None,
                    still_steps: 0,
                });
            }

            for k in 0..def.people {
                let li = eligible[((k as usize).wrapping_mul(104_729)) % n];
                let len = district.lanes[li as usize].length;
                let frac = f64::from(rng.next_u32()) / f64::from(u32::MAX);
                let s = (frac * len).clamp(0.0, len);
                let jitter = f64::from(rng.below(700)) * 0.001;
                let v = (def.walk_speed - 0.3 + jitter).max(0.5);
                let palette = (k % person_shapes.len().max(1) as u32) as u8;
                let id = people.len() as u32;
                lane_people[li as usize].push(id);
                people.push(TrafficPerson {
                    id,
                    lane: li,
                    s,
                    v,
                    next: NO_NEXT,
                    palette,
                    walk_phase: frac * 10.0,
                    handed_over: None,
                    still_steps: 0,
                });
            }
        }

        TrafficWorld {
            def,
            rng,
            green_frames,
            lane_cars,
            lane_people,
            cars,
            people,
            stats: TrafficStats::default(),
            car_shapes,
            car_footprint,
            person_shapes,
            person_footprint,
            moves_buf: Vec::with_capacity(64),
            body_blocks: Vec::with_capacity(16),
            handed_cars: Vec::new(),
            handed_people: Vec::new(),
        }
    }

    fn choose_next(&mut self, district: &DistrictWorld, lane_id: u32, may_turn_back: bool) -> u32 {
        let lane = &district.lanes[lane_id as usize];
        let Some(crossing) = district.crossings.get(lane.end_crossing as usize) else {
            return lane.back;
        };
        let outs = &crossing.out;
        if outs.is_empty() {
            return lane.back;
        }
        let ways = outs.iter().filter(|&&o| may_turn_back || o != lane.back || outs.len() == 1).count() as u32;
        if ways == 0 {
            return outs[0];
        }
        let pick = self.rng.below(ways) as usize;
        outs.iter()
            .copied()
            .filter(|&o| may_turn_back || o != lane.back || outs.len() == 1)
            .nth(pick)
            .unwrap_or(outs[0])
    }

    #[inline]
    fn next_lane_clear(&self, next_lane: u32) -> bool {
        let cars_ok = self
            .lane_cars
            .get(next_lane as usize)
            .is_some_and(|q| q.back().is_none_or(|&tail| self.cars[tail as usize].s > ENTRY_CLEAR));
        if !cars_ok {
            return false;
        }
        // Also wait at the crossing if a physics body blocks the entry of `next_lane`.
        let start = self.body_blocks.partition_point(|&(li, _, _)| li < next_lane);
        for &(li, s_back, s_front) in &self.body_blocks[start..] {
            if li != next_lane {
                break;
            }
            if s_front > -1.0 && s_back < ENTRY_CLEAR {
                return false;
            }
        }
        true
    }

    /// Remove car `car_id` from its lane queue when handed over to physics.
    pub fn detach_car(&mut self, car_id: u32, entity: EntityId) {
        let c = &mut self.cars[car_id as usize];
        if c.handed_over.is_some() {
            return;
        }
        let lane = c.lane as usize;
        c.handed_over = Some(entity);
        c.still_steps = 0;
        c.v = 0.0;
        if let Some(pos) = self.lane_cars[lane].iter().position(|&id| id == car_id) {
            self.lane_cars[lane].remove(pos);
        }
        if !self.handed_cars.contains(&car_id) {
            self.handed_cars.push(car_id);
        }
        self.stats.handovers += 1;
    }

    /// Remove person `person_id` from their lane strip when handed over to physics.
    pub fn detach_person(&mut self, person_id: u32, entity: EntityId) {
        let p = &mut self.people[person_id as usize];
        if p.handed_over.is_some() {
            return;
        }
        let lane = p.lane as usize;
        p.handed_over = Some(entity);
        p.still_steps = 0;
        p.v = 0.0;
        if let Some(pos) = self.lane_people[lane].iter().position(|&id| id == person_id) {
            self.lane_people[lane].swap_remove(pos);
        }
        if !self.handed_people.contains(&person_id) {
            self.handed_people.push(person_id);
        }
        self.stats.handovers += 1;
    }

    /// Insert `car_id` into `lane_cars[li]` keeping strictly decreasing `s` order.
    fn insert_car_sorted(&mut self, li: u32, car_id: u32, s: f64) {
        let q = &mut self.lane_cars[li as usize];
        let pos = q.iter().position(|&other| self.cars[other as usize].s < s).unwrap_or(q.len());
        q.insert(pos, car_id);
    }

    /// Audit every active car against lane bounds, spacing and signal rules.
    pub fn audit(&self, district: &DistrictWorld) -> TrafficAudit {
        let mut out_of_lane = 0u64;
        let mut overlapping = 0u64;
        for (li, queue) in self.lane_cars.iter().enumerate() {
            let len = district.lanes[li].length;
            let mut prev_s: Option<f64> = None;
            for &id in queue {
                let c = &self.cars[id as usize];
                if c.handed_over.is_some() || c.lane as usize != li || c.s < -1e-6 || c.s > len + 1e-6 {
                    out_of_lane += 1;
                }
                if let Some(ahead) = prev_s
                    && ahead - c.s < CAR_LEN - 1e-4
                {
                    overlapping += 1;
                }
                prev_s = Some(c.s);
            }
        }
        TrafficAudit {
            out_of_lane,
            overlapping,
            red_light_entries: self.stats.red_light_entries,
            crossed: self.stats.crossed,
            people_crossed: self.stats.people_crossed,
        }
    }
}

/// Project an enabled physics body onto `lane`: if it laterally overlaps the
/// traffic corridor (`CAR_WIDTH / 2 + 0.25 m`) and lies along the lane, return
/// its longitudinal span `(s_back, s_front)` in metres.
fn body_on_lane(e: &Entity, lane: &Lane) -> Option<(f64, f64)> {
    let (Some(f), Some(b)) = (&e.free, &e.body) else { return None };
    let d = lane.dir;
    let r = [d[1], -d[0]];
    let rel = [f.at[0] - lane.from[0], f.at[1] - lane.from[1]];
    let s_mid = rel[0] * d[0] + rel[1] * d[1];
    let lat = rel[0] * r[0] + rel[1] * r[1];
    let (half_s, half_lat) = match b.def.size() {
        None => (f.radius, f.radius),
        Some([l, w]) => {
            let (hl, hw) = (l * 0.5, w * 0.5);
            let (sn, cs) = sin_cos_deg64(f.heading);
            let cos_d = (cs * d[0] + sn * d[1]).abs();
            let sin_d = (-sn * d[0] + cs * d[1]).abs();
            (hl * cos_d + hw * sin_d, hl * sin_d + hw * cos_d)
        }
    };
    if lat.abs() >= half_lat + CAR_WIDTH * 0.5 + 0.25 {
        return None;
    }
    let s_back = s_mid - half_s;
    let s_front = s_mid + half_s;
    if s_front <= -0.5 || s_back >= lane.length + 2.0 {
        return None;
    }
    Some((s_back, s_front))
}

/// Gather unique candidate lane IDs from district blocks within `radius` of `at`,
/// optionally appending a `fallback` lane.
fn nearby_lanes(district: &DistrictWorld, at: [f64; 2], radius: f64, fallback: Option<u32>, out: &mut Vec<u32>) {
    out.clear();
    let (bx_r, by_r) = district.blocks_overlapping([at[0] - radius, at[1] - radius], [at[0] + radius, at[1] + radius]);
    for by in by_r {
        for bx in bx_r.clone() {
            for &li in district.block_lanes(bx, by) {
                if !out.contains(&li) {
                    out.push(li);
                }
            }
        }
    }
    if let Some(fb) = fallback
        && !out.contains(&fb)
    {
        out.push(fb);
    }
    out.sort_unstable();
}

/// Score eligible nearby lanes closest to `at` (`heading = Some(deg)` for cars
/// on the roadway, `None` for pedestrians on the right-hand pavement).
fn score_return_lanes(
    district: &DistrictWorld,
    at: [f64; 2],
    fallback: u32,
    heading: Option<f64>,
    cand: &mut Vec<u32>,
    out: &mut Vec<(f64, u32, f64)>,
) {
    nearby_lanes(district, at, 16.0, Some(fallback), cand);
    let align_dir = heading.map(sin_cos_deg64);
    let pad = if heading.is_some() { 1.0 } else { 0.5 };
    out.clear();
    for &li in cand.iter() {
        let lane = &district.lanes[li as usize];
        if lane.length < 8.0 || lane.end_crossing == u32::MAX {
            continue;
        }
        let s =
            ((at[0] - lane.from[0]) * lane.dir[0] + (at[1] - lane.from[1]) * lane.dir[1]).clamp(pad, lane.length - pad);
        let p = if heading.is_some() { lane.point_at(s) } else { lane.pavement_point_at(s) };
        let dist = ((at[0] - p[0]) * (at[0] - p[0]) + (at[1] - p[1]) * (at[1] - p[1])).sqrt();
        let penalty = match align_dir {
            Some((sn, cs)) if cs * lane.dir[0] + sn * lane.dir[1] < 0.0 => 4.0,
            _ => 0.0,
        };
        out.push((dist + penalty, li, s));
    }
    // Insertion sort: `out` holds at most ~16 nearby lanes (avoids drift::sort codegen in wasm).
    for i in 1..out.len() {
        let mut j = i;
        while j > 0 && (out[j].0 < out[j - 1].0 || (out[j].0 == out[j - 1].0 && out[j].1 < out[j - 1].1)) {
            out.swap(j, j - 1);
            j -= 1;
        }
    }
}

impl World {
    fn disable_handed_entity(&mut self, eid: EntityId) {
        if let Some(e) = self.entities.0.get_mut(eid as usize) {
            e.enabled = false;
            if let Some(b) = e.body.as_mut() {
                b.velocity = [0.0, 0.0];
                b.wish = [0.0, 0.0];
            }
        }
        self.resync(eid);
    }

    /// Collect `(lane_id, s_back, s_front)` for every enabled physics body
    /// obstructing a lane of `district`, using the O(1) block-lane index
    /// (verified against a full lane scan in checking builds; ADR 0026).
    #[cfg(feature = "district")]
    #[inline(never)]
    fn collect_lane_body_blocks(&self, district: &DistrictWorld, out: &mut Vec<(u32, f64, f64)>) {
        out.clear();
        let body_ids = self.enabled_with(Kind::Body);
        if body_ids.is_empty() {
            return;
        }
        let mut cand: Vec<u32> = Vec::new();
        for &id in &body_ids {
            let e = &self.entities[id as usize];
            let Some(f) = &e.free else { continue };
            nearby_lanes(district, [f.at[0], f.at[1]], f.radius + 3.5, None, &mut cand);
            #[cfg(not(target_arch = "wasm32"))]
            let mut found_for_body = Vec::new();
            for &li in &cand {
                if let Some((sb, sf)) = body_on_lane(e, &district.lanes[li as usize]) {
                    out.push((li, sb, sf));
                    #[cfg(not(target_arch = "wasm32"))]
                    if self.checking() {
                        found_for_body.push(li);
                    }
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.checking() {
                let mut scanned = Vec::new();
                for lane in &district.lanes {
                    if body_on_lane(e, lane).is_some() {
                        scanned.push(lane.id);
                    }
                }
                assert_eq!(found_for_body, scanned, "traffic body-block index and lane scan disagree on body #{id}");
            }
        }
        // Insertion sort: `out` holds only the few lanes currently obstructed by bodies.
        for i in 1..out.len() {
            let mut j = i;
            while j > 0 && (out[j].0 < out[j - 1].0 || (out[j].0 == out[j - 1].0 && out[j].1 < out[j - 1].1)) {
                out.swap(j, j - 1);
                j -= 1;
            }
        }
    }

    /// Return handed-over traffic cars and pedestrians back to a clear lane/pavement
    /// once their physics body has stood still for `RETURN_STILL_STEPS` and a clear
    /// slot is open (no pile-ups, nothing disabled by game code).
    #[cfg(feature = "district")]
    #[inline(never)]
    fn return_handed_over(&mut self, district: &DistrictWorld, traffic: &mut TrafficWorld) {
        if traffic.handed_cars.is_empty() && traffic.handed_people.is_empty() {
            return;
        }
        let bodies = self.enabled_with(Kind::Body);
        let mut cand_lanes: Vec<u32> = Vec::new();
        let mut scored: Vec<(f64, u32, f64)> = Vec::new();

        // 1. Handed-over cars.
        let mut keep_cars = Vec::with_capacity(traffic.handed_cars.len());
        for car_id in std::mem::take(&mut traffic.handed_cars) {
            let c = traffic.cars[car_id as usize];
            let Some(eid) = c.handed_over else { continue };
            let Some((at, heading, spd)) = self.entities.get(eid as usize).and_then(|e| {
                let (f, b) = (e.enabled.then_some(e.free?)?, e.body.as_deref()?);
                Some((
                    [f.at[0], f.at[1]],
                    f.heading,
                    (b.velocity[0] * b.velocity[0] + b.velocity[1] * b.velocity[1]).sqrt(),
                ))
            }) else {
                continue;
            };
            let still = if spd < RETURN_STILL_SPEED { c.still_steps.saturating_add(1) } else { 0 };
            traffic.cars[car_id as usize].still_steps = still;
            if still < RETURN_STILL_STEPS {
                keep_cars.push(car_id);
                continue;
            }
            score_return_lanes(district, at, c.lane, Some(heading), &mut cand_lanes, &mut scored);
            let mut rejoined = None;
            'find_car: for &(_, li, base_s) in &scored {
                let lane = &district.lanes[li as usize];
                let max_s = (lane.length - 1.0).max(1.0);
                for off in [0.0, 7.5, -7.5] {
                    let s = (base_s + off).clamp(1.0, max_s);
                    let cars_clear = traffic.lane_cars[li as usize]
                        .iter()
                        .all(|&other| (traffic.cars[other as usize].s - s).abs() >= RETURN_CAR_CLEAR);
                    if !cars_clear {
                        continue;
                    }
                    let bodies_clear = bodies.iter().all(|&oid| {
                        oid == eid
                            || !self.entities[oid as usize].enabled
                            || body_on_lane(&self.entities[oid as usize], lane).is_none_or(|(sb, sf)| {
                                sf <= s - CAR_LEN * 0.5 - KEEP_GAP || sb >= s + CAR_LEN * 0.5 + KEEP_GAP
                            })
                    });
                    if bodies_clear {
                        rejoined = Some((li, s));
                        break 'find_car;
                    }
                }
            }
            if let Some((li, s)) = rejoined {
                self.disable_handed_entity(eid);
                traffic.cars[car_id as usize] = TrafficCar {
                    id: car_id,
                    lane: li,
                    s,
                    v: 0.0,
                    next: NO_NEXT,
                    palette: c.palette,
                    handed_over: None,
                    still_steps: 0,
                };
                traffic.insert_car_sorted(li, car_id, s);
            } else {
                keep_cars.push(car_id);
            }
        }
        traffic.handed_cars = keep_cars;

        // 2. Handed-over pedestrians.
        let mut keep_people = Vec::with_capacity(traffic.handed_people.len());
        for person_id in std::mem::take(&mut traffic.handed_people) {
            let p = traffic.people[person_id as usize];
            let Some(eid) = p.handed_over else { continue };
            let Some((at, spd, stride)) = self.entities.get(eid as usize).and_then(|e| {
                let (f, b) = (e.enabled.then_some(e.free?)?, e.body.as_deref()?);
                Some((
                    [f.at[0], f.at[1]],
                    (b.velocity[0] * b.velocity[0] + b.velocity[1] * b.velocity[1]).sqrt(),
                    b.stride,
                ))
            }) else {
                continue;
            };
            let still = if spd < RETURN_STILL_SPEED { p.still_steps.saturating_add(1) } else { 0 };
            traffic.people[person_id as usize].still_steps = still;
            if still < RETURN_STILL_STEPS {
                keep_people.push(person_id);
                continue;
            }
            score_return_lanes(district, at, p.lane, None, &mut cand_lanes, &mut scored);
            let mut rejoined = None;
            'find_person: for &(_, li, base_s) in &scored {
                let lane = &district.lanes[li as usize];
                let max_s = (lane.length - 0.5).max(0.5);
                for off in [0.0, 3.0, -3.0] {
                    let s = (base_s + off).clamp(0.5, max_s);
                    let pt = lane.pavement_point_at(s);
                    let bodies_clear = bodies.iter().all(|&oid| {
                        if oid == eid || !self.entities[oid as usize].enabled {
                            return true;
                        }
                        let Some(of) = self.entities[oid as usize].free else { return true };
                        let min_d = of.radius + PERSON_RADIUS + RETURN_PERSON_CLEAR;
                        let dx = of.at[0] - pt[0];
                        let dy = of.at[1] - pt[1];
                        dx * dx + dy * dy >= min_d * min_d
                    });
                    if bodies_clear {
                        rejoined = Some((li, s));
                        break 'find_person;
                    }
                }
            }
            if let Some((li, s)) = rejoined {
                self.disable_handed_entity(eid);
                traffic.people[person_id as usize] = TrafficPerson {
                    id: person_id,
                    lane: li,
                    s,
                    v: traffic.def.walk_speed.max(0.5),
                    next: NO_NEXT,
                    palette: p.palette,
                    walk_phase: stride,
                    handed_over: None,
                    still_steps: 0,
                };
                traffic.lane_people[li as usize].push(person_id);
            } else {
                keep_people.push(person_id);
            }
        }
        traffic.handed_people = keep_people;
    }

    /// Advance all traffic cars and pedestrians by one fixed step. Returns early
    /// with `E0309` if `TRAFFIC_UPDATES_PER_STEP` is exceeded.
    #[cfg(feature = "district")]
    pub(super) fn run_traffic(&mut self) {
        let (Some(district), Some(mut traffic)) = (self.district.clone(), self.traffic.take()) else {
            return;
        };
        let dt = self.step_seconds;
        let frame = self.frame;
        let v0 = traffic.def.speed;
        let green_frames = traffic.green_frames;
        let limit = limits::TRAFFIC_UPDATES_PER_STEP.value;
        let mut updates = 0u64;
        let mut cut = false;

        traffic.moves_buf.clear();
        self.return_handed_over(&district, &mut traffic);
        self.collect_lane_body_blocks(&district, &mut traffic.body_blocks);

        // 1. Advance cars lane by lane (front-to-back within each lane).
        let mut block_cursor = 0usize;
        'lanes: for li in 0..district.lanes.len() as u32 {
            let lane = &district.lanes[li as usize];
            let len = lane.length;
            while block_cursor < traffic.body_blocks.len() && traffic.body_blocks[block_cursor].0 < li {
                block_cursor += 1;
            }
            let block_start = block_cursor;
            while block_cursor < traffic.body_blocks.len() && traffic.body_blocks[block_cursor].0 == li {
                block_cursor += 1;
            }
            let block_end = block_cursor;
            let mut ahead: Option<f64> = None;
            let q_len = traffic.lane_cars[li as usize].len();
            for k in 0..q_len {
                updates += 1;
                if updates > limit {
                    cut = true;
                    break 'lanes;
                }
                let id = traffic.lane_cars[li as usize][k];
                let mut c = traffic.cars[id as usize];
                let prev_s = c.s;
                let mut gap = match ahead {
                    Some(s_ahead) => s_ahead - c.s - CAR_LEN,
                    None => {
                        if c.next == NO_NEXT && len - c.s < 30.0 {
                            c.next = traffic.choose_next(&district, li, false);
                        }
                        let green = district
                            .crossings
                            .get(lane.end_crossing as usize)
                            .is_some_and(|cr| cr.green(frame, green_frames, lane.phase));
                        let free = c.next != NO_NEXT && green && traffic.next_lane_clear(c.next);
                        if free { 200.0 } else { len - c.s }
                    }
                };
                // Nearest obstructing physics body ahead on this lane (sorted by s_back).
                let mut body_stop: Option<f64> = None;
                for &(_, s_back, s_front) in &traffic.body_blocks[block_start..block_end] {
                    if (s_back + s_front) * 0.5 > c.s {
                        let body_gap = s_back - (c.s + CAR_LEN * 0.5);
                        if body_gap < gap {
                            gap = body_gap;
                        }
                        body_stop = Some(s_back - CAR_LEN * 0.5 - 0.15);
                        break;
                    }
                }
                let safe = (2.0 * 3.0 * (gap - KEEP_GAP).max(0.0)).sqrt();
                let want = v0.min(safe);
                c.v = (c.v + (want - c.v).clamp(-CAR_BRAKE * dt, CAR_ACCEL * dt)).max(0.0);
                c.s += c.v * dt;
                if let Some(s_ahead) = ahead {
                    c.s = c.s.min(s_ahead - CAR_LEN);
                }
                if let Some(stop_s) = body_stop
                    && stop_s >= prev_s
                {
                    c.s = c.s.min(stop_s);
                }
                c.s = c.s.max(0.0);
                if c.s >= len {
                    if ahead.is_none() && c.next != NO_NEXT && body_stop.is_none_or(|st| st >= len) {
                        traffic.moves_buf.push((id, c.next));
                    }
                    c.s = len;
                }
                ahead = Some(c.s);
                traffic.cars[id as usize] = c;
            }
        }

        // 2. Apply crossing transitions for front cars whose signal is green and target lane is clear.
        let moves_len = traffic.moves_buf.len();
        for m_idx in 0..moves_len {
            let (id, next) = traffic.moves_buf[m_idx];
            let c = traffic.cars[id as usize];
            let lane = &district.lanes[c.lane as usize];
            let green = district
                .crossings
                .get(lane.end_crossing as usize)
                .is_some_and(|cr| cr.green(frame, green_frames, lane.phase));
            let room = traffic.next_lane_clear(next);
            if green && room && traffic.lane_cars[c.lane as usize].front() == Some(&id) {
                traffic.lane_cars[c.lane as usize].pop_front();
                traffic.lane_cars[next as usize].push_back(id);
                traffic.cars[id as usize] = TrafficCar {
                    id,
                    lane: next,
                    s: 0.0,
                    v: c.v,
                    next: NO_NEXT,
                    palette: c.palette,
                    handed_over: None,
                    still_steps: 0,
                };
                traffic.stats.crossed += 1;
            } else {
                traffic.cars[id as usize].v = 0.0;
                traffic.cars[id as usize].s = lane.length;
            }
        }

        // 3. Advance pedestrians along their right-hand pavement strips; wait at red crossings.
        if !cut {
            for k in 0..traffic.people.len() {
                if traffic.people[k].handed_over.is_some() {
                    continue;
                }
                updates += 1;
                if updates > limit {
                    cut = true;
                    break;
                }
                let mut p = traffic.people[k];
                let lane = &district.lanes[p.lane as usize];
                let len = lane.length;
                let step_d = p.v * dt;
                p.s += step_d;
                p.walk_phase += step_d;
                if p.s >= len {
                    if p.next == NO_NEXT {
                        p.next = traffic.choose_next(&district, p.lane, true);
                    }
                    let green = district
                        .crossings
                        .get(lane.end_crossing as usize)
                        .is_some_and(|cr| cr.green(frame, green_frames, lane.phase));
                    if p.next != NO_NEXT && (p.next == lane.back || green) {
                        let old_lane = p.lane as usize;
                        let new_lane = p.next as usize;
                        if let Some(pos) = traffic.lane_people[old_lane].iter().position(|&id| id == p.id) {
                            traffic.lane_people[old_lane].swap_remove(pos);
                        }
                        traffic.lane_people[new_lane].push(p.id);
                        p.lane = p.next;
                        p.s = 0.0;
                        p.next = NO_NEXT;
                        traffic.stats.people_crossed += 1;
                    } else {
                        p.s = len;
                    }
                }
                traffic.people[k] = p;
            }
        }

        self.traffic = Some(traffic);

        if cut {
            let msg = format!(
                "traffic updated more than {limit} cars and people in one step; the rest waited until the next step \
                 (E0309)"
            );
            self.reached(&limits::TRAFFIC_UPDATES_PER_STEP, &msg);
            let data = rwgpuengine_core::json::Json::object().with("code", "E0309");
            self.write(crate::events::EventKind::Error, None, None, msg, data);
        }
    }
}

/// Built-in 5-palette sedan models for traffic cars when `car_prefab` is omitted.
/// Coordinates are in cells (1 cell = 1 m) inside a 5x5 footprint (`free_half = 2.5`),
/// nose pointing along +x.
#[inline(never)]
pub fn default_car_shapes() -> Vec<Arc<[ShapeDef]>> {
    const PALETTES: [[u8; 3]; 5] =
        [[0xc4, 0x42, 0x34], [0x3e, 0x5c, 0x78], [0xdf, 0xd6, 0xc2], [0x2f, 0x5a, 0x42], [0xd8, 0xa4, 0x28]];
    // (at, size, color_slot: 0=body 1=glass 2=dark 3=head 4=tail, is_metal, glass, glow)
    type CarPart = ([f32; 3], [f32; 3], u8, bool, bool, f32);
    const PARTS: &[CarPart] = &[
        ([0.4, 1.6, 0.30], [4.2, 1.8, 0.62], 0, true, false, 0.0),
        ([1.25, 1.72, 0.90], [2.2, 1.56, 0.58], 1, false, true, 0.0),
        ([1.32, 1.75, 1.47], [2.06, 1.50, 0.09], 0, true, false, 0.0),
        ([0.85, 1.52, 0.0], [0.68, 0.18, 0.54], 2, false, false, 0.0),
        ([3.45, 1.52, 0.0], [0.68, 0.18, 0.54], 2, false, false, 0.0),
        ([0.85, 3.30, 0.0], [0.68, 0.18, 0.54], 2, false, false, 0.0),
        ([3.45, 3.30, 0.0], [0.68, 0.18, 0.54], 2, false, false, 0.0),
        ([4.58, 1.74, 0.48], [0.08, 0.30, 0.18], 3, false, false, 4.0),
        ([4.58, 2.96, 0.48], [0.08, 0.30, 0.18], 3, false, false, 4.0),
        ([0.34, 1.74, 0.52], [0.08, 0.28, 0.16], 4, false, false, 2.5),
        ([0.34, 2.98, 0.52], [0.08, 0.28, 0.16], 4, false, false, 2.5),
    ];
    let metal = tex_idx("metal");
    let plain = tex_idx("plain");
    let fixed = [
        Rgba::rgb(0x38, 0x4c, 0x5e),
        Rgba::rgb(0x22, 0x25, 0x28),
        Rgba::rgb(0xff, 0xf2, 0xc8),
        Rgba::rgb(0xe0, 0x30, 0x28),
    ];
    PALETTES
        .iter()
        .map(|&[r, g, b]| {
            let body = Rgba::rgb(r, g, b);
            let shapes: Vec<ShapeDef> = PARTS
                .iter()
                .map(|&(at, size, slot, is_metal, glass, glow)| {
                    let color = if slot == 0 { body } else { fixed[(slot - 1) as usize] };
                    box_shape(at, size, color, if is_metal { metal } else { plain }, glass, glow)
                })
                .collect();
            Arc::from(shapes)
        })
        .collect()
}

/// Built-in 5-palette pedestrian models when `person_prefab` is omitted.
/// Centered inside a 1x1 cell (`free_half = 0.5`), height 1.70 m.
#[inline(never)]
pub fn default_person_shapes() -> Vec<Arc<[ShapeDef]>> {
    const PALETTES: [([u8; 3], [u8; 3]); 5] = [
        ([0x2c, 0x3e, 0x58], [0x28, 0x2c, 0x34]),
        ([0x6e, 0x32, 0x36], [0x36, 0x38, 0x3e]),
        ([0xb8, 0x8a, 0x38], [0x2e, 0x3c, 0x4c]),
        ([0x3a, 0x56, 0x40], [0x42, 0x3c, 0x34]),
        ([0x46, 0x48, 0x4e], [0x24, 0x26, 0x2b]),
    ];
    // (at, size, color_slot: 0=leg 1=coat 2=skin)
    const PARTS: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.41, 0.34, 0.0], [0.18, 0.14, 0.78], 0),
        ([0.41, 0.52, 0.0], [0.18, 0.14, 0.78], 0),
        ([0.36, 0.29, 0.76], [0.28, 0.42, 0.64], 1),
        ([0.42, 0.17, 0.84], [0.16, 0.11, 0.50], 1),
        ([0.42, 0.72, 0.84], [0.16, 0.11, 0.50], 1),
        ([0.44, 0.44, 1.38], [0.12, 0.12, 0.07], 2),
        ([0.39, 0.39, 1.43], [0.22, 0.22, 0.26], 2),
    ];
    let plain = tex_idx("plain");
    let skin = Rgba::rgb(0xd8, 0xb0, 0x90);
    PALETTES
        .iter()
        .map(|&(c, l)| {
            let colors = [Rgba::rgb(l[0], l[1], l[2]), Rgba::rgb(c[0], c[1], c[2]), skin];
            let shapes: Vec<ShapeDef> = PARTS
                .iter()
                .map(|&(at, size, slot)| box_shape(at, size, colors[slot as usize], plain, false, 0.0))
                .collect();
            Arc::from(shapes)
        })
        .collect()
}

#[inline(never)]
fn box_shape(at: [f32; 3], size: [f32; 3], color: Rgba, texture: u8, glass: bool, glow: f32) -> ShapeDef {
    ShapeDef {
        kind: ShapeKind::Box,
        at,
        size,
        color,
        turn: 0,
        source: 0,
        more: Some(Arc::new(ShapeMore {
            angle: 0.0,
            axis: Axis::Z,
            top: 0.0,
            outline: Vec::new(),
            sections: Vec::new(),
            mirror: 0,
            glass,
            parts: Vec::new(),
            texture,
            glow,
        })),
    }
}

fn tex_idx(name: &str) -> u8 {
    rwgpuengine_data::schema::TEXTURES.iter().position(|t| *t == name).unwrap_or(0) as u8
}
