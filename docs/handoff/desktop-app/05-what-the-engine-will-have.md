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
| Templates, one per kind of game | Built for the grid builder; more decided | E2, E8 | a gallery by kind; a project knows its template |
| Budgets that belong to a template | Built | E2 | a budget view per project |
| Versions and releases of the engine | Planned | E3 | an engine manager; update prompts |
| An intake for reports, with states | Planned | E4 | the state of each report, in the Engine screen |
| Aids for playtests | Planned | E1 | recording a playtest; which rules are proven |
| Game code in Rust | Built | E6 | a build step; code in Changes; build problems |
| Full 3D: an open world with good-looking graphics | Decided and approved; building starts with E6 | E6, E7 | files of models and sounds; a map; a look view |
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
| Open world in full 3D | Decided as a kind; its proposal approved on 2026-12-06. Building starts with E6. |

**Built (piece E2, [ADR 0033](../../decisions/0033-templates-and-their-budgets.md)).** A template is a
folder of the engine's repository, `templates/NAME/`, with one file and its starter project; `rwgpu`
holds them all.

```text
rwgpu templates --json          lists the templates this engine has
rwgpu new PATH --template NAME  starts a project from one (with no --template, the default)
```

What `rwgpu templates --json` says today, shortened:

```json
{
  "command": "templates",
  "default": "grid-builder",
  "templates": [
    {
      "name": "grid-builder",
      "kind": "A builder on a grid",
      "about": "A 3D world of simple shapes on a grid of cells, ...",
      "parts": ["grid", "shapes", "reference-renderer", "gpu-renderer", "native-player", "web-player", "cpu-web-player", "game-code"],
      "budgets": "grid-builder",
      "reference_game": "examples/river_town",
      "default": true,
      "files": ["rwgpu.toml", "scenes/main.toml", "prefabs/player.toml", "...", "AGENTS.md"]
    }
  ]
}
```

The open-world template comes with piece E7; its budgets are decided (Q30).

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

**Built on 2026-12-06 (piece E6, [ADR 0034](../../decisions/0034-game-code-in-rust.md)).** A game's rules are
tables in text files; rules that tables cannot express are Rust code inside the project: systems at named
places of the step, in a crate that depends on the engine's crate `rwgpuengine`. `rwgpu new PATH --code`
starts such a project; its own command (`cargo run -- test .` in its folder) plays every playtest natively
and again in wasm32 and compares the states. A scene names the systems it runs, and `rwgpu` itself refuses
such a scene (E0210) and says which command to use. This changes how a project feels more than any other
item on this page:

- A project gains source code, and with it a **build**: about 71 s the first time, then about a second
  from an edit to its playtests passing, where a data change shows at once.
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
graphics, through a template with budgets of its own. **A study has measured it** (piece E5): its
[proposal](../../proposals/open-world.md) was approved by the owner on 2026-12-06, point by point, and
nothing of it is built yet. The same day the owner said that the reference game **needs more realism** than the
study's pictures, which were models written as text with textures made by rule. A second study (piece
E9, its [report](../../proposals/open-world/realism.md)) then drew the same street at four levels of
realism; the owner asked to go beyond its highest level, and a third study (piece E10, its
[report](../../proposals/open-world/realism-beyond-3.md)) built a level 4 in parts: buildings that are
not boxes, leaves, people on skeletons who walk, reflections on a wet night. The owner chose six of its
parts for the reference game: buildings that are not boxes, detail by distance, people who walk,
reflections and a wet night, light, and smaller targets; leaves wait until they cost less. None of it
needs a file, so the reference game has none. Still leave room for models and textures as files in a
project, each with its source and its licence, for other games; and for a night after rain as a time
of day.

What the proposal holds, and what each would mean for the studio. All of it is approved; none of it is built yet:

| the proposal | if it is built, a project gains | the studio would want |
|---|---|---|
| Places off the grid: `at` in metres and a `heading` in degrees, beside cells (built, E7.1) | things that stand anywhere and face any way | an inspector that does not assume cells |
| Models and textures as files, named in a list with address, hash and licence, fetched into a folder git ignores | files that are not text, perhaps large | a browser of these files with previews, sizes, licences and whether each is fetched |
| The look: textures, a sun with shadows, a sky, lamps at night, fog | a time of day; a picture that costs more to draw | a control for the time of day; the frame time against its budget |
| Two pictures of one frame: the CPU reference's, exact on every machine, and the GPU's, held to it within a tolerance | two pictures to compare | a switch between them; picture differences that understand a tolerance |
| Physics on the ground plane: a car that drives and collides, a person stopped by walls (built, E7.4) | bodies | a view that draws them over the game |
| People in parts that swing as they walk | figures that move | a preview of a figure moving |
| A sound list beside the list of things to draw | what sounds now, with loudness and pitch | that list in the World screen; playback in the live view |
| A district from a plan of text, loaded in parts as the player moves | a city too large for one screen | a map to move about on; progress while loading |
| Traffic and people on the roads | many moving things | counts and overlays in the inspector |
| Game code that rebuilds in 0.13 to 0.29 s after an edit (measured) | a short build | the "building" state, shown briefly |

Its reference game is drafted as [Lantern Quarter](../../games/lantern-quarter.md), a courier's night shift
in one district. The draft says "all art is text", which the owner's choice of look keeps.

**The studio leaves room for:** three areas that a grid builder's project leaves empty: **Files** (models,
textures, sounds, with their licences), **Map** (a large world from above), and **Look** (the two
pictures, the time of day, the frame time). And one assumption to avoid everywhere: that a position is a
cell.

This section changes as the pieces E6 and E7.1 to E7.9 are built.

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
