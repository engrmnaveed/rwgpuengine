//! The loader's oracle (ADR 0028): what the loader says about a corpus of
//! projects, pinned.
//!
//! Agents work from the diagnostics: code, severity, file, position, width,
//! message, hint, notes and the source line, in order. This module records
//! all of it for every case of the corpus, and a hash of what each file that
//! loads decodes to (its definitions, every field). [`PINS`] holds a hash of
//! each record. They were recorded from the loader as it was before it
//! became a pipeline and before it was made linear. A change to the loader
//! must keep every one; a pin is not updated to make a test pass. A pin that
//! cannot be kept is a finding for the owner.
//!
//! Each case is recorded the ways the engine calls the loader:
//! - `check_project` (`rwgpu check`, `rwgpu export web`): sorted and
//!   deduplicated, with the lists of scenes, prefabs and playtests;
//! - `load_project`;
//! - one `SceneLoader` per scene, as a session loads one (`rwgpu run`, `shot`,
//!   `inspect`, the players): in the order the loader writes them;
//! - `load_playtest` per playtest.
//!
//! The corpus: the example games, every input of the loader tests in
//! `tests.rs`, inputs made to reach every place the loader reports a problem
//! (alone, several in one file, and spread over the files of one project),
//! and generated worlds of a thousand entities. The cases under `limits/`
//! are sizes over the limits of `rwgpuengine_core::limits` (E0209); they are
//! new with the limits, and the only cases whose records the limits changed.
//!
//! `cargo test -p rwgpuengine_data corpus::print -- --ignored --nocapture`
//! prints the lines of [`PINS`]. With `CORPUS_OUT=<file>` it also writes every
//! record to that file, so that two versions of the loader can be diffed.
//!
//! This file records the cases and holds the tests; the cases are in
//! `base.rs` (the base project), `files.rs` (a problem of every kind),
//! `inputs.rs` (the loader tests' inputs), `generated.rs`, `shapes.rs`,
//! `place.rs`, `free.rs`, `bodies.rs` and `limits.rs`, and the pins in `pins.rs`.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use rwgpuengine_core::diag::Diagnostic;
use rwgpuengine_core::hash::{Hasher64, hex};

use crate::load::{SceneLoader, Vfs, check_project, load_playtest, load_project};
use crate::tests as t;

mod base;
mod bodies;
#[cfg(feature = "city")]
mod city;
mod district;
mod expect;
mod files;
mod free;
mod generated;
mod inputs;
mod limits;
mod look;
mod models;
mod pins;
mod place;
mod shapes;
mod sound;
mod traffic;

use base::*;
use bodies::*;
#[cfg(feature = "city")]
use city::*;
use district::*;
use expect::*;
use files::*;
use free::*;
use generated::*;
use inputs::*;
use limits::*;
use look::*;
use models::*;
use pins::*;
use place::*;
use shapes::*;
use sound::*;
use traffic::*;

/// One file set of the corpus.
pub(crate) struct Case {
    pub name: String,
    pub vfs: Vfs,
    /// Playtests loaded by path that are not under `tests/` (or do not exist).
    pub extra_playtests: Vec<String>,
}

fn case(name: impl Into<String>, vfs: Vfs) -> Case {
    Case { name: name.into(), vfs, extra_playtests: Vec::new() }
}

// ---------------------------------------------------------------------------
// Records

fn diag_line(out: &mut String, d: &Diagnostic) {
    let place = match (&d.file, d.line, d.column) {
        (Some(f), Some(l), Some(c)) => format!("{f}:{l}:{c}+{}", d.width),
        (Some(f), _, _) => f.clone(),
        _ => "-".to_string(),
    };
    let _ = write!(out, "  {} {} {place} {:?}", d.code, d.severity.as_str(), d.message);
    if let Some(h) = &d.hint {
        let _ = write!(out, " hint={h:?}");
    }
    for n in &d.notes {
        let _ = write!(out, " note={n:?}");
    }
    if let Some(s) = &d.source_line {
        let _ = write!(out, " src={s:?}");
    }
    out.push('\n');
}

fn diag_lines(out: &mut String, diags: &[Diagnostic]) {
    for d in diags {
        diag_line(out, d);
    }
}

/// A hash of everything a definition holds, or `-` when nothing loaded.
fn defs_hash<T: std::fmt::Debug>(def: Option<&T>) -> String {
    def.map_or_else(|| "-".to_string(), |d| hex(Hasher64::new().str(&format!("{d:?}")).finish()))
}

/// Everything the loader says about `case`, as text.
pub(crate) fn record(case: &Case) -> String {
    let vfs = &case.vfs;
    let mut out = String::new();
    let report = check_project(vfs);
    let _ = writeln!(
        out,
        "check ok={} project={} scenes={:?} prefabs={:?} playtests={:?}",
        report.ok(),
        report.project.as_ref().map_or("-", |p| p.name.as_str()),
        report.scenes,
        report.prefabs,
        report.playtests
    );
    diag_lines(&mut out, &report.diagnostics);

    let (project, diags) = load_project(vfs);
    let _ = writeln!(out, "project {}", defs_hash(project.as_ref()));
    diag_lines(&mut out, &diags);

    // Every scene a session could be asked to load: scenes/, the main scene
    // and the scene of every playtest.
    let mut playtests: Vec<String> = vfs.paths_under("tests", ".toml").map(str::to_string).collect();
    playtests.extend(case.extra_playtests.iter().cloned());
    let mut scenes: BTreeSet<String> = vfs.paths_under("scenes", ".toml").map(str::to_string).collect();
    if let Some(p) = &project {
        scenes.insert(p.main_scene.clone());
    }
    let mut tests = Vec::new();
    for path in &playtests {
        let (def, diags) = load_playtest(vfs, path);
        if let Some(scene) = def.as_ref().and_then(|d| d.scene.clone()) {
            scenes.insert(scene);
        }
        tests.push((path, def, diags));
    }
    for path in scenes.iter().filter(|p| vfs.contains(p)) {
        let mut loader = SceneLoader::new(vfs);
        let scene = loader.load_scene(path);
        let _ = writeln!(out, "scene {path} {}", defs_hash(scene.as_ref()));
        diag_lines(&mut out, &loader.diags);
    }
    for (path, def, diags) in &tests {
        let _ = writeln!(out, "playtest {path} {}", defs_hash(def.as_ref()));
        diag_lines(&mut out, diags);
    }
    out
}

fn record_hash(record: &str) -> String {
    hex(Hasher64::new().str(record).finish())
}

// ---------------------------------------------------------------------------
// The corpus

fn examples() -> Vec<Case> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    [
        "coin_vault",
        "iso_garden",
        "tiny_town",
        "river_town",
        "tiny_town_stroll",
        "model_catalog",
        "car_yard",
        "street",
        "district",
        "lantern_quarter",
    ]
    .iter()
    .map(|name| {
        let vfs = Vfs::from_dir(&root.join(name)).unwrap_or_else(|e| panic!("examples/{name}: {e}"));
        case(format!("examples/{name}"), vfs)
    })
    .collect()
}

/// Every case, in a fixed order.
pub(crate) fn cases() -> Vec<Case> {
    let mut v = examples();
    v.push(case("base", with(&[])));
    v.extend(engine_cases());
    for (name, text) in PROJECT_FILES {
        v.push(case(format!("project/{name}"), with(&[("rwgpu.toml", text)])));
    }
    let groups: [(&str, &[(&str, &str)]); 3] =
        [("entity", ENTITY_SNIPS), ("placement", PLACEMENT_SNIPS), ("connect", CONNECT_SNIPS)];
    for (group, snips) in groups {
        for (name, text) in snips {
            v.push(case(format!("{group}/{name}"), scene_with(text)));
        }
        // Several at a time: every snippet of the group in one scene.
        let all: Vec<&str> = snips.iter().map(|(_, t)| *t).collect();
        v.push(case(format!("{group}/all"), scene_with(&all.join("\n"))));
    }
    for (name, cond) in WHEN_SNIPS {
        v.push(case(format!("when/{name}"), scene_with(&when_connect(cond))));
    }
    let twins = "[[entity]]\nname = \"twin\"\n\n[[entity]]\nname = \"twin\"\n";
    let on_twin = when_connect("{ entity = \"twin\", enabled = true }");
    v.push(case("when/duplicate-name-entity", scene_with(&format!("{twins}\n{on_twin}"))));
    let all_when: Vec<&str> = WHEN_SNIPS.iter().map(|(_, c)| *c).collect();
    v.push(case("when/all", scene_with(&when_connect(&all_when.join(", ")))));
    for (name, scene) in GROUND_SCENES {
        v.push(case(format!("ground/{name}"), bare_scene(scene)));
    }
    // Several at a time, in files of their own.
    let mut grounds = bare(&[("rwgpu.toml", PROJECT)]);
    for (i, (_, scene)) in GROUND_SCENES.iter().enumerate() {
        grounds.insert(format!("scenes/g{i:02}.toml"), *scene);
    }
    v.push(case("ground/all", grounds));
    for (name, text) in PLAYTESTS {
        v.push(case(format!("playtest/{name}"), with(&[("tests/t.toml", text)])));
    }
    let mut tests = with(&[]);
    for (i, (_, text)) in PLAYTESTS.iter().enumerate() {
        tests.insert(format!("tests/t{i:02}.toml"), *text);
    }
    v.push(case("playtest/all", tests));
    v.extend(file_cases());
    v.extend(shape_cases());
    v.extend(turn_cases());
    v.extend(model_cases());
    v.extend(place_cases());
    v.extend(free_cases());
    v.extend(look_cases());
    v.extend(body_cases());
    v.extend(district_cases());
    v.extend(traffic_cases());
    v.extend(sound_cases());
    v.extend(expect_cases());
    #[cfg(feature = "city")]
    v.extend(city_cases());
    v.push(case("everything", everything()));
    v.extend(test_inputs());
    v.extend(generated());
    v.extend(hint_cases());
    v.extend(limit_cases());
    v
}

/// Every code the loader can report.
const LOADER_CODES: &[&str] = &[
    "E0001", "E0002", "E0101", "E0102", "E0103", "E0104", "E0105", "E0201", "E0202", "E0203", "E0204", "E0205",
    "E0206", "E0207", "E0208", "E0209", "E0213", "W0201", "W0202", "W0203", "W0204", "W0205", "W0206", "W0207",
    "W0208", "W0209", "W0210", "W0211",
];

/// A case's record, and the codes of its check and of each playtest loaded
/// by path.
struct Recorded {
    name: String,
    record: String,
    codes: Vec<Vec<&'static str>>,
}

/// Every case recorded once, on several threads (some cases are as large as
/// the limits). Each record depends on its case alone.
fn recorded() -> &'static [Recorded] {
    static RECORDED: std::sync::OnceLock<Vec<Recorded>> = std::sync::OnceLock::new();
    RECORDED.get_or_init(|| {
        let cases = cases();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        let mut out: Vec<Option<Recorded>> = (0..cases.len()).map(|_| None).collect();
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|t| {
                    let cases = &cases;
                    scope.spawn(move || {
                        (t..cases.len()).step_by(threads).map(|i| (i, record_one(&cases[i]))).collect::<Vec<_>>()
                    })
                })
                .collect();
            for w in workers {
                for (i, r) in w.join().expect("a case panicked") {
                    out[i] = Some(r);
                }
            }
        });
        out.into_iter().map(|r| r.expect("every case is recorded")).collect()
    })
}

fn record_one(c: &Case) -> Recorded {
    let mut codes = vec![check_project(&c.vfs).diagnostics.iter().map(|d| d.code).collect()];
    for p in &c.extra_playtests {
        codes.push(load_playtest(&c.vfs, p).1.iter().map(|d| d.code).collect());
    }
    Recorded { name: c.name.clone(), record: record(c), codes }
}

#[test]
fn every_pin_holds() {
    let all = recorded();
    let names: BTreeSet<&str> = all.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names.len(), all.len(), "two cases have the same name");
    let pinned: BTreeSet<&str> = PINS.iter().map(|(n, _)| *n).collect();
    assert_eq!(pinned.len(), PINS.len(), "a case is pinned twice");
    let mut wrong = Vec::new();
    for c in all {
        let got = record_hash(&c.record);
        match PINS.iter().find(|(n, _)| *n == c.name) {
            Some((_, want)) if *want == got => {}
            Some((_, want)) => wrong.push(format!("{}: pinned {want}, got {got}\n{}", c.name, c.record)),
            None => wrong.push(format!("{}: no pin (got {got})", c.name)),
        }
    }
    for name in &pinned {
        assert!(names.contains(name), "pin `{name}` names no case");
    }
    assert!(wrong.is_empty(), "{} of {} cases differ:\n{}", wrong.len(), all.len(), wrong.join("\n"));
}

#[test]
fn every_code_the_loader_reports_is_reached_alone_and_with_others() {
    let mut alone = BTreeSet::new();
    let mut with_others = BTreeSet::new();
    for c in recorded() {
        for codes in &c.codes {
            let distinct: BTreeSet<&str> = codes.iter().copied().collect();
            if distinct.len() == 1 {
                alone.extend(distinct.iter().copied());
            } else {
                with_others.extend(distinct.iter().copied());
            }
        }
    }
    for code in LOADER_CODES {
        assert!(alone.contains(code), "no case reports {code} alone");
        // `load_playtest` stops at a file that is not there: E0001 is alone.
        assert!(*code == "E0001" || with_others.contains(code), "no case reports {code} with other codes");
    }
    // Spread over the files of one project.
    let d = check_project(&everything()).diagnostics;
    let files: BTreeSet<&str> = d.iter().filter_map(|d| d.file.as_deref()).collect();
    let codes: BTreeSet<&str> = d.iter().map(|d| d.code).collect();
    assert!(files.len() >= 12 && codes.len() >= 18, "{} files, codes {codes:?}", files.len());
}

#[test]
fn the_base_project_checks_clean() {
    let r = check_project(&with(&[]));
    assert!(r.diagnostics.is_empty(), "{:#?}", r.diagnostics);
}

/// Prints the lines of [`PINS`]; with `CORPUS_OUT`, writes every record too.
#[test]
#[ignore]
fn print() {
    let mut all = String::new();
    for c in recorded() {
        println!("    ({:?}, {:?}),", c.name, record_hash(&c.record));
        let _ = writeln!(all, "== {}\n{}", c.name, c.record);
    }
    if let Some(path) = std::env::var_os("CORPUS_OUT") {
        std::fs::write(&path, all).expect("CORPUS_OUT is writable");
    }
}
