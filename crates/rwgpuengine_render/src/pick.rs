//! Picking: which entity is drawn at a screen point.
//!
//! A tap is resolved against the same projection the reference renderer
//! draws, with the same coverage and depth rules, so it hits exactly what is
//! visible there. Disabled entities in front of the hit are collected so a
//! missed tap can say "the button under your finger is disabled".

use rwgpuengine_sim::{EntityId, Tap};

use crate::draw::{DrawItem, Rect};
use crate::reference::{Frame, Projected, nearer};

/// Resolve a tap at screen pixel `(x, y)` against the 2D overlay layer alone.
///
/// The 2D layer sits in front of everything in the world, so whenever an
/// enabled overlay item covers `(x, y)` (or the point lies outside the
/// viewport) the result is identical to [`pick`] without building or
/// projecting the 3D world. Returns `None` when no enabled overlay item covers
/// `(x, y)`, so the caller falls back to full world projection and [`pick`].
#[inline(never)]
pub fn pick_overlay(overlay: &[DrawItem], width: u32, height: u32, x: f32, y: f32) -> Option<Tap> {
    let (px, py) = (x.floor() as i32, y.floor() as i32);
    let mut tap = Tap { x, y, hit: None, under_disabled: Vec::new(), ground: None };
    if px < 0 || py < 0 || px >= width as i32 || py >= height as i32 {
        return Some(tap);
    }
    for d in overlay.iter().rev() {
        if !d.shape.covers(px, py) {
            continue;
        }
        if d.enabled {
            tap.hit = Some(d.entity);
            return Some(tap);
        }
        if !tap.under_disabled.contains(&d.entity) {
            tap.under_disabled.push(d.entity);
        }
    }
    None
}

/// Resolve a tap at screen pixel (x, y). The projection must come from a
/// list built with `include_disabled = true` for misses to name disabled
/// entities.
pub fn pick(p: &Projected, x: f32, y: f32) -> Tap {
    let (px, py) = (x.floor() as i32, y.floor() as i32);
    let mut tap = Tap { x, y, hit: None, under_disabled: Vec::new(), ground: None };
    if px < 0 || py < 0 || px >= p.width as i32 || py >= p.height as i32 {
        return tap;
    }
    let here = Rect { x0: px, y0: py, x1: px + 1, y1: py + 1 };
    // The depth and rank of item `idx` at this pixel, if it covers it.
    let covers = |idx: usize| {
        let mut found = None;
        p.cover(idx, here, |_, _, d, rank| found = Some((d, rank)));
        found
    };
    let note_disabled = |tap: &mut Tap, id: Option<EntityId>| {
        if let Some(id) = id
            && !tap.under_disabled.contains(&id)
        {
            tap.under_disabled.push(id);
        }
    };

    // The 2D layer is in front of everything, last drawn on top.
    for idx in (p.world_len()..p.items.len()).rev() {
        if covers(idx).is_none() {
            continue;
        }
        let item = &p.items[idx];
        if item.enabled {
            tap.hit = item.entity;
            return tap;
        }
        note_disabled(&mut tap, item.entity);
    }

    // The world: replay what the renderer does at this one pixel.
    let mut shown: Option<(usize, f32)> = None;
    let mut held = (f32::INFINITY, 0);
    for idx in p.world_order() {
        if let Some((d, rank)) = covers(idx)
            && nearer(d, rank, held.0, held.1)
        {
            if !p.translucent(idx) {
                held = (d, rank);
            }
            shown = Some((idx, d));
        }
    }
    // Disabled things nearer than what is shown, nearest first.
    let limit = shown.map_or(f32::INFINITY, |(_, d)| d);
    let mut hidden: Vec<(f32, usize)> = (0..p.world_len())
        .filter(|i| !p.items[*i].enabled)
        .filter_map(|i| covers(i).filter(|(d, _)| *d < limit).map(|(d, _)| (d, i)))
        .collect();
    // Insertion sort: a single tapped pixel rarely has more than a couple of disabled items over it,
    // and avoids instantiating `slice::sort_by` at `opt-level = 3`.
    for i in 1..hidden.len() {
        let mut j = i;
        while j > 0 {
            let ord = hidden[j - 1].0.total_cmp(&hidden[j].0).then(hidden[j - 1].1.cmp(&hidden[j].1));
            if ord != std::cmp::Ordering::Greater {
                break;
            }
            hidden.swap(j - 1, j);
            j -= 1;
        }
    }
    for (_, idx) in hidden {
        note_disabled(&mut tap, p.items[idx].entity);
    }
    if let Some((idx, _)) = shown {
        match p.items[idx].entity {
            Some(id) => tap.hit = Some(id),
            None => tap.ground = Some(p.items[idx].cell),
        }
    }
    tap
}

/// A screen pixel that shows `id`, so a tap there hits it: as close as
/// possible to the middle of its front-most part that can be seen (a label
/// before a sprite before a block before a tile). `None` if the entity is
/// disabled, off-screen or completely covered. `frame` must be the rendering
/// of `p`.
pub fn tap_point(p: &Projected, frame: &Frame, id: EntityId) -> Option<[i32; 2]> {
    (0..p.items.len())
        .rev()
        .filter(|i| p.items[*i].entity == Some(id) && p.items[*i].enabled)
        .find_map(|i| owned_point(p, frame, i))
}

/// A screen pixel that shows ground cell `cell`, so a tap there is a ground
/// tap on it: as close as possible to the middle of the cell. `None` if the
/// cell is off-screen or completely covered. `frame` must be the rendering
/// of `p`.
pub fn ground_tap_point(p: &Projected, frame: &Frame, cell: [i32; 2]) -> Option<[i32; 2]> {
    let idx = p.items[..p.world_len()].iter().position(|i| i.entity.is_none() && i.cell == cell)?;
    owned_point(p, frame, idx)
}

/// Find a visible pixel in a scripted cell, including the surface of a road.
/// Never select a covering building, a neighbouring cell or a HUD element.
pub fn cell_tap_point(p: &Projected, frame: &Frame, cell: [i32; 2]) -> Option<[i32; 2]> {
    p.items[..p.world_len()]
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, i)| {
            i.enabled && i.cell == cell && matches!(i.part, crate::draw::Part::Ground | crate::draw::Part::Tile)
        })
        .find_map(|(idx, _)| owned_point(p, frame, idx))
}

/// The pixel owned by item `idx` nearest the middle of its bounds (ties: the
/// upper, then the left one).
fn owned_point(p: &Projected, frame: &Frame, idx: usize) -> Option<[i32; 2]> {
    let r = p.items[idx].bounds;
    let (cx, cy) = ((r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2);
    let area = r.intersect(&Rect { x0: 0, y0: 0, x1: p.width as i32, y1: p.height as i32 });
    let tag = idx as u32 + 1;
    let mut best: Option<(i64, i32, i32)> = None;
    for py in area.y0..area.y1 {
        let row = py as usize * p.width as usize;
        for px in area.x0..area.x1 {
            if frame.owner[row + px as usize] == tag {
                let d = (px - cx) as i64 * (px - cx) as i64 + (py - cy) as i64 * (py - cy) as i64;
                if best.is_none_or(|b| (d, py, px) < b) {
                    best = Some((d, py, px));
                }
            }
        }
    }
    best.map(|(_, py, px)| [px, py])
}

#[cfg(test)]
mod tests {
    use rwgpuengine_data::Vfs;
    use rwgpuengine_sim::World;

    use super::*;
    use crate::{Camera, View, draw, list, project};

    #[test]
    fn pick_overlay_matches_full_pick_for_hud_disabled_layers_and_bounds() {
        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"p\"\nmain_scene = \"scenes/s.toml\"\n");
        vfs.insert(
            "scenes/s.toml",
            r##"
[scene]
name = "s"

[ground]
size = [4, 4]

[[entity]]
name = "btn_back"
screen_pos = [20, 20]
sprite = { shape = "rect", size = [60, 40], color = "#204080" }

[[entity]]
name = "btn_cover"
enabled = false
screen_pos = [30, 25]
sprite = { shape = "rect", size = [40, 30], color = "#802020" }

[[entity]]
name = "btn_disabled_only"
enabled = false
screen_pos = [120, 20]
sprite = { shape = "rect", size = [40, 30], color = "#808020" }
"##,
        );
        let project_def = rwgpuengine_data::load_project(&vfs).0.unwrap();
        let mut loader = rwgpuengine_data::SceneLoader::new(&vfs);
        let scene = loader.load_scene("scenes/s.toml").unwrap_or_else(|| panic!("{:#?}", loader.diags));
        let world = World::new(&scene, 0);
        let view = View::new(&project_def, &scene);
        let camera = Camera::new(&scene);
        let rl = list::build(&world, &view, &camera, true);
        let seen = project(&rl);
        let overlay = draw::overlay(&world, true);

        // Plain enabled HUD hit, enabled HUD under disabled overlay, out-of-bounds:
        // pick_overlay resolves all of them identically to full pick.
        for (x, y, label) in [
            (25.0, 25.0, "enabled HUD"),
            (40.0, 35.0, "enabled HUD under disabled overlay"),
            (-1.0, 10.0, "left of viewport"),
            (9999.0, 10.0, "right of viewport"),
        ] {
            let fast = pick_overlay(&overlay, view.width, view.height, x, y).unwrap_or_else(|| {
                panic!("expected pick_overlay to resolve {label} at ({x}, {y})");
            });
            let full = pick(&seen, x, y);
            assert_eq!(fast, full, "{label}");
        }

        // Disabled overlay with no enabled overlay behind it, and empty space:
        // pick_overlay returns None so the caller falls back to full world projection.
        assert!(pick_overlay(&overlay, view.width, view.height, 130.0, 30.0).is_none());
        assert!(pick_overlay(&overlay, view.width, view.height, 300.0, 200.0).is_none());
    }
}
