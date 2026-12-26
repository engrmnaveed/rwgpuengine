//! The command registry and argument parser.
//!
//! Commands are data: the same table drives parsing, `rwgpu help`,
//! `rwgpu help --json` and the generated CLI reference, so they cannot drift.

use std::collections::BTreeMap;

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::Diagnostic;
use rwgpuengine_core::json::Json;
use rwgpuengine_core::text::did_you_mean;

#[derive(Debug)]
pub struct Flag {
    pub name: &'static str,
    /// Value placeholder (`N`, `FILE`), or `None` for a switch.
    pub value: Option<&'static str>,
    pub doc: &'static str,
}

#[derive(Debug)]
pub struct Command {
    pub name: &'static str,
    pub summary: &'static str,
    /// Positional arguments: (name, doc). Names in brackets are optional.
    pub args: &'static [(&'static str, &'static str)],
    pub flags: &'static [Flag],
    pub details: &'static str,
    pub examples: &'static [&'static str],
}

const fn flag(name: &'static str, value: Option<&'static str>, doc: &'static str) -> Flag {
    Flag { name, value, doc }
}

const JSON: Flag = flag("--json", None, "Print one JSON object on stdout instead of text.");
const INPUT: Flag =
    flag("--input", Some("FILE"), "Drive the scene with a playtest's [[input]] (and use its scene and seed).");
const SEED: Flag = flag("--seed", Some("N"), "Override the random seed.");
const LOAD: Flag = flag(
    "--load",
    Some("FILE"),
    "Resume a .rwsave checkpoint in this project. It supplies scene, input and seed. Frame numbers remain absolute.",
);
const SAVE: Flag = flag("--save", Some("FILE"), "Write a portable .rwsave checkpoint after a successful run.");
const WATCH: Flag = flag(
    "--watch",
    Some("NAMES"),
    "Write every event of these, however many happen: entity names or #ID, event kinds (moved, blocked, trigger, hit), \
     or `all`; comma-separated. Past 256 events of one of those kinds in a step, the others are counted, not \
     written.",
);

const WEB_PLAYER: Flag = flag(
    "--web-player",
    Some("DIR"),
    "The WebGPU player's folder, as `cargo xtask web-player` writes it. Default: RWGPU_WEB_PLAYER, else `web-player` \
     next to rwgpu, else (from the source tree) target/web-player.",
);
const WASM: Flag = flag(
    "--wasm",
    Some("FILE"),
    "The CPU player's module, instead of the WebGPU player: rwgpuengine_web.wasm, or for an open world \
     rwgpuengine_web_open_world.wasm (the look built in). Default, when no WebGPU player is found: RWGPU_WEB_WASM, else \
     the project's template's next to rwgpu, else (from the source tree) where `cargo xtask web` writes it.",
);

/// How `serve` and `export web` find the web player: one lookup for both
/// (`web::find_player_for`). A macro, so both commands' details can hold it.
macro_rules! player_lookup {
    () => {
        "A flag or variable selects one player. In order of precedence these are --web-player, --wasm, \
RWGPU_WEB_PLAYER and RWGPU_WEB_WASM.

Without an override, a Rust game's own command asks Cargo for its current wasm32 release module on each invocation. \
An installed game without Cargo.toml uses its module beside the command. Plain rwgpu needs an explicit player for \
scenes with Rust systems (E0210).

For data projects, rwgpu looks for the WebGPU player in `web-player` next to rwgpu and then (from the source tree) \
in target/web-player. This player draws with WebGPU where available and falls back to the CPU reference renderer \
(ADR 0024). Next it looks for the template's CPU module in the same two places (rwgpuengine_web.wasm or, for an \
open world, rwgpuengine_web_open_world.wasm). E0008 if no player is found. `cargo xtask dist` puts both players \
next to the release rwgpu."
    };
}

/// `rwgpu export web`'s details: what the folder holds and what a host needs.
pub const EXPORT_DETAILS: &str = concat!(
    "Checks the project first: one that does not pass `rwgpu check` is not exported, \
and the diagnostics are the checker's. Then writes the player's files, the game's lists (project.json) and the \
game's files as one bundle (bundle.txt): the files `rwgpu serve` serves, written once. The WebGPU player is \
index.html, player.js, rwgpu_web.js and rwgpu_web_bg.wasm, copied as they are; the CPU player is index.html, \
player.js and player.wasm. The bundle holds rwgpu.toml, scenes/, prefabs/ and tests/ (and the main scene and \
playtests' scenes wherever they are); reference pictures, notes and other files stay behind, and --json lists them \
and why.

Every address in the folder is relative, so it works at the root of a site and under a path. Any static web host \
serves it; serving .wasm as application/wasm lets the browser compile the module while it downloads. It needs a web \
server: opened as a file, browsers refuse to load the module. WebGPU needs a secure context (https, or http on \
localhost); elsewhere the page draws with the CPU. `rwgpu serve --site DIR` serves the folder as a host would. The \
same project and player give the same bytes, with no time and no path of this machine in them.

--json says which player, and lists each file with its size, its hash (FNV-1a 64) and what it is, the bundled \
files and why, the files left out, and how to try the folder. E0005 if the folder is not empty (without --force), \
E0008 if no player is found, E0003 if --out is the project folder or holds it.

",
    player_lookup!()
);

const PATH_ARG: (&str, &str) = (
    "[PATH]",
    "Project folder, scene file or playtest file (default: current folder). The project is found by walking up to rwgpu.toml.",
);

/// `rwgpu play`'s details: also the native player's `--help`, which takes the
/// same arguments. The bindings are the player's (players/rwgpuengine_player,
/// `input.rs`); a test there keeps this text and its table equal.
pub const PLAY_DETAILS: &str = "Starts the native player, `rwgpu-player`, which `rwgpu` looks for next to itself and \
then on PATH: rwgpu itself never needs a GPU. The player steps the simulation at the project's tick rate whatever \
the display does, draws with the GPU only when the picture changed, and scales the frame to the window with bars \
around it. When the window closes it prints the frame and the state hash: with --input they match `rwgpu run` \
for the same file.

Keys and taps, as in the web player: arrows or W A S D move, Enter or Space confirm, Escape cancel. A click is a \
tap; a drag of 12 frame pixels or more is a swipe along the iso axes (up-right is up), or, in a game with no mover, \
a pan that keeps the ground under the pointer. In city-builder, a drag sends both endpoints as taps.

Camera: Q and E turn a quarter turn; right-drag turns freely; middle-drag or Shift + right-drag pans; the wheel, \
a pinch, - and = zoom; V switches between iso and perspective; Home goes back to the scene's camera. However it \
moves, the camera's center stays over the ground. In the web player, buttons under the frame do the same: turn \
left, turn right, View and Home (`rwgpu help serve`), so a game needs no camera buttons of its own.

Touch, where the screen has it: one finger taps, and drags as the mouse does (a pan in a game with no mover, else a \
swipe). With two fingers the ground stays under them: moved together they pan, apart or together they zoom, and a \
twist of 20 degrees or more turns the view, which settles on a quarter turn, the next one the way it was twisted, \
when they let go. A tap of two fingers switches between iso and perspective; a tap of three fingers goes back to the \
scene's camera.

In the native window F5 saves to the --save file (default out/checkpoint.rwsave in the project). F9 loads \
that file. F7 undoes the last construction and F8 redoes it. With --load, headless play defaults to the saved \
frame and the window continues playing. Use --frames for an absolute stopping frame.

E0006 when the player is not installed: build it from a clone of the repository with \
`cargo install --locked --path players/rwgpuengine_player`.";

/// What `rwgpu help serve` says about the two web players.
pub const SERVE_DETAILS: &str = concat!(
    "Opens nothing by itself; visit the printed URL, and its first line says which player \
it serves and from where. rwgpu itself never needs a GPU: it only serves files. The project's data files are read again \
on every request, and the page reloads when they change. After a Rust edit, restart the game's serve command \
and refresh the page. URL parameters: scene=PATH, input=PATH, frames=N (run N \
frames immediately, then pause), renderer=cpu (draw with the CPU reference renderer). The page shows the frame \
number and state hash, which match `rwgpu run` for the same input.

The WebGPU player has the bindings of `rwgpu play` (see `rwgpu help play`): keys, taps, swipes and the camera, every \
camera move by touch alone, and buttons under the frame that turn the view, switch it and go back to the scene's \
camera. The CPU player has keys, taps and swipes. With city-builder, a drag sends the two endpoints as taps. \
Pan with two fingers or the middle mouse button on the WebGPU player.

--site DIR serves a folder as it is, as a static web host would: one made by `rwgpu export web`.

",
    player_lookup!()
);

pub static COMMANDS: &[Command] = &[
    Command {
        name: "new",
        summary: "Create a project from the starter template",
        args: &[("PATH", "Folder to create (must not exist or be empty).")],
        flags: &[
            flag("--name", Some("NAME"), "Project name (default: the folder name)."),
            flag(
                "--template",
                Some("NAME"),
                "The template to start from (`rwgpu templates` lists them; E0009 for another name). Default: \
                 grid-builder.",
            ),
            flag(
                "--code",
                None,
                "Also make the folder the game's Rust crate: Cargo.toml, clippy.toml (the determinism lints), \
                 rust-toolchain.toml (the engine's Rust, with wasm32), src/lib.rs (a system) and src/main.rs (the \
                 game's own command).",
            ),
            flag(
                "--engine",
                Some("DIR"),
                "With --code: the engine's source (a clone of the repository) for the crate's dependency. \
                 Default: the matching release tag on GitHub.",
            ),
            JSON,
        ],
        details: "Writes the template's starter project, rwgpu.toml, a starter scene, prefabs and a playtest, and an \
                  AGENTS.md generated for this rwgpu version, then checks the result. With no --template it is the \
                  grid builder's (`grid-builder`). With --code the project is also a Rust crate for game code \
                  (AGENTS.md, \"Game code in Rust\"): run it with `cargo run -- test .`.",
        examples: &[
            "rwgpu new my-game",
            "rwgpu new games/maze --name \"Maze\"",
            "rwgpu new town --template grid-builder",
            "rwgpu new city --template city-builder --code --engine ../rwgpuengine",
            "rwgpu new traffic --code --engine ../rwgpuengine",
        ],
    },
    Command {
        name: "templates",
        summary: "List the templates `rwgpu new` can start a project from",
        args: &[],
        flags: &[JSON],
        details: "A template is the engine set up for one kind of game: a starter project, the parts of the engine \
                  that kind of game uses, its budgets and a reference game that proves it (ADR 0033). Each is a \
                  folder of the engine's repository, templates/NAME, held inside rwgpu. Lists each one's name, kind \
                  of game, parts, reference game, its table in the engine's budgets.toml and the files `rwgpu new \
                  --template NAME` writes.",
        examples: &["rwgpu templates", "rwgpu templates --json"],
    },
    Command {
        name: "check",
        summary: "Validate every project file without running anything",
        args: &[PATH_ARG],
        flags: &[JSON],
        details: "Parses rwgpu.toml, every scene, prefab and playtest; checks types, unknown keys, references \
                  between files and static problems (overlapping solids, signals that can never fire). Exit code 1 \
                  if there are errors; warnings do not fail.",
        examples: &["rwgpu check", "rwgpu check my-game --json"],
    },
    Command {
        name: "run",
        summary: "Run a scene headless for N frames",
        args: &[PATH_ARG],
        flags: &[
            flag(
                "--frames",
                Some("N"),
                "Stop at this frame. Defaults to the saved frame with --load, else the playtest length or 300.",
            ),
            INPUT,
            SEED,
            LOAD,
            SAVE,
            flag("--undo", None, "Undo the last successful construction in --load before continuing."),
            flag("--redo", None, "Restore the last undone construction in --load before continuing."),
            flag("--events", None, "Include the event log."),
            WATCH,
            flag("--hash-every", Some("N"), "Record the state hash every N frames (to find where two runs diverge)."),
            flag(
                "--track",
                Some("NAME"),
                "Print the cells an entity occupies, with frame ranges (timing puzzles, patrols).",
            ),
            JSON,
        ],
        details: "Deterministic: the same files, input and seed always give the same state hash, on every \
                  platform. No window and no GPU are used. In a step with more than 256 `moved`, `blocked`, \
                  `trigger`, `custom` or `hit` events (a large world), the first 256 of each kind are written, the others \
                  counted, and an `omitted` event says how many; `--watch NAME` writes all of an entity's. A step \
                  that reaches a limit on work (`rwgpu explain limits`) is reported with the limit's code.",
        examples: &[
            "rwgpu run --frames 300",
            "rwgpu run --input tests/walkthrough.toml --frames 60 --save out/start.rwsave",
            "rwgpu run --load out/start.rwsave --frames 300",
            "rwgpu run tests/walkthrough.toml --events",
            "rwgpu run --frames 38 --watch walker_17 --events",
            "rwgpu run --frames 120 --track guard",
            "rwgpu run scenes/garden.toml --input tests/walkthrough.toml --json",
        ],
    },
    Command {
        name: "shot",
        summary: "Render a frame to PNG, with a text report of what is drawn where",
        args: &[PATH_ARG],
        flags: &[
            LOAD,
            flag(
                "--frame",
                Some("N"),
                "Frame to render. Defaults to the saved frame with --load, else the playtest length or 0.",
            ),
            INPUT,
            SEED,
            flag("--out", Some("FILE"), "PNG path. Default: out/<scene>_f<frame>.png in the project."),
            flag(
                "--compare",
                Some("FILE"),
                "Compare with a reference PNG; exit 1 if it differs (writes <out>.diff.png).",
            ),
            flag("--max-diff", Some("N"), "With --compare: pixels allowed to differ (default 0)."),
            flag("--report", None, "Print the frame report (always included with --json)."),
            flag(
                "--pose",
                Some("PART=DEG,..."),
                "Turn the named `[[part]]`s of every model that has them, each by its degrees about its pivot \
                 (E0212 for a part no model has). The world does not change.",
            ),
            JSON,
        ],
        details: "The picture is drawn by a deterministic CPU renderer, in 3D, from the camera as it is at \
                  that frame: identical pixels on every machine. The frame report lists each entity's screen \
                  rectangle, visible pixels and what covers it, and flags off-screen (W0301), hidden (W0302) \
                  and clipped (W0303) entities. `--pose` shows a model's parts turned, as a walk or a wave \
                  would turn them: an agent sees a limb swung without running anything.",
        examples: &[
            "rwgpu shot",
            "rwgpu shot --input tests/walkthrough.toml --report",
            "rwgpu shot --frame 120 --out a.png --json",
            "rwgpu shot --pose thigh_l=30,thigh_r=-30,arm_l=-20",
        ],
    },
    Command {
        name: "inspect",
        summary: "Dump the world state at a frame as JSON (or a table)",
        args: &[PATH_ARG],
        flags: &[
            LOAD,
            flag(
                "--frame",
                Some("N"),
                "Frame to inspect. Defaults to the saved frame with --load, else the playtest length or 0.",
            ),
            INPUT,
            SEED,
            flag(
                "--entity",
                Some("NAME"),
                "Only this entity, by name or `#ID` (a spawned copy has no name), and, with --events, its events \
                 (every one of them written for a name, or an id there at the start).",
            ),
            flag("--component", Some("NAME"), "Only entities with this component (sprite, trigger, ...)."),
            flag("--events", None, "Include the event log: what happened and what was refused, and why."),
            flag(
                "--sounds",
                None,
                "Include the sound list at this frame: active loops, one-shots and music (ADR 0043).",
            ),
            flag(
                "--district",
                None,
                "List the `[district]` layout in full: street names (with axis and coordinate), lots (door, zone, \
                 facing), posts, lanes and crossings. Prints only the district (add --entity for the entity table).",
            ),
            flag(
                "--network",
                None,
                "Print the city road graph derived from `road` prefabs (ADR 0046): nodes (crossings, bends, dead \
                 ends, signals), edges (endpoints, cells, speed), directed lanes (stable cell+direction keys), and \
                 connected components, land use and population. Prints only the network (add --entity for the entity table).",
            ),
            flag(
                "--route",
                Some("X1,Y1:X2,Y2"),
                "Find the fastest A* route between two grid cells on the city road graph (ADR 0047; also accepts \
                 `X1,Y1->X2,Y2`). Prints only the route: cost, distance, travel time, expanded nodes and each lane \
                 leg (add --entity for the entity table).",
            ),
            flag("--since", Some("N"), "With --events: only events from frame N on."),
            WATCH,
            flag(
                "--place",
                Some("PREFAB[@X,Y[,TURN]]"),
                "Can I build here? With a cell: whether a `spawn` of PREFAB fits there at this frame, and why not. \
                 Without: every cell where it fits. TURN (0, 90, 180, 270; also `PREFAB@90`) asks about a copy \
                 turned that far. Prints only that answer (add --entity for the table).",
            ),
            JSON,
        ],
        details: "Answers what exists, where it is, and why something happened. The text table is a summary \
                  (cell, components, solid, cooldown, patrol target, screen rectangle, tap point); --json has every \
                  component and all runtime state, plus `ground` (size, and the map and terrain legend for terrain \
                  maps) and `district` (streets, bent roads, lots with doors and zones, posts, lanes and crossings, \
                  when the scene has `[district]`). `tap` is a pixel where a tap is guaranteed to hit the entity. \
                  `--place` applies the same rules as the `spawn` action (inside the ground, buildable terrain, \
                  nothing enabled standing there).",
        examples: &[
            "rwgpu inspect --json",
            "rwgpu inspect --district",
            "rwgpu inspect --network",
            "rwgpu inspect --route 1,3:5,3",
            "rwgpu inspect --input tests/walkthrough.toml --frame 60 --entity player --events",
            "rwgpu inspect --input tests/build.toml --frame 120 --place house@3,2",
            "rwgpu inspect --place workshop@3,2,90",
        ],
    },
    Command {
        name: "test",
        summary: "Run playtests: scripted input, expectations and reference screenshots",
        args: &[("[PATH]", "Project folder or a single playtest file (default: current folder).")],
        flags: &[
            flag("--filter", Some("TEXT"), "Only playtests whose name contains TEXT."),
            flag("--coverage", None, "Report which [[connect]] rules fired, were only skipped, or were never reached."),
            flag("--update-refs", None, "Write reference images from the current output instead of comparing."),
            flag(
                "--native",
                None,
                "Run native playtests only, without comparing final states against the game's web module.",
            ),
            JSON,
        ],
        details: "Runs every tests/*.toml. Failed expectations are E0401 with the entity's recent events; image \
                  mismatches are E0402 and write the actual and diff images under out/tests/. For a game with Rust \
                  code, every playtest is also run in its wasm32 web module to verify matching state hashes unless \
                  `--native` is passed. With `--coverage`, each connection counts once per signal that reaches it. \
                  A false `when` counts as skipped. Attempting the first action counts as fired, even on refusal. \
                  The whole suite includes scenes without tests. A playtest file or `--filter` limits the report to \
                  the selected playtests and their scenes. Missed rules do not fail a test.",
        examples: &[
            "rwgpu test",
            "rwgpu test --filter walk --json",
            "rwgpu test --coverage --json",
            "rwgpu test --update-refs",
            "rwgpu test --native --json",
        ],
    },
    Command {
        name: "explain",
        summary: "Explain a diagnostic code, a guide topic, a file format/component, or a command",
        args: &[(
            "[TOPIC]",
            "A guide (limits, events, runtime, formats, codes), a code (E0103), a component or format (sprite, \
             entity, lot, connect, playtest) or a command. Omit to list topics.",
        )],
        flags: &[JSON],
        details: "Like `rustc --explain`, for rwgpu's guides, diagnostic codes and file formats.",
        examples: &[
            "rwgpu explain",
            "rwgpu explain runtime",
            "rwgpu explain lot",
            "rwgpu explain E0201",
            "rwgpu explain trigger --json",
        ],
    },
    Command {
        name: "schema",
        summary: "Print the JSON Schema of a file format",
        args: &[("[KIND]", "project, scene, prefab or playtest. Omit to list them.")],
        flags: &[flag("--out", Some("DIR"), "Write all schemas into DIR as <kind>.schema.json."), JSON],
        details: "Editors (e.g. VS Code + Even Better TOML) can use these for completion and inline errors.",
        examples: &["rwgpu schema scene", "rwgpu schema --out .rwgpu/schema"],
    },
    Command {
        name: "docs",
        summary: "Print the reference docs for this exact rwgpu version",
        args: &[],
        flags: &[
            flag("--agents", None, "Print the AGENTS.md that `rwgpu new` writes into projects."),
            flag("--out", Some("DIR"), "Write cli.md, formats.md, errors.md and schemas/ into DIR."),
            JSON,
        ],
        details: "Docs are generated from the same registries the engine uses, so they always match the \
                  installed version.",
        examples: &["rwgpu docs", "rwgpu docs --agents > AGENTS.md"],
    },
    Command {
        name: "serve",
        summary: "Serve the web player for a project (reloads when files change)",
        args: &[PATH_ARG],
        flags: &[
            flag("--port", Some("N"), "Port on 127.0.0.1 (default 4410; 0 picks a free one and prints it)."),
            WEB_PLAYER,
            WASM,
            flag(
                "--site",
                Some("DIR"),
                "Serve a folder as it is, as a static web host would (a folder made by `rwgpu export web`), instead \
                 of a project.",
            ),
        ],
        details: SERVE_DETAILS,
        examples: &[
            "rwgpu serve examples/tiny_town",
            "rwgpu serve --port 8080",
            "rwgpu serve examples/iso_garden --wasm target/wasm32-unknown-unknown/web/rwgpuengine_web.wasm",
            "rwgpu serve --site out/web",
        ],
    },
    Command {
        name: "export",
        summary: "Write a project as a folder that any static web host can serve",
        args: &[
            ("TARGET", "What to make. `web` is the one target: a folder with the page, the web player and the game."),
            ("[PATH]", "Project folder, or a file in it (default: current folder)."),
        ],
        flags: &[
            flag("--out", Some("DIR"), "The folder to write (needed). It must be new or empty, unless --force."),
            flag(
                "--force",
                None,
                "Write into a folder that is not empty: the export's own files are replaced, nothing else is changed \
                 or deleted (W0001 names what else is there).",
            ),
            WEB_PLAYER,
            WASM,
            JSON,
        ],
        details: EXPORT_DETAILS,
        examples: &[
            "rwgpu export web --out out/web",
            "rwgpu export web examples/tiny_town --out site/town --json",
            "rwgpu export web --out out/web --force",
        ],
    },
    Command {
        name: "play",
        summary: "Play a project in a window, drawn with the GPU (needs the native player)",
        args: &[PATH_ARG],
        flags: &[
            INPUT,
            SEED,
            LOAD,
            SAVE,
            flag(
                "--autosave",
                Some("FILE"),
                "Interactive only. Save every 20 seconds of game time and on clean exit. Use a separate file. To reuse one, start with --load FILE.",
            ),
            flag(
                "--frames",
                Some("N"),
                "Close after N frames and print the result. Default: the playtest's frames with --input, else play \
                 until the window is closed.",
            ),
            flag(
                "--headless",
                None,
                "No window: take the steps as fast as they go and draw each changed frame off screen. Needs --frames \
                 or --input or --load.",
            ),
            flag(
                "--screenshot",
                Some("FILE"),
                "At the end, save what the window shows as a PNG (with --headless, the frame itself).",
            ),
            JSON,
        ],
        details: PLAY_DETAILS,
        examples: &[
            "rwgpu play examples/tiny_town",
            "rwgpu play examples/tiny_town --autosave out/town.rwsave",
            "rwgpu play examples/tiny_town --input tests/turn_and_build.toml --screenshot out/turned.png",
            "rwgpu play tests/build_town.toml --headless --json",
        ],
    },
    Command {
        name: "help",
        summary: "Show help for rwgpu or a command",
        args: &[("[COMMAND]", "Command to describe.")],
        flags: &[JSON],
        details: "`rwgpu help --json` lists every command, argument and flag as data.",
        examples: &["rwgpu help", "rwgpu help shot", "rwgpu help --json"],
    },
    Command {
        name: "version",
        summary: "Print the rwgpu version (and with --json, everything an app needs to know)",
        args: &[],
        flags: &[JSON],
        details: "`rwgpu version --json` reports `version`, `major`/`minor`/`patch`, `tag`, `repository`, \
                  `platform`/`os`/`arch`, `json_format`, `release_notes_format`, `templates`, installed `players` \
                  (`native`, `webgpu`, `cpu_web`, `cpu_web_open_world`), and `diagnostic_codes`.",
        examples: &["rwgpu version", "rwgpu version --json"],
    },
];

pub fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

/// Parsed command line.
#[derive(Debug)]
pub struct Parsed {
    pub cmd: &'static Command,
    pub positionals: Vec<String>,
    flags: BTreeMap<&'static str, Option<String>>,
}

impl Parsed {
    pub fn has(&self, name: &str) -> bool {
        self.flags.contains_key(name)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.flags.get(name).and_then(|v| v.as_deref())
    }

    pub fn json(&self) -> bool {
        self.has("--json")
    }

    pub fn help(&self) -> bool {
        self.has("--help")
    }

    pub fn positional(&self, i: usize) -> Option<&str> {
        self.positionals.get(i).map(String::as_str)
    }

    /// A non-negative integer flag value, or an E0003 diagnostic.
    pub fn number(&self, name: &str) -> Result<Option<u64>, Diagnostic> {
        match self.value(name) {
            None => Ok(None),
            Some(v) => v.parse::<u64>().map(Some).map_err(|_| {
                bad_arg(
                    format!("`{name}` needs a non-negative whole number, got `{v}`"),
                    Some(format!("for example `{name} 300`")),
                )
            }),
        }
    }
}

pub fn bad_arg(message: String, hint: Option<String>) -> Diagnostic {
    Diagnostic::new(&codes::BAD_ARGUMENT, message).maybe_hint(hint)
}

/// Parse `args` (without the program name).
pub fn parse(args: &[String]) -> Result<Parsed, Diagnostic> {
    let Some(first) = args.first() else {
        return Ok(Parsed { cmd: find("help").expect("help"), positionals: vec![], flags: BTreeMap::new() });
    };
    let (cmd, rest): (&'static Command, &[String]) = match first.as_str() {
        "-h" | "--help" => (find("help").expect("help"), &args[1..]),
        "-V" | "--version" => (find("version").expect("version"), &args[1..]),
        name => match find(name) {
            Some(c) => (c, &args[1..]),
            None => {
                let hint = did_you_mean(name, COMMANDS.iter().map(|c| c.name))
                    .unwrap_or_else(|| "run `rwgpu help` for the list of commands".into());
                return Err(bad_arg(format!("unknown command `{name}`"), Some(hint)));
            }
        },
    };
    let mut positionals = Vec::new();
    let mut flags = BTreeMap::new();
    let mut i = 0;
    while i < rest.len() {
        let arg = &rest[i];
        i += 1;
        if arg == "--help" || arg == "-h" {
            flags.insert("--help", None);
            continue;
        }
        // A short flag (`-o`) is a mistake, not a path: rwgpu has long flags only.
        if arg.len() >= 2 && arg.starts_with('-') && arg.as_bytes()[1].is_ascii_alphabetic() {
            let long: Vec<&str> =
                cmd.flags.iter().map(|f| f.name).filter(|n| n.as_bytes().get(2) == Some(&arg.as_bytes()[1])).collect();
            let hint = match long.as_slice() {
                [one] => format!("rwgpu has long flags only: did you mean `{one}`?"),
                [] => format!("rwgpu has long flags only: run `rwgpu help {}` for its flags", cmd.name),
                many => format!("rwgpu has long flags only: one of `{}`", many.join("`, `")),
            };
            return Err(bad_arg(format!("`rwgpu {}` has no flag `{arg}`", cmd.name), Some(hint)));
        }
        if !arg.starts_with("--") || arg == "--" {
            positionals.push(arg.clone());
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (arg.as_str(), None),
        };
        let Some(spec) = cmd.flags.iter().find(|f| f.name == name) else {
            let hint = did_you_mean(name, cmd.flags.iter().map(|f| f.name))
                .unwrap_or_else(|| format!("run `rwgpu help {}` for its flags", cmd.name));
            return Err(bad_arg(format!("`rwgpu {}` has no flag `{name}`", cmd.name), Some(hint)));
        };
        let value = match (spec.value, inline) {
            (None, None) => None,
            (None, Some(_)) => {
                return Err(bad_arg(format!("`{name}` does not take a value"), None));
            }
            (Some(_), Some(v)) => Some(v),
            (Some(placeholder), None) => match rest.get(i) {
                Some(v) if !v.starts_with("--") => {
                    i += 1;
                    Some(v.clone())
                }
                _ => {
                    return Err(bad_arg(format!("`{name}` needs a value ({placeholder})"), None));
                }
            },
        };
        flags.insert(spec.name, value);
    }
    let max_pos = cmd.args.len();
    if positionals.len() > max_pos {
        return Err(bad_arg(
            format!(
                "`rwgpu {}` takes at most {max_pos} argument(s), got {}: {}",
                cmd.name,
                positionals.len(),
                positionals.join(" ")
            ),
            Some(format!("run `rwgpu help {}`", cmd.name)),
        ));
    }
    Ok(Parsed { cmd, positionals, flags })
}

// ---------------------------------------------------------------------------
// Help

pub fn usage_line(c: &Command) -> String {
    let mut s = format!("rwgpu {}", c.name);
    for (a, _) in c.args {
        s.push(' ');
        s.push_str(a);
    }
    if !c.flags.is_empty() {
        s.push_str(" [FLAGS]");
    }
    s
}

pub fn overview_text() -> String {
    let mut out = format!(
        "rwgpu {} — an agent-native game engine: a 3D world of simple shapes on a grid. Text files in, JSON out.\n\nUsage: rwgpu <COMMAND> [ARGS] [FLAGS]\n\nCommands:\n",
        rwgpuengine_core::ENGINE_VERSION
    );
    for c in COMMANDS {
        out.push_str(&format!("  {:<9} {}\n", c.name, c.summary));
    }
    out.push_str(
        "\nEvery command accepts --json. Exit codes: 0 ok, 1 errors or failed checks, 2 bad command line.\n\
         Start here: `rwgpu new my-game`, then read my-game/AGENTS.md. Details: `rwgpu help <command>`.\n",
    );
    out
}

pub fn command_text(c: &Command) -> String {
    let mut out = format!("rwgpu {} — {}\n\nUsage: {}\n", c.name, c.summary, usage_line(c));
    if !c.args.is_empty() {
        out.push_str("\nArguments:\n");
        for (a, d) in c.args {
            out.push_str(&format!("  {a:<12} {d}\n"));
        }
    }
    if !c.flags.is_empty() {
        out.push_str("\nFlags:\n");
        for f in c.flags {
            let left = match f.value {
                Some(v) => format!("{} {v}", f.name),
                None => f.name.to_string(),
            };
            out.push_str(&format!("  {left:<18} {}\n", f.doc));
        }
    }
    if !c.details.is_empty() {
        out.push_str(&format!("\n{}\n", c.details));
    }
    if !c.examples.is_empty() {
        out.push_str("\nExamples:\n");
        for e in c.examples {
            out.push_str(&format!("  {e}\n"));
        }
    }
    out
}

pub fn command_json(c: &Command) -> Json {
    Json::object()
        .with("name", c.name)
        .with("summary", c.summary)
        .with("usage", usage_line(c))
        .with("args", c.args.iter().map(|(a, d)| Json::object().with("name", *a).with("doc", *d)).collect::<Vec<_>>())
        .with(
            "flags",
            c.flags
                .iter()
                .map(|f| Json::object().with("name", f.name).with("value", f.value).with("doc", f.doc))
                .collect::<Vec<_>>(),
        )
        .with("details", c.details)
        .with("examples", c.examples.iter().map(|e| Json::from(*e)).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn parses_flags_in_both_forms() {
        let p = parse(&args("run scenes/a.toml --frames 30 --seed=4 --events --json")).unwrap();
        assert_eq!(p.cmd.name, "run");
        assert_eq!(p.positional(0), Some("scenes/a.toml"));
        assert_eq!(p.number("--frames").unwrap(), Some(30));
        assert_eq!(p.number("--seed").unwrap(), Some(4));
        assert!(p.has("--events") && p.json());
    }

    #[test]
    fn errors_suggest_fixes() {
        let e = parse(&args("rnu")).unwrap_err();
        assert_eq!(e.hint.as_deref(), Some("did you mean `run`?"));
        let e = parse(&args("shot --frmae 3")).unwrap_err();
        assert_eq!(e.hint.as_deref(), Some("did you mean `--frame`?"));
        let e = parse(&args("run --frames")).unwrap_err();
        assert!(e.message.contains("needs a value"));
        let e = parse(&args("run --frames x")).unwrap().number("--frames").unwrap_err();
        assert_eq!(e.code, "E0003");
        // Short flags are not paths: name the long one.
        let e = parse(&args("shot -o out/x.png")).unwrap_err();
        assert_eq!(e.message, "`rwgpu shot` has no flag `-o`");
        assert_eq!(e.hint.as_deref(), Some("rwgpu has long flags only: did you mean `--out`?"));
        // `-h` still means help; a value like -1 after a flag is still a value.
        assert!(parse(&args("shot -h")).is_ok());
    }

    #[test]
    fn every_command_has_examples_that_parse() {
        for c in COMMANDS {
            for ex in c.examples {
                let words: Vec<String> = ex
                    .split_whitespace()
                    .skip(1)
                    .filter(|w| *w != ">" && !w.ends_with(".md"))
                    .map(|w| w.trim_matches('"').to_string())
                    .collect();
                assert!(parse(&words).is_ok(), "example does not parse: {ex}");
            }
        }
    }
}
