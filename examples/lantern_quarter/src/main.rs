//! Lantern Quarter's own command: the engine's whole command line (`rwgpu`)
//! with the quarter's systems inside.
//! `cargo run -p lantern_quarter -- test examples/lantern_quarter`.

fn main() {
    rwgpuengine::main(lantern_quarter::game)
}
