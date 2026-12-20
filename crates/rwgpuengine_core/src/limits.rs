//! The engine's limits, in one table (ADR 0027, ADR 0028).
//!
//! A game file must not be able to make one step take unbounded work or
//! the world grow without end. Each limit here bounds one way it could:
//! when a running game reaches a limit, the step stops there with a
//! diagnostic of the limit's code and an `error` event that says what was
//! cut off. The event log's own bounds are here too; reaching them is not an
//! error, and what they leave out is counted.
//!
//! Nor must a file make loading, or the first step, take unbounded work by
//! its sizes alone. The limits checked at `load` bound a project's sizes
//! (ADR 0028): a project over one is refused where it goes over, with E0209,
//! before the work it would cause. Each is far above what the example games
//! and the benchmarks' generated worlds need; a town of 500,000 actors is
//! allowed.
//!
//! `rwgpu explain limits`, the generated reference and the AGENTS.md of a new
//! project print this table.

use crate::codes::{self, CodeInfo};

/// When a limit is checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applies {
    /// While a scene is loaded and checked.
    Load,
    /// In every step of a running game.
    Step,
    /// What the event log writes and keeps.
    Events,
}

impl Applies {
    pub fn name(self) -> &'static str {
        match self {
            Applies::Load => "load",
            Applies::Step => "step",
            Applies::Events => "events",
        }
    }
}

/// One limit: what it bounds, its number, and what happens at it.
#[derive(Debug)]
pub struct Limit {
    /// Short name, as tables and messages say it ("actions per step").
    pub name: &'static str,
    pub value: u64,
    pub applies: Applies,
    /// The diagnostic when a game reaches it; `None` when reaching it is not
    /// an error.
    pub code: Option<&'static CodeInfo>,
    /// What it bounds and what happens at it, in one or two sentences. Only
    /// the `rwgpu` command prints it (the reference): empty in a wasm build.
    pub doc: &'static str,
}

/// Limits are the same when their names are: a name is given once.
impl PartialEq for Limit {
    fn eq(&self, other: &Limit) -> bool {
        self.name == other.name
    }
}

impl Limit {
    pub fn get(&self) -> usize {
        self.value as usize
    }
}

/// Signals dispatched in one step: a loop of connections is cut here.
pub const SIGNALS_PER_STEP: Limit = Limit {
    name: "signals per step",
    value: 1_000,
    applies: Applies::Step,
    code: Some(&codes::SIGNAL_LIMIT),
    doc: crate::cli_text(
        "Signals dispatched in one step. The rest of the step's signals are dropped: usually a loop of \
          connections.",
    ),
};

/// Actions run or skipped in one step.
pub const ACTIONS_PER_STEP: Limit = Limit {
    name: "actions per step",
    value: 10_000,
    applies: Applies::Step,
    code: Some(&codes::ACTION_LIMIT),
    doc: crate::cli_text(
        "`[[connect]]` actions run or skipped in one step. The step stops at the next one and drops the signals \
          still queued: one signal can reach many connections with many actions each.",
    ),
};

/// `counts` props changed in one step.
pub const COUNT_CHANGES_PER_STEP: Limit = Limit {
    name: "count changes per step",
    value: 10_000,
    applies: Applies::Step,
    code: Some(&codes::COUNT_LIMIT),
    doc: crate::cli_text(
        "`counts` props changed in one step. The step stops there and drops the signals still queued; the next \
          step brings the remaining counts up to date.",
    ),
};

/// Entities a world may hold: a spawn beyond it is not placed.
pub const ENTITIES: Limit = Limit {
    name: "entities in a world",
    value: 1_000_000,
    applies: Applies::Step,
    code: Some(&codes::ENTITY_LIMIT),
    doc: crate::cli_text(
        "Entities a world may hold, spawned ones included (no entity is ever removed). A spawn beyond it is not \
          placed; the step stops there and drops the signals still queued.",
    ),
};

/// Taps applied in one step.
pub const TAPS_PER_STEP: Limit = Limit {
    name: "taps per step",
    value: 256,
    applies: Applies::Step,
    code: Some(&codes::TAP_LIMIT),
    doc: crate::cli_text(
        "Taps applied in one step, from a playtest or a player. The first ones are applied in order; the rest \
          are not looked at.",
    ),
};

/// Road cells the road network's searches reach in one step (ADR 0034).
pub const ROAD_CELLS_PER_STEP: Limit = Limit {
    name: "road cells searched per step",
    value: 200_000,
    applies: Applies::Step,
    code: Some(&codes::ROAD_LIMIT),
    doc: crate::cli_text(
        "Road cells the searches of game code's road questions reach in one step (a search is made once for a \
          goal and kept until a road changes). Past it, the road network answers `Cut` for the rest of the step.",
    ),
};

/// Cells the questions "who is near this point" look at in one step (ADR 0035).
pub const NEAR_CELLS_PER_STEP: Limit = Limit {
    name: "cells searched for near things per step",
    value: 250_000,
    applies: Applies::Step,
    code: Some(&codes::NEAR_LIMIT),
    doc: crate::cli_text(
        "Cells of the cell index that game code's questions \"who is within this distance of this point\" look at \
          in one step (a question looks at the cells its circle touches, and one more all round). Past it, the \
          question answers nothing for the rest of the step.",
    ),
};

/// Contacts the physics tests in one step (ADR 0038).
pub const CONTACT_TESTS_PER_STEP: Limit = Limit {
    name: "contacts tested per step",
    value: 500_000,
    applies: Applies::Step,
    code: Some(&codes::CONTACT_LIMIT),
    doc: crate::cli_text(
        "Pairs the physics tests in one step: each body against each thing entered on the cells around it, \
          twice a step. Past it, the step's collisions stop there and bodies may overlap until the next step.",
    ),
};

/// Traffic cars and pedestrians updated, and slot checks for returning traffic, in one step (ADR 0040).
pub const TRAFFIC_UPDATES_PER_STEP: Limit = Limit {
    name: "traffic updates per step",
    value: 50_000,
    applies: Applies::Step,
    code: Some(&codes::TRAFFIC_LIMIT),
    doc: crate::cli_text(
        "Traffic cars and pedestrians updated, and lane-slot or body checks for returning traffic, in one step. Past \
          it, the rest of the step's traffic work stops with an `error` event.",
    ),
};

/// Road-graph nodes expanded by city A* route searches in one step (ADR 0047).
pub const ROUTE_NODES_PER_STEP: Limit = Limit {
    name: "route nodes searched per step",
    value: 250_000,
    applies: Applies::Step,
    code: Some(&codes::ROUTE_LIMIT),
    doc: crate::cli_text(
        "Road-graph nodes expanded by city route searches in one step. Past it, remaining searches in this step \
          return `Cut` with an `error` event (`E0310`); queued requests wait for the next step.",
    ),
};

/// The city-builder study's 8 km traffic benchmark draws this many cars.
pub const CITY_DRAWN_CARS: Limit = Limit {
    name: "drawn city cars",
    value: 100_000,
    applies: Applies::Step,
    code: None,
    doc: crate::cli_text(
        "Maximum setting for the city's drawn-car cap (default 16384). New trips above the cap travel by \
          time without occupying a lane.",
    ),
};

/// Room for the study's 100,000 commuters and as many simultaneous goods trips.
pub const CITY_TRIPS: Limit = Limit {
    name: "city trips in transit",
    value: 200_000,
    applies: Applies::Step,
    code: Some(&codes::CITY_TRIP_LIMIT),
    doc: crate::cli_text(
        "Drawn cars, timed trips and trips waiting to re-route after road edits. The next trip returns \
          `Cut` and stops further starts this step. Accepted trips keep their places.",
    ),
};

pub const CITY_CITIZENS: Limit = Limit {
    name: "citizens or job slots",
    value: 1_048_576,
    applies: Applies::Step,
    code: Some(&codes::CITY_CITIZEN_LIMIT),
    doc: crate::cli_text(
        "An independent ceiling for residents and for jobs. Reduce building capacity before creating more.",
    ),
};

pub const CITY_PREMISES: Limit = Limit {
    name: "city lots",
    value: 262_144,
    applies: Applies::Step,
    code: Some(&codes::CITY_PREMISE_LIMIT),
    doc: crate::cli_text(
        "Two by two lots on the largest planned city map. Reuse a vacant site or reduce the zoned area.",
    ),
};

pub const CITY_COVERAGE_CELLS: Limit = Limit {
    name: "road cells visited for park coverage per step",
    value: 16_777_216,
    applies: Applies::Step,
    code: Some(&codes::CITY_COVERAGE_LIMIT),
    doc: crate::cli_text("Total road cells visited while computing park coverage, including updates after road edits."),
};

pub const CITY_PARKS: Limit = Limit {
    name: "city parks",
    value: 8_192,
    applies: Applies::Step,
    code: Some(&codes::CITY_PARK_LIMIT),
    doc: crate::cli_text("Parks with road-distance coverage. Remove an existing park before opening another."),
};

pub const LOT_VISITS_PER_STEP: Limit = Limit {
    name: "lots examined for growth per step",
    value: 64,
    applies: Applies::Step,
    code: None,
    doc: crate::cli_text("Visit lots in rotation. The next step resumes where the last one stopped."),
};

pub const CITY_TRAFFIC_SUBSTEPS: Limit = Limit {
    name: "city traffic substeps per step",
    value: 60,
    applies: Applies::Step,
    code: None,
    doc: crate::cli_text("Maximum clock multiplier for traffic. Zero pauses traffic."),
};

/// Events of one per-actor kind written in one step; the rest are counted.
pub const EVENTS_PER_KIND_PER_STEP: Limit = Limit {
    name: "events of one kind per step",
    value: 256,
    applies: Applies::Events,
    code: None,
    doc: crate::cli_text(
        "`moved`, `blocked` (for a move), `trigger` and `custom` events written in one step, per kind. The rest \
          are counted, one `omitted` event per kind says how many, and the entities a run watches \
          (`--watch NAME`) have all of theirs written. Every other kind is bounded by the step's limits and \
          always written.",
    ),
};

/// Events the log keeps.
pub const EVENT_LOG: Limit = Limit {
    name: "events kept",
    value: 100_000,
    applies: Applies::Events,
    code: None,
    doc: crate::cli_text(
        "Events the log keeps. When it is full, the oldest half is dropped and counted (`events_dropped`); ask \
          for an earlier frame (`--frame`, `--since`) to see them.",
    ),
};

// The limits checked at load. Measured on an Apple M5 Pro (ADR 0028): `rwgpu
// check` reads a town of 500,000 actors (29 MB) in 1.0 s and of 1,000,000
// (59 MB) in 2.0 s, with about 95 bytes of memory per byte of the scene at
// its peak. The town checks in 0.8 s and steps first in 139 ms; at
// 1,000,000, 1.7 s and 275 ms. Covering 4,194,304 cells (one footprint, or
// 4 x 4 houses) checks in 0.9 to 1.2 s and builds the world in 0.5 s; four
// times as many take 4 to 5 s and 7 GB. 50,000 copies of a 4 KB prefab
// (215 MB copied) check in 0.38 s and take 2.7 GB. A playtest of 100,000
// inputs checks in 75 ms. The example games' longest name or key has 15
// characters and their longest playtest 37 tables. The longest shape list of
// River Town's ten buildings has 9 shapes (ADR 0029), and its mill the most
// `place` rules, 2 (ADR 0031). A spawned copy of 16 x 16 cells takes 2 us to
// check and 13 us to place, and a step at the actions limit that checks
// 10,000 of them 21 ms; the largest footprint in the repository is 3 x 3.

/// Bytes in one file: a larger one is not parsed.
pub const FILE_BYTES: Limit = Limit {
    name: "bytes in a file",
    value: 64 << 20,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text("Bytes in one file of a project (64 MiB). A larger file is not read."),
};

/// Entities in one scene, each cell of a `cells` list counted: no more than
/// a world may hold (`ENTITIES`).
pub const SCENE_ENTITIES: Limit = Limit {
    name: "entities in a scene",
    value: ENTITIES.value,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Entities in one scene; each cell of a `cells` list is one. The scene is read up to the [[entity]] table \
          that goes over.",
    ),
};

/// Cells of a ground: a ground is a byte per cell.
pub const GROUND_CELLS: Limit = Limit {
    name: "cells of a ground",
    value: 4096 * 4096,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text("Cells of a ground, `size` x by y or the map's (4096 x 4096). A larger ground is not made."),
};

/// `[[terrain]]` tables of one ground: a ground keeps a cell's terrain in a byte.
pub const TERRAINS: Limit = Limit {
    name: "terrains of a ground",
    value: 255,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "`[[terrain]]` tables of one scene: a ground keeps each cell's terrain in a byte. A ground with more is \
          not made.",
    ),
};

/// Cells the entities of one scene cover, every footprint counted in full.
pub const COVERED_CELLS: Limit = Limit {
    name: "cells covered in a scene",
    value: 2048 * 2048,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Cells the entities of one scene cover, each `footprint` counted in full (2048 x 2048). The scene is read \
          up to the [[entity]] table that goes over.",
    ),
};

/// Bytes of prefab files copied into the entities of one scene.
pub const PREFAB_BYTES_COPIED: Limit = Limit {
    name: "prefab bytes copied in a scene",
    value: 128 << 20,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Bytes of prefab files copied into the entities of one scene: each prefab's size, once for every entity \
          made from it (128 MiB). The scene is read up to the [[entity]] table that goes over.",
    ),
};

/// Cells a free thing's body can touch: moving it enters and leaves each.
pub const FREE_BODY_CELLS: Limit = Limit {
    name: "cells a free body can touch",
    value: 256,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Cells of the cell index that a free thing's body (a circle of `radius`) can touch wherever it stands (16 \
          x 16, a radius of up to 7.5 cells): every move of it leaves and enters each one. A larger `radius`, or a \
          smaller `[scene] cell`, is refused.",
    ),
};

/// Cells a copy that a `spawn` places may cover: placing it looks at each.
pub const SPAWNED_CELLS: Limit = Limit {
    name: "cells of a spawned copy",
    value: 256,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Cells that a prefab a `spawn` places may cover, its `footprint` x by y (16 x 16): placing a copy looks at \
          each one. A scene that spawns a larger one is refused at the spawn.",
    ),
};

/// Characters in a name or a key.
pub const NAME_CHARS: Limit = Limit {
    name: "characters in a name",
    value: 128,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Characters in a name or in a key. A file with a longer one is not read past its schema check.",
    ),
};

/// [[input]], [[expect]] and [[shot]] tables in one playtest.
pub const PLAYTEST_TABLES: Limit = Limit {
    name: "tables in a playtest",
    value: 100_000,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "`[[input]]`, `[[expect]]` and `[[shot]]` tables in one playtest. A longer playtest is not run.",
    ),
};

/// Systems of game code one scene runs (`[scene] systems`).
pub const SCENE_SYSTEMS: Limit = Limit {
    name: "systems a scene runs",
    value: 32,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text("Names in a scene's `systems`: the systems of game code that run in it."),
};

/// `[[shape]]` tables in one list: what one entity is drawn with.
pub const SHAPES_IN_A_LIST: Limit = Limit {
    name: "shapes in a list",
    value: 64,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "`[[shape]]` tables in one list, a prefab's or an entity's. A file with a longer list is not read past \
          its schema check.",
    ),
};

/// Shapes in one model once its groups, repeats and mirrors are counted:
/// every one is baked into faces for each copy's turn or heading.
pub const SHAPES_IN_A_MODEL: Limit = Limit {
    name: "shapes in a model",
    value: 512,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Shapes one model is drawn with, once every `group` placed, every `repeat` and every `mirror` is counted. \
          A model with more is not drawn.",
    ),
};

/// Corners in a prism's outline, sections in a loft, and corners in one of
/// a loft's sections.
pub const CORNERS_IN_A_SHAPE: Limit = Limit {
    name: "corners in a shape",
    value: 64,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Corners in a prism's `outline`, sections in a loft's `sections`, and corners in one section. A file with \
          more is not read past its schema check.",
    ),
};

/// `[[group]]` tables, `[[part]]` tables and palettes in one model, and
/// colors in one palette.
pub const MODEL_TABLES: Limit = Limit {
    name: "groups, parts and palettes in a model",
    value: 32,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "`[[group]]` tables, `[[part]]` tables and `palettes` in one model, each counted apart, and colors in one \
          palette. A file with more is not read past its schema check.",
    ),
};

/// Bones in one skinned skeleton (`"body"` plus named `[[part]]` bones when
/// any part hangs from a `parent`, ADR 0043).
pub const SKELETON_BONES: Limit = Limit {
    name: "bones in a skeleton",
    value: 16,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Bones of one skinned model (`\"body\"` plus up to 15 `[[part]]` bones when any part has a `parent`). \
          A model with more is refused at load.",
    ),
};

/// Groups placed inside one another: a group that places itself, directly or
/// through others, stops here.
pub const GROUP_DEPTH: Limit = Limit {
    name: "groups inside groups",
    value: 4,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Groups placed inside one another, counting the shape list as the first: a group that places itself, \
          directly or through others, stops here.",
    ),
};

/// Rules in one prefab's `place`, and names in one of its lists: every rule
/// and name is looked at for each cell beside a copy at every spawn.
pub const PLACE_RULES: Limit = Limit {
    name: "rules and names in a place",
    value: 16,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Tables in one prefab's `place`, and names in one of their `on` or `touching` lists: each is looked at \
          for the cells beside a copy at every spawn. A file with a longer list is not read past its schema check.",
    ),
};

/// Blocks in one district (`[district] blocks`, x by y): the simulation
/// holds every block's colliders and lanes whole.
pub const DISTRICT_BLOCKS: Limit = Limit {
    name: "blocks in a district",
    value: 16_384,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Blocks of one `[district]` (`blocks` x by y, up to 128 x 128): the simulation holds every block's \
          colliders and lanes whole. A larger district is not built.",
    ),
};

/// `[[zone]]`, `[[point]]`, `[[road]]` and `[[lot]]` tables in a district,
/// points along one road, and names in `[district] streets`.
pub const DISTRICT_TABLES: Limit = Limit {
    name: "zones, points, roads and lots in a district",
    value: 256,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "`[[zone]]`, `[[point]]`, `[[road]]` and `[[lot]]` tables in one scene, points in one road, and names in \
          `[district] streets`, each counted apart. A file with more is not read past its schema check.",
    ),
};

/// Traffic cars declared in `[traffic]` (ADR 0040).
pub const TRAFFIC_CARS: Limit = Limit {
    name: "traffic cars in a scene",
    value: 20_000,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Cars declared in `[traffic] cars`. A scene with more is refused at load before building the traffic.",
    ),
};

/// Traffic pedestrians declared in `[traffic]` (ADR 0040).
pub const TRAFFIC_PEOPLE: Limit = Limit {
    name: "traffic people in a scene",
    value: 50_000,
    applies: Applies::Load,
    code: Some(&codes::TOO_LARGE),
    doc: crate::cli_text(
        "Pedestrians declared in `[traffic] people`. A scene with more is refused at load before building the traffic.",
    ),
};

/// "Did you mean" hints for unknown names in one file; past them, a hint
/// says where the names are (decided by the owner on 2026-11-28, ADR 0028).
pub const HINTS_PER_FILE: Limit = Limit {
    name: "\"did you mean\" hints per file",
    value: 300,
    applies: Applies::Load,
    code: None,
    doc: crate::cli_text(
        "Unknown names in one file (an entity, prefab, prop or terrain) that get a \"did you mean\": each is \
          compared with every name there is. Past them, the hint says where the names are. Not an error.",
    ),
};

/// A portable checkpoint is replayed from the start of the session.
pub const SAVE_FRAMES: Limit = Limit {
    name: "frames per save",
    value: 216_000,
    applies: Applies::Load,
    code: Some(&codes::SAVE_LIMIT),
    doc: crate::cli_text("Last frame a checkpoint may replay. Reaching it does not stop play."),
};

pub const SAVE_BYTES: Limit = Limit {
    name: "bytes per save",
    value: 1_048_576,
    applies: Applies::Load,
    code: Some(&codes::SAVE_LIMIT),
    doc: crate::cli_text("UTF-8 bytes in a portable checkpoint, including the input journal."),
};

/// Every limit, in the order tables show them: at load, in a step, and the
/// event log's.
pub const ALL: &[&Limit] = &[
    &FILE_BYTES,
    &SAVE_BYTES,
    &SAVE_FRAMES,
    &SCENE_ENTITIES,
    &GROUND_CELLS,
    &TERRAINS,
    &COVERED_CELLS,
    &PREFAB_BYTES_COPIED,
    &SPAWNED_CELLS,
    &FREE_BODY_CELLS,
    &NAME_CHARS,
    &PLAYTEST_TABLES,
    &SHAPES_IN_A_LIST,
    &SHAPES_IN_A_MODEL,
    &CORNERS_IN_A_SHAPE,
    &MODEL_TABLES,
    &SKELETON_BONES,
    &GROUP_DEPTH,
    &SCENE_SYSTEMS,
    &PLACE_RULES,
    &DISTRICT_BLOCKS,
    &DISTRICT_TABLES,
    &TRAFFIC_CARS,
    &TRAFFIC_PEOPLE,
    &HINTS_PER_FILE,
    &SIGNALS_PER_STEP,
    &ACTIONS_PER_STEP,
    &COUNT_CHANGES_PER_STEP,
    &ENTITIES,
    &TAPS_PER_STEP,
    &ROAD_CELLS_PER_STEP,
    &NEAR_CELLS_PER_STEP,
    &CONTACT_TESTS_PER_STEP,
    &TRAFFIC_UPDATES_PER_STEP,
    &ROUTE_NODES_PER_STEP,
    &CITY_DRAWN_CARS,
    &CITY_TRIPS,
    &CITY_CITIZENS,
    &CITY_PREMISES,
    &CITY_PARKS,
    &CITY_COVERAGE_CELLS,
    &LOT_VISITS_PER_STEP,
    &CITY_TRAFFIC_SUBSTEPS,
    &EVENTS_PER_KIND_PER_STEP,
    &EVENT_LOG,
];

/// The limits as a Markdown table.
pub fn markdown() -> String {
    let mut out = String::from("| limit | number | checked | code | what happens |\n|---|---|---|---|---|\n");
    for l in ALL {
        let code = l.code.map_or("—", |c| c.code);
        out.push_str(&format!("| {} | {} | {} | {} | {} |\n", l.name, l.value, l.applies.name(), code, l.doc));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_limit_is_named_once_and_its_code_is_registered() {
        let mut names = std::collections::BTreeSet::new();
        for l in ALL {
            assert!(names.insert(l.name), "two limits are named {}", l.name);
            assert!(l.value > 0, "{}", l.name);
            if let Some(c) = l.code {
                assert_eq!(codes::lookup(c.code).map(|x| x.code), Some(c.code), "{}", l.name);
                // The explanation says the number the table has.
                assert!(c.explain.contains(&l.value.to_string()), "{} does not say {}", c.code, l.value);
            }
        }
        assert!(markdown().lines().count() == ALL.len() + 2);
        assert!(DISTRICT_TABLES.name.contains("lots"));
        assert!(DISTRICT_TABLES.doc.contains("[[lot]]"));
        assert!(codes::TOO_LARGE.explain.contains("[[lot]]"));
    }
}
