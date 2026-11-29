//! The finished River Town, measured as the game's spec asks
//! (docs/games/river-town.md, "Done when"): loading and checking the
//! project, one step, and a reference frame at 960 x 540. The GPU frame is
//! measured by `cargo xtask gpu` (players/gpu_check), the exported folder's
//! size by `cargo xtask gpu` and `cargo xtask export-check`. Meant for a
//! release build: `budgets` runs it as `cargo xtask river-town-bench`.

use std::path::Path;
use std::time::Instant;

use rwgpuengine_data::{Vfs, check_project};
use rwgpuengine_runtime::{DataOnly, Session, SessionConfig};

use crate::Result;

/// The playtest that builds the whole town, and the frame of its picture in
/// the isometric view (its first `[[shot]]`).
const TOWN: &str = "tests/town.toml";

/// (load and check in microseconds, the slowest step of the playtest in
/// microseconds, a reference frame of the finished town in microseconds).
pub fn bench(root: &Path) -> Result<(u64, u64, u64)> {
    let dir = root.join("examples/river_town");
    let vfs = Vfs::from_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;

    // Loading and checking, as `rwgpu check` does once the files are read:
    // the median of 21.
    let mut checks: Vec<u128> = (0..21)
        .map(|_| {
            let start = Instant::now();
            let report = std::hint::black_box(check_project(&vfs));
            assert!(report.ok(), "River Town does not check: {:?}", report.diagnostics.first());
            start.elapsed().as_micros()
        })
        .collect();
    checks.sort_unstable();
    let check_us = checks[checks.len() / 2] as u64;

    // One step: every step of the playtest that builds the town is timed,
    // camera moves and taps included (a tap is picked against the picture);
    // the slowest of each replay, then the median of 5 replays.
    let load = || {
        let cfg = SessionConfig { script: Some(TOWN.into()), ..SessionConfig::default() };
        Session::load(&vfs, &cfg, Box::new(DataOnly)).map_err(|d| format!("{d:?}"))
    };
    let mut slowest: Vec<u128> = Vec::new();
    let mut shot_frame = 0;
    for _ in 0..5 {
        let mut s = load()?;
        let def = s.playtest.clone().ok_or("tests/town.toml is not a playtest")?;
        shot_frame = def.shots.first().and_then(|shot| shot.frame).ok_or("tests/town.toml has no picture")?;
        let mut worst = 0;
        while s.frame() < def.frames {
            let start = Instant::now();
            s.run_to(s.frame() + 1);
            worst = worst.max(start.elapsed().as_micros());
        }
        slowest.push(worst);
    }
    slowest.sort_unstable();
    let step_us = slowest[2] as u64;

    // A reference frame of the finished town at 960 x 540, as `rwgpu shot`
    // draws it (the pixels and the frame report): the median of 5 batches of 20.
    let mut s = load()?;
    s.run_to(shot_frame);
    for _ in 0..5 {
        std::hint::black_box(s.render());
    }
    let mut batches: Vec<u128> = (0..5)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..20 {
                std::hint::black_box(s.render());
            }
            start.elapsed().as_micros() / 20
        })
        .collect();
    batches.sort_unstable();
    Ok((check_us, step_us, batches[2] as u64))
}
