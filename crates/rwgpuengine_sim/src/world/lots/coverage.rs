//! Additive park coverage in metres along road cells, including the interior
//! of long edges. A speed change cannot shorten the way to a park.

use std::collections::BTreeMap;

use rwgpuengine_core::limits::{CITY_COVERAGE_CELLS, GROUND_CELLS};

use super::{Cell, ROAD_DIRS, RoadGraph};

const REACH: u32 = 600;

/// The graph with straight runs expanded once per edit. Components are one
/// based, leaving zero for non-road. A one-cell border permits four plain
/// neighbour lookups. Sparse worlds can have roads arbitrarily far apart.
#[derive(Clone, Debug, Default)]
struct Roads {
    origin: Cell,
    stride: usize,
    components: Vec<u32>,
    sparse: BTreeMap<Cell, usize>,
    positions: Vec<Cell>,
}

impl Roads {
    fn build(&mut self, net: &RoadGraph) {
        self.sparse.clear();
        self.positions.clear();
        self.components.clear();
        self.stride = 0;
        if net.is_empty() {
            return;
        }
        let mut lo = [i32::MAX; 2];
        let mut hi = [i32::MIN; 2];
        for node in &net.nodes {
            for i in 0..2 {
                lo[i] = lo[i].min(node.cell[i]);
                hi[i] = hi[i].max(node.cell[i]);
            }
        }
        let width = u64::from(hi[0].abs_diff(lo[0])) + 3;
        let height = u64::from(hi[1].abs_diff(lo[1])) + 3;
        let size = width.saturating_mul(height);
        if size <= GROUND_CELLS.value {
            self.origin = lo;
            self.stride = width as usize;
            self.components.resize(size as usize, 0);
        }
        for node in &net.nodes {
            self.insert(node.cell, node.component + 1);
        }
        for edge in &net.edges {
            let a = &net.nodes[edge.a as usize];
            let axis = usize::from(!edge.horizontal);
            let mut cell = a.cell;
            if self.stride != 0 {
                let start = self.index(cell).unwrap();
                let step = if edge.horizontal { 1 } else { self.stride };
                for d in 1..edge.cells as usize {
                    self.components[start + d * step] = a.component + 1;
                }
            } else {
                for _ in 1..edge.cells {
                    cell[axis] += 1;
                    self.insert(cell, a.component + 1);
                }
            }
        }
    }

    fn insert(&mut self, cell: Cell, component: u32) {
        if self.stride == 0 {
            self.sparse.insert(cell, self.components.len());
            self.positions.push(cell);
            self.components.push(component);
        } else {
            let i = self.index(cell).unwrap();
            self.components[i] = component;
        }
    }

    fn index(&self, cell: Cell) -> Option<usize> {
        if self.stride == 0 {
            return self.sparse.get(&cell).copied();
        }
        let x = cell[0].checked_sub(self.origin[0])?;
        let y = cell[1].checked_sub(self.origin[1])?;
        if x < 0 || y < 0 || x as usize >= self.stride - 2 || y as usize >= self.components.len() / self.stride - 2 {
            return None;
        }
        Some((y as usize + 1) * self.stride + x as usize + 1)
    }

    /// Rectangle containing every added or removed road. Component numbers
    /// alone may change far away from the edit.
    fn edits(&self, next: &Self) -> Option<(Cell, Cell)> {
        let mut lo = [i32::MAX; 2];
        let mut hi = [i32::MIN; 2];
        for (y, (a, b)) in self.components.chunks(self.stride).zip(next.components.chunks(self.stride)).enumerate() {
            if a == b {
                continue;
            }
            for (x, (&old, &new)) in a.iter().zip(b).enumerate() {
                if (old == 0) != (new == 0) {
                    let cell = [self.origin[0] + (x as i32 - 1), self.origin[1] + (y as i32 - 1)];
                    for i in 0..2 {
                        lo[i] = lo[i].min(cell[i]);
                        hi[i] = hi[i].max(cell[i]);
                    }
                }
            }
        }
        (lo[0] <= hi[0]).then_some((lo, hi))
    }
}

/// Each contribution is at most 601. The high bit can mark queued cells
/// temporarily, so an edit never clears map-size scratch for each park.
const SEEN: u32 = 1 << 31;

#[derive(Clone, Debug, Default)]
struct Values {
    points: Vec<u32>,
    queue: Vec<(usize, u32)>,
}

impl Values {
    fn visit(&mut self, roads: &Roads, i: usize, distance: u32) {
        if roads.components[i] != 0 && self.points[i] & SEEN == 0 {
            self.points[i] |= SEEN;
            self.queue.push((i, distance));
        }
    }

    /// Expand a road-distance ball by breadth first search (all cells cost
    /// one). Commit it only after it fits the step's budget.
    fn park(&mut self, roads: &Roads, at: Cell, cell_m: f64, add: bool, work: &mut usize) -> bool {
        let Some(start) = roads.index(at) else { return true };
        self.queue.clear();
        self.visit(roads, start, 0);
        let mut read = 0;
        while read < self.queue.len() && *work < CITY_COVERAGE_CELLS.get() {
            let (i, d) = self.queue[read];
            read += 1;
            *work += 1;
            let next = d + 1;
            if f64::from(next) * cell_m > f64::from(REACH) {
                continue;
            }
            let w = roads.stride;
            if w > 0 {
                for j in [i - 1, i + 1, i - w, i + w] {
                    self.visit(roads, j, next);
                }
            } else {
                let [x, y] = roads.positions[i];
                for [dx, dy] in ROAD_DIRS {
                    if let (Some(a), Some(b)) = (x.checked_add(dx), y.checked_add(dy))
                        && let Some(j) = roads.index([a, b])
                    {
                        self.visit(roads, j, next);
                    }
                }
            }
        }
        let ok = read == self.queue.len();
        for &(i, d) in &self.queue {
            self.points[i] &= !SEEN;
            if ok {
                let value = REACH + 1 - (f64::from(d) * cell_m) as u32;
                if add {
                    self.points[i] += value;
                } else {
                    self.points[i] -= value;
                }
            }
        }
        ok
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Coverage {
    roads: Roads,
    scratch: Roads,
    values: Values,
    cell_m: f64,
    pub(super) ready: bool,
}

impl Coverage {
    pub(super) fn component(&self, cell: Cell) -> u32 {
        self.roads.index(cell).map_or(0, |i| self.roads.components[i])
    }

    pub(super) fn value(&self, cell: Cell) -> u32 {
        if !self.ready {
            return 0;
        }
        self.roads.index(cell).map_or(0, |i| self.values.points[i])
    }

    pub(super) fn park(&mut self, road: Cell, add: bool, work: &mut usize) -> bool {
        self.values.park(&self.roads, road, self.cell_m, add, work)
    }

    pub(super) fn sync(&mut self, net: &RoadGraph, parks: &BTreeMap<u32, Cell>, work: &mut usize) -> bool {
        self.scratch.build(net);
        let incremental = self.ready
            && self.cell_m == net.cell_m
            && self.roads.stride > 0
            && self.roads.stride == self.scratch.stride
            && self.roads.origin == self.scratch.origin
            && self.roads.components.len() == self.scratch.components.len();
        self.ready = false;
        self.cell_m = net.cell_m;
        std::mem::swap(&mut self.roads, &mut self.scratch);
        if incremental {
            // No path of at most 600 m can be affected unless it touches
            // a changed cell. This test may include a few extra parks.
            if let Some((lo, hi)) = self.roads.edits(&self.scratch) {
                for &p in parks.values() {
                    let distance = (0..2).map(|i| p[i].abs_diff(p[i].clamp(lo[i], hi[i]))).sum::<u32>();
                    if f64::from(distance) * net.cell_m <= f64::from(REACH)
                        && (!self.values.park(&self.scratch, p, self.cell_m, false, work) || !self.park(p, true, work))
                    {
                        return false;
                    }
                }
            }
        } else {
            self.values.points.clear();
            self.values.points.resize(self.roads.components.len(), 0);
            for &p in parks.values() {
                if !self.park(p, true, work) {
                    return false;
                }
            }
        }
        self.ready = true;
        true
    }
}
