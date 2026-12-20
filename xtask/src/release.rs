//! Machine-readable release notes, three-system archive packaging, and
//! verification (piece E3, ADR 0045, Q25).
//!
//! - `releases/<version>.toml`: source of truth for each release's notes:
//!   issues fixed (`fixes`), limits lifted (`limits_lifted`), additions
//!   (`adds`), whether existing state hashes change (`changes_state_hashes` +
//!   `hash_changes`), and structured `[[migration]]` steps.
//! - `cargo xtask release-check`: validates every `releases/*.toml` file and
//!   round-trips its JSON/Markdown output (part of `cargo xtask ci`).
//! - `cargo xtask release-pack --out DIR [--version V]`: runs `cargo xtask dist`,
//!   verifies every binary has no path of this machine, stages the platform
//!   folder, creates `rwgpu-<version>-<platform>.(tar.gz|zip)` + SHA-256 +
//!   asset manifest, and smoke-tests the unpacked `rwgpu version --json`.
//! - `cargo xtask release-notes --notes FILE --bundle-dir DIR --out DIR`:
//!   verifies every archive's SHA-256 and writes `release-notes.json`,
//!   `release-notes.toml`, `release-notes.md`, and `SHA256SUMS.txt`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use rwgpuengine_core::diag::SourceFile;
use rwgpuengine_core::json::Json;
use rwgpuengine_data::node::{Node, NodeKind, Table, parse_toml};

use crate::{Result, dist, file_size, root, step};

/// One migration entry in a release notes file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Migration {
    pub from: String,
    pub to: String,
    pub summary: String,
    pub steps: Vec<String>,
}

/// One packaged release archive on a platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub platform: String,
    pub kind: String,
    pub bytes: u64,
    pub sha256: String,
}

/// Parsed, validated machine-readable release notes (`releases/<v>.toml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseNotes {
    pub format: u32,
    pub version: String,
    pub tag: String,
    pub date: String,
    pub summary: String,
    pub fixes: Vec<u64>,
    pub limits_lifted: Vec<String>,
    pub adds: Vec<String>,
    pub changes_state_hashes: bool,
    pub hash_changes: Vec<String>,
    pub migrations: Vec<Migration>,
}

impl ReleaseNotes {
    /// Parse and strictly validate a `releases/<version>.toml` file.
    pub fn parse_toml(path: &str, text: &str) -> Result<Self> {
        let src = SourceFile::new(path.to_string(), text.to_string());
        let root_tbl = parse_toml(&src).map_err(|d| d.render_human())?;

        const ALLOWED: &[&str] = &[
            "format",
            "version",
            "tag",
            "date",
            "summary",
            "fixes",
            "limits_lifted",
            "adds",
            "changes_state_hashes",
            "hash_changes",
            "migration",
        ];
        for e in &root_tbl.entries {
            if !ALLOWED.contains(&e.key.as_str()) {
                return Err(format!("{path}: unknown key `{}` in release notes", e.key));
            }
        }

        let format = req_u64(&root_tbl, path, "format")? as u32;
        if format != rwgpuengine_core::RELEASE_NOTES_FORMAT_VERSION {
            return Err(format!(
                "{path}: unsupported release notes format {format} (expected {})",
                rwgpuengine_core::RELEASE_NOTES_FORMAT_VERSION
            ));
        }

        let version = req_str(&root_tbl, path, "version")?;
        let Some((_, _, Some(_))) = rwgpuengine_core::parse_engine_version(&version) else {
            return Err(format!("{path}: `version` must be MAJOR.MINOR.PATCH (got `{version}`)"));
        };
        let tag = req_str(&root_tbl, path, "tag")?;
        let expected_tag = format!("v{version}");
        if tag != expected_tag {
            return Err(format!("{path}: `tag` must be `{expected_tag}` (got `{tag}`)"));
        }

        let date = req_str(&root_tbl, path, "date")?;
        if date != "unreleased" && !is_iso_date(&date) {
            return Err(format!("{path}: `date` must be `unreleased` or YYYY-MM-DD (got `{date}`)"));
        }

        let summary = req_str(&root_tbl, path, "summary")?;
        if summary.trim().is_empty() {
            return Err(format!("{path}: `summary` must not be empty"));
        }

        let fixes = req_u64_list(&root_tbl, path, "fixes")?;
        let mut seen = BTreeSet::new();
        for &n in &fixes {
            if n == 0 {
                return Err(format!("{path}: `fixes` issue numbers must be >= 1"));
            }
            if !seen.insert(n) {
                return Err(format!("{path}: duplicate issue number {n} in `fixes`"));
            }
        }

        let limits_lifted = req_str_list(&root_tbl, path, "limits_lifted")?;
        let adds = req_str_list(&root_tbl, path, "adds")?;
        let changes_state_hashes = req_bool(&root_tbl, path, "changes_state_hashes")?;
        let hash_changes = req_str_list(&root_tbl, path, "hash_changes")?;
        if changes_state_hashes && hash_changes.is_empty() {
            return Err(format!("{path}: `changes_state_hashes = true` requires at least one entry in `hash_changes`"));
        }
        if !changes_state_hashes && !hash_changes.is_empty() {
            return Err(format!("{path}: `hash_changes` must be empty when `changes_state_hashes = false`"));
        }

        let mut migrations = Vec::new();
        if let Some(node) = root_tbl.get("migration") {
            let NodeKind::Array(items) = &node.kind else {
                return Err(format!("{path}: `migration` must be an array of `[[migration]]` tables"));
            };
            for (idx, item) in items.iter().enumerate() {
                let NodeKind::Table(t) = &item.kind else {
                    return Err(format!("{path}: `migration[{idx}]` must be a table"));
                };
                for e in &t.entries {
                    if !matches!(e.key.as_str(), "from" | "to" | "summary" | "steps") {
                        return Err(format!("{path}: unknown key `{}` in `[[migration]]` #{idx}", e.key));
                    }
                }
                let from = req_str(t, path, "from")?;
                let to = req_str(t, path, "to")?;
                if rwgpuengine_core::parse_engine_version(&from).is_none() {
                    return Err(format!("{path}: `migration[{idx}].from` must be a version (got `{from}`)"));
                }
                if rwgpuengine_core::parse_engine_version(&to).is_none() {
                    return Err(format!("{path}: `migration[{idx}].to` must be a version (got `{to}`)"));
                }
                let m_summary = req_str(t, path, "summary")?;
                let steps = req_str_list(t, path, "steps")?;
                if steps.is_empty() {
                    return Err(format!("{path}: `migration[{idx}].steps` must not be empty"));
                }
                migrations.push(Migration { from, to, summary: m_summary, steps });
            }
        }

        Ok(ReleaseNotes {
            format,
            version,
            tag,
            date,
            summary,
            fixes,
            limits_lifted,
            adds,
            changes_state_hashes,
            hash_changes,
            migrations,
        })
    }

    /// Render the machine-readable `release-notes.json` object.
    pub fn to_json(&self, assets: &[ReleaseAsset]) -> Json {
        let fixes: Vec<Json> = self.fixes.iter().map(|&n| Json::from(n as i64)).collect();
        let limits: Vec<Json> = self.limits_lifted.iter().map(Json::from).collect();
        let adds: Vec<Json> = self.adds.iter().map(Json::from).collect();
        let hash_changes: Vec<Json> = self.hash_changes.iter().map(Json::from).collect();
        let migrations: Vec<Json> = self
            .migrations
            .iter()
            .map(|m| {
                Json::object()
                    .with("from", m.from.as_str())
                    .with("to", m.to.as_str())
                    .with("summary", m.summary.as_str())
                    .with("steps", m.steps.iter().map(Json::from).collect::<Vec<_>>())
            })
            .collect();
        let assets_j: Vec<Json> = assets
            .iter()
            .map(|a| {
                Json::object()
                    .with("name", a.name.as_str())
                    .with("platform", a.platform.as_str())
                    .with("kind", a.kind.as_str())
                    .with("bytes", a.bytes as i64)
                    .with("sha256", a.sha256.as_str())
            })
            .collect();
        Json::object()
            .with("format", self.format as i64)
            .with("repository", rwgpuengine_core::REPOSITORY)
            .with("version", self.version.as_str())
            .with("tag", self.tag.as_str())
            .with("date", self.date.as_str())
            .with("summary", self.summary.as_str())
            .with("fixes", fixes)
            .with("limits_lifted", limits)
            .with("adds", adds)
            .with("changes_state_hashes", self.changes_state_hashes)
            .with("hash_changes", hash_changes)
            .with("migrations", migrations)
            .with("assets", assets_j)
    }

    /// Read `release-notes.json` back into structured values (proves a program
    /// can read issues fixed, limits lifted, migrations, and assets back).
    pub fn from_json(j: &Json) -> Result<(Self, Vec<ReleaseAsset>)> {
        let s = |k: &str| -> Result<String> {
            j.get(k).and_then(Json::as_str).map(str::to_string).ok_or_else(|| format!("missing string `{k}`"))
        };
        let u = |k: &str| -> Result<u64> {
            j.get(k)
                .and_then(Json::as_f64)
                .filter(|v| *v >= 0.0 && v.fract() == 0.0)
                .map(|v| v as u64)
                .ok_or_else(|| format!("missing integer `{k}`"))
        };
        let strs = |k: &str| -> Result<Vec<String>> {
            let Some(Json::Arr(items)) = j.get(k) else {
                return Err(format!("missing array `{k}`"));
            };
            items.iter().map(|v| v.as_str().map(str::to_string).ok_or_else(|| format!("non-string in `{k}`"))).collect()
        };
        let fixes = match j.get("fixes") {
            Some(Json::Arr(items)) => items
                .iter()
                .map(|v| {
                    v.as_f64()
                        .filter(|n| *n >= 1.0 && n.fract() == 0.0)
                        .map(|n| n as u64)
                        .ok_or_else(|| "invalid issue number in `fixes`".to_string())
                })
                .collect::<Result<Vec<_>>>()?,
            _ => return Err("missing array `fixes`".into()),
        };
        let changes_state_hashes =
            j.get("changes_state_hashes").and_then(Json::as_bool).ok_or("missing bool `changes_state_hashes`")?;
        let migrations = match j.get("migrations") {
            Some(Json::Arr(items)) => items
                .iter()
                .map(|m| {
                    let ms = |k: &str| {
                        m.get(k)
                            .and_then(Json::as_str)
                            .map(str::to_string)
                            .ok_or_else(|| format!("missing migration `{k}`"))
                    };
                    let steps = match m.get("steps") {
                        Some(Json::Arr(st)) => st
                            .iter()
                            .map(|v| v.as_str().map(str::to_string).ok_or_else(|| "non-string step".to_string()))
                            .collect::<Result<Vec<_>>>()?,
                        _ => return Err("missing migration `steps`".into()),
                    };
                    Ok(Migration { from: ms("from")?, to: ms("to")?, summary: ms("summary")?, steps })
                })
                .collect::<Result<Vec<_>>>()?,
            _ => return Err("missing array `migrations`".into()),
        };
        let assets = match j.get("assets") {
            Some(Json::Arr(items)) => items
                .iter()
                .map(|a| {
                    let as_s = |k: &str| {
                        a.get(k)
                            .and_then(Json::as_str)
                            .map(str::to_string)
                            .ok_or_else(|| format!("missing asset `{k}`"))
                    };
                    let bytes = a
                        .get("bytes")
                        .and_then(Json::as_f64)
                        .filter(|n| *n >= 0.0 && n.fract() == 0.0)
                        .map(|n| n as u64)
                        .ok_or("missing asset `bytes`")?;
                    Ok(ReleaseAsset {
                        name: as_s("name")?,
                        platform: as_s("platform")?,
                        kind: as_s("kind")?,
                        bytes,
                        sha256: as_s("sha256")?,
                    })
                })
                .collect::<Result<Vec<_>>>()?,
            _ => return Err("missing array `assets`".into()),
        };
        let notes = ReleaseNotes {
            format: u("format")? as u32,
            version: s("version")?,
            tag: s("tag")?,
            date: s("date")?,
            summary: s("summary")?,
            fixes,
            limits_lifted: strs("limits_lifted")?,
            adds: strs("adds")?,
            changes_state_hashes,
            hash_changes: strs("hash_changes")?,
            migrations,
        };
        Ok((notes, assets))
    }

    /// Render human-readable GitHub Release Markdown with the machine-readable
    /// TOML block embedded under `<!-- rwgpu-release-notes -->`.
    pub fn to_markdown(&self, raw_toml: &str, assets: &[ReleaseAsset]) -> String {
        let mut out = format!("# rwgpuengine {} ({})\n\n{}\n", self.version, self.date, self.summary);
        out.push_str("\n## Issues fixed\n\n");
        if self.fixes.is_empty() {
            out.push_str("- None.\n");
        } else {
            for n in &self.fixes {
                out.push_str(&format!("- #{n}\n"));
            }
        }
        if !self.limits_lifted.is_empty() {
            out.push_str("\n## Limits lifted\n\n");
            for item in &self.limits_lifted {
                out.push_str(&format!("- {item}\n"));
            }
        }
        if !self.adds.is_empty() {
            out.push_str("\n## Added\n\n");
            for item in &self.adds {
                out.push_str(&format!("- {item}\n"));
            }
        }
        out.push_str("\n## Determinism and state hashes\n\n");
        if self.changes_state_hashes {
            out.push_str("This release changes existing state hashes:\n\n");
            for h in &self.hash_changes {
                out.push_str(&format!("- {h}\n"));
            }
        } else {
            out.push_str("No existing game state hashes change in this release.\n");
        }
        if !self.migrations.is_empty() {
            out.push_str("\n## Migrations\n\n");
            for m in &self.migrations {
                out.push_str(&format!("### {} -> {}\n\n{}\n\n", m.from, m.to, m.summary));
                for step in &m.steps {
                    out.push_str(&format!("1. {step}\n"));
                }
                out.push('\n');
            }
        }
        if !assets.is_empty() {
            out.push_str("\n## Archives\n\n| file | platform | bytes | sha256 |\n|---|---|---:|---|\n");
            for a in assets {
                out.push_str(&format!("| `{}` | `{}` | {} | `{}` |\n", a.name, a.platform, a.bytes, a.sha256));
            }
        }
        out.push_str(&format!(
            "\n## Machine-readable notes\n\n<!-- rwgpu-release-notes -->\n```toml\n{}\n```\n",
            raw_toml.trim()
        ));
        out
    }
}

fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

fn req_node<'a>(t: &'a Table, path: &str, key: &str) -> Result<&'a Node> {
    t.get(key).ok_or_else(|| format!("{path}: missing required key `{key}`"))
}

fn req_str(t: &Table, path: &str, key: &str) -> Result<String> {
    match &req_node(t, path, key)?.kind {
        NodeKind::Str(s) => Ok(s.clone()),
        _ => Err(format!("{path}: `{key}` must be a string")),
    }
}

fn req_bool(t: &Table, path: &str, key: &str) -> Result<bool> {
    match &req_node(t, path, key)?.kind {
        NodeKind::Bool(b) => Ok(*b),
        _ => Err(format!("{path}: `{key}` must be a boolean")),
    }
}

fn req_u64(t: &Table, path: &str, key: &str) -> Result<u64> {
    match &req_node(t, path, key)?.kind {
        NodeKind::Int(n) if *n >= 0 => Ok(*n as u64),
        _ => Err(format!("{path}: `{key}` must be a non-negative integer")),
    }
}

fn req_u64_list(t: &Table, path: &str, key: &str) -> Result<Vec<u64>> {
    let NodeKind::Array(items) = &req_node(t, path, key)?.kind else {
        return Err(format!("{path}: `{key}` must be a list of integers"));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match &item.kind {
            NodeKind::Int(n) if *n >= 0 => out.push(*n as u64),
            _ => return Err(format!("{path}: `{key}` entries must be non-negative integers")),
        }
    }
    Ok(out)
}

fn req_str_list(t: &Table, path: &str, key: &str) -> Result<Vec<String>> {
    let NodeKind::Array(items) = &req_node(t, path, key)?.kind else {
        return Err(format!("{path}: `{key}` must be a list of strings"));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match &item.kind {
            NodeKind::Str(s) => out.push(s.clone()),
            _ => return Err(format!("{path}: `{key}` entries must be strings")),
        }
    }
    Ok(out)
}

/// Standard FIPS 180-4 SHA-256 digest as lowercase hex (zero dependencies).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
        0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
        0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
        0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] =
        [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut hex = String::with_capacity(64);
    for word in h {
        hex.push_str(&format!("{word:08x}"));
    }
    hex
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(sha256_hex(&bytes))
}

/// Validate every release file against its filename, in deterministic order.
fn read_releases(repo: &Path) -> Result<Vec<(String, String, ReleaseNotes)>> {
    let dir = repo.join("releases");
    if !dir.is_dir() {
        return Err(format!("{}: missing releases/ directory", dir.display()));
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("toml"))
        .collect();
    entries.sort();
    if entries.is_empty() {
        return Err(format!("{}: no release notes files (*.toml) found", dir.display()));
    }
    let mut releases = Vec::new();
    for path in &entries {
        let rel = path.strip_prefix(repo).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(path).map_err(|e| format!("{rel}: {e}"))?;
        let notes = ReleaseNotes::parse_toml(&rel, &text)?;
        let expected_file = format!("{}.toml", notes.version);
        let actual_file = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if actual_file != expected_file {
            return Err(format!("{rel}: filename must match version (`{expected_file}`)"));
        }
        releases.push((rel, text, notes));
    }
    Ok(releases)
}

/// Only the version triples needed for W0205 belong in the loader. Keep
/// parsing release prose and accessing the filesystem out of both players.
pub const HASH_HISTORY: &str = "crates/rwgpuengine_data/src/load/hash_changes.rs";

pub fn hash_history(repo: &Path) -> Result<String> {
    let mut changed = BTreeSet::new();
    for (_, _, notes) in read_releases(repo)? {
        if notes.changes_state_hashes {
            let Some((major, minor, Some(patch))) = rwgpuengine_core::parse_engine_version(&notes.version) else {
                return Err(format!("invalid release version: {}", notes.version));
            };
            changed.insert((major, minor, patch));
        }
    }
    let mut text = String::from(
        "// Generated by cargo xtask docs from releases/*.toml (ADR 0045).\n#[rustfmt::skip]\npub(super) const VERSIONS: &[(u32, u32, u32)] = &[\n",
    );
    for version in changed {
        text.push_str(&format!("    {version:?},\n"));
    }
    text.push_str("];\n");
    Ok(text)
}

/// Validate every `releases/*.toml` file and verify JSON round-trip.
pub fn check(repo: &Path) -> Result {
    step("releases: validate machine-readable release notes");
    if std::fs::read_to_string(repo.join(HASH_HISTORY)).map_err(|e| e.to_string())? != hash_history(repo)? {
        return Err(format!("{HASH_HISTORY} is stale. Run cargo xtask docs"));
    }
    for (rel, text, notes) in read_releases(repo)? {
        let json = notes.to_json(&[]);
        let parsed_json = Json::parse(&json.to_pretty()).map_err(|e| format!("{rel}: JSON round-trip failed: {e}"))?;
        let (back, assets_back) = ReleaseNotes::from_json(&parsed_json)?;
        if back != notes || !assets_back.is_empty() {
            return Err(format!("{rel}: JSON read-back did not equal parsed notes"));
        }
        let md = notes.to_markdown(&text, &[]);
        if !md.contains("<!-- rwgpu-release-notes -->") {
            return Err(format!("{rel}: markdown missing machine-readable marker"));
        }
        eprintln!(
            "ok: {rel} (version {}, tag {}, date {}, {} fixes, {} limits lifted, {} migrations)",
            notes.version,
            notes.tag,
            notes.date,
            notes.fixes.len(),
            notes.limits_lifted.len(),
            notes.migrations.len()
        );
    }
    Ok(())
}

/// Pack this host's `cargo xtask dist` output into a versioned platform archive
/// (`.tar.gz` on Unix, `.zip` on Windows), check zero machine paths, write
/// SHA-256 + asset manifest, and smoke-test the unpacked `rwgpu version --json`.
pub fn pack(args: &[String]) -> Result {
    let mut out = root().join("target/release-bundle");
    let mut version = rwgpuengine_core::ENGINE_VERSION.to_string();
    let mut agent_only = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => {
                let v = it.next().ok_or("--out takes a directory")?;
                out = PathBuf::from(v);
                if out.is_relative() {
                    out = root().join(out);
                }
            }
            "--version" => {
                let v = it.next().ok_or("--version takes MAJOR.MINOR.PATCH")?;
                if !matches!(rwgpuengine_core::parse_engine_version(v), Some((_, _, Some(_)))) {
                    return Err(format!("invalid --version `{v}` (expected MAJOR.MINOR.PATCH)"));
                }
                version = v.clone();
            }
            "--agent" => agent_only = true,
            other => {
                return Err(format!("unknown option `{other}`: release-pack takes --out DIR [--version V] [--agent]"));
            }
        }
    }

    if version != rwgpuengine_core::ENGINE_VERSION {
        return Err(format!("cannot package rwgpu {} as {version}", rwgpuengine_core::ENGINE_VERSION));
    }
    let dist_args: Vec<String> = if agent_only { vec!["--agent".into()] } else { Vec::new() };
    crate::dist_all(&dist_args)?;

    let platform = rwgpuengine_core::platform_slug();
    let exe = std::env::consts::EXE_SUFFIX;
    let stem = format!("rwgpu-{version}-{platform}");
    let stage_root = root().join("target/release-stage").join(&stem);
    let _ = std::fs::remove_dir_all(&stage_root);
    std::fs::create_dir_all(&stage_root).map_err(|e| format!("{}: {e}", stage_root.display()))?;

    let mut staged = Vec::new();
    let release = root().join("target/release");
    let copy = |src: &Path, dst: &Path, list: &mut Vec<PathBuf>| -> Result {
        if let Some(p) = dst.parent() {
            std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        std::fs::copy(src, dst).map_err(|e| format!("{} -> {}: {e}", src.display(), dst.display()))?;
        list.push(dst.to_path_buf());
        Ok(())
    };

    copy(&release.join(format!("rwgpu{exe}")), &stage_root.join(format!("rwgpu{exe}")), &mut staged)?;
    copy(
        &release.join(rwgpuengine_cli::web::CPU_MODULE),
        &stage_root.join(rwgpuengine_cli::web::CPU_MODULE),
        &mut staged,
    )?;
    copy(
        &release.join(rwgpuengine_cli::web::CPU_MODULE_OPEN_WORLD),
        &stage_root.join(rwgpuengine_cli::web::CPU_MODULE_OPEN_WORLD),
        &mut staged,
    )?;
    copy(
        &release.join(rwgpuengine_cli::web::CPU_MODULE_CITY),
        &stage_root.join(rwgpuengine_cli::web::CPU_MODULE_CITY),
        &mut staged,
    )?;
    if !agent_only {
        let player_src = root().join("players/target-release/release").join(format!("rwgpu-player{exe}"));
        copy(&player_src, &stage_root.join(format!("rwgpu-player{exe}")), &mut staged)?;
        let wp_src = release.join(rwgpuengine_cli::web::WEB_PLAYER_DIR);
        let wp_dst = stage_root.join(rwgpuengine_cli::web::WEB_PLAYER_DIR);
        for f in rwgpuengine_cli::web::WEB_PLAYER_FILES {
            copy(&wp_src.join(f), &wp_dst.join(f), &mut staged)?;
        }
    }

    let machine = dist::Machine::here(&root())?;
    dist::check_artifacts(&machine, &root(), &staged)?;

    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let archive_name = if cfg!(windows) { format!("{stem}.zip") } else { format!("{stem}.tar.gz") };
    let archive_path = out.join(&archive_name);
    let _ = std::fs::remove_file(&archive_path);
    let stage_parent = stage_root.parent().ok_or("stage parent")?;

    step(&format!("release-pack: archiving {archive_name}"));
    if cfg!(windows) {
        let status = Command::new("tar")
            .args(["-a", "-cf"])
            .arg(&archive_path)
            .args(["-C"])
            .arg(stage_parent)
            .arg(&stem)
            .status()
            .map_err(|e| format!("tar: {e}"))?;
        if !status.success() {
            return Err(format!("tar zip creation failed ({status})"));
        }
    } else {
        let status = Command::new("tar")
            .env("COPYFILE_DISABLE", "1")
            .args(["-czf"])
            .arg(&archive_path)
            .args(["-C"])
            .arg(stage_parent)
            .arg(&stem)
            .status()
            .map_err(|e| format!("tar: {e}"))?;
        if !status.success() {
            return Err(format!("tar.gz creation failed ({status})"));
        }
    }

    let bytes = file_size(&archive_path)? as u64;
    let sha256 = sha256_file(&archive_path)?;
    std::fs::write(out.join(format!("{archive_name}.sha256")), format!("{sha256}  {archive_name}\n"))
        .map_err(|e| e.to_string())?;
    let asset = ReleaseAsset {
        name: archive_name.clone(),
        platform: platform.clone(),
        kind: if agent_only { "agent".into() } else { "full".into() },
        bytes,
        sha256: sha256.clone(),
    };
    let asset_json = Json::object()
        .with("name", asset.name.as_str())
        .with("platform", asset.platform.as_str())
        .with("kind", asset.kind.as_str())
        .with("bytes", asset.bytes as i64)
        .with("sha256", asset.sha256.as_str());
    std::fs::write(out.join(format!("{platform}.asset.json")), asset_json.to_pretty() + "\n")
        .map_err(|e| e.to_string())?;

    // Smoke-test: unpack the archive into a fresh folder and run `rwgpu version --json`.
    let unpack_dir = root().join("target/release-unpack-test").join(&stem);
    let _ = std::fs::remove_dir_all(&unpack_dir);
    std::fs::create_dir_all(&unpack_dir).map_err(|e| e.to_string())?;
    let extract_status = Command::new("tar")
        .args(["-xf"])
        .arg(&archive_path)
        .args(["-C"])
        .arg(&unpack_dir)
        .status()
        .map_err(|e| format!("tar extract: {e}"))?;
    if !extract_status.success() {
        return Err(format!("failed to extract {} ({extract_status})", archive_path.display()));
    }
    let unpacked_bin = unpack_dir.join(&stem).join(format!("rwgpu{exe}"));
    let out_cmd = Command::new(&unpacked_bin)
        .args(["version", "--json"])
        .output()
        .map_err(|e| format!("{}: {e}", unpacked_bin.display()))?;
    if !out_cmd.status.success() {
        return Err(format!("unpacked rwgpu version --json failed: {}", String::from_utf8_lossy(&out_cmd.stderr)));
    }
    let parsed = Json::parse(&String::from_utf8_lossy(&out_cmd.stdout))
        .map_err(|e| format!("unpacked rwgpu version --json bad JSON: {e}"))?;
    if parsed.get("ok").and_then(Json::as_bool) != Some(true)
        || parsed.get("version").and_then(Json::as_str) != Some(version.as_str())
        || parsed.get("platform").and_then(Json::as_str) != Some(platform.as_str())
    {
        return Err(format!("unexpected unpacked version JSON: {}", parsed.to_pretty()));
    }
    eprintln!("release-pack ok: {archive_name} ({bytes} bytes, sha256 {sha256}); unpacked `rwgpu version --json` ok");
    Ok(())
}

/// Assemble `release-notes.json`, `release-notes.toml`, `release-notes.md`, and
/// `SHA256SUMS.txt` from a `releases/<v>.toml` file and a folder of packed
/// platform bundles (`*.asset.json` + archives).
pub fn assemble_notes(args: &[String]) -> Result {
    let mut notes_path: Option<PathBuf> = None;
    let mut bundle_dir: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--notes" => notes_path = Some(PathBuf::from(it.next().ok_or("--notes takes a path")?)),
            "--bundle-dir" => bundle_dir = Some(PathBuf::from(it.next().ok_or("--bundle-dir takes a path")?)),
            "--out" => out_dir = Some(PathBuf::from(it.next().ok_or("--out takes a path")?)),
            other => {
                return Err(format!(
                    "unknown option `{other}`: release-notes takes --notes FILE --bundle-dir DIR --out DIR"
                ));
            }
        }
    }
    let notes_path = notes_path.ok_or("missing --notes FILE")?;
    let bundle_dir = bundle_dir.ok_or("missing --bundle-dir DIR")?;
    let out_dir = out_dir.ok_or("missing --out DIR")?;

    let raw_toml = std::fs::read_to_string(&notes_path).map_err(|e| format!("{}: {e}", notes_path.display()))?;
    let notes = ReleaseNotes::parse_toml(&notes_path.to_string_lossy(), &raw_toml)?;

    let mut asset_files = Vec::new();
    collect_files(&bundle_dir, &mut asset_files)?;
    asset_files.sort();
    let mut assets = Vec::new();
    for p in asset_files.iter().filter(|p| p.to_string_lossy().ends_with(".asset.json")) {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let j = Json::parse(&text).map_err(|e| format!("{}: {e}", p.display()))?;
        let name = j.get("name").and_then(Json::as_str).ok_or("asset missing name")?.to_string();
        let platform = j.get("platform").and_then(Json::as_str).ok_or("asset missing platform")?.to_string();
        let kind = j.get("kind").and_then(Json::as_str).ok_or("asset missing kind")?.to_string();
        let bytes = j.get("bytes").and_then(Json::as_f64).ok_or("asset missing bytes")? as u64;
        let expected_sha = j.get("sha256").and_then(Json::as_str).ok_or("asset missing sha256")?.to_string();
        let archive = p.parent().unwrap_or(&bundle_dir).join(&name);
        let actual_sha = sha256_file(&archive)?;
        if actual_sha != expected_sha {
            return Err(format!("{}: sha256 mismatch ({actual_sha} != {expected_sha})", archive.display()));
        }
        let actual_bytes = file_size(&archive)? as u64;
        if actual_bytes != bytes {
            return Err(format!("{}: size mismatch ({actual_bytes} != {bytes})", archive.display()));
        }
        assets.push(ReleaseAsset { name, platform, kind, bytes, sha256: actual_sha });
    }
    assets.sort_by(|a, b| a.name.cmp(&b.name));

    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let json_text = notes.to_json(&assets).to_pretty() + "\n";
    let md_text = notes.to_markdown(&raw_toml, &assets);
    let mut sums = String::new();
    for a in &assets {
        sums.push_str(&format!("{}  {}\n", a.sha256, a.name));
    }
    let notes_json_sha = sha256_hex(json_text.as_bytes());
    sums.push_str(&format!("{notes_json_sha}  release-notes.json\n"));

    std::fs::write(out_dir.join("release-notes.json"), &json_text).map_err(|e| e.to_string())?;
    std::fs::write(out_dir.join("release-notes.toml"), &raw_toml).map_err(|e| e.to_string())?;
    std::fs::write(out_dir.join("release-notes.md"), &md_text).map_err(|e| e.to_string())?;
    std::fs::write(out_dir.join("SHA256SUMS.txt"), &sums).map_err(|e| e.to_string())?;
    eprintln!(
        "release-notes ok: {} ({} assets, {} fixes, {} migrations) -> {}",
        notes.version,
        assets.len(),
        notes.fixes.len(),
        notes.migrations.len(),
        out_dir.display()
    );
    Ok(())
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn release_notes_round_trip_issues_limits_and_migrations() {
        let raw = r##"
format = 1
version = "0.2.1"
tag = "v0.2.1"
date = "2026-12-20"
summary = "Bug-fix release addressing two reported issues and lifting one limit."
fixes = [42, 123]
limits_lifted = ["Shapes per list raised from 64 to 128"]
adds = ["`rwgpu version --json` platform field"]
changes_state_hashes = true
hash_changes = ["#42: box body handover uses full reach"]

[[migration]]
from = "0.2.0"
to = "0.2.1"
summary = "Re-pin engine version and refresh affected playtest snapshots."
steps = [
  "Set `engine = \"0.2.1\"` in `rwgpu.toml`.",
  "Run `rwgpu test` to verify playtests.",
]
"##;
        let notes = ReleaseNotes::parse_toml("releases/0.2.1.toml", raw).unwrap();
        let assets = vec![ReleaseAsset {
            name: "rwgpu-0.2.1-macos-aarch64.tar.gz".into(),
            platform: "macos-aarch64".into(),
            kind: "full".into(),
            bytes: 12345,
            sha256: sha256_hex(b"archive"),
        }];
        let json_str = notes.to_json(&assets).to_pretty();
        let parsed = Json::parse(&json_str).unwrap();
        let (back, assets_back) = ReleaseNotes::from_json(&parsed).unwrap();
        assert_eq!(back, notes);
        assert_eq!(back.fixes, vec![42, 123]);
        assert_eq!(back.limits_lifted, vec!["Shapes per list raised from 64 to 128"]);
        assert!(back.changes_state_hashes);
        assert_eq!(back.migrations.len(), 1);
        assert_eq!(back.migrations[0].from, "0.2.0");
        assert_eq!(back.migrations[0].to, "0.2.1");
        assert_eq!(assets_back, assets);

        let md = notes.to_markdown(raw, &assets);
        assert!(md.contains("- #42") && md.contains("- #123"));
        assert!(md.contains("<!-- rwgpu-release-notes -->"));
        assert!(md.contains("rwgpu-0.2.1-macos-aarch64.tar.gz"));
    }

    #[test]
    fn release_notes_rejects_malformed_fields() {
        let base = "format = 1\nversion = \"0.2.0\"\ntag = \"v0.2.0\"\ndate = \"2026-12-14\"\nsummary = \"s\"\nfixes = []\nlimits_lifted = []\nadds = []\nchanges_state_hashes = false\nhash_changes = []\n";
        assert!(ReleaseNotes::parse_toml("ok.toml", base).is_ok());
        assert!(ReleaseNotes::parse_toml("bad.toml", &format!("{base}extra = 1\n")).is_err());
        assert!(ReleaseNotes::parse_toml("bad.toml", &base.replace("v0.2.0", "0.2.0")).is_err());
        assert!(ReleaseNotes::parse_toml("bad.toml", &base.replace("0.2.0", "0.2")).is_err());
        assert!(
            ReleaseNotes::parse_toml(
                "bad.toml",
                &base.replace("changes_state_hashes = false", "changes_state_hashes = true")
            )
            .is_err()
        );
        assert!(ReleaseNotes::parse_toml("bad.toml", &base.replace("fixes = []", "fixes = [5, 5]")).is_err());
    }

    #[test]
    fn pack_rejects_a_mislabeled_archive_before_building() {
        let error = pack(&["--version".into(), "999.0.0".into()]).unwrap_err();
        assert!(error.contains("cannot package"), "{error}");
    }

    #[test]
    fn repo_release_notes_validate_clean() {
        check(&root()).unwrap();
    }
}
