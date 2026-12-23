//! The lines the Trade Shop tells and advertises, and finding the listing a buyer names
//! (RynthAi's `TradeShopMessages`). A price sheet is cut into tell-sized lines, at most
//! [`MAX_SHEET_CHUNKS`]; past that, one line says how many more.

use super::money::{n, Rates};
use super::parse::{selector, Selector};
use super::settings::{Listing, ShopSettings};

/// The longest line the shop sends: the game drops longer tells.
pub const MAX_LINE_CHARS: usize = 200;
pub const MAX_SHEET_CHUNKS: usize = 4;

pub const HELP: &str =
    "Trade Shop: !list (price sheet), !rates, !price <#slot|name>, !buy <#slot|name>. Example: !buy #2";

/// One line, with no line breaks, at most [`MAX_LINE_CHARS`].
#[must_use]
pub fn clip(s: &str) -> String {
    let t = s.replace(['\r', '\n'], " ");
    let t = t.trim();
    if t.chars().count() <= MAX_LINE_CHARS {
        return t.to_owned();
    }
    let cut: String = t.chars().take(MAX_LINE_CHARS - 3).collect();
    cut + "..."
}

#[must_use]
pub fn rates_line(rates: &Rates) -> String {
    format!("Rates: {}", rates.help_line())
}

#[must_use]
pub fn sheet_row(slot: usize, l: &Listing, rates: &Rates) -> String {
    format!("#{slot} {}: {}", l.label(), rates.alternatives(l.price))
}

/// The price sheet, in tell-sized lines.
#[must_use]
pub fn price_sheet(listings: &[Listing], rates: &Rates, with_rates: bool) -> Vec<String> {
    let mut parts = Vec::new();
    if with_rates {
        parts.push(clip(&rates_line(rates)));
    }
    if listings.is_empty() {
        parts.push("Price sheet: (empty)".to_owned());
    } else {
        parts.push(format!("Price sheet ({}):", listings.len()));
        for (i, l) in listings.iter().enumerate() {
            parts.push(clip(&sheet_row(i + 1, l, rates)));
        }
    }
    let mut chunks: Vec<(String, usize)> = Vec::new();
    let mut line = String::new();
    let mut held = 0;
    for part in &parts {
        if !line.is_empty() && line.len() + 3 + part.len() > MAX_LINE_CHARS {
            chunks.push((std::mem::take(&mut line), held));
            held = 0;
        }
        if !line.is_empty() {
            line.push_str(" | ");
        }
        line.push_str(part);
        held += 1;
    }
    if !line.is_empty() {
        chunks.push((line, held));
    }
    if chunks.len() <= MAX_SHEET_CHUNKS {
        return chunks.into_iter().map(|(c, _)| c).collect();
    }
    let sent: usize = chunks[..MAX_SHEET_CHUNKS - 1].iter().map(|(_, h)| h).sum();
    let mut out: Vec<String> = chunks
        .into_iter()
        .take(MAX_SHEET_CHUNKS - 1)
        .map(|(c, _)| c)
        .collect();
    out.push(format!(
        "...and {} more. Ask !price <name> for one item.",
        parts.len() - sent
    ));
    out
}

/// The listing `arg` names: by number, by price (exact, else the nearest above), or by name
/// (whole, else in part).
#[must_use]
pub fn resolve<'a>(list: &'a [Listing], arg: &str) -> Option<&'a Listing> {
    if list.is_empty() {
        return None;
    }
    match selector(arg) {
        Selector::Slot(s) => s.checked_sub(1).and_then(|i| list.get(i)),
        Selector::Price(v) => list
            .iter()
            .find(|l| l.price == v)
            .or_else(|| list.iter().filter(|l| l.price >= v).min_by_key(|l| l.price)),
        Selector::Name(text) => {
            let lower = text.to_lowercase();
            list.iter()
                .find(|l| l.name.eq_ignore_ascii_case(&text))
                .or_else(|| list.iter().find(|l| l.name.to_lowercase().contains(&lower)))
        }
        Selector::None => None,
    }
}

/// The advert: its start, the items and prices that fit, then how to ask. A start that would be
/// a command of its own loses its leading `/` or `@`.
#[must_use]
pub fn advert_line(s: &ShopSettings, for_sale: &[Listing]) -> String {
    let prefix = s.prefix.trim().trim_start_matches(['/', '@']).trim();
    let head = if prefix.is_empty() {
        "[Trade Shop] Selling:"
    } else {
        prefix
    };
    const TAIL: &str = " Send !list by tell";
    // Room is left for the count of what does not fit and how to ask.
    let mut line = clip(head);
    let mut end = line.len().min(MAX_LINE_CHARS - TAIL.len() - 12);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    line.truncate(end);
    let mut shown = 0;
    for l in for_sale {
        let item = format!(" {} {} py;", l.label(), n(l.price));
        if line.len() + item.len() + TAIL.len() + 12 > MAX_LINE_CHARS {
            break;
        }
        line.push_str(&item);
        shown += 1;
    }
    if shown < for_sale.len() {
        line.push_str(&format!(" +{} more.", for_sale.len() - shown));
    }
    line + TAIL
}
