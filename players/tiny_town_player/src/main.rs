//! Tiny Town's native player: `rwgpu-player` with Tiny Town's game code (ADR
//! 0034), its walker off the grid (ADR 0035).
//! `tiny-town-player examples/tiny_town/scenes/stroll.toml` opens a window; it
//! takes `rwgpu play`'s arguments.

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(rwgpuengine_player::main_with_game(args, &tiny_town::game));
}

/// In a browser the library is the player (src/lib.rs).
#[cfg(target_arch = "wasm32")]
fn main() {}
