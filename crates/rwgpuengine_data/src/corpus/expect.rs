//! Playtest expectations for body speed, camera state, and numeric prop bounds.

use super::*;

pub(super) fn expect_cases() -> Vec<Case> {
    let project = "[project]\nname = \"t\"\ntemplate = \"open-world\"\n";
    let scene = format!(
        "{}\n[[entity]]\nname = \"cab\"\nat = [3, 1.5]\nbody = {{ length = 4.4, width = 1.8, mass = 1200 }}\ndrive = {{}}\nprops = {{ coins = 40, fuel = 12.5, label = \"ok\" }}\n",
        base_scene()
    );
    let make =
        |test_toml: &str| with(&[("rwgpu.toml", project), ("scenes/main.toml", &scene), ("tests/e.toml", test_toml)]);
    vec![
        case(
            "expect/speed-camera-props-valid",
            make(
                r#"
[test]
scene = "scenes/main.toml"
frames = 10

[[expect]]
frame = 5
entity = "cab"
speed_min = 0.0
speed_max = 18.0
props_at_least = { coins = 20, fuel = 5.0 }
props_at_most = { coins = 100, fuel = 20 }

[[expect]]
frame = 10
camera_center = [3, 2]
camera_turn = 0
camera_tol = 2.5
"#,
            ),
        ),
        case(
            "expect/speed-and-props-invalid",
            make(
                r#"
[test]
scene = "scenes/main.toml"
frames = 10

[[expect]]
frame = 1
entity = "cab"
speed_min = 12.0
speed_max = 4.0

[[expect]]
frame = 2
entity = "cab"
props_at_least = { coins = 50, label = "high" }
props_at_most = { coins = 10 }

[[expect]]
frame = 3
entity = "hero"
speed_min = 1.0

[[expect]]
frame = 4
entity = "cab"
props_at_least = { missing = 1, label = 1 }
"#,
            ),
        ),
        case(
            "expect/camera-invalid",
            make(
                r#"
[test]
scene = "scenes/main.toml"
frames = 10

[[expect]]
frame = 1
entity = "cab"
camera_center = [3, 2]

[[expect]]
frame = 2
entity = "cab"
enabled = true
camera_tol = 1.5
"#,
            ),
        ),
        case(
            "playtest/tap-held",
            make(
                r#"
[test]
scene = "scenes/main.toml"
frames = 20

[[input]]
frame = 1
tap = [56, 307]
for = 10
"#,
            ),
        ),
        case(
            "expect/hit-against-valid",
            make(
                r#"
[test]
scene = "scenes/main.toml"
frames = 10

[[expect]]
frame = 10
event = "hit"
entity = "cab"
against = "lamp"
at_least = 1

[[expect]]
frame = 10
event = "hit"
entity = "cab"
against = "building"
at_most = 0
"#,
            ),
        ),
        case(
            "expect/hit-against-invalid",
            make(
                r#"
[test]
scene = "scenes/main.toml"
frames = 10

[[expect]]
frame = 10
event = "blocked"
entity = "cab"
against = "lamp"

[[expect]]
frame = 10
event = "hit"
entity = "cab"
against = "kerb"
"#,
            ),
        ),
    ]
}
