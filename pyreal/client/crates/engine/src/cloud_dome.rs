//! The clouds' dome, how the clouds are drawn whenever Cloud Detail is on: the clouds' march
//! ([`crate::clouds`]) laid into a picture of the whole sky over the eye, a slice of it a frame, and
//! each frame's clouds read from it. The march then costs the same whatever the frame's size and
//! however much sky shows, and a frame's own cost is two looks into the dome a pixel of sky.
//! `dome=1536/32` in diagnose.txt sets its texels a side and the frames it is laid over.
//!
//! Three pictures: two shown, the newer taking over from the older while the third is laid. Each
//! is read where its clouds have since drifted to, so they move between builds, and each is laid
//! over what the one before holds of the same clouds, which smooths the march's grain as its
//! history does. Lightning is too quick for the dome and is laid on as the frame reads it
//! (`cloud_dome.wgsl`).

use glam::{DVec2, Vec2, Vec4};

use crate::gpu::Gpu;

/// The dome's texels a side: the zenith at its middle, the horizon round its rim.
pub const SIZE: u32 = 1024;
/// The frames a picture is laid over.
pub const SLICES: u32 = 16;
/// The frames a picture is laid over afresh: after the eye jumps or the clouds were not drawn a
/// while, and a window's first. A still's first is laid whole in its frame.
pub const FRESH_SLICES: u32 = 8;
/// How many times the march's steps a texel takes, and how many when the dome is laid afresh with
/// nothing before it to smooth it: the closed sheet's thin base shows the steps as rings otherwise.
pub const MORE: f32 = 2.0;
pub const MORE_AFRESH: f32 = 4.0;
/// How many times more under an ambience's winding sheet, which keeps little of the build before.
pub const MORE_WOUND: f32 = 3.0;
/// The most of a picture that is what the one before it held: the first after a fresh start keep
/// less, so each build so far weighs alike. An ambience's winding sheet keeps less, since it winds
/// faster near its eye than a picture can be turned to follow.
pub const KEPT: f32 = 0.8;
pub const KEPT_WOUND: f32 = 0.4;
/// How far the eye may jump between frames, metres, before the dome is laid afresh.
pub const JUMP: f32 = 300.0;
/// The seconds of the game's clock between frames past which it is laid afresh, and past which
/// the pictures held are too old to show meanwhile.
pub const PAUSE: f64 = 1.0;
pub const STALE: f64 = 60.0;
/// The highest line in view, radians above the horizon, under which no sky shows and nothing is
/// laid.
pub const NO_SKY: f32 = -0.05;
/// The constants' bytes (`cloud_dome.wgsl`'s `Dome`).
const PARAMS: u64 = 96;
/// How brightly a picture's clouds take a strike's light, kept beside it.
const RELIEF_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Where the clouds stood when a picture was laid.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Laid {
    /// The broken clouds' and the sheet's place over the eye, metres within their period.
    deck: DVec2,
    sheet: DVec2,
    /// The eye, in the world.
    eye: Vec2,
    /// How far an ambience's sheet had turned, radians.
    turned: f32,
}

impl Laid {
    /// Halfway between two.
    fn between(self, other: Self, period: DVec2) -> Self {
        Self {
            deck: self.deck + 0.5 * wrapped(other.deck - self.deck, period),
            sheet: self.sheet + 0.5 * wrapped(other.sheet - self.sheet, period),
            eye: self.eye.midpoint(other.eye),
            turned: self.turned + 0.5 * turn(other.turned - self.turned),
        }
    }
}

/// `d` brought within half of `period` of nothing, each way.
fn wrapped(d: DVec2, period: DVec2) -> DVec2 {
    let one = |d: f64, p: f64| {
        if p <= 0.0 {
            return d;
        }
        let w = d.rem_euclid(p);
        if w > 0.5 * p {
            w - p
        } else {
            w
        }
    };
    DVec2::new(one(d.x, period.x), one(d.y, period.y))
}

/// An angle brought within half a turn of nothing.
fn turn(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

/// The dome's WGSL: the clouds' module with the dome's passes after it.
#[must_use]
pub fn source() -> String {
    format!(
        "{}\n{}",
        crate::renderer::source::clouds(),
        include_str!("shaders/cloud_dome.wgsl")
    )
}

/// The dome's pictures, passes and where it is in laying them.
#[derive(Debug)]
pub struct CloudDome {
    build: wgpu::ComputePipeline,
    show: wgpu::ComputePipeline,
    /// By the older and the newer picture read; the third is the one written.
    groups: [[wgpu::BindGroup; 3]; 3],
    params: wgpu::Buffer,
    /// The pictures, and beside each how brightly its clouds take a strike's light.
    _maps: [wgpu::Texture; 3],
    _reliefs: [wgpu::Texture; 3],
    /// The pictures' texels a side, and the frames each is laid over.
    size: u32,
    slices: u32,
    laid: [Laid; 3],
    /// Whether each holds clouds fit to show.
    shown: [bool; 3],
    /// Where the clouds stood at the first slice of the picture being laid.
    begun: Laid,
    /// Whether the picture being laid is a fresh one, and over how many frames.
    fresh: Option<u32>,
    older: usize,
    newer: usize,
    building: usize,
    /// The rows of it laid so far, and the builds finished.
    row: u32,
    builds: u32,
    /// The builds laid since it was last laid afresh.
    settled: u32,
    /// The last frame's clock, none before the first, and whether it came a pause after its own.
    clock: Option<f64>,
    paused: bool,
    /// Whether the first picture is laid over frames, as a window's is: the sky starts with no
    /// clouds and they fade in. A still's is laid whole in its first frame.
    pub over_frames: bool,
}

/// Whether a frame begins a fresh picture, and then whether the pictures held are dropped and the
/// frames it is laid over. `gap` is the clock's seconds since the last frame, none at the first;
/// `lapse` is whether that frame came a pause after its own; `window` is none for a still, and
/// for a window whether a fresh picture is being laid.
fn afresh(
    gap: Option<f64>,
    jumped: bool,
    lapse: bool,
    window: Option<bool>,
) -> Option<(bool, u32)> {
    let first = gap.is_none();
    let paused = gap.is_some_and(|g| g > PAUSE);
    let stale = gap.is_some_and(|g| g > STALE);
    // Whole in its frame: a still's first, and each frame of its time-lapse, a pause apart.
    let alone = window.is_none() && (first || (paused && lapse));
    // A window's fresh picture goes on through a run of long frames.
    if window == Some(true) && paused && lapse && !jumped && !stale {
        return None;
    }
    (first || jumped || paused).then_some((
        first || jumped || alone || stale,
        if alone { 1 } else { FRESH_SLICES },
    ))
}

impl CloudDome {
    /// The pictures, `size` texels a side and each laid over `slices` frames (0: [`SIZE`] and
    /// [`SLICES`]), and the passes: the frame's group first, the clouds' second, the material
    /// table's third.
    #[must_use]
    pub fn new(
        gpu: &Gpu,
        (size, slices): (u32, u32),
        frame_layout: &wgpu::BindGroupLayout,
        clouds_layout: &wgpu::BindGroupLayout,
        materials_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        use wgpu::ShaderStages as S;
        let device = &gpu.device;
        let size = if size == 0 {
            SIZE
        } else {
            size.clamp(64, 4096)
        }
        .next_multiple_of(8);
        let slices = if slices == 0 {
            SLICES
        } else {
            slices.min(size / 8)
        };
        let picture = || wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: S::COMPUTE,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cloud dome"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(PARAMS),
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: crate::clouds::FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
                entry(2, picture()),
                entry(3, picture()),
                entry(
                    4,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    5,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: RELIEF_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
                entry(6, picture()),
                entry(7, picture()),
            ],
        });
        let texture = |format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("cloud dome"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let maps: [wgpu::Texture; 3] = std::array::from_fn(|_| texture(crate::clouds::FORMAT));
        let reliefs: [wgpu::Texture; 3] = std::array::from_fn(|_| texture(RELIEF_FORMAT));
        let views: [wgpu::TextureView; 3] =
            std::array::from_fn(|k| maps[k].create_view(&Default::default()));
        let relief_views: [wgpu::TextureView; 3] =
            std::array::from_fn(|k| reliefs[k].create_view(&Default::default()));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cloud dome"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cloud dome"),
            size: PARAMS,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let groups: [[wgpu::BindGroup; 3]; 3] = std::array::from_fn(|old| {
            std::array::from_fn(|new| {
                let out = (0..3).find(|k| *k != old && *k != new).unwrap_or(0);
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("cloud dome"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: params.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&views[out]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&views[old]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&views[new]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(&sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&relief_views[out]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(&relief_views[old]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::TextureView(&relief_views[new]),
                        },
                    ],
                })
            })
        });
        let module = gpu.shader("cloud dome", &source());
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cloud dome"),
            bind_group_layouts: &[
                Some(frame_layout),
                Some(clouds_layout),
                Some(materials_layout),
                Some(&layout),
            ],
            immediate_size: 0,
        });
        let pipeline = |entry: &str| {
            gpu.compute_pipeline(wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self {
            build: pipeline("dome_build"),
            show: pipeline("dome_show"),
            groups,
            params,
            _maps: maps,
            _reliefs: reliefs,
            size,
            slices,
            laid: [Laid::default(); 3],
            shown: [false; 3],
            begun: Laid::default(),
            fresh: None,
            older: 0,
            newer: 0,
            building: 1,
            row: 0,
            builds: 0,
            settled: 0,
            clock: None,
            paused: false,
            over_frames: false,
        }
    }

    /// Lays this frame's slice, unless no `sky` shows, and writes the frame's clouds, `groups`
    /// workgroups each way, into the clouds' marched picture. The frame's, the clouds' and the
    /// material table's groups are set. `rows` are the clouds' ([`crate::clouds::rows`]); the eye is
    /// in render space, with that space's origin in the world.
    pub fn encode(
        &mut self,
        gpu: &Gpu,
        pass: &mut wgpu::ComputePass<'_>,
        rows: &[Vec4; crate::clouds::ROWS],
        (eye, world_origin, sky): (Vec2, Vec2, bool),
        clock: f64,
        groups: (u32, u32),
    ) {
        if !sky {
            // The frame's picture is cleared; the clock stands, so the dome is laid afresh after.
            pass.set_pipeline(&self.show);
            pass.set_bind_group(3, &self.groups[self.older][self.newer], &[]);
            pass.dispatch_workgroups(groups.0, groups.1, 1);
            return;
        }
        let period = DVec2::new(
            1.0 / f64::from(rows[1].y).abs().max(1e-9),
            1.0 / f64::from(rows[1].w).abs().max(1e-9),
        );
        let over = eye.as_dvec2();
        let now = Laid {
            deck: over + rows[2].truncate().truncate().as_dvec2(),
            sheet: over + rows[11].truncate().truncate().as_dvec2(),
            eye: eye + world_origin,
            turned: rows[12].z,
        };
        let gap = self.clock.map(|c| (clock - c).abs());
        let jumped = now.eye.distance(self.laid[self.newer].eye) > JUMP;
        self.clock = Some(clock);
        let window = self.over_frames.then_some(self.fresh.is_some());
        let begins = afresh(gap, jumped, self.paused, window);
        self.paused = gap.is_some_and(|g| g > PAUSE);
        if let Some((dropped, frames)) = begins {
            // Afresh, the newest held shown meanwhile if it is still fit to show.
            if dropped {
                self.shown = [false; 3];
                self.laid = [now; 3];
            }
            self.older = self.newer;
            self.building = usize::from(self.newer == 0);
            self.row = 0;
            self.fresh = Some(frames);
        }
        let (size, b) = (self.size, self.building);
        let frames = self.fresh.unwrap_or(self.slices);
        let slice = size.div_ceil(frames).next_multiple_of(8);
        if self.row == 0 {
            self.begun = now;
        }
        let (first, count) = (self.row, slice.min(size - self.row));
        let done = first + count >= size;
        // Laid whole, it is read in its own frame, where it stands now.
        let whole = done && self.fresh == Some(1);
        if whole {
            self.laid[b] = now;
        }
        let since = |k: usize| {
            let l = self.laid[k];
            (
                wrapped(now.deck - l.deck, period).as_vec2(),
                wrapped(now.sheet - l.sheet, period).as_vec2(),
                now.eye - l.eye,
                turn(now.turned - l.turned),
            )
        };
        let (read_old, read_new) = if whole {
            (self.older, b)
        } else {
            (self.older, self.newer)
        };
        let (old, new) = (since(read_old), since(read_new));
        let own = rows[11].z.clamp(0.0, 1.0);
        #[allow(clippy::cast_precision_loss)]
        let (fade, kept) = if whole {
            (1.0, 0.0)
        } else if self.fresh.is_some() || !self.shown[self.newer] {
            ((first + count) as f32 / size as f32, 0.0)
        } else {
            let most = KEPT + (KEPT_WOUND - KEPT) * own;
            (
                (first + count) as f32 / size as f32,
                (self.settled as f32 / (self.settled as f32 + 1.0)).min(most),
            )
        };
        let more = if self.fresh.is_some() {
            MORE_AFRESH
        } else {
            MORE
        } * (1.0 + (MORE_WOUND - 1.0) * own);
        let weight = |k: usize| if self.shown[k] { 1.0 } else { 0.0 };
        #[allow(clippy::cast_precision_loss)]
        let words: [f32; 24] = [
            first as f32,
            self.builds as f32,
            size as f32,
            more,
            old.0.x,
            old.0.y,
            new.0.x,
            new.0.y,
            old.1.x,
            old.1.y,
            new.1.x,
            new.1.y,
            old.2.x,
            old.2.y,
            new.2.x,
            new.2.y,
            old.3,
            new.3,
            fade,
            kept,
            weight(read_old),
            if whole { 1.0 } else { weight(read_new) },
            0.0,
            0.0,
        ];
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        gpu.queue.write_buffer(&self.params, 0, &bytes);
        // The slice, written through the group whose third picture is the one being laid: the two
        // shown, the newer of which it is laid over.
        pass.set_pipeline(&self.build);
        pass.set_bind_group(3, &self.groups[self.older][self.newer], &[]);
        pass.dispatch_workgroups(size.div_ceil(8), count.div_ceil(8), 1);
        self.row += count;
        pass.set_pipeline(&self.show);
        pass.set_bind_group(3, &self.groups[read_old][read_new], &[]);
        pass.dispatch_workgroups(groups.0, groups.1, 1);
        if done {
            // Laid: it takes over from the newer, and the older is laid next. Laid whole, it is
            // shown alone at once.
            if !whole {
                self.laid[b] = self.begun.between(now, period);
            }
            self.shown[b] = true;
            let free = if self.older == self.newer {
                3 - self.newer - b
            } else {
                self.older
            };
            (self.older, self.newer, self.building) = if whole {
                (b, b, usize::from(b == 0))
            } else {
                (self.newer, b, free)
            };
            self.row = 0;
            self.builds = self.builds.wrapping_add(1);
            self.settled = if self.fresh.take().is_some() {
                1
            } else {
                self.settled.saturating_add(1)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drift_past_the_periods_end_reads_as_the_short_way_round() {
        let period = DVec2::new(1000.0, 400.0);
        let d = wrapped(DVec2::new(990.0, -390.0), period);
        assert!(
            (d.x + 10.0).abs() < 1e-9 && (d.y - 10.0).abs() < 1e-9,
            "{d}"
        );
        assert!((turn(6.2) + 0.083_185).abs() < 1e-4);
    }

    #[test]
    fn a_windows_first_picture_is_laid_over_frames_and_a_stills_whole() {
        assert_eq!(afresh(None, false, false, None), Some((true, 1)));
        assert_eq!(
            afresh(None, false, false, Some(false)),
            Some((true, FRESH_SLICES))
        );
        // The frames after it carry on with it.
        assert_eq!(afresh(Some(0.016), false, false, Some(true)), None);
        assert_eq!(afresh(Some(0.016), false, false, None), None);
    }

    #[test]
    fn a_time_lapse_is_whole_in_a_still_and_never_in_a_window() {
        // One pause: over frames, with what is held kept unless it is stale.
        assert_eq!(
            afresh(Some(5.0), false, false, None),
            Some((false, FRESH_SLICES))
        );
        assert_eq!(
            afresh(Some(300.0), false, false, None),
            Some((true, FRESH_SLICES))
        );
        // A pause after a pause: a still's is whole, a window's goes on with the one begun.
        assert_eq!(afresh(Some(5.0), false, true, None), Some((true, 1)));
        assert_eq!(afresh(Some(5.0), false, true, Some(true)), None);
        assert_eq!(
            afresh(Some(5.0), false, true, Some(false)),
            Some((false, FRESH_SLICES))
        );
        // A jump or a stale picture begins again all the same.
        assert_eq!(
            afresh(Some(5.0), true, true, Some(true)),
            Some((true, FRESH_SLICES))
        );
        assert_eq!(
            afresh(Some(300.0), false, true, Some(true)),
            Some((true, FRESH_SLICES))
        );
    }

    #[test]
    fn a_picture_is_marked_halfway_through_its_laying() {
        let period = DVec2::new(1000.0, 1000.0);
        let a = Laid {
            deck: DVec2::new(995.0, 10.0),
            eye: Vec2::new(0.0, 4.0),
            ..Laid::default()
        };
        let b = Laid {
            deck: DVec2::new(5.0, 20.0),
            eye: Vec2::new(2.0, 4.0),
            ..Laid::default()
        };
        let m = a.between(b, period);
        assert!((m.deck.x - 1000.0).abs() < 1e-9 && (m.deck.y - 15.0).abs() < 1e-9);
        assert_eq!(m.eye, Vec2::new(1.0, 4.0));
    }
}
