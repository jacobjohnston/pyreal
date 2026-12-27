//! Messages of a server's own families that the client keeps for the interface to read: today
//! DreamWeave's (`0x4457xxxx`), which carry its quest tracker. Each is kept with a number that
//! only grows, so a reader takes the ones after the last it read; the oldest go past `KEEP`.
//! Its debuffs on creatures (`0x44570013`) are read here instead, into `Debuffs`, and its marks
//! for quest givers (`0x44570004`), its word on Threads (`0x44570006`), its word on automation
//! (`0x44570017`) and the health of creatures (`0x44570019`) in `quest_givers`, `zone`, `rynth`
//! and `healths`.

pub mod healths;
pub mod quest_givers;
pub mod rynth;
pub mod zone;

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use pyreal_primitives::ObjectId;

/// How many messages are kept.
pub const KEEP: usize = 64;

/// The high half of DreamWeave's opcodes.
pub const DREAMWEAVE_FAMILY: u32 = 0x4457;

/// Asks for the debuffs on creatures, once a session: a `u32` version and `u32` flags, 0.
pub const DEBUFFS_SUBSCRIBE: u32 = 0x4457_0012;
/// The debuffs on creatures.
pub const DEBUFFS_UPDATE: u32 = 0x4457_0013;
/// The version of the debuff messages read here.
pub const DEBUFFS_VERSION: u32 = 1;

/// Numbers across every world of the process, so a new session never repeats one.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// One message: its number, its opcode and its body after the opcode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedMessage {
    pub seq: u64,
    pub opcode: u32,
    pub body: Arc<[u8]>,
}

/// The messages kept.
#[derive(Debug, Clone, Default)]
pub struct ServerFeed {
    messages: VecDeque<FeedMessage>,
    /// The session is on DreamWeave: its messages may be sent.
    pub dreamweave: bool,
    /// The debuffs on creatures, once asked for.
    pub debuffs: Debuffs,
    /// The health of the monsters and pets about, once asked for. Kept apart from
    /// [`crate::World::healths`], which has players' too.
    pub healths: crate::combat::Healths,
    /// The quest givers' marks, once asked for.
    pub quest_givers: quest_givers::QuestGivers,
    /// Whether the character is in a Thread, once asked.
    pub zone: zone::Zone,
    /// Whether the server allows automation, once asked.
    pub rynth: rynth::Rynth,
}

/// A debuff on a creature: its spell and when it ends, `None` for one with no end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedDebuff {
    pub spell: u32,
    pub ends: Option<f64>,
}

/// Everyone's debuffs on the creatures about, as DreamWeave sends them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Debuffs {
    /// The server sends them: it has answered, and has not since said they are off.
    sent: bool,
    on: BTreeMap<ObjectId, Vec<FeedDebuff>>,
}

/// The whole message that asks for the debuffs.
#[must_use]
pub fn subscribe_debuffs() -> Vec<u8> {
    ask(DEBUFFS_SUBSCRIBE, DEBUFFS_VERSION)
}

/// A message that asks for a feed: its opcode, a `u32` version and `u32` flags, 0.
fn ask(opcode: u32, version: u32) -> Vec<u8> {
    [opcode, version, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect()
}

/// A feed's kinds of update: all of it, what changed, or that the server has it off.
const SNAPSHOT: u8 = 0;
const DELTA: u8 = 1;
const OFF: u8 = 2;

/// The next `N` bytes of `b`, which moves past them.
fn take<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
    let (head, rest) = b.split_first_chunk::<N>()?;
    *b = rest;
    Some(*head)
}

/// Each creature a `0x44570013` body lists with its debuffs, after its kind.
type Update = (u8, Vec<(ObjectId, Vec<FeedDebuff>)>);

/// A `0x44570013` body read at `now`: the version, the kind and 3 spare bytes, a count, then for
/// each creature its id, a `u16` count and each spell with its seconds left. `None` when broken.
fn read_debuffs(mut b: &[u8], now: f64) -> Option<Update> {
    let b = &mut b;
    if u32::from_le_bytes(take(b)?) != DEBUFFS_VERSION {
        return None;
    }
    let [kind, ..] = take::<4>(b)?;
    let count = u32::from_le_bytes(take(b)?);
    let mut list = Vec::new();
    for _ in 0..count {
        let id = ObjectId(u32::from_le_bytes(take(b)?));
        let n = u16::from_le_bytes(take(b)?);
        let mut debuffs = Vec::new();
        for _ in 0..n {
            let spell = u32::from_le_bytes(take(b)?);
            let left = f32::from_le_bytes(take(b)?);
            // Below 0 or not a number is one with no end, and 0 is over already.
            let ends = (left >= 0.0).then(|| now + f64::from(left));
            if left != 0.0 {
                debuffs.push(FeedDebuff { spell, ends });
            }
        }
        list.push((id, debuffs));
    }
    Some((kind, list))
}

impl Debuffs {
    /// Take a `0x44570013` body at `now`: a snapshot replaces them all, a delta those of each
    /// creature it lists. A broken one, or of a kind or version not known, changes nothing.
    /// Whether it was taken.
    pub fn receive(&mut self, body: &[u8], now: f64) -> bool {
        let Some((kind, list)) = read_debuffs(body, now) else {
            return false;
        };
        match kind {
            SNAPSHOT => self.on.clear(),
            DELTA => {}
            OFF => {
                *self = Self::default();
                return true;
            }
            _ => return false,
        }
        self.sent = true;
        for (id, debuffs) in list {
            if debuffs.is_empty() {
                self.on.remove(&id);
            } else {
                self.on.insert(id, debuffs);
            }
        }
        true
    }

    /// Whether the server sends them.
    #[must_use]
    pub const fn sent(&self) -> bool {
        self.sent
    }

    /// The debuffs on `id` at `now`: each spell and its seconds left, `None` for one with no end.
    pub fn on(&self, id: ObjectId, now: f64) -> impl Iterator<Item = (u32, Option<f64>)> + '_ {
        self.on
            .get(&id)
            .into_iter()
            .flatten()
            .filter(move |d| d.ends.is_none_or(|e| e > now))
            .map(move |d| (d.spell, d.ends.map(|e| e - now)))
    }

    /// Forget `id`, which the server deleted. One the client let go on its own is kept, as the
    /// server goes on sending what changes on it.
    pub fn forget(&mut self, id: ObjectId) {
        self.on.remove(&id);
    }
}

/// Whether `opcode` is one of DreamWeave's own.
#[must_use]
pub const fn is_dreamweave(opcode: u32) -> bool {
    opcode >> 16 == DREAMWEAVE_FAMILY
}

impl ServerFeed {
    /// Keep a message.
    pub fn push(&mut self, opcode: u32, body: &[u8]) {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        self.messages.push_back(FeedMessage {
            seq,
            opcode,
            body: Arc::from(body),
        });
        while self.messages.len() > KEEP {
            self.messages.pop_front();
        }
    }

    /// The messages numbered after `seen`.
    pub fn after(&self, seen: u64) -> impl Iterator<Item = &FeedMessage> {
        self.messages.iter().filter(move |m| m.seq > seen)
    }
}

#[cfg(test)]
mod tests {
    use super::{is_dreamweave, subscribe_debuffs, Debuffs, ServerFeed, KEEP};
    use pyreal_primitives::ObjectId;

    /// A `0x44570013` body of `kind` with each creature's spells and seconds left.
    fn body(kind: u8, list: &[(u32, &[(u32, f32)])]) -> Vec<u8> {
        let mut b = vec![1, 0, 0, 0, kind, 0, 0, 0];
        b.extend(u32::try_from(list.len()).unwrap().to_le_bytes());
        for (id, spells) in list {
            b.extend(id.to_le_bytes());
            b.extend(u16::try_from(spells.len()).unwrap().to_le_bytes());
            for (spell, left) in *spells {
                b.extend(spell.to_le_bytes());
                b.extend(left.to_le_bytes());
            }
        }
        b
    }

    fn on(d: &Debuffs, id: u32, now: f64) -> Vec<(u32, Option<f64>)> {
        d.on(ObjectId(id), now).collect()
    }

    #[test]
    fn the_debuffs_are_asked_for_in_twelve_bytes() {
        assert_eq!(
            subscribe_debuffs(),
            [0x12, 0, 0x57, 0x44, 1, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn a_snapshot_replaces_the_debuffs_and_a_delta_only_those_it_lists() {
        let mut d = Debuffs::default();
        assert!(!d.sent());
        assert!(d.receive(
            &body(0, &[(7, &[(1234, 30.0), (5000, 12.5)]), (8, &[(2, -1.0)])]),
            100.0
        ));
        assert!(d.sent());
        assert_eq!(on(&d, 7, 110.0), [(1234, Some(20.0)), (5000, Some(2.5))]);
        assert_eq!(on(&d, 7, 113.0), [(1234, Some(17.0))], "one ran out");
        assert_eq!(on(&d, 8, 9000.0), [(2, None)], "no end");
        // A delta: 7's are replaced and 8's stay, then none are left on 7.
        assert!(d.receive(&body(1, &[(7, &[(9, f32::NAN), (10, 0.0)])]), 120.0));
        assert_eq!(on(&d, 7, 120.0), [(9, None)]);
        assert!(d.receive(&body(1, &[(7, &[])]), 121.0));
        assert!(on(&d, 7, 121.0).is_empty());
        assert_eq!(on(&d, 8, 121.0), [(2, None)]);
        d.forget(ObjectId(8));
        assert!(on(&d, 8, 121.0).is_empty());
        // A snapshot with none on 9 clears 9's.
        assert!(d.receive(&body(1, &[(9, &[(3, 60.0)])]), 122.0));
        assert!(d.receive(&body(0, &[]), 123.0));
        assert!(d.sent() && on(&d, 9, 123.0).is_empty());
    }

    #[test]
    fn debuffs_turned_off_are_forgotten_and_a_broken_message_changes_nothing() {
        let mut d = Debuffs::default();
        let whole = body(0, &[(7, &[(1234, 30.0)])]);
        assert!(d.receive(&whole, 0.0));
        let kept = d.clone();
        for cut in 0..whole.len() {
            assert!(!d.receive(&whole[..cut], 1.0), "{cut} bytes");
        }
        let mut newer = whole.clone();
        newer[0] = 2;
        assert!(!d.receive(&newer, 1.0), "another version");
        assert!(!d.receive(&body(3, &[]), 1.0), "another kind");
        let mut many = body(1, &[]);
        many[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!d.receive(&many, 1.0), "a count past the bytes");
        assert_eq!(d, kept);
        assert!(d.receive(&body(2, &[]), 1.0));
        assert!(!d.sent() && on(&d, 7, 1.0).is_empty());
    }

    #[test]
    fn messages_are_read_once_by_number_and_the_oldest_go() {
        let mut f = ServerFeed::default();
        f.push(0x4457_000D, &[1, 2]);
        let first = f.after(0).next().expect("kept").seq;
        f.push(0x4457_0006, &[3]);
        let later: Vec<u32> = f.after(first).map(|m| m.opcode).collect();
        assert_eq!(later, [0x4457_0006]);
        for _ in 0..KEEP {
            f.push(0x4457_0008, &[]);
        }
        assert_eq!(f.after(0).count(), KEEP);
        assert!(is_dreamweave(0x4457_000D) && !is_dreamweave(0x0000_F7B0));
    }
}
