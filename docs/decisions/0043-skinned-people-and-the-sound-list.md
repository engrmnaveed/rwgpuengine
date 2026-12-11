# ADR 0043: Skinned people and the sound list

**Status:** accepted, built (piece N6 / E7.7)

## Context

In an open-world district ([ADR 0039](0039-districts-from-text-and-streaming.md),
[ADR 0040](0040-traffic-and-people-on-the-road-network.md)), two things remained from the open-world proposal
(sections 3.6, 3.9, 4.7, 4.8) and the E10 study (`realism-beyond-3.md` section 8, `skin`):

1. **Skinned people that walk with swinging limbs:** [ADR 0036](0036-models-as-text-extended.md) added `[[part]]`
   with `pivot`, `axis`, and `parent`, posed rigidly in `bake` only for `rwgpu shot --pose` (baking a separate
   mesh per heading and per pose). For hundreds of walking pedestrians in a city, each person needs **one baked
   mesh per palette** shared across every heading and every pose, with smooth two-bone skinning near joints in the
   vertex stage and the exact same arithmetic in the CPU reference renderer.
2. **A deterministic sound list beside the render list:** every sound and piece of music must be produced by the
   simulation from world state and events — inspectable by agents, assertable in playtests (including a car's
   engine pitch rising with speed and a `hit` sound on impact), and playable in browsers via Web Audio with zero
   new crate dependency. Native audio stays a separate owner decision until candidate crates are measured.

## Decision

1. **Skinned models from `[[part]]` + `parent` (`rwgpuengine_render::skin`, behind `#[cfg(feature = "look")]`).**
   - A model whose shapes have at least one multi-part `[[part]]` hierarchy (`parts.len() >= 2` — a part with a
     `parent`) builds a deterministic `Skeleton` of up to `MAX_BONES = 16` bones (bone 0 is root `"body"`, then
     parts in parent-before-child order). Models without a `parent` chain (such as cars or flat-part models) take
     the existing rigid bake path and stay bit-for-bit identical.
   - A skinned model is baked **once at rest**, centered at `[0, 0, 0]` in local metres (`Model::skin_cell`). Each
     vertex receives a packed two-bone weight (`b0 | (b1 << 8) | (w1_u16 << 16)` in `Baked::skin`): vertices within
     `BLEND_METRES = 0.12` m of a child bone's joint pivot smoothly blend `0.5 * (1 - d / 0.12)` onto the parent
     bone; all others stay 100 % on their own bone.
   - Each skinned `Instance` carries `skin_base: u32` indexing its bone palette in `RenderList::skin_bones`
     (`Vec<BoneMat>`, 3 × 4 `f32` affine matrices computed using owned `sin_cos_deg64`). Heading rotation composes
     at bone 0 and propagates down the parent chain, so one baked mesh serves every heading and every walk phase.
   - Walking pedestrians (both `[traffic]` people and free entities with a `walk_phase` prop or `Body::stride`)
     pose with E10's sinusoidal stride (`pose_walk_into` when moving, `pose_idle_into` when standing);
     `RenderList::pose` re-poses skinned instances for `rwgpu shot --pose`.
   - **CPU reference and GPU parity:** `reference.rs::push_skinned_model`, `look/mod.rs::casters`,
     `players/rwgpuengine_gpu/src/shader.wgsl` (`vs_model_skinned`), and `look.wgsl` (`vs_model_sun_skinned`)
     apply the exact same linear-blend skinning to positions and normals and pass baked `face.color` for the
     structure pass. Skinned weights pack into the existing `ModelVertex` bytes `16..20` (`extra`), keeping
     `ModelVertex` at 40 bytes and `ModelInstance` at 16 bytes with zero growth for unskinned draws.

2. **The sound list beside the render list (`rwgpuengine_sim::sound`).**
   - `SoundList { sounds: Vec<SoundItem>, music: Option<String> }` (`MAX_SOUNDS = 64`), built from `World` by
     `sound::build(world)` (exposed via `Session::sound_list()` and `rwgpu inspect --sounds`):
     - Every enabled driving body (`World::drivers`, O(cars), never scanning all entities) emits a looping
       `"engine"` sound at its world position `[x, y, z]`, with `pitch = 0.75 + 1.25 * clamp(speed / top, 0, 1)`
       and `volume = clamp(0.18 + 0.52 * frac + 0.15 * throttle.abs(), 0.18, 0.90)`.
     - New body collisions (`>= 0.5 m/s` in `world/physics.rs`) emit a one-step `"hit"` sound carrying the entity,
       position, and speed-scaled volume/pitch, independent of `Watch`.
     - Game code emits one-step or looping sounds and sets background music through `Step::play_sound`,
       `Step::loop_sound`, `Step::set_music`, and `Step::music`. `World::music` hashes with tag `0xA7` only when
       `Some`, preserving every earlier state hash.
   - Playtest `[[expect]]` adds optional keys `sound`, `volume_min`, `volume_max`, `pitch_min`, `pitch_max`, and
     `music` (validated in `load/playtest.rs`, omitted from `Debug` when unset so all 705 existing corpus pins
     hold).

3. **Web Audio in both web players (zero crate).**
   - `rwgpuengine_web` (`rwgpu_sounds`) and `players/rwgpuengine_player/src/web.rs` (`sounds()`) serialize the
     current `SoundList` to JSON; `web/player.js` and `players/rwgpuengine_player/web/player.js` synthesize
     looping engine oscillators (sawtooth + lowpass scaled by `pitch`/`volume`), one-shot hit thuds and chimes,
     and ambient music directly via browser Web Audio API (no crate, no asset files).
   - `players/rwgpuengine_player/web/check.mjs` runs `examples/car_yard` in headless Chrome and verifies Web Audio
     support, live engine voice tracking, rising pitch with acceleration (`maxPitch > minPitch + 0.25`), and a
     triggered `hit` voice on wall impact.

4. **Native audio deferred to owner decision (measured, not added).**
   No crate was added to `players/Cargo.toml`. Three candidate crates were measured offline against `players/`
   using `xtask`'s exact `cargo tree -e normal` count and stripped arm64 macOS release builds (`debug = false,
   strip = true`).

## Measurements

### Skinned people (`players/gpu_check`, 1920 × 1080, Apple M5 Pro Metal, `examples/district`)

| test | pose CPU | bone upload | GPU static | GPU upload | budget / target |
|---|---:|---:|---:|---:|---|
| 100 skinned people (13 bones, ~272 tris) | 0.032 ms | 62,400 B | 3.15 ms | 3.14 ms | <= 4.0 ms (full 6 × 5 district) |
| 1,000 skinned people (13 bones, ~272 tris) | 0.322 ms | 624,000 B | 6.35 ms | 6.90 ms | E10 study order: ~0.19 ms pose |

Across 5 new `skin:` parity scenes (day, night, wet night, explicit `--pose`, iso):
- Structure: **1 to 2 pixels apart, 0 off an edge** (limit: 64)
- Look: **9 to 274 ppm > 8 levels apart** (limit: 1,000), **0 to 6 off an edge**, mean **0.048 to 0.101** (limit: 0.500)

### Native audio crate candidates (measured outside repo, NOT added)

Baseline `players/` normal tree (`cargo tree -e normal`): **106** crates on Linux (`85` macOS, `88` Windows),
**6** proc-macro crates on Linux and Windows (`5` macOS). Limits: `players.crates = 130`,
`players.proc_macro_crates = 6`.

| candidate | net crates (Linux / macOS / Win) | total max crates / 130 | net proc-macros | total max proc-macros / 6 | arm64 binary delta |
|---|---:|---:|---:|---:|---:|
| **`cpal 0.18.2`** (recommended: device output + owned mixer/synth) | +4 / +8 / +2 | **110 / 130** | **+0** | **6 / 6** | **+208,912 B** |
| `rodio 0.23.0` (`features = ["playback"]`, no Vorbis) | +8 / +12 / +6 | 114 / 130 | **+0** | **6 / 6** | +394,176 B |
| `rodio 0.23.0` (`features = ["playback", "vorbis"]`) | +19 / +22 / +17 | 125 / 130 | +1 (`multiversion_no_op`) | **7 / 6 (OVER)** | +394,176 B+ |
| `kira 0.12.6` (`features = ["cpal", "ogg"]`) | +20 / +24 / +18 | 126 / 130 | +1 (`pastey`) | **7 / 6 (OVER)** | +429,728 B |

**Recommendation for owner:** adopt **`cpal 0.18.2`** (native-only) with a small owned software mixer/synth
matching the web players' Web Audio voices: +4 crates max, **0 new proc-macros** (stays within `6 / 6`), and half
the binary size of `rodio`/`kira`. If an off-the-shelf mixer without Ogg is preferred, `rodio` with
`features = ["playback"]` also adds 0 proc-macros (+8 crates, +394 KB). Adding Ogg/Vorbis via either `rodio` or
`kira` would require raising `players.proc_macro_crates` from 6 to 7.

## Consequences

- `examples/district/tests/walk.toml` pins a street-level shot (`examples/district/tests/refs/district_walk.png`,
  239,619 B) of 300 skinned walking traffic pedestrians and 3 foreground walkers casting animated shadows.
- `examples/car_yard/tests/sound.toml` passes natively and in wasm32, asserting the car's engine pitch rising from
  0.750 at idle to 0.916 at frame 40 and 1.273 at frame 140, a `hit` sound on frame 154, and silence after impact.
- `grid-builder` CPU web module stays free of skinning code (`#[cfg(feature = "look")]`).
- Every existing state hash, reference picture, and earlier corpus pin holds unchanged.

## When to revisit

- When the owner chooses the native audio crate (`cpal` vs `rodio` playback-only vs raising `proc_macro_crates`
  for Vorbis/Ogg).
- When a reference game needs baked sample playback (WAV/Ogg assets) in addition to synthesized sounds.

## Amended 2026-12-10: native sound on `cpal` (Q38, piece N10)

The owner chose `cpal` (Q38). Point 4 above stands as the record of what was weighed; this is what was built.

- `cpal = "=0.18.2"` is in `players/Cargo.toml` and `players/rwgpuengine_player/Cargo.toml` under
  `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`: nothing changes in `crates/`, `rwgpu` or any
  wasm module.
- `players/rwgpuengine_player/src/audio.rs` holds a `Mixer` that needs no device and uses only owned math
  (`rwgpuengine_core::math::sin_cos_deg`, an exact series for `exp_neg`; no `unsafe`, no libm). It plays the
  web players' voices: a looping engine hum (sawtooth through a one-pole lowpass, scaled by `pitch` and
  `volume`), a falling triangle thud for `hit` and `crash` (115 to 42 Hz, 0.19 s), a rising sine chime
  (440 to 660 Hz, 0.19 s) and a soft 110 Hz triangle for music. Its tests check that pitch and loudness
  follow the list, that voices decay to silence, the stereo interleaving, and a pinned sample hash of 24
  mixed steps (`0xb9a5c0a4116ec646`), the same in debug and release builds.
- `AudioOut` opens the default output device in a window (`window.rs`), takes the session's `SoundList` at
  every step and fills the device's buffers from the mixer through `try_lock` (silence when the lock is
  busy), for `F32`, `I16`, `U16`, `I32` and `F64` output. Headless runs (`--headless`, `gpu_check`) never
  open a device. With no device (the CI runners), it says so once on stderr, reports `audio.active =
  false` in the player's summary, and every playtest and replay runs as before.
- Linux CI installs `libasound2-dev` for `alsa-sys`.
- Measured: `rwgpu-player` (arm64 macOS, stripped release) 6,776,416 to 7,050,288 bytes (+273,872);
  `lantern-quarter-player` 6,827,312 to 7,101,248 (+273,936). Heard on a laptop's speakers (48,000 Hz, two
  channels) with `rwgpu play examples/district --frames 90`, Car Yard's `tests/sound.toml` and Lantern
  Quarter's `tests/deliver.toml`. `players.crates` and `players.proc_macro_crates` stay within 130 and 6 on
  every target; the wasm32 tree and the web downloads are unchanged.
- **When to revisit**, now: when a reference game needs sounds from files (WAV, Ogg) or stereo placed by
  where a sound is in the world, beside the synthesized ones.
