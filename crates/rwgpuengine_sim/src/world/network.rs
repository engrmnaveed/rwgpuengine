//! City road graph derived from enabled `road` prefabs (ADR 0046).
//!
//! A road is a prefab on cells (`road = { speed = 50 }`, km/h). A node is any
//! road cell that is not the middle of a uniform-speed straight run: a
//! crossing, a T, a bend, a dead end, an isolated cell, or a straight cell
//! whose speed differs from the straight cell before it. An edge is the
//! straight run of road cells between two nodes, with one directed lane each
//! way.
//!
//! Like the cell index ([`super::index::Index`], ADR 0026), the graph is
//! derived and not part of the state hash. It is rebuilt from all enabled road
//! cells at most once per step, after any step in which a road changed. In
//! checking and debug builds the rebuild is compared with a fresh scan of
//! every entity.
//!
//! Directed lanes carry a stable [`LaneKey`] (`start` node cell + cardinal
//! `dir`), sorted for `O(log lanes)` lookup via [`RoadGraph::lane_by_key`] so
//! a vehicle's route survives a rebuild.

use std::cmp::Ordering;
use std::collections::BTreeMap;

#[cfg(any(test, debug_assertions))]
use super::{Entity, EntityId};

/// The four cardinal directions on the road grid, in the engine's fixed order:
/// `0 = +x`, `1 = +y`, `2 = -x`, `3 = -y`.
pub const ROAD_DIRS: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

/// Sentinel for "no node / no lane / unvisited".
pub const NONE_NODE: u32 = u32::MAX;

/// Numerator for whole-number travel cost per cell: `3,600,000 / speed_kmh`
/// gives microseconds per metre of travel (exact for 5, 10, 20, 30, 40, 50,
/// 60, 75, 80, 90, 100, 120, 150, 200 km/h), so `cost * cell_m * 1e-6` is the
/// exact free-flow travel time in seconds (ADR 0047).
pub const CELL_COST_NUM: i64 = 3_600_000;

/// Exact whole-number travel cost for `cells` road cells at `speed_kmh`.
#[inline]
pub fn edge_cost(cells: u32, speed_kmh: u16) -> i64 {
    i64::from(cells) * (CELL_COST_NUM / i64::from(speed_kmh.max(1)))
}

/// Maximum cell count of a ground for the dense grid fast path (`2048 x 2048`,
/// 8 MB for `u16` speeds). Larger or unbounded worlds fall back to a sorted
/// sparse map producing the exact same graph.
const MAX_DENSE_CELLS: i64 = 4_194_304;

/// Stable name of a directed lane: the node cell it leaves and the cardinal
/// direction (`0 = +x`, `1 = +y`, `2 = -x`, `3 = -y`) it heads along.
///
/// Ordered by `(start[1], start[0], dir)` so [`RoadGraph`] builds its sorted
/// lookup table in linear time without sorting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LaneKey {
    /// Grid cell `[x, y]` of the node this lane leaves.
    pub start: [i32; 2],
    /// Direction index into [`ROAD_DIRS`]: `0 = +x`, `1 = +y`, `2 = -x`, `3 = -y`.
    pub dir: u8,
}

impl LaneKey {
    /// Human-readable cardinal direction (`"+x"`, `"+y"`, `"-x"`, `"-y"`).
    pub fn dir_name(self) -> &'static str {
        match self.dir {
            0 => "+x",
            1 => "+y",
            2 => "-x",
            3 => "-y",
            _ => "?",
        }
    }

    fn sort_key(self) -> (i32, i32, u8) {
        (self.start[1], self.start[0], self.dir)
    }
}

impl PartialOrd for LaneKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for LaneKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.sort_key().cmp(&other.sort_key())
    }
}

/// A node of the city road graph: any road cell that is not the middle of a
/// uniform-speed straight run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadNode {
    /// Grid cell `[x, y]`.
    pub cell: [i32; 2],
    edges: [u32; 4],
    out_lanes: [u32; 4],
    /// Number of edges / outgoing lanes meeting this node (`0..=4`).
    pub degree: u8,
    /// True when three or more edges meet here (a timed traffic light in E8.3).
    pub signal: bool,
    /// Connected component id: the lowest node id reachable from this node.
    pub component: u32,
}

impl RoadNode {
    fn new(cell: [i32; 2]) -> RoadNode {
        RoadNode {
            cell,
            edges: [NONE_NODE; 4],
            out_lanes: [NONE_NODE; 4],
            degree: 0,
            signal: false,
            component: NONE_NODE,
        }
    }

    /// Undirected edge ids meeting this node, sorted ascending.
    pub fn edges(&self) -> &[u32] {
        &self.edges[..usize::from(self.degree)]
    }

    /// Outgoing directed lane ids leaving this node, in [`ROAD_DIRS`] order.
    pub fn out_lanes(&self) -> &[u32] {
        &self.out_lanes[..usize::from(self.degree)]
    }

    fn push_edge(&mut self, edge: u32) {
        let d = usize::from(self.degree);
        debug_assert!(d < 4, "a 4-neighbour grid node has at most 4 incident edges");
        self.edges[d] = edge;
        self.degree += 1;
    }
}

/// An undirected straight road segment between two nodes (`a < b`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadEdge {
    /// Lower-id endpoint node.
    pub a: u32,
    /// Higher-id endpoint node.
    pub b: u32,
    /// Length in cells (`>= 1`).
    pub cells: u32,
    /// Speed limit in km/h (`5..=200`).
    pub speed_kmh: u16,
    /// Whole-number travel cost (`edge_cost(cells, speed_kmh)`), precomputed for A* (ADR 0047).
    pub travel_cost: i64,
    /// True along `+x`/`-x`, false along `+y`/`-y`.
    pub horizontal: bool,
    /// Directed lane id from `a` to `b` (`edge_id * 2`).
    pub lane_ab: u32,
    /// Directed lane id from `b` to `a` (`edge_id * 2 + 1`).
    pub lane_ba: u32,
}

/// One directed lane along a [`RoadEdge`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadLane {
    /// Stable identity `(start_cell, dir)` across rebuilds.
    pub key: LaneKey,
    /// Parent undirected edge id.
    pub edge: u32,
    /// Start node id.
    pub from: u32,
    /// End node id.
    pub to: u32,
    /// Length in cells (`>= 1`).
    pub cells: u32,
    /// Length in metres (`cells as f64 * cell_m`).
    pub length_m: f64,
    /// Speed limit in km/h (`5..=200`).
    pub speed_kmh: u16,
    /// Speed limit in metres per second (`speed_kmh as f64 / 3.6`, exact `f64`).
    pub speed_mps: f64,
    /// Whole-number travel cost (`edge_cost(cells, speed_kmh)`), precomputed for A* (ADR 0047).
    pub travel_cost: i64,
    /// True along `+x`/`-x`, false along `+y`/`-y`.
    pub horizontal: bool,
}

/// Summary of one connected component of a [`RoadGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComponentInfo {
    /// Lowest node id in this component.
    pub id: u32,
    /// Number of nodes in this component.
    pub nodes: u32,
    /// Number of undirected edges in this component.
    pub edges: u32,
}

/// Reusable scratch buffers for [`RoadGraph::rebuild_from_entities`] and
/// [`RoadGraph::from_grid_with_scratch`] so repeated edits allocate nothing.
#[derive(Clone, Debug, Default)]
pub struct BuildScratch {
    grid: Vec<u16>,
    node_at: Vec<u32>,
    out_dir: Vec<[u32; 4]>,
    dfs: Vec<u32>,
}

/// City road graph derived from road cells (ADR 0046).
///
/// Derived state: not part of [`super::World::state_hash`].
#[derive(Clone, Debug, PartialEq)]
pub struct RoadGraph {
    /// Cell size in metres (`[scene] cell`).
    pub cell_m: f64,
    /// Total enabled road cells covered by this graph.
    pub road_cells: u32,
    /// Nodes in `(cell[1], cell[0])` order (`y` then `x`).
    pub nodes: Vec<RoadNode>,
    /// Undirected edges in `(a, dir)` discovery order.
    pub edges: Vec<RoadEdge>,
    /// Directed lanes (`2 * edges.len()`: `e * 2` is `a -> b`, `e * 2 + 1` is `b -> a`).
    pub lanes: Vec<RoadLane>,
    /// Sorted `(LaneKey, lane_id)` table for `O(log lanes)` lookup after rebuilds.
    lane_keys: Vec<(LaneKey, u32)>,
    /// Number of connected components.
    pub component_count: u32,
    /// Highest speed limit (km/h) present on any edge (0 when there are no edges).
    pub max_speed_kmh: u16,
    /// Monotonic revision incremented on each rebuild (derived, not hashed).
    pub version: u64,
}

impl RoadGraph {
    /// An empty road graph for `cell_m` metres per cell.
    pub fn empty(cell_m: f64) -> RoadGraph {
        RoadGraph {
            cell_m,
            road_cells: 0,
            nodes: Vec::new(),
            edges: Vec::new(),
            lanes: Vec::new(),
            lane_keys: Vec::new(),
            component_count: 0,
            max_speed_kmh: 0,
            version: 0,
        }
    }

    /// True when no enabled road cells exist.
    pub fn is_empty(&self) -> bool {
        self.road_cells == 0
    }

    /// Number of nodes with a traffic signal (`degree >= 3`).
    pub fn signal_count(&self) -> usize {
        self.nodes.iter().filter(|n| n.signal).count()
    }

    /// Look up a node by grid cell in `O(log nodes)`.
    pub fn node_at(&self, cell: [i32; 2]) -> Option<u32> {
        self.nodes.binary_search_by_key(&(cell[1], cell[0]), |n| (n.cell[1], n.cell[0])).ok().map(|i| i as u32)
    }

    /// Resolve a road cell (either a node or an interior straight-run cell) to a
    /// node id: returns the node itself if `cell` is a node, otherwise the
    /// nearer endpoint of the edge covering `cell` (lower node id on tie).
    pub fn road_node_for_cell(&self, cell: [i32; 2]) -> Option<u32> {
        match self.nodes.binary_search_by_key(&(cell[1], cell[0]), |n| (n.cell[1], n.cell[0])) {
            Ok(idx) => Some(idx as u32),
            Err(pos) => {
                // Horizontal edge covering `cell` must start at the immediately preceding node on row `cell[1]`.
                if pos > 0 {
                    let a = (pos - 1) as u32;
                    let na = &self.nodes[a as usize];
                    if na.cell[1] == cell[1] {
                        for &lid in na.out_lanes() {
                            let lane = &self.lanes[lid as usize];
                            if lane.key.dir == 0 {
                                let bx = self.nodes[lane.to as usize].cell[0];
                                if cell[0] > na.cell[0] && cell[0] < bx {
                                    let da = cell[0] - na.cell[0];
                                    let db = bx - cell[0];
                                    return Some(if da <= db { a } else { lane.to });
                                }
                            }
                        }
                    }
                }
                // Otherwise check vertical edges covering `cell`.
                for e in &self.edges {
                    if e.horizontal {
                        continue;
                    }
                    let pa = self.nodes[e.a as usize].cell;
                    if pa[0] != cell[0] {
                        continue;
                    }
                    let pb = self.nodes[e.b as usize].cell;
                    if cell[1] > pa[1] && cell[1] < pb[1] {
                        let da = cell[1] - pa[1];
                        let db = pb[1] - cell[1];
                        return Some(if da <= db { e.a } else { e.b });
                    }
                }
                None
            }
        }
    }

    /// Resolve `cell` (on a road, or immediately beside a road in [`ROAD_DIRS`]
    /// order) to a road-graph node id for routing.
    pub fn resolve_cell(&self, cell: [i32; 2]) -> Option<u32> {
        if let Some(n) = self.road_node_for_cell(cell) {
            return Some(n);
        }
        for [dx, dy] in ROAD_DIRS {
            if let (Some(nx), Some(ny)) = (cell[0].checked_add(dx), cell[1].checked_add(dy))
                && let Some(n) = self.road_node_for_cell([nx, ny])
            {
                return Some(n);
            }
        }
        None
    }

    /// Look up a directed lane by its stable [`LaneKey`] in `O(log lanes)`.
    pub fn lane_by_key(&self, key: LaneKey) -> Option<u32> {
        self.lane_keys.binary_search_by_key(&key, |&(k, _)| k).ok().map(|i| self.lane_keys[i].1)
    }

    /// Sorted `(LaneKey, lane_id)` index.
    pub fn lane_keys(&self) -> &[(LaneKey, u32)] {
        &self.lane_keys
    }

    /// The other endpoint node of `edge` from `node`.
    pub fn other(&self, edge: u32, node: u32) -> u32 {
        let e = &self.edges[edge as usize];
        if e.a == node { e.b } else { e.a }
    }

    /// The directed lane of `edge` leaving node `from`.
    pub fn lane_from(&self, edge: u32, from: u32) -> u32 {
        let e = &self.edges[edge as usize];
        if e.a == from { e.lane_ab } else { e.lane_ba }
    }

    /// True when nodes `a` and `b` lie in the same connected component (`O(1)`).
    pub fn connected(&self, a: u32, b: u32) -> bool {
        match (self.nodes.get(a as usize), self.nodes.get(b as usize)) {
            (Some(na), Some(nb)) => na.component == nb.component,
            _ => false,
        }
    }

    /// Connected components in ascending component-id order with node and edge counts.
    pub fn components_summary(&self) -> Vec<ComponentInfo> {
        if self.component_count == 0 {
            return Vec::new();
        }
        let mut by_id: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
        for n in &self.nodes {
            by_id.entry(n.component).or_default().0 += 1;
        }
        for e in &self.edges {
            let comp = self.nodes[e.a as usize].component;
            if let Some(entry) = by_id.get_mut(&comp) {
                entry.1 += 1;
            }
        }
        by_id.into_iter().map(|(id, (nodes, edges))| ComponentInfo { id, nodes, edges }).collect()
    }

    /// Build a road graph directly from a dense `w x h` grid of speeds
    /// (`0` = not a road, `speed_kmh` = road cell at `[x, y]` = `speeds[y * w + x]`).
    pub fn from_grid(w: i32, h: i32, speeds: &[u16], cell_m: f64) -> RoadGraph {
        let mut scratch = BuildScratch::default();
        Self::from_grid_with_scratch(w, h, speeds, cell_m, &mut scratch)
    }

    /// Like [`RoadGraph::from_grid`], reusing `scratch` buffers.
    pub fn from_grid_with_scratch(
        w: i32,
        h: i32,
        speeds: &[u16],
        cell_m: f64,
        scratch: &mut BuildScratch,
    ) -> RoadGraph {
        let mut graph = RoadGraph::empty(cell_m);
        graph.build_dense(w, h, speeds, cell_m, scratch);
        graph.version = 1;
        graph
    }

    /// Build a road graph from a sparse map of `((y, x) -> speed_kmh)` cells.
    /// Produces the exact same nodes, edges, lanes, keys and components as
    /// [`RoadGraph::from_grid`].
    pub fn from_sparse_cells(cells: &BTreeMap<(i32, i32), u16>, cell_m: f64) -> RoadGraph {
        let mut graph = RoadGraph::empty(cell_m);
        let mut scratch = BuildScratch::default();
        graph.build_sparse(cells, cell_m, &mut scratch);
        graph.version = 1;
        graph
    }

    /// Rebuild `self` in place from the compact `(cell, footprint, speed_kmh)`
    /// facts kept by [`super::index::Index`] without touching `World::entities`.
    pub(super) fn rebuild_from_index(
        &mut self,
        index: &super::index::Index,
        bounds: Option<[i32; 2]>,
        cell_m: f64,
        scratch: &mut BuildScratch,
    ) {
        self.clear(cell_m);
        if index.city_roads().is_empty() {
            self.version += 1;
            return;
        }
        if let Some([w, h]) = bounds
            && w > 0
            && h > 0
            && i64::from(w) * i64::from(h) <= MAX_DENSE_CELLS
        {
            let total = (w as usize) * (h as usize);
            scratch.grid.resize(total, 0);
            scratch.grid.fill(0);
            let mut in_bounds = true;
            let mut any = false;
            index.for_each_enabled_city_road(|[cx, cy], [fw, fh], speed| {
                if !in_bounds {
                    return;
                }
                let (fw, fh) = (fw.max(1), fh.max(1));
                if cx < 0 || cy < 0 || cx.saturating_add(fw) > w || cy.saturating_add(fh) > h {
                    in_bounds = false;
                    return;
                }
                any = true;
                if fw == 1 && fh == 1 {
                    scratch.grid[(cy as usize) * (w as usize) + (cx as usize)] = speed;
                } else {
                    for dy in 0..fh {
                        let row = ((cy + dy) as usize) * (w as usize);
                        for dx in 0..fw {
                            scratch.grid[row + (cx + dx) as usize] = speed;
                        }
                    }
                }
            });
            if in_bounds {
                if any {
                    let grid = std::mem::take(&mut scratch.grid);
                    self.build_dense(w, h, &grid, cell_m, scratch);
                    scratch.grid = grid;
                }
                self.version += 1;
                return;
            }
        }
        let mut sparse: BTreeMap<(i32, i32), u16> = BTreeMap::new();
        index.for_each_enabled_city_road(|[cx, cy], [fw, fh], speed| {
            let (fw, fh) = (fw.max(1), fh.max(1));
            for dy in 0..fh {
                for dx in 0..fw {
                    if let (Some(x), Some(y)) = (cx.checked_add(dx), cy.checked_add(dy)) {
                        sparse.insert((y, x), speed);
                    }
                }
            }
        });
        if !sparse.is_empty() {
            self.build_sparse(&sparse, cell_m, scratch);
        }
        self.version += 1;
    }

    /// Rebuild `self` in place directly by scanning `entities` listed in
    /// `road_ids` (the ADR 0026 scan definition used in debug/checking builds).
    #[cfg(any(test, debug_assertions))]
    pub(crate) fn rebuild_from_entities(
        &mut self,
        entities: &[Entity],
        road_ids: &[EntityId],
        bounds: Option<[i32; 2]>,
        cell_m: f64,
        scratch: &mut BuildScratch,
    ) {
        self.clear(cell_m);
        if road_ids.is_empty() {
            self.version += 1;
            return;
        }
        if let Some([w, h]) = bounds
            && w > 0
            && h > 0
            && i64::from(w) * i64::from(h) <= MAX_DENSE_CELLS
        {
            let total = (w as usize) * (h as usize);
            scratch.grid.resize(total, 0);
            scratch.grid.fill(0);
            let mut in_bounds = true;
            let mut any = false;
            for &id in road_ids {
                let e = &entities[id as usize];
                if !e.enabled || !e.in_world() || e.free.is_some() {
                    continue;
                }
                let Some(road) = e.road else {
                    continue;
                };
                let [cx, cy] = e.cell();
                let [fw, fh] = [e.footprint[0].max(1), e.footprint[1].max(1)];
                if cx < 0 || cy < 0 || cx.saturating_add(fw) > w || cy.saturating_add(fh) > h {
                    in_bounds = false;
                    break;
                }
                any = true;
                if fw == 1 && fh == 1 {
                    scratch.grid[(cy as usize) * (w as usize) + (cx as usize)] = road.speed;
                } else {
                    for dy in 0..fh {
                        let row = ((cy + dy) as usize) * (w as usize);
                        for dx in 0..fw {
                            scratch.grid[row + (cx + dx) as usize] = road.speed;
                        }
                    }
                }
            }
            if in_bounds {
                if any {
                    // Take `grid` out temporarily so `build_dense` can mutably borrow `scratch`.
                    let grid = std::mem::take(&mut scratch.grid);
                    self.build_dense(w, h, &grid, cell_m, scratch);
                    scratch.grid = grid;
                }
                self.version += 1;
                return;
            }
        }
        let mut sparse: BTreeMap<(i32, i32), u16> = BTreeMap::new();
        for &id in road_ids {
            let e = &entities[id as usize];
            if !e.enabled || !e.in_world() || e.free.is_some() {
                continue;
            }
            let Some(road) = e.road else {
                continue;
            };
            let [cx, cy] = e.cell();
            let [fw, fh] = [e.footprint[0].max(1), e.footprint[1].max(1)];
            for dy in 0..fh {
                for dx in 0..fw {
                    if let (Some(x), Some(y)) = (cx.checked_add(dx), cy.checked_add(dy)) {
                        sparse.insert((y, x), road.speed);
                    }
                }
            }
        }
        if !sparse.is_empty() {
            self.build_sparse(&sparse, cell_m, scratch);
        }
        self.version += 1;
    }

    fn clear(&mut self, cell_m: f64) {
        self.cell_m = cell_m;
        self.road_cells = 0;
        self.nodes.clear();
        self.edges.clear();
        self.lanes.clear();
        self.lane_keys.clear();
        self.component_count = 0;
        self.max_speed_kmh = 0;
    }

    fn build_dense(&mut self, w: i32, h: i32, speeds: &[u16], cell_m: f64, scratch: &mut BuildScratch) {
        self.clear(cell_m);
        if w <= 0 || h <= 0 {
            return;
        }
        let (wu, hu) = (w as usize, h as usize);
        let total = wu * hu;
        debug_assert!(speeds.len() >= total);
        scratch.node_at.resize(total, NONE_NODE);
        scratch.node_at.fill(NONE_NODE);
        let node_at = &mut scratch.node_at;

        // Pass 1: identify every node in (y, x) cell order.
        let mut road_cells = 0u32;
        for y in 0..hu {
            let row = y * wu;
            let has_ym = y > 0;
            let has_yp = y + 1 < hu;
            for x in 0..wu {
                let idx = row + x;
                let s = speeds[idx];
                if s == 0 {
                    continue;
                }
                road_cells += 1;
                let xp = x + 1 < wu && speeds[idx + 1] != 0;
                let yp = has_yp && speeds[idx + wu] != 0;
                let xm = x > 0 && speeds[idx - 1] != 0;
                let ym = has_ym && speeds[idx - wu] != 0;
                let m = u8::from(xp) | (u8::from(yp) << 1) | (u8::from(xm) << 2) | (u8::from(ym) << 3);
                let mut is_node = m != 0b0101 && m != 0b1010;
                if !is_node {
                    // Split straight runs where speed changes between two consecutive straight cells.
                    let prev = if m == 0b0101 { idx - 1 } else { idx - wu };
                    if speeds[prev] != s && node_at[prev] == NONE_NODE {
                        is_node = true;
                    }
                }
                if is_node {
                    let nid = self.nodes.len() as u32;
                    node_at[idx] = nid;
                    self.nodes.push(RoadNode::new([x as i32, y as i32]));
                }
            }
        }
        self.road_cells = road_cells;
        if self.nodes.is_empty() {
            return;
        }

        // Pass 2: trace straight edges from each node strictly in +x (0) and +y (1).
        // Because nodes are numbered in (y, x) order, every edge is discovered once with b > a.
        scratch.out_dir.resize(self.nodes.len(), [NONE_NODE; 4]);
        scratch.out_dir.fill([NONE_NODE; 4]);
        let out_dir = &mut scratch.out_dir;
        for a in 0..self.nodes.len() as u32 {
            let [ax, ay] = self.nodes[a as usize].cell;
            let a_idx = (ay as usize) * wu + (ax as usize);
            let a_speed = speeds[a_idx];
            // +x (dir = 0)
            if (ax as usize) + 1 < wu && speeds[a_idx + 1] != 0 {
                let mut idx = a_idx + 1;
                let first_speed = speeds[idx];
                let mut steps = 1u32;
                while node_at[idx] == NONE_NODE {
                    idx += 1;
                    steps += 1;
                }
                let b = node_at[idx];
                let speed = if steps > 1 { first_speed } else { a_speed.min(speeds[idx]) };
                self.push_edge(a, b, 0, steps, speed, cell_m, out_dir);
            }
            // +y (dir = 1)
            if (ay as usize) + 1 < hu && speeds[a_idx + wu] != 0 {
                let mut idx = a_idx + wu;
                let first_speed = speeds[idx];
                let mut steps = 1u32;
                while node_at[idx] == NONE_NODE {
                    idx += wu;
                    steps += 1;
                }
                let b = node_at[idx];
                let speed = if steps > 1 { first_speed } else { a_speed.min(speeds[idx]) };
                self.push_edge(a, b, 1, steps, speed, cell_m, out_dir);
            }
        }

        self.finalize(out_dir, &mut scratch.dfs);
    }

    fn build_sparse(&mut self, cells: &BTreeMap<(i32, i32), u16>, cell_m: f64, scratch: &mut BuildScratch) {
        self.clear(cell_m);
        if cells.is_empty() {
            return;
        }
        let mut node_at: BTreeMap<(i32, i32), u32> = BTreeMap::new();
        let mut road_cells = 0u32;

        // Pass 1: cells are already iterated in (y, x) order by BTreeMap<(y, x), u16>.
        for (&(y, x), &s) in cells {
            if s == 0 {
                continue;
            }
            road_cells += 1;
            let xp = x.checked_add(1).is_some_and(|nx| cells.get(&(y, nx)).is_some_and(|&v| v != 0));
            let yp = y.checked_add(1).is_some_and(|ny| cells.get(&(ny, x)).is_some_and(|&v| v != 0));
            let xm = x.checked_sub(1).is_some_and(|nx| cells.get(&(y, nx)).is_some_and(|&v| v != 0));
            let ym = y.checked_sub(1).is_some_and(|ny| cells.get(&(ny, x)).is_some_and(|&v| v != 0));
            let m = u8::from(xp) | (u8::from(yp) << 1) | (u8::from(xm) << 2) | (u8::from(ym) << 3);
            let mut is_node = m != 0b0101 && m != 0b1010;
            if !is_node {
                let prev = if m == 0b0101 { (y, x - 1) } else { (y - 1, x) };
                let ps = cells.get(&prev).copied().unwrap_or(0);
                if ps != s && !node_at.contains_key(&prev) {
                    is_node = true;
                }
            }
            if is_node {
                let nid = self.nodes.len() as u32;
                node_at.insert((y, x), nid);
                self.nodes.push(RoadNode::new([x, y]));
            }
        }
        self.road_cells = road_cells;
        if self.nodes.is_empty() {
            return;
        }

        // Pass 2: trace edges in +x (0) and +y (1).
        scratch.out_dir.resize(self.nodes.len(), [NONE_NODE; 4]);
        scratch.out_dir.fill([NONE_NODE; 4]);
        let out_dir = &mut scratch.out_dir;
        for a in 0..self.nodes.len() as u32 {
            let [ax, ay] = self.nodes[a as usize].cell;
            let a_speed = cells.get(&(ay, ax)).copied().unwrap_or(0);
            for (dir, [dx, dy]) in [(0u8, [1i32, 0i32]), (1u8, [0i32, 1i32])] {
                let (Some(mut cx), Some(mut cy)) = (ax.checked_add(dx), ay.checked_add(dy)) else {
                    continue;
                };
                let Some(&first_speed) = cells.get(&(cy, cx)).filter(|&&v| v != 0) else {
                    continue;
                };
                let mut steps = 1u32;
                let b = loop {
                    if let Some(&nid) = node_at.get(&(cy, cx)) {
                        break nid;
                    }
                    cx += dx;
                    cy += dy;
                    steps += 1;
                };
                let b_speed = cells.get(&(cy, cx)).copied().unwrap_or(first_speed);
                let speed = if steps > 1 { first_speed } else { a_speed.min(b_speed) };
                self.push_edge(a, b, dir, steps, speed, cell_m, out_dir);
            }
        }

        self.finalize(out_dir, &mut scratch.dfs);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_edge(
        &mut self,
        a: u32,
        b: u32,
        dir: u8,
        cells: u32,
        speed_kmh: u16,
        cell_m: f64,
        out_dir: &mut [[u32; 4]],
    ) {
        debug_assert!(b > a);
        let eid = self.edges.len() as u32;
        let lane_ab = eid * 2;
        let lane_ba = lane_ab + 1;
        let horizontal = dir == 0;
        let length_m = f64::from(cells) * cell_m;
        let speed_mps = f64::from(speed_kmh) / 3.6;
        let travel_cost = edge_cost(cells, speed_kmh);
        if speed_kmh > self.max_speed_kmh {
            self.max_speed_kmh = speed_kmh;
        }
        let a_cell = self.nodes[a as usize].cell;
        let b_cell = self.nodes[b as usize].cell;
        self.edges.push(RoadEdge { a, b, cells, speed_kmh, travel_cost, horizontal, lane_ab, lane_ba });
        self.lanes.push(RoadLane {
            key: LaneKey { start: a_cell, dir },
            edge: eid,
            from: a,
            to: b,
            cells,
            length_m,
            speed_kmh,
            speed_mps,
            travel_cost,
            horizontal,
        });
        self.lanes.push(RoadLane {
            key: LaneKey { start: b_cell, dir: dir + 2 },
            edge: eid,
            from: b,
            to: a,
            cells,
            length_m,
            speed_kmh,
            speed_mps,
            travel_cost,
            horizontal,
        });
        self.nodes[a as usize].push_edge(eid);
        self.nodes[b as usize].push_edge(eid);
        out_dir[a as usize][usize::from(dir)] = lane_ab;
        out_dir[b as usize][usize::from(dir + 2)] = lane_ba;
    }

    /// Pass 3: finalize per-node outgoing lanes & signals, build the sorted
    /// `lane_keys` index in linear time, and label connected components.
    fn finalize(&mut self, out_dir: &[[u32; 4]], dfs: &mut Vec<u32>) {
        self.lane_keys.reserve(self.lanes.len());
        for (nid, node) in self.nodes.iter_mut().enumerate() {
            node.signal = node.degree >= 3;
            let mut k = 0usize;
            for &lid in &out_dir[nid] {
                if lid != NONE_NODE {
                    node.out_lanes[k] = lid;
                    k += 1;
                    self.lane_keys.push((self.lanes[lid as usize].key, lid));
                }
            }
            debug_assert_eq!(k, usize::from(node.degree));
        }
        debug_assert!(self.lane_keys.windows(2).all(|w| w[0].0 < w[1].0), "lane_keys must be strictly sorted");

        // Connected components: lowest node id of each component.
        let mut comp_count = 0u32;
        for s in 0..self.nodes.len() as u32 {
            if self.nodes[s as usize].component != NONE_NODE {
                continue;
            }
            self.nodes[s as usize].component = s;
            comp_count += 1;
            dfs.clear();
            dfs.push(s);
            while let Some(u) = dfs.pop() {
                let deg = usize::from(self.nodes[u as usize].degree);
                let edges = self.nodes[u as usize].edges;
                for &eid in &edges[..deg] {
                    let e = &self.edges[eid as usize];
                    let v = if e.a == u { e.b } else { e.a };
                    if self.nodes[v as usize].component == NONE_NODE {
                        self.nodes[v as usize].component = s;
                        dfs.push(v);
                    }
                }
            }
        }
        self.component_count = comp_count;
    }
}
