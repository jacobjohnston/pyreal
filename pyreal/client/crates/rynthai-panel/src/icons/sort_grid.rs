//! The Sort key's icon, "Grid" (RynthAi's `SortGrid.cs`): a pack's slots, 3 by 3, with its
//! items in order.
//!
//! - Off: the items in outline, the empty slots as dots.
//! - On: the items solid in faint slots.
//! - Sorting: an item lifts out of its slot, arcs to its place with a trail and lands with a
//!   ring, then the next; the two then fade back and it plays again.

use std::f32::consts::PI;

use super::{accent, add, alpha, clock, glow, lerp, mix, mul, sin, sub, Canvas, Pt, DESIGN_EM};
use pyreal_ui_kit::draw::Argb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Off,
    On,
    Sorting,
}

const CELL: f32 = 3.3;
const GAP: f32 = 0.85;
const X0: f32 = -5.8;
const Y0: f32 = -5.2;
const ROUND: f32 = 0.8;
const SLOT_INSET: f32 = 0.3;
const SLOT_ROUND: f32 = 0.6;
const SLOT_W: f32 = 0.8;
const SLOT_ALPHA: f32 = 0.3;
const DOT_R: f32 = 0.55;
const SLOTS: u8 = 9;
const ITEMS: u8 = 6;

/// The items start in cells 0 1 3 4 7 8; 7 goes to 2, then 8 to 5, a second each, then a pause
/// sorted, then the two fade back.
const UNSORTED: u32 = (1 << 0) | (1 << 1) | (1 << 3) | (1 << 4) | (1 << 7) | (1 << 8);
const MOVES: [(u8, u8); 2] = [(7, 2), (8, 5)];
const MOVE_SECONDS: f32 = 1.0;
const CYCLE: f32 = 2.8;
const RESET_AT: f32 = 2.45;
const RESET_SECONDS: f32 = 0.35;
const LIFT_END: f32 = 0.12;
const TRAVEL_END: f32 = 0.72;
const ARC: f32 = 2.6;
const SWELL: f32 = 0.18;
const TRAIL_DOTS: u8 = 5;
const TRAIL_STEP: f32 = 0.06;
const TRAIL_R: f32 = 0.9;
const TRAIL_ALPHA: f32 = 0.5;
const GLOW_R: f32 = 3.2;
const RING_GROW: f32 = 2.0;
const RING_W: f32 = 1.1;

/// The grid centred on `centre`, `em` pixels across, in `colour`; `with_glow` adds the glow round
/// the moving item.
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
    let at = |p: Pt| add(centre, mul(p, s));

    if look == Look::Off {
        for i in 0..SLOTS {
            let p = cell_at(i);
            if i < ITEMS {
                c.add_rect(at(p), at(add(p, (CELL, CELL))), colour, ROUND * s, line);
            } else {
                let mid = at(add(p, (CELL / 2.0, CELL / 2.0)));
                c.add_circle_filled(mid, DOT_R.max(DOT_R * s), alpha(colour, 0.55), 6);
            }
        }
        return;
    }

    let slot = alpha(colour, SLOT_ALPHA);
    for i in 0..SLOTS {
        let p = cell_at(i);
        c.add_rect(
            at(add(p, (SLOT_INSET, SLOT_INSET))),
            at(add(p, (CELL - SLOT_INSET, CELL - SLOT_INSET))),
            slot,
            SLOT_ROUND * s,
            SLOT_W * line,
        );
    }
    if look == Look::On {
        for i in 0..ITEMS {
            item(c, centre, s, middle(i), 1.0, colour);
        }
        return;
    }

    let ph = clock(time) % CYCLE;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: 0..2.8 seconds.
    let done = MOVES.len().min((ph / MOVE_SECONDS) as usize);
    let mut held = UNSORTED;
    for &(from, to) in &MOVES[..done] {
        held = (held & !(1 << from)) | (1 << to);
    }
    let moving = done < MOVES.len();
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: 0..2.
    let f = ph - done as f32 * MOVE_SECONDS;
    let reset = if ph > RESET_AT {
        ease((ph - RESET_AT) / RESET_SECONDS)
    } else {
        0.0
    };

    // The items at rest; once both moves are done the moved two fade out as they fade back in.
    for i in 0..SLOTS {
        if held & (1 << i) == 0 || (moving && i == MOVES[done].0) {
            continue;
        }
        let moved = !moving && (i == MOVES[0].1 || i == MOVES[1].1);
        let ink = if moved {
            alpha(colour, 1.0 - reset)
        } else {
            colour
        };
        item(c, centre, s, middle(i), 1.0, ink);
    }
    if reset > 0.0 {
        for (from, _) in MOVES {
            item(c, centre, s, middle(from), 1.0, alpha(colour, reset));
        }
    }
    if !moving {
        return;
    }

    // The moving item: lifts, arcs over with a fading trail, lands with a ring.
    let (a, b) = (middle(MOVES[done].0), middle(MOVES[done].1));
    let u = ease((f - LIFT_END) / (TRAVEL_END - LIFT_END));
    let lift = if f < LIFT_END {
        f / LIFT_END
    } else if f > TRAVEL_END {
        (1.0 - (f - TRAVEL_END) / LIFT_END).max(0.0)
    } else {
        1.0
    };
    if f > LIFT_END && f < TRAVEL_END {
        for k in 1..=TRAIL_DOTS {
            let fade = 1.0 - f32::from(k) / (f32::from(TRAIL_DOTS) + 1.0);
            let spot = at(on_arc(a, b, (u - f32::from(k) * TRAIL_STEP).max(0.0)));
            c.add_circle_filled(
                spot,
                TRAIL_R * fade * s,
                alpha(accent::TEAL, TRAIL_ALPHA * fade),
                8,
            );
        }
    }
    let here = on_arc(a, b, u);
    if with_glow {
        glow(c, at(here), GLOW_R * s, accent::TEAL, 0.16 * lift + 0.04);
    }
    let ink = mix(colour, accent::TEAL_LIGHT, 0.55 * lift);
    item(c, centre, s, here, 1.0 + SWELL * lift, ink);
    if f > TRAVEL_END {
        let k = 1.0 - (f - TRAVEL_END) / (1.0 - TRAVEL_END);
        c.add_circle(
            at(b),
            (CELL * 0.55 + RING_GROW * (1.0 - k)) * s,
            alpha(accent::TEAL, k),
            16,
            RING_W * line,
        );
    }
}

fn cell_at(i: u8) -> Pt {
    (
        X0 + f32::from(i % 3) * (CELL + GAP),
        Y0 + f32::from(i / 3) * (CELL + GAP),
    )
}

fn middle(i: u8) -> Pt {
    add(cell_at(i), (CELL / 2.0, CELL / 2.0))
}

/// A point `u` of the way along the arc from `a` to `b`.
fn on_arc(a: Pt, b: Pt, u: f32) -> Pt {
    add(lerp(a, b, u), (0.0, -ARC * sin(u * PI)))
}

/// An item: a filled rounded cell centred on `at`, `scale` times a cell.
fn item(c: &mut Canvas, centre: Pt, s: f32, at: Pt, scale: f32, colour: Argb) {
    let h = CELL * scale / 2.0;
    let min = add(centre, mul(sub(at, (h, h)), s));
    let max = add(centre, mul(add(at, (h, h)), s));
    c.add_rect_filled(min, max, colour, ROUND * s);
}

fn ease(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}
