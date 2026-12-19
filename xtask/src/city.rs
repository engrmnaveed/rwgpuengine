//! Cross-target city checks before there is a city-builder template (ADRs 0047–0048).
//! Build only the fixture with `city`; neither shipped web module needs it.

use rwgpuengine_cli::{project::Located, targets};
use rwgpuengine_core::diag::Diagnostic;
use rwgpuengine_runtime::run_playtest;

use crate::{Result, dist, root, step};

#[path = "../../crates/rwgpuengine_runtime/src/tests/city.rs"]
mod fixture;

pub fn wasm_check() -> Result {
    step("city routes and a road edit under traffic: native equals wasm32");
    let root = root();
    let machine = dist::Machine::here(&root)?;
    dist::cargo_release(
        &machine,
        &root,
        &[
            "build",
            "-p",
            "rwgpuengine",
            "--example",
            "city_check",
            "--features",
            "city",
            "--target",
            "wasm32-unknown-unknown",
            "--profile",
            "web",
        ],
    )?;
    let wasm = root.join("target/wasm32-unknown-unknown/web/examples/city_check.wasm");
    dist::check_artifacts(&machine, &root, std::slice::from_ref(&wasm))?;

    let loc = Located { root: root.join("target/city-check"), vfs: fixture::project(), file: None };
    let mut native = Vec::new();
    for path in ["tests/routes.toml", "tests/bridge_removed.toml", "tests/edit_under_traffic.toml"] {
        let run = run_playtest(&loc.vfs, path, fixture::game()).map_err(report)?;
        if !run.failures.is_empty() {
            return Err(report(run.failures));
        }
        native.push((path.to_owned(), run.state_hash));
    }
    let (diags, _) = targets::compare_module(&loc, &native, &wasm);
    if !diags.is_empty() {
        return Err(report(diags));
    }
    for (path, state) in native {
        eprintln!("city: {path} native and wasm32 match ({state})");
    }
    Ok(())
}

fn report(diags: Vec<Diagnostic>) -> String {
    diags.iter().map(Diagnostic::render_human).collect::<Vec<_>>().join("\n")
}
