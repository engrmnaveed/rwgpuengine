# Spikes behind the city-builder proposal

Scratch programs that produced the numbers in [the proposal](../../city-builder.md). They are not engine
code and not part of the gate. Each is its own small Cargo project; build them one at a time, with a
target folder outside the repository (`CARGO_TARGET_DIR=/some/scratch/target`). None downloads anything:
`city_sim` and `engine_today` use only the engine's own crates, by path and unchanged, and `city_frame`
uses the players' crates with the players' own lock file. What each printed on 2026-12-11 is in
[results/](results/README.md).

| folder | what it measures | how to run |
|---|---|---|
| `city_sim/` | A city builder's simulation, owned, integer-only and new: road cells a player draws and the graph derived from them; one trip by A* and one field by Dijkstra; cars on lanes that carry their route, with lights; a road removed under traffic and the cars re-routed; citizens who commute with a cap on drawn cars; lots that grow by rule with demand and land value from parks by road distance; a budget. State hashes for every target. | `cargo run --release` (`network`, `routing`, `flow`, `edit`, `growth`, `commute`; `--hashes`: only the lines that must be equal everywhere) |
| `engine_today/` | What the engine gives a city builder today, at a city's sizes: the grid builder's road prefabs on 8 m cells, game code's road fields (`World::way`, ADR 0034), houses spawned with `place = { touching = ["road"] }` (ADR 0031), a step of a world of still entities; and the open world's lane traffic (ADR 0040) on a district of up to 96 x 80 blocks. | `cargo run --release` (`roads`, `traffic`) |
| `city_frame/` | A city of 11,000 to 182,000 buildings from the engine's own `[district]` (ADR 0039), streamed by distance in three sets of bands and drawn by the players' wgpu renderer at 1920 x 1080 in the open world's look, from five camera heights, two of them past the engine's zoom clamp; with `--cpu`, the CPU reference's frame of two views. | `cp ../../../../../players/Cargo.lock . && cargo run --release --offline -- --cpu` |

## The wasm build and the other targets

```bash
cd city_sim
cargo build --release --target wasm32-unknown-unknown --lib
node hashes.mjs "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/city_sim.wasm"   # the same hash lines as --hashes
cargo build --release --target x86_64-apple-darwin && arch -x86_64 "$CARGO_TARGET_DIR/x86_64-apple-darwin/release/city_sim" --hashes
```

## Why `city_frame` names the players' crate `aa_players_gpu`

Cargo decides which workspace a path dependency belongs to from the workspace roots it has already read.
The engine's crates under `crates/` belong to the repository's root workspace; read first, that root
claims `players/rwgpuengine_gpu` too, which then cannot inherit `wgpu` (only the players' workspace
declares it). Dependencies are read in the order of their names, so the players' crate is given a name
that sorts first. No manifest of the engine changes.
