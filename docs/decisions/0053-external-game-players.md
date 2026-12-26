# 0053. Native and browser players for external Rust games

2026-12-27. Accepted for E13, following [game code](0034-game-code-in-rust.md) and
[the workspace split](0021-wgpu-renderer-held-to-the-reference.md).

## Need

The released builder can create a game with Rust systems. A generic native player cannot provide
those systems. Requiring the author to add their game to the engine repository prevents independent
delivery. See [the walkthrough](../shipping.md).

## Decision

Keep the generated game an independent Cargo package. The engine's `cargo xtask dist --game`
resolves the game with Cargo metadata. A short-lived adapter in the game's ignored target folder
builds a native executable and a WebGPU module. Both receive the game's public `game()` factory.
The agent workspace has no dependency on the GPU crates.

For a public release tag, use Cargo's resolved checkout for the player and redirect the adapter's
engine dependency to those same files. This avoids a nested-workspace lookup where Cargo found the
player but missed its GPU crate. For a local engine, use its path directly. Check the resolved
manifests of the facade, runtime and simulation in both dependency graphs. Use the corresponding
page scripts and pinned wasm-bindgen tool. This lets the current packager assemble an older game
without assuming the latest browser interface.

Copy the data files selected by [web export](0025-rwgpu-export-web.md) into the desktop folder
and make the usual six-file web export. The executable locates the data beside itself. Stage the
two folders together, scan their artifacts for local paths under [ADR 0023](0023-release-builds-without-local-paths.md)
and refuse existing output. The game manifest stays unchanged.

## Limits

The input is trusted Rust code and may run Cargo build scripts. The desktop build targets the host.
Application signing, notarization, stores, native cross-compilation and live replacement of Rust
code remain separate work.
