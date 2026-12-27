//! Whether DreamWeave allows automation (Rynth), by the server's word (`0x44570017`). The client
//! asks once in the world (`0x44570016`); the server then answers, and again when its setting
//! changes. No answer means it is allowed.

use super::take;

/// Asks whether automation is allowed: a `u32` version and `u32` flags, 0.
pub const SUBSCRIBE: u32 = 0x4457_0016;
/// The answer.
pub const UPDATE: u32 = 0x4457_0017;
/// The version of the messages read here.
pub const VERSION: u32 = 1;

/// Whether the server allows automation, once it has said.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rynth {
    /// `None` before the first answer.
    pub allowed: Option<bool>,
}

/// The whole message that asks.
#[must_use]
pub fn subscribe() -> Vec<u8> {
    super::ask(SUBSCRIBE, VERSION)
}

impl Rynth {
    /// Take a `0x44570017` body: the version, then flags whose first bit is allowed. A broken
    /// one, or of another version, changes nothing. Whether it was taken.
    pub fn receive(&mut self, mut body: &[u8]) -> bool {
        let b = &mut body;
        let (Some(version), Some(flags)) = (take(b), take(b)) else {
            return false;
        };
        if u32::from_le_bytes(version) != VERSION {
            return false;
        }
        self.allowed = Some(u32::from_le_bytes(flags) & 1 != 0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_s_word_on_automation_is_its_first_flag() {
        assert_eq!(subscribe(), [0x16, 0, 0x57, 0x44, 1, 0, 0, 0, 0, 0, 0, 0]);
        let mut r = Rynth::default();
        assert_eq!(r.allowed, None, "no answer means allowed");
        assert!(r.receive(&[1, 0, 0, 0, 0, 0, 0, 0]));
        assert_eq!(r.allowed, Some(false));
        assert!(r.receive(&[1, 0, 0, 0, 3, 0, 0, 0]));
        assert_eq!(r.allowed, Some(true), "other flags are not read");
        assert!(r.receive(&[1, 0, 0, 0, 2, 0, 0, 0, 9]));
        assert_eq!(r.allowed, Some(false), "bytes after the flags are not read");
    }

    #[test]
    fn a_broken_message_changes_nothing() {
        let mut r = Rynth {
            allowed: Some(false),
        };
        assert!(!r.receive(&[1, 0, 0, 0, 1, 0, 0]));
        assert!(!r.receive(&[2, 0, 0, 0, 1, 0, 0, 0]), "another version");
        assert_eq!(r.allowed, Some(false));
    }
}
