//! Free things (ADR 0035): a place off the grid, in metres, with any
//! heading; and the question every free place needs, who is near a point.
//!
//! A free thing is entered in the cell index on every cell its body (a circle
//! of `radius` about `at`) touches, so the index is the broad phase: "who is
//! within `distance` of this point" looks only at the cells that circle
//! touches (and one more all round, so a rounding at a cell's edge cannot
//! hide anyone), then measures each candidate exactly. [`scan_near`] is the
//! definition: every entity measured. The numbers are `f64` and every
//! operation is exact (`+ - * /`, comparisons), so every machine gives the
//! same answer.

use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits::NEAR_CELLS_PER_STEP;
use rwgpuengine_data::{FREE_FARTHEST, cell_of};

use super::entity::render_point;
use super::{Entity, EntityId, World};
use crate::events::EventKind;

/// Is `e` within `distance` metres of `point`, measured to the edge of its
/// body (a free thing's circle, or the square cells a thing on cells covers)?
/// Only things the index enters on cells are near anything: enabled, in the
/// world, free or taking up their cells.
pub(super) fn within(e: &Entity, point: [f64; 2], distance: f64, cell: f64) -> bool {
    if !e.enabled || !e.in_world() {
        return false;
    }
    if let Some(f) = &e.free {
        let (dx, dy) = (f.at[0] - point[0], f.at[1] - point[1]);
        let reach = distance + f.radius;
        return dx * dx + dy * dy <= reach * reach;
    }
    if !e.takes_space() {
        return false;
    }
    // The cells it covers, in metres: cell x spans (x - 0.5) to (x + 0.5) cells.
    let [x, y] = e.cell();
    let [w, h] = e.footprint;
    let lo = [(f64::from(x) - 0.5) * cell, (f64::from(y) - 0.5) * cell];
    let hi = [(f64::from(x) + f64::from(w) - 0.5) * cell, (f64::from(y) + f64::from(h) - 0.5) * cell];
    let dx = point[0] - point[0].clamp(lo[0], hi[0]);
    let dy = point[1] - point[1].clamp(lo[1], hi[1]);
    dx * dx + dy * dy <= distance * distance
}

/// Everyone within `distance` of `point`, by looking at every entity: the
/// definition the index's answer is held to.
pub(super) fn scan_near(entities: &[Entity], point: [f64; 2], distance: f64, cell: f64) -> Vec<EntityId> {
    entities.iter().filter(|e| within(e, point, distance, cell)).map(|e| e.id).collect()
}

impl World {
    /// Who is within `distance` metres of `point` (to the edge of each one's
    /// body), in id order: free things and things on cells. `None` when this
    /// step's questions have looked at [`NEAR_CELLS_PER_STEP`] cells (E0307);
    /// ask again in the next step.
    pub fn near(&mut self, point: [f64; 2], distance: f64) -> Option<Vec<EntityId>> {
        let distance = if distance.is_finite() { distance.max(0.0) } else { 0.0 };
        if self.work.near_cut || !point.iter().all(|v| v.is_finite()) {
            return if self.work.near_cut { None } else { Some(Vec::new()) };
        }
        // The cells the circle touches, and one more all round.
        let lo = cell_of([point[0] - distance, point[1] - distance], self.cell).map(|v| v.saturating_sub(1));
        let hi = cell_of([point[0] + distance, point[1] + distance], self.cell).map(|v| v.saturating_add(1));
        let cells = (i64::from(hi[0]) - i64::from(lo[0]) + 1) as u64 * (i64::from(hi[1]) - i64::from(lo[1]) + 1) as u64;
        if self.work.near_cells as u64 + cells > NEAR_CELLS_PER_STEP.value {
            let limit = NEAR_CELLS_PER_STEP.value;
            let msg = format!(
                "the questions \"who is near\" of one step looked at more than {limit} cells (the last one {cells} \
                 cells, {distance} metres about ({}, {})); they answer nothing more in this step (E0307)",
                point[0], point[1]
            );
            self.reached(&NEAR_CELLS_PER_STEP, &msg);
            let data = Json::object().with("code", "E0307").with("point", point).with("distance", distance);
            self.write(EventKind::Error, None, None, msg, data);
            self.work.near_cut = true;
            return None;
        }
        self.work.near_cells += cells as usize;
        let cell = self.cell;
        let found: Vec<EntityId> = self
            .index
            .on_cells(lo, hi)
            .into_iter()
            .filter(|id| within(&self.entities[*id as usize], point, distance, cell))
            .collect();
        if self.checking() {
            let scanned = scan_near(&self.entities, point, distance, cell);
            assert_eq!(found, scanned, "the index and the scan disagree on who is within {distance} of {point:?}");
        }
        Some(found)
    }

    /// Stand free thing `id` at `at` (metres); its heading and body stay. The
    /// index follows. False for a thing on cells or a point too far out.
    pub fn put_free(&mut self, id: EntityId, at: [f64; 3]) -> bool {
        let cell = self.cell;
        if !at.iter().all(|v| v.is_finite()) || at.iter().take(2).any(|v| (v / cell).abs() > FREE_FARTHEST) {
            return false;
        }
        let Some(e) = self.entities.0.get_mut(id as usize) else { return false };
        let Some(f) = e.free.as_mut() else { return false };
        f.at = at;
        e.pos = render_point(at, cell);
        self.resync(id);
        true
    }

    /// Turn free thing `id` to `heading` degrees. False for a thing on cells.
    pub fn set_heading(&mut self, id: EntityId, heading: f64) -> bool {
        if !heading.is_finite() {
            return false;
        }
        match self.entities.0.get_mut(id as usize).and_then(|e| e.free.as_mut()) {
            Some(f) => {
                f.heading = heading;
                true
            }
            None => false,
        }
    }

    /// The cell a point in metres lies in.
    pub fn cell_at(&self, point: [f64; 2]) -> [i32; 2] {
        cell_of(point, self.cell)
    }
}
