//! The schema registry: one description of every file format, used for
//! validation (`rwgpu check`), defaults (decoding), JSON Schema output
//! (`rwgpu schema`) and reference docs (`rwgpu docs`, `rwgpu explain`).
//!
//! Adding a key to a format means adding one [`Field`] here and reading it in
//! `defs.rs`; validation, docs and schemas follow automatically.

use rwgpuengine_core::cli_text;
use rwgpuengine_core::codes;
use rwgpuengine_core::color::Rgba;
use rwgpuengine_core::diag::{Diagnostic, SourceFile, Span};
use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits;
use rwgpuengine_core::text::did_you_mean;

use crate::node::{Node, NodeKind, Table, parse_toml};

/// The type of a value in a rwgpu text file.
#[derive(Debug)]
pub enum Ty {
    Bool,
    Int {
        min: i64,
        max: i64,
    },
    Num {
        min: f64,
        max: f64,
    },
    Str,
    /// Letters, digits, `_`, `-` and `/` (prefab subfolders).
    Name,
    /// Project-relative file path with `/` separators.
    Path,
    /// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
    Color,
    Enum(&'static [&'static str]),
    /// `[x, y]` numbers.
    Vec2,
    /// `[x, y]` or `[x, y, z]` numbers.
    Pos,
    /// `[x, y, z]` numbers, each above 0 and at most `max`.
    Size3 {
        max: f64,
    },
    /// A quarter turn in degrees: 0, 90, 180 or 270.
    Turn,
    /// A quarter turn, or a table that says where to read one.
    TurnOr(&'static Spec),
    /// `[x, y]` integers.
    Cell,
    /// Non-empty array of cells.
    Cells,
    /// Table of scalar values (free-form game data).
    Props,
    /// A boolean, number or string (a prop value).
    Scalar,
    /// List of warning codes, e.g. `["W0201"]`.
    Codes,
    /// Non-empty list of strings (map rows).
    Strs,
    /// Non-empty list of names, with a limit on how many (E0209 beyond it).
    Names(&'static limits::Limit),
    /// Non-empty list of words, each one of these and none twice.
    Words(&'static [&'static str]),
    /// Table of prop name -> prefab name (`counts`).
    Counts,
    Table(&'static Spec),
    /// Array of tables (`[[name]]` sections).
    Tables(&'static Spec),
    /// Array of tables with a limit on how many (E0209 beyond it).
    TablesUpTo(&'static Spec, &'static limits::Limit),
    /// One table, or an array of them with a limit on how many.
    OneOrUpTo(&'static Spec, &'static limits::Limit),
    /// Inline list of tables: `[{ ... }, { ... }]`.
    List(&'static Spec),
    /// Corners `[a, b]`: three or more, at most the limit's (E0209 beyond it).
    Points(&'static limits::Limit),
    /// A loft's sections: two or more `[x, [y, z], [y, z], ...]`, each with as
    /// many corners (three or more); sections and corners up to the limit.
    Sections(&'static limits::Limit),
    /// Palettes: lists of colors, as many in each; lists and colors up to the limit.
    Palettes(&'static limits::Limit),
}

/// One key of a table.
#[derive(Debug)]
pub struct Field {
    pub name: &'static str,
    pub ty: Ty,
    pub required: bool,
    /// Default as a TOML literal (`1.0`, `"#ffffff"`, `[0, 0]`). `None` when
    /// there is no default or it is computed (the doc then says how).
    pub default: Option<&'static str>,
    pub doc: &'static str,
}

/// A table format: a file root, a section, or a component.
#[derive(Debug)]
pub struct Spec {
    /// Stable identifier used by `rwgpu explain` and schema file names.
    pub id: &'static str,
    /// How the table appears in messages: `entity`, `[ground]`, `sprite`.
    pub title: &'static str,
    pub doc: &'static str,
    pub fields: &'static [Field],
}

impl Spec {
    pub fn field(&self, name: &str) -> Option<&'static Field> {
        self.fields.iter().find(|f| f.name == name)
    }
}

/// An optional key. Its doc is printed only by the `rwgpu` command (the
/// reference, `rwgpu explain`, the JSON schemas): empty in a wasm build.
const fn opt(name: &'static str, ty: Ty, default: Option<&'static str>, doc: &'static str) -> Field {
    Field { name, ty, required: false, default, doc: cli_text(doc) }
}

/// A required key. Its doc stays in every build: the hint of a missing key
/// says it.
const fn req(name: &'static str, ty: Ty, doc: &'static str) -> Field {
    Field { name, ty, required: true, default: None, doc }
}

const U16: Ty = Ty::Int { min: 1, max: 4096 };
const FRAMES: Ty = Ty::Int { min: 1, max: 1_000_000 };
const FRAME: Ty = Ty::Int { min: 0, max: 1_000_000 };
const SEED: Ty = Ty::Int { min: 0, max: i64::MAX };
const ANY_NUM: Ty = Ty::Num { min: f64::MIN, max: f64::MAX };

/// Abstract input actions. Arrow keys / WASD map to the directions on the web.
pub const ACTIONS: &[&str] = &["up", "down", "left", "right", "confirm", "cancel"];
/// How a camera projects the world (`[camera] view`).
pub const CAMERA_VIEWS: &[&str] = &["iso", "perspective"];
/// What a `[[connect]]` can do to its target.
pub const CONNECT_ACTIONS: &[&str] = &["enable", "disable", "toggle", "add", "set", "spawn"];
/// Kinds of entries in the event log.
pub const EVENT_KINDS: &[&str] = &[
    "input", "tap", "tap_miss", "moved", "blocked", "trigger", "signal", "action", "skipped", "spawned", "counted",
    "error", "custom", "omitted", "hit",
];
pub const SPRITE_SHAPES: &[&str] = &["circle", "rect", "diamond"];
/// The solids a `[[shape]]` can be.
pub const SHAPE_KINDS: &[&str] = &["box", "roof", "wedge", "cylinder", "cone", "sphere", "prism", "capsule", "loft"];
/// The templates a project can be made from (`templates/`; the CLI's list is held to this one).
pub const TEMPLATES: &[&str] = &["grid-builder", "open-world", "city-builder"];
/// The textures made by rule that a shape's `texture` names (the open world's look, ADR 0037).
pub const TEXTURES: &[&str] = &[
    "plain",
    "brick",
    "plaster",
    "concrete",
    "asphalt",
    "windows",
    "tiles",
    "bark",
    "leaves",
    "metal",
    "grass",
    "pavers",
    "planks",
    "shopfront",
    "stripes",
    "dirt",
];
/// The axes a shape turns about and a part swings about.
pub const AXES: &[&str] = &["x", "y", "z"];
/// Which ways a shape is drawn again, reflected across the middle of its footprint.
pub const MIRRORS: &[&str] = &["x", "y", "xy"];
pub const PATROL_MODES: &[&str] = &["loop", "pingpong"];
/// Why a move was refused (the `reason` of `blocked` events).
pub const BLOCK_REASONS: &[&str] =
    &["solid", "actor", "edge", "area", "cooldown", "push", "terrain", "occupied", "touching", "funds"];
/// Why a `spawn` could not be placed (the `reason` of `refused` signals).
pub const REFUSE_REASONS: &[&str] = &["edge", "terrain", "occupied", "touching", "funds"];
/// What a body ran into (the `against` field of `hit` events, ADR 0038 / 0039 / 0040).
pub const HIT_AGAINST: &[&str] =
    &["thing", "body", "edge", "building", "lamp", "tree", "traffic_car", "traffic_person"];
/// Names that refer to something other than an entity in `[[connect]]`.
pub const RESERVED_NAMES: &[&str] = &["ground", "self"];
/// Kinds of blocks in a district (`[[zone]] kind`, ADR 0039).
pub const ZONE_KINDS: &[&str] = &["rowhouses", "shops", "offices", "park"];
/// The parts of the engine a template can use (`[template] parts`, ADR 0033).
pub const TEMPLATE_PARTS: &[&str] = &[
    "grid",
    "shapes",
    "free-places",
    "look",
    "districts",
    "reference-renderer",
    "gpu-renderer",
    "native-player",
    "web-player",
    "cpu-web-player",
    "game-code",
    "city",
];

// ---------------------------------------------------------------------------
// Project file: rwgpu.toml

pub static PROJECT_FILE: Spec = Spec {
    id: "project",
    title: "rwgpu.toml",
    doc: cli_text("Project settings. Its folder is the project root; every path in the project is relative to it."),
    fields: &[
        req("project", Ty::Table(&PROJECT), "Name and entry scene."),
        opt("display", Ty::Table(&DISPLAY), None, "Output size and background."),
        opt("iso", Ty::Table(&ISO), None, "Isometric grid geometry."),
        opt("sim", Ty::Table(&SIM), None, "Simulation rate and seed."),
    ],
};

pub static PROJECT: Spec = Spec {
    id: "project.project",
    title: "[project]",
    doc: cli_text("Project identity."),
    fields: &[
        req("name", Ty::Str, "Project name."),
        opt(
            "engine",
            Ty::Str,
            None,
            "rwgpu version the project targets down to the patch, e.g. \"0.2.0\" (shorthand \"0.2\" also accepted). \
             `check` errors (E0105) if malformed and warns (W0205) for a different major or minor, an older engine, or a newer patch that crosses a state hash change.",
        ),
        opt("main_scene", Ty::Path, Some("\"scenes/main.toml\""), "Scene used when a command is given no scene."),
        opt(
            "template",
            Ty::Enum(TEMPLATES),
            Some("\"grid-builder\""),
            "The template the project is made from (`rwgpu templates`). An `open-world` or `city-builder` project may have a \
             `[look]`: textures, the sun and its shadows, a sky, lamps at night, fog.",
        ),
    ],
};

pub static DISPLAY: Spec = Spec {
    id: "project.display",
    title: "[display]",
    doc: cli_text("The rendered frame. Screenshots and the web player use exactly this size."),
    fields: &[
        opt("width", U16, Some("640"), "Frame width in pixels."),
        opt("height", U16, Some("480"), "Frame height in pixels."),
        opt("background", Ty::Color, Some("\"#1d2330\""), "Color behind everything."),
    ],
};

pub static ISO: Spec = Spec {
    id: "project.iso",
    title: "[iso]",
    doc: cli_text(
        "Isometric projection. A cell's diamond is tile_width × tile_height pixels; one unit of height is z_height pixels.",
    ),
    fields: &[
        opt(
            "tile_width",
            Ty::Int { min: 4, max: 1024 },
            Some("64"),
            "Diamond width in pixels. Usually 2 × tile_height.",
        ),
        opt("tile_height", Ty::Int { min: 2, max: 512 }, Some("32"), "Diamond height in pixels."),
        opt("z_height", Ty::Int { min: 1, max: 1024 }, Some("32"), "Pixels per unit of height (z, block height)."),
    ],
};

pub static SIM: Spec = Spec {
    id: "project.sim",
    title: "[sim]",
    doc: cli_text("The fixed-step simulation. A frame is one simulation step."),
    fields: &[
        opt("tick_rate", Ty::Int { min: 1, max: 1000 }, Some("60"), "Steps per second."),
        opt("seed", SEED, Some("1"), "Seed for all randomness. Playtests and `--seed` can override it."),
    ],
};

// ---------------------------------------------------------------------------
// Scene file: scenes/*.toml

pub static SCENE_FILE: Spec = Spec {
    id: "scene",
    title: "scene file",
    doc: cli_text("A level: ground, entities and the connections between their signals."),
    fields: &[
        opt("scene", Ty::Table(&SCENE), None, "Scene metadata."),
        opt("camera", Ty::Table(&CAMERA), None, "What part of the world is on screen."),
        opt(
            "look",
            Ty::Table(&LOOK),
            None,
            "The open world's look (ADR 0037): the time of day, and whether it rained. Only in an `open-world` project.",
        ),
        opt(
            "district",
            Ty::Table(&DISTRICT),
            None,
            "A town plan made by rule (ADR 0039): blocks, streets, zones and bent roads. The simulation holds every \
             building's collider and every lane whole; pictures stream by distance. Only in an `open-world` project.",
        ),
        opt(
            "zone",
            Ty::TablesUpTo(&ZONE, &limits::DISTRICT_TABLES),
            None,
            "Which blocks carry which kind of building (`rowhouses`, `shops`, `offices`, `park`), in a scene with \
             `[district]`. A later zone wins where two overlap.",
        ),
        opt(
            "point",
            Ty::TablesUpTo(&POINT, &limits::DISTRICT_TABLES),
            None,
            "Named ground points in metres (`at = [x, y]`) that `[[road]]` lines pass through, in a scene with \
             `[district]`.",
        ),
        opt(
            "road",
            Ty::TablesUpTo(&ROAD, &limits::DISTRICT_TABLES),
            None,
            "Roads as lines between named `[[point]]`s so a street can bend, in a scene with `[district]`.",
        ),
        opt(
            "lot",
            Ty::TablesUpTo(&LOT, &limits::DISTRICT_TABLES),
            None,
            "Named lots of a `[district]` reserved for the game's own prefabs or yard (left empty when `empty = true`).",
        ),
        opt(
            "traffic",
            Ty::Table(&TRAFFIC),
            None,
            "Moving cars and pedestrians on the `[district]` road network (ADR 0040): lanes, crossing signals, and \
             physics handover near bodies. Only in an `open-world` project with `[district]`.",
        ),
        opt("ground", Ty::Table(&GROUND), None, "A rectangle of floor cells; also the bounds movers stay inside."),
        opt(
            "terrain",
            Ty::Tables(&TERRAIN),
            None,
            "Kinds of ground used by `[ground] map`, one `[[terrain]]` table each (grass, water, ...).",
        ),
        opt("entity", Ty::Tables(&ENTITY), None, "Things in the world, one `[[entity]]` table each."),
        opt("connect", Ty::Tables(&CONNECT), None, "Signal wiring, one `[[connect]]` table each."),
    ],
};

pub static SCENE: Spec = Spec {
    id: "scene.scene",
    title: "[scene]",
    doc: cli_text("Scene metadata."),
    fields: &[
        opt("name", Ty::Str, None, "Display name. Default: the file name."),
        opt("doc", Ty::Str, None, "What the scene is for."),
        opt("seed", SEED, None, "Overrides the project seed for this scene."),
        opt(
            "cell",
            Ty::Num { min: 0.001, max: 1_000_000.0 },
            Some("1"),
            "Metres a cell: how a free thing's `at` (metres) lies on the cells. Cell [x, y] is the square of this \
             side whose middle is at [x, y] times it, so with 1 a free thing at [3, 4] stands on the middle of cell \
             [3, 4].",
        ),
        opt(
            "systems",
            Ty::Names(&limits::SCENE_SYSTEMS),
            None,
            "The systems of the game's Rust code that run in this scene, by the names they give (`Game::system`). \
             Only the game's own command has them: plain `rwgpu check` validates the files without running them, \
             while `rwgpu run`, `shot`, `inspect` and `test` refuse such a scene (E0210). Default: none.",
        ),
    ],
};

pub static CAMERA: Spec = Spec {
    id: "scene.camera",
    title: "[camera]",
    doc: cli_text(
        "Where the picture is taken from when the scene starts. The camera looks at `center` on the ground; it \
          can turn about the vertical line through that point and zoom. A playtest's `[[input]] camera` moves it \
          while the game runs, and however it moves, its center stays over the ground. With no keys set, the view \
          is the isometric one of `[iso]`.",
    ),
    fields: &[
        opt(
            "center",
            Ty::Vec2,
            None,
            "Grid point [x, y] at the middle of the frame. Default: the middle of the ground.",
        ),
        opt("offset", Ty::Vec2, Some("[0, 0]"), "Extra shift in screen pixels [right, down]."),
        opt(
            "view",
            Ty::Enum(CAMERA_VIEWS),
            Some("\"iso\""),
            "How the world is projected. `iso`: the isometric view set by `[iso]`, where parallel lines stay \
             parallel. `perspective`: a camera 30 degrees above the horizon, where far things are drawn smaller; \
             `center` is drawn at the same size as in `iso`.",
        ),
        opt(
            "turn",
            Ty::Num { min: -360.0, max: 360.0 },
            Some("0"),
            "Degrees the camera is turned about the vertical line through `center`. At 0, +x runs down-right \
             and +y down-left on screen; at 90, +x runs down-left and +y up-left.",
        ),
        opt(
            "zoom",
            Ty::Num { min: 0.125, max: 16.0 },
            Some("1.0"),
            "Size factor: 2 draws everything in the world twice as large. Screen entities do not zoom.",
        ),
    ],
};

pub static GROUND: Spec = Spec {
    id: "scene.ground",
    title: "[ground]",
    doc: cli_text(
        "Floor cells from [0, 0] to [size_x - 1, size_y - 1], drawn as a checkerboard. Give `size` for plain \
          ground, or `map` for ground made of terrains: one string per row (y = 0 first), one character per cell \
          (x = 0 first), each character declared by a `[[terrain]]` table. `map = [\"ggw\", \"gww\"]` is 3 x 2 cells \
          with water on the right.",
    ),
    fields: &[
        opt(
            "size",
            Ty::Cell,
            None,
            "Number of cells [x, y]. Required unless `map` is given (then it is the map's size).",
        ),
        opt(
            "map",
            Ty::Strs,
            None,
            "Rows of terrain characters, all the same length: row y, character x is cell [x, y]. Every character \
             must be declared by a `[[terrain]]` `char`.",
        ),
        opt("color", Ty::Color, Some("\"#6fa86a\""), "Floor color (without `map`)."),
        opt("alt_color", Ty::Color, None, "Color of every other cell. Default: `color`, slightly darker."),
        opt(
            "texture",
            Ty::Enum(TEXTURES),
            None,
            "The texture made by rule the floor's color tints (without `map`), in an open world's look (`[look]`).",
        ),
    ],
};

pub static TERRAIN: Spec = Spec {
    id: "scene.terrain",
    title: "[[terrain]]",
    doc: cli_text(
        "A kind of ground for `[ground] map`: its character, look, and whether things can be built on it. Spawned \
          entities (`action = \"spawn\"`) can only be placed where every cell of their footprint is buildable.",
    ),
    fields: &[
        req("char", Ty::Str, "The single character that marks this terrain in `[ground] map`, e.g. \"g\" or \"~\"."),
        opt("name", Ty::Name, None, "Name used in messages and `inspect`, e.g. `water`. Default: the character."),
        opt("color", Ty::Color, Some("\"#6fa86a\""), "Cell color."),
        opt(
            "alt_color",
            Ty::Color,
            None,
            "Color of every other cell (checkerboard). Default: `color`, slightly darker.",
        ),
        opt(
            "build",
            Ty::Bool,
            Some("true"),
            "Spawned entities can be placed on it. false for water, rock, roads you must keep clear (a prefab's \
             `place` can still list it `on`).",
        ),
        opt(
            "texture",
            Ty::Enum(TEXTURES),
            None,
            "The texture made by rule its color tints, in an open world's look (`[look]`): `asphalt` for a road, \
             `pavers` for a pavement, `grass`.",
        ),
    ],
};

pub static ENTITY: Spec = Spec {
    id: "entity",
    title: "entity",
    doc: cli_text(
        "A thing in the world. Starts from an optional prefab; keys here override it (component tables merge key by key).",
    ),
    fields: &[
        opt(
            "name",
            Ty::Name,
            None,
            "Unique name, needed to reference it from [[connect]], playtests and `inspect --entity`.",
        ),
        opt("prefab", Ty::Name, None, "Prefab to start from: `wall` loads prefabs/wall.toml."),
        opt(
            "pos",
            Ty::Pos,
            Some("[0, 0, 0]"),
            "Grid position [x, y] or [x, y, z]. +x is down-right on screen, +y is down-left, z is up.",
        ),
        opt(
            "cells",
            Ty::Cells,
            None,
            "Place one copy on each listed cell instead of `pos`. Cannot be used with `name`.",
        ),
        F_FOOTPRINT,
        F_ENABLED,
        F_SOLID,
        F_PUSHABLE,
        F_TILE,
        F_BLOCK,
        F_SPRITE,
        F_MOVER,
        F_PATROL,
        F_WANDER,
        F_TRIGGER,
        F_LABEL,
        F_SCREEN_POS,
        F_PROPS,
        F_COUNTS,
        F_ALLOW,
        F_SHAPE,
        F_GROUP,
        F_PART,
        F_PALETTES,
        F_PALETTE,
        F_TURN,
        opt(
            "at",
            Ty::Pos,
            None,
            "Stands free, off the grid, at this point in metres [x, y] or [x, y, z] (ADR 0035): moved by game code, \
             drawn at any `heading`, found by the cell index in every cell its body (`radius`) touches. Instead of \
             `pos`. A free thing has no cell rules: no mover, patrol, wander, trigger, solid, pushable, tile or \
             block, and no `turn`.",
        ),
        F_HEADING,
        F_RADIUS,
        F_BODY,
        F_DRIVE,
    ],
};

/// A free thing's heading (ADR 0035).
const F_HEADING: Field = opt(
    "heading",
    Ty::Num { min: -1_000_000.0, max: 1_000_000.0 },
    Some("0"),
    "A free thing's heading in degrees, any angle, from +x toward +y (90 looks along +y): its shapes turn about \
     the middle of its footprint. Only with `at`; a thing on cells turns with `turn`.",
);

/// A free thing the physics moves (ADR 0038).
const F_BODY: Field = opt(
    "body",
    Ty::Table(&BODY),
    None,
    "Moved by the physics on the ground plane (ADR 0038): a velocity, collisions with solid things on cells, with \
     the ground's edge and with other bodies. Only with `at`.",
);
/// A body that drives like a car (ADR 0038).
const F_DRIVE: Field = opt(
    "drive",
    Ty::Table(&DRIVE),
    None,
    "Drives like a car: game code gives a throttle and a steering (`Step::drive`), and this says how it answers. \
     Only with `body`.",
);

/// A free thing's body (ADR 0035).
const F_RADIUS: Field = opt(
    "radius",
    Ty::Num { min: 0.0, max: 1_000_000.0 },
    Some("0.25"),
    "A free thing's body: a circle of this radius in metres about `at`. The cell index enters it in every cell \
     the circle touches, and \"who is near\" measures to its edge. Only with `at`.",
);

pub static PREFAB_FILE: Spec = Spec {
    id: "prefab",
    title: "prefab file",
    doc: cli_text(
        "A reusable entity template: `prefabs/<name>.toml`. Same keys as an entity, minus name/prefab/pos/cells.",
    ),
    fields: &[
        opt("doc", Ty::Str, None, "What the prefab is."),
        F_FOOTPRINT,
        F_ENABLED,
        F_SOLID,
        F_PUSHABLE,
        F_TILE,
        F_BLOCK,
        F_SPRITE,
        F_MOVER,
        F_PATROL,
        F_WANDER,
        F_TRIGGER,
        F_LABEL,
        F_SCREEN_POS,
        F_PROPS,
        F_COUNTS,
        F_ALLOW,
        F_SHAPE,
        F_GROUP,
        F_PART,
        F_PALETTES,
        F_PALETTE,
        F_TURN,
        F_HEADING,
        F_RADIUS,
        F_BODY,
        F_DRIVE,
        opt(
            "place",
            Ty::OneOrUpTo(&PLACE, &limits::PLACE_RULES),
            None,
            "Where a `spawn` may place a copy, besides inside the ground on free cells: \
             `place = { on = [\"river\"], touching = [\"road\", \"bridge\"] }`. A list of such tables is \
             several rules, and every one must hold.",
        ),
        #[cfg(feature = "city")]
        opt(
            "road",
            Ty::Table(&PREFAB_ROAD),
            None,
            "Marks this prefab as a road cell for the city road graph (ADR 0046): `road = { speed = 50 }` (km/h). \
             Enabled copies' covered cells derive crossings, edges and directed lanes automatically after each step.",
        ),
    ],
};

#[cfg(feature = "city")]
pub static PREFAB_ROAD: Spec = Spec {
    id: "prefab.road",
    title: "prefab road",
    doc: cli_text(
        "Marks a prefab as a road cell for the city road graph (ADR 0046): every enabled copy's covered cells \
         become road cells with this speed limit in km/h. Only on a thing on cells (not with `at` or `screen_pos`).",
    ),
    fields: &[opt(
        "speed",
        Ty::Int { min: 5, max: 200 },
        Some("50"),
        "Speed limit in km/h (5 to 200; default 50 for a street, e.g. 75 for an avenue). \
         Adjacent straight runs split into separate edges where speed changes.",
    )],
};

pub static PLACE: Spec = Spec {
    id: "place",
    title: "place",
    doc: cli_text(
        "A rule on where a `spawn` may place a copy of the prefab, checked on its footprint as turned. A copy \
          is refused with reason `terrain` when a cell is not of a terrain it may stand on, and `touching` when \
          nothing beside it is what a `touching` list names, after the cells are checked.",
    ),
    fields: &[
        opt(
            "on",
            Ty::Names(&limits::PLACE_RULES),
            None,
            "Terrains it may stand on, by name: every covered cell must be one. Without `on`: every terrain with \
             `build = true`. A listed terrain may have `build = false` (a bridge on the river).",
        ),
        opt(
            "touching",
            Ty::Names(&limits::PLACE_RULES),
            None,
            "Prefabs or terrains, by name, one of which must be beside it: a cell next to its footprint (up, down, \
             left or right) that holds an enabled copy of a listed prefab or is of a listed terrain.",
        ),
    ],
};

const F_FOOTPRINT: Field = opt(
    "footprint",
    Ty::Cell,
    Some("[1, 1]"),
    "Cells covered [along x, along y], from `pos` toward +x and +y: `[2, 2]` at pos [3, 4] covers [3, 4], [4, 4], \
     [3, 5] and [4, 5]. Blocks and tiles fill the whole area; a sprite or label stands at its middle. It blocks, \
     counts for triggers and is tapped on every covered cell. Only things that stay put can be bigger than one \
     cell (no mover, patrol, wander, pushable or screen_pos).",
);
const F_ENABLED: Field = opt(
    "enabled",
    Ty::Bool,
    Some("true"),
    "Disabled entities are not drawn, not solid, cannot be tapped and run no behaviors.",
);
const F_SOLID: Field = opt("solid", Ty::Bool, Some("false"), "Nothing can move into its cell.");
const F_PUSHABLE: Field = opt(
    "pushable",
    Ty::Bool,
    Some("false"),
    "A crate or weight. A mover that walks into it pushes it one cell, if the cell beyond is inside the ground and \
     free (nothing solid, no actor, no other pushable); otherwise the mover is refused (`blocked`, reason `push`). \
     Patrols and wanderers cannot push it: it blocks them like a solid. It holds pressure plates: triggers count \
     it like an actor (`only` can name it). It cannot have mover, patrol or wander.",
);
const F_TILE: Field = opt("tile", Ty::Table(&TILE), None, "Flat diamond on the floor (marks, pressure plates).");
const F_BLOCK: Field = opt("block", Ty::Table(&BLOCK), None, "Isometric box (walls, crates, buildings).");
const F_SPRITE: Field =
    opt("sprite", Ty::Table(&SPRITE), None, "Upright shape standing on the cell (characters, items).");
const F_MOVER: Field = opt("mover", Ty::Table(&MOVER), None, "Moves one cell per direction input.");
const F_PATROL: Field = opt("patrol", Ty::Table(&PATROL), None, "Walks a fixed path of cells.");
const F_WANDER: Field = opt("wander", Ty::Table(&WANDER), None, "Walks randomly (seeded).");
const F_TRIGGER: Field =
    opt("trigger", Ty::Table(&TRIGGER), None, "Emits signals when actors step on or off its cell.");
const F_LABEL: Field =
    opt("label", Ty::Table(&LABEL), None, "Text drawn with the built-in pixel font (scores, names).");
const F_SCREEN_POS: Field = opt(
    "screen_pos",
    Ty::Vec2,
    None,
    "Draw this entity on the screen instead of in the world (a HUD): `[x, y]` is the top-left pixel of its \
     sprite and label. Screen entities are drawn above the world, ignore the camera, can be tapped, and can only \
     have `sprite` and `label`.",
);
const F_PROPS: Field = opt(
    "props",
    Ty::Props,
    None,
    "Game data: numbers, text and flags, e.g. `{ score = 0 }`. A prop's type is fixed by its starting value. \
     `[[connect]]` `add`/`set` change props at runtime, `when` conditions and label `{placeholders}` read them, \
     `inspect` shows them and `[[expect]] props` checks them.",
);
const F_COUNTS: Field = opt(
    "counts",
    Ty::Counts,
    None,
    "Props that count enabled copies of a prefab, kept up to date by the engine: `counts = { houses = \"house\" }` \
     makes `houses` an integer prop equal to the number of enabled `house` entities (placed in the scene or \
     spawned; an entity with `prefab = \"house\"` is a copy whatever keys it overrides). It changes when a copy \
     is spawned, disabled or enabled again; the entity then emits `changed`, so \
     labels, `when` conditions and `[[expect]] props` read it like any prop. `add`/`set` cannot change it.",
);
const F_ALLOW: Field = opt(
    "allow",
    Ty::Codes,
    None,
    "Warning codes that are intended for this entity and should not be reported, e.g. `[\"W0201\"]` for \
     deliberately stacked solids. Errors cannot be allowed.",
);

const F_SHAPE: Field = opt(
    "shape",
    Ty::TablesUpTo(&SHAPE, &limits::SHAPES_IN_A_LIST),
    None,
    "What it is built of: solids with flat colors, one `[[shape]]` table each (in a scene: `[[entity.shape]]`, \
     or `shape = [{ ... }]`). A list here replaces the prefab's.",
);

const F_GROUP: Field = opt(
    "group",
    Ty::TablesUpTo(&GROUP, &limits::MODEL_TABLES),
    None,
    "Shapes written once and placed by name from the shape list, `[[group]]` each (in a scene: \
     `[[entity.group]]`). They belong with the list they are placed from.",
);

const F_PART: Field = opt(
    "part",
    Ty::TablesUpTo(&PART, &limits::MODEL_TABLES),
    None,
    "Parts of the model that turn in a pose, `[[part]]` each: a pivot and the part each hangs from.",
);

const F_PALETTES: Field = opt(
    "palettes",
    Ty::Palettes(&limits::MODEL_TABLES),
    None,
    "Colors that change from copy to copy: each palette a list of colors, as many in each; a shape's `paint` \
     takes the color in its place of its copy's palette.",
);

const F_PALETTE: Field = opt(
    "palette",
    Ty::Int { min: 0, max: 31 },
    None,
    "Which of the model's `palettes` this copy is painted with (0 is the first). Without it, the copies of a \
     scene take them in turn, in the order the scene lists them.",
);

const F_TURN: Field = opt(
    "turn",
    Ty::Turn,
    Some("0"),
    "Quarter turns about the vertical, from +x toward +y (as a camera turned as far shows the world): its shapes \
     turn about the middle of its footprint, and at 90 and 270 a `footprint = [w, h]` covers h cells along x and \
     w along y. `pos` is always the covered cell with the lowest x and y.",
);

pub static TILE: Spec = Spec {
    id: "tile",
    title: "tile",
    doc: cli_text("A flat diamond drawn on the floor at the entity's cell, above the ground."),
    fields: &[opt("color", Ty::Color, Some("\"#c9b26b\""), "Fill color.")],
};

pub static BLOCK: Spec = Spec {
    id: "block",
    title: "block",
    doc: cli_text(
        "An isometric box filling the entity's cell (or its whole `footprint`). Left and right faces are shaded \
          automatically.",
    ),
    fields: &[
        opt("color", Ty::Color, Some("\"#9aa0a6\""), "Wall color; the top face too unless `top` is given."),
        opt("top", Ty::Color, None, "Top face color (a roof, the water in a well). Default: `color`."),
        opt("height", Ty::Num { min: 0.0, max: 64.0 }, Some("1.0"), "Height in z units."),
    ],
};

pub static SHAPE: Spec = Spec {
    id: "shape",
    title: "[[shape]]",
    doc: cli_text(
        "One solid of an entity's shape list: a `kind` that fills the box from `at` to `at + size`, in one flat \
          color, shaded by the scene's light like a block. `at` is counted in cells from the entity's own corner \
          (the lowest x and y of its footprint, at its height): `at = [0, 0, 1.5]`, `size = [2, 2, 0.8]` is a roof \
          on a 2 x 2 house 1.5 high. A prism's `outline` and a loft's `sections` are in cells from `at` too (metres \
          where a cell is a metre), and their box is where they reach. Shapes are drawn in list order and stay \
          inside the footprint (W0208). Two shapes must not have upright sides in one plane that overlap (W0209). \
          A table with `group` places a `[[group]]` of the model instead of one solid.",
    ),
    fields: &[
        opt(
            "kind",
            Ty::Enum(SHAPE_KINDS),
            None,
            "`box`; `roof`: a gable roof, its ridge along x; `wedge`: a ramp or lean-to roof that rises toward +x; \
             `cylinder` and `cone`: round, upright (a cone with `top` has a flat top); `sphere`: round all over; \
             `capsule`: upright, with round ends; `prism`: an `outline` pushed through `depth` along y; `loft`: \
             `sections` along x joined into one solid. Required unless the table places a `group`.",
        ),
        opt("at", Ty::Pos, Some("[0, 0, 0]"), "The corner of its box with the lowest x, y and z."),
        opt(
            "size",
            Ty::Size3 { max: 64.0 },
            None,
            "The size of its box along x, y and z, in cells. Required for every kind but a prism and a loft, whose \
             box is where their corners reach.",
        ),
        opt("color", Ty::Color, Some("\"#9aa0a6\""), "Its color (no see-through colors)."),
        opt(
            "turn",
            Ty::Turn,
            Some("0"),
            "Quarter turns of the solid inside its box, from +x toward +y: at 90 a roof's ridge runs along y and \
             a wedge rises toward +y, at 180 toward -x.",
        ),
        opt(
            "angle",
            Ty::Num { min: -360.0, max: 360.0 },
            Some("0"),
            "Degrees the solid turns about `axis`, through the middle of its box, after `turn`: about z from +x \
             toward +y, about x from +y toward +z, about y from +z toward +x. A wheel is a cylinder at 90 about x.",
        ),
        opt("axis", Ty::Enum(AXES), Some("\"z\""), "The axis `angle` turns the solid about."),
        opt(
            "top",
            Ty::Num { min: 0.0, max: 1.0 },
            Some("0"),
            "A cone's flat top, as a part of its base: 0 is a point, 0.5 a top half as wide as the base.",
        ),
        opt(
            "outline",
            Ty::Points(&limits::CORNERS_IN_A_SHAPE),
            None,
            "A prism's corners `[x, z]` in cells from `at`, counter-clockwise seen from -y (x to the right, z up), \
             with no edge crossing another.",
        ),
        opt("depth", Ty::Num { min: 0.001, max: 64.0 }, Some("1"), "How far a prism's outline is pushed along +y."),
        opt(
            "sections",
            Ty::Sections(&limits::CORNERS_IN_A_SHAPE),
            None,
            "A loft's sections along x: `[x, [y, z], [y, z], ...]` in cells from `at`, each with its corners \
             counter-clockwise seen from -x (y to the left, z up) and as many in each. With `mirror = \"y\"`, \
             corners that start and end on the middle of the footprint are half of each section, and the loft is \
             one solid.",
        ),
        opt(
            "mirror",
            Ty::Enum(MIRRORS),
            None,
            "Draw it again reflected across the middle of the footprint: `x` swaps its low and high x, `y` its y, \
             `xy` both, which is four copies.",
        ),
        opt("repeat", Ty::Int { min: 1, max: 64 }, Some("1"), "How many copies, each `step` from the last."),
        opt("step", Ty::Pos, Some("[0, 0, 0]"), "Where each copy of `repeat` is from the one before, in cells."),
        opt(
            "group",
            Ty::Name,
            None,
            "Place the model's `[[group]]` of this name: its shapes, from `at`, with this table's `repeat`, \
             `step`, `mirror` and `part`.",
        ),
        opt(
            "part",
            Ty::Name,
            None,
            "The `[[part]]` it belongs to: it turns with that part in a pose. Without one it is the body's.",
        ),
        opt(
            "paint",
            Ty::Int { min: 0, max: 31 },
            None,
            "Take its color from each copy's palette: the color in this place of the list (0 is the first). The \
             model needs `palettes`.",
        ),
        opt("glass", Ty::Bool, Some("false"), "Its material is glass. Drawn as its color until the look's piece."),
        opt(
            "texture",
            Ty::Enum(TEXTURES),
            None,
            "The texture made by rule its color tints, in an open world's look (`[look]`): `brick`, `windows`, \
             `asphalt`, ... Elsewhere it is drawn as its color.",
        ),
        opt(
            "glow",
            Ty::Num { min: 0.0, max: 50.0 },
            Some("0"),
            "How brightly it shines at night in an open world's look: a lamp's glass, a lit sign. It also lights what \
             is around it at night, from the middle of its box, as far as 1.2 metres a step of glow (a lamp's \
             glass of 14 reaches 17 m).",
        ),
    ],
};

pub const LOOK_CURVES: &[&str] = &["aces", "reinhard"];

pub static LOOK: Spec = Spec {
    id: "look",
    title: "[look]",
    doc: cli_text(
        "How an open world's scene is lit: textures made by rule, the sun and its shadows, a sky (with optional \
          clouds), lamps at night, fog, half-size corner shadow (`ao`), bright-light glow (`bloom`) and the display \
          curve (`curve`). The picture of `rwgpu shot` and of a playtest's `[[shot]]` is drawn with it; the state of \
          the world does not depend on it.",
    ),
    fields: &[
        opt(
            "hour",
            Ty::Num { min: 0.0, max: 24.0 },
            Some("13"),
            "The hour the scene starts at: 13 is early afternoon, 22 night.",
        ),
        opt(
            "minutes_per_second",
            Ty::Num { min: 0.0, max: 1440.0 },
            Some("0"),
            "Minutes of the day that pass in one second of steps (`[sim] tick_rate`): 0 keeps the hour, 60 makes an \
             hour a second.",
        ),
        opt(
            "sunrise",
            Ty::Num { min: 0.0, max: 24.0 },
            Some("6"),
            "Hour of sunrise (0 to 24, earlier than `sunset`). Default: 6.",
        ),
        opt(
            "sunset",
            Ty::Num { min: 0.0, max: 24.0 },
            Some("18"),
            "Hour of sunset (0 to 24, later than `sunrise`). Default: 18.",
        ),
        opt(
            "ao",
            Ty::Bool,
            Some("false"),
            "Half-size corner shadow (12-sample ambient occlusion and bilateral blur at half resolution, quantized to \
             8 bits). Default: false.",
        ),
        opt(
            "clouds",
            Ty::Num { min: 0.0, max: 1.0 },
            Some("0"),
            "Procedural cloud layer at 1,500 m (0 turns clouds off; 0.55 is a broken-cloud sky). Default: 0.",
        ),
        opt(
            "bloom",
            Ty::Num { min: 0.0, max: 2.0 },
            Some("0"),
            "Glow around bright lights above exposed luminance 1.0 (five halvings and back; 0 turns bloom off; 0.28 \
             is the open-world study's strength). Default: 0.",
        ),
        opt(
            "curve",
            Ty::Enum(LOOK_CURVES),
            Some("\"aces\""),
            "Tone curve for bright light: `aces` (Hill's ACES fit with the hour's exposure) or `reinhard` (`x / (1 + x)` \
             without exposure). Default: `aces`.",
        ),
        opt(
            "wet",
            Ty::Num { min: 0.0, max: 1.0 },
            Some("0"),
            "Wet ground after rain (0 is dry; 1 darkens ground-level surfaces, adds procedural puddles and sharp night \
             lamp reflections in them). Default: 0.",
        ),
        opt(
            "reflect",
            Ty::Bool,
            Some("false"),
            "Screen-space reflections of the street from the frame in glass and wet ground (40 growing steps and four \
             halvings, falling back to the sky and clouds). Default: false.",
        ),
        opt(
            "light",
            Ty::Bool,
            Some("true"),
            "Shadow-filling light by rule: ground bounce onto walls, extra sky in sun shadows, and sun-ward haze tint. \
             Default: true.",
        ),
    ],
};

pub static DISTRICT: Spec = Spec {
    id: "district",
    title: "[district]",
    doc: cli_text(
        "A district from text (ADR 0039): a grid of blocks separated by streets, with `[[zone]]` rules turning each \
          lot into a building from the lot's seed and optional `[[road]]` lines between named `[[point]]`s so streets \
          can bend. All lengths are in metres. The simulation holds every lot's collider, every kerbside post and \
          every lane whole; pictures stream block by block in the template's three distance bands.",
    ),
    fields: &[
        opt("name", Ty::Str, None, "District name. Default: the scene's name."),
        opt("seed", SEED, Some("1"), "Seed for lots, styles, buildings, lamps and trees."),
        req("blocks", Ty::Cell, "Number of blocks [along_x, along_y], each at least 1, product at most 16384."),
        opt(
            "block",
            Ty::Vec2,
            Some("[76.8, 57.6]"),
            "One block's lot rectangle [width, height] in metres (typically multiples of the 3.2 m bay).",
        ),
        opt(
            "street",
            Ty::Num { min: 6.0, max: 100.0 },
            Some("14"),
            "Width of the street between two blocks in metres: road plus pavement on each side.",
        ),
        opt(
            "pavement",
            Ty::Num { min: 0.0, max: 20.0 },
            Some("3"),
            "Width of each pavement beside a block in metres; twice this must be less than `street`.",
        ),
        opt(
            "repeat",
            Ty::Cell,
            None,
            "Tile `[[zone]]` coordinates every [rx, ry] blocks for multi-district cities. Default: `blocks`.",
        ),
        opt(
            "streets",
            Ty::Strs,
            None,
            "Optional names for the district's grid streets (at most 256): first the `blocks[1] + 1` east-west \
             streets from north to south (`y = 0, py, ...`), then the `blocks[0] + 1` north-south streets from \
             west to east (`x = 0, px, ...`).",
        ),
    ],
};

pub static ZONE: Spec = Spec {
    id: "zone",
    title: "[[zone]]",
    doc: cli_text(
        "What kind of buildings stand on a rectangle of blocks (`from` to `to`, inclusive) in a `[district]`. A later \
          `[[zone]]` wins where two overlap; blocks covered by none default to `rowhouses`.",
    ),
    fields: &[
        req("kind", Ty::Enum(ZONE_KINDS), "Kind of block: `rowhouses`, `shops`, `offices` or `park`."),
        req("from", Ty::Cell, "Lowest block [bx, by] of the zone (0-based, inclusive)."),
        req("to", Ty::Cell, "Highest block [bx, by] of the zone (0-based, inclusive)."),
    ],
};

pub static POINT: Spec = Spec {
    id: "point",
    title: "[[point]]",
    doc: cli_text("A named ground point in metres that `[[road]]` lines can pass through in a `[district]`."),
    fields: &[
        req("name", Ty::Name, "Unique point name referenced by `[[road]]` `points`."),
        req("at", Ty::Vec2, "Position [x, y] in metres."),
    ],
};

pub static ROAD: Spec = Spec {
    id: "road",
    title: "[[road]]",
    doc: cli_text(
        "A road drawn and laid out as a polyline through named `[[point]]`s, so a street can bend across a \
          `[district]`. Lots overlapping its corridor are cleared.",
    ),
    fields: &[
        opt("name", Ty::Str, None, "Road name."),
        req("points", Ty::Names(&limits::DISTRICT_TABLES), "Two or more `[[point]]` names in order along the road."),
        opt(
            "width",
            Ty::Num { min: 2.0, max: 60.0 },
            None,
            "Carriageway width in metres. Default: `street - 2 * pavement`.",
        ),
        opt(
            "pavement",
            Ty::Num { min: 0.0, max: 20.0 },
            None,
            "Pavement width along each side in metres. Default: `[district] pavement`.",
        ),
    ],
};

pub static LOT: Spec = Spec {
    id: "lot",
    title: "[[lot]]",
    doc: cli_text(
        "Reserve a named lot of a `[district]` block for the game's own prefabs or yard (e.g. a depot). When \
          `empty = true`, no procedural building or collider is placed on that lot; every other lot in the block \
          keeps its own layout and seed.",
    ),
    fields: &[
        req("name", Ty::Name, "Unique name for this reserved lot (e.g. `depot`)."),
        req("block", Ty::Cell, "Block [bx, by] containing the lot (0-based)."),
        req(
            "index",
            Ty::Int { min: 0, max: 1000 },
            "Lot index within the block (`rwgpu inspect --district` lists lot indices).",
        ),
        opt(
            "empty",
            Ty::Bool,
            Some("true"),
            "Leave the lot empty (no procedural building or collider). Default: true.",
        ),
    ],
};

pub static TRAFFIC: Spec = Spec {
    id: "traffic",
    title: "[traffic]",
    doc: cli_text(
        "Cars on the road lanes and pedestrians on the pavements of a `[district]` (ADR 0040). Cars keep their \
          lanes and wait at red lights; people walk pavements and wait at crossings. Near a physics body (such as \
          the player's car), hitting a traffic car or person hands it over to the physics on the ground plane.",
    ),
    fields: &[
        opt(
            "cars",
            Ty::Int { min: 0, max: 1_000_000 },
            Some("0"),
            "Number of traffic cars on the lanes (at most 20000).",
        ),
        opt(
            "people",
            Ty::Int { min: 0, max: 1_000_000 },
            Some("0"),
            "Number of pedestrians on the pavements (at most 50000).",
        ),
        opt("car_prefab", Ty::Name, None, "Optional prefab (`prefabs/<name>.toml`) drawn for traffic cars."),
        opt("person_prefab", Ty::Name, None, "Optional prefab (`prefabs/<name>.toml`) drawn for pedestrians."),
        opt(
            "green_seconds",
            Ty::Num { min: 2.0, max: 120.0 },
            Some("20"),
            "Seconds each crossing signal phase stays green.",
        ),
        opt(
            "speed",
            Ty::Num { min: 2.0, max: 30.0 },
            Some("12"),
            "Target cruise speed of traffic cars in metres per second.",
        ),
        opt(
            "walk_speed",
            Ty::Num { min: 0.5, max: 4.0 },
            Some("1.3"),
            "Base walking speed of pedestrians in metres per second.",
        ),
        opt(
            "near_radius",
            Ty::Num { min: 10.0, max: 200.0 },
            Some("45"),
            "Metres around bodies where traffic enters collision broad-phase.",
        ),
        opt(
            "seed",
            Ty::Int { min: 0, max: i64::MAX },
            None,
            "Optional seed for traffic placement and route choices (default: district seed).",
        ),
    ],
};

pub static GROUP: Spec = Spec {
    id: "group",
    title: "[[group]]",
    doc: cli_text(
        "Shapes written once and placed several times: a `[[shape]]` with `group = \"name\"` places them, from its \
          `at`. A group can place other groups.",
    ),
    fields: &[
        req("name", Ty::Name, "Its name, as a shape's `group` says it."),
        req("shape", Ty::TablesUpTo(&SHAPE, &limits::SHAPES_IN_A_LIST), "Its shapes, `[[group.shape]]` each."),
    ],
};

/// `[[part]]` names driven by the procedural walk and idle poses (ADR 0043).
/// `"body"` is always the implicit root bone (bone 0); up to 15 named parts
/// (16 bones total, `limits::SKELETON_BONES`) form a skinned skeleton when
/// linked with `parent`.
pub const WALK_PARTS: &[&str] = &[
    "spine", "head", "thigh_l", "shin_l", "foot_l", "thigh_r", "shin_r", "foot_r", "arm_l", "fore_l", "arm_r", "fore_r",
];

pub static PART: Spec = Spec {
    id: "part",
    title: "[[part]]",
    doc: cli_text(
        "A part of a model that turns in a pose (`rwgpu shot --pose`) or walks when skinned: the shapes that name it \
          turn about its `pivot`, and so does every part that hangs from it. In an `open-world` project, parts linked \
          with `parent` form a skinned skeleton of at most 16 bones (`body` plus up to 15 parts). Procedural walk and \
          idle poses swing twelve part names under the implicit root `body`: `spine`, `head`, `thigh_l`, `shin_l`, \
          `foot_l`, `thigh_r`, `shin_r`, `foot_r`, `arm_l`, `fore_l`, `arm_r`, `fore_r`.",
    ),
    fields: &[
        req("name", Ty::Name, "Its name, as a shape's `part` and a pose say it."),
        opt("pivot", Ty::Pos, Some("[0, 0, 0]"), "The point it turns about, in cells from the entity's corner."),
        opt("parent", Ty::Name, None, "The part it hangs from; without one it hangs from the body."),
        opt(
            "axis",
            Ty::Enum(AXES),
            Some("\"y\""),
            "The axis it turns about in a pose: a leg or an arm that swings forward along x turns about y.",
        ),
    ],
};

pub static SPRITE: Spec = Spec {
    id: "sprite",
    title: "sprite",
    doc: cli_text("An upright shape whose bottom edge stands on the middle of the entity's cell."),
    fields: &[
        opt("shape", Ty::Enum(SPRITE_SHAPES), Some("\"circle\""), "circle (ellipse filling size), rect or diamond."),
        opt("color", Ty::Color, Some("\"#ffffff\""), "Fill color."),
        opt("size", Ty::Vec2, Some("[24, 32]"), "Width and height in pixels."),
        opt("offset", Ty::Vec2, Some("[0, 0]"), "Shift in pixels [right, down] from the standing point."),
    ],
};

pub static MOVER: Spec = Spec {
    id: "mover",
    title: "mover",
    doc: cli_text(
        "Moves one cell per `up`/`down`/`left`/`right` input: up = -y, down = +y, left = -x, right = +x. \
          Every enabled mover responds to the same input. \
          A press or hold moves on its first frame if the mover is ready, then every `step_frames` while held. \
          Input during the wait is not queued: a press is dropped (logged as `blocked`, reason `cooldown`); a hold \
          moves as soon as the wait ends. A refused move also starts the wait, so a held direction retries every \
          `step_frames`. Solids, other actors and the ground's edge also block, each logged as \
          a `blocked` event with its reason.",
    ),
    fields: &[opt(
        "step_frames",
        Ty::Int { min: 1, max: 600 },
        Some("8"),
        "Frames from one move to the next. `hold` for `step_frames × N` frames gives exactly N steps.",
    )],
};

pub static PATROL: Spec = Spec {
    id: "patrol",
    title: "patrol",
    doc: cli_text(
        "Walks `path` one cell at a time (x first, then y), starting from its `pos` toward `path[0]` (or \
          `path[1]` if it starts on `path[0]`). The k-th step attempt happens in step k × step_frames − 1, so it is \
          visible from frame k × step_frames. A blocked attempt is retried at the next attempt time.",
    ),
    fields: &[
        req("path", Ty::Cells, "Cells to visit, in order."),
        opt("step_frames", Ty::Int { min: 1, max: 6000 }, Some("30"), "Frames between step attempts."),
        opt(
            "mode",
            Ty::Enum(PATROL_MODES),
            Some("\"loop\""),
            "loop: back to the first cell; pingpong: walk the path backwards.",
        ),
    ],
};

pub static WANDER: Spec = Spec {
    id: "wander",
    title: "wander",
    doc: cli_text(
        "Every `step_frames` (attempt k in step k × step_frames − 1, like patrol), draws one number from the \
          world's seeded RNG: stay, or try one step up/down/left/right. Runs with the same seed repeat exactly.",
    ),
    fields: &[
        opt("step_frames", Ty::Int { min: 1, max: 6000 }, Some("45"), "Frames between steps."),
        opt(
            "area",
            Ty::Cells,
            None,
            "Two corner cells [[x0, y0], [x1, y1]] to stay inside. Default: the whole ground.",
        ),
    ],
};

pub static BODY: Spec = Spec {
    id: "body",
    title: "body",
    doc: cli_text(
        "A free thing the physics moves on the ground plane (ADR 0038). Every step it goes its velocity, then is \
          pushed out of what it overlaps: solid, pushable and actor things on cells (their cells as boxes), the \
          ground's edge, and other bodies. A hit faster than 0.5 m/s writes a `hit` event that names what it hit. A \
          circle of the entity's `radius`, or a box of `length` by `width` turned with its `heading`. Game code \
          gives it a velocity to reach (`Step::walk`), or a throttle and a steering if it has `drive`.",
    ),
    fields: &[
        opt(
            "length",
            Ty::Num { min: 0.01, max: 1_000.0 },
            None,
            "A box this long along its heading, in metres, with `width`. Without the two, the body is the circle of \
             `radius`. A box reaches as far as half its diagonal: the cell index and `near` take that as its radius.",
        ),
        opt("width", Ty::Num { min: 0.01, max: 1_000.0 }, None, "The box's width across its heading, in metres."),
        opt(
            "mass",
            Ty::Num { min: 0.001, max: 1_000_000_000.0 },
            Some("1"),
            "In a collision of two bodies each gives way, and changes speed, in proportion to the other's mass: a car \
             of 1200 moves a person of 80 and hardly notices.",
        ),
        opt(
            "bounce",
            Ty::Num { min: 0.0, max: 1.0 },
            Some("0.2"),
            "The share of its speed into what it hits that it keeps as speed away from it: 0 stops dead.",
        ),
    ],
};

pub static DRIVE: Spec = Spec {
    id: "drive",
    title: "drive",
    doc: cli_text(
        "How a body drives like a car (ADR 0038). Game code sets a throttle and a steering, each -1 to 1 \
          (`Step::drive`); the throttle pushes it along its heading, or brakes it when it opposes the way it rolls, \
          and the steering turns it as it rolls. It slides sideways only as much as its `grip` allows.",
    ),
    fields: &[
        opt(
            "power",
            Ty::Num { min: 0.0, max: 1_000.0 },
            Some("6"),
            "Speeding up at full throttle, metres a second each second.",
        ),
        opt(
            "brake",
            Ty::Num { min: 0.0, max: 1_000.0 },
            Some("12"),
            "Slowing down at full brake, metres a second each second.",
        ),
        opt("top", Ty::Num { min: 0.0, max: 1_000.0 }, Some("28"), "The fastest it goes forward, metres a second."),
        opt("reverse", Ty::Num { min: 0.0, max: 1_000.0 }, Some("6"), "The fastest it goes backward, metres a second."),
        opt(
            "steer",
            Ty::Num { min: 0.0, max: 3_600.0 },
            Some("32"),
            "Degrees it turns for each metre it rolls at full lock, slowly; at speed it turns less, as a car does.",
        ),
        opt(
            "grip",
            Ty::Num { min: 0.0, max: 1.0 },
            Some("0.2"),
            "The share of its sideways slide it loses each step: 1 never slides, 0 slides like ice.",
        ),
        opt(
            "drag",
            Ty::Num { min: 0.0, max: 100.0 },
            Some("0.15"),
            "The share of its speed it loses each second as it rolls.",
        ),
    ],
};

pub static TRIGGER: Spec = Spec {
    id: "trigger",
    title: "trigger",
    doc: cli_text(
        "Watches its own cell. Emits `on_enter` when the first actor (an entity with mover, patrol or wander) or \
          pushable arrives and `on_exit` when the last one leaves.",
    ),
    fields: &[
        opt("on_enter", Ty::Name, Some("\"pressed\""), "Signal emitted when the cell becomes occupied."),
        opt("on_exit", Ty::Name, Some("\"released\""), "Signal emitted when the cell becomes empty."),
        opt("only", Ty::Name, None, "Only this entity (by name) counts. Default: any actor."),
    ],
};

pub static LABEL: Spec = Spec {
    id: "label",
    title: "label",
    doc: cli_text(
        "Text drawn with rwgpu's built-in pixel font (printable ASCII; `\\n` starts a new line). `{name}` is \
          replaced by the entity's prop `name` every frame, so `text = \"Coins: {coins}/3\"` shows the current \
          count; `{{` and `}}` print braces. Each character is 6 × `scale` pixels wide (5 + 1 space) and lines are \
          10 × `scale` pixels apart; the text box is (6 × characters − 1) × scale wide and (10 × lines − 2) × scale \
          tall. In the world the box's bottom edge is centered on the entity's cell, like a sprite; with \
          `screen_pos` its top-left corner is at `screen_pos`. `offset` shifts it either way.",
    ),
    fields: &[
        req("text", Ty::Str, "The text, with `{prop}` placeholders."),
        opt("color", Ty::Color, Some("\"#ffffff\""), "Text color."),
        opt("scale", Ty::Int { min: 1, max: 8 }, Some("1"), "Pixel size of the font: 2 doubles it."),
        opt("offset", Ty::Vec2, Some("[0, 0]"), "Shift in pixels [right, down]."),
    ],
};

pub static CONNECT: Spec = Spec {
    id: "connect",
    title: "[[connect]]",
    doc: cli_text(
        "When `from` emits `signal`, apply `action` to `to` (or each of `actions`, in order), if every `when` \
          condition holds. Every entity emits `tapped` when tapped; triggers emit `on_enter`/`on_exit`; an entity \
          whose prop is changed by `add`/`set` (or whose `counts` change) emits `changed`; a spawned entity emits \
          `spawned`; when a `spawn` cannot be placed, the source of its signal emits `refused`. \
          `from = \"ground\"` listens to taps on ground cells that hit no entity (and to their refused spawns); \
          `from_prefab` listens to every entity made from a prefab, and `to = \"self\"` then targets the one \
          that emitted.",
    ),
    fields: &[
        opt(
            "from",
            Ty::Name,
            None,
            "Name of the emitting entity, or `ground` for taps on empty ground cells (signals `tapped`, and \
             `refused` when a spawn it started cannot be placed). Use exactly one of `from` and `from_prefab`.",
        ),
        opt(
            "from_prefab",
            Ty::Name,
            None,
            "Listen to every entity made from this prefab, placed in the scene (whatever keys it overrides) or \
             spawned later: `from_prefab = \"coin\"` instead of one [[connect]] per coin.",
        ),
        req("signal", Ty::Name, "Signal name, e.g. `pressed`, `released`, `tapped`, `changed`, `spawned`, `refused`."),
        F_CONNECT_TO,
        opt(
            "action",
            Ty::Enum(CONNECT_ACTIONS),
            None,
            "enable, disable or toggle the target; `add` a number to / `set` one of its props; or `spawn` a new copy \
             of `prefab` where the signal happened. Use exactly one of `action` and `actions`.",
        ),
        F_CONNECT_PROP,
        F_CONNECT_VALUE,
        F_CONNECT_PREFAB,
        F_CONNECT_COST,
        F_CONNECT_TURN,
        opt(
            "when",
            Ty::List(&CONDITION),
            None,
            "Conditions that must all hold when the signal arrives, or the action is skipped (logged as \
             `skipped`). They are checked once, before the first action. For OR, write one `[[connect]]` per \
             alternative. Item keys: `rwgpu explain condition`.",
        ),
        opt(
            "actions",
            Ty::List(&ACTION),
            None,
            "Several actions for the same signal and `when`, run in order: \
             `actions = [{ action = \"set\", to = \"town\", prop = \"tool\", value = \"tree\" }, \
             { action = \"set\", to = \"hint\", prop = \"msg\", value = \"\" }]`. Each item has the keys \
             `action`, `to`, `prop`, `value`, `prefab`, `cost` and `turn` (`rwgpu explain action`), which then cannot \
             be on the [[connect]] itself. If a `spawn` in the list cannot be placed, the actions after it do not run.",
        ),
    ],
};

pub static ACTION: Spec = Spec {
    id: "action",
    title: "connect action",
    doc: cli_text(
        "One item of a `[[connect]]` `actions` list: the same keys as a single-action [[connect]]. Items run in \
          order after the connection's `when` held (checked once, before the first). A `spawn` that cannot be \
          placed stops the rest of the list (logged as `skipped`), so \
          `[{ action = \"spawn\", prefab = \"house\" }, { action = \"add\", to = \"town\", prop = \"coins\", \
          value = -3 }]` pays only for a house that was placed.",
    ),
    fields: &[
        req("action", Ty::Enum(CONNECT_ACTIONS), ACTION_DOC),
        F_CONNECT_TO,
        F_CONNECT_PROP,
        F_CONNECT_VALUE,
        F_CONNECT_PREFAB,
        F_CONNECT_COST,
        F_CONNECT_TURN,
    ],
};

const ACTION_DOC: &str = "enable, disable or toggle the target; `add` a number to / `set` one of its props; or \
                          `spawn` a new copy of `prefab` where the signal happened.";
const F_CONNECT_TO: Field = opt(
    "to",
    Ty::Name,
    None,
    "Name of the target entity, or `self` for the entity that emitted (with `from_prefab`). Required for every \
     action except `spawn`.",
);
const F_CONNECT_PROP: Field =
    opt("prop", Ty::Name, None, "With `add`/`set`: the target's prop (declared in its `props`).");
const F_CONNECT_VALUE: Field = opt(
    "value",
    Ty::Scalar,
    None,
    "With `add`: the number to add (default 1; negative subtracts). With `set`: the new value (required), of the \
     prop's type.",
);
const F_CONNECT_PREFAB: Field = opt(
    "prefab",
    Ty::Name,
    None,
    "With `spawn`: the prefab to place. It goes on the tapped cell (`from = \"ground\"`) or the emitter's cell, \
     with its `footprint` toward +x and +y, if every covered cell is inside the ground, on terrain with \
     `build = true` and free: no enabled entity that is drawn there, solid, an actor or a trigger (data-only \
     entities with just props take up no space), and as the prefab's `place` says. Otherwise nothing is placed \
     (`blocked`, reason `edge`, `terrain`, `occupied` or `touching`) and the source of the signal (the ground, for ground taps) emits `refused` on that \
     cell, if a [[connect]] listens.",
);

const F_CONNECT_COST: Field = opt(
    "cost",
    Ty::Table(&COST),
    None,
    "With `spawn`: the price, paid from a prop only if the copy is placed: \
     `cost = { entity = \"town\", prop = \"coins\", amount = 3 }`. If the prop is below `amount`, nothing is \
     placed or paid (`blocked`, reason `funds`, checked before the cell) and the signal's source emits \
     `refused` with reason `funds`.",
);

const F_CONNECT_TURN: Field = opt(
    "turn",
    Ty::TurnOr(&TURN_FROM),
    None,
    "With `spawn`: the copy's `turn`. A quarter turn (`turn = 90`), or read from a prop when the copy is placed: \
     `turn = { entity = \"tool\", prop = \"facing\" }`. Its footprint is turned before the cells are checked. \
     Default: the prefab's own `turn`.",
);

pub static TURN_FROM: Spec = Spec {
    id: "turn",
    title: "spawn turn",
    doc: cli_text(
        "Where a `spawn` reads its copy's turn: the integer prop `prop` of `entity`, in degrees. Whole quarter \
          turns count and the number wraps: 90 to 179 is 90, 360 is 0, -90 is 270. So a Turn button is one \
          `add` of 90 to that prop.",
    ),
    fields: &[
        req("entity", Ty::Name, "The entity that holds the turn, by name (the chosen tool, a HUD)."),
        req("prop", Ty::Name, "Its integer prop, in degrees."),
    ],
};

pub static COST: Spec = Spec {
    id: "cost",
    title: "spawn cost",
    doc: cli_text(
        "The price of a `spawn`: `amount` is taken from `entity`'s number prop `prop` when the copy is placed. \
          Too little there and the spawn is refused with reason `funds` before the cell is checked; nothing is \
          paid for a placement that is refused for any reason. Paying changes the prop, so its owner emits \
          `changed`. Refunds are an `add` in the removal's `actions`.",
    ),
    fields: &[
        req("entity", Ty::Name, "The entity that pays, by name (a HUD or a hidden data entity)."),
        req("prop", Ty::Name, "Its number prop to pay from (not a `counts` prop)."),
        req("amount", ANY_NUM, "How much a copy costs (more than 0; an integer for an integer prop)."),
    ],
};

pub static CONDITION: Spec = Spec {
    id: "condition",
    title: "when condition",
    doc: cli_text(
        "One item of a `[[connect]]` `when` list, checked against the current state when the signal arrives. \
          Names an `entity` and exactly one of `occupied`, `enabled` or `prop`: \
          `{ entity = \"plate_b\", occupied = true }`, `{ entity = \"gate\", enabled = false }`, \
          `{ entity = \"hud\", prop = \"coins\", at_least = 3 }` (a `counts` prop counts copies: \
          `{ entity = \"job\", prop = \"houses\", at_least = 2 }`). On `signal = \"refused\"` only, \
          `{ reason = \"terrain\" }` (no entity) picks one reason.",
    ),
    fields: &[
        opt("entity", Ty::Name, None, "The entity to look at, by name. Required, except in a `reason` condition."),
        opt(
            "occupied",
            Ty::Bool,
            None,
            "true: an enabled actor or pushable is on the entity's cell right now (for a trigger: one its `only` \
             accepts). false: nothing is.",
        ),
        opt("enabled", Ty::Bool, None, "The entity's enabled state."),
        opt("prop", Ty::Name, None, "One of the entity's props, compared with `equals`, `at_least` and/or `at_most`."),
        opt("equals", Ty::Scalar, None, "With `prop`: the prop has exactly this value."),
        opt("at_least", ANY_NUM, None, "With `prop`: the number prop is ≥ this."),
        opt("at_most", ANY_NUM, None, "With `prop`: the number prop is ≤ this."),
        opt(
            "reason",
            Ty::Enum(REFUSE_REASONS),
            None,
            "Only with `signal = \"refused\"`, and alone: the spawn was refused for this reason (outside the ground, \
             a terrain it may not stand on, a taken cell, nothing beside it that its `place` asks for, or too \
             little to pay its `cost`).",
        ),
        opt(
            "missing",
            Ty::Name,
            None,
            "With `reason = \"touching\"`: the `touching` list that failed names this prefab or terrain, so \
             `{ reason = \"touching\", missing = \"river\" }` picks one rule of several.",
        ),
    ],
};

// ---------------------------------------------------------------------------
// Playtest file: tests/*.toml

pub static PLAYTEST_FILE: Spec = Spec {
    id: "playtest",
    title: "playtest file",
    doc: cli_text(
        "Scripted input plus expectations, run by `rwgpu test`. `run`, `shot` and `inspect` accept it as `--input`.",
    ),
    fields: &[
        opt("test", Ty::Table(&TEST), None, "Which scene, how long, which seed."),
        opt("input", Ty::Tables(&INPUT), None, "Scripted input, one `[[input]]` per event."),
        opt("expect", Ty::Tables(&EXPECT), None, "Checks on world state or the event log."),
        opt("shot", Ty::Tables(&SHOT), None, "Screenshots compared with reference images."),
    ],
};

pub static TEST: Spec = Spec {
    id: "playtest.test",
    title: "[test]",
    doc: cli_text("Playtest settings."),
    fields: &[
        opt("doc", Ty::Str, None, "What the playtest checks."),
        opt("scene", Ty::Path, None, "Scene to run. Default: the project's main_scene."),
        opt("frames", FRAMES, Some("300"), "Number of frames (steps) to run."),
        opt("seed", SEED, None, "Overrides the project and scene seed."),
    ],
};

pub static INPUT: Spec = Spec {
    id: "playtest.input",
    title: "[[input]]",
    doc: cli_text(
        "One input event. Use one of `press`, `hold`, `tap`, `tap_cell` or `camera`. Input at frame N is applied by \
          step N (the step from frame N to N+1). A `camera` move at frame N happens before that frame's taps.",
    ),
    fields: &[
        req("frame", FRAME, "Frame at which the input happens."),
        opt("press", Ty::Enum(ACTIONS), None, "Press and release an action within the frame."),
        opt("hold", Ty::Enum(ACTIONS), None, "Hold an action down for `for` frames."),
        opt("for", Ty::Int { min: 1, max: 1_000_000 }, Some("1"), "With `hold` or `tap`: number of frames to hold."),
        opt(
            "tap",
            Ty::Vec2,
            None,
            "Tap the screen at pixel [x, y]; hits the topmost enabled entity drawn there. Add `for` to hold the touch \
             across `for` frames (`held_taps`) and fire the tap on release (at `frame + for`), matching the players.",
        ),
        opt(
            "tap_cell",
            Ty::Cell,
            None,
            "Tap a visible tile or the ground at [x, y] after camera moves. E0405 if hidden.",
        ),
        opt(
            "camera",
            Ty::Table(&INPUT_CAMERA),
            None,
            "Move the camera: `{ turn = 90 }`, `{ zoom = 2 }`, `{ pan = [1, 0] }`, `{ view = \"perspective\" }`, or \
             several at once. What a later tap hits depends on it.",
        ),
    ],
};

pub static INPUT_CAMERA: Spec = Spec {
    id: "playtest.input.camera",
    title: "camera",
    doc: cli_text("One move of the camera, as a player would make it. The parts given are applied together."),
    fields: &[
        opt("view", Ty::Enum(CAMERA_VIEWS), None, "Switch to this view (`iso` or `perspective`)."),
        opt(
            "turn",
            Ty::Num { min: -360.0, max: 360.0 },
            Some("0"),
            "Turn by this many degrees about the vertical line through the camera's center.",
        ),
        opt(
            "zoom",
            Ty::Num { min: 0.1, max: 10.0 },
            Some("1.0"),
            "Multiply the zoom by this (it stays within 0.125–16).",
        ),
        opt(
            "pan",
            Ty::Vec2,
            Some("[0, 0]"),
            "Move the camera's center by this many cells [x, y]. It stops at the edge of the ground's cells (with no \
             ground, of what the world holds at the start): `rwgpu inspect` shows where, as the camera's `bound`.",
        ),
    ],
};

pub static EXPECT: Spec = Spec {
    id: "playtest.expect",
    title: "[[expect]]",
    doc: cli_text(
        "A check at `frame`. Entity state (`entity` with `pos`/`enabled`/`solid`/`props`/`text`), a count of \
          entities made from a prefab (`prefab` with `count`, optionally at `pos`), or the event log (`event`, \
          filtered by `entity`, `other`, `signal`, `reason`, `against`, counted with `at_least`/`at_most`). Events \
          are counted if they happened *before* `frame`: an event logged as `[N]` happened in step N and counts \
          from `frame = N + 1`. `entity` matches the event's subject and `other` its other party \
          (`rwgpu explain events` lists both for every kind).",
    ),
    fields: &[
        opt("frame", FRAME, None, "When to check. Default: the last frame."),
        opt("entity", Ty::Name, None, "Entity to check, by name."),
        opt(
            "pos",
            Ty::Pos,
            None,
            "Expected position: the entity's `pos`. With `prefab`, copies whose `pos` is this cell: the back corner \
             of the footprint as covered, the cell with the lowest x and y, at any turn.",
        ),
        opt(
            "at",
            Ty::Pos,
            None,
            "Expected place of a free thing, in metres, exactly: write what `rwgpu inspect` prints (the shortest \
             text that reads back as the same number).",
        ),
        opt("heading", ANY_NUM, None, "Expected heading of a free thing in degrees, exactly."),
        opt("enabled", Ty::Bool, None, "Expected enabled state."),
        opt("solid", Ty::Bool, None, "Expected solid state."),
        opt("props", Ty::Props, None, "Expected values of these props (others are ignored)."),
        opt(
            "props_at_least",
            Ty::Props,
            None,
            "Lower bounds on numeric props of `entity` (each actual value must be at least the bound).",
        ),
        opt(
            "props_at_most",
            Ty::Props,
            None,
            "Upper bounds on numeric props of `entity` (each actual value must be at most the bound).",
        ),
        opt(
            "speed_min",
            Ty::Num { min: 0.0, max: 1_000_000.0 },
            None,
            "Minimum ground speed of `entity`'s body in m/s.",
        ),
        opt(
            "speed_max",
            Ty::Num { min: 0.0, max: 1_000_000.0 },
            None,
            "Maximum ground speed of `entity`'s body in m/s.",
        ),
        opt("text", Ty::Str, None, "Expected label text as shown, with placeholders filled in (`\"Coins: 3/3\"`)."),
        opt(
            "prefab",
            Ty::Name,
            None,
            "Without `event`: count the enabled entities made from this prefab (placed or spawned), optionally only \
             those at `pos`, checked with `count` (at least one when absent). With `event`: only count events about \
             the prefab: its spawns, refused spawns (`blocked`) and skipped spawns, and events whose subject is a \
             copy of it (`event = \"skipped\", prefab = \"barn\"` = barn spawns stopped by a `when`).",
        ),
        opt(
            "count",
            Ty::Int { min: 0, max: 1_000_000 },
            None,
            "With `prefab`: exactly this many. `count = 0` with `pos` asserts nothing of that prefab stands there.",
        ),
        opt("event", Ty::Enum(EVENT_KINDS), None, "Count events of this kind that happened before `frame`."),
        opt(
            "other",
            Ty::Name,
            None,
            "With `event`: only events whose other party is this entity (the blocker of `blocked`, the actor of \
             `trigger`, the emitter of `action`).",
        ),
        opt("signal", Ty::Name, None, "With `event`: only count events about this signal."),
        opt(
            "reason",
            Ty::Enum(BLOCK_REASONS),
            None,
            "With `event = \"blocked\"`: only count refusals for this reason (e.g. `solid`, not `cooldown`; `push` = a \
             pushable could not be pushed; `terrain`/`occupied`/`edge` = a spawn could not be placed; `funds` = it \
             could not be paid for).",
        ),
        opt(
            "against",
            Ty::Enum(HIT_AGAINST),
            None,
            "With `event = \"hit\"`: only count hits against this kind of target (`thing`, `body`, `edge`, `building`, \
             `lamp`, `tree`, `traffic_car` or `traffic_person`).",
        ),
        opt(
            "changed",
            Ty::Bool,
            None,
            "With `event = \"action\"`: `true` counts only actions that really changed something (a door that \
             opened, a prop with a new value), `false` only those that changed nothing (`enable` on an enabled \
             entity, `set` to the same value). Without it, every time the connection fired counts.",
        ),
        opt(
            "at_least",
            Ty::Int { min: 0, max: 1_000_000 },
            Some("1"),
            "With `event`: minimum number of matching events (0 when only `at_most` is given).",
        ),
        opt(
            "at_most",
            Ty::Int { min: 0, max: 1_000_000 },
            None,
            "With `event`: maximum number of matching events. `at_most = 0` asserts it never happened.",
        ),
        opt(
            "sound",
            Ty::Str,
            None,
            "Check the sound list at `frame` for a sound with this `name` (optionally filtered by `entity`, checked \
             with `volume_min`/`volume_max`, `pitch_min`/`pitch_max` and `count`; ADR 0043).",
        ),
        opt("volume_min", Ty::Num { min: 0.0, max: 1.0 }, None, "With `sound`: minimum loudness (0..=1)."),
        opt("volume_max", Ty::Num { min: 0.0, max: 1.0 }, None, "With `sound`: maximum loudness (0..=1)."),
        opt("pitch_min", Ty::Num { min: 0.0, max: 16.0 }, None, "With `sound`: minimum pitch multiplier."),
        opt("pitch_max", Ty::Num { min: 0.0, max: 16.0 }, None, "With `sound`: maximum pitch multiplier."),
        opt(
            "music",
            Ty::Str,
            None,
            "Check the active background music track in the sound list at `frame` (empty string `\"\"` asserts none).",
        ),
        opt(
            "camera_center",
            Ty::Vec2,
            None,
            "Expected camera center `[x, y]` in world units at `frame` (within `camera_tol`, default 1.0).",
        ),
        opt(
            "camera_turn",
            ANY_NUM,
            None,
            "Expected camera turn angle in degrees at `frame` (wrapped mod 360, within `camera_tol`, default 1.0).",
        ),
        opt(
            "camera_tol",
            Ty::Num { min: 0.0, max: 10_000.0 },
            None,
            "Tolerance for `camera_center` (world units) and `camera_turn` (degrees). Default: 1.0.",
        ),
    ],
};

pub static SHOT: Spec = Spec {
    id: "playtest.shot",
    title: "[[shot]]",
    doc: cli_text(
        "Render a frame and compare it with a reference PNG. Create or refresh references with `rwgpu test --update-refs`.",
    ),
    fields: &[
        opt("frame", FRAME, None, "Frame to render. Default: the last frame."),
        req("reference", Ty::Path, "Reference PNG, relative to the project root (e.g. tests/refs/smoke.png)."),
        opt(
            "downsample",
            Ty::Int { min: 1, max: 4 },
            Some("1"),
            "Store a smaller reference PNG with the exact full-resolution image hash. Above 1, max_diff_pixels must be zero.",
        ),
        opt("max_diff_pixels", Ty::Int { min: 0, max: i64::MAX }, Some("0"), "Pixels allowed to differ."),
    ],
};

// ---------------------------------------------------------------------------
// A template's file: templates/NAME/template.toml (in the engine's repository)

pub static TEMPLATE_FILE: Spec = Spec {
    id: "template-file",
    title: "template.toml",
    doc: cli_text(
        "A template of the engine: the engine set up for one kind of game (ADR 0033). Its folder in the engine's \
         repository, templates/NAME, holds this file and the starter project `rwgpu new --template NAME` writes \
         (the folder `starter`). `rwgpu templates` lists the templates this rwgpu holds.",
    ),
    fields: &[req("template", Ty::Table(&TEMPLATE), "The template.")],
};

pub static TEMPLATE: Spec = Spec {
    id: "template",
    title: "[template]",
    doc: cli_text(
        "What the template is for, what it uses, what it is held to and what proves it. The parts of the engine: \
         `city` (road graph, zoning, traffic and coverage), `grid` (a world of cells: moves, plates, signals and spawns), `shapes` (tiles, blocks, sprites, labels and \
         `[[shape]]` models, drawn from a render list), `reference-renderer` (the CPU reference renderer: the same \
         pixels on every machine), `gpu-renderer` (the wgpu renderer, held to the reference), `native-player` (a \
         window: `rwgpu play`), `web-player` (the WebGPU web player), `cpu-web-player` (the CPU web player, \
         rwgpuengine_web.wasm) and `game-code` (systems in Rust at named places of the step, `rwgpu new --code`).",
    ),
    fields: &[
        req("name", Ty::Name, "The template's name: its folder's name, as `rwgpu new --template` takes it."),
        req("kind", Ty::Str, "The kind of game, in a few words."),
        opt("about", Ty::Str, None, "What games it is for and how they look, in a sentence or two."),
        req("parts", Ty::Words(TEMPLATE_PARTS), "The parts of the engine it uses."),
        req("budgets", Ty::Name, "Its table in the engine's budgets.toml, [template.NAME]."),
        req("reference_game", Ty::Str, "The example of the engine's repository that proves it."),
        opt(
            "bands",
            Ty::Size3 { max: 100_000.0 },
            None,
            "Streaming detail bands [near, full, far] in metres (strictly increasing) for districts of this template \
             (ADR 0039): full building detail within `near`, simplified buildings within `full`, bare volumes within \
             `far`. Beyond that, districts stop and city lots use simple boxes.",
        ),
    ],
};

/// Ordered fields in a .rwsave header. The journal follows as raw lines.
pub static SAVE: Spec = Spec {
    id: "save",
    title: "save",
    doc: cli_text(
        "A .rwsave checkpoint. One key and a space per line in the order below, then the input journal. The checksum covers all preceding fields and the journal.",
    ),
    fields: &[
        req("format", Ty::Str, "rwgpu-save format version, currently 1."),
        req("engine", Ty::Str, "Engine version that wrote the checkpoint."),
        req("game", Ty::Str, "Name of the registered game or data-only."),
        req("game_version", Ty::Str, "Version supplied by the game. Empty for data-only or unversioned games."),
        req("project", Ty::Str, "Fingerprint of the settings, scene, prefabs and chosen script."),
        req("scene", Ty::Path, "Scene in the project."),
        req("script", Ty::Str, "Playtest in the project, empty for a live game."),
        req("seed", Ty::Str, "Initial seed as sixteen hexadecimal digits."),
        req("frame", Ty::Int { min: 0, max: limits::SAVE_FRAMES.value as i64 }, "Next step to run."),
        req("state", Ty::Str, "World hash after the last completed step."),
        req("camera", Ty::Str, "Hash of the camera and follow offset."),
        req("checksum", Ty::Str, "FNV-1a 64 checksum to detect accidental corruption."),
    ],
};

/// Every spec, for `rwgpu explain`, docs and schema export.
pub static ALL_SPECS: &[&Spec] = &[
    &PROJECT_FILE,
    &PROJECT,
    &DISPLAY,
    &ISO,
    &SIM,
    &SCENE_FILE,
    &SCENE,
    &CAMERA,
    &GROUND,
    &TERRAIN,
    &DISTRICT,
    &ZONE,
    &POINT,
    &ROAD,
    &LOT,
    &TRAFFIC,
    &ENTITY,
    &CONNECT,
    &ACTION,
    &COST,
    &TURN_FROM,
    &CONDITION,
    &PREFAB_FILE,
    &PLACE,
    #[cfg(feature = "city")]
    &PREFAB_ROAD,
    &TILE,
    &BLOCK,
    &SHAPE,
    &LOOK,
    &GROUP,
    &PART,
    &SPRITE,
    &MOVER,
    &PATROL,
    &WANDER,
    &TRIGGER,
    &LABEL,
    &BODY,
    &DRIVE,
    &PLAYTEST_FILE,
    &TEST,
    &INPUT,
    &INPUT_CAMERA,
    &EXPECT,
    &SHOT,
    &TEMPLATE_FILE,
    &TEMPLATE,
    &SAVE,
];

/// File-level specs, exported as JSON Schemas.
pub static FILE_SPECS: &[&Spec] = &[&PROJECT_FILE, &SCENE_FILE, &PREFAB_FILE, &PLAYTEST_FILE];

/// Component specs (tables an entity can carry; `shape` is a list of them).
pub static COMPONENT_SPECS: &[&Spec] =
    &[&TILE, &BLOCK, &SHAPE, &SPRITE, &MOVER, &PATROL, &WANDER, &TRIGGER, &LABEL, &BODY, &DRIVE];

/// Find a spec by id or title (`sprite`, `entity`, `[ground]`, `ground`).
pub fn find_spec(name: &str) -> Option<&'static Spec> {
    let bare = name.trim_matches(['[', ']']);
    ALL_SPECS.iter().copied().find(|s| {
        s.id == name
            || s.title == name
            || s.title.trim_matches(['[', ']']) == bare
            || s.id.rsplit('.').next() == Some(bare)
    })
}

// ---------------------------------------------------------------------------
// Type descriptions

impl Ty {
    /// Plain-English description used in messages and docs.
    pub fn describe(&self) -> String {
        match self {
            Ty::Bool => "a boolean (true or false)".into(),
            Ty::Int { min, max } => describe_range("an integer", *min as f64, *max as f64, i64::MAX as f64),
            Ty::Num { min, max } => describe_range("a number", *min, *max, f64::MAX),
            Ty::Str => "a string".into(),
            Ty::Name => "a name (letters, digits, `_`, `-`, `/`)".into(),
            Ty::Path => "a project-relative file path like \"scenes/main.toml\"".into(),
            Ty::Color => "a hex color like \"#ff8800\"".into(),
            Ty::Enum(values) => {
                let list: Vec<String> = values.iter().map(|v| format!("\"{v}\"")).collect();
                format!("one of {}", list.join(", "))
            }
            Ty::Vec2 => "two numbers [x, y]".into(),
            Ty::Pos => "[x, y] or [x, y, z] numbers".into(),
            Ty::Size3 { max } => format!("three numbers [x, y, z], each above 0 and at most {max}"),
            Ty::Turn => "0, 90, 180 or 270".into(),
            Ty::TurnOr(spec) => format!("0, 90, 180 or 270, or a table ({})", spec.title),
            Ty::Cell => "two integers [x, y]".into(),
            Ty::Cells => "a list of cells like [[0, 0], [1, 0]]".into(),
            Ty::Props => "a table of simple values like { hp = 3 }".into(),
            Ty::Scalar => "a boolean, number or string".into(),
            Ty::Codes => "a list of warning codes like [\"W0201\"]".into(),
            Ty::Strs => "a list of strings like [\"ggw\", \"gww\"]".into(),
            Ty::Names(_) => "a list of names like [\"road\", \"bridge\"]".into(),
            Ty::Words(values) => {
                let list: Vec<String> = values.iter().map(|v| format!("\"{v}\"")).collect();
                format!("a list of words, each one of {}, none twice", list.join(", "))
            }
            Ty::Counts => "a table of prop names to prefab names like { houses = \"house\" }".into(),
            Ty::Table(spec) => format!("a table ({})", spec.title),
            Ty::Tables(spec) | Ty::TablesUpTo(spec, _) => format!("an array of tables ({})", spec.title),
            Ty::OneOrUpTo(spec, _) => format!("a table or a list of tables ({})", spec.title),
            Ty::List(spec) => format!("a list of inline tables like [{{ ... }}] ({})", spec.title),
            Ty::Points(_) => "a list of three or more corners like [[0, 0], [2, 0], [1, 1]]".into(),
            Ty::Sections(_) => "a list of two or more sections like [0, [0, 0], [1, 0], [0, 1]]".into(),
            Ty::Palettes(_) => "a list of palettes like [[\"#c03030\", \"#202020\"]]".into(),
        }
    }

    /// Short type label for reference tables.
    pub fn label(&self) -> String {
        match self {
            Ty::Bool => "bool".into(),
            Ty::Int { min, max } if *max >= 1_000_000 => format!("integer ≥ {min}"),
            Ty::Int { min, max } => format!("integer {min}–{max}"),
            Ty::Num { min, max } if *min <= f64::MIN && *max >= f64::MAX => "number".into(),
            Ty::Num { min, max } => format!("number {min}–{max}"),
            Ty::Str => "string".into(),
            Ty::Name => "name".into(),
            Ty::Path => "path".into(),
            Ty::Color => "color".into(),
            Ty::Enum(values) => values.join(" \\| "),
            Ty::Vec2 => "[x, y]".into(),
            Ty::Pos => "[x, y, z?]".into(),
            Ty::Size3 { .. } => "[x, y, z]".into(),
            Ty::Turn => "0 \\| 90 \\| 180 \\| 270".into(),
            Ty::TurnOr(spec) => format!("0 \\| 90 \\| 180 \\| 270 \\| table: {}", spec.id),
            Ty::Cell => "[x, y] int".into(),
            Ty::Cells => "[[x, y], ...]".into(),
            Ty::Props => "table".into(),
            Ty::Scalar => "bool \\| number \\| string".into(),
            Ty::Codes => "[\"W....\", ...]".into(),
            Ty::Strs | Ty::Names(_) => "[\"...\", ...]".into(),
            Ty::Words(values) => format!("[{}, ...]", values.join(" \\| ")),
            Ty::Counts => "table: prop = \"prefab\"".into(),
            Ty::Table(spec) => format!("table: {}", spec.id),
            Ty::Tables(spec) | Ty::TablesUpTo(spec, _) => format!("[[{}]]", spec.title.trim_matches(['[', ']'])),
            Ty::OneOrUpTo(spec, _) => format!("table: {} \\| [{{ {} }}, ...]", spec.id, spec.id),
            Ty::List(spec) => format!("[{{ {} }}, ...]", spec.id),
            Ty::Points(_) => "[[a, b], ...]".into(),
            Ty::Sections(_) => "[[x, [y, z], ...], ...]".into(),
            Ty::Palettes(_) => "[[color, ...], ...]".into(),
        }
    }
}

fn describe_range(base: &str, min: f64, max: f64, unbounded: f64) -> String {
    let fmt = |v: f64| {
        if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }
    };
    if min <= f64::MIN && max >= f64::MAX {
        base.to_string()
    } else if max >= unbounded {
        format!("{base} ≥ {}", fmt(min))
    } else {
        format!("{base} from {} to {}", fmt(min), fmt(max))
    }
}

// ---------------------------------------------------------------------------
// Validation

/// Validates parsed tables against specs, collecting diagnostics.
pub struct Checker<'a> {
    pub src: &'a SourceFile,
    pub diags: &'a mut Vec<Diagnostic>,
}

impl Checker<'_> {
    fn error(&mut self, d: Diagnostic) {
        self.diags.push(d);
    }

    /// A key or a name no longer than the limit (E0209 otherwise).
    fn short(&mut self, text: &str, span: Span, what: &str) -> bool {
        let max = limits::NAME_CHARS.value;
        if text.len() as u64 <= max {
            return true;
        }
        let n = text.chars().count();
        if n as u64 <= max {
            return true;
        }
        let start: String = text.chars().take(24).collect();
        self.error(
            Diagnostic::new(
                &codes::TOO_LARGE,
                format!("{what} `{start}...` is {n} characters long, more than a name or a key can have ({max})"),
            )
            .at(self.src, span)
            .hint("use a shorter one"),
        );
        false
    }

    /// Check every key of `t` against `spec`. Returns false if any error was
    /// reported. `span` locates the table itself (for missing keys).
    pub fn table(&mut self, t: &Table, spec: &Spec, span: Span) -> bool {
        let mut ok = true;
        for e in &t.entries {
            if !self.short(&e.key, e.key_span, "the key") {
                ok = false;
                continue;
            }
            match spec.field(&e.key) {
                None => {
                    ok = false;
                    let names = spec.fields.iter().map(|f| f.name);
                    let hint = did_you_mean(&e.key, names).unwrap_or_else(|| {
                        let all: Vec<&str> = spec.fields.iter().map(|f| f.name).collect();
                        format!("valid keys in {}: {}", spec.title, all.join(", "))
                    });
                    self.error(
                        Diagnostic::new(&codes::UNKNOWN_KEY, format!("unknown key `{}` in {}", e.key, spec.title))
                            .at(self.src, e.key_span)
                            .hint(hint),
                    );
                }
                Some(field) => ok &= self.value(&e.value, &field.ty, &e.key),
            }
        }
        for f in spec.fields.iter().filter(|f| f.required) {
            if !t.has(f.name) {
                ok = false;
                self.error(
                    Diagnostic::new(
                        &codes::MISSING_KEY,
                        format!("{} is missing required key `{}`", spec.title, f.name),
                    )
                    .at(self.src, span)
                    .hint(format!("add `{} = ...` ({}): {}", f.name, f.ty.describe(), f.doc)),
                );
            }
        }
        ok
    }

    /// Check one value. `label` names it in messages (e.g. `size`).
    pub fn value(&mut self, node: &Node, ty: &Ty, label: &str) -> bool {
        let wrong_type = |c: &mut Self| {
            c.error(
                Diagnostic::new(
                    &codes::WRONG_TYPE,
                    format!("`{label}` must be {}, found {} {}", ty.describe(), node.type_name(), node.preview()),
                )
                .at(c.src, node.span),
            );
            false
        };
        let invalid = |c: &mut Self, why: String, hint: Option<String>| {
            c.error(Diagnostic::new(&codes::INVALID_VALUE, why).at(c.src, node.span).maybe_hint(hint));
            false
        };
        match ty {
            Ty::Bool => node.as_bool().is_some() || wrong_type(self),
            Ty::Int { min, max } => match node.as_int() {
                None => wrong_type(self),
                Some(v) if v < *min || v > *max => {
                    invalid(self, format!("`{label}` must be {}, found {v}", ty.describe()), None)
                }
                Some(_) => true,
            },
            Ty::Num { min, max } => match node.as_num() {
                None => wrong_type(self),
                Some(v) if v < *min || v > *max || !v.is_finite() => {
                    invalid(self, format!("`{label}` must be {}, found {v}", ty.describe()), None)
                }
                Some(_) => true,
            },
            Ty::Str => node.as_str().is_some() || wrong_type(self),
            Ty::Name => match node.as_str() {
                None => wrong_type(self),
                Some(s) if !self.short(s, node.span, "the name") => false,
                Some(s) if s.is_empty() || !s.chars().all(|c| c.is_ascii_alphanumeric() || "_-/".contains(c)) => {
                    invalid(self, format!("`{label}` must be {}, found {s:?}", ty.describe()), None)
                }
                Some(_) => true,
            },
            Ty::Path => match node.as_str() {
                None => wrong_type(self),
                Some(s) if s.is_empty() || s.starts_with('/') || s.contains('\\') || s.contains(':') => invalid(
                    self,
                    format!("`{label}` must be {}, found {s:?}", ty.describe()),
                    Some("paths are relative to the project root and use `/`".into()),
                ),
                Some(_) => true,
            },
            Ty::Color => match node.as_str() {
                None => wrong_type(self),
                Some(s) if Rgba::parse_hex(s).is_none() => invalid(
                    self,
                    format!("`{label}` must be {}, found {s:?}", ty.describe()),
                    Some("use #rgb, #rrggbb or #rrggbbaa, for example \"#e0a030\"".into()),
                ),
                Some(_) => true,
            },
            Ty::Enum(values) => match node.as_str() {
                None => wrong_type(self),
                Some(s) if !values.contains(&s) => invalid(
                    self,
                    format!("`{label}` must be {}, found {s:?}", ty.describe()),
                    did_you_mean(s, values.iter().copied()),
                ),
                Some(_) => true,
            },
            Ty::Vec2 | Ty::Pos => match node.as_array() {
                Some(items)
                    if (items.len() == 2 || (items.len() == 3 && matches!(ty, Ty::Pos)))
                        && items.iter().all(|n| n.as_num().is_some_and(f64::is_finite)) =>
                {
                    true
                }
                _ => wrong_type(self),
            },
            Ty::Size3 { max } => match node.as_array() {
                Some(items @ [_, _, _]) if items.iter().all(|n| n.as_num().is_some()) => {
                    items.iter().all(|n| n.as_num().is_some_and(|v| v > 0.0 && v <= *max))
                        || invalid(self, format!("`{label}` must be {}, found {}", ty.describe(), node.preview()), None)
                }
                _ => wrong_type(self),
            },
            Ty::TurnOr(spec) if node.as_table().is_some() => self.value(node, &Ty::Table(spec), label),
            Ty::Turn | Ty::TurnOr(_) => match node.as_int() {
                None => wrong_type(self),
                Some(0 | 90 | 180 | 270) => true,
                Some(_) => {
                    invalid(self, format!("`{label}` must be {}, found {}", ty.describe(), node.preview()), None)
                }
            },
            Ty::Cell => match node.as_array() {
                Some([a, b]) if a.as_int().is_some() && b.as_int().is_some() => true,
                _ => wrong_type(self),
            },
            Ty::Cells => match node.as_array() {
                Some(items) if !items.is_empty() => {
                    let mut ok = true;
                    for item in items {
                        ok &= self.value(item, &Ty::Cell, label);
                    }
                    ok
                }
                _ => wrong_type(self),
            },
            Ty::Codes => match node.as_array() {
                None => wrong_type(self),
                Some(items) => {
                    let mut ok = true;
                    for item in items {
                        let Some(s) = item.as_str() else {
                            ok &= self.value(item, &Ty::Str, label);
                            continue;
                        };
                        let known =
                            codes::lookup(s).filter(|c| c.severity == rwgpuengine_core::diag::Severity::Warning);
                        if known.is_none() {
                            ok = false;
                            let warnings = codes::ALL
                                .iter()
                                .filter(|c| c.severity == rwgpuengine_core::diag::Severity::Warning)
                                .map(|c| c.code);
                            let hint = did_you_mean(s, warnings).unwrap_or_else(|| {
                                "only warning codes (W....) can be allowed; `rwgpu explain` lists them".into()
                            });
                            self.error(
                                Diagnostic::new(
                                    &codes::INVALID_VALUE,
                                    format!("`{label}` can only list warning codes; {s:?} is not one"),
                                )
                                .at(self.src, item.span)
                                .hint(hint),
                            );
                        }
                    }
                    ok
                }
            },
            Ty::Names(limit) if node.as_array().is_some_and(|a| a.len() as u64 > limit.value) => {
                let n = node.as_array().map_or(0, <[Node]>::len);
                self.error(
                    Diagnostic::new(
                        &codes::TOO_LARGE,
                        format!("this `{label}` list has {n} names, more than one list can have ({})", limit.value),
                    )
                    .at(self.src, node.span),
                );
                false
            }
            Ty::Strs | Ty::Names(_) => match node.as_array() {
                Some(items) if !items.is_empty() => {
                    let each = if matches!(ty, Ty::Names(_)) { &Ty::Name } else { &Ty::Str };
                    let mut ok = true;
                    for item in items {
                        ok &= self.value(item, each, label);
                    }
                    ok
                }
                _ => wrong_type(self),
            },
            Ty::Words(values) => match node.as_array() {
                Some(items) if !items.is_empty() => {
                    let mut ok = true;
                    for (i, item) in items.iter().enumerate() {
                        if !self.value(item, &Ty::Enum(values), label) {
                            ok = false;
                        } else if items[..i].iter().any(|seen| seen.as_str() == item.as_str()) {
                            let word = item.as_str().unwrap_or_default();
                            self.error(
                                Diagnostic::new(&codes::INVALID_VALUE, format!("`{label}` names {word:?} twice"))
                                    .at(self.src, item.span)
                                    .hint("name each one once"),
                            );
                            ok = false;
                        }
                    }
                    ok
                }
                _ => wrong_type(self),
            },
            Ty::Counts => match node.as_table() {
                None => wrong_type(self),
                Some(t) => {
                    let mut ok = true;
                    for e in &t.entries {
                        if !self.short(&e.key, e.key_span, "the key") {
                            ok = false;
                            continue;
                        }
                        ok &= self.value(&e.value, &Ty::Name, &format!("{label}.{}", e.key));
                    }
                    ok
                }
            },
            Ty::Props => match node.as_table() {
                None => wrong_type(self),
                Some(t) => {
                    let mut ok = true;
                    for e in &t.entries {
                        if !self.short(&e.key, e.key_span, "the key") {
                            ok = false;
                            continue;
                        }
                        if matches!(e.value.kind, NodeKind::Array(_) | NodeKind::Table(_)) {
                            ok = false;
                            self.error(
                                Diagnostic::new(
                                    &codes::WRONG_TYPE,
                                    format!(
                                        "`{label}.{}` must be a boolean, number or string, found {}",
                                        e.key,
                                        e.value.type_name()
                                    ),
                                )
                                .at(self.src, e.value.span),
                            );
                        }
                    }
                    ok
                }
            },
            Ty::Scalar => match node.kind {
                NodeKind::Array(_) | NodeKind::Table(_) => wrong_type(self),
                NodeKind::Float(f) if !f.is_finite() => {
                    invalid(self, format!("`{label}` must be a finite number, found {f}"), None)
                }
                _ => true,
            },
            Ty::Points(limit) | Ty::Sections(limit) | Ty::Palettes(limit) => {
                let Some(items) = node.as_array() else { return wrong_type(self) };
                let num = |n: &Node| n.as_num().is_some_and(f64::is_finite);
                let pair = |n: &Node| matches!(n.as_array(), Some([a, b]) if num(a) && num(b));
                // How many corners (or colors) each item has; `None` for an item of the wrong form.
                let counts: Option<Vec<usize>> = items
                    .iter()
                    .map(|i| match ty {
                        Ty::Points(_) => pair(i).then_some(1),
                        Ty::Sections(_) => match i.as_array()? {
                            [x, ring @ ..] if num(x) && ring.iter().all(pair) => Some(ring.len()),
                            _ => None,
                        },
                        _ => {
                            let colors = i.as_array()?;
                            colors.iter().all(|c| c.as_str().is_some()).then_some(colors.len())
                        }
                    })
                    .collect();
                let Some(counts) = counts else { return wrong_type(self) };
                let most = limit.get();
                let longest = counts.iter().copied().max().unwrap_or(0);
                let what = match ty {
                    Ty::Points(_) => "corners",
                    Ty::Sections(_) => "sections or corners in a section",
                    _ => "palettes or colors in a palette",
                };
                if items.len() > most || (!matches!(ty, Ty::Points(_)) && longest > most) {
                    self.error(
                        Diagnostic::new(
                            &codes::TOO_LARGE,
                            format!("this `{label}` has more {what} than a shape can have ({})", limit.value),
                        )
                        .at(self.src, node.span)
                        .hint("use fewer, or split the solid into two shapes"),
                    );
                    return false;
                }
                let even = counts.iter().all(|n| *n == counts[0]);
                let bad = match ty {
                    Ty::Points(_) => (items.len() < 3).then_some("three corners or more"),
                    Ty::Sections(_) => (items.len() < 2 || counts[0] < 3 || !even)
                        .then_some("two sections or more, each with as many corners, three or more"),
                    _ => (items.is_empty() || counts[0] == 0 || !even)
                        .then_some("one palette or more, each with as many colors"),
                };
                if let Some(bad) = bad {
                    return invalid(self, format!("`{label}` needs {bad}, found {}", node.preview()), None);
                }
                if let Ty::Palettes(_) = ty {
                    for c in items.iter().flat_map(|i| i.as_array().unwrap_or(&[])) {
                        let color = c.as_str().and_then(Rgba::parse_hex);
                        if color.is_none_or(|c| c.a < 255) {
                            self.error(
                                Diagnostic::new(
                                    &codes::INVALID_VALUE,
                                    format!("`{label}` holds {}, not a color a shape can have", c.preview()),
                                )
                                .at(self.src, c.span)
                                .hint("write each as \"#rrggbb\", with nothing see-through"),
                            );
                            return false;
                        }
                    }
                }
                true
            }
            Ty::Table(spec) => match node.as_table() {
                None => wrong_type(self),
                Some(t) => self.table(t, spec, node.span),
            },
            Ty::OneOrUpTo(spec, _) if node.as_table().is_some() => self.value(node, &Ty::Table(spec), label),
            Ty::Tables(spec) | Ty::List(spec) | Ty::TablesUpTo(spec, _) | Ty::OneOrUpTo(spec, _) => {
                match node.as_array() {
                    None => wrong_type(self),
                    Some(items) => {
                        let mut ok = true;
                        // Past a limit, nothing more of the list is read.
                        let (most, limit) = match ty {
                            Ty::TablesUpTo(_, limit) | Ty::OneOrUpTo(_, limit) => (limit.get(), Some(limit)),
                            _ => (usize::MAX, None),
                        };
                        if let (Some(over), Some(limit)) = (items.get(most), limit) {
                            ok = false;
                            self.error(
                                Diagnostic::new(
                                    &codes::TOO_LARGE,
                                    format!(
                                        "this `{label}` list has {} tables, more than one list can have ({})",
                                        items.len(),
                                        limit.value
                                    ),
                                )
                                .at(self.src, over.span)
                                .hint(if matches!(ty, Ty::OneOrUpTo(..)) {
                                    "every rule is checked at each spawn: join the rules that ask the same"
                                } else {
                                    "use fewer, larger shapes, or give some of them to a second entity"
                                }),
                            );
                        }
                        for item in items.iter().take(most) {
                            match item.as_table() {
                                Some(t) => ok &= self.table(t, spec, item.span),
                                None => ok &= self.value(item, &Ty::Table(spec), label),
                            }
                        }
                        ok
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Typed access with defaults

/// Reads a validated table, filling in defaults from the spec.
pub struct Fields<'a> {
    pub table: &'a Table,
    pub spec: &'static Spec,
}

impl<'a> Fields<'a> {
    pub fn new(table: &'a Table, spec: &'static Spec) -> Fields<'a> {
        Fields { table, spec }
    }

    /// The value, or the spec default parsed from its TOML literal.
    pub fn node(&self, key: &str) -> Option<Node> {
        if let Some(n) = self.table.get(key) {
            return Some(n.clone());
        }
        let field = self.spec.field(key).unwrap_or_else(|| panic!("{} has no field `{key}`", self.spec.id));
        field.default.map(default_node)
    }

    pub fn has(&self, key: &str) -> bool {
        self.table.has(key)
    }

    pub fn bool(&self, key: &str) -> bool {
        self.node(key).and_then(|n| n.as_bool()).unwrap_or(false)
    }

    pub fn int(&self, key: &str) -> i64 {
        self.opt_int(key).unwrap_or(0)
    }

    pub fn opt_int(&self, key: &str) -> Option<i64> {
        self.node(key).and_then(|n| n.as_int())
    }

    pub fn num(&self, key: &str) -> f64 {
        self.node(key).and_then(|n| n.as_num()).unwrap_or(0.0)
    }

    /// A number written here (no default).
    pub fn opt_num(&self, key: &str) -> Option<f64> {
        self.table.get(key).and_then(|n| n.as_num())
    }

    /// A point written here, in metres (no default).
    pub fn opt_point(&self, key: &str) -> Option<[f64; 3]> {
        self.table.get(key).and_then(node_point)
    }

    pub fn opt_str(&self, key: &str) -> Option<String> {
        self.node(key).and_then(|n| n.as_str().map(str::to_string))
    }

    pub fn str(&self, key: &str) -> String {
        self.opt_str(key).unwrap_or_default()
    }

    pub fn opt_color(&self, key: &str) -> Option<Rgba> {
        self.node(key).and_then(|n| n.as_str().and_then(Rgba::parse_hex))
    }

    pub fn color(&self, key: &str) -> Rgba {
        self.opt_color(key).unwrap_or(Rgba::WHITE)
    }

    pub fn opt_vec2(&self, key: &str) -> Option<[f32; 2]> {
        let n = self.node(key)?;
        let items = n.as_array()?;
        Some([items.first()?.as_num()? as f32, items.get(1)?.as_num()? as f32])
    }

    pub fn opt_vec2_f64(&self, key: &str) -> Option<[f64; 2]> {
        let n = self.node(key)?;
        let items = n.as_array()?;
        Some([items.first()?.as_num()?, items.get(1)?.as_num()?])
    }

    pub fn opt_size3_f64(&self, key: &str) -> Option<[f64; 3]> {
        let n = self.table.get(key)?;
        let items = n.as_array()?;
        Some([items.first()?.as_num()?, items.get(1)?.as_num()?, items.get(2)?.as_num()?])
    }

    pub fn vec2(&self, key: &str) -> [f32; 2] {
        self.opt_vec2(key).unwrap_or([0.0, 0.0])
    }

    pub fn opt_pos(&self, key: &str) -> Option<[f32; 3]> {
        let n = self.node(key)?;
        node_pos(&n)
    }

    pub fn opt_cell(&self, key: &str) -> Option<[i32; 2]> {
        self.table.get(key).and_then(node_cell)
    }

    pub fn cell(&self, key: &str) -> [i32; 2] {
        self.node(key).and_then(|n| node_cell(&n)).unwrap_or([0, 0])
    }

    /// A list of strings (missing or malformed items are skipped).
    pub fn strs(&self, key: &str) -> Vec<String> {
        self.node(key)
            .and_then(|n| {
                n.as_array().map(|items| items.iter().filter_map(|i| i.as_str().map(str::to_string)).collect())
            })
            .unwrap_or_default()
    }

    pub fn cells(&self, key: &str) -> Vec<[i32; 2]> {
        self.node(key)
            .and_then(|n| n.as_array().map(|items| items.iter().filter_map(node_cell).collect()))
            .unwrap_or_default()
    }

    pub fn table(&self, key: &str) -> Option<&'a Table> {
        self.table.table(key)
    }
}

/// `[x, y]` or `[x, y, z]` as a point in metres, each number the nearest
/// `f64` to its text (z defaults to 0).
pub fn node_point(n: &Node) -> Option<[f64; 3]> {
    let items = n.as_array()?;
    let x = items.first()?.as_num()?;
    let y = items.get(1)?.as_num()?;
    let z = items.get(2).and_then(Node::as_num).unwrap_or(0.0);
    // A point that is not one (NaN, infinite) was reported by its type: none.
    [x, y, z].iter().all(|v| v.is_finite()).then_some([x, y, z])
}

/// `[x, y]` or `[x, y, z]` as a position (z defaults to 0).
pub fn node_pos(n: &Node) -> Option<[f32; 3]> {
    let items = n.as_array()?;
    let x = items.first()?.as_num()? as f32;
    let y = items.get(1)?.as_num()? as f32;
    let z = items.get(2).and_then(Node::as_num).unwrap_or(0.0) as f32;
    Some([x, y, z])
}

pub fn node_cell(n: &Node) -> Option<[i32; 2]> {
    match n.as_array()? {
        [a, b] => Some([a.as_int()? as i32, b.as_int()? as i32]),
        _ => None,
    }
}

/// A default as a node. The registry's defaults are simple literals
/// (integers, decimals, booleans, strings without escapes, flat arrays of
/// those), read here without the TOML parser: decoding an entity reads
/// several, and parsing each took most of the time an entity took to load
/// (ADR 0028). Anything else is parsed as TOML. Only the values of default
/// nodes are read, never their spans.
fn default_node(literal: &str) -> Node {
    match literal_value(literal) {
        Some(kind) => Node { kind, span: Span::default() },
        None => parse_default(literal),
    }
}

/// A simple literal's value, or `None` for anything else.
fn literal_value(s: &str) -> Option<NodeKind> {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let items = inner.split(',').filter(|i| !i.trim().is_empty());
        let nodes: Option<Vec<Node>> =
            items.map(|i| Some(Node { kind: literal_value(i)?, span: Span::default() })).collect();
        return Some(NodeKind::Array(nodes?));
    }
    if let Some(text) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return (!text.contains(['"', '\\'])).then(|| NodeKind::Str(text.to_string()));
    }
    let number = |extra: u8| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'-' || b == extra);
    match s {
        "true" => Some(NodeKind::Bool(true)),
        "false" => Some(NodeKind::Bool(false)),
        _ if number(b'-') => s.parse().ok().map(NodeKind::Int),
        _ if number(b'.') => s.parse().ok().map(NodeKind::Float),
        _ => None,
    }
}

fn parse_default(literal: &str) -> Node {
    let src = SourceFile::new("<default>", format!("v = {literal}"));
    let t = parse_toml(&src).unwrap_or_else(|_| panic!("bad default literal {literal}"));
    t.get("v").cloned().expect("default value")
}

// ---------------------------------------------------------------------------
// JSON Schema export

/// JSON Schema (draft 2020-12) for a file-level spec. Editors such as VS Code
/// (Even Better TOML) use it for completion and inline errors.
pub fn json_schema(spec: &Spec) -> Json {
    let mut root = table_schema(spec);
    if let Json::Obj(entries) = &mut root {
        entries.insert(0, ("$schema".into(), "https://json-schema.org/draft/2020-12/schema".into()));
        entries.insert(1, ("$id".into(), format!("urn:rwgpuengine:schema:{}", spec.id).into()));
        entries.insert(2, ("title".into(), format!("rwgpu {}", spec.title).into()));
    }
    root
}

fn table_schema(spec: &Spec) -> Json {
    let mut props = Json::object();
    for f in spec.fields {
        let mut s = ty_schema(&f.ty);
        let mut desc = f.doc.to_string();
        if let Some(d) = f.default {
            desc.push_str(&format!(" Default: {d}."));
        }
        s.set("description", desc);
        props.set(f.name, s);
    }
    let required: Vec<Json> = spec.fields.iter().filter(|f| f.required).map(|f| Json::from(f.name)).collect();
    let mut j = Json::object().with("type", "object").with("description", spec.doc).with("properties", props);
    if !required.is_empty() {
        j.set("required", required);
    }
    j.with("additionalProperties", false)
}

#[cold]
#[inline(never)]
fn ty_schema(ty: &Ty) -> Json {
    let num_array = |item: &str, min: usize, max: usize| {
        Json::object()
            .with("type", "array")
            .with("items", Json::object().with("type", item))
            .with("minItems", min)
            .with("maxItems", max)
    };
    match ty {
        Ty::Bool => Json::object().with("type", "boolean"),
        Ty::Int { min, max } => Json::object().with("type", "integer").with("minimum", *min).with("maximum", *max),
        Ty::Num { min, max } if *min <= f64::MIN && *max >= f64::MAX => Json::object().with("type", "number"),
        Ty::Num { min, max } => Json::object().with("type", "number").with("minimum", *min).with("maximum", *max),
        Ty::Str | Ty::Path => Json::object().with("type", "string"),
        Ty::Name => Json::object().with("type", "string").with("pattern", "^[A-Za-z0-9_/-]+$"),
        Ty::Color => Json::object()
            .with("type", "string")
            .with("pattern", "^#([0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$"),
        Ty::Enum(values) => Json::object().with("enum", values.iter().map(|v| Json::from(*v)).collect::<Vec<_>>()),
        Ty::Vec2 => num_array("number", 2, 2),
        Ty::Pos => num_array("number", 2, 3),
        Ty::Size3 { max } => Json::object()
            .with("type", "array")
            .with("items", Json::object().with("type", "number").with("exclusiveMinimum", 0).with("maximum", *max))
            .with("minItems", 3)
            .with("maxItems", 3),
        Ty::Turn => Json::object().with("enum", vec![Json::from(0), 90.into(), 180.into(), 270.into()]),
        Ty::TurnOr(spec) => Json::object().with("anyOf", vec![ty_schema(&Ty::Turn), table_schema(spec)]),
        Ty::Cell => num_array("integer", 2, 2),
        Ty::Cells => Json::object().with("type", "array").with("items", num_array("integer", 2, 2)).with("minItems", 1),
        Ty::Codes => Json::object()
            .with("type", "array")
            .with("items", Json::object().with("type", "string").with("pattern", "^W[0-9]{4}$")),
        Ty::Strs => Json::object()
            .with("type", "array")
            .with("items", Json::object().with("type", "string"))
            .with("minItems", 1),
        Ty::Names(limit) => Json::object()
            .with("type", "array")
            .with("items", ty_schema(&Ty::Name))
            .with("minItems", 1)
            .with("maxItems", limit.value),
        Ty::Words(values) => Json::object()
            .with("type", "array")
            .with("items", ty_schema(&Ty::Enum(values)))
            .with("minItems", 1)
            .with("uniqueItems", true),
        Ty::Counts => Json::object()
            .with("type", "object")
            .with("additionalProperties", Json::object().with("type", "string").with("pattern", "^[A-Za-z0-9_/-]+$")),
        Ty::Props => Json::object().with("type", "object").with(
            "additionalProperties",
            Json::object()
                .with("type", vec![Json::from("boolean"), "integer".into(), "number".into(), "string".into()]),
        ),
        Ty::Scalar => Json::object().with("type", vec![Json::from("boolean"), "number".into(), "string".into()]),
        Ty::Table(spec) => table_schema(spec),
        Ty::Tables(spec) | Ty::List(spec) => Json::object().with("type", "array").with("items", table_schema(spec)),
        Ty::TablesUpTo(spec, limit) => {
            Json::object().with("type", "array").with("items", table_schema(spec)).with("maxItems", limit.value)
        }
        Ty::OneOrUpTo(spec, limit) => {
            Json::object().with("anyOf", vec![table_schema(spec), ty_schema(&Ty::TablesUpTo(spec, limit))])
        }
        Ty::Points(limit) => Json::object()
            .with("type", "array")
            .with("items", num_array("number", 2, 2))
            .with("minItems", 3)
            .with("maxItems", limit.value),
        Ty::Sections(limit) => Json::object()
            .with("type", "array")
            .with(
                "items",
                Json::object()
                    .with("type", "array")
                    .with("prefixItems", vec![Json::object().with("type", "number")])
                    .with("items", num_array("number", 2, 2))
                    .with("minItems", 4)
                    .with("maxItems", limit.value + 1),
            )
            .with("minItems", 2)
            .with("maxItems", limit.value),
        Ty::Palettes(limit) => Json::object()
            .with("type", "array")
            .with(
                "items",
                Json::object()
                    .with("type", "array")
                    .with("items", ty_schema(&Ty::Color))
                    .with("minItems", 1)
                    .with("maxItems", limit.value),
            )
            .with("minItems", 1)
            .with("maxItems", limit.value),
    }
}

// ---------------------------------------------------------------------------
// Markdown reference

/// A markdown section documenting one spec: doc text and a key table.
pub fn spec_markdown(spec: &Spec, heading: &str) -> String {
    let mut out = format!("{heading} `{}`\n\n{}\n\n", spec.title, spec.doc);
    if spec.fields.is_empty() {
        return out;
    }
    out.push_str("| key | type | default | meaning |\n|---|---|---|---|\n");
    for f in spec.fields {
        let default = match (f.required, f.default) {
            (true, _) => "**required**".to_string(),
            (false, Some(d)) => format!("`{d}`"),
            (false, None) => "—".to_string(),
        };
        out.push_str(&format!("| `{}` | {} | {} | {} |\n", f.name, f.ty.label(), default, f.doc.replace('|', "\\|")));
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(spec: &Spec, text: &str) -> Vec<Diagnostic> {
        let src = SourceFile::new("t.toml", text);
        let t = parse_toml(&src).unwrap();
        let mut diags = Vec::new();
        Checker { src: &src, diags: &mut diags }.table(&t, spec, Span::default());
        diags
    }

    #[test]
    fn every_default_is_valid_for_its_type() {
        for spec in ALL_SPECS {
            for f in spec.fields {
                if let Some(d) = f.default {
                    let node = parse_default(d);
                    let src = SourceFile::new("<default>", "");
                    let mut diags = Vec::new();
                    let ok = Checker { src: &src, diags: &mut diags }.value(&node, &f.ty, f.name);
                    assert!(ok, "default for {}.{} is invalid: {:?}", spec.id, f.name, diags);
                }
            }
        }
    }

    #[test]
    fn every_default_reads_as_toml_reads_it() {
        fn kind(n: &Node) -> String {
            match &n.kind {
                NodeKind::Array(items) => format!("[{}]", items.iter().map(kind).collect::<Vec<_>>().join(",")),
                k => format!("{k:?}"),
            }
        }
        for spec in ALL_SPECS {
            for f in spec.fields {
                if let Some(d) = f.default {
                    assert!(literal_value(d).is_some(), "default of {}.{} is not a simple literal", spec.id, f.name);
                    assert_eq!(kind(&default_node(d)), kind(&parse_default(d)), "default of {}.{}", spec.id, f.name);
                }
            }
        }
    }

    #[test]
    fn unknown_keys_suggest_the_closest() {
        let d = check(&ENTITY, "sprit = { color = \"#fff\" }");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "E0103");
        assert_eq!(d[0].hint.as_deref(), Some("did you mean `sprite`?"));
    }

    #[test]
    fn nested_component_errors_are_located() {
        let d = check(&ENTITY, "pos = [1, 2]\nsprite = { color = \"orange\" }\n");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "E0105");
        assert_eq!(d[0].line, Some(2));
    }

    #[test]
    fn wrong_types_and_missing_keys() {
        let d = check(&CONNECT, "from = 3\nto = \"gate\"\naction = \"disable\"\n");
        let codes: Vec<&str> = d.iter().map(|d| d.code).collect();
        assert_eq!(codes, vec!["E0102", "E0104"]);
    }

    #[test]
    fn enums_suggest_values() {
        let d = check(&CONNECT, "from = \"a\"\nsignal = \"s\"\nto = \"b\"\naction = \"disabel\"\n");
        assert_eq!(d[0].hint.as_deref(), Some("did you mean `disable`?"));
    }

    #[test]
    fn find_spec_by_name() {
        assert_eq!(find_spec("sprite").map(|s| s.id), Some("sprite"));
        assert_eq!(find_spec("[ground]").map(|s| s.id), Some("scene.ground"));
        assert_eq!(find_spec("ground").map(|s| s.id), Some("scene.ground"));
        assert_eq!(find_spec("connect").map(|s| s.id), Some("connect"));
        for name in ["district", "zone", "point", "road", "lot"] {
            assert_eq!(find_spec(name).map(|s| s.id), Some(name), "find_spec({name})");
        }
        assert_eq!(find_spec("[[lot]]").map(|s| s.id), Some("lot"));
    }

    #[test]
    fn json_schema_lists_required_keys() {
        let s = json_schema(&CONNECT);
        assert_eq!(s.pointer("required/0").and_then(Json::as_str), Some("signal"));
        assert_eq!(s.pointer("properties/action/enum/2").and_then(Json::as_str), Some("toggle"));
    }
}
