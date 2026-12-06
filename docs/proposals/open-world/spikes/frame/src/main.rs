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
        .unwrap_or_else(|_| if std::env::var("SPIKE_LEVEL").is_ok() { "1920x1080".into() } else { "1280x720,1920x1080".into() })
        .split(',')
        .filter_map(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .collect();

    // SPIKE_LEVEL (piece E9): the district at a level of realism, and a report of what it costs.
    let level = ow_shared::level::from_env();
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
    // SPIKE_KIT=FOLDER: the car, lamp, tree and person from that folder's text in place of the spike's own.
    let kit = match std::env::var("SPIKE_KIT") {
        Ok(dir) => Kit::from_dir(&dir).unwrap_or_else(|e| panic!("{e}")),
        Err(_) => Kit::standard(),
    };
    let (mut scene, installed): (Scene, _) = district::build_with(&plan, &kit, 0);
    let build_ms = t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    let textures = if level.photos() {
        Textures::from_pack(&ow_shared::photo::Pack::from_level().unwrap_or_else(|e| panic!("{e}")))
    } else {
        Textures::procedural()
    };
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
    if std::env::var("SPIKE_LEVEL").is_ok() {
        level_report(&run, level.n, &plan, &scene, &textures, &sizes, &out_dir);
        return;
    }

    // SPIKE_PEOPLE=100,1000,10000: that many more walking people, posed again every frame.
    if let Ok(list) = std::env::var("SPIKE_PEOPLE") {
        let (w, h) = sizes[0];
        let cam = district::camera(&plan, "roof", w, h).unwrap();
        let env = Env::day();
        let base = scene.insts.len();
        let [sx, sy] = plan.size();
        println!("\n## Walking people at {w} x {h} (roof camera, day): each is 5 parts that swing, {} triangles", (0..5).map(|k| scene.models[installed.person0 as usize + k].tris()).sum::<usize>());
        println!("| people | parts | triangles in the scene | posing them (CPU) | bytes sent | frame with nothing sent | frame with every copy sent again |");
        println!("|---|---|---|---|---|---|---|");
        for n in list.split(',').filter_map(|v| v.parse::<usize>().ok()) {
            scene.insts.truncate(base);
            let side = (n as f32).sqrt().ceil() as usize;
            let place = |k: usize| [(k % side) as f32 / side as f32 * sx, (k / side) as f32 / side as f32 * sy, 0.2];
            let pose = |scene: &mut Scene, t: f32| {
                scene.insts.truncate(base);
                for k in 0..n {
                    scene.insts.extend(district::person(&installed, place(k), (k * 37 % 360) as f32, t + k as f32 * 0.137, 0));
                }
            };
            pose(&mut scene, 0.0);
            let gpu = Gpu::new(&device, &queue, &scene, &textures, w, h, 4, 8);
            let still = run.timed(&gpu, &cam, &env).0;
            let (mut posing, mut moving, mut bytes) = (Vec::new(), Vec::new(), 0);
            for f in 0..40 {
                let t = Instant::now();
                pose(&mut scene, f as f32 / 60.0);
                posing.push(t.elapsed().as_secs_f64() * 1e3);
                let t = Instant::now();
                bytes = gpu.move_instances(&queue, &scene);
                let (idx, _) = gpu.frame(&device, &queue, &cam, &env);
                device.poll(wgpu::PollType::Wait { submission_index: Some(idx), timeout: None }).expect("poll");
                moving.push(t.elapsed().as_secs_f64() * 1e3);
            }
            println!("| {n} | {} | {} | {:.3} ms | {bytes} | {still:.2} ms | {:.2} ms |", n * 5, scene.tris(), median(posing), median(moving));
        }
        return;
    }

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

    // 2b. Variants of how the frame is sent and drawn, to find out what an adapter gets wrong.
    println!("\n## Variants at {w} x {h} (street, day, bare): the GPU's owners against the CPU reference's");
    {
        let cam = district::camera(&plan, "street", w, h).unwrap();
        let env = Env { flags: 0, ..Env::day() };
        let reference = refcpu::Reference::structure(&flat, cam).owners();
        for (label, variant) in [("as proposed", 0), ("materials and owners sent as floats", frame::FLOAT_IDS), ("depth the usual way round", frame::FORWARD_DEPTH), ("both", frame::FLOAT_IDS | frame::FORWARD_DEPTH), ("the depth buffer kept at the end of the pass", frame::KEEP_DEPTH)] {
            let g = Gpu::with_variant(&device, &queue, &scene, &textures, w, h, 1, 1, variant);
            let (_, owners) = run.pixels(&g, &cam, &env);
            let (apart, inside) = compare::structure(&reference, &owners, w as usize, h as usize);
            println!("{label}: {apart} owners apart, {inside} of them not on an edge");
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

/// The report of one level of realism (piece E9): what the district is made of, what it holds on
/// the GPU, what a frame costs, its pictures, and how far the GPU's picture is from the CPU
/// reference's. `SPIKE_TIMING_ONLY=1` stops after the frame times (for the second and third runs).
fn level_report(run: &Run, n: u32, plan: &Plan, scene: &Scene, textures: &Textures, sizes: &[(u32, u32)], out_dir: &str) {
    let (device, queue) = (run.device, run.queue);
    let timing_only = std::env::var("SPIKE_TIMING_ONLY").is_ok_and(|v| v == "1");
    println!("\n# Level {n}");
    println!(
        "district: {} triangles ({} in {} chunks, {} in {} copies of {} models), {} materials, {} lamps, {} texture layers of {} x {}{}",
        scene.tris(),
        scene.chunks.iter().map(|c| c.mesh.tris()).sum::<usize>(),
        scene.chunks.len(),
        scene.tris() - scene.chunks.iter().map(|c| c.mesh.tris()).sum::<usize>(),
        scene.insts.len(),
        scene.models.len(),
        scene.materials.len(),
        scene.lamps.len(),
        textures.layers.len(),
        textures.size,
        textures.size,
        if textures.relief.is_empty() { String::new() } else { " with relief".into() }
    );
    let shots: [(&str, &str); 3] = [("street", "day"), ("street", "night"), ("roof", "day")];
    for &(w, h) in sizes {
        let gpu1 = Gpu::new(device, queue, scene, textures, w, h, 1, 1);
        let gpu4 = Gpu::new(device, queue, scene, textures, w, h, 4, 8);
        println!(
            "\n## {w} x {h}: on the GPU: meshes {:.1} MB, textures {:.1} MB, shadow maps {:.1} MB, targets {:.1} MB (1 sample) / {:.1} MB (4 samples); in all {:.1} MB / {:.1} MB",
            gpu1.mesh_bytes as f64 / 1e6,
            gpu1.texture_bytes as f64 / 1e6,
            gpu1.shadow_bytes as f64 / 1e6,
            gpu1.target_bytes as f64 / 1e6,
            gpu4.target_bytes as f64 / 1e6,
            (gpu1.mesh_bytes + gpu1.texture_bytes + gpu1.shadow_bytes + gpu1.target_bytes) as f64 / 1e6,
            (gpu4.mesh_bytes + gpu4.texture_bytes + gpu4.shadow_bytes + gpu4.target_bytes) as f64 / 1e6
        );
        println!("| camera | time | draws | triangles | shadow draws | shadow triangles | 1 sample | 4 samples, 8x aniso (as the pictures) |");
        println!("|---|---|---|---|---|---|---|---|");
        let mut timed: Vec<(&str, &str)> = shots.iter().chain(&[("corner", "day"), ("corner", "night"), ("roof", "night")]).copied().collect();
        if n >= 4 {
            timed.push(("street", "wet"));
        }
        for (cam_name, time) in timed {
            let cam = district::camera(plan, &cam_name, w, h).unwrap();
            let env = district::time_of_day(&time).unwrap();
            let (one, frames, counts) = run.timed(&gpu1, &cam, &env);
            let (four, _, _) = run.timed(&gpu4, &cam, &env);
            println!(
                "| {cam_name} | {time} | {} | {} | {} | {} | {one:.2} ms ({frames} frames) | {four:.2} ms |",
                counts.draws, counts.triangles, counts.shadow_draws, counts.shadow_triangles
            );
        }
    }
    // Level 2: what each part of the look costs, each switched off in turn (1 sample, 1920 x 1080).
    if n >= 2 && std::env::var("SPIKE_PARTS").is_ok_and(|v| v == "1") {
        use ow_shared::scene::{AO, BLOOM, CURVE2, GLASS, LOOK2, NIGHT2, RELIEF, SKY2};
        let (w, h) = (1920u32, 1080u32);
        let gpu1 = Gpu::new(device, queue, scene, textures, w, h, 1, 1);
        println!("\n## Level 2's parts at {w} x {h}, 1 sample: the frame with each part off");
        println!("| camera | time | all | no corner shadow (AO) | no relief | no glass | no clouds | no new curve | no glow | none of level 2's parts | level 0's shadows, lamps, fog off too |");
        println!("|---|---|---|---|---|---|---|---|---|---|---|");
        for (cam_name, time) in [("street", "day"), ("street", "night"), ("roof", "day")] {
            let cam = district::camera(plan, cam_name, w, h).unwrap();
            let env = district::time_of_day(time).unwrap();
            let ms = |flags: u32| format!("{:.2}", run.timed(&gpu1, &cam, &Env { flags, ..env }).0);
            println!(
                "| {cam_name} | {time} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                ms(env.flags),
                ms(env.flags & !AO),
                ms(env.flags & !RELIEF),
                ms(env.flags & !GLASS),
                ms(env.flags & !SKY2),
                ms(env.flags & !CURVE2),
                ms(env.flags & !BLOOM),
                ms(env.flags & !(LOOK2 & !NIGHT2)),
                ms(ow_shared::scene::TEX | NIGHT2)
            );
        }
    }
    if timing_only {
        return;
    }
    // Pictures as a person would see them: 4 samples, 8x anisotropic filtering, 1280 x 720.
    let (w, h) = (1280u32, 720u32);
    let gpu4 = Gpu::new(device, queue, scene, textures, w, h, 4, 8);
    let mut views = vec![("street", "day"), ("street", "dusk"), ("street", "night"), ("corner", "day"), ("corner", "night"), ("roof", "day"), ("roof", "night")];
    if n >= 4 {
        views.push(("street", "wet"));
    }
    for (cam_name, time) in views {
        let cam = district::camera(plan, cam_name, w, h).unwrap();
        let (rgba, _) = run.pixels(&gpu4, &cam, &district::time_of_day(time).unwrap());
        write_png(&format!("{out_dir}/gpu-L{n}-{cam_name}-{time}.png"), w, h, &rgba);
    }
    // The CPU reference: structure and look, against the GPU's frame with 1 sample.
    let gpu1 = Gpu::new(device, queue, scene, textures, w, h, 1, 1);
    println!("\n## The CPU reference at {w} x {h} against the GPU's frame (1 sample)");
    println!("| camera | time | CPU reference | owners apart | of them not on an edge | CPU picture | look: GPU against CPU reference |");
    println!("|---|---|---|---|---|---|---|");
    let mut compared = shots.to_vec();
    if n >= 4 {
        compared.push(("street", "wet"));
    }
    for (cam_name, time) in compared {
        let cam = district::camera(plan, cam_name, w, h).unwrap();
        let env = district::time_of_day(time).unwrap();
        let t = Instant::now();
        let reference = refcpu::render_flat(scene, &scene.flat_for(&cam), cam, &env, textures);
        let cpu_ms = t.elapsed().as_secs_f64() * 1e3;
        let (rgba, owners) = run.pixels(&gpu1, &cam, &env);
        let (apart, inside) = compare::structure(&reference.owner, &owners, w as usize, h as usize);
        let look = compare::look(&reference.rgba, &rgba, w as usize, h as usize, Some(&reference.face));
        println!("| {cam_name} | {time} | {cpu_ms:.0} ms | {apart} | {inside} | {:016x} | {} |", fnv1a64(&reference.rgba), look.row());
        write_png(&format!("{out_dir}/cpu-L{n}-{cam_name}-{time}.png"), w, h, &reference.rgba);
        if std::env::var("SPIKE_DIFF").is_ok_and(|v| v == "1") {
            for (x, y, a, b) in compare::off_edge(&reference.owner, &owners, w as usize, h as usize) {
                let name = |o: u32| [o.wrapping_sub(1), o].map(|k| scene.owners.get(k as usize).cloned().unwrap_or_default());
                println!("off an edge: {cam_name} {time} at ({x}, {y}): CPU {a:#x} {:?}, GPU {b:#x} {:?}", name(a), name(b));
            }
            // Where the two pictures are more than 8 levels apart: red on the CPU's picture, darkened.
            let mut mark = reference.rgba.clone();
            for (k, (a, b)) in reference.rgba.chunks_exact(4).zip(rgba.chunks_exact(4)).enumerate() {
                let far = (0..3).any(|c| (a[c] as i32 - b[c] as i32).abs() > 8);
                let px = &mut mark[k * 4..k * 4 + 4];
                if far {
                    px.copy_from_slice(&[255, 0, 0, 255]);
                } else {
                    for c in px.iter_mut().take(3) {
                        *c /= 3;
                    }
                }
            }
            write_png(&format!("{out_dir}/diff-L{n}-{cam_name}-{time}.png"), w, h, &mark);
        }
    }
}
