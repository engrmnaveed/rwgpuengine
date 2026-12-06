# ADR 0034: Game code in Rust

- Status: accepted and built, 2026-12-06 (piece E6 of the [plan](../roadmap.md))
- Decided by: the owner for the interface's outline and the order of work (section 4.11 of the
  [open-world proposal](../proposals/open-world.md), approved 2026-12-06, decision Q32); this ADR for the
  rest, measured where it could be. No budget limit moved; the playtests and state hashes of every example
  as it was are unchanged.
- Builds on: [ADR 0005](0005-determinism-model.md), [ADR 0006](0006-fat-entities-and-game-trait.md) and
  [ADR 0011](0011-game-logic-data-first-rust-escape-hatch.md) (data first, Rust where data runs out),
  [ADR 0021](0021-wgpu-renderer-held-to-the-reference.md) (two halves), [ADR 0026](0026-cell-index-and-the-world-in-modules.md)
  and [ADR 0027](0027-events-at-scale-and-limits-on-work.md) (the index, events and limits).

## Context

Rust game code existed as an escape hatch: one `Systems::tick` after the built-in behaviours, a `Game`
trait, a binary calling `main_with`. It could read and change anything (`World::get_mut`), it reached no
web module, nothing held it to the same state on every machine, and nothing used it. River Town's people
and carts were left for it (decision D4, choice T3 of the [spec](../games/river-town.md)): walking along
roads needs the way along them, which no data rule says. Section 4.11 of the proposal outlines the
interface; free places (`f64`, E7.1) must fit it later and are not built here.

## Decision

**A game with code is a crate that depends on one crate of the engine, `rwgpuengine`,** and gives it a
`Game`: its systems, the prefabs that are roads, the prefabs its systems spawn. The crate shares the
project's folder (`Cargo.toml` beside `rwgpu.toml`), so the game's command, its tests and its web module
are built from where the project is. `rwgpu new PATH --code` writes the crate.

```rust
pub struct Walkers;
impl System for Walkers {
    const NAME: &'static str = "walkers";          // what `[scene] systems` lists
    const RUNS: Phase = Phase::AfterMovement;      // a named place in the fixed order of the step
    fn step(&self, world: &mut Step) { /* reads and changes through `world` */ }
}
pub fn game() -> Game { Game::new("river-town").roads(&["road", "bridge"]).spawns(&["person"]).system(Walkers) }
rwgpuengine::web_module!(game);                    // src/lib.rs; src/main.rs: rwgpuengine::main(game)
```

| question | options measured or weighed | chosen, and why |
|---|---|---|
| where a system runs | one place (as before); a number per system; **named phases** | three phases: `AfterInput`, `AfterMovement` (where the old hook ran: every oracle pin held), `AfterSignals`; within one, the order the game added them. A name says what a system sees; a number does not |
| a system's state | `&mut self` (the proposal's sketch); **`&self`** | `&self`: state lives in props, where `inspect` shows it, the state hash covers it and a playtest expects it. A system's own field would be invisible and unhashed |
| where code runs | every scene of a project; **the scenes that name it**, `[scene] systems` | a scene opts in. The valley, the catalog and the rules scene of River Town name nothing, so they play in every tool with no code and their seven playtests keep their hashes; a scene that names a system `rwgpu` lacks is refused (E0210), not run wrongly |
| what a system may do | the world (`get_mut`); **`Step`**, a view with named calls | `Step`: reads (`with`, `copies`, `find`, `entity`, props, `cell`, `at`, `blocker`, `taken`, `copy_on`, `terrain`, `roads()`, `input`, `random`) and changes made as a rule makes them: `put` (logs `moved` when wanted), `set` (keeps a prop's type, E0207 otherwise; `changed` when listened to), `enable` (an `action`, counts kept), `turn`, `spawn` (a `spawn` action's rules), `spawn_unchecked` (none: a walker on a road), `emit`, `say` (a `custom` event, built only when `World::wants` it) |
| free places (E7.1) | **the same calls for both** | `at` is a point, the middle of a thing's cells; `cell` is the cell it stands on. A free thing answers both from its point, so a system written now works on it |
| the road network | a data key on a prefab; **the game names road prefabs**; a scan per question | `Game::roads`; a road cell is one an enabled copy takes up, a question to the cell index (`copy_on`). `toward` reads a distance field made once per goal by a search over road cells and kept until a road changes (the index counts road changes); 300 walkers to one market cost one search. A new limit, 200,000 road cells searched per step (E0306), and `check_against_scans` makes every field again from a scan |
| how code reaches the CPU web module | a module per game; dynamic linking of a game's module into the engine's; an interpreter | **a module per game**: the CPU player's C ABI with the game linked in (`web_module!` exports `rwgpu_use_game`, which the page calls first). There is no stable Rust ABI between two wasm modules, and an interpreter is a second language. River Town's module is 668,635 bytes, the engine's alone 702,512: both under the row's 800,000, which now holds each game's module too |
| how code reaches the WebGPU player | the same: **the players' crate with the game linked in** | a crate per game in `players/` (`river_town_player`): `main_with_game` natively, `web::use_game` from a wasm-bindgen start function. The agent's half may not depend on `players/` (ADR 0021), so the game crate cannot build its own player; the players' crate is a few lines. River Town's web player is 915,901 bytes against the engine's 856,252 (its module 810,145 against 751,462; the row, 1,500,000, holds it) |
| determinism of code the engine did not write | trust; **three layers** | the game crate's `clippy.toml` refuses a clock, a hash map and a platform's sine and names the owned function; chance only from `world.random(n)`; and **the game's `test` plays every playtest again in its web module under Node** (it builds the module itself with cargo) and compares state hashes (E0404; W0402 when it cannot, an error in CI). An interpreter of wasm inside `rwgpu` was the other way: a dependency or thousands of lines |
| hot patching | patch the running code; **rebuild and replay** | from an edit of River Town's code to its streets playtests passing natively and in wasm32: 1.03 s (the native rebuild 0.19 s); the playtest replays from frame 0, nothing to patch |
| the engine as a dependency | crates.io; **a path (`--engine DIR`) or the public repository by git** | nothing is published (ADR 0019); publishing is the owner's decision |

**River Town's people and carts** are its first user, in `scenes/streets.toml`: five systems (settle,
walkers, carts, work, tally), two prefabs (`person`, `cart`), playtests `streets` (23 expects, a picture)
and `streets_build` (a tap builds a house; someone moves in the same step), nine unit tests. The valley
does not run them (below).

## Measured (an Apple M5 Pro)

| | before | after |
|---|---|---|
| `rwgpu` (`cli.binary_bytes`, limit 3,000,000) | 2,451,696 | 2,568,816 |
| the engine's CPU web module (`web.wasm_bytes`, 800,000) | 691,286 | 702,512; River Town's 668,635 |
| the players' web download (`players.web_download_bytes`, 1,500,000) | 849,835 | 856,252; River Town's 915,901 |
| River Town's slowest step (`river_town_step_us`, 1,000) | 130 µs (`town`) | 129 µs (`town`); the streets with people and carts 23 µs |
| one step of 50,000 actors (`sim_step_us`, 2,000) | 1,066 µs; `sim-bench town 50000` 1.07 ms (mean of 3) | 1,108 µs; 1.10 ms. The other worlds within 1 %, every state hash the same |
| an edit of River Town's code to its streets playtests passing, natively and in wasm32 | — | 1.03 s, five edits of five (the spike of the proposal: 0.13 to 0.29 s to rebuild) |
| a new game crate: first build, first `test` (wasm built), the next | — | 71 s, 3.1 s, 0.35 s |
| River Town's exported folder with its web player (`players.river_town_folder_bytes`, 1,600,000) | 951,355 | 1,030,383 |

**The acceptance run** ([cold-agent test #11](../experiments/2026-12-06-cold-agent-11.md)): a fresh agent with
`rwgpu new --code`, the project's AGENTS.md and a short description built a forest fire that spreads by
chance, as two systems, 6 playtests (137 expects) and 8 unit tests, the same state natively and in wasm32,
0 warnings, in 11 min 53 s; its tests notice each of 14 changes to its rules. What it stumbled on (stale
limits in AGENTS.md, tap input undocumented, no test helper with input, `inspect` by id) was fixed.

## Consequences

- `Game` is a struct now, `GameFactory` gives one per session; `DataOnly` and the `Game` trait are gone
  (`Game::data_only()`). Nothing outside the repository used them.
- A project with code is played by its own command and players; `rwgpu` refuses its scenes that run
  code (E0210) and plays the rest. `export web` and `serve` refuse a CPU module without the game (E0210).
- The gates play River Town with its own command, its own web modules and its own native player.
- **The valley has no people.** Putting them there (T3: "in this same town") changes every valley
  playtest's state hash and pictures, and walkers on the roads may take taps the playtests aim past them.
  That is the owner's call, not this piece's.

## Revisit when

A game needs code to run in every scene by default; free places (E7.1) add points to `put`; a game
spawns thousands of walkers with distinct goals (the road fields' memory); the owner publishes the crates.
