//! One character's rules, pack jobs and settings.

use super::handy::Handy;
use super::jobs::PackJob;
use super::rules::SortRule;

/// The settings' limits: least and most.
pub const SETTLE: (u32, u32) = (0, 30);
pub const GAP: (u32, u32) = (100, 3000);
pub const HOLD: (u32, u32) = (0, 30);
/// The most folded packs remembered.
pub const MAX_COLLAPSED: usize = 64;

/// RynthSort's settings, with its own defaults. Auto-sort starts off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortSettings {
    /// Keeps the packs tidy by itself.
    pub auto: bool,
    /// How long a new item sits in the main pack before it moves, in seconds.
    pub settle_secs: u32,
    /// Auto-sort's pause between two moves, in milliseconds.
    pub gap_ms: u32,
    /// Moves may go while Auto-Combat fights.
    pub sort_in_combat: bool,
    /// Items are put in order inside each pack.
    pub order_in_packs: bool,
    /// By kind first, then by name.
    pub kind_first: bool,
    pub window_open: bool,
    /// How long an item the player used is left alone, in minutes; 0 leaves nothing alone.
    pub hold_mins: u32,
    /// Handy items are kept at the front of the main pack.
    pub handy_front: bool,
    pub handy: Handy,
    /// Side packs folded in the window, by object id, newest last.
    pub collapsed: Vec<u32>,
    pub main_collapsed: bool,
}

impl Default for SortSettings {
    fn default() -> Self {
        Self {
            auto: false,
            settle_secs: 5,
            gap_ms: 300,
            sort_in_combat: false,
            order_in_packs: true,
            kind_first: false,
            window_open: false,
            hold_mins: 3,
            handy_front: false,
            handy: Handy::default(),
            collapsed: Vec::new(),
            main_collapsed: false,
        }
    }
}

impl SortSettings {
    pub fn clamp(&mut self) {
        self.settle_secs = self.settle_secs.clamp(SETTLE.0, SETTLE.1);
        self.gap_ms = self.gap_ms.clamp(GAP.0, GAP.1);
        self.hold_mins = self.hold_mins.clamp(HOLD.0, HOLD.1);
    }

    /// Side pack `id` folded or opened; `true` when that changed something.
    pub fn set_collapsed(&mut self, id: u32, collapsed: bool) -> bool {
        if id == 0 || self.collapsed.contains(&id) == collapsed {
            return false;
        }
        if collapsed {
            if self.collapsed.len() >= MAX_COLLAPSED {
                self.collapsed.remove(0);
            }
            self.collapsed.push(id);
        } else {
            self.collapsed.retain(|c| *c != id);
        }
        true
    }
}

/// What RynthSort keeps for one character. A new one has no rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SortData {
    pub rules: Vec<SortRule>,
    pub jobs: Vec<PackJob>,
    pub settings: SortSettings,
    /// The file these were first read from, when it was the older script's.
    pub imported_from: String,
    /// The rules are tied to their packs' ids ([`super::fix`]).
    pub packs_fixed: bool,
    /// The older script's rules as its file has them, until the packs are fixed; never saved.
    pub script_rules: Option<Vec<SortRule>>,
}
