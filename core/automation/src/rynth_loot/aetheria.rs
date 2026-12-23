//! Aetheria unboxing (RynthAi's `AetheriaUnboxer`, off by default): with nothing else to do, an
//! Aetheria Mana Stone is used on each Coalesced Aetheria in the pack, one at a time.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{Extra, Job, RynthLoot};
use crate::action::ActionKind;
use crate::command::Command;
use crate::inventory::{Inventory, Thing};
use crate::loot::too_busy;

const COALESCED: [u32; 3] = [42_635, 42_636, 42_637];
const STONE: u32 = 42_645;
const COALESCED_NAME: &str = "Coalesced Aetheria";
const STONE_NAME: &str = "Aetheria Mana Stone";
const SIGIL: &str = "A sigil rises to the surface as you bathe the aetheria in mana.";
const SHOWN: &str = "because the sigil is already visible.";
const TIMEOUT: Duration = Duration::from_secs(10);
const ANSWER_GRACE: Duration = Duration::from_secs(2);
const GAP: Duration = Duration::from_millis(1500);
const BACKOFF: [u64; 4] = [10, 30, 60, 120];
const REFUSALS: u32 = 3;

fn coalesced(t: &Thing) -> bool {
    t.name.eq_ignore_ascii_case(COALESCED_NAME) && (t.class == 0 || COALESCED.contains(&t.class))
}

fn stone(t: &Thing) -> bool {
    t.class == STONE || t.name.eq_ignore_ascii_case(STONE_NAME)
}

#[derive(Debug)]
struct Out {
    target: u32,
    sent: Duration,
    answered: Option<Duration>,
    sigil: bool,
    shown: bool,
}

#[derive(Debug, Default)]
pub(super) struct Aetheria {
    out: Option<Out>,
    manual: bool,
    revealed: u32,
    refusals: BTreeMap<u32, u32>,
    given_up: BTreeSet<u32>,
    not_before: Duration,
    step: usize,
    last_end: Duration,
}

impl Aetheria {
    /// Unbox now, whatever the setting says.
    pub(super) fn unbox_now(&mut self) {
        self.manual = true;
        self.refusals.clear();
        self.given_up.clear();
        self.not_before = Duration::ZERO;
        self.step = 0;
    }

    pub(super) fn stop(&mut self) {
        self.out = None;
    }

    /// An unboxing asked for by hand is over.
    pub(super) fn cancel(&mut self) {
        self.out = None;
        self.manual = false;
    }

    pub(super) fn line(&mut self, text: &str) {
        let Some(out) = self.out.as_mut() else {
            return;
        };
        let text = text.trim();
        out.sigil |= text == SIGIL;
        out.shown |= text.ends_with(SHOWN);
    }

    pub(super) fn answered(&mut self, failed: Option<&str>, now: Duration) {
        if let Some(out) = self.out.as_mut() {
            out.answered = Some(now);
        }
        if let Some(why) = failed.filter(|w| !w.is_empty()) {
            self.refused(too_busy(why), now);
        }
    }

    /// The unboxing out came to nothing: the next waits, and a piece refused three times, too busy
    /// aside, is left alone.
    fn refused(&mut self, busy: bool, now: Duration) {
        let Some(out) = self.out.take() else {
            return;
        };
        self.last_end = now;
        self.not_before = now + Duration::from_secs(BACKOFF[self.step.min(BACKOFF.len() - 1)]);
        self.step += 1;
        if busy {
            return;
        }
        let n = self.refusals.entry(out.target).or_insert(0);
        *n += 1;
        if *n >= REFUSALS {
            self.given_up.insert(out.target);
        }
    }

    pub(super) fn tick(&mut self, inv: &Inventory, now: Duration, notes: &mut Vec<String>) {
        if let Some(out) = &self.out {
            let named = inv.items.get(&out.target).map(|t| t.name.as_str());
            let renamed = named.is_some_and(|n| !n.eq_ignore_ascii_case(COALESCED_NAME));
            if out.sigil || (renamed && !out.shown) {
                self.revealed += 1;
                self.step = 0;
                self.given_up.insert(out.target);
                self.out = None;
                self.last_end = now;
                notes.push("Revealed a sigil on a Coalesced Aetheria.".to_owned());
            } else if out.shown || named.is_none() {
                self.given_up.insert(out.target);
                self.out = None;
                self.last_end = now;
            } else if out
                .answered
                .is_some_and(|t| now.saturating_sub(t) >= ANSWER_GRACE)
                || now.saturating_sub(out.sent) >= TIMEOUT
            {
                self.refused(false, now);
            }
        }
        if self.manual && self.out.is_none() {
            let left = inv
                .carried()
                .any(|t| coalesced(t) && !self.given_up.contains(&t.id));
            let stoned = inv.carried().any(stone);
            if !left || !stoned {
                self.manual = false;
                notes.push(if left {
                    "No Aetheria Mana Stone to unbox the rest with.".to_owned()
                } else {
                    format!("Aetheria unboxed: {} revealed.", self.revealed)
                });
            }
        }
    }
}

impl RynthLoot {
    pub(super) fn unbox_job(&self, inv: &Inventory, now: Duration) -> Option<Job> {
        let a = &self.aetheria;
        if !(self.settings.unbox_aetheria || a.manual)
            || a.out.is_some()
            || now < a.not_before
            || now.saturating_sub(a.last_end) < GAP
            || !inv.ready
            || inv.busy
        {
            return None;
        }
        let target = inv
            .carried()
            .find(|t| coalesced(t) && !a.given_up.contains(&t.id))?
            .id;
        let stone = inv.carried().find(|t| stone(t))?.id;
        Some(Job {
            command: Command::UseOn {
                item: stone,
                target,
            },
            kind: ActionKind::Use,
            domain: AutoDomain::Craft,
            what: "unboxing a Coalesced Aetheria".to_owned(),
            extra: Extra::Unbox(target),
        })
    }

    pub(super) fn unbox_sent(&mut self, target: u32, now: Duration) {
        self.aetheria.out = Some(Out {
            target,
            sent: now,
            answered: None,
            sigil: false,
            shown: false,
        });
    }
}
