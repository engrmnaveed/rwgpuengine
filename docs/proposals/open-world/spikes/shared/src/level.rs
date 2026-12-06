//! Levels of realism (piece E9 of the plan): the study's street drawn at rising levels, each
//! adding to the one below. Chosen once per process from `SPIKE_LEVEL` (default 0).
//!
//! | level | adds |
//! |---|---|
//! | 0 | nothing: the study's frame, byte for byte |
//! | 1 | photographed open-licence textures in place of the textures made by rule, same models |
//! | 2 | the look (a dark night lit by lamps and windows, shadow in corners, relief, glass that shows the sky, a sky with clouds, a curve to the display, a glow around lights) and detail made by rule on the buildings and the street |
//! | 3 | cars and people written again as text with more shapes and care |
//! | 4 | (piece E10) on level 3 by rule with the corner shadow at half size, parts that can each be on or off: buildings that are not boxes, detail by distance, leaves cut out of cards, skinned people, reflections and wet roads, and more |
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
    /// Level 4 (piece E10): which of its parts are on (`SPIKE_L4`, a list of [`PARTS`]' names;
    /// all by default, `none` for none).
    pub parts: u32,
}

/// Level 4's parts (piece E10), each switched on or off alone so that it can be measured alone.
pub const BUILDINGS: u32 = 1;
pub const DISTANCE: u32 = 2;
pub const LEAVES: u32 = 4;
pub const SKIN: u32 = 8;
pub const REFLECT: u32 = 16;
pub const WEAR: u32 = 32;
pub const LIGHT: u32 = 64;
pub const MEMORY: u32 = 128;
pub const PARTS: [(&str, u32); 8] = [
    ("buildings", BUILDINGS),
    ("distance", DISTANCE),
    ("leaves", LEAVES),
    ("skin", SKIN),
    ("reflect", REFLECT),
    ("wear", WEAR),
    ("light", LIGHT),
    ("memory", MEMORY),
];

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
    /// Level 4 and the part `p` of it.
    pub fn has(&self, p: u32) -> bool {
        self.n >= 4 && self.parts & p != 0
    }
}

/// The parts named in `SPIKE_L4`.
pub fn parts_from(text: &str) -> u32 {
    match text {
        "none" => return 0,
        "all" => return u32::MAX,
        _ => {}
    }
    text.split(',').filter(|w| !w.is_empty()).map(|w| PARTS.iter().find(|(n, _)| *n == w).unwrap_or_else(|| panic!("no part `{w}` of level 4; they are {}", PARTS.map(|p| p.0).join(", "))).1).fold(0, |a, b| a | b)
}

/// Sets the level from `SPIKE_LEVEL` and `SPIKE_ASSETS`. Call once, before anything is built.
///
/// Level 4 stands on the level 3 that E9 recommended: textures made by rule at 512 x 512 (made in
/// the process, no file) and the corner shadow at half size, unless `SPIKE_TEXTURES` or `SPIKE_AO`
/// say otherwise.
pub fn from_env() -> &'static Level {
    let n: u32 = std::env::var("SPIKE_LEVEL").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let four = n >= 4;
    let rule = std::env::var("SPIKE_TEXTURES").map_or(four, |v| v == "rule");
    let ao_half = std::env::var("SPIKE_AO").map_or(four, |v| v == "half");
    let parts = std::env::var("SPIKE_L4").map_or(u32::MAX, |v| parts_from(&v));
    LEVEL.get_or_init(|| Level { n: n.min(4), assets: std::env::var("SPIKE_ASSETS").ok(), rule_textures: rule, ao_half, parts })
}

/// Sets the level for this process; the first call wins.
pub fn set(n: u32, assets: Option<String>) -> &'static Level {
    LEVEL.get_or_init(|| Level { n: n.min(4), assets, rule_textures: n >= 4, ao_half: n >= 4, parts: u32::MAX })
}

/// The level of this process (0 if none was set).
pub fn get() -> &'static Level {
    LEVEL.get_or_init(|| Level { n: 0, assets: None, rule_textures: false, ao_half: false, parts: 0 })
}
