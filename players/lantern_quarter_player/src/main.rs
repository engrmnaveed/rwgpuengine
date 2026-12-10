//! Lantern Quarter's native player: `rwgpu-player` with Lantern Quarter's game
//! code (ADR 0034, ADR 0044).
//! `lantern-quarter-player examples/lantern_quarter` opens a window; it takes
//! `rwgpu play`'s arguments.

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(rwgpuengine_player::main_with_game(args, &lantern_quarter::game));
}

/// In a browser the library is the player (src/lib.rs).
#[cfg(target_arch = "wasm32")]
fn main() {}
