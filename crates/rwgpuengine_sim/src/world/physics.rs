//! Bodies on the ground plane (ADR 0038): free things with a `body`, which
//! the physics moves. Owned and simple, as the study's spike was: no rented
//! library, level ground, nothing that tumbles or stacks.
//!
//! A step's part (after wanderers, before the `AfterMovement` systems):
//!
//! 1. **Each body goes**, in id order. One that drives (`drive`) answers its
//!    throttle and steering as a car does: pushed along its heading or
//!    braked, turned as it rolls, sliding sideways only as its grip allows.
//!    Any other goes a share of the way to the velocity its driver wants
//!    (`Step::walk`) and faces that way. Then it moves its velocity.
//! 2. **Each body is pushed out of what it overlaps**, twice, in id order:
//!    the blockers on cells around it (solid, pushable or actors: their cells
//!    as boxes), the ground's edge, then each other body after it in id
//!    order, once a pair. Two bodies share the push and trade speed by their
//!    masses; a thing on cells or the edge does not move. A body loses its
//!    speed into what it hit and keeps `bounce` of it as speed away.
//!
//! A contact that was not there in the step before, at [`HIT_SPEED`] or
//! faster, is a `hit` in the event log. Leaning on a wall, or pushing a
//! person along, is one hit when it starts, not one a step.
//!
//! The cell index is the broad phase: a body asks it what stands on the
//! cells its circle touches, and one more all round, then measures each
//! exactly. In checking builds a scan of every entity says what it touches
//! too, and the two must agree. Every number is `f64`, every operation exact
//! (`+ - * /`, `sqrt`, comparisons) or the owned sine, cosine and arc tangent.

use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits::CONTACT_TESTS_PER_STEP;
use rwgpuengine_core::math::{atan2_deg, sin_cos_deg64};
use rwgpuengine_data::cell_of;

use super::index::Kind;
use super::{Entity, EntityId, World};
use crate::events::EventKind;

/// Slower than this into what it meets, in metres a second, a body rests
/// against it: no `hit` is written.
pub const HIT_SPEED: f64 = 0.5;
/// Times a step pushes bodies out of what they overlap.
const PASSES: usize = 2;
/// The share of the way to its wanted velocity a body without `drive` goes
/// each step.
const WALK_REACH: f64 = 0.3;
/// A car turns less at speed: its turning is divided by 1 + this times its
/// speed in metres a second.
const STEER_FADE: f64 = 0.08;

/// An outline on the ground plane, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Outline {
    Circle {
        mid: [f64; 2],
        r: f64,
    },
    /// A box whose length lies along `axis` (of unit length).
    Box {
        mid: [f64; 2],
        half: [f64; 2],
        axis: [f64; 2],
    },
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// What stops a body, besides other bodies: an enabled thing on cells that is
/// solid, pushable or an actor (what stops a mover).
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn is_blocker(e: &Entity) -> bool {
    let actor = e.mover.is_some() || e.patrol.is_some() || e.wander.is_some();
    e.enabled && e.free.is_none() && e.screen_pos.is_none() && (e.solid || e.pushable || actor)
}

/// Is `e` a body the physics moves?
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn is_body(e: &Entity) -> bool {
    e.enabled && e.free.is_some() && e.body.is_some()
}

/// The outline of a body, or of the cells a thing on cells covers.
pub(super) fn outline(e: &Entity, cell: f64) -> Outline {
    if let (Some(f), Some(b)) = (&e.free, &e.body) {
        let mid = [f.at[0], f.at[1]];
        return match b.def.size() {
            None => Outline::Circle { mid, r: f.radius },
            Some([l, w]) => {
                let (s, c) = sin_cos_deg64(f.heading);
                Outline::Box { mid, half: [l / 2.0, w / 2.0], axis: [c, s] }
            }
        };
    }
    // Cell x spans (x - 0.5) to (x + 0.5) cells, in metres.
    let [x, y] = e.cell();
    let [w, h] = e.footprint;
    let lo = [(f64::from(x) - 0.5) * cell, (f64::from(y) - 0.5) * cell];
    let hi = [(f64::from(x) + f64::from(w) - 0.5) * cell, (f64::from(y) + f64::from(h) - 0.5) * cell];
    Outline::Box {
        mid: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0],
        half: [(hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0],
        axis: [1.0, 0.0],
    }
}

/// If `a` overlaps `b`: the direction to push `a` out along (of unit
/// length) and how deep it is in.
pub(super) fn touch(a: Outline, b: Outline) -> Option<([f64; 2], f64)> {
    match (a, b) {
        (Outline::Circle { mid: p, r: ra }, Outline::Circle { mid: q, r: rb }) => {
            let d = [p[0] - q[0], p[1] - q[1]];
            let (d2, r) = (dot(d, d), ra + rb);
            if d2 >= r * r {
                return None;
            }
            let len = d2.sqrt();
            if len <= 1e-9 {
                return Some(([1.0, 0.0], r));
            }
            Some(([d[0] / len, d[1] / len], r - len))
        }
        (Outline::Circle { mid, r }, Outline::Box { mid: bm, half, axis }) => circle_box(mid, r, bm, half, axis),
        (Outline::Box { mid, half, axis }, Outline::Circle { mid: cm, r }) => {
            circle_box(cm, r, mid, half, axis).map(|(n, d)| ([-n[0], -n[1]], d))
        }
        (Outline::Box { mid: am, half: ah, axis: ax }, Outline::Box { mid: bm, half: bh, axis: bx }) => {
            // Each box's two directions; the shallowest overlap is the way out.
            let (ay, by) = ([-ax[1], ax[0]], [-bx[1], bx[0]]);
            let d = [am[0] - bm[0], am[1] - bm[1]];
            let mut best: Option<([f64; 2], f64)> = None;
            for n in [ax, ay, bx, by] {
                let ra = (dot(ax, n) * ah[0]).abs() + (dot(ay, n) * ah[1]).abs();
                let rb = (dot(bx, n) * bh[0]).abs() + (dot(by, n) * bh[1]).abs();
                let dist = dot(d, n);
                let depth = ra + rb - dist.abs();
                if depth <= 0.0 {
                    return None;
                }
                if best.is_none_or(|(_, deepest)| depth < deepest) {
                    best = Some((if dist < 0.0 { [-n[0], -n[1]] } else { n }, depth));
                }
            }
            best
        }
    }
}

fn circle_box(c: [f64; 2], r: f64, mid: [f64; 2], half: [f64; 2], axis: [f64; 2]) -> Option<([f64; 2], f64)> {
    let side = [-axis[1], axis[0]];
    let d = [c[0] - mid[0], c[1] - mid[1]];
    let (lx, ly) = (dot(d, axis), dot(d, side));
    let (ex, ey) = (lx - lx.clamp(-half[0], half[0]), ly - ly.clamp(-half[1], half[1]));
    let d2 = ex * ex + ey * ey;
    if d2 >= r * r {
        return None;
    }
    let world = |x: f64, y: f64| [axis[0] * x + side[0] * y, axis[1] * x + side[1] * y];
    if d2 > 1e-18 {
        let len = d2.sqrt();
        return Some((world(ex / len, ey / len), r - len));
    }
    // Its middle is inside the box: out through the nearest side.
    let (dx, dy) = (half[0] - lx.abs(), half[1] - ly.abs());
    let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    Some(if dx < dy { (world(sign(lx), 0.0), dx + r) } else { (world(0.0, sign(ly)), dy + r) })
}

/// How far an outline reaches from its middle along x and along y.
fn extent(o: Outline) -> [f64; 2] {
    match o {
        Outline::Circle { r, .. } => [r, r],
        Outline::Box { half, axis, .. } => [
            (axis[0] * half[0]).abs() + (axis[1] * half[1]).abs(),
            (axis[1] * half[0]).abs() + (axis[0] * half[1]).abs(),
        ],
    }
}

/// Is `key` in `run`, a pass's contacts, grouped by their high half in
/// ascending order? A binary search finds the body's group; its few contacts
/// are looked at one by one.
fn noted(run: &[u64], key: u64) -> bool {
    let body = key >> 32;
    let from = run.partition_point(|k| k >> 32 < body);
    run[from..].iter().take_while(|k| *k >> 32 == body).any(|k| *k == key)
}

/// Degrees in -180 to 180.
fn wrap(degrees: f64) -> f64 {
    degrees - 360.0 * ((degrees + 180.0) / 360.0).floor()
}

/// What a body ran into.
#[derive(Clone, Copy)]
enum Against {
    Thing,
    Body,
    Edge,
}

impl Against {
    fn word(self) -> &'static str {
        match self {
            Against::Thing => "thing",
            Against::Body => "body",
            Against::Edge => "edge",
        }
    }
}

impl World {
    /// The physics' part of a step: every enabled body goes, then is pushed
    /// out of what it overlaps (the module's documentation says how).
    pub(super) fn run_bodies(&mut self) {
        let ids = self.enabled_with(Kind::Body);
        let starts: Vec<[f64; 2]> =
            ids.iter().map(|&id| self.entities[id as usize].free.map_or([0.0, 0.0], |f| [f.at[0], f.at[1]])).collect();
        self.contacts_now.clear();
        self.contacts_pass = 0;
        for &id in &ids {
            self.go(id);
        }
        let mut first_pass = 0;
        'passes: for pass in 0..PASSES {
            self.contacts_pass = self.contacts_now.len();
            for &id in &ids {
                if self.work.contacts_cut {
                    break 'passes;
                }
                self.collide(id);
            }
            if pass == 0 {
                first_pass = self.contacts_now.len();
            }
        }
        std::mem::swap(&mut self.contacts, &mut self.contacts_now);
        self.contacts_split = first_pass.min(self.contacts.len());
        let dt = self.step_seconds;
        if dt > 0.0 {
            let inv_dt = 1.0 / dt;
            for (&id, start) in ids.iter().zip(starts.iter()) {
                let e = &mut self.entities.0[id as usize];
                if let (Some(f), Some(b)) = (e.free.as_ref(), e.body.as_mut()) {
                    b.moved_velocity = [(f.at[0] - start[0]) * inv_dt, (f.at[1] - start[1]) * inv_dt];
                }
            }
        }
    }

    /// Body `id` answers its driver, then moves its velocity for one step.
    fn go(&mut self, id: EntityId) {
        let dt = self.step_seconds;
        let e = &mut self.entities.0[id as usize];
        let (Some(f), Some(b)) = (e.free.as_mut(), e.body.as_mut()) else { return };
        let v = b.velocity;
        b.velocity = match b.drive {
            Some(d) => {
                let (s, c) = sin_cos_deg64(f.heading);
                let (fwd, left) = ([c, s], [-s, c]);
                let mut along = dot(v, fwd);
                let side = dot(v, left) * (1.0 - d.grip);
                let [throttle, steer] = b.wish;
                // A throttle against the way it rolls is a brake, down to a stop.
                if throttle != 0.0 && (along == 0.0 || (throttle > 0.0) == (along > 0.0)) {
                    along += throttle * d.power * dt;
                } else if throttle != 0.0 {
                    let slow = throttle.abs() * d.brake * dt;
                    along = if along > 0.0 { (along - slow).max(0.0) } else { (along + slow).min(0.0) };
                }
                along -= along * d.drag * dt;
                along = along.clamp(-d.reverse, d.top);
                // Degrees a metre at full lock, times metres a second, less at speed.
                let turn = steer * d.steer * along / (1.0 + along.abs() * STEER_FADE);
                f.heading = wrap(f.heading + turn * dt);
                [fwd[0] * along + left[0] * side, fwd[1] * along + left[1] * side]
            }
            None => {
                let w = b.wish;
                if w != [0.0, 0.0] {
                    f.heading = atan2_deg(w[1], w[0]);
                }
                [v[0] + (w[0] - v[0]) * WALK_REACH, v[1] + (w[1] - v[1]) * WALK_REACH]
            }
        };
        let v = b.velocity;
        let is_walker = b.drive.is_none();
        let dx = v[0] * dt;
        let dy = v[1] * dt;
        let at = [f.at[0] + dx, f.at[1] + dy, f.at[2]];
        if is_walker {
            let step_dist = (dx * dx + dy * dy).sqrt();
            b.stride += step_dist;
        }
        if !self.put_free(id, at)
            && let Some(b) = self.entities.0[id as usize].body.as_mut()
        {
            // Too far out (2^30 cells): it stops where it was.
            b.velocity = [0.0, 0.0];
        }
    }

    /// Push body `id` out of what it overlaps: the blockers on cells around
    /// it, the ground's edge, then each body after it in id order.
    fn collide(&mut self, id: EntityId) {
        let cell = self.cell;
        let (at, reach) = match &self.entities[id as usize].free {
            Some(f) => ([f.at[0], f.at[1]], f.radius),
            None => return,
        };
        let lo = cell_of([at[0] - reach, at[1] - reach], cell).map(|v| v.saturating_sub(1));
        let hi = cell_of([at[0] + reach, at[1] + reach], cell).map(|v| v.saturating_add(1));
        let mut near = std::mem::take(&mut self.near_buffer);
        self.index.obstacles(lo, hi, id, &mut near);
        #[cfg(not(target_arch = "wasm32"))]
        if self.checking() {
            self.check_contacts(id, &near);
        }
        // Things on cells first, then the bodies after it.
        for bodies in [false, true] {
            for &other in &near {
                let is_body = self.entities[other as usize].body.is_some();
                if is_body != bodies || (is_body && other < id) {
                    continue;
                }
                if !self.count_contact(id, other) {
                    self.near_buffer = near;
                    return;
                }
                let me = outline(&self.entities[id as usize], cell);
                let it = outline(&self.entities[other as usize], cell);
                if let Some((n, depth)) = touch(me, it) {
                    if is_body {
                        self.push_pair(id, other, n, depth);
                    } else {
                        self.push_off(id, Some(other), n, depth, Against::Thing);
                    }
                }
            }
            if !bodies {
                #[cfg(feature = "district")]
                if !self.collide_district(id) {
                    self.near_buffer = near;
                    return;
                }
                #[cfg(feature = "district")]
                if !self.collide_traffic(id) {
                    self.near_buffer = near;
                    return;
                }
                self.push_off_edge(id);
            }
        }
        self.near_buffer = near;
    }

    /// Collide body `id` against the district's building lots and kerbside
    /// posts in overlapping blocks (O(1) lookup, verified against a full scan
    /// in checking builds; ADR 0026, ADR 0039). Returns `false` if the step
    /// reached `CONTACT_TESTS_PER_STEP`.
    #[cfg(feature = "district")]
    #[inline(never)]
    fn collide_district(&mut self, id: EntityId) -> bool {
        let Some(district) = self.district.clone() else { return true };
        let cell = self.cell;
        let me = outline(&self.entities[id as usize], cell);
        let mid = match me {
            Outline::Circle { mid, .. } | Outline::Box { mid, .. } => mid,
        };
        let ext = extent(me);
        let lo = [mid[0] - ext[0] - 1.0, mid[1] - ext[1] - 1.0];
        let hi = [mid[0] + ext[0] + 1.0, mid[1] + ext[1] + 1.0];
        let (bx_range, by_range) = district.blocks_overlapping(lo, hi);

        #[cfg(not(target_arch = "wasm32"))]
        if self.checking() {
            let mut found = Vec::new();
            for by in by_range.clone() {
                for bx in bx_range.clone() {
                    let (base, lots) = district.block_lots(bx, by);
                    for (k, lot) in lots.iter().enumerate() {
                        let it = Outline::Box { mid: lot.mid, half: lot.half, axis: [1.0, 0.0] };
                        if touch(me, it).is_some() {
                            found.push((0u8, base + k as u32));
                        }
                    }
                    let (pbase, posts) = district.block_posts(bx, by);
                    for (k, post) in posts.iter().enumerate() {
                        let it = Outline::Circle { mid: post.at, r: post.radius };
                        if touch(me, it).is_some() {
                            found.push((1u8, pbase + k as u32));
                        }
                    }
                }
            }
            found.sort_unstable();
            let mut scanned = Vec::new();
            for (k, lot) in district.lots.iter().enumerate() {
                let it = Outline::Box { mid: lot.mid, half: lot.half, axis: [1.0, 0.0] };
                if touch(me, it).is_some() {
                    scanned.push((0u8, k as u32));
                }
            }
            for (k, post) in district.posts.iter().enumerate() {
                let it = Outline::Circle { mid: post.at, r: post.radius };
                if touch(me, it).is_some() {
                    scanned.push((1u8, k as u32));
                }
            }
            assert_eq!(found, scanned, "district block index and scan disagree on body #{id}");
        }

        for by in by_range {
            for bx in bx_range.clone() {
                let (base, lots) = district.block_lots(bx, by);
                for (k, lot) in lots.iter().enumerate() {
                    if !self.count_contact_static(id, "a building") {
                        return false;
                    }
                    let me = outline(&self.entities[id as usize], cell);
                    let it = Outline::Box { mid: lot.mid, half: lot.half, axis: [1.0, 0.0] };
                    if let Some((n, depth)) = touch(me, it) {
                        let key_lo = 0x8000_0000u32 | ((base + k as u32) & 0x3FFF_FFFF);
                        let what = format!("building {}.{}#{}", lot.block[0], lot.block[1], lot.index);
                        self.push_off_static(id, key_lo, n, depth, "building", &what);
                    }
                }
                let (pbase, posts) = district.block_posts(bx, by);
                for (k, post) in posts.iter().enumerate() {
                    let kind_word = match post.kind {
                        rwgpuengine_data::district::PostKind::Lamp => "lamp",
                        rwgpuengine_data::district::PostKind::Tree => "tree",
                    };
                    if !self.count_contact_static(id, kind_word) {
                        return false;
                    }
                    let me = outline(&self.entities[id as usize], cell);
                    let it = Outline::Circle { mid: post.at, r: post.radius };
                    if let Some((n, depth)) = touch(me, it) {
                        let key_lo = 0xC000_0000u32 | ((pbase + k as u32) & 0x3FFF_FFFF);
                        let what = format!("{kind_word} {}.{}#{k}", post.block[0], post.block[1]);
                        self.push_off_static(id, key_lo, n, depth, kind_word, &what);
                    }
                }
            }
        }
        true
    }

    #[cfg(feature = "district")]
    fn count_contact_static(&mut self, id: EntityId, what: &str) -> bool {
        self.work.contact_tests += 1;
        if self.work.contact_tests as u64 <= CONTACT_TESTS_PER_STEP.value {
            return true;
        }
        let limit = CONTACT_TESTS_PER_STEP.value;
        let msg = format!(
            "the bodies of one step tested more than {limit} contacts (the last {} against {what}); the rest of this \
             step's collisions were not looked at (E0308)",
            self.describe(id),
        );
        self.reached(&CONTACT_TESTS_PER_STEP, &msg);
        let data = Json::object().with("code", "E0308");
        self.write(EventKind::Error, Some(id), None, msg, data);
        self.work.contacts_cut = true;
        false
    }

    #[cfg(feature = "district")]
    fn push_off_static(
        &mut self,
        id: EntityId,
        key_lo: u32,
        n: [f64; 2],
        depth: f64,
        against: &'static str,
        what: &str,
    ) {
        let e = &mut self.entities.0[id as usize];
        let (Some(f), Some(b)) = (e.free.as_ref(), e.body.as_mut()) else { return };
        let at = [f.at[0] + n[0] * depth, f.at[1] + n[1] * depth, f.at[2]];
        let into = dot(b.velocity, n);
        let mut speed = 0.0;
        if into < 0.0 {
            speed = -into;
            let k = (1.0 + b.def.bounce) * into;
            b.velocity = [b.velocity[0] - n[0] * k, b.velocity[1] - n[1] * k];
        }
        self.put_free(id, at);
        let key = (u64::from(id) << 32) | u64::from(key_lo);
        let (last, now) = (&self.contacts, &self.contacts_now);
        let seen = noted(&last[..self.contacts_split], key)
            || noted(&last[self.contacts_split..], key)
            || noted(&now[..self.contacts_pass], key)
            || noted(&now[self.contacts_pass..], key);
        self.contacts_now.push(key);
        if seen || speed < HIT_SPEED {
            return;
        }
        self.push_hit(id, None, against, speed);
        let vol = (speed / 12.0).clamp(0.2, 1.0) as f32;
        let pitch = (0.85 + 0.3 * (speed / 15.0).min(1.0)) as f32;
        self.push_sound("hit", vol, pitch, Some(id), false);
        if !self.wants(EventKind::Hit, Some(id), None) {
            return;
        }
        let msg = format!("{} hit {what} at {speed:.1} m/s", self.describe(id));
        let data = Json::object().with("speed", speed).with("against", against).with("what", what);
        self.write(EventKind::Hit, Some(id), None, msg, data);
    }

    /// Collide body `id` against nearby active traffic cars and pedestrians via
    /// overlapping district blocks' lanes (O(1) lookup, verified against a full
    /// scan in checking builds; ADR 0026, ADR 0040). On contact, the struck car
    /// or person leaves its lane and is handed over as a real ADR 0038 `Body`
    /// entity, trading momentum via `push_pair`.
    #[cfg(feature = "district")]
    #[inline(never)]
    fn collide_traffic(&mut self, id: EntityId) -> bool {
        let (Some(district), true) = (self.district.clone(), self.traffic.is_some()) else {
            return true;
        };
        let cell = self.cell;
        let me = outline(&self.entities[id as usize], cell);
        let mid = match me {
            Outline::Circle { mid, .. } | Outline::Box { mid, .. } => mid,
        };
        let ext = extent(me);
        // Pad by car half-length + margin so any traffic car whose nose touches `me` is found.
        let lo = [mid[0] - ext[0] - 3.5, mid[1] - ext[1] - 3.5];
        let hi = [mid[0] + ext[0] + 3.5, mid[1] + ext[1] + 3.5];
        let (bx_range, by_range) = district.blocks_overlapping(lo, hi);

        // Gather unique candidate lanes from overlapping blocks (typically 6-12 lanes).
        let mut cand_lanes: Vec<u32> = Vec::new();
        for by in by_range {
            for bx in bx_range.clone() {
                for &li in district.block_lanes(bx, by) {
                    if !cand_lanes.contains(&li) {
                        cand_lanes.push(li);
                    }
                }
            }
        }
        cand_lanes.sort_unstable();

        #[cfg(not(target_arch = "wasm32"))]
        if self.checking() {
            let traffic = self.traffic.as_ref().unwrap();
            let mut found = Vec::new();
            for &li in &cand_lanes {
                let lane = &district.lanes[li as usize];
                for &cid in &traffic.lane_cars[li as usize] {
                    let c = traffic.cars[cid as usize];
                    let it = Outline::Box { mid: lane.point_at(c.s), half: [2.2, 0.9], axis: lane.dir };
                    if touch(me, it).is_some() {
                        found.push((0u8, cid));
                    }
                }
                for &pid in &traffic.lane_people[li as usize] {
                    let p = traffic.people[pid as usize];
                    let it = Outline::Circle { mid: lane.pavement_point_at(p.s), r: super::traffic::PERSON_RADIUS };
                    if touch(me, it).is_some() {
                        found.push((1u8, pid));
                    }
                }
            }
            found.sort_unstable();
            let mut scanned = Vec::new();
            for c in &traffic.cars {
                if c.handed_over.is_some() {
                    continue;
                }
                let lane = &district.lanes[c.lane as usize];
                let it = Outline::Box { mid: lane.point_at(c.s), half: [2.2, 0.9], axis: lane.dir };
                if touch(me, it).is_some() {
                    scanned.push((0u8, c.id));
                }
            }
            for p in &traffic.people {
                if p.handed_over.is_some() {
                    continue;
                }
                let lane = &district.lanes[p.lane as usize];
                let it = Outline::Circle { mid: lane.pavement_point_at(p.s), r: super::traffic::PERSON_RADIUS };
                if touch(me, it).is_some() {
                    scanned.push((1u8, p.id));
                }
            }
            scanned.sort_unstable();
            assert_eq!(found, scanned, "traffic block-lane index and scan disagree on body #{id}");
        }

        // Collect hits first so we can mutate `World` cleanly on handover.
        let mut car_hits: Vec<(u32, [f64; 2], f64)> = Vec::new();
        let mut person_hits: Vec<(u32, [f64; 2], f64)> = Vec::new();

        for &li in &cand_lanes {
            let lane = &district.lanes[li as usize];
            let cars_on_lane: Vec<u32> =
                self.traffic.as_ref().unwrap().lane_cars[li as usize].iter().copied().collect();
            for cid in cars_on_lane {
                if !self.count_contact_static(id, "a traffic car") {
                    return false;
                }
                let c = self.traffic.as_ref().unwrap().cars[cid as usize];
                if c.handed_over.is_some() {
                    continue;
                }
                let me = outline(&self.entities[id as usize], cell);
                let it = Outline::Box { mid: lane.point_at(c.s), half: [2.2, 0.9], axis: lane.dir };
                if let Some((n, depth)) = touch(me, it) {
                    car_hits.push((cid, n, depth));
                }
            }
            let people_on_lane: Vec<u32> = self.traffic.as_ref().unwrap().lane_people[li as usize].clone();
            for pid in people_on_lane {
                if !self.count_contact_static(id, "a pedestrian") {
                    return false;
                }
                let p = self.traffic.as_ref().unwrap().people[pid as usize];
                if p.handed_over.is_some() {
                    continue;
                }
                let me = outline(&self.entities[id as usize], cell);
                let it = Outline::Circle { mid: lane.pavement_point_at(p.s), r: super::traffic::PERSON_RADIUS };
                if let Some((n, depth)) = touch(me, it) {
                    person_hits.push((pid, n, depth));
                }
            }
        }

        for (cid, n, depth) in car_hits {
            self.handover_traffic_car(id, cid, &district, n, depth);
        }
        for (pid, n, depth) in person_hits {
            self.handover_traffic_person(id, pid, &district, n, depth);
        }
        true
    }

    /// Reuse an existing handed-over traffic entity or create a new one,
    /// keeping `self.index` and `self.drivers` in sync.
    #[cfg(feature = "district")]
    #[allow(clippy::too_many_arguments)]
    fn upsert_traffic_entity(
        &mut self,
        name: &str,
        prefab: Option<String>,
        footprint: [i32; 2],
        shape_idx: u32,
        free: super::Free,
        body: super::Body,
    ) -> Option<EntityId> {
        debug_assert!(
            body.def.size().is_none() || free.radius == body.def.reach(free.radius),
            "box body '{name}' must enter the index with its half-diagonal reach ({}), not {}",
            body.def.reach(free.radius),
            free.radius,
        );
        let cell = self.cell;
        let pos = [(free.at[0] / cell) as f32, (free.at[1] / cell) as f32, (free.at[2] / cell) as f32];
        if let Some(&eid) = self.names.get(name) {
            if let Some(e) = self.entities.0.get_mut(eid as usize) {
                e.enabled = true;
                e.pos = pos;
                e.free = Some(free);
                e.body = Some(Box::new(body));
            }
            self.resync(eid);
            return Some(eid);
        }
        if self.entities.len() >= self.max_entities {
            return None;
        }
        let new_id = self.entities.len() as EntityId;
        let entity = super::Entity {
            id: new_id,
            name: Some(name.to_string()),
            prefab,
            enabled: true,
            pos,
            footprint,
            turn: 0,
            solid: false,
            pushable: false,
            tile: None,
            block: None,
            sprite: None,
            mover: None,
            patrol: None,
            wander: None,
            trigger: None,
            label: None,
            screen_pos: None,
            props: std::collections::BTreeMap::new(),
            counts: Vec::new(),
            allow: vec!["W0301".into(), "W0303".into()],
            shapes: Some(shape_idx),
            free: Some(free),
            body: Some(Box::new(body)),
            #[cfg(feature = "city")]
            road: None,
        };
        self.entities.0.push(entity);
        self.names.insert(name.to_string(), new_id);
        self.register_driver(new_id);
        let entered = self.entities.0[new_id as usize].clone();
        self.index.enter(&entered);
        Some(new_id)
    }

    /// Hand traffic car `car_id` over from its lane to ADR 0038 physics on contact with `striker`.
    #[cfg(feature = "district")]
    #[inline(never)]
    fn handover_traffic_car(
        &mut self,
        striker: EntityId,
        car_id: u32,
        district: &super::district::DistrictWorld,
        n: [f64; 2],
        depth: f64,
    ) {
        let (old_lane, s, v, shape_idx, car_fp, prefab) = {
            let t = self.traffic.as_ref().unwrap();
            let c = t.cars[car_id as usize];
            if c.handed_over.is_some() {
                return;
            }
            let si = t.car_shapes[usize::from(c.palette) % t.car_shapes.len()];
            (c.lane, c.s, c.v, si, t.car_footprint, t.def.car_prefab.clone())
        };
        let lane = &district.lanes[old_lane as usize];
        let pos = lane.point_at(s);
        let name = format!("traffic_car_{car_id}");
        let body_def = rwgpuengine_data::BodyDef { length: Some(4.4), width: Some(1.8), mass: 1200.0, bounce: 0.2 };
        let drive_def = rwgpuengine_data::DriveDef {
            power: 0.0,
            brake: 14.0,
            top: 20.0,
            reverse: 6.0,
            steer: 0.0,
            grip: 0.85,
            drag: 1.5,
        };
        let Some(new_id) = self.upsert_traffic_entity(
            &name,
            prefab,
            car_fp,
            shape_idx,
            super::Free { at: [pos[0], pos[1], 0.0], heading: lane.heading, radius: body_def.reach(0.0) },
            super::Body {
                def: body_def,
                drive: Some(drive_def),
                velocity: [lane.dir[0] * v, lane.dir[1] * v],
                moved_velocity: [lane.dir[0] * v, lane.dir[1] * v],
                wish: [0.0, 0.0],
                stride: 0.0,
            },
        ) else {
            return;
        };
        self.traffic.as_mut().unwrap().detach_car(car_id, new_id);
        // Apply ADR 0038 impulse and push both apart.
        self.push_pair(striker, new_id, n, depth);
        // Record the handover in the event log when wanted.
        if self.wants(EventKind::Hit, Some(new_id), Some(striker)) {
            let msg = format!("{name} left lane {old_lane} after collision with {}", self.describe(striker));
            let data =
                Json::object().with("handover", true).with("lane", old_lane as i64).with("against", "traffic_car");
            self.write(EventKind::Hit, Some(new_id), Some(striker), msg, data);
        }
    }

    /// Hand pedestrian `person_id` over from their pavement strip on contact with `striker`.
    /// Per Lantern Quarter L2, nobody is hurt: the person is gently nudged aside and a car
    /// touching them slows to walking pace.
    #[cfg(feature = "district")]
    #[inline(never)]
    fn handover_traffic_person(
        &mut self,
        striker: EntityId,
        person_id: u32,
        district: &super::district::DistrictWorld,
        n: [f64; 2],
        depth: f64,
    ) {
        let (old_lane, s, v, walk_phase, shape_idx, person_fp, prefab) = {
            let t = self.traffic.as_ref().unwrap();
            let p = t.people[person_id as usize];
            if p.handed_over.is_some() {
                return;
            }
            let si = t.person_shapes[usize::from(p.palette) % t.person_shapes.len()];
            (p.lane, p.s, p.v, p.walk_phase, si, t.person_footprint, t.def.person_prefab.clone())
        };
        let lane = &district.lanes[old_lane as usize];
        let pos = lane.pavement_point_at(s);
        let z = rwgpuengine_data::district::KERB;
        let name = format!("traffic_person_{person_id}");
        let body_def = rwgpuengine_data::BodyDef { length: None, width: None, mass: 75.0, bounce: 0.1 };
        let Some(new_id) = self.upsert_traffic_entity(
            &name,
            prefab,
            person_fp,
            shape_idx,
            super::Free { at: [pos[0], pos[1], z], heading: lane.heading, radius: super::traffic::PERSON_RADIUS },
            super::Body {
                def: body_def,
                drive: None,
                velocity: [lane.dir[0] * v, lane.dir[1] * v],
                moved_velocity: [lane.dir[0] * v, lane.dir[1] * v],
                wish: [0.0, 0.0],
                stride: walk_phase,
            },
        ) else {
            return;
        };
        self.traffic.as_mut().unwrap().detach_person(person_id, new_id);
        self.push_pair(striker, new_id, n, depth);
        // Cap striker's speed to walking pace (<= 2 m/s) while nudging a person (L2).
        if let Some(b) = self.entities.0[striker as usize].body.as_mut() {
            let spd = (b.velocity[0] * b.velocity[0] + b.velocity[1] * b.velocity[1]).sqrt();
            if spd > 2.0 {
                let scale = 2.0 / spd;
                b.velocity = [b.velocity[0] * scale, b.velocity[1] * scale];
            }
        }
        if self.wants(EventKind::Hit, Some(new_id), Some(striker)) {
            let msg = format!("{name} stepped aside from {} on lane {old_lane}", self.describe(striker));
            let data =
                Json::object().with("handover", true).with("lane", old_lane as i64).with("against", "traffic_person");
            self.write(EventKind::Hit, Some(new_id), Some(striker), msg, data);
        }
    }

    /// Test helper: hand over every active traffic car and pedestrian to physics
    /// so scale tests can exercise the return path with every actor waiting.
    #[cfg(all(test, feature = "district"))]
    pub(crate) fn handover_all_traffic_for_test(&mut self) {
        let Some(district) = self.district.clone() else { return };
        let Some(striker) = self.entities.iter().find(|e| e.enabled && e.body.is_some()).map(|e| e.id) else {
            return;
        };
        let n_cars = self.traffic.as_ref().map_or(0, |t| t.cars.len());
        let n_people = self.traffic.as_ref().map_or(0, |t| t.people.len());
        for cid in 0..n_cars as u32 {
            self.handover_traffic_car(striker, cid, &district, [1.0, 0.0], 0.0);
        }
        for pid in 0..n_people as u32 {
            self.handover_traffic_person(striker, pid, &district, [1.0, 0.0], 0.0);
        }
    }

    /// One more contact tested in this step: false, with an `error` event,
    /// once the step has tested [`CONTACT_TESTS_PER_STEP`].
    fn count_contact(&mut self, id: EntityId, other: EntityId) -> bool {
        self.work.contact_tests += 1;
        if self.work.contact_tests as u64 <= CONTACT_TESTS_PER_STEP.value {
            return true;
        }
        let limit = CONTACT_TESTS_PER_STEP.value;
        let msg = format!(
            "the bodies of one step tested more than {limit} contacts (the last {} against {}); the rest of this \
             step's collisions were not looked at (E0308)",
            self.describe(id),
            self.describe(other)
        );
        self.reached(&CONTACT_TESTS_PER_STEP, &msg);
        let data = Json::object().with("code", "E0308");
        self.write(EventKind::Error, Some(id), Some(other), msg, data);
        self.work.contacts_cut = true;
        false
    }

    /// Keep body `id` on the ground and/or inside the district (including all
    /// four outer edge streets): the outer edge stops it as a wall would.
    fn push_off_edge(&mut self, id: EntityId) {
        let cell = self.cell;
        let ground = self.ground.as_ref().map(|g| {
            ([-0.5 * cell, -0.5 * cell], [(f64::from(g.size[0]) - 0.5) * cell, (f64::from(g.size[1]) - 0.5) * cell])
        });
        let dist = self.district_bounds();
        let (lo, hi) = match (ground, dist) {
            (Some((glo, ghi)), Some((dlo, dhi))) => {
                ([glo[0].min(dlo[0]), glo[1].min(dlo[1])], [ghi[0].max(dhi[0]), ghi[1].max(dhi[1])])
            }
            (Some(b), None) | (None, Some(b)) => b,
            (None, None) => return,
        };
        for axis in 0..2 {
            let o = outline(&self.entities[id as usize], cell);
            let mid = match o {
                Outline::Circle { mid, .. } | Outline::Box { mid, .. } => mid,
            };
            let reach = extent(o)[axis];
            let n = |sign: f64| if axis == 0 { [sign, 0.0] } else { [0.0, sign] };
            if mid[axis] - reach < lo[axis] {
                self.push_off(id, None, n(1.0), lo[axis] - (mid[axis] - reach), Against::Edge);
            } else if mid[axis] + reach > hi[axis] {
                self.push_off(id, None, n(-1.0), mid[axis] + reach - hi[axis], Against::Edge);
            }
        }
    }

    /// Push body `id` out along `n` by `depth`, off something that does not
    /// move, and take away its speed into it.
    fn push_off(&mut self, id: EntityId, other: Option<EntityId>, n: [f64; 2], depth: f64, against: Against) {
        let e = &mut self.entities.0[id as usize];
        let (Some(f), Some(b)) = (e.free.as_ref(), e.body.as_mut()) else { return };
        let at = [f.at[0] + n[0] * depth, f.at[1] + n[1] * depth, f.at[2]];
        let into = dot(b.velocity, n);
        let mut speed = 0.0;
        if into < 0.0 {
            speed = -into;
            let k = (1.0 + b.def.bounce) * into;
            b.velocity = [b.velocity[0] - n[0] * k, b.velocity[1] - n[1] * k];
        }
        self.put_free(id, at);
        self.hit(id, other, speed, against);
    }

    /// Bodies `a` and `b` overlap by `depth` along `n` (from `b` toward `a`):
    /// each gives way, and they trade speed, by the other's mass.
    fn push_pair(&mut self, a: EntityId, b: EntityId, n: [f64; 2], depth: f64) {
        let state = |w: &World, id: EntityId| {
            let e = &w.entities[id as usize];
            let (f, body) = (e.free.expect("a body is free"), e.body.as_deref().copied().expect("a body"));
            ([f.at[0], f.at[1], f.at[2]], body.velocity, 1.0 / body.def.mass, body.def.bounce)
        };
        let (pa, va, wa, ea) = state(self, a);
        let (pb, vb, wb, eb) = state(self, b);
        let sum = wa + wb;
        let (sa, sb) = (depth * wa / sum, depth * wb / sum);
        // Closing speed along `n`, and each one's own speed into the other.
        let closing = dot([va[0] - vb[0], va[1] - vb[1]], n);
        let (into_a, into_b) = (-dot(va, n), dot(vb, n));
        let (mut va, mut vb) = (va, vb);
        if closing < 0.0 {
            let impulse = -(1.0 + ea.min(eb)) * closing / sum;
            va = [va[0] + n[0] * impulse * wa, va[1] + n[1] * impulse * wa];
            vb = [vb[0] - n[0] * impulse * wb, vb[1] - n[1] * impulse * wb];
        }
        for (id, v) in [(a, va), (b, vb)] {
            if let Some(body) = self.entities.0[id as usize].body.as_mut() {
                body.velocity = v;
            }
        }
        self.put_free(a, [pa[0] + n[0] * sa, pa[1] + n[1] * sa, pa[2]]);
        self.put_free(b, [pb[0] - n[0] * sb, pb[1] - n[1] * sb, pb[2]]);
        // The one that ran into the other says so; of two as fast, the first.
        let (striker, struck) = if into_b > into_a { (b, a) } else { (a, b) };
        self.hit(striker, Some(struck), if closing < 0.0 { -closing } else { 0.0 }, Against::Body);
    }

    /// Note the contact, and write a `hit` if it is new since the last step,
    /// `speed` makes it one and the event is wanted.
    fn hit(&mut self, id: EntityId, other: Option<EntityId>, speed: f64, against: Against) {
        let (a, b) = match (against, other) {
            (Against::Body, Some(o)) => (id.min(o), id.max(o)),
            (_, o) => (id, o.unwrap_or(EntityId::MAX)),
        };
        let key = (u64::from(a) << 32) | u64::from(b);
        // New: not touching a step before (either pass), nor yet in this one
        // (an earlier pass, or this pass: a corner's two edges).
        let (last, now) = (&self.contacts, &self.contacts_now);
        let seen = noted(&last[..self.contacts_split], key)
            || noted(&last[self.contacts_split..], key)
            || noted(&now[..self.contacts_pass], key)
            || noted(&now[self.contacts_pass..], key);
        self.contacts_now.push(key);
        let new = !seen;
        if !new || speed < HIT_SPEED {
            return;
        }
        self.push_hit(id, other, against.word(), speed);
        let vol = (speed / 12.0).clamp(0.2, 1.0) as f32;
        let pitch = (0.85 + 0.3 * (speed / 15.0).min(1.0)) as f32;
        self.push_sound("hit", vol, pitch, Some(id), false);
        if !self.wants(EventKind::Hit, Some(id), other) {
            return;
        }
        let what = match other {
            Some(o) => self.describe(o),
            None => "the ground's edge".to_string(),
        };
        let msg = format!("{} hit {what} at {speed:.1} m/s", self.describe(id));
        let data = Json::object().with("speed", speed).with("against", against.word());
        self.write(EventKind::Hit, Some(id), other, msg, data);
    }

    /// Checking builds: what body `id` touches, from the index's candidates
    /// and from a scan of every entity, must be the same.
    #[cfg(not(target_arch = "wasm32"))]
    fn check_contacts(&self, id: EntityId, near: &[EntityId]) {
        let cell = self.cell;
        let me = outline(&self.entities[id as usize], cell);
        let touching = |ids: &mut dyn Iterator<Item = EntityId>| -> Vec<EntityId> {
            ids.filter(|o| touch(me, outline(&self.entities[*o as usize], cell)).is_some()).collect()
        };
        let found = touching(&mut near.iter().copied());
        let scanned =
            touching(&mut self.entities.iter().filter(|e| e.id != id && (is_body(e) || is_blocker(e))).map(|e| e.id));
        assert_eq!(found, scanned, "the index and the scan disagree on what body #{id} touches");
    }
}

#[cfg(all(test, debug_assertions, feature = "district"))]
mod radius_assert_tests {
    use rwgpuengine_data::{BodyDef, SceneLoader, Vfs};

    use crate::world::{Body, Free, World};

    #[test]
    #[should_panic(expected = "half-diagonal reach")]
    fn upsert_traffic_entity_panics_on_wrong_box_radius() {
        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"t\"\ntemplate = \"open-world\"\n");
        vfs.insert("scenes/main.toml", "[scene]\nname = \"t\"\n");
        let mut loader = SceneLoader::new(&vfs);
        let def = loader.load_scene("scenes/main.toml").unwrap();
        let mut w = World::new(&def, 1);
        let body_def = BodyDef { length: Some(4.4), width: Some(1.8), mass: 1200.0, bounce: 0.2 };
        w.upsert_traffic_entity(
            "traffic_car_0",
            None,
            [5, 5],
            0,
            Free { at: [10.0, 10.0, 0.0], heading: 0.0, radius: 0.25 },
            Body {
                def: body_def,
                drive: None,
                velocity: [0.0, 0.0],
                moved_velocity: [0.0, 0.0],
                wish: [0.0, 0.0],
                stride: 0.0,
            },
        );
    }
}
