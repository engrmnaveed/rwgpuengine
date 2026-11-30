//! Meshes from shapes: the engine's five kinds (box, roof, wedge, cylinder, cone) and the two
//! this study proposes (sphere, prism), with normals, texture coordinates in metres and a
//! material per shape. z is up; a shape fills the box `0..size` before it is turned and placed.
use rwgpuengine_core::math::sin_cos_deg64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub p: [f32; 3],
    pub n: [f32; 3],
    pub uv: [f32; 2],
    pub mat: u32,
    pub owner: u32,
}

#[derive(Clone, Default, Debug)]
pub struct Mesh {
    pub v: Vec<Vertex>,
    pub i: Vec<u32>,
}

/// A turn and a move: `p' = m * p + t`. Rigid, so normals turn with `m`.
#[derive(Clone, Copy, Debug)]
pub struct Xf {
    pub m: [[f32; 3]; 3],
    pub t: [f32; 3],
}

pub fn sc(deg: f32) -> (f32, f32) {
    let (s, c) = sin_cos_deg64(deg as f64);
    (s as f32, c as f32)
}

impl Xf {
    pub const ID: Xf = Xf { m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] };
    pub fn at(t: [f32; 3]) -> Xf {
        Xf { t, ..Xf::ID }
    }
    /// About z (yaw, from +x toward +y), then about y (pitch), then about x (roll), in degrees.
    pub fn turn(yaw: f32, pitch: f32, roll: f32) -> Xf {
        let ((sy, cy), (sp, cp), (sr, cr)) = (sc(yaw), sc(pitch), sc(roll));
        let rz = [[cy, -sy, 0.0], [sy, cy, 0.0], [0.0, 0.0, 1.0]];
        let ry = [[cp, 0.0, sp], [0.0, 1.0, 0.0], [-sp, 0.0, cp]];
        let rx = [[1.0, 0.0, 0.0], [0.0, cr, -sr], [0.0, sr, cr]];
        Xf { m: mul3(&mul3(&rz, &ry), &rx), t: [0.0; 3] }
    }
    pub fn yaw_at(yaw: f32, t: [f32; 3]) -> Xf {
        Xf { t, ..Xf::turn(yaw, 0.0, 0.0) }
    }
    pub fn dir(&self, v: [f32; 3]) -> [f32; 3] {
        let m = &self.m;
        [
            m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
            m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
            m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
        ]
    }
    pub fn point(&self, v: [f32; 3]) -> [f32; 3] {
        let d = self.dir(v);
        [d[0] + self.t[0], d[1] + self.t[1], d[2] + self.t[2]]
    }
    /// `self` after `inner`: first `inner`, then `self`.
    pub fn after(&self, inner: &Xf) -> Xf {
        Xf { m: mul3(&self.m, &inner.m), t: self.point(inner.t) }
    }
    /// A turn about the point `c`.
    pub fn about(self, c: [f32; 3]) -> Xf {
        let d = self.dir(c);
        Xf { m: self.m, t: [c[0] - d[0] + self.t[0], c[1] - d[1] + self.t[1], c[2] - d[2] + self.t[2]] }
    }
}

fn mul3(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    r
}

pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    if l > 0.0 { scale(a, 1.0 / l) } else { [0.0, 0.0, 1.0] }
}

/// What a shape is made of, as its text says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    pub at: [f32; 3],
    pub size: [f32; 3],
    /// Degrees: about z, then y, then x, about the middle of the shape's box.
    pub turn: [f32; 3],
    pub mat: u32,
    /// How many sides a round kind has.
    pub sides: u32,
    /// Prism only: the outline in x and z, as fractions of the size, counter-clockwise seen from -y.
    pub outline: Vec<[f32; 2]>,
    /// Which moving part of the model the shape belongs to (0: the body).
    pub part: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Box,
    Roof,
    Wedge,
    Cylinder,
    Cone,
    Sphere,
    Prism,
}

pub const KINDS: [(&str, Kind); 7] = [
    ("box", Kind::Box),
    ("roof", Kind::Roof),
    ("wedge", Kind::Wedge),
    ("cylinder", Kind::Cylinder),
    ("cone", Kind::Cone),
    ("sphere", Kind::Sphere),
    ("prism", Kind::Prism),
];

impl Mesh {
    pub fn tris(&self) -> usize {
        self.i.len() / 3
    }
    /// Bytes on the GPU: 40 a vertex, 4 an index.
    pub fn bytes(&self) -> usize {
        self.v.len() * 40 + self.i.len() * 4
    }
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in &self.v {
            for k in 0..3 {
                lo[k] = lo[k].min(v.p[k]);
                hi[k] = hi[k].max(v.p[k]);
            }
        }
        (lo, hi)
    }
    /// Adds `o`, moved by `xf`. `owner` replaces the vertices' owner unless it is `u32::MAX`.
    pub fn append(&mut self, o: &Mesh, xf: &Xf, owner: u32) {
        let base = self.v.len() as u32;
        self.v.extend(o.v.iter().map(|v| Vertex { p: xf.point(v.p), n: xf.dir(v.n), owner: if owner == u32::MAX { v.owner } else { owner }, ..*v }));
        self.i.extend(o.i.iter().map(|i| i + base));
    }

    /// A flat polygon (a fan from its first corner). `uv` is in metres along the face.
    fn face(&mut self, xf: &Xf, corners: &[[f32; 3]], mat: u32, tile: f32) {
        let n = norm(cross(sub(corners[1], corners[0]), sub(corners[2], corners[0])));
        // The face's own axes for texture coordinates: u level where it can be, v up.
        let up = if n[2].abs() > 0.99 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
        let u = norm(cross(up, n));
        let v = cross(n, u);
        let base = self.v.len() as u32;
        for c in corners {
            self.v.push(Vertex { p: xf.point(*c), n: xf.dir(n), uv: [dot(*c, u) / tile, dot(*c, v) / tile], mat, owner: 0 });
        }
        for k in 1..corners.len() as u32 - 1 {
            self.i.extend([base, base + k, base + k + 1]);
        }
    }

    /// Adds one shape. `tile` is the size in metres of one repeat of its material's texture.
    pub fn shape(&mut self, s: &Shape, tile: f32) {
        let [sx, sy, sz] = s.size;
        let mid = [sx / 2.0, sy / 2.0, sz / 2.0];
        let xf = Xf::at(s.at).after(&Xf::turn(s.turn[0], s.turn[1], s.turn[2]).about(mid));
        let m = s.mat;
        let first = self.v.len();
        let p = |x: f32, y: f32, z: f32| [x * sx, y * sy, z * sz];
        match s.kind {
            Kind::Box => {
                self.face(&xf, &[p(0., 0., 0.), p(0., 1., 0.), p(1., 1., 0.), p(1., 0., 0.)], m, tile);
                self.face(&xf, &[p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)], m, tile);
                self.face(&xf, &[p(0., 0., 0.), p(1., 0., 0.), p(1., 0., 1.), p(0., 0., 1.)], m, tile);
                self.face(&xf, &[p(1., 1., 0.), p(0., 1., 0.), p(0., 1., 1.), p(1., 1., 1.)], m, tile);
                self.face(&xf, &[p(0., 1., 0.), p(0., 0., 0.), p(0., 0., 1.), p(0., 1., 1.)], m, tile);
                self.face(&xf, &[p(1., 0., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.)], m, tile);
            }
            Kind::Roof => {
                // A gable roof: the ridge runs along x.
                self.face(&xf, &[p(0., 0., 0.), p(0., 1., 0.), p(1., 1., 0.), p(1., 0., 0.)], m, tile);
                self.face(&xf, &[p(0., 0., 0.), p(1., 0., 0.), p(1., 0.5, 1.), p(0., 0.5, 1.)], m, tile);
                self.face(&xf, &[p(1., 1., 0.), p(0., 1., 0.), p(0., 0.5, 1.), p(1., 0.5, 1.)], m, tile);
                self.face(&xf, &[p(0., 1., 0.), p(0., 0., 0.), p(0., 0.5, 1.)], m, tile);
                self.face(&xf, &[p(1., 0., 0.), p(1., 1., 0.), p(1., 0.5, 1.)], m, tile);
            }
            Kind::Wedge => {
                // A ramp: it rises along +x.
                self.face(&xf, &[p(0., 0., 0.), p(0., 1., 0.), p(1., 1., 0.), p(1., 0., 0.)], m, tile);
                self.face(&xf, &[p(0., 0., 0.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 0.)], m, tile);
                self.face(&xf, &[p(1., 0., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.)], m, tile);
                self.face(&xf, &[p(0., 0., 0.), p(1., 0., 0.), p(1., 0., 1.)], m, tile);
                self.face(&xf, &[p(1., 1., 0.), p(0., 1., 0.), p(1., 1., 1.)], m, tile);
            }
            Kind::Cylinder | Kind::Cone => {
                let n = s.sides.clamp(3, 64);
                let cone = s.kind == Kind::Cone;
                let ring: Vec<(f32, f32)> = (0..=n).map(|k| sc(k as f32 * 360.0 / n as f32)).collect();
                let rim = |k: usize, z: f32| p(0.5 + 0.5 * ring[k].1, 0.5 + 0.5 * ring[k].0, z);
                // The side, with normals that turn with it, so it reads as round under a light.
                let slope = if cone { 0.5 * (sx + sy) / 2.0 / sz.max(1e-6) } else { 0.0 };
                for k in 0..n as usize {
                    let base = self.v.len() as u32;
                    for (kk, z) in [(k, 0.0), (k + 1, 0.0), (k + 1, 1.0), (k, 1.0)] {
                        let c = if cone && z == 1.0 { p(0.5, 0.5, 1.0) } else { rim(kk, z) };
                        let nn = norm([ring[kk].1 / sx.max(1e-6), ring[kk].0 / sy.max(1e-6), slope / ((sx + sy) / 2.0).max(1e-6)]);
                        let around = kk as f32 / n as f32 * (sx + sy) * 0.5 * std::f32::consts::PI;
                        self.v.push(Vertex { p: xf.point(c), n: xf.dir(nn), uv: [around / tile, z * sz / tile], mat: m, owner: 0 });
                    }
                    if cone {
                        self.i.extend([base, base + 1, base + 2]);
                    } else {
                        self.i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                    }
                }
                let bottom: Vec<[f32; 3]> = (0..n as usize).rev().map(|k| rim(k, 0.0)).collect();
                self.face(&xf, &bottom, m, tile);
                if !cone {
                    let top: Vec<[f32; 3]> = (0..n as usize).map(|k| rim(k, 1.0)).collect();
                    self.face(&xf, &top, m, tile);
                }
            }
            Kind::Sphere => {
                let n = s.sides.clamp(6, 48);
                let rings = (n / 2).max(3);
                let base = self.v.len() as u32;
                for r in 0..=rings {
                    let (sl, cl) = sc(r as f32 * 180.0 / rings as f32 - 90.0);
                    for k in 0..=n {
                        let (sa, ca) = sc(k as f32 * 360.0 / n as f32);
                        let unit = [cl * ca, cl * sa, sl];
                        let c = p(0.5 + 0.5 * unit[0], 0.5 + 0.5 * unit[1], 0.5 + 0.5 * unit[2]);
                        let nn = norm([unit[0] / sx.max(1e-6), unit[1] / sy.max(1e-6), unit[2] / sz.max(1e-6)]);
                        let uv = [k as f32 / n as f32 * (sx + sy) * 1.57 / tile, r as f32 / rings as f32 * sz * 1.57 / tile];
                        self.v.push(Vertex { p: xf.point(c), n: xf.dir(nn), uv, mat: m, owner: 0 });
                    }
                }
                let w = n + 1;
                for r in 0..rings {
                    for k in 0..n {
                        let (a, b, c, d) = (base + r * w + k, base + r * w + k + 1, base + (r + 1) * w + k + 1, base + (r + 1) * w + k);
                        if r > 0 {
                            self.i.extend([a, b, c]);
                        }
                        if r + 1 < rings {
                            self.i.extend([a, c, d]);
                        }
                    }
                }
            }
            Kind::Prism => {
                // The outline lies in x and z and is pushed through along y.
                let o: Vec<[f32; 2]> = if s.outline.len() >= 3 { s.outline.clone() } else { vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]] };
                let n = o.len();
                for k in 0..n {
                    let (a, b) = (o[k], o[(k + 1) % n]);
                    self.face(&xf, &[p(a[0], 0., a[1]), p(a[0], 1., a[1]), p(b[0], 1., b[1]), p(b[0], 0., b[1])], m, tile);
                }
                for tri in ears(&o) {
                    let near: Vec<[f32; 3]> = tri.iter().map(|&k| p(o[k][0], 0., o[k][1])).collect();
                    let far: Vec<[f32; 3]> = tri.iter().rev().map(|&k| p(o[k][0], 1., o[k][1])).collect();
                    self.face(&xf, &near, m, tile);
                    self.face(&xf, &far, m, tile);
                }
            }
        }
        for v in &mut self.v[first..] {
            v.owner = s.part;
        }
    }
}

/// A simple polygon (counter-clockwise) cut into triangles, by clipping ears.
pub fn ears(o: &[[f32; 2]]) -> Vec<[usize; 3]> {
    let area = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut left: Vec<usize> = (0..o.len()).collect();
    let mut out = Vec::new();
    let mut guard = 0;
    while left.len() > 3 && guard < 10_000 {
        guard += 1;
        let n = left.len();
        let mut cut = None;
        for k in 0..n {
            let (a, b, c) = (left[(k + n - 1) % n], left[k], left[(k + 1) % n]);
            if area(o[a], o[b], o[c]) <= 0.0 {
                continue;
            }
            let inside = left.iter().any(|&q| {
                q != a && q != b && q != c && area(o[a], o[b], o[q]) >= 0.0 && area(o[b], o[c], o[q]) >= 0.0 && area(o[c], o[a], o[q]) >= 0.0
            });
            if !inside {
                cut = Some(k);
                out.push([a, b, c]);
                break;
            }
        }
        match cut {
            Some(k) => {
                left.remove(k);
            }
            None => break,
        }
    }
    if left.len() == 3 {
        out.push([left[0], left[1], left[2]]);
    }
    out
}
