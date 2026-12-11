//! The road network: road cells the player draws, and the graph derived from them.
//!
//! A node is a road cell that is not the middle of a straight run: a crossing, a T, a bend or a dead
//! end. An edge is the straight run of road cells between two nodes, with a lane each way. Everything
//! is whole numbers: cells, and micrometres along a lane.

use rwgpuengine_core::rng::Rng;

/// Cells between two parallel roads the "player" draws.
pub const PITCH: i32 = 8;
/// A cell is 8 m, in micrometres.
pub const CELL_UM: i64 = 8_000_000;
/// No node on this cell.
pub const NONE: u32 = u32::MAX;

/// The four directions, in the order every answer prefers them: +x, +y, -x, -y.
pub const DIRS: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

/// Road cells on a square map.
#[derive(Clone)]
pub struct Cells {
    pub side: i32,
    pub road: Vec<bool>,
}

impl Cells {
    pub fn get(&self, c: [i32; 2]) -> bool {
        c[0] >= 0 && c[1] >= 0 && c[0] < self.side && c[1] < self.side && self.road[(c[1] * self.side + c[0]) as usize]
    }

    fn set(&mut self, c: [i32; 2], on: bool) {
        self.road[(c[1] * self.side + c[0]) as usize] = on;
    }

    /// What a player draws on a map of `blocks` x `blocks` blocks: an avenue every fourth line, a
    /// street on every line, and about one street segment in twelve left out (dead ends, Ts, bends).
    pub fn drawn(blocks: i32, seed: u64) -> Cells {
        let side = blocks * PITCH + 1;
        let mut cells = Cells { side, road: vec![false; (side * side) as usize] };
        for y in 0..side {
            for x in 0..side {
                if x % PITCH == 0 || y % PITCH == 0 {
                    cells.set([x, y], true);
                }
            }
        }
        let mut rng = Rng::new(seed);
        // Leave out segments of streets (never of avenues): the cells between two crossings.
        for line in 0..=blocks {
            for seg in 0..blocks {
                for horizontal in [true, false] {
                    if line % 4 == 0 || rng.below(12) != 0 {
                        continue;
                    }
                    for k in 1..PITCH {
                        let along = seg * PITCH + k;
                        let c = if horizontal { [along, line * PITCH] } else { [line * PITCH, along] };
                        cells.set(c, false);
                    }
                }
            }
        }
        cells
    }

    fn mask(&self, c: [i32; 2]) -> u8 {
        let mut m = 0;
        for (i, d) in DIRS.iter().enumerate() {
            if self.get([c[0] + d[0], c[1] + d[1]]) {
                m |= 1 << i;
            }
        }
        m
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub cell: [i32; 2],
    /// Edges at this node, by id.
    pub edges: Vec<u32>,
    /// A traffic light: three or more edges, one of them an avenue.
    pub signal: bool,
}

#[derive(Clone, Debug)]
pub struct Edge {
    pub a: u32,
    pub b: u32,
    /// Length in micrometres.
    pub len: i64,
    pub alive: bool,
    pub arterial: bool,
    pub horizontal: bool,
}

#[derive(Clone)]
pub struct Net {
    pub side: i32,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub version: u64,
}

impl Net {
    /// Derive the graph from the road cells: nodes in cell order, edges in the order found.
    pub fn from_cells(cells: &Cells) -> Net {
        let side = cells.side;
        let mut node_at = vec![NONE; (side * side) as usize];
        let mut nodes = Vec::new();
        for y in 0..side {
            for x in 0..side {
                let c = [x, y];
                if !cells.get(c) {
                    continue;
                }
                let m = cells.mask(c);
                let straight = m == 0b0101 || m == 0b1010;
                if !straight {
                    node_at[(y * side + x) as usize] = nodes.len() as u32;
                    nodes.push(Node { cell: c, edges: Vec::new(), signal: false });
                }
            }
        }
        let mut edges: Vec<Edge> = Vec::new();
        for a in 0..nodes.len() as u32 {
            let start = nodes[a as usize].cell;
            for d in DIRS {
                let mut c = [start[0] + d[0], start[1] + d[1]];
                if !cells.get(c) {
                    continue;
                }
                let mut n = 1;
                while node_at[(c[1] * side + c[0]) as usize] == NONE {
                    c = [c[0] + d[0], c[1] + d[1]];
                    n += 1;
                }
                let b = node_at[(c[1] * side + c[0]) as usize];
                if b <= a {
                    continue;
                }
                let horizontal = d[1] == 0;
                let line = if horizontal { start[1] } else { start[0] };
                let arterial = line % (PITCH * 4) == 0;
                let e = edges.len() as u32;
                edges.push(Edge { a, b, len: i64::from(n) * CELL_UM, alive: true, arterial, horizontal });
                nodes[a as usize].edges.push(e);
                nodes[b as usize].edges.push(e);
            }
        }
        for n in &mut nodes {
            n.edges.sort_unstable();
            n.signal = n.edges.len() >= 3 && n.edges.iter().any(|&e| edges[e as usize].arterial);
        }
        Net { side, nodes, edges, version: 0 }
    }

    pub fn lanes(&self) -> usize {
        self.edges.len() * 2
    }

    /// The lane of edge `e` that leaves node `from`.
    pub fn lane_from(&self, e: u32, from: u32) -> u32 {
        if self.edges[e as usize].a == from { e * 2 } else { e * 2 + 1 }
    }

    pub fn lane_start(&self, lane: u32) -> u32 {
        let e = &self.edges[(lane / 2) as usize];
        if lane % 2 == 0 { e.a } else { e.b }
    }

    pub fn lane_end(&self, lane: u32) -> u32 {
        let e = &self.edges[(lane / 2) as usize];
        if lane % 2 == 0 { e.b } else { e.a }
    }

    pub fn lane_alive(&self, lane: u32) -> bool {
        self.edges[(lane / 2) as usize].alive
    }

    /// Remove a road segment (the player bulldozes it). Its cars are the caller's to move.
    pub fn remove(&mut self, e: u32) {
        self.edges[e as usize].alive = false;
        self.version += 1;
    }

    pub fn restore(&mut self, e: u32) {
        self.edges[e as usize].alive = true;
        self.version += 1;
    }

    /// The other node of edge `e`.
    pub fn other(&self, e: u32, n: u32) -> u32 {
        let e = &self.edges[e as usize];
        if e.a == n { e.b } else { e.a }
    }

    /// A label per node: nodes with the same label are joined by living roads. Labels are the lowest
    /// node id of each part, so they are the same however the parts were found.
    pub fn components(&self, out: &mut Vec<u32>, queue: &mut Vec<u32>) {
        out.clear();
        out.resize(self.nodes.len(), NONE);
        for s in 0..self.nodes.len() as u32 {
            if out[s as usize] != NONE {
                continue;
            }
            out[s as usize] = s;
            queue.clear();
            queue.push(s);
            while let Some(n) = queue.pop() {
                for &e in &self.nodes[n as usize].edges {
                    if !self.edges[e as usize].alive {
                        continue;
                    }
                    let m = self.other(e, n);
                    if out[m as usize] == NONE {
                        out[m as usize] = s;
                        queue.push(m);
                    }
                }
            }
        }
    }

    pub fn manhattan_um(&self, a: u32, b: u32) -> i64 {
        let (p, q) = (self.nodes[a as usize].cell, self.nodes[b as usize].cell);
        i64::from((p[0] - q[0]).abs() + (p[1] - q[1]).abs()) * CELL_UM
    }
}
