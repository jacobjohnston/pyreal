//! RynthSort's own checks, over hand-made packs and a pretend server.

mod order;
mod plan;
mod rules;
mod run;
mod screen;

use std::collections::VecDeque;

use super::jobs::{JobAnswer, JobAnswers, JobKind};
use super::kinds;
use super::moves::{Observed, Refusal};
use super::packs::{Packs, SortItem, SortPack, SortSlot};
use super::plan::{MoveKind, Options, Pass, Planner, Scope, SortMove};
use super::rules::SortRule;
use super::{GateInputs, SortWorld};

pub const ME: u32 = 0x5000_0001;
pub const SACK: u32 = 0x8000_0010;
pub const POUCH: u32 = 0x8000_0020;

pub fn item(id: u32, name: &str, class: kinds::Class) -> SortItem {
    SortItem {
        id,
        name: name.into(),
        class,
        wcid: 0,
        stack: 1,
        max_stack: 1,
    }
}

pub fn stack(id: u32, name: &str, class: kinds::Class, n: u32, max: u32) -> SortItem {
    SortItem {
        stack: n,
        max_stack: max,
        ..item(id, name, class)
    }
}

pub fn gem(id: u32, name: &str) -> SortItem {
    item(id, name, kinds::GEM)
}

pub fn pack(id: u32, name: &str, items: Vec<SortItem>) -> SortPack {
    SortPack {
        id,
        name: name.into(),
        capacity: 24,
        items,
        column: 0,
    }
}

/// A sack and a pouch besides the main pack.
pub fn packs(main: Vec<SortItem>, sack: Vec<SortItem>, pouch: Vec<SortItem>) -> Packs {
    let mut p = Packs {
        main: SortPack {
            capacity: 102,
            ..pack(ME, "", main)
        },
        sides: vec![pack(SACK, "Sack", sack), pack(POUCH, "Pouch", pouch)],
        slots: [SACK, POUCH]
            .map(|id| SortSlot {
                id,
                capacity: Some(24),
            })
            .to_vec(),
        ..Packs::default()
    };
    p.order_by_column(&[SACK, POUCH]);
    p
}

/// `n` gems with ids from `first`.
pub fn gems(n: u32, first: u32) -> Vec<SortItem> {
    (0..n)
        .map(|i| gem(first + i, &format!("Gem {:03}", first + i)))
        .collect()
}

/// A sort of the packs asked for now, with nothing held.
pub fn plan(p: &mut Planner, packs: &Packs, rules: &[SortRule], scope: Scope) -> Vec<SortMove> {
    plan_with(p, packs, rules, scope, Options::default(), &|_| false)
}

pub fn plan_with(
    p: &mut Planner,
    packs: &Packs,
    rules: &[SortRule],
    scope: Scope,
    options: Options<'_>,
    held: &dyn Fn(u32) -> bool,
) -> Vec<SortMove> {
    p.plan(Pass {
        packs,
        rules,
        scope,
        force: true,
        now: 0,
        settle_ms: 5000,
        options,
        held,
    })
}

/// A server that does what it is sent, unless told to answer otherwise.
#[derive(Default)]
pub struct Server {
    pub packs: Option<Packs>,
    pub gate: GateInputs,
    pub sent: Vec<SortMove>,
    /// How the next moves are answered: `None` for silence.
    pub answers: VecDeque<Option<Refusal>>,
    pub jobs: JobAnswers,
}

impl Server {
    pub fn new(packs: Packs) -> Self {
        Self {
            packs: Some(packs),
            ..Self::default()
        }
    }

    pub fn now(&self) -> &Packs {
        self.packs.as_ref().expect("packs")
    }

    pub fn names_in(&self, number: usize) -> Vec<String> {
        let p = self.now().pack(number).expect("a carried pack");
        p.items.iter().map(|i| i.name.to_string()).collect()
    }

    /// Takes an item out of the packs, as the player's hand would.
    pub fn take(&mut self, id: u32) -> SortItem {
        let p = self.packs.as_mut().expect("packs");
        for pack in std::iter::once(&mut p.main).chain(&mut p.sides) {
            if let Some(i) = pack.items.iter().position(|i| i.id == id) {
                return pack.items.remove(i);
            }
        }
        panic!("item {id:#x} is in no pack");
    }

    pub fn pack_mut(&mut self, id: u32) -> &mut SortPack {
        let p = self.packs.as_mut().expect("packs");
        std::iter::once(&mut p.main)
            .chain(&mut p.sides)
            .find(|p| p.id == id)
            .expect("a carried pack")
    }
}

impl SortWorld for Server {
    fn packs(&mut self) -> Option<Packs> {
        self.packs.clone()
    }

    fn gate(&mut self, _: i64) -> GateInputs {
        self.gate
    }

    fn send(&mut self, mv: &SortMove) -> bool {
        self.sent.push(mv.clone());
        if !self.answers.is_empty() {
            return true;
        }
        let mut it = self.take(mv.item.id);
        let pack = self.pack_mut(mv.dest_id);
        if let Some(into) = pack.items.iter_mut().find(|i| i.id == mv.merge_into) {
            let room = into.max_stack - into.stack;
            let moved = room.min(it.stack);
            into.stack += moved;
            it.stack -= moved;
            if it.stack > 0 {
                self.pack_mut(mv.from_id).items.push(it);
            }
        } else {
            assert_ne!(mv.kind, MoveKind::Stack, "joins a stack that is there");
            let at = mv.place.unwrap_or(0).min(pack.items.len());
            pack.items.insert(at, it);
        }
        true
    }

    fn observe(&mut self, mv: &SortMove) -> Observed {
        let refusal = self.answers.pop_front().flatten();
        let p = self.now();
        match p.find(mv.item.id) {
            None => Observed::default(),
            Some((n, it)) => {
                let pack = p.pack(n).expect("a carried pack");
                Observed {
                    exists: true,
                    container: Some(pack.id),
                    worn: false,
                    stack: it.stack,
                    slot: (pack.id == mv.dest_id)
                        .then(|| pack.items.iter().position(|i| i.id == it.id))
                        .flatten(),
                    refusal,
                }
            }
        }
    }

    fn ask_jobs(&mut self, _: &Packs, wanted: &[JobKind], _: &str, _: i64) -> JobAnswers {
        wanted
            .iter()
            .map(|k| {
                let none = || JobAnswer::Unknown("no loot profile is loaded".to_owned());
                (*k, self.jobs.get(k).cloned().unwrap_or_else(none))
            })
            .collect()
    }
}
