//! Colour schemes: the interface's own art and plain colours recoloured to another set of colours,
//! each after the original game's interface. A scheme names the stone the windows are cut from
//! (the ground), the metal of their frames (the trim) and the text, and every piece and plain fill
//! is mapped onto them by its own lightness, so the art keeps its grain and its bevels.
//!
//! Only colours are taken from the original game; no picture of it is used.

use crate::draw::Argb;

/// A colour scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Scheme {
    /// The ground at the art's middle tone, and at its lit edges.
    pub ground: Argb,
    pub ground_light: Argb,
    /// The trim at the art's middle tone, and at its highlights.
    pub trim: Argb,
    pub trim_light: Argb,
    /// Body text, dimmed text, headings and the dark edge round headings.
    pub text: Argb,
    pub dim: Argb,
    pub heading: Argb,
    pub heading_edge: Argb,
    /// The log window's ground, before its opacity.
    pub log: Argb,
}

/// The art's own ground's middle lightness: the stone of a window's fill.
const GROUND_MID: f32 = 0.20;
/// The lightness the ground's light colour stands for.
const GROUND_TOP: f32 = 0.60;
/// The art's own trim's middle lightness: its bronze.
const TRIM_MID: f32 = 0.38;
/// The lightness the trim's light colour stands for.
const TRIM_TOP: f32 = 0.80;

fn channels(c: Argb) -> [f32; 3] {
    [16, 8, 0].map(|s| f32::from(((c >> s) & 0xFF) as u8) / 255.0)
}

fn smooth(lo: f32, hi: f32, v: f32) -> f32 {
    let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 1 inside `[b, c]`, easing to 0 at `a` and `d`.
fn window(h: f32, [a, b, c, d]: [f32; 4]) -> f32 {
    smooth(a, b, h) * (1.0 - smooth(c, d, h))
}

fn lightness([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Hue in degrees, saturation and value.
fn hsv([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if (max - r).abs() <= f32::EPSILON {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if (max - g).abs() <= f32::EPSILON {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max <= f32::EPSILON { 0.0 } else { d / max };
    (h, s, max)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// A ramp from black through `mid` at lightness `at_mid` to `light` at `at_top`, and on to
/// white at full lightness.
fn ramp(y: f32, mid: [f32; 3], at_mid: f32, light: [f32; 3], at_top: f32) -> [f32; 3] {
    if y <= at_mid {
        mid.map(|c| c * y / at_mid)
    } else if y <= at_top {
        mix(mid, light, (y - at_mid) / (at_top - at_mid))
    } else {
        mix(light, [1.0; 3], ((y - at_top) / (1.0 - at_top)) * 0.5)
    }
}

/// How much of a colour is ground and how much is trim: the trim is the art's warm bronze and
/// gold, the ground its cool stone, its greys and its darkest browns. Bright greys and whites,
/// and strong colours (the vitals, the lights, the icons), are neither.
#[must_use]
pub fn shares(rgb: [f32; 3]) -> (f32, f32) {
    let (h, s, v) = hsv(rgb);
    let warm = window(h, [8.0, 20.0, 58.0, 72.0]);
    let trim = warm * smooth(0.14, 0.28, s) * smooth(0.10, 0.22, v) * (1.0 - smooth(0.88, 0.97, s));
    let cool = window(h, [110.0, 140.0, 250.0, 280.0]) * (1.0 - smooth(0.50, 0.68, s));
    let grey = 1.0 - smooth(0.10, 0.22, s);
    let dark_warm = warm * (1.0 - smooth(0.10, 0.22, v)) * (1.0 - smooth(0.6, 0.8, s));
    let ground = cool.max(grey).max(dark_warm) * (1.0 - smooth(0.55, 0.72, v));
    (ground * (1.0 - trim), trim)
}

/// How much of a colour is the art's rust, brown and rose, its frames' outer edges, shadows and
/// highlights, which a cool trim takes in rather than leave as warm lines: the darker part as
/// ground, the lighter as trim. Strong colours are left, unless too dark to read as colour.
fn rust(rgb: [f32; 3]) -> (f32, f32) {
    let (h, s, v) = hsv(rgb);
    let share = window((h + 40.0).rem_euclid(360.0), [0.0, 15.0, 100.0, 115.0])
        * smooth(0.08, 0.2, s)
        * (1.0 - smooth(0.78, 0.9, s) * smooth(0.12, 0.25, v))
        * (1.0 - smooth(0.75, 0.9, v));
    let light = smooth(0.35, 0.55, v);
    (share * (1.0 - light), share * light)
}

/// Whether a text colour is the kit's pale warm cream or parchment.
fn cream(rgb: [f32; 3]) -> bool {
    let (h, s, v) = hsv(rgb);
    (20.0..=60.0).contains(&h) && (0.08..=0.35).contains(&s) && v >= 0.75
}

impl Scheme {
    /// `rgb` in this scheme's colours.
    #[must_use]
    pub fn recolour_rgb(&self, rgb: [f32; 3]) -> [f32; 3] {
        self.recolour_rgb_as(rgb, self.cool_trim())
    }

    /// [`Self::recolour_rgb`] with its trim known to be cool or not.
    fn recolour_rgb_as(&self, rgb: [f32; 3], cool: bool) -> [f32; 3] {
        let (mut g, mut t) = shares(rgb);
        if cool {
            let rest = (1.0 - g - t).max(0.0);
            let (rg, rt) = rust(rgb);
            g += rg * rest;
            t += rt * rest;
        }
        if g + t <= f32::EPSILON {
            return rgb;
        }
        let y = lightness(rgb);
        let ground = ramp(
            y,
            channels(self.ground),
            GROUND_MID,
            channels(self.ground_light),
            GROUND_TOP,
        );
        let trim = ramp(
            y,
            channels(self.trim),
            TRIM_MID,
            channels(self.trim_light),
            TRIM_TOP,
        );
        [0, 1, 2].map(|i| (rgb[i] * (1.0 - g - t) + ground[i] * g + trim[i] * t).clamp(0.0, 1.0))
    }

    /// `colour` in this scheme's colours, its alpha kept.
    #[must_use]
    pub fn recolour(&self, colour: Argb) -> Argb {
        self.recolour_as(colour, self.cool_trim())
    }

    fn recolour_as(&self, colour: Argb, cool: bool) -> Argb {
        let out = self.recolour_rgb_as(channels(colour), cool);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let byte = |c: f32| u32::from((c * 255.0).round() as u8);
        (colour & 0xFF00_0000) | byte(out[0]) << 16 | byte(out[1]) << 8 | byte(out[2])
    }

    /// The pixels `bgra` (four bytes a pixel) in this scheme's colours.
    pub fn recolour_bgra(&self, bgra: &mut [u8]) {
        let cool = self.cool_trim();
        for p in bgra.as_chunks_mut::<4>().0 {
            if p[3] == 0 {
                continue;
            }
            let colour = u32::from(p[2]) << 16 | u32::from(p[1]) << 8 | u32::from(p[0]);
            let out = self.recolour_as(colour, cool);
            #[allow(clippy::cast_possible_truncation)]
            {
                p[0] = out as u8;
                p[1] = (out >> 8) as u8;
                p[2] = (out >> 16) as u8;
            }
        }
    }

    /// Whether its trim is a cool metal (silver), not the art's warm bronze, gold or copper, so
    /// the kit's warm cream and gold text would stand out against it.
    #[must_use]
    pub fn cool_trim(&self) -> bool {
        shares(channels(self.trim)).1 < 0.5
    }

    /// `colour` as text in this scheme, its alpha kept: white takes its text colour, and under a
    /// cool trim the kit's cream and parchment take its heading and the kit's lit gold its light
    /// trim.
    #[must_use]
    pub fn recolour_text(&self, colour: Argb) -> Argb {
        let rgb = colour & 0x00FF_FFFF;
        let to = if rgb == 0x00FF_FFFF {
            self.text
        } else if !self.cool_trim() {
            return colour;
        } else if rgb == crate::colours::OWN_LIT_GOLD {
            self.trim_light
        } else if cream(channels(colour)) {
            self.heading
        } else {
            return colour;
        };
        (colour & 0xFF00_0000) | (to & 0x00FF_FFFF)
    }

    /// The colours this scheme sets, by name, for a test that every one is set.
    #[must_use]
    pub fn slots(&self) -> [(&'static str, Argb); 9] {
        [
            ("ground", self.ground),
            ("ground light", self.ground_light),
            ("trim", self.trim),
            ("trim light", self.trim_light),
            ("text", self.text),
            ("dim", self.dim),
            ("heading", self.heading),
            ("heading edge", self.heading_edge),
            ("log", self.log),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEME: Scheme = Scheme {
        ground: 0xFF5A_2A14,
        ground_light: 0xFF9C_5C34,
        trim: 0xFFC4_9A48,
        trim_light: 0xFFFC_E49A,
        text: 0xFFF6_EAD2,
        dim: 0xFFC4_A88C,
        heading: 0xFFFF_E6A0,
        heading_edge: 0xFF2A_0E04,
        log: 0xFF53_1E08,
    };

    #[test]
    fn the_stone_and_the_bronze_take_the_schemes_colours_and_strong_colours_stay() {
        // The art's teal stone becomes the ground, its bronze the trim.
        assert_ne!(SCHEME.recolour(0xFF31_373A), 0xFF31_373A);
        let (g, t) = shares(channels(0xFF31_373A));
        assert!(g > 0.9 && t < 0.05, "stone is ground: {g} {t}");
        let (g, t) = shares(channels(0xFF9A_7440));
        assert!(t > 0.9 && g < 0.05, "bronze is trim: {g} {t}");
        // The vitals, white text and black stay as they are.
        for c in [0xFFC8_1E22, 0xFF1A_70B4, 0xFFFF_FFFF, 0xFF00_0000] {
            assert_eq!(SCHEME.recolour(c) & 0x00FF_FFFF, c & 0x00FF_FFFF, "{c:08X}");
        }
        assert_eq!(SCHEME.recolour(0x8031_373A) >> 24, 0x80, "alpha kept");
    }
}
