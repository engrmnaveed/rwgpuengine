//! `city_sim [all|network|routing|flow|edit|commute|growth] [--hashes] [--quick]`
//!
//! Prints what each part of a city builder's simulation costs, with the state hashes that must be
//! equal on every target (`--hashes` prints only those, from the same scenes hashes.mjs runs).

use std::time::Instant;

use city_sim::city::LOOKS;
use city_sim::net::{CELL_UM, Cells, Net};
use city_sim::route::Router;
use city_sim::{Commute, Flow, Growth, commute_hash, edit_hash, flow_hash, growth_hash, network};
use rwgpuengine_core::hash::hex;
use rwgpuengine_core::rng::Rng;

/// Steps before measuring: 100 s of game time, so trips have started arriving.
const WARM: usize = 6_000;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn stats(mut v: Vec<f64>) -> (f64, f64, f64) {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    (v[n / 2], v[(n * 99) / 100], v[n - 1])
}

/// The scenes whose hashes must be equal everywhere (and that hashes.mjs runs).
fn hashes() {
    println!("hash flow    | 16 blocks, 2,000 cars, 3,000 steps     | {}", hex(flow_hash(16, 2_000, 3_000)));
    println!("hash flow    | 64 blocks, 20,000 cars, 600 steps      | {}", hex(flow_hash(64, 20_000, 600)));
    println!("hash edit    | 32 blocks, 5,000 cars, 2,000 steps     | {}", hex(edit_hash(32, 5_000, 2_000)));
    println!("hash growth  | 64 blocks, 20,000 steps                | {}", hex(growth_hash(64, 20_000)));
    println!(
        "hash commute | 32 blocks, 10,000 citizens, cap 4,096, 3,000 steps | {}",
        hex(commute_hash(32, 10_000, 4_096, 3_000))
    );
}

fn network_part() {
    println!("\n## network: road cells a player drew, and the graph derived from them");
    println!(
        "| blocks | map | road cells | nodes | edges | lanes | lane km | lots | draw | graph from cells | parts (components) |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    for blocks in [16, 32, 64, 128] {
        let t = Instant::now();
        let cells = Cells::drawn(blocks, city_sim::SEED ^ blocks as u64);
        let t_draw = ms(t);
        let mut t_graph = f64::MAX;
        let mut net = None;
        for _ in 0..5 {
            let t = Instant::now();
            let n = Net::from_cells(&cells);
            t_graph = t_graph.min(ms(t));
            net = Some(n);
        }
        let net = net.unwrap();
        let mut comp = Vec::new();
        let mut q = Vec::new();
        let mut t_comp = f64::MAX;
        for _ in 0..5 {
            let t = Instant::now();
            net.components(&mut comp, &mut q);
            t_comp = t_comp.min(ms(t));
        }
        let road = cells.road.iter().filter(|r| **r).count();
        let km: i64 = net.edges.iter().map(|e| e.len).sum::<i64>() * 2 / 1_000_000_000;
        let lots = city_sim::city::City::new(&net, 1).lots.len();
        let side_km = cells.side as f64 * CELL_UM as f64 / 1e9;
        println!(
            "| {blocks} x {blocks} | {side_km:.1} x {side_km:.1} km | {road} | {} | {} | {} | {km} | {lots} | {t_draw:.2} ms | {t_graph:.2} ms | {t_comp:.3} ms |",
            net.nodes.len(),
            net.edges.len(),
            net.lanes()
        );
    }
}

fn routing_part() {
    println!("\n## routing: one trip by A*, one field by Dijkstra (every node to one place)");
    println!("| blocks | nodes | A*: a trip | nodes looked at | lanes in a route | a field | a field's bytes |");
    println!("|---|---|---|---|---|---|---|");
    for blocks in [16, 32, 64, 128] {
        let (_, net) = network(blocks);
        let mut r = Router::new(&net);
        let mut rng = Rng::new(42);
        let n = net.nodes.len() as u32;
        let mut path = Vec::new();
        let trips = 2_000;
        let mut lanes = 0;
        let t = Instant::now();
        for _ in 0..trips {
            let (a, b) = (rng.below(n), rng.below(n));
            r.path(&net, a, b, &mut path);
            lanes += path.len();
        }
        let per_trip = ms(t) * 1e3 / trips as f64;
        let expanded = r.expanded as f64 / trips as f64;
        let mut field = Vec::new();
        let fields = 20;
        let t = Instant::now();
        for k in 0..fields {
            r.field(&net, (k * 7919) % n, &mut field);
        }
        let per_field = ms(t) / fields as f64;
        println!(
            "| {blocks} x {blocks} | {n} | {per_trip:.1} us | {expanded:.0} | {:.0} | {per_field:.2} ms | {} KB |",
            lanes as f64 / trips as f64,
            n as usize * 8 / 1024
        );
    }
}

fn flow_part(quick: bool) {
    println!("\n## flow: cars that drive crossing to crossing for ever (each asks for a new route on arrival)");
    println!(
        "| blocks | cars | on the roads | a step: median | p99 | slowest | mean speed | turns a step | arrived (all steps) | cars waiting to enter (most) | hash |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    let cases: &[(i32, u32)] = if quick {
        &[(64, 10_000)]
    } else {
        &[(64, 10_000), (128, 10_000), (128, 50_000), (128, 100_000), (64, 50_000)]
    };
    for &(blocks, cars) in cases {
        let mut f = Flow::new(blocks, cars);
        for _ in 0..WARM {
            f.step();
        }
        let turns0 = f.traffic.stats.turns;
        let steps = 600;
        let mut v = Vec::with_capacity(steps);
        for _ in 0..steps {
            let t = Instant::now();
            f.step();
            v.push(ms(t));
        }
        let (med, p99, max) = stats(v);
        let vsum: i64 = f.traffic.cars.iter().filter(|c| c.alive).map(|c| c.v).sum();
        let kmh = vsum as f64 / f.traffic.active.max(1) as f64 * 60.0 / 1e6 * 3.6;
        println!(
            "| {blocks} x {blocks} | {cars} | {} | {med:.3} ms | {p99:.3} ms | {max:.3} ms | {kmh:.0} km/h | {:.0} | {} | {} | {} |",
            f.traffic.active,
            (f.traffic.stats.turns - turns0) as f64 / steps as f64,
            f.traffic.stats.arrived,
            f.most_waiting,
            hex(f.hash())
        );
    }
}

fn edit_part(quick: bool) {
    println!("\n## edit: the player removes the busiest road segment while the cars drive");
    println!(
        "| blocks | cars | cars on it | cars whose route used it (eager scan) | the scan | parts again | graph again from cells | re-routed at their next crossing | the slowest step after | the step before |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|");
    let cases: &[(i32, u32)] = if quick { &[(64, 10_000)] } else { &[(64, 10_000), (128, 50_000), (128, 100_000)] };
    for &(blocks, cars) in cases {
        let mut f = Flow::new(blocks, cars);
        for _ in 0..WARM {
            f.step();
        }
        let mut before = Vec::new();
        for _ in 0..100 {
            let t = Instant::now();
            f.step();
            before.push(ms(t));
        }
        let e = f.busiest_edge();
        // What an eager re-route would have to look at: every car's route ahead.
        f.net.remove(e);
        let t = Instant::now();
        let dead = f.traffic.scan_dead_routes(&f.net);
        let t_scan = ms(t);
        f.net.restore(e);
        let t = Instant::now();
        let on_it = f.remove(e);
        let t_parts = ms(t);
        // The upper bound for an edit: the whole graph derived from the cells again.
        let mut cells = f.cells.clone();
        let (a, b) = (
            f.net.nodes[f.net.edges[e as usize].a as usize].cell,
            f.net.nodes[f.net.edges[e as usize].b as usize].cell,
        );
        let mid = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
        cells.road[(mid[1] * cells.side + mid[0]) as usize] = false;
        let t = Instant::now();
        let _ = Net::from_cells(&cells);
        let t_graph = ms(t);
        let r0 = f.traffic.stats.rerouted;
        let mut after = Vec::new();
        for _ in 0..600 {
            let t = Instant::now();
            f.step();
            after.push(ms(t));
        }
        let (_, _, max) = stats(after);
        let (bmed, _, _) = stats(before);
        println!(
            "| {blocks} x {blocks} | {cars} | {on_it} | {dead} | {t_scan:.2} ms | {t_parts:.2} ms | {t_graph:.2} ms | {} | {max:.3} ms | {bmed:.3} ms |",
            f.traffic.stats.rerouted - r0
        );
    }
}

fn commute_part(quick: bool) {
    println!(
        "\n## commute: a morning; citizens leave home over one minute (3,600 steps) and drive, walk, or go by a way not drawn above the cap of cars"
    );
    println!(
        "| blocks | citizens | cap of cars | lots | a step: mean | p99 | slowest | most cars | drove | walked | not drawn | most waiting for a route | most waiting for room | at work after 9,000 steps | hash |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    let cases: &[(i32, usize, usize)] = if quick {
        &[(64, 10_000, 16_384)]
    } else {
        &[
            (16, 3_000, 16_384),
            (64, 10_000, 16_384),
            (128, 50_000, 16_384),
            (128, 100_000, 16_384),
            (128, 100_000, 100_000),
        ]
    };
    for &(blocks, citizens, cap) in cases {
        let t = Instant::now();
        let mut c = Commute::new(blocks, citizens, cap, 3_600);
        let t_build = ms(t);
        let mut v = Vec::with_capacity(9_000);
        let mut most = 0;
        for _ in 0..9_000 {
            let t = Instant::now();
            c.step();
            v.push(ms(t));
            most = most.max(c.traffic.active);
        }
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        let (_, p99, max) = stats(v);
        let m = &c.morning;
        println!(
            "| {blocks} x {blocks} | {citizens} | {cap} | {} | {mean:.3} ms | {p99:.3} ms | {max:.3} ms | {most} | {} | {} | {} | {} | {} | {} | {} |",
            c.g.city.lots.len(),
            m.drove,
            m.walked,
            m.other,
            m.most_asking,
            m.most_entering,
            m.at_work(),
            hex(c.hash())
        );
        let _ = t_build;
    }
}

fn growth_part(quick: bool) {
    println!("\n## growth: lots that grow from nothing by rule, {LOOKS} looked at a step");
    println!(
        "| blocks | lots | steps until six passes change nothing | a step: mean | slowest | lots changed | most in one step | residents | jobs | one park's coverage | all coverage again | parts again after an edit | hash |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    let cases: &[i32] = if quick { &[32] } else { &[32, 64, 128] };
    for &blocks in cases {
        let mut g = Growth::new(blocks);
        let pass = g.city.lots.len() / LOOKS + 1;
        let mut quiet = 0;
        let mut v = Vec::new();
        let mut most = 0;
        // Quiet for six passes: a lot waits four looks before it may rise.
        while quiet < pass * 6 && g.frame < 4_000_000 {
            let t = Instant::now();
            g.step();
            v.push(ms(t));
            most = most.max(g.city.changed);
            if g.city.changed == 0 { quiet += 1 } else { quiet = 0 }
        }
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        let (_, _, max) = stats(v);
        let park = g.city.lots.iter().find(|l| l.zone == city_sim::city::Zone::Park).map(|l| l.node).unwrap_or(0);
        let t = Instant::now();
        g.city.cover(&g.net, &mut g.router, park, 1);
        g.city.cover(&g.net, &mut g.router, park, -1);
        let t_one = ms(t) / 2.0;
        let t = Instant::now();
        g.city.recover_all(&g.net, &mut g.router);
        let t_all = ms(t);
        let t = Instant::now();
        g.net.remove(0);
        g.city.reconnect(&g.net);
        let t_parts = ms(t);
        let c = g.city.counts;
        println!(
            "| {blocks} x {blocks} | {} | {} | {mean:.4} ms | {max:.3} ms | {} | {most} | {} | {} | {t_one:.3} ms | {t_all:.1} ms | {t_parts:.2} ms | {} |",
            g.city.lots.len(),
            g.frame,
            g.city.changed_total,
            c.residents,
            c.shop_jobs + c.work_jobs,
            hex(g.hash())
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--hashes") {
        hashes();
        return;
    }
    let quick = args.iter().any(|a| a == "--quick");
    let what = args.iter().find(|a| !a.starts_with("--")).map_or("all", |s| s.as_str());
    let all = what == "all";
    if all || what == "network" {
        network_part();
    }
    if all || what == "routing" {
        routing_part();
    }
    if all || what == "flow" {
        flow_part(quick);
    }
    if all || what == "edit" {
        edit_part(quick);
    }
    if all || what == "growth" {
        growth_part(quick);
    }
    if all || what == "commute" {
        commute_part(quick);
    }
    if all {
        println!();
        hashes();
    }
}
