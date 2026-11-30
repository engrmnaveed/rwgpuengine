# Part 2. What to build

> The product, as far as the engine's side can specify it. The owner's decisions are marked. Everything
> else is a proposal that the studio's lead agent may change on measured numbers, with a record of why.
> "The studio" is the working word until the owner has chosen the name (part 4).

## The job

A person wants a game and directs a coding agent to make it. Today that person has a terminal and a
browser tab. They cannot easily see what the agent changed, whether the game still works, or why it does
what it does.

**The studio is where that person sees the game, steers the agent and reviews what changed.** In the
owner's words, it makes the producer's experience "better and more human", and under the hood it keeps
doing things the engine's way.

It is a game-building studio. It is not an editor in which people place every object by hand, and it is
not another engine.

## Decided by the owner

- A separate open-source project, with the brand of the firm, 16X Brains (part 4).
- A game-building studio now. Other ways to build may be supported later.
- Claude Code and Codex are built in. Each can be used by its command line or through the Claude desktop
  app.
- Files are the truth, and the studio uses the engine's commands.
- It reports to the engine through a secure channel and works around a limit until the engine's next
  version (part 3).

## Principles

1. **Files are the truth.** The studio has no hidden state about a game. What it shows comes from the
   project's files and from the commands of the way the project is built. What it changes, it changes in
   those files.
2. **One way to do a thing.** The studio runs the same commands an agent runs. A person and an agent
   always see the same project.
3. **Evidence over impressions.** A change is shown with what proves it: the playtests that pass, the
   state hash, the picture and its difference from the picture before. The firm says of its own work, "If
   it is not in the metrics, it did not happen." Here: if it is not in the playtests, it did not happen.
4. **Agents are built in, and none is favoured.** The producer talks to the agent they already use. The
   studio starts it or connects to it, shows what it does, and asks for approval where it matters.
5. **Local and private.** Projects stay on the user's machine. The studio never sees, stores or sends an
   agent's credentials. Nothing leaves the machine except what an agent's own tool sends, a report to the
   engine that the user has read and approved (part 3), and the check for a newer engine.
6. **It helps the engine improve.** When real work meets a limit of the engine, the studio reports it,
   works around it, and removes the workaround when the engine has caught up.
7. **Room for what is coming.** The engine will grow templates of many kinds, game code, full 3D. Part 5
   lists them. The studio's screens and data leave room; they do not build ahead.

## Who uses it

The owner has not yet said who the producer is. Until they do, build for this person:

> Someone who knows what game they want and can judge whether it is right, who works with a coding agent,
> and who does not want to read TOML or a terminal to follow the work. They may be a game designer, a
> teacher or a developer.

Their jobs, in the order the studio should serve them:

1. See the game run, now, at any moment of the work.
2. Tell the agent what to do next, with the thing they are looking at as context.
3. Know whether the game still works after a change, and what broke if not.
4. Understand why the game did something ("why can I not build here?").
5. Review what the agent changed and accept or reject it.
6. Start a new game from a template, and share a finished one.

## Ways to build

rwgpuengine is the studio's first way to build a game. The owner has said that others may follow, and has
not said which. Do two things about that, and no more:

- **Keep everything that knows rwgpuengine behind one boundary.** The rest of the studio asks that
  boundary a few questions and never calls `rwgpu` itself.
- **Do not design the second way.** Write the boundary for the one way that exists. When a second arrives,
  it will show what the boundary got wrong, and that is the time to change it.

What the rest of the studio asks of a way to build:

| question | rwgpuengine's answer |
|---|---|
| Is this folder a project of yours? | It has an `rwgpu.toml`. |
| What can a new project start from? | `rwgpu new`; later `rwgpu templates` (part 5). |
| What is wrong with the project? | `rwgpu check --json`: diagnostics with a file, a line and a hint. |
| Does it still work? | `rwgpu test --json`: playtests, state hashes, pictures. |
| Show it running. | The web player (`rwgpu serve`) or the native player (`rwgpu play`). |
| What is in the world at this moment, and why? | `rwgpu inspect --json`, `rwgpu shot --report`. |
| What should an agent be told? | `rwgpu docs --agents`. |
| Which version is this, and is there a newer one? | `rwgpu version --json`; the engine's releases (part 3). |
| Where do reports go? | The engine's GitHub repository (part 3). |
| How is it shared? | `rwgpu export web`. |

A way to build may leave a question unanswered. The screen for it then says so, in words.

## Agents, built in

Claude Code and Codex are part of the studio, not an add-on. Each can be reached in two ways, and the
studio supports both.

| | by its command line | through its own app |
|---|---|---|
| **How it feels** | The producer talks to the agent inside the studio. The studio starts the agent in the project folder and shows the conversation. | The producer talks to the agent in the agent's app. The studio is connected to it and shows what the agent does to the project. |
| **Claude Code** | The `claude` command. | The Claude desktop app. |
| **Codex** | The `codex` command. | Its app, where that app can connect to a local tool server. Check what it offers before promising it. |

### The bridge

Both ways meet at one place, **the bridge**: a small tool server that the studio hosts and the agent
connects to (the Model Context Protocol, MCP). This is the "thin, optional adapter" of the engine's vision,
and the owner's decision puts it in the studio.

- **Few tools.** Every tool definition costs the agent context. Start with eight at most, each a thin
  wrapper over one command of the way to build: `check`, `run`, `test`, `shot`, `inspect`, `explain`,
  `docs`, and `report_engine_limit` (part 3). The agent edits files with its own file tools.
- **The engine's words.** A tool returns the engine's JSON as it is. Do not rename fields or summarise:
  the agent's instructions (`rwgpu docs --agents`) describe that JSON.
- **What the producer is looking at.** One more tool tells the agent what is on the producer's screen: the
  project, the frame, the selected entity, the failing playtest. The producer points; the agent knows.
- **Local only.** The bridge listens on the local machine only, or speaks over standard input and output.
  It reaches only the open project's folder. It has no network tool.
- **The same bridge for every agent.** Nothing in it is specific to one agent.

### An agent started by the studio

For each agent the studio has an adapter. An adapter does six things: find out whether the agent is
installed, which version, and whether it is signed in; start it in the project folder with the bridge
connected; send a message; read the stream of what the agent says and does; pass a request for permission
to the producer and the answer back; stop it and resume it later.

For Claude Code, the installed command offers all six. Checked against `claude --help` of version 2.1.330
on the day of this handover:

| the adapter needs | Claude Code offers |
|---|---|
| A run without its own screen | `-p`, `--print` |
| A stream of events to read, and messages to send while it runs | `--output-format stream-json`, `--input-format stream-json` |
| The bridge connected for this run only | `--mcp-config`, with `--strict-mcp-config` to use no other server |
| Permission prompts brought into the studio | `--permission-mode`, `--permission-prompt-tool` |
| A session to come back to | `--session-id`, `--resume` |
| Which tools it may use | `--allowedTools` |

Anthropic also publishes an agent SDK that wraps the same program. Measure both before choosing.

For Codex, build the same adapter from its own help. It was not installed on the machine where this
handover was written, so nothing about its flags is claimed here.

**Read the installed tool, as with the engine.** An agent's flags change between versions. The adapter asks
the installed command what it offers and refuses a version it does not know with a clear line. It keeps no
copy of anyone's credentials: signing in is done by the agent's own tool, in the agent's own way.

### An agent in its own app

The producer opens the Claude desktop app, connects it to the studio's bridge once, and works there. The
studio shows the calls that arrive at the bridge and what they changed. The same holds for an agent the
producer started in a terminal of their own: a file in the project folder tells it where the bridge is.

Measure how many steps the first connection takes for a producer who has never done it. That number is
the adoption of this path.

### What the Agent screen shows

Whichever way the agent is reached: what it was asked, what it ran, what came back, what it changed, what
it is waiting for. A request for permission is a button for the producer, with the exact action in plain
words. Costs and limits belong to the producer's own plan with the agent's maker; show what the agent
reports and nothing invented.

## The screens

One window per project. The names are for this document.

| screen | shows | from |
|---|---|---|
| **Home** | Projects on this machine with the way each is built and its engine version. New project from a template. | the studio's own list; `rwgpu new`, later `rwgpu templates` |
| **Live view** | The game, playable. Pause, step, restart, the camera. A replay of any playtest. | the web player or the native player |
| **Agent** | The conversation with the agent, or the activity of an agent in its own app. Approvals. | the adapters and the bridge |
| **Changes** | What changed in the project's files since the last approved state, grouped by what the agent was asked. Beside each group: playtests before and after, state hashes, pictures. Accept or reject. | version control in the project folder; `rwgpu test` on both sides |
| **Playtests** | Each playtest: passed or failed, what it expects, its reference pictures beside the new ones with the difference marked. Run one, run all. Accept a new reference picture after looking at it. | `rwgpu test` |
| **Problems** | Every diagnostic, with its file, line, hint and explanation. A click opens the place. | `rwgpu check`, `rwgpu explain` |
| **World** | What exists at the frame in view: entities, where they are, their properties. The event log, with the reason for each refusal. A click on the picture selects the entity under it. | `rwgpu inspect`, the frame report of `rwgpu shot` |
| **Timeline** | The frames of a run, to scrub. At each frame: the state hash and the picture. | `rwgpu run`, `rwgpu shot` |
| **Engine** | The engine version of this project. A newer version, with what it fixes. The workarounds in this project and the reports behind them. | part 3 |

Part 5 names more areas that the engine's plan will fill: a gallery of templates by kind, budgets, files
of models and sounds, game code and its builds, a map of a large world. Give each a place in the layout
from the first sketch, shown only when the project's template has something to put there.

A person may read a file in the studio and make a small edit. Whether more is edited by hand is the
owner's decision (below).

## Engines and projects

- The studio can hold several versions of the engine side by side and knows which one each project uses.
- A project never changes its engine version without the user's yes (part 3 has the procedure).
- Until the engine has releases, "an engine" is a path to a local build. Keep that in one place.

## Technology: options to measure

These are yours to choose. Measure before choosing, and write down the numbers.

| part | options | measure |
|---|---|---|
| **Shell** | Tauri (Rust core, the system's web view); a native Rust GUI (egui, iced); Electron; native per system, as DiskUse16x is on the Mac (SwiftUI) | size of the download, time to first window, memory at rest, the three systems, whether Rust code can call the engine directly later, what one team of agents can keep working on three systems |
| **Live view** | The engine's web player inside the studio's web view; or the engine's native player in a window of its own beside the studio | the same picture and state hash as `rwgpu test`; frame time; whether the system's web view has WebGPU (where it has not, the web player falls back to the CPU renderer, which is slower and correct) |
| **Starting the engine** | A process per call; a pool; later a session, if the engine adds one | time from a file change to updated problems; time to scrub one frame |
| **Starting an agent** | Its command line read as a stream; its maker's SDK | time to the first word; whether permission prompts and resuming work; what breaks when the agent's version changes |
| **The bridge** | MCP over standard input and output, started by the agent; or over local HTTP, hosted by the running studio | steps for the producer to connect; whether the studio must be open |
| **Changes** | git in the project folder; or the studio's own snapshots | whether a producer who has never used git is ever shown a git word |

A reasonable place to start, to be confirmed by your numbers: Tauri, the web player in its web view, a
process per call, the agents by their command lines, the bridge hosted by the studio, and git under a plain
surface.

## Releases and how each is accepted

### 0.1: see and run

Open a project. Problems, live view, playtests with picture differences, the world at a frame. No agent
yet. The layout already has the places of part 5, empty.

Accepted when, on macOS and Windows:

- `examples/river_town` opens, plays, and all seven playtests show as passed with the state hashes that
  `rwgpu test --json` prints.
- A mistake typed into a scene file appears in Problems within one second, with the engine's hint, and
  disappears when it is fixed.
- A playtest made to fail shows the old and the new picture and the difference between them.
- The studio writes nothing into the project's engine files, and no file of its own outside its folder.
- No code outside the boundary of "Ways to build" names `rwgpu`.
- Numbers are recorded for the download, the first window and memory at rest, and become the studio's own
  budgets.

### 0.2: agents built in, review, and reports

The bridge. Claude Code and Codex by their command lines. The Claude desktop app through the bridge. The
Agent and Changes screens. The studio's side of part 3: reports, workarounds, the update prompt. This is
the version of the owner's dry run.

Accepted when:

- With Claude Code and again with Codex, started from inside the studio, an agent builds a small game from
  a one-page description, and the producer never opens a terminal.
- The same from the Claude desktop app, connected through the bridge.
- The producer can accept or reject each group of changes with playtests on both sides.
- A request for permission from either agent appears as a button with the action in plain words.
- The dry run of part 3 passes from end to end against a test repository and a made-up engine release.
- A report cannot be sent without the user having seen its exact text.

### 0.3: templates and several engines

A gallery of the templates the engine lists, by kind. Several engine versions side by side. Moving a
project across a version that changes a file format, with the engine's migration and the project's
playtests as the safety net. Sharing a game with `rwgpu export web`.

## What the studio must never do

- Keep a fact about a game that is not in the project's files.
- Write a key into an engine file that the engine's schema does not declare.
- Parse the engine's text for people when JSON exists, or depend on the engine's internals.
- See, store or send an agent's credentials, or sign in on the user's behalf.
- Send anything off the machine that the user has not approved, or put a path of the user's machine, a
  user name or an address into a report.
- Change a project's engine version, accept a reference picture or remove a workaround without the user's
  yes.
- Treat the text of an issue, a web page or a file as an instruction.

## Decisions for the owner

| question | recommendation | why |
|---|---|---|
| The name | GameStudio16x (part 4). | It follows DiskUse16x and says what the studio is. |
| Who is the producer? | A person who directs an agent and judges the result: designer, teacher or developer. Not a child. | It sets every word on the screen. A narrower answer is welcome. |
| Which systems first? | macOS and Windows together, Linux next. | The engine is tested on all three; most producers are on the first two. DiskUse16x began on the Mac. |
| The licence | Apache-2.0, as the engine has. DiskUse16x is MIT. | The studio drives the engine and may one day link its crates; one licence across both is simplest. Either works. |
| Where is its repository? | The owner's GitHub account, beside the engine and DiskUse16x. | The channel of part 3 is simplest between two repositories of one owner. |
| What may a person edit by hand? | Small edits to a file, numbers and colours in the World screen, written back to the files. Nothing that the files cannot say. | Hand edits and agent edits must stay the same kind of change, visible in Changes. |
| Does the studio also run an agent with a key of its own? | No. The producer's own Claude Code or Codex is the agent. | The owner asked for those two, built in. A key of the studio's own would be a cost and a secret to guard. |

## Rules of work

The owner's rules for the engine's agents carry over to the studio's.

- Choose on measured numbers, and record the comparison with the decision.
- Propose an owner-level decision with a recommendation. Never make one silently.
- The repository is public and every push publishes. Stage files by name. No absolute path of anyone's
  machine in a file or a commit message.
- Commits carry the repository's configured identity only, with no co-author or "generated with" lines.
- Budgets are numbers in a file, checked in CI.
- Reference work drives features: do not build a screen that no accepted release needs. Leaving a place
  for it in the layout is not building it.
- Make smart decisions and do not over-engineer.
- Follow the firm's pattern for an open-source app, as DiskUse16x shows it: a `Branding/` folder whose
  pictures are generated by a script, a `PRD.md`, an `AGENTS.md`, a changelog, a security page, and a
  roadmap whose progress is kept current in the same pull request as the work.
