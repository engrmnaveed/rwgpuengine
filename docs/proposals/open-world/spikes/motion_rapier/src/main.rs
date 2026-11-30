//! Study spike (not engine code): the movement scenes in Rapier. Prints each state hash and,
//! unless `--hashes` is given, what a step costs.
use std::time::Instant;

const SCENES: [(&str, u32, u32, [u32; 2]); 3] = [("1 car, 1 walker", 1, 1, [6, 5]), ("50 cars, 50 walkers", 50, 50, [6, 5]), ("500 cars, 500 walkers", 500, 500, [12, 10])];
const STEPS: u32 = 10_000;

fn main() {
    let hashes_only = std::env::args().any(|a| a == "--hashes");
    for (label, cars, walkers, blocks) in SCENES {
        let t = Instant::now();
        let (hash, first, fixed) = motion_rapier::run(cars, walkers, blocks, STEPS);
        let us = t.elapsed().as_secs_f64() * 1e6 / STEPS as f64;
        println!("hash motion | rapier3d 0.36.1, f32, enhanced-determinism | {label} | {STEPS} steps | {hash:016x}");
        if !hashes_only {
            println!("time motion | rapier3d 0.36.1 | {label} | {us:.2} us a step | {fixed} fixed colliders | the first car ends at {:.2} {:.2} {:.2}", first[0], first[1], first[2]);
        }
    }
}
