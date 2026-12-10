# ADR 0042: The look, part 3 — screen-space reflections, wet night, fill light, and compact targets

**Status:** accepted, built (piece N5)

## Context

After [ADR 0037](0037-the-look-and-its-tolerance.md) and [ADR 0041](0041-the-look-part-2-ao-clouds-bloom.md),
the remaining lighting items from the E10 study (`realism-beyond-3.md`) for an open-world night after rain are:

- **Screen-space reflections (`reflect`):** glass and wet streets reflecting the actual lit buildings, awnings,
  cars, signals and street lamps from the frame itself (not only the sky gradient), falling back to sky+clouds
  where a reflected ray misses or leaves the frame.
- **Wet streets and puddles (`wet`):** ground-level surfaces darkened and turned glossy with procedural puddles
  (`puddles(x, y)` over 2.5 m cells from deterministic whole-number hashes) and crisp lamp specular highlights in
  the puddles at night.
- **Shadow-filling light (`light`):** making ground bounce, sky boost in sun shadow, and sun-ward haze tint
  explicitly switchable (default `true` so ADR 0037/0041 scenes stay bit-identical).
- **Compact GPU targets (`memory`):** keeping GPU memory well below 400 MB by holding zero relief texture layers,
  storing AO raw/blur in 8-bit `R8Unorm`, sharing `along` (`R32Float`) between AO and SSR, allocating SSR/HDR
  targets lazily only when active, and writing directly to `Rgba8Unorm` when `reflect = true` without bloom.
- **Q33 leaves measurement (measure, do not take):** measuring leaves as alpha-cut cards only in the near band
  (`< 90 m`) with solid crowns further away in the E10 spikes against E10's `+0.65 ms` cost, reporting to the
  owner without taking leaves into the engine.

## Decision

1. **Three optional `[look]` keys** in `rwgpuengine_data::schema::LOOK` (defaults keep every earlier picture
   bit-for-bit identical):
   - `wet = 0.0` (`0..=1`) — wet ground (`n.z > 0.9 && pos_m.z < 0.4`), darkening albedo by `1 - 0.5 * wet`,
     smoothing roughness by `puddles(x_m, y_m)`, adding wet reflectivity `k_wet = wet * (0.06 + 0.46 * pud) * (0.25 + 0.75 * fr)`,
     and cone-weighted night lamp specular `s^128 * (1.5 + 4.5 * pud) * wet * w * (0.12 + 0.88 * cone^2) * night * lamp_gain * 0.35 / (d^2 + 6)`
     (tuned for the 30-degree perspective camera so lamps and low car headlights gleam in puddles without
     saturating bloom).
   - `reflect = false` — screen-space reflections (40 growing steps `t = 0.25`, `t = t * 1.15 + 0.05` + 4 binary
     halvings through the shared `along` view-distance buffer, faded near frame edges `0.85..1.0`, falling back to
     `reflected(r)` with clouds, then distance fog).
   - `light = true` — shadow-filling light (ground bounce, extra sky in sun shadow, and sun-ward haze tint).

2. **Full-resolution SSR as default; half-resolution SSR also implemented and benchmarked.**
   Because `fs_ssr` skips non-reflective pixels (`kr <= 0`) immediately in a single pass, full-resolution wet-night
   SSR at 1920 × 1080 on Apple M5 Pro runs in **3.303 ms** (well under both the 5.0 ms wet-night budget and the
   4.0 ms dry-night budget!) and is slightly faster and 4 MB smaller than half-resolution SSR (`3.326 ms`, because
   half-res requires an extra compose pass and half-res target). Both paths are verified CPU-vs-GPU within 1 level
   and reported to the owner.

3. **Shared `along` and direct-to-RGBA8 SSR path (`memory`).**
   - `LookTarget::along` (`R32Float`) is built once and shared when both `ao` and `reflect` are enabled.
   - `ao.raw` and `ao.blur` stay 8-bit `R8Unorm` (matched by `q8` in the CPU reference).
   - When `reflect = true` and `bloom = 0`, `fs_ssr_final` tone-maps directly into `color_view` (`Rgba8Unorm`),
     saving 16.6 MB (`hdr_b`) and one full-screen pass.
   - No relief texture array is held (`tex::ALL_COUNT = 17` procedural layers only).

## Measurements

### 1920 × 1080 N5 GPU benchmark (`examples/district`, 6 × 5 blocks with live traffic, Apple M5 Pro Metal)

| variant | frame ms | GPU memory | passes |
|---|---:|---:|---:|
| noon: baseline (`light = true`) | 2.018 ms | 142.17 MB | 3 |
| noon: `light = false` | 2.017 ms | 142.17 MB | 3 |
| night: dry N4 (`ao + clouds + bloom`) | 3.223 ms | 177.41 MB | 16 |
| night: `wet = 1` (no SSR) | 3.217 ms | 177.41 MB | 16 |
| night: `wet = 1` + SSR full (no bloom) | 2.858 ms | 166.89 MB | 7 |
| **night: `wet = 1` + SSR full + bloom** | **3.303 ms** | **193.23 MB** | **17** |
| night: `wet = 1` + SSR half + bloom | 3.326 ms | 197.19 MB | 18 |
| day: `wet = 1` + SSR full + bloom | 3.198 ms | 193.23 MB | 17 |
| day: `wet = 1` + SSR half + bloom | 3.225 ms | 197.19 MB | 18 |

Full-resolution wet night is **3.303 ms** (budget: 5.000 ms) at **193.23 MB** GPU memory (budget: 400 MB).

### CPU reference vs GPU parity (`cargo xtask gpu`)

Across 14 new `look3` scenes (street perspective & iso wet night full/half, wet day, no-fill-light; district wet
day, wet dusk, wet night full/half/no-bloom, no-fill-light):
- Structure: **0 pixels apart** (limit: 64)
- Pixels > 8 levels apart: **at most 4 per million, 2 off an edge** (limit: 1,000) — **0 more than 8 apart, max
  diff 1 level** on every district wet day/dusk/night scene (both full and half SSR)
- Mean channel difference: **at most 0.119 levels** (limit: 0.500)

### Q33 leaves spike measurement (measured in `docs/proposals/open-world/spikes/`, NOT taken into engine)

1920 × 1080, 1 sample, Apple M5 Pro Metal, `SPIKE_LEVEL=4` (`buildings,distance,skin,reflect,light,memory`):

| variant | street day | street night | roof day | street wet | scene tris (drawn) |
|---|---:|---:|---:|---:|---:|
| baseline (crowns everywhere, no `leaves`) | 3.54 ms | 3.64 ms | 3.17 ms | 4.15 ms | 1,581,442 |
| E10 all-leaves (cards everywhere) | 4.38 ms (+0.84 ms) | 4.52 ms (+0.88 ms) | 3.94 ms (+0.77 ms) | 5.03 ms (+0.88 ms) | 1,478,274 |
| **Q33 near-only (cards `< 90 m`, crowns `>= 90 m`)** | **4.38 ms (+0.84 ms)** | **4.52 ms (+0.88 ms)** | **3.94 ms (+0.77 ms)** | **5.04 ms (+0.89 ms)** | **1,545,666** |

**Finding:** Switching far trees to solid crowns alone saves **0.00 ms** (+0.84 ms vs +0.84 ms) because E10's
spike swaps *every* scene chunk to the `discard` fragment shader (`fs_shadow0c`, `fs_shadow1c`, `fs_pre8_cut`,
`fs_hdr_color_cut`), defeating depth-only shadow passes and early-Z across all 3 million triangles. Getting the
cost down requires splitting alpha-cut leaf cards into their own separate draw pass so opaque buildings, roads,
and far crowns keep depth-only shadow rendering and early-Z. Not taken into the engine; reported to the owner for
Q33.

## Consequences

- `examples/district/tests/wet_night.toml` pins wet dusk (18:30) and wet night (22:00) on Lantern Quarter with
  live traffic.
- Every earlier reference image, state hash, and grid-builder wasm size is unchanged.

## When to revisit

- If a target adapter (e.g., slower mobile/integrated GPU in Chrome) puts full-res wet night over 4–5 ms,
  half-resolution SSR (`reflect_half`) is already implemented and parity-verified as a fallback knob.
- If the owner approves leaves under Q33, implement them as a dedicated alpha-cut draw pass separate from opaque
  chunk meshes so depth-only shadows and early-Z stay intact on buildings and roads.
