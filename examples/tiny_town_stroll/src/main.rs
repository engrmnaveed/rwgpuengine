//! The stroll's own command: the engine's whole command line (`rwgpu`) with
//! the walker's system inside.
//! `cargo run -p tiny_town_stroll -- test examples/tiny_town_stroll`.

fn main() {
    rwgpuengine::main(tiny_town_stroll::game)
}
