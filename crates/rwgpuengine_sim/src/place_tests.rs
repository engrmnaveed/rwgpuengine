//! Placement by terrain and by neighbours (ADR 0031): a prefab's `place`
//! in the step, with every answer of the index held to the scan.

use rwgpuengine_data::{PropValue, SceneLoader, Vfs};

use crate::events::EventKind;
use crate::input::{InputFrame, Tap};
use crate::world::{NoSystems, World};

/// Grass, a river one cell wide that nothing is built on, a meadow; a road
/// from the corner down to the river bank, and a tool that says what a
/// ground tap builds.
const VALLEY: &str = r##"
[ground]
map = ["gggggggg", "gggggggg", "gggggggg", "~~~~~~~~", "mmmmmmmm", "mmmmmmmm"]

[[terrain]]
char = "g"
name = "grass"

[[terrain]]
char = "~"
name = "river"
build = false

[[terrain]]
char = "m"
name = "meadow"

[[entity]]
prefab = "road"
cells = [[0, 0], [1, 0], [2, 0], [0, 1], [0, 2]]

[[entity]]
name = "tool"
props = { kind = "house", facing = 0 }

[[entity]]
name = "town"
props = { coins = 20 }

[[entity]]
name = "hint"
props = { text = "" }

[[connect]]
from = "ground"
signal = "tapped"
action = "spawn"
prefab = "house"
cost = { entity = "town", prop = "coins", amount = 4 }
when = [{ entity = "tool", prop = "kind", equals = "house" }]

[[connect]]
from = "ground"
signal = "tapped"
action = "spawn"
prefab = "mill"
cost = { entity = "town", prop = "coins", amount = 12 }
when = [{ entity = "tool", prop = "kind", equals = "mill" }]

[[connect]]
from = "ground"
signal = "tapped"
action = "spawn"
prefab = "bridge"
when = [{ entity = "tool", prop = "kind", equals = "bridge" }]

[[connect]]
from = "ground"
signal = "tapped"
action = "spawn"
prefab = "hall"
when = [{ entity = "tool", prop = "kind", equals = "hall" }]

[[connect]]
from = "ground"
signal = "tapped"
action = "spawn"
prefab = "shed"
turn = { entity = "tool", prop = "facing" }
when = [{ entity = "tool", prop = "kind", equals = "shed" }]

[[connect]]
from = "ground"
signal = "refused"
to = "hint"
action = "set"
prop = "text"
value = "Build next to a road!"
when = [{ reason = "touching", missing = "road" }]

[[connect]]
from = "ground"
signal = "refused"
to = "hint"
action = "set"
prop = "text"
value = "The mill needs the river!"
when = [{ reason = "touching", missing = "river" }]

[[connect]]
from = "ground"
signal = "refused"
to = "hint"
action = "set"
prop = "text"
value = "Not on that ground!"
when = [{ reason = "terrain" }]
"##;

fn valley() -> World {
    let mut vfs = Vfs::new();
    vfs.insert("scenes/main.toml", VALLEY);
    vfs.insert("prefabs/road.toml", "tile = {}\n");
    vfs.insert("prefabs/house.toml", "footprint = [2, 2]\nblock = {}\nplace = { touching = [\"road\"] }\n");
    vfs.insert(
        "prefabs/mill.toml",
        "footprint = [2, 2]\nblock = {}\nplace = [{ touching = [\"road\"] }, { touching = [\"river\"] }]\n",
    );
    vfs.insert("prefabs/bridge.toml", "tile = {}\nplace = { on = [\"river\"], touching = [\"road\", \"bridge\"] }\n");
    vfs.insert(
        "prefabs/hall.toml",
        "footprint = [2, 2]\nblock = {}\nplace = [{ on = [\"meadow\"] }, { touching = [\"road\"] }]\n",
    );
    vfs.insert("prefabs/shed.toml", "footprint = [1, 3]\nblock = {}\nplace = { touching = [\"road\"] }\n");
    let mut loader = SceneLoader::new(&vfs);
    let def = loader.load_scene("scenes/main.toml").unwrap_or_else(|| panic!("{:#?}", loader.diags));
    assert!(loader.diags.is_empty(), "{:#?}", loader.diags);
    let mut w = World::new(&def, 1);
    assert!(w.check_against_scans(true));
    w
}

/// The reason a copy is refused, and the names of the rule that failed.
fn reason(w: &World, prefab: &str, at: [i32; 2], turn: u8) -> (&'static str, Vec<String>) {
    match w.can_place_turned(prefab, at, turn) {
        Ok(_) => ("placed", Vec::new()),
        Err(r) => {
            let rule = r.rule.map(|k| w.template(prefab).expect("a template").place_rules()[k].touching.clone());
            (r.reason, rule.unwrap_or_default())
        }
    }
}

fn names(n: &[&str]) -> Vec<String> {
    n.iter().map(|s| s.to_string()).collect()
}

#[test]
fn a_house_must_touch_a_road_up_down_left_or_right() {
    let w = valley();
    // Under the road along the top: beside (0, 0) and (1, 0).
    assert_eq!(reason(&w, "house", [1, 1], 0), ("placed", vec![]));
    // Right of the road down the side, from (1, 2): beside (0, 2), and the river below.
    assert_eq!(reason(&w, "house", [1, 2], 0).0, "terrain");
    assert_eq!(reason(&w, "house", [1, 1], 0).0, "placed");
    // Far from every road.
    assert_eq!(reason(&w, "house", [5, 1], 0), ("touching", names(&["road"])));
    // Only a corner touches the road at (2, 0): a corner is not beside.
    assert_eq!(reason(&w, "house", [3, 1], 0), ("touching", names(&["road"])));
    // On the road: taken comes first.
    assert_eq!(reason(&w, "house", [0, 0], 0).0, "occupied");
    // Into the river: the terrain comes first.
    assert_eq!(reason(&w, "house", [1, 2], 0).0, "terrain");
    // Over the edge: first of all.
    assert_eq!(reason(&w, "house", [7, 1], 0).0, "edge");
}

#[test]
fn a_mill_needs_a_road_and_the_river_and_says_which_it_lacks() {
    let w = valley();
    // By the road at (2, 0) on its left, and the river below it.
    assert_eq!(reason(&w, "mill", [1, 1], 0), ("placed", vec![]));
    // By the road at (2, 0), the river two cells away.
    assert_eq!(reason(&w, "mill", [3, 0], 0), ("touching", names(&["river"])));
    // By the river, no road: the first rule that fails is the one it says.
    assert_eq!(reason(&w, "mill", [4, 1], 0), ("touching", names(&["road"])));
}

#[test]
fn a_bridge_stands_only_on_the_river_by_a_road_or_another_bridge() {
    let mut w = valley();
    // On grass: a terrain it may not stand on, though `build` is true there.
    let r = w.can_place("bridge", [3, 1]).unwrap_err();
    assert_eq!((r.reason, r.terrain.as_deref()), ("terrain", Some("grass")));
    assert!(r.why.contains("'bridge' stands only on river"), "{}", r.why);
    // On the river, which no other building may stand on, under the road's end.
    assert!(w.can_place("bridge", [0, 3]).is_ok());
    assert_eq!(reason(&w, "house", [0, 3], 0).0, "terrain");
    // On the river with nothing beside it.
    assert_eq!(reason(&w, "bridge", [3, 3], 0), ("touching", names(&["road", "bridge"])));
    // A bridge by a bridge: built one after the other along the river.
    let tool = w.find("tool").unwrap();
    w.get_mut(tool).unwrap().props.insert("kind".into(), PropValue::Str("bridge".into()));
    for x in 0..4 {
        w.tick(&ground_tap([x, 3]), &mut NoSystems);
    }
    let bridges = w.entities.iter().filter(|e| e.prefab.as_deref() == Some("bridge")).count();
    assert_eq!(bridges, 4);
    // A disabled bridge is not beside anything.
    let last = w.entities.len() as u32 - 1;
    w.get_mut(last).unwrap().enabled = false;
    assert_eq!(reason(&w, "bridge", [4, 3], 0).0, "touching");
    assert!(w.verify_index().is_ok());
}

#[test]
fn rules_on_and_touching_together() {
    let w = valley();
    // On the meadow, but no road beside it.
    assert_eq!(reason(&w, "hall", [2, 4], 0), ("touching", names(&["road"])));
    // On grass by the road: not the meadow.
    assert_eq!(reason(&w, "hall", [1, 1], 0).0, "terrain");
}

#[test]
fn a_turned_copy_is_checked_by_its_turned_footprint() {
    let w = valley();
    // 1 along x and 3 along y: from (3, 0) it is beside the road at (2, 0).
    assert_eq!(reason(&w, "shed", [3, 0], 0).0, "placed");
    // Turned 90 it lies along x: from (3, 1) nothing beside it is a road.
    assert_eq!(reason(&w, "shed", [3, 1], 1), ("touching", names(&["road"])));
    // Turned 90 under the road: beside (1, 0) and (2, 0).
    assert_eq!(reason(&w, "shed", [1, 1], 1).0, "placed");
    // Not turned there it reaches the river.
    assert_eq!(reason(&w, "shed", [1, 1], 0).0, "terrain");
}

fn ground_tap(cell: [i32; 2]) -> InputFrame {
    InputFrame {
        taps: vec![Tap { x: 0.0, y: 0.0, hit: None, under_disabled: vec![], ground: Some(cell) }],
        ..Default::default()
    }
}

fn hint(w: &World) -> String {
    w.by_name("hint").and_then(|e| e.props.get("text")).map(|v| v.display()).unwrap_or_default()
}

fn coins(w: &World) -> Option<PropValue> {
    w.by_name("town").and_then(|e| e.props.get("coins")).cloned()
}

#[test]
fn a_refusal_says_which_rule_failed_and_nothing_is_built_or_paid() {
    let mut w = valley();
    let tool = w.find("tool").unwrap();
    let set = |w: &mut World, kind: &str| {
        w.get_mut(tool).unwrap().props.insert("kind".into(), PropValue::Str(kind.into()));
    };
    let before = w.entities.len();
    w.tick(&ground_tap([5, 1]), &mut NoSystems);
    assert_eq!(
        (hint(&w), w.entities.len(), coins(&w)),
        ("Build next to a road!".into(), before, Some(PropValue::Int(20)))
    );
    let blocked = w.events.all().iter().rev().find(|e| e.kind == EventKind::Blocked).unwrap().clone();
    assert_eq!(blocked.data.get("reason").and_then(|r| r.as_str()), Some("touching"));
    assert!(blocked.message.contains("nothing beside it is road"), "{}", blocked.message);
    set(&mut w, "mill");
    w.tick(&ground_tap([3, 0]), &mut NoSystems);
    assert_eq!(
        (hint(&w), w.entities.len(), coins(&w)),
        ("The mill needs the river!".into(), before, Some(PropValue::Int(20)))
    );
    w.tick(&ground_tap([4, 1]), &mut NoSystems);
    assert_eq!(hint(&w), "Build next to a road!");
    set(&mut w, "bridge");
    w.tick(&ground_tap([4, 1]), &mut NoSystems);
    assert_eq!(hint(&w), "Not on that ground!");
    // Where it fits, it is built and paid for.
    set(&mut w, "mill");
    w.tick(&ground_tap([1, 1]), &mut NoSystems);
    assert_eq!((w.entities.len(), coins(&w)), (before + 1, Some(PropValue::Int(8))));
    // Too few coins comes before any cell: funds, wherever it is tapped.
    w.tick(&ground_tap([5, 1]), &mut NoSystems);
    let blocked = w.events.all().iter().rev().find(|e| e.kind == EventKind::Blocked).unwrap().clone();
    assert_eq!(blocked.data.get("reason").and_then(|r| r.as_str()), Some("funds"));
    assert!(w.verify_index().is_ok());
}

#[test]
fn a_spawned_road_is_beside_what_comes_next() {
    let mut w = valley();
    assert_eq!(reason(&w, "house", [5, 1], 0).0, "touching");
    // Game code puts a road copy at (5, 0): the index knows it at once.
    let road = w.entities.iter().position(|e| e.prefab.as_deref() == Some("road")).unwrap() as u32;
    w.get_mut(road).unwrap().pos = [5.0, 0.0, 0.0];
    assert_eq!(reason(&w, "house", [5, 1], 0).0, "placed");
    assert!(w.verify_index().is_ok());
}

/// A copy whose cells would pass the largest integer is refused at the edge,
/// and an entity there covers nothing, in a debug build as in a release one.
#[test]
fn nothing_passes_the_largest_cell() {
    let mut vfs = Vfs::new();
    let scene = "[[entity]]\nname = \"far\"\ntile = {}\n\n[[connect]]\nfrom = \"far\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"house\"\n";
    vfs.insert("scenes/main.toml", scene);
    vfs.insert("prefabs/house.toml", "footprint = [2, 2]\nblock = {}\n");
    let def = SceneLoader::new(&vfs).load_scene("scenes/main.toml").expect("the scene");
    let mut w = World::new(&def, 1);
    assert!(w.check_against_scans(true));
    let last = rwgpuengine_data::LAST_CELL;
    assert!(w.can_place("house", [last - 1, 0]).is_ok());
    for at in [[last, 0], [i32::MAX, 0], [0, last], [i32::MAX, i32::MAX]] {
        let r = w.can_place("house", at).unwrap_err();
        assert_eq!((r.reason, r.cell), ("edge", at), "{at:?}");
        assert!(r.why.contains("would pass the last cell"), "{}", r.why);
    }
    // Game code moves the entity to the largest cell: it covers nothing there.
    let far = w.find("far").unwrap();
    w.get_mut(far).unwrap().pos = [i32::MAX as f32, 0.0, 0.0];
    let e = w.by_name("far").unwrap();
    assert_eq!(e.cell(), [i32::MAX, 0]);
    assert!(!e.covers([i32::MAX, 0]) && e.cells().is_empty());
    // A tap on it spawns there: refused at the edge, with nothing placed.
    let before = w.entities.len();
    w.tick(
        &InputFrame {
            taps: vec![Tap { x: 0.0, y: 0.0, hit: Some(far), under_disabled: vec![], ground: None }],
            ..Default::default()
        },
        &mut NoSystems,
    );
    assert_eq!(w.entities.len(), before);
    assert!(w.verify_index().is_ok());
}
