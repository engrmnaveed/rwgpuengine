//! `city_frame [--cpu]`: a city of many buildings, from the engine's own `[district]` (ADR 0039),
//! streamed by distance and drawn by the players' wgpu renderer at 1920 x 1080 in the open world's
//! look, from a city builder's camera heights. `--cpu` adds the CPU reference's frame of each view
//! (the agent's picture, no GPU).

use std::time::Instant;

use aa_players_gpu::{Options, Renderer};
use rwgpuengine_data::Vfs;
use rwgpuengine_render::{DistrictStream, Projector, RenderList, list::build_with_stream};
use rwgpuengine_runtime::{Game, Session, SessionConfig};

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

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// A city of `bx` x `by` blocks, tiled from the 6 x 5 district of examples/district.
fn city(bx: u32, by: u32) -> Vfs {
    let scene = format!(
        "[scene]\nname = \"city\"\n\n[look]\nhour = 14\nminutes_per_second = 0\n\n[camera]\nview = \"perspective\"\ncenter = [100, 100]\nturn = 25\nzoom = 1\n\n\
         [district]\nname = \"City\"\nseed = 7\nblocks = [{bx}, {by}]\nrepeat = [6, 5]\nblock = [76.8, 57.6]\nstreet = 14.0\npavement = 3.0\n\n\
         [[zone]]\nkind = \"rowhouses\"\nfrom = [0, 0]\nto = [5, 4]\n\n[[zone]]\nkind = \"shops\"\nfrom = [1, 1]\nto = [4, 2]\n\n\
         [[zone]]\nkind = \"offices\"\nfrom = [2, 2]\nto = [3, 3]\n\n[[zone]]\nkind = \"park\"\nfrom = [3, 2]\nto = [3, 2]\n"
    );
    let mut vfs = Vfs::new();
    vfs.insert(
        "rwgpu.toml",
        "[project]\nname = \"city\"\nmain_scene = \"scenes/main.toml\"\ntemplate = \"open-world\"\n\n[display]\nwidth = 1920\nheight = 1080\nbackground = \"#87a8c8\"\n\n[sim]\ntick_rate = 60\nseed = 7\n",
    );
    vfs.insert("scenes/main.toml", scene);
    vfs
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    name: String,
}

fn gpu() -> Gpu {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .expect("no adapter");
    let info = adapter.get_info();
    let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }))
            .expect("no device");
    Gpu { device, queue, name: format!("{} ({:?})", info.name, info.backend) }
}

fn draw_and_wait(gpu: &Gpu, r: &mut Renderer, list: &RenderList) {
    let index = r.draw(&gpu.device, &gpu.queue, list);
    gpu.device.poll(wgpu::PollType::Wait { submission_index: Some(index), timeout: None }).expect("poll");
}

fn triangles(list: &RenderList) -> usize {
    list.chunks.iter().map(|c| c.0.faces.iter().map(|f| f.len() - 2).sum::<usize>()).sum()
}

fn main() {
    let cpu = std::env::args().any(|a| a == "--cpu");
    let gpu = gpu();
    println!("adapter: {}", gpu.name);
    println!(
        "\n| city | buildings | view | eye height | bands (m) | chunks | triangles | list, cold (chunks built) | list, warm | first GPU frame (uploads) | GPU frame | GPU memory | CPU chunk memory |{}",
        if cpu { " CPU reference frame |" } else { "" }
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|{}", if cpu { "---|" } else { "" });
    let bands_sets: [(&str, [f64; 3]); 3] = [
        ("open world 90 / 260 / 900", [90.0, 260.0, 900.0]),
        ("city 200 / 800 / 3,000", [200.0, 800.0, 3000.0]),
        ("whole city 400 / 1,500 / 12,000", [400.0, 1500.0, 12000.0]),
    ];
    for (bx, by) in [(24u32, 20u32), (48, 40), (96, 80)] {
        let vfs = city(bx, by);
        let t = Instant::now();
        let sess = Session::load(&vfs, &SessionConfig::default(), Game::default()).expect("load");
        let t_load = ms(t);
        let dw = sess.world.district.as_ref().unwrap();
        let buildings = dw.lots.len();
        let size = dw.def.size();
        eprintln!("{bx} x {by}: {buildings} buildings, {:.0} x {:.0} m, loaded in {t_load:.0} ms", size[0], size[1]);
        // The engine clamps zoom to 0.125 at the least (camera.rs, ZOOM_MIN): an eye 115 m up at
        // 1920 x 1080. "high" and "overview" set the camera's field past that clamp, as a city
        // builder's camera would need.
        for (vname, zoom) in
            [("street", 1.0f32), ("district", 0.3), ("lowest zoom", 0.125), ("high", 0.03), ("overview", 0.0125)]
        {
            for (bname, bands) in bands_sets {
                let mut camera = sess.camera;
                camera.center = [(size[0] / 2.0) as f32, (size[1] / 2.0) as f32];
                camera.zoom = zoom;
                camera.turn = 25.0;
                let eye = Projector::new(&sess.view, &camera).eye().unwrap();
                let mut stream = DistrictStream::new(bands);
                let t = Instant::now();
                let list = build_with_stream(&sess.world, &sess.view, &camera, false, Some(&mut stream));
                let t_cold = ms(t);
                let built = stream.stats.built_last;
                let t = Instant::now();
                let list2 = build_with_stream(&sess.world, &sess.view, &camera, false, Some(&mut stream));
                let t_warm = ms(t);
                drop(list2);
                let mut r = Renderer::new(&gpu.device, Options::default());
                let t = Instant::now();
                draw_and_wait(&gpu, &mut r, &list);
                let t_first = ms(t);
                for _ in 0..5 {
                    draw_and_wait(&gpu, &mut r, &list);
                }
                let mut v = Vec::new();
                for _ in 0..30 {
                    let t = Instant::now();
                    draw_and_wait(&gpu, &mut r, &list);
                    v.push(ms(t));
                }
                let t_cpu = if cpu && matches!(vname, "district" | "overview") && bname.starts_with("city") {
                    let t = Instant::now();
                    let frame = rwgpuengine_render::render(&rwgpuengine_render::project(&list));
                    std::hint::black_box(frame);
                    format!(" {:.0} ms |", ms(t))
                } else if cpu {
                    " |".to_string()
                } else {
                    String::new()
                };
                println!(
                    "| {bx} x {by} ({:.1} x {:.1} km) | {buildings} | {vname} | {:.0} m | {bname} | {} | {} | {t_cold:.1} ms ({built}) | {t_warm:.2} ms | {t_first:.1} ms | {:.2} ms | {:.0} MB | {:.0} MB |{t_cpu}",
                    size[0] / 1000.0,
                    size[1] / 1000.0,
                    eye[2],
                    list.chunks.len(),
                    triangles(&list),
                    median(v),
                    r.memory_bytes() as f64 / 1048576.0,
                    stream.stats.active_bytes as f64 / 1048576.0,
                );
            }
        }
    }
}
