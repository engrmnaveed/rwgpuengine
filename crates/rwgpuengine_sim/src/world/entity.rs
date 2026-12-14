//! Entities and their built-in components.
//!
//! Entities are "fat": one struct with optional built-in components plus a
//! free-form `props` map (ADR 0006). That keeps the world easy to query and
//! to dump as JSON: what `rwgpu inspect` prints is this struct.

use std::collections::BTreeMap;

use rwgpuengine_data::{
    BlockDef, BodyDef, DriveDef, EntityDef, LabelDef, LabelPart, PatrolDef, PropValue, SpriteDef, TileDef, TriggerDef,
    WanderDef, footprint_cells, parse_label, round_cell,
};

use super::{EntityId, World};

#[derive(Clone, Debug, PartialEq)]
pub struct Mover {
    pub step_frames: u32,
    /// Frames until the next move is allowed.
    pub cooldown: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Patrol {
    pub def: PatrolDef,
    /// Index into `def.path` of the cell being walked to.
    pub target: usize,
    /// +1 or -1 (pingpong direction).
    pub dir: i32,
    pub timer: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wander {
    pub def: WanderDef,
    pub timer: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    pub def: TriggerDef,
    /// Actors on the trigger's cell after the last step.
    pub occupants: Vec<EntityId>,
}

/// Where a free thing stands, off the grid (ADR 0035). Numbers are `f64`,
/// changed by exact operations only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Free {
    /// Its point, in metres: cell [x, y] is the square of `[scene] cell`
    /// metres whose middle is at [x, y] times that.
    pub at: [f64; 3],
    /// Degrees from +x toward +y, any angle.
    pub heading: f64,
    /// Its body: a circle of this radius in metres about `at`.
    pub radius: f64,
}

/// A free thing that the physics moves (ADR 0038): what it is, and how it
/// is moving. `f64`, changed by exact operations only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub def: BodyDef,
    /// It drives like a car: how it answers its throttle and steering.
    pub drive: Option<DriveDef>,
    /// Metres a second, on the ground plane (the physics solver's momentum).
    pub velocity: [f64; 2],
    /// Actual resolved movement velocity `(at_after - at_before) / dt` from the
    /// last physics step (or set by `set_velocity`): `0` when blocked against a
    /// wall. Returned by [`Step::velocity`] and [`Body::speed`].
    pub moved_velocity: [f64; 2],
    /// What its driver wants, until game code says otherwise. With `drive`:
    /// `[throttle, steering]`, each -1 to 1. Without: the velocity to reach.
    pub wish: [f64; 2],
    /// Accumulated horizontal distance walked in metres (drives skinned limb
    /// swing for walkers; derived render-only accumulator, not hashed).
    pub stride: f64,
}

impl Body {
    /// Actual ground speed in metres a second from the last step (`0` when pushing a wall).
    pub fn speed(&self) -> f64 {
        (self.moved_velocity[0] * self.moved_velocity[0] + self.moved_velocity[1] * self.moved_velocity[1]).sqrt()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub id: EntityId,
    pub name: Option<String>,
    pub prefab: Option<String>,
    pub enabled: bool,
    pub pos: [f32; 3],
    /// Cells covered along +x and +y from `pos` ([1, 1] for most entities),
    /// as it stands: the footprint its file gives, the other way round after
    /// an odd number of quarter turns.
    pub footprint: [i32; 2],
    /// Quarter turns about the vertical, from +x toward +y (0 to 3): how far
    /// its shapes are turned about the middle of the cells it covers.
    pub turn: u8,
    pub solid: bool,
    /// Movers push it one cell; triggers count it; it blocks everything else.
    pub pushable: bool,
    pub tile: Option<TileDef>,
    pub block: Option<BlockDef>,
    pub sprite: Option<SpriteDef>,
    pub mover: Option<Mover>,
    pub patrol: Option<Patrol>,
    pub wander: Option<Wander>,
    pub trigger: Option<Trigger>,
    pub label: Option<LabelDef>,
    /// Drawn on the screen at this pixel (top-left) instead of in the world.
    pub screen_pos: Option<[f32; 2]>,
    pub props: BTreeMap<String, PropValue>,
    /// `counts`: (prop, prefab), kept equal to the enabled copies.
    pub counts: Vec<(String, String)>,
    /// Warning codes intended for this entity (not reported).
    pub allow: Vec<String>,
    /// Its `[[shape]]` list, as a place in [`World::shapes`]: the entities
    /// made from one prefab are drawn from one list.
    pub shapes: Option<u32>,
    /// It stands free (`at`), not on cells. Then `pos` is its point in the
    /// renderer's units (a cell is one), kept by the world from `at`.
    pub free: Option<Free>,
    /// The physics moves it (a free thing with `body`, ADR 0038). Boxed: most
    /// entities have none, and each carries one pointer for it, not a body.
    pub body: Option<Box<Body>>,
    /// City road properties from its prefab (ADR 0046).
    #[cfg(feature = "city")]
    pub road: Option<rwgpuengine_data::RoadPrefabDef>,
}

impl Entity {
    /// The label's text as shown: placeholders replaced by prop values.
    pub fn label_text(&self) -> Option<String> {
        let label = self.label.as_ref()?;
        let Ok(parts) = parse_label(&label.text) else {
            return Some(label.text.clone());
        };
        let mut out = String::new();
        for p in parts {
            match p {
                LabelPart::Text(t) => out.push_str(&t),
                LabelPart::Prop(name) => match self.props.get(&name) {
                    Some(v) => out.push_str(&v.display()),
                    None => out.push_str(&format!("{{{name}}}")),
                },
            }
        }
        Some(out)
    }

    pub fn cell(&self) -> [i32; 2] {
        [round_cell(self.pos[0]), round_cell(self.pos[1])]
    }

    /// Every cell the entity covers (its footprint), x first then y.
    pub fn cells(&self) -> Vec<[i32; 2]> {
        footprint_cells(self.cell(), self.footprint)
    }

    /// Does the entity cover `c`? A footprint whose far edge would pass the
    /// largest integer covers nothing, in every build (as the cell index has
    /// it); the loader refuses such an entity.
    pub fn covers(&self, c: [i32; 2]) -> bool {
        let [x, y] = self.cell();
        c[0] >= x && c[1] >= y && c[0] < x.wrapping_add(self.footprint[0]) && c[1] < y.wrapping_add(self.footprint[1])
    }

    /// Is the entity in the world (not a screen/HUD entity)?
    pub fn in_world(&self) -> bool {
        self.screen_pos.is_none()
    }

    /// Does it take up its cells for placement? Enabled world entities that
    /// are drawn there (tile, block, shapes, sprite, label), solid, pushable,
    /// actors or triggers. A data-only entity (just props) takes up nothing.
    pub fn takes_space(&self) -> bool {
        self.enabled
            && self.in_world()
            && self.free.is_none()
            && (self.tile.is_some()
                || self.block.is_some()
                || self.shapes.is_some()
                || self.sprite.is_some()
                || self.label.is_some()
                || self.trigger.is_some()
                || self.solid
                || self.pushable
                || self.is_actor())
    }

    pub fn is_actor(&self) -> bool {
        self.mover.is_some() || self.patrol.is_some() || self.wander.is_some()
    }

    /// What triggers count: actors and pushables.
    pub fn holds_plates(&self) -> bool {
        self.is_actor() || self.pushable
    }

    /// `player`, `#12 (house)` for an unnamed prefab copy, or `#12`.
    pub fn label(&self) -> String {
        match (&self.name, &self.prefab) {
            (Some(n), _) => n.clone(),
            (None, Some(p)) => format!("#{} ({p})", self.id),
            (None, None) => format!("#{}", self.id),
        }
    }

    /// Is this warning code allowed (silenced) for this entity?
    pub fn allows(&self, code: &str) -> bool {
        self.allow.iter().any(|a| a.eq_ignore_ascii_case(code))
    }

    /// `'player' (#3)` for messages.
    pub fn describe(&self) -> String {
        match &self.name {
            Some(n) => format!("'{n}' (#{})", self.id),
            None => match &self.prefab {
                Some(p) => format!("#{} ({p})", self.id),
                None => format!("#{}", self.id),
            },
        }
    }
}

/// Every entity, in id order: `entities[id]` is entity `id`. It reads like a
/// slice (`len`, `iter`, `entities[i]`, `for e in &world.entities`).
///
/// It cannot be changed from outside the world, because the world keeps an
/// index of where its entities are (ADR 0026): change an entity through
/// [`World::get_mut`], and the index follows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entities(pub(super) Vec<Entity>);

impl std::ops::Deref for Entities {
    type Target = [Entity];

    fn deref(&self) -> &[Entity] {
        &self.0
    }
}

impl<'a> IntoIterator for &'a Entities {
    type Item = &'a Entity;
    type IntoIter = std::slice::Iter<'a, Entity>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// An entity being changed by something other than the rules: Rust game
/// code, a test ([`World::get_mut`]). Use it like `&mut Entity`. When it is
/// let go, the world brings its index up to date with whatever changed:
/// where the entity is, whether it is enabled, what it is.
pub struct EntityMut<'a> {
    pub(super) world: &'a mut World,
    pub(super) id: EntityId,
}

impl std::ops::Deref for EntityMut<'_> {
    type Target = Entity;

    fn deref(&self) -> &Entity {
        &self.world.entities.0[self.id as usize]
    }
}

impl std::ops::DerefMut for EntityMut<'_> {
    fn deref_mut(&mut self) -> &mut Entity {
        &mut self.world.entities.0[self.id as usize]
    }
}

impl Drop for EntityMut<'_> {
    fn drop(&mut self) {
        self.world.resync(self.id);
    }
}

impl std::fmt::Debug for EntityMut<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

/// A runtime entity from its definition. `shapes` is the place of its shape
/// list in the world's; `cell` the metres of a cell (for a free thing).
pub(super) fn make_entity(id: EntityId, def: &EntityDef, shapes: Option<u32>, cell: f64) -> Entity {
    let radius = def.radius.unwrap_or(rwgpuengine_data::DEFAULT_RADIUS);
    let free = def.at.map(|at| Free {
        at,
        heading: def.heading.unwrap_or(0.0),
        // A box reaches half its diagonal: the index and `near` take that.
        radius: def.body.map_or(radius, |b| b.reach(radius)),
    });
    let body = def.body.filter(|_| free.is_some()).map(|b| {
        Box::new(Body {
            def: b,
            drive: def.drive,
            velocity: [0.0, 0.0],
            moved_velocity: [0.0, 0.0],
            wish: [0.0, 0.0],
            stride: 0.0,
        })
    });
    if let (Some(f), Some(b)) = (&free, &body) {
        debug_assert!(
            b.def.size().is_none() || f.radius == b.def.reach(f.radius),
            "box body must enter the index with its half-diagonal reach ({}), not {}",
            b.def.reach(f.radius),
            f.radius,
        );
    }
    Entity {
        id,
        name: def.name.clone(),
        prefab: def.prefab.clone(),
        enabled: def.enabled,
        pos: free.map_or(def.pos, |f| render_point(f.at, cell)),
        footprint: def.covered(),
        turn: def.turn,
        solid: def.solid,
        pushable: def.pushable,
        tile: def.tile,
        block: def.block,
        sprite: def.sprite,
        mover: def.mover.map(|m| Mover { step_frames: m.step_frames, cooldown: 0 }),
        patrol: def.patrol.clone().map(|p| Patrol { def: p, target: 0, dir: 1, timer: 0 }),
        wander: def.wander.map(|w| Wander { def: w, timer: 0 }),
        trigger: def.trigger.clone().map(|t| Trigger { def: t, occupants: Vec::new() }),
        label: def.label.clone(),
        screen_pos: def.screen_pos,
        props: def.props.iter().cloned().collect(),
        counts: def.counts.clone(),
        allow: def.allow.clone(),
        shapes,
        free,
        body,
        #[cfg(feature = "city")]
        road: def.road,
    }
}

/// A point in metres in the renderer's units, where a cell is one.
pub(super) fn render_point(at: [f64; 3], cell: f64) -> [f32; 3] {
    at.map(|v| (v / cell) as f32)
}
