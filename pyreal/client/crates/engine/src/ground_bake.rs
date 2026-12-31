//! Android: the ground baked round the camera, so the G-buffer reads it once a pixel.
//!
//! The ground's own shader (`fs_terrain`, renamed `terrain_full`) is run top-down and orthographic
//! over the ground's meshes into three toroidal clipmaps round the camera: 64 m at 32 texels a
//! metre, 256 m at 8 and 2048 m at 0.5. Each level is two pictures: the colour with the glow, and
//! the normal, roughness and bits as the G-buffer packs them. A frame bakes only the strips the
//! camera moved into, and the squares of ground placed since the last frame; the G-buffer's
//! `fs_terrain` then reads the finest level that holds the pixel, blending into the next over a
//! band. Each picture repeats, so a texel's place is its absolute world place modulo the level's
//! span, and render space's origin moving changes nothing baked.
//!
//! Measured on Adreno 750 (Legion Tab, 1280x800): the ground shader cost ~30 ms of a 74 ms frame
//! at the benchmark spot; drawn flat it cost under 4.
#![cfg(target_os = "android")]

use std::collections::BTreeSet;

use crate::gpu::Gpu;
use crate::materials::MaterialTable;
use crate::scene::Scene;

/// The colour and glow picture's format: the G-buffer albedo's.
pub const COLOUR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// The normal (octahedral, halved), roughness and bits picture's format.
pub const SURFACE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Each level: its span in metres, its texels a side, and how far the camera moves before it
/// follows, metres. The shader's bands (`WGSL`) are kept inside what these leave baked.
const LEVELS: [(f64, u32, f64); 3] = [(64.0, 2048, 1.0), (256.0, 2048, 4.0), (2048.0, 1024, 64.0)];

#[derive(Debug)]
struct Level {
    n: u32,
    /// Each picture's mip levels: the view to draw into, and the group reading the one above it
    /// (none for level 0), colour then surface.
    mips: [Vec<(wgpu::TextureView, Option<wgpu::BindGroup>)>; 2],
    /// Texels the camera moves before the level follows.
    snap: i64,
    /// Texels a metre.
    density: f64,
    colour_view: wgpu::TextureView,
    surface_view: wgpu::TextureView,
    /// The absolute texel the baked square starts at, once baked.
    start: Option<(i64, i64)>,
}

/// A piece to bake: its level, its texels in the picture, and its world square (absolute metres).
struct Piece {
    level: usize,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

#[derive(Debug)]
pub struct GroundBake {
    levels: Vec<Level>,
    /// The mip levels' pipelines, colour then surface.
    mip_pipelines: [wgpu::RenderPipeline; 2],
    /// The first of the six slots (colour and surface of each level, in order).
    pub first_slot: u32,
    frames: Vec<wgpu::Buffer>,
    /// The ground instances baked so far, to find the ground placed since: each with its mesh and
    /// about where it stands, since an instance's number goes to other ground once it is gone.
    seen: BTreeSet<(u32, u32, (i64, i64))>,
}

/// Runs of `[a, b)` cut where the picture repeats: each one's absolute start, its texel in the
/// picture and its length.
fn runs(a: i64, b: i64, n: i64) -> Vec<(i64, u32, u32)> {
    let mut out = Vec::new();
    let mut s = a;
    while s < b {
        let t = s.rem_euclid(n);
        let len = (n - t).min(b - s);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        out.push((s, t as u32, len as u32));
        s += len;
    }
    out
}

impl GroundBake {
    /// The pictures in six slots in a row of `materials`. `None` where there are no six in a row.
    #[must_use]
    pub fn new(gpu: &Gpu, materials: &mut MaterialTable) -> Option<Self> {
        let mut slots = Vec::new();
        for _ in 0..6 {
            slots.push(materials.reserve_texture().ok()?);
        }
        if slots.windows(2).any(|w| w[1] != w[0] + 1) {
            // The ground is drawn whole.
            for s in slots {
                materials.free_texture(s);
            }
            return None;
        }
        let mip_layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("ground bake mip"),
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
        let mip_module = gpu.shader("ground bake mip", MIP_WGSL);
        let mip_pipeline = |format: wgpu::TextureFormat| {
            let layout = gpu
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("ground bake mip"),
                    bind_group_layouts: &[Some(&mip_layout)],
                    immediate_size: 0,
                });
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("ground bake mip"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &mip_module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &mip_module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let mip_pipelines = [mip_pipeline(COLOUR), mip_pipeline(SURFACE)];
        let mut levels = Vec::new();
        for (k, &(span, n, snap_m)) in LEVELS.iter().enumerate() {
            let mips = n.ilog2() + 1;
            let make = |format, label| {
                gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: n,
                        height: n,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: mips,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            };
            let colour = make(COLOUR, "ground bake colour");
            let surface = make(SURFACE, "ground bake surface");
            let mip_views =
                |t: &wgpu::Texture| -> Vec<(wgpu::TextureView, Option<wgpu::BindGroup>)> {
                    let views: Vec<wgpu::TextureView> = (0..mips)
                        .map(|m| {
                            t.create_view(&wgpu::TextureViewDescriptor {
                                base_mip_level: m,
                                mip_level_count: Some(1),
                                ..Default::default()
                            })
                        })
                        .collect();
                    views
                        .iter()
                        .enumerate()
                        .map(|(m, v)| {
                            let group = (m > 0).then(|| {
                                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                                    label: Some("ground bake mip"),
                                    layout: &mip_layout,
                                    entries: &[wgpu::BindGroupEntry {
                                        binding: 0,
                                        resource: wgpu::BindingResource::TextureView(&views[m - 1]),
                                    }],
                                })
                            });
                            (v.clone(), group)
                        })
                        .collect()
                };
            let level_mips = [mip_views(&colour), mip_views(&surface)];
            let colour_view = level_mips[0][0].0.clone();
            let surface_view = level_mips[1][0].0.clone();
            let bytes = u64::from(n) * u64::from(n) * 4 * 4 / 3;
            materials.place_own_texture(slots[2 * k], colour, bytes);
            materials.place_own_texture(slots[2 * k + 1], surface, bytes);
            materials.pin_texture(slots[2 * k]);
            materials.pin_texture(slots[2 * k + 1]);
            let density = f64::from(n) / span;
            #[allow(clippy::cast_possible_truncation)]
            levels.push(Level {
                n,
                mips: level_mips,
                snap: ((snap_m * density).round() as i64).max(1),
                density,
                colour_view,
                surface_view,
                start: None,
            });
        }
        materials.set_bake_slots(slots[0]..slots[5] + 1);
        Some(Self {
            levels,
            mip_pipelines,
            first_slot: slots[0],
            frames: Vec::new(),
            seen: BTreeSet::new(),
        })
    }

    /// What to bake this frame for the camera at `cam` (absolute metres), with `placed` the
    /// squares of ground placed since the last frame (absolute metres).
    fn plan(&mut self, cam: (f64, f64), placed: &[(f64, f64, f64, f64)]) -> Vec<Piece> {
        let mut out = Vec::new();
        for (li, l) in self.levels.iter_mut().enumerate() {
            let n = i64::from(l.n);
            #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
            let want =
                |c: f64| ((c * l.density - n as f64 / 2.0) / l.snap as f64).floor() as i64 * l.snap;
            let start = (want(cam.0), want(cam.1));
            let mut rects: Vec<(i64, i64, i64, i64)> = Vec::new();
            // What was placed is in a level baked whole.
            let mut placed = placed;
            match l.start {
                Some(old) if (start.0 - old.0).abs() < n && (start.1 - old.1).abs() < n => {
                    if start.0 > old.0 {
                        rects.push((old.0 + n, start.1, start.0 + n, start.1 + n));
                    } else if start.0 < old.0 {
                        rects.push((start.0, start.1, old.0, start.1 + n));
                    }
                    if start.1 > old.1 {
                        rects.push((start.0, old.1 + n, start.0 + n, start.1 + n));
                    } else if start.1 < old.1 {
                        rects.push((start.0, start.1, start.0 + n, old.1));
                    }
                }
                _ => {
                    rects.push((start.0, start.1, start.0 + n, start.1 + n));
                    placed = &[];
                }
            }
            for &(x0, y0, x1, y1) in placed {
                #[allow(clippy::cast_possible_truncation)]
                let r = (
                    (x0 * l.density).floor() as i64,
                    (y0 * l.density).floor() as i64,
                    (x1 * l.density).ceil() as i64,
                    (y1 * l.density).ceil() as i64,
                );
                let c = (
                    r.0.max(start.0),
                    r.1.max(start.1),
                    r.2.min(start.0 + n),
                    r.3.min(start.1 + n),
                );
                if c.0 < c.2 && c.1 < c.3 {
                    rects.push(c);
                }
            }
            l.start = Some(start);
            for (x0, y0, x1, y1) in rects {
                for &(ax, tx, w) in &runs(x0, x1, n) {
                    for &(ay, ty, h) in &runs(y0, y1, n) {
                        #[allow(clippy::cast_precision_loss)]
                        out.push(Piece {
                            level: li,
                            x: tx,
                            y: ty,
                            w,
                            h,
                            x0: ax as f64 / l.density,
                            y0: ay as f64 / l.density,
                            x1: (ax + i64::from(w)) as f64 / l.density,
                            y1: (ay + i64::from(h)) as f64 / l.density,
                        });
                    }
                }
            }
        }
        out
    }

    /// Bakes what this frame needs into `enc`, before the frame's passes: `frame` is the frame's
    /// uniform bytes, each piece given its own copy looking straight down on its square.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        frame: &[u8],
        frame_group: &dyn Fn(&wgpu::Buffer) -> wgpu::BindGroup,
        scene_group: &wgpu::BindGroup,
        material_group: &wgpu::BindGroup,
        scene: &Scene,
        camera: glam::Vec3,
        origin: glam::Vec2,
    ) {
        let (ox, oy) = (f64::from(origin.x), f64::from(origin.y));
        // The ground placed since the last frame: its squares, baked again.
        let mut placed = Vec::new();
        let about = |i: u32| {
            let inst = scene.instance(i)?;
            let c = inst
                .transform
                .transform_point3(scene.mesh(inst.mesh)?.center);
            // To 8 metres, its edges off the land's own steps.
            #[allow(clippy::cast_possible_truncation)]
            let step = |v: f64| ((v + 1.3) / 8.0).floor() as i64;
            let at = (step(f64::from(c.x) + ox), step(f64::from(c.y) + oy));
            Some((i, inst.mesh.0, at))
        };
        let ground = scene.ground().iter();
        let now: BTreeSet<_> = ground.filter_map(|g| about(g.instance)).collect();
        if now != self.seen {
            for &(i, ..) in now.difference(&self.seen) {
                let Some(inst) = scene.instance(i) else {
                    continue;
                };
                let Some(m) = scene.mesh(inst.mesh) else {
                    continue;
                };
                let c = inst.transform.transform_point3(m.center);
                let r = f64::from(m.radius);
                placed.push((
                    f64::from(c.x) + ox - r,
                    f64::from(c.y) + oy - r,
                    f64::from(c.x) + ox + r,
                    f64::from(c.y) + oy + r,
                ));
            }
            self.seen = now;
        }
        let cam = (f64::from(camera.x) + ox, f64::from(camera.y) + oy);
        let pieces = self.plan(cam, &placed);
        if pieces.is_empty() || scene.ground().is_empty() {
            return;
        }
        while self.frames.len() < pieces.len() {
            self.frames
                .push(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("ground bake frame"),
                    size: frame.len() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
        }
        for (i, p) in pieces.iter().enumerate() {
            let l = &self.levels[p.level];
            #[allow(clippy::cast_possible_truncation)]
            let (x0, y0, x1, y1) = (
                (p.x0 - ox) as f32,
                (p.y0 - oy) as f32,
                (p.x1 - ox) as f32,
                (p.y1 - oy) as f32,
            );
            // Straight down on the square: x0..x1 across the viewport, y0 at its top row.
            let m = glam::Mat4::from_cols(
                glam::Vec4::new(2.0 / (x1 - x0), 0.0, 0.0, 0.0),
                glam::Vec4::new(0.0, -2.0 / (y1 - y0), 0.0, 0.0),
                glam::Vec4::ZERO,
                glam::Vec4::new(
                    -1.0 - 2.0 * x0 / (x1 - x0),
                    1.0 + 2.0 * y0 / (y1 - y0),
                    0.5,
                    1.0,
                ),
            );
            let mut bytes = frame.to_vec();
            let cols: Vec<u8> = m
                .to_cols_array()
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            bytes[..64].copy_from_slice(&cols);
            bytes[64..128].copy_from_slice(&cols);
            gpu.queue.write_buffer(&self.frames[i], 0, &bytes);
            let group = frame_group(&self.frames[i]);
            let attach = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ground bake"),
                color_attachments: &[attach(&l.colour_view), attach(&l.surface_view)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            #[allow(clippy::cast_precision_loss)]
            pass.set_viewport(p.x as f32, p.y as f32, p.w as f32, p.h as f32, 0.0, 1.0);
            pass.set_scissor_rect(p.x, p.y, p.w, p.h);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.set_bind_group(1, scene_group, &[]);
            pass.set_bind_group(2, material_group, &[]);
            pass.set_vertex_buffer(0, scene.vertices.buffer.slice(..));
            pass.set_index_buffer(scene.indices.buffer.slice(..), wgpu::IndexFormat::Uint32);
            for g in scene.ground() {
                pass.draw_indexed(
                    g.first_index..g.first_index + g.index_count,
                    0,
                    g.instance..g.instance + 1,
                );
            }
        }
        // Each level baked into this frame: its mips again from the top.
        let mut touched = [false; 3];
        for p in &pieces {
            touched[p.level] = true;
        }
        for (l, _) in self.levels.iter().zip(touched).filter(|(_, t)| *t) {
            for (pick, pipeline) in self.mip_pipelines.iter().enumerate() {
                for (view, group) in l.mips[pick].iter().skip(1) {
                    let Some(group) = group else { continue };
                    let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("ground bake mip"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, group, &[]);
                    pass.draw(0..3, 0..1);
                }
            }
        }
    }
}

/// A mip level from the one above it: each texel the mean of its four.
const MIP_WGSL: &str = r#"
@group(0) @binding(0) var above: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let t = vec2<i32>(at.xy) * 2;
    return 0.25 * (textureLoad(above, t, 0) + textureLoad(above, t + vec2<i32>(1, 0), 0)
        + textureLoad(above, t + vec2<i32>(0, 1), 0) + textureLoad(above, t + vec2<i32>(1, 1), 0));
}
"#;

/// The shader's side, put into the G-buffer's source: the ground's shader renamed
/// `terrain_full`, the bake's own stages, and an `fs_terrain` that reads the levels.
pub const WGSL: &str = r#"
// Android: the ground baked round the camera (ground_bake.rs).
struct TerrainBake {
    @location(0) colour: vec4<f32>,
    @location(1) surface: vec4<f32>,
}

@vertex
fn vs_terrain_bake(v: VsIn, @builtin(instance_index) i: u32) -> VsOut {
    let inst = instances[i];
    let world = xform(inst.m0, inst.m1, inst.m2, v.position);
    var out: VsOut;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.normal = normalize(xform_dir(inst.m0, inst.m1, inst.m2, oct_decode(v.normal)));
    out.uv = v.uv;
    out.cur = out.clip;
    out.prev = out.clip;
    out.material = 0u;
    out.extra = v.extra | (((v.extra2 >> WEAR_SHIFT) & 3u) << WEAR_HELD);
    out.cell = inst.cell & 0xFFFFFFu;
    out.fade = 0u;
    out.object = inst.object + 1u;
    out.ax = normalize(vec3<f32>(inst.m0.x, inst.m1.x, inst.m2.x));
    out.ay = normalize(vec3<f32>(inst.m0.y, inst.m1.y, inst.m2.y));
    out.border = 1.0;
    out.local = v.position;
    out.shade = f32(v.extra2 & 255u) / 255.0;
    return out;
}

@fragment
fn fs_terrain_bake(in: VsOut) -> TerrainBake {
    let g = terrain_full(in);
    var o: TerrainBake;
    o.colour = vec4<f32>(g.albedo.rgb, g.material.z);
    o.surface = vec4<f32>(g.normal * 0.5 + 0.5, g.material.x, g.material.w);
    return o;
}

struct Baked {
    colour: vec4<f32>,
    surface: vec4<f32>,
    bits: f32,
}

// Level `slot` (its colour; its surface the next slot) of `span` metres and `n` texels a side, at
// render-space `p`, with `k` render space's origin block and `gx`/`gy` the place's derivatives.
fn bake_read(slot: u32, span: f32, n: f32, p: vec2<f32>, k: vec2<f32>, gx: vec2<f32>, gy: vec2<f32>) -> Baked {
    let uv = fract(fract(k * (192.0 / span)) + p / span);
    var o: Baked;
    o.colour = textureSampleGrad(textures[slot], samp_repeat, uv, gx / span, gy / span);
    o.surface = textureSampleGrad(textures[slot + 1u], samp_repeat, uv, gx / span, gy / span);
    let t = vec2<i32>(min(floor(uv * n), vec2<f32>(n - 1.0)));
    o.bits = textureLoad(textures[slot + 1u], t, 0).a;
    return o;
}

fn bake_mix(a: Baked, b: Baked, t: f32) -> Baked {
    var o: Baked;
    o.colour = mix(a.colour, b.colour, t);
    o.surface = mix(a.surface, b.surface, t);
    o.bits = select(a.bits, b.bits, t > 0.5);
    return o;
}

@fragment
fn fs_terrain(in: VsOut) -> GOut {
    let first = bitcast<u32>(frame.mip.y);
    let gx = dpdx(in.world.xy);
    let gy = dpdy(in.world.xy);
    if (first == 0u) {
        return terrain_full(in);
    }
    if (frame.switches.y != 0u && inside_a_room(cells[in.extra], in.world)) {
        discard;
    }
    let k = vec2<f32>(origin_block());
    let p = in.world.xy;
    let d = abs(p - frame.camera.xy);
    let r = max(d.x, d.y);
    var o = bake_read(first + 4u, 2048.0, 1024.0, p, k, gx, gy);
    if (r < 120.0) {
        o = bake_mix(o, bake_read(first + 2u, 256.0, 2048.0, p, k, gx, gy), 1.0 - smoothstep(112.0, 120.0, r));
    }
    if (r < 30.0) {
        o = bake_mix(o, bake_read(first, 64.0, 2048.0, p, k, gx, gy), 1.0 - smoothstep(26.0, 30.0, r));
    }
    var g: GOut;
    g.albedo = vec4<f32>(o.colour.rgb, 1.0);
    g.normal = o.surface.xy * 2.0 - 1.0;
    g.material = vec4<f32>(o.surface.z, 0.0, o.colour.a, o.bits);
    g.motion = motion(in.cur, in.prev);
    g.id = in.material;
    g.object = 0u;
    return g;
}
"#;

/// `src` (the G-buffer's source) with the bake's side: the ground's shader renamed and [`WGSL`]
/// after it. Unchanged where the ground's shader is not found.
#[must_use]
pub fn with_bake(src: &str) -> String {
    const ENTRY: &str = "@fragment\nfn fs_terrain(in: VsOut) -> GOut {";
    if !src.contains(ENTRY) {
        return src.to_owned();
    }
    src.replace(ENTRY, "fn terrain_full(in: VsOut) -> GOut {") + WGSL
}
