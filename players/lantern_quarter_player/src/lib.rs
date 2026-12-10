//! Lantern Quarter's web player (ADR 0034, ADR 0044): `rwgpuengine_player`'s
//! web player with Lantern Quarter's game code. Built for wasm32 by
//! `cargo xtask web-player` as a module of its own, with the same page and glue
//! as the engine's.

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn use_lantern_quarter() {
    rwgpuengine_player::web::use_game(lantern_quarter::game);
}
