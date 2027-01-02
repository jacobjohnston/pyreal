//! Which scrolls teach a spell the character can learn now: the vendor's Add New Spells and the
//! carried scrolls Learn All New Spells reads.
//!
//! A scroll's spell is in its public description, so stock needs no assessing. The rule is the
//! game's (ACE `Player.CanReadScroll`, and the June 2002 notes): a spell of power 50 to 299
//! (levels 2 to 6) needs its school trained and the skill at its power less 50. Levels 1 and 7 and
//! up need no skill. Add New Spells also leaves out every school the character has not trained.

use std::collections::BTreeSet;

use pyreal_client_contract::view::{LearnableScrolls, SkillEntry};
use pyreal_primitives::ObjectId;

/// Why a scroll is or is not put on the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    New,
    Known,
    /// Its level needs skill and its school is not trained.
    Untrained,
    /// The skill is below what its level needs.
    TooHard,
}

/// The skill a school's spells are cast with: 1 War, 2 Life, 3 Item, 4 Creature, 5 Void.
#[must_use]
pub const fn school_skill(school: u32) -> Option<u32> {
    match school {
        1 => Some(34),
        2 => Some(33),
        3 => Some(32),
        4 => Some(31),
        5 => Some(43),
        _ => None,
    }
}

/// The character's skill for `school`'s spells, when it is trained or specialized.
fn trained(school: u32, skills: &[SkillEntry]) -> Option<&SkillEntry> {
    let id = school_skill(school)?;
    skills.iter().find(|s| s.id == id && s.sac >= 2)
}

/// Whether the character has trained or specialized the skill `school`'s spells are cast with.
/// `None` for a school that has no skill.
#[must_use]
pub fn school_trained(school: u32, skills: &[SkillEntry]) -> Option<bool> {
    school_skill(school)?;
    Some(trained(school, skills).is_some())
}

/// Whether the game lets a spell of `school` and `power` be learned, given the character's skills.
#[must_use]
pub fn verdict(known: bool, school: u32, power: i32, skills: &[SkillEntry]) -> Verdict {
    if known {
        return Verdict::Known;
    }
    if !(50..300).contains(&power) {
        return Verdict::New;
    }
    match trained(school, skills) {
        None => Verdict::Untrained,
        Some(s) if s.effective < power - 50 => Verdict::TooHard,
        Some(_) => Verdict::New,
    }
}

/// `scrolls` (each item and its scroll's spell) sorted by [`verdict`]. A spell not in the table
/// is read, for the game to judge.
#[must_use]
pub fn sort_carried(
    scrolls: &[(ObjectId, u32)],
    spell: &dyn Fn(u32) -> Option<(u32, i32)>,
    skills: &[SkillEntry],
) -> LearnableScrolls {
    let mut out = LearnableScrolls::default();
    for (item, id) in scrolls {
        match spell(*id).map(|(school, power)| verdict(false, school, power, skills)) {
            Some(Verdict::Untrained) => out.untrained += 1,
            Some(Verdict::TooHard) => out.too_low += 1,
            _ => out.read.push(*item),
        }
    }
    out
}

/// The unknown scrolls carried, sorted by [`sort_carried`].
#[must_use]
pub fn learnable_scrolls(
    world: &pyreal_client_model::World,
    hud: &crate::hud::Hud,
) -> LearnableScrolls {
    use pyreal_client_model::inventory::scrolls::scroll_spell;
    let scrolls: Vec<(ObjectId, u32)> = world
        .unknown_scrolls()
        .into_iter()
        .filter_map(|id| Some((id, scroll_spell(&world.weenie(id)?.pwd)?)))
        .collect();
    let spell = |id| {
        let b = hud.spell_table.as_ref()?.spells.get(&id)?;
        Some((b.school, b.power))
    };
    sort_carried(&scrolls, &spell, &hud.skills)
}

/// The game's facts the pick reads.
#[allow(missing_debug_implementations)]
pub struct Facts<'a> {
    /// Whether the character knows a spell; `None` before its description.
    pub known: &'a dyn Fn(u32) -> Option<bool>,
    /// A spell's school and power, from the spell table.
    pub spell: &'a dyn Fn(u32) -> Option<(u32, i32)>,
    pub skills: &'a [SkillEntry],
    /// Spells the character carries an unread scroll of.
    pub carried: &'a BTreeSet<u32>,
    /// Stock rows on the buy list already.
    pub listed: &'a BTreeSet<ObjectId>,
}

/// The rows of `stock` (each item and its scroll's spell) to put on the list: one per spell, in
/// stock order.
#[must_use]
pub fn pick(stock: &[(ObjectId, u32)], f: &Facts<'_>) -> Vec<ObjectId> {
    let mut seen = BTreeSet::new();
    stock
        .iter()
        .filter(|(item, spell)| {
            if f.listed.contains(item) || f.carried.contains(spell) || seen.contains(spell) {
                return false;
            }
            let (Some(known), Some((school, power))) = ((f.known)(*spell), (f.spell)(*spell))
            else {
                return false;
            };
            trained(school, f.skills).is_some()
                && verdict(known, school, power, f.skills) == Verdict::New
                && seen.insert(*spell)
        })
        .map(|(item, _)| *item)
        .collect()
}

/// The open shop's scrolls: whether it stocks any, and those [`pick`] puts on the list.
#[must_use]
pub fn shop_scrolls(
    world: &pyreal_client_model::World,
    hud: &crate::hud::Hud,
) -> (bool, Vec<ObjectId>) {
    use pyreal_client_model::inventory::scrolls::scroll_spell;
    let s = &world.shop;
    let stock: Vec<(ObjectId, u32)> = s
        .stock
        .iter()
        .filter_map(|p| Some((p.iid, scroll_spell(&p.pwd)?)))
        .collect();
    if stock.is_empty() {
        return (false, Vec::new());
    }
    let carried: BTreeSet<u32> = world
        .unknown_scrolls()
        .iter()
        .filter_map(|id| scroll_spell(&world.weenie(*id)?.pwd))
        .collect();
    let listed: BTreeSet<ObjectId> = s.buy_list.iter().map(|(id, _)| *id).collect();
    let known = |spell| world.knows_spell(spell);
    let spell = |id| {
        let b = hud.spell_table.as_ref()?.spells.get(&id)?;
        Some((b.school, b.power))
    };
    let facts = Facts {
        known: &known,
        spell: &spell,
        skills: &hud.skills,
        carried: &carried,
        listed: &listed,
    };
    (true, pick(&stock, &facts))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIFE: u32 = 2;
    const WAR: u32 = 1;

    fn skill(id: u32, sac: u32, effective: i32) -> SkillEntry {
        SkillEntry {
            id,
            name: String::new(),
            description: String::new(),
            icon: None,
            min_level: 0,
            sac,
            level: effective,
            effective,
            vitae: 0,
            formula: Default::default(),
        }
    }

    /// Life Magic specialised at 160, War Magic untrained. Spells 1 to 4 are Life of power 1
    /// (level 1), 150 (level 4), 250 (level 6) and 300 (level 7); spells 5 and 6 are War of power
    /// 50 (level 2) and 1 (level 1).
    fn table(id: u32) -> Option<(u32, i32)> {
        Some(match id {
            1 => (LIFE, 1),
            2 => (LIFE, 150),
            3 => (LIFE, 250),
            4 => (LIFE, 300),
            5 => (WAR, 50),
            6 => (WAR, 1),
            _ => return None,
        })
    }

    fn picked(stock: &[(u32, u32)], known: &[u32], carried: &[u32], listed: &[u32]) -> Vec<u32> {
        let skills = [skill(33, 3, 160), skill(34, 1, 5)];
        let known_set: BTreeSet<u32> = known.iter().copied().collect();
        let carried: BTreeSet<u32> = carried.iter().copied().collect();
        let listed: BTreeSet<ObjectId> = listed.iter().map(|i| ObjectId(*i)).collect();
        let known = |s| Some(known_set.contains(&s));
        let facts = Facts {
            known: &known,
            spell: &table,
            skills: &skills,
            carried: &carried,
            listed: &listed,
        };
        let stock: Vec<(ObjectId, u32)> = stock.iter().map(|(i, s)| (ObjectId(*i), *s)).collect();
        pick(&stock, &facts).iter().map(|i| i.0).collect()
    }

    #[test]
    fn a_scroll_of_an_unknown_spell_of_a_trained_school_is_picked_and_a_known_one_is_not() {
        assert_eq!(picked(&[(10, 1), (11, 2)], &[1], &[], &[]), vec![11]);
    }

    #[test]
    fn a_scroll_of_a_school_not_trained_is_left_out_whatever_its_level() {
        assert_eq!(picked(&[(10, 5), (11, 1)], &[], &[], &[]), vec![11]);
        assert_eq!(picked(&[(10, 6)], &[], &[], &[]), Vec::<u32>::new());
    }

    #[test]
    fn a_level_the_skill_is_too_low_for_is_left_out_and_level_seven_needs_no_skill() {
        // Level 6 needs 200, the character has 160.
        assert_eq!(picked(&[(10, 3), (11, 4)], &[], &[], &[]), vec![11]);
        assert_eq!(
            verdict(false, LIFE, 250, &[skill(33, 2, 160)]),
            Verdict::TooHard
        );
        assert_eq!(
            verdict(false, LIFE, 250, &[skill(33, 2, 200)]),
            Verdict::New
        );
    }

    #[test]
    fn a_row_already_on_the_list_or_a_spell_already_carried_or_repeated_is_left_out() {
        assert_eq!(picked(&[(10, 1), (11, 2)], &[], &[], &[10]), vec![11]);
        assert_eq!(picked(&[(10, 1), (11, 2)], &[], &[2], &[]), vec![10]);
        assert_eq!(picked(&[(10, 1), (11, 1)], &[], &[], &[]), vec![10]);
    }

    #[test]
    fn nothing_is_picked_before_the_character_s_spellbook_is_known() {
        let skills = [skill(33, 3, 160)];
        let empty = BTreeSet::new();
        let listed = BTreeSet::new();
        let known = |_| None;
        let facts = Facts {
            known: &known,
            spell: &table,
            skills: &skills,
            carried: &empty,
            listed: &listed,
        };
        assert!(pick(&[(ObjectId(10), 1)], &facts).is_empty());
    }

    #[test]
    fn learn_all_follows_the_game_s_rule_and_counts_what_it_leaves_out_and_why() {
        let skills = [skill(33, 3, 160), skill(34, 1, 5)];
        // Item 10 Life level 1, 11 Life level 6 (too low), 12 War level 2 (untrained), 13 War
        // level 1 (anyone), 14 Life level 7 (anyone), 15 a spell not in the table.
        let scrolls: Vec<(ObjectId, u32)> = [(10, 1), (11, 3), (12, 5), (13, 6), (14, 4), (15, 99)]
            .into_iter()
            .map(|(i, s)| (ObjectId(i), s))
            .collect();
        let got = sort_carried(&scrolls, &table, &skills);
        assert_eq!(
            got.read,
            [10, 13, 14, 15].map(ObjectId).to_vec(),
            "levels 1 and 7 are for anyone"
        );
        assert_eq!((got.untrained, got.too_low), (1, 1));
        assert_eq!(verdict(false, WAR, 1, &[skill(34, 1, 5)]), Verdict::New);
        assert_eq!(
            verdict(false, WAR, 50, &[skill(34, 1, 5)]),
            Verdict::Untrained
        );
    }
}
