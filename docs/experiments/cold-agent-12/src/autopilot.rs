//! Writes the long playtests by playing them. A courier who walks every job
//! and waits at the crossings (`shift_careful`), and one who drives every job
//! flat out and parks in the lane (`shift_reckless`). Each plays the main
//! scene in a session, keys only, and writes what it pressed as a playtest's
//! `[[input]]` tables; `cargo run -- test .` then replays the keys, natively
//! and in wasm32, and checks what the night came to.
//!
//! cargo test --lib write_playtests -- --ignored --nocapture

use rwgpuengine::math::atan2_deg;
use rwgpuengine::testing::TestWorld;
use rwgpuengine::{Action, ActionSet, Session};

use crate::town;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

pub fn session() -> Session {
    let scene = std::fs::read_to_string(format!("{ROOT}/scenes/main.toml")).unwrap();
    TestWorld::new(&scene).template("open-world").prefabs_from(ROOT).start(crate::game())
}

/// The keys of every step, as a player pressed them.
#[derive(Default)]
pub struct Tape {
    pub steps: Vec<(bool, ActionSet)>,
}

impl Tape {
    /// One step of `s` with `down` held and Confirm pressed if `confirm`.
    pub fn step(&mut self, s: &mut Session, confirm: bool, down: &[Action]) {
        let mut li = Default::default();
        if false {
            s.step(&li);
        }
        let mut d = ActionSet::EMPTY;
        for a in down {
            d.insert(*a);
        }
        let mut p = ActionSet::EMPTY;
        if confirm {
            p.insert(Action::Confirm);
            d.insert(Action::Confirm);
        }
        // An action that goes down this step is pressed this step.
        if let Some((_, before)) = self.steps.last() {
            for a in down {
                if !before.contains(*a) {
                    p.insert(*a);
                }
            }
        } else {
            for a in down {
                p.insert(*a);
            }
        }
        li.pressed = p;
        li.down = d;
        s.step(&li);
        self.steps.push((confirm, d));
    }

    /// The tape as `[[input]]` tables: a `hold` for each run of a direction
    /// held down, a `press` for each Confirm.
    pub fn toml(&self) -> String {
        let mut out = String::new();
        let mut tables: Vec<(usize, String)> = Vec::new();
        for (name, a) in [("up", Action::Up), ("down", Action::Down), ("left", Action::Left), ("right", Action::Right)] {
            let mut start = None;
            for (f, (_, d)) in self.steps.iter().enumerate() {
                let on = d.contains(a);
                match (on, start) {
                    (true, None) => start = Some(f),
                    (false, Some(s0)) => {
                        tables.push((s0, format!("[[input]]\nframe = {s0}\nhold = \"{name}\"\nfor = {}\n", f - s0)));
                        start = None;
                    }
                    _ => {}
                }
            }
            if let Some(s0) = start {
                tables.push((s0, format!("[[input]]\nframe = {s0}\nhold = \"{name}\"\nfor = {}\n", self.steps.len() - s0)));
            }
        }
        for (f, (c, _)) in self.steps.iter().enumerate() {
            if *c {
                tables.push((f, format!("[[input]]\nframe = {f}\npress = \"confirm\"\n")));
            }
        }
        tables.sort_by_key(|t| t.0);
        for (_, t) in tables {
            out.push('\n');
            out.push_str(&t);
        }
        out
    }
}

/// What the autopilot reads of the world.
pub struct View<'a> {
    pub s: &'a Session,
}

impl View<'_> {
    pub fn id(&self, name: &str) -> u32 {
        self.s.lookup(name).unwrap()
    }
    pub fn at(&self, name: &str) -> [f64; 2] {
        let e = &self.s.world.entities[self.id(name) as usize];
        let a = e.free.as_ref().unwrap().at;
        [a[0], a[1]]
    }
    pub fn heading(&self, name: &str) -> f64 {
        self.s.world.entities[self.id(name) as usize].free.as_ref().unwrap().heading
    }
    pub fn speed(&self, name: &str) -> f64 {
        let v = self.s.world.entities[self.id(name) as usize].body.as_ref().unwrap().velocity;
        (v[0] * v[0] + v[1] * v[1]).sqrt()
    }
    pub fn prop(&self, name: &str, prop: &str) -> rwgpuengine::PropValue {
        self.s.world.entities[self.id(name) as usize].props.get(prop).cloned().unwrap()
    }
    pub fn int(&self, name: &str, prop: &str) -> i64 {
        match self.prop(name, prop) {
            rwgpuengine::PropValue::Int(i) => i,
            _ => 0,
        }
    }
    pub fn text(&self, name: &str, prop: &str) -> String {
        match self.prop(name, prop) {
            rwgpuengine::PropValue::Str(t) => t,
            _ => String::new(),
        }
    }
    pub fn flag(&self, name: &str, prop: &str) -> bool {
        matches!(self.prop(name, prop), rwgpuengine::PropValue::Bool(true))
    }
    pub fn number(&self, name: &str, prop: &str) -> f64 {
        self.prop(name, prop).as_num().unwrap_or(0.0)
    }
    /// The light the job asks for now, and its lot.
    pub fn target(&self) -> Option<(usize, [f64; 2])> {
        let stage = self.text("shift", "stage");
        let lot = match stage.as_str() {
            "fetch" => self.int("shift", "from_lot"),
            "deliver" => self.int("shift", "to_lot"),
            _ => return None,
        } as usize;
        let d = self.s.world.district.as_ref().unwrap();
        Some((lot, town::light_point(&d.lots[lot])))
    }
}

pub fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn wrap180(d: f64) -> f64 {
    let mut d = d % 360.0;
    if d > 180.0 {
        d -= 360.0;
    }
    if d < -180.0 {
        d += 360.0;
    }
    d
}

// ------------------------------------------------------------------ the map

/// Walking lines are this far from a street's centre: on the pavement, clear
/// of the lamps and trees at 4.7 to 4.9 m and of the people at 5.65 m.
pub const WALKWAY: f64 = 6.3;
/// What the planner keeps clear of walls and posts.
pub const PAD: f64 = 0.5;

/// The open ground the autopilot plans on: blocks and posts are in the way.
pub struct Map {
    pub px: f64,
    pub py: f64,
    pub nx: u32,
    pub ny: u32,
    pub rects: Vec<([f64; 2], [f64; 2])>,
    pub posts: Vec<([f64; 2], f64)>,
}

impl Map {
    pub fn of(s: &Session) -> Map {
        let d = s.world.district.as_ref().unwrap();
        let g = town::Grid::of(d);
        let mut rects = Vec::new();
        for by in 0..g.ny {
            for bx in 0..g.nx {
                let lo = d.def.block_lo(bx, by);
                rects.push((lo, [lo[0] + d.def.block[0], lo[1] + d.def.block[1]]));
            }
        }
        // The depot, the car's place in the yard, the quay wall.
        rects.push(([283.0, 443.0], [299.0, 452.0]));
        rects.push(([0.0, 454.0], [545.0, 470.0]));
        let posts = d.posts.iter().map(|p| (p.at, p.radius)).collect();
        Map { px: g.px, py: g.py, nx: g.nx, ny: g.ny, rects, posts }
    }

    fn ok(&self, p: [f64; 2]) -> bool {
        p[0] > 0.6 && p[0] < 543.9 && p[1] > 0.6 && p[1] < 453.0
    }

    /// Can the courier walk straight from a to b?
    pub fn clear(&self, a: [f64; 2], b: [f64; 2], pad: f64) -> bool {
        for (lo, hi) in &self.rects {
            let (lo, hi) = ([lo[0] - pad, lo[1] - pad], [hi[0] + pad, hi[1] + pad]);
            let inside = a[0] > lo[0] && a[0] < hi[0] && a[1] > lo[1] && a[1] < hi[1];
            if inside {
                // Starting too near: fine if the walk leaves it at once.
                let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
                let step = [a[0] + (b[0] - a[0]) * 0.02, a[1] + (b[1] - a[1]) * 0.02];
                if dist(step, mid) > dist(a, mid) && !seg_hits_rect(step, b, lo, hi) {
                    continue;
                }
                if dist(step, mid) > dist(a, mid) {
                    continue;
                }
                return false;
            }
            if seg_hits_rect(a, b, lo, hi) {
                return false;
            }
        }
        for (c, r) in &self.posts {
            // A walk that starts too near and goes away from it is fine.
            let away = dist(a, *c) < r + pad && (b[0] - a[0]) * (a[0] - c[0]) + (b[1] - a[1]) * (a[1] - c[1]) >= 0.0;
            if !away && seg_dist(a, b, *c) < r + pad {
                return false;
            }
        }
        true
    }

    /// The map with the car where it stands now, as a box in the way.
    pub fn with_car(&self, s: &Session) -> Map {
        let v = View { s };
        let c = v.at("car");
        let (sn, cs) = rwgpuengine::math::sin_cos_deg64(v.heading("car"));
        let half = [1.9 * cs.abs() + 0.85 * sn.abs(), 1.9 * sn.abs() + 0.85 * cs.abs()];
        let mut m = Map { px: self.px, py: self.py, nx: self.nx, ny: self.ny, rects: self.rects.clone(), posts: self.posts.clone() };
        m.rects.push(([c[0] - half[0], c[1] - half[1]], [c[0] + half[0], c[1] + half[1]]));
        m
    }

    /// Is p on a carriageway?
    pub fn in_road(&self, p: [f64; 2]) -> bool {
        let fy = p[1] / self.py;
        let fx = p[0] / self.px;
        ((fy - fy.round()).abs() * self.py) < 4.3 || ((fx - fx.round()).abs() * self.px) < 4.3
    }

    /// Metres of the straight walk from a to b that are on a carriageway.
    pub fn road_len(&self, a: [f64; 2], b: [f64; 2]) -> f64 {
        let len = dist(a, b);
        let n = (len / 0.5).ceil().max(1.0) as usize;
        let inside = (0..n).filter(|i| {
            let t = (*i as f64 + 0.5) / n as f64;
            self.in_road([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])
        });
        inside.count() as f64 * len / n as f64
    }

    /// The corners of the walkways around every crossing.
    pub fn nodes(&self) -> Vec<[f64; 2]> {
        let mut v = Vec::new();
        for iy in 0..=self.ny {
            for ix in 0..=self.nx {
                for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let p = [ix as f64 * self.px + sx * WALKWAY, iy as f64 * self.py + sy * WALKWAY];
                    if self.ok(p) {
                        v.push(p);
                    }
                }
            }
        }
        v
    }

    /// A walk from a to b along the pavements, as points to walk to in turn.
    pub fn walk(&self, a: [f64; 2], b: [f64; 2]) -> Vec<[f64; 2]> {
        for pad in [PAD, 0.35, 0.2] {
            if let Some(p) = self.walk_with(a, b, pad) {
                return p;
            }
        }
        vec![b]
    }

    fn walk_with(&self, a: [f64; 2], b: [f64; 2], pad: f64) -> Option<Vec<[f64; 2]>> {
        if self.clear(a, b, pad) && self.road_len(a, b) <= 9.5 {
            return Some(vec![b]);
        }
        let mut pts = vec![a, b];
        pts.extend(self.nodes());
        let n = pts.len();
        let mut best = vec![f64::INFINITY; n];
        let mut prev = vec![usize::MAX; n];
        let mut done = vec![false; n];
        best[0] = 0.0;
        loop {
            let mut u = usize::MAX;
            for i in 0..n {
                if !done[i] && best[i].is_finite() && (u == usize::MAX || best[i] < best[u]) {
                    u = i;
                }
            }
            if u == usize::MAX || u == 1 {
                break;
            }
            done[u] = true;
            for v in 0..n {
                if done[v] {
                    continue;
                }
                let d = dist(pts[u], pts[v]);
                if d > 100.0 || best[u] + d >= best[v] {
                    continue;
                }
                // Between corners, along a pavement or straight over a street;
                // never along a carriageway.
                let aligned = (pts[u][0] - pts[v][0]).abs() < 0.5 || (pts[u][1] - pts[v][1]).abs() < 0.5;
                if u > 1 && v > 1 && !aligned {
                    continue;
                }
                let road = self.road_len(pts[u], pts[v]);
                if road > if u <= 1 || v <= 1 { 12.0 } else { 9.5 } {
                    continue;
                }
                let d = d + 2.0 * road;
                if best[u] + d >= best[v] {
                    continue;
                }
                if self.clear(pts[u], pts[v], if u == 0 { pad } else { PAD }) {
                    best[v] = best[u] + d;
                    prev[v] = u;
                }
            }
        }
        if !best[1].is_finite() {
            return None;
        }
        let mut path = vec![b];
        let mut i = 1;
        while prev[i] != 0 {
            i = prev[i];
            path.push(pts[i]);
        }
        path.reverse();
        Some(path)
    }
}

fn seg_hits_rect(a: [f64; 2], b: [f64; 2], lo: [f64; 2], hi: [f64; 2]) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for k in 0..2 {
        let d = b[k] - a[k];
        if d.abs() < 1e-12 {
            if a[k] < lo[k] || a[k] > hi[k] {
                return false;
            }
        } else {
            let (mut ta, mut tb) = ((lo[k] - a[k]) / d, (hi[k] - a[k]) / d);
            if ta > tb {
                std::mem::swap(&mut ta, &mut tb);
            }
            t0 = t0.max(ta);
            t1 = t1.min(tb);
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

fn seg_dist(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 < 1e-12 { 0.0 } else { (((c[0] - a[0]) * ab[0] + (c[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0) };
    dist([a[0] + ab[0] * t, a[1] + ab[1] * t], c)
}

/// The point on the walkway in front of a light: 1.3 m further from the
/// street than the light, so within reach of it.
pub fn walkway_point(s: &Session, lot: usize) -> [f64; 2] {
    let d = s.world.district.as_ref().unwrap();
    let l = &d.lots[lot];
    let t = town::light_point(l);
    let o = town::outward(l.facing);
    [t[0] - 1.3 * o[0], t[1] - 1.3 * o[1]]
}

// ------------------------------------------------------------------ walking

/// The keys that walk the courier toward `goal`: turn toward it, and go
/// forward once it is ahead.
pub fn walk_keys(v: &View, goal: [f64; 2]) -> Vec<Action> {
    let p = v.at("courier");
    let aim = v.number("courier", "aim");
    let want = atan2_deg(goal[1] - p[1], goal[0] - p[0]);
    let err = wrap180(want - aim);
    let mut keys = Vec::new();
    if err > 2.0 {
        keys.push(Action::Right);
    } else if err < -2.0 {
        keys.push(Action::Left);
    }
    if err.abs() < 12.0 {
        keys.push(Action::Up);
    }
    keys
}

/// Is the walk from a to b about to step into a carriageway with a street
/// car near? Then a careful courier waits on the kerb.
pub fn must_wait(s: &Session, map: &Map, a: [f64; 2], b: [f64; 2]) -> bool {
    let in_road = |p: [f64; 2]| map.in_road(p);
    if in_road(a) {
        return false;
    }
    // The first point of the walk (within 3 m) that is in the road.
    let len = dist(a, b).max(1e-9);
    let reach = len.min(3.0);
    let mut entry = None;
    let mut t = 0.25;
    while t <= reach {
        let p = [a[0] + (b[0] - a[0]) * t / len, a[1] + (b[1] - a[1]) * t / len];
        if in_road(p) {
            entry = Some(p);
            break;
        }
        t += 0.25;
    }
    let Some(p) = entry else { return false };
    let tw = s.world.traffic.as_ref().unwrap();
    let d = s.world.district.as_ref().unwrap();
    tw.cars.iter().filter(|c| c.handed_over.is_none()).any(|c| {
        let lane = &d.lanes[c.lane as usize];
        let q = lane.point_at(c.s);
        let ahead = (p[0] - q[0]) * lane.dir[0] + (p[1] - q[1]) * lane.dir[1];
        let gap = dist(q, p);
        gap < 9.0 || (gap < 50.0 && ahead > -2.0)
    })
}

// ------------------------------------------------------------------ driving

/// The lane a car keeps along a street, by the way it goes (traffic keeps
/// left): east (+x) on -2 m, west on +2 m, south (+y) on +2 m, north (-y)
/// on -2 m from the centre line.
pub fn drive_route(map: &Map, from: [f64; 2], to: [f64; 2]) -> Vec<[f64; 2]> {
    let cross = |p: [f64; 2]| {
        [
            (p[0] / map.px).round().clamp(0.0, map.nx as f64) as i64,
            (p[1] / map.py).round().clamp(0.0, map.ny as f64) as i64,
        ]
    };
    let a = cross(from);
    let b = cross(to);
    let mut pts = Vec::new();
    let c = |ix: i64, iy: i64| [ix as f64 * map.px, iy as f64 * map.py];
    // By the inner streets: the edge streets are half outside the quarter.
    let inner = |v: i64, n: u32| v.clamp(1, n as i64 - 1);
    pts.push(c(a[0], a[1]));
    let (mut x, mut y) = (inner(a[0], map.nx), inner(a[1], map.ny));
    if [x, y] != a {
        // Onto the inner street along the edge street.
        if x != a[0] && y != a[1] {
            pts.push(c(x, a[1]));
        }
        pts.push(c(x, y));
    }
    let bx = inner(b[0], map.nx);
    let by = inner(b[1], map.ny);
    while y != by {
        y += (by - y).signum();
        pts.push(c(x, y));
    }
    while x != bx {
        x += (bx - x).signum();
        pts.push(c(x, y));
    }
    if [x, y] != b {
        pts.push(c(b[0], b[1]));
    }
    // Each leg along its lane: in after the crossing it leaves, out before
    // the crossing it reaches; then the last leg toward the stop.
    let lane = |dir: [f64; 2]| -> [f64; 2] {
        if dir[0].abs() > dir[1].abs() {
            if dir[0] > 0.0 { [0.0, -2.0] } else { [0.0, 2.0] }
        } else if dir[1] < 0.0 {
            [-2.0, 0.0]
        } else {
            [2.0, 0.0]
        }
    };
    let mut out = Vec::new();
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let n = dist(a, b).max(1e-9);
        let dir = [(b[0] - a[0]) / n, (b[1] - a[1]) / n];
        let l = lane(dir);
        out.push([a[0] + dir[0] * 9.0 + l[0], a[1] + dir[1] * 9.0 + l[1]]);
        out.push([b[0] - dir[0] * 9.0 + l[0], b[1] - dir[1] * 9.0 + l[1]]);
    }
    let last = *pts.last().unwrap();
    let along = if (to[0] - last[0]).abs() > (to[1] - last[1]).abs() {
        [(to[0] - last[0]).signum(), 0.0]
    } else {
        [0.0, (to[1] - last[1]).signum()]
    };
    let l = lane(along);
    out.push([last[0] + along[0] * 9.0 + l[0], last[1] + along[1] * 9.0 + l[1]]);
    out.push(to);
    // The outer half of an edge street lies past the quarter's edge: keep to
    // the inner lane there, whichever way it runs.
    for p in &mut out {
        if p[0] < 1.5 {
            p[0] += 4.0;
        }
        if p[1] < 1.5 {
            p[1] += 4.0;
        }
        if p[0] > 543.0 {
            p[0] -= 4.0;
        }
    }
    out
}

/// Where the car stops for a door: in the lane on the door's side of its
/// street, beside the door.
pub fn park_point(s: &Session, lot: usize) -> [f64; 2] {
    let d = s.world.district.as_ref().unwrap();
    let l = &d.lots[lot];
    let o = town::outward(l.facing);
    // The door is 5.8 m from the street's centre: the lane is 2 m from it.
    [l.door[0] + 3.8 * o[0], l.door[1] + 3.8 * o[1]]
}

/// A driver following a route as a line: toward a point a few metres ahead
/// on it, flat out on the straight, slowing for corners, braking to stop at
/// its end, and backing out when stuck.
pub struct Driver {
    pub route: Vec<[f64; 2]>,
    pub leg: usize,
    pub stuck: i64,
    pub slow: u64,
    pub top: f64,
    pub mark: [f64; 2],
    pub replan: bool,
    pub turning: bool,
}

impl Driver {
    pub fn new(route: Vec<[f64; 2]>, top: f64) -> Driver {
        Driver { route, leg: 0, stuck: 0, slow: 0, top, mark: [f64::NAN; 2], replan: false, turning: false }
    }

    pub fn end(&self) -> [f64; 2] {
        *self.route.last().unwrap()
    }

    pub fn keys(&mut self, v: &View, frame: u64) -> Vec<Action> {
        let p = v.at("car");
        let h = v.heading("car");
        let sp = v.speed("car");
        let r = &self.route;
        // Move on along the route past the legs already driven.
        while self.leg + 1 < r.len() {
            let (a, b) = (r[self.leg], r[self.leg + 1]);
            let ab = [b[0] - a[0], b[1] - a[1]];
            let l2 = (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-9);
            let t = ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2;
            if t >= 1.0 && self.leg + 2 < r.len() { self.leg += 1 } else { break }
        }
        let i = self.leg.min(r.len().saturating_sub(2));
        let (a, b) = (r[i], r[(i + 1).min(r.len() - 1)]);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let l = (ab[0] * ab[0] + ab[1] * ab[1]).sqrt().max(1e-9);
        let t = ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l;
        // The point ahead: along this leg, then the next.
        let mut ahead = t.max(0.0) + 4.0 + 0.5 * sp;
        let target;
        let (mut j, mut from) = (i, a);
        loop {
            let to = r[(j + 1).min(r.len() - 1)];
            let seg = dist(from, to);
            if ahead <= seg || j + 2 >= r.len() {
                let k = (ahead / seg.max(1e-9)).min(1.0);
                target = [from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k];
                break;
            }
            ahead -= seg;
            j += 1;
            from = to;
        }
        let want = atan2_deg(target[1] - p[1], target[0] - p[0]);
        let err = wrap180(want - h);
        let stunned = (frame as i64) < v.int("car", "stun_until");
        if self.stuck > 0 {
            self.stuck -= 1;
            // Backing up, the steering turns the nose the other way.
            return vec![Action::Down, if err > 0.0 { Action::Left } else { Action::Right }];
        }
        // Stuck: hardly moved in 40 steps, not shaken, not at the end.
        if stunned || dist(p, self.end()) < 3.0 || self.mark[0].is_nan() || dist(p, self.mark) >= 0.6 {
            self.mark = p;
            self.slow = 0;
        } else {
            self.slow += 1;
        }
        if self.slow > 40 {
            self.slow = 0;
            self.stuck = 70;
            self.replan = true;
        }
        // Facing away from the way: back round (a three-point turn).
        if err.abs() > 110.0 && sp < 3.0 {
            self.turning = true;
        }
        if self.turning && err.abs() < 60.0 {
            self.turning = false;
        }
        if self.turning {
            return vec![Action::Down, if err > 0.0 { Action::Left } else { Action::Right }];
        }
        let mut keys = Vec::new();
        if err > 3.0 {
            keys.push(Action::Right);
        } else if err < -3.0 {
            keys.push(Action::Left);
        }
        // How fast: the top on the straight, slow for a corner, stop at the end.
        let to_end = dist(p, self.end());
        let corner = (i + 2 < r.len()).then(|| {
            let c = r[i + 1];
            let n = r[i + 2];
            let turn = wrap180(atan2_deg(n[1] - c[1], n[0] - c[0]) - atan2_deg(c[1] - a[1], c[0] - a[0])).abs();
            (turn, dist(p, c))
        });
        let mut aim_speed = self.top;
        if let Some((turn, d)) = corner
            && turn > 40.0
            && d < 25.0
        {
            aim_speed = aim_speed.min(5.5);
        }
        if err.abs() > 45.0 {
            aim_speed = aim_speed.min(4.0);
        }
        if i + 2 >= r.len() {
            aim_speed = aim_speed.min((to_end * 2.0 * 8.0).sqrt() * 0.7);
        }
        if sp < aim_speed - 0.5 {
            keys.push(Action::Up);
        } else if sp > aim_speed + 1.0 {
            keys.push(Action::Down);
        }
        keys
    }
}

// ------------------------------------------------------------------ the runs

pub struct Night {
    pub tape: Tape,
    pub s: Session,
}

/// A courier walking a planned way: each leg followed as a line, toward a
/// point 2.5 m ahead on it, so the walk keeps to the pavement.
pub struct Walker {
    pub goal: [f64; 2],
    pub from: [f64; 2],
    pub plan: Vec<[f64; 2]>,
    pub last_progress: (u64, f64),
    pub dodge: u64,
    pub careful: bool,
}

impl Walker {
    pub fn new() -> Walker {
        Walker { goal: [f64::NAN; 2], from: [0.0; 2], plan: Vec::new(), last_progress: (0, f64::INFINITY), dodge: 0, careful: true }
    }

    pub fn keys(&mut self, s: &Session, map: &Map, goal: [f64; 2]) -> Vec<Action> {
        let v = View { s };
        let here = v.at("courier");
        if dist(goal, self.goal) > 0.5 || self.plan.is_empty() {
            self.goal = goal;
            self.from = here;
            let to_car = dist(goal, View { s }.at("car")) < 0.5;
            self.plan = if to_car { map.walk(here, goal) } else { map.with_car(s).walk(here, goal) };
            self.last_progress = (s.frame(), f64::INFINITY);
        }
        while self.plan.len() > 1 && dist(here, self.plan[0]) < 0.4 {
            self.from = self.plan.remove(0);
            self.last_progress = (s.frame(), f64::INFINITY);
        }
        let wp = self.plan[0];
        let d = dist(here, wp);
        if d < self.last_progress.1 - 0.8 {
            self.last_progress = (s.frame(), d);
        }
        if self.dodge > 0 {
            self.dodge -= 1;
            if self.dodge == 0 {
                self.plan.clear();
            }
            return vec![Action::Right, Action::Up];
        }
        if s.frame() - self.last_progress.0 > 150 {
            // Someone in the way: step round them, then plan again.
            self.dodge = 40;
            return vec![Action::Right];
        }
        // The point 2.5 m ahead on the line from the last point to the next.
        let ab = [wp[0] - self.from[0], wp[1] - self.from[1]];
        let l = (ab[0] * ab[0] + ab[1] * ab[1]).sqrt().max(1e-9);
        let t = (((here[0] - self.from[0]) * ab[0] + (here[1] - self.from[1]) * ab[1]) / l + 2.5).min(l);
        let target = [self.from[0] + ab[0] / l * t, self.from[1] + ab[1] / l * t];
        let mut k = walk_keys(&v, target);
        if self.careful && d > 1.0 && must_wait(s, map, here, wp) {
            k.retain(|a| *a != Action::Up);
        }
        k
    }
}

impl Default for Walker {
    fn default() -> Self {
        Walker::new()
    }
}

/// A night on foot: every job walked, waiting on the kerb for the cars.
pub fn careful_night(frames: u64) -> Night {
    let mut s = session();
    let mut tape = Tape::default();
    let map = Map::of(&s);
    let mut walker = Walker::new();
    while s.frame() < frames {
        let v = View { s: &s };
        if v.flag("shift", "over") {
            tape.step(&mut s, false, &[]);
            continue;
        }
        let Some((lot, _)) = v.target() else {
            tape.step(&mut s, false, &[]);
            continue;
        };
        let keys = walker.keys(&s, &map, walkway_point(&s, lot));
        tape.step(&mut s, false, &keys);
    }
    Night { tape, s }
}

/// A night at the wheel: every job driven flat out, red lights and all,
/// stopped in the lane by the door, the door walked to and the car walked
/// back to. A job where the car is stuck twice is finished on foot, and the
/// car is fetched again when the next job starts near it.
/// Times the car may be stuck on one job before the courier walks it.
pub const GIVE_UP: u32 = 4;
/// The car is walked back to for the next job when it is this near (metres).
pub const FETCH_CAR: f64 = 160.0;

pub fn reckless_night(frames: u64) -> Night {
    let mut s = session();
    let mut tape = Tape::default();
    let map = Map::of(&s);
    let mut driver = Driver::new(vec![[0.0; 2]], 16.0);
    let mut planned_for = usize::MAX;
    let mut walker = Walker::new();
    walker.careful = false;
    let mut stucks = 0;
    let mut on_foot_for = usize::MAX;
    while s.frame() < frames {
        let v = View { s: &s };
        if v.flag("shift", "over") {
            tape.step(&mut s, false, &[]);
            continue;
        }
        let Some((lot, light)) = v.target() else {
            tape.step(&mut s, false, &[]);
            continue;
        };
        let key = lot * 2 + (v.text("shift", "stage") == "deliver") as usize;
        let in_car = v.flag("courier", "in_car");
        let car = v.at("car");
        if in_car && driver.replan && driver.stuck == 0 {
            driver.replan = false;
            stucks += 1;
            planned_for = usize::MAX;
        }
        if key != planned_for && in_car {
            if planned_for != usize::MAX && key != planned_for {
                stucks = 0;
            }
            planned_for = key;
            let park = park_point(&s, lot);
            let mut route = vec![car];
            route.extend(drive_route(&map, car, park));
            // Stop 7 m short of the door, so the car does not stand on its light.
            let n = route.len();
            let a = route[n - 2];
            let k = dist(a, park).max(1e-9);
            route[n - 1] = [park[0] - (park[0] - a[0]) / k * 7.0, park[1] - (park[1] - a[1]) / k * 7.0];
            driver = Driver::new(route, 16.0);
        }
        if in_car {
            let there = dist(car, driver.end()) < 4.0 || dist(car, light) < 8.0;
            let give_up = stucks >= GIVE_UP;
            if (there || give_up) && v.speed("car") < 0.4 {
                if give_up {
                    on_foot_for = key;
                    stucks = 0;
                }
                tape.step(&mut s, true, &[]);
                continue;
            }
            let keys = if give_up { vec![Action::Down] } else { driver.keys(&v, s.frame()) };
            tape.step(&mut s, false, &keys);
        } else {
            let here = v.at("courier");
            // Walk to the light when the car is beside it (or the job is
            // walked), else back to the car.
            let walked = on_foot_for == key || dist(here, car) > FETCH_CAR;
            let want_light = walked || dist(car, light) < 14.0;
            if !want_light && dist(here, car) < 3.0 {
                planned_for = usize::MAX;
                tape.step(&mut s, true, &[]);
                continue;
            }
            if walked {
                on_foot_for = key;
            }
            let goal = if want_light { walkway_point(&s, lot) } else { car };
            let keys = walker.keys(&s, &map, goal);
            tape.step(&mut s, false, &keys);
        }
    }
    Night { tape, s }
}

pub fn summary(s: &Session) -> String {
    let v = View { s };
    format!(
        "frame {} jobs {} earned {} repairs {} crashes {} nudges {} coins {} over {}",
        s.frame(),
        v.int("shift", "jobs_done"),
        v.int("shift", "earned"),
        v.int("shift", "repairs"),
        v.int("shift", "crashes"),
        v.int("shift", "nudges"),
        v.int("shift", "coins"),
        v.flag("shift", "over"),
    )
}

/// Write a playtest: its `[test]`, the night's keys, then `expects` as written.
pub fn write_playtest(name: &str, doc: &str, frames: u64, tape: &Tape, expects: &str) {
    let text = format!(
        "# Written by the autopilot in src/autopilot.rs (`cargo test --lib write_playtests -- --ignored`):\n# the keys a player pressed, step by step, and what the night came to.\n\n[test]\ndoc = \"{doc}\"\nscene = \"scenes/main.toml\"\nframes = {frames}\n{expects}\n# ---- the keys ----\n{}",
        tape.toml()
    );
    std::fs::write(format!("{ROOT}/tests/{name}.toml"), text).unwrap();
}

/// The frame after the step in which `word` was said about `name` the n-th
/// time (0-based), if it was.
pub fn when_said(s: &Session, name: &str, word: &str, n: usize) -> Option<u64> {
    let id = s.lookup(name)?;
    s.world
        .events
        .all()
        .iter()
        .filter(|e| e.entity == Some(id) && e.signal.as_deref() == Some(word))
        .nth(n)
        .map(|e| e.frame + 1)
}

/// `[[expect]]` that `word` was said about `name` first in step `frame - 1`:
/// never before it, once by the frame after it.
pub fn pin_said(name: &str, word: &str, frame: u64) -> String {
    format!(
        "\n[[expect]]\nframe = {}\nevent = \"custom\"\nentity = \"{name}\"\nsignal = \"{word}\"\nat_most = 0\n\n[[expect]]\nframe = {frame}\nevent = \"custom\"\nentity = \"{name}\"\nsignal = \"{word}\"\nat_least = 1\n",
        frame - 1
    )
}

pub fn props_line(s: &Session, name: &str, props: &[&str]) -> String {
    let v = View { s };
    let parts: Vec<String> = props.iter().map(|p| format!("{p} = {}", v.prop(name, p).literal())).collect();
    format!("{{ {} }}", parts.join(", "))
}

/// Write the playtests the autopilot plays: the first job, a nudge, and the
/// two whole nights. `cargo test --release --lib write_playtests -- --ignored --nocapture`
#[test]
#[ignore]
fn write_playtests() {
    // ---- the first job, driven: in, there, out, the parcel, back in, the drop.
    let probe = reckless_night(8000);
    let delivered = when_said(&probe.s, "courier", "delivers", 0).expect("a first delivery");
    let frames = delivered + 60;
    let night = reckless_night(frames);
    let s = &night.s;
    let got_in = when_said(s, "courier", "gets_in", 0).unwrap();
    let got_out = when_said(s, "courier", "gets_out", 0).unwrap();
    let picked = when_said(s, "courier", "picks_up", 0).unwrap();
    let v = View { s };
    let mut e = String::new();
    e += &pin_said("courier", "gets_in", got_in);
    e += &pin_said("courier", "gets_out", got_out);
    e += &pin_said("courier", "picks_up", picked);
    e += &pin_said("courier", "delivers", delivered);
    e += &format!("\n[[expect]]\nframe = {picked}\nsound = \"pickup\"\n");
    e += &format!("\n[[expect]]\nframe = {delivered}\nsound = \"deliver\"\npitch_min = 1.2\n");
    e += &format!("\n[[expect]]\nframe = {delivered}\nentity = \"hint\"\ntext = \"{}\"\n", v.text("hint", "msg").replace('"', "\\\""));
    e += &format!("\n[[expect]]\nentity = \"shift\"\nprops = {}\n", props_line(s, "shift", &["jobs_done", "earned", "coins", "repairs", "crashes", "stage"]));
    e += &format!("\n[[expect]]\nentity = \"hud_coins\"\nprops = {}\n", props_line(s, "hud_coins", &["coins"]));
    e += "\n[[expect]]\nframe = 10\nmusic = \"night_harbour\"\n";
    println!("first job: in {got_in} out {got_out} picked {picked} delivered {delivered}: {}", summary(s));
    write_playtest(
        "first_job",
        "The first job of the night, driven: get in at the depot, drive to the pickup, get out, walk into the light, take the parcel, drive on, get out and hand it over on foot. Pays more the sooner.",
        frames,
        &night.tape,
        &e,
    );

    // ---- a person in the courier's way steps aside and says so.
    let probe = careful_night(12000);
    let nudged = when_said_any(&probe.s, "steps_aside").expect("a nudge");
    let frames = nudged + 150;
    let night = careful_night(frames);
    let s = &night.s;
    let mut e = String::new();
    e += &format!(
        "\n[[expect]]\nframe = {}\nevent = \"custom\"\nsignal = \"steps_aside\"\nat_most = 0\n\n[[expect]]\nframe = {nudged}\nevent = \"custom\"\nsignal = \"steps_aside\"\nat_least = 1\n",
        nudged - 1
    );
    e += &format!("\n[[expect]]\nframe = {nudged}\nsound = \"excuse_me\"\n");
    let at_nudge = careful_night(nudged);
    let hint_then = View { s: &at_nudge.s }.text("hint", "msg");
    e += &format!("\n[[expect]]\nframe = {nudged}\nentity = \"hint\"\ntext = \"{}\"\n", hint_then.replace('"', "\\\""));
    e += "\n[[expect]]\nevent = \"custom\"\nsignal = \"goes_on\"\nat_least = 1\n";
    e += &format!("\n[[expect]]\nentity = \"shift\"\nprops = {}\n", props_line(s, "shift", &["nudges", "repairs", "crashes", "coins"]));
    println!("nudge at {nudged}: {}", summary(s));
    write_playtest(
        "nudge",
        "On foot along the pavement: a person in the courier's way is nudged, steps aside and says so; nobody pays, and they go on their way.",
        frames,
        &night.tape,
        &e,
    );

    // ---- the two nights.
    for (name, careful) in [("shift_careful", true), ("shift_reckless", false)] {
        let frames = 43_260;
        let night = if careful { careful_night(frames) } else { reckless_night(frames) };
        let s = &night.s;
        let v = View { s };
        let over = when_said(s, "shift", "shift_over", 0).unwrap();
        let jobs = v.int("shift", "jobs_done");
        let mut e = String::new();
        e += &pin_said("shift", "shift_over", over);
        e += &format!("\n[[expect]]\nframe = {over}\nsound = \"bell\"\n");
        e += &format!("\n[[expect]]\nevent = \"custom\"\nentity = \"courier\"\nsignal = \"delivers\"\nat_least = {jobs}\nat_most = {jobs}\n");
        e += &format!(
            "\n[[expect]]\nentity = \"shift\"\nprops = {}\n",
            props_line(s, "shift", &["over", "jobs_done", "earned", "repairs", "crashes", "coins"])
        );
        e += &format!("\n[[expect]]\nentity = \"summary\"\nenabled = true\ntext = \"{}\"\n", v.text("summary", "text").replace('\n', "\\n"));
        e += &format!("\n[[expect]]\nentity = \"hud_coins\"\ntext = \"Coins: {}\\n06:01\"\n", v.int("shift", "coins"));
        if careful {
            e += "\n[[expect]]\nevent = \"custom\"\nentity = \"car\"\nsignal = \"crash\"\nat_most = 0\n";
        } else {
            e += "\n[[expect]]\nevent = \"custom\"\nentity = \"car\"\nsignal = \"crash\"\nat_least = 10\n";
        }
        // The HUD at 21:30, read from the same night stopped there.
        let at_2130 = if careful { careful_night(12_600) } else { reckless_night(12_600) };
        let w = View { s: &at_2130.s };
        e += &format!(
            "\n[[expect]]\nframe = 12600\nentity = \"hud_coins\"\ntext = \"Coins: {}\\n21:30\"\n",
            w.int("shift", "coins")
        );
        e += &format!(
            "\n[[expect]]\nframe = 12600\nentity = \"hud_job\"\ntext = \"{}\\n{}\\n{}\"\n",
            w.text("hud_job", "line1"),
            w.text("hud_job", "line2"),
            w.text("hud_job", "line3")
        );
        // The bakery's rolls, offered only from 04:00 (frame 36,000).
        let courier = s.lookup("courier").unwrap();
        let bakery_job = s.world.events.all().iter().find(|ev| {
            ev.entity == Some(courier) && ev.signal.as_deref() == Some("job") && ev.message.contains("job: the bakery")
        });
        if let Some(ev) = bakery_job {
            let f = ev.frame + 1;
            assert!(f > 36_000, "the bakery's jobs start at 04:00");
            let then = if careful { careful_night(f) } else { reckless_night(f) };
            let b = View { s: &then.s };
            e += &format!(
                "\n# The bakery opens at 04:00: its first job, offered at {}.\n[[expect]]\nframe = {f}\nentity = \"hud_job\"\ntext = \"{}\\n{}\\n{}\"\n",
                b.text("hud_coins", "clock"),
                b.text("hud_job", "line1"),
                b.text("hud_job", "line2"),
                b.text("hud_job", "line3")
            );
            e += &format!(
                "\n[[expect]]\nframe = {}\nevent = \"custom\"\nentity = \"courier\"\nsignal = \"job\"\nat_least = {}\n",
                f,
                s.world.events.all().iter().filter(|x| x.entity == Some(courier) && x.signal.as_deref() == Some("job") && x.frame < f).count()
            );
        }
        let shots: &[(u64, &str)] = if careful {
            &[(13_560, "careful_2146_light"), (19_600, "careful_2326_corner")]
        } else {
            &[(4_200, "reckless_1910_dusk"), (43_260, "reckless_0601_count")]
        };
        for (f, pic) in shots {
            e += &format!("\n[[shot]]\nframe = {f}\nreference = \"tests/refs/{pic}.png\"\n");
        }
        let earned = v.int("shift", "earned");
        let repairs = v.int("shift", "repairs");
        println!("{name}: over at {over}: {} (night made {})", summary(s), earned - repairs);
        let doc = if careful {
            format!("A careful night: every job walked, waiting on the kerb for the cars. It earns something: {earned} coins, no repairs.")
        } else {
            format!("A reckless night: every job driven flat out, red lights and all, the car left in the lane. It barely breaks even: {earned} coins earned, {repairs} paid for repairs.")
        };
        write_playtest(name, &doc, frames, &night.tape, &e);
    }
}

pub fn when_said_any(s: &Session, word: &str) -> Option<u64> {
    s.world.events.all().iter().find(|e| e.signal.as_deref() == Some(word)).map(|e| e.frame + 1)
}

