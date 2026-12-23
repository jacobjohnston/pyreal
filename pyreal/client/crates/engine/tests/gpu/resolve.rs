//! The temporal resolve: one pixel far past white, where it keeps and drops the history, and the
//! reactive mask.

use pyreal_engine::Gpu;

const DRAWN: u32 = 32;
const OUT: u32 = 64;
const GREY: f32 = 0.2;
const SPIKE: f32 = 5000.0;

fn texture(
    gpu: &Gpu,
    label: &str,
    size: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// Fills `t`, of four-byte texels a channel, with `v`.
fn fill(gpu: &Gpu, t: &wgpu::Texture, v: &[u8]) {
    gpu.queue.write_texture(
        t.as_image_copy(),
        v,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(u32::try_from(v.len()).unwrap_or(0) / t.height()),
            rows_per_image: Some(t.height()),
        },
        t.size(),
    );
}

/// What the resolve reads beside a history of [`HELD`] frames: each drawn pixel's motion, material
/// and last frame's material, by its column and row.
struct Followed {
    motion: fn(u32, u32) -> [f32; 2],
    id: fn(u32, u32) -> u32,
    was: fn(u32, u32) -> u32,
}

/// The frames the history holds.
const HELD: f32 = 6.0;

/// The resolve's output (rgba, linear) for a drawn frame that is grey but for one pixel: one frame
/// enlarged twice by the real `resolve.wgsl`, with no history unless `followed`, and `reactive`
/// over the whole of it.
fn resolved_spike(gpu: &Gpu, followed: Option<&Followed>, reactive: f32) -> Vec<[f32; 4]> {
    let device = &gpu.device;
    let sampled = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let current = texture(
        gpu,
        "current",
        DRAWN,
        wgpu::TextureFormat::Rgba32Float,
        sampled,
    );
    let mut texels = vec![GREY; (DRAWN * DRAWN * 4) as usize];
    let at = ((DRAWN / 2) * DRAWN + DRAWN / 2) as usize * 4;
    texels[at..at + 3].copy_from_slice(&[SPIKE; 3]);
    gpu.queue.write_texture(
        current.as_image_copy(),
        &bytes(&texels),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(DRAWN * 16),
            rows_per_image: Some(DRAWN),
        },
        current.size(),
    );
    let depth = texture(
        gpu,
        "depth",
        DRAWN,
        wgpu::TextureFormat::Depth32Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let motion = texture(
        gpu,
        "motion",
        DRAWN,
        wgpu::TextureFormat::Rg32Float,
        sampled,
    );
    let ids = texture(gpu, "ids", DRAWN, wgpu::TextureFormat::R32Uint, sampled);
    let prev_ids = texture(
        gpu,
        "prev ids",
        DRAWN,
        wgpu::TextureFormat::R32Uint,
        sampled,
    );
    let history = texture(
        gpu,
        "history",
        OUT,
        wgpu::TextureFormat::Rgba16Float,
        sampled,
    );
    let mask = texture(
        gpu,
        "reactive",
        DRAWN,
        wgpu::TextureFormat::R32Float,
        sampled,
    );
    fill(
        gpu,
        &mask,
        &bytes(&vec![reactive; (DRAWN * DRAWN) as usize]),
    );
    if let Some(f) = followed {
        let drawn = || (0..DRAWN * DRAWN).map(|k| (k % DRAWN, k / DRAWN));
        let words = |v: fn(u32, u32) -> u32| -> Vec<u8> {
            drawn().flat_map(|(x, y)| v(x, y).to_le_bytes()).collect()
        };
        let moved: Vec<f32> = drawn().flat_map(|(x, y)| (f.motion)(x, y)).collect();
        fill(gpu, &motion, &bytes(&moved));
        fill(gpu, &ids, &words(f.id));
        fill(gpu, &prev_ids, &words(f.was));
        // GREY and HELD as half floats.
        let held = [0x3266u16, 0x3266, 0x3266, 0x4600].map(u16::to_le_bytes);
        fill(gpu, &history, &held.concat().repeat((OUT * OUT) as usize));
    }
    let out = texture(
        gpu,
        "out",
        OUT,
        wgpu::TextureFormat::Rgba32Float,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let follows = if followed.is_some() { 1.0 } else { 0.0 };
    // Input and output sizes, no jitter, whether the history and the materials are followed, then
    // the identity reprojection.
    #[allow(clippy::cast_precision_loss)]
    let (d, o) = (DRAWN as f32, OUT as f32);
    let mut uniform = vec![
        d,
        d,
        1.0 / d,
        1.0 / d,
        o,
        o,
        1.0 / o,
        1.0 / o,
        0.0,
        0.0,
        follows,
        0.1,
        0.25,
        24.0,
        follows,
        0.0,
    ];
    uniform.extend(glam::Mat4::IDENTITY.to_cols_array());
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("resolve"),
        size: 128,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    gpu.queue.write_buffer(&buffer, 0, &bytes(&uniform));
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("resolve"),
        source: wgpu::ShaderSource::Wgsl(pyreal_engine::temporal::resolve_source().into()),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("resolve"),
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
            entry_point: Some("fs_temporal"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::TextureFormat::Rgba32Float.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let view = |t: &wgpu::Texture| t.create_view(&Default::default());
    let views = [
        view(&current),
        view(&depth),
        view(&motion),
        view(&ids),
        view(&prev_ids),
        view(&history),
    ];
    let mut entries: Vec<wgpu::BindGroupEntry> = views
        .iter()
        .enumerate()
        .map(|(k, v)| wgpu::BindGroupEntry {
            binding: u32::try_from(k).unwrap_or(0),
            resource: wgpu::BindingResource::TextureView(v),
        })
        .collect();
    entries.push(wgpu::BindGroupEntry {
        binding: 6,
        resource: wgpu::BindingResource::Sampler(&sampler),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 7,
        resource: buffer.as_entire_binding(),
    });
    let mask_view = view(&mask);
    entries.push(wgpu::BindGroupEntry {
        binding: 8,
        resource: wgpu::BindingResource::TextureView(&mask_view),
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("resolve"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    // A surface at mid depth everywhere.
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("depth"),
        color_attachments: &[],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: &views[1],
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(0.5),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    {
        let target = view(&out);
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("resolve"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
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
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    gpu.queue.submit([enc.finish()]);
    pyreal_engine::read_texture(gpu, &out, 16)
        .as_chunks::<16>()
        .0
        .iter()
        .map(|t| {
            let f = |k: usize| f32::from_le_bytes([t[k], t[k + 1], t[k + 2], t[k + 3]]);
            [f(0), f(4), f(8), f(12)]
        })
        .collect()
}

/// One drawn pixel 5000 times white stays where it was drawn: the output pixels it lands on stay
/// bright, and those a drawn pixel or more away stay within a few times white, where a plain
/// blend smears it into a disc of pixels hundreds of times white (a blinking spot of light).
#[test]
fn one_pixel_far_past_white_stays_a_pixel() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let out = resolved_spike(&gpu, None, 0.0);
    let (side, centre) = (OUT as usize, (OUT / 2) as usize);
    let (mut near, mut far) = (0.0f32, 0.0f32);
    for (k, t) in out.iter().enumerate() {
        let (x, y) = (k % side, k / side);
        let r = x.abs_diff(centre).max(y.abs_diff(centre));
        if r <= 1 {
            near = near.max(t[0]);
        } else if r >= 3 {
            far = far.max(t[0]);
        }
    }
    assert!(near > 1.0, "the spike is gone: {near}");
    assert!(
        far < 4.0,
        "the spike spread: {far} a drawn pixel and more away"
    );
    let edge = out[0][0];
    assert!((edge - GREY).abs() < 0.02, "the grey moved: {edge}");
}

const GROUND: u32 = 3;
const LEAF: u32 = 4;
/// A body's material, with the bit the G-buffer gives what moves.
const BODY: u32 = 5 | 0x4000_0000;

fn still(_: u32, _: u32) -> [f32; 2] {
    [0.0; 2]
}

/// The output pixels inside the picture's edge that dropped the history, a share of them.
fn dropped(gpu: &Gpu, f: &Followed) -> f32 {
    let out = resolved_spike(gpu, Some(f), 0.0);
    let side = OUT as usize;
    let inner =
        |k: &usize| (8..side - 8).contains(&(k % side)) && (8..side - 8).contains(&(k / side));
    let (mut all, mut gone) = (0.0f32, 0.0f32);
    for k in (0..out.len()).filter(inner) {
        all += 1.0;
        gone += if out[k][3] < HELD { 1.0 } else { 0.0 };
    }
    gone / all
}

/// Leaves a pixel wide that the jitter shows this frame and not last keep the history: they stand
/// among the ground seen there then.
#[test]
fn leaves_trading_places_with_the_ground_keep_the_history() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let leaf = |x: u32, y: u32| {
        if x.is_multiple_of(2) && y.is_multiple_of(2) {
            LEAF
        } else {
            GROUND
        }
    };
    let f = Followed {
        motion: still,
        id: leaf,
        was: |_, _| GROUND,
    };
    let gone = dropped(&gpu, &f);
    assert!(gone < 1e-6, "{gone} of the picture dropped the history");
}

/// The same leaves sliding a pixel and a half past the ground drop it: the ground there was hidden.
#[test]
fn leaves_sliding_past_the_ground_drop_the_history() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    #[allow(clippy::cast_precision_loss)]
    let f = Followed {
        motion: |x, y| {
            if x.is_multiple_of(2) && y.is_multiple_of(2) {
                [1.5 / DRAWN as f32, 0.0]
            } else {
                [0.0; 2]
            }
        },
        id: |x, y| {
            if x.is_multiple_of(2) && y.is_multiple_of(2) {
                LEAF
            } else {
                GROUND
            }
        },
        was: |_, _| GROUND,
    };
    assert!(dropped(&gpu, &f) > 0.2);
}

/// Ground a body has left drops the history, and so does the ground beside it, whose history holds
/// the body's edge; a body that stays keeps it.
#[test]
fn a_body_that_left_takes_its_history_with_it() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let ground = |_, _| GROUND;
    let left = Followed {
        motion: still,
        id: ground,
        was: |_, _| BODY,
    };
    assert!(dropped(&gpu, &left) > 0.999);
    // A column of the body in each four: no pixel is more than two from it.
    let column = |x: u32, _: u32| if x.is_multiple_of(4) { BODY } else { GROUND };
    let beside = Followed {
        motion: still,
        id: ground,
        was: column,
    };
    assert!(dropped(&gpu, &beside) > 0.999);
    let stays = Followed {
        motion: still,
        id: column,
        was: column,
    };
    assert!(dropped(&gpu, &stays) < 1e-6);
}

/// Rain and sparks, which the reactive mask marks, show at least as strongly as it says, and what
/// they leave gives way sooner; unmarked, a pixel new this frame is mostly the history's.
#[test]
fn what_the_reactive_mask_marks_shows_through_the_history() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let ground = |_, _| GROUND;
    let f = Followed {
        motion: still,
        id: ground,
        was: ground,
    };
    let at = ((OUT / 2) * OUT + OUT / 2) as usize;
    // The spike's share of its pixel, by the brightness the blend works in.
    let share = |mask: f32| {
        let c = resolved_spike(&gpu, Some(&f), mask)[at];
        (c[0] / (1.0 + c[0]), c[3])
    };
    let (plain, some, whole) = (share(0.0), share(0.6), share(1.0));
    assert!(
        some.0 > plain.0 && whole.0 > some.0,
        "{plain:?} {some:?} {whole:?}"
    );
    assert!(whole.0 > 0.6, "{whole:?}");
    assert!(
        some.1 < plain.1 && whole.1 < some.1,
        "{plain:?} {some:?} {whole:?}"
    );
}
