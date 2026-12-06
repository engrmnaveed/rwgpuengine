//! Free things (ADR 0035): places off the grid, the index as the broad
//! phase, and "who is near" held to the scan on random worlds.

use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{SceneLoader, Vfs};

use crate::input::InputFrame;
use crate::world::{NoSystems, World};

fn world(scene: &str) -> World {
    let mut vfs = Vfs::new();
    vfs.insert("scenes/main.toml", scene);
    let mut loader = SceneLoader::new(&vfs);
    let def = loader.load_scene("scenes/main.toml").unwrap_or_else(|| panic!("{:#?}", loader.diags));
    World::new(&def, 1)
}

/// A ground of `size` cells of `cell` metres, things on cells, and free
/// walkers of several radii.
fn mixed(size: i32, cell: f64, walkers: usize, rng: &mut Rng) -> World {
    let mut s = format!("[scene]\nname = \"mixed\"\ncell = {cell}\n\n[ground]\nsize = [{size}, {size}]\n\n");
    for i in 0..size * size / 5 {
        let (x, y) = (rng.below(size as u32), rng.below(size as u32));
        let footprint = if i % 4 == 0 { "\nfootprint = [2, 3]" } else { "" };
        s.push_str(&format!("[[entity]]\npos = [{x}, {y}]\nblock = {{}}{footprint}\n\n"));
    }
    // A thing with only props: in no cell, near nothing.
    s.push_str("[[entity]]\nname = \"data\"\npos = [1, 1]\nprops = { n = 1 }\n\n");
    for _ in 0..walkers {
        let at =
            [rng.below(size as u32 * 100) as f64 / 100.0 * cell, rng.below(size as u32 * 100) as f64 / 100.0 * cell];
        let radius = [0.0, 0.1, 0.25, 0.5, 1.3][rng.below(5) as usize] * cell;
        s.push_str(&format!("[[entity]]\nat = [{}, {}]\nradius = {radius}\nsprite = {{}}\n\n", at[0], at[1]));
    }
    world(&s)
}

#[test]
fn a_free_thing_stands_at_its_point_and_on_the_cells_its_body_touches() {
    let mut w = world(
        "[ground]\nsize = [8, 8]\n\n[[entity]]\nname = \"ann\"\nat = [2.5, 3.25]\nradius = 0.3\nheading = 30\nsprite = {}\n\n\
         [[entity]]\nname = \"rock\"\npos = [5, 3]\nblock = {}\nsolid = true\n",
    );
    let ann = w.find("ann").unwrap();
    let f = w.get(ann).unwrap().free.unwrap();
    assert_eq!((f.at, f.heading, f.radius), ([2.5, 3.25, 0.0], 30.0, 0.3));
    // Cell x spans x - 0.5 to x + 0.5 metres: 2.5 is on the edge of cells 2 and 3.
    assert_eq!(w.cell_at([2.5, 3.25]), [3, 3]);
    // It is near what is within reach of its body's edge, and blocks nothing.
    assert_eq!(w.near([2.5, 2.0], 0.95), Some(vec![ann]));
    assert_eq!(w.near([2.5, 2.0], 0.9), Some(vec![]));
    assert_eq!(w.near([4.0, 3.25], 0.5), Some(vec![w.find("rock").unwrap()]), "to the rock's cell's edge at 4.5");
    assert!(w.blocker_at([2, 3], 99).is_none() && w.taken_by([3, 3]).is_none(), "a free thing takes no cell");
    // Moved, it is entered where it is now, and the index follows.
    assert!(w.put_free(ann, [6.1, 6.2, 0.0]));
    assert_eq!(w.near([2.5, 3.25], 0.5), Some(vec![]));
    assert_eq!(w.near([6.0, 6.0], 0.1), Some(vec![ann]));
    w.verify_index().unwrap();
    assert!(!w.put_free(ann, [f64::NAN, 0.0, 0.0]) && !w.put_free(ann, [1e12, 0.0, 0.0]));
}

#[test]
fn who_is_near_is_what_a_scan_finds_on_random_worlds() {
    let mut rng = Rng::new(35);
    let mut asked = 0;
    for (size, cell) in [(12, 1.0), (20, 0.5), (9, 8.0), (16, 0.3)] {
        let mut w = mixed(size, cell, 40, &mut rng);
        assert!(w.check_against_scans(true));
        let walkers: Vec<u32> = w.entities.iter().filter(|e| e.free.is_some()).map(|e| e.id).collect();
        for step in 0..120 {
            // Move some walkers anywhere on the ground and a little past it.
            for &id in &walkers {
                if rng.below(3) == 0 {
                    let span = (size + 2) as u32 * 100;
                    let at = [
                        (rng.below(span) as f64 / 100.0 - 1.0) * cell,
                        (rng.below(span) as f64 / 100.0 - 1.0) * cell,
                        0.0,
                    ];
                    w.put_free(id, at);
                }
            }
            if step % 7 == 0 {
                let id = walkers[rng.below(walkers.len() as u32) as usize];
                w.get_mut(id).unwrap().enabled = step % 2 == 0;
            }
            // Ask (the check compares every answer with the scan's).
            for _ in 0..10 {
                let p = [
                    rng.below(size as u32 * 100) as f64 / 100.0 * cell,
                    rng.below(size as u32 * 100) as f64 / 100.0 * cell,
                ];
                let d = rng.below(400) as f64 / 100.0 * cell;
                w.near(p, d).expect("within the limit");
                asked += 1;
            }
            w.tick(&InputFrame::default(), &mut NoSystems);
            w.verify_index().unwrap();
        }
    }
    assert_eq!(asked, 4 * 120 * 10);
}

#[test]
fn the_questions_of_a_step_stop_at_their_limit() {
    let mut w = world("[ground]\nsize = [4, 4]\n\n[[entity]]\nat = [1, 1]\nsprite = {}\n");
    // 199 metres about a point on cells of one metre: 401 x 401 cells and one more all round.
    assert!(w.near([0.0, 0.0], 199.0).is_some());
    assert_eq!(w.near([0.0, 0.0], 199.0), None, "the second question passes the limit");
    assert_eq!(w.near([0.0, 0.0], 0.1), None, "and nothing more this step");
    let hit = &w.limits_hit()[0];
    assert_eq!(hit.limit.code.map(|c| c.code), Some("E0307"));
    w.tick(&InputFrame::default(), &mut NoSystems);
    assert!(w.near([1.0, 1.0], 0.1).is_some_and(|v| v.len() == 1), "the next step asks again");
}

#[test]
fn a_scene_without_free_things_hashes_as_before() {
    // `cell` only counts where it is not 1, and a free place only where there is one.
    let plain = world("[ground]\nsize = [4, 4]\n\n[[entity]]\npos = [1, 1]\nblock = {}\n");
    let one = world(
        "[scene]\nname = \"main\"\ncell = 1\n\n[ground]\nsize = [4, 4]\n\n[[entity]]\npos = [1, 1]\nblock = {}\n",
    );
    let two = world(
        "[scene]\nname = \"main\"\ncell = 2\n\n[ground]\nsize = [4, 4]\n\n[[entity]]\npos = [1, 1]\nblock = {}\n",
    );
    assert_eq!(plain.state_hash(), one.state_hash());
    assert_ne!(plain.state_hash(), two.state_hash());
}
