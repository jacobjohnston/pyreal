//! A storm's lightning in the sky: each strike's place in the clouds, its light, and its bolts.
//!
//! A strike starts at one point in the clouds, some way off ([`Strike::origin`]), and everything
//! it does comes from there ([`strike`], worked out from the clock alone):
//! - the clouds glow most round that point (`clouds.wgsl`), and the sky and the land light up;
//! - its bolts branch out from it ([`Channels::grow`]): a ground strike's run down to the land under
//!   it, with short feelers along the clouds' base; a cloud strike's spread along the base alone,
//!   dim through the cloud;
//! - its thunder comes as long after it as sound takes from there ([`Strike::thunder`]).
//!
//! `sky_bolts.wgsl` draws the bolts into the lit picture before the rain, behind whatever stands
//! nearer than they do.

use crate::gpu::Gpu;
use glam::{Vec2, Vec3};
use pyreal_primitives::num::math::{cosf, expf, sinf};

/// The clock is cut into stretches this long, seconds, one strike somewhere in each.
const EVERY: f64 = 28.0;
/// How long a strike lights the sky, seconds.
pub const LASTS: f32 = 0.8;
/// How near and how far off strikes start, metres along the ground.
pub const REACH: (f32, f32) = (1100.0, 3800.0);
/// The share of strikes that come down to the land; the rest stay in the clouds.
const GROUND: f32 = 0.6;
/// How much of a ground strike's light a cloud strike gives.
const IN_CLOUD: f32 = 0.6;
/// How fast its thunder comes, metres a second.
const SOUND: f32 = 343.0;
/// The peals of thunder there are.
pub const PEALS: u32 = 6;

/// A strike of lightning as it stands at a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strike {
    /// Its number, one after another, and what its shape is grown from.
    pub number: u64,
    pub seed: u32,
    /// Seconds since it struck.
    pub age: f32,
    /// How bright it is now, 0 to 1.
    pub flash: f32,
    /// Where in the clouds it starts, metres east and north of the eye.
    pub origin: Vec2,
    /// Whether it comes down to the land.
    pub ground: bool,
}

/// A strike's thunder: which peal, how loud (0 to 1), and how long after the strike, seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thunder {
    pub peal: u32,
    pub volume: f32,
    pub delay: f32,
}

/// A small generator, so a strike is the same each time it is worked out.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut h = self.0;
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        #[allow(clippy::cast_precision_loss)] // 24 bits
        let v = (h >> 40) as f32 / 16_777_216.0;
        v
    }

    fn signed(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }

    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

/// How bright a strike seeded `seed` is `age` seconds in, 0 to 1: a hard first flash and one or two
/// fainter ones after it, over a glow that dies away.
#[must_use]
pub fn flicker(age: f32, seed: u32) -> f32 {
    if !(0.0..LASTS).contains(&age) {
        return 0.0;
    }
    let mut rng = Rng(u64::from(seed) ^ 0x000F_11C6);
    let mut light = 0.22 * expf(-age / 0.25);
    let mut at = 0.0;
    let mut peak = 0.78;
    for _ in 0..if rng.next() < 0.5 { 2 } else { 3 } {
        if age >= at {
            light += peak * expf(-(age - at) / 0.085);
        }
        at += rng.between(0.11, 0.2);
        peak *= rng.between(0.5, 0.85);
    }
    light.min(1.0) * (1.0 - age / LASTS)
}

/// The strike lighting the sky at `clock` seconds, if any: one somewhere in every twenty-eight.
#[must_use]
pub fn strike(clock: f64) -> Option<Strike> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let number = (clock / EVERY).floor().max(0.0) as u64;
    let mut rng = Rng(number.wrapping_mul(0xA24B_AED4_963E_E407));
    let at = f64::from(rng.between(4.0, 24.0));
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let age = (clock - number as f64 * EVERY - at) as f32;
    if !(0.0..LASTS).contains(&age) {
        return None;
    }
    let strength = rng.between(0.7, 1.0);
    let heading = rng.next() * std::f32::consts::TAU;
    let off = rng.between(REACH.0, REACH.1);
    let ground = rng.next() < GROUND;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 24 bits
    let seed = (rng.next() * 16_777_216.0) as u32;
    Some(Strike {
        number,
        seed,
        age,
        flash: flicker(age, seed) * strength * if ground { 1.0 } else { IN_CLOUD },
        origin: Vec2::new(cosf(heading), sinf(heading)) * off,
        ground,
    })
}

impl Strike {
    /// Its thunder: later and quieter the farther off it starts, and quieter from inside the clouds.
    #[must_use]
    pub fn thunder(&self) -> Thunder {
        let off = self.origin.length();
        let near = 1.0 - ((off - REACH.0) / (REACH.1 - REACH.0)).clamp(0.0, 1.0);
        Thunder {
            peal: self.seed % PEALS,
            volume: (0.45 + 0.55 * near) * if self.ground { 1.0 } else { 0.7 },
            delay: off / SOUND,
        }
    }
}

/// The most pieces a strike's channels are drawn with.
pub const PIECES: usize = 640;
/// How far each halving of a channel throws its middle aside, over the piece's length.
const KICK: f32 = 0.17;
/// A channel's brightness inside the cloud, against below it.
const VEILED: f32 = 0.3;

/// One piece of a channel: its ends (metres east and north of the strike's origin, and how high
/// between the land, 0, and the clouds' base, 1), and how bright it is, which its width follows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub a: Vec3,
    pub b: Vec3,
    pub share: f32,
}

/// A strike's channels, from its origin out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Channels {
    pub pieces: Vec<Piece>,
    /// Where the first channel meets the land, metres east and north of the strike's origin.
    pub foot: Vec2,
}

impl Channels {
    /// The channels of a strike seeded `seed` in clouds whose base is `base` metres up.
    #[must_use]
    pub fn grow(seed: u32, ground: bool, base: f32) -> Self {
        let mut rng = Rng(u64::from(seed) ^ 0x05EE_DB01);
        let mut out = Self::default();
        // Worked out in metres up from the land, and brought to shares of the base's height last.
        let from = Vec3::new(0.0, 0.0, base * 1.04);
        let spread = rng.next() * std::f32::consts::TAU;
        if ground {
            let lean = Vec2::new(cosf(spread), sinf(spread)) * base * rng.between(0.05, 0.4);
            out.foot = lean;
            out.channel(&mut rng, from, lean.extend(0.0), 1.0, 6, 0);
        }
        let feelers = if ground { 3 } else { 6 };
        for k in 0..feelers {
            #[allow(clippy::cast_precision_loss)] // a few
            let turn =
                spread + (k as f32 + 0.35 * rng.signed()) / feelers as f32 * std::f32::consts::TAU;
            let len = base
                * if ground {
                    rng.between(0.12, 0.4)
                } else {
                    rng.between(0.5, 1.3)
                };
            let to = Vec3::new(
                cosf(turn) * len,
                sinf(turn) * len,
                from.z
                    - base
                        * if ground {
                            rng.between(0.12, 0.4)
                        } else {
                            rng.between(0.02, 0.2)
                        },
            );
            let share = if ground { 0.35 } else { 0.7 };
            out.channel(&mut rng, from, to, share, 5, 1);
        }
        for p in &mut out.pieces {
            // What lies in the cloud shows dimly through it, in patches.
            let up = (p.a.z + p.b.z) * 0.5 / base;
            let patch = 0.6 + 0.4 * sinf(p.a.x * 0.011 + p.a.y * 0.007 + spread * 5.0);
            let deep = ((up - 0.9) / 0.1).clamp(0.0, 1.0);
            p.share *= 1.0 + (VEILED * patch - 1.0) * deep;
            p.a.z /= base;
            p.b.z /= base;
        }
        out
    }

    /// A channel from `a` to `b`, halved `splits` times with each middle thrown aside, and the
    /// branches off it, `depth` branchings from the first.
    fn channel(&mut self, rng: &mut Rng, a: Vec3, b: Vec3, share: f32, splits: u32, depth: u32) {
        let mut path = vec![a, b];
        for _ in 0..splits {
            let mut next = Vec::with_capacity(path.len() * 2);
            for w in path.windows(2) {
                let len = w[0].distance(w[1]);
                let aside = Vec3::new(rng.signed(), rng.signed(), 0.5 * rng.signed());
                next.push(w[0]);
                next.push((w[0] + w[1]) * 0.5 + aside * len * KICK);
            }
            next.push(b);
            path = next;
        }
        #[allow(clippy::cast_precision_loss)] // a few dozen joints
        let n = (path.len() - 1) as f32;
        for (k, w) in path.windows(2).enumerate() {
            if self.pieces.len() == PIECES {
                return;
            }
            #[allow(clippy::cast_precision_loss)]
            let along = k as f32 / n;
            // A branch dies away toward its end; the first channel reaches the land whole.
            let left = if depth == 0 { 1.0 } else { 1.0 - along };
            self.pieces.push(Piece {
                a: w[0],
                b: w[1],
                share: share * left,
            });
        }
        if depth >= 2 {
            return;
        }
        let whole = a.distance(b);
        for k in 1..path.len() - 1 {
            #[allow(clippy::cast_precision_loss)]
            let along = k as f32 / n;
            if along > 0.8 || rng.next() > if depth == 0 { 0.16 } else { 0.1 } {
                continue;
            }
            // Out to one side, on the way its channel runs.
            let way = (path[k + 1] - path[k - 1]).normalize_or(Vec3::NEG_Z);
            let side = Vec3::new(rng.signed(), rng.signed(), 0.3 * rng.signed());
            let to = path[k]
                + (way + side * 0.9).normalize_or(way)
                    * whole
                    * (1.0 - along)
                    * rng.between(0.2, 0.5);
            self.channel(rng, path[k], to, share * 0.45, splits - 2, depth + 1);
        }
    }

    /// As the shader reads them.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        self.pieces
            .iter()
            .flat_map(|p| {
                p.a.extend(p.share)
                    .to_array()
                    .into_iter()
                    .chain(p.b.extend(0.0).to_array())
            })
            .flat_map(f32::to_le_bytes)
            .collect()
    }
}

/// The bolts' shader, after the frame's.
pub(crate) const WGSL: &str = include_str!("shaders/sky_bolts.wgsl");

/// What draws a strike's bolts, and the channels it last drew.
#[derive(Debug)]
pub struct SkyBolts {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    strike: wgpu::Buffer,
    pieces: wgpu::Buffer,
    /// The strike whose channels `pieces` holds, how many, and where they meet the land.
    grown: Option<(u64, u32, Vec2)>,
}

impl SkyBolts {
    /// The pass, drawing into `targets` behind what `depth` holds nearer, the frame's group first.
    #[must_use]
    pub fn new(
        gpu: &Gpu,
        frame_layout: &wgpu::BindGroupLayout,
        common: &str,
        targets: &[Option<wgpu::ColorTargetState>],
        depth: wgpu::DepthStencilState,
    ) -> Self {
        let device = &gpu.device;
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let strike = buffer("sky strike", 32, wgpu::BufferUsages::UNIFORM);
        let pieces = buffer("sky bolts", PIECES as u64 * 32, wgpu::BufferUsages::STORAGE);
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky bolts"),
            entries: &[
                entry(0, wgpu::BufferBindingType::Uniform),
                entry(1, wgpu::BufferBindingType::Storage { read_only: true }),
            ],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky bolts"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: strike.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: pieces.as_entire_binding(),
                },
            ],
        });
        let module = gpu.shader("sky bolts", &format!("{common}\n{WGSL}"));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky bolts"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
            label: Some("sky bolts"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_sky_bolt"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_sky_bolt"),
                compilation_options: Default::default(),
                targets,
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(depth),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            group,
            strike,
            pieces,
            grown: None,
        }
    }

    /// Lays out `strike`'s channels for this frame, in clouds whose base is `base` metres over the
    /// eye, grown once and kept while it lasts.
    pub fn prepare(&mut self, gpu: &Gpu, strike: Option<&Strike>, base: f32) {
        let Some(s) = strike else {
            self.grown = None;
            return;
        };
        if self.grown.is_none_or(|(n, ..)| n != s.number) {
            let channels = Channels::grow(s.seed, s.ground, base);
            gpu.queue.write_buffer(&self.pieces, 0, &channels.bytes());
            let n = u32::try_from(channels.pieces.len()).unwrap_or(0);
            self.grown = Some((s.number, n, channels.foot));
        }
        let foot = s.origin + self.grown.map_or(Vec2::ZERO, |(.., f)| f);
        let words = [
            s.origin.x, s.origin.y, base, s.flash, foot.x, foot.y, 0.0, 0.0,
        ];
        let bytes: Vec<u8> = words.iter().flat_map(|v| v.to_le_bytes()).collect();
        gpu.queue.write_buffer(&self.strike, 0, &bytes);
    }

    /// Draws them.
    pub fn encode(&self, pass: &mut wgpu::RenderPass<'_>, frame: &wgpu::BindGroup) {
        if let Some((_, n, _)) = self.grown {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, frame, &[]);
            pass.set_bind_group(1, &self.group, &[]);
            // The sky's mark, then the pieces.
            pass.draw(0..6, 0..n + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every strike in the first `n` stretches of the clock, as it stands a moment after it struck.
    fn strikes(n: u32) -> Vec<Strike> {
        (0..n)
            .filter_map(|k| {
                (0..560).find_map(|t| strike(f64::from(k) * EVERY + f64::from(t) * 0.05))
            })
            .collect()
    }

    #[test]
    fn a_strike_comes_in_every_stretch_from_one_place_off_in_the_clouds() {
        let all = strikes(200);
        assert_eq!(all.len(), 200, "one in each");
        for s in &all {
            let off = s.origin.length();
            assert!((REACH.0 - 1.0..REACH.1 + 1.0).contains(&off), "{off}");
            assert!((0.0..=1.0).contains(&s.flash));
        }
        let ground = all.iter().filter(|s| s.ground).count();
        assert!((90..150).contains(&ground), "{ground} of 200 come down");
    }

    #[test]
    fn a_strike_flashes_two_or_three_times_and_is_gone() {
        for seed in 0..64 {
            let lit: Vec<f32> = (0..=170u8)
                .map(|k| flicker(f32::from(k) * 0.005, seed))
                .collect();
            let rises = lit.windows(2).filter(|w| w[1] > w[0] + 0.02).count();
            assert!(
                (1..=2).contains(&rises),
                "{seed}: {rises} flashes after the first"
            );
            assert!(lit[0] > 0.95 && lit.iter().all(|f| (0.0..=1.0).contains(f)));
            assert_eq!(lit[170], 0.0);
        }
    }

    #[test]
    fn thunder_comes_later_and_quieter_from_farther_off() {
        let near = Strike {
            number: 0,
            seed: 1,
            age: 0.0,
            flash: 1.0,
            origin: Vec2::new(REACH.0, 0.0),
            ground: true,
        };
        let far = Strike {
            origin: Vec2::new(REACH.1, 0.0),
            ..near
        };
        assert!(near.thunder().delay > 3.0 && far.thunder().delay > 11.0);
        assert!(near.thunder().volume > far.thunder().volume);
    }

    #[test]
    fn a_ground_strike_runs_from_the_clouds_to_the_land_and_a_cloud_strike_keeps_to_the_clouds() {
        for seed in 0..200 {
            let down = Channels::grow(seed, true, 825.0);
            assert!((64..=PIECES).contains(&down.pieces.len()));
            assert_eq!(down.pieces[0].a.truncate(), Vec2::ZERO, "from its origin");
            let end = down.pieces[63].b;
            assert_eq!((end.truncate(), end.z), (down.foot, 0.0), "to its foot");
            assert_eq!(
                down,
                Channels::grow(seed, true, 825.0),
                "the same each frame"
            );
            let across = Channels::grow(seed, false, 825.0);
            assert!(across.pieces.len() <= PIECES);
            assert!(across.pieces.iter().all(|p| p.b.z > 0.4), "{seed}");
        }
    }
}
