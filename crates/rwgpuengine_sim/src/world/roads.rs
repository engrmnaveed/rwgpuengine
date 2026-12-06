//! The road network: the way from a cell toward a goal along roads, as a
//! question to an index (ADR 0034).
//!
//! The game names the prefabs that are roads ([`World::set_roads`]); a road
//! cell is a cell an enabled copy of one of them takes up, which the cell
//! index answers ([`Index::copy_on`](super::index::Index::copy_on)), never a
//! look at every entity. A question is answered from a distance field: for a
//! goal (a set of road cells), how many cells along roads each road cell is
//! from it, made by a search outward from the goal over road cells only. A
//! field is kept until a road changes (the index counts the changes), so a
//! hundred walkers going to one market cost one search, not a hundred.
//!
//! The fields are derived, like the index: not part of the state hash, the
//! same answers whether kept or made again. The searches of one step are
//! bounded by [`ROAD_CELLS_PER_STEP`]: a step that reaches it answers
//! [`Way::Cut`] for the rest of the step and logs an `error` event (E0306).
//! With [`World::check_against_scans`] on, every field is made again by
//! looking at every entity and compared with the one kept.

use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits::ROAD_CELLS_PER_STEP;

use super::{EntityId, World, fmt_cell, scan};
use crate::events::EventKind;

/// Fields kept at most; one more clears them (they are made again when asked).
const KEPT_FIELDS: usize = 64;

/// The four cells beside a cell, in the order every answer prefers them:
/// +x, +y, -x, -y.
pub(crate) const BESIDE: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

/// The way from a cell toward a goal along the roads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The cell is one of the goal's cells.
    Here,
    /// The next cell to step onto: a road cell one step nearer the goal (or,
    /// from a cell off the roads, the nearest road cell beside it).
    Next([i32; 2]),
    /// No road leads from here to the goal.
    NoWay,
    /// Not looked for: the road searches of this step reached their limit
    /// (E0306). Ask again in the next step.
    Cut,
}

/// How far each road cell is from a goal, along roads.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Field {
    dist: BTreeMap<[i32; 2], u32>,
}

impl Field {
    fn get(&self, c: [i32; 2]) -> Option<u32> {
        self.dist.get(&c).copied()
    }
}

/// What the world keeps about its road network (derived; not hashed).
#[derive(Clone, Debug, Default)]
pub(crate) struct RoadNet {
    /// The prefabs that are roads, as the game named them.
    pub(crate) prefabs: Vec<String>,
    /// The index's count of road changes the fields were made for.
    made_at: u64,
    /// The fields made since, by goal (its road cells, sorted).
    fields: BTreeMap<Vec<[i32; 2]>, Rc<Field>>,
}

impl World {
    /// Name the prefabs that are roads: the cells their enabled copies take
    /// up are the road network game code asks about ([`World::way`]). Game
    /// code sets this once, before the first step (`Game::roads`).
    pub fn set_roads(&mut self, prefabs: &[&str]) {
        self.roads.prefabs = prefabs.iter().map(|p| p.to_string()).collect();
        self.roads.fields.clear();
        self.index.set_roads(&self.roads.prefabs);
        self.roads.made_at = self.index.road_changes();
    }

    /// The prefabs that are roads ([`World::set_roads`]).
    pub fn road_prefabs(&self) -> &[String] {
        &self.roads.prefabs
    }

    /// Is `cell` a road cell: taken up by an enabled copy of a road prefab?
    pub fn is_road(&self, cell: [i32; 2]) -> bool {
        let found = self.index.copy_on(cell, self.index.road_numbers()).is_some();
        if self.checking() {
            let scanned = scan::copy_on(&self.entities, cell, &self.roads.prefabs).is_some();
            assert_eq!(found, scanned, "the index and the scan disagree on whether {cell:?} is a road");
        }
        found
    }

    /// The road cells beside entity `id`: up, down, left and right of the
    /// cells it covers, outside them, in the order of [`BESIDE`] around its
    /// edge. Where a walker steps out of a house, or goes to.
    pub fn roads_beside(&self, id: EntityId) -> Vec<[i32; 2]> {
        let Some(e) = self.get(id) else { return Vec::new() };
        let mut out = Vec::new();
        let [x, y] = e.cell();
        let [w, h] = [e.footprint[0].max(1), e.footprint[1].max(1)];
        let mut look = |c: [i32; 2]| {
            if !out.contains(&c) && self.is_road(c) {
                out.push(c);
            }
        };
        for j in 0..h {
            look([x.saturating_add(w), y.saturating_add(j)]);
        }
        for i in 0..w {
            look([x.saturating_add(i), y.saturating_add(h)]);
        }
        for j in 0..h {
            look([x.saturating_sub(1), y.saturating_add(j)]);
        }
        for i in 0..w {
            look([x.saturating_add(i), y.saturating_sub(1)]);
        }
        out
    }

    /// The way from `from` toward `goal` (a set of cells; those that are road
    /// cells count) along the roads: the next cell, `Here` on a goal cell,
    /// or `NoWay`. From a road cell the next cell is a road cell one step
    /// nearer; from a cell off the roads, the road cell beside it that is
    /// nearest the goal. Of two cells as near, the first of +x, +y, -x, -y.
    pub fn way(&mut self, from: [i32; 2], goal: &[[i32; 2]]) -> Way {
        let Some(field) = self.field(goal) else { return Way::Cut };
        if self.is_road(from) {
            let Some(d) = field.get(from) else { return Way::NoWay };
            if d == 0 {
                return Way::Here;
            }
            let next = BESIDE.iter().map(|s| [from[0] + s[0], from[1] + s[1]]).find(|c| field.get(*c) == Some(d - 1));
            return next.map_or(Way::NoWay, Way::Next);
        }
        if goal.contains(&from) {
            return Way::Here;
        }
        let mut best: Option<([i32; 2], u32)> = None;
        for s in BESIDE {
            let c = [from[0] + s[0], from[1] + s[1]];
            if let Some(d) = field.get(c)
                && best.is_none_or(|(_, b)| d < b)
            {
                best = Some((c, d));
            }
        }
        best.map_or(Way::NoWay, |(c, _)| Way::Next(c))
    }

    /// How many steps along the roads `from` is from `goal`: 0 on a goal
    /// cell; `None` when no road leads there, or the step's searches reached
    /// their limit.
    pub fn road_distance(&mut self, from: [i32; 2], goal: &[[i32; 2]]) -> Option<u32> {
        let field = self.field(goal)?;
        match field.get(from) {
            Some(d) => Some(d),
            None if goal.contains(&from) => Some(0),
            None if self.is_road(from) => None,
            None => BESIDE.iter().filter_map(|s| field.get([from[0] + s[0], from[1] + s[1]])).min().map(|d| d + 1),
        }
    }

    /// The distance field of `goal`: kept, or made now. `None` when the
    /// step's road searches have reached their limit.
    fn field(&mut self, goal: &[[i32; 2]]) -> Option<Rc<Field>> {
        if self.index.road_changes() != self.roads.made_at {
            self.roads.fields.clear();
            self.roads.made_at = self.index.road_changes();
        }
        let mut key: Vec<[i32; 2]> = goal.to_vec();
        key.sort_unstable();
        key.dedup();
        let kept = self.roads.fields.get(&key).cloned();
        let field = match kept {
            Some(f) => f,
            None => {
                if self.work.roads_cut {
                    return None;
                }
                let made = Rc::new(self.search(&key)?);
                if self.roads.fields.len() >= KEPT_FIELDS {
                    self.roads.fields.clear();
                }
                self.roads.fields.insert(key.clone(), Rc::clone(&made));
                made
            }
        };
        if self.checking() {
            let scanned = scan_field(self, &key);
            assert_eq!(*field, scanned, "the road field kept for {key:?} is not what a scan makes");
        }
        Some(field)
    }

    /// Search outward from the goal's road cells over road cells, counting
    /// each cell reached against the step's limit.
    fn search(&mut self, goal: &[[i32; 2]]) -> Option<Field> {
        let mut dist = BTreeMap::new();
        let mut queue = VecDeque::new();
        for &c in goal {
            if self.is_road(c) && dist.insert(c, 0).is_none() {
                queue.push_back(c);
            }
        }
        while let Some(c) = queue.pop_front() {
            if self.work.road_cells >= ROAD_CELLS_PER_STEP.get() {
                self.cut_roads(goal);
                return None;
            }
            self.work.road_cells += 1;
            let d = dist[&c];
            for s in BESIDE {
                let n = [c[0] + s[0], c[1] + s[1]];
                if !dist.contains_key(&n) && self.is_road(n) {
                    dist.insert(n, d + 1);
                    queue.push_back(n);
                }
            }
        }
        Some(Field { dist })
    }

    /// The road searches of this step reached their limit: say so once, and
    /// answer `Cut` for the rest of the step.
    fn cut_roads(&mut self, goal: &[[i32; 2]]) {
        let limit = ROAD_CELLS_PER_STEP.value;
        let toward = goal.first().map_or_else(|| "nowhere".to_string(), |c| fmt_cell(*c));
        let msg = format!(
            "the road searches of one step reached more than {limit} cells (looking for the way toward {toward}); \
             the road network answers nothing more in this step (E0306)"
        );
        self.reached(&ROAD_CELLS_PER_STEP, &msg);
        let data = Json::object().with("code", "E0306").with("goal", goal.first().copied());
        self.write(EventKind::Error, None, None, msg, data);
        self.work.roads_cut = true;
    }

    /// Bring the road network over to a rebuilt index: the same roads, and
    /// the fields stay good.
    pub(super) fn keep_roads(&mut self, changes: u64) {
        self.index.set_roads(&self.roads.prefabs);
        self.index.continue_road_changes(changes);
    }
}

/// The field of `goal` made by looking at every entity for road cells: the
/// definition [`World::field`] is held to.
fn scan_field(world: &World, goal: &[[i32; 2]]) -> Field {
    let road = |c: [i32; 2]| scan::copy_on(&world.entities, c, &world.roads.prefabs).is_some();
    let mut dist = BTreeMap::new();
    let mut queue = VecDeque::new();
    for &c in goal {
        if road(c) && dist.insert(c, 0).is_none() {
            queue.push_back(c);
        }
    }
    while let Some(c) = queue.pop_front() {
        let d = dist[&c];
        for s in BESIDE {
            let n = [c[0] + s[0], c[1] + s[1]];
            if !dist.contains_key(&n) && road(n) {
                dist.insert(n, d + 1);
                queue.push_back(n);
            }
        }
    }
    Field { dist }
}
