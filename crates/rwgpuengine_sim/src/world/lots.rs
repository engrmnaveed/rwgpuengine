//! Painted 2 × 2 lots, growth in rotation and road-distance coverage (ADR 0050).
//! The engine owns frontage, timing and reachability. The game's growth
//! callback owns demand, supply and the land value needed at each level.

mod coverage;

use std::collections::{BTreeMap, BTreeSet};

use rwgpuengine_core::hash::Hasher64;
use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits::{CITY_COVERAGE_CELLS, CITY_PARKS, CITY_PREMISES, LOT_VISITS_PER_STEP, Limit};

use super::World;
use super::network::{ROAD_DIRS, RoadGraph};
use crate::{EventKind, Population, Step};

type Cell = [i32; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CityZone {
    Homes,
    Shops,
    Works,
    Park,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityLot {
    /// Stable for the life of the zone. A building can leave and grow back.
    pub id: u32,
    /// Lowest x and y of the four covered cells.
    pub pos: Cell,
    /// Road cell the lot faces, preserved when its road is cut.
    pub road: Cell,
    /// Direction toward the road, in [`ROAD_DIRS`] order.
    pub facing: u8,
    pub zone: CityZone,
    /// 0 for an empty zone, 1–3 for buildings, 1 for a park.
    pub level: u8,
    /// Time of last change and first observation of lost access, on the game's clock.
    pub changed: Option<u64>,
    pub disconnected: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct CityLots {
    slots: Vec<Option<CityLot>>,
    free: BTreeSet<u32>,
    by_cell: BTreeMap<Cell, u32>,
    blocks: BTreeMap<Cell, Vec<u32>>,
    counts: [[u32; 4]; 4],
    cursor: usize,
    parks: BTreeMap<u32, Cell>,
    coverage: coverage::Coverage,
    /// Revision for renderers. Only changes to visible lots advance it.
    pub version: u64,
}

fn cells([x, y]: Cell) -> Option<[Cell; 4]> {
    let right = x.checked_add(1)?;
    let bottom = y.checked_add(1)?;
    Some([[x, y], [right, y], [x, bottom], [right, bottom]])
}

impl CityLots {
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// In lot id order, including empty zoned lots. For rendering and inspection.
    pub fn iter(&self) -> impl Iterator<Item = &CityLot> {
        self.slots.iter().flatten()
    }

    /// Spatial index of developable lots, by the lowest cell of an 8 × 8
    /// block. Parks use the game's own models instead. These ids remain
    /// stable through bulldozing, vacancy and regrowth.
    pub fn blocks(&self) -> impl Iterator<Item = (Cell, &[u32])> {
        self.blocks.iter().map(|(&cell, ids)| (cell, ids.as_slice()))
    }

    pub fn get(&self, id: u32) -> Option<&CityLot> {
        self.slots.get(id as usize)?.as_ref()
    }

    pub fn at(&self, cell: Cell) -> Option<&CityLot> {
        self.get(*self.by_cell.get(&cell)?)
    }

    pub fn count(&self, zone: CityZone, level: u8) -> u32 {
        self.counts[zone as usize].get(level as usize).copied().unwrap_or(0)
    }

    /// Sum of park contributions at a road cell or a lot's frontage.
    pub fn land_value(&self, cell: Cell) -> u32 {
        self.coverage.value(self.at(cell).map_or(cell, |lot| lot.road))
    }

    pub(super) fn is_pristine(&self) -> bool {
        self.slots.is_empty()
    }

    pub(super) fn hash_into(&self, h: &mut Hasher64) {
        // All lookup tables and the park field derive from the slots and graph.
        h.u64(self.cursor as u64).u64(self.slots.len() as u64);
        for slot in &self.slots {
            h.bool(slot.is_some());
            if let Some(lot) = slot {
                for coord in lot.pos.into_iter().chain(lot.road) {
                    h.i64(i64::from(coord));
                }
                h.u8(lot.facing).u8(lot.zone as u8).u8(lot.level);
                for time in [lot.changed, lot.disconnected] {
                    h.bool(time.is_some());
                    if let Some(t) = time {
                        h.u64(t);
                    }
                }
            }
        }
    }

    /// Nearest frontage first, ties in ROAD_DIRS order. One row of lots
    /// can stand behind another. Neither row can extend past four cells.
    fn frontage(&self, pos: Cell) -> Option<(Cell, u8)> {
        for depth in 1..=3 {
            for (dir, [dx, dy]) in ROAD_DIRS.into_iter().enumerate() {
                for along in 0..2 {
                    let offset = |delta| if delta == 0 { along } else { delta * depth + i32::from(delta > 0) };
                    if let (Some(x), Some(y)) = (pos[0].checked_add(offset(dx)), pos[1].checked_add(offset(dy)))
                        && self.coverage.component([x, y]) != 0
                    {
                        return Some(([x, y], dir as u8));
                    }
                }
            }
        }
        None
    }

    /// Restore the field from a road graph. The world accounts visits
    /// across edits and park tools together. This is the isolated benchmark.
    pub fn sync_network(&mut self, net: &RoadGraph) -> bool {
        self.coverage.sync(net, &self.parks, &mut 0)
    }
}

impl World {
    pub fn city_lots(&self) -> &CityLots {
        &self.city_lots
    }

    pub fn land_value(&self, cell: Cell) -> u32 {
        self.city_lots.land_value(cell)
    }

    fn cut_lots(&mut self, limit: &'static Limit) {
        self.cut_step(
            limit,
            None,
            None,
            format!("{} exceeded {}", limit.name, limit.value),
            Json::object().with("code", limit.code.unwrap().code).with("limit", limit.name).with("max", limit.value),
        );
    }

    pub(super) fn sync_lot_network(&mut self) {
        // A road graph alone needs no fields until the first paint.
        if self.city_lots.coverage.ready || !self.city_lots.is_empty() {
            self.refresh_lots();
        }
    }

    fn refresh_lots(&mut self) -> bool {
        if !self.city_lots.coverage.sync(&self.network, &self.city_lots.parks, &mut self.work.coverage_cells) {
            self.cut_lots(&CITY_COVERAGE_CELLS);
            return false;
        }
        true
    }

    fn lots_ready(&mut self) -> bool {
        !self.work.cut && (self.city_lots.coverage.ready || self.refresh_lots())
    }

    /// Paint one lot at the lowest cell of its 2 × 2 footprint. The road
    /// must be present in the graph when the tool runs.
    pub fn paint_lot(&mut self, pos: Cell, zone: CityZone) -> Option<u32> {
        let footprint = cells(pos)?;
        if !self.lots_ready() {
            return None;
        }
        for cell in footprint {
            if self.ground.as_ref().is_some_and(|g| !g.contains(cell) || g.terrain_at(cell).is_some_and(|t| !t.build))
                || self.city_lots.coverage.component(cell) != 0
                || self.city_lots.by_cell.contains_key(&cell)
                || self.taking(cell).is_some()
            {
                return None;
            }
        }
        let lots = &mut self.city_lots;
        let (road, facing) = lots.frontage(pos)?;
        if lots.len() >= CITY_PREMISES.get() {
            self.cut_lots(&CITY_PREMISES);
            return None;
        }
        let level = u8::from(zone == CityZone::Park);
        if zone == CityZone::Park {
            if lots.parks.len() >= CITY_PARKS.get() {
                self.cut_lots(&CITY_PARKS);
                return None;
            }
            if !lots.coverage.park(road, true, &mut self.work.coverage_cells) {
                self.cut_lots(&CITY_COVERAGE_CELLS);
                return None;
            }
        }
        let id = lots.free.pop_first().unwrap_or_else(|| {
            lots.slots.push(None);
            (lots.slots.len() - 1) as u32
        });
        if zone == CityZone::Park {
            lots.parks.insert(id, road);
        } else {
            let block = pos.map(|x| x.div_euclid(8) * 8);
            lots.blocks.entry(block).or_default().push(id);
        }
        lots.slots[id as usize] =
            Some(CityLot { id, pos, road, facing, zone, level, changed: None, disconnected: None });
        lots.counts[zone as usize][level as usize] += 1;
        for cell in footprint {
            lots.by_cell.insert(cell, id);
        }
        lots.version += 1;
        Some(id)
    }

    /// Return the former building. A cleared zone stays empty for one
    /// game day. A park leaves the land free and removes its own coverage.
    pub fn bulldoze_lot(&mut self, cell: Cell, now: u64) -> Option<CityLot> {
        if !self.lots_ready() {
            return None;
        }
        let lots = &mut self.city_lots;
        let old = *lots.at(cell)?;
        if old.level == 0 {
            return None;
        }
        if old.zone == CityZone::Park {
            if !lots.coverage.park(old.road, false, &mut self.work.coverage_cells) {
                self.cut_lots(&CITY_COVERAGE_CELLS);
                return None;
            }
            lots.parks.remove(&old.id);
            for c in cells(old.pos).unwrap() {
                lots.by_cell.remove(&c);
            }
            lots.slots[old.id as usize] = None;
            lots.free.insert(old.id);
        } else {
            lots.slots[old.id as usize] = Some(CityLot { level: 0, changed: Some(now), disconnected: None, ..old });
            lots.counts[old.zone as usize][0] += 1;
        }
        lots.counts[old.zone as usize][old.level as usize] -= 1;
        lots.version += 1;
        self.lot_event(old.id, 0, "emptied");
        Some(old)
    }

    /// One turn per step. The game supplies its clock, the length of a day
    /// and the rule for growing a connected lot; the returned changes let
    /// the game set capacities without searching through unchanged buildings.
    pub fn grow_lots(
        &mut self,
        entry: Cell,
        now: u64,
        day: u64,
        mut wants: impl FnMut(&CityLot, u32, &Population) -> bool,
    ) -> Vec<CityLot> {
        let mut changes = Vec::new();
        if self.work.lots_visited || self.city_lots.is_empty() || !self.lots_ready() {
            return changes;
        }
        self.work.lots_visited = true;
        let lots = &mut self.city_lots;
        let component = lots.coverage.component(entry);
        let n = lots.slots.len();
        for _ in 0..n.min(LOT_VISITS_PER_STEP.get()) {
            let slot = lots.cursor;
            lots.cursor = (slot + 1) % n;
            let Some(lot) = &mut lots.slots[slot] else { continue };
            if lot.zone == CityZone::Park {
                continue;
            }
            let previous = lot.level;
            if component == 0 || lots.coverage.component(lot.road) != component {
                if previous == 0 {
                    continue;
                }
                let since = *lot.disconnected.get_or_insert(now);
                if now.saturating_sub(since) < day {
                    continue;
                }
                lot.level = 0;
                lot.disconnected = None;
            } else {
                lot.disconnected = None;
                if lot.level == 3
                    || lot.changed.is_some_and(|t| now.saturating_sub(t) < day)
                    || !wants(lot, lots.coverage.value(lot.road), &self.population)
                {
                    continue;
                }
                lot.level += 1;
            }
            lot.changed = Some(now);
            lots.counts[lot.zone as usize][previous as usize] -= 1;
            lots.counts[lot.zone as usize][lot.level as usize] += 1;
            lots.version += 1;
            changes.push(*lot);
        }
        for lot in &changes {
            let signal = match lot.level {
                0 => "emptied",
                1 => "grew",
                _ => "rose",
            };
            self.lot_event(lot.id, lot.level, signal);
        }
        changes
    }

    fn lot_event(&mut self, id: u32, level: u8, signal: &str) {
        self.log_with(EventKind::Custom, None, None, |_| {
            (
                format!("lot #{id} {signal} (level {level})"),
                Json::object().with("signal", signal).with("lot", id).with("level", u32::from(level)),
            )
        });
    }
}

impl Step<'_> {
    pub fn city_lots(&self) -> &CityLots {
        self.world.city_lots()
    }
    pub fn land_value(&self, cell: Cell) -> u32 {
        self.world.land_value(cell)
    }
    pub fn paint_lot(&mut self, pos: Cell, zone: CityZone) -> Option<u32> {
        self.world.paint_lot(pos, zone)
    }
    pub fn bulldoze_lot(&mut self, cell: Cell, now: u64) -> Option<CityLot> {
        self.world.bulldoze_lot(cell, now)
    }
    pub fn grow_lots(
        &mut self,
        entry: Cell,
        now: u64,
        day: u64,
        wants: impl FnMut(&CityLot, u32, &Population) -> bool,
    ) -> Vec<CityLot> {
        self.world.grow_lots(entry, now, day, wants)
    }
}

#[cfg(test)]
mod tests;
