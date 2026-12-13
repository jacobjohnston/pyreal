//! RynthAi's Pets tab helpers beside the summoner, as `MiniRemote/PetsTab.cs` has them. Each
//! essence carried has a role. A healing pet is summoned when health runs low and dismissed once
//! its heal lands, and the summoner holds its combat summons meanwhile. A cosmetic pet is kept
//! out in peace mode and makes way when a combat pet is wanted. The Summon and Despawn presses
//! use the character's own essences only. All of it runs with Auto-Combat on or off, as the tab
//! runs with RynthAi's macro off.

use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{Field, PetDevice, PetKind, PetLine, PetOut};
use crate::action::{Action, ActionKind};
use crate::character::{Character, Stance};
use crate::combat::{CombatSettings, State};
use crate::command::Command;
use crate::world::Observation;

/// What a pet essence is for, as the Pets tab's Type sorts them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum PetRole {
    /// A pet the summoner brings out for fights.
    #[default]
    Combat,
    /// A pet that heals the character.
    Healing,
    /// A pet kept out for its looks.
    Cosmetic,
}

impl PetRole {
    pub const ALL: [Self; 3] = [Self::Combat, Self::Healing, Self::Cosmetic];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Combat => "Combat",
            Self::Healing => "Healing",
            Self::Cosmetic => "Cosmetic",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Combat => "combat",
            Self::Healing => "healing",
            Self::Cosmetic => "cosmetic",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|r| r.key().eq_ignore_ascii_case(key.trim()))
    }
}

/// The healing and cosmetic pets' settings and the roles the player gave essences, as RynthAi's
/// Pets tab keeps them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetCare {
    /// The roles the player gave essences, by name. An essence not named here is sorted by its
    /// signs and its name.
    pub roles: Vec<(String, PetRole)>,
    /// Summon the healing pet when health runs low.
    pub heal: bool,
    /// The healing pet's essence by name. Empty, the first essence of the Healing role is used.
    pub heal_pet: String,
    /// Health under this percent calls the healing pet.
    pub heal_below: u32,
    /// Health under this many points calls none, as a summon at death's door wastes the use.
    /// None at 0.
    pub heal_least: u32,
    /// Dismiss the healing pet once its heal lands.
    pub heal_dismiss: bool,
    /// Seconds after one healing pet before the next.
    pub heal_again: u32,
    /// Seconds the healing pet is given to heal before it is dismissed.
    pub heal_wait: u32,
    /// The cosmetic pet's essence by name, empty for none.
    pub cosmetic_pet: String,
    /// Keep the cosmetic pet out in peace mode.
    pub cosmetic_out: bool,
    /// Seconds before the cosmetic pet is summoned again after it went.
    pub cosmetic_again: u32,
}

/// The healing pet's percent runs this far, as RynthAi keeps it.
pub const HEAL_BELOW: std::ops::RangeInclusive<u32> = 1..=99;
/// The cosmetic pet's wait runs this far in seconds, as RynthAi keeps it.
pub const COSMETIC_AGAIN: std::ops::RangeInclusive<u32> = 5..=600;

impl Default for PetCare {
    fn default() -> Self {
        Self {
            roles: Vec::new(),
            heal: false,
            heal_pet: String::new(),
            heal_below: 80,
            heal_least: 100,
            heal_dismiss: true,
            heal_again: 2,
            heal_wait: 30,
            cosmetic_pet: String::new(),
            cosmetic_out: false,
            cosmetic_again: 15,
        }
    }
}

impl PetCare {
    /// The role the player gave the essence `name`, if any.
    #[must_use]
    pub fn role_set(&self, name: &str) -> Option<PetRole> {
        self.roles
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))
            .map(|(_, r)| *r)
    }

    /// Whether the healing or the cosmetic pet has work to watch for.
    #[must_use]
    pub const fn wanted(&self) -> bool {
        self.heal || self.cosmetic_out
    }

    /// Brings every number into RynthAi's bounds.
    pub fn bound(&mut self) {
        self.heal_below = self
            .heal_below
            .clamp(*HEAL_BELOW.start(), *HEAL_BELOW.end());
        self.heal_again = self.heal_again.max(1);
        self.heal_wait = self.heal_wait.max(5);
        self.cosmetic_again = self
            .cosmetic_again
            .clamp(*COSMETIC_AGAIN.start(), *COSMETIC_AGAIN.end());
    }
}

fn same(a: &str, b: &str) -> bool {
    let b = b.trim();
    !b.is_empty() && a.trim().eq_ignore_ascii_case(b)
}

impl CombatSettings {
    /// The essence `name` given `role`, or sorted by its signs again with `None`. It leaves the
    /// other roles' picks, so an essence is only ever picked under one role. Leaving the Combat
    /// role takes it off the Items list.
    pub fn set_pet_role(&mut self, name: &str, role: Option<PetRole>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        self.pet_care
            .roles
            .retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        if let Some(r) = role {
            self.pet_care.roles.push((name.to_owned(), r));
        }
        if role != Some(PetRole::Combat) {
            self.pets.retain(|n| !n.trim().eq_ignore_ascii_case(name));
        }
        if role != Some(PetRole::Healing) && same(name, &self.pet_care.heal_pet) {
            self.pet_care.heal_pet.clear();
        }
        if role != Some(PetRole::Cosmetic) && same(name, &self.pet_care.cosmetic_pet) {
            self.pet_care.cosmetic_pet.clear();
        }
    }

    /// The tick of the essence `name` under `role`: on the Items list for a combat pet, or the
    /// healing or cosmetic pet.
    pub fn pick_pet(&mut self, name: &str, role: PetRole, on: bool) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        match role {
            PetRole::Healing => self.pet_care.heal_pet = if on { name } else { "" }.to_owned(),
            PetRole::Cosmetic => {
                self.pet_care.cosmetic_pet = if on { name } else { "" }.to_owned();
            }
            PetRole::Combat => {
                self.pets.retain(|n| !n.trim().eq_ignore_ascii_case(name));
                if on {
                    self.pets.push(name.to_owned());
                }
            }
        }
    }

    /// Moves the listed essence `name` one place up (`up`) or down the summon order.
    pub fn move_pet(&mut self, name: &str, up: bool) {
        let Some(i) = self
            .pets
            .iter()
            .position(|n| n.trim().eq_ignore_ascii_case(name.trim()))
        else {
            return;
        };
        let j = if up {
            i.checked_sub(1)
        } else {
            Some(i + 1).filter(|j| *j < self.pets.len())
        };
        if let Some(j) = j {
            self.pets.swap(i, j);
        }
    }
}

/// The weenie classes RynthAi never takes for a pet's essence: ACECustom's charms, its capture
/// devices and its summoned combat pets.
const NEVER_PETS: [std::ops::RangeInclusive<u32>; 3] = [
    78_780_030..=78_780_089,
    78_780_001..=78_780_012,
    787_802_001..=787_802_072,
];

/// "Healing Buddy" or "Dule box", the servers' healing pets.
#[must_use]
pub fn looks_like_heal_pet(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    (n.contains("healing") && n.contains("buddy")) || (n.contains("dule") && n.contains("box"))
}

/// A stamina buddy, crate or pet.
fn looks_like_stamina_pet(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("stamina") && (n.contains("buddy") || n.contains("crate") || n.contains("pet"))
}

/// A cosmetic, plush or display pet.
#[must_use]
pub fn looks_like_cosmetic_pet(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("cosmetic") || n.contains("plush") || n.contains("display pet")
}

/// Whether `name` is one RynthAi's Pets tab looks at as a pet's: an essence's, or a healing,
/// stamina or cosmetic pet's. A name alone makes no pet. Its signs must say so too.
#[must_use]
pub fn is_pet_name(name: &str) -> bool {
    super::is_essence_name(name)
        || looks_like_heal_pet(name)
        || looks_like_stamina_pet(name)
        || looks_like_cosmetic_pet(name)
}

/// "Fire Banshee" of "Fire Banshee Essence (250)", the part the pet is named after.
fn base_name(essence: &str) -> String {
    let lower = essence.to_ascii_lowercase();
    let cut = lower.find(" essence").filter(|i| *i > 0);
    cut.map_or(essence, |i| &essence[..i]).trim().to_owned()
}

/// Whether the pet `pet` is named for the essence `essence`.
fn pet_of(pet: &str, essence: &str) -> bool {
    let b = base_name(essence).to_ascii_lowercase();
    !b.is_empty() && pet.to_ascii_lowercase().contains(&b)
}

/// The healing pet's cycle.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Heal {
    #[default]
    Idle,
    /// Summoned, waiting for its heal.
    Summoning,
    /// Its heal landed, and it is dismissed at the time.
    Dismissing,
}

/// A press of the Pets tab's buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetPress {
    /// Summon from this essence, or the role's picked one.
    Summon(Option<u32>, PetRole),
    /// Dismiss the pet out by using its essence again.
    Despawn,
}

/// The helpers' state.
#[derive(Debug, Clone, Default)]
pub(in crate::combat) struct Care {
    heal: Heal,
    heal_since: Duration,
    dismiss_at: Duration,
    heal_rest_until: Duration,
    heal_essence: u32,
    heal_think: Option<Duration>,
    heal_status: String,
    presence_think: Option<Duration>,
    /// The essence the last summon of these helpers or a press came from.
    last_summon: u32,
    cosmetic_from: u32,
    cosmetic_next: Duration,
    cosmetic_status: String,
    /// The press waiting.
    pressed: Option<PetPress>,
    /// The work beside the turn last sent was the helpers'.
    pub(in crate::combat) sent: bool,
}

/// How often the healing pet's cycle and the cosmetic pet are thought about.
const HEAL_THINK: Duration = Duration::from_millis(250);
const PRESENCE_THINK: Duration = Duration::from_secs(1);
/// After its heal lands the healing pet is dismissed this much later.
const DISMISS_AFTER: Duration = Duration::from_secs(1);
/// An empty cosmetic essence is looked at again this much later.
const EMPTY_AGAIN: Duration = Duration::from_secs(30);

/// One essence carried, as the Pets tab lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetEntry {
    pub device: PetDevice,
    pub role: PetRole,
    /// The role is the player's own.
    pub assigned: bool,
    /// Ticked for its role: on the Items list, the healing pet or the cosmetic pet.
    pub chosen: bool,
    /// Its place on the Items list, for the summon order.
    pub priority: Option<usize>,
}

/// What the Pets tab and the Mini Remote show of the pets now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetsNow {
    pub essences: Vec<PetEntry>,
    /// The character's pet out, and the essence it came from where that is known.
    pub out: Option<(PetOut, Option<u32>)>,
    /// The Mini Remote's pet line: the essence's name and "Out", "Healing", "Ready" or "Empty".
    pub line: Option<(String, &'static str)>,
    pub heal_status: String,
    pub cosmetic_status: String,
}

fn use_essence<C: From<Command>>(id: u32, what: String) -> Action<C> {
    Action::command(
        ActionKind::Use,
        Some(AutoDomain::Combat),
        C::from(Command::Use(id)),
        what,
    )
}

/// The client is still at an action, or not ready for an item use.
const fn busy(c: &Character) -> bool {
    c.busy || !c.items_ready
}

/// An essence's charges as RynthAi reads them, none where unknown.
fn uses(d: &PetDevice) -> u32 {
    d.charges.unwrap_or(0)
}

impl State {
    /// Whether the essence `d` is a pet's by type, as RynthAi's `IsPetDevice`. A name never is.
    fn pet_device(d: &PetDevice) -> bool {
        if NEVER_PETS.iter().any(|r| r.contains(&d.wcid)) {
            return false;
        }
        d.kind == PetKind::Combat
    }

    /// An essence on the Items list that summons a passive pet, learned by a summon or judged so
    /// by its appraisal. It is shown as a cosmetic pet.
    fn passive_essence(&self, d: &PetDevice) -> bool {
        if self.summons.learned_not_combat.contains(&d.id) {
            return true;
        }
        let listed = self.settings.pets.iter().any(|n| same(&d.name, n));
        listed && d.kind == PetKind::NotCombat
    }

    /// The role of the essence `d` and whether the player gave it, as RynthAi's `ClassifyKind`.
    /// `None` for an item that is no pet's essence.
    fn pet_role(&self, d: &PetDevice) -> Option<(PetRole, bool)> {
        let care = &self.settings.pet_care;
        if let Some(r) = care.role_set(&d.name) {
            return Some((r, true));
        }
        if same(&d.name, &care.heal_pet) {
            return Some((PetRole::Healing, false));
        }
        if self.passive_essence(d) {
            return Some((PetRole::Cosmetic, false));
        }
        if !Self::pet_device(d) {
            return None;
        }
        let role = if looks_like_heal_pet(&d.name) {
            PetRole::Healing
        } else if looks_like_cosmetic_pet(&d.name) {
            PetRole::Cosmetic
        } else {
            PetRole::Combat
        };
        Some((role, false))
    }

    fn carried<'f>(field: &'f Field, name: &str) -> Option<&'f PetDevice> {
        field.pets.iter().find(|d| same(&d.name, name))
    }

    /// The healing pet's essence: the one picked, else the first of the Healing role.
    fn heal_essence<'f>(&self, field: &'f Field) -> Option<&'f PetDevice> {
        let name = &self.settings.pet_care.heal_pet;
        if !name.trim().is_empty() {
            return Self::carried(field, name);
        }
        field
            .pets
            .iter()
            .find(|d| self.pet_role(d).is_some_and(|(r, _)| r == PetRole::Healing))
    }

    /// The essence a role's tick picks: the first listed combat essence that is no passive pet's,
    /// the healing pet or the cosmetic pet.
    fn chosen_essence<'f>(&self, field: &'f Field, role: PetRole) -> Option<&'f PetDevice> {
        match role {
            PetRole::Healing => self.heal_essence(field),
            PetRole::Cosmetic => Self::carried(field, &self.settings.pet_care.cosmetic_pet),
            PetRole::Combat => self
                .settings
                .pets
                .iter()
                .filter_map(|n| Self::carried(field, n))
                .find(|d| !self.passive_essence(d)),
        }
    }

    /// The essence the pet out came from: the one with the longest name the pet is named for,
    /// else the last one used.
    fn essence_of<'f>(&self, field: &'f Field, pet: &PetOut) -> Option<&'f PetDevice> {
        let mut best: Option<(&PetDevice, usize)> = None;
        for d in &field.pets {
            if self.pet_role(d).is_none() {
                continue;
            }
            let b = base_name(&d.name);
            if pet_of(&pet.name, &d.name) && best.is_none_or(|(_, len)| b.len() > len) {
                best = Some((d, b.len()));
            }
        }
        let last = [self.summons.care.last_summon, self.summons.device]
            .into_iter()
            .find(|id| *id != 0);
        best.map(|(d, _)| d)
            .or_else(|| last.and_then(|id| field.pets.iter().find(|d| d.id == id)))
    }

    fn own_pet(field: &Field) -> Option<&PetOut> {
        field.pets_out.first()
    }

    /// The summoner holds its combat summons while the healing pet is out.
    pub(super) const fn care_holds_summons(&self) -> bool {
        !matches!(self.summons.care.heal, Heal::Idle)
    }

    /// A press of the Pets tab's buttons, done at the next chance.
    pub(in crate::combat) fn press_pet(&mut self, press: PetPress) {
        self.summons.care.pressed = Some(press);
    }

    /// A press waits.
    pub(in crate::combat) const fn pet_pressed(&self) -> bool {
        self.summons.care.pressed.is_some()
    }

    /// The helpers have work to watch for.
    pub(in crate::combat) const fn care_wanted(&self) -> bool {
        self.settings.pet_care.wanted() || self.summons.care.pressed.is_some()
    }

    /// The server's lines for the healing pet, each tick.
    pub(in crate::combat) fn care_see(&mut self, w: &Observation, now: Duration) {
        if !w.pet_lines.contains(&PetLine::HealLanded) || self.summons.care.heal != Heal::Summoning
        {
            return;
        }
        if self.settings.pet_care.heal_dismiss {
            let c = &mut self.summons.care;
            c.heal = Heal::Dismissing;
            c.dismiss_at = now + DISMISS_AFTER;
            c.heal_status = "Its heal landed, so it is dismissed.".into();
        } else {
            self.end_heal(now, "Its heal landed.");
        }
    }

    fn end_heal(&mut self, now: Duration, why: &str) {
        let again = u64::from(self.settings.pet_care.heal_again.max(1));
        let c = &mut self.summons.care;
        c.heal = Heal::Idle;
        c.heal_rest_until = now + Duration::from_secs(again);
        why.clone_into(&mut c.heal_status);
    }

    /// The helpers' use due now, if any: a press first, then the healing pet, then the cosmetic
    /// pet. `summoner` says the summoner runs, which the cosmetic pet gives way to.
    pub(in crate::combat) fn care_due<C: From<Command>>(
        &mut self,
        w: &Observation,
        now: Duration,
        summoner: bool,
    ) -> Option<Action<C>> {
        let field = w.field.clone()?;
        let c = w.character.clone()?;
        if let Some(press) = self.summons.care.pressed.take() {
            return match press {
                PetPress::Summon(id, role) => self.summon_pressed(&field, &c, id, role),
                PetPress::Despawn => self.despawn_pressed(&field, &c, now),
            };
        }
        if self
            .summons
            .care
            .heal_think
            .is_none_or(|t| now.saturating_sub(t) >= HEAL_THINK)
        {
            self.summons.care.heal_think = Some(now);
            if let Some(a) = self.heal_tick(&field, &c, now) {
                return Some(a);
            }
        }
        if self
            .summons
            .care
            .presence_think
            .is_none_or(|t| now.saturating_sub(t) >= PRESENCE_THINK)
        {
            self.summons.care.presence_think = Some(now);
            return self.cosmetic_tick(&field, &c, now, summoner);
        }
        None
    }

    fn heal_tick<C: From<Command>>(
        &mut self,
        field: &Field,
        c: &Character,
        now: Duration,
    ) -> Option<Action<C>> {
        let care = self.settings.pet_care.clone();
        if !care.heal {
            if self.summons.care.heal != Heal::Idle || self.summons.care.heal_status.is_empty() {
                self.summons.care.heal = Heal::Idle;
                self.summons.care.heal_status = "Off.".into();
            }
            return None;
        }
        match self.summons.care.heal {
            Heal::Idle => {
                if now < self.summons.care.heal_rest_until {
                    return None;
                }
                let (cur, most) = c.health;
                if most == 0 {
                    return None;
                }
                let pct = u64::from(cur) * 100 / u64::from(most);
                let below = care
                    .heal_below
                    .clamp(*HEAL_BELOW.start(), *HEAL_BELOW.end());
                let status = &mut self.summons.care.heal_status;
                if pct >= u64::from(below) {
                    *status = format!("Health is at {pct} percent, which is fine.");
                    return None;
                }
                if care.heal_least > 0 && cur < care.heal_least {
                    *status =
                        "Health is under the least it summons at, so none is summoned.".into();
                    return None;
                }
                if busy(c) {
                    return None;
                }
                if Self::own_pet(field).is_some() {
                    "Another pet is out.".clone_into(status);
                    return None;
                }
                let Some(d) = self.heal_essence(field).cloned() else {
                    self.summons.care.heal_status = "No healing pet essence is carried.".into();
                    return None;
                };
                if uses(&d) == 0 {
                    self.summons.care.heal_status = "The healing pet's essence is empty.".into();
                    return None;
                }
                let cc = &mut self.summons.care;
                cc.heal_essence = d.id;
                cc.last_summon = d.id;
                cc.heal_since = now;
                cc.heal = Heal::Summoning;
                cc.heal_status = format!("Summoning the healing pet at {pct} percent health.");
                cc.sent = true;
                Some(use_essence(
                    d.id,
                    format!("summoning the healing pet from the {}", d.name),
                ))
            }
            Heal::Summoning => {
                let wait = Duration::from_secs(u64::from(care.heal_wait.max(5)));
                if now.saturating_sub(self.summons.care.heal_since) < wait {
                    return None;
                }
                // No heal in time. It is dismissed only when it is out.
                let action = self.dismiss_heal_pet(field);
                self.end_heal(now, "No heal came in time.");
                action
            }
            Heal::Dismissing => {
                if now < self.summons.care.dismiss_at || busy(c) {
                    return None;
                }
                let action = self.dismiss_heal_pet(field);
                self.end_heal(now, "Dismissed.");
                action
            }
        }
    }

    fn dismiss_heal_pet<C: From<Command>>(&mut self, field: &Field) -> Option<Action<C>> {
        Self::own_pet(field)?;
        let id = self.summons.care.heal_essence;
        let d = field.pets.iter().find(|d| d.id == id)?;
        self.summons.care.sent = true;
        Some(use_essence(
            d.id,
            format!("dismissing the healing pet with the {}", d.name),
        ))
    }

    fn cosmetic_tick<C: From<Command>>(
        &mut self,
        field: &Field,
        c: &Character,
        now: Duration,
        summoner: bool,
    ) -> Option<Action<C>> {
        let care = self.settings.pet_care.clone();
        let cc = &mut self.summons.care;
        if !care.cosmetic_out {
            "Off.".clone_into(&mut cc.cosmetic_status);
            return None;
        }
        if care.cosmetic_pet.trim().is_empty() {
            "No cosmetic pet is ticked.".clone_into(&mut cc.cosmetic_status);
            return None;
        }
        if let Some(p) = Self::own_pet(field) {
            cc.cosmetic_status = if pet_of(&p.name, &care.cosmetic_pet) {
                "Out."
            } else {
                "Another pet is out."
            }
            .into();
            return None;
        }
        if now < cc.cosmetic_next || cc.heal != Heal::Idle || busy(c) {
            return None;
        }
        if c.stance != Stance::Peace {
            "Waiting for peace mode.".clone_into(&mut cc.cosmetic_status);
            return None;
        }
        if summoner && self.settings.summon {
            "The combat summoner is on.".clone_into(&mut cc.cosmetic_status);
            return None;
        }
        let Some(d) = Self::carried(field, &care.cosmetic_pet).cloned() else {
            "Its essence is not carried.".clone_into(&mut cc.cosmetic_status);
            return None;
        };
        if uses(&d) == 0 {
            "Its essence is empty.".clone_into(&mut cc.cosmetic_status);
            cc.cosmetic_next = now + EMPTY_AGAIN;
            return None;
        }
        cc.cosmetic_from = d.id;
        cc.last_summon = d.id;
        // Long enough for the summon to come back, so it is not summoned twice.
        cc.cosmetic_next = now + Duration::from_secs(u64::from(care.cosmetic_again.max(5)));
        "Summoning.".clone_into(&mut cc.cosmetic_status);
        cc.sent = true;
        Some(use_essence(
            d.id,
            format!("keeping the cosmetic pet out with the {}", d.name),
        ))
    }

    /// With a pet holding the slot and a combat pet wanted, the cosmetic pet is dismissed, as
    /// RynthAi's `YieldPetForCombat`. The use that dismisses it, if it is the cosmetic pet out.
    pub(super) fn yield_cosmetic<C: From<Command>>(
        &mut self,
        field: &Field,
        c: &Character,
        now: Duration,
    ) -> Option<Action<C>> {
        let care = self.settings.pet_care.clone();
        if self.summons.care.heal != Heal::Idle || care.cosmetic_pet.trim().is_empty() {
            return None;
        }
        let pet = Self::own_pet(field)?;
        let d = Self::carried(field, &care.cosmetic_pet)?.clone();
        if !pet_of(&pet.name, &d.name) && self.summons.care.cosmetic_from != d.id {
            return None;
        }
        if busy(c) {
            return None;
        }
        let pet = pet.name.clone();
        let cc = &mut self.summons.care;
        cc.cosmetic_from = 0;
        cc.cosmetic_next = now + Duration::from_secs(u64::from(care.cosmetic_again.max(5)));
        "Dismissed so a combat pet can be summoned.".clone_into(&mut cc.cosmetic_status);
        self.pet_detail(format!(
            "The cosmetic pet {pet} is dismissed so a combat pet can be summoned."
        ));
        Some(use_essence(
            d.id,
            format!("dismissing the cosmetic pet with the {}", d.name),
        ))
    }

    /// Says `line` in the chat for a press.
    fn press_said(&mut self, line: String) {
        self.fresh.push(line);
    }

    fn summon_pressed<C: From<Command>>(
        &mut self,
        field: &Field,
        c: &Character,
        id: Option<u32>,
        role: PetRole,
    ) -> Option<Action<C>> {
        if let Some(p) = Self::own_pet(field) {
            let line = format!("{} is already out. Despawn it first.", p.name);
            self.press_said(line);
            return None;
        }
        if self.summons.care.heal != Heal::Idle {
            self.press_said("The healing pet's cycle is running.".into());
            return None;
        }
        if busy(c) {
            self.press_said("Busy. Try again in a moment.".into());
            return None;
        }
        let d = match id {
            Some(id) => field.pets.iter().find(|d| d.id == id),
            None => self.chosen_essence(field, role),
        };
        let Some(d) = d.cloned() else {
            let line = format!("No {} pet is ticked.", role.name().to_ascii_lowercase());
            self.press_said(line);
            return None;
        };
        if uses(&d) == 0 {
            self.press_said(format!("The {} has no uses left.", d.name));
            return None;
        }
        let cc = &mut self.summons.care;
        cc.last_summon = d.id;
        if same(&d.name, &self.settings.pet_care.cosmetic_pet) {
            cc.cosmetic_from = d.id;
        }
        cc.sent = true;
        Some(use_essence(
            d.id,
            format!("summoning a pet from the {}", d.name),
        ))
    }

    fn despawn_pressed<C: From<Command>>(
        &mut self,
        field: &Field,
        c: &Character,
        now: Duration,
    ) -> Option<Action<C>> {
        let Some(pet) = Self::own_pet(field).cloned() else {
            self.press_said("No pet is out.".into());
            return None;
        };
        if busy(c) {
            self.press_said("Busy. Try again in a moment.".into());
            return None;
        }
        let Some(d) = self.essence_of(field, &pet).cloned() else {
            self.press_said(format!("The essence of {} is not found.", pet.name));
            return None;
        };
        let again = u64::from(self.settings.pet_care.cosmetic_again.max(5));
        let cc = &mut self.summons.care;
        // A dismiss by hand is not undone at once by keeping the cosmetic pet out.
        cc.cosmetic_next = now + Duration::from_secs(again);
        if d.id == cc.cosmetic_from {
            cc.cosmetic_from = 0;
        }
        cc.sent = true;
        Some(use_essence(
            d.id,
            format!("dismissing {} with the {}", pet.name, d.name),
        ))
    }

    /// The pets for the Pets tab and the Mini Remote.
    pub(in crate::combat) fn pets_now(&self, field: &Field) -> PetsNow {
        let mut essences = Vec::new();
        for d in &field.pets {
            let Some((role, assigned)) = self.pet_role(d) else {
                continue;
            };
            let priority = self.settings.pets.iter().position(|n| same(&d.name, n));
            let chosen = match role {
                PetRole::Combat => priority.is_some(),
                PetRole::Healing => same(&d.name, &self.settings.pet_care.heal_pet),
                PetRole::Cosmetic => same(&d.name, &self.settings.pet_care.cosmetic_pet),
            };
            essences.push(PetEntry {
                device: d.clone(),
                role,
                assigned,
                chosen,
                priority,
            });
        }
        let out =
            Self::own_pet(field).map(|p| (p.clone(), self.essence_of(field, p).map(|d| d.id)));
        let healing = self.summons.care.heal != Heal::Idle;
        let line = match &out {
            Some((p, from)) => {
                let name = from
                    .and_then(|id| field.pets.iter().find(|d| d.id == id))
                    .map_or_else(|| p.name.clone(), |d| d.name.clone());
                Some((name, if healing { "Healing" } else { "Out" }))
            }
            None => self.chosen_essence(field, PetRole::Combat).map(|d| {
                let status = if uses(d) == 0 { "Empty" } else { "Ready" };
                (d.name.clone(), status)
            }),
        };
        PetsNow {
            essences,
            out,
            line,
            heal_status: self.summons.care.heal_status.clone(),
            cosmetic_status: self.summons.care.cosmetic_status.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_move_essences_between_the_ticks_and_the_list_keeps_its_order() {
        let mut s = CombatSettings {
            pets: vec!["A Essence".into(), "B Essence".into(), "C Essence".into()],
            ..CombatSettings::default()
        };
        s.move_pet("C Essence", true);
        assert_eq!(s.pets, ["A Essence", "C Essence", "B Essence"]);
        s.move_pet("A Essence", true);
        assert_eq!(s.pets[0], "A Essence", "the first goes no higher");
        s.pick_pet("B Essence", PetRole::Healing, true);
        assert_eq!(s.pet_care.heal_pet, "B Essence");
        s.set_pet_role("B Essence", Some(PetRole::Cosmetic));
        assert!(
            s.pet_care.heal_pet.is_empty(),
            "a pet is picked under one role"
        );
        assert!(!s.pets.iter().any(|n| n == "B Essence"));
        assert_eq!(s.pet_care.role_set("b essence"), Some(PetRole::Cosmetic));
        s.set_pet_role("B Essence", None);
        assert_eq!(s.pet_care.role_set("B Essence"), None);
        s.pick_pet("A Essence", PetRole::Combat, false);
        assert_eq!(s.pets, ["C Essence"]);
    }

    #[test]
    fn healing_and_cosmetic_pets_are_told_by_their_names() {
        assert!(looks_like_heal_pet("Healing Buddy"));
        assert!(looks_like_heal_pet("Dule Box"));
        assert!(looks_like_cosmetic_pet("Plush Drudge"));
        assert!(is_pet_name("Stamina Crate"));
        assert!(is_pet_name("Fire K'nath Essence (50)"));
        assert!(!is_pet_name("Healing Kit"));
        assert!(pet_of(
            "Ethangar's Fire Banshee",
            "Fire Banshee Essence (250)"
        ));
        assert!(!pet_of("Ethangar's Fire Banshee", "Frost Banshee Essence"));
    }
}
