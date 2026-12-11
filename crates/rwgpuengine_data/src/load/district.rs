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

use super::order::{At, Diags, Sink};
use super::scene::SceneLoader;
use crate::defs::{DistrictDef, EntityDef, LotDef, PointDef, RoadDef, TrafficDef, ZoneDef, ZoneKind};
use crate::node::Table;
use crate::schema::{self, Fields};

/// Decode and validate `[district]` plus its `[[zone]]`, `[[point]]` and
/// `[[road]]` tables.
#[inline(never)]
pub(crate) fn district(root: &Table, src: &SourceFile, default_name: &str, out: &mut Sink) -> Option<Arc<DistrictDef>> {
    let Some(d) = root.table("district") else {
        for key in ["zone", "point", "road", "lot"] {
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

    let basic_ok = ok;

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

    let mut lots: Vec<LotDef> = Vec::new();
    let mut lot_spans: Vec<(Span, Span)> = Vec::new();
    for node in root.array("lot").unwrap_or(&[]) {
        let Some(t) = node.as_table() else { continue };
        let lf = Fields::new(t, &schema::LOT);
        let name = lf.str("name");
        let blk = lf.cell("block");
        let idx = lf.int("index") as u32;
        let empty = lf.bool("empty");
        if blk[0] < 0 || blk[1] < 0 || blk[0] as u32 >= blocks[0] || blk[1] as u32 >= blocks[1] {
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!(
                        "[[lot]] `{name}` block [{}, {}] is outside [0, 0]..[{}, {}]",
                        blk[0],
                        blk[1],
                        blocks[0] - 1,
                        blocks[1] - 1
                    ),
                )
                .at(src, t.value_span("block", node.span)),
            );
            ok = false;
            continue;
        }
        if lots.iter().any(|l| l.name == name) {
            out.push(
                Diagnostic::new(&codes::DUPLICATE_NAME, format!("duplicate [[lot]] name `{name}`"))
                    .at(src, t.value_span("name", node.span))
                    .hint("give each [[lot]] a unique name"),
            );
            ok = false;
            continue;
        }
        let b = [blk[0] as u32, blk[1] as u32];
        if lots.iter().any(|l| l.block == b && l.index == idx) {
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("[[lot]] `{name}` names block [{}, {}] lot {idx} more than once", b[0], b[1]),
                )
                .at(src, t.value_span("index", node.span)),
            );
            ok = false;
            continue;
        }
        lots.push(LotDef { name, block: b, index: idx, empty });
        lot_spans.push((node.span, t.value_span("index", node.span)));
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
        lots,
        span: dspan,
    };

    if basic_ok && !def.lots.is_empty() {
        let bent = crate::district::bent_road_segments(&def);
        for (l, &(_, ispan)) in def.lots.iter().zip(&lot_spans) {
            let count = crate::district::lots_of_block(&def, l.block[0], l.block[1], &bent).len() as u32;
            if l.index >= count {
                out.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!(
                            "[[lot]] `{}` index {} is out of range for block [{}, {}] (has {count} lots)",
                            l.name, l.index, l.block[0], l.block[1]
                        ),
                    )
                    .at(src, ispan)
                    .hint("run `rwgpu inspect --district` to see each block's lot indices"),
                );
                ok = false;
            }
        }
    }

    if !ok {
        return None;
    }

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

/// Decode and validate `[traffic]` (ADR 0040): requires `[district]`, bounds
/// `cars` and `people` by [`limits::TRAFFIC_CARS`] / [`limits::TRAFFIC_PEOPLE`],
/// and resolves optional `car_prefab` / `person_prefab` into `templates`.
pub(crate) fn traffic(
    loader: &mut SceneLoader,
    root: &Table,
    src: &SourceFile,
    has_district: bool,
    out: &mut Diags,
    extra_templates: &mut Vec<EntityDef>,
) -> Option<TrafficDef> {
    let t = root.table("traffic")?;
    let tspan = root.value_span("traffic", Span::default());
    if !has_district {
        out.at(At::District).push(
            Diagnostic::new(&codes::INVALID_VALUE, "[traffic] requires a [district] table in the same scene")
                .at(src, tspan)
                .hint("add a `[district]` table with `blocks = [cols, rows]`, or remove [traffic]"),
        );
        return None;
    }
    let f = Fields::new(t, &schema::TRAFFIC);
    let mut ok = true;
    let raw_cars = f.int("cars").max(0) as u64;
    if raw_cars > limits::TRAFFIC_CARS.value {
        out.at(At::District).push(
            Diagnostic::new(
                &codes::TOO_LARGE,
                format!("[traffic] has {raw_cars} cars, more than one scene can have ({})", limits::TRAFFIC_CARS.value),
            )
            .at(src, t.value_span("cars", tspan))
            .hint(format!("keep `cars` at most {}", limits::TRAFFIC_CARS.value)),
        );
        ok = false;
    }
    let raw_people = f.int("people").max(0) as u64;
    if raw_people > limits::TRAFFIC_PEOPLE.value {
        out.at(At::District).push(
            Diagnostic::new(
                &codes::TOO_LARGE,
                format!(
                    "[traffic] has {raw_people} people, more than one scene can have ({})",
                    limits::TRAFFIC_PEOPLE.value
                ),
            )
            .at(src, t.value_span("people", tspan))
            .hint(format!("keep `people` at most {}", limits::TRAFFIC_PEOPLE.value)),
        );
        ok = false;
    }
    let car_prefab = f.opt_str("car_prefab");
    if let Some(name) = &car_prefab {
        let pspan = t.value_span("car_prefab", tspan);
        if let Some(def) = loader.prefab_def(name, src, pspan, out, At::District) {
            if !extra_templates.iter().any(|e| e.prefab.as_deref() == Some(name.as_str())) {
                extra_templates.push(def);
            }
        } else {
            ok = false;
        }
    }
    let person_prefab = f.opt_str("person_prefab");
    if let Some(name) = &person_prefab {
        let pspan = t.value_span("person_prefab", tspan);
        if let Some(def) = loader.prefab_def(name, src, pspan, out, At::District) {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(shapes) = &def.shapes
                && !def.allow.iter().any(|a| a.eq_ignore_ascii_case(codes::NO_WALK_PARTS.code))
                && super::check::shape::lacks_walk_roles(shapes)
            {
                out.at(At::District).push(super::check::shape::no_walk_parts_diag(
                    &format!("[traffic] person_prefab `{name}`"),
                    src,
                    pspan,
                ));
            }
            if !extra_templates.iter().any(|e| e.prefab.as_deref() == Some(name.as_str())) {
                extra_templates.push(def);
            }
        } else {
            ok = false;
        }
    }
    if !ok {
        return None;
    }
    Some(TrafficDef {
        cars: raw_cars as u32,
        people: raw_people as u32,
        car_prefab,
        person_prefab,
        green_seconds: f.num("green_seconds"),
        speed: f.num("speed"),
        walk_speed: f.num("walk_speed"),
        near_radius: f.num("near_radius"),
        seed: f.opt_int("seed").map(|s| s.max(0) as u64),
        span: tspan,
    })
}
