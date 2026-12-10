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

pub(crate) const ALONG: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
pub(crate) const AO_FMT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
pub(crate) const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

pub(crate) struct Gpu {
    pub pass: wgpu::RenderPipeline,
    pub pass_hdr: wgpu::RenderPipeline,
    pub along: wgpu::RenderPipeline,
    pub ao_pass: wgpu::RenderPipeline,
    pub ao_blur: wgpu::RenderPipeline,
    pub ssr: wgpu::RenderPipeline,
    pub ssr_final: wgpu::RenderPipeline,
    pub ssr_half: wgpu::RenderPipeline,
    pub ssr_compose: wgpu::RenderPipeline,
    pub ssr_compose_final: wgpu::RenderPipeline,
    pub down_first: wgpu::RenderPipeline,
    pub down: wgpu::RenderPipeline,
    pub up: wgpu::RenderPipeline,
    pub final_pass: wgpu::RenderPipeline,
    pub sun_mesh: wgpu::RenderPipeline,
    pub sun_model: wgpu::RenderPipeline,
    pub sun_model_skinned: wgpu::RenderPipeline,
    layout1: wgpu::BindGroupLayout,
    layout0: wgpu::BindGroupLayout,
    post_layout: wgpu::BindGroupLayout,
    pub empty_bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    lamps: Growing,
    squares: Growing,
    index: Growing,
    pub bind0: wgpu::BindGroup,
    textures: wgpu::TextureView,
    pub ao_one: wgpu::TextureView,
    pub sun: wgpu::TextureView,
    /// Was there a sun's map this frame (something casts a shadow)?
    pub shadow: bool,
    /// Is half-size corner shadow active this frame?
    pub ao: bool,
    /// Is 5-level bloom active this frame?
    pub bloom: bool,
    /// Are screen-space reflections active this frame?
    pub reflect: bool,
    /// Trace SSR at half size (measurement / comparison mode)?
    pub reflect_half: bool,
    /// Generation of the `skin_bones` buffer currently bound in `bind0`.
    skin_bones_gen: u64,
}

impl Gpu {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, skin_bones: &wgpu::Buffer, skin_bones_gen: u64) -> Gpu {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rwgpuengine_gpu look"),
            source: wgpu::ShaderSource::Wgsl(include_str!("look.wgsl").into()),
        });
        let storage = |binding: u32, visibility: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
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
                storage(1, wgpu::ShaderStages::FRAGMENT),
                storage(2, wgpu::ShaderStages::FRAGMENT),
                storage(3, wgpu::ShaderStages::FRAGMENT),
                storage(4, wgpu::ShaderStages::VERTEX),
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
                texture(5, T::Float { filterable: false }, D::D2),
            ],
        });
        let empty_layout = device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("look empty"), entries: &[] });
        let empty_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("look empty"),
            layout: &empty_layout,
            entries: &[],
        });
        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("look post"),
            entries: &[
                texture(0, T::Float { filterable: false }, D::D2),
                texture(1, T::Float { filterable: false }, D::D2),
                texture(2, T::Uint, D::D2),
                texture(3, T::Float { filterable: false }, D::D2),
            ],
        });
        let pass_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout0), Some(&layout1)],
            immediate_size: 0,
        });
        let post_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout0), Some(&empty_layout), Some(&post_layout)],
            immediate_size: 0,
        });
        let ssr_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout0), Some(&layout1), Some(&post_layout)],
            immediate_size: 0,
        });
        let sun_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout0)],
            immediate_size: 0,
        });
        let full = |label: &str, pipe_layout: &wgpu::PipelineLayout, entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pipe_layout),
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
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pass = full("look", &pass_layout, "fs_look", crate::COLOR);
        let pass_hdr = full("look_hdr", &pass_layout, "fs_look_hdr", HDR);
        let along = full("look_along", &post_pipe_layout, "fs_along", ALONG);
        let ao_pass = full("look_ao", &post_pipe_layout, "fs_ao", AO_FMT);
        let ao_blur = full("look_ao_blur", &post_pipe_layout, "fs_ao_blur", AO_FMT);
        let ssr = full("look_ssr", &ssr_pipe_layout, "fs_ssr", HDR);
        let ssr_final = full("look_ssr_final", &ssr_pipe_layout, "fs_ssr_final", crate::COLOR);
        let ssr_half = full("look_ssr_half", &ssr_pipe_layout, "fs_ssr_half", HDR);
        let ssr_compose = full("look_ssr_compose", &post_pipe_layout, "fs_ssr_compose", HDR);
        let ssr_compose_final = full("look_ssr_compose_final", &post_pipe_layout, "fs_ssr_compose_final", crate::COLOR);
        let down_first = full("look_down_first", &post_pipe_layout, "fs_down_first", HDR);
        let down = full("look_down", &post_pipe_layout, "fs_down", HDR);
        let up = full("look_up", &post_pipe_layout, "fs_up", HDR);
        let final_pass = full("look_final", &post_pipe_layout, "fs_final", crate::COLOR);
        let corner = [wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 0, shader_location: 0 }];
        let instance = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 2 },
        ];
        let model_corner =
            [wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 }];
        let model_instance =
            [wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 3 }];
        let skin_corner = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 16, shader_location: 2 },
        ];
        let skin_instance = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 3 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 12, shader_location: 4 },
        ];
        let layout = |stride: usize, step: wgpu::VertexStepMode, attributes| {
            Some(wgpu::VertexBufferLayout { array_stride: stride as u64, step_mode: step, attributes })
        };
        use wgpu::VertexStepMode::{Instance, Vertex};
        let mesh_buffers = [layout(4, Vertex, &corner[..]), layout(INSTANCE_BYTES, Instance, &instance[..])];
        let model_buffers = [
            layout(MODEL_VERTEX_BYTES, Vertex, &model_corner[..]),
            layout(MODEL_INSTANCE_BYTES, Instance, &model_instance[..]),
        ];
        let skin_buffers = [
            layout(MODEL_VERTEX_BYTES, Vertex, &skin_corner[..]),
            layout(MODEL_INSTANCE_BYTES, Instance, &skin_instance[..]),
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
        let sun_model_skinned = sun("vs_model_sun_skinned", &skin_buffers);

        // Every surface texture plus the procedural cloud layer, with every mip level,
        // the reference's bytes.
        let array = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("look textures"),
            size: wgpu::Extent3d {
                width: tex::SIZE as u32,
                height: tex::SIZE as u32,
                depth_or_array_layers: tex::ALL_COUNT as u32,
            },
            mip_level_count: tex::LEVELS as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for layer in 0..tex::ALL_COUNT {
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
        // 1x1 white fallback texture for AO binding when `ao` is off.
        let ao_one_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("look ao one"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: AO_FMT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &ao_one_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255u8],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        let ao_one = ao_one_tex.create_view(&Default::default());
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
        let bind0 = bind0(device, &layout0, &uniform, &lamps, &squares, &index, skin_bones);
        Gpu {
            pass,
            pass_hdr,
            along,
            ao_pass,
            ao_blur,
            ssr,
            ssr_final,
            ssr_half,
            ssr_compose,
            ssr_compose_final,
            down_first,
            down,
            up,
            final_pass,
            sun_mesh,
            sun_model,
            sun_model_skinned,
            layout1,
            layout0,
            post_layout,
            empty_bind,
            uniform,
            lamps,
            squares,
            index,
            bind0,
            textures,
            ao_one,
            sun: sun_map.create_view(&Default::default()),
            shadow: false,
            ao: false,
            bloom: false,
            reflect: false,
            reflect_half: false,
            skin_bones_gen,
        }
    }

    /// The bytes it holds: every level of every texture, the sun's map, the
    /// uniform block and the lamps' buffers.
    pub fn memory_bytes(&self) -> u64 {
        let textures: u64 =
            (0..tex::LEVELS).map(|l| ((tex::SIZE >> l).max(1) as u64).pow(2) * 4).sum::<u64>() * tex::ALL_COUNT as u64;
        let sun = (SHADOW_SIZE as u64).pow(2) * 4;
        textures
            + sun
            + self.uniform.size()
            + self.lamps.buffer.size()
            + self.squares.buffer.size()
            + self.index.buffer.size()
    }

    /// Send this frame's look: its uniform block, its lamps and their grid.
    pub fn write(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pack: &LookPack,
        skin_bones: &wgpu::Buffer,
        skin_bones_gen: u64,
    ) {
        queue.write_buffer(&self.uniform, 0, &pack.uniform);
        let mut fresh = self.skin_bones_gen != skin_bones_gen;
        for (growing, bytes) in
            [(&mut self.lamps, &pack.lamps), (&mut self.squares, &pack.squares), (&mut self.index, &pack.index)]
        {
            fresh |= growing.reserve(device, bytes.len() as u64);
            if !bytes.is_empty() {
                queue.write_buffer(&growing.buffer, 0, bytes);
            }
        }
        if fresh {
            self.bind0 =
                bind0(device, &self.layout0, &self.uniform, &self.lamps, &self.squares, &self.index, skin_bones);
            self.skin_bones_gen = skin_bones_gen;
        }
        self.shadow = pack.shadow.is_some();
        self.ao = pack.ao;
        self.bloom = pack.bloom;
        self.reflect = pack.reflect;
        self.reflect_half = pack.reflect_half;
    }

    /// The textures the look's pass reads: the frame's first pass, its planes
    /// and materials, the textures made by rule, the sun's map, and the AO map.
    pub fn bind1(
        &self,
        device: &wgpu::Device,
        frame: &wgpu::TextureView,
        planes: &wgpu::TextureView,
        materials: &wgpu::TextureView,
        ao: Option<&wgpu::TextureView>,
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
                view(5, ao.unwrap_or(&self.ao_one)),
            ],
        })
    }

    /// Bind inputs for a Group 2 post-process pass (along, AO, bloom, final).
    pub fn bind_post(
        &self,
        device: &wgpu::Device,
        a: &wgpu::TextureView,
        b: &wgpu::TextureView,
        mat: &wgpu::TextureView,
        frame: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        fn view(binding: u32, v: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) }
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("look post"),
            layout: &self.post_layout,
            entries: &[view(0, a), view(1, b), view(2, mat), view(3, frame)],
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
    skin_bones: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("look 0"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: lamps.buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: squares.buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: index.buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 4, resource: skin_bones.as_entire_binding() },
        ],
    })
}
