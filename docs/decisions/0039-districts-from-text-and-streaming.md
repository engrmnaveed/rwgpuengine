# ADR 0039 — Districts from text, whole-world simulation, and streaming by distance

- **Date:** 2026-12-10
- **Status:** accepted, built (piece N2 / E7.5)

## Context

An open-world game like Lantern Quarter sits in a district of 6 by 5 city blocks (545 by 358 m, roughly 650–700
buildings) crossed by streets that can bend, and future cities can span many districts tiled side by side.
Writing every building as an individual `[[entity]]` table in TOML would hit scene size limits, bloat files,
and force every block's geometry to stay resident in memory at once. At the same time, the simulation must keep
the whole district active (a car or playtest in the far corner needs colliders and lanes with no camera there),
while the picture must stream geometry in and out by distance so memory stays flat across a multi-district
drive. Both the CPU reference renderer and the wgpu renderer must draw the same baked chunk geometry, and
two buildings must never share a plane (where the two renderers agree only by luck; E10 section 5).

## Decision

1. **A district as text (`[district]`, `[[zone]]`, `[[point]]`, `[[road]]`).** In an `open-world` project
   (E0105 in any other template), a scene may declare:
   - `[district]`: `blocks = [cols, rows]`, `block = [w, h]` (default `[76.8, 57.6]` m), `street` (14 m),
     `pavement` (3 m), `seed`, optional `repeat = [rx, ry]` (tiles a multi-block layout across a larger city),
     and `streets` (street names). Bounded by `DISTRICT_BLOCKS` (16,384) and `DISTRICT_TABLES` (256), reported
     as `E0209`.
   - `[[zone]]`: `kind` (`rowhouses`, `shops`, `offices`, `park`) over a block range `from..to`.
   - `[[point]]`: named world coordinates `at = [x, y]` in metres (duplicate names are `E0203`).
   - `[[road]]`: a polyline road through two or more named `[[point]]`s (`width`, `pavement`); an unknown point
     name is `E0213`.
   A deterministic rule per zone (`rwgpuengine_data::district`) turns each lot's seed into building solids
   across three detail bands: E10's four styles, recessed windows (dark sky-reflecting glass by day, lit warm
   or cool glow at night), pitched and mansard roofs with dormers, projecting bay windows, arches, shutters,
   shopfronts with awnings, office setbacks with terraces and railings, rooftop chimneys/water towers, and
   corner turrets. Every building is inset by `LOT_INSET = 0.02 m` from its lot edges and interior facade
   spandrels are merged between floors so no two faces share a plane.

2. **Whole-district simulation (`rwgpuengine_sim::world::district`).** At load time `World::new` builds
   `DistrictWorld` for the entire district regardless of camera position: every building lot's oriented box
   collider, every kerbside lamp/tree post collider (indexed by block in O(1)), and the road lane and crossing
   network (ready for traffic in N3). Owned physics (`world/physics.rs`) collides bodies against overlapping
   blocks and is checked against a full scan in checking builds (ADR 0026).

3. **Streaming chunks in three bands (`rwgpuengine_render::chunk`, `rwgpuengine_render::district`).** The
   template declares its streaming distances in `templates/open-world/template.toml` (`bands = [90, 260, 900]`
   metres: `Near`, `Full`, `Bare`; dropped past 900 m). Each frame `Session::render_list` asks `DistrictStream`
   for the active `ChunkId`s around the camera eye, building any unseen chunk with the reference's own Rust
   code and dropping chunks whose block left reach or changed band. Both renderers draw the exact same
   `RenderList::chunks`: `reference.rs` projects each chunk's faces and lamps; `rwgpuengine_gpu` uploads each
   unseen `ChunkId` once into unindexed vertex buffers (respecting the macOS runner constraint of ADR 0037),
   frustum-culls chunks conservatively, casts sun shadows from chunks within 220 m using shared
   `look::shadow_rows`, and drops GPU buffers whose `ChunkId` leaves the list.

4. **Coplanar-buildings check (`W0210`).** `rwgpuengine_data::district::check_coplanar_district` checks every
   unique block across all three bands (bucketed by quantized plane with sweep-and-prune) so no two district
   buildings share a face plane, and stage 3 checks placed shaped `[[entity]]` structures in a district scene
   against each other and overlapping district blocks (`W0210`, silenceable per entity with `allow = ["W0210"]`).

5. **Feature gating.** District layout, simulation and streaming live behind the `district` feature (on in
   `rwgpu`, the players, and the open-world CPU web module; off in the grid-builder CPU web module so its
   800,000-byte wasm budget keeps its headroom).

6. **File asset manifest (W4) deferred.** No game in this template loads external binary asset files: every
   model, texture and district is described in text. The W4 file manifest is therefore not built here and
   waits until a reference game actually needs external files.

## Consequences

- `examples/district` demonstrates a 6 by 5 district (545 by 358 m, 650 buildings, all four zones and bent
  Quay Road) from above the roofs; its playtest pins the CPU reference picture (640 × 360, 344 KB), and
  `cargo xtask gpu` holds the GPU renderer to it within the open-world tolerance (1 pixel apart of 230,400,
  mean 0.001 day / 0.000 night on Metal).
- Measured on Apple M5 Pro: cold load to first GPU frame 158.3 ms (budget 1,000 ms); cold chunk build 4.04 ms,
  warm list 0.004 ms; whole-district step with 101 bodies 0.292 ms (budget 0.500 ms); 1920 × 1080 GPU frame
  1.53 ms day / 1.54 ms dusk / 1.53 ms night (budget 4.00 ms) at 125.4 MB GPU memory (budget 400 MB);
  two-lap scripted drive across a 24 × 20 multi-district city (11,313 buildings) holds CPU chunk memory at
  30.56 MB and GPU memory at 113.02 MB flat across laps 1 and 2.
- All earlier examples, corpus pins (except the four cases that used `W0210` as an unregistered warning code,
  updated to `W0291`), and grid-builder budgets remain unchanged.

## When to revisit

- When a game needs external binary assets (meshes, audio files, authored textures): design and build the W4
  manifest then.
- If a city needs vertical terrain (hills, bridges, embankments) or non-rectangular block footprints beyond
  bent roads cutting across the grid: extend `[district]` with elevation profiles and polygon blocks.
