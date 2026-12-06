//! The car yard's native player: `rwgpu-player` with the yard's game code
//! (ADR 0034): a car driven by the arrow keys (ADR 0038).
//! `car-yard-player examples/car_yard` opens a window; it takes `rwgpu
//! play`'s arguments.

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(rwgpuengine_player::main_with_game(args, &car_yard::game));
}

/// In a browser the library is the player (src/lib.rs).
#[cfg(target_arch = "wasm32")]
fn main() {}
