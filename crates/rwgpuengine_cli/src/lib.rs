//! `rwgpuengine_cli` — the agent surface: files in, commands, JSON out.
//!
//! The CLI is a library so a game with Rust code can ship its own binary
//! that is "rwgpu plus my systems":
//!
//! ```no_run
//! use rwgpuengine_runtime::Game;
//! fn main() {
//!     let code = rwgpuengine_cli::main_with(std::env::args().skip(1).collect(), &|| Game::data_only());
//!     std::process::exit(code);
//! }
//! ```

pub mod args;
pub mod checkpoint;
pub mod code;
pub mod commands;
mod coverage;
pub mod docs;
pub mod export;
pub mod out;
pub mod project;
pub mod serve;
pub mod targets;
pub mod templates;
pub mod web;

use rwgpuengine_runtime::Game;

/// Builds a fresh [`Game`] for each session: the game's code, or
/// `Game::data_only` for `rwgpu` itself.
pub type GameFactory = dyn Fn() -> Game;

/// Run the CLI with `args` (without the program name). Returns the exit code.
pub fn main_with(args: Vec<String>, games: &GameFactory) -> i32 {
    let json_requested = args.iter().any(|a| a == "--json");
    let parsed = match args::parse(&args) {
        Ok(p) => p,
        Err(d) => {
            let name = args.first().map_or("rwgpu", String::as_str);
            return out::emit(name, out::Outcome::usage(d), json_requested);
        }
    };
    let name = parsed.cmd.name;
    if parsed.help() {
        let mut o = out::Outcome::new(true);
        o.text = args::command_text(parsed.cmd);
        o.data = args::command_json(parsed.cmd);
        return out::emit("help", o, parsed.json());
    }
    let outcome = match name {
        "new" => commands::new(&parsed),
        "templates" => commands::templates_cmd(),
        "check" => commands::check(&parsed, games),
        "run" => commands::run(&parsed, games),
        "shot" => commands::shot(&parsed, games),
        "inspect" => commands::inspect(&parsed, games),
        "test" => commands::test(&parsed, games),
        "explain" => commands::explain(&parsed),
        "schema" => commands::schema_cmd(&parsed),
        "docs" => commands::docs_cmd(&parsed),
        "serve" => serve::serve_with(&parsed, games),
        "export" => export::export_with(&parsed, games),
        // The player prints its own result; only a missing player is ours to print.
        "play" => match commands::play(&args[1..]) {
            Ok(code) => return code,
            Err(o) => o,
        },
        "help" => commands::help(&parsed),
        "version" => commands::version(),
        other => unreachable!("command `{other}` is registered but not dispatched"),
    };
    out::emit(name, outcome, parsed.json())
}
