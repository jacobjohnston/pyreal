//! The health of the creatures about, as DreamWeave sends it (`0x44570019`): monsters and pets,
//! never players. The client asks once a session (`0x44570018`); the server then answers with
//! those that are hurt, and with each change. A server from before the feed never answers.

use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::{bitfield, item_type};

use super::{take, DELTA, OFF, SNAPSHOT};
use crate::combat::Healths;

/// Asks for the health of creatures: a `u32` version and `u32` flags, 0.
pub const SUBSCRIBE: u32 = 0x4457_0018;
/// The health of creatures.
pub const UPDATE: u32 = 0x4457_0019;
/// The version of the messages read here.
pub const VERSION: u32 = 1;

/// The whole message that asks.
#[must_use]
pub fn subscribe() -> Vec<u8> {
    super::ask(SUBSCRIBE, VERSION)
}

/// A `0x44570019` body: the version, the kind and 3 spare bytes, a count, then each creature's id
/// and a byte of its health in percent. `None` when broken.
fn read(mut b: &[u8]) -> Option<(u8, Vec<(ObjectId, u8)>)> {
    let b = &mut b;
    if u32::from_le_bytes(take(b)?) != VERSION {
        return None;
    }
    let [kind, ..] = take::<4>(b)?;
    let count = u32::from_le_bytes(take(b)?);
    let mut list = Vec::new();
    // Turned off, it lists none, whatever its count.
    for _ in 0..if kind == OFF { 0 } else { count } {
        let id = ObjectId(u32::from_le_bytes(take(b)?));
        let [percent] = take(b)?;
        if percent > 100 {
            return None;
        }
        list.push((id, percent));
    }
    Some((kind, list))
}

impl Healths {
    /// Take a `0x44570019` body: a snapshot replaces every share, a change those it lists, and
    /// one at full is no longer named. A broken one, one of a kind or version not known, or a
    /// change before the first snapshot changes nothing. Whether it was taken.
    pub fn receive_dreamweave(&mut self, body: &[u8]) -> bool {
        let Some((kind, list)) = read(body) else {
            return false;
        };
        match kind {
            SNAPSHOT => self.set_sent(true),
            DELTA if self.sent() => {}
            OFF => self.set_sent(false),
            _ => return false,
        }
        for (id, percent) in list {
            if percent == 100 {
                self.forget(id);
            } else {
                self.note(id, f32::from(percent) / 100.0);
            }
        }
        true
    }
}

impl crate::World {
    /// The health share of `id` as DreamWeave sends it: one it named, or a monster it never did,
    /// which is at full. `None` for anything else, and from any other server.
    #[must_use]
    pub fn dreamweave_health(&self, id: ObjectId) -> Option<f32> {
        let sent = &self.server_feed.healths;
        sent.named(id).or_else(|| {
            let d = &self.weenie(id)?.pwd;
            let monster = d.obj_type & item_type::CREATURE != 0
                && d.bitfield & bitfield::ATTACKABLE != 0
                && d.bitfield & (bitfield::PLAYER | bitfield::CORPSE) == 0;
            sent.share(id).filter(|_| monster)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRUDGE: ObjectId = ObjectId(0x8000_0A01);
    const MITE: ObjectId = ObjectId(0xFFFF_FFF0);

    /// A `0x44570019` body of `kind` with each creature's percent.
    fn body(kind: u8, list: &[(ObjectId, u8)]) -> Vec<u8> {
        let mut b = vec![1, 0, 0, 0, kind, 0, 0, 0];
        b.extend(u32::try_from(list.len()).unwrap().to_le_bytes());
        for (id, percent) in list {
            b.extend(id.0.to_le_bytes());
            b.push(*percent);
        }
        b
    }

    #[test]
    fn the_health_is_asked_for_in_twelve_bytes_and_read_byte_by_byte() {
        assert_eq!(subscribe(), [0x18, 0, 0x57, 0x44, 1, 0, 0, 0, 0, 0, 0, 0]);
        let mut h = Healths::default();
        // A snapshot of one creature at 63 percent.
        let whole = [
            1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0x01, 0x0A, 0x00, 0x80, 63,
        ];
        assert!(h.receive_dreamweave(&whole));
        assert_eq!(h.named(DRUDGE), Some(0.63));
    }

    #[test]
    fn one_never_named_is_full_only_after_a_snapshot() {
        let mut h = Healths::default();
        assert!(!h.receive_dreamweave(&body(DELTA, &[(DRUDGE, 50)])));
        assert_eq!(h.share(DRUDGE), None, "a change before the snapshot");
        assert!(h.receive_dreamweave(&body(SNAPSHOT, &[])));
        assert_eq!((h.share(DRUDGE), h.named(DRUDGE)), (Some(1.0), None));
    }

    #[test]
    fn a_snapshot_replaces_every_share_and_a_change_only_those_it_lists() {
        let mut h = Healths::default();
        assert!(h.receive_dreamweave(&body(SNAPSHOT, &[(DRUDGE, 75), (MITE, 40)])));
        assert!(h.receive_dreamweave(&body(DELTA, &[(DRUDGE, 0)])));
        assert_eq!((h.share(DRUDGE), h.share(MITE)), (Some(0.0), Some(0.4)));
        // Healed to full, it is no longer named.
        assert!(h.receive_dreamweave(&body(DELTA, &[(MITE, 100)])));
        assert_eq!((h.share(MITE), h.named(MITE)), (Some(1.0), None));
        assert!(h.receive_dreamweave(&body(SNAPSHOT, &[(MITE, 9)])));
        assert_eq!((h.share(DRUDGE), h.share(MITE)), (Some(1.0), Some(0.09)));
    }

    #[test]
    fn a_broken_message_changes_nothing() {
        let mut h = Healths::default();
        let whole = body(SNAPSHOT, &[(DRUDGE, 75), (MITE, 40)]);
        assert!(h.receive_dreamweave(&whole));
        let kept = h.clone();
        for cut in 0..whole.len() {
            assert!(!h.receive_dreamweave(&whole[..cut]), "{cut} bytes");
        }
        let mut newer = whole.clone();
        newer[0] = 2;
        assert!(!h.receive_dreamweave(&newer), "another version");
        assert!(!h.receive_dreamweave(&body(3, &[])), "another kind");
        let over = body(DELTA, &[(DRUDGE, 10), (MITE, 101)]);
        assert!(!h.receive_dreamweave(&over), "over 100 percent");
        let mut many = body(DELTA, &[]);
        many[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!h.receive_dreamweave(&many), "a count past the bytes");
        assert_eq!(h, kept);
    }

    #[test]
    fn turned_off_it_is_as_a_world_without_it_until_the_next_snapshot() {
        let mut h = Healths::default();
        assert!(h.receive_dreamweave(&body(SNAPSHOT, &[(DRUDGE, 75)])));
        let mut off = body(OFF, &[]);
        off[8] = 3;
        assert!(h.receive_dreamweave(&off), "its count means nothing");
        assert_eq!(h, Healths::default());
        assert!(!h.receive_dreamweave(&body(DELTA, &[(DRUDGE, 50)])));
        assert_eq!(h.share(DRUDGE), None);
        assert!(h.receive_dreamweave(&body(SNAPSHOT, &[(DRUDGE, 50)])));
        assert_eq!(h.share(DRUDGE), Some(0.5));
    }
}
