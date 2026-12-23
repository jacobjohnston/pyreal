//! One AutoTrade run over an open trade (identify, choose, split, add and, when set, accept), and
//! the answer to a partner's accept. It asks for one thing at a time and is told how it went; it
//! reads the trade window and the pack, and nothing else. Ported from UtilityBelt's AutoTrade (MIT
//! licensed) as RynthAi has it.

use std::collections::{BTreeMap, BTreeSet};

use super::seen::{Sides, TradeSeen};

use super::rules::{Counts, Facts, Move, Say};

/// With nothing getting on for this long, in seconds, the run stops.
pub const BAIL: f64 = 10.0;
/// How long a split stack is waited for, in seconds.
pub const SPLIT_WAIT: f64 = 10.0;
/// How often the pack is looked over for a split stack, in seconds.
const SPLIT_LOOK: f64 = 0.25;
/// How long an accept waits, so a change still on its way is seen first, in seconds.
pub const ACCEPT_AFTER: f64 = 1.0;
/// How often one item is asked to be identified before it is given up on.
pub const ID_TRIES: u8 = 3;
/// The most held-back items test mode names.
const HELD_SHOWN: usize = 10;
/// The failure of an action the client's own queue dropped before it went: it is asked again.
pub const STOPPED: &str = "stopped";

/// The settings a run goes by, as they are at each step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    pub test_mode: bool,
    pub only_main_pack: bool,
    pub auto_accept: bool,
    /// This partner may be accepted without the player's say.
    pub trusted: bool,
}

/// One item the character carries or wears, as the profile and the safety checks see it.
#[derive(Debug, Clone)]
pub struct Item {
    pub id: u32,
    pub name: String,
    pub stack: u32,
    pub main_pack: bool,
    pub facts: Facts,
    pub say: Say,
}

impl Item {
    /// Only an identification stands between it and being known: a Keep rule may want it, and
    /// nothing already known holds it back.
    fn to_identify(&self) -> bool {
        let known = Facts {
            appraised: true,
            ..self.facts
        };
        !self.facts.appraised && self.say != Say::No && known.held_back().is_none()
    }

    fn counted(&self) -> String {
        if self.stack > 1 {
            format!("{} x{}", self.name, self.stack)
        } else {
            self.name.clone()
        }
    }
}

/// What the run asks of the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    Appraise(u32),
    Split {
        item: u32,
        count: u32,
    },
    Add(u32),
    /// Accept the trade, now: it was checked this step.
    Accept,
    /// A line for the player.
    Line(String),
    /// The run is over.
    Done,
}

/// The one thing out now.
#[derive(Debug, Clone)]
enum Wait {
    Appraise(u32),
    Split(u32, u32),
    Add { item: u32, name: String, stack: u32 },
}

#[derive(Debug, Clone)]
struct Splitting {
    name: String,
    amount: u32,
    rule: String,
    before: BTreeSet<u32>,
    deadline: f64,
    look_at: f64,
}

#[derive(Debug, Clone)]
enum Phase {
    Identify,
    Add,
    Split(Splitting),
    Accept { from: f64, deadline: f64 },
    Done,
}

/// One run, for one trade.
#[derive(Debug)]
pub struct Session {
    partner: u32,
    pub partner_name: String,
    phase: Phase,
    /// The items it was started over: what comes into the pack later is left alone.
    items: Option<BTreeSet<u32>>,
    /// Decided: added, held on to or split.
    handled: BTreeSet<u32>,
    /// What it has put in the window, with each stack as it went.
    added: BTreeMap<u32, u32>,
    counts: Counts,
    tries: BTreeMap<u32, u8>,
    waiting: Option<Wait>,
    resend: bool,
    /// Both sides as the run found them.
    found: Sides,
    completed: u32,
    /// What did not go in: with any, it does not accept.
    missing: Vec<String>,
    progressed: f64,
    out: Vec<Out>,
}

impl Session {
    /// A run over the trade `trade` shows; `None` with no partner.
    #[must_use]
    pub fn new(trade: &TradeSeen, now: f64) -> Option<Self> {
        let partner = trade.partner.filter(|_| trade.open)?;
        Some(Self {
            partner,
            partner_name: trade.partner_name.clone(),
            phase: Phase::Identify,
            items: None,
            handled: BTreeSet::new(),
            added: BTreeMap::new(),
            counts: Counts::default(),
            tries: BTreeMap::new(),
            waiting: None,
            resend: false,
            found: trade.sides(),
            completed: trade.completed,
            missing: Vec::new(),
            progressed: now,
            out: Vec::new(),
        })
    }

    /// What it is doing, for `status`.
    #[must_use]
    pub fn doing(&self) -> String {
        let who = &self.partner_name;
        match &self.phase {
            Phase::Identify => format!("identifying items for {who}"),
            Phase::Add => format!("adding items for {who}: {} added", self.added.len()),
            Phase::Split(s) => format!("splitting {} for {who}", s.name),
            Phase::Accept { .. } => format!("about to accept the trade with {who}"),
            Phase::Done => "done".to_owned(),
        }
    }

    fn say(&mut self, line: impl Into<String>) {
        self.out
            .push(Out::Line(format!("AutoTrade: {}", line.into())));
    }

    fn finish(&mut self) {
        if !matches!(self.phase, Phase::Done) {
            self.phase = Phase::Done;
            self.waiting = None;
            self.out.push(Out::Done);
        }
    }

    /// How the action out went.
    pub fn answered(&mut self, now: f64, result: &Result<(), String>) {
        let Some(wait) = self.waiting.clone() else {
            return;
        };
        if matches!(result, Err(why) if why == STOPPED) {
            // It never went: it is asked again, for as long as the run has patience.
            self.resend = true;
            return;
        }
        self.progressed = now;
        self.waiting = None;
        match (wait, result) {
            (Wait::Add { item, stack, .. }, Ok(())) => {
                self.added.insert(item, stack);
            }
            (Wait::Add { name, .. }, Err(why)) => {
                self.say(format!("the server refused {name} ({why})."));
                self.missing.push(name);
            }
            (Wait::Split(..), Err(why)) => {
                if let Phase::Split(s) = std::mem::replace(&mut self.phase, Phase::Add) {
                    self.say(format!("could not split {} ({why}).", s.name));
                    self.missing.push(s.name);
                }
            }
            (Wait::Split(..), Ok(())) | (Wait::Appraise(_), _) => {}
        }
    }

    /// One look: the trade now, whether the client is busy with the pack, and the pack itself
    /// (read only when something is to be chosen).
    pub fn step(
        &mut self,
        now: f64,
        trade: &TradeSeen,
        busy: bool,
        opts: Options,
        look: &mut dyn FnMut() -> Vec<Item>,
    ) -> Vec<Out> {
        self.advance(now, trade, busy, opts, look);
        std::mem::take(&mut self.out)
    }

    fn advance(
        &mut self,
        now: f64,
        trade: &TradeSeen,
        busy: bool,
        opts: Options,
        look: &mut dyn FnMut() -> Vec<Item>,
    ) {
        if matches!(self.phase, Phase::Done) {
            return;
        }
        if !trade.open || trade.partner != Some(self.partner) || trade.completed != self.completed {
            self.finish();
            return;
        }
        // The item just asked for is in the window.
        if let Some(Wait::Add { item, stack, .. }) = &self.waiting {
            if trade.mine.iter().any(|o| o.id == *item) {
                self.added.insert(*item, *stack);
                self.waiting = None;
                self.progressed = now;
            }
        }
        if self
            .added
            .keys()
            .any(|id| !trade.mine.iter().any(|o| o.id == *id))
        {
            self.say("the trade window was cleared, so I stopped.");
            self.finish();
            return;
        }
        let working = !matches!(self.phase, Phase::Accept { .. });
        if working && now - self.progressed > BAIL {
            self.say("timed out, so I stopped.");
            self.finish();
            return;
        }
        // Test mode turned on part way: nothing more goes to the server.
        if opts.test_mode && !matches!(self.phase, Phase::Identify) {
            self.finish();
            return;
        }
        if self.resend && !opts.test_mode {
            self.resend = false;
            match &self.waiting {
                Some(Wait::Appraise(id)) => self.out.push(Out::Appraise(*id)),
                Some(Wait::Split(item, count)) => self.out.push(Out::Split {
                    item: *item,
                    count: *count,
                }),
                Some(Wait::Add { item, .. }) => self.out.push(Out::Add(*item)),
                None => {}
            }
            return;
        }
        match self.phase.clone() {
            Phase::Identify if self.waiting.is_none() => self.identify(now, trade, opts, look),
            Phase::Add if self.waiting.is_none() && !busy => self.add(now, trade, opts, look),
            Phase::Split(s) => self.split(now, s, look),
            Phase::Accept { from, deadline } => self.accept(now, trade, opts, from, deadline),
            Phase::Identify | Phase::Add | Phase::Done => {}
        }
    }

    fn identify(
        &mut self,
        now: f64,
        trade: &TradeSeen,
        opts: Options,
        look: &mut dyn FnMut() -> Vec<Item>,
    ) {
        let carried = look();
        if self.items.is_none() {
            self.items = Some(
                carried
                    .iter()
                    .filter(|i| !opts.only_main_pack || i.main_pack)
                    .map(|i| i.id)
                    .collect(),
            );
            let n = self
                .session_items(&carried)
                .filter(|i| i.to_identify())
                .count();
            if n > 0 && !opts.test_mode {
                self.say(format!("identifying {n} item(s)..."));
            }
        }
        if opts.test_mode {
            self.test(&carried);
            self.finish();
            return;
        }
        let next = self
            .session_items(&carried)
            .filter(|i| i.to_identify())
            .map(|i| i.id)
            .find(|id| self.tries.get(id).copied().unwrap_or(0) < ID_TRIES);
        if let Some(id) = next {
            *self.tries.entry(id).or_default() += 1;
            self.waiting = Some(Wait::Appraise(id));
            self.progressed = now;
            self.out.push(Out::Appraise(id));
            return;
        }
        // What is on the table already counts towards what a rule gives.
        for i in carried
            .iter()
            .filter(|i| trade.mine.iter().any(|o| o.id == i.id))
        {
            self.handled.insert(i.id);
            if let Say::Give { key, up_to, .. } = &i.say {
                self.counts.offered(key, *up_to, i.stack);
            }
        }
        self.phase = Phase::Add;
        self.progressed = now;
    }

    /// Those of `carried` the run was started over.
    fn session_items<'a>(&'a self, carried: &'a [Item]) -> impl Iterator<Item = &'a Item> {
        carried
            .iter()
            .filter(|i| self.items.as_ref().is_some_and(|s| s.contains(&i.id)))
    }

    /// Test mode: what would go in, and what is held back and why.
    fn test(&mut self, carried: &[Item]) {
        let mut give = Vec::new();
        let mut held = Vec::new();
        let mut unread = Vec::new();
        let mut wanted: Vec<&Item> = self.session_items(carried).collect();
        wanted.sort_by_key(|i| (i.stack, i.id));
        for i in wanted {
            match (&i.say, i.facts.held_back()) {
                (Say::No, _) => {}
                _ if i.to_identify() => unread.push(i.counted()),
                (_, Some(why)) => held.push(format!("  {} - {why}", i.name)),
                (Say::Unsure(rule), None) => held.push(format!(
                    "  {} - rule '{rule}' can't be read for sure",
                    i.name
                )),
                (Say::Give { rule, up_to, .. }, None) => {
                    let keep = up_to.map_or_else(String::new, |n| format!(" (Keep # {n})"));
                    give.push(format!("  {} - {rule}{keep}", i.counted()));
                }
            }
        }
        self.out.push(Out::Line("Trade Items:".to_owned()));
        if give.is_empty() {
            give.push("  (Nothing)".to_owned());
        }
        self.out.extend(give.into_iter().map(Out::Line));
        if !held.is_empty() {
            self.out
                .push(Out::Line("Held back (never added):".to_owned()));
            let more = held.len().saturating_sub(HELD_SHOWN);
            self.out
                .extend(held.into_iter().take(HELD_SHOWN).map(Out::Line));
            if more > 0 {
                self.out.push(Out::Line(format!("  ...and {more} more")));
            }
        }
        if !unread.is_empty() {
            self.out.push(Out::Line(format!(
                "Test mode asks the server nothing, so it can't judge {}.",
                unread.join(", ")
            )));
        }
        self.out.push(Out::Line(
            "TestMode is on: nothing was added (/ub opt set AutoTrade.TestMode false).".to_owned(),
        ));
    }

    fn add(
        &mut self,
        now: f64,
        trade: &TradeSeen,
        opts: Options,
        look: &mut dyn FnMut() -> Vec<Item>,
    ) {
        let carried = look();
        let mut wanted: Vec<&Item> = self
            .session_items(&carried)
            .filter(|i| !self.handled.contains(&i.id))
            .filter(|i| !trade.mine.iter().any(|o| o.id == i.id))
            .filter(|i| !opts.only_main_pack || i.main_pack)
            .filter(|i| i.facts.held_back().is_none())
            .collect();
        wanted.sort_by_key(|i| (i.stack, i.id));
        let wanted: Vec<Item> = wanted.into_iter().cloned().collect();
        for i in wanted {
            let Say::Give { rule, key, up_to } = &i.say else {
                continue;
            };
            self.handled.insert(i.id);
            match self.counts.decide(key, *up_to, i.stack) {
                Move::Stay => {}
                Move::Add => {
                    self.ask_add(now, i.id, i.counted(), i.stack, rule);
                    return;
                }
                Move::Split(count) => {
                    self.waiting = Some(Wait::Split(i.id, count));
                    self.out.push(Out::Split { item: i.id, count });
                    self.phase = Phase::Split(Splitting {
                        name: i.name.clone(),
                        amount: count,
                        rule: rule.clone(),
                        before: carried.iter().map(|c| c.id).collect(),
                        deadline: now + SPLIT_WAIT,
                        look_at: now + SPLIT_LOOK,
                    });
                    self.progressed = now;
                    return;
                }
            }
        }
        // Nothing is left to decide.
        if opts.auto_accept && !opts.trusted && !self.added.is_empty() {
            let who = self.partner_name.clone();
            self.say(format!(
                "you need to accept this one. {who} has no profile of their own and is not on your \
                 auto-accept list."
            ));
        }
        if opts.auto_accept && opts.trusted {
            self.phase = Phase::Accept {
                from: now + ACCEPT_AFTER,
                deadline: now + BAIL,
            };
        } else {
            self.finish();
        }
    }

    fn ask_add(&mut self, now: f64, item: u32, name: String, stack: u32, rule: &str) {
        self.say(format!("adding {name} ({rule})"));
        self.waiting = Some(Wait::Add { item, name, stack });
        self.progressed = now;
        self.out.push(Out::Add(item));
    }

    fn split(&mut self, now: f64, mut s: Splitting, look: &mut dyn FnMut() -> Vec<Item>) {
        if now < s.look_at {
            return;
        }
        s.look_at = now + SPLIT_LOOK;
        let carried = look();
        // The part split off is the same item as the one checked, not yet identified itself.
        let found = carried.iter().find(|i| {
            !s.before.contains(&i.id)
                && i.main_pack
                && i.name == s.name
                && i.stack == s.amount
                && Facts {
                    appraised: true,
                    ..i.facts
                }
                .held_back()
                .is_none()
        });
        if let Some(i) = found {
            if let Some(items) = &mut self.items {
                items.insert(i.id);
            }
            self.handled.insert(i.id);
            self.phase = Phase::Add;
            self.ask_add(
                now,
                i.id,
                format!("{} x{}", s.name, s.amount),
                i.stack,
                &s.rule,
            );
        } else if now > s.deadline {
            self.say(format!(
                "the split of {} didn't show up; carrying on without it.",
                s.name
            ));
            self.missing.push(s.name);
            self.waiting = None;
            self.phase = Phase::Add;
            self.progressed = now;
        } else {
            self.phase = Phase::Split(s);
        }
    }

    /// Accept, once everything asked for is in the window and nothing else has changed.
    fn accept(&mut self, now: f64, trade: &TradeSeen, opts: Options, from: f64, deadline: f64) {
        if !opts.auto_accept || !opts.trusted || trade.accepted {
            self.finish();
            return;
        }
        let who = self.partner_name.clone();
        if !self.missing.is_empty() {
            let names = self.missing.iter().take(5).cloned().collect::<Vec<_>>();
            self.say(format!(
                "{} item(s) never went into the trade window ({}), so I didn't accept.",
                self.missing.len(),
                names.join(", ")
            ));
        } else if self.added.is_empty() {
            self.say("nothing was added, so I didn't accept.");
        } else if !self.my_side_is_mine(trade) {
            self.say("your side of the trade changed, so I didn't accept.");
        } else if !same_offer(&self.found.theirs, &trade.sides().theirs) {
            self.say(format!(
                "{who} changed their side of the trade, so I didn't accept."
            ));
        } else if now > deadline {
            self.say("the accept could not be made in time.");
        } else if now >= from {
            self.out.push(Out::Accept);
            self.say(format!(
                "accepted the trade with {who} ({} item(s) added).",
                self.added.len()
            ));
        } else {
            return;
        }
        self.finish();
    }

    /// Whether the character's side holds what the run found there and what it added, and no more.
    fn my_side_is_mine(&self, trade: &TradeSeen) -> bool {
        let found: BTreeMap<u32, u32> = self.found.mine.iter().map(|m| (m.0, m.2)).collect();
        let mut all = found.clone();
        all.extend(&self.added);
        trade.mine.len() == all.len()
            && trade
                .mine
                .iter()
                .all(|o| all.get(&o.id).is_some_and(|n| *n == 0 || *n == o.stack))
    }
}

/// Whether the other side holds the same items still; a class or stack not read at first is no
/// change when it is read.
fn same_offer(before: &[(u32, u32, u32)], now: &[(u32, u32, u32)]) -> bool {
    before.len() == now.len()
        && before
            .iter()
            .zip(now)
            .all(|(b, n)| b.0 == n.0 && (b.1 == 0 || b.1 == n.1) && (b.2 == 0 || b.2 == n.2))
}

/// What to do about a partner's accept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Accept the trade, now: they are on the list and nothing changed since they accepted.
    Accept(String),
    /// The trade changed after they accepted: left alone until they accept again.
    Changed(String),
}

/// Answers the accept of a partner on the auto-accept list.
#[derive(Debug, Default)]
pub struct Acceptor {
    /// When their accept was first seen, and the trade as it stood.
    seen: Option<(f64, u32, Sides)>,
    /// This accept of theirs has been dealt with.
    spent: bool,
}

impl Acceptor {
    /// One look at the trade; `listed` says whether a name is on the list.
    pub fn watch(
        &mut self,
        now: f64,
        trade: &TradeSeen,
        listed: &dyn Fn(&str) -> bool,
    ) -> Option<Reply> {
        let partner = trade
            .partner
            .filter(|_| trade.open && trade.partner_accepted);
        let Some(partner) = partner else {
            *self = Self::default();
            return None;
        };
        if self.spent || trade.accepted {
            self.spent = true;
            return None;
        }
        let name = trade.partner_name.clone();
        let Some((at, who, sides)) = &self.seen else {
            if name.is_empty() {
                return None;
            }
            if !listed(&name) {
                self.spent = true;
            } else if trade.mine.iter().chain(&trade.theirs).all(|o| o.class != 0) {
                // Every item on the table has been read, so a change to one is seen.
                self.seen = Some((now, partner, trade.sides()));
            }
            return None;
        };
        if *who != partner || *sides != trade.sides() {
            self.spent = true;
            return Some(Reply::Changed(name));
        }
        if now - at < ACCEPT_AFTER {
            return None;
        }
        self.spent = true;
        listed(&name).then_some(Reply::Accept(name))
    }
}
