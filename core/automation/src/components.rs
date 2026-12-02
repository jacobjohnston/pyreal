//! How fast spell components run out: each cast burns each component of its formula by a chance
//! read from the era's tables (the spell's component loss, the component's destruction modifier,
//! and the caster's skill against the spell's power). A budget over a set of casts answers how
//! many rounds the components carried last, what runs out first and what to carry for N rounds.
//!
//! A scarab burns about one cast in a few hundred and a taper most casts, so a count of whole
//! formulas (every component used up on every cast) is wrong by a long way for both. Every bot
//! counts components here: Auto-Buff's rounds, Auto-Heal's casts left, Buff Others' players and
//! the spells Follow and Assist casts.

use std::collections::BTreeMap;

use crate::character::{Character, School, Spell};
use crate::heal::VitalSpell;

/// The tables' fractions are kept in ten-thousandths.
pub const TEN_THOUSAND: f64 = 10_000.0;

/// What the burn model reads of a spell.
pub trait Burns {
    fn id(&self) -> u32;
    /// The school whose skill casts it.
    fn school(&self) -> School;
    /// The spell table's power.
    fn power(&self) -> u32;
    /// The spell table's component loss in ten-thousandths.
    fn component_loss(&self) -> u32;
}

impl Burns for Spell {
    fn id(&self) -> u32 {
        self.id
    }
    fn school(&self) -> School {
        self.family.school
    }
    fn power(&self) -> u32 {
        self.difficulty
    }
    fn component_loss(&self) -> u32 {
        self.component_loss
    }
}

impl Burns for VitalSpell {
    fn id(&self) -> u32 {
        self.id
    }
    fn school(&self) -> School {
        School::Life
    }
    fn power(&self) -> u32 {
        self.difficulty
    }
    fn component_loss(&self) -> u32 {
        self.component_loss
    }
}

/// One component a cast takes, and its chance of burning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub component: u32,
    pub chance: f64,
}

/// One cast and the components it takes.
#[derive(Debug, Clone, PartialEq)]
pub struct Cast {
    pub spell: u32,
    pub slots: Vec<Slot>,
}

/// The chance a cast of `spell` by `c` burns `component`: the spell's component loss, the
/// component's destruction modifier, and the spell's power over the caster's skill (at most 1).
#[must_use]
pub fn burn_chance(c: &Character, spell: &impl Burns, component: u32) -> f64 {
    let cdm = c
        .book
        .catalogue
        .burn
        .get(&component)
        .map_or(1.0, |m| f64::from(*m) / TEN_THOUSAND);
    let skill = f64::from(c.skill(spell.school().skill()).current.max(1));
    let power = f64::from(spell.power());
    let skill_factor = (power / skill).clamp(0.0, 1.0);
    (f64::from(spell.component_loss()) / TEN_THOUSAND * cdm * skill_factor).clamp(0.0, 1.0)
}

/// A cast of `spell` by `c`, its formula as this account casts it.
#[must_use]
pub fn cast_of(c: &Character, spell: &impl Burns) -> Cast {
    let slots = c
        .book
        .formulas
        .get(&spell.id())
        .map(|f| {
            f.iter()
                .map(|comp| Slot {
                    component: *comp,
                    chance: burn_chance(c, spell, *comp),
                })
                .collect()
        })
        .unwrap_or_default();
    Cast {
        spell: spell.id(),
        slots,
    }
}

/// The first component of `spell`'s formula that `c` carries fewer of than the formula lists:
/// the server refuses the cast without them all in hand. `None` when components aren't required.
#[must_use]
pub fn lacking(c: &Character, spell: u32) -> Option<u32> {
    if !c.components_required {
        return None;
    }
    let formula = c.book.formulas.get(&spell).map_or(&[][..], Vec::as_slice);
    formula.iter().copied().find(|comp| {
        let listed = formula.iter().filter(|x| *x == comp).count();
        let have = c.components.get(comp).copied().unwrap_or(0);
        usize::try_from(have).unwrap_or(usize::MAX) < listed
    })
}

/// What one round of casts takes of one component.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Burn {
    /// How many burn on average.
    pub mean: f64,
    /// How far that varies (the sum of each slot's chance times its miss).
    pub variance: f64,
    /// The most one cast of the round needs in hand.
    pub most: u32,
}

impl Burn {
    /// What `rounds` rounds burn at worst but for one time in about a thousand, plus what the
    /// last cast needs in hand.
    #[must_use]
    pub fn cautious(&self, rounds: f64) -> f64 {
        rounds * self.mean + 3.0 * (rounds * self.variance).sqrt() + f64::from(self.most)
    }
}

/// The components a round of casts burns, by component.
#[must_use]
pub fn per_round(casts: &[Cast]) -> BTreeMap<u32, Burn> {
    let mut out: BTreeMap<u32, Burn> = BTreeMap::new();
    for cast in casts {
        let mut in_cast: BTreeMap<u32, u32> = BTreeMap::new();
        for s in &cast.slots {
            let b = out.entry(s.component).or_default();
            b.mean += s.chance;
            b.variance += s.chance * (1.0 - s.chance);
            *in_cast.entry(s.component).or_insert(0) += 1;
        }
        for (comp, n) in in_cast {
            let b = out.entry(comp).or_default();
            b.most = b.most.max(n);
        }
    }
    out
}

/// The sum of several rounds' burns, for a line of rounds of different casts.
#[must_use]
pub fn add(rounds: &[BTreeMap<u32, Burn>]) -> BTreeMap<u32, Burn> {
    let mut out: BTreeMap<u32, Burn> = BTreeMap::new();
    for r in rounds {
        for (comp, b) in r {
            let o = out.entry(*comp).or_default();
            o.mean += b.mean;
            o.variance += b.variance;
            o.most = o.most.max(b.most);
        }
    }
    out
}

/// How many rounds `carried` lasts at `burn`, on average; `None` for a component that never
/// burns.
#[must_use]
pub fn rounds_left(carried: u32, burn: &Burn) -> Option<f64> {
    if burn.mean <= 0.0 {
        return (carried < burn.most).then_some(0.0);
    }
    let usable = f64::from(carried.saturating_sub(burn.most.saturating_sub(1)));
    Some(usable / burn.mean)
}

/// The most whole rounds `carried` is sure to last at `burn`, by [`Burn::cautious`].
#[must_use]
pub fn safe_rounds(carried: u32, burn: &Burn) -> u32 {
    let have = f64::from(carried);
    if burn.cautious(1.0) > have {
        return 0;
    }
    if burn.mean <= 0.0 {
        return u32::MAX;
    }
    // The cautious count only grows with the rounds: the largest n under the carried.
    let (mut lo, mut hi) = (1u32, 1u32);
    while hi < 1 << 20 && burn.cautious(f64::from(hi)) <= have {
        lo = hi;
        hi *= 2;
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if burn.cautious(f64::from(mid)) <= have {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Whether `carried` covers `burn` with room to spare, by [`Burn::cautious`] for one round.
///
/// # Errors
/// The first component it doesn't cover.
pub fn covers(carried: &BTreeMap<u32, u32>, burn: &BTreeMap<u32, Burn>) -> Result<(), u32> {
    for (comp, b) in burn {
        let have = carried.get(comp).copied().unwrap_or(0);
        if f64::from(have) < b.cautious(1.0) {
            return Err(*comp);
        }
    }
    Ok(())
}

/// What to carry of each component for `rounds` rounds at `burn`, rounded up to a tidy number.
#[must_use]
pub fn wanted_for(rounds: u32, burn: &BTreeMap<u32, Burn>) -> BTreeMap<u32, u32> {
    burn.iter()
        .filter(|(_, b)| b.mean > 0.0 || b.most > 0)
        .map(|(comp, b)| {
            let n = b.cautious(f64::from(rounds)).ceil();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let n = n.clamp(0.0, 1e6) as u32;
            let step = if n > 100 { 10 } else { 5 };
            (*comp, n.div_ceil(step) * step)
        })
        .collect()
}

/// The component of `burn` that runs out first and after how many rounds on average; `None` when
/// nothing burns and every cast's components are in hand.
#[must_use]
pub fn least(carried: &BTreeMap<u32, u32>, burn: &BTreeMap<u32, Burn>) -> Option<(u32, f64)> {
    burn.iter()
        .filter_map(|(comp, b)| {
            let have = carried.get(comp).copied().unwrap_or(0);
            rounds_left(have, b).map(|r| (*comp, r))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
}

/// How many casts of `cast` alone `c`'s components last on average, and the one that runs out
/// first; `None` when nothing it takes burns or components aren't required.
#[must_use]
pub fn casts_left(c: &Character, cast: &Cast) -> Option<(u32, f64)> {
    if !c.components_required {
        return None;
    }
    least(&c.components, &per_round(std::slice::from_ref(cast)))
}

/// What a run of casts burns before each component's last use in it: a component burned by the
/// last cast that takes it is gone only after that cast, so its burn there never stops the run.
#[must_use]
pub fn to_finish(casts: &[Cast]) -> BTreeMap<u32, Burn> {
    let mut last: BTreeMap<u32, usize> = BTreeMap::new();
    for (i, cast) in casts.iter().enumerate() {
        for s in &cast.slots {
            last.insert(s.component, i);
        }
    }
    let before: Vec<Cast> = casts
        .iter()
        .enumerate()
        .map(|(i, cast)| Cast {
            spell: cast.spell,
            slots: cast
                .slots
                .iter()
                .map(|s| Slot {
                    component: s.component,
                    chance: if last.get(&s.component) == Some(&i) {
                        0.0
                    } else {
                        s.chance
                    },
                })
                .collect(),
        })
        .collect();
    per_round(&before)
}

/// Each component `carried` lacks for one round of `burn` by [`Burn::cautious`], and by how many.
#[must_use]
pub fn short(carried: &BTreeMap<u32, u32>, burn: &BTreeMap<u32, Burn>) -> Vec<(u32, u32)> {
    burn.iter()
        .filter_map(|(comp, b)| {
            let have = carried.get(comp).copied().unwrap_or(0);
            let need = whole(b.cautious(1.0).ceil());
            (have < need).then(|| (*comp, need - have))
        })
        .collect()
}

/// A count of rounds or casts as a whole number, rounded down.
#[must_use]
pub fn whole(x: f64) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = x.floor().clamp(0.0, 1e9) as u32;
    n
}
