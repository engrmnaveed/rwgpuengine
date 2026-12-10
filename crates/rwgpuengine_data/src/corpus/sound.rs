//! Sound and music playtest expectations (ADR 0043).

use super::*;

pub(super) fn sound_cases() -> Vec<Case> {
    let test_of = |toml: &str| with(&[("tests/s.toml", toml)]);
    vec![
        case(
            "sound/valid",
            test_of(
                r#"
[test]
name = "sound_valid"
scene = "scenes/main.toml"
frames = 10

[[expect]]
at = 0
sound = "engine"
entity = "hero"
volume_min = 0.1
volume_max = 1.0
pitch_min = 0.7
pitch_max = 2.0

[[expect]]
at = 5
sound = "hit"
count = 0

[[expect]]
at = 5
music = "night"
"#,
            ),
        ),
        case(
            "sound/bounds-without-sound",
            test_of(
                r#"
[test]
name = "sound_bounds"
scene = "scenes/main.toml"
frames = 5

[[expect]]
at = 1
entity = "hero"
pos = [1, 1]
volume_min = 0.1
pitch_max = 1.5
"#,
            ),
        ),
        case(
            "sound/inverted-bounds",
            test_of(
                r#"
[test]
name = "sound_inverted"
scene = "scenes/main.toml"
frames = 5

[[expect]]
at = 1
sound = "engine"
volume_min = 0.9
volume_max = 0.2
pitch_min = 1.8
pitch_max = 0.5
"#,
            ),
        ),
        case(
            "sound/conflict",
            test_of(
                r#"
[test]
name = "sound_conflict"
scene = "scenes/main.toml"
frames = 5

[[expect]]
at = 1
sound = "engine"
event = "moved"

[[expect]]
at = 2
sound = "engine"
music = "night"
"#,
            ),
        ),
    ]
}
