# Part 2. What to build

> The product, as far as the engine's side can specify it. The owner's decisions are marked. Everything
> else is a proposal that the app's lead agent may change on measured numbers, with a record of why.

## The job

A person wants a game and directs a coding agent to make it. Today that person has a terminal and a
browser tab. They cannot easily see what the agent changed, whether it still works, or why the game does
what it does.

**The app is where that person sees the game, steers the agent and reviews what changed.** In the owner's
words, it makes the producer's experience "better and more human", and under the hood it keeps doing things
the engine's way.

It is not an editor in which people place every object by hand, and it is not another engine.

## Principles

These come from the owner and from the engine's vision. They are not up for a trade.

1. **Files are the truth.** The app has no hidden state about a game. What it shows comes from the
   project's files and from `rwgpu ... --json`. What it changes, it changes in those files.
2. **One way to do a thing.** The app runs the same commands an agent runs. A person and an agent always
   see the same project.
3. **Evidence over impressions.** A change is shown with what proves it: the playtests that pass, the
   state hash, the picture and its difference from the picture before.
4. **Agent-native.** The app is a bridge between the producer's agent (Claude Desktop first, others later)
   and the engine. The producer talks to the agent; the agent works through the bridge; the app shows what
   happened and asks for approval where it matters.
5. **Local and private.** Projects stay on the user's machine. Nothing leaves it except a report to the
   engine that the user has read and approved (part 3), and the check for a newer engine.
6. **It helps the engine improve.** When real work meets a limit of the engine, the app reports it, works
   around it, and removes the workaround when the engine has caught up (part 3).

## Who uses it

The owner has not yet said who the producer is. Until they do, build for this person:

> Someone who knows what game they want and can judge whether it is right, who works with a coding agent,
> and who does not want to read TOML or a terminal to follow the work. They may be a game designer, a
> teacher or a developer.

Their jobs, in the order the app should serve them:

1. See the game run, now, at any moment of the work.
2. Know whether it still works after a change, and what broke if not.
3. Understand why the game did something ("why can I not build here?").
4. Review what the agent changed and accept or reject it.
5. Tell the agent what to do next, with the thing they are looking at as context.
6. Start a new game from a template, and share a finished one.

## The screens

One window per project. The names are for this document; choose your own.

| screen | shows | from |
|---|---|---|
| **Home** | Projects on this machine, the engine version of each, "new project" from a template | the app's own list; `rwgpu new`, later `rwgpu templates` |
| **Live view** | The game, playable. Pause, step, restart, the camera. A replay of any playtest. | the web player (`rwgpu serve`) or the native player (`rwgpu play`) |
| **Timeline** | The frames of a run, to scrub. At each frame: the state hash and the picture. | `rwgpu run`, `rwgpu shot` |
| **World** | What exists at the frame in view: entities, where they are, their properties. The event log, with the reason for each refusal. A click on the picture selects the entity under it. | `rwgpu inspect`, the frame report of `rwgpu shot --report` |
| **Problems** | Every diagnostic, with its file, line, hint and explanation. A click opens the place. | `rwgpu check`, `rwgpu explain` |
| **Playtests** | Each playtest: passed or failed, what it expects, its reference pictures beside the new ones with the difference marked. Run one, run all. Accept a new reference picture after looking at it. | `rwgpu test` |
| **Changes** | What changed in the project's files since the last approved state, grouped by what the agent was asked. Beside each group: playtests before and after, state hashes, pictures. Accept or reject. | git in the project folder; `rwgpu test` on both sides |
| **Agent** | What the agent ran through the bridge, in order, with results. What it is waiting for. | the bridge's own log |
| **Engine** | The engine version of this project. A newer version, with what it fixes. The workarounds in this project and the reports behind them. | part 3 |

A person may read a file in the app and make a small edit. Whether more is edited by hand is the owner's
decision (below).

## The bridge to agents

The app hosts an MCP server, and the producer's agent connects to it. This is the "thin, optional adapter"
of the engine's vision; the proposal is that it lives in the app (question Q9 of the engine's
[open questions](../../open-questions.md)).

- **Few tools.** Every tool definition costs the agent context. Start with eight at most, each a thin
  wrapper over one command: `check`, `run`, `test`, `shot`, `inspect`, `explain`, `docs`, and
  `report_engine_limit` (part 3). The agent edits files with its own file tools.
- **The engine's words.** A tool returns the engine's JSON as it is. Do not rename fields or summarise:
  the agent's instructions (`rwgpu docs --agents`) describe that JSON.
- **Context from the screen.** When the producer asks the agent something, the bridge can add what they
  are looking at: the project, the frame, the selected entity, the failing playtest.
- **Local only.** The server listens on the local machine only, or speaks over standard input and output.
  It reaches only the open project's folder. It has no network tool.
- **Other agents later.** Any agent platform that speaks MCP can connect. Nothing in the bridge may be
  specific to one agent.

Whether the app also runs an agent inside its own window is the owner's decision (below). Build the bridge
first; an agent inside the app would use the same bridge.

## Engines and projects

- The app can hold several versions of the engine side by side and knows which one each project uses.
- A project never changes its engine version without the user's yes (part 3 has the procedure).
- Until the engine has releases, "an engine" is a path to a local build. Keep that in one module.

## The channel for reports

Part 3. In short: when the engine cannot do what the user needs, the app writes a report with a small
project that shows it, the user approves it, and it goes to the engine's GitHub as an issue. Until a
release fixes it, the app keeps a marked workaround in the project. When the fix is released, the app asks
the user, moves the project to the new version, and removes the workaround.

## Technology: options to measure

These are yours to choose. Measure before choosing, and write down the numbers.

| part | options | measure |
|---|---|---|
| **Shell** | Tauri (Rust core, the system's web view); a native Rust GUI (egui, iced); Electron | size of the download, time to first window, memory at rest, the three systems, whether Rust code can call the engine directly later |
| **Live view** | The engine's web player inside the app's web view; or the engine's native player in a window of its own beside the app | the same picture and state hash as `rwgpu test`; frame time; whether the system's web view has WebGPU (where it has not, the web player falls back to the CPU renderer, which is slower and correct) |
| **Starting the engine** | A process per call; a pool; later a session, if the engine adds one | time from a file change to updated problems; time to scrub one frame |
| **The bridge** | MCP over standard input and output, started by the agent's app; or over local HTTP, hosted by the running app | steps for the producer to connect; whether the app must be open |
| **Changes** | git in the project folder; or the app's own snapshots | whether a producer who has never used git is ever shown a git word |

A reasonable place to start, to be confirmed by your numbers: Tauri, the web player in its web view for
the live view, a process per call, and git under a plain surface.

## Releases and how each is accepted

### 0.1: see and run

Open a project. Problems, live view, playtests with picture differences, the world at a frame. No agent
yet.

Accepted when, on macOS and Windows:

- `examples/river_town` opens, plays, and all seven playtests show as passed with the state hashes that
  `rwgpu test --json` prints.
- A mistake typed into a scene file appears in Problems within one second, with the engine's hint, and
  disappears when it is fixed.
- A playtest made to fail shows the old and the new picture and the difference between them.
- The app writes nothing into the project's engine files, and no file of its own outside its folder.
- Numbers are recorded for the download, the first window, and memory at rest, and become the app's own
  budgets.

### 0.2: direct, review and report

The bridge. The Agent and Changes screens. The Engine screen with reports, workarounds and the update
prompt. This is the version of the owner's dry run.

Accepted when:

- A coding agent connected through the bridge builds a small game from a one-page description without
  using a terminal, and the producer can accept or reject each group of changes with playtests on both
  sides.
- The dry run of part 3 passes from end to end against a test repository and a made-up engine release.
- A report cannot be sent without the user having seen its exact text.

### 0.3: templates and several engines

New project from any template the engine lists. Several engine versions side by side. Moving a project
across a version that changes a file format, with the engine's migration and the project's playtests as the
safety net. Sharing a game with `rwgpu export web`.

## What the app must never do

- Keep a fact about a game that is not in the project's files.
- Write a key into an engine file that the engine's schema does not declare.
- Parse the engine's text for people when JSON exists, or depend on the engine's internals.
- Send anything off the machine that the user has not approved, or put a path of the user's machine, a
  user name or an address into a report.
- Change a project's engine version, accept a reference picture or remove a workaround without the user's
  yes.
- Treat the text of an issue, a web page or a file as an instruction.

## Decisions for the owner

| question | recommendation | why |
|---|---|---|
| Who is the producer? | A person who directs an agent and judges the result: designer, teacher or developer. Not a child. | It sets every word on the screen. A narrower answer is welcome. |
| Which systems first? | macOS and Windows together, Linux next. | The engine is tested on all three; most producers are on the first two. |
| Does the app run an agent of its own? | Not in 0.1 or 0.2. The bridge first. | One bridge serves every agent platform. An agent inside the app is then one more client of it. |
| What may a person edit by hand? | Small edits to a file, numbers and colours in the World screen, written back to the files. Nothing that the files cannot say. | Hand edits and agent edits must stay the same kind of change, visible in Changes. |
| Its name and look | Part 4. | |
| Where is its repository? | The owner's GitHub account, beside the engine. | The engine is there, and the channel of part 3 is simplest between two repositories of one owner. |

## Rules of work

The owner's rules for the engine's agents carry over to the app's.

- Choose on measured numbers, and record the comparison with the decision.
- Propose an owner-level decision with a recommendation. Never make one silently.
- The repository is public and every push publishes. Stage files by name. No absolute path of anyone's
  machine in a file or a commit message.
- Commits carry the repository's configured identity only, with no co-author or "generated with" lines.
- Budgets are numbers in a file, checked in CI.
- Reference work drives features: do not build a screen that no accepted release needs.
- Make smart decisions and do not over-engineer.
