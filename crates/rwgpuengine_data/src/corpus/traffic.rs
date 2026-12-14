//! Street traffic from text (ADR 0040): `[traffic]` validation, template gate
//! (`E0105`), district requirement (`E0105`), prefab resolution (`E0201`) and
//! load limits (`E0209`).

use super::*;

const BASE_DISTRICT: &str = r#"
[scene]
name = "streets"

[district]
blocks = [4, 4]
block = [76.8, 57.6]
street = 14.0
pavement = 3.0
"#;

const CAR_PREFAB: &str = r##"
footprint = [5, 5]

[[shape]]
kind = "box"
at = [0.4, 1.6, 0.3]
size = [4.2, 1.8, 0.9]
color = "#c44234"
"##;

pub(super) fn traffic_cases() -> Vec<Case> {
    let open = |scene: &str| bare(&[("rwgpu.toml", OPEN_WORLD), ("scenes/main.toml", scene)]);
    vec![
        case(
            "traffic/valid",
            open(&format!(
                "{BASE_DISTRICT}\n[traffic]\ncars = 120\npeople = 300\ngreen_seconds = 12.0\nspeed = 9.0\nwalk_speed = 1.4\nseed = 19\n"
            )),
        ),
        case(
            "traffic/with-prefab",
            bare(&[
                ("rwgpu.toml", OPEN_WORLD),
                ("prefabs/sedan.toml", CAR_PREFAB),
                (
                    "scenes/main.toml",
                    &format!("{BASE_DISTRICT}\n[traffic]\ncars = 40\npeople = 80\ncar_prefab = \"sedan\"\n"),
                ),
            ]),
        ),
        case(
            "traffic/grid-builder",
            bare(&[("rwgpu.toml", PROJECT), ("scenes/main.toml", &format!("{BASE_DISTRICT}\n[traffic]\ncars = 10\n"))]),
        ),
        case(
            "traffic/no-district",
            open("[scene]\nname = \"s\"\n\n[ground]\nsize = [8, 8]\n\n[traffic]\ncars = 10\npeople = 20\n"),
        ),
        case(
            "traffic/unknown-prefab",
            open(&format!("{BASE_DISTRICT}\n[traffic]\ncars = 10\ncar_prefab = \"ghost_car\"\n")),
        ),
        case("traffic/over-cars", open(&format!("{BASE_DISTRICT}\n[traffic]\ncars = 20001\npeople = 10\n"))),
        case("traffic/over-people", open(&format!("{BASE_DISTRICT}\n[traffic]\ncars = 10\npeople = 50001\n"))),
        case(
            "traffic/bad-params",
            open(&format!(
                "{BASE_DISTRICT}\n[traffic]\ncars = 10\ngreen_seconds = 0.0\nspeed = -1.0\nwalk_speed = 0.0\nnear_radius = -2.0\n"
            )),
        ),
        case(
            "traffic/expect-handed-valid",
            bare(&[
                ("rwgpu.toml", OPEN_WORLD),
                ("scenes/main.toml", &format!("{BASE_DISTRICT}\n[traffic]\ncars = 120\npeople = 300\n")),
                (
                    "tests/t.toml",
                    r#"
[test]
scene = "scenes/main.toml"
frames = 10

[[expect]]
frame = 10
event = "hit"
entity = "traffic_car_0"
against = "traffic_car"

[[expect]]
frame = 10
event = "hit"
entity = "traffic_car_119"
other = "traffic_person_299"
at_most = 0

[[expect]]
frame = 10
entity = "traffic_person_0"
enabled = true
"#,
                ),
            ]),
        ),
        case(
            "traffic/expect-handed-out-of-range",
            bare(&[
                ("rwgpu.toml", OPEN_WORLD),
                ("scenes/main.toml", &format!("{BASE_DISTRICT}\n[traffic]\ncars = 120\npeople = 300\n")),
                (
                    "tests/t.toml",
                    r#"
[test]
scene = "scenes/main.toml"
frames = 10

[[expect]]
frame = 10
event = "hit"
entity = "traffic_car_120"

[[expect]]
frame = 10
event = "hit"
entity = "traffic_car_01"

[[expect]]
frame = 10
event = "hit"
other = "traffic_person_300"
"#,
                ),
            ]),
        ),
        case(
            "traffic/expect-handed-no-traffic",
            bare(&[
                ("rwgpu.toml", OPEN_WORLD),
                ("scenes/main.toml", BASE_DISTRICT),
                (
                    "tests/t.toml",
                    r#"
[test]
scene = "scenes/main.toml"
frames = 10

[[expect]]
frame = 10
event = "hit"
entity = "traffic_car_0"
"#,
                ),
            ]),
        ),
    ]
}
