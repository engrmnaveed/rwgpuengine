//! The test-only city game for `cargo xtask wasm-check`. Use the same web
//! player ABI as a game built by `rwgpu new --code`.

#[cfg(target_arch = "wasm32")]
#[path = "../../rwgpuengine_runtime/src/tests/city.rs"]
mod city;

rwgpuengine::web_module!(city::game);
