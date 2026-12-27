//! Test dispatch on the road graph without a camera or any HUD labels.
use super::*;
use rwgpuengine::{InputFrame, PropValue, Tap, World, testing::TestWorld};

struct Harbor {
    world: World,
    systems: Game,
}

impl Harbor {
    fn new() -> Self {
        let mut text = String::from(
            r#"
[scene]
systems = ["dispatch"]
cell = 8
[ground]
size = [25,17]
[[entity]]
name = "ledger"
[entity.props]
turn = 1
credits = 0
grain = 0
timber = 0
grain_queue = 0
timber_queue = 0
moving = 0
north = false
south = false
old = true
done = false
won = false
priority = ""
hint = ""
[[entity]]
name = "grain_truck"
at = [24,32,0.28]
props = { bridge = 0, via = "" }
[[entity]]
name = "timber_truck"
at = [24,96,0.28]
props = { bridge = 0, via = "" }
"#,
        );
        for button in ["send_grain", "send_timber", "build_north", "build_south", "again"] {
            text.push_str(&format!("[[entity]]\nname = \"{button}\"\n"));
        }
        for y in 4..=12 {
            for x in 3..=21 {
                let (p, enabled) = if [8, 16].contains(&x) || ([4, 12].contains(&y) && !(9..16).contains(&x)) {
                    ("road", true)
                } else if (9..16).contains(&x) && [4, 8, 12].contains(&y) {
                    (
                        match y {
                            4 => "north_link",
                            8 => "old_link",
                            _ => "south_link",
                        },
                        y == 8,
                    )
                } else {
                    continue;
                };
                text.push_str(&format!("[[entity]]\nprefab=\"{p}\"\npos=[{x},{y}]\nenabled={enabled}\n"));
            }
        }
        let mut scene = TestWorld::new(&text).template("city-builder");
        for name in ["road", "north_link", "old_link", "south_link"] {
            scene = scene.prefab(name, "tile={color=\"#345\"}\nroad={speed=50}\n");
        }
        let world = scene.start(game()).world;
        let mut systems = game();
        systems.select(&["dispatch".into()]).unwrap();
        Self { world, systems }
    }

    fn tap(&mut self, names: &[&str]) {
        let taps = names.iter().map(|n| Tap { hit: Some(self.world.find(n).unwrap()), ..Tap::default() }).collect();
        self.world.tick(&InputFrame { taps, ..Default::default() }, &mut self.systems);
    }

    fn idle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.tap(&[]);
        }
    }

    fn send(&mut self, button: &str) {
        self.tap(&[button]);
        self.idle(89);
        assert_eq!(self.value("moving"), 0);
    }

    fn value(&self, prop: &str) -> i64 {
        let PropValue::Int(n) = self.world.by_name("ledger").unwrap().props[prop] else { panic!() };
        n
    }

    fn flag(&self, prop: &str) -> bool {
        self.world.by_name("ledger").unwrap().props[prop] == PropValue::Bool(true)
    }

    fn bridges(&self) -> [i64; 2] {
        ["grain_truck", "timber_truck"]
            .map(|truck| self.world.by_name(truck).unwrap().props["bridge"].as_num().unwrap() as i64)
    }

    fn accounts(&self) -> [i64; 5] {
        ["grain", "timber", "grain_queue", "timber_queue", "credits"].map(|key| self.value(key))
    }
}

const G: &str = "send_grain";
const T: &str = "send_timber";

#[test]
fn both_bridge_orders_can_fill_both_contracts_exactly() {
    for [first, second] in [["build_north", "build_south"], ["build_south", "build_north"]] {
        let mut h = Harbor::new();
        for button in [T, T, G] {
            h.send(button);
        }
        assert_eq!(h.accounts(), [1, 2, 2, 1, 8]);
        h.tap(&[first, T]);
        assert_eq!(h.world.construction(), [0]);
        h.idle(1);
        assert_eq!(h.bridges(), if first == "build_north" { [4, 8] } else { [8, 12] });
        h.idle(88);
        assert_eq!(h.accounts(), [2, 3, 2, 1, 5]);
        assert!(!h.flag("old"));
        h.send(G);
        assert_eq!(h.accounts(), [3, 3, 2, 2, 7]);
        assert!(h.flag("old"));
        h.send(T);
        assert_eq!(h.accounts(), [4, 4, 2, 2, 12]);
        h.tap(&[second]);
        assert_eq!(h.world.construction(), [0]);
        for button in [G, G, T, G] {
            h.send(button);
        }
        assert!(h.flag("won") && h.flag("done"));
        assert_eq!(h.accounts(), [8, 8, 2, 2, 24]);
        h.tap(&[T, "build_north"]);
        assert_eq!(h.accounts(), [8, 8, 2, 2, 24]);
        h.tap(&["again"]);
        assert_eq!(h.accounts(), [0; 5]);
        assert_eq!(h.value("turn"), 1);
        assert!(h.flag("old") && !h.flag("north") && !h.flag("south"));
        assert_eq!(h.world.enabled_copies("old_link").len(), 7);
        assert!(h.world.enabled_copies("north_link").is_empty());
        assert!(h.world.enabled_copies("south_link").is_empty());
        h.send(G);
        assert_eq!(h.accounts(), [1, 0, 0, 1, 2]);
    }
}

#[test]
fn shared_slot_follows_priority_and_no_crossing_still_advances() {
    let mut h = Harbor::new();
    for (i, button) in [T, T, G, T, G, T, G, G, T, G].into_iter().enumerate() {
        let closed = matches!(i, 4 | 8);
        assert_ne!(h.flag("old"), closed);
        let before = h.value("credits");
        h.tap(&[button]);
        h.idle(1);
        let active = if closed {
            [0, 0]
        } else if button == G {
            [8, 0]
        } else {
            [0, 8]
        };
        assert_eq!(h.bridges(), active);
        h.idle(88);
        let pay = if closed {
            0
        } else if button == G {
            2
        } else {
            3
        };
        assert_eq!(h.value("credits"), before + pay);
    }
    assert_eq!(h.accounts(), [4, 4, 6, 6, 20]);
    assert!(h.flag("done") && !h.flag("won"));
}

#[test]
fn priority_only_decides_competition_between_two_reachable_routes() {
    let mut h = Harbor::new();
    // Break grain's approach, leaving the old bridge open to timber.
    let missing =
        h.world.enabled_copies("road").into_iter().find(|&id| h.world.get(id).unwrap().cell() == [5, 4]).unwrap();
    h.world.get_mut(missing).unwrap().enabled = false;
    h.send(G);
    assert_eq!(h.accounts(), [0, 1, 1, 0, 3]);
    h.world.get_mut(missing).unwrap().enabled = true;
    h.send(G);
    assert_eq!(h.accounts(), [1, 1, 1, 1, 5]);
}

#[test]
fn a_trip_moves_on_the_graph_and_settles_once_on_tick_ninety() {
    let mut h = Harbor::new();
    let position = |w: &World| w.by_name("grain_truck").unwrap().free.unwrap();
    let mut input = InputFrame::default();
    input.pressed.insert(Action::Up);
    h.world.tick(&input, &mut h.systems);
    assert_eq!(h.accounts(), [0, 0, 1, 1, 0]);
    assert_eq!(position(&h.world).at, [24., 32., 0.28]);
    h.idle(22);
    let p = position(&h.world);
    assert_eq!(p.at[0], 64.);
    assert_eq!(p.heading, 90.);
    assert!(p.at[1] > 32. && p.at[1] < 64.);
    h.idle(22);
    let p = position(&h.world);
    assert_eq!(p.at[1], 64.);
    assert_eq!(p.heading, 0.);
    assert!(p.at[0] > 88. && p.at[0] < 96.);
    h.tap(&[T, "again", "build_south"]);
    h.idle(43);
    assert_eq!(h.accounts(), [0, 0, 1, 1, 0]);
    assert_eq!(h.value("moving"), 1);
    h.tap(&[T]);
    assert_eq!(position(&h.world).at, [168., 32., 0.28]);
    assert_eq!(h.accounts(), [1, 0, 0, 1, 2]);
    h.idle(120);
    assert_eq!(h.accounts(), [1, 0, 0, 1, 2]);
}

#[test]
fn refusals_are_free_and_replaying_without_a_bridge_preserves_later_purchases() {
    for suppress in [false, true] {
        let mut h = Harbor::new();
        h.tap(&["build_south"]);
        assert!(h.world.construction().is_empty());
        assert_eq!(h.value("credits"), 0);
        for button in [T, T, G] {
            h.send(button);
        }
        if suppress {
            h.world.skip_construction(&[0]);
        }
        h.tap(&["build_north"]);
        assert_eq!(h.world.construction().len(), usize::from(!suppress));
        h.send(G);
        h.send(G);
        h.send(G);
        h.tap(&["build_south"]);
        assert_eq!(h.world.construction(), [0]);
        assert_eq!(h.flag("north"), !suppress);
        assert!(h.flag("south"));
        let before = h.value("credits");
        h.tap(&["build_south"]);
        assert!(h.world.construction().is_empty());
        assert_eq!(h.value("credits"), before);
    }
}
