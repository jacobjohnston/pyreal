//! AutoVendor's planning: what is wanted from the vendor's list, what may be sold to it, and the
//! one trade to make next. RynthAi's port of UtilityBelt's `DoVendoring`, `GetBuyItems` and
//! `GetSellItems`, with Auto-Sell's own refusals over it: nothing here sells what Auto-Sell keeps.

use std::collections::{BTreeMap, BTreeSet};

use crate::inventory::{Inventory, KeepMatch, Mark, NeverSell, Thing, Verdict};
use crate::sell::{AutoSell, SellSettings};

use super::{Counter, Listing, Seen, VendorSettings};

/// The most of one ware bought in one trade.
pub const MAX_BUY_COUNT: u64 = 5000;
/// The most items sold in one trade (some servers refuse 100 or more).
pub const MAX_SELL_LINES: usize = 99;
/// How many pyreals one stack holds, until a carried stack says.
pub const PYREAL_STACK: u32 = 25000;
/// The item type of a trade note.
const NOTE: u32 = 0x0004_0000;

/// Whether an item type is a trade note's.
#[must_use]
pub const fn is_note(item_type: u32) -> bool {
    item_type & NOTE != 0
}

/// The value of one of a stack of `stack` worth `value` together.
#[must_use]
pub const fn unit_value(value: u32, stack: u32) -> u32 {
    if stack > 1 {
        value / stack
    } else {
        value
    }
}

/// What the character pays for one stack worth `value` at a vendor selling at `rate`.
#[must_use]
pub fn player_pays(rate: f32, note: bool, value: u64) -> u64 {
    let rate = f64::from(if note { 1.15 } else { rate });
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    // LINT-OK: values are far within f64's whole numbers, and never negative.
    let price = (rate * value as f64 - 0.1).ceil().max(0.0) as u64;
    price.max(1)
}

/// What the vendor pays for one item (the whole stack) worth `value`, buying at `rate`.
#[must_use]
pub fn vendor_pays(rate: f32, note: bool, value: u64) -> u64 {
    let rate = f64::from(if note { 1.0 } else { rate });
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    // LINT-OK: values are far within f64's whole numbers, and never negative.
    let price = (rate * value as f64 + 0.1).floor().max(0.0) as u64;
    price.max(1)
}

/// The price of one of `listing`; 0 when it has no value.
#[must_use]
pub fn unit_price(counter: &Counter, listing: &Listing) -> u64 {
    let unit = unit_value(listing.value, listing.stack);
    if unit == 0 {
        return 0;
    }
    player_pays(
        counter.sell_rate,
        is_note(listing.item_type),
        u64::from(unit),
    )
}

/// What `amount` of `listing` costs: stackables a full stack at a time, and a limited listing at
/// least the whole listing.
#[must_use]
pub fn estimate_cost(counter: &Counter, listing: &Listing, amount: u64) -> u64 {
    if amount == 0 {
        return 0;
    }
    let note = is_note(listing.item_type);
    let unit = u64::from(unit_value(listing.value, listing.stack));
    let pays = |value: u64| player_pays(counter.sell_rate, note, value);
    let max = u64::from(listing.max_stack);
    let cost = if max > 1 {
        let (full, rest) = (amount / max, amount % max);
        full.saturating_mul(pays(unit * max))
            .saturating_add(if rest > 0 { pays(unit * rest) } else { 0 })
    } else {
        amount.saturating_mul(pays(unit))
    };
    if listing.amount.is_some() {
        cost.max(pays(u64::from(listing.value)))
    } else {
        cost
    }
}

/// The most of `listing`, up to `max`, that `money` pays for.
#[must_use]
pub fn most_affordable(counter: &Counter, listing: &Listing, max: u64, money: u64) -> u64 {
    let (mut lo, mut hi) = (0, max);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if estimate_cost(counter, listing, mid) <= money {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

/// The item slots `amount` of `listing` takes.
#[must_use]
pub fn slots_for(listing: &Listing, amount: u64) -> u64 {
    amount.div_ceil(u64::from(listing.max_stack.max(1)))
}

/// A ware the profile wants, and how many (`u64::MAX`: all that can be paid for).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    /// Its place in the vendor's list.
    pub listing: usize,
    pub amount: u64,
    pub rule: String,
}

/// What the character has of `name`, worn or carried, by stack.
fn held_of(inv: &Inventory, name: &str) -> u64 {
    inv.items
        .values()
        .filter(|t| (t.worn || inv.is_pack(t.container)) && t.name == name)
        .map(|t| u64::from(t.stack))
        .sum()
}

/// What the profile wants of the vendor's list. Keep # buys up to its count of the name (a pack:
/// up to that many packs carried, and only the first pack rule). Keep buys all it can. Trade notes
/// come last, the cheapest first.
#[must_use]
pub fn wishes(counter: &Counter, seen: &Seen) -> Vec<Wish> {
    let inv = &seen.inventory;
    let mut out = Vec::new();
    let mut buying_packs = false;
    let listed = || {
        counter
            .listings
            .iter()
            .enumerate()
            .filter(|(_, l)| l.amount != Some(0))
            .filter_map(|(i, l)| Some((i, l, l.wanted.as_ref()?)))
    };
    for (i, l, wanted) in listed() {
        let Some(keep) = wanted.keep else { continue };
        let have = if l.container {
            if buying_packs {
                continue;
            }
            let packs = inv
                .items
                .values()
                .filter(|t| t.pack && !seen.carried.get(&t.id).is_some_and(|c| c.focus))
                .count();
            u64::try_from(packs).unwrap_or(u64::MAX)
        } else {
            held_of(inv, &l.name)
        };
        if u64::from(keep) > have {
            buying_packs |= l.container;
            out.push(Wish {
                listing: i,
                amount: u64::from(keep) - have,
                rule: wanted.rule.clone(),
            });
        }
    }
    for (i, _, wanted) in listed() {
        if wanted.keep.is_none() {
            out.push(Wish {
                listing: i,
                amount: u64::MAX,
                rule: wanted.rule.clone(),
            });
        }
    }
    out.sort_by_key(|w| {
        let l = &counter.listings[w.listing];
        (is_note(l.item_type), unit_price(counter, l))
    });
    out
}

/// Why AutoVendor never sells `t`, whatever a profile or a command says; `None` when nothing about
/// the item itself forbids it. Auto-Sell's refusals and RynthAi's together.
#[must_use]
pub fn never_sold(seen: &Seen, t: &Thing, main_pack_only: bool) -> Option<&'static str> {
    let inv = &seen.inventory;
    let Some(c) = seen.carried.get(&t.id) else {
        return Some("not carried");
    };
    Some(if t.worn {
        "equipped"
    } else if !inv.is_pack(t.container) {
        "not carried"
    } else if t.never_sell == Some(NeverSell::Money) {
        "money"
    } else if t.pack || c.holds {
        "a container"
    } else if c.focus {
        "a focus"
    } else if t.mark == Some(Mark::Keep) {
        "marked Keep"
    } else if let Some(n) = t.never_sell {
        n.words()
    } else if t.value == 0 {
        "of no value"
    } else if t.attuned {
        "attuned"
    } else if !t.sellable {
        "not sellable"
    } else if main_pack_only && Some(t.container) != inv.me() {
        "not in the main pack"
    } else if !t.appraised {
        "not identified"
    } else {
        return None;
    })
}

/// Auto-Sell's own test of what a profile sells, with no Junk marks.
fn gate() -> AutoSell {
    AutoSell::new(SellSettings {
        junk: false,
        ..SellSettings::default()
    })
}

/// An item to sell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForSale {
    pub id: u32,
    pub name: String,
    pub item_type: u32,
    pub stack: u32,
    /// The whole stack's value.
    pub value: u32,
    /// The rule that sells it.
    pub rule: String,
    pub place: String,
    pub order: u32,
}

impl ForSale {
    pub(super) fn of(seen: &Seen, t: &Thing) -> Self {
        let c = seen.carried.get(&t.id);
        Self {
            id: t.id,
            name: t.name.clone(),
            item_type: t.item_type,
            stack: t.stack.max(1),
            value: t.value,
            rule: t
                .judged
                .as_ref()
                .and_then(|j| j.rule.clone())
                .unwrap_or_default(),
            place: c.map(|c| c.place.clone()).unwrap_or_default(),
            order: c.map_or(u32::MAX, |c| c.order),
        }
    }
}

/// What the profile sells to this vendor, cheapest payout first. `skip` holds what a trade left
/// unsold.
#[must_use]
pub fn for_sale(
    counter: &Counter,
    seen: &Seen,
    settings: &VendorSettings,
    skip: &BTreeSet<u32>,
) -> Vec<ForSale> {
    if !settings.selling {
        return Vec::new();
    }
    let gate = gate();
    let mut out: Vec<ForSale> = seen
        .inventory
        .carried()
        .filter(|t| !skip.contains(&t.id))
        .filter(|t| never_sold(seen, t, settings.main_pack_only).is_none())
        .filter(|t| gate.sells(t))
        .filter(|t| seen.carried.get(&t.id).is_some_and(|c| c.takes))
        .map(|t| ForSale::of(seen, t))
        .collect();
    out.sort_by_key(|s| {
        (
            is_note(s.item_type),
            vendor_pays(counter.buy_rate, is_note(s.item_type), u64::from(s.value)),
        )
    });
    out
}

/// What a Sell rule points at and is not sold, with why, for the test report.
#[must_use]
pub fn held_back(seen: &Seen, settings: &VendorSettings) -> Vec<(String, String)> {
    if !settings.selling {
        return Vec::new();
    }
    let gate = gate();
    seen.inventory
        .carried()
        .filter(|t| t.verdict() == Some(Verdict::Sell))
        .filter_map(|t| {
            let why = match never_sold(seen, t, settings.main_pack_only) {
                // Listed apart, as to be identified.
                Some("not identified") => return None,
                Some(why) => why.to_owned(),
                None if !gate.sells(t) => {
                    match t.judged.as_ref().and_then(|j| j.kept_by.as_ref()) {
                        Some(k) => format!("the rule {} may keep it", k.rule),
                        None => "a rule before its Sell rule may match it".to_owned(),
                    }
                }
                None if !seen.carried.get(&t.id).is_some_and(|c| c.takes) => {
                    "this vendor won't buy it".to_owned()
                }
                None => return None,
            };
            Some((t.name.clone(), why))
        })
        .collect()
}

/// The items to appraise before the pack can be judged for sale: not appraised, of a type the
/// vendor buys, and a Sell rule might take them.
#[must_use]
pub fn to_identify(counter: &Counter, seen: &Seen, settings: &VendorSettings) -> Vec<u32> {
    if !settings.selling {
        return Vec::new();
    }
    seen.inventory
        .carried()
        .filter(|t| never_sold(seen, t, settings.main_pack_only) == Some("not identified"))
        .filter(|t| t.item_type & counter.types != 0)
        .filter(|t| match t.judged.as_ref() {
            Some(j) if j.verdict == Verdict::Sell => !j
                .kept_by
                .as_ref()
                .is_some_and(|k| k.how == KeepMatch::Matches),
            Some(j) => j.verdict == Verdict::Appraise,
            None => false,
        })
        .map(|t| t.id)
        .collect()
}

/// The next trade to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trade {
    Done,
    /// Each ware's place in the vendor's list and how many, and what it comes to.
    Buy {
        lines: Vec<(usize, u64)>,
        total: u64,
    },
    Sell {
        items: Vec<ForSale>,
        total: u64,
    },
    /// Split `count` off a stack first.
    Split {
        item: ForSale,
        count: u32,
    },
    Fatal(String),
}

/// One trade: buy what is wanted and can be paid for and carried; else sell; else split a stack
/// whose pyreals would not fit.
#[must_use]
pub fn next_trade(counter: &Counter, seen: &Seen, wishes: &[Wish], sales: &[ForSale]) -> Trade {
    let mut lines: Vec<(usize, u64)> = Vec::new();
    let (mut cost, mut slots, mut packs) = (0u64, 0u64, 0u64);
    let (funds, free, free_packs) = (
        seen.funds,
        u64::from(seen.free_main),
        u64::from(seen.free_packs),
    );
    // UtilityBelt's second ordering: by the listing's own value, over the price order.
    let mut wanted: Vec<&Wish> = wishes.iter().collect();
    wanted.sort_by_key(|w| counter.listings[w.listing].value);
    for wish in wanted {
        let l = &counter.listings[wish.listing];
        let price = unit_price(counter, l);
        if price == 0 {
            return Trade::Fatal(format!(
                "AutoVendor Fatal - No vendor price found while adding {}",
                l.name
            ));
        }
        let spare = u64::from(!is_note(l.item_type));
        let fits = if l.pack_slot {
            free_packs.saturating_sub(packs) > 0
        } else {
            free.saturating_sub(slots) > spare
        };
        if cost.saturating_add(price) <= funds && fits {
            let mut count = ((funds - cost) / price).min(wish.amount).min(MAX_BUY_COUNT);
            if let Some(has) = l.amount {
                count = count.min(u64::from(has));
            }
            if l.pack_slot {
                count = count.min(free_packs - packs);
            } else if free < slots_for(l, count) + slots {
                // Only what fits, keeping two slots spare.
                let fit = u64::from(l.max_stack.max(1)) * free.saturating_sub(2 + slots);
                count = count.min(fit);
            }
            if count > 0 && cost.saturating_add(estimate_cost(counter, l, count)) > funds {
                count = most_affordable(counter, l, count, funds - cost);
            }
            if count == 0 {
                break;
            }
            lines.push((wish.listing, count));
            if l.pack_slot {
                packs += count;
            } else {
                slots += slots_for(l, count);
            }
            cost = cost.saturating_add(estimate_cost(counter, l, count));
            if wish.amount > count {
                break;
            }
        } else if !lines.is_empty() {
            break;
        }
    }
    if !lines.is_empty() {
        return Trade::Buy { lines, total: cost };
    }

    let stack_of_pyreals = u64::from(seen.pyreal_stack.max(1));
    // A main-pack slot is always left free.
    let pyreals_fit = |amount: u64| free > amount.div_ceil(stack_of_pyreals);
    let mut chosen: Vec<ForSale> = Vec::new();
    let mut total = 0u64;
    for item in sales {
        if chosen.len() >= MAX_SELL_LINES {
            break;
        }
        // Never a trade note, whatever the list says.
        if is_note(item.item_type) {
            continue;
        }
        let payout = vendor_pays(counter.buy_rate, false, u64::from(item.value));
        if !pyreals_fit(total.saturating_add(payout)) {
            if chosen.is_empty() {
                #[allow(
                    clippy::cast_precision_loss,
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss
                )]
                // LINT-OK: pack slots and stacks, far within f64 and never negative.
                let part = (free.saturating_sub(2) as f64 * stack_of_pyreals as f64
                    / (payout as f64 / f64::from(item.stack)))
                .floor() as u64;
                let part = u32::try_from(part).unwrap_or(u32::MAX).min(item.stack - 1);
                if part > 0 {
                    return Trade::Split {
                        item: item.clone(),
                        count: part,
                    };
                }
                return Trade::Fatal(format!(
                    "AutoVendor Fatal - No inventory room to sell {}",
                    item.name
                ));
            }
            break;
        }
        total += payout;
        chosen.push(item.clone());
    }
    if chosen.is_empty() {
        Trade::Done
    } else {
        Trade::Sell {
            items: chosen,
            total,
        }
    }
}

/// `/ub vendor addsell`: the whole stacks that fit in `count`, how many are still missing, and
/// the smallest bigger stack to split them from.
#[must_use]
pub fn add_sell_plan(matches: &[(u32, u32)], count: u32) -> (Vec<u32>, u32, Option<u32>) {
    let mut whole = Vec::new();
    let mut needed = count;
    let mut bigger: BTreeMap<u32, u32> = BTreeMap::new();
    for (id, stack) in matches {
        if needed == 0 {
            break;
        }
        let stack = (*stack).max(1);
        if stack <= needed {
            whole.push(*id);
            needed -= stack;
        } else {
            bigger.entry(stack).or_insert(*id);
        }
    }
    let from = (needed > 0)
        .then(|| bigger.range(needed + 1..).next().map(|(_, id)| *id))
        .flatten();
    (whole, needed, from)
}

/// The shop's category names, for the test report.
#[must_use]
pub fn category(item_type: u32) -> String {
    const NAMES: [(u32, &str); 24] = [
        (0x0000_0001, "Weapons"),
        (0x0000_0002, "Armor"),
        (0x0000_0004, "Clothing"),
        (0x0000_0008, "Jewelry"),
        (0x0000_0010, "Miscellaneous"),
        (0x0000_0020, "Food"),
        (0x0000_0080, "Miscellaneous"),
        (0x0000_0100, "Weapons"),
        (0x0000_0200, "Containers"),
        (0x0000_0400, "Miscellaneous"),
        (0x0000_0800, "Gems"),
        (0x0000_1000, "Spell Components"),
        (0x0000_2000, "Books, Paper"),
        (0x0000_4000, "Keys, Tools"),
        (0x0000_8000, "Magic Items"),
        (0x0004_0000, "Trade Notes"),
        (0x0008_0000, "Mana Stones"),
        (0x0010_0000, "Services"),
        (0x0040_0000, "Cooking Items"),
        (0x0080_0000, "Alchemical Items"),
        (0x0100_0000, "Fletching Items"),
        (0x0400_0000, "Alchemical Items"),
        (0x0800_0000, "Fletching Items"),
        (0x2000_0000, "Keys, Tools"),
    ];
    NAMES
        .iter()
        .find(|(bit, _)| item_type & bit != 0)
        .map_or_else(
            || format!("Unknown Category 0x{item_type:08X}"),
            |(_, name)| (*name).to_owned(),
        )
}
