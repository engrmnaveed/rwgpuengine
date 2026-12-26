# Market Day from a public release — 2026-12-27

## Setup

A returning teammate worked in a new external directory with a fresh Cargo home. This is a
distribution and authoring exercise. The builder already knew the engine. Starting with the
macOS archive from [v0.3.0](https://github.com/engrmnaveed/rwgpuengine/releases/tag/v0.3.0),
the builder verified its checksum and ran `rwgpu new market_day --template city-builder --code`.
The project's dependency resolved the public tag at `9dd9110`.

## What the game proves

The town sells produce. A delivery is worth two coins per occupied home up to four homes.
A household arriving after a sale raises only future prices. The first delivery earned four
coins. Three more earned six each. The fair opened once on the fourth delivery at frame 1,849.
Seven expectations in the fair playtest and the starter smoke test passed. The game command's
native and wasm32 states agreed.

The maintainer used the [external build](../shipping.md) to package the same project. A native
program running from a different working directory and Chrome serving the packaged folder
under `/sample/` agreed on both paths, WebGPU on Metal and the CPU fallback.

| Playtest | Frame | State on all three paths |
|---|---:|---|
| smoke | 60 | `6301578f17a680ea` |
| fair | 2100 | `4cb6eb93376d4cb1` |

A second project built against a local engine checkout in a directory with a space in its name.
Its smoke test reached `056863371040fc46`. The repeatable integration test in
`xtask/src/external.rs` covers that path.

## What changed

The project guide now tells a Rust author to use the game's own command before the first
playtest. The generic CLI rejected the systems with E0210 as designed. The starter handles
construction after movement. The guide now explains when those edits reach traffic and
where to put same-step edits. Packaging takes its page from the game's engine checkout,
so a v0.3.0 game keeps the page that works with its public wasm interface.

The desktop package was exercised on macOS only. Signing and store distribution remain open.
