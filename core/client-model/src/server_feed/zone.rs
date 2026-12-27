//! Whether the character is in one of DreamWeave's Threads, its private copies of dungeons, by
//! the server's word (`0x44570006`). The client asks once a session (`0x44570005`); the server
//! then answers, and again as each teleport ends.

use super::take;

/// Asks whether the character is in a Thread: a `u32` version and `u32` flags, 0.
pub const SUBSCRIBE: u32 = 0x4457_0005;
/// The answer.
pub const UPDATE: u32 = 0x4457_0006;
/// The version of the messages read here.
pub const VERSION: u32 = 1;

/// Whether the character is in a Thread, once the server has said.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Zone {
    /// `None` before the first answer, and from a teleport's start to its answer.
    pub in_thread: Option<bool>,
}

/// The whole message that asks.
#[must_use]
pub fn subscribe() -> Vec<u8> {
    super::ask(SUBSCRIBE, VERSION)
}

impl Zone {
    /// Take a `0x44570006` body: the version, then flags whose first bit is a Thread. A broken
    /// one, or of another version, changes nothing. Whether it was taken.
    pub fn receive(&mut self, mut body: &[u8]) -> bool {
        let b = &mut body;
        let (Some(version), Some(flags)) = (take(b), take(b)) else {
            return false;
        };
        if u32::from_le_bytes(version) != VERSION {
            return false;
        }
        self.in_thread = Some(u32::from_le_bytes(flags) & 1 != 0);
        true
    }

    /// A teleport has begun: where it ends is not known yet.
    pub fn teleport(&mut self) {
        self.in_thread = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_teleport_leaves_the_zone_unknown_until_the_server_says() {
        assert_eq!(subscribe(), [5, 0, 0x57, 0x44, 1, 0, 0, 0, 0, 0, 0, 0]);
        let mut z = Zone::default();
        assert_eq!(z.in_thread, None);
        assert!(z.receive(&[1, 0, 0, 0, 1, 0, 0, 0]));
        assert_eq!(z.in_thread, Some(true));
        z.teleport();
        assert_eq!(z.in_thread, None);
        assert!(z.receive(&[1, 0, 0, 0, 2, 0, 0, 0]));
        assert_eq!(z.in_thread, Some(false), "another flag");
    }

    #[test]
    fn a_broken_message_changes_nothing() {
        let mut z = Zone::default();
        assert!(!z.receive(&[1, 0, 0, 0, 1, 0, 0]));
        assert!(!z.receive(&[2, 0, 0, 0, 1, 0, 0, 0]), "another version");
        assert_eq!(z, Zone::default());
    }
}
