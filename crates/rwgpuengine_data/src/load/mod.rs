//! Loading and checking projects from an in-memory file set.
//!
//! Everything reads from a [`Vfs`] (project-relative path → text), so the
//! same code runs natively (files read from disk) and in the browser (files
//! shipped as one bundle). Nothing here runs the simulation: `rwgpu check`
//! is pure static analysis.
//!
//! A file goes through stages (ADR 0028):
//!
//! 1. **parse** ([`parse`]): text to nodes, checked against the schema.
//! 2. **resolve** ([`resolve`], [`ground`]): for a scene, the ground and its
//!    terrains, prefabs merged into entities, names, and what each
//!    [[connect]] refers to. What cannot be found is reported here.
//! 3. **check** ([`check`]): each rule on its own, on what was resolved.
//! 4. **build**: the definitions the simulation is made from.
//!
//! A scene's problems are reported in the order of its file, whichever
//! stage found them ([`order`]). The project file and playtests
//! ([`playtest`]) have no references of their own to resolve: they are
//! parsed and decoded with their rules, and `check_project` checks a
//! playtest against its scene.

mod check;
#[cfg(feature = "district")]
mod district;
mod ground;
mod hash_changes;
mod order;
mod parse;
mod playtest;
mod resolve;
mod scene;
mod vfs;

use std::collections::{BTreeMap, BTreeSet};

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::{self, Diagnostic, Span};
use rwgpuengine_core::text::did_you_mean;

use crate::defs::{self, ProjectDef, SceneDef};
use crate::schema;
use parse::{Parsed, parse_checked};
use playtest::load_playtest_lenient;

pub use playtest::load_playtest;
pub use scene::SceneLoader;
pub use vfs::Vfs;

/// The project marker file, like Cargo.toml for cargo.
pub const PROJECT_FILE: &str = "rwgpu.toml";

/// Load `rwgpu.toml`.
pub fn load_project(vfs: &Vfs) -> (Option<ProjectDef>, Vec<Diagnostic>) {
    load_project_for(vfs, rwgpuengine_core::ENGINE_VERSION, hash_changes::VERSIONS)
}

/// Shared by W0205 and checkpoint migration. The legacy two-field form is
/// meaningful only for projects, which can opt out of pinning a patch.
pub(crate) fn compatible(
    (maj, min, patch): (u32, u32, Option<u32>),
    running: &str,
    changed: &[(u32, u32, u32)],
) -> bool {
    let Some((major, minor, Some(current))) = rwgpuengine_core::parse_engine_version(running) else {
        return false;
    };
    (major, minor) == (maj, min)
        && patch.is_none_or(|pin| {
            pin <= current && !changed.iter().any(|&(m, n, p)| (m, n) == (major, minor) && pin < p && p <= current)
        })
}

pub(crate) fn compatible_save(version: &str) -> bool {
    rwgpuengine_core::parse_engine_version(version)
        .is_some_and(|pin| pin.2.is_some() && compatible(pin, rwgpuengine_core::ENGINE_VERSION, hash_changes::VERSIONS))
}

// The comparison interval is (pin, running]. A change in the pinned release
// is already reflected in that project's expected state hashes (ADR 0045).
pub(crate) fn load_project_for(
    vfs: &Vfs,
    running: &str,
    changed: &[(u32, u32, u32)],
) -> (Option<ProjectDef>, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    if !vfs.contains(PROJECT_FILE) {
        diags.push(
            Diagnostic::new(&codes::PROJECT_NOT_FOUND, "no rwgpu.toml in this folder or any parent")
                .hint("run inside a project, pass the project folder, or create one with `rwgpu new <path>`"),
        );
        return (None, diags);
    }
    let Some(Parsed { src, root, ok }) = parse_checked(vfs, PROJECT_FILE, &schema::PROJECT_FILE, &mut diags) else {
        return (None, diags);
    };
    let project = defs::decode_project(&root);
    let span_of =
        |section: &str, key: &str| root.table(section).map_or(Span::default(), |t| t.value_span(key, Span::default()));
    if ok && !vfs.contains(&project.main_scene) {
        diags.push(
            Diagnostic::new(&codes::UNKNOWN_SCENE, format!("main_scene `{}` does not exist", project.main_scene))
                .at(&src, span_of("project", "main_scene"))
                .maybe_hint(did_you_mean(&project.main_scene, vfs.paths_under("scenes", ".toml"))),
        );
    }
    if let Some(engine) = &project.engine {
        match rwgpuengine_core::parse_engine_version(engine) {
            None => {
                diags.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!("invalid `engine` version `{engine}` (expected MAJOR.MINOR.PATCH or MAJOR.MINOR)"),
                    )
                    .at(&src, span_of("project", "engine"))
                    .hint(format!("set `engine = \"{running}\"`")),
                );
            }
            Some(pin) => {
                if !compatible(pin, running, changed) {
                    diags.push(
                        Diagnostic::new(
                            &codes::ENGINE_MISMATCH,
                            format!("project targets rwgpu {engine}, but this is rwgpu {running}"),
                        )
                        .at(&src, span_of("project", "engine"))
                        .hint(format!("set `engine = \"{running}\"` once the project works with this version")),
                    );
                }
            }
        }
    }
    let has_errors = diags.iter().any(Diagnostic::is_error);
    (if ok && !has_errors { Some(project) } else { None }, diags)
}

/// E0105: what only the open-world template has (ADR 0037), in a project of
/// another: a scene's `[look]`, and a `body` (ADR 0038), which only its web
/// module can move. A project of the grid builder draws and plays as it
/// always has, in every program, so says so.
pub fn in_template(vfs: &Vfs, project: &ProjectDef, scene: &SceneDef) -> Vec<Diagnostic> {
    if project.open_world() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let src = rwgpuengine_core::diag::SourceFile::new(scene.path.clone(), vfs.get(&scene.path).unwrap_or_default());
    let fix = "set `template = \"open-world\"` under [project] in rwgpu.toml";
    if let Some(look) = &scene.look
        && project.template != "city-builder"
    {
        out.push(
            Diagnostic::new(
                &codes::INVALID_VALUE,
                format!("scene `{}` has a [look], and this project's template is `{}`", scene.path, project.template),
            )
            .at(&src, look.span)
            .hint(format!("the look is the open-world template's: {fix}, or remove [look]")),
        );
    }
    if let Some(d) = &scene.district {
        out.push(
            Diagnostic::new(
                &codes::INVALID_VALUE,
                format!(
                    "scene `{}` has a [district], and this project's template is `{}`",
                    scene.path, project.template
                ),
            )
            .at(&src, d.span)
            .hint(format!("districts are the open-world template's: {fix}, or remove [district]")),
        );
    }
    if let Some(t) = &scene.traffic {
        out.push(
            Diagnostic::new(
                &codes::INVALID_VALUE,
                format!(
                    "scene `{}` has a [traffic], and this project's template is `{}`",
                    scene.path, project.template
                ),
            )
            .at(&src, t.span)
            .hint(format!("traffic is the open-world template's: {fix}, or remove [traffic]")),
        );
    }
    let bodies: Vec<&defs::EntityDef> = scene.entities.iter().filter(|e| e.body.is_some()).collect();
    if let Some(first) = bodies.first() {
        let who = first.name.clone().or_else(|| first.prefab.clone()).map_or("an entity".into(), |n| format!("`{n}`"));
        let mut d = Diagnostic::new(
            &codes::INVALID_VALUE,
            format!("{who} has a `body`, and this project's template is `{}`", project.template),
        )
        .hint(format!("bodies are the open-world template's, whose web module has the physics: {fix}"));
        if first.origin.file == scene.path {
            d = d.at(&src, first.origin.span);
        }
        if bodies.len() > 1 {
            d = d.note(format!("{} entities of this scene have a body", bodies.len()));
        }
        out.push(d);
    }
    out
}

/// "0.1.0" -> "0.1"
pub fn major_minor(version: &str) -> String {
    version.split('.').take(2).collect::<Vec<_>>().join(".")
}

/// Result of `rwgpu check`.
#[derive(Debug)]
pub struct CheckReport {
    pub project: Option<ProjectDef>,
    pub scenes: Vec<String>,
    pub prefabs: Vec<String>,
    pub playtests: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}

impl CheckReport {
    pub fn ok(&self) -> bool {
        !self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

/// Validate every file of a project without running anything: the project
/// file, every scene, every prefab and every playtest, each playtest
/// against its scene. Sorted by file and position.
pub fn check_project(vfs: &Vfs) -> CheckReport {
    let (project, mut diagnostics) = load_project(vfs);
    let mut loader = SceneLoader::new(vfs);

    let mut scene_paths: BTreeSet<String> = vfs.paths_under("scenes", ".toml").map(str::to_string).collect();
    if let Some(p) = &project
        && vfs.contains(&p.main_scene)
    {
        scene_paths.insert(p.main_scene.clone());
    }
    let mut scenes: BTreeMap<String, Option<SceneDef>> = BTreeMap::new();
    for path in &scene_paths {
        let scene = loader.load_scene(path);
        if let (Some(p), Some(s)) = (&project, &scene) {
            diagnostics.extend(in_template(vfs, p, s));
        }
        scenes.insert(path.clone(), scene);
    }
    let prefabs = loader.prefab_names();
    for name in &prefabs {
        loader.prefab(name);
    }

    let playtests: Vec<String> = vfs.paths_under("tests", ".toml").map(str::to_string).collect();
    let mut named: BTreeMap<String, playtest::Names> = BTreeMap::new();
    for path in &playtests {
        let (def, diags) = load_playtest_lenient(vfs, path);
        diagnostics.extend(diags);
        let (Some(def), Some(project)) = (def, &project) else {
            continue;
        };
        let scene_path = def.scene.clone().unwrap_or_else(|| project.main_scene.clone());
        if !vfs.contains(&scene_path) {
            diagnostics.push(
                Diagnostic::new(&codes::UNKNOWN_SCENE, format!("playtest scene `{scene_path}` does not exist"))
                    .at(&def.src, def.scene_span)
                    .maybe_hint(did_you_mean(&scene_path, vfs.paths_under("scenes", ".toml"))),
            );
            continue;
        }
        if !scenes.contains_key(&scene_path) {
            let scene = loader.load_scene(&scene_path);
            scenes.insert(scene_path.clone(), scene);
        }
        let Some(Some(scene)) = scenes.get(&scene_path) else { continue };
        let names = named.entry(scene_path.clone()).or_insert_with(|| playtest::Names::of(scene));
        playtest::expectations(vfs, &def, scene, names, &scene_path, &mut diagnostics);
    }

    diagnostics.extend(std::mem::take(&mut loader.diags));
    diag::sort(&mut diagnostics);
    diagnostics.dedup();
    CheckReport { project, scenes: scene_paths.into_iter().collect(), prefabs, playtests, diagnostics }
}
