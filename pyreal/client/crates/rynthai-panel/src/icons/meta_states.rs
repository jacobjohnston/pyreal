//! The Meta key's icon, "States" (RynthAi's `MetaStates.cs`): three states joined in a cycle,
//! the current one ringed.
//!
//! - Off: hollow states, dotted links.
//! - Empty: the same in the key's lit colour (meta on, nothing loaded).
//! - On: solid states, arrowed links, the current state ringed.
//! - Running: On, and a token hops from state to state.
//!
//! A state change moves the ring to the next state with a burst; the panel passes how far that
//! flash has gone.

use super::{
    accent, add, alpha, clock, glow, length, lerp, mix, mul, sub, turn, Canvas, Pt, DESIGN_EM,
};
use pyreal_primitives::num::math::atan2f;
use pyreal_ui_kit::draw::Argb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Off,
    Empty,
    On,
    Running,
}

/// The states drawn (the ring moves round them, a step per state change).
pub const NODES: usize = 3;

const NODE: [Pt; NODES] = [(-5.0, -3.4), (5.0, -0.6), (-1.5, 5.3)];
const NODE_R: f32 = 2.0;
const NODE_CUT: f32 = 0.6;
const HOLLOW_R: f32 = 1.75;
const RING_R: f32 = 3.1;
const LINK_FROM: f32 = 0.6;
const LINK_TO: f32 = 0.8;
const LINK_W: f32 = 1.05;
const ARROW_SIZE: f32 = 1.0;
const DOT_GAP: f32 = 1.6;
const DOT_R: f32 = 0.55;
const HOPS_PER_SECOND: f32 = 1.1;
const TOKEN_R: f32 = 1.35;
const TOKEN_CORE_R: f32 = 0.6;
const TOKEN_GLOW_R: f32 = 3.2;
const TOKEN_GLOW: f32 = 0.22;
const BURST_GROW: f32 = 3.4;
const BURST_W: f32 = 1.4;
const BURST_GLOW_R: f32 = 5.0;

/// The states centred on `centre`, `em` pixels across, in `colour`. `current` is the ringed
/// state; `flash` how far a state change's burst has gone (0..1; anything else, none). `ground`
/// is the key face, cut round the states so the links end clear of them.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    c: &mut Canvas,
    centre: Pt,
    em: f32,
    colour: Argb,
    look: Look,
    current: usize,
    flash: f32,
    ground: Argb,
    with_glow: bool,
    time: f64,
) {
    let s = em / DESIGN_EM;
    let line = s.max(1.0);
    let hollow = matches!(look, Look::Off | Look::Empty);
    let lit = look != Look::Off;
    let at = |p: Pt| add(centre, mul(p, s));

    // The links: state to state round the cycle.
    for i in 0..NODES {
        let (a, b) = (NODE[i], NODE[(i + 1) % NODES]);
        let d = sub(b, a);
        let u = mul(d, 1.0 / length(d));
        let from = add(a, mul(u, NODE_R + LINK_FROM));
        let to = sub(b, mul(u, NODE_R + LINK_TO));
        if hollow {
            let dot = alpha(colour, if lit { 0.7 } else { 0.5 });
            #[allow(clippy::cast_possible_truncation)]
            // LINT-OK: a link of a few pixels, a few dots.
            let n = ((length(sub(to, from)) / DOT_GAP).round_ties_even() as i32).max(2);
            let r = 0.55f32.max(DOT_R * s);
            for k in 0..=n {
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: as above.
                let f = k as f32 / n as f32;
                c.add_circle_filled(at(lerp(from, to, f)), r, dot, 6);
            }
        } else {
            c.add_line(at(from), at(to), alpha(colour, 0.6), LINK_W * line);
            arrow(
                c,
                centre,
                s,
                to,
                atan2f(u.1, u.0),
                alpha(colour, 0.85),
                LINK_W * line,
            );
        }
    }

    // Running: the token, under the states so it slips behind them at each end.
    if look == Look::Running {
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: three.
        let hop = clock(time) * HOPS_PER_SECOND % NODES as f32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: 0..3.
        let k = hop as usize;
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: as above.
        let mut f = hop - k as f32;
        f = f * f * (3.0 - 2.0 * f);
        let spot = at(lerp(NODE[k], NODE[(k + 1) % NODES], f));
        if with_glow {
            glow(c, spot, TOKEN_GLOW_R * s, accent::BLUE, TOKEN_GLOW);
        }
        c.add_circle_filled(spot, TOKEN_R * s, accent::BLUE, 10);
        c.add_circle_filled(spot, TOKEN_CORE_R * s, accent::META_LIGHT, 8);
    }

    // The states.
    for node in NODE {
        let p = at(node);
        if hollow {
            let a = if lit { 0.9 } else { 0.6 };
            c.add_circle(p, HOLLOW_R * s, alpha(colour, a), 14, line);
        } else {
            c.add_circle_filled(p, (NODE_R + NODE_CUT) * s, ground, 14);
            c.add_circle_filled(p, NODE_R * s, colour, 14);
        }
    }
    if hollow {
        return;
    }

    // The current state's ring, and the burst when it has just changed.
    let cur = at(NODE[current.min(NODES - 1)]);
    c.add_circle(cur, RING_R * s, alpha(colour, 0.85), 20, line);
    if (0.0..1.0).contains(&flash) {
        if with_glow {
            glow(c, cur, BURST_GLOW_R * s, accent::BLUE, 0.2 * (1.0 - flash));
        }
        c.add_circle(
            cur,
            (RING_R + BURST_GROW * flash.sqrt()) * s,
            alpha(accent::BLUE, 0.95 * (1.0 - flash)),
            24,
            BURST_W * line,
        );
        let lit_node = mix(colour, accent::META_LIGHT, 0.6 * (1.0 - flash));
        c.add_circle_filled(cur, NODE_R * s, lit_node, 14);
    }
}

/// An open arrowhead with its tip at `tip` (design pixels), pointing along `angle`.
#[allow(clippy::too_many_arguments)]
fn arrow(c: &mut Canvas, centre: Pt, s: f32, tip: Pt, angle: f32, colour: Argb, width: f32) {
    let at = |p: Pt| add(centre, mul(p, s));
    let pts = [
        at(add(tip, turn(-ARROW_SIZE, -ARROW_SIZE, angle))),
        at(tip),
        at(add(tip, turn(-ARROW_SIZE, ARROW_SIZE, angle))),
    ];
    c.add_polyline(&pts, colour, false, width);
}
