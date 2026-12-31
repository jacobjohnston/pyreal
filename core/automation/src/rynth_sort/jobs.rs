//! Pack jobs: a side pack that holds what another feature picks. An item goes by a name rule
//! first, then by a job that picks it, then by a kind rule. A pack whose job has no answer now
//! changes nothing: what is in it stays, and nothing new goes in.

use std::collections::{BTreeMap, BTreeSet};

use super::packs::{Packs, SortItem};
use super::rules::clean;

/// What a side pack is for, besides its rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum JobKind {
    /// What the loot profile marks Salvage.
    Salvage,
    /// What AutoVendor would sell.
    Sell,
    /// What AutoTrade would give a mule.
    Mule,
}

impl JobKind {
    pub const ALL: [Self; 3] = [Self::Salvage, Self::Sell, Self::Mule];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Salvage => "Salvage",
            Self::Sell => "Sell",
            Self::Mule => "Mule",
        }
    }

    /// How the file says it.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Salvage => "salvage",
            Self::Sell => "sell",
            Self::Mule => "mule",
        }
    }

    #[must_use]
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|k| k.key().eq_ignore_ascii_case(key.trim()))
    }
}

/// A side pack's job, kept by the pack's id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackJob {
    pub kind: JobKind,
    pub pack_id: u32,
    /// The pack's number, used only while the id is not known.
    pub pack: usize,
    /// The mule's name; empty for AutoTrade's `default.utl`.
    pub mule: String,
}

impl PackJob {
    /// The side pack it is on, from 1; 0 when that is not carried.
    #[must_use]
    pub fn resolve(&self, packs: &Packs) -> usize {
        match packs.number_of(self.pack_id) {
            0 if self.pack_id == 0 && (1..=packs.sides.len()).contains(&self.pack) => self.pack,
            n => n,
        }
    }
}

/// The job on side pack `number`.
#[must_use]
pub fn job_on<'a>(jobs: &'a [PackJob], packs: &Packs, number: usize) -> Option<&'a PackJob> {
    jobs.iter().find(|j| j.resolve(packs) == number)
}

/// Sets side pack `number`'s job, `None` for no job; `false` when nothing changed.
pub fn set_job(
    jobs: &mut Vec<PackJob>,
    packs: &Packs,
    number: usize,
    kind: Option<JobKind>,
    mule: &str,
) -> bool {
    if number == 0 {
        return false;
    }
    let Some(pack) = packs.pack(number) else {
        return false;
    };
    let mule = if kind == Some(JobKind::Mule) {
        clean(mule)
    } else {
        String::new()
    };
    let now = job_on(jobs, packs, number).map(|j| (j.kind, j.mule.clone()));
    if now == kind.map(|k| (k, mule.clone())) {
        return false;
    }
    jobs.retain(|j| j.resolve(packs) != number);
    if let Some(kind) = kind {
        jobs.push(PackJob {
            kind,
            pack_id: pack.id,
            pack: number,
            mule,
        });
    }
    true
}

/// The jobs the carried packs have, and the first Mule pack's mule: what to ask for.
#[must_use]
pub fn wanted(jobs: &[PackJob], packs: &Packs) -> (Vec<JobKind>, String) {
    let mut kinds = Vec::new();
    let mut mule = None;
    for j in jobs.iter().filter(|j| j.resolve(packs) != 0) {
        if !kinds.contains(&j.kind) {
            kinds.push(j.kind);
        }
        if j.kind == JobKind::Mule {
            mule.get_or_insert_with(|| j.mule.clone());
        }
    }
    (kinds, mule.unwrap_or_default())
}

/// Which items a job picks, or why that can't be told now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobAnswer {
    Picks {
        items: BTreeSet<u32>,
        /// The profile that picked them.
        by: String,
    },
    Unknown(String),
}

pub type JobAnswers = BTreeMap<JobKind, JobAnswer>;

/// The carried packs' jobs and their answers, for one pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobPlan {
    /// Side pack n's job is at n; 0 is the main pack, which has none.
    pub packs: Vec<Option<JobKind>>,
    pub answers: JobAnswers,
}

impl JobPlan {
    /// `None` when no carried pack has a job.
    #[must_use]
    pub fn new(jobs: &[PackJob], packs: &Packs, answers: JobAnswers) -> Option<Self> {
        let mut by_pack = vec![None; packs.sides.len() + 1];
        for j in jobs {
            let n = j.resolve(packs);
            if n > 0 && by_pack[n].is_none() {
                by_pack[n] = Some(j.kind);
            }
        }
        by_pack.iter().any(Option::is_some).then_some(Self {
            packs: by_pack,
            answers,
        })
    }

    /// Pack `number` has a job with no answer: what is in it stays.
    #[must_use]
    pub fn frozen(&self, number: usize) -> bool {
        self.packs
            .get(number)
            .copied()
            .flatten()
            .is_some_and(|k| !matches!(self.answers.get(&k), Some(JobAnswer::Picks { .. })))
    }

    /// The packs whose job picks the item, top pack first.
    pub fn packs_for<'a>(
        &'a self,
        item: &'a SortItem,
    ) -> impl Iterator<Item = (usize, JobKind)> + 'a {
        self.packs.iter().enumerate().filter_map(|(n, k)| {
            let k = (*k)?;
            match self.answers.get(&k) {
                Some(JobAnswer::Picks { items, .. }) if items.contains(&item.id) => Some((n, k)),
                _ => None,
            }
        })
    }
}
