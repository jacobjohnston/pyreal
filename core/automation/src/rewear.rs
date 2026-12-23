//! After a death, the armor and jewelry worn before it go back on once they are back in the packs.
//!
//! It remembers what was worn when the character died, whoever takes it back from the corpse: the
//! corpse run, Auto-Loot or the player. Weapons, shields and ammunition are Auto-Combat's.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature, LogCat};

use crate::action::{Action, ActionKind};
use crate::activity::{Activity, After, Answer, Priority, Step, View, Want};
use crate::away::{AwayHandle, Recovering, RECOVERY};
use crate::clock::Budget;
use crate::command::Command;
use crate::inventory::{Inventory, Thing};

/// The equip slots of weapons, shields, ammunition and what is held.
const HANDS: u32 = 0x03F0_0000;
/// How long after it was last seen worn an item counts as worn at the death.
const WORN_WITHIN: Duration = Duration::from_secs(5);
/// How long after the death the packs are looked at.
const SETTLE: Duration = Duration::from_secs(5);
/// Nothing more came back for this long: the rest of the corpse is not on its way.
const QUIET: Duration = Duration::from_millis(1500);
/// How long a fight that hits the character is waited for, and the time between two items in one
/// that goes on.
const FIGHT_FIRST: Duration = Duration::from_secs(30);
const IN_A_FIGHT: Duration = Duration::from_secs(3);
/// Refusals of an item before it stays in the pack, answers that say nothing of the item, and the
/// time between two tries.
const TRIES: u32 = 2;
const SOFT_TRIES: u32 = 6;
const AGAIN: Duration = Duration::from_secs(2);
/// How long the client is waited for to be ready to move an item.
const READY_WITHIN: Duration = Duration::from_secs(5);

/// An item worn, and when it was last seen so.
#[derive(Debug, Clone)]
struct Seen {
    slots: u32,
    name: String,
    at: Duration,
}

/// An item worn at a death and not worn again yet.
#[derive(Debug, Clone)]
struct Owed {
    id: u32,
    slots: u32,
    name: String,
    refused: u32,
    unheard: u32,
}

/// Puts the armor and jewelry worn before a death back on.
#[derive(Debug)]
pub struct Rewear {
    away: AwayHandle,
    feature: BotFeature,
    /// The character it remembers for: its id and name.
    me: Option<(u32, String)>,
    worn: BTreeMap<u32, Seen>,
    deaths: Option<u32>,
    died: Duration,
    owed: Vec<Owed>,
    /// Those of `owed` in the packs now, and when the last of them came.
    back: Vec<u32>,
    came: Duration,
    /// Since when a fight that hits the character has kept them off.
    fight: Option<Duration>,
    calm: bool,
    now: Duration,
    again: Duration,
    ready_since: Option<Duration>,
    sent: Option<u32>,
    put_on: u32,
    notes: Vec<String>,
}

impl Rewear {
    #[must_use]
    pub fn new(away: AwayHandle) -> Self {
        Self {
            away,
            feature: BotFeature::Combat,
            me: None,
            worn: BTreeMap::new(),
            deaths: None,
            died: Duration::ZERO,
            owed: Vec::new(),
            back: Vec::new(),
            came: Duration::ZERO,
            fight: None,
            calm: true,
            now: Duration::ZERO,
            again: Duration::ZERO,
            ready_since: None,
            sent: None,
            put_on: 0,
            notes: Vec::new(),
        }
    }

    fn forget(&mut self) {
        self.owed.clear();
        self.back.clear();
        self.fight = None;
        self.sent = None;
        self.put_on = 0;
        self.away.set_dressing(false);
    }

    /// What is worn now is remembered; what was taken off is not.
    fn note_worn(&mut self, inv: &Inventory, now: Duration) {
        for t in inv.items.values() {
            if t.worn && t.extra.slots & !HANDS != 0 {
                let seen = Seen {
                    slots: t.extra.slots,
                    name: t.name.clone(),
                    at: now,
                };
                self.worn.insert(t.id, seen);
            } else if !t.worn && inv.is_pack(t.container) {
                self.worn.remove(&t.id);
            }
        }
        self.worn
            .retain(|_, s| now.saturating_sub(s.at) < WORN_WITHIN);
    }

    /// What was worn at this death is owed; of an earlier one, what goes in other slots still is.
    fn died(&mut self, now: Duration) {
        self.died = now;
        let mut owed: Vec<Owed> = std::mem::take(&mut self.worn)
            .into_iter()
            .map(|(id, s)| Owed {
                id,
                slots: s.slots,
                name: s.name,
                refused: 0,
                unheard: 0,
            })
            .collect();
        let taken: Vec<(u32, u32)> = owed.iter().map(|o| (o.id, o.slots)).collect();
        let earlier = std::mem::take(&mut self.owed);
        owed.extend(earlier.into_iter().filter(|e| {
            let worn = taken.iter().fold(0, |m, (_, s)| m | s);
            taken.iter().all(|(id, _)| *id != e.id) && e.slots & worn == 0
        }));
        // What goes under goes on first.
        owed.sort_by_key(|o| (o.slots.trailing_zeros(), o.id));
        self.owed = owed;
        self.back.clear();
        self.fight = None;
        self.sent = None;
        self.put_on = 0;
    }

    /// Which of the items owed are in the packs, with what is worn again or replaced left out.
    fn look(&mut self, inv: &Inventory, now: Duration) {
        let worn = inv
            .items
            .values()
            .filter(|t| t.worn)
            .fold(0, |m, t| m | t.extra.slots);
        let in_pack = |t: &Thing| !t.worn && inv.is_pack(t.container);
        self.owed.retain(|o| match inv.items.get(&o.id) {
            Some(t) if t.worn => false,
            Some(t) if in_pack(t) => o.slots & worn == 0,
            _ => true,
        });
        let back: Vec<u32> = self
            .owed
            .iter()
            .map(|o| o.id)
            .filter(|id| inv.items.get(id).is_some_and(in_pack) && !inv.held.contains(id))
            .collect();
        if back.iter().any(|id| !self.back.contains(id)) {
            self.came = now;
        }
        self.back = back;
    }

    /// It goes before the rest now: all that comes back is back and nothing hits the character, or
    /// the fight has kept it waiting long enough.
    fn first(&self) -> bool {
        if self.back.is_empty() || self.now < self.again {
            return false;
        }
        if !self.calm {
            return self
                .fight
                .is_some_and(|t| self.now.saturating_sub(t) >= FIGHT_FIRST);
        }
        let done = matches!(
            self.away.recovering(),
            Recovering::Back { .. } | Recovering::Return { .. }
        );
        done || self.now.saturating_sub(self.came) >= QUIET
    }

    fn give_up(&mut self, id: u32) {
        if let Some(i) = self.owed.iter().position(|o| o.id == id) {
            let o = self.owed.remove(i);
            self.notes.push(format!(
                "The {} worn before the death would not go back on, so it stays in the pack.",
                o.name
            ));
        }
        self.back.retain(|b| *b != id);
    }

    fn said(&mut self) {
        let n = std::mem::take(&mut self.put_on);
        match n {
            0 => {}
            1 => self
                .notes
                .push("Put on again 1 item worn before the death.".into()),
            n => self
                .notes
                .push(format!("Put on again {n} items worn before the death.")),
        }
    }
}

impl<C: From<Command>> Activity<C> for Rewear {
    fn log_cat(&self) -> LogCat {
        LogCat::Looting
    }

    fn id(&self) -> &str {
        "rewear"
    }

    fn name(&self) -> &str {
        RECOVERY
    }

    /// With the vitals once it goes first, before the buffs and the way back; else after the fight
    /// and the corpse.
    fn priority(&self) -> Priority {
        if self.first() {
            Priority::Vitals
        } else {
            Priority::Loot
        }
    }

    fn class(&self) -> Priority {
        Priority::Loot
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(self.feature)
    }

    fn follow(&mut self, running: &dyn Fn(BotFeature) -> bool) {
        let on = [
            BotFeature::Combat,
            BotFeature::CombatUnattended,
            BotFeature::Loot,
        ];
        if let Some(f) = on.into_iter().find(|f| running(*f)) {
            self.feature = f;
        }
    }

    fn see(&mut self, view: &View<'_>) {
        let (w, now) = (view.world, view.now);
        self.now = now;
        let (Some(c), Some(inv)) = (w.character.as_deref(), w.inventory.as_deref()) else {
            return;
        };
        if self
            .me
            .as_ref()
            .is_none_or(|(id, name)| *id != c.id || *name != c.name)
        {
            self.me = Some((c.id, c.name.clone()));
            self.worn.clear();
            self.deaths = None;
            self.forget();
        }
        if self.deaths.replace(w.deaths).is_some_and(|d| w.deaths > d) {
            self.died(now);
        }
        // A pause ends it: what goes on after is the player's to say.
        if !w.run_going {
            self.forget();
        }
        let alive = c.health.0 > 0;
        if alive {
            self.note_worn(inv, now);
        }
        let settled = alive && now.saturating_sub(self.died) >= SETTLE;
        if self.owed.is_empty() || !settled || self.away.recovering() == Recovering::Dead {
            self.back.clear();
        } else {
            self.look(inv, now);
        }
        self.calm = !(w.threat.pressing() || w.threat.struck());
        self.fight = match (self.back.is_empty(), self.calm) {
            (false, false) => self.fight.or(Some(now)),
            _ => None,
        };
        if self.back.is_empty() {
            self.said();
        }
        self.away.set_dressing(!self.back.is_empty());
    }

    fn want(&mut self, _: &View<'_>) -> Option<Want> {
        let corpse = matches!(self.away.recovering(), Recovering::Corpse(_));
        (!self.back.is_empty() && !corpse)
            .then(|| Want::because("Putting on what was worn before the death."))
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let now = view.now;
        let ready = view.world.inventory.as_deref().is_some_and(|i| i.ready);
        let waited = now.saturating_sub(*self.ready_since.get_or_insert(now));
        if now < self.again || (!ready && waited < READY_WITHIN) {
            return Step::Working;
        }
        let first = self.owed.iter().find(|o| self.back.contains(&o.id));
        let Some((id, slots, name)) = first.map(|o| (o.id, o.slots, o.name.clone())) else {
            return Step::Working;
        };
        self.ready_since = None;
        self.sent = Some(id);
        let domain = if self.feature == BotFeature::Loot {
            AutoDomain::Loot
        } else {
            AutoDomain::Combat
        };
        Step::Act(
            Action::command(
                ActionKind::Use,
                Some(domain),
                C::from(Command::Wear { item: id, slots }),
                format!("putting the {name} back on"),
            )
            .yielding(),
        )
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let Some(id) = self.sent.take() else {
            return After::More;
        };
        self.again = view.now
            + if self.calm {
                Duration::ZERO
            } else {
                IN_A_FIGHT
            };
        if matches!(answer, Answer::Done) {
            self.owed.retain(|o| o.id != id);
            self.back.retain(|b| *b != id);
            self.put_on += 1;
            return After::More;
        }
        if matches!(answer, Answer::Refused(_)) {
            // The others would be refused as well.
            self.forget();
            return After::More;
        }
        self.again = self.again.max(view.now + AGAIN);
        if answer.gave_way() {
            return After::More;
        }
        let Some(o) = self.owed.iter_mut().find(|o| o.id == id) else {
            return After::More;
        };
        if answer.is_soft() {
            o.unheard += 1;
        } else {
            o.refused += 1;
        }
        if o.refused >= TRIES || o.unheard >= SOFT_TRIES {
            self.give_up(id);
        }
        After::More
    }

    fn reset(&mut self) {
        self.sent = None;
        self.ready_since = None;
    }

    fn switched_off(&mut self) {
        self.worn.clear();
        self.deaths = None;
        self.forget();
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }
}
