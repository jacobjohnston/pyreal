//! The shortcuts this computer keeps for a character, because the world's server does not: those
//! past the game's eighteen slots, and on a 1999 world those past its ninth. Kept per world and
//! character, in a small text file in the client's settings folder: each line is `slot=id`, the
//! slot counted from 1 and the item's id in hexadecimal.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyreal_primitives::ObjectId;

use crate::ui::panels::command_buttons::BAR_SLOTS;

/// The shortcuts as the file has them, by slot from 0, and the file.
#[derive(Debug, Default)]
pub struct KeptShortcuts {
    slots: BTreeMap<usize, ObjectId>,
    path: Option<PathBuf>,
}

impl KeptShortcuts {
    /// Read the shortcuts kept for character `name` on the world at `address` in `dir`.
    pub fn load(
        &mut self,
        dir: Option<&Path>,
        address: &str,
        name: &str,
    ) -> &BTreeMap<usize, ObjectId> {
        self.path = dir.map(|d| d.join(file_name(address, name)));
        self.slots = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        &self.slots
    }

    /// Keep `slots`, what the bar holds now, when they are not what the file has.
    pub fn follow(&mut self, slots: BTreeMap<usize, ObjectId>) {
        if self.slots == slots {
            return;
        }
        self.slots = slots;
        if let Some(path) = &self.path {
            if let Err(e) = std::fs::write(path, to_text(&self.slots)) {
                tracing::warn!("the shortcut bar's later slots were not kept: {e}");
            }
        }
    }
}

/// The file, in the settings folder, a character's kept shortcuts are in.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    format!("horizon-shortcuts-{}-{}.txt", safe(address), safe(name))
}

/// The shortcuts a file holds; a line it cannot read, or a slot off the bar, is left out.
#[must_use]
pub fn parse(text: &str) -> BTreeMap<usize, ObjectId> {
    text.lines()
        .filter_map(|line| {
            let (slot, id) = line.split_once('=')?;
            let slot = slot.trim().parse::<usize>().ok()?.checked_sub(1)?;
            let id = u32::from_str_radix(id.trim(), 16).ok()?;
            (slot < BAR_SLOTS as usize && id != 0).then_some((slot, ObjectId(id)))
        })
        .collect()
}

/// The file's text for `slots`.
#[must_use]
pub fn to_text(slots: &BTreeMap<usize, ObjectId>) -> String {
    slots
        .iter()
        .map(|(slot, id)| format!("{}={:08X}\n", slot + 1, id.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_shortcuts_read_back_what_was_written_and_a_slot_off_the_bar_is_left_out() {
        let slots = BTreeMap::from([(18, ObjectId(0x8000_00A1)), (35, ObjectId(0x8000_00B2))]);
        let text = to_text(&slots);
        assert_eq!(text, "19=800000A1\n36=800000B2\n");
        let read = parse(&format!("{text}37=80000001\n0=80000001\n20=0\nnonsense\n"));
        assert_eq!(read, slots);
    }

    #[test]
    fn each_character_s_shortcuts_come_back_from_their_own_file() {
        let dir = std::env::temp_dir().join(format!("pyreal-shortcuts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the folder");
        let alpha = BTreeMap::from([(20, ObjectId(7))]);
        let mut kept = KeptShortcuts::default();
        assert!(kept.load(Some(&dir), "world:9000", "Alpha").is_empty());
        kept.follow(alpha.clone());
        // Another character starts with none, and leaves the first one's alone.
        assert!(kept.load(Some(&dir), "world:9000", "Beta").is_empty());
        kept.follow(BTreeMap::from([(30, ObjectId(9))]));
        assert_eq!(*kept.load(Some(&dir), "world:9000", "Alpha"), alpha);
        // Emptied, it stays empty.
        kept.follow(BTreeMap::new());
        assert!(kept.load(Some(&dir), "world:9000", "Alpha").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
