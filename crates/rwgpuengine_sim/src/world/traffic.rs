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
use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{Axis, ShapeDef, ShapeKind, ShapeMore, TrafficDef};

use super::district::DistrictWorld;
use super::{EntityId, World};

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
        self.lane_cars
            .get(next_lane as usize)
            .is_some_and(|q| q.back().is_none_or(|&tail| self.cars[tail as usize].s > ENTRY_CLEAR))
    }

    /// Remove car `car_id` from its lane queue when handed over to physics.
    pub fn detach_car(&mut self, car_id: u32, entity: EntityId) {
        let c = &mut self.cars[car_id as usize];
        if c.handed_over.is_some() {
            return;
        }
        let lane = c.lane as usize;
        c.handed_over = Some(entity);
        c.v = 0.0;
        if let Some(pos) = self.lane_cars[lane].iter().position(|&id| id == car_id) {
            self.lane_cars[lane].remove(pos);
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
        p.v = 0.0;
        if let Some(pos) = self.lane_people[lane].iter().position(|&id| id == person_id) {
            self.lane_people[lane].swap_remove(pos);
        }
        self.stats.handovers += 1;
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

impl World {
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

        // 1. Advance cars lane by lane (front-to-back within each lane).
        'lanes: for li in 0..district.lanes.len() as u32 {
            let lane = &district.lanes[li as usize];
            let len = lane.length;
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
                let gap = match ahead {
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
                let safe = (2.0 * 3.0 * (gap - KEEP_GAP).max(0.0)).sqrt();
                let want = v0.min(safe);
                c.v = (c.v + (want - c.v).clamp(-CAR_BRAKE * dt, CAR_ACCEL * dt)).max(0.0);
                c.s += c.v * dt;
                if let Some(s_ahead) = ahead {
                    c.s = c.s.min(s_ahead - CAR_LEN);
                }
                c.s = c.s.max(0.0);
                if c.s >= len {
                    if ahead.is_none() && c.next != NO_NEXT {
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
                traffic.cars[id as usize] =
                    TrafficCar { id, lane: next, s: 0.0, v: c.v, next: NO_NEXT, palette: c.palette, handed_over: None };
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
pub fn default_car_shapes() -> Vec<Arc<[ShapeDef]>> {
    let palettes: [&str; 5] = ["#c44234", "#3e5c78", "#dfd6c2", "#2f5a42", "#d8a428"];
    let metal = tex_idx("metal");
    let plain = tex_idx("plain");
    let dark = Rgba::parse_hex("#222528").unwrap();
    let cabin_glass = Rgba::parse_hex("#384c5e").unwrap();
    let head = Rgba::parse_hex("#fff2c8").unwrap();
    let tail = Rgba::parse_hex("#e03028").unwrap();

    let mk = |at: [f32; 3], size: [f32; 3], color: Rgba, texture: u8, glass: bool, glow: f32| ShapeDef {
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
    };

    palettes
        .iter()
        .map(|hex| {
            let body = Rgba::parse_hex(hex).unwrap();
            // Centered in [0..5, 0..5] (middle at [2.5, 2.5]): length 4.2 (+x), width 1.8 (+y).
            // Overlapping margins (1-2 cm) guarantee zero coplanar interior faces.
            let shapes = vec![
                // Lower body.
                mk([0.4, 1.6, 0.30], [4.2, 1.8, 0.62], body, metal, false, 0.0),
                // Cabin upper greenhouse (reflective glass; tucked 2 cm into lower body).
                mk([1.25, 1.72, 0.90], [2.2, 1.56, 0.58], cabin_glass, plain, true, 0.0),
                // Cabin roof cap (tucked 1 cm into greenhouse).
                mk([1.32, 1.75, 1.47], [2.06, 1.50, 0.09], body, metal, false, 0.0),
                // Four wheels (insets keep them non-coplanar with body sides).
                mk([0.85, 1.52, 0.0], [0.68, 0.18, 0.54], dark, plain, false, 0.0),
                mk([3.45, 1.52, 0.0], [0.68, 0.18, 0.54], dark, plain, false, 0.0),
                mk([0.85, 3.30, 0.0], [0.68, 0.18, 0.54], dark, plain, false, 0.0),
                mk([3.45, 3.30, 0.0], [0.68, 0.18, 0.54], dark, plain, false, 0.0),
                // Headlights (+x nose, glow at night; tucked 2 cm into nose).
                mk([4.58, 1.74, 0.48], [0.08, 0.30, 0.18], head, plain, false, 4.0),
                mk([4.58, 2.96, 0.48], [0.08, 0.30, 0.18], head, plain, false, 4.0),
                // Tail lights (-x rear, subtle red glow; tucked 2 cm into tail).
                mk([0.34, 1.74, 0.52], [0.08, 0.28, 0.16], tail, plain, false, 2.5),
                mk([0.34, 2.98, 0.52], [0.08, 0.28, 0.16], tail, plain, false, 2.5),
            ];
            Arc::from(shapes)
        })
        .collect()
}

/// Built-in 5-palette pedestrian models when `person_prefab` is omitted.
/// Centered inside a 1x1 cell (`free_half = 0.5`), height 1.70 m.
pub fn default_person_shapes() -> Vec<Arc<[ShapeDef]>> {
    let coats: [&str; 5] = ["#2c3e58", "#6e3236", "#b88a38", "#3a5640", "#46484e"];
    let pants: [&str; 5] = ["#282c34", "#36383e", "#2e3c4c", "#423c34", "#24262b"];
    let skin = Rgba::parse_hex("#d8b090").unwrap();
    let plain = tex_idx("plain");

    let mk = |at: [f32; 3], size: [f32; 3], color: Rgba| ShapeDef {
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
            glass: false,
            parts: Vec::new(),
            texture: plain,
            glow: 0.0,
        })),
    };

    coats
        .iter()
        .zip(pants.iter())
        .map(|(coat_hex, pant_hex)| {
            let coat = Rgba::parse_hex(coat_hex).unwrap();
            let leg = Rgba::parse_hex(pant_hex).unwrap();
            let shapes = vec![
                // Left and right legs.
                mk([0.41, 0.34, 0.0], [0.18, 0.14, 0.78], leg),
                mk([0.41, 0.52, 0.0], [0.18, 0.14, 0.78], leg),
                // Torso / coat (tucked 2 cm over leg tops).
                mk([0.36, 0.29, 0.76], [0.28, 0.42, 0.64], coat),
                // Left and right arms.
                mk([0.42, 0.17, 0.84], [0.16, 0.11, 0.50], coat),
                mk([0.42, 0.72, 0.84], [0.16, 0.11, 0.50], coat),
                // Neck + head (tucked 2 cm).
                mk([0.44, 0.44, 1.38], [0.12, 0.12, 0.07], skin),
                mk([0.39, 0.39, 1.43], [0.22, 0.22, 0.26], skin),
            ];
            Arc::from(shapes)
        })
        .collect()
}

fn tex_idx(name: &str) -> u8 {
    rwgpuengine_data::schema::TEXTURES.iter().position(|t| *t == name).unwrap_or(0) as u8
}
