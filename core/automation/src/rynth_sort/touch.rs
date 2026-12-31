//! Which items the player used lately, so sorting leaves them where they are. An item counts as
//! used when it is selected or dragged, changed packs with no move of RynthSort's, was taken off,
//! or is new in the packs just after a drop.

use std::collections::BTreeMap;

use super::packs::Packs;

/// How the player last used an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    Moved,
    Selected,
    Dragged,
    TakenOff,
    PickedUp,
    /// The player asked for it to be left alone.
    Chosen,
    /// The player sent it to a pack from RynthSort's window.
    Sent,
}

impl Touch {
    /// How the window says it.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Moved => "you moved it",
            Self::Selected => "you selected it",
            Self::Dragged => "you dragged it",
            Self::TakenOff => "you took it off",
            Self::PickedUp => "you picked it up",
            Self::Chosen => "you asked to leave it",
            Self::Sent => "you sent it there",
        }
    }
}

/// An item arriving this long after RynthSort sent it there is RynthSort's doing.
const OWN_MOVE_MS: i64 = 30_000;
/// New items this soon after a drop are the player's.
const DROP_WINDOW_MS: i64 = 3000;
/// An item missing from the reads is remembered this long.
const FORGET_MS: i64 = 60_000;
/// The longest a use is remembered.
const MAX_HOLD_MS: i64 = 60 * 60_000;

/// Where an item was at the last read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Worn,
    In(u32),
}

#[derive(Debug, Clone, Default)]
pub struct TouchWatch {
    places: BTreeMap<u32, (Place, i64)>,
    touched: BTreeMap<u32, (i64, Touch)>,
    ours: BTreeMap<u32, (u32, i64)>,
    dropped_at: Option<i64>,
    /// A first read has been made: it only learns where things are.
    primed: bool,
}

impl TouchWatch {
    /// Each item may be sorted again; a new use still counts.
    pub fn release_all(&mut self) {
        self.touched.clear();
    }

    /// This item may be sorted again; `false` when it was not held.
    pub fn release(&mut self, id: u32) -> bool {
        self.touched.remove(&id).is_some()
    }

    /// The item is left alone from now.
    pub fn hold(&mut self, id: u32, now: i64, how: Touch) {
        if id != 0 {
            self.touched.insert(id, (now, how));
        }
    }

    /// RynthSort sent the item to pack `dest`.
    pub fn own_move(&mut self, id: u32, dest: u32, now: i64) {
        self.ours.insert(id, (dest, now));
    }

    /// What is selected in the game now; only an item in the packs counts.
    pub fn selected(&mut self, id: u32, now: i64) {
        if matches!(self.places.get(&id), Some((Place::In(_), _))) {
            self.hold(id, now, Touch::Selected);
        }
    }

    /// The player drags the item.
    pub fn dragged(&mut self, id: u32, now: i64) {
        self.hold(id, now, Touch::Dragged);
    }

    /// The player dropped the item somewhere: new items just after are the player's too.
    pub fn dropped(&mut self, id: u32, now: i64) {
        self.hold(id, now, Touch::Dragged);
        self.dropped_at = Some(now);
    }

    /// A read of the packs.
    pub fn observe(&mut self, packs: &Packs, now: i64) {
        for (_, p) in packs.all() {
            for it in &p.items {
                self.see(it.id, Place::In(p.id), now);
            }
        }
        for id in &packs.worn {
            self.see(*id, Place::Worn, now);
        }
        self.primed = true;
        self.places.retain(|_, (_, seen)| now - *seen <= FORGET_MS);
        self.touched.retain(|_, (at, _)| now - *at <= MAX_HOLD_MS);
        self.ours.retain(|_, (_, at)| now - *at <= OWN_MOVE_MS);
    }

    fn see(&mut self, id: u32, place: Place, now: i64) {
        let was = self.places.insert(id, (place, now)).map(|(p, _)| p);
        if !self.primed {
            return;
        }
        match was {
            Some(was) if was == place => {}
            Some(was) => {
                let own = self
                    .ours
                    .get(&id)
                    .is_some_and(|(to, at)| Place::In(*to) == place && now - at < OWN_MOVE_MS);
                if own {
                    self.ours.remove(&id);
                } else if was == Place::Worn {
                    self.hold(id, now, Touch::TakenOff);
                } else {
                    self.hold(id, now, Touch::Moved);
                }
            }
            None => {
                if self.dropped_at.is_some_and(|t| now - t < DROP_WINDOW_MS) {
                    self.hold(id, now, Touch::PickedUp);
                }
            }
        }
    }

    /// When and how the item was last used, if that is within `hold_ms`.
    #[must_use]
    pub fn held(&self, id: u32, now: i64, hold_ms: i64) -> Option<(i64, Touch)> {
        self.touched
            .get(&id)
            .copied()
            .filter(|(at, _)| now - at < hold_ms)
    }
}
