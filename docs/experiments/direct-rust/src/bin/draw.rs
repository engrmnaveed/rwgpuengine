//! macOS only. Compare two Rust paths to the same offscreen Metal device.
//! No presentation, engine, uploads, pipeline creation or readback in the timer.
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_foundation::NSString;
use objc2_metal::*;
use std::time::Instant;

const SIDE: usize = 512;
const ROW: usize = 4 * SIDE;
const COUNT: u32 = 1024;
const FRAMES: usize = 50;
const PAIRS: usize = 20;
const WGSL: &str = r#"
@vertex fn vs(@builtin(vertex_index) v:u32, @builtin(instance_index) i:u32)
        -> @builtin(position) vec4f {
    let q = array<vec2f,6>(vec2f(0,0),vec2f(1,0),vec2f(1,1),vec2f(0,0),vec2f(1,1),vec2f(0,1));
    let p = vec2f(f32(i%32u), f32(i/32u))*16.0 + q[v]*12.0;
    return vec4f(p.x/256.0-1.0, 1.0-p.y/256.0, 0.0, 1.0);
}
@fragment fn fs() -> @location(0) vec4f { return vec4f(1,1,1,1); }
"#;
const MSL: &str = r#"
#include <metal_stdlib>
using namespace metal;
vertex float4 vs(uint v [[vertex_id]], uint i [[instance_id]]) {
    const float2 q[] = {{0,0},{1,0},{1,1},{0,0},{1,1},{0,1}};
    float2 p = float2(i%32u,i/32u)*16.0f + q[v]*12.0f;
    return float4(p.x/256.0f-1.0f,1.0f-p.y/256.0f,0.0f,1.0f);
}
fragment float4 fs() {return float4(1.0f);}
"#;

type Object<T> = Retained<ProtocolObject<T>>;
struct Metal {
    device: Object<dyn MTLDevice>,
    queue: Object<dyn MTLCommandQueue>,
    pipeline: Object<dyn MTLRenderPipelineState>,
    pass: Retained<MTLRenderPassDescriptor>,
    target: Object<dyn MTLTexture>,
}

impl Metal {
    fn new() -> Self {
        let device = MTLCreateSystemDefaultDevice().unwrap();
        let queue = device.newCommandQueue().unwrap();
        let lib = device.newLibraryWithSource_options_error(&NSString::from_str(MSL), None).unwrap();
        let pipeline = MTLRenderPipelineDescriptor::new();
        pipeline.setVertexFunction(Some(&lib.newFunctionWithName(&NSString::from_str("vs")).unwrap()));
        pipeline.setFragmentFunction(Some(&lib.newFunctionWithName(&NSString::from_str("fs")).unwrap()));
        // SAFETY: attachment zero exists and the texture has one nonempty level.
        unsafe { pipeline.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(MTLPixelFormat::RGBA8Unorm);
        let pipeline = device.newRenderPipelineStateWithDescriptor_error(&pipeline).unwrap();
        let desc = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::RGBA8Unorm,
                SIDE,
                SIDE,
                false,
            )
        };
        desc.setUsage(MTLTextureUsage::RenderTarget);
        desc.setStorageMode(MTLStorageMode::Private);
        let target = device.newTextureWithDescriptor(&desc).unwrap();
        let pass = MTLRenderPassDescriptor::new();
        let color = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        color.setTexture(Some(&target));
        color.setLoadAction(MTLLoadAction::Clear);
        color.setStoreAction(MTLStoreAction::Store);
        color.setClearColor(MTLClearColor { red: 0., green: 0., blue: 0., alpha: 1. });
        Self { device, queue, pipeline, pass, target }
    }
    fn submit(&self, n: u32) -> Object<dyn MTLCommandBuffer> {
        let cmd = self.queue.commandBuffer().unwrap();
        let encoder = cmd.renderCommandEncoderWithDescriptor(&self.pass).unwrap();
        encoder.setRenderPipelineState(&self.pipeline);
        for first in (0..COUNT).step_by(n as usize) {
            // SAFETY: no buffers or bindings. The shader indexes six corners by vertex ID.
            unsafe {
                encoder.drawPrimitives_vertexStart_vertexCount_instanceCount_baseInstance(
                    MTLPrimitiveType::Triangle,
                    0,
                    6,
                    n as usize,
                    first as usize,
                )
            };
        }
        encoder.endEncoding();
        cmd.commit();
        cmd
    }
    fn read(&self) -> Vec<u8> {
        let buf = self.device.newBufferWithLength_options(ROW * SIDE, MTLResourceOptions::StorageModeShared).unwrap();
        let cmd = self.queue.commandBuffer().unwrap();
        let blit = cmd.blitCommandEncoder().unwrap();
        // SAFETY: one RGBA8 image, aligned rows and an exactly sized shared destination.
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
            &self.target,0,0,MTLOrigin{x:0,y:0,z:0},MTLSize{width:SIDE,height:SIDE,depth:1},&buf,0,ROW,ROW*SIDE)
        };
        blit.endEncoding();
        cmd.commit();
        cmd.waitUntilCompleted();
        assert_eq!(cmd.status(), MTLCommandBufferStatus::Completed);
        // SAFETY: completed GPU copy, exclusive buffer, owned through the copy into Vec.
        unsafe { std::slice::from_raw_parts(buf.contents().as_ptr().cast::<u8>(), ROW * SIDE).to_vec() }
    }
}

struct Portable {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    target: wgpu::Texture,
    view: wgpu::TextureView,
}
fn wait<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(x) = f.as_mut().poll(&mut cx) {
            return x;
        }
        std::thread::yield_now();
    }
}
impl Portable {
    fn new(name: &str) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = wait(instance.request_adapter(&Default::default())).unwrap();
        let info = adapter.get_info();
        assert_eq!(info.backend, wgpu::Backend::Metal);
        assert_eq!(info.name, name);
        let (device, queue) = wait(adapter.request_device(&Default::default())).unwrap();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: None,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        Self { device, queue, pipeline, target, view }
    }
    fn submit(&self, n: u32) {
        let mut cmd = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = cmd.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            for first in (0..COUNT).step_by(n as usize) {
                pass.draw(0..6, first..first + n);
            }
        }
        self.queue.submit([cmd.finish()]);
    }
    fn finish(&self) {
        self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).unwrap();
    }
    fn read(&self) -> Vec<u8> {
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (ROW * SIDE) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut cmd = self.device.create_command_encoder(&Default::default());
        cmd.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ROW as u32),
                    rows_per_image: Some(SIDE as u32),
                },
            },
            self.target.size(),
        );
        self.queue.submit([cmd.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        self.finish();
        buf.slice(..).get_mapped_range().unwrap().to_vec()
    }
}

// Only this standalone driver measures elapsed time. Neither game reads a clock.
#[allow(clippy::disallowed_methods)]
fn measure<T>(mut submit: impl FnMut() -> T, mut finish: impl FnMut(T)) -> [f64; 2] {
    let mut submit_ns = 0;
    let mut total_ns = 0;
    for _ in 0..FRAMES {
        autoreleasepool(|_| {
            let start = Instant::now();
            let fence = submit();
            submit_ns += start.elapsed().as_nanos();
            finish(fence);
            total_ns += start.elapsed().as_nanos();
        });
    }
    [submit_ns, total_ns].map(|v| v as f64 / (FRAMES as f64 * 1000.))
}

fn main() {
    const { assert!(!cfg!(debug_assertions), "run the benchmark with --release") };
    let metal = Metal::new();
    let name = metal.device.name().to_string();
    let portable = Portable::new(&name);
    println!("Device: {name}. Microseconds per frame. Each row averages {FRAMES} frames.");
    let expected: Vec<u8> = (0..SIDE * SIDE)
        .flat_map(|p| if p % 16 < 12 && (p / SIDE) % 16 < 12 { [255; 4] } else { [0, 0, 0, 255] })
        .collect();
    for n in [1, COUNT] {
        let draws = COUNT / n;
        let m = || {
            measure(
                || metal.submit(n),
                |cmd| {
                    cmd.waitUntilCompleted();
                    assert_eq!(cmd.status(), MTLCommandBufferStatus::Completed);
                },
            )
        };
        let w = || measure(|| portable.submit(n), |()| portable.finish());
        m();
        w();
        assert!(metal.read() == expected, "Metal readback differs");
        assert!(portable.read() == expected, "wgpu readback differs");
        let mut results = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        println!("draws,pair,metal_submit,wgpu_submit,metal_complete,wgpu_complete");
        for pair in 0..PAIRS {
            let (a, b) = if pair % 2 == 0 {
                (m(), w())
            } else {
                let b = w();
                (m(), b)
            };
            let row = [a[0], b[0], a[1], b[1]];
            for (col, v) in results.iter_mut().zip(row) {
                col.push(v);
            }
            println!("{draws},{pair},{:.3},{:.3},{:.3},{:.3}", row[0], row[1], row[2], row[3]);
        }
        let medians = results.map(|mut v| {
            v.sort_by(f64::total_cmp);
            (v[PAIRS / 2 - 1] + v[PAIRS / 2]) / 2.0
        });
        println!("{draws} draws, medians {medians:.3?}");
    }
}
