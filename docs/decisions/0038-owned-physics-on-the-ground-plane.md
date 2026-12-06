# ADR 0038: Owned physics on the ground plane

- Status: accepted and built, 2026-12-06 (piece E7.4 of the [plan](../roadmap.md))
- Decided by: the owner for the outline: physics owned and on the ground plane, no rented library, for a car
  that drives and collides and a person stopped by walls on level ground (decision Q27); `f64` with exact
  operations (Q26); a step of 1,000 bodies inside 2 ms on the reference machine (Q30, the open-world
  template's row). This ADR for the rest, measured where it could be. No budget limit moved; the oracles'
  pins, every state hash of `sim-bench` and every existing playtest's state hash are unchanged.
- Builds on: [ADR 0026](0026-cell-index-and-the-world-in-modules.md) (the cell index and its scans),
  [ADR 0027](0027-events-at-scale-and-limits-on-work.md) (events at scale, limits on work),
  [ADR 0034](0034-game-code-in-rust.md) (game code), [ADR 0035](0035-free-places-off-the-grid.md) (free
  places, `near`). The study: section 4.6 of the [open-world proposal](../proposals/open-world.md) and its
  spike `docs/proposals/open-world/spikes/motion/` (section 3.4: owned and Rapier, the same hash on every
  target; the owned one faster above two bodies and a ninth of Rapier's web bytes).

## Context

Free places (ADR 0035) stand anywhere and turn to any angle, but only game code moved them, by putting them
somewhere. A car that drives into a wall, a person who walks into a bollard and stops, a car that knocks a
person aside: each needs velocity, a shape, and something that says what overlaps what and pushes them
apart, the same on every machine. The spike did it in 250 lines over a grid of its own; the engine has the
cell index, game code, the event log and limits on work, and the physics must use all four.

## Decision

**A free thing with `body` is moved by owned physics on the ground plane.** Data says what it is; game code
says what its driver wants; the step moves it and pushes it out of what it overlaps.

```toml
[[entity]]
name = "car"
at = [4, 8]                                          # metres
body = { length = 4.4, width = 1.8, mass = 1200 }    # a box turned with its heading; else the circle of `radius`
drive = {}                                           # it drives like a car (power, brake, top, reverse, steer, grip, drag)
```

```rust
world.drive(car, throttle, steering);   // each -1 to 1, kept until changed
world.walk(person, [1.4, 0.0]);          // a body without `drive`: the velocity it walks toward
```

| question | options measured or weighed | chosen, and why |
|---|---|---|
| owned or rented | Rapier 0.36 (measured in the study: the same hash on every target, 43 packages, 4 proc macros, 1.4 MB of wasm); **owned, the spike's model** (Q27) | owned: the spike's car and walker, in `f64` and degrees, inside the world. Rapier stays the answer the day a game needs bodies that tumble, stack or hang from joints, with the owner, as Q27 says |
| what is data and what is code | the driver's controls in data (`drive = { keys = true }`); **what a body is in data, what its driver wants in code** | data says what a thing is and how it answers: `body` (its outline, `mass`, `bounce`) and `drive` (`power`, `brake`, `top`, `reverse`, `steer`, `grip`, `drag`, every one with a default from the spike). Code says what the driver wants, every step or once: `drive(id, throttle, steering)`, `walk(id, velocity)`. Keys, a traffic planner or a chase are all a few lines of code; a data rule for each would be a language. The example drives by keys in a dozen lines |
| a body's shape | circles only; **a circle or a box** (the spike) | a person is the circle of the entity's `radius`; a car is a box of `length` by `width` turned with its heading, which reaches half its diagonal: the index and `near` take that as its radius (writing `radius` too is E0105) |
| how a car drives | a tyre model; **the spike's**: push or brake along the heading, turn as it rolls, lose a share of the sideways slide each step | a throttle against the way it rolls brakes it, down to a stop exactly, then reverses it; it turns `steer` degrees a metre at full lock, less at speed (divided by 1 + 0.08 × speed); `grip` is the share of its sideways slide it loses each step; `drag` a share of its speed each second |
| how a person walks | forces; **a share of the way to its wanted velocity each step** (0.3, the spike's) | it faces where it wants to go; when something stops it, it stops there, or slides along it if it touches at an angle |
| what stops a body | every drawn thing; **what stops a mover**: solid, pushable and actor things on cells, as boxes of their covered cells; the ground's edge; other bodies | the cell rules already say what blocks; a body agrees with a mover about it. A tile, a trigger or a free thing without a body stops nothing |
| two bodies | positions only, each going back (the spike); **an impulse by mass** | each gives way, and changes speed, in proportion to the other's mass, keeping the smaller `bounce`: a car of 1200 knocks a person of 80 aside and hardly slows |
| the broad phase | a grid of its own (the spike); **the cell index** (ADR 0026, as 4.2 proposes) | a body is entered on the cells its circle touches (ADR 0035), now with a fact bit, `PHYS`, and a list of bodies in id order. `Index::obstacles` gives the blockers and bodies on the cells around a body, and one more all round; each is then measured exactly. Every move tells the index (`put_free`). Checking builds hold what each body touches to a scan of every entity, and debug builds compare the index with a rebuild after every step |
| the order in a step | after game code; **its own part after the wanderers**, before `AfterMovement` | game code that reads input sets the drivers' wishes in `AfterInput`; `AfterMovement` systems see where the bodies came to rest. Every body goes, in id order; then twice, each body against the blockers around it and the ground's edge, then against each body after it in id order (once a pair) |
| what the log says | every overlap; a hit above a speed; **a new contact above 0.5 m/s** | `hit`, a per-actor kind written through `World::wants`: the body, what it hit (`other`; none for the ground's edge), `speed` and `against` (`thing`, `body`, `edge`). A car pressed against a wall, or pushing someone along, writes one hit when it starts, not one a step: the world keeps the last step's contacts for the log alone, not as state. A bounce away and back is a new hit |
| bounding the work | none; **a limit per step** (ADR 0027) | 500,000 contact tests per step (E0308): past it the step's collisions stop there, with an `error` event; the rest of the step runs. A body can touch at most 256 cells wherever it stands (E0209, ADR 0035), a box by half its diagonal |
| time | per step; **seconds** | speeds are metres a second and the world takes `1 / [sim] tick_rate` seconds a step (`World::step_seconds`, from the project) |

**Shown:** `examples/car_yard`, a walled yard with bollards: the model catalog's car (with `body` and
`drive` added) driven by the arrow keys, and two people pacing. Playtest `into_the_wall` holds up: the log
says the car hit `east_wall` at 12.7 m/s at step 153 and, after bouncing back, at 1.7 m/s at step 183, and
it rests with its nose exactly on the wall's face. Playtest `knock` turns it into bo's path: it scrapes the
south wall and bumps bo at 2.2 m/s, and bo slides round it. Both pass natively and in wasm32.

## Measured (an Apple M5 Pro)

| | before | after |
|---|---|---|
| a step of 1,000 bodies, half cars and half people among solid blocks (`sim-bench bodies 1000`, the median of 400; Q30's row, 2 ms) | — | **0.59 ms** (the fastest 0.50); 7 `hit` events a step |
| the same with 5,000, 20,000 and 50,000 | — | 5.1, 22.6 and 61 ms: about 1.1 µs a body once the world outgrows the caches |
| the spike's own district, 500 cars and 500 walkers, `f64` (proposal 3.4) | 277 µs | — (another world: its own grid, no index, no events) |
| `sim-bench`, the five worlds of before at 1,000 to 50,000 | every state hash at 60 steps | the same, all 20; run in turn with main, the town of 50,000 1.06 ms a step against 1.07 to 1.11, and the others within noise |
| an entity in memory | 488 bytes | 496 bytes: the body boxed (`Option<Box<Body>>`), which most entities do not have; inline it was 632 |
| `load-bench`, the town of 50,000 loaded, run in turn four times | 79 to 86 ms | 79 to 84 ms |
| `rwgpu` (`cli.binary_bytes`, limit 3,000,000) | 2,386,768 | 2,436,656 |
| the CPU web module (`web.wasm_bytes`, 800,000) | 767,249 | 783,446; the car yard's own 720,120. A set of contacts cost 5 KB and a sort of them 6 KB, so the contacts are two runs grouped by body, found by a binary search |
| one step of 50,000 actors (`sim_step_us`, 2,000), River Town's check (`river_town_check_us`, 6,000) | 1,057 µs, 2,456 µs | 1,135 µs, 1,825 µs (every timing row within its limit, and within what the shared machine moves them) |

**The same state on five targets:** a unit test pins the end of a whole drive in the yard (throttle,
steering, the brake, two bollards, a person, the walls; 836bc690c0d00e10 and the car's exact place and
heading). It holds on arm64 macOS and on x86-64 macOS under Rosetta 2; the game's `test` replays both
playtests in wasm32 and reaches the same states; CI runs the pinned test on Linux, macOS and Windows.

## Consequences

- A free thing can be moved two ways: put somewhere by game code (ADR 0035), or with a `body`, driven or
  walked by game code and moved by the physics. A body put somewhere (`put_at`) keeps its velocity.
- A body is stopped by what stops a mover, and moves nothing on cells: a crate (`pushable`) stops a car as
  a wall does. The other way round, a body stops nothing on cells: a mover walks through it, since a free
  thing takes no cell (ADR 0035).
- A change to the motion (a constant, the order of a pass, an operation) changes the state of every scene
  with bodies, the yard's pinned drive and its playtests' exact places: such a change says so, as a change to
  a state hash does.
- The contacts of the last step are kept beside the state for the log; a world rebuilt at a frame from its
  state alone would write a hit for a contact that was already there.

## Revisit when

A game needs bodies that leave the ground, tumble, stack or hang from joints (Rapier, with the owner); a body
is neither a circle nor a box; crowds of thousands press together in one place (the contact limit, and the
broad phase's cells); a car needs gears, a handbrake or a trailer; the ground has slopes.
