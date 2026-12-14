//! Unit and randomized-edit tests for the city road graph (piece E8.1, ADR 0046).

use std::collections::BTreeMap;

use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{SceneLoader, Vfs};

use crate::{InputFrame, LaneKey, NoSystems, ROAD_DIRS, RoadGraph, World};

fn load_world(scene: &str, prefabs: &[(&str, &str)], seed: u64) -> World {
    let mut vfs = Vfs::new();
    vfs.insert("scenes/main.toml", scene);
    for &(name, text) in prefabs {
        vfs.insert(format!("prefabs/{name}.toml"), text);
    }
    let mut loader = SceneLoader::new(&vfs);
    let def = loader.load_scene("scenes/main.toml").unwrap_or_else(|| panic!("scene failed: {:?}", loader.diags));
    World::new(&def, seed)
}

#[test]
fn straight_crossing_t_bend_dead_end_and_isolated_derive_exact_graph() {
    // Ground 10 x 10, cell = 8 m:
    //   Component 1:
    //     Horizontal road y = 2, x = 1..=5 (crosses vertical at (3, 2))
    //     Vertical road x = 3, y = 0..=4 (crosses horizontal at (3, 2), T at (3, 4))
    //     Branch from (3, 4) east to (5, 4) then south to (5, 6) (bend at (5, 4), dead end at (5, 6))
    //   Component 2:
    //     Isolated single road cell at (8, 8)
    let scene = r#"
[scene]
cell = 8.0

[ground]
size = [10, 10]

[[entity]]
prefab = "street"
cells = [
  [1, 2], [2, 2], [3, 2], [4, 2], [5, 2],
  [3, 0], [3, 1], [3, 3], [3, 4],
  [4, 4], [5, 4], [5, 5], [5, 6],
  [8, 8],
]
"#;
    let prefabs = [("street", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n")];
    let w = load_world(scene, &prefabs, 1);
    let net = w.network();

    assert_eq!(net.road_cells, 14);
    assert_eq!(net.cell_m, 8.0);
    // Nodes in (y, x) order:
    // 0: (3, 0) dead end
    // 1: (1, 2) dead end
    // 2: (3, 2) 4-way crossing (signal)
    // 3: (5, 2) dead end
    // 4: (3, 4) bend (only north (3,3) and east (4,4) -> degree 2, NOT signal!)
    // 5: (5, 4) bend (west (4,4) and south (5,5) -> degree 2)
    // 6: (5, 6) dead end
    // 7: (8, 8) isolated (degree 0)
    let expected_cells = [[3, 0], [1, 2], [3, 2], [5, 2], [3, 4], [5, 4], [5, 6], [8, 8]];
    let got_cells: Vec<[i32; 2]> = net.nodes.iter().map(|n| n.cell).collect();
    assert_eq!(got_cells, expected_cells);
    assert_eq!(net.edges.len(), 6);
    assert_eq!(net.lanes.len(), 12);
    assert_eq!(net.signal_count(), 1);
    assert!(net.nodes[2].signal);
    assert_eq!(net.component_count, 2);
    assert!(net.connected(0, 6));
    assert!(!net.connected(0, 7));

    // Check lane key lookup for every lane.
    for (lid, lane) in net.lanes.iter().enumerate() {
        assert_eq!(net.lane_by_key(lane.key), Some(lid as u32));
        assert_eq!(lane.speed_kmh, 50);
        assert_eq!(lane.length_m, f64::from(lane.cells) * 8.0);
        assert_eq!(lane.speed_mps, 50.0 / 3.6);
    }
    // Check node_at binary search for every node and non-node.
    for (nid, node) in net.nodes.iter().enumerate() {
        assert_eq!(net.node_at(node.cell), Some(nid as u32));
    }
    assert_eq!(net.node_at([2, 2]), None); // straight interior cell
    assert_eq!(net.node_at([0, 0]), None); // not a road
}

#[test]
fn speed_change_splits_straight_run_without_creating_spurious_nodes_at_crossings() {
    // Horizontal avenue (75 km/h) along y = 4, x = 0..=8.
    // Side street (50 km/h) runs south from (4, 4): (4, 5), (4, 6), (4, 7), (4, 8).
    // Straight eastbound road along y = 1: x = 0..=3 at 50 km/h, x = 4..=7 at 75 km/h.
    let scene = r#"
[scene]
cell = 8.0

[ground]
size = [10, 10]

[[entity]]
prefab = "avenue"
cells = [[0, 4], [1, 4], [2, 4], [3, 4], [4, 4], [5, 4], [6, 4], [7, 4], [8, 4]]

[[entity]]
prefab = "street"
cells = [[4, 5], [4, 6], [4, 7], [4, 8]]

[[entity]]
prefab = "street"
cells = [[0, 1], [1, 1], [2, 1], [3, 1]]

[[entity]]
prefab = "avenue"
cells = [[4, 1], [5, 1], [6, 1], [7, 1]]
"#;
    let prefabs = [
        ("street", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n"),
        ("avenue", "tile = { color = \"#333\" }\nroad = { speed = 75 }\n"),
    ];
    let w = load_world(scene, &prefabs, 1);
    let net = w.network();

    // Top line y = 1: nodes at (0, 1), (4, 1) (speed change), (7, 1).
    let n0 = net.node_at([0, 1]).expect("west end");
    let nm = net.node_at([4, 1]).expect("speed transition node");
    let n1 = net.node_at([7, 1]).expect("east end");
    assert_eq!(net.node_at([1, 1]), None);
    assert_eq!(net.node_at([3, 1]), None);
    assert_eq!(net.node_at([5, 1]), None);
    let e_slow = net.edges.iter().find(|e| (e.a, e.b) == (n0, nm)).expect("50 km/h half");
    let e_fast = net.edges.iter().find(|e| (e.a, e.b) == (nm, n1)).expect("75 km/h half");
    assert_eq!((e_slow.cells, e_slow.speed_kmh), (4, 50));
    assert_eq!((e_fast.cells, e_fast.speed_kmh), (3, 75));

    // T-crossing at (4, 4) (avenue 75 meeting street 50): NO spurious node at (4, 5)!
    let t_node = net.node_at([4, 4]).expect("T crossing");
    let south_end = net.node_at([4, 8]).expect("south end");
    assert!(net.nodes[t_node as usize].signal, "T crossing (degree 3) has a signal");
    assert_eq!(net.node_at([4, 5]), None, "cell beside avenue crossing must not become a node");
    let e_side = net.edges.iter().find(|e| (e.a, e.b) == (t_node, south_end)).expect("side street edge");
    assert_eq!((e_side.cells, e_side.speed_kmh), (4, 50));
    assert_eq!(net.max_speed_kmh, 75);
}

#[test]
fn dense_and_sparse_builders_agree_on_random_maps() {
    let mut rng = Rng::new(0x5EED_8101);
    for trial in 0..25 {
        let w = 12 + rng.below(10) as i32;
        let h = 12 + rng.below(10) as i32;
        let mut speeds = vec![0u16; (w * h) as usize];
        let mut sparse = BTreeMap::new();
        for y in 0..h {
            for x in 0..w {
                let roll = rng.below(100);
                let s = if roll < 42 {
                    0
                } else if roll < 80 {
                    50
                } else {
                    75
                };
                speeds[(y * w + x) as usize] = s;
                if s > 0 {
                    sparse.insert((y, x), s);
                }
            }
        }
        let dense = RoadGraph::from_grid(w, h, &speeds, 8.0);
        let from_sparse = RoadGraph::from_sparse_cells(&sparse, 8.0);
        assert_eq!(dense, from_sparse, "dense and sparse disagreed on trial {trial}");
        // Verify LaneKey ordering and bidirectional edge consistency.
        assert!(dense.lane_keys().windows(2).all(|pair| pair[0].0 < pair[1].0));
        for (eid, e) in dense.edges.iter().enumerate() {
            let ab = &dense.lanes[e.lane_ab as usize];
            let ba = &dense.lanes[e.lane_ba as usize];
            assert_eq!(ab.edge, eid as u32);
            assert_eq!(ba.edge, eid as u32);
            assert_eq!((ab.from, ab.to), (e.a, e.b));
            assert_eq!((ba.from, ba.to), (e.b, e.a));
            assert_eq!(ba.key.dir, (ab.key.dir + 2) % 4);
            let d = ROAD_DIRS[usize::from(ab.key.dir)];
            let pa = dense.nodes[e.a as usize].cell;
            let pb = dense.nodes[e.b as usize].cell;
            assert_eq!([pa[0] + d[0] * e.cells as i32, pa[1] + d[1] * e.cells as i32], pb);
        }
    }
}

#[test]
fn random_edits_in_checking_world_rebuild_equally_and_preserve_lane_keys() {
    // A 16 x 16 ground with a pool of road entities toggled, moved and re-sped across 180 steps.
    let mut scene = String::from("[scene]\ncell = 8.0\n\n[ground]\nsize = [16, 16]\n");
    // Lay a 4x4 grid of road lines spaced by 4 cells (x or y in {0, 4, 8, 12}).
    for y in 0..=12 {
        for x in 0..=12 {
            if x % 4 == 0 || y % 4 == 0 {
                let prefab = if x % 8 == 0 || y % 8 == 0 { "avenue" } else { "street" };
                scene.push_str(&format!("\n[[entity]]\nprefab = \"{prefab}\"\npos = [{x}, {y}]\n"));
            }
        }
    }
    let prefabs = [
        ("street", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n"),
        ("avenue", "tile = { color = \"#333\" }\nroad = { speed = 75 }\n"),
    ];
    let mut w = load_world(&scene, &prefabs, 42);
    assert!(w.check_against_scans(true));
    let initial_roads = w.entities.len() as u32;
    assert!(initial_roads > 80);

    // Record a stable lane key from a crossing that stays untouched.
    let anchor_key = LaneKey { start: [0, 0], dir: 0 };
    assert!(w.network().lane_by_key(anchor_key).is_some());

    let input = InputFrame::default();
    let mut rng = Rng::new(0xC171_ED17);
    let mut prev_version = w.network().version;

    for step in 0..180 {
        let mut changed = false;
        // Apply 1..=4 random road edits per step (leave cells [0, 0] and [1, 0] enabled as anchor).
        let edits = 1 + rng.below(4);
        for _ in 0..edits {
            let id = 2 + rng.below(initial_roads - 2);
            let op = rng.below(3);
            if let Some(mut e) = w.get_mut(id) {
                match op {
                    0 => {
                        e.enabled = !e.enabled;
                        changed = true;
                    }
                    1 => {
                        if let Some(r) = e.road.as_mut() {
                            r.speed = if r.speed == 50 { 75 } else { 50 };
                            changed = true;
                        }
                    }
                    _ => {
                        // Move within 13..=15 x 13..=15 spare strip or back.
                        let nx = 13 + rng.below(3) as i32;
                        let ny = 13 + rng.below(3) as i32;
                        if e.cell() != [nx, ny] {
                            e.pos[0] = nx as f32;
                            e.pos[1] = ny as f32;
                            changed = true;
                        }
                    }
                }
            }
        }
        // World::tick runs sync_network(), which in checking/debug mode compares against a full entity scan.
        w.tick(&input, &mut NoSystems);
        if changed {
            assert!(w.network().version > prev_version, "step {step} edited a road without rebuilding network");
            prev_version = w.network().version;
        }
        // Rebuilding a second time immediately must produce an identical graph and identical state hash.
        let h_before = w.state_hash();
        let before = w.network().clone();
        w.rebuild_index();
        assert_eq!(w.state_hash(), h_before, "derived index/network must not affect state_hash");
        assert_eq!(w.network(), &before);
        // Anchor lane leaving (0, 0) east still resolves by key across every edit!
        let anchor_lid = w.network().lane_by_key(anchor_key).expect("anchor lane survives edits");
        assert_eq!(w.network().lanes[anchor_lid as usize].key, anchor_key);
    }

    // A clean step with zero edits must NOT trigger a rebuild.
    let v_stable = w.network().version;
    w.tick(&input, &mut NoSystems);
    assert_eq!(w.network().version, v_stable);
}

#[test]
fn removing_bridge_splits_components_and_restoring_rejoins() {
    let scene = r#"
[scene]
cell = 8.0

[ground]
size = [10, 4]

[[entity]]
prefab = "street"
cells = [[0, 1], [1, 1], [2, 1], [4, 1], [5, 1], [6, 1]]

[[entity]]
name = "bridge"
prefab = "street"
pos = [3, 1]
"#;
    let prefabs = [("street", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n")];
    let mut w = load_world(scene, &prefabs, 1);
    let input = InputFrame::default();
    assert_eq!(w.network().component_count, 1);
    assert_eq!(w.network().edges.len(), 1);
    assert_eq!(w.network().edges[0].cells, 6);

    let bridge = w.find("bridge").unwrap();
    w.get_mut(bridge).unwrap().enabled = false;
    w.tick(&input, &mut NoSystems);
    assert_eq!(w.network().component_count, 2);
    assert_eq!(w.network().edges.len(), 2);
    let left = w.network().node_at([0, 1]).unwrap();
    let right = w.network().node_at([6, 1]).unwrap();
    assert!(!w.network().connected(left, right));

    w.get_mut(bridge).unwrap().enabled = true;
    w.tick(&input, &mut NoSystems);
    assert_eq!(w.network().component_count, 1);
    let left = w.network().node_at([0, 1]).unwrap();
    let right = w.network().node_at([6, 1]).unwrap();
    assert!(w.network().connected(left, right));
}

#[test]
fn unbounded_negative_road_cells_use_sparse_path_and_match_shifted_dense() {
    // No [ground]: negative coordinates force the sparse path.
    let scene = r#"
[scene]
cell = 8.0

[[entity]]
prefab = "street"
cells = [[-3, -2], [-2, -2], [-1, -2], [-2, -3], [-2, -1]]
"#;
    let prefabs = [("street", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n")];
    let w = load_world(scene, &prefabs, 1);
    let net = w.network();
    assert_eq!(net.road_cells, 5);
    assert_eq!(net.nodes.len(), 5);
    assert_eq!(net.edges.len(), 4);
    assert_eq!(net.signal_count(), 1);
    let center = net.node_at([-2, -2]).expect("crossing at (-2, -2)");
    assert!(net.nodes[center as usize].signal);
    assert_eq!(net.lane_by_key(LaneKey { start: [-2, -2], dir: 0 }), Some(net.nodes[center as usize].out_lanes()[0]));
}
