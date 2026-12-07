//! A fountain's own sound, made as it plays, as the waterfalls' is ([`crate::falls`]): no
//! recording, so nothing loops. **Not retail.**
//!
//! Where a fall roars, a fountain plashes: many thin streams breaking on still water. Its sound is
//! bright splashing that flutters quickly, a babbling patter under it, a soft burble of the basin,
//! and up close a fine sparkle; it has no rumble. Each layer wanders a little in loudness on its
//! own, and the two ears hear it apart the nearer it is.

use crate::rain::{Band, Low, Pink};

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
const MASTER: f32 = 0.11;
/// Each layer's loudness: the splash, the patter, the burble and the sparkle.
const SPLASH: f32 = 5.5;
const PATTER: f32 = 2.6;
const BURBLE: f32 = 2.2;
const SPARKLE: f32 = 0.18;
/// How fast the splash and the patter flutter, cycles a second.
const FLUTTER: f32 = 24.0;
const BABBLE: f32 = 7.0;
/// How far each layer's loudness wanders, and how fast, cycles a second.
const WANDER: f32 = 0.15;
const WANDER_RATE: f32 = 0.8;

/// The generator, one frame at a time.
#[derive(Debug)]
pub(crate) struct FountainBed {
    pink: [Pink; 3],
    splash: [Band; 2],
    patter: [Band; 2],
    burble: [Band; 2],
    sparkle: [Band; 2],
    flutter: [Low; 2],
    babble: [Low; 2],
    flutter_gain: f32,
    babble_gain: f32,
    wander: [Low; 3],
    wander_gain: f32,
}

/// What a slow wander through `low` of noise even over -1 to 1 is scaled by to swing about one.
fn swing(cut: f32, rate: f32) -> f32 {
    let a = 1.0 - pyreal_primitives::num::math::expf(-std::f32::consts::TAU * cut / rate);
    1.0 / (a / (3.0 * (2.0 - a))).sqrt()
}

impl FountainBed {
    pub(crate) fn new(rate: f32) -> Self {
        let nyq = rate * 0.45;
        Self {
            pink: [Pink::default(); 3],
            splash: [Band::new(1100.0f32.min(nyq * 0.4), 5200.0f32.min(nyq), rate); 2],
            patter: [Band::new(420.0, 1500.0f32.min(nyq), rate); 2],
            burble: [Band::new(150.0, 480.0, rate); 2],
            sparkle: [Band::new(5200.0f32.min(nyq * 0.6), 10_000.0f32.min(nyq), rate); 2],
            flutter: [Low::new(FLUTTER, rate); 2],
            babble: [Low::new(BABBLE, rate); 2],
            flutter_gain: swing(FLUTTER, rate),
            babble_gain: swing(BABBLE, rate),
            wander: [Low::new(WANDER_RATE, rate); 3],
            wander_gain: swing(WANDER_RATE, rate),
        }
    }

    /// One frame of `s`, left and right, from eight fresh `noise` values even over -1 to 1.
    pub(crate) fn frame(&mut self, s: FountainSound, noise: [f32; 8]) -> [f32; 2] {
        let near = s.near.clamp(0.0, 1.0);
        // The ears hear a near fountain's streams apart and a far one as one sound.
        let apart = 0.3 + 0.65 * near;
        let (own, shared) = (apart.sqrt(), (1.0 - apart).sqrt());
        let common = self.pink[2].run(noise[2]);
        let mut wander = [0.0f32; 3];
        for (k, w) in wander.iter_mut().enumerate() {
            let m = (self.wander[k].run(noise[3 + k]) * self.wander_gain * 0.5).clamp(-1.0, 1.0);
            *w = 1.0 + WANDER * m;
        }
        let side = s.pan.clamp(-1.0, 1.0) * (1.0 - 0.6 * near);
        let ears = [(0.5 * (1.0 - side)).sqrt(), (0.5 * (1.0 + side)).sqrt()];
        let mut out = [0.0f32; 2];
        for (c, v) in out.iter_mut().enumerate() {
            let x = self.pink[c].run(noise[c]) * own + common * shared;
            // Breaking water: loud in quick uneven bursts, never quite still.
            let burst = (self.flutter[c].run(noise[6 + c]) * self.flutter_gain).clamp(-1.0, 1.0);
            let plash = 0.35 + 0.65 * burst * burst;
            let babble =
                0.5 + 0.5 * (self.babble[c].run(noise[7 - c]) * self.babble_gain).clamp(-1.0, 1.0);
            let splash = self.splash[c].run(x) * SPLASH * plash * wander[0];
            let patter = self.patter[c].run(x) * PATTER * babble * wander[1];
            let burble = self.burble[c].run(x) * BURBLE * (0.7 + 0.3 * babble) * wander[2];
            let sparkle = self.sparkle[c].run(noise[c]) * SPARKLE * near * plash;
            // Far off the splash dulls and the patter carries.
            let far = 1.0 - near;
            let all = splash * (0.45 + 0.55 * near) + patter * (0.8 + 0.2 * far) + burble + sparkle;
            *v = all
                * ears[c]
                * std::f32::consts::SQRT_2
                * MASTER
                * s.level.clamp(0.0, 1.0)
                * s.gain;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::falls::FallSound;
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

    /// Four seconds of `w`, stereo, after three for the glide to settle.
    fn render(w: WeatherSound) -> Vec<f32> {
        let mut bed = WeatherBed::new(RATE);
        bed.set(w);
        let mut settle = vec![0.0; RATE as usize * 2 * 3];
        bed.add_to(&mut settle, 2);
        let mut out = vec![0.0; RATE as usize * 2 * 4];
        bed.add_to(&mut out, 2);
        out
    }

    fn rms(v: impl Iterator<Item = f32>) -> f32 {
        let (mut sum, mut n) = (0.0f32, 0.0f32);
        for s in v {
            sum += s * s;
            n += 1.0;
        }
        (sum / n.max(1.0)).sqrt()
    }

    /// How bright: what changes from one frame to the next, against the whole.
    fn bright(v: &[f32]) -> f32 {
        rms(v.windows(3).step_by(2).map(|w| w[2] - w[0])) / rms(v.iter().copied())
    }

    #[test]
    fn a_fountain_is_heard_and_never_past_full_scale() {
        let out = render(fountains(1.0, 0.0, 1.0));
        let loud = rms(out.iter().copied());
        let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(loud > 0.02, "a fountain beside you at {loud}");
        assert!(
            peak < 1.0 && out.iter().all(|s| s.is_finite()),
            "peak {peak}"
        );
    }

    #[test]
    fn a_fountain_is_brighter_than_a_fall() {
        let fall = render(WeatherSound {
            falls: FallSound {
                level: 1.0,
                pan: 0.0,
                near: 1.0,
                gain: 1.0,
            },
            ..WeatherSound::default()
        });
        let fountain = render(fountains(1.0, 0.0, 1.0));
        assert!(
            bright(&fountain) > bright(&fall) * 1.3,
            "{} {}",
            bright(&fountain),
            bright(&fall)
        );
    }

    #[test]
    fn no_fountain_near_is_silence() {
        let mut bed = WeatherBed::new(RATE);
        bed.set(fountains(0.0, 0.0, 0.0));
        let mut out = vec![0.25; 4096];
        bed.add_to(&mut out, 2);
        assert!(out.iter().all(|s| *s == 0.25));
        assert!(bed.is_silent());
    }

    #[test]
    fn a_fountain_to_the_left_is_louder_in_the_left_ear() {
        let out = render(fountains(1.0, -1.0, 0.1));
        let side = |c: usize| rms(out.iter().skip(c).step_by(2).copied());
        assert!(side(0) > side(1) * 1.5);
    }
}
