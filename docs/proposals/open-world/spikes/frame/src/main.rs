//! Study spike (not engine code): draws the district with wgpu on this machine's adapter, with
//! no window. Prints what a frame costs, feature by feature; holds the frame's structure to the
//! CPU reference; measures how far the look is from the CPU reference's and from itself.
//!
//!   cargo run --release -- OUT_DIR
//!
//! WGPU_BACKEND, WGPU_ADAPTER_NAME and WGPU_FORCE_FALLBACK_ADAPTER=1 choose the adapter, as in
//! the earlier study's spike. SPIKE_SIZES (default 1280x720,1920x1080), SPIKE_QUICK=1 (fewer
//! timed frames; for slow software adapters), SPIKE_BLOCKS=12x10 (a city, cost table only).
use frame::Gpu;
use ow_shared::compare;
use ow_shared::district::{self, Kit, Plan};
use ow_shared::refcpu::{self, Textures};
use ow_shared::scene::{ALL, Camera, Env, FOG, LAMPS, SHADOW, SPEC, Scene, TEX};
use rwgpuengine_core::hash::fnv1a64;
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn describe(info: &wgpu::AdapterInfo) -> String {
    format!("{} | {:?} | {:?} | driver \"{}\" | driver info \"{}\"", info.name, info.backend, info.device_type, info.driver, info.driver_info)
}

fn write_png(path: &str, w: u32, h: u32, rgba: &[u8]) {
    let file = std::fs::File::create(path).expect("create png");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    enc.write_header().expect("png header").write_image_data(&rgb).expect("png data");
}

struct Run<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    quick: bool,
}

impl Run<'_> {
    /// One frame, from encoding until the GPU has finished it, in milliseconds.
    fn one(&self, gpu: &Gpu, cam: &Camera, env: &Env) -> (f64, frame::Counts) {
        let t = Instant::now();
        let (idx, counts) = gpu.frame(self.device, self.queue, cam, env);
        self.device.poll(wgpu::PollType::Wait { submission_index: Some(idx), timeout: None }).expect("poll");
        (t.elapsed().as_secs_f64() * 1e3, counts)
    }
    /// The median of up to 60 frames after a warm-up; fewer on an adapter too slow for that.
    fn timed(&self, gpu: &Gpu, cam: &Camera, env: &Env) -> (f64, usize, frame::Counts) {
        let (first, counts) = self.one(gpu, cam, env);
        // A software adapter takes most of a second for a frame: there, one frame is the number.
        if first > if self.quick { 250.0 } else { 3_000.0 } {
            return (first, 1, counts);
        }
        for _ in 0..if self.quick { 1 } else { 8 } {
            self.one(gpu, cam, env);
        }
        let (max, budget) = if self.quick { (5, 1_500.0) } else { (60, 3_000.0) };
        let t = Instant::now();
        let mut v = Vec::new();
        while v.len() < max && (v.len() < 3 || t.elapsed().as_secs_f64() * 1e3 < budget) {
            v.push(self.one(gpu, cam, env).0);
        }
        let n = v.len();
        (median(v), n, counts)
    }
    fn pixels(&self, gpu: &Gpu, cam: &Camera, env: &Env) -> (Vec<u8>, Vec<u32>) {
        self.one(gpu, cam, env);
        let (color, ids) = gpu.copy_out(self.device, self.queue);
        let read = |b: &wgpu::Buffer| {
            let slice = b.slice(..);
            slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).expect("poll");
            let v = slice.get_mapped_range().expect("range").to_vec();
            b.unmap();
            v
        };
        let rgba = read(&color);
        let owners = ids.map(|b| read(&b).chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()).unwrap_or_default();
        (rgba, owners)
    }
}

fn main() {
    let out_dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    std::fs::create_dir_all(&out_dir).expect("out dir");
    let quick = std::env::var("SPIKE_QUICK").is_ok_and(|v| v == "1");
    let sizes: Vec<(u32, u32)> = std::env::var("SPIKE_SIZES")
        .unwrap_or_else(|_| "1280x720,1920x1080".into())
        .split(',')
        .filter_map(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .collect();

    let t0 = Instant::now();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    for (i, a) in pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all())).iter().enumerate() {
        println!("adapter {i}: {}", describe(&a.get_info()));
    }
    let fallback = std::env::var("WGPU_FORCE_FALLBACK_ADAPTER").is_ok_and(|v| v == "1");
    let adapter = match std::env::var("WGPU_ADAPTER_NAME") {
        Ok(want) => pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all())).into_iter().find(|a| a.get_info().name.to_lowercase().contains(&want.to_lowercase())),
        Err(_) => pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, force_fallback_adapter: fallback, ..Default::default() })).ok(),
    };
    let Some(adapter) = adapter else {
        eprintln!("no adapter");
        std::process::exit(1);
    };
    let info = adapter.get_info();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("no device");
    println!("adapter used: {}; device ready in {:.0} ms; wgpu 30.0.2", describe(&info), t0.elapsed().as_secs_f64() * 1e3);
    device.on_uncaptured_error(std::sync::Arc::new(|e| panic!("wgpu error: {e}")));

    // SPIKE_BLOCKS=12x10: a city of that many blocks by the district's rules, for the cost table only.
    let city: Option<[u32; 2]> = std::env::var("SPIKE_BLOCKS").ok().and_then(|v| v.split_once('x').and_then(|(a, b)| Some([a.parse().ok()?, b.parse().ok()?])));
    let plan = city.map_or_else(Plan::standard, Plan::city);
    let t = Instant::now();
    let scene: Scene = district::build(&plan, &Kit::standard(), 0);
    let build_ms = t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    let textures = Textures::procedural();
    let tex_ms = t.elapsed().as_secs_f64() * 1e3;
    println!(
        "district: {} triangles ({} in {} chunks, the rest in {} copies of {} models), {} materials, {} lamps; built in {build_ms:.1} ms; {} textures made in {tex_ms:.0} ms",
        scene.tris(),
        scene.chunks.iter().map(|c| c.mesh.tris()).sum::<usize>(),
        scene.chunks.len(),
        scene.insts.len(),
        scene.models.len(),
        scene.materials.len(),
        scene.lamps.len(),
        textures.layers.len()
    );
    let run = Run { device: &device, queue: &queue, quick };

    // 1. What a frame costs.
    for &(w, h) in &sizes {
        let t = Instant::now();
        let gpu = Gpu::new(&device, &queue, &scene, &textures, w, h, 1, 1);
        run.one(&gpu, &district::camera(&plan, "street", w, h).unwrap(), &Env::day());
        let setup_ms = t.elapsed().as_secs_f64() * 1e3;
        let gpu4 = Gpu::new(&device, &queue, &scene, &textures, w, h, 4, 1);
        let gpu_aniso = Gpu::new(&device, &queue, &scene, &textures, w, h, 4, 8);
        println!(
            "\n## {w} x {h}: renderer ready and first frame in {setup_ms:.0} ms; on the GPU: meshes {:.1} MB, textures {:.1} MB, shadow maps {:.1} MB, targets {:.1} MB (1 sample) / {:.1} MB (4 samples)",
            gpu.mesh_bytes as f64 / 1e6, gpu.texture_bytes as f64 / 1e6, gpu.shadow_bytes as f64 / 1e6, gpu.target_bytes as f64 / 1e6, gpu4.target_bytes as f64 / 1e6
        );
        println!("| camera | time | draws | triangles | shadow draws | shadow triangles | all, 1 sample | all, 4 samples | 4 samples, 8x aniso | no textures | no shadows | no lamps | no fog | bare |");
        println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
        for cam_name in if quick { &district::CAMERAS[..1] } else { &district::CAMERAS[..] } {
            let cam = district::camera(&plan, cam_name, w, h).unwrap();
            for time in ["day", "night"] {
                let env = district::time_of_day(time).unwrap();
                let with = |flags: u32| Env { flags, ..env };
                let (all, n, counts) = run.timed(&gpu, &cam, &env);
                let ms = |g: &Gpu, e: &Env| format!("{:.2}", run.timed(g, &cam, e).0);
                println!(
                    "| {cam_name} | {time} | {} | {} | {} | {} | {all:.2} ms ({n} frames) | {} | {} | {} | {} | {} | {} | {} |",
                    counts.draws, counts.triangles, counts.shadow_draws, counts.shadow_triangles,
                    ms(&gpu4, &env), ms(&gpu_aniso, &env), ms(&gpu, &with(ALL & !TEX)), ms(&gpu, &with(ALL & !SHADOW)), ms(&gpu, &with(ALL & !LAMPS)), ms(&gpu, &with(ALL & !FOG)), ms(&gpu, &with(0))
                );
            }
        }
        // Pictures: the anti-aliased frame as a person would see it.
        let pictures: &[(&str, &str)] = &[("street", "day"), ("street", "dusk"), ("street", "night"), ("corner", "day"), ("corner", "night"), ("roof", "day"), ("roof", "night")];
        for &(cam_name, time) in if quick { &pictures[..1] } else { pictures } {
            let cam = district::camera(&plan, cam_name, w, h).unwrap();
            let (rgba, _) = run.pixels(&gpu_aniso, &cam, &district::time_of_day(time).unwrap());
            write_png(&format!("{out_dir}/gpu-{cam_name}-{time}-{w}x{h}.png"), w, h, &rgba);
        }
    }

    if city.is_some() {
        return;
    }
    // 2. Structure and look, apart: the same frames from the CPU reference.
    let (w, h) = (1280u32, 720u32);
    let gpu = Gpu::new(&device, &queue, &scene, &textures, w, h, 1, 1);
    let flat = scene.flat();
    println!("\n## Structure and look at {w} x {h}: the GPU's frame (1 sample) against the CPU reference's");
    println!("| camera | time | features | CPU reference | owners apart | of them not on an edge | GPU picture | look: GPU against CPU reference |");
    println!("|---|---|---|---|---|---|---|---|");
    for cam_name in district::CAMERAS {
        let cam = district::camera(&plan, cam_name, w, h).unwrap();
        for time in ["day", "night"] {
            let sets: &[(&str, u32)] = if cam_name == "street" {
                &[("bare", 0), ("textures", TEX), ("shadows", SHADOW), ("lamps", LAMPS), ("fog, shine", FOG | SPEC), ("all", ALL)]
            } else {
                &[("all", ALL)]
            };
            for &(label, flags) in sets {
                let env = Env { flags, ..district::time_of_day(time).unwrap() };
                let t = Instant::now();
                let maps: Vec<refcpu::ShadowMap> =
                    if flags & SHADOW != 0 { ow_shared::scene::cascades(&cam, &env, refcpu::SPLIT, refcpu::SHADOW_FAR).into_iter().map(|c| refcpu::shadow_map(&flat, c)).collect() } else { Vec::new() };
                let reference = refcpu::Reference::structure(&flat, cam).look(&env, &scene.materials, &scene.lamps, &scene.grid, &textures, &maps);
                let cpu_ms = t.elapsed().as_secs_f64() * 1e3;
                let (rgba, owners) = run.pixels(&gpu, &cam, &env);
                let (apart, inside) = compare::structure(&reference.owner, &owners, w as usize, h as usize);
                let look = compare::look(&reference.rgba, &rgba, w as usize, h as usize, Some(&reference.face));
                println!("| {cam_name} | {time} | {label} | {cpu_ms:.0} ms | {apart} | {inside} | {:016x} | {} |", fnv1a64(&rgba), look.row());
                if label == "all" {
                    std::fs::write(format!("{out_dir}/gpu-{cam_name}-{time}.rgba"), &rgba).expect("write");
                    write_png(&format!("{out_dir}/cpu-{cam_name}-{time}.png"), w, h, &reference.rgba);
                    if cam_name == "street" && time == "day" {
                        println!("  CPU reference picture {:016x}, owners {:016x}", fnv1a64(&reference.rgba), fnv1a64(&reference.owner.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()));
                    }
                }
            }
        }
    }

    // 3. The GPU against itself: the same frame drawn again, and again on a new renderer.
    println!("\n## The GPU against itself at {w} x {h}");
    for (cam_name, time) in [("street", "day"), ("street", "night"), ("roof", "day")] {
        let cam = district::camera(&plan, cam_name, w, h).unwrap();
        let env = district::time_of_day(time).unwrap();
        let (a, ao) = run.pixels(&gpu, &cam, &env);
        let (b, bo) = run.pixels(&gpu, &cam, &env);
        let again = Gpu::new(&device, &queue, &scene, &textures, w, h, 1, 1);
        let (c, co) = run.pixels(&again, &cam, &env);
        println!(
            "{cam_name} {time}: drawn twice: {} pixels differ, {} owners differ; on a second renderer: {} pixels differ, {} owners differ",
            a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(x, y)| x != y).count(),
            ao.iter().zip(&bo).filter(|(x, y)| x != y).count(),
            a.chunks_exact(4).zip(c.chunks_exact(4)).filter(|(x, y)| x != y).count(),
            ao.iter().zip(&co).filter(|(x, y)| x != y).count()
        );
    }
}
