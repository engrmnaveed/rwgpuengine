//! Bodies on the ground plane (ADR 0038): free things the physics moves,
//! `body` and `drive`. A group of its own: the groups of `files.rs` are in
//! `everything`, whose pin is older than bodies. Bodies are the open-world
//! template's (ADR 0037): every case is a project of that template, but
//! `body/grid-builder`, which is the rule.

use super::*;

/// Entities with bodies, or that try to have them, appended to the base scene: (name, text).
pub(super) const BODY_SNIPS: &[(&str, &str)] = &[
    ("circle", "[[entity]]\nname = \"ann\"\nat = [2.5, 3.25]\nradius = 0.3\nbody = { mass = 80 }\nsprite = {}\n"),
    (
        "car",
        "[[entity]]\nname = \"cab\"\nat = [3, 1.5]\nheading = 30\nbody = { length = 4.4, width = 1.8, mass = 1200, bounce = 0.1 }\ndrive = { power = 5, brake = 10, top = 20, reverse = 4, steer = 30, grip = 0.5, drag = 0.2 }\n",
    ),
    ("defaults", "[[entity]]\nname = \"dot\"\nat = [1, 1]\nbody = {}\n"),
    ("drive-defaults", "[[entity]]\nname = \"kart\"\nat = [1, 4]\nbody = { length = 1.5, width = 1 }\ndrive = {}\n"),
    ("on-cells", "[[entity]]\nname = \"chest\"\npos = [1, 2]\nbody = {}\nblock = {}\n"),
    ("drive-on-cells", "[[entity]]\nname = \"tram\"\npos = [1, 3]\ndrive = {}\ntile = {}\n"),
    ("drive-without-body", "[[entity]]\nname = \"ghost\"\nat = [1, 1]\ndrive = { top = 9 }\n"),
    (
        "one-side",
        "[[entity]]\nname = \"plank\"\nat = [1, 1]\nbody = { length = 3 }\n\n[[entity]]\nname = \"slab\"\nat = [2, 2]\nbody = { width = 3 }\n",
    ),
    ("box-and-radius", "[[entity]]\nname = \"barrel\"\nat = [1, 1]\nradius = 0.4\nbody = { length = 1, width = 1 }\n"),
    (
        "values-wrong",
        "[[entity]]\nname = \"b1\"\nat = [1, 1]\nbody = { mass = 0 }\n\n[[entity]]\nname = \"b2\"\nat = [1, 1]\nbody = { bounce = 2 }\n\n[[entity]]\nname = \"b3\"\nat = [1, 1]\nbody = { length = -1, width = 1 }\n\n[[entity]]\nname = \"b4\"\nat = [1, 1]\nbody = {}\ndrive = { grip = 1.5, top = \"fast\" }\n",
    ),
    ("unknown-key-hint", "[[entity]]\nat = [1, 1]\nbody = { mas = 80 }\n"),
    ("not-a-table", "[[entity]]\nname = \"b5\"\nat = [1, 1]\nbody = 3\n"),
];

pub(super) fn body_cases() -> Vec<Case> {
    let mut v = Vec::new();
    for (name, text) in BODY_SNIPS {
        v.push(case(format!("body/{name}"), scene_with(text)));
    }
    // Several at a time.
    let all: Vec<&str> = BODY_SNIPS.iter().map(|(_, t)| *t).collect();
    v.push(case("body/all", scene_with(&all.join("\n"))));
    // A car prefab, free where an entity puts it, and on cells where another does.
    let car = "body = { length = 4.4, width = 1.8, mass = 1200 }\ndrive = {}\nsprite = {}\n";
    let free = "[[entity]]\nname = \"cab\"\nprefab = \"car\"\nat = [3, 1.5]\n";
    let scene = format!("{}\n{free}", base_scene());
    v.push(case("body/prefab", with(&[("prefabs/car.toml", car), ("scenes/main.toml", &scene)])));
    let on_cells = format!("{}\n[[entity]]\nname = \"parked\"\nprefab = \"car\"\npos = [1, 1]\n", base_scene());
    v.push(case("body/prefab-on-cells", with(&[("prefabs/car.toml", car), ("scenes/main.toml", &on_cells)])));
    // A playtest that counts what a body hit.
    let scene = format!("{}\n{free}", base_scene());
    let expect =
        "[test]\nframes = 60\n\n[[expect]]\nevent = \"hit\"\nentity = \"cab\"\nother = \"door\"\nat_most = 0\n";
    v.push(case(
        "body/expect-hit",
        with(&[("prefabs/car.toml", car), ("scenes/main.toml", &scene), ("tests/t.toml", expect)]),
    ));
    // A box reaches half its diagonal: past 7.5 cells it can touch more than 256.
    v.push(case(
        "limits/body-box",
        scene_with("[[entity]]\nname = \"bus\"\nat = [3.5, 2.5]\nbody = { length = 15, width = 3 }\n"),
    ));
    v.push(case(
        "limits/body-box-exactly",
        scene_with("[[entity]]\nname = \"bus\"\nat = [3.5, 2.5]\nbody = { length = 14.9, width = 1 }\n"),
    ));
    // Every case above in an open world, where bodies belong (ADR 0037).
    let mut v: Vec<Case> = v.into_iter().map(|c| Case { vfs: open_world(c.vfs), ..c }).collect();
    // A body in a project of the grid builder: E0105, its web module has no physics.
    v.push(case("body/grid-builder", scene_with(BODY_SNIPS[0].1)));
    v
}
