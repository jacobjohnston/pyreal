//! The item selected in the game put into a pack's rules by its name (`/rsort add`).

use super::packs::{Packs, SortItem};
use super::rules::{clean, cmp_listed, rule_for, SortRule, MAX_NAMES, MAX_RULES};

/// What the game has selected, as far as a rule can use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selected {
    Nothing,
    /// The packs are not read yet.
    NoPacks,
    /// A pack or a focus.
    Pack(String),
    /// On the ground, a monster, a worn item.
    Elsewhere(String),
    Item(SortItem),
}

impl Selected {
    /// What object `id`, called `name`, is in the packs; 0 is nothing.
    #[must_use]
    pub fn find(packs: &Packs, id: u32, name: &str) -> Self {
        if id == 0 {
            Self::Nothing
        } else if let Some((_, it)) = packs.find(id) {
            Self::Item(it.clone())
        } else if packs.slots.iter().any(|s| s.id == id) || packs.number_of(id) != 0 {
            Self::Pack(name.to_owned())
        } else {
            Self::Elsewhere(name.to_owned())
        }
    }
}

/// What adding it did: whether a rule changed, and what to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    pub changed: bool,
    /// The pack's rules take it already.
    pub there: bool,
    pub text: String,
}

/// An item's name as a rule holds it: without a count at its end ("Salvaged Iron (100)").
#[must_use]
pub fn entry_for(name: &str) -> String {
    let n = name.trim();
    let bare = n
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once('('))
        .filter(|(before, count)| {
            !before.is_empty() && !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit())
        })
        .map_or(n, |(before, _)| before);
    clean(bare)
}

/// A new rule for side pack `number`, tied to the pack.
#[must_use]
pub(super) fn rule_for_pack(packs: &Packs, number: usize) -> SortRule {
    let mut r = SortRule::new(number);
    if let Some(p) = packs.pack(number) {
        r.pack_id = p.id;
        r.pack_note = p.note();
    }
    r
}

/// Which rule of pack `number` takes one more name: one that lists names already, else a new
/// one, else any with room. `None` when there is no room anywhere; `true` for a new rule.
pub(super) fn name_target(
    rules: &mut Vec<SortRule>,
    packs: &Packs,
    number: usize,
) -> Option<(usize, bool)> {
    let here = |r: &SortRule| r.on && r.resolve(packs).0 == number && r.names.len() < MAX_NAMES;
    if let Some(i) = rules.iter().position(|r| here(r) && !r.names.is_empty()) {
        return Some((i, false));
    }
    if rules.len() < MAX_RULES {
        rules.push(rule_for_pack(packs, number));
        return Some((rules.len() - 1, true));
    }
    rules.iter().position(here).map(|i| (i, false))
}

/// Puts the selected item's name into side pack `number`'s rules. Nothing moves.
pub fn add(rules: &mut Vec<SortRule>, packs: &Packs, number: usize, selected: &Selected) -> Added {
    let refuse = |why: String| Added {
        changed: false,
        there: false,
        text: format!("{why} Nothing was added."),
    };
    let called = |name: &str| {
        if name.is_empty() {
            "The selected object".to_owned()
        } else {
            format!("\"{name}\"")
        }
    };
    let item = match selected {
        Selected::Nothing => {
            return refuse(
                "Nothing is selected. Click an item in your inventory, then try again.".to_owned(),
            )
        }
        Selected::NoPacks => {
            return refuse("Your packs aren't read yet; try again in a moment.".to_owned())
        }
        Selected::Pack(name) => {
            return refuse(format!(
                "{} is a pack, not an item. Select an item inside your packs.",
                called(name)
            ))
        }
        Selected::Elsewhere(name) => {
            return refuse(format!(
                "{} isn't an item in your packs (on the ground, worn, or not yours). Select an item in your inventory.",
                called(name)
            ))
        }
        Selected::Item(it) => it,
    };
    let Some(pack) = packs.pack(number).filter(|_| number > 0) else {
        return refuse(if packs.sides.is_empty() {
            "You carry no side packs.".to_owned()
        } else {
            format!(
                "You don't carry a pack {number} (you have {}).",
                packs.sides.len()
            )
        });
    };
    let entry = entry_for(&item.name);
    if entry.is_empty() {
        return refuse(
            "The selected item has no name the client can read yet; try again in a moment."
                .to_owned(),
        );
    }
    let here = format!("pack {number} ({})", pack.called());
    let whose = |r: &SortRule| match r.resolve(packs).0 {
        0 => "a pack you don't have".to_owned(),
        n => format!("pack {n} ({})", packs.sides[n - 1].called()),
    };
    let before = rule_for(rules, item).cloned();
    let elsewhere = before
        .as_ref()
        .filter(|r| r.resolve(packs).0 != number)
        .map(|r| (whose(r), r.describe()));

    let mut named: Vec<&SortRule> = rules
        .iter()
        .filter(|r| r.resolve(packs).0 == number && r.matches_name(item))
        .collect();
    named.sort_by(|a, b| cmp_listed(a, b));
    if let Some(r) = named.iter().find(|r| r.on).or_else(|| named.first()) {
        let mut text = format!(
            "\"{entry}\" is already in {here}'s rules ({})",
            r.describe()
        );
        text.push_str(if r.on {
            "."
        } else {
            ", but that rule is turned off: turn it on."
        });
        if let Some((pack, rule)) = &elsewhere {
            text += &format!(" But the rule for {pack} ({rule}) comes first and wins.");
        }
        return Added {
            there: true,
            ..refuse(text)
        };
    }
    if let Some(r) = before.as_ref().filter(|_| elsewhere.is_none()) {
        return Added {
            there: true,
            ..refuse(format!(
                "\"{entry}\" already goes to {here} ({}).",
                r.describe()
            ))
        };
    }
    let Some((at, created)) = name_target(rules, packs, number) else {
        return refuse(format!(
            "There is no room in {here}'s rules (the limit of {MAX_RULES} rules is reached and its rules hold {MAX_NAMES} names each)."
        ));
    };
    rules[at].add_name(&entry);
    let mut text = if created {
        format!("Added \"{entry}\" to {here} as a new rule.")
    } else {
        format!(
            "Added \"{entry}\" to {here}'s rule {}.",
            rules[at].describe()
        )
    };
    if let Some((pack, rule)) = elsewhere {
        text += &format!(" It was going to {pack} ({rule}).");
        match rule_for(rules, item).filter(|r| r.resolve(packs).0 != number) {
            Some(r) => {
                text += &format!(
                    " The rule for {} ({}) still wins, as it matches the same way and comes first: change that rule to send the item here.",
                    whose(r),
                    r.describe()
                );
            }
            None => text += " Now it goes here.",
        }
    }
    Added {
        changed: true,
        there: false,
        text,
    }
}
