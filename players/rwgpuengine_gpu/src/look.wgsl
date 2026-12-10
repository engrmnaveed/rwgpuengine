// The open world's look (ADR 0037) on the GPU: the CPU reference's look
// (rwgpuengine_render::look) written again, formula for formula and in the
// same order, held to its pixels by the template's tolerance.
//
// Two passes read from here. The sun's: every box and model into a depth
// map seen from the sun (`vs_mesh_sun`, `vs_model_sun`). The look's: one
// triangle over the frame (`fs_look`), which reads what the first pass of
// `shader.wgsl` left at each pixel (the face's plane and material, or a card's
// color, or nothing: the sky) and lights it.

struct Look {
    // The projector's rows x, y, z, w over (p - origin, 1).
    rows: array<vec4<f32>, 4>,
    // xyz: the origin positions are taken from. w: metres a cell.
    origin: vec4<f32>,
    // xyz: the eye, from the origin. w: 1 in perspective, 0 in the iso view.
    eye: vec4<f32>,
    // xyz: toward the camera, of unit length. w: the frame's width.
    toward: vec4<f32>,
    // The hour's light (`look::Env`); w holds the numbers beside it.
    sun_dir: vec4<f32>, // w: the frame's height
    sun: vec4<f32>,     // w: fog
    sky: vec4<f32>,     // w: night
    ground: vec4<f32>,  // w: exposure
    horizon: vec4<f32>, // w: lamp gain
    zenith: vec4<f32>,  // w: window glow
    // The sun's map: texel x, texel y and depth over (p - origin, 1).
    shadow: array<vec4<f32>, 3>,
    // x: a texel's side in cells. y: a cell of depth in the map's units. z: 1 if there is a map.
    shadow_k: vec4<f32>,
    // The lamps' grid: its corner (x, y), the side of a square; squares across, down, and lamps.
    grid: vec4<f32>,
    grid_n: vec4<u32>,
}

struct Lamp {
    // xyz: where it is, in cells. w: how far it reaches, in metres.
    pos: vec4<f32>,
    color: vec4<f32>,
}

@group(0) @binding(0) var<uniform> L: Look;
@group(0) @binding(1) var<storage, read> lamps: array<Lamp>;
@group(0) @binding(2) var<storage, read> squares: array<vec2<u32>>;
@group(0) @binding(3) var<storage, read> lamp_index: array<u32>;

// The frame's first pass: its colors, and at each pixel the face's plane and material.
@group(1) @binding(0) var frame: texture_2d<f32>;
@group(1) @binding(1) var planes: texture_2d<f32>;
@group(1) @binding(2) var materials: texture_2d<u32>;
// The textures made by rule, a layer each with its levels; the sun's map.
@group(1) @binding(3) var textures: texture_2d_array<f32>;
@group(1) @binding(4) var sun_map: texture_depth_2d;

const SHADOW_SIZE: f32 = 2048.0;
const TEX_SIZE: i32 = 512;
const LEVELS: i32 = 10;
// The metres one repeat of each texture covers (`tex::TILE_METRES`).
const TILE_METRES = array<f32, 16>(1.0, 2.0, 4.0, 4.0, 4.0, 12.8, 2.0, 1.0, 2.0, 1.0, 4.0, 2.0, 2.0, 3.2, 1.0, 4.0);
const ROUGH: f32 = 0.8;
const GLASS_ROUGH: f32 = 0.1;

// ---------------------------------------------------------------------------
// The sun's pass.

fn to_map(q: vec3<f32>) -> vec4<f32> {
    let p = vec4<f32>(q, 1.0);
    let x = dot(L.shadow[0], p);
    let y = dot(L.shadow[1], p);
    let z = dot(L.shadow[2], p);
    return vec4<f32>(x * (2.0 / SHADOW_SIZE) - 1.0, 1.0 - y * (2.0 / SHADOW_SIZE), z, 1.0);
}

@vertex
fn vs_mesh_sun(@location(0) corner: vec4<u32>, @location(1) pos: vec3<f32>, @location(2) size: vec3<f32>) -> @builtin(position) vec4<f32> {
    return to_map((pos - L.origin.xyz) + vec3<f32>(corner.xyz) * size);
}

@vertex
fn vs_model_sun(@location(0) p: vec3<f32>, @location(3) at: vec3<f32>) -> @builtin(position) vec4<f32> {
    return to_map((at - L.origin.xyz) + p);
}

// ---------------------------------------------------------------------------
// The look's pass.

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(i & 2u) * 2.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

fn lerp3(a: vec3<f32>, b: vec3<f32>, t: f32) -> vec3<f32> {
    return a + (b - a) * t;
}

fn ease(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn unit(v: vec3<f32>) -> vec3<f32> {
    return v / sqrt(dot(v, v));
}

// The point of the plane `n . q = d` that pixel point (sx, sy) sees, from the origin.
fn on_plane(sx: f32, sy: f32, n: vec3<f32>, d: f32) -> vec3<f32> {
    let r0 = L.rows[0];
    let r1 = L.rows[1];
    let r3 = L.rows[3];
    let a = r0.xyz - sx * r3.xyz;
    let ra = -(r0.w - sx * r3.w);
    let b = r1.xyz - sy * r3.xyz;
    let rb = -(r1.w - sy * r3.w);
    let bc = cross(b, n);
    let det = dot(a, bc);
    let ca = cross(n, a);
    let ab = cross(a, b);
    return (ra * bc + rb * ca + d * ab) / det;
}

// A face's texture axes (`look::axes`).
fn axes_u(n: vec3<f32>, k: f32) -> vec3<f32> {
    let h = sqrt(n.x * n.x + n.y * n.y);
    if h < 0.05 {
        return vec3<f32>(k, 0.0, 0.0);
    }
    return vec3<f32>(-n.y / h, n.x / h, 0.0) * k;
}

fn axes_v(n: vec3<f32>, k: f32) -> vec3<f32> {
    let h = sqrt(n.x * n.x + n.y * n.y);
    if h < 0.05 {
        return vec3<f32>(0.0, k, 0.0);
    }
    let t = vec3<f32>(-n.y / h, n.x / h, 0.0);
    return -cross(n, t) * k;
}

// The base-2 logarithm from the float's own exponent and a parabola (`tex::log2`).
fn log2_owned(x: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let e = f32(i32((bits >> 23u) & 255u) - 127);
    let m = bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u);
    return e + (-0.344845 * m + 2.024658) * m - 1.674873;
}

fn fetch(layer: i32, level: i32, w: i32, x: i32, y: i32) -> vec4<f32> {
    let p = vec2<i32>(((x % w) + w) % w, ((y % w) + w) % w);
    return textureLoad(textures, p, layer, level);
}

fn bilinear(layer: i32, level: i32, u: f32, v: f32) -> vec4<f32> {
    let w = max(TEX_SIZE >> u32(level), 1);
    let fw = f32(w);
    let x = u * fw - 0.5;
    let y = v * fw - 0.5;
    let x0 = floor(x);
    let y0 = floor(y);
    let fx = x - x0;
    let fy = y - y0;
    let xi = i32(x0);
    let yi = i32(y0);
    let a = fetch(layer, level, w, xi, yi);
    let b = fetch(layer, level, w, xi + 1, yi);
    let c = fetch(layer, level, w, xi, yi + 1);
    let d = fetch(layer, level, w, xi + 1, yi + 1);
    let top = a + (b - a) * fx;
    let bot = c + (d - c) * fx;
    return top + (bot - top) * fy;
}

// `tex::sample`: between two levels, by how many texels the pixel covers.
fn sample(layer: i32, u: f32, v: f32, rho2: f32) -> vec4<f32> {
    let lod = clamp(0.5 * log2_owned(max(rho2, 1.0e-12)), 0.0, f32(LEVELS - 1));
    let l0 = floor(lod);
    let f = lod - l0;
    let n = i32(l0);
    let a = bilinear(layer, n, u, v);
    if f == 0.0 || n + 1 >= LEVELS {
        return a;
    }
    let b = bilinear(layer, n + 1, u, v);
    return a + (b - a) * f;
}

// `ShadowMap::lit`: how much of the sun reaches a point, nine taps.
fn sun_lit(q: vec3<f32>, n: vec3<f32>) -> f32 {
    if L.shadow_k.z == 0.0 {
        return 1.0;
    }
    let ndl = max(dot(n, L.sun_dir.xyz), 0.0);
    let off = L.shadow_k.x * (1.0 + 2.0 * (1.0 - ndl));
    let p = vec4<f32>(q + n * off, 1.0);
    let fx = dot(L.shadow[0], p);
    let fy = dot(L.shadow[1], p);
    let d = dot(L.shadow[2], p);
    let bias = 0.6 * L.shadow_k.x * L.shadow_k.y;
    let cx = i32(floor(fx));
    let cy = i32(floor(fy));
    let size = i32(SHADOW_SIZE);
    var open = 0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let x = cx + dx;
            let y = cy + dy;
            if x < 0 || y < 0 || x >= size || y >= size {
                open += 1;
            } else if d - bias <= textureLoad(sun_map, vec2<i32>(x, y), 0) {
                open += 1;
            }
        }
    }
    return f32(open) / 9.0;
}

fn sky(dir: vec3<f32>) -> vec3<f32> {
    let h = max(dir.z, 0.0);
    let c = lerp3(L.horizon.xyz, L.zenith.xyz, sqrt(h));
    let cosd = dot(dir, L.sun_dir.xyz);
    let d = max(cosd, 0.0);
    let k = 1.64 - 1.6 * cosd;
    let mie = 0.36 / (k * sqrt(k));
    let disc = clamp((d - 0.9994) / 0.0003, 0.0, 1.0) * 6.0;
    let sunlit = 1.0 - L.sky.w;
    return c + L.sun.xyz * (mie * 0.006 * sunlit + disc);
}

fn reflected(r: vec3<f32>) -> vec3<f32> {
    let night = L.sky.w;
    let street = (L.sun.xyz * (0.22 * (1.0 - night)) + L.sky.xyz) * 0.32;
    let up = ease(-0.02, 0.2, r.z);
    var s = street;
    if up > 0.0 {
        s = sky(unit(vec3<f32>(r.x, r.y, max(r.z, 0.001))));
    }
    return lerp3(street, s, up);
}

fn haze(v: vec3<f32>) -> vec3<f32> {
    let toward = max(-dot(v, L.sun_dir.xyz), 0.0);
    let t2 = toward * toward;
    return L.horizon.xyz + L.sun.xyz * (0.06 * t2 * t2 * (1.0 - L.sky.w));
}

// The lamps that may reach a point (`LampGrid::at`): (first, count) in `lamp_index`.
fn lamps_at(x: f32, y: f32) -> vec2<u32> {
    let fx = floor((x - L.grid.x) / L.grid.z);
    let fy = floor((y - L.grid.y) / L.grid.z);
    if L.grid_n.z == 0u || fx < 0.0 || fy < 0.0 || fx >= f32(L.grid_n.x) || fy >= f32(L.grid_n.y) {
        return vec2<u32>(0u, 0u);
    }
    return squares[u32(fy) * L.grid_n.x + u32(fx)];
}

struct Face {
    n: vec3<f32>,
    color: vec4<f32>,
    glow: f32,
    glass: bool,
}

// `look::shade`: one point of a face to linear light, before the exposure.
fn shade(face: Face, texel: vec4<f32>, q: vec3<f32>, pos: vec3<f32>, lit: f32) -> vec3<f32> {
    let n = face.n;
    let night = L.sky.w;
    let tint = face.color.rgb;
    let own = min(texel.a * 2.0, 1.0);
    let shine = max(texel.a * 2.0 - 1.0, 0.0);
    var glassy = own;
    if face.glass {
        glassy = 1.0;
    }
    let dim = 1.0 - shine * (1.0 - night) * 0.8;
    let base = texel.rgb * (tint + (vec3<f32>(1.0) - tint) * own) * dim;
    let albedo = base * base;
    var v = L.toward.xyz;
    var dist = 0.0;
    if L.eye.w == 1.0 {
        let to = L.eye.xyz - q;
        let l = sqrt(dot(to, to));
        v = to / l;
        dist = l * L.origin.w;
    }
    let sun_dir = L.sun_dir.xyz;
    let ndl = max(dot(n, sun_dir), 0.0);
    var amb = lerp3(L.ground.xyz, L.sky.xyz, n.z * 0.5 + 0.5);
    let bounce = 0.28 * max(sun_dir.z, 0.0) * (0.5 - 0.5 * n.z) * (1.0 - night);
    amb = amb + L.sun.xyz * bounce;
    amb = amb * (1.0 + 0.25 * (1.0 - lit) * (1.0 - night));
    var rough = ROUGH;
    if face.glass {
        rough = GLASS_ROUGH;
    }
    let half = unit(sun_dir + v);
    let s = max(dot(n, half), 0.0);
    let gloss = 1.0 - rough;
    let p = gloss * gloss * 9.0;
    let k0 = min(i32(floor(p)), 9);
    let fr = p - f32(k0);
    var pw: array<f32, 11>;
    var qq = s;
    for (var i = 0; i < 11; i++) {
        qq = qq * qq;
        pw[i] = qq;
    }
    let sp = pw[k0] + (pw[k0 + 1] - pw[k0]) * fr;
    let e = f32(2u << u32(k0)) * (1.0 + fr);
    let vh = max(1.0 - max(dot(v, half), 0.0), 0.0);
    let vh2 = vh * vh;
    let fres = 0.04 + 0.96 * vh2 * vh2 * vh;
    let spec = (e + 2.0) / 8.0 * sp * fres * ndl * lit;
    var c = albedo * (L.sun.xyz * ndl * lit + amb) + L.sun.xyz * spec;
    if glassy > 0.0 {
        let nv = dot(n, v);
        let r = n * (2.0 * nv) + v * -1.0;
        let cv = max(1.0 - max(nv, 0.0), 0.0);
        let cv2 = cv * cv;
        let frg = 0.04 + 0.96 * cv2 * cv2 * cv;
        let k = glassy * (0.14 + 0.86 * frg) * (1.0 - 0.7 * shine * night);
        c = lerp3(c, reflected(r), k);
    }
    if night > 0.0 {
        let span = lamps_at(pos.x, pos.y);
        for (var j = 0u; j < span.y; j++) {
            let lamp = lamps[lamp_index[span.x + j]];
            let d = (lamp.pos.xyz - pos) * L.origin.w;
            let d2 = dot(d, d);
            let r2 = lamp.pos.w * lamp.pos.w;
            if d2 < r2 {
                let x = d2 / r2;
                let w = (1.0 - x * x) * (1.0 - x * x);
                let dl = max(sqrt(d2), 1.0e-4);
                let down = d.z / dl;
                let cone = clamp((down - 0.25) / 0.55, 0.0, 1.0);
                let facing = max(dot(n, d) / dl, 0.0);
                let k = w / (d2 + 1.0) * (0.12 + 0.88 * cone * cone) * facing * L.horizon.w;
                c = c + albedo * lamp.color.xyz * k * night;
            }
        }
    }
    let glow = (face.glow + shine * L.zenith.w) * night;
    c = c + albedo * glow;
    if L.eye.w == 1.0 {
        let fo = dist * L.sun.w;
        let keep = 1.0 / (1.0 + fo * fo * 3.0);
        let hz = haze(v);
        c = hz + (c - hz) * keep;
    }
    return c;
}

// `look::encode`: Hill's fit of the ACES curve, then the display's curve.
fn encode(x: vec3<f32>) -> vec3<f32> {
    let i = vec3<f32>(
        0.59719 * x.r + 0.35458 * x.g + 0.04823 * x.b,
        0.07600 * x.r + 0.90834 * x.g + 0.01566 * x.b,
        0.02840 * x.r + 0.13383 * x.g + 0.83777 * x.b,
    );
    let v = max(i, vec3<f32>(0.0));
    let m = (v * (v + 0.0245786) - 0.000090537) / (v * (0.983729 * v + 0.432951) + 0.238081);
    let o = vec3<f32>(
        1.60475 * m.r - 0.53108 * m.g - 0.07367 * m.b,
        -0.10208 * m.r + 1.10813 * m.g - 0.00605 * m.b,
        -0.00327 * m.r - 0.07276 * m.g + 1.07602 * m.b,
    );
    let t = clamp(o, vec3<f32>(0.0), vec3<f32>(1.0));
    let s1 = sqrt(t);
    let s2 = sqrt(s1);
    let s3 = sqrt(s2);
    let e = clamp(0.5851224 * s1 + 0.7831403 * s2 - 0.3682627 * s3, vec3<f32>(0.0), vec3<f32>(1.0));
    return floor(e * 255.0 + 0.5);
}

@fragment
fn fs_look(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(floor(at.xy));
    let m = textureLoad(materials, px, 0).xy;
    let kind = (m.y >> 9u) & 3u;
    if kind == 2u {
        return textureLoad(frame, px, 0);
    }
    let sx = at.x;
    let sy = at.y;
    var lin: vec3<f32>;
    if kind == 0u {
        if L.eye.w == 1.0 {
            let r0 = L.rows[0];
            let r1 = L.rows[1];
            let r3 = L.rows[3];
            var d = cross(r0.xyz - sx * r3.xyz, r1.xyz - sy * r3.xyz);
            if dot(d, r3.xyz) < 0.0 {
                d = -d;
            }
            lin = sky(unit(d));
        } else {
            lin = sky(-L.toward.xyz);
        }
    } else {
        let plane = textureLoad(planes, px, 0);
        let n = plane.xyz;
        let q = on_plane(sx, sy, n, plane.w);
        let pos = q + L.origin.xyz;
        let texture = i32(m.y & 255u);
        let k = L.origin.w / TILE_METRES[min(texture, 15)];
        let u = axes_u(n, k);
        let v = axes_v(n, k);
        let uv = vec2<f32>(dot(u, pos), dot(v, pos));
        // How many texels the pixel covers: the next pixel across and down, on the same plane.
        let ax = on_plane(sx + 1.0, sy, n, plane.w) - q;
        let ay = on_plane(sx, sy + 1.0, n, plane.w) - q;
        let dx = vec2<f32>(dot(u, ax), dot(v, ax)) * f32(TEX_SIZE);
        let dy = vec2<f32>(dot(u, ay), dot(v, ay)) * f32(TEX_SIZE);
        let rho2 = max(dot(dx, dx), dot(dy, dy));
        let texel = sample(texture, uv.x - floor(uv.x), uv.y - floor(uv.y), rho2);
        var face: Face;
        face.n = n;
        face.color = vec4<f32>(f32(m.x & 255u), f32((m.x >> 8u) & 255u), f32((m.x >> 16u) & 255u), 255.0) / 255.0;
        face.glow = f32(m.y >> 16u) / 1000.0;
        face.glass = ((m.y >> 8u) & 1u) == 1u;
        lin = shade(face, texel, q, pos, sun_lit(q, n));
    }
    return vec4<f32>(encode(lin * L.ground.w) / 255.0, 1.0);
}
