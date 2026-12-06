//! The open world's look on the GPU (ADR 0037): what `look.wgsl` reads, made
//! the first time a list with a look is drawn.
//!
//! The textures made by rule are the reference's own bytes
//! (`rwgpuengine_render::look::tex`), every level of every one, in one
//! array. The sun's map is drawn each frame from the boxes and models already
//! on the GPU. The look's pass then lights each pixel of the frame's first
//! pass with the reference's formulas.

use rwgpuengine_render::look::{SHADOW_SIZE, tex};

use crate::pack::{INSTANCE_BYTES, LOOK_BYTES, LookPack, MODEL_INSTANCE_BYTES, MODEL_VERTEX_BYTES};
use crate::{DEPTH, Growing, buffer};

pub(crate) struct Gpu {
    pub pass: wgpu::RenderPipeline,
    pub sun_mesh: wgpu::RenderPipeline,
    pub sun_model: wgpu::RenderPipeline,
    layout1: wgpu::BindGroupLayout,
    layout0: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    lamps: Growing,
    squares: Growing,
    index: Growing,
    pub bind0: wgpu::BindGroup,
    textures: wgpu::TextureView,
    pub sun: wgpu::TextureView,
    /// Was there a sun's map this frame (something casts a shadow)?
    pub shadow: bool,
}

impl Gpu {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Gpu {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rwgpuengine_gpu look"),
            source: wgpu::ShaderSource::Wgsl(include_str!("look.wgsl").into()),
        });
        let storage = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout0 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("look 0"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(1),
                storage(2),
                storage(3),
            ],
        });
        let texture = |binding: u32, sample_type, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false },
            count: None,
        };
        use wgpu::TextureSampleType as T;
        use wgpu::TextureViewDimension as D;
        let layout1 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("look 1"),
            entries: &[
                texture(0, T::Float { filterable: false }, D::D2),
                texture(1, T::Float { filterable: false }, D::D2),
                texture(2, T::Uint, D::D2),
                texture(3, T::Float { filterable: false }, D::D2Array),
                texture(4, T::Depth, D::D2),
            ],
        });
        let pass_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout0), Some(&layout1)],
            immediate_size: 0,
        });
        let sun_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout0)],
            immediate_size: 0,
        });
        let pass = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("look"),
            layout: Some(&pass_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_look"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: crate::COLOR,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let corner = [wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 0, shader_location: 0 }];
        let instance = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 2 },
        ];
        let model_corner =
            [wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 }];
        let model_instance =
            [wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 3 }];
        let layout = |stride: usize, step: wgpu::VertexStepMode, attributes| {
            Some(wgpu::VertexBufferLayout { array_stride: stride as u64, step_mode: step, attributes })
        };
        use wgpu::VertexStepMode::{Instance, Vertex};
        let mesh_buffers = [layout(4, Vertex, &corner[..]), layout(INSTANCE_BYTES, Instance, &instance[..])];
        let model_buffers = [
            layout(MODEL_VERTEX_BYTES, Vertex, &model_corner[..]),
            layout(MODEL_INSTANCE_BYTES, Instance, &model_instance[..]),
        ];
        let sun = |vs: &str, buffers: &[Option<wgpu::VertexBufferLayout>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&sun_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                // Every face casts a shadow, whichever way it looks.
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    // The nearest the sun: the least depth.
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: None,
                multiview_mask: None,
                cache: None,
            })
        };
        let sun_mesh = sun("vs_mesh_sun", &mesh_buffers);
        let sun_model = sun("vs_model_sun", &model_buffers);

        // Every texture with every level, the reference's bytes.
        let array = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("look textures"),
            size: wgpu::Extent3d {
                width: tex::SIZE as u32,
                height: tex::SIZE as u32,
                depth_or_array_layers: tex::COUNT as u32,
            },
            mip_level_count: tex::LEVELS as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for layer in 0..tex::COUNT {
            for (level, bytes) in tex::levels(layer).iter().enumerate() {
                let w = (tex::SIZE >> level).max(1) as u32;
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &array,
                        mip_level: level as u32,
                        origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytes,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(w) },
                    wgpu::Extent3d { width: w, height: w, depth_or_array_layers: 1 },
                );
            }
        }
        let textures = array.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sun_map = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("look sun"),
            size: wgpu::Extent3d { width: SHADOW_SIZE as u32, height: SHADOW_SIZE as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let uniform = buffer(device, LOOK_BYTES as u64, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        let (lamps, squares, index) =
            (Growing::new(device, usage), Growing::new(device, usage), Growing::new(device, usage));
        let bind0 = bind0(device, &layout0, &uniform, &lamps, &squares, &index);
        Gpu {
            pass,
            sun_mesh,
            sun_model,
            layout1,
            layout0,
            uniform,
            lamps,
            squares,
            index,
            bind0,
            textures,
            sun: sun_map.create_view(&Default::default()),
            shadow: false,
        }
    }

    /// The bytes it holds: every level of every texture, the sun's map, the
    /// uniform block and the lamps' buffers.
    pub fn memory_bytes(&self) -> u64 {
        let textures: u64 =
            (0..tex::LEVELS).map(|l| ((tex::SIZE >> l).max(1) as u64).pow(2) * 4).sum::<u64>() * tex::COUNT as u64;
        let sun = (SHADOW_SIZE as u64).pow(2) * 4;
        textures
            + sun
            + self.uniform.size()
            + self.lamps.buffer.size()
            + self.squares.buffer.size()
            + self.index.buffer.size()
    }

    /// Send this frame's look: its uniform block, its lamps and their grid.
    pub fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, pack: &LookPack) {
        queue.write_buffer(&self.uniform, 0, &pack.uniform);
        let mut fresh = false;
        for (growing, bytes) in
            [(&mut self.lamps, &pack.lamps), (&mut self.squares, &pack.squares), (&mut self.index, &pack.index)]
        {
            fresh |= growing.reserve(device, bytes.len() as u64);
            if !bytes.is_empty() {
                queue.write_buffer(&growing.buffer, 0, bytes);
            }
        }
        if fresh {
            self.bind0 = bind0(device, &self.layout0, &self.uniform, &self.lamps, &self.squares, &self.index);
        }
        self.shadow = pack.shadow.is_some();
    }

    /// The textures the look's pass reads: the frame's first pass, its planes
    /// and materials, the textures made by rule and the sun's map.
    pub fn bind1(
        &self,
        device: &wgpu::Device,
        frame: &wgpu::TextureView,
        planes: &wgpu::TextureView,
        materials: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        fn view(binding: u32, v: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) }
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("look 1"),
            layout: &self.layout1,
            entries: &[
                view(0, frame),
                view(1, planes),
                view(2, materials),
                view(3, &self.textures),
                view(4, &self.sun),
            ],
        })
    }
}

fn bind0(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    lamps: &Growing,
    squares: &Growing,
    index: &Growing,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("look 0"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: lamps.buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: squares.buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: index.buffer.as_entire_binding() },
        ],
    })
}
