// Study spike (not engine code). The look of `shared/src/refcpu.rs`, written again for the GPU:
// the same formulas in the same order, so that the two pictures can be compared.
struct Globals {
  view_proj: mat4x4<f32>,
  casc0: mat4x4<f32>,
  casc1: mat4x4<f32>,
  eye: vec4<f32>,      // xyz, tan of half the upright field of view
  fwd: vec4<f32>,      // xyz, aspect
  right: vec4<f32>,    // xyz, width
  up: vec4<f32>,       // xyz, height
  sun_dir: vec4<f32>,  // xyz, night
  sun: vec4<f32>,      // rgb, fog
  sky: vec4<f32>,
  ground: vec4<f32>,
  horizon: vec4<f32>,
  zenith: vec4<f32>,
  casc: vec4<f32>,     // radius 0, radius 1, until 0, until 1
  grid: vec4<f32>,     // origin x, origin y, cell, shadow reach
  grid_n: vec4<u32>,   // cells along x, along y, shadow map size, flags
  look: vec4<f32>,     // level 2: exposure, clouds, bloom, the camera's near plane
  look2: vec4<f32>,    // level 2: lamp gain, window glow, the texture layers' size, the corner shadow's scale (1 or 2)
  skin: vec4<u32>,     // level 4: the first skinned copy's instance, bones a copy, the wet's bits, normals in 8 bits
};
struct Material { color_rough: vec4<f32>, tex_glow: vec4<f32> };
struct Lamp { pos_radius: vec4<f32>, color: vec4<f32> };

@group(0) @binding(0) var<uniform> g: Globals;
// Level 4: every skinned copy's bones, three rows each (`scene::skin_point`).
@group(0) @binding(1) var<storage, read> bones: array<vec4<f32>>;
@group(1) @binding(0) var<storage, read> materials: array<Material>;
@group(1) @binding(1) var<storage, read> lamps: array<Lamp>;
@group(1) @binding(2) var<storage, read> cells: array<vec2<u32>>;
@group(1) @binding(3) var<storage, read> lamp_index: array<u32>;
@group(1) @binding(4) var tex: texture_2d_array<f32>;
@group(1) @binding(5) var samp: sampler;
@group(1) @binding(6) var shadow_tex: texture_depth_2d_array;
@group(1) @binding(7) var relief_tex: texture_2d_array<f32>;
@group(1) @binding(8) var ao_tex: texture_2d<f32>;

const TEX: u32 = 1u;
const SHADOW: u32 = 2u;
const LAMPS: u32 = 4u;
const FOG: u32 = 8u;
const SPEC: u32 = 16u;

struct VIn {
  @location(0) p: vec3<f32>,
  @location(1) n: vec3<f32>,
  @location(2) uv: vec2<f32>,
  @location(3) mat: u32,
  @location(4) owner: u32,
  @location(5) r0: vec4<f32>,
  @location(6) r1: vec4<f32>,
  @location(7) r2: vec4<f32>,
  @location(8) inst_owner: u32,
  @builtin(instance_index) ii: u32,
};
struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) pos: vec3<f32>,
  @location(1) n: vec3<f32>,
  @location(2) uv: vec2<f32>,
  @location(3) @interpolate(flat) mat: u32,
  @location(4) @interpolate(flat) owner: u32,
};

// Level 4: a skinned copy's vertex through its two bones (bone 0, bone 1 and the weight of bone 1
// in the vertex's owner), as `scene::skin_point` does it; any other vertex as it is.
fn bone_row(k: u32, v: vec3<f32>, t: f32) -> vec3<f32> {
  return vec3<f32>(dot(bones[k].xyz, v) + bones[k].w * t, dot(bones[k + 1u].xyz, v) + bones[k + 1u].w * t, dot(bones[k + 2u].xyz, v) + bones[k + 2u].w * t);
}
// The vertex's owner as bits: the one place the variant FLOAT_IDS (owners as f32) swaps.
fn owner_bits(i: VIn) -> u32 { return i.owner; }
fn skinned(i: VIn, v: vec3<f32>, t: f32) -> vec3<f32> {
  if (i.ii < g.skin.x) { return v; }
  let base = (i.ii - g.skin.x) * g.skin.y;
  let bits = owner_bits(i);
  let b0 = (base + (bits & 255u)) * 3u;
  let b1 = (base + ((bits >> 8u) & 255u)) * 3u;
  let w1 = f32(bits >> 16u) / 65535.0;
  return bone_row(b0, v, t) * (1.0 - w1) + bone_row(b1, v, t) * w1;
}
fn world(i: VIn) -> vec3<f32> {
  let p = vec4<f32>(skinned(i, i.p, 1.0), 1.0);
  return vec3<f32>(dot(i.r0, p), dot(i.r1, p), dot(i.r2, p));
}

@vertex fn vs(i: VIn) -> VOut {
  var o: VOut;
  let wp = world(i);
  o.clip = g.view_proj * vec4<f32>(wp, 1.0);
  o.pos = wp;
  let nm = normalize(skinned(i, i.n, 0.0));
  o.n = vec3<f32>(dot(i.r0.xyz, nm), dot(i.r1.xyz, nm), dot(i.r2.xyz, nm));
  o.uv = i.uv;
  o.mat = i.mat;
  o.owner = select(i.inst_owner, i.owner, i.inst_owner == 0xffffffffu) + 1u;
  return o;
}
@vertex fn vs_shadow0(i: VIn) -> @builtin(position) vec4<f32> { return g.casc0 * vec4<f32>(world(i), 1.0); }
@vertex fn vs_shadow1(i: VIn) -> @builtin(position) vec4<f32> { return g.casc1 * vec4<f32>(world(i), 1.0); }

fn shadow(pos: vec3<f32>, n: vec3<f32>, along: f32) -> f32 {
  var layer = -1;
  var radius = 0.0;
  if (along < g.casc.z) { layer = 0; radius = g.casc.x; } else if (along < g.casc.w) { layer = 1; radius = g.casc.y; }
  if (layer < 0) { return 1.0; }
  let size = f32(g.grid_n.z);
  let texel = 2.0 * radius / size;
  let ndl = max(dot(n, g.sun_dir.xyz), 0.0);
  let off = texel * (1.0 + 2.0 * (1.0 - ndl));
  let q = vec4<f32>(pos + n * off, 1.0);
  var p: vec3<f32>;
  if (layer == 0) { p = (g.casc0 * q).xyz; } else { p = (g.casc1 * q).xyz; }
  let bias = 0.6 * texel / (2.0 * g.grid.w);
  let c = vec2<i32>(floor(vec2<f32>((p.x * 0.5 + 0.5) * size, (0.5 - p.y * 0.5) * size)));
  let n_px = i32(g.grid_n.z);
  var lit = 0.0;
  for (var dy = -1; dy <= 1; dy++) {
    for (var dx = -1; dx <= 1; dx++) {
      let xy = c + vec2<i32>(dx, dy);
      var open = true;
      if (xy.x >= 0 && xy.y >= 0 && xy.x < n_px && xy.y < n_px) {
        open = p.z - bias <= textureLoad(shadow_tex, xy, layer, 0);
      }
      if (open) { lit += 1.0; }
    }
  }
  return lit / 9.0;
}

fn encode(c: vec3<f32>) -> vec3<f32> {
  let x = max(c, vec3<f32>(0.0));
  let t = clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
  let s1 = sqrt(t);
  let s2 = sqrt(s1);
  let s3 = sqrt(s2);
  return clamp(0.5851224 * s1 + 0.7831403 * s2 - 0.3682627 * s3, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn look(i: VOut) -> vec3<f32> {
  let flags = g.grid_n.w;
  let m = materials[i.mat];
  // Sampled before any branch: the GPU needs the neighbours' coordinates to pick the level.
  let sampled = textureSample(tex, samp, i.uv, i32(m.tex_glow.x));
  var texel = vec4<f32>(1.0, 1.0, 1.0, 0.0);
  if ((flags & TEX) != 0u) { texel = sampled; }
  let night = g.sun_dir.w;
  let tint = m.color_rough.rgb;
  let own = min(texel.a * 2.0, 1.0);
  let shine = max(texel.a * 2.0 - 1.0, 0.0);
  let dim = 1.0 - shine * (1.0 - night) * 0.8;
  let base = texel.rgb * (tint + (vec3<f32>(1.0) - tint) * own) * dim;
  let albedo = base * base;
  let n = normalize(i.n);
  let to_eye = g.eye.xyz - i.pos;
  let dist = sqrt(dot(to_eye, to_eye));
  let v = to_eye / dist;
  let ndl = max(dot(n, g.sun_dir.xyz), 0.0);
  let amb = mix(g.ground.rgb, g.sky.rgb, n.z * 0.5 + 0.5);
  var lit = 1.0;
  if ((flags & SHADOW) != 0u) { lit = shadow(i.pos, n, dot(i.pos - g.eye.xyz, g.fwd.xyz)); }
  var spec = 0.0;
  if ((flags & SPEC) != 0u) {
    let h = normalize(g.sun_dir.xyz + v);
    let s = max(dot(n, h), 0.0);
    let s2 = s * s;
    let s4 = s2 * s2;
    let s8 = s4 * s4;
    let s32 = s8 * s8 * s8 * s8;
    let gloss = (1.0 - m.color_rough.a) + own * 0.5;
    spec = gloss * gloss * s32 * ndl * lit * 0.6;
  }
  var c = albedo * (g.sun.rgb * ndl * lit + amb) + g.sun.rgb * spec;
  if ((flags & LAMPS) != 0u && night > 0.0) {
    let cx = floor((i.pos.x - g.grid.x) / g.grid.z);
    let cy = floor((i.pos.y - g.grid.y) / g.grid.z);
    if (cx >= 0.0 && cy >= 0.0 && cx < f32(g.grid_n.x) && cy < f32(g.grid_n.y)) {
      let cell = cells[u32(cy) * g.grid_n.x + u32(cx)];
      for (var k = 0u; k < cell.y; k++) {
        let l = lamps[lamp_index[cell.x + k]];
        let d = l.pos_radius.xyz - i.pos;
        let d2 = dot(d, d);
        let r2 = l.pos_radius.w * l.pos_radius.w;
        if (d2 < r2) {
          let fall = 1.0 - d2 / r2;
          let facing = max(dot(n, d) / max(sqrt(d2), 1e-4), 0.0) * 0.85 + 0.15;
          c += albedo * l.color.rgb * (fall * fall * facing * night);
        }
      }
    }
  }
  c += albedo * ((m.tex_glow.y + shine * 1.1) * night);
  if ((flags & FOG) != 0u) {
    let f = dist * g.sun.w;
    let keep = 1.0 / (1.0 + f * f * 3.0);
    c = g.horizon.rgb + (c - g.horizon.rgb) * keep;
  }
  return c;
}

struct FOut { @location(0) color: vec4<f32>, @location(1) id: u32 };

@fragment fn fs(i: VOut) -> FOut {
  var o: FOut;
  o.color = vec4<f32>(encode(look(i)), 1.0);
  o.id = i.owner;
  return o;
}
@fragment fn fs_color(i: VOut) -> @location(0) vec4<f32> { return vec4<f32>(encode(look(i)), 1.0); }

@vertex fn vs_sky(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32(i32(vi & 1u) * 4 - 1), f32(i32(vi >> 1u) * 4 - 1), 0.0, 1.0);
}

fn sky(fc: vec4<f32>) -> vec3<f32> {
  let nx = fc.x / g.right.w * 2.0 - 1.0;
  let ny = 1.0 - fc.y / g.up.w * 2.0;
  let dir = normalize(g.fwd.xyz + g.right.xyz * (nx * g.eye.w * g.fwd.w) + g.up.xyz * (ny * g.eye.w));
  let t = sqrt(max(dir.z, 0.0));
  var c = mix(g.horizon.rgb, g.zenith.rgb, t);
  let d = max(dot(dir, g.sun_dir.xyz), 0.0);
  let d2 = d * d;
  let d4 = d2 * d2;
  let d8 = d4 * d4;
  let d32 = d8 * d8 * d8 * d8;
  let halo = d32 * d32 * 0.25;
  let disc = clamp((d - 0.9994) / 0.0003, 0.0, 1.0) * 6.0;
  c += g.sun.rgb * (halo + disc);
  return c;
}

@fragment fn fs_sky(@builtin(position) fc: vec4<f32>) -> FOut {
  var o: FOut;
  o.color = vec4<f32>(encode(sky(fc)), 1.0);
  o.id = 0u;
  return o;
}
@fragment fn fs_sky_color(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> { return vec4<f32>(encode(sky(fc)), 1.0); }

// ---------------------------------------------------------------------------------------------
// Level 2 (piece E9): `shared/src/look2.rs` written again, the same formulas in the same order.
const NIGHT2: u32 = 32u;
const REFLECT: u32 = 4096u;
const WET: u32 = 8192u;
// Level 4: how much of this pixel is its reflection, left for the reflection pass.
var<private> refl_k: f32 = 0.0;

fn hash3(x: u32, y: u32, seed: u32) -> u32 {
  var h = (x * 0x9E3779B1u) ^ (y * 0x85EBCA77u) ^ (seed * 0xC2B2AE3Du);
  h = h ^ (h >> 15u);
  h = h * 0x2C1B3C6Du;
  h = h ^ (h >> 12u);
  h = h * 0x297A2D39u;
  return h ^ (h >> 15u);
}
const WEAR: u32 = 16384u;
const LIGHT: u32 = 32768u;
// `look2::puddles`.
fn puddles(x: f32, y: f32) -> f32 { return noise2(x / 2.5, y / 2.5, 733u); }
// `look2::wear`.
fn wear(pos: vec3<f32>, ng: vec3<f32>) -> f32 {
  if (abs(ng.z) < 0.3) {
    let along = pos.x * abs(ng.y) + pos.y * abs(ng.x);
    let foot = (1.0 - smooth01(0.0, 1.5, pos.z - 0.15)) * (0.22 + 0.12 * noise2(along / 1.7, 0.5, 761u));
    let streak = smooth01(0.55, 0.9, noise2(along / 0.32, pos.z / 3.8, 767u)) * 0.16;
    return max(foot, streak);
  } else if (ng.z > 0.9) {
    return smooth01(0.35, 0.8, noise2(pos.x / 6.0, pos.y / 6.0, 773u)) * 0.18;
  }
  return 0.0;
}
// `look2::haze_colour`.
fn haze_colour(v: vec3<f32>) -> vec3<f32> {
  if ((g.grid_n.w & LIGHT) == 0u) { return g.horizon.rgb; }
  let toward = max(-dot(v, g.sun_dir.xyz), 0.0);
  let t2 = toward * toward;
  return g.horizon.rgb + g.sun.rgb * (0.06 * t2 * t2 * (1.0 - g.sun_dir.w));
}
// `look2::noise2`.
fn noise2(fx: f32, fy: f32, seed: u32) -> f32 {
  let ix = floor(fx);
  let iy = floor(fy);
  let tx = fx - ix;
  let ty = fy - iy;
  let h00 = f32(hash3(bitcast<u32>(i32(ix)), bitcast<u32>(i32(iy)), seed) & 1023u) / 1023.0;
  let h10 = f32(hash3(bitcast<u32>(i32(ix + 1.0)), bitcast<u32>(i32(iy)), seed) & 1023u) / 1023.0;
  let h01 = f32(hash3(bitcast<u32>(i32(ix)), bitcast<u32>(i32(iy + 1.0)), seed) & 1023u) / 1023.0;
  let h11 = f32(hash3(bitcast<u32>(i32(ix + 1.0)), bitcast<u32>(i32(iy + 1.0)), seed) & 1023u) / 1023.0;
  let sx = tx * tx * (3.0 - 2.0 * tx);
  let sy = ty * ty * (3.0 - 2.0 * ty);
  let top = h00 + (h10 - h00) * sx;
  let bot = h01 + (h11 - h01) * sx;
  return top + (bot - top) * sy;
}
// `look2::reflected`.
fn reflected(r: vec3<f32>, px: f32) -> vec3<f32> {
  let night = g.sun_dir.w;
  let street = (g.sun.rgb * (0.22 * (1.0 - night)) + g.sky.rgb) * 0.32;
  let up = smooth01(-0.02, 0.2, r.z);
  var sky = street;
  if (up > 0.0) { sky = sky2(normalize(vec3<f32>(r.x, r.y, max(r.z, 0.001))), px); }
  return mix(street, sky, up);
}
const AO: u32 = 64u;
const RELIEF: u32 = 128u;
const GLASS: u32 = 256u;
const SKY2: u32 = 512u;
const CURVE2: u32 = 1024u;
const CLOUD_HEIGHT: f32 = 1500.0;
const CLOUD_SPAN: f32 = 6000.0;
const CLOUDS: i32 = 20;
const AO_RADIUS: f32 = 0.6;

fn smooth01(e0: f32, e1: f32, x: f32) -> f32 {
  let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
  return t * t * (3.0 - 2.0 * t);
}

fn axes_u(n: vec3<f32>) -> vec3<f32> {
  var up = vec3<f32>(0.0, 0.0, 1.0);
  if (abs(n.z) > 0.99) { up = vec3<f32>(0.0, 1.0, 0.0); }
  return normalize(cross(up, n));
}

// The base-2 logarithm of `refcpu::log2`: the float's exponent and a parabola.
fn log2x(x: f32) -> f32 {
  let bits = bitcast<u32>(x);
  let e = f32(i32((bits >> 23u) & 255u) - 127);
  let m = bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u);
  return e + (-0.344845 * m + 2.024658) * m - 1.674873;
}

fn sky2(dir: vec3<f32>, px: f32) -> vec3<f32> {
  let flags = g.grid_n.w;
  let night = g.sun_dir.w;
  let h = max(dir.z, 0.0);
  var c = mix(g.horizon.rgb, g.zenith.rgb, sqrt(h));
  let cosd = dot(dir, g.sun_dir.xyz);
  let d = max(cosd, 0.0);
  let k = 1.64 - 1.6 * cosd;
  let mie = 0.36 / (k * sqrt(k));
  let disc = clamp((d - 0.9994) / 0.0003, 0.0, 1.0) * 6.0;
  let sunlit = 1.0 - night;
  c += g.sun.rgb * (mie * 0.006 * sunlit + disc);
  if ((flags & SKY2) != 0u && g.look.y > 0.0 && dir.z > 0.0) {
    let z = max(dir.z, 0.02);
    let t = CLOUD_HEIGHT / z;
    let uv = vec2<f32>((g.eye.x + dir.x * t) / CLOUD_SPAN, (g.eye.y + dir.y * t) / CLOUD_SPAN);
    let texels = t * px / max(z, 0.05) * g.look2.z / CLOUD_SPAN;
    let lod = clamp(log2x(max(texels, 1e-6)), 0.0, f32(textureNumLevels(tex) - 1));
    let dens = textureSampleLevel(tex, samp, uv, CLOUDS, lod).r;
    let a = clamp(dens * 1.6 - (1.0 - g.look.y) * 0.6, 0.0, 1.0) * smooth01(0.0, 0.22, dir.z);
    let bright = g.sun.rgb * (0.34 * sunlit) + g.sky.rgb * 0.9;
    let grey = g.sun.rgb * (0.12 * sunlit) + g.sky.rgb * 0.75;
    var cloud = mix(bright, grey, min(dens * 1.4, 1.0));
    cloud += g.sun.rgb * (mie * 0.02 * sunlit * (1.0 - dens));
    cloud += g.horizon.rgb * (1.5 * night);
    c = mix(c, cloud, a);
  }
  return c;
}

fn look2(i: VOut) -> vec3<f32> {
  let flags = g.grid_n.w;
  let m = materials[i.mat];
  let layer = i32(m.tex_glow.x);
  // Sampled before any branch: the GPU needs the neighbours' coordinates to pick the level.
  let sampled = textureSample(tex, samp, i.uv, layer);
  let sampled_relief = textureSample(relief_tex, samp, i.uv, layer);
  var texel = vec4<f32>(1.0, 1.0, 1.0, 0.0);
  if ((flags & TEX) != 0u) { texel = sampled; }
  // A leaf card's alpha is its cut, not glass.
  if (layer == LEAF) { texel.a = 0.0; }
  let night = g.sun_dir.w;
  let tint = m.color_rough.rgb;
  let own = min(texel.a * 2.0, 1.0);
  let shine = max(texel.a * 2.0 - 1.0, 0.0);
  var glassy = 0.0;
  if ((flags & GLASS) != 0u) { glassy = max(own, select(0.0, 1.0, m.color_rough.a < 0.15)); }
  let dim = 1.0 - shine * (1.0 - night) * 0.8;
  let base = texel.rgb * (tint + (vec3<f32>(1.0) - tint) * own) * dim;
  var albedo = base * base;
  let ng = normalize(i.n);
  var wet = 0.0;
  if ((flags & WET) != 0u && ng.z > 0.9 && i.pos.z < 0.4) { wet = bitcast<f32>(g.skin.z); }
  var pud = 0.0;
  if (wet > 0.0) { pud = smooth01(0.5, 0.7, puddles(i.pos.x, i.pos.y)); albedo = albedo * (1.0 - 0.5 * wet); }
  if ((flags & WEAR) != 0u) { albedo = albedo * (1.0 - wear(i.pos, ng)); }
  var n = ng;
  var rough = m.color_rough.a;
  if ((flags & RELIEF) != 0u && sampled_relief.a > 0.5) {
    let u = axes_u(ng);
    let v = cross(ng, u);
    let tx = sampled_relief.r * 2.0 - 1.0;
    let ty = sampled_relief.g * 2.0 - 1.0;
    let tz = sqrt(max(1.0 - tx * tx - ty * ty, 0.0));
    n = normalize(u * tx + v * ty + ng * tz);
    rough = sampled_relief.b;
  }
  if (wet > 0.0) { rough = max(rough * (1.0 - wet * (0.6 + 0.4 * pud)), 0.04); }
  let to_eye = g.eye.xyz - i.pos;
  let dist = sqrt(dot(to_eye, to_eye));
  let v = to_eye * (1.0 / dist);
  let ndl = min(max(dot(n, g.sun_dir.xyz), 0.0), max(dot(ng, g.sun_dir.xyz), 0.0) * 4.0);
  var occ = 1.0;
  if ((flags & AO) != 0u) { occ = textureLoad(ao_tex, vec2<i32>(i.clip.xy) / i32(g.look2.w), 0).r; }
  var amb = mix(g.ground.rgb, g.sky.rgb, n.z * 0.5 + 0.5) * occ;
  var lit = 1.0;
  if ((flags & SHADOW) != 0u) { lit = shadow(i.pos, ng, dot(i.pos - g.eye.xyz, g.fwd.xyz)); }
  if ((flags & LIGHT) != 0u) {
    let bounce = 0.28 * max(g.sun_dir.z, 0.0) * (0.5 - 0.5 * n.z) * (1.0 - night);
    amb = amb + g.sun.rgb * (bounce * occ);
    amb = amb * (1.0 + 0.25 * (1.0 - lit) * (1.0 - night));
  }
  let hv = normalize(g.sun_dir.xyz + v);
  let s = max(dot(n, hv), 0.0);
  let gloss = 1.0 - rough;
  let p = gloss * gloss * 9.0;
  let k0 = min(u32(floor(p)), 9u);
  let fr = p - f32(k0);
  var pw: array<f32, 11>;
  var q = s;
  for (var k = 0u; k < 11u; k++) { q = q * q; pw[k] = q; }
  let sp = pw[k0] + (pw[k0 + 1u] - pw[k0]) * fr;
  let e = f32(2u << k0) * (1.0 + fr);
  let vh = max(1.0 - max(dot(v, hv), 0.0), 0.0);
  let vh2 = vh * vh;
  let fres = 0.04 + 0.96 * vh2 * vh2 * vh;
  let spec = (e + 2.0) / 8.0 * sp * fres * ndl * lit;
  var c = albedo * (g.sun.rgb * ndl * lit + amb) + g.sun.rgb * spec;
  let px = 2.0 * g.eye.w / g.up.w;
  refl_k = 0.0;
  if (glassy > 0.0 || wet > 0.0) {
    let nv = dot(n, v);
    let r = n * (2.0 * nv) - v;
    let cv = max(1.0 - max(nv, 0.0), 0.0);
    let cv2 = cv * cv;
    let fr = 0.04 + 0.96 * cv2 * cv2 * cv;
    let k_glass = glassy * (0.14 + 0.86 * fr) * (1.0 - 0.7 * shine * night);
    let k_wet = wet * (0.06 + 0.46 * pud) * (0.25 + 0.75 * fr);
    let k = max(k_glass, k_wet);
    if ((flags & REFLECT) != 0u) {
      refl_k = k;
    } else {
      c = mix(c, reflected(r, px), k);
    }
  }
  if ((flags & LAMPS) != 0u && night > 0.0) {
    let cx = floor((i.pos.x - g.grid.x) / g.grid.z);
    let cy = floor((i.pos.y - g.grid.y) / g.grid.z);
    if (cx >= 0.0 && cy >= 0.0 && cx < f32(g.grid_n.x) && cy < f32(g.grid_n.y)) {
      let cell = cells[u32(cy) * g.grid_n.x + u32(cx)];
      for (var k = 0u; k < cell.y; k++) {
        let l = lamps[lamp_index[cell.x + k]];
        let d = l.pos_radius.xyz - i.pos;
        let d2 = dot(d, d);
        let r2 = l.pos_radius.w * l.pos_radius.w;
        if (d2 < r2) {
          var kk = 0.0;
          if ((flags & NIGHT2) != 0u) {
            let x = d2 / r2;
            let w = (1.0 - x * x) * (1.0 - x * x);
            let dl = max(sqrt(d2), 1e-4);
            let down = d.z / dl;
            let cone = clamp((down - 0.25) / 0.55, 0.0, 1.0);
            let facing = max(dot(n, d) / dl, 0.0);
            kk = w / (d2 + 1.0) * (0.12 + 0.88 * cone * cone) * facing * g.look2.x * (0.5 + 0.5 * occ);
          } else {
            let fall = 1.0 - d2 / r2;
            kk = fall * fall * (max(dot(n, d) / max(sqrt(d2), 1e-4), 0.0) * 0.85 + 0.15);
          }
          c += albedo * l.color.rgb * (kk * night);
          if (wet > 0.0) {
            let dl = max(sqrt(d2), 1e-4);
            let hl = normalize(d * (1.0 / dl) + v);
            var sp2 = max(dot(n, hl), 0.0);
            for (var q = 0; q < 7; q++) { sp2 = sp2 * sp2; }
            let x = d2 / r2;
            let w = (1.0 - x * x) * (1.0 - x * x);
            c += l.color.rgb * (sp2 * (1.5 + 4.5 * pud) * wet * w * night * g.look2.x * 4.0 / (d2 + 1.0));
          }
        }
      }
    }
  }
  var wg = 1.1;
  if ((flags & NIGHT2) != 0u) { wg = g.look2.y; }
  c += albedo * ((m.tex_glow.y + shine * wg) * night);
  if ((flags & FOG) != 0u) {
    let fo = dist * g.sun.w;
    let keep = 1.0 / (1.0 + fo * fo * 3.0);
    let haze = haze_colour(v);
    c = haze + (c - haze) * keep;
  }
  return c;
}

fn exposed(c: vec3<f32>) -> vec4<f32> {
  var x = c;
  if ((g.grid_n.w & CURVE2) != 0u) { x = c * g.look.x; }
  return vec4<f32>(x, 1.0);
}

// The frame's light with the pixel's reflectance in alpha (0 unless level 4's reflections are on;
// nothing below level 4 reads alpha).
fn with_k(c: vec4<f32>) -> vec4<f32> { return vec4<f32>(c.rgb, refl_k); }
@fragment fn fs_hdr(i: VOut) -> FOut {
  var o: FOut;
  o.color = with_k(exposed(look2(i)));
  o.id = i.owner;
  return o;
}
@fragment fn fs_hdr_color(i: VOut) -> @location(0) vec4<f32> { return with_k(exposed(look2(i))); }

fn sky_dir(fc: vec4<f32>) -> vec3<f32> {
  let nx = fc.x / g.right.w * 2.0 - 1.0;
  let ny = 1.0 - fc.y / g.up.w * 2.0;
  return normalize(g.fwd.xyz + g.right.xyz * (nx * g.eye.w * g.fwd.w) + g.up.xyz * (ny * g.eye.w));
}
@fragment fn fs_sky_hdr(@builtin(position) fc: vec4<f32>) -> FOut {
  var o: FOut;
  o.color = exposed(sky2(sky_dir(fc), 2.0 * g.eye.w / g.up.w));
  o.id = 0u;
  return o;
}
@fragment fn fs_sky_hdr_color(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
  return exposed(sky2(sky_dir(fc), 2.0 * g.eye.w / g.up.w));
}

// The prepass: each pixel's normal, for the shadow in corners (depth is the pass's own). Level
// 4's part `memory` stores it in 8 bits, from -1..1 to 0..1 (`look2::q8_normal`).
@fragment fn fs_pre(i: VOut) -> @location(0) vec4<f32> { return vec4<f32>(normalize(i.n), 1.0); }
@fragment fn fs_pre8(i: VOut) -> @location(0) vec4<f32> { return vec4<f32>(normalize(i.n) * 0.5 + 0.5, 1.0); }
@fragment fn fs_pre8_cut(i: VOut) -> @location(0) vec4<f32> {
  if (cut(i)) { discard; }
  return vec4<f32>(normalize(i.n) * 0.5 + 0.5, 1.0);
}
// The normal as the prepass stored it: 8 bits from 0..1 back to -1..1 when look2.w's sign says so.
fn decoded(n: vec3<f32>) -> vec3<f32> {
  if (g.skin.w != 0u) { return n * 2.0 - 1.0; }
  return n;
}

// Passes over the whole frame: the corner shadow, its blur, the glow, the curve.
@group(2) @binding(0) var post_a: texture_2d<f32>;
@group(2) @binding(1) var post_b: texture_2d<f32>;
@group(2) @binding(2) var post_depth: texture_depth_2d;

@vertex fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32(i32(vi & 1u) * 4 - 1), f32(i32(vi >> 1u) * 4 - 1), 0.0, 1.0);
}

const KERNEL = array<vec4<f32>, 12>(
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
const ROT = array<vec2<f32>, 16>(
  vec2<f32>(0.980795, 0.195042), vec2<f32>(0.831497, 0.555529), vec2<f32>(0.555611, 0.831442), vec2<f32>(0.195139, 0.980776),
  vec2<f32>(-0.195042, 0.980795), vec2<f32>(-0.555529, 0.831497), vec2<f32>(-0.831442, 0.555611), vec2<f32>(-0.980776, 0.195139),
  vec2<f32>(-0.980795, -0.195042), vec2<f32>(-0.831497, -0.555529), vec2<f32>(-0.555611, -0.831442), vec2<f32>(-0.195139, -0.980776),
  vec2<f32>(0.195042, -0.980795), vec2<f32>(0.555529, -0.831497), vec2<f32>(0.831442, -0.555611), vec2<f32>(0.980776, -0.195139),
);
const TILE = array<u32, 16>(0u, 8u, 2u, 10u, 12u, 4u, 14u, 6u, 3u, 11u, 1u, 9u, 15u, 7u, 13u, 5u);

fn along_at(p: vec2<i32>) -> f32 {
  let d = textureLoad(post_depth, p, 0);
  if (d <= 0.0) { return 0.0; }
  return g.look.w / d;
}

@fragment fn fs_ao(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
  // At half size, this pixel stands for the frame's pixel at twice its place.
  let xy = vec2<i32>(fc.xy);
  let sc = i32(g.look2.w);
  let full = xy * sc;
  let a = along_at(full);
  if (a <= 0.0) { return vec4<f32>(1.0); }
  let w = g.right.w;
  let h = g.up.w;
  let tx = g.eye.w * g.fwd.w;
  let ty = g.eye.w;
  let nx = (f32(full.x) + 0.5) / w * 2.0 - 1.0;
  let ny = 1.0 - (f32(full.y) + 0.5) / h * 2.0;
  let ray = g.fwd.xyz + g.right.xyz * (nx * tx) + g.up.xyz * (ny * ty);
  let p = g.eye.xyz + ray * a;
  let n = decoded(textureLoad(post_a, full, 0).xyz);
  let radius = AO_RADIUS * (1.0 + a * 0.02);
  let bias = 0.03 + a * 0.002;
  let u0 = axes_u(n);
  let v0 = cross(n, u0);
  let rot = ROT[TILE[u32(xy.y % 4) * 4u + u32(xy.x % 4)]];
  let t = u0 * rot.x + v0 * rot.y;
  let b = cross(n, t);
  var hidden = 0.0;
  for (var k = 0u; k < 12u; k++) {
    let kk = KERNEL[k];
    let s = p + (t * kk.x + b * kk.y + n * kk.z) * (radius * kk.w);
    let d = s - g.eye.xyz;
    let sa = dot(d, g.fwd.xyz);
    if (sa <= g.look.w) { continue; }
    let sx = dot(d, g.right.xyz) / (sa * tx);
    let sy = dot(d, g.up.xyz) / (sa * ty);
    let qx = floor((sx * 0.5 + 0.5) * w);
    let qy = floor((0.5 - sy * 0.5) * h);
    if (qx < 0.0 || qy < 0.0 || qx >= w || qy >= h) { continue; }
    let scene = along_at(vec2<i32>(i32(qx), i32(qy)));
    if (scene > 0.0 && scene < sa - bias) {
      hidden += clamp(2.0 - (sa - scene) / radius, 0.0, 1.0);
    }
  }
  return vec4<f32>(1.0 - hidden / 12.0);
}

@fragment fn fs_ao_blur(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
  let xy = vec2<i32>(fc.xy);
  let sc = i32(g.look2.w);
  let a = along_at(xy * sc);
  if (a <= 0.0) { return vec4<f32>(1.0); }
  let size = vec2<i32>(textureDimensions(post_a));
  var sum = 0.0;
  var n = 0.0;
  for (var dy = -1; dy <= 2; dy++) {
    for (var dx = -1; dx <= 2; dx++) {
      let q = xy + vec2<i32>(dx, dy);
      if (q.x < 0 || q.y < 0 || q.x >= size.x || q.y >= size.y) { continue; }
      if (abs(along_at(q * sc) - a) <= 0.05 * a + 0.1) {
        sum += textureLoad(post_a, q, 0).r;
        n += 1.0;
      }
    }
  }
  return vec4<f32>(sum / n);
}

const WT = array<f32, 4>(0.125, 0.375, 0.375, 0.125);

fn bright(c: vec3<f32>) -> vec3<f32> {
  let l = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
  return c * (max(l - 1.0, 0.0) / max(l, 1e-4));
}

fn down(fc: vec4<f32>, first: bool) -> vec4<f32> {
  let xy = vec2<i32>(fc.xy);
  let size = vec2<i32>(textureDimensions(post_a));
  var c = vec3<f32>(0.0);
  for (var j = 0; j < 4; j++) {
    let yy = min(max(2 * xy.y + j - 1, 0), size.y - 1);
    for (var i = 0; i < 4; i++) {
      let xx = min(max(2 * xy.x + i - 1, 0), size.x - 1);
      var s = textureLoad(post_a, vec2<i32>(xx, yy), 0).rgb;
      if (first) { s = bright(s); }
      c += s * (WT[i] * WT[j]);
    }
  }
  return vec4<f32>(c, 1.0);
}
@fragment fn fs_down_first(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> { return down(fc, true); }
@fragment fn fs_down(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> { return down(fc, false); }

// Twice the size: between the two nearest source pixels each way, weighted 3 to 1.
fn up_from(src_size: vec2<i32>, xy: vec2<i32>) -> vec3<f32> {
  let m = xy / 2;
  var x0 = max(m.x - 1, 0); var x1 = m.x; var fx = 0.75;
  if (xy.x % 2 == 1) { x0 = m.x; x1 = m.x + 1; fx = 0.25; }
  var y0 = max(m.y - 1, 0); var y1 = m.y; var fy = 0.75;
  if (xy.y % 2 == 1) { y0 = m.y; y1 = m.y + 1; fy = 0.25; }
  x0 = min(x0, src_size.x - 1); x1 = min(x1, src_size.x - 1);
  y0 = min(y0, src_size.y - 1); y1 = min(y1, src_size.y - 1);
  let top = textureLoad(post_b, vec2<i32>(x0, y0), 0).rgb * (1.0 - fx) + textureLoad(post_b, vec2<i32>(x1, y0), 0).rgb * fx;
  let bot = textureLoad(post_b, vec2<i32>(x0, y1), 0).rgb * (1.0 - fx) + textureLoad(post_b, vec2<i32>(x1, y1), 0).rgb * fx;
  return top * (1.0 - fy) + bot * fy;
}
// post_a: this level's halving; post_b: the sum from the levels below.
@fragment fn fs_up(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
  let xy = vec2<i32>(fc.xy);
  return vec4<f32>(textureLoad(post_a, xy, 0).rgb + up_from(vec2<i32>(textureDimensions(post_b)), xy), 1.0);
}

fn encode2(x: vec3<f32>) -> vec3<f32> {
  let i = vec3<f32>(
    0.59719 * x.r + 0.35458 * x.g + 0.04823 * x.b,
    0.07600 * x.r + 0.90834 * x.g + 0.01566 * x.b,
    0.02840 * x.r + 0.13383 * x.g + 0.83777 * x.b);
  let v = max(i, vec3<f32>(0.0));
  let m = (v * (v + 0.0245786) - 0.000090537) / (v * (0.983729 * v + 0.4329510) + 0.238081);
  let o = vec3<f32>(
    1.60475 * m.r - 0.53108 * m.g - 0.07367 * m.b,
    -0.10208 * m.r + 1.10813 * m.g - 0.00605 * m.b,
    -0.00327 * m.r - 0.07276 * m.g + 1.07602 * m.b);
  let t = clamp(o, vec3<f32>(0.0), vec3<f32>(1.0));
  let s1 = sqrt(t);
  let s2 = sqrt(s1);
  let s3 = sqrt(s2);
  return clamp(0.5851224 * s1 + 0.7831403 * s2 - 0.3682627 * s3, vec3<f32>(0.0), vec3<f32>(1.0));
}

// The picture: post_a is the frame's light, post_b the glow's sum at half size.
@fragment fn fs_final(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
  let xy = vec2<i32>(fc.xy);
  var x = textureLoad(post_a, xy, 0).rgb;
  if ((g.grid_n.w & 2048u) != 0u && g.look.z > 0.0) {
    x += up_from(vec2<i32>(textureDimensions(post_b)), xy) * (g.look.z / 5.0);
  }
  if ((g.grid_n.w & CURVE2) != 0u) { return vec4<f32>(encode2(x), 1.0); }
  return vec4<f32>(encode(x), 1.0);
}

// ---------------------------------------------------------------------------------------------
// Level 4 (piece E10), part `leaves`: a leaf card is cut out where the nearest texel of the leaf
// layer, at the level the pixel's distance asks for, has alpha under a half (`refcpu::Cut`).
const LEAF: i32 = 21;
const CARD: f32 = 1.4;

fn cut_level(texels: f32) -> i32 {
  let levels = i32(textureNumLevels(tex));
  return min(i32(max(floor(log2x(max(texels, 1.0))), 0.0)), levels - 1);
}
fn cut_keeps(uv: vec2<f32>, level: i32) -> bool {
  let dim = max(i32(g.look2.z) >> u32(level), 1);
  let xy = min(vec2<i32>(floor((uv - floor(uv)) * f32(dim))), vec2<i32>(dim - 1));
  return textureLoad(tex, xy, LEAF, level).a >= 0.5;
}
fn cut(i: VOut) -> bool {
  if (i32(materials[i.mat].tex_glow.x) != LEAF) { return false; }
  let along = dot(i.pos - g.eye.xyz, g.fwd.xyz);
  let px = 2.0 * g.eye.w / g.up.w;
  return !cut_keeps(i.uv, cut_level(along * px * g.look2.z / CARD));
}

@fragment fn fs_hdr_cut(i: VOut) -> FOut {
  var o: FOut;
  o.color = with_k(exposed(look2(i)));
  o.id = i.owner;
  if (cut(i)) { discard; }
  return o;
}
@fragment fn fs_hdr_color_cut(i: VOut) -> @location(0) vec4<f32> {
  let c = with_k(exposed(look2(i)));
  if (cut(i)) { discard; }
  return c;
}

// Level 4, part `reflect`: the reflection pass (`look2::ssr` and the CPU reference's pass).
// post_a: the frame's exposed light with each pixel's reflectance in alpha; post_b: the prepass's
// normals; post_depth: the prepass's depth.
fn ssr_probe(p: vec3<f32>, r: vec3<f32>, t: f32) -> vec4<f32> {
  // x: the pixel's index (-1 off the frame), y: the point's distance along the view, z: how near
  // the frame's edge, w: the frame's distance at that pixel.
  let w = g.right.w;
  let h = g.up.w;
  let tx = g.eye.w * g.fwd.w;
  let ty = g.eye.w;
  let q = p + r * t;
  let d = q - g.eye.xyz;
  let a = dot(d, g.fwd.xyz);
  if (a <= g.look.w) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
  let sx = dot(d, g.right.xyz) / (a * tx);
  let sy = dot(d, g.up.xyz) / (a * ty);
  let px = floor((sx * 0.5 + 0.5) * w);
  let py = floor((0.5 - sy * 0.5) * h);
  if (px < 0.0 || py < 0.0 || px >= w || py >= h) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
  return vec4<f32>(py * w + px, a, max(abs(sx), abs(sy)), along_at(vec2<i32>(i32(px), i32(py))));
}
fn ssr_behind(a: f32, scene: f32, t: f32) -> bool {
  return scene > 0.0 && a > scene + 0.02 && a - scene < max(t * 0.08, 0.4);
}
@fragment fn fs_ssr(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
  let xy = vec2<i32>(fc.xy);
  let base = textureLoad(post_a, xy, 0);
  let k = base.a;
  if (k <= 0.0) { return vec4<f32>(base.rgb, 1.0); }
  let al = along_at(xy);
  if (al <= 0.0) { return vec4<f32>(base.rgb, 1.0); }
  let w = g.right.w;
  let h = g.up.w;
  let nx = fc.x / w * 2.0 - 1.0;
  let ny = 1.0 - fc.y / h * 2.0;
  let ray = g.fwd.xyz + g.right.xyz * (nx * g.eye.w * g.fwd.w) + g.up.xyz * (ny * g.eye.w);
  let p = g.eye.xyz + ray * al;
  let n = decoded(textureLoad(post_b, xy, 0).xyz);
  let to_eye = g.eye.xyz - p;
  let dist = sqrt(dot(to_eye, to_eye));
  let v = to_eye / dist;
  let nv = dot(n, v);
  let r = n * (2.0 * nv) - v;
  var ex = 1.0;
  if ((g.grid_n.w & CURVE2) != 0u) { ex = g.look.x; }
  var refl = reflected(r, 2.0 * g.eye.w / g.up.w) * ex;
  var prev = 0.0;
  var t = 0.25;
  for (var s = 0; s < 40; s++) {
    let pr = ssr_probe(p, r, t);
    if (pr.x < 0.0) { break; }
    if (ssr_behind(pr.y, pr.w, t)) {
      var lo = prev;
      var hi = t;
      for (var b = 0; b < 4; b++) {
        let mid = (lo + hi) * 0.5;
        let pm = ssr_probe(p, r, mid);
        if (pm.x >= 0.0 && ssr_behind(pm.y, pm.w, mid)) { hi = mid; } else { lo = mid; }
      }
      let ph = ssr_probe(p, r, hi);
      if (ph.x >= 0.0) {
        let i = u32(ph.x);
        let hit = textureLoad(post_a, vec2<i32>(i32(i % u32(w)), i32(i / u32(w))), 0).rgb;
        refl = refl + (hit - refl) * (1.0 - smooth01(0.85, 1.0, ph.z));
      }
      break;
    }
    prev = t;
    t = t * 1.15 + 0.05;
  }
  if ((g.grid_n.w & FOG) != 0u) {
    let fo = dist * g.sun.w;
    let keep = 1.0 / (1.0 + fo * fo * 3.0);
    let hz = haze_colour(v) * ex;
    refl = hz + (refl - hz) * keep;
  }
  return vec4<f32>(base.rgb * (1.0 - k) + refl * k, 1.0);
}
@fragment fn fs_pre_cut(i: VOut) -> @location(0) vec4<f32> {
  if (cut(i)) { discard; }
  return vec4<f32>(normalize(i.n), 1.0);
}

struct SOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) @interpolate(flat) mat: u32,
};
@vertex fn vs_shadow0c(i: VIn) -> SOut {
  var o: SOut;
  o.clip = g.casc0 * vec4<f32>(world(i), 1.0);
  o.uv = i.uv;
  o.mat = i.mat;
  return o;
}
@vertex fn vs_shadow1c(i: VIn) -> SOut {
  var o: SOut;
  o.clip = g.casc1 * vec4<f32>(world(i), 1.0);
  o.uv = i.uv;
  o.mat = i.mat;
  return o;
}
fn shadow_cut(i: SOut, radius: f32) -> bool {
  if (i32(materials[i.mat].tex_glow.x) != LEAF) { return false; }
  let texel = 2.0 * radius / f32(g.grid_n.z);
  return !cut_keeps(i.uv, cut_level(texel * g.look2.z / CARD));
}
@fragment fn fs_shadow0c(i: SOut) { if (shadow_cut(i, g.casc.x)) { discard; } }
@fragment fn fs_shadow1c(i: SOut) { if (shadow_cut(i, g.casc.y)) { discard; } }
