//! The game's own command: the engine's whole command line (`rwgpu`) with the game's
//! systems inside. `cargo run -- test .`, `cargo run -- play .` and so on.

fn main() {
    rwgpuengine::main(larkmoor::game)
}
