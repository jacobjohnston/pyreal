//! RynthSort's rows: its own settings, kept for each character by the sorter.

use pyreal_automation::rynth_sort::ScreenAsk;

use super::Val;
use crate::ui::panels::automation::SortSettingsView;

/// Which of RynthSort's settings a row sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortField {
    Auto,
    InCombat,
    SettleSecs,
    HoldMins,
    GapMs,
    OrderInPacks,
    KindFirst,
    HandyFront,
}

impl SortField {
    pub(super) const fn says(self) -> &'static str {
        match self {
            Self::Auto => "RynthSort: Auto-sort",
            Self::InCombat => "RynthSort: moves while Auto-Combat fights",
            Self::SettleSecs => "RynthSort: the wait before new loot moves",
            Self::HoldMins => "RynthSort: how long an item the player used is left alone",
            Self::GapMs => "RynthSort: Auto-sort's pause between moves",
            Self::OrderInPacks => "RynthSort: items in order inside each pack",
            Self::KindFirst => "RynthSort: by kind before name",
            Self::HandyFront => "RynthSort: handy items at the main pack's front",
        }
    }

    pub(super) fn read(self, s: &SortSettingsView) -> Val {
        let number = |n: u32| Val::Num(f64::from(n));
        match self {
            Self::Auto => Val::Bool(s.auto),
            Self::InCombat => Val::Bool(s.sort_in_combat),
            Self::SettleSecs => number(s.settle_secs),
            Self::HoldMins => number(s.hold_mins),
            Self::GapMs => number(s.gap_ms),
            Self::OrderInPacks => Val::Bool(s.order_in_packs),
            Self::KindFirst => Val::Bool(s.kind_first),
            Self::HandyFront => Val::Bool(s.handy_front),
        }
    }

    /// Shows `n` in `s` at once, and what to ask of the sorter.
    pub(super) fn write(self, s: &mut SortSettingsView, n: u32) -> ScreenAsk {
        let on = n > 0;
        match self {
            Self::Auto => {
                s.auto = on;
                ScreenAsk::Auto(on)
            }
            Self::InCombat => {
                s.sort_in_combat = on;
                ScreenAsk::SortInCombat(on)
            }
            Self::SettleSecs => {
                s.settle_secs = n;
                ScreenAsk::SettleSecs(n)
            }
            Self::HoldMins => {
                s.hold_mins = n;
                ScreenAsk::HoldMins(n)
            }
            Self::GapMs => {
                s.gap_ms = n;
                ScreenAsk::GapMs(n)
            }
            Self::OrderInPacks => {
                s.order_in_packs = on;
                ScreenAsk::OrderInPacks(on)
            }
            Self::KindFirst => {
                s.kind_first = on;
                ScreenAsk::KindFirst(on)
            }
            Self::HandyFront => {
                s.handy_front = on;
                ScreenAsk::HandyFront(on)
            }
        }
    }
}
