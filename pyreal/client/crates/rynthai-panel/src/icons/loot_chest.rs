//! The Looting key's icon, "Chest" (RynthAi's `LootChest.cs`): a domed chest with two bands and
//! a lock.
//!
//! - Off: the chest in outline.
//! - On: a solid chest over a faint gold glow.
//! - Looting: On, and the lid pops up, the inside glows and three sparks fly out.
//!
//! Priority gilds the chest.

use std::f32::consts::PI;

use super::{accent, add, alpha, clock, fill_star, glow, mul, sin, turn, Canvas, Pt, DESIGN_EM};
use pyreal_ui_kit::draw::Argb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Off,
    On,
    Looting,
}

// The design, in pixels at a 15 px em: a box under a domed lid that turns on its back-left
// corner.
const HALF: f32 = 6.0;
const BODY_TOP: f32 = -0.4;
const BODY_BOTTOM: f32 = 5.4;
const BODY_ROUND: f32 = 0.9;
const LID_BOTTOM: f32 = -1.2;
const LID_SHOULDER: f32 = -2.7;
const DOME_CTRL: f32 = -5.0;
const LID_BAND_TOP: f32 = -4.0;
const BAND_X: f32 = 3.7;
const BAND_W: f32 = 0.8;
const GAP_INSET: f32 = 0.4;
const LOCK_L: f32 = -1.25;
const LOCK_R: f32 = 1.25;
const LOCK_TOP: f32 = -2.1;
const LOCK_BOTTOM: f32 = 0.6;
const KEYHOLE_Y: f32 = -0.9;
const KEYHOLE_R: f32 = 0.5;
const CUT: f32 = 1.5;
const LOCK_CUT: f32 = 1.1;
const GLOW_R: f32 = 6.8;
const GLOW_Y: f32 = 0.4;
const OPEN_GLOW_R: f32 = 6.2;
const OPEN_GLOW_Y: f32 = -2.0;
const HINGE: Pt = (-HALF, LID_BOTTOM);

const CYCLES_PER_SECOND: f32 = 0.72;
const RISE: f32 = 2.3;
const TIP: f32 = 0.1;
const SPARK_R: f32 = 1.5;
const SPARK_WAIST: f32 = 0.24;
const SPARK_START: f32 = 0.08;
const SPARK_STAGGER: f32 = 0.07;
const SPARK_LIFE: f32 = 0.5;
/// Each spark, from `(x0, y0)` to `(x1, y1)`: out to the left, straight up, out to the right.
const SPARKS: [[f32; 4]; 3] = [
    [-5.4, -1.6, -9.2, -5.8],
    [0.0, -6.4, 0.0, -11.2],
    [5.4, -1.4, 9.4, -2.8],
];

/// The lid's placement this frame.
#[derive(Clone, Copy)]
struct Lid {
    centre: Pt,
    s: f32,
    a: f32,
    dy: f32,
}

impl Lid {
    /// A point `(x, y)` of the lid, raised and turned on the hinge, on screen.
    fn at(self, x: f32, y: f32) -> Pt {
        let p = add(
            add(HINGE, turn(x - HINGE.0, y - HINGE.1, self.a)),
            (0.0, self.dy),
        );
        add(self.centre, mul(p, self.s))
    }

    /// The outline as the canvas path: up the left side, over the dome, down the right.
    fn path(self, c: &mut Canvas) {
        c.path_line_to(self.at(-HALF, LID_BOTTOM));
        c.path_line_to(self.at(-HALF, LID_SHOULDER));
        c.path_bezier_cubic_to(
            self.at(-HALF, DOME_CTRL),
            self.at(HALF, DOME_CTRL),
            self.at(HALF, LID_SHOULDER),
            12,
        );
        c.path_line_to(self.at(HALF, LID_BOTTOM));
    }
}

/// The chest centred on `centre`, `em` pixels across, in `colour` (gold with `priority`);
/// `ground` is the colour behind it, which the bands, keyhole and edges are cut in.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    c: &mut Canvas,
    centre: Pt,
    em: f32,
    colour: Argb,
    look: Look,
    priority: bool,
    ground: Argb,
    with_glow: bool,
    time: f64,
) {
    let s = em / DESIGN_EM;
    let line = s.max(1.0);
    let at = |x: f32, y: f32| add(centre, mul((x, y), s));

    if look == Look::Off {
        let shut = Lid {
            centre,
            s,
            a: 0.0,
            dy: 0.0,
        };
        shut.path(c);
        c.path_stroke(colour, true, 1.1 * line);
        c.add_rect(
            at(-HALF, BODY_TOP),
            at(HALF, BODY_BOTTOM),
            colour,
            BODY_ROUND * s,
            1.1 * line,
        );
        c.add_rect(
            at(LOCK_L, LOCK_TOP),
            at(LOCK_R, LOCK_BOTTOM),
            colour,
            0.5 * s,
            1.1 * line,
        );
        return;
    }

    let ink = if priority { accent::GOLD } else { colour };
    let looting = look == Look::Looting;
    let ph = clock(time) * CYCLES_PER_SECOND % 1.0;
    let lift = if looting { lift(ph).max(0.0) } else { 0.0 };
    let lid = Lid {
        centre,
        s,
        a: -TIP * lift,
        dy: -RISE * lift,
    };

    if with_glow {
        let a = if priority { 0.075 } else { 0.045 };
        glow(c, at(0.0, GLOW_Y), GLOW_R * s, accent::GOLD, a);
        if lift > 0.0 {
            glow(
                c,
                at(0.0, OPEN_GLOW_Y),
                OPEN_GLOW_R * s,
                accent::GOLD,
                0.09 * lift,
            );
        }
    }

    // The body, its edge cut, and its two bands.
    let (b_min, b_max) = (at(-HALF, BODY_TOP), at(HALF, BODY_BOTTOM));
    c.add_rect(b_min, b_max, ground, BODY_ROUND * s, CUT * s);
    c.add_rect_filled(b_min, b_max, ink, BODY_ROUND * s);
    for k in [-1.0f32, 1.0] {
        c.add_line(
            at(k * BAND_X, BODY_TOP),
            at(k * BAND_X, BODY_BOTTOM),
            ground,
            BAND_W * s,
        );
    }

    // The light inside, while the lid is up.
    if lift > 0.02 {
        c.add_quad_filled(
            at(-HALF + GAP_INSET, BODY_TOP),
            lid.at(-HALF + GAP_INSET, LID_BOTTOM),
            lid.at(HALF - GAP_INSET, LID_BOTTOM),
            at(HALF - GAP_INSET, BODY_TOP),
            alpha(accent::GOLD_LIGHT, (lift * 1.6).min(1.0)),
        );
    }

    // The lid, its edge cut, its bands, then the lock on its front edge.
    lid.path(c);
    c.path_stroke(ground, true, CUT * s);
    lid.path(c);
    c.path_fill_convex(ink);
    for k in [-1.0f32, 1.0] {
        c.add_line(
            lid.at(k * BAND_X, LID_BOTTOM),
            lid.at(k * BAND_X, LID_BAND_TOP),
            ground,
            BAND_W * s,
        );
    }
    let l0 = lid.at(LOCK_L, LOCK_TOP);
    let l1 = lid.at(LOCK_R, LOCK_TOP);
    let l2 = lid.at(LOCK_R, LOCK_BOTTOM);
    let l3 = lid.at(LOCK_L, LOCK_BOTTOM);
    c.add_quad(l0, l1, l2, l3, ground, LOCK_CUT * s);
    c.add_quad_filled(l0, l1, l2, l3, ink);
    c.add_circle_filled(lid.at(0.0, KEYHOLE_Y), KEYHOLE_R * s, ground, 8);

    if !looting {
        return;
    }
    // The sparks: each eases out along its path, swelling in and fading.
    for (k, p) in (0u8..).zip(SPARKS) {
        let u = (ph - SPARK_START - f32::from(k) * SPARK_STAGGER) / SPARK_LIFE;
        if u <= 0.0 || u >= 1.0 {
            continue;
        }
        let e = 1.0 - (1.0 - u) * (1.0 - u);
        let r = SPARK_R * (1.0 - 0.4 * u) * s;
        let a = (sin(u * PI) * 1.2).min(1.0);
        if r < 0.3 || a <= 0.01 {
            continue;
        }
        let spot = at(p[0] + (p[2] - p[0]) * e, p[1] + (p[3] - p[1]) * e);
        fill_star(c, spot, r, r * SPARK_WAIST, alpha(accent::GOLD_LIGHT, a));
    }
}

/// How far the lid is up (0 shut, 1 open) at phase `ph` of the cycle.
fn lift(ph: f32) -> f32 {
    if ph < 0.14 {
        // Pops up.
        let u = ph / 0.14;
        return 1.0 - (1.0 - u) * (1.0 - u);
    }
    if ph < 0.62 {
        // Holds, with a shake.
        return 1.0 + 0.05 * sin((ph - 0.14) * 30.0);
    }
    if ph < 0.76 {
        // Drops.
        let u = (ph - 0.62) / 0.14;
        return 1.0 - u * u;
    }
    // One small bounce.
    let v = (ph - 0.76) / 0.24;
    0.16 * sin((v * 2.2).min(1.0) * PI) * (1.0 - v)
}
