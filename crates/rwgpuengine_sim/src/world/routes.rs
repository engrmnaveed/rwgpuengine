//! Deterministic A* routes, per-step route budget + FIFO queue, and Dijkstra
//! reference fields on [`RoadGraph`](super::network::RoadGraph) (ADR 0047).
//!
//! - Whole-number costs (`edge_cost(cells, speed_kmh)` = microseconds per metre)
//!   with ties broken by lower node id -> bit-identical routes on every machine.
//! - Consistent Manhattan heuristic scaled by `edge_cost(1, net.max_speed_kmh)`.
//! - Reusable [`Router`] scratch buffers so warm searches allocate nothing.
//! - Per-step route budget ([`DEFAULT_ROUTES_PER_STEP`] = 16, configurable) and
//!   FIFO queue ([`RouteQueue`]): requests past the budget wait for the next
//!   step without error.
//! - Hard step work limit ([`limits::ROUTE_NODES_PER_STEP`] = 250,000 nodes
//!   expanded per step, `E0310`): past it, remaining searches return
//!   [`RouteOutcome::Cut`] and emit an `error` event.
//! - Checking builds (`World::check_against_scans(true)`) hold A*'s cost to a
//!   full Dijkstra field.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, VecDeque};

use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits::{self, ROUTE_NODES_PER_STEP};

use super::World;
use super::network::{LaneKey, RoadGraph, edge_cost};
use crate::events::EventKind;

/// Default routes solved from the FIFO queue per step (city-builder study 4.3).
pub const DEFAULT_ROUTES_PER_STEP: usize = 16;

/// Handle returned by [`World::request_route`] to claim a queued route once
/// solved via [`World::take_route`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RouteTicket(pub u64);

/// A solved route on a [`RoadGraph`].
#[derive(Clone, Debug, PartialEq)]
pub struct CityRoute {
    /// Start node cell `[x, y]`.
    pub from_cell: [i32; 2],
    /// Goal node cell `[x, y]`.
    pub to_cell: [i32; 2],
    /// Start node id on the graph that produced this route.
    pub from_node: u32,
    /// Goal node id on the graph that produced this route.
    pub to_node: u32,
    /// Ordered directed lane ids from `from_node` to `to_node`.
    pub lanes: Vec<u32>,
    /// Stable [`LaneKey`]s matching `lanes` 1-to-1 (survive graph rebuilds).
    pub keys: Vec<LaneKey>,
    /// Whole-number travel cost (`sum of lane.travel_cost`).
    pub cost: i64,
    /// Total distance in cells.
    pub cells: u32,
    /// Total distance in metres (`cells as f64 * cell_m`, exact `f64`).
    pub distance_m: f64,
    /// Free-flow travel time in seconds (`cost as f64 * cell_m * 1e-6`, exact `f64`).
    pub travel_seconds: f64,
    /// Graph version when solved.
    pub graph_version: u64,
    /// Nodes expanded by A* during this search.
    pub nodes_expanded: usize,
}

/// Outcome of a route query on the city road graph.
#[derive(Clone, Debug, PartialEq)]
pub enum RouteOutcome {
    /// Fastest route found.
    Found(CityRoute),
    /// Endpoint is off the road network, or no connected road path exists.
    NoRoute,
    /// Not searched: this step reached [`limits::ROUTE_NODES_PER_STEP`] (`E0310`).
    Cut,
}

impl RouteOutcome {
    pub fn into_route(self) -> Option<CityRoute> {
        match self {
            RouteOutcome::Found(r) => Some(r),
            _ => None,
        }
    }

    pub fn cost(&self) -> Option<i64> {
        match self {
            RouteOutcome::Found(r) => Some(r.cost),
            _ => None,
        }
    }
}

/// Low-level outcome of [`Router::path_nodes`] / [`Router::cost_nodes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathResult {
    Found { cost: i64, expanded: usize },
    NoRoute { expanded: usize },
    Cut { expanded: usize },
}

/// Reusable A* and Dijkstra scratch buffers (derived, never hashed).
#[derive(Clone, Debug, Default)]
pub struct Router {
    g: Vec<i64>,
    via: Vec<u32>,
    stamp: Vec<u32>,
    closed: Vec<u32>,
    generation: u32,
    heap: BinaryHeap<Reverse<(i64, u32)>>,
    /// Total nodes popped from the priority queue across all searches.
    pub expanded_total: u64,
    /// Total searches executed.
    pub searches_total: u64,
}

impl Router {
    pub fn new() -> Router {
        Router::default()
    }

    /// Pre-size scratch buffers for a graph of `nodes` nodes.
    pub fn reserve_for(&mut self, nodes: usize) {
        if nodes > self.g.len() {
            self.g.resize(nodes, 0);
            self.via.resize(nodes, 0);
            self.stamp.resize(nodes, 0);
            self.closed.resize(nodes, 0);
        }
    }

    fn begin(&mut self, nodes: usize) -> u32 {
        self.reserve_for(nodes);
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.stamp.fill(0);
            self.closed.fill(0);
            self.generation = 1;
        }
        self.heap.clear();
        self.searches_total += 1;
        self.generation
    }

    /// Find the fastest lane path from node `from` to node `to` using A*,
    /// expanding at most `node_budget` nodes. Reuses `out_lanes` (cleared on
    /// entry) so warm searches allocate nothing.
    pub fn path_nodes(
        &mut self,
        net: &RoadGraph,
        from: u32,
        to: u32,
        node_budget: usize,
        out_lanes: &mut Vec<u32>,
    ) -> PathResult {
        out_lanes.clear();
        let res = self.search_nodes(net, from, to, node_budget, true);
        if matches!(res, PathResult::Found { .. }) && from != to {
            let mut at = to;
            while at != from {
                let lid = self.via[at as usize];
                out_lanes.push(lid);
                at = net.lanes[lid as usize].from;
            }
            out_lanes.reverse();
        }
        res
    }

    /// Find only the whole-number travel cost from node `from` to node `to`
    /// using A*, expanding at most `node_budget` nodes, with zero path
    /// reconstruction or allocation.
    pub fn cost_nodes(&mut self, net: &RoadGraph, from: u32, to: u32, node_budget: usize) -> PathResult {
        self.search_nodes(net, from, to, node_budget, false)
    }

    fn search_nodes(&mut self, net: &RoadGraph, from: u32, to: u32, node_budget: usize, track_via: bool) -> PathResult {
        let n_nodes = net.nodes.len();
        if (from as usize) >= n_nodes || (to as usize) >= n_nodes {
            return PathResult::NoRoute { expanded: 0 };
        }
        if from == to {
            return PathResult::Found { cost: 0, expanded: 0 };
        }
        // O(1) connected-component reject before touching the heap.
        if !net.connected(from, to) {
            return PathResult::NoRoute { expanded: 0 };
        }
        if node_budget == 0 {
            return PathResult::Cut { expanded: 0 };
        }

        let gen_ = self.begin(n_nodes);
        let min_cell_cost = edge_cost(1, net.max_speed_kmh);
        let goal = net.nodes[to as usize].cell;
        let h = |u: u32| -> i64 {
            let p = net.nodes[u as usize].cell;
            (i64::from(p[0].abs_diff(goal[0])) + i64::from(p[1].abs_diff(goal[1]))) * min_cell_cost
        };

        self.g[from as usize] = 0;
        self.stamp[from as usize] = gen_;
        self.heap.push(Reverse((h(from), from)));
        let mut expanded = 0usize;

        while let Some(Reverse((_, n))) = self.heap.pop() {
            if self.closed[n as usize] == gen_ {
                continue;
            }
            if expanded >= node_budget {
                return PathResult::Cut { expanded };
            }
            self.closed[n as usize] = gen_;
            expanded += 1;
            self.expanded_total += 1;

            let gn = self.g[n as usize];
            if n == to {
                return PathResult::Found { cost: gn, expanded };
            }
            for &lid in net.nodes[n as usize].out_lanes() {
                let lane = &net.lanes[lid as usize];
                let m = lane.to;
                if self.closed[m as usize] == gen_ {
                    continue;
                }
                let gm = gn + lane.travel_cost;
                if self.stamp[m as usize] != gen_ || gm < self.g[m as usize] {
                    self.stamp[m as usize] = gen_;
                    self.g[m as usize] = gm;
                    if track_via {
                        self.via[m as usize] = lid;
                    }
                    self.heap.push(Reverse((gm + h(m), m)));
                }
            }
        }
        PathResult::NoRoute { expanded }
    }

    /// Build a [`CityRoute`] from node `from` to node `to` using A*.
    pub fn route_nodes(&mut self, net: &RoadGraph, from: u32, to: u32, node_budget: usize) -> (RouteOutcome, usize) {
        let mut lanes = Vec::new();
        match self.path_nodes(net, from, to, node_budget, &mut lanes) {
            PathResult::Found { cost, expanded } => {
                let mut cells = 0u32;
                let mut keys = Vec::with_capacity(lanes.len());
                for &lid in &lanes {
                    let lane = &net.lanes[lid as usize];
                    cells = cells.saturating_add(lane.cells);
                    keys.push(lane.key);
                }
                let distance_m = f64::from(cells) * net.cell_m;
                let travel_seconds = (cost as f64) * net.cell_m * 1e-6;
                let route = CityRoute {
                    from_cell: net.nodes[from as usize].cell,
                    to_cell: net.nodes[to as usize].cell,
                    from_node: from,
                    to_node: to,
                    lanes,
                    keys,
                    cost,
                    cells,
                    distance_m,
                    travel_seconds,
                    graph_version: net.version,
                    nodes_expanded: expanded,
                };
                (RouteOutcome::Found(route), expanded)
            }
            PathResult::NoRoute { expanded } => (RouteOutcome::NoRoute, expanded),
            PathResult::Cut { expanded } => (RouteOutcome::Cut, expanded),
        }
    }

    /// Exact shortest-path cost from every node in `net` to `to` (`i64::MAX` if
    /// unreachable), computed by Dijkstra on the exact same `travel_cost`.
    /// Used as the ground-truth reference in checking builds and tests.
    pub fn dijkstra_field(&mut self, net: &RoadGraph, to: u32, out_dist: &mut Vec<i64>) {
        out_dist.clear();
        let n_nodes = net.nodes.len();
        out_dist.resize(n_nodes, i64::MAX);
        if (to as usize) >= n_nodes {
            return;
        }
        let _ = self.begin(n_nodes);
        out_dist[to as usize] = 0;
        self.heap.push(Reverse((0, to)));
        while let Some(Reverse((d, n))) = self.heap.pop() {
            if d > out_dist[n as usize] {
                continue;
            }
            self.expanded_total += 1;
            // Edges are undirected with symmetric travel_cost, so outgoing lanes from `n`
            // have the same cost as incoming lanes into `n`.
            for &lid in net.nodes[n as usize].out_lanes() {
                let lane = &net.lanes[lid as usize];
                let m = lane.to;
                let dm = d + lane.travel_cost;
                if dm < out_dist[m as usize] {
                    out_dist[m as usize] = dm;
                    self.heap.push(Reverse((dm, m)));
                }
            }
        }
    }
}

/// One pending request waiting in [`RouteQueue`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct QueuedRoute {
    pub ticket: RouteTicket,
    pub from: [i32; 2],
    pub to: [i32; 2],
}

/// Per-step route budget and deterministic FIFO queue (ADR 0047).
///
/// Requests past `budget_per_step` wait for the next step without error.
#[derive(Clone, Debug)]
pub(super) struct RouteQueue {
    pub budget_per_step: usize,
    pub next_ticket: u64,
    pub pending: VecDeque<QueuedRoute>,
    pub ready: BTreeMap<RouteTicket, RouteOutcome>,
    pub solved_this_step: usize,
    pub solved_total: u64,
    pub queued_total: u64,
}

impl Default for RouteQueue {
    fn default() -> Self {
        RouteQueue {
            budget_per_step: DEFAULT_ROUTES_PER_STEP,
            next_ticket: 1,
            pending: VecDeque::new(),
            ready: BTreeMap::new(),
            solved_this_step: 0,
            solved_total: 0,
            queued_total: 0,
        }
    }
}

impl RouteQueue {
    /// True when the queue has never been touched and sits at its default state
    /// (so older non-city worlds keep their state hashes unchanged).
    pub fn is_pristine(&self) -> bool {
        self.next_ticket == 1
            && self.budget_per_step == DEFAULT_ROUTES_PER_STEP
            && self.pending.is_empty()
            && self.ready.is_empty()
            && self.solved_total == 0
    }
}

impl World {
    /// Per-step route budget for the FIFO queue (default [`DEFAULT_ROUTES_PER_STEP`] = 16).
    pub fn route_budget(&self) -> usize {
        self.route_queue.budget_per_step
    }

    /// Set how many queued routes are solved per step (at least 1).
    pub fn set_route_budget(&mut self, budget: usize) {
        self.route_queue.budget_per_step = budget.max(1);
    }

    /// Number of route requests currently waiting in the FIFO queue.
    pub fn route_queue_len(&self) -> usize {
        self.route_queue.pending.len()
    }

    /// Queue an asynchronous route request served in FIFO order up to
    /// [`World::route_budget`] routes per step. Reaching the per-step budget is
    /// not an error: extra requests wait for the next step.
    pub fn request_route(&mut self, from: [i32; 2], to: [i32; 2]) -> RouteTicket {
        let ticket = RouteTicket(self.route_queue.next_ticket);
        self.route_queue.next_ticket += 1;
        self.route_queue.queued_total += 1;
        self.route_queue.pending.push_back(QueuedRoute { ticket, from, to });
        ticket
    }

    /// Claim the solved outcome of a queued [`RouteTicket`], returning `None`
    /// if the request is still waiting in the queue or was already taken.
    pub fn take_route(&mut self, ticket: RouteTicket) -> Option<RouteOutcome> {
        self.route_queue.ready.remove(&ticket)
    }

    /// Solve a fastest route from cell `from` to cell `to` immediately on the
    /// city road graph, bounded by [`limits::ROUTE_NODES_PER_STEP`] (`E0310`).
    ///
    /// In checking builds (`check_against_scans(true)`), verifies the A* cost
    /// equals a full Dijkstra field.
    pub fn route(&mut self, from: [i32; 2], to: [i32; 2]) -> RouteOutcome {
        if self.work.routes_cut {
            return RouteOutcome::Cut;
        }
        let Some(from_node) = self.network.resolve_cell(from) else {
            return RouteOutcome::NoRoute;
        };
        let Some(to_node) = self.network.resolve_cell(to) else {
            return RouteOutcome::NoRoute;
        };
        let limit = ROUTE_NODES_PER_STEP.get();
        let remaining = limit.saturating_sub(self.work.route_nodes);
        let (outcome, expanded) = self.router.route_nodes(&self.network, from_node, to_node, remaining);
        self.work.route_nodes = self.work.route_nodes.saturating_add(expanded);
        if matches!(outcome, RouteOutcome::Cut) {
            self.cut_routes(from, to);
            return RouteOutcome::Cut;
        }
        if self.checking() {
            self.verify_route_against_dijkstra(from_node, to_node, outcome.cost());
        }
        outcome
    }

    /// Whole-number travel cost of the fastest route from cell `from` to cell
    /// `to`, or `None` when unreachable or cut by [`limits::ROUTE_NODES_PER_STEP`].
    pub fn route_cost(&mut self, from: [i32; 2], to: [i32; 2]) -> Option<i64> {
        if self.work.routes_cut {
            return None;
        }
        let from_node = self.network.resolve_cell(from)?;
        let to_node = self.network.resolve_cell(to)?;
        let limit = ROUTE_NODES_PER_STEP.get();
        let remaining = limit.saturating_sub(self.work.route_nodes);
        match self.router.cost_nodes(&self.network, from_node, to_node, remaining) {
            PathResult::Found { cost, expanded } => {
                self.work.route_nodes = self.work.route_nodes.saturating_add(expanded);
                if self.checking() {
                    self.verify_route_against_dijkstra(from_node, to_node, Some(cost));
                }
                Some(cost)
            }
            PathResult::NoRoute { expanded } => {
                self.work.route_nodes = self.work.route_nodes.saturating_add(expanded);
                if self.checking() {
                    self.verify_route_against_dijkstra(from_node, to_node, None);
                }
                None
            }
            PathResult::Cut { expanded } => {
                self.work.route_nodes = self.work.route_nodes.saturating_add(expanded);
                self.cut_routes(from, to);
                None
            }
        }
    }

    /// Process up to `route_queue.budget_per_step` pending requests from the FIFO
    /// queue for this step, stopping early if [`limits::ROUTE_NODES_PER_STEP`]
    /// is hit (leaving the unfinished request at the front for the next step).
    pub(super) fn process_route_queue(&mut self) {
        self.route_queue.solved_this_step = 0;
        let budget = self.route_queue.budget_per_step;
        while self.route_queue.solved_this_step < budget && !self.work.routes_cut {
            let Some(req) = self.route_queue.pending.pop_front() else {
                break;
            };
            let outcome = self.route(req.from, req.to);
            if matches!(outcome, RouteOutcome::Cut) {
                // Keep its place at the front of the queue for the next step.
                self.route_queue.pending.push_front(req);
                break;
            }
            self.route_queue.ready.insert(req.ticket, outcome);
            self.route_queue.solved_this_step += 1;
            self.route_queue.solved_total += 1;
        }
    }

    fn cut_routes(&mut self, from: [i32; 2], to: [i32; 2]) {
        if self.work.routes_cut {
            return;
        }
        self.work.routes_cut = true;
        let msg = format!(
            "city route searches expanded more than {} nodes in step {} (stopped routing {:?} -> {:?}); \
             remaining searches wait for the next step",
            ROUTE_NODES_PER_STEP.value, self.frame, from, to
        );
        self.reached(&limits::ROUTE_NODES_PER_STEP, &msg);
        let data = Json::object()
            .with("code", ROUTE_NODES_PER_STEP.code.map_or("", |c| c.code))
            .with("limit", ROUTE_NODES_PER_STEP.name)
            .with("max", ROUTE_NODES_PER_STEP.value)
            .with("from", from)
            .with("to", to);
        self.write(EventKind::Error, None, None, msg, data);
    }

    fn verify_route_against_dijkstra(&mut self, from_node: u32, to_node: u32, astar_cost: Option<i64>) {
        let mut field = Vec::new();
        let mut check_router = Router::new();
        check_router.dijkstra_field(&self.network, to_node, &mut field);
        let expected = field.get(from_node as usize).copied().filter(|&d| d != i64::MAX);
        assert_eq!(
            astar_cost, expected,
            "A* cost ({astar_cost:?}) disagreed with Dijkstra field ({expected:?}) from node {from_node} to {to_node}"
        );
    }
}
