//! The shortcut slots an interface keeps for the character on this computer: those past the
//! game's eighteen, which no server is asked to hold, and on a 1999 world those past the nine its
//! server holds. They fill, move and empty as the game's slots do, with nothing sent for the
//! ones past the eighteenth.

use std::collections::BTreeMap;

use pyreal_client_model::player::SHORTCUT_SLOTS;
use pyreal_primitives::ObjectId;

use super::Interaction;

/// The shortcut slots a 1999 server holds; it forgets a shortcut in any slot after them.
pub const SLOTS_1999: usize = 9;

/// The most slots an interface's bar can have: one for each bit of
/// [`Interaction::held_shortcut_slots`].
pub const MOST_SLOTS: usize = 64;

/// The shortcuts past the game's slots.
#[derive(Debug, Default)]
pub struct MoreShortcuts {
    /// How many slots the interface's bar shows, the game's among them; `0` until it says.
    shown: usize,
    slots: BTreeMap<usize, ObjectId>,
    /// Those kept for the character were put back this session.
    restored: bool,
}

impl Interaction {
    /// The interface's bar shows `slots` slots in all. One past the game's that it stops showing
    /// keeps its shortcut.
    pub fn show_shortcut_slots(&mut self, slots: usize) {
        self.more_shortcuts.shown = slots.min(MOST_SLOTS);
    }

    /// One past the last slot a shortcut can be put in: the game's, and any more the interface
    /// shows.
    pub(super) fn shortcut_slots(&self) -> usize {
        self.more_shortcuts.shown.max(SHORTCUT_SLOTS)
    }

    /// The object in shortcut slot `slot`, the game's or one past them.
    #[must_use]
    pub fn shortcut_at(&self, slot: usize, game: &pyreal_client_model::World) -> Option<ObjectId> {
        if slot < SHORTCUT_SLOTS {
            game.player_system.shortcut_at(slot)
        } else {
            self.more_shortcuts.slots.get(&slot).copied()
        }
    }

    /// The slot holding `item`, the game's first; one the interface does not show counts too.
    #[must_use]
    pub fn shortcut_slot_of(
        &self,
        item: ObjectId,
        game: &pyreal_client_model::World,
    ) -> Option<usize> {
        game.player_system.shortcut_slot_of(item).or_else(|| {
            let mut slots = self.more_shortcuts.slots.iter();
            slots.find(|(_, id)| **id == item).map(|(slot, _)| *slot)
        })
    }

    /// Whether shortcut slot `slot` can take a shortcut: there, empty, and not held by the
    /// interface.
    pub(super) fn shortcut_free(&self, slot: usize, game: &pyreal_client_model::World) -> bool {
        let empty = if slot < SHORTCUT_SLOTS {
            game.player_system.shortcut_empty(slot)
        } else {
            slot < self.shortcut_slots() && !self.more_shortcuts.slots.contains_key(&slot)
        };
        empty && self.held_shortcut_slots >> slot & 1 == 0
    }

    /// Put `item` in slot `slot`, one past the game's.
    pub(super) fn put_more_shortcut(&mut self, slot: usize, item: ObjectId) {
        self.more_shortcuts.slots.insert(slot, item);
    }

    /// Empty every slot past the game's holding `item`; the first of them.
    pub(super) fn drop_more_shortcut(&mut self, item: ObjectId) -> Option<usize> {
        let slots = &mut self.more_shortcuts.slots;
        let first = slots.iter().find(|(_, id)| **id == item).map(|(s, _)| *s);
        slots.retain(|_, id| *id != item);
        first
    }

    /// The shortcuts this computer keeps, by slot: those past the game's, and on a 1999 world
    /// those its server forgets.
    #[must_use]
    pub fn kept_shortcuts(&self, game: &pyreal_client_model::World) -> BTreeMap<usize, ObjectId> {
        let mut kept = self.more_shortcuts.slots.clone();
        if self.wire_1999 {
            kept.extend(
                (SLOTS_1999..SHORTCUT_SLOTS)
                    .filter_map(|n| Some((n, game.player_system.shortcut_at(n)?))),
            );
        }
        kept
    }

    /// Whether [`Self::restore_shortcuts`] ran for the character in the world.
    #[must_use]
    pub fn shortcuts_restored(&self) -> bool {
        self.more_shortcuts.restored
    }

    /// Put back the shortcuts this computer kept for the character who entered, with nothing sent.
    /// One the server holds stays where the server has it, and a slot the server filled stays its.
    pub fn restore_shortcuts(
        &mut self,
        kept: &BTreeMap<usize, ObjectId>,
        game: &mut pyreal_client_model::World,
    ) {
        self.more_shortcuts.slots.clear();
        self.more_shortcuts.restored = true;
        for (&slot, &item) in kept {
            if item.0 == 0 || slot >= MOST_SLOTS || self.shortcut_slot_of(item, game).is_some() {
                continue;
            }
            if slot >= SHORTCUT_SLOTS {
                self.put_more_shortcut(slot, item);
            } else if self.wire_1999
                && slot >= SLOTS_1999
                && game.player_system.shortcut_empty(slot)
            {
                game.player_system
                    .add_shortcut(pyreal_protocol::login::ShortCutData {
                        index: i32::try_from(slot).unwrap_or(-1),
                        object_id: item,
                        spell_id: 0,
                    });
            }
        }
    }
}
