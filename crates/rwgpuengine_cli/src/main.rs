//! The `rwgpu` binary: the CLI for data-only projects.

use rwgpuengine_runtime::Game;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = rwgpuengine_cli::main_with(args, &|| Game::data_only());
    std::process::exit(code);
}
