# Levels of realism: pictures and costs (piece E9)

> Status: **measured, 2026-12-01, for the owner to choose a level.** A design study on the open-world
> study's own street, cameras and spikes ([open-world.md](../open-world.md)); nothing here is built
> into the engine. Each level adds to the one below, so every picture lies beside the study's.
> Numbers are from an Apple M5 Pro on 2026-12-01 between 00:55:48 and 00:57:55, with a load
> average of 2.54 to 3.87, unless they say otherwise. One command draws and measures every level again
> ([the spikes' README](spikes/README.md#levels-of-realism-piece-e9)). The owner chose to go beyond
> level 3 (Q33); what each further part costs is in [Beyond level 3](realism-beyond-3.md) (piece E10).

## 1. In one page

The owner asked whether the study's low-poly look was enough for the reference game and answered
"Needs more realism". This study draws the same street four more ways and measures each.

![The street by day at levels 0, 1, 2 and 3 (left to right, top to bottom)](pictures/realism/levels-street-day.jpg)

| level | what it adds | GPU frame, 1920 x 1080 | held on the GPU | files | what a person sees at once |
|---|---|---|---|---|---|
| 0 | the study's frame | 0.90 ms (0.75 to 1.02) | 93 MB | none | clean toy town; night lit as by day |
| 1 | photographs (CC0) on the same models | 0.98 ms (0.76 to 1.75) | 188 MB | 15 photographs, 11.2 MB | asphalt with cracks, brick, slabs; still boxes |
| 2 | the look, and detail made by rule | 3.24 ms (2.89 to 3.95) | 417 MB | 45 maps, 32.4 MB | windows set into walls, sills, cornices; a dark night lit by lamps and windows; clouds |
| 3 | cars, people and trees written again as text | 3.98 ms (3.74 to 4.38) | 429 MB | the same | cars and people read as cars and people |
| 3 by rule | level 3 with every texture made by rule | 3.96 ms (3.74 to 4.40) | 252 MB | none | level 3, cleaner and newer |

- **Level 2 is where the picture changes.** Level 1 alone is a small step: the photographs read as
  real materials up close, and the town is still boxes lit like a stage. Level 2's openings, trim and
  street furniture, and its night, change every picture.
- **Every level stays exact.** The CPU reference draws all of it from exact operations, on three
  targets with the same bytes, and the GPU stays as close to it as at level 0: 99.9 % of pixels
  within 1 to 6 levels of 255 (level 0: 2 to 6), every differing owner on an edge (section 5).
- **The price is frame time and memory, not exactness.** Level 3 draws in 3.98 ms where level 0
  drew in 0.90 (medians, 1 sample, 1920 x 1080), and in 3.44 ms with the corner shadow at half size;
  it holds 429 MB on the GPU (252 MB by rule at 512 x 512) against level 0's 93.
- **Photographs add grain, not realism.** Level 3 with every texture made by rule (no file at all)
  is close to level 3 with photographs (section 2.4). The owner's choice of files (the study's W4:
  "the reference game uses no file at all") can stand.

**Recommendation: aim the reference game at level 3, with its textures made by rule and its corner
shadow at half size; if the owner wants photographs, hold them at 512 x 512.** Section 7 has the
reasons in numbers and what the next level up would cost.

## 2. The pictures

Each picture is the GPU's, at 1280 x 720 with 4 samples and 8x anisotropic filtering, as the
study's were. The four levels of each view are in one picture first, then each alone.

### 2.1 The street by day

![The street by day, levels 0 to 3](pictures/realism/levels-street-day.jpg)

[Level 0](pictures/realism/L0-street-day.jpg),
[level 1](pictures/realism/L1-street-day.jpg),
[level 2](pictures/realism/L2-street-day.jpg),
[level 3](pictures/realism/L3-street-day.jpg).

### 2.2 The street at night

![The street at night, levels 0 to 3](pictures/realism/levels-street-night.jpg)

[Level 0](pictures/realism/L0-street-night.jpg),
[level 1](pictures/realism/L1-street-night.jpg),
[level 2](pictures/realism/L2-street-night.jpg),
[level 3](pictures/realism/L3-street-night.jpg).

### 2.3 The district from a roof, by day

![The district from a roof, levels 0 to 3](pictures/realism/levels-roof-day.jpg)

[Level 0](pictures/realism/L0-roof-day.jpg),
[level 1](pictures/realism/L1-roof-day.jpg),
[level 2](pictures/realism/L2-roof-day.jpg),
[level 3](pictures/realism/L3-roof-day.jpg).

### 2.4 Level 3 with photographs, and with every texture made by rule

![Level 3 by day and by night: photographs (left), made by rule (right)](pictures/realism/photographs-or-rule.jpg)

### 2.5 The corner, by day

![The corner by day, levels 0 to 3](pictures/realism/levels-corner-day.jpg)

## 3. What each level costs

`spikes/frame` with `SPIKE_LEVEL=0..3`, wgpu 30.0.2, the study's method: the time from encoding a
frame until the GPU has finished it, the median of 60 frames, for six views (street, corner and roof,
by day and at night), in three runs that take the levels in turn. "3 by rule" is level 3 with every
layer made by rule and held at 512 x 512.

| | level 0 | level 1 | level 2 | level 3 | 3 by rule |
|---|---|---|---|---|---|
| pictures | [street](pictures/realism/L0-street-day.jpg), [night](pictures/realism/L0-street-night.jpg), [roof](pictures/realism/L0-roof-day.jpg) | [street](pictures/realism/L1-street-day.jpg), [night](pictures/realism/L1-street-night.jpg), [roof](pictures/realism/L1-roof-day.jpg) | [street](pictures/realism/L2-street-day.jpg), [night](pictures/realism/L2-street-night.jpg), [roof](pictures/realism/L2-roof-day.jpg) | [street](pictures/realism/L3-street-day.jpg), [night](pictures/realism/L3-street-night.jpg), [roof](pictures/realism/L3-roof-day.jpg) | [both ways](pictures/realism/photographs-or-rule.jpg) |
| triangles in the district | 393,540 | 393,540 | 861,228 | 1,930,368 | 1,930,368 |
| GPU frame, 1 sample: median of 18 (range) | 0.90 ms (0.75 to 1.02) | 0.98 ms (0.76 to 1.75) | 3.24 ms (2.89 to 3.95) | 3.98 ms (3.74 to 4.38) | 3.96 ms (3.74 to 4.40) |
| the same, 4 samples and 8x anisotropic | 0.94 ms (0.83 to 1.08) | 1.03 ms (0.83 to 2.01) | 3.42 ms (3.08 to 3.95) | 4.08 ms (3.98 to 4.45) | 4.06 ms (3.93 to 4.46) |
| corner shadow at half size, 1 sample | | | 2.56 ms (2.46 to 3.32) | 3.44 ms (3.28 to 3.87) | 3.38 ms (3.29 to 3.90) |
| street view: draws, triangles, shadow triangles | 36, 358,604, 677,520 | the same | 36 (and a prepass of 36), 717,504, 1,267,624 | 62 (and 62), 1,767,884, 3,238,828 | as level 3 |
| on the GPU, 1 sample / 4 samples | 93.1 / 142.9 MB | 188.2 / 238.0 MB | 416.8 / 499.8 MB | 428.5 / 511.4 MB | 252.3 / 335.3 MB |
| of it textures (color, and relief from level 2) | 22.4 MB | 117.4 MB | 234.9 MB | 234.9 MB | 58.7 MB |
| files fetched | none | 15 color maps, 11,249,552 bytes | 45 maps, 32,363,459 bytes | the same | none |
| text in the project | 5,649 bytes | and the list, 12,697 | the same | 21,410 and the list | 21,410 bytes |
| CPU reference, 1280 x 720, one thread | 206 to 225 ms | 207 to 226 ms | 432 to 474 ms | 510 to 559 ms | 517 to 550 ms |
| this session's working time | 2 minutes to draw again | 26 minutes | about 20 minutes | about 8 minutes | about 5 minutes |
| licences | none | CC0 | CC0 | CC0 | none |

- **The frame's time goes to three things** (`SPIKE_PARTS=1`, each part switched off in turn, street
  by day and street at night, 1 sample): at level 3 the shadow in corners with its prepass, 1.2 to
  1.6 ms (0.7 to 1.0 at half size); the glow, 0.3 to 0.5 ms; and with every part of level 2's look
  off, level 2's triangles, 16-bit target and night still cost 0.7 ms over level 1, and level 3's
  models 0.6 ms more. Switching off relief, glass, clouds or the new curve moves the frame by less
  than 0.25 ms either way, which is the noise.
- **The first view a process times can read high** (street by day at level 1 read 1.53 ms in one run
  and 0.88 and 0.92 in the other two): the GPU is still raising its clock. The medians are the fairer
  figure.
- **Memory: the photographs' layers are most of it, and 512 x 512 is enough at these cameras.** The
  same level 3 with layers of 512 in place of 1024 gives a picture 99.9 % of whose pixels are within 6
  levels of the other's (mean 0.12 levels; `ow diff`), about as close as two GPUs are to each other
  (study, 3.2), for a quarter of the texture memory: 58.7 MB in place of 234.9 MB. Compressed formats
  (BC7 and BC5 on desktops, ASTC on phones) would take a quarter again; that is arithmetic, not
  measured.
- **Bytes.** Fetched for the levels: the 45 maps of [the list](spikes/realism/assets.tsv),
  32,363,459 bytes (the 15 color maps alone, which level 1 reads: 11,249,552). Also fetched and not
  used: one plaster's three maps (337,764 bytes, too clean on a wall), the API's listings (3,896,506
  bytes) and 56 thumbnails (3,531,112 bytes) to choose by, and the 45 maps once more to prove the fetch
  script. A game would ship the maps it reads (or the 512 pack of them); level 3 by rule ships none.
  Text in the project: the study's four models and district, 5,649 bytes; the files' list adds
  12,697 from level 1; level 3's models are 19,948 bytes in place of the study's 4,187.
- **Licences.** Every file is CC0 on Poly Haven, by the authors its line names; Poly Haven's API asks
  for no key, is free for any use and asks a client to name itself in its User-Agent. `fetch.sh`
  fetches them again and checks each SHA-256 (it did, from nothing, on 2026-12-01: 45 of 45).

## 4. Each level

### Level 0: the study's frame

Drawn again as it was: the CPU reference's street by day is `d2fe4302686143b5` with owners
`01252335ecbbbac6`, the study's hashes, and the GPU's frames have the study's hashes too. Its frame
reads 0.75 to 1.02 ms at 1920 x 1080 here, the study's 0.75 to 1.03.

**What a person who expects the owner's yardstick finds missing:** almost everything that makes a
place look real. Flat patterns for every surface, boxes for buildings with windows painted on, toy
cars and people, round blobs for trees, and a night lit as by day.

### Level 1: surfaces

Photographs in place of the patterns, on the same models: brick, plaster, concrete, asphalt, clay and
slate roofs, paving, granite, wood, bark, leaves, grass, earth and canvas, from 15 Poly Haven textures.
Poly Haven has no facade with windows, so a facade is a composite: the rule's windows, frames and
glass on a photographed wall of plaster, brick or tiles (one of the three by the building's color).
Glass stays the rule's: no photograph of glass fits, and glass looks like glass by what it reflects
(level 2). A photograph whose own color fights the district's palette (roof tiles, grass) gives only
its pattern, tinted by the district's color.

- **Done once, the same bytes everywhere.** `ow realism pack` decodes the JPEG files once into a pack
  of layers made with whole numbers only (resampled, turned so a photograph's top is up a wall, its
  smaller copies by the mean of four). The pack is `81ad33e4cb2e5d88` on arm64 macOS, on x86-64 macOS
  under Rosetta 2 and on x86-64 Linux in Docker. Whether JPEG decoders agree in general is not
  shown; this one did on three targets.
- **What took the time** (26 minutes in all): finding photographs that fit, 9 minutes (Poly Haven's
  API lists 873 textures and has no facade, no window, no glass); writing the pack, 11; then a plaster that
  was too clean to read, and roof tiles and grass that fought the palette.
- **What is still missing:** the same boxes, lit the same way. Up close the materials read as real; a
  step back, and from the roof, the picture is level 0 with grain.

### Level 2: the look, and detail made by rule

The look (`shared/src/look2.rs` for the CPU reference, the same formulas in `frame/src/shader.wgsl`):

- **A dark night lit by its lamps and windows.** The moon and the sky give a hundredth of the day's
  light; a lamp's light falls off with the square of the distance inside its reach and mostly
  downward, so it makes pools; rooms are lit behind a share of the windows (by rule: warm and cool
  lights, curtains), shops show lit shelves with goods, signs glow.
- **Shadow in corners and under things**, from the frame's own depth (12 samples a pixel, turned by
  the pixel's place in a 4 x 4 tile, then a blur among neighbours at the same distance).
- **Relief** from the photographs' normal maps and roughness, on axes made by the same rule as the
  texture's.
- **Glass that shows the sky**, clouds included, and the street below the horizon, more at a grazing
  angle (Schlick's Fresnel); the same for a car's windows.
- **A sky with clouds** (a layer made by rule, 1,500 m up, thinning toward the horizon) and the sun's
  halo; **an exposure per time of day and Hill's fit of the ACES curve**, so bright lights go toward
  white; **a glow around bright lights** (five halvings and back).

The detail (`shared/src/district.rs`, by rule, from a random stream of its own so every building keeps
its place): the front of every building is a wall with openings, 20 cm deep, lined up with the painted
windows so the painted glass shows at the back; stone sills, lintels or hoods, string courses and
cornices; shop pilasters, signs out over the pavement, railings across some windows; fins between an
office's bays and a parapet round its roof; chimney pots, aerials, roof machines; kerb stones, the
soil round each street tree, bins, benches, bollards and traffic lights at the corners; covers and
drains in the road; paths across the parks; flat roofs of several greys.

- **The district doubles:** 393,540 triangles become 861,228 (the still world 163,868 to 631,556),
  and the mesh on the GPU 12.3 MB to 54.4 MB.
- **What took the time** (about 20 minutes): the GPU's new passes (a prepass of depth and normals,
  the shadow in corners and its blur, the light in 16-bit floats, the glow, the curve), written once in Rust and
  once in WGSL; lining the openings up with the painted windows (a texture offset per piece of wall)
  without two faces in one plane; then tuning the night: shop windows first came out as white boxes.
- **What is still missing:** the cars, people and trees of level 0; every building a box with one
  window in every bay, the same window everywhere; no stain or wear at the scale of a building; from
  the roof the detail is too small to see and the flat roofs and lawns still read as flat.

### Level 3: models

Cars, people and the street tree written again as text (`spikes/models/l3/`), with one kind added to
the study's model text: a `loft`, rings across a shape at stations along it, each ring written as its
half and mirrored, joined with normals averaged over neighbours so the surface reads as round.

- **Text, not files, and why.** Poly Haven's API lists 522 models: no car but one under a cover, and
  no person. Asset run B (study, 3.3) searched four more sources: the only cars and people a program
  could fetch were a toy set by one author. So text, with more shapes and care.
- **A saloon and a hatchback** (36 and 34 shapes, 7,274 and 6,870 bytes: a lofted body with bonnet,
  boot and wings, glass that leans in toward the roof, a painted roof, pillars, wheels with rims inside
  dark arches, lamps, grille, bumpers, plates, mirrors, handles), every other paint color the second
  body. **A person** (18 shapes, 1,332 triangles, the study's 284): rounded chest, hips and head,
  shoulders, limbs, hands, shoes, hair, in the same five parts that swing; six sets of clothes, skin
  and hair. **A tree** (16 shapes): a trunk forking into three boughs and a crown of lumps of several
  sizes, darker inside.
- **The district:** 1,930,368 triangles; the copies (cars and people) 229,672 to 1,077,136.
- **What took the time** (about 8 minutes): the rings of a car's body and glass, written by hand;
  wheels (a turned cylinder turns about the middle of its box); a number plate in the bumper's plane, which the
  comparison of the GPU with the CPU reference found at once (721 pixels far apart away from an edge,
  0 after the plate stood 5 mm proud).
- **What is still missing:** the trees are still lumps (leaves need cards cut out by a texture, which
  neither renderer has); people are mannequins with stiff swinging limbs, no faces and no folds; one
  car shape per body, no interior through the glass; the buildings of level 2.

## 5. What stays exact

**The CPU reference draws every level from exact operations** (`+ - * /` and `sqrt` only; the base-2
logarithm of the study's reference for the clouds' level of detail). Nothing of levels 1 to 3 is
presentation only; anti-aliasing and anisotropic filtering stay outside the comparison, as before.
Level 3's street by day is the same picture on arm64 macOS, x86-64 macOS (Rosetta 2) and x86-64 Linux
(Docker): `fba1f68f7cf7f25f`, owners `f1f9bd2b4d85fd8c`. GitHub's runners were not tried.

**The GPU holds to it as at level 0.** The GPU's frame with 1 sample against the CPU reference's,
1280 x 720 (921,600 pixels), Apple M5 Pro:

| level | street by day: owners apart (off an edge), 99.9 % within, mean | street at night | roof by day |
|---|---|---|---|
| 0 | 3 (0), 3, 0.042 | 3 (0), 2, 0.028 | 38 (0), 6, 0.084 |
| 1 | 3 (0), 4, 0.059 | 3 (0), 3, 0.043 | 38 (0), 6, 0.095 |
| 2 | 7 (0), 3, 0.052 | 7 (0), 2, 0.033 | 37 (0), 5, 0.098 |
| 3 | 8 (0), 3, 0.055 | 8 (0), 2, 0.032 | 38 (0), 5, 0.100 |
| 3 by rule | 8 (0), 2, 0.040 | 8 (0), 1, 0.029 | 38 (0), 4, 0.082 |

- **The price is the reference's time and the code written twice:** a CPU reference frame grows from
  about 220 ms to about 510 to 560 ms on one thread; the look is 433 lines of Rust (`look2.rs`) and
  about 100 in the reference's look pass, and 381 lines of WGSL with about 330 of passes and targets in
  `frame/src/lib.rs`.
- **Where the two can part:** the GPU keeps the frame's light in 16-bit floats and the CPU in 32;
  each takes the corner shadow from its own depth; reflections follow a normal that two renderers
  interpolate apart by a rounding. None of it reached 8 levels away from an edge in more than 100
  pixels of 921,600 (roof by day, the most), against the study's 318 at level 0.
- **The comparison found a modelling fault:** faces in one plane (a number plate in a bumper's face)
  showed as 721 pixels far apart, as the study warned that faces in one plane stay undefined.

## 6. What the engine would need

What changes in the study's order of work (its section 7), and what is new:

| piece | for which level | what changes |
|---|---|---|
| E7.2, models as text | 3 | a `loft` kind with `mirror` (in the spike: about 60 lines of mesh, 35 of the reader); sets of colors per copy (people, cars); a material that says it is glass |
| E7.3, the look | 2 | the list of 4.4 grows: a 16-bit target, a prepass, twelve passes over the frame (corner shadow and blur, five halvings and four doublings of the glow, the curve), the night's lamps and lit rooms, relief, glass, clouds, the ACES fit and an exposure per time of day; each written twice, held by the tolerance W1 proposed, which is enough as measured |
| E7.5, a district from text | 2 | detail by rule per zone: openings lined up with the facade's texture, trim, signs, roof machines, street furniture (in the spike about 330 lines of rules); detail becomes a third distance (near, full, bare), as from the roof it does not show |
| the manifest of 4.3 (W4) | 1 and 2 with photographs | the files' list, the fetch and a pack decoded once with whole numbers, as `realism/` does; none of it for textures made by rule |
| new | 1 to 3 at 1024 | compressed textures (BC7, BC5, ASTC) with a decoder in the CPU reference, or layers of 512 |
| new | 2 and 3 | a frame's memory budget: section 5's 200 MB is exceeded as measured (417 MB at level 2, 429 MB at level 3, 240 MB at level 3 by rule with the half-size shadow, all with 1 sample); layers of 512 and smaller targets bring it toward it |

The study's budget for a frame, 4 ms at 1920 x 1080 on this machine, holds level 2 and holds level 3
only with the corner shadow at half size (3.44 ms median, 3.28 to 3.87 with 1 sample; 3.38 by rule),
and then only just: with 4 samples one view in eighteen reads 4.03 ms (by rule, two: 4.02 and 4.10).

## 7. Recommendation

**Aim the reference game at level 3, with its textures made by rule, and its corner shadow at half
size.** The owner chooses; these are the reasons in numbers.

- **It is the first level a person reads as a real street:** level 2's openings, trim, street things
  and night change every picture; level 3's cars and people remove the most toy-like things left.
  Level 1 alone changes little that a person sees from a step back.
- **Photographs are not needed for it.** Level 3 by rule is close to level 3 with photographs
  (section 2.4): what reads as real is the light, the depth of the walls and the shapes, not the grain.
  With no file, the reference game keeps the study's W4 as proposed: text only, nothing to license,
  nothing to fetch, 21,410 bytes of models and district.
- **It fits the study's frame budget with the half-size shadow** (3.38 ms median by rule, 3.29 to
  3.90 with 1 sample and 3.36 to 4.10 with 4, against 4 ms) **and stays exact**: the CPU reference
  draws it, the same bytes on three targets, and the GPU within 99.9 % / 1 to 4 levels.
- **Its cost is memory:** 240 MB with 1 sample and 323 MB with 4 held on the GPU, against the
  study's proposed 200 MB. The frame's targets are the largest part (81.5 MB with 1 sample, 164.5
  with 4), then the meshes (66.1); smaller formats for the targets (8 bits for the corner shadow, 16
  for normals) are the next step, not measured.

**If photographs are wanted, hold them at 512 x 512:** indistinguishable at these cameras, a quarter of
the memory, and the manifest of 4.3 becomes part of the reference game.

**What the next level up would cost** (not built, so not measured; each item is a design statement):

- **Trees with leaves:** cards cut out by a texture. The cut-out decides which thing owns a pixel, so
  the CPU reference's structure pass would read a texture, and the structure check would need a
  tolerance where a GPU and the reference round a texel's alpha apart at its edge.
- **People that move like people:** skinned bodies with recorded or made motions, in both renderers
  (the study's 4.7 did not propose them).
- **Buildings that are not boxes:** bays, setbacks, varied roofs and windows, corners. More rules, and
  by level 2's measure about twice the still world's triangles again (level 2 took it from 163,868 to
  631,556).
- **The street in the glass and wet roads:** reflections taken from the frame itself; the CPU reference
  can take them from its own frame, at a cost not measured.
- **Wear at the scale of a building:** stains, streaks, dirt at the foot of walls, by rule.
- **Motion:** the study's traffic and people already move in the simulation (3.5, 3.6); drawing them
  moving costs little (3.6).

**What a person who expects the yardstick would still find missing at level 3:** leafy trees; people
who walk like people; variety in the buildings' shapes; reflections of the street; wear; and life in
the street. The pictures in section 2 show it plainly.

## 8. Limits of this work

- **One GPU, one machine, natively.** No browser, no phone, none of GitHub's runners for levels 1 to 3;
  the probe workflow runs level 0 on them as before.
- **A shared machine.** Other programs ran during the work; runs whose load rose above 4 are left
  out; the ranges are wide and the first view of a process can read high.
- **One judge of the pictures so far.** The look was tuned by this session for under an hour; the
  owner is the judge.
- **The models were written by this session**, with the spike's text before it, not by a cold agent;
  how long a cold agent would take is not known.
- **Photographs from one source**, Poly Haven. No facade photograph fits the rule's windows; lit rooms
  and shops are one pattern each, repeated.
- **Computed, not measured:** compressed textures, smaller targets. **Measured, not built into the
  engine:** everything else.
- **Working times are this session's clock**: an AI agent building on the study's spikes. They are not
  a person's, and they leave out the engine's own work for each piece (tests, checks, documents).
