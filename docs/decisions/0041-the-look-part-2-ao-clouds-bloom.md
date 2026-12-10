# ADR 0041: The look, part 2 — corner shadow, clouds, bloom, and tone curve

**Status:** accepted, built (piece N4)

## Context

[ADR 0037](0037-the-look-and-its-tolerance.md) brought the open world's first look stage into the engine:
sixteen procedural textures, sun shadows, sky and fog, lamp pools, glass sky reflection, and Hill's ACES curve.
On real streets and districts ([ADR 0039](0039-districts-from-text-and-streaming.md),
[ADR 0040](0040-traffic-and-people-on-the-road-network.md)) three visual cues from the E9 realism study remained:

- **Corner shadow (AO):** where facades meet pavements, poles stand on kerbs, and cars sit over asphalt, ambient
  light without occlusion looks slightly detached.
- **Procedural clouds:** a sky deck and matching reflection on upward-facing glass and water so the sky is not a
  flat gradient.
- **Bloom:** a soft glow halo around bright sources at dusk and night (street lamps, crossing signals, headlights,
  taillights, and lit shopfronts) that pushes linear luminance past `1.0`.
- **Tone curve switch:** ACES as default, with Reinhard (`x / (1 + x)`) selectable for comparison and calibration.

Each part must be switchable from scene data, built first in the CPU reference renderer (`rwgpuengine_render::look`),
mirrored formula-for-formula in `players/rwgpuengine_gpu`, held to the open-world tolerance (`look_*` rows in
`budgets.toml`), and stay inside the 4.0 ms 1920 × 1080 frame budget and 400 MB GPU memory budget.

## Decision

1. **Four optional `[look]` keys** in `rwgpuengine_data::schema::LOOK` (defaults keep every earlier picture
   bit-for-bit identical):
   - `ao = false` — half-size corner shadow (12-sample rotated hemisphere SSAO + 4 × 4 depth-aware bilateral blur,
     radius `0.6 × (1 + 0.02 a)` m, depth bias `0.03 + 0.002 a` m, modulated onto ambient light and 50 % onto night
     lamp light).
   - `clouds = 0.0` (`0..=1`) — procedural FBM cloud deck at 1,500 m altitude over a 6,000 m span (layer 16 of the
     512 × 512 mipmapped texture array, deterministic integer hash pinned to `898cd7702450ebe9`), drawn in direct
     sky and upward reflections with shared pixel-angle mip selection (`look::px_angle`).
   - `bloom = 0.0` (`0..=2`) — 5-level glow pyramid (`1-3-3-1` downsample over pixels with luminance > `1.0`,
     3:1 bilinear upsample, added at `bloom / 5` before tone mapping).
   - `curve = "aces"` (`"aces"` | `"reinhard"`) — Hill's ACES with the hour's exposure, or simple Reinhard
     `x / (1 + x)` at exposure `1.0`.

2. **Reference first, quantized at target boundaries.**
   `rwgpuengine_render::look::paint` computes `ssao_half` and `apply_bloom` in the same order and with the same
   exact float operations as `look.wgsl`. Both raw AO and blurred AO quantize through `q8` (`floor(x * 255 + 0.5) / 255`)
   to match the GPU's `R8Unorm` targets. When `ao == false` and `bloom == 0.0`, no extra buffers or passes run.

3. **Core WebGPU 1.0 passes in `players/rwgpuengine_gpu`.**
   - `look.rs` uploads all 17 layers (`0..tex::ALL_COUNT`: 16 surface textures + cloud deck) and adds Group 2
     post-process pipelines (`fs_along` → `R32Float`, `fs_ao` → half-size `R8Unorm`, `fs_ao_blur` → half-size
     `R8Unorm`, `fs_look_hdr` → `Rgba16Float`, `fs_down_first` / `fs_down` / `fs_up` → 5-level `Rgba16Float`
     pyramid, `fs_final` → `Rgba8Unorm`).
   - All target formats (`R32Float`, `R8Unorm`, `Rgba16Float`) are core WebGPU 1.0 with zero extra device features.
   - `Target::look` allocates `AoTargets` and `BloomTargets` only when active and drops them when turned off.
   - Fast path: when `bloom == 0.0`, `fs_look` renders directly to `Rgba8Unorm` in one pass as before.

## Measurements

### 1920 × 1080 per-part GPU cost (`examples/district`, 6 × 5 blocks with live traffic, Apple M5 Pro Metal)

| variant | noon (14 h) | dusk (18.5 h) | night (22 h) | GPU memory | passes |
|---|---:|---:|---:|---:|---:|
| baseline (`curve = "aces"`) | 2.151 ms | 2.150 ms | 2.135 ms | 142.17 MB | 3 |
| `+ ao = true` | 2.747 ms (+0.60 ms) | 2.884 ms (+0.73 ms) | 2.856 ms (+0.72 ms) | 151.07 MB (+8.90 MB) | 6 |
| `+ clouds = 0.55` | 2.025 ms (~0 ms) | 2.179 ms (+0.03 ms) | 2.148 ms (+0.01 ms) | 142.17 MB (+0 MB) | 3 |
| `+ bloom = 0.28` | 2.397 ms (+0.25 ms) | 2.523 ms (+0.37 ms) | 2.515 ms (+0.38 ms) | 168.51 MB (+26.34 MB) | 13 |
| `curve = "reinhard"` | 2.008 ms (~0 ms) | 2.134 ms (~0 ms) | 2.119 ms (~0 ms) | 142.17 MB (+0 MB) | 3 |
| **all N4 (`ao + clouds + bloom + aces`)** | **3.113 ms** | **3.235 ms** | **3.225 ms** | **177.41 MB** | **16** |

All-on worst 1080p frame time is **3.235 ms** (budget: 4.000 ms) and peak GPU memory is **177.41 MB** (budget:
400 MB).

### CPU reference vs GPU parity (`cargo xtask gpu`)

Across 31 new `look2` scenes (street perspective & iso per-part and all-on, full-screen cloud-reflecting glass
mirror, and 6 × 5 district noon/dusk/night with live traffic):
- Structure: **0 pixels apart** (limit: 64)
- Pixels > 8 levels apart: **at most 2 per million, 0 off an edge** (limit: 1,000) — **0 more than 8 apart, max
  diff 1 level** on all district and cloud-mirror scenes
- Mean channel difference: **at most 0.085 levels** (limit: 0.500)

## Consequences

- Every earlier reference image (`examples/street`, `examples/district/tests/{roof,streets}.toml`), state hash,
  and grid-builder wasm size is unchanged.
- `examples/district/tests/look_part2.toml` pins noon (14:00), dusk (18:30) and night (22:00) pictures with all
  part-2 features enabled.
- `rwgpuengine_render::look` stays behind the `look` feature, so the grid-builder web module carries zero bytes
  of look part 2.

## When to revisit

- If N5 (wet streets + SSR reflections) pushes 1080p frame time close to 4.0 ms on this adapter, consider sharing
  `ao.along` with the SSR raymarch and evaluating half-size reflections.
- If a future camera mode adds adjustable pitch above the horizon, direct sky pixels will immediately show the
  same cloud deck that upward-facing glass and wet surfaces reflect today.
