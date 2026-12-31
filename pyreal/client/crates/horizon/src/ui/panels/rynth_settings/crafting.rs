//! The Crafting tab's rows: Auto-Confirm Crafting and Make Kits When Low, kept by the engine and
//! asked for as `/ra autoconfirm` and `/ra kits` words.

use super::Val;
use crate::ui::panels::automation::CraftingView;

/// Which of the two features' settings a row sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CraftField {
    AutoConfirm,
    LowestChance,
    WhenLow,
    Below,
    UpTo,
}

impl CraftField {
    pub(super) const fn says(self) -> &'static str {
        match self {
            Self::AutoConfirm => "Auto-Confirm Crafting (/ra autoconfirm)",
            Self::LowestChance => "Auto-Confirm Crafting: the lowest chance (/ra autoconfirm)",
            Self::WhenLow => "Make Kits When Low (/ra kits auto)",
            Self::Below => "Make Kits When Low: when fewer than (/ra kits auto below)",
            Self::UpTo => "Make Kits When Low: make up to (/ra kits auto upto)",
        }
    }

    pub(super) fn read(self, v: &CraftingView) -> Val {
        match self {
            Self::AutoConfirm => Val::Bool(v.auto_confirm),
            Self::LowestChance => Val::Num(f64::from(v.percent)),
            Self::WhenLow => Val::Bool(v.when_low),
            Self::Below => Val::Num(f64::from(v.below)),
            Self::UpTo => Val::Num(f64::from(v.up_to)),
        }
    }

    /// Shows `n` in `v` at once, and the `/ra` words that set it.
    pub(super) fn write(self, v: &mut CraftingView, n: u32) -> Vec<String> {
        let on = n > 0;
        let switch = if on { "on" } else { "off" }.to_owned();
        let kits = |rest: Vec<String>| [vec!["kits".to_owned(), "auto".to_owned()], rest].concat();
        match self {
            Self::AutoConfirm => {
                v.auto_confirm = on;
                vec!["autoconfirm".to_owned(), switch]
            }
            Self::LowestChance => {
                v.percent = n;
                vec!["autoconfirm".to_owned(), n.to_string()]
            }
            Self::WhenLow => {
                v.when_low = on;
                kits(vec![switch])
            }
            Self::Below => {
                v.below = n;
                kits(vec!["below".to_owned(), n.to_string()])
            }
            Self::UpTo => {
                v.up_to = n;
                kits(vec!["upto".to_owned(), n.to_string()])
            }
        }
    }
}

/// What the live line `id` says now.
pub(super) fn line(v: Option<&CraftingView>, id: &str) -> String {
    let Some(v) = v else {
        return String::new();
    };
    match id {
        "crafting/auto-confirm-crafting/status" if !v.auto_confirm => String::new(),
        "crafting/auto-confirm-crafting/status" if v.confirmed > 0 => {
            format!("{} confirmed this session.", v.confirmed)
        }
        "crafting/auto-confirm-crafting/status" => v.confirm_status.clone(),
        "crafting/make-kits-when-low/status" if v.when_low => v.auto_status.clone(),
        _ => String::new(),
    }
}
