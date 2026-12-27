//! What is left in each corpse the player has opened, as this client last saw it.
//!
//! The server lists a corpse's contents to whoever has it open and to nobody else, so what others
//! take from a closed corpse is unknown until it is opened again. What the player takes counts
//! whenever the server says so, open or closed.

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
        Some(match self.corpse_items_seen.get(&id).map(|s| s.len()) {
            None => CorpseLoot::Unopened,
            Some(0) => CorpseLoot::Empty,
            Some(n) => CorpseLoot::Items(n),
        })
    }

    /// Remember the contents listed for `id`, if it is a corpse.
    pub(crate) fn note_corpse_contents(&mut self, id: ObjectId) {
        if !self.weenie(id).is_some_and(Weenie::is_corpse) {
            return;
        }
        if let Some(inv) = self.tables.inventories.get(id) {
            self.corpse_items_seen
                .insert(id, inv.all_contents().into_iter().collect());
        }
    }

    /// The server says `item` is in `container` or on `wielder`, so it is in no other corpse.
    /// With neither it says nothing: see [`Self::note_corpse_item_gone`].
    pub(crate) fn note_corpse_item_at(
        &mut self,
        item: ObjectId,
        container: ObjectId,
        wielder: ObjectId,
    ) {
        if container.0 == 0 && wielder.0 == 0 {
            return;
        }
        for (corpse, items) in &mut self.corpse_items_seen {
            if *corpse == container {
                items.insert(item);
            } else {
                items.remove(&item);
            }
        }
    }

    /// The server took `item` out of wherever it was. Not for the client tidying a closed corpse's
    /// items away, which are still in it.
    pub(crate) fn note_corpse_item_gone(&mut self, item: ObjectId) {
        for items in self.corpse_items_seen.values_mut() {
            items.remove(&item);
        }
    }

    /// The server deleted `id`: a corpse is forgotten, and an item leaves the corpse that is open.
    /// One from a closed corpse may only be out of the player's sight.
    pub fn note_corpse_loot_deleted(&mut self, id: ObjectId) {
        self.corpse_items_seen.remove(&id);
        if let Some(items) = self
            .ground_object
            .and_then(|open| self.corpse_items_seen.get_mut(&open))
        {
            items.remove(&id);
        }
    }
}
