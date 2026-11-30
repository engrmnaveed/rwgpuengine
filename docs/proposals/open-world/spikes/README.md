# Spikes behind the open-world proposal

Scratch programs that produced the numbers in [the proposal](../../open-world.md). They are not engine
code and not part of the gate. Each is its own small Cargo project; build them one at a time, with a
target folder outside the repository (`CARGO_TARGET_DIR=/some/scratch/target`). `frame` and
`motion_rapier` download their dependencies from crates.io on the first build. They use the engine's
`rwgpuengine_core` by path, unchanged (its exact sine and cosine, its RNG, its hash, its JSON reader).

| folder | what it measures | how to run |
|---|---|---|
| `shared/` | What the others share: three kinds of number behind one trait (`real.rs`), meshes from shapes (`mesh.rs`), a model as text (`modeltext.rs`), textures made by rule (`tex.rs`), a district from text (`district.rs`), a CPU reference with exact structure and a look from exact operations (`refcpu.rs`), a comparison of two pictures (`compare.rs`). | `cargo test --release` |
| `models/` | The text the district is made from: a car, a lamp, a tree, a person, and the district itself. | read by `shared` |
| `tool/` | `ow`: checks, measures and draws a model with no GPU (shapes as text, or a glTF file); draws the district with the CPU reference; compares two pictures. The three asset runs used it. | `cargo run --release -- help` |
| `frame/` | The district on wgpu 30.0.2 with the proposed look, natively and in a browser from one code path: what a frame costs feature by feature, the frame's structure against the CPU reference, the look against the CPU reference's and against itself. | native: `cargo run --release -- OUT_DIR`; browser: below |
| `motion/` | Movement off the grid with collisions, owned and simple, on fixed point, `f32` and `f64`; traffic and people on the road network. State hashes and step times. | `cargo run --release` (`--hashes`: only the lines that must be equal everywhere) |
| `motion_rapier/` | The same scenes in a rented library, Rapier 0.36.1 with `enhanced-determinism`. | `cargo run --release` |
| `game_code/` | The smallest game with Rust code on the engine's `Game` trait: how long an edit takes to show, natively and for wasm32. | `./time.sh` |
| `sound_count/` | Nothing to build: the crates three audio libraries would add, counted by `cargo tree`. | see its `Cargo.toml` |

## The frame in a browser

```bash
cd frame
cargo build --profile web --target wasm32-unknown-unknown --lib
wasm-bindgen --target web --out-dir web/pkg "$CARGO_TARGET_DIR/wasm32-unknown-unknown/web/frame.wasm"
node web/run.mjs OUT_DIR          # a headless Chrome on WebGPU; RWGPU_BROWSER names another browser
```

## The state hashes on other targets

```bash
cd motion                                                  # the same for motion_rapier
cargo build --release --target x86_64-apple-darwin  && arch -x86_64 "$CARGO_TARGET_DIR/x86_64-apple-darwin/release/motion" --hashes
cargo build --release --target wasm32-unknown-unknown --lib && node hashes.mjs "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/motion.wasm" --hashes
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld cargo build --release --target x86_64-unknown-linux-musl
docker run --rm --network none --platform linux/amd64 -v "$CARGO_TARGET_DIR/x86_64-unknown-linux-musl/release:/b:ro" ubuntu:24.04 /b/motion --hashes
```

## Choosing what the spikes run (environment variables)

| variable | read by | effect |
|---|---|---|
| `WGPU_BACKEND`, `WGPU_ADAPTER_NAME`, `WGPU_FORCE_FALLBACK_ADAPTER=1` | `frame` | the adapter, as in the [earlier study's spikes](../../3d-architecture/spikes/README.md) |
| `SPIKE_SIZES` | `frame`, `frame/web/run.mjs` | frame sizes; default `1280x720,1920x1080` |
| `SPIKE_QUICK=1` | `frame` | one camera in the cost table and few timed frames: for software adapters |
| `SPIKE_BLOCKS=12x10` | `frame` | a city of that many blocks in place of the district of 6 by 5 |
| `SPIKE_PEOPLE=100,1000,10000` | `frame` | that many more walking people, posed again every frame: the cost table of people only |
| `SPIKE_KIT=FOLDER` | `frame` | the car, lamp, tree and person from that folder's text (`../records/text-models` are a cold agent's) |
| `RWGPU_BROWSER`, `SPIKE_FLAGS` | `frame/web/run.mjs` | the browser and its flags |

## On GitHub's runners

`.github/workflows/open-world-probe.yml` builds the spikes on GitHub's hosted runners, which have no real
graphics card, and prints to each job's summary: the state hashes of `motion` and `motion_rapier` on real
x86-64 hardware, the CPU reference's picture hashes (the same bytes on every system, or not), and the
frame on the runner's adapter (Mesa lavapipe, WARP, Apple's virtual GPU) against the CPU reference. It
uploads the GPU frames as raw RGBA so the adapters' pictures can be compared (`ow diff`). It runs on pull
requests that touch this folder or the workflow.

## Results

The numbers, with the time each was taken, are in section 3 of [the proposal](../../open-world.md). The
probe's run 46432244441 (2026-11-30) is where the runners' numbers come from: the state hashes of
`motion` and `motion_rapier` and the CPU reference's picture hashes were equal to this Mac's on all three
runners. On the macOS runner's Apple Paravirtual device the GPU's frame was wrong (two thirds of the
owners differ from the reference); the frame spike prints a section "Variants" that draws it five more ways
to narrow that down.

`ow city 60x50` prints what a city holds and a drive across it. `ow diff A.rgba B.rgba 1280x720` compares
two frames; `ow sheet` puts pictures side by side.

## Assets

No model and no texture file is in the repository. The three asset runs are recorded in
[../records/](../records/), with the source and licence of every file an agent fetched and how it is
fetched again.
