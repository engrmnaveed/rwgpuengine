//! Shape lists and quarter turns (ADR 0029). Groups of their own: the groups
//! of `files.rs` are in `everything`, whose pin is older than shapes.

use super::*;

/// A house of three shapes with no problem in it.
pub(super) const HOUSE_SHAPES: &str = "footprint = [2, 2]\n\n[[shape]]\nkind = \"box\"\nsize = [2, 2, 1.5]\ncolor = \"#b5651d\"\n\n[[shape]]\nkind = \"roof\"\nat = [0, 0, 1.5]\nsize = [2, 2, 0.8]\ncolor = \"#8b2f2f\"\n\n[[shape]]\nkind = \"box\"\nat = [0.25, 0.25, 1.5]\nsize = [0.25, 0.25, 1]\ncolor = \"#555555\"\n";

/// Entities with shape lists, appended to the base scene: (name, text).
pub(super) const SHAPE_SNIPS: &[(&str, &str)] = &[
    (
        "house",
        "[[entity]]\nname = \"home\"\npos = [0, 2]\nfootprint = [2, 2]\n\n[[entity.shape]]\nkind = \"box\"\nsize = [2, 2, 1.5]\n\n[[entity.shape]]\nkind = \"roof\"\nat = [0, 0, 1.5]\nsize = [2, 2, 0.8]\ncolor = \"#8b2f2f\"\nturn = 90\n",
    ),
    (
        "every-kind",
        "[[entity]]\nname = \"kit\"\npos = [0, 2]\nfootprint = [3, 2]\nshape = [{ kind = \"box\", size = [1, 1, 1] }, { kind = \"roof\", at = [1, 0], size = [1, 1, 0.5], turn = 0 }, { kind = \"wedge\", at = [2, 0], size = [1, 1, 0.5], turn = 270 }, { kind = \"cylinder\", at = [0, 1, 0], size = [1, 1, 2], color = \"#ccc\" }, { kind = \"cone\", at = [1.25, 1.25, 0.5], size = [0.5, 0.5, 1], turn = 180 }]\n",
    ),
    ("empty-list", "[[entity]]\nname = \"bare\"\npos = [0, 2]\nshape = []\n"),
    ("kind-hint", "[[entity]]\npos = [0, 2]\nshape = [{ kind = \"cilinder\", size = [1, 1, 1] }]\n"),
    (
        "kind-no-hint",
        "[[entity]]\npos = [0, 2]\nshape = [{ kind = \"prism\", size = [1, 1, 1] }, { kind = 3, size = [1, 1, 1] }]\n",
    ),
    ("required-missing", "[[entity]]\npos = [0, 2]\nshape = [{ size = [1, 1, 1] }, { kind = \"box\" }, {}]\n"),
    (
        "size-wrong",
        "[[entity]]\npos = [0, 2]\nshape = [{ kind = \"box\", size = [1, 1] }, { kind = \"box\", size = [1, 0, 1] }, { kind = \"box\", size = [1, 1, 64.5] }, { kind = \"box\", size = \"big\" }, { kind = \"box\", size = [1, -1, 1] }, { kind = \"box\", size = [1, \"a\", 1] }, { kind = \"box\", size = [1, 1, 64] }]\n",
    ),
    (
        "at-wrong",
        "[[entity]]\npos = [0, 2]\nshape = [{ kind = \"box\", at = [1], size = [1, 1, 1] }, { kind = \"box\", at = [0, 0, 0, 0], size = [1, 1, 1] }, { kind = \"box\", at = [nan, 0], size = [1, 1, 1] }]\n",
    ),
    (
        "turn-wrong",
        "[[entity]]\npos = [0, 2]\nshape = [{ kind = \"roof\", size = [1, 1, 1], turn = 45 }, { kind = \"roof\", size = [1, 1, 1], turn = \"90\" }, { kind = \"roof\", size = [1, 1, 1], turn = 360 }, { kind = \"roof\", size = [1, 1, 1], turn = -90 }, { kind = \"roof\", size = [1, 1, 1], turn = 90.0 }]\n",
    ),
    (
        "color-wrong",
        "[[entity]]\nname = \"glass\"\npos = [0, 2]\nshape = [{ kind = \"box\", size = [1, 1, 1], color = \"#ff000080\" }, { kind = \"box\", at = [0, 0, 1], size = [1, 1, 1], color = \"red\" }, { kind = \"cone\", at = [0, 0, 2], size = [1, 1, 1], color = \"#abc8\" }]\n",
    ),
    (
        "unknown-key-hint",
        "[[entity]]\npos = [0, 2]\nshape = [{ kind = \"box\", size = [1, 1, 1], colour = \"#fff\" }]\n",
    ),
    ("unknown-key-no-hint", "[[entity]]\npos = [0, 2]\nshape = [{ kind = \"box\", size = [1, 1, 1], zzzzzzzz = 1 }]\n"),
    (
        "not-tables",
        "[[entity]]\nname = \"a\"\npos = [0, 2]\nshape = [1, \"box\"]\n\n[[entity]]\nname = \"b\"\npos = [1, 2]\nshape = \"box\"\n",
    ),
    (
        "outside",
        "[[entity]]\nname = \"wide\"\npos = [0, 2]\nshape = [{ kind = \"box\", size = [1.5, 1, 1] }, { kind = \"box\", at = [0, -0.25, 1], size = [1, 1, 1] }, { kind = \"cone\", at = [0.25, 0.25, 2], size = [0.5, 0.5, 1] }, { kind = \"box\", at = [0.1, 0.3, 3], size = [0.9, 0.7, 1] }]\n",
    ),
    (
        "outside-allowed",
        "[[entity]]\nname = \"eaves\"\npos = [0, 2]\nallow = [\"W0208\"]\nshape = [{ kind = \"box\", size = [1, 1, 1] }, { kind = \"roof\", at = [-0.125, -0.125, 1], size = [1.25, 1.25, 0.5] }]\n",
    ),
    (
        "one-plane",
        "[[entity]]\nname = \"flush\"\npos = [0, 2]\nfootprint = [2, 2]\nshape = [{ kind = \"box\", size = [2, 2, 1] }, { kind = \"box\", at = [1.5, 0.5, 0.5], size = [0.5, 0.5, 2] }, { kind = \"wedge\", at = [0.5, 1.5, 0], size = [1, 0.5, 0.5], turn = 90 }, { kind = \"roof\", at = [0, 0.5, 0.25], size = [1, 1, 0.5] }, { kind = \"wedge\", at = [0.5, 0, 0.5], size = [1, 0.5, 1], turn = 90 }]\n",
    ),
    (
        "one-plane-allowed",
        "[[entity]]\nname = \"flush2\"\npos = [0, 2]\nallow = [\"w0209\"]\nshape = [{ kind = \"box\", size = [1, 1, 1] }, { kind = \"box\", at = [0.5, 0.25, 0.5], size = [0.5, 0.5, 2] }]\n",
    ),
    (
        "planes-apart",
        "[[entity]]\nname = \"fine\"\npos = [0, 2]\nfootprint = [2, 2]\nshape = [{ kind = \"box\", size = [1, 2, 1] }, { kind = \"roof\", at = [0, 0, 1], size = [1, 2, 0.5], turn = 90 }, { kind = \"box\", at = [1, 0, 0], size = [1, 1, 2] }, { kind = \"box\", at = [1, 1, 0], size = [1, 1, 0.5] }, { kind = \"cylinder\", at = [1, 1, 0.5], size = [1, 1, 1] }, { kind = \"wedge\", at = [1, 0, 2], size = [1, 1, 0.5], turn = 180 }]\n",
    ),
    (
        "both-warnings",
        "[[entity]]\nname = \"odd\"\npos = [0, 2]\nshape = [{ kind = \"box\", size = [1, 1, 1] }, { kind = \"box\", at = [0.5, 0, 0.5], size = [1, 0.5, 1] }]\n",
    ),
    (
        "on-screen",
        "[[entity]]\nname = \"icon\"\nscreen_pos = [4, 4]\nshape = [{ kind = \"box\", size = [1, 1, 1] }]\nlabel = { text = \"x\" }\n",
    ),
    (
        "cells-checked-once",
        "[[entity]]\ncells = [[0, 2], [1, 2], [0, 3]]\nshape = [{ kind = \"box\", size = [2, 1, 1] }]\n",
    ),
    (
        "with-block",
        "[[entity]]\nname = \"post\"\npos = [0, 2]\nblock = { height = 0.5 }\nshape = [{ kind = \"cylinder\", at = [0.25, 0.25, 0.5], size = [0.5, 0.5, 1] }]\n",
    ),
];

/// Shape lists in prefab files, and what uses them.
pub(super) fn shape_cases() -> Vec<Case> {
    let mut v = Vec::new();
    for (name, text) in SHAPE_SNIPS {
        v.push(case(format!("shape/{name}"), scene_with(text)));
    }
    let all: Vec<&str> = SHAPE_SNIPS.iter().map(|(_, t)| *t).collect();
    v.push(case("shape/all", scene_with(&all.join("\n"))));
    let homes = "[[entity]]\nprefab = \"home\"\npos = [0, 2]\n\n[[entity]]\nname = \"second\"\nprefab = \"home\"\npos = [6, 3]\n";
    let scene = |extra: &str| format!("{}\n{extra}", base_scene());
    v.push(case("shape/prefab", with(&[("prefabs/home.toml", HOUSE_SHAPES), ("scenes/main.toml", &scene(homes))])));
    // A prefab's list is checked in the prefab's file, once, however many use it (or none).
    let odd = "footprint = [2, 1]\n\n[[shape]]\nkind = \"box\"\nsize = [2, 1, 1]\n\n[[shape]]\nkind = \"box\"\nat = [1.5, 0.25, 0.5]\nsize = [0.5, 0.5, 1]\n\n[[shape]]\nkind = \"cone\"\nat = [0, 0.5, 1]\nsize = [1, 1, 1]\n";
    v.push(case("shape/prefab-warnings", with(&[("prefabs/home.toml", odd), ("scenes/main.toml", &scene(homes))])));
    v.push(case("shape/prefab-warnings-unused", with(&[("prefabs/home.toml", odd)])));
    let allowed = format!("allow = [\"W0208\", \"W0209\"]\n{odd}");
    v.push(case(
        "shape/prefab-warnings-allowed",
        with(&[("prefabs/home.toml", &allowed), ("scenes/main.toml", &scene(homes))]),
    ));
    // An entity's `allow` does not reach into its prefab's file.
    let entity_allows = "[[entity]]\nprefab = \"home\"\npos = [0, 2]\nallow = [\"W0208\", \"W0209\"]\n";
    v.push(case(
        "shape/prefab-warnings-entity-allow",
        with(&[("prefabs/home.toml", odd), ("scenes/main.toml", &scene(entity_allows))]),
    ));
    let glass = "[[shape]]\nkind = \"box\"\nsize = [1, 1, 1]\ncolor = \"#ffffff80\"\n";
    v.push(case(
        "shape/prefab-see-through",
        with(&[("prefabs/home.toml", glass), ("scenes/main.toml", &scene(homes))]),
    ));
    let invalid = "[[shape]]\nkind = \"sphere\"\nsize = [1, 1]\nsides = 8\n";
    v.push(case("shape/prefab-invalid", with(&[("prefabs/home.toml", invalid), ("scenes/main.toml", &scene(homes))])));
    // Its prefab's list against its own footprint, and a list of its own in place of the prefab's.
    let smaller = "[[entity]]\nname = \"squeezed\"\nprefab = \"home\"\npos = [0, 2]\nfootprint = [1, 2]\n\n[[entity]]\nname = \"roomy\"\nprefab = \"home\"\npos = [6, 3]\nfootprint = [2, 3]\n";
    v.push(case(
        "shape/prefab-own-footprint",
        with(&[("prefabs/home.toml", HOUSE_SHAPES), ("scenes/main.toml", &scene(smaller))]),
    ));
    let own = "[[entity]]\nname = \"shed\"\nprefab = \"home\"\npos = [0, 2]\nshape = [{ kind = \"box\", size = [2, 2.5, 1] }]\n\n[[entity]]\nname = \"lot\"\nprefab = \"home\"\npos = [6, 3]\nshape = []\n";
    v.push(case(
        "shape/prefab-own-list",
        with(&[("prefabs/home.toml", HOUSE_SHAPES), ("scenes/main.toml", &scene(own))]),
    ));
    // A shaped prefab that is spawned, and one that connections listen to.
    let spawned = "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"home\"\n\n[[connect]]\nfrom_prefab = \"home\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"disable\"\n";
    v.push(case(
        "shape/prefab-spawned",
        with(&[("prefabs/home.toml", HOUSE_SHAPES), ("scenes/main.toml", &scene(spawned))]),
    ));
    v.push(case(
        "shape/prefab-spawned-warnings",
        with(&[("prefabs/home.toml", odd), ("scenes/main.toml", &scene(spawned))]),
    ));
    v
}

// ---------------------------------------------------------------------------
// Quarter turns (ADR 0029): `turn` on an entity and on a `spawn`. A group of
// its own, like the shapes.

/// Entities and [[connect]] tables with `turn`, appended to the base scene.
pub(super) const TURN_SNIPS: &[(&str, &str)] = &[
    ("entity", "[[entity]]\nname = \"shed\"\npos = [0, 2]\nfootprint = [2, 1]\nturn = 90\nblock = {}\n"),
    (
        "every-turn",
        "[[entity]]\nname = \"a\"\npos = [0, 2]\nturn = 0\ntile = {}\n\n[[entity]]\nname = \"b\"\npos = [1, 2]\nturn = 90\ntile = {}\n\n[[entity]]\nname = \"c\"\npos = [3, 2]\nturn = 180\nfootprint = [1, 2]\nshape = [{ kind = \"wedge\", size = [1, 2, 1] }]\n\n[[entity]]\nname = \"d\"\npos = [0, 5]\nturn = 270\nfootprint = [1, 2]\nshape = [{ kind = \"roof\", size = [1, 2, 1] }]\n",
    ),
    (
        "wrong",
        "[[entity]]\nname = \"wa\"\npos = [0, 2]\nturn = 45\n\n[[entity]]\nname = \"wb\"\npos = [0, 2]\nturn = \"90\"\n\n[[entity]]\nname = \"wc\"\npos = [0, 2]\nturn = 360\n\n[[entity]]\nname = \"wd\"\npos = [0, 2]\nturn = -90\n\n[[entity]]\nname = \"we\"\npos = [0, 2]\nturn = 1\n\n[[entity]]\nname = \"wf\"\npos = [0, 2]\nturn = 90.0\n",
    ),
    (
        "outside-ground",
        "[[entity]]\nname = \"out\"\npos = [6, 4]\nfootprint = [1, 3]\nturn = 90\ntile = {}\n\n[[entity]]\nname = \"in\"\npos = [7, 3]\nfootprint = [3, 1]\nturn = 270\ntile = {}\n",
    ),
    (
        "solid-overlap",
        "[[entity]]\nname = \"gate\"\npos = [7, 0]\nfootprint = [2, 1]\nturn = 90\nblock = {}\nsolid = true\n\n[[entity]]\nname = \"clear\"\npos = [6, 0]\nfootprint = [1, 2]\nturn = 0\nblock = {}\nsolid = true\n",
    ),
    ("on-screen", "[[entity]]\nname = \"sign\"\nscreen_pos = [4, 4]\nturn = 180\nlabel = { text = \"x\" }\n"),
    ("mover", "[[entity]]\nname = \"cart\"\npos = [0, 2]\nturn = 270\nsprite = {}\nwander = {}\n"),
    (
        "footprint-mover",
        "[[entity]]\nname = \"big\"\npos = [0, 2]\nfootprint = [2, 1]\nturn = 90\nmover = {}\nsprite = {}\n",
    ),
    (
        "shapes-in-the-footprint-as-written",
        "[[entity]]\nname = \"fits\"\npos = [0, 2]\nfootprint = [2, 1]\nturn = 90\nshape = [{ kind = \"box\", size = [2, 1, 1] }]\n\n[[entity]]\nname = \"across\"\npos = [3, 2]\nfootprint = [2, 1]\nturn = 90\nshape = [{ kind = \"box\", size = [1, 2, 1] }]\n",
    ),
    ("cells", "[[entity]]\ncells = [[0, 2], [0, 4]]\nfootprint = [2, 1]\nturn = 90\ntile = {}\n"),
    (
        "spawn-fixed",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = 270\n",
    ),
    (
        "spawn-prop",
        "[[entity]]\nname = \"tool\"\nprops = { facing = 0 }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"tool\", prop = \"facing\" }\n",
    ),
    (
        "spawn-prop-unknown-entity",
        "[[entity]]\nname = \"tool\"\nprops = { facing = 0 }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"tol\", prop = \"facing\" }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"zeppelin\", prop = \"facing\" }\n",
    ),
    (
        "spawn-prop-unknown-prop",
        "[[entity]]\nname = \"tool\"\nprops = { facing = 0 }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"tool\", prop = \"facin\" }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"hint\", prop = \"zzz\" }\n",
    ),
    (
        "spawn-prop-not-integer",
        "[[entity]]\nname = \"tool\"\nprops = { facing = \"north\", half = 0.5, on = true }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"tool\", prop = \"facing\" }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"tool\", prop = \"half\" }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"tool\", prop = \"on\" }\n",
    ),
    (
        "spawn-prop-a-count",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"job\", prop = \"houses\" }\n",
    ),
    (
        "spawn-wrong",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = 45\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = \"90\"\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"town\" }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = { entity = \"town\", prop = \"coins\", by = 90 }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"\nturn = [90]\n",
    ),
    (
        "not-a-spawn",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\nturn = 90\n",
    ),
    (
        "beside-actions",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nturn = 90\nactions = [{ action = \"spawn\", prefab = \"house\" }]\n",
    ),
    (
        "in-actions",
        "[[entity]]\nname = \"tool\"\nprops = { facing = 90 }\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\nactions = [{ action = \"spawn\", prefab = \"house\", turn = { entity = \"tool\", prop = \"facing\" }, cost = { entity = \"town\", prop = \"coins\", amount = 2 } }, { action = \"add\", to = \"tool\", prop = \"facing\", value = 90 }]\n",
    ),
];

pub(super) fn turn_cases() -> Vec<Case> {
    let mut v = Vec::new();
    for (name, text) in TURN_SNIPS {
        v.push(case(format!("turn/{name}"), scene_with(text)));
    }
    // Several at a time; the two snippets that name `tool` twice are left to their own cases.
    let all: Vec<&str> = TURN_SNIPS
        .iter()
        .filter(|(n, _)| !n.starts_with("spawn-prop-") && *n != "in-actions")
        .map(|(_, t)| *t)
        .collect();
    v.push(case("turn/all", scene_with(&all.join("\n"))));
    // A prefab that is turned as it is written, and entities that turn it back or further.
    let shed = "footprint = [3, 1]\nturn = 90\nblock = {}\nsolid = true\n";
    let sheds = "[[entity]]\nname = \"upright\"\nprefab = \"shed\"\npos = [0, 2]\n\n[[entity]]\nname = \"flat\"\nprefab = \"shed\"\npos = [3, 5]\nturn = 0\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"shed\"\n";
    let scene = format!("{}\n{sheds}", base_scene());
    v.push(case("turn/prefab", with(&[("prefabs/shed.toml", shed), ("scenes/main.toml", &scene)])));
    let wrong = "footprint = [3, 1]\nturn = 30\nblock = {}\n";
    v.push(case("turn/prefab-wrong", with(&[("prefabs/shed.toml", wrong), ("scenes/main.toml", &scene)])));
    v
}
