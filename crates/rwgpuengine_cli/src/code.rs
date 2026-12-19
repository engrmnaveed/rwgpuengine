//! The files `rwgpu new --code` adds to a project: the game's Rust crate,
//! in the project's own folder (ADR 0034). The template's `Cargo.toml` enables
//! its engine features (`features = ["open-world"]` for `open-world`); the
//! rest of the crate is shared across templates.
//!
//! [`CLIPPY_TOML`] is the first of the three layers that keep code the engine
//! did not write deterministic: it refuses a clock, a hash map and a
//! platform's sine in the game's crate, and names what to use instead. The
//! world's one generator is the second (`Step::random`), and `test` playing
//! every playtest natively and in wasm32 the third. River Town's crate keeps a
//! copy of this file, which a test holds equal.

/// The lints of a game's crate: `clippy.toml` beside its `Cargo.toml`.
pub const CLIPPY_TOML: &str = r#"# Determinism in a game's own code (ADR 0034). Written by `rwgpu new --code`.
#
# The game must reach the same state on every machine and in a browser: `rwgpu test`
# (the game's own command) plays every playtest natively and in wasm32 and compares.
# These are refused because they differ between machines or runs; each says what to
# use instead. `cargo clippy` reads this file; Cargo.toml's [lints.clippy] denies them.

disallowed-methods = [
  { path = "f32::sin", reason = "the platform's sine differs between machines: use rwgpuengine::math::sin_cos_deg" },
  { path = "f32::cos", reason = "the platform's cosine differs between machines: use rwgpuengine::math::sin_cos_deg" },
  { path = "f32::sin_cos", reason = "the platform's sine differs between machines: use rwgpuengine::math::sin_cos_deg" },
  { path = "f32::tan", reason = "the platform's tangent differs between machines: keep to + - * / and sqrt" },
  { path = "f32::atan2", reason = "the platform's arc tangent differs between machines: use rwgpuengine::math::atan2_deg" },
  { path = "f32::powf", reason = "the platform's powf differs between machines: multiply, or use powi" },
  { path = "f32::exp", reason = "the platform's exp differs between machines: keep to + - * / and sqrt" },
  { path = "f32::ln", reason = "the platform's logarithm differs between machines: keep to + - * / and sqrt" },
  { path = "f64::sin", reason = "the platform's sine differs between machines: use rwgpuengine::math::sin_cos_deg64" },
  { path = "f64::cos", reason = "the platform's cosine differs between machines: use rwgpuengine::math::sin_cos_deg64" },
  { path = "f64::sin_cos", reason = "the platform's sine differs between machines: use rwgpuengine::math::sin_cos_deg64" },
  { path = "f64::tan", reason = "the platform's tangent differs between machines: keep to + - * / and sqrt" },
  { path = "f64::atan2", reason = "the platform's arc tangent differs between machines: use rwgpuengine::math::atan2_deg" },
  { path = "f64::powf", reason = "the platform's powf differs between machines: multiply, or use powi" },
  { path = "f64::exp", reason = "the platform's exp differs between machines: keep to + - * / and sqrt" },
  { path = "f64::ln", reason = "the platform's logarithm differs between machines: keep to + - * / and sqrt" },
  { path = "std::time::Instant::now", reason = "a clock differs every run: the game's time is world.frame(), steps at the project's tick_rate" },
  { path = "std::time::SystemTime::now", reason = "a clock differs every run: the game's time is world.frame(), steps at the project's tick_rate" },
]

disallowed-types = [
  { path = "std::collections::HashMap", reason = "a hash map iterates in a different order every run: use std::collections::BTreeMap" },
  { path = "std::collections::HashSet", reason = "a hash set iterates in a different order every run: use std::collections::BTreeSet" },
  { path = "std::hash::RandomState", reason = "chance from outside the world differs every run: use world.random(n), the world's one generator" },
]
"#;

/// The engine's toolchain, for the game's crate: the Rust the engine is built
/// and tested with, the wasm32 target included (the cross-target check needs it).
pub const RUST_TOOLCHAIN_TOML: &str = include_str!("../../../rust-toolchain.toml");

/// A crate name from a project's name: lowercase letters, digits and `_`.
pub fn crate_name(project: &str) -> String {
    let mut name: String = project
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        name.insert_str(0, "game_");
    }
    name
}

/// The game's `Cargo.toml`. `engine` is the path to the engine's source (a
/// clone of the repository), or `None` for the public repository on GitHub.
/// `template` is the project's template name (`"open-world"` enables
/// `features = ["open-world"]` on `rwgpuengine`).
pub fn cargo_toml(crate_name: &str, engine: Option<&str>, template: &str) -> String {
    let features = match template {
        "open-world" => ", features = [\"open-world\"]",
        "city-builder" => ", features = [\"city-builder\"]",
        _ => "",
    };
    let dependency = match engine {
        Some(dir) => {
            let norm = dir.replace('\\', "/");
            format!("{{ path = \"{}/crates/rwgpuengine\"{features} }}", norm.trim_end_matches('/'))
        }
        None => format!(
            "{{ git = \"https://github.com/{}\", tag = \"v{}\"{features} }}",
            rwgpuengine_core::REPOSITORY,
            rwgpuengine_core::ENGINE_VERSION
        ),
    };
    format!(
        r#"# The game's code in Rust (AGENTS.md, "Game code in Rust"): systems that run at named
# places of the step. The project and the crate share this folder.
#
#   cargo run -- test .     every playtest, natively and in the game's web module (wasm32)
#   cargo test              the systems' unit tests
#   cargo clippy            the determinism lints (clippy.toml)
[package]
name = "{crate_name}"
version = "0.1.0"
edition = "2024"
publish = false

[lib]
path = "src/lib.rs"

[dependencies]
rwgpuengine = {dependency}

[lints.rust]
unsafe_code = "deny"

[lints.clippy]
# clippy.toml lists them: no clock, no hash map, no platform sine.
disallowed_methods = "deny"
disallowed_types = "deny"

[profile.dev]
debug = "line-tables-only"

# The engine's crates built optimized: playtests run fast, and are built once.
[profile.dev.package."*"]
opt-level = 2

# The game's web module for a web host, small (`AGENTS.md`, "Game code in Rust").
[profile.web]
inherits = "release"
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"

# A crate of its own, even inside another Cargo workspace.
[workspace]
"#
    )
}

/// The game's `src/lib.rs`: one system, no scene runs it yet.
pub const LIB_RS: &str = r#"//! The game's code: systems at named places of the step (AGENTS.md, "Game code in Rust").
//! A scene runs the systems it names: `[scene] systems = ["greet"]`.

use rwgpuengine::{Game, Phase, Step, System};

/// An example to replace: at the first step, the player says hello (a `custom`
/// event, which a playtest can expect: `event = "custom", entity = "player", signal = "hello"`).
pub struct Greet;

impl System for Greet {
    const NAME: &'static str = "greet";
    const RUNS: Phase = Phase::AfterSignals;

    fn step(&self, world: &mut Step) {
        if world.frame() == 0
            && let Some(player) = world.find("player")
        {
            world.say(player, "hello");
        }
    }
}

/// The game's code: every system, in the order they run within a phase.
pub fn game() -> Game {
    Game::new(env!("CARGO_PKG_NAME")).system(Greet)
}

// The game's web module (wasm32) runs this game's code.
rwgpuengine::web_module!(game);
"#;

/// The game's `src/main.rs`: its own command.
pub fn main_rs(crate_name: &str) -> String {
    format!(
        r#"//! The game's own command: the engine's whole command line (`rwgpu`) with the game's
//! systems inside. `cargo run -- test .`, `cargo run -- play .` and so on.

fn main() {{
    rwgpuengine::main({crate_name}::game)
}}
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_names_are_valid() {
        assert_eq!(crate_name("River Town"), "river_town");
        assert_eq!(crate_name("my-game"), "my_game");
        assert_eq!(crate_name("3d"), "game_3d");
        assert_eq!(crate_name("--"), "game_");
    }

    #[test]
    fn river_town_keeps_the_lints_a_new_game_gets() {
        let theirs = include_str!("../../../examples/river_town/clippy.toml");
        assert_eq!(theirs, CLIPPY_TOML, "examples/river_town/clippy.toml is a copy of code::CLIPPY_TOML");
    }

    #[test]
    fn open_world_cargo_toml_enables_open_world_feature() {
        let v = rwgpuengine_core::ENGINE_VERSION;
        let grid_git = cargo_toml("town", None, "grid-builder");
        assert!(
            grid_git.contains(&format!(
                "rwgpuengine = {{ git = \"https://github.com/engrmnaveed/rwgpuengine\", tag = \"v{v}\" }}"
            )),
            "{grid_git}"
        );
        assert!(!grid_git.contains("features = [\"open-world\"]"));

        let open_git = cargo_toml("quarter", None, "open-world");
        assert!(
            open_git.contains(&format!(
                "rwgpuengine = {{ git = \"https://github.com/engrmnaveed/rwgpuengine\", tag = \"v{v}\", features = [\"open-world\"] }}"
            )),
            "{open_git}"
        );

        let open_path = cargo_toml("quarter", Some("C:\\repo\\rwgpuengine\\"), "open-world");
        assert!(open_path.contains(
            "rwgpuengine = { path = \"C:/repo/rwgpuengine/crates/rwgpuengine\", features = [\"open-world\"] }"
        ));
    }
}
