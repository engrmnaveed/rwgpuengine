# Beyond level 3: parts, pictures and costs (piece E10)

> Status: **measured, 2026-12-06, for the owner to choose part by part.** A design study on the same
> street, cameras and spikes as [the levels of realism](realism.md) (piece E9); nothing here is built
> into the engine. Level 4 stands on the level 3 that E9 recommended (textures made by rule at
> 512 x 512, the corner shadow at half size) and adds seven parts, each switched on or off alone
> (`SPIKE_L4`), so that each can be taken or left. Numbers are from an Apple M5 Pro on 2026-12-06
> between 14:58 and 15:03, with a load average of 1.4 to 2.3, unless they say otherwise. One command
> draws and measures every part again ([the spikes' README](spikes/README.md#beyond-level-3-piece-e10)).

## 1. In one page

The owner looked at E9's pictures and answered its question (Q33) with "Go beyond level 3". The
yardstick stays two well-known city games in their normal settings, as a yardstick only: nothing of
them is copied or imitated, and no figure about them is used here.

![Level 3 (left) and level 4 with every part (right), the street by day](pictures/realism-beyond-3/l3-l4-street-day.jpg)

| level 4 with | what a person sees | GPU frame, 1920 x 1080, 1 sample | against level 3 | held on the GPU | exact |
|---|---|---|---|---|---|
| no part (level 3) | E9's recommended level | 3.36 ms | | 243 MB | yes |
| `buildings` | roofs that differ: mansards with dormers, pitched slates, tanks on legs, copper turrets at corners; offices that step back; bays, shutters, arches | 3.56 ms | +0.20 | 261 MB | yes |
| `distance` | nothing, when it works: far blocks lose their detail | 3.23 ms | −0.13 | 313 MB | yes |
| `leaves` | crowns with ragged edges and sky through them | 4.01 ms | +0.65 | 240 MB | yes, by the rule of section 5 |
| `skin` | people who walk, or stand and shift their weight | 3.09 ms | −0.27 | 242 MB | yes |
| `reflect` | the street in shop windows; on a wet night, lamps and shopfronts in the road | 3.77 ms (wet night 4.61) | +0.41 (+0.83) | 259 MB | yes |
| `wear` | dirt at the foot of near walls, hardly seen | 3.43 ms | +0.07 | 243 MB | yes |
| `light` | shadows a little more open | 3.36 ms | 0.00 | 243 MB | yes |
| `memory` | nothing | 3.34 ms | −0.02 | 201 MB | yes |
| every part but `leaves` | | 3.36 ms (wet night 4.22) | 0.00 | 304 MB | yes |
| every part | | 4.14 ms (wet night 5.11) | +0.78 | 297 MB | yes |

- **The skyline and the people change most.** From the roof, level 4's blocks no longer read as one
  box repeated: roofs pitch, corners carry turrets, offices step back. In the street, people walk.
  Leaves change the trees from balls to crowns. Reflections make the wet night; by day they are
  subtle. Wear and light are barely seen as made.
- **Every part stays exact.** The CPU reference draws all of it from exact operations, the same bytes
  on three targets, and the GPU holds W1 at every view (99.9 % within 1 to 6 levels of 255, every
  differing owner on an edge), the cut-out leaves included, by one rule (section 5).
- **Level 4 with every part is over the study's 4 ms** (4.14 ms median, 3.96 to 4.61), and the wet
  night more (5.11). **Without leaves it costs what level 3 costs** (3.36 ms, as level 3): skinned
  people and detail by distance pay for the buildings and the reflections. The wet night stays over
  (4.22 ms).
- **Memory goes the other way:** detail by distance holds three versions of every block (+70 MB of
  meshes); every part holds 297 MB with 1 sample against level 3's 243 and the study's proposed
  200 MB (Q30), though the part `memory` alone takes level 3 to 201 MB.

**Recommendation: take `buildings`, `distance`, `skin`, `reflect`, `light` and `memory` now; take
`leaves` once they cost less (cards near, crowns far); leave `wear` as made.** Section 9 has the
reasons.

## 2. The pictures

Each picture is the GPU's, 1280 x 720, 4 samples and 8x anisotropic filtering, as in E9. Level 3 is
level 4 with no part on, which is E9's recommended level 3 to the byte (its CPU picture of the street
by day is `eb40000ca0755d8a` either way).

### 2.1 Level 3 beside level 4

![The street by day: level 3, level 4](pictures/realism-beyond-3/l3-l4-street-day.jpg)

![The district from a roof: level 3, level 4](pictures/realism-beyond-3/l3-l4-roof-day.jpg)

![The street at night: level 3, level 4](pictures/realism-beyond-3/l3-l4-street-night.jpg)

![The corner by day: level 3, level 4](pictures/realism-beyond-3/l3-l4-corner-day.jpg)

Level 4 alone: [street by day](pictures/realism-beyond-3/L4-street-day.jpg),
[roof](pictures/realism-beyond-3/L4-roof-day.jpg),
[street at night](pictures/realism-beyond-3/L4-street-night.jpg),
[corner](pictures/realism-beyond-3/L4-corner-day.jpg).

### 2.2 A wet night

![The street on a night after rain, level 4](pictures/realism-beyond-3/L4-street-wet.jpg)

The same night at level 3, with its ground wet but nothing reflected from the frame:
[level 3, wet](pictures/realism-beyond-3/L3-street-wet.jpg).

### 2.3 One person walking

![Eight points of one stride, from the side, drawn by the CPU reference](pictures/realism-beyond-3/walk-strip.jpg)

### 2.4 Each part beside level 3

Left level 3, right level 3 with one part, in the view that shows it: buildings (from the roof),
leaves (the street), reflections (the wet night).

![Buildings, leaves, reflections, each beside level 3](pictures/realism-beyond-3/parts-buildings-leaves-reflect.jpg)

Wear (the corner), light (the street by day), buildings again (the corner, where the turret stands).

![Wear, light and the corner's turret, each beside level 3](pictures/realism-beyond-3/parts-wear-light-corner.jpg)

## 3. What each part costs

`spikes/frame` with `SPIKE_LEVEL=4` and `SPIKE_L4`, the method of E9: the time from encoding a frame
until the GPU has finished it, the median of 60 frames, for the six views of E9 (street, corner and
roof, by day and at night) in three runs that take the variants in turn; the wet night is timed apart.
"Level 3" is level 4 with no part.

| level 4 with | GPU frame, 1 sample: median of 18 (range) | 4 samples, 8x anisotropic | wet night, 1 / 4 samples | draws, street by day | triangles drawn, street by day | held on the GPU, 1 / 4 samples | CPU reference, street by day, 1280 x 720 |
|---|---|---|---|---|---|---|---|
| no part (level 3) | 3.36 ms (3.26 to 3.72) | 3.52 ms | 3.78 / 3.93 ms | 62 | 1,767,884 | 242.7 / 325.6 MB | 517 ms |
| `buildings` | 3.56 ms (3.39 to 3.93) | 3.75 ms | 3.99 / 4.13 ms | 62 | 1,905,220 | 260.5 / 343.4 MB | 549 ms |
| `distance` | 3.23 ms (2.94 to 3.51) | 3.35 ms | 3.57 / 3.70 ms | 62 | 1,548,252 | 312.5 / 395.5 MB | 486 ms |
| `buildings`, `distance` | 3.28 ms (3.02 to 3.60) | 3.39 ms | 3.65 / 3.79 ms | 62 | 1,581,442 | 330.3 / 413.3 MB | 504 ms |
| `leaves` | 4.01 ms (3.84 to 4.44) | 4.14 ms | 4.50 / 4.65 ms | 62 | 1,629,772 | 239.9 / 322.8 MB | 558 ms |
| `skin` | 3.09 ms (2.99 to 3.81) | 3.24 ms | 3.52 / 3.65 ms | 38 | 1,767,884 | 241.9 / 324.9 MB | 526 ms |
| `reflect` | 3.77 ms (3.58 to 4.10) | 3.97 ms | 4.61 / 4.77 ms | 62 | 1,767,884 | 259.3 / 342.2 MB | 552 ms (wet 607) |
| `wear` | 3.43 ms (3.34 to 3.79) | 3.61 ms | 3.84 / 4.00 ms | 62 | 1,767,884 | 242.7 / 325.6 MB | 533 ms |
| `light` | 3.36 ms (3.27 to 3.73) | 3.53 ms | 3.79 / 3.93 ms | 62 | 1,767,884 | 242.7 / 325.6 MB | 530 ms |
| `memory` | 3.34 ms (3.25 to 3.84) | 3.51 ms | 3.77 / 3.90 ms | 62 | 1,767,884 | 200.5 / 283.5 MB | 535 ms |
| every part but `leaves` | 3.36 ms (3.22 to 3.71) | 3.49 ms | 4.22 / 4.39 ms | 38 | 1,581,442 | 304.0 / 387.0 MB | 534 ms |
| every part | 4.14 ms (3.96 to 4.61) | 4.27 ms | 5.11 / 5.29 ms | 38 | 1,478,274 | 297.0 / 379.9 MB | 565 ms (wet 633) |

The twelve were measured in one run, with the vertex stage of level 3 wherever `skin` is off
(section 5). The district holds 1,930,368 triangles
at level 3 and 2,674,904 with every part (three versions of each block, 1,597,768 in 91 chunks, and
1,077,136 in 778 copies of 12 models).

- **The parts add up.** Their changes one by one sum to +0.76 ms; every part together measures +0.78.
- **The leaves are the dearest part** (+0.65 ms; +0.72 on the wet night): a
  card's pixel reads a texture before it is kept, in the prepass, the main pass and each shadow map.
  How much each pass pays was not measured apart.
- **Two parts make the frame cheaper.** `skin` draws each person once (38 draws in the street where
  level 3 makes 62, 778 copies where it makes 2,146); `distance` draws 12 % fewer triangles in the
  street. Together they pay for `buildings` and `reflect`.
- **The reflections cost by what reflects:** +0.41 ms by day (glass), +0.83 on the wet night (the road
  and the pavement too), and a second 16-bit target (+17 MB).
- **Memory:** `memory` takes 42 MB off for no time; `distance` adds 70 MB (all three versions held),
  `buildings` 18 MB, `reflect` 17 MB. The CPU reference grows from 517 to 565 ms a frame (633 on the
  wet night), on one thread.
- **What fits in 4 ms on this GPU at 1920 x 1080:** level 3 with every part but `leaves`, by day and
  at night (3.36 ms median, 3.22 to 3.71). Not the leaves on top (4.14), and not the wet night with
  reflections in any combination measured (4.22 at best). No budget is raised here.

## 4. Each part

### 4.1 Buildings that are not boxes

By rule, from a style number of each building's seed, so no draw of the rule's own stream moves and
every building keeps its place:

- **Rowhouses**: a mansard with a dormer over every bay on one style; bay windows over one bay in three
  on another; shutters on a third; arched heads over the upper windows on the fourth. The top floor's
  windows are shorter on every style (a panel of wall closes their upper part), and the ground floor
  is banded with stone across its piers, so it reads unlike the floors above.
- **Shops**: a pitched roof of slates behind the parapet on two styles, a water tank on legs on the
  others; oriels, shutters or arches on the floors above the shop.
- **Offices** of seven floors or more set their top two floors back behind a terrace with a rail.
- **Corner turrets** at each corner of a block of shops or offices: eight-sided, a floor higher than the
  building under them, with the facade's windows and a roof of copper.
- **Detail by distance** (a part of its own, `distance`): each block is built three times, near (with
  level 4's detail), full (level 2's) and bare (volumes), and each version is drawn only within its
  distance from the camera (within 90 m, 90 to 260 m, beyond), by the same Rust for both renderers.
  In the street by day it draws 1,548,252 triangles where level 3 draws 1,767,884
  (12 % fewer), and with `buildings` 1,581,442 where `buildings` alone draws 1,905,220 (17 % fewer);
  the shadow maps lose as many. The price is memory: all three versions are held, 136 MB of meshes
  against 66 (section 3). A block changes version when the camera crosses 90 or 260 m from it, with
  nothing to blend the change; it was not looked at in motion.

What it took: 3 minutes by the commits' clock (13:56 to 13:59) and 200 lines of Rust in `district.rs`, then 6 minutes for a parapet that the two renderers disagreed about (section 5); the three bands came with level 4's base (13:50 to 13:56, 153 lines with the switches). What is still missing: every building on a lot of the same depth, one window kind
behind its surrounds (the painted glass is one pattern), no balcony that one can stand on, no shop sign
with lettering, roofs that are still one plane each.

### 4.2 Leaves cut out of cards

The tree's crown is 112 cards of 1.4 m, each two faces back to back, around the crown of level 3's
tree, lit with the crown's outward normals so it reads as one mass with ragged edges. The leaves are a
layer made by rule: 110 ellipses with a vein, in four greens, alpha 255 on a leaf and 0 between.

**The cut decides which thing owns a pixel**, so the CPU reference reads a texture in its structure
pass (and in its shadow maps), as the GPU discards there. The rule both use: **a card's pixel stays where
the nearest texel of the leaf layer, at the level its distance asks for, has alpha of a half or more.**
A nearest texel at a whole level changes only where the two renderers round a coordinate across a
texel's edge; a filtered alpha would change wherever it sits near a half. With the cut, the leaves move owners by 4 to 6 pixels a scene against level 3 (12, 12 and 44 apart against 8, 8 and 38, every one on an edge): the cut's edges are edges like any other.

What it took: 5 minutes (13:59 to 14:04) and 326 lines: 68 of WGSL, 86 in the reference's cut, 46 for the layer of leaves. What is still missing: one tree shape everywhere, no branches inside the crown, no
leaf that moves, and cards that show their edges when seen flat on from close by.

### 4.3 People who walk like people

The person of level 3 on a skeleton of 13 bones (pelvis, spine, head; thigh, shin and foot, upper arm
and forearm on each side), written as text with each part's parent
([models/l4/person.toml](spikes/models/l4/person.toml), 4,120 bytes). A vertex within 12 cm of a joint
belongs to both bones there, at most half to the other one. A walk and an idle by rule, from the
engine's own exact sine: the legs swing from the hips and bend at the knee as they come forward, the
arms swing against them and bend at the elbow, the shoulders turn against the hips, the body rises
twice a stride; standing, a person breathes, shifts their weight and turns their head. Two in three
walk. Skinned on the GPU (the bones in a storage buffer, two per vertex) and by the same arithmetic for
the CPU reference; no motion file is used (none was needed, so none was fetched).

What it took: 5 minutes (14:04 to 14:09) and 500 lines: the person's text (231), weights and poses (124), 20 of WGSL, and the strip's command (32). What is still missing: the people stay where they are (the study's traffic would
move them), one body for everyone, no faces or hands that close, clothes that do not fold.

### 4.4 Reflections, and a wet night

What glass and wet ground reflect is taken from the frame itself: the main pass leaves each pixel's
light without its reflection and writes how reflective it is into the spare channel of its 16-bit
target; a reflection pass walks the reflected ray through the frame's depth (40 growing steps, then
four halvings) and takes the frame's light where the ray passes behind something, the sky (or the
street below the horizon) where it does not, faded toward the frame's edges and fogged at the pixel's
distance. The CPU reference does the same on its own frame. The switch `wet` (the time "wet", a night
after rain) makes ground-level surfaces darker and glossy, with puddles by rule (value noise of
whole-number hashes) and the lamps' sharp shine in them.

What it took: 6 minutes (14:09 to 14:15) and 363 lines: 152 of WGSL, 108 in `look2.rs`, 36 in the reference. What is still missing: what is off the frame is not reflected (a lamp behind the
camera is missing from a puddle); reflections are sharp where wet stone would blur them; no rain falls.

### 4.5 Wear, light and memory (done as time allowed)

- **Wear** by rule: dirt rising from the foot of walls for about a metre and a half, streaks down them,
  grime in patches on the ground. A person sees it at the foot of the walls near the camera; further
  away it is lost.
- **Light**: light from the sunlit ground onto faces that look down or sideways, more sky in shadow, a
  haze that takes the sun's color toward the sun. Small; the shadows open up a little.
- **Memory**: with every layer made by rule no relief array is held (it is flat); the corner shadow's
  two targets in 8 bits; the prepass's normals in 8 bits a channel. The CPU reference reads them as the
  GPU stores them, so the comparison holds.

What they took: 3 minutes for the three (14:15 to 14:18) and 168 lines, 53 of them WGSL.

## 5. What stays exact

**The CPU reference draws all of level 4 from exact operations**, and nothing in it is presentation only
(anti-aliasing and anisotropic filtering stay outside the comparison, as before). Level 4's street by
day is the same picture on arm64 macOS, x86-64 macOS (Rosetta 2) and x86-64 Linux (Docker, a musl
build): `8d60220b74d0f7d3`, owners `b65ce959fa75355d`; the wet night too, `629e322e27147a0d`. GitHub's
runners were not tried. Levels 0 to 3 keep every hash they had (street, night and roof, nine views of E9 checked
before and after each part).

**The GPU's frame against the CPU reference's**, 1280 x 720 (921,600 pixels), 1 sample:

| level 4 with | street by day: owners apart (off an edge), 99.9 % within, mean | street at night | roof by day | wet night |
|---|---|---|---|---|
| no part (level 3) | 8 (0), 2, 0.040 | 8 (0), 1, 0.029 | 38 (0), 4, 0.082 | 8 (0), 1, 0.027 |
| `buildings` | 8 (0), 2, 0.040 | 8 (0), 1, 0.028 | 17 (0), 4, 0.078 | 8 (0), 1, 0.026 |
| `distance` | 8 (0), 2, 0.040 | 8 (0), 1, 0.029 | 38 (0), 4, 0.081 | 8 (0), 1, 0.027 |
| `buildings`, `distance` | 8 (0), 2, 0.040 | 8 (0), 1, 0.028 | 21 (0), 4, 0.079 | 8 (0), 1, 0.026 |
| `leaves` | 12 (0), 3, 0.039 | 12 (0), 2, 0.029 | 44 (0), 5, 0.083 | 12 (0), 2, 0.027 |
| `skin` | 8 (0), 2, 0.040 | 8 (0), 1, 0.029 | 37 (0), 4, 0.082 | 8 (0), 1, 0.027 |
| `reflect` | 8 (0), 2, 0.049 | 8 (0), 2, 0.031 | 38 (0), 5, 0.083 | 8 (0), 2, 0.033 |
| `wear` | 8 (0), 2, 0.039 | 8 (0), 2, 0.028 | 38 (0), 5, 0.084 | 8 (0), 2, 0.027 |
| `light` | 8 (0), 3, 0.050 | 8 (0), 1, 0.029 | 38 (0), 5, 0.083 | 8 (0), 1, 0.027 |
| `memory` | 8 (0), 2, 0.044 | 8 (0), 1, 0.030 | 38 (0), 4, 0.082 | 8 (0), 1, 0.028 |
| every part but `leaves` | 10 (0), 3, 0.061 | 10 (0), 2, 0.030 | 20 (0), 5, 0.084 | 10 (0), 2, 0.033 |
| every part | 15 (0), 4, 0.057 | 15 (0), 2, 0.030 | 26 (0), 6, 0.085 | 15 (0), 2, 0.033 |

- **Every part holds W1** at every view: 99.9 % of pixels within 1 to 6 levels of 255, every differing
  owner on an edge. Pixels more than 8 levels apart away from an edge are at most 117 of 921,600
  (`reflect`, the street by day; where they lie was not looked at), against the study's 318 at
  level 0.
- **The comparison found a fault of mine, again a tie of faces in one plane:** with `buildings`, the
  back parapet of one office lay in the plane of a taller neighbour's side wall (two pixels on a roof,
  owned by different buildings away from an edge). At level 3 both renderers broke the tie alike; level
  4's setback cut the wall into other triangles and they broke it apart. The parapet now stands 2 cm
  into the lot behind. The district has the same tie at levels 0 to 3, left as it is so that their
  hashes hold; a rule that no face of one building lies in the plane of another's belongs in the
  district's checks (section 8).
- **The study's probe found a second fault, after this report was first pushed:** level 4's skinning
  sent every vertex through `skinned` and normalized every normal, at every level. That changed level
  0's GPU frame (other picture hashes, 6 owners apart where there were 3, all on an edge) and cost
  about 0.05 ms in every frame without skin; the float-owner variant of the probe did not compile at
  all. Without `skin` the vertex stage is now level 3's to the instruction: the probe's output at
  level 0 is the same as before this piece in every line but the times, and level 3's roof view is
  back to E9's 38 owners apart. Every figure here is measured after the fix.
- **Where the two part:** the reflections take the frame's light, which the GPU keeps in 16-bit floats
  and the CPU in 32, and each marches its own depth; the 8-bit targets of `memory` round alike on both (the CPU reference quantizes as the GPU
  stores), so they cost nothing in exactness.

**The structure check with cut-outs.** W1 (Q21) holds structure to at most 64 owners apart per scene,
all on an edge. The leaves are the only part that adds to the count by a cut; with every part on, the views count 15, 15 and 26, all on an edge (section 5's table). **Proposed rule:** a cut-out is decided in both renderers by the nearest texel
of a mip level chosen from the pixel's distance (never by a filtered alpha), and a pixel where the
owners differ is on an edge if any neighbour in the reference has another face, which is already how
the check reads it: the cut's edge is an edge. With that, W1's 64 needs no change at these scenes; a
scene thick with foliage should be measured before a count is fixed for it.

## 6. What still separates the picture from the yardstick

Said plainly, for a person who expects the owner's yardstick:

- **The streets are empty of life.** Nothing moves in a still picture; in the game the study's traffic
  and walkers would, but this study did not draw them moving.
- **The city is one district of one kind of street.** Every block is a grid block; there is no hill, no
  river, no bridge, no park with paths that wind, no landmark beyond the turrets.
- **Materials are made by rule** and read as clean: no photograph's grain, no posters, no lettering on a
  sign, no litter; wear helps only near the camera.
- **People are mannequins** that walk well and look plain; cars are one shape per body, with no interior.
- **Trees are one tree**, repeated and turned.
- **Light is simple**: no light that bounces from wall to wall, no soft shadow under a cloud, no volumetric
  glow in the night air, and reflections only of what is in the frame.

## 7. What the next step would cost

Not built, so not measured; each line is a design statement with the measurement it would need:

- **Life in the street**: the study's traffic (3.5) and walkers drawn moving: the skinned people need only
  their bones sent each frame (13 bones of 12 floats, 624 bytes a person a frame; 213,408 bytes for the district's 342 people), the
  cars their places. The cost to measure is the posing on the CPU and the upload.
- **A second kind of district** (a waterfront, a hill): the district's text needs roads that bend and
  ground that rises (the study's 4.9); the reference renderers need nothing new.
- **Signs with lettering, posters, litter** by rule: textures made by rule that hold text; a font made by
  rule in the engine.
- **Light from wall to wall**: a bounce taken from the frame (as the reflections are), written twice;
  the price is one more pass and the CPU reference's time.
- **Trees in kinds**: two or three trees written as text, each with cards.
- **A faster frame**: the leaves first: cards only in the near band of `distance`, level 3's crowns beyond, and
  the cut's cost measured pass by pass; then the wet night's reflections at half size, the reference
  doing the same. Each is written twice and held by W1; neither was built.
- **Toward 200 MB with every part** (Q30): of the 297 MB, meshes are 146 (vertices of 40 bytes, three
  versions of every block). Building the near and full versions only for blocks within reach, and
  vertices of 20 bytes (positions in 16 bits within a chunk, normals in 8), are the two steps; the
  part `memory` has already taken what textures and targets give.

## 8. What the engine would need

What changes in the study's order of work ([open-world.md](../open-world.md), section 7) beyond what
E9 listed ([realism.md](realism.md), section 6):

| piece | for which part | what changes |
|---|---|---|
| E7.2, models as text | `skin` | parts with a `parent` make a skeleton; weights by rule near joints; a pose as bones; skinning in the vertex stage and the same arithmetic in the reference |
| E7.3, the look | `reflect`, `wear`, `light`, `memory` | a reflection pass from the frame and its twin; the wet switch; wear and light by rule; 8-bit targets where the twin quantizes alike |
| E7.3, the check | `leaves` | the CPU reference's structure pass reads a texture for a cut-out material; the rule of section 5 |
| E7.5, a district from text | `buildings`, `distance` | styles per zone chosen from a lot's seed; mansards, bays, setbacks, turrets as rules; each block built in three bands and drawn by distance, by the same Rust for both renderers |
| E7.5, the district's checks | `buildings` | a check that no face of one building lies in the plane of another's (section 5's tie: the two renderers agree only by luck there) |
| E7.7, people in parts | `skin` | replaced by skinned people: one copy a person (778 copies in place of 2,146 at the district) |
| new | `distance` | the band's distances (90 and 260 m here) belong to the template, beside its budgets |

## 9. Recommendation

**Take `buildings`, `distance`, `skin`, `reflect`, `light` and `memory` into the reference game's
look now; take `leaves` once they cost less; leave `wear` as it is made.**

- **Those six cost what level 3 costs** (3.36 ms, as level 3, by day and at night, 1 sample, measured
  with `wear` on as well) and fit the study's 4 ms; they stay exact; they need no file. They change
  what a person notices first: the skyline, the people, and the night after rain.
- **The leaves are worth having and too dear as built** (+0.65 ms takes the frame to 4.14). The next
  step of section 7 (cards near, crowns far) is cheap to try and should be measured before they are
  taken.
- **The wet night is over 4 ms with reflections** (4.22 ms at best). Whether a wet night may cost more
  than a dry one, or its reflections must be drawn at half size, is the owner's to decide.
- **Wear, as made, is not seen**; it costs little (0.07 ms) and would need tuning, near the camera
  only, before it is worth keeping. **Light** costs nothing measurable and changes little; it can stay.
- **Memory is the cost that grows:** 304 MB with the six parts and `wear` (1 sample), over the proposed 200 MB.
  Detail by distance is most of it; section 7 says how it could shrink.

## 10. Limits of this work

- **One GPU, natively.** No browser, no phone; the probe workflow on this pull request runs level 0 on
  GitHub's runners, as before.
- **No file.** Level 4 fetches nothing: its 22 texture layers (the leaves among them) are made in the
  process by rule, and its person is text written here
  ([models/l4/person.toml](spikes/models/l4/person.toml), 4,120 bytes), so there is no file to list
  with a SHA-256 and a licence. No motion file was needed, so none was looked for further.
- **Left out:** rain falling, people and cars moving through the street, a second tree, the leaves'
  cost pass by pass, and anything played in motion rather than seen in still pictures.
- **A shared machine.** Runs above load 4 are left out (none reached it in the runs reported here);
  the first view a process times can read high.
- **One judge of the pictures so far**: this session tuned each part briefly; the owner judges.
- **Parts 5 to 7 were done briefly**, as time allowed; each is measured, none is tuned.
- **The walk was judged from a strip**, not from motion; nothing was played as a film.
- **Working times are this session's clock** (an AI agent on the spikes of E9), not a person's, and they
  leave out the engine's own work for each part.
