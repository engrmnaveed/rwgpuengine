//! Rule coverage counts native dispatches, independent of the event log,
//! shot comparisons and the second run of a coded game under wasm32.

use std::collections::BTreeMap;

use rwgpuengine_core::diag::{Diagnostic, SourceFile};
use rwgpuengine_core::json::Json;
use rwgpuengine_data::{ConnectFrom, SceneLoader, Vfs, load_playtest, load_project, node};
use rwgpuengine_runtime::{ConnectionCoverage, Game, PlaytestRun, run_playtest_with_coverage};

use crate::out::Outcome;

#[derive(Default)]
struct Scene {
    runs: usize,
    counts: Vec<ConnectionCoverage>,
}

/// A scene's path and the connection's position in it are the identity.
/// Two connections can have the same sender, signal and even source line.
pub(crate) struct Suite {
    selected: bool,
    main: Option<String>,
    scenes: BTreeMap<String, Scene>,
    failed_loads: usize,
}

impl Suite {
    pub fn new(vfs: &Vfs, selected: bool) -> Self {
        let main = load_project(vfs).0.map(|p| p.main_scene);
        let mut scenes = BTreeMap::new();
        if !selected {
            for path in vfs.paths_under("scenes", ".toml").chain(main.as_deref()) {
                scenes.insert(path.to_owned(), Scene::default());
            }
        }
        Self { selected, main, scenes, failed_loads: 0 }
    }

    pub fn run(&mut self, vfs: &Vfs, path: &str, game: Game) -> Result<PlaytestRun, Vec<Diagnostic>> {
        let (run, counts) = match run_playtest_with_coverage(vfs, path, game) {
            Ok(played) => played,
            Err(diags) => {
                self.failed_loads += 1;
                // A valid test can name an invalid or unavailable scene. Never
                // attribute a malformed test to the default scene by guessing.
                if let Some(test) = load_playtest(vfs, path).0
                    && let Some(scene) = test.scene.or_else(|| self.main.clone())
                {
                    self.scenes.entry(scene).or_default();
                }
                return Err(diags);
            }
        };
        let scene = self.scenes.entry(run.scene.clone()).or_default();
        if scene.runs == 0 {
            scene.counts = counts;
        } else {
            debug_assert_eq!(scene.counts.len(), counts.len());
            for (total, n) in scene.counts.iter_mut().zip(counts) {
                total.evaluated = total.evaluated.saturating_add(n.evaluated);
                total.fired = total.fired.saturating_add(n.fired);
                total.skipped = total.skipped.saturating_add(n.skipped);
            }
        }
        scene.runs += 1;
        Ok(run)
    }

    pub fn report(self, vfs: &Vfs, out: &mut Outcome) {
        let scope = if self.selected { "selected" } else { "project" };
        let label =
            if self.selected { "selected playtests only" } else { "project, including scenes without playtests" };
        out.line(format!("\nRule coverage ({label})"));
        let mut loader = SceneLoader::new(vfs);
        let mut scenes = Vec::new();
        let mut rules = Vec::new();
        let mut fired = 0;
        let mut skipped_only = 0;
        let mut interrupted = 0;
        for (file, scene) in self.scenes {
            let mut summary = Json::object().with("file", file.as_str()).with("playtests", scene.runs);
            let Some(definitions) = definitions(vfs, &mut loader, &file, &scene) else {
                out.line(format!("  {file} unavailable (excluded from totals, run `rwgpu check`)"));
                scenes.push(summary.with("available", false));
                continue;
            };
            summary.set("available", true);
            summary.set("total", definitions.len());
            scenes.push(summary);
            if scene.runs == 0 {
                out.line(format!("  {file} has no loaded playtests"));
            }
            for (i, rule) in definitions.into_iter().enumerate() {
                let n = scene.counts.get(i).copied().unwrap_or_default();
                let (status, note) = if n.fired > 0 {
                    fired += 1;
                    ("fired", "")
                } else if n.evaluated > n.skipped {
                    // The action limit can stop a step after the conditions
                    // pass and before the first action is attempted.
                    interrupted += 1;
                    ("interrupted", "  (step interrupted)")
                } else if n.skipped > 0 {
                    skipped_only += 1;
                    ("skipped_only", "  (when never passed)")
                } else {
                    ("unexercised", "  (never reached)")
                };
                let (kind, sender) = match rule.from {
                    ConnectFrom::Entity(name) => ("entity", name),
                    ConnectFrom::Prefab(name) => ("prefab", name),
                    ConnectFrom::Ground => ("ground", "ground".to_owned()),
                };
                let source = if kind == "prefab" { "from_prefab" } else { "from" };
                out.line(format!(
                    "  {file}:{}  #{}  {source}={sender:?} signal={:?}  fired {}  skipped {}{note}",
                    rule.line,
                    i + 1,
                    rule.signal,
                    n.fired,
                    n.skipped
                ));
                rules.push(
                    Json::object()
                        .with("file", file.as_str())
                        .with("line", rule.line)
                        .with("index", i + 1)
                        .with("sender_kind", kind)
                        .with("sender", sender)
                        .with("signal", rule.signal)
                        .with("evaluated", n.evaluated)
                        .with("fired", n.fired)
                        .with("skipped", n.skipped)
                        .with("status", status),
                );
            }
        }
        let total = rules.len();
        let unexercised = total - fired - skipped_only - interrupted;
        out.line(format!(
            "  {fired} of {total} rules fired, {skipped_only} skipped every time, {unexercised} never reached"
        ));
        if interrupted > 0 {
            out.line(format!("  {interrupted} rule(s) interrupted before the first action"));
        }
        if self.failed_loads != 0 {
            out.line(format!("  {} playtest(s) could not load and supplied no counts", self.failed_loads));
        }
        out.data.set(
            "coverage",
            Json::object()
                .with("scope", scope)
                .with("failed_loads", self.failed_loads)
                .with("total", total)
                .with("fired", fired)
                .with("skipped_only", skipped_only)
                .with("unexercised", unexercised)
                .with("interrupted", interrupted)
                .with("scenes", scenes)
                .with("rules", rules),
        );
    }
}

struct Rule {
    line: usize,
    from: ConnectFrom,
    signal: String,
}

// Resolve each scene once for reporting, dropping its entities before reading
// source spans. The loader checks file limits even for scenes without tests.
fn definitions(vfs: &Vfs, loader: &mut SceneLoader<'_>, file: &str, scene: &Scene) -> Option<Vec<Rule>> {
    if scene.runs != 0 && scene.counts.is_empty() {
        return Some(Vec::new());
    }
    let defs = loader.load_scene(file).map(|s| s.connections);
    loader.diags.clear();
    let defs = defs?;
    if scene.runs != 0 && scene.counts.len() != defs.len() {
        return None;
    }
    if defs.is_empty() {
        return Some(Vec::new());
    }
    let src = SourceFile::new(file, vfs.get(file)?);
    let root = node::parse_toml(&src).ok()?;
    let nodes = root.array("connect")?;
    if nodes.len() != defs.len() {
        return None;
    }
    let mut rules = Vec::with_capacity(defs.len());
    let (mut offset, mut line) = (0, 1);
    for (node, def) in nodes.iter().zip(defs) {
        // Advance once even for a large inline array sharing one line.
        line += src.text.as_bytes().get(offset..node.span.start)?.iter().filter(|&&b| b == b'\n').count();
        offset = node.span.start;
        rules.push(Rule { line, from: def.from, signal: def.signal });
    }
    Some(rules)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::{args, commands};

    struct Project(PathBuf);

    impl Project {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("rwgpu-coverage-{name}-{}", std::process::id()));
            fs::create_dir(&root).unwrap();
            for dir in ["scenes", "prefabs", "tests"] {
                fs::create_dir(root.join(dir)).unwrap();
            }
            let p = Self(root);
            // The main scene may live outside scenes/.
            p.write("rwgpu.toml", "[project]\nname=\"test\"\nmain_scene=\"town.toml\"\n");
            p.write(
                "town.toml",
                r##"[[entity]]
name="button"
screen_pos=[10,10]
sprite={shape="rect",color="#000",size=[70,50]}
props={n=0}
# [[connect]] in a comment must not affect the line or index.
[[connect]]
from="button"
signal="tapped"
actions=[{action="add",to="button",prop="n"},{action="add",to="button",prop="n"}]
[[connect]]
from="button"
signal="tapped"
action="add"
to="button"
prop="n"
when=[{entity="button",prop="n",equals=0}]
"##,
            );
            p.write("prefabs/house.toml", "tile={color=\"#777\"}\n");
            p.write(
                "scenes/silent.toml",
                r#"connect = [
 {from="ground",signal="tapped",action="disable",to="one"},
 {from_prefab="house",signal="tapped",action="enable",to="self"}]
[[entity]]
name="one"
prefab="house"
pos=[0,0]
"#,
            );
            p
        }

        fn write(&self, path: &str, text: &str) {
            fs::write(self.0.join(path), text).unwrap();
        }

        fn test(&self, path: &str, flags: &[&str]) -> Outcome {
            let mut argv = vec!["test".to_owned(), self.0.join(path).to_string_lossy().into_owned()];
            argv.extend(flags.iter().map(|s| s.to_string()));
            commands::test(&args::parse(&argv).unwrap(), &Game::data_only)
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const TAP: &str = "[test]\nframes=2\n[[input]]\nframe=0\ntap=[15,15]\n";

    #[test]
    fn merges_native_counts_and_includes_untested_scenes_only_for_a_full_suite() {
        let p = Project::new("scope");
        let empty = p.test("", &["--coverage"]);
        assert!(empty.ok);
        assert_eq!(empty.data.pointer("coverage/unexercised"), Some(&Json::Int(4)));
        assert!(empty.diagnostics.iter().any(|d| d.code == "W0401"));
        p.write("tests/a.toml", TAP);
        p.write("tests/b.toml", &format!("{TAP}[[input]]\nframe=1\ntap=[16,16]\n"));
        let plain = p.test("", &[]);
        let all = p.test("", &["--coverage", "--json"]);
        assert!(all.ok, "{:?}", all.diagnostics);
        assert_eq!(plain.exit, all.exit);
        assert_eq!(plain.data.get("tests"), all.data.get("tests"));
        assert!(plain.data.get("coverage").is_none());
        assert!(!plain.text.contains("Rule coverage"));
        assert!(all.text.contains("town.toml:7  #1"));
        assert!(all.text.contains("when never passed"));
        assert!(all.text.contains("scenes/silent.toml has no loaded playtests"));
        let c = all.data.get("coverage").unwrap();
        assert_eq!(c.get("scope").and_then(Json::as_str), Some("project"));
        assert_eq!(c.get("total"), Some(&Json::Int(4)));
        assert_eq!(c.get("fired"), Some(&Json::Int(1)));
        assert_eq!(c.get("skipped_only"), Some(&Json::Int(1)));
        assert_eq!(c.get("unexercised"), Some(&Json::Int(2)));
        assert_eq!(c.pointer("scenes/0/playtests"), Some(&Json::Int(0)));
        assert_eq!(c.pointer("scenes/1/playtests"), Some(&Json::Int(2)));
        let rows = c.get("rules").unwrap().as_array().unwrap();
        assert_eq!(rows[0].get("sender_kind").and_then(Json::as_str), Some("ground"));
        assert_eq!(rows[1].get("sender_kind").and_then(Json::as_str), Some("prefab"));
        assert_eq!(rows[1].get("sender").and_then(Json::as_str), Some("house"));
        assert_eq!(rows[1].get("line"), Some(&Json::Int(3)));
        assert_eq!(rows[1].get("status").and_then(Json::as_str), Some("unexercised"));
        assert_eq!(rows[2].get("sender_kind").and_then(Json::as_str), Some("entity"));
        assert_eq!(rows[2].get("evaluated"), Some(&Json::Int(3)));
        assert_eq!(rows[2].get("fired"), Some(&Json::Int(3)));
        assert_eq!(rows[3].get("fired"), Some(&Json::Int(0)));
        assert_eq!(rows[3].get("skipped"), Some(&Json::Int(3)));
        for result in
            [p.test("tests/b.toml", &["--coverage"]), p.test("", &["--filter", "b.toml", "--native", "--coverage"])]
        {
            assert!(result.ok);
            assert!(result.text.contains("selected playtests only"));
            assert!(!result.text.contains("scenes/silent.toml"));
            assert_eq!(result.data.pointer("coverage/scope").and_then(Json::as_str), Some("selected"));
            assert_eq!(result.data.pointer("coverage/total"), Some(&Json::Int(2)));
            assert_eq!(result.data.pointer("coverage/rules/0/fired"), Some(&Json::Int(2)));
        }
        let none = p.test("", &["--filter", "nothing", "--coverage"]);
        assert!(none.ok);
        assert_eq!(none.data.pointer("coverage/total"), Some(&Json::Int(0)));
    }

    #[test]
    fn assertion_failures_contribute_and_load_failures_do_not() {
        let p = Project::new("failed");
        p.write("tests/fail.toml", &format!("{TAP}[[expect]]\nentity=\"button\"\nprops={{n=50}}\n"));
        p.write("tests/broken.toml", "[test");
        p.write("tests/missing.toml", "[test]\nscene=\"scenes/missing.toml\"\nframes=1\n");
        let plain = p.test("", &[]);
        let out = p.test("", &["--coverage"]);
        assert!(!out.ok);
        assert_eq!(out.exit, plain.exit);
        assert_eq!(out.data.get("failed"), Some(&Json::Int(3)));
        assert_eq!(out.data.pointer("coverage/failed_loads"), Some(&Json::Int(2)));
        assert_eq!(out.data.pointer("coverage/fired"), Some(&Json::Int(1)));
        assert_eq!(out.data.pointer("coverage/scenes/0/available"), Some(&Json::Bool(false)));
        let broken = p.test("tests/broken.toml", &["--coverage"]);
        assert_eq!(broken.data.pointer("coverage/total"), Some(&Json::Int(0)));
        assert_eq!(broken.data.pointer("coverage/failed_loads"), Some(&Json::Int(1)));
    }

    #[test]
    fn exhausted_action_budget_is_distinct_from_a_failed_condition() {
        let p = Project::new("limit");
        let scene = fs::read_to_string(p.0.join("town.toml")).unwrap();
        let header = scene.split_once("actions=").unwrap().0;
        let actions = "{action='enable',to='button'},".repeat(rwgpuengine_core::limits::ACTIONS_PER_STEP.get());
        p.write(
            "town.toml",
            &format!(
                "{header}actions=[{actions}]\n[[connect]]\nfrom='button'\nsignal='tapped'\naction='disable'\nto='button'\n"
            ),
        );
        p.write("tests/budget.toml", TAP);
        let out = p.test("tests/budget.toml", &["--coverage"]);
        assert!(!out.ok);
        assert!(out.diagnostics.iter().any(|d| d.code == "E0302"));
        assert_eq!(out.data.pointer("coverage/fired"), Some(&Json::Int(1)));
        assert_eq!(out.data.pointer("coverage/interrupted"), Some(&Json::Int(1)));
        assert_eq!(out.data.pointer("coverage/unexercised"), Some(&Json::Int(0)));
        assert_eq!(out.data.pointer("coverage/skipped_only"), Some(&Json::Int(0)));
    }
}
