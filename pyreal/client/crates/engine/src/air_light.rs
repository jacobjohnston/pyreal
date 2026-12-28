//! God Rays without a froxel volume, at every level of the menu.
//!
//! [`crate::air`]'s fog thins with height by an exponential and its sunlight is the same all
//! along a view line, so the apply pass works both out for each pixel in closed form, with no
//! volume. A small picture, [`GATHER`] cells, is filled in compute each frame with what a pixel
//! cannot work out alone: the open sky streaking in from the sun on screen, and how much of the
//! sun reaches the air near the eye (a few compared taps of its cascades, jittered alike in every
//! cell), with each cell's distance so the apply pass can favour the cells at a pixel's own. Each
//! frame's picture keeps most of the one before, read where its view lines then showed, which
//! steadies what one frame's few samples leave rough. It reads [`crate::air::Air`]'s constants.

use crate::gpu::Gpu;

/// The gathered picture's cells across and down.
pub const GATHER: (u32, u32) = (320, 180);

/// The WGSL of the gathering compute and of the apply pass, after the shared files.
#[must_use]
pub fn sources() -> [&'static str; 2] {
    [
        include_str!("shaders/air_light_gather.wgsl"),
        include_str!("shaders/air_light.wgsl"),
    ]
}

/// The gathered picture, this frame's and the one before (they swap each frame), and the two
/// passes.
#[derive(Debug)]
pub struct LightAir {
    gathered: [wgpu::TextureView; 2],
    sampler: wgpu::Sampler,
    gather_layout: wgpu::BindGroupLayout,
    apply_layout: wgpu::BindGroupLayout,
    gather: wgpu::ComputePipeline,
    apply: wgpu::RenderPipeline,
}

impl LightAir {
    /// The passes, drawing into `hdr` targets with the frame's group (`frame_layout`) first.
    #[must_use]
    pub fn new(
        gpu: &Gpu,
        frame_layout: &wgpu::BindGroupLayout,
        common: &str,
        hdr: wgpu::TextureFormat,
    ) -> Self {
        use wgpu::ShaderStages as S;
        let device = &gpu.device;
        let gathered = [0, 1].map(|_| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("light air"),
                    size: wgpu::Extent3d {
                        width: GATHER.0,
                        height: GATHER.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::STORAGE_BINDING
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("light air"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let depth = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let gather_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light air gather"),
            entries: &[
                depth(0, S::COMPUTE),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                depth(2, S::COMPUTE),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                uniform(4, S::COMPUTE),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let apply_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light air apply"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: S::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: S::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                depth(2, S::FRAGMENT),
                uniform(3, S::FRAGMENT),
            ],
        });
        let [gather_src, apply_src] = sources();
        let gmodule = gpu.shader("light air gather", &format!("{common}\n{gather_src}"));
        let amodule = gpu.shader("light air apply", &format!("{common}\n{apply_src}"));
        let glayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("light air gather"),
            bind_group_layouts: &[Some(frame_layout), Some(&gather_layout)],
            immediate_size: 0,
        });
        let alayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("light air apply"),
            bind_group_layouts: &[Some(frame_layout), Some(&apply_layout)],
            immediate_size: 0,
        });
        let gather = gpu.compute_pipeline(wgpu::ComputePipelineDescriptor {
            label: Some("light air gather"),
            layout: Some(&glayout),
            module: &gmodule,
            entry_point: Some("gather"),
            compilation_options: Default::default(),
            cache: None,
        });
        // As the froxels' apply pass: what lies behind kept by the alpha, the air's light added.
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::SrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let apply = gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
            label: Some("light air apply"),
            layout: Some(&alayout),
            vertex: wgpu::VertexState {
                module: &amodule,
                entry_point: Some("vs_air_light"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &amodule,
                entry_point: Some("fs_air_light"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: hdr,
                    blend: Some(over),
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
            gathered,
            sampler,
            gather_layout,
            apply_layout,
            gather,
            apply,
        }
    }

    /// The small picture gathered, from the sun's cascades and the frame's `depth`, into the
    /// picture `turn` picks, over the other's.
    #[allow(clippy::too_many_arguments)]
    pub fn encode_gather(
        &self,
        gpu: &Gpu,
        pass: &mut wgpu::ComputePass<'_>,
        frame: &wgpu::BindGroup,
        shadow_atlas: &wgpu::TextureView,
        shadow_cmp: &wgpu::Sampler,
        depth: &wgpu::TextureView,
        params: &wgpu::Buffer,
        turn: u32,
    ) {
        let now = (turn & 1) as usize;
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light air gather"),
            layout: &self.gather_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(shadow_atlas),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(shadow_cmp),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.gathered[now]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&self.gathered[1 - now]),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        pass.set_pipeline(&self.gather);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &group, &[]);
        pass.dispatch_workgroups(GATHER.0.div_ceil(8), GATHER.1.div_ceil(8), 1);
    }

    /// The air laid over the lit picture, by each pixel's distance in `depth`, from the picture
    /// `turn` picked.
    pub fn encode_apply(
        &self,
        gpu: &Gpu,
        pass: &mut wgpu::RenderPass<'_>,
        frame: &wgpu::BindGroup,
        depth: &wgpu::TextureView,
        params: &wgpu::Buffer,
        turn: u32,
    ) {
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light air apply"),
            layout: &self.apply_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &self.gathered[(turn & 1) as usize],
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params.as_entire_binding(),
                },
            ],
        });
        pass.set_pipeline(&self.apply);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}
