//! The Buffing key's icon, "Halo" (RynthAi's `BuffHalo.cs`): a four-point star in a sigil ring.
//!
//! - Off: a hollow star in a dotted ring.
//! - On: a solid star in a faint ring with four ticks, over a faint glow.
//! - Casting: On, and a light runs round the ring while the star breathes.

use std::f32::consts::{PI, TAU};

use super::{
    accent, add, alpha, clock, dir, fill_star, glow, mul, sin, star, Canvas, Pt, DESIGN_EM,
};
use pyreal_ui_kit::draw::Argb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Off,
    On,
    Casting,
}

const RING_R: f32 = 6.8;
const TICK_IN: f32 = 6.0;
const TICK_OUT: f32 = 7.6;
const STAR_R: f32 = 5.4;
const OFF_STAR_R: f32 = 4.8;
const WAIST: f32 = 0.6;
const GLOW_R: f32 = 6.0;
const DOT_R: f32 = 0.5;
const RING_DOTS: u8 = 12;
const TURNS_PER_SECOND: f32 = 0.8;
const TAIL_SPAN: f32 = TAU * 0.34;
const BREATH_HZ: f32 = 1.4;
const BREATH: f32 = 0.08;
const TAIL_SEGMENTS: u8 = 16;
const HEAD_R: f32 = 1.9;
const HEAD_WAIST: f32 = 0.2;

/// The halo centred on `centre`, `em` pixels across, in `colour`, at `time`; `with_glow` adds the
/// glow under the star (the key has it, the activity line not).
pub fn draw(
    c: &mut Canvas,
    centre: Pt,
    em: f32,
    colour: Argb,
    look: Look,
    with_glow: bool,
    time: f64,
) {
    let s = em / DESIGN_EM;
    let line = s.max(1.0);
    if look == Look::Off {
        c.add_polyline(&star(centre, OFF_STAR_R * s, WAIST * s), colour, true, line);
        let dot = alpha(colour, 0.5);
        let dot_r = (DOT_R * s).max(0.55);
        for i in 0..RING_DOTS {
            let a = (f32::from(i) + 0.5) * TAU / f32::from(RING_DOTS);
            c.add_circle_filled(add(centre, mul(dir(a), RING_R * s)), dot_r, dot, 6);
        }
        return;
    }
    let casting = look == Look::Casting;
    let t = clock(time);
    let swell = if casting {
        1.0 + BREATH * sin(t * TAU * BREATH_HZ)
    } else {
        1.0
    };
    if with_glow {
        let a = if casting { 0.09 } else { 0.05 };
        glow(c, centre, GLOW_R * s, accent::VIOLET, a);
    }
    c.add_circle(centre, RING_R * s, alpha(colour, 0.4), 32, line);
    for k in 0..4u8 {
        let d = dir(PI / 4.0 + f32::from(k) * PI / 2.0);
        c.add_line(
            add(centre, mul(d, TICK_IN * s)),
            add(centre, mul(d, TICK_OUT * s)),
            colour,
            1.2 * line,
        );
    }
    c.add_concave_poly_filled(&star(centre, STAR_R * s * swell, WAIST * s * swell), colour);
    if !casting {
        return;
    }
    // The running light: a head and a tail that fades behind it, then a small white star on it.
    let head = (t * TURNS_PER_SECOND % 1.0) * TAU;
    let step = TAIL_SPAN / f32::from(TAIL_SEGMENTS);
    for j in 0..TAIL_SEGMENTS {
        let a1 = head - f32::from(j) * step;
        c.path_arc_to(centre, RING_R * s, a1 - step - 0.03, a1, 3);
        let fade =
            pyreal_primitives::num::math::powf(1.0 - f32::from(j) / f32::from(TAIL_SEGMENTS), 1.6);
        c.path_stroke(alpha(accent::VIOLET_LIGHT, fade), false, 1.6 * line);
    }
    fill_star(
        c,
        add(centre, mul(dir(head), RING_R * s)),
        HEAD_R * s,
        HEAD_WAIST * s,
        accent::WHITE,
    );
}
