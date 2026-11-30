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
};
struct Material { color_rough: vec4<f32>, tex_glow: vec4<f32> };
struct Lamp { pos_radius: vec4<f32>, color: vec4<f32> };

@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var<storage, read> materials: array<Material>;
@group(1) @binding(1) var<storage, read> lamps: array<Lamp>;
@group(1) @binding(2) var<storage, read> cells: array<vec2<u32>>;
@group(1) @binding(3) var<storage, read> lamp_index: array<u32>;
@group(1) @binding(4) var tex: texture_2d_array<f32>;
@group(1) @binding(5) var samp: sampler;
@group(1) @binding(6) var shadow_tex: texture_depth_2d_array;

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
};
struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) pos: vec3<f32>,
  @location(1) n: vec3<f32>,
  @location(2) uv: vec2<f32>,
  @location(3) @interpolate(flat) mat: u32,
  @location(4) @interpolate(flat) owner: u32,
};

fn world(i: VIn) -> vec3<f32> {
  let p = vec4<f32>(i.p, 1.0);
  return vec3<f32>(dot(i.r0, p), dot(i.r1, p), dot(i.r2, p));
}

@vertex fn vs(i: VIn) -> VOut {
  var o: VOut;
  let wp = world(i);
  o.clip = g.view_proj * vec4<f32>(wp, 1.0);
  o.pos = wp;
  o.n = vec3<f32>(dot(i.r0.xyz, i.n), dot(i.r1.xyz, i.n), dot(i.r2.xyz, i.n));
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
