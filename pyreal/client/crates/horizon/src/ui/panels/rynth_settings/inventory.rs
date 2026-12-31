//! Global Inventory's rows: its own settings, kept in its file for the PC.

use super::Val;
use crate::ui::panels::global_inventory::GlobalInventory;

/// Which of Global Inventory's settings a row sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordField {
    StaleDays,
    StorageWords,
}

impl RecordField {
    pub(super) const fn says(self) -> &'static str {
        match self {
            Self::StaleDays => "Global Inventory: the days until a record is stale",
            Self::StorageWords => "Global Inventory: the words that name a storage container",
        }
    }

    pub(super) fn read(self, g: &GlobalInventory) -> Val {
        let s = g.settings();
        match self {
            Self::StaleDays => Val::Num(f64::from(s.stale_days)),
            Self::StorageWords => Val::Text(s.storage_words.clone()),
        }
    }

    pub(super) fn write(self, g: &mut GlobalInventory, val: &Val) {
        g.change(|s| match (self, val) {
            (Self::StaleDays, Val::Num(n)) => s.stale_days = super::bind::whole(*n),
            (Self::StorageWords, Val::Text(t)) => t.trim().clone_into(&mut s.storage_words),
            _ => {}
        });
    }
}
