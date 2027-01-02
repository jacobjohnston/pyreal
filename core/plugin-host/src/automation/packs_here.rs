//! The wait for the packs at sign-in. The character's own list of packs comes first, then each
//! pack and item in any number of messages: until all are here a focus can't be told from an
//! absent one and the components carried can't be counted.

use pyreal_client_model::World;

/// An item the server lists and never describes is waited for this long after the last arrival,
/// seconds.
const QUIET: f64 = 5.0;

/// Whether the packs have arrived since sign-in.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PacksHere {
    here: bool,
    /// What was still to come, and since when.
    left: Option<(Option<usize>, f64)>,
}

impl PacksHere {
    /// One look at `world` at `now`; once they are here they stay so.
    pub(super) fn look(&mut self, world: &World, now: f64) -> bool {
        if !self.here {
            let left = world.carried_still_to_come();
            if self.left.is_none_or(|(was, _)| was != left) {
                self.left = Some((left, now));
            }
            self.here = left == Some(0) || self.left.is_some_and(|(_, since)| now - since >= QUIET);
        }
        self.here
    }
}

#[cfg(test)]
mod tests {
    use super::{PacksHere, QUIET};
    use pyreal_client_model::{NullSink, Qualities, Weenie, World};
    use pyreal_primitives::ObjectId;
    use pyreal_protocol::types::ContentProfile;

    const ME: ObjectId = ObjectId(0x5000_0001);
    const PACK: ObjectId = ObjectId(0x8000_0001);
    const TAPERS: ObjectId = ObjectId(0x8000_0002);

    fn comes(w: &mut World, id: ObjectId, slots: u8) {
        let mut it = Weenie::new(id);
        it.pwd.items_capacity = Some(slots);
        w.tables.weenies.insert(id, it);
    }

    fn lists(w: &mut World, holder: ObjectId, iid: ObjectId, container_properties: u32) {
        let listed = [ContentProfile {
            iid,
            container_properties,
        }];
        w.view_object_contents(holder, &listed, &mut NullSink);
    }

    /// Signed in, with one pack listed and not here.
    fn signed_in() -> World {
        let mut w = World::new();
        comes(&mut w, ME, 102);
        w.player = Some(ME);
        w.set_player_desc(Qualities::new());
        lists(&mut w, ME, PACK, 1);
        w
    }

    #[test]
    fn the_packs_are_here_once_every_pack_and_item_listed_is() {
        let mut w = signed_in();
        let mut p = PacksHere::default();
        assert!(!p.look(&w, 0.0), "the pack is to come");
        comes(&mut w, PACK, 24);
        assert!(!p.look(&w, 0.1), "its contents are to be listed");
        lists(&mut w, PACK, TAPERS, 0);
        assert!(!p.look(&w, 0.2), "the tapers are to come");
        comes(&mut w, TAPERS, 0);
        assert!(p.look(&w, 0.3));
        // Bought later, a pack isn't waited for.
        lists(&mut w, ME, ObjectId(0x8000_0009), 1);
        assert!(p.look(&w, 0.4));
    }

    #[test]
    fn an_item_listed_that_never_comes_is_waited_for_until_the_rest_has_stopped_coming() {
        let mut w = signed_in();
        let mut p = PacksHere::default();
        assert!(!p.look(&w, 0.0));
        comes(&mut w, PACK, 24);
        assert!(!p.look(&w, 4.0));
        lists(&mut w, PACK, TAPERS, 0);
        // Its contents listed, one is still to come: the count stands from the pack's arrival.
        assert!(!p.look(&w, 4.0 + QUIET - 0.1));
        assert!(p.look(&w, 4.0 + QUIET));
    }
}
