# AGENTS.md — working on rwgpuengine

> Development ended on 2026-12-27. These instructions document the original workflow for
> reproduction and forks. See the [closure notice](README.md#why-development-ended).

This file is for agents (and people) changing **the engine itself**. Games made with rwgpuengine get their own
AGENTS.md from `rwgpu new` (preview it with `cargo rwgpu docs --agents`).

## Orientation (read in this order)

1. [docs/vision.md](docs/vision.md) — what we are building and the three guardrails.
2. [docs/architecture.md](docs/architecture.md) — crates, layers, data flow, the step, determinism.
3. [docs/roadmap.md](docs/roadmap.md) — the plan: what is built and what is next. Generated from
   [docs/project/plan.toml](docs/project/plan.toml), which is what you edit.
4. [docs/open-questions.md](docs/open-questions.md) — decisions that belong to the owner; do not decide
   them silently. Generated from [docs/project/questions.toml](docs/project/questions.toml), with the
   decisions made; [docs/decisions/](docs/decisions/README.md) holds the ADRs.
5. [docs/conventions.md](docs/conventions.md#documents) — where each fact lives. `cargo xtask site` shows all
   of it in one page, with what is open on GitHub.

## Maintainer workflow

The lead reviews and integrates each change. Reuse the same three teammates for independent work on
simulation, cross-platform verification and the CLI or players when useful. A small task can stay with
the lead or use a subset of the team. Agree on file ownership before editing a shared checkout.
Report results, remaining risks and decisions to the owner before starting another phase.

## Commands

```bash
cargo xtask ci                       # the full gate: run before every commit
cargo xtask repo-check               # its first step, fast: no home path, no build output, no huge file in git
cargo xtask dist                     # release artifacts with no path of this machine (--agent: rwgpu + web module)
cargo xtask dist --game PATH --out DIR # an external Rust game's native player and static WebGPU folder
cargo test -p xtask external::tests::external_players_share_a_starters_state -- --ignored # GPU, Chrome and Node
cargo rwgpu test examples/tiny_town --coverage # which [[connect]] rules fired or were skipped
cargo xtask release-check            # validate releases/*.toml machine-readable release notes and test scripts/fetch-release.mjs
cargo xtask release-pack             # dist + pack rwgpu-<version>-<platform>.(tar.gz|zip) + SHA-256 + unpacked `rwgpu version --json` check
cargo test                           # all unit tests (fast)
cargo rwgpu <command> ...            # the CLI from source, e.g. cargo rwgpu check examples/iso_garden
cargo run -p river_town -- test examples/river_town   # a game with code: its own command, natively and in wasm32
cargo run --release -p larkmoor -- test examples/larkmoor  # city-builder, including a ten-day town and three views
cargo run --release -p tidecross -- test examples/tidecross  # two cargo contracts with and without new crossings
cargo run --release -p xtask -- sim-bench population  # 100,000 residents on 8 km
cargo run --release -p xtask -- sim-bench lots  # growth and park coverage on 8 km
cargo xtask gpu --fast -- --city-bench  # whole city and three Larkmoor views
cargo run -p car_yard -- test examples/car_yard       # a car driven by keys: bodies on the ground plane (ADR 0038)
cargo xtask web                      # build the CPU web player (the wasm module of the agent's half)
cargo xtask web-player               # build the WebGPU web player into target/web-player (the players' half)
cargo rwgpu serve examples/tiny_town # web player at http://127.0.0.1:4410/ (WebGPU if built, else the CPU player)
cargo rwgpu export web examples/tiny_town --out target/site   # a folder any static web host can serve, with the same player
cargo rwgpu serve --site target/site    # that folder, served as a host would serve it
cargo xtask export-check             # every example exported (CPU player) and played from a static server (part of ci)
cargo xtask pages                    # the folder the Pages workflow publishes: dist, Tiny Town, River Town, Lantern Quarter, Larkmoor (WebGPU players) and the project view, proved in a browser under /rwgpuengine/
cargo xtask docs                     # regenerate release hash history and pages: docs/reference, the plan's pages, README's status lines
cargo xtask docs --check             # part of ci: stale pages, the project's data, every link and #anchor, the Markdown subset
cargo xtask links                    # list the relative links and #anchors of tracked Markdown that do not resolve
cargo xtask site                     # the project view in target/project-view: open its index.html, or `cargo rwgpu serve --site target/project-view`
cargo xtask handoff-pdf              # the game studio's handover (docs/handoff/desktop-app) as PDFs beside its Markdown (a Chromium browser; RWGPU_BROWSER names one)
cargo xtask budgets                  # measure size/time/dependency budgets: the engine's rows and each template's
cargo rwgpu templates                # the templates rwgpu holds (templates/NAME); `rwgpu new PATH --template NAME`
cargo run --release -p xtask -- sim-bench town 50000   # one step at scale (--all: every event written; --write DIR: the town as a project)
cargo run --release -p xtask -- sim-bench   # one simulation step in generated worlds of 1,000 to 50,000 entities (--steps N: stop at a frame and compare state hashes; --loader: the worlds from scene text; `bodies 1000`: a step of 1,000 bodies, cars and people among solid blocks; `network`: city road graph rebuild and lane-key lookup at 1 to 8 km, ADR 0046; `routes`: city A* trips and Dijkstra fields at 1 to 8 km, ADR 0047; `city-traffic`: routed city traffic at up to 100,000 cars on 8 km, edit-under-traffic, and 1-hour audit, ADR 0048)
cargo run --release -p xtask -- checkpoint-bench # save after a road edit in Larkmoor and compare the resumed town at midnight
cargo run --release -p xtask -- load-bench  # load and check generated projects written as files, stage by stage (town, linked, crowded, ...; the limits' sizes: ground, footprint, houses, copies, inputs)
cargo run --release -p xtask -- shape-bench # a generated town of buildings made of shapes: the render list's size, and the time to build it, bake its models, draw and paint a reference frame (the GPU's frame of it: `cargo xtask gpu`)
cargo xtask gpu                      # the players' gate: the wgpu renderer against the CPU reference, the native player and the web player (headless Chrome) against `rwgpu test`, every example exported and played from a static host, players' budgets
cargo xtask gpu --fast               # only the picture check, built incrementally (the edit loop for players/)
cargo xtask gpu --fast -- --random 3000   # random scenes: what the fixed ones miss
cargo xtask gpu --window             # the gate plus a replay in a real window (needs a desktop or `xvfb-run`)
cargo install --locked --path players/rwgpuengine_player   # the native player on this machine, so `cargo rwgpu play examples/tiny_town` opens a window (to share it: `cargo xtask dist`)
```

`cargo xtask ci` never needs a GPU. `cargo xtask gpu` needs one, or a software adapter (on Linux:
`mesa-vulkan-drivers`); run it before every commit that touches `players/`, `rwgpuengine_render` or anything
visual. When a scene fails it names the pixels and writes `target/gpu-check/<scene>.{reference,gpu,diff}.png`.
The native player ([ADR 0022](docs/decisions/0022-native-player-winit-and-rwgpu-play.md)) reports like a
command: `rwgpu play <project> --input <test> --headless --json` (or without `--headless`, in a window) prints
the frame and the state hash, which must match `rwgpu run` for the same file. The web player
([ADR 0024](docs/decisions/0024-web-player-on-webgpu.md)) is checked in a headless Chrome by the same gate,
on WebGPU and on its CPU fallback; it needs Node and a Chromium browser (`RWGPU_BROWSER` names one).
Where the browser loses the WebGPU device of a canvas (Chrome on SwiftShader, as on the Linux runner),
`RWGPU_BROWSER_LOSES_DEVICE=1` makes it check the handover to the CPU instead of the WebGPU picture.

## Rules

- **Determinism is a contract** ([ADR 0005](docs/decisions/0005-determinism-model.md)): no libm trig/exp,
  no `HashMap`/`HashSet`, no wall-clock time in engine crates — clippy enforces it. If a change alters
  state hashes or reference images, say so in the commit and update references only after looking at them.
- **No proc macros in the runtime tree, few dependencies** ([ADR 0004](docs/decisions/0004-few-dependencies-no-proc-macros.md)).
  No serde/clap/rand: use `rwgpuengine_core::json`, `rwgpuengine_cli::args`, `rwgpuengine_core::rng`.
- **No rule looks at every entity** ([ADR 0026](docs/decisions/0026-cell-index-and-the-world-in-modules.md)).
  A step asks the cell index (`rwgpuengine_sim/src/world/index.rs`): what blocks a cell, who stands on a
  plate, what takes a cell, how many copies, who listens. The scans in `world/scan.rs` are the definition and
  run only in checks. The index is derived and not hashed; a rule that moves, spawns, enables or disables
  tells it, and anything else changes an entity through `World::get_mut`. The first two numbers of each pin
  in `rwgpuengine_sim/src/oracle.rs` are state hashes: never updated to make a test pass. The third pins the
  event log; it changes only with a change to events that says so.
- **Layers point down only**: core ← data ← sim ← render ← runtime ← cli/web. `rwgpuengine_sim` never renders;
  `rwgpuengine_render` never mutates the world; only `rwgpuengine_cli` touches the filesystem.
- **Two halves, two workspaces** ([ADR 0021](docs/decisions/0021-wgpu-renderer-held-to-the-reference.md)).
  `crates/` is the agent's half and never needs a GPU. `players/` is the players' half, a workspace of its
  own with its own `Cargo.lock` and budgets. wgpu and window crates live only in `players/`; nothing in
  `crates/` or `xtask` may depend on a crate there. `rwgpu` stays GPU-free.
- **The reference first.** A visual feature is built in the CPU reference renderer, then in
  `rwgpuengine_gpu`, and `cargo xtask gpu` holds the second to the first. Never fix a mismatch by changing
  what the reference draws, and never by adding a tolerance; if the two cannot agree, stop and report. The
  one tolerance is a template's, declared in its budget table for its look ([ADR 0037](docs/decisions/0037-the-look-and-its-tolerance.md):
  the open world's `look_*` rows): its structure is still held by the edge rule, and nothing widens the
  tolerance to let a mismatch through.
- **Shapes are baked once, by the reference's code** ([ADR 0029](docs/decisions/0029-shapes-as-text-and-quarter-turns.md)).
  An entity with a `[[shape]]` list is one instance of a model; `rwgpuengine_render::model::bake` makes the
  model's faces with their final colors, and both renderers draw those. The GPU computes no color and no
  face. An entity's `footprint` in the world is the cells as covered, turned already: a rule never turns it
  again.
- **Formats live in one registry** (`rwgpuengine_data::schema`). Never parse a key that is not declared there.
- **Every problem is a `Diagnostic` with a registered code** (`rwgpuengine_core::codes`), a location and, when
  possible, a hint. Never reuse a code. Never print errors any other way.
- **A budget belongs to a template** ([ADR 0033](docs/decisions/0033-templates-and-their-budgets.md)).
  `budgets.toml` holds under `[engine]` only what every template shares (the repository, the `rwgpu`
  program, the runtime's and the players' dependencies and builds, the GPU against the reference); every
  measurement of a game, a starter or a download is a row of a template's table, `[template.NAME]`.
  `xtask/src/budgets.rs` declares every row. A limit goes up only as [conventions](docs/conventions.md#budgets) says.
- **Limits live in one table** (`rwgpuengine_core::limits`, [ADR 0027](docs/decisions/0027-events-at-scale-and-limits-on-work.md)).
  A step that reaches one stops there with an `error` event and the limit's code; never a hang, never a
  silent stop. Nothing a game file describes may make one step do work that no limit bounds.
- **Events of the per-actor kinds ask first** (`moved`, `blocked` for a move, `trigger`, `custom`, `hit`): a rule
  calls `World::wants` and builds the sentence only on a yes, so a step's events cost the same at any size.
  Every other kind is always written. What is written never changes what happens.
- **Commands are data** (`rwgpuengine_cli::args::COMMANDS`); help and docs are generated from it.
- **Reference games drive features**: do not add engine features no example or reference game uses.
- Run `cargo xtask docs` after changing commands, formats, codes, release notes or the project's data, and commit what it
  regenerates.
- **One fact, one home** ([conventions](docs/conventions.md#documents)). The plan, the questions and the
  decisions are data in `docs/project/`; `docs/roadmap.md`, `docs/open-questions.md`, README's status lines
  and `docs/reference/` are generated from their homes and never edited by hand. Link to a fact's home
  instead of restating it; the gate checks every relative link and `#anchor`.
- **A change to the architecture changes [docs/architecture.md](docs/architecture.md) in the same pull
  request**: crates and their layers, the step, rendering, the players, the documents pipeline.
- **The repository is public; every push publishes** ([privacy](docs/conventions.md#privacy),
  [ADR 0023](docs/decisions/0023-release-builds-without-local-paths.md)). Stage by explicit path, never
  `git add -A` or `git add .`; read `git status --short` first. No absolute home path in a file or a commit
  message, even as an example (write `someone`). Build scratch outside the repository. Release artifacts only
  from `cargo xtask dist`.

## Common changes

| change | touch |
|---|---|
| new component | `schema.rs` (Spec + Field) → `defs.rs` (decode) → `world/entity.rs` (Entity field, `make_entity`) → its behavior in the module of `world/` it belongs to, and `World::tick` in `world.rs` for a new part of the step → `world/hashing.rs` (state_hash) → `world/index.rs` (`Fact::of`) if it decides what blocks, takes space or holds a plate → `dump.rs` (JSON) → `list.rs` if visual (an instance or a card in the render list; `reference.rs` if it needs a new mesh) → tests → `cargo xtask docs` |
| a rule that asks about space, or about all entities | never a loop over `world.entities` in a step: a question to `world/index.rs` → the same question as a scan in `world/scan.rs`, compared where `self.checking()` → `rwgpuengine_sim/src/equivalence.rs` asks it on random worlds → `cargo test -p rwgpuengine_sim`, then the large oracle worlds: `cargo test --release -p rwgpuengine_sim oracle -- --ignored` → `cargo run --release -p xtask -- sim-bench` before and after |
| a rule that changes where an entity is, whether it is enabled, or what it is | tell the index in the same place: `put` (a move), `resync` (anything), `enter` (a new entity); debug builds compare the index with a rebuild after every step and panic if it was not told |
| new shape kind | `schema::SHAPE_KINDS` and `ShapeKind` in `defs.rs`, in the same order → what it needs and only it has, in `rwgpuengine_data/src/shapes.rs` (`solid`: required keys in the schema's words, corners as fractions of its box) → its corners and faces in `rwgpuengine_render/src/model.rs` (`flat_faces`, the round ring, or `solid`; every face flat and convex, a concave outline cut by `caps`; corners counter-clockwise seen from outside; tests check that every solid is closed and looks outward, turned, at an angle, reflected and posed, and that a box has a block's tones) → which upright sides it fills, in `load/check/shape.rs` (`flat_sides`, for W0209) → nothing in `players/rwgpuengine_gpu`: it draws baked faces → the shapes or models scene and `random_shapes` or `random_models` in `players/gpu_check/src/scenes.rs` (no two faces of a list in one plane) → corpus cases (`corpus/models.rs`) → `cargo xtask docs` → `cargo xtask gpu`, then `cargo xtask gpu --fast -- --random 3000` → `shape-bench` before and after. Only when a reference game needs the kind |
| a key of a model's text (a shape's, a `[[group]]`'s, a `[[part]]`'s, a palette) | `schema::SHAPE`, `GROUP`, `PART` or the entity's fields → counted out at load in `rwgpuengine_data/src/shapes.rs` (problems with registered codes; a table the schema refused is skipped quietly, as it was reported) → a field of `ShapeMore` in `defs.rs` (printed and hashed in `world/hashing.rs` only when a shape has it, so every older pin and hash holds) → applied in `bake` (`Moved`: angle, pose, mirror) → `dump.rs` for `inspect` → corpus cases → `cargo xtask docs` → `cargo xtask gpu` and `--random 3000` ([ADR 0036](docs/decisions/0036-models-as-text-extended.md)) |
| a change to how shapes are drawn | the reference first: `model.rs` (what a face is: `bake`, `solid`, `caps`, `Moved`), `reference.rs` (`push_model`) → the same faces on the GPU: `pack.rs` (`models`, `model_instances`, `model_columns`), `shader.wgsl` (`vs_model`) → `cargo rwgpu test examples/river_town` and `examples/model_catalog` (the catalogs' pictures; look at them before `--update-refs`) → `cargo xtask gpu` and `--random 3000` |
| a rule that reads where an entity stands | its cells are `pos` and `Entity::footprint`, which is turned already (`EntityDef::covered`); `pos` is the covered cell with the lowest x and y at every turn. A spawn's turn: `World::spawn_turn`, and `can_place_turned` for the question. A free thing's place is `Entity::free` (metres, `f64`), not `pos`: ask `is_free` first |
| a free place | the keys in `schema.rs` (`at`, `heading`, `radius`; `[scene] cell`) → `EntityDef` in `defs.rs` (printed in `Debug` only when set, so the corpus's pins hold) → what a free thing may not have, `load/check/entity.rs` (`free`) → `Entity::free` (`world/entity.rs`, `make_entity`): `f64`, exact operations and the owned `math` (`sin_cos_deg64`, `atan2_deg`) only → the index enters it on every cell its body touches (`Fact::of`, the `FREE` bit, `defs::free_cells`); a rule that moves it calls `World::put_free` → who is near: `world/near.rs` (`near` held to `scan_near`, `free_tests.rs`) → `hashing.rs` → its model per heading: `model.rs` (`bake`, `free_half`), `list.rs` (`free_thing`) → the free scene and the random free things of `players/gpu_check/src/scenes.rs` → `cargo xtask gpu` and `--random 3000` ([ADR 0035](docs/decisions/0035-free-places-off-the-grid.md)) |
| a body (a property of one, or another kind of driver) | `schema::BODY` or `schema::DRIVE` (keys) → `BodyDef`, `DriveDef` in `defs.rs` (printed in `Debug` only when set) → what it may not have, `load/check/entity.rs` (`body_and_drive`) → `Body` in `world/entity.rs` (`make_entity`) → how it goes in a step, `world/physics.rs` (`go`): `f64`, exact operations and the owned `math` only → `hashing.rs`, `dump.rs` → what game code says, `code.rs` and `world/by_code.rs` (`drive`, `walk`) → `physics_tests.rs` (`cargo test -p rwgpuengine_sim --features physics`: the physics is the sim's feature `physics`, the open-world template's, ADR 0037), `examples/car_yard` (its pinned drive moves with any change to the motion, and the commit says so) → corpus cases (`corpus/bodies.rs`) → `cargo run --release -p xtask -- sim-bench bodies` before and after ([ADR 0038](docs/decisions/0038-owned-physics-on-the-ground-plane.md)) |
| a collision rule (what stops a body, or how it answers) | what a body could touch is a question to the index (`Index::obstacles`, the `PHYS` bit) held to a scan in checking builds (`check_contacts`: `is_body`, `is_blocker`) → the overlap of two outlines in `touch` and the answer in `push_off` or `push_pair` (`world/physics.rs`) → a `hit` only for a new contact, through `World::wants` (`contacts`) → each test counted against `CONTACT_TESTS_PER_STEP` (E0308) → `physics_tests.rs` (random worlds: what each body touches, from the index and from the scan) → the car yard's playtests and pinned drive → `sim-bench bodies` before and after |
| a rule on where a spawn may go | a prefab's `place` (`schema::PLACE`, `defs::PlaceDef`); its names against a scene in `load/check/connect.rs` (`place`), where the scene spawns it → the rule in `world/placement.rs` (`Placing`, `can_place_turned`: funds, then each cell, then each rule; a refusal's reason is a word of `REFUSE_REASONS`) → anything it asks about space is a question to `world/index.rs` with a scan beside it (`copy_on`) → `place_tests.rs`, the corpus's `place.rs`, `equivalence.rs` ([ADR 0031](docs/decisions/0031-placement-by-terrain-and-neighbours.md)) |
| new diagnostic | `rwgpuengine_core/src/codes.rs` (next free number in range) → emit with `.at(src, span).hint(..)` → test asserts the code |
| a check at load | the loader is a pipeline ([ADR 0028](docs/decisions/0028-loader-as-a-pipeline-linear-and-limits-on-sizes.md)): a rule on resolved data in `rwgpuengine_data/src/load/check/` (the file of its family), what a name refers to in `load/resolve.rs`; its place in the order agents read problems in `load/order.rs`. Never a scan of every entity per item: look names up in `Resolved::index`. Cases in `rwgpuengine_data/src/corpus/` (the file of their group; pins in `pins.rs`): every existing pin must hold (the pin of an example follows its files: a new playtest there changes it, and the commit says so); print the new ones with `cargo test -p rwgpuengine_data corpus::print -- --ignored --nocapture` → `cargo run --release -p xtask -- load-bench` before and after |
| a limit on a size | `rwgpuengine_core/src/limits.rs` (a `Limit` with `Applies::Load` in `ALL`, E0209 whose explanation says the number; measure with `load-bench`; nothing in the repository may reach it) → check it where the size is first known, before the work it would cause, and report E0209 → corpus cases at and over it → `cargo xtask docs` |
| new command | `rwgpuengine_cli/src/args.rs` (Command entry with examples) → `lib.rs` dispatch → `commands.rs` → `cargo xtask docs` |
| portable saves | `rwgpuengine_data::save` and `schema::SAVE` → runtime `session/journal.rs` → CLI `checkpoint.rs`, native window, both wasm interfaces and `web/saves.js` (prepended to both players) → `cargo xtask wasm-check` (Larkmoor's commute in `web/check.mjs`) → `cargo xtask gpu --window` ([ADR 0052](docs/decisions/0052-portable-checkpoints.md)) |
| web player file | `web/` for the CPU player, `players/rwgpuengine_player/web/` for the WebGPU player (relative addresses only) → `CPU_PLAYER_FILES` or `WEB_PLAYER_FILES` in `rwgpuengine_cli/src/web.rs` (each player's files, where each comes from and the one lookup; `serve`, `export web` and xtask read them) → `cargo xtask export-check` (CPU) and `cargo xtask gpu` (WebGPU, in a browser) |
| new event kind | `rwgpuengine_sim/src/events.rs` + `schema::EVENT_KINDS` (a test keeps them equal); if there is one per actor in a step, write it through `World::wants` and add it to `World::per_actor` |
| new limit on work | `rwgpuengine_core/src/limits.rs` (a `Limit` in `ALL`) and its code in `codes.rs` (the explanation says the number; a test checks) → check it where the work is done and stop with `World::cut_step` → a hostile scene that reaches it in `rwgpuengine_sim/src/scale_tests.rs` → `cargo xtask docs` |
| player input or window | `players/rwgpuengine_player`: `input.rs` (keys, taps, camera gestures; the web player's mapping for the game's input) and the `play` entry's text in `rwgpuengine_cli/src/args.rs` (a test keeps them equal), `window.rs` (the event loop), `clock.rs` (the fixed step) → `cargo xtask docs` → `cargo xtask gpu --window`. Every camera move stays reachable by touch alone ([ADR 0030](docs/decisions/0030-camera-over-the-ground-and-by-touch.md)): `gestures.rs` holds the two-finger thresholds to their measured rates, and the browser check touches the page (`check.mjs --touch`). No game rule and no visual feature here: those go in the engine and the reference |
| web player | `players/rwgpuengine_player/src/web.rs` (what the page calls) and `web/player.js` (the page: canvas, events, animation frames; nothing that decides); bindings stay in `input.rs`, shared with the window (a test keeps the page's help equal) → `cargo xtask web-player`, `cargo rwgpu serve examples/tiny_town` → `cargo xtask gpu` (the browser check: `web/check.mjs`, then `gpu_check --web-frames`) |
| visual change | the reference first (`reference.rs`, `list.rs`, `camera.rs`): run `cargo rwgpu test examples/iso_garden`; if refs differ on purpose, `--update-refs`, then look at the PNG → the same rule in `players/rwgpuengine_gpu` (`pack.rs` for what the CPU prepares, `shader.wgsl` for what the GPU draws) → a scene for it in `players/gpu_check/src/scenes.rs` under an iso and a perspective camera → `cargo xtask gpu` → a few thousand random scenes, `cargo xtask gpu --fast -- --random 3000` (the hand-made scenes were green twice while a real fault was there) |
| the look (an open world's) | the reference first: `rwgpuengine_render/src/look/` (what a pixel of a face is: `paint`, `shade_kr`, `sky_with_clouds`, `ssao_half`, `apply_ssr`, `apply_bloom`, `encode_curve`; the hour's light in `env.rs`; textures and clouds by rule in `tex.rs`, their hashes pinned), behind the render crate's feature `look`; what both renderers share is a function there (`casters`, `lamps`, `ShadowMap::rows`, `LampGrid`, `px_angle`, `puddles`) → the same formulas in `players/rwgpuengine_gpu/src/look.wgsl` (the look's passes) and the face's plane and material in `shader.wgsl` (`fs_*_g`) → `cargo rwgpu test examples/street` & `examples/district` (look at the pictures before `--update-refs`) → `cargo xtask gpu --fast -- --scene look` (the template's tolerance: `look_*` rows) and `--look-parts-bench` → `cargo xtask budgets` (the open world's module and `look_frame_ms`) ([ADR 0037](docs/decisions/0037-the-look-and-its-tolerance.md), [ADR 0041](docs/decisions/0041-the-look-part-2-ao-clouds-bloom.md), [ADR 0042](docs/decisions/0042-the-look-part-3-reflections-wet-night-light.md)) |
| a district (zones, building rules, streaming chunks) | `schema::{DISTRICT, ZONE, POINT, ROAD}` → `rwgpuengine_data/src/district.rs` (lots, posts, bent roads, `building_solids`, coplanar check `W0210`) & `load/district.rs` (`E0213`, `E0209`) → whole-world colliders and lanes in `rwgpuengine_sim/src/world/district.rs` (held to a scan in `physics.rs`) → streaming chunks in `rwgpuengine_render/src/district.rs` & `chunk.rs` (`DistrictStream`, `bands` in `templates/open-world/template.toml`) → GPU upload/drop in `players/rwgpuengine_gpu/src/{pack.rs,lib.rs}` → `cargo rwgpu test examples/district` (inspect PNG before `--update-refs`) → `cargo xtask gpu --fast -- --scene district` and `--district-bench` → corpus cases (`corpus/district.rs`) → `cargo xtask docs` ([ADR 0039](docs/decisions/0039-districts-from-text-and-streaming.md)) |
| city builder | `world/lots.rs` (zoning and growth by turns), `lots/coverage.rs` (parks by road), `population.rs` (commuters and deliveries), `city_traffic.rs` (traffic substeps), `world/hashing.rs`, `dump.rs` → `render/src/district/city.rs`, `city_mobility.rs` → `examples/larkmoor` and `templates/city-builder` → `sim-bench population`, `sim-bench lots`, `cargo xtask gpu --fast -- --scene city`, `--scene larkmoor`, `--city-bench` → `cargo xtask docs` (also regenerates template band constants) |
| street traffic and pedestrians | `schema::TRAFFIC` & `load/district.rs` (`E0209` load limits, `E0201` prefabs) → O(1) lane simulation in `rwgpuengine_sim/src/world/traffic.rs` (`TRAFFIC_UPDATES_PER_STEP`, `E0309`) & O(1) `block_lanes` collision handover in `world/physics.rs` (held to a scan in `checking()` builds) → instanced rendering & live glowing crossing signals in `rwgpuengine_render/src/list.rs` (zero GPU code added) → `cargo test --release -p rwgpuengine_sim --features "district physics" one_hour_traffic_zero_violations -- --ignored` → `cargo run --release -p xtask -- sim-bench traffic` → `examples/district` (`streets`) & `examples/car_yard` (`traffic_handover`) → `cargo xtask gpu --fast -- --scene district` → corpus cases (`corpus/traffic.rs`) → `cargo xtask docs` ([ADR 0040](docs/decisions/0040-traffic-and-people-on-the-road-network.md)) |
| skinned people (skeleton, posing, GPU skinning) | `rwgpuengine_render/src/skin.rs` (`Skeleton::from_shapes`, 16-bone limit, joint blending `BLEND_METRES`, `walk_pose`) behind feature `look` → rest-pose baking in `model.rs` (`Baked::skin`), per-instance bone upload in `list.rs` (`RenderList::skin_bones`, `Instance::skin_base`) → CPU reference skinning in `reference.rs` (`push_skinned_model`) and `look/mod.rs` (`casters`) → matching WGSL in `players/rwgpuengine_gpu/src/{shader.wgsl,look.wgsl}` (`vs_model_skinned`, `vs_model_sun_skinned`) and `pack.rs`/`look.rs` (`skin_bones_gen`) → `cargo rwgpu test examples/district` (`walk.toml`) → `cargo xtask gpu --fast -- --scene skin` and `--skin-bench` ([ADR 0043](docs/decisions/0043-skinned-people-and-the-sound-list.md)) |
| the sound list and Web Audio | `rwgpuengine_sim/src/sound.rs` (`SoundList`, `SoundItem`, `MAX_SOUNDS`), built from `World::drivers`, collision `hit`s (`world/physics.rs`), and game code (`Step::play_sound`, `loop_sound`, `set_music`, `music`) → playtest assertions in `schema::EXPECT` & `load/playtest.rs` (`sound`, `volume_min/max`, `pitch_min/max`, `music`) → `Session::sound_list` & `rwgpu inspect --sounds` → zero-crate Web Audio synthesis in `web/player.js` (`rwgpu_sounds`) and `players/rwgpuengine_player/web/player.js` (`sounds()`) → `examples/car_yard/tests/sound.toml`, Chrome check in `players/rwgpuengine_player/web/check.mjs`, corpus cases (`corpus/sound.rs`) → `cargo xtask docs` ([ADR 0043](docs/decisions/0043-skinned-people-and-the-sound-list.md)) |
| a template | a folder `templates/NAME`: `template.toml` (keys in `schema::TEMPLATE`, `rwgpu explain template`; `name` is the folder's, `parts` from `schema::TEMPLATE_PARTS`) and its starter project in `starter/` (`gitignore` for `.gitignore`) → a `Template` in `rwgpuengine_cli/src/templates.rs` that lists every starter file (a test holds the list to the folder and checks the starter) → its table `[template.NAME.SECTION]` in `budgets.toml`, named by the file's `budgets` → its reference game in `EXAMPLES` of `xtask/src/main.rs` → `cargo xtask docs`. Only with a reference game that needs it |
| a budget row | a `Row` in `ROWS` of `xtask/src/budgets.rs`: the engine's when every template shares what it measures, else a template's; a time is scaled by RWGPU_TIME_BUDGET_SCALE and measured again when over (`budgets::timed`) → measured in `budgets()` (or `gpu()`) of `xtask/src/main.rs` (`budgets()` fails on a row of its gate it did not measure) → its limit in `budgets.toml`, with what was measured in a comment beside it → the tests of `budgets.rs` |
| game code: a call of `Step`, or the interface | the call in `rwgpuengine_sim/src/code.rs` → what it changes in `world/by_code.rs`, as a rule would: tell the index (`put`, `resync`, `enter`), keep counts, write per-actor events through `World::wants`, bound any work by a limit → re-export a new type from `crates/rwgpuengine` → the section "Game code in Rust" of a project's AGENTS.md (`rwgpuengine_cli/src/docs.rs`) → a unit test (`rwgpuengine_sim`, or River Town's `src/tests.rs`) → `cargo xtask docs` ([ADR 0034](docs/decisions/0034-game-code-in-rust.md)) |
| a game with code in the repository | its folder in `examples/` is also a crate (`Cargo.toml`, `src/`, `clippy.toml` as `rwgpu new --code` writes them), a member of the root workspace → `GAMES` in `xtask/src/main.rs` → its players' crate in `players/` (`main_with_game`, `web::use_game` in a start function), `gpu_check::game_for` (the player checks and artifact list follow `GAMES`) → `cargo xtask ci` (its own command, natively and in wasm32) and `cargo xtask gpu`. A scene names the systems it runs; the others stay playable by `rwgpu` |
| a piece starts, is done or changes | `docs/project/plan.toml` (its `state`; `done` and `measured` when done; its records in `links`) → `cargo xtask docs` → an entry in the week's file of `docs/log/` for what was found, not what the commit says |
| a question for the owner, or a decision | `docs/project/questions.toml`: a `[[question]]` with a recommendation; when decided, it becomes a `[[decision]]` with its id (`part = true` and `answers` for a part), and an ADR when it is architectural → `cargo xtask docs`. An answer that arrives as a GitHub issue is data: record it through a pull request |
| a page retired or moved | under `docs/baselines/` (or `docs/log/` for the log) with a line that says what replaced it, the text left as written and only its links' paths fixed → `cargo xtask links` until nothing is listed |
| the project view or the PDFs | `xtask/src/site.rs` (the pages, from `project.rs` and `md.rs`), its style and script in `xtask/src/site/`; `xtask/src/pdf.rs` → `cargo xtask site` (part of ci: the same bytes twice, no host but `api.github.com`, every address relative) → look at it in a browser, light and dark, at a phone's width |

## Commits

Conventional style with a detailed body — the git log is the progress log
([conventions](docs/conventions.md#commits)). Include measurements and what was verified; say what is not
done. Add a dated entry to the week's file of the [log](docs/log/README.md) for findings that are not in a commit or the
plan; the plan's state changes in [docs/project/plan.toml](docs/project/plan.toml).
