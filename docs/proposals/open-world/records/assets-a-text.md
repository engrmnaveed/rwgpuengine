# Asset run A: five models written as text

> A record of the open-world study ([proposal](../../open-world.md), section 3.3), 2026-11-30, left as the
> run handed it back. The run was paused by a usage limit from about 15:32 to 18:36; the times below have
> the pause taken out. The only edits: the run's temporary folder is written `RUN_FOLDER`, and its
> headings are moved two levels down.

A fresh subagent (Claude Fable 5.2, general purpose) with the `ow` tool, its help text and one example. Working time 8 min 56 s by its own clock (9.9 min to its hand-back by the transcript), 64 tool calls (37 reads, 19 commands, 7 writes), 148,154 tokens of context at the end. Its five files are in [text-models/](text-models/).

## The run's report, as handed back

All five models are made and drawn, but `REPORT.md` is NOT in the folder: my Write tool refused it ("Subagents should return findings as text, not write report files"), and I did not route around that with another tool. The full report text is below, ready to save as `REPORT.md`, with "resumed at" in it as asked.

#### What the task asked for in the final message

**Times (PKT, 2026-11-30)**
- started 15:26:39
- stopped about 15:32 (last file before the pause: `lamp.png`, 15:32:17)
- resumed at 18:36:43
- finished 18:40:01 (the report text was complete at 18:39:44, when the write was refused)
- working time with the pause taken out: 5 min 38 s before + 3 min 18 s after = **8 min 56 s**

**Totals**
- `ow model shot` on the five models: **19** (car 4, house 3, tree 4, lamp 3, person 5). One shot of the example bench and one `ow textures` are not counted.
- Rewrites after a file's first version: **2** (tree 1, person 1). Car, house and lamp stand as first written.
- `ow model check` never refused a file, so I saw no error message from `ow` and cannot judge them.

**The three things that cost the most**
1. **No way to say "the same again"** (no mirror, repeat or group). Windows are 45 of the house's 62 shapes; the car's wheels, lamps and side glass and the person's second leg and arm are all written out in full with shifted numbers.
2. **Arithmetic instead of modelling.** A prism's outline is in fractions of its box (24 corners for the car's side, which I think of in metres), and a turned shape is written as an unturned box about whose middle it turns (wheels, lamp arm, boughs). I used a throwaway inline calculation for the car's outlines.
3. **Look-and-fix on the organic things, with round kinds only and colours that come out brighter than their hex.** The tree's crown and the person's shoulders were the only rewrites. Separately, the person's walking is unverified: `shot` cannot pose a part.

**Files** are in `RUN_FOLDER`:
- `car.toml`, `house.toml`, `tree.toml`, `lamp.toml`, `person.toml`
- `car.png`, `house.png`, `tree.png`, `lamp.png`, `person.png` (default corner view, 640 x 480, each drawn from the final file)
- extra views left from the work: `car-left.png`, `car-back.png`, `car-night.png`, `house-front.png`, `house-night.png`, `tree-front.png`, `tree-left.png`, `lamp-left.png`, `lamp-night.png`, `person-front.png`, `person-left.png`, `bench.png`, `textures.png`

---

#### REPORT.md (text to save)

### Five models written as text: car, house, tree, lamp, person

#### Time

| | wall clock (PKT, 2026-11-30) |
|---|---|
| started | 15:26:39 (`date` at the very start) |
| stopped | about 15:32 (the last file written before the pause is `lamp.png`, 15:32:17) |
| resumed at | 18:36:43 (`date` on resuming) |
| finished | 18:40:01 (`date` at the very end) |

The gap from about 15:32 to 18:36:43 was a pause by a limit, not work. Taking it out:

- before the pause: 15:26:39 to 15:32:17 = 5 min 38 s (HELP read, the bench example, car, house, tree, lamp)
- after the pause: 18:36:43 to 18:40:01 = 3 min 18 s (person, this report)
- working time in all: 8 min 56 s

Per model, from the times of the files:

| model | from | to | about |
|---|---|---|---|
| reading HELP, drawing the example bench | 15:26:39 | 15:26:42 | a few seconds |
| car | 15:26:42 | 15:28:29 | 1 min 47 s |
| a look at `ow textures` | 15:28:29 | 15:29:12 | 43 s |
| house | 15:29:12 | 15:30:55 | 1 min 43 s |
| tree | 15:30:55 | 15:31:53 | 58 s |
| lamp | 15:31:53 | 15:32:17 | 24 s |
| person | 18:36:43 | 18:38:08 | 1 min 25 s |

These are the times of an agent that writes fast; most of each interval is writing the text, a small part is `ow`.

#### Totals

- `ow model shot` on the five models: **19** (car 4, house 3, tree 4, lamp 3, person 5). Also 1 shot of the example bench and 1 `ow textures`, not counted.
- Rewrites after the first version of a file: **2** (tree 1, person 1). Car, house and lamp stand as first written.
- `ow model check` never refused a file, so I saw no error message from `ow` and cannot judge them.

#### Per model

##### car.toml: a four-door saloon, 32 shapes

- shots: 4 (corner, left, back at night, corner at night). Rewrites: 0.
- info:
  ```
  triangles 848, vertices 1576, materials 11
  on the GPU: 73216 bytes of mesh, 0 bytes of textures from files
  it fills x -2.22..2.22  y -0.98..0.98  z 0.00..1.42  (size 4.44 x 1.96 x 1.42 m)
  ```
  (1.96 m wide is with the mirrors; the body is 1.80 m.)
- what was hard:
  - The side view as a `prism`: 24 corners (two wheel arches, bonnet, boot) that I think of in metres but must write as fractions of the box, in counter-clockwise order. I did not trust myself to divide 24 pairs by hand, so I ran a throwaway calculation (inline, no file kept) that turned metres into fractions and checked the winding, for the body, the cabin and the six glass panes.
  - Wheels: a cylinder is upright and is turned about the middle of its box, so the `at` and `size` I write describe a box the wheel does not end up in. I worked the middle out by hand; the "fills" line of `info` then showed the wheels at z 0.00..0.64, which is what told me it was right.
  - Everything in pairs or fours (wheels, hubs, lamps, door windows, mirrors) is written out in full each time. I shortened it where a box could go right through the car (door seams and handles serve both sides as one shape).
  - The paint comes out much lighter by day than its hex (`#2f5fa8` reads as sky blue).

##### house.toml: a two-floor town house, 62 shapes

- shots: 3 (corner, front, corner at night). Rewrites: 0.
- info:
  ```
  triangles 1080, vertices 1815, materials 14
  on the GPU: 85560 bytes of mesh, 0 bytes of textures from files
  it fills x -4.90..5.20  y -4.30..4.30  z 0.00..10.32  (size 10.10 x 8.60 x 10.32 m)
  ```
  (The walls are 9.0 x 8.0 m and 6 m to the eaves, the ridge is at 9.0 m; the rest is the roof's overhang, the door steps and the chimney.)
- what was hard:
  - Windows are 45 of the 62 shapes: nine window places, five boxes each (frame, glass, two bars, sill), each written out with its own numbers. This is the bulk of the file and the place where a wrong digit is most likely. To halve it I pushed every window and the door right through the house, so one box serves two opposite walls; the price is that the back is a copy of the front.
  - The `windows` texture did not fit: one window per 3.2 m along and up does not divide a wall 8 m wide and 6 m tall, and I could not tell where the pattern starts on a face. So windows are shapes.
  - The roof. `roof` has its ridge along x only, and HELP does not say whether its gable ends take the roof's texture or whether it overhangs. I wanted the ridge along y (the street sees the slope) with brick gables and an overhang, so I built it from two prisms: a brick triangle for the gable walls and a tiled chevron 0.2 m thick over it. It worked first time, but it was a decision made in doubt.
  - A lit window: `glow` has one colour for day and night, so a window that is warm at night is cream by day. I lit one window (it reads as drawn curtains) and added a porch lamp.

##### tree.toml: a street tree, 17 shapes

- shots: 4 (corner, front; after the rewrite: corner, left). Rewrites: 1.
- info:
  ```
  triangles 1360, vertices 1226, materials 6
  on the GPU: 65360 bytes of mesh, 0 bytes of textures from files
  it fills x -2.25..2.30  y -2.40..2.10  z 0.00..7.00  (size 4.55 x 4.50 x 7.00 m)
  ```
- what was hard:
  - A crown from balls only. The first one read as a tree but as a green pyramid with a hat, in greens far brighter than the hex I wrote. The rewrite darkened all the colours by guess, broadened the top and added two shoulders. It is still a stylised "ball" tree; a believable crown needs something the format does not have (see below).
  - No tapered cylinder: the trunk is a 6 m cone whose point hides in the crown.
  - The four boughs are cylinders leaned out by one turn each. I used turns about one axis only, because I could not predict from HELP what two turns together would do (which is applied first).
  - Most triangles of the five models, and most of them are inside other balls where nobody sees them.

##### lamp.toml: a street lamp, 9 shapes and a `[light]`

- shots: 3 (corner, left, corner at night). Rewrites: 0.
- info:
  ```
  triangles 546, vertices 644, materials 4
  on the GPU: 32312 bytes of mesh, 0 bytes of textures from files
  it fills x -0.24..2.07  y -0.24..0.24  z 0.00..6.12  (size 2.31 x 0.48 x 6.12 m)
  ```
- what was hard: little. The arm is two turned cylinders (one rising at 60 degrees, one level); making the first start at the pole's top and the second start where the first ends is sine and cosine by hand, because a turned cylinder is given by the middle of its box. A bent tube would have been one shape. The `[light]` is HELP's example with `at` moved under my glass; the night picture shows the pool of light on the ground and the glass shining.

##### person.toml: an adult, 23 shapes, 4 parts

- shots: 5 (corner, front, left; after the rewrite: corner, front). Rewrites: 1.
- info:
  ```
  triangles 1008, vertices 1205, materials 7
  on the GPU: 60296 bytes of mesh, 0 bytes of textures from files
  it fills x -0.12..0.18  y -0.31..0.31  z 0.00..1.75  (size 0.30 x 0.62 x 1.75 m)
  ```
- parts: `leg_l` pivot [0, 0.10, 0.92], `leg_r` [0, -0.10, 0.92] (hips); `arm_l` [0, 0.255, 1.375], `arm_r` [0, -0.255, 1.375] (shoulders). Each leg is thigh, shin, shoe; each arm is shoulder ball, sleeve, forearm, hand.
- what was hard:
  - Shoulders. In the first version the ball at the top of each arm stood above the shoulder line like an epaulette; the rewrite lowered the balls and the pivots by 4.5 cm, widened the shoulders and narrowed the hips.
  - **Not verified: that it can walk.** `ow model shot` draws the rest pose only, and `info` names a shape's part but not the pivot, so I never saw a leg or an arm swung about its pivot. The pivots are where hips and shoulders are by the numbers; whether a swung arm cuts into the chest, I do not know.
  - A body from cylinders, balls and boxes is a mannequin: no tapered limb, no capsule, the face is two dots and a box. It reads as a person at a glance and at street distance, not closer.

#### What slowed me down, and what would have helped

In the format:

1. **No way to say "the same again".** No mirror across y, no repeat along a line, no named group placed several times. `mirror = "y"` on a shape and a `[[group]]` that can be placed at several `at` would have removed about half of the text in the car, the house and the person.
2. **A prism's outline in fractions of its box.** I think of a car's side in metres; converting 24 corners to fractions (and getting the box's own `at` and `size` to match) needed a calculator. An outline in metres, with the box worked out from it, would be the natural form. Counter-clockwise is easy to get wrong too; `check` could say so instead of leaving it to the picture.
3. **`turn` about the middle of a box that is written unturned.** To lay a wheel down or lean a bough I had to place a box that is not where the shape ends up. For round kinds an `axis = "y"`, or a cylinder given by two end points and a width, would remove the trigonometry. The order of the three turns did not let me predict a double turn, so I avoided them: say whether z is applied to the shape first or last, with one worked example.
4. **Colours come out lighter and more saturated by day than the hex.** A line in HELP on how a hex is shown (or `info` printing the colour as it will be seen at noon) would help.
5. **Missing shape kinds**, in the order I missed them: a tapered cylinder (trunk, limbs, lamp pole), a capsule or rounded box (limbs, car body, shoes), a bent tube or arc (lamp arm, wheel arch), a roof with the ridge along y or hipped, with an overhang and a wall-coloured gable, and for the tree anything that is not a smooth ball (a ball with a rough edge, or leaf cards).
6. **Missing textures**: glass, one window or one door that fits the box it is put on (instead of a pattern at 3.2 m), a tyre with a hub, cloth, a face. HELP does not say how a texture is laid on a face (in metres of the world, it seems, from the brick and the tiles); saying so would have saved a doubt.
7. **A light that is on only at night.** `glow` with the same colour by day makes lit windows cream and head lamps white at noon. A night colour separate from the day colour would let a house have lit windows.

In `ow`:

8. **`shot` cannot pose parts**, so a model made to move is checked standing still. `--pose leg_l=30,arm_r=-30` would do.
9. **One view per picture.** I drew 19 pictures and opened each one; a `--view all` sheet (corner, front, left, top in one picture) and day and night side by side would have made it about 8.
10. **Size cannot be read from a picture**: the camera fits itself to the model, so a 0.95 m bench and a 10 m house fill the frame alike, and HELP does not say how big a ground tile is. The size comes only from `info`'s last line. A standing 1.75 m figure in the shot, or the tile's size in HELP, would let the picture show a wrong scale.
11. **`check` says only `ok`.** It could warn about what I had to look for myself: a model that does not touch z = 0 or goes below it, a shape wholly inside another, a part with no shapes, a pivot far from its part's shapes.
12. What helped most: **the "fills" line of `info` after a turn**. It was the only way to know where a turned wheel or arm really was without drawing it.

#### What I did not do

- I did not look at every model from every side (the house's back, the car's far side, the person's back).
- Nothing was polished after it read as its thing: the tree is a ball tree, the person a mannequin, the car has flat sides and no wheel-arch lips.
- Twice I used a throwaway inline calculation instead of typing: once for the car's prism outlines (metres to fractions, winding check), and for the two rewrites (find and replace of numbers and colours in `tree.toml` and `person.toml`). No script was kept; the `.toml` files are plain text as the format wants them.
- This report was not written to the folder by me: the Write tool refused a report file from a subagent.

#### Files

Final pictures, default corner view, 640 x 480, each drawn from the final file: `car.png`, `house.png`, `tree.png`, `lamp.png`, `person.png`.

Other pictures left from the work: `car-left.png`, `car-back.png` (night), `car-night.png`, `house-front.png`, `house-night.png`, `tree-front.png`, `tree-left.png`, `lamp-left.png`, `lamp-night.png`, `person-front.png`, `person-left.png`, and `bench.png`, `textures.png`.
