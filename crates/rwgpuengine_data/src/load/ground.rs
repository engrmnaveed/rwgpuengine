//! `[ground]` with an optional terrain `map`, and its `[[terrain]]` tables.
//!
//! Part of stage 2. A map's cells are its terrains' characters, so the
//! ground is decoded and checked in one pass, in the order of its parts:
//! the terrains, then `size` or the rows of `map`, then the keys that do not
//! go with a map. A ground of more cells than the limit, or a map of more
//! terrains, is not made (E0209).

use std::collections::BTreeMap;

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::{Diagnostic, SourceFile, Span};
use rwgpuengine_core::limits;

use super::order::Sink;
use crate::defs::{self, GroundDef};
use crate::node::Table;
use crate::schema::{self, Fields};

/// The ground. Problems are reported; the ground is still returned when it
/// has a usable size.
#[inline(never)]
pub(crate) fn ground(root: &Table, src: &SourceFile, out: &mut Sink) -> Option<GroundDef> {
    let g = root.table("ground")?;
    let gspan = root.value_span("ground", Span::default());
    let mut terrains: Vec<defs::TerrainDef> = Vec::new();
    // Each terrain's character, and where it is in `terrains`. Keyed by text,
    // a type of map the module has already (a map of `char` costs the web
    // module 4.8 KB).
    let mut by_char: BTreeMap<String, usize> = BTreeMap::new();
    let mut key = [0u8; 4];
    for node in root.array("terrain").unwrap_or(&[]) {
        let Some(t) = node.as_table() else { continue };
        // A cell of a map keeps its terrain's place in the list in a byte.
        if terrains.len() as u64 == limits::TERRAINS.value && g.has("map") {
            out.push(
                Diagnostic::new(
                    &codes::TOO_LARGE,
                    format!(
                        "this is [[terrain]] number {}, more than a ground can have ({})",
                        terrains.len() + 1,
                        limits::TERRAINS.value
                    ),
                )
                .at(src, node.span)
                .hint("give the ground fewer kinds of cell: terrains that look and build alike can be one"),
            );
            return None;
        }
        let raw = t.str("char").unwrap_or_default();
        let at = t.value_span("char", node.span);
        if raw.chars().count() != 1 || raw.chars().all(char::is_whitespace) {
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("[[terrain]] `char` must be one visible character, found {raw:?}"),
                )
                .at(src, at)
                .hint("for example `char = \"g\"` for grass or `char = \"~\"` for water"),
            );
            continue;
        }
        let def = defs::decode_terrain(t);
        if let Some(first) = by_char.get(def.ch.encode_utf8(&mut key) as &str).map(|&i| &terrains[i]) {
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("terrain char {raw:?} is declared twice (`{}` and `{}`)", first.name, def.name),
                )
                .at(src, at)
                .hint("give each terrain its own character"),
            );
            continue;
        }
        by_char.insert(def.ch.to_string(), terrains.len());
        terrains.push(def);
    }
    let Some(map_node) = g.get("map") else {
        if !g.has("size") {
            out.push(
                Diagnostic::new(&codes::MISSING_KEY, "[ground] needs `size` or `map`")
                    .at(src, gspan)
                    .hint("`size = [8, 8]` for plain ground, or `map = [\"...\", ...]` with [[terrain]] tables"),
            );
            return None;
        }
        let [x, y] = Fields::new(g, &schema::GROUND).cell("size");
        if !within_limit(x, y, src, g.value_span("size", gspan), out) {
            return None;
        }
        return Some(defs::decode_plain_ground(g));
    };
    let rows: Vec<(String, Span)> =
        map_node.as_array().unwrap_or(&[]).iter().filter_map(|n| Some((n.as_str()?.to_string(), n.span))).collect();
    let width = rows.first().map_or(0, |(r, _)| r.chars().count());
    let mut ok = width > 0;
    if width == 0 {
        out.push(Diagnostic::new(&codes::INVALID_VALUE, "`map` rows must not be empty").at(src, map_node.span));
    }
    if !within_limit(width as i32, rows.len() as i32, src, map_node.span, out) {
        return None;
    }
    // The note of an unknown character: the same for every row, made once.
    let mut declared: Option<String> = None;
    let mut declared = || {
        declared
            .get_or_insert_with(|| {
                if terrains.is_empty() {
                    "no terrain is declared yet".to_string()
                } else {
                    let list: Vec<String> =
                        terrains.iter().map(|t| format!("{:?} ({})", t.ch.to_string(), t.name)).collect();
                    format!("declared: {}", list.join(", "))
                }
            })
            .clone()
    };
    let mut cells = Vec::with_capacity(width * rows.len());
    for (y, (row, at)) in rows.iter().enumerate() {
        let n = row.chars().count();
        if n != width {
            ok = false;
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("`map` row {y} has {n} characters, but row 0 has {width}"),
                )
                .at(src, *at)
                .hint("every row must have the same length: the map is a rectangle"),
            );
            continue;
        }
        for (x, ch) in row.chars().enumerate() {
            match by_char.get(ch.encode_utf8(&mut key) as &str) {
                Some(&i) => cells.push(i as u8),
                None => {
                    ok = false;
                    let col = Span::new(at.start + 1 + row.char_indices().nth(x).map_or(0, |(b, _)| b), 0);
                    let col = Span::new(col.start, col.start + ch.len_utf8());
                    out.push(
                        Diagnostic::new(
                            &codes::UNKNOWN_TERRAIN,
                            format!("`map` cell [{x}, {y}] is {:?}, which no [[terrain]] declares", ch.to_string()),
                        )
                        .at(src, col)
                        .note(declared())
                        .hint(format!(
                            "add [[terrain]] with `char = {:?}`, or use a declared character",
                            ch.to_string()
                        )),
                    );
                    break;
                }
            }
        }
    }
    let size = [width as i32, rows.len() as i32];
    if g.has("size") {
        let given = Fields::new(g, &schema::GROUND).cell("size");
        if given != size {
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!(
                        "`size = [{}, {}]` does not match the map, which is {} x {}",
                        given[0], given[1], size[0], size[1]
                    ),
                )
                .at(src, g.value_span("size", gspan))
                .hint("remove `size`: a map sets the ground's size"),
            );
        }
    }
    for key in ["color", "alt_color"] {
        if g.has(key) {
            out.push(
                Diagnostic::new(&codes::INVALID_VALUE, format!("`{key}` does not apply with `map`"))
                    .at(src, g.key_span(key, gspan))
                    .hint("set colors on the [[terrain]] tables"),
            );
        }
    }
    if !ok {
        return None;
    }
    Some(GroundDef { size, terrains, cells, has_map: true })
}

/// A ground of `x` by `y` cells is within the limit (E0209 otherwise).
fn within_limit(x: i32, y: i32, src: &SourceFile, at: Span, out: &mut Sink) -> bool {
    let cells = x.max(0) as u64 * y.max(0) as u64;
    let max = limits::GROUND_CELLS.value;
    if cells <= max {
        return true;
    }
    out.push(
        Diagnostic::new(
            &codes::TOO_LARGE,
            format!("the ground is {x} x {y} = {cells} cells, more than a ground can have ({max})"),
        )
        .at(src, at)
        .hint("a ground can be up to 4096 x 4096 cells"),
    );
    false
}
