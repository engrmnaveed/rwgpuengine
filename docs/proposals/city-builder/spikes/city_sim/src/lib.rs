//! Study spike for the city-builder proposal (not engine code). See ../README.md.
//!
//! Integer-only and allocation-light, so the same state hash comes out on every target. Timing is
//! the caller's (main.rs natively, hashes.mjs under Node): nothing here reads a clock.

pub mod city;
pub mod net;
pub mod route;
pub mod traffic;

use std::collections::VecDeque;

use rwgpuengine_core::hash::Hasher64;
use rwgpuengine_core::rng::Rng;

use city::{City, Morning};
use net::{Cells, Net};
use route::Router;
use traffic::Traffic;

pub const SEED: u64 = 0x00c1_7ab1;

/// A network drawn on `blocks` x `blocks` blocks, and its graph.
pub fn network(blocks: i32) -> (Cells, Net) {
    let cells = Cells::drawn(blocks, SEED ^ blocks as u64);
    let net = Net::from_cells(&cells);
    (cells, net)
}

/// Cars that drive from crossing to crossing for ever: on arriving, each asks for a new place.
pub struct Flow {
    pub net: Net,
    pub cells: Cells,
    pub router: Router,
    pub traffic: Traffic,
    pub rng: Rng,
    pub frame: u64,
    pub comp: Vec<u32>,
    queue: Vec<u32>,
    path: Vec<u32>,
    waiting: VecDeque<(u32, Vec<u32>)>,
    pub asked: u64,
    pub most_waiting: usize,
}

impl Flow {
    pub fn new(blocks: i32, cars: u32) -> Flow {
        let (cells, net) = network(blocks);
        let mut comp = Vec::new();
        let mut queue = Vec::new();
        net.components(&mut comp, &mut queue);
        let mut f = Flow {
            router: Router::new(&net),
            traffic: Traffic::new(&net),
            net,
            cells,
            rng: Rng::new(SEED ^ 0xf10e),
            frame: 0,
            comp,
            queue,
            path: Vec::new(),
            waiting: VecDeque::new(),
            asked: 0,
            most_waiting: 0,
        };
        for who in 0..cars {
            let from = f.rng.below(f.net.nodes.len() as u32);
            f.ask(who, from);
        }
        f
    }

    /// A new trip for `who` from crossing `from` to a crossing it can reach.
    fn ask(&mut self, who: u32, from: u32) {
        let n = self.net.nodes.len() as u32;
        for _ in 0..16 {
            let to = self.rng.below(n);
            if to == from || self.comp[to as usize] != self.comp[from as usize] {
                continue;
            }
            self.asked += 1;
            if self.router.path(&self.net, from, to, &mut self.path) && !self.path.is_empty() {
                let route = self.path.clone();
                if !self.traffic.spawn(&route, who) {
                    self.waiting.push_back((who, route));
                }
                return;
            }
        }
    }

    pub fn step(&mut self) {
        let mut left = self.waiting.len();
        while left > 0 {
            left -= 1;
            let (who, route) = self.waiting.pop_front().unwrap();
            if !route.iter().all(|&l| self.net.lane_alive(l)) {
                let from = self.net.lane_start(route[0]);
                self.ask(who, from);
            } else if !self.traffic.spawn(&route, who) {
                self.waiting.push_back((who, route));
            }
        }
        self.most_waiting = self.most_waiting.max(self.waiting.len());
        self.traffic.step(&self.net, &mut self.router, self.frame);
        let arrivals = std::mem::take(&mut self.traffic.arrivals);
        for &(who, at) in &arrivals {
            self.ask(who, at);
        }
        self.traffic.arrivals = arrivals;
        self.frame += 1;
    }

    /// The road segment that the most cars still mean to drive on.
    pub fn busiest_edge(&self) -> u32 {
        let mut count = vec![0u32; self.net.edges.len()];
        for c in &self.traffic.cars {
            if c.alive {
                for &l in &c.route[c.at as usize..] {
                    count[(l / 2) as usize] += 1;
                }
            }
        }
        let mut best = 0;
        for (e, &n) in count.iter().enumerate() {
            if n > count[best] {
                best = e;
            }
        }
        best as u32
    }

    /// The player removes road segment `e`: its cars are taken off and ask again from where they
    /// were; every other car finds out at its next crossing. Returns how many were on it.
    pub fn remove(&mut self, e: u32) -> usize {
        self.net.remove(e);
        let mut out = Vec::new();
        self.traffic.clear_edge(&self.net, e, &mut out);
        self.net.components(&mut self.comp, &mut self.queue);
        for &(who, from) in &out {
            self.ask(who, from);
        }
        out.len()
    }

    pub fn hash(&self) -> u64 {
        let mut h = Hasher64::new();
        self.traffic.hash(&mut h);
        h.u64(self.asked).u64(self.frame);
        h.finish()
    }
}

/// A city that grows from nothing: lots looked at in turn, a pay day every game day.
pub struct Growth {
    pub net: Net,
    pub router: Router,
    pub city: City,
    pub frame: u64,
}

/// A game day, in steps: 24 game hours of 40 s.
pub const DAY: u64 = 24 * 40 * 60;

impl Growth {
    pub fn new(blocks: i32) -> Growth {
        let (_, net) = network(blocks);
        let city = City::new(&net, SEED ^ 0x10f5);
        Growth { router: Router::new(&net), city, net, frame: 0 }
    }

    pub fn step(&mut self) {
        self.city.grow(&self.net, &mut self.router);
        if self.frame % DAY == DAY - 1 {
            self.city.pay_day();
        }
        self.frame += 1;
    }

    pub fn hash(&self) -> u64 {
        let mut h = Hasher64::new();
        self.city.hash(&mut h);
        h.u64(self.frame);
        h.finish()
    }
}

/// A morning of commuters on a grown city.
pub struct Commute {
    pub g: Growth,
    pub traffic: Traffic,
    pub morning: Morning,
    pub frame: u64,
}

impl Commute {
    pub fn new(blocks: i32, citizens: usize, cap: usize, window: u64) -> Commute {
        let mut g = Growth::new(blocks);
        // Grow it whole first: every lot looked at enough times.
        let passes = (g.city.lots.len() / city::LOOKS + 1) * 4;
        for _ in 0..passes {
            g.step();
        }
        let traffic = Traffic::new(&g.net);
        let morning = Morning::new(&g.net, &g.city, citizens, cap, window, SEED ^ 0x3017);
        Commute { g, traffic, morning, frame: 0 }
    }

    pub fn step(&mut self) {
        self.morning.step(&self.g.net, &mut self.g.router, &mut self.traffic, self.frame);
        self.g.step();
        self.frame += 1;
    }

    pub fn hash(&self) -> u64 {
        let mut h = Hasher64::new();
        self.traffic.hash(&mut h);
        self.morning.hash(&mut h);
        self.g.city.hash(&mut h);
        h.finish()
    }
}

// ---- for the wasm build (no imports): the same hashes, for hashes.mjs ----

#[unsafe(no_mangle)]
pub extern "C" fn flow_hash(blocks: i32, cars: u32, steps: u32) -> u64 {
    let mut f = Flow::new(blocks, cars);
    for _ in 0..steps {
        f.step();
    }
    f.hash()
}

#[unsafe(no_mangle)]
pub extern "C" fn edit_hash(blocks: i32, cars: u32, steps: u32) -> u64 {
    let mut f = Flow::new(blocks, cars);
    for _ in 0..steps / 2 {
        f.step();
    }
    let e = f.busiest_edge();
    f.remove(e);
    for _ in 0..steps / 2 {
        f.step();
    }
    f.hash()
}

#[unsafe(no_mangle)]
pub extern "C" fn growth_hash(blocks: i32, steps: u32) -> u64 {
    let mut g = Growth::new(blocks);
    for _ in 0..steps {
        g.step();
    }
    g.hash()
}

#[unsafe(no_mangle)]
pub extern "C" fn commute_hash(blocks: i32, citizens: u32, cap: u32, steps: u32) -> u64 {
    let mut c = Commute::new(blocks, citizens as usize, cap as usize, 3_600);
    for _ in 0..steps {
        c.step();
    }
    c.hash()
}
