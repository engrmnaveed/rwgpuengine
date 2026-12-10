//! What game code changes, through [`Step`](crate::code::Step) (ADR 0034):
//! each change as the rules make it, so the index follows, counts stay
//! true, limits hold and the event log says what happened.

use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits::ENTITIES;
use rwgpuengine_data::PropValue;

use super::counting::Stale;
use super::entity::make_entity;
use super::placement::Refusal;
use super::{EntityId, World, fmt_cell, scan};
use crate::dump::prop_json;
use crate::events::EventKind;

impl World {
    /// The enabled copies of `prefab`, in id order (the index's answer).
    pub fn enabled_copies(&self, prefab: &str) -> Vec<EntityId> {
        let found = self.index.enabled_copies(prefab);
        if self.checking() {
            let scanned = scan::ids_with(&self.entities, |e| e.enabled && e.prefab.as_deref() == Some(prefab));
            assert_eq!(found, scanned, "the index and the scan disagree on the enabled copies of '{prefab}'");
        }
        found
    }

    /// Every copy of `prefab`, enabled or not, in id order (the index's answer).
    pub fn all_copies(&self, prefab: &str) -> Vec<EntityId> {
        let found = self.index.all_copies(prefab).to_vec();
        if self.checking() {
            let scanned = scan::ids_with(&self.entities, |e| e.prefab.as_deref() == Some(prefab));
            assert_eq!(found, scanned, "the index and the scan disagree on the copies of '{prefab}'");
        }
        found
    }

    /// The first entity, in id order, that takes up `cell` for placement.
    pub fn taken_by(&self, cell: [i32; 2]) -> Option<EntityId> {
        self.taking(cell)
    }

    /// Game code stands `id` on `cell`.
    pub(crate) fn put_by_code(&mut self, id: EntityId, cell: [i32; 2], system: &str) {
        let Some(e) = self.get(id) else { return };
        let from = e.cell();
        if from == cell {
            return;
        }
        self.put(id, cell);
        if self.wants(EventKind::Moved, Some(id), None) {
            let msg = format!("{} moved from {} to {} ({system})", self.describe(id), fmt_cell(from), fmt_cell(cell));
            let data = Json::object().with("cause", "code").with("system", system).with("from", from).with("to", cell);
            self.write(EventKind::Moved, Some(id), None, msg, data);
        }
    }

    /// Drive body `id` (ADR 0038): `throttle` and `steering`, each -1 to 1,
    /// kept until changed ([`crate::code::Step::drive`] says what they do).
    /// False for anything but a body with `drive`.
    pub fn drive(&mut self, id: EntityId, throttle: f64, steering: f64) -> bool {
        self.wish_by_code(id, [throttle, steering], true)
    }

    /// Walk body `id` (one without `drive`): the velocity to reach, metres a
    /// second, kept until changed. False for anything else.
    pub fn walk(&mut self, id: EntityId, velocity: [f64; 2]) -> bool {
        self.wish_by_code(id, velocity, false)
    }

    /// Set body `id`'s instantaneous velocity in metres a second (e.g. to stop
    /// a crashed car or cap a car to walking pace while nudging a pedestrian).
    /// Non-finite values become 0. Returns false if `id` is not a body.
    pub fn set_velocity(&mut self, id: EntityId, velocity: [f64; 2]) -> bool {
        let Some(b) = self.entities.0.get_mut(id as usize).and_then(|e| e.body.as_mut()) else { return false };
        let v = velocity.map(|v| if v.is_finite() { v } else { 0.0 });
        b.velocity = v;
        b.moved_velocity = v;
        true
    }

    /// Game code sets what body `id`'s driver wants (ADR 0038): with `drive`,
    /// `[throttle, steering]`, each held to -1 to 1; without, the velocity to
    /// reach in metres a second. Not a number counts as 0. False for a thing
    /// that is not a body, or for a car given a velocity (or the other way).
    pub(crate) fn wish_by_code(&mut self, id: EntityId, wish: [f64; 2], driving: bool) -> bool {
        let Some(b) = self.entities.0.get_mut(id as usize).and_then(|e| e.body.as_mut()) else { return false };
        if b.drive.is_some() != driving {
            return false;
        }
        let clean = |v: f64| if v.is_finite() { v } else { 0.0 };
        b.wish = if driving { wish.map(|v| clean(v).clamp(-1.0, 1.0)) } else { wish.map(clean) };
        true
    }

    /// Game code stands free thing `id` at `point` (metres; its height stays).
    pub(crate) fn put_free_by_code(&mut self, id: EntityId, point: [f64; 2], system: &str) {
        let Some(f) = self.get(id).and_then(|e| e.free) else { return };
        let to = [point[0], point[1], f.at[2]];
        if f.at == to {
            return;
        }
        if !self.put_free(id, to) {
            let msg = format!(
                "{system} could not put {} at ({}, {}): more than 2^30 cells out, or not a number",
                self.describe(id),
                point[0],
                point[1]
            );
            let data = Json::object().with("code", "E0105").with("system", system).with("to", point);
            self.write(EventKind::Error, Some(id), None, msg, data);
            return;
        }
        if self.wants(EventKind::Moved, Some(id), None) {
            let msg = format!(
                "{} moved from ({}, {}) to ({}, {}) ({system})",
                self.describe(id),
                f.at[0],
                f.at[1],
                point[0],
                point[1]
            );
            let data = Json::object()
                .with("cause", "code")
                .with("system", system)
                .with("from", [f.at[0], f.at[1]])
                .with("to", point);
            self.write(EventKind::Moved, Some(id), None, msg, data);
        }
    }

    /// Game code sets a prop. Returns false, with an `error` event, for a
    /// value of another type than the prop has.
    pub(crate) fn set_by_code(&mut self, id: EntityId, prop: &str, value: PropValue, system: &str) -> bool {
        let Some(e) = self.entities.0.get_mut(id as usize) else { return false };
        let changed = match e.props.get_mut(prop) {
            Some(current) if !current.accepts(&value) => {
                let before = current.clone();
                let msg = format!(
                    "{system} could not set {}.{prop} = {}: the prop is {} ({}), and keeps its type (E0207)",
                    self.describe(id),
                    value.literal(),
                    before.literal(),
                    before.type_name()
                );
                let data = Json::object()
                    .with("code", "E0207")
                    .with("system", system)
                    .with("prop", prop)
                    .with("value", prop_json(&value));
                self.write(EventKind::Error, Some(id), None, msg, data);
                return false;
            }
            Some(current) => {
                let after = current.coerce(&value);
                let changed = *current != after;
                *current = after;
                changed
            }
            None => {
                e.props.insert(prop.to_string(), value);
                true
            }
        };
        if changed && self.is_listened(Some(id), "changed") {
            self.emit(id, "changed");
        }
        true
    }

    /// Game code switches `id` on or off.
    pub(crate) fn enable_by_code(&mut self, id: EntityId, on: bool, system: &str) {
        let Some(e) = self.entities.0.get_mut(id as usize) else { return };
        let before = e.enabled;
        e.enabled = on;
        self.resync(id);
        let state = |b: bool| if b { "enabled" } else { "disabled" };
        let action = if on { "enable" } else { "disable" };
        let change = if before == on {
            format!("{action}: stays {}", state(on))
        } else {
            format!("{action}: {} -> {}", state(before), state(on))
        };
        let msg = format!("{} {change} ({system})", self.describe(id));
        let data = Json::object()
            .with("action", action)
            .with("system", system)
            .with("before", before)
            .with("after", on)
            .with("changed", before != on);
        self.write(EventKind::Action, Some(id), None, msg, data);
        if before != on {
            let why = format!("{} was {}", self.describe(id), state(on));
            let prefab = self.get(id).and_then(|e| e.prefab.clone());
            self.refresh_counts(&why, Stale::Prefab(prefab.as_deref(), None));
        }
    }

    /// Game code spawns a copy of `prefab` at `at`.
    pub(crate) fn spawn_by_code(
        &mut self,
        prefab: &str,
        at: [i32; 2],
        turn: u8,
        system: &str,
    ) -> Result<EntityId, Refusal> {
        let refusal =
            |reason: &'static str, why: String| Refusal { reason, cell: at, by: None, terrain: None, why, rule: None };
        if self.template(prefab).is_none() {
            let msg = format!(
                "{system} could not spawn '{prefab}' at {}: the scene has no such prefab to spawn (name it in the \
                 game's `spawns`) (E0201)",
                fmt_cell(at)
            );
            let data = Json::object().with("code", "E0201").with("system", system).with("prefab", prefab);
            self.write(EventKind::Error, None, None, msg.clone(), data);
            return Err(refusal("prefab", msg));
        }
        if self.entities.len() >= self.max_entities {
            let msg = format!(
                "'{prefab}' was not spawned at {} ({system}): the world holds {} entities, the most it may (E0304)",
                fmt_cell(at),
                self.entities.len()
            );
            let data = Json::object().with("code", "E0304").with("prefab", prefab).with("at", at);
            self.cut_step(&ENTITIES, None, None, msg.clone(), data);
            return Err(refusal("entities", msg));
        }
        if let Err(r) = self.can_place_turned(prefab, at, turn) {
            let msg = format!("'{prefab}' could not be placed at {} ({system}): {}", fmt_cell(at), r.why);
            let mut data = Json::object()
                .with("cause", "spawn")
                .with("system", system)
                .with("prefab", prefab)
                .with("at", at)
                .with("reason", r.reason)
                .with("cell", r.cell);
            if let Some(t) = &r.terrain {
                data.set("terrain", t.as_str());
            }
            self.write(EventKind::Blocked, None, r.by, msg, data);
            return Err(r);
        }
        let via = format!("game code: {system}");
        let placed = self.spawn(prefab, None, turn, at, None, &via, &[]);
        debug_assert!(placed, "a copy that fits is placed");
        Ok(self.entities.len() as EntityId - 1)
    }

    /// Game code adds a copy of `prefab` on `at` with no placement rule
    /// checked: a walker or a cart on a road cell.
    pub(crate) fn spawn_unchecked_by_code(
        &mut self,
        prefab: &str,
        at: [i32; 2],
        system: &str,
    ) -> Result<EntityId, Refusal> {
        let refusal =
            |reason: &'static str, why: String| Refusal { reason, cell: at, by: None, terrain: None, why, rule: None };
        let Some(i) = self.templates.iter().position(|t| t.prefab.as_deref() == Some(prefab)) else {
            let msg = format!(
                "{system} could not add '{prefab}' at {}: the scene has no such prefab to spawn (name it in the \
                 game's `spawns`) (E0201)",
                fmt_cell(at)
            );
            let data = Json::object().with("code", "E0201").with("system", system).with("prefab", prefab);
            self.write(EventKind::Error, None, None, msg.clone(), data);
            return Err(refusal("prefab", msg));
        };
        if self.entities.len() >= self.max_entities {
            let msg = format!(
                "'{prefab}' was not added at {} ({system}): the world holds {} entities, the most it may (E0304)",
                fmt_cell(at),
                self.entities.len()
            );
            let data = Json::object().with("code", "E0304").with("prefab", prefab).with("at", at);
            self.cut_step(&ENTITIES, None, None, msg.clone(), data);
            return Err(refusal("entities", msg));
        }
        let id = self.entities.len() as EntityId;
        let mut def = self.templates[i].clone();
        def.pos = [at[0] as f32, at[1] as f32, def.pos[2]];
        self.entities.0.push(make_entity(id, &def, self.template_shapes[i], self.cell));
        self.register_driver(id);
        self.index.enter(&self.entities[id as usize]);
        let msg = format!("{} was added at {} (game code: {system})", self.describe(id), fmt_cell(at));
        let data = Json::object().with("prefab", prefab).with("cell", at).with("system", system);
        self.write(EventKind::Spawned, Some(id), None, msg, data);
        if !self.entities[id as usize].counts.is_empty() {
            self.add_counter(id);
        }
        if self.is_listened(Some(id), "spawned") {
            self.emit(id, "spawned");
        }
        let why = format!("{} was added", self.describe(id));
        self.refresh_counts(&why, Stale::Prefab(Some(prefab), Some(id)));
        Ok(id)
    }

    /// Game code turns `id` to `turn` quarter turns. A footprint of w x h
    /// lies h x w after an odd number of quarter turns more, from the same
    /// back corner.
    pub(crate) fn turn_by_code(&mut self, id: EntityId, turn: u8) {
        let Some(e) = self.entities.0.get_mut(id as usize) else { return };
        let turn = turn % 4;
        if (e.turn + turn) % 2 == 1 {
            e.footprint = [e.footprint[1], e.footprint[0]];
        }
        e.turn = turn;
        self.resync(id);
    }

    /// Game code emits a signal from `id`. Nothing more is dispatched in a
    /// step that reached a limit.
    pub(crate) fn emit_by_code(&mut self, id: EntityId, signal: &str) {
        if !self.work.cut && self.get(id).is_some() {
            self.emit(id, signal);
        }
    }
}
