//! Open Inventory With Shop: the player's Inventory window opens on the main pack as a vendor's
//! Shop window does, and closes with it.
//!
//! Each window opens where the player last had it. Where the two would overlap, one the player has
//! not placed stands beside the other until the shop closes, and the place it had is the one kept;
//! with both placed neither moves, and the Shop window is the one in front.
//!
//! The Inventory window stays open once the player moves it, sizes it, pops it out or docks it, or
//! closes it and opens it again. Selling out of it does not keep it open: that is what it was
//! opened for. A shop a plugin or RynthSuite opened opens no Inventory window.

use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::paint::Painter;

/// The room left between the two windows, in layout units.
const GAP: f32 = 8.0;

/// How far two places may be apart and still be one: a place kept in whole pixels, or one the
/// window system rounds.
const NEAR: f32 = 2.0;

/// What was done for the shop open now.
#[derive(Debug, Default)]
pub struct ShopBag {
    /// A shop is open, and it has been looked at.
    shop: bool,
    /// The Inventory window as it was opened, while it is the shop's to close.
    opened: Option<Opened>,
    /// The windows given a place for the shop.
    placed: Vec<Placed>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Opened {
    /// Where it opened in the game's window, in screen pixels.
    stood: (f32, f32),
    popped: bool,
    size: Option<(i32, i32)>,
    /// Where it stands on the desktop, popped out, once its window says.
    at: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Placed {
    id: WindowId,
    /// The place it had, and the one it was given, in screen pixels.
    before: Option<(f32, f32)>,
    given: (f32, f32),
}

fn near(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() <= NEAR && (a.1 - b.1).abs() <= NEAR
}

/// `r` brought onto a screen `screen` big, as a window is.
fn on_screen(r: Rect, screen: (f32, f32)) -> Rect {
    Rect::new(
        r.x.min(screen.0 - r.w).max(0.0),
        r.y.min(screen.1 - r.h).max(0.0),
        r.w,
        r.h,
    )
}

/// How much of `a` is under `b`, in square pixels.
fn overlap(a: &Rect, b: &Rect) -> f32 {
    a.intersect(b).map_or(0.0, |r| r.w * r.h)
}

/// Where window `r` stands to be used beside `other`: on the side that hides the least, the
/// nearest to where it is.
fn beside(r: Rect, other: Rect, gap: f32, screen: (f32, f32)) -> Rect {
    let sides = [
        (other.right() + gap, r.y),
        (other.x - gap - r.w, r.y),
        (r.x, other.bottom() + gap),
        (r.x, other.y - gap - r.h),
    ];
    let cost = |s: &Rect| (overlap(s, &other), (s.x - r.x).abs() + (s.y - r.y).abs());
    sides
        .into_iter()
        .map(|(x, y)| on_screen(Rect::new(x, y, r.w, r.h), screen))
        .min_by(|a, b| {
            let (a, b) = (cost(a), cost(b));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
        .unwrap_or(r)
}

impl Windows {
    /// The Inventory window for the vendor's shop open now: opened as the shop opens, before the
    /// Shop window, and closed as the shop closes.
    pub(super) fn follow_shop_bag(&mut self, p: &Painter<'_>, state: &GameState, now: f64) {
        let shop = state.shop.as_ref().is_some_and(|s| s.open);
        if !shop {
            self.forget_shop_bag();
            return;
        }
        if !std::mem::replace(&mut self.shop_bag.shop, true) {
            self.open_shop_bag(p, state, now);
            return;
        }
        self.note_shop_bag_kept();
    }

    fn open_shop_bag(&mut self, p: &Painter<'_>, state: &GameState, now: f64) {
        let hidden = |id| self.retail_hidden.contains(&id) || !self.offers(id);
        if !self.shop_opens_inventory
            || state.shop_on_behalf
            || self.is_open(WindowId::Inventory)
            || hidden(WindowId::Inventory)
            || hidden(WindowId::Vendor)
        {
            return;
        }
        self.inventory_bag = 0;
        self.place_beside_shop(p);
        let stood = self.stands(WindowId::Inventory, p).0;
        self.open(WindowId::Inventory, now);
        self.shop_bag.opened = Some(Opened {
            stood: (stood.x, stood.y),
            popped: self.is_popped(WindowId::Inventory),
            size: self.sizes.kept(WindowId::Inventory),
            at: self.popout_places.get(&WindowId::Inventory).copied(),
        });
    }

    /// What the player did with the windows since: one they moved stands where they put it, and an
    /// Inventory window they arranged is theirs to close.
    fn note_shop_bag_kept(&mut self) {
        // Only what is in the player's hand: one brought onto a smaller screen is not moved.
        let dragged = |id, from| {
            let s = self.state(id);
            s.grab.is_some() && s.pos.is_some_and(|at| !near(at, from))
        };
        let placed = &self.shop_bag.placed;
        let left = placed.iter().filter(|w| !dragged(w.id, w.given)).copied();
        let left: Vec<Placed> = left.collect();
        let id = WindowId::Inventory;
        let opened = self.shop_bag.opened;
        let pulled = opened.is_some_and(|o| dragged(id, o.stood));
        self.shop_bag.placed = left;
        let Some(opened) = opened else {
            return;
        };
        if !self.is_open(id) {
            self.shop_bag.opened = None;
            self.put_back(Some(id));
            return;
        }
        let at = self.popout_places.get(&id).copied();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a place on the desktop.
        let whole = |(x, y): (i32, i32)| (x as f32, y as f32);
        let carried = opened.popped
            && opened
                .at
                .zip(at)
                .is_some_and(|(a, b)| !near(whole(a), whole(b)));
        let arranged = pulled
            || carried
            || opened.popped != self.is_popped(id)
            || opened.size != self.sizes.kept(id);
        self.shop_bag.opened = (!arranged).then_some(Opened { at, ..opened });
        if arranged {
            self.shop_bag.placed.retain(|w| w.id != id);
        }
    }

    /// Whether the Inventory window is up for the shop alone: it takes no focus by opening, and is
    /// not kept as a window the player left open.
    pub(super) fn is_shop_bag(&self, id: WindowId) -> bool {
        id == WindowId::Inventory && self.shop_bag.opened.is_some()
    }

    /// Where window `id` is kept as standing: for one given a place for the shop, the place it had.
    pub(super) fn kept_at(&self, id: WindowId) -> Option<(f32, f32)> {
        match self.shop_bag.placed.iter().find(|w| w.id == id) {
            Some(w) => w.before,
            None => self.states.get(&id).and_then(|s| s.pos),
        }
    }

    /// The shop closed, or the player left the world with it open: its Inventory window closes,
    /// and the windows given a place for it go back.
    pub(super) fn forget_shop_bag(&mut self) {
        if std::mem::take(&mut self.shop_bag.shop) {
            if self.shop_bag.opened.take().is_some() {
                self.close(WindowId::Inventory);
            }
            self.put_back(None);
        }
    }

    /// Every window is put back at its default place: none has another to go back to.
    pub(super) fn forget_shop_places(&mut self) {
        self.shop_bag.placed.clear();
    }

    /// The windows given a place for the shop, or `only` one of them, back where they were.
    fn put_back(&mut self, only: Option<WindowId>) {
        for w in std::mem::take(&mut self.shop_bag.placed) {
            if only.is_some_and(|id| id != w.id) {
                self.shop_bag.placed.push(w);
            } else if let Some(s) = self.states.get_mut(&w.id) {
                s.pos = w.before;
            }
        }
    }

    /// Give the Shop and Inventory windows places beside one another where they would overlap,
    /// moving only one the player has not placed.
    fn place_beside_shop(&mut self, p: &Painter<'_>) {
        let (shop, bag) = (WindowId::Vendor, WindowId::Inventory);
        if self.is_popped(shop) || self.is_popped(bag) {
            return;
        }
        let (shop_at, shop_own) = self.stands(shop, p);
        let (bag_at, bag_own) = self.stands(bag, p);
        if overlap(&shop_at, &bag_at) <= 0.0 {
            return;
        }
        let gap = GAP * p.scale;
        match (shop_own, bag_own) {
            (true, true) => {
                let shop_to = beside(shop_at, bag_at, gap, p.screen);
                self.give_place(shop, shop_to);
                if overlap(&shop_to, &bag_at) > 0.0 {
                    self.give_place(bag, beside(bag_at, shop_to, gap, p.screen));
                }
            }
            (true, false) => self.give_place(shop, beside(shop_at, bag_at, gap, p.screen)),
            (false, true) => self.give_place(bag, beside(bag_at, shop_at, gap, p.screen)),
            (false, false) => {}
        }
    }

    /// Where window `id` would open, and whether that is its own place: not one the player, or a
    /// plugin, put it at.
    fn stands(&self, id: WindowId, p: &Painter<'_>) -> (Rect, bool) {
        let ((w, h), (x, y)) = self.geometry_of(id);
        let k = p.scale;
        let own = on_screen(Rect::new(x * k, y * k, w * k, h * k), p.screen);
        let plugin = self.retail_at.get(&id).copied();
        match plugin.or_else(|| self.state(id).pos) {
            None => (own, true),
            Some((x, y)) => {
                let at = on_screen(Rect::new(x, y, own.w, own.h), p.screen);
                let left = plugin.is_none() && near((at.x, at.y), (own.x, own.y));
                (at, left)
            }
        }
    }

    fn give_place(&mut self, id: WindowId, to: Rect) {
        let s = self.states.entry(id).or_default();
        let given = (to.x, to.y);
        self.shop_bag.placed.push(Placed {
            id,
            before: s.pos,
            given,
        });
        s.pos = Some(given);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_goes_beside_another_on_the_side_that_hides_least() {
        let screen = (1440.0, 1080.0);
        let bag = Rect::new(900.0, 220.0, 540.0, 542.0);
        let shop = Rect::new(240.0, 140.0, 820.0, 574.0);
        let to = beside(shop, bag, 8.0, screen);
        assert_eq!(
            (to.x, to.y),
            (72.0, 140.0),
            "on its left, level with itself"
        );
        assert!(overlap(&to, &bag) <= 0.0);
        // In the middle of a short screen neither side has the room: the least is hidden.
        let bag = Rect::new(450.0, 220.0, 540.0, 542.0);
        let to = beside(shop, bag, 8.0, screen);
        assert!(overlap(&to, &bag) < overlap(&shop, &bag));
        assert!(to.x >= 0.0 && to.right() <= screen.0);
    }
}
