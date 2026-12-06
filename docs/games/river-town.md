# River Town — reference game 2 (spec)

> **Status: approved by the owner on 2026-11-28**, with the four choices below as recommended. **Built** as
> `examples/river_town` on 2026-11-30 (piece 6.4): what was read into this page is under
> [As built](#as-built-step-6-piece-4-2026-11-30). Step 6 of the
> [3D proposal](../proposals/3d-architecture.md#7-order-of-work): "shapes as text and the town reference
> game". Source of truth for what the game is; `examples/river_town` is the build. Original design.
> [Tiny Town](tiny-town.md) stays as it is.

## Decided by the owner

| # | choice | decided |
|---|---|---|
| T1 | **What the game is:** a planning builder for ages 10 and up, in three stages (below). | Yes. It is the seed of the city-builder template and of the strategy games in the direction. |
| T2 | **Buildings turn** in quarter turns, chosen with a Turn button. | Yes. Turning is part of the 3D world model the proposal fixed (4.3), and bridges, mills and every later vehicle need it. |
| T3 | **People and carts are not in step 6.** They come in step 7, written in Rust, in this same town. | Yes. Walking along roads needs path finding, which data rules cannot express (decision D4): it is step 7's test. One game grows over two steps. |
| T4 | **The name** "River Town" and the folder `examples/river_town`. | Yes, as a working title. |
| T5 | **Publishing:** add it to the Pages site next to Tiny Town. | Not decided: asked again at the end of step 6, with the page to look at. |

## In one sentence

A river valley where the player lays roads and builds houses, farms, a mill, a market and a town hall, stage
by stage, within a budget of coins, under rules that make the plan matter: everything needs a road, the mill
needs the river, and the far bank needs a bridge.

## What it has to prove (why this game)

1. **Shapes as text:** a town an agent can write, check and verify in a picture, with no art files.
2. **A map larger than the screen:** playable only with the camera, natively, in a browser and by touch.
3. **Rules of a builder beyond Tiny Town:** placement that depends on what is next to a cell.
4. **A cold agent can build it** from this page and the engine's own output.
5. **A stage for step 7:** roads and buildings that people will later walk between.

## The player's view (960 × 540, landscape)

| where | what |
|---|---|
| top left | `Coins: 40`, the chosen tool and its facing; under it the hint: why the last tap built nothing |
| top right | the charter: the stage's name and its job card, e.g. `Hamlet` / `Houses 2/4` / `Well 0/1` / `Farm 0/1` |
| middle | the valley, about 40 × 28 cells: grass, a river three cells wide, meadow on the far bank, rock |
| above the toolbar | the banner: what the stage asks; "The hamlet is ready!", then "River Town is a village!", at the end "River Town is a town!" |
| bottom | the toolbar: `Road 1`, `House 4`, `Well 3`, `Farm 8`, `Tree 1`, later `Mill 12`, `Market 15`, `Bridge 3`, `Workshop 8`, `Hall 25`; then `Turn` and `Clear` |

## Rules

1. Tap a button to choose a tool. `Turn` turns the tool a quarter turn; the toolbar shows the facing.
2. Tap a ground cell to build there. A building covers its footprint from the tapped cell, turned by the
   tool's facing: house 2 × 2, farm 3 × 3, workshop 2 × 3, mill 2 × 2, market 3 × 3, hall 3 × 3; road, well,
   tree and bridge one cell.
3. A building appears only if it fits (inside the valley, every cell free and of a terrain it may stand on)
   and the player can pay. In addition:
   - every building except a road, a tree and a bridge must **touch a road** (a cell beside its footprint);
   - the **mill** must touch the river;
   - a **bridge** stands only on the river, and must touch a road or another bridge;
   - the **hall** stands only on the meadow of the far bank.
   Otherwise nothing is built or paid, and the hint says why: "Build next to a road!", "The mill needs the
   river!", "A bridge goes on the river!", "A market needs 15 coins".
4. `Clear`, then a tap on a building, removes it and returns its coins.
5. **The charter has three stages.** Completing a stage's job card pays the next stage's coins, unlocks its
   tools and changes the banner. A stage, once reached, is kept.

| stage | job card (totals) | coins | unlocks |
|---|---|---|---|
| Hamlet | 4 houses, 1 well, 1 farm | 40 at the start | — |
| Village | 8 houses, a mill, a market, a bridge to the far bank | + 70 | Mill, Market, Bridge |
| Town | 16 houses, 3 farms, 2 workshops, the hall, 6 trees | + 110 | Workshop, Hall |

The prices and coins are starting values. The game piece tunes them so the charter can be completed with a
little to spare, and the `town` playtest proves it. There is no losing and no timer.

## Controls

- **Build:** tap (a click). No dragging to build.
- **Camera:** drag pans, pinch or wheel zooms, two buttons turn the view a quarter turn, one switches between
  the isometric and the perspective view. Every camera move must be reachable by touch alone; keys as in
  `rwgpu help play`. The camera's center stays over the valley.

## The buildings as shapes

Each is a prefab with a `[[shape]]` list (proposal 4.5), a few flat colors, no textures.

| prefab | shapes |
|---|---|
| road | a flat box, one cell |
| tree | cylinder (trunk), cone (crown) |
| well | cylinder (wall), a small roof on two boxes |
| house | box, gable roof, box (chimney) |
| farm | box and gable roof (barn), flat boxes in rows (the field) |
| mill | box, gable roof, cylinder and cone (the tower) |
| market | flat box (floor), four boxes (posts), wedges (awnings) |
| workshop | box, wedge (lean-to roof), cylinder (chimney) |
| bridge | flat box (deck), two wedges (ramps), boxes (rails) |
| hall | box, gable roof, box and cone (the tower with its spire) |

**The shape set this pulls: box, roof, wedge, cylinder, cone.** The proposal also named a prism and an
extruded outline; this town does not need them, so they are not built in step 6.

## What the engine has, and what this game pulls

| already there | used for |
|---|---|
| ground maps with terrains, ground taps, `spawn` with `footprint` and `cost`, `refused` with reasons | building, paying, the hints |
| props, `when` with `at_least`, `actions` lists, `counts`, `enable` / `disable` | the charter's stages, unlocking tools, the job card, Clear |
| `label`, `screen_pos` | the HUD and the toolbar |
| the camera as state, `[[input]] camera`, both players' camera input | a map larger than the screen; playtests that tap after a turn |

| new, pulled by this game | why it cannot be done without |
|---|---|
| **`[[shape]]` in prefabs**: box, roof, wedge, cylinder, cone; drawn by the reference renderer first, then by wgpu, named in the frame report, checked by `rwgpu check` | the point of step 6 |
| **`turn`** on an entity, in quarter turns, and on `spawn` from a prop (the tool's facing); footprints turn with it | T2: bridges across a river in either direction, a mill facing the water, a street of houses facing the road |
| **placement by neighbours and terrain**, on a prefab: `place = { on = ["river"], touching = ["road", "bridge"] }`, with a refusal reason for each | rules 3: without it a builder has no planning in it |
| **the camera stays over the ground**, and every camera move by touch | a player on a tablet must not lose the town or be unable to turn it |

Not pulled, so not built: terrain height, curved roads, lights and shadows beyond today's shading, mesh
import, sound, saving a town, income over time (a timer is outside the data rules: step 7).

## Playtests (all must pass in CI)

- `hamlet`: stage 1 from the first tap until its card is complete, the Village's coins are paid and its
  tools are unlocked; a reference image.
- `needs`: every refusal of rule 3 and its hint: no road beside it, the mill away from the river, a bridge on
  grass, the hall on the near bank, too few coins. Nothing is built or paid.
- `village`: the bridge and the mill, with a pan and a quarter turn of the camera before the taps on the far
  bank; a reference image in perspective.
- `turn_and_clear`: a workshop built in both directions, cleared, its coins returned, built again.
- `town`: the whole charter, to "River Town is a town!"; reference images in both views. This is also the
  scene the budgets measure.

## Done when

- The five playtests pass on the three systems, and both players show the town within the pixel limit.
- `cargo xtask gpu` holds every shape to the reference under an isometric and a perspective camera, with
  random scenes of shapes.
- Measured on the finished town and written into the budgets' report: loading and checking, one step, a
  reference frame at 960 × 540, a GPU frame, the exported folder's size. No budget limit is raised.
- **Cold-agent run 10:** a fresh agent, an empty folder, `rwgpu new` and this page from "In one sentence" to
  "Controls". It passes if every rule is supported, `rwgpu check` is clean, its own playtests pass and its
  picture reads as a town. Time, tool calls, connections and what it stumbled on are reported as before.
  **Run on 2026-11-30: PASS** ([record](../experiments/2026-11-30-cold-agent-10.md)). In 25 min 55 s and 79
  tool calls it built every rule, with 72 connections, 4 playtests and a picture that reads as a town; it
  read the bridge job as three bridge cells, as the build here does, and said so on the screen. Its
  playtests notice 82 of 158 changes to its rules; what it stumbled on was fixed in the docs.

## Pieces and agents

| piece | what | agent |
|---|---|---|
| 6.1 | shapes as text and quarter turns, through the reference renderer, wgpu, the check and the frame report; the ten prefabs above as a catalog scene with reference images | **Fable 5.2 Extra** (needs the owner's yes) |
| 6.2 | the camera over the ground, and every camera move by touch | Opus 5.5 Extra, beside 6.1 (other files) |
| 6.3 | placement by neighbours and terrain | Opus 5.5 Extra, after 6.1 (turned footprints) |
| 6.4 | the game, its map, its five playtests, the measurements | Opus 5.5 Extra |
| 6.5 | cold-agent run 10 and what it found | Opus 5.5 Extra |

## As built (step 6, piece 4, 2026-11-30)

The game is `examples/river_town`: the valley is its main scene, `scenes/valley.toml`, with no Rust code.
The catalog (`scenes/catalog.toml`) and the rule-3 valley (`scenes/rules.toml`) stay, each with its own
playtest. The playtests: `hamlet`, `needs`, `village`, `turn_and_clear`, `town`, `charter` and `catalog`.
`town` is the clean playthrough the budgets measure (every tap builds); `charter` reads the rules one at a
time (see "What the playtests pin" below).

**The map**, 40 × 28 cells (row y, cell x). The river runs along x, three cells wide (y = 17 to 19), right
across the valley. The near bank (y up to 16) is grass, with rock along the north edge and a rocky knoll
toward the east; the far bank (y from 20) is meadow, with rock in its far corners. Rock is a fourth
terrain, `build = false`: nothing stands on it. The camera starts over the near bank at (18, 11), so the
valley is larger than the screen in both views and the river and the far bank are reached by panning.

**The player's view**, at 960 × 540:

| where | as built |
|---|---|
| top left | `Coins: 40` and `Tool: road, facing 0`; under it the hint |
| top right | the job card of the stage reached: `Hamlet` / `Houses 0/4` / `Well   0/1` / `Farm   0/1`, then the Village's and the Town's |
| above the toolbar | the banner |
| bottom | the toolbar in two rows of six: `Road 1`, `House 4`, `Well 3`, `Farm 8`, `Tree 1`, `Turn 0` / `Mill 12`, `Market 15`, `Bridge 3`, `Workshop 8`, `Hall 25`, `Clear`. The Turn button shows the facing too. A later stage's tools are not shown until the stage is reached. The bar behind the buttons takes a tap that misses them, so it builds nothing |

**What was read into the spec** (none needs anything new from the engine; all but the bridge keep the
spec's meaning exactly):

- **The job card shows `2/4`:** each stage's card is a HUD entity of its own with `counts` for its
  prefabs and the totals written in its label (`Houses {houses}/4`). The card of the stage reached is
  shown; the others are disabled and keep counting.
- **"A bridge to the far bank"** is `Bridge n/3` on the Village's card: **the job counts bridge cells.**
  The river is three cells wide wherever a bridge can cross it, measured straight across: it runs
  straight along x through the whole valley, river on y = 17, 18 and 19 of every column, so 3 is always
  the length of one crossing. **Three cells along one bank also count;** no playtest does that (`village`
  and `town` build the three straight across, then build on the far bank beyond them). The card says
  `Bridge n/3`, and no hint or banner says a crossing was checked. **The exact check, the far bank reached
  from the near bank along roads and bridges, is step 7's:** the same path question the walkers need (T3:
  path finding is not a data rule). The spec's rule 3 asks neither that roads connect nor that the far
  bank be reached. Proposed by the supervisor and confirmed by the owner on 2026-11-30, answering "Keep the
  bridge job as three bridge cells until step 7?" with "Yes, keep it"; reversible: one card and one rule
  change when step 7 can ask the path question.
- **Tools that come later** start disabled and are enabled when their stage is reached.
- **The banner** says what the first stage asks ("Build the hamlet: 4 houses, a well and a farm"), then
  each stage reached, as the spec quotes them: "The hamlet is ready!", "River Town is a village!", "River
  Town is a town!". What the next stage asks is on its card.
- **A stage, once reached, is kept:** a `stage` prop that only goes up, and each card's completion asks for
  `stage` equal to its own. Clearing a building later takes nothing back, and reaching the count again
  gives nothing twice: `turn_and_clear` clears a house in the Town stage (seven, below the Village's eight)
  and builds it again; the Town's card and tools stay, and only the house's 4 coins are paid, not the
  Town's 110 again. `charter` clears and builds again in every stage, and a stage is never given twice.
- **Completing a card** pays the next stage's coins, shows its tools and its card and changes the banner,
  in one connection on the card's `changed`. The Town stage pays nothing more: the town is done.
- **The hints:** rule 3's as `scenes/rules.toml` gives them ("Build next to a road!", "The mill needs the
  river!", "A bridge goes on the river!", "The hall goes on the meadow!", "No room there!", "The hall needs
  25 coins"), and for the rest: "Not on the water or the rocks!" for any other building on a terrain it
  may not stand on, "It does not fit in the valley!" past the edge, "A market needs 15 coins" for every
  tool's price, and "No room there!" for a tap on a building with any tool but Clear. A bridge that touches
  neither a road nor a bridge says "Build next to a road!", as in `rules.toml`.
- **The facing** is 0, 90, 180 or 270: after 270 a tap of Turn goes back to 0.
- **The Road tool is chosen at the start**, since everything else needs a road beside it.

**Prices and coins: the spec's starting values, unchanged.** The `town` playtest's plan pays 35 of the
hamlet's 40 coins (5 left), 62 of the village's 75 (13 left) and 107 of the town's 123, and ends with
**16 of 220 coins to spare**: 174 for the buildings, 30 for roads. The plan is careful but not the
cheapest; a player who lays half again as many roads still finishes, and Clear gives every coin back, so a
mistake costs nothing. Less pay per stage would leave a first plan short in the Town stage; more would make
the coins not matter.

**Measured on the finished town** (the `town` playtest; an Apple M5 Pro; rows of `cargo xtask budgets` and
`cargo xtask gpu`):

| what | measured | budget row (limit) |
|---|---|---|
| loading and checking, as `rwgpu check` does once the files are read | 1.7 ms | `time.river_town_check_us` (6,000 µs) |
| one step: the slowest of the `town` playtest, a tap picked against the picture included | 0.14 ms | `time.river_town_step_us` (1,000 µs) |
| a reference frame at 960 × 540, the pixels and the frame report | 3.5 ms | `time.river_town_frame_us` (10,000 µs) |
| a GPU frame at 960 × 540, until the GPU has finished it | 0.31 ms | `players.river_town_gpu_frame_us` (2,000 µs, on a real GPU) |
| the folder `rwgpu export web` writes, with the WebGPU player | 951,355 bytes: the player 848,376, the game 102,979 | `players.river_town_folder_bytes` (1,600,000) |

Both players show the town within the pixel limit: of River Town's pictures, the GPU draws one a pixel
apart from the reference and the rest the same (the limit is 24); the native player replays its seven
playtests to the engine's state, 0 pixels apart; and a headless Chrome plays all 18 example playtests, River
Town's seven among them, to the engine's state on WebGPU and on the CPU. No budget limit was raised.

**What the playtests pin.** Each rule above was changed in a copy of `scenes/valley.toml`, one change at a
time, and the playtests run: 133 changes (every hint, every price and its hint, every refund, every job's
total one lower and left out, each stage's test, each tool and card shown, the banner, Turn, the hint
cleared, the start), and each one fails at least one playtest. `charter` does most of it: each stage's
card completed one job at a time from "all but this one" (Clear one copy of a job, build the missing one,
the stage stays), so every total is read just below itself; every refund in coins; rule 3's refusals and
hints on the valley; and, with the coins spent to 0, every tool's price and its hint. **Unguarded:** what
the pictures alone pin (the HUD's places and colors, the camera's start) and the HUD's panels taking a tap
(no playtest taps them; the bar behind the toolbar is pinned).

## As built: people and carts (piece E6, 2026-12-06)

Choice T3's people and carts are game code in Rust ([ADR 0034](../decisions/0034-game-code-in-rust.md)):
`examples/river_town` is also a crate (`Cargo.toml`, `src/lib.rs`), played by its own command
(`cargo run -p river_town -- test examples/river_town`) and its own players (`players/river_town_player`).

- **Where:** `scenes/streets.toml`, a corner of the town already built (22 × 14 cells: five houses on the
  main street, two on the far bank over a bridge of three cells, a farm, a mill by the river, a market, a
  workshop, a house by a road that joins nothing, two carts). A tap on the grass beside a road builds a
  house. The scene names the five systems; **the valley names none**, so it plays as data alone and its
  seven playtests keep their state hashes.
- **The rules, in five systems:** *settle* gives a house beside a road one person, who works at the farm,
  mill, market or workshop with the fewest workers that the roads reach from its door (the lone house
  says `no_work`); *walkers* walk each person along roads and bridges to work (a cell every 10 steps), a
  shift of 420 steps inside, home, a rest of 240; *carts* shuttle a full load of 3 grain from the farm to
  the mill and 3 flour from the mill to the market (a cell every 15 steps); *work* grows grain, grinds it
  and sells flour while someone works inside; *tally* shows the numbers.
- **Playtests:** `streets` (the day: settling, the bridge, the shift, the carts, the first sale; a picture)
  and `streets_build` (a house built while the town lives; a tap that builds nothing); unit tests in
  `src/tests.rs`. Both players draw the streets within the pixel limit (0 apart).
- **Not done, for the owner:** people in the valley itself. T3 says "in this same town"; running the
  systems in the valley changes every valley playtest's state hash and pictures, and walkers on the roads
  may take taps that the playtests aim past them. The road network can now also check the village's job
  "a bridge to the far bank" exactly (the far bank reached from the near bank along roads and bridges), a
  change to the valley's rules that waits for the same decision.

