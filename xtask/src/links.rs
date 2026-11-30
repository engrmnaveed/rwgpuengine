//! The link check, part of `cargo xtask docs --check`: every relative link and
//! every `#anchor` in the Markdown git tracks resolves. A link resolves when
//! it names a tracked file, or a folder that holds tracked files; an anchor
//! when the Markdown it points into has a heading with that id, as GitHub
//! makes ids ([`crate::md::slug`]). On a file that is not Markdown only a
//! line anchor (`#L12`, `#L12-L20`) is accepted.
//!
//! Addresses with a scheme (`https:`, `mailto:`) are not fetched: the check
//! needs no network.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::Result;
use crate::md;

/// One link that does not resolve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broken {
    pub file: String,
    pub line: usize,
    pub href: String,
    pub why: String,
}

impl std::fmt::Display for Broken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: `{}`: {}", self.file, self.line, self.href, self.why)
    }
}

/// The files git tracks under `root`, as `/`-separated paths.
pub fn tracked(root: &Path) -> Result<BTreeSet<String>> {
    let out = std::process::Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git ls-files failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(out
        .stdout
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect())
}

/// What a link may point at: the tracked files, their folders, and the
/// tracked Markdown's text (for anchors).
pub struct Repo<'a> {
    tracked: &'a BTreeSet<String>,
    dirs: BTreeSet<String>,
    files: &'a BTreeMap<String, String>,
    anchors: std::cell::RefCell<BTreeMap<String, Vec<String>>>,
}

impl<'a> Repo<'a> {
    /// `files` maps a tracked Markdown file's path to its text.
    pub fn new(files: &'a BTreeMap<String, String>, tracked: &'a BTreeSet<String>) -> Repo<'a> {
        let dirs = tracked
            .iter()
            .flat_map(|p| {
                let parts: Vec<&str> = p.split('/').collect();
                (1..parts.len()).map(move |k| parts[..k].join("/"))
            })
            .collect();
        Repo { tracked, dirs, files, anchors: Default::default() }
    }

    pub fn is_file(&self, path: &str) -> bool {
        self.tracked.contains(path)
    }

    pub fn is_dir(&self, path: &str) -> bool {
        path.is_empty() || self.dirs.contains(path)
    }

    fn anchors_of(&self, path: &str) -> Option<Vec<String>> {
        if let Some(a) = self.anchors.borrow().get(path) {
            return Some(a.clone());
        }
        let a = md::parse(self.files.get(path)?).anchors;
        self.anchors.borrow_mut().insert(path.to_string(), a.clone());
        Some(a)
    }

    /// Why `href`, written in a file of the folder `dir` (or in the file
    /// `file` itself for `#anchor`), does not resolve; `None` when it does.
    /// Addresses with a scheme are not looked at.
    pub fn why_broken(&self, file: &str, href: &str) -> Option<String> {
        if href.contains("://") || href.starts_with("mailto:") {
            return None;
        }
        let dir = file.rsplit_once('/').map_or("", |(d, _)| d);
        let (path, anchor) = match href.split_once('#') {
            Some((p, a)) => (p, Some(a)),
            None => (href, None),
        };
        if path.starts_with('/') {
            return Some("an absolute path: write it relative to this file".into());
        }
        let target = if path.is_empty() { Some(file.to_string()) } else { normalize(dir, path.trim_end_matches('/')) };
        let Some(target) = target else {
            return Some("leads out of the repository".into());
        };
        let (is_file, is_dir) = (self.is_file(&target), self.is_dir(&target));
        if !is_file && !is_dir {
            return Some("no tracked file or folder there".into());
        }
        if path.ends_with('/') && is_file {
            return Some("a file, written as a folder".into());
        }
        let anchor = anchor?;
        if anchor.is_empty() {
            return Some("an empty anchor".into());
        }
        let md_file = if is_dir {
            let readme = if target.is_empty() { "README.md".to_string() } else { format!("{target}/README.md") };
            self.is_file(&readme).then_some(readme)
        } else {
            target.ends_with(".md").then(|| target.clone())
        };
        match md_file {
            Some(m) => match self.anchors_of(&m) {
                Some(list) if list.iter().any(|a| a == anchor) => None,
                Some(_) => Some(format!("no heading in {m} has the id `{anchor}`")),
                None => Some(format!("{m} is not read by the check")),
            },
            None if is_line_anchor(anchor) => None,
            None => Some("an anchor on a file that is not Markdown".into()),
        }
    }
}

/// Every tracked Markdown file's links, checked.
pub fn check(repo: &Repo) -> Vec<Broken> {
    let mut broken = Vec::new();
    for (file, text) in repo.files {
        for t in &md::parse(text).links {
            if let Some(why) = repo.why_broken(file, &t.href) {
                broken.push(Broken { file: file.clone(), line: t.line, href: t.href.clone(), why });
            }
        }
    }
    broken
}

fn is_line_anchor(a: &str) -> bool {
    let one = |s: &str| s.strip_prefix('L').is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    match a.split_once('-') {
        Some((x, y)) => one(x) && one(y),
        None => one(a),
    }
}

/// `path` relative to the folder `dir`, with `.` and `..` resolved; `None`
/// when it leads above the repository.
pub fn normalize(dir: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            x => parts.push(x),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_anchors() {
        let files: BTreeMap<String, String> = [
            ("README.md", "# Top\n\n[a](docs/a.md#part-one) [b](docs/a.md#nothing) [c](docs/) [d](missing.md)\n"),
            (
                "docs/a.md",
                "# A\n\n## Part one\n\n[up](../README.md#top) [out](../../x.md) [self](#a) [code](../src/x.rs#L3-L9)\n",
            ),
        ]
        .into_iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        let tracked: BTreeSet<String> = ["README.md", "docs/a.md", "src/x.rs"].into_iter().map(String::from).collect();
        let got: Vec<String> =
            check(&Repo::new(&files, &tracked)).iter().map(|b| format!("{}:{} {}", b.file, b.line, b.href)).collect();
        assert_eq!(got, ["README.md:3 docs/a.md#nothing", "README.md:3 missing.md", "docs/a.md:5 ../../x.md"]);
    }

    #[test]
    fn paths() {
        assert_eq!(normalize("docs/decisions", "../vision.md").as_deref(), Some("docs/vision.md"));
        assert_eq!(normalize("docs", "../../x"), None);
        assert_eq!(normalize("", "docs/./a.md").as_deref(), Some("docs/a.md"));
    }
}
