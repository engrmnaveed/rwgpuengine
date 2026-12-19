# 0050. Zoning, building growth and park coverage by road

Accepted for E8.5 and E8.6 on 2026-12-20 under [Q40](../open-questions.md#decided).
The [city study](../proposals/city-builder.md) assigns demand and money to the game.
[Larkmoor](../games/larkmoor.md) needs a street that grows, loses its buildings when cut off,
and gains value within 600 metres of a park.

## Decision

- `Step::paint_lot` places a 2 by 2 zone on buildable cells. A cell index holds its four cells
  under a stable lot number. The nearest road along a face sets its frontage, with ties in
  [road direction order](0046-city-road-graph-from-cells.md). A second row fits behind the
  first. The road is at most three cells from the nearer row of cells, four from the farther.
- `Step::grow_lots` visits lots in rotation once a step, up to the
  visit budget in [the limits table](../../crates/rwgpuengine_core/src/limits.rs). A connected lot asks game code about demand, supply
  and land value. After the first building, each rise waits a game day, up to level three.
  A building empties a day after loss of access is observed, unless access returns first.
  Bulldozing a building keeps its zone and waits a day before regrowth. Removing a park frees
  the site. The game receives the changes to update its premises. The log records `grew`,
  `rose` and `emptied` as custom signals.
- A park adds 601 minus the whole metres travelled along roads at every frontage within
  600 metres, including its own. Contributions add. Travel speed has no effect. A breadth-first
  walk over unit road cells measures even a frontage halfway along one long segment exactly.
  Opening and closing a park add and subtract its field. After a road edit, compare the old
  and new component grids, find the changed road cells and revisit parks within reach of their
  bounding rectangle. A changed extent or sparse grid requires a fresh field.
- Lot ids, frontages, levels, timers and the rotation cursor are state. The occupancy index,
  level counts, components, coverage and rendering revision can be derived. Existing worlds
  without lots keep their hashes. The limits table bounds lots, parks and road cells visited
  for coverage. A failed park placement commits no partial coverage. An interrupted rebuild
  marks its field unavailable and retries from scratch on the next growth or tool action.

## Measurements

`cargo run --release -p xtask -- sim-bench lots` on an 8 km map painted 136,540 non-overlapping
lots including 4,343 parks. Over 8,536 turns, 396,591 buildings grew or rose. Growth averaged
7.94 µs per turn, with 99 percent within 19.58 µs. The slowest turn, 6.60 ms, included compaction
of the event log. Coverage after removing and restoring a central road cell took 1.20 ms
median, excluding construction of the graph. A cold rebuild of every park took 64.65 ms.
The 3 ms target holds for that local edit. Changing the extent remains more expensive.

Checks include hand counts at 592, 600 and 608 metres, overlapping parks, removal, disconnected
lots, each limit, and 100 random edits compared with an independent walk on dense and sparse maps.
