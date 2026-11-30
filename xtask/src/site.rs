//! The project view: `cargo xtask site [--out DIR]` writes a static folder
//! (`target/project-view` by default) for people who direct agents.
//!
//! - `index.html`: where the project stands, at a glance: the plan as a
//!   drawing with the state of each piece, what waits for the owner, what
//!   changed last, and what is open on GitHub now;
//! - `roadmap.html` and `open-questions.html`: the plan, and the questions and
//!   decisions, from `docs/project/` (the same data as the Markdown pages);
//! - the vision, the architecture, the conventions, the decision records and
//!   the game studio's handover, rendered from their Markdown by `md.rs`;
//! - `assets/`: one style sheet and one script. In the browser the script
//!   reads GitHub's public API (pull requests and their checks, issues by
//!   label, the last CI run on `main`); that is the only request that leaves
//!   the folder.
//!
//! Every address is relative, so the folder works from a disk, under a path
//! such as `/rwgpuengine/project/` and from any static host. The same files
//! give the same bytes, and no file holds a path of the machine that built it:
//! [`check`] builds it twice and proves both, in `cargo xtask ci`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::links::{Repo, normalize};
use crate::md::{self, esc};
use crate::narrative::{self, Entry};
use crate::project::{self, Decision, Piece, Project, Question};
use crate::{Result, root};

const CSS: &str = include_str!("site/site.css");
const JS: &str = include_str!("site/site.js");

pub const OUT: &str = "target/project-view";

/// The Markdown pages the view renders, by the folder or file they are in.
const RENDERED: [&str; 5] =
    ["docs/vision.md", "docs/architecture.md", "docs/conventions.md", "docs/decisions/", "docs/handoff/desktop-app/"];

/// The bar at the top: page, name.
const NAV: [(&str, &str); 7] = [
    ("index.html", "Overview"),
    ("roadmap.html", "Plan"),
    ("open-questions.html", "Questions"),
    ("vision.html", "Vision"),
    ("architecture.html", "Architecture"),
    ("decisions/index.html", "Decisions"),
    ("handoff/desktop-app/index.html", "Handover"),
];

/// The page a Markdown file of the repository becomes, if the view has one.
fn page_of(path: &str) -> Option<String> {
    let rel = path.strip_prefix("docs/")?;
    if rel == "roadmap.md" || rel == "open-questions.md" {
        return Some(rel.replace(".md", ".html"));
    }
    let rendered = RENDERED.iter().any(|r| if r.ends_with('/') { path.starts_with(r) } else { path == *r });
    if !rendered || !rel.ends_with(".md") {
        return None;
    }
    Some(match rel.strip_suffix("README.md") {
        Some(dir) => format!("{dir}index.html"),
        None => rel.replace(".md", ".html"),
    })
}

/// `to`, a page of the site, as a relative address from the page `from`.
fn rel(from: &str, to: &str) -> String {
    let depth = from.matches('/').count();
    format!("{}{to}", "../".repeat(depth))
}

/// What the pages are made from.
struct Site<'a> {
    /// `owner/name` on GitHub, from Cargo.toml's `repository`.
    repo: String,
    tracked: &'a BTreeSet<String>,
    links: &'a Repo<'a>,
    /// Files to write, by their path in the site.
    out: BTreeMap<String, Vec<u8>>,
}

/// How links of one page are written.
struct Mapper<'s, 'a> {
    site: &'s Site<'a>,
    /// The repository path the text was written in (links are relative to its folder).
    src: String,
    /// The site path of the page it goes on.
    page: String,
    /// Images to copy into the site: (repository path, site path).
    copies: std::cell::RefCell<Vec<(String, String)>>,
}

impl md::Links for Mapper<'_, '_> {
    fn link(&self, href: &str) -> String {
        if href.contains("://") || href.starts_with("mailto:") || href.starts_with('#') {
            return href.to_string();
        }
        let (path, anchor) = match href.split_once('#') {
            Some((p, a)) => (p, format!("#{a}")),
            None => (href, String::new()),
        };
        let dir = self.src.rsplit_once('/').map_or("", |(d, _)| d);
        let Some(target) = normalize(dir, path.trim_end_matches('/')) else { return href.to_string() };
        let readme = if target.is_empty() { "README.md".to_string() } else { format!("{target}/README.md") };
        if let Some(p) = page_of(&target).or_else(|| page_of(&readme).filter(|_| self.site.links.is_dir(&target))) {
            return format!("{}{anchor}", rel(&self.page, &p));
        }
        let kind = if self.site.tracked.contains(&target) { "blob" } else { "tree" };
        format!("https://github.com/{}/{kind}/main/{target}{anchor}", self.site.repo)
    }

    fn image(&self, src: &str) -> String {
        let dir = self.src.rsplit_once('/').map_or("", |(d, _)| d);
        let Some(target) = normalize(dir, src) else { return src.to_string() };
        if target.ends_with(".svg")
            && let Ok(bytes) = std::fs::read(root().join(&target))
        {
            return format!("data:image/svg+xml;base64,{}", base64(&bytes));
        }
        let to = format!("img/{}", target.replace('/', "-"));
        self.copies.borrow_mut().push((target, to.clone()));
        rel(&self.page, &to)
    }
}

impl<'a> Site<'a> {
    fn mapper(&self, src: &str, page: &str) -> Mapper<'_, 'a> {
        Mapper { site: self, src: src.to_string(), page: page.to_string(), copies: Default::default() }
    }

    /// Markdown written for a page in docs/ (the data's texts), as HTML blocks.
    fn text(&self, page: &str, text: &str) -> String {
        let m = self.mapper("docs/data.md", page);
        md::html(&md::parse(text).blocks, &m)
    }

    /// One line of Markdown written for a page in docs/, as inline HTML.
    fn line(&self, page: &str, text: &str) -> String {
        let m = self.mapper("docs/data.md", page);
        match md::parse(text).blocks.first() {
            Some(md::Block::Para(i)) => md::inline_html(i, &m),
            _ => esc(text),
        }
    }

    fn gh(&self, path: &str) -> String {
        format!("https://github.com/{}{path}", self.repo)
    }

    fn put(&mut self, path: &str, bytes: Vec<u8>) {
        self.out.insert(path.to_string(), bytes);
    }

    fn page(&mut self, path: &str, title: &str, body: &str, source: Option<&str>) {
        let html = layout(self, path, title, body, source);
        self.put(path, html.into_bytes());
    }
}

/// The bars, the head and the foot of every page.
fn layout(site: &Site, path: &str, title: &str, body: &str, source: Option<&str>) -> String {
    let prefix = rel(path, "");
    let mut nav = String::new();
    for (p, name) in NAV {
        let current = if p == path { " aria-current=\"page\"" } else { "" };
        nav.push_str(&format!("<a href=\"{}\"{current}>{name}</a>", rel(path, p)));
    }
    let foot = match source {
        Some(src) => format!(
            "Made by <code>cargo xtask site</code> from <a href=\"{}\">{}</a>; edit that file, never this page.",
            esc(&site.gh(&format!("/blob/main/{src}"))),
            esc(src)
        ),
        None => "Made by <code>cargo xtask site</code> from the repository's files. What is open on GitHub is read in \
                 your browser."
            .to_string(),
    };
    format!(
        "<!doctype html>\n<html lang=\"en\" data-repo=\"{repo}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" \
         content=\"width=device-width, initial-scale=1\">\n<title>{title} · rwgpuengine</title>\n<link rel=\"icon\" \
         href=\"data:image/svg+xml;base64,{icon}\">\n<link rel=\"stylesheet\" href=\"{prefix}assets/site.css\">\n<script \
         src=\"{prefix}assets/site.js\" defer></script>\n</head>\n<body>\n<a class=\"skip\" href=\"#main\">Skip to the \
         content</a>\n<header class=\"top\"><div class=\"top-in\">\n<a class=\"brand\" \
         href=\"{prefix}index.html\">{mark}<span>rwgpuengine <small>project view</small></span></a>\n<nav class=\"nav\" \
         aria-label=\"Pages\">{nav}</nav>\n<button class=\"theme\" type=\"button\" data-theme-toggle \
         hidden>Theme: system</button>\n</div></header>\n<main id=\"main\">\n{body}</main>\n<footer>{foot}</footer>\n</body>\n</html>\n",
        repo = esc(&site.repo),
        title = esc(title),
        icon = base64(MARK.as_bytes()),
        mark = MARK,
    )
}

/// The view's mark: the engine's box, in its three tones.
const MARK: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 88 88\" width=\"26\" height=\"26\" aria-hidden=\"true\"><polygon \
                    points=\"44,6 82,28 44,50 6,28\" fill=\"#7db3ee\"/><polygon points=\"6,28 44,50 44,84 6,62\" \
                    fill=\"#2a66b3\"/><polygon points=\"82,28 44,50 44,84 82,62\" fill=\"#1d4a86\"/></svg>";

pub fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n =
            (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        o.push(A[(n >> 18) as usize & 63] as char);
        o.push(A[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        o.push(if c.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    o
}

fn state_chip(state: &str) -> String {
    format!("<span class=\"state s-{state}\">{}</span>", project::state_word(state))
}

fn ext(label: &str, href: &str, primary: bool) -> String {
    format!(
        "<a class=\"btn{}\" href=\"{}\" rel=\"noopener\">{label} <span class=\"ext\" aria-hidden=\"true\">↗</span></a>",
        if primary { " primary" } else { "" },
        esc(href)
    )
}

fn answer_url(site: &Site, q: &Question) -> String {
    site.gh(&format!("/issues/new?template=answer.yml&question={}&title=Answer%3A%20{}", q.id, q.id))
}

fn piece_anchor(id: &str) -> String {
    id.to_lowercase()
}

fn decision_anchor(id: &str) -> String {
    format!("decision-{}", id.to_lowercase())
}

/// The ids a piece waits for, linked: questions to their card, pieces to theirs.
fn waits_tags(p: &Project, page: &str, x: &Piece) -> String {
    let letters: Vec<char> = p.tracks.iter().filter_map(|t| t.id.chars().next()).collect();
    let mut o = String::new();
    for id in project::ids_in(&x.waits_for, &letters) {
        if let Some(q) = p.questions.iter().find(|q| q.id == id) {
            o.push_str(&format!(
                "<a class=\"tag\" href=\"{}#{}\" title=\"{}\">waits for {id}</a>",
                rel(page, "open-questions.html"),
                project::question_anchor(q),
                esc(&q.title)
            ));
        } else if p.pieces.iter().any(|y| y.id == id) {
            o.push_str(&format!(
                "<a class=\"tag\" href=\"{}#{}\">after {id}</a>",
                rel(page, "roadmap.html"),
                piece_anchor(&id)
            ));
        }
    }
    o
}

/// The number of each piece in the order of work.
fn order_numbers(p: &Project) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for (k, line) in p.order.iter().enumerate() {
        for id in project::bold_ids(line) {
            m.entry(id).or_insert(k + 1);
        }
    }
    m
}

/// The plan as a drawing: a lane per track, a card per piece in order, the
/// state of each as a word.
fn drawing(site: &Site, p: &Project, page: &str) -> String {
    let numbers = order_numbers(p);
    let mut o = String::from("<div class=\"lanes\">\n");
    for (k, t) in p.tracks.iter().enumerate() {
        let pieces: Vec<&Piece> = p.pieces.iter().filter(|x| x.track == t.id).collect();
        let done = pieces.iter().filter(|x| x.state == "done").count();
        o.push_str(&format!(
            "<section class=\"lane card rise\" style=\"--i:{k}\" aria-label=\"{}\">\n<div class=\"lane-head\">",
            esc(&t.short)
        ));
        o.push_str(&format!(
            "<p class=\"eyebrow\">Track {}</p><h3><a href=\"{}#{}\">{}</a></h3>",
            esc(&t.id),
            rel(page, "roadmap.html"),
            md::slug(&t.title),
            esc(&t.short)
        ));
        if !pieces.is_empty() {
            let pct = 100 * done / pieces.len();
            o.push_str(&format!(
                "<div class=\"bar\" role=\"img\" aria-label=\"{done} of {} done\"><i style=\"width:{pct}%\"></i></div><p>{done} of {} done</p>",
                pieces.len(),
                pieces.len()
            ));
        }
        o.push_str("</div>\n");
        if pieces.is_empty() {
            o.push_str(&format!(
                "<div>{}<div class=\"actions\"><a class=\"btn\" href=\"{}\">Read the handover</a></div></div>",
                site.text(page, &t.summary),
                rel(page, "handoff/desktop-app/index.html")
            ));
        } else {
            o.push_str("<ol class=\"pieces\">\n");
            for x in pieces {
                let num = numbers.get(&x.id).map_or(String::new(), |n| {
                    format!("<span class=\"order\" title=\"Number {n} in the order of work\">{n}</span>")
                });
                let mut tags = waits_tags(p, page, x);
                if !x.done.is_empty() {
                    tags.push_str(&format!("<span class=\"tag\">{}</span>", esc(&x.done)));
                }
                o.push_str(&format!(
                    "<li class=\"piece p-{}\">{num}<a class=\"id\" href=\"{}#{}\">{}</a><span class=\"t\">{}</span><span class=\"meta\">{}{tags}</span></li>\n",
                    x.state,
                    rel(page, "roadmap.html"),
                    piece_anchor(&x.id),
                    esc(&x.id),
                    site.line(page, &x.title),
                    state_chip(&x.state)
                ));
            }
            o.push_str("</ol>\n");
        }
        o.push_str("</section>\n");
    }
    o.push_str("</div>\n<div class=\"legend\">");
    for s in project::PIECE_STATES {
        o.push_str(&state_chip(s));
    }
    o.push_str("<span>A number is the piece's place in the order of work.</span></div>\n");
    o
}

/// A question as a card, with its buttons.
fn question_card(site: &Site, p: &Project, page: &str, q: &Question, full: bool, k: usize) -> String {
    let mut o = format!(
        "<article class=\"card q rise\" style=\"--i:{k}\" id=\"{}\">\n<h3><span class=\"id\">{}</span>{}</h3>\n",
        if full { project::question_anchor(q) } else { format!("owner-{}", q.id.to_lowercase()) },
        esc(&q.id),
        site.line(page, &q.title)
    );
    if full {
        if !q.context.is_empty() {
            o.push_str(&site.text(page, &q.context));
        }
        o.push_str(&format!(
            "<div class=\"rec\"><p class=\"eyebrow\">Recommendation</p>{}</div>\n",
            site.text(page, &q.recommendation)
        ));
    } else {
        o.push_str(&format!(
            "<p class=\"rec\"><b>Recommended:</b> {}</p>\n",
            site.line(page, &project::lead(&q.recommendation))
        ));
    }
    let mut facts = vec![format!("<span><b>Blocks:</b> {}</span>", site.line(page, &q.blocks))];
    let waiting = project::waiting_on(p, &q.id);
    if !waiting.is_empty() {
        let links: Vec<String> = waiting
            .iter()
            .map(|x| format!("<a href=\"{}#{}\">{}</a>", rel(page, "roadmap.html"), piece_anchor(&x.id), esc(&x.id)))
            .collect();
        facts.push(format!("<span><b>Waiting on it:</b> {}</span>", links.join(", ")));
    }
    let parts: Vec<&Decision> = p.decisions.iter().filter(|d| d.answers == q.id).collect();
    if !parts.is_empty() {
        let links: Vec<String> = parts
            .iter()
            .map(|d| {
                format!(
                    "<a href=\"{}#{}\">{}</a>",
                    rel(page, "open-questions.html"),
                    decision_anchor(&d.id),
                    esc(&d.id)
                )
            })
            .collect();
        facts.push(format!("<span><b>Decided so far:</b> {}</span>", links.join(", ")));
    }
    o.push_str(&format!("<div class=\"facts\">{}</div>\n<div class=\"actions\">", facts.join("")));
    o.push_str(&ext(&format!("Answer {}", q.id), &answer_url(site, q), true));
    if !full {
        o.push_str(&format!(
            "<a class=\"btn\" href=\"{}#{}\">Read it in full</a>",
            rel(page, "open-questions.html"),
            project::question_anchor(q)
        ));
    }
    if !q.record.is_empty() {
        o.push_str(&format!(
            "<a class=\"btn\" href=\"{}\">Read the record</a>",
            esc(&md::Links::link(&site.mapper("docs/data.md", page), &q.record))
        ));
    }
    o.push_str("</div>\n</article>\n");
    o
}

/// The decisions, newest first (a day's decisions in the file's order).
fn by_date(p: &Project) -> Vec<&Decision> {
    let mut v: Vec<(usize, &Decision)> = p.decisions.iter().enumerate().collect();
    v.sort_by(|(i, a), (j, b)| b.date.cmp(&a.date).then(i.cmp(j)));
    v.into_iter().map(|(_, d)| d).collect()
}

fn github_panels(site: &Site) -> String {
    let skeleton = "<div data-gh-body><div class=\"skeleton\"></div><div class=\"skeleton\" style=\"width:80%\"></div><div class=\"skeleton\" style=\"width:60%\"></div></div>";
    format!(
        "<p class=\"gh-note\" data-gh-note>Reading GitHub's public API in your browser…</p>\n<noscript><p class=\"gh-note\">With \
         JavaScript off, GitHub is not read: use the buttons.</p></noscript>\n<div class=\"grid three\" \
         style=\"margin-top:0.8rem\">\n<section class=\"card\" data-gh=\"pulls\"><h3>Open pull requests <span class=\"tag\" \
         data-gh-count>…</span></h3>{skeleton}<div class=\"actions\">{}{}</div></section>\n<section class=\"card\" \
         data-gh=\"issues\"><h3>Open issues <span class=\"tag\" data-gh-count>…</span></h3>{skeleton}<div \
         class=\"actions\">{}{}</div></section>\n<section class=\"card\" data-gh=\"ci\"><h3>CI on <code>main</code></h3>{skeleton}<div \
         class=\"actions\">{}</div></section>\n</div>\n",
        ext("All pull requests", &site.gh("/pulls"), false),
        ext("Open a pull request", &site.gh("/compare"), false),
        ext("All issues", &site.gh("/issues"), false),
        ext("Report a problem", &site.gh("/issues/new?template=problem.yml"), false),
        ext("All runs", &site.gh("/actions/workflows/ci.yml"), false),
    )
}

fn index(site: &mut Site, p: &Project, log: &[Entry]) {
    let page = "index.html";
    let done = p.pieces.iter().filter(|x| x.state == "done").count();
    let active: Vec<&Piece> = p.pieces.iter().filter(|x| x.state == "active").collect();
    let waiting: Vec<&Question> = p.questions.iter().filter(|q| q.state == "waiting").collect();
    let open_later = p.questions.iter().filter(|q| q.state == "open").count();
    let mut b = String::new();
    b.push_str(&format!(
        "<p class=\"eyebrow\">rwgpuengine · version {}</p>\n<h1>Where the project stands</h1>\n",
        esc(&p.version)
    ));
    let being = if active.is_empty() {
        String::new()
    } else {
        let names: Vec<String> =
            active.iter().map(|x| format!("{} ({})", esc(&x.id), site.line(page, &x.title))).collect();
        format!(" Being built: {}.", names.join(", "))
    };
    let next = project::next_piece(p)
        .map_or(String::new(), |n| format!(" Next: {} ({}).", esc(&n.id), site.line(page, &n.title)));
    b.push_str(&format!(
        "<p class=\"lede\">{} pieces of the plan are done.{being}{next} {} questions wait for the owner's answer.</p>\n",
        project::number_word(done),
        project::number_word(waiting.len())
    ));
    let stats = [
        (done.to_string(), "pieces done", "roadmap.html"),
        (active.len().to_string(), "being built", "roadmap.html"),
        (waiting.len().to_string(), "questions wait for the owner", "#owner"),
        (p.decisions.len().to_string(), "decisions made", "open-questions.html#decided"),
    ];
    b.push_str("<div class=\"stats\">");
    for (k, (n, label, href)) in stats.iter().enumerate() {
        let href = if href.starts_with('#') { href.to_string() } else { rel(page, href) };
        b.push_str(&format!("<div class=\"card stat rise\" style=\"--i:{k}\"><a href=\"{href}\"><b>{n}</b><span>{label}</span></a></div>"));
    }
    b.push_str("</div>\n<div class=\"actions\">");
    b.push_str(&ext("Report a problem", &site.gh("/issues/new?template=problem.yml"), false));
    b.push_str(&ext("Request a feature", &site.gh("/issues/new?template=request.yml"), false));
    b.push_str(&ext("Open an issue", &site.gh("/issues/new/choose"), false));
    b.push_str(&ext("Open a pull request", &site.gh("/compare"), false));
    b.push_str(&ext("The repository", &site.gh(""), false));
    b.push_str("</div>\n");

    b.push_str("<h2 id=\"plan\">The plan</h2>\n");
    b.push_str(&format!(
        "<p>Each piece of work in its track, in the plan's order. The full plan, with what each piece builds and \
         when it is done: <a href=\"{}\">Plan</a>.</p>\n",
        rel(page, "roadmap.html")
    ));
    b.push_str(&drawing(site, p, page));

    b.push_str("<h2 id=\"owner\">Waiting for the owner</h2>\n");
    b.push_str(&format!(
        "<p>Each question has a recommendation. <b>Answer</b> opens a GitHub issue with the question filled in; an \
         agent records the answer through a pull request. {} more {} open, to be decided with later work: <a \
         href=\"{}#open-decided-with-later-work\">all questions</a>.</p>\n<div class=\"qlist\">\n",
        project::number_word(open_later),
        if open_later == 1 { "is" } else { "are" },
        rel(page, "open-questions.html")
    ));
    for (k, q) in waiting.iter().enumerate() {
        b.push_str(&question_card(site, p, page, q, false, k));
    }
    b.push_str("</div>\n");

    b.push_str("<h2 id=\"changed\">What changed last</h2>\n<div class=\"grid two\">\n<section class=\"card\"><h3>In the log</h3><ul class=\"feed\">");
    for e in log.iter().take(8) {
        let href = site.gh(&format!("/blob/main/docs/log/{}#{}", e.file, e.anchor));
        b.push_str(&format!(
            "<li><time datetime=\"{d}\">{d}</time><a href=\"{}\" rel=\"noopener\">{}</a></li>",
            esc(&href),
            site.line(page, &e.title),
            d = esc(&e.date)
        ));
    }
    b.push_str(&format!(
        "</ul><div class=\"actions\">{}</div></section>\n<section class=\"card\"><h3>Decided</h3><ul class=\"feed\">",
        ext("The whole log", &site.gh("/tree/main/docs/log"), false)
    ));
    for d in by_date(p).into_iter().take(6) {
        b.push_str(&format!(
            "<li><time datetime=\"{date}\">{date}</time><span><a href=\"{}#{}\"><code>{}</code></a> {}</span></li>",
            rel(page, "open-questions.html"),
            decision_anchor(&d.id),
            esc(&d.id),
            site.line(page, &project::lead(&d.decision)),
            date = esc(&d.date)
        ));
    }
    b.push_str(&format!(
        "</ul><div class=\"actions\"><a class=\"btn\" href=\"{}#decided\">Every decision</a></div></section>\n</div>\n",
        rel(page, "open-questions.html")
    ));

    b.push_str("<h2 id=\"github\">On GitHub now</h2>\n");
    b.push_str(&github_panels(site));
    site.page(page, "Where the project stands", &b, None);
}

fn roadmap(site: &mut Site, p: &Project) {
    let page = "roadmap.html";
    let mut b = format!(
        "<p class=\"eyebrow\">The plan</p>\n<h1>{}</h1>\n<div class=\"lede\">{}</div>\n",
        esc(&p.title),
        site.text(page, &p.intro)
    );
    b.push_str("<p class=\"source\"><a href=\"index.html#plan\">The plan as a drawing</a></p>\n");
    for t in &p.tracks {
        let pieces: Vec<&Piece> = p.pieces.iter().filter(|x| x.track == t.id).collect();
        b.push_str(&format!("<h2 id=\"{}\">{}</h2>\n", md::slug(&t.title), esc(&t.title)));
        if t.steps {
            let first = pieces.iter().map(|x| x.done.as_str()).min().unwrap_or("");
            let last = pieces.iter().map(|x| x.done.as_str()).max().unwrap_or("");
            b.push_str(&format!(
                "<p>{} steps are built and on <code>main</code> ({first} to {last}).</p>\n",
                project::number_word(pieces.len())
            ));
        }
        if !t.summary.is_empty() {
            b.push_str(&site.text(page, &t.summary));
        }
        b.push_str("<div class=\"grid two\">\n");
        for (k, x) in pieces.iter().enumerate() {
            b.push_str(&format!(
                "<article class=\"card q rise\" style=\"--i:{k}\" id=\"{}\">\n<h3><span class=\"id\">{}</span>{}</h3>\n<p>{}</p>\n",
                piece_anchor(&x.id),
                esc(&x.id),
                site.line(page, &x.title),
                state_chip(&x.state)
            ));
            if !x.what.is_empty() {
                b.push_str(&format!("<p>{}</p>\n", site.line(page, &x.what)));
            }
            let mut facts = Vec::new();
            for (label, v) in [
                ("Done when", &x.done_when),
                ("Runs on", &x.runs_on),
                ("Waits for", &x.waits_for),
                ("Measured", &x.measured),
            ] {
                if !v.is_empty() {
                    facts.push(format!("<span><b>{label}:</b> {}</span>", site.line(page, v)));
                }
            }
            if !x.done.is_empty() {
                facts.push(format!("<span><b>Done:</b> {}</span>", esc(&x.done)));
            }
            b.push_str(&format!("<div class=\"facts\">{}</div>\n", facts.join("")));
            let tags = waits_tags(p, page, x);
            let links: Vec<String> = x
                .links
                .iter()
                .map(|l| {
                    let label = project::record_label(l);
                    let label = if label == "record" { l.split('#').next().unwrap_or(l).to_string() } else { label };
                    format!(
                        "<a class=\"tag\" href=\"{}\">{}</a>",
                        esc(&md::Links::link(&site.mapper("docs/data.md", page), l)),
                        esc(&label)
                    )
                })
                .collect();
            if !tags.is_empty() || !links.is_empty() {
                b.push_str(&format!("<div class=\"meta facts\">{tags}{}</div>\n", links.join("")));
            }
            if !x.detail.is_empty() {
                b.push_str(&format!(
                    "<p><a href=\"#{}-in-detail\">{} in detail</a></p>\n",
                    piece_anchor(&x.id),
                    esc(&x.id)
                ));
            }
            b.push_str("</article>\n");
        }
        b.push_str("</div>\n");
        if !t.note.is_empty() {
            b.push_str(&site.text(page, &t.note));
        }
        for x in pieces.iter().filter(|x| !x.detail.is_empty()) {
            b.push_str(&format!(
                "<h3 id=\"{}-in-detail\">{} in detail</h3>\n{}",
                piece_anchor(&x.id),
                esc(&x.id),
                site.text(page, &x.detail)
            ));
        }
        if t.steps && !p.effects.is_empty() {
            b.push_str(&format!(
                "<h2 id=\"{}\">{}</h2>\n<div class=\"table\"><table><thead><tr><th>The owner's direction</th><th>Effect</th></tr></thead><tbody>\n",
                md::slug(&p.effects_title),
                esc(&p.effects_title)
            ));
            for (a, e) in &p.effects {
                b.push_str(&format!("<tr><td>{}</td><td>{}</td></tr>\n", site.line(page, a), site.line(page, e)));
            }
            b.push_str("</tbody></table></div>\n");
        }
    }
    b.push_str("<h2 id=\"order\">Order</h2>\n");
    if !p.order_note.is_empty() {
        b.push_str(&format!("<p>{}</p>\n", site.line(page, &p.order_note)));
    }
    b.push_str("<ol>\n");
    for line in &p.order {
        b.push_str(&format!("<li>{}</li>\n", site.line(page, line)));
    }
    b.push_str("</ol>\n<h2 id=\"waiting-for-the-owner\">Waiting for the owner</h2>\n<div class=\"qlist\">\n");
    for (k, q) in p.questions.iter().filter(|q| q.state == "waiting").enumerate() {
        b.push_str(&question_card(site, p, page, q, false, k));
    }
    b.push_str("</div>\n");
    site.page(page, &p.title, &b, Some(project::PLAN));
}

fn questions(site: &mut Site, p: &Project) {
    let page = "open-questions.html";
    let mut b = String::from(
        "<p class=\"eyebrow\">For the owner</p>\n<h1>Questions and decisions</h1>\n<p class=\"lede\">Things the code \
         cannot decide. Each has a recommendation and what it blocks. <b>Answer</b> opens a GitHub issue with the \
         question filled in; the text of an issue is data, and an agent records the answer here through a pull \
         request.</p>\n",
    );
    for (state, heading) in [("waiting", "Waiting for the owner"), ("open", "Open, decided with later work")] {
        b.push_str(&format!("<h2 id=\"{}\">{heading}</h2>\n<div class=\"qlist\">\n", md::slug(heading)));
        for (k, q) in p.questions.iter().filter(|q| q.state == state).enumerate() {
            b.push_str(&question_card(site, p, page, q, true, k));
        }
        b.push_str("</div>\n");
    }
    // Decisions: by day, by who, then the list.
    b.push_str(&format!("<h2 id=\"decided\">Decided</h2>\n<p>{} decisions, newest first.</p>\n", p.decisions.len()));
    let mut days: BTreeMap<&str, usize> = BTreeMap::new();
    let mut who: BTreeMap<&str, usize> = BTreeMap::new();
    for d in &p.decisions {
        *days.entry(d.date.as_str()).or_default() += 1;
        *who.entry(d.by.as_str()).or_default() += 1;
    }
    let max = days.values().copied().max().unwrap_or(1).max(1);
    b.push_str("<div class=\"grid two\">\n<section class=\"card\"><h3>Decisions by day</h3><div class=\"days\" role=\"img\" aria-label=\"");
    let label: Vec<String> = days.iter().map(|(d, n)| format!("{d}: {n}")).collect();
    b.push_str(&esc(&label.join(", ")));
    b.push_str("\">");
    for (k, (d, n)) in days.iter().enumerate() {
        b.push_str(&format!(
            "<div class=\"day\"><b>{n}</b><span class=\"col\"><i style=\"height:{}%;--i:{k}\"></i></span><span>{}</span></div>",
            (100 * n / max).max(4),
            esc(&d[5..])
        ));
    }
    b.push_str(
        "</div></section>\n<section class=\"card\"><h3>Who decided</h3><div class=\"who\" role=\"img\" aria-label=\"",
    );
    let label: Vec<String> = project::DECIDERS.iter().map(|w| format!("{w}: {}", who.get(w).unwrap_or(&0))).collect();
    b.push_str(&esc(&label.join(", ")));
    b.push_str("\">");
    let total = p.decisions.len().max(1);
    for w in project::DECIDERS {
        let n = who.get(w).copied().unwrap_or(0);
        if n > 0 {
            b.push_str(&format!("<i class=\"w-{w}\" style=\"width:{}%;background:var(--c)\"></i>", 100 * n / total));
        }
    }
    b.push_str("</div><div class=\"who-legend\">");
    for w in project::DECIDERS {
        b.push_str(&format!("<span class=\"w-{w}\">{w} {}</span>", who.get(w).unwrap_or(&0)));
    }
    b.push_str(
        "</div><p class=\"gh-note\">owner: the project's owner; architect: delegated by the owner; supervisor: the \
         supervising session; agent: a working session, choosing on measured numbers.</p></section>\n</div>\n",
    );
    b.push_str("<div class=\"filter\" data-filter hidden role=\"group\" aria-label=\"Who decided\"><button type=\"button\" aria-pressed=\"true\" data-by=\"\">All</button>");
    for w in project::DECIDERS {
        b.push_str(&format!("<button type=\"button\" aria-pressed=\"false\" data-by=\"{w}\">{w}</button>"));
    }
    b.push_str(&format!(
        "<span class=\"gh-note\" data-shown>{} shown</span></div>\n<ol class=\"decisions\">\n",
        p.decisions.len()
    ));
    for d in by_date(p) {
        let part =
            if d.part { format!("<span class=\"tag\">part of {}</span>", esc(&d.answers)) } else { String::new() };
        let record = if d.record.is_empty() {
            String::new()
        } else {
            let label = project::record_label(&d.record);
            let label = if label == "record" { String::new() } else { format!(": {label}") };
            format!(
                "<div class=\"actions\"><a class=\"btn\" href=\"{}\">Read the record{}</a></div>",
                esc(&md::Links::link(&site.mapper("docs/data.md", page), &d.record)),
                esc(&label)
            )
        };
        b.push_str(&format!(
            "<li class=\"decision\" id=\"{}\" data-by=\"{}\"><div class=\"side\"><span class=\"did\">{}</span><time datetime=\"{date}\">{date}</time><span class=\"tag\">{}</span>{part}</div><div>{}{record}</div></li>\n",
            decision_anchor(&d.id),
            esc(&d.by),
            esc(&d.id),
            esc(&d.by),
            site.text(page, &d.decision),
            date = esc(&d.date)
        ));
    }
    b.push_str("</ol>\n");
    site.page(page, "Questions and decisions", &b, Some(project::QUESTIONS));
}

/// A page rendered from a Markdown file of the repository.
fn markdown_page(site: &mut Site, src: &str, page: &str) -> Result {
    let text = std::fs::read_to_string(root().join(src)).map_err(|e| format!("{src}: {e}"))?;
    let doc = md::parse(&text);
    if let Some(p) = doc.problems.first() {
        return Err(format!("{src}:{}: {} (the project view renders only the subset md.rs reads)", p.line, p.what));
    }
    let title = doc.title().unwrap_or_else(|| src.to_string());
    let m = site.mapper(src, page);
    let body_html = md::html(&doc.blocks, &m);
    let copies = m.copies.into_inner();
    let mut toc = String::new();
    for b in &doc.blocks {
        if let md::Block::Heading { level: 2, id, text } = b {
            toc.push_str(&format!("<li><a href=\"#{}\">{}</a></li>", esc(id), esc(&md::plain(text))));
        }
    }
    let toc = if toc.is_empty() {
        String::new()
    } else {
        format!("<nav class=\"toc\" aria-label=\"On this page\"><ol>{toc}</ol></nav>")
    };
    let body = format!(
        "<p class=\"source\"><a href=\"{}\" rel=\"noopener\">{}</a><a href=\"{}\" rel=\"noopener\">Edit on GitHub</a></p>\n<div class=\"doc\">{toc}<article>\n{body_html}</article></div>\n",
        esc(&site.gh(&format!("/blob/main/{src}"))),
        esc(src),
        esc(&site.gh(&format!("/edit/main/{src}")))
    );
    site.page(page, &title, &body, Some(src));
    for (from, to) in copies {
        let bytes = std::fs::read(root().join(&from)).map_err(|e| format!("{from}: {e}"))?;
        site.put(&to, bytes);
    }
    Ok(())
}

/// `owner/name` from Cargo.toml's `repository`.
pub fn repository(root: &Path) -> Result<String> {
    let text = std::fs::read_to_string(root.join("Cargo.toml")).map_err(|e| e.to_string())?;
    let line = text.lines().find(|l| l.trim_start().starts_with("repository")).ok_or("Cargo.toml has no repository")?;
    let url = line.split('"').nth(1).ok_or("Cargo.toml: repository is not a string")?;
    url.strip_prefix("https://github.com/")
        .map(|s| s.trim_end_matches('/').to_string())
        .ok_or_else(|| format!("Cargo.toml: repository `{url}` is not on GitHub"))
}

/// Every file of the site, by its path in it.
pub fn files(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let (p, problems) = project::load(root)?;
    if let Some(x) = problems.first() {
        return Err(format!("{x} (run `cargo xtask docs --check`)"));
    }
    let tracked = crate::links::tracked(root)?;
    let markdown = crate::tracked_markdown()?;
    let links = Repo::new(&markdown, &tracked);
    let (log, log_problems) = narrative::read_log(root);
    if let Some(x) = log_problems.first() {
        return Err(x.clone());
    }
    let mut site = Site { repo: repository(root)?, tracked: &tracked, links: &links, out: BTreeMap::new() };
    site.put("assets/site.css", CSS.as_bytes().to_vec());
    site.put("assets/site.js", JS.as_bytes().to_vec());
    index(&mut site, &p, &log);
    roadmap(&mut site, &p);
    questions(&mut site, &p);
    let sources: Vec<String> = tracked.iter().filter(|t| t.ends_with(".md") && page_of(t).is_some()).cloned().collect();
    for src in sources {
        if src == "docs/roadmap.md" || src == "docs/open-questions.md" {
            continue;
        }
        let page = page_of(&src).expect("a page");
        markdown_page(&mut site, &src, &page)?;
    }
    Ok(site.out)
}

/// Write the site into `out`. A folder this command made before (or any
/// folder under target/) is replaced; any other must be new or empty.
pub fn write(root: &Path, out: &Path) -> Result<Vec<PathBuf>> {
    let files = files(root)?;
    if out.exists() {
        let ours = out.starts_with(root.join("target"));
        let empty = std::fs::read_dir(out).map(|mut d| d.next().is_none()).unwrap_or(false);
        if !ours && !empty {
            return Err(format!(
                "{} is not empty: the site goes into a new or empty folder, or under target/",
                out.display()
            ));
        }
        if ours {
            std::fs::remove_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        }
    }
    let mut written = Vec::new();
    for (path, bytes) in &files {
        let to = out.join(path);
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&to, bytes).map_err(|e| format!("{}: {e}", to.display()))?;
        written.push(to);
    }
    Ok(written)
}

/// What a page asks for: (attribute, address), from `src=` and `href=`.
fn addresses(html: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for attr in ["src", "href"] {
        let needle = format!(" {attr}=\"");
        let mut rest = html;
        while let Some(i) = rest.find(&needle) {
            let tag_start = rest[..i].rfind('<').unwrap_or(0);
            let tag: String = rest[tag_start + 1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            let after = &rest[i + needle.len()..];
            let end = after.find('"').unwrap_or(after.len());
            out.push((tag, attr.to_string(), after[..end].replace("&amp;", "&")));
            rest = &after[end..];
        }
    }
    out
}

/// The proof of the site, a step of `cargo xtask ci`: built twice, the same
/// bytes; nothing loaded from another host (the script's only addresses are
/// GitHub's); every relative address and anchor found in the site; no path
/// of this machine in any file.
pub fn check(root: &Path) -> Result {
    let a = files(root)?;
    let b = files(root)?;
    if a != b {
        let differ: Vec<&String> = a.keys().filter(|k| a.get(*k) != b.get(*k)).collect();
        return Err(format!("the project view is not the same bytes twice: {differ:?}"));
    }
    let mut ids: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (path, bytes) in &a {
        if path.ends_with(".html") {
            let html = String::from_utf8_lossy(bytes);
            let set = html.split(" id=\"").skip(1).filter_map(|s| s.split('"').next()).map(String::from).collect();
            ids.insert(path, set);
        }
    }
    let mut problems = Vec::new();
    for (path, bytes) in &a {
        let text = String::from_utf8_lossy(bytes);
        if path.ends_with(".js") {
            for (k, _) in text.match_indices("https://") {
                let rest = &text[k..];
                if !(rest.starts_with("https://api.github.com/") || rest.starts_with("https://github.com/")) {
                    problems.push(format!("{path}: an address that is not GitHub's: {}", &rest[..rest.len().min(40)]));
                }
            }
        }
        if path.ends_with(".css") && (text.contains("url(") || text.contains("@import")) {
            problems.push(format!("{path}: the style sheet loads a file (url() or @import)"));
        }
        if !path.ends_with(".html") {
            continue;
        }
        for (tag, attr, addr) in addresses(&text) {
            let loads = tag != "a";
            if addr.starts_with("data:") && loads {
                continue;
            }
            if addr.contains("://") || addr.starts_with("//") || addr.starts_with("mailto:") {
                if loads {
                    problems.push(format!("{path}: <{tag} {attr}> loads from another host: {addr}"));
                }
                continue;
            }
            if addr.starts_with('/') {
                problems.push(format!("{path}: an absolute address, which breaks under a path: {addr}"));
                continue;
            }
            let (file, anchor) = match addr.split_once('#') {
                Some((f, x)) => (f, Some(x)),
                None => (addr.as_str(), None),
            };
            let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
            let target = if file.is_empty() { Some(path.clone()) } else { normalize(dir, file) };
            match target {
                Some(t) if a.contains_key(&t) => {
                    if let Some(x) = anchor.filter(|x| !x.is_empty())
                        && let Some(set) = ids.get(t.as_str())
                        && !set.contains(x)
                    {
                        problems.push(format!("{path}: `{addr}`: {t} has no id `{x}`"));
                    }
                }
                _ => problems.push(format!("{path}: `{addr}` is not a file of the site")),
            }
        }
    }
    if !problems.is_empty() {
        for p in problems.iter().take(30) {
            eprintln!("{p}");
        }
        return Err(format!("{} problems in the project view (above)", problems.len()));
    }
    let dir = root.join("target/project-view-check");
    let written = write(root, &dir)?;
    let machine = crate::dist::Machine::here(root)?;
    crate::dist::check_artifacts(&machine, root, &written)?;
    let bytes: usize = a.values().map(Vec::len).sum();
    eprintln!(
        "project view: {} files, {bytes} bytes, the same twice; nothing from another host; every address found",
        a.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_and_addresses() {
        assert_eq!(page_of("docs/vision.md").as_deref(), Some("vision.html"));
        assert_eq!(page_of("docs/decisions/README.md").as_deref(), Some("decisions/index.html"));
        assert_eq!(
            page_of("docs/handoff/desktop-app/02-what-to-build.md").as_deref(),
            Some("handoff/desktop-app/02-what-to-build.html")
        );
        assert_eq!(page_of("docs/roadmap.md").as_deref(), Some("roadmap.html"));
        assert_eq!(page_of("docs/log/2026-11-30.md"), None);
        assert_eq!(page_of("README.md"), None);
        assert_eq!(rel("handoff/desktop-app/01-the-engine.html", "vision.html"), "../../vision.html");
        assert_eq!(rel("index.html", "assets/site.css"), "assets/site.css");
    }

    #[test]
    fn base64_is_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn addresses_of_a_page() {
        let got = addresses("<link rel=\"x\" href=\"a.css\"><script src=\"b.js\"></script><a href=\"c.html#d\">");
        let got: Vec<(&str, &str)> = got.iter().map(|(t, _, a)| (t.as_str(), a.as_str())).collect();
        assert_eq!(got, [("script", "b.js"), ("link", "a.css"), ("a", "c.html#d")]);
    }
}
