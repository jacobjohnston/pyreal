//! Messages of a server's own families that the client keeps for the interface to read: today
//! DreamWeave's (`0x4457xxxx`), which carry its quest tracker. Each is kept with a number that
//! only grows, so a reader takes the ones after the last it read; the oldest go past `KEEP`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// How many messages are kept.
pub const KEEP: usize = 64;

/// The high half of DreamWeave's opcodes.
pub const DREAMWEAVE_FAMILY: u32 = 0x4457;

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
    use super::{is_dreamweave, ServerFeed, KEEP};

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
