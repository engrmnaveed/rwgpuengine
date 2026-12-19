//! A morning at the reach of the city builder (study 3.5). Include traffic,
//! scheduling and routing in every measured step. Exclude setup and hashing.

use crate::{
    Result,
    sim_bench::{at, city_road_grid, load},
};
use rwgpuengine_core::rng::Rng;
use rwgpuengine_sim::{DEFAULT_DRAWN_CAP, InputFrame, NoSystems, PopulationUse, Step, World};
use std::time::Instant;

fn city() -> Result<World> {
    let (side, speeds) = city_road_grid(128, 7);
    let mut scene = load(
        "[scene]\ncell = 8.0\n\n[[entity]]\nprefab = \"street\"\npos = [0, 0]\n\n[[entity]]\nprefab = \"avenue\"\npos = [0, 0]\n".into(),
        &[
            ("street", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n"),
            ("avenue", "tile = { color = \"#333\" }\nroad = { speed = 75 }\n"),
        ],
    )?;
    let defs = std::mem::take(&mut scene.entities);
    for (idx, &speed) in speeds.iter().enumerate().filter(|(_, speed)| **speed != 0) {
        scene.entities.push(at(&defs[usize::from(speed == 75)], idx % side as usize, idx / side as usize));
    }
    Ok(World::new(&scene, 7))
}

pub(crate) fn run() -> Result {
    budget_us().map(|_| ())
}

pub(crate) fn budget_us() -> Result<(i64, i64)> {
    const RESIDENTS: u32 = 100_000;
    const STEPS: u64 = 9_000;
    let mut world = city()?;
    let input = InputFrame::default();
    let mut rng = Rng::new(7);
    let mut setup = Step::new(&mut world, &input, "morning");
    // Some crossings are isolated. Sample two distinct nodes of the
    // highway component directly so even a singleton cannot stall setup.
    let grid = setup.network();
    let nodes: Vec<_> = grid.nodes.iter().filter(|n| n.component == grid.nodes[0].component).map(|n| n.cell).collect();
    if nodes.len() < 2 {
        return Err("expected a connected road network".into());
    }
    for id in 0..RESIDENTS {
        let a = rng.below(nodes.len() as u32);
        let b = rng.below(nodes.len() as u32 - 1);
        let home = nodes[a as usize];
        let job = nodes[(b + u32::from(b >= a)) as usize];
        setup.set_premises(id * 2, home, PopulationUse::Homes, 1);
        setup.set_premises(id * 2 + 1, job, PopulationUse::Works, 1);
    }
    let mut samples = Vec::with_capacity(STEPS as usize);
    let mut peak = 0;
    for frame in 0..STEPS {
        let start = Instant::now();
        world.tick(&input, &mut NoSystems);
        let counts = Step::new(&mut world, &input, "morning").advance_population(420 + frame / 30);
        samples.push(start.elapsed().as_nanos());
        peak = peak.max(counts.driving);
    }
    let s = world.population().stats();
    samples.sort_unstable();
    eprintln!(
        "8 km, {} residents, {} steps: mean {:.3} ms, p99 {:.3} ms, slowest {:.3} ms; peak {peak} cars, drove {}, walked {}, timed {}, waiting {}, at work {}, hash {:016x}",
        s.residents,
        STEPS,
        samples.iter().sum::<u128>() as f64 / STEPS as f64 / 1e6,
        samples[samples.len() * 99 / 100] as f64 / 1e6,
        samples.last().copied().unwrap() as f64 / 1e6,
        s.drove,
        s.walked,
        s.timed_starts,
        s.waiting,
        s.at_work,
        world.state_hash()
    );
    if !world.limits_hit().is_empty()
        || !world.audit_city_traffic().is_clean()
        || s.employed != RESIDENTS
        || peak as usize > DEFAULT_DRAWN_CAP
        || s.drove + s.walked + s.timed_starts != RESIDENTS
        || s.drove == 0
        || s.walked == 0
        || s.timed_starts == 0
        || s.at_work + s.walking + s.driving + s.timed != RESIDENTS
    {
        return Err(format!("incomplete morning: {s:?}, limits {:?}", world.limits_hit()));
    }
    Ok((
        samples.iter().sum::<u128>().div_ceil(u128::from(STEPS) * 1000) as i64,
        samples.last().unwrap().div_ceil(1000) as i64,
    ))
}
