# ADR 0037: The look, in the engine, and the tolerance it is held to

- Status: accepted; first part built, 2026-12-07 (piece E7.3 of the [plan](../roadmap.md)). The corner
  shadow, the clouds and the glow (E9's) and the reflections from the frame with the wet night (E10's)
  are the parts that follow, each in a pull request of its own.
- Decided by: the owner for the look (Q29: the open-world study's level 4, without leaves and wear), the
  tolerance (Q21, option O2: the CPU reference draws everything; the GPU's structure and look held by a
  tolerance the template declares) and the budgets (Q30); this ADR for how, measured where it could be.
  Every existing playtest's state hash and reference image is unchanged, and no limit of the grid builder
  moved.
- Builds on: [ADR 0005](0005-determinism-model.md) (exact arithmetic),
  [ADR 0020](0020-render-list-camera-and-cpu-reference-renderer.md) (the render list and the reference),
  [ADR 0021](0021-wgpu-renderer-held-to-the-reference.md) (the GPU held to the reference),
  [ADR 0029](0029-shapes-as-text-and-quarter-turns.md) and [ADR 0036](0036-models-as-text-extended.md)
  (models baked by the reference's code), [ADR 0033](0033-templates-and-their-budgets.md) (templates and
  their budgets), [ADR 0035](0035-free-places-off-the-grid.md) (free places).
- Changes: AGENTS.md's rule "never fix a mismatch by adding a tolerance" now has one exception, the look of
  a template that declares a tolerance (section 5). The grid builder keeps its rule.

## Context

The open-world study (E8 to E10, [its reports](../proposals/open-world/realism.md)) drew a street at five
levels of realism. The owner chose level 4 (Q29): textures made by rule, a sun with shadows, a sky, lamps
at night and fog; E9's dark night lit by lamps and windows, a shadow in corners at half size, glass that
shows the sky, clouds, a glow and the ACES curve with an exposure for each time of day; E10's reflections
from the frame with a wet night, its light, and its smaller targets. The study's look was written twice
(a CPU reference and a wgpu frame); the engine had neither, and its GPU was held to the reference with no
tolerance, which a look of floats cannot meet on every adapter.

## Decision

### 1. The open-world template

`templates/open-world` ([its file](../../templates/open-world/template.toml)): a town in metres (a cell is
a metre, so a model's sizes are metres), seen in perspective. Its starter is one block at five in the
afternoon: two buildings, three street lamps, a walker who stands free; the day turns to night an hour
every ten seconds, and the road keeps room for a car (E7.4). Its reference game is
[`examples/street`](../../examples/street) until the district (E7.5): the model catalog's house, lamps,
trees, people and car with textures, its day an hour a second, so that one playtest pins noon, dusk and
night as pictures of the reference. `[project] template` says which template a project is made from (the
grid builder when not written).

### 2. The look's data

| where | key | |
|---|---|---|
| a scene | `[look]` with `hour` (0 to 24, default 13) and `minutes_per_second` (default 0) | only in an open world (E0105 elsewhere, at the table, from `check` and when a session loads the scene) |
| a shape | `texture` (one of the sixteen of `schema::TEXTURES`), `glow` (0 to 50) | kept in `ShapeMore`; hashed only when set |
| a terrain, a plain ground | `texture` | a looked ground has no checkerboard |

**A lamp is a shape that glows.** At night it lights what is within 1.2 m a step of glow, from the middle
of its box, with 0.4 of strength a step: the study's lamp, glass of glow 14, had a `[light]` of 17 m and
5.5; this rule gives 16.8 m and 5.6 with no key more. Glass (`glass = true`, ADR 0036) is smooth and shows
the sky.

Nothing changes for a project that writes none of them: the definitions print the new fields only when
set, so every loader pin of before holds but three, whose hint lists two keys more.

### 3. The look in the reference

The look is a stage after the structure, behind the render crate's feature `look`:

- `project` keeps, for a list with a look, every face it draws: its plane, its color before light, its
  texture, glow and glass. The rasterizer records which face shows at each pixel, as it records the owner.
  So the structure, the owners, the frame report and picking are the same with the look as without it.
- The look's pass finds the point of the pixel's face's plane that the pixel sees (Cramer's rule on the
  projector's rows, in double precision), its texture coordinates (a wall's run level and down it, so
  windows stand upright), and how many texels the pixel covers (the same plane one pixel across and down).
- The **textures** are the study's sixteen, 512 × 512 with every level, made from whole numbers by the
  same rules (compared with the study's code texel by texel: all 4,194,304 the same), sampled
  trilinearly by an owned logarithm.
- **The hour's light**: the study's level-2 day, dusk and dark night, blended by the sun's height, the
  sun's path from the owned sine and cosine, each with its exposure, lamp gain and window glow.
- **The sun's shadows**: a 2048 × 2048 depth map over what casts a shadow (every face of every opaque box
  and model, `look::casters`), drawn by the frame's own rasterizer rule; nine taps.
- **Lamps**: pools of light, the square of the distance in a window that ends at the lamp's reach, mostly
  downward; a grid of 8 m squares, at most 12 lamps a square, so a pixel's work is bounded.
- A sky with the sun's halo, glass and lit windows that show it, the light of the sunlit ground, fog
  toward the sun's haze, and Hill's fit of the ACES curve.

Only `+ - * /`, `sqrt` and comparisons are used (and the owned sine and cosine for the sun), so every
machine computes the same bytes.

### 4. The look on the GPU

The wgpu renderer draws it in the same two stages. Its first pass is the structure pass of before, the same
rules and depths, writing beside each pixel's color its face's plane (`Rgba32Float`) and material
(`Rg32Uint`: color before light, texture, glass, glow in thousandths): 28 bytes a pixel, under WebGPU's 32.
The sun's map is drawn from the boxes and models already on the GPU, by the rows the reference's
`ShadowMap::rows` makes over the same casters. The look's pass, one triangle over the frame
(`look.wgsl`), is the reference's formulas written again in the same order: the same plane solved in
single precision, the reference's own texture bytes sampled by hand (`textureLoad`, the same trilinear
rule and logarithm), the same lamps and grid (`look::lamps`, `LampGrid`, shared). See-through things and
the 2D layer follow in passes of their own. Every draw is without indices (section 8).

### 5. The tolerance (Q21, O2)

A scene with a look is held twice by `cargo xtask gpu`:

- **its structure**: the same list drawn without the look, by the edge rule, with the template's
  `look_structure_pixels_apart` (64) instead of the grid builder's 24;
- **its look**: at most `look_far_ppm` (1,000) pixels a million more than 8 levels apart in any channel,
  and of them as many off an edge between faces of the reference (99.9 % within 8 levels; at most 0.1 %
  more than 8 off an edge); the mean of each pixel's largest difference under half a level
  (`look_mean_milli` 499).

The numbers are rows of `[template.open-world.players]`; the native player's last frame and the web
player's frames of a looked playtest are held by the same look rule. The grid builder keeps its rule: 24
pixels, all on an edge, no tolerance. The CPU reference stays the source of truth: `rwgpu shot`, every
`[[shot]]` and every reference picture are its; a GPU picture is never a reference.

### 6. A web module per template

The grid builder's CPU module carries neither the look nor the physics (ADR 0038): the features are off in
its build. The open world's is the same crate with `--features open-world` (the render crate's `look`
and the sim's `physics`), built into a target folder of its own and placed next to `rwgpu` as
`rwgpuengine_web_open_world.wasm`; `serve` and `export web` take the module of the project's template. A
game with code takes its template's through the facade crate's feature `open-world` (`examples/car_yard`
does). Features, not second crates: one crate, one test suite, and the code is in the build or not.

So that no project plays one way natively and another in its module, **bodies are the open-world
template's**, as the look is: a `body` in a project of another template is E0105, at the entity
(`rwgpuengine_data::in_template`), and a program built without the open world's parts refuses an open
world (E0009, naming the module that plays it). `examples/car_yard` is an open-world project: its scene
has no `[look]`, so its playtests keep their states and its pictures. The WebGPU player is one for both
templates and carries both; its download did not move enough to need two.

### 7. Budgets

Measured on an Apple M5 Pro, 2026-12-07:

| row | limit | measured |
|---|---|---|
| open world: `web.wasm_bytes` (the look and the physics; car_yard's own 752,293) | 1,000,000 | 815,342 |
| grid builder: `web.wasm_bytes` (neither) | 800,000 | 779,224 (783,446 on main with the physics: 4,222 less) |
| open world: `time.look_frame_ms`, the reference's frame at 1920 × 1080 (Q30: 1,000) | 1,000 | 63 to 69 |
| open world: `players.look_gpu_frame_us`, at 1920 × 1080 (Q30: 4 ms) | 4,000 | 730 (noon), 746 (night) |
| open world: `players.look_gpu_memory_bytes` (Q30: 400 MB) | 400,000,000 | 116,047,312 |
| both: `players.web_download_bytes` (open world, Q30: 2,000,000) | 1,500,000 / 2,000,000 | 973,626 |
| open world: the tolerance, on Metal | 64 / 1,000 / 499 | 2 / 4 / 1 |
| engine: `cli.binary_bytes` (`rwgpu`, macOS arm64 / x86_64) | 3,000,000 | 2,079,120 / 2,259,672 (`lto = true`, CLI `opt-level = "z"`) |
| engine: `repo.file_bytes` | 150,000 → 400,000 | the street's pictures, 273,739 to 381,969 |

The street stands in for the district (E7.5), whose frames the owner's numbers are for. Not measured yet:
the GPU's frame in a browser (6 ms; the browser check plays the pictures and does not time them) and the
wet night (5 ms, with E10's part). No crate was added to the agent's half.

**The release build (`rwgpu` under 3,000,000 bytes on all three systems).** With the look's reference code,
`rwgpu` reached 3,015,680 bytes on Windows (2,487,104 on arm64 macOS, 2,665,792 on x86_64 macOS) with one
codegen unit and no LTO. Measured on an Apple M5 Pro (2026-12-09):

| release profile | arm64 macOS | x86_64 macOS | clean release build | timed rows |
|---|---|---|---|---|
| baseline (`codegen-units = 1`) | 2,487,104 | 2,665,792 | 5.55 s | baseline |
| `lto = "thin"` | 2,477,520 | 2,680,928 | 6.79 s | equal or faster |
| `lto = true` | 2,226,464 | 2,435,520 | 12.93 s | equal or faster |
| `rwgpuengine_cli` `opt-level = "s"` (`strip = true`) | 2,532,048 | 2,689,784 | 5.57 s | equal |
| `rwgpuengine_cli` `opt-level = "z"` (`strip = true`) | 2,491,648 | 2,677,496 | 5.57 s | equal |
| `cli`, `data`, `runtime` `opt-level = "z"` | 2,383,904 | 2,585,384 | 5.02 s | `load_check_ms` 80 → 128, `river_town_check_us` 2,402 → 3,227 |
| `lto = "thin"` + `rwgpuengine_cli` `opt-level = "z"` | 2,367,856 | 2,546,472 | 6.23 s | equal or faster |
| **`lto = true` + `rwgpuengine_cli` `opt-level = "z"` (`strip = true`)** | **2,079,120** | **2,259,672** | **11.42 s** | **every row equal or faster** |

`Cargo.toml` takes the last row: fat LTO in `[profile.release]` and `opt-level = "z"` (with `strip = true`
repeated, since a package override on the binary's own package otherwise reverts `strip` to `debuginfo`) on
`rwgpuengine_cli` alone. It trims 408 KB on arm64 and 406 KB on x86_64, leaves `web.wasm_bytes` unchanged
(779,224 and 815,342), and keeps every hot crate at `opt-level = 3`.

**The repository's file limit** goes from 150,000 to 400,000 bytes: the look's textures are fine noise
that does not compress, and the street's pictures at 960 × 540 are 273,739 to 381,969 bytes (RGB and the
best compression would save 12 %; at 640 × 360 they are still 254,026). Build output still does not fit:
the web module is about 770,000 bytes and `rwgpu` about 2,080,000.

### 8. The macOS runner's fault

The study's frame was wrong on GitHub's macOS runner (an Apple Paravirtual device): its big meshes had
triangles joining the wrong corners, while the road, the ground and the lamps were right, and the
engine's renderer was right on the same runner. The study drew its meshes with `draw_indexed` from one
shared vertex buffer, each mesh at a base vertex; the engine draws without indices. The gate now prints,
for its adapter, which kinds of draw it draws right (`gpu_check`'s draw probe). **The cause, as the
runner answered (this pull request's gpu job, 2026-12-06):**

| adapter | plain draw | indices past 65,535 | a base vertex | a first instance |
|---|---|---|---|---|
| Apple M5 Pro (Metal) | right | right | right | right |
| Apple Paravirtual device (the macOS runner) | right | right | **ignored**: the draw took corners 0 to 2, not 70,000 to 70,002 | right |
| WARP (Windows runner) | right | right | right | right |
| lavapipe (Linux runner) | right | right | right | right |

So every mesh of the study after the first was drawn with the first mesh's corners. **The workaround is
the engine's way: the look draws without indices and without a base vertex**, as every draw of the
renderer always has, and the gate holds it on that runner: the look's 38 scenes there are within the
tolerance (structure at most 2 pixels apart, at most 4 a million more than 8 levels apart). A renderer
that wants indices again (a large district, E7.5) must not use a base vertex there, or must hold the probe
green first.

## Consequences

- An open world is checked, tested and pinned as pictures by the CPU reference; the GPU draws the same
  look within a declared tolerance. On Metal it is within one level everywhere but where the structure
  differs.
- Each frame with a look recomputes the sun's map and the lamps' grid on the CPU for both renderers; at
  the street's size that is part of the 66 ms.
- A wall's texture runs along its face: a model at an angle keeps its windows upright, a nearly level face
  takes x and y.

## Revisit when

- E9's corner shadow, clouds and glow, and E10's reflections, wet night and smaller targets land (their
  pull requests extend sections 3, 4 and 7).
- The district (E7.5) exists: its frames replace the street's in the budget rows.
- An adapter is outside the tolerance: the gate names the pixels; the reference does not move.
