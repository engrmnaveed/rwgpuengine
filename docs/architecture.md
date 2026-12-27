# Architecture

How rwgpuengine is built, for people who contribute by hand: the crates and their layers, the data flow of
a command, the world and its step, determinism, rendering, the players, the agent surface, templates and
their budgets, and how the documents are made. Decisions behind each choice are in [decisions/](decisions/README.md); the vision is in
[vision.md](vision.md); where the work stands is in the [plan](roadmap.md). This page follows the code: a
pull request that changes the architecture changes this page too.

## Crates and layers

```text
                ┌──────────────────────────────────────────────────────────────┐
 game code      │ rwgpuengine      the one crate a game with code depends on:   │
                │                  System, Phase, Step, Game; `main` (the game's │
                │                  own command), `web_module!`, `testing`        │
                └───────────────┬──────────────────────────────┬───────────────┘
                ┌───────────────▼──────────────────────────────▼───────────────┐
 agent surface  │ rwgpuengine_cli   `rwgpu` binary + library: commands, --json,       │
                │             help/docs from registries, serve, export web       │
                │ rwgpuengine_web   wasm32 cdylib, C ABI for web/player.js (the CPU player) │
                └───────────────┬──────────────────────────────┬───────────────┘
                                │                              │
                ┌───────────────▼──────────────────────────────▼───────────────┐
 composition    │ rwgpuengine_runtime  Session (project+scene+script), stepping,      │
                │                tap picking, inspect views, playtests, Game     │
                └──────┬───────────────────────┬────────────────────┬──────────┘
                       │                       │                    │
 core runtime   ┌──────▼──────┐        ┌───────▼───────┐            │
                │ rwgpuengine_sim   │◄───────┤ rwgpuengine_render  │            │
                │ world, step,│        │ camera, render│            │
                │ signals,    │        │ list, CPU ref.│            │
                │ event log   │        │ render, report│            │
                └──────┬──────┘        └───────┬───────┘            │
                       │                       │                    │
                ┌──────▼───────────────────────▼────────────────────▼──────────┐
 text + schema  │ rwgpuengine_data  TOML → span tree → schema → resolve → check →     │
                │             typed defs; Vfs, `rwgpu check`, limits on sizes    │
                └──────────────────────────────┬───────────────────────────────┘
                ┌──────────────────────────────▼───────────────────────────────┐
 foundation     │ rwgpuengine_core  JSON, diagnostics + code registry, PCG32, FNV,    │
                │             colors, suggestions. Zero dependencies.            │
                └──────────────────────────────────────────────────────────────┘
 rented         toml_edit (parsing) · png (encode/decode)
 templates      templates/NAME: template.toml + starter/, held inside rwgpu (rwgpuengine_cli::templates)
 games          examples/river_town, examples/lantern_quarter: projects and crates (game code), workspace members
 dev tooling    xtask: the gates (ci, gpu) and the budgets (budgets.rs), release builds (dist), benches,
                the generated docs, the link check and the project view (docs, site); AGENTS.md lists its
                commands
```

Dependency rule: arrows only point down. `rwgpuengine_sim` knows nothing about rendering; `rwgpuengine_render` reads
the world but never changes it; only `rwgpuengine_runtime` holds both (picking needs the drawn frame).

### Two halves

Everything above is the **agent's half**: it never needs a GPU, and `cargo xtask ci` is its gate. The
**players' half** is a second Cargo workspace, `players/`, with its own `Cargo.lock`, its own budgets and
its own gate, `cargo xtask gpu` ([ADR 0021](decisions/0021-wgpu-renderer-held-to-the-reference.md)).

```text
 players/                                              the agent's half (crates/)
 ┌──────────────────────────────────────────────┐
 │ rwgpuengine_player  `rwgpu-player`: a winit  │────► rwgpuengine_cli     (play's arguments, load_session,
 │                  window; and, built for      │                           output and diagnostics; native only)
 │                  wasm32, the web player on a │────► rwgpuengine_runtime (Session::step, render_list,
 │                  canvas. The clock, keys and │                           move_camera, Presenter)
 │                  taps; steps the Session     │
 │ river_town_player,   Reference games' native  │────► rwgpuengine_player  (main_with_game, web::use_game)
 │ lantern_quarter_     and web players: engine  │────► river_town /        (game code in examples/)
 │ player               players with game code   │      lantern_quarter
 │ gpu_check        draws every reference scene │────► rwgpuengine_runtime (sessions of the example games)
 │                  with both renderers and     │────► rwgpuengine_render  (the reference picture, owners)
 │                  compares the pictures;      │
 │                  replays playtests by player │
 │ rwgpuengine_gpu  a render list drawn with    │────► rwgpuengine_render  (the render list, the Projector,
 │                  wgpu; no window, no blocking│                           a card's place, a face's color)
 └──────────────────────────────────────────────┘
 rented         wgpu 30.0.2 (Vulkan, Metal, Direct3D 12, WebGPU) · winit 0.30.13 (X11, Wayland, AppKit, Win32)
                · wasm-bindgen 0.2.130 (the browser; its tool writes the page's glue) [later: audio, text]
```

The players' crates depend on the agent's, never the other way round. wgpu and winit are not in the root
`Cargo.lock`, so no command in the agent's half can compile them. `rwgpu play` runs the player as a separate
program, found next to `rwgpu` or on `PATH` ([ADR 0022](decisions/0022-native-player-winit-and-rwgpu-play.md)).
`rwgpu serve` serves the web player's built files as they are
([ADR 0024](decisions/0024-web-player-on-webgpu.md)), and `rwgpu export web` copies them into a folder for a
web host ([ADR 0025](decisions/0025-rwgpu-export-web.md)).

| crate | owns | must not |
|---|---|---|
| `rwgpuengine_core` | JSON, `Diagnostic`, the code registry, the limits, RNG, hashing, colors | depend on anything |
| `rwgpuengine_data` | file formats: the schema registry, validation, typed definitions, `Vfs`, static checks | run anything |
| `rwgpuengine_sim` | `World`, entities, the cell index, built-in behaviors, signals, event log, state hash | render, read files, use wall-clock time, look at every entity in a step |
| `rwgpuengine_render` | the camera, the render list, the CPU reference renderer, frame report, picking, PNG | change the world |
| `rwgpuengine_runtime` | sessions, scripted input, playtests, the `Game` trait | touch the filesystem (the CLI does) |
| `rwgpuengine_cli` | commands, output envelope, docs generation, templates, dev server, the web players' lookup and `export web` | contain engine logic |
| `rwgpuengine_web` | the CPU player's wasm C ABI; `use_game` for a game's own module | contain engine logic |
| `rwgpuengine` | what a game with code depends on, re-exported: the interface, `main` (natively `main_with`), `web_module!` (the CPU module with the game), `testing` | contain engine logic, depend on the players' half |
| `rwgpuengine_gpu` (players) | the render list drawn with wgpu: frame, copy to bytes, show on a target | open a window, block, decide what a frame looks like (the reference does) |
| `rwgpuengine_player` (players) | `rwgpu-player`: the window, native sound (`audio::Mixer` on `cpal`), the clock, keys, taps and camera gestures, `--headless` and `--screenshot`; the web player (`web`, for wasm32) and its page | have a game rule or a visual feature (the engine and the reference do), load a project its own way |
| `river_town_player`, `lantern_quarter_player` (players) | Reference games' native and WebGPU players (`river-town-player`, `lantern-quarter-player`, and web modules with their game code; ADR 0034, ADR 0044) | hold anything but the game's start |
| `gpu_check` (players) | the scenes both renderers draw, the comparison, frame times | be depended on |

## Data flow of one command

```text
disk ──Vfs::from_dir──► Vfs ──load_project/SceneLoader──► ProjectDef, SceneDef ──World::new──► World
                         │                                   (diagnostics on failure)            │
                         └──load_playtest──► PlaytestDef ──Script──► InputFrame per step ─────────┤
                                                                                                    ▼
                     Session::step ×N  (camera moves, then taps resolved by picking the drawn frame)
                                                                                                    │
            inspect ◄── Session::inspect (world JSON + screen rects + events)                       │
            shot    ◄── list::build → project → render (pixels, owners) → build_report → PNG + report ◄──┘
            run     ◄── summary + state hash (+ events, + hash trace)
            test    ◄── run_playtest: [[expect]] at frames, [[shot]] captures → compare refs (CLI)
```

Every command is a **pure function of (files, input script, seed, frame)**. `shot --frame 300` replays
300 steps; nothing is cached between commands, so nothing can be stale.

## The file model

- `rwgpu.toml` marks the project root (found by walking up, like Cargo.toml).
- `scenes/*.toml`: `[scene]`, `[camera]`, `[ground]` (a size or a terrain `map`), `[[terrain]]`, `[look]`,
  `[district]` (`[[zone]]`, `[[point]]`, `[[road]]`), and `[traffic]` (open-world only), `[[entity]]`, `[[connect]]`.
- `prefabs/<name>.toml`: an entity template; entity keys override it, component tables merge key by key.
  A `[[shape]]` list (what a building is drawn with) is taken whole: an entity's own list replaces its
  prefab's, and every copy of a prefab shares the prefab's one list (one for each of its palettes). The
  model's `[[group]]`, `[[part]]` and `palettes` live beside the list they serve.
- `tests/*.toml`: playtests — `[test]`, `[[input]]`, `[[expect]]`, `[[shot]]`.

Parsing pipeline (ADR 0003): `toml_edit` parses → converted at once into an owned `Node` tree that keeps
byte spans for every key and value → `Checker` validates against the **schema registry**
(`rwgpuengine_data::schema`) → `Fields` decodes with defaults taken from the same registry. The registry also
generates JSON Schemas, the reference docs and `rwgpu explain <component>`; one table, four uses.

The loader is a pipeline (`rwgpuengine_data/src/load/`, ADR 0028): **parse** (text to nodes, the schema),
**resolve** (the ground; entities merged onto their prefabs; names; what each `[[connect]]` refers to; what
cannot be found), **check** (each rule on its own: `load/check/`), **build** (the definitions). Each stage
runs over the whole scene; every problem carries its place in the file (`load/order.rs`), and the stages'
lists are merged into the order agents read them in. Loading and checking grow with the project: names are
looked up in one index per scene, cells in maps, never by scanning every entity. A project's sizes have
limits: the rows of `rwgpuengine_core::limits` that apply at load (`rwgpu explain limits` lists them with
their numbers), each reported as E0209 where it is gone over, before the work it would cause. An oracle pins
everything the loader says (`rwgpuengine_data/src/corpus/`, its cases' pins in `pins.rs`).

## The world

"Fat" entities (ADR 0006): one `Entity` struct with optional built-in components (`tile`, `block`,
`sprite`, `label`, `mover`, `patrol`, `wander`, `trigger`), an optional `screen_pos` (HUD entities), a
`footprint` (cells covered from `pos` toward +x/+y, default 1 × 1), a `turn` and a `props` map. Props are runtime state with types fixed by their declared starting values: `[[connect]]`
`add`/`set` change them, `when` conditions and label placeholders read them (ADR 0011); `counts` props are
kept equal to the number of enabled copies of a prefab by the engine (ADR 0014). Entity ids are their
index in scene order — stable for a given file, usable in scripts and tests. Entities made at runtime by a
`spawn` action get the next ids in spawn order and no name; there is no deletion (disabled entities keep their
ids). The world also holds the ground (size, and a terrain per cell when the scene has a `map`) and the spawn
templates (the prefabs `spawn` actions name, decoded at load time), so placement rules need no files at runtime
(ADR 0013).

**Shapes and turning** ([ADR 0029](decisions/0029-shapes-as-text-and-quarter-turns.md)). An entity can have
a list of shapes (box, roof, wedge, cylinder, cone, each with a place, a size, a flat color and a quarter
turn of its own). The world holds each list once (`World::shapes`) and an entity the number of its list, so
the copies of a prefab share one. An entity's `turn` is a quarter turn about the vertical, from +x toward
+y. The world holds its `footprint` as the cells it covers, turned already (a prefab's 2 × 3 is 3 × 2 at 90
and 270), and `pos` is the covered cell with the lowest x and y at every turn: blocking, triggers, taps,
the cell index and placement read the cells as covered and need no rule for turns. A `spawn` turns its
copy by a fixed turn or by an integer prop in degrees, read when the copy is placed. The state hash
includes shape lists and turns only where there are some, so a world without them hashes as before.

**Models as text, extended** ([ADR 0036](decisions/0036-models-as-text-extended.md)). A list can also hold
spheres, capsules, cones with a flat top, prisms (an outline pushed through) and lofts (sections joined),
any shape at an angle about an axis, mirrors, repeats, named groups placed several times, colors from a
palette, glass, and parts that turn about pivots. The loader counts a model out into solids at load
(`rwgpuengine_data::shapes`), one list for each palette, so the world, the hash and both renderers see only
solids: a `ShapeDef` keeps ADR 0029's five fields and carries the rest in an optional `ShapeMore`, which the
hash reads only when it is there. A copy takes the palette it names or the next in turn. The loader counts shared
prefabs by name. Each inline shape list starts its own sequence, even if the allocator reused
an earlier list's address. A pose is not
state: `RenderList::pose` (and `Session::pose`, for `rwgpu shot --pose`) sets it on the models whose
parts it names.

**Free places** ([ADR 0035](decisions/0035-free-places-off-the-grid.md)). An entity stands on cells, as
above, or stands free: `Entity::free` holds its point `at` in metres, its `heading` in degrees (from +x
toward +y, as `turn`) and its body, a circle of `radius` metres, all `f64`. A scene says how many metres
a cell is (`World::cell`, `[scene] cell`, 1 when not written); cell [x, y] is the square of that side whose
middle is at [x, y] × cell, and `pos` holds the point in cells for the renderer. A free thing has none of
the cell rules (no mover, trigger, solid, tile, block or turn), blocks nothing and takes no cell; game code
moves and turns it (`World::put_free`, `World::set_heading`). The state hash includes `cell` only where it
is not 1 and a free place only where there is one.

**Bodies** ([ADR 0038](decisions/0038-owned-physics-on-the-ground-plane.md)). A free thing with `body` is
moved by owned physics on the ground plane: `Entity::body` holds what it is (a circle of its `radius`, or a
box of `length` by `width` turned with its heading; its `mass` and `bounce`), how it drives if it has
`drive`, its velocity and what its driver wants (`World::drive`, `World::walk`, from game code). In its part
of the step every body goes, then is pushed out of what it overlaps, twice: the blockers on cells around it
(solid, pushable or actors, their covered cells as boxes), the ground's edge, and each body after it in id
order, the two giving way and trading speed by mass. `f64` and exact operations, as free places. A contact
new since the last step at 0.5 m/s or faster is a `hit` event (a per-actor kind); the contacts of the last
step are kept for that alone and are not part of the state. Seconds a step: `1 / [sim] tick_rate`
(`World::step_seconds`). The state hash includes a body only where there is one. Bodies are the open-world
template's ([ADR 0037](decisions/0037-the-look-and-its-tolerance.md)): `world/physics.rs` is the sim's feature
`physics`, on in `rwgpu`, the players and the open world's web module and off in the grid builder's, and a
body in a project of another template is E0105 (`rwgpuengine_data::in_template`).

`world.rs` is the world, how it is built and the order of a step. The rules are in `world/`, one module per
responsibility ([ADR 0026](decisions/0026-cell-index-and-the-world-in-modules.md)):

| module | holds |
|---|---|
| `entity.rs` | `Entity` and its components; `Entities`, the read-only list; `EntityMut`, what `World::get_mut` gives |
| `wiring.rs` | `[[connect]]` with its names resolved, and the routes from a signal to the connections that listen |
| `cells.rs`, `index.rs` | the cell index |
| `scan.rs` | every question of the index answered by looking at everything: the definition, used by checks only |
| `taps.rs`, `movement.rs`, `triggers.rs`, `signals.rs`, `actions.rs` | the parts of a step |
| `placement.rs`, `payment.rs`, `counting.rs` | `spawn` and `can_place` (the cells, then a prefab's `place` rules), a spawn's cost, `counts` props |
| `roads.rs` | the road network: the way along roads toward a goal, from distance fields kept until a road changes |
| `network.rs` | city road graph derived from `road` prefabs (`city` feature): crossings, edges, directed lanes with stable `LaneKey`, connected components, rebuilt from index facts (ADR 0046) |
| `routes.rs` | city A* routing on `RoadGraph` (`city` feature): whole-number travel costs, reusable `Router`, FIFO `RouteQueue` (default 16/step), Dijkstra reference field, `ROUTE_NODES_PER_STEP` limit (`E0310`, ADR 0047) |
| `city_traffic.rs` | routed city traffic on `RoadGraph` (`city` feature): split hot/cold `f64` car-following, timed signals, lazy re-routing on road edit, drawn-car cap with `TimedTrip` fallback, invariant audit (ADR 0048) |
| `population.rs` | resident slots, work assignments, departures, walking and freight by road, with the city traffic clock ([ADR 0049](decisions/0049-city-population.md)) |
| `lots.rs`, `lots/coverage.rs` | indexed 2 by 2 zones, growth turns, road access and park contributions ([ADR 0050](decisions/0050-zones-growth-and-park-coverage.md)) |
| `by_code.rs` | what game code changes, each as the rules make it (ADR 0034) |
| `near.rs` | free places: who is within a distance of a point (`World::near`, held to `scan_near`), moving and turning a free thing (ADR 0035) |
| `physics.rs` | bodies on the ground plane: going, being pushed out of what they overlap, traffic collision handover, `hit` events and per-step `Hit` list (`Step::hits`, ADR 0038, ADR 0040, ADR 0044) |
| `district.rs` | whole-district colliders (building lots, kerb posts) and road lane/crossing network (ADR 0039) |
| `traffic.rs` | O(1) street traffic and pavement pedestrians on the district's road network (ADR 0040) |
| `sound.rs` | `SoundList` beside the render list: engine sounds from driving bodies, collision `hit` sounds, game-code sounds and music (ADR 0043) |
| `hashing.rs` | the state hash |

### The cell index

No rule looks at every entity. The world keeps, beside the entities:

- **who is on each cell**: the ground's cells are an array of list heads, each list in id order; a world
  without a ground has the array over where its entities are when it is built; every other cell is in a
  sorted map. An enabled entity is on every cell its body covers; a free thing on every cell its circle's
  square touches (at most 256, wherever it stands: E0209 at load);
- **a fact per entity** (24 bytes: cell, footprint, and whether it is enabled, takes space, is solid, an
  actor, pushable, free, a body), so a question about space never reads the entity;
- **who has each behavior**, in id order: whose turn it is in each part of the step;
- **enabled copies per prefab**, and who counts each prefab, for `counts`; **every copy of each prefab**, in
  id order, for game code (`Step::with`, `Step::copies`);
- **how many times a road changed**: the road network keeps its distance fields until then (ADR 0034);
- **routes**: for a signal and where it came from, the connections that listen.

"What stops a move onto this cell?", "who stands on this plate?", "is there room for a house?", "who is
within 3 metres of this point?" (game code's `near`: the cells of the circle and one more all round, then
each candidate measured exactly; 250,000 cells per step, E0307), "what could this body touch?" (the
physics' broad phase, `Index::obstacles`: blockers and bodies on the same cells, each then measured; the
scan it is held to tests every entity) and "who listens to this signal?" are
answered from these, with the answers the scans gave, in the same order: every
list is in id order. One step with 50,000 actors is held to the budget row `time.sim_step_us`; the
measurements, before and after the index and events at scale, are in
[ADR 0026](decisions/0026-cell-index-and-the-world-in-modules.md) and
[ADR 0027](decisions/0027-events-at-scale-and-limits-on-work.md).

All of it is **derived, never state**. It is not in the state hash and can be rebuilt from the entities at
any time (`World::rebuild_index`). The rules tell it what they change: a move, a spawn, enable and disable.
Anything else changes an entity through `World::get_mut`, whose result brings the index up to date when it is
let go; `World::entities` itself cannot be written. Two checks hold it: a debug build compares the index with
a rebuild at the end of every step, and `World::check_against_scans` answers every question both ways and
panics where they differ.

### The step

`World::tick(input, systems)` runs, in this fixed order:

1. **input** — log pressed actions; each resolved tap logs `tap`/`tap_miss` and emits `tapped`. A tap that
   hits no entity over a ground cell is a ground tap: the ground emits `tapped` with that cell, if a
   `[[connect]] from = "ground"` listens.
2. **game code `AfterInput`** — the game's systems of this phase that the scene names (ADR 0034).
3. **movers** — one cell per direction input, gated by `step_frames` cooldown; a mover walking into a
   `pushable` pushes it one cell if the cell beyond is free (ADR 0012).
4. **patrols** — step toward the next path cell every `step_frames`.
5. **wanderers** — one RNG draw each, in entity order.
6. **traffic** — on a district scene with `[traffic]`, cars advance along lanes in front-to-back order (stopping for the car ahead and red lights) and pedestrians walk along pavements, within `TRAFFIC_UPDATES_PER_STEP` ([ADR 0040](decisions/0040-traffic-and-people-on-the-road-network.md)); when feature `city` is active, queued city routes are processed after `AfterInput` ([ADR 0047](decisions/0047-city-routes-astar-and-budget.md)) and routed city traffic steps along `RoadGraph` lanes with timed signals, lazy re-routing and timed trips above `drawn_cap` ([ADR 0048](decisions/0048-city-traffic-with-routes.md)).
7. **bodies** — every enabled body goes (a car answers its throttle and steering, any other body goes
   toward the velocity game code wants), then is pushed out of what it overlaps, twice: blockers on cells,
   district lots/posts, traffic cars/pedestrians (handing struck traffic over to real `Body` entities),
   the ground's edge, other bodies ([ADR 0038](decisions/0038-owned-physics-on-the-ground-plane.md); "The
   world" below).
8. **game code `AfterMovement`**. A city calls `advance_population` after traffic, then asks
   `grow_lots` for the sites that changed. The engine schedules trips and checks access. Game code
   supplies demand, site capacities, the calendar, taxes and upkeep.
9. **triggers** — compare cell occupancy (enabled actors and pushables) with last step; emit `on_enter` /
   `on_exit`.
10. **signal dispatch** — FIFO through `[[connect]]` wiring, within the limits on work below. Each
   connection first checks its `when` conditions against the current state, once (logging `skipped` for each
   action if one fails), then applies its actions in order: `enable`/`disable`/`toggle`, `add`/`set` on a
   prop, or `spawn`; a refused spawn stops the rest of its `actions` list (ADR 0015). A spawn with a `cost`
   checks the payer's prop first (refusal reason `funds`) and pays only when the copy is placed (ADR 0016). A connection listens
   to one entity, every copy of a prefab (`from_prefab`), or the ground, and `to = "self"` targets the
   emitter. Each queued signal carries a cell (the tapped cell, or the emitter's), which `spawn` builds on
   after checking placement: its cost first, then each covered cell (inside the ground, a terrain it may
   stand on, no entity taking up the cell; for a turned copy, the cells its turned footprint covers), then
   each rule of its prefab's `place` on the cells beside it (ADR 0031; "an enabled copy of these prefabs on
   this cell" is a question to the cell index). A prop that
   really changes makes its owner emit `changed`, and a new copy emits `spawned` (queued at the back, same
   step), if a connection listens. A refused placement makes the signal's source (the ground, or the emitter)
   emit `refused` with the reason (and, for `touching`, the rule that failed), which `when = [{ reason =
   ... }]` and `missing` test. After every spawn, enable,
   disable or toggle (and once before dispatch, for game code), `counts` props are brought up to date:
   each change logs `counted` and makes its owner emit `changed` (ADR 0014).
11. **game code `AfterSignals`** — a signal it emits is dispatched in the next step.

Then the step's `omitted` events are written (below) and `frame += 1`. Frame N is the state after N steps;
input scheduled at frame N is applied by step N.

### Connection coverage

`run_playtest_with_coverage` opts in before the first step. The simulation keeps counters indexed
by connection number and increments them during normal listener dispatch. An evaluation may fail a
condition, reach its first action or be interrupted by a step limit. The CLI combines native counts
by scene path and connection number and resolves the source lines for the report. Event retention,
watch settings and the wasm32 comparison do not change these counts. Unmeasured sessions allocate
no counter rows.

### Limits on work

A game file must not be able to make one step do unbounded work, or the world grow without end
([ADR 0027](decisions/0027-events-at-scale-and-limits-on-work.md)). The limits are one table,
`rwgpuengine_core::limits`, printed by `rwgpu explain limits` and the reference:

| limit | number | code |
|---|---|---|
| signals per step | 1,000 | E0301 |
| actions per step, run or skipped | 10,000 | E0302 |
| `counts` props changed per step | 10,000 | E0303 |
| entities in a world | 1,000,000 | E0304 |
| taps per step (the rest are not picked) | 256 | E0305 |
| road cells game code's road searches reach per step | 200,000 | E0306 |
| cells game code's questions "who is near" look at per step | 250,000 | E0307 |
| contacts the bodies test per step | 500,000 | E0308 |
| traffic cars and pedestrians updated per step | 50,000 | E0309 |
| city A\* route nodes expanded per step | 250,000 | E0310 |
| city trips in transit, including trips awaiting a new route | 200,000 | E0311 |
| residents and job slots, each | 1,048,576 | E0312 |
| city lots | 262,144 | E0313 |
| parks | 8,192 | E0314 |
| cells visited to compute park coverage per step | 16,777,216 | E0315 |

A step that reaches one stops there (`World::cut_step`): the signals still queued are dropped and an `error`
event says what was cut off. Some limits stop only their own work. For example, the road network and `near` answer
nothing more in that step, and the bodies' collisions stop where they are. The world keeps what it reached (`World::limits_hit`); the session turns that
into diagnostics, so `rwgpu run`, `inspect`, `shot` and `test` fail with the code. Later steps run as usual.

A city trip above the drawn-car cap occupies a place in an arrival queue. The traffic clock advances
once per traffic step and drains only the bucket due on that tick, in submission order. Changing the tick
rate reschedules outstanding trips once. The limits table covers drawn cars and all trips in transit.
An admission failure leaves accepted journeys intact ([ADR 0048](decisions/0048-city-traffic-with-routes.md)).

### The event log

Every step appends structured events — `input tap tap_miss moved blocked trigger signal action skipped
spawned counted error custom omitted` — each with a complete sentence and fields. Refusals are first-class: a `blocked` event says
which solid, actor, edge, area or cooldown stopped a move; a `signal` with zero connections says which
`[[connect]]` to add; a `skipped` event names the `when` condition that failed and what was seen; a
`tap_miss` names the disabled entity under the finger. `action` events carry prop values before and after.

At scale ([ADR 0027](decisions/0027-events-at-scale-and-limits-on-work.md)):

```text
 a rule: one move, refusal, plate or hit (moved, blocked, trigger, hit; custom from game code)
   └─ World::wants(kind, who, other)?  ── watched (entity, kind or all) ──────────► built and written
                                       ── among the first 256 of its kind this step ► built and written
                                       └─ otherwise: counted, nothing built
 every other kind (input, taps, signals, actions, spawns, counts, errors) ───────► built and written
 the end of the step: one `omitted` event per kind with events counted and not written
```

`EventLog` keeps the written events (100,000 at most; then the oldest half is dropped and counted) and a
count of every event per kind: `event_counts` is what happened, `events_omitted` and `events_dropped` what
is not in the log. A `Watch` is set before stepping: `--watch` on `run` and `inspect`, `inspect --entity
NAME --events`, and a playtest watches what its `[[expect]]` tables name. What is written never changes the
world: the oracle runs every world with everything written and by default, and both reach the same state.

At rollover the log swaps its halves. A slice exposes the retained half in order immediately.
Totals captured at the halfway point account for dropped events by kind. Retired entries release
their strings and structured data one at a time as later writes reuse those slots. A log still owns
at most 100,000 entries. A clone copies only its visible entries.

## Determinism

ADR 0005 has the full contract. In short: fixed timestep; one PCG32 RNG drawn in a fixed order; f32, and
f64 for free places and bodies (ADR 0035, ADR 0038), with only IEEE-exact operations and the owned sine, cosine and arc tangent
of `rwgpuengine_core::math` (clippy bans libm transcendental functions); `BTreeMap` only (clippy bans
`HashMap`/`HashSet`); no wall-clock time in the engine; integer rasterization. `World::state_hash()` and
`Frame::image_hash()` (FNV-1a 64) make equality a one-line check.

Traffic audits check completed turns against the actual incoming axis independently of the cached
direction used for driving. The city hash includes remaining lane keys, the next lane, the order of
reusable car ids and timed arrivals. The CI command builds a separate city game for wasm32 and compares
its route queue and traffic before and after re-routing with native state. The grid builder and open world
omit the city features. Larkmoor runs its own playtests on both targets, including ten game days.
Lot occupancy, the coverage field and render caches are derived from the graph and lots. The hash
covers growth order, the calendar, assignments, journeys and pending trips.

Code the engine did not write, a game's own (ADR 0034), is held by three layers: the game crate's
`clippy.toml` (written by `rwgpu new --code`) refuses a clock, a hash map and a platform's sine and names
the owned function; chance comes only from the world's generator (`Step::random`); and the game's own
`test` plays every playtest natively and in the game's web module under Node and compares the state hashes
(E0404).

Verified on 2026-11-25 ([audit](audits/2026-11-25-architecture-audit.md), section 3.1): all nine example
playtests reach the same state hashes on aarch64 and x86-64 macOS, aarch64 and x86-64 Linux, and wasm32, and
the wasm's pixels hash to native `rwgpu shot`'s image hashes. The current fingerprints are in the
[baseline](baselines/2026-11-25.md); this page does not repeat them, because copies go stale.

### Saving a session

`rwgpuengine_data::save` validates the versioned header, checksum and size. The runtime's
`session/journal.rs` records the live inputs and camera moves that enter a session. To restore, replay
the journal and the original playtest into a fresh session and check both world and camera hashes.
A game can mark a construction by its finishing tap. Undo and redo replay with that edit omitted or
restored. These per-tick markers carry no simulation state across steps.
[ADR 0052](decisions/0052-portable-checkpoints.md) describes the wire format and compatibility.

## Rendering

[ADR 0020](decisions/0020-render-list-camera-and-cpu-reference-renderer.md). The world is drawn in 3D, and the
**render list** is the central artifact:

- `list::build` turns the world into a view, a camera, one light and three kinds of things: **instances**
  (solid: a box per `block`, a flat rectangle per `tile` and per ground cell, a model per entity with
  shapes), **cards** (flat pictures that
  face the camera: a world entity's `sprite` or `label`) and the **2D layer** (screen entities, in file
  order). Nothing in it depends on a GPU; a GPU renderer for players will read the same list.
- The **camera** (`camera.rs`) is session state: `view` (`iso` or `perspective`), `center`, `turn`, `zoom`.
  The iso view with no turn and zoom 1 is the formula below, bit for bit, so scenes and taps written for
  the 2.5D engine stay valid. Its math is exact float operations plus the owned sine and cosine of
  `rwgpuengine_core::math`. Its center stays over the ground: every move goes through
  `Session::move_camera`, which keeps it inside `Session::camera_bound`, the ground's cells (without a
  ground, the cells of what the world holds at the start), fixed when the session starts
  ([ADR 0030](decisions/0030-camera-over-the-ground-and-by-touch.md)).
- `reference::project` takes the list to the screen: triangles with corners on a 1/256 pixel grid and a
  depth at each corner, cards as flat shapes with a depth per row. `reference::render` fills pixels through a
  depth buffer with exact integer coverage (top-left rule) and records which item owns each pixel. It is the
  **reference**: `rwgpu shot`, playtest `[[shot]]`s and the frame report use it. Three rules go beyond "the
  nearest wins": level faces in one plane are ordered by rank (a tile shows on the ground it lies on), a card
  stands upright above its anchor and lies on the surface below it, and see-through things are drawn last,
  far to near. A level face takes its depth from its plane's equation, not from its corners, so the first
  two rules hold whatever the corners are: a tile of nine cells lies on nine ground cells, and the part of a
  card below its anchor shows on the floor it lies on.
- **Shapes** ([ADR 0029](decisions/0029-shapes-as-text-and-quarter-turns.md)): the list has one `Model` for
  each (shape list, footprint, turn) that is drawn, and an entity with shapes is one instance of its model.
  A free thing's model is turned by its heading instead ([ADR 0035](decisions/0035-free-places-off-the-grid.md)):
  one for each (shape list, footprint, heading), baked about the footprint's middle into a square as wide as
  its diagonal, the instance's box.
  `model::bake` turns a model into flat faces with their final colors: a face's tone is the light's rule,
  `clamp(base + n · toward)`, with the face's true unit normal (a cross product and one square root), so a
  box shape has exactly a block's tones. A cylinder and a cone have 16 sides, from the owned sine and
  cosine; a sphere 16 by 8, a capsule's ends 4 bands each. Every face is flat and convex, because both
  renderers fill a face as a fan from its first corner: a concave cap is cut into triangles and a loft's
  quads into two. A shape's angle, its parts' pose and its mirror are applied in double precision between
  its box and the model's turn (ADR 0036); a reflection turns a face's corners round. The GPU still
  computes no face and no color. The reference bakes the models of a frame and draws each shape as an item of its own: a level
  face in its plane with the rank of a box's top, every other face by its corners' depth. The frame report
  lists an entity's shapes with the pixels each drew and shows, and a tap on any of them hits the entity.
- **Skinned models** ([ADR 0043](decisions/0043-skinned-people-and-the-sound-list.md)): behind `#[cfg(feature = "look")]`
  (`skin.rs`), any model whose `[[part]]` hierarchy has a `parent` chain (`parts.len() >= 2`) builds a deterministic
  skeleton of up to 16 bones, bakes once at rest per palette with two-bone joint weights (12 cm blend radius,
  packed into `Baked::skin`), and poses per instance into `RenderList::skin_bones` (3 × 4 affine matrices with
  heading composed at root bone 0). Walking pedestrians (`[traffic]` people and free entities with `walk_phase` or
  `Body::stride`) swing their limbs smoothly; both `reference.rs` (`push_skinned_model`) and `rwgpuengine_gpu`
  (`vs_model_skinned`, `vs_model_sun_skinned`) evaluate the same linear-blend skinning and animated sun shadows.
- **The sound list** ([ADR 0043](decisions/0043-skinned-people-and-the-sound-list.md)): `rwgpuengine_sim::sound::build`
  builds a deterministic `SoundList` (`sounds` up to 64 items with `name`, `volume`, `pitch`, world `at`, `entity`,
  `looping`, plus optional `music`) from driving bodies (`World::drivers`), new `hit` contacts, and game-code calls
  (`Step::play_sound`, `loop_sound`, `set_music`). `Session::sound_list()`, `rwgpu inspect --sounds`, and playtest
  `[[expect]] sound`/`music` read it; both web players (`web/player.js`, `players/rwgpuengine_player/web/player.js`)
  synthesize it live via Web Audio with zero crate dependencies, and the native desktop player
  (`players/rwgpuengine_player/src/audio.rs`) mixes the same voices with owned deterministic math onto `cpal`
  (native-only, silent with a one-time log when no audio device exists).
- `Painter` gives the same pixels without owners, for players, through `rwgpuengine_runtime::Presenter`,
  which repaints only when the render list changed. Tests hold the two pixel-identical on every frame of
  every example playtest.
- Text is drawn with an owned 5×8 pixel font (`font.rs`, printable ASCII); each glyph is a shape whose
  coverage is a bit test, so text is as deterministic, reportable and pickable as everything else.
- `build_report` turns ownership into per-entity drawn/visible pixels and "covered by", and flags W0301
  off-screen, W0302 mostly-hidden sprites, W0303 clipped.
- `pick` replays the renderer's rules at one pixel, so a tap hits exactly what is drawn there; when no
  entity is hit, the ground cell under the point is the tapped cell. `ground_tap_point` finds a pixel that
  taps a given cell (what `inspect --place` reports).

The iso view a scene starts with: `sx = ox + (x − y)·tw/2`, `sy = oy + (x + y)·th/2 − z·zh`. +x is
down-right, +y down-left, z up. The camera centers the ground by default.

### The look

[ADR 0037](decisions/0037-the-look-and-its-tolerance.md),
[ADR 0041](decisions/0041-the-look-part-2-ao-clouds-bloom.md),
[ADR 0042](decisions/0042-the-look-part-3-reflections-wet-night-light.md).
An open world's scene has a `[look]`; its render list then carries the hour and optional part-2/part-3 switches
(`ao`, `clouds`, `bloom`, `curve`, `wet`, `reflect`, `light`: `RenderList::look`, from the scene's clock and the
step) and each ground cell its terrain's texture. The look is a stage after the structure, in
`rwgpuengine_render::look`, behind the crate's feature `look` (on in `rwgpu`, the runtime's feature and the
players; off in the grid builder's web module):

```text
 project(list)      as always, and for a looked list: each drawn face's plane, color before light,
                    texture, glow, glass (look::Frame::faces); what casts a shadow (look::casters);
                    the lamps, every shape that glows (look::lamps)
 render / Painter   the solid items, recording each pixel's face beside its owner
                    → look::paint: shared view-distance buffer when `ao` or `reflect` is on, optional
                      half-size corner shadow (12-sample SSAO + 4×4 bilateral blur, 8-bit quantized),
                      then per pixel: point on plane, procedural texture (16 × 512² + cloud layer 16),
                      sun shadow map (2048², nine taps), lamp grid, wet ground & puddles, optional
                      shadow-filling light, sky with clouds, glass/wet reflection (or deferred `kr`
                      into optional 40-step + 4-halving SSR pass), fog, optional 5-level HDR bloom
                      pyramid, and Hill's ACES or Reinhard curve → bytes
                    → the see-through items and the 2D layer over it
```

Owners, the frame report and picking do not change with the look. `rwgpu shot`, `[[shot]]`s and reference
pictures of an open world are drawn with it.

### The players' renderer

[ADR 0021](decisions/0021-wgpu-renderer-held-to-the-reference.md). `rwgpuengine_gpu::Renderer` draws the
same render list with wgpu. It is handed a `wgpu::Device` and a `wgpu::Queue`, so a native window and a
browser canvas can both wrap it. It draws into its own frame, which has the list's size and holds RGBA8
with no sRGB encoding: the frame's bytes are the reference's bytes. `present` scales the frame onto a
window; `copy_frame` gives the bytes.

What decides a pixel comes from the reference renderer's own code; the GPU fills pixels:

- **Instances** are drawn instanced: one draw for the sides of all boxes, one for their level faces, one
  for all flat rectangles. The vertex shader projects corners with the `Projector`'s matrix.
- **A face's color** is selected from a table of 6 × 256 levels filled by the reference's `shade`. The GPU
  does no color arithmetic and writes whole 8-bit levels.
- **Models** (an entity's shapes) are meshes of the faces `model::bake` made, uploaded once per model, each
  corner with its face's final color. The GPU batches unskinned instances by model while preserving
  list order where baked bounds overlap. A bounded grid orders the batches, so two equal-rank
  level faces keep the reference's first visible color. Large models separate batches.
  Each run draws level faces and sides through the same fragment stages as boxes.
- **Level faces** write their depth per pixel from the plane's equation, the one the reference uses, two
  depth steps nearer per rank. Two faces in one plane then differ only in rank, on every adapter, and one
  depth test orders them.
- **Depth is stored where the scene is.** In perspective that is a straight line onto the depth buffer. In
  the iso view the range is laid along the float's exponent, which is 60 times finer around the scene.
- **Cards** are placed on the CPU (`Projector::card`, `reference::card_shapes`). The fragment shader tests
  the reference's integer coverage rule per shape and writes a depth per pixel row: upright above the
  anchor, and at and below it in the anchor's level plane, in front of any floor there.
- **In the iso view the corner columns come from the CPU**, computed and snapped as the reference does, so
  an upright edge of a box is drawn in the reference's pixel column. A model's corners read theirs from a
  storage buffer, a column for each place a corner of the model stands on, and snap their rows to the
  reference's 1/256 of a pixel in the shader: a free thing's edge can lie flat on the screen (ADR 0035).
- **See-through colors** are mixed in the fragment shader with the reference's integer formula, from a copy
  of the picture so far. Things that overlap on the screen take a pass each; things that do not share one.
- **The 2D layer** is the same shapes with no depth test, in list order.
- **The look** ([ADR 0037](decisions/0037-the-look-and-its-tolerance.md),
  [ADR 0041](decisions/0041-the-look-part-2-ao-clouds-bloom.md),
  [ADR 0042](decisions/0042-the-look-part-3-reflections-wet-night-light.md)): for a looked list the first pass
  writes beside each pixel's color its face's plane and material (a G-buffer of 28 bytes a pixel); a
  depth pass draws the sun's map from the same boxes and models by the reference's rows; optional Group 2
  passes compute a shared `R32Float` view-distance buffer and half-size `R8Unorm` SSAO + bilateral blur;
  the main pass (`look.wgsl`) lights each pixel with the reference's formulas, sampling all 17 layers (16 surface
  textures + cloud deck) by hand—either directly to `Rgba8Unorm` (`fs_look`) or to `Rgba16Float` (`fs_look_hdr`)
  followed by optional screen-space reflections (`fs_ssr` / `fs_ssr_final`), optional 5-level HDR bloom pyramid,
  and `fs_final`; the see-through things and the 2D layer follow. Every draw is without indices and uses only core
  WebGPU 1.0 formats.
- **District streaming chunks** ([ADR 0039](decisions/0039-districts-from-text-and-streaming.md)): `Session`
  keeps a `DistrictStream` (`rwgpuengine_render::district`) that builds block and bent-road `ChunkMesh`es in
  three bands (`bands = [90, 260, 900]` m from `template.toml`) and drops chunks that leave reach. Both
  renderers draw `RenderList::chunks`: `reference.rs` projects their faces and lamps, while `rwgpuengine_gpu`
  uploads each unseen `ChunkId` once into unindexed vertex buffers, frustum-culls chunks, casts sun shadows
  from chunks within 220 m, and drops GPU buffers whose `ChunkId` leaves the list.

`cargo xtask gpu` draws a fixed set of scenes with both renderers (every frame the example playtests shoot, River
Town's catalog of buildings among them; a town of 5,000 boxes under five cameras; a scene per rule under iso
and perspective cameras, one of them every shape at every turn; three copies of what random scenes found;
200 random scenes, 100 random scenes of shapes and 100 of models (ADR 0036), the same on every run). A pixel that differs must lie on an
edge of the reference picture, and a scene may have at most `pixels_apart` of them (`budgets.toml`, an
engine row). There
is no per-channel tolerance, but for a template's look: a scene with a look (the street's frames, and the
street at seven hours under five cameras) is held by its structure (the list drawn without the look, the
edge rule with the template's number of pixels) and by its look (the open world's `look_*` rows: at most
0.1 % of pixels more than 8 levels apart, mean under half a level). No GPU picture is ever a reference image: they differ between systems by a
few edge pixels, and the CPU reference does not.

### The native player

[ADR 0022](decisions/0022-native-player-winit-and-rwgpu-play.md). `rwgpu-player` (`rwgpu play`) drives a
`Session` as the web player does, with the GPU drawing:

```text
 wake up (the next step is due, or an event came)
   ├─ keys, clicks, gestures ──► LiveInput for the next step; camera gestures ──► Session::move_camera
   ├─ take the steps that are due (at most 5; more lost time is let go, never a longer step)
   ├─ Session::render_list ──► equal to the one drawn? stop here
   └─ Renderer::draw ──► Renderer::present onto the window (scaled, bars) ──► sleep until the next step
```

The frame is the list's size; the window opens at that size in logical pixels and scales it to fit. A click is
taken back to frame pixels, so a tap hits what `rwgpu inspect --place` says is there. `--headless` takes the
same steps with no window and no clock; `--frames` and `--input` end a run and print the state hash.

Every camera move can be made by touch alone, in the window and on the page, from one table in `input.rs`
([ADR 0030](decisions/0030-camera-over-the-ground-and-by-touch.md)): one finger taps, and drags to pan in a
game with no mover (to swipe in one with a mover); two fingers keep the ground under them (pan, zoom about
their midpoint, and past a twist of 20° turn, settling on a quarter turn when they let go); a tap of two
fingers switches the view, of three goes back to the scene's camera. Each gesture ends in `CameraMove`s, so
a playtest can make whatever a person did.

## The agent surface

- **CLI** (`rwgpuengine_cli`): the command registry (`args::COMMANDS`) is data; parsing, `help`, `help --json`
  and docs/reference/cli.md all come from it.
- **Output envelope**: with `--json`, exactly one object:
  `{"rwgpu","format","command","ok",…command fields…,"errors","warnings","diagnostics"}`.
  Exit codes: 0 ok, 1 errors/failed checks, 2 bad command line.
- **Diagnostics**: stable codes in `rwgpuengine_core::codes` (never reused), rustc-style text, JSON fields
  `code severity message file line column hint notes`.
- **Docs**: `rwgpu docs` and the AGENTS.md written by `rwgpu new` are generated from the registries of
  the running binary.

## Templates and their budgets

[ADR 0033](decisions/0033-templates-and-their-budgets.md). A template is the engine set up for one kind of
game ([vision](vision.md#templates)), a folder of the repository:

```text
 templates/city-builder/    a road network with residents, freight and lots (Larkmoor)
   code/          game system, scene and playtest replacements for the Rust starter
 templates/grid-builder/    a builder on a grid (River Town)
 templates/open-world/      a district in metres (Lantern Quarter)
   template.toml   kind of game, parts of the engine, `budgets` (its table), reference_game
   starter/        the project `rwgpu new --template NAME` writes (`gitignore` becomes .gitignore)

 rwgpu (rwgpuengine_cli::templates)   every template's file and starter, include_str!
   rwgpu templates                    lists them; each file read by rwgpuengine_data::template
   rwgpu new PATH [--template NAME]   the starter + an AGENTS.md of this version; default grid-builder

 budgets.toml        [engine.SECTION]           every template: the repository, the rwgpu program,
                                                the runtime's and the players' dependencies and builds,
                                                the GPU against the reference
                     [template.NAME.SECTION]    one template's: downloads, times on its games
 xtask/src/budgets.rs ROWS (every row: home, gate, time or not) → report: each measurement against the
                     engine's limit or each template's own; a time over its limit measured again (3 at most)
```

A test in `rwgpuengine_cli` holds the list inside `rwgpu` to the folders; `cargo xtask budgets`,
`repo-check` and `gpu` read `budgets.toml` and check it against the templates: each names a table, each
table has a template, each reference game is an example the gate plays. A measurement of one template's
own (its CPU web module: the grid builder's without the look and the physics, the open world's with
both, `rwgpuengine_web_open_world.wasm` next to `rwgpu`; a game with code's, by its template) is held by
that template's row only
(`Measured::add_for`); `rwgpu serve` and `export web` take the CPU module of the project's template.

### City builder

`city` in the simulation enables the road graph, population and lot rules. The `city-builder` feature
of the game crate adds the camera, look and renderer. Its CPU web build shares the district's geometry
but leaves out the open world's district loader, lane physics and bodies. The release carries
`rwgpuengine_web_city_builder.wasm`. When exporting a coded game use its own command. The repository's
`city-web` profile keeps the city game under its own limit with size optimization of core and renderer.

The template's three distances are compiled from `template.toml` by `cargo xtask docs`. The stream measures
from the eye in metres, and the [fourth band](decisions/0051-city-blocks-and-far-buildings.md) keeps the
whole skyline visible. The city camera rises from 30 to 60 degrees as the user zooms out. A single
drag supplies two tap endpoints, and two fingers pan, zoom and turn. The CPU web player shares the
camera's ground projection. A scripted `tap_cell` finds a visible tile or ground pixel after that
frame's camera moves. A completely hidden target gives E0405.

A compact `[[shot]]` stores a box-filtered preview with `downsample` from 2 to 4. A PNG text field
records the full dimensions and full RGBA hash. The CLI checks both, requires exact comparison,
and reports E0402 if the full hash is missing or differs even when the preview matches.

[Tidecross](games/tidecross.md) is a second game on this template. Its game system requests a
route per product, resolves competition for the same crossing and stores the selected route in
each truck's properties. Crossing capacity and the price of each load belong to the game.
The player checks derive their lists from `GAMES`. All city games use the same CPU module
profile and count against the city template's download limits.

## The web player

[ADR 0024](decisions/0024-web-player-on-webgpu.md). `rwgpuengine_player`'s library built for wasm32 is one
module, with the glue the `wasm-bindgen` tool writes; what a browser downloads is a budget row of each
template, `players.web_download_bytes` in `budgets.toml`.
It holds the engine, the GPU renderer on WebGPU and the CPU reference painter. The page's own script
(`players/rwgpuengine_player/web/player.js`) hands it the canvas, the events
and the animation frames:

```text
 animation frame ──► tick(now): the steps that are due (Steps, at most 5) ──► Session::step
                └ paused ──► redraw(): no step; the frame shown again after a resize or a lost device
 keys, pointers, wheel ──► input.rs (the window's bindings) ──► LiveInput, Session::move_camera
 list changed? ── WebGPU ──► Renderer::draw ──► Renderer::present onto the canvas (device pixels, bars)
                └ no WebGPU, no adapter, a lost device ──► Presenter (the reference's pixels) ──► 2D canvas
```

Without the WebGPU player, the CPU player of ADR 0008 is served: `rwgpuengine_web` (a wasm module with zero
imports, held to the budget row `web.wasm_bytes`), driven by `web/player.js`, which copies the pixels to the canvas only
when the picture changed. Diagnostics show in the page. Touch first: tap = tap, swipe = move along the iso
axes, on-screen pad; the WebGPU player adds the camera's bindings, every camera move by touch, and buttons
under the frame for the turns, the view and Home.

Both players package `web/saves.js` at the start of `player.js`. The CLI includes it for the CPU
player and `xtask/src/web.rs` prepends it when packaging WebGPU. The shared dialog handles browser
storage, file transfer and autosave timing. On suspension it flushes armed progress and releases inputs.
On return the player resumes its clock without simulating the time hidden. A live data reload builds
the replacement files and session together. Failure keeps the active game and retries the edit.
The wasm modules handle replay and validation. Native
saves use `rwgpuengine_cli::checkpoint` to write a sibling temporary file before replacing a checkpoint.

Both pages ask only for files next to them, by relative addresses, and one lookup in `rwgpuengine_cli/src/web.rs`
finds the player for `serve` and for `export web` ([ADR 0025](decisions/0025-rwgpu-export-web.md)):

```text
 the WebGPU player: index.html, player.js,  ─┐  --web-player, --wasm, RWGPU_WEB_PLAYER, RWGPU_WEB_WASM
   rwgpu_web.js, rwgpu_web_bg.wasm           ├─ name the one place; else web-player next to rwgpu, the
 or the CPU player: index.html, player.js    │  workspace build, then the template's CPU module
   (in rwgpu), player.wasm                  ─┤  (rwgpuengine_web[_open_world].wasm; E0008: none)
 project.json, bundle.txt ── web::game(Vfs) ─┤  the files the engine reads, nothing else
                                             ├──► rwgpu serve PATH      made per request; also bundle-hash.txt,
                                             │                          which the page polls to reload
                                             └──► rwgpu export web      written once into a folder that any
                                                  PATH --out DIR        static host serves, at a site's root or
                                                                        under a path
```

For a game with Rust systems, explicit player choices take precedence. At each `serve` startup or
`export web`, the game's own command asks Cargo for the current wasm32 artifact when the project has
a manifest. Restart the server after editing Rust. Data files still reload live. An installed game
without sources can use its adjacent game module. Plain `rwgpu` asks for an explicit player when scenes
use game code and never builds arbitrary project sources.

`rwgpu export web` validates the project first, writes the same bytes for the same project and player, and
never writes outside `--out`; `rwgpu serve --site DIR` serves such a folder as a host would. Each folder is
played from a plain static host (`web/static-host.mjs`) at `/` and under `/rwgpuengine/`: with the CPU player
under Node in `cargo xtask ci` (`web/export-check.mjs`), with the WebGPU player in a headless Chrome on both
paths in `cargo xtask gpu`; `cargo xtask pages` proves the five-part folder the Pages workflow publishes
(Tiny Town at `/`, River Town at `river-town/`, Lantern Quarter at `lantern-quarter/`, Larkmoor at `larkmoor/`, and the project view
at `project/`, with mutual relative links) the same way, plus `web/site-check.mjs` across every page of
`project/`.

## Extension points

- **Rust game code** ([ADR 0034](decisions/0034-game-code-in-rust.md)): a crate in the project's folder that
  depends on `rwgpuengine` and gives a `Game`: systems (`System`: a name, a `Phase`, `step(&self, &mut
  Step)`), the prefabs that are roads, the prefabs it spawns. A scene runs the systems its `[scene]
  systems` names. `Step` reads entities, props, the cell index, the road network and the step's input, and
  changes the world only through calls that keep the index, the counts, the limits and the event log. The
  crate builds into the game's own command (`rwgpuengine::main`, `main_with`), its CPU web module
  (`web_module!`; the page calls `rwgpu_use_game`), and, through a crate in `players/`, its native player
  (`main_with_game`) and WebGPU module (`web::use_game` from a start function).

```text
 examples/river_town/        project files (rwgpu.toml, scenes, prefabs, tests) + Cargo.toml, src/, clippy.toml
   cargo run -p river_town -- test examples/river_town
     ├─ every playtest natively (Session with river_town::game())
     └─ cargo rustc --lib --release --target wasm32-unknown-unknown --crate-type cdylib
          └─ node targets.mjs: every playtest in the module ──► the state hashes equal, or E0404
 players/river_town_player/  river-town-player (native window), and the WebGPU module (wasm-bindgen start)
```
- **New component**: add a `Spec` + `Field` in `rwgpuengine_data::schema`, decode it in `defs.rs`, give
  `Entity` a field (`world/entity.rs`), add its behavior in the module of `world/` it belongs to and to
  `World::tick`, tell the index if it decides what blocks, takes space or holds a plate (`world/index.rs`),
  draw it in `list::build` if visual, add it to `dump::entity_json` and `state_hash` (`world/hashing.rs`).
  Docs and schemas follow from the registry.
- **New diagnostic**: add it to `rwgpuengine_core::codes` (next free number in its range, never reuse).
- **New command**: add a `Command` to `args::COMMANDS` and dispatch it in `lib.rs`.
- **New template**: a folder `templates/NAME` (its file and its starter), a `Template` in
  `rwgpuengine_cli::templates`, a table `[template.NAME]` in `budgets.toml`.

### External player builds

`cargo xtask dist --game PATH --out DIR` generates a separate Cargo adapter for a trusted game.
The game and its players resolve the same engine sources. The native program loads the bundled
game beside the executable. Static web files come from the matched player and the same data
selection. See [ADR 0053](decisions/0053-external-game-players.md).

## The documents and the project view

The documents follow the engine's rule for formats: each fact has one home, and every page made from it is
generated ([conventions](conventions.md#documents)). `xtask` holds the pipeline; nothing in it is linked into
`rwgpu`, the web module or a player.

```text
 docs/project/plan.toml ─────┐                          ┌──► docs/roadmap.md, docs/open-questions.md,
 docs/project/questions.toml ┼── project.rs: read with  │    README.md's status lines, docs/project/README.md
                             │   the engine's TOML      ├──► (cargo xtask docs; --check fails when stale)
 the registries of rwgpu ────┤   reader, checked        │    docs/reference/ (from rwgpuengine_cli)
 docs/log/, docs/experiments ┘                          │
                                                        └──► cargo xtask site: target/project-view/, a static
 docs/*.md, decisions, handover ── md.rs: the Markdown ──────► site; in the browser it reads GitHub's public
                                   subset, to HTML            API for pull requests, issues and CI
                                                        ────► cargo xtask handoff-pdf: the handover's PDFs
 every tracked *.md ─────────────── links.rs: every relative link and #anchor resolves (cargo xtask docs --check)
```

`md.rs` reads the subset of Markdown the repository uses and refuses the rest with a line number, so a page
is never rendered wrongly; `cargo xtask docs --check` runs it on every living page (records under
`docs/experiments/`, `docs/audits/` and `docs/baselines/` are left as written). The site is the same bytes
for the same files, uses relative addresses only, and loads nothing from another host: its only request
off its own folder goes to `api.github.com`, and the page says so in one line when that fails.

## Versions and releases

Release artifacts and compatibility promises follow [ADR 0045](decisions/0045-versions-and-releases.md)
(accepted, piece E3):

- `[project] engine` in `rwgpu.toml` is validated down to the patch (`MAJOR.MINOR.PATCH`; legacy `MAJOR.MINOR`
  accepted) by `rwgpuengine_core::parse_engine_version` (`E0105` malformed, `W0205` mismatch), and
  `rwgpu new --code` pins out-of-repo Rust game code to tag `v<ENGINE_VERSION>` (Q36).
- `cargo xtask docs` generates `rwgpuengine_data/src/load/hash_changes.rs` from the release notes.
  The loader checks versions after the pin through the running patch for state hash changes. W0205 also
  warns for an older engine or a different major or minor. A shorthand pin accepts any patch in its series.
- `rwgpu version --json` reports `version`, `major`/`minor`/`patch`, `tag`, `repository`, `platform`/`os`/`arch`,
  `json_format`, `release_notes_format`, `templates`, installed `players`, and `diagnostic_codes`.
- `releases/<version>.toml` holds machine-readable release notes (`fixes`, `limits_lifted`, `adds`,
  `changes_state_hashes`, `hash_changes`, `[[migration]]`), validated by `cargo xtask release-check` (in
  `cargo xtask ci`) and compiled by `cargo xtask release-notes` into `release-notes.json`, `release-notes.md`,
  and `SHA256SUMS.txt`.
- `.github/workflows/release.yml` runs `cargo xtask release-pack` on Linux, macOS, and Windows plus
  `scripts/test-fetch-release.mjs` as a dry run on every pull request; publishing runs only on manual
  `workflow_dispatch` from `main`.

## Known limits

What the engine does not do yet, each waiting for a reference game that needs it (guardrail 2). The list an
agent sees is generated by the running engine: `rwgpu explain limits`, and "Limits in this version" in a
project's AGENTS.md.

- **Art and sound** use shapes, procedural materials and synthesized sounds. The open world supports
  skinned walkers and free movement. Its body physics runs on level ground.
- **Text** is printable ASCII in one owned pixel font; real fonts and other scripts are open (Q5).
- **Data logic is deliberately small** ([ADR 0011](decisions/0011-game-logic-data-first-rust-escape-hatch.md),
  D4): `add`/`set` constants on props, `when` conditions that compare with constants, `changed` signals. No
  expressions, timers or random choices in data. Rust systems run in a game's own native and web builds.
- **A prefab's component cannot leave out a required key** even when every entity gives it: a prefab with
  `patrol = { step_frames = 30 }` fails because `patrol.path` is required; put the patrol in the scene.
- **Adjacent blocks of one color merge** where their faces meet: there are no outlines.
- **The command draws on the CPU**; the GPU draws in the players, natively and in a browser.
