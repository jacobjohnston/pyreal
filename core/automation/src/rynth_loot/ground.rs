//! Ground loot (RynthAi's `GroundLootController`, off by default): what lies on the ground
//! within the corpse range is judged as a corpse's items are and picked up. Corpses come first.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::take::{is_rare, Decision};
use super::{Extra, Job, Kind, RynthLoot, Taking};
use crate::action::ActionKind;
use crate::command::Command;
use crate::inventory::{GroundObject, Inventory, Mark, Room, Thing, Verdict};

/// How long an appraisal or a judgement is waited for.
const APPRAISE_WAIT: Duration = Duration::from_secs(3);
/// How long a pickup has to show, and how often it is tried.
const VERIFY: Duration = Duration::from_secs(5);
const TRIES: u32 = 3;
/// How long something left, and something that could not be taken, are passed over.
const LEFT: Duration = Duration::from_secs(60);
const FAILED: Duration = Duration::from_secs(5 * 60);

/// The item being picked up.
#[derive(Debug)]
struct Target {
    taking: Taking,
    sent_at: Duration,
    tries: u32,
}

#[derive(Debug, Default)]
pub(super) struct Ground {
    target: Option<Target>,
    skip: BTreeMap<u32, Duration>,
    asked: BTreeMap<u32, Duration>,
}

impl Ground {
    pub(super) fn busy(&self) -> bool {
        self.target.is_some()
    }

    pub(super) fn reset(&mut self) {
        self.target = None;
    }

    fn pass_over(&mut self, id: u32, until: Duration) {
        self.skip.insert(id, until);
        self.asked.remove(&id);
    }
}

impl RynthLoot {
    /// Whether anything about `t` could make it wanted: asked without judging it afresh.
    fn might_want(&self, t: &Thing) -> bool {
        is_rare(t)
            || t.mark == Some(Mark::Keep)
            || (self.settings.mana_tapping && super::mana::is_stone(&t.name))
            || (!self.settings.rares_mode
                && (t.learn.is_some()
                    || t.judged
                        .as_ref()
                        .is_some_and(|j| j.verdict != Verdict::Leave)))
    }

    fn lying<'a>(
        &'a self,
        inv: &'a Inventory,
        now: Duration,
    ) -> impl Iterator<Item = &'a GroundObject> {
        let range = self.settings.range_max();
        inv.ground.iter().filter(move |g| {
            g.carried
                && g.distance <= range
                && !inv.past_leash(g.place.as_ref())
                && self.ground.skip.get(&g.id).is_none_or(|t| now >= *t)
                && inv.items.get(&g.id).is_some_and(|t| self.might_want(t))
        })
    }

    /// Whether a pickup is under way, or something lies there that is wanted or not judged yet.
    pub(super) fn ground_waiting(&self, inv: &Inventory, now: Duration) -> bool {
        self.ground.busy()
            || (self.settings.ground_loot
                && !self.blocked_by_pack(inv)
                && self.lying(inv, now).next().is_some())
    }

    /// See the pickup out: arrived, gone, or not coming.
    pub(super) fn ground_tick(&mut self, inv: &Inventory, now: Duration) {
        self.ground.skip.retain(|_, t| now < *t);
        let Some(target) = &self.ground.target else {
            return;
        };
        let id = target.taking.item;
        let carried = inv.items.get(&id).is_some_and(|t| inv.is_pack(t.container));
        let lies = inv.ground.iter().any(|g| g.id == id);
        // A stack joined is gone from the world altogether.
        let joined = !lies && !carried && target.taking.pack.is_none();
        if carried || joined {
            let taking = target.taking.clone();
            self.ground.target = None;
            self.arrived(&taking, now);
            self.notes
                .push(format!("Picked up the {} from the ground.", taking.name));
        } else if !lies {
            self.ground.target = None;
        } else if now.saturating_sub(target.sent_at) >= VERIFY && target.tries >= TRIES {
            self.notes.push(format!(
                "The {} could not be picked up from the ground.",
                target.taking.name
            ));
            self.ground.target = None;
            self.ground.pass_over(id, now + FAILED);
        }
    }

    /// The next step with what lies on the ground.
    pub(super) fn ground_job(&mut self, inv: &Inventory, now: Duration) -> Option<Job> {
        if !inv.ready || inv.busy {
            return None;
        }
        if let Some(target) = &self.ground.target {
            if now.saturating_sub(target.sent_at) < VERIFY {
                return None;
            }
            let id = target.taking.item;
            let again = target.tries;
            let kind = target.taking.kind.clone();
            self.ground.target = None;
            return self.ground_take(inv, id, kind, again, now);
        }
        if !self.settings.ground_loot || self.blocked_by_pack(inv) {
            return None;
        }
        let ids: Vec<u32> = self.lying(inv, now).map(|g| g.id).collect();
        for id in ids {
            let Some(t) = inv.items.get(&id) else {
                continue;
            };
            // Something on the ground may be anyone's: it is never taken to drain.
            match self.decide(inv, t, false, false, now) {
                Decision::Take(kind) => {
                    if let Some(job) = self.ground_take(inv, id, kind, 0, now) {
                        return Some(job);
                    }
                }
                Decision::NeedsId => match self.ground.asked.get(&id) {
                    None => {
                        self.ground.asked.insert(id, now);
                        return Some(Job {
                            command: Command::Appraise(id),
                            kind: ActionKind::Use,
                            domain: AutoDomain::Loot,
                            what: format!("assessing the {} on the ground", t.name),
                            extra: Extra::GroundLook,
                        });
                    }
                    Some(at) if now.saturating_sub(*at) >= APPRAISE_WAIT => {
                        self.ground.pass_over(id, now + LEFT);
                    }
                    Some(_) => {}
                },
                Decision::Leave => self.ground.pass_over(id, now + LEFT),
                Decision::Enough(line) => {
                    if let Some(line) = line {
                        self.say_once(line);
                    }
                    self.ground.pass_over(id, now + LEFT);
                }
                Decision::NotJudged => {
                    let since = *self.ground.asked.entry(id).or_insert(now);
                    if now.saturating_sub(since) >= APPRAISE_WAIT {
                        self.ground.pass_over(id, now + LEFT);
                    }
                }
            }
        }
        None
    }

    fn ground_take(
        &mut self,
        inv: &Inventory,
        id: u32,
        kind: Kind,
        tries: u32,
        now: Duration,
    ) -> Option<Job> {
        let t = inv.items.get(&id)?;
        if inv.too_heavy(t) {
            self.ground.pass_over(id, now + FAILED);
            return None;
        }
        let (command, pack) = match inv.room_for(t) {
            Some(Room::Join(target)) => (Command::Join { item: id, target }, None),
            Some(Room::Pack(container)) => (
                Command::Take {
                    item: id,
                    container,
                },
                Some(container),
            ),
            None => {
                self.ground.pass_over(id, now + FAILED);
                return None;
            }
        };
        if kind == Kind::Sell {
            let onto = match command {
                Command::Join { target, .. } => Some(target),
                _ => None,
            };
            self.note_sell_mark(inv, t, onto, now);
        }
        let what = format!("picking up the {} from the ground", t.name);
        self.ground.target = Some(Target {
            taking: Taking {
                item: id,
                from: 0,
                name: t.name.clone(),
                spell: t.learn,
                kind,
                pack,
                done_at: None,
            },
            sent_at: now,
            tries: tries + 1,
        });
        Some(Job {
            command,
            kind: ActionKind::PickUp,
            domain: AutoDomain::Loot,
            what,
            extra: Extra::GroundTake,
        })
    }

    /// The server would not make a pickup: passed over for a long while where no second try would
    /// change that, else tried again as one that never came.
    pub(super) fn ground_refused(&mut self, why: &str, now: Duration) {
        if !super::take::for_good(why) {
            return;
        }
        if let Some(target) = self.ground.target.take() {
            self.forget_sell_mark(target.taking.item);
            self.ground.pass_over(target.taking.item, now + FAILED);
        }
    }
}
