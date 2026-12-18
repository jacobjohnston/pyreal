//! Equipment sets: one press takes off what is in the way and puts the set's items on.
//!
//! The server never clears a slot for a wield: a two-hander with a shield on, a second sword in
//! the main hand or a bow beside an off-hand weapon is refused. So [`plan`] works out what must
//! come off and in what order (the off hand before the main hand, the main hand before the new
//! weapon, then the off hand and ammunition, then the rest), and [`SetRun`] sends one request at
//! a time, waiting for the server's answer to each.
//!
//! A character in a fighting stance goes to peace first and back to the stance the new weapons
//! call for at the end. A "too busy" answer is tried again a few times.

use std::collections::VecDeque;

use pyreal_client_contract::view::EquipSet;
use pyreal_primitives::{ObjectId, ServerTime};
use pyreal_rules::slots::loc;

use super::requests::FEEDBACK_CHANNEL;
use super::SplitState;
use crate::combat::{combat_use, CombatMode};
use crate::world::World;
use crate::{Notice, NoticeSink, RequestSink};

/// The main hand's locations.
const MAIN: u32 = loc::MELEE_WEAPON | loc::MISSILE_WEAPON | loc::HELD | loc::TWO_HANDED;
/// `WeenieError::YoureTooBusy`.
const TOO_BUSY: u32 = 0x1D;
/// How long a step waits for the server's answer, in seconds.
const STEP_WAIT: f64 = 5.0;
/// How long after asking for peace the first step goes, in seconds.
const PEACE_SETTLE: f64 = 1.2;
/// How long after a busy answer the step goes again, in seconds, and how many times.
const BUSY_RETRY: f64 = 0.75;
const BUSY_TRIES: u32 = 4;

/// What an item is, for the hands' rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A one-handed melee weapon.
    Melee,
    TwoHanded,
    /// A bow, crossbow or atlatl: it shoots ammunition.
    Launcher,
    /// A thrown weapon.
    Thrown,
    Caster,
    Shield,
    Ammo,
    /// Anything else held, worn or put on.
    Other,
}

/// What the planner knows of an item the character has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub name: String,
    pub kind: Kind,
    /// The ammunition it shoots or is; `0` for none.
    pub ammo_type: u16,
}

/// One request of a swap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Take `item` off into the pack `into`.
    TakeOff { item: ObjectId, into: ObjectId },
    /// Wield or wear `item` at `at`.
    Wield { item: ObjectId, at: u32 },
}

impl Step {
    #[must_use]
    pub const fn item(self) -> ObjectId {
        match self {
            Self::TakeOff { item, .. } | Self::Wield { item, .. } => item,
        }
    }
}

/// What a set needs done, and what it cannot do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// The set's items the character does not have, by name.
    pub missing: Vec<String>,
    /// The set's items that cannot be held with the rest of it, by name.
    pub clash: Vec<String>,
    /// The item that has to come off with no pack to go in; nothing is done then.
    pub full: Option<String>,
}

/// Whether `a` at `la` and `b` at `lb` cannot be worn together, by the server's rules.
fn clashes(a: (&Facts, u32), b: (&Facts, u32)) -> bool {
    let (main, off, ammo) = (
        |l: u32| l & MAIN != 0,
        |l: u32| l & loc::SHIELD != 0,
        |l: u32| l & loc::MISSILE_AMMO != 0,
    );
    let pair = |(x, lx): (&Facts, u32), (y, ly): (&Facts, u32)| {
        if main(lx) && off(ly) {
            // A two-hander, a launcher or a caster takes both hands; an off-hand weapon goes
            // only beside a one-handed melee weapon.
            return matches!(x.kind, Kind::TwoHanded | Kind::Launcher | Kind::Caster)
                || (y.kind != Kind::Shield && lx & (loc::MISSILE_WEAPON | loc::HELD) != 0);
        }
        if main(lx) && ammo(ly) {
            return x.ammo_type != 0 && y.ammo_type != 0 && x.ammo_type != y.ammo_type;
        }
        false
    };
    let (la, lb) = (a.1, b.1);
    if (main(la) && main(lb)) || (off(la) && off(lb)) || (ammo(la) && ammo(lb)) {
        return true;
    }
    if (la | lb) & loc::READY_SLOT == la | lb {
        return pair(a, b) || pair(b, a);
    }
    la & lb != 0
}

/// The order a set's slots are put on in: the main hand, the off hand, ammunition, the rest.
fn order(location: u32) -> u8 {
    if location & MAIN != 0 {
        0
    } else if location & loc::SHIELD != 0 {
        1
    } else if location & loc::MISSILE_AMMO != 0 {
        2
    } else {
        3
    }
}

/// The order things come off in: the off hand, then the main hand, then ammunition, the rest.
fn removal_order(location: u32) -> u8 {
    match order(location) {
        0 => 1,
        1 => 0,
        n => n,
    }
}

/// Plan `set` for a character wearing `worn` (`(item, location)`), with `facts` for every item
/// it has and `packs` the room in each pack in the order things go in (the main pack first).
#[must_use]
pub fn plan(
    set: &EquipSet,
    worn: &[(ObjectId, u32)],
    facts: &dyn Fn(ObjectId) -> Option<Facts>,
    packs: &[(ObjectId, u32)],
) -> Plan {
    let mut out = Plan::default();
    let mut wanted: Vec<_> = set.slots.iter().collect();
    wanted.sort_by_key(|s| order(s.location));
    let fact = |id: ObjectId| {
        facts(id).unwrap_or(Facts {
            name: String::new(),
            kind: Kind::Other,
            ammo_type: 0,
        })
    };
    let mut after: Vec<(ObjectId, u32)> = worn.to_vec();
    let mut placed: Vec<(ObjectId, u32)> = Vec::new();
    let mut wields = Vec::new();
    for slot in wanted {
        let Some(id) = slot.item else {
            // An emptied slot loses what the set does not put there itself.
            after.retain(|(w, l)| l & slot.location == 0 || placed.contains(&(*w, *l)));
            continue;
        };
        let Some(f) = facts(id) else {
            out.missing.push(slot.name.clone());
            continue;
        };
        let at = slot.location;
        if placed
            .iter()
            .any(|(p, pl)| clashes((&fact(*p), *pl), (&f, at)))
        {
            out.clash.push(f.name);
            continue;
        }
        placed.push((id, at));
        if after.contains(&(id, at)) {
            continue;
        }
        after.retain(|(w, l)| *w != id && !clashes((&fact(*w), *l), (&f, at)));
        after.push((id, at));
        wields.push(Step::Wield { item: id, at });
    }
    let mut off: Vec<(ObjectId, u32)> = worn
        .iter()
        .filter(|w| !after.contains(w))
        .copied()
        .collect();
    off.sort_by_key(|(_, l)| removal_order(*l));
    let mut room: Vec<(ObjectId, u32)> = packs.to_vec();
    for (item, _) in off {
        let Some(pack) = room.iter_mut().find(|(_, free)| *free > 0) else {
            out.full = Some(fact(item).name);
            out.steps.clear();
            return out;
        };
        pack.1 -= 1;
        out.steps.push(Step::TakeOff { item, into: pack.0 });
    }
    out.steps.extend(wields);
    out
}

/// Where a set run is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// Not begun: a fighting character goes to peace first.
    Start,
    /// Waiting for the stance to reach peace, asked for at the time.
    Peace(ServerTime),
    Steps,
}

/// A set being put on.
#[derive(Debug, Clone, PartialEq)]
pub struct SetRun {
    pub name: String,
    steps: VecDeque<Step>,
    /// The step the server has not answered yet, and when it went.
    out: Option<(Step, ServerTime)>,
    /// The reason the server gave while the step was out.
    refusal: Option<u32>,
    phase: Phase,
    /// The character was fighting: it goes back to the stance its new weapons call for.
    fighting: bool,
    busy_tries: u32,
    retry_at: Option<ServerTime>,
    missing: Vec<String>,
    clash: Vec<String>,
    /// Something was put on or taken off.
    moved: bool,
}

/// Why a set run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetEnd {
    Done,
    /// Nothing needed doing.
    AlreadyOn,
    /// The named item had to come off and no pack had room.
    PacksFull(String),
    /// The server refused the step on the named item.
    Refused(Step, String),
    /// The server did not answer about the named item.
    NoAnswer(String),
    /// The character stayed busy at the named item.
    Busy(String),
}

impl World {
    /// What the planner knows of `id`, when the character has it.
    fn set_facts(&self, id: ObjectId) -> Option<Facts> {
        let player = self.player?;
        let w = self.weenie(id)?;
        let mine = self.exhaustive_contained_items(player).contains(&id)
            || self
                .inventory(player)
                .is_some_and(|i| i.location_on_object(id) != 0);
        if !mine {
            return None;
        }
        let valid = w.pwd.valid_locations.unwrap_or(0);
        let ammo_type = w.pwd.ammo_type.unwrap_or(0);
        let kind = match w.pwd.combat_use.unwrap_or(combat_use::NONE) {
            _ if w.inq_type() & pyreal_rules::weenie::item_type::CASTER != 0 => Kind::Caster,
            combat_use::TWO_HANDED => Kind::TwoHanded,
            combat_use::MISSILE if ammo_type != 0 => Kind::Launcher,
            combat_use::MISSILE => Kind::Thrown,
            combat_use::AMMO => Kind::Ammo,
            combat_use::SHIELD => Kind::Shield,
            combat_use::MELEE => Kind::Melee,
            _ if valid & loc::MISSILE_AMMO != 0 => Kind::Ammo,
            _ if valid & loc::TWO_HANDED != 0 => Kind::TwoHanded,
            _ if valid & loc::SHIELD != 0 => Kind::Shield,
            _ if valid & loc::MELEE_WEAPON != 0 => Kind::Melee,
            _ => Kind::Other,
        };
        Some(Facts {
            name: w.object_name(crate::weenie::NameType::Singular),
            kind,
            ammo_type,
        })
    }

    /// The room in each of the character's packs, the main pack first.
    fn set_pack_room(&self) -> Vec<(ObjectId, u32)> {
        let Some(player) = self.player else {
            return Vec::new();
        };
        let packs = self
            .inventory(player)
            .map(|i| i.containers.clone())
            .unwrap_or_default();
        std::iter::once(player)
            .chain(packs)
            .map(|c| {
                let cap = self
                    .weenie(c)
                    .and_then(|w| w.pwd.items_capacity)
                    .map_or(0, u32::from);
                let used = self
                    .inventory(c)
                    .map_or(0, |i| u32::try_from(i.items.len()).unwrap_or(u32::MAX));
                (c, cap.saturating_sub(used))
            })
            .collect()
    }

    /// What the character wears, `(item, location)`.
    fn set_worn(&self) -> Vec<(ObjectId, u32)> {
        self.player
            .and_then(|p| self.inventory(p))
            .map(|i| i.placements.iter().map(|p| (p.iid, p.loc)).collect())
            .unwrap_or_default()
    }

    /// Whether a set is being put on.
    #[must_use]
    pub fn equip_set_running(&self) -> bool {
        self.equip_set.is_some()
    }

    /// Start putting on `set`. A press while one is going on does nothing. Answers whether it
    /// started.
    pub fn start_equip_set(&mut self, set: &EquipSet, out: &mut dyn NoticeSink) -> bool {
        if self.equip_set.is_some() || self.player.is_none() {
            return false;
        }
        let plan = plan(
            set,
            &self.set_worn(),
            &|id| self.set_facts(id),
            &self.set_pack_room(),
        );
        let name = set.name.clone();
        if let Some(item) = plan.full {
            self.say_set(out, &packs_full_line(&item, &name));
            return false;
        }
        let fighting = !matches!(
            self.combat.combat_mode,
            CombatMode::NonCombat | CombatMode::Undef
        );
        self.equip_set = Some(SetRun {
            name,
            steps: plan.steps.into_iter().collect(),
            out: None,
            refusal: None,
            phase: Phase::Start,
            fighting: false,
            busy_tries: 0,
            retry_at: None,
            missing: plan.missing,
            clash: plan.clash,
            moved: false,
        });
        if let Some(run) = self.equip_set.as_mut() {
            // Peace first, while there is something to move.
            run.fighting = fighting && !run.steps.is_empty();
        }
        true
    }

    /// Note a refusal while a set's step is out.
    pub fn note_equip_set_refusal(&mut self, reason: u32) {
        if let Some(run) = self.equip_set.as_mut().filter(|r| r.out.is_some()) {
            if run.refusal.is_none() || reason == TOO_BUSY {
                run.refusal = Some(reason);
            }
        }
    }

    /// Whether the server has done `step`.
    fn step_done(&self, step: Step) -> bool {
        let at = self
            .player
            .and_then(|p| self.inventory(p))
            .map_or(0, |i| i.location_on_object(step.item()));
        match step {
            Step::TakeOff { .. } => at == 0,
            Step::Wield { at: want, .. } => at & want != 0,
        }
    }

    /// One frame of the run: peace first, then each step once the last is answered, then back
    /// to fighting.
    pub fn equip_set_step(
        &mut self,
        req: &mut dyn RequestSink,
        out: &mut dyn NoticeSink,
        now: ServerTime,
    ) -> Option<SetEnd> {
        let run = self.equip_set.as_ref()?;
        if self.attack_in_progress {
            return None;
        }
        // Into peace, and a moment for the stance to settle.
        match run.phase {
            Phase::Start if run.fighting => {
                if self.combat.combat_mode != CombatMode::NonCombat {
                    let _ =
                        self.set_combat_mode(req, out, CombatMode::NonCombat, true, true, false);
                }
                self.equip_set.as_mut()?.phase = Phase::Peace(now);
                return None;
            }
            Phase::Peace(at) if now.0 - at.0 < PEACE_SETTLE => return None,
            Phase::Start | Phase::Peace(_) => self.equip_set.as_mut()?.phase = Phase::Steps,
            Phase::Steps => {}
        }
        let run = self.equip_set.as_ref()?;
        if let Some((step, sent)) = run.out {
            if !self.request_lock.is_idle() {
                if now.0 - sent.0 > STEP_WAIT {
                    return Some(self.end_equip_set(
                        req,
                        out,
                        SetEnd::NoAnswer(self.item_name(step.item())),
                    ));
                }
                return None;
            }
            let done = self.step_done(step);
            let busy = run.refusal == Some(TOO_BUSY);
            let tries = run.busy_tries;
            let run = self.equip_set.as_mut()?;
            run.out = None;
            run.refusal = None;
            if done {
                run.moved = true;
                run.busy_tries = 0;
            } else if busy && tries < BUSY_TRIES {
                run.busy_tries += 1;
                run.retry_at = Some(ServerTime(now.0 + BUSY_RETRY));
                run.steps.push_front(step);
            } else if busy {
                return Some(self.end_equip_set(
                    req,
                    out,
                    SetEnd::Busy(self.item_name(step.item())),
                ));
            } else {
                return Some(self.end_equip_set(
                    req,
                    out,
                    SetEnd::Refused(step, self.item_name(step.item())),
                ));
            }
        }
        let run = self.equip_set.as_mut()?;
        if run.retry_at.is_some_and(|at| now.0 < at.0) {
            return None;
        }
        run.retry_at = None;
        let Some(step) = run.steps.pop_front() else {
            let end = if run.moved {
                SetEnd::Done
            } else {
                SetEnd::AlreadyOn
            };
            return Some(self.end_equip_set(req, out, end));
        };
        let sent = match step {
            Step::TakeOff { item, into } => {
                self.attempt_put_in_container(req, out, item, into, 0, now, true)
            }
            Step::Wield { item, at } => {
                let stack = self
                    .weenie(item)
                    .and_then(|w| w.pwd.stack_size)
                    .map_or(1, u32::from);
                self.attempt_wield(
                    req,
                    out,
                    item,
                    at,
                    SplitState::whole_stack(stack),
                    now,
                    true,
                )
            }
        };
        let run = self.equip_set.as_mut()?;
        if sent.is_ok() {
            run.out = Some((step, now));
        } else {
            // The lock is someone else's: the step waits its turn.
            run.steps.push_front(step);
        }
        None
    }

    /// The name of `item` for a line.
    fn item_name(&self, item: ObjectId) -> String {
        self.weenie(item)
            .map(|w| w.object_name(crate::weenie::NameType::Singular))
            .unwrap_or_default()
    }

    fn say_set(&self, out: &mut dyn NoticeSink, text: &str) {
        out.emit(Notice::DisplayString {
            channel: FEEDBACK_CHANNEL,
            text: text.to_owned(),
            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
        });
    }

    /// End the run with its lines, and back to fighting when it began there.
    fn end_equip_set(
        &mut self,
        req: &mut dyn RequestSink,
        out: &mut dyn NoticeSink,
        end: SetEnd,
    ) -> SetEnd {
        let Some(run) = self.equip_set.take() else {
            return end;
        };
        let name = &run.name;
        for item in &run.missing {
            self.say_set(out, &format!("The {item} is not in your packs."));
        }
        for item in &run.clash {
            self.say_set(
                out,
                &format!("The {item} can't be held with the rest of {name}."),
            );
        }
        let partly = !run.missing.is_empty() || !run.clash.is_empty();
        let line = match &end {
            SetEnd::Done if partly => format!("The rest of {name} is equipped."),
            SetEnd::Done => format!("{name} is equipped."),
            SetEnd::AlreadyOn if partly => format!("The rest of {name} was already equipped."),
            SetEnd::AlreadyOn => format!("{name} is already equipped."),
            SetEnd::PacksFull(item) => packs_full_line(item, name),
            SetEnd::Refused(Step::TakeOff { .. }, item) => {
                format!("The {item} could not be taken off. {name} stopped there.")
            }
            SetEnd::Refused(Step::Wield { .. }, item) => {
                format!("The server would not equip the {item}. {name} stopped there.")
            }
            SetEnd::NoAnswer(item) => {
                format!("The server did not answer about the {item}. {name} stopped there.")
            }
            SetEnd::Busy(item) => format!("You stayed busy, so {name} stopped at the {item}."),
        };
        self.say_set(out, &line);
        if run.fighting {
            let (mode, _) = self.get_default_combat_mode(true);
            if mode != CombatMode::NonCombat {
                let _ = self.set_combat_mode(req, out, mode, true, true, false);
            }
        }
        end
    }
}

/// The line for a set stopped by full packs.
fn packs_full_line(item: &str, set: &str) -> String {
    format!("Your packs are full, so the {item} could not be taken off. {set} was not equipped.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_contract::view::EquipSetSlot;

    const PACK: ObjectId = ObjectId(0x5000_0001);
    const SIDE: ObjectId = ObjectId(0x8000_0900);

    /// The items the tests know, by id.
    fn facts(id: ObjectId) -> Option<Facts> {
        let (name, kind, ammo_type) = match id.0 {
            1 => ("Greatsword", Kind::TwoHanded, 0),
            2 => ("Long Sword", Kind::Melee, 0),
            3 => ("Kite Shield", Kind::Shield, 0),
            4 => ("Dagger", Kind::Melee, 0),
            5 => ("Dagger", Kind::Melee, 0),
            6 => ("Shortbow", Kind::Launcher, 1),
            7 => ("Arrow", Kind::Ammo, 1),
            8 => ("Wand", Kind::Caster, 0),
            9 => ("Breastplate", Kind::Other, 0),
            10 => ("Bolt", Kind::Ammo, 2),
            _ => return None,
        };
        Some(Facts {
            name: name.into(),
            kind,
            ammo_type,
        })
    }

    fn wear(id: u32, location: u32) -> EquipSetSlot {
        EquipSetSlot {
            location,
            item: Some(ObjectId(id)),
            name: facts(ObjectId(id)).map_or_else(|| "Lost Ring".into(), |f| f.name),
        }
    }

    fn empty(location: u32) -> EquipSetSlot {
        EquipSetSlot {
            location,
            item: None,
            name: String::new(),
        }
    }

    fn set(slots: Vec<EquipSetSlot>) -> EquipSet {
        EquipSet {
            name: "Test".into(),
            slots,
        }
    }

    fn room() -> Vec<(ObjectId, u32)> {
        vec![(PACK, 10)]
    }

    fn off(item: u32) -> Step {
        Step::TakeOff {
            item: ObjectId(item),
            into: PACK,
        }
    }

    fn on(item: u32, at: u32) -> Step {
        Step::Wield {
            item: ObjectId(item),
            at,
        }
    }

    mod run {
        use super::*;
        use crate::objects::{InventoryPlacement, ObjectInventory};
        use crate::{RecordingRequests, RecordingSink, Request};
        use pyreal_protocol::types::PublicWeenieDesc;

        const PLAYER: ObjectId = ObjectId(1);

        /// A fighting character with a Long Sword (2) and a Kite Shield (3) on and two Daggers
        /// (4, 5) in its pack.
        fn armed() -> World {
            let mut w = World::new();
            let mut add = |id: u32, name: &str, cu: u8, valid: u32| {
                let mut wn = crate::weenie::Weenie::new(ObjectId(id));
                wn.pwd = PublicWeenieDesc {
                    name: name.into(),
                    combat_use: Some(cu),
                    valid_locations: Some(valid),
                    items_capacity: (id == 1).then_some(20),
                    ..PublicWeenieDesc::default()
                };
                wn.valid = true;
                w.tables.weenies.insert(ObjectId(id), wn);
            };
            add(1, "Tester", 0, 0);
            add(2, "Long Sword", combat_use::MELEE, loc::MELEE_WEAPON);
            add(3, "Kite Shield", combat_use::SHIELD, loc::SHIELD);
            add(4, "Dagger", combat_use::MELEE, loc::MELEE_WEAPON);
            add(5, "Dagger", combat_use::MELEE, loc::MELEE_WEAPON);
            let mut inv = ObjectInventory::new(PLAYER);
            inv.items = vec![ObjectId(4), ObjectId(5)];
            inv.placements = vec![placed(2, loc::MELEE_WEAPON), placed(3, loc::SHIELD)];
            w.tables.inventories.insert(PLAYER, inv);
            w.player = Some(PLAYER);
            w.combat.combat_mode = CombatMode::Melee;
            w
        }

        fn placed(id: u32, at: u32) -> InventoryPlacement {
            InventoryPlacement {
                iid: ObjectId(id),
                loc: at,
                priority: 0,
            }
        }

        /// The server's yes to the step out on `item`.
        fn answer(w: &mut World, item: u32, at: Option<u32>) {
            let inv = w.tables.inventories.get_mut(PLAYER).unwrap();
            inv.placements.retain(|p| p.iid != ObjectId(item));
            inv.items.retain(|i| *i != ObjectId(item));
            match at {
                Some(at) => inv.placements.push(placed(item, at)),
                None => inv.items.push(ObjectId(item)),
            }
            w.request_lock.clear();
        }

        /// What went to the server, in short.
        fn sent(req: &RecordingRequests) -> Vec<String> {
            req.0
                .iter()
                .filter_map(|r| match r {
                    Request::ChangeCombatMode(m) => Some(format!("mode {}", m.combat_mode)),
                    Request::PutItemInContainer(m) => Some(format!("off {}", m.item.0)),
                    Request::GetAndWieldItem(m) => Some(format!("on {} {:#x}", m.item.0, m.slot)),
                    _ => None,
                })
                .collect()
        }

        fn lines(out: &RecordingSink) -> Vec<String> {
            out.0
                .iter()
                .filter_map(|n| match n {
                    Notice::DisplayString { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect()
        }

        #[test]
        fn a_fighting_character_goes_to_peace_swaps_one_step_at_a_time_and_fights_again() {
            let mut w = armed();
            let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
            let daggers = EquipSet {
                name: "Dual Daggers".into(),
                slots: vec![wear(4, loc::MELEE_WEAPON), wear(5, loc::SHIELD)],
            };
            let t = |s: f64| ServerTime(10.0 + s);
            assert!(w.start_equip_set(&daggers, &mut out));
            assert!(!w.start_equip_set(&daggers, &mut out), "one at a time");
            w.equip_set_step(&mut req, &mut out, t(0.0));
            assert_eq!(sent(&req), ["mode 1"], "peace first");
            w.equip_set_step(&mut req, &mut out, t(0.5));
            assert_eq!(sent(&req).len(), 1, "the stance settles first");
            w.equip_set_step(&mut req, &mut out, t(1.3));
            assert_eq!(sent(&req)[1], "off 3", "the shield comes off first");
            w.equip_set_step(&mut req, &mut out, t(1.4));
            assert_eq!(sent(&req).len(), 2, "nothing more until the server answers");
            answer(&mut w, 3, None);
            w.equip_set_step(&mut req, &mut out, t(1.5));
            assert_eq!(sent(&req)[2], "off 2");
            // Too busy: the sword is asked for again a moment later.
            w.note_equip_set_refusal(TOO_BUSY);
            w.request_lock.clear();
            w.equip_set_step(&mut req, &mut out, t(1.6));
            w.equip_set_step(&mut req, &mut out, t(1.7));
            assert_eq!(sent(&req).len(), 3);
            w.equip_set_step(&mut req, &mut out, t(2.4));
            assert_eq!(sent(&req)[3], "off 2");
            answer(&mut w, 2, None);
            w.equip_set_step(&mut req, &mut out, t(2.5));
            assert_eq!(sent(&req)[4], "on 4 0x100000");
            answer(&mut w, 4, Some(loc::MELEE_WEAPON));
            w.equip_set_step(&mut req, &mut out, t(2.6));
            assert_eq!(
                sent(&req)[5],
                "on 5 0x200000",
                "the off hand after the main hand"
            );
            answer(&mut w, 5, Some(loc::SHIELD));
            assert_eq!(
                w.equip_set_step(&mut req, &mut out, t(2.7)),
                Some(SetEnd::Done)
            );
            assert_eq!(sent(&req)[6], "mode 2", "back to fighting");
            assert_eq!(lines(&out), ["Dual Daggers is equipped."]);
            assert!(!w.equip_set_running());
        }

        #[test]
        fn a_refused_step_stops_the_set_and_names_the_item() {
            let mut w = armed();
            w.combat.combat_mode = CombatMode::NonCombat;
            let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
            let two = EquipSet {
                name: "Two Daggers".into(),
                slots: vec![
                    wear(4, loc::MELEE_WEAPON),
                    wear(5, loc::SHIELD),
                    wear(99, loc::MISSILE_AMMO),
                ],
            };
            assert!(w.start_equip_set(&two, &mut out));
            w.equip_set_step(&mut req, &mut out, ServerTime(1.0));
            assert_eq!(sent(&req), ["off 3"], "no stance change at peace");
            w.note_equip_set_refusal(0);
            w.request_lock.clear();
            let end = w.equip_set_step(&mut req, &mut out, ServerTime(1.1));
            assert!(matches!(
                end,
                Some(SetEnd::Refused(Step::TakeOff { .. }, _))
            ));
            assert_eq!(
                lines(&out),
                [
                    "The Lost Ring is not in your packs.",
                    "The Kite Shield could not be taken off. Two Daggers stopped there."
                ]
            );
        }

        #[test]
        fn a_step_with_no_answer_gives_up_after_a_while() {
            let mut w = armed();
            w.combat.combat_mode = CombatMode::NonCombat;
            let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
            let s = EquipSet {
                name: "Shieldless".into(),
                slots: vec![empty(loc::SHIELD)],
            };
            w.start_equip_set(&s, &mut out);
            w.equip_set_step(&mut req, &mut out, ServerTime(1.0));
            assert_eq!(w.equip_set_step(&mut req, &mut out, ServerTime(5.0)), None);
            assert_eq!(
                w.equip_set_step(&mut req, &mut out, ServerTime(6.5)),
                Some(SetEnd::NoAnswer("Kite Shield".into()))
            );
        }
    }

    #[test]
    fn a_two_hander_comes_off_before_the_sword_and_then_the_shield_go_on() {
        let p = plan(
            &set(vec![wear(3, loc::SHIELD), wear(2, loc::MELEE_WEAPON)]),
            &[(ObjectId(1), loc::TWO_HANDED)],
            &facts,
            &room(),
        );
        assert_eq!(
            p.steps,
            [off(1), on(2, loc::MELEE_WEAPON), on(3, loc::SHIELD)]
        );
        assert!(p.missing.is_empty() && p.clash.is_empty() && p.full.is_none());
    }

    #[test]
    fn sword_and_shield_to_two_daggers_takes_the_shield_off_first() {
        let p = plan(
            &set(vec![wear(4, loc::MELEE_WEAPON), wear(5, loc::SHIELD)]),
            &[(ObjectId(2), loc::MELEE_WEAPON), (ObjectId(3), loc::SHIELD)],
            &facts,
            &room(),
        );
        assert_eq!(
            p.steps,
            [off(3), off(2), on(4, loc::MELEE_WEAPON), on(5, loc::SHIELD)]
        );
    }

    #[test]
    fn two_daggers_swapped_between_hands_both_come_off_and_go_back_on() {
        let p = plan(
            &set(vec![wear(4, loc::MELEE_WEAPON), wear(5, loc::SHIELD)]),
            &[(ObjectId(5), loc::MELEE_WEAPON), (ObjectId(4), loc::SHIELD)],
            &facts,
            &room(),
        );
        assert_eq!(
            p.steps,
            [off(4), off(5), on(4, loc::MELEE_WEAPON), on(5, loc::SHIELD)]
        );
    }

    #[test]
    fn a_set_already_worn_needs_nothing() {
        let p = plan(
            &set(vec![wear(2, loc::MELEE_WEAPON), wear(3, loc::SHIELD)]),
            &[(ObjectId(2), loc::MELEE_WEAPON), (ObjectId(3), loc::SHIELD)],
            &facts,
            &room(),
        );
        assert!(p.steps.is_empty());
    }

    #[test]
    fn a_missing_item_is_named_and_the_rest_goes_on() {
        let p = plan(
            &set(vec![wear(4, loc::MELEE_WEAPON), wear(99, loc::SHIELD)]),
            &[(ObjectId(2), loc::MELEE_WEAPON), (ObjectId(3), loc::SHIELD)],
            &facts,
            &room(),
        );
        assert_eq!(p.missing, ["Lost Ring"]);
        // The shield the set would have replaced stays, as nothing takes its place.
        assert_eq!(p.steps, [off(2), on(4, loc::MELEE_WEAPON)]);
    }

    #[test]
    fn a_bow_takes_the_shield_off_and_wrong_arrows_with_it() {
        let p = plan(
            &set(vec![wear(6, loc::MISSILE_WEAPON)]),
            &[
                (ObjectId(2), loc::MELEE_WEAPON),
                (ObjectId(3), loc::SHIELD),
                (ObjectId(10), loc::MISSILE_AMMO),
            ],
            &facts,
            &room(),
        );
        assert_eq!(
            p.steps,
            [off(3), off(2), off(10), on(6, loc::MISSILE_WEAPON)]
        );
    }

    #[test]
    fn a_bow_and_its_arrows_keep_matching_arrows_on() {
        let p = plan(
            &set(vec![
                wear(7, loc::MISSILE_AMMO),
                wear(6, loc::MISSILE_WEAPON),
            ]),
            &[(ObjectId(2), loc::MELEE_WEAPON)],
            &facts,
            &room(),
        );
        assert_eq!(
            p.steps,
            [off(2), on(6, loc::MISSILE_WEAPON), on(7, loc::MISSILE_AMMO)]
        );
    }

    #[test]
    fn a_wand_beside_a_shield_is_a_clash_and_the_wand_wins() {
        let p = plan(
            &set(vec![wear(3, loc::SHIELD), wear(8, loc::HELD)]),
            &[],
            &facts,
            &room(),
        );
        assert_eq!(p.clash, ["Kite Shield"]);
        assert_eq!(p.steps, [on(8, loc::HELD)]);
    }

    #[test]
    fn an_emptied_slot_takes_off_what_is_there_and_other_slots_stay() {
        let p = plan(
            &set(vec![wear(2, loc::MELEE_WEAPON), empty(loc::SHIELD)]),
            &[
                (ObjectId(2), loc::MELEE_WEAPON),
                (ObjectId(3), loc::SHIELD),
                (ObjectId(9), loc::CHEST_ARMOR),
            ],
            &facts,
            &room(),
        );
        assert_eq!(p.steps, [off(3)]);
    }

    #[test]
    fn a_full_main_pack_spills_to_a_side_pack_and_full_packs_stop_the_set() {
        let worn = [(ObjectId(2), loc::MELEE_WEAPON), (ObjectId(3), loc::SHIELD)];
        let s = set(vec![wear(1, loc::TWO_HANDED)]);
        let p = plan(&s, &worn, &facts, &[(PACK, 1), (SIDE, 3)]);
        assert_eq!(
            p.steps,
            [
                off(3),
                Step::TakeOff {
                    item: ObjectId(2),
                    into: SIDE
                },
                on(1, loc::TWO_HANDED)
            ]
        );
        let p = plan(&s, &worn, &facts, &[(PACK, 1), (SIDE, 0)]);
        assert_eq!(p.full.as_deref(), Some("Long Sword"));
        assert!(
            p.steps.is_empty(),
            "nothing comes off when not all of it can"
        );
    }

    #[test]
    fn armor_replaces_only_what_covers_the_same_places() {
        let p = plan(
            &set(vec![wear(9, loc::CHEST_ARMOR | loc::UPPER_ARM_ARMOR)]),
            &[
                (ObjectId(2), loc::MELEE_WEAPON),
                (ObjectId(20), loc::CHEST_ARMOR),
                (ObjectId(21), loc::LOWER_LEG_ARMOR),
            ],
            &facts,
            &room(),
        );
        assert_eq!(
            p.steps,
            [off(20), on(9, loc::CHEST_ARMOR | loc::UPPER_ARM_ARMOR)]
        );
    }
}
