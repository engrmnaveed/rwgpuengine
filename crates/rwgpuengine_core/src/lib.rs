//! `rwgpuengine_core` — dependency-free foundations shared by every rwgpuengine crate.
//!
//! Everything here is owned code with zero external dependencies:
//!
//! - [`json`]: a small JSON value with deterministic (insertion-ordered) output
//!   and a strict parser. Used for every `--json` output.
//! - [`diag`]: diagnostics with stable codes, file/line/column and fix hints,
//!   rendered rustc-style for humans or as JSON for agents.
//! - [`codes`]: the registry of every stable diagnostic code (`rwgpu explain`).
//! - [`limits`]: the engine's limits on a project's sizes, on work and on the event log, in one table.
//! - [`rng`]: seeded PCG32, identical on every platform.
//! - [`hash`]: FNV-1a 64 for state and image hashes.
//! - [`color`]: RGBA8 colors and hex parsing.
//! - [`math`]: sine and cosine built from exact operations, identical on every platform.
//! - [`text`]: edit distance and "did you mean" suggestions.

pub mod codes;
pub mod color;
pub mod diag;
pub mod hash;
pub mod json;
pub mod limits;
pub mod math;
pub mod rng;
pub mod text;

/// The engine version, shared by every crate and printed in all JSON output.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The GitHub repository (`owner/name`) that publishes releases and hosts the
/// engine crate for out-of-repo game code (Q25, Q36).
pub const REPOSITORY: &str = "engrmnaveed/rwgpuengine";

/// Version of the `--json` output envelope. Bump on breaking changes to the
/// shape of command output (see docs/conventions.md#json-output).
///
/// 2: the first key, which names the tool, is `rwgpu` (it was `slate`; ADR 0019).
pub const JSON_FORMAT_VERSION: u32 = 2;

/// Version of the machine-readable release notes format (`releases/<v>.toml`
/// and `release-notes.json`; ADR 0045).
pub const RELEASE_NOTES_FORMAT_VERSION: u32 = 1;

/// Parse an engine version string: `MAJOR.MINOR.PATCH` (recommended) or legacy
/// shorthand `MAJOR.MINOR`. Rejects empty parts, non-ASCII digits, leading
/// zeros on multi-digit components (e.g. `01`), and extra components.
pub fn parse_engine_version(s: &str) -> Option<(u32, u32, Option<u32>)> {
    let mut parts = s.split('.');
    let parse_num = |p: &str| -> Option<u32> {
        if p.is_empty() || (p.len() > 1 && p.starts_with('0')) || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse().ok()
    };
    let major = parse_num(parts.next()?)?;
    let minor = parse_num(parts.next()?)?;
    let patch = match parts.next() {
        Some(p) => Some(parse_num(p)?),
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Platform slug used in release archive names and `rwgpu version --json`
/// (e.g. `macos-aarch64`, `linux-x86_64`, `windows-x86_64`).
pub fn platform_slug() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// A text only the `rwgpu` command prints (`rwgpu explain`, the generated
/// reference, the JSON schemas): empty in a wasm build, where no page shows
/// it (ADR 0032). Evaluated where a constant is made, so the text is not in
/// the web module at all.
pub const fn cli_text(text: &'static str) -> &'static str {
    if cfg!(target_arch = "wasm32") { "" } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_engine_version_accepts_major_minor_and_patch_only() {
        assert_eq!(parse_engine_version("0.1"), Some((0, 1, None)));
        assert_eq!(parse_engine_version("0.2.0"), Some((0, 2, Some(0))));
        assert_eq!(parse_engine_version("1.12.34"), Some((1, 12, Some(34))));
        for bad in ["", "0", "0.1.2.3", "01.2.0", "0.02.0", "0.2.x", "v0.2.0", "0.2.", ".0.2", "0.-1.0"] {
            assert_eq!(parse_engine_version(bad), None, "expected None for `{bad}`");
        }
    }
}
