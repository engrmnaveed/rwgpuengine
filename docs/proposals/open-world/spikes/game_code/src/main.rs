//! The game's own program: the engine's whole command line with the game's code inside.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(rwgpuengine_cli::main_with(args, &|| Box::new(game_code::Drift)));
}
