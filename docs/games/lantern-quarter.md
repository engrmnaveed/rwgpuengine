# Lantern Quarter — reference game 3 (draft spec)

> **Status: approved by the owner on 2026-12-06 (decision Q31), with its choices L1 to L6 as proposed.
> Nothing is built.** Drafted on 2026-11-30. It is the
> reference game of the template the [open-world proposal](../proposals/open-world.md) puts forward (its
> point W7), in the form of [River Town's spec](river-town.md). Approved,
> this page is the source of truth for what the game is. Original design: its own city, name, people,
> vehicles and art. Nothing of an existing game is copied, named or imitated.

## For the owner to decide

| # | choice | proposed |
|---|---|---|
| L1 | **What the game is:** one night shift of a courier in one district of a port city, on foot and at the wheel. | Yes. It needs everything the template has to prove (a car, a person, traffic, day and night) and nothing else. |
| L2 | **Nobody is hurt and nothing is a weapon.** A person in the way is nudged aside and says so; a crash costs coins and time. | Yes. The engine's first users are agents building for every age; fighting would pull features no other template needs. |
| L3 | **The size:** one district of 6 by 5 blocks, 545 x 358 m, about 690 buildings. | Yes. It is the district the study measured; a second district is a later game. |
| L4 | **All art is text:** models as shapes, textures by rule, no file. | Yes. Asset run A of the proposal is the evidence. |
| L5 | **The name** "Lantern Quarter" and the folder `examples/lantern_quarter`. | Yes, as a working title. |
| L6 | **Publishing** on the Pages site beside the other games. | Asked again when it is built, with the page to look at. |

## In one sentence

A port city's old quarter at dusk: you are a courier with a small car, you carry parcels between its
shops, houses and offices on foot and at the wheel while the lamps come on, and at dawn the depot counts
what the night earned.

## What it has to prove (why this game)

1. **A world off the grid:** a person who walks anywhere and a car that drives anywhere, stopped by walls,
   lamps and each other, with the same state on every machine.
2. **A look that is good to see:** textured streets under a sun that sets, shadows, lamps and lit windows
   at night, checked by an agent with no GPU and shown by both players within the template's tolerance.
3. **A district nobody drew by hand:** blocks, lots and buildings from a plan of text and a rule per zone.
4. **Streets that live:** cars that keep their lanes and their lights, people who walk and wait.
5. **Game code in Rust** that a cold agent can write and test: the jobs, the money, the clock.
6. **A cold agent can build it** from this page and the engine's own output.

## The player's view (1280 x 720 and up, landscape)

| where | what |
|---|---|
| the frame | the quarter from behind the courier's shoulder on foot, from behind the car at the wheel |
| top left | `Coins: 40`, and the hour: `21:30` |
| top right | the job: `Parcel for the bakery, Mill Street` / `2 blocks north` / `pays 12` |
| bottom middle | the hint: what just happened, or why nothing did ("The door is on the street side", "Get out to deliver") |
| in the world | a soft light over the place the job names; a lantern on the roof of the courier's car |

## Rules

1. **You walk.** The courier moves in any direction at walking pace and is stopped by walls, lamps, trees,
   cars and the edge of the quarter. Pavements are a step above the road.
2. **You drive.** Beside your car, one key or button gets you in; in it, the same gets you out when it
   stands still. The car speeds up, brakes, steers and reverses. It is stopped by everything a person is.
3. **Jobs.** The depot's board offers one job at a time: fetch a parcel at one door, bring it to another.
   Walk into the light at the first door to take it and into the light at the second to hand it over. Both
   are done on foot. A job pays more the sooner it is done, and never less than its floor.
4. **The streets.** About 120 cars and 300 people use the quarter. Cars keep to their lane and stop at red.
   You need not: nothing punishes a red light but the car that comes.
5. **A crash** costs coins for the repair (more at speed) and stops both cars for a moment. A person in
   your way steps or is nudged aside and says so; nobody is hurt, and a car cannot go faster than a walk
   while a person touches it.
6. **Day and night.** The shift starts at 18:00 and ends at 06:00; an hour is one minute. The sun sets at
   20:00, the lamps and windows light, some doors open only at night (the bakery from 04:00).
7. **The end.** At 06:00 the depot counts: jobs done, coins earned, repairs paid. There is no losing; a
   better night is more coins.

The pay, the prices and the clock are starting values. The game piece tunes them so that a careful first
night earns something and a reckless one barely breaks even, and the `shift` playtest proves it.

## Controls

- **On foot and at the wheel:** keys or a stick on the screen to move and steer; one button to get in and
  out. Everything is reachable by touch alone.
- **Camera:** it follows. Drag or two fingers to look around; it swings back behind you when you move.

## The quarter

From the plan of text, by a rule per zone, as in the proposal's spike:

| zone | blocks | what stands there |
|---|---|---|
| row houses | the outer ring | terraced houses of two and three floors, pitched roofs, a door and a step, back gardens |
| shops | the middle streets | a shop front and an awning below, flats above, signs that glow |
| offices | four blocks at the heart | five to twelve floors, a lobby, plant on the roof |
| the park | one block | grass, sixteen trees, lamps |
| the depot | one lot at the south edge | the courier's yard: where the shift starts and ends |

Streets have names from a list in the scene's text; doors have numbers. Lamps stand every 25 m, trees
along the pavements of the houses and shops.

## The things as models

Each is a model written as shapes with textures by rule, no file.

| model | notes |
|---|---|
| the courier's car, and four other cars | a body from an outline, glass, wheels, lamps that glow |
| a person, in five builds and colors | parts with pivots that swing in a walk |
| street lamp, tree, bench, bin, post box, the depot's board | street furniture; the lamp gives light |
| the three kinds of building | made by rule from their lot, not written one by one |

## What the engine has, and what this game pulls

| already there | used for |
|---|---|
| text files with a schema, `check`, playtests, the event log, the frame report, the two players | all of it |
| props, signals, `[[connect]]`, labels, `screen_pos` | the HUD, the hint, the jobs' wiring where data can say it |
| the camera as state and by touch | looking around |

| new, pulled by this game | why it cannot be done without |
|---|---|
| free places and headings in one world with cells (proposal 4.2) | a person and a car that are not on cells |
| owned physics on the ground plane (4.6) | driving, colliding, being stopped by a wall |
| models as text with textures by rule, and the look (4.3, 4.4) | a quarter that is good to see |
| a district from a plan, made block by block (4.9) | nobody writes 690 buildings |
| traffic and people on the road network (4.10) | streets that live |
| people in parts; the sound list (4.7, 4.8) | walking; an engine's hum, a door's bell |
| game code in Rust (4.11) | the jobs, the pay, the clock, the camera that follows |

Not pulled, so not built: weapons, fighting, police, damage that shows, insides of buildings, weather,
water, bicycles, a map on the screen, saving a night, a second district, speech.

## Playtests (all must pass in CI)

- `walk`: from the depot to a door two blocks away by script; a wall stops the courier and the event log
  names it; a reference picture at dusk.
- `drive`: get in, drive a block, turn, stop; then into a lamp on purpose: the event names the lamp, coins
  go down, the car stands.
- `deliver`: one whole job, fetched and handed over on foot, paid by the clock.
- `night`: the same camera at 18:00, 20:30 and 02:00: three reference pictures from the CPU reference.
- `streets`: an hour of steps with no input: every car in a lane, no crossing entered on red, counts of
  crossings taken within a range.
- `shift`: a whole night by script, to the depot's count. This is also the scene the budgets measure.

## Done when

- The six playtests pass on the three systems, and both players show the quarter within the template's
  tolerance (structure by a count of pixels, look by levels).
- Measured on the finished game and written into the template's budget rows: loading, one step, a
  reference frame, a GPU frame natively and in a browser, memory on the GPU, the exported folder's size.
- State hashes of `shift` are equal natively on three systems and in the web build.
- **A cold-agent run:** a fresh agent, an empty folder, `rwgpu new --template open-world` and this page
  from "In one sentence" to "The quarter". It passes if every rule is supported, `rwgpu check` is clean,
  its own playtests pass and its pictures read as a quarter at dusk.

## Pieces and agents

The engine's pieces are E6 and E7.1 to E7.7 of the proposal's order of work. The game itself is E7.8 (the
quarter, its models, its code, its six playtests, the measurements) and E7.9 (the cold-agent run), both on
Opus.
