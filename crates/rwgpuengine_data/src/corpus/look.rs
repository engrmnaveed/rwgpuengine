//! The look (ADR 0037): a project's template, a scene's `[look]`, and a
//! shape's `texture` and `glow`.

use super::*;

/// A lamp and a wall with textures, lit at dusk.
const LIT: &str = "[look]\nhour = 19.5\nminutes_per_second = 2\n\n[[entity]]\nname = \"lamp\"\npos = [6, 1]\nshape = [{ kind = \"cylinder\", at = [0.45, 0.45, 0], size = [0.1, 0.1, 2], texture = \"metal\" }, { kind = \"sphere\", at = [0.35, 0.35, 2], size = [0.3, 0.3, 0.3], color = \"#ffe0a0\", glow = 4 }]\n\n[[entity]]\nname = \"shop\"\npos = [6, 3]\nshape = [{ kind = \"box\", at = [0, 0.05, 0], size = [1, 0.95, 2], texture = \"brick\" }, { kind = \"box\", at = [0.05, 0, 0.2], size = [0.9, 0.05, 0.8], texture = \"shopfront\", color = \"#ffffff\" }]\n";

/// The same, every value wrong.
const WRONG: &str = "[look]\nhour = 25\nminutes_per_second = -1\nrain = true\n\n[[entity]]\npos = [6, 1]\nshape = [{ kind = \"box\", size = [1, 1, 1], texture = \"bricks\" }, { kind = \"box\", at = [0, 0, 1], size = [1, 1, 1], texture = \"marble\" }, { kind = \"box\", at = [0, 0, 2], size = [1, 1, 1], glow = 60 }, { kind = \"box\", at = [0, 0, 3], size = [1, 1, 1], texture = 3, glow = \"bright\" }]\n";

/// A street of terrains with textures.
const STREET: &str = "[scene]\nname = \"street\"\n\n[look]\nhour = 22\n\n[ground]\nmap = [\"pprpp\", \"pprpp\", \"ggrgg\"]\n\n[[terrain]]\nchar = \"p\"\ncolor = \"#b8b4aa\"\ntexture = \"pavers\"\n\n[[terrain]]\nchar = \"r\"\ncolor = \"#55575a\"\ntexture = \"asphalt\"\nbuild = false\n\n[[terrain]]\nchar = \"g\"\ncolor = \"#6fa86a\"\ntexture = \"grass\"\n";

pub(super) fn look_cases() -> Vec<Case> {
    let open = |scene: &str| with(&[("rwgpu.toml", OPEN_WORLD), ("scenes/main.toml", scene)]);
    vec![
        case("look/open-world", open(&base_scene())),
        case("look/lit", open(&format!("{}\n{LIT}", base_scene()))),
        case("look/wrong", open(&format!("{}\n{WRONG}", base_scene()))),
        // A look in a project of the grid builder is E0105 at the table.
        case("look/grid-builder", scene_with(LIT)),
        case(
            "look/template-unknown",
            with(&[("rwgpu.toml", "[project]\nname = \"corpus\"\ntemplate = \"open-word\"\n")]),
        ),
        case("look/ground", bare(&[("rwgpu.toml", OPEN_WORLD), ("scenes/main.toml", STREET)])),
        case(
            "look/ground-wrong",
            bare(&[
                ("rwgpu.toml", OPEN_WORLD),
                (
                    "scenes/main.toml",
                    "[scene]\nname = \"x\"\n\n[ground]\nmap = [\"xx\"]\n\n[[terrain]]\nchar = \"x\"\ntexture = \"asfalt\"\n",
                ),
            ]),
        ),
        case(
            "look/ground-plain",
            bare(&[
                ("rwgpu.toml", OPEN_WORLD),
                ("scenes/main.toml", "[scene]\nname = \"lawn\"\n\n[ground]\nsize = [4, 4]\ntexture = \"grass\"\n"),
            ]),
        ),
        case("look/template-far", with(&[("rwgpu.toml", "[project]\nname = \"corpus\"\ntemplate = 2\n")])),
        case(
            "look/part2-all",
            open(&format!(
                "{}\n[look]\nhour = 18.5\nminutes_per_second = 0\nao = true\nclouds = 0.55\nbloom = 0.28\ncurve = \"reinhard\"\n",
                base_scene()
            )),
        ),
        case(
            "look/part2-wrong",
            open(&format!(
                "{}\n[look]\nhour = 14\nao = \"yes\"\nclouds = 1.5\nbloom = -0.2\ncurve = \"filmic\"\n",
                base_scene()
            )),
        ),
        case(
            "look/part3-all",
            open(&format!(
                "{}\n[look]\nhour = 22\nminutes_per_second = 0\nao = true\nclouds = 0.55\nbloom = 0.28\nwet = 1\nreflect = true\nlight = false\n",
                base_scene()
            )),
        ),
        case(
            "look/part3-wrong",
            open(&format!("{}\n[look]\nhour = 22\nwet = 1.5\nreflect = \"yes\"\nlight = 2\n", base_scene())),
        ),
        case("look/sun-schedule", open(&format!("{}\n[look]\nhour = 18\nsunrise = 5.5\nsunset = 20\n", base_scene()))),
        case(
            "look/sun-schedule-wrong",
            open(&format!("{}\n[look]\nhour = 18\nsunrise = 20\nsunset = 6\n", base_scene())),
        ),
    ]
}
