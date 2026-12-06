//! Unit tests: a small world from text, with Tiny Town's prefabs, and the
//! system called on it.

use rwgpuengine::testing::{TestWorld, call};
use rwgpuengine::{EntityId, PropValue, Session};

use super::*;

/// A walker at (0, 0) and two stops: (3, 4), five metres off, and (3, 0).
/// `more` adds entities.
fn walk(more: &str) -> Session {
    let scene = format!(
        r#"
[scene]
name = "walk"
systems = ["stroll"]

[ground]
size = [8, 8]

[[entity]]
name = "ann"
prefab = "walker"
at = [0, 0]
props = {{ speed = 1.0, next = 1, stops = 2, passed = -1 }}

[[entity]]
name = "a"
prefab = "stop"
at = [3, 4]
props = {{ order = 1 }}

[[entity]]
name = "b"
prefab = "stop"
at = [3, 0]
props = {{ order = 2 }}
{more}
"#
    );
    TestWorld::new(&scene).prefabs_from(env!("CARGO_MANIFEST_DIR")).start(game())
}

fn find(s: &Session, name: &str) -> EntityId {
    s.world.find(name).unwrap_or_else(|| panic!("no entity `{name}`"))
}

fn free(s: &Session, id: EntityId) -> rwgpuengine::Free {
    s.world.get(id).and_then(|e| e.free).expect("a free thing")
}

fn said(s: &Session, id: EntityId, word: &str) -> usize {
    s.world.events.all().iter().filter(|e| e.entity == Some(id) && e.signal.as_deref() == Some(word)).count()
}

#[test]
fn a_walker_steps_its_speed_toward_the_next_stop_and_faces_it() {
    let mut s = walk("");
    let ann = find(&s, "ann");
    call(&Stroll, &mut s.world);
    let f = free(&s, ann);
    // One metre along the 3-4-5 line: exact.
    assert_eq!([f.at[0], f.at[1]], [0.6000000000000001, 0.8]);
    assert_eq!(f.heading, atan2_deg(4.0, 3.0));
    assert!((f.heading - 53.13010235415598).abs() < 1e-12);
    assert_eq!(said(&s, ann, "arrives"), 0);
}

#[test]
fn on_the_stop_it_arrives_and_goes_on_to_the_next_then_round_again() {
    let mut s = walk("");
    let ann = find(&s, "ann");
    for _ in 0..5 {
        call(&Stroll, &mut s.world);
    }
    assert_eq!([free(&s, ann).at[0], free(&s, ann).at[1]], [3.0, 4.0], "on stop 1");
    assert_eq!(said(&s, ann, "arrives"), 1);
    assert_eq!(s.world.get(ann).unwrap().props.get("next"), Some(&PropValue::Int(2)));
    for _ in 0..4 {
        call(&Stroll, &mut s.world);
    }
    assert_eq!([free(&s, ann).at[0], free(&s, ann).at[1]], [3.0, 0.0], "on stop 2");
    assert_eq!(free(&s, ann).heading, -90.0, "it walked straight along -y: exactly");
    assert_eq!(s.world.get(ann).unwrap().props.get("next"), Some(&PropValue::Int(1)), "round to stop 1");
}

#[test]
fn it_says_once_that_it_passes_a_landmark_within_reach() {
    // A boulder on cell (1, 2): its cell's edge is 0.5 metres from its middle.
    let mut s = walk("\n[[entity]]\nname = \"rock\"\nprefab = \"boulder\"\npos = [1, 2]\n");
    let (ann, rock) = (find(&s, "ann"), find(&s, "rock"));
    call(&Stroll, &mut s.world); // at (0.6, 0.8): 1.2 m from the rock's cell, too far
    assert_eq!(said(&s, ann, "passes"), 0);
    call(&Stroll, &mut s.world); // at (1.2, 1.6): inside its cell's reach
    assert_eq!(said(&s, ann, "passes"), 1);
    let e = s.world.events.all().iter().find(|e| e.signal.as_deref() == Some("passes")).unwrap();
    assert_eq!(e.other, Some(rock));
    call(&Stroll, &mut s.world); // still near: said once
    assert_eq!(said(&s, ann, "passes"), 1);
}

#[test]
fn a_walk_is_the_same_every_time() {
    let run = || {
        let mut s = walk("\n[[entity]]\nprefab = \"tree\"\npos = [2, 3]\n");
        rwgpuengine::testing::steps(&mut s, 50);
        s.world.state_hash()
    };
    assert_eq!(run(), run());
}
