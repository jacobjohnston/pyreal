//! The temporal resolve against one pixel far past white.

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

/// The resolve's output (rgba, linear) for a drawn frame that is grey but for one pixel, with no
/// history: one frame enlarged twice by the real `resolve.wgsl`.
fn resolved_spike(gpu: &Gpu) -> Vec<[f32; 4]> {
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
    let out = texture(
        gpu,
        "out",
        OUT,
        wgpu::TextureFormat::Rgba32Float,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    // Input and output sizes, no jitter and no history, then the identity reprojection.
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
        0.0,
        0.1,
        0.25,
        24.0,
        0.0,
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
    let out = resolved_spike(&gpu);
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
