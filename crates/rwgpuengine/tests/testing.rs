//! `rwgpuengine::testing`: a system that reads input, called with a tap.

use rwgpuengine::testing::{TestWorld, call, call_with, tap_ground, tap_on};
use rwgpuengine::{Game, Phase, Step, System};

/// A tapped `lamp` is switched off; a tap on the ground says where.
struct Switch;

impl System for Switch {
    const NAME: &'static str = "switch";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, world: &mut Step) {
        let taps = world.input().taps.clone();
        for tap in taps {
            match (tap.hit, tap.ground) {
                (Some(id), _) => world.enable(id, false),
                (None, Some(cell)) => {
                    let lamp = world.find("lamp").unwrap_or(0);
                    world.set(lamp, "last", i64::from(cell[0]));
                }
                _ => {}
            }
        }
    }
}

#[test]
fn a_system_that_reads_taps_is_called_with_one() {
    let scene = "[scene]\nname = \"t\"\nsystems = [\"switch\"]\n\n[ground]\nsize = [4, 4]\n\n[[entity]]\nname = \"lamp\"\npos = [1, 1]\nsprite = {}\nprops = { last = -1 }\n";
    let mut s = TestWorld::new(scene).start(Game::new("t").system(Switch));
    let lamp = s.world.find("lamp").unwrap();
    call(&Switch, &mut s.world);
    assert!(s.world.get(lamp).unwrap().enabled, "no input, no change");
    call_with(&Switch, &mut s.world, &tap_ground([3, 2]));
    assert_eq!(s.world.get(lamp).unwrap().props.get("last"), Some(&rwgpuengine::PropValue::Int(3)));
    call_with(&Switch, &mut s.world, &tap_on(lamp));
    assert!(!s.world.get(lamp).unwrap().enabled, "the tapped lamp is off");
}
