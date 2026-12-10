//! Placement: whether a prefab fits on the ground, and `spawn`.
//!
//! A copy is checked in this order, and the first problem is the reason it
//! is refused (ADR 0031): its cost (`funds`, in `spawn`), then each covered
//! cell in turn (`edge`, `terrain`, `occupied`), then each `touching` rule
//! of its prefab's `place` on the cells beside it (`touching`).

use rwgpuengine_core::json::Json;
use rwgpuengine_core::limits::ENTITIES;
use rwgpuengine_data::{EntityDef, GroundDef, PropValue, footprint_cells, quarter_turns, turned_footprint};

use super::counting::Stale;
use super::entity::make_entity;
use super::signals::Pending;
use super::wiring::{Cost, Turn};
use super::{Entity, EntityId, World, fmt_cell, scan};
use crate::dump::prop_json;
use crate::events::EventKind;

/// Why a spawn could not be placed.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    /// `edge`, `terrain`, `occupied`, `touching` or `funds`.
    pub reason: &'static str,
    /// The first cell of the footprint that failed.
    pub cell: [i32; 2],
    /// The entity covering that cell (for `occupied`).
    pub by: Option<EntityId>,
    /// The terrain there (for `terrain`).
    pub terrain: Option<String>,
    /// "cell (4, 4) is water (build = false)".
    pub why: String,
    /// For `touching`: the rule of the prefab's `place` that failed, from 0.
    pub rule: Option<usize>,
}

/// Terrains by their place in the ground's list, one bit each.
type Terrains = [u64; 4];

fn has(set: &Terrains, i: u8) -> bool {
    set[i as usize / 64] & (1 << (i % 64)) != 0
}

/// A template's `place` rules, resolved against the world's ground once.
#[derive(Clone, Debug, Default)]
pub(super) struct Placing {
    /// What every rule's `on` allows, if a rule has one, and its names.
    on: Option<Terrains>,
    on_names: String,
    /// Each rule with `touching`: the terrains it names, and its place in `place`.
    touching: Vec<(Terrains, usize)>,
}

impl Placing {
    pub(super) fn of(def: &EntityDef, ground: Option<&GroundDef>) -> Placing {
        let set = |names: &[String]| {
            let mut s = [0; 4];
            for (i, t) in ground.map_or(&[][..], |g| &g.terrains).iter().enumerate().take(256) {
                if names.contains(&t.name) {
                    s[i / 64] |= 1 << (i % 64);
                }
            }
            s
        };
        let mut p = Placing::default();
        for (k, rule) in def.place_rules().iter().enumerate() {
            if !rule.on.is_empty() {
                let s = set(&rule.on);
                let both = p.on.map_or(s, |o| [o[0] & s[0], o[1] & s[1], o[2] & s[2], o[3] & s[3]]);
                p.on = Some(both);
                if !p.on_names.is_empty() {
                    p.on_names.push_str(" and on ");
                }
                p.on_names.push_str(&rule.on.join(" or "));
            }
            if !rule.touching.is_empty() {
                p.touching.push((set(&rule.touching), k));
            }
        }
        p
    }
}

impl World {
    /// The spawn template for `prefab`, if a `spawn` action uses it.
    pub fn template(&self, prefab: &str) -> Option<&EntityDef> {
        self.templates.iter().find(|t| t.prefab.as_deref() == Some(prefab))
    }

    pub(super) fn terrain_name(&self, cell: [i32; 2]) -> Option<String> {
        let g = self.ground.as_ref().filter(|g| g.has_map)?;
        g.terrain_at(cell).map(|t| t.name.clone())
    }

    /// The first enabled copy, in id order, of one of `prefabs` that takes
    /// up `cell`: what a `touching` rule asks of the cells beside a copy.
    pub fn copy_on(&self, cell: [i32; 2], prefabs: &[String]) -> Option<EntityId> {
        self.numbered_copy_on(cell, &self.prefab_numbers(prefabs), prefabs)
    }

    /// The index's numbers of the prefabs it has seen a copy of.
    fn prefab_numbers(&self, prefabs: &[String]) -> Vec<u32> {
        prefabs.iter().filter_map(|p| self.index.prefab(p)).collect()
    }

    /// [`World::copy_on`], the prefabs' numbers asked for once.
    fn numbered_copy_on(&self, cell: [i32; 2], numbers: &[u32], prefabs: &[String]) -> Option<EntityId> {
        let found = self.index.copy_on(cell, numbers);
        if self.checking() {
            let scanned = scan::copy_on(&self.entities, cell, prefabs);
            assert_eq!(found, scanned, "the index and the scan disagree on the copy of {prefabs:?} on {cell:?}");
        }
        found
    }

    /// The first entity, in id order, that takes up `cell` for placement.
    pub(super) fn taking(&self, cell: [i32; 2]) -> Option<EntityId> {
        let found = self.index.taking(cell);
        if self.checking() {
            let scanned = scan::taking(&self.entities, cell);
            assert_eq!(found, scanned, "the index and the scan disagree on what takes up {cell:?}");
        }
        found
    }

    /// Can `prefab` be placed with its back corner on `at` right now, turned
    /// as the prefab is? Returns the cells it would cover, or why not. Every
    /// covered cell must be inside the ground, on a terrain it may stand on
    /// (one with `build = true`, or one its `place` lists `on`), and not
    /// covered by an enabled entity; and each `touching` rule of its `place`
    /// must find what it names beside it.
    pub fn can_place(&self, prefab: &str, at: [i32; 2]) -> Result<Vec<[i32; 2]>, Refusal> {
        self.can_place_turned(prefab, at, self.template(prefab).map_or(0, |t| t.turn))
    }

    /// [`World::can_place`] for a copy turned `turn` quarter turns: its
    /// footprint lies the other way round after an odd number, and `at` is
    /// the covered cell with the lowest x and y whatever the turn.
    pub fn can_place_turned(&self, prefab: &str, at: [i32; 2], turn: u8) -> Result<Vec<[i32; 2]>, Refusal> {
        let found = self.templates.iter().position(|t| t.prefab.as_deref() == Some(prefab));
        let footprint = found.map_or([1, 1], |i| self.templates[i].footprint);
        let none = Placing::default();
        let place = found.and_then(|i| self.template_place.get(i)).unwrap_or(&none);
        let size = turned_footprint(footprint, turn);
        let cells = footprint_cells(at, size);
        let refuse = |reason, cell, by, terrain, why| Refusal { reason, cell, by, terrain, why, rule: None };
        if cells.is_empty() {
            let why = format!("from {} its cells would pass the last cell an entity can cover", fmt_cell(at));
            return Err(refuse("edge", at, None, None, why));
        }
        for &c in &cells {
            match &self.ground {
                Some(g) if !g.contains(c) => {
                    let why = format!("cell {} is outside the {}x{} ground", fmt_cell(c), g.size[0], g.size[1]);
                    return Err(refuse("edge", c, None, None, why));
                }
                ground => {
                    let t = ground.as_ref().and_then(|g| {
                        let i = g.terrain_index(c)?;
                        Some((i, g.terrains.get(i as usize)?))
                    });
                    let why = match (place.on, t) {
                        (Some(on), _) if !t.is_some_and(|(i, _)| has(&on, i)) => {
                            let here = t.map_or("bare", |(_, t)| t.name.as_str());
                            format!("cell {} is {here}, and '{prefab}' stands only on {}", fmt_cell(c), place.on_names)
                        }
                        (None, Some((_, t))) if !t.build => {
                            format!("cell {} is {}, where nothing can be built (build = false)", fmt_cell(c), t.name)
                        }
                        _ => String::new(),
                    };
                    if !why.is_empty() {
                        return Err(refuse("terrain", c, None, t.map(|(_, t)| t.name.clone()), why));
                    }
                }
            }
            if let Some(e) = self.taking(c).map(|by| &self.entities[by as usize]) {
                let why = format!("cell {} is taken by {}", fmt_cell(c), e.describe());
                return Err(refuse("occupied", c, Some(e.id), None, why));
            }
        }
        for &(terrains, k) in &place.touching {
            let names = &self.templates[found.expect("a template")].place_rules()[k].touching;
            let numbers = self.prefab_numbers(names);
            let beside = |c: [i32; 2]| {
                let terrain = self.ground.as_ref().and_then(|g| g.terrain_index(c));
                terrain.is_some_and(|i| has(&terrains, i)) || self.numbered_copy_on(c, &numbers, names).is_some()
            };
            if !beside_any(at, size, beside) {
                let why = format!("nothing beside it is {}", names.join(" or "));
                return Err(Refusal { rule: Some(k), ..refuse("touching", at, None, None, why) });
            }
        }
        Ok(cells)
    }

    /// How far a spawned copy of `prefab` is turned, in quarter turns: what
    /// the action says, or reads from a prop now (degrees: whole quarter
    /// turns count, and the number wraps), or as the prefab is.
    pub(crate) fn spawn_turn(&self, prefab: &str, turn: Option<&Turn>) -> u8 {
        match turn {
            Some(Turn::Fixed(q)) => *q,
            Some(Turn::Prop(holder, prop)) => match self.get(*holder).and_then(|e| e.props.get(prop)) {
                Some(PropValue::Int(degrees)) => quarter_turns(*degrees),
                _ => 0,
            },
            None => self.template(prefab).map_or(0, |t| t.turn),
        }
    }

    /// Place a new copy of `prefab` at `at`, turned `turn` quarter turns,
    /// and pay its `cost`, or log why not (funds are checked before the
    /// cell). The new entity emits `spawned` if a connection listens.
    /// Returns whether it was placed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn spawn(
        &mut self,
        prefab: &str,
        cost: Option<&Cost>,
        turn: u8,
        at: [i32; 2],
        emitter: Option<EntityId>,
        via: &str,
        held: &[&str],
    ) -> bool {
        let when = if held.is_empty() { String::new() } else { format!("; when {} held", held.join(", ")) };
        let found = self.templates.iter().position(|t| t.prefab.as_deref() == Some(prefab));
        let Some((template, shapes)) = found.map(|i| (self.templates[i].clone(), self.template_shapes[i])) else {
            let msg = format!("could not spawn '{prefab}' at {} ({via}): no such prefab", fmt_cell(at));
            let data = Json::object().with("code", "E0201").with("prefab", prefab);
            self.write(EventKind::Error, None, emitter, msg, data);
            return false;
        };
        if self.entities.len() >= self.max_entities {
            let msg = format!(
                "'{prefab}' was not spawned at {} ({via}): the world holds {} entities, the most it may; dropping \
                 the rest of this frame's signals. Usually a spawn that runs every frame or a chain of spawns (E0304)",
                fmt_cell(at),
                self.entities.len()
            );
            let data = Json::object().with("code", "E0304").with("prefab", prefab).with("at", at);
            self.cut_step(&ENTITIES, None, emitter, msg, data);
            return false;
        }
        let placed = match self.can_afford(cost, at) {
            Err(r) => Err(r),
            Ok(()) => self.can_place_turned(prefab, at, turn),
        };
        match placed {
            Err(r) => {
                let msg = format!("'{prefab}' could not be placed at {} ({via}): {}{when}", fmt_cell(at), r.why);
                let mut data = Json::object()
                    .with("cause", "spawn")
                    .with("prefab", prefab)
                    .with("at", at)
                    .with("reason", r.reason)
                    .with("cell", r.cell);
                if let Some(t) = &r.terrain {
                    data.set("terrain", t.as_str());
                }
                if let (Some(k), "funds") = (cost, r.reason) {
                    data.set("cost", self.cost_json(k));
                }
                // The source of the signal says so, if anything listens.
                let listened = self.is_listened(emitter, "refused");
                let mut msg = msg;
                if listened {
                    msg.push_str(&format!("; {} emits 'refused'", self.source_name(emitter)));
                    data.set("signal", "refused");
                }
                self.write(EventKind::Blocked, None, r.by, msg, data);
                if listened {
                    let rule = found.zip(r.rule).map(|(t, k)| (t as u32, k as u32));
                    self.pending.push_back(Pending {
                        emitter,
                        signal: "refused".into(),
                        cell: at,
                        reason: Some(r.reason),
                        rule,
                    });
                }
                false
            }
            Ok(cells) => {
                let id = self.entities.len() as EntityId;
                let mut def = template;
                def.pos = [at[0] as f32, at[1] as f32, def.pos[2]];
                def.turn = turn;
                self.entities.0.push(make_entity(id, &def, shapes, self.cell));
                self.register_driver(id);
                self.index.enter(&self.entities[id as usize]);
                let who = self.describe(id);
                let cells_json: Vec<Json> = cells.iter().map(|c| Json::from(*c)).collect();
                let mut data = Json::object().with("prefab", prefab).with("cell", at).with("cells", cells_json);
                let mut paid = String::new();
                let mut payer_changed = None;
                if let Some(k) = cost
                    && let Some((before, after)) = self.pay(k)
                {
                    let owner = self.get(k.entity).map_or_else(|| format!("#{}", k.entity), Entity::label);
                    paid = format!(
                        "; paid {} from '{owner}'.{} ({} -> {})",
                        k.amount.display(),
                        k.prop,
                        before.literal(),
                        after.literal()
                    );
                    data.set(
                        "paid",
                        self.cost_json(k).with("before", prop_json(&before)).with("after", prop_json(&after)),
                    );
                    payer_changed = Some(k.entity);
                }
                // A copy that is turned says so; one that is not reads as it always did.
                let turned = if turn == 0 { String::new() } else { format!(", turned {}", turn as u32 * 90) };
                if turn != 0 {
                    data.set("turn", turn as u32 * 90);
                }
                let msg = format!("{who} was spawned at {}{turned} ({via}){paid}{when}", fmt_cell(at));
                self.write(EventKind::Spawned, Some(id), emitter, msg, data);
                if !self.entities[id as usize].counts.is_empty() {
                    self.add_counter(id);
                }
                if self.is_listened(Some(id), "spawned") {
                    self.emit(id, "spawned");
                }
                // Paying changed the payer's prop.
                if let Some(p) = payer_changed
                    && self.is_listened(Some(p), "changed")
                {
                    self.emit(p, "changed");
                }
                let why = format!("{who} was spawned");
                self.refresh_counts(&why, Stale::Prefab(Some(prefab), Some(id)));
                true
            }
        }
    }
}

/// Does `f` hold for a cell next to a footprint of `size` with its back
/// corner on `at`: up, down, left or right of it, outside it? A cell past
/// the largest or the smallest integer is not looked at.
fn beside_any(at: [i32; 2], size: [i32; 2], mut f: impl FnMut([i32; 2]) -> bool) -> bool {
    let [x, y] = at;
    let [w, h] = [size[0].max(1), size[1].max(1)];
    for i in 0..w {
        for row in [y.checked_sub(1), y.checked_add(h)] {
            if let (Some(cx), Some(cy)) = (x.checked_add(i), row)
                && f([cx, cy])
            {
                return true;
            }
        }
    }
    for j in 0..h {
        for column in [x.checked_sub(1), x.checked_add(w)] {
            if let (Some(cx), Some(cy)) = (column, y.checked_add(j))
                && f([cx, cy])
            {
                return true;
            }
        }
    }
    false
}
