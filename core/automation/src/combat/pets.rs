//! Combat pets, as RynthAi's summoner does (`PetManager.cs`). With Summon Pets on, Summoning
//! trained and enough monsters near, an essence from the Items list is used to bring out a pet
//! when none of the character's holds the pet slot. An empty one is first refilled from an
//! Encapsulated Spirit. A summon is believed only when its essence spends a charge or a new pet
//! shows within eight seconds, because the server answers a refused use the same as one that
//! worked. Every essence shares the game's 45 second summon cooldown, and the server's lines about
//! summons and refills steer what is tried next. It runs beside the fight from Auto-Combat's work
//! beside the turn, as RynthAi's heartbeat runs it ahead of the fight, so it never takes the turn.

mod care;
mod choice;
mod device;
pub mod stats;

pub use care::{
    is_pet_name, looks_like_cosmetic_pet, looks_like_heal_pet, PetCare, PetEntry, PetPress,
    PetRole, PetsNow, COSMETIC_AGAIN, HEAL_BELOW,
};
pub use choice::{order, Choice};
pub use device::SUMMONING;
pub use device::{is_essence_name, PetDevice, PetKind, PetLine, PetOut, PetPick, PetSigns};

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::RangeInclusive;
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{Arm, Field, Monster, SightRules, State};
use crate::action::{Action, ActionKind};
use crate::activity::Answer;
use crate::character::Character;
use crate::command::Command;
use crate::world::Observation;

/// How far monsters are counted for a summon, metres, as RynthAi keeps its Pet Range.
pub const PET_RANGE: RangeInclusive<f32> = 1.0..=50.0;
/// How many monsters a summon waits for, as RynthAi keeps Pet Min Monsters.
pub const PET_MONSTERS: RangeInclusive<u32> = 1..=20;

/// The summoner thinks at most this often.
const THINK: Duration = Duration::from_secs(1);
/// A summon or a refill with no sign of it in this long did not work.
const ANSWER_FOR: Duration = Duration::from_secs(8);
/// After a summon lands its pet is taken to be out this long, until it shows.
const ASSUME_OUT: Duration = Duration::from_secs(10);
/// The game's summon cooldown, which nearly every essence shares, and each essence's own.
const COOLDOWN: Duration = Duration::from_secs(45);
/// A refill that had no answer is not tried again for this long.
const REFILL_FAILED_REST: Duration = Duration::from_secs(30);
/// An empty essence with nothing to refill it is passed over this long.
const EMPTY_REST: Duration = Duration::from_secs(15);
/// After the server calls an essence full, its read of no charges is not believed this long.
const FULL_TRUST: Duration = Duration::from_secs(30 * 60);
/// Two refills of one essence within this long that still read empty...
const REFILL_WINDOW: Duration = Duration::from_secs(120);
const REFILLS_IN_WINDOW: u32 = 2;
/// ...rest it this long, as more would only spend spirits.
const REFILL_LOOP_REST: Duration = Duration::from_secs(300);
/// The client not ready for an item use this long is stuck, and the summoner goes on without it.
const STUCK_AFTER: Duration = Duration::from_secs(4);
/// A summon refused as used too recently is tried again with the same essence after this.
const TOO_RECENTLY_AGAIN: Duration = Duration::from_secs(5);
/// An essence the server asked more Summoning for is tried again after this, or once the skill rises.
const TOO_HIGH_AGAIN: Duration = Duration::from_secs(10 * 60);
/// An essence not appraised yet waits this long for its appraisal, once.
const APPRAISAL_WAIT: Duration = Duration::from_secs(3);
/// After a summon lands its essence is judged again this long, as its appraisal may still come.
const LANDED_CHECK: Duration = Duration::from_secs(15);
/// Summons from an item with no charge count that bring no pet before it is skipped.
const EMPTY_SUMMONS_MOST: u32 = 2;
/// The debuff pass holds the summon at most this long.
const PASS_FOR: Duration = Duration::from_secs(30);
/// With no monster in range this long the fight is over and the next one starts a new pass.
const FIGHT_OVER: Duration = Duration::from_secs(3);
/// The most ids kept in each of the summoner's sets before it is cleared.
const KEPT: usize = 64;

/// What the summoner has under way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Doing {
    #[default]
    Idle,
    Summoning,
    Refilling,
}

/// The summoner's state.
#[derive(Debug, Clone, Default)]
pub(super) struct Summoner {
    doing: Doing,
    /// The essence of the summon or refill under way, its name, and the spirit used.
    device: u32,
    device_name: String,
    spirit: u32,
    /// The essence's charges read just before the summon, `None` where they could not be read.
    pre: Option<u32>,
    issued: Duration,
    last_think: Option<Duration>,
    /// A pet is taken to be out until then, and whether one has shown since.
    assume_until: Duration,
    seen: bool,
    /// Essences passed over until then, by id.
    parked: BTreeMap<u32, Duration>,
    /// The summon cooldown every essence shares runs until then, and the wait last said.
    shared_until: Duration,
    shared_said: Duration,
    /// Essences the server called full, and until when their read of no charges is not believed.
    said_full: BTreeMap<u32, Duration>,
    /// Refills of each essence since the window opened, and when it opened.
    refills: BTreeMap<u32, (u32, Duration)>,
    /// The client not ready for an item use since then, and whether that was taken as stuck.
    gate_closed: Option<Duration>,
    gate_stuck: bool,
    /// Pets out at the last death or portal, which stay behind.
    left_behind: BTreeSet<u32>,
    /// Pets not counted as out, each said once.
    ignored_said: BTreeSet<u32>,
    /// Each essence's last read of charges above none.
    last_charges: BTreeMap<u32, u32>,
    /// Essences the server itself called empty.
    said_empty: BTreeSet<u32>,
    /// Essences that ask for more than the character has, by name: its Summoning then, and until
    /// when.
    too_high: BTreeMap<String, (u32, Duration)>,
    /// Pets that hold the slot. They came from the summoner's own summon, or were out when the
    /// server said a pet is already active.
    slot_pets: BTreeSet<u32>,
    /// The pets out when the last summon went, which are not its pet, and until when a new pet
    /// counts as that summon's.
    out_at_summon: BTreeSet<u32>,
    claim_until: Duration,
    /// Pets out that hold nothing, each said once.
    others_said: BTreeSet<u32>,
    /// Essences that are no combat pet essence, each said once, and those learned so.
    not_combat_said: BTreeSet<u32>,
    learned_not_combat: BTreeSet<u32>,
    /// Essences whose appraisal was asked for, and when, and those still to ask for.
    asked: BTreeMap<u32, Duration>,
    to_appraise: VecDeque<u32>,
    /// The essence a summon just landed from, judged again until then.
    landed: Option<(u32, Duration)>,
    /// Pets out of an essence that is no combat pet essence, which hold nothing.
    passive_pets: BTreeSet<u32>,
    /// Listed names skipped for the session, lower case, and the summons from each that brought
    /// nothing.
    unusable: BTreeSet<String>,
    empty_summons: BTreeMap<String, u32>,
    /// The monster and the reason of the last element choice said.
    choice_said: Option<(u32, String)>,
    /// The deaths and portal space at the last tick.
    deaths: Option<u32>,
    in_portal: bool,
    /// Since when the debuff pass holds the summon, whether that is spent for this fight and said,
    /// and the last time a monster was in range.
    pass_since: Option<Duration>,
    pass_spent: bool,
    pass_said: bool,
    in_range_at: Option<Duration>,
    /// A pet holds the slot now.
    pub(super) pet_out: bool,
    /// Monsters struck while a pet was out, whose kills teach no health.
    pub(super) fought_with_pet: BTreeSet<u32>,
    /// The work beside the turn last sent was the summoner's.
    pub(super) sent: bool,
    /// The healing and cosmetic pets and the Pets tab's presses.
    pub(super) care: care::Care,
}

impl Summoner {
    /// Treat a pet as out until `now + d`, as it may not show yet.
    fn assume(&mut self, now: Duration, d: Duration) {
        self.assume_until = now + d;
        self.seen = false;
    }

    fn go_idle(&mut self) {
        self.doing = Doing::Idle;
        self.issued = Duration::ZERO;
        self.pre = None;
    }

    fn reset(&mut self) {
        self.go_idle();
        self.device = 0;
        self.device_name.clear();
        self.spirit = 0;
    }

    fn server_said_full(&mut self, id: u32, now: Duration) -> bool {
        match self.said_full.get(&id) {
            Some(until) if now < *until => true,
            Some(_) => {
                self.said_full.remove(&id);
                false
            }
            None => false,
        }
    }

    fn count_refill(&mut self, id: u32, now: Duration) {
        let r = self.refills.entry(id).or_insert((0, now));
        if r.0 > 0 && now.saturating_sub(r.1) < REFILL_WINDOW {
            r.0 += 1;
        } else {
            *r = (1, now);
        }
    }

    /// The essence's appraisal, asked for beside the turn.
    fn appraise(&mut self, id: u32) {
        if !self.to_appraise.contains(&id) {
            self.to_appraise.push_back(id);
        }
    }

    /// Whether a summon or a refill may go. The client is ready for an item use, or stuck not ready.
    const fn open(&self, ready: bool) -> bool {
        self.gate_stuck || ready
    }
}

/// Keeps `set` small by clearing it once it holds more than [`KEPT`].
fn capped<T: Ord>(set: &mut BTreeSet<T>) -> &mut BTreeSet<T> {
    if set.len() > KEPT {
        set.clear();
    }
    set
}

/// Whether `pet` is named for `essence`, by the part before " Essence" (or " Essense"). That is "Fire Moar" of
/// "Fire Moar Essence (50)", or a whole word of it the server named the pet by alone, as
/// "`<name>`'s Golem" of "Sandstone Golem Essence".
fn named_for(pet: &str, essence: &str) -> bool {
    let base = device::essence_base(essence).to_ascii_lowercase();
    let base = base.as_str();
    let pet = pet.to_ascii_lowercase();
    if base.len() >= 3 && pet.contains(base) {
        return true;
    }
    let own = pet
        .find("'s ")
        .map_or(pet.as_str(), |k| &pet[k + 3..])
        .trim();
    own.len() >= 3 && format!(" {base} ").contains(&format!(" {own} "))
}

const fn seconds(d: Duration) -> u64 {
    d.as_secs()
}

impl State {
    /// A pet holds the slot now, for the kills that should teach no health.
    pub(super) const fn pet_out(&self) -> bool {
        self.summons.pet_out
    }

    /// The next essence to appraise beside the turn.
    pub(super) fn pet_appraisal(&mut self) -> Option<u32> {
        self.summons.to_appraise.pop_front()
    }

    fn pet_detail(&mut self, line: String) {
        self.details.push(line);
    }

    fn device_name(field: &Field, id: u32) -> String {
        field
            .pets
            .iter()
            .find(|p| p.id == id)
            .map_or_else(|| "essence".to_owned(), |p| p.name.clone())
    }

    fn charges_of(field: &Field, id: u32) -> Option<u32> {
        field
            .pets
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.charges)
    }

    /// Reads the server's lines, a death or a portal each tick, and whether the summon or refill
    /// under way has landed or run out of time.
    pub(super) fn pets_see(&mut self, w: &Observation, now: Duration) {
        let Some(field) = w.field.clone() else {
            return;
        };
        if !self.settings.summon {
            self.summons.reset();
            self.summons.pet_out = false;
            return;
        }
        let died = self.summons.deaths.is_some_and(|d| w.deaths > d);
        self.summons.deaths = Some(w.deaths);
        let portal = w.portal_space && !self.summons.in_portal;
        self.summons.in_portal = w.portal_space;
        if died {
            self.forget_pets_out(&field, "death", now);
        }
        if portal {
            self.forget_pets_out(&field, "trip through portal space", now);
        }
        let skill = w
            .character
            .as_deref()
            .map_or(0, |c| c.skill(SUMMONING).current);
        for line in &w.pet_lines {
            if *line == PetLine::TooHigh && self.summons.doing == Doing::Summoning {
                self.essence_too_high(skill, now);
            } else {
                self.pet_line(line, &field, now);
            }
        }
        if let Some(c) = w.character.as_deref() {
            self.watch_gate(c.items_ready, now);
        }
        match self.summons.doing {
            Doing::Summoning => {
                if self.summon_landed(&field) || self.pet_active(&field, now) {
                    self.landed(&field, now);
                }
            }
            Doing::Refilling => {
                let s = &self.summons;
                let spent = s.spirit != 0 && !field.spirits.contains(&s.spirit);
                let before = s.pre.unwrap_or(0);
                if spent || Self::charges_of(&field, s.device).is_some_and(|n| n > before) {
                    let (id, line) = (s.device, format!("The {} is refilled.", s.device_name));
                    self.pet_detail(line);
                    self.summons.said_empty.remove(&id);
                    self.summons.appraise(id);
                    self.summons.go_idle();
                }
            }
            Doing::Idle => {}
        }
        self.check_landed(&field, now);
        if self.summons.doing != Doing::Idle && now.saturating_sub(self.summons.issued) > ANSWER_FOR
        {
            self.pet_timed_out(&field, now);
        }
        let out = self.pet_active(&field, now);
        self.summons.pet_out = out;
    }

    /// The summon under way spent a charge.
    fn summon_landed(&self, field: &Field) -> bool {
        let s = &self.summons;
        s.pre
            .is_some_and(|pre| Self::charges_of(field, s.device).is_some_and(|n| n < pre))
    }

    /// The summon landed. Every essence waits the shared cooldown, its pet is taken to be out
    /// until it shows, and its essence is judged again.
    fn landed(&mut self, field: &Field, now: Duration) {
        let s = &mut self.summons;
        s.shared_until = s.issued + COOLDOWN;
        s.assume(now, ASSUME_OUT);
        s.landed = Some((s.device, now + LANDED_CHECK));
        s.empty_summons.remove(&s.device_name.to_ascii_lowercase());
        let unknown = field
            .pets
            .iter()
            .find(|p| p.id == s.device)
            .is_some_and(|p| p.kind == PetKind::Unknown);
        if unknown {
            let id = s.device;
            s.appraise(id);
        }
        s.go_idle();
    }

    /// No sign of the summon or the refill in time.
    fn pet_timed_out(&mut self, field: &Field, now: Duration) {
        let summoning = self.summons.doing == Doing::Summoning;
        let confirmed = summoning && (self.summon_landed(field) || self.pet_active(field, now));
        let name = self.summons.device_name.clone();
        let line = if !summoning {
            format!(
                "The refill of the {name} had no answer in {} seconds, so the essence waits {} \
                 seconds.",
                seconds(ANSWER_FOR),
                seconds(REFILL_FAILED_REST)
            )
        } else if confirmed {
            format!("The summon from the {name} landed late.")
        } else {
            format!(
                "The summon from the {name} brought no pet and spent no charge in {} seconds, so \
                 it counts as a use that did not work.",
                seconds(ANSWER_FOR)
            )
        };
        self.pet_detail(line);
        let s = &mut self.summons;
        if !summoning && s.device != 0 {
            s.parked.insert(s.device, now + REFILL_FAILED_REST);
        }
        if confirmed {
            s.shared_until = s.issued + COOLDOWN;
            s.assume(now, ASSUME_OUT);
        } else if summoning {
            s.assume_until = Duration::ZERO;
            let (id, pre) = (s.device, s.pre);
            self.note_empty_summon(field, id, pre);
        }
        self.summons.reset();
    }

    /// The server wants more Summoning, or a higher level, for the essence just used: it started no
    /// cooldown, so the next listed one goes at once.
    fn essence_too_high(&mut self, skill: u32, now: Duration) {
        let name = self.summons.device_name.clone();
        let s = &mut self.summons;
        s.parked.remove(&s.device);
        s.too_high
            .insert(name.clone(), (skill, now + TOO_HIGH_AGAIN));
        s.claim_until = Duration::ZERO;
        s.last_think = None;
        s.reset();
        self.note(format!(
            "The {name} requires a higher Summoning skill or character level. Summoning attempts with this essence will resume when your Summoning skill increases."
        ));
    }

    /// What the server said of a summon or a refill.
    fn pet_line(&mut self, line: &PetLine, field: &Field, now: Duration) {
        let name = self.summons.device_name.clone();
        let device = self.summons.device;
        match (self.summons.doing, line) {
            (Doing::Summoning, PetLine::AlreadyActive) => {
                let s = &mut self.summons;
                s.left_behind.clear();
                for p in &field.pets_out {
                    capped(&mut s.slot_pets).insert(p.id);
                }
                s.assume(now, ASSUME_OUT);
                s.go_idle();
                self.pet_detail(format!(
                    "The server says a pet is already active, so the summon from the {name} waits."
                ));
            }
            (Doing::Summoning, PetLine::TooRecently) => {
                let s = &mut self.summons;
                s.parked.remove(&device);
                s.shared_until = s.shared_until.max(now + TOO_RECENTLY_AGAIN);
                s.shared_said = s.shared_until;
                s.go_idle();
                self.pet_detail(format!(
                    "{name} is on cooldown. All essences share a summon timer. Retrying in {} \
                     seconds.",
                    seconds(TOO_RECENTLY_AGAIN)
                ));
            }
            (Doing::Summoning, PetLine::NoCharges) => {
                let s = &mut self.summons;
                s.said_full.remove(&device);
                s.last_charges.remove(&device);
                if device != 0 {
                    s.said_empty.insert(device);
                    s.parked.remove(&device);
                }
                s.go_idle();
                self.pet_detail(format!(
                    "The server says the {name} is empty, so it is refilled."
                ));
            }
            (Doing::Summoning, PetLine::CannotBeUsed(text)) => {
                if !name.is_empty()
                    && text
                        .to_ascii_lowercase()
                        .contains(&name.to_ascii_lowercase())
                {
                    self.summons.parked.remove(&device);
                    self.mark_unusable(&name, "the server says it is unusable");
                    self.summons.go_idle();
                }
            }
            (Doing::Refilling, PetLine::SpiritAdded | PetLine::AlreadyFull) => {
                let added = *line == PetLine::SpiritAdded;
                let s = &mut self.summons;
                if device != 0 {
                    s.said_full.insert(device, now + FULL_TRUST);
                    s.said_empty.remove(&device);
                    s.appraise(device);
                }
                s.go_idle();
                self.pet_detail(if added {
                    format!("The {name} is refilled, as the server says.")
                } else {
                    format!(
                        "The {name} was already full and its charge count was out of date, so it \
                         is summoned from."
                    )
                });
            }
            _ => {}
        }
    }

    /// A pet never follows through a death or a portal, so the pets out now stop counting as out,
    /// and the summon or refill under way is dropped, so the next fight gets a pet at once. The
    /// essences' cooldowns and charges are the server's and stay.
    fn forget_pets_out(&mut self, field: &Field, why: &str, now: Duration) {
        let s = &mut self.summons;
        let mut left = 0;
        for p in &field.pets_out {
            if s.left_behind.insert(p.id) {
                left += 1;
            }
        }
        if s.left_behind.len() > KEPT {
            s.left_behind.clear();
        }
        let in_flight = s.doing != Doing::Idle || now < s.assume_until;
        s.reset();
        s.assume_until = Duration::ZERO;
        s.seen = false;
        s.claim_until = Duration::ZERO;
        s.landed = None;
        s.last_think = None;
        s.parked.retain(|_, until| now < *until);
        let what = match (left, in_flight) {
            (0, false) => return,
            (0, true) => "the pending summon was canceled.".to_owned(),
            (n, dropped) => format!(
                "{}.{}",
                match n {
                    1 => "the pet out is left behind and no longer counts".to_owned(),
                    n => format!("{n} pets out are left behind and no longer count"),
                },
                if dropped {
                    " The pending summon was canceled."
                } else {
                    ""
                }
            ),
        };
        self.pet_detail(format!(
            "After the {why}, {what} A new pet will be summoned for the next fight."
        ));
    }

    /// The client not ready for an item use, read every tick. Past [`STUCK_AFTER`] it is taken as
    /// stuck, said once until it reads ready again.
    fn watch_gate(&mut self, ready: bool, now: Duration) {
        let s = &mut self.summons;
        if ready {
            let was = s.gate_stuck;
            s.gate_closed = None;
            s.gate_stuck = false;
            if was {
                self.pet_detail("The client reads ready for item uses again.".into());
            }
            return;
        }
        let Some(since) = s.gate_closed else {
            s.gate_closed = Some(now);
            return;
        };
        if s.gate_stuck || now.saturating_sub(since) <= STUCK_AFTER {
            return;
        }
        s.gate_stuck = true;
        let line = format!(
            "The client has not been ready for an item use for {} seconds, so it is taken as \
             stuck and summons and refills go on without it.",
            seconds(now.saturating_sub(since))
        );
        self.pet_detail(line);
    }

    /// Whether `p` still counts as out. A pet left behind at a death or a portal does not.
    fn pet_live(&mut self, p: &PetOut) -> bool {
        if !self.summons.left_behind.contains(&p.id) {
            return true;
        }
        if capped(&mut self.summons.ignored_said).insert(p.id) {
            self.pet_detail(format!(
                "{} does not count as out. It was out before the last death or portal, and a pet \
                 never follows, so a new pet can be summoned.",
                p.name
            ));
        }
        false
    }

    /// Whether `p` holds the pet slot. It holds it when it came from the summoner's own summon
    /// (it showed after the use and was not out before it), was out when the server said a pet is
    /// already active, or is named for an essence on the list or a combat essence carried, as one
    /// summoned by hand. A passive pet or one from no essence of the character's holds nothing.
    fn holds_slot(&mut self, field: &Field, p: &PetOut, now: Duration) -> bool {
        let s = &mut self.summons;
        if s.passive_pets.contains(&p.id) {
            return false;
        }
        if s.slot_pets.contains(&p.id) {
            return true;
        }
        if now < s.claim_until && !s.out_at_summon.contains(&p.id) {
            capped(&mut s.slot_pets).insert(p.id);
            return true;
        }
        self.named_for_own(field, &p.name)
    }

    fn named_for_own(&self, field: &Field, pet: &str) -> bool {
        let carried = field.pets.iter().any(|d| {
            d.kind != PetKind::NotCombat
                && !self.summons.learned_not_combat.contains(&d.id)
                && named_for(pet, &d.name)
        });
        carried
            || self.settings.pets.iter().any(|n| {
                let n = n.trim();
                let passive = field.pets.iter().any(|d| {
                    d.name.eq_ignore_ascii_case(n)
                        && (d.kind == PetKind::NotCombat
                            || self.summons.learned_not_combat.contains(&d.id))
                });
                !n.is_empty() && !passive && named_for(pet, n)
            })
    }

    /// A live pet out that holds the slot.
    fn pet_active(&mut self, field: &Field, now: Duration) -> bool {
        for p in &field.pets_out {
            if self.pet_live(p) && self.holds_slot(field, p, now) {
                return true;
            }
        }
        false
    }

    /// A live pet out that holds nothing, if any.
    fn other_pet_out(&mut self, field: &Field, now: Duration) -> Option<PetOut> {
        for p in &field.pets_out {
            if self.pet_live(p) && !self.holds_slot(field, p, now) {
                return Some(p.clone());
            }
        }
        None
    }

    /// The essence a summon just landed from turns out no combat pet essence (its appraisal came
    /// after the use). That is learned for the session and the pets it brought hold nothing, so
    /// a combat pet is summoned now rather than after the passive one, which never goes.
    fn check_landed(&mut self, field: &Field, now: Duration) {
        let Some((dev, until)) = self.summons.landed else {
            return;
        };
        if now >= until {
            self.summons.landed = None;
            return;
        }
        let Some(d) = field.pets.iter().find(|p| p.id == dev) else {
            return;
        };
        if d.kind == PetKind::Unknown {
            return;
        }
        self.summons.landed = None;
        if d.kind == PetKind::Combat {
            return;
        }
        let s = &mut self.summons;
        s.learned_not_combat.insert(dev);
        s.not_combat_said.insert(dev);
        let mut pets = 0;
        for p in &field.pets_out {
            if s.out_at_summon.contains(&p.id) {
                continue;
            }
            s.slot_pets.remove(&p.id);
            if capped(&mut s.passive_pets).insert(p.id) {
                pets += 1;
            }
        }
        s.claim_until = Duration::ZERO;
        s.assume_until = Duration::ZERO;
        s.shared_until = Duration::ZERO;
        let brought = if pets == 1 {
            "a pet".to_owned()
        } else {
            format!("{pets} pets")
        };
        self.pet_detail(format!(
            "The {} brought out {brought} but is no combat pet essence, so it is not used for \
             fights again this session and its pet holds nothing.",
            d.name
        ));
    }

    /// An item with no charge count whose summon brought nothing twice is skipped for the
    /// session.
    fn note_empty_summon(&mut self, field: &Field, id: u32, pre: Option<u32>) {
        if id == 0 || pre.is_some() {
            return;
        }
        let Some(d) = field.pets.iter().find(|p| p.id == id) else {
            return;
        };
        if d.charges.is_some() || d.kind == PetKind::Combat || d.name.is_empty() {
            return;
        }
        let name = d.name.clone();
        let n = self
            .summons
            .empty_summons
            .entry(name.to_ascii_lowercase())
            .or_insert(0);
        *n += 1;
        let n = *n;
        if n >= EMPTY_SUMMONS_MOST {
            self.mark_unusable(
                &name,
                &format!("{n} summons from it brought no pet and it shows no charges"),
            );
        }
    }

    /// Skips every listed essence named `name` for the session, said once in the chat.
    fn mark_unusable(&mut self, name: &str, why: &str) {
        let key = name.to_ascii_lowercase();
        self.summons.empty_summons.remove(&key);
        if self.summons.unusable.insert(key) {
            self.note(format!(
                "The {name} is listed as a pet essence in the Items window, but {why}. The \
                 summoner skips it. If it is no pet essence, take it off the Items list."
            ));
        }
    }

    /// Whether `m` is one combat's scan counts, as RynthAi's. It is one it may fight, not left
    /// alone by its rule, and in sight, or near enough for melee through a wall.
    fn scanned(&self, field: &Field, m: &Monster) -> bool {
        let melee_through = self.settings.sight.melee_through_walls
            && m.distance <= SightRules::MELEE_THROUGH
            && field.held().is_some_and(|w| w.arm == Arm::Melee);
        self.free(m)
            && !self.settings.rules.rule_of(m, &self.matching).ignores()
            && (m.seen() || melee_through)
    }

    /// Whether `m` brings a pet out, as RynthAi's `CountsForPets`: alive, no ghost, and left alone
    /// by neither its rule nor the fight, in sight or not and past Monster Range too.
    fn counts_for_pets(&self, m: &Monster) -> bool {
        !matches!(
            self.bar_of(m, f32::INFINITY, f32::INFINITY),
            Some(super::Bar::Dead | super::Bar::Predicted | super::Bar::Ghost | super::Bar::Left)
        ) && !self.settings.rules.rule_of(m, &self.matching).ignores()
    }

    /// At least Pet Min Monsters of the monsters that bring a pet out are within Pet Range.
    fn pets_monsters_near(&self, field: &Field) -> bool {
        let need = self.settings.pet_monsters.max(1);
        let range = self.settings.pet_range.max(1.0);
        let near = field
            .monsters
            .iter()
            .filter(|m| m.distance <= range && self.counts_for_pets(m))
            .count();
        u32::try_from(near).unwrap_or(u32::MAX) >= need
    }

    /// With Debuff All Before Attacking or Debuffs Only on, the summon waits while the fight's
    /// first pass debuffs the monsters in range, so the pet's first hits land on debuffed ones. It
    /// waits at most [`PASS_FOR`], never while something hurts the character, and only with a
    /// caster to cast them from.
    fn pass_holds_pets(&mut self, field: &Field, c: &Character, now: Duration) -> bool {
        let pass = self.settings.debuff_all || self.debuffs_only(field);
        if !pass || self.caster(field).is_none() {
            self.summons.pass_since = None;
            return false;
        }
        if field.monsters.iter().any(|m| self.scanned(field, m)) {
            self.summons.in_range_at = Some(now);
        } else if self
            .summons
            .in_range_at
            .is_none_or(|t| now.saturating_sub(t) >= FIGHT_OVER)
        {
            let s = &mut self.summons;
            s.pass_since = None;
            s.pass_spent = false;
            s.pass_said = false;
        }
        if self.summons.pass_spent {
            return false;
        }
        if self.on_you(field, now) || self.debuff_pass(0, field, Some(c), now).is_none() {
            if self.summons.pass_since.is_some() {
                self.summons.pass_spent = true;
            }
            return false;
        }
        let since = *self.summons.pass_since.get_or_insert(now);
        if now.saturating_sub(since) >= PASS_FOR {
            self.summons.pass_spent = true;
            return false;
        }
        if !self.summons.pass_said {
            self.summons.pass_said = true;
            self.pet_detail("The pet summon waits for the debuff pass.".into());
        }
        true
    }

    /// The listed essences that summon combat pets, in the list's order, with each carried copy of
    /// a listed name so a dry, resting or cooling copy hands over to the next. One the server said
    /// cannot be used is left out, one that is no combat pet essence is skipped and said once,
    /// and one not appraised yet is asked for its appraisal and waits for it once.
    fn combat_devices(&mut self, field: &Field, now: Duration) -> Vec<PetDevice> {
        let mut out: Vec<PetDevice> = Vec::new();
        let names: Vec<String> = self.settings.pets.clone();
        let copies = names
            .iter()
            .map(|n| n.trim())
            .filter(|n| !n.is_empty())
            .flat_map(|n| {
                field
                    .pets
                    .iter()
                    .filter(move |p| p.name.eq_ignore_ascii_case(n))
            });
        for d in copies {
            if out.iter().any(|o| o.id == d.id)
                || self.summons.unusable.contains(&d.name.to_ascii_lowercase())
            {
                continue;
            }
            let kind = if self.summons.learned_not_combat.contains(&d.id) {
                PetKind::NotCombat
            } else {
                d.kind
            };
            match kind {
                PetKind::NotCombat => {
                    if capped(&mut self.summons.not_combat_said).insert(d.id) {
                        self.pet_detail(format!(
                            "The {} is no combat pet essence. It has no charges, no Summoning \
                             requirement and no summoning gem picture, so the summoner skips it.",
                            d.name
                        ));
                    }
                    continue;
                }
                PetKind::Unknown => match self.summons.asked.get(&d.id) {
                    None => {
                        if self.summons.asked.len() > KEPT {
                            self.summons.asked.clear();
                        }
                        self.summons.asked.insert(d.id, now);
                        self.summons.appraise(d.id);
                        continue;
                    }
                    Some(t) if now.saturating_sub(*t) < APPRAISAL_WAIT => continue,
                    Some(_) => {}
                },
                PetKind::Combat => {}
            }
            out.push(d.clone());
        }
        out
    }

    /// The essences in the order they are tried against the monster being fought, else the
    /// nearest one counted. The choice and why it was made are said when either changes.
    fn order_for_target(&mut self, field: &Field, devices: &[PetDevice]) -> Vec<u32> {
        let ids: Vec<u32> = devices.iter().map(|d| d.id).collect();
        if devices.len() <= 1 {
            return ids;
        }
        let target = self
            .target
            .as_ref()
            .and_then(|t| field.monster(t.id))
            .or_else(|| field.monsters.iter().find(|m| self.scanned(field, m)));
        let Some(m) = target.cloned() else {
            return ids;
        };
        let rule = self.settings.rules.rule_of(&m, &self.matching);
        let own = (!rule.is_default())
            .then(|| rule.pet_damage.or(rule.damage))
            .flatten();
        let default = if own.is_none() {
            self.settings.rules.default_rule().pet_damage
        } else {
            None
        };
        let pick = m.wcid.and_then(|w| self.settings.pet_picks.get(&w));
        let choice = Choice {
            pick,
            rule: own,
            setting: self.settings.pet_element,
            default,
        };
        let table = &self.table;
        let (order, why) = choice::order(devices, &choice, &|t| table.share(&m, t));
        let said = (m.id, why.clone());
        if self.summons.choice_said.as_ref() != Some(&said) {
            self.summons.choice_said = Some(said);
            let first = order
                .first()
                .map_or_else(String::new, |id| Self::device_name(field, *id));
            self.pet_detail(format!(
                "For {}, {why}, so the {first} is summoned first.",
                m.name
            ));
        }
        order
    }

    /// The summon or refill due now, beside the turn. It thinks once a second, with nothing of its
    /// own under way and no use of the client's waiting on the server.
    pub(super) fn summon_due<C: From<Command>>(
        &mut self,
        w: &Observation,
        now: Duration,
    ) -> Option<Action<C>> {
        if !self.settings.summon || self.summons.doing != Doing::Idle {
            return None;
        }
        let field = w.field.clone()?;
        let c = w.character.clone()?;
        if c.busy
            || self
                .summons
                .last_think
                .is_some_and(|t| now.saturating_sub(t) < THINK)
        {
            return None;
        }
        self.summons.last_think = Some(now);
        self.begin(&field, &c, w.route_boosted, now)
    }

    fn begin<C: From<Command>>(
        &mut self,
        field: &Field,
        c: &Character,
        route_boosted: bool,
        now: Duration,
    ) -> Option<Action<C>> {
        // With a pet just summoned, or one in the world, there is nothing to do. A pet that came and went (it
        // died, or its time ran out) does not wait out the window. One not shown yet keeps it, or
        // a second essence would be summoned beside it.
        let out = self.pet_active(field, now);
        if now < self.summons.assume_until {
            if out {
                self.summons.seen = true;
                return None;
            }
            if !self.summons.seen {
                return None;
            }
            self.summons.assume_until = Duration::ZERO;
        }
        // Boost Nav Priority with a route under way only follows the route, so there is no fight
        // to summon for.
        if route_boosted {
            return None;
        }
        if let Some(a) = self.top_up_due(field, c, now) {
            return Some(a);
        }
        if out {
            // A cosmetic pet in the slot makes way for the fight. The summon waits for it to go.
            if self.pets_monsters_near(field) {
                if let Some(a) = self.yield_cosmetic(field, c, now) {
                    self.summons.assume(now, Duration::from_secs(3));
                    return Some(a);
                }
            }
            return None;
        }
        // The healing pet is out, and no combat pet comes until it goes.
        if self.care_holds_summons() || self.pass_holds_pets(field, c, now) {
            return None;
        }
        if !self.pets_monsters_near(field) {
            return None;
        }
        if self.settings.pets.iter().all(|n| n.trim().is_empty()) {
            self.note(
                "Summon Pets is on, but no essence is listed in the Items window, so no pet is \
                 summoned."
                    .into(),
            );
            return None;
        }
        if let Some(other) = self.other_pet_out(field, now) {
            // The ticked cosmetic pet is dismissed first, which costs no essence its cooldown.
            if let Some(a) = self.yield_cosmetic(field, c, now) {
                self.summons.assume(now, Duration::from_secs(3));
                return Some(a);
            }
            if capped(&mut self.summons.others_said).insert(other.id) {
                self.pet_detail(format!(
                    "{} is out, but it is none of your combat pets. It came from no summon of the \
                     summoner's and is named for no listed essence, so yours is summoned anyway.",
                    other.name
                ));
            }
        }
        if !c.skill(SUMMONING).trained {
            return None;
        }
        // The cooldown every essence shares runs (the last pet died or went before it ended).
        // The chosen essence waits for it, as another would be refused by the server.
        if now < self.summons.shared_until {
            let s = &mut self.summons;
            if s.shared_said != s.shared_until {
                s.shared_said = s.shared_until;
                let since = now.saturating_sub(s.shared_until.saturating_sub(COOLDOWN));
                let left = s.shared_until.saturating_sub(now) + Duration::from_millis(999);
                let line = format!(
                    "No pet is out {} seconds after the last summon. Every essence shares the {} \
                     second summon cooldown, so the next summon waits {} seconds for the chosen \
                     essence.",
                    seconds(since),
                    seconds(COOLDOWN),
                    seconds(left)
                );
                self.pet_detail(line);
            }
            return None;
        }
        let devices = self.combat_devices(field, now);
        let order = self.order_for_target(field, &devices);
        for id in order {
            if self.summons.parked.get(&id).is_some_and(|t| now < *t) {
                continue;
            }
            let Some(d) = devices.iter().find(|d| d.id == id).cloned() else {
                continue;
            };
            let skill = c.skill(SUMMONING).current;
            if let Some((had, until)) = self.summons.too_high.get(&d.name) {
                if skill <= *had && now < *until {
                    continue;
                }
                self.summons.too_high.remove(&d.name);
            }
            let mut charges = d.charges;
            // The server called it full after the read last changed, so the read is out of date.
            if charges == Some(0) && self.summons.server_said_full(id, now) {
                charges = None;
            }
            if let Some(n) = charges.filter(|n| *n > 0) {
                self.summons.last_charges.insert(id, n);
                self.summons.said_empty.remove(&id);
            } else if charges == Some(0) {
                // None right after two or more is a read still coming in, as a summon spends one.
                if let Some(last) = self.summons.last_charges.get(&id).copied() {
                    if last > 1 {
                        self.summons.last_charges.remove(&id);
                        self.pet_detail(format!(
                            "The {} reads no charges right after {last}, so that read is taken as \
                             one still coming in and the essence is summoned from.",
                            d.name
                        ));
                        charges = None;
                    }
                }
            }
            if charges != Some(0) {
                return self.issue_summon(field, &d, charges, c, now);
            }
            if self.settings.pet_refill {
                if let Some(spirit) = field.spirits.first().copied() {
                    if !self.refill_looping(&d, now) {
                        return self.issue_refill(&d, spirit, c, now);
                    }
                    continue;
                }
            }
            // Empty, nothing refills it, and the server never said so. It is tried once, since
            // an empty essence is refused at no cost and that refusal then parks it.
            if !self.summons.said_empty.contains(&id) {
                self.pet_detail(format!(
                    "The {} appears empty and cannot be refilled. Trying once because the server \
                     has not confirmed it is empty.",
                    d.name
                ));
                return self.issue_summon(field, &d, None, c, now);
            }
            self.summons.parked.insert(id, now + EMPTY_REST);
        }
        None
    }

    fn issue_summon<C: From<Command>>(
        &mut self,
        field: &Field,
        d: &PetDevice,
        charges: Option<u32>,
        c: &Character,
        now: Duration,
    ) -> Option<Action<C>> {
        let s = &mut self.summons;
        if !s.open(c.items_ready) {
            // Between two swings or shots is a moment: it is looked for at once, not a second on.
            s.last_think = None;
            return None;
        }
        s.doing = Doing::Summoning;
        s.device = d.id;
        s.device_name.clone_from(&d.name);
        s.spirit = 0;
        s.pre = charges;
        s.issued = now;
        // The server starts the essence's cooldown with the use, whether a pet comes or not.
        s.parked.insert(d.id, now + COOLDOWN);
        // A pet that shows from now until the summon's answer and the window after it is this
        // summon's, whatever it is named. The pets out now are not.
        s.out_at_summon = field.pets_out.iter().map(|p| p.id).collect();
        s.claim_until = now + ANSWER_FOR + ASSUME_OUT;
        Some(Action::command(
            ActionKind::Use,
            Some(AutoDomain::Combat),
            C::from(Command::Use(d.id)),
            format!("summoning a pet from the {}", d.name),
        ))
    }

    /// Refill at or below: with fewer than Pet Min Monsters within Pet Range, the first essence at or under
    /// [`crate::combat::CombatSettings::pet_refill_at`] charges is refilled, as RynthAi's (0 leaves it to the
    /// empty ones in a fight).
    fn top_up_due<C: From<Command>>(
        &mut self,
        field: &Field,
        c: &Character,
        now: Duration,
    ) -> Option<Action<C>> {
        let at = self.settings.pet_refill_at;
        if !self.settings.pet_refill || at == 0 || !c.skill(SUMMONING).trained {
            return None;
        }
        if self.pets_monsters_near(field) {
            return None;
        }
        let spirit = field.spirits.first().copied()?;
        for d in self.combat_devices(field, now) {
            if self.summons.parked.get(&d.id).is_some_and(|t| now < *t)
                || self.summons.server_said_full(d.id, now)
            {
                continue;
            }
            let Some(n) = d.charges.filter(|n| *n <= at) else {
                continue;
            };
            // None right after two or more is a read still coming in.
            if n == 0 && self.summons.last_charges.get(&d.id).is_some_and(|l| *l > 1) {
                continue;
            }
            if self.refill_looping(&d, now) {
                continue;
            }
            self.pet_detail(format!(
                "The {} has {n} charges remaining, at or below the refill threshold of {at}. Refilling between fights.",
                d.name
            ));
            let a = self.issue_refill(&d, spirit, c, now);
            if a.is_some() {
                self.summons.pre = Some(n);
            }
            return a;
        }
        None
    }

    fn issue_refill<C: From<Command>>(
        &mut self,
        d: &PetDevice,
        spirit: u32,
        c: &Character,
        now: Duration,
    ) -> Option<Action<C>> {
        let s = &mut self.summons;
        if !s.open(c.items_ready) {
            // Between two swings or shots is a moment: it is looked for at once, not a second on.
            s.last_think = None;
            return None;
        }
        s.doing = Doing::Refilling;
        s.device = d.id;
        s.device_name.clone_from(&d.name);
        s.spirit = spirit;
        s.pre = None;
        s.issued = now;
        s.count_refill(d.id, now);
        Some(Action::command(
            ActionKind::Use,
            Some(AutoDomain::Combat),
            C::from(Command::UseOn {
                item: spirit,
                target: d.id,
            }),
            format!("refilling the {} with an Encapsulated Spirit", d.name),
        ))
    }

    /// Two refills of `d` within [`REFILL_WINDOW`] that still read empty rest it for
    /// [`REFILL_LOOP_REST`], since another would only spend a spirit. An essence holds dozens of
    /// summons, so two real refills that close together don't happen.
    fn refill_looping(&mut self, d: &PetDevice, now: Duration) -> bool {
        let Some((n, since)) = self.summons.refills.get(&d.id).copied() else {
            return false;
        };
        if now.saturating_sub(since) >= REFILL_WINDOW || n < REFILLS_IN_WINDOW {
            return false;
        }
        self.summons.refills.remove(&d.id);
        self.summons.parked.insert(d.id, now + REFILL_LOOP_REST);
        self.pet_detail(format!(
            "The {} still appears empty after {n} refills in {} seconds. Retrying in {} minutes.",
            d.name,
            seconds(now.saturating_sub(since)),
            seconds(REFILL_LOOP_REST) / 60
        ));
        true
    }

    /// The answer to the summon or refill sent beside the turn. Only one the client never sent
    /// counts. The server answers a refused summon as it does one that worked, so what came of it
    /// is read from the charges, the pets and the server's lines.
    pub(super) fn summon_answered(&mut self, answer: &Answer) {
        if !matches!(answer, Answer::Refused(_)) {
            return;
        }
        let s = &mut self.summons;
        match s.doing {
            Doing::Summoning => {
                s.parked.remove(&s.device);
                s.claim_until = Duration::ZERO;
            }
            Doing::Refilling => {
                if let Some(r) = s.refills.get_mut(&s.device) {
                    r.0 = r.0.saturating_sub(1);
                }
            }
            Doing::Idle => {}
        }
        s.reset();
    }
}
