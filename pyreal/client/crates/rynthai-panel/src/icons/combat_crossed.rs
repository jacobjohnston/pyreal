//! The Combat key's icon, "Crossed" (RynthAi's `CombatCrossed.cs`): two crossed weapons for the
//! stance the character is in.
//!
//! - Melee: crossed swords; fighting, they knock together and throw sparks.
//! - Missile: crossed arrows; fighting, they loose outward with speed lines.
//! - Magic: crossed wands; fighting, the orbs flare and a spark jumps between them.
//!
//! Off is hollow, On solid over a faint glow, Fighting moves about 1.3 times a second.

use std::f32::consts::PI;

use super::{
    accent, add, alpha, clock, dir, fill_star, glow, lerp, mul, sin, turn, Canvas, Pt, DESIGN_EM,
};
use pyreal_ui_kit::draw::Argb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Off,
    On,
    Fighting,
}

/// The weapons drawn: the character's combat stance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stance {
    #[default]
    Melee,
    Missile,
    Magic,
}

const CLASH_HZ: f32 = 1.3;
const CLASH_SHARE: f32 = 0.32;
const MIN_STAR_K: f32 = 0.08;
const UP: f32 = -PI / 2.0;
const RIGHT: f32 = -PI / 4.0;
const LEFT: f32 = -3.0 * PI / 4.0;

/// One frame's placement.
struct Pen<'a> {
    c: &'a mut Canvas,
    s: f32,
    line: f32,
    colour: Argb,
    solid: bool,
    look: Look,
    glow: bool,
}

/// The crossed weapons for `stance`, centred on `centre`, `em` pixels across, in `colour`.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    c: &mut Canvas,
    centre: Pt,
    em: f32,
    colour: Argb,
    look: Look,
    stance: Stance,
    with_glow: bool,
    time: f64,
) {
    let s = em / DESIGN_EM;
    let t = clock(time);
    // The knock: 0 most of the cycle, rising to 1 and back over its first third.
    let mut k = 0.0;
    if look == Look::Fighting {
        let ph = t * CLASH_HZ % 1.0;
        if ph < CLASH_SHARE {
            k = sin(ph / CLASH_SHARE * PI);
        }
    }
    let mut pen = Pen {
        c,
        s,
        line: s.max(1.0),
        colour,
        solid: look != Look::Off,
        look,
        glow: with_glow,
    };
    match stance {
        Stance::Missile => arrows(&mut pen, centre, k),
        Stance::Magic => wands(&mut pen, centre, k, t),
        Stance::Melee => swords(&mut pen, centre, k),
    }
}

fn fighting_glow(p: &Pen<'_>, k: f32, more: f32) -> f32 {
    if p.look == Look::Fighting {
        0.04 + more * k
    } else {
        0.035
    }
}

fn swords(p: &mut Pen<'_>, c: Pt, k: f32) {
    let s = p.s;
    if p.solid && p.glow {
        let a = fighting_glow(p, k, 0.12);
        glow(p.c, add(c, mul((0.0, -1.5), s)), 5.5 * s, accent::RED, a);
    }
    let kick = 0.08 * k;
    let o = add(c, mul((0.0, 0.6), s));
    sword(p, o, RIGHT - kick);
    sword(p, o, LEFT + kick);
    if k <= 0.0 {
        return;
    }
    let at = add(c, mul((0.0, -2.3), s));
    let ray = alpha(accent::RED_LIGHT, k);
    for da in [0.0, -0.75, 0.75, -1.45, 1.45] {
        let d = dir(UP + da);
        p.c.add_line(
            add(at, mul(d, (1.8 + 1.6 * k) * s)),
            add(at, mul(d, (2.6 + 2.4 * k) * s)),
            ray,
            1.1 * p.line,
        );
    }
    if k > MIN_STAR_K {
        fill_star(p.c, at, 2.4 * k * s, 0.3 * s, accent::SPARK_CORE);
    }
}

fn sword(p: &mut Pen<'_>, o: Pt, a: f32) {
    const TIP: f32 = 7.4;
    const GUARD: f32 = -3.6;
    const POMMEL: f32 = -6.7;
    const GUARD_W: f32 = 1.9;
    const W: f32 = 0.85;
    let s = p.s;
    let at = |u: f32, v: f32| add(o, mul(turn(u, v, a), s));
    let blade = [
        at(GUARD, -W),
        at(TIP - 2.3 * W, -W),
        at(TIP, 0.0),
        at(TIP - 2.3 * W, W),
        at(GUARD, W),
    ];
    if p.solid {
        p.c.add_convex_poly_filled(&blade, p.colour);
    } else {
        p.c.add_polyline(&blade, p.colour, true, p.line);
    }
    p.c.add_line(
        at(GUARD, -GUARD_W),
        at(GUARD, GUARD_W),
        p.colour,
        1.25 * p.line,
    );
    p.c.add_line(
        at(GUARD, 0.0),
        at(POMMEL + 0.9, 0.0),
        p.colour,
        1.15 * p.line,
    );
    let pommel = at(POMMEL, 0.0);
    if p.solid {
        p.c.add_circle_filled(pommel, 0.95 * s, p.colour, 10);
    } else {
        p.c.add_circle(pommel, 0.85 * s, p.colour, 10, p.line);
    }
}

fn arrows(p: &mut Pen<'_>, c: Pt, k: f32) {
    let s = p.s;
    if p.solid && p.glow {
        let a = fighting_glow(p, k, 0.12);
        glow(p.c, add(c, mul((0.0, -1.0), s)), 5.5 * s, accent::RED, a);
    }
    let push = 1.6 * k;
    let streak = alpha(accent::RED_LIGHT, k);
    for a in [RIGHT, LEFT] {
        let o = add(c, mul(add((0.0, 0.5), mul(dir(a), push)), s));
        arrow(p, o, a);
        if k <= 0.0 {
            continue;
        }
        for side in [-1.0f32, 1.0] {
            p.c.add_line(
                add(o, mul(turn(1.2, 1.5 * side, a), s)),
                add(o, mul(turn(3.6, 1.5 * side, a), s)),
                streak,
                p.line,
            );
        }
    }
}

fn arrow(p: &mut Pen<'_>, o: Pt, a: f32) {
    const TIP: f32 = 7.0;
    const TAIL: f32 = -7.0;
    let s = p.s;
    let at = |u: f32, v: f32| add(o, mul(turn(u, v, a), s));
    p.c.add_line(at(TAIL, 0.0), at(TIP - 2.4, 0.0), p.colour, 1.15 * p.line);
    let head = [
        at(TIP, 0.0),
        at(TIP - 3.1, -1.8),
        at(TIP - 2.3, 0.0),
        at(TIP - 3.1, 1.8),
    ];
    if p.solid {
        p.c.add_concave_poly_filled(&head, p.colour);
    } else {
        p.c.add_polyline(&head, p.colour, true, p.line);
    }
    for f in 0..2u8 {
        let u = TAIL + 1.6 * f32::from(f);
        let root = at(u, 0.0);
        p.c.add_line(root, at(u - 1.5, -1.5), p.colour, 1.05 * p.line);
        p.c.add_line(root, at(u - 1.5, 1.5), p.colour, 1.05 * p.line);
    }
}

fn wands(p: &mut Pen<'_>, c: Pt, k: f32, t: f32) {
    const TIP: f32 = 6.1;
    const POMMEL: f32 = -7.0;
    let s = p.s;
    let o = add(c, mul((0.0, 0.6), s));
    let orb_r = add(o, mul(dir(RIGHT), TIP * s));
    let orb_l = add(o, mul(dir(LEFT), TIP * s));
    if p.solid && p.glow {
        let a = fighting_glow(p, k, 0.1);
        glow(p.c, add(c, mul((0.0, -1.0), s)), 5.5 * s, accent::BLUE, a);
    }
    if k > 0.0 {
        glow(p.c, orb_r, 3.2 * s, accent::BLUE, 0.16 * k);
        glow(p.c, orb_l, 3.2 * s, accent::BLUE, 0.16 * k);
    }
    let orb = 1.75 * (1.0 + 0.3 * k) * s;
    wand(p, o, RIGHT, TIP, POMMEL, orb);
    wand(p, o, LEFT, TIP, POMMEL, orb);
    if k <= 0.0 {
        return;
    }
    // The spark: a jagged line from orb to orb, its kinks new each knock, and a star above.
    #[allow(clippy::cast_possible_truncation)]
    // LINT-OK: the knocks in an hour, a few thousand.
    let knock = f64::from((t * CLASH_HZ) as i32);
    let mut bolt = [orb_l; 5];
    for i in 1..4u8 {
        let x = pyreal_primitives::num::math::sin(knock * 12.9898 + f64::from(i) * 78.233)
            * 43758.5453
            % 1.0;
        let r = pyreal_ui_kit::narrow(x.abs());
        let at = lerp(orb_l, orb_r, f32::from(i) / 4.0);
        bolt[usize::from(i)] = add(at, (0.0, (-2.0 + 2.4 * r) * s));
    }
    bolt[4] = orb_r;
    p.c.add_polyline(&bolt, alpha(accent::BLUE_LIGHT, k), false, 1.1 * p.line);
    fill_star(
        p.c,
        (c.0, orb_l.1 - 2.3 * s),
        (1.6 * k + 0.4) * s,
        0.2 * s,
        alpha(accent::WHITE, k),
    );
}

fn wand(p: &mut Pen<'_>, o: Pt, a: f32, tip: f32, pommel: f32, orb: f32) {
    let s = p.s;
    let at = |u: f32, v: f32| add(o, mul(turn(u, v, a), s));
    p.c.add_line(at(pommel, 0.0), at(tip - 2.0, 0.0), p.colour, 1.35 * p.line);
    p.c.add_line(
        at(tip - 2.5, -1.2),
        at(tip - 2.5, 1.2),
        p.colour,
        1.1 * p.line,
    );
    let head = at(tip, 0.0);
    if p.solid {
        p.c.add_circle_filled(head, orb, p.colour, 12);
    } else {
        p.c.add_circle(head, orb, p.colour, 12, p.line);
    }
    p.c.add_circle_filled(at(pommel, 0.0), 0.8 * s, p.colour, 8);
}
