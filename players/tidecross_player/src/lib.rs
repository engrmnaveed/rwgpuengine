//! Tidecross's web player (ADR 0034): `rwgpuengine_player`'s
//! web player with Tidecross's game code. Built for wasm32 by
//! `cargo xtask web-player` as a module of its own, with the same page and glue
//! as the engine's.

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn use_tidecross() {
    rwgpuengine_player::web::use_game(tidecross::game);
}
