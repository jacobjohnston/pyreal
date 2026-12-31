//! AutoVendor's planning: what is wanted from the vendor's list, what may be sold to it, and the
//! one trade to make next. RynthAi's port of UtilityBelt's `DoVendoring`, `GetBuyItems` and
//! `GetSellItems`, with Auto-Sell's own refusals over it: nothing here sells what Auto-Sell keeps,
//! but for trade notes. As RynthAi's, a note is sold only to pay for a ware the profile wants, one
//! note at a time. A stack too big to sell is split, after its item's part stacks are merged down
//! to one, and each stack is valued at the unit value its item's stacks carry most.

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

/// What the character pays for one stack worth `value` at a vendor selling at `rate`. A vendor
/// whose rate is 0 is free, as a storage vault is, and charges nothing at all.
#[must_use]
pub fn player_pays(rate: f32, note: bool, value: u64) -> u64 {
    if rate == 0.0 {
        return 0;
    }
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

/// What the vendor pays for one item (the whole stack) worth `value`, buying at `rate`. A vendor
/// whose rate is 0 pays nothing, for a trade note too.
#[must_use]
pub fn vendor_pays(rate: f32, note: bool, value: u64) -> u64 {
    if rate == 0.0 {
        return 0;
    }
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
    } else if let Some(n) = t.never_sell.filter(|n| *n != NeverSell::TradeNote) {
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

/// Whether the profile sells `t` by Auto-Sell's test. A trade note is judged as any other item
/// here: only the planner decides when one goes.
fn profile_sells(gate: &AutoSell, t: &Thing) -> bool {
    if spare_bag(t) {
        return true;
    }
    if t.never_sell == Some(NeverSell::TradeNote) {
        let mut t = t.clone();
        t.never_sell = None;
        gate.sells(&t)
    } else {
        gate.sells(t)
    }
}

/// Whether AutoVendor would sell the carried item `id` with no particular vendor open: nothing
/// about it forbids a sale, and the profile sells it.
#[must_use]
pub fn would_sell(seen: &Seen, id: u32) -> bool {
    let gate = gate();
    seen.inventory
        .items
        .get(&id)
        .is_some_and(|t| never_sold(seen, t, false).is_none() && profile_sells(&gate, t))
}

/// Whether `t` is a bag of salvage. A server's own crafting items and Foolproof materials share the
/// item type, and the name tells them apart ("Tourmaline Hammer").
fn is_bag(t: &Thing) -> bool {
    let name = t.name.to_ascii_lowercase();
    t.bag.is_some() && name.contains("salvage") && !name.contains("foolproof")
}

/// A salvage bag sells with no rule of its own, or with only the Salvage rule that looted the item,
/// unless a Keep rule may match it (`AutoVendorRules.JudgeSell`): salvage is farmed for pyreals.
fn spare_bag(t: &Thing) -> bool {
    is_bag(t)
        && t.judged.as_ref().is_some_and(|j| {
            j.kept_by.is_none()
                && match j.verdict {
                    Verdict::Leave => j.rule.is_none(),
                    Verdict::Salvage => j.certain,
                    _ => false,
                }
        })
}

/// Whether `t` is a single trade note.
fn loose_note(t: &Thing) -> bool {
    is_note(t.item_type) && t.stack <= 1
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
    /// Its class (the weenie class id), 0 when unknown. Only the same class stacks together.
    pub class: u32,
    pub item_type: u32,
    pub stack: u32,
    /// The most one stack holds, 1 for an item that does not stack. A stack below it is a part.
    pub max_stack: u32,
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
            class: t.class,
            item_type: t.item_type,
            stack: t.stack.max(1),
            max_stack: t.max_stack,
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

    /// As [`Self::of`], valued at the unit value most of its kind carries (see [`SplitOffs`]).
    fn priced(seen: &Seen, t: &Thing, units: &BTreeMap<StackKey, u32>) -> Self {
        let mut s = Self::of(seen, t);
        if t.max_stack > 1 {
            let unit = units
                .get(&StackKey::of(t))
                .copied()
                .filter(|u| *u > 0)
                .unwrap_or_else(|| unit_value(t.value, t.stack));
            s.value =
                u32::try_from(u64::from(unit) * u64::from(t.stack.max(1))).unwrap_or(u32::MAX);
        }
        s
    }
}

/// Whether two stacks are of the same item, by class when both are known and else by name.
#[must_use]
pub fn same_item(a: &ForSale, b: &ForSale) -> bool {
    if a.class != 0 && b.class != 0 {
        a.class == b.class
    } else {
        a.name == b.name
    }
}

/// Whether `t` is of the item named `name` of `class` (0 when unknown).
pub(super) fn same_thing(t: &Thing, name: &str, class: u32) -> bool {
    if class != 0 && t.class != 0 {
        t.class == class
    } else {
        t.name == name
    }
}

/// What the character has on it, worn or in its packs.
pub(super) fn held(inv: &Inventory) -> impl Iterator<Item = &Thing> + '_ {
    inv.items
        .values()
        .filter(|t| t.worn || inv.is_pack(t.container))
}

/// What counts one item's stacks together, its class when known and else its name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum StackKey {
    Class(u32),
    Name(String),
}

impl StackKey {
    fn of(t: &Thing) -> Self {
        if t.class == 0 {
            Self::Name(t.name.clone())
        } else {
            Self::Class(t.class)
        }
    }
}

/// What AutoVendor remembers of the stacks its splits made, over its runs. A stack keeps its old
/// value after a split, too high, or after a merge, too low, so one stack's value can't be trusted
/// to say what the item is worth. A stack a split has just made comes from the server with its
/// value fresh, so that unit is kept for the item. Else the unit value most of its units carry
/// is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SplitOffs {
    /// Stacks a split made to be sold, with the rule that sold the stack they came from and the
    /// count each was made with. They are sold even when a rule reads the smaller stack
    /// differently.
    pub made: BTreeMap<u32, (String, u32)>,
    /// The unit value read off a stack a split made, by item.
    pub fresh: BTreeMap<StackKey, u32>,
}

impl SplitOffs {
    /// Look at the pack. A stack a split made is forgotten once it is gone, and its unit value is
    /// kept while it still holds what the split made.
    pub fn read(&mut self, inv: &Inventory) {
        self.made.retain(|id, _| inv.items.contains_key(id));
        for t in held(inv) {
            let stack = t.stack.max(1);
            if t.value == 0 || t.max_stack < 2 {
                continue;
            }
            let unit = t.value / stack;
            let fresh = self
                .made
                .get(&t.id)
                .is_some_and(|(_, made)| fresh_split_reading(*made, stack));
            if unit > 0 && fresh {
                self.fresh.insert(StackKey::of(t), unit);
            }
        }
    }

    /// The unit value to trust for each item that stacks.
    #[must_use]
    pub fn true_units(&self, inv: &Inventory) -> BTreeMap<StackKey, u32> {
        let mut votes: BTreeMap<StackKey, BTreeMap<u32, u64>> = BTreeMap::new();
        for t in held(inv) {
            let stack = t.stack.max(1);
            if t.value == 0 || t.max_stack < 2 {
                continue;
            }
            *votes
                .entry(StackKey::of(t))
                .or_default()
                .entry(t.value / stack)
                .or_default() += u64::from(stack);
        }
        votes
            .into_iter()
            .map(|(key, by_unit)| {
                let fresh = self.fresh.get(&key).copied().unwrap_or(0);
                (key, true_unit(&by_unit, fresh))
            })
            .collect()
    }
}

/// The unit value to trust for one item. One read off a stack a split has just made wins, else
/// [`most_carried_unit`] does.
#[must_use]
pub fn true_unit(units_by_value: &BTreeMap<u32, u64>, fresh: u32) -> u32 {
    if fresh > 0 {
        fresh
    } else {
        most_carried_unit(units_by_value)
    }
}

/// A stack a split made reads fresh only while it still holds what the split made. Split again or
/// partly sold, its value is as old as any other's.
#[must_use]
pub const fn fresh_split_reading(made: u32, now: u32) -> bool {
    made > 0 && now == made
}

/// The unit value the most units carry. On a tie the higher one wins, which keeps to the safe side
/// of a vendor's most.
#[must_use]
pub fn most_carried_unit(units_by_value: &BTreeMap<u32, u64>) -> u32 {
    let mut best = (0, None);
    for (unit, units) in units_by_value {
        if best
            .1
            .is_none_or(|b| *units > b || (*units == b && *unit > best.0))
        {
            best = (*unit, Some(*units));
        }
    }
    best.0
}

/// Whether nothing is sold to the open vendor, as it pays nothing (its buy rate is 0) and the
/// profile is `default.utl`. A default profile's Sell rules are written to turn loot into pyreals, and
/// would hand every item they match to such a vendor for nothing. A vault the player means to
/// fill gets its own profile, which sells to it as written.
#[must_use]
pub fn sells_for_nothing(counter: &Counter, seen: &Seen) -> bool {
    counter.buy_rate == 0.0 && !seen.own_profile
}

/// What the profile sells to this vendor, cheapest payout first. `skip` holds what a trade left
/// unsold. A stack a split made to be sold is sold whatever a rule says of it now.
#[must_use]
pub fn for_sale(
    counter: &Counter,
    seen: &Seen,
    settings: &VendorSettings,
    skip: &BTreeSet<u32>,
    offs: &SplitOffs,
) -> Vec<ForSale> {
    if !settings.selling || sells_for_nothing(counter, seen) {
        return Vec::new();
    }
    let gate = gate();
    let units = offs.true_units(&seen.inventory);
    let mut out: Vec<ForSale> = seen
        .inventory
        .carried()
        .filter(|t| !skip.contains(&t.id))
        .filter(|t| never_sold(seen, t, settings.main_pack_only).is_none())
        .filter(|t| seen.carried.get(&t.id).is_some_and(|c| c.takes))
        .filter_map(|t| {
            let mut s = ForSale::priced(seen, t, &units);
            if profile_sells(&gate, t) {
                return Some(s);
            }
            let (rule, _) = offs.made.get(&t.id)?;
            s.rule = if rule.is_empty() {
                "split off to sell".to_owned()
            } else {
                format!("{rule} (split off to sell)")
            };
            Some(s)
        })
        .collect();
    out.sort_by_key(|s| {
        (
            is_note(s.item_type),
            vendor_pays(counter.buy_rate, is_note(s.item_type), u64::from(s.value)),
        )
    });
    out
}

/// Single trade notes that may be sold and that no Sell rule takes on their own: most often a Keep
/// rule written for the vendor's listing ("Value = 250,000") that a one-note stack also matches.
/// Notes are all alike, so when one note has to pay for a ware, one of these goes before a split.
#[must_use]
pub fn spare_notes(
    seen: &Seen,
    settings: &VendorSettings,
    skip: &BTreeSet<u32>,
    offs: &SplitOffs,
) -> Vec<ForSale> {
    if !settings.selling
        || seen
            .counter
            .as_ref()
            .is_some_and(|c| sells_for_nothing(c, seen))
    {
        return Vec::new();
    }
    let gate = gate();
    let units = offs.true_units(&seen.inventory);
    seen.inventory
        .carried()
        .filter(|t| loose_note(t) && !skip.contains(&t.id) && !offs.made.contains_key(&t.id))
        .filter(|t| never_sold(seen, t, settings.main_pack_only).is_none())
        .filter(|t| !profile_sells(&gate, t))
        .filter(|t| seen.carried.get(&t.id).is_some_and(|c| c.takes))
        .map(|t| {
            let mut s = ForSale::priced(seen, t, &units);
            s.rule = if s.rule.is_empty() {
                "loose note".to_owned()
            } else {
                format!("loose note, rule '{}' alone keeps it", s.rule)
            };
            s
        })
        .collect()
}

/// Stacks a split made and single notes that still wait for their appraisal before they can be
/// sold. A split or a merge of the same item, or the end of a run with a ware still wanted, waits
/// for them, as the stack may be the very one the trade needs.
#[must_use]
pub fn awaiting_id(
    seen: &Seen,
    settings: &VendorSettings,
    skip: &BTreeSet<u32>,
    offs: &SplitOffs,
) -> Vec<ForSale> {
    if !settings.selling
        || seen
            .counter
            .as_ref()
            .is_some_and(|c| sells_for_nothing(c, seen))
    {
        return Vec::new();
    }
    seen.inventory
        .carried()
        .filter(|t| !skip.contains(&t.id) && !t.appraised)
        .filter(|t| loose_note(t) || offs.made.contains_key(&t.id))
        .filter(|t| never_sold(seen, t, settings.main_pack_only) == Some("not identified"))
        .map(|t| ForSale::of(seen, t))
        .collect()
}

/// What a Sell rule points at and is not sold, with why, for the test report.
#[must_use]
pub fn held_back(seen: &Seen, settings: &VendorSettings) -> Vec<(String, String)> {
    if !settings.selling {
        return Vec::new();
    }
    if let Some(c) = seen.counter.as_ref().filter(|c| sells_for_nothing(c, seen)) {
        return vec![(
            "everything".to_owned(),
            format!(
                "{} pays nothing (buy rate 0) and the profile is default.utl",
                c.name
            ),
        )];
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
                None if !profile_sells(&gate, t) => {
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
/// vendor buys, and a Sell rule might take them. A single note and a stack a split made are
/// appraised whatever rule reads them.
#[must_use]
pub fn to_identify(
    counter: &Counter,
    seen: &Seen,
    settings: &VendorSettings,
    offs: &SplitOffs,
) -> Vec<u32> {
    if !settings.selling || sells_for_nothing(counter, seen) {
        return Vec::new();
    }
    seen.inventory
        .carried()
        .filter(|t| never_sold(seen, t, settings.main_pack_only) == Some("not identified"))
        .filter(|t| t.item_type & counter.types != 0)
        .filter(|t| match t.judged.as_ref() {
            // A single note may have to pay for a ware, and a stack a split made is sold,
            // whatever rule reads them.
            _ if loose_note(t) || offs.made.contains_key(&t.id) => true,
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
    /// Nothing is left to do, with why a ware the profile wants by count was not bought.
    Done(Option<String>),
    /// Each ware's place in the vendor's list and how many, and what it comes to.
    Buy {
        lines: Vec<(usize, u64)>,
        total: u64,
    },
    Sell {
        items: Vec<ForSale>,
        total: u64,
    },
    /// Split `count` off a stack first, and why.
    Split {
        item: ForSale,
        count: u32,
        why: String,
    },
    /// Put one part stack onto another of the same item first, and why.
    Merge {
        source: ForSale,
        target: ForSale,
        why: String,
    },
    Fatal(String),
}

/// One trade: buy what is wanted and can be paid for and carried; else sell; else split a stack
/// whose pyreals would not fit.
#[must_use]
pub fn next_trade(counter: &Counter, seen: &Seen, wishes: &[Wish], sales: &[ForSale]) -> Trade {
    next_trade_with(counter, seen, wishes, sales, &[])
}

/// The first single note of `like`'s kind in `list`.
fn single_note<'a>(list: &'a [ForSale], like: &ForSale) -> Option<&'a ForSale> {
    list.iter().find(|s| {
        is_note(s.item_type) && s.stack <= 1 && (same_item(s, like) || s.name == like.name)
    })
}

/// [`next_trade`], with the [`spare_notes`] that may pay for a ware.
#[must_use]
pub fn next_trade_with(
    counter: &Counter,
    seen: &Seen,
    wishes: &[Wish],
    sales: &[ForSale],
    spare: &[ForSale],
) -> Trade {
    // The ware wanted first, which notes may be sold to pay for. A vendor paid in another
    // currency is not paid by what is sold to it.
    let next_buy = wishes
        .first()
        .filter(|_| counter.currency.is_none())
        .map(|w| &counter.listings[w.listing]);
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
        let note = is_note(item.item_type);
        let payout = vendor_pays(counter.buy_rate, note, u64::from(item.value));
        // Never notes to buy notes, and never notes when nothing is to be bought.
        if note && next_buy.is_none_or(|l| is_note(l.item_type)) {
            break;
        }
        // Notes to pay for a ware: one note at a time, and on its own.
        if let (Some(want), true) = (next_buy, note) {
            if !chosen.is_empty() {
                break;
            }
            let unit = payout / u64::from(item.stack.max(1));
            if !pyreals_fit(unit) {
                return Trade::Fatal(format!(
                    "AutoVendor Fatal - No inventory room to sell {}",
                    item.name
                ));
            }
            if let Some(one) = single_note(sales, item).or_else(|| single_note(spare, item)) {
                return Trade::Sell {
                    items: vec![one.clone()],
                    total: vendor_pays(counter.buy_rate, true, u64::from(one.value)),
                };
            }
            let why = format!("one {} to afford {}", item.name, want.name);
            return split_clean(counter, sales, item, 1, why, None);
        }
        if !pyreals_fit(total.saturating_add(payout)) {
            if chosen.is_empty() {
                // How many of the stack the pyreals of `slots` slots hold.
                #[allow(
                    clippy::cast_precision_loss,
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss
                )]
                let most = |slots: u64| {
                    let unit = payout as f64 / f64::from(item.stack.max(1));
                    if unit <= 0.0 {
                        return 0;
                    }
                    // LINT-OK: pack slots and stacks, far within f64 and never negative.
                    let n = (slots as f64 * stack_of_pyreals as f64 / unit).floor() as u64;
                    u32::try_from(n).unwrap_or(u32::MAX)
                };
                let part = most(free.saturating_sub(2)).min(item.stack.max(1) - 1);
                // A part stack sold whole frees its own slot for the pyreals, so it may be one
                // slot's worth bigger than a split.
                let whole_up_to = most(free.saturating_sub(1));
                if part > 0 {
                    let why = "the pyreals for the whole stack won't fit".to_owned();
                    return split_clean(counter, sales, item, part, why, Some(whole_up_to));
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
        Trade::Done(unmet_buy(counter, seen, wishes, sales, spare))
    } else {
        Trade::Sell {
            items: chosen,
            total,
        }
    }
}

/// A split that lands on another part stack of the same item joins it, and the split-off amount
/// never shows up to be sold. So part stacks are first merged down to one. With one part stack
/// left it is sold whole when it fits, else split from, and with none `item` is split as asked.
/// A part stack up to `whole_up_to` (at least `count`) is sold whole. An item whose most to a
/// stack is unknown is split plainly.
pub(super) fn split_clean(
    counter: &Counter,
    sales: &[ForSale],
    item: &ForSale,
    count: u32,
    why: String,
    whole_up_to: Option<u32>,
) -> Trade {
    if item.max_stack <= 1 {
        return Trade::Split {
            item: item.clone(),
            count,
            why,
        };
    }
    let mut parts: Vec<&ForSale> = sales
        .iter()
        .filter(|s| same_item(s, item) && s.stack > 0 && s.stack < item.max_stack)
        .collect();
    parts.sort_by_key(|s| std::cmp::Reverse(s.stack));
    // A part stack that fits is sold first, the stack a split just made or any leftover.
    let whole = whole_up_to.map_or(count, |w| w.max(count));
    if let Some(fits) = parts.iter().find(|s| s.stack <= whole) {
        return Trade::Sell {
            items: vec![(*fits).clone()],
            total: vendor_pays(
                counter.buy_rate,
                is_note(fits.item_type),
                u64::from(fits.value),
            ),
        };
    }
    match parts.as_slice() {
        [first, .., last] => Trade::Merge {
            source: (*last).clone(),
            target: (*first).clone(),
            why: format!(
                "one partial {} stack, so the split makes a new stack",
                item.name
            ),
        },
        [only] if only.id != item.id => Trade::Split {
            item: (*only).clone(),
            count,
            why,
        },
        _ => Trade::Split {
            item: item.clone(),
            count,
            why,
        },
    }
}

/// Why the run ends with a ware a Keep # rule wants still short, or `None` when nothing is wanted
/// by count. A Keep rule buys all that can be paid for, so running out of money is how it ends.
#[must_use]
pub fn unmet_buy(
    counter: &Counter,
    seen: &Seen,
    wishes: &[Wish],
    sales: &[ForSale],
    spare: &[ForSale],
) -> Option<String> {
    let w = wishes.iter().find(|w| w.amount != u64::MAX)?;
    let l = &counter.listings[w.listing];
    let what = format!("{}x {}", super::grouped(w.amount), l.name);
    let rule = if w.rule.is_empty() {
        String::new()
    } else {
        format!(" (rule '{}')", w.rule)
    };
    let note = is_note(l.item_type);
    let fits = if l.pack_slot {
        seen.free_packs > 0
    } else {
        seen.free_main > u32::from(!note)
    };
    if !fits {
        return Some(if l.pack_slot {
            format!("can't buy {what}{rule}, as no pack slot is free.")
        } else {
            format!(
                "can't buy {what}{rule} with only {} free main-pack slot(s), as one always stays free.",
                seen.free_main
            )
        });
    }
    let price = unit_price(counter, l);
    if price > seen.funds {
        let currency = if counter.currency.is_some() {
            "currency"
        } else {
            "pyreals"
        };
        let head = format!(
            "can't buy {what}{rule}. It costs {} {currency} each and you have {}.",
            super::grouped(price),
            super::grouped(seen.funds)
        );
        let any_note = sales.iter().any(|s| is_note(s.item_type));
        let any_other = sales.iter().any(|s| !is_note(s.item_type));
        return Some(if counter.currency.is_some() {
            format!("{head} Selling can't pay a vendor of another currency.")
        } else if note {
            format!("{head} Notes are never sold to buy notes.")
        } else if let (false, Some(loose)) = (any_note, spare.first()) {
            format!(
                "{head} No Sell rule matches a note stack here, so the loose {} ({}) stays.",
                loose.name, loose.rule
            )
        } else if !any_note && !any_other {
            format!("{head} Nothing the profile sells is here to pay for it.")
        } else {
            head
        });
    }
    Some(format!("can't buy {what}{rule}."))
}

/// Where a split went, as [`resolve_split`] judges it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitOutcome {
    Pending,
    /// A stack of the item that was not there before the split, which the split made.
    NewStack {
        id: u32,
        count: u32,
    },
    /// No new stack, but one that was there grew by the amount while the source shrank by it. The
    /// split went onto it.
    JoinedStack {
        id: u32,
        count: u32,
    },
    /// Neither showed up in time.
    Failed,
}

/// Where a split of `amount` off a stack of `source_before` (now `source_now`, 0 when gone) went.
/// `siblings` are the item's stacks and their counts when the split was sent, `created` what came
/// into the pack since, and `stacks_now` each stack of the item now, its count and whether it was
/// there before.
#[must_use]
pub fn resolve_split(
    amount: u32,
    source_before: u32,
    source_now: u32,
    siblings: &BTreeMap<u32, u32>,
    created: &BTreeSet<u32>,
    stacks_now: &[(u32, u32, bool)],
    timed_out: bool,
) -> SplitOutcome {
    let shrank = source_before.checked_sub(source_now) == Some(amount);
    // A stack that came after the split, the right count first. A split by hand of another
    // amount could land in the same wait.
    let mut other = None;
    for &(id, count, existed) in stacks_now {
        if existed || !created.contains(&id) {
            continue;
        }
        if count == amount {
            return SplitOutcome::NewStack { id, count };
        }
        other = other.or(Some((id, count)));
    }
    // Another count may not be readable yet. It is the split's once the source shrank by the
    // amount, or when the wait is over and nothing better came.
    if let Some((id, count)) = other.filter(|_| shrank || timed_out) {
        return SplitOutcome::NewStack { id, count };
    }
    // What came was missed, so a stack that was not there and holds just the amount.
    if let Some(&(id, count, _)) = stacks_now
        .iter()
        .find(|(_, count, existed)| !existed && *count == amount)
    {
        return SplitOutcome::NewStack { id, count };
    }
    // Nothing new, so the units went onto a stack that was there, as the source shrank by them.
    if source_now > 0 && source_now + amount <= source_before {
        for &(id, count, existed) in stacks_now {
            let Some(before) = siblings.get(&id).filter(|_| existed) else {
                continue;
            };
            if count.checked_sub(*before) == Some(amount) && shrank {
                return SplitOutcome::JoinedStack { id, count };
            }
        }
    }
    if timed_out {
        SplitOutcome::Failed
    } else {
        SplitOutcome::Pending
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
