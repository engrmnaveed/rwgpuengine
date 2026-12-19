# 0048. City traffic with routes: runtime lanes, signals, lazy re-routing, and the drawn-car cap

**Status:** accepted, built (piece E8.3, Q40)
**Date:** 2026-12-14

The [amendment of 2026-12-20](#amendment-of-2026-12-20) supersedes the countdown in point 5 and
records the new limits and checks. The measurements below describe the original implementation.

## Context

[ADR 0040](0040-traffic-and-people-on-the-road-network.md) drives unrouted street traffic on a fixed
`[district]` road network, where cars pick turns at crossings and never leave a baked street grid. A city
builder (Q40, C2–C4 of the city-builder study) needs routed vehicles that drive along the player's own
[`RoadGraph`](0046-city-road-graph-from-cells.md) using paths from the city
[A\* router](0047-city-routes-astar-and-budget.md), obey timed signals at three- and four-way crossings,
keep moving cleanly when the player bulldozes or splits a road mid-trip, and scale to 100,000 simulated
vehicles at under 1 ms per step without scanning every car's future route on a road edit.

## Decision

1. **Feature-gated `CityTraffic` on `RoadGraph` (`world/city_traffic.rs`, feature `city`).**
   - Off in `grid-builder`, `open-world`, and `players/` WebGPU builds so non-city templates add zero wasm
     bytes and keep every existing state hash unchanged (`CityTraffic::is_pristine()` skips hashing tag
     `0xAA` when untouched).
   - Uses `f64` with exact IEEE-754 operations only (`CAR_LENGTH_M = 4.8`, `MIN_GAP_M = 2.0`,
     `ENTRY_CLEAR_M = 6.8`, `ACCEL_MPS2 = 2.0`, `HEADWAY_S = 1.0`, `DEFAULT_GREEN_SECONDS = 12.0`).

2. **Split hot/cold layout and zero-allocation stepping.**
   - Hot motion state is stored in a 24-byte `CarMotion { lane, next_lane, s, v }` array; cold routing
     metadata (`CarMeta { keys: Vec<LaneKey>, at, who, dest_cell, alive }`) lives in a parallel array.
   - Each lane of `RoadGraph` owns a front-to-back `VecDeque<u32>` of car ids. In `CityTraffic::step`,
     lead cars farther than `vmax * HEADWAY_S` from the stop line (where the braking curve already exceeds
     `vmax` identically) and all following cars iterate contiguous slices (`VecDeque::as_slices`) touching
     only 24-byte `CarMotion`. Once warm, stepping allocates nothing.
   - Following cars clamp their ahead reference to `lead_s.min(lane_len)` so a lead car held back at a
     converging lane entry in the move-commit pass can never overlap the car right behind it.

3. **Timed signals at 3+ crossings.**
   - Crossings with `RoadNode::signal` (`degree >= 3`, ADR 0046) alternate east-west and north-south green
     phases every `green_frames = round(green_seconds * tick_rate)` (phase staggered by node id).
   - Approaching red lights, cars brake smoothly and come to a clean stop (`v = 0.0`) within 10 cm of the
     stop line; `PendingMove::Turn` re-verifies `is_green` and `has_room` before committing any turn,
     structurally preventing red-light entries and converging overlaps.

4. **Lazy re-routing on road edits (no eager future-route scan).**
   - Every car stores its route as stable [`LaneKey`](0046-city-road-graph-from-cells.md)s `(start, dir)`.
   - When `World::sync_network` rebuilds `RoadGraph` (synced right after `Phase::AfterInput` so game-code
     road edits take effect on the same step, and again at the end of `World::tick`),
     `CityTraffic::sync_to_network` looks up each non-empty lane's `LaneKey` once:
     - Surviving lanes not shortened past their lead car move their `VecDeque` whole (zero heap
       reallocations) and reset `next_lane = NONE_NODE` so lead cars resolve or re-route lazily on
       approach.
     - Lanes shortened by a mid-edge T-junction transfer cars past the new length onto the continuation
       lane (or clamp cleanly) without overlap.
     - Cars standing on a bulldozed segment are immediately evicted (`on_removed_segment == 0`) into a FIFO
       `evicted_queue` and re-routed from the segment's surviving end within the step's route budget.
   - Cars on untouched lanes whose *future* route uses a removed segment are never scanned eagerly. When a
     lead car enters the approach zone (`len - s <= vmax * HEADWAY_S`) with `next_lane == NONE_NODE`, it
     either caches the surviving next lane or lazily re-routes from `lane.to` to `dest_cell` using the
     remaining per-step route budget and `ROUTE_NODES_PER_STEP` (`E0310`). Unreachable destinations mark
     the car `STRANDED_LANE` so it despawns as `stranded` rather than falsely counting as `arrived`. Every
     re-route emits a per-actor `EventKind::Custom` event with `signal = "rerouted"` through `World::wants`
     so playtests can assert `[[expect]] event = "custom" signal = "rerouted"`.

5. **Drawn-car cap with timed fallback.**
   - `drawn_cap` defaults to `16,384` (configurable up to `100,000` via `Step::set_city_traffic_cap`).
   - Trips started at or above `drawn_cap` become `TimedTrip`s whose `remaining_s` counts down from the
     route's `f64` `travel_seconds`. Both `arrived` (drawn) and `timed_arrived` (above cap) are counted
     separately, exposed in `Step::city_traffic()`, `World::audit_city_traffic()`, and `rwgpu inspect
     --network`.

## Consequences

- **Performance (`cargo run --release -p xtask -- sim-bench city-traffic`, Apple M5 Pro, quiet host):**
  - 4 km, 20,000 cars (`19,993` on roads): **0.058 ms median** (0.052 ms fastest, 0.153 ms p99), clean.
  - 8 km, 50,000 cars (`49,997` on roads): **0.291 ms median** (0.213 ms fastest, 0.508 ms p99), clean.
  - 8 km, 100,000 cars (`99,907` on roads): **0.529 ms median** (0.395 ms fastest, 0.772 ms p99), clean —
    almost 2× faster than the 1.0 ms/step study target.
  - Removing the busiest segment under 100,000 cars on 8 km: eager scan of future routes takes **291.11 ms**
    (`2,915` routes affected); graph rebuild + whole-lane `sync_to_network` takes **1.62 ms + 4.78 ms =
    6.40 ms** (45× faster), evicting the 12 cars on the segment immediately (`on_removed_segment = 0`) and
    lazily re-routing 11 approaching cars over the next 600 steps (**0.962 ms median**, 3.450 ms slowest,
    zero violations).
  - Full 1-hour (`216,000`-step) invariant audit on 1 km (2,000 cars, mid-run road removal and restore):
    **880.5 ms total (4.08 µs/step)**, 675 arrivals, 9,358 turns, 14 re-routes, 10 evictions, **0
    out-of-lane, 0 overlapping, 0 on-removed-segment, 0 red-light entries**.
- **Tests & playtests:** 8 unit tests in `rwgpuengine_sim::city_traffic_tests` (including 216,000-step
  release / 7,200-step debug invariant audit) plus an end-to-end playtest in
  `rwgpuengine_runtime::tests::playtest_city_traffic_edit_reroutes_and_stays_clean` that removes a fast
  bridge via `[[input]]` under active drawn + timed traffic and verifies `event = "custom" signal =
  "rerouted"`, `violations = 0`, and identical state hashes across runs.
- **Zero collateral on other templates:** adds zero new diagnostic codes, zero new limits, and **+0 bytes**
  to `grid-builder` and `open-world` wasm modules; no existing state hash, corpus pin, or reference picture
  changes.

## Amendment of 2026-12-20

**Bound all trips in transit.** Reusing a solved route costs no search nodes, so the route budget alone
could leave an unlimited number of timed trips in the world. The [limits table](../../crates/rwgpuengine_core/src/limits.rs)
now holds both the drawn-car ceiling (`CITY_DRAWN_CARS`) and the total in transit (`CITY_TRIPS`).
The latter leaves room for the study's 100,000 commuters plus one simultaneous goods trip per commuter.
A car on a lane, a timed trip and a car waiting to re-route each occupy one slot. Eviction preserves the
slot until the car restarts or is stranded. The first excess departure returns `TripStart::Cut` and calls
`World::cut_step` with E0311. Further starts that step return `Cut`. Trips already accepted continue.

**Schedule arrivals once.** The old countdown visited every timed trip every step and could accumulate
rounding error. `world/city_traffic/timed.rs` groups trips by the first whole tick covering their travel
time, at least one tick after departure. Each traffic step removes just the group due that tick in
submission order. Changing the tick rate reschedules the remaining seconds once. `timed_trips()` still
returns a slice, now in arrival order, with remaining seconds computed on demand. The hostile scene in
`scale_tests.rs` fills every slot, checks one error, tests eviction and re-entry at capacity, and verifies
each simultaneous arrival by id.

**Hash the route that will be driven.** Two cars can have identical positions, speeds, destinations,
route lengths and next turns, then take opposite sides of a block. The city state hash now includes
each car id, its cached next lane, the stable keys from its current lane to its destination, and the
free slots in reuse order. Timed trips contribute their remaining ticks and seconds in arrival order.
This changes hashes for worlds with city traffic. Worlds with pristine city traffic still omit its hash.

**Observe turns independently.** The original audit read a red-light counter that no turn updated.
At each committed turn the audit now checks the approach direction from the lane key against the
signal phase. The driving rule uses the lane's cached axis. A regression test corrupts that cache,
lets a car through on red and checks that the audit still reports the violation after the car arrives.
