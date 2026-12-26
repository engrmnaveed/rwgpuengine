//! Package an author-owned game without enrolling it in either workspace.
//! The generated adapter is a separate Cargo root. Its two builds must
//! resolve the same engine source as the game, including the git revision.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use rwgpuengine_cli::web as files;
use rwgpuengine_core::json::Json;
use rwgpuengine_data::{Vfs, check_project};

use crate::{Result, dist, web};

const PLAYER: &str = "rwgpu_game_player";
const NATIVE: &str = r#"fn main() {
    let root = std::env::current_exe().expect("locate player");
    let data = root.parent().unwrap().join("game");
    let mut args = vec![data.to_string_lossy().into_owned()];
    args.extend(std::env::args().skip(1));
    std::process::exit(rwgpuengine_player::main_with_game(args, &game::game));
}
"#;
const BROWSER: &str = r#"#![cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn use_external_game() {
    rwgpuengine_player::web::use_game(game::game);
}
"#;

fn io(e: std::io::Error) -> String {
    e.to_string()
}

fn text(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| format!("expected a UTF-8 path: {}", path.display()))
}

fn metadata(dir: &Path) -> Result<Json> {
    eprintln!("Resolving Cargo packages in {}", dir.display());
    let mut cargo = Command::new("cargo");
    cargo.current_dir(dir).args(["metadata", "--format-version", "1"]);
    // The disposable wrapper starts from the game's lock on each build.
    // Let a warm cache satisfy it without refreshing the registry. Fall
    // back to ordinary Cargo resolution when a dependency is missing.
    let mut out = cargo.arg("--offline").output().map_err(io)?;
    if !out.status.success() {
        out =
            Command::new("cargo").current_dir(dir).args(["metadata", "--format-version", "1"]).output().map_err(io)?;
    }
    if !out.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Json::parse(std::str::from_utf8(&out.stdout).map_err(|e| e.to_string())?)
}

fn one<'a>(meta: &'a Json, name: &str) -> Result<&'a Json> {
    let mut matches = meta
        .get("packages")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .filter(|p| p.get("name").and_then(Json::as_str) == Some(name));
    match (matches.next(), matches.next()) {
        (Some(package), None) => Ok(package),
        _ => Err(format!("expected a single {name} package, check the game's engine dependency")),
    }
}

fn field<'a>(j: &'a Json, key: &str) -> Result<&'a str> {
    j.get(key).and_then(Json::as_str).ok_or_else(|| format!("cargo metadata has no {key}"))
}

fn quote(path: &Path) -> Result<String> {
    Ok(Json::from(text(path)?).to_compact())
}

// Cargo cannot always discover the GPU crate in a nested git workspace.
// Use the checkout Cargo already resolved. Redirect the adapter's git
// dependency to the very same files so the two halves share Rust types.
fn game_patch(engine: &Path, source: Option<&str>, version: &str) -> Result<String> {
    let Some(source) = source else { return Ok(String::new()) };
    let url = format!("https://github.com/{}", rwgpuengine_core::REPOSITORY);
    if !source.starts_with(&format!("git+{url}?tag=v{version}#")) {
        return Err("use the engine's public release tag or a local checkout as in rwgpu new --code".into());
    }
    Ok(format!("[patch.\"{url}\"]\nrwgpuengine = {{ path = {} }}", quote(&engine.join("crates/rwgpuengine"))?))
}

fn manifest(name: &str, game: &Path, engine: &Path, patch: &str, bindgen: &str) -> Result<String> {
    Ok(format!(
        r#"[workspace]
resolver = "3"
[package]
name = "{PLAYER}"
version = "0.0.0"
edition = "2024"
publish = false
[dependencies]
game = {{ package = {}, path = {} }}
rwgpuengine_player = {{ path = {} }}
[target.'cfg(target_arch = "wasm32")'.dependencies]
wasm-bindgen = "={bindgen}"
[profile.release]
strip = true
[profile.web]
inherits = "release"
strip = false
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
[profile.web.package.rwgpuengine_render]
opt-level = 3
[profile.web.package.rwgpuengine_core]
opt-level = 3
{patch}
"#,
        Json::from(name).to_compact(),
        quote(game)?,
        quote(&engine.join("players/rwgpuengine_player"))?
    ))
}

/// A directory created by this invocation. Never adopt or remove an
/// existing directory, even if its name matches a previous failed build.
struct Scratch(PathBuf);
impl Scratch {
    fn new(parent: &Path) -> Result<Self> {
        let p = parent.join(format!(".rwgpu-build-{}", std::process::id()));
        fs::create_dir(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(Self(p))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn destination(out: &Path) -> Result<()> {
    match fs::symlink_metadata(out) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io(e)),
        Ok(_) => Err(format!("{} already exists, choose a new --out folder", out.display())),
    }
}

/// The wrapper sees the game as a library and uses its public game()
/// factory. Nothing here adds windowing or wgpu to a game manifest.
pub fn package(game: &Path, out: &Path) -> Result {
    destination(out)?;
    let game = game.canonicalize().map_err(io)?;
    if !game.join("Cargo.toml").is_file() || !game.join("rwgpu.toml").is_file() || !game.join("src/lib.rs").is_file() {
        return Err("expected a Rust game directory created with rwgpu new --code".into());
    }
    let vfs = Vfs::from_dir(&game).map_err(io)?;
    let report = check_project(&vfs);
    if !report.ok() {
        return Err(report.diagnostics.iter().map(|d| d.render_human()).collect::<Vec<_>>().join("\n"));
    }
    let meta = metadata(&game)?;
    let root =
        meta.pointer("resolve/root").and_then(Json::as_str).ok_or("expected a game package at the project root")?;
    let pkg = meta
        .get("packages")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .find(|p| p.get("id").and_then(Json::as_str) == Some(root))
        .ok_or("missing game package")?;
    let name = field(pkg, "name")?;
    if Path::new(field(pkg, "manifest_path")?).canonicalize().map_err(io)? != game.join("Cargo.toml") {
        return Err("expected a game package at the project root".into());
    }
    let engine_pkg = one(&meta, "rwgpuengine")?;
    let engine = Path::new(field(engine_pkg, "manifest_path")?).ancestors().nth(3).ok_or("missing engine root")?;
    let version = field(engine_pkg, "version")?;
    let patch = game_patch(engine, engine_pkg.get("source").and_then(Json::as_str), version)?;
    let bindgen = web::bindgen_version_in(engine)?;
    let target = game.join("target/rwgpu-players");
    fs::create_dir_all(&target).map_err(io)?;
    let work = Scratch::new(&target)?;
    let src = work.0.join("src");
    fs::create_dir(&src).map_err(io)?;
    fs::write(src.join("lib.rs"), BROWSER).map_err(io)?;
    fs::write(src.join("main.rs"), NATIVE).map_err(io)?;
    fs::write(work.0.join("Cargo.toml"), manifest(name, &game, engine, &patch, &bindgen)?).map_err(io)?;
    // Start from the game's resolution, then let Cargo add the player.
    fs::copy(Path::new(field(&meta, "workspace_root")?).join("Cargo.lock"), work.0.join("Cargo.lock")).map_err(io)?;
    let combined = metadata(&work.0)?;
    for krate in ["rwgpuengine", "rwgpuengine_runtime", "rwgpuengine_sim"] {
        if field(one(&meta, krate)?, "manifest_path")? != field(one(&combined, krate)?, "manifest_path")? {
            return Err(format!("game and player resolve different sources for {krate}"));
        }
    }
    let mut machine = dist::Machine::here(engine)?;
    machine.homes.push(text(&game)?.to_string());
    let dir = text(&target)?;
    dist::cargo_release(&machine, &work.0, &["build", "--release", "--locked", "--bin", PLAYER, "--target-dir", dir])?;
    let start = Instant::now();
    dist::cargo_release(
        &machine,
        &work.0,
        &[
            "rustc",
            "--profile",
            "web",
            "--locked",
            "--lib",
            "--target",
            "wasm32-unknown-unknown",
            "--crate-type",
            "cdylib",
            "--target-dir",
            dir,
        ],
    )?;
    let wasm = target.join(format!("wasm32-unknown-unknown/web/{PLAYER}.wasm"));
    let web_player = work.0.join("player");
    web::assemble(&machine, engine, &wasm, &work.0.join("glue"), &web_player, start.elapsed().as_secs_f64())?;

    let parent = out.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(io)?;
    let stage = Scratch::new(parent)?;
    let package = stage.0.join("dist");
    let native = package.join("native");
    let web_dir = package.join("web");
    fs::create_dir_all(&native).map_err(io)?;
    fs::create_dir(&web_dir).map_err(io)?;
    let binary = native.join(format!("play{}", std::env::consts::EXE_SUFFIX));
    fs::copy(target.join(format!("release/{PLAYER}{}", std::env::consts::EXE_SUFFIX)), &binary).map_err(io)?;
    let mut artifacts = vec![binary];
    let mut data = files::game(&vfs);
    data.project_json.set("version", version);
    for path in data.vfs.paths() {
        let to = native.join("game").join(path);
        fs::create_dir_all(to.parent().unwrap()).map_err(io)?;
        fs::write(&to, data.vfs.get(path).unwrap()).map_err(io)?;
        artifacts.push(to);
    }
    let player = files::Player { kind: files::Kind::Webgpu, place: web_player, missed: Vec::new() };
    let exports = rwgpuengine_cli::export::folder_files(&player, &data).map_err(io)?;
    for file in exports {
        let to = web_dir.join(file.name);
        fs::write(&to, file.bytes).map_err(io)?;
        artifacts.push(to);
    }
    dist::check_artifacts(&machine, &package, &artifacts)?;
    destination(out)?;
    fs::rename(&package, out).map_err(io)?;
    eprintln!(
        "Packaged {name} with engine {version}. Run {}/native/play{} or serve {}/web",
        out.display(),
        std::env::consts::EXE_SUFFIX,
        out.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // This builds wgpu and opens a headless browser. Keep the CPU gate
    // independent of a graphics adapter.
    #[test]
    #[ignore = "needs the native GPU stack, Chrome, Node and wasm-bindgen"]
    fn external_players_share_a_starters_state() {
        let dir = Scratch::new(&std::env::temp_dir()).unwrap();
        let game = dir.0.join("external city");
        let out = dir.0.join("distribution");
        let args = [
            "new",
            game.to_str().unwrap(),
            "--name",
            "local-town",
            "--code",
            "--template",
            "city-builder",
            "--engine",
            crate::root().to_str().unwrap(),
        ]
        .map(String::from);
        let request = rwgpuengine_cli::args::parse(&args).unwrap();
        let made = rwgpuengine_cli::commands::new(&request);
        assert!(made.ok, "{:?}", made.diagnostics);
        let original = fs::read(game.join("Cargo.toml")).unwrap();
        package(&game, &out).unwrap();
        assert_eq!(fs::read(game.join("Cargo.toml")).unwrap(), original);
        assert!(!out.join("native/game/Cargo.toml").exists());
        assert!(destination(&out).is_err());
        let native = out.join(format!("native/play{}", std::env::consts::EXE_SUFFIX));
        let site = out.join("web");
        let result = Command::new(native)
            .current_dir(&dir.0)
            .args(["--headless", "--input", "tests/smoke.toml", "--json"])
            .output()
            .unwrap();
        let decode = |out: std::process::Output| {
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            Json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap()
        };
        let state = decode(result);
        assert_eq!(state.get("frame").and_then(Json::as_i64), Some(60));
        let hash = field(&state, "state_hash").unwrap();
        let browser = Command::new("node")
            .arg(crate::root().join("players/rwgpuengine_player/web/check.mjs"))
            .arg("--player")
            .arg(&site)
            .arg("--export")
            .arg(&site)
            .args(["--base", "/sample/", "--out"])
            .arg(dir.0.join("browser"))
            .arg(&game)
            .output()
            .unwrap();
        let report = decode(browser);
        for path in ["cpu", "webgpu"] {
            let row = report.pointer(&format!("paths/{path}/playtests/0")).unwrap();
            assert_eq!(field(row, "state").unwrap(), hash);
            assert_eq!(field(row, "path").unwrap(), path);
        }
    }

    #[test]
    fn match_the_games_resolved_source_and_quote_its_paths() {
        let engine = Path::new("engine copy");
        let source = "git+https://github.com/engrmnaveed/rwgpuengine?tag=v0.3.0#9dd9110";
        assert!(game_patch(engine, None, "0.3.0").unwrap().is_empty());
        assert!(game_patch(engine, Some(source), "0.2.0").is_err());
        assert!(game_patch(engine, Some("registry+other"), "0.3.0").is_err());
        let patch = game_patch(engine, Some(source), "0.3.0").unwrap();
        let body = manifest("a-game", Path::new("a game"), engine, &patch, "0.2.130").unwrap();
        assert!(body.contains("package = \"a-game\", path = \"a game\""));
        assert!(body.contains("[patch.\"https://github.com/engrmnaveed/rwgpuengine\"]"));
        assert!(body.contains("wasm-bindgen = \"=0.2.130\""));
        assert!(body.contains(&quote(&engine.join("players/rwgpuengine_player")).unwrap()));
        assert!(body.contains(&quote(&engine.join("crates/rwgpuengine")).unwrap()));
    }

    #[test]
    fn refuse_ambiguous_metadata_and_existing_output() {
        let meta = Json::parse(r#"{"packages":[{"name":"sim"},{"name":"sim"},{"name":"game"}]}"#).unwrap();
        assert!(one(&meta, "sim").is_err());
        assert!(one(&meta, "missing").is_err());
        assert!(one(&meta, "game").is_ok());
        let parent = std::env::temp_dir();
        let original = Scratch::new(&parent).unwrap();
        let file = original.0.join("unrelated");
        fs::write(&file, "keep").unwrap();
        assert!(Scratch::new(&parent).is_err());
        assert!(package(Path::new("."), &original.0).unwrap_err().contains("already exists"));
        assert!(destination(&file).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "keep");
    }
}
