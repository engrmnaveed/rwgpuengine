# ADR 0045: Versions, compatibility promises, and releases (piece E3)

- Status: **accepted** by the owner on 2026-12-14 (decisions Q41 to Q43), as proposed the same day by
  Neon (piece E3 of the plan, piece N24 of batch 4) with the owner's answers below written in.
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

## Decision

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
- When a patch version is written (`0.2.0`), `rwgpu check` warns (`W0205`) **when it matters** (Q41): the
  running `rwgpu` is older than the pin, or of another minor, or newer within the minor while the release
  notes of a version between them say it changed state hashes (`changes_state_hashes = true`; `rwgpu` holds
  its own releases' notes). A newer patch that keeps section 1's promise is silent. The hint says `set engine
  = "<running>" once the project works with this version`. Because `W0205` is a warning, `check` still
  passes so an app or agent can inspect and test a project before re-pinning.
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

## Decided by the owner (2026-12-14)

1. **W0205 warns when it matters** (Q41), as section 2 says, not on every patch difference: the warning
   always means something to act on.
2. **One full archive per platform** (Q42): `rwgpu`, both CPU web modules, `rwgpu-player` and
   `web-player/`; `cargo xtask release-pack --agent` stays for a smaller bundle if one is wanted later.
3. **This ADR, and `0.2.0` cut once batch 4 is on `main`** (Q43). `limits_lifted` names the limits of
   `rwgpuengine_core::limits` and the budget rows whose values went up; what a release adds goes in `adds`.
   The release workflow's dry run takes its version from the workspace's `Cargo.toml`.

## Revisit when

- Pre-releases (`0.2.0-rc.1`) or macOS Intel (`macos-x86_64`) / Linux ARM64 (`linux-aarch64`) archives are needed.
- Code signing / notarization of macOS and Windows binaries is added.
- The `rwgpuengine` crate is published to crates.io (revisiting Q36).
