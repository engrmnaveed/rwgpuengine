//! The base project of the loader's oracle: a scene that uses most of the
//! formats and checks clean, and the ways a case changes it.

use super::*;

pub(super) const PROJECT: &str = "[project]\nname = \"corpus\"\n";

/// The base project made from the open-world template (ADR 0037): looks and
/// bodies are that template's.
pub(super) const OPEN_WORLD: &str = "[project]\nname = \"corpus\"\ntemplate = \"open-world\"\n";

/// The same files in a project of the open-world template.
pub(super) fn open_world(mut vfs: Vfs) -> Vfs {
    vfs.insert("rwgpu.toml", OPEN_WORLD);
    vfs
}

pub(super) const GROUND: &str = r##"[scene]
name = "corpus"
doc = "Every format the loader checks, with no problem in it."
seed = 4

[camera]
center = [4, 3]
turn = 30
zoom = 1.5

[ground]
map = ["gggggggg", "gggggggg", "ggggwwgg", "gggggggg", "ssgggggg", "gggggggg"]

[[terrain]]
char = "g"
name = "grass"

[[terrain]]
char = "w"
name = "water"
build = false

[[terrain]]
char = "s"
name = "sand"
color = "#d8c890"
alt_color = "#c8b880"
"##;

pub(super) const ENTITIES: &str = r##"
[[entity]]
name = "player"
pos = [0, 0]
sprite = { color = "#fc0", shape = "diamond", size = [20, 28], offset = [0, -2] }
mover = { step_frames = 4 }

[[entity]]
name = "plate"
pos = [1, 1]
tile = { color = "#c9b26b" }
trigger = {}

[[entity]]
name = "pad"
pos = [3, 1]
tile = {}
trigger = { on_enter = "on", on_exit = "off", only = "player" }

[[entity]]
name = "door"
prefab = "wall"
pos = [5, 1]
block = { color = "#a33", top = "#c55" }

[[entity]]
prefab = "wall"
cells = [[7, 0], [7, 1]]

[[entity]]
name = "crate"
pos = [2, 3, 0.5]
block = { color = "#a63", height = 0.5 }
pushable = true

[[entity]]
name = "guard"
pos = [6, 5]
sprite = {}
patrol = { path = [[6, 5], [7, 5]], mode = "pingpong", step_frames = 10 }

[[entity]]
name = "chick"
pos = [1, 5]
sprite = { shape = "circle" }
wander = { step_frames = 20, area = [[2, 5], [0, 4]] }

[[entity]]
name = "hud"
screen_pos = [8, 8]
label = { text = "Coins: {coins} {mode} {{ok}}", scale = 2, color = "#fff", offset = [1, 1] }
props = { coins = 0, mode = "play", rate = 0.5, on = false }

[[entity]]
name = "town"
props = { coins = 10 }

[[entity]]
name = "job"
counts = { houses = "house" }

[[entity]]
name = "hint"
props = { msg = "" }

[[entity]]
prefab = "house"
pos = [4, 3]

[[entity]]
name = "spare"
prefab = "coin"
pos = [6, 2]
enabled = false

[[connect]]
from = "plate"
signal = "pressed"
to = "door"
action = "disable"
when = [{ entity = "pad", occupied = false }]

[[connect]]
from = "pad"
signal = "on"
to = "hud"
action = "add"
prop = "coins"

[[connect]]
from = "ground"
signal = "tapped"
action = "spawn"
prefab = "house"
cost = { entity = "town", prop = "coins", amount = 3 }

[[connect]]
from_prefab = "house"
signal = "tapped"
to = "self"
action = "disable"

[[connect]]
from = "hud"
signal = "changed"
to = "hint"
action = "set"
prop = "msg"
value = "rich"
when = [{ entity = "hud", prop = "coins", at_least = 3 }, { entity = "door", enabled = false }]

[[connect]]
from = "ground"
signal = "refused"
actions = [{ action = "set", to = "hint", prop = "msg", value = "no room" }, { action = "add", to = "hud", prop = "rate", value = 1 }]
when = [{ reason = "occupied" }]
"##;

pub(super) const BASE_TEST: &str = r#"[test]
doc = "The player takes one step."
frames = 60
seed = 9

[[input]]
frame = 1
press = "right"

[[input]]
frame = 5
hold = "down"
for = 8

[[input]]
frame = 20
tap = [320, 200]

[[input]]
frame = 21
camera = { turn = 90, zoom = 2, pan = [1, 0], view = "perspective" }

[[expect]]
entity = "player"
pos = [1, 0]
frame = 2

[[expect]]
event = "moved"
entity = "player"
at_least = 1

[[expect]]
prefab = "house"
count = 1

[[shot]]
frame = 30
reference = "tests/refs/base.png"
max_diff_pixels = 4
"#;

pub(super) const WALL: &str = "doc = \"A wall.\"\nblock = { color = \"#888\" }\nsolid = true\n";
pub(super) const HOUSE: &str = "footprint = [2, 2]\nblock = { color = \"#eee\", top = \"#c33\" }\nsolid = true\n";
pub(super) const COIN: &str =
    "sprite = { color = \"#fd0\", size = [12, 12] }\ntrigger = { on_enter = \"collected\", only = \"player\" }\n";
pub(super) const HUT: &str = "block = { color = \"#a85\", height = 0.8 }\nsolid = true\n";

pub(super) fn base_scene() -> String {
    format!("{GROUND}{ENTITIES}")
}

/// The base project with `files` added or replaced.
pub(super) fn with(files: &[(&str, &str)]) -> Vfs {
    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", PROJECT);
    vfs.insert("scenes/main.toml", base_scene());
    vfs.insert("tests/base.toml", BASE_TEST);
    for (path, text) in [
        ("prefabs/wall.toml", WALL),
        ("prefabs/house.toml", HOUSE),
        ("prefabs/coin.toml", COIN),
        ("prefabs/hut.toml", HUT),
    ] {
        vfs.insert(path, text);
    }
    for (path, text) in files {
        vfs.insert(*path, *text);
    }
    vfs
}

/// The base project with `extra` at the end of its scene.
pub(super) fn scene_with(extra: &str) -> Vfs {
    let scene = format!("{}\n{extra}", base_scene());
    with(&[("scenes/main.toml", &scene)])
}

/// Only these files.
pub(super) fn bare(files: &[(&str, &str)]) -> Vfs {
    let mut vfs = Vfs::new();
    for (path, text) in files {
        vfs.insert(*path, *text);
    }
    vfs
}

/// A project of one scene with nothing else.
pub(super) fn bare_scene(text: &str) -> Vfs {
    bare(&[("rwgpu.toml", PROJECT), ("scenes/main.toml", text)])
}
