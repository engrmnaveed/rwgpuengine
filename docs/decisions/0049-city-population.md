# 0049. City residents, commutes and deliveries

Accepted for E8.4 on 2026-12-20 under [Q40](../open-questions.md#decided).
[Larkmoor](../games/larkmoor.md) needs two rush hours, walkers on short journeys, freight,
and shops whose growth depends on having recently received goods. The
[city study](../proposals/city-builder.md) measured a morning for 100,000 residents.

## Decision

- The simulation keeps residents as data in `World::population()` behind feature `city`.
  A game calls `Step::set_premises` when a lot changes. A home adds residents. A shop or works
  adds jobs. Capacity zero removes the premises. The lowest id seeking work takes the first vacancy
  by lot id. A departing resident releases that job. A closed workplace releases its workers.
  The game chooses what share of new residents work. Larkmoor uses half.
- For each worker the world's seeded generator picks a minute within the two-hour departure
  window. That offset applies at 07:00 and 17:00. An ordered set holds the next departure for
  each worker at home or at work. A step visits due entries and active trips, leaving the rest
  alone. The game calls `Step::advance_population` after movement, with elapsed game minutes.
  Its result supplies the population props of the game. Arrivals write `at_work`, `returned_home`
  and `delivered` through the world's per-actor event checks.
- The [route budget](0047-city-routes-astar-and-budget.md) is shared by route requests, road
  edits under traffic and new trips. A traveller waiting for room on the first lane keeps the
  computed route until the road graph changes. A walk takes the road path from frontage to
  frontage at 1.5 metres a second, up to 800 metres inclusive. The renderer interpolates the
  walker along those corners. Longer trips use [routed traffic](0048-city-traffic-with-routes.md)
  and its timed fallback. A journey ticket in the upper half of the `who` range distinguishes
  a traveller from a later occupant of the same home. A game mixing its own vehicles with
  the population should use the lower half for them.
- A works makes a truckload every six game hours. The shop waiting longest takes the next
  load, ties by lot id. Each end can have one outstanding shipment. Arrival restarts the
  shop's two-day supply clock. Failed deliveries leave that clock alone. The shop's eligibility
  for growth is a rule of the game.
- A game can pause traffic or advance several fixed traffic ticks in a simulation step.
  The traffic clock also drives the signals and walkers. All substeps share the step's route
  budget and accumulate arrival and stranding notices for game code. The
  [limits table](../../crates/rwgpuengine_core/src/limits.rs) bounds the multiplier, residents,
  jobs, lots, trips and search work.
- Resident slots, assignments, departures, journeys, walking paths, cached route keys, freight
  clocks and the traffic clock contribute to the state hash. Unused population state leaves
  existing worlds unchanged.

## Measurement

`cargo run --release -p xtask -- sim-bench population` places 100,000 residents with one job
each in the highway component of the study's 8 km road grid. The 9,000 steps include scheduling,
routing and traffic at normal speed. Generation, rendering and hashing are outside the timer.
The measured mean was 0.624 ms, the 99th percentile 1.507 ms and the slowest step 2.147 ms.
16,389 drove, 1,682 walked and 81,929 travelled by time. At most 16,384 cars occupied lanes.
No one was still waiting to start. The benchmark checks that every person is accounted for and
the traffic audit is clean.

## The street view and its limits

The city render list adds reusable car and truck models in the full band, with headlights
and rear lights. The near band adds pedestrian crossings, signal lenses keyed to the traffic
clock, and skinned walkers. The five car paints and five sets of clothes share the same shape
and skeleton rules. A walker follows the route selected on departure. The road graph is
checked again on arrival for walkers and timed trips. Only vehicles on lanes re-route while
travelling. Heading changes at a right-angle turn are instantaneous. A vehicle already
underway when its lot closes may finish its route, but its old ticket can no longer mark a
resident at work or supply a shop.

The `city: mobility` GPU scenes compare a crossing in daylight, at night and under an
isometric camera. The sparse test map also shows an existing shadow limitation. Flat ground
past the far plane of the sun's depth map can receive a dark band even where the map has
no caster. The city now treats a clear texel as sunlit even past the
last caster, in the CPU and GPU passes. Applying this to the open world would change its existing
night reference and needs separate review.

## Browser code size

The city-builder feature includes the district's procedural building geometry and the
shared chunk cache. It leaves out the district loader, fixed street traffic and collisions.
In isolated local builds with the web profile, removing these unused parts reduced the
engine's CPU module from 1,097,456 to 911,693 bytes. Larkmoor with its game code measured
1,002,013 bytes. Optimizing the rendering and core crates for size with `opt-level = "s"`
measured 866,905 and 956,910 bytes respectively. Those figures are development measurements
before release path remapping. The published limits live in [budgets.toml](../../budgets.toml).
