//! The stroll's web player (ADR 0034): `rwgpuengine_player`'s web player
//! with the walker's game code. Built for wasm32 by `cargo xtask web-player`
//! as a module of its own, with the same page and glue as the engine's;
//! the start function below runs when the page loads the module, before the
//! page starts a game.

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn use_tiny_town_stroll() {
    rwgpuengine_player::web::use_game(tiny_town_stroll::game);
}
