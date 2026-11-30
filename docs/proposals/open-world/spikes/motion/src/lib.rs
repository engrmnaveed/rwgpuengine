//! Study spike (not engine code): owned, simple physics for a world off the grid. Cars are
//! boxes that drive, people are circles that walk, buildings are boxes and posts are circles
//! that stop them. Everything happens on the ground plane; height comes from the ground under a
//! body. Written once over [`Real`], so the same code runs on fixed point, `f32` and `f64`.
//!
//! No rule looks at every body: a body asks a grid of cells who is near it.
use ow_shared::district::{self, Plan};
use ow_shared::real::Real;
use rwgpuengine_core::hash::Hasher64;
use rwgpuengine_core::rng::Rng;

pub mod traffic;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Car,
    Walker,
}

#[derive(Clone, Copy, Debug)]
pub struct Body<R> {
    pub kind: Kind,
    pub pos: [R; 2],
    pub vel: [R; 2],
    /// In turns, from +x toward +y.
    pub heading: R,
    /// Height of the ground under it.
    pub z: R,
    /// What its driver wants: forward push (-1..1) and steering (-1..1), or for a walker a
    /// direction in turns and a speed.
    pub want: [R; 2],
    pub hits: u32,
}

/// A wall: a box with level sides. A post: a circle.
#[derive(Clone, Copy, Debug)]
pub struct Wall<R> {
    pub mid: [R; 2],
    pub half: [R; 2],
}

pub struct World<R> {
    pub frame: u64,
    pub rng: Rng,
    pub bodies: Vec<Body<R>>,
    pub walls: Vec<Wall<R>>,
    pub posts: Vec<([R; 2], R)>,
    /// The still things by cell: where each cell's list starts in `wall_ids` and `post_ids`.
    cells: [i32; 2],
    cell: R,
    wall_cells: Vec<[u32; 2]>,
    wall_ids: Vec<u32>,
    post_cells: Vec<[u32; 2]>,
    post_ids: Vec<u32>,
    /// The moving things by cell, made again each step: (cell, body) in order.
    near: Vec<(u32, u32)>,
    near_start: Vec<u32>,
    size: [R; 2],
}

fn v2<R: Real>(x: R, y: R) -> [R; 2] {
    [x, y]
}
fn dot<R: Real>(a: [R; 2], b: [R; 2]) -> R {
    a[0] * b[0] + a[1] * b[1]
}
fn from_f32<R: Real>(v: f32) -> R {
    R::milli((v * 1000.0 + 0.5).floor() as i32)
}

const CAR_HALF: (i32, i32) = (2200, 900);
const WALKER_R: i32 = 300;
const CELL_M: i32 = 8;

impl<R: Real> World<R> {
    /// A district's buildings and posts, with `cars` cars on its streets and `walkers` people on
    /// its pavements.
    pub fn new(plan: &Plan, cars: u32, walkers: u32, seed: u64) -> World<R> {
        let [sx, sy] = plan.size();
        let size = [from_f32::<R>(sx), from_f32::<R>(sy)];
        let cell = R::int(CELL_M);
        let cells = [(sx / CELL_M as f32).ceil() as i32 + 1, (sy / CELL_M as f32).ceil() as i32 + 1];
        let (mut walls, mut posts) = (Vec::new(), Vec::new());
        for by in 0..plan.blocks[1] {
            for bx in 0..plan.blocks[0] {
                for lot in district::lots(plan, bx, by) {
                    let (mid, half) = lot.rect();
                    walls.push(Wall { mid: [from_f32(mid[0]), from_f32(mid[1])], half: [from_f32(half[0]), from_f32(half[1])] });
                }
                // A post every 25.6 m along each side of the block, as the district's lamps stand.
                let lo = plan.block_lo(bx, by);
                let [bw, bh] = plan.block;
                let mut s = 6.4;
                while s < bw {
                    posts.push(([from_f32(lo[0] + s), from_f32(lo[1] - 2.3)], R::milli(160)));
                    posts.push(([from_f32(lo[0] + s), from_f32(lo[1] + bh + 2.3)], R::milli(160)));
                    s += 25.6;
                }
            }
        }
        let n = (cells[0] * cells[1]) as usize;
        let index = |list: &mut dyn Iterator<Item = (u32, [i32; 4])>| {
            let mut per: Vec<Vec<u32>> = vec![Vec::new(); n];
            for (id, [x0, y0, x1, y1]) in list {
                for cy in y0.max(0)..=y1.min(cells[1] - 1) {
                    for cx in x0.max(0)..=x1.min(cells[0] - 1) {
                        per[(cy * cells[0] + cx) as usize].push(id);
                    }
                }
            }
            let (mut starts, mut ids) = (Vec::with_capacity(n), Vec::new());
            for l in per {
                starts.push([ids.len() as u32, l.len() as u32]);
                ids.extend(l);
            }
            (starts, ids)
        };
        let span = |lo: R, hi: R| ((lo / cell).floor_i32(), (hi / cell).floor_i32());
        let (wall_cells, wall_ids) = index(&mut walls.iter().enumerate().map(|(i, w): (usize, &Wall<R>)| {
            let ((x0, x1), (y0, y1)) = (span(w.mid[0] - w.half[0], w.mid[0] + w.half[0]), span(w.mid[1] - w.half[1], w.mid[1] + w.half[1]));
            (i as u32, [x0, y0, x1, y1])
        }));
        let (post_cells, post_ids) = index(&mut posts.iter().enumerate().map(|(i, (p, r)): (usize, &([R; 2], R))| {
            let ((x0, x1), (y0, y1)) = (span(p[0] - *r, p[0] + *r), span(p[1] - *r, p[1] + *r));
            (i as u32, [x0, y0, x1, y1])
        }));
        let mut rng = Rng::new(seed);
        let mut bodies = Vec::new();
        let [px, py] = plan.pitch();
        for k in 0..cars + walkers {
            let car = k < cars;
            // On a street: along x on a street between two rows of blocks, or along y between two columns.
            let along_x = rng.below(2) == 0;
            let lane = if car { 2.0 } else { 5.5 } * if rng.below(2) == 0 { 1.0 } else { -1.0 };
            let (x, y, heading) = if along_x {
                let j = rng.below(plan.blocks[1] + 1) as f32;
                (rng.below((sx * 10.0) as u32) as f32 / 10.0, j * py + lane, if lane < 0.0 { 0 } else { 500 })
            } else {
                let i = rng.below(plan.blocks[0] + 1) as f32;
                (i * px + lane, rng.below((sy * 10.0) as u32) as f32 / 10.0, if lane > 0.0 { 250 } else { 750 })
            };
            bodies.push(Body {
                kind: if car { Kind::Car } else { Kind::Walker },
                pos: [from_f32(x.clamp(1.0, sx - 1.0)), from_f32(y.clamp(1.0, sy - 1.0))],
                vel: [R::zero(), R::zero()],
                heading: R::milli(heading),
                z: R::zero(),
                want: if car { [R::milli(600), R::zero()] } else { [R::milli(heading), R::milli(1400)] },
                hits: 0,
            });
        }
        World { frame: 0, rng, bodies, walls, posts, cells, cell, wall_cells, wall_ids, post_cells, post_ids, near: Vec::new(), near_start: Vec::new(), size }
    }

    fn cell_of(&self, p: [R; 2]) -> (i32, i32) {
        (((p[0] / self.cell).floor_i32()).clamp(0, self.cells[0] - 1), ((p[1] / self.cell).floor_i32()).clamp(0, self.cells[1] - 1))
    }

    /// The ground's height: gentle hills, the same for every number type up to its rounding.
    pub fn ground(&self, p: [R; 2]) -> R {
        // Heights on a 32 m lattice from a whole-number hash, blended between the four around.
        let c = R::int(32);
        let (ix, iy) = ((p[0] / c).floor_i32(), (p[1] / c).floor_i32());
        let (fx, fy) = (p[0] / c - R::int(ix), p[1] / c - R::int(iy));
        let h = |x: i32, y: i32| {
            let mut v = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
            v ^= v >> 15;
            v = v.wrapping_mul(0x2C1B_3C6D);
            R::milli(((v >> 20) % 1500) as i32)
        };
        let top = h(ix, iy) + (h(ix + 1, iy) - h(ix, iy)) * fx;
        let bot = h(ix, iy + 1) + (h(ix + 1, iy + 1) - h(ix, iy + 1)) * fx;
        top + (bot - top) * fy
    }

    pub fn step(&mut self) {
        let dt = R::one() / R::int(60);
        // 1. What each driver and walker wants, drawn again now and then, in body order.
        if self.frame.is_multiple_of(40) {
            for b in &mut self.bodies {
                match b.kind {
                    Kind::Car => b.want = [R::milli(self.rng.range_i32(-300, 1000)), R::milli(self.rng.range_i32(-1000, 1000))],
                    Kind::Walker => b.want = [R::milli(self.rng.range_i32(0, 999)), R::milli(self.rng.range_i32(600, 1800))],
                }
            }
        }
        // 2. Move.
        for b in &mut self.bodies {
            match b.kind {
                Kind::Car => {
                    let (s, c) = b.heading.sin_cos_turns();
                    let (fwd, left) = (v2(c, s), v2(-s, c));
                    let mut vf = dot(b.vel, fwd);
                    let vl = dot(b.vel, left) * R::milli(800);
                    vf = (vf + (b.want[0] * R::int(6) - vf * R::milli(150)) * dt).clamp(R::int(-8), R::int(28));
                    // Steering turns the car as it rolls, less at speed.
                    let yaw = b.want[1] * R::milli(90) * vf / (R::one() + vf.abs() * R::milli(80));
                    b.heading = b.heading + yaw * dt;
                    b.heading = b.heading - R::int(b.heading.floor_i32());
                    b.vel = [fwd[0] * vf + left[0] * vl, fwd[1] * vf + left[1] * vl];
                }
                Kind::Walker => {
                    let (s, c) = b.want[0].sin_cos_turns();
                    let k = R::milli(300);
                    b.vel = [b.vel[0] + (c * b.want[1] - b.vel[0]) * k, b.vel[1] + (s * b.want[1] - b.vel[1]) * k];
                    b.heading = b.want[0];
                }
            }
            b.pos = [(b.pos[0] + b.vel[0] * dt).clamp(R::one(), self.size[0] - R::one()), (b.pos[1] + b.vel[1] * dt).clamp(R::one(), self.size[1] - R::one())];
        }
        // 3. Who is near whom: bodies sorted by cell, then by number.
        self.near.clear();
        for (i, b) in self.bodies.iter().enumerate() {
            let (cx, cy) = self.cell_of(b.pos);
            self.near.push(((cy * self.cells[0] + cx) as u32, i as u32));
        }
        self.near.sort_unstable();
        let n_cells = (self.cells[0] * self.cells[1]) as usize;
        self.near_start.clear();
        self.near_start.resize(n_cells + 1, 0);
        for &(c, _) in &self.near {
            self.near_start[c as usize + 1] += 1;
        }
        for c in 0..n_cells {
            self.near_start[c + 1] += self.near_start[c];
        }
        // 4. Push apart, twice: still things first, then each pair of moving things once.
        for _ in 0..2 {
            for i in 0..self.bodies.len() {
                let (cx, cy) = self.cell_of(self.bodies[i].pos);
                for ny in (cy - 1).max(0)..=(cy + 1).min(self.cells[1] - 1) {
                    for nx in (cx - 1).max(0)..=(cx + 1).min(self.cells[0] - 1) {
                        let c = (ny * self.cells[0] + nx) as usize;
                        let [start, len] = self.wall_cells[c];
                        for k in start..start + len {
                            let w = self.walls[self.wall_ids[k as usize] as usize];
                            if let Some((n, depth)) = touch(&self.bodies[i], &Shape::Box { mid: w.mid, half: w.half, axis: [R::one(), R::zero()] }) {
                                push(&mut self.bodies[i], n, depth);
                            }
                        }
                        let [start, len] = self.post_cells[c];
                        for k in start..start + len {
                            let (p, r) = self.posts[self.post_ids[k as usize] as usize];
                            if let Some((n, depth)) = touch(&self.bodies[i], &Shape::Circle { mid: p, r }) {
                                push(&mut self.bodies[i], n, depth);
                            }
                        }
                    }
                }
            }
            for i in 0..self.bodies.len() {
                let (cx, cy) = self.cell_of(self.bodies[i].pos);
                for ny in (cy - 1).max(0)..=(cy + 1).min(self.cells[1] - 1) {
                    for nx in (cx - 1).max(0)..=(cx + 1).min(self.cells[0] - 1) {
                        let c = (ny * self.cells[0] + nx) as usize;
                        for k in self.near_start[c]..self.near_start[c + 1] {
                            let j = self.near[k as usize].1 as usize;
                            if j <= i {
                                continue;
                            }
                            let other = shape_of(&self.bodies[j]);
                            if let Some((n, depth)) = touch(&self.bodies[i], &other) {
                                // A car moves a person; two of a kind share the push.
                                let (a, b) = match (self.bodies[i].kind, self.bodies[j].kind) {
                                    (Kind::Car, Kind::Walker) => (R::milli(100), R::milli(900)),
                                    (Kind::Walker, Kind::Car) => (R::milli(900), R::milli(100)),
                                    _ => (R::milli(500), R::milli(500)),
                                };
                                push(&mut self.bodies[i], n, depth * a);
                                push(&mut self.bodies[j], [-n[0], -n[1]], depth * b);
                            }
                        }
                    }
                }
            }
        }
        for i in 0..self.bodies.len() {
            let z = self.ground(self.bodies[i].pos);
            self.bodies[i].z = z;
        }
        self.frame += 1;
    }

    pub fn hash(&self) -> u64 {
        let mut h = Hasher64::new();
        h.u64(self.frame);
        for b in &self.bodies {
            for v in [b.pos[0], b.pos[1], b.vel[0], b.vel[1], b.heading, b.z] {
                h.u64(v.bits());
            }
        }
        h.finish()
    }

    pub fn hits(&self) -> u64 {
        self.bodies.iter().map(|b| b.hits as u64).sum()
    }
}

enum Shape<R> {
    Circle { mid: [R; 2], r: R },
    /// A box turned so that `axis` is its long direction (of unit length).
    Box { mid: [R; 2], half: [R; 2], axis: [R; 2] },
}

fn shape_of<R: Real>(b: &Body<R>) -> Shape<R> {
    match b.kind {
        Kind::Walker => Shape::Circle { mid: b.pos, r: R::milli(WALKER_R) },
        Kind::Car => {
            let (s, c) = b.heading.sin_cos_turns();
            Shape::Box { mid: b.pos, half: [R::milli(CAR_HALF.0), R::milli(CAR_HALF.1)], axis: [c, s] }
        }
    }
}

/// If the body overlaps the shape: the direction to push the body out along (unit length) and
/// how deep it is in.
fn touch<R: Real>(b: &Body<R>, other: &Shape<R>) -> Option<([R; 2], R)> {
    match (shape_of(b), other) {
        (Shape::Circle { mid: a, r: ra }, Shape::Circle { mid: c, r: rb }) => {
            let d = [a[0] - c[0], a[1] - c[1]];
            let (d2, r) = (dot(d, d), ra + *rb);
            if d2 >= r * r {
                return None;
            }
            let len = d2.sqrt();
            if len <= R::milli(1) {
                return Some(([R::one(), R::zero()], r));
            }
            Some(([d[0] / len, d[1] / len], r - len))
        }
        (Shape::Circle { mid, r }, Shape::Box { mid: bm, half, axis }) => circle_box(mid, r, *bm, *half, *axis),
        (Shape::Box { mid, half, axis }, Shape::Circle { mid: cm, r }) => circle_box(*cm, *r, mid, half, axis).map(|(n, d)| ([-n[0], -n[1]], d)),
        (Shape::Box { mid: am, half: ah, axis: ax }, Shape::Box { mid: bm, half: bh, axis: bx }) => {
            // Four directions to test: each box's two. The shallowest overlap is the way out.
            let (ay, by) = ([-ax[1], ax[0]], [-bx[1], bx[0]]);
            let d = [am[0] - bm[0], am[1] - bm[1]];
            let mut best: Option<([R; 2], R)> = None;
            for n in [ax, ay, *bx, by] {
                let ra = (dot(ax, n) * ah[0]).abs() + (dot(ay, n) * ah[1]).abs();
                let rb = (dot(*bx, n) * bh[0]).abs() + (dot(by, n) * bh[1]).abs();
                let dist = dot(d, n);
                let depth = ra + rb - dist.abs();
                if depth <= R::zero() {
                    return None;
                }
                if best.is_none_or(|(_, bd)| depth < bd) {
                    best = Some((if dist < R::zero() { [-n[0], -n[1]] } else { n }, depth));
                }
            }
            best
        }
    }
}

fn circle_box<R: Real>(c: [R; 2], r: R, bm: [R; 2], half: [R; 2], axis: [R; 2]) -> Option<([R; 2], R)> {
    let side = [-axis[1], axis[0]];
    let d = [c[0] - bm[0], c[1] - bm[1]];
    let (lx, ly) = (dot(d, axis), dot(d, side));
    let (qx, qy) = (lx.clamp(-half[0], half[0]), ly.clamp(-half[1], half[1]));
    let (ex, ey) = (lx - qx, ly - qy);
    let d2 = ex * ex + ey * ey;
    if d2 >= r * r {
        return None;
    }
    let world = |x: R, y: R| [axis[0] * x + side[0] * y, axis[1] * x + side[1] * y];
    if d2 > R::milli(1) * R::milli(1) {
        let len = d2.sqrt();
        return Some((world(ex / len, ey / len), r - len));
    }
    // The centre is inside the box: out through the nearest side.
    let (dx, dy) = (half[0] - lx.abs(), half[1] - ly.abs());
    if dx < dy {
        Some((world(if lx < R::zero() { -R::one() } else { R::one() }, R::zero()), dx + r))
    } else {
        Some((world(R::zero(), if ly < R::zero() { -R::one() } else { R::one() }), dy + r))
    }
}

fn push<R: Real>(b: &mut Body<R>, n: [R; 2], depth: R) {
    b.pos = [b.pos[0] + n[0] * depth, b.pos[1] + n[1] * depth];
    // Lose the speed into the thing, and bounce a little.
    let into = dot(b.vel, n);
    if into < R::zero() {
        let k = into * R::milli(1200);
        b.vel = [b.vel[0] - n[0] * k, b.vel[1] - n[1] * k];
    }
    b.hits += 1;
}

/// Runs a scene and returns its state hash. `kind`: 0 fixed point, 1 `f32`, 2 `f64`.
pub fn run(kind: u32, cars: u32, walkers: u32, blocks: [u32; 2], steps: u32) -> (u64, u64) {
    fn go<R: Real>(cars: u32, walkers: u32, blocks: [u32; 2], steps: u32) -> (u64, u64) {
        let mut w = World::<R>::new(&Plan::city(blocks), cars, walkers, 20_261_130);
        for _ in 0..steps {
            w.step();
        }
        (w.hash(), w.hits())
    }
    match kind {
        0 => go::<ow_shared::real::Fx>(cars, walkers, blocks, steps),
        1 => go::<f32>(cars, walkers, blocks, steps),
        _ => go::<f64>(cars, walkers, blocks, steps),
    }
}

/// For the wasm build (no imports): the state hash of a scene.
#[unsafe(no_mangle)]
pub extern "C" fn motion_hash(kind: u32, cars: u32, walkers: u32, bx: u32, by: u32, steps: u32) -> u64 {
    run(kind, cars, walkers, [bx, by], steps).0
}

/// For the wasm build: the state hash of the traffic scene.
#[unsafe(no_mangle)]
pub extern "C" fn traffic_hash(bx: u32, by: u32, cars: u32, people: u32, steps: u32) -> u64 {
    traffic::run(bx, by, cars, people, steps).0
}
