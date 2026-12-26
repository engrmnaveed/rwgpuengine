# Ship a Rust game independently

Use a game you trust. Cargo may run its build scripts. Start with a project from
`rwgpu new --code` that exposes `pub fn game() -> Game` from `src/lib.rs`. You need Rust with
the wasm32-unknown-unknown target, Node, the [player build prerequisites](../README.md#quick-start-from-source)
and a source checkout with the external packaging command. The game can depend on the public
v0.3.0 release or a local engine checkout.

## Work in the game

Inside your game's directory, use its own command. A generic player cannot supply your systems.

```bash
cargo run --release -- check .
cargo run --release -- test .
cargo run --release -- serve .
```

A green `test` should include a wasm32 comparison. A warning about a skipped web build means
you have verified only native play. Restart the server after editing Rust.

On a build with [rule coverage](reference/cli.md#rwgpu-test), add `--coverage --json` to the test
command. Each row names a scene, line, sender and signal. Look for never reached wiring, conditions
that always skipped, or a dispatch interrupted by a limit. One attempted action counts as a firing
even if placement failed. Add an assertion about its effect or refusal. A full run includes
untested scenes. A file argument or filter limits reporting to the selected playtests.

## Build in the engine checkout

In this example the game is in a sibling directory named `meadow`. Choose a new destination each
time. The first build fetches player dependencies and may install the matching wasm-bindgen tool.

```bash
cargo xtask dist --game ../meadow --out target/meadow-build
target/meadow-build/native/play --input tests/smoke.toml --headless --json
cargo rwgpu serve --site target/meadow-build/web
```

Choose a playtest from your project if it has no `smoke.toml`. Compare the native player's
`state_hash` with the game command for the same input. To verify a web frame, append
`?input=tests/smoke.toml&frames=60` to the local URL for a 60-step test. Append `&renderer=cpu`
to check the fallback. The [player adapter](decisions/0053-external-game-players.md) uses the
game's engine version. The v0.3.0 tag predates portable saves and coverage.

- Give desktop players the entire `native` folder. Run `play` or `play.exe`. Keep the `game`
  subfolder beside the executable. Build separately on each target operating system.
- Upload the contents of `web` to a static host. Use HTTPS or localhost for WebGPU.
- Both folders contain project data, including playtests. Review those files before sharing.
  Leave private information out of projects. These instructions do not sign binaries.

## Recheck the integration

From the engine checkout with a GPU, Chrome and Node, run
`cargo test -p xtask external::tests::external_players_share_a_starters_state -- --ignored`.
It creates an independent starter, packages it and checks that the headless native player,
WebGPU and the CPU fallback reach the same state under a non-root URL.
