//! Auto Cram and Auto Stack, RynthAi's `InventoryManager` (Loot/InventoryManager.cs). Loose items
//! of the main pack go into the side pack with the most room, and part stacks of one kind are put
//! together, the smallest onto the largest. It works beside the turn, as RynthAi's heartbeat does,
//! so the route goes on while it moves things. It waits while a corpse is claimed or open, through
//! a fight, and while the client is busy (RynthAi's TickCramStack); also while a shop, a trade or
//! any container is open. Stacks of different marks are never joined, and items on the sell list,
//! in a trade or waiting on a split are never touched.
//!
//! One move at a time. A move sent is not known to have landed, so it is looked for in a later
//! picture of the packs. Seen, it is done. Not seen in its time, it failed, and that item or pair
//! waits longer after each failure before it is tried again. After three of a kind in a row that
//! never landed the whole kind waits so too, and one whose stack size is only guessed from its
//! name is left alone.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::RynthLoot;
use super::RynthSettings;
use crate::action::{Action, ActionKind};
use crate::activity::View;
use crate::command::Command;
use crate::inventory::{Inventory, Mark, Thing};

/// How long a move has to show in the packs (RynthAi's MoveConfirmGraceMs).
const CONFIRM: Duration = Duration::from_secs(10);
/// The next look after a move.
const AFTER_MOVE: Duration = Duration::from_millis(500);
/// The next look when there was nothing to do.
const IDLE: Duration = Duration::from_secs(2);
/// The pause after a failed move: doubled each time, to the most.
const BACKOFF: Duration = Duration::from_secs(5);
const MOST_BACKOFF: Duration = Duration::from_secs(5 * 60);
/// From this many failures on, an item or pair waits the most each time.
const TRIES: u32 = 6;
/// How often failures and moves out are pruned, and how long one is kept untouched.
const PRUNE_EVERY: Duration = Duration::from_secs(60);
const KEPT: Duration = Duration::from_secs(10 * 60);
/// How long a pass asked for by hand lasts at most.
const MANUAL: Duration = Duration::from_secs(60);
/// A side pack takes a crammed item only with this many slots free.
const ROOM: u32 = 2;
/// Moves in a row that never landed before all of the kind wait, or a kind with a guessed stack
/// size is left alone; also the most waited for at once.
const GIVE_UP_AFTER: u32 = 3;
/// Melee weapons, armor (a shield), missile weapons and casters: what the weapons list holds.
const FOR_THE_HANDS: u32 = 0x1 | 0x2 | 0x100 | 0x8000;

/// The kind a stack is put together within: its class when known, else its name, and its mark,
/// so no mark is lost.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Class(u32, Option<Mark>),
    Name(String, Option<Mark>),
}

impl Group {
    fn of(t: &Thing) -> Self {
        if t.class > 0 {
            Self::Class(t.class, t.mark)
        } else {
            Self::Name(t.name.clone(), t.mark)
        }
    }
}

/// A merge sent, and the stacks as they were.
#[derive(Debug)]
struct Merge {
    sent: Duration,
    target: u32,
    source: u32,
    group: Group,
    name: String,
    guessed: bool,
}

/// Failures of one item or pair, and when it may go again.
#[derive(Debug, Clone, Copy)]
struct Failed {
    retry: Duration,
    tries: u32,
    touched: Duration,
}

#[derive(Debug, Default)]
pub(super) struct Packs {
    /// No look before then.
    next: Duration,
    pruned: Duration,
    /// Items sent to a side pack, and when.
    cram_out: BTreeMap<u32, Duration>,
    cram_failed: BTreeMap<u32, Failed>,
    /// Crams that never landed, one after another, and the wait of them all.
    cram_missed: u32,
    cram_stalled: BTreeMap<(), Failed>,
    /// Merges sent, by target and source.
    stack_out: BTreeMap<(u32, u32), Merge>,
    stack_failed: BTreeMap<(u32, u32), Failed>,
    /// Merges of a kind that never landed, one after another, and the wait of the whole kind.
    refused: BTreeMap<Group, u32>,
    stack_stalled: BTreeMap<Group, Failed>,
    given_up: BTreeSet<Group>,
    /// No side pack had room at the last look.
    crowded: bool,
    cram_until: Option<Duration>,
    stack_until: Option<Duration>,
}

fn fail<K: Ord>(map: &mut BTreeMap<K, Failed>, key: K, now: Duration) {
    let f = map.entry(key).or_insert(Failed {
        retry: now,
        tries: 0,
        touched: now,
    });
    f.tries += 1;
    f.touched = now;
    let pause = if f.tries >= TRIES {
        MOST_BACKOFF
    } else {
        (BACKOFF * (1 << (f.tries - 1).min(6))).min(MOST_BACKOFF)
    };
    f.retry = now + pause;
}

fn waiting<K: Ord>(map: &BTreeMap<K, Failed>, key: &K, now: Duration) -> bool {
    map.get(key).is_some_and(|f| now < f.retry)
}

/// How many moves of a kind may be waited for at once: one alone while none has landed.
const fn at_once(missed: u32) -> usize {
    if missed >= GIVE_UP_AFTER {
        1
    } else {
        GIVE_UP_AFTER as usize
    }
}

/// A merge sent moved something: the target grew or the source shrank.
const fn progressed(target_before: u32, source_before: u32, target: u32, source: u32) -> bool {
    target_before > 0 && source_before > 0 && (target > target_before || source < source_before)
}

/// The most one stack of `t` holds: its own, else a guess from its name.
pub(super) fn most(t: &Thing) -> u32 {
    if t.max_stack > 1 {
        t.max_stack
    } else {
        guessed_most(&t.name)
    }
}

/// The stack size guessed from a name while the item's own is not known. Pyreals by their exact
/// name only, the rest by whole words.
fn guessed_most(name: &str) -> u32 {
    let n = name.trim();
    let any = |words: &[&str]| words.iter().any(|w| has_word(n, w));
    if n.eq_ignore_ascii_case("Pyreal") || n.eq_ignore_ascii_case("Pyreals") {
        25_000
    } else if any(&["Trade Note", "Taper", "Scarab", "Prismatic"]) {
        100
    } else if any(&[
        "Arrow",
        "Arrows",
        "Bolt",
        "Bolts",
        "Quarrel",
        "Quarrels",
        "Atlatl Dart",
        "Atlatl Darts",
    ]) {
        250
    } else if any(&["Pea", "Peas", "Grain"]) {
        100
    } else {
        1
    }
}

/// `word` in `name` as whole words, with no letter on either side, in any case.
fn has_word(name: &str, word: &str) -> bool {
    let (n, w) = (name.to_ascii_lowercase(), word.to_ascii_lowercase());
    let mut from = 0;
    while let Some(at) = n[from..].find(&w).map(|i| i + from) {
        let end = at + w.len();
        let before = n[..at].chars().next_back();
        let after = n[end..].chars().next();
        if !before.is_some_and(char::is_alphabetic) && !after.is_some_and(char::is_alphabetic) {
            return true;
        }
        from = at + 1;
    }
    false
}

fn is_foci(name: &str) -> bool {
    name.to_ascii_lowercase().contains("foci")
}

/// The side pack with the most free slots, at least [`ROOM`]; never the main pack, nor a foci.
fn side_pack(inv: &Inventory) -> Option<u32> {
    let mut best: Option<(u32, u32)> = None;
    for p in inv.packs.iter().skip(1) {
        if inv.items.get(&p.id).is_some_and(|t| is_foci(&t.name)) {
            continue;
        }
        let free = p.free();
        if free >= ROOM && best.is_none_or(|(_, f)| free > f) {
            best = Some((p.id, free));
        }
    }
    best.map(|(id, _)| id)
}

impl Packs {
    pub(super) fn cram_now(&mut self) {
        self.cram_until = Some(Duration::MAX);
        self.next = Duration::ZERO;
    }

    pub(super) fn stack_now(&mut self) {
        self.stack_until = Some(Duration::MAX);
        self.next = Duration::ZERO;
    }

    /// A pass asked for by hand has its minute from the first look after the asking.
    pub(super) fn begin(&mut self, now: Duration) {
        for until in [&mut self.cram_until, &mut self.stack_until] {
            *until = until.map(|u| u.min(now + MANUAL));
        }
    }

    /// Whether a pass the player asked for is still to be done.
    pub(super) fn asked(&self, now: Duration) -> bool {
        [self.cram_until, self.stack_until]
            .iter()
            .flatten()
            .any(|until| now < *until)
    }

    /// The passes asked for by hand are over, and nothing sent is waited for.
    pub(super) fn cancel(&mut self) {
        self.cram_out.clear();
        self.stack_out.clear();
        self.cram_until = None;
        self.stack_until = None;
    }

    fn prune(&mut self, now: Duration) {
        let fresh = |at: Duration| now.saturating_sub(at) <= KEPT;
        self.cram_failed.retain(|_, f| fresh(f.touched));
        self.stack_failed.retain(|_, f| fresh(f.touched));
        self.cram_stalled.retain(|(), f| fresh(f.touched));
        self.stack_stalled.retain(|_, f| fresh(f.touched));
        self.cram_out.retain(|_, at| fresh(*at));
        self.stack_out.retain(|_, m| fresh(m.sent));
    }

    /// The next move, if one is due (RynthAi's OnHeartbeat): cramming first, since room in the
    /// main pack matters more than tidy stacks. `aside` leaves Auto Cram's part to RynthSort's
    /// Auto-sort; a cram asked for by hand still runs.
    fn next(
        &mut self,
        settings: &RynthSettings,
        aside: bool,
        inv: &Inventory,
        now: Duration,
        notes: &mut Vec<String>,
    ) -> Option<(Command, String)> {
        self.begin(now);
        let by_hand = |until: Option<Duration>| until.is_some_and(|u| now < u);
        let cram = (settings.auto_cram && !aside) || by_hand(self.cram_until);
        let stack = settings.auto_stack || by_hand(self.stack_until);
        if !cram && !stack {
            return None;
        }
        if now.saturating_sub(self.pruned) >= PRUNE_EVERY {
            self.prune(now);
            self.pruned = now;
        }
        if now < self.next || !inv.ready || inv.busy {
            return None;
        }
        let mut found = None;
        if cram {
            found = self.cram(inv, now, notes);
        }
        if found.is_none() && stack {
            found = self.stack(inv, now, notes);
        }
        if found.is_some() {
            self.next = now + AFTER_MOVE;
        } else {
            // Nothing to do: a pass asked for by hand is over.
            self.cram_until = None;
            self.stack_until = None;
            self.next = now + IDLE;
        }
        found
    }

    /// A loose item of the main pack into the side pack with the most room. The weapons listed
    /// to fight with stay at hand, as RynthAi's do.
    fn cram(
        &mut self,
        inv: &Inventory,
        now: Duration,
        notes: &mut Vec<String>,
    ) -> Option<(Command, String)> {
        let main = inv.me()?;
        // Out of the main pack: it landed.
        let moved: Vec<u32> = self
            .cram_out
            .keys()
            .filter(|id| inv.items.get(id).is_none_or(|t| t.container != main))
            .copied()
            .collect();
        for id in moved {
            self.cram_out.remove(&id);
            self.cram_failed.remove(&id);
            self.cram_missed = 0;
            self.cram_stalled.clear();
        }
        let late: Vec<u32> = self
            .cram_out
            .iter()
            .filter(|(_, sent)| now.saturating_sub(**sent) >= CONFIRM)
            .map(|(id, _)| *id)
            .collect();
        // Still in the main pack after their time: they failed.
        for id in late {
            self.cram_out.remove(&id);
            fail(&mut self.cram_failed, id, now);
            self.cram_missed += 1;
            if self.cram_missed >= GIVE_UP_AFTER {
                fail(&mut self.cram_stalled, (), now);
            }
        }
        if waiting(&self.cram_stalled, &(), now) || self.cram_out.len() >= at_once(self.cram_missed)
        {
            return None;
        }
        for t in inv
            .carried()
            .filter(|t| t.container == main && !t.pack && !inv.held.contains(&t.id))
        {
            if self.cram_out.contains_key(&t.id)
                || waiting(&self.cram_failed, &t.id, now)
                || is_foci(&t.name)
                || (t.extra.listed && t.item_type & FOR_THE_HANDS != 0)
            {
                continue;
            }
            let Some(side) = side_pack(inv) else {
                if !self.crowded {
                    self.crowded = true;
                    notes.push(format!(
                        "Auto Cram has no side pack with {ROOM} slots free, so the main pack keeps its items."
                    ));
                }
                return None;
            };
            self.crowded = false;
            self.cram_out.insert(t.id, now);
            return Some((
                Command::Take {
                    item: t.id,
                    container: side,
                },
                format!("putting the {} in a side pack", t.name),
            ));
        }
        None
    }

    /// See the merges sent out: landed, or not in their time.
    fn settle(&mut self, inv: &Inventory, now: Duration, notes: &mut Vec<String>) {
        let count = |id: u32| inv.items.get(&id).map(|t| t.stack.max(1));
        for (key, m) in std::mem::take(&mut self.stack_out) {
            let landed = match (count(key.0), count(key.1)) {
                (Some(target), Some(source)) => progressed(m.target, m.source, target, source),
                _ => true,
            };
            if landed {
                self.refused.remove(&m.group);
                self.stack_stalled.remove(&m.group);
                self.stack_failed.remove(&key);
            } else if now.saturating_sub(m.sent) < CONFIRM {
                self.stack_out.insert(key, m);
            } else {
                // Neither stack changed in its time: it failed.
                fail(&mut self.stack_failed, key, now);
                self.refuse(&m, now, notes);
            }
        }
    }

    /// The smallest part stack of a kind onto the largest that it is not waiting on.
    fn stack(
        &mut self,
        inv: &Inventory,
        now: Duration,
        notes: &mut Vec<String>,
    ) -> Option<(Command, String)> {
        self.settle(inv, now, notes);
        let mut kinds: BTreeMap<Group, Vec<&Thing>> = BTreeMap::new();
        for t in inv
            .carried()
            .filter(|t| !t.pack && most(t) > 1 && !inv.held.contains(&t.id))
        {
            kinds.entry(Group::of(t)).or_default().push(t);
        }
        for (group, things) in kinds {
            let out = self.stack_out.values().filter(|m| m.group == group).count();
            if things.len() < 2
                || self.given_up.contains(&group)
                || waiting(&self.stack_stalled, &group, now)
                || out >= at_once(self.refused.get(&group).copied().unwrap_or(0))
            {
                continue;
            }
            let max = most(things[0]);
            let guessed = things[0].max_stack <= 1;
            let mut parts: Vec<(&Thing, u32)> = things
                .iter()
                .map(|t| (*t, t.stack.max(1)))
                .filter(|(_, n)| *n < max)
                .collect();
            parts.sort_by_key(|p| std::cmp::Reverse(p.1));
            if parts.len() < 2 {
                continue;
            }
            let mut chosen = None;
            'pairs: for ti in 0..parts.len() {
                for si in (ti + 1..parts.len()).rev() {
                    let ((target, tn), (source, sn)) = (parts[ti], parts[si]);
                    let key = (target.id, source.id);
                    if self.stack_out.contains_key(&key) || waiting(&self.stack_failed, &key, now) {
                        continue;
                    }
                    chosen = Some((target, tn, source, sn, key));
                    break 'pairs;
                }
            }
            let Some((target, tn, source, sn, key)) = chosen else {
                continue;
            };
            self.stack_out.insert(
                key,
                Merge {
                    sent: now,
                    target: tn,
                    source: sn,
                    group,
                    name: source.name.clone(),
                    guessed,
                },
            );
            return Some((
                Command::JoinSome {
                    item: source.id,
                    target: target.id,
                    count: sn.min(max - tn),
                },
                format!("stacking the {}", source.name),
            ));
        }
        None
    }

    /// A merge that never landed: from the third in a row on the whole kind waits, and one with a
    /// guessed stack size is given up.
    fn refuse(&mut self, m: &Merge, now: Duration, notes: &mut Vec<String>) {
        let n = self.refused.entry(m.group.clone()).or_insert(0);
        *n += 1;
        if *n < GIVE_UP_AFTER {
            return;
        }
        fail(&mut self.stack_stalled, m.group.clone(), now);
        if m.guessed && self.given_up.insert(m.group.clone()) {
            notes.push(format!(
                "Auto Stack: the {} never stacked in {GIVE_UP_AFTER} tries, and how many make a stack was only guessed from the name, so they are left alone now.",
                m.name
            ));
        }
    }
}

impl RynthLoot {
    /// Auto Cram's or Auto Stack's next move beside the turn: not while a corpse is claimed or
    /// any container, a shop or a trade is open, not in a fight, and not while the client is busy.
    pub(super) fn packs_aside<C: From<Command>>(
        &mut self,
        inv: &Inventory,
        view: &View<'_>,
    ) -> Option<Action<C>> {
        let busy = view.world.character.as_ref().is_some_and(|c| c.busy);
        if self.claim.is_some()
            || inv.open.is_some()
            || inv.shop.is_some()
            || inv.trading
            || inv.containers.iter().any(|c| c.open)
            || view.world.threat.fight_is_on()
            || busy
        {
            return None;
        }
        let mut notes = Vec::new();
        let aside = self.cram_aside.load(std::sync::atomic::Ordering::Relaxed);
        let found = self
            .packs
            .next(&self.settings, aside, inv, view.now, &mut notes);
        for n in notes {
            self.say_once(n);
        }
        let (command, what) = found?;
        Some(
            Action::command(
                ActionKind::PickUp,
                Some(AutoDomain::Loot),
                C::from(command),
                what,
            )
            .routine(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stack_size_is_guessed_from_whole_words_only() {
        assert_eq!(guessed_most("Pyreal"), 25_000);
        assert_eq!(guessed_most("Pyreal Mote"), 1);
        assert_eq!(guessed_most("Spear"), 1);
        assert_eq!(guessed_most("Pearl"), 1);
        assert_eq!(guessed_most("Lead Pea"), 100);
        assert_eq!(guessed_most("Deadly Arrows"), 250);
        assert_eq!(guessed_most("Arrowhead"), 1);
        assert_eq!(guessed_most("Prismatic Taper"), 100);
    }

    #[test]
    fn a_failed_move_waits_longer_each_time() {
        let mut m = BTreeMap::new();
        let now = Duration::from_secs(100);
        fail(&mut m, 1, now);
        assert_eq!(m[&1].retry, now + BACKOFF);
        fail(&mut m, 1, now);
        assert_eq!(m[&1].retry, now + BACKOFF * 2);
        for _ in 0..10 {
            fail(&mut m, 1, now);
        }
        assert_eq!(m[&1].retry, now + MOST_BACKOFF);
    }
}
