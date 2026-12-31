//! Handy items, kept in the main pack's first slots: what a player reaches for. Only items that
//! live in the main pack; one a side pack's rule names still goes there.

use super::data::SortSettings;
use super::kinds::{self, Class};
use super::packs::SortItem;
use super::rules::{clean, holds, same_text};

pub const MAX_CLASSES: usize = 16;
pub const MAX_NAMES: usize = 12;

/// What counts as handy until the player changes it.
pub const DEFAULT_CLASSES: [Class; 3] = [kinds::HEALING_KIT, kinds::MANA_STONE, kinds::FOOD];
pub const DEFAULT_NAMES: [&str; 2] = ["Potion", "Elixir"];

/// The kinds and parts of names that count as handy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handy {
    pub classes: Vec<Class>,
    pub names: Vec<String>,
}

impl Default for Handy {
    fn default() -> Self {
        Self {
            classes: DEFAULT_CLASSES.to_vec(),
            names: DEFAULT_NAMES.map(str::to_owned).to_vec(),
        }
    }
}

impl Handy {
    #[must_use]
    pub fn takes(&self, it: &SortItem) -> bool {
        self.classes.contains(&it.class) || self.names.iter().any(|n| holds(&it.name, n))
    }

    /// The list when the setting is on and there is something in it.
    #[must_use]
    pub fn of(s: &SortSettings) -> Option<&Self> {
        (s.handy_front && !(s.handy.classes.is_empty() && s.handy.names.is_empty()))
            .then_some(&s.handy)
    }

    /// "healing kits, mana stones, food, potions and elixirs".
    #[must_use]
    pub fn describe(&self) -> String {
        let parts: Vec<String> = self
            .classes
            .iter()
            .map(|c| kinds::plural(*c).to_lowercase())
            .chain(self.names.iter().map(|n| {
                let n = n.to_lowercase();
                if n.ends_with('s') {
                    n
                } else {
                    n + "s"
                }
            }))
            .collect();
        match parts.split_last() {
            None => "nothing".to_owned(),
            Some((one, [])) => one.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        }
    }

    /// `false` when it is there, the list is full or the pickers do not offer it.
    pub fn add_class(&mut self, class: Class) -> bool {
        if !kinds::CHOICES.contains(&class)
            || self.classes.contains(&class)
            || self.classes.len() >= MAX_CLASSES
        {
            return false;
        }
        self.classes.push(class);
        true
    }

    /// `false` when it is blank, there already or the list is full.
    pub fn add_name(&mut self, text: &str) -> bool {
        let t = clean(text);
        if t.is_empty()
            || self.names.len() >= MAX_NAMES
            || self.names.iter().any(|n| same_text(n, &t))
        {
            return false;
        }
        self.names.push(t);
        true
    }
}
