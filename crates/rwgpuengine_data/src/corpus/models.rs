//! Models as text, extended (ADR 0036): the new kinds, angles, mirrors,
//! repeats, groups, parts and palettes, and their problems.

use super::*;

/// Entities with shape lists of ADR 0036, appended to the base scene: (name, text).
pub(super) const MODEL_SNIPS: &[(&str, &str)] = &[
    (
        "kinds",
        "[[entity]]\nname = \"kit\"\npos = [0, 2]\nfootprint = [4, 2]\nshape = [{ kind = \"sphere\", size = [1, 1, 1] }, { kind = \"capsule\", at = [1, 0, 0], size = [0.5, 0.5, 1.5] }, { kind = \"cone\", at = [2, 0, 0], size = [1, 1, 1], top = 0.4 }, { kind = \"prism\", at = [3, 0, 0], outline = [[0, 0], [1, 0], [0.5, 1]], depth = 0.5 }, { kind = \"loft\", at = [0, 1, 0], sections = [[0, [0, 0], [1, 0], [1, 0.5], [0, 0.5]], [2, [0.25, 0], [0.75, 0], [0.75, 1], [0.25, 1]]] }]\n",
    ),
    (
        "angles",
        "[[entity]]\nname = \"wheel\"\npos = [0, 2]\nfootprint = [2, 2]\nshape = [{ kind = \"cylinder\", at = [0.5, 0.5, 0], size = [1, 1, 0.25], angle = 90, axis = \"x\" }, { kind = \"box\", at = [0.25, 0.25, 1], size = [1, 0.5, 0.25], angle = 30 }, { kind = \"box\", at = [0.25, 0.25, 1.5], size = [1, 0.5, 0.25], angle = 400 }, { kind = \"box\", at = [0.25, 0.25, 2], size = [1, 0.5, 0.25], axis = \"w\" }]\n",
    ),
    (
        "outline-wrong",
        "[[entity]]\npos = [0, 2]\nfootprint = [2, 2]\nshape = [{ kind = \"prism\", outline = [[0, 0], [1, 1], [1, 0], [0, 1]] }, { kind = \"prism\", outline = [[0, 0], [0.5, 0], [1, 0]] }, { kind = \"prism\", outline = [[0, 0], [1, 0]] }, { kind = \"prism\", outline = [[1, 0], [0, 0], [0, 1]] }, { kind = \"box\", size = [1, 1, 1], outline = [[0, 0], [1, 0], [0, 1]] }, { kind = \"box\", size = [1, 1, 1], depth = 1 }, { kind = \"prism\", size = [1, 1, 1] }, { kind = \"box\", size = [1, 1, 1], top = 0.5 }]\n",
    ),
    (
        "sections-wrong",
        "[[entity]]\npos = [0, 2]\nfootprint = [2, 2]\nshape = [{ kind = \"loft\", sections = [[0, [0, 0], [1, 0], [0, 1]]] }, { kind = \"loft\", sections = [[0, [0, 0], [1, 0], [0, 1]], [1, [0, 0], [1, 0], [1, 1], [0, 1]]] }, { kind = \"loft\", sections = [[1, [0, 0], [1, 0], [0, 1]], [0, [0, 0], [1, 0], [0, 1]]] }, { kind = \"loft\", sections = [[0, [0, 0], [1, 0], [0, 1]], [1, [0, 0], [0, 1], [1, 0]]] }, { kind = \"loft\" }]\n",
    ),
    (
        "mirror-and-repeat",
        "[[entity]]\nname = \"fence\"\npos = [0, 2]\nfootprint = [4, 2]\nshape = [{ kind = \"box\", at = [0.1, 0.1, 0], size = [0.1, 0.1, 1], repeat = 8, step = [0.5, 0, 0], mirror = \"y\" }, { kind = \"loft\", at = [0, 1, 1], sections = [[0, [0, 0], [0.5, 0], [0.5, 0.2], [0, 0.2]], [4, [0, 0], [0.4, 0], [0.4, 0.2], [0, 0.2]]], mirror = \"y\" }]\n",
    ),
    (
        "mirror-outside",
        "[[entity]]\nname = \"wing\"\npos = [0, 2]\nfootprint = [2, 1]\nshape = [{ kind = \"box\", at = [-0.25, 0, 0], size = [1, 1, 1], mirror = \"x\" }, { kind = \"box\", at = [0.5, 0.25, 1], size = [1, 0.5, 0.5], angle = 45 }]\n",
    ),
    (
        "group",
        "[[entity]]\nname = \"house\"\npos = [0, 2]\nfootprint = [3, 2]\nshape = [{ kind = \"box\", size = [3, 2, 2] }, { group = \"window\", at = [0.25, -0.05, 0.5], repeat = 3, step = [1, 0, 0] }, { group = \"window\", at = [0.25, 1.95, 0.5], repeat = 3, step = [1, 0, 0] }]\n\n[[entity.group]]\nname = \"window\"\nshape = [{ kind = \"box\", size = [0.5, 0.1, 0.6], color = \"#203040\", glass = true }, { kind = \"box\", at = [-0.05, -0.02, -0.05], size = [0.6, 0.06, 0.05] }]\n",
    ),
    (
        "group-unknown",
        "[[entity]]\npos = [0, 2]\nshape = [{ group = \"windw\" }]\n\n[[entity.group]]\nname = \"window\"\nshape = [{ kind = \"box\", size = [0.5, 0.1, 0.6] }]\n",
    ),
    (
        "group-in-itself",
        "[[entity]]\npos = [0, 2]\nshape = [{ group = \"echo\" }]\n\n[[entity.group]]\nname = \"echo\"\nshape = [{ kind = \"box\", size = [0.5, 0.5, 0.5] }, { group = \"echo\", at = [0, 0, 0.5] }]\n",
    ),
    (
        "parts",
        "[[entity]]\nname = \"doll\"\npos = [0, 2]\nshape = [{ kind = \"box\", at = [0.3, 0.3, 0.5], size = [0.4, 0.4, 0.5] }, { kind = \"box\", at = [0.3, 0.3, 0], size = [0.15, 0.15, 0.5], part = \"leg\" }, { kind = \"box\", at = [0.3, 0.3, 0], size = [0.15, 0.15, 0.25], part = \"shin\" }]\n\n[[entity.part]]\nname = \"leg\"\npivot = [0.4, 0.4, 0.5]\n\n[[entity.part]]\nname = \"shin\"\nparent = \"leg\"\npivot = [0.4, 0.4, 0.25]\naxis = \"y\"\n",
    ),
    (
        "parts-wrong",
        "[[entity]]\npos = [0, 2]\nshape = [{ kind = \"box\", size = [0.5, 0.5, 0.5], part = \"arm\" }]\n\n[[entity.part]]\nname = \"leg\"\nparent = \"hip\"\n\n[[entity]]\npos = [1, 2]\nshape = [{ kind = \"box\", size = [0.5, 0.5, 0.5], part = \"a\" }]\n\n[[entity.part]]\nname = \"a\"\nparent = \"b\"\n\n[[entity.part]]\nname = \"b\"\nparent = \"a\"\n",
    ),
    (
        "palettes",
        "[[entity]]\ncells = [[0, 2], [1, 2], [2, 2]]\nshape = [{ kind = \"box\", size = [1, 1, 1], paint = 0 }, { kind = \"box\", at = [0.25, 0.25, 1], size = [0.5, 0.5, 0.5], paint = 1 }]\npalettes = [[\"#c03030\", \"#202020\"], [\"#3060c0\", \"#e0e0e0\"]]\n\n[[entity]]\nname = \"chosen\"\npos = [4, 2]\npalette = 1\nshape = [{ kind = \"box\", size = [1, 1, 1], paint = 0 }]\npalettes = [[\"#c03030\"], [\"#3060c0\"]]\n",
    ),
    (
        "palettes-wrong",
        "[[entity]]\npos = [0, 2]\nshape = [{ kind = \"box\", size = [1, 1, 1], paint = 0 }]\n\n[[entity]]\npos = [1, 2]\nshape = [{ kind = \"box\", size = [1, 1, 1], paint = 2 }]\npalettes = [[\"#c03030\", \"#202020\"]]\n\n[[entity]]\npos = [2, 2]\nshape = [{ kind = \"box\", size = [1, 1, 1], paint = 0 }]\npalettes = [[\"#c0303080\"]]\n\n[[entity]]\npos = [3, 2]\nshape = [{ kind = \"box\", size = [1, 1, 1], paint = 0 }]\npalettes = [[\"#c03030\", \"#202020\"], [\"#3060c0\"]]\n",
    ),
    (
        "too-many",
        "[[entity]]\npos = [0, 2]\nshape = [{ group = \"row\", repeat = 64, step = [0, 0, 0.01] }]\nallow = [\"W0208\"]\n\n[[entity.group]]\nname = \"row\"\nshape = [{ kind = \"box\", size = [0.1, 0.1, 0.01], repeat = 9, step = [0.1, 0, 0] }]\n",
    ),
];

/// A prefab with every part of ADR 0036, and what uses it.
pub(super) const DOLL: &str = "footprint = [1, 1]\npalettes = [[\"#c03030\", \"#2a2a40\"], [\"#30a050\", \"#40302a\"]]\n\n[[shape]]\nkind = \"capsule\"\nat = [0.35, 0.35, 0.45]\nsize = [0.3, 0.3, 0.45]\npaint = 0\n\n[[shape]]\nkind = \"sphere\"\nat = [0.4, 0.4, 0.9]\nsize = [0.2, 0.2, 0.2]\ncolor = \"#e0b090\"\n\n[[shape]]\ngroup = \"leg\"\nat = [0.4, 0.38, 0]\npart = \"leg_l\"\n\n[[shape]]\ngroup = \"leg\"\nat = [0.4, 0.52, 0]\npart = \"leg_r\"\n\n[[group]]\nname = \"leg\"\nshape = [{ kind = \"capsule\", size = [0.1, 0.1, 0.5], paint = 1 }]\n\n[[part]]\nname = \"leg_l\"\npivot = [0.45, 0.43, 0.45]\n\n[[part]]\nname = \"leg_r\"\npivot = [0.45, 0.57, 0.45]\n";

pub(super) fn model_cases() -> Vec<Case> {
    let mut v = Vec::new();
    for (name, text) in MODEL_SNIPS {
        v.push(case(format!("model/{name}"), scene_with(text)));
    }
    let all: Vec<&str> = MODEL_SNIPS.iter().map(|(_, t)| *t).collect();
    v.push(case("model/all", scene_with(&all.join("\n"))));
    let dolls = "[[entity]]\ncells = [[0, 2], [1, 2], [2, 2]]\nprefab = \"doll\"\n\n[[entity]]\nname = \"red\"\nprefab = \"doll\"\npos = [4, 2]\npalette = 0\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"doll\"\n";
    let scene = format!("{}\n{dolls}", base_scene());
    v.push(case("model/prefab", with(&[("prefabs/doll.toml", DOLL), ("scenes/main.toml", &scene)])));
    // A prefab whose kind is no kind at all: the prefab is refused where it is first used.
    let unknown = "[[shape]]\nkind = \"pyramid\"\nsize = [1, 1, 1]\n";
    v.push(case("model/prefab-unknown-kind", with(&[("prefabs/doll.toml", unknown), ("scenes/main.toml", &scene)])));
    let missing = format!("{DOLL}\n[[shape]]\ngroup = \"arm\"\npart = \"arm_l\"\n");
    v.push(case("model/prefab-missing-names", with(&[("prefabs/doll.toml", &missing), ("scenes/main.toml", &scene)])));
    v.push(case("model/skeleton-16", scene_with(&skeleton_entity(15))));
    v.push(case("model/skeleton-17", scene_with(&skeleton_entity(16))));
    let walk_bad = "[[entity]]\nname = \"walker\"\nat = [2.0, 2.0]\nradius = 0.35\nbody = { mass = 75 }\nshape = [{ kind = \"box\", at = [0.3, 0.3, 0.5], size = [0.4, 0.4, 0.5] }, { kind = \"box\", at = [0.3, 0.3, 0], size = [0.15, 0.15, 0.5], part = \"leg_l\" }, { kind = \"box\", at = [0.3, 0.3, 0], size = [0.15, 0.15, 0.25], part = \"lower_l\" }]\n\n[[entity.part]]\nname = \"leg_l\"\npivot = [0.4, 0.4, 0.5]\n\n[[entity.part]]\nname = \"lower_l\"\nparent = \"leg_l\"\npivot = [0.4, 0.4, 0.25]\n";
    let open_test = "[test]\nscene = \"scenes/main.toml\"\nframes = 1\n";
    let open_scene = |extra: &str| {
        with(&[
            (
                "rwgpu.toml",
                "[project]\nname = \"corpus\"\nengine = \"0.1\"\nmain_scene = \"scenes/main.toml\"\ntemplate = \"open-world\"\n",
            ),
            ("scenes/main.toml", &format!("[ground]\nsize = [8, 8]\n\n{extra}")),
            ("tests/base.toml", open_test),
        ])
    };
    v.push(case("model/walk-no-roles", open_scene(walk_bad)));
    let walk_good = walk_bad.replace("\"leg_l\"", "\"thigh_l\"").replace("\"lower_l\"", "\"shin_l\"");
    v.push(case("model/walk-with-roles", open_scene(&walk_good)));
    let walk_with_other = "[[entity]]\nname = \"walker\"\npos = [1, 1]\nprops = { walk_phase = 0.0 }\nshape = [{ kind = \"box\", at = [-0.2, 0.3, 0.0], size = [0.4, 0.4, 0.5], part = \"leg_l\" }]\n\n[[entity.part]]\nname = \"leg_l\"\npivot = [0.4, 0.4, 0.5]\n";
    v.push(case("model/walk-no-roles-with-other", scene_with(walk_with_other)));
    let walk_allowed = walk_bad.replace("body = { mass = 75 }\n", "body = { mass = 75 }\nallow = [\"W0211\"]\n");
    v.push(case("model/walk-no-roles-allowed", open_scene(&walk_allowed)));
    let traffic_walker = "footprint = [1, 1]\n\n[[shape]]\nkind = \"box\"\nat = [0.3, 0.3, 0.0]\nsize = [0.2, 0.2, 0.5]\npart = \"leg_l\"\n\n[[part]]\nname = \"leg_l\"\npivot = [0.4, 0.4, 0.5]\n";
    let traffic_scene = "[district]\nblocks = [1, 1]\n\n[[zone]]\nkind = \"rowhouses\"\nfrom = [0, 0]\nto = [0, 0]\n\n[traffic]\ncars = 1\npeople = 2\nperson_prefab = \"walker\"\n";
    v.push(case(
        "model/walk-traffic-no-roles",
        with(&[
            ("rwgpu.toml", "[project]\nname = \"corpus\"\nengine = \"0.1\"\nmain_scene = \"scenes/main.toml\"\ntemplate = \"open-world\"\n"),
            ("prefabs/walker.toml", traffic_walker),
            ("scenes/main.toml", traffic_scene),
            ("tests/base.toml", open_test),
        ]),
    ));
    v
}

/// An entity whose `[[part]]` chain has `parts` named parts (`parts + 1` bones with `"body"`).
fn skeleton_entity(parts: usize) -> String {
    let mut s = String::from(
        "[[entity]]\nname = \"rig\"\npos = [0, 2]\nshape = [{ kind = \"box\", at = [0.2, 0.2, 0.1], size = [0.4, 0.4, 0.4], part = \"p",
    );
    s.push_str(&parts.to_string());
    s.push_str("\" }]\n");
    for i in 1..=parts {
        s.push_str(&format!("\n[[entity.part]]\nname = \"p{i}\"\npivot = [0.4, 0.4, 0.1]\n"));
        if i > 1 {
            s.push_str(&format!("parent = \"p{}\"\n", i - 1));
        }
    }
    s
}
