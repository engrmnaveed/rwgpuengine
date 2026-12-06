//! Study spike (not engine code): the district drawn with wgpu 30.0.2, with the look this study
//! proposes: textures, a sun with shadows, a sky, lamps at night, fog, and 4x anti-aliasing as an
//! option. One code path for a native device and for WebGPU in a browser.
use ow_shared::mesh::Mesh;
use ow_shared::refcpu::{SHADOW_FAR, SPLIT, Textures};
use ow_shared::scene::{CASCADE_REACH, Camera, Env, SHADOW, SHADOW_SIZE, Scene, cascades};

#[cfg(target_arch = "wasm32")]
pub mod web;

pub const SHADER: &str = include_str!("shader.wgsl");
/// Variants for finding out what an adapter gets wrong: materials and owners sent as floats in
/// place of whole numbers; depth the usual way round (0 near) in place of reversed.
pub const FLOAT_IDS: u32 = 1;
pub const FORWARD_DEPTH: u32 = 2;
/// The depth buffer kept at the end of the pass in place of thrown away.
pub const KEEP_DEPTH: u32 = 4;

fn shader_source(variant: u32) -> String {
    let mut s = SHADER.to_string();
    let mut swap = |from: &str, to: &str| {
        assert!(s.contains(from), "the shader no longer has `{from}`");
        s = s.replace(from, to);
    };
    if variant & FLOAT_IDS != 0 {
        swap("  @location(3) mat: u32,\n  @location(4) owner: u32,", "  @location(3) mat: f32,\n  @location(4) owner: f32,");
        swap("  @location(8) inst_owner: u32,", "  @location(8) inst_owner: f32,");
        swap("  o.mat = i.mat;", "  o.mat = u32(i.mat + 0.5);");
        swap("  o.owner = select(i.inst_owner, i.owner, i.inst_owner == 0xffffffffu) + 1u;", "  o.owner = u32(select(i.inst_owner, i.owner, i.inst_owner < 0.0) + 1.5);");
        // Level 4's skinning reads the owner's bits; the variant runs at level 0 only, with no skin.
        swap("fn owner_bits(i: VIn) -> u32 { return i.owner; }", "fn owner_bits(i: VIn) -> u32 { return u32(i.owner + 0.5); }");
    }
    // Without level 4's skinned people, the vertex stage is the one levels 0 to 3 had, to the
    // instruction. Through `skinned` (which also normalizes the normal), level 0's GPU frame
    // changed (other picture hashes in the probe's table, 6 owners apart where there were 3), and
    // every frame without skin cost about 0.05 ms more.
    if !ow_shared::level::get().has(ow_shared::level::SKIN) {
        swap("  let p = vec4<f32>(skinned(i, i.p, 1.0), 1.0);", "  let p = vec4<f32>(i.p, 1.0);");
        swap(
            "  let nm = normalize(skinned(i, i.n, 0.0));\n  o.n = vec3<f32>(dot(i.r0.xyz, nm), dot(i.r1.xyz, nm), dot(i.r2.xyz, nm));",
            "  o.n = vec3<f32>(dot(i.r0.xyz, i.n), dot(i.r1.xyz, i.n), dot(i.r2.xyz, i.n));",
        );
    }
    if variant & FORWARD_DEPTH != 0 {
        swap("  o.clip = g.view_proj * vec4<f32>(wp, 1.0);", "  o.clip = g.view_proj * vec4<f32>(wp, 1.0);\n  o.clip.z = o.clip.w - o.clip.z;");
        swap("f32(i32(vi >> 1u) * 4 - 1), 0.0, 1.0);", "f32(i32(vi >> 1u) * 4 - 1), 1.0, 1.0);");
    }
    s
}
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const IDS: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

struct Draw {
    indices: std::ops::Range<u32>,
    base_vertex: i32,
    instances: std::ops::Range<u32>,
    /// The box a chunk fills; `None` for copies of a model (never culled here).
    bounds: Option<([f32; 3], [f32; 3])>,
    /// Level 4's detail by distance: the chunk's band (0: always drawn).
    band: u8,
}

impl Draw {
    /// Whether this draw is drawn from `eye`: the question `Chunk::shown` asks.
    fn shown(&self, eye: [f32; 3]) -> bool {
        match self.bounds {
            Some((lo, hi)) if self.band != 0 => self.band == ow_shared::scene::band_for(eye, lo, hi),
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub draws: u32,
    pub triangles: u64,
    pub shadow_draws: u32,
    pub shadow_triangles: u64,
    /// Level 2: the prepass's draws and triangles, and the passes over the whole frame.
    pub pre_draws: u32,
    pub pre_triangles: u64,
    pub full_passes: u32,
}

pub struct Gpu {
    pub w: u32,
    pub h: u32,
    pub samples: u32,
    globals: wgpu::Buffer,
    bind0: wgpu::BindGroup,
    bind1: wgpu::BindGroup,
    bind1_shadow: wgpu::BindGroup,
    shadow_views: Vec<wgpu::TextureView>,
    shadow_pipes: Vec<wgpu::RenderPipeline>,
    main_pipe: wgpu::RenderPipeline,
    sky_pipe: wgpu::RenderPipeline,
    pub color: wgpu::Texture,
    pub ids: Option<wgpu::Texture>,
    color_view: wgpu::TextureView,
    ids_view: Option<wgpu::TextureView>,
    msaa_view: Option<wgpu::TextureView>,
    depth_view: wgpu::TextureView,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    inst: wgpu::Buffer,
    draws: Vec<Draw>,
    variant: u32,
    /// The lamp grid's corner, its cell and its cells along x and y.
    grid: ([f32; 2], f32, [u32; 2]),
    /// Level 2's passes and targets (piece E9); `None` below level 2.
    l2: Option<Level2>,
    tex_size: u32,
    ao_scale: u32,
    /// Level 4: the first skinned copy's instance (u32::MAX for none) and its bones a copy.
    skin: (u32, u32),
    /// Level 4's leaf cards are cut out (the shadow passes then bind the materials).
    leaves: bool,
    /// Level 4's part `memory`: normals in 8 bits.
    bytes8: bool,
    /// Bytes held on the GPU: meshes, textures, shadow maps, the frame's own targets.
    pub mesh_bytes: u64,
    pub texture_bytes: u64,
    pub shadow_bytes: u64,
    pub target_bytes: u64,
}

/// Level 2 (piece E9): a prepass of depth and normals for the shadow in corners, that shadow and
/// its blur, the frame's light in a 16-bit float target, five halvings and four doublings for the
/// glow, and a last pass for the curve to the display.
struct Level2 {
    pre_pipe: wgpu::RenderPipeline,
    pre_normal: wgpu::TextureView,
    pre_depth: wgpu::TextureView,
    ao_pipe: wgpu::RenderPipeline,
    blur_pipe: wgpu::RenderPipeline,
    ao_raw: wgpu::TextureView,
    ao: wgpu::TextureView,
    ao_bind: wgpu::BindGroup,
    blur_bind: wgpu::BindGroup,
    main_pipe: wgpu::RenderPipeline,
    sky_pipe: wgpu::RenderPipeline,
    hdr: wgpu::TextureView,
    hdr_msaa: Option<wgpu::TextureView>,
    down_first: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    fin: wgpu::RenderPipeline,
    /// The halvings, then the sums on the way up (4 of them, the largest last).
    downs: Vec<wgpu::TextureView>,
    ups: Vec<wgpu::TextureView>,
    down_binds: Vec<wgpu::BindGroup>,
    up_binds: Vec<wgpu::BindGroup>,
    final_bind: wgpu::BindGroup,
    /// Level 4's reflection pass: from the frame's light to a second target the glow then reads.
    ssr: Option<(wgpu::RenderPipeline, wgpu::BindGroup, wgpu::TextureView)>,
}

pub const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const NORMALS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const AO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
/// Level 4's part `memory`: the same targets in 8 bits.
const NORMALS8: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const AO8: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

fn sampled_target(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat, samples: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: if samples == 1 { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING } else { wgpu::TextureUsages::RENDER_ATTACHMENT },
        view_formats: &[],
    })
}

fn bytes_per_pixel(f: wgpu::TextureFormat) -> u64 {
    match f {
        wgpu::TextureFormat::Rgba16Float => 8,
        wgpu::TextureFormat::R8Unorm => 1,
        _ => 4,
    }
}

/// A texture array of RGBA layers with their smaller copies.
fn layer_array(device: &wgpu::Device, queue: &wgpu::Queue, size: u32, layers: &[Vec<Vec<u8>>]) -> wgpu::Texture {
    let levels = layers[0].len() as u32;
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: layers.len() as u32 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (layer, mips) in layers.iter().enumerate() {
        for (level, data) in mips.iter().enumerate() {
            let side = (size >> level).max(1);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: level as u32, origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 }, aspect: wgpu::TextureAspect::All },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
                wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            );
        }
    }
    tex
}

fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

fn buffer(device: &wgpu::Device, queue: &wgpu::Queue, usage: wgpu::BufferUsages, data: &[u8]) -> wgpu::Buffer {
    let size = (data.len().max(16) as u64).div_ceil(4) * 4;
    let b = device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    // Whole words only; a buffer is zero where nothing was written.
    queue.write_buffer(&b, 0, &data[..data.len() / 4 * 4]);
    b
}

/// Rows of a matrix, written by columns as WGSL stores them.
fn columns(rows: &[[f32; 4]; 4]) -> [f32; 16] {
    let mut c = [0.0; 16];
    for (i, row) in rows.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            c[j * 4 + i] = *v;
        }
    }
    c
}

fn target(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat, samples: u32, copy: bool) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: if copy { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC } else { wgpu::TextureUsages::RENDER_ATTACHMENT },
        view_formats: &[],
    })
}

/// The instance buffer: first "the still world" (no move; each vertex keeps its own owner), then
/// every copy, model by model: three rows of its move and its owner, 52 bytes.
fn instance_bytes(scene: &Scene, variant: u32) -> Vec<u8> {
    let id = |v: u32| if variant & FLOAT_IDS != 0 { (if v == u32::MAX { -1.0 } else { v as f32 }).to_le_bytes() } else { v.to_le_bytes() };
    let mut inst: Vec<u8> = Vec::with_capacity(52 * (scene.insts.len() + 1));
    inst.extend(f32s(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]));
    inst.extend(id(u32::MAX));
    for k in 0..scene.models.len() {
        for i in scene.insts.iter().filter(|i| i.model as usize == k) {
            for r in 0..3 {
                for v in [i.xf.m[r][0], i.xf.m[r][1], i.xf.m[r][2], i.xf.t[r]] {
                    inst.extend(v.to_le_bytes());
                }
            }
            inst.extend(id(i.owner));
        }
    }
    inst
}

impl Gpu {
    /// Sends every copy's place again, as a frame does when things have moved. The scene must
    /// have the copies it had when the renderer was made. Returns the bytes sent.
    pub fn move_instances(&self, queue: &wgpu::Queue, scene: &Scene) -> usize {
        let bytes = instance_bytes(scene, self.variant);
        queue.write_buffer(&self.inst, 0, &bytes);
        bytes.len()
    }

    /// `samples` is 1 (a color and an owner for every pixel) or 4 (anti-aliased color only).
    /// `aniso` is how far the texture filter may stretch along a slanted surface (1: not at all).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene, textures: &Textures, w: u32, h: u32, samples: u32, aniso: u16) -> Gpu {
        Gpu::with_variant(device, queue, scene, textures, w, h, samples, aniso, 0)
    }

    /// [`Gpu::new`] with any of [`FLOAT_IDS`], [`FORWARD_DEPTH`] and [`KEEP_DEPTH`].
    #[allow(clippy::too_many_arguments)]
    pub fn with_variant(device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene, textures: &Textures, w: u32, h: u32, samples: u32, aniso: u16, variant: u32) -> Gpu {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(shader_source(variant).into()) });
        let float_ids = variant & FLOAT_IDS != 0;
        let forward = variant & FORWARD_DEPTH != 0;

        // Meshes: every chunk and every model in one vertex buffer and one index buffer.
        let (mut verts, mut idx, mut draws) = (Vec::new(), Vec::new(), Vec::new());
        let mut vcount = 0u32;
        let mut add = |m: &Mesh, verts: &mut Vec<u8>, idx: &mut Vec<u8>| {
            let (first, base) = ((idx.len() / 4) as u32, vcount as i32);
            for v in &m.v {
                verts.extend(f32s(&v.p));
                verts.extend(f32s(&v.n));
                verts.extend(f32s(&v.uv));
                if float_ids {
                    verts.extend((v.mat as f32).to_le_bytes());
                    verts.extend((v.owner as f32).to_le_bytes());
                } else {
                    verts.extend(v.mat.to_le_bytes());
                    verts.extend(v.owner.to_le_bytes());
                }
            }
            idx.extend(m.i.iter().flat_map(|i| i.to_le_bytes()));
            vcount += m.v.len() as u32;
            (first..first + m.i.len() as u32, base)
        };
        let inst = instance_bytes(scene, variant);
        for c in &scene.chunks {
            let (indices, base_vertex) = add(&c.mesh, &mut verts, &mut idx);
            // The band is chosen from the chunk's own box, as `Chunk::shown` does.
            let bounds = if c.band == 0 { c.mesh.bounds() } else { (c.lo, c.hi) };
            draws.push(Draw { indices, base_vertex, instances: 0..1, bounds: Some(bounds), band: c.band });
        }
        let mut n_inst = 1u32;
        for (k, m) in scene.models.iter().enumerate() {
            let (indices, base_vertex) = add(m, &mut verts, &mut idx);
            let first = n_inst;
            n_inst += scene.insts.iter().filter(|i| i.model as usize == k).count() as u32;
            if n_inst > first {
                draws.push(Draw { indices, base_vertex, instances: first..n_inst, bounds: None, band: 0 });
            }
        }
        let mesh_bytes = (verts.len() + idx.len() + inst.len()) as u64;
        let vb = buffer(device, queue, wgpu::BufferUsages::VERTEX, &verts);
        let ib = buffer(device, queue, wgpu::BufferUsages::INDEX, &idx);
        let inst = buffer(device, queue, wgpu::BufferUsages::VERTEX, &inst);

        let mats: Vec<f32> = scene
            .materials
            .iter()
            .flat_map(|m| [m.color[0] as f32 / 255.0, m.color[1] as f32 / 255.0, m.color[2] as f32 / 255.0, m.rough, m.texture as f32, m.glow, 0.0, 0.0])
            .collect();
        let lamps: Vec<f32> = scene.lamps.iter().flat_map(|l| [l.pos[0], l.pos[1], l.pos[2], l.radius, l.color[0], l.color[1], l.color[2], 0.0]).collect();
        let cells: Vec<u8> = scene.grid.cells.iter().flat_map(|c| [c[0].to_le_bytes(), c[1].to_le_bytes()]).flatten().collect();
        let index: Vec<u8> = scene.grid.index.iter().flat_map(|i| i.to_le_bytes()).collect();
        let storage = wgpu::BufferUsages::STORAGE;
        let (mats, lamps, cells, index) = (buffer(device, queue, storage, &f32s(&mats)), buffer(device, queue, storage, &f32s(&lamps)), buffer(device, queue, storage, &cells), buffer(device, queue, storage, &index));

        // Textures: one array, a layer each, with their smaller copies.
        let size = textures.size as u32;
        let tex = layer_array(device, queue, size, &textures.layers);
        let tex_view = tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        // Level 2: the relief beside the colors, and the shadow in corners the main pass reads.
        let level2 = ow_shared::level::get().look() && !textures.relief.is_empty();
        // Level 4's part `memory`: with every layer made by rule the relief is flat everywhere,
        // so none is held; the corner shadow and the normals are kept in 8 bits.
        let bytes8 = ow_shared::level::get().has(ow_shared::level::MEMORY);
        let relief_held = level2 && !(bytes8 && ow_shared::level::get().rule_textures);
        let (normals_format, ao_format) = if bytes8 { (NORMALS8, AO8) } else { (NORMALS, AO_FORMAT) };
        let dummy_layers = vec![vec![vec![128u8, 128, 0, 0]]];
        let relief = layer_array(device, queue, if relief_held { size } else { 1 }, if relief_held { &textures.relief } else { &dummy_layers });
        let relief_view = relief.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let ao_scale = if ow_shared::level::get().ao_half { 2 } else { 1 };
        let (aw, ah) = (w.div_ceil(ao_scale), h.div_ceil(ao_scale));
        let ao_tex = if level2 { sampled_target(device, aw, ah, ao_format, 1) } else { sampled_target(device, 1, 1, AO_FORMAT, 1) };
        let ao_view = ao_tex.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: aniso,
            ..Default::default()
        });
        let shadow = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 2 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_all = shadow.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let shadow_views = (0..2)
            .map(|l| shadow.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: l, array_layer_count: Some(1), ..Default::default() }))
            .collect();

        let globals = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 448, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        // Level 4: the skinned copies' bones, in the order of their copies in the instance buffer;
        // they must follow each other there (the people are the last models).
        let (mut bone_rows, mut skin_first, mut per_copy, mut slot) = (Vec::<f32>::new(), u32::MAX, 0u32, 1u32);
        for k in 0..scene.models.len() {
            for (n, inst) in scene.insts.iter().enumerate().filter(|(_, i)| i.model as usize == k) {
                if let Some(Some(pose)) = scene.poses.get(n) {
                    if skin_first == u32::MAX {
                        skin_first = slot;
                    }
                    assert_eq!(skin_first + (bone_rows.len() / 12) as u32 / pose.len().max(1) as u32, slot, "skinned copies must follow each other");
                    per_copy = pose.len() as u32;
                    for b in pose {
                        for r in 0..3 {
                            bone_rows.extend([b.m[r][0], b.m[r][1], b.m[r][2], b.t[r]]);
                        }
                    }
                }
                let _ = inst;
                slot += 1;
            }
        }
        let bones = buffer(device, queue, wgpu::BufferUsages::STORAGE, &f32s(if bone_rows.is_empty() { &[0.0; 12] } else { &bone_rows }));
        let entry = |binding: u32, visibility: wgpu::ShaderStages, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let buf = |ty: wgpu::BufferBindingType| wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
        let (vf, f) = (wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT, wgpu::ShaderStages::FRAGMENT);
        let ro = wgpu::BufferBindingType::Storage { read_only: true };
        let layout0 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[entry(0, vf, buf(wgpu::BufferBindingType::Uniform)), entry(1, wgpu::ShaderStages::VERTEX, buf(ro))],
        });
        let layout1 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(0, f, buf(ro)),
                entry(1, f, buf(ro)),
                entry(2, f, buf(ro)),
                entry(3, f, buf(ro)),
                entry(4, f, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }),
                entry(5, f, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(6, f, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }),
                entry(7, f, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }),
                entry(8, f, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
            ],
        });
        let bind0 = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout0,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: bones.as_entire_binding() }],
        });
        let bind1 = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout1,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: mats.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: lamps.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: cells.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: index.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&tex_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&shadow_all) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&relief_view) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&ao_view) },
            ],
        });
        // The shadow passes of level 4's leaves read the materials and textures but must not see
        // the shadow maps they write: the same group with a dummy in the maps' place.
        let dummy_depth = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 2 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let dummy_depth_view = dummy_depth.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let bind1_shadow = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout1,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: mats.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: lamps.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: cells.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: index.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&tex_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&dummy_depth_view) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&relief_view) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&ao_view) },
            ],
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout0)], immediate_size: 0 });
        let main_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout0), Some(&layout1)], immediate_size: 0 });

        let id_format = if float_ids { wgpu::VertexFormat::Float32 } else { wgpu::VertexFormat::Uint32 };
        let vattrs = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
            wgpu::VertexAttribute { format: id_format, offset: 32, shader_location: 3 },
            wgpu::VertexAttribute { format: id_format, offset: 36, shader_location: 4 },
        ];
        let iattrs = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 5 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 6 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 7 },
            wgpu::VertexAttribute { format: id_format, offset: 48, shader_location: 8 },
        ];
        let buffers = [
            Some(wgpu::VertexBufferLayout { array_stride: 40, step_mode: wgpu::VertexStepMode::Vertex, attributes: &vattrs }),
            Some(wgpu::VertexBufferLayout { array_stride: 52, step_mode: wgpu::VertexStepMode::Instance, attributes: &iattrs }),
        ];
        let depth_state = |compare: wgpu::CompareFunction, write: bool| {
            Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(write), depth_compare: Some(compare), stencil: Default::default(), bias: Default::default() })
        };
        // Level 4's leaves: the shadow maps cut the cards out too, which takes a fragment stage
        // and the materials and textures (group 1); below level 4 the maps are drawn as before.
        let leaves = ow_shared::level::get().has(ow_shared::level::LEAVES);
        let shadow_cut_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout0), Some(&layout1)], immediate_size: 0 });
        let shadow_pipes = [("vs_shadow0", "vs_shadow0c", "fs_shadow0c"), ("vs_shadow1", "vs_shadow1c", "fs_shadow1c")]
            .iter()
            .map(|(plain, cut_vs, cut_fs)| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: None,
                    layout: Some(if leaves { &shadow_cut_layout } else { &shadow_layout }),
                    vertex: wgpu::VertexState { module: &shader, entry_point: Some(if leaves { cut_vs } else { plain }), compilation_options: Default::default(), buffers: &buffers },
                    primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                    depth_stencil: depth_state(wgpu::CompareFunction::Less, true),
                    multisample: Default::default(),
                    fragment: leaves.then(|| wgpu::FragmentState { module: &shader, entry_point: Some(cut_fs), compilation_options: Default::default(), targets: &[] }),
                    multiview_mask: None,
                    cache: None,
                })
            })
            .collect();
        let both = [Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL }), Some(wgpu::ColorTargetState { format: IDS, blend: None, write_mask: wgpu::ColorWrites::ALL })];
        let targets: &[Option<wgpu::ColorTargetState>] = if samples == 1 { &both } else { &both[..1] };
        let multisample = wgpu::MultisampleState { count: samples, ..Default::default() };
        let pipe = |vs: &str, fs: &str, cull: Option<wgpu::Face>, depth: Option<wgpu::DepthStencilState>, vbuf: &[Option<wgpu::VertexBufferLayout>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&main_layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers: vbuf },
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil: depth,
                multisample,
                fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(fs), compilation_options: Default::default(), targets }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (nearer, at_the_back) = if forward { (wgpu::CompareFunction::Less, wgpu::CompareFunction::LessEqual) } else { (wgpu::CompareFunction::Greater, wgpu::CompareFunction::GreaterEqual) };
        let main_pipe = pipe("vs", if samples == 1 { "fs" } else { "fs_color" }, Some(wgpu::Face::Back), depth_state(nearer, true), &buffers);
        let sky_pipe = pipe("vs_sky", if samples == 1 { "fs_sky" } else { "fs_sky_color" }, None, depth_state(at_the_back, false), &[]);

        let color = target(device, w, h, COLOR, 1, true);
        let ids = (samples == 1).then(|| target(device, w, h, IDS, 1, true));
        let msaa = (samples > 1 && !level2).then(|| target(device, w, h, COLOR, samples, false));
        let depth = target(device, w, h, DEPTH, samples, false);
        let px = (w * h) as u64;
        let mut l2_bytes = 0u64;
        let l2 = level2.then(|| {
            // Formats and pipelines of level 2.
            let hdr_both = [Some(wgpu::ColorTargetState { format: HDR, blend: None, write_mask: wgpu::ColorWrites::ALL }), Some(wgpu::ColorTargetState { format: IDS, blend: None, write_mask: wgpu::ColorWrites::ALL })];
            let hdr_targets: &[Option<wgpu::ColorTargetState>] = if samples == 1 { &hdr_both } else { &hdr_both[..1] };
            let pipe_t = |vs: &str, fs: &str, cull: Option<wgpu::Face>, depth: Option<wgpu::DepthStencilState>, vbuf: &[Option<wgpu::VertexBufferLayout>], targets: &[Option<wgpu::ColorTargetState>], ms: wgpu::MultisampleState, layout: &wgpu::PipelineLayout| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: None,
                    layout: Some(layout),
                    vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers: vbuf },
                    primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                    depth_stencil: depth,
                    multisample: ms,
                    fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(fs), compilation_options: Default::default(), targets }),
                    multiview_mask: None,
                    cache: None,
                })
            };
            let tex_entry = |binding: u32, sample_type: wgpu::TextureSampleType| entry(binding, f, wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false });
            let unf = wgpu::TextureSampleType::Float { filterable: false };
            let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[tex_entry(0, unf), tex_entry(1, unf), tex_entry(2, wgpu::TextureSampleType::Depth)] });
            let post_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout0), None, Some(&post_layout)], immediate_size: 0 });
            let one = wgpu::MultisampleState::default();
            let ms = wgpu::MultisampleState { count: samples, ..Default::default() };
            let target_of = |format: wgpu::TextureFormat| [Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })];
            let pre_fs = match (bytes8, leaves) {
                (false, false) => "fs_pre",
                (false, true) => "fs_pre_cut",
                (true, false) => "fs_pre8",
                (true, true) => "fs_pre8_cut",
            };
            let pre_pipe = pipe_t("vs", pre_fs, Some(wgpu::Face::Back), depth_state(nearer, true), &buffers, &target_of(normals_format), one, &main_layout);
            let main_fs = match (samples == 1, leaves) {
                (true, false) => "fs_hdr",
                (false, false) => "fs_hdr_color",
                (true, true) => "fs_hdr_cut",
                (false, true) => "fs_hdr_color_cut",
            };
            let main2 = pipe_t("vs", main_fs, Some(wgpu::Face::Back), depth_state(nearer, true), &buffers, hdr_targets, ms, &main_layout);
            let sky2 = pipe_t("vs_sky", if samples == 1 { "fs_sky_hdr" } else { "fs_sky_hdr_color" }, None, depth_state(at_the_back, false), &[], hdr_targets, ms, &main_layout);
            let full = |fs: &str, format: wgpu::TextureFormat| pipe_t("vs_full", fs, None, None, &[], &target_of(format), one, &post_pl);
            let (ao_pipe, blur_pipe) = (full("fs_ao", ao_format), full("fs_ao_blur", ao_format));
            let (down_first, down, up, fin) = (full("fs_down_first", HDR), full("fs_down", HDR), full("fs_up", HDR), full("fs_final", COLOR));
            // Targets, and the bytes they hold.
            let counted = std::cell::Cell::new(0u64);
            let made = |w: u32, h: u32, format: wgpu::TextureFormat, n: u32| {
                counted.set(counted.get() + w as u64 * h as u64 * bytes_per_pixel(format) * n as u64);
                sampled_target(device, w, h, format, n).create_view(&Default::default())
            };
            let pre_normal = made(w, h, normals_format, 1);
            let pre_depth = made(w, h, DEPTH, 1);
            let ao_raw = made(aw, ah, ao_format, 1);
            let hdr = made(w, h, HDR, 1);
            let hdr_msaa = (samples > 1).then(|| made(w, h, HDR, samples));
            let mut sizes = Vec::new();
            let (mut lw, mut lh) = (w, h);
            for _ in 0..ow_shared::look2::BLOOM_LEVELS {
                (lw, lh) = ((lw / 2).max(1), (lh / 2).max(1));
                sizes.push((lw, lh));
            }
            // Level 4: the reflection pass and its target; the glow and the curve read that target.
            let reflect = ow_shared::level::get().has(ow_shared::level::REFLECT);
            let hdr2 = reflect.then(|| made(w, h, HDR, 1));
            let downs: Vec<wgpu::TextureView> = sizes.iter().map(|&(a, b)| made(a, b, HDR, 1)).collect();
            let ups: Vec<wgpu::TextureView> = sizes[..sizes.len() - 1].iter().rev().map(|&(a, b)| made(a, b, HDR, 1)).collect();
            let dummy = sampled_target(device, 1, 1, AO_FORMAT, 1).create_view(&Default::default());
            let post = |a: &wgpu::TextureView, b: &wgpu::TextureView, d: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &post_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(a) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(b) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(d) },
                    ],
                })
            };
            let ao_bind = post(&pre_normal, &dummy, &pre_depth);
            let blur_bind = post(&ao_raw, &dummy, &pre_depth);
            let lit = hdr2.as_ref().unwrap_or(&hdr);
            let mut down_binds = vec![post(lit, &dummy, &pre_depth)];
            for k in 1..downs.len() {
                down_binds.push(post(&downs[k - 1], &dummy, &pre_depth));
            }
            // ups[0] is one level above the smallest halving: downs[n-2] + up(downs[n-1]).
            let n = downs.len();
            let mut up_binds = Vec::new();
            for k in 0..ups.len() {
                let fine = &downs[n - 2 - k];
                let coarse = if k == 0 { &downs[n - 1] } else { &ups[k - 1] };
                up_binds.push(post(fine, coarse, &pre_depth));
            }
            let final_bind = post(lit, ups.last().unwrap_or(&downs[0]), &pre_depth);
            let ssr = hdr2.as_ref().map(|out| {
                let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout0), Some(&layout1), Some(&post_layout)], immediate_size: 0 });
                let pipe = pipe_t("vs_full", "fs_ssr", None, None, &[], &target_of(HDR), one, &pl);
                (pipe, post(&hdr, &pre_normal, &pre_depth), out.clone())
            });
            l2_bytes = counted.get();
            Level2 { pre_pipe, pre_normal, pre_depth, ao_pipe, blur_pipe, ao_raw, ao: ao_view.clone(), ao_bind, blur_bind, main_pipe: main2, sky_pipe: sky2, hdr, hdr_msaa, down_first, down, up, fin, downs, ups, down_binds, up_binds, final_bind, ssr }
        });
        if level2 {
            l2_bytes += aw as u64 * ah as u64 * bytes_per_pixel(ao_format);
        }
        Gpu {
            w,
            h,
            samples,
            globals,
            bind0,
            bind1,
            bind1_shadow,
            shadow_views,
            shadow_pipes,
            main_pipe,
            sky_pipe,
            color_view: color.create_view(&Default::default()),
            ids_view: ids.as_ref().map(|t| t.create_view(&Default::default())),
            msaa_view: msaa.as_ref().map(|t| t.create_view(&Default::default())),
            depth_view: depth.create_view(&Default::default()),
            color,
            ids,
            vb,
            ib,
            inst,
            draws,
            variant,
            grid: (scene.grid.origin, scene.grid.cell.max(1.0), [scene.grid.nx.max(1), scene.grid.ny.max(1)]),
            l2,
            tex_size: size,
            ao_scale,
            skin: (skin_first, per_copy),
            leaves,
            bytes8,
            mesh_bytes,
            texture_bytes: textures.bytes() as u64 + if relief_held { textures.relief_bytes() as u64 } else { 0 },
            shadow_bytes: 2 * (SHADOW_SIZE as u64) * (SHADOW_SIZE as u64) * 4,
            // The color, then the owners and the depth (1 sample), or the depth and the color of
            // every sample (4 samples; at level 2 the color of every sample is in `l2_bytes`).
            target_bytes: px * 4 + if samples == 1 { px * 8 } else if level2 { px * 4 * samples as u64 } else { px * 4 * samples as u64 * 2 } + l2_bytes,
        }
    }

    /// Encodes one frame and submits it. Returns what was drawn.
    pub fn frame(&self, device: &wgpu::Device, queue: &wgpu::Queue, cam: &Camera, env: &Env) -> (wgpu::SubmissionIndex, Counts) {
        let cas = cascades(cam, env, SPLIT, SHADOW_FAR);
        let mut g: Vec<f32> = Vec::with_capacity(100);
        g.extend(columns(&cam.view_proj()));
        g.extend(columns(&cas[0].matrix()));
        g.extend(columns(&cas[1].matrix()));
        let v4 = |a: [f32; 3], w: f32| [a[0], a[1], a[2], w];
        for v in [
            v4(cam.eye, cam.tan_y),
            v4(cam.fwd, cam.aspect()),
            v4(cam.right, cam.w as f32),
            v4(cam.up, cam.h as f32),
            v4(env.sun_dir, env.night),
            v4(env.sun, env.fog),
            v4(env.sky, 0.0),
            v4(env.ground, 0.0),
            v4(env.horizon, 0.0),
            v4(env.zenith, 0.0),
            [cas[0].radius, cas[1].radius, cas[0].until, cas[1].until],
        ] {
            g.extend(v);
        }
        let mut bytes = f32s(&g);
        bytes.extend(f32s(&[self.grid.0[0], self.grid.0[1], self.grid.1, CASCADE_REACH]));
        for v in [self.grid.2[0], self.grid.2[1], SHADOW_SIZE, env.flags] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend(f32s(&[env.exposure, env.clouds, env.bloom, cam.near, env.lamp_gain, env.window_glow, self.tex_size as f32, self.ao_scale as f32]));
        for v in [self.skin.0, self.skin.1, env.wet.to_bits(), self.bytes8 as u32] {
            bytes.extend(v.to_le_bytes());
        }
        assert_eq!(bytes.len(), 448, "the globals' size");
        self.submit(device, queue, cam, env, bytes, &cas)
    }

    fn submit(&self, device: &wgpu::Device, queue: &wgpu::Queue, cam: &Camera, env: &Env, bytes: Vec<u8>, cas: &[ow_shared::scene::Cascade; 2]) -> (wgpu::SubmissionIndex, Counts) {
        queue.write_buffer(&self.globals, 0, &bytes);
        let mut counts = Counts::default();
        let mut enc = device.create_command_encoder(&Default::default());
        if env.flags & SHADOW != 0 {
            for (k, c) in cas.iter().enumerate() {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.shadow_views[k],
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.shadow_pipes[k]);
                pass.set_bind_group(0, &self.bind0, &[]);
                if self.leaves {
                    pass.set_bind_group(1, &self.bind1_shadow, &[]);
                }
                pass.set_vertex_buffer(0, self.vb.slice(..));
                pass.set_vertex_buffer(1, self.inst.slice(..));
                pass.set_index_buffer(self.ib.slice(..), wgpu::IndexFormat::Uint32);
                for d in &self.draws {
                    if !d.shown(cam.eye) {
                        continue;
                    }
                    // A chunk whose box lies wholly beside this map's square casts nothing into it.
                    if let Some((lo, hi)) = d.bounds {
                        let (mut min, mut max) = ([f32::MAX; 2], [f32::MIN; 2]);
                        for k in 0..8 {
                            let p = c.place([if k & 1 == 0 { lo[0] } else { hi[0] }, if k & 2 == 0 { lo[1] } else { hi[1] }, if k & 4 == 0 { lo[2] } else { hi[2] }]);
                            for a in 0..2 {
                                min[a] = min[a].min(p[a]);
                                max[a] = max[a].max(p[a]);
                            }
                        }
                        if min[0] > 1.0 || max[0] < -1.0 || min[1] > 1.0 || max[1] < -1.0 {
                            continue;
                        }
                    }
                    pass.draw_indexed(d.indices.clone(), d.base_vertex, d.instances.clone());
                    counts.shadow_draws += 1;
                    counts.shadow_triangles += (d.indices.len() / 3) as u64 * d.instances.len() as u64;
                }
            }
        }
        if let Some(l2) = &self.l2 {
            self.passes2(l2, &mut enc, cam, env, &mut counts);
            return (queue.submit([enc.finish()]), counts);
        }
        {
            let sky = wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
            let color_view = self.msaa_view.as_ref().unwrap_or(&self.color_view);
            let mut attachments = vec![Some(wgpu::RenderPassColorAttachment {
                view: color_view,
                depth_slice: None,
                resolve_target: self.msaa_view.as_ref().map(|_| &self.color_view),
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(sky), store: if self.samples == 1 { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard } },
            })];
            if let Some(ids) = &self.ids_view {
                attachments.push(Some(wgpu::RenderPassColorAttachment {
                    view: ids,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                }));
            }
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &attachments,
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(if self.variant & FORWARD_DEPTH != 0 { 1.0 } else { 0.0 }),
                        store: if self.variant & KEEP_DEPTH != 0 { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard },
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.main_pipe);
            pass.set_bind_group(0, &self.bind0, &[]);
            pass.set_bind_group(1, &self.bind1, &[]);
            pass.set_vertex_buffer(0, self.vb.slice(..));
            pass.set_vertex_buffer(1, self.inst.slice(..));
            pass.set_index_buffer(self.ib.slice(..), wgpu::IndexFormat::Uint32);
            // The view's four sides and its near plane, each as a direction that points inward.
            let tx = cam.tan_y * cam.aspect();
            let side = |a: [f32; 3], s: f32, t: f32| [cam.fwd[0] * t + a[0] * s, cam.fwd[1] * t + a[1] * s, cam.fwd[2] * t + a[2] * s];
            let planes = [side(cam.right, 1.0, tx), side(cam.right, -1.0, tx), side(cam.up, 1.0, cam.tan_y), side(cam.up, -1.0, cam.tan_y), cam.fwd];
            for d in &self.draws {
                if !d.shown(cam.eye) {
                    continue;
                }
                if let Some((lo, hi)) = d.bounds {
                    let outside = planes.iter().any(|n| {
                        // The corner of the box that lies farthest along the plane's direction.
                        let far = [0, 1, 2].map(|a| if n[a] >= 0.0 { hi[a] } else { lo[a] });
                        (far[0] - cam.eye[0]) * n[0] + (far[1] - cam.eye[1]) * n[1] + (far[2] - cam.eye[2]) * n[2] < 0.0
                    });
                    if outside {
                        continue;
                    }
                }
                pass.draw_indexed(d.indices.clone(), d.base_vertex, d.instances.clone());
                counts.draws += 1;
                counts.triangles += (d.indices.len() / 3) as u64 * d.instances.len() as u64;
            }
            pass.set_pipeline(&self.sky_pipe);
            pass.draw(0..3, 0..1);
            counts.draws += 1;
        }
        (queue.submit([enc.finish()]), counts)
    }

    /// The draws a camera sees: copies always, chunks whose box is not wholly outside the view.
    fn visible(&self, cam: &Camera) -> Vec<&Draw> {
        let tx = cam.tan_y * cam.aspect();
        let side = |a: [f32; 3], s: f32, t: f32| [cam.fwd[0] * t + a[0] * s, cam.fwd[1] * t + a[1] * s, cam.fwd[2] * t + a[2] * s];
        let planes = [side(cam.right, 1.0, tx), side(cam.right, -1.0, tx), side(cam.up, 1.0, cam.tan_y), side(cam.up, -1.0, cam.tan_y), cam.fwd];
        self.draws
            .iter()
            .filter(|d| d.shown(cam.eye))
            .filter(|d| {
                let Some((lo, hi)) = d.bounds else { return true };
                !planes.iter().any(|n| {
                    let far = [0, 1, 2].map(|a| if n[a] >= 0.0 { hi[a] } else { lo[a] });
                    (far[0] - cam.eye[0]) * n[0] + (far[1] - cam.eye[1]) * n[1] + (far[2] - cam.eye[2]) * n[2] < 0.0
                })
            })
            .collect()
    }

    /// Level 2's passes after the shadow maps: the prepass and the shadow in corners, the frame's
    /// light, the glow, the curve.
    fn passes2(&self, l2: &Level2, enc: &mut wgpu::CommandEncoder, cam: &Camera, env: &Env, counts: &mut Counts) {
        use ow_shared::scene::{AO, BLOOM};
        let draws = self.visible(cam);
        let clear_depth = if self.variant & FORWARD_DEPTH != 0 { 1.0 } else { 0.0 };
        let geometry = |pass: &mut wgpu::RenderPass, pipe: &wgpu::RenderPipeline, tris: &mut u64, n: &mut u32| {
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &self.bind0, &[]);
            pass.set_bind_group(1, &self.bind1, &[]);
            pass.set_vertex_buffer(0, self.vb.slice(..));
            pass.set_vertex_buffer(1, self.inst.slice(..));
            pass.set_index_buffer(self.ib.slice(..), wgpu::IndexFormat::Uint32);
            for d in &draws {
                pass.draw_indexed(d.indices.clone(), d.base_vertex, d.instances.clone());
                *n += 1;
                *tris += (d.indices.len() / 3) as u64 * d.instances.len() as u64;
            }
        };
        let full = |enc: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, pipe: &wgpu::RenderPipeline, bind: &wgpu::BindGroup, counts: &mut Counts| {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &self.bind0, &[]);
            pass.set_bind_group(2, bind, &[]);
            pass.draw(0..3, 0..1);
            counts.full_passes += 1;
        };
        if env.flags & AO != 0 {
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &l2.pre_normal,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &l2.pre_depth,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(clear_depth), store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                let (mut tris, mut n) = (0, 0);
                geometry(&mut pass, &l2.pre_pipe, &mut tris, &mut n);
                counts.pre_draws += n;
                counts.pre_triangles += tris;
            }
            full(enc, &l2.ao_raw, &l2.ao_pipe, &l2.ao_bind, counts);
            full(enc, &l2.ao, &l2.blur_pipe, &l2.blur_bind, counts);
        }
        {
            let color = l2.hdr_msaa.as_ref().unwrap_or(&l2.hdr);
            let mut attachments = vec![Some(wgpu::RenderPassColorAttachment {
                view: color,
                depth_slice: None,
                resolve_target: l2.hdr_msaa.as_ref().map(|_| &l2.hdr),
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: if self.samples == 1 { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard } },
            })];
            if let Some(ids) = &self.ids_view {
                attachments.push(Some(wgpu::RenderPassColorAttachment {
                    view: ids,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                }));
            }
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &attachments,
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(clear_depth), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let (mut tris, mut n) = (0, 0);
            geometry(&mut pass, &l2.main_pipe, &mut tris, &mut n);
            counts.draws += n;
            counts.triangles += tris;
            pass.set_pipeline(&l2.sky_pipe);
            pass.draw(0..3, 0..1);
            counts.draws += 1;
        }
        if let Some((pipe, bind, out)) = &l2.ssr {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: out,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &self.bind0, &[]);
            pass.set_bind_group(1, &self.bind1, &[]);
            pass.set_bind_group(2, bind, &[]);
            pass.draw(0..3, 0..1);
            counts.full_passes += 1;
        }
        if env.flags & BLOOM != 0 && env.bloom > 0.0 {
            for (k, view) in l2.downs.iter().enumerate() {
                full(enc, view, if k == 0 { &l2.down_first } else { &l2.down }, &l2.down_binds[k], counts);
            }
            for (k, view) in l2.ups.iter().enumerate() {
                full(enc, view, &l2.up, &l2.up_binds[k], counts);
            }
        }
        full(enc, &self.color_view, &l2.fin, &l2.final_bind, counts);
    }

    /// Starts a copy of the color (and, with one sample, the owners) into buffers to map.
    pub fn copy_out(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> (wgpu::Buffer, Option<wgpu::Buffer>) {
        let size = (self.w * self.h * 4) as u64;
        let make = || device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = device.create_command_encoder(&Default::default());
        let extent = wgpu::Extent3d { width: self.w, height: self.h, depth_or_array_layers: 1 };
        let mut copy = |t: &wgpu::Texture| {
            let b = make();
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyBufferInfo { buffer: &b, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.w * 4), rows_per_image: Some(self.h) } },
                extent,
            );
            b
        };
        let color = copy(&self.color);
        let ids = self.ids.as_ref().map(&mut copy);
        queue.submit([enc.finish()]);
        (color, ids)
    }
}
