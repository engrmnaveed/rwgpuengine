// The open world's look (ADR 0037, ADR 0041) on the GPU: the CPU reference's
// look (`rwgpuengine_render::look`) written again, formula for formula and in
// the same order, held to its pixels by the template's tolerance.
//
// Passes:
// - Sun shadow map (`vs_mesh_sun`, `vs_model_sun`)
// - Optional half-size corner shadow (`fs_along`, `fs_ao`, `fs_ao_blur`)
// - Main look pass (`fs_look` direct to RGBA8 when bloom is off; `fs_look_hdr`
//   to RGBA16F when bloom is on)
// - Optional 5-level bloom pyramid (`fs_down_first`, `fs_down`, `fs_up`, `fs_final`)

struct Look {
    // The projector's rows x, y, z, w over (p - origin, 1).
    rows: array<vec4<f32>, 4>,
    // xyz: the origin positions are taken from. w: metres a cell.
    origin: vec4<f32>,
    // xyz: camera reference point from origin (eye in perspective, center in iso).
    // w: 1 in perspective, 0 in the iso view.
    eye: vec4<f32>,
    // xyz: toward the camera, of unit length. w: the frame's width.
    toward: vec4<f32>,
    // The hour's light (`look::Env`); w holds the numbers beside it.
    sun_dir: vec4<f32>, // w: the frame's height
    sun: vec4<f32>,     // w: fog
    sky: vec4<f32>,     // w: night
    ground: vec4<f32>,  // w: effective exposure (env.exposure for ACES, 1.0 for Reinhard)
    horizon: vec4<f32>, // w: lamp gain
    zenith: vec4<f32>,  // w: window glow
    // The sun's map: texel x, texel y and depth over (p - origin, 1).
    shadow: array<vec4<f32>, 3>,
    // x: a texel's side in cells. y: a cell of depth in the map's units. z: 1 if there is a map.
    shadow_k: vec4<f32>,
    // The lamps' grid: its corner (x, y), the side of a square; squares across, down, lamps, flags.
    grid: vec4<f32>,
    // x: nx, y: ny, z: lamp count, w: flags (bit 0 = ao, bit 1 = reinhard, bit 2 = reflect, bit 3 = light, bit 4 = reflect_half)
    grid_n: vec4<u32>,
    // Part-2/3 parameters: x = clouds, y = bloom, z = px_angle, w = wet
    part2: vec4<f32>,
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
@group(0) @binding(4) var<storage, read> sun_bones: array<vec4<f32>>;

// Group 1: main look pass inputs.
@group(1) @binding(0) var frame: texture_2d<f32>;
@group(1) @binding(1) var planes: texture_2d<f32>;
@group(1) @binding(2) var materials: texture_2d<u32>;
@group(1) @binding(3) var textures: texture_2d_array<f32>;
@group(1) @binding(4) var sun_map: texture_depth_2d;
@group(1) @binding(5) var ao_map: texture_2d<f32>;

// Group 2: post-process passes (along, AO, AO blur, bloom down/up, final).
@group(2) @binding(0) var post_a: texture_2d<f32>;
@group(2) @binding(1) var post_b: texture_2d<f32>;
@group(2) @binding(2) var post_mat: texture_2d<u32>;
@group(2) @binding(3) var post_frame: texture_2d<f32>;

const SHADOW_SIZE: f32 = 2048.0;
const TEX_SIZE: i32 = 512;
const LEVELS: i32 = 10;
const CLOUDS_LAYER: i32 = 16;
const CLOUD_HEIGHT: f32 = 1500.0;
const CLOUD_SPAN: f32 = 6000.0;
const AO_RADIUS: f32 = 0.6;
const BLOOM_FROM: f32 = 1.0;

// The metres one repeat of each texture covers (`tex::TILE_METRES`).
const TILE_METRES = array<f32, 16>(1.0, 2.0, 4.0, 4.0, 4.0, 12.8, 2.0, 1.0, 2.0, 1.0, 4.0, 2.0, 2.0, 3.2, 1.0, 4.0);
const ROUGH: f32 = 0.8;
const GLASS_ROUGH: f32 = 0.1;

const AO_KERNEL = array<vec4<f32>, 12>(
    vec4<f32>(0.263778, 0.000000, 0.964583, 0.079102),
    vec4<f32>(-0.330758, 0.303002, 0.893750, 0.516602),
    vec4<f32>(0.049672, -0.565987, 0.822917, 0.165039),
    vec4<f32>(0.401003, 0.523037, 0.752083, 0.711914),
    vec4<f32>(-0.720860, -0.127510, 0.681250, 0.282227),
    vec4<f32>(0.668322, -0.425132, 0.610417, 0.938477),
    vec4<f32>(-0.218569, 0.813067, 0.539583, 0.430664),
    vec4<f32>(-0.407133, -0.783911, 0.468750, 0.118164),
    vec4<f32>(0.861754, 0.314711, 0.397917, 0.610352),
    vec4<f32>(-0.873502, 0.360569, 0.327083, 0.219727),
    vec4<f32>(0.409694, -0.875492, 0.256250, 0.821289),
    vec4<f32>(0.294094, 0.937619, 0.185417, 0.352539),
);

const AO_ROT = array<vec2<f32>, 16>(
    vec2<f32>(0.980795, 0.195042),
    vec2<f32>(0.831497, 0.555529),
    vec2<f32>(0.555611, 0.831442),
    vec2<f32>(0.195139, 0.980776),
    vec2<f32>(-0.195042, 0.980795),
    vec2<f32>(-0.555529, 0.831497),
    vec2<f32>(-0.831442, 0.555611),
    vec2<f32>(-0.980776, 0.195139),
    vec2<f32>(-0.980795, -0.195042),
    vec2<f32>(-0.831497, -0.555529),
    vec2<f32>(-0.555611, -0.831442),
    vec2<f32>(-0.195139, -0.980776),
    vec2<f32>(0.195042, -0.980795),
    vec2<f32>(0.555529, -0.831497),
    vec2<f32>(0.831442, -0.555611),
    vec2<f32>(0.980776, -0.195139),
);

const AO_TILE = array<u32, 16>(0u, 8u, 2u, 10u, 12u, 4u, 14u, 6u, 3u, 11u, 1u, 9u, 15u, 7u, 13u, 5u);
const BLOOM_WT = array<f32, 4>(0.125, 0.375, 0.375, 0.125);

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

fn sun_bone(k: u32, v: vec3<f32>) -> vec3<f32> {
    let r0 = sun_bones[k];
    let r1 = sun_bones[k + 1u];
    let r2 = sun_bones[k + 2u];
    return vec3<f32>(dot(r0.xyz, v) + r0.w, dot(r1.xyz, v) + r1.w, dot(r2.xyz, v) + r2.w);
}

@vertex
fn vs_model_sun_skinned(
    @location(0) p: vec3<f32>,
    @location(2) extra: vec4<u32>,
    @location(3) at: vec3<f32>,
    @location(4) first: u32,
) -> @builtin(position) vec4<f32> {
    let b0 = (first + extra.x) * 3u;
    let b1 = (first + extra.y) * 3u;
    let w1 = f32(extra.z | (extra.w << 8u)) / 65535.0;
    let q0 = sun_bone(b0, p);
    let q = select(q0 * (1.0 - w1) + sun_bone(b1, p) * w1, q0, w1 == 0.0);
    return to_map((at - L.origin.xyz) + q);
}

// ---------------------------------------------------------------------------
// Shared helpers.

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

// Distance along the camera's forward axis in metres (`look::along_of`).
fn along_of(q: vec3<f32>) -> f32 {
    let fwd = -L.toward.xyz;
    let d = q - L.eye.xyz;
    let raw = dot(d, fwd) * L.origin.w + (1.0 - L.eye.w) * 1000.0;
    return max(raw, 0.01);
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

// `tex::sample_lod`: between two levels at explicit mip `lod`.
fn sample_lod(layer: i32, u: f32, v: f32, lod_in: f32) -> vec4<f32> {
    let lod = clamp(lod_in, 0.0, f32(LEVELS - 1));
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

// `tex::sample`: between two levels, by how many texels the pixel covers.
fn sample(layer: i32, u: f32, v: f32, rho2: f32) -> vec4<f32> {
    return sample_lod(layer, u, v, 0.5 * log2_owned(max(rho2, 1.0e-12)));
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
    let receiver = select(d - bias, min(d - bias, 1.0), L.shadow_k.w > 0.0);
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
            } else if receiver <= textureLoad(sun_map, vec2<i32>(x, y), 0) {
                open += 1;
            }
        }
    }
    return f32(open) / 9.0;
}

fn sky(dir: vec3<f32>) -> vec3<f32> {
    let h = max(dir.z, 0.0);
    var c = lerp3(L.horizon.xyz, L.zenith.xyz, sqrt(h));
    let cosd = dot(dir, L.sun_dir.xyz);
    let d = max(cosd, 0.0);
    let k = 1.64 - 1.6 * cosd;
    let mie = 0.36 / (k * sqrt(k));
    let disc = clamp((d - 0.9994) / 0.0003, 0.0, 1.0) * 6.0;
    let sunlit = 1.0 - L.sky.w;
    c = c + L.sun.xyz * (mie * 0.006 * sunlit + disc);
    let clouds = L.part2.x;
    if clouds > 0.0 && dir.z > 0.0 {
        let z = max(dir.z, 0.02);
        let t = CLOUD_HEIGHT / z;
        let eye_m = (L.eye.xy + L.origin.xy) * L.origin.w;
        let u = (eye_m.x + dir.x * t) / CLOUD_SPAN;
        let v = (eye_m.y + dir.y * t) / CLOUD_SPAN;
        let texels = t * L.part2.z / max(z, 0.05) * f32(TEX_SIZE) / CLOUD_SPAN;
        let dens = sample_lod(CLOUDS_LAYER, u - floor(u), v - floor(v), log2_owned(max(texels, 1.0e-6))).r;
        let a = clamp(dens * 1.6 - (1.0 - clouds) * 0.6, 0.0, 1.0) * ease(0.0, 0.22, dir.z);
        let bright = L.sun.xyz * (0.34 * sunlit) + L.sky.xyz * 0.9;
        let grey = L.sun.xyz * (0.12 * sunlit) + L.sky.xyz * 0.75;
        var cloud = lerp3(bright, grey, min(dens * 1.4, 1.0));
        cloud = cloud + L.sun.xyz * (mie * 0.02 * sunlit * (1.0 - dens));
        cloud = cloud + L.horizon.xyz * (1.5 * L.sky.w);
        c = lerp3(c, cloud, a);
    }
    return c;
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
    if (L.grid_n.w & 8u) == 0u {
        return L.horizon.xyz;
    }
    let toward = max(-dot(v, L.sun_dir.xyz), 0.0);
    let t2 = toward * toward;
    return L.horizon.xyz + L.sun.xyz * (0.06 * t2 * t2 * (1.0 - L.sky.w));
}

fn hash_u32(x: u32, y: u32, seed: u32) -> u32 {
    var h = (x * 0x9E3779B1u) ^ (y * 0x85EBCA77u) ^ (seed * 0xC2B2AE3Du);
    h = h ^ (h >> 15u);
    h = h * 0x2C1B3C6Du;
    h = h ^ (h >> 12u);
    h = h * 0x297A2D39u;
    return h ^ (h >> 15u);
}

fn noise2(fx: f32, fy: f32, seed: u32) -> f32 {
    let ix = floor(fx);
    let iy = floor(fy);
    let tx = fx - ix;
    let ty = fy - iy;
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);
    let a0 = u32(i32(ix));
    let a1 = u32(i32(ix + 1.0));
    let b0 = u32(i32(iy));
    let b1 = u32(i32(iy + 1.0));
    let h00 = f32(hash_u32(a0, b0, seed) & 1023u) / 1023.0;
    let h10 = f32(hash_u32(a1, b0, seed) & 1023u) / 1023.0;
    let h01 = f32(hash_u32(a0, b1, seed) & 1023u) / 1023.0;
    let h11 = f32(hash_u32(a1, b1, seed) & 1023u) / 1023.0;
    let top = h00 + (h10 - h00) * sx;
    let bot = h01 + (h11 - h01) * sx;
    return top + (bot - top) * sy;
}

fn puddles(x_m: f32, y_m: f32) -> f32 {
    return noise2(x_m / 2.5, y_m / 2.5, 733u);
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

// `look::shade_kr`: one point of a face to linear light (`.rgb`) and deferred
// reflection weight (`.a`, nonzero only when `reflect` is enabled).
fn shade(face: Face, texel: vec4<f32>, q: vec3<f32>, pos: vec3<f32>, lit: f32, ao: f32) -> vec4<f32> {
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
    var albedo = base * base;
    let pos_m = pos * L.origin.w;
    var wet = 0.0;
    if L.part2.w > 0.0 && n.z > 0.9 && pos_m.z < 0.4 {
        wet = L.part2.w;
    }
    var pud = 0.0;
    if wet > 0.0 {
        pud = ease(0.5, 0.7, puddles(pos_m.x, pos_m.y));
        albedo = albedo * (1.0 - 0.5 * wet);
    }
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
    var amb = lerp3(L.ground.xyz, L.sky.xyz, n.z * 0.5 + 0.5) * ao;
    if (L.grid_n.w & 8u) != 0u {
        let bounce = 0.28 * max(sun_dir.z, 0.0) * (0.5 - 0.5 * n.z) * (1.0 - night);
        amb = amb + L.sun.xyz * (bounce * ao);
        amb = amb * (1.0 + 0.25 * (1.0 - lit) * (1.0 - night));
    }
    var rough = ROUGH;
    if face.glass {
        rough = GLASS_ROUGH;
    }
    if wet > 0.0 {
        rough = max(rough * (1.0 - wet * (0.6 + 0.4 * pud)), 0.04);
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
    var kr = 0.0;
    if glassy > 0.0 || wet > 0.0 {
        let nv = dot(n, v);
        let r = n * (2.0 * nv) + v * -1.0;
        let cv = max(1.0 - max(nv, 0.0), 0.0);
        let cv2 = cv * cv;
        let frg = 0.04 + 0.96 * cv2 * cv2 * cv;
        let k_glass = glassy * (0.14 + 0.86 * frg) * (1.0 - 0.7 * shine * night);
        let k_wet = wet * (0.06 + 0.46 * pud) * (0.25 + 0.75 * frg);
        let k = max(k_glass, k_wet);
        if (L.grid_n.w & 4u) != 0u {
            kr = k;
        } else {
            c = lerp3(c, reflected(r), k);
        }
    }
    if night > 0.0 {
        let span = lamps_at(pos.x, pos.y);
        let lamp_occ = 0.5 + 0.5 * ao;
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
                let k = w / (d2 + 1.0) * (0.12 + 0.88 * cone * cone) * facing * L.horizon.w * lamp_occ;
                c = c + albedo * lamp.color.xyz * k * night;
                if wet > 0.0 {
                    let hl = unit(d * (1.0 / dl) + v);
                    var sp2 = max(dot(n, hl), 0.0);
                    for (var ii = 0; ii < 7; ii++) {
                        sp2 = sp2 * sp2;
                    }
                    let wet_shine = sp2 * (1.5 + 4.5 * pud) * wet * w * (0.12 + 0.88 * cone * cone) * night * L.horizon.w * 0.35 / (d2 + 6.0);
                    c = c + lamp.color.xyz * wet_shine;
                }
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
    return vec4<f32>(c, kr);
}

fn srgb_255(v: vec3<f32>) -> vec3<f32> {
    let t = clamp(v, vec3<f32>(0.0), vec3<f32>(1.0));
    let s1 = sqrt(t);
    let s2 = sqrt(s1);
    let s3 = sqrt(s2);
    let e = clamp(0.5851224 * s1 + 0.7831403 * s2 - 0.3682627 * s3, vec3<f32>(0.0), vec3<f32>(1.0));
    return floor(e * 255.0 + 0.5);
}

// `look::encode_curve`: Hill's fit of ACES (bit 1 == 0) or Reinhard `x / (1 + x)` (bit 1 == 1).
fn encode_curve(x: vec3<f32>) -> vec3<f32> {
    if (L.grid_n.w & 2u) != 0u {
        let v = max(x, vec3<f32>(0.0));
        return srgb_255(v / (vec3<f32>(1.0) + v));
    }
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
    return srgb_255(o);
}

// Compute exposed linear light for pixel `px` and deferred reflectance `kr` in `.a`.
fn shade_exposed(at: vec4<f32>, px: vec2<i32>) -> vec4<f32> {
    let m = textureLoad(materials, px, 0).xy;
    let kind = (m.y >> 9u) & 3u;
    if kind == 2u {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    let sx = at.x;
    let sy = at.y;
    var res: vec4<f32>;
    if kind == 0u {
        if L.eye.w == 1.0 {
            let r0 = L.rows[0];
            let r1 = L.rows[1];
            let r3 = L.rows[3];
            var d = cross(r0.xyz - sx * r3.xyz, r1.xyz - sy * r3.xyz);
            if dot(d, r3.xyz) < 0.0 {
                d = -d;
            }
            res = vec4<f32>(sky(unit(d)), 0.0);
        } else {
            res = vec4<f32>(sky(-L.toward.xyz), 0.0);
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
        var ao = 1.0;
        if (L.grid_n.w & 1u) != 0u {
            ao = textureLoad(ao_map, px / 2, 0).r;
        }
        res = shade(face, texel, q, pos, sun_lit(q, n), ao);
    }
    return vec4<f32>(res.rgb * L.ground.w, res.a);
}

@fragment
fn fs_look(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(floor(at.xy));
    let m = textureLoad(materials, px, 0).xy;
    if ((m.y >> 9u) & 3u) == 2u {
        return textureLoad(frame, px, 0);
    }
    let exposed = shade_exposed(at, px);
    return vec4<f32>(encode_curve(exposed.rgb) / 255.0, 1.0);
}

@fragment
fn fs_look_hdr(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(floor(at.xy));
    return shade_exposed(at, px);
}

// ---------------------------------------------------------------------------
// Half-size corner shadow (AO) passes (Group 2).

// Full-res distance along view axis in metres (`0.0` for sky and cards).
// post_a = planes, post_mat = materials.
@fragment
fn fs_along(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(floor(at.xy));
    let m = textureLoad(post_mat, px, 0).xy;
    let kind = (m.y >> 9u) & 3u;
    if kind != 1u {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let plane = textureLoad(post_a, px, 0);
    let q = on_plane(at.x, at.y, plane.xyz, plane.w);
    return vec4<f32>(along_of(q), 0.0, 0.0, 1.0);
}

fn ao_axes_u(n: vec3<f32>) -> vec3<f32> {
    var up = vec3<f32>(0.0, 0.0, 1.0);
    if abs(n.z) > 0.99 {
        up = vec3<f32>(0.0, 1.0, 0.0);
    }
    return unit(cross(up, n));
}

// Half-size 12-sample hemisphere SSAO (`look::ssao_half`).
// post_a = planes, post_b = along.
@fragment
fn fs_ao(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let hxy = vec2<i32>(floor(at.xy));
    let fxy = hxy * 2;
    let a = textureLoad(post_b, fxy, 0).r;
    if a <= 0.0 {
        return vec4<f32>(1.0);
    }
    let plane = textureLoad(post_a, fxy, 0);
    let n = plane.xyz;
    let p = on_plane(f32(fxy.x) + 0.5, f32(fxy.y) + 0.5, n, plane.w);
    let radius_m = AO_RADIUS * (1.0 + a * 0.02);
    let radius_c = radius_m / max(L.origin.w, 1.0e-6);
    let bias_m = 0.03 + a * 0.002;
    let u0 = ao_axes_u(n);
    let v0 = cross(n, u0);
    let rot = AO_ROT[AO_TILE[u32(hxy.y % 4) * 4u + u32(hxy.x % 4)]];
    let t = u0 * rot.x + v0 * rot.y;
    let b = cross(n, t);
    let w = L.toward.w;
    let h = L.sun_dir.w;
    var hidden = 0.0;
    for (var k = 0u; k < 12u; k++) {
        let kk = AO_KERNEL[k];
        let s = p + (t * kk.x + b * kk.y + n * kk.z) * (radius_c * kk.w);
        let sp = vec4<f32>(s, 1.0);
        let sw = dot(L.rows[3], sp);
        if sw <= 1.0e-4 {
            continue;
        }
        let qx = floor(dot(L.rows[0], sp) / sw);
        let qy = floor(dot(L.rows[1], sp) / sw);
        if qx < 0.0 || qy < 0.0 || qx >= w || qy >= h {
            continue;
        }
        let sa = along_of(s);
        let scene = textureLoad(post_b, vec2<i32>(i32(qx), i32(qy)), 0).r;
        if scene > 0.0 && scene < sa - bias_m {
            hidden += clamp(2.0 - (sa - scene) / radius_m, 0.0, 1.0);
        }
    }
    return vec4<f32>(1.0 - hidden / 12.0);
}

// Half-size 4 x 4 depth-aware bilateral blur (`look::ssao_half`).
// post_a = ao_raw (half), post_b = along (full).
@fragment
fn fs_ao_blur(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let hxy = vec2<i32>(floor(at.xy));
    let a = textureLoad(post_b, hxy * 2, 0).r;
    if a <= 0.0 {
        return vec4<f32>(1.0);
    }
    let size = vec2<i32>(textureDimensions(post_a));
    var sum = 0.0;
    var count = 0.0;
    for (var dy = -1; dy <= 2; dy++) {
        for (var dx = -1; dx <= 2; dx++) {
            let q = hxy + vec2<i32>(dx, dy);
            if q.x < 0 || q.y < 0 || q.x >= size.x || q.y >= size.y {
                continue;
            }
            if abs(textureLoad(post_b, q * 2, 0).r - a) <= 0.05 * a + 0.1 {
                sum += textureLoad(post_a, q, 0).r;
                count += 1.0;
            }
        }
    }
    return vec4<f32>(sum / max(count, 1.0));
}

// ---------------------------------------------------------------------------
// 5-level bloom pyramid and final tone-map pass (Group 2).

fn bright_extract(c: vec3<f32>) -> vec3<f32> {
    let l = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    return c * (max(l - BLOOM_FROM, 0.0) / max(l, 1.0e-4));
}

fn bloom_down_impl(at: vec4<f32>, first: bool) -> vec4<f32> {
    let xy = vec2<i32>(floor(at.xy));
    let size = vec2<i32>(textureDimensions(post_a));
    var c = vec3<f32>(0.0);
    for (var j = 0; j < 4; j++) {
        let yy = min(max(2 * xy.y + j - 1, 0), size.y - 1);
        for (var i = 0; i < 4; i++) {
            let xx = min(max(2 * xy.x + i - 1, 0), size.x - 1);
            var s = textureLoad(post_a, vec2<i32>(xx, yy), 0).rgb;
            if first {
                s = bright_extract(s);
            }
            c += s * (BLOOM_WT[i] * BLOOM_WT[j]);
        }
    }
    return vec4<f32>(c, 1.0);
}

@fragment
fn fs_down_first(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return bloom_down_impl(at, true);
}

@fragment
fn fs_down(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return bloom_down_impl(at, false);
}

fn up_from(src_size: vec2<i32>, xy: vec2<i32>) -> vec3<f32> {
    let m = xy / 2;
    var x0 = max(m.x - 1, 0);
    var x1 = m.x;
    var fx = 0.75;
    if xy.x % 2 == 1 {
        x0 = m.x;
        x1 = m.x + 1;
        fx = 0.25;
    }
    var y0 = max(m.y - 1, 0);
    var y1 = m.y;
    var fy = 0.75;
    if xy.y % 2 == 1 {
        y0 = m.y;
        y1 = m.y + 1;
        fy = 0.25;
    }
    x0 = min(x0, src_size.x - 1);
    x1 = min(x1, src_size.x - 1);
    y0 = min(y0, src_size.y - 1);
    y1 = min(y1, src_size.y - 1);
    let top = textureLoad(post_b, vec2<i32>(x0, y0), 0).rgb * (1.0 - fx)
        + textureLoad(post_b, vec2<i32>(x1, y0), 0).rgb * fx;
    let bot = textureLoad(post_b, vec2<i32>(x0, y1), 0).rgb * (1.0 - fx)
        + textureLoad(post_b, vec2<i32>(x1, y1), 0).rgb * fx;
    return top * (1.0 - fy) + bot * fy;
}

// post_a = this level's downsample, post_b = accumulated upsample from level below.
@fragment
fn fs_up(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let xy = vec2<i32>(floor(at.xy));
    return vec4<f32>(textureLoad(post_a, xy, 0).rgb + up_from(vec2<i32>(textureDimensions(post_b)), xy), 1.0);
}

// post_a = exposed HDR frame, post_b = top accumulated bloom level (half size),
// post_mat = materials, post_frame = first-pass RGBA8 frame (for FLAT cards).
@fragment
fn fs_final(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(floor(at.xy));
    let m = textureLoad(post_mat, px, 0).xy;
    let kind = (m.y >> 9u) & 3u;
    if kind == 2u {
        return textureLoad(post_frame, px, 0);
    }
    let x = textureLoad(post_a, px, 0).rgb
        + up_from(vec2<i32>(textureDimensions(post_b)), px) * (L.part2.y / 5.0);
    return vec4<f32>(encode_curve(x) / 255.0, 1.0);
}

// ---------------------------------------------------------------------------
// Screen-space reflections (ADR 0042, piece N5) — Group 1 + Group 2.
// Group 1 holds frame, planes, materials, textures (for clouds);
// Group 2 holds post_a = hdr_a (.rgb = exposed light, .a = kr), post_b = along (or ssr_half).

fn ssr_probe(q: vec3<f32>, r: vec3<f32>, t_m: f32) -> vec4<f32> {
    let inv_cell = 1.0 / max(L.origin.w, 1.0e-6);
    let s = q + r * (t_m * inv_cell);
    let sp = vec4<f32>(s, 1.0);
    let sw = dot(L.rows[3], sp);
    if sw <= 1.0e-4 {
        return vec4<f32>(-1.0, 0.0, 0.0, 0.0);
    }
    let w = L.toward.w;
    let h = L.sun_dir.w;
    let qx = floor(dot(L.rows[0], sp) / sw);
    let qy = floor(dot(L.rows[1], sp) / sw);
    if qx < 0.0 || qy < 0.0 || qx >= w || qy >= h {
        return vec4<f32>(-1.0, 0.0, 0.0, 0.0);
    }
    let ix = i32(qx);
    let iy = i32(qy);
    let ex = abs(((f32(ix) + 0.5) / w) * 2.0 - 1.0);
    let ey = abs(((f32(iy) + 0.5) / h) * 2.0 - 1.0);
    let sa = along_of(s);
    let scene = textureLoad(post_b, vec2<i32>(ix, iy), 0).r;
    return vec4<f32>(qy * w + qx, sa, max(ex, ey), scene);
}

fn ssr_behind(sa: f32, scene: f32, t_m: f32) -> bool {
    return scene > 0.0 && sa > scene + 0.02 && sa - scene < max(t_m * 0.08, 0.4);
}

// Trace one SSR ray at full-resolution pixel `px`, returning fogged exposed reflection.
fn ssr_trace(px: vec2<i32>) -> vec3<f32> {
    let plane = textureLoad(planes, px, 0);
    let n = plane.xyz;
    let q = on_plane(f32(px.x) + 0.5, f32(px.y) + 0.5, n, plane.w);
    var v = L.toward.xyz;
    var dist = 0.0;
    if L.eye.w == 1.0 {
        let to = L.eye.xyz - q;
        let l = sqrt(dot(to, to));
        v = to / l;
        dist = l * L.origin.w;
    }
    let nv = dot(n, v);
    let r = n * (2.0 * nv) - v;
    let ex = L.ground.w;
    var refl = reflected(r) * ex;
    let w_u = u32(L.toward.w);
    var prev = 0.0;
    var t = 0.25;
    for (var step = 0; step < 40; step++) {
        let pr = ssr_probe(q, r, t);
        if pr.x < 0.0 {
            break;
        }
        if ssr_behind(pr.y, pr.w, t) {
            var lo = prev;
            var hi = t;
            for (var b = 0; b < 4; b++) {
                let mid = (lo + hi) * 0.5;
                let pm = ssr_probe(q, r, mid);
                if pm.x >= 0.0 && ssr_behind(pm.y, pm.w, mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            let ph = ssr_probe(q, r, hi);
            if ph.x >= 0.0 {
                let idx = u32(ph.x);
                let hpx = vec2<i32>(i32(idx % w_u), i32(idx / w_u));
                let hm = textureLoad(materials, hpx, 0).xy;
                if ((hm.y >> 9u) & 3u) != 2u {
                    let hit = textureLoad(post_a, hpx, 0).rgb;
                    refl = lerp3(refl, hit, 1.0 - ease(0.85, 1.0, ph.z));
                }
            }
            break;
        }
        prev = t;
        t = t * 1.15 + 0.05;
    }
    if L.eye.w == 1.0 {
        let fo = dist * L.sun.w;
        let keep = 1.0 / (1.0 + fo * fo * 3.0);
        let hz = haze(v) * ex;
        refl = hz + (refl - hz) * keep;
    }
    return refl;
}

// Full-res SSR -> Rgba16Float (feeds bloom pyramid).
@fragment
fn fs_ssr(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(floor(at.xy));
    let base = textureLoad(post_a, px, 0);
    let k = base.a;
    if k <= 0.0 {
        return vec4<f32>(base.rgb, 1.0);
    }
    let m = textureLoad(materials, px, 0).xy;
    if ((m.y >> 9u) & 3u) != 1u {
        return vec4<f32>(base.rgb, 1.0);
    }
    let refl = ssr_trace(px);
    return vec4<f32>(base.rgb * (1.0 - k) + refl * k, 1.0);
}

// Full-res SSR + tone map directly -> Rgba8Unorm (when bloom is off, saves one 16F target).
@fragment
fn fs_ssr_final(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(floor(at.xy));
    let m = textureLoad(materials, px, 0).xy;
    let kind = (m.y >> 9u) & 3u;
    if kind == 2u {
        return textureLoad(frame, px, 0);
    }
    let base = textureLoad(post_a, px, 0);
    let k = base.a;
    var x = base.rgb;
    if k > 0.0 && kind == 1u {
        let refl = ssr_trace(px);
        x = base.rgb * (1.0 - k) + refl * k;
    }
    return vec4<f32>(encode_curve(x) / 255.0, 1.0);
}

// Half-res SSR -> Rgba16Float (half size): picks the first reflective pixel in each 2x2 tile.
@fragment
fn fs_ssr_half(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let hxy = vec2<i32>(floor(at.xy));
    let w = i32(L.toward.w);
    let h = i32(L.sun_dir.w);
    var found = false;
    var best_px = hxy * 2;
    for (var dy = 0; dy < 2; dy++) {
        let fy = hxy.y * 2 + dy;
        if found || fy >= h {
            continue;
        }
        for (var dx = 0; dx < 2; dx++) {
            let fx = hxy.x * 2 + dx;
            if found || fx >= w {
                continue;
            }
            let p = vec2<i32>(fx, fy);
            if textureLoad(post_a, p, 0).a > 0.0 {
                found = true;
                best_px = p;
            }
        }
    }
    if !found {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    let m = textureLoad(materials, best_px, 0).xy;
    if ((m.y >> 9u) & 3u) != 1u {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    return vec4<f32>(ssr_trace(best_px), 1.0);
}

// Compose half-res SSR onto full-res HDR -> Rgba16Float (feeds bloom).
// post_a = hdr_a, post_b = ssr_half.
@fragment
fn fs_ssr_compose(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(floor(at.xy));
    let base = textureLoad(post_a, px, 0);
    let k = base.a;
    if k <= 0.0 {
        return vec4<f32>(base.rgb, 1.0);
    }
    let refl = textureLoad(post_b, px / 2, 0).rgb;
    return vec4<f32>(base.rgb * (1.0 - k) + refl * k, 1.0);
}

// Compose half-res SSR + tone map -> Rgba8Unorm (when bloom is off).
// post_a = hdr_a, post_b = ssr_half, post_mat = materials, post_frame = prev.
@fragment
fn fs_ssr_compose_final(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(floor(at.xy));
    let m = textureLoad(post_mat, px, 0).xy;
    if ((m.y >> 9u) & 3u) == 2u {
        return textureLoad(post_frame, px, 0);
    }
    let base = textureLoad(post_a, px, 0);
    let k = base.a;
    var x = base.rgb;
    if k > 0.0 {
        let refl = textureLoad(post_b, px / 2, 0).rgb;
        x = base.rgb * (1.0 - k) + refl * k;
    }
    return vec4<f32>(encode_curve(x) / 255.0, 1.0);
}
