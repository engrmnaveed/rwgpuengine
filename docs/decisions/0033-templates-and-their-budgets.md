# ADR 0033: Templates and their budgets

- Status: accepted and built, 2026-12-06 (piece E2 of the [plan](../roadmap.md))
- Decided by: the owner for what a template is and that a budget belongs to a template, not to the engine
  (decision `templates-carry-budgets`, 2026-11-30, in [open-questions.md](../open-questions.md)); the
  piece's brief for its shape (a folder with one file, `rwgpu templates`, `rwgpu new --template NAME`, a
  table per template in `budgets.toml`); this ADR for the rest, measured where it could be. No budget limit
  moved; every example's playtests and state hashes are unchanged.
- Builds on: [ADR 0002](0002-cli-first-agent-surface.md) (commands are data),
  [ADR 0003](0003-toml-and-schema-registry.md) (one registry of formats),
  [ADR 0004](0004-few-dependencies-no-proc-macros.md), [ADR 0009](0009-stable-diagnostics.md),
  [ADR 0021](0021-wgpu-renderer-held-to-the-reference.md) (two halves, the players' budgets).

## Context

[vision.md](../vision.md#templates) says what a template is: the engine set up for one kind of game, with
a starter project, the parts of the engine that kind of game needs, its budgets and a reference game.
Before this ADR there was one starter, embedded from `crates/rwgpuengine_cli/template/`, and one flat
`budgets.toml` whose rows mixed two things: what every game shares (the repository, the `rwgpu` program,
the dependency trees) and what was measured on the grid builder's games (Tiny Town, the towns of 50,000
entities, River Town). The second template, the open world, is studied ([E5](../roadmap.md)); its budgets
are [Q30](../open-questions.md), waiting for the owner, and are not added here.

## Decision

**A template is a folder of the repository, `templates/NAME/`**, with one file, `template.toml`, and its
starter project, the folder `starter`. The grid builder's starter moved there unchanged.

```toml
[template]
name = "grid-builder"                 # the folder's name; `rwgpu new --template` takes it
kind = "A builder on a grid"          # the kind of game
about = "A 3D world of simple shapes on a grid of cells, ..."
parts = ["grid", "shapes", "reference-renderer", "gpu-renderer", "native-player", "web-player", "cpu-web-player"]
budgets = "grid-builder"              # its table in budgets.toml, [template.grid-builder]
reference_game = "examples/river_town"
```

**Where the folders live.** Options: `templates/` at the top of the repository (taken); inside the crate
that embeds them, `crates/rwgpuengine_cli/templates/`; a crate per template; or read from disk when
`rwgpu new` runs. Reading from disk would end one self-contained `rwgpu`, so each template's file and
starter are inside the program (`include_str!`, listed in `rwgpuengine_cli::templates`). From the top,
the folder shows that templates are the engine's, not the command's; including files from outside the
crate already happens (`web/index.html`), and no crate is published ([ADR 0019](0019-name-rwgpuengine.md)).
A test holds the list to the folders: every file of each starter and no other, the file readable and
named after its folder, its reference game a project of the repository. As `cargo xtask budgets` builds
them, `rwgpu` went from 2,418,416 to 2,451,696 bytes (of 3,000,000; aarch64 macOS lays a program out in
16 KB pages, and this is two of them and 512 bytes) and the web module from 690,249 to 691,286 (the new
value type in the loader's checker).

**How the file is declared.** In the one registry, `rwgpuengine_data::schema` (`TEMPLATE_FILE`,
`TEMPLATE`), read by `rwgpuengine_data::template`. `parts` has a new value type, `Words`: a non-empty list
of known words, none twice, so a part the engine does not have is E0105 with a suggestion. `rwgpu explain
template` and docs/reference/formats.md describe it; a project's AGENTS.md does not, since it is no file
of a project. `rwgpu templates` (a new entry of `args::COMMANDS`) lists the templates in text and JSON;
`rwgpu new --template NAME` starts from one, and `rwgpu new` with no flag starts from `grid-builder`, as
before. A name that is no template is **E0009** (`unknown-template`), with a did-you-mean hint or the
list, exit code 2. `rwgpu new`'s files are those of before byte for byte, except AGENTS.md, which the
running version generates: it gains the row of `rwgpu templates` and the row of E0009.

**Which rows are whose.** A row is the engine's when it measures something every template shares and no
template changes; the engine's rows hold for every template. Everything measured on a game, a starter or
a download is a template's.

| row | home | why |
|---|---|---|
| `repo.file_bytes` | engine | the repository |
| `cli.binary_bytes` | engine | one `rwgpu` holds every template's starter |
| `deps.runtime_crates`, `deps.proc_macro_crates` | engine | the runtime every template carries; zero proc macros is ADR 0004 |
| `time.incremental_rebuild_ms` | engine | recompiles the engine's crates |
| `players.crates`, `players.proc_macro_crates`, `players.clean_release_build_ms` | engine | the players' workspace |
| `players.pixels_apart` | engine | the wgpu renderer against the reference, on the engine's 271 scenes |
| `web.wasm_bytes`, `players.web_download_bytes`, `players.river_town_folder_bytes` | grid builder | what a browser downloads for its games |
| the other nine `time.*` rows, `players.gpu_frame_us`, `players.river_town_gpu_frame_us` | grid builder | measured on its starter, Tiny Town, its towns of 50,000 and River Town |
| `tablet.startup_ms` | grid builder | its tablets (not enforced yet, Q8) |

That the agent's half needs no GPU stays a rule, not a row: `cargo xtask ci` never builds wgpu, and
`cargo xtask gpu` fails if `Cargo.lock` names it.

**Where the rows are written.** One file still: `[engine.SECTION]` and `[template.NAME.SECTION]`. The
players' rows stay in it, split by home: the gate that measures a row is the row's property, not the
file's, and `players/gpu_check` finds the repository by `budgets.toml`. A separate `players/budgets.toml`
would put a template's numbers in two files. The template's file names its table (`budgets`) rather than
holding its numbers, as the plan has it, and the gate checks the link both ways: each template names a
table that exists, each table is named by one template, each reference game is an example the gate plays.

**budgets.toml's own format** is declared in `xtask/src/budgets.rs` (`ROWS`: section, key, engine or
template, the gate, whether it is a time), as `docs/project/` is in `xtask/src/project.rs`: it is the
gate's file, not one `rwgpu` reads. Before, a misspelt key was read as a limit of 0, "not enforced"; now
a key `ROWS` does not declare, a template's row under `[engine]`, a missing engine row or a value that is
not a whole number is an error with its line and a did-you-mean hint. `cargo xtask budgets` fails if a
row of its gate was not measured.

**The report** holds each measurement to the engine's limit, or to each template's own; a template with
no row for a measurement is not held to it. In the tests a second template, `tiny-test`, carries other
numbers: the measurements that pass the grid builder fail it on its own two smaller rows and nowhere else,
and a smoke chain over the grid builder's limit and within `tiny-test`'s fails the grid builder alone.

**Time rows on shared runners.** In the 32 most recent `ci` runs that reached the budgets (2026-11-28
to 2026-12-06, 96 jobs on three runners, the latest attempt of each) every time row passed; the two
failures recorded on 2026-11-30 (`time.sim_step_us` 8,107 of 8,000 on Linux,
`time.river_town_step_us` 5,849 of 4,000 on macOS) were first attempts that passed when the job ran
again. The spread is that of the machine, not the code:

| row (limit × 4) | runner | median | most | limit ÷ median |
|---|---|---:|---:|---:|
| `time.sim_step_us` (8,000) | macOS | 4,075 | 7,475 | 1.96 |
| `time.sim_step_us` (8,000) | Linux | 3,233 | 5,321 | 2.47 |
| `time.river_town_step_us` (4,000) | macOS | 730 | 2,149 | 5.48 |
| `time.paint_frame_us` (800) | Windows | 479 | 514 | 1.67 |
| `time.paint_frame_us` (800) | macOS | 379 | 726 | 2.11 |

The macOS failure was eight times that row's median. Options: raise the limits or the scale (not
without the owner, and a raise hides a real regression too); the median of several runs, always (three
times the benches' time on every run, and still over when two runs of three are slow); measure again
when over and keep the least (taken); compare with a build of `main` on the same runner (the most exact,
twice the work on every run; not now). **A time row over the least limit that holds it is measured
again, up to three attempts in all, and keeps the least** (`budgets::timed`): noise on a shared machine
only adds time, so the least attempt is the nearest to the code's own cost, and a regression is over in
every attempt. A bench that gives several rows runs again as a whole; the report prints every attempt.
It costs nothing while the rows pass. The attempts are seconds apart, so a runner slow for the whole job
can still fail all three; running the job again remains the answer then.

## Consequences

- Adding a template is a folder, a line in `rwgpuengine_cli::templates` and a table in `budgets.toml`;
  AGENTS.md's "Common changes" has the row. A new measurement is a row in `ROWS`.
- The open world's budgets (Q30) go under `[template.open-world]` once the owner sets them, with the rows
  its benches measure.
- The engine's rows can rule a template out: every starter inside one `rwgpu` of at most 3,000,000 bytes,
  at most 20 crates in the runtime's tree. Raising either is the owner's call, as before.
- Not built: the players' gate measures its times once (the frame times inside the picture check, which
  enforces the frame row itself; a second clean build would cost a minute or more). No flake of them is
  recorded.

## Revisit when

- A second real template comes: whether a template's rows follow its parts (a template without
  `cpu-web-player` would carry no `web.wasm_bytes`), checkable then.
- A starter carries large files (models, textures): `cli.binary_bytes`, an engine row, would carry them.
- A time row fails three attempts on a change that touches nothing it measures: compare with `main` on
  the same runner.
