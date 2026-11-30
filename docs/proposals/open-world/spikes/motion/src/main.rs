//! Study spike (not engine code): runs the movement and traffic scenes, prints each state hash
//! (the lines that must be the same on every machine) and, unless `--hashes` is given, what a
//! step costs.
use std::time::Instant;

pub const SCENES: [(&str, u32, u32, [u32; 2]); 3] = [("1 car, 1 walker", 1, 1, [6, 5]), ("50 cars, 50 walkers", 50, 50, [6, 5]), ("500 cars, 500 walkers", 500, 500, [12, 10])];
pub const TRAFFIC: [(&str, [u32; 2], u32, u32); 3] =
    [("district: 120 cars, 300 people", [6, 5], 120, 300), ("ten times: 1,200 cars, 3,000 people", [19, 16], 1200, 3000), ("jam: 1,200 cars, 3,000 people in the district", [6, 5], 1200, 3000)];
const STEPS: u32 = 10_000;

fn main() {
    let hashes_only = std::env::args().any(|a| a == "--hashes");
    for (kind, name) in ["fixed Q16.16", "f32", "f64"].iter().enumerate() {
        for (label, cars, walkers, blocks) in SCENES {
            let t = Instant::now();
            let (hash, hits) = motion::run(kind as u32, cars, walkers, blocks, STEPS);
            let us = t.elapsed().as_secs_f64() * 1e6 / STEPS as f64;
            println!("hash motion | {name} | {label} | {STEPS} steps | {hash:016x} | {hits} pushes");
            if !hashes_only {
                println!("time motion | {name} | {label} | {us:.2} us a step");
            }
        }
    }
    for (label, blocks, cars, people) in TRAFFIC {
        let t = Instant::now();
        let (hash, crossed) = motion::traffic::run(blocks[0], blocks[1], cars, people, STEPS);
        let us = t.elapsed().as_secs_f64() * 1e6 / STEPS as f64;
        println!("hash traffic | fixed Q16.16 | {label} | {STEPS} steps | {hash:016x} | {crossed} crossings taken");
        if !hashes_only {
            println!("time traffic | fixed Q16.16 | {label} | {us:.2} us a step");
        }
    }
}
