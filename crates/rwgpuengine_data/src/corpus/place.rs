//! Placement by terrain and by neighbours (ADR 0031): a prefab's `place`,
//! the names it gives checked against each scene that spawns it, and the
//! `missing` condition. A group of its own, like the shapes.

use super::*;

/// A spawn of `dock` when the plate is pressed.
const SPAWN_DOCK: &str = "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"dock\"\n";

/// A dock on the water by grass or a house, with no problem in it.
const DOCK: &str = "block = { color = \"#864\" }\nplace = { on = [\"water\"], touching = [\"grass\", \"house\"] }\n";

/// (name, prefabs/dock.toml, what is added to the base scene).
pub(super) const PLACE_CASES: &[(&str, &str, &str)] = &[
    ("ok", DOCK, SPAWN_DOCK),
    ("list", "tile = {}\nplace = [{ touching = [\"house\"] }, { touching = [\"water\"] }]\n", SPAWN_DOCK),
    (
        "sections",
        "tile = {}\n\n[[place]]\ntouching = [\"house\"]\n\n[[place]]\non = [\"sand\", \"grass\"]\n",
        SPAWN_DOCK,
    ),
    ("only-on", "tile = {}\nplace = { on = [\"sand\"] }\n", SPAWN_DOCK),
    ("empty-table", "tile = {}\nplace = {}\n", SPAWN_DOCK),
    ("on-unknown-hint", "tile = {}\nplace = { on = [\"watr\"] }\n", SPAWN_DOCK),
    ("on-unknown-no-hint", "tile = {}\nplace = { on = [\"lava\"] }\n", SPAWN_DOCK),
    ("touching-unknown-hint", "tile = {}\nplace = { touching = [\"hous\"] }\n", SPAWN_DOCK),
    ("touching-unknown-no-hint", "tile = {}\nplace = { touching = [\"zeppelin\"] }\n", SPAWN_DOCK),
    ("touching-a-prefab-with-no-copy", "tile = {}\nplace = { touching = [\"hut\"] }\n", SPAWN_DOCK),
    (
        "several-unknown",
        "tile = {}\nplace = [{ on = [\"lava\", \"sand\", \"mud\"], touching = [\"zeppelin\"] }, { touching = [\"hous\", \"water\"] }]\n",
        SPAWN_DOCK,
    ),
    (
        "spawned-twice",
        "tile = {}\nplace = { on = [\"lava\"] }\n",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"dock\"\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\nactions = [{ action = \"spawn\", prefab = \"dock\" }]\n",
    ),
    (
        "not-spawned",
        "tile = {}\nplace = { on = [\"lava\"], touching = [\"zeppelin\"] }\n",
        "[[entity]]\nprefab = \"dock\"\npos = [6, 3]\n",
    ),
    (
        "from-prefab",
        "tile = {}\nplace = { on = [\"lava\"] }\n",
        "[[connect]]\nfrom_prefab = \"dock\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"disable\"\n",
    ),
    ("empty-lists", "tile = {}\nplace = { on = [], touching = [] }\n", SPAWN_DOCK),
    ("not-names", "tile = {}\nplace = { on = [\"wa ter\"], touching = [3, \"house\"] }\n", SPAWN_DOCK),
    ("wrong-type", "tile = {}\nplace = 3\n", SPAWN_DOCK),
    ("wrong-type-string", "tile = {}\nplace = \"water\"\n", SPAWN_DOCK),
    ("wrong-type-items", "tile = {}\nplace = [3, { on = [\"water\"] }]\n", SPAWN_DOCK),
    ("wrong-type-lists", "tile = {}\nplace = { on = \"water\", touching = { house = 1 } }\n", SPAWN_DOCK),
    ("unknown-key", "tile = {}\nplace = { onn = [\"water\"], nearby = [\"house\"] }\n", SPAWN_DOCK),
    ("in-an-entity", DOCK, "[[entity]]\nname = \"pier\"\npos = [4, 2]\nplace = { on = [\"water\"] }\n"),
    (
        "missing",
        DOCK,
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"dock\"\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"refused\"\nto = \"hint\"\naction = \"set\"\nprop = \"msg\"\nvalue = \"by a house\"\nwhen = [{ reason = \"touching\", missing = \"house\" }]\n",
    ),
    (
        "missing-alone",
        DOCK,
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"dock\"\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"refused\"\nto = \"hint\"\naction = \"set\"\nprop = \"msg\"\nvalue = \"x\"\nwhen = [{ missing = \"house\" }]\n",
    ),
    (
        "missing-other-reason",
        DOCK,
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"dock\"\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"refused\"\nto = \"hint\"\naction = \"set\"\nprop = \"msg\"\nvalue = \"x\"\nwhen = [{ reason = \"terrain\", missing = \"house\" }]\n",
    ),
    (
        "missing-never-hint",
        DOCK,
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"dock\"\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"refused\"\nto = \"hint\"\naction = \"set\"\nprop = \"msg\"\nvalue = \"x\"\nwhen = [{ reason = \"touching\", missing = \"hous\" }]\n",
    ),
    (
        "missing-never-no-hint",
        DOCK,
        "[[connect]]\nfrom = \"ground\"\nsignal = \"refused\"\nto = \"hint\"\naction = \"set\"\nprop = \"msg\"\nvalue = \"x\"\nwhen = [{ reason = \"touching\", missing = \"zeppelin\" }]\n",
    ),
    (
        "missing-not-refused",
        DOCK,
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\nwhen = [{ reason = \"touching\", missing = \"house\" }]\n",
    ),
    (
        "missing-with-an-entity",
        DOCK,
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"dock\"\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"refused\"\nto = \"hint\"\naction = \"set\"\nprop = \"msg\"\nvalue = \"x\"\nwhen = [{ reason = \"touching\", missing = \"house\", entity = \"hud\" }]\n",
    ),
    (
        "missing-not-a-name",
        DOCK,
        "[[connect]]\nfrom = \"ground\"\nsignal = \"refused\"\nto = \"hint\"\naction = \"set\"\nprop = \"msg\"\nvalue = \"x\"\nwhen = [{ reason = \"touching\", missing = 3 }]\n",
    ),
];

pub(super) fn place_cases() -> Vec<Case> {
    let mut v = Vec::new();
    for (name, dock, extra) in PLACE_CASES {
        let scene = format!("{}\n{extra}", base_scene());
        v.push(case(format!("place/{name}"), with(&[("prefabs/dock.toml", dock), ("scenes/main.toml", &scene)])));
    }
    // Several at a time: one prefab file each, every spawn in one scene.
    let mut all = with(&[]);
    let mut scene = base_scene();
    for (i, (name, dock, _)) in PLACE_CASES.iter().enumerate().filter(|(_, (n, _, _))| !n.starts_with("missing")) {
        let p = format!("dock{i:02}");
        all.insert(format!("prefabs/{p}.toml"), *dock);
        let _ = write!(scene, "\n# {name}\n{}", SPAWN_DOCK.replace("\"dock\"", &format!("\"{p}\"")));
    }
    all.insert("scenes/main.toml", scene);
    v.push(case("place/all", all));
    // Terrains are the scene's: one prefab, spawned by a scene with a river
    // and by one without, and by one with plain ground.
    let bridge = "tile = {}\nplace = { on = [\"river\"], touching = [\"road\", \"bridge\"] }\n";
    let river = "[ground]\nmap = [\"g~g\"]\n\n[[terrain]]\nchar = \"g\"\nname = \"grass\"\n\n[[terrain]]\nchar = \"~\"\nname = \"river\"\nbuild = false\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"bridge\"\n";
    let spawn = "\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"bridge\"\n";
    v.push(case(
        "place/terrains-of-each-scene",
        bare(&[
            ("rwgpu.toml", PROJECT),
            ("prefabs/bridge.toml", bridge),
            ("prefabs/road.toml", "tile = {}\n"),
            ("scenes/main.toml", river),
            (
                "scenes/dry.toml",
                &format!("[ground]\nmap = [\"gg\"]\n\n[[terrain]]\nchar = \"g\"\nname = \"grass\"\n{spawn}"),
            ),
            ("scenes/plain.toml", &format!("[ground]\nsize = [3, 3]\n{spawn}")),
            ("scenes/none.toml", spawn),
        ]),
    ));
    v.push(case(
        "place/plain-ground",
        bare(&[
            ("rwgpu.toml", PROJECT),
            ("prefabs/shed.toml", "tile = {}\nplace = { on = [\"ground\"], touching = [\"ground\"] }\n"),
            ("scenes/main.toml", "[ground]\nsize = [3, 3]\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"shed\"\n"),
        ]),
    ));
    v
}
