//! Tiny Town's own command: the engine's whole command line (`rwgpu`) with
//! the town's walker in every scene that runs it.
//! `cargo run -p tiny_town -- test examples/tiny_town`.

fn main() {
    rwgpuengine::main(tiny_town::game)
}
