//! Unit tests: the yard's scene with the systems, input held as a playtest
//! holds it.

use rwgpuengine::testing::{TestWorld, hold};
use rwgpuengine::{Action, EntityId, EventKind, Session};

use super::*;

fn yard() -> Session {
    TestWorld::new(include_str!("../scenes/yard.toml"))
        .template("open-world")
        .prefabs_from(env!("CARGO_MANIFEST_DIR"))
        .start(game())
}

fn find(s: &Session, name: &str) -> EntityId {
    s.world.find(name).unwrap_or_else(|| panic!("no entity `{name}`"))
}

fn at(s: &Session, id: EntityId) -> [f64; 2] {
    let f = s.world.get(id).and_then(|e| e.free).unwrap();
    [f.at[0], f.at[1]]
}

#[test]
fn up_drives_the_car_into_the_east_wall_and_the_log_says_so() {
    let mut s = yard();
    let (car, wall) = (find(&s, "car"), find(&s, "east_wall"));
    hold(&mut s, &[Action::Up], 400);
    // The wall's face is at x = 23.5; the car's nose 2.2 m ahead of its middle.
    assert!((at(&s, car)[0] - (23.5 - 2.2)).abs() < 0.05, "{:?}", at(&s, car));
    let hit = s.world.events.all().iter().find(|e| e.kind == EventKind::Hit && e.entity == Some(car)).unwrap();
    assert_eq!(hit.other, Some(wall), "{}", hit.message);
}

#[test]
fn right_turns_the_car_toward_plus_y_and_left_the_other_way() {
    for (key, sign) in [(Action::Right, 1.0), (Action::Left, -1.0)] {
        let mut s = yard();
        let car = find(&s, "car");
        hold(&mut s, &[Action::Up, key], 40);
        let heading = s.world.get(car).unwrap().free.unwrap().heading;
        assert!(heading * sign > 5.0, "{key:?}: {heading}");
    }
}

#[test]
fn people_pace_and_turn_back_at_the_ends_of_their_path() {
    let mut s = yard();
    let ann = find(&s, "ann");
    hold(&mut s, &[], 60 * 8);
    let going = s.world.get(ann).unwrap().props.get("going").cloned();
    assert_eq!(going, Some(rwgpuengine::PropValue::Int(-1)), "reached x = 21 and turned back");
    assert!(at(&s, ann)[0] < 21.0);
}

/// A drive with every part of the physics in it (throttle, steering, the
/// brake, bollards and walls, people walking into things), its end pinned.
/// CI runs this on Linux, macOS and Windows, and the game's `test` replays
/// the playtests in wasm32: a body that came out differently on one machine
/// fails here (ADR 0038).
#[test]
fn a_drive_ends_in_the_same_state_on_every_machine() {
    let mut s = yard();
    let car = find(&s, "car");
    hold(&mut s, &[Action::Up], 90);
    hold(&mut s, &[Action::Up, Action::Left], 40);
    hold(&mut s, &[Action::Down], 60);
    hold(&mut s, &[Action::Down, Action::Right], 50);
    hold(&mut s, &[], 360);
    let f = s.world.get(car).unwrap().free.unwrap();
    assert_eq!(([f.at[0], f.at[1]], f.heading), ([11.963409275806017, 12.975142526780186], -177.39928532086577));
    let hits: Vec<String> =
        s.world.events.all().iter().filter(|e| e.kind == EventKind::Hit).map(|e| e.message.clone()).collect();
    assert_eq!(
        hits,
        [
            "'car' (#9) hit #6 (bollard) at 8.3 m/s",
            "'car' (#9) hit 'bo' (#11) at 2.4 m/s",
            "'car' (#9) hit #8 (bollard) at 5.7 m/s"
        ]
    );
    assert_eq!(format!("{:016x}", s.world.state_hash()), "957db5b7d70ff800");
}
