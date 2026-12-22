//! The bloom's first level at the edges of leaves against a bright sky.

use pyreal_engine::Gpu;

const SIDE: u32 = 64;

/// A sky six times white, dimmed under white as the bloom takes it, and black leaves a pixel wide
/// over every other column from `first` on.
fn leaves(first: u32) -> String {
    format!(
        "@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {{
    return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, 1.0 - f32(i & 2u) * 2.0, 0.0, 1.0);
}}
struct Out {{
    @location(0) c: vec4<f32>,
    @builtin(frag_depth) d: f32,
}}
@fragment
fn fs(@builtin(position) p: vec4<f32>) -> Out {{
    let leaf = u32(p.x) % 2u == {first}u;
    return Out(vec4<f32>(select(6.0, 0.0, leaf)), select(0.0, 0.5, leaf));
}}"
    )
}

/// The most light the bloom's first level takes from [`leaves`].
fn most_bloom(gpu: &Gpu, first: u32) -> f32 {
    use wgpu::{BindingResource as R, BindingType as B, TextureFormat as F, TextureUsages as U};
    let device = &gpu.device;
    let texture = |side, format, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bloom test"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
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
    };
    let drawn = U::TEXTURE_BINDING | U::RENDER_ATTACHMENT;
    let out = texture(SIDE / 2, F::Rgba16Float, U::STORAGE_BINDING | U::COPY_SRC);
    let view = |t: &wgpu::Texture| t.create_view(&Default::default());
    let (hdr, depth, target) = (
        view(&texture(SIDE, F::Rgba16Float, drawn)),
        view(&texture(SIDE, F::Depth32Float, drawn)),
        view(&out),
    );
    let module = |code: String| {
        device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bloom test"),
            source: wgpu::ShaderSource::Wgsl(code.into()),
        })
    };
    let drawing = module(leaves(first));
    let draw = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("leaves"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &drawing,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: F::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &drawing,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(F::Rgba16Float.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    let sampled = |sample_type| B::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let sampler = |filter| {
        device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: filter,
            min_filter: filter,
            ..Default::default()
        })
    };
    let (lin, near) = (
        sampler(wgpu::FilterMode::Linear),
        sampler(wgpu::FilterMode::Nearest),
    );
    let bound = [
        (
            0,
            sampled(wgpu::TextureSampleType::Float { filterable: true }),
            R::TextureView(&hdr),
        ),
        (
            1,
            B::Sampler(wgpu::SamplerBindingType::Filtering),
            R::Sampler(&lin),
        ),
        (
            2,
            B::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: F::Rgba16Float,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            R::TextureView(&target),
        ),
        (
            4,
            sampled(wgpu::TextureSampleType::Depth),
            R::TextureView(&depth),
        ),
        (
            5,
            B::Sampler(wgpu::SamplerBindingType::NonFiltering),
            R::Sampler(&near),
        ),
    ];
    let entries: Vec<_> = bound
        .iter()
        .map(|(binding, ty, _)| wgpu::BindGroupLayoutEntry {
            binding: *binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: *ty,
            count: None,
        })
        .collect();
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("bloom"),
        entries: &entries,
    });
    let entries: Vec<_> = bound
        .iter()
        .map(|(binding, _, resource)| wgpu::BindGroupEntry {
            binding: *binding,
            resource: resource.clone(),
        })
        .collect();
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bloom"),
        layout: &layout,
        entries: &entries,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("bloom"),
        layout: Some(
            &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("bloom"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            }),
        ),
        module: &module(pyreal_engine::renderer::source::bloom()),
        entry_point: Some("down_first"),
        compilation_options: Default::default(),
        cache: None,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("leaves"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &hdr,
                depth_slice: None,
                resolve_target: None,
                ops: Default::default(),
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&draw);
        pass.draw(0..3, 0..1);
    }
    {
        let mut pass = enc.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(SIDE / 16, SIDE / 16, 1);
    }
    gpu.queue.submit([enc.finish()]);
    let texels = pyreal_engine::read_texture(gpu, &out, 8);
    texels
        .as_chunks::<2>()
        .0
        .chunks(4)
        .map(|t| half(u16::from_le_bytes(t[0])))
        .fold(0.0, f32::max)
}

/// A positive half float's value.
fn half(bits: u16) -> f32 {
    f32::from_bits((u32::from(bits & 0x7FFF) << 13) + (112 << 23)) * f32::from(u8::from(bits != 0))
}

/// The sky past a leaf's edge is dimmed as the open sky is, whichever pixels the leaves cover: the
/// jitter moves them from one to the next, and a sky that glowed there undimmed would flash.
#[test]
fn the_sky_between_leaves_does_not_glow() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    for first in 0..2 {
        let most = most_bloom(&gpu, first);
        assert!(most < 1e-3, "leaves from column {first}: {most} glows");
    }
}
