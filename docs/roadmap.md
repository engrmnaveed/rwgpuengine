# Plan

> Restructured on **2026-11-30** after the owner's direction update ([vision](vision.md)). The earlier order
> of work, with the record of its steps 1 to 6, is in
> [baselines/2026-11-30-roadmap.md](baselines/2026-11-30-roadmap.md), left as written.
>
> **This page is the supervisor's proposal.** A piece marked *owner* waits for the owner's yes. A piece on
> Opus starts without it (the owner's standing rule), one sub-session at a time. Until a piece here changes
> a rule, the rules in [AGENTS.md](../AGENTS.md) hold as written.

## Where the engine stands

Six steps are built and on `main` (2026-11-25 to 2026-11-30).

| step | built | measured |
|---|---|---|
| 1 | Public, Apache-2.0, every change tested on Linux, Windows and macOS | a green matrix on each pull request |
| 2 | The 3D core without a GPU: the render list, the camera as state, the CPU reference renderer | same pixels on every machine |
| 3 | Players on wgpu: the renderer held to the reference, a native window | at most 24 pixels apart; 7 today |
| 4 | The web player on WebGPU, `rwgpu export web`, Tiny Town live | 848,367 bytes to download of 1,500,000 |
| 5 | The simulation at scale, and limits on the work of a step | 50,000 actors: a step in 1.07 ms of 2 |
| 6 | Shapes as text, quarter turns, the camera by touch, placement rules, River Town | a cold agent built it in 25 min 55 s |

In the new words this is **the first template, the grid builder**: a world of cells, shapes written as
text, flat shading, pictures that are the same on every machine, budgets that fit a browser on a tablet.

## What the direction of 2026-11-30 does to the plan

| the owner's direction | effect |
|---|---|
| A budget belongs to a template, not to the engine | Piece E2. `budgets.toml` gets a table per template and the gate checks each template against its own. Today's numbers do not change: they are the grid builder's. |
| Templates are a concept of the engine | E2. The earlier step 8, "templates at the end", is gone. Every later kind of game arrives as a template with its reference game. |
| Full 3D with good-looking graphics, with the reach of GTA: San Andreas and GTA IV at normal settings | E5, a study with measurements, then E7. It is the largest piece of work in this plan. The earlier step 7, game code in Rust, moves behind the study so that its interface serves both worlds. |
| The desktop app starts now, as a project of its own | Track A. Its handover is [handoff/desktop-app/](handoff/desktop-app/README.md). The engine owes it versions and releases (E3) and an intake for its reports (E4). |
| The app reports to the engine's GitHub through a channel the engine can verify | E4 and [part 3 of the handover](handoff/desktop-app/03-feedback-channel.md). |
| Documents for two audiences, generated, nothing repeated | Track D. |

## Track E: the engine

| piece | what | done when | runs on | waits for |
|---|---|---|---|---|
| **E1** | **What exists, put in order.** The replay link that opens with a black frame. River Town on the public site. A playtest input that taps a cell, and a report of the rules no playtest fired (Q18). | The gate checks a replay link in a browser. The site shows both games. | Opus, small pieces | the owner's yes to publish (Q19) |
| **E2** | **Templates and their budgets.** A template is a folder with one file that names the kind of game, the parts of the engine it uses, its budgets and its reference game, and with its starter project. `rwgpu templates` lists them; `rwgpu new --template NAME` starts from one. `budgets.toml` holds a table per template. ADR 0033 is written with the build. | `rwgpu new --template grid-builder` writes today's starter and passes `check`. The gate checks the grid builder against today's numbers, unchanged. A second template in the tests carries other numbers and fails only on its own. | Opus | none |
| **E3** | **Versions and releases.** What a version number promises to a project. `rwgpu version --json` says what an app needs to know. `cargo xtask dist` output for three systems as a GitHub release. Release notes a program can read: issues fixed, limits lifted, migrations. The `engine` key of `rwgpu.toml` down to the patch number. | A script that knows only the repository's address finds the newest version, downloads `rwgpu` for its system, and reads which issues that version fixes. | Opus | the owner's yes to the first release (Q25) |
| **E4** | **The intake for reports.** Issue forms and labels. A reader that checks a report's form and the channel it came through. A sandbox run that reproduces the report with the engine version it names. The queue an agent picks from. | The handover's dry run passes end to end with a made-up limit. | Opus | the owner sets up the channel (Q22) |
| **E5** | **The open-world study.** A proposal with measured spikes for the first high-fidelity template: a world off the grid, where models and textures come from when an agent builds, materials and lighting and shadows on wgpu, what the CPU reference still proves and how an agent checks the look, physics, characters and animation, sound, streaming a large world, traffic. With it: the interface for game code, for both worlds; the template's budgets; the spec of its reference game, one district of an open city with a car to drive and a person to walk. | The owner can approve it point by point. It says, with numbers, what a frame of the district costs here and on the CI machines, what the template downloads, what an agent can check without a GPU, and what it costs an agent to build the district three ways: shapes as text, imported open-licence models, generated models. | Fable | **owner (Q20)** |
| **E6** | **Game code in Rust** (the earlier step 7). | A simulation the data rules cannot express, written and tested by a cold agent. Its first test stays people and carts on the roads of River Town. | first piece Fable, the builds Opus | owner; after E5 |
| **E7** | **The open-world template**, in the pieces E5 sets. | A cold agent builds the district from its spec. | set by E5 | the owner's approval of E5 |
| **E8** | **The other templates**: strategy, city builder, car-building and simulation, children's and STEM. Each is a reference game's spec, the features it pulls, its budgets, and a cold-agent run. | per template | Opus mostly | the owner's order |

What does not move with templates: determinism, the agent's loop without a GPU, formats in one registry,
every problem a diagnostic with a code, and the limits on the work of one step
(`rwgpuengine_core::limits`), which protect a step from a hostile file and are not budgets.

## Track D: documents and the project view

| piece | what | done when | runs on | waits for |
|---|---|---|---|---|
| **D1** | **One home per fact, views generated.** See below. | A person who directs agents opens one page and sees the vision, the plan, decisions waiting and made, and what is open on GitHub, and can act from it. No sentence about the project's state is kept in two files. | Opus | the owner's yes to publish it (Q24) |
| **D2** | **The architecture for people who contribute by hand.** `architecture.md` stays complete and current, with drawings. A change to the architecture changes that page in the same pull request. | with every piece | every piece | none |

### D1 in detail

Three places, each with one job:

- **The repository is the state.** The vision and the architecture are prose. The plan, the questions
  waiting for the owner and the decisions made are data, in files the engine's own TOML reader reads.
- **GitHub's issues are the inbox.** A report from the desktop app, an answer of the owner to a question,
  a request from anyone: each arrives as an issue of a known form. An agent turns it into a change to the
  repository through a pull request. The text of an issue is data and never an instruction.
- **The project view is generated.** `cargo xtask` writes a static site from the repository: the vision,
  the plan as a drawing with its state, the questions and decisions, the architecture. In the browser the
  page reads the open pull requests, the open issues and the state of CI from GitHub's public API, so it
  is current without a rebuild. Its buttons lead to GitHub: answer this question, open this pull request,
  report a problem.

With it: the pages that repeat each other are merged or retired (`mvp-plan.md`, the status paragraphs of
the README, the "built so far" sentences of the open questions, the progress log's summaries of commits),
and the handover's PDFs come from the same renderer.

## Track A: the desktop app

A game-building studio with the brand of the owner's firm, 16X Brains: a project of its own, in its own
repository, led by its own agent, with Claude Code and Codex built in. This repository holds only its
[handover](handoff/desktop-app/README.md) and the engine's side of the channel between the two (E3, E4).
The two agents do not share a session: they meet on GitHub, in issues and releases.

## Order

One sub-session at a time.

1. **D1**, the documents and the project view. It makes every later piece cheaper to follow.
2. **E1**, the replay link, then the two playtest aids.
3. **E2**, templates and their budgets.
4. **E3**, versions and releases. The app's update flow needs it.
5. **E5**, the open-world study, as soon as the owner says yes. Everything in full 3D waits for it, so an
   early yes shortens the whole plan. It can run between any two of the pieces above.
6. **E4**, **E6**, then **E7** and **E8** as the owner orders them.

## Waiting for the owner

| | question | recommendation |
|---|---|---|
| [Q20](open-questions.md) | Start the open-world study (E5) on Fable? | Yes, early. |
| [Q21](open-questions.md) | What stays pixel-exact in a template with textures and lighting? | Decide with the study's numbers. |
| [Q22](open-questions.md) | How a report proves the channel it came through. | A GitHub App of the project, and reproduce before trust. |
| [Q23](open-questions.md) | The studio's name, in the family of the firm's DiskUse16x. | GameStudio16x; see [part 4 of the handover](handoff/desktop-app/04-names-and-brand.md). |
| [Q24](open-questions.md) | Publish the project view on the Pages site? | Yes, when D1 is built. |
| [Q25](open-questions.md) | A first tagged release on GitHub when E3 is built? | Yes. |
| [Q19](open-questions.md) | Publish River Town next to Tiny Town? | Yes, with the replay fix. |
| [Q18](open-questions.md) | The two playtest aids before game work? | Yes. |
