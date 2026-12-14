# ADR 0045: Versions, compatibility promises, and releases (piece E3)

- Status: **proposed**, 2026-12-14 (piece E3 of the plan, piece N24 of batch 4).
- Relates to: Q25 (first tagged release `0.2.0`), Q36 (out-of-repo games depend on a release tag),
  [ADR 0009](0009-stable-diagnostics.md) (stable diagnostic codes),
  [ADR 0023](0023-release-builds-without-local-paths.md) (release builds without local paths),
  [ADR 0034](0034-game-code-in-rust.md) (game code in Rust), and the desktop studio handover
  ([part 3](../handoff/desktop-app/03-feedback-channel.md)).

## Context

Until now every crate carried `0.1.0`, `rwgpu new` wrote `engine = "0.1"` (major.minor only), `rwgpu new --code`
wrote an unpinned git dependency on `main`, `rwgpu version --json` returned only three fields, and no workflow
assembled release archives or machine-readable release notes. With Q25 approving `0.2.0` as the first tagged
release and Q36 pinning out-of-repo Rust games to release tags, projects, agents, and the desktop studio need a
clear contract for what a version number promises and a reproducible release pipeline across all three systems.

## Proposed decision

### 1. What a version number (`MAJOR.MINOR.PATCH`) promises a project

- **Within one minor series (`0.2.x -> 0.2.y`, patch releases):**
  - Every valid TOML project file that passed `rwgpu check` keeps passing `rwgpu check` with no format
    migration required.
  - Every existing playtest keeps passing with **identical state hashes**, unless the machine-readable release
    notes explicitly set `changes_state_hashes = true` and list each affected behavior/issue in `hash_changes`
    (so a simulation or physics bug fix never silently alters a game).
  - Diagnostic codes are never renumbered or reused (ADR 0009), and the JSON command envelope (`json_format`)
    only adds fields.
  - The `rwgpuengine` Rust crate API stays additive within a minor line.
- **Across minor versions (`0.x.0 -> 0.y.0`, while `0.x`):**
  - May add templates, components, commands, or change file formats. Any breaking format change ships with
    structured `[[migration]]` steps in `releases/<version>.toml`.
- **At `1.0.0` and beyond:**
  - Format and API breaking changes move to major bumps (`1.x -> 2.0`).

### 2. `[project] engine` down to the patch number

- `rwgpu new` writes the full `MAJOR.MINOR.PATCH` version (`engine = "0.1.0"`, and `engine = "0.2.0"` once cut).
- `rwgpuengine_core::parse_engine_version` validates `MAJOR.MINOR.PATCH` (recommended) or legacy shorthand
  `MAJOR.MINOR` (accepted so pre-0.2 projects and examples keep checking cleanly). Malformed strings (e.g.
  `"not-a-version"`, `"0"`, `"0.1.2.3"`) are errors (`E0105`).
- When a patch version is written (`0.2.0`), `rwgpu check` compares down to the patch (`W0205` warning if the
  running `rwgpu` differs, hinting `set engine = "<running>" once the project works with this version`). Because
  `W0205` is a warning, `check` still passes so an app or agent can inspect and test a project before re-pinning.
- `rwgpu new --code` (without `--engine DIR`) writes
  `rwgpuengine = { git = "https://github.com/engrmnaveed/rwgpuengine", tag = "v<ENGINE_VERSION>" }` (Q36).

### 3. `rwgpu version --json`

Returns everything an app (desktop studio, updater, CI) needs in one machine-readable JSON object:

- `version` (`"0.2.0"`), `major`, `minor`, `patch`, `tag` (`"v0.2.0"`), `repository` (`"engrmnaveed/rwgpuengine"`).
- `platform` (`"macos-aarch64"`, `"linux-x86_64"`, `"windows-x86_64"` — matching release archive names), `os`,
  `arch`.
- `json_format` (`2`), `release_notes_format` (`1`), `diagnostic_codes` (count).
- `templates` (list of template names built into this `rwgpu`).
- `players`: `{ "native", "webgpu", "cpu_web", "cpu_web_open_world" }` booleans probing whether each player is
  installed beside `rwgpu` / on `PATH`.

Plain `rwgpu version` keeps its single-line output (`rwgpu <version>`).

### 4. Machine-readable release notes (`releases/<version>.toml`)

Each release has a checked-in source file `releases/<version>.toml` validated by `cargo xtask release-check`
(part of `cargo xtask ci`) and compiled by `cargo xtask release-notes` into `release-notes.json`,
`release-notes.toml`, `release-notes.md` (embedding the TOML block under `<!-- rwgpu-release-notes -->`), and
`SHA256SUMS.txt`:

- Required keys: `format = 1`, `version` (`MAJOR.MINOR.PATCH`), `tag` (`v<version>`), `date` (`YYYY-MM-DD` or
  `"unreleased"`), `summary`, `fixes` (sorted unique positive GitHub issue numbers), `limits_lifted`, `adds`,
  `changes_state_hashes`, `hash_changes` (required non-empty iff `changes_state_hashes = true`), and optional
  `[[migration]]` tables (`from`, `to`, `summary`, `steps`). Unknown keys are errors.
- `xtask/src/release.rs` tests round-trip serialization (`to_json` -> `from_json`) and rejects malformed inputs.

### 5. Three-system release archives and workflow

- `cargo xtask release-pack --out DIR [--version V] [--agent]` builds via `cargo xtask dist` (ADR 0023 path
  remapping + `check_artifacts` on every staged file), packages `rwgpu-<version>-<platform>.(tar.gz|zip)` with
  `rwgpu`, both CPU web modules (`rwgpuengine_web.wasm`, `rwgpuengine_web_open_world.wasm`), `rwgpu-player`, and
  `web-player/`, writes SHA-256 + `<platform>.asset.json`, and smoke-tests the unpacked archive by running
  `rwgpu version --json`.
- `.github/workflows/release.yml`:
  - `build` (Ubuntu `linux-x86_64`, macOS `macos-aarch64`, Windows `windows-x86_64`) and `verify` (assemble
    `release-notes.json` / `SHA256SUMS.txt` and run `scripts/test-fetch-release.mjs`) run as a dry run on every
    pull request.
  - `publish` runs **only** on `workflow_dispatch` with `publish = true` on `main`, verifying `Cargo.toml`
    matches `inputs.version` and `releases/<version>.toml` is dated before tagging `v<version>` and creating the
    GitHub Release.
- `scripts/fetch-release.mjs` (E3's `done_when` script) takes only `--repo <owner/name>`, queries
  `/repos/<repo>/releases/latest`, downloads the host platform archive and `release-notes.json`, verifies both
  against `SHA256SUMS.txt`, extracts and executes `rwgpu version --json`, and prints the version and fixed issues.

## Open questions for the owner

1. **Patch mismatch behavior within one minor (`engine = "0.2.0"` run on `0.2.1`):** should `rwgpu check` emit
   `W0205` on any patch mismatch (exact pin, recommended — matches the desktop studio's per-project upgrade flow
   and stays a non-fatal warning) or stay silent when `running >= engine` within the same minor?
2. **One archive per platform vs split agent/player archives:** `cargo xtask release-pack` currently ships one
   full archive per platform (~5.1 MB compressed on macOS, containing `rwgpu`, CPU web modules, `rwgpu-player`,
   and `web-player/`). Should `0.2.0` ship one full archive per platform (recommended — simplest for the studio
   and users, `rwgpu play` and `export web` work out of the box) or also publish a smaller `--agent` archive?
3. **Cutting `0.2.0`:** confirm when the supervisor should bump workspace `Cargo.toml` to `0.2.0`, set the date
   in `releases/0.2.0.toml`, and run `.github/workflows/release.yml` with `publish = true`.

## Revisit when

- Pre-releases (`0.2.0-rc.1`) or macOS Intel (`macos-x86_64`) / Linux ARM64 (`linux-aarch64`) archives are needed.
- Code signing / notarization of macOS and Windows binaries is added.
- The `rwgpuengine` crate is published to crates.io (revisiting Q36).
