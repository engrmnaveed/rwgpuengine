//! River Town's own command: the engine's whole command line (`rwgpu`) with
//! the town's people and carts in every scene that runs them.
//! `cargo run -p river_town -- test examples/river_town`.

fn main() {
    rwgpuengine::main(river_town::game)
}
