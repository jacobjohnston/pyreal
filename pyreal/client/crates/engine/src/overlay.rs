//! The UI's picture: a client's interface drawn as textured triangles into a picture of the
//! output's size, which the composite lays over the world ([`crate::temporal::Ui`]).
//!
//! The pictures and the triangles' colours are in their own sRGB encoding and are blended as those
//! numbers, premultiplied, as the old fixed-function devices drew a UI; the picture is laid over
//! the world in that encoding too ([`crate::temporal::Ui::gamma`]).
//!
//! Batches that stand in the world ([`Overlay::push_world`]: a name over a body, a plugin's line
//! on the ground) carry each vertex's distance from the eye and are drawn once the world is: under
//! what the interface drew, each pixel hidden where the world's depth stands nearer.
//!
//! A see-through ground over what another surface drew before it is blurred in a later round
//! ([`crate::frost::rounds`]): at the round's first ground the picture so far is made small under
//! the round's grounds ([`crate::frost::Below`]) and cleared there, and the drawing goes on.

use std::collections::HashMap;

use crate::gpu::Gpu;

/// The overlay's shader, and the whole-target one.
#[must_use]
pub fn sources() -> [&'static str; 2] {
    [
        include_str!("shaders/overlay.wgsl"),
        include_str!("shaders/whole.wgsl"),
    ]
}

/// The picture's format: encoded numbers, blended as they are.
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// How a batch is laid over what is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Blend {
    /// The picture times the vertex colour.
    Image,
    /// The vertex colour, the picture giving only coverage.
    Text,
    /// A selection highlight (a pale wash: the UI cannot see the world under it).
    Invert,
    /// A picture already premultiplied (a preview space's).
    Premultiplied,
}

impl Blend {
    const ALL: [Self; 4] = [Self::Image, Self::Text, Self::Invert, Self::Premultiplied];

    fn entry(self) -> &'static str {
        match self {
            Self::Image => "fs_image",
            Self::Text => "fs_text",
            Self::Invert => "fs_invert",
            Self::Premultiplied => "fs_premultiplied",
        }
    }

    fn world_entry(self) -> &'static str {
        match self {
            Self::Image => "fs_world_image",
            Self::Text => "fs_world_text",
            Self::Invert => "fs_world_invert",
            Self::Premultiplied => "fs_world_premultiplied",
        }
    }
}

/// How a batch's picture is sampled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Sampling {
    pub point: bool,
    pub wrap_u: bool,
    pub wrap_v: bool,
}

impl Sampling {
    fn index(self) -> usize {
        usize::from(self.point) | usize::from(self.wrap_u) << 1 | usize::from(self.wrap_v) << 2
    }
}

/// One vertex: clip-space position (`y` up), colour `0xAARRGGBB`, texture coordinate, and how far
/// what is drawn is turned to grey (0..1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub colour: u32,
    pub uv: [f32; 2],
    pub grey: f32,
}

const VERTEX_SIZE: u64 = 28;

/// A picture the batches name.
#[derive(Debug)]
struct Picture {
    view: wgpu::TextureView,
    /// Kept a byte a texel, the alpha under white ([`Overlay::upload_white_alpha`]).
    white_alpha: bool,
    /// Bind groups made for it, by sampling.
    groups: [Option<wgpu::BindGroup>; 8],
}

/// One draw of the frame's list.
#[derive(Debug, Clone, Copy)]
struct Batch {
    key: u64,
    blend: Blend,
    sampling: Sampling,
    first: u32,
    count: u32,
    /// A scissor, `(x, y, w, h)` in pixels.
    clip: Option<(u32, u32, u32, u32)>,
    /// It stands in the world, hidden behind what the world draws nearer.
    world: bool,
}

/// What the list drew, in order, as the blur's rounds see it.
#[derive(Debug, Clone, Copy)]
enum Drawn {
    /// Triangles of `surface` over `ndc` (left, top, right, bottom in device coordinates).
    Content { surface: u32, ndc: [f32; 4] },
    /// The `index`th ground, of `surface`.
    Ground { index: usize, surface: u32 },
}

/// `r` (pixels: left, top, right, bottom) as a scissor on a picture `size` big, when any of it is
/// on it.
fn pixel_rect(r: [f32; 4], size: (u32, u32)) -> Option<(u32, u32, u32, u32)> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: a ground on screen, a few thousand pixels at most.
    let at = |v: f32, top: u32| (v.max(0.0) as u32).min(top);
    let (x0, y0) = (at(r[0], size.0), at(r[1], size.1));
    let (x1, y1) = (at(r[2], size.0), at(r[3], size.1));
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

/// The bounds of `vertices`' positions, in device coordinates: left, top, right, bottom.
fn ndc_bounds(vertices: &[Vertex]) -> [f32; 4] {
    vertices.iter().fold(
        [f32::MAX, f32::MIN, f32::MIN, f32::MAX],
        |[l, t, r, b], v| {
            let [x, y, _] = v.position;
            [l.min(x), t.max(y), r.max(x), b.min(y)]
        },
    )
}

/// Adds `ndc` of `surface` to what `list` drew, into its last rectangle where that stays about
/// as tight: a line of text one rectangle, two boxes apart two.
fn gather(list: &mut Vec<Drawn>, surface: u32, ndc: [f32; 4]) {
    let area = |r: &[f32; 4]| (r[2] - r[0]).max(0.0) * (r[1] - r[3]).max(0.0);
    if let Some(Drawn::Content {
        surface: s,
        ndc: last,
    }) = list.last_mut()
    {
        let u = [
            last[0].min(ndc[0]),
            last[1].max(ndc[1]),
            last[2].max(ndc[2]),
            last[3].min(ndc[3]),
        ];
        if *s == surface && area(&u) <= 1.25 * (area(last) + area(&ndc)) {
            *last = u;
            return;
        }
    }
    list.push(Drawn::Content { surface, ndc });
}

/// A picture the overlay draws its list into, set aside from its own ([`Overlay::swap_target`]).
#[derive(Debug, Default)]
pub struct Target(Option<(wgpu::Texture, wgpu::TextureView)>);

/// The UI's pictures, its pipelines and the frame's list of triangles.
#[derive(Debug)]
pub struct Overlay {
    layout: wgpu::BindGroupLayout,
    /// The pictures' kinds as the shader reads them: as stored, and white with a byte's alpha.
    kinds: [wgpu::Buffer; 2],
    /// The device samples a one-byte texture filtered: a one-byte white picture is kept so.
    one_byte: bool,
    pipelines: HashMap<Blend, wgpu::RenderPipeline>,
    /// The world's batches' pipelines (laid under what is drawn, against the world's depth), and
    /// the depth's group's layout.
    world_pipelines: HashMap<Blend, wgpu::RenderPipeline>,
    depth_layout: wgpu::BindGroupLayout,
    samplers: Vec<wgpu::Sampler>,
    // ORDER-OK: looked up by key, never iterated.
    pictures: HashMap<u64, Picture>,
    vertices: Vec<u8>,
    /// The world's batches' vertices, kept apart: they are uploaded after the rest, their
    /// triangles in reverse, so that laid under what is there the last asked still lands on top.
    world_vertices: Vec<u8>,
    batches: Vec<Batch>,
    /// This frame's see-through grounds (UI Blur), and the batch each came before.
    backdrops: Vec<crate::frost::Backdrop>,
    ground_batch: Vec<usize>,
    /// What the list drew, for the blur's rounds: its content gathered into rectangles.
    drawn: Vec<Drawn>,
    /// Where the world's marks stand, gathered the same way.
    world_rects: Vec<Drawn>,
    /// The surface of the last ground: what is drawn after it is that surface's.
    surface: u32,
    /// The next triangles begin a batch of their own: a ground came between.
    split: bool,
    /// The later rounds' grounds, which the world's marks are not drawn under.
    world_mask: Vec<[f32; 4]>,
    below: crate::frost::Below,
    /// Clears the picture under a later round's ground, by its strength.
    erase: wgpu::RenderPipeline,
    vertex_buffer: Option<wgpu::Buffer>,
    target: Option<(wgpu::Texture, wgpu::TextureView)>,
    whole_layout: wgpu::BindGroupLayout,
    module: wgpu::ShaderModule,
    /// Whole-target pipelines, by target format and entry point.
    // ORDER-OK: looked up by key.
    whole: HashMap<(wgpu::TextureFormat, &'static str), wgpu::RenderPipeline>,
}

impl Overlay {
    #[must_use]
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let kinds = [0u32, 1].map(|k| {
            use wgpu::util::DeviceExt;
            let mut words = [0u8; 16];
            words[..4].copy_from_slice(&k.to_le_bytes());
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("overlay picture kind"),
                contents: &words,
                usage: wgpu::BufferUsages::UNIFORM,
            })
        });
        let r8 = gpu
            .adapter
            .get_texture_format_features(wgpu::TextureFormat::R8Unorm);
        let one_byte = r8
            .allowed_usages
            .contains(wgpu::TextureUsages::TEXTURE_BINDING)
            && r8
                .flags
                .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE);
        let module = gpu.shader("overlay", sources()[0]);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("overlay"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let depth_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay world depth"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let world_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("overlay world"),
            bind_group_layouts: &[Some(&layout), Some(&depth_layout)],
            immediate_size: 0,
        });
        let premultiplied = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        // Laid under what is there: the interface drawn first stays over the world's marks.
        let under = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let make = |layout: &wgpu::PipelineLayout,
                    vs: &str,
                    fs: &str,
                    blend: wgpu::BlendComponent| {
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("overlay"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: VERTEX_SIZE,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32, 2 => Float32x2, 3 => Float32],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend: Some(wgpu::BlendState {
                            color: blend,
                            alpha: blend,
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let mut pipelines = HashMap::new();
        let mut world_pipelines = HashMap::new();
        for blend in Blend::ALL {
            pipelines.insert(
                blend,
                make(&pipeline_layout, "vs", blend.entry(), premultiplied),
            );
            world_pipelines.insert(
                blend,
                make(&world_layout, "vs_world", blend.world_entry(), under),
            );
        }
        let samplers = (0..8usize)
            .map(|i| {
                let filter = if i & 1 != 0 {
                    wgpu::FilterMode::Nearest
                } else {
                    wgpu::FilterMode::Linear
                };
                let mode = |wrap: bool| {
                    if wrap {
                        wgpu::AddressMode::Repeat
                    } else {
                        wgpu::AddressMode::ClampToEdge
                    }
                };
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("overlay"),
                    address_mode_u: mode(i & 2 != 0),
                    address_mode_v: mode(i & 4 != 0),
                    mag_filter: filter,
                    min_filter: filter,
                    mipmap_filter: wgpu::MipmapFilterMode::Linear,
                    ..Default::default()
                })
            })
            .collect();
        let whole_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("whole picture"),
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
        let module = gpu.shader("whole picture", sources()[1]);
        let clear = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::OneMinusConstant,
            operation: wgpu::BlendOperation::Add,
        };
        let erase = gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
            label: Some("overlay erase"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("overlay erase"),
                    bind_group_layouts: &[],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_whole"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_erase"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: FORMAT,
                    blend: Some(wgpu::BlendState {
                        color: clear,
                        alpha: clear,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            layout,
            kinds,
            one_byte,
            pipelines,
            world_pipelines,
            depth_layout,
            samplers,
            pictures: HashMap::new(),
            vertices: Vec::new(),
            world_vertices: Vec::new(),
            batches: Vec::new(),
            backdrops: Vec::new(),
            ground_batch: Vec::new(),
            drawn: Vec::new(),
            world_rects: Vec::new(),
            surface: 0,
            split: false,
            world_mask: Vec::new(),
            below: crate::frost::Below::new(gpu),
            erase,
            vertex_buffer: None,
            target: None,
            whole_layout,
            module,
            whole: HashMap::new(),
        }
    }

    fn whole_pipeline(
        &mut self,
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        entry: &'static str,
    ) -> wgpu::RenderPipeline {
        if let Some(p) = self.whole.get(&(format, entry)) {
            return p.clone();
        }
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("whole picture"),
                bind_group_layouts: &[Some(&self.whole_layout)],
                immediate_size: 0,
            });
        let p = gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
            label: Some("whole picture"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &self.module,
                entry_point: Some("vs_whole"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        self.whole.insert((format, entry), p.clone());
        p
    }

    fn draw_whole(
        &mut self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        entry: &'static str,
        source: Option<&wgpu::TextureView>,
    ) {
        let pipeline = source.map(|_| self.whole_pipeline(gpu, format, entry));
        let group = source.map(|v| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("whole picture"),
                layout: &self.whole_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(v),
                }],
            })
        });
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("whole picture"),
            });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("whole picture"),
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
            if let (Some(p), Some(g)) = (pipeline.as_ref(), group.as_ref()) {
                pass.set_pipeline(p);
                pass.set_bind_group(0, g, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        gpu.queue.submit([enc.finish()]);
    }

    /// Clears `target` (of `format`, the output's size) to black and lays the UI's picture `ui`
    /// over it: a frame with no world.
    pub fn lay_over(
        &mut self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        ui: Option<&crate::temporal::Ui>,
    ) {
        self.draw_whole(gpu, target, format, "fs_ui_alone", ui.map(|u| &u.view));
    }

    /// Copies the finished frame `source` (the target's size and format) to `target`.
    pub fn blit(
        &mut self,
        gpu: &Gpu,
        source: &wgpu::Texture,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) {
        let view = source.create_view(&Default::default());
        self.draw_whole(gpu, target, format, "fs_copy", Some(&view));
    }

    /// Uploads `levels` (tightly packed RGBA8 rows, the first `width` by `height`, each next one
    /// half the last) under `key`, replacing what was there.
    pub fn upload(&mut self, gpu: &Gpu, key: u64, width: u32, height: u32, levels: &[Vec<u8>]) {
        self.upload_as(gpu, key, (width, height), levels, false);
    }

    /// [`Self::upload`] for a white picture of `levels` a byte a texel, each its alpha (a glyph
    /// page): kept so and sampled as `(1, 1, 1, a)`, or widened to white RGBA8 where the device
    /// can't sample a one-byte texture ([`Self::takes_white_alpha`]).
    pub fn upload_white_alpha(
        &mut self,
        gpu: &Gpu,
        key: u64,
        width: u32,
        height: u32,
        levels: &[Vec<u8>],
    ) {
        if self.one_byte {
            self.upload_as(gpu, key, (width, height), levels, true);
        } else {
            let wide: Vec<Vec<u8>> = levels
                .iter()
                .map(|l| l.iter().flat_map(|&a| [255, 255, 255, a]).collect())
                .collect();
            self.upload_as(gpu, key, (width, height), &wide, false);
        }
    }

    /// Whether [`Self::upload_white_alpha`] keeps a picture a byte a texel on this device.
    #[must_use]
    pub fn takes_white_alpha(&self) -> bool {
        self.one_byte
    }

    fn upload_as(
        &mut self,
        gpu: &Gpu,
        key: u64,
        (width, height): (u32, u32),
        levels: &[Vec<u8>],
        white_alpha: bool,
    ) {
        let (format, texel) = if white_alpha {
            (wgpu::TextureFormat::R8Unorm, 1)
        } else {
            (FORMAT, 4)
        };
        let count = u32::try_from(levels.len().max(1)).unwrap_or(1);
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("overlay picture"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        for (level, bytes) in levels.iter().enumerate() {
            let level = u32::try_from(level).unwrap_or(0);
            let (w, h) = ((width >> level).max(1), (height >> level).max(1));
            if bytes.len() < (w * h * texel) as usize {
                break;
            }
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * texel),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.pictures.insert(
            key,
            Picture {
                view: texture.create_view(&Default::default()),
                white_alpha,
                groups: Default::default(),
            },
        );
    }

    /// Names `view` (a picture of [`FORMAT`] made elsewhere) `key`.
    pub fn insert_view(&mut self, key: u64, view: wgpu::TextureView) {
        self.pictures.insert(
            key,
            Picture {
                view,
                white_alpha: false,
                groups: Default::default(),
            },
        );
    }

    /// The device memory `key`'s picture takes, bytes, every level, from its size and format.
    #[must_use]
    pub fn picture_bytes(&self, key: u64) -> Option<u64> {
        let t = self.pictures.get(&key)?.view.texture();
        Some(
            (0..t.mip_level_count())
                .map(|level| t.size().mip_level_size(level, t.dimension()))
                .map(|size| t.format().theoretical_memory_footprint(size))
                .sum(),
        )
    }

    /// Forgets `key`'s picture; whether there was one.
    pub fn release(&mut self, key: u64) -> bool {
        self.pictures.remove(&key).is_some()
    }

    #[must_use]
    pub fn contains(&self, key: u64) -> bool {
        self.pictures.contains_key(&key)
    }

    /// Draws into `other` from here on, and puts the picture drawn into until now there: so a
    /// second picture, of another size, is drawn with the same uploads and pipelines while the
    /// first, which the composite or the portal thread may still read, is left as it is. Swap
    /// back before the next frame.
    pub fn swap_target(&mut self, other: &mut Target) {
        std::mem::swap(&mut self.target, &mut other.0);
    }

    /// Starts the frame's list.
    pub fn begin(&mut self) {
        self.vertices.clear();
        self.world_vertices.clear();
        self.batches.clear();
        self.backdrops.clear();
        self.ground_batch.clear();
        self.drawn.clear();
        self.world_rects.clear();
        self.surface = 0;
        self.split = false;
    }

    /// A see-through ground this frame, of `surface`, at this point in the order: what is behind
    /// `rect` (pixels: left, top, width, height) is blurred `strength` as strongly (UI Blur).
    pub fn push_backdrop(&mut self, rect: (u32, u32, u32, u32), strength: f32, surface: u32) {
        #[allow(clippy::cast_precision_loss)]
        let f = |v: u32| v as f32;
        self.drawn.push(Drawn::Ground {
            index: self.backdrops.len(),
            surface,
        });
        self.backdrops.push(crate::frost::Backdrop {
            rect: [f(rect.0), f(rect.1), f(rect.0 + rect.2), f(rect.1 + rect.3)],
            strength,
            round: 0,
        });
        self.ground_batch.push(self.batches.len());
        self.surface = surface;
        self.split = true;
    }

    /// This frame's grounds as [`Self::finish`] last left them, each with its round.
    #[must_use]
    pub fn backdrops(&self) -> &[crate::frost::Backdrop] {
        &self.backdrops
    }

    /// Each ground's round: [`crate::frost::rounds`] of what the list drew, on a picture `size`
    /// big.
    fn rounds(&self, size: (u32, u32)) -> Vec<u32> {
        #[allow(clippy::cast_precision_loss)]
        let (w, h) = (size.0 as f32, size.1 as f32);
        let px = |n: &[f32; 4]| {
            [
                (n[0] + 1.0) * 0.5 * w,
                (1.0 - n[1]) * 0.5 * h,
                (n[2] + 1.0) * 0.5 * w,
                (1.0 - n[3]) * 0.5 * h,
            ]
        };
        let world: Vec<[f32; 4]> = self
            .world_rects
            .iter()
            .filter_map(|d| match d {
                Drawn::Content { ndc, .. } => Some(px(ndc)),
                Drawn::Ground { .. } => None,
            })
            .collect();
        let drawn: Vec<crate::frost::Drawn> = self
            .drawn
            .iter()
            .filter_map(|d| match *d {
                Drawn::Content { surface, ndc } => Some(crate::frost::Drawn::Content {
                    surface,
                    rect: px(&ndc),
                }),
                Drawn::Ground { index, surface } => Some(crate::frost::Drawn::Ground {
                    surface,
                    rect: self.backdrops.get(index)?.rect,
                }),
            })
            .collect();
        crate::frost::rounds(&world, &drawn)
    }

    /// Adds triangles (three vertices each) over picture `key`, clipped to `clip` when given.
    pub fn push(
        &mut self,
        key: u64,
        blend: Blend,
        sampling: Sampling,
        vertices: &[Vertex],
        clip: Option<(u32, u32, u32, u32)>,
    ) {
        self.push_as(key, blend, sampling, vertices, clip, false);
    }

    /// [`Self::push`] for triangles standing in the world: each vertex's `position[2]` is its
    /// distance from the eye, metres (zero: never hidden). They are drawn once the world is
    /// ([`Self::draw_world`]), under the rest, hidden wherever the world stands nearer.
    pub fn push_world(
        &mut self,
        key: u64,
        blend: Blend,
        sampling: Sampling,
        vertices: &[Vertex],
        clip: Option<(u32, u32, u32, u32)>,
    ) {
        self.push_as(key, blend, sampling, vertices, clip, true);
    }

    fn push_as(
        &mut self,
        key: u64,
        blend: Blend,
        sampling: Sampling,
        vertices: &[Vertex],
        clip: Option<(u32, u32, u32, u32)>,
        world: bool,
    ) {
        if vertices.is_empty() {
            return;
        }
        let surface = self.surface;
        let shapes = if world {
            &mut self.world_rects
        } else {
            &mut self.drawn
        };
        // Each triangle's bounds, its scissor aside: too large a rectangle costs a round, never
        // a wrong picture.
        for t in vertices.chunks(3) {
            gather(shapes, surface, ndc_bounds(t));
        }
        let split = std::mem::take(&mut self.split);
        let list = if world {
            &mut self.world_vertices
        } else {
            &mut self.vertices
        };
        let first = u32::try_from(list.len() as u64 / VERTEX_SIZE).unwrap_or(0);
        for v in vertices {
            for f in v.position {
                list.extend_from_slice(&f.to_le_bytes());
            }
            list.extend_from_slice(&v.colour.to_le_bytes());
            for f in v.uv {
                list.extend_from_slice(&f.to_le_bytes());
            }
            list.extend_from_slice(&v.grey.to_le_bytes());
        }
        let count = u32::try_from(vertices.len()).unwrap_or(0);
        match self.batches.last_mut() {
            Some(b)
                if b.key == key
                    && b.blend == blend
                    && b.sampling == sampling
                    && b.clip == clip
                    && b.world == world
                    && b.first + b.count == first
                    && !split =>
            {
                b.count += count;
            }
            _ => self.batches.push(Batch {
                key,
                blend,
                sampling,
                first,
                count,
                clip,
                world,
            }),
        }
    }

    /// Whether this frame's list has triangles standing in the world.
    #[must_use]
    pub fn has_world(&self) -> bool {
        self.batches.iter().any(|b| b.world)
    }

    /// Draws the frame's triangles standing in the world into the picture [`Self::finish`] drew,
    /// under what it holds, through `pass` (whose target is [`Self::view`]): each pixel hidden
    /// where `depth` (the world's, reverse Z with no far plane from `near`, `scale` of the
    /// picture's size) stands nearer.
    pub fn draw_world(
        &self,
        gpu: &Gpu,
        pass: &mut wgpu::RenderPass<'_>,
        depth: &wgpu::TextureView,
        scale: (f32, f32),
        near: f32,
    ) {
        let (Some(vb), Some((target, _))) = (self.vertex_buffer.as_ref(), self.target.as_ref())
        else {
            return;
        };
        let size = (target.width(), target.height());
        use wgpu::util::DeviceExt;
        // The later rounds' grounds hide the marks: what is behind them shows only blurred.
        let mask = &self.world_mask[..self.world_mask.len().min(crate::frost::MOST)];
        #[allow(clippy::cast_precision_loss)]
        let mut words = vec![scale.0, scale.1, near, mask.len() as f32];
        for i in 0..crate::frost::MOST {
            words.extend_from_slice(&mask.get(i).copied().unwrap_or([0.0; 4]));
        }
        let params: Vec<u8> = words.iter().flat_map(|v| v.to_le_bytes()).collect();
        let uniform = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("overlay world depth"),
                contents: &params,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay world depth"),
            layout: &self.depth_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        pass.set_vertex_buffer(0, vb.slice(..));
        pass.set_bind_group(1, &group, &[]);
        let ui = u32::try_from(self.vertices.len() as u64 / VERTEX_SIZE).unwrap_or(0);
        let world = u32::try_from(self.world_vertices.len() as u64 / VERTEX_SIZE).unwrap_or(0);
        // Laid under what is there, so the last asked goes first: the batches in reverse, each
        // one's triangles reversed at upload ([`Self::finish`]).
        for b in self.batches.iter().rev().filter(|b| b.world) {
            let Some(g) = self
                .pictures
                .get(&b.key)
                .and_then(|p| p.groups[b.sampling.index()].as_ref())
            else {
                continue;
            };
            let (x, y, w, h) = b.clip.unwrap_or((0, 0, size.0, size.1));
            let (x, y) = (x.min(size.0), y.min(size.1));
            let (w, h) = (w.min(size.0 - x), h.min(size.1 - y));
            if w == 0 || h == 0 {
                continue;
            }
            pass.set_scissor_rect(x, y, w, h);
            pass.set_pipeline(&self.world_pipelines[&b.blend]);
            pass.set_bind_group(0, g, &[]);
            let first = ui + world - b.first - b.count;
            pass.draw(first..first + b.count, 0..1);
        }
    }

    /// The picture [`Self::finish`] draws into.
    #[must_use]
    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.target.as_ref().map(|(_, v)| v)
    }

    /// Whether this frame's list draws anything.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.batches.is_empty()
    }

    /// Draws the frame's list into the picture, `size` big, cleared first; the picture for the
    /// composite ([`crate::temporal::Ui`]), every ground blurred over the world alone.
    pub fn finish(&mut self, gpu: &Gpu, size: (u32, u32)) -> crate::temporal::Ui {
        self.finish_layered(gpu, size, false)
    }

    /// [`Self::finish`]; when `layered` (the world's composite lays it, [`crate::frost`]'s later
    /// rounds and all), each ground over another surface's UI is blurred over it too.
    pub fn finish_layered(
        &mut self,
        gpu: &Gpu,
        size: (u32, u32),
        layered: bool,
    ) -> crate::temporal::Ui {
        let size = (size.0.max(1), size.1.max(1));
        let fits = self
            .target
            .as_ref()
            .is_some_and(|(t, _)| (t.width(), t.height()) == size);
        if !fits {
            let t = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("ui"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let v = t.create_view(&Default::default());
            self.target = Some((t, v));
        }
        let bytes = (self.vertices.len() + self.world_vertices.len()) as u64;
        if bytes > 0 && self.vertex_buffer.as_ref().is_none_or(|b| b.size() < bytes) {
            self.vertex_buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("overlay vertices"),
                size: bytes.next_power_of_two().max(64 << 10),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let (Some(b), true) = (self.vertex_buffer.as_ref(), bytes > 0) {
            gpu.queue.write_buffer(b, 0, &self.vertices);
            if !self.world_vertices.is_empty() {
                let triangle = usize::try_from(3 * VERTEX_SIZE).expect("a triangle is small");
                let reversed: Vec<u8> = self
                    .world_vertices
                    .chunks_exact(triangle)
                    .rev()
                    .flatten()
                    .copied()
                    .collect();
                gpu.queue
                    .write_buffer(b, self.vertices.len() as u64, &reversed);
            }
        }
        // The bind groups the list needs.
        for b in &self.batches {
            let k = b.sampling.index();
            if let Some(p) = self.pictures.get_mut(&b.key) {
                if p.groups[k].is_none() {
                    p.groups[k] = Some(gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("overlay picture"),
                        layout: &self.layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&p.view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&self.samplers[k]),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource:
                                    self.kinds[usize::from(p.white_alpha)].as_entire_binding(),
                            },
                        ],
                    }));
                }
            }
        }
        // Each ground's round, and where each later round begins in the batches.
        let rounds = if layered {
            self.rounds(size)
        } else {
            vec![0; self.backdrops.len()]
        };
        for (b, k) in self.backdrops.iter_mut().zip(&rounds) {
            b.round = *k;
        }
        let kept = crate::frost::kept(&self.backdrops);
        let mut starts: Vec<(usize, usize)> = Vec::new();
        for (i, k) in rounds.iter().enumerate() {
            let k = *k as usize;
            if k > 0 && starts.last().is_none_or(|(last, _)| *last < k) {
                starts.push((k, self.ground_batch.get(i).copied().unwrap_or(0)));
            }
        }
        let grounds_of = |k: usize| -> Vec<crate::frost::Backdrop> {
            kept.iter()
                .filter(|b| b.round as usize == k)
                .copied()
                .collect()
        };
        self.world_mask = kept
            .iter()
            .filter(|b| b.round > 0)
            .map(|b| b.rect)
            .collect();
        let (_, view) = self.target.as_ref().expect("made above");
        let view = view.clone();
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("overlay"),
            });
        let ends: Vec<usize> = starts
            .iter()
            .map(|(_, at)| *at)
            .chain(std::iter::once(self.batches.len()))
            .collect();
        let mut from = 0;
        for (n, &to) in ends.iter().enumerate() {
            // The round this stretch begins, after the first: the picture so far made small and
            // cleared under its grounds.
            let round = n
                .checked_sub(1)
                .and_then(|i| starts.get(i))
                .map(|(k, _)| *k);
            let grounds = round.map(grounds_of).unwrap_or_default();
            if let Some(k) = round {
                let rects: Vec<[f32; 4]> = grounds.iter().map(|b| b.rect).collect();
                self.below.record(gpu, &mut enc, &view, size, k, &rects);
            }
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if n == 0 {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !grounds.is_empty() {
                pass.set_pipeline(&self.erase);
                for b in &grounds {
                    let Some((x, y, w, h)) = pixel_rect(b.rect, size) else {
                        continue;
                    };
                    pass.set_scissor_rect(x, y, w, h);
                    let s = f64::from(b.strength.clamp(0.0, 1.0));
                    pass.set_blend_constant(wgpu::Color {
                        r: s,
                        g: s,
                        b: s,
                        a: s,
                    });
                    pass.draw(0..3, 0..1);
                }
            }
            if let Some(vb) = self.vertex_buffer.as_ref() {
                pass.set_vertex_buffer(0, vb.slice(..));
                for b in self.batches[from..to.max(from)].iter().filter(|b| !b.world) {
                    let Some(group) = self
                        .pictures
                        .get(&b.key)
                        .and_then(|p| p.groups[b.sampling.index()].as_ref())
                    else {
                        continue;
                    };
                    let (x, y, w, h) = b.clip.unwrap_or((0, 0, size.0, size.1));
                    let (x, y) = (x.min(size.0), y.min(size.1));
                    let (w, h) = (w.min(size.0 - x), h.min(size.1 - y));
                    if w == 0 || h == 0 {
                        continue;
                    }
                    pass.set_scissor_rect(x, y, w, h);
                    pass.set_pipeline(&self.pipelines[&b.blend]);
                    pass.set_bind_group(0, group, &[]);
                    pass.draw(b.first..b.first + b.count, 0..1);
                }
            }
            from = to.max(from);
        }
        gpu.queue.submit([enc.finish()]);
        crate::temporal::Ui {
            view,
            gamma: true,
            backdrops: self.backdrops.clone(),
            below: (!starts.is_empty())
                .then(|| self.below.view().cloned())
                .flatten(),
        }
    }

    /// The picture drawn last, for a test or a capture.
    #[must_use]
    pub fn texture(&self) -> Option<&wgpu::Texture> {
        self.target.as_ref().map(|(t, _)| t)
    }
}
