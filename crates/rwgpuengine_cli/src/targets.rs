//! The cross-target check of a project with game code (ADR 0034).
//!
//! The engine's own code is held to the same state on every machine by its
//! gate; a game's code is not the engine's. So `test`, run by a game's own
//! command, plays every playtest twice: natively, and in the game's web
//! module (the CPU web player with the game inside, built for wasm32 from
//! the `Cargo.toml` in the project's folder) under Node. The state hashes
//! must be equal (E0404). When the second run cannot be made (no Node, no
//! wasm32 target, a build that fails) it says so (W0402), as an error in CI.

use std::path::{Path, PathBuf};
use std::process::Command;

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::{Diagnostic, Severity};
use rwgpuengine_core::json::Json;

use crate::project::Located;

/// The script Node runs: every playtest in the module, a hash a line.
const SCRIPT: &str = include_str!("targets.mjs");

/// Compare the native state hashes of `native` (playtest path, hash) with the
/// game's web module's. Returns the diagnostics and a summary for `--json`.
pub fn compare(loc: &Located, native: &[(String, String)]) -> (Vec<Diagnostic>, Json) {
    match build(&loc.root) {
        Ok(module) => compare_module(loc, native, &module),
        Err(why) => (vec![not_compared(why)], summary(0, 0, None)),
    }
}

fn summary(compared: usize, differ: usize, module: Option<u64>) -> Json {
    Json::object()
        .with("compared", compared)
        .with("differ", differ)
        .with("module_bytes", module.map(Json::from).unwrap_or(Json::Null))
}

/// Compare against a module already built by the caller (the city fixture in xtask).
pub fn compare_module(loc: &Located, native: &[(String, String)], module: &Path) -> (Vec<Diagnostic>, Json) {
    let bytes = std::fs::metadata(module).map(|m| m.len()).ok();
    let out = loc.root.join("out").join("targets");
    let bundle = out.join("bundle.txt");
    let script = out.join("targets.mjs");
    let written = std::fs::create_dir_all(&out)
        .and_then(|()| std::fs::write(&bundle, loc.vfs.to_bundle()))
        .and_then(|()| std::fs::write(&script, SCRIPT));
    if let Err(e) = written {
        return (vec![not_compared(format!("{}: {e}", out.display()))], summary(0, 0, bytes));
    }
    let mut node = Command::new("node");
    node.arg(&script).arg(module).arg(&bundle).args(native.iter().map(|(p, _)| p));
    let ran = match node.output() {
        Ok(o) => o,
        Err(e) => {
            return (vec![not_compared(format!("Node could not be run ({e}): install Node"))], summary(0, 0, bytes));
        }
    };
    compare_output(native, ran.status.success(), &ran.stdout, &ran.stderr, bytes)
}

fn compare_output(
    native: &[(String, String)],
    success: bool,
    stdout: &[u8],
    stderr: &[u8],
    bytes: Option<u64>,
) -> (Vec<Diagnostic>, Json) {
    let lines = String::from_utf8_lossy(stdout);
    let mut found: Vec<(String, Result<String, String>)> = Vec::new();
    for line in lines.lines() {
        let Ok(j) = Json::parse(line) else { continue };
        let path = j.get("path").and_then(Json::as_str).unwrap_or_default().to_string();
        match (j.get("state").and_then(Json::as_str), j.get("error").and_then(Json::as_str)) {
            (Some(s), _) => found.push((path, Ok(s.to_string()))),
            (None, Some(e)) => found.push((path, Err(e.to_string()))),
            _ => {}
        }
    }
    if !success || !native.iter().map(|(path, _)| path).eq(found.iter().map(|(path, _)| path)) {
        let why = found.iter().find_map(|(_, r)| r.as_ref().err().cloned()).unwrap_or_else(|| {
            let err = String::from_utf8_lossy(stderr);
            err.lines().last().unwrap_or("missing or unexpected playtest results").to_string()
        });
        return (vec![not_compared(format!("the web module did not run every playtest: {why}"))], summary(0, 0, bytes));
    }
    let mut diags = Vec::new();
    for ((path, here), (_, there)) in native.iter().zip(&found) {
        match there {
            Ok(s) if s == here => {}
            Ok(s) => diags.push(
                Diagnostic::new(
                    &codes::TARGETS_DIFFER,
                    format!("playtest `{path}` ends in state {here} natively and {s} in wasm32"),
                )
                .in_file(path)
                .hint(format!(
                    "find the first frame that differs: `rwgpu run --input {path} --hash-every 1` natively; then \
                     `cargo clippy` on the game's crate names the usual causes"
                )),
            ),
            Err(e) => diags.push(
                Diagnostic::new(&codes::TARGETS_DIFFER, format!("playtest `{path}` did not start in wasm32: {e}"))
                    .in_file(path),
            ),
        }
    }
    let differ = diags.len();
    (diags, summary(native.len(), differ, bytes))
}

/// W0402, an error in CI.
fn not_compared(why: String) -> Diagnostic {
    let d = Diagnostic::new(&codes::TARGETS_NOT_COMPARED, format!("the playtests ran natively only: {why}")).hint(
        "install Node and `rustup target add wasm32-unknown-unknown`, then run the test again; `rwgpu explain \
         W0402`",
    );
    if std::env::var_os("CI").is_some() { d.severity(Severity::Error) } else { d }
}

/// Build the game's web module for wasm32 from the project's `Cargo.toml`, as
/// a release, and return the module's path.
pub(crate) fn build(root: &Path) -> Result<PathBuf, String> {
    let manifest = root.join("Cargo.toml");
    if !manifest.is_file() {
        return Err("the project's folder has no Cargo.toml, so the game's web module cannot be built".into());
    }
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .arg("rustc")
        .arg("--manifest-path")
        .arg(&manifest)
        .args(["--lib", "--release", "--target", "wasm32-unknown-unknown", "--crate-type", "cdylib"])
        .args(["--message-format", "json-render-diagnostics", "--quiet"])
        .output()
        .map_err(|e| format!("cargo could not be run ({e})"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("wasm32-unknown-unknown") && (err.contains("not installed") || err.contains("can't find crate"))
        {
            return Err("the wasm32-unknown-unknown target is not installed".into());
        }
        let last: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).collect();
        let tail = last[last.len().saturating_sub(3)..].join(" / ");
        return Err(format!("the game's web module did not build: {tail}"));
    }
    // The game's own artifact: cargo also reports its dependencies' (the
    // engine's web module is a cdylib of its own).
    let ours = std::fs::canonicalize(&manifest).unwrap_or(manifest);
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        let Ok(j) = Json::parse(line) else { continue };
        let from = j.get("manifest_path").and_then(Json::as_str).map(PathBuf::from);
        if j.get("reason").and_then(Json::as_str) != Some("compiler-artifact")
            || from.and_then(|p| std::fs::canonicalize(p).ok()).as_ref() != Some(&ours)
        {
            continue;
        }
        let files = j.get("filenames").and_then(Json::as_array).unwrap_or_default();
        if let Some(wasm) = files.iter().filter_map(Json::as_str).find(|f| f.ends_with(".wasm")) {
            return Ok(PathBuf::from(wasm));
        }
    }
    Err("cargo built no .wasm file from the project's Cargo.toml".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn city_hash_mismatch_is_a_cross_target_error() {
        let native = [("tests/routes.toml".into(), "0000000000000001".into())];
        let output = br#"{"path":"tests/routes.toml","state":"0000000000000002"}"#;
        let (diags, summary) = compare_output(&native, true, output, b"", None);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "E0404");
        assert!(diags[0].is_error());
        assert_eq!(summary.get("differ").and_then(Json::as_i64), Some(1));
    }

    #[test]
    fn another_playtests_hash_cannot_stand_in_for_a_missing_result() {
        let native = [("tests/routes.toml".into(), "0000000000000001".into())];
        let output = br#"{"path":"tests/other.toml","state":"0000000000000001"}"#;
        let (diags, summary) = compare_output(&native, true, output, b"", None);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "W0402");
        assert_eq!(summary.get("compared").and_then(Json::as_i64), Some(0));
    }
}
