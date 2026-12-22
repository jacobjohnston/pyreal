//! Which of the Spellbook's filters are off, each school's tab with its own levels and its own
//! kinds of spell. They are the client's alone, kept for each character in a small file.

use std::path::{Path, PathBuf};

use super::spells::SCHOOLS;

/// What is off on one school's tab: a bit for each level from I, and one for each of the school's
/// own filters in their order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Off {
    pub levels: u16,
    pub own: u16,
}

/// Level `level`'s bit; none for what is no level.
#[must_use]
pub const fn level_bit(level: u32) -> u16 {
    if level >= 1 && level <= 9 {
        1 << (level - 1)
    } else {
        0
    }
}

/// Each tab's filters that are off, and where they are kept.
#[derive(Debug, Default)]
pub struct SpellFilters {
    off: [Off; SCHOOLS.len()],
    path: Option<PathBuf>,
    loaded_for: Option<String>,
}

impl SpellFilters {
    /// What is off on school tab `tab`.
    #[must_use]
    pub fn off(&self, tab: usize) -> Off {
        self.off[tab]
    }

    /// Set what is off on school tab `tab`.
    pub fn set(&mut self, tab: usize, off: Off) {
        if self.off[tab] != off {
            self.off[tab] = off;
            self.save();
        }
    }

    /// The filters for character `name` on the world at `address`, read from `dir` once per
    /// character. With no folder they last until the next character.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        self.off = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        self.loaded_for = Some(key);
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, to_text(&self.off)));
        if let Err(e) = written {
            tracing::warn!("the Spellbook's filters were not kept: {e}");
        }
    }
}

/// The file a character's Spellbook filters are kept in, beside its marks.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    super::marks::file_name(address, name).replacen("horizon-marks-", "horizon-spellbook-", 1)
}

/// The file's text: `School levels own`, a line each, the bits that are off in hexadecimal.
fn to_text(off: &[Off; SCHOOLS.len()]) -> String {
    SCHOOLS
        .iter()
        .zip(off)
        .map(|((school, _), o)| format!("{school} {:x} {:x}\n", o.levels, o.own))
        .collect()
}

/// What a file's text says is off; a line it cannot read leaves its school's all on.
fn parse(text: &str) -> [Off; SCHOOLS.len()] {
    let mut off = [Off::default(); SCHOOLS.len()];
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let tab = words
            .next()
            .and_then(|w| SCHOOLS.iter().position(|(school, _)| *school == w));
        let mut bits = || u16::from_str_radix(words.next()?, 16).ok();
        if let (Some(tab), Some(levels), Some(own)) = (tab, bits(), bits()) {
            off[tab] = Off { levels, own };
        }
    }
    off
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_off_is_kept_as_text_and_read_back() {
        let mut off = [Off::default(); SCHOOLS.len()];
        off[0] = Off {
            levels: level_bit(1) | level_bit(8),
            own: 0b1000,
        };
        off[3].own = 1;
        let text = to_text(&off);
        assert_eq!(
            text,
            "War 81 8\nLife 0 0\nItem 0 0\nCreature 0 1\nVoid 0 0\n"
        );
        assert_eq!(parse(&text), off);
        assert_eq!(
            parse("War x 1\nCreature 0 1\nCooking 1 1\nLife 3\n")[..],
            [
                Off::default(),
                Off::default(),
                Off::default(),
                off[3],
                Off::default()
            ],
            "a line it cannot read is left out"
        );
    }
}
