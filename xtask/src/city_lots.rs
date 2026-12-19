//! E8.5–6. Paint an 8 km network, grow it by 64-lot turns, and time
//! coverage on the whole map after cutting and restoring a central road.

use std::time::Instant;

use rwgpuengine_core::rng::Rng;
use rwgpuengine_sim::{CityZone, InputFrame, NoSystems, RoadGraph, World};

use crate::Result;
use crate::sim_bench::{at, city_road_grid, load};

pub fn run() -> Result {
    let (side, mut speeds) = city_road_grid(128, 7);
    let mut scene = load(
        format!(
            "[scene]\ncell = 8.0\n[ground]\nsize = [{side},{side}]\n[[entity]]\nprefab = \"street\"\npos = [0,0]\n"
        ),
        &[("street", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n")],
    )?;
    let road = scene.entities.pop().unwrap();
    for (i, speed) in speeds.iter().enumerate() {
        if *speed != 0 {
            scene.entities.push(at(&road, i % side as usize, i / side as usize));
        }
    }
    let mut world = World::new(&scene, 7);
    drop(scene);
    let mut rng = Rng::new(7);
    for y in 0..128 {
        for x in 0..128 {
            for j in [1, 3, 5] {
                for i in [1, 3, 5] {
                    let zone = match rng.below(100) {
                        0..55 => CityZone::Homes,
                        55..70 => CityZone::Shops,
                        70..90 => CityZone::Works,
                        90..93 => CityZone::Park,
                        _ => continue,
                    };
                    world.paint_lot([x * 8 + i, y * 8 + j], zone);
                }
            }
        }
    }
    if !world.limits_hit().is_empty() {
        return Err(format!("city lots hit {:?}", world.limits_hit()));
    }
    let lots = world.city_lots().len();
    let parks = world.city_lots().count(CityZone::Park, 1);
    let mut changes = 0;
    let mut worst = 0.0f64;
    let mut total = 0.0;
    let mut compacted = false;
    let mut max_changes = 0;
    let steps = lots.div_ceil(rwgpuengine_core::limits::LOT_VISITS_PER_STEP.get()) * 4;
    let mut turns = Vec::with_capacity(steps);
    for t in 0..steps {
        let dropped = world.events.dropped();
        let start = Instant::now();
        let grew =
            world.grow_lots([0, 0], t as u64, 1, |lot, value, _| lot.level == 0 || value >= 100 * u32::from(lot.level));
        let us = start.elapsed().as_secs_f64() * 1e6;
        changes += grew.len();
        max_changes = max_changes.max(grew.len());
        total += us;
        if us > worst {
            worst = us;
            compacted = world.events.dropped() != dropped;
        }
        turns.push(us);
        world.tick(&InputFrame::default(), &mut NoSystems);
    }
    if changes == 0 || parks == 0 {
        return Err("city lots benchmark exercised no growth or no coverage".into());
    }
    turns.sort_by(f64::total_cmp);
    let p99 = turns[steps * 99 / 100];
    println!(
        "8 km: {lots} lots, {parks} parks, {changes} changes over {steps} turns (max {max_changes}); growth mean {:.2} us, p99 {p99:.2} us, slowest {worst:.2} us (log compacted: {compacted})",
        total / steps as f64
    );

    // Exclude graph construction (timed by sim-bench network). Both graphs
    // are fixed in advance; cover as many edited road cells as a given
    // change touches. Hold each restoration to the initial values.
    let middle = side / 2;
    speeds[(middle * side + middle + 1) as usize] = 0;
    let cut = RoadGraph::from_grid(side, side, &speeds, 8.0);
    let mut field = world.city_lots().clone();
    let mut times = Vec::new();
    for i in 0..20 {
        let net = if i % 2 == 0 { &cut } else { world.network() };
        let t = Instant::now();
        let complete = field.sync_network(net);
        times.push(t.elapsed().as_secs_f64() * 1e3);
        if !complete {
            return Err("park coverage exhausted its cell limit".into());
        }
        if i % 2 == 1 && field.land_value([middle + 1, middle]) != world.land_value([middle + 1, middle]) {
            return Err("land value differed after restoring the central road".into());
        }
    }
    // A changed map extent needs a fresh field. Time that exceptional case
    // separately from updating coverage after an edit in the existing map.
    field.sync_network(&RoadGraph::empty(8.0));
    let t = Instant::now();
    if !field.sync_network(world.network()) {
        return Err("cold park coverage exhausted its cell limit".into());
    }
    let cold = t.elapsed().as_secs_f64() * 1e3;
    for lot in field.iter() {
        if field.land_value(lot.road) != world.land_value(lot.road) {
            return Err(format!("coverage differed after restoring road for lot {}", lot.id));
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "8 km road edit: coverage median {:.3} ms, fastest {:.3} ms, cold rebuild {cold:.3} ms",
        times[times.len() / 2],
        times[0]
    );
    Ok(())
}
