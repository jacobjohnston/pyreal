//! A dungeon looked up rather than stood in, for RynthSuite's Dungeon Atlas: the dungeons there
//! are, and the floors of one chosen, each part of it apart, whole and with everything marked.

use std::collections::BTreeSet;
use std::sync::Arc;

use pyreal_dat::RetailDatStore;
use pyreal_primitives::EraId;

use super::dungeon::{read_floors_through, Doorway, DungeonMap, Floors};
use super::dungeon_marks::{self, Kind};
use crate::art::AcArt as _;

/// The most parts read of one landblock.
const MOST_PARTS: usize = 40;

/// A dungeon there is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub block: u16,
    /// Its name; empty where it has none.
    pub name: String,
    /// Where its entrance is, where that is known.
    pub entrance: String,
}

impl Entry {
    /// What it is listed as.
    #[must_use]
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            unnamed(self.block)
        } else {
            self.name.clone()
        }
    }

    /// Whether each of `words`, in lower case, is in its name, landblock or entrance.
    #[must_use]
    pub fn matches(&self, words: &[String]) -> bool {
        let all = format!("{} {:04x} {}", self.label(), self.block, self.entrance);
        let all = all.to_lowercase();
        words.iter().all(|w| all.contains(w.as_str()))
    }
}

/// What a dungeon with no name is called.
#[must_use]
pub fn unnamed(block: u16) -> String {
    format!("Dungeon {block:04X}")
}

/// The dungeons the list `text` has, those with names first and in their order.
#[must_use]
pub fn entries(text: &str) -> Vec<Entry> {
    let mut all: Vec<Entry> = text
        .lines()
        .filter_map(|l| {
            let mut fields = l.strip_prefix('#')?.split('\t');
            Some(Entry {
                block: u16::from_str_radix(fields.next()?, 16).ok()?,
                name: fields.next().unwrap_or("").to_owned(),
                entrance: fields.next().unwrap_or("").to_owned(),
            })
        })
        .collect();
    all.sort_by_key(|e| (e.name.is_empty(), e.name.to_lowercase(), e.block));
    all
}

/// The dungeon looked up.
#[derive(Debug, Default)]
pub struct Lookup {
    /// The dungeons there are, of which era.
    entries: Option<(EraId, Arc<Vec<Entry>>)>,
    of: Option<(EraId, u16)>,
    job: Option<std::thread::JoinHandle<Vec<Floors>>>,
    parts: Vec<Arc<Floors>>,
    part: usize,
    /// Its pictures and marks.
    pub map: DungeonMap,
}

impl Lookup {
    /// The dungeons of `era`'s list, read once.
    pub fn entries(&mut self, art: &crate::art::Art, era: EraId) -> Arc<Vec<Entry>> {
        if let Some((of, all)) = &self.entries {
            if *of == era {
                return Arc::clone(all);
            }
        }
        let all = Arc::new(dungeon_marks::text_of(art, era).map_or_else(Vec::new, entries));
        self.entries = Some((era, Arc::clone(&all)));
        all
    }

    /// The landblock shown.
    #[must_use]
    pub fn block(&self) -> Option<u16> {
        self.of.map(|(_, block)| block)
    }

    /// Its floors are still being read.
    #[must_use]
    pub const fn is_reading(&self) -> bool {
        self.job.is_some()
    }

    /// Shows landblock `block` of `era`, read from `start` too where that is a room of it. Its
    /// marks are the list's, on every server.
    pub fn show(&mut self, art: &crate::art::Art, (era, block): (EraId, u16), start: Option<u16>) {
        let fresh = self.of != Some((era, block));
        if fresh {
            self.of = Some((era, block));
            self.parts.clear();
            self.part = 0;
            self.map.floors = None;
            self.map.spoilers = true;
            self.map.pictures_of("atlas");
            let listed = dungeon_marks::text_of(art, era)
                .map_or_else(Vec::new, |t| dungeon_marks::read(t, block));
            let ways = dungeon_marks::ways(&listed, block);
            let starts: Vec<u16> = start
                .into_iter()
                .chain(listed.iter().map(|m| m.cell))
                .chain([0x0100])
                .filter(|c| *c >= 0x0100)
                .collect();
            // The window has its name over the map.
            self.map.places = listed;
            self.map.places.retain(|m| m.kind != Kind::Name);
            self.job = art
                .ac_data()
                .map(|store| std::thread::spawn(move || read_parts(&store, block, &starts, &ways)));
        }
        if self
            .job
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
        {
            let read = self.job.take().and_then(|job| job.join().ok());
            self.parts = read.unwrap_or_default().into_iter().map(Arc::new).collect();
            self.pick(0);
        }
    }

    /// Which part is shown, of how many.
    #[must_use]
    pub fn part(&self) -> (usize, usize) {
        (self.part, self.parts.len())
    }

    /// Shows part `part`, the first after the last.
    pub fn pick(&mut self, part: usize) {
        self.part = part % self.parts.len().max(1);
        self.map.floors = self.parts.get(self.part).map(Arc::clone);
    }

    /// Shows the part the room `cell` is in. Whether it was not shown already.
    pub fn pick_room(&mut self, cell: u16) -> bool {
        let Some(part) = self.parts.iter().position(|f| f.has(cell)) else {
            return false;
        };
        let moved = part != self.part;
        if moved {
            self.pick(part);
        }
        moved
    }
}

/// The parts of landblock `block` the rooms `starts` are in, the largest first.
fn read_parts(store: &RetailDatStore, block: u16, starts: &[u16], ways: &[Doorway]) -> Vec<Floors> {
    let mut parts: Vec<Floors> = Vec::new();
    let mut tried = BTreeSet::new();
    for start in starts {
        if parts.len() >= MOST_PARTS {
            break;
        }
        if !tried.insert(*start) || parts.iter().any(|f| f.has(*start)) {
            continue;
        }
        parts.extend(read_floors_through(store, block, *start, ways));
    }
    parts.sort_by_key(|f| std::cmp::Reverse(f.rooms()));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dungeon_is_found_by_name_landblock_or_entrance() {
        let all = entries(
            "#0102\t\t\nspawn\tCow\t\t100 1 2 3\n\
             #00D0\tSawato Bandits' Hideout\t25.3S, 56.6E\n#0007\tA Cave\t\n",
        );
        let found = |words: &str| {
            let words: Vec<String> = words.split(' ').map(str::to_lowercase).collect();
            all.iter()
                .filter(|e| e.matches(&words))
                .map(|e| e.block)
                .collect::<Vec<_>>()
        };
        assert_eq!(found(""), [0x0007, 0x00D0, 0x0102]);
        assert_eq!(found("hideout sawato"), [0x00D0]);
        assert_eq!(found("00d0"), [0x00D0]);
        assert_eq!(found("56.6e"), [0x00D0]);
        assert_eq!(found("dungeon"), [0x0102]);
    }
}
