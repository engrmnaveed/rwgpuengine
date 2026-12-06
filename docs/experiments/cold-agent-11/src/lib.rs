//! A forest fire (AGENTS.md, "Game code in Rust"). The data holds the forest, the
//! firebreak and the counts on screen; this code holds the fire, which no data rule
//! can say: a tap lights a tree, and a fire ages, spreads by chance and burns out.
//!
//! A tree is one of three prefabs, as it stands: `tree` (standing), `fire` (burning)
//! and `ash` (burnt out). Looks are fixed per entity, so a tree that changes is
//! switched off and the next one is spawned on its cell; the HUD's `counts` count
//! the enabled copies of each.

use rwgpuengine::{Game, Phase, Step, System};

/// A standing tree.
pub const TREE: &str = "tree";
/// A burning tree: its prop `age` counts the steps it has burned.
pub const FIRE: &str = "fire";
/// A burnt-out tree.
pub const ASH: &str = "ash";

/// Steps a tree burns before it is burnt out.
pub const BURN_STEPS: i64 = 40;
/// While it burns, a fire tries to light its neighbours every this many steps.
pub const SPREAD_EVERY: i64 = 10;
/// A standing neighbour catches fire when `random(CHANCE_OF) == 0`: one in two.
pub const CHANCE_OF: u32 = 2;
/// The cells beside a tree: up, down, left, right (no diagonals).
pub const BESIDE: [[i32; 2]; 4] = [[0, -1], [0, 1], [-1, 0], [1, 0]];

/// Sets the standing tree `tree` on fire: the tree is switched off and a fire
/// takes its cell, with `age` 0. Returns the fire, or `None` if it could not be
/// placed (said as `unlit`, with the reason).
fn ignite(world: &mut Step, tree: u32) -> Option<u32> {
    let cell = world.cell(tree);
    world.enable(tree, false);
    match world.spawn(FIRE, cell) {
        Ok(fire) => Some(fire),
        Err(refusal) => {
            world.enable(tree, true);
            world.say_with(tree, None, "unlit", move |_| refusal.why);
            None
        }
    }
}

/// A tap on a standing tree sets it on fire. A tap on a fire, on ash or on the
/// ground does nothing.
pub struct Ignite;

impl System for Ignite {
    const NAME: &'static str = "ignite";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, world: &mut Step) {
        let hits: Vec<u32> = world
            .input()
            .taps
            .iter()
            .filter_map(|tap| tap.hit)
            .collect();
        for id in hits {
            let standing = world.enabled(id) && world.entity(id).prefab.as_deref() == Some(TREE);
            if standing && let Some(fire) = ignite(world, id) {
                world.say_with(id, Some(fire), "lit", |_| "tapped: it burns".to_string());
            }
        }
    }
}

/// Every fire burns one step more. At 10, 20 and 30 steps each standing tree
/// beside it (up, down, left, right) catches fire with a chance of one in two
/// (`catches`, or `spared`); at 40 it is burnt out and ash takes its cell
/// (`burns_out`). A tree lit in this step starts burning in the next one.
///
/// It runs before `ignite` in the same phase, so a fire lit by a tap is not aged
/// in the step it was lit, as a fire lit by a neighbour is not: both are 0 at the
/// end of that step.
pub struct Burn;

impl System for Burn {
    const NAME: &'static str = "burn";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, world: &mut Step) {
        // The fires burning as the step starts, in id order: the ones lit below wait.
        for fire in world.with(FIRE) {
            let age = world.int(fire, "age").unwrap_or(0) + 1;
            world.set(fire, "age", age);
            let [x, y] = world.cell(fire);
            if age >= BURN_STEPS {
                world.enable(fire, false);
                match world.spawn(ASH, [x, y]) {
                    Ok(ash) => world.say_with(fire, Some(ash), "burns_out", move |_| {
                        format!("burnt out after {age} steps")
                    }),
                    Err(refusal) => world.say_with(fire, None, "no_ash", move |_| refusal.why),
                }
                continue;
            }
            if age % SPREAD_EVERY != 0 {
                continue;
            }
            for [dx, dy] in BESIDE {
                let cell = [x + dx, y + dy];
                if !world.inside(cell) {
                    continue;
                }
                let Some(tree) = world.copy_on(cell, &[TREE]) else {
                    continue;
                };
                if world.random(CHANCE_OF) == 0 {
                    if ignite(world, tree).is_some() {
                        world.say_with(tree, Some(fire), "catches", move |_| {
                            format!("caught from a fire {age} steps old")
                        });
                    }
                } else {
                    world.say_with(tree, Some(fire), "spared", move |_| {
                        format!("spared by a fire {age} steps old")
                    });
                }
            }
        }
    }
}

/// The game's code: `burn` before `ignite`, both after input.
pub fn game() -> Game {
    Game::new(env!("CARGO_PKG_NAME"))
        .spawns(&[FIRE, ASH])
        .system(Burn)
        .system(Ignite)
}

// The game's web module (wasm32) runs this game's code.
rwgpuengine::web_module!(game);

#[cfg(test)]
mod tests {
    use super::*;
    use rwgpuengine::testing::{TestWorld, call};
    use rwgpuengine::{EventKind, InputFrame, Session, Tap};

    /// A small world from text: the project's own prefabs, this game's code.
    fn world(body: &str) -> Session {
        seeded(body, 1)
    }

    /// The same, with the world's generator started from `seed`.
    fn seeded(body: &str, seed: u64) -> Session {
        let scene = format!(
            "[scene]\nname = \"test\"\nseed = {seed}\nsystems = [\"burn\", \"ignite\"]\n\n{body}"
        );
        TestWorld::new(&scene)
            .prefabs_from(env!("CARGO_MANIFEST_DIR"))
            .start(game())
    }

    /// The enabled copy of `prefab` on `cell`, if there is one.
    fn on(s: &Session, prefab: &str, cell: [i32; 2]) -> Option<u32> {
        s.world
            .enabled_copies(prefab)
            .into_iter()
            .find(|&id| s.world.get(id).unwrap().cell() == cell)
    }

    /// How many `custom` events said `word`.
    fn said(s: &Session, word: &str) -> usize {
        let log = s.world.events.all();
        log.iter()
            .filter(|e| e.kind == EventKind::Custom && e.signal.as_deref() == Some(word))
            .count()
    }

    /// The rolls for neighbours so far: each standing neighbour of a fire at a tenth
    /// either catches or is spared.
    fn rolls(s: &Session) -> usize {
        said(s, "catches") + said(s, "spared")
    }

    /// Calls `burn` once, as step `frame` would.
    fn burn_once(s: &mut Session) {
        call(&Burn, &mut s.world);
        s.world.frame += 1;
    }

    fn age(s: &Session, fire: u32) -> i64 {
        match s.world.get(fire).unwrap().props.get("age") {
            Some(rwgpuengine::PropValue::Int(n)) => *n,
            other => panic!("fire has no integer age: {other:?}"),
        }
    }

    fn tap_on(id: Option<u32>, ground: Option<[i32; 2]>) -> Tap {
        Tap {
            hit: id,
            ground,
            ..Tap::default()
        }
    }

    #[test]
    fn a_tap_on_a_standing_tree_sets_it_on_fire() {
        let mut s = world(
            "[ground]\nsize = [3, 1]\n\n[[entity]]\nname = \"oak\"\nprefab = \"tree\"\npos = [1, 0]\n",
        );
        let oak = s.world.find("oak").unwrap();
        let input = InputFrame {
            taps: vec![tap_on(Some(oak), None)],
            ..InputFrame::default()
        };
        rwgpuengine::Step::run(&Ignite, &mut s.world, &input);
        assert!(
            !s.world.get(oak).unwrap().enabled,
            "the tree is no longer standing"
        );
        let fire = on(&s, FIRE, [1, 0]).expect("a fire on the tree's cell");
        assert_eq!(
            age(&s, fire),
            0,
            "lit in this step: it has burned no step yet"
        );
        assert_eq!(said(&s, "lit"), 1);
    }

    #[test]
    fn a_tap_on_fire_ash_or_the_ground_lights_nothing() {
        let mut s = world(
            "[ground]\nsize = [4, 1]\n\n\
             [[entity]]\nname = \"f\"\nprefab = \"fire\"\npos = [0, 0]\n\n\
             [[entity]]\nname = \"a\"\nprefab = \"ash\"\npos = [1, 0]\n\n\
             [[entity]]\nname = \"oak\"\nprefab = \"tree\"\npos = [3, 0]\n",
        );
        let (f, a) = (s.world.find("f").unwrap(), s.world.find("a").unwrap());
        let taps = vec![
            tap_on(Some(f), None),
            tap_on(Some(a), None),
            tap_on(None, Some([2, 0])),
        ];
        rwgpuengine::Step::run(
            &Ignite,
            &mut s.world,
            &InputFrame {
                taps,
                ..InputFrame::default()
            },
        );
        assert_eq!(s.world.enabled_copies(FIRE), vec![f], "no new fire");
        assert!(on(&s, ASH, [1, 0]).is_some(), "the ash stays ash");
        assert!(
            on(&s, TREE, [3, 0]).is_some(),
            "the tree no one tapped stands"
        );
        assert_eq!(said(&s, "lit"), 0);
    }

    #[test]
    fn a_fire_burns_40_steps_then_is_ash() {
        let mut s = world(
            "[ground]\nsize = [3, 3]\n\n[[entity]]\nname = \"f\"\nprefab = \"fire\"\npos = [1, 1]\n",
        );
        let f = s.world.find("f").unwrap();
        for step in 1..40 {
            // the rule's numbers, written out: 40 steps
            burn_once(&mut s);
            assert_eq!(age(&s, f), step);
            assert!(
                s.world.get(f).unwrap().enabled,
                "still burning after {step} steps"
            );
            assert!(on(&s, ASH, [1, 1]).is_none());
        }
        burn_once(&mut s);
        assert!(!s.world.get(f).unwrap().enabled, "burnt out after 40 steps");
        assert!(on(&s, ASH, [1, 1]).is_some(), "ash on its cell");
        assert_eq!(said(&s, "burns_out"), 1);
        for _ in 0..50 {
            burn_once(&mut s);
        }
        assert_eq!(
            s.world.enabled_copies(ASH).len(),
            1,
            "ash stays ash, and nothing else burns out"
        );
        assert_eq!(said(&s, "burns_out"), 1);
    }

    #[test]
    fn a_fire_rolls_for_its_standing_neighbours_at_10_20_and_30_steps_only() {
        // A plus: the fire in the middle, a tree on each side, nothing else on the
        // ground, so only the middle fire ever has a standing tree beside it.
        let mut s = world(
            "[ground]\nsize = [5, 5]\n\n\
             [[entity]]\nname = \"f\"\nprefab = \"fire\"\npos = [2, 2]\n\n\
             [[entity]]\nprefab = \"tree\"\ncells = [[2, 1], [2, 3], [1, 2], [3, 2]]\n",
        );
        let standing = |s: &Session| s.world.enabled_copies(TREE).len();
        let mut before = 0;
        for step in 1..=40 {
            let trees = standing(&s);
            burn_once(&mut s);
            let now = rolls(&s);
            if [10, 20, 30].contains(&step) {
                assert_eq!(
                    now - before,
                    trees,
                    "step {step}: one roll for each standing tree beside it"
                );
            } else {
                assert_eq!(
                    now, before,
                    "step {step}: no roll between the tenths, nor as it burns out"
                );
            }
            before = now;
        }
        assert_eq!(
            said(&s, "catches") + standing(&s),
            4,
            "every tree caught or still stands"
        );
        assert_eq!(
            s.world.enabled_copies(FIRE).len(),
            said(&s, "catches"),
            "a fire for each tree that caught"
        );
    }

    #[test]
    fn a_standing_neighbour_catches_with_a_chance_of_one_in_two() {
        // 100 fires about to reach 10 steps, each with one tree beside it (below);
        // the trees beside each other are trees, not fires, so each tree gets one roll.
        // Five seeds: 500 rolls in all.
        let row = |y: i32| {
            (0..100)
                .map(|x| format!("[{x}, {y}]"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut caught = 0;
        for seed in 1..=5 {
            let mut s = seeded(
                &format!(
                    "[ground]\nsize = [100, 2]\n\n\
                 [[entity]]\nprefab = \"fire\"\ncells = [{}]\nprops = {{ age = 9 }}\n\n\
                 [[entity]]\nprefab = \"tree\"\ncells = [{}]\n",
                    row(0),
                    row(1)
                ),
                seed,
            );
            burn_once(&mut s);
            let lit = (0..100).filter(|&x| on(&s, FIRE, [x, 1]).is_some()).count();
            assert!((30..=70).contains(&lit), "seed {seed}: {lit} of 100 caught");
            assert_eq!(lit + s.world.enabled_copies(TREE).len(), 100);
            caught += lit;
        }
        assert!(
            (200..=300).contains(&caught),
            "{caught} of 500 caught: about one in two"
        );
    }

    #[test]
    fn only_trees_up_down_left_or_right_catch() {
        // Trees only on the diagonals of the fire: no roll at all, in its whole life.
        let mut s = world(
            "[ground]\nsize = [3, 3]\n\n\
             [[entity]]\nname = \"f\"\nprefab = \"fire\"\npos = [1, 1]\n\n\
             [[entity]]\nprefab = \"tree\"\ncells = [[0, 0], [2, 0], [0, 2], [2, 2]]\n",
        );
        for _ in 0..40 {
            burn_once(&mut s);
        }
        assert_eq!(rolls(&s), 0);
        assert_eq!(
            s.world.enabled_copies(TREE).len(),
            4,
            "every diagonal tree stands"
        );
        assert!(on(&s, ASH, [1, 1]).is_some());
    }

    #[test]
    fn fire_never_crosses_the_firebreak() {
        // A row of fires beside a lane two cells wide, trees across it, for the whole
        // life of the fires and long after.
        let mut s = world(
            "[ground]\nmap = [\"gg==gg\", \"gg==gg\", \"gg==gg\"]\n\n\
             [[terrain]]\nchar = \"g\"\nname = \"forest\"\n\n\
             [[terrain]]\nchar = \"=\"\nname = \"firebreak\"\nbuild = false\n\n\
             [[entity]]\nprefab = \"fire\"\ncells = [[1, 0], [1, 1], [1, 2]]\n\n\
             [[entity]]\nprefab = \"tree\"\ncells = [[0, 0], [0, 1], [0, 2], [4, 0], [4, 1], [4, 2], [5, 0], [5, 1], [5, 2]]\n",
        );
        for _ in 0..200 {
            burn_once(&mut s);
        }
        for cell in [[4, 0], [4, 1], [4, 2], [5, 0], [5, 1], [5, 2]] {
            assert!(
                on(&s, TREE, cell).is_some(),
                "{cell:?} across the firebreak stands"
            );
        }
        for cell in [[2, 0], [2, 1], [2, 2], [3, 0], [3, 1], [3, 2]] {
            assert!(
                on(&s, FIRE, cell).is_none() && on(&s, ASH, cell).is_none(),
                "{cell:?} on the lane: nothing"
            );
        }
        assert!(
            said(&s, "catches") > 0,
            "the fire did spread on its own side"
        );
        assert_eq!(s.world.enabled_copies(FIRE).len(), 0, "and burnt out");
    }

    #[test]
    fn burning_and_burnt_trees_do_not_catch_again() {
        let mut s = world(
            "[ground]\nsize = [3, 1]\n\n\
             [[entity]]\nprefab = \"ash\"\npos = [0, 0]\n\n\
             [[entity]]\nname = \"f\"\nprefab = \"fire\"\npos = [1, 0]\nprops = { age = 9 }\n\n\
             [[entity]]\nname = \"young\"\nprefab = \"fire\"\npos = [2, 0]\n",
        );
        burn_once(&mut s);
        assert_eq!(rolls(&s), 0, "nothing standing beside the fire at 10 steps");
        assert_eq!(
            s.world.enabled_copies(FIRE).len(),
            2,
            "no second fire on a burning tree"
        );
        assert_eq!(
            s.world.enabled_copies(ASH).len(),
            1,
            "the ash is still the only ash"
        );
    }
}
