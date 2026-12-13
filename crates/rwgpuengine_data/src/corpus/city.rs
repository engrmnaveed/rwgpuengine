//! City road prefabs (piece E8.1, ADR 0046): `road = { speed = 50 }` on a
//! prefab file, default speed, speed bounds, unknown keys, and refusal on
//! free (`at`) or screen (`screen_pos`) entities.

use super::*;

pub(super) fn city_cases() -> Vec<Case> {
    let valid_scene = r#"
[scene]
name = "roads"
cell = 8.0

[ground]
size = [16, 16]

[[entity]]
prefab = "street"
cells = [[2, 2], [3, 2], [4, 2]]

[[entity]]
prefab = "avenue"
pos = [2, 3]

[[entity]]
prefab = "default_road"
pos = [2, 4]
"#;
    let valid = with(&[
        ("prefabs/street.toml", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n"),
        ("prefabs/avenue.toml", "tile = { color = \"#333\" }\nroad = { speed = 75 }\n"),
        ("prefabs/default_road.toml", "tile = { color = \"#666\" }\nroad = {}\n"),
        ("scenes/main.toml", valid_scene),
    ]);

    let speed_too_low = with(&[
        ("prefabs/slow_road.toml", "tile = { color = \"#555\" }\nroad = { speed = 4 }\n"),
        ("scenes/main.toml", "[ground]\nsize = [8, 8]\n\n[[entity]]\nprefab = \"slow_road\"\npos = [1, 1]\n"),
    ]);

    let speed_too_high = with(&[
        ("prefabs/fast_road.toml", "tile = { color = \"#555\" }\nroad = { speed = 250 }\n"),
        ("scenes/main.toml", "[ground]\nsize = [8, 8]\n\n[[entity]]\nprefab = \"fast_road\"\npos = [1, 1]\n"),
    ]);

    let unknown_key = with(&[
        ("prefabs/bad_road.toml", "tile = { color = \"#555\" }\nroad = { lanes = 2 }\n"),
        ("scenes/main.toml", "[ground]\nsize = [8, 8]\n\n[[entity]]\nprefab = \"bad_road\"\npos = [1, 1]\n"),
    ]);

    let free_road = with(&[
        ("prefabs/street.toml", "road = { speed = 50 }\n"),
        ("scenes/main.toml", "[ground]\nsize = [8, 8]\n\n[[entity]]\nprefab = \"street\"\nat = [8, 8]\n"),
    ]);

    let screen_road = with(&[
        ("prefabs/street.toml", "road = { speed = 50 }\n"),
        ("scenes/main.toml", "[ground]\nsize = [8, 8]\n\n[[entity]]\nprefab = \"street\"\nscreen_pos = [10, 10]\n"),
    ]);

    vec![
        case("city/road-valid", valid),
        case("city/road-speed-too-low", speed_too_low),
        case("city/road-speed-too-high", speed_too_high),
        case("city/road-unknown-key", unknown_key),
        case("city/road-on-free-entity", free_road),
        case("city/road-on-screen-entity", screen_road),
    ]
}
