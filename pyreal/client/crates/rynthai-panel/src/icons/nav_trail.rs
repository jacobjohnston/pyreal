//! The Navigation key's icon, "Trail" (RynthAi's `NavTrail.cs`): a shape for the way the bot
//! navigates.
//!
//! - Circular: a loop with its direction arrow.
//! - Linear: a trail with an arrow at each end.
//! - Once: a trail to a flag.
//! - Follow: footsteps after a leader arrow.
//! - Patrol: a sweep back and forth across the rooms.
//! - Hunt: a radar.
//! - None: an empty dotted trail (navigation on, nothing loaded).
//!
//! Off is a dotted outline; On the trail with its marker at rest; Moving sends the marker along it
//! with a lit trail behind. Priority draws a route in the go colour over a lane.

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

use super::{
    accent, add, alpha, clock, dir, glow, length, lerp, mix, mul, sin, sub, turn, Canvas, Pt,
    DESIGN_EM,
};
use pyreal_primitives::num::math::{atan2f, powf};
use pyreal_ui_kit::draw::Argb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Off,
    On,
    Moving,
}

/// What the key shows: the way the bot is navigating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    None,
    Circular,
    Linear,
    Once,
    Follow,
    Patrol,
    Hunt,
}

const Q: f32 = PI / 2.0;
const MAX_POINTS: usize = 64;
const LANE_W: f32 = 4.6;
const LANE_OUTER_W: f32 = 6.4;
const LANE_ALPHA: f32 = 0.22;
const LANE_OUTER: f32 = 0.6;
const LANE_PULSE: f32 = 0.07;
const LANE_HZ: f32 = 0.8;
const PRI_GLOW_R: f32 = 6.6;
const PRI_GLOW_Y: f32 = 0.4;
const PRI_GLOW: f32 = 0.05;

/// A path in design pixels: its points, the running length at each, closed or not.
struct Path {
    pts: Vec<Pt>,
    /// The length up to each point; a closed path has one more, back to the first.
    len: Vec<f32>,
    closed: bool,
}

impl Path {
    fn new(pts: Vec<Pt>, closed: bool) -> Self {
        let segs = if closed { pts.len() } else { pts.len() - 1 };
        let mut len = vec![0.0; segs + 1];
        for i in 1..=segs {
            len[i] = len[i - 1] + length(sub(pts[i % pts.len()], pts[i - 1]));
        }
        Self { pts, len, closed }
    }

    fn total(&self) -> f32 {
        self.len[self.len.len() - 1]
    }

    /// The point `u` of the way along (wrapped when closed, clamped when not).
    fn at(&self, u: f32) -> Pt {
        let u = if self.closed {
            u - u.floor()
        } else {
            u.clamp(0.0, 1.0)
        };
        let d = u * self.total();
        let mut i = 1;
        while i < self.len.len() - 1 && self.len[i] < d {
            i += 1;
        }
        let span = (self.len[i] - self.len[i - 1]).max(1e-6);
        lerp(
            self.pts[i - 1],
            self.pts[i % self.pts.len()],
            (d - self.len[i - 1]) / span,
        )
    }

    fn angle_at(&self, u: f32) -> f32 {
        let d = sub(self.at(u + 0.01), self.at(u - 0.01));
        atan2f(d.1, d.0)
    }
}

struct Paths {
    looped: Path,
    s: Path,
    once: Path,
    fol: Path,
    serp: Path,
}

fn paths() -> &'static Paths {
    static PATHS: OnceLock<Paths> = OnceLock::new();
    PATHS.get_or_init(|| Paths {
        looped: build_loop(),
        s: Path::new(
            cubic((5.4, 5.4), (6.4, -1.0), (-6.4, 1.4), (-5.4, -4.6), 36),
            false,
        ),
        once: Path::new(
            cubic((5.4, 5.6), (6.0, 0.0), (-5.6, 2.2), (-4.2, -1.2), 32),
            false,
        ),
        fol: Path::new(
            cubic((4.6, 5.2), (4.2, 0.2), (-1.0, 1.2), (-3.6, -3.6), 30),
            false,
        ),
        serp: build_serpentine(),
    })
}

/// An ellipse 12.2 by 9.8 starting at the top, clockwise.
fn build_loop() -> Path {
    const N: u8 = 48;
    let pts = (0..N)
        .map(|i| {
            let a = -Q + TAU * f32::from(i) / f32::from(N);
            (super::cos(a) * 6.1, sin(a) * 6.1 * 0.8 + 0.6)
        })
        .collect();
    Path::new(pts, true)
}

/// Four runs across, joined by U-turns at alternate ends.
fn build_serpentine() -> Path {
    let mut pts = vec![(-5.2, -4.6)];
    arc(&mut pts, (3.6, -3.05), 1.55, -Q, Q, 8);
    arc(&mut pts, (-3.6, 0.05), 1.55, -Q, -3.0 * Q, 8);
    arc(&mut pts, (3.6, 3.15), 1.55, -Q, Q, 8);
    pts.push((-5.2, 4.7));
    Path::new(pts, false)
}

fn arc(pts: &mut Vec<Pt>, c: Pt, r: f32, a0: f32, a1: f32, n: u8) {
    for i in 0..=n {
        pts.push(add(
            c,
            mul(dir(a0 + (a1 - a0) * f32::from(i) / f32::from(n)), r),
        ));
    }
}

fn cubic(p0: Pt, c1: Pt, c2: Pt, p3: Pt, n: u8) -> Vec<Pt> {
    (0..=n)
        .map(|i| {
            let t = f32::from(i) / f32::from(n);
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            (
                a * p0.0 + b * c1.0 + c * c2.0 + d * p3.0,
                a * p0.1 + b * c1.1 + c * c2.1 + d * p3.1,
            )
        })
        .collect()
}

/// One frame's placement: the icon's centre and scale, the line width and the colour.
struct Pen<'a> {
    c: &'a mut Canvas,
    at: Pt,
    s: f32,
    line: f32,
    fg: Argb,
    glow: bool,
}

impl Pen<'_> {
    fn p(&self, design: Pt) -> Pt {
        add(self.at, mul(design, self.s))
    }
}

/// The kinds Boost Nav Priority applies to: a route, a follow or a patrol.
#[must_use]
pub fn is_route(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Circular | Kind::Linear | Kind::Once | Kind::Follow | Kind::Patrol
    )
}

/// The Navigation icon for `kind`, centred on `centre`, `em` pixels across, in `colour`;
/// `priority` draws a route in the go colour over a lane; `with_glow` adds the glows.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    c: &mut Canvas,
    centre: Pt,
    em: f32,
    colour: Argb,
    look: Look,
    kind: Kind,
    priority: bool,
    with_glow: bool,
    time: f64,
) {
    let t = clock(time);
    let pri = priority && look != Look::Off && is_route(kind);
    let s = em / DESIGN_EM;
    let mut pen = Pen {
        c,
        at: centre,
        s,
        line: s.max(1.0),
        fg: if pri { accent::GREEN } else { colour },
        glow: with_glow,
    };
    let all = paths();
    if pri {
        if with_glow {
            let at = pen.p((0.0, PRI_GLOW_Y));
            glow(pen.c, at, PRI_GLOW_R * pen.s, accent::GREEN, PRI_GLOW);
        }
        let path = match kind {
            Kind::Circular => &all.looped,
            Kind::Linear => &all.s,
            Kind::Once => &all.once,
            Kind::Follow => &all.fol,
            _ => &all.serp,
        };
        lane(&mut pen, path, look == Look::Moving, t);
    }
    match kind {
        Kind::Circular => draw_loop(&mut pen, &all.looped, look, t),
        Kind::Linear => draw_linear(&mut pen, &all.s, look, t),
        Kind::Once => draw_once(&mut pen, &all.once, look, t),
        Kind::Follow => draw_follow(&mut pen, &all.fol, look, t),
        Kind::Patrol => draw_patrol(&mut pen, &all.serp, look, t),
        Kind::Hunt => draw_hunt(&mut pen, look, t),
        Kind::None => draw_none(&mut pen, &all.s, look),
    }
}

fn draw_loop(p: &mut Pen<'_>, path: &Path, look: Look, t: f32) {
    let moving = look == Look::Moving;
    let u = if moving { t * 0.45 % 1.0 } else { 0.75 };
    path_look(p, path, look);
    if look != Look::Off {
        // Waypoints at the quarters; the resting marker covers the left one.
        for k in 0..4u8 {
            if k != 3 || moving {
                let at = p.p(path.at(f32::from(k) * 0.25));
                p.c.add_circle_filled(at, 0.7 * p.s, alpha(p.fg, 0.75), 8);
            }
        }
    }
    let colour = if look == Look::Off {
        alpha(p.fg, 0.6)
    } else {
        p.fg
    };
    chevron(p, (1.3, path.at(0.0).1), 0.0, 1.3, colour, 1.15);
    if moving {
        tail(p, path, u, 0.32, true);
    }
    marker(p, path.at(u), look);
}

fn draw_linear(p: &mut Pen<'_>, path: &Path, look: Look, t: f32) {
    let moving = look == Look::Moving;
    let mut u = 0.5;
    let ph = t * 0.42 % 1.0;
    if moving {
        u = if ph < 0.5 { ph * 2.0 } else { 2.0 - ph * 2.0 };
        u = u * u * (3.0 - 2.0 * u);
    }
    path_look(p, path, look);
    let ends = if look == Look::Off {
        alpha(p.fg, 0.6)
    } else {
        p.fg
    };
    chevron(
        p,
        add(path.at(1.0), (0.0, -0.4)),
        path.angle_at(0.99),
        1.4,
        ends,
        1.2,
    );
    chevron(
        p,
        add(path.at(0.0), (0.0, 0.4)),
        path.angle_at(0.01) + PI,
        1.4,
        ends,
        1.2,
    );
    if moving {
        tail(p, path, u, 0.22, ph < 0.5);
    }
    marker(p, path.at(u), look);
}

fn draw_once(p: &mut Pen<'_>, path: &Path, look: Look, t: f32) {
    let moving = look == Look::Moving;
    let ph = t * 0.4 % 1.0;
    let u = if moving { (ph / 0.8).min(1.0) } else { 0.0 };
    let arrived = moving && u >= 1.0;
    path_look(p, path, look);
    // The flag at the trail's end: a pole and a pennant, lit while the marker is there.
    let pole = add(path.at(1.0), (-0.2, 0.0));
    let fc = if look == Look::Off {
        alpha(p.fg, 0.6)
    } else {
        p.fg
    };
    let (a, b) = (p.p(pole), p.p(add(pole, (0.0, -6.0))));
    p.c.add_line(a, b, fc, 1.15 * p.line);
    let flag = [
        p.p(add(pole, (0.0, -6.0))),
        p.p(add(pole, (3.8, -4.9))),
        p.p(add(pole, (0.0, -3.6))),
    ];
    if look == Look::Off {
        p.c.add_polyline(&flag, fc, true, p.line);
    } else {
        let colour = if arrived {
            mix(p.fg, accent::GREEN_LIGHT, 0.5)
        } else {
            p.fg
        };
        p.c.add_convex_poly_filled(&flag, colour);
    }
    if arrived && p.glow {
        let at = p.p(add(pole, (1.6, -4.8)));
        glow(
            p.c,
            at,
            3.6 * p.s,
            accent::GREEN,
            0.16 * (1.0 - (ph - 0.8) / 0.2),
        );
    }
    if moving && !arrived {
        tail(p, path, u, 0.25, true);
    }
    if !arrived {
        marker(p, path.at(u), look);
    }
}

fn draw_follow(p: &mut Pen<'_>, path: &Path, look: Look, t: f32) {
    let on = look != Look::Off;
    let moving = look == Look::Moving;
    // Six footsteps toward the leader, marching while moving.
    let off = if moving { t * 1.2 % 1.0 } else { 0.0 };
    for i in 0..6u8 {
        let u = 0.86f32.min((f32::from(i) + off) / 6.0 * 0.86 + 0.06);
        let a = if !on {
            0.55
        } else if moving {
            0.35 + 0.65 * sin((u / 0.86).min(1.0) * PI)
        } else {
            0.7
        };
        let at = p.p(path.at(u));
        let r = (if on { 0.75 } else { 0.55 }) * p.s;
        p.c.add_circle_filled(at, r, alpha(p.fg, a), 8);
    }
    // The leader: an arrowhead at the end, pointing the way.
    let lead = path.at(1.0);
    let la = path.angle_at(0.97);
    let kite = [
        p.p(add(lead, turn(2.7, 0.0, la))),
        p.p(add(lead, turn(-1.9, 1.9, la))),
        p.p(add(lead, turn(-0.9, 0.0, la))),
        p.p(add(lead, turn(-1.9, -1.9, la))),
    ];
    if on {
        if moving && p.glow {
            let at = p.p(lead);
            glow(p.c, at, 3.4 * p.s, accent::GREEN, 0.12);
        }
        p.c.add_concave_poly_filled(&kite, p.fg);
    } else {
        p.c.add_polyline(&kite, p.fg, true, p.line);
    }
    // The follower, at the start, never moves: the steps do.
    let rest = if on { Look::On } else { Look::Off };
    marker(p, path.at(0.0), rest);
}

fn draw_patrol(p: &mut Pen<'_>, path: &Path, look: Look, t: f32) {
    let moving = look == Look::Moving;
    let u = if moving { t * 0.3 % 1.0 } else { 0.0 };
    path_look(p, path, look);
    if moving {
        tail(p, path, u, 0.18, true);
    }
    marker(p, path.at(u), look);
}

fn draw_hunt(p: &mut Pen<'_>, look: Look, t: f32) {
    const R: f32 = 6.1;
    if look == Look::Off {
        let dot = alpha(p.fg, 0.55);
        for i in 0..16u8 {
            let at = p.p(mul(dir(f32::from(i) * TAU / 16.0), R));
            p.c.add_circle_filled(at, 0.55f32.max(0.5 * p.s), dot, 6);
        }
        p.c.add_circle(p.at, 1.1 * p.s, p.fg, 10, p.line);
        return;
    }
    let moving = look == Look::Moving;
    let ring = alpha(p.fg, if moving { 0.45 } else { 0.6 });
    p.c.add_circle(p.at, R * p.s, ring, 32, p.line);
    for k in 0..4u8 {
        let d = dir(f32::from(k) * Q);
        let (a, b) = (p.p(mul(d, R - 1.4)), p.p(mul(d, R + 0.9)));
        p.c.add_line(a, b, p.fg, 1.15 * p.line);
    }
    let sweep = if moving {
        (t * 0.7 % 1.0) * TAU - Q
    } else {
        -PI * 0.8
    };
    if moving {
        // The sweep: a fading wedge behind the needle, and two blips that light as it passes.
        const N: u8 = 12;
        const SPAN: f32 = 1.4;
        for j in 0..N {
            let a1 = sweep - SPAN * f32::from(j) / f32::from(N);
            let a0 = sweep - SPAN * f32::from(j + 1) / f32::from(N);
            p.c.path_line_to(p.at);
            p.c.path_arc_to(p.at, (R - 0.6) * p.s, a0, a1, 3);
            let fade = powf(1.0 - f32::from(j) / f32::from(N), 1.3);
            p.c.path_fill_convex(alpha(accent::GREEN, 0.28 * fade));
        }
        blip(p, sweep, -PI * 0.15, 3.6);
        blip(p, sweep, PI * 0.62, 4.4);
    }
    let needle = if moving { accent::GREEN_LIGHT } else { p.fg };
    let end = p.p(mul(dir(sweep), R - 1.0));
    p.c.add_line(p.at, end, needle, 1.3 * p.line);
    p.c.add_circle_filled(p.at, 1.2 * p.s, p.fg, 10);
}

fn blip(p: &mut Pen<'_>, sweep: f32, angle: f32, radius: f32) {
    // How far the needle has gone past it.
    let d = ((sweep - angle) % TAU + TAU) % TAU;
    if d >= 2.2 {
        return;
    }
    let at = p.p(mul(dir(angle), radius));
    p.c.add_circle_filled(at, 1.1 * p.s, alpha(accent::GREEN_LIGHT, 1.0 - d / 2.2), 8);
}

fn draw_none(p: &mut Pen<'_>, path: &Path, look: Look) {
    let on = look != Look::Off;
    dotted(p, path, alpha(p.fg, if on { 0.75 } else { 0.5 }));
    let ends = alpha(p.fg, if on { 0.9 } else { 0.6 });
    let (a, b) = (p.p(path.at(0.0)), p.p(path.at(1.0)));
    p.c.add_circle(a, 1.35 * p.s, ends, 10, p.line);
    p.c.add_circle(b, 1.35 * p.s, ends, 10, p.line);
}

fn scaled(p: &Pen<'_>, path: &Path) -> Vec<Pt> {
    path.pts.iter().take(MAX_POINTS).map(|&q| p.p(q)).collect()
}

/// The priority lane under `path`: a wide faint band, then a narrower one.
fn lane(p: &mut Pen<'_>, path: &Path, moving: bool, t: f32) {
    let pulse = if moving {
        LANE_PULSE * sin(t * TAU * LANE_HZ)
    } else {
        0.0
    };
    let a = LANE_ALPHA + pulse;
    let pts = scaled(p, path);
    let outer = alpha(accent::GREEN, a * LANE_OUTER);
    p.c.add_polyline(&pts, outer, path.closed, LANE_OUTER_W * p.s);
    p.c.add_polyline(&pts, alpha(accent::GREEN, a), path.closed, LANE_W * p.s);
}

/// The path: dotted when off, solid (fainter while the marker runs) when on.
fn path_look(p: &mut Pen<'_>, path: &Path, look: Look) {
    if look == Look::Off {
        dotted(p, path, alpha(p.fg, 0.6));
        return;
    }
    let pts = scaled(p, path);
    let a = if look == Look::Moving { 0.45 } else { 0.75 };
    p.c.add_polyline(&pts, alpha(p.fg, a), path.closed, 1.35 * p.line);
}

fn dotted(p: &mut Pen<'_>, path: &Path, colour: Argb) {
    const GAP: f32 = 1.6;
    #[allow(clippy::cast_possible_truncation)]
    // LINT-OK: a path of a few dozen pixels, a few dozen dots.
    let n = ((path.total() / GAP).round_ties_even() as i32).max(2);
    let last = if path.closed { n - 1 } else { n };
    let r = 0.55f32.max(0.55 * p.s);
    for i in 0..=last {
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: as above.
        let u = i as f32 / n as f32;
        let at = p.p(path.at(u));
        p.c.add_circle_filled(at, r, colour, 6);
    }
}

/// The lit tail behind the marker at `u`, `span` of the path long.
fn tail(p: &mut Pen<'_>, path: &Path, u: f32, span: f32, forward: bool) {
    const N: u8 = 14;
    for j in 0..N {
        let (fj, fj1, n) = (f32::from(j), f32::from(j + 1), f32::from(N));
        let (a, b) = if forward {
            (u - span * fj1 / n, u - span * fj / n)
        } else {
            (u + span * fj1 / n, u + span * fj / n)
        };
        if !path.closed && (if forward { b <= 0.0 } else { b >= 1.0 }) {
            break;
        }
        let colour = alpha(accent::GREEN_LIGHT, powf(1.0 - fj / n, 1.4));
        let (pa, pb) = (p.p(path.at(a)), p.p(path.at(b)));
        p.c.add_line(pa, pb, colour, 1.6 * p.line);
    }
}

/// The marker: a ring when off, a dot when on, a lit dot with a glow while moving.
fn marker(p: &mut Pen<'_>, at: Pt, look: Look) {
    let c = p.p(at);
    if look == Look::Off {
        p.c.add_circle(c, 1.5 * p.s, p.fg, 12, p.line);
        return;
    }
    let moving = look == Look::Moving;
    if moving && p.glow {
        glow(p.c, c, 3.6 * p.s, accent::GREEN, 0.15);
    }
    let colour = if moving {
        mix(p.fg, accent::GREEN_LIGHT, 0.35)
    } else {
        p.fg
    };
    p.c.add_circle_filled(c, 1.95 * p.s, colour, 12);
}

/// An open arrowhead with its tip at `tip`, pointing along `angle`.
fn chevron(p: &mut Pen<'_>, tip: Pt, angle: f32, size: f32, colour: Argb, width: f32) {
    let pts = [
        p.p(add(tip, turn(-size, -size, angle))),
        p.p(tip),
        p.p(add(tip, turn(-size, size, angle))),
    ];
    p.c.add_polyline(&pts, colour, false, width * p.line);
}
