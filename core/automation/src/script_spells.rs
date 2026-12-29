//! A script's choice of the attack and heal spells: RynthAi's combat hook (`CombatHook`,
//! `CombatManager.ScriptHook` and `BuffManager.ScriptHook`; RynthSuite, MIT, Copyright (c) 2025
//! tombohar).
//!
//! Auto-Combat and Auto-Heal keep the target, the stance and the pace. When one is about to cast it
//! asks the script that holds the kind, waits until the deadline at most, checks the answer as its
//! own cast is checked, and casts it. With no script, no answer or a bad one it chooses as ever.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use crate::character::Character;
use crate::combat::{Field, SpellKind};

/// How long a script has to choose an attack, and a heal.
const ATTACK_WAIT: Duration = Duration::from_secs(1);
const HEAL_WAIT: Duration = Duration::from_millis(750);
/// An answer this long past its deadline is stale, and the script is asked again.
const STALE: Duration = Duration::from_secs(1);

/// What a script chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Attack,
    Heal,
}

impl Kind {
    pub const ALL: [Self; 2] = [Self::Attack, Self::Heal];

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Attack => "attack",
            Self::Heal => "heal",
        }
    }

    #[must_use]
    pub fn from_key(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == word)
    }

    const fn wait(self) -> Duration {
        match self {
            Self::Attack => ATTACK_WAIT,
            Self::Heal => HEAL_WAIT,
        }
    }
}

/// A cast of a script's choosing: its request's number, and when it went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cast {
    pub seq: u32,
    pub spell: u32,
    pub target: u32,
    pub at: Duration,
    /// The server's answer, 0 for done; `None` while it is out, or when none came.
    pub error: Option<u32>,
}

/// What a script is asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub seq: u32,
    pub kind: Kind,
    /// The monster fought; for a heal only told, 0 with none.
    pub target: u32,
    /// Its share of health.
    pub target_health: Option<f32>,
    /// The character's vitals in percent.
    pub health: Option<u32>,
    pub stamina: Option<u32>,
    pub mana: Option<u32>,
    /// The line health is under, for a heal.
    pub heal_line: u32,
    pub in_combat: bool,
    pub deadline: Duration,
    /// The monsters that may be fought, nearest first, with the meters to each.
    pub monsters: Vec<(u32, f32)>,
    pub last: Option<Cast>,
    pub pending: Option<Cast>,
}

/// A script's answer. Spell 0 leaves the choice to the automation, and target 0 is the monster
/// fought, or for a heal the character.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pick {
    pub spell: u32,
    pub target: u32,
    /// It strikes an area: nothing is judged by it.
    pub area: bool,
    /// It is not meant to do damage: nothing is judged by it.
    pub no_judge: bool,
}

/// What the one that asks does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// It chooses for itself; `late` when the script did not answer in time.
    Own {
        late: bool,
    },
    Wait,
    /// Check it, then [`ScriptSpells::sent`] or [`ScriptSpells::rejected`].
    Cast(Pick),
}

#[derive(Debug)]
pub(crate) struct Open {
    request: Request,
    /// It went to the script.
    told: bool,
    pick: Option<Pick>,
}

#[derive(Debug, Default)]
pub(crate) struct Slot {
    owner: Option<String>,
    pub(crate) open: Option<Open>,
    last: Option<Cast>,
    pending: Option<Cast>,
}

/// The fight as Auto-Combat last saw it.
#[derive(Debug, Clone, Default)]
struct Fight {
    target: u32,
    health: Option<f32>,
    monsters: Vec<(u32, f32)>,
    field: Option<Arc<Field>>,
}

#[derive(Debug, Default)]
pub(crate) struct Inner {
    pub(crate) slots: BTreeMap<Kind, Slot>,
    seq: u32,
    fight: Fight,
}

/// The hold scripts have on the spells, shared by Auto-Combat, Auto-Heal and the client.
#[derive(Debug, Clone, Default)]
pub struct ScriptSpells(pub(crate) Rc<RefCell<Inner>>);

impl ScriptSpells {
    /// `owner` holds `kinds` and no other. The kinds it holds now: one another holds stays that
    /// one's.
    pub fn take(&self, owner: &str, kinds: &[Kind]) -> Vec<Kind> {
        let mut s = self.0.borrow_mut();
        let mut held = Vec::new();
        for k in Kind::ALL {
            let slot = s.slots.entry(k).or_default();
            let mine = slot.owner.as_deref() == Some(owner);
            if kinds.contains(&k) {
                if slot.owner.is_none() {
                    *slot = Slot {
                        owner: Some(owner.to_owned()),
                        ..Slot::default()
                    };
                }
                if mine || slot.owner.as_deref() == Some(owner) {
                    held.push(k);
                }
            } else if mine {
                *slot = Slot::default();
            }
        }
        held
    }

    /// Whoever holds `kind`.
    #[must_use]
    pub fn owner(&self, kind: Kind) -> Option<String> {
        self.0.borrow().slots.get(&kind)?.owner.clone()
    }

    #[must_use]
    pub fn held(&self, kind: Kind) -> bool {
        let s = self.0.borrow();
        s.slots.get(&kind).is_some_and(|s| s.owner.is_some())
    }

    fn any(&self) -> bool {
        Kind::ALL.into_iter().any(|k| self.held(k))
    }

    /// The requests no script was told of yet, each with its owner.
    #[must_use]
    pub fn asked(&self) -> Vec<(String, Request)> {
        let mut s = self.0.borrow_mut();
        let new = s.slots.values_mut().filter_map(|slot| {
            let owner = slot.owner.clone()?;
            let open = slot.open.as_mut().filter(|o| !o.told)?;
            open.told = true;
            Some((owner, open.request.clone()))
        });
        new.collect()
    }

    /// `owner`'s answer to request `seq`; false when it came too late.
    pub fn answer(&self, owner: &str, kind: Kind, seq: u32, pick: Pick, now: Duration) -> bool {
        let mut s = self.0.borrow_mut();
        let slot = s.slots.entry(kind).or_default();
        if slot.owner.as_deref() != Some(owner) {
            return false;
        }
        let open = slot.open.as_mut();
        let Some(o) =
            open.filter(|o| o.request.seq == seq && o.pick.is_none() && now <= o.request.deadline)
        else {
            return false;
        };
        o.pick = Some(pick);
        true
    }

    /// The fight now, while a script chooses anything of it.
    pub(crate) fn see(
        &self,
        target: u32,
        health: Option<f32>,
        field: Option<&Arc<Field>>,
        monsters: impl FnOnce() -> Vec<(u32, f32)>,
    ) {
        if self.any() {
            let fight = Fight {
                target,
                health,
                monsters: monsters(),
                field: field.cloned(),
            };
            self.0.borrow_mut().fight = fight;
        }
    }

    /// Nothing is fought.
    pub(crate) fn no_fight(&self) {
        self.0.borrow_mut().fight = Fight::default();
    }

    /// Whether the script is still to answer, or its answer to be cast.
    pub(crate) fn open(&self, kind: Kind) -> bool {
        let s = self.0.borrow();
        s.slots.get(&kind).is_some_and(|s| s.open.is_some())
    }

    /// One step of asking for `kind`: the first asks, and the next ones wait for the answer.
    pub fn ask(
        &self,
        kind: Kind,
        c: Option<&Character>,
        heal_line: u32,
        in_combat: bool,
        now: Duration,
    ) -> Outcome {
        let mut inner = self.0.borrow_mut();
        let Inner { slots, seq, fight } = &mut *inner;
        let Some(slot) = slots.get_mut(&kind).filter(|s| s.owner.is_some()) else {
            return Outcome::Own { late: false };
        };
        // Another monster is fought now, or it was asked too long ago: it is asked anew. A heal's
        // target is only told, so a change of it does not hold the heal up.
        if slot.open.as_ref().is_some_and(|o| {
            (kind == Kind::Attack && o.request.target != fight.target)
                || now > o.request.deadline + STALE
        }) {
            slot.open = None;
        }
        let Some(open) = slot.open.as_ref() else {
            *seq = seq.wrapping_add(1).max(1);
            let percent = |v: fn(&Character) -> (u32, u32)| {
                c.map(v)
                    .filter(|(_, most)| *most > 0)
                    .and_then(|(now, most)| {
                        u32::try_from(u64::from(now) * 100 / u64::from(most)).ok()
                    })
            };
            slot.open = Some(Open {
                request: Request {
                    seq: *seq,
                    kind,
                    target: fight.target,
                    target_health: fight.health,
                    health: percent(|c| c.health),
                    stamina: percent(|c| c.stamina),
                    mana: percent(|c| c.mana),
                    heal_line,
                    in_combat,
                    deadline: now + kind.wait(),
                    monsters: fight.monsters.clone(),
                    last: slot.last,
                    pending: slot.pending,
                },
                told: false,
                pick: None,
            });
            return Outcome::Wait;
        };
        match open.pick {
            Some(p) if p.spell != 0 => Outcome::Cast(p),
            Some(_) => {
                slot.open = None;
                Outcome::Own { late: false }
            }
            None if now > open.request.deadline => {
                slot.open = None;
                Outcome::Own { late: true }
            }
            None => Outcome::Wait,
        }
    }

    /// The answer can't be cast: the one that asked chooses for itself.
    pub(crate) fn rejected(&self, kind: Kind) {
        if let Some(s) = self.0.borrow_mut().slots.get_mut(&kind) {
            s.open = None;
        }
    }

    /// The answer went out as a cast.
    pub(crate) fn sent(&self, kind: Kind, spell: u32, target: u32, now: Duration) {
        if let Some(s) = self.0.borrow_mut().slots.get_mut(&kind) {
            // One still out when the next goes had no answer.
            if let Some(p) = s.pending.take() {
                s.last = Some(p);
            }
            if let Some(o) = s.open.take() {
                s.pending = Some(Cast {
                    seq: o.request.seq,
                    spell,
                    target,
                    at: now,
                    error: None,
                });
            }
        }
    }

    /// The server's word on the cast that is out.
    pub(crate) fn settled(&self, kind: Kind, answer: &crate::activity::Answer) {
        use crate::activity::Answer;
        if let Some(s) = self.0.borrow_mut().slots.get_mut(&kind) {
            let Some(mut p) = s.pending.take() else {
                return;
            };
            // One that never went is no cast.
            if answer.gave_way() || matches!(answer, Answer::Refused(_)) {
                return;
            }
            p.error = match answer {
                Answer::Done => Some(0),
                other => other.code(),
            };
            s.last = Some(p);
        }
    }

    /// Spell `id`'s name and mana, for a spell the character knows.
    pub(crate) fn known(&self, id: u32, c: &Character) -> Option<(String, u32)> {
        if !c.book.knows(id) {
            return None;
        }
        let s = self.0.borrow();
        let field = s.fight.field.as_deref();
        let fights = field.and_then(|f| f.spells.iter().find(|sp| sp.id == id));
        let all = &c.book.catalogue;
        Some(
            fights
                .map(|sp| (sp.name.clone(), sp.mana))
                .or_else(|| all.vital_spells.get(&id).map(|s| (s.name.clone(), s.mana)))
                .or_else(|| {
                    let other = all.other_vital_spells.get(&id);
                    other.map(|s| (s.name.clone(), s.mana))
                })
                .or_else(|| all.spells.get(&id).map(|s| (s.name.clone(), s.mana)))
                .unwrap_or_else(|| (format!("spell {id}"), 0)),
        )
    }

    /// Whether `id` may be cast at: the monster fought, or another that may be.
    pub(crate) fn may_target(&self, id: u32) -> bool {
        let s = self.0.borrow();
        id != 0 && (s.fight.target == id || s.fight.monsters.iter().any(|(m, _)| *m == id))
    }

    /// Whether spell `id` takes a vital from its target and gives it to the caster.
    pub(crate) fn drains(&self, id: u32) -> bool {
        let s = self.0.borrow();
        s.fight.field.as_deref().is_some_and(|f| {
            f.spells
                .iter()
                .any(|sp| sp.id == id && matches!(sp.kind, SpellKind::Drain(_)))
        })
    }
}
