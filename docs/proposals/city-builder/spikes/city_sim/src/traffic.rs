//! Cars on lanes, each with a route: not physics. A car is a lane, a distance along it and a speed,
//! as the engine's traffic is (ADR 0040), plus the lanes still ahead of it. It asks its lane who is
//! ahead, its crossing whose turn it is and the next lane of its route whether there is room. When a
//! road of its route is gone it asks for a new route at the next crossing (lazy re-routing).

use std::collections::VecDeque;

use crate::net::Net;
use crate::route::Router;

pub const STEPS_PER_S: i64 = 60;
/// 50 km/h on a street, 75 on an avenue, in micrometres a step.
pub const V_STREET: i64 = 13_888_889 / STEPS_PER_S;
pub const V_AVENUE: i64 = 20_833_333 / STEPS_PER_S;
/// 2 m/s^2, in micrometres a step a step.
pub const ACCEL: i64 = 2_000_000 / (STEPS_PER_S * STEPS_PER_S);
pub const CAR_LEN: i64 = 4_800_000;
pub const KEEP: i64 = 2_000_000;
pub const ENTRY_CLEAR: i64 = CAR_LEN + KEEP;
/// The time a car keeps to the one ahead, in steps.
pub const HEADWAY: i64 = STEPS_PER_S;
/// Each way of a light is green this long.
pub const GREEN: u64 = 12 * 60;
const FREE: i64 = i64::MAX / 4;

#[derive(Clone, Debug, Default)]
pub struct Car {
    pub lane: u32,
    pub s: i64,
    pub v: i64,
    /// Lanes of the route; `route[at]` is the lane the car is on.
    pub route: Vec<u32>,
    pub at: u32,
    /// Who drives it (a citizen, or the flow scenario's slot).
    pub who: u32,
    pub alive: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub arrived: u64,
    pub turns: u64,
    pub rerouted: u64,
    pub stranded: u64,
    pub held_at_entry: u64,
}

enum Move {
    Arrive(u32),
    Turn(u32),
}

pub struct Traffic {
    pub cars: Vec<Car>,
    free: Vec<u32>,
    /// Cars on each lane, front (largest `s`) first.
    pub lanes: Vec<VecDeque<u32>>,
    pub active: usize,
    pub stats: Stats,
    moves: Vec<Move>,
    /// Who arrived in the last step, for the caller.
    pub arrivals: Vec<(u32, u32)>,
    scratch: Vec<u32>,
}

impl Traffic {
    pub fn new(net: &Net) -> Traffic {
        Traffic {
            cars: Vec::new(),
            free: Vec::new(),
            lanes: (0..net.lanes()).map(|_| VecDeque::new()).collect(),
            active: 0,
            stats: Stats::default(),
            moves: Vec::new(),
            arrivals: Vec::new(),
            scratch: Vec::new(),
        }
    }

    /// Is there room at the start of `lane` for one more car?
    pub fn room(&self, lane: u32) -> bool {
        self.lanes[lane as usize].back().is_none_or(|&c| self.cars[c as usize].s >= ENTRY_CLEAR)
    }

    /// Put a car on the first lane of `route`; false when there is no room there now.
    pub fn spawn(&mut self, route: &[u32], who: u32) -> bool {
        let Some(&first) = route.first() else { return false };
        if !self.room(first) {
            return false;
        }
        let id = match self.free.pop() {
            Some(id) => id,
            None => {
                self.cars.push(Car::default());
                (self.cars.len() - 1) as u32
            }
        };
        let car = &mut self.cars[id as usize];
        car.lane = first;
        car.s = 0;
        car.v = 0;
        car.route.clear();
        car.route.extend_from_slice(route);
        car.at = 0;
        car.who = who;
        car.alive = true;
        self.lanes[first as usize].push_back(id);
        self.active += 1;
        true
    }

    fn despawn(&mut self, id: u32) {
        self.cars[id as usize].alive = false;
        self.free.push(id);
        self.active -= 1;
    }

    /// The cars on a road that was just removed: taken off, and returned with the node each was
    /// heading from, so their drivers can ask again.
    pub fn clear_edge(&mut self, net: &Net, e: u32, out: &mut Vec<(u32, u32)>) {
        for lane in [e * 2, e * 2 + 1] {
            while let Some(id) = self.lanes[lane as usize].pop_front() {
                out.push((self.cars[id as usize].who, net.lane_start(lane)));
                self.despawn(id);
            }
        }
    }

    /// Does any car's route still ahead use a lane that is gone? The eager way to find who must
    /// re-route; the step itself re-routes lazily.
    pub fn scan_dead_routes(&self, net: &Net) -> usize {
        let mut n = 0;
        for c in &self.cars {
            if c.alive && c.route[c.at as usize + 1..].iter().any(|&l| !net.lane_alive(l)) {
                n += 1;
            }
        }
        n
    }

    fn green(net: &Net, lane: u32, frame: u64) -> bool {
        let node = net.lane_end(lane);
        if !net.nodes[node as usize].signal {
            return true;
        }
        let horizontal = net.edges[(lane / 2) as usize].horizontal;
        let phase = (frame / GREEN + u64::from(node)) % 2;
        (phase == 0) == horizontal
    }

    /// One step of every car.
    pub fn step(&mut self, net: &Net, router: &mut Router, frame: u64) {
        self.moves.clear();
        self.arrivals.clear();
        for lane in 0..self.lanes.len() as u32 {
            if self.lanes[lane as usize].is_empty() {
                continue;
            }
            let e = &net.edges[(lane / 2) as usize];
            let len = e.len;
            let vmax = if e.arterial { V_AVENUE } else { V_STREET };
            let mut ahead = FREE;
            let n = self.lanes[lane as usize].len();
            for k in 0..n {
                let id = self.lanes[lane as usize][k];
                let limit = if k == 0 { self.front_limit(net, router, lane, id, len, frame) } else { ahead - CAR_LEN };
                let car = &mut self.cars[id as usize];
                let target = if limit >= FREE / 2 { vmax } else { ((limit - KEEP - car.s) / HEADWAY).max(0) };
                car.v = vmax.min(car.v + ACCEL).min(target);
                car.s += car.v;
                if k == 0 && car.s >= len {
                    let last = car.at as usize + 1 == car.route.len();
                    self.moves.push(if last { Move::Arrive(id) } else { Move::Turn(id) });
                }
                ahead = car.s;
            }
        }
        let moves = std::mem::take(&mut self.moves);
        for m in &moves {
            match *m {
                Move::Arrive(id) => {
                    let lane = self.cars[id as usize].lane;
                    self.lanes[lane as usize].pop_front();
                    self.arrivals.push((self.cars[id as usize].who, net.lane_end(lane)));
                    self.despawn(id);
                    self.stats.arrived += 1;
                }
                Move::Turn(id) => {
                    let (lane, next) = {
                        let c = &self.cars[id as usize];
                        (c.lane, c.route[c.at as usize + 1])
                    };
                    let len = net.edges[(lane / 2) as usize].len;
                    if !self.room(next) || !net.lane_alive(next) {
                        let c = &mut self.cars[id as usize];
                        c.s = len;
                        c.v = 0;
                        self.stats.held_at_entry += 1;
                        continue;
                    }
                    self.lanes[lane as usize].pop_front();
                    let c = &mut self.cars[id as usize];
                    c.s = (c.s - len).min(ENTRY_CLEAR - 1);
                    c.lane = next;
                    c.at += 1;
                    self.lanes[next as usize].push_back(id);
                    self.stats.turns += 1;
                }
            }
        }
        self.moves = moves;
    }

    /// How far the car at the front of `lane` may go: on, or to the stop line. Re-routes it here when
    /// the next lane of its route is gone.
    fn front_limit(&mut self, net: &Net, router: &mut Router, lane: u32, id: u32, len: i64, frame: u64) -> i64 {
        let (at, rlen) = {
            let c = &self.cars[id as usize];
            (c.at as usize, c.route.len())
        };
        if at + 1 == rlen {
            return FREE;
        }
        let mut next = self.cars[id as usize].route[at + 1];
        if !net.lane_alive(next) {
            let dest = net.lane_end(*self.cars[id as usize].route.last().unwrap());
            let from = net.lane_end(lane);
            let mut path = std::mem::take(&mut self.scratch);
            if router.path(net, from, dest, &mut path) && !path.is_empty() {
                let c = &mut self.cars[id as usize];
                c.route.clear();
                c.route.push(lane);
                c.route.extend_from_slice(&path);
                c.at = 0;
                next = path[0];
                self.stats.rerouted += 1;
            } else {
                // Nowhere to go from here: it ends its trip at this crossing.
                let c = &mut self.cars[id as usize];
                c.route.truncate(at + 1);
                self.stats.stranded += 1;
                self.scratch = path;
                return FREE;
            }
            self.scratch = path;
        }
        if Self::green(net, lane, frame) && self.room(next) { FREE } else { len }
    }

    pub fn hash(&self, h: &mut rwgpuengine_core::hash::Hasher64) {
        for (lane, q) in self.lanes.iter().enumerate() {
            for &id in q {
                let c = &self.cars[id as usize];
                h.u32(lane as u32).u32(c.who).i64(c.s).i64(c.v).u32(c.at).u32(c.route.len() as u32);
            }
        }
        let s = self.stats;
        h.u64(s.arrived).u64(s.turns).u64(s.rerouted).u64(s.stranded).u64(s.held_at_entry);
    }
}
