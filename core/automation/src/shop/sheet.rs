//! A RynthSuite Trade Shop's price sheet, read for the buyer's shop window. That shop answers
//! `!list` with up to four tells of parts joined by ` | `: a rates line, `Price sheet (N):` (or
//! `Price sheet: (empty)`), then a row per listing, `#3 Sturdy Iron Key (stack of 14): 120 py
//! (pyreals or notes)`, and when the sheet is longer, a last part `...and N more. Ask !price
//! <name> for one item.` A listing sells whole, stack and all, by `!buy #3`, and the buyer opens
//! the trade. Only the shape is read; nothing it says is trusted beyond showing it.

use super::stock::{Coin, Price};
use super::window::Row;

/// What one tell of a price sheet says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sheet {
    /// The listings the sheet says it has, from its `Price sheet (N):` part.
    pub total: Option<u32>,
    pub rows: Vec<Row>,
    /// Listings past the last tell, from its `...and N more` part.
    pub more: Option<u32>,
}

impl Sheet {
    /// Whether the tell was a price sheet's at all.
    #[must_use]
    pub fn is_sheet(&self) -> bool {
        self.total.is_some() || !self.rows.is_empty() || self.more.is_some()
    }
}

/// The first whole number in `s`, commas allowed.
fn number(s: &str) -> Option<u64> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let digits: String = s[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// One row, `#3 Label: 120 py (...)`: the label is everything before the last `: ` whose rest is a
/// price in pyreals.
fn row(part: &str) -> Option<Row> {
    let rest = part.strip_prefix('#')?;
    let (n, rest) = rest.split_once(' ')?;
    let slot = n.parse::<u32>().ok().filter(|n| *n > 0)?;
    let (label, price) = rest
        .rmatch_indices(": ")
        .map(|(i, _)| (&rest[..i], &rest[i + 2..]))
        .find(|(_, p)| p.starts_with(|c: char| c.is_ascii_digit()) && p.contains(" py"))?;
    let amount = number(price.split(" py").next()?)?;
    let name = label
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned();
    if name.is_empty() || amount == 0 {
        return None;
    }
    Some(Row {
        number: slot,
        name,
        price: Price {
            amount,
            coin: Coin::Pyreals,
        },
        count: 1,
        icon: 0,
    })
}

/// Read one tell.
#[must_use]
pub fn read(text: &str) -> Sheet {
    let mut s = Sheet::default();
    for part in text.split(" | ").map(str::trim) {
        if let Some(rest) = part.strip_prefix("Price sheet") {
            s.total = if rest.contains("(empty)") {
                Some(0)
            } else {
                number(rest).and_then(|n| u32::try_from(n).ok())
            };
        } else if let Some(rest) = part.strip_prefix("...and ") {
            s.more = number(rest).and_then(|n| u32::try_from(n).ok());
        } else if let Some(r) = row(part) {
            s.rows.push(r);
        }
    }
    s
}
