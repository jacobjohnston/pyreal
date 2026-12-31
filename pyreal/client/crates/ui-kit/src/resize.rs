//! Windows the player sizes: where a window's edges and lower corners are held, the size the
//! pointer then asks for, and the mark a corner wears.

use crate::draw::Rect;
use crate::paint::Painter;
use crate::widgets::Ctx;

/// The side of a window's lower corners a press takes hold of, in layout units.
pub const GRIP: f32 = 12.0;

/// How far in from a window's left, right and bottom edges a press takes hold of the edge, in
/// layout units.
pub const EDGE: f32 = 6.0;

/// An edge or corner of a window held by the player: which edges move, where the pointer took
/// hold, and where the window stood then (screen pixels).
#[derive(Debug, Clone, Copy)]
pub struct Held {
    pub left: bool,
    pub right: bool,
    pub bottom: bool,
    pub from: (f32, f32),
    pub rect: Rect,
}

impl Held {
    /// The edge or lower corner of the window at `rect` the pointer is on, if any, its corners
    /// `side` layout units square. The title bar has none: a press there moves the window.
    #[must_use]
    pub fn under(p: &Painter<'_>, ctx: &Ctx<'_>, rect: Rect, side: f32) -> Option<Self> {
        if !ctx.input.hover(&rect) {
            return None;
        }
        let k = p.scale;
        let (mx, my) = ctx.input.mouse;
        let (band, corner) = (EDGE * k, side * k);
        let grip = mx >= rect.right() - corner && my >= rect.bottom() - corner;
        let low = my >= rect.bottom() - corner;
        let left = mx < rect.x + band || (low && mx < rect.x + corner);
        let right = !left && (mx >= rect.right() - band || (low && mx >= rect.right() - corner));
        let bottom = my >= rect.bottom() - band || (low && (left || right));
        let below_header = my >= rect.y + p.art.palette().header * k;
        (grip || ((left || right || bottom) && below_header)).then_some(Self {
            left: left && !grip,
            right: right || grip,
            bottom: bottom || grip,
            from: (mx, my),
            rect,
        })
    }

    /// [`Self::under`] for a press this frame, which is taken.
    pub fn take(p: &Painter<'_>, ctx: &mut Ctx<'_>, rect: Rect, side: f32) -> Option<Self> {
        let held = Self::under(p, ctx, rect, side).filter(|_| ctx.input.pressed[0])?;
        ctx.input.pressed[0] = false;
        ctx.input.captured = true;
        ctx.hot = true;
        Some(held)
    }

    /// The size the pointer at `mouse` asks for, in screen pixels, with no bounds.
    #[must_use]
    pub fn asked(&self, mouse: (f32, f32)) -> (f32, f32) {
        let (dx, dy) = (mouse.0 - self.from.0, mouse.1 - self.from.1);
        let w = if self.right {
            dx
        } else if self.left {
            -dx
        } else {
            0.0
        };
        let h = if self.bottom { dy } else { 0.0 };
        (self.rect.w + w, self.rect.h + h)
    }

    /// Where the window's left side stands once it is `w` wide: a held left edge moves it, the
    /// right side staying.
    #[must_use]
    pub fn x(&self, w: f32) -> f32 {
        if self.left {
            self.rect.right() - w
        } else {
            self.rect.x
        }
    }
}

/// The mark of a corner a window is sized by, over `grip`: a fine bronze angle, `lit` under the
/// pointer or while it is held.
pub fn corner_mark(p: &mut Painter<'_>, grip: Rect, (left, top): (bool, bool), lit: bool) {
    let k = p.scale;
    let t = 2.0 * k;
    let colour = if lit { 0xFFE8_D29A } else { 0xA0C8_B27A };
    let (hx, vx) = if left {
        (grip.x + k, grip.x + k)
    } else {
        (grip.x + 3.0 * k, grip.right() - t - k)
    };
    let (hy, vy) = if top {
        (grip.y + k, grip.y + k)
    } else {
        (grip.bottom() - t - k, grip.y + 3.0 * k)
    };
    p.fill(Rect::new(hx, hy, grip.w - 4.0 * k, t), colour);
    p.fill(Rect::new(vx, vy, t, grip.h - 4.0 * k), colour);
}
