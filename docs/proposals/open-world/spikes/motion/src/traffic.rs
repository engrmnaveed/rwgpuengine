//! Traffic and people on the streets, as a simulation on the road network and not as physics:
//! a car is a lane, a distance along it and a speed. Whole numbers only (fixed point).
//!
//! No rule looks at every car: a car asks its lane who is ahead, and a lane's end asks its
//! crossing whose turn it is.
use ow_shared::district::Plan;
use ow_shared::real::{Fx, Real};
use rwgpuengine_core::hash::Hasher64;
use rwgpuengine_core::rng::Rng;
use std::collections::VecDeque;

pub struct Lane {
    pub to: u32,
    pub len: Fx,
    /// Along x (east or west) or along y.
    pub along_x: bool,
    /// The lane that comes back the other way.
    pub back: u32,
    /// Cars on it, the one in front first.
    pub cars: VecDeque<u32>,
}

#[derive(Clone, Copy)]
pub struct Mover {
    pub lane: u32,
    pub s: Fx,
    pub v: Fx,
    /// The lane it will take at the crossing, once it has chosen.
    pub next: u32,
}

pub struct Traffic {
    pub frame: u64,
    pub rng: Rng,
    pub lanes: Vec<Lane>,
    /// Per crossing: the lanes that leave it.
    pub out: Vec<Vec<u32>>,
    pub cars: Vec<Mover>,
    pub people: Vec<Mover>,
    /// How many times a car has gone through a crossing.
    pub crossed: u64,
}

const NONE: u32 = u32::MAX;
const CAR_LEN: i32 = 4_800;
const GREEN_FRAMES: u64 = 1_200;

impl Traffic {
    pub fn new(plan: &Plan, cars: u32, people: u32, seed: u64) -> Traffic {
        let (nx, ny) = (plan.blocks[0] + 1, plan.blocks[1] + 1);
        let [px, py] = plan.pitch();
        let node = |i: u32, j: u32| j * nx + i;
        let mut lanes: Vec<Lane> = Vec::new();
        let mut out = vec![Vec::new(); (nx * ny) as usize];
        let mut street = |a: u32, b: u32, len: f32, along_x: bool, lanes: &mut Vec<Lane>| {
            let id = lanes.len() as u32;
            let len = Fx::milli((len * 1000.0) as i32);
            lanes.push(Lane { to: b, len, along_x, back: id + 1, cars: VecDeque::new() });
            lanes.push(Lane { to: a, len, along_x, back: id, cars: VecDeque::new() });
            out[a as usize].push(id);
            out[b as usize].push(id + 1);
        };
        for j in 0..ny {
            for i in 0..nx {
                if i + 1 < nx {
                    street(node(i, j), node(i + 1, j), px, true, &mut lanes);
                }
                if j + 1 < ny {
                    street(node(i, j), node(i, j + 1), py, false, &mut lanes);
                }
            }
        }
        let n = lanes.len() as u32;
        let mut t = Traffic { frame: 0, rng: Rng::new(seed), lanes, out, cars: Vec::new(), people: Vec::new(), crossed: 0 };
        // Cars spread over the lanes, each lane's from its front backward, a car every 8 m at most.
        let mut per = vec![0u32; n as usize];
        for k in 0..cars {
            let mut lane = (k.wrapping_mul(7919)) % n;
            while (per[lane as usize] + 1) as i64 * 8 * 65536 > t.lanes[lane as usize].len.0 as i64 {
                lane = (lane + 1) % n;
            }
            per[lane as usize] += 1;
            let s = t.lanes[lane as usize].len - Fx::int(8 * per[lane as usize] as i32 - 4);
            t.lanes[lane as usize].cars.push_back(k);
            t.cars.push(Mover { lane, s, v: Fx::int(6), next: NONE });
        }
        for k in 0..people {
            let lane = (k.wrapping_mul(104_729)) % n;
            let s = Fx(((t.rng.next_u32() as u64 * t.lanes[lane as usize].len.0 as u64) >> 32) as i32);
            t.people.push(Mover { lane, s, v: Fx::milli(1_000 + t.rng.below(700) as i32), next: NONE });
        }
        t
    }

    /// Whose turn it is at a crossing: lanes along x, or lanes along y.
    fn green(&self, crossing: u32, along_x: bool) -> bool {
        (((self.frame + crossing as u64 * 397) / GREEN_FRAMES) % 2 == 0) == along_x
    }

    fn choose(&mut self, lane: u32, may_turn_back: bool) -> u32 {
        let l = &self.lanes[lane as usize];
        let outs = &self.out[l.to as usize];
        let ways: u32 = outs.iter().filter(|&&o| may_turn_back || o != l.back || outs.len() == 1).count() as u32;
        let pick = self.rng.below(ways.max(1));
        let l = &self.lanes[lane as usize];
        self.out[l.to as usize].iter().copied().filter(|&o| may_turn_back || o != l.back || self.out[l.to as usize].len() == 1).nth(pick as usize).unwrap_or(l.back)
    }

    pub fn step(&mut self) {
        let dt = Fx::ONE / Fx::int(60);
        let (v0, acc, brake, keep) = (Fx::int(12), Fx::int(2), Fx::int(6), Fx::int(2));
        let mut moves: Vec<(u32, u32)> = Vec::new();
        for li in 0..self.lanes.len() as u32 {
            let mut ahead: Option<Fx> = None;
            for k in 0..self.lanes[li as usize].cars.len() {
                let id = self.lanes[li as usize].cars[k];
                let mut c = self.cars[id as usize];
                let len = self.lanes[li as usize].len;
                let gap = match ahead {
                    Some(s) => s - c.s - Fx::milli(CAR_LEN),
                    None => {
                        if c.next == NONE && len - c.s < Fx::int(30) {
                            c.next = self.choose(li, false);
                        }
                        let l = &self.lanes[li as usize];
                        let free = c.next != NONE && self.green(l.to, l.along_x) && self.lanes[c.next as usize].cars.back().is_none_or(|&b| self.cars[b as usize].s > Fx::int(7));
                        if free { Fx::int(200) } else { len - c.s }
                    }
                };
                // The speed from which the car can still stop in the room it has.
                let safe = (Fx::int(2) * Fx::int(3) * (gap - keep).max(Fx(0))).sqrt();
                let want = v0.min(safe);
                c.v = (c.v + (want - c.v).clamp(-(brake * dt), acc * dt)).max(Fx(0));
                c.s = c.s + c.v * dt;
                if let Some(s) = ahead {
                    // Never into the car in front.
                    c.s = c.s.min(s - Fx::milli(CAR_LEN));
                }
                if c.s >= len {
                    if ahead.is_none() && c.next != NONE {
                        moves.push((id, c.next));
                    }
                    c.s = len;
                }
                ahead = Some(c.s);
                self.cars[id as usize] = c;
            }
        }
        for (id, next) in moves {
            let c = self.cars[id as usize];
            let l = &self.lanes[c.lane as usize];
            let room = self.lanes[next as usize].cars.back().is_none_or(|&b| self.cars[b as usize].s > Fx::int(7));
            if self.green(l.to, l.along_x) && room && self.lanes[c.lane as usize].cars.front() == Some(&id) {
                self.lanes[c.lane as usize].cars.pop_front();
                self.lanes[next as usize].cars.push_back(id);
                self.cars[id as usize] = Mover { lane: next, s: Fx(0), v: c.v, next: NONE };
                self.crossed += 1;
            } else {
                self.cars[id as usize].v = Fx(0);
            }
        }
        for k in 0..self.people.len() {
            let mut p = self.people[k];
            let len = self.lanes[p.lane as usize].len;
            p.s = p.s + p.v * dt;
            if p.s >= len {
                if p.next == NONE {
                    p.next = self.choose(p.lane, true);
                }
                let l = &self.lanes[p.lane as usize];
                // Turning back needs no crossing; anything else waits for the lane's own turn.
                if p.next == l.back || self.green(l.to, l.along_x) {
                    p = Mover { lane: p.next, s: Fx(0), v: p.v, next: NONE };
                } else {
                    p.s = len;
                }
            }
            self.people[k] = p;
        }
        self.frame += 1;
    }

    pub fn hash(&self) -> u64 {
        let mut h = Hasher64::new();
        h.u64(self.frame);
        for m in self.cars.iter().chain(&self.people) {
            h.u32(m.lane).u64(m.s.bits()).u64(m.v.bits());
        }
        h.finish()
    }
}

pub fn run(bx: u32, by: u32, cars: u32, people: u32, steps: u32) -> (u64, u64) {
    let mut t = Traffic::new(&Plan::city([bx, by]), cars, people, 20_261_130);
    for _ in 0..steps {
        t.step();
    }
    (t.hash(), t.crossed)
}
