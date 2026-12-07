//! UI Blur: the world behind the interface's see-through grounds (its windows, menus, tooltips and
//! chat) made a quarter as big and blurred, which the composite lays under them
//! (`composite.wgsl`); the screens before the world blur their backdrop's lights in place
//! (`drift.wgsl`). Nothing is drawn while no ground asks for it.
//!
//! A ground over what another surface drew before it (a window over a window, a tooltip over a
//! window) is blurred in a later round ([`rounds`]): the UI drawn before that round, made as small
//! ([`Below`]), is laid over the world and the earlier rounds' blurs and blurred again, and the
//! UI's picture under the ground is cleared, so what is behind it shows only blurred.

use crate::gpu::Gpu;

/// The shader.
#[must_use]
pub fn source() -> &'static str {
    include_str!("shaders/frost.wgsl")
}

/// A see-through ground: where it is on the output, in pixels (left, top, right, bottom), and how
/// strongly the world behind it is blurred (0..1; less while it fades in or out).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Backdrop {
    pub rect: [f32; 4],
    pub strength: f32,
    /// The round it is blurred in ([`rounds`]).
    pub round: u32,
}

/// How many grounds are blurred under at once; past that, the largest.
pub const MOST: usize = 16;

/// How many rounds a frame blurs at most: the world's, then one for each ground over another
/// surface's UI; past that, a ground joins the last round.
pub const ROUNDS: usize = 6;

/// The grounds' uniform bytes: their count and the rounds', the rectangles, then the strengths
/// and the rounds four to a row.
pub const UNIFORM_SIZE: u64 = 16 + 16 * MOST as u64 + 4 * MOST as u64 + 4 * MOST as u64;

/// The surface the world's marks (names over bodies) are on: under every ground.
pub const WORLD: u32 = u32::MAX;

/// What the interface drew, in order, as [`rounds`] sees it: rectangles in pixels (left, top,
/// right, bottom).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drawn {
    /// Something drawn on `surface`.
    Content { surface: u32, rect: [f32; 4] },
    /// A see-through ground of `surface`.
    Ground { surface: u32, rect: [f32; 4] },
}

fn overlaps(a: &[f32; 4], b: &[f32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Each ground's round, in order: a ground over what another surface drew since the round began,
/// or over the world's marks `world`, begins the next round; the others stay in the round, so
/// grounds side by side are blurred together. At most [`ROUNDS`].
#[must_use]
pub fn rounds(world: &[[f32; 4]], drawn: &[Drawn]) -> Vec<u32> {
    let mut round = 0u32;
    let mut behind: Vec<(u32, [f32; 4])> = world.iter().map(|r| (WORLD, *r)).collect();
    let mut out = Vec::new();
    let last = u32::try_from(ROUNDS - 1).unwrap_or(0);
    for d in drawn {
        match *d {
            Drawn::Content { surface, rect } => behind.push((surface, rect)),
            Drawn::Ground { surface, rect } => {
                let over = behind
                    .iter()
                    .any(|(s, r)| *s != surface && overlaps(r, &rect));
                if over && round < last {
                    round += 1;
                    behind.clear();
                }
                out.push(round);
                behind.push((surface, rect));
            }
        }
    }
    out
}

/// How many rows the blurred picture keeps, about: a quarter of a 1080-line output, an eighth of a
/// Retina one, so its cost holds whatever the output's size.
pub const ROWS: u32 = 270;
/// The blur's width (sigma) in the blurred picture's texels: about eight points of the screen,
/// enough to quiet rain and texture while the land's shapes still read through.
pub const SIGMA: f32 = 2.0;
/// Taps either side of a texel: three widths.
pub const TAPS: u32 = 6;

/// The blur's width in output pixels, for a shader that blurs in place (`drift.wgsl`).
#[must_use]
pub fn blur_pixels(output_rows: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let d = divisor(output_rows) as f32;
    SIGMA * d
}

/// How many output pixels a blurred texel spans, across and down: an even number, 2 at least.
#[must_use]
pub fn divisor(output_rows: u32) -> u32 {
    (output_rows.div_ceil(ROWS) / 2 * 2).clamp(2, 16)
}

/// The blur's passes, as the frame graph declares them.
pub const PASSES: [&str; 3] = ["ui blur down", "ui blur across", "ui blur up and down"];

/// The later rounds' passes, round by round.
pub const ROUND_PASSES: [[&str; 3]; ROUNDS - 1] = [
    [
        "ui blur 2 stack",
        "ui blur 2 across",
        "ui blur 2 up and down",
    ],
    [
        "ui blur 3 stack",
        "ui blur 3 across",
        "ui blur 3 up and down",
    ],
    [
        "ui blur 4 stack",
        "ui blur 4 across",
        "ui blur 4 up and down",
    ],
    [
        "ui blur 5 stack",
        "ui blur 5 across",
        "ui blur 5 up and down",
    ],
    [
        "ui blur 6 stack",
        "ui blur 6 across",
        "ui blur 6 up and down",
    ],
];

/// The target's format.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The grounds blurred under: at most [`MOST`] of `backdrops`, the largest.
#[must_use]
pub fn kept(backdrops: &[Backdrop]) -> Vec<Backdrop> {
    let mut kept: Vec<Backdrop> = backdrops
        .iter()
        .filter(|b| b.strength > 0.0 && b.rect[2] > b.rect[0] && b.rect[3] > b.rect[1])
        .copied()
        .collect();
    if kept.len() > MOST {
        let area = |b: &Backdrop| (b.rect[2] - b.rect[0]) * (b.rect[3] - b.rect[1]);
        kept.sort_by(|a, b| area(b).total_cmp(&area(a)));
        kept.truncate(MOST);
    }
    kept
}

/// [`kept`] of `backdrops`, as the shaders' uniform.
#[must_use]
pub fn uniform(backdrops: &[Backdrop]) -> Vec<u8> {
    let kept = kept(backdrops);
    let mut bytes = Vec::with_capacity(usize::try_from(UNIFORM_SIZE).unwrap_or(0));
    let n = u32::try_from(kept.len()).unwrap_or(0);
    let rounds = kept.iter().map(|b| b.round + 1).max().unwrap_or(0);
    for v in [n, rounds, 0, 0] {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    for i in 0..MOST {
        let r = kept.get(i).map_or([0.0; 4], |b| b.rect);
        for v in r {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    for i in 0..MOST {
        let s = kept.get(i).map_or(0.0, |b| b.strength.min(1.0));
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    for i in 0..MOST {
        let k = kept.get(i).map_or(0, |b| b.round);
        bytes.extend_from_slice(&k.to_le_bytes());
    }
    bytes
}

/// The grounds' layout entry, for a shader that reads them.
#[must_use]
pub fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// The blurred picture's size for an output `output_size` pixels, and the output pixels a texel
/// spans.
#[must_use]
pub fn blurred_size(output_size: (u32, u32)) -> ((u32, u32), u32) {
    let d = divisor(output_size.1);
    (
        (
            output_size.0.div_ceil(d).max(1),
            output_size.1.div_ceil(d).max(1),
        ),
        d,
    )
}

/// Each of `rects` (output pixels: left, top, right, bottom) on a blurred picture `size` big whose
/// texels span `d` pixels, widened by twice the blur's reach: where the passes draw.
fn scissors(rects: &[[f32; 4]], size: (u32, u32), d: u32) -> Vec<(u32, u32, u32, u32)> {
    #[allow(clippy::cast_precision_loss)]
    let pad = 2.0 * (TAPS + 1) as f32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: a rectangle on a quarter-size target, a thousand texels or so.
    let texel = |v: f32, top: u32| (v.max(0.0) as u32).min(top);
    #[allow(clippy::cast_precision_loss)]
    let d = d as f32;
    rects
        .iter()
        .filter_map(|r| {
            let x0 = texel(r[0] / d - pad, size.0);
            let y0 = texel(r[1] / d - pad, size.1);
            let x1 = texel((r[2] / d + pad).ceil(), size.0);
            let y1 = texel((r[3] / d + pad).ceil(), size.1);
            (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
        })
        .collect()
}

/// The blur's uniform words for a round: the sizes, the blur, the round and the UI's encoding.
fn words(output_size: (u32, u32), size: (u32, u32), d: u32, round: usize, gamma: bool) -> Vec<u8> {
    let f = |v: u32| {
        #[allow(clippy::cast_precision_loss)]
        let v = v.max(1) as f32;
        1.0 / v
    };
    #[allow(clippy::cast_precision_loss)]
    let words = [
        f(output_size.0),
        f(output_size.1),
        f(size.0),
        f(size.1),
        SIGMA,
        TAPS as f32,
        d as f32,
        0.0,
        round as f32,
        if gamma { 1.0 } else { 0.0 },
        0.0,
        0.0,
    ];
    words.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// The blur's uniform's bytes.
const WORDS_SIZE: u64 = 48;

fn texture_entry(
    binding: u32,
    dimension: wgpu::TextureViewDimension,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: dimension,
            multisampled: false,
        },
        count: None,
    }
}

/// The layout of a pass that reads one picture: it, the sampler and the words.
fn plain_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ui blur"),
        entries: &[
            texture_entry(0, wgpu::TextureViewDimension::D2),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            uniform_entry(2),
        ],
    })
}

fn blur_pipeline(
    gpu: &Gpu,
    module: &wgpu::ShaderModule,
    layout: &wgpu::BindGroupLayout,
    fs: &str,
) -> wgpu::RenderPipeline {
    let pipeline_layout = gpu
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui blur"),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
    gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
        label: Some("ui blur"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(FORMAT.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn uniform_buffer(gpu: &Gpu, size: u64) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ui blur"),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn linear_sampler(gpu: &Gpu) -> wgpu::Sampler {
    gpu.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("ui blur"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    })
}

/// A blurred-size picture of [`FORMAT`] with `layers` layers: the whole and each layer's view.
fn layered(
    gpu: &Gpu,
    label: &str,
    size: (u32, u32),
    layers: u32,
) -> (wgpu::TextureView, Vec<wgpu::TextureView>) {
    let t = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let whole = t.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let each = (0..layers)
        .map(|k| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: k,
                array_layer_count: Some(1),
                ..Default::default()
            })
        })
        .collect();
    (whole, each)
}

fn keep(view: &wgpu::TextureView) -> [Option<wgpu::RenderPassColorAttachment<'_>>; 1] {
    [Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Load,
            store: wgpu::StoreOp::Store,
        },
    })]
}

/// The blurred targets: two to blur through and one layer for each round's blur.
#[derive(Debug)]
struct Targets {
    size: (u32, u32),
    a: wgpu::TextureView,
    b: wgpu::TextureView,
    rounds: wgpu::TextureView,
    round: Vec<wgpu::TextureView>,
}

/// The blur's pipelines and its quarter-size targets.
#[derive(Debug)]
pub struct Frost {
    layout: wgpu::BindGroupLayout,
    stack_layout: wgpu::BindGroupLayout,
    down: wgpu::RenderPipeline,
    stack: wgpu::RenderPipeline,
    across: wgpu::RenderPipeline,
    down_blur: wgpu::RenderPipeline,
    /// Each round's words.
    uniforms: Vec<wgpu::Buffer>,
    grounds: wgpu::Buffer,
    sampler: wgpu::Sampler,
    /// The targets, for an output of this size.
    targets: Option<Targets>,
}

impl Frost {
    #[must_use]
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let layout = plain_layout(device);
        let stack_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui blur stack"),
            entries: &[
                texture_entry(0, wgpu::TextureViewDimension::D2),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform_entry(2),
                texture_entry(3, wgpu::TextureViewDimension::D2Array),
                texture_entry(4, wgpu::TextureViewDimension::D2Array),
                uniform_entry(5),
            ],
        });
        let module = gpu.shader("ui blur", source());
        Self {
            down: blur_pipeline(gpu, &module, &layout, "fs_down"),
            stack: blur_pipeline(gpu, &module, &stack_layout, "fs_stack"),
            across: blur_pipeline(gpu, &module, &layout, "fs_across"),
            down_blur: blur_pipeline(gpu, &module, &layout, "fs_down_blur"),
            layout,
            stack_layout,
            uniforms: (0..ROUNDS)
                .map(|_| uniform_buffer(gpu, WORDS_SIZE))
                .collect(),
            grounds: uniform_buffer(gpu, UNIFORM_SIZE),
            sampler: linear_sampler(gpu),
            targets: None,
        }
    }

    /// Records the blur of `picture` (laid over an output `output_size` pixels) under `backdrops`
    /// into `rec`, round by round, the later rounds over the UI drawn before them (`below`, the
    /// UI's encoding sRGB when `gamma`): each round's blurred picture, a layer of the view, or
    /// `None` when no ground asks for it.
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &mut self,
        gpu: &Gpu,
        rec: &mut crate::graph::FrameRecorder<'_>,
        picture: &wgpu::TextureView,
        output_size: (u32, u32),
        backdrops: &[Backdrop],
        below: Option<&wgpu::TextureView>,
        gamma: bool,
    ) -> Option<wgpu::TextureView> {
        let (size, d) = blurred_size(output_size);
        let kept = kept(backdrops);
        // The grounds of each round, and no others.
        let each: Vec<Vec<(u32, u32, u32, u32)>> = (0..ROUNDS)
            .map(|k| {
                let rects: Vec<[f32; 4]> = kept
                    .iter()
                    .filter(|b| b.round as usize == k)
                    .map(|b| b.rect)
                    .collect();
                scissors(&rects, size, d)
            })
            .collect();
        if each.iter().all(Vec::is_empty) {
            Self::skip(rec);
            return None;
        }
        let made = self.targets.as_ref().is_some_and(|t| t.size == size);
        if !made {
            let one = |label| layered(gpu, label, size, 1).1.remove(0);
            let (rounds, round) = layered(
                gpu,
                "ui blur rounds",
                size,
                u32::try_from(ROUNDS).unwrap_or(1),
            );
            self.targets = Some(Targets {
                size,
                a: one("ui blur a"),
                b: one("ui blur b"),
                rounds,
                round,
            });
        }
        gpu.queue
            .write_buffer(&self.grounds, 0, &uniform(backdrops));
        let t = self.targets.as_ref()?;
        let group =
            |layout: &wgpu::BindGroupLayout, from: &wgpu::TextureView, k: usize, more: bool| {
                let mut entries = vec![
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(from),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.uniforms[k].as_entire_binding(),
                    },
                ];
                if more {
                    entries.push(wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&t.rounds),
                    });
                    entries.push(wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(below.unwrap_or(&t.rounds)),
                    });
                    entries.push(wgpu::BindGroupEntry {
                        binding: 5,
                        resource: self.grounds.as_entire_binding(),
                    });
                }
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ui blur"),
                    layout,
                    entries: &entries,
                })
            };
        for (k, scissors) in each.iter().enumerate() {
            let names = if k == 0 { PASSES } else { ROUND_PASSES[k - 1] };
            // A later round needs the UI drawn before it.
            if scissors.is_empty() || (k > 0 && below.is_none()) {
                for name in names {
                    rec.skip(name, crate::graph::PassKind::Render);
                }
                continue;
            }
            gpu.queue
                .write_buffer(&self.uniforms[k], 0, &words(output_size, size, d, k, gamma));
            let first = if k == 0 {
                (&self.down, group(&self.layout, picture, k, false))
            } else {
                (&self.stack, group(&self.stack_layout, picture, k, true))
            };
            let steps = [
                (names[0], first.0, first.1, &t.a),
                (
                    names[1],
                    &self.across,
                    group(&self.layout, &t.a, k, false),
                    &t.b,
                ),
                (
                    names[2],
                    &self.down_blur,
                    group(&self.layout, &t.b, k, false),
                    &t.round[k],
                ),
            ];
            for (name, pipeline, g, to) in steps {
                let mut pass = rec.render(name, &keep(to), None);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &g, &[]);
                for &(x, y, w, h) in scissors {
                    pass.set_scissor_rect(x, y, w, h);
                    pass.draw(0..3, 0..1);
                }
            }
        }
        Some(t.rounds.clone())
    }

    /// Passes over the blur's passes: no ground asks for it this frame.
    pub fn skip(rec: &mut crate::graph::FrameRecorder<'_>) {
        for name in PASSES.iter().chain(ROUND_PASSES.iter().flatten()) {
            rec.skip(name, crate::graph::PassKind::Render);
        }
    }
}

/// The UI drawn before each later round, made as small as the blurred picture, its alpha kept:
/// what [`Frost`]'s later rounds lay over the world. The overlay draws it as it draws the UI.
#[derive(Debug)]
pub struct Below {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    uniforms: Vec<wgpu::Buffer>,
    sampler: wgpu::Sampler,
    /// For an output of this size: the whole and each layer's view.
    target: Option<((u32, u32), wgpu::TextureView, Vec<wgpu::TextureView>)>,
}

impl Below {
    #[must_use]
    pub fn new(gpu: &Gpu) -> Self {
        let layout = plain_layout(&gpu.device);
        let module = gpu.shader("ui blur", source());
        Self {
            pipeline: blur_pipeline(gpu, &module, &layout, "fs_down_ui"),
            layout,
            uniforms: (1..ROUNDS)
                .map(|_| uniform_buffer(gpu, WORDS_SIZE))
                .collect(),
            sampler: linear_sampler(gpu),
            target: None,
        }
    }

    /// The pictures, a layer for each later round.
    #[must_use]
    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.target.as_ref().map(|(_, v, _)| v)
    }

    /// Records into `enc` the UI's picture `ui` (an output `output_size` big) made small under
    /// `grounds` (output pixels) for round `round` (1 or more).
    pub fn record(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        ui: &wgpu::TextureView,
        output_size: (u32, u32),
        round: usize,
        grounds: &[[f32; 4]],
    ) {
        let (size, d) = blurred_size(output_size);
        let Some(k) = round.checked_sub(1).filter(|k| *k < ROUNDS - 1) else {
            return;
        };
        if self.target.as_ref().is_none_or(|(s, _, _)| *s != size) {
            let (whole, each) = layered(
                gpu,
                "ui below",
                size,
                u32::try_from(ROUNDS - 1).unwrap_or(1),
            );
            self.target = Some((size, whole, each));
        }
        let Some((_, _, each)) = self.target.as_ref() else {
            return;
        };
        gpu.queue.write_buffer(
            &self.uniforms[k],
            0,
            &words(output_size, size, d, round, false),
        );
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui below"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(ui),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.uniforms[k].as_entire_binding(),
                },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui below"),
            color_attachments: &keep(&each[k]),
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        for (x, y, w, h) in scissors(grounds, size, d) {
            pass.set_scissor_rect(x, y, w, h);
            pass.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_the_most_the_largest_grounds_are_kept_whatever_their_order() {
        // Many small grounds first, then a window, as the HUD comes before the windows.
        #[allow(clippy::cast_precision_loss)]
        let mut grounds: Vec<Backdrop> = (0..MOST + 4)
            .map(|i| Backdrop {
                rect: [i as f32 * 50.0, 0.0, i as f32 * 50.0 + 40.0, 40.0],
                strength: 1.0,
                round: 0,
            })
            .collect();
        let window = Backdrop {
            rect: [100.0, 100.0, 700.0, 600.0],
            strength: 1.0,
            round: 0,
        };
        grounds.push(window);
        let kept = kept(&grounds);
        assert_eq!(kept.len(), MOST);
        assert!(kept.contains(&window));
    }

    const A: [f32; 4] = [100.0, 100.0, 500.0, 400.0];
    const B: [f32; 4] = [300.0, 250.0, 700.0, 550.0];
    const C: [f32; 4] = [600.0, 450.0, 900.0, 700.0];
    const APART: [f32; 4] = [1000.0, 100.0, 1200.0, 300.0];

    fn ground(surface: u32, rect: [f32; 4]) -> Drawn {
        Drawn::Ground { surface, rect }
    }

    fn content(surface: u32, rect: [f32; 4]) -> Drawn {
        Drawn::Content { surface, rect }
    }

    #[test]
    fn windows_side_by_side_are_blurred_in_one_round() {
        let drawn = [
            ground(1, A),
            content(1, A),
            ground(2, APART),
            content(2, APART),
        ];
        assert_eq!(rounds(&[], &drawn), vec![0, 0]);
    }

    #[test]
    fn each_window_over_another_is_blurred_a_round_later() {
        let drawn = [
            ground(1, A),
            content(1, A),
            ground(2, B),
            content(2, B),
            ground(3, C),
            content(3, C),
        ];
        assert_eq!(rounds(&[], &drawn), vec![0, 1, 2]);
    }

    #[test]
    fn a_window_apart_joins_the_round_of_the_one_before_it() {
        // B over A begins a round; the one apart from both is blurred in it too.
        let drawn = [
            ground(1, A),
            content(1, A),
            ground(2, B),
            content(2, B),
            ground(3, APART),
        ];
        assert_eq!(rounds(&[], &drawn), vec![0, 1, 1]);
    }

    #[test]
    fn a_ground_of_the_same_surface_stays_in_its_round() {
        // A list's well inside its own window.
        let well = [150.0, 150.0, 300.0, 300.0];
        let drawn = [ground(1, A), content(1, A), ground(1, well)];
        assert_eq!(rounds(&[], &drawn), vec![0, 0]);
    }

    #[test]
    fn a_tooltip_inside_a_window_is_blurred_over_it() {
        let tip = [150.0, 150.0, 300.0, 200.0];
        let drawn = [ground(1, A), content(1, A), ground(2, tip)];
        assert_eq!(rounds(&[], &drawn), vec![0, 1]);
    }

    #[test]
    fn a_ground_over_the_hud_or_a_name_in_the_world_begins_a_round() {
        let hud = [120.0, 120.0, 200.0, 140.0];
        assert_eq!(rounds(&[], &[content(0, hud), ground(1, A)]), vec![1]);
        assert_eq!(rounds(&[hud], &[ground(1, A)]), vec![1]);
        // Neither under it: the world's round.
        assert_eq!(rounds(&[APART], &[content(0, C), ground(1, A)]), vec![0]);
    }

    #[test]
    fn past_the_most_rounds_a_ground_joins_the_last() {
        let most = u32::try_from(ROUNDS).expect("a few rounds");
        let drawn: Vec<Drawn> = (0..most + 3).map(|s| ground(s + 1, A)).collect();
        let r = rounds(&[], &drawn);
        let last = most - 1;
        assert_eq!(r.len(), drawn.len());
        assert!(r.windows(2).all(|w| w[1] == (w[0] + 1).min(last)));
        assert_eq!(*r.last().expect("rounds"), last);
    }

    #[test]
    fn the_uniform_carries_each_grounds_round_and_how_many_rounds() {
        let b = |rect, round| Backdrop {
            rect,
            strength: 1.0,
            round,
        };
        let bytes = uniform(&[b(A, 0), b(B, 1), b(C, 2)]);
        assert_eq!(bytes.len() as u64, UNIFORM_SIZE);
        let word =
            |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().expect("a word"));
        assert_eq!((word(0), word(1)), (3, 3));
        let rounds_at = 4 + 4 * MOST + MOST;
        assert_eq!(
            (word(rounds_at), word(rounds_at + 1), word(rounds_at + 2)),
            (0, 1, 2)
        );
    }
}
