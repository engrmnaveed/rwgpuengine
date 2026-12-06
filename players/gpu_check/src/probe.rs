//! Which kinds of draw this adapter draws right (ADR 0037).
//!
//! The open-world study's frame was wrong on GitHub's macOS runner (an Apple
//! Paravirtual device): its big meshes were drawn with triangles joining the
//! wrong corners, whichever way depth ran. Its meshes are drawn with
//! `draw_indexed` from one shared vertex buffer, where the engine's renderer,
//! right on that runner, uses plain `draw`. Each draw here covers a 4 x 4
//! target with one triangle and says by its color which corners it was given:
//! the right ones are numbered from 70,000, past what 16 bits can count.

/// The corner the right triangle starts at; `RIGHT & 0xffff` is 4,464.
const RIGHT: u32 = 70_000;

const SHADER: &str = r#"
struct V { @builtin(position) pos: vec4<f32>, @location(0) value: f32, @location(1) inst: f32 };
@vertex fn vs(@location(0) p: vec2<f32>, @location(1) value: f32, @location(2) inst: f32) -> V {
  var o: V;
  o.pos = vec4<f32>(p, 0.0, 1.0);
  o.value = value;
  o.inst = inst;
  return o;
}
@fragment fn fs(i: V) -> @location(0) vec4<f32> { return vec4<f32>(i.value, i.inst, 0.0, 1.0); }
"#;

/// One line for the gate's output: each kind of draw, `ok` or what it drew.
pub fn draws(device: &wgpu::Device, queue: &wgpu::Queue) -> String {
    let n = RIGHT + 3;
    // Every three corners in a row cover the target; the right ones are worth 1, the others a quarter.
    let mut corners = Vec::with_capacity(n as usize * 12);
    for i in 0..n {
        let p: [f32; 2] = [[-1.0, -1.0], [3.0, -1.0], [-1.0, 3.0]][(i % 3) as usize];
        let value: f32 = if i >= RIGHT { 1.0 } else { 0.25 };
        for v in [p[0], p[1], value] {
            corners.extend_from_slice(&v.to_le_bytes());
        }
    }
    // Ten instances, each worth a tenth more than the last.
    let instances: Vec<u8> = (0..10).flat_map(|k| (k as f32 / 10.0).to_le_bytes()).collect();
    let indices: Vec<u8> = [RIGHT, RIGHT + 1, RIGHT + 2, 0, 1, 2].iter().flat_map(|i| i.to_le_bytes()).collect();
    let make = |bytes: &[u8], usage: wgpu::BufferUsages| {
        let b = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: bytes.len() as u64,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&b, 0, bytes);
        b
    };
    let (vertex, instance, index) = (
        make(&corners, wgpu::BufferUsages::VERTEX),
        make(&instances, wgpu::BufferUsages::VERTEX),
        make(&indices, wgpu::BufferUsages::INDEX),
    );
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("draw probe"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("draw probe"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32],
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 4,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![2 => Float32],
                }),
            ],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    // (what is tried, the color it gives when right).
    let kinds: [(&str, [u8; 2]); 4] = [
        ("plain draw", [255, 0]),
        ("indices past 65,535", [255, 0]),
        ("base vertex", [255, 0]),
        ("first instance", [255, 128]),
    ];
    let mut out = Vec::new();
    for (k, (name, want)) in kinds.iter().enumerate() {
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_vertex_buffer(0, vertex.slice(..));
            pass.set_vertex_buffer(1, instance.slice(..));
            pass.set_index_buffer(index.slice(..), wgpu::IndexFormat::Uint32);
            match k {
                0 => pass.draw(RIGHT..RIGHT + 3, 0..1),
                1 => pass.draw_indexed(0..3, 0, 0..1),
                2 => pass.draw_indexed(3..6, RIGHT as i32, 0..1),
                _ => pass.draw(RIGHT..RIGHT + 3, 5..6),
            }
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 256 * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(4) },
            },
            wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        if device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).is_err() {
            out.push(format!("{name}: no answer"));
            continue;
        }
        let px = match buffer.slice(..).get_mapped_range() {
            Ok(data) => [data[256 + 4], data[256 + 5]],
            Err(_) => {
                out.push(format!("{name}: no answer"));
                continue;
            }
        };
        buffer.unmap();
        // Within a level of the color it should be: the adapter rounds its own way.
        let near = px.iter().zip(want).all(|(a, b)| a.abs_diff(*b) <= 1);
        out.push(if near {
            format!("{name}: ok")
        } else {
            format!("{name}: WRONG (red {}, green {}, where {} and {})", px[0], px[1], want[0], want[1])
        });
    }
    format!("draws: {}", out.join("; "))
}
