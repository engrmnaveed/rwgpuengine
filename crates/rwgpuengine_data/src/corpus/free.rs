//! Free places (ADR 0035): things that stand off the grid, at a point in
//! metres with a heading and a body. A group of its own: the groups of
//! `files.rs` are in `everything`, whose pin is older than free places.

use super::*;

/// Entities that stand free, or try to, appended to the base scene: (name, text).
pub(super) const FREE_SNIPS: &[(&str, &str)] = &[
    ("walker", "[[entity]]\nname = \"ann\"\nat = [2.5, 3.25]\nheading = 30\nradius = 0.3\nsprite = {}\n"),
    (
        "in-the-air",
        "[[entity]]\nname = \"kite\"\nat = [1.2, 0.4, 2.5]\nheading = -135.5\nfootprint = [2, 1]\nshape = [{ kind = \"box\", at = [0.25, 0.25, 0], size = [1.5, 0.5, 0.5] }]\nlabel = { text = \"kite\" }\n",
    ),
    ("defaults", "[[entity]]\nname = \"dot\"\nat = [0, 0]\n"),
    ("decimals", "[[entity]]\nname = \"tenth\"\nat = [0.1, 0.2, 0.3]\nheading = 0.1\nradius = 0.1\nsprite = {}\n"),
    ("with-pos", "[[entity]]\nname = \"both\"\nat = [1, 1]\npos = [1, 1]\nsprite = {}\n"),
    ("with-cells", "[[entity]]\nat = [1, 1]\ncells = [[0, 2], [1, 2]]\nsprite = {}\n"),
    (
        "cell-parts",
        "[[entity]]\nname = \"cart\"\nat = [1, 1]\nmover = {}\nsolid = true\nturn = 90\nblock = {}\n",
    ),
    ("trigger", "[[entity]]\nname = \"gate\"\nat = [1, 1]\ntrigger = { on_enter = \"in\" }\ntile = {}\n"),
    ("on-screen", "[[entity]]\nname = \"badge\"\nat = [1, 1]\nscreen_pos = [4, 4]\nlabel = { text = \"x\" }\n"),
    ("heading-on-cells", "[[entity]]\nname = \"rock\"\npos = [1, 2]\nheading = 45\nradius = 0.5\nblock = {}\n"),
    ("radius-on-cells", "[[entity]]\nname = \"pebble\"\npos = [1, 3]\nradius = 0.5\ntile = {}\n"),
    (
        "at-wrong",
        "[[entity]]\nname = \"a1\"\nat = [1]\n\n[[entity]]\nname = \"a2\"\nat = [1, 2, 3, 4]\n\n[[entity]]\nname = \"a3\"\nat = \"here\"\n\n[[entity]]\nname = \"a4\"\nat = [nan, 0]\n\n[[entity]]\nname = \"a5\"\nat = [1, \"y\"]\n",
    ),
    (
        "heading-wrong",
        "[[entity]]\nname = \"h1\"\nat = [1, 1]\nheading = \"north\"\n\n[[entity]]\nname = \"h2\"\nat = [1, 1]\nheading = 2e6\n\n[[entity]]\nname = \"h3\"\nat = [1, 1]\nheading = nan\n",
    ),
    (
        "radius-wrong",
        "[[entity]]\nname = \"r1\"\nat = [1, 1]\nradius = -1\n\n[[entity]]\nname = \"r2\"\nat = [1, 1]\nradius = \"big\"\n",
    ),
    ("too-far", "[[entity]]\nname = \"far\"\nat = [2e9, 0]\n\n[[entity]]\nname = \"inf\"\nat = [inf, 0]\n"),
    ("far-but-not-too-far", "[[entity]]\nname = \"outpost\"\nat = [1e9, -1e9]\nradius = 0\n"),
    ("unknown-key-hint", "[[entity]]\nat = [1, 1]\nhedding = 90\n"),
];

/// A free walker and its expectations, for playtests.
const WALKER: &str = "[[entity]]\nname = \"ann\"\nat = [2.5, 3.25]\nheading = 30\nsprite = {}\n";

pub(super) fn free_cases() -> Vec<Case> {
    let mut v = Vec::new();
    for (name, text) in FREE_SNIPS {
        v.push(case(format!("free/{name}"), scene_with(text)));
    }
    // Several at a time.
    let all: Vec<&str> = FREE_SNIPS.iter().map(|(_, t)| *t).collect();
    v.push(case("free/all", scene_with(&all.join("\n"))));
    // A prefab with a heading and a body, standing free where an entity puts it.
    let walker = "radius = 0.2\nheading = 90\nsprite = {}\n";
    let free = "[[entity]]\nname = \"ann\"\nprefab = \"walker\"\nat = [3.5, 1.5]\n\n[[entity]]\nname = \"bo\"\nprefab = \"walker\"\nat = [4, 1]\nheading = 180\n";
    let scene = format!("{}\n{free}", base_scene());
    v.push(case("free/prefab", with(&[("prefabs/walker.toml", walker), ("scenes/main.toml", &scene)])));
    // The same prefab on cells: its heading and body are a free thing's.
    let on_cells = format!("{}\n[[entity]]\nname = \"cy\"\nprefab = \"walker\"\npos = [1, 1]\n", base_scene());
    v.push(case("free/prefab-on-cells", with(&[("prefabs/walker.toml", walker), ("scenes/main.toml", &on_cells)])));
    // A prefab with a cell's rules, stood free.
    let cart = "mover = {}\nsprite = {}\n";
    let scene = format!("{}\n[[entity]]\nname = \"cart\"\nprefab = \"cart\"\nat = [1.5, 1.5]\n", base_scene());
    v.push(case("free/prefab-cell-parts", with(&[("prefabs/cart.toml", cart), ("scenes/main.toml", &scene)])));
    // A prefab file cannot say where a thing stands.
    let placed = "at = [1, 1]\nsprite = {}\n";
    let scene = format!("{}\n[[entity]]\nname = \"pin\"\nprefab = \"placed\"\npos = [1, 1]\n", base_scene());
    v.push(case("free/prefab-at", with(&[("prefabs/placed.toml", placed), ("scenes/main.toml", &scene)])));
    // Metres a cell.
    let scene = base_scene().replacen("seed = 4\n", "seed = 4\ncell = 2.5\n", 1);
    v.push(case("free/cell", with(&[("scenes/main.toml", &format!("{scene}\n{WALKER}"))])));
    for (name, value) in [("cell-zero", "0"), ("cell-negative", "-1"), ("cell-text", "\"big\""), ("cell-huge", "1e7")] {
        let scene = base_scene().replacen("seed = 4\n", &format!("seed = 4\ncell = {value}\n"), 1);
        v.push(case(format!("free/{name}"), with(&[("scenes/main.toml", &scene)])));
    }
    // A small cell makes a near point too far.
    let scene = base_scene().replacen("seed = 4\n", "seed = 4\ncell = 0.001\n", 1);
    v.push(case(
        "free/cell-small-too-far",
        with(&[("scenes/main.toml", &format!("{scene}\n[[entity]]\nname = \"far\"\nat = [2e6, 0]\n"))]),
    ));
    // Playtests that expect a free thing's place and heading, exactly.
    let scene = format!("{}\n{WALKER}", base_scene());
    let expect = "[test]\nframes = 2\n\n[[expect]]\nentity = \"ann\"\nat = [2.5, 3.25]\nheading = 30\n\n[[expect]]\nentity = \"ann\"\nat = [2.5, 3.25, 0]\nframe = 1\n";
    v.push(case("free/expect", with(&[("scenes/main.toml", &scene), ("tests/t.toml", expect)])));
    let wrong = "[test]\nframes = 2\n\n[[expect]]\nentity = \"ann\"\nat = [2.5]\n\n[[expect]]\nentity = \"ann\"\nheading = \"east\"\n\n[[expect]]\nentity = \"ann\"\nat = \"here\"\n";
    v.push(case("free/expect-wrong", with(&[("scenes/main.toml", &scene), ("tests/t.toml", wrong)])));
    v
}
