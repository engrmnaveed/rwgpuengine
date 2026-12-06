//! A CPU reference for a frame of the open world, in two layers.
//!
//! **Structure** (exact, integers): which thing owns each pixel. Corners are projected in double
//! precision, snapped to 1/256 of a pixel and filled with whole-number edge tests and the
//! top-left rule, as the engine's reference renderer does today.
//!
//! **Look** (deterministic, floats): the color of each pixel from textures, the sun, shadows,
//! lamps and fog. Only `+ - * /` and `sqrt` are used, so every machine computes the same bytes.
//! The GPU shader (`frame/src/shader.wgsl`) is the same formulas written again.
use crate::mesh::{Mesh, dot, norm, sub};
use crate::modeltext::Material;
use crate::scene::*;
use crate::tex;

pub struct Picture {
    pub w: u32,
    pub h: u32,
    /// RGBA bytes.
    pub rgba: Vec<u8>,
    /// The owner of each pixel, plus one; 0 is the sky.
    pub owner: Vec<u32>,
    /// A number for the flat face each pixel shows (owner, direction, material): where it
    /// changes between neighbours, there is an edge.
    pub face: Vec<u32>,
}

/// A depth map of the scene seen from the sun.
pub struct ShadowMap {
    pub cascade: Cascade,
    pub size: u32,
    pub depth: Vec<f32>,
}

pub struct Textures {
    /// Per texture, per level: `width * width * 4` bytes.
    pub layers: Vec<Vec<Vec<u8>>>,
    /// The same for relief (level 2: slopes and roughness, see `photo::Pack`); empty when there is none.
    pub relief: Vec<Vec<Vec<u8>>>,
    pub size: usize,
}

impl Textures {
    pub fn procedural() -> Textures {
        Textures { layers: (0..tex::TEXTURES.len()).map(tex::generate).collect(), relief: Vec::new(), size: tex::SIZE }
    }
    /// The layers of a pack of photographs (level 1 up), with their smaller copies.
    pub fn from_pack(p: &crate::photo::Pack) -> Textures {
        let mips = |v: &Vec<Vec<u8>>| v.iter().map(|a| tex::mips(a.clone(), p.size)).collect();
        Textures { layers: mips(&p.albedo), relief: mips(&p.relief), size: p.size }
    }
    pub fn bytes(&self) -> usize {
        self.layers.iter().flatten().map(Vec::len).sum()
    }
    pub fn relief_bytes(&self) -> usize {
        self.relief.iter().flatten().map(Vec::len).sum()
    }
    fn texel(&self, set: &[Vec<Vec<u8>>], layer: usize, level: usize, x: i64, y: i64) -> [f32; 4] {
        let w = (self.size >> level).max(1) as i64;
        let (x, y) = (x.rem_euclid(w), y.rem_euclid(w));
        let i = ((y * w + x) * 4) as usize;
        let d = &set[layer][level];
        [d[i] as f32 / 255.0, d[i + 1] as f32 / 255.0, d[i + 2] as f32 / 255.0, d[i + 3] as f32 / 255.0]
    }
    fn bilinear(&self, set: &[Vec<Vec<u8>>], layer: usize, level: usize, u: f32, v: f32) -> [f32; 4] {
        let w = (self.size >> level).max(1) as f32;
        let (x, y) = (u * w - 0.5, v * w - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (xi, yi) = (x0 as i64, y0 as i64);
        let (a, b, c, d) = (
            self.texel(set, layer, level, xi, yi),
            self.texel(set, layer, level, xi + 1, yi),
            self.texel(set, layer, level, xi, yi + 1),
            self.texel(set, layer, level, xi + 1, yi + 1),
        );
        let mut out = [0.0; 4];
        for k in 0..4 {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bot = c[k] + (d[k] - c[k]) * fx;
            out[k] = top + (bot - top) * fy;
        }
        out
    }
    fn trilinear(&self, set: &[Vec<Vec<u8>>], layer: usize, u: f32, v: f32, lod: f32) -> [f32; 4] {
        let levels = set[layer].len();
        let lod = lod.clamp(0.0, (levels - 1) as f32);
        let l0 = lod.floor();
        let f = lod - l0;
        let a = self.bilinear(set, layer, l0 as usize, u, v);
        if f == 0.0 || l0 as usize + 1 >= levels {
            return a;
        }
        let b = self.bilinear(set, layer, l0 as usize + 1, u, v);
        [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f, a[3] + (b[3] - a[3]) * f]
    }
    /// Between two levels, chosen by how many texels one pixel covers (`rho2`: that number squared).
    pub fn sample(&self, layer: usize, u: f32, v: f32, rho2: f32) -> [f32; 4] {
        self.trilinear(&self.layers, layer, u, v, 0.5 * log2(rho2.max(1e-12)))
    }
    /// The relief at the same place, chosen the same way.
    pub fn sample_relief(&self, layer: usize, u: f32, v: f32, rho2: f32) -> [f32; 4] {
        self.trilinear(&self.relief, layer, u, v, 0.5 * log2(rho2.max(1e-12)))
    }
    /// The alpha of the nearest texel of a level (level 4's cut-out).
    pub fn alpha_nearest(&self, layer: usize, u: f32, v: f32, level: usize) -> f32 {
        let w = (self.size >> level).max(1) as f32;
        let x = ((u - u.floor()) * w).floor() as i64;
        let y = ((v - v.floor()) * w).floor() as i64;
        self.texel(&self.layers, layer, level, x, y)[3]
    }
    /// A color layer at a level of detail given outright (the sky's clouds).
    pub fn sample_at(&self, layer: usize, u: f32, v: f32, lod: f32) -> [f32; 4] {
        self.trilinear(&self.layers, layer, u, v, lod)
    }
}

/// The base-2 logarithm from the float's own exponent and a parabola for the rest: exact
/// operations only, within 0.01.
pub fn log2(x: f32) -> f32 {
    let bits = x.to_bits();
    let e = ((bits >> 23) & 255) as i32 - 127;
    let m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    e as f32 + (-0.344_845 * m + 2.024_658) * m - 1.674_873
}

/// A corner in clip space: x, y, w (depth is `near / w`).
type Clip = [f64; 3];

fn clip_poly(poly: &mut Vec<Clip>, tmp: &mut Vec<Clip>, plane: [f64; 3], offset: f64) {
    // Keeps the part where `plane . p + offset >= 0`.
    tmp.clear();
    let side = |p: &Clip| plane[0] * p[0] + plane[1] * p[1] + plane[2] * p[2] + offset;
    for k in 0..poly.len() {
        let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
        let (da, db) = (side(&a), side(&b));
        if da >= 0.0 {
            tmp.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            // Always computed from the same end, so two triangles that share an edge get the same point.
            let (p, q, dp, dq) = if (a[0], a[1], a[2]) < (b[0], b[1], b[2]) { (a, b, da, db) } else { (b, a, db, da) };
            let t = dp / (dp - dq);
            tmp.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t]);
        }
    }
    std::mem::swap(poly, tmp);
}

/// Calls `put(x, y)` for every pixel whose centre the triangle covers. Corners are in pixels
/// times 256. With `cull`, a triangle seen from behind is skipped.
fn fill(p: [[i64; 2]; 3], w: i64, h: i64, cull: bool, mut put: impl FnMut(i64, i64)) {
    let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
    if area == 0 || (cull && area > 0) {
        return;
    }
    // Front faces come out negative here (y points down); turn them so that inside is positive.
    let p = if area < 0 { [p[0], p[2], p[1]] } else { p };
    let x0 = ((p[0][0].min(p[1][0]).min(p[2][0]) - 128 + 255).div_euclid(256)).max(0);
    let x1 = ((p[0][0].max(p[1][0]).max(p[2][0]) - 128).div_euclid(256)).min(w - 1);
    let y0 = ((p[0][1].min(p[1][1]).min(p[2][1]) - 128 + 255).div_euclid(256)).max(0);
    let y1 = ((p[0][1].max(p[1][1]).max(p[2][1]) - 128).div_euclid(256)).min(h - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }
    let edge = |a: [i64; 2], b: [i64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        // A pixel exactly on a top or a left edge is inside; on any other edge it is not.
        let bias = if dy < 0 || (dy == 0 && dx > 0) { 0 } else { -1 };
        (dx, dy, a, bias)
    };
    let edges = [edge(p[0], p[1]), edge(p[1], p[2]), edge(p[2], p[0])];
    for y in y0..=y1 {
        let py = y * 256 + 128;
        for x in x0..=x1 {
            let px = x * 256 + 128;
            if edges.iter().all(|(dx, dy, a, bias)| dx * (py - a[1]) - dy * (px - a[0]) + bias >= 0) {
                put(x, y);
            }
        }
    }
}

/// What the structure pass leaves for each pixel.
pub struct GBuffer {
    pub w: u32,
    pub h: u32,
    /// The triangle that shows, or `u32::MAX`.
    pub tri: Vec<u32>,
    pub depth: Vec<f32>,
}

struct Setup {
    /// The inverse of the matrix of the triangle's clip-space corners: takes a pixel to its weights.
    inv: [[f64; 3]; 3],
}

fn inverse(m: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let c = |a: usize, b: usize, c: usize, d: usize| m[a][b] * m[c][d] - m[a][d] * m[c][b];
    let det = m[0][0] * c(1, 1, 2, 2) - m[0][1] * c(1, 0, 2, 2) + m[0][2] * c(1, 0, 2, 1);
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let k = 1.0 / det;
    Some([
        [c(1, 1, 2, 2) * k, -c(0, 1, 2, 2) * k, c(0, 1, 1, 2) * k],
        [-c(1, 0, 2, 2) * k, c(0, 0, 2, 2) * k, -c(0, 0, 1, 2) * k],
        [c(1, 0, 2, 1) * k, -c(0, 0, 2, 1) * k, c(0, 0, 1, 1) * k],
    ])
}

/// Level 4 (part `leaves`): what cuts a leaf card out of a frame and of a shadow map. A card's
/// pixel stays where the nearest texel of the leaf layer, at the level its distance asks for, has
/// alpha of a half or more; the GPU asks the same question (`shader.wgsl`, `cut`).
pub struct Cut<'t> {
    pub textures: &'t Textures,
    /// Per material: is it a leaf card.
    pub mats: Vec<bool>,
    /// The angle one pixel of the frame covers.
    pub px: f32,
}

impl<'t> Cut<'t> {
    pub fn of(materials: &[Material], textures: &'t Textures, cam: &Camera) -> Option<Cut<'t>> {
        if !crate::level::get().has(crate::level::LEAVES) {
            return None;
        }
        let mats = materials.iter().map(|m| m.texture as usize == tex::LEAFCARD).collect();
        Some(Cut { textures, mats, px: 2.0 * cam.tan_y / cam.h as f32 })
    }
    /// The level for a pixel that covers this many texels.
    pub fn level(&self, texels: f32) -> usize {
        let levels = self.textures.layers[tex::LEAFCARD].len();
        (log2(texels.max(1.0)).floor().max(0.0) as usize).min(levels - 1)
    }
    pub fn keeps(&self, uv: [f32; 2], level: usize) -> bool {
        self.textures.alpha_nearest(tex::LEAFCARD, uv[0], uv[1], level) >= 0.5
    }
}

pub struct Reference<'a> {
    pub mesh: &'a Mesh,
    pub cam: Camera,
    setups: Vec<Option<Setup>>,
    pub g: GBuffer,
}

const GUARD: f64 = 4.0;

impl<'a> Reference<'a> {
    /// The structure pass: fills the depth and the triangle of every pixel.
    pub fn structure(mesh: &'a Mesh, cam: Camera) -> Reference<'a> {
        Self::structure_cut(mesh, cam, None)
    }

    /// [`Reference::structure`], with level 4's leaf cards cut out.
    pub fn structure_cut(mesh: &'a Mesh, cam: Camera, cut: Option<&Cut>) -> Reference<'a> {
        let (w, h) = (cam.w as i64, cam.h as i64);
        let n = (w * h) as usize;
        let mut g = GBuffer { w: cam.w, h: cam.h, tri: vec![u32::MAX; n], depth: vec![0.0; n] };
        let (fx, fy) = (1.0 / (cam.tan_y as f64 * cam.aspect() as f64), 1.0 / cam.tan_y as f64);
        let d3 = |a: [f32; 3]| [a[0] as f64, a[1] as f64, a[2] as f64];
        let (eye, right, up, fwd) = (d3(cam.eye), d3(cam.right), d3(cam.up), d3(cam.fwd));
        let near = cam.near as f64;
        let clip: Vec<Clip> = mesh
            .v
            .iter()
            .map(|v| {
                let d = [v.p[0] as f64 - eye[0], v.p[1] as f64 - eye[1], v.p[2] as f64 - eye[2]];
                let dotd = |a: [f64; 3]| d[0] * a[0] + d[1] * a[1] + d[2] * a[2];
                [dotd(right) * fx, dotd(up) * fy, dotd(fwd)]
            })
            .collect();
        let mut setups = Vec::with_capacity(mesh.i.len() / 3);
        let (mut poly, mut tmp) = (Vec::with_capacity(12), Vec::with_capacity(12));
        for (t, tri) in mesh.i.chunks_exact(3).enumerate() {
            let c = [clip[tri[0] as usize], clip[tri[1] as usize], clip[tri[2] as usize]];
            if c.iter().all(|p| p[2] < near) {
                setups.push(None);
                continue;
            }
            let Some(inv) = inverse([[c[0][0], c[1][0], c[2][0]], [c[0][1], c[1][1], c[2][1]], [c[0][2], c[1][2], c[2][2]]]) else {
                setups.push(None);
                continue;
            };
            setups.push(Some(Setup { inv }));
            poly.clear();
            poly.extend(c);
            clip_poly(&mut poly, &mut tmp, [0.0, 0.0, 1.0], -near);
            for plane in [[-1.0, 0.0, GUARD], [1.0, 0.0, GUARD], [0.0, -1.0, GUARD], [0.0, 1.0, GUARD]] {
                if poly.len() >= 3 {
                    clip_poly(&mut poly, &mut tmp, plane, 0.0);
                }
            }
            if poly.len() < 3 {
                continue;
            }
            let snapped: Vec<[i64; 2]> = poly
                .iter()
                .map(|p| {
                    let sx = (p[0] / p[2] * 0.5 + 0.5) * w as f64;
                    let sy = (0.5 - p[1] / p[2] * 0.5) * h as f64;
                    [(sx * 256.0 + 0.5).floor() as i64, (sy * 256.0 + 0.5).floor() as i64]
                })
                .collect();
            for k in 1..snapped.len() - 1 {
                let cut_here = cut.filter(|c| c.mats[mesh.v[tri[0] as usize].mat as usize]);
                fill([snapped[0], snapped[k], snapped[k + 1]], w, h, true, |x, y| {
                    let nx = (x as f64 + 0.5) / w as f64 * 2.0 - 1.0;
                    let ny = 1.0 - (y as f64 + 0.5) / h as f64 * 2.0;
                    let sum = (inv[0][0] + inv[1][0] + inv[2][0]) * nx + (inv[0][1] + inv[1][1] + inv[2][1]) * ny + (inv[0][2] + inv[1][2] + inv[2][2]);
                    let depth = (near * sum) as f32;
                    let i = (y * w + x) as usize;
                    if let Some(c) = cut_here {
                        if depth <= g.depth[i] {
                            return;
                        }
                        // The weights as the look pass finds them, then the card's texel.
                        let b = [inv[0][0] * nx + inv[0][1] * ny + inv[0][2], inv[1][0] * nx + inv[1][1] * ny + inv[1][2], inv[2][0] * nx + inv[2][1] * ny + inv[2][2]];
                        let kk = 1.0 / (b[0] + b[1] + b[2]);
                        let b = [(b[0] * kk) as f32, (b[1] * kk) as f32, (b[2] * kk) as f32];
                        let v = [&mesh.v[tri[0] as usize], &mesh.v[tri[1] as usize], &mesh.v[tri[2] as usize]];
                        let uv = [v[0].uv[0] * b[0] + v[1].uv[0] * b[1] + v[2].uv[0] * b[2], v[0].uv[1] * b[0] + v[1].uv[1] * b[1] + v[2].uv[1] * b[2]];
                        let pos = [0, 1, 2].map(|a| v[0].p[a] * b[0] + v[1].p[a] * b[1] + v[2].p[a] * b[2]);
                        let along = dot(sub(pos, cam.eye), cam.fwd);
                        let level = c.level(along * c.px * c.textures.size as f32 / tex::CARD);
                        if !c.keeps(uv, level) {
                            return;
                        }
                    }
                    if depth > g.depth[i] {
                        g.depth[i] = depth;
                        g.tri[i] = t as u32;
                    }
                });
            }
        }
        Reference { mesh, cam, setups, g }
    }

    /// The owner of each pixel, plus one; 0 where the sky shows.
    pub fn owners(&self) -> Vec<u32> {
        self.g.tri.iter().map(|&t| if t == u32::MAX { 0 } else { self.mesh.v[self.mesh.i[t as usize * 3] as usize].owner + 1 }).collect()
    }

    /// A number per pixel that changes wherever the owner, the face's direction or its material does.
    pub fn faces(&self) -> Vec<u32> {
        let m = self.mesh;
        self.g
            .tri
            .iter()
            .map(|&t| {
                if t == u32::MAX {
                    return 0;
                }
                let (a, b, c) = (&m.v[m.i[t as usize * 3] as usize], &m.v[m.i[t as usize * 3 + 1] as usize], &m.v[m.i[t as usize * 3 + 2] as usize]);
                let n = norm(crate::mesh::cross(sub(b.p, a.p), sub(c.p, a.p)));
                let q = |v: f32| ((v * 8.0 + 8.5).floor() as u32) & 31;
                1 + ((a.owner.wrapping_mul(2_654_435_761) ^ (a.mat << 15) ^ (q(n[0]) << 10) ^ (q(n[1]) << 5) ^ q(n[2])) & 0x7fff_ffff)
            })
            .collect()
    }

    /// A triangle's three weights at a point of the screen (in pixels, which need not be whole).
    fn weights(&self, t: u32, x: f64, y: f64) -> [f32; 3] {
        let inv = &self.setups[t as usize].as_ref().expect("a drawn triangle has a setup").inv;
        let nx = x / self.cam.w as f64 * 2.0 - 1.0;
        let ny = 1.0 - y / self.cam.h as f64 * 2.0;
        let b = [inv[0][0] * nx + inv[0][1] * ny + inv[0][2], inv[1][0] * nx + inv[1][1] * ny + inv[1][2], inv[2][0] * nx + inv[2][1] * ny + inv[2][2]];
        let k = 1.0 / (b[0] + b[1] + b[2]);
        [(b[0] * k) as f32, (b[1] * k) as f32, (b[2] * k) as f32]
    }

    /// The look pass: a color for every pixel.
    pub fn look(&self, env: &Env, materials: &[Material], lamps: &[Lamp], grid: &LampGrid, textures: &Textures, shadows: &[ShadowMap]) -> Picture {
        if env.flags & LOOK2 != 0 {
            return self.look2(env, materials, lamps, grid, textures, shadows);
        }
        let (w, h) = (self.cam.w as usize, self.cam.h as usize);
        let mut rgba = vec![0u8; w * h * 4];
        let m = self.mesh;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let t = self.g.tri[i];
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let linear = if t == u32::MAX {
                    let nx = (px / w as f64 * 2.0 - 1.0) as f32;
                    let ny = (1.0 - py / h as f64 * 2.0) as f32;
                    sky(env, norm(self.cam.ray(nx, ny)))
                } else {
                    let v = [&m.v[m.i[t as usize * 3] as usize], &m.v[m.i[t as usize * 3 + 1] as usize], &m.v[m.i[t as usize * 3 + 2] as usize]];
                    let b = self.weights(t, px, py);
                    let mix3 = |f: &dyn Fn(usize) -> [f32; 3], b: [f32; 3]| {
                        let (a, bb, c) = (f(0), f(1), f(2));
                        [a[0] * b[0] + bb[0] * b[1] + c[0] * b[2], a[1] * b[0] + bb[1] * b[1] + c[1] * b[2], a[2] * b[0] + bb[2] * b[1] + c[2] * b[2]]
                    };
                    let uv_at = |b: [f32; 3]| [v[0].uv[0] * b[0] + v[1].uv[0] * b[1] + v[2].uv[0] * b[2], v[0].uv[1] * b[0] + v[1].uv[1] * b[1] + v[2].uv[1] * b[2]];
                    let pos = mix3(&|k| v[k].p, b);
                    let n = norm(mix3(&|k| v[k].n, b));
                    let uv = uv_at(b);
                    let (ux, uy) = (uv_at(self.weights(t, px + 1.0, py)), uv_at(self.weights(t, px, py + 1.0)));
                    let s = textures.size as f32;
                    let dx = [(ux[0] - uv[0]) * s, (ux[1] - uv[1]) * s];
                    let dy = [(uy[0] - uv[0]) * s, (uy[1] - uv[1]) * s];
                    let rho2 = (dx[0] * dx[0] + dx[1] * dx[1]).max(dy[0] * dy[0] + dy[1] * dy[1]);
                    let mat = &materials[v[0].mat as usize];
                    let texel = if env.flags & TEX != 0 { textures.sample(mat.texture as usize, uv[0], uv[1], rho2) } else { [1.0, 1.0, 1.0, 0.0] };
                    let along = dot(sub(pos, self.cam.eye), self.cam.fwd);
                    let lit = if env.flags & SHADOW != 0 { shadow(shadows, pos, n, env, along) } else { 1.0 };
                    shade(env, &self.cam, mat, texel, pos, n, lit, lamps, grid)
                };
                let out = encode(linear);
                rgba[i * 4..i * 4 + 4].copy_from_slice(&[out[0], out[1], out[2], 255]);
            }
        }
        Picture { w: w as u32, h: h as u32, rgba, owner: self.owners(), face: self.faces() }
    }
}

impl Reference<'_> {
    /// The look of level 2 (`look2.rs`): the frame's distances and normals first, for the shadow
    /// in corners; then a color for every pixel, exposed; then the glow; then the curve.
    pub fn look2(&self, env: &Env, materials: &[Material], lamps: &[Lamp], grid: &LampGrid, textures: &Textures, shadows: &[ShadowMap]) -> Picture {
        use crate::look2;
        let (w, h) = (self.cam.w as usize, self.cam.h as usize);
        let m = self.mesh;
        let corners = |t: u32| [&m.v[m.i[t as usize * 3] as usize], &m.v[m.i[t as usize * 3 + 1] as usize], &m.v[m.i[t as usize * 3 + 2] as usize]];
        let mix3 = |a: [f32; 3], b: [f32; 3], c: [f32; 3], k: [f32; 3]| [a[0] * k[0] + b[0] * k[1] + c[0] * k[2], a[1] * k[0] + b[1] * k[1] + c[1] * k[2], a[2] * k[0] + b[2] * k[1] + c[2] * k[2]];
        let mut along = vec![0.0f32; w * h];
        let mut normal = vec![[0.0f32, 0.0, 1.0]; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let t = self.g.tri[i];
                if t == u32::MAX {
                    continue;
                }
                let v = corners(t);
                let b = self.weights(t, x as f64 + 0.5, y as f64 + 0.5);
                normal[i] = norm(mix3(v[0].n, v[1].n, v[2].n, b));
                along[i] = self.cam.near / self.g.depth[i];
            }
        }
        // Level 4's part `memory` keeps the prepass's normals and the corner shadow in 8 bits:
        // the reference reads them as the GPU stores them, for the corner shadow and the reflections.
        let bytes = crate::level::get().has(crate::level::MEMORY);
        let normal_q: Vec<[f32; 3]> = if bytes { normal.iter().map(|n| look2::q8_normal(*n)).collect() } else { normal.clone() };
        let ao = if env.flags & AO != 0 { look2::ssao_q(&self.cam, &along, &normal_q, crate::level::get().ao_half, bytes) } else { vec![1.0; w * h] };
        let px = 2.0 * self.cam.tan_y / h as f32;
        let exposure = if env.flags & CURVE2 != 0 { env.exposure } else { 1.0 };
        let mut lin = vec![[0.0f32; 3]; w * h];
        let mut kr = vec![0.0f32; w * h];
        // SPIKE_DEBUG=ao: the shadow in corners alone, as grey.
        let debug_ao = std::env::var("SPIKE_DEBUG").is_ok_and(|v| v == "ao");
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let t = self.g.tri[i];
                let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
                let c = if t == u32::MAX {
                    let nx = (fx / w as f64 * 2.0 - 1.0) as f32;
                    let ny = (1.0 - fy / h as f64 * 2.0) as f32;
                    look2::sky2(env, norm(self.cam.ray(nx, ny)), textures, self.cam.eye, px)
                } else {
                    let v = corners(t);
                    let b = self.weights(t, fx, fy);
                    let uv_at = |b: [f32; 3]| [v[0].uv[0] * b[0] + v[1].uv[0] * b[1] + v[2].uv[0] * b[2], v[0].uv[1] * b[0] + v[1].uv[1] * b[1] + v[2].uv[1] * b[2]];
                    let pos = mix3(v[0].p, v[1].p, v[2].p, b);
                    let n = normal[i];
                    let uv = uv_at(b);
                    let (ux, uy) = (uv_at(self.weights(t, fx + 1.0, fy)), uv_at(self.weights(t, fx, fy + 1.0)));
                    let s = textures.size as f32;
                    let dx = [(ux[0] - uv[0]) * s, (ux[1] - uv[1]) * s];
                    let dy = [(uy[0] - uv[0]) * s, (uy[1] - uv[1]) * s];
                    let rho2 = (dx[0] * dx[0] + dx[1] * dx[1]).max(dy[0] * dy[0] + dy[1] * dy[1]);
                    let mat = &materials[v[0].mat as usize];
                    let mut texel = if env.flags & TEX != 0 { textures.sample(mat.texture as usize, uv[0], uv[1], rho2) } else { [1.0, 1.0, 1.0, 0.0] };
                    if mat.texture as usize == tex::LEAFCARD {
                        // A leaf card's alpha is its cut, not glass.
                        texel[3] = 0.0;
                    }
                    let relief = if env.flags & RELIEF != 0 && !textures.relief.is_empty() { textures.sample_relief(mat.texture as usize, uv[0], uv[1], rho2) } else { [0.5, 0.5, 0.0, 0.0] };
                    let along_fwd = dot(sub(pos, self.cam.eye), self.cam.fwd);
                    let lit = if env.flags & SHADOW != 0 { shadow(shadows, pos, n, env, along_fwd) } else { 1.0 };
                    let (c, k) = look2::shade2(env, &self.cam, mat, texel, relief, pos, n, lit, ao[i], lamps, grid, textures, px);
                    kr[i] = k;
                    c
                };
                lin[i] = [c[0] * exposure, c[1] * exposure, c[2] * exposure];
                if debug_ao {
                    lin[i] = [ao[i] * 0.6; 3];
                }
            }
        }
        if env.flags & REFLECT != 0 {
            // Level 4: the reflection pass over the frame's own light.
            let base = lin.clone();
            for i in 0..w * h {
                let k = kr[i];
                if k <= 0.0 {
                    continue;
                }
                let (x, y) = (i % w, i / w);
                let nx = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
                let ny = 1.0 - (y as f32 + 0.5) / h as f32 * 2.0;
                let p = [0, 1, 2].map(|a| self.cam.eye[a] + self.cam.ray(nx, ny)[a] * along[i]);
                let n = normal_q[i];
                let to_eye = sub(self.cam.eye, p);
                let dist = dot(to_eye, to_eye).sqrt();
                let v = [to_eye[0] / dist, to_eye[1] / dist, to_eye[2] / dist];
                let nv = dot(n, v);
                let r = [n[0] * 2.0 * nv - v[0], n[1] * 2.0 * nv - v[1], n[2] * 2.0 * nv - v[2]];
                let fb = look2::reflected(env, r, textures, self.cam.eye, px);
                let mut refl = [fb[0] * exposure, fb[1] * exposure, fb[2] * exposure];
                if let Some((hit, fade)) = look2::ssr(&self.cam, &along, &base, p, r) {
                    refl = [0, 1, 2].map(|a| refl[a] + (hit[a] - refl[a]) * fade);
                }
                if env.flags & FOG != 0 {
                    let fo = dist * env.fog;
                    let keep = 1.0 / (1.0 + fo * fo * 3.0);
                    let hc = look2::haze_colour(env, v, env.flags);
                    let hz = [hc[0] * exposure, hc[1] * exposure, hc[2] * exposure];
                    refl = [0, 1, 2].map(|a| hz[a] + (refl[a] - hz[a]) * keep);
                }
                lin[i] = [0, 1, 2].map(|a| base[i][a] * (1.0 - k) + refl[a] * k);
            }
        }
        if env.flags & BLOOM != 0 {
            look2::bloom(&mut lin, w, h, env.bloom);
        }
        let mut rgba = vec![0u8; w * h * 4];
        for (i, c) in lin.iter().enumerate() {
            let out = if env.flags & CURVE2 != 0 { look2::encode2(*c) } else { encode(*c) };
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[out[0], out[1], out[2], 255]);
        }
        Picture { w: w as u32, h: h as u32, rgba, owner: self.owners(), face: self.faces() }
    }
}

/// The sun's depth map of the whole mesh for one cascade.
pub fn shadow_map(mesh: &Mesh, cascade: Cascade) -> ShadowMap {
    shadow_map_cut(mesh, cascade, None)
}

/// [`shadow_map`], with level 4's leaf cards cut out at the level a texel of the map asks for.
pub fn shadow_map_cut(mesh: &Mesh, cascade: Cascade, cut: Option<&Cut>) -> ShadowMap {
    let size = SHADOW_SIZE as i64;
    let mut depth = vec![1.0f32; (size * size) as usize];
    let placed: Vec<[f32; 3]> = mesh.v.iter().map(|v| cascade.place(v.p)).collect();
    for tri in mesh.i.chunks_exact(3) {
        let c = [placed[tri[0] as usize], placed[tri[1] as usize], placed[tri[2] as usize]];
        if c.iter().all(|p| p[0] < -1.0) || c.iter().all(|p| p[0] > 1.0) || c.iter().all(|p| p[1] < -1.0) || c.iter().all(|p| p[1] > 1.0) {
            continue;
        }
        let px = |p: [f32; 3]| [(p[0] as f64 * 0.5 + 0.5) * size as f64, (0.5 - p[1] as f64 * 0.5) * size as f64];
        let s = [px(c[0]), px(c[1]), px(c[2])];
        let snap = |p: [f64; 2]| [(p[0] * 256.0 + 0.5).floor() as i64, (p[1] * 256.0 + 0.5).floor() as i64];
        // The depth is a plane over the map: d = d0 + gx * (x - x0) + gy * (y - y0).
        let (e1, e2) = ([s[1][0] - s[0][0], s[1][1] - s[0][1]], [s[2][0] - s[0][0], s[2][1] - s[0][1]]);
        let det = e1[0] * e2[1] - e1[1] * e2[0];
        if det == 0.0 {
            continue;
        }
        let (d1, d2) = ((c[1][2] - c[0][2]) as f64, (c[2][2] - c[0][2]) as f64);
        let gx = (d1 * e2[1] - d2 * e1[1]) / det;
        let gy = (d2 * e1[0] - d1 * e2[0]) / det;
        let cut_here = cut.filter(|cc| cc.mats[mesh.v[tri[0] as usize].mat as usize]);
        fill([snap(s[0]), snap(s[1]), snap(s[2])], size, size, false, |x, y| {
            let d = (c[0][2] as f64 + gx * (x as f64 + 0.5 - s[0][0]) + gy * (y as f64 + 0.5 - s[0][1])) as f32;
            let i = (y * size + x) as usize;
            if let Some(cc) = cut_here {
                // The map is a parallel view: the weights are the triangle's own, in the map's plane.
                let (px, py) = (x as f64 + 0.5 - s[0][0], y as f64 + 0.5 - s[0][1]);
                let b1 = ((px * e2[1] - py * e2[0]) / det) as f32;
                let b2 = ((e1[0] * py - e1[1] * px) / det) as f32;
                let b0 = 1.0 - b1 - b2;
                let v = [&mesh.v[tri[0] as usize], &mesh.v[tri[1] as usize], &mesh.v[tri[2] as usize]];
                let uv = [v[0].uv[0] * b0 + v[1].uv[0] * b1 + v[2].uv[0] * b2, v[0].uv[1] * b0 + v[1].uv[1] * b1 + v[2].uv[1] * b2];
                let texel = 2.0 * cascade.radius / SHADOW_SIZE as f32;
                if !cc.keeps(uv, cc.level(texel * cc.textures.size as f32 / tex::CARD)) {
                    return;
                }
            }
            if d < depth[i] {
                depth[i] = d;
            }
        });
    }
    ShadowMap { cascade, size: SHADOW_SIZE, depth }
}

/// How much of the sun reaches a point: 1 in the open, 0 in shadow, nine taps in between.
pub fn shadow(maps: &[ShadowMap], pos: [f32; 3], n: [f32; 3], env: &Env, along: f32) -> f32 {
    let Some(map) = maps.iter().find(|m| along < m.cascade.until) else { return 1.0 };
    let texel = 2.0 * map.cascade.radius / map.size as f32;
    let ndl = dot(n, env.sun_dir).max(0.0);
    // Step off the surface along its normal, more where the sun grazes it.
    let off = texel * (1.0 + 2.0 * (1.0 - ndl));
    let p = map.cascade.place([pos[0] + n[0] * off, pos[1] + n[1] * off, pos[2] + n[2] * off]);
    let bias = 0.6 * texel / (2.0 * map.cascade.reach);
    let (fx, fy) = ((p[0] * 0.5 + 0.5) * map.size as f32, (0.5 - p[1] * 0.5) * map.size as f32);
    let (cx, cy) = (fx.floor() as i64, fy.floor() as i64);
    let mut lit = 0.0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (x, y) = (cx + dx, cy + dy);
            let open = if x < 0 || y < 0 || x >= map.size as i64 || y >= map.size as i64 { true } else { p[2] - bias <= map.depth[(y * map.size as i64 + x) as usize] };
            if open {
                lit += 1.0;
            }
        }
    }
    lit / 9.0
}

/// The color of the sky in a direction of unit length.
pub fn sky(env: &Env, dir: [f32; 3]) -> [f32; 3] {
    let t = dir[2].max(0.0).sqrt();
    let mut c = lerp3(env.horizon, env.zenith, t);
    let d = dot(dir, env.sun_dir).max(0.0);
    let d2 = d * d;
    let d4 = d2 * d2;
    let d8 = d4 * d4;
    let d32 = d8 * d8 * d8 * d8;
    let halo = d32 * d32 * 0.25;
    let disc = ((d - 0.9994) / 0.0003).clamp(0.0, 1.0) * 6.0;
    for k in 0..3 {
        c[k] += env.sun[k] * (halo + disc);
    }
    c
}

/// The look: one surface point to linear light. `texel` is the texture's color and alpha as
/// sampled, `lit` what the shadow test gave.
#[allow(clippy::too_many_arguments)]
pub fn shade(env: &Env, cam: &Camera, mat: &Material, texel: [f32; 4], pos: [f32; 3], n: [f32; 3], lit: f32, lamps: &[Lamp], grid: &LampGrid) -> [f32; 3] {
    let tint = [mat.color[0] as f32 / 255.0, mat.color[1] as f32 / 255.0, mat.color[2] as f32 / 255.0];
    // Alpha: above 0 the texture keeps its own color; above a half it shines at night.
    let own = (texel[3] * 2.0).min(1.0);
    let shine = (texel[3] * 2.0 - 1.0).max(0.0);
    // A window that is lit at night is dark glass by day.
    let dim = 1.0 - shine * (1.0 - env.night) * 0.8;
    let mut albedo = [0.0; 3];
    for k in 0..3 {
        let base = texel[k] * (tint[k] + (1.0 - tint[k]) * own) * dim;
        albedo[k] = base * base;
    }
    let to_eye = sub(cam.eye, pos);
    let dist = dot(to_eye, to_eye).sqrt();
    let v = [to_eye[0] / dist, to_eye[1] / dist, to_eye[2] / dist];
    let ndl = dot(n, env.sun_dir).max(0.0);
    let amb = lerp3(env.ground, env.sky, n[2] * 0.5 + 0.5);
    let mut spec = 0.0;
    if env.flags & SPEC != 0 {
        let half = norm([env.sun_dir[0] + v[0], env.sun_dir[1] + v[1], env.sun_dir[2] + v[2]]);
        let s = dot(n, half).max(0.0);
        let s2 = s * s;
        let s4 = s2 * s2;
        let s8 = s4 * s4;
        let s32 = s8 * s8 * s8 * s8;
        let gloss = (1.0 - mat.rough) + own * 0.5;
        spec = gloss * gloss * s32 * ndl * lit * 0.6;
    }
    let mut c = [0.0; 3];
    for k in 0..3 {
        c[k] = albedo[k] * (env.sun[k] * ndl * lit + amb[k]) + env.sun[k] * spec;
    }
    if env.flags & LAMPS != 0 && env.night > 0.0 {
        for &li in grid.at(pos[0], pos[1]) {
            let l = &lamps[li as usize];
            let d = sub(l.pos, pos);
            let d2 = dot(d, d);
            let r2 = l.radius * l.radius;
            if d2 < r2 {
                let fall = 1.0 - d2 / r2;
                let facing = (dot(n, d) / d2.sqrt().max(1e-4)).max(0.0) * 0.85 + 0.15;
                let k = fall * fall * facing * env.night;
                for ch in 0..3 {
                    c[ch] += albedo[ch] * l.color[ch] * k;
                }
            }
        }
    }
    let glow = (mat.glow + shine * 1.1) * env.night;
    for k in 0..3 {
        c[k] += albedo[k] * glow;
    }
    if env.flags & FOG != 0 {
        let f = dist * env.fog;
        let keep = 1.0 / (1.0 + f * f * 3.0);
        for k in 0..3 {
            c[k] = env.horizon[k] + (c[k] - env.horizon[k]) * keep;
        }
    }
    c
}

/// Linear light to the byte that is stored: a filmic curve, then the display's curve.
pub fn encode(c: [f32; 3]) -> [u8; 3] {
    let mut out = [0u8; 3];
    for k in 0..3 {
        let x = c[k].max(0.0);
        // Narkowicz's fit of the ACES curve.
        let t = ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0);
        // The sRGB curve from three square roots (within 0.003 of the exact one).
        let s1 = t.sqrt();
        let s2 = s1.sqrt();
        let s3 = s2.sqrt();
        let e = (0.585_122_4 * s1 + 0.783_140_3 * s2 - 0.368_262_7 * s3).clamp(0.0, 1.0);
        out[k] = (e * 255.0 + 0.5).floor() as u8;
    }
    out
}

/// The whole reference frame of a scene.
pub fn render(scene: &Scene, cam: Camera, env: &Env, textures: &Textures) -> Picture {
    render_flat(scene, &scene.flat_for(&cam), cam, env, textures)
}

/// [`render`] with the scene's mesh already flattened (`scene.flat()`), for several frames.
pub fn render_flat(scene: &Scene, flat: &Mesh, cam: Camera, env: &Env, textures: &Textures) -> Picture {
    let cut = Cut::of(&scene.materials, textures, &cam);
    let maps: Vec<ShadowMap> = if env.flags & SHADOW != 0 { cascades(&cam, env, SPLIT, SHADOW_FAR).into_iter().map(|c| shadow_map_cut(flat, c, cut.as_ref())).collect() } else { Vec::new() };
    Reference::structure_cut(flat, cam, cut.as_ref()).look(env, &scene.materials, &scene.lamps, &scene.grid, textures, &maps)
}

pub const SPLIT: f32 = 32.0;
pub const SHADOW_FAR: f32 = 220.0;
