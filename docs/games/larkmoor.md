# Larkmoor — reference game 4

> **Status, 2026-12-20.** [The game](../../examples/larkmoor) implements the
> [city-builder proposal](../proposals/city-builder.md). The owner approved K1 to K6 under Q40.
> Q44 confirms the name and approves [playing Larkmoor on Pages](https://engrmnaveed.github.io/rwgpuengine/larkmoor/).

## Run the game from this repository

```bash
cargo run --release -p larkmoor -- test examples/larkmoor
cargo run --release -p larkmoor -- serve examples/larkmoor
cargo run --release -p larkmoor -- inspect examples/larkmoor --input tests/town.toml --frame 36000 --network --json
```

[Street](../../examples/larkmoor/tests/refs/high_street.png) · [Noon](../../examples/larkmoor/tests/refs/noon.png) ·
[Night](../../examples/larkmoor/tests/refs/lamplight.png)

## Save a commute from source

Use a checkout with [checkpoint support](../decisions/0052-portable-checkpoints.md). The published
v0.3.0 game predates saves. These commands close the road at 08:00, save with traffic on the road,
inspect the town and continue to midnight. Frame numbers count from the start of the game.

```bash
cargo run --release -p larkmoor -- run examples/larkmoor --input tests/reroute.toml --frames 1201 --save out/morning.rwsave
cargo run --release -p larkmoor -- inspect examples/larkmoor --load out/morning.rwsave --entity town
cargo run --release -p larkmoor -- run examples/larkmoor --load out/morning.rwsave --frames 10800
```

- To experiment with the road open, add `--undo` to the last command. To keep that branch, use
  `--save out/alternate.rwsave`. Load the alternate file with `--redo` to reinstate the demolition.
  A new successful build replaces the redo history. Undo and redo stay at the current frame.
- In the browser open **Save & undo** or **Resume / saves**. **Save here** and **Load here** use
  a manual slot in this browser. Live input arms a separate autosave every 20 seconds. On a return visit,
  resume the protected autosave or choose to replace it. File download and import work without browser
  storage. The game pauses when you open the menu. Scripted replays use file transfer only.
- In the native window F5 and F9 save and load. F7 and F8 undo and redo. Use `--autosave FILE` for
  a separate checkpoint and `--load FILE --autosave FILE` to continue from it.
- Keep the original game and its input files. A checkpoint records inputs, so loading and undoing
  take longer as the city ages. Check [the limits](../reference/formats.md#runtime-rules) for the
  maximum size and frame. The game can keep running past them. A failed save leaves the old file intact.

## Owner choices

| # | choice | proposed |
|---|---|---|
| K1 | **What the game is:** a new town on an empty moor beside a highway: lay roads, paint zones, watch it grow, keep its money above zero. | Yes. It needs everything the template has to prove (a network the player edits, trips on it, growth, a budget) and nothing else. |
| K2 | **The size:** 128 x 128 cells of 8 m (1 x 1 km), about 3,000 citizens when the town is full. | Yes. It is the 1 km map the proposal measured (3.1, 3.5); the template's reach is eight times the side. |
| K3 | **Three zones and one service:** homes, shops, works, and a park. No power, water, police, fire, schools or transit. | Yes. Each service is the same mechanism (coverage by road distance); one proves it. |
| K4 | **No losing, no disasters.** Money below zero stops building until taxes bring it back. | Yes. The engine's users build for every age. |
| K5 | **All art is text:** buildings by the district rule per zone and level, cars, trucks and people as models written as shapes, textures by rule. | Yes. |
| K6 | **The name** "Larkmoor" and the folder `examples/larkmoor`. | Confirmed under Q44. |
| K7 | **Publishing** on the Pages site beside the other games. | Approved under Q44. |

## In one sentence

An empty moor, a highway at its edge and a little money: you lay streets, paint where homes, shops and
works may stand, and a town grows by itself, its people driving to work each morning and its trucks
carrying goods from the works to the shops, while you keep the town's money above zero.

## What it has to prove (why this game)

1. **A road network the player draws and edits**, from which the engine makes a graph, and on which cars
   find their way and find another way when a road is removed.
2. **A town that grows by rule** from zones the player paints, with demand and land value, building by
   building, nobody writing a building by hand.
3. **People and goods that move**: commuters on a morning and an evening, trucks from works to shops,
   drawn up to a cap and counted beyond it.
4. **A budget** that a player feels: roads and parks cost money each day, people and jobs pay taxes.
5. **The look of the open world** from a street and from high above, checked by an agent with no GPU.
6. **A cold agent can build it** from this page and the engine's own output, in about an hour.

## The player's view (1280 x 720 and up, landscape)

| where | what |
|---|---|
| the frame | the moor from above, at 30° to 60°; the camera rises to see all of it and comes down to a street |
| top left | `Money: 12,400` and `Day 3, 07:40` |
| top middle | `People: 1,240  Jobs: 980` and three bars: homes, shops, works wanted |
| left | the tools: Road, Bulldoze, Homes, Shops, Works, Park, and the camera's Up and Down |
| bottom middle | the hint: what just happened, or why nothing did ("Zones need a road beside them", "Not enough money for 30 road cells: 240") |
| in the world | cars and trucks on the roads, people on the pavements near the camera, lit windows at night |

## Rules

1. **Roads.** The Road tool lays a straight line of road cells from where a drag starts to where it ends,
   along a row or a column; each cell costs 8. A cell where roads meet is a crossing; where three or more
   meet, a light. The highway enters at the west edge and cannot be removed.
2. **Bulldoze** removes road cells (refunding half) or a building (its lot stays zoned). Cars on a removed
   road leave it; cars that meant to use it find another way when they reach the gap.
3. **Zones.** Homes, Shops and Works paint cells up to four deep beside a road. Painted cells become lots
   of 2 x 2 cells facing their road. Painting costs nothing; a cell not beside a road is refused with the
   hint.
4. **Growth.** The town looks at its lots in turn. An empty lot grows a building of level 1 when its zone
   is wanted and its road reaches the highway. A building rises to level 2 and 3 when its zone is still
   wanted and its land value is high enough, never sooner than a day after its last change. A building
   whose road no longer reaches the highway empties after a day.
5. **Demand.** Homes are wanted while there are more jobs than workers; shops while there are fewer shop
   jobs than a fifth of the people; works while there are fewer works jobs than two fifths. The three bars
   show it.
6. **Parks.** A park (2 x 2 cells, 400 money) raises the land value of every lot within 600 m of road from
   it, more the nearer.
7. **Citizens.** Each person lives in a home and, if there is a job, works in a shop or a works. At 07:00
   to 09:00 they leave for work and at 17:00 to 19:00 come home: on foot up to 800 m of road, else by car.
   At most 2,000 cars are on the roads at once; above that a trip is counted, not drawn.
8. **Goods.** A works makes goods; when it has a truckload, a truck takes it by road to the shop that has
   waited longest. A shop that gets no goods for two days stops rising.
9. **Money.** At midnight, taxes come in (2 for each person, 3 for each job) and upkeep goes out (1 for
   each road cell, 40 for each park). Below zero, nothing can be built until it is above again.
10. **Time.** A game hour is 10 seconds; a day is 4 minutes. Faster and paused are the HUD's buttons.

The prices, the pace and the demand are starting values. The game piece tunes them so that a town laid
out with care reaches 3,000 people in ten days and a careless one stalls, and the `town` playtest proves
it.

## Controls

- **Tools:** tap a tool, then drag or tap two endpoints on the ground (roads, zones, bulldoze) or tap (park). Everything is
  reachable by touch alone.
- **Camera:** pan with two fingers or the middle mouse button, twist to turn, pinch or use the wheel to zoom; Up and Down rise to the overview and come down
  to a street.

## The town

| part | what |
|---|---|
| the moor | 128 x 128 cells, level, grass with a brook along the south edge (water, not built on) |
| the highway | enters at the west edge, cell row 64, and runs 12 cells in: the town's way out |
| homes | level 1: cottages; level 2: terraces; level 3: flats of four floors (the district rule's row houses) |
| shops | level 1: a corner shop; 2: a row of shops with flats above; 3: a small arcade (the shops style) |
| works | level 1: a shed with a yard; 2: a workshop; 3: a works hall with a chimney (a style of the district rule, or a new one if the rule cannot make a shed) |
| parks | grass, four trees, two benches, lamps |

## The things as models

| model | notes |
|---|---|
| a car, in five colors; a truck | a body from an outline, glass, wheels, lamps that glow |
| a person, in five builds and colors | the skinned walker of the open world |
| tree, bench, lamp | street furniture; the lamp gives light |
| the buildings | made by rule from their lot, zone and level, not written one by one |

## What the engine has, and what this game pulls

| already there | used for |
|---|---|
| cells, the cell index, placement rules, picking by tap (the grid builder) | roads, lots, tools |
| the look, its tolerance, the sound list, skinned people (the open world) | how it looks and sounds |
| the district's building rule, streaming in bands (ADR 0039) | buildings and their meshes |
| lane traffic and lights (ADR 0040) | the cars |
| game code in Rust (ADR 0034), playtests, the event log, the CPU reference | demand, money, the HUD, checks |

| new, pulled by this game | why it cannot be done without |
|---|---|
| the road graph from cells (proposal 4.2) | cars need crossings and segments, not cells |
| routes with a budget a step (4.3) | commuters go everywhere |
| traffic with routes and lazy re-routing (4.4) | Bulldoze under traffic |
| citizens and goods as trips (4.5) | the morning, the trucks |
| zones, lots and growth (4.6) | a town nobody draws |
| coverage by road distance (4.6) | the park |
| the city's picture: the far band, the city camera (4.8) | the overview |

Not pulled, so not built: curved roads, avenues with more lanes, buses and trains, power, water, services
other than a park, disasters, terrain with hills, saving a town, a second map.

## Playtests (all must pass in CI)

- `roads`: lay two streets that cross and one dead end; the network has the right crossings and segments
  (`inspect --network`); money falls by 8 a cell; a light stands at the crossing.
- `zone_grow`: paint homes beside a street and works beside another; within two days houses and a shed
  stand; homes painted away from a road are refused with the hint.
- `commute`: a morning on a small town: everyone with a job is at work by 10:00; cars counted at 08:00
  within a range; nobody who lives within 800 m drove.
- `reroute`: remove a street that cars are driving on at 08:00; the cars on it leave it, the others reach
  work by another way; the event log names the re-routes.
- `goods`: a works and a shop joined by a street: a truck carries a load within a day; a shop cut off from
  every works stops rising after two days.
- `money`: one day's taxes and upkeep equal a count by hand; at zero, a road is refused for money.
- `park`: a park raises the land value of the lots it reaches and not of the lots beyond 600 m.
- `overview`: the town at noon from a street and from the overview, and at 22:00 from the overview: three
  reference pictures from the CPU reference.
- `town`: ten days of a scripted town, to 3,000 people and positive money. This is also the scene the
  budgets measure.

## Done when

- The nine playtests pass on the three systems and in wasm, and both players show Larkmoor within the
  template's tolerance from a street and from the overview.
- Measured on the finished game and written into the template's budget rows: loading, a step of `town`,
  a CPU reference frame and a GPU frame of the overview natively and in a browser, memory on the GPU, the
  exported folder's size.
- State hashes of `town` are equal natively on three systems and in the web build.
- **A cold-agent run:** a fresh agent, an empty folder, `rwgpu new --template city-builder` and this page
  from "In one sentence" to "The things as models". It passes if every rule is supported, `rwgpu check`
  is clean, its own playtests pass, its pictures read as a small town on a moor, and it took about an hour.

## Implementation

- [Residents and freight](../decisions/0049-city-population.md) use the road graph. A first household
  starts demand. Half the residents can work. Homes and works start with four places and shops with
  two, doubling each level.
- [Growth and parks](../decisions/0050-zones-growth-and-park-coverage.md) run on the game clock.
  A building permit is available per zone per game minute. The treasury starts at 4,800.
- [City rendering](../decisions/0051-city-blocks-and-far-buildings.md) is held to the CPU reference.
  The three PNGs are half-width previews with full-frame hashes embedded in them.
