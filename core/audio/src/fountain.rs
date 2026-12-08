//! A fountain's sound: random pieces of the original game's two fountain waves, each fading in as
//! the last fades out, heard from the art pack fountains that pour from spouts of their own. **Not
//! retail**: retail plays these waves from sound objects in the Town Network, each restarted every
//! three seconds, and gives fountains none.
//!
//! The two ears hear different pieces the nearer the fountain is.

use pyreal_primitives::num::math::sinf;
use pyreal_primitives::DataId;

use crate::voices::{hermite, Source};

/// The waves, as the Town Network's sound objects (`0x020005EC` and `0x020005ED`) play them.
pub const FOUNTAIN_WAVES: [DataId; 2] = [DataId(0x0A00_0341), DataId(0x0A00_034A)];

/// What the fountains near the listener ask of the sound, set each frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FountainSound {
    /// How loud they are heard, 0 to 1: how many streams and how near they stand.
    pub level: f32,
    /// Where they lie, -1 at the left to 1 at the right.
    pub pan: f32,
    /// How near the nearest stands, 0 far off to 1 beside it.
    pub near: f32,
    /// How loud, from the sound preferences: 0 for none.
    pub gain: f32,
}

/// The overall level: a fountain beside the listener peaks well under full scale at gain 1.
const MASTER: f32 = 0.5;
/// Each wave without its fade in and out, from and to, seconds.
const BODIES: [(f64, f64); 2] = [(0.25, 2.95), (0.15, 3.0)];
/// A piece lasts from this to [`LONGEST`], seconds.
const SHORTEST: f64 = 0.9;
const LONGEST: f64 = 1.7;
/// One piece crosses into the next over this long, seconds.
const FADE: f64 = 0.3;
/// A piece plays this much faster or slower at most.
const SPEED: f64 = 0.02;
/// A piece starts at least this far, seconds, from where the last did.
const AWAY: f64 = 0.4;

/// A piece of a wave being played.
#[derive(Debug, Clone, Copy)]
struct Piece {
    /// Where in the wave it starts, seconds.
    from: f64,
    speed: f64,
    /// How long it plays, and how long it has.
    seconds: f64,
    at: f64,
}

impl Piece {
    /// Its sample of `w` now, faded over `fade` seconds at each end at equal power.
    fn sample(&self, w: &Source, fade: f64) -> f32 {
        let n = w.len_frames();
        let sample = |i: usize| {
            if i < n {
                let (l, r) = w.frame(i);
                (l + r) * 0.5
            } else {
                0.0
            }
        };
        let t = (self.from + self.at * self.speed) * f64::from(w.rate());
        let in_fade = (self.at.min(self.seconds - self.at) / fade).clamp(0.0, 1.0);
        // LINT-OK: a frame index within the wave, and weights in [0, 1].
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        {
            let i = t as usize;
            let x = hermite(
                sample(i.saturating_sub(1)),
                sample(i),
                sample(i + 1),
                sample(i + 2),
                (t - i as f64) as f32,
            );
            x * sinf(std::f32::consts::FRAC_PI_2 * in_fade as f32)
        }
    }
}

/// One wave's pieces as one ear hears them.
#[derive(Debug, Clone, Copy)]
struct Pieces {
    now: Piece,
    /// The piece fading out under `now`.
    last: Option<Piece>,
}

/// The part of wave `k` the pieces are cut from; all of a wave too short to hold it.
fn body(w: &Source, k: usize) -> (f64, f64) {
    let (a, b) = BODIES[k];
    let b = b.min(w.seconds());
    if b - a > FADE {
        (a, b)
    } else {
        (0.0, w.seconds())
    }
}

/// A new piece from `a` to `b` of a wave, away from `last`.
fn cut(seed: &mut u64, (a, b): (f64, f64), last: Option<f64>) -> Piece {
    let mut unit = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        #[allow(clippy::cast_precision_loss)] // 32 bits
        let u = (*seed >> 32) as f64 / 4_294_967_296.0;
        u
    };
    let seconds = (SHORTEST + (LONGEST - SHORTEST) * unit()).min((b - a) / (1.0 + SPEED));
    let speed = 1.0 + SPEED * (2.0 * unit() - 1.0);
    let room = (b - a - seconds * speed).max(0.0);
    let mut from = a + room * unit();
    for _ in 0..8 {
        if last.is_none_or(|l| (from - l).abs() >= AWAY.min(room / 4.0)) {
            break;
        }
        from = a + room * unit();
    }
    Piece {
        from,
        speed,
        seconds,
        at: 0.0,
    }
}

/// The player, one frame at a time.
#[derive(Debug)]
pub(crate) struct FountainBed {
    /// The waves of [`FOUNTAIN_WAVES`], `None` until given or where the data files lack one.
    waves: [Option<Source>; 2],
    /// Seconds a frame lasts.
    step: f64,
    seed: u64,
    /// Each ear's pieces of each wave.
    ears: [[Option<Pieces>; 2]; 2],
}

impl FountainBed {
    pub(crate) fn new(rate: f32) -> Self {
        Self {
            waves: [None, None],
            step: 1.0 / f64::from(rate),
            seed: 0x9E37_79B9_7F4A_7C15,
            ears: [[None; 2]; 2],
        }
    }

    /// Play `waves` from here on.
    pub(crate) fn set_waves(&mut self, waves: [Option<Source>; 2]) {
        self.waves = waves;
        self.ears = [[None; 2]; 2];
    }

    /// The waves, taken out.
    pub(crate) fn take_waves(&mut self) -> [Option<Source>; 2] {
        std::mem::take(&mut self.waves)
    }

    /// The next sample of both waves' pieces for ear `ear`.
    fn heard(&mut self, ear: usize) -> f32 {
        let mut out = 0.0;
        for (k, w) in self.waves.iter().enumerate() {
            let Some(w) = w else { continue };
            let span = body(w, k);
            let fade = FADE.min((span.1 - span.0) / 3.0);
            let seed = &mut self.seed;
            let p = self.ears[ear][k].get_or_insert_with(|| Pieces {
                now: cut(seed, span, None),
                last: None,
            });
            if p.now.at >= p.now.seconds - fade {
                p.last = Some(p.now);
                p.now = cut(seed, span, Some(p.now.from));
            }
            out += p.now.sample(w, fade);
            p.now.at += self.step;
            if let Some(l) = &mut p.last {
                out += l.sample(w, fade);
                l.at += self.step;
                if l.at >= l.seconds {
                    p.last = None;
                }
            }
        }
        out
    }

    /// One frame of `s`, left and right.
    pub(crate) fn frame(&mut self, s: FountainSound) -> [f32; 2] {
        let near = s.near.clamp(0.0, 1.0);
        let side = s.pan.clamp(-1.0, 1.0) * (1.0 - 0.6 * near);
        let [a, b] = [self.heard(0), self.heard(1)];
        // Far off both ears share the two sets of pieces; beside it each has its own.
        let shared = std::f32::consts::FRAC_PI_4 * (1.0 - near);
        let (own, other) = (sinf(std::f32::consts::FRAC_PI_2 - shared), sinf(shared));
        let level = MASTER * s.level.clamp(0.0, 1.0) * s.gain;
        [
            (own * a + other * b) * (1.0 - side).sqrt() * level,
            (other * a + own * b) * (1.0 + side).sqrt() * level,
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::rain::{WeatherBed, WeatherSound};

    use super::*;

    const RATE: u32 = 48_000;

    fn fountains(level: f32, pan: f32, near: f32) -> WeatherSound {
        WeatherSound {
            fountains: FountainSound {
                level,
                pan,
                near,
                gain: 1.0,
            },
            ..WeatherSound::default()
        }
    }

    /// A wave of `seconds` held at `v`, at 1000 frames a second.
    fn held(seconds: usize, v: f32) -> Source {
        Source::mono(vec![v; seconds * 1000].into(), 1000)
    }

    fn bed(w: WeatherSound) -> WeatherBed {
        let mut bed = WeatherBed::new(RATE);
        bed.set_fountain_waves([Some(held(4, 0.2)), Some(held(4, 0.2))]);
        bed.set(w);
        bed
    }

    /// `seconds` more of `bed`, stereo.
    fn render(bed: &mut WeatherBed, seconds: usize) -> Vec<f32> {
        let mut out = vec![0.0; RATE as usize * 2 * seconds];
        bed.add_to(&mut out, 2);
        out
    }

    #[test]
    fn a_piece_stays_in_its_waves_body_and_away_from_the_last() {
        let mut seed = 1;
        let mut last = None;
        for _ in 0..1000 {
            let p = cut(&mut seed, (0.25, 2.95), last);
            assert!(p.from >= 0.25 && p.from + p.seconds * p.speed <= 2.95 + 1.0e-9);
            assert!((SHORTEST..=LONGEST).contains(&p.seconds));
            assert!(last.is_none_or(|l: f64| (p.from - l).abs() > 0.05));
            last = Some(p.from);
        }
    }

    #[test]
    fn a_fountain_is_heard_and_goes_on_past_its_waves_length() {
        let mut bed = bed(fountains(1.0, 0.0, 1.0));
        let out = render(&mut bed, 10);
        let late = &out[out.len() - RATE as usize * 8..];
        // Two waves held at 0.2, faded across at equal power: never silent, never over.
        assert!(late.iter().all(|s| *s > 0.15 && *s < 0.35));
    }

    #[test]
    fn the_ears_hear_alike_far_off_and_apart_beside_it() {
        // A ramp, so that different places in it give different samples.
        let ramp: Vec<f32> = (0..4000_u16).map(|i| f32::from(i) / 8000.0).collect();
        let apart = |near: f32| {
            let mut bed = WeatherBed::new(RATE);
            let wave = Source::mono(ramp.clone().into(), 1000);
            bed.set_fountain_waves([Some(wave.clone()), Some(wave)]);
            bed.set(fountains(1.0, 0.0, near));
            render(&mut bed, 2);
            let out = render(&mut bed, 2);
            let (frames, _) = out.as_chunks::<2>();
            frames.iter().map(|[l, r]| (l - r).abs()).sum::<f32>()
        };
        assert!(apart(0.0) < 1.0);
        assert!(apart(1.0) > 100.0);
    }

    #[test]
    fn a_fountain_without_its_waves_is_silent() {
        let mut bed = WeatherBed::new(RATE);
        bed.set(fountains(1.0, 0.0, 1.0));
        assert!(render(&mut bed, 1).iter().all(|s| *s == 0.0));
    }

    #[test]
    fn no_fountain_near_is_silence() {
        let mut bed = bed(fountains(0.0, 0.0, 0.0));
        let mut out = vec![0.25; 4096];
        bed.add_to(&mut out, 2);
        assert!(out.iter().all(|s| *s == 0.25));
        assert!(bed.is_silent());
    }

    #[test]
    fn a_fountain_to_the_left_is_louder_in_the_left_ear() {
        let mut bed = bed(fountains(1.0, -1.0, 0.1));
        render(&mut bed, 2);
        let out = render(&mut bed, 1);
        let side = |c: usize| out.iter().skip(c).step_by(2).map(|s| s.abs()).sum::<f32>();
        assert!(side(0) > side(1) * 1.5);
    }
}
