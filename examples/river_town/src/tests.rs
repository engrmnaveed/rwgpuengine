//! Unit tests: a small world from text, with River Town's buildings, and one
//! system called on it.

use rwgpuengine::testing::{TestWorld, call, steps};
use rwgpuengine::{EntityId, PropValue, Session, Way};

use super::*;

/// A street along y = 1 from x = 0 to 9, a house above its west end, a farm
/// below its east end, and whatever `more` adds.
fn street(more: &str) -> TestWorld {
    let scene = format!(
        r#"
[scene]
name = "street"
systems = ["settle", "walkers", "carts", "work", "tally"]

[ground]
size = [12, 8]

[[entity]]
prefab = "road"
cells = [[0, 1], [1, 1], [2, 1], [3, 1], [4, 1], [5, 1], [6, 1], [7, 1], [8, 1], [9, 1]]

[[entity]]
name = "home"
prefab = "house"
pos = [0, 2]

[[entity]]
name = "farm"
prefab = "farm"
pos = [7, 2]
props = {{ grain = 0, workers = 0, working = 0 }}
{more}
"#
    );
    TestWorld::new(&scene).prefabs_from(env!("CARGO_MANIFEST_DIR"))
}

fn find(session: &Session, name: &str) -> EntityId {
    session.world.find(name).unwrap_or_else(|| panic!("no entity `{name}`"))
}

fn int(session: &Session, id: EntityId, prop: &str) -> Option<i64> {
    match session.world.get(id)?.props.get(prop)? {
        PropValue::Int(i) => Some(*i),
        _ => None,
    }
}

fn text(session: &Session, id: EntityId, prop: &str) -> Option<String> {
    match session.world.get(id)?.props.get(prop)? {
        PropValue::Str(s) => Some(s.clone()),
        _ => None,
    }
}

/// The ids of the persons, in id order.
fn people(session: &Session) -> Vec<EntityId> {
    session.world.all_copies("person")
}

#[test]
fn a_house_beside_a_road_gets_a_person_at_its_door_who_works_at_the_farm() {
    let mut s = street("").start(game());
    call(&Settle, &mut s.world);
    let (home, farm) = (find(&s, "home"), find(&s, "farm"));
    let person = people(&s)[0];
    // The house covers (0, 2) to (1, 3): its door is the road cell above it.
    assert_eq!(s.world.get(person).unwrap().cell(), [0, 1]);
    assert_eq!(int(&s, person, "home"), Some(i64::from(home)));
    assert_eq!(int(&s, person, "work"), Some(i64::from(farm)));
    assert_eq!(text(&s, person, "state").as_deref(), Some("to_work"));
    assert_eq!(int(&s, home, "residents"), Some(1));
    assert_eq!(int(&s, farm, "workers"), Some(1));
    // Called again, nobody more moves in.
    call(&Settle, &mut s.world);
    assert_eq!(people(&s).len(), 1);
}

#[test]
fn a_house_the_roads_join_to_no_workplace_stays_empty_and_says_so() {
    // A second house beside a road of its own, far from the street.
    let lone = r#"
[[entity]]
prefab = "road"
cells = [[10, 6], [11, 6]]

[[entity]]
name = "lone"
prefab = "house"
pos = [10, 4]
"#;
    let mut s = street(lone).start(game());
    call(&Settle, &mut s.world);
    let lone = find(&s, "lone");
    assert_eq!(int(&s, lone, "residents"), Some(0));
    assert_eq!(people(&s).len(), 1, "only the house on the street gets a person");
    let said = s.world.events.all().iter().any(|e| e.entity == Some(lone) && e.signal.as_deref() == Some("no_work"));
    assert!(said, "the lone house says no_work");
}

#[test]
fn a_walker_steps_one_cell_toward_work_on_its_pace_and_goes_in_at_the_door() {
    let mut s = street("").start(game());
    call(&Settle, &mut s.world);
    let person = people(&s)[0];
    // Its pace: it moves on frames where (frame + id) is a multiple of PACE.
    let wait = (PACE - u64::from(person) % PACE) % PACE;
    s.world.frame = wait;
    call(&Walkers, &mut s.world);
    assert_eq!(s.world.get(person).unwrap().cell(), [1, 1], "one cell along the street toward the farm");
    // Not on its pace: it stays.
    s.world.frame = wait + 1;
    call(&Walkers, &mut s.world);
    assert_eq!(s.world.get(person).unwrap().cell(), [1, 1]);
    // The farm covers (7, 2) to (9, 4): its doors are (7, 1) to (9, 1). Six
    // more paces reach (7, 1); the next goes in.
    for k in 1..=7 {
        s.world.frame = wait + k * PACE;
        call(&Walkers, &mut s.world);
    }
    let p = s.world.get(person).unwrap();
    assert_eq!(p.cell(), [7, 1]);
    assert!(!p.enabled, "inside the farm");
    assert_eq!(text(&s, person, "state").as_deref(), Some("at_work"));
    assert_eq!(int(&s, find(&s, "farm"), "working"), Some(1));
}

#[test]
fn a_walker_whose_road_is_gone_finds_no_way() {
    let mut s = street("").start(game());
    call(&Settle, &mut s.world);
    let person = people(&s)[0];
    // Take away the road at (4, 1): the street is cut in two.
    let cut = s.world.all_copies("road").into_iter().find(|id| s.world.get(*id).unwrap().cell() == [4, 1]).unwrap();
    s.world.get_mut(cut).unwrap().enabled = false;
    s.world.frame = (PACE - u64::from(person) % PACE) % PACE;
    call(&Walkers, &mut s.world);
    assert_eq!(s.world.get(person).unwrap().cell(), [0, 1], "it stays");
    let said = s.world.events.all().iter().any(|e| e.entity == Some(person) && e.signal.as_deref() == Some("no_way"));
    assert!(said, "it says no_way");
}

#[test]
fn the_road_network_goes_over_a_bridge() {
    // A river across y = 4 to 5, a bridge over it at x = 3, a road beyond.
    let scene = r##"
[scene]
name = "bridge"

[ground]
map = ["gggggg", "gggggg", "gggggg", "gggggg", "wwwwww", "wwwwww", "mmmmmm", "mmmmmm"]

[[terrain]]
char = "g"
name = "grass"
color = "#7fb069"

[[terrain]]
char = "w"
name = "river"
color = "#3f7fc4"
build = false

[[terrain]]
char = "m"
name = "meadow"
color = "#a9c46c"

[[entity]]
prefab = "road"
cells = [[0, 3], [1, 3], [2, 3], [3, 3], [3, 6], [4, 6]]

[[entity]]
prefab = "bridge"
turn = 90
cells = [[3, 4], [3, 5]]
"##;
    let mut s = TestWorld::new(scene).prefabs_from(env!("CARGO_MANIFEST_DIR")).start(game());
    s.world.set_roads(&["road", "bridge"]);
    let goal = [[4, 6]];
    assert_eq!(s.world.road_distance([0, 3], &goal), Some(7));
    assert_eq!(s.world.way([3, 3], &goal), Way::Next([3, 4]), "onto the bridge");
    assert_eq!(s.world.way([3, 5], &goal), Way::Next([3, 6]), "off it on the far bank");
    assert_eq!(s.world.way([4, 6], &goal), Way::Here);
    // Without the bridge in the network, the far bank is out of reach.
    s.world.set_roads(&["road"]);
    assert_eq!(s.world.way([0, 3], &goal), Way::NoWay);
}

#[test]
fn a_cart_waits_for_a_full_load_carries_it_and_unloads_it() {
    let mill = r#"
[[entity]]
name = "mill"
prefab = "mill"
pos = [4, 2]
props = { grain = 0, flour = 0, workers = 0, working = 0 }

[[entity]]
name = "cart"
prefab = "cart"
pos = [8, 1]
props = { from = "farm", to = "mill", goods = "grain", load = 0, state = "load" }
"#;
    let mut s = street(mill).start(game());
    let (farm, mill, cart) = (find(&s, "farm"), find(&s, "mill"), find(&s, "cart"));
    s.world.get_mut(farm).unwrap().props.insert("grain".into(), PropValue::Int(CART_LOAD - 1));
    call(&Carts, &mut s.world);
    assert_eq!(text(&s, cart, "state").as_deref(), Some("load"), "not a full load yet");
    s.world.get_mut(farm).unwrap().props.insert("grain".into(), PropValue::Int(CART_LOAD + 1));
    call(&Carts, &mut s.world);
    assert_eq!(int(&s, cart, "load"), Some(CART_LOAD));
    assert_eq!(int(&s, farm, "grain"), Some(1));
    // Drive to the mill's doors (4, 1) and (5, 1), from (8, 1): three cells, a
    // pace each, then unload.
    for k in 0..(4 * CART_PACE) {
        s.world.frame = 1_000 + k;
        call(&Carts, &mut s.world);
    }
    assert_eq!(int(&s, mill, "grain"), Some(CART_LOAD));
    assert_eq!(int(&s, cart, "load"), Some(0));
    assert_eq!(text(&s, cart, "state").as_deref(), Some("back"));
    assert_eq!(s.world.get(cart).unwrap().turn, 2, "it faced -x on the way");
}

#[test]
fn people_make_goods_only_while_someone_works_inside() {
    let mut s = street("").start(game());
    let farm = find(&s, "farm");
    s.world.frame = GROW_TIME;
    call(&Work, &mut s.world);
    assert_eq!(int(&s, farm, "grain"), Some(0), "nobody inside");
    s.world.get_mut(farm).unwrap().props.insert("working".into(), PropValue::Int(2));
    call(&Work, &mut s.world);
    assert_eq!(int(&s, farm, "grain"), Some(2), "a grain for each person working");
}

#[test]
fn a_whole_day_on_the_street_is_the_same_every_time() {
    let run = || {
        let mut s = street("").start(game());
        steps(&mut s, 900);
        s.world.state_hash()
    };
    assert_eq!(run(), run());
}

#[test]
fn the_streets_paint_the_reference_pixels_and_repaint_only_on_change() {
    // What rwgpuengine_runtime's test does for every example playtest without
    // game code: whenever a player's presenter repaints, its pixels are the
    // reference renderer's; whenever it does not, the picture did not change.
    use rwgpuengine_runtime::{Presenter, SessionConfig};
    let vfs = rwgpuengine_data::Vfs::from_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    for path in ["tests/streets.toml", "tests/streets_build.toml"] {
        let cfg = SessionConfig { script: Some(path.into()), ..Default::default() };
        let mut s = Session::load(&vfs, &cfg, game()).unwrap_or_else(|d| panic!("{path}: {d:#?}"));
        let mut presenter = Presenter::new();
        let mut last = Vec::new();
        for frame in 0..=s.script_frames().unwrap() {
            s.run_to(frame);
            if presenter.present(&s) {
                last = s.render().0.rgba;
                assert!(presenter.pixels() == last, "{path} frame {frame}: repainted pixels differ");
            } else if frame % 64 == 0 {
                assert!(s.render().0.rgba == last, "{path} frame {frame}: a change was skipped");
            }
        }
    }
}
