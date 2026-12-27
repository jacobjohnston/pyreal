//! DreamWeave's marks for its quest givers (`0x44570004`): which people and things have a quest
//! for the character, one under way or one to turn in. The client asks once a session
//! (`0x44570003`); the server then sends them all, and later those that change.

use std::collections::BTreeMap;

use pyreal_primitives::ObjectId;

use super::take;

/// Asks for the marks: a `u32` version and `u32` flags, 0.
pub const SUBSCRIBE: u32 = 0x4457_0003;
/// The marks.
pub const UPDATE: u32 = 0x4457_0004;
/// The version of the messages read here.
pub const VERSION: u32 = 1;

/// What a quest giver has for the character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestMark {
    Available,
    InProgress,
    TurnIn,
}

impl QuestMark {
    const fn of(b: u8) -> Option<Self> {
        match b {
            1 => Some(Self::Available),
            2 => Some(Self::InProgress),
            3 => Some(Self::TurnIn),
            _ => None,
        }
    }
}

/// A quest giver as it stands now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestGiver {
    pub mark: QuestMark,
    /// The quest's title and what to do for it; empty when the server gave none.
    pub title: String,
    pub hint: String,
}

/// A quest giver as sent: what it has, and what it has from a later time on.
#[derive(Debug, Clone, PartialEq)]
struct Held {
    mark: Option<QuestMark>,
    then: Option<(f64, Option<QuestMark>)>,
    title: String,
    hint: String,
}

/// The quest givers DreamWeave marks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuestGivers {
    held: BTreeMap<ObjectId, Held>,
}

/// The whole message that asks for the marks.
#[must_use]
pub fn subscribe() -> Vec<u8> {
    super::ask(SUBSCRIBE, VERSION)
}

/// A string: its `u16` length in bytes and its UTF-8.
fn text(b: &mut &[u8]) -> Option<String> {
    let n = usize::from(u16::from_le_bytes(take(b)?));
    let (s, rest) = b.split_at_checked(n)?;
    *b = rest;
    std::str::from_utf8(s).ok().map(str::to_owned)
}

/// One entry of a body whose server's clock says `server` at `now`: its id, what it has, and by
/// its flags the time that changes and to what, and the title and hint.
fn entry(mut b: &[u8], server: u32, now: f64) -> Option<(ObjectId, Held)> {
    let b = &mut b;
    let id = ObjectId(u32::from_le_bytes(take(b)?));
    let [mark, flags] = take(b)?;
    let then = if flags & 1 == 0 {
        None
    } else {
        let at = f64::from(u32::from_le_bytes(take(b)?)) - f64::from(server);
        let [next] = take(b)?;
        Some((now + at, QuestMark::of(next)))
    };
    let (title, hint) = if flags & 2 == 0 {
        Default::default()
    } else {
        (text(b)?, text(b)?)
    };
    let held = Held {
        mark: QuestMark::of(mark),
        then,
        title,
        hint,
    };
    Some((id, held))
}

/// A body read at `now`: the version, the kind, a spare byte, a `u16` count and the server's
/// clock, then each entry after its `u16` length. `None` when broken.
fn read(mut b: &[u8], now: f64) -> Option<(u8, Vec<(ObjectId, Held)>)> {
    let b = &mut b;
    if u32::from_le_bytes(take(b)?) != VERSION {
        return None;
    }
    let [kind, _] = take(b)?;
    let count = u16::from_le_bytes(take(b)?);
    let server = u32::from_le_bytes(take(b)?);
    let mut list = Vec::new();
    for _ in 0..count {
        let n = usize::from(u16::from_le_bytes(take(b)?));
        let (one, rest) = b.split_at_checked(n)?;
        *b = rest;
        list.push(entry(one, server, now)?);
    }
    Some((kind, list))
}

impl QuestGivers {
    /// Take a `0x44570004` body at `now`: a snapshot replaces them all, a delta each one it
    /// lists. A broken one, or of a kind or version not known, changes nothing. Whether it was
    /// taken.
    pub fn receive(&mut self, body: &[u8], now: f64) -> bool {
        let Some((kind, list)) = read(body, now) else {
            return false;
        };
        match kind {
            super::SNAPSHOT | super::OFF => self.held.clear(),
            super::DELTA => {}
            _ => return false,
        }
        if kind == super::OFF {
            return true;
        }
        for (id, held) in list {
            if held.mark.is_none() && held.then.is_none() {
                self.held.remove(&id);
            } else {
                self.held.insert(id, held);
            }
        }
        true
    }

    /// What `id` has for the character at `now`.
    #[must_use]
    pub fn on(&self, id: ObjectId, now: f64) -> Option<QuestGiver> {
        let h = self.held.get(&id)?;
        let mark = match h.then {
            Some((at, next)) if now >= at => next,
            _ => h.mark,
        };
        Some(QuestGiver {
            mark: mark?,
            title: h.title.clone(),
            hint: h.hint.clone(),
        })
    }

    /// Forget `id`, which the server deleted: it is sent again with the body.
    pub fn forget(&mut self, id: ObjectId) {
        self.held.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One entry with its length: `then` is the server's time and the next mark.
    fn one(id: u32, mark: u8, then: Option<(u32, u8)>, words: Option<(&str, &str)>) -> Vec<u8> {
        let mut e = id.to_le_bytes().to_vec();
        e.extend([
            mark,
            u8::from(then.is_some()) | u8::from(words.is_some()) << 1,
        ]);
        if let Some((at, next)) = then {
            e.extend(at.to_le_bytes());
            e.push(next);
        }
        for s in words.iter().flat_map(|(t, h)| [t, h]) {
            e.extend(u16::try_from(s.len()).unwrap().to_le_bytes());
            e.extend(s.as_bytes());
        }
        let mut b = u16::try_from(e.len()).unwrap().to_le_bytes().to_vec();
        b.extend(e);
        b
    }

    /// A body of `kind` at the server's second 1000.
    fn body(kind: u8, entries: &[Vec<u8>]) -> Vec<u8> {
        let mut b = vec![1, 0, 0, 0, kind, 0];
        b.extend(u16::try_from(entries.len()).unwrap().to_le_bytes());
        b.extend(1000u32.to_le_bytes());
        b.extend(entries.concat());
        b
    }

    fn mark(q: &QuestGivers, id: u32, now: f64) -> Option<QuestMark> {
        q.on(ObjectId(id), now).map(|g| g.mark)
    }

    #[test]
    fn the_marks_are_asked_for_in_twelve_bytes() {
        assert_eq!(subscribe(), [3, 0, 0x57, 0x44, 1, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_giver_s_mark_changes_at_its_time_and_by_a_delta() {
        let mut q = QuestGivers::default();
        let title = ("A Lost Ring", "Find the ring.");
        assert!(q.receive(
            &body(
                0,
                &[
                    one(7, 1, None, Some(title)),
                    one(8, 2, Some((1060, 3)), None),
                    one(9, 0, Some((1060, 1)), None),
                ]
            ),
            50.0
        ));
        let g = q.on(ObjectId(7), 50.0).expect("a giver");
        assert_eq!(
            (g.mark, g.title.as_str(), g.hint.as_str()),
            (QuestMark::Available, title.0, title.1)
        );
        // 60 of the server's seconds on, 8's quest can be turned in and 9 has one again.
        assert_eq!(mark(&q, 8, 109.0), Some(QuestMark::InProgress));
        assert_eq!(mark(&q, 9, 109.0), None);
        assert_eq!(mark(&q, 8, 110.0), Some(QuestMark::TurnIn));
        assert_eq!(mark(&q, 9, 110.0), Some(QuestMark::Available));
        // A delta: 7 has nothing more, and 8 stays.
        assert!(q.receive(&body(1, &[one(7, 0, None, None)]), 111.0));
        assert_eq!(mark(&q, 7, 111.0), None);
        assert_eq!(mark(&q, 8, 111.0), Some(QuestMark::TurnIn));
        q.forget(ObjectId(8));
        assert_eq!(mark(&q, 8, 111.0), None);
        assert!(q.receive(&body(2, &[]), 112.0));
        assert_eq!(q, QuestGivers::default());
    }

    #[test]
    fn a_broken_message_changes_nothing() {
        let mut q = QuestGivers::default();
        let whole = body(0, &[one(7, 1, Some((1060, 3)), Some(("A", "B")))]);
        assert!(q.receive(&whole, 0.0));
        let kept = q.clone();
        for cut in 0..whole.len() {
            assert!(!q.receive(&whole[..cut], 1.0), "{cut} bytes");
        }
        assert!(!q.receive(&body(3, &[]), 1.0), "another kind");
        let mut newer = whole;
        newer[0] = 2;
        assert!(!q.receive(&newer, 1.0), "another version");
        assert_eq!(q, kept);
    }
}
