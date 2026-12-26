//! The project's state as data: `docs/project/plan.toml` (the tracks and pieces
//! of the plan) and `docs/project/questions.toml` (the questions for the owner
//! and the decisions made), read with the engine's own TOML reader.
//!
//! They are the one home of those facts. `cargo xtask docs` writes the pages
//! made from them (docs/roadmap.md, docs/open-questions.md, the status lines of
//! README.md, and docs/project/README.md from [`SPECS`]); `cargo xtask site`
//! shows them. [`load`] checks them: a key [`SPECS`] does not declare, a value
//! of the wrong kind, an id used twice, an id in `waits_for`, `blocks`,
//! `answers` or the plan's order that names nothing, a link that does not
//! resolve, and Markdown the renderer does not support.

use std::collections::BTreeSet;
use std::path::Path;

use rwgpuengine_core::diag::SourceFile;
use rwgpuengine_data::node::{Node, NodeKind, Table, parse_toml};

use crate::links::Repo;
use crate::md;

pub const PLAN: &str = "docs/project/plan.toml";
pub const QUESTIONS: &str = "docs/project/questions.toml";

/// What a value is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One line of Markdown.
    Line,
    /// Markdown, any length.
    Text,
    /// An id: letters, digits and `-`.
    Id,
    /// `YYYY-MM-DD`.
    Date,
    /// One of the words.
    Word(&'static [&'static str]),
    /// A link, relative to docs/, or an address with a scheme.
    Link,
    /// A list of links.
    Links,
    Bool,
}

impl Kind {
    fn describe(self) -> String {
        match self {
            Kind::Line => "one line of Markdown".into(),
            Kind::Text => "Markdown".into(),
            Kind::Id => "an id".into(),
            Kind::Date => "a date, `YYYY-MM-DD`".into(),
            Kind::Word(w) => format!("one of {}", w.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ")),
            Kind::Link => "a link, relative to docs/".into(),
            Kind::Links => "a list of links, relative to docs/".into(),
            Kind::Bool => "`true` or `false`".into(),
        }
    }
}

pub struct Field {
    pub key: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub about: &'static str,
}

const fn f(key: &'static str, kind: Kind, required: bool, about: &'static str) -> Field {
    Field { key, kind, required, about }
}

/// A table of one of the two files: `[name]`, or `[[name]]` when `many`.
pub struct Spec {
    pub file: &'static str,
    pub name: &'static str,
    pub many: bool,
    pub about: &'static str,
    pub fields: &'static [Field],
}

pub const PIECE_STATES: [&str; 5] = ["done", "active", "planned", "waiting", "ongoing"];
pub const QUESTION_STATES: [&str; 2] = ["waiting", "open"];
pub const DECIDERS: [&str; 4] = ["owner", "architect", "supervisor", "agent"];

/// Every key of the two files. Nothing else is read, and anything else is an error.
pub const SPECS: [Spec; 7] = [
    Spec {
        file: PLAN,
        name: "plan",
        many: false,
        about: "The page as a whole.",
        fields: &[
            f("title", Kind::Line, true, "The page's title."),
            f("intro", Kind::Text, true, "What the plan is and who proposes it, shown first."),
            f("effects_title", Kind::Line, false, "The heading of the table of `[[effect]]` rows."),
            f("order_note", Kind::Line, false, "A line above the order of work."),
        ],
    },
    Spec {
        file: PLAN,
        name: "track",
        many: true,
        about: "A track of work, in the order the plan shows them.",
        fields: &[
            f("id", Kind::Id, true, "A letter: what a piece's `track` names."),
            f("title", Kind::Line, true, "The heading of its section."),
            f("short", Kind::Line, true, "Its name in the drawing."),
            f("kind", Kind::Word(&["steps"]), false, "`steps`: the done steps of an earlier plan, shown as one table."),
            f("summary", Kind::Text, false, "Text under the heading, before its pieces."),
            f("note", Kind::Text, false, "Text after its pieces."),
        ],
    },
    Spec {
        file: PLAN,
        name: "effect",
        many: true,
        about: "What the owner's latest direction does to the plan: one row each.",
        fields: &[
            f("direction", Kind::Line, true, "The owner's direction."),
            f("effect", Kind::Line, true, "What it does to the plan."),
        ],
    },
    Spec {
        file: PLAN,
        name: "piece",
        many: true,
        about: "A piece of work. Its id is unique among pieces, questions and decisions.",
        fields: &[
            f("id", Kind::Id, true, "Its track's letter and a number."),
            f("track", Kind::Id, true, "The track it belongs to."),
            f("title", Kind::Line, true, "What it is, in a few words."),
            f("what", Kind::Line, false, "What it builds."),
            f("done_when", Kind::Line, false, "What must be true for it to be done."),
            f("runs_on", Kind::Line, false, "Which model or session builds it."),
            f(
                "waits_for",
                Kind::Line,
                false,
                "What it waits for. Every id in it (`Q20`, `E5`) must name a question, a decision or a piece.",
            ),
            f("state", Kind::Word(&PIECE_STATES), true, "Where it stands."),
            f("measured", Kind::Line, false, "What was measured when it was done."),
            f("done", Kind::Date, false, "The day it was done; required when `state` is `done`."),
            f("links", Kind::Links, false, "Its records: decisions, specs, experiments."),
            f("detail", Kind::Text, false, "A section of its own, `<id> in detail`."),
        ],
    },
    Spec {
        file: PLAN,
        name: "order",
        many: true,
        about: "The order of work, one numbered line each.",
        fields: &[f("text", Kind::Line, true, "The line. A piece's id in bold (`**E1**`) must name a piece.")],
    },
    Spec {
        file: QUESTIONS,
        name: "question",
        many: true,
        about: "A question for the owner, still open. Its id is unique among pieces, questions and decisions.",
        fields: &[
            f("id", Kind::Id, true, "`Q` and a number, never reused."),
            f(
                "state",
                Kind::Word(&QUESTION_STATES),
                true,
                "`waiting`: put to the owner now; `open`: decided with later work.",
            ),
            f("title", Kind::Line, true, "The question, in one line."),
            f("context", Kind::Text, false, "What the owner needs to know to answer."),
            f(
                "recommendation",
                Kind::Text,
                true,
                "What the maintainer recommends, and why. A bold first sentence is its short form.",
            ),
            f("blocks", Kind::Line, true, "What waits for the answer. Every id in it must name something."),
            f("record", Kind::Link, false, "The document it is about."),
        ],
    },
    Spec {
        file: QUESTIONS,
        name: "decision",
        many: true,
        about: "A decision made. Its id is the question's when it answers a whole question.",
        fields: &[
            f("id", Kind::Id, true, "Unique among pieces, questions and decisions."),
            f("date", Kind::Date, true, "The day it was decided."),
            f("by", Kind::Word(&DECIDERS), true, "Who decided."),
            f("decision", Kind::Text, true, "The decision, one paragraph."),
            f("record", Kind::Link, false, "Its record: an ADR, a spec, the vision."),
            f("answers", Kind::Id, false, "The question or decision it answers."),
            f("part", Kind::Bool, false, "`true` when it answers only part of `answers`."),
        ],
    },
];

#[derive(Debug, Clone, Default)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub short: String,
    pub steps: bool,
    pub summary: String,
    pub note: String,
}

#[derive(Debug, Clone, Default)]
pub struct Piece {
    pub id: String,
    pub track: String,
    pub title: String,
    pub what: String,
    pub done_when: String,
    pub runs_on: String,
    pub waits_for: String,
    pub state: String,
    pub measured: String,
    pub done: String,
    pub links: Vec<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct Question {
    pub id: String,
    pub state: String,
    pub title: String,
    pub context: String,
    pub recommendation: String,
    pub blocks: String,
    pub record: String,
}

#[derive(Debug, Clone, Default)]
pub struct Decision {
    pub id: String,
    pub date: String,
    pub by: String,
    pub decision: String,
    pub record: String,
    pub answers: String,
    pub part: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Project {
    pub title: String,
    pub intro: String,
    pub effects_title: String,
    pub order_note: String,
    pub tracks: Vec<Track>,
    pub effects: Vec<(String, String)>,
    pub pieces: Vec<Piece>,
    pub order: Vec<String>,
    pub questions: Vec<Question>,
    pub decisions: Vec<Decision>,
    /// The workspace's version, from Cargo.toml.
    pub version: String,
}

/// A problem in one of the files, at a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub file: String,
    pub line: usize,
    pub what: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.file, self.line, self.what)
    }
}

/// One table's values, read by its [`Spec`].
struct Row<'a> {
    src: &'a SourceFile,
    table: &'a Table,
    line: usize,
}

impl Row<'_> {
    fn s(&self, key: &str) -> String {
        self.table.str(key).map(|s| s.trim().to_string()).unwrap_or_default()
    }
    fn list(&self, key: &str) -> Vec<String> {
        self.table.array(key).unwrap_or_default().iter().filter_map(|n| n.as_str().map(String::from)).collect()
    }
}

/// Read and check the two files under `root`.
pub fn load(root: &Path) -> std::result::Result<(Project, Vec<Problem>), String> {
    let mut p = Project::default();
    let mut problems = Vec::new();
    let read = |rel: &str| -> std::result::Result<SourceFile, String> {
        let text = std::fs::read_to_string(root.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
        Ok(SourceFile::new(rel, text))
    };
    let plan_src = read(PLAN)?;
    let questions_src = read(QUESTIONS)?;
    for src in [&plan_src, &questions_src] {
        let table = match parse_toml(src) {
            Ok(t) => t,
            Err(d) => {
                let line = d.line.unwrap_or(1);
                problems.push(Problem { file: src.path.clone(), line, what: d.message.clone() });
                continue;
            }
        };
        read_file(src, &table, &mut p, &mut problems);
    }
    p.version = workspace_version(root).unwrap_or_default();
    Ok((p, problems))
}

fn workspace_version(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("Cargo.toml")).ok()?;
    let t = parse_toml(&SourceFile::new("Cargo.toml", text)).ok()?;
    t.table("workspace")?.table("package")?.str("version").map(String::from)
}

fn read_file(src: &SourceFile, table: &Table, p: &mut Project, problems: &mut Vec<Problem>) {
    let specs: Vec<&Spec> = SPECS.iter().filter(|s| s.file == src.path).collect();
    for e in &table.entries {
        let at = src.locate(e.key_span.start).0;
        let Some(spec) = specs.iter().find(|s| s.name == e.key) else {
            let known: Vec<String> = specs
                .iter()
                .map(|s| if s.many { format!("[[{}]]", s.name) } else { format!("[{}]", s.name) })
                .collect();
            problems.push(Problem {
                file: src.path.clone(),
                line: at,
                what: format!("unknown table `{}`; this file has {}", e.key, known.join(", ")),
            });
            continue;
        };
        let rows: Vec<&Node> = match (&e.value.kind, spec.many) {
            (NodeKind::Array(items), true) => items.iter().collect(),
            (NodeKind::Table(_), false) => vec![&e.value],
            _ => {
                let want = if spec.many { format!("[[{}]]", spec.name) } else { format!("[{}]", spec.name) };
                problems.push(Problem {
                    file: src.path.clone(),
                    line: at,
                    what: format!("`{}` must be written {want}", e.key),
                });
                continue;
            }
        };
        for node in rows {
            let Some(t) = node.as_table() else {
                problems.push(Problem {
                    file: src.path.clone(),
                    line: at,
                    what: format!("`{}` holds a value that is not a table", e.key),
                });
                continue;
            };
            let row = Row { src, table: t, line: src.locate(node.span.start).0 };
            check_row(spec, &row, problems);
            take_row(spec.name, &row, p);
        }
    }
    for spec in &specs {
        if !spec.many && !table.has(spec.name) {
            problems.push(Problem { file: src.path.clone(), line: 1, what: format!("`[{}]` is missing", spec.name) });
        }
    }
}

fn check_row(spec: &Spec, row: &Row, problems: &mut Vec<Problem>) {
    let file = row.src.path.clone();
    for e in &row.table.entries {
        let line = row.src.locate(e.key_span.start).0;
        let Some(field) = spec.fields.iter().find(|f| f.key == e.key) else {
            let known: Vec<&str> = spec.fields.iter().map(|f| f.key).collect();
            problems.push(Problem {
                file: file.clone(),
                line,
                what: format!("unknown key `{}` in [{}]; it has {}", e.key, spec.name, known.join(", ")),
            });
            continue;
        };
        let bad = |problems: &mut Vec<Problem>| {
            problems.push(Problem {
                file: file.clone(),
                line,
                what: format!("`{}` in [{}] must be {}", field.key, spec.name, field.kind.describe()),
            });
        };
        match field.kind {
            Kind::Bool => {
                if e.value.as_bool().is_none() {
                    bad(problems);
                }
            }
            Kind::Links => match e.value.as_array() {
                Some(items) if items.iter().all(|n| n.as_str().is_some()) => {}
                _ => bad(problems),
            },
            kind => {
                let Some(s) = e.value.as_str() else {
                    bad(problems);
                    continue;
                };
                let s = s.trim();
                let ok = match kind {
                    Kind::Line => !s.contains('\n'),
                    Kind::Id => !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
                    Kind::Date => is_date(s),
                    Kind::Word(words) => words.contains(&s),
                    Kind::Link => !s.is_empty() && !s.contains(char::is_whitespace),
                    _ => true,
                };
                if !ok {
                    bad(problems);
                }
                if s.is_empty() && field.required {
                    problems.push(Problem {
                        file: file.clone(),
                        line,
                        what: format!("`{}` in [{}] is empty", field.key, spec.name),
                    });
                }
            }
        }
    }
    for field in spec.fields.iter().filter(|f| f.required) {
        if !row.table.has(field.key) {
            problems.push(Problem {
                file: file.clone(),
                line: row.line,
                what: format!("[{}] has no `{}` ({})", spec.name, field.key, field.about),
            });
        }
    }
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && (1..=12).contains(&s[5..7].parse::<u32>().unwrap_or(0))
        && (1..=31).contains(&s[8..10].parse::<u32>().unwrap_or(0))
}

fn take_row(name: &str, r: &Row, p: &mut Project) {
    match name {
        "plan" => {
            p.title = r.s("title");
            p.intro = r.s("intro");
            p.effects_title = r.s("effects_title");
            p.order_note = r.s("order_note");
        }
        "track" => p.tracks.push(Track {
            id: r.s("id"),
            title: r.s("title"),
            short: r.s("short"),
            steps: r.s("kind") == "steps",
            summary: r.s("summary"),
            note: r.s("note"),
        }),
        "effect" => p.effects.push((r.s("direction"), r.s("effect"))),
        "piece" => p.pieces.push(Piece {
            id: r.s("id"),
            track: r.s("track"),
            title: r.s("title"),
            what: r.s("what"),
            done_when: r.s("done_when"),
            runs_on: r.s("runs_on"),
            waits_for: r.s("waits_for"),
            state: r.s("state"),
            measured: r.s("measured"),
            done: r.s("done"),
            links: r.list("links"),
            detail: r.s("detail"),
        }),
        "order" => p.order.push(r.s("text")),
        "question" => p.questions.push(Question {
            id: r.s("id"),
            state: r.s("state"),
            title: r.s("title"),
            context: r.s("context"),
            recommendation: r.s("recommendation"),
            blocks: r.s("blocks"),
            record: r.s("record"),
        }),
        "decision" => p.decisions.push(Decision {
            id: r.s("id"),
            date: r.s("date"),
            by: r.s("by"),
            decision: r.s("decision"),
            record: r.s("record"),
            answers: r.s("answers"),
            part: r.table.bool("part").unwrap_or(false),
        }),
        _ => {}
    }
}

/// The ids written in a line of text: `Q` and up to three digits, or a track's
/// letter and up to two digits (so `E0209`, a diagnostic code, is not one).
pub fn ids_in(text: &str, letters: &[char]) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let start_ok = i == 0 || !chars[i - 1].is_alphanumeric();
        if start_ok && (c == 'Q' || letters.contains(&c)) {
            let digits = chars[i + 1..].iter().take_while(|d| d.is_ascii_digit()).count();
            let end = i + 1 + digits;
            let max = if c == 'Q' { 3 } else { 2 };
            if digits >= 1 && digits <= max && (end == chars.len() || !chars[end].is_alphanumeric()) {
                out.push(chars[i..end].iter().collect());
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }
    out
}

/// The ids in bold in a line: `**E1**`.
pub fn bold_ids(text: &str) -> Vec<String> {
    text.split("**")
        .skip(1)
        .step_by(2)
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(String::from)
        .collect()
}

/// The checks across rows and files: ids, references, links, Markdown.
pub fn check_references(p: &Project, root: &Path, repo: &Repo) -> Vec<Problem> {
    let plan_src = std::fs::read_to_string(root.join(PLAN)).unwrap_or_default();
    let q_src = std::fs::read_to_string(root.join(QUESTIONS)).unwrap_or_default();
    // A row's line: where its id is written.
    let line_of = |text: &str, id: &str| -> usize {
        let needle = format!("id = \"{id}\"");
        text.find(&needle).map_or(1, |pos| text[..pos].matches('\n').count() + 1)
    };
    let mut problems = Vec::new();
    let mut push =
        |file: &str, line: usize, what: String| problems.push(Problem { file: file.to_string(), line, what });

    let letters: Vec<char> = p.tracks.iter().filter_map(|t| t.id.chars().next()).collect();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut track_ids: BTreeSet<&str> = BTreeSet::new();
    for t in &p.tracks {
        if !track_ids.insert(&t.id) {
            push(PLAN, line_of(&plan_src, &t.id), format!("the track id `{}` is used twice", t.id));
        }
    }
    let all_ids = p
        .pieces
        .iter()
        .map(|x| (x.id.as_str(), PLAN, &plan_src))
        .chain(p.questions.iter().map(|x| (x.id.as_str(), QUESTIONS, &q_src)))
        .chain(p.decisions.iter().map(|x| (x.id.as_str(), QUESTIONS, &q_src)));
    for (id, file, src) in all_ids {
        if !seen.insert(id) {
            push(
                file,
                line_of(src, id),
                format!("the id `{id}` is used twice (ids are unique across pieces, questions and decisions)"),
            );
        }
    }
    let exists = |id: &str| seen.contains(id);
    for x in &p.pieces {
        let at = line_of(&plan_src, &x.id);
        if !track_ids.contains(x.track.as_str()) {
            push(PLAN, at, format!("piece `{}`: no track `{}`", x.id, x.track));
        }
        if !x.id.starts_with(&x.track) {
            push(
                PLAN,
                at,
                format!("piece `{}` is in track `{}`: its id starts with the track's letter", x.id, x.track),
            );
        }
        for id in ids_in(&x.waits_for, &letters) {
            if !exists(&id) {
                push(PLAN, at, format!("piece `{}` waits for `{id}`, which names nothing", x.id));
            }
        }
        if x.state == "done" && x.done.is_empty() {
            push(PLAN, at, format!("piece `{}` is done: give it `done = \"YYYY-MM-DD\"`", x.id));
        }
        if x.state != "done" && !x.done.is_empty() {
            push(PLAN, at, format!("piece `{}` has a `done` date but its state is `{}`", x.id, x.state));
        }
    }
    for t in &p.tracks {
        if t.steps && p.pieces.iter().any(|x| x.track == t.id && x.state != "done") {
            push(
                PLAN,
                line_of(&plan_src, &t.id),
                format!("track `{}` is `kind = \"steps\"`: every piece in it must be done", t.id),
            );
        }
    }
    for (k, line) in p.order.iter().enumerate() {
        let ids = bold_ids(line);
        if ids.is_empty() {
            push(PLAN, 1, format!("order line {}: names no piece in bold", k + 1));
        }
        for id in ids {
            if !p.pieces.iter().any(|x| x.id == id) {
                push(PLAN, 1, format!("order line {}: `**{id}**` names no piece", k + 1));
            }
        }
    }
    for q in &p.questions {
        for id in ids_in(&q.blocks, &letters) {
            if !exists(&id) {
                push(
                    QUESTIONS,
                    line_of(&q_src, &q.id),
                    format!("question `{}` blocks `{id}`, which names nothing", q.id),
                );
            }
        }
    }
    for d in &p.decisions {
        let at = line_of(&q_src, &d.id);
        if !d.answers.is_empty() && !exists(&d.answers) {
            push(QUESTIONS, at, format!("decision `{}` answers `{}`, which names nothing", d.id, d.answers));
        }
        if d.part && d.answers.is_empty() {
            push(QUESTIONS, at, format!("decision `{}` is `part = true`: say which question in `answers`", d.id));
        }
        if !d.part && !d.answers.is_empty() && p.questions.iter().any(|q| q.id == d.answers) {
            push(
                QUESTIONS,
                at,
                format!(
                    "decision `{}` answers all of `{}`: remove the question, or set `part = true`",
                    d.id, d.answers
                ),
            );
        }
        if d.decision.contains("\n\n") || d.decision.lines().any(|l| md_marker(l.trim_start())) {
            push(QUESTIONS, at, format!("decision `{}` must be one paragraph: it is a row of a table", d.id));
        }
    }
    // Links and Markdown, in every text and link field.
    let mut texts: Vec<(&str, &str, String)> = Vec::new();
    texts.push((PLAN, "intro", p.intro.clone()));
    for t in &p.tracks {
        texts.push((PLAN, &t.id, format!("{}\n\n{}", t.summary, t.note)));
    }
    for (a, b) in &p.effects {
        texts.push((PLAN, "effect", format!("{a}\n\n{b}")));
    }
    for x in &p.pieces {
        let links: String = x.links.iter().map(|l| format!("[link]({l})\n")).collect();
        texts.push((
            PLAN,
            &x.id,
            format!(
                "{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{links}",
                x.title, x.what, x.done_when, x.waits_for, x.measured, x.detail
            ),
        ));
    }
    for o in &p.order {
        texts.push((PLAN, "order", o.clone()));
    }
    for q in &p.questions {
        let record = if q.record.is_empty() { String::new() } else { format!("[record]({})", q.record) };
        texts.push((
            QUESTIONS,
            &q.id,
            format!("{}\n\n{}\n\n{}\n\n{}\n\n{record}", q.title, q.context, q.recommendation, q.blocks),
        ));
    }
    for d in &p.decisions {
        let record = if d.record.is_empty() { String::new() } else { format!("[record]({})", d.record) };
        texts.push((QUESTIONS, &d.id, format!("{}\n\n{record}", d.decision)));
    }
    for (file, id, text) in texts {
        let src = if file == PLAN { &plan_src } else { &q_src };
        let at = line_of(src, id);
        let doc = md::parse(&text);
        for prob in &doc.problems {
            push(file, at, format!("`{id}`: {}", prob.what));
        }
        for link in &doc.links {
            // Links are written relative to docs/, as on a page there.
            let href = link.href.as_str();
            if let Some(why) = repo.why_broken("docs/page.md", href) {
                push(file, at, format!("`{id}`: the link `{href}`: {why}"));
            }
        }
    }
    problems
}

fn md_marker(t: &str) -> bool {
    t.starts_with("- ") || t.starts_with("* ") || t.starts_with("> ") || t.starts_with('#') || t.starts_with('|')
}

// ---------------------------------------------------------------------------
// Pages made from the data

/// The banner of a page made from the data.
fn generated_line(sources: &[&str], rel_prefix: &str) -> String {
    let names: Vec<String> = sources
        .iter()
        .map(|s| {
            let rel = s.strip_prefix("docs/").unwrap_or(s);
            format!("[{rel}]({rel_prefix}{rel})")
        })
        .collect();
    let those = if sources.len() == 1 { "that file" } else { "those files" };
    format!("> Generated by `cargo xtask docs` from {}. Edit {those}, not this page.\n", names.join(" and "))
}

fn quote(text: &str) -> String {
    text.lines().map(|l| if l.is_empty() { ">".to_string() } else { format!("> {l}") }).collect::<Vec<_>>().join("\n")
}

/// A Markdown text as one line, for a table's cell.
fn cell(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").replace('|', "\\|")
}

pub fn state_word(state: &str) -> &'static str {
    match state {
        "done" => "done",
        "active" => "in progress",
        "planned" => "planned",
        "waiting" => "waits for the owner",
        "ongoing" => "ongoing",
        "open" => "open",
        _ => "?",
    }
}

const NUMBERS: [&str; 13] =
    ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten", "Eleven", "Twelve"];

pub fn number_word(n: usize) -> String {
    NUMBERS.get(n).map_or(n.to_string(), |w| w.to_string())
}

/// The short form of a recommendation: its bold first sentence, or its first sentence.
pub fn lead(text: &str) -> String {
    let t = text.trim();
    if let Some(rest) = t.strip_prefix("**")
        && let Some(end) = rest.find("**")
    {
        return rest[..end].trim_end_matches(':').to_string();
    }
    let one = cell(t);
    match one.find(". ") {
        Some(p) => one[..=p].to_string(),
        None => one,
    }
}

/// The heading of a question on docs/open-questions.md, and its anchor.
pub fn question_heading(q: &Question) -> String {
    format!("{}. {}", q.id, q.title)
}

pub fn question_anchor(q: &Question) -> String {
    match md::parse(&format!("# {}", question_heading(q))).blocks.first() {
        Some(md::Block::Heading { id, .. }) => id.clone(),
        _ => String::new(),
    }
}

/// The pieces whose `waits_for` names `id`.
pub fn waiting_on<'a>(p: &'a Project, id: &str) -> Vec<&'a Piece> {
    let letters: Vec<char> = p.tracks.iter().filter_map(|t| t.id.chars().next()).collect();
    p.pieces.iter().filter(|x| ids_in(&x.waits_for, &letters).iter().any(|i| i == id)).collect()
}

/// The next planned piece. A blocked piece still belongs in the owner table.
pub fn next_piece(p: &Project) -> Option<&Piece> {
    p.order
        .iter()
        .flat_map(|o| bold_ids(o))
        .filter_map(|id| p.pieces.iter().find(|x| x.id == id))
        .find(|x| x.state == "planned")
}

/// The label of a record link: `ADR 0024` for a decision record.
pub fn record_label(record: &str) -> String {
    let file = record.split('#').next().unwrap_or(record);
    match file.strip_prefix("decisions/") {
        Some(rest) if rest.len() > 4 && rest[..4].chars().all(|c| c.is_ascii_digit()) => format!("ADR {}", &rest[..4]),
        _ => "record".to_string(),
    }
}

/// docs/roadmap.md.
pub fn roadmap(p: &Project) -> String {
    let mut o = format!("# {}\n\n", p.title);
    o.push_str(&generated_line(&[PLAN, QUESTIONS], ""));
    o.push('\n');
    o.push_str(&quote(&p.intro));
    o.push_str("\n\n");
    for t in &p.tracks {
        let pieces: Vec<&Piece> = p.pieces.iter().filter(|x| x.track == t.id).collect();
        o.push_str(&format!("## {}\n\n", t.title));
        if t.steps {
            let first = pieces.iter().map(|x| x.done.as_str()).min().unwrap_or("");
            let last = pieces.iter().map(|x| x.done.as_str()).max().unwrap_or("");
            o.push_str(&format!(
                "{} steps are built and on `main` ({first} to {last}).\n\n",
                number_word(pieces.len())
            ));
        }
        if !t.summary.is_empty() {
            o.push_str(&t.summary);
            o.push_str("\n\n");
        }
        if t.steps {
            o.push_str("| step | built | measured | done |\n|---|---|---|---|\n");
            for x in &pieces {
                o.push_str(&format!("| {} | {} | {} | {} |\n", x.id, cell(&x.title), cell(&x.measured), x.done));
            }
            o.push('\n');
        } else if !pieces.is_empty() {
            o.push_str("| piece | what | done when | runs on | waits for | state |\n|---|---|---|---|---|---|\n");
            for x in &pieces {
                let what = if x.what.is_empty() {
                    format!("**{}.**", x.title)
                } else {
                    format!("**{}.** {}", x.title, cell(&x.what))
                };
                o.push_str(&format!(
                    "| **{}** | {what} | {} | {} | {} | {} |\n",
                    x.id,
                    cell(&x.done_when),
                    cell(&x.runs_on),
                    cell(&x.waits_for),
                    state_word(&x.state)
                ));
            }
            o.push('\n');
        }
        if !t.note.is_empty() {
            o.push_str(&t.note);
            o.push_str("\n\n");
        }
        for x in pieces.iter().filter(|x| !x.detail.is_empty()) {
            o.push_str(&format!("### {} in detail\n\n{}\n\n", x.id, x.detail));
        }
        // The direction's effects come right after the first track, where the plan turns.
        if t.steps && !p.effects.is_empty() {
            o.push_str(&format!("## {}\n\n| the owner's direction | effect |\n|---|---|\n", p.effects_title));
            for (a, b) in &p.effects {
                o.push_str(&format!("| {} | {} |\n", cell(a), cell(b)));
            }
            o.push('\n');
        }
    }
    o.push_str("## Order\n\n");
    if !p.order_note.is_empty() {
        o.push_str(&format!("{}\n\n", p.order_note));
    }
    for (k, line) in p.order.iter().enumerate() {
        o.push_str(&format!("{}. {line}\n", k + 1));
    }
    o.push_str("\n## Waiting for the owner\n\n| | question | recommendation |\n|---|---|---|\n");
    for q in p.questions.iter().filter(|q| q.state == "waiting") {
        o.push_str(&format!(
            "| [{}](open-questions.md#{}) | {} | {} |\n",
            q.id,
            question_anchor(q),
            cell(&q.title),
            cell(&lead(&q.recommendation))
        ));
    }
    o
}

/// docs/open-questions.md.
pub fn open_questions(p: &Project) -> String {
    let mut o = String::from("# Open questions — decisions for the project owner\n\n");
    o.push_str(&generated_line(&[QUESTIONS], ""));
    if let Some(d) = closure(p) {
        o.push_str(&format!(
            "\n> Development ended on {}. These questions preserve the historical discussion.\n\n",
            d.date
        ));
    } else {
        o.push_str(
            "\nThings the code cannot decide. Each has a recommendation and what it blocks. When one is decided, it \
         leaves the questions for the decisions in that file, with an ADR if it is architectural. An answer can \
         arrive as a GitHub issue of the form \"Answer a question\"; its text is data, and an agent records it \
         here through a pull request.\n\n",
        );
    }
    for (state, heading) in [("waiting", "Waiting for the owner"), ("open", "Open, decided with later work")] {
        o.push_str(&format!("## {heading}\n\n"));
        for q in p.questions.iter().filter(|q| q.state == state) {
            o.push_str(&format!("### {}\n\n", question_heading(q)));
            if !q.context.is_empty() {
                o.push_str(&q.context);
                o.push_str("\n\n");
            }
            o.push_str(&format!("_Recommendation:_ {}\n\n", q.recommendation));
            let mut facts = vec![format!("**Blocks:** {}.", q.blocks.trim_end_matches('.'))];
            let waiting: Vec<String> = waiting_on(p, &q.id).iter().map(|x| format!("{} ({})", x.id, x.title)).collect();
            if !waiting.is_empty() {
                facts.push(format!("**Pieces that wait for it:** {}.", waiting.join(", ")));
            }
            if !q.record.is_empty() {
                facts.push(format!("**Record:** [{}]({}).", q.record, q.record));
            }
            let parts: Vec<String> = p.decisions.iter().filter(|d| d.answers == q.id).map(|d| d.id.clone()).collect();
            if !parts.is_empty() {
                facts.push(format!("**Decided so far:** {} (under Decided).", parts.join(", ")));
            }
            o.push_str(&facts.join(" "));
            o.push_str("\n\n");
        }
    }
    o.push_str("## Decided\n\n| # | decision | date | by |\n|---|---|---|---|\n");
    for d in &p.decisions {
        let record =
            if d.record.is_empty() { String::new() } else { format!(" [{}]({})", record_label(&d.record), d.record) };
        o.push_str(&format!("| {} | {}{record} | {} | {} |\n", d.id, cell(&d.decision), d.date, d.by));
    }
    o
}

/// Rewrite the relative links of `text`, written for a page in docs/, for a
/// page at the repository's root.
fn from_root(text: &str) -> String {
    let mut out = text.to_string();
    let mut hrefs: Vec<String> = md::parse(text).links.into_iter().map(|l| l.href).collect();
    hrefs.sort();
    hrefs.dedup();
    for h in hrefs {
        if h.contains("://") || h.starts_with('#') || h.starts_with("mailto:") {
            continue;
        }
        let to = crate::links::normalize("docs", &h).unwrap_or(h.clone());
        out = out.replace(&format!("]({h})"), &format!("]({to})"));
    }
    out
}

/// The recorded closure supersedes the active and proposed work in the
/// historical plan. Keep its details available in the generated roadmap.
fn closure(p: &Project) -> Option<&Decision> {
    p.decisions.iter().find(|d| d.id == "research-closure")
}

/// The status lines of README.md, between its `status` markers.
pub fn readme_status(p: &Project) -> String {
    if let Some(d) = closure(p) {
        return format!("> {} ({})\n", from_root(&cell(&d.decision)), d.date);
    }
    let done: Vec<&Piece> = p.pieces.iter().filter(|x| x.state == "done").collect();
    let mut o = String::new();
    o.push_str(&format!(
        "> **Status: early.** Version {}, built from source. {} steps of the [plan](docs/roadmap.md) are built and on \
         `main`:\n>\n",
        p.version,
        number_word(done.len())
    ));
    for (k, x) in done.iter().enumerate() {
        o.push_str(&format!("> {}. {} ({}).\n", k + 1, from_root(&cell(&x.title)), from_root(&cell(&x.measured))));
    }
    let active: Vec<String> = p
        .pieces
        .iter()
        .filter(|x| x.state == "active")
        .map(|x| format!("{}, {}", x.id, lower_first(&x.title)))
        .collect();
    let mut line = String::from(">\n>");
    if !active.is_empty() {
        line.push_str(&format!(" **Being built:** {}.", active.join("; ")));
    }
    if let Some(n) = next_piece(p) {
        line.push_str(&format!(" **Next:** {}, {}.", n.id, lower_first(&n.title)));
    }
    let waiting = p.questions.iter().filter(|q| q.state == "waiting").count();
    line.push_str(&format!(
        " **Waiting for the owner:** {} questions ([open questions](docs/open-questions.md)).\n",
        waiting
    ));
    o.push_str(&line);
    o
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        // Keep a name or an acronym as it is ("GitHub", "CI").
        Some(f) if c.clone().next().is_some_and(|n| n.is_lowercase()) => f.to_lowercase().chain(c).collect(),
        Some(f) => std::iter::once(f).chain(c).collect(),
        None => String::new(),
    }
}

/// docs/project/README.md: what the two files hold, from [`SPECS`].
pub fn keys_page() -> String {
    let mut o = String::from("# The project's state, as data\n\n");
    o.push_str("> Generated by `cargo xtask docs` from the checker of these files (`xtask/src/project.rs`).\n\n");
    o.push_str(
        "Two files hold the state of the project: [plan.toml](plan.toml), the plan's tracks and pieces, and \
         [questions.toml](questions.toml), the questions for the owner and the decisions made. They are the one \
         home of those facts. `cargo xtask docs` writes [roadmap.md](../roadmap.md), \
         [open-questions.md](../open-questions.md) and the status lines of the [README](../../README.md) from \
         them; `cargo xtask site` shows them in the project view. `cargo xtask docs --check`, a step of `cargo \
         xtask ci`, fails on a key that is not below, on a value of the wrong kind, on an id used twice, on an \
         id that names nothing and on a link that does not resolve.\n\n",
    );
    o.push_str(
        "Text is Markdown, in the subset `xtask/src/md.rs` reads. Links are relative to `docs/`, as on a page \
         there.\n\n",
    );
    for file in [PLAN, QUESTIONS] {
        let name = file.rsplit('/').next().unwrap_or(file);
        o.push_str(&format!("## {name}\n\n"));
        for s in SPECS.iter().filter(|s| s.file == file) {
            let head = if s.many { format!("[[{}]]", s.name) } else { format!("[{}]", s.name) };
            o.push_str(&format!(
                "### `{head}`\n\n{}\n\n| key | value | required | what |\n|---|---|---|---|\n",
                s.about
            ));
            for fld in s.fields {
                o.push_str(&format!(
                    "| `{}` | {} | {} | {} |\n",
                    fld.key,
                    fld.kind.describe(),
                    if fld.required { "yes" } else { "no" },
                    cell(fld.about)
                ));
            }
            o.push('\n');
        }
    }
    o.truncate(o.trim_end().len());
    o.push('\n');
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_projects_do_not_advertise_future_work() {
        let mut p = Project::default();
        p.pieces.push(Piece { state: "active".into(), title: "Obsolete".into(), ..Default::default() });
        p.decisions.push(Decision {
            id: "research-closure".into(),
            date: "2026-12-27".into(),
            decision: "**Discontinued.**".into(),
            ..Default::default()
        });
        let status = readme_status(&p);
        assert!(status.contains("Discontinued") && status.contains("2026-12-27"));
        assert!(!status.contains("Being built") && !status.contains("Next:"));
    }

    #[test]
    fn ids_in_text() {
        let l = ['E', 'D', 'S', 'A'];
        assert_eq!(ids_in("the owner's yes (Q19)", &l), ["Q19"]);
        assert_eq!(ids_in("**owner (Q20)**; after E5, E0209 and W0301", &l), ["Q20", "E5"]);
        assert_eq!(ids_in("none", &l), Vec::<String>::new());
        assert_eq!(
            bold_ids("**E4**, **E6**, then **E7** and **E8** as the owner orders them."),
            ["E4", "E6", "E7", "E8"]
        );
    }

    #[test]
    fn leads_and_labels() {
        assert_eq!(lead("**Yes, and early.** Every piece waits."), "Yes, and early.");
        assert_eq!(lead("**(a) and (b) first:** an input"), "(a) and (b) first");
        assert_eq!(lead("Yes: `0.2.0`, built. More."), "Yes: `0.2.0`, built.");
        assert_eq!(record_label("decisions/0024-web-player-on-webgpu.md"), "ADR 0024");
        assert_eq!(record_label("games/river-town.md#x"), "record");
        assert_eq!(number_word(6), "Six");
        assert!(is_date("2026-11-30") && !is_date("2026-13-01") && !is_date("30-11-2026"));
    }

    #[test]
    fn links_from_docs_are_written_from_the_root() {
        assert_eq!(
            from_root("[a](vision.md#x) [b](../AGENTS.md) [c](https://x.y/)"),
            "[a](docs/vision.md#x) [b](AGENTS.md) [c](https://x.y/)"
        );
    }

    #[test]
    fn a_wrong_key_and_a_wrong_word_are_problems() {
        let src = SourceFile::new(
            PLAN,
            "[plan]\ntitle = \"P\"\nintro = \"i\"\ncolour = \"red\"\n\n[[piece]]\nid = \"E1\"\ntrack = \"E\"\ntitle = \"t\"\nstate = \"finished\"\n",
        );
        let table = parse_toml(&src).unwrap();
        let mut p = Project::default();
        let mut problems = Vec::new();
        read_file(&src, &table, &mut p, &mut problems);
        let got: Vec<(usize, bool)> = problems
            .iter()
            .map(|x| (x.line, x.what.contains("unknown key") || x.what.contains("must be one of")))
            .collect();
        assert_eq!(got, [(4, true), (10, true)], "{problems:?}");
    }
}
