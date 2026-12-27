//! What is said of an item at the end of its details: the type of crafting it is used in, as a
//! rumor ([`crafting`]), and last who takes it for a reward, `Give this to a Collector for a
//! reward.` In the examine window each of those names is a link to where they stand ([`takers`]).
//!
//! Each era has its lists built in (`crafting-<era>.tsv`, `turn-ins-<era>.tsv` and
//! `takers-<era>.tsv`, written by `tools/turn-in-lists` from the era's released world), chosen as
//! the map's places are. They are read on a thread of their own when the era is first played. An item is looked up by its class,
//! and its name must be the list's too: an item of unknown class, or one a server has numbered its
//! own way, gets no line.

use std::collections::HashMap;
use std::ops::Range;
use std::thread::JoinHandle;

use pyreal_primitives::EraId;

use super::game::Item;
use crate::art::Art;

pub mod crafting;
pub mod takers;

/// The turn-in list built in for `era`.
#[must_use]
pub const fn turn_ins_file(era: EraId) -> &'static str {
    match era {
        EraId::Launch => "turn-ins-launch.tsv",
        EraId::Infiltration => "turn-ins-infiltration.tsv",
        EraId::Eor => "turn-ins-eor.tsv",
    }
}

/// The list of where the people of the turn-ins stand built in for `era`.
#[must_use]
pub const fn takers_file(era: EraId) -> &'static str {
    match era {
        EraId::Launch => "takers-launch.tsv",
        EraId::Infiltration => "takers-infiltration.tsv",
        EraId::Eor => "takers-eor.tsv",
    }
}

/// The crafting list built in for `era`.
#[must_use]
pub const fn crafting_file(era: EraId) -> &'static str {
    match era {
        EraId::Launch => "crafting-launch.tsv",
        EraId::Infiltration => "crafting-infiltration.tsv",
        EraId::Eor => "crafting-eor.tsv",
    }
}

/// One list: its text, and where each class's name and the rest of its line stand in it.
#[derive(Debug, Default)]
pub struct ItemList {
    text: String,
    by_class: HashMap<u32, (Range<usize>, Range<usize>)>,
}

impl ItemList {
    /// The list in `text`, `<class>\t<item>\t<what is said>` a line; other lines are passed over.
    #[must_use]
    pub fn read(text: String) -> Self {
        let mut by_class = HashMap::new();
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            let start = at;
            at += line.len();
            let line = line.trim_end();
            let mut fields = line.splitn(3, '\t');
            let (Some(class), Some(name), Some(said)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let Ok(id) = class.parse::<u32>() else {
                continue;
            };
            let name_at = start + class.len() + 1;
            let said_at = name_at + name.len() + 1;
            by_class.insert(
                id,
                (name_at..name_at + name.len(), said_at..said_at + said.len()),
            );
        }
        Self { text, by_class }
    }

    /// The list built in as `file`, empty when there is none.
    fn built_in(art: &Art, file: &str) -> Option<String> {
        let bytes = art.file(file)?;
        std::str::from_utf8(bytes).ok().map(str::to_owned)
    }

    /// How many items the list has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_class.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_class.is_empty()
    }

    /// What the list has on the item of `class` called `name`, which may have its material before
    /// the list's name or a count after it.
    #[must_use]
    pub fn find(&self, class: u32, name: &str) -> Option<&str> {
        let (listed, said) = self.get(class)?;
        name.contains(listed).then_some(said)
    }

    /// The name the list has for `class`, and the rest of its line.
    #[must_use]
    pub fn get(&self, class: u32) -> Option<(&str, &str)> {
        let (listed, said) = self.by_class.get(&class)?;
        Some((&self.text[listed.clone()], &self.text[said.clone()]))
    }
}

/// `a`, `a or b`, `a, b, or c`, from `a|b|c`.
fn joined(names: &str, by: &str) -> String {
    let names: Vec<&str> = names.split('|').collect();
    match names.as_slice() {
        [first, second] => format!("{first} {by} {second}"),
        [first @ .., last] if !first.is_empty() => {
            format!("{}, {by} {last}", first.join(", "))
        }
        _ => names.concat(),
    }
}

/// Who takes an item for a reward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnIn {
    /// `Give this to a Collector, Jane Smith, or others for a reward.`
    pub line: String,
    /// Where each name stands in the line, its article left out, and the classes of the people
    /// it stands for.
    pub takers: Vec<(Range<usize>, Vec<u32>)>,
}

impl TurnIn {
    /// From its line in the list: `a|b|c\t<classes>|...`, commas between classes.
    fn read(said: &str) -> Self {
        let (names, classes) = said.split_once('\t').unwrap_or((said, ""));
        let line = format!("Give this to {} for a reward.", joined(names, "or"));
        let mut from = 0;
        let mut takers = Vec::new();
        for (name, classes) in names.split('|').zip(classes.split('|')) {
            let Some(at) = line[from..].find(name).map(|at| from + at) else {
                continue;
            };
            from = at + name.len();
            let bare = ["a ", "an "].iter().find_map(|a| name.strip_prefix(a));
            let start = from - bare.unwrap_or(name).len();
            let classes: Vec<u32> = classes.split(',').filter_map(|c| c.parse().ok()).collect();
            if !classes.is_empty() {
                takers.push((start..from, classes));
            }
        }
        Self { line, takers }
    }
}

#[derive(Debug, Default)]
struct Lists {
    crafting: ItemList,
    turn_ins: ItemList,
    takers: ItemList,
}

/// The lists of the era being played.
#[derive(Debug, Default)]
pub struct ItemNotes {
    era: Option<EraId>,
    reading: Option<JoinHandle<Lists>>,
    lists: Lists,
}

impl ItemNotes {
    /// Keeps to `era`'s lists, read off the frame when the era is new.
    pub fn follow(&mut self, art: &Art, era: EraId) {
        if self.era != Some(era) {
            self.era = Some(era);
            self.lists = Lists::default();
            let crafting = ItemList::built_in(art, crafting_file(era)).unwrap_or_default();
            let turn_ins = ItemList::built_in(art, turn_ins_file(era)).unwrap_or_default();
            let takers = ItemList::built_in(art, takers_file(era)).unwrap_or_default();
            self.reading = Some(std::thread::spawn(move || Lists {
                crafting: ItemList::read(crafting),
                turn_ins: ItemList::read(turn_ins),
                takers: ItemList::read(takers),
            }));
        }
        if self.reading.as_ref().is_some_and(JoinHandle::is_finished) {
            self.lists = self
                .reading
                .take()
                .and_then(|job| job.join().ok())
                .unwrap_or_default();
        }
    }

    /// What `item` is good for in crafting, when it is.
    #[must_use]
    pub fn rumor(&self, item: &Item) -> Option<String> {
        let types = self.lists.crafting.find(item.wcid, &item.name)?;
        Some(crafting::rumor(item.wcid, types))
    }

    /// Who takes `item` for a reward, when anyone does.
    #[must_use]
    pub fn turn_in(&self, item: &Item) -> Option<TurnIn> {
        let said = self.lists.turn_ins.find(item.wcid, &item.name)?;
        Some(TurnIn::read(said))
    }

    /// What is said of `item`, a paragraph each: nothing when its class is not known.
    #[must_use]
    pub fn of(&self, item: &Item) -> Vec<String> {
        let turn_in = self.turn_in(item).map(|t| t.line);
        self.rumor(item).into_iter().chain(turn_in).collect()
    }

    /// Where the people of `class` stand: their name, the cell and the metres into its landblock.
    fn stands(&self, class: u32) -> impl Iterator<Item = (&str, u32, f32, f32)> {
        let (who, spots) = self.lists.takers.get(class).unwrap_or_default();
        spots.split('|').filter_map(move |spot| {
            let mut f = spot.split(' ');
            let cell = u32::from_str_radix(f.next()?, 16).ok()?;
            Some((who, cell, f.next()?.parse().ok()?, f.next()?.parse().ok()?))
        })
    }
}

#[cfg(test)]
#[path = "item_notes_tests.rs"]
mod tests;
