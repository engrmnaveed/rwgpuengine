//! The cell index: what the world keeps about its entities so that no rule
//! has to look at all of them (ADR 0026).
//!
//! - which entities are on each cell ([`Cells`]),
//! - what a question about space needs to know of an entity, 24 bytes each
//!   ([`Fact`]), so that answering never reads the entity itself,
//! - which entities have each behavior, in id order,
//! - how many enabled copies each prefab has, and which entities are its
//!   copies, in id order (what game code asks with `Step::with`),
//! - how many times a road has changed (the road network's fields are kept
//!   until then; `roads.rs`).
//!
//! An entity is entered once for every cell its body covers, so a footprint
//! of w x h costs w x h entries.
//!
//! All of it is derived: [`Index::build`] makes it from the entities alone,
//! it is not part of the state hash, and [`Index::differs_from`] says where
//! a kept index and a rebuilt one disagree. The rules tell it what they
//! change ([`Index::moved`], [`Index::resync`], [`Index::enter`]); anything
//! else that changes an entity goes through
//! [`World::get_mut`](super::World::get_mut), which calls `resync` when it
//! is done. `scan.rs` is the definition of every answer given here.

use std::collections::BTreeMap;

use super::cells::Cells;
use super::{Entity, EntityId};

const ENABLED: u16 = 1 << 0;
/// In the world and taking up its cells once enabled: drawn there, solid,
/// pushable, an actor or a trigger ([`Entity::takes_space`] without `enabled`).
const BODY: u16 = 1 << 1;
/// Solid or pushable: it blocks as "solid".
const SOLID: u16 = 1 << 2;
const ACTOR: u16 = 1 << 3;
const PUSHABLE: u16 = 1 << 4;
const MOVER: u16 = 1 << 5;
const PATROL: u16 = 1 << 6;
const WANDER: u16 = 1 << 7;
const TRIGGER: u16 = 1 << 8;
/// It stands free (ADR 0035): entered in every cell its body touches, and
/// asked about only by "who is near"; it blocks nothing and takes no cell.
const FREE: u16 = 1 << 9;
/// A free thing with a body the physics moves (ADR 0038): what other bodies
/// collide with, beside the blockers on cells.
const PHYS: u16 = 1 << 10;
/// An entity from a `road` prefab on cells (ADR 0046).
#[cfg(feature = "city")]
const CITY_ROAD: u16 = 1 << 11;
/// What holds a plate ([`Entity::holds_plates`]).
const WEIGHT: u16 = ACTOR | PUSHABLE;
/// The bits that decide, with the cell and the footprint, where an entity is entered.
const PLACED_BY: u16 = ENABLED | BODY | WEIGHT | FREE;

const NO_PREFAB: u32 = u32::MAX;

/// A behavior an entity can have. The index lists who has each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Mover,
    Patrol,
    Wander,
    Trigger,
    Body,
}

const KINDS: [(Kind, u16); 5] = [
    (Kind::Mover, MOVER),
    (Kind::Patrol, PATROL),
    (Kind::Wander, WANDER),
    (Kind::Trigger, TRIGGER),
    (Kind::Body, PHYS),
];

/// What the index knows about one entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fact {
    cell: [i32; 2],
    footprint: [i32; 2],
    /// Its prefab's number in [`Index::prefabs`], or `NO_PREFAB`.
    prefab: u32,
    bits: u16,
    /// Road speed in km/h (`0` when not a city road; occupies the 2 trailing padding bytes).
    #[cfg(feature = "city")]
    road_speed: u16,
}

impl Fact {
    /// An entity the index has not been told about: nowhere, nothing.
    const UNKNOWN: Fact = Fact {
        cell: [0, 0],
        footprint: [0, 0],
        prefab: NO_PREFAB,
        bits: 0,
        #[cfg(feature = "city")]
        road_speed: 0,
    };

    fn of(e: &Entity, prefab: u32, cell: f64) -> Fact {
        if let Some(f) = &e.free {
            let (lo, size) = rwgpuengine_data::free_cells(f.at, f.radius, cell);
            let enabled = if e.enabled { ENABLED } else { 0 };
            let bits = enabled | FREE | if e.body.is_some() { PHYS } else { 0 };
            return Fact {
                cell: lo,
                footprint: size,
                prefab,
                bits,
                #[cfg(feature = "city")]
                road_speed: 0,
            };
        }
        let actor = e.mover.is_some() || e.patrol.is_some() || e.wander.is_some();
        let drawn =
            e.tile.is_some() || e.block.is_some() || e.shapes.is_some() || e.sprite.is_some() || e.label.is_some();
        let body = e.screen_pos.is_none() && (drawn || e.trigger.is_some() || e.solid || e.pushable || actor);
        #[cfg(feature = "city")]
        let road_speed = e.road.filter(|_| e.screen_pos.is_none()).map_or(0, |r| r.speed);
        #[cfg_attr(not(feature = "city"), allow(unused_mut))]
        let mut bits = [
            (e.enabled, ENABLED),
            (body, BODY),
            (e.solid || e.pushable, SOLID),
            (actor, ACTOR),
            (e.pushable, PUSHABLE),
            (e.mover.is_some(), MOVER),
            (e.patrol.is_some(), PATROL),
            (e.wander.is_some(), WANDER),
            (e.trigger.is_some(), TRIGGER),
        ]
        .into_iter()
        .fold(0, |bits, (on, bit)| if on { bits | bit } else { bits });
        #[cfg(feature = "city")]
        if road_speed > 0 {
            bits |= CITY_ROAD;
        }
        Fact {
            cell: e.cell(),
            footprint: e.footprint,
            prefab,
            bits,
            #[cfg(feature = "city")]
            road_speed,
        }
    }

    fn has(self, bits: u16) -> bool {
        self.bits & bits != 0
    }

    /// [`Entity::covers`], from what the index knows.
    fn covers(self, c: [i32; 2]) -> bool {
        let [x, y] = self.cell;
        c[0] >= x && c[1] >= y && c[0] < x.wrapping_add(self.footprint[0]) && c[1] < y.wrapping_add(self.footprint[1])
    }

    /// The cells the entity is entered on: every cell its body covers, and
    /// the cell it stands on if it can hold a plate (the same cell, for
    /// anything a scene file can describe). None while it is disabled.
    fn each_cell(self, mut f: impl FnMut([i32; 2])) {
        if !self.has(ENABLED) {
            return;
        }
        let [x, y] = self.cell;
        let mut on_its_cell = false;
        // A footprint that would pass the largest cell covers nothing, as in `covers`.
        if (self.has(BODY) || self.has(FREE))
            && let (Some(x1), Some(y1)) = (x.checked_add(self.footprint[0]), y.checked_add(self.footprint[1]))
        {
            for cy in y..y1 {
                for cx in x..x1 {
                    f([cx, cy]);
                }
            }
            on_its_cell = x1 > x && y1 > y;
        }
        if self.has(WEIGHT) && !on_its_cell {
            f(self.cell);
        }
    }

    fn placed_like(self, other: Fact) -> bool {
        self.cell == other.cell && self.footprint == other.footprint && self.bits & PLACED_BY == other.bits & PLACED_BY
    }
}

#[derive(Clone, Debug)]
pub(super) struct Index {
    cells: Cells,
    /// One per entity, by id.
    facts: Vec<Fact>,
    /// Who has each behavior, enabled or not, in id order (by [`KINDS`]).
    with: [Vec<EntityId>; 5],
    /// The number of each prefab name seen so far.
    prefabs: BTreeMap<String, u32>,
    /// Enabled copies per prefab number.
    copies: Vec<u32>,
    /// Every copy of each prefab, enabled or not, in id order, by number.
    members: Vec<Vec<EntityId>>,
    /// The prefabs that are roads, by number (the game's road network).
    roads: Vec<u32>,
    /// Metres a cell: where free things' bodies are entered.
    cell: f64,
    /// How many times something about a copy of a road prefab changed: its
    /// cells, whether it is enabled, or whether it is a road at all. The
    /// road network keeps its distance fields while this stays the same.
    road_changes: u64,
    /// Entities carrying `road` on cells, enabled or not, in id order (ADR 0046).
    #[cfg(feature = "city")]
    city_roads: Vec<EntityId>,
    /// How many times any city road entity changed (added, moved, enabled/disabled,
    /// footprint or speed changed). The city road graph rebuilds when this advances.
    #[cfg(feature = "city")]
    city_road_changes: u64,
}

/// How large the index is (`World::index_stats`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexStats {
    /// Cells of the ground that are an array.
    pub ground_cells: usize,
    /// Entries: an entity on a cell.
    pub entries: usize,
    /// Bytes held, lists and facts included.
    pub bytes: usize,
}

impl Index {
    /// The index of these entities. `ground` is the ground's size, if the
    /// world has one: its cells are an array, all others a sorted map.
    pub fn build(entities: &[Entity], ground: Option<[i32; 2]>, cell: f64) -> Index {
        let cells = match ground {
            Some(size) => Cells::new(Some(size)),
            None => Self::cells_without_ground(entities),
        };
        let mut index = Index {
            cells,
            facts: Vec::with_capacity(entities.len()),
            with: Default::default(),
            prefabs: BTreeMap::new(),
            copies: Vec::new(),
            members: Vec::new(),
            roads: Vec::new(),
            cell,
            road_changes: 0,
            #[cfg(feature = "city")]
            city_roads: Vec::new(),
            #[cfg(feature = "city")]
            city_road_changes: 0,
        };
        for e in entities {
            index.enter(e);
        }
        index
    }

    /// The cells of a world without a ground: an array over the cells its
    /// entities stand on and cover now, so that a world of many actors and no
    /// ground is not ten times slower per move (ADR 0027). Cells outside it,
    /// where they walk to or are spawned, are in the sorted map.
    fn cells_without_ground(entities: &[Entity]) -> Cells {
        if entities.is_empty() {
            return Cells::new(None);
        }
        let mut lo = [i64::MAX; 2];
        let mut hi = [i64::MIN; 2];
        for e in entities {
            let c = e.cell();
            for axis in 0..2 {
                let start = i64::from(c[axis]);
                lo[axis] = lo[axis].min(start);
                hi[axis] = hi[axis].max(start + i64::from(e.footprint[axis].max(1)));
            }
        }
        // Only where the entities are dense enough to fill it: an array of
        // 4 bytes a cell for at most 16 cells an entity (the town of 50,000
        // has 4). A few entities far apart stay in the map.
        let cells = (hi[0] - lo[0]).saturating_mul(hi[1] - lo[1]);
        if cells > 16 * entities.len() as i64 + 4_096 {
            return Cells::new(None);
        }
        Cells::over([lo[0] as i32, lo[1] as i32], [(hi[0] - lo[0]) as i32, (hi[1] - lo[1]) as i32])
    }

    /// A new entity, the next id.
    pub fn enter(&mut self, e: &Entity) {
        let id = self.facts.len() as EntityId;
        self.facts.push(Fact::UNKNOWN);
        self.resync(id, e);
    }

    fn prefab_number(&mut self, e: &Entity) -> u32 {
        match e.prefab.as_deref() {
            Some(name) => self.number(name),
            None => NO_PREFAB,
        }
    }

    /// The number of a prefab name, given now if it has none yet.
    fn number(&mut self, name: &str) -> u32 {
        if let Some(n) = self.prefabs.get(name) {
            return *n;
        }
        let n = self.copies.len() as u32;
        self.prefabs.insert(name.to_string(), n);
        self.copies.push(0);
        self.members.push(Vec::new());
        n
    }

    /// The prefabs that are roads, by name: their copies' cells make the road
    /// network (`roads.rs`). Counts as a change of the roads.
    pub fn set_roads(&mut self, names: &[String]) {
        self.roads = names.iter().map(|n| self.number(n)).collect();
        self.road_changes += 1;
    }

    /// Is this prefab number a road's? A world whose game names no roads
    /// (every data-only one) answers at once: this is asked on every move.
    #[inline]
    fn is_road(&self, prefab: u32) -> bool {
        !self.roads.is_empty() && prefab != NO_PREFAB && self.roads.contains(&prefab)
    }

    /// How many times a road has changed (see [`Index::set_roads`]).
    pub fn road_changes(&self) -> u64 {
        self.road_changes
    }

    /// Go on counting road changes from `n`: an index rebuilt from the
    /// entities is the same index, and the fields made for it stay good.
    pub fn continue_road_changes(&mut self, n: u64) {
        self.road_changes = n;
    }

    /// The numbers of the road prefabs.
    pub fn road_numbers(&self) -> &[u32] {
        &self.roads
    }

    /// Entities carrying `road` on cells, enabled or not, in id order (ADR 0046).
    #[cfg(feature = "city")]
    pub fn city_roads(&self) -> &[EntityId] {
        &self.city_roads
    }

    /// Visit every enabled city-road entity's `(cell, footprint, speed_kmh)` from
    /// the compact 24-byte `Fact` table without reading `World::entities` (ADR 0026, ADR 0046).
    #[cfg(feature = "city")]
    pub fn for_each_enabled_city_road(&self, mut f: impl FnMut([i32; 2], [i32; 2], u16)) {
        for &id in &self.city_roads {
            let fact = self.facts[id as usize];
            if fact.has(ENABLED) && fact.road_speed > 0 {
                f(fact.cell, fact.footprint, fact.road_speed);
            }
        }
    }

    /// How many times a city road entity changed (ADR 0046).
    #[cfg(feature = "city")]
    pub fn city_road_changes(&self) -> u64 {
        self.city_road_changes
    }

    /// Preserve `city_road_changes` across an index rebuild.
    #[cfg(feature = "city")]
    pub fn continue_city_road_changes(&mut self, n: u64) {
        self.city_road_changes = n;
    }

    /// Bring everything kept about entity `id` up to date with `e`, whatever
    /// changed: where it is, whether it is enabled, what it is.
    pub fn resync(&mut self, id: EntityId, e: &Entity) {
        let prefab = self.prefab_number(e);
        let new = Fact::of(e, prefab, self.cell);
        let old = self.facts[id as usize];
        if new == old {
            return;
        }
        if !new.placed_like(old) {
            self.replace(id, old, new);
        }
        for (i, (_, bit)) in KINDS.iter().enumerate() {
            if new.has(*bit) != old.has(*bit) {
                let list = &mut self.with[i];
                match (list.binary_search(&id), new.has(*bit)) {
                    (Err(at), true) => list.insert(at, id),
                    (Ok(at), false) => {
                        list.remove(at);
                    }
                    _ => {}
                }
            }
        }
        if old.has(ENABLED) && old.prefab != NO_PREFAB {
            self.copies[old.prefab as usize] -= 1;
        }
        if new.has(ENABLED) && new.prefab != NO_PREFAB {
            self.copies[new.prefab as usize] += 1;
        }
        if old.prefab != new.prefab {
            if old.prefab != NO_PREFAB {
                let list = &mut self.members[old.prefab as usize];
                if let Ok(at) = list.binary_search(&id) {
                    list.remove(at);
                }
            }
            if new.prefab != NO_PREFAB {
                let list = &mut self.members[new.prefab as usize];
                if let Err(at) = list.binary_search(&id) {
                    list.insert(at, id);
                }
            }
        }
        if self.is_road(old.prefab) || self.is_road(new.prefab) {
            self.road_changes += 1;
        }
        #[cfg(feature = "city")]
        {
            if new.has(CITY_ROAD) != old.has(CITY_ROAD) {
                if new.has(CITY_ROAD) {
                    if self.city_roads.last().is_none_or(|&last| id > last) {
                        self.city_roads.push(id);
                    } else if let Err(at) = self.city_roads.binary_search(&id) {
                        self.city_roads.insert(at, id);
                    }
                } else if let Ok(at) = self.city_roads.binary_search(&id) {
                    self.city_roads.remove(at);
                }
            }
            if (old.has(CITY_ROAD) || new.has(CITY_ROAD))
                && (old.has(ENABLED) != new.has(ENABLED)
                    || old.has(CITY_ROAD) != new.has(CITY_ROAD)
                    || old.cell != new.cell
                    || old.footprint != new.footprint
                    || old.road_speed != new.road_speed)
            {
                self.city_road_changes += 1;
            }
        }
        self.facts[id as usize] = new;
    }

    /// Entity `id` now stands on `cell` and nothing else about it changed:
    /// what a step of movement does, without looking at the entity.
    pub fn moved(&mut self, id: EntityId, cell: [i32; 2]) {
        let old = self.facts[id as usize];
        let new = Fact { cell, ..old };
        if new == old {
            return;
        }
        self.replace(id, old, new);
        if self.is_road(old.prefab) {
            self.road_changes += 1;
        }
        #[cfg(feature = "city")]
        if old.has(CITY_ROAD) && old.has(ENABLED) {
            self.city_road_changes += 1;
        }
        self.facts[id as usize] = new;
    }

    /// Take entity `id` off the cells `old` says it is on and put it on `new`'s.
    fn replace(&mut self, id: EntityId, old: Fact, new: Fact) {
        old.each_cell(|c| self.cells.remove(c, id));
        new.each_cell(|c| self.cells.add(c, id));
    }

    /// The first entity that stops something entering `cell`, and whether a
    /// second one does too. Pushables count as solid.
    pub fn blockers(&self, cell: [i32; 2], except: EntityId) -> (Option<(EntityId, &'static str)>, bool) {
        let mut found = self.cells.at(cell).filter_map(|id| {
            let f = self.facts[id as usize];
            // Entered here as a body (not only as a weight on its own cell).
            if id == except || !f.has(BODY) || !f.covers(cell) {
                None
            } else if f.has(SOLID) {
                Some((id, "solid"))
            } else if f.has(ACTOR) {
                Some((id, "actor"))
            } else {
                None
            }
        });
        let first = found.next();
        (first, first.is_some() && found.next().is_some())
    }

    /// The first entity that takes up `cell` for placement.
    pub fn taking(&self, cell: [i32; 2]) -> Option<EntityId> {
        self.cells.at(cell).find(|id| {
            let f = self.facts[*id as usize];
            f.has(BODY) && f.covers(cell)
        })
    }

    /// The first enabled copy, in id order, of one of `prefabs` (their
    /// numbers, from [`Index::prefab`]) that takes up `cell`.
    pub fn copy_on(&self, cell: [i32; 2], prefabs: &[u32]) -> Option<EntityId> {
        self.cells.at(cell).find(|id| {
            let f = self.facts[*id as usize];
            f.has(BODY) && f.covers(cell) && prefabs.contains(&f.prefab)
        })
    }

    /// Who is entered on the cells from `lo` to `hi` (both included): the
    /// things there, free or on cells, each once, in id order. The candidates
    /// for "who is near"; the caller measures each.
    pub fn on_cells(&self, lo: [i32; 2], hi: [i32; 2]) -> Vec<EntityId> {
        let mut out = Vec::new();
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                out.extend(self.cells.at([x, y]).filter(|id| {
                    let f = self.facts[*id as usize];
                    f.has(BODY) || f.has(FREE)
                }));
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// What a body could touch: who is entered on the cells from `lo` to `hi`
    /// (both included) and stops a body, a blocker on cells (solid, pushable or
    /// an actor) or another body, except `except`; each once, in id order,
    /// into `out`. The caller measures each (ADR 0038).
    #[cfg(feature = "physics")]
    pub fn obstacles(&self, lo: [i32; 2], hi: [i32; 2], except: EntityId, out: &mut Vec<EntityId>) {
        out.clear();
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                out.extend(self.cells.at([x, y]).filter(|id| {
                    let f = self.facts[*id as usize];
                    *id != except && (f.has(PHYS) || (f.has(BODY) && (f.has(SOLID) || f.has(ACTOR))))
                }));
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    /// Enabled physics bodies entered on the cells from `lo` to `hi` (both
    /// included), except `except`, each once in id order, into `out`.
    #[cfg(feature = "district")]
    pub fn bodies_on(&self, lo: [i32; 2], hi: [i32; 2], except: EntityId, out: &mut Vec<EntityId>) {
        out.clear();
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                out.extend(self.cells.at([x, y]).filter(|id| *id != except && self.facts[*id as usize].has(PHYS)));
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    /// The number of a prefab the index has seen a copy of.
    pub fn prefab(&self, name: &str) -> Option<u32> {
        self.prefabs.get(name).copied()
    }

    /// Every copy of a prefab, enabled or not, in id order.
    pub fn all_copies(&self, prefab: &str) -> &[EntityId] {
        self.prefabs.get(prefab).map_or(&[], |n| &self.members[*n as usize])
    }

    /// The enabled copies of a prefab, in id order.
    pub fn enabled_copies(&self, prefab: &str) -> Vec<EntityId> {
        let Some(n) = self.prefabs.get(prefab) else { return Vec::new() };
        self.members[*n as usize].iter().copied().filter(|id| self.facts[*id as usize].has(ENABLED)).collect()
    }

    /// Adds to `out`, in id order, the actors and pushables that stand on
    /// `cell`, other than `except`.
    pub fn weights_on(&self, cell: [i32; 2], except: EntityId, out: &mut Vec<EntityId>) {
        out.extend(self.cells.at(cell).filter(|id| {
            let f = self.facts[*id as usize];
            *id != except && f.has(WEIGHT) && f.cell == cell
        }));
    }

    /// Fill `out` with the enabled entities with a behavior, in id order,
    /// reusing its allocation.
    pub fn enabled_with_into(&self, kind: Kind, out: &mut Vec<EntityId>) {
        out.clear();
        out.extend(self.all_with(kind).iter().copied().filter(|id| self.facts[*id as usize].has(ENABLED)));
    }

    /// The entities with a behavior, enabled or not, in id order.
    pub fn all_with(&self, kind: Kind) -> &[EntityId] {
        &self.with[KINDS.iter().position(|(k, _)| *k == kind).expect("a kind")]
    }

    /// The enabled copies of `prefab`.
    pub fn copies(&self, prefab: &str) -> usize {
        self.prefabs.get(prefab).map_or(0, |n| self.copies[*n as usize] as usize)
    }

    pub fn stats(&self) -> IndexStats {
        let (ground_cells, entries, cells_bytes) = self.cells.stats();
        let lists: usize = self.with.iter().map(|l| l.capacity() * 4).sum();
        let members: usize = self.members.iter().map(|l| l.capacity() * 4).sum();
        let bytes = cells_bytes
            + self.facts.capacity() * std::mem::size_of::<Fact>()
            + lists
            + members
            + self.copies.capacity() * 4;
        IndexStats { ground_cells, entries, bytes }
    }

    /// Where this index and `other` disagree, if anywhere. Two indexes of
    /// the same entities hold the same things, whatever happened on the way:
    /// prefabs may be numbered in another order and nodes lie elsewhere, so
    /// they are compared by what they say.
    pub fn differs_from(&self, other: &Index) -> Option<String> {
        if self.facts.len() != other.facts.len() {
            return Some(format!("{} entities are known, {} expected", self.facts.len(), other.facts.len()));
        }
        let names = |index: &Index| -> Vec<String> {
            let mut names = vec![String::new(); index.copies.len()];
            for (name, n) in &index.prefabs {
                names[*n as usize].clone_from(name);
            }
            names
        };
        let (mine, theirs) = (names(self), names(other));
        for (id, (a, b)) in self.facts.iter().zip(&other.facts).enumerate() {
            #[cfg(feature = "city")]
            let same_road = a.road_speed == b.road_speed;
            #[cfg(not(feature = "city"))]
            let same_road = true;
            let same = (a.cell, a.footprint, a.bits) == (b.cell, b.footprint, b.bits)
                && same_road
                && mine.get(a.prefab as usize) == theirs.get(b.prefab as usize);
            if !same {
                return Some(format!("entity #{id} is known as {a:?}, expected {b:?}"));
            }
        }
        for (i, (kind, _)) in KINDS.iter().enumerate() {
            if self.with[i] != other.with[i] {
                return Some(format!("the {kind:?} list is {:?}, expected {:?}", self.with[i], other.with[i]));
            }
        }
        #[cfg(feature = "city")]
        if self.city_roads != other.city_roads {
            return Some(format!("the city_roads list is {:?}, expected {:?}", self.city_roads, other.city_roads));
        }
        let counted = |index: &Index| -> BTreeMap<String, u32> {
            let all = index.prefabs.iter().map(|(k, n)| (k.clone(), index.copies[*n as usize]));
            all.filter(|(_, n)| *n > 0).collect()
        };
        if counted(self) != counted(other) {
            return Some(format!("enabled copies are {:?}, expected {:?}", counted(self), counted(other)));
        }
        let copies = |index: &Index| -> BTreeMap<String, Vec<EntityId>> {
            let all = index.prefabs.iter().map(|(k, n)| (k.clone(), index.members[*n as usize].clone()));
            all.filter(|(_, ids)| !ids.is_empty()).collect()
        };
        if copies(self) != copies(other) {
            return Some(format!("the copies are {:?}, expected {:?}", copies(self), copies(other)));
        }
        let (mine, theirs) = (self.cells.listing(), other.cells.listing());
        if mine != theirs {
            let odd = mine.iter().zip(&theirs).find(|(a, b)| a != b);
            return Some(match odd {
                Some((a, b)) => format!("cell {:?} holds {:?}, expected cell {:?} to hold {:?}", a.0, a.1, b.0, b.1),
                None => format!("{} cells hold someone, {} expected", mine.len(), theirs.len()),
            });
        }
        None
    }
}
