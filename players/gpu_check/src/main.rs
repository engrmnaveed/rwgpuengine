//! The check that holds the wgpu renderer to the CPU reference renderer.
//!
//! For each reference scene it draws one render list with both renderers and
//! compares the pictures. There is no per-channel tolerance: a pixel that
//! differs must lie on an edge of the reference picture (the reference knows
//! who owns each pixel), and a scene may have only so many of them
//! (`budgets.toml`, `[engine.players] pixels_apart`).
//!
//! Run it through `cargo xtask gpu`, which also measures the players'
//! dependency and build budgets. Options when run by hand:
//!
//! ```text
//! --max-pixels N                    differing pixels allowed per scene (default 24)
//! --frame-budget-us N               limit for a frame of 50,000 boxes on a real GPU
//! --river-town-frame-budget-us N    limit for a finished River Town frame on a real GPU
//! --look-frame-budget-us N          limit for a Lantern Quarter 1080p frame on a real GPU
//! --scene TEXT          only scenes whose name contains TEXT
//! --pictures            write every scene's pictures, not only failing ones
//! --study               measure the options of ADR 0021 on this adapter
//! --no-timing           skip the frame times
//! --random N            N random scenes and N random scenes of shapes instead
//!                       of the fixed ones
//! --web-frames DIR      only compare the web player's frames in DIR with the
//!                       reference (written by the browser check; no GPU here)
//! --look-limits S,F,M   the open world's tolerance (ADR 0037): structure
//!                       pixels apart, pixels more than 8 levels apart per
//!                       million, mean levels apart in thousandths
//!                       (default 64,1000,500)
//! ```
//!
//! A scene with a look (an open world's) is held twice: its structure, the
//! same list drawn without the look, by the rule above with the template's
//! number of pixels; and its look by the template's tolerance: at most 0.1 %
//! of pixels more than 8 levels apart in any channel (and so at most that
//! many off an edge between faces), the mean under half a level.
//!
//! wgpu's own variables choose the adapter: `WGPU_BACKEND` (vulkan, metal,
//! dx12), and here also `WGPU_ADAPTER_NAME` (part of the name) and
//! `WGPU_FORCE_FALLBACK_ADAPTER=1` (software adapters only).

// This tool measures wall-clock time on purpose; the ban is for the engine.
#![allow(clippy::disallowed_methods)]

mod player;
mod probe;
mod scenes;
#[path = "../../../xtask/src/town.rs"]
mod town;
mod web;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use rwgpuengine_gpu::{Blend, CardDepth, Columns, FaceColor, IsoDepth, Options, Origin, Renderer, wgpu};
use rwgpuengine_render::{Frame, Projected, RenderList, image::encode_png, project, render};

use scenes::Scene;

/// The game code an example runs with (ADR 0034): its own for an example
/// with code, none for the rest.
pub fn game_for(example: &str) -> rwgpuengine_runtime::Game {
    match example {
        "river_town" => river_town::game(),
        "tiny_town_stroll" => tiny_town_stroll::game(),
        "car_yard" => car_yard::game(),
        "lantern_quarter" => lantern_quarter::game(),
        "larkmoor" => larkmoor::game(),
        "tidecross" => tidecross::game(),
        _ => rwgpuengine_runtime::Game::data_only(),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("gpu check: FAILED: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The open world's tolerance (ADR 0037, Q21): `[template.open-world.players]`.
#[derive(Clone, Copy, Debug)]
pub struct LookLimits {
    /// Pixels apart in the structure (the list drawn without its look), all on an edge.
    pub structure: usize,
    /// Pixels more than 8 levels apart in a channel, per million; and of
    /// them, those off an edge between faces.
    pub far_ppm: u64,
    /// The mean of each pixel's largest channel difference, in thousandths of a level.
    pub mean_milli: u64,
}

struct Args {
    max_pixels: usize,
    look: LookLimits,
    frame_budget_us: u64,
    river_town_frame_budget_us: u64,
    look_frame_budget_us: u64,
    city_frame_budget_us: u64,
    only: Option<String>,
    pictures: bool,
    study: bool,
    timing: bool,
    random: u64,
    city_bench: bool,
    district_bench: bool,
    look_parts_bench: bool,
    skin_bench: bool,
    out: PathBuf,
    web_frames: Option<PathBuf>,
}

/// The repository: the nearest folder at or above the current one that holds
/// `budgets.toml` (else the current folder). Found when the check runs, not
/// when it is built, so the program holds no path of the machine that built
/// it (ADR 0023).
fn root() -> PathBuf {
    let here = std::env::current_dir().unwrap_or_default();
    here.ancestors().find(|dir| dir.join("budgets.toml").is_file()).unwrap_or(&here).to_path_buf()
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        max_pixels: 24,
        look: LookLimits { structure: 64, far_ppm: 1_000, mean_milli: 500 },
        frame_budget_us: 4_000,
        river_town_frame_budget_us: 2_000,
        look_frame_budget_us: 4_000,
        city_frame_budget_us: 6_000,
        only: None,
        pictures: false,
        study: false,
        timing: true,
        random: 0,
        city_bench: false,
        district_bench: false,
        look_parts_bench: false,
        skin_bench: false,
        out: root().join("target/gpu-check"),
        web_frames: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--max-pixels" => {
                a.max_pixels = value("--max-pixels")?.parse().map_err(|e| format!("--max-pixels: {e}"))?
            }
            "--frame-budget-us" => {
                a.frame_budget_us =
                    value("--frame-budget-us")?.parse().map_err(|e| format!("--frame-budget-us: {e}"))?
            }
            "--river-town-frame-budget-us" => {
                a.river_town_frame_budget_us = value("--river-town-frame-budget-us")?
                    .parse()
                    .map_err(|e| format!("--river-town-frame-budget-us: {e}"))?
            }
            "--city-frame-budget-us" => {
                a.city_frame_budget_us =
                    value("--city-frame-budget-us")?.parse().map_err(|e| format!("--city-frame-budget-us: {e}"))?;
            }
            "--look-frame-budget-us" => {
                a.look_frame_budget_us =
                    value("--look-frame-budget-us")?.parse().map_err(|e| format!("--look-frame-budget-us: {e}"))?
            }
            "--scene" => a.only = Some(value("--scene")?),
            "--out" => a.out = PathBuf::from(value("--out")?),
            "--pictures" => a.pictures = true,
            "--study" => a.study = true,
            "--no-timing" => a.timing = false,
            "--random" => a.random = value("--random")?.parse().map_err(|e| format!("--random: {e}"))?,
            "--city-bench" => a.city_bench = true,
            "--district-bench" => a.district_bench = true,
            "--look-parts-bench" => a.look_parts_bench = true,
            "--skin-bench" => a.skin_bench = true,
            "--web-frames" => a.web_frames = Some(PathBuf::from(value("--web-frames")?)),
            "--look-limits" => {
                let v = value("--look-limits")?;
                let n: Vec<u64> = v
                    .split(',')
                    .map(|w| w.parse::<u64>())
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("--look-limits: {e}"))?;
                let [structure, far_ppm, mean_milli] = n[..] else {
                    return Err("--look-limits needs three numbers: S,F,M".into());
                };
                a.look = LookLimits { structure: structure as usize, far_ppm, mean_milli };
            }
            other => return Err(format!("unknown option `{other}` (see the top of players/gpu_check/src/main.rs)")),
        }
    }
    Ok(a)
}

/// Run a future that never really waits: natively, wgpu's are ready at once.
fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: wgpu::AdapterInfo,
}

impl Gpu {
    /// Is this a real graphics card (not a software adapter)?
    fn real(&self) -> bool {
        self.info.device_type != wgpu::DeviceType::Cpu
    }
}

fn describe(info: &wgpu::AdapterInfo) -> String {
    format!(
        "{} ({:?}, {:?}; driver \"{}\", \"{}\")",
        info.name, info.backend, info.device_type, info.driver, info.driver_info
    )
}

fn gpu() -> Result<Gpu, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let fallback = std::env::var("WGPU_FORCE_FALLBACK_ADAPTER").is_ok_and(|v| v == "1");
    let adapter = match std::env::var("WGPU_ADAPTER_NAME") {
        Ok(want) => block_on(instance.enumerate_adapters(wgpu::Backends::all()))
            .into_iter()
            .find(|a| a.get_info().name.to_lowercase().contains(&want.to_lowercase())),
        Err(_) => block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: fallback,
            ..Default::default()
        }))
        .ok(),
    };
    let Some(adapter) = adapter else {
        return Err(format!(
            "no graphics adapter was found (WGPU_BACKEND={:?}, WGPU_ADAPTER_NAME={:?}, software only: {fallback}).\n\
             This check needs Vulkan, Metal or Direct3D 12. On Linux without a graphics card, install Mesa's \
             software Vulkan driver: `sudo apt-get install mesa-vulkan-drivers libvulkan1`.",
            std::env::var("WGPU_BACKEND").ok(),
            std::env::var("WGPU_ADAPTER_NAME").ok(),
        ));
    };
    let info = adapter.get_info();
    let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }))
            .map_err(|e| format!("{}: no device: {e}", describe(&info)))?;
    Ok(Gpu { device, queue, info })
}

/// Draw `list` and wait for the picture.
fn gpu_frame(gpu: &Gpu, renderer: &mut Renderer, list: &RenderList) -> Result<Vec<u8>, String> {
    renderer.draw(&gpu.device, &gpu.queue, list);
    let copy = renderer.copy_frame(&gpu.device, &gpu.queue).ok_or("nothing was drawn")?;
    gpu.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).map_err(|e| e.to_string())?;
    copy.take().ok_or("the frame did not arrive")?
}

/// How a GPU picture differs from the reference's.
#[derive(Default)]
struct Outcome {
    differing: usize,
    /// Differing pixels that are not on an edge of the reference picture.
    inside: usize,
    /// The first few, described.
    first: Vec<String>,
    /// 1 for each differing pixel.
    mask: Vec<u8>,
}

/// Is pixel (x, y) on an edge of the reference picture: does a neighbor have
/// another owner or another color?
fn on_edge(frame: &Frame, x: usize, y: usize) -> bool {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let at = |x: usize, y: usize| (frame.owner[y * w + x], &frame.rgba[(y * w + x) * 4..(y * w + x) * 4 + 4]);
    let me = at(x, y);
    for ny in y.saturating_sub(1)..(y + 2).min(h) {
        for nx in x.saturating_sub(1)..(x + 2).min(w) {
            if at(nx, ny) != me {
                return true;
            }
        }
    }
    false
}

fn compare(seen: &Projected, frame: &Frame, gpu: &[u8]) -> Outcome {
    let w = frame.width as usize;
    let mut out = Outcome { mask: vec![0; frame.owner.len()], ..Outcome::default() };
    for (i, (want, got)) in frame.rgba.as_chunks::<4>().0.iter().zip(gpu.as_chunks::<4>().0).enumerate() {
        if want == got {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let edge = on_edge(frame, x, y);
        out.differing += 1;
        out.inside += usize::from(!edge);
        out.mask[i] = 1;
        // Pixels inside a face are the ones worth reading first.
        if out.first.len() < 8 || (!edge && out.inside <= 8) {
            let owner = match frame.owner[i].checked_sub(1).map(|k| &seen.items[k as usize]) {
                None => "the background".to_string(),
                Some(item) => match item.entity {
                    Some(id) => format!("the {} of entity {id} at cell {:?}", item.part.name(), item.cell),
                    None => format!("the ground at cell {:?}", item.cell),
                },
            };
            let hex = |p: &[u8; 4]| format!("#{:02x}{:02x}{:02x}{:02x}", p[0], p[1], p[2], p[3]);
            out.first.push(format!(
                "({x}, {y}): reference {} gpu {}; the reference shows {owner}{}",
                hex(want),
                hex(got),
                if edge { "" } else { "; NOT on an edge" }
            ));
        }
    }
    out
}

/// How a picture drawn with a look differs from the reference's (ADR 0037).
#[derive(Default)]
pub struct LookOutcome {
    pixels: usize,
    /// Pixels more than 8 levels apart in some channel, and of them those
    /// not on an edge between faces of the reference.
    far: usize,
    far_inside: usize,
    /// The sum of each pixel's largest channel difference.
    sum: u64,
    /// The largest difference.
    worst: u8,
    first: Vec<String>,
    mask: Vec<u8>,
}

impl LookOutcome {
    fn per_million(&self, n: usize) -> u64 {
        (n as u64 * 1_000_000).div_ceil(self.pixels.max(1) as u64)
    }
    pub fn far_ppm(&self) -> u64 {
        self.per_million(self.far)
    }
    pub fn far_inside_ppm(&self) -> u64 {
        self.per_million(self.far_inside)
    }
    pub fn mean_milli(&self) -> u64 {
        (self.sum * 1000).div_ceil(self.pixels.max(1) as u64)
    }
    pub fn ok(&self, l: &LookLimits) -> bool {
        self.far_ppm() <= l.far_ppm && self.far_inside_ppm() <= l.far_ppm && self.mean_milli() < l.mean_milli
    }
    pub fn line(&self) -> String {
        format!(
            "look: {} more than 8 apart ({} per million, {} off an edge), mean {:.3}, the most {}",
            self.far,
            self.far_ppm(),
            self.far_inside,
            self.sum as f64 / self.pixels.max(1) as f64,
            self.worst
        )
    }
}

/// Is pixel (x, y) on an edge between faces of the reference: does a
/// neighbor show another owner or another face?
fn on_face_edge(frame: &Frame, x: usize, y: usize) -> bool {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let at = |x: usize, y: usize| (frame.owner[y * w + x], frame.faces.get(y * w + x).copied());
    let me = at(x, y);
    (y.saturating_sub(1)..(y + 2).min(h)).any(|ny| (x.saturating_sub(1)..(x + 2).min(w)).any(|nx| at(nx, ny) != me))
}

pub fn look_compare(frame: &Frame, gpu: &[u8]) -> LookOutcome {
    let w = frame.width as usize;
    let mut out = LookOutcome { pixels: frame.owner.len(), mask: vec![0; frame.owner.len()], ..LookOutcome::default() };
    for (i, (want, got)) in frame.rgba.as_chunks::<4>().0.iter().zip(gpu.as_chunks::<4>().0).enumerate() {
        let d = (0..3).map(|c| want[c].abs_diff(got[c])).max().unwrap_or(0);
        out.sum += u64::from(d);
        out.worst = out.worst.max(d);
        if d <= 8 {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let edge = on_face_edge(frame, x, y);
        out.far += 1;
        out.far_inside += usize::from(!edge);
        out.mask[i] = 1;
        if out.first.len() < 8 {
            let hex = |p: &[u8; 4]| format!("#{:02x}{:02x}{:02x}", p[0], p[1], p[2]);
            out.first.push(format!(
                "({x}, {y}): reference {} gpu {}, {d} apart{}",
                hex(want),
                hex(got),
                if edge { "" } else { "; NOT on an edge" }
            ));
        }
    }
    out
}

/// The reference picture, the GPU's, and the reference dimmed with every
/// differing pixel in red.
fn write_pictures(dir: &Path, name: &str, frame: &Frame, gpu: &[u8], mask: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let file: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let mut diff = frame.rgba.clone();
    for (px, m) in diff.as_chunks_mut::<4>().0.iter_mut().zip(mask) {
        *px = if *m != 0 { [255, 0, 0, 255] } else { [px[0] / 3 + 40, px[1] / 3 + 40, px[2] / 3 + 40, 255] };
    }
    for (kind, bytes) in [("reference", &frame.rgba), ("gpu", &gpu.to_vec()), ("diff", &diff)] {
        let png = encode_png(frame.width, frame.height, bytes)?;
        let path = dir.join(format!("{file}.{kind}.png"));
        std::fs::write(&path, png).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Median milliseconds for `frame`, over up to `max` runs; a slow adapter
/// stops after `budget_ms` once it has three.
fn timed(max: usize, budget_ms: f64, mut frame: impl FnMut()) -> (f64, usize) {
    let start = Instant::now();
    let mut v = Vec::new();
    while v.len() < max && (v.len() < 3 || start.elapsed().as_secs_f64() * 1e3 < budget_ms) {
        let t = Instant::now();
        frame();
        v.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let n = v.len();
    (median(v), n)
}

/// Draw the list and wait until the GPU has finished it.
fn draw_and_wait(gpu: &Gpu, renderer: &mut Renderer, list: &RenderList) {
    let index = renderer.draw(&gpu.device, &gpu.queue, list);
    gpu.device.poll(wgpu::PollType::Wait { submission_index: Some(index), timeout: None }).expect("poll");
}

/// Attempts at a GPU frame time before it is over for good (same rule as
/// `xtask/src/budgets.rs::ATTEMPTS`): noise on a shared runner only adds time.
const TIMING_ATTEMPTS: usize = 3;

/// Measure a frame time (microseconds) up to [`TIMING_ATTEMPTS`] times,
/// stopping as soon as an attempt is within `limit_us` (or when `enforced` is
/// false, e.g. on a software adapter). Returns every attempt made, the least
/// of them, and the payload from the best attempt.
fn measure_with_retries<T, E>(
    label: &str,
    limit_us: u64,
    enforced: bool,
    mut run_once: impl FnMut(usize) -> Result<(u64, T), E>,
) -> Result<(Vec<u64>, u64, T), E> {
    let mut attempts = Vec::with_capacity(TIMING_ATTEMPTS);
    let mut best: Option<(u64, T)> = None;
    for attempt in 1..=TIMING_ATTEMPTS {
        let (us, payload) = run_once(attempt)?;
        attempts.push(us);
        if best.as_ref().is_none_or(|(b, _)| us < *b) {
            best = Some((us, payload));
        }
        if !enforced || us <= limit_us {
            break;
        }
        if attempt < TIMING_ATTEMPTS {
            println!(
                "       over: {label} {us} us > {limit_us} us; measuring again ({} of {TIMING_ATTEMPTS})",
                attempt + 1
            );
        }
    }
    let (least, payload) = best.expect("TIMING_ATTEMPTS >= 1");
    Ok((attempts, least, payload))
}

/// Space-separated attempts for `results.txt` (one number when measured once,
/// matching the previous format).
fn format_attempts(attempts: &[u64]) -> String {
    attempts.iter().map(u64::to_string).collect::<Vec<_>>().join(" ")
}

/// Frame times of the generated town: (nothing uploaded, every instance
/// uploaded again), in milliseconds.
fn town_times(gpu: &Gpu, options: Options, boxes: usize, iso: bool) -> Result<(f64, f64, usize), String> {
    let list = scenes::town_list(boxes, iso)?;
    list_times(gpu, options, &list)
}

/// Frame times of a list: (nothing uploaded, every instance uploaded
/// again), in milliseconds, and the frames the first took.
fn list_times(gpu: &Gpu, options: Options, list: &RenderList) -> Result<(f64, f64, usize), String> {
    let mut renderer = Renderer::new(&gpu.device, options);
    timed(10, 1_000.0, || draw_and_wait(gpu, &mut renderer, list));
    let (still, n) = timed(60, 3_000.0, || draw_and_wait(gpu, &mut renderer, list));
    // A list that differs in one color each frame: all of it is packed and sent again.
    let mut moving = list.clone();
    let mut tick = 0u8;
    let (changed, _) = timed(60, 3_000.0, || {
        tick = tick.wrapping_add(1);
        moving.instances[0].color.r = tick;
        draw_and_wait(gpu, &mut renderer, &moving);
    });
    Ok((still, changed, n))
}

/// The town through an iso camera that turns a little every frame.
fn iso_turning(gpu: &Gpu, boxes: usize) -> Result<f64, String> {
    let mut list = scenes::town_list(boxes, true)?;
    let mut renderer = Renderer::new(&gpu.device, Options::default());
    timed(10, 1_000.0, || draw_and_wait(gpu, &mut renderer, &list));
    let mut tick = 0u32;
    let (ms, _) = timed(60, 3_000.0, || {
        tick += 1;
        list.camera.turn = (tick % 100) as f32 / 10.0;
        draw_and_wait(gpu, &mut renderer, &list);
    });
    Ok(ms)
}

struct Row {
    name: String,
    differing: usize,
    inside: usize,
    ok: bool,
    /// A scene with a look: its look's numbers (far per million, far off an
    /// edge per million, mean in thousandths); `differing` is its structure's.
    look: Option<[u64; 3]>,
}

/// Compare every scene under `options`. Pictures of failing scenes (or of
/// all, with `pictures`) go to `out`.
fn check(gpu: &Gpu, options: Options, scenes: &[Scene], a: &Args, loud: bool) -> Result<Vec<Row>, String> {
    let mut renderer = Renderer::new(&gpu.device, options);
    let mut rows = Vec::new();
    for scene in scenes {
        if scene.list.look.is_some() {
            rows.push(check_look(gpu, &mut renderer, scene, a, loud)?);
            continue;
        }
        let seen = project(&scene.list);
        let frame = render(&seen);
        let got = gpu_frame(gpu, &mut renderer, &scene.list)?;
        if got.len() != frame.rgba.len() {
            return Err(format!(
                "{}: the GPU frame has {} bytes, the reference {}",
                scene.name,
                got.len(),
                frame.rgba.len()
            ));
        }
        let outcome = compare(&seen, &frame, &got);
        let ok = outcome.inside == 0 && outcome.differing <= a.max_pixels;
        if loud {
            let stats = renderer.stats();
            println!(
                "{} {:<44} {:>4} x {:<4} {:>6} apart, {:>5} not on an edge   ({} passes, {} draws)",
                if ok { "ok  " } else { "FAIL" },
                scene.name,
                frame.width,
                frame.height,
                outcome.differing,
                outcome.inside,
                stats.passes,
                stats.draws
            );
            if !ok {
                for line in &outcome.first {
                    println!("       {line}");
                }
            }
            if !ok || a.pictures {
                write_pictures(&a.out, &scene.name, &frame, &got, &outcome.mask)?;
                if let Some(source) = &scene.source {
                    let file: String =
                        scene.name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                    std::fs::write(a.out.join(format!("{file}.toml")), source).map_err(|e| e.to_string())?;
                }
            }
        }
        rows.push(Row {
            name: scene.name.clone(),
            differing: outcome.differing,
            inside: outcome.inside,
            ok,
            look: None,
        });
    }
    Ok(rows)
}

/// A scene with a look (ADR 0037): its structure (the list drawn without the
/// look) by the edge rule with the template's number of pixels, then its
/// look by the template's tolerance.
fn check_look(gpu: &Gpu, renderer: &mut Renderer, scene: &Scene, a: &Args, loud: bool) -> Result<Row, String> {
    let mut flat = scene.list.clone();
    flat.look = None;
    let seen = project(&flat);
    let frame = render(&seen);
    let got = gpu_frame(gpu, renderer, &flat)?;
    let structure = compare(&seen, &frame, &got);
    let lit_seen = project(&scene.list);
    let lit = render(&lit_seen);
    let lit_got = gpu_frame(gpu, renderer, &scene.list)?;
    let look = look_compare(&lit, &lit_got);
    let ok = structure.inside == 0 && structure.differing <= a.look.structure && look.ok(&a.look);
    if loud {
        println!(
            "{} {:<44} {:>4} x {:<4} {:>6} apart, {:>5} not on an edge; {}",
            if ok { "ok  " } else { "FAIL" },
            scene.name,
            frame.width,
            frame.height,
            structure.differing,
            structure.inside,
            look.line()
        );
        if !ok {
            for line in structure.first.iter().chain(&look.first) {
                println!("       {line}");
            }
        }
        if !ok || a.pictures {
            write_pictures(&a.out, &format!("{} structure", scene.name), &frame, &got, &structure.mask)?;
            write_pictures(&a.out, &scene.name, &lit, &lit_got, &look.mask)?;
        }
    }
    Ok(Row {
        name: scene.name.clone(),
        differing: structure.differing,
        inside: structure.inside,
        ok,
        look: Some([look.far_ppm(), look.far_inside_ppm(), look.mean_milli()]),
    })
}

fn run() -> Result<bool, String> {
    let a = args()?;
    if let Some(dir) = &a.web_frames {
        println!(
            "the web player's frames against the reference (limit: {} pixels apart, all of them on an edge)",
            a.max_pixels
        );
        let web::WebReport { count, worst, ok, per_file } = web::check(&root(), &a, dir)?;
        println!("{count} pictures; the most pixels apart in one: {worst}");
        std::fs::create_dir_all(&a.out).map_err(|e| format!("{}: {e}", a.out.display()))?;
        let mut out_text = format!("pixels_apart {worst}\n");
        for (file, apart) in &per_file {
            out_text.push_str(&format!("picture {file} {apart}\n"));
        }
        std::fs::write(a.out.join("web-results.txt"), out_text).map_err(|e| e.to_string())?;
        println!("\nweb frames: {}", if ok { "all green" } else { "FAILED" });
        return Ok(ok);
    }
    let gpu = gpu()?;
    println!("adapter: {}", describe(&gpu.info));
    if a.city_bench {
        let mut results = String::new();
        city_bench(&gpu, &a, &mut results)?;
        println!("{results}");
        return Ok(true);
    }
    if a.district_bench {
        return district_bench(&gpu);
    }
    if a.look_parts_bench {
        return look_parts_bench(&gpu);
    }
    if a.skin_bench {
        return skin_bench(&gpu);
    }
    // The macOS runner's fault (ADR 0037): which kinds of draw this adapter draws right.
    println!("{}", probe::draws(&gpu.device, &gpu.queue));
    let mut scenes = match a.random {
        0 => scenes::all(&root())?,
        // As many of boxes, tiles and cards, as many of shapes, and as many of models.
        n => (1..=n)
            .map(scenes::random)
            .chain((1..=n).map(scenes::random_shapes))
            .chain((1..=n).map(scenes::random_models))
            .collect::<Result<Vec<_>, _>>()?,
    };
    if let Some(only) = &a.only {
        scenes.retain(|s| s.name.contains(only.as_str()));
    }
    if a.study {
        return study(&gpu, &scenes, &a).map(|()| true);
    }

    println!("\nthe two renderers, scene by scene (limit: {} pixels apart, all of them on an edge)", a.max_pixels);
    let rows = check(&gpu, Options::default(), &scenes, &a, true)?;
    let failed: Vec<&Row> = rows.iter().filter(|r| !r.ok).collect();
    let worst = rows.iter().filter(|r| r.look.is_none()).map(|r| r.differing).max().unwrap_or(0);
    // The open world's scenes: the worst of each of the template's numbers.
    let looked: Vec<&Row> = rows.iter().filter(|r| r.look.is_some()).collect();
    let look_worst = |k: usize| looked.iter().filter_map(|r| r.look.map(|l| l[k])).max().unwrap_or(0);
    let structure_worst = looked.iter().map(|r| r.differing).max().unwrap_or(0);
    if !looked.is_empty() {
        println!(
            "{} scenes with a look: structure at most {structure_worst} apart (limit {}); look at most {} per million \
             more than 8 apart, {} of them off an edge (limit {}), mean at most {} thousandths (under {})",
            looked.len(),
            a.look.structure,
            look_worst(0),
            look_worst(1),
            a.look.far_ppm,
            look_worst(2),
            a.look.mean_milli
        );
    }
    println!(
        "\n{} scenes, {} failed; the most pixels apart in one scene: {worst}; pixels apart in all: {}",
        rows.len(),
        failed.len(),
        rows.iter().map(|r| r.differing).sum::<usize>()
    );
    let mut ok = failed.is_empty();
    let mut results = String::new();
    if !looked.is_empty() && a.random == 0 {
        results.push_str(&format!(
            "look_structure_pixels_apart {structure_worst}\nlook_far_ppm {}\nlook_far_inside_ppm {}\nlook_mean_milli {}\n",
            look_worst(0),
            look_worst(1),
            look_worst(2)
        ));
    }
    if !ok {
        println!("failed: {}", failed.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", "));
        println!("pictures (reference, gpu, diff) are in {}", a.out.display());
    }

    if a.timing && a.only.is_none() && a.random == 0 {
        println!("\nframe time, generated town at 1280 x 720 (median; the GPU has finished the frame)");
        for boxes in [5_000, 50_000] {
            if boxes == 50_000 {
                let list = scenes::town_list(boxes, false)?;
                let enforced = gpu.real() && a.frame_budget_us > 0;
                let (attempts, least_us, ()) =
                    measure_with_retries("gpu_frame_us", a.frame_budget_us, enforced, |attempt| {
                        let (still, changed, n) = list_times(&gpu, Options::default(), &list)?;
                        let tag = if attempt > 1 {
                            format!(" [attempt {attempt} of {TIMING_ATTEMPTS}]")
                        } else {
                            String::new()
                        };
                        println!(
                            "{boxes:>6} boxes: {still:>8.3} ms with nothing uploaded, {changed:>8.3} ms with every \
                             instance packed and uploaded again ({n} frames){tag}"
                        );
                        Ok::<_, String>(((still * 1e3).round() as u64, ()))
                    })?;
                results.push_str(&format!("gpu_frame_us {}\n", format_attempts(&attempts)));
                let limit = a.frame_budget_us as f64 / 1e3;
                if !gpu.real() {
                    println!("       not enforced: this is a software adapter (the limit on a real GPU is {limit} ms)");
                } else if enforced && least_us > a.frame_budget_us {
                    println!("       OVER the limit of {limit} ms");
                    ok = false;
                } else {
                    println!("       within the limit of {limit} ms");
                }
                // For comparison: in the iso view the sides write their depth per pixel too,
                // and a camera that moves has every instance's corner columns computed and sent again.
                let (iso, _, _) = town_times(&gpu, Options::default(), boxes, true)?;
                let turning = iso_turning(&gpu, boxes)?;
                println!(
                    "       the same town through the iso view: {iso:.3} ms; {turning:.3} ms while the camera turns"
                );
            } else {
                let (still, changed, n) = town_times(&gpu, Options::default(), boxes, false)?;
                println!(
                    "{boxes:>6} boxes: {still:>8.3} ms with nothing uploaded, {changed:>8.3} ms with every instance \
                     packed and uploaded again ({n} frames)"
                );
            }
        }
    }
    if a.timing && a.only.is_none() && a.random == 0 {
        // The finished River Town at 960 x 540, as its `town` playtest's first picture shows it
        // (docs/games/river-town.md, "Done when"). A budget row, held only on a real GPU.
        let list = scenes::river_town_list(&root())?;
        let enforced = gpu.real() && a.river_town_frame_budget_us > 0;
        let (attempts, least_us, ()) =
            measure_with_retries("river_town_gpu_frame_us", a.river_town_frame_budget_us, enforced, |attempt| {
                let (still, changed, n) = list_times(&gpu, Options::default(), &list)?;
                let tag =
                    if attempt > 1 { format!(" [attempt {attempt} of {TIMING_ATTEMPTS}]") } else { String::new() };
                println!(
                    "\nframe time, River Town finished, at 960 x 540: {still:.3} ms with nothing uploaded, \
                     {changed:.3} ms with every instance packed and uploaded again ({n} frames){tag}"
                );
                Ok::<_, String>(((still * 1e3).round() as u64, ()))
            })?;
        results.push_str(&format!("river_town_gpu_frame_us {}\n", format_attempts(&attempts)));
        if enforced && least_us > a.river_town_frame_budget_us {
            println!("       OVER the limit of {} ms", a.river_town_frame_budget_us as f64 / 1e3);
            ok = false;
        }
    }
    if a.timing && a.only.is_none() && a.random == 0 {
        // The open world's reference game (Lantern Quarter, ADR 0044) at 1920 x 1080, by day and by
        // night (Q30): 6x5 district, 120 cars, 300 skinned people, courier & car. Held on a real GPU
        // only; plus the GPU memory the renderer holds.
        println!("\nframe time, Lantern Quarter at 1920 x 1080 (median; the GPU has finished the frame)");
        let lists = scenes::lantern_quarter_lists(&root())?;
        let enforced = gpu.real() && a.look_frame_budget_us > 0;
        let mut memory = 0u64;
        let (attempts, least_us, ()) =
            measure_with_retries("look_gpu_frame_us", a.look_frame_budget_us, enforced, |attempt| {
                let mut worst = 0.0f64;
                let tag =
                    if attempt > 1 { format!(" [attempt {attempt} of {TIMING_ATTEMPTS}]") } else { String::new() };
                for (hour, list) in &lists {
                    let mut renderer = Renderer::new(&gpu.device, Options::default());
                    timed(5, 1_000.0, || draw_and_wait(&gpu, &mut renderer, list));
                    let (still, n) = timed(60, 3_000.0, || draw_and_wait(&gpu, &mut renderer, list));
                    memory = memory.max(renderer.memory_bytes());
                    println!(
                        "{hour:>6}: {still:>8.3} ms with nothing uploaded ({n} frames); {} bytes of GPU memory{tag}",
                        renderer.memory_bytes()
                    );
                    worst = worst.max(still);
                }
                Ok::<_, String>(((worst * 1e3).round() as u64, ()))
            })?;
        results
            .push_str(&format!("look_gpu_frame_us {}\nlook_gpu_memory_bytes {memory}\n", format_attempts(&attempts)));
        if enforced && least_us > a.look_frame_budget_us {
            println!("       OVER the limit of {} ms", a.look_frame_budget_us as f64 / 1e3);
            ok = false;
        }
    }
    if a.timing && a.only.is_none() && a.random == 0 {
        if gpu.real() {
            city_bench(&gpu, &a, &mut results)?;
        }
        // A town of shapes (ADR 0029): one mesh for each of its 24 models, an instance a building.
        // Printed, not a budget; a software adapter draws the smaller town only.
        println!("\nframe time, generated town of shapes at 1280 x 720 (median; the GPU has finished the frame)");
        for buildings in [5_000, 50_000] {
            if buildings > 5_000 && !gpu.real() {
                continue;
            }
            let (still, changed, n) =
                list_times(&gpu, Options::default(), &scenes::shaped_town_list(buildings, false)?)?;
            let (iso, _, _) = list_times(&gpu, Options::default(), &scenes::shaped_town_list(buildings, true)?)?;
            println!(
                "{buildings:>6} buildings: {still:>8.3} ms with nothing uploaded, {changed:>8.3} ms with every instance \
                 packed and uploaded again, {iso:.3} ms through the iso view ({n} frames)"
            );
        }
    }
    if a.only.is_none() && a.random == 0 {
        match drive_memory_check(&gpu, 20) {
            Ok(drive) => {
                let peak = drive.peak_gpu();
                results.push_str(&format!("drive_gpu_memory_bytes {peak}\n"));
                if !drive.flat() {
                    println!(
                        "FAILED: two-lap drive memory grew after lap 1 (GPU {} -> {}, CPU {} -> {})",
                        drive.l1.peak_gpu, drive.l2.peak_gpu, drive.l1.peak_cpu, drive.l2.peak_cpu
                    );
                    ok = false;
                }
            }
            Err(e) => {
                println!("\ntwo-lap drive memory: FAILED: {e}");
                ok = false;
            }
        }
    }
    if a.only.is_none() && a.random == 0 {
        match present_check(&gpu, &scenes) {
            Ok(()) => println!(
                "\nshowing the frame: its own size gives its bytes; twice the size gives each pixel four times; an \
                 sRGB target gets them to within a level"
            ),
            Err(e) => {
                println!("\nshowing the frame: FAILED: {e}");
                ok = false;
            }
        }
    }
    let mut worst = worst;
    if a.only.is_none() && a.random == 0 {
        println!(
            "\nthe native player: each example playtest replayed by its loop, with no window (the state must be the \
             engine's; the last frame drawn within {} pixels of the reference)",
            a.max_pixels
        );
        let replayed = player::check(&root(), &a)?;
        let failed: Vec<&str> = replayed.iter().filter(|r| !r.ok).map(|r| r.name.as_str()).collect();
        worst = worst.max(replayed.iter().map(|r| r.differing).max().unwrap_or(0));
        println!("{} playtests, {} failed", replayed.len(), failed.len());
        if !failed.is_empty() {
            println!("failed: {}", failed.join(", "));
            ok = false;
        }
    }
    // For `cargo xtask gpu`, which puts these next to the other budgets.
    results.push_str(&format!("pixels_apart {worst}\nreal_gpu {}\n", u8::from(gpu.real())));
    std::fs::create_dir_all(&a.out).map_err(|e| format!("{}: {e}", a.out.display()))?;
    std::fs::write(a.out.join("results.txt"), results).map_err(|e| e.to_string())?;
    println!("\ngpu check: {}", if ok { "all green" } else { "FAILED" });
    Ok(ok)
}

/// `Renderer::present` onto a texture: at the frame's own size the target
/// gets the frame's bytes, and at twice the size each pixel becomes four. A
/// target that encodes sRGB gets the same bytes to within one level.
fn present_check(gpu: &Gpu, scenes: &[Scene]) -> Result<(), String> {
    let Some(scene) = scenes.first() else { return Ok(()) };
    let mut renderer = Renderer::new(&gpu.device, Options::default());
    let want = gpu_frame(gpu, &mut renderer, &scene.list)?;
    let (w, h) = renderer.size().ok_or("no frame")?;
    use wgpu::TextureFormat::{Rgba8Unorm, Rgba8UnormSrgb};
    for (scale, format, slack) in [(1u32, Rgba8Unorm, 0u8), (2, Rgba8Unorm, 0), (1, Rgba8UnormSrgb, 1)] {
        let size = wgpu::Extent3d { width: w * scale, height: h * scale, depth_or_array_layers: 1 };
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        renderer
            .present(&gpu.device, &gpu.queue, &target.create_view(&Default::default()), format, None, false)
            .ok_or("nothing to present")?;
        let row = (size.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: row as u64 * size.height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(size.height),
                },
            },
            size,
        );
        gpu.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        gpu.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).map_err(|e| e.to_string())?;
        let got = buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
        for y in 0..size.height {
            for x in 0..size.width {
                let at = (y * row + x * 4) as usize;
                let from = (((y / scale) * w + x / scale) * 4) as usize;
                let (got, want) = (&got[at..at + 4], &want[from..from + 4]);
                if got.iter().zip(want).any(|(a, b)| a.abs_diff(*b) > slack) {
                    return Err(format!(
                        "onto {format:?} at {scale} times the size, pixel ({x}, {y}) is {got:?}, the frame has {want:?}"
                    ));
                }
            }
        }
    }
    Ok(())
}

/// The options ADR 0021 chose between, measured on this adapter: pixels
/// apart over all scenes, and the frame time of the town.
///
/// The CPU reference does not depend on GPU `Options`, and the study measures
/// structure differences (`differing`, `inside`, i.e. flat geometry without the
/// look pass), so each scene's CPU reference is rendered once and reused across
/// all eight GPU option variants.
fn study(gpu: &Gpu, scenes: &[Scene], a: &Args) -> Result<(), String> {
    let chosen = Options::default();
    let variants: [(&str, Options); 8] = [
        ("chosen", chosen),
        ("color: rounded in the shader", Options { color: FaceColor::Shader, ..chosen }),
        ("see-through: the GPU's blender", Options { blend: Blend::Hardware, ..chosen }),
        ("cards: the anchor's depth everywhere", Options { cards: CardDepth::Anchor, ..chosen }),
        ("corners: measured from the world's origin", Options { origin: Origin::World, ..chosen }),
        ("iso depth: a straight line to 1..0", Options { iso_depth: IsoDepth::Line, ..chosen }),
        ("iso corner columns: projected by the GPU", Options { columns: Columns::Projected, ..chosen }),
        ("chosen, again", chosen),
    ];
    let refs: Vec<(String, RenderList, Projected, Frame)> = scenes
        .iter()
        .map(|s| {
            let mut list = s.list.clone();
            list.look = None;
            let seen = project(&list);
            let frame = render(&seen);
            (s.name.clone(), list, seen, frame)
        })
        .collect();
    let boxes = if gpu.real() { 50_000 } else { 5_000 };
    println!("\noptions on this adapter: pixels apart over {} scenes, and a frame of {boxes} boxes", scenes.len());
    println!("{:<44} {:>8} {:>10} {:>8} {:>12}", "option", "apart", "not edge", "scenes", "frame ms");
    for (name, options) in variants {
        let mut renderer = Renderer::new(&gpu.device, options);
        let mut rows = Vec::with_capacity(refs.len());
        for (scene_name, list, seen, frame) in &refs {
            let got = gpu_frame(gpu, &mut renderer, list)?;
            if got.len() != frame.rgba.len() {
                return Err(format!(
                    "{scene_name}: the GPU frame has {} bytes, the reference {}",
                    got.len(),
                    frame.rgba.len()
                ));
            }
            let outcome = compare(seen, frame, &got);
            rows.push(Row {
                name: scene_name.clone(),
                differing: outcome.differing,
                inside: outcome.inside,
                ok: outcome.inside == 0 && outcome.differing <= a.max_pixels,
                look: None,
            });
        }
        let frame = if a.timing { format!("{:.3}", town_times(gpu, options, boxes, false)?.0) } else { "-".into() };
        println!(
            "{name:<44} {:>8} {:>10} {:>8} {frame:>12}",
            rows.iter().map(|r| r.differing).sum::<usize>(),
            rows.iter().map(|r| r.inside).sum::<usize>(),
            rows.iter().filter(|r| r.differing > 0).count(),
        );
        for r in rows.iter().filter(|r| r.differing > 0) {
            println!("    {:<44} {:>6} {:>10}", r.name, r.differing, r.inside);
        }
    }
    gaps(gpu, a)?;
    // What projecting every corner on the CPU would cost, as the reference does.
    let list = scenes::town_list(boxes, false)?;
    let (ms, _) = timed(10, 2_000.0, || {
        std::hint::black_box(project(&list));
    });
    println!("\nfor comparison, the reference's own projection of {boxes} boxes on the CPU: {ms:.3} ms per frame");
    Ok(())
}

/// The case the gate leaves out, because there the reference's own picture
/// is decided by rounding (ADR 0021): two boxes in one cell, whose sides
/// coincide. For each camera: the red box's pixels in each picture, and how
/// far apart the two pictures are.
fn gaps(gpu: &Gpu, a: &Args) -> Result<(), String> {
    println!("\noutside the gate: two faces that are not level, in one plane (red pixels in each picture)");
    println!("{:<78} {:>10} {:>10} {:>8} {:>10}", "case", "reference", "gpu", "apart", "not edge");
    let mut renderer = Renderer::new(&gpu.device, Options::default());
    let red = |rgba: &[u8]| rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 100 && p[1] == 0 && p[2] == 0).count();
    for (name, scenes) in scenes::gaps()? {
        for scene in scenes {
            let seen = project(&scene.list);
            let frame = render(&seen);
            let got = gpu_frame(gpu, &mut renderer, &scene.list)?;
            let outcome = compare(&seen, &frame, &got);
            println!(
                "{:<78} {:>10} {:>10} {:>8} {:>10}",
                format!("{name}, {}{}", scene.name, if scenes::upright_tie(&scene.list) { " (a tie)" } else { "" }),
                red(&frame.rgba),
                red(&got),
                outcome.differing,
                outcome.inside
            );
            if a.pictures {
                write_pictures(&a.out, &format!("gap {name} {}", scene.name), &frame, &got, &outcome.mask)?;
            }
        }
    }
    Ok(())
}

fn process_rss_bytes() -> Option<u64> {
    let pid = std::process::id().to_string();
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid]).output().ok()?;
    let kb: u64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    Some(kb * 1024)
}

/// Measure the whole map separately from the three scripted views. Reframe
/// after replay so the inputs retain their original screen coordinates.
fn city_bench(gpu: &Gpu, a: &Args, results: &mut String) -> Result<(), String> {
    use rwgpuengine_runtime::{Session, SessionConfig};
    let world = scenes::city_overview()?;
    let peak = time_city(gpu, "city_gpu_frame_us", &[("8 km", world)], a.city_frame_budget_us, results)?;
    let files = rwgpuengine_data::Vfs::from_dir(&root().join("examples/larkmoor")).map_err(|e| e.to_string())?;
    let cfg = SessionConfig { script: Some("tests/overview.toml".into()), ..SessionConfig::default() };
    let mut game = Session::load(&files, &cfg, larkmoor::game()).map_err(|d| format!("{d:?}"))?;
    let mut views = Vec::new();
    let shots = game.playtest.as_ref().unwrap().shots.clone();
    for shot in &shots {
        game.run_to(shot.frame.unwrap_or_else(|| game.script_frames().unwrap()));
        let saved = game.view;
        game.view.width = 1920;
        game.view.height = 1080;
        game.view.pivot = [960.0, 540.0];
        views.push((shot.reference.as_str(), game.render_list(false)));
        game.view = saved;
    }
    if views.len() != 3 || !game.limit_diagnostics().is_empty() {
        return Err(format!("expected three Larkmoor views: {:?}", game.limit_diagnostics()));
    }
    let bytes = time_city(gpu, "larkmoor_gpu_frame_us", &views, a.look_frame_budget_us, results)?;
    results.push_str(&format!("city_gpu_memory_bytes {}\n", peak.max(bytes)));
    Ok(())
}

fn time_city(
    gpu: &Gpu,
    label: &str,
    views: &[(&str, RenderList)],
    budget: u64,
    results: &mut String,
) -> Result<u64, String> {
    let mut memory = 0u64;
    let (attempts, _, ()) = measure_with_retries(label, budget, gpu.real(), |_| {
        let mut worst = 0;
        for (name, list) in views {
            let mut renderer = Renderer::new(&gpu.device, Options::default());
            let start = Instant::now();
            draw_and_wait(gpu, &mut renderer, list);
            let cold = start.elapsed().as_secs_f64() * 1000.0;
            timed(4, 1000.0, || draw_and_wait(gpu, &mut renderer, list));
            let (median, n) = timed(60, 3000.0, || draw_and_wait(gpu, &mut renderer, list));
            memory = memory.max(renderer.memory_bytes());
            worst = worst.max((median * 1e3).round() as u64);
            println!(
                "{name}: first draw {cold:.2} ms, median {median:.3} ms ({n} frames), {} bytes on GPU",
                renderer.memory_bytes()
            );
        }
        Ok::<_, String>((worst, ()))
    })?;
    results.push_str(&format!("{label} {}\n", format_attempts(&attempts)));
    Ok(memory)
}

/// Measure all N2 district & streaming metrics on this GPU (ADR 0039):
/// - first frame from files (6x5 district, < 1 s),
/// - chunk listing/building times and whole-district simulation step time,
/// - 1920x1080 GPU frame time (day & night, < 4 ms) and GPU memory (< 400 MB),
/// - two-lap scripted drive across a 24x20 multi-district city proving CPU,
///   GPU and process memory stay flat after lap 1 and peak < 400 MB.
fn district_bench(gpu: &Gpu) -> Result<bool, String> {
    use rwgpuengine_data::Vfs;
    use rwgpuengine_render::RenderList;
    use rwgpuengine_runtime::{Game, Session, SessionConfig};

    println!("\n=== N2 District & Streaming Benchmark ===");
    let dir = root().join("examples/district");
    let cfg = SessionConfig::default();

    // 1. Cold load + first GPU frame from files (native 640x360).
    let t0 = Instant::now();
    let vfs = Vfs::from_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let sess = Session::load(&vfs, &cfg, Game::default()).map_err(|d| format!("load: {d:?}"))?;
    let t_load = t0.elapsed();
    let t_list0 = Instant::now();
    let list_native = sess.render_list(false);
    let t_cold_list = t_list0.elapsed();
    let t_warm0 = Instant::now();
    let _ = sess.render_list(false);
    let t_warm_list = t_warm0.elapsed();
    let mut renderer = Renderer::new(&gpu.device, Options::default());
    let t_gpu0 = Instant::now();
    draw_and_wait(gpu, &mut renderer, &list_native);
    let t_first_gpu = t_gpu0.elapsed();
    let t_total_first = t0.elapsed();
    let stats = sess.stream_stats();
    println!(
        "6x5 district (545 x 358 m, {} buildings, {} chunks, {} CPU chunk bytes):",
        sess.world.district.as_ref().map_or(0, |d| d.lots.len()),
        stats.active_chunks,
        stats.active_bytes
    );
    println!(
        "  load + world build: {:.2} ms | cold list+chunks: {:.2} ms | warm list: {:.3} ms | first GPU draw: {:.2} ms | TOTAL first frame: {:.2} ms (budget 1000 ms)",
        t_load.as_secs_f64() * 1e3,
        t_cold_list.as_secs_f64() * 1e3,
        t_warm_list.as_secs_f64() * 1e3,
        t_first_gpu.as_secs_f64() * 1e3,
        t_total_first.as_secs_f64() * 1e3
    );

    // 2. Whole-district simulation step time (6x5 district + 100 bodies).
    let mut scene_100 = vfs.get("scenes/district.toml").ok_or("no scenes/district.toml")?.to_string();
    for i in 0..100u32 {
        let bx = (i % 6) as f64;
        let by = ((i / 6) % 5) as f64;
        let x = 7.0 + bx * 90.8 + ((i / 30) as f64) * 6.0;
        let y = 7.0 + by * 71.6;
        scene_100.push_str(&format!(
            "\n[[entity]]\nname = \"b{i}\"\nat = [{x:.1}, {y:.1}]\nheading = 0\nbody = {{ length = 4.4, width = 1.8, mass = 1200 }}\ndrive = {{}}\n"
        ));
    }
    let mut vfs_100 = vfs.clone();
    vfs_100.insert("scenes/district.toml", scene_100);
    let mut sess_100 = Session::load(&vfs_100, &cfg, Game::default()).map_err(|d| format!("load 100: {d:?}"))?;
    let idle = Default::default();
    for _ in 0..10 {
        sess_100.step(&idle);
    }
    let (step_ms, step_n) = timed(200, 1_500.0, || {
        sess_100.step(&idle);
    });
    println!(
        "  whole-district step (6x5 + 101 bodies): {:.3} ms ({:.1} us, {step_n} steps; budget 0.500 ms)",
        step_ms,
        step_ms * 1e3
    );

    // 3. 1920 x 1080 GPU frame time (day 14h, dusk 18.5h, night 22h) and GPU memory.
    let mut vfs_hd = vfs.clone();
    let proj_hd = vfs
        .get("rwgpu.toml")
        .ok_or("no rwgpu.toml")?
        .replace("width = 640", "width = 1920")
        .replace("height = 360", "height = 1080");
    vfs_hd.insert("rwgpu.toml", proj_hd);
    let sess_hd = Session::load(&vfs_hd, &cfg, Game::default()).map_err(|d| format!("load hd: {d:?}"))?;
    let base_hd = sess_hd.render_list(false);
    let mut worst_hd_ms = 0.0f64;
    let mut peak_hd_mem = 0u64;
    println!("\n1920 x 1080 GPU frame (median, GPU finished; budget 4.000 ms, memory 400 MB):");
    for (label, hour) in [("day (14 h)", 14.0f32), ("dusk (18.5 h)", 18.5), ("night (22 h)", 22.0)] {
        let mut list: RenderList = base_hd.clone();
        if let Some(l) = list.look.as_mut() {
            l.hour = hour;
        }
        let mut r = Renderer::new(&gpu.device, Options::default());
        timed(5, 1_000.0, || draw_and_wait(gpu, &mut r, &list));
        let (ms, n) = timed(60, 3_000.0, || draw_and_wait(gpu, &mut r, &list));
        let mem = r.memory_bytes();
        let cmem = r.chunk_memory_bytes();
        worst_hd_ms = worst_hd_ms.max(ms);
        peak_hd_mem = peak_hd_mem.max(mem);
        println!(
            "  {label:<14}: {ms:>6.3} ms ({n} frames) | GPU mem: {:.2} MB (chunks: {:.2} MB, {} chunks)",
            mem as f64 / (1024.0 * 1024.0),
            cmem as f64 / (1024.0 * 1024.0),
            r.chunk_count()
        );
    }

    // 4. Multi-district scripted drive: 24 x 20 blocks (16 districts, ~11,000 buildings), two full laps.
    let drive = drive_memory_check(gpu, 40)?;
    let ok = t_total_first.as_secs_f64() * 1e3 <= 1000.0
        && step_ms <= 0.5
        && worst_hd_ms <= 4.0
        && peak_hd_mem <= 400 * 1024 * 1024
        && drive.flat()
        && drive.peak_gpu() <= 400 * 1024 * 1024;
    println!("\ndistrict bench: {}", if ok { "ALL WITHIN BUDGETS" } else { "CHECK LIMITS" });
    Ok(ok)
}

/// One lap's peak memory readings during the multi-district streaming drive.
struct LapMemory {
    peak_cpu: usize,
    peak_gpu: u64,
    peak_chunk_gpu: u64,
    peak_chunks: usize,
    avg_ms: f64,
    rss: Option<u64>,
}

/// Two-lap drive memory result: lap 2 must not grow past lap 1 on CPU or GPU.
struct DriveMemory {
    l1: LapMemory,
    l2: LapMemory,
}

impl DriveMemory {
    fn flat(&self) -> bool {
        self.l2.peak_gpu <= self.l1.peak_gpu && self.l2.peak_cpu <= self.l1.peak_cpu
    }

    fn peak_gpu(&self) -> u64 {
        self.l1.peak_gpu.max(self.l2.peak_gpu)
    }
}

/// Two full laps across a 24 x 20 multi-district city (16 districts, ~11,000
/// buildings), streaming district chunks in and evicting them on every hop.
/// Proves CPU and GPU chunk memory stay flat after lap 1 and measures the peak
/// GPU memory held across the drive (`players.drive_gpu_memory_bytes`).
fn drive_memory_check(gpu: &Gpu, stops: usize) -> Result<DriveMemory, String> {
    use rwgpuengine_data::{CameraMove, CameraView, Vfs};
    use rwgpuengine_runtime::{Game, Session, SessionConfig};

    let dir = root().join("examples/district");
    let vfs = Vfs::from_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut city_scene = vfs.get("scenes/district.toml").ok_or("no scenes/district.toml")?.to_string();
    city_scene = city_scene.replace("blocks = [6, 5]", "blocks = [24, 20]\nrepeat = [6, 5]");
    let mut vfs_city = vfs.clone();
    vfs_city.insert("scenes/district.toml", city_scene);
    let cfg = SessionConfig::default();
    let t_city0 = Instant::now();
    let mut city = Session::load(&vfs_city, &cfg, Game::default()).map_err(|d| format!("load city: {d:?}"))?;
    let t_city_load = t_city0.elapsed();
    let size = city.world.district.as_ref().unwrap().def.size();
    let mut city_r = Renderer::new(&gpu.device, Options::default());
    let stop_xy = |k: usize| -> [f32; 2] {
        let t = (k % (stops / 2)) as f64 / (stops / 2) as f64;
        if k < stops / 2 {
            [(80.0 + t * (size[0] - 160.0)) as f32, (120.0 + t * (size[1] - 240.0)) as f32]
        } else {
            [(size[0] - 80.0 - t * (size[0] - 160.0)) as f32, (size[1] - 120.0 - t * (size[1] - 240.0)) as f32]
        }
    };
    let run_lap = |city: &mut Session, city_r: &mut Renderer| -> LapMemory {
        let (mut peak_cpu, mut peak_gpu, mut peak_chunk_gpu, mut peak_chunks) = (0usize, 0u64, 0u64, 0usize);
        let t0 = Instant::now();
        for k in 0..stops {
            let target = stop_xy(k);
            let cur = city.camera.center;
            city.move_camera(&CameraMove {
                view: Some(CameraView::Perspective),
                turn: 0.0,
                zoom: 0.0,
                pan: [target[0] - cur[0], target[1] - cur[1]],
            });
            let list = city.render_list(false);
            draw_and_wait(gpu, city_r, &list);
            peak_cpu = peak_cpu.max(city.stream_stats().active_bytes);
            peak_gpu = peak_gpu.max(city_r.memory_bytes());
            peak_chunk_gpu = peak_chunk_gpu.max(city_r.chunk_memory_bytes());
            peak_chunks = peak_chunks.max(city_r.chunk_count());
        }
        let avg_ms = t0.elapsed().as_secs_f64() * 1e3 / stops as f64;
        LapMemory { peak_cpu, peak_gpu, peak_chunk_gpu, peak_chunks, avg_ms, rss: process_rss_bytes() }
    };
    let l1 = run_lap(&mut city, &mut city_r);
    let l2 = run_lap(&mut city, &mut city_r);
    println!(
        "\n24x20 multi-district drive ({:.0} x {:.0} m, {} buildings, {} stops/lap, load {:.1} ms):",
        size[0],
        size[1],
        city.world.district.as_ref().unwrap().lots.len(),
        stops,
        t_city_load.as_secs_f64() * 1e3
    );
    println!(
        "  Lap 1: peak CPU chunks {:.2} MB | peak GPU mem {:.2} MB (chunks {:.2} MB, {} chunks) | RSS {:.2} MB | {:.2} ms/stop",
        l1.peak_cpu as f64 / (1024.0 * 1024.0),
        l1.peak_gpu as f64 / (1024.0 * 1024.0),
        l1.peak_chunk_gpu as f64 / (1024.0 * 1024.0),
        l1.peak_chunks,
        l1.rss.unwrap_or(0) as f64 / (1024.0 * 1024.0),
        l1.avg_ms
    );
    println!(
        "  Lap 2: peak CPU chunks {:.2} MB | peak GPU mem {:.2} MB (chunks {:.2} MB, {} chunks) | RSS {:.2} MB | {:.2} ms/stop",
        l2.peak_cpu as f64 / (1024.0 * 1024.0),
        l2.peak_gpu as f64 / (1024.0 * 1024.0),
        l2.peak_chunk_gpu as f64 / (1024.0 * 1024.0),
        l2.peak_chunks,
        l2.rss.unwrap_or(0) as f64 / (1024.0 * 1024.0),
        l2.avg_ms
    );
    Ok(DriveMemory { l1, l2 })
}

/// Measure each part of N4 (ADR 0041) on the 6x5 district at 1920 x 1080
/// (noon 14 h, dusk 18.5 h, night 22 h): baseline, +ao, +clouds, +bloom,
/// reinhard vs aces, and all parts together, reporting frame time and GPU memory.
fn look_parts_bench(gpu: &Gpu) -> Result<bool, String> {
    use rwgpuengine_data::Vfs;
    use rwgpuengine_render::LookCurve;
    use rwgpuengine_runtime::{Game, Session, SessionConfig};

    println!("\n=== N4 Look Part 2 Benchmark (6x5 district, 1920 x 1080) ===");
    let dir = root().join("examples/district");
    let mut vfs = Vfs::from_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let proj_hd = vfs
        .get("rwgpu.toml")
        .ok_or("no rwgpu.toml")?
        .replace("width = 640", "width = 1920")
        .replace("height = 360", "height = 1080");
    vfs.insert("rwgpu.toml", proj_hd);
    let cfg = SessionConfig { script: Some("tests/streets.toml".into()), ..SessionConfig::default() };
    let mut sess = Session::load(&vfs, &cfg, Game::default()).map_err(|d| format!("load: {d:?}"))?;
    sess.run_to(120);
    let base = sess.render_list(false);

    let variants: [(&str, bool, f32, f32, LookCurve); 6] = [
        ("baseline (ACES)", false, 0.0, 0.0, LookCurve::Aces),
        ("+ ao (half SSAO)", true, 0.0, 0.0, LookCurve::Aces),
        ("+ clouds (0.55)", false, 0.55, 0.0, LookCurve::Aces),
        ("+ bloom (0.28)", false, 0.0, 0.28, LookCurve::Aces),
        ("curve = reinhard", false, 0.0, 0.0, LookCurve::Reinhard),
        ("all N4 (ao+clouds+bloom)", true, 0.55, 0.28, LookCurve::Aces),
    ];

    let mut worst_all_ms = 0.0f64;
    let mut peak_mem = 0u64;
    for (hlabel, hour) in [("noon (14 h)", 14.0f32), ("dusk (18.5 h)", 18.5), ("night (22 h)", 22.0)] {
        println!("\n-- {hlabel} --");
        println!("{:<28} {:>9} {:>9} {:>9} {:>7}", "variant", "frame ms", "delta ms", "GPU MB", "passes");
        let mut base_ms = 0.0f64;
        for (i, &(label, ao, clouds, bloom, curve)) in variants.iter().enumerate() {
            let mut list = base.clone();
            if let Some(l) = list.look.as_mut() {
                l.hour = hour;
                l.ao = ao;
                l.clouds = clouds;
                l.bloom = bloom;
                l.curve = curve;
            }
            let mut r = Renderer::new(&gpu.device, Options::default());
            timed(5, 1_000.0, || draw_and_wait(gpu, &mut r, &list));
            let (ms, _n) = timed(60, 3_000.0, || draw_and_wait(gpu, &mut r, &list));
            if i == 0 {
                base_ms = ms;
            }
            let mem = r.memory_bytes();
            peak_mem = peak_mem.max(mem);
            if i == variants.len() - 1 {
                worst_all_ms = worst_all_ms.max(ms);
            }
            println!(
                "{label:<28} {:>9.3} {:>+9.3} {:>9.2} {:>7}",
                ms,
                ms - base_ms,
                mem as f64 / (1024.0 * 1024.0),
                r.stats().passes
            );
        }
    }
    let ok = worst_all_ms <= 4.0 && peak_mem <= 400 * 1024 * 1024;
    println!(
        "\nN4 all-on worst 1080p frame: {worst_all_ms:.3} ms (budget 4.000 ms) | peak GPU mem: {:.2} MB (budget 400 MB) -> {}",
        peak_mem as f64 / (1024.0 * 1024.0),
        if ok { "PASS" } else { "CHECK" }
    );

    struct N5Case {
        label: &'static str,
        hour: f32,
        ao: bool,
        clouds: f32,
        bloom: f32,
        wet: f32,
        reflect: bool,
        reflect_half: bool,
        light: bool,
    }
    println!("\n=== N5 Look Part 3 Benchmark (6x5 district, 1920 x 1080) ===");
    println!("{:<36} {:>9} {:>9} {:>7}", "variant", "frame ms", "GPU MB", "passes");
    let n5_variants = [
        N5Case {
            label: "noon: baseline (light=true)",
            hour: 14.0,
            ao: false,
            clouds: 0.0,
            bloom: 0.0,
            wet: 0.0,
            reflect: false,
            reflect_half: false,
            light: true,
        },
        N5Case {
            label: "noon: light=false",
            hour: 14.0,
            ao: false,
            clouds: 0.0,
            bloom: 0.0,
            wet: 0.0,
            reflect: false,
            reflect_half: false,
            light: false,
        },
        N5Case {
            label: "night: dry N4 (ao+clouds+bloom)",
            hour: 22.0,
            ao: true,
            clouds: 0.55,
            bloom: 0.28,
            wet: 0.0,
            reflect: false,
            reflect_half: false,
            light: true,
        },
        N5Case {
            label: "night: wet=1 (no SSR)",
            hour: 22.0,
            ao: true,
            clouds: 0.55,
            bloom: 0.28,
            wet: 1.0,
            reflect: false,
            reflect_half: false,
            light: true,
        },
        N5Case {
            label: "night: wet=1 + SSR full (no bloom)",
            hour: 22.0,
            ao: true,
            clouds: 0.55,
            bloom: 0.0,
            wet: 1.0,
            reflect: true,
            reflect_half: false,
            light: true,
        },
        N5Case {
            label: "night: wet=1 + SSR full + bloom",
            hour: 22.0,
            ao: true,
            clouds: 0.55,
            bloom: 0.28,
            wet: 1.0,
            reflect: true,
            reflect_half: false,
            light: true,
        },
        N5Case {
            label: "night: wet=1 + SSR half + bloom",
            hour: 22.0,
            ao: true,
            clouds: 0.55,
            bloom: 0.28,
            wet: 1.0,
            reflect: true,
            reflect_half: true,
            light: true,
        },
        N5Case {
            label: "day: wet=1 + SSR full + bloom",
            hour: 14.0,
            ao: true,
            clouds: 0.55,
            bloom: 0.28,
            wet: 1.0,
            reflect: true,
            reflect_half: false,
            light: true,
        },
        N5Case {
            label: "day: wet=1 + SSR half + bloom",
            hour: 14.0,
            ao: true,
            clouds: 0.55,
            bloom: 0.28,
            wet: 1.0,
            reflect: true,
            reflect_half: true,
            light: true,
        },
    ];
    let mut wet_night_full = 0.0f64;
    let mut wet_night_half = 0.0f64;
    let mut peak_n5_mem = 0u64;
    for c in &n5_variants {
        let label = c.label;
        let (hour, ao, clouds, bloom, wet, reflect, reflect_half, light) =
            (c.hour, c.ao, c.clouds, c.bloom, c.wet, c.reflect, c.reflect_half, c.light);
        let mut list = base.clone();
        if let Some(l) = list.look.as_mut() {
            l.hour = hour;
            l.ao = ao;
            l.clouds = clouds;
            l.bloom = bloom;
            l.wet = wet;
            l.reflect = reflect;
            l.reflect_half = reflect_half;
            l.light = light;
        }
        let mut r = Renderer::new(&gpu.device, Options::default());
        timed(5, 1_000.0, || draw_and_wait(gpu, &mut r, &list));
        let (ms, _n) = timed(60, 3_000.0, || draw_and_wait(gpu, &mut r, &list));
        let mem = r.memory_bytes();
        peak_n5_mem = peak_n5_mem.max(mem);
        if label == "night: wet=1 + SSR full + bloom" {
            wet_night_full = ms;
        }
        if label == "night: wet=1 + SSR half + bloom" {
            wet_night_half = ms;
        }
        println!("{label:<36} {:>9.3} {:>9.2} {:>7}", ms, mem as f64 / (1024.0 * 1024.0), r.stats().passes);
    }
    let n5_ok = wet_night_full <= 5.0 && wet_night_half <= 4.0 && peak_n5_mem <= 400 * 1024 * 1024;
    println!(
        "\nN5 wet night 1080p: full-res SSR {wet_night_full:.3} ms (limit 5.0 ms) | half-res SSR {wet_night_half:.3} ms (limit 4.0 ms) | peak GPU mem {:.2} MB (limit 400 MB) -> {}",
        peak_n5_mem as f64 / (1024.0 * 1024.0),
        if n5_ok { "PASS" } else { "CHECK" }
    );
    Ok(ok && n5_ok)
}

/// N6 benchmark (ADR 0043): posing 100 and 1,000 skinned 13-bone people on CPU
/// (study order of cost: 0.19 ms for 1,000) and drawing them at 1920 x 1080 on GPU.
fn skin_bench(gpu: &Gpu) -> Result<bool, String> {
    use rwgpuengine_data::Vfs;
    use rwgpuengine_render::skin::{Skeleton, pose_walk_into};
    use rwgpuengine_runtime::{Session, SessionConfig};
    let dir = root().join("examples/district");
    let vfs = Vfs::from_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let cfg = SessionConfig { script: Some("tests/walk.toml".into()), ..Default::default() };
    let mut s = Session::load(&vfs, &cfg, rwgpuengine_runtime::Game::data_only()).map_err(|d| format!("{d:?}"))?;
    s.run_to(20);
    let mut base = s.render_list(false);
    base.view.width = 1920;
    base.view.height = 1080;
    let walker_slot = base.models.iter().position(|m| m.skin_cell > 0.0).ok_or("no skinned model in walk.toml")?;
    let skel = Skeleton::from_shapes(&base.models[walker_slot].shapes, base.models[walker_slot].footprint)
        .ok_or("no skeleton in walker model")?;
    println!("\n=== N6 Skinned People Benchmark (13-bone skeleton, 1920 x 1080) ===");
    println!(
        "{:<10} {:>12} {:>14} {:>16} {:>16}",
        "people", "pose CPU ms", "bones bytes", "GPU static ms", "GPU upload ms"
    );
    let mut pose_1000_ms = 0.0f64;
    for count in [100usize, 1_000usize] {
        let mut bones = Vec::with_capacity(count * skel.len());
        let (pose_ms, _) = timed(200, 2_000.0, || {
            bones.clear();
            for k in 0..count {
                let phase = (k as f64 * 0.037) % 1.0;
                let heading = (k as f64 * 29.0) % 360.0;
                pose_walk_into(&skel, phase, heading, &mut bones);
            }
        });
        if count == 1_000 {
            pose_1000_ms = pose_ms;
        }
        let mut list = base.clone();
        // Replace skinned instances with `count` people around the camera center in a tight grid.
        let template_inst = *list.instances.iter().find(|i| i.skin_base != u32::MAX).ok_or("no skinned instance")?;
        list.instances.retain(|i| i.skin_base == u32::MAX);
        list.skin_bones.clear();
        let cols = (count as f64).sqrt().ceil() as usize;
        for k in 0..count {
            let gx = (k % cols) as f32 - cols as f32 * 0.5;
            let gy = (k / cols) as f32 - cols as f32 * 0.5;
            let sb = pose_walk_into(&skel, (k as f64 * 0.037) % 1.0, (k as f64 * 29.0) % 360.0, &mut list.skin_bones);
            let mut inst = template_inst;
            inst.pos = [base.camera.center[0] + gx * 1.4, base.camera.center[1] + gy * 1.4, 0.14];
            inst.skin_base = sb;
            inst.seq += k as u32 + 1;
            list.instances.push(inst);
        }
        let bones_bytes = list.skin_bones.len() * 48;
        let mut r = Renderer::new(&gpu.device, Options::default());
        timed(5, 1_000.0, || draw_and_wait(gpu, &mut r, &list));
        let (static_ms, _) = timed(40, 2_000.0, || draw_and_wait(gpu, &mut r, &list));
        let mut step = 0u64;
        let (upload_ms, _) = timed(40, 2_000.0, || {
            step += 1;
            list.skin_bones.clear();
            let off = step as f64 * 0.02;
            for k in 0..count {
                pose_walk_into(&skel, (k as f64 * 0.037 + off) % 1.0, (k as f64 * 29.0) % 360.0, &mut list.skin_bones);
            }
            draw_and_wait(gpu, &mut r, &list);
        });
        println!("{count:<10} {:>12.4} {:>14} {:>16.3} {:>16.3}", pose_ms, bones_bytes, static_ms, upload_ms);
    }
    println!(
        "\nN6 1,000 skinned people posed in {pose_1000_ms:.4} ms (study order: 0.19 ms) -> {}",
        if pose_1000_ms <= 0.5 { "PASS" } else { "CHECK" }
    );
    Ok(pose_1000_ms <= 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_frame_time_retries_up_to_three_times_and_keeps_the_least() {
        let run = |seq: &[u64], limit: u64, enforced: bool| {
            let mut i = 0;
            let (attempts, least, best_idx) = measure_with_retries("look_gpu_frame_us", limit, enforced, |attempt| {
                i += 1;
                assert_eq!(attempt, i);
                Ok::<_, String>((seq[i - 1], attempt))
            })
            .unwrap();
            (i, attempts, least, best_idx)
        };

        // Within limit on first try: measured once, no retry overhead.
        assert_eq!(run(&[12_400], 16_000, true), (1, vec![12_400], 12_400, 1));
        assert_eq!(format_attempts(&[12_400]), "12400");

        // Shared-runner jitter on attempt 1 (PR 58: 21,291 > 16,000), passes on attempt 2.
        assert_eq!(run(&[21_291, 13_800], 16_000, true), (2, vec![21_291, 13_800], 13_800, 2));
        assert_eq!(format_attempts(&[21_291, 13_800]), "21291 13800");

        // Passes on attempt 3.
        assert_eq!(run(&[16_437, 16_075, 14_900], 16_000, true), (3, vec![16_437, 16_075, 14_900], 14_900, 3));

        // Real regression: all 3 over; stops at 3 and keeps the least.
        assert_eq!(run(&[16_437, 16_075, 17_100, 10_000], 16_000, true), (3, vec![16_437, 16_075, 17_100], 16_075, 2));

        // Software adapter (not enforced): measured once even when over.
        assert_eq!(run(&[250_000, 10_000], 16_000, false), (1, vec![250_000], 250_000, 1));
    }
}
