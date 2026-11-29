//! The texts only the `rwgpu` command prints stay out of the web builds
//! (ADR 0032): each code's explanation (`rwgpu explain`), each table's doc
//! and each optional key's doc (the reference and the JSON schemas), and each
//! limit's doc (the reference). A wasm build makes them empty
//! (`rwgpuengine_core::cli_text`); this looks for every one of them in a built
//! module, so one that comes back by another road is found.
//!
//! A required key's doc stays: the hint of a missing key says it. The event
//! kinds' docs (`EVENT_DOCS`) are read only by the command, so the linker
//! leaves them out without help.

use std::collections::BTreeSet;
use std::path::Path;

use rwgpuengine_core::{codes, limits};
use rwgpuengine_data::schema;

use crate::Result;

/// Bytes of a text's start looked up at each place in the module; a text
/// shorter than this is not looked for (a few words can be a message too).
const PROBE: usize = 24;

/// Every text only the command prints, with what it is.
fn texts() -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    for c in codes::ALL {
        out.push((format!("the explanation of {}", c.code), c.explain));
    }
    for s in schema::ALL_SPECS {
        out.push((format!("the doc of {}", s.title), s.doc));
        for f in s.fields.iter().filter(|f| !f.required) {
            out.push((format!("the doc of {} `{}`", s.title, f.name), f.doc));
        }
    }
    for l in limits::ALL {
        out.push((format!("the doc of the limit '{}'", l.name), l.doc));
    }
    out
}

/// What of [`texts`] is in `bytes`: one pass over the module, each place's
/// first [`PROBE`] bytes looked up among the texts' starts, then the whole
/// text compared where one matches.
fn found_in(bytes: &[u8]) -> (usize, Vec<String>) {
    let texts: Vec<(String, &[u8])> =
        texts().into_iter().filter(|(_, t)| t.len() >= PROBE).map(|(what, t)| (what, t.as_bytes())).collect();
    let starts: BTreeSet<&[u8]> = texts.iter().map(|(_, t)| &t[..PROBE]).collect();
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    for (at, window) in bytes.windows(PROBE).enumerate() {
        if !starts.contains(window) {
            continue;
        }
        for (i, (_, t)) in texts.iter().enumerate() {
            if &t[..PROBE] == window && bytes[at..].starts_with(t) {
                seen.insert(i);
            }
        }
    }
    (texts.len(), seen.into_iter().map(|i| texts[i].0.clone()).collect())
}

/// Fail if a text only the command prints is in the module at `module`.
pub fn check(module: &Path) -> Result {
    let bytes = std::fs::read(module).map_err(|e| format!("{}: {e}", crate::display(module)))?;
    let (looked, found) = found_in(&bytes);
    if found.is_empty() {
        eprintln!("ok: none of the {looked} texts only `rwgpu` prints is in {}", crate::display(module));
        return Ok(());
    }
    let shown: Vec<&str> = found.iter().take(5).map(String::as_str).collect();
    Err(format!(
        "{}: {} text(s) only `rwgpu` prints are in the web module ({}{}). They are empty in a wasm build \
         through `rwgpuengine_core::cli_text` (ADR 0032): a new one goes through it too",
        crate::display(module),
        found.len(),
        shown.join("; "),
        if found.len() > shown.len() { "; ..." } else { "" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_only_the_command_prints_is_found_and_a_message_is_not() {
        let explain = codes::FILE_NOT_FOUND.explain;
        let module = [b"\0\0some message\0".as_slice(), explain.as_bytes(), b"\0"].concat();
        let (looked, found) = found_in(&module);
        assert!(looked > 200, "{looked}");
        assert_eq!(found, ["the explanation of E0001"]);
        assert!(found_in(b"\0E0001file-not-foundFile not found\0").1.is_empty());
    }
}
