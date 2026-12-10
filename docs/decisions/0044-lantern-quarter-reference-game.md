# 0044 — Lantern Quarter, the open-world reference game

- **Date:** 2026-12-10
- **Status:** accepted, built (piece N7 / E7.8)
- **Relates to:** [docs/games/lantern-quarter.md](../games/lantern-quarter.md) (Q31), [ADR 0033](0033-templates-and-their-budgets.md), [ADR 0034](0034-game-code-in-rust.md), [ADR 0037](0037-the-look-and-its-tolerance.md), [ADR 0039](0039-districts-from-text-and-streaming.md), [ADR 0040](0040-traffic-and-people-on-the-road-network.md), [ADR 0043](0043-skinned-people-and-the-sound-list.md)

## Context

The open-world template (`templates/open-world`) now holds every engine piece designed for it: free places
(ADR 0035), extended models as text (ADR 0036), owned physics (ADR 0038), the three-part look (ADRs 0037,
0041, 0042), streaming districts (ADR 0039), road traffic and pedestrians (ADR 0040), and skinned people with
the sound list (ADR 0043). Until now, `examples/street` stood in as `reference_game` in `template.toml` and in
the open-world budget rows.

[docs/games/lantern-quarter.md](../games/lantern-quarter.md) (approved in Q31, choices L1–L6) specifies the real
reference game: one night shift of a courier in a 6 × 5 block port city district (`545 × 358 m`, ~620–690
buildings, 120 cars, 300 skinned people), on foot and at the wheel, all art as text, nobody hurt (L2), with
six playtests (`walk`, `drive`, `deliver`, `night`, `streets`, `shift`) and the open-world starter's
`AGENTS.md` complete enough for the E7.9 cold-agent run.

## Decision

1. **Reference game crate and project (`examples/lantern_quarter`, `players/lantern_quarter_player`).**
   - `examples/lantern_quarter` is a root workspace crate (`lantern_quarter`, binary `lantern-quarter`) with
     ten text-only prefabs (`courier`, `walker`, `courier_car` with glowing roof lantern, `marker`, `lamp`,
     `depot_board`, `bench`, `bin`, `postbox`, `tree`), two scenes (`scenes/quarter.toml` at 18:00 dusk with
     `minutes_per_second = 1.0`, and `scenes/night_shots.toml` for fixed-camera 18:00 / 20:30 / 02:00 shots),
     five deterministic Rust systems (`Controls`, `Repairs`, `Jobs`, `Clock`, `Hud`), unit tests, and all six
     playtests.
   - `players/lantern_quarter_player` wraps the game's code in the native (`lantern-quarter-player`) and WebGPU
     web players, wired into `cargo xtask ci`, `cargo xtask gpu`, and `rwgpu export web`.
   - `templates/open-world/template.toml` sets `reference_game = "examples/lantern_quarter"`.

2. **Minimal game-code helpers pulled by Lantern Quarter.**
   - `Step::hits() -> &[Hit]`: exposes new physics collisions above `HIT_SPEED` recorded during the current
     step (derived, capped at 256/step, not hashed) so `Repairs` applies speed-scaled repair costs, stalls both
     cars briefly, and handles L2 zero-harm pedestrian nudges without scanning entities.
   - `Step::set_velocity(id, [vx, vy])`: stops crashed cars cleanly and caps car speed to walking pace while
     touching a pedestrian without altering existing physics impulses or earlier pins.
   - `Step::look_hour()` and `Step::look_hour_at(frame)`: expose the `[look]` clock hour matching
     `LookClock::hour_at` bit-for-bit (not hashed), driving the 18:00–06:00 shift clock and the 04:00 Mill
     Street bakery opening.
   - `Step::follow_camera(center_m, turn_deg, moving)`: sets a derived per-step camera follow target applied by
     `Session::step` within `Session::camera_bound`, settling smoothly behind the courier or car (`turn =
     wrap(225.0 - heading)`) while letting manual drag/two-finger twists look around and swing back when moving.
   - `rwgpuengine` re-exports `DistrictWorld`, `LotCollider`, `PostCollider`, `Lane`, `Crossing`,
     `TrafficWorld`, `TrafficAudit`, `TrafficStats`, `ZoneKind`, and `Hit` under `features = ["open-world"]`.
   - `Player::run_headless` draws frame 0, steps to the end, and draws the final frame once (matching the web
     player's synchronous `replay`), keeping 3,600- and 43,200-step open-world playtests fast on software
     adapters without weakening state or picture verification.

3. **Budgets measured on Lantern Quarter (`budgets.toml`, `xtask/src/lantern_quarter.rs`).**
   - `time.lantern_quarter_load_ms = 1_000` (files -> first frame), `time.lantern_quarter_step_us = 500` (one
     step), `time.look_frame_ms = 1_000` (1920 × 1080 CPU reference frame, day & night),
     `players.look_gpu_frame_us = 4_000` (1920 × 1080 GPU frame, day & night),
     `players.look_gpu_memory_bytes = 400_000_000`, `players.lantern_quarter_folder_bytes = 2_000_000`.
   - No existing budget limit is raised, no crate dependency is added, and no asset is downloaded.

4. **Open-world starter `AGENTS.md` (`crates/rwgpuengine_cli/src/docs.rs`).**
   - Adds an `Open-world games` section documenting `[district]` layout/lane coordinates, `[traffic]` & audit
     invariants, `[look]` clock scaling (`minutes_per_second = 1.0` = 1 game hour per real minute), skinned
     13-bone prefabs, car `body`/`drive` bounds, steering/follow-camera orientation, touch buttons, sounds, and
     playtests for the E7.9 cold-agent run.

## Measurements (Apple M5 Pro, Metal / Chrome WebGPU)

| budget / check | measured on Lantern Quarter | limit |
|---|---:|---:|
| Files -> first frame (`lantern_quarter_load_ms`) | 62 ms (219–248 ms in Chrome) | 1,000 ms |
| Simulation step (`lantern_quarter_step_us`) | 6 µs (0.006 ms) | 500 µs |
| CPU reference frame 1920 × 1080 (`look_frame_ms`) | 262 ms day / 304 ms night | 1,000 ms |
| Native GPU frame 1920 × 1080 (`look_gpu_frame_us`) | 3.189 ms day / 3.468 ms night | 4.000 ms |
| Chrome WebGPU frame 1920 × 1080 (`onSubmittedWorkDone`) | 2.50 ms dusk / 2.90 ms night (p95 5.0 / 4.5 ms) | 6.000 ms |
| GPU memory 1920 × 1080 (`look_gpu_memory_bytes`) | 177,594,212 B (169.4 MB) | 400,000,000 B |
| Exported web folder (`lantern_quarter_folder_bytes`) | 1,302,647 B (508,981 B gzipped) | 2,000,000 B |
| WebGPU vs CPU reference (6 playtests) | 9–122 ppm > 8 apart, mean 0.047–0.072 | 1,000 ppm / 0.499 |
| Three-system `shift.toml` hash (43,200 steps) | `5b7c1da473c6d4cc` (`aarch64` = `x86_64` = `wasm32`) | equal |

## Consequences

- Every open-world budget row is now held against the real reference game (6 × 5 district, 621 buildings, 120
  cars, 300 skinned pedestrians, 5 Rust systems) rather than a single street block.
- All earlier examples, state hashes, corpus pins, and grid-builder budgets remain unchanged.
- Publishing Lantern Quarter on the Pages site (choice L6) remains a decision for the owner.

## When to revisit

- After the E7.9 cold-agent run: any gap the fresh agent hits in `AGENTS.md` or `Step` should be fixed directly
  in `docs.rs` or `rwgpuengine`.
- When native audio lands (separate owner decision), wire Lantern Quarter's `SoundList` chimes, engine hum, and
  `night_harbour` track into the native player as well.
