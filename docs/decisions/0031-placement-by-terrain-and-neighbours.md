# ADR 0031: Placement by terrain and by neighbours

- Status: accepted and built, 2026-11-29 (step 6 of the [3D proposal](../proposals/3d-architecture.md),
  piece 3; pulled by [River Town](../games/river-town.md)'s rule 3)
- Decided by: the step's brief and the game's spec (`place = { on = [...], touching = [...] }` on a prefab, a
  refusal reason a game can react to, the question asked of the cell index). The choices they left open
  (how several requirements are written, the names and the order of the reasons, how a game tells two
  rules apart, the limits) by the comparisons below. The owner decided the cap on "did you mean" hints
  (recorded in [ADR 0028](0028-loader-as-a-pipeline-linear-and-limits-on-sizes.md#decided-after-a-cap-on-did-you-mean-hints-per-file-2026-11-28)).
  Every example playtest that existed keeps its state and image hashes, both oracles of the simulation
  hold, and no budget limit moved. Three limit rows are new (rules and names in a place, terrains of a
  ground, cells of a spawned copy) and one that is not an error (hints per file). The supervisor's
  review asked for the last of these and for two load checks to be made linear; both are below
  ([after the review](#after-the-review-two-load-checks-made-linear-and-a-spawned-copys-cells)).
- Builds on: [ADR 0013](0013-first-reference-game-isometric-builder.md), [0014](0014-refusal-signal-and-count-props.md)
  and [0016](0016-spawn-costs-and-funds-refusal.md) (the builder kit: `spawn`, `refused` and its reasons,
  `cost`), [ADR 0026](0026-cell-index-and-the-world-in-modules.md) (the cell index),
  [ADR 0027](0027-events-at-scale-and-limits-on-work.md) (the table of limits),
  [ADR 0028](0028-loader-as-a-pipeline-linear-and-limits-on-sizes.md) (the loader and its oracle),
  [ADR 0029](0029-shapes-as-text-and-quarter-turns.md) (turned footprints).

## Context

A spawned copy had to fit: inside the ground (`edge`), on terrain with `build = true` (`terrain`), on free
cells (`occupied`), and paid for (`funds`). River Town's rule 3 needs more: every building but a road, a
tree and a bridge must touch a road; the mill must touch the river; a bridge stands only on the river and
must touch a road or another bridge; the hall stands only on the meadow. And the hint must say which:
"Build next to a road!", "The mill needs the river!", "A bridge goes on the river!".

## Decision

### 1. The format: `place` on a prefab

```toml
# prefabs/bridge.toml
place = { on = ["river"], touching = ["road", "bridge"] }

# prefabs/mill.toml: two rules, both must hold
place = [{ touching = ["road"] }, { touching = ["river"] }]
```

| key | | |
|---|---|---|
| `on` | names of terrains | every covered cell, as turned, must be one of them. A listed terrain may have `build = false` (a bridge on the river). Without `on`, as before: every terrain with `build = true` |
| `touching` | names of prefabs or terrains | one of them must be beside the copy: a cell next to its footprint, as turned, up, down, left or right (not a corner), that holds an enabled copy of a listed prefab or is of a listed terrain |

- **A list of tables is several rules, and every one must hold.** A `touching` list is "one of these", as
  the spec and the brief wrote it (a bridge beside a road *or* a bridge); the mill needs a road *and* the
  river, which is two rules ([options](#several-requirements)).
- **A prefab key only.** Only a `spawn` is checked against it; an entity written in a scene stands where
  it is written. On an `[[entity]]` it is an unknown key (E0103).
- **Names are resolved where a scene spawns the prefab.** Terrains are a scene's, so one prefab can be
  spawned by a scene with a river and named in a scene without one. An `on` name that is no terrain of
  the scene is E0208 (now "Unknown terrain"); a `touching` name that is neither a terrain of the scene nor
  a prefab is E0201. Each at the spawn's `prefab =`, with a "did you mean" over the names there are and a
  note naming the prefab file. Plain ground (`size` alone) is one terrain, `ground`.
- **Once per prefab and scene**, at the prefab's first spawn: one mistake in a prefab is one diagnostic,
  however often the scene spawns it. The fix is in the prefab file or in the scene's terrains; the same
  line at every spawn would say nothing more and bury the next problem.
- **Limits:** a `place` of more than 16 rules, or an `on` or `touching` of more than 16 names, is E0209
  ("rules and names in a place", one row): each rule and name is looked at for every cell beside a copy
  at every spawn. River Town needs at most 2 of each. And a copy that a `spawn` places covers at most
  256 cells, 16 × 16 ("cells of a spawned copy", E0209 at its first spawn): placing it looks at every
  cell it covers and at the cells beside it ([measured](#the-cells-of-a-spawned-copy)).

### 2. The order of the checks, and the reasons

A copy is checked in this order; the first problem is the refusal's reason:

| order | reason | what fails |
|---|---|---|
| 1 | `funds` | the payer of its `cost` has too little (first, as before: no tap anywhere could succeed) |
| 2 | `edge` | a covered cell is outside the ground |
| 2 | `terrain` | a covered cell's terrain is not one it may stand on: not in its `on`, or without `on`, `build = false` |
| 2 | `occupied` | an enabled entity takes up a covered cell |
| 3 | `touching` | a rule's `touching` finds nothing beside it, rules in the order written |

Steps 2 go cell by cell, as before (each cell edge, then terrain, then taken). The cells come before the
neighbours: a bridge tapped on grass far from any road says `terrain` ("A bridge goes on the river!", the
spec's hint for it), and the hall on the near bank by a road says `terrain` too; neighbours are about where
a building may go once it fits. `on` keeps the reason `terrain`, so one reason means "it may not stand on
this ground" whether `build` or `on` says so, and games that react to it keep working. `touching` is the
one new reason, named after the key that asks it (one word to learn for both).

A refusal for `touching` is reported at the tapped cell. `rwgpu inspect --place mill@6,0` says why
(`nothing beside it is river`) and lists `missing`; the `blocked` event says it too.

### 3. Telling two rules apart: `missing`

`when = [{ reason = "touching", missing = "river" }]` holds when the rule that failed names `river`. The
`refused` signal carries which rule failed (two numbers: the template and the rule, so nothing is
allocated per signal). `missing` goes only with `reason = "touching"` (E0105 otherwise), and a name no
spawned prefab's `touching` lists is E0105 ("never holds") with a hint: the names the spawned prefabs'
`touching` lists hold are gathered once per scene, and the check is a lookup. See [the options](#telling-the-mills-two-rules-apart).

### 4. In the step: a question to the cell index

"Is an enabled copy of these prefabs on this cell?" is `Index::copy_on`, answered from the cell's list by
the prefab numbers the index keeps, with `scan::copy_on` as its definition beside it, compared wherever
`check_against_scans` is on. The rules are resolved once per world (`Placing`: the `on` terrains as a set
of 256 bits; each `touching` rule's terrains as such a set and its place in the prefab's list); a rule's
prefab names become the index's numbers once per spawn. The cells beside a copy past the largest or the
smallest integer are not looked at. Nothing is added to the state hash: `place` is in the templates, not
in an entity.

## Options that were compared

### Several requirements

The mill needs a road and the river; a bridge a road or a bridge. Three ways to write both:

| | the mill | the bridge | the spec's `touching = ["road", "bridge"]` | a cold agent who writes the mill as `touching = ["road", "river"]` |
|---|---|---|---|---|
| **a list of rules, each `touching` "one of"** (built) | `[{ touching = ["road"] }, { touching = ["river"] }]` | `{ on = ["river"], touching = ["road", "bridge"] }` | keeps its meaning | gets "road or river": the docs say "one of", and the hint names both |
| nested lists, each item a requirement and a list "one of" | `{ touching = ["road", "river"] }` | `{ touching = [["road", "bridge"]] }` | would mean "road and bridge" | right, but the bridge as the spec wrote it would be wrong |
| a second key, `touching_all` | `{ touching_all = ["road", "river"] }` | as built | keeps its meaning | as the first row; and no way to tell which of two failed |

The second changes the meaning of the approved spec's own example; the third cannot say which of the
mill's needs failed. The first keeps the spec's syntax, says what each rule is on its own line, and gives
each rule its own refusal.

### Telling the mill's two rules apart

The proof scene (`examples/river_town/scenes/rules.toml`) has five tools. Its `touching` hints:

| | connections for the `touching` hints | the mill away from a road but by the river |
|---|---|---|
| **`missing`** (built) | 2: `missing = "road"` for every tool, `missing = "river"` | "Build next to a road!" |
| the reason and the tool only | 5: one per tool, and none can say which of the mill's two rules failed | "The mill needs the river!" (wrong), or one hint for both: "The mill needs a road and the river!" |

`missing` costs the web module 1,541 bytes: two builds of the same kind, with it (752,640) and with its key,
its check at load and the rule carried by a signal taken out (751,099).

### What it cost, and two designs measured for size

The first working version cost the web module 17,444 bytes. Comparing the size of each function in two
builds with names showed where: a `Vec` of the failed rule's names inside every queued signal made every
signal's move and drop larger, and the checks were chains of iterator adapters, each a generic copy. A
signal now carries two numbers, the names are looked up when a condition asks, and the checks are loops:
13,111 bytes. With the texts written after it (the schema's docs of `spawn` and `build`, the explanations of
E0201 and E0208), 14,031 as committed: 8,151 the format and its checks, 5,880 the rule in the step.

## Evidence

### River Town's rule 3, in the game's folder

The ten prefabs have their rules (eight with `place`; the road and the tree have none), and
`scenes/rules.toml` is a small valley: a street, a lane to the river bank, the river three cells wide, the
meadow, five tools and a Turn button. Its playtest `tests/needs.toml` (22 expectations, 170 frames):

| tap | reason | hint |
|---|---|---|
| a house far from the street | `touching` (road) | Build next to a road! |
| the mill by the street, two cells from the river | `touching` (river) | The mill needs the river! |
| a bridge on grass | `terrain` | A bridge goes on the river! |
| the hall on the near bank, by the lane | `terrain` | The hall goes on the meadow! |
| a workshop turned 90 at (10, 0), where unturned it would fit | `touching` (road) | Build next to a road! |
| the turned workshop at (5, 0) | built, 8 paid | |
| three bridges across the river, each beside the road or the last bridge | built | |
| the hall on the meadow with 23 coins | `funds` | The hall needs 25 coins |

Nothing is built or paid for the refusals (the coins stay 40, no `spawned` event). The catalog keeps its
state `7fbfa1ee06b8ff42` and its pictures.

### Tests

`crates/rwgpuengine_sim/src/place_tests.rs`, every answer held to the scan: a house beside a road and not
by a corner; the mill's two rules and which one it says; a bridge only on the river, beside a road or a
bridge, and not beside a disabled one; the hall; a turned shed checked by its turned footprint; the hints
and no payment; funds first; a road moved by game code seen at once; nothing past the largest cell. The
random worlds of `equivalence.rs` (16,000 steps on 400 worlds) ask the new question on random cells, with
the scans on, and place a shed only beside a copy of anything. Their 2 × 2 hut stays as it was, so the
older questions see as many 2 × 2 solids as before: over the 400 worlds 1,354 huts are placed (1,452
before this piece; 401 when the hut itself had the rule) and 1,291 sheds.

### The oracles

- The simulation's: every pin holds, small and large worlds (`cargo test --release -p rwgpuengine_sim
  oracle -- --ignored`). `sim-bench town plates wired build 1000 50000 --steps 20` reaches the same eight
  state hashes before and after.
- The loader's: 535 cases before, 584 after. Every record of before was compared line by line after
  each commit. The pins that changed, and why:

| pins | commit | what changed |
|---|---|---|
| `files/prefab-unused-invalid`, `files/prefab-invalid-from-prefab` | the format | `, place` at the end of a prefab file's "valid keys" |
| `when/reason-unknown`, `when/all`, `tests/refused-3`, `everything` | the format | `"touching", ` among the reasons an invalid `reason` lists |
| `files/terrains-256` | terrains | E0209 where the map was dropped without a word |
| `entity/pos-not-finite`, `entity/all`, `everything` | the largest cell | `pos = [inf, 1]` (cell 2147483647): W0202 became E0105 |
| `ties/from` | hint order | `gate_b` (first in the file), not `gate_a` (first sorted) |
| `examples/river_town` | the proof | its new files listed and decoded; its catalog's entities carry `place` |
| `place/spawned-twice` (a case of this piece) | after the review | one diagnostic where it had two: a prefab's `place` is checked once per scene |

  New cases: `place/` (33), `limits/place-*` (4), `hints/` (4), `limits/terrains-plain-ground`,
  `limits/*last-cell*` (7), `generated/missing-40` and `generated/places-40`, `limits/spawned-cells*` (6):
  592 in all. The corpus was split into a folder first (`corpus/`, eight files), with every record the
  same.

### Three faults ADR 0028 found, fixed

- **A map of more than 255 terrains** was dropped without a diagnostic. Now the 256th `[[terrain]]` of a
  map is E0209, a row of the limits table ("terrains of a ground" = 255). A plain ground never used its
  terrain tables and loads as before.
- **A position near the largest integer with a footprint** overflowed in a debug build and wrapped in a
  release one. The cell index's rule now holds everywhere: a footprint whose far edge would pass the
  largest integer covers nothing, so the last cell an entity can cover is 2147483646 (`LAST_CELL`). The
  loader refuses such an entity (E0105), a spawn there is refused (`edge`), and `Entity::covers` adds as
  the index does. Positions are 32-bit floats: 2147483520 is the last whole number below 2^31 they hold.
- **Hints for `from` came from the names sorted, the others in file order.** Now all in file order.

### Found on the way, and fixed: the web pages played every playtest on the main scene

Both pages (`web/player.js`, `players/rwgpuengine_player/web/player.js`) passed their scene list's value,
the main scene unless `?scene=` said otherwise, and an explicit scene comes before a playtest's `[test]
scene` (`Session::load`). No example had a playtest on another scene until `needs`, so the browser checks
of both gates reached 12 of 13 and showed the catalog's picture for it. Now, while a playtest is chosen and
no scene was picked, a page passes an empty scene and the engine takes the playtest's. Every older playtest
plays on its main scene, so each plays as before; with the change both gates reach 13 of 13. It matters for
the next piece too: the game's playtests will be on a scene that is not the catalog's.

### After the review: two load checks made linear, and a spawned copy's cells

The supervisor's review of pull request 18 found two checks that did not stay linear and asked for the
limit this record had listed as found and not fixed. `cargo xtask load-bench` has the two projects as
kinds, `missing` (n prefabs of 16 rules of 16 `touching` names, each spawned, and n `missing`
conditions) and `places` (a map of 255 terrains, one prefab of 16 rules of 16 `on` and `touching` names,
spawned by n connections). `rwgpu check`, ms, release, Apple M5 Pro:

| | 250 | 500 | 1,000 | 2,000 | | 2,000 | 20,000 |
|---|---|---|---|---|---|---|---|
| `missing`, before | 219 | 868 | 3,977 | 15,502 | `places`, before | 311 | 3,205 |
| `missing`, after | 18 | 37 | 76 | 154 | `places`, after | 3.9 | 40.3 |
| the same without `missing` | 18 | 36 | 73 | 152 | the same without `place` | 3.7 | 40.2 |

- `missing` gathered every spawned prefab's `touching` names again for every condition; now they are
  gathered once per scene (`Resolved::touching`) and the check is a lookup. The names for a hint are
  gathered only while the file has hints left, so the error path stays bounded by the cap.
- `place` was checked in full at every spawn; now once per prefab and scene (above). A prefab's `place` is
  also decoded once with its file and shared (`Arc`), and a spawn's template is decoded from the cached
  table rather than a copy of it, which is why the project without `place` went from 145 ms to 40.
- The first version of these two cost the web module 5,755 bytes, most of it two new copies of the
  generic "did you mean" for two new kinds of iterator. Gathering the names as a `Vec`, which the module
  has already, brought it to 1,310. One function for every kind of iterator (a `dyn` iterator) was tried
  and was larger: 759,663 bytes against 756,947.

#### The cells of a spawned copy

A prefab that a scene only spawns had no limit on its footprint: `footprint = [8000, 8000]` checked clean,
and one placement check of it took 3.1 s. Now a spawned copy covers at most 256 cells (16 × 16), checked
where a spawn's template is first decoded: E0209 at the spawn, once per prefab, and no spawn of it is a
template. A prefab placed in the scene stays under the scene's own limit on covered cells. Measured
(release; a ground twice the side, a wall on the copy's last cell):

| side | cells | one check | refused at the last cell | a step that places it | 10,000 refused in a step |
|---|---|---|---|---|---|
| 3 | 9 | 0.2 µs | 0.4 µs | 7.1 µs | 4.2 ms |
| 16 | 256 | 1.8 µs | 2.1 µs | 12.8 µs | 21.2 ms |
| 32 | 1,024 | 7.1 µs | 6.6 µs | 30.8 µs | 65.8 ms |
| 64 | 4,096 | 28 µs | 28 µs | 113 µs | 283 ms |
| 256 | 65,536 | 359 µs | 324 µs | 1.0 ms | 3.2 s |
| 1,024 | 1,048,576 | 4.1 ms | 4.4 ms | 13.6 ms | 44 s |

A step can attempt at most 10,000 spawns (the actions limit, ADR 0027). At 256 cells such a step stays
near 21 ms, the order of the worst steps ADR 0027 allows (7 to 27 ms); at 1,024 it is 66 ms, at 4,096
283 ms. 256 is 28 times the largest footprint in the repository (3 × 3). No pin changed.

### Sizes and budgets

Against `river-town` at `b478ff7`:

| | before | after | this piece | limit |
|---|---|---|---|---|
| web module | 735,503 | 753,353 | +17,850 | 800,000 |
| `rwgpu` | 2,368,560 | 2,418,416 | +49,856 | 3,000,000 |
| players' web download | 872,382 | 889,644 | +17,262 | 1,500,000 |

By part, as each commit was measured:

| | the corpus split | the format | the rule | the cap | terrains | the last cell | hint order | the proof | two linear checks | a spawned copy's cells |
|---|---|---|---|---|---|---|---|---|---|---|
| web module | 0 | +8,151 | +5,880 | +954 | +680 | +1,393 | −1,369 | 0 | +1,310 | +851 |
| players' web download | 0 | +6,806 | +4,281 | +878 | +602 | +3,034 | −345 | +303 (the page) | +1,004 | +699 |

The web module stands at 753,353 of 800,000 (94.2 %; 46,647 left, 6,647 under the 760,000 the supervisor
watches).

`rwgpu` moves by up to 16 KB between builds of unrelated changes (2,401,664 to 2,418,416 over these
commits), so its column is not split. The time budgets are within run-to-run noise (one run read
`time.sim_step_us` 2,067 on a busy machine; three alternating runs gave 1,179 to 1,322 µs after and 1,187
to 1,456 before).

## What stays undefined, and limits

- **A step of 10,000 spawns** of a copy of 256 cells, each refused at its last cell, takes about 21 ms:
  bounded by the actions limit and the limit on a spawned copy's cells together, not by a limit of its own.
- A copy outside the ground beside a building counts as beside it; the edge rule is about a copy's own
  cells.
- The names of a `touching` rule are "one of": a rule cannot ask for two things at once; two rules can.
- The count of "did you mean" hints follows the order the loader looks names up (names for the whole
  scene, then the rules), not the order of the file.

## Not done

The game itself (its map, its charter, the HUD), which is the next piece. `place` on entities written in a
scene.

## Revisit when

- A game needs a rule other than "stands on" and "is beside" (at a distance, not beside, a count of
  neighbours): measure what the index can answer, and whether it is data or Rust (decision D4).
- A game needs more than 16 rules or names.
