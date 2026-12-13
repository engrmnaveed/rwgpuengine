# ADR 0046 — City road graph derived from cells

- **Status:** accepted, built (piece E8.1, approved under Q40 / C1)
- **Date:** 2026-12-14
- **Depends on:** [ADR 0005](0005-determinism-model.md), [ADR 0026](0026-cell-index-and-the-world-in-modules.md), [ADR 0034](0034-game-code-in-rust.md), [city-builder study](../proposals/city-builder.md) (section 4.2, C1)

## Context

A city builder lets the player lay and remove streets at run time while thousands of commuters and trucks route over them. Grid-builder distance fields ([ADR 0034](0034-game-code-in-rust.md), `world/roads.rs`) answer many-to-one questions well (every cart to one market), but city traffic needs crossings, straight segments, directed lanes and connected components derived directly from the player's road cells without duplicating placement, picking or cell-index machinery.

Under owner decision Q40 (point C1), the city-builder template starts with straight roads on grid cells (8 m in the reference game) at right angles; curves and free angles wait for a game that needs them.

## Decision

1. **Prefab key `road = { speed = 50 }` (`schema::PREFAB_ROAD`, `id = "prefab.road"`), gated behind the `city` feature** in `rwgpuengine_data`, `rwgpuengine_sim`, `rwgpuengine_runtime`, `rwgpuengine_web` and `rwgpuengine`.
   - `speed` is an integer speed limit in km/h (`5..=200`, default `50`).
   - Enabled copies on cells contribute their covered cells to the road network; `road` on a free thing (`at`) or screen entity (`screen_pos`) is rejected at load (`E0105`).
   - `city` is on in `rwgpu` (`rwgpuengine_cli`) and workspace tests, and **off** in the `grid-builder` and `open-world` CPU web modules and in the WebGPU web player, so no existing template pays a single byte.
2. **Derived `RoadGraph` (`rwgpuengine_sim::world::network`), not part of `World::state_hash`.**
   - **Nodes** (`RoadNode`, 48 bytes flat with inline `[u32; 4]` adjacency — zero per-node heap allocations): any road cell in `(y, x)` order that is not the middle of a uniform-speed straight run (4-neighbour mask not `0b0101` or `0b1010`, or a straight cell whose `-axis` neighbour is also a non-node straight cell of a different speed). A node carries `signal = (degree >= 3)` (crossings of three or more segments carry timed traffic lights in E8.3) and `component` (lowest node id reachable in its connected component).
   - **Edges** (`RoadEdge`): straight runs between two nodes (`a < b`), traced once in `+x` and `+y` only. Speed comes from the interior cells (or `min(speed(a), speed(b))` for adjacent nodes), so a side street meeting an avenue crossing keeps the street's speed with no spurious transition node.
   - **Directed lanes** (`RoadLane`, `2 * edges.len()`): `length_m = cells as f64 * cell_m`, `speed_mps = speed_kmh as f64 / 3.6` (exact `f64` operations).
   - **Stable lane identity (`LaneKey { start: [i32; 2], dir: u8 }`):** every directed lane is named by its starting node cell and cardinal direction (`0=+x, 1=+y, 2=-x, 3=-y`), ordered by `(start[1], start[0], dir)` so `RoadGraph::lane_keys` is constructed in strictly sorted order in linear time without sorting and supports `O(log lanes)` binary search via `RoadGraph::lane_by_key`.
3. **Index-backed rebuild once per step (`World::sync_network`), held to an entity scan.**
   - `Index` tracks `CITY_ROAD` and `road_speed: u16` in the two trailing padding bytes of its 24-byte `Fact` (no growth in `Fact` size), keeps `city_roads: Vec<EntityId>` in id order, and increments `city_road_changes` whenever a city-road entity is added, moved, enabled/disabled or changes footprint/speed.
   - At the end of `World::tick` (after `Phase::AfterSignals`), `World::sync_network` rebuilds `RoadGraph` from `Index`'s compact 24-byte facts without touching `World::entities` when `city_road_changes` advanced.
   - Bounded grounds up to 4,194,304 cells use reusable dense scratch grids (`BuildScratch`); unbounded or larger worlds fall back to a `(y, x)`-ordered `BTreeMap` producing the exact same graph.
   - In debug and checking builds, every rebuild compares `self.network` against a fresh rebuild scanned directly from `World::entities`.
   - `Entity::road` is hashed in `World::state_hash` only when `Some` (tag `18`), so every existing state hash holds unchanged while worlds with different road speeds stay distinct.
4. **Inspection and game code:** `Step::network()` exposes `&RoadGraph` to Rust systems; `rwgpu inspect --network` prints nodes (and signals), edges, directed lanes (with `LaneKey`), and connected components in text and JSON.

## Measurements (`cargo run --release -p xtask -- sim-bench network`)

Measured on a quiet host (Apple M5 Pro, load average ~1.8, `8 m` cells, `8`-cell block pitch, avenue every 4th line at 75 km/h, street at 50 km/h, ~1 in 12 street segments omitted):

| map | grid | road cells | nodes | edges | lanes | components | graph rebuild (median / fastest) | `16,384` `lane_by_key` | `100,000` `lane_by_key` |
|---|---|---|---|---|---|---|---|---|---|
| 1 km | 129 × 129 | 3,887 | 280 | 505 | 1,010 | 1 | 0.045 / 0.044 ms | 0.830 ms | 3.458 ms |
| 2 km | 257 × 257 | 15,026 | 1,074 | 1,976 | 3,952 | 1 | 0.103 / 0.096 ms | 0.575 ms | 3.080 ms |
| 4 km | 513 × 513 | 58,958 | 4,177 | 7,771 | 15,542 | 1 | 0.304 / 0.302 ms | 0.601 ms | 3.342 ms |
| 8 km | 1025 × 1025 | 233,578 | 16,461 | 30,811 | 61,622 | 2 | **1.080 / 1.070 ms** | **0.716 ms** | **4.083 ms** |

Full `World` edit + `World::tick` on 8 km (`233,578` enabled road entities): **1.430 ms median / 1.385 ms fastest** (down from 5.149 ms before reading `Index::facts` instead of `World::entities`), well within the 6 ms target (`network_edit_us = 6_000`).

## Consequences

- Road edits of any size (laying or bulldozing a whole street in one step) trigger at most one graph rebuild at the end of the step.
- E8.2 (A* routes) and E8.3 (routed traffic with lazy re-routing) build directly on `RoadGraph`, `RoadNode::out_lanes`, `LaneKey` and `RoadGraph::lane_by_key`.
- Grid-builder distance fields (`world/roads.rs`) remain untouched for River Town and grid-builder games.
- Existing corpus pins hold for all 10 example projects and every template; only the two prefab unknown-key hint cases (`files/prefab-unused-invalid`, `files/prefab-invalid-from-prefab`) append `, road` to the valid-keys list.

## When to revisit

- If a later city builder needs curved roads, free angles, multi-lane one-way highways or bridges/tunnels crossing over each other on the same `(x, y)` cell (revisit C1 with a multi-layer or free-geometry graph).
- If road edits at > 8 km exceed 6 ms, switch from full-grid pass to dirty-chunk incremental rebuilds held to the full rebuild in checking builds.
