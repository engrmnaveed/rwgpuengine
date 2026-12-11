//! Lots that grow by rule, coverage by road distance, demand, a budget, and citizens who commute.

use rwgpuengine_core::hash::Hasher64;
use rwgpuengine_core::rng::Rng;

use crate::net::{CELL_UM, Net};
use crate::route::Router;
use crate::traffic::{STEPS_PER_S, Traffic};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    None,
    Homes,
    Shops,
    Works,
    Park,
}

/// People living in a lot of homes at each level, and jobs in a shop or a works.
const HOMES: [i64; 4] = [0, 3, 8, 15];
const SHOP_JOBS: [i64; 4] = [0, 4, 8, 14];
const WORK_JOBS: [i64; 4] = [0, 8, 16, 24];
/// A park raises the land value of every crossing within this much road.
pub const PARK_REACH: i64 = 600 * 1_000_000;
/// Lots each step looks at, in turn: a lot is looked at again after lots / LOOKS steps.
pub const LOOKS: usize = 64;

#[derive(Clone, Debug)]
pub struct Lot {
    pub edge: u32,
    /// The crossing a trip from this lot starts at.
    pub node: u32,
    pub zone: Zone,
    pub level: u8,
    idle: u8,
    /// Looks since it last changed: a lot rises a level only after four looks at its level.
    age: u8,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub residents: i64,
    pub shop_jobs: i64,
    pub work_jobs: i64,
    pub parks: i64,
    pub roads: i64,
}

pub struct City {
    pub lots: Vec<Lot>,
    pub counts: Counts,
    pub land: Vec<i64>,
    pub comp: Vec<u32>,
    pub outside: u32,
    pub money: i64,
    cursor: usize,
    queue: Vec<u32>,
    ball: Vec<(u32, i64)>,
    /// Lots that changed in the last step: what the picture rebuilds.
    pub changed: usize,
    pub changed_total: u64,
}

impl City {
    /// Lots along every road, both sides, two cells wide; the zone painted per road segment.
    pub fn new(net: &Net, seed: u64) -> City {
        let mut lots = Vec::new();
        let mut rng = Rng::new(seed);
        for (e, edge) in net.edges.iter().enumerate() {
            let cells = edge.len / CELL_UM;
            let per_side = ((cells - 1) / 2).max(0);
            let roll = rng.below(100);
            let zone = match roll {
                0..55 => Zone::Homes,
                55..70 => Zone::Shops,
                70..90 => Zone::Works,
                90..93 => Zone::Park,
                _ => Zone::None,
            };
            for side in 0..2 {
                for k in 0..per_side {
                    let node = if k * 2 < per_side { edge.a } else { edge.b };
                    // A park is one lot of its segment; the segment's other lots stay unzoned.
                    let zone = if zone == Zone::Park && (side, k) != (0, 0) { Zone::None } else { zone };
                    lots.push(Lot { edge: e as u32, node, zone, level: 0, idle: 0, age: 0 });
                }
            }
        }
        let mut city = City {
            lots,
            counts: Counts { roads: net.edges.iter().filter(|e| e.alive).count() as i64, ..Counts::default() },
            land: vec![0; net.nodes.len()],
            comp: Vec::new(),
            outside: 0,
            money: 20_000,
            cursor: 0,
            queue: Vec::new(),
            ball: Vec::new(),
            changed: 0,
            changed_total: 0,
        };
        city.reconnect(net);
        city
    }

    /// After an edit: which crossings still reach the edge of the map (node 0, where the highway
    /// comes in).
    pub fn reconnect(&mut self, net: &Net) {
        let mut q = std::mem::take(&mut self.queue);
        net.components(&mut self.comp, &mut q);
        self.queue = q;
        self.outside = self.comp[0];
    }

    fn connected(&self, net: &Net, lot: &Lot) -> bool {
        net.edges[lot.edge as usize].alive && self.comp[lot.node as usize] == self.outside
    }

    /// Homes wanted, shops wanted, works wanted: from the counts alone, so it costs nothing per lot.
    pub fn demand(&self) -> [i64; 3] {
        let c = &self.counts;
        // Half the residents work; a shop job for every fifth resident, a works job for 2 in 5. Jobs
        // stay ahead of workers, so homes are always wanted while there is land: the city grows until
        // its lots run out or their land value holds them back.
        let workers = c.residents / 2;
        let jobs = c.shop_jobs + c.work_jobs;
        [jobs + 300 - workers, c.residents / 5 + 20 - c.shop_jobs, c.residents * 2 / 5 + 40 - c.work_jobs]
    }

    fn add(&mut self, zone: Zone, level: u8, sign: i64) {
        let l = level as usize;
        match zone {
            Zone::Homes => self.counts.residents += sign * HOMES[l],
            Zone::Shops => self.counts.shop_jobs += sign * SHOP_JOBS[l],
            Zone::Works => self.counts.work_jobs += sign * WORK_JOBS[l],
            Zone::Park => self.counts.parks += sign,
            Zone::None => {}
        }
    }

    /// A park opens or closes: add or take away its land value over the crossings it reaches.
    pub fn cover(&mut self, net: &Net, router: &mut Router, node: u32, sign: i64) {
        let mut ball = std::mem::take(&mut self.ball);
        router.ball(net, &[node], PARK_REACH, &mut ball);
        for &(n, d) in &ball {
            self.land[n as usize] += sign * (PARK_REACH - d) * 40 / PARK_REACH;
        }
        self.ball = ball;
    }

    /// Land value made again from every open park: what an edit to the roads costs if nothing is
    /// kept incrementally.
    pub fn recover_all(&mut self, net: &Net, router: &mut Router) {
        self.land.iter_mut().for_each(|v| *v = 0);
        let parks: Vec<u32> =
            self.lots.iter().filter(|l| l.zone == Zone::Park && l.level > 0).map(|l| l.node).collect();
        for p in parks {
            self.cover(net, router, p, 1);
        }
    }

    /// One step: look at the next lots in turn and let each grow, rise, or empty.
    pub fn grow(&mut self, net: &Net, router: &mut Router) {
        self.changed = 0;
        let n = self.lots.len();
        if n == 0 {
            return;
        }
        let demand = self.demand();
        let mut demand = demand;
        for _ in 0..LOOKS.min(n) {
            let i = self.cursor;
            self.cursor = (self.cursor + 1) % n;
            let lot = self.lots[i].clone();
            let connected = self.connected(net, &lot);
            let zi = match lot.zone {
                Zone::Homes => 0,
                Zone::Shops => 1,
                Zone::Works => 2,
                Zone::Park => {
                    if connected && lot.level == 0 {
                        self.lots[i].level = 1;
                        self.add(Zone::Park, 1, 1);
                        self.cover(net, router, lot.node, 1);
                        self.changed += 1;
                    } else if !connected && lot.level == 1 {
                        self.lots[i].level = 0;
                        self.add(Zone::Park, 1, -1);
                        self.cover(net, router, lot.node, -1);
                        self.changed += 1;
                    }
                    continue;
                }
                Zone::None => continue,
            };
            if !connected {
                if lot.level > 0 {
                    self.lots[i].idle += 1;
                    if self.lots[i].idle >= 3 {
                        self.add(lot.zone, lot.level, -1);
                        self.lots[i].level = 0;
                        self.lots[i].idle = 0;
                        self.changed += 1;
                    }
                }
                continue;
            }
            self.lots[i].idle = 0;
            self.lots[i].age = lot.age.saturating_add(1);
            let rise = lot.level > 0
                && lot.level < 3
                && lot.age >= 4
                && self.land[lot.node as usize] >= 12 * i64::from(lot.level);
            if demand[zi] > 0 && (lot.level == 0 || rise) {
                self.add(lot.zone, lot.level, -1);
                self.lots[i].level += 1;
                self.lots[i].age = 0;
                self.add(lot.zone, lot.level + 1, 1);
                demand = self.demand();
                self.changed += 1;
            }
        }
        self.changed_total += self.changed as u64;
    }

    /// Taxes in, upkeep out, once a game day.
    pub fn pay_day(&mut self) {
        let c = &self.counts;
        self.money += c.residents * 2 + (c.shop_jobs + c.work_jobs) * 3 - c.roads * 4 - c.parks * 40;
    }

    pub fn hash(&self, h: &mut Hasher64) {
        for l in &self.lots {
            h.u8(l.level).u8(l.idle).u8(l.age);
        }
        for v in &self.land {
            h.i64(*v);
        }
        let c = &self.counts;
        h.i64(c.residents).i64(c.shop_jobs).i64(c.work_jobs).i64(c.parks).i64(c.roads).i64(self.money);
    }
}

/// What a citizen is doing this morning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Home,
    Asking,
    Driving,
    /// On foot or by a way the simulation does not draw (over the cap of cars): arrives at a frame.
    Away(u64),
    AtWork,
}

#[derive(Clone, Copy, Debug)]
pub struct Citizen {
    pub home: u32,
    pub work: u32,
    pub leaves: u64,
    pub doing: Doing,
}

/// The citizens of a city on a morning: each leaves home at their time, asks for a route, and drives
/// (or walks a short way, or goes by a way not drawn when the cars are at their cap).
pub struct Morning {
    pub people: Vec<Citizen>,
    by_frame: Vec<Vec<u32>>,
    asking: std::collections::VecDeque<u32>,
    /// Routed, waiting for room on the first lane: the route is kept, not asked for again.
    entering: std::collections::VecDeque<(u32, Vec<u32>)>,
    pub most_entering: usize,
    away: std::collections::BTreeMap<u64, Vec<u32>>,
    pub cap: usize,
    pub paths_per_step: usize,
    pub drove: u64,
    pub walked: u64,
    pub other: u64,
    pub no_way: u64,
    pub most_asking: usize,
    path: Vec<u32>,
}

/// Up to 800 m of road, a citizen walks.
const WALK: i64 = 800 * 1_000_000;

impl Morning {
    pub fn new(net: &Net, city: &City, n: usize, cap: usize, window: u64, seed: u64) -> Morning {
        let mut rng = Rng::new(seed);
        let homes: Vec<u32> = city.lots.iter().filter(|l| l.zone == Zone::Homes).map(|l| l.node).collect();
        let jobs: Vec<u32> =
            city.lots.iter().filter(|l| matches!(l.zone, Zone::Shops | Zone::Works)).map(|l| l.node).collect();
        let mut people = Vec::with_capacity(n);
        let mut by_frame = vec![Vec::new(); window as usize];
        for i in 0..n {
            let home = homes[i % homes.len()];
            let mut work = jobs[rng.below(jobs.len() as u32) as usize];
            // Who works on the part of the map cut off from home stays home in this sketch.
            if city.comp[home as usize] != city.comp[work as usize] {
                work = home;
            }
            let leaves = u64::from(rng.below(window as u32));
            by_frame[leaves as usize].push(i as u32);
            people.push(Citizen { home, work, leaves, doing: Doing::Home });
        }
        let _ = net;
        Morning {
            people,
            by_frame,
            asking: Default::default(),
            entering: Default::default(),
            most_entering: 0,
            away: Default::default(),
            cap,
            paths_per_step: 64,
            drove: 0,
            walked: 0,
            other: 0,
            no_way: 0,
            most_asking: 0,
            path: Vec::new(),
        }
    }

    /// One step of the morning: who leaves now asks; routes are found for at most
    /// `paths_per_step` of those asking; cars move; who arrives is at work.
    pub fn step(&mut self, net: &Net, router: &mut Router, traffic: &mut Traffic, frame: u64) {
        if let Some(list) = self.by_frame.get(frame as usize) {
            for &p in list {
                self.people[p as usize].doing = Doing::Asking;
                self.asking.push_back(p);
            }
        }
        self.most_asking = self.most_asking.max(self.asking.len());
        let mut left = self.entering.len();
        while left > 0 {
            left -= 1;
            let (p, route) = self.entering.pop_front().unwrap();
            if traffic.spawn(&route, p) {
                self.people[p as usize].doing = Doing::Driving;
                self.drove += 1;
            } else {
                self.entering.push_back((p, route));
            }
        }
        self.most_entering = self.most_entering.max(self.entering.len());
        let mut paths = 0;
        while paths < self.paths_per_step {
            let Some(p) = self.asking.pop_front() else { break };
            let c = self.people[p as usize];
            let far = net.manhattan_um(c.home, c.work);
            if far <= WALK {
                let at = frame + (far / 1_400_000 * STEPS_PER_S as i64) as u64;
                self.away.entry(at).or_default().push(p);
                self.people[p as usize].doing = Doing::Away(at);
                self.walked += 1;
                continue;
            }
            if traffic.active >= self.cap {
                let at = frame + (far / 8_000_000 * STEPS_PER_S as i64) as u64;
                self.away.entry(at).or_default().push(p);
                self.people[p as usize].doing = Doing::Away(at);
                self.other += 1;
                continue;
            }
            paths += 1;
            if !router.path(net, c.home, c.work, &mut self.path) || self.path.is_empty() {
                self.people[p as usize].doing = Doing::AtWork;
                self.no_way += 1;
                continue;
            }
            if traffic.spawn(&self.path, p) {
                self.people[p as usize].doing = Doing::Driving;
                self.drove += 1;
            } else {
                self.entering.push_back((p, self.path.clone()));
            }
        }
        traffic.step(net, router, frame);
        for &(who, _) in &traffic.arrivals {
            self.people[who as usize].doing = Doing::AtWork;
        }
        if let Some(list) = self.away.remove(&frame) {
            for p in list {
                self.people[p as usize].doing = Doing::AtWork;
            }
        }
    }

    pub fn at_work(&self) -> usize {
        self.people.iter().filter(|c| c.doing == Doing::AtWork).count()
    }

    pub fn hash(&self, h: &mut Hasher64) {
        for c in &self.people {
            let d = match c.doing {
                Doing::Home => 0,
                Doing::Asking => 1,
                Doing::Driving => 2,
                Doing::Away(f) => 3 + f,
                Doing::AtWork => 1 << 40,
            };
            h.u64(d);
        }
        h.u64(self.drove).u64(self.walked).u64(self.other).u64(self.no_way);
    }
}
