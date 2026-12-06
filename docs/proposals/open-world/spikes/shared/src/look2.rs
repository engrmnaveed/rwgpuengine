//! The look of level 2 (piece E9), for the CPU reference: lamps that light pools, shadow in
//! corners from the frame's depth, relief from the photographs' maps, glass that shows the sky, a
//! sky with clouds, an exposure and a filmic curve, a glow around bright lights.
//!
//! Only `+ - * /` and `sqrt`, as the rest of the reference, so every machine computes the same
//! bytes. `frame/src/shader.wgsl` writes the same formulas again in the same order; where the two
//! must agree on a table (the samples of the corner shadow), both hold the same decimal numbers.
use crate::mesh::{cross, dot, norm, sub};
use crate::modeltext::Material;
use crate::refcpu::{Textures, log2};
use crate::scene::*;

/// The clouds: a layer this high, one repeat of its texture this many metres across.
pub const CLOUD_HEIGHT: f32 = 1500.0;
pub const CLOUD_SPAN: f32 = 6000.0;
/// The shadow in corners: how far a point looks, in metres (more far away), and how many samples.
pub const AO_RADIUS: f32 = 0.6;
pub const AO_SAMPLES: usize = 12;
/// The glow: how many halvings, and how bright a pixel must be (after exposure) to glow.
pub const BLOOM_LEVELS: usize = 5;
pub const BLOOM_FROM: f32 = 1.0;

/// Directions in a half ball about +z, and how far along each a sample goes (a fraction of the radius).
pub const KERNEL: [[f32; 4]; AO_SAMPLES] = [
    [0.263778, 0.000000, 0.964583, 0.079102],
    [-0.330758, 0.303002, 0.893750, 0.516602],
    [0.049672, -0.565987, 0.822917, 0.165039],
    [0.401003, 0.523037, 0.752083, 0.711914],
    [-0.720860, -0.127510, 0.681250, 0.282227],
    [0.668322, -0.425132, 0.610417, 0.938477],
    [-0.218569, 0.813067, 0.539583, 0.430664],
    [-0.407133, -0.783911, 0.468750, 0.118164],
    [0.861754, 0.314711, 0.397917, 0.610352],
    [-0.873502, 0.360569, 0.327083, 0.219727],
    [0.409694, -0.875492, 0.256250, 0.821289],
    [0.294094, 0.937619, 0.185417, 0.352539],
];
/// Sixteen turns of the samples about the surface's normal, one per pixel of a 4 x 4 tile.
pub const ROT: [[f32; 2]; 16] = [
    [0.980795, 0.195042],
    [0.831497, 0.555529],
    [0.555611, 0.831442],
    [0.195139, 0.980776],
    [-0.195042, 0.980795],
    [-0.555529, 0.831497],
    [-0.831442, 0.555611],
    [-0.980776, 0.195139],
    [-0.980795, -0.195042],
    [-0.831497, -0.555529],
    [-0.555611, -0.831442],
    [-0.195139, -0.980776],
    [0.195042, -0.980795],
    [0.555529, -0.831497],
    [0.831442, -0.555611],
    [0.980776, -0.195139],
];
/// Which turn a pixel of the tile takes: neighbours far apart in the list.
pub const TILE: [usize; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sc(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// A surface's own axes: u level where it can be, v up the surface (the rule of `Mesh::face`).
pub fn axes(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let up = if n[2].abs() > 0.99 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let u = norm(cross(up, n));
    (u, cross(n, u))
}

/// The sky in a direction of unit length. `px` is the angle one pixel covers, for the clouds'
/// level of detail; `eye` is where the clouds are seen from.
pub fn sky2(env: &Env, dir: [f32; 3], textures: &Textures, eye: [f32; 3], px: f32) -> [f32; 3] {
    let h = dir[2].max(0.0);
    let mut c = lerp3(env.horizon, env.zenith, h.sqrt());
    let cosd = dot(dir, env.sun_dir);
    let d = cosd.max(0.0);
    // The sun's halo: Henyey and Greenstein's forward scattering with g = 0.8.
    let k = 1.64 - 1.6 * cosd;
    let mie = 0.36 / (k * k.sqrt());
    let disc = ((d - 0.9994) / 0.0003).clamp(0.0, 1.0) * 6.0;
    let sunlit = 1.0 - env.night;
    c = add(c, sc(env.sun, mie * 0.006 * sunlit + disc));
    if env.flags & SKY2 != 0 && env.clouds > 0.0 && dir[2] > 0.0 && textures.layers.len() > CLOUDS {
        let z = dir[2].max(0.02);
        let t = CLOUD_HEIGHT / z;
        let (u, v) = ((eye[0] + dir[0] * t) / CLOUD_SPAN, (eye[1] + dir[1] * t) / CLOUD_SPAN);
        // How many texels of the layer one pixel covers, seen this slanted.
        let texels = t * px / z.max(0.05) * textures.size as f32 / CLOUD_SPAN;
        let dens = textures.sample_at(CLOUDS, u, v, log2(texels.max(1e-6)))[0];
        let a = ((dens * 1.6 - (1.0 - env.clouds) * 0.6).clamp(0.0, 1.0)) * smooth(0.0, 0.22, dir[2]);
        // A cloud's top is lit by the sun; its thick middle is grey; at night the town lights it from below.
        let bright = add(sc(env.sun, 0.34 * sunlit), sc(env.sky, 0.9));
        let grey = add(sc(env.sun, 0.12 * sunlit), sc(env.sky, 0.75));
        let mut cloud = lerp3(bright, grey, (dens * 1.4).min(1.0));
        cloud = add(cloud, sc(env.sun, mie * 0.02 * sunlit * (1.0 - dens)));
        cloud = add(cloud, sc(env.horizon, 1.5 * env.night));
        c = lerp3(c, cloud, a);
    }
    c
}

/// The clouds' layer in the texture array (the last of `tex::EXTRA`).
pub const CLOUDS: usize = crate::tex::TEXTURES.len() + crate::tex::EXTRA.len() - 1;

/// What glass or wet ground reflects where the frame does not hold it: the sky, and below the
/// horizon and just above it the street and its far side.
pub fn reflected(env: &Env, r: [f32; 3], textures: &Textures, eye: [f32; 3], px: f32) -> [f32; 3] {
    let street = sc(add(sc(env.sun, 0.22 * (1.0 - env.night)), env.sky), 0.32);
    let up = smooth(-0.02, 0.2, r[2]);
    let sky = if up > 0.0 { sky2(env, norm([r[0], r[1], r[2].max(0.001)]), textures, eye, px) } else { street };
    lerp3(street, sky, up)
}

/// Level 4: puddles by rule, a smooth value from 0 to 1 over cells of 2.5 m (whole numbers hashed
/// at the cells' corners, eased between them).
pub fn puddles(x: f32, y: f32) -> f32 {
    noise2(x / 2.5, y / 2.5, 733)
}

/// Level 4 (part `wear`): how much darker a surface is from wear, by rule. On a wall: dirt rising
/// from its foot for about a metre and a half, and streaks down it (noise narrow across the wall
/// and long down it). On the ground: grime in patches of several metres.
pub fn wear(pos: [f32; 3], ng: [f32; 3]) -> f32 {
    if ng[2].abs() < 0.3 {
        let along = pos[0] * ng[1].abs() + pos[1] * ng[0].abs();
        let foot = (1.0 - smooth(0.0, 1.5, pos[2] - 0.15)) * (0.22 + 0.12 * noise2(along / 1.7, 0.5, 761));
        let streak = smooth(0.55, 0.9, noise2(along / 0.32, pos[2] / 3.8, 767)) * 0.16;
        foot.max(streak)
    } else if ng[2] > 0.9 {
        smooth(0.35, 0.8, noise2(pos[0] / 6.0, pos[1] / 6.0, 773)) * 0.18
    } else {
        0.0
    }
}

/// Smooth noise by rule from 0 to 1: whole-number hashes at the corners of unit cells, eased.
pub fn noise2(fx: f32, fy: f32, seed: u32) -> f32 {
    let (ix, iy) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - ix, fy - iy);
    let h = |a: f32, b: f32| (crate::tex::hash(a as i32 as u32, b as i32 as u32, seed) & 1023) as f32 / 1023.0;
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let top = h(ix, iy) + (h(ix + 1.0, iy) - h(ix, iy)) * sx;
    let bot = h(ix, iy + 1.0) + (h(ix + 1.0, iy + 1.0) - h(ix, iy + 1.0)) * sx;
    top + (bot - top) * sy
}

/// One surface point to linear light, level 2. `relief` is the relief texel as sampled, `ao` the
/// shadow in corners (1: open), `px` the angle one pixel covers. With level 4's `REFLECT` the
/// second number is how much of the point is its reflection, left for the reflection pass.
#[allow(clippy::too_many_arguments)]
pub fn shade2(
    env: &Env,
    cam: &Camera,
    mat: &Material,
    texel: [f32; 4],
    relief: [f32; 4],
    pos: [f32; 3],
    ng: [f32; 3],
    lit: f32,
    ao: f32,
    lamps: &[Lamp],
    grid: &LampGrid,
    textures: &Textures,
    px: f32,
) -> ([f32; 3], f32) {
    let f = env.flags;
    let tint = [mat.color[0] as f32 / 255.0, mat.color[1] as f32 / 255.0, mat.color[2] as f32 / 255.0];
    let own = (texel[3] * 2.0).min(1.0);
    let shine = (texel[3] * 2.0 - 1.0).max(0.0);
    let glassy = if f & GLASS != 0 { own.max(if mat.rough < 0.15 { 1.0 } else { 0.0 }) } else { 0.0 };
    let dim = 1.0 - shine * (1.0 - env.night) * 0.8;
    let mut albedo = [0.0; 3];
    for k in 0..3 {
        let base = texel[k] * (tint[k] + (1.0 - tint[k]) * own) * dim;
        albedo[k] = base * base;
    }
    // Level 4: wet ground darkens and turns glossy, more in its puddles.
    let wet = if f & WET != 0 && ng[2] > 0.9 && pos[2] < 0.4 { env.wet } else { 0.0 };
    let pud = if wet > 0.0 { smooth(0.5, 0.7, puddles(pos[0], pos[1])) } else { 0.0 };
    if wet > 0.0 {
        albedo = sc(albedo, 1.0 - 0.5 * wet);
    }
    if f & WEAR != 0 {
        albedo = sc(albedo, 1.0 - wear(pos, ng));
    }
    let (mut n, mut rough) = (ng, mat.rough);
    if f & RELIEF != 0 && relief[3] > 0.5 {
        let (u, v) = axes(ng);
        let (tx, ty) = (relief[0] * 2.0 - 1.0, relief[1] * 2.0 - 1.0);
        let tz = (1.0 - tx * tx - ty * ty).max(0.0).sqrt();
        n = norm(add(add(sc(u, tx), sc(v, ty)), sc(ng, tz)));
        rough = relief[2];
    }
    if wet > 0.0 {
        rough = (rough * (1.0 - wet * (0.6 + 0.4 * pud))).max(0.04);
    }
    let to_eye = sub(cam.eye, pos);
    let dist = dot(to_eye, to_eye).sqrt();
    let v = sc(to_eye, 1.0 / dist);
    // A slope of the relief never lights a face that looks away from the sun.
    let ndl = dot(n, env.sun_dir).max(0.0).min(dot(ng, env.sun_dir).max(0.0) * 4.0);
    let occ = if f & AO != 0 { ao } else { 1.0 };
    let mut amb = sc(lerp3(env.ground, env.sky, n[2] * 0.5 + 0.5), occ);
    if f & LIGHT != 0 {
        // Light from the sunlit ground onto faces that look down or sideways, and more of the sky
        // where the sun does not reach.
        let bounce = 0.28 * env.sun_dir[2].max(0.0) * (0.5 - 0.5 * n[2]) * (1.0 - env.night);
        amb = add(amb, sc(env.sun, bounce * occ));
        amb = sc(amb, 1.0 + 0.25 * (1.0 - lit) * (1.0 - env.night));
    }
    // The sun's shine: a power that follows the roughness, with Schlick's Fresnel.
    let half = norm(add(env.sun_dir, v));
    let s = dot(n, half).max(0.0);
    let gloss = 1.0 - rough;
    let p = gloss * gloss * 9.0;
    let k0 = (p.floor() as usize).min(9);
    let fr = p - k0 as f32;
    let mut pw = [0.0f32; 11];
    let mut q = s;
    for slot in pw.iter_mut() {
        q *= q;
        *slot = q;
    }
    let sp = pw[k0] + (pw[k0 + 1] - pw[k0]) * fr;
    let e = (2u32 << k0) as f32 * (1.0 + fr);
    let vh = (1.0 - dot(v, half).max(0.0)).max(0.0);
    let vh2 = vh * vh;
    let fres = 0.04 + 0.96 * vh2 * vh2 * vh;
    let spec = (e + 2.0) / 8.0 * sp * fres * ndl * lit;
    let mut c = [0.0; 3];
    for k in 0..3 {
        c[k] = albedo[k] * (env.sun[k] * ndl * lit + amb[k]) + env.sun[k] * spec;
    }
    let mut kr = 0.0;
    if glassy > 0.0 || wet > 0.0 {
        // The sky in the glass (or the wet ground); below the horizon, and just above it, the
        // street and the far side.
        let nv = dot(n, v);
        let r = sub(sc(n, 2.0 * nv), v);
        let cv = (1.0 - nv.max(0.0)).max(0.0);
        let cv2 = cv * cv;
        let fr = 0.04 + 0.96 * cv2 * cv2 * cv;
        let k_glass = glassy * (0.14 + 0.86 * fr) * (1.0 - 0.7 * shine * env.night);
        let k_wet = wet * (0.06 + 0.46 * pud) * (0.25 + 0.75 * fr);
        let k = k_glass.max(k_wet);
        if f & REFLECT != 0 {
            kr = k;
        } else {
            c = lerp3(c, reflected(env, r, textures, cam.eye, px), k);
        }
    }
    if f & LAMPS != 0 && env.night > 0.0 {
        for &li in grid.at(pos[0], pos[1]) {
            let l = &lamps[li as usize];
            let d = sub(l.pos, pos);
            let d2 = dot(d, d);
            let r2 = l.radius * l.radius;
            if d2 < r2 {
                let k = if f & NIGHT2 != 0 {
                    // The light falls off as the square of the distance, inside a window that ends at
                    // the lamp's reach, and mostly downward from the lamp's head.
                    let x = d2 / r2;
                    let w = (1.0 - x * x) * (1.0 - x * x);
                    let dl = d2.sqrt().max(1e-4);
                    let down = d[2] / dl;
                    let cone = ((down - 0.25) / 0.55).clamp(0.0, 1.0);
                    let facing = (dot(n, d) / dl).max(0.0);
                    w / (d2 + 1.0) * (0.12 + 0.88 * cone * cone) * facing * env.lamp_gain * (0.5 + 0.5 * occ)
                } else {
                    let fall = 1.0 - d2 / r2;
                    fall * fall * ((dot(n, d) / d2.sqrt().max(1e-4)).max(0.0) * 0.85 + 0.15)
                };
                for ch in 0..3 {
                    c[ch] += albedo[ch] * l.color[ch] * k * env.night;
                }
                if wet > 0.0 {
                    // The lamp in the wet ground: a sharp shine, stronger in the puddles.
                    let dl = d2.sqrt().max(1e-4);
                    let hl = norm(add(sc(d, 1.0 / dl), v));
                    let mut s = dot(n, hl).max(0.0);
                    for _ in 0..7 {
                        s *= s;
                    }
                    let x = d2 / r2;
                    let w = (1.0 - x * x) * (1.0 - x * x);
                    let shine = s * (1.5 + 4.5 * pud) * wet * w * env.night * env.lamp_gain * 4.0 / (d2 + 1.0);
                    for ch in 0..3 {
                        c[ch] += l.color[ch] * shine;
                    }
                }
            }
        }
    }
    let glow = (mat.glow + shine * if f & NIGHT2 != 0 { env.window_glow } else { 1.1 }) * env.night;
    for k in 0..3 {
        c[k] += albedo[k] * glow;
    }
    if f & FOG != 0 {
        let fo = dist * env.fog;
        let keep = 1.0 / (1.0 + fo * fo * 3.0);
        let haze = haze_colour(env, v, f);
        for k in 0..3 {
            c[k] = haze[k] + (c[k] - haze[k]) * keep;
        }
    }
    (c, kr)
}

/// The fog's color: the horizon's, and with level 4's `LIGHT` a share of the sun's toward the sun.
pub fn haze_colour(env: &Env, v: [f32; 3], f: u32) -> [f32; 3] {
    if f & LIGHT == 0 {
        return env.horizon;
    }
    let toward = (-dot(v, env.sun_dir)).max(0.0);
    let t2 = toward * toward;
    add(env.horizon, sc(env.sun, 0.06 * t2 * t2 * (1.0 - env.night)))
}

/// Level 4: what a reflective pixel sees, from the frame itself: the reflected ray is walked
/// through the frame, steps growing, until it passes behind what the frame holds there (then four
/// halvings find the place); the frame's light at that place, faded toward the frame's edges.
/// `light` is the frame's exposed light. `None` when the ray leaves the frame or finds nothing.
pub fn ssr(cam: &Camera, along: &[f32], light: &[[f32; 3]], p: [f32; 3], r: [f32; 3]) -> Option<([f32; 3], f32)> {
    let (w, h) = (cam.w as usize, cam.h as usize);
    let (tx, ty) = (cam.tan_y * cam.aspect(), cam.tan_y);
    let probe = |t: f32| -> Option<(usize, f32, f32, f32)> {
        let q = add(p, sc(r, t));
        let d = sub(q, cam.eye);
        let a = dot(d, cam.fwd);
        if a <= cam.near {
            return None;
        }
        let sx = dot(d, cam.right) / (a * tx);
        let sy = dot(d, cam.up) / (a * ty);
        let px = ((sx * 0.5 + 0.5) * w as f32).floor();
        let py = ((0.5 - sy * 0.5) * h as f32).floor();
        if px < 0.0 || py < 0.0 || px >= w as f32 || py >= h as f32 {
            return None;
        }
        Some((py as usize * w + px as usize, a, sx.abs().max(sy.abs()), along[py as usize * w + px as usize]))
    };
    let behind = |a: f32, scene: f32, t: f32| scene > 0.0 && a > scene + 0.02 && a - scene < (t * 0.08).max(0.4);
    let (mut prev, mut t) = (0.0f32, 0.25f32);
    for _ in 0..40 {
        let (_, a, _, scene) = probe(t)?;
        if behind(a, scene, t) {
            let (mut lo, mut hi) = (prev, t);
            for _ in 0..4 {
                let mid = (lo + hi) * 0.5;
                match probe(mid) {
                    Some((_, a, _, scene)) if behind(a, scene, mid) => hi = mid,
                    _ => lo = mid,
                }
            }
            let (i, _, edge, _) = probe(hi)?;
            return Some((light[i], 1.0 - smooth(0.85, 1.0, edge)));
        }
        prev = t;
        t = t * 1.15 + 0.05;
    }
    None
}

/// Linear light, already exposed, to the stored byte: Hill's fit of the ACES curve with its two
/// matrices (bright lights go toward white, not toward a pure color), then the display's curve.
pub fn encode2(x: [f32; 3]) -> [u8; 3] {
    let i = [
        0.59719 * x[0] + 0.35458 * x[1] + 0.04823 * x[2],
        0.07600 * x[0] + 0.90834 * x[1] + 0.01566 * x[2],
        0.02840 * x[0] + 0.13383 * x[1] + 0.83777 * x[2],
    ];
    let fit = |v: f32| {
        let v = v.max(0.0);
        (v * (v + 0.0245786) - 0.000090537) / (v * (0.983729 * v + 0.4329510) + 0.238081)
    };
    let m = [fit(i[0]), fit(i[1]), fit(i[2])];
    let o = [
        1.60475 * m[0] - 0.53108 * m[1] - 0.07367 * m[2],
        -0.10208 * m[0] + 1.10813 * m[1] - 0.00605 * m[2],
        -0.00327 * m[0] - 0.07276 * m[1] + 1.07602 * m[2],
    ];
    let mut out = [0u8; 3];
    for k in 0..3 {
        let t = o[k].clamp(0.0, 1.0);
        let s1 = t.sqrt();
        let s2 = s1.sqrt();
        let s3 = s2.sqrt();
        let e = (0.585_122_4 * s1 + 0.783_140_3 * s2 - 0.368_262_7 * s3).clamp(0.0, 1.0);
        out[k] = (e * 255.0 + 0.5).floor() as u8;
    }
    out
}

/// The shadow in corners for every pixel, from each pixel's distance along the view (`along`, 0
/// for the sky) and its normal: twelve points in a half ball about the normal, turned by the
/// pixel's place in a 4 x 4 tile, each asking whether the frame has something in front of it;
/// then the mean over the tile, among neighbours at about the same distance.
///
/// With `half` (`SPIKE_AO=half`), each pixel of a frame half the size each way stands for the
/// frame's pixel at twice its place, and every pixel of the frame reads the nearest of them.
pub fn ssao(cam: &Camera, along: &[f32], normal: &[[f32; 3]], half: bool) -> Vec<f32> {
    ssao_q(cam, along, normal, half, false)
}

/// A value from 0 to 1 as an 8-bit target stores it (level 4's part `memory`).
pub fn q8(x: f32) -> f32 {
    (x.clamp(0.0, 1.0) * 255.0 + 0.5).floor() / 255.0
}

/// A normal as level 4's 8-bit normal target stores it: each part from -1..1 to 0..1, in 8 bits.
pub fn q8_normal(n: [f32; 3]) -> [f32; 3] {
    n.map(|x| q8(x * 0.5 + 0.5) * 2.0 - 1.0)
}

/// [`ssao`]; with `bytes` (level 4's part `memory`) the raw and the blurred shadow are stored in 8
/// bits, as the GPU's 8-bit targets hold them.
pub fn ssao_q(cam: &Camera, along: &[f32], normal: &[[f32; 3]], half: bool, bytes: bool) -> Vec<f32> {
    let (w, h) = (cam.w as usize, cam.h as usize);
    let s = if half { 2 } else { 1 };
    let (hw, hh) = (w.div_ceil(s), h.div_ceil(s));
    let (tx, ty) = (cam.tan_y * cam.aspect(), cam.tan_y);
    // The distances at the pixels the smaller frame stands for.
    let small: Vec<f32> = (0..hw * hh).map(|k| along[(k / hw * s) * w + k % hw * s]).collect();
    let mut raw = vec![1.0f32; hw * hh];
    for y in 0..hh {
        for x in 0..hw {
            let i = (y * s) * w + x * s;
            let a = along[i];
            if a <= 0.0 {
                continue;
            }
            let nx = ((x * s) as f32 + 0.5) / w as f32 * 2.0 - 1.0;
            let ny = 1.0 - ((y * s) as f32 + 0.5) / h as f32 * 2.0;
            let p = add(cam.eye, sc(cam.ray(nx, ny), a));
            let o = occlusion(cam, along, w, h, p, normal[i], a, x, y, tx, ty);
            raw[y * hw + x] = if bytes { q8(o) } else { o };
        }
    }
    let mut blurred = blur(&raw, &small, hw, hh);
    if bytes {
        for b in &mut blurred {
            *b = q8(*b);
        }
    }
    if !half {
        return blurred;
    }
    (0..w * h).map(|k| blurred[(k / w / s) * hw + k % w / s]).collect()
}

#[allow(clippy::too_many_arguments)]
fn occlusion(cam: &Camera, along: &[f32], w: usize, h: usize, p: [f32; 3], n: [f32; 3], a: f32, x: usize, y: usize, tx: f32, ty: f32) -> f32 {
    let radius = AO_RADIUS * (1.0 + a * 0.02);
    let bias = 0.03 + a * 0.002;
    let (u0, v0) = axes(n);
    let rot = ROT[TILE[(y % 4) * 4 + x % 4]];
    let t = add(sc(u0, rot[0]), sc(v0, rot[1]));
    let b = cross(n, t);
    let mut hidden = 0.0;
    for k in KERNEL {
        let s = add(p, sc(add(add(sc(t, k[0]), sc(b, k[1])), sc(n, k[2])), radius * k[3]));
        let d = sub(s, cam.eye);
        let sa = dot(d, cam.fwd);
        if sa <= cam.near {
            continue;
        }
        let sx = dot(d, cam.right) / (sa * tx);
        let sy = dot(d, cam.up) / (sa * ty);
        let px = ((sx * 0.5 + 0.5) * w as f32).floor();
        let py = ((0.5 - sy * 0.5) * h as f32).floor();
        if px < 0.0 || py < 0.0 || px >= w as f32 || py >= h as f32 {
            continue;
        }
        let scene = along[py as usize * w + px as usize];
        if scene > 0.0 && scene < sa - bias {
            hidden += (2.0 - (sa - scene) / radius).clamp(0.0, 1.0);
        }
    }
    1.0 - hidden / AO_SAMPLES as f32
}

fn blur(raw: &[f32], along: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![1.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let a = along[i];
            if a <= 0.0 {
                continue;
            }
            let (mut sum, mut n) = (0.0, 0.0);
            for dy in -1i32..=2 {
                for dx in -1i32..=2 {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                        continue;
                    }
                    let j = yy as usize * w + xx as usize;
                    if (along[j] - a).abs() <= 0.05 * a + 0.1 {
                        sum += raw[j];
                        n += 1.0;
                    }
                }
            }
            out[i] = sum / n;
        }
    }
    out
}

/// The glow around bright lights: what is brighter than `BLOOM_FROM` (after exposure), halved
/// five times with weights 1 3 3 1, then brought back up level by level with weights 1 3, and
/// added to the picture. `x` is exposed linear light, changed in place.
pub fn bloom(x: &mut [[f32; 3]], w: usize, h: usize, strength: f32) {
    if strength <= 0.0 {
        return;
    }
    let bright: Vec<[f32; 3]> = x
        .iter()
        .map(|c| {
            let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            let k = (l - BLOOM_FROM).max(0.0) / l.max(1e-4);
            sc(*c, k)
        })
        .collect();
    let mut levels: Vec<(Vec<[f32; 3]>, usize, usize)> = Vec::new();
    let (mut src, mut sw, mut sh) = (bright, w, h);
    for _ in 0..BLOOM_LEVELS {
        let (dw, dh) = ((sw / 2).max(1), (sh / 2).max(1));
        let d = down(&src, sw, sh, dw, dh);
        levels.push((d.clone(), dw, dh));
        (src, sw, sh) = (d, dw, dh);
    }
    let (mut acc, mut aw, mut ah) = levels.pop().expect("a level");
    while let Some((d, dw, dh)) = levels.pop() {
        let u = up(&acc, aw, ah, dw, dh);
        acc = d.iter().zip(&u).map(|(a, b)| add(*a, *b)).collect();
        (aw, ah) = (dw, dh);
    }
    let full = up(&acc, aw, ah, w, h);
    let k = strength / BLOOM_LEVELS as f32;
    for (c, b) in x.iter_mut().zip(&full) {
        *c = add(*c, sc(*b, k));
    }
}

/// Half the size: each pixel the mean of a 4 x 4 square of the source, weighted 1 3 3 1 each way.
pub fn down(src: &[[f32; 3]], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<[f32; 3]> {
    const WT: [f32; 4] = [0.125, 0.375, 0.375, 0.125];
    let mut out = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        for x in 0..dw {
            let mut c = [0.0; 3];
            for (j, wy) in WT.iter().enumerate() {
                let yy = (2 * y + j).saturating_sub(1).min(sh - 1);
                for (i, wx) in WT.iter().enumerate() {
                    let xx = (2 * x + i).saturating_sub(1).min(sw - 1);
                    c = add(c, sc(src[yy * sw + xx], wx * wy));
                }
            }
            out.push(c);
        }
    }
    out
}

/// Twice the size: each pixel between its two nearest of the source each way, weighted 3 to 1.
pub fn up(src: &[[f32; 3]], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<[f32; 3]> {
    let taps = |x: usize, n: usize| -> (usize, usize, f32) {
        let m = x / 2;
        // Pixel 2m lies a quarter of a source pixel before source pixel m; 2m + 1 a quarter after.
        if x % 2 == 0 { (m.saturating_sub(1).min(n - 1), m.min(n - 1), 0.75) } else { (m.min(n - 1), (m + 1).min(n - 1), 0.25) }
    };
    let mut out = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        let (y0, y1, fy) = taps(y, sh);
        for x in 0..dw {
            let (x0, x1, fx) = taps(x, sw);
            let top = add(sc(src[y0 * sw + x0], 1.0 - fx), sc(src[y0 * sw + x1], fx));
            let bot = add(sc(src[y1 * sw + x0], 1.0 - fx), sc(src[y1 * sw + x1], fx));
            out.push(add(sc(top, 1.0 - fy), sc(bot, fy)));
        }
    }
    out
}
