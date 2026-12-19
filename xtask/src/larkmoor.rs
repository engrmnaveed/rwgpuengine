//! City-builder workloads. Include the scripted build and the whole ten-day
//! town in the step time. The city's routing yardstick uses the same 8 km grid
//! as sim-bench network and routes, with deterministic connected pairs.
use std::hint::black_box;
use std::time::Instant;

use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::Vfs;
use rwgpuengine_runtime::{Session, SessionConfig};
use rwgpuengine_sim::{BuildScratch, RoadGraph, Router};

use crate::{Result, root, sim_bench::city_road_grid};

pub fn bench() -> Result {
    let path = root().join("examples/larkmoor");
    let cfg = SessionConfig { script: Some("tests/town.toml".into()), ..SessionConfig::default() };
    let start = Instant::now();
    let files = Vfs::from_dir(&path).map_err(|e| e.to_string())?;
    let mut session = Session::load(&files, &cfg, larkmoor::game()).map_err(|d| format!("{d:?}"))?;
    black_box(session.render_list(false));
    let load = start.elapsed().as_millis();
    let frames = session.script_frames().ok_or("town must have a script")?;
    let start = Instant::now();
    session.run_to(frames);
    let step = start.elapsed().as_nanos().div_ceil(u128::from(frames) * 1000);
    let errors = session.limit_diagnostics();
    if !errors.is_empty() || session.world.population().stats().residents < 3_000 {
        return Err(format!("town benchmark failed: {:?} {errors:?}", session.world.population().stats()));
    }
    session.view.width = 1920;
    session.view.height = 1080;
    session.view.pivot = [960.0, 540.0];
    let list = session.render_list(false);
    let mut times = [0; 3];
    for ms in &mut times {
        let start = Instant::now();
        black_box(rwgpuengine_render::render(&rwgpuengine_render::project(&list)));
        *ms = start.elapsed().as_millis();
    }
    times.sort_unstable();
    let (network, route) = roads();
    println!("{load} {step} {} {network} {route}", times[1]);
    Ok(())
}

fn roads() -> (u128, u128) {
    let (n, speeds) = city_road_grid(128, 7);
    let mut scratch = BuildScratch::default();
    let mut net = RoadGraph::from_grid_with_scratch(n, n, &speeds, 8., &mut scratch);
    let mut edits = [0; 9];
    for t in &mut edits {
        let start = Instant::now();
        net = RoadGraph::from_grid_with_scratch(n, n, black_box(&speeds), 8., &mut scratch);
        *t = start.elapsed().as_micros();
    }
    edits.sort_unstable();
    let mut router = Router::new();
    router.reserve_for(net.nodes.len());
    let mut rng = Rng::new(42);
    let mut lanes = Vec::new();
    let mut trips = 0;
    let mut ns = 0;
    while trips < 2000 {
        let a = rng.below(net.nodes.len() as u32);
        let b = rng.below(net.nodes.len() as u32);
        if a == b || !net.connected(a, b) {
            continue;
        }
        let start = Instant::now();
        black_box(router.path_nodes(&net, a, b, usize::MAX, &mut lanes));
        ns += start.elapsed().as_nanos();
        trips += 1;
    }
    (edits[4], ns.div_ceil(trips * 1000))
}
