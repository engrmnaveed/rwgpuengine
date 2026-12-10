//! The sound list: what is sounding right now, beside the render list (ADR 0043).
//!
//! Each entry names a sound, its loudness (`0..=1`), its pitch multiplier
//! (`1.0` normal; a car's rises with its speed), where in the world it comes
//! from (so a player can place it left/right and near/far), which entity
//! produced it, and whether it is a continuous loop or a one-shot sound.
//! One optional `music` name holds the active piece of music.
//!
//! Pure data built from the world, so playtests read it with no speaker and
//! web or native players feed it to platform audio.

use rwgpuengine_core::json::Json;

use crate::world::{EntityId, World};

/// Maximum sounding items emitted in one sound list.
pub const MAX_SOUNDS: usize = 64;

/// One sounding thing in this step's [`SoundList`].
#[derive(Clone, Debug, PartialEq)]
pub struct SoundItem {
    /// Sound name (e.g. `"engine"`, `"hit"`, `"pickup"`, `"deliver"`, `"bell"`).
    pub name: String,
    /// Loudness in `0.0..=1.0`.
    pub volume: f32,
    /// Pitch multiplier (`1.0` = base pitch; for a car engine, rises with speed).
    pub pitch: f32,
    /// World position in metres `[x, y, z]`, so a player can place the sound spatially.
    pub at: Option<[f64; 3]>,
    /// Entity that emitted or owns the sound, if any.
    pub entity: Option<EntityId>,
    /// Entity name (when named), for readable playtest expectations and JSON output.
    pub entity_name: Option<String>,
    /// `true` for a continuous loop (e.g. engine hum), `false` for a one-shot event sound.
    pub looping: bool,
}

impl SoundItem {
    pub fn to_json(&self) -> Json {
        let mut j = Json::object()
            .with("name", self.name.as_str())
            .with("volume", f64::from(self.volume))
            .with("pitch", f64::from(self.pitch))
            .with("looping", self.looping);
        if let Some(p) = self.at {
            j.set("at", Json::Arr(p.iter().map(|&v| Json::from(v)).collect()));
        }
        if let Some(id) = self.entity {
            j.set("entity_id", id);
        }
        if let Some(n) = &self.entity_name {
            j.set("entity", n.as_str());
        }
        j
    }
}

/// Everything sounding at the current step — the audio twin of `RenderList`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundList {
    pub sounds: Vec<SoundItem>,
    /// Active background music track, if any (at most one piece of music).
    pub music: Option<String>,
}

impl SoundList {
    pub fn to_json(&self) -> Json {
        let mut j = Json::object().with("sounds", self.sounds.iter().map(SoundItem::to_json).collect::<Vec<_>>());
        if let Some(m) = &self.music {
            j.set("music", m.as_str());
        }
        j
    }
}

/// Build the deterministic [`SoundList`] for `world`'s current state and last step.
pub fn build(world: &World) -> SoundList {
    let mut sounds = Vec::new();
    // 1. Continuous engine hum for every enabled driven body (`drive`), in entity id order.
    for &id in world.drivers() {
        if sounds.len() >= MAX_SOUNDS {
            break;
        }
        let Some(e) = world.get(id) else { continue };
        if !e.enabled {
            continue;
        }
        let (Some(f), Some(b)) = (&e.free, &e.body) else { continue };
        let Some(d) = &b.drive else { continue };
        let speed = (b.velocity[0] * b.velocity[0] + b.velocity[1] * b.velocity[1]).sqrt();
        let top = d.top.max(1.0);
        let frac = (speed / top).clamp(0.0, 1.5);
        let pitch = (0.75 + 1.25 * frac) as f32;
        let throttle = b.wish[0].abs().min(1.0);
        let volume = (0.18 + 0.52 * frac.min(1.0) + 0.15 * throttle).clamp(0.0, 1.0) as f32;
        sounds.push(SoundItem {
            name: "engine".to_string(),
            volume,
            pitch,
            at: Some(f.at),
            entity: Some(e.id),
            entity_name: e.name.clone(),
            looping: true,
        });
    }
    // 2. Step one-shots and game-code sounds (hits, chimes, custom loops).
    for item in world.step_sounds() {
        if sounds.len() >= MAX_SOUNDS {
            break;
        }
        sounds.push(item.clone());
    }
    SoundList { sounds, music: world.music().map(str::to_string) }
}
