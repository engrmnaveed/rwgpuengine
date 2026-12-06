# ADR 0035: Free places, off the grid

- Status: accepted and built, 2026-12-06 (piece E7.1 of the [plan](../roadmap.md))
- Decided by: the owner for the outline: one world of cells and free places, `f64` with exact operations
  (decision Q26; section 4.2 of the [open-world proposal](../proposals/open-world.md)); this ADR for the
  rest, measured where it could be. No budget limit moved; the oracles' pins, every state hash of
  `sim-bench` and every existing playtest's state hash are unchanged.
- Builds on: [ADR 0005](0005-determinism-model.md) (determinism), [ADR 0026](0026-cell-index-and-the-world-in-modules.md)
  (the cell index), [ADR 0027](0027-events-at-scale-and-limits-on-work.md) (limits on work),
  [ADR 0029](0029-shapes-as-text-and-quarter-turns.md) (shapes baked once, by the reference's code),
  [ADR 0034](0034-game-code-in-rust.md) (game code, which already answered `at` with a point).

## Context

Everything stood on cells: a `pos`, a quarter `turn`, a `footprint`. The open world's people and cars walk
and drive at any angle between cells, and River Town's walkers would rather not hop from cell to cell. The
owner chose one world for both kinds of place and `f64` numbers held to exact operations (Q26); the
proposal's spike sorted free bodies into a grid of 8 m cells. ADR 0034 shaped `Step` so that a system
written for cells would work on a free thing once one existed: `at` is a point, `cell` the cell it is on.

## Decision

**An entity stands on cells, as before, or stands free**: `at = [x, y]` or `[x, y, z]` in metres, a
`heading` in degrees (any angle, from +x toward +y, as `turn` goes), a body that is a circle of `radius`
metres (0.25 when not written). A scene says how many metres a cell is (`[scene] cell`, 1 when not
written). Cell [x, y] is the square of that side whose middle is at [x, y] × `cell`: with cells of a metre,
a free thing at [3, 4] stands on the middle of cell [3, 4], where the renderer already puts that cell's
middle, so a free point is drawn at `at / cell` and nothing in either renderer changes its units.

```toml
[[entity]]
name = "walker"
prefab = "walker"        # radius = 0.2, three shapes
at = [0.2, 3.9]          # metres
heading = 30             # degrees
```

| question | options measured or weighed | chosen, and why |
|---|---|---|
| the numbers | `f32`, fixed point Q16.16, **`f64`** (Q26) | `f64`, `+ - * /`, `sqrt` and comparisons only (each correctly rounded on every machine), the owned sine and cosine, and a new owned **arc tangent**. Text reads to the nearest `f64` (the TOML reader already did) and a free place prints back as the shortest text that reads the same, so a playtest's `at` and `heading` expect exactly what `rwgpu inspect` shows |
| the arc tangent | the platform's `atan2` (libm: not the same bits everywhere); a table; **a series in exact operations** | `math::atan2_deg(y, x)`: reduced by octant (exact along the axes and diagonals: 0, ±45, ±90, ±135, 180), past tan 22.5° by the half-angle identity, then 13 terms of the series. 2.8e-14 degrees from the platform's at worst over 641,601 points; 5.6 ns a call (the platform's 4.5). Its bits are pinned by a test |
| how big a cell is | 1 metre always; **`[scene] cell`, 1 when not written** (the proposal, 4.2) | a scene says it. With 1, a free point and a cell share a unit, so a scene of cells and walkers needs no arithmetic; the open world will use 8, its spike's grid. The state hash counts `cell` only where it is not 1, so every scene of before hashes as before |
| where a free thing is in the index | its point's cell; **every cell its body touches** (4.2) | every cell its circle's square touches, as a footprint is entered, under a new fact bit, `FREE`, that blocks nothing and takes no cell. Moving it is `World::put_free`, which tells the index (`resync`); debug builds compare the index with a rebuild after every step, as for everything |
| what a free thing may do on cells | everything a thing on cells does; **nothing of a cell's rules** | no `mover`, `patrol`, `wander`, `trigger`, `solid`, `pushable`, `tile`, `block`, `screen_pos` or `turn` (E0105 at load): those rules are about cells, and a half-answer (a free thing that blocks a cell it half covers?) would be a rule nobody asked for. Game code moves free things; collisions between bodies are the physics piece's (E7.4) |
| the question the index gains | **who is within `d` of point `p`** (4.2); a nearest-first search | `World::near(p, d)`, also `Step::near`: the index gives every entity entered in the cells of the circle's square and one more cell all round (so a rounding at a cell's edge hides no one), then each is measured exactly: a free thing to the edge of its circle, a thing on cells to the edge of the cells it covers. In id order. `scan_near`, every entity measured, is the definition, compared in every checking build, and `free_tests.rs` holds the two equal on random worlds of four cell sizes (4,800 questions, things moving and switching off between them) |
| bounding that work | none; **a limit per step** (ADR 0027) | 250,000 cells looked at per step by such questions (E0307): past it `near` answers `None` for the rest of the step, with an `error` event, never a hang |
| bounding a body | none; the cells it touches where it starts; **the cells it can touch anywhere** | at most 256 cells (16 × 16, a radius of 7.5 cells; E0209 at load): `(ceil(2 radius / cell) + 1)²` holds wherever game code moves it, and every move leaves and enters each. A point more than 2^30 cells out is refused at load (E0105) and by `put_free` |
| game code | new calls for free things; **the same calls** (ADR 0034) | `at` and `put_at` take metres for both kinds (a thing on cells stands on the cell the point is in), `put` takes a cell for both (a free thing goes to its middle), `face(id, degrees)` turns a free thing exactly and a thing on cells to the nearest quarter turn, `heading`, `is_free`, `cell_size`, `near`. A free move logs `moved` with points when wanted |
| playtests | **`at` and `heading` in `[[expect]]`, exact** | exact, because the numbers are: what `inspect` prints is what the file says, and a difference on any machine fails the playtest, which makes every free playtest a check across targets |
| drawing at any heading | turn the instance in the renderers; **a model per heading, baked by the reference's code** (ADR 0029) | `Model.heading`: `bake` turns the shapes' corners about the footprint's middle with the owned sine and cosine and places them in a square of side the footprint's diagonal, the instance's box. Both renderers draw those faces; the GPU computes no angle. A test holds a free model at 90 k degrees to the model on cells at k quarter turns, for every kind of shape |
| the GPU held to it | as before: **24 pixels on edges, no tolerance** | a hut at −45 degrees put an edge flat on the screen, and the GPU's row of it, computed in `f32`, fell a pixel row off the reference's snapped one (73 pixels). The model shader now snaps a corner's row to the reference's grid of 1/256 of a pixel in the iso view, as the columns already were: 0 pixels. Every other scene stayed as it was |

## Measured (an Apple M5 Pro)

| | before | after |
|---|---|---|
| `sim-bench`, 20 worlds of 1,000 to 50,000 entities | every state hash | the same; one step of 50,000 (town) 1.16 ms → 1.07 ms, every world within noise |
| an entity in memory | 440 bytes | 488 bytes (`Option<Free>`, 48) |
| `load-bench`, the town of 50,000 checked | 81.0 ms | 75.8 ms (within noise) |
| `rwgpu` (`cli.binary_bytes`, limit 3,000,000) | 2,568,816 | 2,601,984 (with the project AGENTS.md's new text) |
| the CPU web module (`web.wasm_bytes`, 800,000) | 702,512 | 716,530; the stroll's own, with its code, 665,174 |
| one step of 50,000 actors (`sim_step_us`, 2,000) | 1,143 µs | 1,088 µs |
| River Town's load and check (`river_town_check_us`, 6,000), main and this branch in turn, three times | 1,737 to 1,765 µs | 1,696 to 1,736 µs |
| the smoke chain (`smoke_chain_ms`, 4,000), the same way | 235 to 342 ms | 229 to 235 ms |
| the render list of 5,000 walkers sharing a model: on cells / free at one heading / free at a heading each | — | 56 / 55 / 183 µs (3,600 models; a search for each model instead of a lookup took 2,825 µs) |
| baking the models of those frames | — | 1 / 1 / 3,556 µs: one bake per distinct heading per frame, about 1 µs for the walker's three shapes |
| the reference's frame of 1,000 walkers: one heading / a heading each | — | 1.47 / 2.68 ms |
| `cargo xtask gpu --fast -- --random 3000` (the random scenes now hold up to four free things each) | — | 6,000 scenes, 0 failed, the most apart in one scene 13 pixels |

**Shown:** a walker crossing Tiny Town off the grid, `examples/tiny_town_stroll`: five stops, past the
house, the trees, the well and the boulders, which stand on cells; the system `stroll` walks it, faces it
with `atan2_deg` and asks `near` what it passes. Its playtest expects its exact place and heading at five
frames and takes a picture. Its end state (788cdeff153565c9, and the walker's exact place and heading) is
pinned by a unit test that CI runs on Linux, macOS and Windows; it held on arm64 macOS and on x86-64 macOS
(Rosetta 2), and the game's `test` reaches it in wasm32.

**A project of its own, beside Tiny Town.** The walker needs game code, and a project with code is played by
its own command: plain `rwgpu` refuses a scene that runs code (E0210, ADR 0034). Tiny Town is reference
game 1 and has no code, so `rwgpu check`, `test`, `serve` and `export web` keep working on it, and with
them the quickstart, the published site and the CLI's examples. The stroll copies Tiny Town's map and four
prefabs (house, tree, well, boulder); each copy says so at its head, and neither follows an edit to the
other. It is exported by its own command with its own web module (`cargo run -p tiny_town_stroll -- export
web examples/tiny_town_stroll --out DIR --wasm MODULE`), as the export check does; `rwgpu export web`
refuses it.

## Consequences

- A world holds two kinds of place, and every rule says which it is about. The cell rules stay on cells;
  `near` and game code see both.
- A scene of free things is drawn with as many models as distinct headings. A crowd that turns every step
  bakes every frame (1 µs a model): fine for hundreds, the first thing to move to the GPU for thousands.
- A playtest of free things pins exact `f64` numbers: a change to the arc tangent, the owned sine or the
  order of operations of a system changes them, as it changes a state hash, and says so.
- `rwgpu explain` documents `at`, `heading`, `radius`, `[scene] cell` and E0307; the generated reference
  lists them.

## Revisit when

A game needs a free thing to block cells or be blocked by them (physics, E7.4); a body is not a circle; a
crowd of thousands turns every step (baking per heading); a world is larger than 2^30 cells; the open world
needs a nearest-first question.
