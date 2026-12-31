//! The touch screen's round buttons and the wheels' choices: dark glass in a gold rim, as the
//! radar's and the windows' frames are, with a soft shadow under it. Drawn once a size, smooth at
//! its edges, and kept.

use super::paint::Painter;
use crate::art::Image;
use crate::draw::{with_alpha, Argb, Rect};
use pyreal_primitives::num::math;

/// What a round button shows of itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glass {
    Plain,
    /// The one under the finger, lit.
    Hot,
    /// The one in use now.
    On,
    /// The one that attacks.
    Red,
    /// A thumbstick's ground: hardly there.
    Faint,
    /// The half moon the side's buttons lie on: large, and the world shows through it.
    Moon,
}

/// How far past the button its shadow and glow reach, as a share of its radius.
const ROOM: f32 = 1.28;

type Rgb = [f32; 3];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// From 0 at `a` to 1 at `b`, smoothly.
fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `top` with `alpha` laid over `under`.
fn over(under: (Rgb, f32), top: Rgb, alpha: f32) -> (Rgb, f32) {
    let a = alpha + under.1 * (1.0 - alpha);
    if a <= 0.0 {
        return ([0.0; 3], 0.0);
    }
    let c = std::array::from_fn(|i| (top[i] * alpha + under.0[i] * under.1 * (1.0 - alpha)) / a);
    (c, a)
}

const LIGHT: Rgb = [255.0, 232.0, 164.0];
const GOLD: Rgb = [196.0, 146.0, 62.0];
const DEEP: Rgb = [78.0, 50.0, 18.0];
const JADE: [Rgb; 3] = [
    [190.0, 255.0, 206.0],
    [56.0, 196.0, 108.0],
    [12.0, 84.0, 44.0],
];

/// The colour of the point `(x, y)` radii from the middle, with `px` one pixel's share of a radius.
fn shade(glass: Glass, x: f32, y: f32, px: f32) -> (Rgb, f32) {
    let r = math::hypotf(x, y);
    let faint = glass == Glass::Faint;
    let moon = glass == Glass::Moon;
    // The shadow, fallen a little; or the glow of the one that is lit, all round.
    let fall = math::hypotf(x, y - 0.05);
    let mut at = (
        [0.0; 3],
        (1.0 - step(0.9, 1.24, fall)) * if faint { 0.0 } else { 0.6 },
    );
    if glass == Glass::Hot {
        at = over(at, JADE[1], (1.0 - step(0.96, ROOM, r)) * 0.75);
    }
    // The rim: a rounded band lit from above, its inner edge lit from below.
    let (inner, line) = match glass {
        Glass::Moon => (0.982, 0.977),
        Glass::Faint => (0.965, 0.95),
        _ => (0.905, 0.88),
    };
    let up = -y / r.max(0.001);
    let across = (r - inner) / (1.0 - inner);
    let lean = if across > 0.45 { up } else { -up };
    let [light, middle, deep] = match glass {
        Glass::Hot | Glass::On => JADE,
        _ => [LIGHT, GOLD, DEEP],
    };
    let rim = if lean > 0.0 {
        mix(middle, light, lean * 0.9)
    } else {
        mix(middle, deep, -lean * 0.9)
    };
    let solid = |edge: f32| ((edge - r) / px + 0.5).clamp(0.0, 1.0);
    at = over(at, rim, solid(1.0) * if faint { 0.5 } else { 1.0 });
    // A dark line parts the rim from the glass.
    at = over(
        at,
        [4.0, 6.0, 9.0],
        solid(inner) * if faint { 0.25 } else { 1.0 },
    );
    let (heart, edge): (Rgb, Rgb) = match glass {
        Glass::Hot => ([44.0, 150.0, 86.0], [10.0, 62.0, 34.0]),
        Glass::On => ([30.0, 74.0, 58.0], [8.0, 26.0, 22.0]),
        Glass::Red => ([176.0, 52.0, 40.0], [70.0, 14.0, 12.0]),
        Glass::Plain | Glass::Faint | Glass::Moon => ([46.0, 62.0, 80.0], [11.0, 17.0, 26.0]),
    };
    if moon {
        let rim = solid(1.0) * (1.0 - solid(inner));
        let glass = (mix(heart, edge, 0.35 + r * 0.6), solid(inner) * 0.66);
        let under = (at.0, at.1 * (1.0 - solid(inner)));
        return over(over(under, glass.0, glass.1), at.0, rim * at.1);
    }
    // Lit from above its middle.
    let deep = step(0.0, 1.05, math::hypotf(x, y + 0.28));
    let body = mix(heart, edge, deep);
    if faint {
        at = over(at, body, solid(line) * 0.28);
        return at;
    }
    at.0 = mix(at.0, body, solid(line));
    // The light caught by the top of the glass.
    let shine = (1.0 - step(0.55, 1.0, math::hypotf(x / 0.92, (y + 0.52) / 0.42))) * 0.13;
    at.0 = mix(at.0, [255.0; 3], shine * solid(line));
    at
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)] // pixels and their colours
fn made(n: u32, of: impl Fn(f32, f32, f32) -> (Rgb, f32)) -> Image {
    let half = n as f32 / 2.0;
    let mut bgra = Vec::with_capacity((n * n * 4) as usize);
    for j in 0..n {
        for i in 0..n {
            let (c, a) = of(i as f32 + 0.5 - half, j as f32 + 0.5 - half, half);
            for v in [c[2], c[1], c[0], a * 255.0] {
                bgra.push(v.clamp(0.0, 255.0).round() as u8);
            }
        }
    }
    Image {
        width: n,
        height: n,
        bgra,
    }
}

/// A round button `r` from its middle to its rim about `(x, y)`, `alpha` of it there.
pub fn orb(p: &mut Painter<'_>, at: (f32, f32), r: f32, glass: Glass, alpha: f32) {
    orb_scaled(p, at, r, glass, alpha, 1.0);
}

/// [`orb`], drawn `scale` of its size: for one that grows, kept once whatever its size now.
pub fn orb_scaled(
    p: &mut Painter<'_>,
    (x, y): (f32, f32),
    r: f32,
    glass: Glass,
    alpha: f32,
    scale: f32,
) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a button's size
    let n = (r * ROOM * 2.0).ceil().clamp(8.0, 2048.0) as u32;
    let sprite = p.art.cached(&format!("touch.orb.{glass:?}.{n}"), || {
        Some(made(n, |i, j, half| {
            let k = ROOM / half;
            shade(glass, i * k, j * k, k)
        }))
    });
    if let Some(s) = sprite {
        #[allow(clippy::cast_precision_loss)] // a button's size
        let side = (n as f32 * scale).round();
        // On whole pixels, or its edge would blur.
        let at = Rect::new(
            (x - side / 2.0).round(),
            (y - side / 2.0).round(),
            side,
            side,
        );
        p.sprite(&s, at, with_alpha(0xFFFF_FFFF as Argb, alpha));
    }
}

/// How far out something popping out is, `t` of its time gone: past its place and back to it.
#[must_use]
pub fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.2 * t * t * t + 1.2 * t * t
}

/// What a wheel lies on: a soft dark pool `r` from its middle, and a fine gold ring through its
/// choices, `ring` of `r` out.
pub fn plate(p: &mut Painter<'_>, (x, y): (f32, f32), r: f32, ring: f32) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a wheel's size
    let n = (r * 2.0).ceil().clamp(8.0, 1600.0) as u32;
    let sprite = p.art.cached(&format!("touch.plate.{n}"), || {
        Some(made(n, |i, j, half| {
            let out = math::hypotf(i, j) / half;
            let pool = ([5.0, 8.0, 12.0], (1.0 - step(0.45, 1.0, out)) * 0.72);
            let off = (out - ring).abs() * half;
            let up = -j / math::hypotf(i, j).max(0.001);
            over(
                pool,
                mix(GOLD, LIGHT, up * 0.5 + 0.2),
                (2.4 - off).clamp(0.0, 1.0) * 0.55,
            )
        }))
    });
    if let Some(s) = sprite {
        #[allow(clippy::cast_precision_loss)] // a wheel's size
        let side = n as f32;
        let at = Rect::new(
            (x - side / 2.0).round(),
            (y - side / 2.0).round(),
            side,
            side,
        );
        p.sprite(&s, at, 0xFFFF_FFFF);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_is_solid_inside_and_nothing_at_its_pictures_edge() {
        for glass in [Glass::Plain, Glass::Hot, Glass::On, Glass::Red] {
            assert!(shade(glass, 0.0, 0.0, 0.01).1 > 0.99, "{glass:?}");
            assert!(shade(glass, 0.0, -0.95, 0.01).1 > 0.99, "{glass:?}'s rim");
            assert!(
                shade(glass, ROOM, 0.0, 0.01).1 < 0.01,
                "{glass:?} is cut off"
            );
        }
        assert!(
            shade(Glass::Moon, 0.0, 0.0, 0.01).1 < 0.8,
            "the world shows through"
        );
    }

    #[test]
    fn what_pops_out_starts_at_nothing_and_ends_in_its_place() {
        assert!(spring(0.0).abs() < 0.001 && (spring(1.0) - 1.0).abs() < 0.001);
        assert!((1..100).any(|i| spring(i as f32 / 100.0) > 1.0));
    }
}
