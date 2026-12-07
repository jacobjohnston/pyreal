//! Combat pets, as RynthAi's summoner does (`PetManager.cs`, `PetChoice.cs`): with Summoning
//! trained, and monsters near, an essence is used to summon a pet when none of the character's
//! is out; an empty one is first refilled from an Encapsulated Spirit. The essence of the element
//! the monster fought is weakest to (or its rule's, or the settings') goes first. Every essence
//! shares the game's 45 second summon cooldown, so after a summon none is used until it is over.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::combat::DamageType;
use pyreal_plugin_api::AutoDomain;

use super::{act, Field, Monster, MonsterRule, Sent, State};
use crate::action::ActionKind;
use crate::activity::Step;
use crate::character::Character;
use crate::command::Command;
use crate::weakness::choose;

/// The game's Summoning skill.
pub const SUMMONING: u32 = 54;
/// The game's summon cooldown, which every essence shares.
const COOLDOWN: Duration = Duration::from_secs(45);
/// After a summon a pet is taken to be out this long, until it shows.
const ASSUME_OUT: Duration = Duration::from_secs(10);
/// An empty essence with nothing to refill it is passed over this long.
const EMPTY_REST: Duration = Duration::from_secs(15);
/// After a refill an essence's read of no charges is not believed this long: the read lags.
const REFILL_TRUST: Duration = Duration::from_secs(30);

/// A pet essence the character carries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetDevice {
    pub id: u32,
    pub name: String,
    /// Its charges (the game's Structure), where known.
    pub charges: Option<u32>,
    /// It summons a combat pet: it asks for Summoning, or holds charges. A passive (cosmetic)
    /// pet's essence does neither, and is never used here.
    pub combat: bool,
    /// The element its pet deals, where its effects or its name tell.
    pub element: Option<DamageType>,
}

/// The summoner's state.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Summons {
    /// No essence is used before this: the shared cooldown of the last summon.
    cooldown_until: Duration,
    /// A pet is taken to be out until then, and whether it has shown since.
    assume_until: Duration,
    seen: bool,
    /// Essences passed over until then, by id.
    parked: BTreeMap<u32, Duration>,
    /// Essences just refilled, by id: their read of no charges is not believed until then.
    refilled: BTreeMap<u32, Duration>,
}

/// The element a pet for `m` is chosen by, as RynthAi's Auto: the monster's own rule's pet
/// damage, the settings' pet element, the rule for anything else's, then the element the
/// weakness table says it takes most from, of those the essences deal.
fn element_for(
    s: &State,
    m: &Monster,
    own: &MonsterRule,
    have: &[DamageType],
) -> Option<DamageType> {
    let fits = |e: &Option<DamageType>| e.filter(|e| have.contains(e));
    fits(&own.pet_damage.filter(|_| !own.is_default()))
        .or_else(|| fits(&s.settings.pet_element))
        .or_else(|| fits(&s.settings.rules.default_rule().pet_damage))
        .or_else(|| {
            choose::best_type(have, &|t| s.table.share(m, t), &choose::fixed_order(false))
                .map(|p| p.damage)
        })
}

impl State {
    /// The essences summoned from, in the order they are tried for `m`.
    fn essences<'f>(&self, field: &'f Field, m: &Monster) -> Vec<&'f super::PetDevice> {
        let named = &self.settings.pets;
        let mut list: Vec<&super::PetDevice> = if named.iter().all(|n| n.trim().is_empty()) {
            field.pets.iter().filter(|p| p.combat).collect()
        } else {
            named
                .iter()
                .flat_map(|n| {
                    field
                        .pets
                        .iter()
                        .filter(move |p| p.name.eq_ignore_ascii_case(n.trim()))
                })
                .collect()
        };
        list.dedup_by_key(|p| p.id);
        let have: Vec<DamageType> = list.iter().filter_map(|p| p.element).collect();
        let own = self.settings.rules.rule_of(m, &self.matching);
        if let Some(e) = element_for(self, m, own, &have) {
            list.sort_by_key(|p| p.element != Some(e));
        }
        list
    }

    /// Whether a pet would be summoned now: the summoner's checks before an essence is picked.
    fn summon_wanted(&mut self, field: &Field, c: Option<&Character>, now: Duration) -> bool {
        if !self.settings.summon || c.is_none_or(|c| !c.skill(SUMMONING).trained) {
            return false;
        }
        let s = &mut self.summons;
        s.parked.retain(|_, until| now < *until);
        s.refilled.retain(|_, until| now < *until);
        if !field.pets_out.is_empty() {
            if now < s.assume_until {
                s.seen = true;
            }
            return false;
        }
        // A pet summoned but not shown yet; one that came and went is gone.
        if now < s.assume_until && !s.seen {
            return false;
        }
        if now < s.cooldown_until {
            return false;
        }
        let range = self.settings.pet_range.max(1.0);
        let need = self.settings.pet_monsters.max(1);
        let near = field
            .monsters
            .iter()
            .filter(|o| {
                o.distance <= range
                    && self.free(o)
                    && !self.settings.rules.rule_of(o, &self.matching).ignores()
            })
            .count();
        u32::try_from(near).unwrap_or(u32::MAX) >= need
    }

    /// The summon or refill due now while `m` is fought, as the command and what it says.
    fn summon_due(
        &mut self,
        field: &Field,
        m: &Monster,
        c: Option<&Character>,
        now: Duration,
    ) -> Option<(Command, Sent, String)> {
        if !self.summon_wanted(field, c, now) {
            return None;
        }
        let order: Vec<super::PetDevice> = self.essences(field, m).into_iter().cloned().collect();
        if order.is_empty() {
            self.note("Summon Pets is on, but no combat pet essence is carried.".into());
            return None;
        }
        for p in order {
            if self.summons.parked.contains_key(&p.id) {
                continue;
            }
            let empty = p.charges == Some(0) && !self.summons.refilled.contains_key(&p.id);
            if !empty {
                return Some((
                    Command::Use(p.id),
                    Sent::Summon(p.id),
                    format!("Summoning a pet from the {}.", p.name),
                ));
            }
            if let Some(spirit) = field.spirits.first().filter(|_| self.settings.pet_refill) {
                return Some((
                    Command::UseOn {
                        item: *spirit,
                        target: p.id,
                    },
                    Sent::Refill(p.id),
                    format!("Refilling the {} with an Encapsulated Spirit.", p.name),
                ));
            }
            self.summons.parked.insert(p.id, now + EMPTY_REST);
        }
        None
    }

    /// The answer to a summon or a refill.
    pub(super) fn summon_answered(&mut self, sent: &Sent, done: bool, now: Duration) {
        match sent {
            Sent::Summon(id) => {
                // The game starts the essence's cooldown with the use, landed or not.
                self.summons.parked.insert(*id, now + COOLDOWN);
                if done {
                    self.summons.cooldown_until = now + COOLDOWN;
                    self.summons.assume_until = now + ASSUME_OUT;
                    self.summons.seen = false;
                }
            }
            Sent::Refill(id) if done => {
                self.summons.refilled.insert(*id, now + REFILL_TRUST);
            }
            Sent::Refill(id) => {
                self.summons.parked.insert(*id, now + EMPTY_REST);
            }
            _ => {}
        }
    }
}

/// The summoner's step while `m` is fought: the use of an essence or a spirit, when one is due.
pub(super) fn step<C: From<Command>>(
    s: &mut State,
    field: &Field,
    m: &Monster,
    c: Option<&Character>,
    now: Duration,
) -> Option<Step<C>> {
    if c.is_some_and(|c| !c.items_ready) {
        return None;
    }
    let (cmd, sent, line) = s.summon_due(field, m, c, now)?;
    let what = line.trim_end_matches('.').to_lowercase();
    s.say(line, false);
    s.sent = Some(sent);
    Some(Step::Act(
        act(ActionKind::Use, AutoDomain::Combat, cmd, &what).yielding(),
    ))
}
