//! AutoVendor: RynthAi's port of UtilityBelt's AutoVendor. When a vendor opens (or on
//! `/ub autovendor`) the pack is judged by a loot profile named for the vendor, what a Sell rule
//! might take is appraised, and then one trade at a time is made until nothing is left: buy what
//! Keep and Keep # rules want, else sell what Sell rules match, splitting a stack when its pyreals
//! would not fit. `/ub vendor` opens a vendor and fills a buy list and a sell list of its own.
//!
//! Nothing here touches the game: the host says what it sees ([`Seen`]) each tick and carries out
//! what comes back ([`Out`]). Test Mode sends nothing at all: it prints what would be done.
//!
//! A split goes one at a time and is watched until the pack shows where it went, over the end of
//! a run too. Part stacks of an item are merged down to one before a split, since a split lands on
//! a part stack of the same item when there is one. A stack a split made to be sold is sold even
//! when a rule reads the smaller stack differently.
//!
//! Selling goes through Auto-Sell's own refusals ([`planner::never_sold`]): a rare, a tinkered,
//! imbued, retained or inscribed item, an item never appraised, a Keep-marked one, a worn one and a
//! pack are never sold, by a profile or by a command. A trade note is sold as RynthAi sells one:
//! only to pay for a ware the profile wants, one note at a time.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use crate::command::Command;
use crate::inventory::{Inventory, Thing};

pub mod planner;
#[cfg(test)]
mod tests;

use planner::{ForSale, SplitOffs, SplitOutcome, Trade};

/// The least and most tries, and milliseconds between them, of `/ub vendor open`.
pub const TRIES: (u32, u32) = (1, 20);
pub const TRIES_MS: (u32, u32) = (500, 30_000);

/// With no progress this long, a run gives up.
const BAIL: Duration = Duration::from_secs(60);
/// How long the pack has to show a trade.
const CONFIRM: Duration = Duration::from_secs(15);
/// How long a trade's answer is waited for.
const TRADE_WAIT: Duration = Duration::from_secs(15);
/// How long a split stack has to arrive.
const SPLIT_WAIT: Duration = Duration::from_secs(10);
/// The wait after a refused trade.
const RETRY: Duration = Duration::from_millis(1500);
/// Failed trades before a run gives up.
const MAX_FAILURES: u32 = 3;
/// How long an appraisal is waited for, and how often it is asked.
const APPRAISAL_WAIT: Duration = Duration::from_secs(5);
const APPRAISAL_TRIES: u8 = 3;
/// How long `addsell` waits for its appraisals.
const ADD_WAIT: Duration = Duration::from_secs(5);
/// The first try of `/ub vendor open` comes this long after it.
const FIRST_TRY: Duration = Duration::from_millis(250);
/// The most appraisals `addsell` asks at once.
const ADD_APPRAISALS: usize = 20;
/// The most single items one buy asks for.
const MAX_SINGLES: u64 = 1000;
/// The most held-back items the test report names.
const REPORT_HELD: usize = 10;
/// Splits and merges in a row with no trade between them before a run gives up. They only get the
/// stacks ready for a trade, so more of them are going round in circles.
const MAX_TIDY_STEPS: u32 = 8;
/// How often an appraisal outside the run's first round of them is asked, and how many times.
const ID_RESEND: Duration = Duration::from_millis(1500);
const ID_TRIES: u8 = 3;
/// How long a run waits before it looks again for an appraisal it waits on.
const ID_WAIT: Duration = Duration::from_millis(500);

/// AutoVendor's settings, with RynthAi's defaults: off, and in Test Mode when turned on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VendorSettings {
    pub enabled: bool,
    pub buying: bool,
    pub selling: bool,
    /// Only print what would be done.
    pub test_mode: bool,
    /// Say the end of a run, and failures, as a tell to oneself.
    pub think: bool,
    /// Say a vendor's rates when it opens.
    pub merchant_info: bool,
    pub main_pack_only: bool,
    /// `/ub vendor open`'s tries, and milliseconds between them.
    pub tries: u32,
    pub tries_ms: u32,
}

impl Default for VendorSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            buying: true,
            selling: true,
            test_mode: true,
            think: false,
            merchant_info: true,
            main_pack_only: false,
            tries: 4,
            tries_ms: 5000,
        }
    }
}

/// What the profile says to buying a ware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// Keep this many (Keep #); `None`: all that can be paid for (Keep).
    pub keep: Option<u32>,
    pub rule: String,
}

/// One row of the open vendor's list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub id: u32,
    pub name: String,
    pub item_type: u32,
    /// How many the vendor has; `None`: as many as are asked.
    pub amount: Option<u32>,
    pub stack: u32,
    pub max_stack: u32,
    /// The listed stack's value.
    pub value: u32,
    /// Takes a pack slot, not an item slot.
    pub pack_slot: bool,
    /// A pack (not a focus): its Keep # counts the packs carried.
    pub container: bool,
    pub wanted: Option<Wanted>,
}

/// The open vendor.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counter {
    pub vendor: u32,
    pub name: String,
    /// It pays this share of value for what it buys.
    pub buy_rate: f32,
    /// It asks this share of value for what it sells.
    pub sell_rate: f32,
    /// The item types it buys.
    pub types: u32,
    /// Another currency's name, at a vendor not paid in pyreals.
    pub currency: Option<String>,
    pub listings: Vec<Listing>,
}

/// What [`Inventory`] does not say of a carried item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Carried {
    /// The open vendor takes it.
    pub takes: bool,
    /// It has room for items inside.
    pub holds: bool,
    pub focus: bool,
    /// "Main Pack", or the side pack's name and number.
    pub place: String,
    /// Where it comes in the packs.
    pub order: u32,
}

/// What the host sees this tick.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub counter: Option<Counter>,
    /// Judged by the vendor's profile.
    pub inventory: Arc<Inventory>,
    pub carried: std::collections::BTreeMap<u32, Carried>,
    /// Pyreals, or the vendor's currency.
    pub funds: u64,
    /// Free item slots in the main pack.
    pub free_main: u32,
    pub free_packs: u32,
    pub pyreal_stack: u32,
    /// Every carried item has its verdict.
    pub judged: bool,
    /// An item may be moved or traded now.
    pub ready: bool,
    /// The vendor window's own buy list, and its sell list, have rows.
    pub listed: (bool, bool),
    /// The profile is the vendor's own, or one named on `/ub autovendor`, and not `default.utl`.
    pub own_profile: bool,
}

/// What AutoVendor asks of the host.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// A line in the chat.
    Say(String),
    /// A line sent as a tell to oneself, which metas watch for.
    Think(String),
    /// A command whose answer comes back through [`AutoVendor::answered`].
    Act(Command),
    /// A command with no answer awaited.
    Do(Command),
    /// Empty the vendor window's buy list, or its sell list, of what a failed trade left on it.
    Clear { sell: bool },
    /// Stop walking up to a vendor that would not open.
    LetGo,
}

#[derive(Debug, Clone, Default)]
struct Expect {
    sold: Vec<u32>,
    /// A ware's name, and how many the character has once it has come.
    bought: Vec<(String, u64)>,
}

#[derive(Debug, Clone)]
enum Phase {
    /// Waiting for the pack to be judged.
    Look,
    Identify {
        queue: Vec<(u32, u8)>,
        asked: Option<(u32, Duration)>,
    },
    Ready,
    Trading {
        buy: bool,
        sent: Duration,
        expect: Expect,
    },
    Confirming {
        buy: bool,
        until: Duration,
        expect: Expect,
    },
    /// Waiting for the pack to show where the split went.
    Splitting,
    /// One stack put onto another, done when either count moves.
    Merging {
        source: u32,
        target: u32,
        source_count: u32,
        target_count: u32,
        name: String,
        until: Duration,
    },
}

/// A split sent and not yet seen in the pack. It outlives the run, so a vendor closed in the
/// middle of one still learns where the units went, and the next run does not split again.
#[derive(Debug, Clone)]
struct PendingSplit {
    source: u32,
    source_before: u32,
    amount: u32,
    name: String,
    class: u32,
    /// The rule that sold the stack it comes from.
    rule: String,
    /// Every item before the split.
    before: BTreeSet<u32>,
    /// The item's stacks and their counts before the split.
    siblings: BTreeMap<u32, u32>,
    until: Duration,
}

/// How a split watched came out.
#[derive(Debug, Clone)]
enum SplitEnd {
    /// It is in the pack, as a new stack or on one that was there.
    Done {
        new: bool,
    },
    Failed(String),
}

#[derive(Debug, Clone)]
struct Session {
    vendor: u32,
    name: String,
    phase: Phase,
    bail_at: Duration,
    next_at: Duration,
    failures: u32,
    /// Items a trade left unsold.
    skip: BTreeSet<u32>,
    /// Wares a buy was sent for that never came: not asked for again this run.
    unbought: BTreeSet<String>,
    told_waiting: bool,
    /// Splits or merges that never showed up, in a row.
    tidy_fails: u32,
    /// Splits and merges since the last trade.
    tidy_steps: u32,
}

#[derive(Debug, Clone)]
struct Opening {
    target: u32,
    tried: u32,
    next_at: Duration,
}

#[derive(Debug, Clone)]
struct Adding {
    query: String,
    partial: bool,
    count: u32,
    until: Duration,
    split: Option<AddSplit>,
}

#[derive(Debug, Clone)]
struct AddSplit {
    name: String,
    missing: u32,
    before: BTreeSet<u32>,
    asked: bool,
}

/// AutoVendor's run, its vendor opener and its two lists.
#[derive(Debug, Clone, Default)]
pub struct AutoVendor {
    pub settings: VendorSettings,
    session: Option<Session>,
    opening: Option<Opening>,
    /// Walking and looting wait until then after a try to open a vendor.
    hold_until: Duration,
    adding: Option<Adding>,
    buy_list: Vec<(u32, u64)>,
    sell_list: Vec<u32>,
    pending: Option<PendingSplit>,
    offs: SplitOffs,
    /// Appraisals asked outside a run's first round of them, how often, and when last.
    extra_ids: BTreeMap<u32, (u8, Duration)>,
}

/// A number with its thousands marked.
#[must_use]
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn named(name: &str, query: &str, partial: bool) -> bool {
    let (name, query) = (name.to_lowercase(), query.to_lowercase());
    if partial {
        name.contains(&query)
    } else {
        name == query
    }
}

/// The rows a buy of `count` of `listing` asks: one for a stack, one each for single items.
fn rows(listing: &Listing, count: u64) -> Vec<(u32, u32)> {
    if listing.max_stack < 2 || listing.amount.is_some_and(|a| a < 2) {
        (0..count.min(MAX_SINGLES))
            .map(|_| (listing.id, 1))
            .collect()
    } else {
        vec![(listing.id, u32::try_from(count).unwrap_or(u32::MAX))]
    }
}

fn held_of(inv: &Inventory, name: &str) -> u64 {
    inv.items
        .values()
        .filter(|t| (t.worn || inv.is_pack(t.container)) && t.name == name)
        .map(|t| u64::from(t.stack))
        .sum()
}

/// A carried stack of `name` and `count` that was not there before.
fn new_stack<'a>(
    inv: &'a Inventory,
    before: &BTreeSet<u32>,
    name: &str,
    count: u32,
) -> Option<&'a Thing> {
    inv.carried()
        .find(|t| !before.contains(&t.id) && t.stack == count && t.name.eq_ignore_ascii_case(name))
}

impl AutoVendor {
    #[must_use]
    pub fn new(settings: VendorSettings) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    /// The vendor a run is trading with.
    #[must_use]
    pub fn running(&self) -> Option<u32> {
        self.session.as_ref().map(|s| s.vendor)
    }

    /// The vendor `/ub vendor open` is trying to open.
    #[must_use]
    pub fn opening(&self) -> Option<u32> {
        self.opening.as_ref().map(|o| o.target)
    }

    /// Whether the host must say what it sees.
    #[must_use]
    pub fn looking(&self) -> bool {
        self.session.is_some() || self.adding.is_some() || self.pending.is_some()
    }

    /// Whether walking, looting and errands wait.
    #[must_use]
    pub fn holds(&self, now: Duration) -> bool {
        self.session.is_some()
            || self.adding.is_some()
            || self.opening.is_some()
            || now < self.hold_until
    }

    /// A line the player reads that metas watch for: a tell with Think on, which Test Mode never
    /// sends.
    #[must_use]
    pub fn think(&self, line: String) -> Out {
        if self.settings.think && !self.settings.test_mode {
            Out::Think(line)
        } else {
            Out::Say(line)
        }
    }

    /// Start a run at `vendor`, over any run under way.
    pub fn start(&mut self, vendor: u32, name: &str, now: Duration) {
        self.session = Some(Session {
            vendor,
            name: name.to_owned(),
            phase: Phase::Look,
            bail_at: now,
            next_at: now,
            failures: 0,
            skip: BTreeSet::new(),
            unbought: BTreeSet::new(),
            told_waiting: false,
            tidy_fails: 0,
            tidy_steps: 0,
        });
    }

    /// End the run, saying so.
    pub fn stop(&mut self) -> Vec<Out> {
        self.adding = None;
        self.session
            .take()
            .map(|s| self.think(format!("AutoVendor finished: {}", s.name)))
            .into_iter()
            .collect()
    }

    /// Drop everything without a word: the player's stop or panic.
    pub fn cancel(&mut self) {
        self.session = None;
        self.adding = None;
        self.opening = None;
        self.hold_until = Duration::ZERO;
    }

    /// The vendor `name` closed.
    pub fn closed(&mut self, name: &str) -> Vec<Out> {
        self.buy_list.clear();
        self.sell_list.clear();
        let mut out = vec![Out::Say(format!("Vendor closed: {name}"))];
        out.extend(self.stop());
        out
    }

    /// `vendor` opened.
    pub fn opened(&mut self, vendor: u32) {
        self.opening.take_if(|o| o.target == vendor);
    }

    /// `/ub vendor open`: try to open `target` until it does or the tries run out.
    pub fn open(&mut self, target: u32, now: Duration) {
        self.opening = Some(Opening {
            target,
            tried: 0,
            next_at: now + FIRST_TRY,
        });
    }

    /// `/ub vendor opencancel`.
    pub fn open_cancel(&mut self) -> Vec<Out> {
        self.hold_until = Duration::ZERO;
        self.opening
            .take()
            .map(|_| Out::LetGo)
            .into_iter()
            .collect()
    }

    /// One tick.
    pub fn tick(&mut self, now: Duration, seen: Option<&Seen>) -> Vec<Out> {
        let mut out = Vec::new();
        self.try_open(now, &mut out);
        if let Some(seen) = seen {
            self.add(now, seen, &mut out);
        }
        // A split is watched in any phase, and with no run, as one sent before the vendor closed.
        let end = seen.and_then(|seen| {
            let end = self.watch_split(now, seen, &mut out);
            self.offs.read(&seen.inventory);
            self.extra_ids
                .retain(|id, _| seen.inventory.items.contains_key(id));
            end
        });
        if let Some(mut s) = self.session.take() {
            if self.split_ended(&mut s, end, now, &mut out)
                && self.advance(&mut s, now, seen, &mut out)
            {
                self.session = Some(s);
            } else {
                out.push(self.think(format!("AutoVendor finished: {}", s.name)));
            }
        }
        out
    }

    fn try_open(&mut self, now: Duration, out: &mut Vec<Out>) {
        let tries = self.settings.tries.clamp(TRIES.0, TRIES.1);
        let wait = Duration::from_millis(u64::from(
            self.settings.tries_ms.clamp(TRIES_MS.0, TRIES_MS.1),
        ));
        let Some(o) = self.opening.as_mut().filter(|o| now >= o.next_at) else {
            return;
        };
        if o.tried < tries {
            o.tried += 1;
            o.next_at = now + wait;
            self.hold_until = now + Duration::from_millis(500) + wait;
            out.push(Out::Do(Command::Use(o.target)));
            return;
        }
        self.opening = None;
        self.hold_until = Duration::ZERO;
        out.push(Out::LetGo);
        out.push(self.think("AutoVendor failed to open vendor".to_owned()));
    }

    /// A trade that did not go through, and whether the run goes on. A sale refused for one item of
    /// `sold` the refusal names by its id leaves that item out for the rest of the run, and is not
    /// counted as a failure.
    fn failed(
        &mut self,
        s: &mut Session,
        buy: bool,
        why: &str,
        sold: &[u32],
        now: Duration,
        out: &mut Vec<Out>,
    ) -> bool {
        let what = if buy { "buy" } else { "sell" };
        out.push(Out::Say(format!(
            "AutoVendor: vendor {what} refused: {why}"
        )));
        out.push(Out::Clear { sell: !buy });
        let named = named_id(why).filter(|id| !buy && sold.contains(id));
        if named.is_some_and(|id| s.skip.insert(id)) {
            s.phase = Phase::Ready;
            s.next_at = now + RETRY;
            return true;
        }
        s.failures += 1;
        if s.failures >= MAX_FAILURES {
            out.push(self.think(format!("AutoVendor Fatal - {why}")));
            return false;
        }
        s.phase = Phase::Ready;
        s.next_at = now + RETRY;
        true
    }

    /// A split or a merge that never showed up, and whether the run goes on. Three in a row end
    /// it.
    fn tidy_failed(&self, s: &mut Session, what: &str, out: &mut Vec<Out>) -> bool {
        s.tidy_fails += 1;
        if s.tidy_fails >= MAX_FAILURES {
            out.push(self.think(format!(
                "AutoVendor Fatal - {what}, {MAX_FAILURES} consecutive times"
            )));
            return false;
        }
        s.phase = Phase::Ready;
        true
    }

    /// Ask for `id`'s appraisal outside a run's first round of them, and say whether it is worth
    /// waiting for. It is while one is asked or another may be, and not once it has come or three
    /// went unanswered.
    fn await_id(&mut self, id: u32, now: Duration, seen: &Seen, out: &mut Vec<Out>) -> bool {
        if seen.inventory.items.get(&id).is_none_or(|t| t.appraised) {
            return false;
        }
        let (tries, last) = self.extra_ids.get(&id).copied().unwrap_or_default();
        if tries > 0 && now.saturating_sub(last) < ID_RESEND {
            return true;
        }
        if tries >= ID_TRIES {
            return false;
        }
        out.push(Out::Do(Command::Appraise(id)));
        self.extra_ids.insert(id, (tries + 1, now));
        true
    }

    /// Look for where the split under way went. A stack it made is kept as one to sell, and
    /// appraised.
    fn watch_split(&mut self, now: Duration, seen: &Seen, out: &mut Vec<Out>) -> Option<SplitEnd> {
        let p = self.pending.as_ref()?;
        let inv = &seen.inventory;
        let source_now = inv.items.get(&p.source).map_or(0, |t| t.stack.max(1));
        let stacks: Vec<(u32, u32, bool)> = planner::held(inv)
            .filter(|t| planner::same_thing(t, &p.name, p.class))
            .map(|t| (t.id, t.stack.max(1), p.before.contains(&t.id)))
            .collect();
        let created: BTreeSet<u32> = stacks
            .iter()
            .filter(|(_, _, existed)| !existed)
            .map(|(id, _, _)| *id)
            .collect();
        let outcome = planner::resolve_split(
            p.amount,
            p.source_before,
            source_now,
            &p.siblings,
            &created,
            &stacks,
            now > p.until,
        );
        let p = match outcome {
            SplitOutcome::Pending => return None,
            _ => self.pending.take()?,
        };
        let (id, new) = match outcome {
            SplitOutcome::NewStack { id, count } => {
                // Only a stack the split made is sold past the rules. One it joined was there
                // before, and keeps what the profile says of it.
                if count == p.amount {
                    self.offs.made.insert(id, (p.rule.clone(), count));
                }
                (id, true)
            }
            SplitOutcome::JoinedStack { id, .. } => (id, false),
            _ => {
                return Some(SplitEnd::Failed(if source_now == p.source_before {
                    format!(
                        "splitting {} off {} changed nothing, as the server didn't split it (still x{source_now})",
                        p.amount, p.name
                    )
                } else {
                    format!(
                        "splitting {} off {} made no stack AutoVendor can find (the source went from x{} to x{source_now})",
                        p.amount, p.name, p.source_before
                    )
                }));
            }
        };
        self.await_id(id, now, seen, out);
        Some(SplitEnd::Done { new })
    }

    /// Move a run waiting on a split on as the split came out, and say whether the run goes on.
    fn split_ended(
        &self,
        s: &mut Session,
        end: Option<SplitEnd>,
        now: Duration,
        out: &mut Vec<Out>,
    ) -> bool {
        if !matches!(s.phase, Phase::Splitting) {
            return true;
        }
        match end {
            Some(SplitEnd::Done { new }) => {
                if new {
                    s.tidy_fails = 0;
                }
                s.phase = Phase::Ready;
                s.next_at = now;
                true
            }
            Some(SplitEnd::Failed(what)) => self.tidy_failed(s, &what, out),
            None => true,
        }
    }

    /// The answer to the run's last [`Out::Act`].
    pub fn answered(&mut self, result: &Result<(), String>, now: Duration) -> Vec<Out> {
        let mut out = Vec::new();
        let Some(mut s) = self.session.take() else {
            return out;
        };
        let mut goes_on = true;
        // No answer in time: it may still have gone through, so the pack is looked at.
        let silent =
            matches!(result, Err(w) if matches!(w.as_str(), "timeout" | "busy" | "stopped"));
        match (&mut s.phase, result) {
            (Phase::Identify { asked, .. }, Err(_)) => *asked = None,
            (Phase::Trading { buy, expect, .. }, result) => {
                let (buy, expect) = (*buy, std::mem::take(expect));
                match result {
                    Err(why) if !silent => {
                        goes_on = self.failed(&mut s, buy, why, &expect.sold, now, &mut out);
                    }
                    _ => {
                        s.failures = if silent { s.failures + 1 } else { 0 };
                        if s.failures >= MAX_FAILURES {
                            out.push(self.think("AutoVendor Fatal - no answer came".to_owned()));
                            goes_on = false;
                        } else {
                            s.bail_at = now;
                            s.phase = Phase::Confirming {
                                buy,
                                until: now + CONFIRM,
                                expect,
                            };
                        }
                    }
                }
            }
            (Phase::Splitting, Err(why)) if !silent => {
                let name = self.pending.take().map(|p| p.name).unwrap_or_default();
                let why = format!("could not split {name}: {why}");
                goes_on = self.failed(&mut s, false, &why, &[], now, &mut out);
            }
            (Phase::Merging { name, .. }, Err(why)) if !silent => {
                let what = format!("could not merge {name}: {why}");
                goes_on = self.tidy_failed(&mut s, &what, &mut out);
            }
            _ => {}
        }
        if goes_on {
            self.session = Some(s);
        } else {
            out.push(self.think(format!("AutoVendor finished: {}", s.name)));
        }
        out
    }

    /// Move the run on; whether it goes on.
    fn advance(
        &mut self,
        s: &mut Session,
        now: Duration,
        seen: Option<&Seen>,
        out: &mut Vec<Out>,
    ) -> bool {
        if now.saturating_sub(s.bail_at) > BAIL {
            out.push(Out::Say("AutoVendor: bail, Timeout expired".to_owned()));
            return false;
        }
        if !self.settings.enabled {
            return false;
        }
        let Some(seen) = seen else {
            return true;
        };
        let counter = seen.counter.as_ref().filter(|c| c.vendor == s.vendor);
        match &mut s.phase {
            Phase::Look => {
                let Some(counter) = counter else {
                    return now.saturating_sub(s.bail_at) <= Duration::from_millis(500);
                };
                if !seen.judged {
                    return true;
                }
                if self.settings.selling && planner::sells_for_nothing(counter, seen) {
                    let name = &counter.name;
                    out.push(Out::Say(format!(
                        "AutoVendor: {name} pays nothing for items (buy rate 0), so nothing is sold \
                         to it with default.utl. To hand it items anyway, as to a storage vault, \
                         give it its own profile, {name}.utl."
                    )));
                }
                if self.settings.test_mode {
                    self.report(counter, seen, out);
                    return false;
                }
                let queue: Vec<(u32, u8)> =
                    planner::to_identify(counter, seen, &self.settings, &self.offs)
                        .into_iter()
                        .map(|id| (id, 0))
                        .collect();
                if queue.is_empty() {
                    s.phase = Phase::Ready;
                } else {
                    out.push(Out::Say(format!(
                        "AutoVendor: identifying {} item(s)...",
                        queue.len()
                    )));
                    s.phase = Phase::Identify { queue, asked: None };
                }
            }
            Phase::Identify { queue, asked } => {
                if self.settings.test_mode {
                    if let Some(counter) = counter {
                        self.report(counter, seen, out);
                    }
                    return false;
                }
                let before = queue.len();
                queue.retain(|(id, _)| seen.inventory.items.get(id).is_some_and(|t| !t.appraised));
                if queue.len() < before {
                    s.bail_at = now;
                }
                if asked.is_some_and(|(id, at)| {
                    now.saturating_sub(at) >= APPRAISAL_WAIT || queue.iter().all(|q| q.0 != id)
                }) {
                    *asked = None;
                }
                if asked.is_some() {
                    return true;
                }
                // What never answers is given up: it stays unsold.
                queue.retain(|(_, tries)| *tries < APPRAISAL_TRIES);
                match queue.first_mut() {
                    Some((id, tries)) => {
                        *tries += 1;
                        *asked = Some((*id, now));
                        out.push(Out::Act(Command::Appraise(*id)));
                    }
                    None => s.phase = Phase::Ready,
                }
            }
            Phase::Ready => {
                let Some(counter) = counter else {
                    return now.saturating_sub(s.bail_at) <= Duration::from_millis(500);
                };
                if self.settings.test_mode {
                    self.report(counter, seen, out);
                    return false;
                }
                if now < s.next_at || !seen.ready || !seen.judged {
                    return true;
                }
                if seen.listed.0 || seen.listed.1 {
                    if !std::mem::replace(&mut s.told_waiting, true) {
                        out.push(Out::Say(
                            "AutoVendor: waiting, since the vendor window's buy or sell list has items on it."
                                .to_owned(),
                        ));
                    }
                    return true;
                }
                return self.trade(s, counter, seen, now, out);
            }
            Phase::Trading { buy, sent, expect } => {
                if now.saturating_sub(*sent) > TRADE_WAIT {
                    s.phase = Phase::Confirming {
                        buy: *buy,
                        until: now + CONFIRM,
                        expect: std::mem::take(expect),
                    };
                }
            }
            Phase::Confirming { buy, until, expect } => {
                let inv = &seen.inventory;
                let unsold: Vec<u32> = expect
                    .sold
                    .iter()
                    .copied()
                    .filter(|id| inv.items.contains_key(id))
                    .collect();
                let short: Vec<String> = expect
                    .bought
                    .iter()
                    .filter(|(name, target)| held_of(inv, name) < *target)
                    .map(|(name, _)| name.clone())
                    .collect();
                if unsold.is_empty() && short.is_empty() {
                    s.bail_at = now;
                    s.phase = Phase::Ready;
                } else if now > *until {
                    s.skip.extend(unsold);
                    for name in short {
                        out.push(Out::Say(format!(
                            "AutoVendor: {name} didn't arrive, so I won't buy it again this visit."
                        )));
                        s.unbought.insert(name);
                    }
                    out.push(Out::Clear { sell: !*buy });
                    s.phase = Phase::Ready;
                }
            }
            // Where the split went is looked for in every tick, run or none.
            Phase::Splitting => {
                if self.pending.is_none() {
                    s.phase = Phase::Ready;
                }
            }
            Phase::Merging {
                source,
                target,
                source_count,
                target_count,
                name,
                until,
            } => {
                // Done when the source is used up or either count moved. Past the most a stack
                // holds, the target fills and the source is left smaller.
                let inv = &seen.inventory;
                let moved = inv
                    .items
                    .get(source)
                    .is_none_or(|t| t.stack.max(1) != *source_count)
                    || inv
                        .items
                        .get(target)
                        .is_some_and(|t| t.stack.max(1) != *target_count);
                if moved {
                    s.tidy_fails = 0;
                    s.phase = Phase::Ready;
                } else if now > *until {
                    let what = format!("merging {name} stacks moved nothing");
                    return self.tidy_failed(s, &what, out);
                }
            }
        }
        true
    }

    /// Make the next trade; whether the run goes on.
    fn trade(
        &mut self,
        s: &mut Session,
        counter: &Counter,
        seen: &Seen,
        now: Duration,
        out: &mut Vec<Out>,
    ) -> bool {
        // A split that has not come yet is waited for, or a second would land on its stack.
        if self.pending.is_some() {
            s.phase = Phase::Splitting;
            return true;
        }
        let mut wishes = if self.settings.buying {
            planner::wishes(counter, seen)
        } else {
            Vec::new()
        };
        wishes.retain(|w| !s.unbought.contains(&counter.listings[w.listing].name));
        let sales = planner::for_sale(counter, seen, &self.settings, &s.skip, &self.offs);
        let spare = planner::spare_notes(seen, &self.settings, &s.skip, &self.offs);
        let plan = planner::next_trade_with(counter, seen, &wishes, &sales, &spare);
        // A split or merge waits while a stack of the same item is still being appraised, and so
        // does the end of a run with a ware still wanted. The stack may be the very one needed.
        let tidy = match &plan {
            Trade::Split { item, .. } => Some(item.clone()),
            Trade::Merge { source, .. } => Some(source.clone()),
            _ => None,
        };
        if tidy.is_some() || (matches!(plan, Trade::Done(_)) && !wishes.is_empty()) {
            let waits = planner::awaiting_id(seen, &self.settings, &s.skip, &self.offs);
            for w in waits {
                if tidy.as_ref().is_some_and(|t| !planner::same_item(&w, t)) {
                    continue;
                }
                if self.await_id(w.id, now, seen, out) {
                    s.next_at = now + ID_WAIT;
                    s.bail_at = now;
                    return true;
                }
            }
        }
        if let Some(t) = &tidy {
            s.tidy_steps += 1;
            if s.tidy_steps > MAX_TIDY_STEPS {
                out.push(self.think(format!(
                    "AutoVendor Fatal - {MAX_TIDY_STEPS} splits and merges of {} without a sale",
                    t.name
                )));
                return false;
            }
        } else {
            s.tidy_steps = 0;
        }
        match plan {
            Trade::Done(why) => {
                out.extend(why.map(|why| Out::Say(format!("AutoVendor: {why}"))));
                return false;
            }
            Trade::Fatal(why) => {
                out.push(self.think(why));
                return false;
            }
            Trade::Buy { lines, total } => {
                let mut expect = Expect::default();
                let mut ask = Vec::new();
                let mut said = Vec::new();
                for (i, count) in lines {
                    let l = &counter.listings[i];
                    ask.extend(rows(l, count));
                    said.push(format!("{}x {}", grouped(count), l.name));
                    match expect.bought.iter_mut().find(|(n, _)| *n == l.name) {
                        Some((_, target)) => *target += count,
                        None => expect
                            .bought
                            .push((l.name.clone(), held_of(&seen.inventory, &l.name) + count)),
                    }
                }
                out.push(Out::Say(format!(
                    "AutoVendor: buying {} (~{} {})",
                    said.join(", "),
                    grouped(total),
                    counter.currency.as_deref().unwrap_or("pyreals")
                )));
                out.push(Out::Act(Command::Buy(ask)));
                s.bail_at = now;
                s.phase = Phase::Trading {
                    buy: true,
                    sent: now,
                    expect,
                };
            }
            Trade::Sell { items, total } => {
                let ids: Vec<u32> = items.iter().map(|i| i.id).collect();
                out.push(Out::Say(format!(
                    "AutoVendor: selling {} item(s) (~{} pyreals)",
                    ids.len(),
                    grouped(total)
                )));
                out.push(Out::Act(Command::Sell(ids.clone())));
                s.bail_at = now;
                s.phase = Phase::Trading {
                    buy: false,
                    sent: now,
                    expect: Expect {
                        sold: ids,
                        bought: Vec::new(),
                    },
                };
            }
            Trade::Split { item, count, why } => {
                out.push(Out::Say(format!(
                    "AutoVendor: splitting {} off {} ({why})",
                    grouped(u64::from(count)),
                    item.name
                )));
                out.push(Out::Act(Command::Split {
                    item: item.id,
                    count,
                }));
                let inv = &seen.inventory;
                self.pending = Some(PendingSplit {
                    source: item.id,
                    source_before: item.stack,
                    amount: count,
                    siblings: planner::held(inv)
                        .filter(|t| planner::same_thing(t, &item.name, item.class))
                        .map(|t| (t.id, t.stack.max(1)))
                        .collect(),
                    name: item.name,
                    class: item.class,
                    rule: item.rule,
                    before: inv.items.keys().copied().collect(),
                    until: now + SPLIT_WAIT,
                });
                s.bail_at = now;
                s.phase = Phase::Splitting;
            }
            Trade::Merge {
                source,
                target,
                why,
            } => {
                out.push(Out::Say(format!(
                    "AutoVendor: merging {} stacks ({why})",
                    source.name
                )));
                let room = target.max_stack.saturating_sub(target.stack);
                out.push(Out::Act(Command::JoinSome {
                    item: source.id,
                    target: target.id,
                    count: source.stack.min(room).max(1),
                }));
                s.bail_at = now;
                s.phase = Phase::Merging {
                    source: source.id,
                    target: target.id,
                    source_count: source.stack,
                    target_count: target.stack,
                    name: source.name,
                    until: now + SPLIT_WAIT,
                };
            }
        }
        true
    }

    /// Test Mode's report: what would be bought and sold. Nothing is sent.
    fn report(&self, counter: &Counter, seen: &Seen, out: &mut Vec<Out>) {
        let mut say = |line: String| out.push(Out::Say(line));
        say("AutoVendor test mode".to_owned());
        say("Buy Items:".to_owned());
        let wishes = if self.settings.buying {
            planner::wishes(counter, seen)
        } else {
            Vec::new()
        };
        for w in &wishes {
            let l = &counter.listings[w.listing];
            let amount = if w.amount == u64::MAX {
                "max".to_owned()
            } else {
                grouped(w.amount)
            };
            say(format!(
                "  {} -> {} * {amount} - {}",
                planner::category(l.item_type),
                l.name,
                w.rule
            ));
        }
        if wishes.is_empty() {
            say("  (Nothing)".to_owned());
        }
        say("Sell Items:".to_owned());
        let none = BTreeSet::new();
        let by_payout = planner::for_sale(counter, seen, &self.settings, &none, &self.offs);
        let mut sales = by_payout.clone();
        sales.sort_by_key(|s| s.order);
        let stacked = |name: &str, stack: u32| {
            if stack > 1 {
                format!("{name} x{stack}")
            } else {
                name.to_owned()
            }
        };
        for s in &sales {
            say(format!(
                "  {}: {} - {}",
                s.place,
                stacked(&s.name, s.stack),
                s.rule
            ));
        }
        if sales.is_empty() {
            say("  (Nothing)".to_owned());
        }
        let mut unknown: Vec<ForSale> =
            planner::to_identify(counter, seen, &self.settings, &self.offs)
                .into_iter()
                .filter_map(|id| seen.inventory.items.get(&id))
                .map(|t| ForSale::of(seen, t))
                .collect();
        unknown.sort_by_key(|s| s.order);
        if !unknown.is_empty() {
            say("Not identified yet (Test Mode asks the server nothing), which a Sell rule might take:".to_owned());
            for s in unknown.iter().take(REPORT_HELD) {
                say(format!("  {}: {}", s.place, stacked(&s.name, s.stack)));
            }
            if unknown.len() > REPORT_HELD {
                say(format!("  ...and {} more", unknown.len() - REPORT_HELD));
            }
        }
        let spare = planner::spare_notes(seen, &self.settings, &none, &self.offs);
        if !spare.is_empty() {
            say("Loose notes (one is sold when a note has to pay for a buy):".to_owned());
            for s in spare.iter().take(REPORT_HELD) {
                say(format!("  {}: {} - {}", s.place, s.name, s.rule));
            }
            if spare.len() > REPORT_HELD {
                say(format!("  ...and {} more", spare.len() - REPORT_HELD));
            }
        }
        let step = match planner::next_trade_with(counter, seen, &wishes, &by_payout, &spare) {
            Trade::Buy { lines, .. } => {
                let each: Vec<String> = lines
                    .iter()
                    .map(|(i, n)| format!("{}x {}", grouped(*n), counter.listings[*i].name))
                    .collect();
                format!("buy {}", each.join(", "))
            }
            Trade::Sell { items, .. } => {
                let names: Vec<&str> = items.iter().map(|s| s.name.as_str()).collect();
                format!("sell {}", names.join(", "))
            }
            Trade::Split { item, count, .. } => format!("split {count} off {}", item.name),
            Trade::Merge { source, .. } => format!("merge {} stacks", source.name),
            Trade::Fatal(why) => why,
            Trade::Done(None) => "done".to_owned(),
            Trade::Done(Some(why)) => format!("done - {why}"),
        };
        say(format!("Next step: {step}"));
        let held = planner::held_back(seen, &self.settings);
        if !held.is_empty() {
            say("Held back (never sold):".to_owned());
            for (name, why) in held.iter().take(REPORT_HELD) {
                say(format!("  {name} - {why}"));
            }
            if held.len() > REPORT_HELD {
                say(format!("  ...and {} more", held.len() - REPORT_HELD));
            }
        }
        say(
            "TestMode is on: nothing was bought or sold (/ub opt set AutoVendor.TestMode false)."
                .to_owned(),
        );
    }

    /// `/ub vendor addbuy[p] [count] item`.
    pub fn add_buy(
        &mut self,
        count: u32,
        query: &str,
        partial: bool,
        seen: Option<&Counter>,
    ) -> Vec<Out> {
        let Some(counter) = seen else {
            return said("AutoVendor: addbuy: No vendor open".to_owned());
        };
        match counter
            .listings
            .iter()
            .find(|l| named(&l.name, query, partial))
        {
            Some(l) => {
                self.buy_list.push((l.id, u64::from(count)));
                said(format!("Added item to buy list: {} * {count}", l.name))
            }
            None => said(format!(
                "AutoVendor: addbuy: Unable to find item {}named '{query}' in vendor sell list",
                if partial { "partially " } else { "" }
            )),
        }
    }

    /// `/ub vendor addsell[p] [count] item`: the items matching are appraised first.
    pub fn add_sell(
        &mut self,
        count: u32,
        query: &str,
        partial: bool,
        now: Duration,
        seen: &Seen,
    ) -> Vec<Out> {
        if seen.counter.is_none() {
            return said("AutoVendor: addsell: No vendor open".to_owned());
        }
        if self.adding.is_some() {
            return said("AutoVendor: addsell: still working on the last addsell".to_owned());
        }
        let mut out = Vec::new();
        if !self.settings.test_mode {
            out.extend(
                seen.inventory
                    .carried()
                    .filter(|t| named(&t.name, query, partial))
                    .filter(|t| {
                        planner::never_sold(seen, t, self.settings.main_pack_only)
                            == Some("not identified")
                    })
                    .take(ADD_APPRAISALS)
                    .map(|t| Out::Do(Command::Appraise(t.id))),
            );
        }
        self.adding = Some(Adding {
            query: query.to_owned(),
            partial,
            count: count.max(1),
            until: now + ADD_WAIT,
            split: None,
        });
        out
    }

    /// Move `addsell` on.
    fn add(&mut self, now: Duration, seen: &Seen, out: &mut Vec<Out>) {
        let Some(mut job) = self.adding.take() else {
            return;
        };
        if seen.counter.is_none() {
            return;
        }
        let main_only = self.settings.main_pack_only;
        let takes = |t: &Thing| seen.carried.get(&t.id).is_some_and(|c| c.takes);
        if let Some(split) = job.split.as_mut() {
            let added = job.count - split.missing;
            let short = |why: &str| {
                Out::Say(format!(
                    "Added item to sell list: {} * {added}, but was missing {} items{why}",
                    split.name, split.missing
                ))
            };
            let Some(t) = new_stack(&seen.inventory, &split.before, &split.name, split.missing)
            else {
                if now > job.until {
                    out.push(short(""));
                } else {
                    self.adding = Some(job);
                }
                return;
            };
            match planner::never_sold(seen, t, main_only) {
                None if takes(t) => {
                    self.sell_list.push(t.id);
                    out.push(Out::Say(format!(
                        "Added item to sell list: {} * {}",
                        split.name, job.count
                    )));
                }
                Some("not identified") if now <= job.until => {
                    if !std::mem::replace(&mut split.asked, true) {
                        out.push(Out::Do(Command::Appraise(t.id)));
                    }
                    self.adding = Some(job);
                }
                why => out.push(short(&format!(
                    " ({})",
                    why.unwrap_or("this vendor won't buy it")
                ))),
            }
            return;
        }
        let matches: Vec<&Thing> = seen
            .inventory
            .carried()
            .filter(|t| named(&t.name, &job.query, job.partial))
            .collect();
        let waiting = matches
            .iter()
            .any(|t| planner::never_sold(seen, t, main_only) == Some("not identified"));
        if now <= job.until && (!seen.judged || (waiting && !self.settings.test_mode)) {
            self.adding = Some(job);
            return;
        }
        let mut good: Vec<&&Thing> = matches
            .iter()
            .filter(|t| planner::never_sold(seen, t, main_only).is_none() && takes(t))
            .filter(|t| !self.sell_list.contains(&t.id))
            .collect();
        good.sort_by_key(|t| seen.carried.get(&t.id).map_or(u32::MAX, |c| c.order));
        let Some(first) = good.first().map(|t| t.name.clone()) else {
            // Say why each match is kept, or that there is none.
            let mut kept = false;
            for t in matches.iter().take(REPORT_HELD) {
                let why = match planner::never_sold(seen, t, main_only) {
                    Some("not identified") if self.settings.test_mode => {
                        "not identified (TestMode is on: nothing is identified)"
                    }
                    Some(why) => why,
                    None if !takes(t) => "this vendor won't buy it",
                    None => continue,
                };
                kept = true;
                out.push(Out::Say(format!(
                    "AutoVendor: addsell: not selling {}: {why}",
                    t.name
                )));
            }
            if !kept {
                out.push(Out::Say(format!(
                    "AutoVendor: addsell: Unable to find item {}named '{}' in inventory",
                    if job.partial { "partially " } else { "" },
                    job.query
                )));
            }
            return;
        };
        let stacks: Vec<(u32, u32)> = good.iter().map(|t| (t.id, t.stack)).collect();
        let (whole, missing, from) = planner::add_sell_plan(&stacks, job.count);
        self.sell_list.extend(whole);
        if missing == 0 {
            out.push(Out::Say(format!(
                "Added item to sell list: {first} * {}",
                job.count
            )));
            return;
        }
        let short = |why: &str| {
            Out::Say(format!(
                "Added item to sell list: {first} * {}, but was missing {missing} items{why}",
                job.count - missing
            ))
        };
        let Some(from) = from.and_then(|id| seen.inventory.items.get(&id)) else {
            out.push(short(""));
            return;
        };
        if self.settings.test_mode {
            out.push(short(" (TestMode is on: no stack was split)"));
            return;
        }
        out.push(Out::Do(Command::Split {
            item: from.id,
            count: missing,
        }));
        job.until = now + SPLIT_WAIT;
        job.split = Some(AddSplit {
            name: from.name.clone(),
            missing,
            before: seen.inventory.items.keys().copied().collect(),
            asked: false,
        });
        self.adding = Some(job);
    }

    pub fn clear_buy(&mut self) {
        self.buy_list.clear();
    }

    pub fn clear_sell(&mut self) {
        self.sell_list.clear();
    }

    /// `/ub vendor buyall`.
    pub fn buy_all(&mut self, seen: &Seen) -> Vec<Out> {
        if self.buy_list.is_empty() {
            return said("AutoVendor: buy list is empty".to_owned());
        }
        if self.settings.test_mode {
            return said(
                "AutoVendor: TestMode is on: nothing was bought (/ub opt set AutoVendor.TestMode false)."
                    .to_owned(),
            );
        }
        let refused = |why: &str| said(format!("AutoVendor: buy refused: {why}"));
        let Some(counter) = &seen.counter else {
            return refused("no vendor is open");
        };
        if self.session.is_some() {
            return refused("AutoVendor is trading");
        }
        if seen.listed.0 {
            return refused("the vendor window's buy list has items on it; clear it first");
        }
        let ask: Vec<(u32, u32)> = self
            .buy_list
            .drain(..)
            .filter_map(|(id, n)| {
                let l = counter.listings.iter().find(|l| l.id == id)?;
                Some(rows(l, l.amount.map_or(n, |a| n.min(u64::from(a)))))
            })
            .flatten()
            .collect();
        if ask.is_empty() {
            return refused("the vendor no longer lists what is on the buy list");
        }
        vec![Out::Do(Command::Buy(ask))]
    }

    /// `/ub vendor sellall`: each item on the list is looked at again before it goes.
    pub fn sell_all(&mut self, seen: &Seen) -> Vec<Out> {
        if self.sell_list.is_empty() {
            return said("AutoVendor: sell list is empty".to_owned());
        }
        if self.settings.test_mode {
            return said(
                "AutoVendor: TestMode is on: nothing was sold (/ub opt set AutoVendor.TestMode false)."
                    .to_owned(),
            );
        }
        let refused = |why: &str| said(format!("AutoVendor: sell refused: {why}"));
        if seen.counter.is_none() {
            return refused("no vendor is open");
        }
        if self.session.is_some() {
            return refused("AutoVendor is trading");
        }
        if seen.listed.1 {
            return refused("the vendor window's sell list has items on it; clear it first");
        }
        let mut out = Vec::new();
        let mut ids = Vec::new();
        for id in std::mem::take(&mut self.sell_list) {
            let Some(t) = seen.inventory.items.get(&id) else {
                continue;
            };
            match planner::never_sold(seen, t, self.settings.main_pack_only) {
                None if seen.carried.get(&id).is_some_and(|c| c.takes) => ids.push(id),
                why => out.push(Out::Say(format!(
                    "AutoVendor: not selling {}: {}",
                    t.name,
                    why.unwrap_or("this vendor won't buy it")
                ))),
            }
        }
        if ids.is_empty() {
            out.extend(refused("nothing on the sell list may be sold"));
        } else {
            out.push(Out::Do(Command::Sell(ids)));
        }
        out
    }
}

fn said(line: String) -> Vec<Out> {
    vec![Out::Say(line)]
}

/// The first item id a refusal names, as `0x` and eight hex digits.
fn named_id(why: &str) -> Option<u32> {
    why.match_indices("0x").find_map(|(at, _)| {
        let hex = why.get(at + 2..at + 10)?;
        if hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            None
        }
    })
}
