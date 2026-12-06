//! The yard's own command: the engine's whole command line (`rwgpu`) with
//! the yard's systems inside.
//! `cargo run -p car_yard -- test examples/car_yard`.

fn main() {
    rwgpuengine::main(car_yard::game)
}
