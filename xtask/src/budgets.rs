//! budgets.toml: the numbers the build is held to (ADR 0033).
//!
//! A row is a measurement the gates know how to make ([`ROWS`]). The
//! engine's rows, `[engine.SECTION]`, measure what every template shares and
//! hold for every template. A template's rows are its own table,
//! `[template.NAME.SECTION]`, and hold for that template only; a template
//! with no row for a measurement is not held to it. Nothing that [`ROWS`] does
//! not declare is read, and anything else is an error.
//!
//! A time row over its limit is measured again ([`timed`]): up to
//! [`ATTEMPTS`] in all, and it keeps the least. Noise on a shared machine
//! (GitHub's runners, another build on this one) only ever adds time; a real
//! regression is over in every attempt.

use rwgpuengine_core::diag::SourceFile;
use rwgpuengine_core::text::did_you_mean;
use rwgpuengine_data::node::{Node, NodeKind, parse_toml};
use rwgpuengine_data::template::TemplateDef;

/// Whose a row is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Home {
    /// Every template's: what they all share.
    Engine,
    /// Each template's own, in its table.
    Template,
}

/// The command that measures a row and holds the build to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gate {
    /// `cargo xtask repo-check`.
    Repo,
    /// `cargo xtask budgets`, part of `cargo xtask ci`.
    Ci,
    /// `cargo xtask gpu`.
    Gpu,
}

/// A measurement the gates make, and where its limit is written.
#[derive(Debug)]
pub struct Row {
    pub section: &'static str,
    pub key: &'static str,
    pub home: Home,
    pub gate: Gate,
    /// A time: its limits are for the reference machine and multiplied by
    /// RWGPU_TIME_BUDGET_SCALE, and it is measured again when over.
    pub time: bool,
    /// 0 is a limit here (zero proc macros), not "not enforced yet".
    pub zero_holds: bool,
}

impl Row {
    pub fn name(&self) -> String {
        format!("{}.{}", self.section, self.key)
    }

    /// The same row: its section and key name it.
    fn is(&self, other: &Row) -> bool {
        self.section == other.section && self.key == other.key
    }
}

const fn row(section: &'static str, key: &'static str, home: Home, gate: Gate, time: bool) -> Row {
    Row { section, key, home, gate, time, zero_holds: false }
}

/// Every row. Its section and key are where budgets.toml writes it.
pub static ROWS: &[Row] = &[
    row("repo", "file_bytes", Home::Engine, Gate::Repo, false),
    row("cli", "binary_bytes", Home::Engine, Gate::Ci, false),
    row("deps", "runtime_crates", Home::Engine, Gate::Ci, false),
    Row { zero_holds: true, ..row("deps", "proc_macro_crates", Home::Engine, Gate::Ci, false) },
    row("time", "incremental_rebuild_ms", Home::Engine, Gate::Ci, true),
    row("players", "crates", Home::Engine, Gate::Gpu, false),
    row("players", "proc_macro_crates", Home::Engine, Gate::Gpu, false),
    row("players", "clean_release_build_ms", Home::Engine, Gate::Gpu, true),
    row("players", "pixels_apart", Home::Engine, Gate::Gpu, false),
    row("web", "wasm_bytes", Home::Template, Gate::Ci, false),
    row("time", "smoke_chain_ms", Home::Template, Gate::Ci, true),
    row("time", "render_frame_us", Home::Template, Gate::Ci, true),
    row("time", "paint_frame_us", Home::Template, Gate::Ci, true),
    row("time", "reference_town_frame_us", Home::Template, Gate::Ci, true),
    row("time", "sim_step_us", Home::Template, Gate::Ci, true),
    row("time", "load_check_ms", Home::Template, Gate::Ci, true),
    row("time", "river_town_check_us", Home::Template, Gate::Ci, true),
    row("time", "river_town_step_us", Home::Template, Gate::Ci, true),
    row("time", "river_town_frame_us", Home::Template, Gate::Ci, true),
    row("tablet", "startup_ms", Home::Template, Gate::Ci, false),
    row("players", "gpu_frame_us", Home::Template, Gate::Gpu, true),
    row("players", "web_download_bytes", Home::Template, Gate::Gpu, false),
    row("players", "river_town_gpu_frame_us", Home::Template, Gate::Gpu, true),
    row("players", "river_town_folder_bytes", Home::Template, Gate::Gpu, false),
    // City builder (Q40).
    row("time", "larkmoor_step_us", Home::Template, Gate::Ci, true),
    row("time", "larkmoor_load_ms", Home::Template, Gate::Ci, true),
    row("time", "larkmoor_frame_ms", Home::Template, Gate::Ci, true),
    row("time", "city_step_us", Home::Template, Gate::Ci, true),
    row("time", "city_slowest_step_us", Home::Template, Gate::Ci, true),
    row("time", "route_us", Home::Template, Gate::Ci, true),
    row("time", "network_edit_us", Home::Template, Gate::Ci, true),
    row("players", "city_gpu_frame_us", Home::Template, Gate::Gpu, true),
    row("players", "larkmoor_gpu_frame_us", Home::Template, Gate::Gpu, true),
    row("players", "city_gpu_memory_bytes", Home::Template, Gate::Gpu, false),
    row("players", "larkmoor_folder_bytes", Home::Template, Gate::Gpu, false),
    // The open world's (ADR 0037, ADR 0044): Lantern Quarter load/step/reference
    // frame on the CPU, its GPU frame and memory, exported folder, and the look tolerance.
    row("time", "look_frame_ms", Home::Template, Gate::Ci, true),
    row("time", "lantern_quarter_load_ms", Home::Template, Gate::Ci, true),
    row("time", "lantern_quarter_step_us", Home::Template, Gate::Ci, true),
    row("players", "look_gpu_frame_us", Home::Template, Gate::Gpu, true),
    row("players", "look_gpu_memory_bytes", Home::Template, Gate::Gpu, false),
    row("players", "drive_gpu_memory_bytes", Home::Template, Gate::Gpu, false),
    row("players", "lantern_quarter_folder_bytes", Home::Template, Gate::Gpu, false),
    row("players", "look_structure_pixels_apart", Home::Template, Gate::Gpu, false),
    row("players", "look_far_ppm", Home::Template, Gate::Gpu, false),
    row("players", "look_mean_milli", Home::Template, Gate::Gpu, false),
];

/// The row `name` (`section.key`). Every name xtask uses is declared.
pub fn row_named(name: &str) -> &'static Row {
    ROWS.iter().find(|r| r.name() == name).unwrap_or_else(|| panic!("budget row `{name}` is not in ROWS"))
}

/// Attempts at a time row, the first included, before it is over for good.
pub const ATTEMPTS: usize = 3;

/// budgets.toml, read and checked.
#[derive(Debug)]
pub struct Budgets {
    engine: Vec<(&'static Row, i64)>,
    templates: Vec<(String, Vec<(&'static Row, i64)>)>,
    /// RWGPU_TIME_BUDGET_SCALE, at least 1.
    scale: i64,
}

impl Budgets {
    /// Read budgets.toml; `scale` multiplies every time limit. Errors are
    /// `file:line: what` lines.
    pub fn parse(src: &SourceFile, scale: i64) -> Result<Budgets, Vec<String>> {
        let at = |node_start: usize| format!("{}:{}", src.path, src.locate(node_start).0);
        let root = parse_toml(src).map_err(|d| vec![d.render_human()])?;
        let mut b = Budgets { engine: Vec::new(), templates: Vec::new(), scale: scale.max(1) };
        let mut problems = Vec::new();
        for top in &root.entries {
            match (top.key.as_str(), top.value.as_table()) {
                ("engine", Some(sections)) => {
                    b.engine = rows_of(sections, Home::Engine, "[engine.SECTION]", &at, &mut problems);
                }
                ("template", Some(templates)) => {
                    for t in &templates.entries {
                        let name_ok = !t.key.is_empty()
                            && t.key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
                        if !name_ok {
                            problems.push(format!(
                                "{}: `{}` is not a template's name (letters, digits, `-`, `_`)",
                                at(t.key_span.start),
                                t.key
                            ));
                            continue;
                        }
                        let Some(sections) = t.value.as_table() else {
                            problems.push(format!("{}: [template.{}] must be a table", at(t.key_span.start), t.key));
                            continue;
                        };
                        let rows = rows_of(sections, Home::Template, "[template.NAME.SECTION]", &at, &mut problems);
                        b.templates.push((t.key.clone(), rows));
                    }
                }
                _ => problems.push(format!(
                    "{}: unknown table `{}`; budgets.toml has [engine.SECTION] and [template.NAME.SECTION]",
                    at(top.key_span.start),
                    top.key
                )),
            }
        }
        for r in ROWS.iter().filter(|r| r.home == Home::Engine) {
            if !b.engine.iter().any(|(e, _)| e.is(r)) {
                problems.push(format!("{}: [engine.{}] `{}` is missing", src.path, r.section, r.key));
            }
        }
        if problems.is_empty() { Ok(b) } else { Err(problems) }
    }

    /// The names of the templates with a table, in the file's order.
    pub fn templates(&self) -> impl Iterator<Item = &str> {
        self.templates.iter().map(|(n, _)| n.as_str())
    }

    /// An engine row's limit, scaled if it is a time.
    pub fn engine(&self, name: &str) -> i64 {
        let r = row_named(name);
        assert_eq!(r.home, Home::Engine, "`{name}` is a template's row");
        let raw = self.engine.iter().find(|(e, _)| e.is(r)).map_or(0, |(_, v)| *v);
        self.scaled(r, raw)
    }

    /// What holds row `r` and its limit, scaled: `(None, limit)` for the
    /// engine, `(Some(template), limit)` for each template with the row.
    pub fn holders(&self, r: &'static Row) -> Vec<(Option<&str>, i64)> {
        let find = |rows: &[(&'static Row, i64)]| rows.iter().find(|(x, _)| x.is(r)).map(|(_, v)| *v);
        match r.home {
            Home::Engine => vec![(None, self.scaled(r, find(&self.engine).unwrap_or(0)))],
            Home::Template => self
                .templates
                .iter()
                .filter_map(|(name, rows)| Some((Some(name.as_str()), self.scaled(r, find(rows)?))))
                .collect(),
        }
    }

    /// The least limit anything holds `name` to, scaled; `None` when nothing
    /// enforces it.
    pub fn tightest(&self, name: &str) -> Option<i64> {
        let r = row_named(name);
        self.holders(r).into_iter().map(|(_, l)| l).filter(|l| *l > 0 || r.zero_holds).min()
    }

    fn scaled(&self, r: &Row, raw: i64) -> i64 {
        if r.time { raw * self.scale } else { raw }
    }

    /// The templates and the tables agree: each template names a table that
    /// exists, and each table is named by one template.
    pub fn check_templates(&self, templates: &[TemplateDef]) -> Vec<String> {
        let mut problems = Vec::new();
        for t in templates {
            if !self.templates().any(|n| n == t.budgets) {
                problems.push(format!(
                    "templates/{}/template.toml: `budgets = \"{}\"`, and budgets.toml has no [template.{}]",
                    t.name, t.budgets, t.budgets
                ));
            }
        }
        for name in self.templates() {
            let naming: Vec<&str> = templates.iter().filter(|t| t.budgets == name).map(|t| t.name.as_str()).collect();
            match naming.as_slice() {
                [_] => {}
                [] => problems.push(format!(
                    "budgets.toml: [template.{name}] is named by no template (the `budgets` key of \
                     templates/NAME/template.toml)"
                )),
                many => problems.push(format!(
                    "budgets.toml: [template.{name}] is named by {}; a template has its own",
                    many.join(" and ")
                )),
            }
        }
        problems
    }
}

/// The rows of one home under `sections` (`SECTION = { KEY = N }`).
fn rows_of(
    sections: &rwgpuengine_data::node::Table,
    home: Home,
    shape: &str,
    at: &dyn Fn(usize) -> String,
    problems: &mut Vec<String>,
) -> Vec<(&'static Row, i64)> {
    let mut out = Vec::new();
    for s in &sections.entries {
        let Some(keys) = s.value.as_table() else {
            problems.push(format!("{}: `{}` must be a table, written {shape}", at(s.key_span.start), s.key));
            continue;
        };
        for k in &keys.entries {
            let name = format!("{}.{}", s.key, k.key);
            let Some(r) = ROWS.iter().find(|r| r.section == s.key && r.key == k.key) else {
                let names: Vec<String> = ROWS.iter().filter(|r| r.home == home).map(Row::name).collect();
                let hint = did_you_mean(&name, names.iter().map(String::as_str))
                    .unwrap_or_else(|| format!("the rows here are {}", names.join(", ")));
                problems.push(format!("{}: no budget row is named `{name}`: {hint}", at(k.key_span.start)));
                continue;
            };
            if r.home != home {
                let place = if r.home == Home::Engine {
                    format!("[engine.{}]: it holds for every template", r.section)
                } else {
                    format!("[template.NAME.{}]: each template has its own", r.section)
                };
                problems.push(format!("{}: `{name}` is written under {place}", at(k.key_span.start)));
                continue;
            }
            match limit_of(&k.value) {
                Some(v) => out.push((r, v)),
                None => problems.push(format!(
                    "{}: `{name}` must be a whole number, 0 or more (0: not enforced yet)",
                    at(k.value.span.start)
                )),
            }
        }
    }
    out
}

fn limit_of(n: &Node) -> Option<i64> {
    match n.kind {
        NodeKind::Int(v) if v >= 0 => Some(v),
        _ => None,
    }
}

/// What the gate measured: for each row, under a label (the row's name, or
/// another for a second measurement held to the same limit), every attempt.
#[derive(Debug, Default)]
pub struct Measured {
    values: Vec<Value>,
}

#[derive(Debug)]
struct Value {
    row: &'static Row,
    label: String,
    attempts: Vec<i64>,
    /// False where this machine cannot measure it fairly (a software
    /// adapter's frame time): printed, not held.
    held: bool,
    /// A measurement of one template's own (its web module): held by that
    /// template's row only.
    only: Option<String>,
}

impl Measured {
    pub fn add(&mut self, name: &str, value: i64) {
        self.add_attempts(name, vec![value]);
    }

    /// A second measurement held to row `name`'s limit, shown as `label`.
    pub fn add_as(&mut self, name: &str, label: &str, value: i64) {
        let row = row_named(name);
        self.values.push(Value { row, label: label.to_string(), attempts: vec![value], held: true, only: None });
    }

    /// A measurement of `template`'s own, held by its row only.
    pub fn add_for(&mut self, template: &str, name: &str, value: i64) {
        let row = row_named(name);
        let only = Some(template.to_string());
        self.values.push(Value { row, label: row.name(), attempts: vec![value], held: true, only });
    }

    /// A time row and its attempts, as [`timed`] made them.
    pub fn add_attempts(&mut self, name: &str, attempts: Vec<i64>) {
        let row = row_named(name);
        self.values.push(Value { row, label: row.name(), attempts, held: true, only: None });
    }

    /// The rows `gate` measures that are not here: a row declared and never
    /// measured would hold nothing.
    pub fn unmeasured(&self, gate: Gate) -> Vec<String> {
        ROWS.iter().filter(|r| r.gate == gate && !self.values.iter().any(|v| v.row.is(r))).map(Row::name).collect()
    }

    /// A measurement printed beside its limits and not held to them.
    pub fn add_printed(&mut self, name: &str, value: i64) {
        let row = row_named(name);
        self.values.push(Value { row, label: row.name(), attempts: vec![value], held: false, only: None });
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Ok,
    Over,
    /// Its limit is 0, "not enforced yet", or nothing holds it.
    NotEnforced,
    /// Measured where it is not held (a software adapter's frame time).
    Printed,
}

/// One line of the report: a measurement against one holder's limit.
#[derive(Debug)]
pub struct Line {
    /// `engine`, or a template's name.
    pub who: String,
    pub label: String,
    pub measured: i64,
    pub attempts: Vec<i64>,
    pub limit: i64,
    pub status: Status,
}

/// Each measurement against each limit that holds it: once against the
/// engine's for an engine row, once against each template's own for a
/// template row. The engine first, then the templates in budgets.toml's order.
pub fn report(b: &Budgets, m: &Measured) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut whos: Vec<Option<&str>> = vec![None];
    whos.extend(b.templates().map(Some));
    for who in whos {
        for Value { row: r, label, attempts, held, only } in &m.values {
            let measured = attempts.iter().copied().min().unwrap_or(0);
            let mine = |h: &Option<&str>| only.as_deref().is_none_or(|t| *h == Some(t));
            for (holder, limit) in b.holders(r).into_iter().filter(|(h, _)| *h == who && mine(h)) {
                let status = if !held {
                    Status::Printed
                } else if limit == 0 && !r.zero_holds {
                    Status::NotEnforced
                } else if measured <= limit {
                    Status::Ok
                } else {
                    Status::Over
                };
                lines.push(Line {
                    who: holder.unwrap_or("engine").to_string(),
                    label: label.clone(),
                    measured,
                    attempts: attempts.clone(),
                    limit,
                    status,
                });
            }
        }
    }
    // A template's measurement that no template holds is shown, not judged.
    for Value { row: r, label, attempts, only, .. } in &m.values {
        let held_by = |h: &Option<&str>| only.as_deref().is_none_or(|t| *h == Some(t));
        if r.home == Home::Template && !b.holders(r).iter().any(|(h, _)| held_by(h)) {
            let measured = attempts.iter().copied().min().unwrap_or(0);
            lines.push(Line {
                who: "-".into(),
                label: label.clone(),
                measured,
                attempts: attempts.clone(),
                limit: 0,
                status: Status::NotEnforced,
            });
        }
    }
    lines
}

/// Print the report; an error that names every line over its limit.
pub fn print_and_check(lines: &[Line]) -> Result<(), String> {
    eprintln!("\n{:<14} {:<34} {:>12} {:>12}  status", "budget of", "row", "measured", "limit");
    let mut over = Vec::new();
    for l in lines {
        let mut status = match l.status {
            Status::Ok => "ok".to_string(),
            Status::Over => {
                over.push(format!("{} {}", l.who, l.label));
                "OVER".to_string()
            }
            Status::NotEnforced if l.who == "-" => "no template holds it".to_string(),
            Status::NotEnforced => "not enforced".to_string(),
            Status::Printed => "printed, not held on this machine".to_string(),
        };
        if l.attempts.len() > 1 {
            let all: Vec<String> = l.attempts.iter().map(i64::to_string).collect();
            status.push_str(&format!(" (least of {} attempts: {})", l.attempts.len(), all.join(", ")));
        }
        eprintln!("{:<14} {:<34} {:>12} {:>12}  {status}", l.who, l.label, l.measured, l.limit);
    }
    if over.is_empty() { Ok(()) } else { Err(format!("over budget: {}", over.join(", "))) }
}

/// Measure the time rows `names` with `measure`, which gives one number per
/// row; while one of them is over the least limit that holds it, measure them
/// all again, [`ATTEMPTS`] times at most. Every attempt is kept: a row's value
/// is the least ([`report`]).
pub fn timed(
    b: &Budgets,
    names: &[&str],
    mut measure: impl FnMut() -> Result<Vec<i64>, String>,
) -> Result<Vec<Vec<i64>>, String> {
    let mut attempts: Vec<Vec<i64>> = vec![Vec::new(); names.len()];
    for attempt in 1..=ATTEMPTS {
        let got = measure()?;
        if got.len() != names.len() {
            return Err(format!("expected {} numbers ({}), got {got:?}", names.len(), names.join(", ")));
        }
        for (a, v) in attempts.iter_mut().zip(&got) {
            a.push(*v);
        }
        let over: Vec<String> = names
            .iter()
            .zip(&attempts)
            .filter_map(|(name, a)| {
                assert!(row_named(name).time, "`{name}` is not a time row");
                let least = *a.iter().min()?;
                let limit = b.tightest(name)?;
                (least > limit).then(|| format!("{name} {least} > {limit}"))
            })
            .collect();
        if over.is_empty() {
            break;
        }
        if attempt < ATTEMPTS {
            eprintln!("over: {}; measuring again ({} of {ATTEMPTS})", over.join(", "), attempt + 1);
        }
    }
    Ok(attempts)
}

#[cfg(test)]
mod tests {
    use rwgpuengine_data::template::load_template;

    use super::*;

    const REAL: &str = include_str!("../../budgets.toml");

    fn budgets(text: &str, scale: i64) -> Result<Budgets, Vec<String>> {
        Budgets::parse(&SourceFile::new("budgets.toml", text), scale)
    }

    fn template(name: &str, budgets: &str) -> TemplateDef {
        let text = format!(
            "[template]\nname = \"{name}\"\nkind = \"A test\"\nparts = [\"grid\"]\nbudgets = \"{budgets}\"\n\
             reference_game = \"examples/iso_garden\"\n"
        );
        load_template("t.toml", &text).unwrap()
    }

    /// What the gate might measure: every grid builder number at its limit.
    fn at_the_grid_builders_limits(b: &Budgets) -> Measured {
        let mut m = Measured::default();
        for r in ROWS.iter().filter(|r| r.gate == Gate::Ci) {
            let limit = b.holders(r).iter().find(|(h, _)| matches!(*h, None | Some("grid-builder"))).map(|(_, l)| *l);
            m.add(&r.name(), limit.unwrap_or(0));
        }
        m
    }

    fn over(lines: &[Line]) -> Vec<String> {
        lines.iter().filter(|l| l.status == Status::Over).map(|l| format!("{} {}", l.who, l.label)).collect()
    }

    #[test]
    fn the_repositorys_budgets_read_and_agree_with_its_templates() {
        let b = budgets(REAL, 1).unwrap();
        assert_eq!(b.templates().collect::<Vec<_>>(), ["grid-builder", "open-world", "city-builder"]);
        assert_eq!(b.engine("cli.binary_bytes"), 3_000_000);
        assert_eq!(b.tightest("time.sim_step_us"), Some(2_000));
        assert_eq!(b.tightest("tablet.startup_ms"), None, "0 is not enforced yet");
        assert_eq!(b.tightest("deps.proc_macro_crates"), Some(0), "0 proc macros is the policy");
        let held: Vec<TemplateDef> = rwgpuengine_cli::templates::ALL.iter().map(|t| t.def().unwrap()).collect();
        assert!(b.check_templates(&held).is_empty(), "{:#?}", b.check_templates(&held));
        // Every row the gates measure has a home in the file.
        for r in ROWS {
            assert!(!b.holders(r).is_empty(), "{} is in no table of budgets.toml", r.name());
        }
        let scaled = budgets(REAL, 4).unwrap();
        assert_eq!(scaled.tightest("time.sim_step_us"), Some(8_000), "time rows are scaled");
        assert_eq!(scaled.tightest("web.wasm_bytes"), Some(800_000), "sizes are not");
    }

    /// A second template, here only, with its own numbers: the same
    /// measurements fail it on its own rows and nowhere else.
    #[test]
    fn a_second_template_fails_only_on_its_own_rows() {
        let text = format!(
            "{REAL}\n[template.tiny-test.web]\nwasm_bytes = 500_000\n[template.tiny-test.time]\nsim_step_us = 900\n\
             smoke_chain_ms = 9_000\n"
        );
        let b = budgets(&text, 1).unwrap();
        let both = [
            template("grid-builder", "grid-builder"),
            template("open-world", "open-world"),
            template("city-builder", "city-builder"),
            template("tiny-test", "tiny-test"),
        ];
        assert!(b.check_templates(&both).is_empty(), "{:#?}", b.check_templates(&both));

        // At the grid builder's limits: it passes; the second template is over
        // on its two smaller rows; its larger one and its missing ones are not.
        let measured = at_the_grid_builders_limits(&b);
        assert!(measured.unmeasured(Gate::Ci).is_empty());
        assert_eq!(measured.unmeasured(Gate::Repo), ["repo.file_bytes"]);
        let lines = report(&b, &measured);
        assert_eq!(over(&lines), ["tiny-test web.wasm_bytes", "tiny-test time.sim_step_us"]);
        let tiny: Vec<&str> = lines.iter().filter(|l| l.who == "tiny-test").map(|l| l.label.as_str()).collect();
        assert_eq!(tiny, ["web.wasm_bytes", "time.smoke_chain_ms", "time.sim_step_us"], "only its own rows");
        let err = print_and_check(&lines).unwrap_err();
        assert_eq!(err, "over budget: tiny-test web.wasm_bytes, tiny-test time.sim_step_us");

        // Over the grid builder's smoke chain, within the second template's.
        let mut m = Measured::default();
        m.add("time.smoke_chain_ms", 5_000);
        m.add("cli.binary_bytes", 2_418_416);
        let lines = report(&b, &m);
        assert_eq!(over(&lines), ["grid-builder time.smoke_chain_ms"]);
        assert_eq!(lines.len(), 3, "the engine's row once, the smoke chain once per template that holds it");
    }

    /// Each template's web module is its own (ADR 0037): measured for one
    /// template, held by that template's row and no other's.
    #[test]
    fn a_templates_own_measurement_is_held_by_its_row_only() {
        let b = budgets(REAL, 1).unwrap();
        let mut m = Measured::default();
        m.add_for("grid-builder", "web.wasm_bytes", 790_000);
        m.add_for("open-world", "web.wasm_bytes", 900_000);
        let lines = report(&b, &m);
        let seen: Vec<(&str, i64, i64)> = lines.iter().map(|l| (l.who.as_str(), l.measured, l.limit)).collect();
        assert_eq!(seen, [("grid-builder", 790_000, 800_000), ("open-world", 900_000, 1_000_000)]);
        assert!(over(&lines).is_empty());
        let mut m = Measured::default();
        m.add_for("grid-builder", "web.wasm_bytes", 900_000);
        assert_eq!(over(&report(&b, &m)), ["grid-builder web.wasm_bytes"]);
    }

    #[test]
    fn templates_and_tables_must_agree() {
        let text = format!("{REAL}\n[template.orphan.web]\nwasm_bytes = 1\n");
        let b = budgets(&text, 1).unwrap();
        let open = template("open-world", "open-world");
        let problems = b.check_templates(&[
            template("grid-builder", "grid-builder"),
            open.clone(),
            template("city-builder", "city-builder"),
            template("lost", "nowhere"),
        ]);
        assert_eq!(problems.len(), 2, "{problems:#?}");
        assert!(problems[0].contains("templates/lost/template.toml") && problems[0].contains("[template.nowhere]"));
        assert!(problems[1].contains("[template.orphan] is named by no template"));
        let twice = b.check_templates(&[
            template("grid-builder", "grid-builder"),
            open,
            template("city-builder", "city-builder"),
            template("copy", "grid-builder"),
        ]);
        assert!(twice.iter().any(|p| p.contains("named by grid-builder and copy")), "{twice:#?}");
    }

    #[test]
    fn a_key_no_row_declares_is_an_error_with_a_suggestion() {
        let errs = budgets(&REAL.replace("sim_step_us = 2_000", "sim_stp_us = 2_000"), 1).unwrap_err();
        assert_eq!(errs.len(), 1, "{errs:#?}");
        assert!(errs[0].starts_with("budgets.toml:"), "{}", errs[0]);
        assert!(errs[0].contains("no budget row is named `time.sim_stp_us`: did you mean `time.sim_step_us`?"));
        // A template's row under [engine], an engine row missing, a value that is no limit.
        let moved = REAL.replace("[engine.time]\n", "[engine.time]\nsim_step_us = 1\n");
        assert!(
            budgets(&moved, 1).unwrap_err()[0].contains("`time.sim_step_us` is written under [template.NAME.time]")
        );
        let missing = REAL.replace("binary_bytes = 3_000_000\n", "");
        assert_eq!(budgets(&missing, 1).unwrap_err(), ["budgets.toml: [engine.cli] `binary_bytes` is missing"]);
        let negative = REAL.replace("wasm_bytes = 800_000", "wasm_bytes = -1");
        assert!(budgets(&negative, 1).unwrap_err()[0].contains("must be a whole number"));
        let stray = format!("[time]\nsim_step_us = 1\n{REAL}");
        assert!(budgets(&stray, 1).unwrap_err()[0].contains("unknown table `time`"));
    }

    /// A time over its limit is measured again; it keeps the least of its
    /// attempts, so a slow moment passes and a regression does not.
    #[test]
    fn a_time_over_its_limit_is_measured_again() {
        let b = budgets(REAL, 4).unwrap();
        let rows = ["time.river_town_check_us", "time.river_town_step_us"];
        let run = |seq: &[[i64; 2]]| {
            let mut i = 0;
            let attempts = timed(&b, &rows, || {
                i += 1;
                Ok(seq[i - 1].to_vec())
            })
            .unwrap();
            let mut m = Measured::default();
            for (name, a) in rows.iter().zip(attempts) {
                m.add_attempts(name, a);
            }
            (i, over(&report(&b, &m)))
        };
        // The finding of 2026-11-30: 5,849 on the macOS runner, of 4,000 (1,000 × 4).
        assert_eq!(run(&[[2_000, 1_200]]), (1, vec![]), "within: measured once");
        assert_eq!(run(&[[2_000, 5_849], [2_100, 1_300]]), (2, vec![]), "a slow moment passes");
        let slow = [[2_000, 5_849], [2_000, 5_500], [2_000, 6_000]];
        assert_eq!(run(&slow), (3, vec!["grid-builder time.river_town_step_us".to_string()]), "a regression fails");
        let lines = {
            let mut m = Measured::default();
            m.add_attempts("time.river_town_step_us", vec![5_849, 5_500, 6_000]);
            report(&b, &m)
        };
        assert_eq!((lines[0].measured, lines[0].attempts.len()), (5_500, 3));
    }

    /// The GPU frame time rows follow the same three-attempt rule as CPU time
    /// rows: every attempt is kept, the least counts, and a regression over in
    /// all three attempts still fails.
    #[test]
    fn gpu_frame_time_rows_keep_the_least_and_record_every_attempt() {
        let b = budgets(REAL, 4).unwrap();
        for (row, want) in [
            ("players.look_gpu_frame_us", 16_000),
            ("players.gpu_frame_us", 16_000),
            ("players.river_town_gpu_frame_us", 8_000),
        ] {
            assert!(row_named(row).time, "{row} must be a time row");
            assert_eq!(b.tightest(row), Some(want), "{row} scaled by 4");
        }
        // PR 58 / 66 / 67 jitter on macOS runners: first attempt over 16,000, retry within.
        let mut m = Measured::default();
        m.add_attempts("players.look_gpu_frame_us", vec![21_291, 13_800]);
        m.add_attempts("players.gpu_frame_us", vec![16_500, 16_200, 7_803]);
        m.add_attempts("players.river_town_gpu_frame_us", vec![2_702]);
        let lines = report(&b, &m);
        assert!(over(&lines).is_empty(), "{lines:#?}");
        let look = lines.iter().find(|l| l.label == "players.look_gpu_frame_us").unwrap();
        assert_eq!((look.measured, look.attempts.as_slice()), (13_800, &[21_291, 13_800][..]));
        let town = lines.iter().find(|l| l.label == "players.gpu_frame_us").unwrap();
        assert_eq!((town.measured, town.attempts.as_slice()), (7_803, &[16_500, 16_200, 7_803][..]));

        // Real regression: all three attempts over 16,000 -> fails with the least reported.
        let mut m = Measured::default();
        m.add_attempts("players.look_gpu_frame_us", vec![16_437, 16_075, 17_100]);
        let lines = report(&b, &m);
        assert_eq!(over(&lines), ["open-world players.look_gpu_frame_us"]);
        assert_eq!((lines[0].measured, lines[0].attempts.as_slice()), (16_075, &[16_437, 16_075, 17_100][..]));
    }
}
