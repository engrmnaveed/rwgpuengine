# Direct Rust for a small game — 2026-12-27

We wanted to know how much work a game could avoid by specializing two parts of a Rust stack.
We measured simulation and graphics separately. The simulation uses no GPU. The graphics test
uses no game engine. Adding the two results would give a misleading frame time.

## Results

All times are in microseconds. Each entry is the median of three run medians, rounded for display.
Lower is faster. The runs used the public [engine at 986de59](https://github.com/engrmnaveed/rwgpuengine/tree/986de59433f79f99957ca3eaf28f82ceed5f9858),
Rust 1.100.0, release mode with LTO, macOS 27.2 and one Apple M5 Pro.

| Timed work | General path | Specialized path |
|---|---:|---:|
| Coin Vault, 790 simulation steps | 193.59 in the engine | 0.54 on the fixed board |
| Encode and submit 1,024 draws | 66.94 through wgpu | 44.35 through Metal |
| Same draws through completion | 295.31 through wgpu | 261.36 through Metal |
| Encode and submit one instanced draw | 12.89 through wgpu | 7.30 through Metal |
| Same instanced draw through completion | 157.33 through wgpu | 145.41 through Metal |

The direct API saved about 34 µs through completion with separate draws and 12 µs with one draw.
Batching within wgpu saved 138 µs. In this scene, changing how we submitted work mattered more
than changing APIs. Real games can spend most of their time on shading, memory access or other work.

## Coin Vault

The [driver and fixed board](direct-rust/src/bin/vault.rs) use the [four existing
playtests](../../examples/coin_vault/tests/) and the same predecoded input frames.
Before timing, the driver checks gameplay at the start and after every step, including the
player and crate locations, cooldown, remaining coins, counter, text, door, pressure plates
and chest. It checks the engine's final state hashes against its usual scripted runs. The
specialized board does not produce an engine hash.

Two warm-up pairs precede 12 paired trials per run. The first implementation alternates.
Each side processes 256 copies of the four scripts per trial. The timer excludes initialization,
disk access, parsing, scripting, verification, destruction and rendering. Each update consumes
an input and exposes the resulting state through Rust's `black_box`.

Only 74 of 790 steps attempted movement. The fixed board can return immediately on most steps.
It hardcodes one 8 by 6 map, reuses the engine's input types and implements just the rules exercised
here. The engine also maintains general spatial indexes, evaluates configurable rules, enforces
limits and emits 212 structured events. This comparison measures the cost of choosing those
different capabilities. It does not isolate a language feature or predict a whole game's speedup.
Even the general path averaged just 0.245 µs per step.

## Graphics

The [draw driver](direct-rust/src/bin/draw.rs) renders a 32 by 32 grid of white tiles on black,
offscreen at 512 by 512 in RGBA8. Both Rust paths issue the same six vertices per tile, once as
1,024 draws and once as a single instanced draw. Both use Metal on the same named adapter.
Shaders compute positions from vertex and instance indices. After warm-up, both outputs have to
match all 1,048,576 expected bytes in each configuration.

For each configuration, one warm-up batch per path precedes 20 pairs of 50 frames. Order alternates
within pairs. Submission spans command buffer creation, encoding and queue submission. Completion
includes that same work and waiting for the submitted frame. Every frame finishes before the next.
This measures serialized wall time, including driver and synchronization costs. Pipeline creation,
readback, presentation and uploads are outside the timer. There is no claim about GPU-only time,
sustained pipelined throughput or a port of rwgpuengine to Metal.

The direct version uses Apple-specific bindings and unsafe operations. [wgpu](https://github.com/gfx-rs/wgpu)
offers portability and safety that this version gives up. The [Orbis profiling report](https://github.com/sargunv/orbis/issues/195)
also distinguishes driver work from data transfers and application choices. The [Rust book's loop
and iterator comparison](https://doc.rust-lang.org/book/ch13-04-performance.html) illustrates why
counting abstraction layers alone is a poor performance model.

## Reproduce

The [standalone package](direct-rust/Cargo.toml) stays outside the engine and player workspaces.
The graphics target needs macOS and a Metal device. The simulation runs independently.
Run from the repository root.

```bash
cd docs/experiments/direct-rust
cargo run --release --bin vault
cargo run --release --features graphics --bin draw
```

For the recorded runs we built both binaries, then ran `draw` followed by `vault` three times.
See [run 1](direct-rust/run-1.txt), [run 2](direct-rust/run-2.txt) and [run 3](direct-rust/run-3.txt)
for every measured pair. For example, the three wgpu completion medians with one draw ranged
from 154.14 to 169.07 µs. A different computer, driver or dependency resolution may change the results.

## What this leaves open

The original [agent experiments](README.md) demonstrate that agents can build games with this
engine. This study timed running code. It did not compare how quickly agents wrote, debugged
or maintained the two approaches. A fair productivity study would give comparable agents the
same briefs and acceptance tests and count elapsed time, corrections, defects and porting effort.
The decision to prioritize small, purpose-built Rust programs is a research direction.
