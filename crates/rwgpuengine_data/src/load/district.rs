//! `[district]`, `[[zone]]`, `[[point]]` and `[[road]]` (ADR 0039).
//!
//! Part of stage 2 (resolve): decodes and checks the district plan, validates
//! block counts against [`limits::DISTRICT_BLOCKS`], resolves `[[road]]`
//! point names against `[[point]]` (`E0213`), and runs the coplanar-buildings
//! check (`W0210`).

use std::collections::BTreeMap;
use std::sync::Arc;

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::{Diagnostic, SourceFile, Span};
use rwgpuengine_core::limits;
use rwgpuengine_core::text::did_you_mean_in;

use super::order::Sink;
use crate::defs::{DistrictDef, PointDef, RoadDef, ZoneDef, ZoneKind};
use crate::node::Table;
use crate::schema::{self, Fields};

/// Decode and validate `[district]` plus its `[[zone]]`, `[[point]]` and
/// `[[road]]` tables.
pub(crate) fn district(root: &Table, src: &SourceFile, default_name: &str, out: &mut Sink) -> Option<Arc<DistrictDef>> {
    let Some(d) = root.table("district") else {
        for key in ["zone", "point", "road"] {
            if let Some(first) = root.array(key).and_then(|a| a.first()) {
                out.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!("[[{key}]] requires a [district] table in the same scene"),
                    )
                    .at(src, first.span)
                    .hint("add a `[district]` table with `blocks = [cols, rows]`, or remove this table"),
                );
            }
        }
        return None;
    };
    let dspan = root.value_span("district", Span::default());
    let f = Fields::new(d, &schema::DISTRICT);
    let mut ok = true;

    let raw_blocks = f.cell("blocks");
    if raw_blocks[0] < 1 || raw_blocks[1] < 1 {
        out.push(
            Diagnostic::new(
                &codes::INVALID_VALUE,
                format!("[district] `blocks` must be at least [1, 1], found [{}, {}]", raw_blocks[0], raw_blocks[1]),
            )
            .at(src, d.value_span("blocks", dspan)),
        );
        return None;
    }
    let total_blocks = (raw_blocks[0] as u64).saturating_mul(raw_blocks[1] as u64);
    if total_blocks > limits::DISTRICT_BLOCKS.value {
        out.push(
            Diagnostic::new(
                &codes::TOO_LARGE,
                format!(
                    "[district] has {total_blocks} blocks ({} x {}), more than one district can have ({})",
                    raw_blocks[0],
                    raw_blocks[1],
                    limits::DISTRICT_BLOCKS.value
                ),
            )
            .at(src, d.value_span("blocks", dspan))
            .hint("use fewer blocks or split into separate scenes"),
        );
        return None;
    }
    let blocks = [raw_blocks[0] as u32, raw_blocks[1] as u32];

    let block = f.opt_vec2_f64("block").unwrap_or([76.8, 57.6]);
    if block[0] <= 0.0 || block[1] <= 0.0 {
        out.push(
            Diagnostic::new(
                &codes::INVALID_VALUE,
                format!("[district] `block` sizes must be above 0, found [{}, {}]", block[0], block[1]),
            )
            .at(src, d.value_span("block", dspan)),
        );
        ok = false;
    }
    let street = f.num("street");
    let pavement = f.num("pavement");
    if 2.0 * pavement >= street {
        out.push(
            Diagnostic::new(
                &codes::INVALID_VALUE,
                format!(
                    "[district] `pavement` ({pavement} m each side) leaves no room for a road in `street` ({street} m)"
                ),
            )
            .at(src, d.value_span("pavement", dspan))
            .hint("keep `2 * pavement` smaller than `street` (default: street = 14, pavement = 3)"),
        );
        ok = false;
    }

    let repeat = match f.opt_cell("repeat") {
        Some([rx, ry]) => {
            if rx < 1 || ry < 1 || rx as u32 > blocks[0] || ry as u32 > blocks[1] {
                out.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!(
                            "[district] `repeat` [{rx}, {ry}] must be between [1, 1] and `blocks` [{}, {}]",
                            blocks[0], blocks[1]
                        ),
                    )
                    .at(src, d.value_span("repeat", dspan)),
                );
                ok = false;
                blocks
            } else {
                [rx as u32, ry as u32]
            }
        }
        None => blocks,
    };

    let streets = f.strs("streets");
    if streets.len() as u64 > limits::DISTRICT_TABLES.value {
        out.push(
            Diagnostic::new(
                &codes::TOO_LARGE,
                format!(
                    "[district] `streets` lists {} names, more than one district can have ({})",
                    streets.len(),
                    limits::DISTRICT_TABLES.value
                ),
            )
            .at(src, d.value_span("streets", dspan)),
        );
        ok = false;
    }

    let mut zones = Vec::new();
    for node in root.array("zone").unwrap_or(&[]) {
        let Some(t) = node.as_table() else { continue };
        let zf = Fields::new(t, &schema::ZONE);
        let Some(kind) = ZoneKind::parse(&zf.str("kind")) else { continue };
        let from = zf.cell("from");
        let to = zf.cell("to");
        if from[0] < 0
            || from[1] < 0
            || to[0] < from[0]
            || to[1] < from[1]
            || to[0] as u32 >= repeat[0]
            || to[1] as u32 >= repeat[1]
        {
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!(
                        "[[zone]] range [{}, {}]..[{}, {}] must lie within [0, 0]..[{}, {}] with `from <= to`",
                        from[0],
                        from[1],
                        to[0],
                        to[1],
                        repeat[0] - 1,
                        repeat[1] - 1
                    ),
                )
                .at(src, node.span),
            );
            ok = false;
            continue;
        }
        zones.push(ZoneDef { kind, from: [from[0] as u32, from[1] as u32], to: [to[0] as u32, to[1] as u32] });
    }

    let mut points = Vec::new();
    // Reuses BTreeMap<String, usize> (already instantiated by the loader).
    let mut point_index: BTreeMap<String, usize> = BTreeMap::new();
    for node in root.array("point").unwrap_or(&[]) {
        let Some(t) = node.as_table() else { continue };
        let pf = Fields::new(t, &schema::POINT);
        let name = pf.str("name");
        let at = pf.opt_vec2_f64("at").unwrap_or([0.0, 0.0]);
        if point_index.contains_key(&name) {
            out.push(
                Diagnostic::new(&codes::DUPLICATE_NAME, format!("duplicate [[point]] name `{name}`"))
                    .at(src, t.value_span("name", node.span))
                    .hint("give each [[point]] a unique name"),
            );
            ok = false;
            continue;
        }
        point_index.insert(name.clone(), points.len());
        points.push(PointDef { name, at });
    }

    let default_road_width = (street - 2.0 * pavement).max(2.0);
    let mut roads = Vec::new();
    for node in root.array("road").unwrap_or(&[]) {
        let Some(t) = node.as_table() else { continue };
        let rf = Fields::new(t, &schema::ROAD);
        let names = rf.strs("points");
        let pspan = t.value_span("points", node.span);
        if names.len() < 2 {
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("[[road]] `points` needs at least 2 points, found {}", names.len()),
                )
                .at(src, pspan)
                .hint("list two or more [[point]] names, e.g. `points = [\"west\", \"bend\", \"east\"]`"),
            );
            ok = false;
            continue;
        }
        let mut indices = Vec::with_capacity(names.len());
        let mut road_ok = true;
        for name in &names {
            match point_index.get(name) {
                Some(&idx) => indices.push(idx),
                None => {
                    let hint = did_you_mean_in(src, name, points.iter().map(|p| p.name.as_str()))
                        .unwrap_or_else(|| "declare it with a `[[point]]` table in this scene".into());
                    out.push(
                        Diagnostic::new(&codes::UNKNOWN_POINT, format!("[[road]] names unknown point `{name}`"))
                            .at(src, pspan)
                            .hint(hint),
                    );
                    road_ok = false;
                }
            }
        }
        if !road_ok {
            ok = false;
            continue;
        }
        for pair in indices.windows(2) {
            let a = points[pair[0]].at;
            let b = points[pair[1]].at;
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            if dx * dx + dy * dy <= 1e-6 {
                out.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!(
                            "[[road]] has a zero-length segment between `{}` and `{}`",
                            points[pair[0]].name, points[pair[1]].name
                        ),
                    )
                    .at(src, pspan)
                    .hint("give consecutive points different coordinates"),
                );
                ok = false;
                road_ok = false;
                break;
            }
        }
        if !road_ok {
            continue;
        }
        let width = rf.opt_num("width").unwrap_or(default_road_width);
        let rpav = rf.opt_num("pavement").unwrap_or(pavement);
        roads.push(RoadDef {
            name: rf.opt_str("name").unwrap_or_else(|| format!("Road {}", roads.len() + 1)),
            points: indices,
            width,
            pavement: rpav,
        });
    }

    if !ok {
        return None;
    }

    let def = DistrictDef {
        name: f.opt_str("name").unwrap_or_else(|| default_name.to_string()),
        seed: f.int("seed").max(0) as u64,
        blocks,
        block,
        street,
        pavement,
        repeat,
        streets,
        zones,
        points,
        roads,
        span: dspan,
    };

    #[cfg(all(feature = "district", not(target_arch = "wasm32")))]
    for hit in crate::district::check_coplanar_district(&def) {
        out.push(
            Diagnostic::new(
                &codes::BUILDINGS_IN_ONE_PLANE,
                format!(
                    "block [{}, {}] ({:?} band): buildings #{} and #{} share a plane",
                    hit.block[0], hit.block[1], hit.band, hit.a, hit.b
                ),
            )
            .at(src, dspan)
            .hint("keep every building strictly inside its lot so two faces never share a plane"),
        );
    }

    Some(Arc::new(def))
}
