//! Routes on the graph: A* for one trip, Dijkstra for a whole field, and a ball of road distance for
//! coverage. Costs are whole numbers; ties go to the lower node id, so every answer is the same on
//! every machine.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::net::{CELL_UM, Edge, Net};

/// The time to drive an edge, as micrometres at a street's speed: an avenue is half as fast again.
pub fn cost(e: &Edge) -> i64 {
    if e.arterial { e.len * 2 / 3 } else { e.len }
}

/// Buffers kept between searches, so a search allocates nothing once warm.
pub struct Router {
    g: Vec<i64>,
    via: Vec<u32>,
    stamp: Vec<u32>,
    closed: Vec<u32>,
    generation: u32,
    heap: BinaryHeap<Reverse<(i64, u32)>>,
    /// Nodes taken off the heap, over every search.
    pub expanded: u64,
    pub searches: u64,
}

impl Router {
    pub fn new(net: &Net) -> Router {
        let n = net.nodes.len();
        Router {
            g: vec![0; n],
            via: vec![0; n],
            stamp: vec![0; n],
            closed: vec![0; n],
            generation: 0,
            heap: BinaryHeap::new(),
            expanded: 0,
            searches: 0,
        }
    }

    fn begin(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.stamp.fill(0);
            self.closed.fill(0);
            self.generation = 1;
        }
        self.heap.clear();
        self.searches += 1;
    }

    /// The lanes from node `from` to node `to`, fastest first; false when no road leads there.
    pub fn path(&mut self, net: &Net, from: u32, to: u32, out: &mut Vec<u32>) -> bool {
        out.clear();
        if from == to {
            return true;
        }
        self.begin();
        let gen_ = self.generation;
        // Whole cells times the fastest cost of a cell: never more than the true cost (consistent).
        let h = |n: u32| net.manhattan_um(n, to) / CELL_UM * (CELL_UM * 2 / 3);
        self.g[from as usize] = 0;
        self.stamp[from as usize] = gen_;
        self.heap.push(Reverse((h(from), from)));
        while let Some(Reverse((_, n))) = self.heap.pop() {
            if self.closed[n as usize] == gen_ {
                continue;
            }
            self.closed[n as usize] = gen_;
            self.expanded += 1;
            if n == to {
                let mut at = to;
                while at != from {
                    let lane = self.via[at as usize];
                    out.push(lane);
                    at = net.lane_start(lane);
                }
                out.reverse();
                return true;
            }
            let gn = self.g[n as usize];
            for &e in &net.nodes[n as usize].edges {
                let edge = &net.edges[e as usize];
                if !edge.alive {
                    continue;
                }
                let m = if edge.a == n { edge.b } else { edge.a };
                if self.closed[m as usize] == gen_ {
                    continue;
                }
                let gm = gn + cost(edge);
                if self.stamp[m as usize] != gen_ || gm < self.g[m as usize] {
                    self.stamp[m as usize] = gen_;
                    self.g[m as usize] = gm;
                    self.via[m as usize] = net.lane_from(e, n);
                    self.heap.push(Reverse((gm + h(m), m)));
                }
            }
        }
        false
    }

    /// How long from every node to `to` (i64::MAX where no road leads): one field serves every trip
    /// to the same place, as the engine's road fields do (ADR 0034).
    pub fn field(&mut self, net: &Net, to: u32, out: &mut Vec<i64>) {
        out.clear();
        out.resize(net.nodes.len(), i64::MAX);
        self.begin();
        out[to as usize] = 0;
        self.heap.push(Reverse((0, to)));
        while let Some(Reverse((d, n))) = self.heap.pop() {
            if d > out[n as usize] {
                continue;
            }
            self.expanded += 1;
            for &e in &net.nodes[n as usize].edges {
                let edge = &net.edges[e as usize];
                if !edge.alive {
                    continue;
                }
                let m = if edge.a == n { edge.b } else { edge.a };
                let dm = d + cost(edge);
                if dm < out[m as usize] {
                    out[m as usize] = dm;
                    self.heap.push(Reverse((dm, m)));
                }
            }
        }
    }

    /// Every node within `radius` micrometres of road from any of `sources`, with its distance:
    /// what a park or a clinic covers.
    pub fn ball(&mut self, net: &Net, sources: &[u32], radius: i64, out: &mut Vec<(u32, i64)>) {
        out.clear();
        self.begin();
        let gen_ = self.generation;
        for &s in sources {
            self.stamp[s as usize] = gen_;
            self.g[s as usize] = 0;
            self.heap.push(Reverse((0, s)));
        }
        while let Some(Reverse((d, n))) = self.heap.pop() {
            if self.closed[n as usize] == gen_ || d > self.g[n as usize] {
                continue;
            }
            self.closed[n as usize] = gen_;
            self.expanded += 1;
            out.push((n, d));
            for &e in &net.nodes[n as usize].edges {
                let edge = &net.edges[e as usize];
                if !edge.alive {
                    continue;
                }
                let m = if edge.a == n { edge.b } else { edge.a };
                let dm = d + edge.len;
                if dm > radius || self.closed[m as usize] == gen_ {
                    continue;
                }
                if self.stamp[m as usize] != gen_ || dm < self.g[m as usize] {
                    self.stamp[m as usize] = gen_;
                    self.g[m as usize] = dm;
                    self.heap.push(Reverse((dm, m)));
                }
            }
        }
    }
}
