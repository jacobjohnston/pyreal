//! Bulk drawing: buckets side by side in their argument buffer and drawn by one pipeline go out as
//! one multi-draw. On Windows each indirect call costs the processor about as much as a draw that
//! draws nothing, and most buckets draw nothing.
//!
//! It is the plain multi-draw, never the counted one, and a Vulkan device without multi-draw gets
//! single draws from wgpu, as Metal does for runs of at most [`MOST`]. `draws` in `diagnose.txt`
//! ([`crate::diagnose`]) or a device reset this week ([`crate::gpu_reset`]) turns it off, and so
//! does a card that draws the pattern of [`draws_right`] wrong.

use crate::gpu::Gpu;
use crate::scene::ARGS_SIZE;

/// Whether a renderer on `backend` starts with bulk drawing on.
#[must_use]
pub fn wanted(backend: wgpu::Backend, turned_off: bool, reset_lately: bool) -> bool {
    use wgpu::Backend::{Dx12, Metal, Vulkan};
    matches!(backend, Dx12 | Vulkan | Metal) && !turned_off && !reset_lately
}

/// The most draws one call takes: from 512, wgpu has Metal's card write the draws itself
/// (`ICB_MIN_DRAW_COUNT`), which not every Mac does right.
pub const MOST: u32 = 511;

/// The check's shader.
#[must_use]
pub fn check_source() -> &'static str {
    include_str!("shaders/bulk_check.wgsl")
}

/// The draws of the check, a pixel each.
const CHECKED: u32 = 64;

/// Check draw `k`'s arguments, and the pixel it paints: every third draws nothing.
fn checked(k: u32) -> ([u32; 5], u32) {
    let (instances, indices) = (u32::from(k % 3 != 1), k % 4);
    let pixel = instances * (3 * k + 1 + 1000 * indices);
    ([3, instances, 3 * indices, 5 * k, 3 * k + 1], pixel)
}

/// Whether the card draws runs right: each draw with its own instance, vertices and indices, the
/// empty ones among them skipped. Drawn small and read back once a device; waits for it.
pub fn draws_right(gpu: &Gpu) -> bool {
    use wgpu::util::DeviceExt;
    let buffer = |words: Vec<u32>, usage| {
        let contents: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        gpu.device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("bulk check"),
                contents: &contents,
                usage,
            })
    };
    let args = (0..CHECKED).flat_map(|k| checked(k).0).collect();
    let args = buffer(args, wgpu::BufferUsages::INDIRECT);
    let indices = buffer((0..12).collect(), wgpu::BufferUsages::INDEX);
    let module = gpu.shader("bulk check", check_source());
    let format = wgpu::TextureFormat::R32Uint;
    let pipeline = gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
        label: Some("bulk check"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    let row = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bulk check"),
        size: wgpu::Extent3d {
            width: CHECKED,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = row.create_view(&Default::default());
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("bulk check"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        // Two runs, the second starting inside the buffer.
        let first = 40;
        pass.multi_draw_indexed_indirect(&args, 0, first);
        pass.multi_draw_indexed_indirect(&args, u64::from(first) * ARGS_SIZE, CHECKED - first);
    }
    gpu.queue.submit([enc.finish()]);
    let seen = crate::read_texture(gpu, &row, 4);
    let seen = seen
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b));
    seen.eq((0..CHECKED).map(|k| checked(k).1))
}

/// Draws side by side in an argument buffer: the first and how many.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Run {
    pub first: u64,
    pub count: u32,
}

impl Run {
    /// Takes in draw `k`; returns the run that ended when `k` does not follow it.
    pub fn add(&mut self, k: u64) -> Option<Run> {
        if self.count > 0 && k == self.first + u64::from(self.count) {
            self.count += 1;
            return None;
        }
        let ended = self.end();
        *self = Run { first: k, count: 1 };
        ended
    }

    /// The calls it goes out in, at most [`MOST`] draws each.
    pub fn calls(self) -> impl Iterator<Item = Run> {
        (0..self.count).step_by(MOST as usize).map(move |k| Run {
            first: self.first + u64::from(k),
            count: MOST.min(self.count - k),
        })
    }

    /// Ends the run, returning it unless it is empty.
    pub fn end(&mut self) -> Option<Run> {
        let ended = std::mem::take(self);
        (ended.count > 0).then_some(ended)
    }
}

/// Sends the buckets of one argument buffer, in runs when `bulk`, one at a time otherwise.
pub(crate) struct Sender<'a> {
    args: &'a wgpu::Buffer,
    bulk: bool,
    run: Run,
    /// The draws taken in and the calls they went out in.
    pub(crate) draws: usize,
    pub(crate) calls: usize,
}

impl<'a> Sender<'a> {
    pub(crate) fn new(args: &'a wgpu::Buffer, bulk: bool) -> Self {
        Self {
            args,
            bulk,
            run: Run::default(),
            draws: 0,
            calls: 0,
        }
    }

    /// Draw `k` of the buffer, by the pipeline set now.
    pub(crate) fn add(&mut self, pass: &mut wgpu::RenderPass<'_>, k: u64) {
        self.draws += 1;
        let ended = self.run.add(k);
        self.send(pass, ended);
        if !self.bulk {
            self.end(pass);
        }
    }

    /// Sends what is held. Called before the pipeline changes and after the last draw.
    pub(crate) fn end(&mut self, pass: &mut wgpu::RenderPass<'_>) {
        let ended = self.run.end();
        self.send(pass, ended);
    }

    fn send(&mut self, pass: &mut wgpu::RenderPass<'_>, run: Option<Run>) {
        for Run { first, count } in run.into_iter().flat_map(Run::calls) {
            self.calls += 1;
            match count {
                1 => pass.draw_indexed_indirect(self.args, first * ARGS_SIZE),
                n => pass.multi_draw_indexed_indirect(self.args, first * ARGS_SIZE, n),
            }
        }
    }
}
