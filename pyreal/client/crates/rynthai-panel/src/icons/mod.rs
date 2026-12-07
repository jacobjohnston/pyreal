//! The RynthAi panel's key icons, drawn shape by shape and moving: RynthAi's own drawing
//! (RynthSuite's `Plugins/RynthCore.Plugin.RynthAi/Dashboard`, `IconKit.cs` and the six icon
//! files, ported from commit `88a02e28` of `rc/2026.11.next`), every shape, size, rate and easing
//! as it is there, onto a [`Canvas`] with the calls of the draw list RynthAi draws with. Only the
//! accent colours differ: each of RynthAi's own (its violet, red, blue, green, gold and teal) is
//! swapped for the Pyreal gold it stands for here ([`accent`]).
//!
//! Every icon is drawn on a 15-pixel em and scaled to the em asked for; the time is the panel's
//! clock in seconds ([`clock`]).

pub mod buff_halo;
pub mod combat_crossed;
pub mod loot_chest;
pub mod meta_states;
pub mod nav_trail;
#[cfg(test)]
mod oracle;
pub mod sort_grid;

use pyreal_ui_kit::draw::Argb;
pub use pyreal_ui_kit::vector::{Canvas, Pt};

/// The em the icons are designed on, in pixels.
pub const DESIGN_EM: f32 = 15.0;

const CURVE_STEPS: usize = 6;
/// The points [`star`] writes.
pub const STAR_POINTS: usize = 4 * CURVE_STEPS;

/// Pyreal's colours for RynthAi's own accents, by the colour RynthAi gives (`0xAARRGGBB`).
pub mod accent {
    use pyreal_ui_kit::draw::Argb;

    /// Buffing's violet, and its light.
    pub const VIOLET: Argb = 0xFFD8_B860;
    pub const VIOLET_LIGHT: Argb = 0xFFFF_F0C8;
    /// Combat's red, its light and the spark's core.
    pub const RED: Argb = 0xFFE0_A046;
    pub const RED_LIGHT: Argb = 0xFFFF_E6B8;
    pub const SPARK_CORE: Argb = 0xFFFF_F6E0;
    /// The mana blue and its lights (the wands' and the meta's).
    pub const BLUE: Argb = 0xFFD8_B860;
    pub const BLUE_LIGHT: Argb = 0xFFFF_F0C8;
    pub const META_LIGHT: Argb = 0xFFFF_F0C8;
    /// Looting's gold and its light.
    pub const GOLD: Argb = 0xFFFF_D878;
    pub const GOLD_LIGHT: Argb = 0xFFFF_F0C8;
    /// The route's green (go) and its light.
    pub const GREEN: Argb = 0xFFA8_C860;
    pub const GREEN_LIGHT: Argb = 0xFFEA_F5C8;
    /// Sorting's teal and its light.
    pub const TEAL: Argb = 0xFFD8_B860;
    pub const TEAL_LIGHT: Argb = 0xFFFF_F0C8;
    pub const WHITE: Argb = 0xFFFF_FFFF;

    /// RynthAi's colour (`0xAARRGGBB`) for each, and Pyreal's: the table above.
    pub const TABLE: [(Argb, Argb); 15] = [
        (0xFFC5_ABF4, VIOLET),
        (0xFFE9_DFFF, VIOLET_LIGHT),
        (0xFFF9_8075, RED),
        (0xFFFF_D6CF, RED_LIGHT),
        (0xFFFF_EBE7, SPARK_CORE),
        (0xFF7F_B9F9, BLUE),
        (0xFFDC_EBFF, BLUE_LIGHT),
        (0xFFD6_E8FF, META_LIGHT),
        (0xFFEF_C054, GOLD),
        (0xFFFF_E9AE, GOLD_LIGHT),
        (0xFF73_D885, GREEN),
        (0xFFD2_F5DA, GREEN_LIGHT),
        (0xFF62_D5C8, TEAL),
        (0xFFD4_F6F1, TEAL_LIGHT),
        (0xFFFF_FFFF, WHITE),
    ];
}

/// The panel's clock in seconds, wrapped at an hour so a long session keeps its precision.
#[must_use]
pub fn clock(time: f64) -> f32 {
    pyreal_ui_kit::narrow(time % 3600.0)
}

#[must_use]
pub fn sin(a: f32) -> f32 {
    pyreal_primitives::num::math::sinf(a)
}

#[must_use]
pub fn cos(a: f32) -> f32 {
    pyreal_primitives::num::math::cosf(a)
}

/// The unit vector at angle `a`.
#[must_use]
pub fn dir(a: f32) -> Pt {
    (cos(a), sin(a))
}

/// `(u, v)` turned to angle `a`: `u` runs along it, `v` across it.
#[must_use]
pub fn turn(u: f32, v: f32, a: f32) -> Pt {
    let (c, s) = (cos(a), sin(a));
    (u * c - v * s, u * s + v * c)
}

#[must_use]
pub fn add(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}

#[must_use]
pub fn sub(a: Pt, b: Pt) -> Pt {
    (a.0 - b.0, a.1 - b.1)
}

#[must_use]
pub fn mul(a: Pt, k: f32) -> Pt {
    (a.0 * k, a.1 * k)
}

#[must_use]
pub fn lerp(a: Pt, b: Pt, t: f32) -> Pt {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

#[must_use]
pub fn length(a: Pt) -> f32 {
    (a.0 * a.0 + a.1 * a.1).sqrt()
}

/// A byte from a fraction, rounded half to even as RynthAi's `MathF.Round` rounds.
fn byte(v: f32) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: clamped to a byte.
    let b = v.round_ties_even().clamp(0.0, 255.0) as u32;
    b
}

/// `c` with its alpha set to `alpha` (0..1), whatever it was.
#[must_use]
pub fn alpha(c: Argb, alpha: f32) -> Argb {
    (c & 0x00FF_FFFF) | (byte(alpha * 255.0) << 24)
}

/// `t` of the way from `a` to `b`, channel by channel, with `a`'s alpha.
#[must_use]
pub fn mix(a: Argb, b: Argb, t: f32) -> Argb {
    let ch = |c: Argb, s: u32| f32::from(u8::try_from((c >> s) & 0xFF).unwrap_or(0));
    let one = |s: u32| byte(ch(a, s) + (ch(b, s) - ch(a, s)) * t) << s;
    (a & 0xFF00_0000) | one(16) | one(8) | one(0)
}

/// A soft glow: four discs of `colour` at `alpha`, each a fifth smaller.
pub fn glow(c: &mut Canvas, at: Pt, r: f32, colour: Argb, a: f32) {
    let g = alpha(colour, a);
    for i in 0..4u8 {
        c.add_circle_filled(at, r * (1.0 - f32::from(i) * 0.2), g, 24);
    }
}

/// A four-point star, tip up, its sides curved in (one quadratic curve each, its control point
/// `waist` from the middle).
#[must_use]
pub fn star(at: Pt, r: f32, waist: f32) -> [Pt; STAR_POINTS] {
    let mut pts = [(0.0, 0.0); STAR_POINTS];
    let mut n = 0;
    let q = std::f32::consts::FRAC_PI_2;
    for i in 0..4u8 {
        let a = -q + f32::from(i) * q;
        let p0 = add(at, mul(dir(a), r));
        let cp = add(at, mul(dir(a + std::f32::consts::FRAC_PI_4), waist));
        let p1 = add(at, mul(dir(a + q), r));
        for k in 0..CURVE_STEPS {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: six steps.
            let u = k as f32 / CURVE_STEPS as f32;
            let v = 1.0 - u;
            pts[n] = (
                v * v * p0.0 + 2.0 * v * u * cp.0 + u * u * p1.0,
                v * v * p0.1 + 2.0 * v * u * cp.1 + u * u * p1.1,
            );
            n += 1;
        }
    }
    pts
}

/// A filled star (see [`star`]).
pub fn fill_star(c: &mut Canvas, at: Pt, r: f32, waist: f32, colour: Argb) {
    c.add_concave_poly_filled(&star(at, r, waist), colour);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_and_alpha_round_as_rynthai_does() {
        assert_eq!(
            alpha(0xFF12_3456, 0.5),
            0x8012_3456,
            "127.5 rounds to even 128"
        );
        assert_eq!(alpha(0xFF12_3456, 0.035), 0x0912_3456);
        assert_eq!(
            mix(0xFF00_0000, 0x80FF_FFFF, 0.5),
            0xFF80_8080,
            "127.5 rounds to 128"
        );
        assert_eq!(
            mix(0x8000_0000, 0xFF01_0101, 0.5),
            0x8000_0000,
            "0.5 rounds to 0"
        );
    }
}
