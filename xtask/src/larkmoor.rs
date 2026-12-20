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

/// Exercise the real commute, including the cost of picking on input frames.
/// File I/O, encoding, replay and rebuilding coverage are outside the step timer.
pub fn checkpoint_bench() -> Result {
    use rwgpuengine_data::{InputKind, PropValue};
    use rwgpuengine_sim::CityZone;

    const EDIT: u64 = 1_200;
    const MIDNIGHT: u64 = 10_800;
    let files = Vfs::from_dir(&root().join("examples/larkmoor")).map_err(|e| e.to_string())?;
    let cfg = SessionConfig { script: Some("tests/reroute.toml".into()), ..Default::default() };
    let mut live = Session::load(&files, &cfg, larkmoor::game()).map_err(|d| format!("{d:?}"))?;
    let idle = Default::default();
    let mut steps = Vec::with_capacity(MIDNIGHT as usize);
    let mut compacted = 0usize;
    let mut checkpoint = None;
    for frame in 0..MIDNIGHT {
        let tapped = live.playtest.as_ref().unwrap().inputs.iter().any(|i| match i.kind {
            InputKind::Tap(..) | InputKind::TapCell(_) => i.frame == frame,
            InputKind::HoldTap(_, _, n) => (i.frame..=i.frame.saturating_add(n)).contains(&frame),
            _ => false,
        });
        let dropped = live.world.events.dropped();
        let before = live.world.network().road_cells;
        let start = Instant::now();
        live.step(&idle);
        let elapsed = start.elapsed().as_secs_f64() * 1e6;
        let compact = live.world.events.dropped() > dropped;
        compacted += usize::from(compact);
        if !tapped {
            steps.push((elapsed, frame, compact));
        }
        if frame != EDIT {
            continue;
        }
        let after = live.world.network().road_cells;
        let drivers = live.world.population().stats().driving;
        if !tapped || after >= before || drivers == 0 {
            return Err(format!("expected a road closure during the commute at frame {EDIT}"));
        }
        println!(
            "Larkmoor frame {EDIT}: demolished {} road cells in {elapsed:.2} us including tap picking, {drivers} commuters driving",
            before - after
        );

        let start = Instant::now();
        let text = live.save().map_err(|d| d.render_human())?;
        let encode = start.elapsed().as_secs_f64() * 1e6;
        let start = Instant::now();
        let restored = Session::restore(&files, &text, larkmoor::game()).map_err(|d| format!("{d:?}"))?;
        let restore = start.elapsed().as_secs_f64() * 1e3;
        if restored.frame() != EDIT + 1 || restored.state_hash() != live.state_hash() {
            return Err("restored checkpoint differs immediately after demolition".into());
        }
        println!(
            "Frame {}: {} bytes, save {encode:.2} us, restore including replay {restore:.3} ms",
            restored.frame(),
            text.len()
        );
        checkpoint = Some(restored);

        let mut field = live.world.city_lots().clone();
        if !field.sync_network(&RoadGraph::empty(live.world.cell)) {
            return Err("could not clear the coverage field".into());
        }
        let start = Instant::now();
        let complete = field.sync_network(live.world.network());
        let cold = start.elapsed().as_secs_f64() * 1e6;
        if !complete || field.iter().any(|lot| field.land_value(lot.road) != live.world.land_value(lot.road)) {
            return Err("cold coverage differs from the edited town".into());
        }
        println!(
            "Cold coverage after demolition: {cold:.2} us, {} lots, {} parks",
            field.len(),
            field.count(CityZone::Park, 1)
        );
    }

    steps.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let &(peak, peak_frame, peak_compacted) = steps.last().ok_or("no steps without taps")?;
    let p99 = steps[steps.len() * 99 / 100].0;
    println!(
        "{} steps without scripted taps: p99 {p99:.2} us, peak {peak:.2} us at frame {peak_frame} (log compacted: {peak_compacted})",
        steps.len()
    );
    println!(
        "All {MIDNIGHT} steps: {compacted} steps with log compaction, {} events dropped",
        live.world.events.dropped()
    );

    let mut resumed = checkpoint.ok_or("missing checkpoint")?;
    resumed.run_to(MIDNIGHT);
    let original = live.save().map_err(|d| d.render_human())?;
    let replay = resumed.save().map_err(|d| d.render_human())?;
    if live.state_hash() != resumed.state_hash() || original != replay {
        return Err(format!("midnight checkpoint mismatch: live {}, resumed {}", live.hash_hex(), resumed.hash_hex()));
    }
    let props = &live.world.by_name("town").ok_or("missing town")?.props;
    if !matches!(props.get("clock"),Some(PropValue::Str(clock)) if clock=="00:00") {
        return Err("commute did not reach midnight".into());
    }
    let count = |key: &str| props.get(key).and_then(PropValue::as_num).ok_or_else(|| format!("missing town.{key}"));
    println!(
        "Frame {MIDNIGHT}, midnight: uninterrupted and resumed match {}, cash {}, taxes {}, upkeep {}, reroutes {}",
        live.hash_hex(),
        count("money")?,
        count("taxes")?,
        count("upkeep")?,
        count("rerouted")?
    );
    Ok(())
}
