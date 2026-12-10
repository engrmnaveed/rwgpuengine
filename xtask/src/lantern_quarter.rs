//! The finished Lantern Quarter, measured as its spec asks
//! (docs/games/lantern-quarter.md, "Done when", ADR 0044):
//! - loading from files to the first frame (`lantern_quarter_load_ms`, <= 1,000 ms),
//! - one simulation step of the whole 6x5 district with 120 cars, 300 skinned
//!   people and Lantern Quarter's five Rust systems (`lantern_quarter_step_us`, <= 500 us),
//! - a CPU reference frame at 1920 x 1080, slower of day (14:00) and night (02:00)
//!   (`look_frame_ms`, <= 1,000 ms).
//!
//! GPU frame time (day & night at 1920 x 1080), GPU memory and the exported
//! folder size are measured by `cargo xtask gpu`.

use std::path::Path;
use std::time::Instant;

use rwgpuengine_data::Vfs;
use rwgpuengine_runtime::{Session, SessionConfig};

use crate::Result;

/// (files -> first frame in ms, one simulation step in us, CPU reference frame at 1920x1080 in ms).
pub fn bench(root: &Path) -> Result<(u64, u64, u64)> {
    let dir = root.join("examples/lantern_quarter");

    // 1. Files -> Session::load -> first RenderList (including initial district chunk streaming):
    //    median of 5 cold loads.
    let mut loads: Vec<u128> = Vec::with_capacity(5);
    for _ in 0..5 {
        let start = Instant::now();
        let vfs = Vfs::from_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let s =
            Session::load(&vfs, &SessionConfig::default(), lantern_quarter::game()).map_err(|d| format!("{d:?}"))?;
        let list = s.render_list(false);
        std::hint::black_box(list);
        loads.push(start.elapsed().as_millis());
    }
    loads.sort_unstable();
    let load_ms = loads[loads.len() / 2] as u64;

    // 2. One simulation step of the main quarter (6x5 blocks, 120 cars, 300 skinned people,
    //    courier, courier_car, 5 Rust systems): median of 5 batches of 200 steps.
    let vfs = Vfs::from_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut s =
        Session::load(&vfs, &SessionConfig::default(), lantern_quarter::game()).map_err(|d| format!("{d:?}"))?;
    s.run_to(60);
    let mut steps: Vec<u128> = Vec::with_capacity(5);
    for _ in 0..5 {
        let start = Instant::now();
        let target = s.frame() + 200;
        s.run_to(target);
        steps.push(start.elapsed().as_micros() / 200);
    }
    steps.sort_unstable();
    let step_us = steps[steps.len() / 2] as u64;

    // 3. CPU reference frame of Lantern Quarter at 1920 x 1080 (day 14:00 & night 02:00),
    //    slower of the two medians of 3, in milliseconds.
    let mut big_vfs = vfs;
    let project = big_vfs.get("rwgpu.toml").ok_or("examples/lantern_quarter: no rwgpu.toml")?;
    let big = project.replace("width = 640", "width = 1920").replace("height = 360", "height = 1080");
    big_vfs.insert("rwgpu.toml", big);
    let cfg = SessionConfig { scene: Some("scenes/night_shots.toml".into()), ..SessionConfig::default() };
    let mut ls = Session::load(&big_vfs, &cfg, lantern_quarter::game()).map_err(|d| format!("{d:?}"))?;
    let mut day = ls.render_list(false);
    if let Some(l) = day.look.as_mut() {
        l.hour = 14.0;
    }
    ls.run_to(192);
    let night = ls.render_list(false);

    let mut worst_ms = 0u128;
    for (tag, list) in [("day", day), ("night", night)] {
        let mut times: Vec<u128> = (0..3)
            .map(|_| {
                let start = Instant::now();
                let frame = rwgpuengine_render::render(&rwgpuengine_render::project(&list));
                std::hint::black_box(frame);
                start.elapsed().as_millis()
            })
            .collect();
        times.sort_unstable();
        eprintln!("lantern_quarter 1920x1080 CPU reference ({tag}): {} ms", times[1]);
        worst_ms = worst_ms.max(times[1]);
    }
    Ok((load_ms, step_us, worst_ms as u64))
}
