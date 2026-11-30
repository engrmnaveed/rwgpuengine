# Roadmap

Milestones after the MVP. Order and scope are proposals: guardrail 2 says **reference games drive every
feature**, so each milestone names the game need that pulls it in. Items marked **(Q#)** wait on a
decision in [open-questions.md](open-questions.md).

> **Out of date from M2 on.** On 2026-11-25 the owner set the target to **3D on the GPU (wgpu), native and web**
> ([direction update](vision.md#direction-update--2026-11-25-owner)). The milestones below were written for a
> 2D engine for learning games on tablets. They stay as a record until the 3D direction study replaces them.

## Now (2026-11-25, after the audit and the direction update)

1. ~~Audit~~: done ([report](audits/2026-11-25-architecture-audit.md)).
2. ~~First consolidation step, the players' paint path~~: done
   ([ADR 0018](decisions/0018-paint-path-for-players.md)).
3. ~~The name~~: done. The engine is **rwgpuengine** and the command is `rwgpu`
   ([ADR 0019](decisions/0019-name-rwgpuengine.md)).
4. ~~The 3D direction study~~: done. [The 3D architecture proposal](proposals/3d-architecture.md); the owner
   said to continue.
5. ~~Open-source readiness and the first public push~~: published on 2026-11-25 at
   <https://github.com/engrmnaveed/rwgpuengine>, licence Apache-2.0, with CI for Linux, Windows and macOS and
   the wasm check in the gate. The first run was green on all three systems, Windows included
   ([log entry](progress-log.md#2026-11-26--the-first-ci-run-is-green-on-linux-windows-and-macos)).
6. ~~The 3D core, GPU-free~~: built on 2026-11-26
   ([ADR 0020](decisions/0020-render-list-camera-and-cpu-reference-renderer.md)). The render list, the camera
   as session state and the CPU reference renderer with report and picking; Tiny Town plays in 3D from its
   unchanged files with unchanged state hashes.
7. **wgpu players natively** (step 3 of the proposal), in three pieces on the branch `gpu-players`:
   - ~~what wgpu can do on GitHub's runners~~: measured on 2026-11-26
     ([spikes README](proposals/3d-architecture/spikes/README.md#on-githubs-runners));
   - ~~the renderer, its check and the players' budgets~~: built on 2026-11-26
     ([ADR 0021](decisions/0021-wgpu-renderer-held-to-the-reference.md)). `rwgpuengine_gpu` draws the render
     list with wgpu, and `cargo xtask gpu` holds its picture to the CPU reference on Metal, lavapipe and WARP;
   - ~~a native window around it~~: built on 2026-11-26
     ([ADR 0022](decisions/0022-native-player-winit-and-rwgpu-play.md)). `rwgpu-player` plays a project in a
     winit window and `rwgpu play` starts it; it replays every example playtest to `rwgpu test`'s state
     hashes, and its window shows the reference's picture. Step 3 is done when this lands on `gpu-players`.
8. ~~The web player on wgpu~~ (step 4): done and on `main` on 2026-11-27. The same renderer on WebGPU in a
   browser, the CPU reference as the fallback, and `rwgpu export web`. Tiny Town is published at
   <https://engrmnaveed.github.io/rwgpuengine/>.
   - ~~release builds without local paths, and a repository check in the gate~~: built on 2026-11-26
     ([ADR 0023](decisions/0023-release-builds-without-local-paths.md)). `cargo xtask dist` builds every
     artifact with no path of the machine that built it, and both gates check that.
   - ~~the player on WebGPU, with the CPU fallback~~: built on 2026-11-26
     ([ADR 0024](decisions/0024-web-player-on-webgpu.md)). One module, 772 KB to download (budget 1.5 MB);
     `rwgpu serve` shows the town on WebGPU, or with the CPU reference renderer where the browser has no
     WebGPU; `cargo xtask gpu` plays every example playtest in a headless Chrome on both paths.
   - ~~`rwgpu export web`~~: built on 2026-11-26 ([ADR 0025](decisions/0025-rwgpu-export-web.md)). A project
     becomes a folder that any static web host serves, with the WebGPU player when one is found. Both gates
     play every exported example from a plain static host at `/` and under `/rwgpuengine/`. The owner decided
     to publish the town with GitHub Pages from this repository; the manual-only workflow ran from `main` on
     2026-11-27.
9. ~~The simulation at scale~~ (step 5): done and on `main` on 2026-11-28, in three pieces:
   - ~~the cell index and the world's storage~~: built on 2026-11-27
     ([ADR 0026](decisions/0026-cell-index-and-the-world-in-modules.md)). No rule looks at every entity any
     more. One step with 50,000 actors went from 2,659 ms to 14.1 ms, and is 0.88 ms without the event log;
     every state hash is unchanged, and 17 generated worlds pin that. Entities stay as they are: columns were
     measured and wait for a game at city scale. `world.rs` is split into modules (the audit's step 4, half
     of it).
   - ~~events at scale and limits on the work of a step~~: built on 2026-11-27
     ([ADR 0027](decisions/0027-events-at-scale-and-limits-on-work.md)). In a step, the first 256 events of
     each kind there is one of per actor are written and the rest counted; watching an entity writes all of
     its events. One step with 50,000 actors: 14.1 → 1.06 ms, within the new budget row of 2 ms; the example
     playtests print the same events, byte for byte. Five limits bound what a game file can make one step do
     (signals, actions, count changes, entities, taps), each with a code. A world without a ground is no
     longer ten times slower.
   - ~~the loader~~: built on 2026-11-28
     ([ADR 0028](decisions/0028-loader-as-a-pipeline-linear-and-limits-on-sizes.md)). `load.rs` is a pipeline
     (parse, resolve, check, build) and grows with the project: `rwgpu check` of 50,000 actors went from
     1,635 ms to 79 (budget `time.load_check_ms`, 250). A project's sizes have limits, E0209 (a town of
     500,000 actors is allowed). Everything an agent sees for a file that loads or fails is unchanged, and
     474 cases pin it (the audit's step 4, the other half).
   - Step 5's "done when" holds: with 50,000 actors one step takes 1.06 ms (budget 2) and loading and checking
     79 ms (budget 250), and every state hash is unchanged.
10. ~~Shapes as text and the town reference game~~ (step 6): done on 2026-11-30, in five pieces on the
    branch `river-town`. The game is River Town ([spec](games/river-town.md), approved by the owner on
    2026-11-28): a planning builder on a river valley, in three stages. It pulled five shapes (box, roof,
    wedge, cylinder, cone), quarter turns, placement by neighbours and terrain, and a camera that stays over
    the ground and works by touch. The town, its playtests and a cold-agent run pass. The step took the
    web module from 704,851 to 690,249 of 800,000 bytes and `rwgpu` from 2,334,496 to 2,418,416 of
    3,000,000; no limit was raised.
   - ~~shapes as text and quarter turns~~ (piece 6.1): built on 2026-11-28
     ([ADR 0029](decisions/0029-shapes-as-text-and-quarter-turns.md)). A prefab lists `[[shape]]` tables
     (box, roof, wedge, cylinder, cone); the engine bakes one mesh per prefab and turn and draws an instance
     per entity, in the reference renderer first and then on the GPU, with no scene of the gate failing and
     none of 6,000 random ones. Entities turn in quarter turns, footprint and all, and a `spawn` turns its
     copy by a prop. The frame report names each shape; `rwgpu check` warns about a shape outside its
     footprint (W0208) and two sides in one plane (W0209). `examples/river_town` is the catalog of the town's
     ten buildings at every turn, pinned as a picture in each view. Measured: a mesh per prefab against
     instances of unit shapes, how round a cylinder is (16 sides), what the shading rule costs. The piece
     adds 28,959 bytes to the web module (735,503 of 800,000); every older playtest keeps its hashes.
   - ~~the camera over the ground, and every camera move by touch~~ (piece 6.2): built on 2026-11-28
     ([ADR 0030](decisions/0030-camera-over-the-ground-and-by-touch.md)). However a move arrives, the camera's
     center stays over the ground's cells; in both players one finger pans a game with no mover, two fingers
     pan, zoom and turn (settling on a quarter turn), a tap of two fingers switches the view and of three goes
     home, and the page has buttons for the turns, the view and Home. The browser check touches the page and
     `rwgpu run` replays what it recorded to the same state and camera. No example's hash changed. Not tested
     on a real touch screen.
   - ~~placement by neighbours and terrain~~ (piece 6.3): built on 2026-11-29
     ([ADR 0031](decisions/0031-placement-by-terrain-and-neighbours.md)). A prefab's `place` lists the
     terrains a copy may stand on (`on`) and what must be beside it (`touching`), as one rule or a list of
     rules that must all hold; a refusal says `terrain` or `touching`, and `missing` says which rule. In the
     step it is a question to the cell index, held to a scan. With it: a cap of 300 "did you mean" hints per
     file (the owner's decision), and the three faults ADR 0028 found, fixed. River Town's prefabs have
     their rules, and `scenes/rules.toml` with the playtest `needs` proves each refusal of rule 3 and its
     hint. After the review, two load checks are linear again and a spawned copy covers at most 256
     cells. The piece adds 17,850 bytes to the web module (753,353 of 800,000); every older playtest keeps
     its hashes.
   - ~~the game~~ (piece 6.4): built on 2026-11-30, as data in `examples/river_town` with no engine
     change: a valley of 40 × 28 cells (the main scene), the HUD and the toolbar, rules 1 to 5 with a job
     card per stage, and the playtests `hamlet`, `village`, `turn_and_clear`, `town` and `charter` beside
     `needs` (each of 133 changes to the scene, made one at a time, fails one); the whole charter ends with
     16 of 220 coins to spare at the spec's prices. "A bridge to the far bank" is
     read as three bridge cells (the spec's "As built"). Measured on the finished town, in new budget rows:
     loading and checking, a step, a reference frame, a GPU frame, the exported folder. Before it, the texts
     no page shows left the web builds ([ADR 0032](decisions/0032-texts-no-page-shows-leave-the-web-builds.md)):
     the web module 754,801 → 691,697 bytes, the players' web download 889,568 → 848,376.
   - ~~the cold-agent run~~ (piece 6.5): run on 2026-11-30, [cold-agent run 10](experiments/2026-11-30-cold-agent-10.md).
     A fresh agent with `rwgpu new` and the spec from "In one sentence" to "Controls" built River Town in
     25 min 55 s: every rule supported, the bridge job read as three bridge cells (as here, and said so on
     the screen), `rwgpu check` clean, 4 playtests passing, a picture that reads as a town. Its playtests
     notice 19 of the 28 changes that `examples/river_town`'s noticed 11 of before `charter`. What it
     stumbled on was fixed in the docs it reads: the limits row on turning (stale since piece 6.1), a row on
     rules about where copies stand, counts on a disabled owner, the web player's camera buttons, a bar
     behind a toolbar, a Turn recipe, off-screen warnings on a large map, `--place` for a hidden cell. Its
     ten feature requests are in the record; none is built.
11. **Next: Rust game code** (step 7 of the proposal's section 7), with people and carts in River Town as
    its test. Its first piece, the interface between a game's Rust code and the engine, waits for the
    owner's yes. Then templates per kind of game (step 8), which needs the owner's choices; then demos, the
    MCP adapter and the desktop app.
   - For step 7, from River Town: the Village's job "a bridge to the far bank" counts bridge cells (three
     cells along one bank also count; no playtest does that). The exact check, the far bank reached from
     the near bank along roads and bridges, is step 7's: the same path question the walkers need.
   - From River Town's two builders (piece 6.4 and the cold agent of run 10), for the owner to place
     ([Q18](open-questions.md)): a tap on a cell in a playtest, a report of the connections no playtest
     fired, and "not equal" in a `when`. None is built.

## Before the direction update: pause, baseline, consolidate (owner's order, 2026-11-25)

Core feature work is **paused** at [baseline 2026-11-25](baselines/2026-11-25.md) (git tag
`baseline-2026-11-25`). The order from here:

1. **Owner review** of the baseline and the handoff notes.
2. **The senior architect session.** The owner starts a new session in this repository on a higher-end model
   (Fable 5.2, Extra mode) with the [brief](handoff/senior-architect-brief.md). It:
   - audits rwgpuengine against the vision;
   - consolidates the core and lays the complete platform foundation;
   - becomes the project's **main supervisor** from then on.

   Its plan, in approved steps, replaces the milestones below where they differ.
3. **Demos**: real games built with rwgpuengine on the consolidated platform, each with the procedural steps of
   how it was built (`BUILD.md`). They are also the foundation's acceptance test.
4. **The desktop app** for game producers, with agentic support through a bridge to Claude Desktop and
   other agent platforms later ([proposal](proposals/desktop-app.md)). It starts only after the foundation.

The M3 feature candidates below are the architect's backlog to judge.

## M1.5 — Close the loop on the idea (next)

- ~~Run the cold-agent test~~ — done: [run #1](experiments/2026-11-25-cold-agent-1.md) and
  [run #2](experiments/2026-11-25-cold-agent-2.md) and [run #3](experiments/2026-11-25-cold-agent-3.md)
  (beyond the engine's limits) and [run #4](experiments/2026-11-25-cold-agent-4.md) (run #3 again with the
  limits table: verdicts at command 2, −25% time) all PASS; their findings are fixed. Next cold run after
  Q14 is decided and built.
- Push to a remote and get CI green on GitHub (Q10).
- Small fixes found during M1: validate required keys after prefab merge; block edge shading so adjacent
  blocks read as separate. (Ground taps were built in M3.1.)
- Feature candidates from [cold-agent run #3](experiments/2026-11-25-cold-agent-3.md): text/number display,
  prop actions, conditions and a HUD layer were built in M1.6 (ADR 0011). Still candidates, waiting for a
  game that needs them: pushable blocks or weights for plates; a single "cell is passable" expectation.

## M1.6 — Data logic v1 ([ADR 0011](decisions/0011-game-logic-data-first-rust-escape-hatch.md)) — done 2026-11-25

Need: scores, counts and conditions (cold-agent runs #3/#4 spent 14–19 min building them from parts).

- `[[connect]]` actions `add` / `set` on props (target emits `changed`); props become runtime state.
- `when = [...]` conditions on `[[connect]]` (occupied / enabled / prop comparisons; all must hold).
- `label` component with `{prop}` placeholders, owned bitmap font; `screen_pos = [x, y]` anchoring for HUDs.
- Static checks, events (condition results, prop before/after), frame report "clipped text".
- Acceptance: run #3's task with no approximations in ≤ 5 min; budgets and determinism hold.
- Status: all of the above is built, with `examples/coin_vault` as the reference example (4 playtests).
  Budgets and determinism hold (native = web for state and image hashes).
- Acceptance ([run #5](experiments/2026-11-25-cold-agent-5.md)): every logic requirement supported, 0 warnings,
  10 min 2 s (target ≤ 5 min missed; run #4 took 14 min 6 s). The remaining approximation is the plate
  holder, a separate limit.
- Follow-up built: `pushable` entities that movers push and triggers count ([ADR 0012](decisions/0012-pushable-entities-hold-plates.md)),
  evidence from runs #3–#5. Accepted by [run #6](experiments/2026-11-25-cold-agent-6.md): the full puzzle, no
  stand-ins, 0 warnings, 7 min 41 s.
- Still candidates: switching control between several movers; pulling or chain-pushing; an expectation that
  holds on every frame of a range ("only while" claims); `enabled_when` derived state (fewer mirrored
  connections for AND doors).

## M2 — The live loop

Need: people (and agents) iterate on feel, not just on end states.

- `rwgpu export web` → static site (wasm + page + bundle) for hosting on any static server (Q11).
- Record from the web player: export the live session as a playtest (`[[input]]` list) — record/replay.
- `rwgpu watch`: re-run `check`/`test` on file change, JSON lines out.
- (Text labels moved to M1.6.)
- Image sprites from PNG files (Q6), still deterministic in the CPU rasterizer.
- Native window player (winit + softbuffer or wgpu) — only if the web player is not enough (Q4).

## M3 — Reference game 1 and its kit

Need: the first real game. Q3 is decided: the **isometric builder**, Tiny Town
([spec](games/tiny-town.md), [ADR 0013](decisions/0013-first-reference-game-isometric-builder.md)).

- **M3.1 — builder kit v1 + Tiny Town: done 2026-11-25.**
  - Terrain maps (`[ground] map` + `[[terrain]]`, `build`).
  - Ground-cell taps (`from = "ground"`).
  - `spawn` with placement rules (edge, terrain, occupied).
  - Multi-cell `footprint` with sliced draw order.
  - `from_prefab` / `to = "self"`, `block.top`, `[[expect]] prefab` + `count`.
  - `rwgpu inspect --place` ("can I build here?", with tap pixels).
  - `examples/tiny_town` with 3 playtests; native = web.
- Accepted by [cold-agent run #7](experiments/2026-11-25-cold-agent-7.md): a farm builder, every requirement
  supported, 0 warnings, 8 min 44 s. Its findings are fixed (`rwgpu test <file>` false pass, prefab filter on
  event expectations, two missing format tables).
- **M3.2 — builder kit v2: done 2026-11-25** ([ADR 0014](decisions/0014-refusal-signal-and-count-props.md)),
  from the evidence of Tiny Town **and** run #7:
  - refused spawns make their source emit `refused`; `when = [{ reason = "terrain" }]` picks one reason;
  - `counts = { houses = "house" }` props count enabled copies and emit `changed`, replacing hand-kept
    counters (Tiny Town: 6 counting connections → 0; a hint line now says why nothing was built).
- Accepted by [cold-agent run #8](experiments/2026-11-25-cold-agent-8.md): a park builder with three refusal
  messages and a count-driven goal, everything supported, 0 warnings, 6 min 24 s. Its findings are fixed
  (quiet `--place`, prefab names on unnamed copies, two recipe facts).
- **M3.3 — several actions per `[[connect]]`: done 2026-11-25**
  ([ADR 0015](decisions/0015-several-actions-per-connect.md)). `actions = [...]` shares one source, signal and
  `when` (checked once); a refused spawn stops the rest, so `[spawn, pay]` is correct. Tiny Town went from 27
  to 20 connections with the same final state hashes. Evidence: run #8 ranked it first; it would cut the
  three builder games from 41 / 30 / 27 to 27 / 19 / 24 tables.
- Accepted by [cold-agent run #9](experiments/2026-11-25-cold-agent-9.md): run #8's task again, **24
  connections instead of 41**, 5 min 54 s, 0 warnings. Its findings are fixed (short flags, "action i of n" in
  list messages, `[[expect]] changed`, three recipe facts).
- **M3.4 — spawn costs: done 2026-11-25** ([ADR 0016](decisions/0016-spawn-costs-and-funds-refusal.md)).
  `cost = { entity, prop, amount }` on a spawn is checked first and paid only if placed; too little is a
  refusal with reason `funds`. Tiny Town's conditions no longer mention coins, and the file-order rule for
  coin messages is gone. Asked for by runs #8 and #9.
- **Size pass: done 2026-11-25** ([ADR 0017](decisions/0017-web-profile-and-budgets.md)). The web profile is
  size-first with a fast renderer: 643,317 bytes (−31 KB) and −37 % frame time. Budget 800,000 (owner), plus a
  new render-time budget.
- Backlog for the architect (see "Now" above):
  - a "not equal" / `in` condition, or an else branch (runs #8 and #9 both added a flag prop);
  - a cold-agent run on M3.4.
- Candidates, waiting for more evidence:
  - a tap on a building with a build tool emits `refused` (`occupied`) (run #9);
  - derived boolean props (`open = all(...)`) (runs #8, #9);
  - `when` on the refused terrain's name (run #8);
  - a placement anchor (centre a multi-cell building on the tap; run #7);
  - drag input (ADR 0010);
  - terrain that blocks walking;
  - ~~rotation~~: quarter turns, pulled by River Town ([ADR 0029](decisions/0029-shapes-as-text-and-quarter-turns.md));

## M4 — Rust game code, fast

Need: logic that data alone cannot express.

- `rwgpu new --rust`: a game crate whose binary is `rwgpuengine_cli::main_with(MyGame)`.
- Hot-patching with subsecond for code edits; budget the code edit loop.
- Game code in the browser: build the game crate to wasm with the same C ABI (Q7).
- Typed props access helpers; custom component registration (maybe) if props are not enough.

## M5 — Tablets and the learning kits

- Tracing kit (follow-the-path letters/shapes, stroke checking) — reference game 2.
- Quiz/lessons kit (lesson content as text files with a schema) — reference game 3.
- Packaging for iPad/Android (rented platform crates); measure the `tablet.startup_ms` budget (Q8).
- Audio (rented; Q13).

## M6 — Optional MCP adapter

- `rwgpu mcp`: a thin stdio server with a handful of tools that map 1:1 onto CLI commands (`check`, `run`,
  `shot`, `inspect`, `explain`), discovered progressively (Q9). The CLI stays the source of truth.

## Always

- Budgets only tighten unless a commit says why.
- Every release regenerates docs/reference and the template AGENTS.md; migration notes are
  machine-readable (a `migrations/` list of `{from, to, file, key, action}` entries) once formats change.
