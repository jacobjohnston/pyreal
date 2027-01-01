//! Looting an open corpse: each item judged once, appraised when its rule needs it, taken one at
//! a time and seen to have left the corpse.

use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::claim::RESERVE;
use super::sell_marks::sold;
use super::{Kind, RynthLoot, Sent, Taking, Waiting};
use crate::action::ActionKind;
use crate::activity::Step;
use crate::command::Command;
use crate::inventory::{Container, Inventory, Mark, NeverSell, Room, Source, Thing, Verdict};
use crate::loot::{code_of, too_busy, BUSY_TRIES};

/// How long past the assess window an item may stay unknown.
const UNKNOWN_EXTRA: Duration = Duration::from_secs(3);
/// How long an appraisal is waited for before it is asked for again.
const APPRAISE_AGAIN: Duration = Duration::from_secs(3);
/// No more appraisals this close to the corpse's timeout.
const HOLD_MARGIN: Duration = Duration::from_secs(1);
/// Failed tries before an item is left.
const TRIES: u32 = 3;
/// How long a pack that refused an item is avoided.
const PACK_REFUSED: Duration = Duration::from_secs(5 * 60);
/// How long a scroll taken to learn from stands for its spell.
const LEARNING: Duration = Duration::from_secs(60);

/// A rare, which is always taken.
pub(super) fn is_rare(t: &Thing) -> bool {
    t.extra.rare || t.never_sell == Some(NeverSell::Rare)
}

/// Whether the server's refusal of a pickup is one no second try would change.
pub(super) fn for_good(why: &str) -> bool {
    matches!(
        code_of(why),
        Some(0x0584 | 0x043E | 0x043F | 0x0445 | 0x002A)
    )
}

/// What becomes of an item in a corpse.
pub(super) enum Decision {
    Take(Kind),
    Leave,
    /// A Keep # rule takes it and is at its count, with the line that says so where it is not said.
    Enough(Option<String>),
    NeedsId,
    /// The client has not judged it yet.
    NotJudged,
}

/// Whether an item in `c` may be taken to drain, Pyreal's own guard beside RynthAi's rules: a drain
/// destroys the item, so only the corpse of a creature the character or a fellow killed, or a
/// chest, gives one. Never the character's own corpse, another player's, or a corpse whose killer
/// is not known.
fn tap_from(c: &Container) -> bool {
    match c.source {
        Source::Chest => true,
        // A killer guessed before the description came is not known.
        Source::Own | Source::Fellow => c.described && c.killer.is_some(),
        Source::Other | Source::Mine | Source::Player => false,
    }
}

impl RynthLoot {
    /// How many units are carried towards the Keep # rule of the key `rule`: whole stacks of the
    /// items one unit of which meets it, and those just taken that are not judged yet.
    fn held(&self, inv: &Inventory, rule: &str) -> u32 {
        inv.carried()
            .filter(|t| match &t.judged {
                Some(j) => j.counts_for.iter().any(|r| r == rule),
                None => self.counted.get(&t.id).is_some_and(|r| r == rule),
            })
            .map(|t| t.stack)
            .sum()
    }

    /// Whether something carried is still to be judged, so a count over the packs may be short.
    fn uncounted(&self, inv: &Inventory) -> bool {
        inv.carried()
            .any(|t| t.judged.is_none() && !self.counted.contains_key(&t.id))
    }

    /// Keep # per day: taken while fewer than `cap` were picked up for `key` in the last `hours`,
    /// counting the pickup under way; at the count it is left, said once for each item.
    fn per_day_decide(&mut self, t: &Thing, key: &str, hours: u32, cap: u32) -> Decision {
        use super::per_day::{duration, window_text};
        let on_way = self
            .claim
            .as_ref()
            .and_then(|c| c.taking.as_ref())
            .filter(|w| w.item != t.id)
            .map_or(0, |w| match &w.kind {
                Kind::PerDay(k, units) if k.eq_ignore_ascii_case(key) => *units,
                _ => 0,
            });
        let (have, next) = self.per_day.lock().map_or((0, None), |s| {
            (
                s.count(key, hours, self.wall_ms) + on_way,
                s.next_free(key, hours, cap, self.wall_ms),
            )
        });
        let window = window_text(hours);
        if have < cap {
            self.notes.push(format!(
                "Keep # per day {key:?} has {have} of {cap} picked up in the last {window}, so {} \
                 is looted.",
                t.name
            ));
            return Decision::Take(Kind::PerDay(key.to_owned(), t.stack.max(1)));
        }
        let next = next
            .filter(|ms| *ms > 0)
            .map(|ms| format!(", and the next frees in {}", duration(ms)))
            .unwrap_or_default();
        self.say_once(format!(
            "Keep # per day {key:?} has {have} of {cap} picked up in the last {window}{next}, so {} \
             is left.",
            t.name
        ));
        Decision::Enough(None)
    }

    /// A rare, then the player's marks, then a scroll to learn from, then a mana stone, then the
    /// profile, then an item to drain. In rares mode only rares, mana stones and marks. An item is
    /// taken to drain only where `tap_from` says it may be.
    pub(super) fn decide(
        &mut self,
        inv: &Inventory,
        t: &Thing,
        own: bool,
        tap_from: bool,
        now: Duration,
    ) -> Decision {
        if own {
            return Decision::Take(Kind::Recover);
        }
        if is_rare(t) {
            return Decision::Take(Kind::Keep);
        }
        if tap_from && !self.settings.rares_mode && self.tap_needs_id(inv, t) {
            return Decision::NeedsId;
        }
        match t.mark {
            Some(Mark::Keep) => return Decision::Take(Kind::Keep),
            // Mark Sell Loot As Junk: what it marked does not leave the next ones like it.
            Some(Mark::Junk) if self.settings.mark_sell_junk && !self.settings.rares_mode => {
                return match t.verdict() {
                    None => Decision::NotJudged,
                    Some(Verdict::Appraise) => Decision::NeedsId,
                    Some(Verdict::Sell) if sold(t) => Decision::Take(Kind::Sell),
                    Some(_) => Decision::Leave,
                };
            }
            Some(Mark::Junk) => return Decision::Leave,
            None => {}
        }
        let stone = |take| {
            if take {
                Decision::Take(Kind::Keep)
            } else {
                Decision::Leave
            }
        };
        if self.settings.rares_mode {
            return stone(self.stone_wanted(inv, t) == Some(true));
        }
        let learn = t.learn.filter(|s| !self.scrolls.failed(*s));
        if let Some(spell) = learn.filter(|_| self.settings.read_unknown_scrolls) {
            // One copy a spell.
            let had = inv
                .carried()
                .any(|o| o.learn == Some(spell) || o.unknown_spell == Some(spell))
                || self.scrolls.has_spell(spell)
                || self
                    .learning
                    .get(&spell)
                    .is_some_and(|at| now.saturating_sub(*at) < LEARNING);
            if !had {
                return Decision::Take(Kind::Learn(spell));
            }
        }
        if let Some(take) = self.stone_wanted(inv, t) {
            return stone(take);
        }
        let Some(j) = &t.judged else {
            return Decision::NotJudged;
        };
        match j.verdict {
            Verdict::Appraise => Decision::NeedsId,
            Verdict::Sell if self.settings.mark_sell_junk && sold(t) => Decision::Take(Kind::Sell),
            Verdict::Keep | Verdict::Sell => Decision::Take(Kind::Keep),
            Verdict::Read => Decision::Take(Kind::Read),
            Verdict::Salvage => {
                if inv.salvage_tool.is_some() {
                    Decision::Take(Kind::Salvage)
                } else if self.settings.salvage_without_ust {
                    // Kept in the pack for a character that salvages elsewhere.
                    Decision::Take(Kind::Keep)
                } else {
                    self.say_once(
                        "Salvage is left on corpses because there is no salvaging tool in the pack."
                            .to_owned(),
                    );
                    Decision::Leave
                }
            }
            Verdict::KeepUpTo(n) if j.per_day.is_some() => {
                let (key, hours) = j.per_day.clone().unwrap_or_default();
                self.per_day_decide(t, &key, hours, n)
            }
            Verdict::KeepUpTo(n) => {
                let key = j.count_key.clone().or(j.rule.clone()).unwrap_or_default();
                let have = self.held(inv, &key);
                if have >= n {
                    let rule = j.rule.as_deref().unwrap_or_default();
                    Decision::Enough(Some(format!(
                        "Keep # {rule:?} has {have} of {n} in your packs, so {} is left.",
                        t.name
                    )))
                } else if self.uncounted(inv) {
                    Decision::NotJudged
                } else {
                    Decision::Take(Kind::Count(key))
                }
            }
            Verdict::Leave => (tap_from && !own)
                .then(|| self.tap_wanted(inv, t, now))
                .flatten()
                .map_or(Decision::Leave, Decision::Take),
        }
    }

    /// One step in the open corpse or chest `c`.
    #[allow(clippy::too_many_lines)]
    pub(super) fn loot_open<C: From<Command>>(
        &mut self,
        inv: &Inventory,
        c: &Container,
        now: Duration,
    ) -> Step<C> {
        let timeout = self.time_for(c);
        let own = self.own_death(c);
        let Some(claim) = self.claim.as_mut() else {
            return Step::Working;
        };
        if !claim.opened || claim.shut {
            claim.opened = true;
            claim.shut = false;
            claim.opened_at = now;
            claim.first_opened.get_or_insert(now);
            claim.listed_at = None;
            self.wedged = 0;
        }
        // The pickup under way is seen to first: the last item leaves the corpse empty.
        if let Some(taking) = claim.taking.clone() {
            let here = c.items.contains(&taking.item)
                && inv
                    .items
                    .get(&taking.item)
                    .is_none_or(|t| t.container == c.id);
            if !here {
                self.arrived(&taking, now);
                return Step::Working;
            }
            match taking.done_at {
                Some(at) if now.saturating_sub(at) < self.settings.retry_timeout => {
                    return Step::Working;
                }
                Some(_) => {
                    claim.taking = None;
                    self.pickup_failed(inv, &taking, "the server would not let it go");
                    return Step::Working;
                }
                None => claim.taking = None,
            }
        }
        if c.items.is_empty() {
            if now.saturating_sub(claim.opened_at) >= self.settings.empty_corpse {
                self.complete(inv, now);
            }
            return Step::Working;
        }
        let listed = *claim.listed_at.get_or_insert(now);
        if now.saturating_sub(listed) < self.settings.content_settle {
            return Step::Working;
        }
        // Salvaging waits for the corpse to be emptied, unless the pack needs the room.
        if !self.take_only && inv.free_slots() <= RESERVE {
            if let Some(step) = self.salvage_step(inv, now) {
                return step;
            }
        }

        let mut ask = Vec::new();
        let mut take: Option<(u32, Kind, bool)> = None;
        let mut pending = false;
        for id in c.items.clone() {
            let Some(claim) = self.claim.as_ref() else {
                return Step::Working;
            };
            if claim.processed.contains(&id) || self.left.contains_key(&id) {
                continue;
            }
            let spent = claim.spent;
            let waiting = claim.waiting.get(&id).copied().unwrap_or(Waiting {
                since: now,
                asked: None,
            });
            let mut keep_waiting = false;
            match inv.items.get(&id).filter(|t| !t.name.is_empty()) {
                None => {
                    if now.saturating_sub(waiting.since)
                        >= self.settings.assess_window + UNKNOWN_EXTRA
                    {
                        self.processed(id);
                    } else {
                        keep_waiting = true;
                    }
                }
                Some(t) => match self.decide(inv, t, own, tap_from(c), now) {
                    Decision::Leave => self.processed(id),
                    Decision::Enough(line) => {
                        self.notes.extend(line);
                        self.processed(id);
                        if let Some(claim) = self.claim.as_mut() {
                            claim.enough += 1;
                        }
                    }
                    Decision::NotJudged => keep_waiting = true,
                    Decision::NeedsId => match waiting.asked {
                        None => {
                            ask.push(id);
                            keep_waiting = true;
                        }
                        // Given up just before the corpse's own time runs out.
                        Some(_) if spent + HOLD_MARGIN >= timeout => {
                            let (t, name) = (t.clone(), self.claim_name());
                            self.leave(&t, &name, "its appraisal never came");
                        }
                        Some(at) if now.saturating_sub(at) >= APPRAISE_AGAIN => {
                            ask.push(id);
                            keep_waiting = true;
                        }
                        Some(_) => keep_waiting = true,
                    },
                    Decision::Take(kind) => {
                        let rare = is_rare(t);
                        if let Some(claim) = self.claim.as_mut() {
                            claim.wanted.insert(id, t.name.clone());
                        }
                        if take.as_ref().is_none_or(|(_, _, r)| rare && !*r) {
                            take = Some((id, kind, rare));
                        }
                    }
                },
            }
            if keep_waiting {
                pending = true;
                if let Some(claim) = self.claim.as_mut() {
                    claim.waiting.insert(id, waiting);
                }
            }
        }
        // Asked at once, as RynthAi does: what is decided is taken while the answers come.
        if !ask.is_empty() {
            return self.appraise(inv, ask, now);
        }
        if let Some((id, kind, rare)) = take {
            return self.pick_up(inv, c, id, kind, rare, own, now);
        }
        if !pending {
            self.complete(inv, now);
        }
        Step::Working
    }

    fn claim_name(&self) -> String {
        self.claim
            .as_ref()
            .map(|c| c.name.clone())
            .unwrap_or_default()
    }

    fn processed(&mut self, id: u32) {
        if let Some(claim) = self.claim.as_mut() {
            claim.processed.insert(id);
        }
    }

    fn appraise<C: From<Command>>(
        &mut self,
        inv: &Inventory,
        ids: Vec<u32>,
        now: Duration,
    ) -> Step<C> {
        for id in &ids {
            if let Some(w) = self.claim.as_mut().and_then(|c| c.waiting.get_mut(id)) {
                w.asked = Some(now);
            }
        }
        let what = match ids.as_slice() {
            [id] => {
                let name = inv.items.get(id).map_or("item", |t| t.name.as_str());
                format!("assessing the {name}")
            }
            _ => format!("assessing {} items", ids.len()),
        };
        // Beside the pickups' pace: the next corpse's opening does not wait for it.
        self.act(
            Sent::Appraise(ids.clone()),
            ActionKind::PickUp,
            AutoDomain::Loot,
            Command::AppraiseAll(ids),
            what,
        )
    }

    /// The pack `item` goes into: the main pack, else the side pack with the most room, leaving
    /// aside one that refused lately or that did not take it a moment ago.
    fn pack_for(&self, inv: &Inventory, item: u32, now: Duration) -> Option<u32> {
        let tried = |id: u32| {
            self.claim
                .as_ref()
                .is_some_and(|c| c.packs_tried.contains(&(item, id)))
        };
        let open = |refused_too: bool| {
            let usable = |id: u32| {
                refused_too
                    || !tried(id)
                        && self
                            .refused_packs
                            .get(&id)
                            .is_none_or(|t| now.saturating_sub(*t) >= PACK_REFUSED)
            };
            let main = inv.packs.first().filter(|p| p.free() > 0 && usable(p.id));
            main.or_else(|| {
                inv.packs
                    .iter()
                    .skip(1)
                    .filter(|p| p.free() > 0 && usable(p.id))
                    .max_by_key(|p| p.free())
            })
            .map(|p| p.id)
        };
        open(false).or_else(|| open(true))
    }

    /// Whether a jump goes before the pickup of `id` from `c`: once for each item, from a corpse,
    /// on the ground, with stamina to spare, and never in a fight or with health low.
    fn jump_first(&self, c: &Container, id: u32) -> bool {
        let f = self.jump_facts;
        self.settings.jump_loot
            && c.source != Source::Chest
            && self.no_jump != Some(c.id)
            && self.jumped_for != Some(id)
            && !f.airborne
            && !f.fight
            && f.vitals.is_some_and(|(stamina, (hp, most))| {
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: health points.
                let share = hp as f32 / most.max(1) as f32;
                stamina > super::JUMP_STAMINA && share >= super::JUMP_HEALTH
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn pick_up<C: From<Command>>(
        &mut self,
        inv: &Inventory,
        c: &Container,
        id: u32,
        kind: Kind,
        rare: bool,
        own: bool,
        now: Duration,
    ) -> Step<C> {
        let Some(t) = inv.items.get(&id) else {
            return Step::Working;
        };
        if !inv.ready || inv.busy {
            return Step::Working;
        }
        let name = self.claim_name();
        if inv.too_heavy(t) {
            let t = t.clone();
            self.leave(&t, &name, "you can't carry any more weight");
            return Step::Working;
        }
        let (command, pack) = if let Some(Room::Join(target)) = inv.room_for(t) {
            (Command::Join { item: id, target }, None)
        } else {
            let free = inv.free_slots();
            if own {
                if free == 0 {
                    self.own_waits_for_room(now);
                    return Step::Working;
                }
            } else if free <= RESERVE && !(rare && free > 0) {
                self.full = Some(format!(
                    "Your pack is full but for the {RESERVE} slots kept for weapon swaps, so items were left in the {name}."
                ));
                self.notes.extend(self.full.clone());
                if let Some(claim) = self.claim.as_mut() {
                    claim.crowded = true;
                }
                self.complete(inv, now);
                return Step::Working;
            }
            let Some(pack) = self.pack_for(inv, id, now) else {
                return Step::Working;
            };
            (
                Command::Take {
                    item: id,
                    container: pack,
                },
                Some(pack),
            )
        };
        // Jump When Looting: the jump first, and the pickup sent while in the air, which the
        // server lets skip the bend-down (`allow_jump_loot`). A jump after the pickup would stop
        // the server's walk to it.
        if self.jump_first(c, id) {
            self.jumped_for = Some(id);
            let what = format!("jumping to take the {} in the air", t.name);
            return self.act(
                Sent::Jump,
                ActionKind::Move,
                AutoDomain::Nav,
                Command::TapJump,
                what,
            );
        }
        let what = format!("taking the {} from the {name}", t.name);
        let spell = t.learn;
        if kind == Kind::Salvage && pack.is_some() {
            self.salvager.noted(id, &t.name, now);
        }
        if kind == Kind::Sell {
            let onto = match command {
                Command::Join { target, .. } => Some(target),
                _ => None,
            };
            self.note_sell_mark(inv, t, onto, now);
        }
        // Noted as it goes, so it holds the stone's place even if its arrival is never seen.
        if kind == Kind::Tap {
            self.mana.sent(id, now);
        }
        // The rule it was taken by, as RynthAi says it at each pickup (Show Loot Rule).
        if let Some(rule) = t.judged.as_ref().and_then(|j| j.rule.as_deref()) {
            self.routine.push((
                crate::activity::Routine::LootRule,
                format!("Loot rule: {} -> [{}] {rule}", t.name, kind.label()),
            ));
        }
        if let Some(claim) = self.claim.as_mut() {
            claim.taking = Some(Taking {
                item: id,
                from: c.id,
                name: t.name.clone(),
                spell,
                kind,
                pack,
                done_at: None,
            });
        }
        self.act(
            Sent::Take,
            ActionKind::PickUp,
            AutoDomain::Loot,
            command,
            what,
        )
    }

    /// The item left the corpse.
    pub(super) fn arrived(&mut self, taking: &Taking, now: Duration) {
        self.routine.push((
            crate::activity::Routine::LootPickup,
            format!("Looted [{}] {}", taking.kind.label(), taking.name),
        ));
        // It has room after all.
        if let Some(pack) = &taking.pack {
            self.refused_packs.remove(pack);
            self.pack_strikes.remove(pack);
        }
        if let Some(claim) = self.claim.as_mut().filter(|c| c.id == taking.from) {
            claim.taking = None;
            claim.taken += 1;
            claim.processed.insert(taking.item);
            // As RynthAi: each item taken is progress, and the corpse's time starts again.
            claim.spent = Duration::ZERO;
        }
        match &taking.kind {
            Kind::Salvage => self.salvager.looted(taking.item, &taking.name, now),
            Kind::Read => self
                .scrolls
                .add(taking.item, &taking.name, taking.spell, true, now),
            Kind::Learn(spell) => {
                self.learning.insert(*spell, now);
                self.scrolls
                    .add(taking.item, &taking.name, Some(*spell), false, now);
            }
            Kind::Count(rule) => {
                self.counted.insert(taking.item, rule.clone());
            }
            Kind::PerDay(key, units) => {
                if let Ok(mut s) = self.per_day.lock() {
                    s.record(key, *units, self.wall_ms);
                }
            }
            Kind::Tap => self.mana.looted(taking.item, now),
            Kind::Keep | Kind::Sell | Kind::Recover => {}
        }
    }

    /// A pickup that did not work: tried again, up to three times.
    fn pickup_failed(&mut self, inv: &Inventory, taking: &Taking, because: &str) {
        let name = self.claim_name();
        let Some(claim) = self.claim.as_mut() else {
            return;
        };
        // The next try goes to another pack.
        if let Some(pack) = taking.pack {
            claim.packs_tried.insert((taking.item, pack));
        }
        let tries = claim.tries.entry(taking.item).or_insert((0, 0));
        tries.0 += 1;
        if tries.0 >= TRIES {
            if let Some(t) = inv.items.get(&taking.item).cloned() {
                self.leave(&t, &name, because);
            }
        }
    }

    /// The server answered a pickup.
    pub(super) fn take_answered(&mut self, inv: &Inventory, failed: Option<&str>, now: Duration) {
        let Some(taking) = self.claim.as_ref().and_then(|c| c.taking.clone()) else {
            return;
        };
        // A pickup in a jump refused: the hop may take the character out of reach, so the rest of
        // this corpse goes without one.
        if failed.is_some_and(|w| !w.is_empty() && !too_busy(w))
            && self.jumped_for == Some(taking.item)
        {
            self.no_jump = Some(taking.from);
        }
        let Some(why) = failed else {
            if let Some(t) = self.claim.as_mut().and_then(|c| c.taking.as_mut()) {
                t.done_at = Some(now);
            }
            return;
        };
        // A refusal, unlike no answer, means it is not on its way.
        if !why.is_empty() {
            self.salvager.forget_unarrived(taking.item);
            self.forget_sell_mark(taking.item);
        }
        let name = self.claim_name();
        if let Some(claim) = self.claim.as_mut() {
            claim.taking = None;
            // Too busy: sent again, which is no try.
            if too_busy(why) {
                let tries = claim.tries.entry(taking.item).or_insert((0, 0));
                if tries.1 < BUSY_TRIES {
                    tries.1 += 1;
                    return;
                }
            }
        }
        // What no second try would change.
        if for_good(why) {
            if let Some(t) = inv.items.get(&taking.item).cloned() {
                let because = crate::loot::refusal(why);
                self.leave(&t, &name, &because);
            }
            return;
        }
        // A pack that would not take a second item either is avoided for a while (PackRefusals).
        if let Some(pack) = taking.pack.filter(|_| !why.is_empty()) {
            let before = self.pack_strikes.insert(pack, (taking.item, now));
            if before.is_some_and(|(item, at)| {
                item != taking.item && now.saturating_sub(at) < PACK_REFUSED
            }) {
                self.refused_packs.insert(pack, now);
            }
        }
        let because = if why.is_empty() {
            "the server did not answer"
        } else {
            "the server would not let it go to the pack"
        };
        self.pickup_failed(inv, &taking, because);
    }
}
