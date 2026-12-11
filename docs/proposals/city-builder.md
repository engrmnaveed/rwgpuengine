# Proposal: the city-builder template (piece E8) — for the owner's approval

> Status: **proposed on 2026-12-11, approved by the owner on 2026-12-11** as recommended, points C1 to
> C10 of section 6 (decision Q40). Nothing here is built yet. The owner chose the city builder as the next
> template on 2026-12-11 (decision `e8-city-builder`, recorded in pull request 68), with the reach the
> [vision](../vision.md) names: Cities: Skylines, not only Clash of Clans. This is its study, in the form
> of the [open-world study](open-world.md): measured spikes, one proposed architecture, the template's
> budgets, the spec of its reference game ([Larkmoor](../games/larkmoor.md)), an order of work sized for
> Neon, and the points that need the owner (section 6). The spike code is in
> [city-builder/spikes/](city-builder/spikes/README.md) and what each run printed is in
> [its results](city-builder/spikes/results/README.md); each table names the spike and the command.
> Numbers are from an Apple M5 Pro on 2026-12-11 between 11:19 and 11:40, with other sessions at work on
> it (load average 1.9 to 21), so most rows give the range of two runs.

## 1. The proposal in one page

**The grid builder's cells, the open world's look, and three new things between them: a road graph the
player edits, trips on it, and lots that grow.**

```text
 player's tools ─► road cells ─► GRAPH (derived, like the index) ─► routes (A*, a budget a step)
 (roads, zones,       │                     │                              │
  bulldoze)           │                     └─► lanes ─► cars with routes, lights, lazy re-routing
                      │                                    ▲
                      └─► lots beside roads ─► growth by rule (demand, land value by road distance)
                                │                          │
 citizens (data: home, work, a day) ─► trips ──────────────┘  drawn up to a cap; walked or timed beyond
                                │
 RENDER LIST ◄── chunks per block, rebuilt when a lot changes; a fourth, far band; a camera that rises
```

1. **The simulation of a large city costs little, and the routes cost the most.** 100,000 cars on a
   network a player drew over 8.2 x 8.2 km step in 0.57 to 0.66 ms (median, two runs of three; 3.9);
   100,000 citizens
   on a morning commute, with 16,384 cars drawn, in 0.23 to 0.24 ms on average. The slowest steps
   (2.3 ms p99, 3.8 ms at worst) are those that look for routes: one A* trip on that network's 16,459
   crossings takes 56 µs, so routes need a budget a step, not the cars.
2. **Editing the network is cheap if nothing is kept that a rebuild cannot make again.** The whole graph
   is derived from the road cells of the 8 km map in 1.7 to 1.9 ms. A busy segment removed under 100,000
   cars: 12 cars stood on it, 4,017 routes used it, and re-routing each car when it reaches the gap cost
   2 new routes in the next 10 seconds, where finding all 4,017 at once is a 5.5 to 8.6 ms scan.
3. **Growth by rule is almost free**: 186,358 lots, 64 looked at a step, 0.3 µs a step; the land value of
   the whole map made again from every park by road distance in 3 ms.
4. **The engine already carries a third of it.** Its lane traffic (ADR 0040) steps 20,000 cars and 50,000
   people in 0.21 to 0.26 ms; placement by rule (ADR 0031) tries a house in 0.6 µs; 72,000 still entities
   cost a step nothing. What does not scale is game code's road fields on cells (ADR 0034): 10.8 ms per
   field on a 4 km grid, three fields a step under E0306, where a field on the graph is 0.13 ms.
5. **The picture is the hard part, and the reason for new work.** Streamed as the open world streams, a
   frame costs the same at any city size (0.6 million triangles, 1.6 to 3.5 ms, 178 MB). But a city
   builder looks down on the whole city: 182,000 buildings drawn in full and bare are 9.6 million
   triangles, 10 to 15 ms and 1.2 GB on the GPU. The engine's camera also stops 115 m up. A far band
   (a box per building), bands measured from the eye, a camera that rises to 1.2 km, and budgets on what
   a frame may build and upload close the gap. The CPU reference draws every such view in 110 to 250 ms.
6. **Deterministic on every target tried**, integer-only: the five scenes' state hashes are equal on arm64,
   on x86-64 (Rosetta 2) and in wasm32 under Node; the whole simulation is a 65,878-byte wasm module.

## 2. What the owner has decided (the frame for this study)

Everything in the vision's table "What agent-native means" holds. A budget belongs to a template; templates
are a concept of the engine; reference games drive features; own the architecture, rent the commodity
parts; no new crate in `crates/` (the brief). The open world's decisions stand for what this template
reuses: the look and its tolerance (Q21, Q33), free places in `f64` (W2), owned physics (W3), models as
text (W4). The yardstick names a reach, not a game to copy: the reference game is original, its own town,
name, buildings and art.

## 3. Measurements

### 3.1 The network: road cells a player draws, and a graph made from them

`spikes/city_sim`, `cargo run --release -- network`. The "player" draws a street on every eighth line of
cells (8 m cells, so blocks of 64 m), an avenue on every fourth street, and leaves out about one street
segment in twelve, which makes dead ends, Ts and bends. A node is a road cell that is not the middle of a
straight run; an edge is the run between two nodes, with a lane each way.

| map | road cells | crossings (nodes) | segments (edges) | lanes | lane km | lots beside roads | graph from all cells | which parts are joined |
|---|---|---|---|---|---|---|---|---|
| 1.0 x 1.0 km | 3,901 | 280 | 507 | 1,014 | 66 | 3,114 | 0.05 ms | 0.003 ms |
| 2.1 x 2.1 km | 15,005 | 1,072 | 1,971 | 3,942 | 254 | 11,962 | 0.18 to 0.20 ms | 0.013 ms |
| 4.1 x 4.1 km | 58,671 | 4,167 | 7,720 | 15,440 | 995 | 46,784 | 0.59 to 0.65 ms | 0.06 ms |
| 8.2 x 8.2 km | 233,634 | 16,459 | 30,817 | 61,634 | 3,967 | 186,358 | 1.74 to 1.88 ms | 0.22 ms |

The largest map has about half the crossings and segments the yardstick game allows (it is known for
caps of 16,384 vehicles, [TM:PE's wiki](https://github.com/CitiesSkylinesMods/TMPE/wiki/Vehicles-not-spawning),
and 65,536 moving citizens, [a player's log on Steam](https://steamcommunity.com/app/255710/discussions/0/597391728041808401),
both second hand; no other figure of that game is used here).

### 3.2 Routes

`city_sim routing`: 2,000 trips between random crossings, and 20 fields.

| map | A*: one trip | crossings looked at | lanes in a route | Dijkstra: a field to one place | its bytes |
|---|---|---|---|---|---|
| 1 km | 2.0 to 2.1 µs | 29 | 11 | 0.01 ms | 2 KB |
| 2 km | 5.7 µs | 87 | 22 | 0.04 ms | 8 KB |
| 4 km | 16.5 to 17.3 µs | 305 | 43 | 0.12 to 0.13 ms | 32 KB |
| 8 km | 55.9 to 57.8 µs | 1,222 | 86 | 0.45 to 0.48 ms | 128 KB |

- Costs are whole numbers (micrometres at a street's speed, an avenue a third cheaper) and ties go to the
  lower node, so a route is the same on every machine.
- **A field serves many trips to one place** (the town's edge, a market), as the engine's road fields do;
  **A* serves one trip to anywhere.** Commuters go everywhere, so a city needs A*.

The engine's own road fields, for comparison (`spikes/engine_today`, `cargo run --release -- roads`): the
grid builder's roads as one entity per cell, game code asking `World::way` (ADR 0034).

| map | road entities | load and check | world built | a field | a field, kept | fields a step can make before E0306 | a house tried with `place` | a step of the still world |
|---|---|---|---|---|---|---|---|---|
| 1 km | 4,097 | 15 ms | 0.6 ms | 1.0 ms | 0.1 µs | 48 | 0.8 µs | 0.000 ms |
| 2 km | 15,873 | 34 ms | 1.4 ms | 2.5 ms | under 0.1 µs | 12 | 0.6 µs | 0.000 ms |
| 4 km | 62,465 | 121 ms | 6.4 ms | 10.8 ms | under 0.1 µs | 3 | 0.6 µs | 0.000 ms |

A field on cells searches every road cell through a sorted map; on the graph it searches the 4,167
crossings through arrays, 80 times faster on the same 4 km map. Any road laid clears every kept field.

### 3.3 Cars with routes on the player's network

`city_sim flow`. A car is a lane, a distance along it, a speed and the lanes still ahead, as in ADR 0040
plus a route. It keeps 2 m and one second behind the car ahead, stops at a red light (12 s each way, at
crossings of three or more segments with an avenue among them) and enters the next lane of its route only
when there is room. On arriving it asks for a route to a new random crossing. 6,000 steps (100 s) before
measuring, then 600.

| map | cars | a step: median | p99 | slowest | mean speed | turns a step |
|---|---|---|---|---|---|---|
| 4 km | 10,000 | 0.039 to 0.040 ms | 0.08 to 0.09 ms | 0.15 ms | 7 km/h | 8 |
| 8 km | 10,000 | 0.077 to 0.078 ms | 0.20 to 0.21 ms | 0.48 to 0.49 ms | 13 km/h | 17 |
| 8 km | 50,000 | 0.27 ms | 0.45 to 0.48 ms | 0.73 to 0.74 ms | 6 km/h | 32 |
| 8 km | 100,000 | 0.57 to 0.66 ms | 0.81 to 0.86 ms | 1.10 to 1.15 ms | 2 km/h | 23 |
| 4 km (a jam) | 50,000 | 0.26 to 0.28 ms | 0.31 to 0.53 ms | 0.36 to 1.26 ms | 1 km/h | 3 |

- **About 6 ns a car**, flat from 10,000 to 100,000; a jam costs no more than a flow. One run of the
  100,000 row read otherwise (3.9).
- **The spike's streets jam**: every car goes to a random crossing over avenues a third faster, so
  avenues fill and lights hold them. Tuning that (turn lanes, lights by demand, trips that stay near home)
  is a game's work and costs a step nothing more; the spike measures cost, not the quality of traffic.

The engine's own traffic at a city builder's counts (`engine_today traffic`; cars wander, no routes):

| district | buildings | lanes | cars | people | load and build | a step: median | slowest of 300 |
|---|---|---|---|---|---|---|---|
| 6 x 5 blocks (Lantern Quarter's) | 721 | 142 | 120 | 300 | 50 ms | 0.001 ms | 0.002 ms |
| 40 x 30 | 28,646 | 4,940 | 10,000 | 10,000 | 45 to 48 ms | 0.09 to 0.10 ms | 0.13 ms |
| 40 x 30 | 28,646 | 4,940 | 20,000 (its limit) | 50,000 (its limit) | 45 to 50 ms | 0.24 to 0.26 ms | 0.29 to 0.37 ms |
| 96 x 80 | 184,221 | 31,072 | 20,000 | 50,000 | 52 to 56 ms | 0.20 to 0.21 ms | 0.35 to 0.69 ms |

### 3.4 Editing the network under traffic

`city_sim edit`: the player removes the segment that the most cars still mean to drive on.

| map | cars | cars on it | routes that used it | finding them all at once | which parts are joined, again | the graph again from all cells | re-routed at their next crossing, in 600 steps | slowest step after | a step before |
|---|---|---|---|---|---|---|---|---|---|
| 4 km | 10,000 | 9 | 652 | 0.19 to 0.23 ms | 0.22 to 0.24 ms | 0.38 to 0.39 ms | 4 | 0.15 ms | 0.04 ms |
| 8 km | 50,000 | 9 | 1,965 | 2.4 to 3.3 ms | 0.71 to 0.80 ms | 1.4 to 1.5 ms | 5 | 0.63 to 1.32 ms | 0.27 to 0.33 ms |
| 8 km | 100,000 | 12 | 4,017 | 5.3 to 8.6 ms | 0.84 to 0.86 ms | 1.4 to 1.5 ms | 2 | 1.0 to 1.2 ms | 0.58 to 0.61 ms |

- **Lazy re-routing wins by three orders of magnitude**: a car whose next lane is gone asks for a new
  route at the crossing where it finds out. The cars on the removed segment are taken off and ask again
  from its start. Nothing scans every route.
- **The graph made again from all cells is the upper bound of an edit**: under 2 ms at 8 km, at most once
  a step (a player's tool lays or removes cells in one step).

### 3.5 Citizens on a morning

`city_sim commute`: a grown city; each citizen has a home lot and a job lot, leaves home at a time drawn
over one minute (3,600 steps) and walks up to 800 m, drives while fewer than the cap of cars are on the
roads, and otherwise travels by a way that is timed and not drawn. At most 64 routes are looked for in a
step; who waits for a route or for room on a lane keeps their place. 9,000 steps.

| map | citizens | cap of cars | a step: mean | p99 | slowest | most cars | drove | walked | not drawn |
|---|---|---|---|---|---|---|---|---|---|
| 1 km (the reference game's size) | 3,000 | 16,384 | 0.003 ms | 0.008 ms | 0.016 to 0.017 ms | 1,092 | 1,094 | 1,892 | 0 |
| 4 km | 10,000 | 16,384 | 0.049 to 0.051 ms | 0.17 to 0.18 ms | 0.31 to 0.32 ms | 9,341 | 9,345 | 618 | 0 |
| 8 km | 50,000 | 16,384 | 0.21 to 0.23 ms | 1.47 to 1.51 ms | 2.3 to 2.5 ms | 16,666 | 16,666 | 904 | 32,430 |
| 8 km | 100,000 | 16,384 | 0.23 to 0.24 ms | 2.19 to 2.25 ms | 3.3 to 3.8 ms | 16,880 | 16,880 | 1,806 | 81,314 |
| 8 km | 100,000 | no cap | 1.30 to 1.43 ms | 3.3 to 4.4 ms | 6.6 to 7.6 ms | 97,761 | 97,777 | 1,806 | 0 |

- **The slowest steps are the routes**: 64 routes at 56 µs is 3.6 ms. A budget of 16 routes a step holds
  a step under 1 ms of routing at 8 km and still serves 960 trips a second.
- The first version asked again, every step, for the route of a citizen who had one and waited for room
  on the first lane: 1.0 ms a step at 4 km where 0.05 ms was enough. Keep a route once found.

### 3.6 Lots that grow by rule

`city_sim growth`: lots of 2 x 2 cells along every segment, both sides, a zone painted per segment
(homes 55 %, shops 15 %, works 20 %, a park 3 %, nothing 7 %). Each step looks at the next 64 lots: an
empty lot grows when its zone is wanted and it reaches the town's edge by road; a built lot rises a level
(three levels) after four looks if its crossing's land value is high enough; a lot cut off empties after
three looks. Demand comes from the town's counts alone; land value from parks within 600 m of road.

| map | lots | steps until six passes change nothing | a step: mean | slowest | lots changed | most in a step | residents | jobs | one park's reach | all land value again | joined parts again after an edit |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 2 km | 11,962 | 3,949 | 0.3 µs | 0.01 ms | 29,404 | 64 | 99,370 | 59,690 | 0.001 ms | 0.1 to 0.2 ms | 0.01 ms |
| 4 km | 46,784 | 15,403 | 0.3 µs | 0.01 ms | 112,845 | 64 | 381,172 | 228,766 | 0.001 ms | 0.7 ms | 0.04 ms |
| 8 km | 186,358 | 49,762 | 0.3 µs | 0.01 ms | 447,068 | 64 | 1,510,612 | 906,430 | 0.001 ms | 3.0 to 3.1 ms | 0.18 to 0.19 ms |

- **What a step looks at, not the town's size, sets the cost.** The number that matters for the picture
  is the last column but six: at most 64 lots change in a step, so at most 64 blocks' meshes are made
  again (3.7).
- The spike's town is denser than any real one (its formulas are a toy); the reference game tunes them.

### 3.7 The picture of a city

`spikes/city_frame`, `cargo run --release --offline -- --cpu`: the engine's own `[district]` (its four
building styles, roads, lamps, the park; ADR 0039), tiled to three sizes, streamed by
`DistrictStream` in three sets of bands and drawn by `rwgpuengine_gpu` at 1920 x 1080 at 14:00 in the
open world's look. The camera is the engine's perspective camera, pitched 30° down; the two highest views
set its zoom below the engine's least, 0.125, which no player can reach today. The GPU frame is the median
of 30 with nothing uploaded; its memory is all the renderer holds. Two runs; ranges where they differ.

| city | buildings | view | eye | bands (m) | chunks | triangles | GPU frame | GPU memory | list, cold |
|---|---|---|---|---|---|---|---|---|---|
| 2.2 x 1.4 km | 11,375 | street | 14 m | 90 / 260 / 900 (the open world's) | 378 | 552,520 | 2.2 to 3.3 ms | 173 MB | 12 ms |
| 2.2 x 1.4 km | 11,375 | overview | 1,152 m | 200 / 800 / 3,000 | 469 | 346,446 | 5.7 ms | 150 MB | 9 ms |
| 2.2 x 1.4 km | 11,375 | overview | 1,152 m | 400 / 1,500 / 12,000 | 480 | 558,540 | 2.4 ms | 174 MB | 11 ms |
| 4.4 x 2.9 km | 45,508 | lowest zoom today | 115 m | 200 / 800 / 3,000 | 1,920 | 2,647,776 | 4.0 to 4.1 ms | 414 MB | 50 ms |
| 4.4 x 2.9 km | 45,508 | overview | 1,152 m | 400 / 1,500 / 12,000 | 1,920 | 4,129,224 | 6.6 ms | 585 MB | 75 ms |
| 8.7 x 5.7 km | 181,848 | street | 14 m | 90 / 260 / 900 | 438 | 596,806 | 2.0 ms | 178 MB | 11 ms |
| 8.7 x 5.7 km | 181,848 | district | 48 m | 200 / 800 / 3,000 | 4,422 | 4,453,594 | 5.5 to 6.8 ms | 621 MB | 89 ms |
| 8.7 x 5.7 km | 181,848 | high | 480 m | 200 / 800 / 3,000 | 4,336 | 4,308,736 | 7.1 ms | 604 MB | 84 ms |
| 8.7 x 5.7 km | 181,848 | overview | 1,152 m | 90 / 260 / 900 | 439 | 607,686 | 1.6 ms | 180 MB | 11 ms |
| 8.7 x 5.7 km | 181,848 | overview | 1,152 m | 200 / 800 / 3,000 | 3,902 | 4,050,560 | 6.9 ms | 575 MB | 78 ms |
| 8.7 x 5.7 km | 181,848 | overview | 1,152 m | 400 / 1,500 / 12,000 (all of it) | 7,680 | 9,626,742 | 14.9 ms | 1,216 MB | 183 ms |

Every row of every view and band is in [the results](city-builder/spikes/results/README.md).

- **Streaming works, and is not enough.** With the open world's bands every view of every size draws
  about 600,000 triangles in 1.6 to 3.5 ms and holds 178 MB. But those bands draw only what lies within
  900 m of the eye, measured on the ground, so from 1,152 m up a city builder sees a disc of streets in an
  empty plain.
- **All of a city, as the open world draws it, is 53 triangles a building**: 9.6 million for 182,000
  buildings, 15 ms, 1.2 GB. The open world's budgets for its own frame are 4 ms and 400 MB.
- **The engine's camera stops 115 m up** (zoom 0.125 at 1920 x 1080, ADR 0030); a 2 km town needs about
  500 m and the 8 km map about 1,200.
- **A block's mesh is made in 0.02 ms** (4,422 in 89 ms), so the 64 lots a step can change cost at most
  1.3 ms to draw again; **handing thousands of chunks to the GPU at once is a hitch**: the first frame of
  a view that shows a whole city took 200 to 590 ms.
- **The agent's picture holds**: the CPU reference draws the district views of 1.6 to 4.5 million
  triangles in 229 to 248 ms and the overviews in 114 to 209 ms at 1920 x 1080, look included.
- An anchor for the far band: the grid builder's players draw 50,000 boxes in 1.0 to 1.75 ms
  (`gpu_frame_us`, budgets.toml). A box per building is about 10 triangles, a fifth of today's.

### 3.8 Determinism

`city_sim --hashes`, and the same scenes from the wasm build under Node 26 (`node hashes.mjs`):

| scene | arm64 macOS | x86-64 macOS (Rosetta 2) | wasm32, Node |
|---|---|---|---|
| flow, 1 km, 2,000 cars, 3,000 steps | `25880efb14ad99bc` | the same | the same |
| flow, 4 km, 20,000 cars, 600 steps | `0cd56a66aa27b943` | the same | the same |
| edit, 2 km, 5,000 cars, 2,000 steps | `55c19164275959e8` | the same | the same |
| growth, 4 km, 20,000 steps | `e2d6b8265244ddaf` | the same | the same |
| commute, 2 km, 10,000 citizens, cap 4,096, 3,000 steps | `e428b366f34f2898` | the same | the same |

The spike is integer-only (cells, micrometres, micrometres a step); the engine's traffic is `f64` with
exact operations (ADR 0035). Both are deterministic, so the engine keeps its own convention. Linux was
not run: the local container engine was not running.

### 3.9 The 100,000-car row again

The flow of 100,000 cars at 8 km was run three times, the same state hash `69454279312ad69c` each time:

| run | load average | a step: median | p99 | slowest |
|---|---|---|---|---|
| 1, 11:29 | 1.9 to 4.0 | 0.566 ms | 0.812 ms | 1.152 ms |
| 2, 11:37 | 3.4 to 4.2 | 1.150 ms | 14.4 ms | 21.6 ms |
| 3, 11:40 | 15 to 21 | 0.659 ms | 0.863 ms | 1.104 ms |

Run 2's p99 is 13 times its median and no other row of that run moved so; run 3, on a machine four times
as loaded, agrees with run 1. The tables use runs 1 and 3 for this row; every run is in the results.

## 4. The proposed architecture

### 4.1 The yardstick in numbers

| property | number | kind |
|---|---|---|
| map | the reference game 1 x 1 km (128 x 128 cells of 8 m); the template's reach 8 x 8 km | proposed; measured 3.1 |
| network | up to 32,768 crossings and 65,536 segments | proposed; 16,459 and 30,817 measured |
| citizens | the reference game about 3,000; the reach 100,000 as data, 1,048,576 as a limit | proposed; measured 3.5 |
| drawn vehicles | 16,384 by default, a template setting up to 100,000 | the yardstick's cap; measured 3.3, 3.5 |
| a step | the reference game under 0.5 ms; 100,000 citizens under 1 ms on average and 4 ms at worst | proposed; measured 0.003, 0.24, 3.8 ms |
| an edit | the graph again in under 6 ms at 8 km, at most once a step | proposed; measured 1.9 ms |
| a frame | 1920 x 1080 at 60 a second: the GPU's part under 4 ms natively and 6 ms in a browser, from street to overview, under 400 MB | the open world's limits; measured 1.6 to 15 ms (3.7) |
| the look | the open world's (Q33), held by the same tolerance (Q21) | decided |

### 4.2 Roads on cells, a graph derived from them

- **A road is a prefab on cells**, as in River Town; a prefab key says it is one and how fast it is
  (`road = { speed = 50 }`, km/h). Cells keep everything the grid builder gives: the cell index,
  placement rules, quarter turns, picking by tap, `rwgpu inspect --place`.
- **The graph is derived from the road cells, like the index, and not part of the state hash**: nodes
  where a road cell is not the middle of a straight run, edges between them, a lane each way. It is made
  again from all road cells after any step in which a road changed (1.9 ms at 8 km), so the rebuild is
  also its own definition: a checking build compares it with nothing more than itself made twice, and the
  scan of ADR 0026 is the same function.
- **Lanes are named by where they start and which way they go** (a cell and one of four directions), not
  by a number, so a car's route survives a rebuild: after one, each car finds its lane again by that name
  (a sorted search, O(cars log lanes), measured in piece E8.1).
- `rwgpu inspect --network` prints nodes, edges and which parts are joined, in text and JSON.
- **Curves and free angles are not proposed now** (owner question C1): they need a graph that is not made
  from cells, lots that are not cells, and the free places of ADR 0035 for everything on them.

### 4.3 Routes

- **A* per trip** on the graph, whole-number costs, ties to the lower node: 56 µs at 8 km.
- **A budget of routes a step, a queue beyond it** (default 16; a template setting): who asks waits for a
  later step, as events past their budget wait for a watch (ADR 0027). It is not a limit with an error:
  a city at rush hour reaches it by design. A hard limit (a new code in the E03xx range) bounds the nodes
  one step's searches may look at, so no file can make a step slow.
- **Fields stay for many-to-one** (every truck to the market): the engine's road fields (ADR 0034) are
  kept for the grid builder; the graph gives the same answer as a Dijkstra field.
- Game code asks `Step::route(from, to)` and `Step::route_cost`; checking builds hold A* to a Dijkstra
  field on random pairs.

### 4.4 Traffic on the player's network

- **ADR 0040's lanes, made from the graph at run time, with a route in each car.** The same rules: keep a
  gap, stop at red or when the next lane has no room; nothing per step allocates.
- **Lazy re-routing** (3.4): a car whose next lane is gone asks at that crossing; the cars on a removed
  segment leave it and ask again from its start.
- **A cap of drawn cars** (16,384 by default): a trip over the cap is timed by its route's cost and not
  drawn. Playtests count both kinds.
- Lights at crossings of three or more segments, timed; a crossing without a light lets cars through in
  the order they arrive. Handover to physics (ADR 0040's) is not pulled by the reference game.

### 4.5 Citizens and goods

- **A citizen is data**: a home lot, a job lot, the hour they leave and come back. They live in a list
  by id; only those travelling are touched in a step (3.5).
- **Three ways to travel**: on foot up to 800 m, by car while under the cap, timed beyond it.
- **Goods are trips too**: a works lot makes goods, and a truck takes them to a shop lot along the graph.
- Events per actor (`moved`-like kinds) ask `World::wants` first, as ADR 0027 requires; the counts are
  props a playtest reads (`residents`, `at_work`, `driving`, `waiting`).

### 4.6 Zones, lots and growth

- **A zone is painted on cells beside a road** by a tool (homes, shops, works), up to four cells deep.
  **A lot is 2 x 2 cells** carved from a painted strip, facing its road.
- **Growth is the engine's, the formulas are the game's.** The engine looks at the next lots in turn
  (64 a step by default), asks game code for the demand of each zone and whether a lot may grow, rise or
  empty, and writes `grew`, `rose` and `emptied` events. Demand, taxes and prices are game code, as the
  open world's jobs and pay are (owner question C5).
- **A building is made by rule from its lot, its zone and its level**, with the district's building rule
  (`rwgpuengine_data::district`, ADR 0039), so no game writes its buildings one by one.
- **Coverage by road distance**: a service lot (a park in the reference game) adds to the land value of
  every crossing within its reach; the ball is made when it opens and taken away when it closes
  (0.001 ms), and made whole again only after an edit (3 ms at 8 km).

### 4.7 The money

Taxes in, upkeep out, once a game day, from the town's counts: a prop that game code keeps, shown on the
HUD and read by playtests. Nothing here is new to the engine.

### 4.8 The picture

Five changes, each measured in 3.7:

| change | why | where |
|---|---|---|
| chunks per block from lots, rebuilt when a lot of the block changes, at most a number of blocks a frame | growth changes up to 64 lots a step; a block is 0.02 ms | `rwgpuengine_render::district` and `chunk` |
| a fourth band, **far**: a box per building in its colors, flat roofs, no lamps | all of a city is 53 triangles a building today; a box is 10 | the reference first (`reference.rs`), then the GPU |
| bands measured from the eye, and taken from `template.toml` | from 1,152 m up the open world's bands draw only a disc; `Session` uses the open world's bands whatever the template says | `Session`, `DistrictStream` |
| a camera that rises to about 1,200 m and pitches down to 60° for the city view | the engine's stops 115 m up, at 30° | `camera.rs`, ADR 0030 (owner question C7) |
| a budget of chunks handed to the GPU a frame | a whole city's first frame took 200 to 590 ms | `rwgpuengine_gpu` |

The picture of a city is held to the CPU reference as the open world's is: structure by a count of
pixels, the look by the template's tolerance (Q21).

### 4.9 What an agent checks without a GPU

Everything a city does: the graph (`inspect --network`), a route (`inspect --route A B`), counts of cars,
citizens by what they are doing, lots by zone and level, demand, money, the events of growth and of
re-routing, the traffic audit of ADR 0040 (no car out of its lane, none through a red light), state
hashes natively and in wasm, and the CPU reference's pictures of any view in 110 to 250 ms. A playtest
expects on all of them; a scripted town is a playtest, so a day of the city is replayed exactly.

### 4.10 The template

**Name: `city-builder`.** It switches on: cells and shapes (the grid builder's), the road graph, routes,
traffic with routes, citizens and goods, zones and growth, coverage, the look, streaming with the far
band and the city camera, game code. Its starter is a 32 x 32-cell meadow with an entry road, the three
zone tools and a few houses that grow, with its playtests and the AGENTS.md of a city builder.

## 5. Budgets (the template's, proposed from the measurements)

No limit of the engine goes up and no other template's row moves. As a table for `budgets.toml`, each row
to be declared in `xtask/src/budgets.rs`:

| row | limit | measured in the spikes |
|---|---|---|
| `[template.city-builder.web] wasm_bytes` | 1,000,000 | the open world's module 815,342; the whole spike simulation 65,878 (not size-first) |
| `[template.city-builder.time] larkmoor_step_us`: a step of the reference game, its `town` playtest | 500 | 3 to 17 µs at its size (3.5) |
| `[template.city-builder.time] city_step_us`: a step of 100,000 citizens on the 8 km network, 16,384 drawn, the mean of a morning | 1,000 | 230 to 243 µs |
| `[template.city-builder.time] city_slowest_step_us`: the slowest step of that morning | 4,000 | 3,275 to 3,829 µs with 64 routes a step; the budget of 16 routes lowers it |
| `[template.city-builder.time] route_us`: one A* trip on the 8 km network | 200 | 56 to 58 µs |
| `[template.city-builder.time] network_edit_us`: the graph from all road cells of the 8 km map | 6,000 | 1,740 to 1,880 µs |
| `[template.city-builder.time] larkmoor_load_ms`: files to the first render list | 1,000 | the open world's 6 x 5 district: 158 ms; a district of 182,000 buildings loads in 52 ms |
| `[template.city-builder.time] look_frame_ms`: the CPU reference's frame of Larkmoor's overview at 1920 x 1080 | 1,000 | 114 to 248 ms for cities of 11,000 to 182,000 buildings |
| `[template.city-builder.players] look_gpu_frame_us`: Larkmoor at 1920 x 1080, the slower of street and overview | 4,000 | 1.6 to 3.5 ms streamed; a whole city of 11,375 buildings 2.4 ms |
| `[template.city-builder.players] city_gpu_frame_us`: the 8 km city's overview with the far band | 6,000 | not measured: 14.9 ms without the far band, the target of piece E8.7 |
| `[template.city-builder.players] look_gpu_memory_bytes` | 400,000,000 | 150 to 178 MB streamed; 1,216 MB for all of the 8 km city without the far band |
| `[template.city-builder.players] web_download_bytes` | 2,000,000 | the open world's player is within the same limit |
| `[template.city-builder.players] larkmoor_folder_bytes` | 2,000,000 | Lantern Quarter's folder 1,302,647 |
| `look_structure_pixels_apart`, `look_far_ppm`, `look_mean_milli` | 64, 1,000, 499 | the open world's tolerance, unchanged |
| crates added to the agent's half, and to the players' | 0 and 0 | 0 and 0 |

Each time limit is two to five times what was measured, as the first two templates' were set, except
`city_gpu_frame_us`, which is a target the far band must reach (owner question C8).

## 6. What needs the owner's approval

| # | decision | recommendation | why |
|---|---|---|---|
| C1 | **Roads on cells of 8 m, straight, at right angles**, for this template's first version; curves and free angles later, with a game that needs them. | Yes. | The cells give the index, placement, picking and lots for nothing; the graph is a function of them (3.1). Curves need a second graph, lots that are not cells and free places for all of it. |
| C2 | **The yardstick in numbers** (4.1): the reference game 1 km and about 3,000 citizens; the reach 8 km, 100,000 citizens and 16,384 drawn cars. | Yes. | Measured inside budget at the reach (3.3, 3.5); 16,384 is the yardstick's own cap. |
| C3 | **Citizens are data, cars are drawn up to a cap**, and trips over the cap are timed, not drawn. | Yes. | 100,000 citizens cost 0.24 ms a step with the cap and 1.3 ms without (3.5). |
| C4 | **Routes by A* with a budget a step and a queue**, and lazy re-routing after an edit. | Yes. | The routes, not the cars, make the slow steps (3.5); lazy re-routing is three orders cheaper than a scan (3.4). |
| C5 | **The engine owns the network, routes, traffic, lots, growth's turn-taking and coverage; game code owns the economy** (demand, taxes, prices, what makes a lot grow). | Yes. | One reference game cannot show which formulas a second city builder would share (guardrail 2); the open world drew the same line for jobs and pay. |
| C6 | **The look of the open world** for this template, with its tolerance. | Yes. | It is built and held (Q21, Q33); a flat look for tablets would be a separate, smaller template. |
| C7 | **A camera per template**: this one rises to about 1,200 m and pitches from 30° to 60° (ADR 0030 changes for it; the other templates keep theirs). | Yes. | The engine's camera stops 115 m up (3.7). |
| C8 | **The far band and a GPU frame of 6 ms** for the 8 km city's overview, set as a target before it is built. | Yes, to be measured in E8.7 and set from the measurement if it is missed. | 14.9 ms and 1.2 GB without it; a box per building is a fifth of the triangles. |
| C9 | **The reference game's spec**, working title Larkmoor ([draft](../games/larkmoor.md)). | Yes, with the owner's changes. | 1 km, roads, three zones, a park, commuters, trucks, money; text only; done when a cold agent builds it in about an hour. |
| C10 | **The template `city-builder`, its budgets (section 5) and the order of work (section 7)**, built by Neon in its batch 4, reviewed and merged by the supervisor. | Yes. | Each piece ends in something the owner can look at and a measurement. |

## 7. Order of work

Pieces sized for Neon, the builder agent, as one batch of four runs; each ends with its measurements, a
pull request and an ADR where it decides something. "Shown" is what the owner can look at.

| piece | what | done when | shown |
|---|---|---|---|
| E8.1 | **The road graph from cells** (4.2): the `road` key of a prefab, nodes, edges and lanes derived after any step that changes a road, lanes named by cell and direction, `inspect --network`, the feature `city` in `rwgpuengine_sim` and `rwgpuengine_data`. | The graph of the 8 km map in under 6 ms; a rebuild equals itself on random edits in checking builds; corpus cases; no other template's pin moves. | a network printed as JSON and drawn |
| E8.2 | **Routes** (4.3): A*, `Step::route`, the budget a step and its queue, the hard limit on nodes searched (a new code), A* held to a Dijkstra field in checking builds. | One trip at 8 km under 200 µs; 1,000 random pairs equal to the field's cost. | `inspect --route` |
| E8.3 | **Traffic with routes** (4.4): ADR 0040's lanes made from the graph at run time, a route per car, lights, lazy re-routing, the cap. | 100,000 cars on the 8 km network under 1 ms a step; an hour of steps with no car out of its lane, through a red light or on a removed segment; a playtest removes a road under traffic and counts re-routes. | streets that re-route |
| E8.4 | **Citizens and goods** (4.5): citizens as data, trips by mode, trucks from works to shops, the counts as props. | The morning of 100,000 citizens: mean under 1 ms and slowest under 4 ms; state hashes equal natively and in wasm. | a morning, counted |
| E8.5 | **Zones, lots and growth** (4.6): the zone tools, lots of 2 x 2 cells, growth's turns with game code's demand, buildings by the district rule per lot and level, events. | A painted street grows by rule in a playtest; growth of the 8 km map under 0.1 ms a step. | a street that grows |
| E8.6 | **Coverage and the money** (4.6, 4.7): balls by road distance, land value, a park; the day's taxes and upkeep. | A park raises the land value it reaches, exactly; one day's money matches a hand count. | land value by colour |
| E8.7 | **The city's picture** (4.8): chunks from lots, the far band in the reference then the GPU, bands from the eye and from `template.toml`, the city camera, the upload budget. | The 8 km overview at 1920 x 1080 within C8's target and under 400 MB; Larkmoor's views within the tolerance natively and in a browser. | the city from 1,200 m |
| E8.8 | **The template `city-builder`**: `template.toml`, starter, AGENTS.md section, budgets table (section 5). | `rwgpu new --template city-builder` checks and its playtests pass; `cargo xtask budgets` holds its rows. | `rwgpu templates` |
| E8.9 | **Larkmoor**, the reference game, from its spec. | Its playtests pass on three systems and in wasm; both players show it within the tolerance; its budget rows measured. | the game |
| E8.10 | **The cold-agent run**, by the supervisor. | A fresh agent builds Larkmoor from its spec with the template's AGENTS.md alone in about an hour. | its record |

Neon's batch 4: run one E8.1 to E8.3, run two E8.4 to E8.6, run three E8.7, run four E8.8 and E8.9. E8.7
touches only the render side and the players and can run beside the second run.

## 8. What this changes in earlier decisions

| decision | what happens to it |
|---|---|
| ADR 0004, few dependencies | Stands: no crate added to either half. |
| ADR 0005 and 0035, determinism and `f64` | Stand. The spike shows integer cells and micrometres work as well; the engine keeps `f64` with exact operations. |
| ADR 0026, the cell index | Stands; the graph is derived as the index is and checked by being made again. |
| ADR 0027, limits on work | Stands; gains the routes' budget (a queue, not an error) and a limit on nodes searched in a step. |
| ADR 0030, the camera | Stands for the other templates; the city builder gets its own range and pitch (C7). |
| ADR 0031, placement | Stands; lots carved beside roads use it. |
| ADR 0033, templates and budgets | A third table, `[template.city-builder]`. |
| ADR 0034, game code and road fields | Stands; road fields stay for many-to-one questions; A* on the graph is new. |
| ADR 0039, districts and streaming | Stands; lots become a second source of block chunks, a fourth band is added, and the bands come from the template. |
| ADR 0040, traffic | Stands and widens: lanes from a graph made at run time, a route per car. |

## 9. Limits of this study

- **One machine, busy.** Other sessions loaded the Mac (load average up to 21), and one run of one row
  (3.9) read twice its others. No Windows, no Linux (the container engine was off), no browser frame.
- **The spike's traffic is simple**: no turn lanes, crossings without lights let cars through each other,
  trips go to random crossings, so its streets jam at densities a game would avoid. Its cost per car is
  what it measures.
- **The growth and money formulas are toys**, and the spike's town far denser than a real one.
- **The far band, the rebuild that keeps lanes by name, the upload budget and the city camera were not
  built**; their numbers are targets or anchors, said so where they appear.
- **The frames are of the open world's district buildings**, the richest the engine makes; a city
  builder's grown lots may be simpler. No GPU picture of these views was compared with the CPU reference.
- **The yardstick's caps are second hand** (a mod's wiki and a player's log), and only those two are used.
