//! River Town's native player: `rwgpu-player` with River Town's people and
//! carts (ADR 0034). `river-town-player examples/river_town/scenes/streets.toml`
//! opens a window; it takes `rwgpu play`'s arguments.

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(rwgpuengine_player::main_with_game(args, &river_town::game));
}

/// In a browser the library is the player (src/lib.rs).
#[cfg(target_arch = "wasm32")]
fn main() {}
