//! The Map window's size: the player drags its left, right and bottom edges or its lower corners,
//! from [`LEAST`] of its own size up to the screen. The size is kept with the window's place
//! ([`super::places`]), and HUD Layout's Default puts back its own.

use super::{WindowId, Windows};
use crate::draw::{Quad, Rect};
use crate::ui::kit::{Ctx, WindowState};
use crate::ui::paint::Painter;
use pyreal_ui_kit::resize::{corner_mark, Held, GRIP};

/// The smallest the window goes, as a share of its own width and height.
pub const LEAST: f32 = 0.6;

/// The side of the corners the window is held by, in layout units, and how far in from the
/// window's sides their marks stand: clear of the frame's own corners.
const CORNER: f32 = 20.0;
const MARK_IN: f32 = 9.0;

/// The texels of a picture that takes a while to make at another size.
const LARGE: f32 = 65_536.0;

/// The size the player gave the Map window. Sizes are in layout units.
#[derive(Debug, Clone, Default)]
pub struct MapSize {
    /// The size asked for, whatever screen it is shown on; `None` for the window's own.
    pub given: Option<(f32, f32)>,
    /// The screen it was last drawn on; `None` before.
    screen: Option<(f32, f32)>,
    held: Option<Held>,
    /// What HUD Layout's Default put aside, until it is saved or put back.
    aside: Option<(f32, f32)>,
}

/// The smallest the window goes.
#[must_use]
pub fn least() -> (f32, f32) {
    let (w, h) = WindowId::Map.geometry().0;
    (w * LEAST, h * LEAST)
}

impl MapSize {
    /// The size it is drawn at: what was asked for, brought in to the screen unless the window is
    /// `popped` out into one of its own.
    #[must_use]
    pub fn shown(&self, popped: bool) -> (f32, f32) {
        let (w, h) = self.given.unwrap_or(WindowId::Map.geometry().0);
        let (lw, lh) = least();
        let (sw, sh) = self
            .screen
            .filter(|_| !popped)
            .unwrap_or((f32::MAX, f32::MAX));
        (w.min(sw).max(lw), h.min(sh).max(lh))
    }

    /// Note the screen `p` draws on.
    pub(super) fn follow_screen(&mut self, p: &Painter<'_>) {
        let k = p.scale.max(0.01);
        self.screen = Some((p.screen.0 / k, p.screen.1 / k));
    }

    /// While the window is held its large pictures are stretched on the device, not made anew at
    /// each size it passes through.
    pub(super) fn drawn(&self, quads: &mut [Quad]) {
        if self.held.is_some() {
            for q in quads {
                q.stretched |= q.src.w * q.src.h > LARGE;
            }
        }
    }

    /// The size as the file of places keeps it. One HUD Layout put aside is kept until its
    /// Default is saved.
    #[must_use]
    pub fn kept(&self) -> Option<(i32, i32)> {
        use pyreal_primitives::num::to_i32;
        self.aside
            .or(self.given)
            .map(|(w, h)| (to_i32(w.round()), to_i32(h.round())))
    }

    /// Take up the size the file of places kept.
    pub fn restore(&mut self, kept: Option<(i32, i32)>) {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a window's size.
        let given = kept.map(|(w, h)| (w as f32, h as f32));
        *self = Self {
            given,
            screen: self.screen,
            ..Self::default()
        };
    }

    /// The window's own size, until HUD Layout is saved or put back.
    pub fn reset(&mut self) {
        self.aside = self.given.take().or(self.aside);
    }

    /// Whether HUD Layout's Default put a size aside it has not saved.
    #[must_use]
    pub const fn unsaved(&self) -> bool {
        self.aside.is_some()
    }

    /// HUD Layout saved: the size stands as it is.
    pub fn save(&mut self) {
        self.aside = None;
    }

    /// HUD Layout closed unsaved: the size it put aside is back.
    pub fn revert(&mut self) {
        self.given = self.aside.take().or(self.given);
    }
}

impl Windows {
    /// The size the player gives the window by its edges and lower corners, before its frame is
    /// drawn where `frame` puts it (else at `default_pos`, screen pixels): the edges not held stay
    /// where they are, and it goes no further than the screen.
    pub(super) fn map_resize(
        &mut self,
        p: &Painter<'_>,
        ctx: &mut Ctx<'_>,
        frame: &mut WindowState,
        default_pos: (f32, f32),
    ) -> (f32, f32) {
        let k = p.scale;
        let size = self.map_size.shown(false);
        let (x, y) = frame.pos.unwrap_or(default_pos);
        let rect = Rect::new(x, y, size.0 * k, size.1 * k);
        if self.map_size.held.is_none() {
            self.map_size.held = Held::take(p, ctx, rect, CORNER);
        }
        let Some(held) = self.map_size.held else {
            return size;
        };
        ctx.input.captured = true;
        if !ctx.input.down[0] {
            self.map_size.held = None;
        }
        if ctx.input.mouse == held.from && rect == held.rect {
            return size;
        }
        let (w, h) = held.asked(ctx.input.mouse);
        let least = least();
        let given = self.map_size.given.unwrap_or(WindowId::Map.geometry().0);
        // What stays put says how much room the held side has.
        let wide = if held.left {
            held.rect.right()
        } else {
            p.screen.0 - held.rect.x
        };
        let tall = p.screen.1 - held.rect.y;
        self.map_size.given = Some((
            if held.left || held.right {
                (w.min(wide) / k).max(least.0)
            } else {
                given.0
            },
            if held.bottom {
                (h.min(tall) / k).max(least.1)
            } else {
                given.1
            },
        ));
        self.map_size.aside = None;
        let size = self.map_size.shown(false);
        frame.pos = Some((held.x(size.0 * k), held.rect.y));
        size
    }

    /// The marks of the window's lower corners, lit while the pointer is on an edge they move or
    /// holds it. `rect` is the window.
    pub(super) fn map_size_marks(&self, p: &mut Painter<'_>, ctx: &Ctx<'_>, rect: Rect) {
        let (side, inner) = (GRIP * p.scale, rect.inset(MARK_IN * p.scale));
        let on = self
            .map_size
            .held
            .or_else(|| Held::under(p, ctx, rect, CORNER));
        for left in [true, false] {
            let x = if left { inner.x } else { inner.right() - side };
            let lit = on.is_some_and(|h| {
                let across = if left { h.left } else { h.right };
                across || (h.bottom && !h.left && !h.right)
            });
            let grip = Rect::new(x, inner.bottom() - side, side, side);
            corner_mark(p, grip, (left, false), lit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_popped_out_map_keeps_the_size_asked_for_and_one_in_the_screen_is_brought_in() {
        let mut size = MapSize {
            given: Some((2000.0, 900.0)),
            screen: Some((1600.0, 1080.0)),
            ..MapSize::default()
        };
        assert_eq!(size.shown(true), (2000.0, 900.0));
        assert_eq!(size.shown(false), (1600.0, 900.0));
        assert_eq!(size.kept(), Some((2000, 900)));
        size.given = Some((10.0, 10.0));
        assert_eq!((size.shown(true), size.shown(false)), (least(), least()));
        size.given = None;
        assert_eq!(size.shown(false), WindowId::Map.geometry().0);
    }
}
