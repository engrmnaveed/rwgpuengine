//! `cargo xtask handoff-pdf`: the desktop app's handover as PDFs, one per part
//! and one with every part, written beside the Markdown in
//! `docs/handoff/desktop-app/` (git ignores them: the Markdown is the source).
//!
//! Each part is rendered by `md.rs`, as the project view renders it, into a
//! page under `target/handoff-pdf/`, and a Chromium browser prints that page
//! (`--headless --print-to-pdf`), with a profile in a temporary folder. The
//! browser is found as the gate's browser check finds one: `RWGPU_BROWSER`,
//! then the usual places, then `PATH`. Without one the command says so and
//! makes nothing. Links in a PDF lead to the Markdown on GitHub, so they work
//! wherever the file is read.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::links::normalize;
use crate::md::{self, esc};
use crate::{Result, root, step};

const DIR: &str = "docs/handoff/desktop-app";
const COMBINED: &str = "rwgpuengine-desktop-app-handover";

/// A Chromium browser: `RWGPU_BROWSER`, the usual places, then `PATH`.
pub fn browser() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RWGPU_BROWSER").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let fixed: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ]
    } else if cfg!(windows) {
        &[
            "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
            "C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe",
            "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
        ]
    } else {
        &[]
    };
    if let Some(p) = fixed.iter().map(PathBuf::from).find(|p| p.is_file()) {
        return Some(p);
    }
    let finder = if cfg!(windows) { "where" } else { "which" };
    for name in ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge"] {
        if let Ok(o) = Command::new(finder).arg(name).output()
            && o.status.success()
            && let Some(line) = String::from_utf8_lossy(&o.stdout).lines().next()
        {
            return Some(PathBuf::from(line.trim()));
        }
    }
    None
}

/// Links of a PDF: a relative one leads to the file on GitHub; an SVG image
/// is put inside the page.
struct ToGitHub {
    repo: String,
    src: String,
}

impl md::Links for ToGitHub {
    fn link(&self, href: &str) -> String {
        if href.contains("://") || href.starts_with("mailto:") || href.starts_with('#') {
            return href.to_string();
        }
        let (path, anchor) = match href.split_once('#') {
            Some((p, a)) => (p, format!("#{a}")),
            None => (href, String::new()),
        };
        let dir = self.src.rsplit_once('/').map_or("", |(d, _)| d);
        match normalize(dir, path.trim_end_matches('/')) {
            Some(t) => {
                let kind = if path.ends_with('/') || !t.contains('.') { "tree" } else { "blob" };
                format!("https://github.com/{}/{kind}/main/{t}{anchor}", self.repo)
            }
            None => href.to_string(),
        }
    }

    fn image(&self, src: &str) -> String {
        let dir = self.src.rsplit_once('/').map_or("", |(d, _)| d);
        let Some(t) = normalize(dir, src) else { return src.to_string() };
        match std::fs::read(root().join(&t)) {
            Ok(b) if t.ends_with(".svg") => format!("data:image/svg+xml;base64,{}", crate::site::base64(&b)),
            Ok(b) if t.ends_with(".png") => format!("data:image/png;base64,{}", crate::site::base64(&b)),
            _ => src.to_string(),
        }
    }
}

/// The parts, in order: the README first, then the numbered parts.
fn parts(root: &Path) -> Result<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(root.join(DIR))
        .map_err(|e| format!("{DIR}: {e}"))?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".md"))
        .collect();
    names.sort_by_key(|n| (n != "README.md", n.clone()));
    Ok(names)
}

/// A page to print: the project view's style, its light colours, A4.
fn page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\" data-theme=\"light\">\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<style>\n{}\n\
         @page {{ size: A4; margin: 16mm 15mm 18mm; }}\nbody {{ background: #fff; font-size: 10.5pt; }}\nmain {{ max-width: none; \
         padding: 0; }}\n.part + .part {{ break-before: page; }}\nh1 {{ font-size: 21pt; }} h2 {{ font-size: 14pt; break-after: avoid; }} \
         h3 {{ break-after: avoid; }}\n.anchor {{ display: none; }}\na {{ color: #2a66b3; }}\n</style>\n</head>\n<body>\n<main>\n{body}</main>\n\
         </body>\n</html>\n",
        esc(title),
        include_str!("site/site.css")
    )
}

/// `cargo xtask handoff-pdf`.
pub fn run() -> Result {
    step("handoff: the desktop app's handover as PDFs");
    let root = root();
    let Some(chrome) = browser() else {
        eprintln!(
            "skipped: no Chromium browser was found (set RWGPU_BROWSER to one); no PDF was made. The Markdown in {DIR} \
             is the handover; the PDFs are copies for people."
        );
        return Ok(());
    };
    let repo = crate::site::repository(&root)?;
    let scratch = root.join("target/handoff-pdf");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
    let mut all = String::new();
    let mut jobs: Vec<(PathBuf, PathBuf)> = Vec::new();
    for name in parts(&root)? {
        let src = format!("{DIR}/{name}");
        let text = std::fs::read_to_string(root.join(&src)).map_err(|e| format!("{src}: {e}"))?;
        let doc = md::parse(&text);
        if let Some(p) = doc.problems.first() {
            return Err(format!("{src}:{}: {}", p.line, p.what));
        }
        let links = ToGitHub { repo: repo.clone(), src: src.clone() };
        let body = format!("<section class=\"part\">\n{}</section>\n", md::html(&doc.blocks, &links));
        all.push_str(&body);
        let stem = name.trim_end_matches(".md");
        let html = scratch.join(format!("{stem}.html"));
        std::fs::write(&html, page(&doc.title().unwrap_or_else(|| stem.to_string()), &body))
            .map_err(|e| e.to_string())?;
        jobs.push((html, root.join(DIR).join(format!("{stem}.pdf"))));
    }
    let html = scratch.join(format!("{COMBINED}.html"));
    std::fs::write(&html, page("Handover: the desktop app", &all)).map_err(|e| e.to_string())?;
    jobs.push((html, root.join(DIR).join(format!("{COMBINED}.pdf"))));

    let profile = scratch.join("profile");
    let mut made = Vec::new();
    for (html, pdf) in &jobs {
        let _ = std::fs::remove_file(pdf);
        let p = html.to_string_lossy().replace('\\', "/");
        let url = if p.starts_with('/') { format!("file://{p}") } else { format!("file:///{p}") }.replace(' ', "%20");
        let out = Command::new(&chrome)
            .args([
                "--headless",
                "--disable-gpu",
                "--no-first-run",
                "--no-default-browser-check",
                "--no-pdf-header-footer",
            ])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(format!("--print-to-pdf={}", pdf.display()))
            .arg(&url)
            .output()
            .map_err(|e| format!("{}: {e}", chrome.display()))?;
        let size = std::fs::metadata(pdf).map(|m| m.len()).unwrap_or(0);
        if !out.status.success() || size == 0 {
            return Err(format!(
                "the browser made no PDF of {} ({}): {}",
                crate::display(html),
                out.status,
                String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")
            ));
        }
        made.push(pdf.clone());
    }
    let _ = std::fs::remove_dir_all(&profile);
    // A PDF is shared with people: it must hold no path of this machine.
    crate::dist::check_artifacts(&crate::dist::Machine::here(&root)?, &root, &made)?;
    eprintln!("\nthe handover as PDFs, beside its Markdown (git ignores them):");
    for p in &made {
        eprintln!("  {} ({} bytes)", crate::display(p), std::fs::metadata(p).map(|m| m.len()).unwrap_or(0));
    }
    Ok(())
}
