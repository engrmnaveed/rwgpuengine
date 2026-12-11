//! The web player's pictures against the reference.
//!
//! The browser check (`players/rwgpuengine_player/web/check.mjs`, run by
//! `cargo xtask gpu`) plays every example playtest in a real browser and
//! writes the frame WebGPU drew at the end of each as RGBA bytes, with a line
//! in `frames.txt`: `<example> <playtest> <frame> <width> <height> <file>`.
//! It adds what the screen showed of a replay link left paused, read with a
//! screenshot: the same playtest's frame, in a file of its own.
//! Here each playtest is replayed by the engine to that frame, its render list
//! drawn by the CPU reference renderer, and the two pictures compared by the
//! rule the native renderer is held to: every differing pixel on an edge of
//! the reference picture, at most `--max-pixels` in one picture. No GPU is
//! needed for this part.

use std::path::Path;

use rwgpuengine_data::Vfs;
use rwgpuengine_render::{project, render};
use rwgpuengine_runtime::{Session, SessionConfig};

use crate::{Args, compare, look_compare, write_pictures};

/// Summary of `gpu_check --web-frames`.
pub struct WebReport {
    pub count: usize,
    pub worst: usize,
    pub ok: bool,
    pub per_file: Vec<(String, usize)>,
}

/// Compare every picture listed in `dir/frames.txt`. Prints a line per
/// picture; returns the summary and per-picture `(file, apart)` (look frames
/// report `0`).
pub fn check(root: &Path, a: &Args, dir: &Path) -> Result<WebReport, String> {
    let list = dir.join("frames.txt");
    let text = std::fs::read_to_string(&list).map_err(|e| format!("{}: {e}", list.display()))?;
    let (mut count, mut worst, mut ok) = (0, 0, true);
    let mut per_file = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let &[example, test, frame, width, height, file] = words.as_slice() else {
            return Err(format!("{}: a line needs six words: `{line}`", list.display()));
        };
        let number = |s: &str| s.parse::<u64>().map_err(|e| format!("{}: `{s}`: {e}", list.display()));
        let (frame, width, height) = (number(frame)?, number(width)?, number(height)?);
        let name = format!("{example}/{test}");
        // One playtest can have several pictures (the frame drawn, the screen read): each is named by its file.
        let label = file.strip_suffix(".rgba").unwrap_or(file);
        let vfs = Vfs::from_dir(&root.join("examples").join(example)).map_err(|e| format!("{name}: {e}"))?;
        let cfg = SessionConfig { script: Some(test.to_string()), ..Default::default() };
        let mut session = Session::load(&vfs, &cfg, crate::game_for(example))
            .map_err(|d| format!("{name}: {}", d.iter().map(|d| d.render_human()).collect::<String>()))?;
        session.run_to(frame);
        let seen = project(&session.render_list(false));
        let reference = render(&seen);
        let got = std::fs::read(dir.join(file)).map_err(|e| format!("{}: {e}", dir.join(file).display()))?;
        if (u64::from(reference.width), u64::from(reference.height)) != (width, height)
            || got.len() != reference.rgba.len()
        {
            return Err(format!(
                "{name}: the browser's frame is {width} x {height} ({} bytes), the reference's {} x {}",
                got.len(),
                reference.width,
                reference.height
            ));
        }
        let outcome = compare(&seen, &reference, &got);
        // A frame with a look is held by the template's tolerance (ADR 0037).
        let look = (!reference.faces.is_empty()).then(|| look_compare(&reference, &got));
        let good = match &look {
            Some(l) => l.ok(&a.look),
            None => outcome.inside == 0 && outcome.differing <= a.max_pixels,
        };
        let apart = match &look {
            Some(l) => l.line(),
            None => format!("{:>3} apart, {} not on an edge", outcome.differing, outcome.inside),
        };
        println!("{} {:<46} frame {:>4}  {apart}", if good { "ok  " } else { "FAIL" }, label, frame);
        if !good || a.pictures {
            let (first, mask) = match &look {
                Some(l) => (l.first.clone(), l.mask.clone()),
                None => (outcome.first.clone(), outcome.mask.clone()),
            };
            for l in &first {
                println!("       {l}");
            }
            write_pictures(&a.out, &format!("web_{label}"), &reference, &got, &mask)?;
        }
        count += 1;
        let apart_count = if look.is_none() { outcome.differing } else { 0 };
        worst = worst.max(apart_count);
        per_file.push((file.to_string(), apart_count));
        ok &= good;
    }
    if count == 0 {
        return Err(format!("{}: no pictures to compare", list.display()));
    }
    Ok(WebReport { count, worst, ok, per_file })
}
