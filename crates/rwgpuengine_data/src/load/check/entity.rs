//! The rules on one entity's merged definition, and on its `counts`.

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::{Diagnostic, SourceFile, Span};
use rwgpuengine_core::text::did_you_mean_in;

use super::super::order::Sink;
use super::super::scene::{prefab_exists, prefab_names};
use super::super::vfs::Vfs;
use super::shape;
use rwgpuengine_core::limits;

use crate::defs::{self, EntityDef, LabelPart};
use crate::node::Table;
use crate::schema;

/// A free thing's rules (ADR 0035): `at` instead of `pos`, none of the rules
/// of cells, a place well inside the integers' cells, a body that touches at
/// most [`limits::FREE_BODY_CELLS`] cells of `cell` metres; and `heading` and
/// `radius` only with `at`.
pub(crate) fn free(def: &EntityDef, t: &Table, span: Span, src: &SourceFile, cell: f64, out: &mut Sink) {
    let who = def.name.as_deref().map_or("this entity".to_string(), |n| format!("`{n}`"));
    let Some(at) = def.at else {
        if t.has("at") {
            // An `at` that is not a point: its type said so.
            return;
        }
        let free_keys = [
            ("heading", def.heading.is_some()),
            ("radius", def.radius.is_some()),
            ("body", def.body.is_some()),
            ("drive", def.drive.is_some()),
        ];
        for (key, written) in free_keys {
            if !written {
                continue;
            }
            // How a thing on cells does it instead.
            let instead = if matches!(key, "body" | "drive") {
                "a thing on cells moves with `mover`, `patrol` or `wander`"
            } else {
                "a thing on cells turns with `turn`"
            };
            let d = match (t.has(key), def.prefab.as_deref()) {
                (false, Some(prefab)) => Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("{who} stands on cells and has `{key}` from prefab `{prefab}`, which is a free thing's"),
                )
                .at(src, span)
                .hint(format!(
                    "give it `at = [x, y]` (metres) instead of `pos` to stand free, or take `{key}` out of \
                     prefabs/{prefab}.toml: {instead}"
                )),
                _ => Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("{who} stands on cells and has `{key}`, which is a free thing's"),
                )
                .at(src, if t.has(key) { t.key_span(key, span) } else { span })
                .hint(format!(
                    "give it `at = [x, y]` (metres) instead of `pos` to stand free, or remove the key: {instead}"
                )),
            };
            out.push(d);
        }
        return;
    };
    let at_span = t.value_span("at", span);
    for key in ["pos", "cells"] {
        if t.has(key) {
            out.push(
                Diagnostic::new(&codes::INVALID_VALUE, format!("{who} has both `at` and `{key}`"))
                    .at(src, t.key_span(key, span))
                    .hint("`at` stands it free at a point in metres, `pos` on cells: keep one"),
            );
        }
    }
    let cells_only: Vec<&str> = [
        ("mover", def.mover.is_some()),
        ("patrol", def.patrol.is_some()),
        ("wander", def.wander.is_some()),
        ("trigger", def.trigger.is_some()),
        ("solid", def.solid),
        ("pushable", def.pushable),
        ("tile", def.tile.is_some()),
        ("block", def.block.is_some()),
        ("screen_pos", def.screen_pos.is_some()),
        ("turn", def.turn != 0),
        #[cfg(feature = "city")]
        ("road", def.road.is_some()),
    ]
    .into_iter()
    .filter(|(_, has)| *has)
    .map(|(k, _)| k)
    .collect();
    if !cells_only.is_empty() {
        out.push(
            Diagnostic::new(
                &codes::INVALID_VALUE,
                format!(
                    "{who} stands free (`at`) and has `{}`, which only a thing on cells can have",
                    cells_only.join("`, `")
                ),
            )
            .at(src, at_span)
            .hint("draw a free thing with `[[shape]]`, `sprite` or `label`, turn it with `heading`, and move it with game code; or put it on cells with `pos`"),
        );
    }
    if at.iter().take(2).any(|v| !(v / cell).is_finite() || (v / cell).abs() > defs::FREE_FARTHEST) {
        out.push(
            Diagnostic::new(
                &codes::INVALID_VALUE,
                format!("{who} stands too far away: `at` is more than 2^30 cells out"),
            )
            .at(src, at_span)
            .hint(format!(
                "keep `at` within {} metres of [0, 0]: 2^30 cells, with `[scene] cell = {cell}`",
                defs::FREE_FARTHEST * cell
            )),
        );
        return;
    }
    if let Some(d) = body_and_drive(def, t, span, src, &who, at_span) {
        out.push(d);
    }
    // Wherever game code moves it, not only where it starts.
    let radius = def
        .body
        .map_or(def.radius.unwrap_or(defs::DEFAULT_RADIUS), |b| b.reach(def.radius.unwrap_or(defs::DEFAULT_RADIUS)));
    let side = defs::free_side(radius, cell);
    let touched = side.saturating_mul(side);
    let most = limits::FREE_BODY_CELLS.value as i64;
    if touched > most {
        // A box (ADR 0038) reaches half its diagonal; anything else its `radius`.
        let boxed = def.body.and_then(|b| b.size()).is_some();
        let key = if boxed { "body" } else { "radius" };
        let place = if t.has(key) { t.value_span(key, span) } else { at_span };
        let (body, fix) = if boxed {
            (
                format!("a box reaching {radius} metres from its place"),
                format!("a shorter `length` or `width` (half the diagonal at most {} metres)", 7.5 * cell),
            )
        } else {
            (format!("{radius} metres about its place"), format!("a `radius` of at most {} metres", 7.5 * cell))
        };
        out.push(
            Diagnostic::new(
                &codes::TOO_LARGE,
                format!(
                    "{who}'s body, {body}, can touch {side} x {side} = {touched} cells, more than a free body may \
                     ({most})"
                ),
            )
            .at(src, place)
            .hint(format!("{fix}, or larger cells (`[scene] cell = {cell}`)")),
        );
    }
}

/// What is wrong with a free thing's `body` and `drive` (ADR 0038), if anything.
fn body_and_drive(
    def: &EntityDef,
    t: &Table,
    span: Span,
    src: &SourceFile,
    who: &str,
    at_span: Span,
) -> Option<Diagnostic> {
    let place = |key: &str| if t.has(key) { t.key_span(key, span) } else { at_span };
    let Some(body) = def.body else {
        return def.drive.is_some().then(|| {
            Diagnostic::new(&codes::INVALID_VALUE, format!("{who} has `drive` and no `body`"))
                .at(src, place("drive"))
                .hint("`drive` says how a body drives: add `body = { length = 4.4, width = 1.8, mass = 1200 }`")
        });
    };
    match (body.length, body.width) {
        (Some(_), None) | (None, Some(_)) => Some(
            Diagnostic::new(&codes::INVALID_VALUE, format!("{who}'s `body` has one of `length` and `width`"))
                .at(src, place("body"))
                .hint("a box needs both, `length` along its heading and `width` across; neither makes it the circle of `radius`"),
        ),
        (Some(_), Some(_)) if def.radius.is_some() => Some(
            Diagnostic::new(&codes::INVALID_VALUE, format!("{who} is a box (`length`, `width`) and has `radius` too"))
                .at(src, place("radius"))
                .hint("a box reaches half its diagonal, which the index and `near` take as its radius: remove `radius`"),
        ),
        _ => None,
    }
}

/// Checks on one entity that need its merged definition: reserved names,
/// `counts` beside `props`, footprints, labels, pushables and screen
/// entities. `t` is the entity's own table (for locations), `span` its place.
pub(crate) fn rules(def: &EntityDef, t: &Table, span: Span, src: &SourceFile, out: &mut Sink) {
    let who = def.name.as_deref().map_or("this entity".to_string(), |n| format!("`{n}`"));
    if let Some(name) = def.name.as_deref()
        && schema::RESERVED_NAMES.contains(&name)
    {
        let means = if name == "ground" {
            "[[connect]] `from = \"ground\"` means taps on the ground"
        } else {
            "[[connect]] `to = \"self\"` means the entity that emitted"
        };
        out.push(
            Diagnostic::new(&codes::INVALID_VALUE, format!("`{name}` is a reserved name: {means}"))
                .at(src, t.value_span("name", span))
                .hint("choose another name"),
        );
    }
    for (k, prefab) in &def.counts {
        if def.props.iter().filter(|(p, _)| p == k).count() > 1 {
            out.push(
                Diagnostic::new(&codes::INVALID_VALUE, format!("{who} declares `{k}` in both `props` and `counts`"))
                    .at(src, t.key_span("counts", span))
                    .hint(format!(
                        "remove `{k}` from `props`: `counts` makes it an integer prop (enabled `{prefab}` copies)"
                    )),
            );
        }
    }
    if def.footprint != [1, 1] {
        let fixed: Vec<&str> = [
            ("mover", def.mover.is_some()),
            ("patrol", def.patrol.is_some()),
            ("wander", def.wander.is_some()),
            ("pushable", def.pushable),
            ("screen_pos", def.screen_pos.is_some()),
        ]
        .into_iter()
        .filter(|(_, has)| *has)
        .map(|(k, _)| k)
        .collect();
        if !fixed.is_empty() {
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!(
                        "{who} has `footprint = [{}, {}]`; only things that stay put can cover several cells, so it \
                         cannot have `{}`",
                        def.footprint[0],
                        def.footprint[1],
                        fixed.join("`, `")
                    ),
                )
                .at(src, t.key_span("footprint", span))
                .hint("remove `footprint`, or the behavior"),
            );
        }
    }
    // Its own shape list, or its prefab's against its own footprint (a
    // prefab's list is checked against the prefab's, in the prefab's file).
    if let Some(shapes) = &def.shapes {
        let mut push = |d: Diagnostic| out.push(d);
        if let Some(list) = t.get("shape") {
            let w = shape::Written { src, list: Some(list), span, allow: &def.allow };
            shape::list(shapes, def.footprint, &w, &mut push);
        } else if t.has("footprint") {
            let w = shape::Written { src, list: None, span: t.key_span("footprint", span), allow: &def.allow };
            shape::inside(shapes, def.footprint, &w, &mut push);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let walks = matches!(def.prop("walk_phase"), Some(defs::PropValue::Float(_) | defs::PropValue::Int(_)))
                || (def.at.is_some() && def.body.is_some() && def.drive.is_none());
            if walks
                && !def.allow.iter().any(|a| a.eq_ignore_ascii_case(codes::NO_WALK_PARTS.code))
                && shape::lacks_walk_roles(shapes)
            {
                out.push(shape::no_walk_parts_diag(&who, src, span));
            }
        }
    }
    if let Some(label) = &def.label {
        let at = t.table("label").map_or(span, |l| l.value_span("text", t.value_span("label", span)));
        match defs::parse_label(&label.text) {
            Err(why) => out.push(
                Diagnostic::new(&codes::INVALID_VALUE, format!("label text {:?}: {why}", label.text)).at(src, at),
            ),
            Ok(parts) => {
                for part in parts {
                    if let LabelPart::Prop(name) = part
                        && def.prop(&name).is_none()
                    {
                        out.push(unknown_prop(def, &name, &format!("label placeholder `{{{name}}}`"), src, at));
                    }
                }
            }
        }
        let odd: Vec<String> = {
            let mut v: Vec<char> = label.text.chars().filter(|c| !defs::font::supports(*c)).collect();
            v.sort_unstable();
            v.dedup();
            v.into_iter().map(|c| format!("{c:?}")).collect()
        };
        if !odd.is_empty() && !def.allow.iter().any(|a| a.eq_ignore_ascii_case(codes::UNSUPPORTED_CHAR.code)) {
            out.push(
                Diagnostic::new(
                    &codes::UNSUPPORTED_CHAR,
                    format!("label of {who} has characters the font cannot draw: {}", odd.join(", ")),
                )
                .at(src, at)
                .hint("they are drawn as a hollow box; the font has printable ASCII only"),
            );
        }
    }
    if def.pushable {
        let moving: Vec<&str> =
            [("mover", def.mover.is_some()), ("patrol", def.patrol.is_some()), ("wander", def.wander.is_some())]
                .into_iter()
                .filter(|(_, has)| *has)
                .map(|(k, _)| k)
                .collect();
        if !moving.is_empty() {
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!(
                        "{who} is `pushable`, so it only moves when pushed; it cannot have `{}`",
                        moving.join("`, `")
                    ),
                )
                .at(src, t.key_span("pushable", span))
                .hint("remove the behavior, or remove `pushable`"),
            );
        }
    }
    if def.screen_pos.is_some() {
        let world_only: Vec<&str> = [
            ("shape", def.shapes.is_some()),
            ("turn", def.turn != 0),
            ("tile", def.tile.is_some()),
            ("block", def.block.is_some()),
            ("mover", def.mover.is_some()),
            ("patrol", def.patrol.is_some()),
            ("wander", def.wander.is_some()),
            ("trigger", def.trigger.is_some()),
            ("solid", def.solid),
            ("pushable", def.pushable),
            #[cfg(feature = "city")]
            ("road", def.road.is_some()),
        ]
        .into_iter()
        .filter(|(_, has)| *has)
        .map(|(k, _)| k)
        .collect();
        if !world_only.is_empty() {
            out.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!(
                        "{who} has `screen_pos`, so it is drawn on the screen, not in the world; it cannot have `{}`",
                        world_only.join("`, `")
                    ),
                )
                .at(src, t.key_span("screen_pos", span))
                .hint("screen entities can have `sprite` and `label`; put world parts on a separate entity"),
            );
        }
    }
}

/// Every `counts` entry names an existing prefab (E0201).
pub(crate) fn counts(vfs: &Vfs, def: &EntityDef, t: &Table, span: Span, src: &SourceFile, out: &mut Sink) {
    for (prop, prefab) in &def.counts {
        if prefab_exists(vfs, prefab) {
            continue;
        }
        let at = t.table("counts").map_or(span, |c| c.value_span(prop, t.value_span("counts", span)));
        let names = prefab_names(vfs);
        let hint = did_you_mean_in(src, prefab, names.iter().map(String::as_str))
            .unwrap_or_else(|| format!("create prefabs/{prefab}.toml"));
        out.push(
            Diagnostic::new(&codes::UNKNOWN_PREFAB, format!("`counts.{prop}` counts unknown prefab `{prefab}`"))
                .at(src, at)
                .hint(hint),
        );
    }
}

/// E0206 for `name` on `def`, suggesting a close prop or how to declare it.
pub(crate) fn unknown_prop(def: &EntityDef, name: &str, what: &str, src: &SourceFile, at: Span) -> Diagnostic {
    let who = def.name.as_deref().unwrap_or("the entity");
    let hint = did_you_mean_in(src, name, def.props.iter().map(|(k, _)| k.as_str()))
        .unwrap_or_else(|| format!("declare it with a starting value on `{who}`: `props = {{ {name} = 0 }}`"));
    Diagnostic::new(&codes::UNKNOWN_PROP, format!("{what} names prop `{name}`, but `{who}` has no such prop"))
        .at(src, at)
        .hint(hint)
}
