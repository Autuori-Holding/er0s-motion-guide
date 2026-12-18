//! wgpu offscreen backend. Vulkan / Metal / DX12 from one code path.
//!
//! Performance design:
//! - one non-instanced draw per pass (3 vertices per triangle, data in storage buffers);
//! - grow-only storage buffers split in chunks, so scenes are no longer capped by one binding
//!   (limit = GPU memory, see MAX_TRIANGLES in render.rs);
//! - a ring of RING staging buffers: frame N renders while frame N-1 is read back and piped to
//!   ffmpeg, and the caller prepares frame N+1 on another thread;
//! - readback is RGBA straight to ffmpeg (no CPU channel conversion);
//! - optional sun shadow map (`--shadows map`): depth pass from the sun + 3x3 PCF in the surface shader.
use crate::render::Cam;
use crate::scene::Face;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError};

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const RING: usize = 3;

/// 7 x vec4<f32> + vec4<u32> = 128 bytes, std140-compatible.
pub fn pack_uniform(c: &Cam, shadow_pass: bool) -> Vec<u8> {
    let f = |v: crate::math::V, w: f64| [v.x as f32, v.y as f32, v.z as f32, w as f32];
    let rows: [[f32; 4]; 7] = [
        f(c.eye, c.dist),
        f(c.forward, c.near_z),
        f(c.right, c.focal),
        f(c.up, c.far_fog),
        f(c.sun, if c.shadows { 1.0 } else { 0.0 }),
        f(c.horizon, c.width as f64),
        f(c.sky, c.height as f64),
    ];
    let settings: [u32; 4] = [c.layer, shadow_pass as u32, 0, 0];
    let mut out = Vec::with_capacity(128);
    for r in rows.iter().flatten() {
        out.extend_from_slice(&r.to_ne_bytes());
    }
    for s in settings {
        out.extend_from_slice(&s.to_ne_bytes());
    }
    out
}

/// Camera data for the volumetric post raymarch: 7 x vec4<f32> = 112 bytes.
pub fn pack_cam_post(c: &Cam) -> Vec<u8> {
    let f = |v: crate::math::V, w: f64| [v.x as f32, v.y as f32, v.z as f32, w as f32];
    let rows: [[f32; 4]; 7] = [
        f(c.eye, c.near_z),
        f(c.forward, c.far_fog),
        f(c.right, c.focal),
        f(c.up, c.layer as f64),
        f(c.sun, 0.0),
        f(c.horizon, 0.0),
        f(c.sky, 0.0),
    ];
    let mut out = Vec::with_capacity(112);
    for r in rows.iter().flatten() {
        out.extend_from_slice(&r.to_ne_bytes());
    }
    out
}

/// View a slice of plain numbers as bytes (only used with f32 / u32).
fn as_bytes<T: Copy>(s: &[T]) -> &[u8] {
    // SAFETY: T is a plain Copy numeric type here, u8 has alignment 1, length is exact.
    unsafe { std::slice::from_raw_parts(s.as_ptr() as *const u8, std::mem::size_of_val(s)) }
}

/// `auto` = Vulkan + Metal + DX12; or force one backend.
pub fn parse_backend(s: &str) -> Result<wgpu::Backends, String> {
    match s {
        "auto" => Ok(wgpu::Backends::PRIMARY),
        "vulkan" | "vk" => Ok(wgpu::Backends::VULKAN),
        "metal" => Ok(wgpu::Backends::METAL),
        "dx12" => Ok(wgpu::Backends::DX12),
        "gl" | "gles" => Ok(wgpu::Backends::GL),
        b => Err(format!(
            "Unknown backend '{b}' (auto, vulkan, metal, dx12, gl)"
        )),
    }
}

fn make_instance(backends: wgpu::Backends) -> wgpu::Instance {
    let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
    d.backends = backends;
    wgpu::Instance::new(d)
}

/// Adapter label and kind for one backend, without building the renderer.
pub struct AdapterProbe {
    pub label: String,
    pub kind: crate::render::GpuKind,
}

pub fn probe_adapter(backends: wgpu::Backends) -> Result<AdapterProbe, String> {
    let instance = make_instance(backends);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| format!("{e:?}"))?;
    let info = adapter.get_info();
    let kind = match info.device_type {
        wgpu::DeviceType::DiscreteGpu => crate::render::GpuKind::Discrete,
        wgpu::DeviceType::IntegratedGpu => crate::render::GpuKind::Integrated,
        wgpu::DeviceType::VirtualGpu => crate::render::GpuKind::Virtual,
        wgpu::DeviceType::Cpu => crate::render::GpuKind::Software,
        _ => crate::render::GpuKind::Unknown,
    };
    Ok(AdapterProbe {
        label: format!("{} ({:?})", info.name, info.backend),
        kind,
    })
}

/// Adapter name for one backend, without building the renderer.
pub fn probe(backends: wgpu::Backends) -> Result<String, String> {
    Ok(probe_adapter(backends)?.label)
}

struct Chunk {
    tris: wgpu::Buffer,
    meta: wgpu::Buffer,
    tri_cap: usize,
    meta_cap: usize,
    main_bg: wgpu::BindGroup,
    shadow_bg: wgpu::BindGroup,
    sm_depth_bg: Option<wgpu::BindGroup>,
    sm_main_bg: Option<wgpu::BindGroup>,
}

/// Sun shadow map resources (only built with `--shadows map`).
struct ShadowMap {
    depth_pipe: wgpu::RenderPipeline,
    surface_pipe: wgpu::RenderPipeline,
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    light_buf: wgpu::Buffer,
    res: u32,
}

/// Orthographic sun view that encloses every caster. Returns (column-major matrix, half extent in metres).
fn light_matrix(sun: crate::math::V, faces: &[Face]) -> Option<([f32; 16], f64)> {
    use crate::math::*;
    let (mut lo, mut hi) = (
        v(f64::MAX, f64::MAX, f64::MAX),
        v(f64::MIN, f64::MIN, f64::MIN),
    );
    let mut any = false;
    for f in faces {
        if matches!(f.group, 0 | 10 | 11 | 13) {
            continue;
        }
        for p in [f.a, f.b, f.c] {
            lo = v(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = v(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
            any = true;
        }
    }
    if !any {
        return None;
    }
    let c = (lo + hi) * 0.5;
    let rad = ((hi - lo).len() * 0.5 * 1.05).max(0.5);
    let f = (-sun).unit();
    let up = if f.y.abs() > 0.99 { X } else { Y };
    let r = f.cross(up).unit();
    let u = r.cross(f);
    let rows = [
        [r.x / rad, r.y / rad, r.z / rad, -c.dot(r) / rad],
        [u.x / rad, u.y / rad, u.z / rad, -c.dot(u) / rad],
        [
            f.x / (2.0 * rad),
            f.y / (2.0 * rad),
            f.z / (2.0 * rad),
            (-c.dot(f) + rad) / (2.0 * rad),
        ],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let mut m = [0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            m[col * 4 + row] = rows[row][col] as f32;
        }
    }
    Some((m, rad))
}

struct Pending {
    slot: usize,
    rx: Receiver<Result<(), wgpu::BufferAsyncError>>,
}

pub struct Gpu {
    pub adapter_name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    sky: wgpu::RenderPipeline,
    surface: wgpu::RenderPipeline,
    overlay: wgpu::RenderPipeline,
    ov: Chunk,
    ov_cap: usize,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    out: wgpu::Texture,
    out_view: wgpu::TextureView,
    post: wgpu::RenderPipeline,
    post_bg: wgpu::BindGroup,
    u_post: wgpu::Buffer,
    u_cam: wgpu::Buffer,
    staging: Vec<wgpu::Buffer>,
    u_main: wgpu::Buffer,
    u_shadow: wgpu::Buffer,
    sky_bg: wgpu::BindGroup,
    chunks: Vec<Chunk>,
    chunk_tris: usize,
    sm: Option<ShadowMap>,
    width: u32,
    height: u32,
    padded: usize,
    compact: Vec<u8>,
    pending: VecDeque<Pending>,
    next_slot: usize,
    tri_scratch: Vec<f32>,
    meta_scratch: Vec<u32>,
}

fn storage_buf(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn entry<'a>(binding: u32, resource: wgpu::BindingResource<'a>) -> wgpu::BindGroupEntry<'a> {
    wgpu::BindGroupEntry { binding, resource }
}

fn new_chunk(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    u_main: &wgpu::Buffer,
    u_shadow: &wgpu::Buffer,
    sm: Option<&ShadowMap>,
    tri_cap: usize,
    meta_cap: usize,
) -> Chunk {
    let tris = storage_buf(device, "tris", tri_cap);
    let meta = storage_buf(device, "meta", meta_cap);
    let layout = pipeline.get_bind_group_layout(0);
    let make = |u: &wgpu::Buffer| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: u.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: tris.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: meta.as_entire_binding(),
                },
            ],
        })
    };
    let (main_bg, shadow_bg) = (make(u_main), make(u_shadow));
    let (mut sm_depth_bg, mut sm_main_bg) = (None, None);
    if let Some(s) = sm {
        sm_depth_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &s.depth_pipe.get_bind_group_layout(0),
            entries: &[
                entry(1, tris.as_entire_binding()),
                entry(2, meta.as_entire_binding()),
                entry(5, s.light_buf.as_entire_binding()),
            ],
        }));
        sm_main_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &s.surface_pipe.get_bind_group_layout(0),
            entries: &[
                entry(0, u_main.as_entire_binding()),
                entry(1, tris.as_entire_binding()),
                entry(2, meta.as_entire_binding()),
                entry(3, wgpu::BindingResource::TextureView(&s.view)),
                entry(4, wgpu::BindingResource::Sampler(&s.sampler)),
                entry(5, s.light_buf.as_entire_binding()),
            ],
        }));
    }
    Chunk {
        tris,
        meta,
        tri_cap,
        meta_cap,
        main_bg,
        shadow_bg,
        sm_depth_bg,
        sm_main_bg,
    }
}

impl Gpu {
    pub fn new(
        backends: wgpu::Backends,
        shadow_map: bool,
        shadow_res: u32,
        width: usize,
        height: usize,
    ) -> Result<Gpu, String> {
        let instance = make_instance(backends);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("No GPU adapter: {e:?}"))?;
        let info = adapter.get_info();
        let adapter_name = format!("{} ({:?})", info.name, info.backend);

        let limits = adapter.limits();
        // One chunk = one storage binding. Bigger scenes simply use more chunks.
        let max_chunk =
            (limits.max_storage_buffer_binding_size as usize).min(limits.max_buffer_size as usize);
        let chunk_tris = (max_chunk / 64).clamp(1, 8_000_000);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            default_queue: wgpu::QueueDescriptor { label: None },
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("GPU device failed: {e:?}"))?;

        let shader = device.create_shader_module(wgpu::include_wgsl!("preview.wgsl"));

        let sky = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_screen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sky"),
                compilation_options: Default::default(),
                targets: &[Some(COLOR.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let surface = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("surface"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_draw"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_surface"),
                compilation_options: Default::default(),
                targets: &[Some(COLOR.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                // z_clip is constant (near), w is view depth => near/depth: bigger is closer.
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // Emissive overlay: same shading as surfaces, but always in front (sun core, black hole).
        let overlay = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("overlay"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_draw"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_surface"),
                compilation_options: Default::default(),
                targets: &[Some(COLOR.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let size = wgpu::Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        };
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("color"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        // The post pass samples the scene colour, so it needs its own target.
        let out = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("post"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
        let out_view = out.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());

        // Texture-to-buffer copies need rows aligned to 256 bytes; the padding is removed on readback.
        let padded = (width * 4).div_ceil(256) * 256;
        let staging: Vec<wgpu::Buffer> = (0..RING)
            .map(|i| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(&format!("staging{i}")),
                    size: (padded * height) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            })
            .collect();
        let ubuf = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 128,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let (u_main, u_shadow) = (ubuf("u_main"), ubuf("u_shadow"));

        let sm = if shadow_map {
            let src = format!(
                "{}\n{}",
                include_str!("preview.wgsl"),
                include_str!("shadowmap.wgsl")
            );
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("preview+shadowmap"),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            });
            let res = shadow_res.clamp(256, 8192);
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("shadow map"),
                size: wgpu::Extent3d {
                    width: res,
                    height: res,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("shadow sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare: Some(wgpu::CompareFunction::LessEqual),
                ..Default::default()
            });
            let light_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("light"),
                size: 80,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let depth_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("shadow depth"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_shadow"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: None,
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: 2,
                        slope_scale: 2.0,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            let surface_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("surface+shadow"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_draw_sm"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_surface_sm"),
                    compilation_options: Default::default(),
                    targets: &[Some(COLOR.into())],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            Some(ShadowMap {
                depth_pipe,
                surface_pipe,
                view,
                sampler,
                light_buf,
                res,
            })
        } else {
            None
        };

        // Internal post pass: threshold bloom plus depth fog, sampled from the scene target.
        let post_shader = device.create_shader_module(wgpu::include_wgsl!("post.wgsl"));
        let post = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("post"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &post_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &post_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(COLOR.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let post_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let u_post = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let u_cam = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post camera"),
            size: 112,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let post_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post"),
            layout: &post.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&color_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&post_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: u_post.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: u_cam.as_entire_binding(),
                },
            ],
        });

        let ov_cap = 65_536usize;
        let ov = new_chunk(
            &device,
            &overlay,
            &u_main,
            &u_shadow,
            None,
            ov_cap * 48,
            ov_cap * 16,
        );

        let sky_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &sky.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: u_main.as_entire_binding(),
            }],
        });

        Ok(Gpu {
            adapter_name,
            device,
            queue,
            sky,
            surface,
            overlay,
            ov,
            ov_cap,
            color_view,
            depth_view,
            out,
            out_view,
            post,
            post_bg,
            u_post,
            u_cam,
            staging,
            u_main,
            u_shadow,
            sky_bg,
            chunks: Vec::new(),
            chunk_tris,
            sm,
            width: width as u32,
            height: height as u32,
            padded,
            compact: Vec::new(),
            pending: VecDeque::new(),
            next_slot: 0,
            tri_scratch: Vec::new(),
            meta_scratch: Vec::new(),
        })
    }

    /// Make sure chunk `ci` exists and holds `tris` triangles (grow-only, power-of-two sizes).
    fn ensure_chunk(&mut self, ci: usize, tris: usize) {
        while self.chunks.len() <= ci {
            let c = new_chunk(
                &self.device,
                &self.surface,
                &self.u_main,
                &self.u_shadow,
                self.sm.as_ref(),
                1 << 20,
                1 << 18,
            );
            self.chunks.push(c);
        }
        let (need_t, need_m) = (tris * 48, tris * 16);
        let c = &self.chunks[ci];
        if need_t <= c.tri_cap && need_m <= c.meta_cap {
            return;
        }
        let t = need_t
            .max(c.tri_cap)
            .next_power_of_two()
            .min(self.chunk_tris * 48);
        let m = need_m
            .max(c.meta_cap)
            .next_power_of_two()
            .min(self.chunk_tris * 16);
        self.chunks[ci] = new_chunk(
            &self.device,
            &self.surface,
            &self.u_main,
            &self.u_shadow,
            self.sm.as_ref(),
            t,
            m,
        );
    }

    /// Queue one frame. If RING frames are already in flight, the oldest is read back first and
    /// handed to `sink` as tightly packed RGBA8 (width x height x 4).
    pub fn render(
        &mut self,
        cam: &Cam,
        faces: &[Face],
        sink: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        if cam.width != self.width as usize || cam.height != self.height as usize {
            return Err(format!(
                "Frame is {}x{} but the GPU target is {}x{}",
                cam.width, cam.height, self.width, self.height
            ));
        }
        if self.pending.len() == RING {
            self.complete_one(sink)?;
        }

        // Pack and upload each chunk of triangles; counts[i] is that chunk's vertex count.
        let mut counts: Vec<u32> = Vec::new();
        for (ci, part) in faces.chunks(self.chunk_tris).enumerate() {
            self.tri_scratch.clear();
            self.meta_scratch.clear();
            self.tri_scratch.reserve(part.len() * 12);
            self.meta_scratch.reserve(part.len() * 4);
            for f in part {
                for p in [f.a, f.b, f.c] {
                    self.tri_scratch
                        .extend_from_slice(&[p.x as f32, p.y as f32, p.z as f32, 0.0]);
                }
                self.meta_scratch.push(f.col);
                self.meta_scratch.push(f.group);
                self.meta_scratch.push(f.mat);
                self.meta_scratch.push(0);
            }
            self.ensure_chunk(ci, part.len());
            let c = &self.chunks[ci];
            self.queue
                .write_buffer(&c.tris, 0, as_bytes(&self.tri_scratch));
            self.queue
                .write_buffer(&c.meta, 0, as_bytes(&self.meta_scratch));
            counts.push((part.len() * 3) as u32);
        }
        // Emissive overlay faces go to their own buffer and draw last, ignoring depth.
        let ov_faces: Vec<&Face> = faces
            .iter()
            .filter(|f| f.group == crate::scene::OVERLAY)
            .collect();
        let ov_n = ov_faces.len().min(self.ov_cap);
        if ov_n > 0 {
            self.tri_scratch.clear();
            self.meta_scratch.clear();
            for f in ov_faces.iter().take(ov_n) {
                for p in [f.a, f.b, f.c] {
                    self.tri_scratch
                        .extend_from_slice(&[p.x as f32, p.y as f32, p.z as f32, 0.0]);
                }
                self.meta_scratch.push(f.col);
                self.meta_scratch.push(f.group);
                self.meta_scratch.push(f.mat);
                self.meta_scratch.push(0);
            }
            self.queue
                .write_buffer(&self.ov.tris, 0, as_bytes(&self.tri_scratch));
            self.queue
                .write_buffer(&self.ov.meta, 0, as_bytes(&self.meta_scratch));
        }
        self.queue
            .write_buffer(&self.u_main, 0, &pack_uniform(cam, false));
        self.queue
            .write_buffer(&self.u_shadow, 0, &pack_uniform(cam, true));
        self.queue.write_buffer(&self.u_cam, 0, &pack_cam_post(cam));

        let slot = self.next_slot;
        self.next_slot = (slot + 1) % RING;

        // Sun shadow map: only in the shaded pass, and only when something can cast a shadow.
        let mut use_sm = false;
        if let Some(sm) = &self.sm {
            if cam.layer == 0 && cam.shadows {
                if let Some((m, rad)) = light_matrix(cam.sun, faces) {
                    let texel = 2.0 * rad / sm.res as f64;
                    let mut bytes = Vec::with_capacity(80);
                    for x in m {
                        bytes.extend_from_slice(&x.to_ne_bytes());
                    }
                    for x in [(1.5 * texel) as f32, 0.0015f32, 1.0 / sm.res as f32, 0.0f32] {
                        bytes.extend_from_slice(&x.to_ne_bytes());
                    }
                    self.queue.write_buffer(&sm.light_buf, 0, &bytes);
                    use_sm = true;
                }
            }
        }

        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        if use_sm {
            if let Some(sm) = &self.sm {
                let mut sp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("shadow map"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &sm.view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None,
                    multiview_mask: None,
                });
                sp.set_pipeline(&sm.depth_pipe);
                for (c, &verts) in self.chunks.iter().zip(&counts) {
                    if let Some(bg) = &c.sm_depth_bg {
                        sp.set_bind_group(0, bg, &[]);
                        sp.draw(0..verts, 0..1);
                    }
                }
            }
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        // The post pass reads depth for volumetric scattering.
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.sky);
            pass.set_bind_group(0, &self.sky_bg, &[]);
            pass.draw(0..3, 0..1);
            if use_sm {
                if let Some(sm) = &self.sm {
                    pass.set_pipeline(&sm.surface_pipe);
                    for (c, &verts) in self.chunks.iter().zip(&counts) {
                        if let Some(bg) = &c.sm_main_bg {
                            pass.set_bind_group(0, bg, &[]);
                            pass.draw(0..verts, 0..1);
                        }
                    }
                }
            } else if !counts.is_empty() {
                pass.set_pipeline(&self.surface);
                if cam.layer == 0 && cam.shadows {
                    for (c, &verts) in self.chunks.iter().zip(&counts) {
                        pass.set_bind_group(0, &c.shadow_bg, &[]);
                        pass.draw(0..verts, 0..1);
                    }
                }
                for (c, &verts) in self.chunks.iter().zip(&counts) {
                    pass.set_bind_group(0, &c.main_bg, &[]);
                    pass.draw(0..verts, 0..1);
                }
            }
            if ov_n > 0 {
                pass.set_pipeline(&self.overlay);
                pass.set_bind_group(0, &self.ov.main_bg, &[]);
                pass.draw(0..(ov_n * 3) as u32, 0..1);
            }
        }
        // Fullscreen post pass: bloom on the scene colour, fog from the depth buffer.
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.out_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.post);
            pass.set_bind_group(0, &self.post_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.out,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.staging[slot],
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded as u32),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(enc.finish()));

        let (tx, rx) = std::sync::mpsc::channel();
        self.staging[slot]
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
        self.pending.push_back(Pending { slot, rx });
        Ok(())
    }

    /// Configure the internal post pass. Zero disables bloom, fog and DoF.
    #[allow(clippy::too_many_arguments)]
    pub fn set_post(
        &mut self,
        bloom: f64,
        threshold: f64,
        radius: f64,
        fog: f64,
        fog_color: [f64; 3],
        fog_power: f64,
        shafts: f64,
        film_grade: f64,
        dof_focus: f64,
        dof_strength: f64,
    ) {
        let mut data = Vec::with_capacity(64);
        for x in [threshold, bloom, radius, fog] {
            data.extend_from_slice(&(x as f32).to_ne_bytes());
        }
        // p1: shaft strength, sun screen position (x, y), filmic grade.
        for x in [shafts, 0.70, 0.16, film_grade] {
            data.extend_from_slice(&(x as f32).to_ne_bytes());
        }
        // p2: fog colour (r, g, b), falloff scale.
        for x in [fog_color[0], fog_color[1], fog_color[2], fog_power] {
            data.extend_from_slice(&(x as f32).to_ne_bytes());
        }
        // p3: DoF focus distance (m), strength, enabled flag.
        let dof_on = if dof_focus > 0.0 && dof_strength > 0.0 {
            1.0
        } else {
            0.0
        };
        for x in [dof_focus, dof_strength, dof_on, 0.0] {
            data.extend_from_slice(&(x as f32).to_ne_bytes());
        }
        self.queue.write_buffer(&self.u_post, 0, &data);
    }

    /// Read back every frame still in flight, in order.
    pub fn finish(
        &mut self,
        sink: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        while !self.pending.is_empty() {
            self.complete_one(sink)?;
        }
        Ok(())
    }

    fn complete_one(
        &mut self,
        sink: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        let p = self.pending.pop_front().ok_or("No frame in flight")?;
        // Non-blocking polls: newer frames keep running on the GPU while we wait for the oldest.
        loop {
            self.device
                .poll(wgpu::PollType::Poll)
                .map_err(|e| format!("GPU poll failed: {e:?}"))?;
            match p.rx.try_recv() {
                Ok(r) => {
                    r.map_err(|e| format!("GPU readback failed: {e:?}"))?;
                    break;
                }
                Err(TryRecvError::Empty) => {
                    std::thread::sleep(std::time::Duration::from_micros(200))
                }
                Err(TryRecvError::Disconnected) => return Err("GPU readback channel closed".into()),
            }
        }
        let buf = &self.staging[p.slot];
        {
            let slice = buf.slice(..);
            let data = slice
                .get_mapped_range()
                .map_err(|e| format!("GPU staging buffer not mapped: {e:?}"))?;
            let tight = self.width as usize * 4;
            if self.padded == tight {
                sink(&data)?;
            } else {
                // Drop the 256-byte row padding.
                self.compact.clear();
                for row in 0..self.height as usize {
                    self.compact
                        .extend_from_slice(&data[row * self.padded..row * self.padded + tight]);
                }
                sink(&self.compact)?;
            }
        }
        buf.unmap();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::*;

    #[test]
    fn uniform_is_128_bytes() {
        let c = Cam {
            eye: O,
            right: X,
            up: Y,
            forward: Z,
            sun: Y,
            sky: O,
            horizon: O,
            focal: 1.0,
            far_fog: 1.0,
            dist: 1.0,
            near_z: 0.035,
            shadows: true,
            width: 1920,
            height: 1080,
            layer: 0,
        };
        assert_eq!(pack_uniform(&c, false).len(), 128);
        let b = pack_uniform(&c, true);
        assert_eq!(u32::from_ne_bytes(b[116..120].try_into().unwrap()), 1); // settings.y
    }

    #[test]
    fn post_camera_uniform_is_112_bytes() {
        let c = Cam {
            eye: v(1.0, 2.0, 3.0),
            right: X,
            up: Y,
            forward: v(0.0, 0.0, -1.0),
            sun: v(0.2, 0.9, 0.1),
            sky: O,
            horizon: O,
            focal: 500.0,
            far_fog: 45.0,
            dist: 4.0,
            near_z: 0.035,
            shadows: false,
            width: 64,
            height: 64,
            layer: 0,
        };
        let b = pack_cam_post(&c);
        assert_eq!(b.len(), 112);
        assert!((f32::from_ne_bytes(b[0..4].try_into().unwrap()) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn light_matrix_maps_casters_into_unit_cube() {
        let tri = |p: V| Face {
            a: p,
            b: p + v(1.0, 0.0, 0.0),
            c: p + v(0.0, 1.0, 0.0),
            col: 0,
            group: 4,
            mat: 0,
        };
        let faces = [tri(v(0.0, 0.0, 0.0)), tri(v(4.0, 2.0, 1.0))];
        let (m, rad) = light_matrix(v(0.65, 0.83, 0.42).unit(), &faces).unwrap();
        assert!(rad > 0.5);
        for f in &faces {
            for p in [f.a, f.b, f.c] {
                let x = [p.x as f32, p.y as f32, p.z as f32, 1.0];
                let clip: Vec<f32> = (0..4)
                    .map(|row| (0..4).map(|col| m[col * 4 + row] * x[col]).sum())
                    .collect();
                assert!(
                    clip[0].abs() <= 1.001 && clip[1].abs() <= 1.001,
                    "xy outside: {clip:?}"
                );
                assert!((-0.001..=1.001).contains(&clip[2]), "z outside: {clip:?}");
            }
        }
        assert!(
            light_matrix(
                v(0.0, 1.0, 0.0),
                &[Face {
                    group: 0,
                    ..faces[0]
                }]
            )
            .is_none()
        );
    }

    #[test]
    fn as_bytes_matches_to_ne_bytes() {
        let f = [1.5f32, -2.0];
        let mut expect = Vec::new();
        for x in f {
            expect.extend_from_slice(&x.to_ne_bytes());
        }
        assert_eq!(as_bytes(&f), &expect[..]);
    }
}
