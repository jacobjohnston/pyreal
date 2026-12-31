//! Starter layouts: one-click sets of rules, each a list of kinds, most wanted first, fitted to
//! the packs a character carries. A pack that already holds a kind keeps it, so few items move;
//! the kinds no pack holds go to the emptiest packs left.

use super::kinds::{self, Class};
use super::packs::Packs;
use super::rules::SortRule;

/// Kinds that share one pack.
pub type Group = &'static [Class];

const COMPONENTS: Group = &[kinds::SPELL_COMPONENT];
const SALVAGE: Group = &[kinds::SALVAGE];
const GEMS_KEYS: Group = &[kinds::GEM, kinds::MANA_STONE, kinds::KEY];
const NOTES: Group = &[kinds::TRADE_NOTE, kinds::MONEY];
const SUPPLIES: Group = &[kinds::HEALING_KIT, kinds::LOCKPICK, kinds::FOOD];
const SCROLLS: Group = &[kinds::SCROLL, kinds::BOOK, kinds::JOURNAL];
const CRAFTING: Group = &[
    kinds::BASE_ALCHEMY,
    kinds::BASE_COOKING,
    kinds::BASE_FLETCHING,
    kinds::CRAFTED_ALCHEMY,
    kinds::CRAFTED_COOKING,
    kinds::CRAFTED_FLETCHING,
    kinds::PLANT,
    kinds::UST,
];
const GEAR: Group = &[
    kinds::ARMOR,
    kinds::CLOTHING,
    kinds::JEWELRY,
    kinds::MELEE_WEAPON,
    kinds::MISSILE_WEAPON,
    kinds::CASTER,
];

/// A one-click set of rules.
#[derive(Debug, PartialEq, Eq)]
pub struct Layout {
    pub name: &'static str,
    /// Who it suits and what it does.
    pub blurb: &'static str,
    pub groups: &'static [Group],
}

/// Each layout, the one to suggest first.
pub static LAYOUTS: [Layout; 4] = [
    Layout {
        name: "Everyday",
        blurb: "A good start: components, gems and keys, salvage, then kits, notes or scrolls in a pack that already holds them.",
        groups: &[COMPONENTS, GEMS_KEYS, SALVAGE, NOTES, SUPPLIES, SCROLLS],
    },
    Layout {
        name: "Hunting",
        blurb: "For hunts: loot gear gets a pack of its own, so the main pack stays free for new loot.",
        groups: &[COMPONENTS, SALVAGE, GEAR, GEMS_KEYS, NOTES, SUPPLIES],
    },
    Layout {
        name: "Crafting",
        blurb: "For tinkers and cooks: salvage and crafting supplies first, then components, gems and kits.",
        groups: &[SALVAGE, CRAFTING, COMPONENTS, GEMS_KEYS, SUPPLIES, SCROLLS],
    },
    Layout {
        name: "Just the basics",
        blurb: "Three packs only: components, salvage, and gems with keys. Everything else stays put.",
        groups: &[COMPONENTS, SALVAGE, GEMS_KEYS],
    },
];

/// The kinds each side pack gets, the top pack first; none for a pack left free.
#[must_use]
pub fn fit(layout: &Layout, packs: &Packs) -> Vec<Option<Group>> {
    let groups = layout.groups;
    let mut given: Vec<Option<usize>> = vec![None; packs.sides.len()];
    let held = |g: usize, p: usize| {
        packs.sides[p]
            .items
            .iter()
            .filter(|i| groups[g].contains(&i.class))
            .count()
    };
    // The pack that holds most of a kind gets it, whatever the kind's place in the list.
    loop {
        let mut best = (0, None);
        for g in (0..groups.len()).filter(|g| !given.contains(&Some(*g))) {
            for (p, _) in given.iter().enumerate().filter(|(_, g)| g.is_none()) {
                let n = held(g, p);
                if n > best.0 {
                    best = (n, Some((g, p)));
                }
            }
        }
        let Some((g, p)) = best.1 else { break };
        given[p] = Some(g);
    }
    // Then the kinds no pack holds, into the packs with the most room.
    let mut free: Vec<usize> = (0..given.len()).filter(|p| given[*p].is_none()).collect();
    let room = |p: usize| {
        packs
            .capacity(p + 1)
            .saturating_sub(packs.sides[p].items.len())
    };
    free.sort_by_key(|p| std::cmp::Reverse(room(*p)));
    let left: Vec<usize> = (0..groups.len())
        .filter(|g| !given.contains(&Some(*g)))
        .collect();
    for (p, g) in free.into_iter().zip(left) {
        given[p] = Some(g);
    }
    given.into_iter().map(|g| g.map(|g| groups[g])).collect()
}

/// The rules the layout makes for these packs, each tied to its pack.
#[must_use]
pub fn rules(layout: &Layout, packs: &Packs) -> Vec<SortRule> {
    fit(layout, packs)
        .into_iter()
        .zip(&packs.sides)
        .enumerate()
        .filter_map(|(i, (group, pack))| {
            let mut r = SortRule::of(i + 1, group?, &[]);
            r.pack_id = pack.id;
            r.pack_note = pack.note();
            Some(r)
        })
        .collect()
}
