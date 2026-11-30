//! The same frames in a browser, on WebGPU. The page calls `run`; `pixels` hands it the last
//! frame read back, so the driver can save it and compare it with the native one.
use crate::Gpu;
use ow_shared::district::{self, Kit, Plan};
use ow_shared::refcpu::Textures;
use std::cell::RefCell;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

thread_local! {
    static LAST: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn now() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map_or(0.0, |p| p.now())
}

/// Resolves when everything submitted so far has finished on the GPU.
async fn finished(queue: &wgpu::Queue) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        queue.on_submitted_work_done(move || {
            let _ = resolve.call0(&JsValue::NULL);
        });
    });
    let _ = JsFuture::from(promise).await;
}

async fn read(device: &wgpu::Device, queue: &wgpu::Queue, gpu: &Gpu) -> Vec<u8> {
    let (color, _) = gpu.copy_out(device, queue);
    let slice = color.slice(..);
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        slice.map_async(wgpu::MapMode::Read, move |_| {
            let _ = resolve.call0(&JsValue::NULL);
        });
    });
    let _ = JsFuture::from(promise).await;
    let v = slice.get_mapped_range().map(|r| r.to_vec()).unwrap_or_default();
    color.unmap();
    v
}

fn err(e: impl core::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// Draws the district at `w` x `h` and returns lines of results. Frame times are from encoding
/// until the browser says the GPU has finished.
#[wasm_bindgen]
pub async fn run(w: u32, h: u32, frames: u32) -> Result<String, JsValue> {
    let t0 = now();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() }).await.map_err(err)?;
    let info = adapter.get_info();
    let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor::default()).await.map_err(err)?;
    let ready = now() - t0;
    let t = now();
    let plan = Plan::standard();
    let scene = district::build(&plan, &Kit::standard(), 0);
    let built = now() - t;
    let t = now();
    let textures = Textures::procedural();
    let textured = now() - t;
    let t = now();
    let gpu1 = Gpu::new(&device, &queue, &scene, &textures, w, h, 1, 1);
    let gpu4 = Gpu::new(&device, &queue, &scene, &textures, w, h, 4, 8);
    gpu1.frame(&device, &queue, &district::camera(&plan, "street", w, h).unwrap(), &ow_shared::scene::Env::day());
    finished(&queue).await;
    let first = now() - t;
    let mut out = format!(
        "adapter: {} ({:?}, {:?}); device in {ready:.0} ms; district built in {built:.1} ms; textures made in {textured:.0} ms; renderers and first frame in {first:.0} ms\n",
        info.name, info.backend, info.device_type
    );
    for cam_name in district::CAMERAS {
        let cam = district::camera(&plan, cam_name, w, h).unwrap();
        for time in ["day", "night"] {
            let env = district::time_of_day(time).unwrap();
            let mut row = format!("frame | {w} x {h} | {cam_name} | {time}");
            for gpu in [&gpu1, &gpu4] {
                for _ in 0..5 {
                    gpu.frame(&device, &queue, &cam, &env);
                    finished(&queue).await;
                }
                let mut v = Vec::new();
                for _ in 0..frames.max(3) {
                    let t = now();
                    gpu.frame(&device, &queue, &cam, &env);
                    finished(&queue).await;
                    v.push(now() - t);
                }
                row += &format!(" | {:.2} ms", median(v));
            }
            gpu1.frame(&device, &queue, &cam, &env);
            let px = read(&device, &queue, &gpu1).await;
            row += &format!(" | picture {:016x}", rwgpuengine_core::hash::fnv1a64(&px));
            out += &row;
            out.push('\n');
            if cam_name == "street" && time == "day" {
                LAST.with(|l| *l.borrow_mut() = px);
            }
        }
    }
    Ok(out)
}

/// The street by day at one sample, as read back in `run`: RGBA bytes.
#[wasm_bindgen]
pub fn pixels() -> Vec<u8> {
    LAST.with(|l| l.borrow().clone())
}
