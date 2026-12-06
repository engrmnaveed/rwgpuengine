//! Levels of realism (piece E9 of the plan): the study's street drawn at rising levels, each
//! adding to the one below. Chosen once per process from `SPIKE_LEVEL` (default 0).
//!
//! | level | adds |
//! |---|---|
//! | 0 | nothing: the study's frame, byte for byte |
//! | 1 | photographed open-licence textures in place of the textures made by rule, same models |
//! | 2 | the look (a dark night lit by lamps and windows, shadow in corners, relief, glass that shows the sky, a sky with clouds, a curve to the display, a glow around lights) and detail made by rule on the buildings and the street |
//! | 3 | cars and people written again as text with more shapes and care |
//!
//! Levels 1 and above read fetched files from `SPIKE_ASSETS` (a folder outside the repository that
//! `realism/fetch.sh` fills); see the spikes' README.
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct Level {
    pub n: u32,
    /// The folder of fetched files (levels 1 and above).
    pub assets: Option<String>,
    /// `SPIKE_TEXTURES=rule`: the levels' layers made by rule alone, no photograph (a variant that
    /// asks what the photographs add once the look, the detail and the models are there).
    pub rule_textures: bool,
    /// `SPIKE_AO=half`: the shadow in corners worked out at half the frame's size each way and
    /// read back by the nearest of its pixels, in both renderers.
    pub ao_half: bool,
}

static LEVEL: OnceLock<Level> = OnceLock::new();

impl Level {
    /// Photographed textures in place of the patterns made by rule.
    pub fn photos(&self) -> bool {
        self.n >= 1
    }
    /// The fuller look, and the detail made by rule on buildings and streets.
    pub fn look(&self) -> bool {
        self.n >= 2
    }
    /// Cars and people written again with more shapes.
    pub fn models(&self) -> bool {
        self.n >= 3
    }
}

/// Sets the level from `SPIKE_LEVEL` and `SPIKE_ASSETS`. Call once, before anything is built.
pub fn from_env() -> &'static Level {
    let n = std::env::var("SPIKE_LEVEL").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let rule = std::env::var("SPIKE_TEXTURES").is_ok_and(|v| v == "rule");
    let ao_half = std::env::var("SPIKE_AO").is_ok_and(|v| v == "half");
    LEVEL.get_or_init(|| Level { n: n.min(3), assets: std::env::var("SPIKE_ASSETS").ok(), rule_textures: rule, ao_half })
}

/// Sets the level for this process; the first call wins.
pub fn set(n: u32, assets: Option<String>) -> &'static Level {
    LEVEL.get_or_init(|| Level { n: n.min(3), assets, rule_textures: false, ao_half: false })
}

/// The level of this process (0 if none was set).
pub fn get() -> &'static Level {
    LEVEL.get_or_init(|| Level { n: 0, assets: None, rule_textures: false, ao_half: false })
}
