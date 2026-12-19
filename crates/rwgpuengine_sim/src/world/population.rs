//! City residents and freight (ADR 0049). Each worker has one departure or
//! one journey outstanding. Only due departures, waiting trips and arrivals
//! are visited during play. A lot edit touches its own occupants.
use super::{
    World,
    city_traffic::TripStart,
    routes::{CityRoute, RouteOutcome},
};
use crate::{EventKind, Step};
use rwgpuengine_core::{
    hash::Hasher64,
    json::Json,
    limits::{CITY_CITIZENS, CITY_PREMISES, CITY_TRAFFIC_SUBSTEPS, Limit},
    rng::Rng,
};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

/// Purpose of an occupied lot. A park has no residents or jobs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopulationUse {
    Homes,
    Shops,
    Works,
}

/// Counts for a city's props. Walking, driving and timed count commuters
/// currently in transit. Walked, drove and deliveries are cumulative.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PopulationStats {
    pub residents: u32,
    pub workers: u32,
    pub jobs: u32,
    pub shop_jobs: u32,
    pub works_jobs: u32,
    pub employed: u32,
    pub at_work: u32,
    pub waiting: u32,
    pub walking: u32,
    pub driving: u32,
    pub timed: u32,
    pub trucks: u32,
    pub deliveries: u32,
    pub walked: u32,
    pub drove: u32,
    pub timed_starts: u32,
}

#[derive(Clone, Debug)]
struct Site {
    use_: PopulationUse,
    road: [i32; 2],
    capacity: u32,
    people: BTreeSet<u32>,
    // Shops remember when they were built or last supplied. Works remember
    // when the next load will be ready. One load at a time at either end.
    time: u64,
    freight: Option<u32>,
}

#[derive(Clone, Debug)]
struct Citizen {
    home: u32,
    worker: bool,
    job: Option<u32>,
    offset: u64,
    at_work: bool,
    next: u64,
    trip: Option<u32>,
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    Waiting(u64),
    Walking(u64),
    Driving,
    Timed,
}

#[derive(Clone, Copy, Debug)]
struct Trip {
    person: Option<u32>,
    from: u32,
    to: u32,
    mode: Mode,
}

const DAY: u64 = 1440;
const LOAD_MINUTES: u64 = 360;
const WALK_METRES: f64 = 800.0;
const WALK_SPEED: f64 = 1.5;

/// Setting a multiplier starts a separate traffic clock. At the default
/// multiplier the world frame is already that clock.
#[derive(Clone, Debug, Default)]
pub struct Population {
    clock: Option<(u64, u32)>,
    minute: u64,
    share: Option<u32>,
    sites: BTreeMap<u32, Site>,
    citizens: Vec<Option<Citizen>>,
    free: Vec<u32>,
    vacant: BTreeSet<u32>,
    seeking: BTreeSet<u32>,
    departures: BTreeSet<(u64, u32)>,
    shops: BTreeSet<(u64, u32)>,
    works: BTreeSet<(u64, u32)>,
    walks: BTreeMap<(u64, u32), Walk>,
    // A ticket identifies a particular journey even if the citizen moves
    // out and another person takes the same slot before the car arrives.
    next_ticket: u32,
    order: u64,
    trips: BTreeMap<u32, Trip>,
    queue: BTreeMap<u64, (u32, Option<CityRoute>)>,
    stats: PopulationStats,
}

/// Read-only sample of one walk, in metres on the road centreline.
/// The renderer offsets it to the pavement.
#[derive(Clone, Copy, Debug)]
pub struct Walker {
    pub citizen: u32,
    pub pos: [f64; 2],
    pub dir: u8,
    pub metres: f64,
}

#[derive(Clone, Debug)]
struct Walk {
    citizen: u32,
    start: u64,
    corners: Vec<[i32; 2]>,
    distance: f64,
}

fn metres(a: [i32; 2], b: [i32; 2], cell: f64) -> f64 {
    (f64::from(a[0].abs_diff(b[0])) + f64::from(a[1].abs_diff(b[1]))) * cell
}

impl Walk {
    fn plan(citizen: u32, start: u64, from: [i32; 2], to: [i32; 2], route: &CityRoute, cell: f64) -> Option<Self> {
        if metres(from, to, cell) > WALK_METRES {
            return None;
        }
        // A* snaps frontages to crossings. Trim the first and last runs
        // back to the actual doorways, even on one long straight road.
        let mut corners = vec![from];
        for p in route.keys.iter().map(|k| k.start).chain([route.to_cell, to]) {
            let n = corners.len();
            if corners[n - 1] == p {
                continue;
            }
            if n >= 2
                && (0..2).any(|axis| corners[n - 2][axis] == corners[n - 1][axis] && corners[n - 1][axis] == p[axis])
            {
                corners.pop();
            }
            if corners.last() != Some(&p) {
                corners.push(p);
            }
        }
        let distance = corners.windows(2).map(|ab| metres(ab[0], ab[1], cell)).sum();
        (distance <= WALK_METRES).then_some(Self { citizen, start, corners, distance })
    }

    fn sample(&self, tick: u64, end: u64, cell: f64) -> Option<Walker> {
        let walked = self.distance * tick.saturating_sub(self.start) as f64 / (end - self.start).max(1) as f64;
        let mut remaining = walked;
        for ab in self.corners.windows(2) {
            let len = metres(ab[0], ab[1], cell);
            if remaining <= len {
                let [x, y] = ab[0];
                let [u, v] = ab[1];
                let dir = if u > x {
                    0
                } else if v > y {
                    1
                } else if u < x {
                    2
                } else {
                    3
                };
                let [dx, dy] = crate::ROAD_DIRS[dir];
                let pos =
                    [f64::from(x) * cell + f64::from(dx) * remaining, f64::from(y) * cell + f64::from(dy) * remaining];
                return Some(Walker { citizen: self.citizen, pos, dir: dir as u8, metres: walked });
            }
            remaining -= len;
        }
        None
    }
}

impl World {
    /// Current value of the traffic clock, including pauses and fast forward.
    pub fn city_traffic_tick(&self) -> u64 {
        self.population.clock.map_or(self.frame, |clock| clock.0)
    }
    pub fn city_walkers(&self) -> impl Iterator<Item = Walker> + '_ {
        let tick = self.city_traffic_tick();
        self.population.walks.iter().filter_map(move |(&(end, _), walk)| walk.sample(tick, end, self.cell))
    }
    pub fn population(&self) -> &Population {
        &self.population
    }
}

impl Step<'_> {
    /// Fraction of newly created residents eligible to work, in percent
    /// (default 100). A change leaves existing residents alone.
    pub fn set_worker_share(&mut self, percent: u32) {
        self.world.population.share = Some(percent.min(100));
    }
    /// City traffic ticks per simulation step. Zero pauses travel. Set in AfterInput.
    pub fn set_commute_speed(&mut self, scale: u32) {
        let clock = self.world.population.clock.get_or_insert((self.world.frame, 1));
        clock.1 = scale.min(CITY_TRAFFIC_SUBSTEPS.value as u32);
    }
    /// Update a lot's residents (homes) or available jobs (shops and works).
    /// Zero removes the premises. Keep the same lot id across upgrades.
    pub fn set_premises(&mut self, lot: u32, road: [i32; 2], use_: PopulationUse, capacity: u32) -> bool {
        let w = &mut *self.world;
        if w.work.cut {
            return false;
        }
        if let Some(limit) = w.population.excess(lot, use_, capacity) {
            let msg = format!("lot {lot} exceeds the limit of {} {}", limit.value, limit.name);
            let data = Json::object()
                .with("code", limit.code.unwrap().code)
                .with("lot", lot)
                .with("limit", limit.name)
                .with("max", limit.value);
            w.cut_step(limit, None, None, msg, data);
            return false;
        }
        w.population.resize(lot, road, use_, capacity, &mut w.rng);
        true
    }
    pub fn population(&self) -> &Population {
        self.world.population()
    }

    /// Run after movement once per step. Supply elapsed game minutes,
    /// including whole days. Call even when the displayed minute hasn't changed.
    pub fn advance_population(&mut self, minute: u64) -> PopulationStats {
        let mut p = std::mem::take(&mut self.world.population);
        p.advance(self.world, minute);
        self.world.population = p;
        self.world.population.stats
    }
}

impl Population {
    pub fn stats(&self) -> PopulationStats {
        self.stats
    }
    /// A new shop has two days to receive its first load.
    pub fn shop_supplied(&self, lot: u32, minute: u64) -> bool {
        self.sites.get(&lot).is_some_and(|s| s.use_ == PopulationUse::Shops && minute.saturating_sub(s.time) < 2 * DAY)
    }
    /// Distinguish a freight vehicle by the `who` of its CityCarView.
    pub fn is_truck(&self, who: u32) -> bool {
        self.trips.get(&who).is_some_and(|trip| trip.person.is_none())
    }
    pub(super) fn traffic_steps(&mut self, frame: u64) -> std::ops::Range<u64> {
        if let Some((tick, scale)) = &mut self.clock {
            let start = *tick;
            *tick = tick.saturating_add(u64::from(*scale));
            start..*tick
        } else {
            frame..frame.saturating_add(1)
        }
    }
    fn excess(&self, id: u32, use_: PopulationUse, capacity: u32) -> Option<&'static Limit> {
        if capacity == 0 {
            return None;
        }
        let old = self.sites.get(&id);
        if old.is_none() && self.sites.len() >= CITY_PREMISES.get() {
            return Some(&CITY_PREMISES);
        }
        let home = use_ == PopulationUse::Homes;
        let used = if home { self.stats.residents } else { self.stats.jobs };
        let credit = old.filter(|s| (s.use_ == PopulationUse::Homes) == home).map_or(0, |s| s.capacity);
        (u64::from(used - credit) + u64::from(capacity) > CITY_CITIZENS.value).then_some(&CITY_CITIZENS)
    }

    fn resize(&mut self, id: u32, road: [i32; 2], use_: PopulationUse, capacity: u32, rng: &mut Rng) {
        if self.sites.get(&id).is_some_and(|s| s.use_ != use_ || s.road != road) {
            let old = &self.sites[&id];
            self.resize(id, old.road, old.use_, 0, rng);
        }
        let old = self.sites.get(&id).map_or(0, |s| s.capacity);
        if old == capacity {
            return;
        }
        if old == 0 {
            let time =
                if use_ == PopulationUse::Works { self.minute.saturating_add(LOAD_MINUTES) } else { self.minute };
            self.sites.insert(id, Site { use_, road, capacity: 0, people: BTreeSet::new(), time, freight: None });
            match use_ {
                PopulationUse::Shops => {
                    self.shops.insert((time, id));
                }
                PopulationUse::Works => {
                    self.works.insert((time, id));
                }
                PopulationUse::Homes => {}
            }
        }
        if capacity == 0 {
            if let Some(ticket) = self.sites[&id].freight {
                self.finish(ticket, false);
            }
            let time = self.sites[&id].time;
            self.shops.remove(&(time, id));
            self.works.remove(&(time, id));
        }
        let site = self.sites.get_mut(&id).unwrap();
        site.capacity = capacity;
        let mut displaced = Vec::new();
        while site.people.len() > capacity as usize {
            displaced.push(site.people.pop_last().unwrap());
        }
        for person in displaced {
            self.unassign(person);
            if use_ == PopulationUse::Homes {
                self.seeking.remove(&person);
                let former = self.citizens[person as usize].take().unwrap();
                self.stats.workers -= u32::from(former.worker);
                self.free.push(person);
            }
        }
        if use_ == PopulationUse::Homes {
            self.stats.residents = self.stats.residents - old + capacity;
            for _ in old..capacity {
                let person = self.free.pop().unwrap_or_else(|| {
                    self.citizens.push(None);
                    self.citizens.len() as u32 - 1
                });
                let share = self.share.unwrap_or(100);
                let worker = (person * share) % 100 < share;
                self.citizens[person as usize] = Some(Citizen {
                    home: id,
                    worker,
                    job: None,
                    offset: u64::from(rng.below(120)),
                    at_work: false,
                    next: 0,
                    trip: None,
                });
                self.sites.get_mut(&id).unwrap().people.insert(person);
                if worker {
                    self.stats.workers += 1;
                    self.seeking.insert(person);
                }
            }
        } else {
            let count =
                if use_ == PopulationUse::Shops { &mut self.stats.shop_jobs } else { &mut self.stats.works_jobs };
            *count = *count - old + capacity;
            self.stats.jobs = self.stats.works_jobs + self.stats.shop_jobs;
            self.vacant.remove(&id);
            if self.sites[&id].people.len() < capacity as usize {
                self.vacant.insert(id);
            }
        }
        if capacity == 0 {
            self.sites.remove(&id);
        }
        while let (Some(&worker), Some(&job)) = (self.seeking.first(), self.vacant.first()) {
            self.seeking.remove(&worker);
            let site = self.sites.get_mut(&job).unwrap();
            site.people.insert(worker);
            if site.people.len() == site.capacity as usize {
                self.vacant.remove(&job);
            }
            self.citizens[worker as usize].as_mut().unwrap().job = Some(job);
            self.stats.employed += 1;
            self.schedule(worker);
        }
    }

    fn unassign(&mut self, person: u32) {
        if let Some(ticket) = self.citizens[person as usize].as_ref().unwrap().trip {
            self.finish(ticket, false);
        }
        let c = self.citizens[person as usize].as_mut().unwrap();
        if let Some(job) = c.job.take() {
            self.departures.remove(&(c.next, person));
            self.stats.at_work -= u32::from(c.at_work);
            c.at_work = false;
            self.stats.employed -= 1;
            self.sites.get_mut(&job).unwrap().people.remove(&person);
            self.vacant.insert(job);
            self.seeking.insert(person);
        }
    }

    fn schedule(&mut self, id: u32) {
        let c = self.citizens[id as usize].as_mut().unwrap();
        let leave = if c.at_work { 17 * 60 } else { 7 * 60 };
        let today = self.minute - self.minute % DAY;
        let due = today.saturating_add(leave + c.offset);
        c.next = if due < self.minute { due.saturating_add(DAY) } else { due };
        self.departures.insert((c.next, id));
    }
    fn enqueue(&mut self, person: Option<u32>, from: u32, to: u32) {
        // The upper half of traffic's who space belongs to the population.
        self.next_ticket = self.next_ticket.wrapping_add(1) | (1 << 31);
        let ticket = self.next_ticket;
        if let Some(id) = person {
            self.citizens[id as usize].as_mut().unwrap().trip = Some(ticket);
        } else {
            self.sites.get_mut(&from).unwrap().freight = Some(ticket);
            self.sites.get_mut(&to).unwrap().freight = Some(ticket);
        }
        self.order += 1;
        self.trips.insert(ticket, Trip { person, from, to, mode: Mode::Waiting(self.order) });
        self.queue.insert(self.order, (ticket, None));
        self.stats.waiting += 1;
    }

    fn finish(&mut self, ticket: u32, arrived: bool) {
        let Some(trip) = self.trips.remove(&ticket) else { return };
        match trip.mode {
            Mode::Waiting(order) => {
                self.queue.remove(&order);
                self.stats.waiting -= 1;
            }
            Mode::Walking(at) => {
                self.walks.remove(&(at, ticket));
                self.stats.walking -= 1;
            }
            Mode::Driving | Mode::Timed if trip.person.is_none() => self.stats.trucks -= 1,
            Mode::Driving => self.stats.driving -= 1,
            Mode::Timed => self.stats.timed -= 1,
        }
        if let Some(id) = trip.person {
            let c = self.citizens[id as usize].as_mut().unwrap();
            c.trip = None;
            c.at_work = arrived && c.job == Some(trip.to);
            self.stats.at_work += u32::from(c.at_work);
            self.schedule(id);
        } else {
            let works = self.sites.get_mut(&trip.from).unwrap();
            works.freight = None;
            works.time = self.minute.saturating_add(if arrived { LOAD_MINUTES } else { 60 });
            self.works.insert((works.time, trip.from));
            let shop = self.sites.get_mut(&trip.to).unwrap();
            shop.freight = None;
            if arrived {
                self.stats.deliveries = self.stats.deliveries.saturating_add(1);
                shop.time = self.minute;
            }
            self.shops.insert((shop.time, trip.to));
        }
    }

    pub(super) fn rerouted_timed(&mut self, ticket: u32) {
        if let Some(trip) = self.trips.get_mut(&ticket)
            && matches!(trip.mode, Mode::Driving)
        {
            trip.mode = Mode::Timed;
            if trip.person.is_some() {
                self.stats.driving -= 1;
                self.stats.timed += 1;
            }
        }
    }

    fn arrived(&mut self, w: &mut World, ticket: u32) {
        let Some(&trip) = self.trips.get(&ticket) else { return };
        if matches!(trip.mode, Mode::Timed) && !self.connected(w, trip) {
            self.finish(ticket, false);
            return;
        }
        let signal = match trip.person {
            None => "delivered",
            Some(_) if self.sites[&trip.to].use_ == PopulationUse::Homes => "returned_home",
            _ => "at_work",
        };
        w.log_with(EventKind::Custom, None, None, |_| {
            (
                format!("trip {ticket} {signal} at lot {}", trip.to),
                Json::object().with("signal", signal).with("who", ticket).with("lot", trip.to),
            )
        });
        self.finish(ticket, true);
    }

    fn advance(&mut self, w: &mut World, minute: u64) {
        if matches!(self.clock, Some((_, 0))) {
            return;
        }
        self.minute = minute;
        let tick = self.clock.map_or(w.frame + 1, |c| c.0);
        for index in 0..w.city_traffic.arrivals().len() {
            let ticket = w.city_traffic.arrivals()[index].0;
            self.arrived(w, ticket);
        }
        for &ticket in &w.city_traffic.stranded {
            self.finish(ticket, false);
        }
        while let Some((&(end, ticket), _)) = self.walks.first_key_value() {
            if end > tick {
                break;
            }
            let trip = self.trips[&ticket];
            if self.connected(w, trip) {
                self.arrived(w, ticket);
            } else {
                self.finish(ticket, false);
            }
        }

        // The same per-step budget covers the general route queue, traffic
        // re-routing and new departures. Due residents keep their place.
        let budget = w.route_queue.budget_per_step.saturating_sub(w.route_queue.solved_this_step);
        for _ in 0..budget {
            let (Some(&(ready, works)), Some(&(_, shop))) = (self.works.first(), self.shops.first()) else { break };
            if ready > minute {
                break;
            }
            self.works.pop_first();
            self.shops.pop_first();
            self.enqueue(None, works, shop);
        }
        for _ in 0..budget {
            let Some(&(next, id)) = self.departures.first() else { break };
            if next > minute {
                break;
            }
            self.departures.pop_first();
            let c = self.citizens[id as usize].as_mut().unwrap();
            let (from, to) = if c.at_work { (c.job.unwrap(), c.home) } else { (c.home, c.job.unwrap()) };
            self.stats.at_work -= u32::from(c.at_work);
            c.at_work = false;
            self.enqueue(Some(id), from, to);
        }
        // A cached route waits for the first lane without another A* search.
        // Recheck a bounded number of blocked entries in FIFO order each step.
        let attempts = self.queue.len().min(budget.saturating_mul(2));
        for _ in 0..attempts {
            if w.work.routes_cut || w.work.cut {
                break;
            }
            let (order, (ticket, cached)) = self.queue.pop_first().unwrap();
            let trip = self.trips[&ticket];
            let from = self.sites[&trip.from].road;
            let to = self.sites[&trip.to].road;
            let route = if let Some(r) = cached.filter(|r| r.graph_version == w.network.version) {
                r
            } else {
                if w.route_queue.solved_this_step >= w.route_queue.budget_per_step {
                    self.queue.insert(order, (ticket, None));
                    break;
                }
                w.route_queue.solved_this_step += 1;
                match w.route(from, to) {
                    RouteOutcome::Found(r) => r,
                    RouteOutcome::NoRoute => {
                        self.finish(ticket, false);
                        continue;
                    }
                    RouteOutcome::Cut => {
                        self.queue.insert(order, (ticket, None));
                        break;
                    }
                }
            };

            let mode = if let Some(walk) = trip.person.and_then(|id| Walk::plan(id, tick, from, to, &route, w.cell)) {
                let ticks = (walk.distance / WALK_SPEED / w.step_seconds).ceil() as u64;
                let end = tick.saturating_add(ticks.max(1));
                self.walks.insert((end, ticket), walk);
                self.stats.walked = self.stats.walked.saturating_add(1);
                self.stats.walking += 1;
                Mode::Walking(end)
            } else {
                match w.spawn_city_trip_on_route(&route, ticket) {
                    TripStart::Driving(_) => Mode::Driving,
                    TripStart::Timed => Mode::Timed,
                    TripStart::ArrivedImmediately => {
                        self.arrived(w, ticket);
                        continue;
                    }
                    TripStart::WaitingRoom => {
                        self.order += 1;
                        self.trips.get_mut(&ticket).unwrap().mode = Mode::Waiting(self.order);
                        self.queue.insert(self.order, (ticket, Some(route)));
                        continue;
                    }
                    TripStart::Cut => {
                        self.queue.insert(order, (ticket, Some(route)));
                        break;
                    }
                    TripStart::NoRoute => {
                        self.finish(ticket, false);
                        continue;
                    }
                }
            };
            self.trips.get_mut(&ticket).unwrap().mode = mode;
            self.stats.waiting -= 1;
            if trip.person.is_none() {
                self.stats.trucks += 1;
            } else if matches!(mode, Mode::Driving) {
                self.stats.drove = self.stats.drove.saturating_add(1);
                self.stats.driving += 1;
            } else if matches!(mode, Mode::Timed) {
                self.stats.timed_starts = self.stats.timed_starts.saturating_add(1);
                self.stats.timed += 1;
            }
        }
    }

    fn connected(&self, w: &World, t: Trip) -> bool {
        let node = |lot| w.network.road_node_for_cell(self.sites[&lot].road);
        matches!((node(t.from),node(t.to)),(Some(a),Some(b)) if w.network.connected(a,b))
    }

    pub(super) fn hash_into(&self, h: &mut Hasher64) {
        if self.clock.is_none()
            && self.share.is_none()
            && self.sites.is_empty()
            && self.citizens.is_empty()
            && self.minute == 0
            && self.next_ticket == 0
        {
            return;
        }
        h.u8(0xAC).u64(self.minute).u32(self.share.unwrap_or(100)).u32(self.next_ticket).u64(self.order);
        h.bool(self.clock.is_some());
        if let Some((tick, speed)) = self.clock {
            h.u64(tick).u32(speed);
        }
        let s = self.stats;
        h.u32(s.walked).u32(s.drove).u32(s.timed_starts).u32(s.deliveries);
        h.u64(self.sites.len() as u64);
        for (&lot, site) in &self.sites {
            h.u32(lot)
                .u8(site.use_ as u8)
                .i64(site.road[0].into())
                .i64(site.road[1].into())
                .u32(site.capacity)
                .u64(site.time)
                .u32(site.freight.unwrap_or(0));
        }
        h.u64(self.citizens.len() as u64);
        for entry in &self.citizens {
            h.bool(entry.is_some());
            if let Some(c) = entry {
                h.u32(c.home)
                    .bool(c.worker)
                    .bool(c.job.is_some())
                    .u32(c.job.unwrap_or(0))
                    .u64(c.offset)
                    .bool(c.at_work)
                    .u64(c.next)
                    .u32(c.trip.unwrap_or(0));
            }
        }
        h.u64(self.free.len() as u64);
        for id in &self.free {
            h.u32(*id);
        }
        h.u64(self.trips.len() as u64);
        for (&ticket, trip) in &self.trips {
            h.u32(ticket).u32(trip.from).u32(trip.to).u32(trip.person.unwrap_or(u32::MAX));
            match trip.mode {
                Mode::Waiting(order) => {
                    let r = &self.queue[&order].1;
                    h.u8(0).u64(order).bool(r.is_some());
                    if let Some(route) = r {
                        h.u64(route.graph_version)
                            .f64(route.distance_m)
                            .f64(route.travel_seconds)
                            .u64(route.keys.len() as u64);
                        for k in &route.keys {
                            h.i64(k.start[0].into()).i64(k.start[1].into()).u8(k.dir);
                        }
                    }
                }
                Mode::Walking(t) => {
                    let walk = &self.walks[&(t, ticket)];
                    h.u8(1).u64(t).u64(walk.start).u64(walk.corners.len() as u64);
                    for [x, y] in &walk.corners {
                        h.i64((*x).into()).i64((*y).into());
                    }
                }
                Mode::Driving => {
                    h.u8(2);
                }
                Mode::Timed => {
                    h.u8(3);
                }
            }
        }
    }
}
