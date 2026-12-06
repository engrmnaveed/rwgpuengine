# Proposal: the open-world template (piece E5) — for the owner's approval

> Status: **proposed on 2026-11-30, approved by the owner on 2026-12-06**, point by point (section 6;
> decisions Q21 and Q26 to Q33 in [the open questions](../open-questions.md), where Q30 changes two of
> section 5's rows). Nothing here is built yet. It is the study the owner asked for when they
> put full 3D games with good-looking graphics in the engine's reach: measured spikes, one proposed
> architecture, a template with its budgets, the draft spec of its reference game and an order of work.
> The spike code is in [open-world/spikes/](open-world/spikes/README.md), so every number can be measured
> again; each table names the spike and the command. Numbers are from an Apple M5 Pro on 2026-11-30 between
> 18:36 and 19:22, with a load average of 1.4 to 4, unless they say otherwise. The eight points that need
> the owner's approval are in section 6.

## 1. The proposal in one page

**Keep the two halves and the one list. Add a second kind of place, a look, and a second kind of check.**

```text
 text files ─► checks ─► deterministic simulation ─► RENDER LIST ─┬─► CPU reference ─► structure: exact, as today
 (scenes, models as        (cells AND free places, owned  (things,   │   (no GPU)        look: the same bytes on
  shapes, a district,       physics on the ground plane,   materials,│                   every machine
  game code in Rust)        traffic on the road network)   the light)│
                                                                     └─► wgpu ─► structure: held to the reference by a count of pixels
                                                                         (players)  look: held to the reference by a declared tolerance
```

1. **A game off the grid costs the engine little.** A district of 393,540 triangles with textures, a sun
   with shadows, a sky, 300 lamps at night and fog draws in 0.6 to 0.8 ms at 1280 x 720 and 0.75 to 1.03 ms
   at 1920 x 1080; in a browser on WebGPU in 1.0 to 2.0 ms. A city of 6.2 million triangles draws in 4.2 ms
   with nothing culled by distance. It needs no new dependency.
2. **What decides "good-looking" is where the models come from, and text wins.** A cold agent wrote a car, a
   house, a tree, a lamp and a person as shapes in 9 minutes; fetching five open-licence models took another
   agent 14 minutes and gave a toy set by one author; a generator with no account gave three unusable blobs.
3. **Structure stays exact. The look becomes exact too, on the CPU, and close on the GPU.** A CPU reference
   built from exact operations draws the look with the same bytes on four machines. Three GPUs and a
   browser each stay within 2 to 8 levels of it on 99.9 % of pixels, and none equals another. So the agent's
   loop keeps its exact pictures with no GPU, and the players are held to them by a tolerance a template
   declares (the owner's question Q21).
4. **Movement is owned and simple, and deterministic on every target tried.** A car and a walker with
   collisions reach the same state hash after 10,000 steps on arm64 and x86-64 (macOS, Linux, Windows) and
   wasm32, on fixed point, `f32` and `f64` alike; so does the rented library Rapier, at twice the step time
   and nine times the web bytes.
5. **A city is text and a rule.** A block is made from the plan and its own two numbers in 0.06 ms; the
   simulation holds a city of 19.5 square km whole in 1.7 MB while its pictures stream in under 52 MB.
6. **Game code in Rust rebuilds in 0.13 to 0.29 s after an edit**, natively and for the web, on the
   interface the engine already has.

![The spike's district at dusk, drawn by wgpu with the models a cold agent wrote](open-world/pictures/district-street-dusk.jpg)

The picture is the spike's own district, not a game: every model in it is text, and the car, the lamp, the
tree and the people are the ones a cold agent wrote in asset run A. Day, night, the view from a roof and the
CPU reference's frame are in [open-world/pictures/](open-world/pictures/).

## 2. What the owner has decided (the frame for this study)

The engine is agent-native, and the table "What agent-native means" in the [vision](../vision.md) holds
for every template. 3D on the GPU through wgpu, native and web from the start, phones and tablets
reachable, no bending for older systems. A budget belongs to a template. Templates are a concept of the
engine. Reference games drive every feature. Own the architecture, rent the commodity parts.

The two games the owner named are a yardstick for quality and scope and nothing more. The reference game
is an original game: its own city, name, people, vehicles and art.

## 3. Measurements

### 3.1 What a frame of a district costs

`spikes/frame`, wgpu 30.0.2: `cargo run --release -- OUT_DIR`. A district of 6 by 5 blocks (545 x 358 m):
393,540 triangles, of which 163,868 are the still world in 31 chunks and the rest are 2,146 copies of 11
models (parked cars, people in five parts); 75 materials, 16 textures of 512 x 512 made by rule, 300 lamps.
The time is from encoding the frame until the GPU has finished it, the median of 60 frames, three runs.

| | 1280 x 720 | 1920 x 1080 |
|---|---|---|
| everything on, 1 sample | 0.61 to 0.82 ms | 0.75 to 1.03 ms |
| everything on, 4 samples (anti-aliased) | 0.63 to 0.74 ms | 0.82 to 1.06 ms |
| the same with 8x anisotropic filtering | 0.62 to 0.74 ms | 0.83 to 1.07 ms |
| without shadows | 0.30 to 0.43 ms | 0.39 to 0.53 ms |
| without textures, or lamps, or fog | within 0.06 ms of everything on | within 0.14 ms |
| bare (one light, flat colors) | 0.29 to 0.33 ms | 0.39 to 0.43 ms |
| the same frames in headless Chrome 158 on WebGPU (`node web/run.mjs`) | 1.0 to 1.7 ms | 1.2 to 2.0 ms |

- **What is drawn:** 25 to 43 draw calls and 300,000 to 394,000 triangles in view, plus 52 to 61 draws of
  633,000 to 678,000 triangles into two shadow maps of 2048 x 2048.
- **Shadows are half the frame.** Everything else is inside the noise of the measurement.
- **Held on the GPU:** meshes 12.3 MB, textures 22.4 MB, shadow maps 33.6 MB, the frame's own targets
  11.1 MB at 1280 x 720 (33.2 MB with 4 samples) and 24.9 MB at 1920 x 1080 (74.6 MB).
- **Starting up:** a device in 78 ms, the district built in 3 ms, the textures made in 55 ms, the renderer
  and its first frame in 0.2 to 0.3 s the first time (shaders) and 23 to 33 ms after.
- **What it adds to the web download:** the spike's whole module is 302,025 bytes (124,480 gzipped) with
  58,022 bytes of glue; the earlier study's module that drew flat boxes was 116,791.
- **Headroom** (`SPIKE_BLOCKS=12x10` and `24x20`, 1920 x 1080, nothing culled by distance): 1.55 million
  triangles with 8,179 moving copies in 1.5 to 1.7 ms (one of six rows read 2.5); 6.18 million triangles with 32,834 copies and 4,800
  lamps in 4.0 to 4.3 ms, holding 191.5 MB of mesh. With the denser models of asset run A
  (`SPIKE_KIT=../../records/text-models`) the district is 1.23 million triangles and draws in 1.2 to 1.7 ms
  at 1280 x 720.
- **On GitHub's runners** (the workflow `open-world-probe`, run 46432244441, one sample): Mesa lavapipe 160
  to 191 ms a frame, WARP 480 to 700 ms, Apple's virtual GPU 1.5 to 3.3 ms.

### 3.2 Structure and look, apart (the measurement Q21 asked for)

`spikes/shared/src/refcpu.rs` is a CPU reference in two layers. **Structure** is which thing owns each
pixel: corners projected in double precision, snapped to 1/256 of a pixel, filled with whole-number edge
tests, as the engine's reference renderer does. **Look** is the color: textures, the sun, shadows, lamps,
fog, a filmic curve, all from `+ - * /` and `sqrt` only. The GPU's shader is the same formulas written
again. `frame` draws each frame both ways at 1280 x 720 (921,600 pixels) and compares.

**The CPU reference is the same bytes everywhere.** Six pictures (three cameras, day and night) and their
maps of owners have the same hashes on the M5 Pro, on GitHub's arm64 macOS runner and on its x86-64 Linux
and Windows runners (`ow district shot`; street by day: picture `d2fe4302686143b5`, owners
`01252335ecbbbac6`). A frame takes 216 to 249 ms here on one thread, 327 to 599 ms on the runners.

**Structure: the GPU's owners against the reference's**, pixels that differ, all of them on an edge:

| adapter | street | corner | roof |
|---|---|---|---|
| Apple M5 Pro, Metal | 3 | 1 | 38 |
| WARP, Direct3D 12 (Windows runner) | 5 | 1 | 38 |
| Mesa lavapipe, Vulkan (Linux runner) | 3 | 1 | 14 |

**Look: each GPU's picture against the reference's**, everything on, over the six pictures:

| adapter | pixels identical | 99 % of pixels within | 99.9 % within | mean difference | more than 8 levels apart, away from an edge |
|---|---|---|---|---|---|
| Apple M5 Pro, Metal | 89.3 to 94.3 % | 1 to 2 levels of 255 | 2 to 6 | 0.03 to 0.08 | 15 to 318 pixels |
| the same GPU through Chrome (street, day) | 92.3 % | 1 | 3 | 0.04 | 21 |
| WARP | 92.9 to 97.0 % | 1 | 1 to 3 | 0.02 to 0.04 | 5 to 18 |
| Mesa lavapipe | 65.9 to 83.9 % | 1 to 4 | 4 to 8 | 0.09 to 0.25 | 21 to 491 |

**Look: one GPU against another** (`ow diff`, four pictures):

| pair | pixels identical | 99.9 % within |
|---|---|---|
| M5 Pro natively, twice, and on a second renderer | 100 %, the same bytes | 0 |
| M5 Pro natively against the same GPU through Chrome | 99.84 % | 1 |
| M5 Pro against WARP | 89.0 to 94.4 % | 2 to 6 |
| M5 Pro against lavapipe | 65.1 to 75.2 % | 4 to 9 |
| WARP against lavapipe | 65.8 to 76.1 % | 4 to 5 |

- **Which feature costs the exactness** (street by day, M5 Pro): bare, 99.93 % of pixels identical to the
  reference; with shadows 99.95 %; with textures 91.91 %. Filtered textures are where a GPU rounds its own
  way, by one level. Shadows differ in a few dozen pixels on their edges.
- **Two faces in one plane stay undefined**, as [ADR 0021](../decisions/0021-wgpu-renderer-held-to-the-reference.md)
  found. When neighbouring roofs of the spike overlapped in one plane, 2,007 owners differed and 506 of them
  were not on an edge. With the overlap removed from the scene: 38.
- **One adapter draws the frame wrongly.** On GitHub's macOS runner (Apple Paravirtual device) two thirds
  of the pixels have another owner than the reference's (615,476 of 921,600 on the street), and it draws
  the same wrong frame every time. The M5 Pro, WARP and lavapipe draw it right. The flat boxes of the
  earlier study were identical on that runner. Section 9 says what was tried and what it points to.

![The same street drawn by the CPU reference, with no GPU](open-world/pictures/cpu-reference-street-day.jpg)

### 3.3 Where models and textures come from: three ways, three cold agents

Each way was given to a fresh subagent (Claude Fable 5.2) with the spike's command `ow` (check a model,
say what it is made of, draw it with no GPU), its help text and one example: make a car, a house, a tree, a
street lamp and a person. The records, with every source and licence, are in
[open-world/records/](open-world/records/README.md). Time is working time; a usage limit paused all three
for three hours and the pause is taken out.

| | A: written as text | B: open-licence files (glTF) | C: generated by a model, no account |
|---|---|---|---|
| got | 5 of 5 | 5 of 5 | 3 of 5, then a quota refused |
| working time | 8 min 56 s | about 14 min | 4 min of requests, in a run of 13.5 min with its desk study |
| tool calls | 64 | 113 | 95 |
| context at the end | 148,154 tokens | 198,609 tokens | 187,862 tokens |
| pictures drawn to get there | 19 | 34 | 9 |
| triangles: car, house, tree, lamp, person | 848, 1,080, 1,360, 546, 1,008 | 2,088, 1,731, 226, 92, 72 | 101,884, 172,572, 100,620, none, none |
| textures | none of their own: 16 made by rule, shared | 5 files (four 512 x 512, one 1024 x 1024) | none: a color per corner |
| bytes in the project | 21,595 of text | 551,782 used, of 40,747,670 downloaded | 7,504,228 |
| mesh on the GPU | 316,744 bytes | 337,748 bytes, and the textures | 12,001,472 bytes |
| what it looks like | reads as the five things, one style | a toy set by one author, unreal sizes | blobs; no windows, no doors |

![Five things three ways: written as text, open-licence files, generated](open-world/pictures/assets-three-ways.jpg)

- **Text was the fastest and the best fit.** What cost the agent most: no way to say "the same again" (45
  of the house's 62 shapes are windows written out one by one); arithmetic in place of modelling (an outline
  in fractions of its box, a turned shape written as an unturned box); and round kinds that only make balls.
- **Import was mostly a search.** Finding a source a program can fetch from took 40 % of the time: one
  site's download answered 403, another links only to a file-sharing folder, a third has scans of 150,000 to
  17 million triangles and no house or person. All five came from one author's kits in the end, and the
  five files used are 1.5 % of the bytes downloaded.
- **Generation with no account is three models a day, and not game-ready.** The one text-to-3D demo that
  answered a plain request gave over 100,000 triangles each with no texture, then: "You have exceeded your
  ZeroGPU quota". With a paid key the five things cost about 1 to 4 US dollars at the published prices the
  run read (its record has the table and the addresses); every such service needs an account.

### 3.4 Movement off the grid, and physics

`spikes/motion` is owned physics on the ground plane in 250 lines: a car is a box that drives, a walker is
a circle, buildings are boxes and posts are circles, a grid of cells answers "who is near". It is written
once over a trait and run on three kinds of number. `spikes/motion_rapier` is the same district and the
same drivers' wishes in Rapier 0.36.1 with `enhanced-determinism`. 10,000 steps each, `cargo run --release`.

| | fixed point Q16.16 | `f32`, exact operations | `f64`, exact operations | Rapier 0.36.1, `f32` |
|---|---|---|---|---|
| a step, 1 car and 1 walker | 5.5 to 6.2 µs | 5.3 µs | 5.3 µs | 3.4 µs |
| a step, 50 and 50 | 34 µs | 28 µs | 27 µs | 67 µs |
| a step, 500 and 500 (a town of 12 by 10 blocks) | 374 µs | 291 µs | 277 µs | 753 µs |
| the same in wasm32 under Node 26 (`node hashes.mjs`) | 443 µs | 331 µs | 359 µs | 1,917 µs |
| the same state hash on every target | yes, 3 of 3 scenes | yes | yes | yes |
| crates added | 0 | 0 | 0 | 43 packages in its lock file, 4 of them proc macros |
| wasm module, built size-first | 148,139 bytes (65,848 gzipped), all three types and traffic together | | | 1,380,388 bytes (515,389 gzipped) |

- **Targets:** arm64 macOS (the M5 Pro and GitHub's runner), x86-64 macOS under Rosetta 2, x86-64 Linux
  (Docker here, and GitHub's runner on real hardware), x86-64 Windows (GitHub's runner), wasm32 under Node.
  All 15 hashes are equal on all of them (`motion --hashes`, `motion_rapier --hashes`; fixed point:
  `cfcd73c82df1d73d`, `13579fce30f7e6f1`, `2e6cb929d90f46e0`).
- **Each kind of number disagrees with the others**, as it must: a different rounding sends a different
  car into a different wall. Within one kind every target agrees.
- **What the owned code is:** it drives, collides, slides along walls and takes its height from the
  ground. It has no suspension and nothing tumbles or stacks. Rapier's scene pushes boxes with forces; its
  own vehicle controller was not tried.

### 3.5 Traffic and people on the streets

`spikes/motion/src/traffic.rs`: not physics. A car is a lane, a distance along it and a speed; it asks its
lane who is ahead and its crossing whose turn it is. People walk the same lanes and wait for the lights.

| | a step | crossings taken in 10,000 steps |
|---|---|---|
| the district: 120 cars, 300 people | 2.0 µs | 1,261 |
| ten times that, on ten times the streets (19 by 16 blocks) | 23 µs | 14,252 |
| ten times that in the same district (a jam) | 17 µs | 2,897 |

The three state hashes are equal on all the targets of 3.4.

### 3.6 Walking people

`frame` with `SPIKE_PEOPLE=100,1000,10000`, 1920 x 1080. A person is five parts that swing about their
pivots, 284 triangles; each part is a copy with its own place. Posing is one thread, not optimised.

| people | posing them | bytes sent to the GPU | the frame, nothing sent | the frame, every copy sent again |
|---|---|---|---|---|
| 100 | 0.02 ms | 137,644 | 0.90 ms | 0.87 ms |
| 1,000 | 0.19 ms | 371,644 | 1.06 ms | 1.15 ms |
| 10,000 | 1.78 ms | 2,711,644 | 3.20 ms | 4.32 ms |

### 3.7 A large world

`ow city 60x50` (`spikes/tool`). A block is made from the plan and the block's own two numbers alone.

| | a district, 6 x 5 blocks | 24 x 20 | 60 x 50 | 120 x 100 |
|---|---|---|---|---|
| size | 0.54 x 0.36 km | 2.2 x 1.4 km | 5.5 x 3.6 km, 19.5 square km | 10.9 x 7.2 km, 78 square km |
| the simulation, held whole: buildings as boxes, and lanes | 692 and 142, 18 KB | 11,068 and 2,008, 273 KB | 69,139 and 12,220, 1.7 MB | 276,445 and 48,440, 6.7 MB |
| listing them | 0.1 ms | 0.2 ms | 0.7 ms | 2.5 ms |
| all its pictures at once, in full | 144,000 triangles, 10 MB | 2.3 million, 164 MB | 14.5 million, 1,024 MB | 57.9 million, 4,096 MB |
| a drive at 30 m/s, blocks within 300 m in full and within 900 m bare | | 820 blocks made, 304 dropped | 1,840 made, 836 dropped | 1,840 made, 836 dropped |
| mesh held at most during the drive | 10.2 MB | 47.1 MB | 51.3 MB | 51.5 MB |
| the worst frame's making of blocks | 0.30 ms | 0.27 ms | 0.17 ms | 0.17 ms |

A block in full is 4,827 triangles and 341,349 bytes and is made in 0.06 to 0.17 ms; bare (volumes only)
it is 1,622 triangles and 103,054 bytes, made in 0.03 to 0.05 ms. The time to hand a block to the GPU is
not in these numbers.

### 3.8 Game code in Rust: how long an edit takes to show

`spikes/game_code` is the smallest game with Rust code on the `Game` trait the engine has today: one
system that runs in the step. `./time.sh` builds it clean, then changes one number and builds again.

| | native, dev | native, release | wasm32, dev | wasm32, release |
|---|---|---|---|---|
| clean build, with the engine | 2.6 s | 3.7 s | 2.3 s | 2.5 s |
| after an edit to the game's code | 0.23 to 0.24 s | 0.28 to 0.29 s | 0.16 to 0.17 s | 0.13 to 0.14 s |

### 3.9 Sound: what a rented player would add

Nothing was built. `spikes/sound_count` lets `cargo tree -e normal` count the crates each way would add to
the players' half:

| | macOS | Linux | Windows | wasm32 |
|---|---|---|---|---|
| cpal 0.18.2 (a device to play to, nothing else) | 15 | 7 | 17 | 19 |
| kira 0.12.6 (mixing, positions, Ogg) | 35 | 27 | 38 | 43 |
| rodio 0.23.0 (playback, Ogg) | not counted | 34 | 42 | 40 |

In a browser the page's own Web Audio decodes and mixes with no crate at all.

## 4. The proposed architecture

### 4.1 The yardstick in numbers

"Good-looking at normal settings" for this template, as properties that can be measured. *Measured* is
from section 3; *proposed* is a target this study sets; *published* names its source.

| property | number | kind |
|---|---|---|
| frame size | 1920 x 1080, the most common display among Steam's users (47.91 % in September 2026, by [press coverage of Valve's survey](https://ixbt.games/en/news/2026/10/31/bolsinstvo-pk-geimerov-v-steam-igraiut-v-1080p-valve-predstavila-srednestatisticeskii-pk-v-sentiabre-2026-goda.html)) | published, second hand |
| frame rate | 60 a second, with the GPU's part under 4 ms on the reference machine and under 6 ms in a browser | proposed; measured 0.75 to 1.03 and 1.2 to 2.0 ms |
| on screen | 300,000 to 1.5 million triangles, 1,000 or more things with a name, from street level and from a roof | proposed; measured 394,000 to 1.23 million |
| how far | everything within 300 m in full, to 900 m bare, fading into the sky's color beyond | proposed; 3.7 |
| how it is lit | a sun that moves from day to night, shadows from everything on everything out to 220 m (3 cm a texel near, 18 cm far), a sky, 300 lamps and lit windows at night, fog | measured, 3.1 |
| surfaces | a texture on every surface at 40 or more texels a metre on walls, anti-aliased edges (4 samples) | measured, 3.1 |
| how it moves | 60 steps a second; a car that drives and collides; people who walk with swinging limbs; 120 cars and 300 people on the streets of one district | proposed; measured 3.4 to 3.6 |
| how large | the reference game: one district, 0.2 square km. The template's reach: a city of 20 square km that streams | proposed; measured 3.7 |
| memory on the GPU | under 200 MB at 1920 x 1080 | proposed; measured 93 MB, 143 MB anti-aliased |

Two published anchors for the hardware the owner's yardstick ran on, from the publisher's own support
pages as a web search returned them (the pages themselves timed out when fetched, so they were not read
here): the earlier game asks for 256 MB of memory and a 64 MB video card
([Rockstar Support](https://support.rockstargames.com/articles/5Tp0lg9AU5dQZO3M9Tp9vr/grand-theft-auto-san-andreas-pc-system-requirements)),
the later for 2 GB and a 512 MB video card
([Rockstar Support](https://support.rockstargames.com/articles/7BOteXZsOSvgaEsyzz743i/grand-theft-auto-iv-pc-system-requirements)).
The spike's district holds 93 MB on the GPU. No other figure about those games is used in this study.

### 4.2 A world off the grid

**One world, two kinds of place.** An entity stands on cells (`pos`, a quarter `turn`, a `footprint`), as
today, or it stands free (`at` in metres, a `heading` in degrees). River Town's people and carts are free
things in a world of cells, so both kinds must live in one world; two world models would split every rule.

```toml
# scenes/quarter.toml
[scene]
name = "quarter"
cell = 8                 # metres a cell: what the index sorts free things into

[[entity]]
name = "taxi"
prefab = "sedan"
at = [212.5, 143.2, 0]   # metres; z comes from the ground when left out
heading = 90             # degrees, any; 0 looks along +x
drive = { grip = 0.8 }   # a body the physics moves

[[entity]]
name = "bakery"
prefab = "shop"
pos = [26, 17]           # cells, as today
turn = 90
```

- **The numbers: `f64`, restricted to exact operations, as the engine restricts `f32` today.** All three
  candidates gave equal hashes on every target (3.4), so determinism across machines does not choose. `f64`
  is the fastest natively (277 µs against 374 for fixed point at 1,000 bodies), has no range to run out of
  (fixed point Q16.16 ends at 32.7 km and its products overflow silently past 181 m squared; `f32` has a
  resolution of 1 mm at 8 km), and is what agents write without thinking. Fixed point's one advantage is
  that the type refuses a platform's sine by construction; for floats that is the work of the lints the
  engine already has and of the cross-target check (4.11). Decimal text reads to the nearest `f64` and
  prints back as the shortest text that reads the same.
- **The math is owned**, as [ADR 0005](../decisions/0005-determinism-model.md) says: sine and cosine exist;
  this template adds an arc tangent and a square root is exact already.
- **The cell index becomes the broad phase.** A free thing is entered in every cell its body touches, as a
  footprint is today, and the index gains one question: who is within this distance of this point. A scan
  beside it is the definition, as for every question
  ([ADR 0026](../decisions/0026-cell-index-and-the-world-in-modules.md)). The spike's grid of 8 m cells is
  that index in small.
- **Height** is the third number of `at`, taken from the ground under a body. The ground is level in the
  reference game; hills are a height per corner of a cell when a game needs them.

### 4.3 Where models and textures come from

**Text first, and it is enough for the reference game.** Asset run A is the evidence (3.3): faster than
fetching, one style, 22 KB in the project, nothing to license. The format is the engine's `[[shape]]` list
([ADR 0029](../decisions/0029-shapes-as-text-and-quarter-turns.md)) with what this template adds:

| added | why (from the spike and from run A's report) |
|---|---|
| any angle on a shape, about a stated axis | a wheel, a lamp's arm, a leaning bough |
| kinds: `sphere`, `prism` (an outline pushed through), then `capsule` and a cone with a flat top | car bodies and roofs are prisms; limbs and trunks taper |
| `texture` by rule, `rough`, `glow`, and a color by night | 16 patterns made from whole numbers, the same on every machine, no file |
| `mirror`, `repeat` and a named `[[group]]` placed several times | 45 of 62 shapes of run A's house were windows written one by one |
| an outline in metres | run A used a calculator to turn 24 corners into fractions |
| `[[part]]` with a pivot, and `rwgpu shot --pose` | a person that walks; run A could not see a leg swung |
| `[light]` | a lamp gives light at night |

**Files second, by a manifest, never in git.** glTF 2.0 with one base-color texture is what the open
sources ship (run B). A project's `assets.toml` names each file with its address, its SHA-256 and its
licence; `rwgpu fetch` puts the files in a folder git ignores; `rwgpu check` fails on a file whose hash or
licence line is missing; `rwgpu export web` copies what the scenes use. The repository of a game holds
text only, which is also how this repository keeps its rule of 150,000 bytes a file. The reference game
uses no file at all.

**Generated third, and not built.** What a generator returns is a glTF file like any other, so it arrives
through the manifest when a producer has a key and has cut the mesh down. The engine builds nothing for it.

### 4.4 The look

One code path in WGSL for Metal, Vulkan, Direct3D 12 and WebGPU. Each row is in the spike and can be seen
in the pictures; what it costs is in 3.1.

| part | how | cost at 1920 x 1080 | worth it |
|---|---|---|---|
| materials | a color, a texture from one array of 512 x 512 layers, a roughness, a glow | 22.4 MB; no time measured | yes |
| the sun and its shadows | two maps of 2048 x 2048 fitted to the view, nine taps | 0.3 to 0.5 ms, 33.6 MB | yes: half the frame and most of the depth |
| the sky | a gradient and a sun disc from the pixel's direction | inside the frame | yes |
| night | lamps in a grid over the ground (12 a cell at most), lit windows from the texture's alpha | 0.05 to 0.2 ms at night | yes |
| distance | fog toward the sky's color; blocks in full near and bare far; a view's sides cull chunks | none measured | yes |
| edges | 4 samples | up to 0.1 ms, 50 MB of targets | yes; presentation only, outside the comparison |
| slanted textures | 8x anisotropic filtering | none measured | yes; presentation only |

Not in the spike, each to be decided with a picture when a game needs it: see-through things (glass, leaves
cut out of a card), reflections, bloom around lamps, a bump on a surface, ambient shadow in corners.

### 4.5 What stays exact (Q21)

Logic and state stay exact and need no GPU. That is not in question. For pictures the numbers give four
options:

| | what is checked | what the numbers say |
|---|---|---|
| O1 | Everything as today: the GPU within a count of pixels of the CPU reference, no tolerance on color | Not reachable with textures: 6 to 34 % of pixels differ by a level, and two WebGPU implementations on one GPU differ in 0.16 % (3.2) |
| **O2** | **Structure as today. The look is the CPU reference's, exact; the GPU is held to it by a tolerance** | Structure: 1 to 38 pixels, all on an edge. Look: 99.9 % of pixels within 2 to 8 levels on every adapter that draws the frame right |
| O3 | Structure as today; the look against golden pictures made by a GPU, one set per adapter | No two adapters agree (65 to 94 % identical), so each needs its own set, and an agent needs that GPU |
| O4 | Structure only | An agent could not see the look at all |

**Recommended: O2.** For this template:

- **The CPU reference still draws everything**, and it is still the source of truth: what is where, what
  hides what, the frame report, picking, and now the look. `rwgpu shot`, `[[shot]]` in a playtest and
  reference images are its bytes, the same on every machine, with no GPU. An agent verifies everything it
  verifies today.
- **The GPU's structure is held as today**: an owner per pixel, a pixel that differs must lie on an edge,
  and a scene may have at most a number of them (proposed 64; measured 38 at most).
- **The GPU's look is held by a tolerance the template declares**, per scene: at least 99.9 % of pixels
  within 8 levels of the reference, a mean under 0.5 levels, and at most 0.1 % of pixels more than 8 levels
  apart away from an edge (measured: 8, 0.25 and 0.05 %). Anti-aliasing and anisotropic filtering are
  presentation only and outside it, as ADR 0021 already says of anti-aliasing.
- **The price:** every part of the look is written twice, in Rust for the reference and in WGSL, from
  formulas of exact operations. An effect that has no CPU twin is presentation only.
- **The grid builder keeps its rule unchanged**: 24 pixels, no tolerance.

### 4.6 Physics

**Owned and simple first.** The reference game needs a car that drives and collides and a person stopped by
walls, on level ground: bodies on the ground plane, the cell index as the broad phase, height from the
ground. The spike is 250 lines, costs no crate, is the faster of the two at every size above two bodies and
adds a ninth of the web bytes (3.4).

**Rapier is proven here and not proposed now.** It reaches the same hash on every target, so it is a real
option the day a game needs bodies that tumble, stack or hang from joints. It would enter the agent's
half, where [ADR 0004](../decisions/0004-few-dependencies-no-proc-macros.md) allows no proc macro and it
brings four; that is a decision for the owner then, with these numbers.

### 4.7 People and animation

A figure is a model in parts with pivots (4.3). The simulation holds where a person is, which way it
faces and how far it is through its stride, as three numbers. The render list turns the stride into a
place for each part, so both renderers draw parts like any other thing: structure exact, each person
pickable, 1,000 of them for 0.19 ms of posing and 0.1 ms of frame (3.6). The motion is a rule (a swing
about a pivot), written in the model's text.

Skinned figures from files, with recorded motions, are not proposed: they need skinning in both renderers
and files from outside. Run B's glTF figure carried 27 motions and the spike's reader only counts them.

### 4.8 Sound

The decision stands: a sound is something the simulation says, and each player plays it with its
platform's audio. This template needs three things beyond a logged event:

- **Where:** an event carries the thing it came from, so a player can place it left or right and near or far.
- **Loops:** an engine's hum is state, not an event. The step produces a **sound list** beside the render
  list: for each sounding thing a name, a loudness and a pitch (a car's from its speed), and one piece of
  music. A playtest reads the list as it reads the frame report; no speaker is needed.
- **Players:** Web Audio in a browser, with no crate. Natively a device crate and an Ogg decoder, 7 to 43
  crates by 3.9, inside the players' half and its budget.

### 4.9 A large world

- **A district is text**: a plan (how many blocks, their size, the street between them), zones (which
  blocks carry row houses, shops, offices, a park) and a rule per zone that turns a lot into a building
  from a few drawn numbers. `spikes/models/district.toml` is 24 lines for 30 blocks and 692 buildings. The
  engine's form of it adds roads as lines between named points, so a street can bend.
- **The simulation holds the world whole; pictures stream.** Colliders and lanes for 19.5 square km are
  1.7 MB (3.7), so what happens never depends on what is drawn, and a playtest in a far corner needs no
  camera there. A block's meshes are made when it comes within reach and dropped behind, from the plan and
  the block's own numbers alone.
- **Loading** is the plan's text and the rules: a district is listed in 0.1 ms and built in 3 ms.

### 4.10 Traffic and people in the streets

A simulation on the road network, as in 3.5: lanes, a car's distance and speed, a light at each crossing.
Its cost at ten times the reference game is 23 µs a step. A car or a person near the player is also a body
in the cell index, so the player's car meets it; when it is hit it leaves its lane and the physics of 4.6
moves it. That handover is designed here and not measured.

### 4.11 The interface for game code (piece E6)

A game with code is a Rust crate that depends on one crate of the engine and gives it systems. It builds
into the game's own command natively (the engine's whole command line with the game inside, as
`rwgpuengine_cli::main_with` does today) and into the web player's module.

```rust
pub struct Walkers;

impl System for Walkers {
    const RUNS: Phase = Phase::AfterMovement;        // a named place in the fixed order of the step
    fn step(&mut self, world: &mut Step) {
        for id in world.with("walker") {             // an index gives the ids, in id order
            let here = world.at(id);
            let goal = world.prop(id, "goal").point();
            let next = world.roads().toward(here, goal, world.speed(id));
            if world.near(next, 0.4).blocks(id) {    // a question to the cell index
                world.say(id, "waits");              // an event, written only if someone watches
            } else {
                world.put(id, next);                 // the index follows
            }
        }
    }
}
```

- **What a system may read:** entities by id, name or prefab; props; the cell index's questions; the road
  network; this step's input. **What it may change:** a thing's place, props, whether it is enabled;
  spawn; emit a signal; say an event. Always through the world, so the index follows and limits hold.
- **Both worlds:** the same calls for a thing on cells and a free thing; `at` of a thing on cells is its
  cell's middle.
- **Determinism in code the engine did not write**, in three layers. The template's lints refuse a clock,
  a hash map and a platform's sine in the game's crate, and name the owned function to use. Random numbers
  come from the world's one generator. And `rwgpu test` runs each playtest natively and in the wasm build
  and compares the state hashes, which the engine's gate already does for its examples.
- **How long an edit takes to show:** 0.13 to 0.29 s to rebuild (3.8), then the playtest. Hot patching is
  not needed at that speed: a replay to the same frame is the reload.
- **What a coding agent tests:** playtests with `[[expect]]` on props, places and events, as today; unit
  tests that build a small world from text and call one system; state hashes.
- **Its first user stays River Town's people and carts**; its second is the reference game.

### 4.12 The template

**Name: `open-world`.** It switches on: free places and headings; the owned physics; roads, traffic and
people; models as text with textures by rule; the look of 4.4 with the check of 4.5; districts from text
that stream; the sound list; game code. An agent starting from it is given a starter of one block with a
car to drive, a person to walk and a day that turns to night, with its playtests, and the AGENTS.md of this
kind of game.

## 5. Budgets (the template's, proposed from the measurements)

The grid builder's budgets are untouched. No limit of the engine goes up.

| budget | limit | measured in the spikes |
|---|---|---|
| GPU frame, the reference district at 1920 x 1080, a real GPU | 4 ms | 0.75 to 1.07 ms |
| the same in a browser on WebGPU | 6 ms | 1.2 to 2.0 ms |
| CPU reference frame at 1280 x 720 | 1,000 ms | 216 to 249 ms |
| a step: the district with 120 cars, 300 people and 100 bodies | 0.5 ms | 0.04 ms |
| a step with 1,000 bodies | 2 ms | 0.28 ms |
| memory on the GPU at 1920 x 1080 | 200 MB | 93 MB, 143 MB anti-aliased |
| from the files to the first frame, a device included | 1 s | 0.33 to 0.44 s |
| web download: the player and the reference game | 2,000,000 bytes | the player is 848,367 today; the look added about 185,000 to the spike |
| structure: owners apart per scene, all on an edge | 64 pixels | 38 |
| look: pixels within 8 levels of the reference, and the mean | 99.9 %, under 0.5 levels | 99.9 % within 2 to 8; 0.02 to 0.25 |
| crates added to the agent's half, and to the players' | 0, and the audio crates of 4.8 | 0 and 0 |

## 6. What needs the owner's approval

| # | decision | recommendation | why |
|---|---|---|---|
| W1 | **What stays exact (Q21).** Structure exact as today; the look defined by the CPU reference and exact there; the GPU held to it by a tolerance the template declares (O2 of 4.5). | Yes. | The agent's loop loses nothing and needs no GPU. No GPU equals another (3.2), so nothing stricter can be kept. |
| W2 | **Free places are `f64` with exact operations**, in one world beside cells. | Yes. | Equal hashes on every target for all three kinds of number; `f64` is the fastest and has no range to run out of. Fixed point is the alternative if the owner wants the type itself to refuse a platform's sine. |
| W3 | **Physics is owned and on the ground plane.** Rapier is not added. | Yes. | It is enough for the reference game, twice as fast, no crate, a ninth of the web bytes. Rapier is proven deterministic for the day a game needs it. |
| W4 | **Models are text first; files come by a manifest and never into git; generation is not built.** | Yes. | Run A beat runs B and C on time, fit and bytes (3.3). |
| W5 | **The look of 4.4**, each part written twice, and anti-aliasing outside the comparison. | Yes. | Under 1.1 ms a frame at 1920 x 1080, 0 crates. |
| W6 | **The template `open-world` and its budgets** (section 5). | Yes. | Each limit is three to five times what was measured, as the first template's were set. |
| W7 | **The reference game's spec**, working title Lantern Quarter ([draft](../games/lantern-quarter.md)). | Yes, with the owner's changes. | One district, a car, a person, day and night; text only; done when a cold agent builds it. |
| W8 | **The order of work** (section 7): game code first, then the template in eight pieces. | Yes. | Each piece ends in something the owner can look at. |

## 7. Order of work

Each piece is approved on its own and ends with measurements. "Shown" is what the owner can look at.

| piece | what | done when | runs on | shown |
|---|---|---|---|---|
| E6 | **Game code in Rust** (4.11): systems in named phases, the lints, the cross-target check in `rwgpu test`; River Town's people and carts. | A cold agent writes and tests a simulation the data rules cannot express. | Opus | people and carts on River Town's roads |
| E7.1 | **Free places**: `at` and `heading`, `f64` with exact operations, the owned arc tangent, the index's "who is near". | A free walker and a thing on cells in one scene; state hashes equal on five targets; the oracles unchanged. | Opus | a walker crossing Tiny Town off the grid |
| E7.2 | **Models as text, extended** (4.3), through the reference renderer, wgpu, the check and the frame report. | The five things of run A load, check and draw; `rwgpu shot --pose`. | Opus | a catalog of models |
| E7.3 | **The look** (4.4) in the CPU reference and in wgpu, with the check of 4.5 and the template's tolerance in `cargo xtask gpu`; the macOS runner's fault found first. | A lit, textured scene within the tolerance on Metal, WARP and lavapipe, natively and in a browser. | Opus | a street by day and by night, from both renderers |
| E7.4 | **Owned physics** (4.6): bodies on the ground plane, a car's driving, collisions. | A playtest drives a car into a wall and the event log says what stopped it; 1,000 bodies inside the budget. | Opus | a car driven by keys |
| E7.5 | **A district from text** that streams (4.9), with the manifest for files. | A district loads in its budget; a drive across a city holds its memory. | Opus | the district from a roof |
| E7.6 | **Traffic and people** on the road network (4.10), with the handover to physics. | 120 cars and 300 people keep to their lanes and lights for an hour of steps; the player's car can hit one. | Opus | streets with traffic |
| E7.7 | **People in parts** and the sound list (4.7, 4.8), with the players' audio. | A person walks with swinging limbs; a playtest reads the sound list. | Opus | people walking; sound |
| E7.8 | **The reference game** from its spec, its playtests, its budgets' rows. | Its playtests pass on three systems; both players show it within the tolerance. | Opus | the game |
| E7.9 | **The cold-agent run.** | A fresh agent builds the district from the spec with the template's AGENTS.md alone. | Opus | its record |

E7.2 and E7.4 to E7.6 touch different files and can run beside each other after E7.1.

The column "runs on" first proposed Fable for E6's interface, E7.1 and E7.3. On 2026-12-06 the owner
decided that all work runs on Opus (decision models-opus in [the open questions](../open-questions.md)).

## 8. What this replaces in earlier decisions

| decision | what happens to it |
|---|---|
| ADR 0004, few dependencies, no proc macros | Stands. This template adds no crate to the agent's half. |
| ADR 0005, determinism | Stands. Adds `f64` for free places, an owned arc tangent, and the lints and the cross-target check for game code. |
| ADR 0020, the render list and the CPU reference | Stands and widens: materials, a light of a time of day, lamps; the reference draws the look. |
| ADR 0021, the GPU held to the reference with no tolerance | Stands for the grid builder. For this template: structure by a count as before, look by a declared tolerance (W1). Its point A4, a visual feature in the reference first, stands for every template. |
| ADR 0026, the cell index | Stands. Gains "who is near this point"; free things enter every cell they touch. |
| ADR 0029, shapes as text and quarter turns | Stands for cells. This template adds any angle, kinds, materials, groups and parts. |
| ADR 0017, budgets | They are the first template's; this template brings its own (piece E2 of the plan gives them a home). |
| Q7, game code | Answered by 4.11 for the owner to approve. Q13, sound: its decision stands and 4.8 adds the sound list. |

## 9. Limits of this study

- **One real GPU.** Windows and Linux were measured on software adapters only. No phone, no tablet, no
  Safari, no Firefox.
- **The macOS runner's virtual GPU draws the spike's frame wrongly**, and the cause is narrowed, not
  proven. `frame` prints a section "Variants" that draws the bare street four more ways. In the probe's run
  46439487749 the count of wrong owners there was the same to the pixel, 615,476, with materials and owners
  sent as floats, with depth the usual way round, and with both; WARP and lavapipe drew every variant
  right (3 to 7 pixels). The same count for both directions of depth says the depth test is not deciding
  what shows on that device: what is drawn last wins. A further variant, the depth buffer kept at the end
  of the pass in place of thrown away, is in the spike; its result on that runner is in the pull request's
  text. Until the cause is proven, the players' gate cannot hold this template on that runner, and piece
  E7.3 starts there.
- **The spike's look is not a finished look.** Colors and light were tuned for an hour. Nothing is
  see-through, nothing reflects.
- **The CPU reference's textures are filtered in the stored colors, not in linear light**, and its curve
  to the display is an approximation from square roots; both renderers do the same, so the comparison holds.
- **The owned physics is a spike:** no suspension, no slopes, nothing tumbles. Rapier was driven with
  forces on boxes, not with its vehicle controller.
- **The district is a grid of straight streets on level ground.** Bent roads, hills, water and bridges
  were not tried. Handing a block's mesh to the GPU while driving was not timed.
- **Traffic's handover to physics, skinned figures, and all of sound were not built.**
- **The asset runs are one run each, by one model**, paused once by a usage limit. Their tokens are the
  context at the end of the run, as the engine's cold-agent runs report them, not a bill.
- **The two published requirement pages were not read here**: the fetch timed out twice, and the figures
  are as a web search returned them. The display share is from press coverage, not from Valve's page.
- **`ow` is a spike**: it reads glTF only, draws no color per corner and no cut-out, and its texture
  totals describe the spike's own array.
