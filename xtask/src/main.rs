//! Dev automation for the rwgpuengine workspace. Run through the cargo alias:
//!
//! ```text
//! cargo xtask ci        everything CI runs, in order (fails fast)
//! cargo xtask repo-check  what must never be committed: home paths, build
//!                       output, oversized files (the first step of `ci`)
//! cargo xtask dist      the release artifacts, with no path of this machine
//!                       (`--agent`: only the rwgpu command and the web module)
//! cargo xtask web       build rwgpuengine_web.wasm (web profile): the CPU player
//! cargo xtask web-player  build the WebGPU web player into target/web-player
//!                       (the players' half; installs the pinned wasm-bindgen
//!                       tool into players/target-tools the first time)
//! cargo xtask smoke     the first-milestone command chain on a fresh project
//! cargo xtask budgets   measure and enforce budgets.toml
//! cargo xtask docs      regenerate every generated page: docs/reference, the
//!                       plan's pages from docs/project, README's status lines,
//!                       the lists of the log and the experiments (`--check`:
//!                       say what is stale, check the project's data, every
//!                       relative link and anchor, and the Markdown subset)
//! cargo xtask links     list the links of tracked Markdown that do not resolve
//! cargo xtask site      the project view in target/project-view (`--out DIR`;
//!                       `--check`: built twice, the same bytes, no other host)
//! cargo xtask handoff-pdf  the game studio's handover as PDFs (needs a
//!                       Chromium browser; skipped without one)
//! cargo xtask wasm-check  the wasm module against the native command (needs Node)
//! cargo xtask export-check  `rwgpu export web` for every example, played from a
//!                       static server (needs Node)
//! cargo xtask pages     the folder the GitHub Pages workflow publishes: Tiny
//!                       Town exported and proved under /rwgpuengine/ (needs Node)
//! cargo xtask gpu       the players' half: the wgpu renderer against the CPU
//!                       reference, the native player against `rwgpu test`,
//!                       the web player in a headless browser, and the
//!                       players' budgets (needs a GPU or a software adapter;
//!                       not part of `ci`). `--window` also plays in a real
//!                       window.
//! ```
//!
//! `render-bench`, `sim-step`, `load-check` and `river-town-bench` are
//! internal: `budgets` runs them as release builds.
//! `sim-bench` times one simulation step in generated worlds of 1,000 to
//! 50,000 entities; run it as a release build
//! (`cargo run --release -p xtask -- sim-bench`). `load-bench` times loading
//! and checking generated projects of the same sizes, written as files
//! (`cargo run --release -p xtask -- load-bench`). `shape-bench` times the
//! reference renderer on a generated town of buildings made of shapes
//! (`cargo run --release -p xtask -- shape-bench`).

// xtask measures wall-clock time on purpose (budgets); the determinism ban
// on Instant::now applies to the engine, not to dev tooling.
#![allow(clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

mod budgets;
mod city;
mod city_lots;
mod city_population;
mod cli_texts;
mod dist;
mod lantern_quarter;
mod larkmoor;
mod links;
mod load_bench;
mod md;
mod narrative;
mod pdf;
mod project;
mod release;
mod repo;
mod river_town;
mod shape_bench;
mod sim_bench;
mod site;
mod town;
mod web;

use rwgpuengine_core::diag::SourceFile;
use rwgpuengine_core::json::Json;

type Result<T = ()> = std::result::Result<T, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let task = args.first().map(String::as_str).unwrap_or("help");
    let rest = &args[args.len().min(1)..];
    let result = match task {
        "ci" => ci(),
        "repo-check" => repo_check(),
        "dist" => dist_all(rest),
        "web" => web().and_then(|_| web_open_world()).and_then(|_| web_city()).map(|_| ()),
        "web-player" => dist::Machine::here(&root()).and_then(|m| web::build(&m)).map(|_| ()),
        "smoke" => smoke().map(|_| ()),
        "budgets" => budgets(),
        "docs" => docs(rest.iter().any(|a| a == "--check")),
        "links" => links_report(),
        "site" => site_cmd(rest),
        "handoff-pdf" => pdf::run(),
        "wasm-check" => wasm_check(),
        "export-check" => export_check(),
        "starter-check" => starter_code_check(),
        "release-check" => release_check(),
        "release-pack" => release::pack(rest),
        "release-notes" => release::assemble_notes(rest),
        "pages" => pages(rest),
        "render-bench" => render_bench(),
        "look-bench" => look_bench(),
        "sim-bench" => sim_bench::run(rest),
        "sim-step" => sim_bench::budget_step_us().map(|us| println!("{us}")),
        "load-bench" => load_bench::run(rest, &root()),
        "load-check" => load_bench::budget_check_ms(&root()).map(|ms| println!("{ms}")),
        "river-town-bench" => river_town::bench(&root()).map(|(check, step, frame)| println!("{check} {step} {frame}")),
        "population-bench" => city_population::budget_us().map(|(mean, slowest)| println!("{mean} {slowest}")),
        "larkmoor-bench" => larkmoor::bench(),
        "lantern-quarter-bench" => {
            lantern_quarter::bench(&root()).map(|(load, step, frame)| println!("{load} {step} {frame}"))
        }
        "shape-bench" => shape_bench::run(rest),
        "gpu" => gpu(rest),
        _ => {
            eprintln!(
                "usage: cargo xtask <ci | repo-check | dist [--agent] | web | web-player | smoke | budgets | \
                 docs [--check] | links | site [--out DIR | --check] | handoff-pdf | wasm-check | export-check | \
                 release-check | release-pack [--out DIR] [--version V] [--agent] | release-notes | \
                 pages [--out DIR] [--base /PATH/] | \
                 gpu [--fast | --study | --window] [-- <options of players/gpu_check>] | \
                 sim-bench [town | plates | wired | build ...] [N ...] [--steps S] [--all] [--loader] | \
                 load-bench [town | plates | wired | build | linked | crowded ...] [N ...] | shape-bench [N ...]>"
            );
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask {task}: FAILED: {e}");
            ExitCode::FAILURE
        }
    }
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().expect("workspace root").to_path_buf()
}

fn step(name: &str) {
    eprintln!("\n=== {name}");
}

/// Run a command in the workspace root; error if it fails.
fn run(program: &str, args: &[&str]) -> Result {
    eprintln!("$ {program} {}", args.join(" "));
    let status =
        Command::new(program).args(args).current_dir(root()).status().map_err(|e| format!("{program}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("`{program} {}` failed ({status})", args.join(" "))) }
}

/// Run a command in `dir`; error if it fails.
fn run_in(dir: &Path, program: &str, args: &[&str]) -> Result {
    eprintln!("$ {program} {}", args.join(" "));
    let status = Command::new(program).args(args).current_dir(dir).status().map_err(|e| format!("{program}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("`{program} {}` failed ({status})", args.join(" "))) }
}

/// Run a command and capture stdout.
fn capture(program: &str, args: &[&str], dir: &Path) -> Result<(bool, String)> {
    let out = Command::new(program).args(args).current_dir(dir).output().map_err(|e| format!("{program}: {e}"))?;
    Ok((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned()))
}

fn ci() -> Result {
    repo_check()?;
    step("format");
    run("cargo", &["fmt", "--all", "--check"])?;
    step("clippy (native)");
    run("cargo", &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])?;
    step("clippy (wasm)");
    run("cargo", &["clippy", "-p", "rwgpuengine_web", "--target", "wasm32-unknown-unknown", "--", "-D", "warnings"])?;
    step("tests");
    run("cargo", &["test", "--workspace"])?;
    run(
        "cargo",
        &[
            "test",
            "-p",
            "rwgpuengine_runtime",
            "--no-default-features",
            "open_world_session_without_features_fails_with_e0010",
        ],
    )?;
    step("generated docs are current, their data is right, every link resolves");
    docs(true)?;
    step("project view: built twice, the same bytes, nothing from another host");
    site::check(&root())?;
    step("example playtests (a game with code: its own command, natively and in wasm32)");
    for example in EXAMPLES {
        let (package, bin) = game_of(example).unwrap_or(("rwgpuengine_cli", "rwgpu"));
        run("cargo", &["run", "--quiet", "-p", package, "--bin", bin, "--", "check", example])?;
        if package == "larkmoor" {
            // Ten game days. The full-index scans in debug builds are
            // exercised by the city unit tests on smaller worlds.
            run("cargo", &["run", "--release", "--quiet", "-p", package, "--bin", bin, "--", "test", example])?;
        } else {
            run("cargo", &["run", "--quiet", "-p", package, "--bin", bin, "--", "test", example])?;
        }
    }
    step("budgets (builds web + release, runs smoke)");
    budgets()?;
    wasm_check()?;
    export_check()?;
    starter_code_check()?;
    release_check()?;
    eprintln!("\nci: all green");
    Ok(())
}

/// Validate machine-readable release notes (`releases/*.toml`) and test
/// `scripts/fetch-release.mjs` (E3's `done_when`) against a fake release folder
/// using the release `rwgpu` binary.
fn release_check() -> Result {
    release::check(&root())?;
    if node("the release fetch check")? {
        dist_all(&["--agent".to_owned()])?;
        let cli = release_command("rwgpu");
        let cli_s = cli.to_string_lossy().into_owned();
        run("node", &["scripts/test-fetch-release.mjs", "--rwgpu", &cli_s])?;
    }
    Ok(())
}

const EXAMPLES: [&str; 11] = [
    "examples/iso_garden",
    "examples/coin_vault",
    "examples/tiny_town",
    "examples/river_town",
    "examples/tiny_town_stroll",
    "examples/model_catalog",
    "examples/car_yard",
    "examples/street",
    "examples/district",
    "examples/lantern_quarter",
    "examples/larkmoor",
];

/// An example with game code in Rust (ADR 0034). Every gate plays it with
/// its own command, its own web modules and its own native player.
struct GameCode {
    example: &'static str,
    /// Its crate: the `Cargo.toml` in the example's folder (the agent's half).
    package: &'static str,
    /// The crate's command: `rwgpu` with the game's systems inside.
    command: &'static str,
    /// Its players' crate in the players' workspace, and its native player.
    player: &'static str,
    player_program: &'static str,
}

const GAMES: [GameCode; 5] = [
    GameCode {
        example: "examples/river_town",
        package: "river_town",
        command: "river-town",
        player: "river_town_player",
        player_program: "river-town-player",
    },
    GameCode {
        example: "examples/tiny_town_stroll",
        package: "tiny_town_stroll",
        command: "tiny-town-stroll",
        player: "tiny_town_stroll_player",
        player_program: "tiny-town-stroll-player",
    },
    GameCode {
        example: "examples/car_yard",
        package: "car_yard",
        command: "car-yard",
        player: "car_yard_player",
        player_program: "car-yard-player",
    },
    GameCode {
        example: "examples/lantern_quarter",
        package: "lantern_quarter",
        command: "lantern-quarter",
        player: "lantern_quarter_player",
        player_program: "lantern-quarter-player",
    },
    GameCode {
        example: "examples/larkmoor",
        package: "larkmoor",
        command: "larkmoor",
        player: "larkmoor_player",
        player_program: "larkmoor-player",
    },
];

/// An example's crate and command, if it has game code.
fn game_of(example: &str) -> Option<(&'static str, &'static str)> {
    game_code(example).map(|g| (g.package, g.command))
}

fn game_code(example: &str) -> Option<&'static GameCode> {
    GAMES.iter().find(|g| g.example == example)
}

/// A command of the agent's half built in debug, as `cargo build` leaves it.
fn debug_command(name: &str) -> PathBuf {
    root().join("target/debug").join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// A command of the agent's half built in release, as `cargo build --release` leaves it.
fn release_command(name: &str) -> PathBuf {
    root().join("target/release").join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// An example's folder name: `river_town` for `examples/river_town`.
fn example_name(example: &str) -> &str {
    example.rsplit('/').next().unwrap_or(example)
}

/// A game's web module (the CPU web player with its code), built as a
/// release with the `web` profile, as `cargo xtask web` builds the engine's,
/// and checked for paths of this machine.
fn game_web(package: &str) -> Result<PathBuf> {
    let machine = dist::Machine::here(&root())?;
    let profile = if package == "larkmoor" { "city-web" } else { "web" };
    let args = [
        "rustc",
        "-p",
        package,
        "--lib",
        "--profile",
        profile,
        "--target",
        "wasm32-unknown-unknown",
        "--crate-type",
        "cdylib",
    ];
    dist::cargo_release(&machine, &root(), &args)?;
    let wasm = root().join(format!("target/wasm32-unknown-unknown/{profile}/{package}.wasm"));
    eprintln!("built {} ({} bytes)", display(&wasm), file_size(&wasm)?);
    dist::check_artifacts(&machine, &root(), std::slice::from_ref(&wasm))?;
    Ok(wasm)
}

/// A game's own command as a release, built and checked like `rwgpu`.
fn game_cli(package: &str, bin: &str) -> Result<PathBuf> {
    let machine = dist::Machine::here(&root())?;
    dist::cargo_release(&machine, &root(), &["build", "--release", "-p", package, "--bin", bin])?;
    let cli = root().join("target/release").join(format!("{bin}{}", std::env::consts::EXE_SUFFIX));
    dist::check_artifacts(&machine, &root(), std::slice::from_ref(&cli))?;
    Ok(cli)
}

/// Native equals web: for every example playtest, the wasm module (run under
/// Node by `web/check.mjs`) must reach the native command's state hash and
/// paint pixels that hash to its `shot` image. Without Node the check is
/// skipped on a developer's machine and fails in CI, which always has it.
fn wasm_check() -> Result {
    step("native equals web (the wasm module under Node)");
    if !node("the wasm check")? {
        return Ok(());
    }
    city::wasm_check()?;
    let wasm = web()?.to_string_lossy().into_owned();
    let open_world = web_open_world()?.to_string_lossy().into_owned();
    let cli = release_cli()?.to_string_lossy().into_owned();
    for example in EXAMPLES {
        // A game with code: its own module against its own command; an open world: its template's module.
        let (wasm, cli) = match game_of(example) {
            Some((package, bin)) => (
                game_web(package)?.to_string_lossy().into_owned(),
                game_cli(package, bin)?.to_string_lossy().into_owned(),
            ),
            None if template_of(example)? == "open-world" => (open_world.clone(), cli.clone()),
            None => (wasm.clone(), cli.clone()),
        };
        run("node", &["web/check.mjs", &wasm, example, "--native", &cli])?;
    }
    Ok(())
}

/// Whether Node is here. Without it a check is skipped on a developer's
/// machine and fails in CI, which always has it.
fn node(check: &str) -> Result<bool> {
    if Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success()) {
        return Ok(true);
    }
    if std::env::var_os("CI").is_some() {
        return Err(format!("`node` was not found; CI must run {check}"));
    }
    eprintln!("skipped: `node` was not found. Install Node.js to run {check}; CI always runs it.");
    Ok(false)
}

/// `rwgpu export web` gives a folder that plays the game from any static
/// server (ADR 0025): every example, with the CPU player (no GPU and no
/// browser here), proved by [`prove_export`] at the site's root and under a
/// path. The WebGPU player's folders are proved in a browser by `cargo xtask
/// gpu` ([`export_folders`]).
fn export_check() -> Result {
    step("export web: the exported folder (the CPU player) plays the game from a static server");
    if !node("the export check")? {
        return Ok(());
    }
    let dir = root().join("target/export-check");
    let _ = std::fs::remove_dir_all(&dir);
    let built = Built::here()?;
    let open_world = Built::open_world()?;
    let start = Instant::now();
    for example in EXAMPLES {
        let name = Path::new(example).file_name().and_then(|n| n.to_str()).ok_or("example name")?;
        let game;
        let built = match game_of(example) {
            Some(g) => {
                game = Built::game(g, example)?;
                &game
            }
            None if template_of(example)? == "open-world" => &open_world,
            None => &built,
        };
        prove_export(built, example, &dir.join(name), &["/", &format!("/games/{name}/")])?;
    }
    eprintln!("export check: {} ms for {} examples", start.elapsed().as_millis(), EXAMPLES.len());
    Ok(())
}

/// The games and project view the Pages workflow publishes, and the path GitHub
/// Pages serves a project site under (`https://<owner>.github.io/<repository>/`).
/// Tiny Town sits at the site root (`<base>`), River Town under `river-town/`
/// (Q19), Lantern Quarter under `lantern-quarter/` (Q39), and the project view
/// under `project/` (Q24).
const PAGES_GAME: &str = "examples/tiny_town";
const PAGES_RIVER_GAME: &str = "examples/river_town";
const PAGES_RIVER_SUBDIR: &str = "river-town";
const PAGES_LANTERN_GAME: &str = "examples/lantern_quarter";
const PAGES_LANTERN_SUBDIR: &str = "lantern-quarter";
const PAGES_PROJECT_SUBDIR: &str = "project";
const PAGES_BASE: &str = "/rwgpuengine/";

/// Inject relative site links into an exported game page's `<header>` so
/// visitors can move between all four parts of the Pages site without changing
/// single-game `rwgpu export web` output.
fn inject_pages_links(html_path: &Path, links: &[(&str, &str)]) -> Result {
    for &(href, _) in links {
        if href.starts_with('/') || href.contains("://") {
            return Err(format!("pages link must be relative (got `{href}`)"));
        }
    }
    let text = std::fs::read_to_string(html_path).map_err(|e| format!("{}: {e}", html_path.display()))?;
    let marker = "</header>";
    if !text.contains(marker) {
        return Err(format!("{}: missing `{marker}` for pages navigation link", html_path.display()));
    }
    let mut nav = String::from(
        "  <nav class=\"site-links\" style=\"margin-left:auto;display:flex;gap:12px;flex-wrap:wrap\" aria-label=\"Site\">",
    );
    for &(href, label) in links {
        nav.push_str(&format!("<a class=\"game-link\" style=\"margin-left:0\" href=\"{href}\">{label}</a>"));
    }
    nav.push_str(&format!("</nav>\n{marker}"));
    let updated = text.replacen(marker, &nav, 1);
    std::fs::write(html_path, updated).map_err(|e| format!("{}: {e}", html_path.display()))
}

/// Inject relative links to the published games into every HTML page of the
/// project view (`<out>/project/**/*.html`), computing the exact `../` prefix
/// for each page's depth inside `project/`. Standalone `cargo xtask site` stays
/// self-contained.
fn inject_project_pages_links(project_dir: &Path, targets: &[(&str, &str)]) -> Result<usize> {
    for &(target, _) in targets {
        if target.starts_with('/') || target.contains("://") {
            return Err(format!("pages link must be relative (got `{target}`)"));
        }
    }
    let mut stack = vec![(project_dir.to_path_buf(), 0usize)];
    let mut updated_count = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .into_iter()
            .map(|e| e.path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                stack.push((path, depth + 1));
            } else if path.extension().and_then(|e| e.to_str()) == Some("html") {
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                let marker = "</nav>";
                if !text.contains(marker) {
                    return Err(format!("{}: missing `{marker}` for project pages navigation link", path.display()));
                }
                let up = "../".repeat(depth + 1);
                let mut add = String::new();
                for &(target, label) in targets {
                    add.push_str(&format!("<a href=\"{up}{target}\">{label}</a>"));
                }
                add.push_str(marker);
                let updated = text.replacen(marker, &add, 1);
                std::fs::write(&path, updated).map_err(|e| format!("{}: {e}", path.display()))?;
                updated_count += 1;
            }
        }
    }
    Ok(updated_count)
}

/// `cargo xtask pages [--out DIR] [--base /PATH/]`: the folder the Pages
/// workflow publishes (ADR 0025, Q19, Q24, Q39). Everything built through
/// `cargo xtask dist` plus River Town's and Lantern Quarter's release CLIs and
/// WebGPU web players, plus the project view (`cargo xtask site`); Tiny Town at
/// `<out>/`, River Town at `<out>/river-town/`, Lantern Quarter at
/// `<out>/lantern-quarter/`, and the project view at `<out>/project/`, with
/// relative links across all four. Every part is proved before anything is
/// published: byte-identical second exports for each game, `site::check` for
/// the project view, zero paths of this machine in any file, and headless
/// Chrome verification under `<base>` (and `/`) where each game plays every
/// playtest to `rwgpu test`'s state on WebGPU (held to the reference picture)
/// and on CPU, and every page of `project/` loads with relative addresses only
/// and fetches from no external host other than `api.github.com`.
fn pages(args: &[String]) -> Result {
    let mut out = root().join("target/pages");
    let mut base = PAGES_BASE.to_string();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match (a.as_str(), it.next()) {
            ("--out", Some(v)) => out = root().join(v),
            ("--base", Some(v)) if v.starts_with('/') && v.ends_with('/') => base = v.clone(),
            _ => return Err(format!("pages takes --out DIR and --base /PATH/ (got `{a}`)")),
        }
    }
    if Command::new("node").arg("--version").output().is_err() {
        return Err("`node` was not found: the folder is proved in a browser before it is published".into());
    }
    step("pages: everything built through `cargo xtask dist`");
    dist_all(&[])?;
    let machine = dist::Machine::here(&root())?;

    step("pages: River Town's release command and WebGPU web player");
    let rt_game = game_code(PAGES_RIVER_GAME).ok_or("river_town is not in GAMES")?;
    let rt_cli = game_cli(rt_game.package, rt_game.command)?;
    let rt_player = web::build_game(&machine, rt_game.player, example_name(PAGES_RIVER_GAME))?;

    step("pages: Lantern Quarter's release command and WebGPU web player");
    let lq_game = game_code(PAGES_LANTERN_GAME).ok_or("lantern_quarter is not in GAMES")?;
    let lq_cli = game_cli(lq_game.package, lq_game.command)?;
    let lq_player = web::build_game(&machine, lq_game.player, example_name(PAGES_LANTERN_GAME))?;

    step("pages: project view (`cargo xtask site --check`)");
    site::check(&root())?;

    step("pages: the folder GitHub Pages publishes, exported and proved");
    let release = root().join("target/release");
    let cli = release.join(format!("rwgpu{}", std::env::consts::EXE_SUFFIX));
    let beside = release.join(rwgpuengine_cli::web::WEB_PLAYER_DIR);
    // A folder of an earlier run of this command is ours to replace; any other
    // folder must be new or empty (`rwgpu export web` refuses otherwise).
    if out == root().join("target/pages") {
        let _ = std::fs::remove_dir_all(&out);
    }

    // 1. Export Tiny Town at the site root (`<out>/`).
    let json = export_web(&cli, PAGES_GAME, &out, None)?;
    expect_player(&json, "webgpu", &beside)?;
    let named = root().join("target/pages-named");
    let _ = std::fs::remove_dir_all(&named);
    export_web(&cli, PAGES_GAME, &named, Some(("--web-player", &web::out_dir())))?;
    let tt_files = same_folders(&out, &named)?;

    // 2. Export River Town beside it (`<out>/river-town/`).
    let rt_out = out.join(PAGES_RIVER_SUBDIR);
    let rt_json = export_web(&rt_cli, PAGES_RIVER_GAME, &rt_out, Some(("--web-player", &rt_player)))?;
    expect_player(&rt_json, "webgpu", &rt_player)?;
    let rt_named = root().join("target/pages-named-river-town");
    let _ = std::fs::remove_dir_all(&rt_named);
    export_web(&rt_cli, PAGES_RIVER_GAME, &rt_named, Some(("--web-player", &rt_player)))?;
    let rt_files = same_folders(&rt_out, &rt_named)?;

    // 3. Export Lantern Quarter beside it (`<out>/lantern-quarter/`).
    let lq_out = out.join(PAGES_LANTERN_SUBDIR);
    let lq_json = export_web(&lq_cli, PAGES_LANTERN_GAME, &lq_out, Some(("--web-player", &lq_player)))?;
    expect_player(&lq_json, "webgpu", &lq_player)?;
    let lq_named = root().join("target/pages-named-lantern-quarter");
    let _ = std::fs::remove_dir_all(&lq_named);
    export_web(&lq_cli, PAGES_LANTERN_GAME, &lq_named, Some(("--web-player", &lq_player)))?;
    let lq_files = same_folders(&lq_out, &lq_named)?;

    // 4. Write the project view beside them (`<out>/project/`).
    let project_out = out.join(PAGES_PROJECT_SUBDIR);
    let project_files = site::write(&root(), &project_out)?;

    // 5. Link all four parts with relative URLs and check every published file
    //    for local paths after linking.
    let to_rt = format!("{PAGES_RIVER_SUBDIR}/");
    let to_lq = format!("{PAGES_LANTERN_SUBDIR}/");
    let to_project = format!("{PAGES_PROJECT_SUBDIR}/");
    let up_rt = format!("../{PAGES_RIVER_SUBDIR}/");
    let up_lq = format!("../{PAGES_LANTERN_SUBDIR}/");
    let up_project = format!("../{PAGES_PROJECT_SUBDIR}/");
    inject_pages_links(
        &out.join("index.html"),
        &[(&to_rt, "River Town"), (&to_lq, "Lantern Quarter"), (&to_project, "Project")],
    )?;
    inject_pages_links(
        &rt_out.join("index.html"),
        &[("../", "Tiny Town"), (&up_lq, "Lantern Quarter"), (&up_project, "Project")],
    )?;
    inject_pages_links(
        &lq_out.join("index.html"),
        &[("../", "Tiny Town"), (&up_rt, "River Town"), (&up_project, "Project")],
    )?;
    let project_pages = inject_project_pages_links(
        &project_out,
        &[("", "Tiny Town"), (&to_rt, "River Town"), (&to_lq, "Lantern Quarter")],
    )?;
    if project_pages == 0 {
        return Err("project view wrote zero HTML pages".into());
    }

    let mut all_files = Vec::new();
    all_files.extend(tt_files.iter().cloned());
    all_files.extend(rt_files.iter().cloned());
    all_files.extend(lq_files.iter().cloned());
    all_files.extend(project_files.iter().cloned());
    dist::check_artifacts(&machine, &root(), &all_files)?;

    let tt_bytes: i64 = tt_files.iter().map(|p| file_size(p)).collect::<Result<Vec<_>>>()?.into_iter().sum();
    let rt_bytes = folder_bytes(&rt_out)?;
    let lq_bytes = folder_bytes(&lq_out)?;
    let project_bytes = folder_bytes(&project_out)?;
    let total_bytes = tt_bytes + rt_bytes + lq_bytes + project_bytes;

    // 6. Prove all three games in headless Chrome on WebGPU and CPU under
    //    `<base>` and at `/`, and prove every page of `project/` in headless
    //    Chrome under `<base>` and `/`.
    let tt_expected = web::expected(&cli, &[PAGES_GAME])?;
    let rt_expected = web::expected(&rt_cli, &[PAGES_RIVER_GAME])?;
    let lq_expected = web::expected(&lq_cli, &[PAGES_LANTERN_GAME])?;
    let gpu_check =
        root().join("players/target-release/release").join(format!("gpu_check{}", std::env::consts::EXE_SUFFIX));
    let pixels_apart = load_budgets()?.engine("players.pixels_apart");

    let mut tt_summary = Vec::new();
    for at in [base.as_str(), "/"] {
        let served = web::Served::Export { folders: &out, base: at };
        let m = web::check(&beside, &cli, &gpu_check, &tt_expected, pixels_apart, &served)?;
        if !m.ran {
            return Err("no Chromium browser was found (set RWGPU_BROWSER): the folder is proved in a browser before \
                        it is published"
                .into());
        }
        tt_summary.extend(m.summary);
    }

    let rt_base = format!("{base}{PAGES_RIVER_SUBDIR}/");
    let rt_root = format!("/{PAGES_RIVER_SUBDIR}/");
    let mut rt_summary = Vec::new();
    for at in [rt_base.as_str(), rt_root.as_str()] {
        let served = web::Served::Export { folders: &rt_out, base: at };
        let m = web::check(&rt_player, &rt_cli, &gpu_check, &rt_expected, pixels_apart, &served)?;
        if !m.ran {
            return Err("no Chromium browser was found (set RWGPU_BROWSER): the folder is proved in a browser before \
                        it is published"
                .into());
        }
        rt_summary.extend(m.summary);
    }

    let lq_base = format!("{base}{PAGES_LANTERN_SUBDIR}/");
    let lq_root = format!("/{PAGES_LANTERN_SUBDIR}/");
    let mut lq_summary = Vec::new();
    for at in [lq_base.as_str(), lq_root.as_str()] {
        let served = web::Served::Export { folders: &lq_out, base: at };
        let m = web::check(&lq_player, &lq_cli, &gpu_check, &lq_expected, pixels_apart, &served)?;
        if !m.ran {
            return Err("no Chromium browser was found (set RWGPU_BROWSER): the folder is proved in a browser before \
                        it is published"
                .into());
        }
        lq_summary.extend(m.summary);
    }

    let mut project_summary = Vec::new();
    let out_s = out.to_string_lossy().into_owned();
    for at in [base.as_str(), "/"] {
        let output = Command::new("node")
            .args(["web/site-check.mjs", "--dir", &out_s, "--base", at, "--subdir", PAGES_PROJECT_SUBDIR])
            .current_dir(root())
            .output()
            .map_err(|e| format!("web/site-check.mjs: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Err(format!("project view browser check under {at} failed:\n{stderr}{stdout}"));
        }
        for line in stdout.lines().filter(|l| !l.trim().is_empty()) {
            project_summary.push(line.to_string());
        }
    }

    eprintln!("\nPages folder sizes:");
    eprintln!("  Tiny Town (`/`):                  {tt_bytes} bytes ({} files)", tt_files.len());
    eprintln!("  River Town (`{PAGES_RIVER_SUBDIR}/`):         {rt_bytes} bytes ({} files)", rt_files.len());
    eprintln!("  Lantern Quarter (`{PAGES_LANTERN_SUBDIR}/`): {lq_bytes} bytes ({} files)", lq_files.len());
    eprintln!(
        "  Project view (`{PAGES_PROJECT_SUBDIR}/`):         {project_bytes} bytes ({} files, {project_pages} HTML)",
        project_files.len()
    );
    eprintln!("  Total:                            {total_bytes} bytes");
    eprintln!("\nTiny Town's folder in a browser:");
    for line in &tt_summary {
        eprintln!("  {line}");
    }
    eprintln!("\nRiver Town's folder in a browser:");
    for line in &rt_summary {
        eprintln!("  {line}");
    }
    eprintln!("\nLantern Quarter's folder in a browser:");
    for line in &lq_summary {
        eprintln!("  {line}");
    }
    eprintln!("\nProject view in a browser:");
    for line in &project_summary {
        eprintln!("  {line}");
    }
    let project_base = format!("{base}{PAGES_PROJECT_SUBDIR}/");
    let project_root = format!("/{PAGES_PROJECT_SUBDIR}/");
    eprintln!(
        "\npages: {} is proved (Tiny Town under {base} and /, River Town under {rt_base} and {rt_root}, Lantern \
         Quarter under {lq_base} and {lq_root}, project view under {project_base} and {project_root}), ready to \
         publish as it is",
        display(&out)
    );
    Ok(())
}

/// The proof of one exported folder (ADR 0025). `example` is exported into
/// `out` by the release `rwgpu`, which takes the module next to itself as an
/// installed one would; exported again with `--wasm` into another folder: the
/// same bytes; every file of `out` read for paths of this machine (ADR 0023);
/// then `out` itself is played by `web/export-check.mjs` from a plain static
/// server under each of `bases`, and opened once more under the first with the
/// module sent as `application/octet-stream`.
fn prove_export(built: &Built, example: &str, out: &Path, bases: &[&str]) -> Result {
    let Built { wasm, cli, beside, machine } = built;
    let name = Path::new(example).file_name().and_then(|n| n.to_str()).ok_or("example name")?;
    let scratch = root().join("target/export-check");
    std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let again = scratch.join(format!("{name}-with-wasm-flag"));
    let _ = std::fs::remove_dir_all(&again);
    // Exercise the installed game's automatic lookup with only the data
    // shipped to players. A Cargo.toml would request a source build instead.
    let installed = if game_of(example).is_some() {
        let dir = scratch.join(format!("{name}-installed"));
        // export_check clears the parent. Fail rather than reuse stale files
        // if that cleanup was incomplete.
        std::fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let vfs = rwgpuengine_data::Vfs::from_dir(&root().join(example)).map_err(|e| e.to_string())?;
        let game = rwgpuengine_cli::web::game(&vfs);
        for path in game.vfs.paths() {
            rwgpuengine_cli::project::write_file(&dir.join(path), game.vfs.get(path).unwrap().as_bytes())
                .map_err(|d| d.render_human())?;
        }
        display(&dir)
    } else {
        example.to_string()
    };
    let json = export_web(cli, &installed, out, None)?;
    // An installed rwgpu has no source tree: it took the module next to itself.
    expect_player(&json, "cpu", beside)?;
    export_web(cli, example, &again, Some(("--wasm", wasm)))?;
    let files = same_folders(out, &again)?;
    dist::check_artifacts(machine, &root(), &files)?;
    let manifest = scratch.join(format!("{name}.json"));
    std::fs::write(&manifest, &json).map_err(|e| e.to_string())?;
    let (out_s, cli_s, manifest_s) = (out.to_string_lossy(), cli.to_string_lossy(), manifest.to_string_lossy());
    let check = ["web/export-check.mjs", &out_s, example, "--native", &cli_s];
    for (i, base) in bases.iter().enumerate() {
        let sizes: &[&str] = if i == 0 { &["--export-json", &manifest_s] } else { &[] };
        run("node", &[&check[..], &["--base", base], sizes].concat())?;
    }
    let first = bases.first().ok_or("no base path")?;
    run("node", &[&check[..], &["--base", first, "--wasm-type", "application/octet-stream", "--open-only"]].concat())
}

/// The release `rwgpu` and web module, built as `cargo xtask dist` builds
/// them, and a copy of that `rwgpu` in a folder of its own with only the CPU
/// module next to it: an installed `cargo xtask dist --agent`. Whatever else
/// target/release holds (the WebGPU player, after `cargo xtask dist`) is not
/// seen, so the CPU player is what the lookup finds.
struct Built {
    wasm: PathBuf,
    cli: PathBuf,
    beside: PathBuf,
    machine: dist::Machine,
}

impl Built {
    fn here() -> Result<Built> {
        let wasm = web()?;
        let release = release_cli()?;
        let bin = root().join("target/export-check/bin");
        let _ = std::fs::remove_dir_all(&bin);
        std::fs::create_dir_all(&bin).map_err(|e| format!("{}: {e}", bin.display()))?;
        let cli = bin.join(release.file_name().ok_or("rwgpu")?);
        std::fs::copy(&release, &cli).map_err(|e| format!("{}: {e}", cli.display()))?;
        let beside = module_beside(&wasm, &cli, rwgpuengine_cli::web::CPU_MODULE)?;
        Ok(Built { wasm, cli, beside, machine: dist::Machine::here(&root())? })
    }

    /// The same for an open world (ADR 0037): `rwgpu` in a folder of its own
    /// with the open world's module next to it, under its name.
    fn open_world() -> Result<Built> {
        let wasm = web_open_world()?;
        let release = release_cli()?;
        let dir = root().join("target/export-check/bin-open-world");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let cli = dir.join(release.file_name().ok_or("rwgpu")?);
        std::fs::copy(&release, &cli).map_err(|e| format!("{}: {e}", cli.display()))?;
        let beside = module_beside(&wasm, &cli, rwgpuengine_cli::web::CPU_MODULE_OPEN_WORLD)?;
        Ok(Built { wasm, cli, beside, machine: dist::Machine::here(&root())? })
    }

    /// The same for a game with code: its own command, installed in a folder
    /// of its own with its own module next to it, under the name the lookup
    /// looks for (a game ships its command and its module together).
    fn game((package, bin): (&str, &str), example: &str) -> Result<Built> {
        let wasm = game_web(package)?;
        let release = game_cli(package, bin)?;
        let dir = root().join("target/export-check").join(format!("bin-{package}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let cli = dir.join(release.file_name().ok_or("the game's command")?);
        std::fs::copy(&release, &cli).map_err(|e| format!("{}: {e}", cli.display()))?;
        // Under the name its template's lookup looks for (ADR 0037).
        let name = rwgpuengine_cli::web::cpu_module(&template_of(example)?).0;
        let beside = module_beside(&wasm, &cli, name)?;
        Ok(Built { wasm, cli, beside, machine: dist::Machine::here(&root())? })
    }
}

/// The template of an example's project (ADR 0033): which CPU module plays it.
fn template_of(example: &str) -> Result<String> {
    let dir = root().join(example);
    let vfs = rwgpuengine_data::Vfs::from_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    rwgpuengine_data::load_project(&vfs).0.map(|p| p.template).ok_or_else(|| format!("{example}: no project"))
}

/// A path for messages: relative to the repository when it is inside it.
fn display(p: &Path) -> String {
    p.strip_prefix(root()).unwrap_or(p).display().to_string()
}

/// The module next to the release `rwgpu`, as `cargo xtask dist` leaves it and
/// as `rwgpu serve` and `rwgpu export web` look for it, under `name`.
fn module_beside(wasm: &Path, cli: &Path, name: &str) -> Result<PathBuf> {
    let to = cli.with_file_name(name);
    std::fs::copy(wasm, &to).map_err(|e| format!("{}: {e}", to.display()))?;
    Ok(to)
}

/// `rwgpu export web` into `out`, with the player found by the lookup (none
/// named, and the variables removed) or named by a flag (`--wasm FILE`,
/// `--web-player DIR`). Returns its JSON.
fn export_web(cli: &Path, example: &str, out: &Path, player: Option<(&str, &Path)>) -> Result<String> {
    let out_s = out.to_string_lossy().into_owned();
    let mut args = vec!["export".to_string(), "web".into(), example.into(), "--out".into(), out_s, "--json".into()];
    if let Some((flag, place)) = player {
        args.extend([flag.to_string(), place.to_string_lossy().into_owned()]);
    }
    eprintln!("$ rwgpu {}", args.join(" "));
    let o = Command::new(cli)
        .args(&args)
        .current_dir(root())
        .env_remove("RWGPU_WEB_WASM")
        .env_remove("RWGPU_WEB_PLAYER")
        .output()
        .map_err(|e| format!("rwgpu: {e}"))?;
    let json = String::from_utf8_lossy(&o.stdout).into_owned();
    if !o.status.success() {
        return Err(format!("rwgpu export web {example} failed: {json}"));
    }
    Ok(json)
}

/// `rwgpu export web --json` took this player from this place.
fn expect_player(json: &str, kind: &str, place: &Path) -> Result {
    let j = Json::parse(json).map_err(|e| format!("rwgpu export web: bad JSON ({e})"))?;
    let got = j.get("player").and_then(Json::as_str).unwrap_or("");
    let from = j.get("player_from").and_then(Json::as_str).unwrap_or("");
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    if got != kind || canon(&root().join(from)) != canon(place) {
        return Err(format!(
            "rwgpu export web took the {got} player from {from}, not the {kind} player in {}",
            display(place)
        ));
    }
    Ok(())
}

/// The two folders hold the same files with the same bytes. Returns the first's files.
fn same_folders(a: &Path, b: &Path) -> Result<Vec<PathBuf>> {
    let list = |d: &Path| -> Result<Vec<(String, Vec<u8>)>> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(d).map_err(|e| format!("{}: {e}", d.display()))? {
            let e = e.map_err(|e| e.to_string())?;
            v.push((e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).map_err(|e| e.to_string())?));
        }
        v.sort();
        Ok(v)
    };
    let (la, lb) = (list(a)?, list(b)?);
    let names = |l: &[(String, Vec<u8>)]| l.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    if names(&la) != names(&lb) {
        return Err(format!("two exports hold different files: {:?} and {:?}", names(&la), names(&lb)));
    }
    for ((name, x), (_, y)) in la.iter().zip(&lb) {
        if x != y {
            return Err(format!("two exports of one project differ in {name}"));
        }
    }
    eprintln!("ok: two exports, the same {} files byte for byte", la.len());
    Ok(la.into_iter().map(|(n, _)| a.join(n)).collect())
}

/// `cargo xtask repo-check`: the first step of `ci`, before anything is built.
fn repo_check() -> Result {
    step("repository: no home path, no build output, no oversized file");
    let max = load_budgets()?.engine("repo.file_bytes");
    repo::check(&root(), max as u64)
}

/// The web module, built as a release (this machine's folders remapped) and
/// checked for paths of this machine.
///
/// Built with `cargo rustc --lib --crate-type cdylib` (matching `game_web` and
/// `xtask/src/web.rs`): `rwgpuengine_web/Cargo.toml` declares both `cdylib` and
/// `rlib`, and a plain `cargo build` requests both in one `rustc` call, which
/// causes `rustc` to skip `[profile.web]`'s `lto = true`.
fn web() -> Result<PathBuf> {
    step("web build");
    let machine = dist::Machine::here(&root())?;
    let args = [
        "rustc",
        "-p",
        "rwgpuengine_web",
        "--lib",
        "--target",
        "wasm32-unknown-unknown",
        "--profile",
        "web",
        "--crate-type",
        "cdylib",
    ];
    dist::cargo_release(&machine, &root(), &args)?;
    let wasm = root().join("target/wasm32-unknown-unknown/web/rwgpuengine_web.wasm");
    let size = std::fs::metadata(&wasm).map_err(|e| format!("{}: {e}", wasm.display()))?.len();
    eprintln!("built {} ({size} bytes)", wasm.display());
    dist::check_artifacts(&machine, &root(), std::slice::from_ref(&wasm))?;
    Ok(wasm)
}

/// The open world's CPU module (ADR 0037): the same crate with the look built
/// in, in a target folder of its own so that the grid builder's is not built
/// again each time.
fn web_open_world() -> Result<PathBuf> {
    web_template("open-world")
}

fn web_city() -> Result<PathBuf> {
    web_template("city-builder")
}

fn web_template(template: &str) -> Result<PathBuf> {
    let target = format!("target/{template}");
    step(&format!("web build: {template}"));
    let machine = dist::Machine::here(&root())?;
    let args = [
        "rustc",
        "-p",
        "rwgpuengine_web",
        "--lib",
        "--features",
        template,
        "--target",
        "wasm32-unknown-unknown",
        "--profile",
        "web",
        "--crate-type",
        "cdylib",
        "--target-dir",
        &target,
    ];
    dist::cargo_release(&machine, &root(), &args)?;
    let wasm = root().join(target).join("wasm32-unknown-unknown/web/rwgpuengine_web.wasm");
    eprintln!("built {} ({} bytes)", display(&wasm), file_size(&wasm)?);
    dist::check_artifacts(&machine, &root(), std::slice::from_ref(&wasm))?;
    Ok(wasm)
}

/// The release `rwgpu` command, built and checked like the web module.
fn release_cli() -> Result<PathBuf> {
    let machine = dist::Machine::here(&root())?;
    dist::cargo_release(&machine, &root(), &["build", "--release", "--bin", "rwgpu"])?;
    let cli = root().join("target/release").join(format!("rwgpu{}", std::env::consts::EXE_SUFFIX));
    dist::check_artifacts(&machine, &root(), std::slice::from_ref(&cli))?;
    Ok(cli)
}

/// The players' programs, built into `built` as a release. A list: each is
/// checked for paths of this machine by the gate and by `cargo xtask dist`.
/// The native player of each game with code (GAMES) is one of them.
const PLAYER_PROGRAMS: [&str; 7] = [
    "gpu_check",
    "rwgpu-player",
    "river-town-player",
    "tiny-town-stroll-player",
    "car-yard-player",
    "lantern-quarter-player",
    "larkmoor-player",
];

fn players_release(machine: &dist::Machine, built: &Path) -> Result<Vec<PathBuf>> {
    let built_s = built.to_string_lossy();
    dist::cargo_release(
        machine,
        &root().join("players"),
        &["build", "--release", "--workspace", "--target-dir", &built_s],
    )?;
    Ok(PLAYER_PROGRAMS
        .iter()
        .map(|p| built.join("release").join(format!("{p}{}", std::env::consts::EXE_SUFFIX)))
        .collect())
}

/// `cargo xtask dist`: every release artifact, built the one way the gates
/// build them, and checked for paths of this machine (ADR 0023). `--agent`
/// leaves out the players' programs (which compile wgpu, but need no GPU to
/// build).
fn dist_all(args: &[String]) -> Result {
    if let Some(bad) = args.iter().find(|a| *a != "--agent") {
        return Err(format!("unknown option `{bad}`: dist takes --agent"));
    }
    step("dist: the rwgpu command");
    let cli = release_cli()?;
    let wasm = web()?;
    let open_world = web_open_world()?;
    // Next to rwgpu, where `rwgpu serve` and `rwgpu export web` look for them.
    let beside = module_beside(&wasm, &cli, rwgpuengine_cli::web::CPU_MODULE)?;
    let open_world_beside = module_beside(&open_world, &cli, rwgpuengine_cli::web::CPU_MODULE_OPEN_WORLD)?;
    let city = web_city()?;
    let city_beside = module_beside(&city, &cli, rwgpuengine_cli::web::CPU_MODULE_CITY)?;
    let mut artifacts = vec![cli, wasm, beside, open_world, open_world_beside, city, city_beside];
    if args.is_empty() {
        step("dist: the players' programs");
        let machine = dist::Machine::here(&root())?;
        let programs = players_release(&machine, &root().join("players/target-release"))?;
        dist::check_artifacts(&machine, &root(), &programs)?;
        artifacts.extend(programs);
        step("dist: the web player");
        let dir = web::build(&machine)?;
        // Beside the release `rwgpu`, where `rwgpu serve` looks first.
        let beside = root().join("target/release").join(rwgpuengine_cli::web::WEB_PLAYER_DIR);
        let _ = std::fs::remove_dir_all(&beside);
        std::fs::create_dir_all(&beside).map_err(|e| format!("{}: {e}", beside.display()))?;
        for f in rwgpuengine_cli::web::WEB_PLAYER_FILES {
            std::fs::copy(dir.join(f), beside.join(f)).map_err(|e| format!("{f}: {e}"))?;
            artifacts.push(beside.join(f));
        }
    }
    eprintln!("\nrelease artifacts, with no path of this machine:");
    for a in &artifacts {
        eprintln!("  {} ({} bytes)", a.strip_prefix(root()).unwrap_or(a).display(), file_size(a)?);
    }
    Ok(())
}

/// The first milestone, end to end, with JSON assertions at each step.
fn smoke() -> Result<u128> {
    step("smoke: new -> check -> run -> shot -> inspect -> test");
    let rwgpu = release_cli()?;
    let dir = root().join("target/xtask-smoke");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let rwgpu_s = rwgpu.to_string_lossy().to_string();

    let start = Instant::now();
    let call = |args: &[&str], cwd: &Path| -> Result<Json> {
        let mut full: Vec<&str> = args.to_vec();
        full.push("--json");
        let (ok, out) = capture(&rwgpu_s, &full, cwd)?;
        let j = Json::parse(&out).map_err(|e| format!("rwgpu {}: bad JSON ({e}): {out}", args.join(" ")))?;
        if !ok || j.get("ok").and_then(Json::as_bool) != Some(true) {
            return Err(format!("rwgpu {} failed: {}", args.join(" "), j.to_pretty()));
        }
        Ok(j)
    };

    // The grid builder's starter: the scene below uses its prefabs.
    call(&["new", "demo", "--template", "grid-builder"], &dir)?;
    let project = dir.join("demo");
    // Step 2 of the milestone: write a small isometric scene as a text file.
    let scene = r##"
[scene]
name = "Smoke"

[ground]
size = [5, 5]

[[entity]]
name = "player"
prefab = "player"
pos = [0, 0]

[[entity]]
prefab = "wall"
cells = [[2, 0], [2, 1], [2, 3]]

[[entity]]
name = "beacon"
pos = [4, 4]
sprite = { shape = "diamond", color = "#4fc3f7", size = [20, 28] }
"##;
    std::fs::write(project.join("scenes/smoke.toml"), scene).map_err(|e| e.to_string())?;
    let input = "[test]\nscene = \"scenes/smoke.toml\"\nframes = 300\n\n[[input]]\nframe = 0\nhold = \"down\"\nfor = 16\n\n[[input]]\nframe = 40\nhold = \"right\"\nfor = 32\n\n[[expect]]\nentity = \"player\"\npos = [4, 2]\n";
    std::fs::write(project.join("tests/smoke_scene.toml"), input).map_err(|e| e.to_string())?;

    let check = call(&["check"], &project)?;
    expect_eq(&check, "errors", 0)?;
    let run_j = call(&["run", "--frames", "300", "--input", "tests/smoke_scene.toml"], &project)?;
    expect_eq(&run_j, "frame", 300)?;
    let shot = call(&["shot", "--input", "tests/smoke_scene.toml"], &project)?;
    let png = shot.get("path").and_then(Json::as_str).ok_or("shot: no path")?;
    if !project.join(png).is_file() {
        return Err(format!("shot: {png} was not written"));
    }
    let inspect = call(&["inspect", "--input", "tests/smoke_scene.toml", "--entity", "player"], &project)?;
    let cell = inspect.pointer("entities/0/cell").map(Json::to_compact).unwrap_or_default();
    if cell != "[4,2]" {
        return Err(format!("inspect: player cell is {cell}, expected [4,2]"));
    }
    let test = call(&["test"], &project)?;
    expect_eq(&test, "failed", 0)?;
    let ms = start.elapsed().as_millis();
    // Not timed: a playtest file outside tests/ runs as itself, never as
    // "run every test" (a broken copy under out/ must fail).
    std::fs::create_dir_all(project.join("out")).map_err(|e| e.to_string())?;
    std::fs::write(project.join("out/broken.toml"), input.replace("pos = [4, 2]", "pos = [0, 0]"))
        .map_err(|e| e.to_string())?;
    let (ok, out) = capture(&rwgpu_s, &["test", "out/broken.toml", "--json"], &project)?;
    let j = Json::parse(&out).map_err(|e| format!("rwgpu test out/broken.toml: bad JSON ({e})"))?;
    if ok || j.get("failed").and_then(Json::as_i64) != Some(1) || j.get("passed").and_then(Json::as_i64) != Some(0) {
        return Err(format!("rwgpu test out/broken.toml should run only that (failing) file: {}", j.to_pretty()));
    }
    eprintln!("smoke chain ok in {ms} ms (state {})", run_j.get("state_hash").and_then(Json::as_str).unwrap_or("?"));
    Ok(ms)
}

/// Each generated Rust starter passes its own
/// playtest natively and in wasm32 with no edits (N12).
fn starter_code_check() -> Result {
    for template in ["open-world", "city-builder"] {
        starter_for(template)?;
    }
    Ok(())
}

fn starter_for(template: &str) -> Result {
    step(&format!("starter-check: {template} --code passes test natively and in wasm32"));
    let rwgpu = release_cli()?;
    let rwgpu_s = rwgpu.to_string_lossy().to_string();
    let dir = root().join(format!("target/xtask-starter-{template}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let engine = root().to_string_lossy().replace('\\', "/");
    if template == "city-builder" {
        run_in(&dir, &rwgpu_s, &["new", "meadow", "--template", template])?;
        run_in(&dir, &rwgpu_s, &["test", "meadow"])?;
    }
    let (ok, out) =
        capture(&rwgpu_s, &["new", "quarter", "--template", template, "--code", "--engine", &engine, "--json"], &dir)?;
    let created = Json::parse(&out).map_err(|e| format!("rwgpu new {template} --code: bad JSON ({e}): {out}"))?;
    if !ok || created.get("ok").and_then(Json::as_bool) != Some(true) {
        return Err(format!("rwgpu new {template} --code failed: {}", created.to_pretty()));
    }
    let project = dir.join("quarter");
    let cargo_toml = std::fs::read_to_string(project.join("Cargo.toml")).map_err(|e| format!("Cargo.toml: {e}"))?;
    if !cargo_toml.contains(&format!("features = [\"{template}\"]")) {
        return Err(format!("{template} starter Cargo.toml is missing its feature"));
    }
    let target_dir = root().join("target/xtask-starter-target");
    let out = Command::new("cargo")
        .args(["run", "--quiet", "--", "test", ".", "--json"])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .map_err(|e| format!("cargo run test in {template} starter: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let j = Json::parse(&stdout).map_err(|e| {
        format!("{template} starter `cargo run -- test .`: bad JSON ({e})\nstdout: {stdout}\nstderr: {stderr}")
    })?;
    if !out.status.success() || j.get("ok").and_then(Json::as_bool) != Some(true) {
        return Err(format!("{template} starter `cargo run -- test .` failed:\n{}\nstderr: {stderr}", j.to_pretty()));
    }
    expect_eq(&j, "passed", 1)?;
    expect_eq(&j, "failed", 0)?;
    if node(&format!("the {template} starter wasm32 check"))? {
        let compared = j.pointer("wasm32/compared").and_then(Json::as_i64).unwrap_or(0);
        let differ = j.pointer("wasm32/differ").and_then(Json::as_i64).unwrap_or(-1);
        if compared < 1 || differ != 0 {
            return Err(format!(
                "{template} starter wasm32 check did not compare cleanly (compared={compared}, differ={differ}): {}",
                j.to_pretty()
            ));
        }
        eprintln!("{template} starter ok (native + wasm32 matched {compared} playtest)");
    } else {
        eprintln!("{template} starter ok (native; Node unavailable for wasm32)");
    }
    Ok(())
}

fn expect_eq(j: &Json, key: &str, want: i64) -> Result {
    match j.get(key).and_then(Json::as_i64) {
        Some(v) if v == want => Ok(()),
        other => Err(format!("expected {key} = {want}, got {other:?} in {}", j.to_pretty())),
    }
}

/// `cargo xtask docs`: write every generated page; with `--check`, only say
/// which are stale. Then check what the pages are made from and what they
/// link to: the project's data (docs/project), every relative link and anchor
/// of tracked Markdown, and that each living page is in the Markdown subset
/// the project view renders (`md.rs`).
fn docs(check_only: bool) -> Result {
    let mut stale = Vec::new();
    let mut write = |rel: &str, text: &str| -> Result {
        let path = root().join(rel);
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        if current != text {
            if check_only {
                stale.push(rel.to_string());
            } else {
                if let Some(p) = path.parent() {
                    std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                }
                std::fs::write(&path, text).map_err(|e| e.to_string())?;
                eprintln!("wrote {rel}");
            }
        }
        Ok(())
    };
    let mut bands = String::from("// Generated by cargo xtask docs from templates/*/template.toml.\n");
    for template in rwgpuengine_cli::templates::ALL {
        let def = template.def().map_err(|d| format!("{d:?}"))?;
        if let Some(thresholds) = def.bands {
            let name = def.name.replace('-', "_").to_ascii_uppercase();
            bands.push_str(&format!("pub const {name}_BANDS: [f64; 3] = {thresholds:?};\n"));
        }
    }
    write("crates/rwgpuengine_data/src/template_bands.rs", &bands)?;
    write(release::HASH_HISTORY, &release::hash_history(&root())?)?;
    for (rel, text) in rwgpuengine_cli::commands::reference_files() {
        write(&format!("docs/reference/{rel}"), &text)?;
    }
    let (project, mut problems) = project::load(&root())?;
    if problems.is_empty() {
        write("docs/roadmap.md", &project::roadmap(&project))?;
        write("docs/open-questions.md", &project::open_questions(&project))?;
        write("docs/project/README.md", &project::keys_page())?;
        let readme = std::fs::read_to_string(root().join("README.md")).map_err(|e| format!("README.md: {e}"))?;
        write(
            "README.md",
            &narrative::replace_block(&readme, "status", &project::readme_status(&project), "README.md")?,
        )?;
    }
    let (entries, log_problems) = narrative::read_log(&root());
    for (rel, name, body) in [
        ("docs/log/README.md", "weeks", narrative::weeks_list(&entries)),
        ("docs/experiments/README.md", "records", narrative::experiments_list(&root())),
    ] {
        let text = std::fs::read_to_string(root().join(rel)).map_err(|e| format!("{rel}: {e}"))?;
        write(rel, &narrative::replace_block(&text, name, &body, rel)?)?;
    }
    if !stale.is_empty() {
        return Err(format!("generated pages are stale ({}); run `cargo xtask docs`", stale.join(", ")));
    }
    let tracked = links::tracked(&root())?;
    let files = tracked_markdown()?;
    let repo = links::Repo::new(&files, &tracked);
    problems.extend(project::check_references(&project, &root(), &repo));
    let mut found: Vec<String> = problems.iter().map(|p| p.to_string()).collect();
    found.extend(log_problems);
    found.extend(links::check(&repo).iter().map(|b| b.to_string()));
    for (file, text) in files.iter().filter(|(f, _)| renders_strictly(f)) {
        found.extend(md::parse(text).problems.iter().map(|p| format!("{file}:{}: {}", p.line, p.what)));
    }
    let n_links: usize = files.values().map(|t| md::parse(t).links.len()).sum();
    if found.is_empty() {
        eprintln!(
            "docs {}: {} pieces, {} questions, {} decisions; {n_links} links in {} Markdown files resolve",
            if check_only { "are current" } else { "regenerated" },
            project.pieces.len(),
            project.questions.len(),
            project.decisions.len(),
            files.len()
        );
        return Ok(());
    }
    for f in &found {
        eprintln!("{f}");
    }
    Err(format!("{} problems in the docs or their data (above)", found.len()))
}

/// A living page: it must be in the Markdown subset the project view renders.
/// Records are left as written (docs/experiments, docs/audits,
/// docs/baselines), and docs/reference is written by `rwgpu docs`.
fn renders_strictly(path: &str) -> bool {
    !["docs/experiments/", "docs/audits/", "docs/baselines/", "docs/reference/"].iter().any(|p| path.starts_with(p))
}

/// `cargo xtask site [--out DIR]`: the project view (`site.rs`). `--check`:
/// the proof `cargo xtask ci` runs.
fn site_cmd(args: &[String]) -> Result {
    let out = match args {
        [] => root().join(site::OUT),
        [flag, dir] if flag == "--out" => root().join(dir),
        [flag] if flag == "--check" => return site::check(&root()),
        _ => return Err("site takes --out DIR, or --check".into()),
    };
    let written = site::write(&root(), &out)?;
    let bytes: u64 = written.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
    eprintln!("wrote the project view: {} files, {bytes} bytes, in {}", written.len(), display(&out));
    eprintln!("open {}, or serve it: cargo rwgpu serve --site {}", display(&out.join("index.html")), display(&out));
    Ok(())
}

/// The tracked Markdown, read from the working tree.
fn tracked_markdown() -> Result<std::collections::BTreeMap<String, String>> {
    let tracked = links::tracked(&root())?;
    let mut files = std::collections::BTreeMap::new();
    for path in tracked.iter().filter(|p| p.ends_with(".md")) {
        if let Ok(text) = std::fs::read_to_string(root().join(path)) {
            files.insert(path.clone(), text);
        }
    }
    Ok(files)
}

/// `cargo xtask links`: every relative link and anchor of tracked Markdown.
fn links_report() -> Result {
    let tracked = links::tracked(&root())?;
    let files = tracked_markdown()?;
    let broken = links::check(&links::Repo::new(&files, &tracked));
    for b in &broken {
        eprintln!("{b}");
    }
    let total: usize = files.values().map(|t| md::parse(t).links.len()).sum();
    eprintln!("{} links in {} Markdown files; {} do not resolve", total, files.len(), broken.len());
    if std::env::var_os("RWGPU_MD_PROBLEMS").is_some() {
        for (f, t) in &files {
            for p in md::parse(t).problems {
                eprintln!("{f}:{}: {}", p.line, p.what);
            }
        }
    }
    if broken.is_empty() { Ok(()) } else { Err(format!("{} broken links", broken.len())) }
}

// ---------------------------------------------------------------------------
// Budgets (budgets.rs, ADR 0033)

/// budgets.toml, checked against the templates `rwgpu` holds: each names a
/// table there, each table is named by one, and each reference game is an
/// example the gate plays. Time limits are multiplied by
/// RWGPU_TIME_BUDGET_SCALE (CI uses 4).
fn load_budgets() -> Result<budgets::Budgets> {
    let path = root().join("budgets.toml");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let scale = std::env::var("RWGPU_TIME_BUDGET_SCALE").ok().and_then(|v| v.parse::<i64>().ok()).unwrap_or(1);
    let b = budgets::Budgets::parse(&SourceFile::new("budgets.toml", text), scale).map_err(|p| p.join("\n"))?;
    let mut defs = Vec::new();
    let mut problems = Vec::new();
    for t in rwgpuengine_cli::templates::ALL {
        match t.def() {
            Ok(def) => {
                if !EXAMPLES.contains(&def.reference_game.as_str()) {
                    problems.push(format!(
                        "{}: reference_game `{}` is not one of the examples the gate plays ({})",
                        t.path(),
                        def.reference_game,
                        EXAMPLES.join(", ")
                    ));
                }
                defs.push(def);
            }
            Err(diags) => problems.extend(diags.iter().map(|d| d.render_human())),
        }
    }
    problems.extend(b.check_templates(&defs));
    if problems.is_empty() { Ok(b) } else { Err(problems.join("\n")) }
}

/// A bench of xtask run as a release build, its numbers on stdout.
fn release_bench(machine: &dist::Machine, bench: &str) -> Result<Vec<i64>> {
    let out =
        dist::release_command(machine, &root(), &["run", "--release", "--quiet", "--package", "xtask", "--", bench])
            .output()
            .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("{bench} failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let numbers: Vec<i64> = text.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    eprintln!("{bench}: {}", text.trim());
    Ok(numbers)
}

/// `cargo xtask budgets`: every row of the agent's half measured, then held
/// to the engine's limits and to each template's own.
fn budgets() -> Result {
    let b = load_budgets()?;
    let mut m = budgets::Measured::default();

    let wasm = web()?;
    let mut wasm_bytes = file_size(&wasm)?;
    cli_texts::check(&wasm)?;
    // Each template's module is held to its own row (ADR 0037).
    let open_world = web_open_world()?;
    cli_texts::check(&open_world)?;
    let mut open_world_bytes = file_size(&open_world)?;
    let city = web_city()?;
    cli_texts::check(&city)?;
    let mut city_bytes = file_size(&city)?;
    // A game with code ships its own module (ADR 0034): its template's row holds it too.
    for GameCode { example, package, .. } in &GAMES {
        let game = game_web(package)?;
        let bytes = file_size(&game)?;
        cli_texts::check(&game)?;
        let template = template_of(example)?;
        eprintln!("{example}'s web module ({template}), with its game code: {bytes} bytes");
        if template == "city-builder" {
            city_bytes = city_bytes.max(bytes);
        } else if template == "open-world" {
            open_world_bytes = open_world_bytes.max(bytes);
        } else {
            wasm_bytes = wasm_bytes.max(bytes);
        }
    }
    m.add_for("grid-builder", "web.wasm_bytes", wasm_bytes);
    m.add_for("open-world", "web.wasm_bytes", open_world_bytes);
    m.add_for("city-builder", "web.wasm_bytes", city_bytes);

    let cli = release_cli()?;
    m.add("cli.binary_bytes", file_size(&cli)?);

    let (external, proc_macros) = runtime_deps()?;
    eprintln!("runtime dependency tree: {}", external.join(", "));
    m.add("deps.runtime_crates", external.len() as i64);
    if !proc_macros.is_empty() {
        eprintln!("proc-macro crates in the runtime tree: {}", proc_macros.join(", "));
    }
    m.add("deps.proc_macro_crates", proc_macros.len() as i64);

    // Each bench is a release build like the others, so it shares their
    // compiled crates. A time over its limit is measured again (budgets::timed).
    let machine = dist::Machine::here(&root())?;
    let mut bench = |title: &str, bench: &str, rows: &[&str]| -> Result {
        step(title);
        let attempts = budgets::timed(&b, rows, || release_bench(&machine, bench))?;
        for (row, a) in rows.iter().zip(attempts) {
            m.add_attempts(row, a);
        }
        Ok(())
    };
    check_web_profile()?;
    bench(
        "render time (release, native)",
        "render-bench",
        &["time.render_frame_us", "time.paint_frame_us", "time.reference_town_frame_us"],
    )?;
    bench("simulation step (release, native)", "sim-step", &["time.sim_step_us"])?;
    bench("load and check (release, native)", "load-check", &["time.load_check_ms"])?;
    bench(
        "the finished Lantern Quarter (release, native)",
        "lantern-quarter-bench",
        &["time.lantern_quarter_load_ms", "time.lantern_quarter_step_us", "time.look_frame_ms"],
    )?;
    bench(
        "the finished River Town (release, native)",
        "river-town-bench",
        &["time.river_town_check_us", "time.river_town_step_us", "time.river_town_frame_us"],
    )?;

    bench(
        "Larkmoor and the 8 km road graph",
        "larkmoor-bench",
        &[
            "time.larkmoor_load_ms",
            "time.larkmoor_step_us",
            "time.larkmoor_frame_ms",
            "time.network_edit_us",
            "time.route_us",
        ],
    )?;
    bench("a morning of 100,000 citizens", "population-bench", &["time.city_step_us", "time.city_slowest_step_us"])?;

    let smoke_ms = budgets::timed(&b, &["time.smoke_chain_ms"], || Ok(vec![smoke()? as i64]))?;
    m.add_attempts("time.smoke_chain_ms", smoke_ms.into_iter().next().unwrap_or_default());

    step("incremental rebuild");
    run("cargo", &["build", "--bin", "rwgpu"])?;
    let rebuild = budgets::timed(&b, &["time.incremental_rebuild_ms"], || {
        // A changed env var read by rwgpuengine_sim (option_env!) forces the same
        // recompile as a source edit, without modifying files.
        let probe = format!("{:?}", std::time::SystemTime::now());
        eprintln!("$ RWGPU_REBUILD_PROBE=... cargo build --bin rwgpu");
        let start = Instant::now();
        let status = Command::new("cargo")
            .args(["build", "--bin", "rwgpu"])
            .env("RWGPU_REBUILD_PROBE", probe)
            .current_dir(root())
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("rebuild failed".into());
        }
        Ok(vec![start.elapsed().as_millis() as i64])
    })?;
    m.add_attempts("time.incremental_rebuild_ms", rebuild.into_iter().next().unwrap_or_default());

    m.add("tablet.startup_ms", 0);
    let missing = m.unmeasured(budgets::Gate::Ci);
    if !missing.is_empty() {
        return Err(format!("budgets: declared and not measured: {}", missing.join(", ")));
    }
    budgets::print_and_check(&budgets::report(&b, &m))
}

/// The web profile keeps the renderer fast (ADR 0017): the size-first
/// `opt-level = "z"` made frames 22% slower, so rwgpuengine_render and rwgpuengine_core
/// are built at `opt-level = 3`. A native measurement cannot see this, so
/// check the setting itself.
fn check_web_profile() -> Result {
    let text = std::fs::read_to_string(root().join("Cargo.toml")).map_err(|e| e.to_string())?;
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    for pkg in ["rwgpuengine_render", "rwgpuengine_core"] {
        if !compact.contains(&format!("[profile.web.package.{pkg}]opt-level=3")) {
            return Err(format!(
                "Cargo.toml: `[profile.web.package.{pkg}] opt-level = 3` is missing; without it web frames are \
                 ~60% slower (ADR 0017)"
            ));
        }
    }
    Ok(())
}

/// Microseconds for one 640x480 frame of Tiny Town with its town built
/// (`build_town` at frame 120), two ways: `Session::render` (the reference
/// pixels plus the frame report, what `rwgpu shot` does) and a `Presenter`
/// made to repaint (what a player does for a frame that changed: build the
/// render list and paint it, with the buffers it keeps between frames). Each
/// is the median of 5 batches of 100. The third number is the CPU reference
/// renderer on a town of 5,000 boxes at 1280x720 ([`town::town`]): the render
/// list, its projection and the pixels with their owners, median of 5
/// batches of 10. Printed on stdout as `render paint town`; meant for a
/// release build (`budgets` runs it that way).
/// The open world's reference frame (Q30): the street at 1920 x 1080, at
/// noon and at night, drawn by the CPU reference with its look (the
/// projection, the pixels with their owners, the sun's map and the look's
/// pass), as `rwgpu shot` draws it. Prints the slower of the two medians of
/// three, in milliseconds. The street stands in for the district (E7.5).
fn look_bench() -> Result {
    use rwgpuengine_runtime::{Game, Session, SessionConfig};
    let dir = root().join("examples/street");
    let mut vfs = rwgpuengine_data::Vfs::from_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let project = vfs.get("rwgpu.toml").ok_or("examples/street: no rwgpu.toml")?;
    let big = project.replace("width = 960", "width = 1920").replace("height = 540", "height = 1080");
    vfs.insert("rwgpu.toml", big);
    let mut session =
        Session::load(&vfs, &SessionConfig::default(), Game::data_only()).map_err(|d| format!("{d:?}"))?;
    let noon = session.render_list(false);
    session.run_to(600);
    let night = session.render_list(false);
    let mut worst = 0u128;
    for list in [noon, night] {
        let mut times: Vec<u128> = (0..3)
            .map(|_| {
                let start = Instant::now();
                let frame = rwgpuengine_render::render(&rwgpuengine_render::project(&list));
                std::hint::black_box(frame);
                start.elapsed().as_millis()
            })
            .collect();
        times.sort_unstable();
        worst = worst.max(times[1]);
    }
    println!("{worst}");
    Ok(())
}

fn render_bench() -> Result {
    use rwgpuengine_runtime::{Game, Presenter, Session, SessionConfig};
    let vfs = rwgpuengine_data::Vfs::from_dir(&root().join("examples/tiny_town")).map_err(|e| e.to_string())?;
    let cfg = SessionConfig { script: Some("tests/build_town.toml".into()), ..SessionConfig::default() };
    let mut session = Session::load(&vfs, &cfg, Game::data_only()).map_err(|d| format!("{d:?}"))?;
    while session.frame() < 120 {
        session.step(&Default::default());
    }
    let median = |n: u32, frame: &mut dyn FnMut()| {
        for _ in 0..n / 5 {
            frame();
        }
        let mut batches: Vec<u128> = (0..5)
            .map(|_| {
                let start = Instant::now();
                for _ in 0..n {
                    frame();
                }
                start.elapsed().as_micros() / n as u128
            })
            .collect();
        batches.sort_unstable();
        batches[2]
    };
    let render = median(100, &mut || {
        std::hint::black_box(session.render());
    });
    let mut presenter = Presenter::new();
    let paint = median(100, &mut || {
        presenter.reset();
        presenter.present(&session);
        std::hint::black_box(presenter.pixels());
    });
    let big = Session::load(&town::town(5_000), &SessionConfig::default(), Game::data_only())
        .map_err(|d| format!("{d:?}"))?;
    let town = median(10, &mut || {
        std::hint::black_box(rwgpuengine_render::render(&big.projected(false)));
    });
    println!("{render} {paint} {town}");
    Ok(())
}

/// The bytes of every file in a folder and the folders in it.
fn folder_bytes(dir: &Path) -> Result<i64> {
    let mut total = 0;
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        total += if path.is_dir() { folder_bytes(&path)? } else { file_size(&path)? };
    }
    Ok(total)
}

fn file_size(p: &Path) -> Result<i64> {
    Ok(std::fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?.len() as i64)
}

/// (external crates, proc-macro crates) in rwgpuengine_runtime's normal dependency tree.
fn runtime_deps() -> Result<(Vec<String>, Vec<String>)> {
    deps(&root(), &["-p", "rwgpuengine_runtime"])
}

/// (external crates, proc-macro crates) in the normal dependency tree that
/// `cargo tree <which>` prints in the workspace at `dir`.
fn deps(dir: &Path, which: &[&str]) -> Result<(Vec<String>, Vec<String>)> {
    let mut args = vec!["tree"];
    args.extend_from_slice(which);
    args.extend_from_slice(&["-e", "normal", "--prefix", "none", "--format", "{p}"]);
    let (ok, tree) = capture("cargo", &args, dir)?;
    if !ok {
        return Err("cargo tree failed".into());
    }
    // `name vX.Y.Z ...`: a crate is counted once whatever its versions; a
    // proc macro once per version that is in this tree, since each version is
    // a compiler plugin of its own (and another system's version is not).
    let mut found: Vec<(String, String)> = tree
        .lines()
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            Some((words.next()?.to_string(), words.next()?.trim_start_matches('v').to_string()))
        })
        .filter(|(n, _)| !n.starts_with("rwgpuengine_") && n != "gpu_check")
        .collect();
    found.sort();
    found.dedup();
    let mut names: Vec<String> = found.iter().map(|(n, _)| n.clone()).collect();
    names.dedup();

    let (ok, meta) = capture("cargo", &["metadata", "--format-version", "1"], dir)?;
    if !ok {
        return Err("cargo metadata failed".into());
    }
    let meta = Json::parse(&meta).map_err(|e| format!("cargo metadata: {e}"))?;
    let mut proc_macros = Vec::new();
    for pkg in meta.get("packages").and_then(Json::as_array).unwrap_or(&[]) {
        let name = pkg.get("name").and_then(Json::as_str).unwrap_or("");
        let version = pkg.get("version").and_then(Json::as_str).unwrap_or("");
        let is_pm = pkg.get("targets").and_then(Json::as_array).unwrap_or(&[]).iter().any(|t| {
            t.get("kind").and_then(Json::as_array).unwrap_or(&[]).iter().any(|k| k.as_str() == Some("proc-macro"))
        });
        if is_pm && found.iter().any(|(n, v)| n == name && v == version) {
            proc_macros.push(format!("{name} {version}"));
        }
    }
    proc_macros.sort();
    Ok((names, proc_macros))
}

// ---------------------------------------------------------------------------
// The players' half (players/): everything that needs a GPU

/// `cargo xtask gpu`: the gate of the players' half. It is separate from
/// `ci`, which never needs a GPU and never compiles wgpu.
///
/// - `--fast`: only the picture check, built incrementally. For the edit loop.
/// - `--study`: the options ADR 0021 chose between, measured on this adapter.
/// - `--window`: also replay a playtest in a real window (a desktop, or a
///   virtual display such as `xvfb-run`), and compare what the window showed.
/// - anything after `--` goes to the check itself (`players/gpu_check`).
fn gpu(args: &[String]) -> Result {
    let split = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let (flags, pass) = (&args[..split], &args[(split + 1).min(args.len())..]);
    let pass: Vec<&str> = pass.iter().map(String::as_str).collect();
    if let Some(bad) = flags.iter().find(|a| !["--fast", "--study", "--window"].contains(&a.as_str())) {
        return Err(format!(
            "unknown option `{bad}`: gpu takes --fast, --study, --window, and `-- <options of the check>`"
        ));
    }
    let window = flags.iter().any(|a| a == "--window");
    let players = root().join("players");
    let b = load_budgets()?;
    let pixels = b.engine("players.pixels_apart").to_string();
    // The check holds a real GPU's frame times to the least limit a template gives
    // (scaled by RWGPU_TIME_BUDGET_SCALE), retrying up to three times when over.
    let frame_us = b.tightest("players.gpu_frame_us").unwrap_or(i64::from(u32::MAX)).to_string();
    let river_town_frame_us = b.tightest("players.river_town_gpu_frame_us").unwrap_or(i64::from(u32::MAX)).to_string();
    let city_frame_us = b.tightest("players.city_gpu_frame_us").unwrap_or(i64::from(u32::MAX)).to_string();
    let look_frame_us = b.tightest("players.look_gpu_frame_us").unwrap_or(i64::from(u32::MAX)).to_string();
    // The open world's tolerance (ADR 0037), from its own rows.
    let look_limits = format!(
        "{},{},{}",
        b.tightest("players.look_structure_pixels_apart").unwrap_or(64),
        b.tightest("players.look_far_ppm").unwrap_or(1_000),
        b.tightest("players.look_mean_milli").map_or(500, |m| m + 1)
    );
    let limits = [
        "--max-pixels",
        pixels.as_str(),
        "--frame-budget-us",
        frame_us.as_str(),
        "--river-town-frame-budget-us",
        river_town_frame_us.as_str(),
        "--look-frame-budget-us",
        look_frame_us.as_str(),
        "--city-frame-budget-us",
        city_frame_us.as_str(),
        "--look-limits",
        look_limits.as_str(),
    ];

    // Release builds of the players' half go to one folder of their own.
    // The gate empties it first (it times a clean build); --fast and --study
    // build on what is there, with the same remapping (ADR 0023), so the
    // edit loop and the gate share what they compiled.
    let machine = dist::Machine::here(&root())?;
    let built = players.join("target-release");
    let built_s = built.to_string_lossy().into_owned();
    let study = flags.iter().any(|a| a == "--study");
    if study || flags.iter().any(|a| a == "--fast") {
        let mut cmd = vec!["run", "--release", "--quiet", "-p", "gpu_check", "--target-dir", &built_s, "--"];
        cmd.extend_from_slice(&limits);
        if study {
            cmd.push("--study");
        }
        cmd.extend_from_slice(&pass);
        return dist::cargo_release(&machine, &players, &cmd);
    }

    step("the agent's half does not know wgpu");
    let lock = std::fs::read_to_string(root().join("Cargo.lock")).map_err(|e| format!("Cargo.lock: {e}"))?;
    if let Some(line) = lock.lines().find(|l| l.starts_with("name = \"wgpu") || *l == "name = \"winit\"") {
        return Err(format!("Cargo.lock of the agent's half has `{line}`; GPU and window crates belong in players/"));
    }
    eprintln!("ok: no GPU or window crate in Cargo.lock");

    step("players: format");
    run_in(
        &players,
        "cargo",
        &[
            "fmt",
            "--check",
            "-p",
            "rwgpuengine_gpu",
            "-p",
            "rwgpuengine_player",
            "-p",
            "gpu_check",
            "-p",
            "river_town_player",
            "-p",
            "tiny_town_stroll_player",
            "-p",
            "car_yard_player",
            "-p",
            "lantern_quarter_player",
            "-p",
            "larkmoor_player",
        ],
    )?;
    step("players: clippy (native)");
    run_in(&players, "cargo", &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])?;
    step("players: clippy (wasm): the renderer and the web player must build for the browser");
    let wasm = [
        "clippy",
        "-p",
        "rwgpuengine_gpu",
        "-p",
        "rwgpuengine_player",
        "-p",
        "river_town_player",
        "-p",
        "tiny_town_stroll_player",
        "-p",
        "car_yard_player",
        "-p",
        "lantern_quarter_player",
        "-p",
        "larkmoor_player",
        "--target",
        "wasm32-unknown-unknown",
        "--",
        "-D",
        "warnings",
    ];
    run_in(&players, "cargo", &wasm)?;
    step("players: tests");
    run_in(&players, "cargo", &["test", "--workspace"])?;

    let mut m = budgets::Measured::default();
    step("players: dependencies");
    // Counted for each system; each budget is held on the system where its
    // number is the largest.
    let (mut crates, mut macros) = (0, 0);
    for target in ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin"] {
        let (external, proc_macros) = deps(&players, &["--workspace", "--target", target])?;
        eprintln!(
            "{target}: {} rented crates; {} proc macros ({})",
            external.len(),
            proc_macros.len(),
            proc_macros.join(", ")
        );
        crates = crates.max(external.len());
        macros = macros.max(proc_macros.len());
    }
    // The web player: the players' workspace built for the browser.
    let (web, web_macros) = deps(&players, &["--workspace", "--target", "wasm32-unknown-unknown"])?;
    eprintln!(
        "wasm32-unknown-unknown (the web player): {} rented crates; {} proc macros ({})",
        web.len(),
        web_macros.len(),
        web_macros.join(", ")
    );
    crates = crates.max(web.len());
    macros = macros.max(web_macros.len());
    m.add("players.crates", crates as i64);
    m.add("players.proc_macro_crates", macros as i64);

    step("players: clean release build (the check and the player)");
    // Emptied first, so nothing is reused; the check and the player then run
    // from there, so nothing is built twice.
    let _ = std::fs::remove_dir_all(&built);
    let start = Instant::now();
    let programs = players_release(&machine, &built)?;
    // Measured once: a second clean build would cost a minute or more.
    m.add("players.clean_release_build_ms", start.elapsed().as_millis() as i64);
    step("players: no path of this machine in the programs");
    let paths = dist::check_artifacts(&machine, &root(), &programs);

    step("players: the wgpu renderer against the CPU reference");
    let exe = built.join("release").join(format!("gpu_check{}", std::env::consts::EXE_SUFFIX));
    let results = root().join("target/gpu-check/results.txt");
    let _ = std::fs::remove_file(&results);
    let mut cmd = limits.to_vec();
    cmd.extend_from_slice(&pass);
    let checked = run_in(&root(), &exe.to_string_lossy(), &cmd);
    // What the check measured: `key value [value2 ...]` lines.
    let text = std::fs::read_to_string(&results).unwrap_or_default();
    let measured = |key: &str| parse_result_attempts(&text, key).and_then(|v| v.first().copied());
    if let Some(px) = measured("pixels_apart") {
        m.add("players.pixels_apart", px);
    }
    // Only a real GPU is held to the frame times; a software adapter's are printed.
    let real_gpu = measured("real_gpu") == Some(1);
    for row in
        ["gpu_frame_us", "river_town_gpu_frame_us", "look_gpu_frame_us", "larkmoor_gpu_frame_us", "city_gpu_frame_us"]
    {
        if let Some(attempts) = parse_result_attempts(&text, row) {
            let name = format!("players.{row}");
            if real_gpu {
                m.add_attempts(&name, attempts);
            } else {
                m.add_printed(&name, attempts.into_iter().min().unwrap_or(0));
            }
        }
    }
    // The open world's tolerance and its GPU memory (ADR 0037).
    for row in [
        "look_structure_pixels_apart",
        "look_far_ppm",
        "look_mean_milli",
        "look_gpu_memory_bytes",
        "drive_gpu_memory_bytes",
        "city_gpu_memory_bytes",
    ] {
        if let Some(v) = measured(row) {
            m.add(&format!("players.{row}"), v);
        }
    }
    // A looked frame in a window is held by the open world's tolerance (ADR 0037).
    let look =
        (b.tightest("players.look_far_ppm").unwrap_or(1_000), b.tightest("players.look_mean_milli").unwrap_or(499));
    let played = player_programs(&built, b.engine("players.pixels_apart"), look, window);

    // The web player: built, measured, and played in a browser; then every
    // example exported with it and played from the folder (ADR 0025).
    let mut browser = Ok(web::Measured::default());
    let mut exported = Ok(web::Measured::default());
    let px_limit = b.engine("players.pixels_apart");
    match web::build(&machine) {
        Ok(dir) => {
            let download = web::download_bytes(&dir)?;
            let mut downloads = std::collections::BTreeMap::new();
            for name in ["grid-builder", "open-world"] {
                downloads.insert(name.to_owned(), download);
            }
            cli_texts::check(&dir.join("rwgpu_web_bg.wasm"))?;
            // Each game with code: its own web player, the engine's page around a module with its code
            // (ADR 0034), held to the same row.
            let mut games = Vec::new();
            for g in &GAMES {
                let gdir = web::build_game(&machine, g.player, example_name(g.example))?;
                let bytes = web::download_bytes(&gdir)?;
                eprintln!("{}'s web player, with its game code: {bytes} bytes (the engine's: {download})", g.example);
                cli_texts::check(&gdir.join("rwgpu_web_bg.wasm"))?;
                let current = downloads.entry(template_of(g.example)?).or_default();
                *current = (*current).max(bytes);
                games.push((g, gdir));
            }
            for (name, bytes) in downloads {
                m.add_for(&name, "players.web_download_bytes", bytes);
            }
            if let Ok(expected) = &played {
                // Who plays what: the engine's player and `rwgpu` the examples without code, each game's
                // own player and command the game's (built in release for fast `shot` / `serve`).
                let mut runs = vec![web::Run {
                    player: dir.clone(),
                    command: release_command("rwgpu"),
                    expected: expected.iter().filter(|e| game_code(e.example).is_none()).cloned().collect(),
                }];
                for (g, gdir) in &games {
                    runs.push(web::Run {
                        player: gdir.clone(),
                        command: release_command(g.command),
                        expected: expected.iter().filter(|e| e.example == g.example).cloned().collect(),
                    });
                }
                browser = web::check_runs(&runs, &exe, px_limit, &web::Served::Serve);
                let start = Instant::now();
                let mut river_town = None;
                let mut lantern_quarter = None;
                exported = export_folders(&runs, &machine).and_then(|folders| {
                    m.add("players.larkmoor_folder_bytes", folder_bytes(&folders.join("larkmoor"))?);
                    river_town = Some(folder_bytes(&folders.join("river_town"))?);
                    lantern_quarter = Some(folder_bytes(&folders.join("lantern_quarter"))?);
                    let mut all = web::Measured::default();
                    for base in ["/", PAGES_BASE] {
                        let served = web::Served::Export { folders: &folders, base };
                        let m = web::check_runs(&runs, &exe, px_limit, &served)?;
                        all.ran |= m.ran;
                        all.pixels_apart = all.pixels_apart.max(m.pixels_apart);
                        all.summary.extend(m.summary);
                    }
                    Ok(all)
                });
                eprintln!(
                    "rwgpu export web: every example exported and played in a browser at / and under {PAGES_BASE} in \
                     {:.1} s",
                    start.elapsed().as_secs_f64()
                );
                if let Some(bytes) = river_town {
                    m.add("players.river_town_folder_bytes", bytes);
                }
                if let Some(bytes) = lantern_quarter {
                    m.add("players.lantern_quarter_folder_bytes", bytes);
                }
                let px = [&browser, &exported].iter().filter_map(|m| m.as_ref().ok()?.pixels_apart).max();
                if let Some(px) = px {
                    m.add_as("players.pixels_apart", "players.web_pixels_apart", px);
                }
            }
        }
        Err(e) => browser = Err(e),
    }
    let budgets = budgets::print_and_check(&budgets::report(&b, &m));
    for (title, m) in
        [("the web player in a browser", &browser), ("rwgpu export web's folders in a browser", &exported)]
    {
        if let Ok(m) = m
            && m.ran
        {
            eprintln!("\n{title}:");
            for line in &m.summary {
                eprintln!("  {line}");
            }
        }
    }
    checked?;
    played?;
    browser?;
    exported?;
    paths?;
    budgets?;
    eprintln!("\ngpu: all green");
    Ok(())
}

/// Every example exported by `rwgpu` (the debug build, which finds the
/// workspace's WebGPU player) into `target/web-check-export/folders/<name>`,
/// for the browser check; and proved like any export: it took that player, a
/// second export naming it gives the same bytes, and no file holds a path of
/// this machine (ADR 0025). A game with code is exported by its own command
/// with its own web player, named (ADR 0034).
fn export_folders(runs: &[web::Run], machine: &dist::Machine) -> Result<PathBuf> {
    step("rwgpu export web: every example with the WebGPU player");
    let top = root().join("target/web-check-export");
    let _ = std::fs::remove_dir_all(&top);
    let (folders, named) = (top.join("folders"), top.join("named"));
    // Non-code examples are exported by the debug `rwgpu` so the lookup of the
    // workspace's `target/web-player` (`SOURCE_TREE`) is proved without `--web-player`.
    let debug_rwgpu = debug_command("rwgpu");
    for example in EXAMPLES {
        let name = example_name(example);
        let run =
            runs.iter().find(|r| r.expected.iter().any(|e| e.example == example)).ok_or("an example no run plays")?;
        let json = match game_code(example) {
            None => export_web(&debug_rwgpu, example, &folders.join(name), None)?,
            Some(_) => export_web(&run.command, example, &folders.join(name), Some(("--web-player", &run.player)))?,
        };
        expect_player(&json, "webgpu", &run.player)?;
        let export_cmd = if game_code(example).is_none() { &debug_rwgpu } else { &run.command };
        export_web(export_cmd, example, &named.join(name), Some(("--web-player", &run.player)))?;
        let files = same_folders(&folders.join(name), &named.join(name))?;
        dist::check_artifacts(machine, &root(), &files)?;
    }
    Ok(folders)
}

/// The `rwgpu-player` program, run as a person or an agent runs it.
///
/// - Every example playtest, replayed with no window, ends in the state hash
///   `rwgpu test` reports for it.
/// - `rwgpu play` finds the program on PATH and passes its arguments on.
/// - With `window`, a playtest replayed in a real window reaches its hash
///   too, and the picture read back from the window is the reference's
///   picture, scaled.
fn player_programs(
    built: &Path,
    pixels_apart: i64,
    (far_ppm, mean_milli): (i64, i64),
    window: bool,
) -> Result<Vec<web::Expected>> {
    step("players: the rwgpu-player program against `rwgpu test`");
    let bin = built.join("release");
    let player = bin.join(format!("rwgpu-player{}", std::env::consts::EXE_SUFFIX)).to_string_lossy().into_owned();
    // Build all five commands in release in one parallel Cargo invocation so
    // `test` and `shot` on long open-world playtests (43,200 frames) run in
    // seconds instead of minutes; keep debug `rwgpu` only for `export_folders`'s
    // workspace-player lookup (`SOURCE_TREE`).
    let mut rel_args = vec!["build", "--release", "--quiet", "-p", "rwgpuengine_cli", "--bin", "rwgpu"];
    for g in &GAMES {
        rel_args.extend(["-p", g.package, "--bin", g.command]);
    }
    run("cargo", &rel_args)?;
    run("cargo", &["build", "--quiet", "--bin", "rwgpu"])?;
    let rwgpu = release_command("rwgpu").to_string_lossy().into_owned();
    let programs = |example: &str| -> (String, String) {
        match game_code(example) {
            Some(g) => (
                release_command(g.command).to_string_lossy().into_owned(),
                bin.join(format!("{}{}", g.player_program, std::env::consts::EXE_SUFFIX))
                    .to_string_lossy()
                    .into_owned(),
            ),
            None => (rwgpu.clone(), player.clone()),
        }
    };
    let json = |program: &str, args: &[&str], path: Option<&Path>| -> Result<Json> {
        let mut cmd = Command::new(program);
        cmd.args(args).current_dir(root());
        if let Some(dir) = path {
            let mut dirs = vec![dir.to_path_buf()];
            dirs.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
            cmd.env("PATH", std::env::join_paths(dirs).map_err(|e| e.to_string())?);
        }
        let out = finish_within(cmd, 180)?;
        let text = String::from_utf8_lossy(&out.stdout);
        let j = Json::parse(&text).map_err(|e| {
            format!("{program} {}: bad JSON ({e}): {text}{}", args.join(" "), String::from_utf8_lossy(&out.stderr))
        })?;
        if j.get("ok").and_then(Json::as_bool) != Some(true) {
            return Err(format!("{program} {} failed: {}", args.join(" "), j.to_pretty()));
        }
        Ok(j)
    };
    let field = |j: &Json, k: &str| j.get(k).map(|v| v.as_str().map_or_else(|| v.to_compact(), str::to_string));
    let mut expected = Vec::new();
    for example in EXAMPLES {
        let (command, program) = programs(example);
        // `cargo xtask ci` proves every game's CPU wasm32 parity; here we collect
        // native hashes (`--native`) and hold both the native GPU player and the
        // WebGPU wasm32 browser player (WebGPU + CPU fallback) to them.
        let tests = json(&command, &["test", example, "--native", "--json"], None)?;
        let shown = Path::new(&program).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        for t in tests.get("tests").and_then(Json::as_array).unwrap_or(&[]) {
            let (path, hash) = (field(t, "path").unwrap_or_default(), field(t, "state_hash").unwrap_or_default());
            let got = json(&program, &[example, "--input", &path, "--headless", "--json"], None)?;
            let ok = field(&got, "state_hash").as_deref() == Some(hash.as_str())
                && field(&got, "frame") == field(t, "frames");
            eprintln!(
                "{} {example}/{path}: test {hash}, {shown} {} at frame {} ({} frames drawn)",
                if ok { "ok  " } else { "FAIL" },
                field(&got, "state_hash").unwrap_or_default(),
                field(&got, "frame").unwrap_or_default(),
                field(&got, "frames_drawn").unwrap_or_default(),
            );
            if !ok {
                return Err(format!("{shown} does not reach `test`'s state for {example}/{path}"));
            }
            let frames = field(t, "frames").unwrap_or_default();
            expected.push(web::Expected { example, test: path, frames, state: hash });
        }
    }
    // The last playtest of an example without game code: what the generic player plays.
    let last = expected.iter().rev().find(|e| game_code(e.example).is_none()).cloned().ok_or("no example playtests")?;
    let (example, path, hash) = (last.example, last.test, last.state);
    let got = json(&rwgpu, &["play", example, "--input", &path, "--headless", "--json"], Some(&bin))?;
    if field(&got, "state_hash").as_deref() != Some(hash.as_str()) {
        return Err(format!("`rwgpu play` (the player found on PATH) did not reach {hash}: {}", got.to_pretty()));
    }
    eprintln!("ok   rwgpu play {example} --input {path} --headless: found rwgpu-player on PATH, state {hash}");

    if !window {
        return Ok(expected);
    }
    step("players: a replay in a real window");
    let shot = root().join("target/player/window.png");
    let reference = root().join("target/player/reference.png");
    let _ = std::fs::remove_file(&shot);
    let start = Instant::now();
    let got = json(&player, &[example, "--input", &path, "--screenshot", &shot.to_string_lossy(), "--json"], None)?;
    let took = start.elapsed().as_secs_f64();
    let window_json = got.get("window").map(Json::to_compact).unwrap_or_default();
    if field(&got, "state_hash").as_deref() != Some(hash.as_str())
        || got.get("headless").and_then(Json::as_bool) != Some(false)
    {
        return Err(format!("the replay in a window did not reach {hash}: {}", got.to_pretty()));
    }
    eprintln!("ok   {example}/{path} in a window ({took:.1} s): state {hash}; window {window_json}");
    let scene_test = format!("{example}/{path}");
    json(&rwgpu, &["shot", &scene_test, "--out", &reference.to_string_lossy(), "--json"], None)?;
    let read = |p: &Path| -> Result<rwgpuengine_render::image::Image> {
        let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        rwgpuengine_render::image::decode_png(&bytes)
    };
    let (win, refr) = (read(&shot)?, read(&reference)?);
    let scale = win.width / refr.width.max(1);
    if scale == 0 || win.width != refr.width * scale || win.height != refr.height * scale {
        eprintln!(
            "note: the window is {} x {}, not a whole multiple of the {} x {} frame; its picture is not compared",
            win.width, win.height, refr.width, refr.height
        );
        return Ok(expected);
    }
    // Each frame pixel is a block of scale x scale window pixels.
    let at = |img: &rwgpuengine_render::image::Image, x: u32, y: u32| {
        let i = ((y * img.width + x) * 4) as usize;
        [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]]
    };
    // An open world's picture (ADR 0037): the template's tolerance, not the edge rule.
    if template_of(example)? == "open-world" {
        let (mut far, mut sum) = (0i64, 0i64);
        for y in 0..refr.height {
            for x in 0..refr.width {
                let want = at(&refr, x, y);
                let d = (0..scale * scale)
                    .map(|k| {
                        let got = at(&win, x * scale + k % scale, y * scale + k / scale);
                        (0..3).map(|c| want[c].abs_diff(got[c])).max().unwrap_or(0)
                    })
                    .max()
                    .unwrap_or(0);
                sum += i64::from(d);
                far += i64::from(d > 8);
            }
        }
        let n = u64::from(refr.width * refr.height).max(1);
        let up = |v: i64, k: u64| ((v as u64) * k).div_ceil(n) as i64;
        let (ppm, milli) = (up(far, 1_000_000), up(sum, 1000));
        let ok = ppm <= far_ppm && milli <= mean_milli;
        eprintln!(
            "{} the window's picture, read back, against the reference: {far} pixels more than 8 levels apart ({ppm} \
             a million, limit {far_ppm}), mean {milli} thousandths of a level (limit {mean_milli})",
            if ok { "ok  " } else { "FAIL" }
        );
        if !ok {
            return Err(format!("the window's look is outside the open world's tolerance (see {})", shot.display()));
        }
        return Ok(expected);
    }
    let mut apart = 0i64;
    for y in 0..refr.height {
        for x in 0..refr.width {
            if (0..scale * scale).any(|k| at(&win, x * scale + k % scale, y * scale + k / scale) != at(&refr, x, y)) {
                apart += 1;
            }
        }
    }
    eprintln!(
        "{} the window's picture, read back, against the reference: {apart} of {} frame pixels apart (limit {pixels_apart})",
        if apart <= pixels_apart { "ok  " } else { "FAIL" },
        refr.width * refr.height
    );
    if apart > pixels_apart {
        return Err(format!("the window showed {apart} pixels apart from the reference (see {})", shot.display()));
    }
    Ok(expected)
}

/// Run `cmd` and collect its output, killing it after `seconds`: a window
/// that never opens must fail the gate, not hang it.
fn finish_within(mut cmd: Command, seconds: u64) -> Result<std::process::Output> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{cmd:?}: {e}"))?;
    // Read both pipes while waiting, so a full pipe cannot stop the child.
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let stdout = drain(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let stderr = drain(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if start.elapsed().as_secs() >= seconds {
            let _ = child.kill();
            let _ = child.wait();
            let err = stderr.join().unwrap_or_default();
            return Err(format!(
                "{cmd:?} did not finish in {seconds} s and was stopped: {}",
                String::from_utf8_lossy(&err)
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    Ok(std::process::Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

/// Parse one `key v1 [v2 ...]` line from `gpu_check`'s `results.txt`.
fn parse_result_attempts(text: &str, key: &str) -> Option<Vec<i64>> {
    text.lines().find_map(|l| {
        let rest = l.strip_prefix(key)?;
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let nums: Vec<i64> = rest.split_whitespace().filter_map(|w| w.parse::<i64>().ok()).collect();
        (!nums.is_empty()).then_some(nums)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_result_attempts_reads_single_and_multi_attempt_lines() {
        let text = "gpu_frame_us 1041\nriver_town_gpu_frame_us 16400 321\nlook_gpu_frame_us 21291 13800\n\
                    look_gpu_memory_bytes 177526052\nreal_gpu 1\n";
        assert_eq!(parse_result_attempts(text, "gpu_frame_us"), Some(vec![1041]));
        assert_eq!(parse_result_attempts(text, "river_town_gpu_frame_us"), Some(vec![16400, 321]));
        assert_eq!(parse_result_attempts(text, "look_gpu_frame_us"), Some(vec![21291, 13800]));
        assert_eq!(parse_result_attempts(text, "look_gpu"), None, "must not match a prefix of another key");
        assert_eq!(parse_result_attempts(text, "real_gpu"), Some(vec![1]));
    }

    #[test]
    fn inject_pages_links_adds_relative_anchors_and_rejects_absolute() {
        let dir = std::env::temp_dir().join(format!("rwgpu-pages-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("index.html");
        std::fs::write(&file, "<header>\n  <h1>rwgpu player</h1>\n</header>\n").unwrap();

        assert!(inject_pages_links(&file, &[("/lantern-quarter/", "Bad")]).is_err());
        assert!(inject_pages_links(&file, &[("https://example.com/", "Bad")]).is_err());
        inject_pages_links(
            &file,
            &[("river-town/", "River Town"), ("lantern-quarter/", "Lantern Quarter"), ("project/", "Project")],
        )
        .unwrap();
        let html = std::fs::read_to_string(&file).unwrap();
        assert!(html.contains("href=\"river-town/\">River Town</a>"));
        assert!(html.contains("href=\"lantern-quarter/\">Lantern Quarter</a>"));
        assert!(html.contains("href=\"project/\">Project</a>"));
        assert!(html.contains("</header>"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inject_project_pages_links_scales_prefix_by_depth() {
        let dir = std::env::temp_dir().join(format!("rwgpu-project-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("decisions")).unwrap();
        std::fs::create_dir_all(dir.join("handoff/desktop-app")).unwrap();
        let tpl = "<header><nav class=\"nav\"><a href=\"index.html\">Overview</a></nav></header>\n";
        std::fs::write(dir.join("index.html"), tpl).unwrap();
        std::fs::write(dir.join("decisions/index.html"), tpl).unwrap();
        std::fs::write(dir.join("handoff/desktop-app/index.html"), tpl).unwrap();

        assert!(inject_project_pages_links(&dir, &[("/bad/", "Bad")]).is_err());
        let count = inject_project_pages_links(
            &dir,
            &[("", "Tiny Town"), ("river-town/", "River Town"), ("lantern-quarter/", "Lantern Quarter")],
        )
        .unwrap();
        assert_eq!(count, 3);
        let root_html = std::fs::read_to_string(dir.join("index.html")).unwrap();
        assert!(root_html.contains("href=\"../\">Tiny Town</a>"));
        assert!(root_html.contains("href=\"../river-town/\">River Town</a>"));
        let d1_html = std::fs::read_to_string(dir.join("decisions/index.html")).unwrap();
        assert!(d1_html.contains("href=\"../../\">Tiny Town</a>"));
        assert!(d1_html.contains("href=\"../../lantern-quarter/\">Lantern Quarter</a>"));
        let d2_html = std::fs::read_to_string(dir.join("handoff/desktop-app/index.html")).unwrap();
        assert!(d2_html.contains("href=\"../../../\">Tiny Town</a>"));
        assert!(d2_html.contains("href=\"../../../river-town/\">River Town</a>"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
