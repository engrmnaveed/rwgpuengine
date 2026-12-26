//! The commands. Each returns an [`Outcome`]; `lib.rs` prints it.

use std::path::{Path, PathBuf};

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::Diagnostic;
use rwgpuengine_core::hash;
use rwgpuengine_core::json::Json;
use rwgpuengine_core::text::did_you_mean;
use rwgpuengine_data::{check_project, schema};
use rwgpuengine_render::image::{self, Image};
use rwgpuengine_runtime::{InspectOptions, PlaceQuery, Session, SessionConfig, run_playtest};
use rwgpuengine_sim::dump;

use crate::GameFactory;
use crate::args::{self, COMMANDS, Parsed};
use crate::docs;
use crate::out::{Outcome, display_path};
use crate::project::{Located, io_err, locate, write_file};
use crate::templates;

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(d) => return Outcome::failed(vec![d]),
        }
    };
}

// ---------------------------------------------------------------------------
// new

pub fn new(p: &Parsed) -> Outcome {
    let Some(target) = p.positional(0) else {
        return Outcome::usage(args::bad_arg(
            "`rwgpu new` needs a folder name".into(),
            Some("rwgpu new my-game".into()),
        ));
    };
    let template = match templates::find(p.value("--template").unwrap_or(templates::DEFAULT)) {
        Ok(t) => t,
        Err(d) => return Outcome::usage(d),
    };
    let dir = PathBuf::from(target);
    if dir.exists() && std::fs::read_dir(&dir).map(|mut d| d.next().is_some()).unwrap_or(true) {
        return Outcome::failed(vec![
            Diagnostic::new(&codes::ALREADY_EXISTS, format!("`{target}` already exists and is not empty"))
                .hint("choose a new folder name"),
        ]);
    }
    let folder = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "game".into());
    let name = p.value("--name").map(str::to_string).unwrap_or(folder).replace('"', "'");
    let mut files = template.files(&name);
    if p.has("--code") {
        files.extend(code_files(&name, p.value("--engine"), template.name));
        if template.name == "city-builder" {
            for &(file, source) in templates::CITY_CODE {
                let target = files.iter_mut().find(|(f, _)| f == file).expect("code replaces a starter file");
                target.1 = source.replace("{{name}}", &name).replace("{{engine}}", rwgpuengine_core::ENGINE_VERSION);
            }
        }
        // The crate's build folder is not the game's.
        if let Some((_, text)) = files.iter_mut().find(|(f, _)| f == ".gitignore") {
            text.push_str("/target/\n");
        }
    } else if p.has("--engine") {
        return Outcome::usage(args::bad_arg(
            "`--engine` is for a project with game code".into(),
            Some("add --code: `rwgpu new PATH --code --engine DIR`".into()),
        ));
    }
    for (rel, text) in &files {
        tri!(write_file(&dir.join(rel), text.as_bytes()));
    }
    // Self-check: a fresh project must be valid.
    let vfs = tri!(rwgpuengine_data::Vfs::from_dir(&dir).map_err(|e| io_err(target, &e)));
    let report = check_project(&vfs);
    let mut o = Outcome::new(report.ok()).with_root(&dir);
    o.diagnostics = report.diagnostics;
    let list: Vec<Json> = files.iter().map(|(f, _)| Json::from(f.as_str())).collect();
    o.data = Json::object().with("name", name.as_str()).with("template", template.name).with("files", list);
    o.line(format!("created {} `{name}` with {} files", display_path(&dir), files.len()));
    for (f, _) in &files {
        o.line(format!("  {f}"));
    }
    if p.has("--code") {
        o.line(format!(
            "\nnext: cd {} && cargo run -- check . && cargo run -- test .   (then read AGENTS.md, \"Game code in Rust\")",
            display_path(&dir)
        ));
    } else {
        o.line(format!("\nnext: cd {} && rwgpu check && rwgpu test   (then read AGENTS.md)", display_path(&dir)));
    }
    o.settle()
}

/// The files of a project's Rust crate for game code (`new --code`), and the
/// starter's `.gitignore` with the crate's build folder in it.
fn code_files(name: &str, engine: Option<&str>, template: &str) -> Vec<(String, String)> {
    let krate = crate::code::crate_name(name);
    vec![
        ("Cargo.toml".into(), crate::code::cargo_toml(&krate, engine, template)),
        ("clippy.toml".into(), crate::code::CLIPPY_TOML.into()),
        ("rust-toolchain.toml".into(), crate::code::RUST_TOOLCHAIN_TOML.into()),
        ("src/lib.rs".into(), crate::code::LIB_RS.into()),
        ("src/main.rs".into(), crate::code::main_rs(&krate)),
    ]
}

// ---------------------------------------------------------------------------
// templates

pub fn templates_cmd() -> Outcome {
    let mut o = Outcome::new(true);
    o.line(format!(
        "templates in rwgpu {} (`rwgpu new PATH --template NAME`; with no --template, {})",
        rwgpuengine_core::ENGINE_VERSION,
        templates::DEFAULT
    ));
    let mut list = Vec::new();
    for t in templates::ALL {
        let def = match t.def() {
            Ok(def) => def,
            Err(diags) => {
                o.diagnostics.extend(diags);
                continue;
            }
        };
        let files: Vec<String> = t.file_names().into_iter().map(String::from).collect();
        let default = t.name == templates::DEFAULT;
        o.line(format!("\n{}  {}{}", t.name, def.kind, if default { "  (the default)" } else { "" }));
        if let Some(about) = &def.about {
            o.line(format!("  {about}"));
        }
        o.line(format!("  parts: {}", def.parts.join(", ")));
        o.line(format!("  reference game: {}", def.reference_game));
        o.line(format!("  budgets: [template.{}] in the engine's budgets.toml", def.budgets));
        o.line(format!("  starter: {}", files.join(", ")));
        let words = |v: &[String]| Json::Arr(v.iter().map(Json::from).collect());
        list.push(
            Json::object()
                .with("name", t.name)
                .with("kind", def.kind.as_str())
                .with("about", def.about.clone())
                .with("parts", words(&def.parts))
                .with("budgets", def.budgets.as_str())
                .with("reference_game", def.reference_game.as_str())
                .with("default", default)
                .with("files", words(&files)),
        );
    }
    o.data = Json::object().with("default", templates::DEFAULT).with("templates", list);
    o.settle()
}

// ---------------------------------------------------------------------------
// check

pub fn check(p: &Parsed, games: &GameFactory) -> Outcome {
    let loc = tri!(locate(p.positional(0)));
    let mut report = check_project(&loc.vfs);
    // A game's own command knows its systems: every scene's must be among them.
    if !games().is_data_only() {
        let found = systems_check(&loc, &report.scenes, games);
        report.diagnostics.extend(found);
    }
    let mut o = Outcome::new(report.ok()).with_root(&loc.root);
    let (errors, warnings) = rwgpuengine_core::diag::count(&report.diagnostics);
    let list = |v: &[String]| Json::Arr(v.iter().map(Json::from).collect());
    o.data = Json::object()
        .with("project", report.project.as_ref().map(|p| p.name.clone()))
        .with("scenes", list(&report.scenes))
        .with("prefabs", list(&report.prefabs))
        .with("playtests", list(&report.playtests));
    let verdict = if report.ok() { "ok" } else { "failed" };
    o.line(format!(
        "check {verdict}: {} scene(s), {} prefab(s), {} playtest(s) — {errors} error(s), {warnings} warning(s)",
        report.scenes.len(),
        report.prefabs.len(),
        report.playtests.len()
    ));
    o.diagnostics = report.diagnostics;
    o.settle()
}

/// What each scene asks of the game's code (E0210, and the prefabs its
/// systems spawn), checked by a game's own command.
fn systems_check(loc: &Located, scenes: &[String], games: &GameFactory) -> Vec<Diagnostic> {
    scenes.iter().flat_map(|path| rwgpuengine_runtime::session::check_game(&loc.vfs, path, games())).collect()
}

// ---------------------------------------------------------------------------
// run / shot / inspect share session loading (and so does the native player,
// players/rwgpuengine_player, which parses `rwgpu play`'s arguments)

/// A session loaded from the command line, and the project it came from.
#[derive(Debug)]
pub struct Loaded {
    pub loc: Located,
    pub session: Session,
}

/// Load the session a command line names: the project found from the first
/// argument, the scene or playtest it points at, `--input` and `--seed`.
pub fn load_session(p: &Parsed, games: &GameFactory) -> Result<Loaded, Outcome> {
    let mut loc = locate(p.positional(0)).map_err(|d| Outcome::failed(vec![d]))?;
    if let Some(file) = p.value("--load") {
        if loc.file.is_some() || p.has("--input") || p.has("--seed") || (p.has("--undo") && p.has("--redo")) {
            return Err(Outcome::usage(args::bad_arg(
                "conflicting checkpoint arguments".into(),
                Some("pass the project folder with --load, no scene, input or seed, and at most one of --undo and --redo".into()),
            )));
        }
        let text = crate::checkpoint::read(Path::new(file)).map_err(|d| Outcome::failed(vec![d]))?;
        let restored = Session::restore(&loc.vfs, &text, games()).and_then(|s| {
            if p.has("--undo") {
                s.undo(&loc.vfs, games())
            } else if p.has("--redo") {
                s.redo(&loc.vfs, games())
            } else {
                Ok(s)
            }
        });
        let session = restored.map_err(|mut diags| {
            for d in &mut diags {
                if d.file.as_deref().is_none_or(|f| f == "save") {
                    d.file = Some(file.into());
                }
            }
            Outcome::failed(diags).with_root(&loc.root).settle()
        })?;
        return Ok(Loaded { loc, session });
    }
    if p.has("--undo") || p.has("--redo") {
        return Err(Outcome::usage(args::bad_arg("construction history needs --load FILE".into(), None)));
    }
    let seed = p.number("--seed").map_err(Outcome::usage)?;
    let script = match p.value("--input") {
        Some(i) => Some(input_script(&mut loc, i).map_err(|d| Outcome::failed(vec![d]))?),
        None => loc.playtest_arg(),
    };
    let cfg = SessionConfig { scene: loc.scene_arg(), script, seed };
    match Session::load(&loc.vfs, &cfg, games()) {
        Ok(session) => Ok(Loaded { loc, session }),
        Err(diags) => {
            let root = loc.root.clone();
            Err(Outcome::failed(diags).with_root(&root).settle())
        }
    }
}

/// Resolve `--input`: a path relative to the project root or the current
/// folder. A file outside the project's scanned files (another folder,
/// `out/`) is read from disk and added under the path as given; scene paths
/// inside it are still relative to the project root.
fn input_script(loc: &mut Located, path: &str) -> Result<String, Diagnostic> {
    let rel = to_project_rel(loc, path);
    if loc.vfs.contains(&rel) {
        return Ok(rel);
    }
    let on_disk = std::env::current_dir().unwrap_or_default().join(path);
    if on_disk.is_file() {
        let text = std::fs::read_to_string(&on_disk).map_err(|e| io_err(path, &e))?;
        loc.vfs.insert(path, text);
        return Ok(path.to_string());
    }
    Ok(rel) // the session reports E0001 with suggestions
}

/// `--input` may be given relative to the cwd or to the project root.
fn to_project_rel(loc: &Located, path: &str) -> String {
    if loc.vfs.contains(path) {
        return path.to_string();
    }
    let abs = crate::out::normalize(&std::env::current_dir().unwrap_or_default().join(path));
    match abs.strip_prefix(&loc.root) {
        Ok(rel) => rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"),
        Err(_) => path.to_string(),
    }
}

/// `--watch a,b,#12,moved`: what the event log writes in full (ADR 0027).
/// Set before the first step.
fn watch_arg(p: &Parsed, session: &mut Session, loc: &Located) -> Result<(), Outcome> {
    let Some(list) = p.value("--watch") else { return Ok(()) };
    let names: Vec<&str> = list.split(',').map(str::trim).filter(|n| !n.is_empty()).collect();
    session.watch(&names).map_err(|d| Outcome::failed(vec![d]).with_root(&loc.root))
}

fn frame_arg(p: &Parsed, name: &str, session: &Session, default: u64) -> Result<u64, Outcome> {
    let fallback = if p.has("--load") { session.frame() } else { session.script_frames().unwrap_or(default) };
    let frame = p.number(name).map_err(Outcome::usage)?.unwrap_or(fallback);
    if frame < session.frame() {
        return Err(Outcome::usage(args::bad_arg(
            format!("{name} precedes saved frame {}", session.frame()),
            Some("choose a later frame or an earlier checkpoint".into()),
        )));
    }
    Ok(frame)
}

pub fn run(p: &Parsed, games: &GameFactory) -> Outcome {
    let Loaded { loc, mut session } = match load_session(p, games) {
        Ok(l) => l,
        Err(o) => return o,
    };
    let frames = match frame_arg(p, "--frames", &session, 300) {
        Ok(f) => f,
        Err(o) => return o,
    };
    let every = match p.number("--hash-every") {
        Ok(v) => v.filter(|n| *n > 0),
        Err(d) => return Outcome::usage(d),
    };
    let mut trace = Vec::new();
    let tracked = match p.value("--track") {
        None => None,
        Some(name) => match session.world.find(name) {
            Some(id) => Some((name.to_string(), id)),
            None => {
                let names: Vec<String> = session.world.entities.iter().filter_map(|e| e.name.clone()).collect();
                let hint = did_you_mean(name, names.iter().map(String::as_str))
                    .unwrap_or_else(|| format!("named entities: {}", names.join(", ")));
                return Outcome::failed(vec![
                    Diagnostic::new(&codes::UNKNOWN_ENTITY, format!("no entity named `{name}` to track")).hint(hint),
                ])
                .with_root(&loc.root);
            }
        },
    };
    if let Err(o) = watch_arg(p, &mut session, &loc) {
        return o;
    }
    // (cell, first frame, last frame): consecutive frames on the same cell.
    let mut spans: Vec<([i32; 2], u64, u64)> = Vec::new();
    let mut record = |session: &Session| {
        if let Some((_, id)) = &tracked
            && let Some(e) = session.world.get(*id)
        {
            let (cell, f) = (e.cell(), session.frame());
            match spans.last_mut() {
                Some(last) if last.0 == cell && last.2 + 1 == f => last.2 = f,
                _ => spans.push((cell, f, f)),
            }
        }
    };
    record(&session);
    while session.frame() < frames {
        session.step(&Default::default());
        record(&session);
        if let Some(n) = every
            && session.frame() % n == 0
        {
            trace.push(Json::object().with("frame", session.frame()).with("state_hash", session.hash_hex()));
        }
    }
    let mut o = Outcome::new(true).with_root(&loc.root);
    o.diagnostics = session.warnings.clone();
    o.diagnostics.extend(session.limit_diagnostics());
    o.data = session.summary();
    if let Some(file) = p.value("--save")
        && !o.diagnostics.iter().any(Diagnostic::is_error)
    {
        match crate::checkpoint::write(Path::new(file), &session) {
            Ok(()) => {
                o.data.set("save", file);
                o.line(format!("saved frame {} to {file}", session.frame()));
            }
            Err(d) => o.diagnostics.push(d),
        }
    }
    let watched = session.watched();
    if !watched.is_empty() {
        o.data.set("watch", watched.iter().map(|w| Json::from(w.as_str())).collect::<Vec<_>>());
    }
    if every.is_some() {
        o.data.set("hash_trace", trace.clone());
    }
    let w = &session.world;
    o.line(format!(
        "ran {} for {} frames (seed {}{})",
        session.scene.path,
        w.frame,
        w.seed,
        session.playtest.as_ref().map(|t| format!(", input {}", t.path)).unwrap_or_default()
    ));
    o.line(format!("  state hash  {}", session.hash_hex()));
    o.line(format!("  entities    {} ({} enabled)", w.entities.len(), w.entities.iter().filter(|e| e.enabled).count()));
    let counts: Vec<String> = w.events.counts().iter().map(|(k, n)| format!("{} {n}", k.name())).collect();
    o.line(format!("  events      {}", if counts.is_empty() { "none".into() } else { counts.join(", ") }));
    for line in event_cuts(&session) {
        o.line(line);
    }
    for t in &trace {
        o.line(format!(
            "  frame {:>6}  {}",
            t.get("frame").and_then(Json::as_i64).unwrap_or(0),
            t.get("state_hash").and_then(Json::as_str).unwrap_or("")
        ));
    }
    if let Some((name, _)) = &tracked {
        let list: Vec<Json> = spans
            .iter()
            .map(|(c, a, b)| Json::object().with("cell", *c).with("from_frame", *a).with("to_frame", *b))
            .collect();
        o.data.set("track", Json::object().with("entity", name.as_str()).with("spans", list));
        o.line(format!("  track {name} (cell: frames, inclusive)"));
        for (c, a, b) in &spans {
            o.line(format!("    ({}, {}): {a}-{b}", c[0], c[1]));
        }
    }
    if p.has("--events") {
        let events: Vec<Json> = w.events.all().iter().map(|e| dump::event_json(w, e)).collect();
        o.data.set("events", events);
        for e in w.events.all() {
            o.line(format!("  [{:>5}] {:<9} {}", e.frame, e.kind.name(), e.message));
        }
    }
    o.settle()
}

/// The lines `run` adds when events were counted and not written, or
/// dropped from a full log: how many, and how to see them.
fn event_cuts(session: &Session) -> Vec<String> {
    let w = &session.world;
    let mut out = Vec::new();
    let omitted: Vec<String> = w.events.omitted().iter().map(|(k, n)| format!("{} {n}", k.name())).collect();
    if !omitted.is_empty() {
        out.push(format!(
            "  omitted     {} (counted, not written: the first {} of a kind are written each step; \
             --watch NAME writes all of an entity's events)",
            omitted.join(", "),
            rwgpuengine_core::limits::EVENTS_PER_KIND_PER_STEP.value
        ));
    }
    if w.events.dropped() > 0 {
        out.push(format!(
            "  dropped     {} (the log keeps the last {} events; run fewer --frames to see earlier ones)",
            w.events.dropped(),
            rwgpuengine_core::limits::EVENT_LOG.value
        ));
    }
    out
}

pub fn shot(p: &Parsed, games: &GameFactory) -> Outcome {
    let Loaded { loc, mut session } = match load_session(p, games) {
        Ok(l) => l,
        Err(o) => return o,
    };
    let frame = match frame_arg(p, "--frame", &session, 0) {
        Ok(f) => f,
        Err(o) => return o,
    };
    let max_diff = match p.number("--max-diff") {
        Ok(v) => v.unwrap_or(0),
        Err(d) => return Outcome::usage(d),
    };
    session.run_to(frame);
    if let Some(text) = p.value("--pose") {
        let pose = match rwgpuengine_render::model::Pose::parse(text) {
            Ok(pose) => pose,
            Err(why) => {
                return Outcome::usage(
                    Diagnostic::new(&codes::BAD_ARGUMENT, format!("--pose {text}: {why}"))
                        .hint("write each part as `name=degrees`, joined by commas: --pose thigh_l=30,thigh_r=-30"),
                );
            }
        };
        let unknown = session.unknown_parts(&pose);
        if !unknown.is_empty() {
            return Outcome::failed(vec![
                Diagnostic::new(
                    &codes::UNKNOWN_PART,
                    format!("--pose turns {}, which no model of this frame has", unknown.join(", ")),
                )
                .hint("a part is a `[[part]]` of a prefab or an entity; `rwgpu inspect` lists each entity's shapes"),
            ]);
        }
        session.pose = Some(pose);
    }
    let (fb, report) = session.render();
    let stem = session.scene.path.rsplit('/').next().unwrap_or("scene").trim_end_matches(".toml").to_string();
    let out_path = match p.value("--out") {
        Some(o) => PathBuf::from(o),
        None => loc.root.join("out").join(format!("{stem}_f{frame}.png")),
    };
    if p.value("--load").is_some_and(|path| display_path(Path::new(path)) == display_path(&out_path)) {
        return Outcome::usage(args::bad_arg(
            "the screenshot would overwrite the checkpoint".into(),
            Some("choose a separate --out path".into()),
        ));
    }
    let png = match image::encode_png(fb.width, fb.height, &fb.rgba) {
        Ok(b) => b,
        Err(e) => {
            return Outcome::failed(vec![Diagnostic::new(&codes::IO_ERROR, format!("PNG encoding failed: {e}"))]);
        }
    };
    tri!(write_file(&out_path, &png));

    let mut o = Outcome::new(true).with_root(&loc.root);
    o.diagnostics = session.warnings.clone();
    o.diagnostics.extend(session.limit_diagnostics());
    o.diagnostics.extend(report.issues.iter().cloned());
    o.data = Json::object()
        .with("path", display_path(&out_path))
        .with("frame", frame)
        .with("width", fb.width)
        .with("height", fb.height)
        .with("image_hash", hash::hex(fb.image_hash()))
        .with("state_hash", session.hash_hex())
        .with("scene", session.scene.path.as_str())
        .with("input", session.playtest.as_ref().map(|t| t.path.clone()))
        .with("report", report.to_json(&session.world));
    o.line(format!(
        "wrote {} ({}x{}, frame {frame}, image {})",
        display_path(&out_path),
        fb.width,
        fb.height,
        hash::hex(fb.image_hash())
    ));
    if p.has("--report") {
        o.text.push_str(&report.to_text());
    }
    if let Some(reference) = p.value("--compare") {
        let actual = Image { width: fb.width, height: fb.height, rgba: fb.rgba.clone() };
        let mut again: Vec<String> = std::env::args().skip(1).filter(|a| a != "--json").collect();
        if !again.iter().any(|a| a == "--report") {
            again.push("--report".into());
        }
        let hints = CompareHints {
            create: format!("cp {} {reference}", display_path(&out_path)),
            update: format!("cp {} {reference}", display_path(&out_path)),
            investigate: format!("rwgpu {}", again.join(" ")),
        };
        let (cmp, diags) = compare_with(&actual, Path::new(reference), &diff_path(&out_path), max_diff, &hints, None);
        o.data.set("compare", cmp);
        o.diagnostics.extend(diags);
    }
    o.settle()
}

fn diff_path(out: &Path) -> PathBuf {
    let s = out.to_string_lossy();
    PathBuf::from(format!("{}.diff.png", s.trim_end_matches(".png")))
}

/// Exact commands to suggest in image diagnostics.
struct CompareHints {
    /// Creates the missing reference.
    create: String,
    /// Accepts the new image as the reference.
    update: String,
    /// Shows what is drawn where in the same frame.
    investigate: String,
}

/// Compare with a reference file. Returns JSON describing the result and
/// E0402/E0403 diagnostics on mismatch or missing reference.
fn compare_with(
    actual: &Image,
    reference: &Path,
    diff_out: &Path,
    max_diff: u64,
    hints: &CompareHints,
    original: Option<&str>,
) -> (Json, Vec<Diagnostic>) {
    let shown = display_path(reference);
    let base = Json::object().with("reference", shown.as_str()).with("max_diff_pixels", max_diff);
    let bytes = match std::fs::read(reference) {
        Ok(b) => b,
        Err(_) => {
            let d = Diagnostic::new(&codes::REFERENCE_MISSING, format!("reference image `{shown}` not found"))
                .hint(format!("create it with `{}`, then look at the image before committing it", hints.create));
            return (base.with("status", "missing"), vec![d]);
        }
    };
    let (reference_img, expected) = match image::decode_reference(&bytes) {
        Ok(i) => i,
        Err(e) => {
            let d = Diagnostic::new(&codes::IO_ERROR, format!("cannot decode `{shown}`: {e}"));
            return (base.with("status", "unreadable"), vec![d]);
        }
    };
    let diff = image::diff(actual, &reference_img);
    let mut j = base
        .with("diff_pixels", diff.diff_pixels)
        .with("total_pixels", diff.total_pixels)
        .with("max_delta", diff.max_delta as u32)
        .with("same_size", diff.same_size);
    if let Some(original) = original
        && Some(original) != expected.as_deref()
    {
        let d = Diagnostic::new(
            &codes::IMAGE_MISMATCH,
            format!(
                "full frame {original} differs from the original recorded by `{shown}` ({})",
                expected.as_deref().unwrap_or("missing metadata")
            ),
        )
        .hint(format!("inspect the full image with `{}` before refreshing the reference", hints.investigate));
        return (j.with("status", "different"), vec![d]);
    }
    if diff.same_size && diff.diff_pixels <= max_diff {
        return (j.with("status", "match"), vec![]);
    }
    let mut d = if diff.same_size {
        Diagnostic::new(
            &codes::IMAGE_MISMATCH,
            format!("{} of {} pixels differ from `{shown}` (allowed: {max_diff})", diff.diff_pixels, diff.total_pixels),
        )
    } else {
        Diagnostic::new(
            &codes::IMAGE_MISMATCH,
            format!(
                "image is {}x{} but `{shown}` is {}x{}",
                actual.width, actual.height, reference_img.width, reference_img.height
            ),
        )
    };
    if let Some(vis) = &diff.image
        && let Ok(png) = image::encode_png(vis.width, vis.height, &vis.rgba)
        && write_file(diff_out, &png).is_ok()
    {
        j.set("diff_image", display_path(diff_out));
        d = d.note(format!("changed pixels are red in {}", display_path(diff_out)));
    }
    let d = d.hint(format!(
        "to see what is drawn where in this frame: `{}`; if the change is intended: `{}`",
        hints.investigate, hints.update
    ));
    (j.with("status", "mismatch"), vec![d])
}

pub fn inspect(p: &Parsed, games: &GameFactory) -> Outcome {
    let Loaded { loc, mut session } = match load_session(p, games) {
        Ok(l) => l,
        Err(o) => return o,
    };
    let frame = match frame_arg(p, "--frame", &session, 0) {
        Ok(f) => f,
        Err(o) => return o,
    };
    let since = match p.number("--since") {
        Ok(v) => v.unwrap_or(0),
        Err(d) => return Outcome::usage(d),
    };
    if let Err(o) = watch_arg(p, &mut session, &loc) {
        return o;
    }
    // The events of the entity asked about are all written.
    if p.has("--events")
        && let Some(name) = p.value("--entity")
        && session.lookup(name).is_some()
        && let Err(d) = session.watch(&[name])
    {
        return Outcome::failed(vec![d]).with_root(&loc.root);
    }
    session.run_to(frame);
    if let Some(name) = p.value("--entity")
        && session.lookup(name).is_none()
    {
        let names: Vec<String> = session.world.entities.iter().filter_map(|e| e.name.clone()).collect();
        let n = session.world.entities.len();
        let hint = did_you_mean(name, names.iter().map(String::as_str)).unwrap_or_else(|| {
            format!("named entities: {}; any entity by its id, `#0` to `#{}`", names.join(", "), n.saturating_sub(1))
        });
        return Outcome::failed(vec![
            Diagnostic::new(&codes::UNKNOWN_ENTITY, format!("no entity named `{name}` in {}", session.scene.path))
                .hint(hint),
        ])
        .with_root(&loc.root);
    }
    if let Some(c) = p.value("--component") {
        let known = schema::COMPONENT_SPECS.iter().map(|s| s.id).chain(["props"]);
        if !known.clone().any(|k| k == c) {
            let hint = did_you_mean(c, known).unwrap_or_else(|| {
                "components: tile, block, shape, sprite, mover, patrol, wander, trigger, label".into()
            });
            return Outcome::usage(args::bad_arg(format!("unknown component `{c}`"), Some(hint)));
        }
    }
    let place = match p.value("--place").map(PlaceQuery::parse) {
        None => None,
        Some(Ok(q)) => Some(q),
        Some(Err(why)) => return Outcome::usage(args::bad_arg(format!("--place: {why}"), None)),
    };
    let route = match p.value("--route").map(parse_route_arg) {
        None => None,
        Some(Ok(r)) => Some(r),
        Some(Err(why)) => return Outcome::usage(args::bad_arg(format!("--route: {why}"), None)),
    };
    let opts = InspectOptions {
        entity: p.value("--entity").map(str::to_string),
        component: p.value("--component").map(str::to_string),
        events: p.has("--events"),
        since,
        place,
        sounds: p.has("--sounds"),
        route,
    };
    let data = session.inspect(&opts);
    let mut o = Outcome::new(true).with_root(&loc.root);
    o.diagnostics = session.warnings.clone();
    o.diagnostics.extend(session.limit_diagnostics());
    o.line(format!(
        "frame {} of {} (seed {}, state {})",
        session.frame(),
        session.scene.path,
        session.world.seed,
        session.hash_hex()
    ));
    // `--place`, `--district`, `--network` or `--route` alone answers one question: leave the entity table out.
    let table = !((p.has("--place") || p.has("--district") || p.has("--network") || p.has("--route"))
        && p.value("--entity").is_none()
        && p.value("--component").is_none());
    for e in data.get("entities").and_then(Json::as_array).unwrap_or(&[]).iter().filter(|_| table) {
        let name = e.get("name").and_then(Json::as_str).map(str::to_string);
        let id = e.get("id").and_then(Json::as_i64).unwrap_or(0);
        let label = match (name, e.get("prefab").and_then(Json::as_str)) {
            (Some(n), _) => n,
            (None, Some(p)) => format!("#{id} ({p})"),
            (None, None) => format!("#{id}"),
        };
        let comps: Vec<&str> = ["tile", "block", "sprite", "label", "mover", "patrol", "wander", "trigger"]
            .into_iter()
            .filter(|c| e.get(c).is_some())
            .collect();
        let at = match (e.get("screen_pos"), e.get("footprint")) {
            (Some(_), _) => "screen".to_string(),
            (None, Some(f)) => format!(
                "cell {} {}",
                e.get("cell").map(Json::to_compact).unwrap_or_default(),
                f.as_array().map_or(String::new(), |v| v.iter().map(Json::to_compact).collect::<Vec<_>>().join("x"))
            ),
            (None, None) => format!("cell {}", e.get("cell").map(Json::to_compact).unwrap_or_default()),
        };
        let enabled = if e.get("enabled").and_then(Json::as_bool) == Some(true) { "" } else { "  (disabled)" };
        let solid = if e.get("solid").and_then(Json::as_bool) == Some(true) { " solid" } else { "" };
        let screen = e.get("screen").map(Json::to_compact).unwrap_or_default();
        let tap = e.get("tap").filter(|t| !t.is_null()).map(|t| format!(" tap {}", t.to_compact())).unwrap_or_default();
        let mut state = String::new();
        if let Some(cd) = e.pointer("mover/cooldown").and_then(Json::as_i64).filter(|c| *c > 0) {
            state.push_str(&format!(" cooldown {cd}"));
        }
        if let Some(next) = e.pointer("patrol/next").filter(|n| !n.is_null()) {
            state.push_str(&format!(" next {}", next.to_compact()));
        }
        o.line(format!(
            "  {id:>3} {label:<12} {at:<13} {:<20}{solid}{state} screen {screen}{tap}{enabled}",
            comps.join("+")
        ));
        if let Some(t) = e.get("trigger").and_then(|t| t.get("occupied_by")).and_then(Json::as_array)
            && !t.is_empty()
        {
            o.line(format!("      trigger occupied by {}", Json::Arr(t.to_vec()).to_compact()));
        }
        if let Some(shown) = e.pointer("label/shown").and_then(Json::as_str) {
            let at = e.get("screen_pos").map(|p| format!(" (screen_pos {})", p.to_compact())).unwrap_or_default();
            o.line(format!("      text {shown:?}{at}"));
        }
        if let Some(Json::Obj(props)) = e.get("props")
            && !props.is_empty()
        {
            let list: Vec<String> = props.iter().map(|(k, v)| format!("{k} = {}", v.to_compact())).collect();
            o.line(format!("      props {{ {} }}", list.join(", ")));
        }
        if let Some(Json::Obj(counts)) = e.get("counts") {
            let list: Vec<String> =
                counts.iter().map(|(k, v)| format!("{k} = enabled `{}`", v.as_str().unwrap_or(""))).collect();
            o.line(format!("      counts {{ {} }}", list.join(", ")));
        }
    }
    if let Some(place) = data.get("place") {
        let msg = place.get("message").and_then(Json::as_str).unwrap_or("");
        match place.get("free").and_then(Json::as_array) {
            Some(free) => {
                let cells: Vec<String> = free
                    .iter()
                    .map(|f| {
                        let c = f.get("cell").map(Json::to_compact).unwrap_or_default();
                        match f.get("tap").filter(|t| !t.is_null()) {
                            Some(t) => format!("{c} tap {}", t.to_compact()),
                            None => c,
                        }
                    })
                    .collect();
                o.line(format!(
                    "place {}: fits at {} cell(s){}",
                    place.get("prefab").and_then(Json::as_str).unwrap_or(""),
                    free.len(),
                    if cells.is_empty() { ": none".to_string() } else { String::new() }
                ));
                for c in cells {
                    o.line(format!("  {c}"));
                }
            }
            None => {
                // A cell of the ground asked about with no pixel that taps it:
                // say why, so a playtest does not tap what stands in front of it.
                let off_ground = place.get("reason").and_then(Json::as_str) == Some("edge")
                    && place.get("cell").is_some()
                    && place.get("cell") == place.get("at");
                let tap = match place.get("tap") {
                    Some(t) if !t.is_null() => format!(" (tap the cell at {})", t.to_compact()),
                    Some(_) if !off_ground => " (no pixel taps this cell from this camera: what stands in front of \
                                               it, or the HUD, covers it, or it is off the frame; turn or pan the \
                                               camera first)"
                        .to_string(),
                    _ => String::new(),
                };
                o.line(format!("place: {msg}{tap}"));
            }
        }
    }
    if let Some(dist) = data.get("district") {
        let full = p.has("--district");
        if full || table {
            format_district(&mut o, dist, full);
        }
    } else if p.has("--district") {
        o.line("district: none (this scene has no [district])");
    }
    if let Some(net) = data.get("network") {
        let full = p.has("--network");
        if full || table {
            format_network(&mut o, net, full);
        }
    } else if p.has("--network") {
        o.line("network: none (no enabled road prefabs in this scene)");
    }
    if let Some(route_obj) = data.get("route") {
        format_route(&mut o, route_obj);
    }
    if let Some(sounds_obj) = data.get("sounds") {
        let items = sounds_obj.get("sounds").and_then(Json::as_array).unwrap_or(&[]);
        let music = sounds_obj.get("music").and_then(Json::as_str);
        o.line(format!("sounds ({}, music: {}):", items.len(), music.unwrap_or("none")));
        for s in items {
            let name = s.get("name").and_then(Json::as_str).unwrap_or("");
            let vol = s.get("volume").and_then(Json::as_f64).unwrap_or(0.0);
            let pitch = s.get("pitch").and_then(Json::as_f64).unwrap_or(1.0);
            let who = s.get("entity").and_then(Json::as_str).unwrap_or("-");
            let kind = if s.get("looping").and_then(Json::as_bool).unwrap_or(false) { "loop" } else { "once" };
            o.line(format!("  {name:<12} {kind:<4} vol={vol:.2} pitch={pitch:.3} entity={who}"));
        }
    }
    if let Some(events) = data.get("events").and_then(Json::as_array) {
        o.line(format!("events ({}):", events.len()));
        for e in events {
            o.line(format!(
                "  [{:>5}] {:<9} {}",
                e.get("frame").and_then(Json::as_i64).unwrap_or(0),
                e.get("kind").and_then(Json::as_str).unwrap_or(""),
                e.get("message").and_then(Json::as_str).unwrap_or("")
            ));
        }
    }
    o.data = data;
    o.settle()
}

/// Parse `X1,Y1:X2,Y2` or `X1,Y1->X2,Y2` for `inspect --route`.
fn parse_route_arg(raw: &str) -> Result<([i32; 2], [i32; 2]), String> {
    let (a, b) = raw
        .split_once("->")
        .or_else(|| raw.split_once(':'))
        .ok_or_else(|| format!("expected `X1,Y1:X2,Y2` or `X1,Y1->X2,Y2`, got `{raw}`"))?;
    let parse_cell = |s: &str| -> Result<[i32; 2], String> {
        let (x, y) = s.trim().split_once(',').ok_or_else(|| format!("expected cell `X,Y`, got `{}`", s.trim()))?;
        let xi = x.trim().parse::<i32>().map_err(|e| format!("bad x `{}`: {e}", x.trim()))?;
        let yi = y.trim().parse::<i32>().map_err(|e| format!("bad y `{}`: {e}", y.trim()))?;
        Ok([xi, yi])
    };
    Ok((parse_cell(a)?, parse_cell(b)?))
}

/// Format a city route JSON payload for human-readable `rwgpu inspect --route` output.
#[cold]
#[inline(never)]
fn format_route(o: &mut Outcome, r: &Json) {
    let pair_i = |v: Option<&Json>| -> [i64; 2] {
        let a = v.and_then(Json::as_array);
        [
            a.and_then(|x| x.first()).and_then(Json::as_i64).unwrap_or(0),
            a.and_then(|x| x.get(1)).and_then(Json::as_i64).unwrap_or(0),
        ]
    };
    let from = pair_i(r.get("from"));
    let to = pair_i(r.get("to"));
    if r.get("found").and_then(Json::as_bool) != Some(true) {
        let why = r.get("reason").and_then(Json::as_str).unwrap_or("no route");
        o.line(format!("route [{}, {}] -> [{}, {}]: none ({why})", from[0], from[1], to[0], to[1]));
        return;
    }
    let from_c = pair_i(r.get("from_cell"));
    let to_c = pair_i(r.get("to_cell"));
    let from_n = r.get("from_node").and_then(Json::as_i64).unwrap_or(0);
    let to_n = r.get("to_node").and_then(Json::as_i64).unwrap_or(0);
    let cost = r.get("cost").and_then(Json::as_i64).unwrap_or(0);
    let cells = r.get("cells").and_then(Json::as_i64).unwrap_or(0);
    let dist = r.get("distance_m").and_then(Json::as_f64).unwrap_or(0.0);
    let secs = r.get("travel_seconds").and_then(Json::as_f64).unwrap_or(0.0);
    let exp = r.get("nodes_expanded").and_then(Json::as_i64).unwrap_or(0);
    let lanes = r.get("lanes").and_then(Json::as_array).unwrap_or(&[]);
    o.line(format!(
        "route n{from_n} [{}, {}] -> n{to_n} [{}, {}]: {} lane(s), {cells} cells ({dist:.1} m), {secs:.3} s \
         (cost {cost}, {exp} nodes expanded)",
        from_c[0],
        from_c[1],
        to_c[0],
        to_c[1],
        lanes.len()
    ));
    for l in lanes {
        let id = l.get("id").and_then(Json::as_i64).unwrap_or(0);
        let start = pair_i(l.get("start"));
        let dir = l.get("dir").and_then(Json::as_str).unwrap_or("?");
        let f = l.get("from").and_then(Json::as_i64).unwrap_or(0);
        let t = l.get("to").and_then(Json::as_i64).unwrap_or(0);
        let len = l.get("length_m").and_then(Json::as_f64).unwrap_or(0.0);
        let spd = l.get("speed_kmh").and_then(Json::as_i64).unwrap_or(0);
        o.line(format!("  l{id:<4} key=({}, {}, {dir})  n{f} -> n{t}  {len:.1} m  {spd} km/h", start[0], start[1]));
    }
}

/// Format a city road-network JSON payload for human-readable `rwgpu inspect` output.
#[cold]
#[inline(never)]
fn format_network(o: &mut Outcome, net: &Json, full: bool) {
    let pair_i = |v: Option<&Json>| -> [i64; 2] {
        let a = v.and_then(Json::as_array);
        [
            a.and_then(|x| x.first()).and_then(Json::as_i64).unwrap_or(0),
            a.and_then(|x| x.get(1)).and_then(Json::as_i64).unwrap_or(0),
        ]
    };
    let cells = net.get("road_cells").and_then(Json::as_i64).unwrap_or(0);
    let cell_m = net.get("cell_m").and_then(Json::as_f64).unwrap_or(1.0);
    let node_count = net.get("node_count").and_then(Json::as_i64).unwrap_or(0);
    let signals = net.get("signal_count").and_then(Json::as_i64).unwrap_or(0);
    let edge_count = net.get("edge_count").and_then(Json::as_i64).unwrap_or(0);
    let lane_count = net.get("lane_count").and_then(Json::as_i64).unwrap_or(0);
    let comp_count = net.get("component_count").and_then(Json::as_i64).unwrap_or(0);
    o.line(format!(
        "network: {cells} road cells ({cell_m:.1} m/cell), {node_count} nodes ({signals} lights), {edge_count} edges, \
         {lane_count} lanes, {comp_count} component(s)"
    ));
    if let Some(people) = net.get("population") {
        let count = |name: &str| people.get(name).and_then(Json::as_i64).unwrap_or_default();
        o.line(format!(
            "  city: {} residents, {} jobs, {} at work, {} walking, {} driving, {} waiting, {} deliveries",
            count("residents"),
            count("jobs"),
            count("at_work"),
            count("walking"),
            count("driving"),
            count("waiting"),
            count("deliveries")
        ));
    }
    if let Some(tr) = net.get("traffic") {
        let driving = tr.get("driving").and_then(Json::as_i64).unwrap_or(0);
        let cap = tr.get("drawn_cap").and_then(Json::as_i64).unwrap_or(0);
        let timed = tr.get("timed").and_then(Json::as_i64).unwrap_or(0);
        let arrived = tr.get("arrived").and_then(Json::as_i64).unwrap_or(0);
        let timed_arrived = tr.get("timed_arrived").and_then(Json::as_i64).unwrap_or(0);
        let rerouted = tr.get("rerouted").and_then(Json::as_i64).unwrap_or(0);
        let evicted = tr.get("evicted").and_then(Json::as_i64).unwrap_or(0);
        let stranded = tr.get("stranded").and_then(Json::as_i64).unwrap_or(0);
        o.line(format!(
            "  traffic: {driving} driving (cap {cap}), {timed} timed, {arrived} arrived (+{timed_arrived} timed), \
             {rerouted} rerouted, {evicted} evicted, {stranded} stranded"
        ));
    }
    if !full {
        return;
    }
    let comps = net.get("components").and_then(Json::as_array).unwrap_or(&[]);
    if !comps.is_empty() {
        o.line(format!("  components ({}):", comps.len()));
        for c in comps {
            let id = c.get("id").and_then(Json::as_i64).unwrap_or(0);
            let n = c.get("nodes").and_then(Json::as_i64).unwrap_or(0);
            let e = c.get("edges").and_then(Json::as_i64).unwrap_or(0);
            o.line(format!("    component #{id}: {n} node(s), {e} edge(s)"));
        }
    }
    let nodes = net.get("nodes").and_then(Json::as_array).unwrap_or(&[]);
    if !nodes.is_empty() {
        o.line(format!("  nodes ({}):", nodes.len()));
        for n in nodes {
            let id = n.get("id").and_then(Json::as_i64).unwrap_or(0);
            let cell = pair_i(n.get("cell"));
            let edges = n.get("edges").map(Json::to_compact).unwrap_or_default();
            let comp = n.get("component").and_then(Json::as_i64).unwrap_or(0);
            let sig = if n.get("signal").and_then(Json::as_bool) == Some(true) { " signal" } else { "" };
            o.line(format!("    n{id:<4} cell [{}, {}]  edges={edges}  comp=#{comp}{sig}", cell[0], cell[1]));
        }
    }
    let edges = net.get("edges").and_then(Json::as_array).unwrap_or(&[]);
    if !edges.is_empty() {
        o.line(format!("  edges ({}):", edges.len()));
        for e in edges {
            let id = e.get("id").and_then(Json::as_i64).unwrap_or(0);
            let a = e.get("a").and_then(Json::as_i64).unwrap_or(0);
            let b = e.get("b").and_then(Json::as_i64).unwrap_or(0);
            let cells = e.get("cells").and_then(Json::as_i64).unwrap_or(0);
            let len = e.get("length_m").and_then(Json::as_f64).unwrap_or(0.0);
            let spd = e.get("speed_kmh").and_then(Json::as_i64).unwrap_or(0);
            let axis = if e.get("horizontal").and_then(Json::as_bool) == Some(true) { "ew" } else { "ns" };
            let lanes = e.get("lanes").map(Json::to_compact).unwrap_or_default();
            o.line(format!(
                "    e{id:<4} n{a} <-> n{b}  {cells} cells ({len:.1} m)  {spd} km/h  {axis}  lanes={lanes}"
            ));
        }
    }
    let lanes = net.get("lanes").and_then(Json::as_array).unwrap_or(&[]);
    if !lanes.is_empty() {
        o.line(format!("  lanes ({}):", lanes.len()));
        for l in lanes {
            let id = l.get("id").and_then(Json::as_i64).unwrap_or(0);
            let start = pair_i(l.get("start"));
            let dir = l.get("dir").and_then(Json::as_str).unwrap_or("?");
            let from = l.get("from").and_then(Json::as_i64).unwrap_or(0);
            let to = l.get("to").and_then(Json::as_i64).unwrap_or(0);
            let len = l.get("length_m").and_then(Json::as_f64).unwrap_or(0.0);
            let spd = l.get("speed_kmh").and_then(Json::as_i64).unwrap_or(0);
            o.line(format!(
                "    l{id:<4} key=({}, {}, {dir})  n{from} -> n{to}  {len:.1} m  {spd} km/h",
                start[0], start[1]
            ));
        }
    }
}

/// Format a `[district]` JSON payload for human-readable `rwgpu inspect` output.
#[cold]
#[inline(never)]
fn format_district(o: &mut Outcome, dist: &Json, full: bool) {
    let pair_f = |v: Option<&Json>| -> [f64; 2] {
        let a = v.and_then(Json::as_array);
        [
            a.and_then(|x| x.first()).and_then(Json::as_f64).unwrap_or(0.0),
            a.and_then(|x| x.get(1)).and_then(Json::as_f64).unwrap_or(0.0),
        ]
    };
    let pair_i = |v: Option<&Json>| -> [i64; 2] {
        let a = v.and_then(Json::as_array);
        [
            a.and_then(|x| x.first()).and_then(Json::as_i64).unwrap_or(0),
            a.and_then(|x| x.get(1)).and_then(Json::as_i64).unwrap_or(0),
        ]
    };
    let name = dist.get("name").and_then(Json::as_str).unwrap_or("");
    let blocks = pair_i(dist.get("blocks"));
    let size = pair_f(dist.get("size"));
    let street_w = dist.get("street").and_then(Json::as_f64).unwrap_or(0.0);
    let pav_w = dist.get("pavement").and_then(Json::as_f64).unwrap_or(0.0);
    let streets = dist.get("streets").and_then(Json::as_array).unwrap_or(&[]);
    let roads = dist.get("roads").and_then(Json::as_array).unwrap_or(&[]);
    let lots = dist.get("lots").and_then(Json::as_array).unwrap_or(&[]);
    let posts = dist.get("posts").and_then(Json::as_array).unwrap_or(&[]);
    let lanes = dist.get("lanes").and_then(Json::as_array).unwrap_or(&[]);
    let crossings = dist.get("crossings").and_then(Json::as_array).unwrap_or(&[]);
    o.line(format!(
        "district {name:?} ({}x{} blocks, {:.1}x{:.1} m, street {street_w} m, pavement {pav_w} m): {} lots, {} posts, {} lanes, {} crossings",
        blocks[0],
        blocks[1],
        size[0],
        size[1],
        lots.len(),
        posts.len(),
        lanes.len(),
        crossings.len()
    ));
    o.line(format!("streets ({}):", streets.len()));
    for s in streets {
        let axis = s.get("axis").and_then(Json::as_str).unwrap_or("");
        let idx = s.get("index").and_then(Json::as_i64).unwrap_or(0);
        let at = s.get("at").and_then(Json::as_f64).unwrap_or(0.0);
        let coord = if axis == "ew" { "y" } else { "x" };
        let label = s.get("name").and_then(Json::as_str).unwrap_or("(unnamed)");
        o.line(format!("  {axis}[{idx}] {coord}={at:<6.1} {label}"));
    }
    if !roads.is_empty() {
        o.line(format!("bent roads ({}):", roads.len()));
        for r in roads {
            let rname = r.get("name").and_then(Json::as_str).unwrap_or("");
            let w = r.get("width").and_then(Json::as_f64).unwrap_or(0.0);
            let pts = r.get("points").and_then(Json::as_array).map_or(0, |a| a.len());
            o.line(format!("  {rname:?} width={w} m ({pts} points)"));
        }
    }
    if let Some(empty_lots) = dist.get("empty_lots").and_then(Json::as_array)
        && !empty_lots.is_empty()
    {
        o.line(format!("empty lots ({}):", empty_lots.len()));
        for l in empty_lots {
            let lname = l.get("name").and_then(Json::as_str).unwrap_or("");
            let blk = pair_i(l.get("block"));
            let idx = l.get("index").and_then(Json::as_i64).unwrap_or(0);
            let door = pair_f(l.get("door"));
            let lo = pair_f(l.get("lo"));
            let hi = pair_f(l.get("hi"));
            o.line(format!(
                "  {lname:?} block [{},{}] idx {idx} door [{:.2}, {:.2}] rect [{:.1}..{:.1}, {:.1}..{:.1}]",
                blk[0], blk[1], door[0], door[1], lo[0], hi[0], lo[1], hi[1]
            ));
        }
    }
    if !full {
        let (mut row, mut shop, mut off, mut park) = (0usize, 0usize, 0usize, 0usize);
        for l in lots {
            match l.get("zone").and_then(Json::as_str) {
                Some("rowhouses") => row += 1,
                Some("shops") => shop += 1,
                Some("offices") => off += 1,
                Some("park") => park += 1,
                _ => {}
            }
        }
        o.line(format!("  zones: rowhouses={row}, shops={shop}, offices={off}, park={park}"));
        o.line("  (pass --district to list every lot, post, lane and crossing, or --json for machine output)");
        return;
    }
    o.line(format!("lots ({}):", lots.len()));
    for l in lots {
        let id = l.get("id").and_then(Json::as_i64).unwrap_or(0);
        let blk = pair_i(l.get("block"));
        let idx = l.get("index").and_then(Json::as_i64).unwrap_or(0);
        let zone = l.get("zone").and_then(Json::as_str).unwrap_or("");
        let fl = l.get("floors").and_then(Json::as_i64).unwrap_or(0);
        let facing = match l.get("facing").and_then(Json::as_i64).unwrap_or(0) {
            0 => "-y(N)",
            1 => "+x(E)",
            2 => "+y(S)",
            _ => "-x(W)",
        };
        let door = pair_f(l.get("door"));
        let lo = pair_f(l.get("lo"));
        let hi = pair_f(l.get("hi"));
        o.line(format!(
            "  #{id:<3} block [{},{}] idx {:<2} {zone:<9} {fl:>2}F facing {facing} door [{:.2}, {:.2}] rect [{:.1}..{:.1}, {:.1}..{:.1}]",
            blk[0], blk[1], idx, door[0], door[1], lo[0], hi[0], lo[1], hi[1]
        ));
    }
    o.line(format!("posts ({}):", posts.len()));
    for p in posts {
        let kind = p.get("kind").and_then(Json::as_str).unwrap_or("");
        let blk = pair_i(p.get("block"));
        let idx = p.get("index").and_then(Json::as_i64).unwrap_or(0);
        let at = pair_f(p.get("at"));
        let r = p.get("radius").and_then(Json::as_f64).unwrap_or(0.0);
        o.line(format!("  {kind:<4} block [{},{}] #{idx:<2} at [{:.2}, {:.2}] r={r:.2}", blk[0], blk[1], at[0], at[1]));
    }
    o.line(format!("lanes ({}):", lanes.len()));
    for l in lanes {
        let id = l.get("id").and_then(Json::as_i64).unwrap_or(0);
        let from = pair_f(l.get("from"));
        let to = pair_f(l.get("to"));
        let hdg = l.get("heading").and_then(Json::as_f64).unwrap_or(0.0);
        let len = l.get("length").and_then(Json::as_f64).unwrap_or(0.0);
        let ph = l.get("phase").and_then(Json::as_i64).unwrap_or(0);
        let end = l.get("end_crossing").and_then(Json::as_i64).map_or("-".into(), |c| format!("#{c}"));
        let back = l.get("back").and_then(Json::as_i64).map_or("-".into(), |b| format!("#{b}"));
        let bent = if l.get("bent").and_then(Json::as_bool) == Some(true) { " bent" } else { "" };
        o.line(format!(
            "  #{id:<3} [{:.1}, {:.1}] -> [{:.1}, {:.1}] hdg={hdg:>3.0} len={len:.1} phase={ph} cross={end} back={back}{bent}",
            from[0], from[1], to[0], to[1]
        ));
    }
    o.line(format!("crossings ({}):", crossings.len()));
    for c in crossings {
        let id = c.get("id").and_then(Json::as_i64).unwrap_or(0);
        let at = pair_f(c.get("at"));
        let out = c.get("out").map(Json::to_compact).unwrap_or_default();
        o.line(format!("  #{id:<3} at [{:.1}, {:.1}] out={out}", at[0], at[1]));
    }
}

// ---------------------------------------------------------------------------
// test

pub fn test(p: &Parsed, games: &GameFactory) -> Outcome {
    let mut loc = tri!(locate(p.positional(0)));
    let filter = p.value("--filter");
    // A file argument is run as that one playtest, wherever it is (a copy
    // under out/ included); a scene, prefab or project file is a mistake,
    // never a silent "run everything".
    let one = match loc.file.clone() {
        None => None,
        Some(f) if f.starts_with("tests/") => Some(f),
        Some(f)
            if f == rwgpuengine_data::PROJECT_FILE
                || f.starts_with("scenes/")
                || f.starts_with("prefabs/")
                || !f.ends_with(".toml") =>
        {
            return Outcome::usage(args::bad_arg(
                format!("`{f}` is not a playtest"),
                Some("pass the project folder to run every tests/*.toml, or the path of one playtest file".into()),
            ));
        }
        Some(f) => {
            if !loc.vfs.contains(&f) {
                let text = tri!(std::fs::read_to_string(loc.abs(&f)).map_err(|e| io_err(&f, &e)));
                loc.vfs.insert(f.clone(), text);
            }
            Some(f)
        }
    };
    let mut coverage =
        p.has("--coverage").then(|| crate::coverage::Suite::new(&loc.vfs, one.is_some() || filter.is_some()));
    let mut paths: Vec<String> = match one {
        Some(one) => vec![one],
        None => loc.vfs.paths_under("tests", ".toml").map(str::to_string).collect(),
    };
    if let Some(f) = filter {
        paths.retain(|path| path.contains(f));
    }
    let mut o = Outcome::new(true).with_root(&loc.root);
    if paths.is_empty() {
        o.diagnostics.push(Diagnostic::new(
            &codes::NO_TESTS,
            if filter.is_some() {
                "no playtests match the filter".to_string()
            } else {
                "no playtests in tests/".to_string()
            },
        ));
    }
    let update = p.has("--update-refs");
    let (mut passed, mut failed) = (0, 0);
    let mut results = Vec::new();
    // (playtest, final state) for the cross-target check of a game's code.
    let mut hashes: Vec<(String, String)> = Vec::new();
    let mut targets = None;
    for path in &paths {
        let played = match &mut coverage {
            Some(suite) => suite.run(&loc.vfs, path, games()),
            None => run_playtest(&loc.vfs, path, games()),
        };
        let run = match played {
            Ok(r) => r,
            Err(diags) => {
                failed += 1;
                o.line(format!("test {path} ... ERROR (could not load)"));
                results.push(Json::object().with("path", path.as_str()).with("ok", false).with("loaded", false));
                o.diagnostics.extend(diags);
                continue;
            }
        };
        let mut diags = run.failures.clone();
        let mut shots = Vec::new();
        let mut updated = Vec::new();
        for shot in &run.shots {
            // What the frame report noticed (hidden, off-screen...) is worth
            // a warning even when the pixels match the reference.
            for issue in &shot.report.issues {
                let mut d = issue.clone().in_file(&run.path);
                d.line = Some(shot.def.line);
                d.message = format!("at frame {}: {}", shot.frame_no, d.message);
                diags.push(d);
            }
            let reference = loc.abs(&shot.def.reference);
            let actual = Image { width: shot.frame.width, height: shot.frame.height, rgba: shot.frame.rgba.clone() };
            let original = (shot.def.downsample > 1)
                .then(|| format!("{}x{} {}", actual.width, actual.height, hash::hex(shot.frame.image_hash())));
            let actual = if original.is_some() { actual.preview(shot.def.downsample) } else { actual };
            if update {
                let png = match image::encode_reference(actual.width, actual.height, &actual.rgba, original.as_deref())
                {
                    Ok(b) => b,
                    Err(e) => {
                        diags.push(Diagnostic::new(&codes::IO_ERROR, format!("PNG encoding failed: {e}")));
                        continue;
                    }
                };
                if let Err(d) = write_file(&reference, &png) {
                    diags.push(d);
                    continue;
                }
                updated.push(format!("  updated {} (frame {})", shot.def.reference, shot.frame_no));
                shots.push(
                    Json::object()
                        .with("reference", shot.def.reference.as_str())
                        .with("frame", shot.frame_no)
                        .with("status", "updated")
                        .with("image_hash", hash::hex(shot.frame.image_hash())),
                );
                continue;
            }
            let stem = format!("{}_f{}", run.name, shot.frame_no);
            let out_dir = loc.root.join("out").join("tests");
            let hints = CompareHints {
                create: format!("rwgpu test --filter {} --update-refs", run.name),
                update: format!("rwgpu test --filter {} --update-refs", run.name),
                investigate: format!("rwgpu shot --input {} --frame {} --report", run.path, shot.frame_no),
            };
            let diff_out = out_dir.join(format!("{stem}.diff.png"));
            let (cmp, cdiags) =
                compare_with(&actual, &reference, &diff_out, shot.def.max_diff_pixels, &hints, original.as_deref());
            let mut cmp = cmp.with("frame", shot.frame_no).with("image_hash", hash::hex(shot.frame.image_hash()));
            if !cdiags.is_empty() {
                let actual_path = out_dir.join(format!("{stem}.png"));
                if let Ok(png) = image::encode_png(actual.width, actual.height, &actual.rgba)
                    && write_file(&actual_path, &png).is_ok()
                {
                    cmp.set("actual_image", display_path(&actual_path));
                }
            }
            // Locate shot diagnostics in the playtest file.
            for d in cdiags {
                let mut d = d.in_file(&run.path);
                d.line = Some(shot.def.line);
                diags.push(d);
            }
            shots.push(cmp);
        }
        hashes.push((run.path.clone(), run.state_hash.clone()));
        let ok = !diags.iter().any(Diagnostic::is_error);
        if ok {
            passed += 1;
        } else {
            failed += 1;
        }
        o.line(format!(
            "test {} ... {} ({} expect(s), {} shot(s), {} frames, final state {})",
            run.name,
            if ok { "ok" } else { "FAILED" },
            run.expects_checked,
            run.shots.len(),
            run.frames,
            run.state_hash
        ));
        for line in updated {
            o.line(line);
        }
        results.push(
            Json::object()
                .with("name", run.name.as_str())
                .with("path", run.path.as_str())
                .with("ok", ok)
                .with("scene", run.scene.as_str())
                .with("frames", run.frames)
                .with("seed", run.seed)
                .with("state_hash", run.state_hash.as_str())
                .with("expects", run.expects_checked)
                .with("shots", shots),
        );
        o.diagnostics.extend(run.warnings.iter().filter(|w| !w.is_error()).cloned());
        o.diagnostics.extend(diags);
    }
    // A game's own command: every playtest again in the game's web module,
    // unless `--native` asks for native hashes only (e.g. `cargo xtask gpu`,
    // which holds the game's WebGPU wasm32 player in Chrome to them while
    // `cargo xtask ci` checks the CPU web module).
    let native_only = p.has("--native");
    if !games().is_data_only() && !hashes.is_empty() && !native_only {
        let (found, summary) = crate::targets::compare(&loc, &hashes);
        let differ = found.iter().filter(|d| d.code == codes::TARGETS_DIFFER.code).count();
        let compared = summary.get("compared").and_then(Json::as_f64).unwrap_or(0.0) as usize;
        if compared > 0 {
            o.line(format!(
                "wasm32: {} of {compared} playtest(s) reached the same state in the game's web module",
                compared - differ
            ));
        }
        failed += differ;
        if found.iter().any(Diagnostic::is_error) && differ == 0 {
            failed += 1;
        }
        o.diagnostics.extend(found);
        targets = Some(summary);
    }
    o.diagnostics.dedup();
    o.data = Json::object().with("passed", passed).with("failed", failed).with("tests", results);
    if let Some(suite) = coverage {
        suite.report(&loc.vfs, &mut o);
    }
    o.line(format!(
        "\ntest result: {}. {passed} passed; {failed} failed{}",
        if failed == 0 { "ok" } else { "FAILED" },
        if update { "; reference images updated" } else { "" }
    ));
    if let Some(t) = targets {
        o.data.set("wasm32", t);
    }
    o.ok = failed == 0;
    o.exit = if o.ok { 0 } else { 1 };
    o.settle()
}

// ---------------------------------------------------------------------------
// explain / schema / docs / help / version

pub fn explain(p: &Parsed) -> Outcome {
    let Some(topic) = p.positional(0) else {
        return explain_topics();
    };
    let mut o = Outcome::new(true);
    if topic == "limits" || topic == "limit" {
        let text = docs::limits_md();
        let numbers: Vec<Json> = rwgpuengine_core::limits::ALL
            .iter()
            .map(|l| {
                Json::object()
                    .with("name", l.name)
                    .with("value", l.value)
                    .with("checked", l.applies.name())
                    .with("code", l.code.map(|c| c.code))
                    .with("doc", l.doc)
            })
            .collect();
        o.data = Json::object()
            .with("topic", "limits")
            .with("kind", "limits")
            .with("text", text.as_str())
            .with("numbers", numbers);
        o.text = format!("# Limits in rwgpu {}\n\n{text}", rwgpuengine_core::ENGINE_VERSION);
        return o;
    }
    if topic == "events" || topic == "event" {
        let text = rwgpuengine_sim::events_markdown();
        let kinds: Vec<Json> = rwgpuengine_sim::EVENT_DOCS
            .iter()
            .map(|d| {
                Json::object()
                    .with("kind", d.kind.name())
                    .with("subject", d.subject)
                    .with("other", d.other)
                    .with("fields", d.fields)
                    .with("meaning", d.meaning)
            })
            .collect();
        o.data = Json::object().with("topic", "events").with("kind", "events").with("events", kinds);
        o.text = format!("# Events\n\n{text}");
        return o;
    }
    if topic == "runtime" || topic == "rules" {
        let text = docs::semantics_markdown("##");
        o.data = Json::object().with("topic", "runtime").with("kind", "guide").with("text", text.as_str());
        o.text = format!("# Runtime rules in rwgpu {}\n{text}", rwgpuengine_core::ENGINE_VERSION);
        return o;
    }
    if topic == "formats" || topic == "format" {
        let text = docs::formats_body("##");
        o.data = Json::object().with("topic", "formats").with("kind", "guide").with("text", text.as_str());
        o.text = format!("# File formats in rwgpu {}\n{text}", rwgpuengine_core::ENGINE_VERSION);
        return o;
    }
    if topic == "codes" {
        let text = docs::codes_summary_markdown();
        let list: Vec<Json> = codes::ALL
            .iter()
            .map(|c| {
                Json::object()
                    .with("code", c.code)
                    .with("slug", c.slug)
                    .with("severity", c.severity.as_str())
                    .with("title", c.title)
            })
            .collect();
        o.data =
            Json::object().with("topic", "codes").with("kind", "guide").with("codes", list).with("text", text.as_str());
        o.text = text;
        return o;
    }
    if let Some(c) = codes::lookup(topic) {
        o.data = Json::object()
            .with("topic", c.code)
            .with("kind", "code")
            .with("slug", c.slug)
            .with("severity", c.severity.as_str())
            .with("title", c.title)
            .with("text", c.explain);
        o.line(format!("{} ({}, {}): {}\n\n{}", c.code, c.slug, c.severity.as_str(), c.title, c.explain));
        return o;
    }
    if let Some(spec) = schema::find_spec(topic) {
        let text = schema::spec_markdown(spec, "#");
        let fields: Vec<Json> = spec
            .fields
            .iter()
            .map(|f| {
                Json::object()
                    .with("key", f.name)
                    .with("type", f.ty.describe())
                    .with("required", f.required)
                    .with("default", f.default)
                    .with("doc", f.doc)
            })
            .collect();
        o.data = Json::object()
            .with("topic", spec.id)
            .with("kind", "format")
            .with("title", spec.title)
            .with("doc", spec.doc)
            .with("fields", fields)
            .with("text", text.as_str());
        o.text = text;
        return o;
    }
    if let Some(c) = args::find(topic) {
        o.data = Json::object().with("topic", c.name).with("kind", "command").with("command", args::command_json(c));
        o.text = args::command_text(c);
        return o;
    }
    let candidates: Vec<&str> = ["limits", "events", "runtime", "formats", "codes"]
        .into_iter()
        .chain(codes::ALL.iter().map(|c| c.slug))
        .chain(schema::ALL_SPECS.iter().map(|s| s.id))
        .chain(COMMANDS.iter().map(|c| c.name))
        .collect();
    let hint = did_you_mean(topic, candidates).unwrap_or_else(|| {
        "try a guide like runtime, a code like E0201, a component like sprite, or a command like shot".into()
    });
    Outcome::usage(args::bad_arg(format!("nothing to explain for `{topic}`"), Some(hint)))
}

/// `rwgpu explain` with no topic: everything that can be explained.
fn explain_topics() -> Outcome {
    let guides: &[(&str, &str)] = &[
        ("limits", "what this version cannot do, workarounds, and every load/step limit"),
        ("events", "event kinds: subject, other party, fields"),
        (
            "runtime",
            "frames, coordinates, camera, step order, shapes, models, look, districts, traffic, bodies, signals, drawing",
        ),
        ("formats", "all TOML file format tables and runtime rules together"),
        ("codes", "table of every diagnostic code (E.... / W....)"),
    ];
    let mut o = Outcome::new(true);
    o.line("rwgpu explain <TOPIC> — guides:\n");
    for (name, summary) in guides {
        o.line(format!("  {name:<18} {summary}"));
    }
    o.line("\nFile formats and components:");
    for s in schema::ALL_SPECS {
        o.line(format!("  {:<18} {}", s.id, s.title));
    }
    o.line("\nDiagnostic codes:");
    for c in codes::ALL {
        o.line(format!("  {}  {:<22} {}", c.code, c.slug, c.title));
    }
    o.line("\nCommands:");
    for c in COMMANDS {
        o.line(format!("  {:<18} {}", c.name, c.summary));
    }
    o.data = Json::object()
        .with(
            "guides",
            guides
                .iter()
                .map(|(topic, summary)| Json::object().with("topic", *topic).with("summary", *summary))
                .collect::<Vec<_>>(),
        )
        .with(
            "formats",
            schema::ALL_SPECS
                .iter()
                .map(|s| Json::object().with("topic", s.id).with("title", s.title))
                .collect::<Vec<_>>(),
        )
        .with(
            "codes",
            codes::ALL
                .iter()
                .map(|c| Json::object().with("topic", c.code).with("slug", c.slug).with("title", c.title))
                .collect::<Vec<_>>(),
        )
        .with("commands", COMMANDS.iter().map(|c| Json::from(c.name)).collect::<Vec<_>>());
    o
}

pub fn schema_cmd(p: &Parsed) -> Outcome {
    let kinds: Vec<&str> = schema::FILE_SPECS.iter().map(|s| s.id).collect();
    if let Some(dir) = p.value("--out") {
        let mut o = Outcome::new(true);
        let mut written = Vec::new();
        for s in schema::FILE_SPECS {
            let path = Path::new(dir).join(format!("{}.schema.json", s.id));
            tri!(write_file(&path, (schema::json_schema(s).to_pretty() + "\n").as_bytes()));
            o.line(format!("wrote {}", display_path(&path)));
            written.push(Json::from(display_path(&path)));
        }
        o.data = Json::object().with("written", written);
        return o;
    }
    let Some(kind) = p.positional(0) else {
        let mut o = Outcome::new(true);
        o.data = Json::object().with("kinds", kinds.iter().map(|k| Json::from(*k)).collect::<Vec<_>>());
        o.line(format!("schemas: {}  (rwgpu schema <kind>, or --out DIR for all)", kinds.join(", ")));
        return o;
    };
    match schema::FILE_SPECS.iter().find(|s| s.id == kind) {
        Some(s) => {
            let mut o = Outcome::new(true);
            let j = schema::json_schema(s);
            o.text = j.to_pretty() + "\n";
            o.data = Json::object().with("kind", kind).with("schema", j);
            o
        }
        None => Outcome::usage(args::bad_arg(
            format!("unknown schema `{kind}`"),
            Some(did_you_mean(kind, kinds.iter().copied()).unwrap_or_else(|| format!("kinds: {}", kinds.join(", ")))),
        )),
    }
}

/// Files of the generated reference: (relative path, contents).
pub fn reference_files() -> Vec<(String, String)> {
    let mut files = vec![
        ("cli.md".to_string(), docs::cli_markdown()),
        ("formats.md".to_string(), docs::formats_markdown()),
        ("errors.md".to_string(), docs::errors_markdown()),
    ];
    for s in schema::FILE_SPECS {
        files.push((format!("schemas/{}.schema.json", s.id), schema::json_schema(s).to_pretty() + "\n"));
    }
    files
}

pub fn docs_cmd(p: &Parsed) -> Outcome {
    let mut o = Outcome::new(true);
    if p.has("--agents") {
        let text = docs::project_agents_md("my-game");
        o.data = Json::object().with("agents_md", text.as_str());
        o.text = text;
        return o;
    }
    if let Some(dir) = p.value("--out") {
        let mut written = Vec::new();
        for (rel, text) in reference_files() {
            let path = Path::new(dir).join(&rel);
            tri!(write_file(&path, text.as_bytes()));
            written.push(Json::from(display_path(&path)));
            o.line(format!("wrote {}", display_path(&path)));
        }
        o.data = Json::object().with("written", written);
        return o;
    }
    let text = format!("{}\n{}\n{}", docs::cli_markdown(), docs::formats_markdown(), docs::errors_markdown());
    o.data = Json::object().with("markdown", text.as_str());
    o.text = text;
    o
}

// ---------------------------------------------------------------------------
// play

/// The native player's program name. It lives in the players' half
/// (`players/rwgpuengine_player`); `rwgpu` never links it.
pub const PLAYER: &str = "rwgpu-player";

/// Where `rwgpu play` looks for the player, in order: the folder `rwgpu`
/// itself is in, then each folder on `PATH`.
pub fn player_places() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.canonicalize().ok().or(Some(exe)))
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .into_iter()
        .collect();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path).filter(|d| !d.as_os_str().is_empty()));
    }
    dirs
}

/// The player program in the first of `dirs` that has one.
pub fn find_player(dirs: &[PathBuf]) -> Option<PathBuf> {
    let file = format!("{PLAYER}{}", std::env::consts::EXE_SUFFIX);
    dirs.iter().map(|d| d.join(&file)).find(|p| p.is_file())
}

/// `rwgpu play`: run the native player with the same arguments. It prints
/// its own result (text or `--json`), so on success there is nothing left to
/// print and the player's exit code is returned. `args` are the words after
/// `play`, already checked against the command's flags.
pub fn play(args: &[String]) -> Result<i32, Outcome> {
    let places = player_places();
    let Some(player) = find_player(&places) else {
        let looked: Vec<String> = places.iter().take(4).map(|d| display_path(d)).collect();
        let more = places.len().saturating_sub(looked.len());
        let d = Diagnostic::new(
            &codes::PLAYER_NOT_FOUND,
            format!("the native player `{PLAYER}` is not installed (rwgpu itself never needs a GPU)"),
        )
        .hint("build it from a clone of the rwgpuengine repository: `cargo install --locked --path players/rwgpuengine_player`")
        .note(format!(
            "looked next to rwgpu, then on PATH: {}{}",
            looked.join(", "),
            if more > 0 { format!(" and {more} more") } else { String::new() }
        ));
        return Err(Outcome::failed(vec![d]));
    };
    match std::process::Command::new(&player).args(args).status() {
        Ok(status) => Ok(status.code().unwrap_or(crate::out::EXIT_FAILED)),
        Err(e) => Err(Outcome::failed(vec![io_err(&player.display().to_string(), &e)])),
    }
}

pub fn help(p: &Parsed) -> Outcome {
    let mut o = Outcome::new(true);
    match p.positional(0) {
        None => {
            o.text = args::overview_text();
            o.data = Json::object()
                .with("version", rwgpuengine_core::ENGINE_VERSION)
                .with("commands", COMMANDS.iter().map(args::command_json).collect::<Vec<_>>());
        }
        Some(name) => match args::find(name) {
            Some(c) => {
                o.text = args::command_text(c);
                o.data = Json::object().with("command", args::command_json(c));
            }
            None => {
                let hint = did_you_mean(name, COMMANDS.iter().map(|c| c.name));
                return Outcome::usage(args::bad_arg(format!("unknown command `{name}`"), hint));
            }
        },
    }
    o
}

pub fn version() -> Outcome {
    let v = rwgpuengine_core::ENGINE_VERSION;
    let (major, minor, patch) = rwgpuengine_core::parse_engine_version(v).unwrap_or((0, 0, Some(0)));
    let patch = patch.unwrap_or(0);
    let templates: Vec<Json> = templates::ALL.iter().map(|t| Json::from(t.name)).collect();
    let players = Json::object()
        .with("native", find_player(&player_places()).is_some())
        .with("webgpu", crate::web::has_installed(crate::web::Kind::Webgpu, templates::DEFAULT))
        .with("cpu_web", crate::web::has_installed(crate::web::Kind::Cpu, "grid-builder"))
        .with("cpu_web_city_builder", crate::web::has_installed(crate::web::Kind::Cpu, "city-builder"))
        .with("cpu_web_open_world", crate::web::has_installed(crate::web::Kind::Cpu, "open-world"));
    let mut o = Outcome::new(true);
    o.line(format!("rwgpu {v}"));
    o.data = Json::object()
        .with("version", v)
        .with("major", major as i64)
        .with("minor", minor as i64)
        .with("patch", patch as i64)
        .with("tag", format!("v{v}"))
        .with("repository", rwgpuengine_core::REPOSITORY)
        .with("platform", rwgpuengine_core::platform_slug())
        .with("os", std::env::consts::OS)
        .with("arch", std::env::consts::ARCH)
        .with("json_format", rwgpuengine_core::JSON_FORMAT_VERSION as i64)
        .with("release_notes_format", rwgpuengine_core::RELEASE_NOTES_FORMAT_VERSION as i64)
        .with("templates", templates)
        .with("players", players)
        .with("diagnostic_codes", codes::ALL.len());
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_previews_do_not_mask_a_full_frame_mismatch() {
        let path = std::env::temp_dir().join(format!("rwgpu-compact-{}.png", std::process::id()));
        let actual = Image { width: 1, height: 1, rgba: vec![10, 20, 30, 255] };
        std::fs::write(&path, image::encode_reference(1, 1, &actual.rgba, Some("2x2 first")).unwrap()).unwrap();
        let hints = CompareHints { create: "create".into(), update: "refresh".into(), investigate: "look".into() };
        let compare = |id: &str| compare_with(&actual, &path, &path.with_extension("diff.png"), 0, &hints, Some(id)).1;
        assert!(compare("2x2 first").is_empty());
        assert_eq!(compare("2x2 second")[0].code, "E0402");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn rwgpu_play_finds_the_player_in_the_first_place_that_has_it() {
        let base = std::env::temp_dir().join(format!("rwgpu-find-player-{}", std::process::id()));
        let (empty, first, second) = (base.join("empty"), base.join("first"), base.join("second"));
        let file = format!("{PLAYER}{}", std::env::consts::EXE_SUFFIX);
        for d in [&empty, &first, &second] {
            std::fs::create_dir_all(d).unwrap();
        }
        // A folder named like the program is not the program.
        std::fs::create_dir_all(empty.join(&file)).unwrap();
        assert_eq!(find_player(std::slice::from_ref(&empty)), None);
        std::fs::write(first.join(&file), b"").unwrap();
        std::fs::write(second.join(&file), b"").unwrap();
        let dirs = [empty.clone(), first.clone(), second.clone()];
        assert_eq!(find_player(&dirs), Some(first.join(&file)));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_folder_rwgpu_is_in_comes_before_path() {
        let places = player_places();
        let exe = std::env::current_exe().unwrap();
        let exe = exe.canonicalize().unwrap_or(exe);
        assert_eq!(places.first().map(PathBuf::as_path), exe.parent());
    }

    #[test]
    fn inspect_district_shows_streets_lots_posts_lanes_and_crossings_in_text_and_json() {
        let base = std::env::temp_dir().join(format!("rwgpu-inspect-district-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("scenes")).unwrap();
        std::fs::write(base.join("rwgpu.toml"), "[project]\nname = \"port\"\ntemplate = \"open-world\"\n").unwrap();
        std::fs::write(
            base.join("scenes/main.toml"),
            r#"
[scene]
name = "port"

[district]
name = "Old Port"
seed = 3
blocks = [2, 1]
block = [25.6, 25.6]
street = 14.0
pavement = 3.0
streets = ["North Wall", "Quay Road", "West Gate", "Mid Lane", "East Pier"]

[[zone]]
kind = "shops"
from = [0, 0]
to = [0, 0]

[[zone]]
kind = "rowhouses"
from = [1, 0]
to = [1, 0]
"#,
        )
        .unwrap();
        let path_s = base.to_string_lossy().into_owned();
        let parsed = args::parse(&["inspect".into(), path_s.clone(), "--district".into()]).unwrap();
        let out = inspect(&parsed, &rwgpuengine_runtime::Game::data_only);
        assert!(out.ok, "inspect --district failed: {:?}", out.diagnostics);
        // Text includes every section and street name in E-W then N-S order.
        for needle in [
            "district \"Old Port\"",
            "ew[0] y=0.0    North Wall",
            "ew[1] y=39.6   Quay Road",
            "ns[0] x=0.0    West Gate",
            "ns[1] x=39.6   Mid Lane",
            "ns[2] x=79.2   East Pier",
            "lots (",
            "door [",
            "shops",
            "rowhouses",
            "posts (",
            "lanes (",
            "crossings (",
        ] {
            assert!(out.text.contains(needle), "missing `{needle}` in:\n{}", out.text);
        }
        // JSON has full structured arrays for streets, lots, posts, lanes and crossings.
        let dist = out.data.get("district").expect("district JSON present");
        let streets = dist.get("streets").and_then(Json::as_array).unwrap();
        assert_eq!(streets.len(), 5, "2 E-W + 3 N-S streets");
        assert_eq!(streets[0].get("name").and_then(Json::as_str), Some("North Wall"));
        assert_eq!(streets[1].get("name").and_then(Json::as_str), Some("Quay Road"));
        assert_eq!(streets[2].get("name").and_then(Json::as_str), Some("West Gate"));
        assert_eq!(streets[4].get("name").and_then(Json::as_str), Some("East Pier"));
        let lots = dist.get("lots").and_then(Json::as_array).unwrap();
        assert!(!lots.is_empty());
        assert!(lots[0].get("door").and_then(Json::as_array).is_some_and(|a| a.len() == 2));
        assert!(lots[0].get("zone").and_then(Json::as_str).is_some());
        assert!(!dist.get("posts").and_then(Json::as_array).unwrap().is_empty());
        assert!(!dist.get("lanes").and_then(Json::as_array).unwrap().is_empty());
        assert!(!dist.get("crossings").and_then(Json::as_array).unwrap().is_empty());

        // Plain `rwgpu inspect` (without --district) shows summary + street names and still includes full JSON.
        let plain = args::parse(&["inspect".into(), path_s]).unwrap();
        let plain_out = inspect(&plain, &rwgpuengine_runtime::Game::data_only);
        assert!(plain_out.ok);
        assert!(plain_out.text.contains("district \"Old Port\""));
        assert!(plain_out.text.contains("North Wall"));
        assert!(plain_out.text.contains("pass --district"));
        assert!(plain_out.data.get("district").is_some());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_native_flag_skips_wasm_comparison() {
        struct Noop;
        impl rwgpuengine_sim::System for Noop {
            const NAME: &'static str = "noop";
            const RUNS: rwgpuengine_sim::Phase = rwgpuengine_sim::Phase::AfterInput;
            fn step(&self, _: &mut rwgpuengine_sim::Step<'_>) {}
        }
        let base = std::env::temp_dir().join(format!("rwgpu-test-native-flag-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("scenes")).unwrap();
        std::fs::create_dir_all(base.join("tests")).unwrap();
        std::fs::write(base.join("rwgpu.toml"), "[project]\nname = \"n\"\n").unwrap();
        std::fs::write(base.join("scenes/main.toml"), "[scene]\nname = \"n\"\nsystems = [\"noop\"]\n").unwrap();
        std::fs::write(base.join("tests/smoke.toml"), "[test]\nscene = \"scenes/main.toml\"\nframes = 2\n").unwrap();

        let path_s = base.to_string_lossy().into_owned();
        let parsed = args::parse(&["test".into(), path_s, "--native".into(), "--json".into()]).unwrap();
        let out = test(&parsed, &|| rwgpuengine_runtime::Game::data_only().system(Noop));
        assert!(out.ok, "test --native failed: {:?}", out.diagnostics);
        assert_eq!(out.data.get("passed").and_then(Json::as_f64), Some(1.0));
        assert!(out.data.get("wasm32").is_none(), "--native must skip the wasm32 target comparison");

        let help = args::command_text(args::find("test").unwrap());
        assert!(help.contains("--native"), "help for `test` must document --native");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn version_json_reports_app_fields() {
        let out = version();
        assert!(out.ok);
        let v = rwgpuengine_core::ENGINE_VERSION;
        assert_eq!(out.text.trim(), format!("rwgpu {v}"));
        assert_eq!(out.data.get("version").and_then(Json::as_str), Some(v));
        assert_eq!(out.data.get("tag").and_then(Json::as_str), Some(format!("v{v}").as_str()));
        assert_eq!(out.data.get("repository").and_then(Json::as_str), Some(rwgpuengine_core::REPOSITORY));
        assert_eq!(out.data.get("platform").and_then(Json::as_str), Some(rwgpuengine_core::platform_slug().as_str()));
        assert_eq!(out.data.get("os").and_then(Json::as_str), Some(std::env::consts::OS));
        assert_eq!(out.data.get("arch").and_then(Json::as_str), Some(std::env::consts::ARCH));
        assert_eq!(
            out.data.get("json_format").and_then(Json::as_f64),
            Some(rwgpuengine_core::JSON_FORMAT_VERSION as f64)
        );
        assert_eq!(
            out.data.get("release_notes_format").and_then(Json::as_f64),
            Some(rwgpuengine_core::RELEASE_NOTES_FORMAT_VERSION as f64)
        );
        assert!(out.data.get("major").and_then(Json::as_f64).is_some());
        assert!(out.data.get("minor").and_then(Json::as_f64).is_some());
        assert!(out.data.get("patch").and_then(Json::as_f64).is_some());
        assert!(out.data.pointer("templates/0").and_then(Json::as_str).is_some());
        assert!(out.data.pointer("players/native").and_then(Json::as_bool).is_some());
        assert!(out.data.pointer("players/webgpu").and_then(Json::as_bool).is_some());
        assert!(out.data.pointer("players/cpu_web").and_then(Json::as_bool).is_some());
        assert!(out.data.pointer("players/cpu_web_open_world").and_then(Json::as_bool).is_some());
    }

    #[test]
    fn inspect_network_prints_nodes_edges_lanes_and_components_in_text_and_json() {
        let base = std::env::temp_dir().join(format!("rwgpu-inspect-network-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("scenes")).unwrap();
        std::fs::create_dir_all(base.join("prefabs")).unwrap();
        std::fs::write(base.join("rwgpu.toml"), "[project]\nname = \"moor\"\n").unwrap();
        std::fs::write(base.join("prefabs/street.toml"), "tile = { color = \"#555\" }\nroad = { speed = 50 }\n")
            .unwrap();
        std::fs::write(base.join("prefabs/avenue.toml"), "tile = { color = \"#333\" }\nroad = { speed = 75 }\n")
            .unwrap();
        std::fs::write(
            base.join("scenes/main.toml"),
            r#"
[scene]
name = "moor"
cell = 8.0

[ground]
size = [12, 12]

[[entity]]
prefab = "avenue"
cells = [[1, 3], [2, 3], [3, 3], [4, 3], [5, 3]]

[[entity]]
prefab = "street"
cells = [[3, 1], [3, 2], [3, 4], [3, 5]]

[[entity]]
prefab = "street"
cells = [[9, 1], [9, 2], [9, 3]]
"#,
        )
        .unwrap();
        let path_s = base.to_string_lossy().into_owned();
        let parsed = args::parse(&["inspect".into(), path_s.clone(), "--network".into()]).unwrap();
        let out = inspect(&parsed, &rwgpuengine_runtime::Game::data_only);
        assert!(out.ok, "inspect --network failed: {:?}", out.diagnostics);
        for needle in [
            "network: 12 road cells (8.0 m/cell), 7 nodes (1 lights), 5 edges, 10 lanes, 2 component(s)",
            "components (2):",
            "nodes (7):",
            "cell [3, 3]",
            "signal",
            "edges (5):",
            "75 km/h",
            "50 km/h",
            "lanes (10):",
            "key=(3, 3, +x)",
        ] {
            assert!(out.text.contains(needle), "missing `{needle}` in:\n{}", out.text);
        }
        let net = out.data.get("network").expect("network JSON present");
        assert_eq!(net.get("road_cells").and_then(Json::as_i64), Some(12));
        assert_eq!(net.get("node_count").and_then(Json::as_i64), Some(7));
        assert_eq!(net.get("signal_count").and_then(Json::as_i64), Some(1));
        assert_eq!(net.get("edge_count").and_then(Json::as_i64), Some(5));
        assert_eq!(net.get("lane_count").and_then(Json::as_i64), Some(10));
        assert_eq!(net.get("component_count").and_then(Json::as_i64), Some(2));
        assert_eq!(net.get("components").and_then(Json::as_array).map(|a| a.len()), Some(2));

        // `explain prefab.road` resolves to PREFAB_ROAD while `explain road` stays `[[road]]`.
        let ex_pr = explain(&args::parse(&["explain".into(), "prefab.road".into()]).unwrap());
        assert!(ex_pr.ok, "explain prefab.road failed: {:?}", ex_pr.diagnostics);
        assert!(ex_pr.text.contains("speed"));
        let ex_r = explain(&args::parse(&["explain".into(), "road".into()]).unwrap());
        assert!(ex_r.ok);
        assert!(ex_r.text.contains("[[road]]"));

        // `inspect --route` accepts both `:` and `->` separators and prints legs in text & JSON.
        let r_colon = inspect(
            &args::parse(&["inspect".into(), path_s.clone(), "--route".into(), "1,3:5,3".into()]).unwrap(),
            &rwgpuengine_runtime::Game::data_only,
        );
        assert!(r_colon.ok, "inspect --route failed: {:?}", r_colon.diagnostics);
        assert!(r_colon.text.contains("route "), "missing route line:\n{}", r_colon.text);
        assert!(r_colon.text.contains("75 km/h"), "missing speed:\n{}", r_colon.text);
        assert_eq!(r_colon.data.pointer("route/found").and_then(Json::as_bool), Some(true));
        assert_eq!(r_colon.data.pointer("route/cells").and_then(Json::as_i64), Some(4));
        assert_eq!(r_colon.data.pointer("route/lanes").and_then(Json::as_array).map(|a| a.len()), Some(2));

        let r_arrow = inspect(
            &args::parse(&["inspect".into(), path_s.clone(), "--route".into(), "1,3->3,5".into()]).unwrap(),
            &rwgpuengine_runtime::Game::data_only,
        );
        assert!(r_arrow.ok);
        assert_eq!(r_arrow.data.pointer("route/found").and_then(Json::as_bool), Some(true));
        assert_eq!(r_arrow.data.pointer("route/cells").and_then(Json::as_i64), Some(4));

        // Disconnected component returns found=false cleanly.
        let r_disc = inspect(
            &args::parse(&["inspect".into(), path_s.clone(), "--route".into(), "1,3:9,1".into()]).unwrap(),
            &rwgpuengine_runtime::Game::data_only,
        );
        assert!(r_disc.ok);
        assert_eq!(r_disc.data.pointer("route/found").and_then(Json::as_bool), Some(false));
        assert!(r_disc.text.contains("none ("), "missing no-route text:\n{}", r_disc.text);

        // Malformed --route is a usage error.
        let r_bad = inspect(
            &args::parse(&["inspect".into(), path_s, "--route".into(), "bad".into()]).unwrap(),
            &rwgpuengine_runtime::Game::data_only,
        );
        assert!(!r_bad.ok);

        let _ = std::fs::remove_dir_all(&base);
    }
}
