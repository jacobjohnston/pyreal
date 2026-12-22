//! What the Trade Shop takes as payment, counted by the item's class alone (RynthAi's
//! `TradeShopCurrencyTable`, `TradeShopRates` and `TradeShopPayment`): pyreals, trade notes at
//! their face value, and single-use Legendary Keys at the seller's rate. Anything else is worth
//! nothing, and an item the client has not read yet is never counted as paid.

use pyreal_automation::shop::stock::{note_face, PYREAL};

/// The 250,000 trade note, an MMD.
#[cfg(test)]
pub const MMD: u32 = 20630;
pub const PYREALS_PER_MMD: u64 = 250_000;
/// The rate when the seller names none: 2 MMD a key.
pub const DEFAULT_PYREALS_PER_KEY: u64 = 2 * PYREALS_PER_MMD;

/// The Legendary Keys of one use that open a Legendary Armor, Magic or Weapon Chest and are
/// neither bonded nor attuned, so one key is always one key. Keys of more uses are left out, as a
/// used one has fewer left than its class says.
const LEGENDARY_KEYS: [u32; 5] = [48747, 48914, 51558, 72048, 72600];

/// What a class is as payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Currency {
    None,
    Pyreals,
    /// Worth its face value.
    TradeNote(u64),
    LegendaryKey,
}

#[must_use]
pub fn currency(class: u32) -> Currency {
    if class == PYREAL {
        Currency::Pyreals
    } else if let Some(face) = note_face(class) {
        Currency::TradeNote(face)
    } else if LEGENDARY_KEYS.contains(&class) {
        Currency::LegendaryKey
    } else {
        Currency::None
    }
}

/// "1,000,000".
#[must_use]
pub fn n(v: u64) -> String {
    let digits = v.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Which payment the shop takes, and what a Legendary Key is worth to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rates {
    /// What one key counts for, in pyreals; 0 takes no keys.
    pub per_key: u64,
    pub pyreals: bool,
    pub notes: bool,
    pub keys: bool,
}

impl Default for Rates {
    fn default() -> Self {
        Self {
            per_key: DEFAULT_PYREALS_PER_KEY,
            pyreals: true,
            notes: true,
            keys: true,
        }
    }
}

impl Rates {
    #[must_use]
    pub const fn takes_keys(&self) -> bool {
        self.keys && self.per_key > 0
    }

    /// The keys that pay `price`, rounded up; 0 when keys aren't taken.
    #[must_use]
    pub const fn keys_for(&self, price: u64) -> u64 {
        if price == 0 || !self.takes_keys() {
            return 0;
        }
        price.div_ceil(self.per_key)
    }

    /// The MMD notes that pay `price`, rounded up; 0 when notes aren't taken.
    #[must_use]
    pub const fn mmd_for(&self, price: u64) -> u64 {
        if price == 0 || !self.notes {
            return 0;
        }
        price.div_ceil(PYREALS_PER_MMD)
    }

    /// What the payment the shop takes in `t` is worth in pyreals.
    #[must_use]
    pub fn accepted(&self, t: &Tally) -> u64 {
        let mut total = 0u64;
        if self.pyreals {
            total = total.saturating_add(t.pyreals);
        }
        if self.notes {
            total = total.saturating_add(t.notes);
        }
        if self.takes_keys() {
            total = total.saturating_add(t.keys.saturating_mul(self.per_key));
        }
        total
    }

    /// Whether `t` pays `price`, with every item in it read.
    #[must_use]
    pub fn covers(&self, price: u64, t: &Tally) -> bool {
        price > 0 && t.unknown == 0 && self.accepted(t) >= price
    }

    /// The ways to pay a price: "1,000,000 py (pyreals or notes, 4 MMD) / 2 LK".
    #[must_use]
    pub fn alternatives(&self, price: u64) -> String {
        if price == 0 {
            return "(no price)".to_owned();
        }
        let mut parts = Vec::new();
        if self.pyreals || self.notes {
            let how = match (self.pyreals, self.notes) {
                (true, true) => "pyreals or notes",
                (true, false) => "pyreals",
                _ => "notes",
            };
            let mut py = format!("{} py ({how}", n(price));
            let mmd = self.mmd_for(price);
            if self.notes && price >= PYREALS_PER_MMD && mmd > 0 {
                py.push_str(&format!(", {} MMD", n(mmd)));
            }
            parts.push(py + ")");
        }
        let keys = self.keys_for(price);
        if keys > 0 {
            parts.push(format!("{} LK", n(keys)));
        }
        if parts.is_empty() {
            "(no payment methods enabled)".to_owned()
        } else {
            parts.join(" / ")
        }
    }

    /// The line for `!rates` and the window.
    #[must_use]
    pub fn help_line(&self) -> String {
        let mut take = Vec::new();
        if self.pyreals {
            take.push("pyreals".to_owned());
        }
        if self.notes {
            take.push(format!(
                "trade notes at face value (1 MMD = {} py)",
                n(PYREALS_PER_MMD)
            ));
        }
        if self.takes_keys() {
            take.push(format!(
                "single-use Legendary Keys (1 LK = {} py)",
                n(self.per_key)
            ));
        }
        if take.is_empty() {
            "No payment methods are currently enabled.".to_owned()
        } else {
            format!("Accepted payment: {}.", take.join(", "))
        }
    }
}

/// One object as the shop reads it: `class` 0 while the client has not read it, `stack` 0 for
/// one that does not stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: u32,
    pub class: u32,
    pub name: String,
    pub stack: u32,
    pub equipped: bool,
}

/// What one side of the trade window adds up to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tally {
    pub pyreals: u64,
    /// Trade notes at their face value.
    pub notes: u64,
    pub keys: u64,
    /// Items that are no payment.
    pub other: u32,
    /// Items not read yet: the payment isn't known until this is 0.
    pub unknown: u32,
    /// Each kind of item, for the sale's line ("3x Trade Note (250,000)").
    pub lines: Vec<String>,
}

impl Tally {
    /// The payment items counted by class; `read` gives each item as the client knows it.
    pub fn of(ids: &[u32], read: &dyn Fn(u32) -> Option<Item>) -> Self {
        let mut t = Self::default();
        for &id in ids.iter().filter(|i| **i != 0) {
            let Some(item) = read(id).filter(|i| i.class != 0) else {
                t.unknown += 1;
                continue;
            };
            match currency(item.class) {
                Currency::Pyreals if item.stack == 0 => t.unknown += 1,
                Currency::Pyreals => {
                    t.pyreals += u64::from(item.stack);
                    t.lines
                        .push(format!("{} pyreals", n(u64::from(item.stack))));
                }
                Currency::TradeNote(_) if item.stack == 0 => t.unknown += 1,
                Currency::TradeNote(face) => {
                    t.notes += face * u64::from(item.stack);
                    t.lines
                        .push(format!("{}x Trade Note ({})", item.stack, n(face)));
                }
                Currency::LegendaryKey => {
                    let k = item.stack.max(1);
                    t.keys += u64::from(k);
                    t.lines.push(format!("{k}x Legendary Key"));
                }
                Currency::None => {
                    t.other += 1;
                    let name = item.name.trim();
                    t.lines.push(format!(
                        "{} (not accepted as payment)",
                        if name.is_empty() { "an item" } else { name }
                    ));
                }
            }
        }
        t
    }

    /// What was paid, for the sale's line.
    #[must_use]
    pub fn paid(&self) -> String {
        if self.lines.is_empty() {
            "nothing".to_owned()
        } else {
            self.lines.join(", ")
        }
    }
}
