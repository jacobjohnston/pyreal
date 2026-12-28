//! Portal space's tunnel drawn without a march. [`crate::portal`]'s first shader sphere-traced
//! the bending tube a pixel; here the tube's walls and its veil are meshes of rings along the
//! spine ([`mesh`]), so the rasteriser says where a ray meets them, and the flying lights are
//! cards.
//!
//! [`Style::Mesh`], the tunnel as drawn, keeps the wall's own patterns, worked out a pixel
//! (`shaders/portal_rings.wgsl`); [`Style::Light`], a trial behind `diagnose.txt`
//! ([`crate::diagnose`]), reads them from a baked noise ([`noise`], `shaders/portal_light.wgsl`),
//! a few looks a pixel. Both lay the world's last picture, the rim, the streaks and the flash
//! over, and hand the same picture on to the bloom.

use crate::gpu::Gpu;

/// How portal space's tunnel is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    /// Sphere-traced a pixel: retired, kept for the tests that hold the mesh to it.
    Marched,
    /// A mesh, with the march's own patterns worked out a pixel.
    #[default]
    Mesh,
    /// A mesh, with its patterns read from a baked noise.
    Light,
}

impl Style {
    /// The mesh, unless `diagnose.txt` asks for the baked trial.
    #[must_use]
    pub fn asked() -> Self {
        if crate::diagnose::get().tunnel_light {
            Self::Light
        } else {
            Self::Mesh
        }
    }
}

/// The shaders: the baked-noise tunnel, and the march's own patterns on the mesh (its shader
/// with the mesh's entry points after it).
#[must_use]
pub fn sources() -> [String; 2] {
    let [tunnel, _] = crate::portal::sources();
    [
        include_str!("shaders/portal_light.wgsl").to_owned(),
        format!("{tunnel}\n{}", include_str!("shaders/portal_rings.wgsl")),
    ]
}

/// How many sides a ring has.
const SIDES: u16 = 64;
/// Where the rings stand, metres ahead of the eye: from, to and how far apart, nearest first.
const RINGS: [(f32, f32, f32); 3] = [(-40.0, 60.0, 2.0), (60.0, 200.0, 4.0), (200.0, 446.0, 6.0)];
/// The baked noise's texels a side.
const SIDE: usize = 512;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The tube's mesh: each point its metres ahead of the eye and its angle round, and the
/// triangles between neighbouring rings.
#[must_use]
pub fn mesh() -> (Vec<[f32; 2]>, Vec<u16>) {
    let mut ahead = Vec::new();
    for (from, to, step) in RINGS {
        let mut z = from;
        while z < to {
            ahead.push(z);
            z += step;
        }
    }
    ahead.push(RINGS[RINGS.len() - 1].1);
    let mut points = Vec::new();
    for z in &ahead {
        for k in 0..=SIDES {
            let angle = std::f32::consts::TAU * f32::from(k) / f32::from(SIDES);
            points.push([*z, angle]);
        }
    }
    let row = SIDES + 1;
    let rings = u16::try_from(ahead.len()).unwrap_or(0);
    let mut triangles = Vec::new();
    for r in 0..rings.saturating_sub(1) {
        for k in 0..SIDES {
            let a = r * row + k;
            let b = a + row;
            triangles.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    (points, triangles)
}

/// A lattice point's value, 0 to 1.
fn lattice(x: usize, y: usize, seed: u32) -> f32 {
    let mut h = u32::try_from(x).unwrap_or(0).wrapping_mul(0x9E37_79B1)
        ^ u32::try_from(y).unwrap_or(0).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    f32::from(u16::try_from(h >> 16).unwrap_or(0)) / 65_535.0
}

/// Smooth noise at texel `(x, y)` with `cells` lattice cells a side, repeating at the edges.
fn value(x: usize, y: usize, cells: usize, seed: u32) -> f32 {
    let size = SIDE / cells;
    let part = |p: usize| {
        let f = (f32::from(u16::try_from(p % size).unwrap_or(0)) + 0.5)
            / f32::from(u16::try_from(size).unwrap_or(1));
        f * f * (3.0 - 2.0 * f)
    };
    let (ix, iy) = (x / size, y / size);
    let (jx, jy) = ((ix + 1) % cells, (iy + 1) % cells);
    let (u, v) = (part(x), part(y));
    let low = lattice(ix, iy, seed) + (lattice(jx, iy, seed) - lattice(ix, iy, seed)) * u;
    let high = lattice(ix, jy, seed) + (lattice(jx, jy, seed) - lattice(ix, jy, seed)) * u;
    low + (high - low) * v
}

/// Three octaves of [`value`] from eight cells a side, 0 to 1.
fn layered(x: usize, y: usize, seed: u32) -> f32 {
    (0.5 * value(x, y, 8, seed)
        + 0.25 * value(x, y, 16, seed + 1)
        + 0.125 * value(x, y, 32, seed + 2))
        / 0.875
}

/// The baked noise, RGBA a texel: a three-octave noise, two single octaves sixteen cells a
/// side, and another three-octave one. It repeats both ways.
#[must_use]
pub fn noise() -> Vec<u8> {
    let byte = |v: f32| {
        u8::try_from(pyreal_primitives::num::to_i32((v * 255.0).round()).clamp(0, 255))
            .unwrap_or(u8::MAX)
    };
    let mut out = Vec::with_capacity(SIDE * SIDE * 4);
    for y in 0..SIDE {
        for x in 0..SIDE {
            out.push(byte(layered(x, y, 11)));
            out.push(byte(value(x, y, 16, 23)));
            out.push(byte(value(x, y, 16, 37)));
            out.push(byte(layered(x, y, 41)));
        }
    }
    out
}

/// `texels` (RGBA, `side` square) at half the size, each texel the mean of four.
fn halved(texels: &[u8], side: usize) -> Vec<u8> {
    let half = side / 2;
    let mut out = Vec::with_capacity(half * half * 4);
    for y in 0..half {
        for x in 0..half {
            for c in 0..4 {
                let at = |dx: usize, dy: usize| {
                    u16::from(texels[((y * 2 + dy) * side + x * 2 + dx) * 4 + c])
                };
                let sum = at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2;
                out.push(u8::try_from(sum / 4).unwrap_or(u8::MAX));
            }
        }
    }
    out
}

/// The tunnel's meshes, baked noise and pipelines for one [`Style`].
pub struct Tube {
    style: Style,
    layout: wgpu::BindGroupLayout,
    walls: wgpu::RenderPipeline,
    veil: wgpu::RenderPipeline,
    back: wgpu::RenderPipeline,
    motes: wgpu::RenderPipeline,
    over: wgpu::RenderPipeline,
    points: wgpu::Buffer,
    triangles: wgpu::Buffer,
    count: u32,
    noise: wgpu::TextureView,
    repeat: wgpu::Sampler,
    depth: Option<((u32, u32), wgpu::TextureView)>,
}

impl std::fmt::Debug for Tube {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tube")
            .field("style", &self.style)
            .finish_non_exhaustive()
    }
}

/// How a pipeline of the tube tests and writes depth, and lays its colour over what is there.
struct Draws {
    label: &'static str,
    vertex: &'static str,
    fragment: &'static str,
    mesh: bool,
    write: bool,
    compare: wgpu::CompareFunction,
    blend: Option<wgpu::BlendState>,
}

fn pipeline(
    gpu: &Gpu,
    layout: &wgpu::PipelineLayout,
    vertex: &wgpu::ShaderModule,
    fragment: &wgpu::ShaderModule,
    d: &Draws,
) -> wgpu::RenderPipeline {
    let points = wgpu::VertexBufferLayout {
        array_stride: 8,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x2],
    };
    let buffers = [Some(points)];
    gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
        label: Some(d.label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: vertex,
            entry_point: Some(d.vertex),
            compilation_options: Default::default(),
            buffers: if d.mesh { &buffers } else { &[] },
        },
        fragment: Some(wgpu::FragmentState {
            module: fragment,
            entry_point: Some(d.fragment),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: HDR,
                blend: d.blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(d.write),
            depth_compare: Some(d.compare),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// A blend that adds `source` of the new colour to `kept` of what is there.
fn blend(source: wgpu::BlendFactor, kept: wgpu::BlendFactor) -> Option<wgpu::BlendState> {
    Some(wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: source,
            dst_factor: kept,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent::REPLACE,
    })
}

impl Tube {
    /// The tube for `style` ([`Style::Marched`] is drawn as [`Style::Light`]).
    #[must_use]
    pub fn new(gpu: &Gpu, style: Style) -> Self {
        use wgpu::util::DeviceExt;
        use wgpu::BlendFactor as F;
        use wgpu::CompareFunction as C;
        let device = &gpu.device;
        let [light_source, rings_source] = sources();
        let light = gpu.shader("portal space light", &light_source);
        let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let picture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("portal space light"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, picture),
                entry(2, sampler),
                entry(3, picture),
                entry(4, sampler),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("portal space light"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let rings = (style == Style::Mesh).then(|| gpu.shader("portal space rings", &rings_source));
        let (tube, tube_vertex, wall, wisps) = match rings.as_ref() {
            Some(m) => (m, "vs_rings", "fs_rings_wall", "fs_rings_veil"),
            None => (&light, "vs_tube", "fs_wall", "fs_veil"),
        };
        let walls = pipeline(
            gpu,
            &pl,
            tube,
            tube,
            &Draws {
                label: "portal tube walls",
                vertex: tube_vertex,
                fragment: wall,
                mesh: true,
                write: true,
                compare: C::Less,
                blend: None,
            },
        );
        let veil = pipeline(
            gpu,
            &pl,
            tube,
            tube,
            &Draws {
                label: "portal tube veil",
                vertex: tube_vertex,
                fragment: wisps,
                mesh: true,
                write: false,
                compare: C::Less,
                blend: blend(F::SrcAlpha, F::OneMinusSrcAlpha),
            },
        );
        let back = pipeline(
            gpu,
            &pl,
            &light,
            &light,
            &Draws {
                label: "portal tube haze",
                vertex: "vs_back",
                fragment: "fs_back",
                mesh: false,
                write: false,
                compare: C::LessEqual,
                blend: None,
            },
        );
        let motes = pipeline(
            gpu,
            &pl,
            &light,
            &light,
            &Draws {
                label: "portal tube lights",
                vertex: "vs_mote",
                fragment: "fs_mote",
                mesh: false,
                write: false,
                compare: C::Less,
                blend: blend(F::One, F::One),
            },
        );
        // The mesh with the march's patterns takes the march's own rim too.
        let (over_module, over_vertex, over_fragment) = match rings.as_ref() {
            Some(m) => (m, "vs_full", "fs_rings_over"),
            None => (&light, "vs_over", "fs_over"),
        };
        let over = pipeline(
            gpu,
            &pl,
            over_module,
            over_module,
            &Draws {
                label: "portal tube over",
                vertex: over_vertex,
                fragment: over_fragment,
                mesh: false,
                write: false,
                compare: C::Always,
                blend: blend(F::One, F::OneMinusSrcAlpha),
            },
        );
        let (points, triangles) = mesh();
        let count = u32::try_from(triangles.len()).unwrap_or(0);
        let point_bytes: Vec<u8> = points
            .iter()
            .flatten()
            .flat_map(|f| f.to_ne_bytes())
            .collect();
        let triangle_bytes: Vec<u8> = triangles.iter().flat_map(|i| i.to_ne_bytes()).collect();
        let points = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("portal tube points"),
            contents: &point_bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let triangles = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("portal tube triangles"),
            contents: &triangle_bytes,
            usage: wgpu::BufferUsages::INDEX,
        });
        let side = u32::try_from(SIDE).unwrap_or(1);
        let levels = side.ilog2() + 1;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("portal tube noise"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let mut texels = noise();
        let mut wide = SIDE;
        for level in 0..levels {
            let w = u32::try_from(wide).unwrap_or(1);
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &texels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(w),
                },
                wgpu::Extent3d {
                    width: w,
                    height: w,
                    depth_or_array_layers: 1,
                },
            );
            if wide > 1 {
                texels = halved(&texels, wide);
                wide /= 2;
            }
        }
        let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("portal tube noise"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });
        Self {
            style,
            layout,
            walls,
            veil,
            back,
            motes,
            over,
            points,
            triangles,
            count,
            noise: texture.create_view(&Default::default()),
            repeat,
            depth: None,
        }
    }

    /// The style this tube draws.
    #[must_use]
    pub fn style(&self) -> Style {
        self.style
    }

    /// Draws the tunnel into `target` (`size`), in place of the march: `uniform` is the march's
    /// own, `world` the world's last picture (or black) and `clamp` its sampler.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        uniform: &wgpu::Buffer,
        world: &wgpu::TextureView,
        clamp: &wgpu::Sampler,
    ) {
        if self.depth.as_ref().is_none_or(|d| d.0 != size) {
            let t = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("portal tube depth"),
                size: wgpu::Extent3d {
                    width: size.0.max(1),
                    height: size.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            self.depth = Some((size, t.create_view(&Default::default())));
        }
        let Some((_, depth)) = self.depth.as_ref() else {
            return;
        };
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("portal space light"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(world),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(clamp),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.noise),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.repeat),
                },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("portal tube"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &group, &[]);
        pass.set_vertex_buffer(0, self.points.slice(..));
        pass.set_index_buffer(self.triangles.slice(..), wgpu::IndexFormat::Uint16);
        // The walls, the far haze where none stands, the veil before them, the flying lights,
        // then what is laid over it all.
        pass.set_pipeline(&self.walls);
        pass.draw_indexed(0..self.count, 0, 0..1);
        pass.set_pipeline(&self.back);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.veil);
        pass.draw_indexed(0..self.count, 0, 1..2);
        pass.set_pipeline(&self.motes);
        // The mesh with the march's patterns draws the lights' cards wide (`MOTE_WIDE`).
        let lights = u32::try_from(crate::portal::MOTES).unwrap_or(0);
        let first = if self.style == Style::Mesh { lights } else { 0 };
        pass.draw(0..6, first..first + lights);
        pass.set_pipeline(&self.over);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mesh_runs_from_behind_the_eye_to_past_the_far_haze() {
        let (points, triangles) = mesh();
        assert!(points.first().is_some_and(|p| p[0] < -20.0));
        assert!(points.last().is_some_and(|p| p[0] > 420.0));
        let most = usize::from(triangles.iter().copied().max().unwrap_or(0));
        assert_eq!(most + 1, points.len());
        assert_eq!(triangles.len() % 3, 0);
    }

    #[test]
    fn the_baked_noise_repeats_at_its_edges() {
        // The last texel's neighbour is the first: a step no bigger than between any two.
        for seed in [23, 37] {
            for y in [0, 100, 400] {
                let edge = (value(SIDE - 1, y, 16, seed) - value(0, y, 16, seed)).abs();
                let inside = (value(200, y, 16, seed) - value(201, y, 16, seed)).abs();
                assert!(edge < 0.1 && inside < 0.1, "{edge} {inside}");
            }
        }
        let texels = noise();
        assert_eq!(texels.len(), SIDE * SIDE * 4);
        assert_eq!(halved(&texels, SIDE).len(), SIDE * SIDE);
    }
}
