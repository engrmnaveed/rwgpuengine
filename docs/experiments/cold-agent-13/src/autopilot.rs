//! A courier who plays a whole shift by keys alone, for the `shift_*` playtests: it
//! reads the world as a player reads the screen (where the light is, where the van is,
//! what the traffic does) and presses Up, Down, Left, Right and Confirm. A
//! `testing::Recorder` writes what it pressed as a playtest's `[[input]]` tables, so the
//! game's own `test` replays the night natively and in wasm32.
//!
//! Two drivers: a careful one (cruises at 9 m/s, slows for corners, waits at red lights
//! and behind cars) and a reckless one (flat out at 16 m/s, through red lights, never
//! brakes for traffic).

use crate::doors::Door;
use crate::{dist, wrap360};
use rwgpuengine::math::atan2_deg;
use rwgpuengine::testing::Recorder;
use rwgpuengine::{Action, DistrictWorld, PropValue, Session};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub cruise: f64,
    pub corner: f64,
    pub obeys_lights: bool,
    pub minds_traffic: bool,
}

pub const CAREFUL: Style = Style {
    cruise: 9.0,
    corner: 3.5,
    obeys_lights: true,
    minds_traffic: true,
};
pub const RECKLESS: Style = Style {
    cruise: 16.0,
    corner: 7.0,
    obeys_lights: false,
    minds_traffic: false,
};

/// Directions of travel on the street grid: east, south, west, north.
const STEP: [[i64; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

fn left_normal(d: usize) -> [f64; 2] {
    let s = STEP[d];
    [s[1] as f64, -(s[0] as f64)]
}

fn wrap180(deg: f64) -> f64 {
    let d = wrap360(deg);
    if d > 180.0 { d - 360.0 } else { d }
}

/// A crossing of the street grid and the direction the van arrives in.
type Node = ([i64; 2], usize);
/// The crossings of a way, each with the direction it is reached in.
type Path = Vec<Node>;
/// The best way found: cost, path, last direction, last crossing, and whether the van
/// is on the door's segment already.
type Goal = (f64, Path, usize, [i64; 2], bool);

/// A planned drive: the points to steer through, the last one where the van stops.
#[derive(Clone, Debug, Default)]
struct Route {
    points: Vec<[f64; 2]>,
    /// Which points are corners (slow down for them).
    corner: Vec<bool>,
    /// The crossing (index) and direction at each point, for the lights.
    crossing: Vec<Option<(usize, usize)>>,
    next: usize,
}

struct Grid {
    d: Arc<DistrictWorld>,
    px: f64,
    py: f64,
    nx: i64,
    ny: i64,
}

impl Grid {
    fn new(d: Arc<DistrictWorld>) -> Grid {
        let px = d.def.block[0] + d.def.street;
        let py = d.def.block[1] + d.def.street;
        let nx = d.def.blocks[0] as i64;
        let ny = d.def.blocks[1] as i64;
        Grid { d, px, py, nx, ny }
    }

    fn crossing(&self, c: [i64; 2]) -> [f64; 2] {
        [c[0] as f64 * self.px, c[1] as f64 * self.py]
    }

    fn inside(&self, c: [i64; 2]) -> bool {
        c[0] >= 0 && c[1] >= 0 && c[0] <= self.nx && c[1] <= self.ny
    }

    fn crossing_index(&self, c: [i64; 2]) -> usize {
        (c[1] * (self.nx + 1) + c[0]) as usize
    }

    /// The lane point beside `p` for travel in direction `d`.
    fn lane(&self, p: [f64; 2], d: usize) -> [f64; 2] {
        let n = left_normal(d);
        [p[0] + 2.0 * n[0], p[1] + 2.0 * n[1]]
    }

    /// Plan from the van at `pos` facing `heading` to a stop beside `door`.
    fn plan(&self, pos: [f64; 2], heading: f64, door: &Door) -> Route {
        // The street the van is on, and the ways it may set off along it.
        let iy = (pos[1] / self.py).round() as i64;
        let ix = (pos[0] / self.px).round() as i64;
        let dy = (pos[1] - iy as f64 * self.py).abs();
        let dx = (pos[0] - ix as f64 * self.px).abs();
        let f = crate::dir(heading);
        let ew = dy <= dx;
        let mut starts: Vec<usize> = Vec::new();
        if ew {
            if f[0] > 0.6 {
                starts.push(0);
            } else if f[0] < -0.6 {
                starts.push(2);
            } else {
                starts.extend([0, 2]);
            }
        } else if f[1] > 0.6 {
            starts.push(1);
        } else if f[1] < -0.6 {
            starts.push(3);
        } else {
            starts.extend([1, 3]);
        }
        // The door's street segment and where along it to stop.
        let (door_ew, si) = door.street();
        let along = if door_ew {
            door.light[0]
        } else {
            door.light[1]
        };
        let pitch_along = if door_ew { self.px } else { self.py };
        let k = ((along / pitch_along).floor() as i64)
            .clamp(0, if door_ew { self.nx - 1 } else { self.ny - 1 });
        let seg = if door_ew {
            ([k, si as i64], [k + 1, si as i64])
        } else {
            ([si as i64, k], [si as i64, k + 1])
        };
        let stop_on = |c: [i64; 2], d: usize| -> Option<f64> {
            // Travelling from crossing c in direction d along the door's segment?
            let n = [c[0] + STEP[d][0], c[1] + STEP[d][1]];
            if (c, n) == seg || (n, c) == seg {
                let cp = self.crossing(c);
                let a = if door_ew {
                    (along - cp[0]).abs()
                } else {
                    (along - cp[1]).abs()
                };
                Some(a)
            } else {
                None
            }
        };
        // Arrive with the door on the left, so the courier steps out on its side.
        let out = crate::doors::outward(door.facing);
        let wrong_side = |d: usize| -> f64 {
            let n = left_normal(d);
            if n[0] == -out[0] && n[1] == -out[1] {
                0.0
            } else {
                80.0
            }
        };
        // Dijkstra over (crossing, direction of arrival).
        let mut best: BTreeMap<Node, (f64, Path)> = BTreeMap::new();
        let mut open: Vec<(f64, [i64; 2], usize, Path)> = Vec::new();
        let mut goal: Option<Goal> = None;
        for &d in &starts {
            // The crossing ahead of the van in direction d.
            let c = if ew {
                let x = pos[0] / self.px;
                let cx = if d == 0 {
                    x.floor() as i64 + 1
                } else {
                    x.ceil() as i64 - 1
                };
                [cx, iy]
            } else {
                let y = pos[1] / self.py;
                let cy = if d == 1 {
                    y.floor() as i64 + 1
                } else {
                    y.ceil() as i64 - 1
                };
                [ix, cy]
            };
            if !self.inside(c) {
                continue;
            }
            let back = [c[0] - STEP[d][0], c[1] - STEP[d][1]];
            // On the door's segment already, with the door ahead?
            if let Some(a) = stop_on(back, d) {
                let bp = self.crossing(back);
                let here = if ew {
                    (pos[0] - bp[0]).abs()
                } else {
                    (pos[1] - bp[1]).abs()
                };
                if a > here + 10.0 {
                    let cost = a - here + wrong_side(d);
                    if goal.as_ref().is_none_or(|g| cost < g.0) {
                        goal = Some((cost, vec![], d, back, true));
                    }
                }
            }
            let cost = dist(pos, self.crossing(c)) + if starts.len() > 1 { 10.0 } else { 0.0 };
            open.push((cost, c, d, vec![(c, d)]));
        }
        while let Some(i) = (0..open.len()).min_by(|&a, &b| open[a].0.total_cmp(&open[b].0)) {
            let (cost, c, din, path) = open.swap_remove(i);
            if goal.as_ref().is_some_and(|g| g.0 <= cost) {
                break;
            }
            if best.get(&(c, din)).is_some_and(|b| b.0 <= cost) {
                continue;
            }
            best.insert((c, din), (cost, path.clone()));
            for (dout, step) in STEP.iter().enumerate() {
                if dout == (din + 2) % 4 {
                    continue;
                }
                let n = [c[0] + step[0], c[1] + step[1]];
                if !self.inside(n) {
                    continue;
                }
                let turn = if dout == din { 0.0 } else { 25.0 };
                if let Some(a) = stop_on(c, dout) {
                    let g = cost + turn + a + wrong_side(dout);
                    if goal.as_ref().is_none_or(|x| g < x.0) {
                        goal = Some((g, path.clone(), dout, c, false));
                    }
                }
                let len = if dout % 2 == 0 { self.px } else { self.py };
                let mut p = path.clone();
                p.push((n, dout));
                open.push((cost + turn + len, n, dout, p));
            }
        }
        let Some((_, path, dlast, clast, direct)) = goal else {
            return Route::default();
        };
        let mut r = Route::default();
        let mut din = path.first().map(|p| p.1).unwrap_or(dlast);
        // Join the lane a few metres ahead.
        let n = left_normal(din);
        let f0 = STEP[din];
        let join = if ew {
            [
                pos[0] + f0[0] as f64 * 8.0,
                (iy as f64 * self.py) + 2.0 * n[1],
            ]
        } else {
            [
                (ix as f64 * self.px) + 2.0 * n[0],
                pos[1] + f0[1] as f64 * 8.0,
            ]
        };
        if starts.len() > 1 {
            // Facing across the street (out of a yard): straight out to the middle first.
            let mid = if ew {
                [pos[0], iy as f64 * self.py]
            } else {
                [ix as f64 * self.px, pos[1]]
            };
            r.points.push(mid);
            r.corner.push(true);
            r.crossing.push(None);
        }
        r.points.push(join);
        r.corner.push(false);
        r.crossing.push(None);
        if !direct {
            for (idx, &(c, d)) in path.iter().enumerate() {
                let dout = path.get(idx + 1).map(|p| p.1).unwrap_or(dlast);
                let cp = self.crossing(c);
                let p = if dout == d {
                    self.lane(cp, d)
                } else {
                    let a = left_normal(d);
                    let b = left_normal(dout);
                    [
                        cp[0] + 2.0 * a[0] + 2.0 * b[0],
                        cp[1] + 2.0 * a[1] + 2.0 * b[1],
                    ]
                };
                r.points.push(p);
                r.corner.push(dout != d);
                r.crossing.push(Some((self.crossing_index(c), d)));
                din = dout;
            }
        }
        let _ = clast;
        let line = if door_ew {
            si as f64 * self.py
        } else {
            si as f64 * self.px
        };
        let stop = if door_ew {
            self.lane([along, line], din)
        } else {
            self.lane([line, along], din)
        };
        r.points.push(stop);
        r.corner.push(true);
        r.crossing.push(None);
        r
    }
}

/// What the autopilot needs to know from the world at a step.
struct Seen {
    frame: u64,
    driving: bool,
    over: bool,
    stage: i64,
    target: Option<Door>,
    courier: [f64; 2],
    car: [f64; 2],
    car_heading: f64,
    car_speed: f64,
    aim: f64,
}

fn prop(s: &Session, id: u32, k: &str) -> Option<PropValue> {
    s.world.get(id).and_then(|e| e.props.get(k).cloned())
}

fn int(s: &Session, id: u32, k: &str) -> i64 {
    match prop(s, id, k) {
        Some(PropValue::Int(v)) => v,
        _ => 0,
    }
}

fn boolean(s: &Session, id: u32, k: &str) -> bool {
    matches!(prop(s, id, k), Some(PropValue::Bool(true)))
}

fn free_at(s: &Session, id: u32) -> ([f64; 2], f64) {
    let f = s.world.get(id).unwrap().free.as_ref().unwrap();
    ([f.at[0], f.at[1]], f.heading)
}

pub struct Autopilot {
    pub style: Style,
    /// Drive to this lot instead of the job's, and stay at the wheel there.
    pub tour: Option<usize>,
    grid: Grid,
    shift: u32,
    courier: u32,
    car: u32,
    route: Route,
    route_for: Option<(usize, i64)>,
    keys: Vec<Action>,
    decided_at: u64,
    // Being stuck: where and when progress was last made.
    progress_at: u64,
    progress_d: f64,
    progress_pos: [f64; 2],
    wanted_speed: f64,
    wary_until: u64,
    escape_until: u64,
    escape_keys: Vec<Action>,
    pub log: Vec<String>,
    /// Frames when the van went faster than 6 m/s (for pictures).
    pub drive_frames: Vec<u64>,
}

impl Autopilot {
    pub fn new(s: &Session, style: Style) -> Autopilot {
        let d = s
            .world
            .district
            .clone()
            .expect("the quarter has a district");
        Autopilot {
            style,
            grid: Grid::new(d),
            shift: s.world.find("shift").unwrap(),
            courier: s.world.find("courier").unwrap(),
            car: s.world.find("car").unwrap(),
            route: Route::default(),
            route_for: None,
            keys: vec![],
            decided_at: 0,
            progress_at: 0,
            progress_d: f64::MAX,
            progress_pos: [0.0, 0.0],
            wanted_speed: 0.0,
            wary_until: 0,
            escape_until: 0,
            escape_keys: vec![],
            log: vec![],
            drive_frames: vec![],
            tour: None,
        }
    }

    fn seen(&self, s: &Session) -> Seen {
        let stage = int(s, self.shift, "stage");
        let target = match stage {
            1 => Some(int(s, self.shift, "job_from")),
            2 => Some(int(s, self.shift, "job_to")),
            _ => None,
        }
        .map(|lot| Door::of(&self.grid.d, lot as usize));
        let (courier, _) = free_at(s, self.courier);
        let (car, car_heading) = free_at(s, self.car);
        let car_speed = s
            .world
            .get(self.car)
            .unwrap()
            .body
            .as_ref()
            .unwrap()
            .speed();
        let aim = match prop(s, self.shift, "aim") {
            Some(PropValue::Float(v)) => v,
            Some(PropValue::Int(v)) => v as f64,
            _ => 0.0,
        };
        Seen {
            frame: s.frame(),
            driving: boolean(s, self.shift, "driving"),
            over: boolean(s, self.shift, "over"),
            stage,
            target,
            courier,
            car,
            car_heading,
            car_speed,
            aim,
        }
    }

    /// Tank-style walking toward `to`: turn, then walk.
    fn walk_keys(aim: f64, from: [f64; 2], to: [f64; 2]) -> Vec<Action> {
        let want = atan2_deg(to[1] - from[1], to[0] - from[0]);
        let e = wrap180(want - aim);
        let mut k = vec![];
        if e > 5.0 {
            k.push(Action::Right);
        } else if e < -5.0 {
            k.push(Action::Left);
        }
        if e.abs() < 45.0 {
            k.push(Action::Up);
        }
        k
    }

    /// The speed the van may have now on its route.
    fn allowed_speed(&self, s: &Session, seen: &Seen) -> f64 {
        let r = &self.route;
        let mut v = self.style.cruise;
        // Corners and the stop ahead.
        let mut run = dist(seen.car, r.points[r.next]);
        for i in r.next..r.points.len() {
            if i > r.next {
                run += dist(r.points[i - 1], r.points[i]);
            }
            if r.corner[i] {
                let at = if i + 1 == r.points.len() {
                    0.0
                } else {
                    self.style.corner
                };
                let room = (run - 2.0).max(0.0);
                v = v.min((at * at + 2.0 * 3.5 * room).sqrt());
                break;
            }
        }
        let f = crate::dir(seen.car_heading);
        let l = [f[1], -f[0]];
        // Red lights at the crossing ahead.
        if self.style.obeys_lights
            && let (Some(t), Some(Some((ci, d)))) =
                (s.world.traffic.as_ref(), r.crossing.get(r.next))
        {
            let c = &self.grid.d.crossings[*ci];
            let phase = (*d % 2) as u8;
            let rel = [c.at[0] - seen.car[0], c.at[1] - seen.car[1]];
            let ahead = rel[0] * f[0] + rel[1] * f[1];
            // Look a little ahead in time: never enter on a light about to turn.
            let soon = seen.frame + 90;
            if ahead > 8.5
                && ahead < 40.0
                && !(c.green(seen.frame, t.green_frames, phase)
                    && c.green(soon, t.green_frames, phase))
            {
                let room = (ahead - 10.0).max(0.0);
                v = v.min((2.0 * 3.5 * room).sqrt());
            }
        }
        // Cars ahead in the lane (even a reckless driver does not ram the car it hit).
        if self.style.minds_traffic || seen.frame < self.wary_until {
            let mut obstacles: Vec<[f64; 2]> = vec![];
            if let Some(t) = s.world.traffic.as_ref() {
                for c in &t.cars {
                    if c.handed_over.is_none() {
                        obstacles.push(self.grid.d.lanes[c.lane as usize].point_at(c.s));
                    }
                }
                for p in &t.people {
                    if p.handed_over.is_none() {
                        obstacles.push(self.grid.d.lanes[p.lane as usize].pavement_point_at(p.s));
                    }
                }
            }
            for e in s.world.entities.iter() {
                if e.enabled
                    && e.id != self.car
                    && e.body.is_some()
                    && e.id != self.courier
                    && let Some(fr) = &e.free
                {
                    obstacles.push([fr.at[0], fr.at[1]]);
                }
            }
            for o in obstacles {
                let rel = [o[0] - seen.car[0], o[1] - seen.car[1]];
                let ahead = rel[0] * f[0] + rel[1] * f[1];
                let side = (rel[0] * l[0] + rel[1] * l[1]).abs();
                if ahead > 0.0 && ahead < 30.0 && side < 2.2 {
                    let room = (ahead - 6.5).max(0.0);
                    v = v.min((2.0 * 3.0 * room).sqrt());
                }
            }
        }
        v
    }

    /// The keys for this step.
    pub fn decide(&mut self, s: &Session) -> (Vec<Action>, Vec<Action>) {
        let mut seen = self.seen(s);
        if let Some(lot) = self.tour {
            seen.stage = 1;
            seen.target = Some(Door::of(&self.grid.d, lot));
        }
        if seen.over || seen.stage == 0 {
            if seen.driving && seen.car_speed > 0.3 {
                return (vec![Action::Down], vec![]);
            }
            return (vec![], vec![]);
        }
        let Some(door) = seen.target.clone() else {
            return (vec![], vec![]);
        };
        // Escaping from being stuck.
        if seen.frame < self.escape_until {
            return (self.escape_keys.clone(), vec![]);
        }
        if seen.driving {
            let key = (door.lot, seen.stage);
            if self.route_for != Some(key) || self.route.points.is_empty() {
                self.route = self.grid.plan(seen.car, seen.car_heading, &door);
                self.route_for = Some(key);
                self.progress_at = seen.frame;
                self.progress_pos = seen.car;
                self.log.push(format!(
                    "{} plan to lot {} stage {}: {} points",
                    seen.frame,
                    door.lot,
                    seen.stage,
                    self.route.points.len()
                ));
            }
            if self.route.points.is_empty() {
                // No way found: get out and walk.
                if seen.car_speed < 0.3 {
                    return (vec![], vec![Action::Confirm]);
                }
                return (vec![Action::Down], vec![]);
            }
            // Pass points as they are reached.
            while self.route.next + 1 < self.route.points.len()
                && dist(seen.car, self.route.points[self.route.next])
                    < if self.route.corner[self.route.next] {
                        3.0
                    } else {
                        6.0
                    }
            {
                self.route.next += 1;
            }
            let last = self.route.next + 1 == self.route.points.len();
            let goal = self.route.points[self.route.next];
            let to_goal = dist(seen.car, goal);
            if last && to_goal < 3.0 {
                if self.tour.is_some() {
                    return (vec![], vec![]);
                }
                if seen.car_speed < 0.35 {
                    self.route = Route::default();
                    self.route_for = None;
                    return (vec![], vec![Action::Confirm]);
                }
                return (vec![Action::Down], vec![]);
            }
            // Stuck against something: back off and plan again.
            if seen.frame > self.progress_at + 150 {
                let moved = dist(seen.car, self.progress_pos);
                if moved < 1.5 && self.wanted_speed > 3.0 {
                    self.escape_until = seen.frame + 50;
                    self.escape_keys = vec![Action::Down];
                    self.route = Route::default();
                    self.route_for = None;
                    self.log
                        .push(format!("{} van stuck at {:?}", seen.frame, seen.car));
                    self.progress_at = seen.frame + 50;
                    self.progress_pos = seen.car;
                    return (self.escape_keys.clone(), vec![]);
                }
                self.progress_at = seen.frame;
                self.progress_pos = seen.car;
            }
            if seen.frame < self.decided_at + 3 && !self.keys.is_empty() {
                return (self.keys.clone(), vec![]);
            }
            self.decided_at = seen.frame;
            let want = atan2_deg(goal[1] - seen.car[1], goal[0] - seen.car[0]);
            let e = wrap180(want - seen.car_heading);
            let mut k = vec![];
            if e > 2.5 {
                k.push(Action::Right);
            } else if e < -2.5 {
                k.push(Action::Left);
            }
            let v = self.allowed_speed(s, &seen);
            let v = if e.abs() > 60.0 { v.min(2.5) } else { v };
            self.wanted_speed = v;
            if seen.car_speed < v - 0.3 {
                k.push(Action::Up);
            } else if seen.car_speed > v + 1.0 {
                k.push(Action::Down);
            }
            self.keys = k.clone();
            return (k, vec![]);
        }
        // On foot: to the light when it is near, else back to the van.
        let to_light = dist(seen.courier, door.light);
        let to_van = dist(seen.courier, seen.car);
        let van_to_light = dist(seen.car, door.light);
        let walk_to = if to_light < 20.0 || van_to_light < 12.0 && to_light < 25.0 {
            Some(door.light)
        } else {
            None
        };
        let (target, d) = match walk_to {
            Some(t) => (t, to_light),
            None => {
                if to_van < 3.0 {
                    return (vec![], vec![Action::Confirm]);
                }
                (seen.car, to_van)
            }
        };
        if seen.frame > self.progress_at + 90 {
            if d > self.progress_d - 0.3 && d > 1.0 {
                self.escape_until = seen.frame + 40;
                let side = if (seen.frame / 90).is_multiple_of(2) {
                    Action::Right
                } else {
                    Action::Left
                };
                self.escape_keys = vec![side, Action::Up];
                self.log.push(format!(
                    "{} courier stuck at {:?}",
                    seen.frame, seen.courier
                ));
            }
            self.progress_at = seen.frame;
            self.progress_d = d;
        }
        if seen.frame < self.decided_at + 3 && !self.keys.is_empty() {
            return (self.keys.clone(), vec![]);
        }
        self.decided_at = seen.frame;
        let k = Autopilot::walk_keys(seen.aim, seen.courier, target);
        self.keys = k.clone();
        (k, vec![])
    }

    /// Play the session to `frames`, recording every key.
    pub fn play(&mut self, s: &mut Session, rec: &mut Recorder, frames: u64) {
        let mut crashes = 0;
        while s.frame() < frames {
            let (down, press) = self.decide(s);
            rec.step_down(s, &down, &press);
            if boolean(s, self.shift, "driving")
                && s.world
                    .get(self.car)
                    .unwrap()
                    .body
                    .as_ref()
                    .unwrap()
                    .speed()
                    > 6.0
            {
                self.drive_frames.push(s.frame());
            }
            let c = int(s, self.shift, "crashes");
            if c != crashes {
                crashes = c;
                self.wary_until = s.frame() + 400;
                let seen = self.seen(s);
                let next = self.route.points.get(self.route.next).copied();
                let last = s
                    .world
                    .events
                    .all()
                    .iter()
                    .rev()
                    .find(|e| e.signal.as_deref() == Some("crash"))
                    .map(|e| e.message.clone());
                self.log.push(format!(
                    "{} CRASH at {:?} heading {:.0} next {:?}: {:?}",
                    seen.frame, seen.car, seen.car_heading, next, last
                ));
            }
        }
    }
}

/// Play a whole shift with `style` and write it as `tests/NAME.toml`, with the
/// expectations of the night's end it reached.
pub fn record_shift(name: &str, style: Style, doc: &str) -> (Session, String) {
    use rwgpuengine::testing::TestWorld;
    let mut s = TestWorld::from_project(env!("CARGO_MANIFEST_DIR")).start(crate::game());
    let mut ap = Autopilot::new(&s, style);
    let mut rec = Recorder::new();
    let frames = 12 * 3600 + 60;
    ap.play(&mut s, &mut rec, frames);
    let shift = ap.shift;
    let get = |k: &str| int(&s, shift, k);
    let count = |word: &str| {
        s.world
            .events
            .all()
            .iter()
            .filter(|e| e.signal.as_deref() == Some(word))
            .count()
    };
    let summary_text = match s
        .world
        .find("summary")
        .and_then(|id| s.world.get(id))
        .and_then(|e| e.props.get("text").cloned())
    {
        Some(PropValue::Str(v)) => v,
        _ => String::new(),
    };
    // Pictures of the van at speed in the night: the first after 22:00 and after 02:00.
    let at_night = |from: u64| ap.drive_frames.iter().copied().find(|&f| f >= from);
    let mut text = rec.to_playtest_toml("scenes/quarter.toml", doc, frames);
    text.push_str(&format!(
        r#"
# What happened in the night, counted from the log as this night reached it.
[[expect]]
frame = {frames}
event = "custom"
signal = "collected"
at_least = {collected}
at_most = {collected}

[[expect]]
frame = {frames}
event = "custom"
signal = "delivered"
at_least = {delivered}
at_most = {delivered}

[[expect]]
frame = {frames}
event = "custom"
signal = "crash"
at_least = {crash}
at_most = {crash}

[[expect]]
frame = {frames}
event = "custom"
signal = "bumped"
at_least = {bumped}
at_most = {bumped}

[[expect]]
frame = {frames}
event = "custom"
signal = "steps_aside"
at_least = {aside}
at_most = {aside}

[[expect]]
frame = {frames}
event = "custom"
signal = "door_closed"
at_least = {closed}
at_most = {closed}

# The depot's count at dawn.
[[expect]]
frame = {frames}
entity = "shift"
props = {{ over = true, jobs_done = {jobs}, earned = {earned}, repairs = {repairs}, crashes = {crashes}, coins = {coins}, takings = {takings} }}

[[expect]]
frame = {frames}
entity = "summary"
enabled = true
text = "{summary}"

[[expect]]
frame = {frames}
event = "custom"
signal = "dawn"

[[expect]]
frame = {frames}
music = "dawn"

[[expect]]
frame = {frames}
entity = "hud"
text = "Coins: {coins}  06:01"
"#,
        collected = count("collected"),
        delivered = count("delivered"),
        crash = count("crash"),
        bumped = count("bumped"),
        aside = count("steps_aside"),
        closed = count("door_closed"),
        jobs = get("jobs_done"),
        earned = get("earned"),
        repairs = get("repairs"),
        crashes = get("crashes"),
        coins = get("coins"),
        takings = get("takings"),
        summary = summary_text.replace('\n', "\\n"),
    ));
    for (label, from) in [("2200", 14400_u64), ("0200", 28800)] {
        if let Some(f) = at_night(from) {
            text.push_str(&format!("\n# The van at speed in the night.\n[[shot]]\nframe = {f}\nreference = \"tests/refs/{name}_{label}.png\"\n"));
        }
    }
    text.push_str(&format!("\n# Dawn: the depot's count on the screen.\n[[shot]]\nframe = {frames}\nreference = \"tests/refs/{name}_dawn.png\"\n"));
    let path = format!("{}/tests/{name}.toml", env!("CARGO_MANIFEST_DIR"));
    std::fs::write(&path, &text).expect("write the playtest");
    let summary = format!(
        "{name}: jobs {} earned {} repairs {} crashes {} coins {} nudges {}\n{}",
        get("jobs_done"),
        get("earned"),
        get("repairs"),
        get("crashes"),
        get("coins"),
        get("nudges"),
        ap.log.join("\n")
    );
    (s, summary)
}

/// Play the careful courier through the first job only and write `tests/first_job.toml`
/// with the expectations of each moment: the van, the pickup in the light, the
/// delivery and its pay, and pictures of the pickup and of the van on the way.
pub fn record_first_job() -> String {
    use rwgpuengine::testing::TestWorld;
    let mut s = TestWorld::from_project(env!("CARGO_MANIFEST_DIR")).start(crate::game());
    let mut ap = Autopilot::new(&s, CAREFUL);
    let mut rec = Recorder::new();
    let shift = ap.shift;
    let text = |s: &Session, name: &str, k: &str| -> String {
        match s
            .world
            .find(name)
            .and_then(|id| s.world.get(id))
            .and_then(|e| e.props.get(k).cloned())
        {
            Some(PropValue::Str(v)) => v,
            _ => String::new(),
        }
    };
    let (mut got_in, mut collected, mut delivered) = (0, 0, 0);
    let mut driving_frames = vec![];
    while delivered == 0 || s.frame() < delivered + 60 {
        let (down, press) = ap.decide(&s);
        rec.step_down(&mut s, &down, &press);
        let f = s.frame();
        if got_in == 0 && boolean(&s, shift, "driving") {
            got_in = f;
        }
        if boolean(&s, shift, "driving")
            && s.world.get(ap.car).unwrap().body.as_ref().unwrap().speed() > 7.0
        {
            driving_frames.push(f);
        }
        if collected == 0 && int(&s, shift, "stage") == 2 {
            collected = f;
        }
        if delivered == 0 && int(&s, shift, "jobs_done") == 1 {
            delivered = f;
        }
        assert!(f < 20_000, "the first job takes too long");
    }
    let frames = s.frame();
    let pay = int(&s, shift, "earned");
    let coins = int(&s, shift, "coins");
    let drive_shot = driving_frames
        .get(driving_frames.len() / 3)
        .copied()
        .unwrap_or(got_in + 120);
    let hud = text(&s, "hud", "clock");
    let doc = "Rule 3, the first job of the night, played by keys: the board offers it, the courier drives to the first door, walks into its light and collects the parcel, drives to the second door and hands it over on foot; the job pays and the coins show it. Recorded by src/autopilot.rs.";
    let mut out = rec.to_playtest_toml("scenes/quarter.toml", doc, frames);
    out.push_str(&format!(
        r#"
# The board offers a job at the first step: a parcel to collect.
[[expect]]
frame = 2
event = "custom"
entity = "shift"
signal = "job_offered"

[[expect]]
frame = 2
entity = "shift"
props = {{ stage = 1 }}

# At the wheel by {got_in}.
[[expect]]
frame = {got_in}
entity = "shift"
props = {{ driving = true }}

# Into the light at the first door, on foot: the parcel is collected.
[[expect]]
frame = {collected}
event = "custom"
entity = "courier"
signal = "collected"

[[expect]]
frame = {collected}
sound = "pickup"
entity = "courier"

[[expect]]
frame = {collected}
entity = "shift"
props = {{ stage = 2, driving = false }}

[[shot]]
frame = {collected}
reference = "tests/refs/first_job_pickup.png"

[[shot]]
frame = {drive_shot}
reference = "tests/refs/first_job_drive.png"

# Into the light at the second door: handed over and paid.
[[expect]]
frame = {delivered}
event = "custom"
entity = "courier"
signal = "delivered"

[[expect]]
frame = {delivered}
sound = "deliver"
pitch_min = 1.2

[[expect]]
frame = {delivered}
entity = "shift"
props = {{ stage = 0, jobs_done = 1, earned = {pay}, coins = {coins} }}

[[expect]]
frame = {delivered}
entity = "hud"
props = {{ coins = {coins} }}

[[expect]]
frame = {frames}
entity = "hud"
text = "Coins: {coins}  {hud}"
"#
    ));
    let path = format!("{}/tests/first_job.toml", env!("CARGO_MANIFEST_DIR"));
    std::fs::write(&path, &out).expect("write the playtest");
    format!(
        "first job: in {got_in} collected {collected} delivered {delivered} pay {pay} frames {frames}\n{}",
        ap.log.join("\n")
    )
}

/// Drive the van from the depot to the heart of the quarter, park on Market Street
/// by the offices, and look at the quarter from above at dusk and at night:
/// `tests/tour.toml`.
pub fn record_tour() -> String {
    use rwgpuengine::testing::TestWorld;
    let mut s = TestWorld::from_project(env!("CARGO_MANIFEST_DIR")).start(crate::game());
    let mut ap = Autopilot::new(&s, CAREFUL);
    // An office lot of the heart's south-west block, opening on Market Street.
    let d = ap.grid.d.clone();
    let lot = (0..d.lots.len())
        .filter(|&i| {
            d.lots[i].zone == rwgpuengine::ZoneKind::Offices
                && d.lots[i].block == [2, 3]
                && d.lots[i].facing == 1
        })
        .min_by(|&a, &b| d.lots[a].door[1].total_cmp(&d.lots[b].door[1]))
        .expect("an office on Market Street");
    ap.tour = Some(lot);
    let mut rec = Recorder::new();
    let mut parked = 0;
    while parked == 0 || s.frame() < parked + 60 {
        assert!(s.frame() < 5000, "the van gets to the heart before 19:25");
        let (down, press) = ap.decide(&s);
        rec.step_down(&mut s, &down, &press);
        if parked == 0 && boolean(&s, ap.shift, "driving") && s.frame() > 600 {
            let car = s.world.get(ap.car).unwrap();
            let goal = Door::of(&d, lot).light;
            let at = car.free.as_ref().unwrap().at;
            if dist([at[0], at[1]], goal) < 8.0 && car.body.as_ref().unwrap().speed() < 0.05 {
                parked = s.frame();
            }
        }
    }
    // Look from above for 5 s at dusk (from 19:30) and at night (from 22:00).
    let look = |s: &mut Session, rec: &mut Recorder, until: u64| {
        while s.frame() < until - 300 {
            rec.idle(s, 1);
        }
        rec.hold(s, &[Action::Cancel], 300);
    };
    look(&mut s, &mut rec, 5400);
    let cam = format!("{:?}", s.camera);
    look(&mut s, &mut rec, 14400);
    let car = s.world.get(ap.car).unwrap().free.as_ref().unwrap().at;
    let (cx, cy) = {
        let text = cam.clone();
        let after = &text[text.find("center").unwrap()..];
        let inner = &after[after.find('[').unwrap() + 1..after.find(']').unwrap()];
        let mut it = inner.split(',').map(|v| v.trim().parse::<f64>().unwrap());
        (it.next().unwrap(), it.next().unwrap())
    };
    let doc = "The district nobody drew by hand: the van drives from the depot to the heart of the quarter and parks by the offices on Market Street; Cancel (or the map button) lifts the camera over the blocks the plan's zones made, at 19:30 and at 22:00. Recorded by src/autopilot.rs.";
    let mut out = rec.to_playtest_toml("scenes/quarter.toml", doc, 14400);
    out.push_str(&format!(
        r#"
# Parked by the offices at {parked}, still at the wheel.
[[expect]]
frame = {parked}
entity = "shift"
props = {{ driving = true }}

[[expect]]
frame = {parked}
entity = "car"
speed_max = 0.05

# From above, over Market Street (its middle at x 272.4), easing toward it.
[[expect]]
frame = 5400
camera_center = [{cx:.3}, {cy:.3}]
camera_tol = 0.5

[[shot]]
frame = 5400
reference = "tests/refs/tour_1930.png"

[[shot]]
frame = 14400
reference = "tests/refs/tour_2200.png"
"#
    ));
    let path = format!("{}/tests/tour.toml", env!("CARGO_MANIFEST_DIR"));
    std::fs::write(&path, &out).expect("write the playtest");
    format!(
        "tour: lot {lot} parked {parked} van at {car:?}\n{}",
        ap.log.join("\n")
    )
}
