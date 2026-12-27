//! Which copy of the world the character is in. `DreamWeave` keeps several, in which one cell id is
//! different places, and says which in a `[REALM] id=.. inst=.. eph=.. name=..` line after a
//! login or a teleport into another. Where a portal stands and leads, and where a recall lands,
//! is kept with its copy.

use pyreal_navigation::{PortalSighting, Recall};

use super::Travel;

/// How long after a landing the server's word of the copy may come, seconds.
const ANSWER: f64 = 10.0;

/// What took the character somewhere.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum By {
    Portal(PortalSighting),
    /// This character's recall.
    Recall(String, Recall),
}

/// The copy of the world the character is in, as the server last said.
#[derive(Debug, Default)]
pub(super) struct CopyWatch {
    /// The copy, `0` for the ordinary one, once the server has said, and whether it is an
    /// instance of the character's own (a Thread).
    now: Option<(u32, bool)>,
    /// The copy the character was in as its last teleport began.
    left: Option<(u32, bool)>,
    idle: bool,
    /// What last took the character somewhere, and when, until the server says where that is.
    landed: Option<(By, f64)>,
}

/// The copy a `[REALM]` line names, and whether it is an instance of the character's own.
fn realm_line(line: &str) -> Option<(u32, bool)> {
    let head = line.strip_prefix("[REALM]")?.lines().next()?;
    // The name comes last and may hold anything.
    let head = head.split(" name=").next()?;
    let of = |key: &str| head.split_whitespace().find_map(|w| w.strip_prefix(key));
    let own = match of("eph=")? {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    Some((of("id=")?.parse().ok()?, own))
}

impl CopyWatch {
    /// The copy to plan from: `0` where the server says nothing of copies, and in a Thread.
    pub fn copy(&self) -> u32 {
        self.now.map_or(0, |(copy, own)| if own { 0 } else { copy })
    }

    pub fn in_thread(&self) -> bool {
        self.now.is_some_and(|(_, own)| own)
    }

    /// A frame, `idle` when no teleport is in progress.
    pub fn frame(&mut self, idle: bool) {
        if self.idle && !idle {
            self.left = self.now;
            self.landed = None;
        }
        self.idle = idle;
    }
}

impl Travel {
    /// `by` took the character where it is now: kept with the copies of the world it stands in
    /// and leads to, and again if the server says only after this that the copy changed.
    pub(super) fn landed_by(&mut self, by: By) {
        self.keep_copies(&by);
        self.copies.landed = Some((by, self.wall));
    }

    /// Read `line`, one of the server's; true when it told the copy.
    pub(super) fn told_copy(&mut self, line: &str, now: f64) -> bool {
        let Some(told) = realm_line(line) else {
            return false;
        };
        self.copies.now = Some(told);
        if let Some((by, when)) = self.copies.landed.take() {
            if now - when <= ANSWER {
                self.keep_copies(&by);
                self.save_store();
            }
        }
        true
    }

    fn keep_copies(&mut self, by: &By) {
        // Before the server has said, and into or out of a Thread, there is nothing to keep.
        let (Some((leads, false)), left) = (self.copies.now, self.copies.left) else {
            return;
        };
        match (by, left) {
            (By::Recall(character, recall), _) => {
                self.portals.set_recall_copy(character, *recall, leads);
            }
            (By::Portal(portal), Some((stands, false))) => {
                self.portals.set_copies(portal, stands, leads);
            }
            (By::Portal(_), _) => {}
        }
    }
}

#[cfg(test)]
#[path = "copies_tests.rs"]
mod tests;
