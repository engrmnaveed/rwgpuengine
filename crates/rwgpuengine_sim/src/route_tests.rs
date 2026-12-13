//! Tests for city A* routes, Dijkstra verification, per-step route budget + FIFO
//! queue, and `Step::route` / `Step::route_cost` (piece E8.2, ADR 0047).

use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{SceneLoader, Vfs};

use crate::{
    DEFAULT_ROUTES_PER_STEP, Game, InputFrame, NoSystems, Phase, RoadGraph, RouteOutcome, Router, Step, System, World,
    edge_cost,
};

fn city_grid(blocks: i32, seed: u64) -> RoadGraph {
    const PITCH: i32 = 8;
    let side = blocks * PITCH + 1;
    let mut speeds = vec![0u16; (side * side) as usize];
    for y in 0..side {
        let y_ave = y % (PITCH * 4) == 0;
        let y_road = y % PITCH == 0;
        for x in 0..side {
            let x_ave = x % (PITCH * 4) == 0;
            let x_road = x % PITCH == 0;
            if x_road || y_road {
                speeds[(y * side + x) as usize] = if x_ave || y_ave { 75 } else { 50 };
            }
        }
    }
    let mut rng = Rng::new(seed);
    for line in 0..=blocks {
        for seg in 0..blocks {
            for horizontal in [true, false] {
                if line % 4 == 0 || rng.below(10) != 0 {
                    continue;
                }
                for k in 1..PITCH {
                    let along = seg * PITCH + k;
                    let [x, y] = if horizontal { [along, line * PITCH] } else { [line * PITCH, along] };
                    speeds[(y * side + x) as usize] = 0;
                }
            }
        }
    }
    RoadGraph::from_grid(side, side, &speeds, 8.0)
}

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
fn astar_matches_dijkstra_on_1000_random_pairs() {
    let net = city_grid(24, 7);
    assert!(net.nodes.len() > 500, "expected > 500 nodes, got {}", net.nodes.len());

    // Pick 20 distinct goals and test 50 random starts against each (= 1,000 random pairs),
    // comparing A* (both full path and cost-only) against Dijkstra's exact shortest-path field.
    let mut rng = Rng::new(0xA57A_8200);
    let mut astar = Router::new();
    let mut dijkstra = Router::new();
    let mut field = Vec::new();
    let n_nodes = net.nodes.len() as u32;
    let mut pairs_checked = 0usize;
    let mut reachable = 0usize;

    for _ in 0..20 {
        let to = rng.below(n_nodes);
        dijkstra.dijkstra_field(&net, to, &mut field);
        for _ in 0..50 {
            let from = rng.below(n_nodes);
            let expected = (field[from as usize] != i64::MAX).then_some(field[from as usize]);

            let (outcome, _) = astar.route_nodes(&net, from, to, usize::MAX);
            assert_eq!(outcome.cost(), expected, "A* route cost disagreed with Dijkstra for {from} -> {to}");

            let cost_only = match astar.cost_nodes(&net, from, to, usize::MAX) {
                crate::PathResult::Found { cost, .. } => Some(cost),
                _ => None,
            };
            assert_eq!(cost_only, expected, "A* cost_nodes disagreed with Dijkstra for {from} -> {to}");

            if let RouteOutcome::Found(route) = outcome {
                reachable += 1;
                // Verify path continuity, sum of lane costs, and lane keys.
                let mut at = from;
                let mut sum_cost = 0i64;
                let mut sum_cells = 0u32;
                assert_eq!(route.lanes.len(), route.keys.len());
                for (&lid, &key) in route.lanes.iter().zip(&route.keys) {
                    let lane = &net.lanes[lid as usize];
                    assert_eq!(lane.from, at);
                    assert_eq!(lane.key, key);
                    assert_eq!(net.lane_by_key(key), Some(lid));
                    sum_cost += lane.travel_cost;
                    sum_cells += lane.cells;
                    at = lane.to;
                }
                assert_eq!(at, to);
                assert_eq!(sum_cost, route.cost);
                assert_eq!(sum_cells, route.cells);
                assert_eq!(route.distance_m, f64::from(sum_cells) * net.cell_m);
            }
            pairs_checked += 1;
        }
    }
    assert_eq!(pairs_checked, 1_000);
    assert!(reachable > 900, "expected mostly connected pairs, got {reachable}");
}

#[test]
fn faster_avenue_beats_direct_slow_street_and_step_route_exposes_it() {
    // Two ways from (0, 2) to (8, 2):
    //   Direct slow street (30 km/h): y = 2, x = 0..=8 -> 8 cells * (3_600_000 / 30) = 960_000.
    //   North avenue detour (90 km/h): (0,2)->(0,0)->(8,0)->(8,2) -> 12 cells * (3_600_000 / 90) = 480_000!
    let mut scene = String::from(
        "[scene]\ncell = 8.0\nsystems = [\"probe\"]\n\n[ground]\nsize = [10, 5]\n\n\
         [[entity]]\nname = \"hud\"\nprops = { cost = 0, lanes = 0, same_cost = false }\n",
    );
    // Slow direct street along y = 2, x = 1..=7
    for x in 1..=7 {
        scene.push_str(&format!("\n[[entity]]\nprefab = \"slow\"\npos = [{x}, 2]\n"));
    }
    // Fast avenue U-detour: (0,2),(0,1),(0,0)..(8,0),(8,1),(8,2)
    for [x, y] in
        [[0, 2], [0, 1], [0, 0], [1, 0], [2, 0], [3, 0], [4, 0], [5, 0], [6, 0], [7, 0], [8, 0], [8, 1], [8, 2]]
    {
        scene.push_str(&format!("\n[[entity]]\nprefab = \"fast\"\npos = [{x}, {y}]\n"));
    }
    let prefabs = [
        ("slow", "tile = { color = \"#666\" }\nroad = { speed = 30 }\n"),
        ("fast", "tile = { color = \"#222\" }\nroad = { speed = 90 }\n"),
    ];

    struct Probe;
    impl System for Probe {
        const NAME: &'static str = "probe";
        const RUNS: Phase = Phase::AfterInput;
        fn step(&self, s: &mut Step) {
            let hud = s.find("hud").unwrap();
            let cost_only = s.route_cost([0, 2], [8, 2]).unwrap();
            match s.route([0, 2], [8, 2]) {
                RouteOutcome::Found(r) => {
                    s.set(hud, "cost", r.cost);
                    s.set(hud, "lanes", r.lanes.len() as i64);
                    s.set(hud, "same_cost", r.cost == cost_only);
                }
                other => panic!("expected route, got {other:?}"),
            }
        }
    }

    let mut w = load_world(&scene, &prefabs, 1);
    assert!(w.check_against_scans(true));
    let mut game = Game::new("probe").system(Probe);
    game.select(&["probe".into()]).unwrap();
    game.start(&mut w);
    w.tick(&InputFrame::default(), &mut game);

    let hud = w.by_name("hud").unwrap();
    let expected_cost = edge_cost(12, 90);
    assert_eq!(hud.props.get("cost"), Some(&rwgpuengine_data::PropValue::Int(expected_cost)));
    assert_eq!(hud.props.get("lanes"), Some(&rwgpuengine_data::PropValue::Int(3)));
    assert_eq!(hud.props.get("same_cost"), Some(&rwgpuengine_data::PropValue::Bool(true)));
}

#[test]
fn route_queue_serves_budget_per_step_in_fifo_order_without_error() {
    let mut scene = String::from("[scene]\ncell = 8.0\n\n[ground]\nsize = [18, 18]\n");
    for y in 0..=16 {
        for x in 0..=16 {
            if x % 4 == 0 || y % 4 == 0 {
                scene.push_str(&format!("\n[[entity]]\nprefab = \"street\"\npos = [{x}, {y}]\n"));
            }
        }
    }
    let prefabs = [("street", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n")];
    let mut w1 = load_world(&scene, &prefabs, 7);
    let mut w2 = load_world(&scene, &prefabs, 7);
    assert_eq!(w1.route_budget(), DEFAULT_ROUTES_PER_STEP);

    // Queue 40 requests: default budget 16 -> 16 on step 1, 16 on step 2, 8 on step 3.
    let mut tickets1 = Vec::new();
    let mut tickets2 = Vec::new();
    for i in 0..40i32 {
        let from = [(i % 5) * 4, ((i / 5) % 5) * 4];
        let to = [((i + 2) % 5) * 4, ((i / 5 + 3) % 5) * 4];
        tickets1.push(w1.request_route(from, to));
        tickets2.push(w2.request_route(from, to));
    }
    assert_eq!(w1.route_queue_len(), 40);
    assert_eq!(w1.state_hash(), w2.state_hash());

    let input = InputFrame::default();
    // Step 1: 16 solved, 24 waiting, NO error / NO limit hit.
    w1.tick(&input, &mut NoSystems);
    w2.tick(&input, &mut NoSystems);
    assert_eq!(w1.route_queue_len(), 24);
    assert!(w1.limits_hit().is_empty(), "reaching the per-step route budget must not be a limit error");
    assert_eq!(w1.state_hash(), w2.state_hash());
    for t in &tickets1[..16] {
        assert!(matches!(w1.take_route(*t), Some(RouteOutcome::Found(_))));
    }
    for t in &tickets2[..16] {
        assert!(matches!(w2.take_route(*t), Some(RouteOutcome::Found(_))));
    }
    // Ticket 17 is still waiting.
    assert!(w1.take_route(tickets1[16]).is_none());

    // Step 2: next 16 solved, 8 waiting.
    w1.tick(&input, &mut NoSystems);
    w2.tick(&input, &mut NoSystems);
    assert_eq!(w1.route_queue_len(), 8);
    assert_eq!(w1.state_hash(), w2.state_hash());
    for t in &tickets1[16..32] {
        assert!(matches!(w1.take_route(*t), Some(RouteOutcome::Found(_))));
    }
    for t in &tickets2[16..32] {
        assert!(matches!(w2.take_route(*t), Some(RouteOutcome::Found(_))));
    }

    // Step 3: last 8 solved, 0 waiting.
    w1.tick(&input, &mut NoSystems);
    w2.tick(&input, &mut NoSystems);
    assert_eq!(w1.route_queue_len(), 0);
    assert_eq!(w1.state_hash(), w2.state_hash());
    for t in &tickets1[32..] {
        assert!(matches!(w1.take_route(*t), Some(RouteOutcome::Found(_))));
    }
    for t in &tickets2[32..] {
        assert!(matches!(w2.take_route(*t), Some(RouteOutcome::Found(_))));
    }
    assert!(w1.limits_hit().is_empty());
}

#[test]
fn route_resolves_interior_straight_cells_and_adjacent_lot_cells() {
    let scene = r#"
[scene]
cell = 8.0

[ground]
size = [12, 12]

[[entity]]
prefab = "street"
cells = [
  [2, 2], [3, 2], [4, 2], [5, 2], [6, 2], [7, 2], [8, 2],
  [8, 3], [8, 4], [8, 5], [8, 6], [8, 7], [8, 8],
]
"#;
    let prefabs = [("street", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n")];
    let mut w = load_world(scene, &prefabs, 1);
    assert!(w.check_against_scans(true));

    // Interior horizontal cell (4, 2) snaps to (2, 2) (distance 2 vs 4);
    // interior vertical cell (8, 7) snaps to (8, 8) (distance 1 vs 5).
    let r = w.route([4, 2], [8, 7]).into_route().expect("interior road cells route");
    assert_eq!(r.from_cell, [2, 2]);
    assert_eq!(r.to_cell, [8, 8]);
    assert_eq!(r.cells, 12);

    // Building cell beside horizontal street (2, 1) -> road (2, 2), and cell beside vertical street (9, 8) -> (8, 8).
    let r2 = w.route([2, 1], [9, 8]).into_route().expect("adjacent lot cells route");
    assert_eq!(r2.from_cell, [2, 2]);
    assert_eq!(r2.to_cell, [8, 8]);
    assert_eq!(r2.cells, 12);

    // Far-off meadow cell has no route.
    assert_eq!(w.route([0, 0], [8, 8]), RouteOutcome::NoRoute);
}
