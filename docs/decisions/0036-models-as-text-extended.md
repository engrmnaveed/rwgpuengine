# ADR 0036: Models as text, extended

- Status: accepted and built, 2026-12-06 (piece E7.2 of the [plan](../roadmap.md))
- Decided by: the owner for the direction (Q28, art is text and rule with no file; Q29, the look is level
  4's; Q32, the order of work; Q33, level 4 with six parts); the [open-world proposal](../proposals/open-world.md)
  (section 4.3) and the study's asset run A for what to add; this ADR for the rest, measured where it could
  be. No budget limit moved; every existing playtest's state hash and reference image is unchanged, River
  Town's catalog among them (state `7fbfa1ee06b8ff42`, as ADR 0029 pinned it).
- Builds on: [ADR 0003](0003-toml-and-schema-registry.md) (one registry of formats),
  [ADR 0005](0005-determinism-model.md) (exact arithmetic),
  [ADR 0021](0021-wgpu-renderer-held-to-the-reference.md) (the GPU held to the reference),
  [ADR 0028](0028-loader-as-a-pipeline-linear-and-limits-on-sizes.md) (the loader and its oracle),
  [ADR 0029](0029-shapes-as-text-and-quarter-turns.md) (shapes baked once, by the reference's code),
  [ADR 0035](0035-free-places-off-the-grid.md) (a model per heading).

## Context

The open-world study's asset run A had an agent write five models as text (a car, a house, a tree, a
street lamp and a person; [its record](../proposals/open-world/records/assets-a-text.md)). It named three
costs: no way to say "the same again" (45 of the house's 62 shapes were windows written one by one; the
car's second side and the person's second leg written out with shifted numbers), arithmetic instead of
modelling (a prism's outline in fractions of its box, a turned shape written as an unturned box), and no way
to see a limb swung. The proposal's section 4.3 listed what the engine's `[[shape]]` list should add; the
realism study's level 4 (E10) used lofts and a person on a skeleton.

## Decision

### 1. The format

Everything ADR 0029 wrote stays and draws the same pixels. A `[[shape]]` gains:

| key | | |
|---|---|---|
| `kind` | four more | `sphere` (round all over, in its box), `capsule` (upright, round ends as high as it is narrow), `prism` (an `outline` pushed through `depth` along y), `loft` (`sections` along x joined into one solid) |
| `top` | cone | a flat top, as a part of the base (0, the default, is the point ADR 0029 drew) |
| `outline`, `depth` | prism | corners `[x, z]` in cells from `at` (metres where a cell is a metre), either way round, no edge crossing another; its box is where they reach |
| `sections` | loft | `[x, [y, z], [y, z], ...]` from `at`, as many corners in each, each the same way round; with `mirror = "y"`, sections that start and end on the middle of the footprint are halves (the spike's form) and the loft is one solid |
| `angle`, `axis` | any | degrees about `x`, `y` or `z` (the default), through the middle of its box, after `turn`: about z from +x toward +y, about x from +y toward +z, about y from +z toward +x |
| `mirror` | any | `x`, `y` or `xy`: drawn again reflected across the middle of the footprint (`xy` is four copies) |
| `repeat`, `step` | any | that many copies, each `step` from the last |
| `group` | in place of `kind` | places the model's `[[group]]` of that name from `at`, with this table's `repeat`, `step`, `mirror` and `part`; a group may place groups, 4 deep |
| `part` | any | the `[[part]]` it belongs to; a group's placement hands its part to shapes that name none |
| `paint` | any | its color is this place of each copy's palette |
| `glass` | any | its material is glass (model data; drawn as its color until the look, E7.3) |

Beside the list, in a prefab file or on an entity that writes its own list: `[[group]]` (`name`, its
`shape` list), `[[part]]` (`name`, `pivot`, `parent`, `axis`, the default `y`), and `palettes` (lists of
colors, as many in each). An entity says `palette = n`; without it, the copies of a scene take the palettes
in turn, in the order the scene lists them (a spawned copy takes the first).

`rwgpu shot --pose leg_l=30,leg_r=-30` turns those parts of every model that has them, each about its
pivot and its axis, its children with it; the world does not change. A part no model has is E0212.

### 2. Counted out at load

`rwgpuengine_data::shapes` turns a list with its groups, repeats and mirrors into solids, one list for each
palette, when the prefab file or the entity is decoded. A prism's outline and a loft's sections become
fractions of their box, as every other kind's corners are. So the world, the state hash, the frame report
and both renderers see only solids, as before: an entity is still one instance of its model.

A `ShapeDef` keeps ADR 0029's five fields and carries the rest in an optional `ShapeMore`, which the state
hash reads, and `Debug` prints, only when a shape has it: every list of before hashes and prints as it did
(the loader's oracle and every state hash held without a change of pin for that reason). A shape also keeps
`source`, the written table it came from, so a problem points at the table that made it, once.

### 3. Drawn

`bake` (`rwgpuengine_render::model`) makes the new kinds from unit solids: a sphere of 16 sides by 8 bands,
a capsule whose ends are 4 bands each, a cone with a flat top as a cylinder with a smaller top ring, a prism
from its outline, a loft from its sections. Both renderers fill a face as a fan from its first corner, so
every face is flat and convex: a concave cap is cut into triangles one corner at a time (`caps`) and a
loft's quads into two triangles each. A shape's angle, its parts' pose and its mirror are applied in double
precision, the owned sine and cosine, between its box and the model's turn (`Moved`); a reflection turns
each face's corners round. Old kinds take ADR 0029's arithmetic unchanged, to the bit. The GPU still
computes no face and no color: `pack.rs` and the shader are unchanged.

### 4. Checked at load

| | |
|---|---|
| **E0211** unknown-group | a shape places a `[[group]]` its model does not have; the hint lists those there are |
| **E0212** unknown-part | a shape's `part`, a part's `parent`, or a pose names a part the model does not have |
| E0104 | `kind` or (for every kind with a box) `size` missing, in the schema's words as before; a prism without `outline`, a loft without `sections` |
| E0105 | an outline or a section whose edges cross, whose corners are on one line or repeat; sections not along +x, or not the same way round; a key of another kind (`outline` on a box); a part that hangs from itself; a `paint` past the palette; a see-through palette color |
| E0209 | 512 shapes in a model once counted out (`SHAPES_IN_A_MODEL`); 64 corners in an outline or a section, 64 sections (`CORNERS_IN_A_SHAPE`); 32 groups, parts or palettes, 32 colors in a palette (`MODEL_TABLES`); groups 4 deep (`GROUP_DEPTH`, which a group that places itself reaches) |
| W0208 | reads each solid's reach: its box turned by its angle and reflected |
| W0209 | as before, for shapes with no angle, mirror or part; those are not compared |

A table the schema refused was reported there and is skipped without a word. 18 cases joined the loader's
oracle (`corpus/models.rs`, and `examples/model_catalog`); 13 older pins are newer, by the lists of keys and
kinds a message or a hint names. Two cases had written `prism` and `sphere` as names of no kind; they write
`torus` now and test what they did, an unknown kind with no hint, in a scene and in a prefab file
(`corpus/pins.rs` says which; a script compared their records line by line).

### 5. Where the line is drawn

- **Taken, as model data:** kinds, angles, grouping, palettes, glass (what a thing is made of), parts and
  their pivots.
- **Left to the look (E7.3):** `texture` by rule, `rough`, `glow`, a color by night and a model's `[light]`
  (run A wrote them; they are how a surface or a lamp looks, and need the look's twin in both renderers),
  and drawing glass as glass.
- **Left to people in parts (E7.7):** skinning in the vertex stage and its twin in the reference. A posed
  model is rigid parts, which `bake` turns: nothing on the GPU is needed to draw a pose, so nothing is added.
  Animation over time is E7.7's too; a pose is shown, not played.
- **Not taken:** `sides` on a round shape (16 stays, ADR 0029's measurement); a free axis vector (run A's 16
  turned shapes each turned about one axis); a pose in a playtest's `[[shot]]`.
- **The unit:** a model is in cells, as ADR 0029's were: metres where a cell is a metre. A scene of 8 m cells
  (the open world's) would need a model's unit said once; that belongs to the open-world template (below).

## Options weighed

| question | options | chosen, and why |
|---|---|---|
| where groups, repeats and mirrors become solids | at load; in `bake`; as instances on the GPU | **at load**: the world, the hash, the frame report and both renderers stay as they were, and a problem points at the written table. The cost is memory, a `ShapeDef` a solid (40 bytes) |
| colors per copy | a list per palette; a color index read on the GPU | **a list per palette**, made at load: the GPU computes no color (ADR 0029), and copies of one palette still share one model |
| a pose | rigid parts turned in `bake`; skinning (E10's spike: bones in a storage buffer, two weights a corner, in both renderers) | **rigid parts**: no change to the GPU or the reference's faces, and the run's person is made of rigid parts. Skinning waits for E7.7, which animates people |
| an angle | one axis per shape; a rotation of three angles; a free axis | **one axis**: every turned shape of run A turned about one axis; a group, or a second shape, covers the rest |
| a concave cap | cut into triangles in `bake`; a fan from its middle; a polygon fill in both renderers | **cut in `bake`**: both renderers already fill convex faces; a fan from the middle is wrong for an outline like the car's |
| the limit on counted-out shapes | 64, as written tables; 512; none | **512**: run A's house is 62 solids from 21 tables; a model of 512 bakes in well under a frame. Written tables stay at 64 |

## Measured (an Apple M5 Pro)

### Run A's five, in the engine

| model | run A: shapes, bytes | here: tables, bytes | solids counted out | what did it |
|---|---|---|---|---|
| house | 62, 7,639 | 21, 3,887 | 62 | two window groups placed in rows by `repeat` |
| car | 32, 5,664 | 21, 3,253 | 32 | `mirror = "y"` for its second side, `repeat` for the rear wheels, a palette for the body |
| person | 23, 3,557 | 13, 2,703 | 23 | a leg and an arm written once, placed twice with a part each; a palette for clothes, skin and hair |
| tree | 17, 2,941 | 17, 1,992 | 17 | as written; its boughs at an `angle` |
| lamp | 9, 1,794 | 9, 1,197 | 9 | as written; its arm at an `angle` |

All five load and check with no problem and no warning (run A's house had nine pairs of window parts in
one plane, W0209; the group sets the transom a hair inside the glass). The bytes leave out run A's look
keys. `examples/model_catalog` shows them, four cars and five people painted from their palettes (one of
each free at an angle), and a row of every kind; its playtest pins the picture in both views with no
warning. `rwgpu shot --pose leg_l=35,leg_r=-30,arm_l=-40,arm_r=40` shows the people walking.

### The GPU held to the reference

24 pixels on edges, no tolerance, as for every scene of the grid builder.

| | scenes | failed | most apart in one | apart in all |
|---|---|---|---|---|
| `cargo xtask gpu --fast` (fixed scenes, 100 random of each kind) | 518 | 0 | 10 | 107 |
| the scene of models, nine cameras; the same posed | 18 | 0 | 10 | 30 |
| the model catalog, both views | 2 | 0 | 0 | 0 |
| `--random 3000`: 3,000 scenes of models | 3,000 | 0 | 6 | 351 |
| `--random 3000`: the older two kinds, unchanged | 6,000 | 0 | 13 | 839 |

Of the 3,000 random scenes of models, 2,699 are identical, 260 one pixel apart, 35 two, 5 three, 1 six;
none has a pixel off an edge. The generator of random models is its own (the older random scenes are what
they were for every seed); it gives each shape a cell and an inset of its own, because the gate found, four
times, scenes it had written with two faces of a list in one plane, which no rule decides (ADR 0029's
"what stays undefined").

### Time, memory and sizes

Main (78d9584) and this branch measured in turn (a third run, of this branch, started at a load of 4.05
and is left out):

| | main | this branch | limit |
|---|---|---|---|
| `web.wasm_bytes` | 716,530 | 767,249 | 800,000 |
| `cli.binary_bytes` (`rwgpu`), macOS | 2,601,984 | 2,386,768 (one codegen unit; 2,669,632 with sixteen) | 3,000,000 |
| `time.render_frame_us` | 1,448, 1,429 | 1,450 | 6,000 |
| `time.reference_town_frame_us` | 4,874, 4,856 | 4,848 | 20,000 |
| `time.load_check_ms` | 82, 84 | 84 | 250 |
| `time.river_town_check_us` | 2,518, 2,521 | 2,634 | 6,000 |
| `time.river_town_frame_us` | 3,616, 3,716 | 3,633 | 10,000 |
| `shape-bench`, 50,000 buildings: list, bake, frame µs | 3,222 / 27.2 / 78,012; 3,263 / 27.0 / 78,709 | 3,101 / 27.7 / 75,882 | |
| a shape, a model in memory | 32, 48 bytes | 40, 56 bytes | |

The times are within run-to-run noise. The web module grew by 50,719 bytes and stands at 95.9 % of its
limit; 32,751 bytes are left. By function, its code grew by 44.7 KB: the counting out (`shapes.rs`, about
13 KB), `bake` with the new kinds (10.6 KB), cutting caps (1.7 KB), the new value types of the schema
(1.5 KB); its texts (the keys' docs, the hints) are most of the rest. A first build was 782,093 bytes: sets
of new key types for "report each table once" and a float printed with `{:?}` cost 14,844 bytes, and are
lists and words now.

### The release build: one codegen unit

The pull request's `ci` failed on Linux and Windows: `rwgpu` was 3,043,216 and 3,089,408 bytes there, over
`cli.binary_bytes` (3,000,000), where main is 2,943,744 and 2,955,776 (it left 44 to 56 KB). This piece adds
99 to 134 KB on those systems (67,648 bytes on macOS, where the local gate had passed), more than trimming
can take back without the feature. The limit stays as it is; the agent's half's release profile builds
with one codegen unit instead of sixteen (`Cargo.toml`), chosen with the supervisor on these measurements.

| this branch, macOS | `rwgpu` bytes |
|---|---|
| sixteen codegen units (Rust's default) | 2,686,224 |
| **one codegen unit** | **2,386,768** (main with one unit: 2,302,688) |
| thin LTO | 2,676,000 |
| fat LTO and one unit | 2,127,152 |

- **The cost:** a clean release build of `rwgpu` takes 5.5 s where it took 4.2 s (two runs each, in turn, a
  fresh target folder each, 15 cores, load 2.1 to 2.2). The `ci` job on GitHub took 2.9 to 3.6 minutes on
  Linux, 3.0 to 4.2 on Windows and 4.2 to 5.3 on macOS in main's last two runs; this pull request's run is
  given in the pull request.
- **No budget's time is slower:** with one unit `time.sim_step_us` 1,099 to 1,124 (1,205 to 1,226 before),
  `time.render_frame_us` 1,395 to 1,406 (1,427 to 1,450), `time.river_town_step_us` 129 to 130 (152),
  `time.load_check_ms` 81 (84), `time.river_town_check_us` 2,456 to 2,658 (2,482 to 2,634).
- **The web module does not change:** the `web` profile already built with one unit (ADR 0017): 767,249
  bytes. The players' workspace keeps its own profile; their web download is 975,289 bytes, as before.
- **Nothing behaves differently:** `cargo xtask ci` and `cargo xtask gpu` are green, and every playtest
  reaches the state it reached with sixteen units (22 under `rwgpu test`, 22 in the GPU gate).

## Consequences

- A model is written once and used many times: a window, a leg, a wheel. Copies of a prefab vary by palette,
  each palette a model.
- Every solid is still a `ShapeDef` in the world: a model of 512 solids holds 512 of them (20 KB), once per
  palette.
- The web module has 32,751 bytes left for the look (E7.3) and what follows; the look will need them
  counted, or the limit revisited by the owner.
- A pose is a view of a model, not state: playtests cannot pin a posed picture yet.
- A release build of the agent's half is one codegen unit: smaller and no slower, 1.3 s longer to build
  `rwgpu` from clean.

## Not done

- The look's keys (texture, roughness, glow, color by night, light), drawing glass, skinning and animation:
  E7.3 and E7.7.
- The `open-world` template and its budget table: the first piece that needs them is E7.3 (the template's
  tolerance in `cargo xtask gpu`), and E7.8 adds the game's rows. A model's unit in scenes of 8 m cells is
  for that template, or E7.5's district, to say.
- A pose in a playtest's `[[shot]]`; a warning for two faces in one plane among shapes at an angle.

## Revisit when

- The web module nears its limit (32,751 bytes left), or `rwgpu` nears 3,000,000 bytes on Windows again
  (about 2.7 MB with one unit, estimated from macOS).
- A game needs a shape turned about two axes at once, or many sides on a round shape seen close.
- People walk (E7.7): skinning may replace rigid parts for bodies, and a pose becomes state.
