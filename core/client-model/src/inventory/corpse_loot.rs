//! What is left in each corpse the player has opened, as this client last saw it.
//!
//! The server lists a corpse's contents to whoever has it open and to nobody else, so the count
//! is live while the corpse is open and stands still once it is closed.

use pyreal_client_contract::view::CorpseLoot;
use pyreal_primitives::ObjectId;

use crate::weenie::Weenie;
use crate::world::World;

impl World {
    /// Whether the corpse `id` has been opened and what was left in it; `None` for anything else.
    ///
    /// A corpse the server refused to open is unopened here, though
    /// [`Self::has_corpse_been_opened`] counts it.
    #[must_use]
    pub fn corpse_loot(&self, id: ObjectId) -> Option<CorpseLoot> {
        self.weenie(id).filter(|w| w.is_corpse())?;
        Some(match self.corpse_items_seen.get(&id) {
            None => CorpseLoot::Unopened,
            Some(0) => CorpseLoot::Empty,
            Some(n) => CorpseLoot::Items(*n),
        })
    }

    /// Count the contents listed for `id`, if it is a corpse.
    pub(crate) fn note_corpse_contents(&mut self, id: ObjectId) {
        if !self.weenie(id).is_some_and(Weenie::is_corpse) {
            return;
        }
        if let Some(inv) = self.tables.inventories.get(id) {
            self.corpse_items_seen
                .insert(id, inv.items.len() + inv.containers.len());
        }
    }

    /// An item moved from `from` to `to` or to `wielder`. A closed corpse's items leave the client
    /// with no destination a while after it closes, and are still in it.
    pub(crate) fn note_corpse_item_moved(
        &mut self,
        from: ObjectId,
        to: ObjectId,
        wielder: ObjectId,
    ) {
        for id in [from, to] {
            if self.ground_object == Some(id) {
                self.note_corpse_contents(id);
            }
        }
        // The answer to a pickup can come just after the corpse closed.
        if self.ground_object != Some(from) && (to.0 != 0 || wielder.0 != 0) {
            if let Some(n) = self.corpse_items_seen.get_mut(&from) {
                *n = n.saturating_sub(1);
            }
        }
    }

    /// Forget the corpse `id`, which the server deleted.
    pub fn forget_corpse_loot(&mut self, id: ObjectId) {
        self.corpse_items_seen.remove(&id);
    }
}
