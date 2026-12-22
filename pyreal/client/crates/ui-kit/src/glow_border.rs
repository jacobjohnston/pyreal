//! A border of light: a rounded panel whose edge is a gold line and its halo in one, brighter in
//! some places than others, the bright parts drifting round it.
//!
//! Two pictures are made once, a rounded ground and a soft white dot. Each frame the dot is laid
//! along the rounded edge, small and bright for the line and large and faint for the halo, each
//! copy lit by [`light`] at its place on the edge.

use crate::art::{Sprite, TexId, TexRef};
use crate::draw::{Argb, Rect};
use crate::paint::Painter;
use crate::vector::{Canvas, Picture};

/// The halo's reach past the edge, in layout units.
pub const REACH: f32 = 14.0;
/// The corners' radius, in layout units.
pub const RADIUS: f32 = 14.0;
/// How long the brightest part takes to go round once, in seconds.
pub const TURN: f64 = 9.0;

/// The line's gold, as the menu icons' light face.
const GOLD: Argb = 0xFFFF_CF6A;
/// The gold at its brightest, as the light at the heart of Sense's ring.
const HOT: Argb = 0xFFFF_F2C0;
/// The ground under the panel's contents.
const GROUND: Argb = 0xE616_1B21;
/// The soft dot's side, in its own pixels.
const DOT: u32 = 32;

/// How lit the edge is at `u` (a share of the way round from the top left, clockwise) at `time`,
/// from `0` to `1`: a few waves of their own lengths drifting round at their own speeds, so the
/// light is uneven and turns slowly. Held at `time` 0 where `still`.
#[must_use]
pub fn light(u: f32, time: f64, still: bool) -> f32 {
    use pyreal_primitives::num::math::sin;
    let t = if still { 0.0 } else { time };
    let u = f64::from(u);
    let tau = std::f64::consts::TAU;
    let v = 0.5
        + 0.3 * sin(tau * (2.0 * u - t / TURN))
        + 0.15 * sin(tau * (3.0 * u + t / 13.0) + 1.7)
        + 0.08 * sin(tau * (5.0 * u - t / 6.0) + 0.4);
    crate::narrow(v).clamp(0.0, 1.0)
}

/// `a` moved toward `b` by `t`, channel by channel, keeping `a`'s alpha.
fn mix(a: Argb, b: Argb, t: f32) -> Argb {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| {
        let (x, y) = (
            f32::from(((a >> shift) & 0xFF) as u8),
            f32::from(((b >> shift) & 0xFF) as u8),
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a channel in 0..255.
        let v = (x + (y - x) * t).round() as u32;
        v << shift
    };
    (a & 0xFF00_0000) | ch(16) | ch(8) | ch(0)
}

/// The point `s` pixels round the rounded edge of `r` with corners of `radius`, clockwise from
/// the top left corner's end.
fn along(r: Rect, radius: f32, s: f32) -> (f32, f32) {
    use pyreal_primitives::num::math::{cosf, sinf};
    let (w, h) = (r.w - 2.0 * radius, r.h - 2.0 * radius);
    let arc = std::f32::consts::FRAC_PI_2 * radius;
    let corner = |cx: f32, cy: f32, from: f32, d: f32| {
        let a = from + d / radius;
        (cx + radius * cosf(a), cy + radius * sinf(a))
    };
    let (x0, y0, x1, y1) = (
        r.x + radius,
        r.y + radius,
        r.right() - radius,
        r.bottom() - radius,
    );
    let half_pi = std::f32::consts::FRAC_PI_2;
    let mut s = s;
    if s < w {
        return (x0 + s, r.y);
    }
    s -= w;
    if s < arc {
        return corner(x1, y0, -half_pi, s);
    }
    s -= arc;
    if s < h {
        return (r.right(), y0 + s);
    }
    s -= h;
    if s < arc {
        return corner(x1, y1, 0.0, s);
    }
    s -= arc;
    if s < w {
        return (x1 - s, r.bottom());
    }
    s -= w;
    if s < arc {
        return corner(x0, y1, half_pi, s);
    }
    s -= arc;
    if s < h {
        return (r.x, y1 - s);
    }
    s -= h;
    corner(x0, y0, std::f32::consts::PI, s.min(arc))
}

/// The length of the rounded edge of `r` with corners of `radius`, in pixels.
fn perimeter(r: Rect, radius: f32) -> f32 {
    2.0 * (r.w + r.h - 4.0 * radius) + std::f32::consts::TAU * radius
}

/// A soft white dot, full at its middle and gone at its edge.
fn dot_image() -> crate::art::Image {
    let side = DOT as usize;
    let mut bgra = vec![0; side * side * 4];
    #[allow(clippy::cast_precision_loss)] // LINT-OK: within the picture's few pixels.
    let half = side as f32 / 2.0;
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: within the picture's few pixels.
        let (x, y) = (
            (i % side) as f32 + 0.5 - half,
            (i / side) as f32 + 0.5 - half,
        );
        let d = (pyreal_primitives::num::math::hypotf(x, y) / half).min(1.0);
        let a = (1.0 - d) * (1.0 - d);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a coverage in 0..1 scaled to a byte.
        px.copy_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
    }
    crate::art::Image {
        width: DOT,
        height: DOT,
        bgra,
    }
}

/// A border of light's pictures, kept across frames.
#[derive(Debug, Default)]
pub struct GlowBorder {
    /// The soft dot, and the art it belongs to (by address).
    dot: Option<(TexId, usize)>,
    ground: Picture,
}

impl GlowBorder {
    /// The panel `r` with its border of light at `time`, the light held still where `still`.
    pub fn draw(&mut self, p: &mut Painter<'_>, r: Rect, time: f64, still: bool) {
        let k = p.scale;
        let radius = (RADIUS * k).min(r.h / 2.0).min(r.w / 2.0);
        let dot = self.dot(p);
        let (gold, hot) = (p.art.fill_colour(GOLD), p.art.fill_colour(HOT));
        let tone = |l: f32, a: f32| crate::draw::with_alpha(mix(gold, hot, l * l), a);
        let length = perimeter(r, radius);
        // The halo first, so the ground covers its inner half.
        self.lay(
            p,
            dot,
            r,
            radius,
            length,
            4.0 * k,
            // Wider and brighter where the light is, so the halo's edge is uneven.
            |l| (REACH * k * (0.9 + 1.1 * l), tone(l, 0.03 + 0.32 * l * l)),
            time,
            still,
        );
        let mut ground = Canvas::new();
        ground.add_rect_filled((0.0, 0.0), (r.w, r.h), GROUND, radius);
        self.ground.draw_local(p, &ground.ops, r);
        // The line, brightest where the halo is.
        self.lay(
            p,
            dot,
            r,
            radius,
            length,
            1.5 * k,
            |l| (5.0 * k + 2.0 * k * l, tone(l, 0.45 + 0.55 * l)),
            time,
            still,
        );
    }

    /// The soft dot, made once for the art `p` draws with.
    fn dot(&mut self, p: &Painter<'_>) -> TexId {
        let art = std::ptr::from_ref(p.art) as usize;
        match self.dot {
            Some((tex, of)) if of == art => tex,
            _ => {
                let tex = p.art.add_image(dot_image());
                self.dot = Some((tex, art));
                tex
            }
        }
    }

    /// The dot laid every `step` pixels round the edge, as wide and coloured as `look` says for the
    /// light there.
    #[allow(clippy::too_many_arguments)]
    fn lay(
        &self,
        p: &mut Painter<'_>,
        dot: TexId,
        r: Rect,
        radius: f32,
        length: f32,
        step: f32,
        look: impl Fn(f32) -> (f32, Argb),
        time: f64,
        still: bool,
    ) {
        let sprite = Sprite::whole(&TexRef {
            id: dot,
            scale: 1.0,
            width: DOT,
            height: DOT,
        });
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a few hundred dots round a panel.
        let n = (length / step.max(0.5)).ceil() as u32;
        for i in 0..n {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few hundred dots.
            let u = i as f32 / n as f32;
            let (x, y) = along(r, radius, u * length);
            let (side, colour) = look(light(u, time, still));
            p.sprite(
                &sprite,
                Rect::new(x - side / 2.0, y - side / 2.0, side, side),
                colour,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The light is uneven round the edge, joins up where it starts, drifts round as time goes
    /// on, and stands still when asked.
    #[test]
    fn the_light_is_uneven_and_drifts_round_slowly() {
        let round: Vec<f32> = (0..200)
            .map(|i| light(i as f32 / 200.0, 3.0, false))
            .collect();
        let (lo, hi) = round
            .iter()
            .fold((1.0f32, 0.0f32), |(lo, hi), &l| (lo.min(l), hi.max(l)));
        assert!(hi - lo > 0.5, "uneven: {lo}..{hi}");
        assert!(
            (light(0.0, 3.0, false) - light(1.0, 3.0, false)).abs() < 1e-4,
            "joins up"
        );
        // A second on, the light has moved but only a little.
        let moved: f32 = (0..200)
            .map(|i| (light(i as f32 / 200.0, 4.0, false) - round[i]).abs())
            .sum::<f32>()
            / 200.0;
        assert!(moved > 0.01 && moved < 0.25, "{moved}");
        for t in [0.0, 5.0, 77.0] {
            assert!((light(0.3, t, true) - light(0.3, 0.0, false)).abs() < 1e-6);
        }
    }

    /// The edge's points go round the rounded box once, on its edge, and come back to the start.
    #[test]
    fn the_edge_goes_round_the_rounded_box() {
        let r = Rect::new(10.0, 20.0, 380.0, 52.0);
        let radius = 14.0;
        let length = perimeter(r, radius);
        let start = along(r, radius, 0.0);
        let end = along(r, radius, length - 0.001);
        assert!((start.0 - end.0).abs() < 0.01 && (start.1 - end.1).abs() < 0.01);
        for i in 0..400 {
            let (x, y) = along(r, radius, length * i as f32 / 400.0);
            assert!(
                x >= r.x - 0.01
                    && x <= r.right() + 0.01
                    && y >= r.y - 0.01
                    && y <= r.bottom() + 0.01,
                "{x},{y}"
            );
            let near = (x - r.x).abs() < 0.01
                || (x - r.right()).abs() < 0.01
                || (y - r.y).abs() < 0.01
                || (y - r.bottom()).abs() < 0.01;
            let inside = r.inset(radius);
            let cx = x.clamp(inside.x, inside.right());
            let cy = y.clamp(inside.y, inside.bottom());
            let on_arc =
                (pyreal_primitives::num::math::hypotf(x - cx, y - cy) - radius).abs() < 0.05;
            assert!(near || on_arc, "{x},{y} off the edge");
        }
    }

    /// Drawn, the border stays within its reach, its line never goes out, and the corners are
    /// round: nothing is drawn in the box's very corner.
    #[test]
    fn the_border_stays_within_its_reach_and_rounds_its_corners() {
        let art = crate::art::Art::empty();
        let r = Rect::new(100.0, 100.0, 380.0, 52.0);
        for scale in [0.6, 1.0, 1.5, 2.0] {
            let mut list = crate::draw::DrawList::default();
            let mut p = Painter {
                list: &mut list,
                art: &art,
                scale,
                screen: (1920.0, 1080.0),
                fade: 1.0,
            };
            let mut border = GlowBorder::default();
            border.draw(&mut p, r, 0.0, false);
            let reach = r.inset(-REACH * scale - 0.01);
            assert!(list.quads.len() > 100);
            for q in &list.quads {
                let d = q.dst;
                assert!(
                    d.x >= reach.x
                        && d.y >= reach.y
                        && d.right() <= reach.right()
                        && d.bottom() <= reach.bottom(),
                    "{scale}: {d:?} past the reach"
                );
            }
            let brightest = list.quads.iter().map(|q| q.colour >> 24).max().unwrap_or(0);
            let line = list
                .quads
                .iter()
                .rev()
                .take(50)
                .map(|q| q.colour >> 24)
                .min()
                .unwrap_or(0);
            assert!(
                brightest > 0xE0 && line >= 0x72,
                "{scale}: {brightest:#x} {line:#x}"
            );
            // No dot is centred in the square corner the rounding cuts away.
            let cut = RADIUS * scale * 0.25;
            for q in &list.quads {
                let (cx, cy) = (q.dst.x + q.dst.w / 2.0, q.dst.y + q.dst.h / 2.0);
                assert!(
                    !(cx < r.x + cut && cy < r.y + cut),
                    "{scale}: a square corner"
                );
            }
        }
    }
}
