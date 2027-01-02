//! The windows the player sizes ([`least`]): each is dragged by its left, right and bottom edges
//! or its lower corners, from its least size up to the screen, and one popped out by its right and
//! bottom edges and the corner between them. The Inventory stops where its largest pack shows
//! whole, the others where more width shows nothing more ([`widest`]). A double-click on the title
//! or a held edge puts back the window's own size. The size is kept with the window's place
//! ([`super::places`]), and HUD Layout's Default puts back the windows' own.

use std::collections::BTreeMap;

use super::{WindowId, Windows};
use crate::draw::{Quad, Rect};
use crate::ui::kit::{Ctx, WindowState};
use crate::ui::paint::Painter;
use pyreal_ui_kit::resize::{corner_mark, Held, GRIP};

/// The side of the corners a window is held by, in layout units, and how far in from the
/// window's sides their marks stand: clear of the frame's own corners.
const CORNER: f32 = 20.0;
const MARK_IN: f32 = 9.0;

/// The texels of a picture that takes a while to make at another size.
const LARGE: f32 = 65_536.0;

/// The columns, and the rows, of slots the Inventory shows at its own size, and the room each
/// takes in layout units.
const OWN_ACROSS: usize = 8;
pub(super) const SLOT_PITCH: f32 = 50.0;

/// A size in layout units.
type Size = (f32, f32);

/// The smallest window `id` goes, if the player can size it.
#[must_use]
pub fn least(id: WindowId) -> Option<Size> {
    let (w, h) = id.geometry().0;
    Some(match id {
        WindowId::Map => (w * 0.6, h * 0.6),
        // Six items across and four rows of them, and the buttons for a picked group.
        WindowId::Inventory => (w - 80.0, h - 200.0),
        // Its buttons in a row under each list, and half a dozen rows in the lists.
        WindowId::Vendor => (w - 120.0, h - 200.0),
        WindowId::Actions => (w - 195.0, h - 170.0),
        WindowId::Journal => (w - 80.0, h - 180.0),
        WindowId::Options => (w, h - 220.0),
        WindowId::Social => (w - 60.0, h - 90.0),
        WindowId::Allegiance => (w - 60.0, h - 120.0),
        WindowId::Trade => (w - 120.0, h - 160.0),
        // Its inscription and an administrator's commands keep their height.
        WindowId::Examine => (w - 80.0, h - 80.0),
        WindowId::Augmentations => (w - 100.0, h - 180.0),
        WindowId::BugReport => (w, h),
        WindowId::PlayerShop => (w, h - 160.0),
        _ => return None,
    })
}

/// The widest window `id` goes: past it there is nothing more to show across. Settings has one
/// width, as its rows are made for it.
fn widest(id: WindowId) -> f32 {
    match id {
        WindowId::Options => id.geometry().0 .0,
        WindowId::Examine | WindowId::PlayerShop | WindowId::Allegiance => 700.0,
        WindowId::Social | WindowId::Augmentations => 800.0,
        WindowId::Trade | WindowId::BugReport => 1000.0,
        WindowId::Actions | WindowId::Journal => 1200.0,
        _ => f32::MAX,
    }
}

/// The sizes the player gave the windows, in layout units.
#[derive(Debug, Clone, Default)]
pub struct Sizes {
    /// The sizes asked for, whatever screen they are shown on; a window not here has its own.
    given: BTreeMap<WindowId, Size>,
    /// The screen last drawn on; `None` before.
    screen: Option<Size>,
    /// The largest the Inventory goes, as its packs and columns were last drawn.
    inventory_most: Option<Size>,
    /// The window being sized, and where it is held.
    held: Option<(WindowId, Held)>,
    /// What HUD Layout's Default put aside, until it is saved or put back.
    aside: BTreeMap<WindowId, Size>,
}

impl Sizes {
    /// Give window `id` a size; `None` for its own.
    pub fn give(&mut self, id: WindowId, size: Option<Size>) {
        match size {
            Some(size) => self.given.insert(id, size),
            None => self.given.remove(&id),
        };
    }

    /// Window `id` has its own size again, as a double-click on its title or an edge asks.
    pub fn own(&mut self, id: WindowId) {
        self.give(id, None);
        self.aside.remove(&id);
        self.held = None;
    }

    /// The size window `id` is drawn at: what was asked for, brought in to the screen unless the
    /// window is `popped` out into one of its own.
    #[must_use]
    pub fn shown(&self, id: WindowId, popped: bool) -> Size {
        let own = id.geometry().0;
        let Some((lw, lh)) = least(id) else {
            return own;
        };
        let (w, h) = self.given.get(&id).copied().unwrap_or(own);
        let (sw, sh) = self
            .screen
            .filter(|_| !popped)
            .unwrap_or((f32::MAX, f32::MAX));
        let (mw, mh) = self
            .inventory_most
            .filter(|_| id == WindowId::Inventory)
            .unwrap_or((f32::MAX, f32::MAX));
        let wide = w.min(sw).min(mw).min(widest(id));
        (wide.max(lw), h.min(sh).min(mh).max(lh))
    }

    /// Note that the Inventory shows `cols` columns and its largest pack has `slots`: past the
    /// columns that show it whole at its own height, or the rows that do at these columns, there
    /// is nothing more to show.
    pub(super) fn note_inventory(&mut self, cols: usize, slots: usize) {
        let (w, h) = WindowId::Inventory.geometry().0;
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a pack's rows and columns.
        let more = |n: usize| n.saturating_sub(OWN_ACROSS) as f32 * SLOT_PITCH;
        self.inventory_most = Some((
            w + more(slots.div_ceil(OWN_ACROSS)),
            h + more(slots.div_ceil(cols.max(1))),
        ));
    }

    /// Note the screen `p` draws on.
    pub(super) fn follow_screen(&mut self, p: &Painter<'_>) {
        let k = p.scale.max(0.01);
        self.screen = Some((p.screen.0 / k, p.screen.1 / k));
    }

    /// Window `id`'s hold, while the player has it.
    fn hold(&self, id: WindowId) -> Option<Held> {
        self.held.filter(|(w, _)| *w == id).map(|(_, held)| held)
    }

    /// While window `id` is held its large pictures are stretched on the device, not made anew at
    /// each size it passes through.
    pub(super) fn drawn(&self, id: WindowId, quads: &mut [Quad]) {
        if self.hold(id).is_some() {
            for q in quads {
                q.stretched |= q.src.w * q.src.h > LARGE;
            }
        }
    }

    /// Window `id`'s size as the file of places keeps it. One HUD Layout put aside is kept until
    /// its Default is saved.
    #[must_use]
    pub fn kept(&self, id: WindowId) -> Option<(i32, i32)> {
        use pyreal_primitives::num::to_i32;
        self.aside
            .get(&id)
            .or(self.given.get(&id))
            .map(|(w, h)| (to_i32(w.round()), to_i32(h.round())))
    }

    /// Take up the size the file of places kept of window `id`.
    pub fn restore(&mut self, id: WindowId, kept: Option<(i32, i32)>) {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a window's size.
        self.give(id, kept.map(|(w, h)| (w as f32, h as f32)));
        self.aside.remove(&id);
        self.held = None;
    }

    /// The windows' own sizes, until HUD Layout is saved or put back.
    pub fn reset(&mut self) {
        self.aside.append(&mut self.given);
    }

    /// Whether HUD Layout's Default put a size aside it has not saved.
    #[must_use]
    pub fn unsaved(&self) -> bool {
        !self.aside.is_empty()
    }

    /// HUD Layout saved: the sizes stand as they are.
    pub fn save(&mut self) {
        self.aside.clear();
    }

    /// HUD Layout closed unsaved: the sizes it put aside are back.
    pub fn revert(&mut self) {
        self.given.append(&mut self.aside);
    }
}

impl Windows {
    /// Put all windows back at their default places and sizes, RynthSuite's and the plugins' too,
    /// and forget where the popped-out ones stood on the desktop.
    pub(crate) fn default_places(&mut self) {
        for s in self.states.values_mut() {
            (s.pos, s.grab) = (None, None);
        }
        self.forget_shop_places();
        self.popout_places.clear();
        self.sizes = Sizes {
            screen: self.sizes.screen,
            inventory_most: self.sizes.inventory_most,
            ..Sizes::default()
        };
        self.plugins.ui.reset_windows();
        self.plugins.places_forgotten = true;
        self.rynthai.down = None;
        let prefs = &mut self.rynthai.state.prefs;
        (prefs.at, prefs.lua, prefs.sort, prefs.oracle) = (None, None, None, [None; 3]);
        self.rynthai.save();
    }

    /// A window closed while it was held is let go.
    pub(super) fn follow_sizes(&mut self, p: &Painter<'_>) {
        self.sizes.follow_screen(p);
        if self.sizes.held.is_some_and(|(id, _)| !self.is_open(id)) {
            self.sizes.held = None;
        }
    }

    /// The size the player gives window `id` by its edges and lower corners, before its frame is
    /// drawn where `frame` puts it (else at `default_pos`, screen pixels): the edges not held stay
    /// where they are, and it goes no further than the screen.
    pub(super) fn size_by_hand(
        &mut self,
        id: WindowId,
        p: &Painter<'_>,
        ctx: &mut Ctx<'_>,
        frame: &mut WindowState,
        default_pos: (f32, f32),
    ) -> Size {
        let k = p.scale;
        let size = self.sizes.shown(id, false);
        let (x, y) = frame.pos.unwrap_or(default_pos);
        let rect = Rect::new(x, y, size.0 * k, size.1 * k);
        if let Some(held) = self.edge_doubled(id, p, ctx, rect, false) {
            self.sizes.own(id);
            let size = self.sizes.shown(id, false);
            frame.pos = Some((held.x(size.0 * k), y));
            return size;
        }
        let Some(held) = self.held_by_hand(id, p, ctx, rect, false) else {
            return size;
        };
        // What stays put says how much room the held side has.
        let wide = if held.left {
            held.rect.right()
        } else {
            p.screen.0 - held.rect.x
        };
        self.take_size(id, held, ctx, k, (wide, p.screen.1 - held.rect.y));
        let size = self.sizes.shown(id, false);
        frame.pos = Some((held.x(size.0 * k), held.rect.y));
        size
    }

    /// [`Self::size_by_hand`] for window `id` popped out into one of its own, all of `p`'s screen:
    /// the desktop's window takes the size from [`Sizes::shown`].
    pub(super) fn size_popped(&mut self, id: WindowId, p: &Painter<'_>, ctx: &mut Ctx<'_>) {
        let rect = Rect::new(0.0, 0.0, p.screen.0, p.screen.1);
        if self.edge_doubled(id, p, ctx, rect, true).is_some() {
            self.sizes.own(id);
        } else if let Some(held) = self.held_by_hand(id, p, ctx, rect, true) {
            self.take_size(id, held, ctx, p.scale, (f32::MAX, f32::MAX));
        }
    }

    /// The edge or lower corner of window `id` at `rect` double-clicked this frame, the press
    /// taken.
    fn edge_doubled(
        &self,
        id: WindowId,
        p: &Painter<'_>,
        ctx: &mut Ctx<'_>,
        rect: Rect,
        popped: bool,
    ) -> Option<Held> {
        least(id)?;
        edge_under(id, p, ctx, rect, popped).filter(|_| ctx.input.double_clicked(&rect))
    }

    /// The hold on window `id` at `rect` once the pointer has moved it, taken by a press and let
    /// go with the button.
    fn held_by_hand(
        &mut self,
        id: WindowId,
        p: &Painter<'_>,
        ctx: &mut Ctx<'_>,
        rect: Rect,
        popped: bool,
    ) -> Option<Held> {
        least(id)?;
        if self.sizes.held.is_none() && edge_under(id, p, ctx, rect, popped).is_some() {
            self.sizes.held = Held::take(p, ctx, rect, CORNER)
                .and_then(|held| sized_by(id, held))
                .map(|held| (id, held));
        }
        let held = self.sizes.hold(id)?;
        ctx.input.captured = true;
        if !ctx.input.down[0] {
            self.sizes.held = None;
        }
        (ctx.input.mouse != held.from || (!popped && rect != held.rect)).then_some(held)
    }

    /// Give window `id` the size the pointer asks for by `held`, within `room` screen pixels.
    fn take_size(&mut self, id: WindowId, held: Held, ctx: &Ctx<'_>, k: f32, room: (f32, f32)) {
        let Some(least) = least(id) else {
            return;
        };
        let (w, h) = held.asked(ctx.input.mouse);
        let own = id.geometry().0;
        let given = self.sizes.given.get(&id).copied().unwrap_or(own);
        let size = (
            if held.left || held.right {
                (w.min(room.0) / k).max(least.0)
            } else {
                given.0
            },
            if held.bottom {
                (h.min(room.1) / k).max(least.1)
            } else {
                given.1
            },
        );
        self.sizes.give(id, Some(size));
        self.sizes.aside.remove(&id);
    }

    /// The marks of window `id`'s lower corners, lit while the pointer is on an edge they move or
    /// holds it. `rect` is the window; one `popped` out has its right corner alone.
    pub(super) fn size_marks(
        &self,
        id: WindowId,
        p: &mut Painter<'_>,
        ctx: &Ctx<'_>,
        rect: Rect,
        popped: bool,
    ) {
        if least(id).is_none() {
            return;
        }
        let (side, inner) = (GRIP * p.scale, rect.inset(MARK_IN * p.scale));
        let on = self
            .sizes
            .hold(id)
            .or_else(|| edge_under(id, p, ctx, rect, popped));
        for left in [true, false] {
            if left && popped {
                continue;
            }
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

/// The edge or lower corner of window `id` at `rect` under the pointer. A desktop window's left
/// edge holds nothing: its corner stays where it is.
fn edge_under(
    id: WindowId,
    p: &Painter<'_>,
    ctx: &Ctx<'_>,
    rect: Rect,
    popped: bool,
) -> Option<Held> {
    Held::under(p, ctx, rect, CORNER)
        .filter(|held| !(popped && held.left))
        .and_then(|held| sized_by(id, held))
}

/// What `held` moves of window `id`: one of a single width is held by its foot alone.
fn sized_by(id: WindowId, held: Held) -> Option<Held> {
    if least(id).is_none_or(|(w, _)| w < widest(id)) {
        return Some(held);
    }
    held.bottom.then_some(Held {
        left: false,
        right: false,
        ..held
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: WindowId = WindowId::Map;

    #[test]
    fn a_popped_out_map_keeps_the_size_asked_for_and_one_in_the_screen_is_brought_in() {
        let mut sizes = Sizes {
            screen: Some((1600.0, 1080.0)),
            ..Sizes::default()
        };
        sizes.give(MAP, Some((2000.0, 900.0)));
        assert_eq!(sizes.shown(MAP, true), (2000.0, 900.0));
        assert_eq!(sizes.shown(MAP, false), (1600.0, 900.0));
        assert_eq!(sizes.kept(MAP), Some((2000, 900)));
        sizes.give(MAP, Some((10.0, 10.0)));
        let least = least(MAP).expect("the Map is sized");
        assert_eq!(
            (sizes.shown(MAP, true), sizes.shown(MAP, false)),
            (least, least)
        );
        sizes.give(MAP, None);
        assert_eq!(sizes.shown(MAP, false), MAP.geometry().0);
    }

    #[test]
    fn default_puts_every_size_aside_and_discard_brings_each_back() {
        let mut sizes = Sizes::default();
        sizes.give(MAP, Some((700.0, 500.0)));
        sizes.give(WindowId::Inventory, Some((800.0, 700.0)));
        sizes.reset();
        assert!(sizes.unsaved());
        for id in [MAP, WindowId::Inventory] {
            assert_eq!(sizes.shown(id, false), id.geometry().0);
        }
        assert_eq!(sizes.kept(MAP), Some((700, 500)), "kept until Save");
        sizes.revert();
        assert!(!sizes.unsaved());
        assert_eq!(sizes.shown(WindowId::Inventory, false), (800.0, 700.0));
        sizes.reset();
        sizes.save();
        assert_eq!(sizes.kept(MAP), None);
    }

    #[test]
    fn a_window_the_player_cannot_size_keeps_its_own() {
        let mut sizes = Sizes::default();
        sizes.give(WindowId::Vitae, Some((900.0, 900.0)));
        assert_eq!(least(WindowId::Vitae), None);
        assert_eq!(
            sizes.shown(WindowId::Vitae, false),
            WindowId::Vitae.geometry().0
        );
    }
}
