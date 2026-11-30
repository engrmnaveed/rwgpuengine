# Part 5. What the engine will have

> Early notice, asked for by the owner: what is decided or planned in the engine and not built, so that
> the studio's plan and its screens leave room. **This is a forecast and not a contract.** Build nothing
> against it until the installed engine offers it. Written on 2026-11-30; the engine's
> [plan](../../roadmap.md) is the current state, and this page is the picture of that day.

## How to read this page

Each item has a state.

| state | means |
|---|---|
| **Decided** | The owner has decided it. It will exist. Its shape is not designed yet unless the item says so. |
| **Planned** | It is a piece of the engine's plan. The shape shown here is the engine side's draft and will change. |
| **Under study** | A study is measuring it. Nothing about its shape is known until the owner approves the study's proposal. |
| **Open** | A question nobody has answered. Listed so that the studio is not surprised. |

"Leave room" means a place in the layout, a field in the studio's data, a name in its code. It does not
mean a working feature.

## The short list

| what is coming | state | piece of the plan | the studio leaves room for |
|---|---|---|---|
| Templates, one per kind of game | Decided | E2, E8 | a gallery by kind; a project knows its template |
| Budgets that belong to a template | Decided | E2 | a budget view per project |
| Versions and releases of the engine | Planned | E3 | an engine manager; update prompts |
| An intake for reports, with states | Planned | E4 | the state of each report, in the Engine screen |
| Aids for playtests | Planned | E1 | recording a playtest; which rules are proven |
| Game code in Rust | Planned | E6 | a build step; code in Changes; build problems |
| Full 3D: an open world with good-looking graphics | Decided; shape under study | E5, E7 | files of models and sounds; a map; a look view |
| More templates: strategy, city builder, car-building, children's | Decided as a direction | E8 | views that a kind of game brings with it |
| Sound | Decided as a mechanism | with a template | a list of sound events; playback in the live view |
| A long-running session of the engine | Open | none | the engine boundary of part 2 |
| Phones and tablets | Open | none | more targets under "share" |

## Templates

**Decided.** A template is the engine set up for one kind of game: a starter project, the parts of the
engine that kind needs, the budgets that fit it, and a reference game that proves it. A budget is a
template's and not the engine's.

**The kinds**, from the engine's vision:

| kind | state on 2026-11-30 |
|---|---|
| Planning builder on a grid | Built. It is what the engine is today; its reference games are Tiny Town and River Town. |
| Puzzle and simple learning games | Works with the same parts; one example, Coin Vault. No template of its own yet. |
| Children's games, fun and STEM | Decided as a kind. Needs sound and motion first. |
| Strategy, for teenagers and adults | Decided as a kind. Needs game code. |
| City builder, with the reach of Cities: Skylines | Decided as a kind. Needs game code, then people and traffic. |
| Car-building and simulation | Decided as a kind. Needs movement off the grid and physics. |
| Open world in full 3D | Decided as a kind. Under study now. |

**Planned shape (piece E2), a draft:**

```text
rwgpu templates --json          lists the templates this engine has
rwgpu new PATH --template NAME  starts a project from one
```

```json
{
  "command": "templates",
  "templates": [
    {
      "name": "grid-builder",
      "title": "Builder on a grid",
      "kind": "planning-builder",
      "summary": "Place buildings on a map of cells, within a budget, toward goals.",
      "world": "grid",
      "reference_games": ["tiny_town", "river_town"],
      "parts": ["shapes-as-text", "placement-rules", "counts"],
      "budgets": { "web_download_bytes": 1500000, "frame_us": 4000, "step_us": 2000 }
    }
  ]
}
```

Every name and number in that block is an illustration. What will hold: a list, a name per template, a
kind, a line for people, what it is made of, its budgets, its reference game.

**The studio leaves room for:**

- A gallery of templates, filtered by kind, each with a picture from its reference game, what it can and
  cannot do, and its budgets. Kinds that are decided and not built may be shown as "coming", with nothing
  to click.
- The template of a project, shown wherever the project is shown. Screens appear and disappear by the
  template: a project of the grid builder has no map of a large world and no models to list.
- The AGENTS.md of the template. `rwgpu docs --agents` will print the one that fits the project.

## Budgets

**Decided** that each template has its own. **Not designed:** whether the engine will measure a game
project against its template's budgets, and with which command. Today the engine measures its own
reference games in its own gate.

**The studio leaves room for:** a view per project with a few numbers against their limits: what the game
downloads, how long a frame and a step take, how long it loads. If the producer needs that view before the
engine offers the numbers, that is a report (part 3).

## Versions and releases

**Planned (piece E3).** Part 3 shows the draft of release notes a program can read. Also planned: `rwgpu`
for three systems as a download, the `engine` key of `rwgpu.toml` down to the patch number, a migration
when a file format changes, and what a version number promises to a project.

**The studio leaves room for:** several engines installed side by side; a project pinned to one; what a
newer version fixes for this project; a history of the versions a project has been on.

## The intake for reports

**Planned (piece E4).** Part 3 has the states a report moves through: reproduced, needs information,
accepted, declined, in progress, fixed in a version.

**The studio leaves room for:** showing that state for each report the user sent, read from the issue.

## Aids for playtests

**Planned (piece E1).** Two small things both builders of River Town asked for: a playtest input that taps
a cell of the world, where today it taps a pixel; and a report of the game's rules that no playtest
exercised.

**The studio leaves room for:**

- Recording a playtest by playing: the producer plays in the live view, and the studio writes the inputs
  as a playtest file. The engine does not offer recording yet; with cell taps it becomes simple to write.
- A view of which rules of the game are proven by a playtest and which are not.

## Game code in Rust

**Planned (piece E6), after the study.** Today a game's rules are tables in text files. Rules that tables
cannot express will be Rust code inside the project. This changes how a project feels more than any other
item on this page:

- A project gains source code, and with it a **build**: seconds or more, where today a change shows at
  once.
- A build can fail. Its errors are the Rust compiler's, with a file and a line, and belong in Problems
  beside the engine's.
- The machine needs the Rust toolchain. The engine's repository pins its version.
- Changes will contain code as well as data. Review is the same: playtests before and after.
- Faster ways to see a code change (reloading code while the game runs) are in the engine's vision, with
  no date.

**The studio leaves room for:** a state "building" between "changed" and "running"; a place for build
progress and build problems; code shown in Changes; the toolchain as something the studio can check and
explain.

## Full 3D: the open-world template

**Decided as a direction** by the owner on 2026-11-30: the engine carries full 3D games with good-looking
graphics, through a template with budgets of its own. **Its shape is under study** (piece E5, started that
day). The study's questions say what may arrive; none of it is designed:

| the study asks about | if it arrives, a project gains | the studio would want |
|---|---|---|
| A world off the grid | positions and turns that are not cells | an inspector that does not assume cells |
| Models and textures | files that are not text, perhaps large, each with a licence | a browser of these files with previews, sizes and licences |
| The look: materials, sun and sky, shadows, night | a picture that needs a GPU, and a time of day | a control for the time of day; the frame time against its budget |
| What stays pixel-exact | perhaps two pictures of one frame: an exact one of the structure, and the GPU's of the look | a switch between the two; picture differences that understand a tolerance |
| Physics | bodies, collisions | a view that draws them over the game |
| People and animation | motion data | a preview of a figure moving |
| A large world from text | a city too large for one screen, loaded in parts | a map to move about on; progress while loading |
| Traffic and people | many moving things | counts and overlays in the inspector |

**The studio leaves room for:** three areas that a grid builder's project leaves empty: **Files** (models,
textures, sounds), **Map** (a large world from above), and **Look** (the GPU's picture, the time of day,
the frame time). And one assumption to avoid everywhere: that a position is a cell.

When the owner has approved the study's proposal, this section is rewritten from it.

## More templates

**Decided as a direction; each waits for its reference game.** A kind of game brings its own way of
looking at a world:

- **City builder:** overlays on the map (who lives where, where traffic is slow).
- **Strategy:** units, their orders, an opponent's turn.
- **Car-building and simulation:** parts and their numbers, tuned while the game runs.
- **Children's and learning games:** how the game looks and feels at the size of a tablet or a phone, by
  touch.

**The studio leaves room for:** a live view that can show the game at the size of a phone or a tablet; and
panels that a template can add to the inspector. Do not design those panels now.

## Sound

**Decided as a mechanism:** a sound is an event the simulation writes into its log, so that it can be
tested without a speaker; each player plays it with its platform's audio. No sound exists yet.

**The studio leaves room for:** sound events in the event log of the World screen, and a mute button on
the live view.

## Open

- **A long-running session of the engine.** Today each command starts the program anew. A session to
  step, scrub and inspect is added when the studio measures that it is needed (part 1). Keep the engine
  behind the boundary of part 2, so that a session can replace a process without touching the screens.
- **Phones and tablets.** Games reach them through the browser today. App packages have no date. "Share"
  will gain targets; build it as a list.
- **Real fonts and other scripts.** Text in a game is basic Latin in one pixel font today.

## How to stay current

Read the engine's plan at the start of each round of your own planning: [roadmap.md](../../roadmap.md),
and the engine's [open questions](../../open-questions.md). A piece of the engine's plan that is under way
is turning both into data under `docs/project/` for a program to read. When a piece lands, the installed
engine's `rwgpu help --json` shows it, and that, not this page, is what you build against.
