//! Whose corpses are looted, which one comes next, and what becomes of it afterwards: RynthAi's
//! `CorpseOpenController` rules.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use super::chestkey::Tally;
use super::{Claim, LootFrom, RynthLoot, Sent};
pub(super) use crate::inventory::LOOT_RESERVE as RESERVE;
use crate::inventory::{Container, Inventory, Source};

/// How long a corpse's description is waited for before it is asked for again, and how often it
/// is asked for.
const DESCRIBE_WAIT: Duration = Duration::from_secs(3);
const DESCRIBE_TRIES: u32 = 3;
/// How long a finished corpse is remembered.
const DONE_KEPT: Duration = Duration::from_secs(30 * 60);
/// How long a corpse that was abandoned waits.
const NEVER_OPENED: Duration = Duration::from_secs(30);
/// How long a corpse that is gone or too far waits.
const GONE: Duration = Duration::from_secs(3);
/// How many times a corpse is tried before it is left.
const ABANDONS: u32 = 3;
/// A rare still on a corpse: how long it is set aside, and how often.
const RARE_AGAIN: Duration = Duration::from_secs(5);
const RARE_TRIES: u32 = 3;
/// The character's own corpse: pauses and rounds.
const OWN_NO_ROOM: Duration = Duration::from_secs(60);
const OWN_AGAIN: Duration = Duration::from_secs(30);
const OWN_ROUNDS: u32 = 3;
const OWN_ABANDONS: u32 = 5;
/// Open attempts timing out one after another, and the pause they bring.
const WEDGED: u32 = 3;
const WEDGED_PAUSE: Duration = Duration::from_secs(20);
/// A chest is given at least this long.
const CHEST_TIME: Duration = Duration::from_secs(120);

/// Whether a corpse is ours to loot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ours {
    Yes,
    No,
    /// Its description is needed first.
    Unknown,
}

/// How long a fellow whose kill the server would not let the character loot counts as not sharing.
const UNSHARED: Duration = Duration::from_secs(10 * 60);

/// The corpse a line of the server's says the character may not loot, and whether that is for
/// want of the right to it, which can come later (`RynthAiPlugin.LootRights.cs`).
fn no_right(line: &str) -> Option<(&str, bool)> {
    let line = line.trim();
    if let Some(name) = line.strip_prefix("You do not yet have the right to loot the ") {
        return Some((name.strip_suffix('.')?, true));
    }
    let (name, why) = line
        .strip_prefix("You may not loot the ")?
        .split_once(" because the ")?;
    (why.ends_with("has generated a rare item.") || why == "death was caused by a player killer.")
        .then_some((name, false))
}

/// What looting a chest came to, for the chest looter.
fn tally(chest: u32, wanted: &BTreeMap<u32, String>, taken: u32) -> Tally {
    Tally {
        chest,
        wanted: wanted.len(),
        taken,
        first: wanted.values().next().cloned().unwrap_or_default(),
    }
}

impl RynthLoot {
    /// Whether `c` is the character's own death corpse, to be recovered whole.
    pub(super) fn own_death(&self, c: &Container) -> bool {
        self.settings.own_corpse && c.source == Source::Mine && c.described
    }

    /// Whether `c` is ours to loot.
    pub(super) fn ours(&self, c: &Container, now: Duration) -> Ours {
        match c.source {
            // Whatever Loot From says and whoever killed or permitted it.
            Source::Player => return Ours::No,
            // Never opened by the looter itself.
            Source::Chest => {
                return if c.open && self.chest_done != Some(c.id) {
                    Ours::Yes
                } else {
                    Ours::No
                };
            }
            Source::Mine if self.settings.own_corpse => {
                return if c.described {
                    Ours::Yes
                } else {
                    Ours::Unknown
                };
            }
            _ => {}
        }
        if self.settings.only_rare_corpses {
            if !c.described {
                return Ours::Unknown;
            }
            if !c.rare {
                return Ours::No;
            }
        }
        if self.settings.loot_from == LootFrom::AllCorpses {
            return Ours::Yes;
        }
        if c.killer.is_some() {
            let mine = c.source == Source::Own;
            let fellow = c.source == Source::Fellow
                && self.settings.loot_from == LootFrom::Fellowship
                && !self.unshared(c, now);
            return if mine || fellow { Ours::Yes } else { Ours::No };
        }
        // The killer unknown: its description is waited for, then the server decides. A kill seen
        // to be the character's own does not wait.
        if c.described || c.source == Source::Own {
            return Ours::Yes;
        }
        match self.descriptions.get(&c.id) {
            Some((_, asked)) if now.saturating_sub(*asked) >= DESCRIBE_WAIT => Ours::Yes,
            _ => Ours::Unknown,
        }
    }

    /// Whether `c` is the kill of a fellow the server said does not share loot.
    fn unshared(&self, c: &Container, now: Duration) -> bool {
        let at = c.killer.as_ref().and_then(|k| self.unshared.get(k));
        at.is_some_and(|t| now.saturating_sub(*t) < UNSHARED)
    }

    /// The server said the claimed corpse is not the character's to loot, which no answer to the
    /// open tells: it is left, and with All Corpses tried again later, when anyone may loot it.
    pub(super) fn hear_no_right(&mut self, inv: &Inventory, line: &str, now: Duration) {
        if line.contains("permission to loot") {
            self.unshared.clear();
            return;
        }
        let Some((name, later)) = no_right(line) else {
            return;
        };
        let Some(claim) = self.claim.as_ref().filter(|c| {
            !c.opened && (matches!(self.sent, Some(Sent::Open)) || c.used_at.is_some())
        }) else {
            return;
        };
        let id = claim.id;
        let corpse = inv.containers.iter().find(|c| c.id == id);
        if corpse.is_some_and(|c| c.name.trim() != name) {
            return;
        }
        self.wedged = 0;
        if later && self.settings.loot_from == LootFrom::AllCorpses {
            self.abandon(
                inv,
                "the server does not yet allow looting this corpse",
                now,
            );
            return;
        }
        if let Some(killer) = corpse
            .filter(|c| later && c.source == Source::Fellow)
            .and_then(|c| c.killer.clone())
        {
            self.unshared.insert(killer, now);
        }
        self.done.insert(id, now);
        if let Some(claim) = self.claim.take() {
            self.notes.push(format!(
                "The server denied permission to loot the {}.",
                claim.name
            ));
        }
    }

    fn range_ok(&self, inv: &Inventory, c: &Container) -> bool {
        c.source == Source::Chest
            || (c.distance <= self.settings.range_max() && !inv.past_leash(c.place.as_ref()))
    }

    fn set_aside(&self, c: u32, now: Duration) -> bool {
        self.done.contains_key(&c) || self.cooling.get(&c).is_some_and(|t| now < *t)
    }

    /// Whether the packs let `c` be claimed.
    fn room_to_claim(&self, inv: &Inventory, c: &Container) -> bool {
        if !self.settings.stop_when_pack_full || inv.packs.is_empty() {
            return true;
        }
        let free = inv.free_slots();
        if self.own_death(c) || c.rare {
            free > 0
        } else {
            free > RESERVE
        }
    }

    /// Whether the packs keep every ordinary corpse waiting.
    pub(super) fn blocked_by_pack(&self, inv: &Inventory) -> bool {
        self.settings.stop_when_pack_full && inv.loot_full()
    }

    /// The corpse to claim next: an open chest, the character's own corpse, a rare corpse, then
    /// the nearest.
    pub(super) fn claimable<'a>(&self, inv: &'a Inventory, now: Duration) -> Option<&'a Container> {
        // The character's own corpse goes first: nothing else is claimed while its description,
        // asked for beside the turn, is on its way.
        if inv
            .containers
            .iter()
            .any(|c| self.own_death_pending(inv, c, now))
        {
            return None;
        }
        let wanted = || {
            inv.containers.iter().filter(move |c| {
                !self.set_aside(c.id, now)
                    && self.range_ok(inv, c)
                    && self.ours(c, now) == Ours::Yes
                    && self.room_to_claim(inv, c)
            })
        };
        wanted()
            .find(|c| c.source == Source::Chest)
            .or_else(|| wanted().find(|c| self.own_death(c)))
            .or_else(|| wanted().find(|c| c.rare))
            .or_else(|| wanted().next())
    }

    /// Whether `c` may be the character's own corpse, its description still to come.
    fn own_death_pending(&self, inv: &Inventory, c: &Container, now: Duration) -> bool {
        self.settings.own_corpse
            && c.source == Source::Mine
            && !c.described
            && self.range_ok(inv, c)
            && !self.set_aside(c.id, now)
            && self.descriptions.get(&c.id).is_none_or(|(n, asked)| {
                *n < DESCRIBE_TRIES || now.saturating_sub(*asked) < DESCRIBE_WAIT
            })
    }

    /// A corpse near whose description is to be asked for: each once, and again while whose it is
    /// still can't be told.
    pub(super) fn to_describe<'a>(
        &self,
        inv: &'a Inventory,
        now: Duration,
    ) -> Option<&'a Container> {
        inv.containers.iter().find(|c| {
            !matches!(c.source, Source::Chest | Source::Player)
                && !c.described
                && self.range_ok(inv, c)
                && !self.set_aside(c.id, now)
                && match self.descriptions.get(&c.id) {
                    None => true,
                    Some((n, asked)) => {
                        *n < DESCRIBE_TRIES
                            && now.saturating_sub(*asked) >= DESCRIBE_WAIT
                            && (self.ours(c, now) == Ours::Unknown || self.killer_awaited(c))
                    }
                }
        })
    }

    /// Whether `c` is claimed before its killer is known, and Loot From goes by the killer.
    fn killer_awaited(&self, c: &Container) -> bool {
        self.settings.loot_from != LootFrom::AllCorpses
            && self
                .claim
                .as_ref()
                .is_some_and(|k| k.id == c.id && !k.opened)
    }

    /// Whether a description asked for is still awaited and could make a corpse ours.
    pub(super) fn awaiting_description(&self, inv: &Inventory, now: Duration) -> bool {
        inv.containers.iter().any(|c| {
            self.range_ok(inv, c)
                && !self.set_aside(c.id, now)
                && self.ours(c, now) == Ours::Unknown
                && self
                    .descriptions
                    .get(&c.id)
                    .is_some_and(|(_, asked)| now.saturating_sub(*asked) < DESCRIBE_WAIT)
        })
    }

    /// The chest the chest looter just opened is looted ahead of a corpse not opened yet.
    pub(super) fn claim_run_chest(&mut self, inv: &Inventory) {
        if !(self.chest_keys.running() || self.nearby.running())
            || self.claim.as_ref().is_some_and(|c| c.opened)
        {
            return;
        }
        let chest = self
            .chest_keys
            .chest_id()
            .or_else(|| self.nearby.chest_id())
            .and_then(|id| inv.containers.iter().find(|c| c.id == id && c.open))
            .filter(|c| self.chest_done != Some(c.id));
        if let Some(chest) = chest {
            if self.claim.as_ref().map(|c| c.id) != Some(chest.id) {
                self.claim(chest);
            }
        }
    }

    pub(super) fn claim(&mut self, c: &Container) {
        let number = self.number(c.id);
        self.claim = Some(Claim::new(c.id, format!("{} (#{number})", c.name)));
    }

    /// Keep the claim honest: drop one that is gone, too far or turned out not ours, and switch
    /// to the character's own corpse when it comes into range.
    pub(super) fn check_claim(&mut self, inv: &Inventory, now: Duration) {
        // A pickup that has reached the pack counts, whatever has become of the corpse.
        let landed = self
            .claim
            .as_ref()
            .and_then(|c| c.taking.clone())
            .filter(|t| {
                inv.items
                    .get(&t.item)
                    .is_some_and(|i| inv.is_pack(i.container))
            });
        if let Some(taking) = landed {
            self.arrived(&taking, now);
        }
        let Some(claim) = &self.claim else {
            return;
        };
        let (id, opened) = (claim.id, claim.opened);
        let Some(c) = inv.containers.iter().find(|c| c.id == id) else {
            self.cooling.insert(id, now + GONE);
            self.claim = None;
            return;
        };
        let too_far = c.source != Source::Chest && {
            let max = self.settings.range_max();
            c.distance > (max * 1.5).max(max + 2.0 * 0.9144)
        };
        if too_far {
            self.cooling.insert(id, now + GONE);
            self.claim = None;
            return;
        }
        // A chest that shut was done with by whoever shut it.
        if c.source == Source::Chest {
            if !c.open {
                self.claim = None;
            }
            return;
        }
        if self.ours(c, now) == Ours::No {
            self.claim = None;
            return;
        }
        if !opened && !c.open && !self.own_death(c) {
            let own = inv
                .containers
                .iter()
                .find(|o| self.own_death(o) && self.range_ok(inv, o) && !self.set_aside(o.id, now));
            if let Some(own) = own {
                self.claim(own);
            }
        }
    }

    /// How long the claimed corpse is given.
    pub(super) fn time_for(&self, c: &Container) -> Duration {
        if c.source == Source::Chest {
            self.settings.corpse_timeout.max(CHEST_TIME)
        } else {
            self.settings.corpse_timeout
        }
    }

    /// The rares still on `c`.
    fn rares_on(inv: &Inventory, c: &Container) -> BTreeSet<u32> {
        c.items
            .iter()
            .copied()
            .filter(|i| inv.items.get(i).is_some_and(super::take::is_rare))
            .collect()
    }

    /// A rare would stay behind on `c`: set aside to be tried again, or given up with a line.
    fn rare_left(&mut self, c: u32, name: &str, rares: &BTreeSet<u32>, now: Duration) {
        let tries = self.rare_retries.entry(c).or_insert(0);
        *tries += 1;
        if *tries <= RARE_TRIES {
            for id in rares {
                self.left.remove(id);
            }
            self.cooling.insert(c, now + RARE_AGAIN);
        } else {
            self.done.insert(c, now);
            self.notes.push(format!(
                "A rare could not be taken from the {name}: take it by hand."
            ));
        }
    }

    /// Done with the claimed corpse: everything wanted is out of it.
    pub(super) fn complete(&mut self, inv: &Inventory, now: Duration) {
        let Some(claim) = self.claim.take() else {
            return;
        };
        self.done
            .retain(|_, at| now.saturating_sub(*at) < DONE_KEPT);
        if claim.used_at.is_some() || self.nearby.chest_id() == Some(claim.id) {
            self.to_close = Some(claim.id);
        }
        let name = claim.name;
        let said = match claim.taken {
            0 if claim.crowded => None,
            0 if claim.enough > 0 => Some(format!(
                "Nothing in the {name} was taken. You already have enough of {} in it.",
                match claim.enough {
                    1 => "1 item".to_owned(),
                    n => format!("{n} items"),
                }
            )),
            0 => Some(format!("Nothing in the {name} was wanted.")),
            1 => Some(format!("Took 1 item from the {name}.")),
            n => Some(format!("Took {n} items from the {name}.")),
        };
        let Some(c) = inv.containers.iter().find(|c| c.id == claim.id) else {
            self.notes.extend(said);
            return;
        };
        if c.source == Source::Chest {
            self.chest_done = Some(c.id);
            self.notes.extend(said);
            self.chest_keys
                .looted(tally(c.id, &claim.wanted, claim.taken));
            return;
        }
        if self.own_death(c) {
            self.finish_own(c, &name, claim.taken, now);
            return;
        }
        self.notes.extend(said);
        let rares = Self::rares_on(inv, c);
        if rares.is_empty() {
            self.done.insert(c.id, now);
        } else {
            self.rare_left(c.id, &name, &rares, now);
        }
    }

    fn finish_own(&mut self, c: &Container, name: &str, taken: u32, now: Duration) {
        if taken > 0 {
            self.notes.push(format!(
                "Recovered {taken} item{} from the {name}.",
                if taken == 1 { "" } else { "s" }
            ));
        }
        if c.items.is_empty() {
            self.done.insert(c.id, now);
            return;
        }
        let rounds = self.own_rounds.entry(c.id).or_insert(0);
        *rounds += 1;
        if *rounds < OWN_ROUNDS {
            for id in &c.items {
                self.left.remove(id);
            }
            self.cooling.insert(c.id, now + OWN_AGAIN);
        } else {
            self.done.insert(c.id, now);
            self.notes.push(format!(
                "{} items are still on the {name}: take them by hand.",
                c.items.len()
            ));
        }
    }

    /// No room to recover the character's own corpse for now.
    pub(super) fn own_waits_for_room(&mut self, now: Duration) {
        if let Some(claim) = self.claim.take() {
            self.cooling.insert(claim.id, now + OWN_NO_ROOM);
            self.notes.push(format!(
                "A free pack slot is required to retrieve items from the {}. Retrying in one minute.",
                claim.name
            ));
        }
    }

    /// Leave the claimed corpse for good: the way to it set off a trap, which goes off again on
    /// every walk there.
    pub(super) fn leave_trapped(&mut self, what: &str, now: Duration) {
        let Some(claim) = self.claim.take() else {
            return;
        };
        self.done.insert(claim.id, now);
        self.notes.push(format!(
            "Skipped the {} after triggering the {what} on approach.",
            claim.name
        ));
    }

    /// Give the claimed corpse up for now, or for good.
    pub(super) fn abandon(&mut self, inv: &Inventory, why: &str, now: Duration) {
        let Some(claim) = self.claim.take() else {
            return;
        };
        let (id, name) = (claim.id, claim.name);
        // Kept from a trap, nothing was sent, so the server is not stuck.
        if !claim.opened && why != super::BY_A_TRAP {
            self.wedged += 1;
            if self.wedged >= WEDGED {
                self.wedged = 0;
                self.halt_until = now + WEDGED_PAUSE;
            }
        }
        let c = inv.containers.iter().find(|c| c.id == id);
        if let Some(c) = c.filter(|c| c.source == Source::Chest) {
            self.chest_done = Some(c.id);
            self.chest_keys
                .looted(tally(c.id, &claim.wanted, claim.taken));
            self.notes
                .push(format!("The {name} was given up because {why}."));
            return;
        }
        let tries = self.abandons.entry(id).or_insert(0);
        *tries += 1;
        let tries = *tries;
        if c.is_some_and(|c| self.own_death(c)) {
            if tries < OWN_ABANDONS {
                self.cooling.insert(id, now + NEVER_OPENED);
                self.notes.push(format!(
                    "Recovery of the {name} failed because {why}. Retrying shortly."
                ));
            } else {
                self.done.insert(id, now);
                self.notes.push(format!(
                    "The {name} was given up because {why}: recover it by hand."
                ));
            }
            return;
        }
        let rares = c.map(|c| Self::rares_on(inv, c)).unwrap_or_default();
        if claim.opened && !rares.is_empty() {
            self.rare_left(id, &name, &rares, now);
        } else if claim.opened || tries >= ABANDONS {
            self.done.insert(id, now);
            if !claim.opened && c.is_some_and(|c| c.rare) {
                self.notes.push(format!(
                    "The {name}, which holds a rare, could not be opened because {why}: open it by hand."
                ));
            } else {
                self.notes
                    .push(format!("The {name} was left because {why}."));
            }
        } else {
            self.cooling.insert(id, now + NEVER_OPENED);
            self.notes.push(format!(
                "Looting the {name} failed because {why}. Retrying in 30 seconds."
            ));
        }
    }
}
