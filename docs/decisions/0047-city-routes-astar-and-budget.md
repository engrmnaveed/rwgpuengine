# ADR 0047 — City routes: deterministic A*, per-step budget queue, and node limit

- **Status:** accepted, built (piece E8.2, approved under Q40 / C4)
- **Date:** 2026-12-14
- **Depends on:** [ADR 0005](0005-determinism-model.md), [ADR 0027](0027-events-at-scale-and-limits-on-work.md), [ADR 0034](0034-game-code-in-rust.md), [ADR 0046](0046-city-road-graph-from-cells.md), [city-builder study](../proposals/city-builder.md) (section 4.3, C4)

## Context

In a city builder, thousands of commuters and trucks travel between arbitrary pairs of origins and destinations across an 8 km road network (`RoadGraph`, ADR 0046). Grid-builder road distance fields (`world/roads.rs`, ADR 0034) stay for many-to-one goals (every cart to one market), while point-to-point trips need fast per-trip A* routing bounded so rush-hour demand never stalls a simulation step and no hostile code or map can make one step do unbounded work.

Under owner decision Q40 (point C4), city routes use A* with a per-step budget and queue plus a hard step limit on nodes expanded.

## Decision

1. **Exact whole-number travel cost (`edge_cost`) and consistent heuristic (`rwgpuengine_sim::world::routes`).**
   - Every edge and lane precomputes `travel_cost: i64 = cells * (3_600_000 / speed_kmh)` (microseconds per metre of travel: exact for 5, 10, 20, 30, 40, 50, 60, 75, 80, 90, 100, 120, 150, 200 km/h). Free-flow travel time in seconds is `(cost as f64) * cell_m * 1e-6` (exact `f64`).
   - Heuristic `h(u) = (|u.x - goal.x| + |u.y - goal.y|) * (3_600_000 / net.max_speed_kmh)` is mathematically admissible and consistent for every integer speed `5..=200`.
   - Ties in the binary min-heap `(f, node_id)` break to the lower `node_id`; unreachable pairs reject in `O(1)` via `RoadGraph::connected` without touching the heap.
   - `Router` keeps generation-stamped scratch arrays (`g`, `via`, `stamp`, `closed`) and a reusable `BinaryHeap` so warm searches allocate nothing.
2. **Per-step route budget and deterministic FIFO queue (`RouteQueue`), hashed only when active.**
   - Default budget is `DEFAULT_ROUTES_PER_STEP = 16` routes/step (960 trips/second at 60 Hz; configurable via `World::set_route_budget` / `Step::set_route_budget`).
   - Requests submitted via `request_route(from, to) -> RouteTicket` wait in FIFO order past the budget without error; `World::process_route_queue` serves up to `budget_per_step` per step after `Phase::AfterInput`, and callers claim completed results via `take_route(ticket)`.
   - `RouteQueue` is hashed in `World::state_hash` (tag `0xA9`) only when non-pristine, so non-city worlds keep identical hashes.
3. **Hard per-step node limit (`limits::ROUTE_NODES_PER_STEP = 250_000`, `codes::ROUTE_LIMIT = "E0310"`).**
   - Every node popped by A* across direct `Step::route` / `Step::route_cost` calls and queued searches counts against `ROUTE_NODES_PER_STEP`.
   - Exceeding 250,000 expanded nodes in one step records `ROUTE_NODES_PER_STEP` in `World::limits_hit()`, emits an `error` event (`E0310`), leaves any unfinished queued request at the front of the queue for the next step, and returns `RouteOutcome::Cut` for remaining queries in that step.
4. **Checking-build equivalence, game code API, and CLI inspection.**
   - `Router::dijkstra_field` computes exact shortest-path costs over the same `travel_cost`. Checking builds (`World::check_against_scans(true)`) compare A* results against Dijkstra; unit test `route_tests::astar_matches_dijkstra_on_1000_random_pairs` checks 1,000 random pairs.
   - `RoadGraph::resolve_cell` resolves crossing nodes in `O(log nodes)`, interior straight cells to their nearer endpoint, and adjacent building/lot cells (in `ROAD_DIRS` order) to their road.
   - `Step` exposes `route`, `route_cost`, `request_route`, `take_route`, `route_queue_len`, `route_budget`, `set_route_budget` behind feature `city`.
   - `rwgpu inspect --route X1,Y1:X2,Y2` (also `X1,Y1->X2,Y2`) prints legs (`LaneKey`), cells, distance in metres, free-flow seconds, cost and nodes expanded in text and JSON.

## Measurements (`cargo run --release -p xtask -- sim-bench routes`)

Measured on a quiet host (Apple M5 Pro, load average ~1.7, 2,000 random reachable A* trips per map, 50 random pairs verified against Dijkstra per map):

| map | nodes | edges | mean A* trip | median A* trip | p99 A* trip | 16 routes/step batch | mean expanded | Dijkstra field |
|---|---|---|---|---|---|---|---|---|
| 1 km | 280 | 505 | 1.97 µs | 1.38 µs | 9.08 µs | 0.036 ms | 25.6 | 0.007 ms |
| 2 km | 1,074 | 1,976 | 5.57 µs | 3.17 µs | 32.08 µs | 0.073 ms | 69.0 | 0.021 ms |
| 4 km | 4,177 | 7,771 | 14.25 µs | 6.29 µs | 89.04 µs | 0.190 ms | 235.8 | 0.071 ms |
| 8 km | 16,461 | 30,811 | **41.18 µs** | **17.00 µs** | 273.21 µs | **0.674 ms** | 923.6 | 0.306 ms |

The 8 km mean single trip (**41.18 µs**) is 4.85× under the 200 µs target (`route_us = 200`), and a full 16-route rush-hour step costs **0.674 ms**.

## Consequences

- E8.3 (routed traffic with lazy re-routing) and E8.4 (commuting citizens and goods trucks) share one deterministic, bounded routing layer whose output carries stable `LaneKey`s.
- Existing templates keep zero extra wasm bytes (`city` stays off in `grid-builder`, `open-world` and `players/` web builds).

## When to revisit

- If dynamic congestion weights (travel times depending on live lane occupancy) are added later, keep the heuristic scaled by free-flow `max_speed_kmh` (which stays admissible) or switch to time-dependent edge costs verified against Dijkstra in checking builds.
- If a game needs one-way roads, update `dijkstra_field` to traverse reverse-incidence edges rather than symmetric outgoing lanes.
