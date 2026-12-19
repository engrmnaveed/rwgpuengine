//! `rwgpuengine_gpu` — a render list drawn with wgpu, for players.
//!
//! The agent's half of the engine never needs a GPU: the CPU reference
//! renderer (`rwgpuengine_render::reference`) is the source of truth for
//! every visual check. This crate is the players' half. It draws the same
//! [`RenderList`] by the same rules, fast, and `cargo xtask gpu` holds its
//! picture to the reference's (ADR 0021).
//!
//! There is no window here and nothing blocks. A [`Renderer`] is handed a
//! ready `wgpu::Device` and `wgpu::Queue`:
//!
//! ```text
//! let mut renderer = Renderer::new(&device, Options::default());
//! renderer.draw(&device, &queue, &list);            // into its own frame
//! renderer.present(&device, &queue, &view, format, None, false);   // a window or a canvas
//! let copy = renderer.copy_frame(&device, &queue);  // or the bytes, for a check
//! ```
//!
//! The frame is the list's size (`list.view`) in RGBA8 with no sRGB
//! encoding, so its bytes are the reference's bytes. [`Renderer::present`]
//! scales it onto whatever the player shows it on.
//!
//! `README.md` next to this crate's manifest says what a player needs: the
//! calls in order, which surface format to pick, what the device must offer,
//! and the commands of the edit loop.

mod look;
mod pack;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use rwgpuengine_render::{ChunkId, Instance, Light, Model, Rect, RenderList};

use pack::{
    COLUMNS_BYTES, GLOBALS_BYTES, Glass, INSTANCE_BYTES, MODEL_INSTANCE_BYTES, MODEL_VERTEX_BYTES, SHAPE_BYTES,
};

/// The exact wgpu this crate is written against.
pub use wgpu;

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// 32-bit float depth: the renderer writes exact bit patterns into it.
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The look's first pass (ADR 0037): beside the color, each pixel's face's
/// plane and material. With the color, 28 bytes a pixel: WebGPU allows 32.
const PLANE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
const MATERIAL: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Uint;

/// How see-through colors are mixed with what is behind them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    /// In the fragment shader, with the reference's integer arithmetic, from
    /// a copy of the picture so far. Things that overlap need a pass each.
    Exact,
    /// By the GPU's blender. One pass, but some adapters round differently.
    Hardware,
}

/// Where the 8-bit color of a face under the light comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceColor {
    /// A table filled by the reference's own function; the GPU only selects.
    Table,
    /// Multiplied and rounded in the vertex shader.
    Shader,
}

/// The depth of a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardDepth {
    /// Upright above its anchor, lying below it: a depth per pixel row.
    TwoPlanes,
    /// The anchor's depth everywhere.
    Anchor,
}

/// How the iso view's depth is stored in the depth buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsoDepth {
    /// Along the float's exponent: the precision is where the scene is.
    Exponent,
    /// A straight line from 1 to 0, which puts the scene at 0.5.
    Line,
}

/// Where the pixel column of a box's corner comes from in the iso view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Columns {
    /// From the CPU, computed and snapped as the reference does: four
    /// numbers per instance, sent again when the camera moves.
    Reference,
    /// From the GPU's projection, like every other coordinate.
    Projected,
}

/// The point positions are measured from before the GPU projects them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The camera's center: small numbers where the picture is.
    Camera,
    World,
}

/// The choices ADR 0021 measured. [`Options::default`] is what was chosen
/// and what players get; the others exist so the measurement can be repeated
/// (`cargo xtask gpu --study`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub blend: Blend,
    pub color: FaceColor,
    pub cards: CardDepth,
    pub origin: Origin,
    pub iso_depth: IsoDepth,
    pub columns: Columns,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            blend: Blend::Exact,
            color: FaceColor::Table,
            cards: CardDepth::TwoPlanes,
            origin: Origin::Camera,
            iso_depth: IsoDepth::Exponent,
            columns: Columns::Reference,
        }
    }
}

/// What the last [`Renderer::draw`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Render passes: one, plus one for each time see-through things
    /// overlapped what was drawn since the last copy of the picture.
    pub passes: u32,
    pub draws: u32,
    /// Were the instances sent to the GPU again (they changed)?
    pub uploaded_instances: bool,
    /// Were the corner columns of the iso view computed and sent again (the
    /// camera or the instances changed)?
    pub uploaded_columns: bool,
    /// Were the models baked and sent again (a shape list in the picture is
    /// new, or the light changed)?
    pub uploaded_models: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pipe {
    Side,
    Level,
    /// The faces of models (`[[shape]]` lists): the same two rules.
    ModelSide,
    ModelLevel,
    /// Skinned models (ADR 0043): deformed through `bones` in `vs_model_skinned`.
    ModelSkinned,
    Card,
    Overlay,
    SideGlass,
    LevelGlass,
    CardGlass,
    OverlayGlass,
    /// The look's first pass: the same rules, and each pixel's face beside its color.
    GSide,
    GLevel,
    GModelSide,
    GModelLevel,
    GModelSkinned,
    GCard,
}

impl Pipe {
    fn glass(self) -> bool {
        matches!(self, Pipe::SideGlass | Pipe::LevelGlass | Pipe::CardGlass | Pipe::OverlayGlass)
    }

    /// Does it write the look's first pass (three targets)?
    fn g(self) -> bool {
        matches!(
            self,
            Pipe::GSide | Pipe::GLevel | Pipe::GModelSide | Pipe::GModelLevel | Pipe::GModelSkinned | Pipe::GCard
        )
    }

    /// The same rule in the look's first pass.
    fn for_look(self) -> Pipe {
        match self {
            Pipe::Side => Pipe::GSide,
            Pipe::Level => Pipe::GLevel,
            Pipe::ModelSide => Pipe::GModelSide,
            Pipe::ModelLevel => Pipe::GModelLevel,
            Pipe::ModelSkinned => Pipe::GModelSkinned,
            Pipe::Card => Pipe::GCard,
            other => other,
        }
    }
}

struct Cmd {
    pipe: Pipe,
    vertices: std::ops::Range<u32>,
    instances: std::ops::Range<u32>,
}

/// A buffer that grows when it has to.
struct Growing {
    buffer: wgpu::Buffer,
    usage: wgpu::BufferUsages,
}

impl Growing {
    fn new(device: &wgpu::Device, usage: wgpu::BufferUsages) -> Growing {
        Growing { buffer: buffer(device, 4096, usage), usage }
    }

    fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        self.reserve(device, bytes.len() as u64);
        if !bytes.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytes);
        }
    }

    /// Make room for `size` bytes; what the buffer held is not kept. Says
    /// whether the buffer is a new one.
    fn reserve(&mut self, device: &wgpu::Device, size: u64) -> bool {
        if size <= self.buffer.size() {
            return false;
        }
        self.buffer = buffer(device, size.next_power_of_two(), self.usage);
        true
    }
}

/// The bindings every pipeline has: the globals, the models' corner columns, and skin bones.
fn bind_globals(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    columns: &wgpu::Buffer,
    skin_bones: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: columns.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: skin_bones.as_entire_binding() },
        ],
    })
}

fn buffer(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false })
}

/// The textures a frame is drawn into.
struct Target {
    width: u32,
    height: u32,
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    /// A copy of the picture so far, for see-through colors.
    prev: wgpu::Texture,
    prev_bind: wgpu::BindGroup,
    /// The look's first pass: each pixel's face's plane and material, made
    /// the first time a list with a look is drawn at this size.
    look: Option<LookTarget>,
}

struct AoTargets {
    raw: wgpu::TextureView,
    blur: wgpu::TextureView,
    bytes: u64,
}

struct BloomPyramid {
    down: [wgpu::TextureView; 5],
    up: [wgpu::TextureView; 4],
    bytes: u64,
}

struct LookTarget {
    planes: wgpu::TextureView,
    materials: wgpu::TextureView,
    base_bytes: u64,
    /// Shared view-axis distance (`R32Float`, allocated when AO or SSR is active).
    along: Option<(wgpu::TextureView, u64)>,
    ao: Option<AoTargets>,
    /// Exposed linear HDR target (`Rgba16Float`, allocated when bloom or SSR is active).
    hdr_a: Option<(wgpu::TextureView, u64)>,
    /// Post-SSR HDR target (`Rgba16Float`, allocated only when both SSR and bloom are active).
    hdr_b: Option<(wgpu::TextureView, u64)>,
    /// Half-res SSR target (`Rgba16Float`, allocated only when half-res SSR is active).
    ssr_half: Option<(wgpu::TextureView, u64)>,
    bloom: Option<BloomPyramid>,
}

impl LookTarget {
    fn memory_bytes(&self) -> u64 {
        self.base_bytes
            + self.along.as_ref().map_or(0, |(_, b)| *b)
            + self.ao.as_ref().map_or(0, |a| a.bytes)
            + self.hdr_a.as_ref().map_or(0, |(_, b)| *b)
            + self.hdr_b.as_ref().map_or(0, |(_, b)| *b)
            + self.ssr_half.as_ref().map_or(0, |(_, b)| *b)
            + self.bloom.as_ref().map_or(0, |b| b.bytes)
    }
}

fn tex_2d(device: &wgpu::Device, width: u32, height: u32, format: wgpu::TextureFormat) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

impl Target {
    /// The look's first pass's textures (plus lazily allocated AO, SSR and bloom targets)
    /// at the frame's size.
    fn look(
        &mut self,
        device: &wgpu::Device,
        need_ao: bool,
        need_bloom: bool,
        need_reflect: bool,
        reflect_half: bool,
    ) -> &LookTarget {
        let (w, h) = (self.width.max(1), self.height.max(1));
        let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
        let t = self.look.get_or_insert_with(|| LookTarget {
            planes: tex_2d(device, w, h, PLANE),
            materials: tex_2d(device, w, h, MATERIAL),
            base_bytes: u64::from(w) * u64::from(h) * (16 + 8),
            along: None,
            ao: None,
            hdr_a: None,
            hdr_b: None,
            ssr_half: None,
            bloom: None,
        });
        if need_ao || need_reflect {
            t.along.get_or_insert_with(|| (tex_2d(device, w, h, look::ALONG), u64::from(w) * u64::from(h) * 4));
        } else {
            t.along = None;
        }
        if need_ao {
            t.ao.get_or_insert_with(|| AoTargets {
                raw: tex_2d(device, hw, hh, look::AO_FMT),
                blur: tex_2d(device, hw, hh, look::AO_FMT),
                bytes: u64::from(hw) * u64::from(hh) * 2,
            });
        } else {
            t.ao = None;
        }
        if need_bloom || need_reflect {
            t.hdr_a.get_or_insert_with(|| (tex_2d(device, w, h, look::HDR), u64::from(w) * u64::from(h) * 8));
        } else {
            t.hdr_a = None;
        }
        if need_reflect && need_bloom {
            t.hdr_b.get_or_insert_with(|| (tex_2d(device, w, h, look::HDR), u64::from(w) * u64::from(h) * 8));
        } else {
            t.hdr_b = None;
        }
        if need_reflect && reflect_half {
            t.ssr_half.get_or_insert_with(|| (tex_2d(device, hw, hh, look::HDR), u64::from(hw) * u64::from(hh) * 8));
        } else {
            t.ssr_half = None;
        }
        if need_bloom {
            t.bloom.get_or_insert_with(|| {
                let mut dims = [(1u32, 1u32); 5];
                let (mut sw, mut sh) = (w, h);
                for slot in &mut dims {
                    sw = (sw / 2).max(1);
                    sh = (sh / 2).max(1);
                    *slot = (sw, sh);
                }
                let down = dims.map(|(dw, dh)| tex_2d(device, dw, dh, look::HDR));
                let up = std::array::from_fn(|k| tex_2d(device, dims[k].0, dims[k].1, look::HDR));
                let down_px: u64 = dims.iter().map(|(dw, dh)| u64::from(*dw) * u64::from(*dh)).sum();
                let up_px: u64 = dims[..4].iter().map(|(dw, dh)| u64::from(*dw) * u64::from(*dh)).sum();
                BloomPyramid { down, up, bytes: (down_px + up_px) * 8 }
            });
        } else {
            t.bloom = None;
        }
        t
    }
}

/// Draws render lists with wgpu.
pub struct Renderer {
    options: Options,
    /// Each pipeline, and the view it is for if it is for one (sides store
    /// their depth differently in the iso view).
    pipes: Vec<(Pipe, Option<bool>, wgpu::RenderPipeline)>,
    globals: wgpu::Buffer,
    globals_layout: wgpu::BindGroupLayout,
    globals_bind: wgpu::BindGroup,
    prev_layout: wgpu::BindGroupLayout,
    sides: wgpu::Buffer,
    levels: wgpu::Buffer,
    instances: Growing,
    /// The iso view: each instance's corner columns, and the view and camera
    /// they were computed for.
    columns: Growing,
    columns_for: Option<(rwgpuengine_render::View, rwgpuengine_render::Camera)>,
    shapes: Growing,
    target: Option<Target>,
    /// The instances on the GPU, and the list they were made from.
    held: Option<(Vec<Instance>, pack::Instances, pack::ModelInstances)>,
    /// The models on the GPU as meshes, and what they were baked from.
    models: Option<(Vec<Model>, Light, pack::Models)>,
    model_vertices: Growing,
    model_instances: Growing,
    /// The iso view: every corner column of every instance of a model (a
    /// storage buffer: how many an instance has depends on its model).
    model_columns: Growing,
    /// Per-instance skin bone transforms (ADR 0043).
    skin_bones: Growing,
    /// Incremented whenever `skin_bones` reallocates, so `look::Gpu::bind0` rebinds even across non-looked draws.
    skin_bones_gen: u64,
    /// The skin bones last uploaded to the GPU.
    skin_bones_held: Option<Vec<rwgpuengine_render::skin::BoneMat>>,
    /// Identity model-instance buffer `[0, 0, 0, u32::MAX]` shared by all streamed chunks.
    chunk_origin: wgpu::Buffer,
    /// Streamed district chunks currently resident on the GPU, keyed by [`ChunkId`].
    chunks: BTreeMap<ChunkId, GpuChunk>,
    blit: Blit,
    stats: Stats,
    /// The look's resources, made the first time a list with a look is drawn.
    look: Option<look::Gpu>,
}

/// One streamed chunk uploaded into its own vertex buffer (dropped when out of reach).
struct GpuChunk {
    buffer: wgpu::Buffer,
    levels: std::ops::Range<u32>,
    sides: std::ops::Range<u32>,
}

struct Blit {
    module: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    sharp: wgpu::Sampler,
    smooth: wgpu::Sampler,
    pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
}

impl Renderer {
    /// The device needs no features and no limits beyond wgpu's defaults
    /// for WebGPU; `wgpu::Limits::downlevel_defaults()` is enough.
    pub fn new(device: &wgpu::Device, options: Options) -> Renderer {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rwgpuengine_gpu"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let buffer_entry =
            |binding: u32, visibility: wgpu::ShaderStages, ty: wgpu::BufferBindingType| wgpu::BindGroupLayoutEntry {
                binding,
                visibility,
                ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            };
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                buffer_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, wgpu::BufferBindingType::Uniform),
                // The models' corner columns, read by their vertex shader.
                buffer_entry(1, wgpu::ShaderStages::VERTEX, wgpu::BufferBindingType::Storage { read_only: true }),
                // Per-instance skin bone transforms (ADR 0043).
                buffer_entry(2, wgpu::ShaderStages::VERTEX, wgpu::BufferBindingType::Storage { read_only: true }),
            ],
        });
        let prev_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let plain = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });
        let with_prev = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&globals_layout), Some(&prev_layout)],
            immediate_size: 0,
        });

        let corner = [wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 0, shader_location: 0 }];
        let instance = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 2 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 24, shader_location: 3 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 28, shader_location: 4 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 32, shader_location: 5 },
        ];
        let shape = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Sint32x4, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Sint32x4, offset: 16, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Sint32x4, offset: 32, shader_location: 2 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 48, shader_location: 3 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 52, shader_location: 4 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 56, shader_location: 5 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 72, shader_location: 6 },
        ];
        let columns = [wgpu::VertexAttribute { format: wgpu::VertexFormat::Sint32x4, offset: 0, shader_location: 6 }];
        let model_corner = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 12, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 16, shader_location: 2 },
            // The look's: the face's normal, its shape's color, its texture, glass and glow.
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 20, shader_location: 5 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 32, shader_location: 6 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint8x4, offset: 36, shader_location: 7 },
        ];
        let model_instance = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 3 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 12, shader_location: 4 },
        ];
        let model_buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: MODEL_VERTEX_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &model_corner,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: MODEL_INSTANCE_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &model_instance,
            }),
        ];
        let mesh_buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: 4,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &corner,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: INSTANCE_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &instance,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: COLUMNS_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &columns,
            }),
        ];
        let shape_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: SHAPE_BYTES as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &shape,
        })];

        let exact = options.blend == Blend::Exact;
        // The GPU's own blender, for the study: color over what is there,
        // and the target stays opaque.
        let hardware = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let plain_target =
            [Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })];
        let g_targets = [
            Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL }),
            Some(wgpu::ColorTargetState { format: PLANE, blend: None, write_mask: wgpu::ColorWrites::ALL }),
            Some(wgpu::ColorTargetState { format: MATERIAL, blend: None, write_mask: wgpu::ColorWrites::ALL }),
        ];
        let make = |pipe: Pipe, vs: &str, fs: &str, fs_x: &str, mesh: bool, in_world: bool| {
            let glass = pipe.glass();
            let fs = if glass && exact { fs_x } else { fs };
            let buffers: &[Option<wgpu::VertexBufferLayout>] = match pipe {
                Pipe::ModelSide
                | Pipe::ModelLevel
                | Pipe::ModelSkinned
                | Pipe::GModelSide
                | Pipe::GModelLevel
                | Pipe::GModelSkinned => &model_buffers,
                _ if mesh => &mesh_buffers,
                _ => &shape_buffers,
            };
            let glass_target = [Some(wgpu::ColorTargetState {
                format: COLOR,
                blend: (glass && !exact).then_some(hardware),
                write_mask: wgpu::ColorWrites::ALL,
            })];
            let targets: &[Option<wgpu::ColorTargetState>] = if pipe.g() {
                &g_targets
            } else if glass {
                &glass_target
            } else {
                &plain_target
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(if glass && exact { &with_prev } else { &plain }),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    // The reference's faces are clockwise on the screen.
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: mesh.then_some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    // See-through things hide nothing drawn after them.
                    depth_write_enabled: Some(in_world && !glass),
                    // Reversed depth: the larger value is the nearer one.
                    depth_compare: Some(if in_world {
                        wgpu::CompareFunction::Greater
                    } else {
                        wgpu::CompareFunction::Always
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // Sides store their depth differently in the iso view.
        let mut pipes = vec![
            (Pipe::Level, None, make(Pipe::Level, "vs_mesh", "fs_level", "fs_level_x", true, true)),
            (Pipe::ModelLevel, None, make(Pipe::ModelLevel, "vs_model", "fs_level", "fs_level_x", true, true)),
            (Pipe::Card, None, make(Pipe::Card, "vs_shape", "fs_card", "fs_card_x", false, true)),
            (Pipe::Overlay, None, make(Pipe::Overlay, "vs_shape", "fs_overlay", "fs_overlay_x", false, false)),
            (Pipe::LevelGlass, None, make(Pipe::LevelGlass, "vs_mesh", "fs_level", "fs_level_x", true, true)),
            (Pipe::CardGlass, None, make(Pipe::CardGlass, "vs_shape", "fs_card", "fs_card_x", false, true)),
            (
                Pipe::OverlayGlass,
                None,
                make(Pipe::OverlayGlass, "vs_shape", "fs_overlay", "fs_overlay_x", false, false),
            ),
        ];
        for iso in [false, true] {
            let (side, side_x) = if iso { ("fs_side_iso", "fs_side_iso_x") } else { ("fs_side", "fs_side_x") };
            pipes.push((Pipe::Side, Some(iso), make(Pipe::Side, "vs_mesh", side, side_x, true, true)));
            pipes.push((Pipe::ModelSide, Some(iso), make(Pipe::ModelSide, "vs_model", side, side_x, true, true)));
            let skin_fs = if iso { "fs_skinned_iso" } else { "fs_skinned" };
            pipes.push((
                Pipe::ModelSkinned,
                Some(iso),
                make(Pipe::ModelSkinned, "vs_model_skinned", skin_fs, skin_fs, true, true),
            ));
            pipes.push((Pipe::SideGlass, Some(iso), make(Pipe::SideGlass, "vs_mesh", side, side_x, true, true)));
            let g = if iso { "fs_side_iso_g" } else { "fs_side_g" };
            pipes.push((Pipe::GSide, Some(iso), make(Pipe::GSide, "vs_mesh", g, g, true, true)));
            pipes.push((Pipe::GModelSide, Some(iso), make(Pipe::GModelSide, "vs_model", g, g, true, true)));
            let skin_g = if iso { "fs_skinned_iso_g" } else { "fs_skinned_g" };
            pipes.push((
                Pipe::GModelSkinned,
                Some(iso),
                make(Pipe::GModelSkinned, "vs_model_skinned", skin_g, skin_g, true, true),
            ));
        }
        pipes.push((Pipe::GLevel, None, make(Pipe::GLevel, "vs_mesh", "fs_level_g", "fs_level_g", true, true)));
        pipes.push((
            Pipe::GModelLevel,
            None,
            make(Pipe::GModelLevel, "vs_model", "fs_level_g", "fs_level_g", true, true),
        ));
        pipes.push((Pipe::GCard, None, make(Pipe::GCard, "vs_shape", "fs_card_g", "fs_card_g", false, true)));

        let globals = buffer(device, GLOBALS_BYTES as u64, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let model_columns = Growing::new(device, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        let skin_bones = Growing::new(device, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        let globals_bind = bind_globals(device, &globals_layout, &globals, &model_columns.buffer, &skin_bones.buffer);
        let vertex = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
        let mesh = |faces: std::ops::Range<usize>| {
            let bytes = pack::mesh(faces);
            let b = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: bytes.len() as u64,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: true,
            });
            b.get_mapped_range_mut(..).expect("a new buffer is mapped").copy_from_slice(&bytes);
            b.unmap();
            b
        };

        let blit_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rwgpuengine_gpu blit"),
            source: wgpu::ShaderSource::Wgsl(include_str!("blit.wgsl").into()),
        });
        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = |filter: wgpu::FilterMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        };

        let chunk_origin = {
            let mut bytes = [0u8; MODEL_INSTANCE_BYTES];
            bytes[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
            let b = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("chunk origin"),
                size: bytes.len() as u64,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: true,
            });
            b.get_mapped_range_mut(..).expect("a new buffer is mapped").copy_from_slice(&bytes);
            b.unmap();
            b
        };

        Renderer {
            options,
            pipes,
            globals,
            globals_layout,
            globals_bind,
            prev_layout,
            sides: mesh(0..4),
            levels: mesh(4..6),
            instances: Growing::new(device, vertex),
            columns: Growing::new(device, vertex),
            columns_for: None,
            shapes: Growing::new(device, vertex),
            target: None,
            held: None,
            models: None,
            model_vertices: Growing::new(device, vertex),
            model_instances: Growing::new(device, vertex),
            model_columns,
            skin_bones,
            skin_bones_gen: 0,
            skin_bones_held: None,
            chunk_origin,
            chunks: BTreeMap::new(),
            blit: Blit {
                module: blit_module,
                layout: blit_layout,
                sharp: sampler(wgpu::FilterMode::Nearest),
                smooth: sampler(wgpu::FilterMode::Linear),
                pipelines: Vec::new(),
            },
            stats: Stats::default(),
            look: None,
        }
    }

    pub fn options(&self) -> Options {
        self.options
    }

    /// What the last [`draw`](Renderer::draw) did.
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// The number of streamed chunks currently resident on the GPU.
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Bytes of GPU vertex buffers held by streamed chunks right now.
    pub fn chunk_memory_bytes(&self) -> u64 {
        self.chunks.values().map(|c| c.buffer.size()).sum()
    }

    /// The bytes of GPU memory this renderer holds: its buffers and textures
    /// as made (what a driver adds around them is not known here).
    pub fn memory_bytes(&self) -> u64 {
        let buffers = [
            &self.instances,
            &self.columns,
            &self.shapes,
            &self.model_vertices,
            &self.model_instances,
            &self.model_columns,
            &self.skin_bones,
        ]
        .iter()
        .map(|g| g.buffer.size())
        .sum::<u64>()
            + self.globals.size()
            + self.sides.size()
            + self.levels.size()
            + self.chunk_origin.size()
            + self.chunk_memory_bytes();
        let frame = self.target.as_ref().map_or(0, |t| {
            let px = u64::from(t.width) * u64::from(t.height);
            // Color, its copy and depth; plus the look's G-buffer and any active AO/bloom targets.
            px * (4 + 4 + 4) + t.look.as_ref().map_or(0, LookTarget::memory_bytes)
        });
        buffers + frame + self.look.as_ref().map_or(0, look::Gpu::memory_bytes)
    }

    /// The frame's size in pixels: the size of the last list drawn.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.target.as_ref().map(|t| (t.width, t.height))
    }

    /// The frame as a texture view (RGBA8, not sRGB), for a caller that
    /// wants to show it its own way.
    pub fn frame(&self) -> Option<&wgpu::TextureView> {
        self.target.as_ref().map(|t| &t.color_view)
    }

    fn pipe(&self, pipe: Pipe, iso: bool) -> &wgpu::RenderPipeline {
        let found = self.pipes.iter().find(|(p, view, _)| *p == pipe && view.is_none_or(|v| v == iso));
        &found.expect("every pipeline is built").2
    }

    fn target(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if self.target.as_ref().is_some_and(|t| (t.width, t.height) == (width, height)) {
            return;
        }
        let size = wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 };
        let texture = |format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        use wgpu::TextureUsages as U;
        let color = texture(COLOR, U::RENDER_ATTACHMENT | U::COPY_SRC | U::TEXTURE_BINDING);
        let depth = texture(DEPTH, U::RENDER_ATTACHMENT);
        let prev = texture(COLOR, U::COPY_DST | U::TEXTURE_BINDING);
        let prev_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.prev_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&prev.create_view(&Default::default())),
            }],
        });
        self.target = Some(Target {
            width,
            height,
            color_view: color.create_view(&Default::default()),
            depth_view: depth.create_view(&Default::default()),
            color,
            prev,
            prev_bind,
            look: None,
        });
    }

    /// Draw `list` into the renderer's frame, replacing what was there.
    ///
    /// Nothing waits for the GPU here. Instances are sent to the GPU only
    /// when they differ from the last list's, so a camera that moves over a
    /// still world uploads a few hundred bytes.
    pub fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, list: &RenderList) -> wgpu::SubmissionIndex {
        self.target(device, list.view.width, list.view.height);
        let mut stats = Stats::default();

        // The models as meshes: baked again only when a shape list in the
        // picture is new (or the light changed), which is rare.
        if self.models.as_ref().is_none_or(|(of, light, _)| *of != list.models || *light != list.light) {
            let packed = pack::models(&list.models, &list.light);
            self.model_vertices.write(device, queue, &packed.vertices);
            self.models = Some((list.models.clone(), list.light, packed));
            stats.uploaded_models = true;
        }
        let meshes = &self.models.as_ref().expect("just set").2;
        if stats.uploaded_models || self.held.as_ref().is_none_or(|(of, _, _)| *of != list.instances) {
            let packed = pack::instances(&list.instances);
            self.instances.write(device, queue, &packed.bytes);
            let of_models = pack::model_instances(&list.instances, meshes);
            self.model_instances.write(device, queue, &of_models.bytes);
            self.held = Some((list.instances.clone(), packed, of_models));
            stats.uploaded_instances = true;
        }
        let (_, solid, of_models) = self.held.as_ref().expect("just set");
        let view = pack::View::new(list);
        let iso = view.iso();
        // The corner columns of the iso view depend on the camera: sent when
        // it or the instances changed. In perspective they are not read.
        let fresh = self.columns.reserve(device, (solid.order.len() * COLUMNS_BYTES) as u64);
        // The models' columns and skin bones are bound with the globals: a new buffer needs a new binding.
        let fresh_for_models = self.model_columns.reserve(device, of_models.columns as u64 * 4);
        let mut fresh_skin_bones = false;
        if self.skin_bones_held.as_ref().is_none_or(|b| *b != list.skin_bones) {
            let bytes = pack::skin_bones(&list.skin_bones);
            fresh_skin_bones = self.skin_bones.reserve(device, bytes.len() as u64);
            if fresh_skin_bones {
                self.skin_bones_gen += 1;
            }
            queue.write_buffer(&self.skin_bones.buffer, 0, &bytes);
            self.skin_bones_held = Some(list.skin_bones.clone());
        }
        if fresh_for_models || fresh_skin_bones {
            self.globals_bind = bind_globals(
                device,
                &self.globals_layout,
                &self.globals,
                &self.model_columns.buffer,
                &self.skin_bones.buffer,
            );
        }
        let seen = Some((list.view, list.camera));
        if iso && self.options.columns == Columns::Reference {
            if fresh || fresh_for_models || stats.uploaded_instances || self.columns_for != seen {
                self.columns.write(device, queue, &pack::columns(&list.instances, solid, &view.proj));
                let of = pack::model_columns(&list.instances, of_models, meshes, &view.proj);
                self.model_columns.write(device, queue, &of);
                self.columns_for = seen;
                stats.uploaded_columns = true;
            }
        } else if fresh || fresh_for_models {
            self.columns_for = None;
        }
        queue.write_buffer(&self.globals, 0, &pack::globals(list, &view, &self.options));
        let shapes = pack::shapes(list, &view, solid);
        self.shapes.write(device, queue, &shapes.bytes);
        // The look (ADR 0037): the hour's light, the lamps and the sun's map,
        // worked out by the reference's own functions.
        let origin = match self.options.origin {
            Origin::Camera => [list.camera.center[0], list.camera.center[1], 0.0],
            Origin::World => [0.0; 3],
        };
        let looked = pack::look(list, &view, origin, &meshes.baked);
        if let Some(pack) = &looked {
            self.look
                .get_or_insert_with(|| look::Gpu::new(device, queue, &self.skin_bones.buffer, self.skin_bones_gen))
                .write(device, queue, pack, &self.skin_bones.buffer, self.skin_bones_gen);
            self.target.as_mut().expect("made above").look(
                device,
                pack.ao,
                pack.bloom,
                pack.reflect,
                pack.reflect_half,
            );
        }

        // Streamed district chunks: drop out-of-range buffers, upload only unseen ids.
        if list.chunks.is_empty() {
            self.chunks.clear();
        } else {
            let active: BTreeSet<ChunkId> = list.chunks.iter().map(|c| c.0.id).collect();
            self.chunks.retain(|id, _| active.contains(id));
            for chunk in &list.chunks {
                let id = chunk.0.id;
                if self.chunks.contains_key(&id) || chunk.0.faces.is_empty() {
                    continue;
                }
                let packed = pack::chunk(&chunk.0);
                if packed.vertices.is_empty() {
                    continue;
                }
                let b = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("district chunk"),
                    size: packed.vertices.len() as u64,
                    usage: wgpu::BufferUsages::VERTEX,
                    mapped_at_creation: true,
                });
                b.get_mapped_range_mut(..).expect("a new buffer is mapped").copy_from_slice(&packed.vertices);
                b.unmap();
                self.chunks.insert(id, GpuChunk { buffer: b, levels: packed.levels, sides: packed.sides });
            }
        }

        // The frame as runs of draws. A new run starts where a see-through
        // color needs the picture so far and that picture has changed there
        // since the last copy.
        let exact = self.options.blend == Blend::Exact;
        let frame = Rect { x0: 0, y0: 0, x1: list.view.width as i32, y1: list.view.height as i32 };
        let mut runs: Vec<Vec<Cmd>> = vec![Vec::new()];
        let cmd = |pipe, vertices, instances: std::ops::Range<u32>| Cmd { pipe, vertices, instances };
        let first = &mut runs[0];
        if !solid.flats.is_empty() {
            first.push(cmd(Pipe::Level, 0..6, solid.flats.clone()));
        }
        if !solid.boxes.is_empty() {
            first.push(cmd(Pipe::Level, 0..12, solid.boxes.clone()));
            first.push(cmd(Pipe::Side, 0..24, solid.boxes.clone()));
        }
        // Each model's instances in one draw of its level faces and one of the rest.
        for (model, instances) in &of_models.runs {
            let mesh = &meshes.meshes[*model as usize];
            for (pipe, vertices) in [(Pipe::ModelLevel, &mesh.levels), (Pipe::ModelSide, &mesh.sides)] {
                if !vertices.is_empty() {
                    first.push(cmd(pipe, vertices.clone(), instances.clone()));
                }
            }
        }
        // Skinned models: drawn through `vs_model_skinned` with per-instance bones.
        for (model, instances) in &of_models.skinned_runs {
            let mesh = &meshes.meshes[*model as usize];
            if !mesh.sides.is_empty() {
                first.push(cmd(Pipe::ModelSkinned, mesh.sides.clone(), instances.clone()));
            }
        }
        if !shapes.cards.is_empty() {
            first.push(cmd(Pipe::Card, 0..6, shapes.cards.clone()));
        }
        // Pixels drawn since the last copy: everything, after the clear.
        let mut touched = vec![frame];
        // Chunks are drawn at the end of pass zero. Even without a look,
        // glass and the 2D overlay must follow them, or an opaque building
        // can overwrite a HUD that has already been drawn.
        if looked.is_some() || !list.chunks.is_empty() {
            runs.push(Vec::new());
            touched.clear();
        }
        let mut see_through = |runs: &mut Vec<Vec<Cmd>>, bounds: &Rect, glass: bool| {
            if exact && glass && touched.iter().any(|t| !t.intersect(bounds).is_empty()) {
                runs.push(Vec::new());
                touched.clear();
            }
            if touched.len() < 64 {
                touched.push(*bounds);
            } else {
                touched = vec![frame];
            }
        };
        for (what, bounds) in &shapes.glass {
            see_through(&mut runs, bounds, true);
            let run = runs.last_mut().expect("never empty");
            match what {
                Glass::Flat(at) => run.push(cmd(Pipe::LevelGlass, 0..6, *at..*at + 1)),
                Glass::Box(at) => {
                    run.push(cmd(Pipe::LevelGlass, 0..12, *at..*at + 1));
                    run.push(cmd(Pipe::SideGlass, 0..24, *at..*at + 1));
                }
                Glass::Card(r) => run.push(cmd(Pipe::CardGlass, 0..6, r.clone())),
            }
        }
        for (at, bounds, glass) in &shapes.overlay {
            see_through(&mut runs, bounds, *glass);
            let run = runs.last_mut().expect("never empty");
            let pipe = if *glass { Pipe::OverlayGlass } else { Pipe::Overlay };
            // Neighbors in the list that draw the same way share a draw.
            match run.last_mut() {
                Some(last) if last.pipe == pipe && last.instances.end == *at => last.instances.end += 1,
                _ => run.push(cmd(pipe, 0..6, *at..*at + 1)),
            }
        }

        let target = self.target.as_ref().expect("made above");
        let bg = list.view.background;
        let mut encoder = device.create_command_encoder(&Default::default());
        let look_gpu = self.look.as_ref().filter(|_| looked.is_some());
        // The sun's map: opaque boxes (except distant city buildings) and models.
        if let Some(gpu) = look_gpu.filter(|g| g.shadow) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sun"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gpu.sun,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &gpu.bind0, &[]);
            for run in &solid.shadow_boxes {
                pass.set_pipeline(&gpu.sun_mesh);
                pass.set_vertex_buffer(1, self.instances.buffer.slice(..));
                pass.set_vertex_buffer(0, self.sides.slice(..));
                pass.draw(0..24, run.clone());
                pass.set_vertex_buffer(0, self.levels.slice(..));
                pass.draw(0..12, run.clone());
                stats.draws += 2;
            }
            if !of_models.runs.is_empty() {
                pass.set_pipeline(&gpu.sun_model);
                pass.set_vertex_buffer(0, self.model_vertices.buffer.slice(..));
                pass.set_vertex_buffer(1, self.model_instances.buffer.slice(..));
                for (model, instances) in &of_models.runs {
                    let mesh = &meshes.meshes[*model as usize];
                    for vertices in [&mesh.levels, &mesh.sides] {
                        if !vertices.is_empty() {
                            pass.draw(vertices.clone(), instances.clone());
                            stats.draws += 1;
                        }
                    }
                }
            }
            if !of_models.skinned_runs.is_empty() {
                pass.set_pipeline(&gpu.sun_model_skinned);
                pass.set_vertex_buffer(0, self.model_vertices.buffer.slice(..));
                pass.set_vertex_buffer(1, self.model_instances.buffer.slice(..));
                for (model, instances) in &of_models.skinned_runs {
                    let mesh = &meshes.meshes[*model as usize];
                    if !mesh.sides.is_empty() {
                        pass.draw(mesh.sides.clone(), instances.clone());
                        stats.draws += 1;
                    }
                }
            }
            if !list.chunks.is_empty() {
                pass.set_pipeline(&gpu.sun_model);
                pass.set_vertex_buffer(1, self.chunk_origin.slice(..));
                for chunk in &list.chunks {
                    if !rwgpuengine_render::look::chunk_casts_shadow(list, &chunk.0) {
                        continue;
                    }
                    let Some(gc) = self.chunks.get(&chunk.0.id) else { continue };
                    pass.set_vertex_buffer(0, gc.buffer.slice(..));
                    for vertices in [&gc.levels, &gc.sides] {
                        if !vertices.is_empty() {
                            pass.draw(vertices.clone(), 0..1);
                            stats.draws += 1;
                        }
                    }
                }
            }
            stats.passes += 1;
        }
        let copy_to_prev = |encoder: &mut wgpu::CommandEncoder| {
            encoder.copy_texture_to_texture(
                target.color.as_image_copy(),
                target.prev.as_image_copy(),
                wgpu::Extent3d { width: target.width, height: target.height, depth_or_array_layers: 1 },
            );
        };
        for (k, run) in runs.iter().enumerate() {
            if k > 0 && run.is_empty() {
                continue;
            }
            if k > 0 {
                copy_to_prev(&mut encoder);
            }
            // The look's first pass: each pixel's face beside its color.
            let g = if k == 0 { look_gpu.and(target.look.as_ref()) } else { None };
            let clear = wgpu::Color { r: bg.r as f64 / 255.0, g: bg.g as f64 / 255.0, b: bg.b as f64 / 255.0, a: 1.0 };
            let attach = |view, load| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })
            };
            let mut colors =
                vec![attach(&target.color_view, if k == 0 { wgpu::LoadOp::Clear(clear) } else { wgpu::LoadOp::Load })];
            if let Some(t) = g {
                colors.push(attach(&t.planes, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)));
                colors.push(attach(&t.materials, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)));
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &colors,
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: if k == 0 { wgpu::LoadOp::Clear(0.0) } else { wgpu::LoadOp::Load },
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.globals_bind, &[]);
            let mut bound = None;
            for c in run {
                let pipe = if g.is_some() { c.pipe.for_look() } else { c.pipe };
                if bound != Some(pipe) {
                    pass.set_pipeline(self.pipe(pipe, iso));
                    match c.pipe {
                        Pipe::Side | Pipe::SideGlass => {
                            pass.set_vertex_buffer(0, self.sides.slice(..));
                            pass.set_vertex_buffer(1, self.instances.buffer.slice(..));
                            pass.set_vertex_buffer(2, self.columns.buffer.slice(..));
                        }
                        Pipe::Level | Pipe::LevelGlass => {
                            pass.set_vertex_buffer(0, self.levels.slice(..));
                            pass.set_vertex_buffer(1, self.instances.buffer.slice(..));
                            pass.set_vertex_buffer(2, self.columns.buffer.slice(..));
                        }
                        Pipe::ModelSide | Pipe::ModelLevel | Pipe::ModelSkinned => {
                            pass.set_vertex_buffer(0, self.model_vertices.buffer.slice(..));
                            pass.set_vertex_buffer(1, self.model_instances.buffer.slice(..));
                        }
                        _ => pass.set_vertex_buffer(0, self.shapes.buffer.slice(..)),
                    }
                    if exact && c.pipe.glass() {
                        pass.set_bind_group(1, &target.prev_bind, &[]);
                    }
                    bound = Some(pipe);
                }
                pass.draw(c.vertices.clone(), c.instances.clone());
                stats.draws += 1;
            }
            // Streamed district chunks (pass k == 0 only, frustum-culled like the reference).
            if k == 0 && !list.chunks.is_empty() {
                let visible: Vec<&GpuChunk> = list
                    .chunks
                    .iter()
                    .filter(|c| {
                        let [lo, hi] = c.0.bounds;
                        view.proj.visible_aabb(lo.map(f64::from), hi.map(f64::from))
                    })
                    .filter_map(|c| self.chunks.get(&c.0.id))
                    .collect();
                if !visible.is_empty() {
                    pass.set_vertex_buffer(1, self.chunk_origin.slice(..));
                    for (base_pipe, is_level) in [(Pipe::ModelLevel, true), (Pipe::ModelSide, false)] {
                        let pipe = if g.is_some() { base_pipe.for_look() } else { base_pipe };
                        pass.set_pipeline(self.pipe(pipe, iso));
                        for gc in &visible {
                            let vertices = if is_level { &gc.levels } else { &gc.sides };
                            if !vertices.is_empty() {
                                pass.set_vertex_buffer(0, gc.buffer.slice(..));
                                pass.draw(vertices.clone(), 0..1);
                                stats.draws += 1;
                            }
                        }
                    }
                }
            }
            stats.passes += 1;
            drop(pass);
            // The look's pass (with optional half-size AO, SSR reflections and
            // 5-level bloom): every pixel lit from what the first pass left.
            if let (Some(t), Some(gpu)) = (g, look_gpu) {
                copy_to_prev(&mut encoder);
                let prev = target.prev.create_view(&Default::default());
                let full_pass = |encoder: &mut wgpu::CommandEncoder,
                                 stats: &mut Stats,
                                 label: &str,
                                 pipe: &wgpu::RenderPipeline,
                                 dst: &wgpu::TextureView,
                                 g1: &wgpu::BindGroup,
                                 g2: Option<&wgpu::BindGroup>| {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some(label),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: dst,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    pass.set_pipeline(pipe);
                    pass.set_bind_group(0, &gpu.bind0, &[]);
                    pass.set_bind_group(1, g1, &[]);
                    if let Some(b2) = g2 {
                        pass.set_bind_group(2, b2, &[]);
                    }
                    pass.draw(0..3, 0..1);
                    stats.draws += 1;
                    stats.passes += 1;
                };
                let post = |encoder: &mut wgpu::CommandEncoder,
                            stats: &mut Stats,
                            label: &str,
                            pipe: &wgpu::RenderPipeline,
                            dst: &wgpu::TextureView,
                            a: &wgpu::TextureView,
                            b: &wgpu::TextureView| {
                    let bind = gpu.bind_post(device, a, b, &t.materials, &prev);
                    full_pass(encoder, stats, label, pipe, dst, &gpu.empty_bind, Some(&bind));
                };
                if let Some((along_view, _)) = &t.along {
                    post(&mut encoder, &mut stats, "look_along", &gpu.along, along_view, &t.planes, &gpu.ao_one);
                    if gpu.ao
                        && let Some(ao) = &t.ao
                    {
                        post(&mut encoder, &mut stats, "look_ao", &gpu.ao_pass, &ao.raw, &t.planes, along_view);
                        post(&mut encoder, &mut stats, "look_ao_blur", &gpu.ao_blur, &ao.blur, &ao.raw, along_view);
                    }
                }
                let ao_view = t.ao.as_ref().filter(|_| gpu.ao).map(|a| &a.blur);
                let bind1 = gpu.bind1(device, &prev, &t.planes, &t.materials, ao_view);
                if let Some((hdr_a, _)) = &t.hdr_a {
                    full_pass(&mut encoder, &mut stats, "look_hdr", &gpu.pass_hdr, hdr_a, &bind1, None);
                    let run_bloom = |encoder: &mut wgpu::CommandEncoder,
                                     stats: &mut Stats,
                                     src: &wgpu::TextureView,
                                     bl: &BloomPyramid| {
                        post(encoder, stats, "look_down_0", &gpu.down_first, &bl.down[0], src, &gpu.ao_one);
                        for k in 1..5 {
                            post(encoder, stats, "look_down", &gpu.down, &bl.down[k], &bl.down[k - 1], &gpu.ao_one);
                        }
                        for k in (0..4).rev() {
                            let lower = if k == 3 { &bl.down[4] } else { &bl.up[k + 1] };
                            post(encoder, stats, "look_up", &gpu.up, &bl.up[k], &bl.down[k], lower);
                        }
                        post(encoder, stats, "look_final", &gpu.final_pass, &target.color_view, src, &bl.up[0]);
                    };
                    if gpu.reflect
                        && let Some((along_view, _)) = &t.along
                    {
                        let ssr_bind = gpu.bind_post(device, hdr_a, along_view, &t.materials, &prev);
                        if gpu.reflect_half
                            && let Some((ssr_half, _)) = &t.ssr_half
                        {
                            full_pass(
                                &mut encoder,
                                &mut stats,
                                "look_ssr_half",
                                &gpu.ssr_half,
                                ssr_half,
                                &bind1,
                                Some(&ssr_bind),
                            );
                            if gpu.bloom
                                && let (Some((hdr_b, _)), Some(bl)) = (&t.hdr_b, &t.bloom)
                            {
                                post(
                                    &mut encoder,
                                    &mut stats,
                                    "look_ssr_compose",
                                    &gpu.ssr_compose,
                                    hdr_b,
                                    hdr_a,
                                    ssr_half,
                                );
                                run_bloom(&mut encoder, &mut stats, hdr_b, bl);
                            } else {
                                post(
                                    &mut encoder,
                                    &mut stats,
                                    "look_ssr_compose_final",
                                    &gpu.ssr_compose_final,
                                    &target.color_view,
                                    hdr_a,
                                    ssr_half,
                                );
                            }
                        } else if gpu.bloom
                            && let (Some((hdr_b, _)), Some(bl)) = (&t.hdr_b, &t.bloom)
                        {
                            full_pass(&mut encoder, &mut stats, "look_ssr", &gpu.ssr, hdr_b, &bind1, Some(&ssr_bind));
                            run_bloom(&mut encoder, &mut stats, hdr_b, bl);
                        } else {
                            full_pass(
                                &mut encoder,
                                &mut stats,
                                "look_ssr_final",
                                &gpu.ssr_final,
                                &target.color_view,
                                &bind1,
                                Some(&ssr_bind),
                            );
                        }
                    } else if let Some(bl) = &t.bloom {
                        run_bloom(&mut encoder, &mut stats, hdr_a, bl);
                    }
                } else {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("look"),
                        color_attachments: &[attach(&target.color_view, wgpu::LoadOp::Load)],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    pass.set_pipeline(&gpu.pass);
                    pass.set_bind_group(0, &gpu.bind0, &[]);
                    pass.set_bind_group(1, &bind1, &[]);
                    pass.draw(0..3, 0..1);
                    stats.draws += 1;
                    stats.passes += 1;
                }
            }
        }
        self.stats = stats;
        queue.submit([encoder.finish()])
    }

    /// Show the frame on `target` (a window's surface or a canvas), scaled
    /// to `area` (x, y, width, height in the target's pixels; all of it if
    /// `None`) with the rest black. `smooth` blends neighboring pixels when
    /// scaling; without it each frame pixel stays a sharp block.
    ///
    /// The frame's bytes are what the screen should show. Prefer a target
    /// format that does not encode sRGB (`Bgra8Unorm`, `Rgba8Unorm`): at the
    /// frame's own size the target then gets the reference's bytes. For an
    /// sRGB format the encoding is taken out first, to within a level.
    pub fn present(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        area: Option<[u32; 4]>,
        smooth: bool,
    ) -> Option<wgpu::SubmissionIndex> {
        let frame = self.target.as_ref()?;
        if !self.blit.pipelines.iter().any(|(f, _)| *f == format) {
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("blit"),
                layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: None,
                    bind_group_layouts: &[Some(&self.blit.layout)],
                    immediate_size: 0,
                })),
                vertex: wgpu::VertexState {
                    module: &self.blit.module,
                    entry_point: Some("vs_blit"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.blit.module,
                    entry_point: Some(if format.is_srgb() { "fs_blit_srgb" } else { "fs_blit" }),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            self.blit.pipelines.push((format, pipeline));
        }
        let pipeline = &self.blit.pipelines.iter().find(|(f, _)| *f == format).expect("just made").1;
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.blit.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&frame.color_view) },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(if smooth { &self.blit.smooth } else { &self.blit.sharp }),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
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
            if let Some([x, y, w, h]) = area {
                pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
            }
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        Some(queue.submit([encoder.finish()]))
    }

    /// Start copying the frame off the GPU. Give the device time (natively:
    /// `device.poll(wgpu::PollType::Wait { .. })`; in a browser: return to
    /// the event loop), then [`FrameCopy::take`] has the bytes.
    pub fn copy_frame(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<FrameCopy> {
        let target = self.target.as_ref()?;
        // Rows in a copy start at multiples of 256 bytes.
        let row = (target.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = buffer(
            device,
            row as u64 * target.height as u64,
            wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        );
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.color.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(target.height),
                },
            },
            wgpu::Extent3d { width: target.width, height: target.height, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        let state = Arc::new(AtomicU8::new(WAITING));
        let done = state.clone();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            done.store(if r.is_ok() { READY } else { FAILED }, Ordering::Release);
        });
        Some(FrameCopy { buffer, state, row: row as usize, width: target.width, height: target.height })
    }
}

const WAITING: u8 = 0;
const READY: u8 = 1;
const FAILED: u8 = 2;

/// A frame on its way off the GPU ([`Renderer::copy_frame`]).
pub struct FrameCopy {
    buffer: wgpu::Buffer,
    state: Arc<AtomicU8>,
    row: usize,
    pub width: u32,
    pub height: u32,
}

impl FrameCopy {
    /// The frame as RGBA8 bytes, row-major, top row first: the layout of the
    /// reference's `Frame::rgba`. `None` until the GPU has delivered it;
    /// `Some(Err)` if it could not.
    pub fn take(&self) -> Option<Result<Vec<u8>, String>> {
        match self.state.load(Ordering::Acquire) {
            WAITING => None,
            READY => Some((|| {
                let mapped = self.buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
                let line = self.width as usize * 4;
                let mut out = Vec::with_capacity(line * self.height as usize);
                for row in mapped.chunks(self.row).take(self.height as usize) {
                    out.extend_from_slice(&row[..line]);
                }
                Ok(out)
            })()),
            _ => Some(Err("the GPU could not map the frame for reading".into())),
        }
    }
}
