//! Stage 3, check: each rule on its own, on a resolved scene.
//!
//! - [`entity`]: the rules on one entity's definition, and its `counts`;
//! - [`shape`]: the rules on one `[[shape]]` list, where it is written;
//! - [`connect`]: a [[connect]]'s source, signal, the form of its actions,
//!   and each action against what it acts on;
//! - [`when`]: a [[connect]]'s `when` list;
//! - [`placement`]: where the entities stand when the scene starts.
//!
//! Nothing here looks anything up in the files but prefab names: what the
//! tables refer to was found in stage 2.

mod connect;
mod entity;
mod placement;
pub(crate) mod shape;
mod when;

pub(crate) use entity::unknown_prop;

use super::order::{At, Diags, EntityStep};
use super::parse::Parsed;
use super::resolve::Resolved;
use super::vfs::Vfs;

pub(crate) fn scene(vfs: &Vfs, parsed: &Parsed, r: &Resolved, out: &mut Diags) {
    if r.over_limit {
        return;
    }
    let src = &parsed.src;
    // Metres a cell, for free things (ADR 0035).
    let empty = crate::node::Table::default();
    let cell =
        crate::schema::Fields::new(parsed.root.table("scene").unwrap_or(&empty), &crate::schema::SCENE).num("cell");
    for t in &r.tables {
        let Some(i) = t.checked else { continue };
        let (def, span) = (&r.entities[i], t.node.span);
        entity::rules(def, t.table, span, src, &mut out.at(At::Entity(t.item, EntityStep::Rules)));
        entity::free(def, t.table, span, src, cell, &mut out.at(At::Entity(t.item, EntityStep::Rules)));
        entity::counts(vfs, def, t.table, span, src, &mut out.at(At::Entity(t.item, EntityStep::Counts)));
    }
    let mut places = connect::Places::default();
    for c in &r.connections {
        connect::connection(vfs, c, r, &mut places, src, out);
    }
    placement::placement(&r.entities, r.ground.as_ref(), src, out);
    #[cfg(all(feature = "district", not(target_arch = "wasm32")))]
    if let Some(district) = &r.district {
        use super::order::PlacementStep;
        use rwgpuengine_core::{codes, diag::Diagnostic};
        for hit in crate::district::check_entities_in_district(&r.entities, district, cell) {
            match hit {
                crate::district::EntityCoplanarHit::WithEntity { entity_idx, other_idx } => {
                    let e = &r.entities[entity_idx];
                    let o = &r.entities[other_idx];
                    let what = |x: &crate::defs::EntityDef| {
                        x.name.as_deref().map_or("an entity".to_string(), |n| format!("`{n}`"))
                    };
                    out.at(At::Placement(entity_idx, PlacementStep::Coplanar)).push(
                        Diagnostic::new(
                            &codes::BUILDINGS_IN_ONE_PLANE,
                            format!(
                                "{} and {} each have a face in the same plane, facing the same way, and the two overlap",
                                what(e),
                                what(o)
                            ),
                        )
                        .at(src, e.origin.span)
                        .note(format!("the other one is at {}:{}", o.origin.file, o.origin.line))
                        .hint("move one building slightly so their faces do not share a plane, or allow `W0210`"),
                    );
                }
                crate::district::EntityCoplanarHit::WithDistrict { entity_idx, block, building } => {
                    let e = &r.entities[entity_idx];
                    let what = e.name.as_deref().map_or("an entity".to_string(), |n| format!("`{n}`"));
                    out.at(At::Placement(entity_idx, PlacementStep::Coplanar)).push(
                        Diagnostic::new(
                            &codes::BUILDINGS_IN_ONE_PLANE,
                            format!(
                                "{what} shares a face plane with district building #{building} in block [{}, {}]",
                                block[0], block[1]
                            ),
                        )
                        .at(src, e.origin.span)
                        .hint("move it slightly off the district wall so their faces do not share a plane, or allow `W0210`"),
                    );
                }
            }
        }
    }
}
