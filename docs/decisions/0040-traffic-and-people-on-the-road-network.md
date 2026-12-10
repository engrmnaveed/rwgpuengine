# ADR 0040: Traffic and pedestrians on the road network

- **Date:** 2026-12-10
- **Status:** accepted, built (piece N3 / E7.6)

## Context

An open-world district ([ADR 0039](0039-districts-from-text-and-streaming.md)) builds a road network of
directed lanes and crossings across the whole city. Driving a hundred cars and three hundred pedestrians
through full ground-plane physics ([ADR 0038](0038-owned-physics-on-the-ground-plane.md)) would spend most
of the 0.5 ms simulation budget on cars simply following straight lanes and stopping at red lights. The
open-world study (proposal sections 3.5 and 4.10) showed that lane traffic is O(1) per car when each car
asks only its own lane who is ahead and its crossing whose turn it is, handing over to physics only when
contact with a physics body (such as the player's car) happens.

## Decision

1. **Format (`[traffic]`).** An `open-world` scene with `[district]` may declare a `[traffic]` table:
   `cars`, `people`, optional `car_prefab` and `person_prefab`, `green_seconds`, `speed`, `walk_speed`,
   `near_radius`, and `seed`. `[traffic]` outside the `open-world` template or without `[district]` is
   `E0105`. Unknown prefabs are `E0201`. Load limits are `20,000` cars (`TRAFFIC_CARS`) and `50,000` people
   (`TRAFFIC_PEOPLE`, `E0209`). Without custom prefabs, five deterministic sedan and pedestrian palettes
   (reusing the engine's baked model path) are built in.
2. **O(1) lane simulation (`rwgpuengine_sim/src/world/traffic.rs`).** Active cars live in per-lane
   `VecDeque`s strictly ordered front-to-back (`s` decreasing); each car updates in O(1) against only the
   car immediately ahead on its lane and its crossing's signal (`Crossing::green`). A car never enters a
   crossing on a red light or when the next lane lacks 7 m of entry clearance. Pedestrians walk along each
   lane's right-hand pavement strip (`Lane::pavement_point_at`) and cross on green. Per-step updates are
   bounded by `TRAFFIC_UPDATES_PER_STEP` (`50,000`, `E0309`) with zero per-step heap allocation in steady
   state. `World::tick` runs `run_traffic` right before `run_bodies`.
3. **Broad-phase & handover to physics (`world/physics.rs`).** `DistrictWorld::block_lanes(bx, by)` indexes
   lanes per block in O(1). During `run_bodies`, each physics body tests only the cars and pedestrians on
   lanes overlapping its blocks (verified against a full scan of every car and person when
   `World::checking()` is enabled, per [ADR 0026](0026-cell-index-and-the-world-in-modules.md)) and counts
   every test against `CONTACT_TESTS_PER_STEP` (`E0308`). On contact, the struck car or pedestrian leaves
   its lane, spawns as a real `Body` entity (`traffic_car_N` / `traffic_person_N`) in `World::entities` and
   the cell index, trades momentum via `push_pair`, and writes a `hit` event through `World::wants`. Per
   Lantern Quarter L2, touching a pedestrian nudges them aside and caps the striker's speed to `2 m/s`.
4. **Rendering and live signals (`rwgpuengine_render/src/list.rs`).** Active traffic cars (within 260 m of
   the camera eye), pedestrians (within 160 m, on the kerb), and live glowing crossing signal lenses (within
   90 m, matching `Crossing::green`) are emitted into `RenderList::instances` using `free_models` so grid
   traffic shares ~20 baked models and requires zero new GPU code in `players/rwgpuengine_gpu`. Scenes
   without `[traffic]` keep static crossing signals unchanged.
5. **Template gating.** Traffic stays inside the `district` feature (off in the `grid-builder` web module)
   and is included in `open-world`.

## Measurements (Apple M5 Pro, release)

- **1× traffic** (6 × 5 blocks, 120 cars, 300 people): median **1.04 µs/step** (fastest 0.96 µs, p99 1.50 µs).
- **10× traffic** (19 × 16 blocks, 1,200 cars, 3,000 people): median **11.00 µs/step** (fastest 9.50 µs;
  open-world study reference: 23 µs).
- **Combined open-world step** (6 × 5 district + 120 cars + 300 people + 100 active bodies): median
  **330.54 µs (0.331 ms)**, fastest 291.79 µs (within the 0.5 ms simulation step budget).
- **1-hour invariant audit** (`216,000` frames at 60 Hz, 120 cars, 300 people): **215.5 ms total**
  (1.00 µs/step), **35,781** car crossings, **22,352** pedestrian crossings, **0** cars out of lane,
  **0** overlapping cars, **0** red-light entries.
- **CPU vs GPU parity** (`district/tests/streets.toml`, day 14 h and night 22 h, Metal): **0** structure
  pixels apart of 230,400, **0** look pixels more than 8 levels apart, max diff 1 level, mean 0.001.
- **Examples & playtests:** `examples/district/tests/streets.toml` (street crossing at frame 120,
  `district_streets.png` 242 KB), `examples/car_yard/tests/traffic_handover.toml` (player car colliding with
  `traffic_car_70` at frame 41, bit-identical native and wasm32). Earlier scenes and hashes unchanged.
