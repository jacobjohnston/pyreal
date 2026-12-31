//! The window's rule changes, in its own terms: a pack's chips are the kinds and names its rules
//! hold. A kind or a name sent to a pack leaves the others; Also and Overflow leave it with the
//! pack that has it and add this one for when that is full. Nothing here moves an item.

use super::kinds::{self, Class};
use super::layouts::{self, Layout};
use super::packs::{Packs, SortItem};
use super::rules::{clean, SortRule, MAX_CLASSES, MAX_RULES};
use super::selected::{add, entry_for, name_target, rule_for_pack, Selected};

/// What a change did: whether anything changed, and the line that says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edited {
    pub changed: bool,
    pub text: String,
}

fn nothing(text: impl Into<String>) -> Edited {
    Edited {
        changed: false,
        text: text.into(),
    }
}

fn changed(text: impl Into<String>) -> Edited {
    Edited {
        changed: true,
        text: text.into(),
    }
}

const NOT_CARRIED: &str = "That pack isn't carried now.";
const NO_NAME: &str = "Type part of a name first.";

fn no_room_for_a_rule() -> String {
    format!("There is no room for another rule (the limit is {MAX_RULES}).")
}

fn carried(packs: &Packs, number: usize) -> bool {
    (1..=packs.sides.len()).contains(&number)
}

/// Takes something out of the rules of the packs other than `number`; the packs it left.
fn take_from_others(
    rules: &mut Vec<SortRule>,
    packs: &Packs,
    number: usize,
    mut take: impl FnMut(&mut SortRule) -> bool,
) -> Vec<usize> {
    let mut left = Vec::new();
    rules.retain_mut(|r| {
        let at = r.resolve(packs).0;
        if at == number || !take(r) {
            return true;
        }
        if !left.contains(&at) {
            left.push(at);
        }
        !r.is_empty()
    });
    left
}

/// All of a kind goes to side pack `number`.
pub fn send_kind(rules: &mut Vec<SortRule>, packs: &Packs, number: usize, class: Class) -> Edited {
    if !carried(packs, number) {
        return nothing(NOT_CARRIED);
    }
    let label = kinds::chip(class);
    let pack = packs.label(number);
    let here = |r: &SortRule| r.on && r.resolve(packs).0 == number;
    let already = rules.iter().any(|r| here(r) && r.has_class(class));
    let taken = take_from_others(rules, packs, number, |r| r.remove_class(class));
    if already && taken.is_empty() {
        return nothing(format!("{label} already go to {pack}."));
    }
    if !already {
        let room = |r: &SortRule| here(r) && r.classes.len() < MAX_CLASSES;
        let at = rules
            .iter()
            .position(|r| room(r) && !r.classes.is_empty())
            .or_else(|| rules.iter().position(room));
        if let Some(i) = at {
            rules[i].add_class(class);
        } else if rules.len() < MAX_RULES {
            let mut r = rule_for_pack(packs, number);
            r.add_class(class);
            rules.push(r);
        } else {
            return Edited {
                changed: !taken.is_empty(),
                text: no_room_for_a_rule(),
            };
        }
    }
    let from: Vec<String> = taken
        .into_iter()
        .map(|n| match n {
            0 => "a pack you don't carry".to_owned(),
            n => packs.label(n),
        })
        .collect();
    let from = if from.is_empty() {
        String::new()
    } else {
        format!(" (taken from {})", from.join(", "))
    };
    changed(format!(
        "All {} now go to {pack}{from}. Nothing has moved yet.",
        label.to_lowercase()
    ))
}

/// Side pack `number` takes a kind when the pack that has it is full.
pub fn overflow_kind(
    rules: &mut Vec<SortRule>,
    packs: &Packs,
    number: usize,
    class: Class,
) -> Edited {
    if !carried(packs, number) {
        return nothing(NOT_CARRIED);
    }
    let label = kinds::chip(class);
    let first = rules
        .iter()
        .find(|r| r.on && r.has_class(class))
        .map_or(0, |r| r.resolve(packs).0);
    if first == 0 {
        return nothing(format!(
            "No pack you carry takes {} yet: add the kind to a pack first.",
            label.to_lowercase()
        ));
    }
    if first == number {
        return nothing(format!("{label} already go to {}.", packs.label(number)));
    }
    if rules
        .iter()
        .any(|r| r.on && r.has_class(class) && r.resolve(packs).0 == number)
    {
        return nothing(format!(
            "{} already takes {} when {} is full.",
            packs.label(number),
            label.to_lowercase(),
            packs.label(first)
        ));
    }
    if rules.len() >= MAX_RULES {
        return nothing(no_room_for_a_rule());
    }
    let mut r = rule_for_pack(packs, number);
    r.add_class(class);
    rules.push(r);
    changed(format!(
        "{label} go to {}, and to {} when it is full. Nothing has moved yet.",
        packs.label(first),
        packs.label(number)
    ))
}

/// Items called what this one is called go to side pack `number`.
pub fn send_item(
    rules: &mut Vec<SortRule>,
    packs: &Packs,
    number: usize,
    item: &SortItem,
) -> Edited {
    if !carried(packs, number) {
        return nothing(NOT_CARRIED);
    }
    let entry = entry_for(&item.name);
    if entry.is_empty() {
        return nothing("That item has no name the client can read yet; try again in a moment.");
    }
    let left = take_from_others(rules, packs, number, |r| r.remove_name(&entry));
    let added = add(rules, packs, number, &Selected::Item(item.clone()));
    let pack = packs.label(number);
    if added.changed || (added.there && !left.is_empty()) {
        changed(format!(
            "\"{entry}\" now goes to {pack}. Nothing has moved yet."
        ))
    } else if added.there {
        nothing(format!("\"{entry}\" already goes to {pack}."))
    } else {
        Edited {
            changed: !left.is_empty(),
            text: added.text,
        }
    }
}

/// Items with `text` in their name go to side pack `number`.
pub fn send_name(rules: &mut Vec<SortRule>, packs: &Packs, number: usize, text: &str) -> Edited {
    if !carried(packs, number) {
        return nothing(NOT_CARRIED);
    }
    let entry = clean(text);
    if entry.is_empty() {
        return nothing(NO_NAME);
    }
    let pack = packs.label(number);
    let here = rules
        .iter()
        .find(|r| r.resolve(packs).0 == number && r.has_name(&entry))
        .map(|r| r.on);
    if here == Some(false) {
        return nothing(format!(
            "\"{entry}\" is in a rule of {pack} that is turned off: click it to turn it on."
        ));
    }
    let left = take_from_others(rules, packs, number, |r| r.remove_name(&entry));
    if here.is_some() {
        return if left.is_empty() {
            nothing(format!("\"{entry}\" already goes to {pack}."))
        } else {
            changed(format!(
                "\"{entry}\" now goes to {pack} only. Nothing has moved yet."
            ))
        };
    }
    match name_target(rules, packs, number) {
        Some((i, _)) => {
            rules[i].add_name(&entry);
            changed(format!(
                "Items with \"{entry}\" in their name now go to {pack}. Nothing has moved yet."
            ))
        }
        None if left.is_empty() => nothing(format!("There is no room in {pack}'s rules.")),
        None => changed(format!(
            "\"{entry}\" left the other packs' rules, but {pack}'s rules are full."
        )),
    }
}

/// Side pack `number` takes items with `text` in their name when the pack that has them is full;
/// with no such pack, as [`send_name`].
pub fn overflow_name(
    rules: &mut Vec<SortRule>,
    packs: &Packs,
    number: usize,
    text: &str,
) -> Edited {
    if !carried(packs, number) {
        return nothing(NOT_CARRIED);
    }
    let entry = clean(text);
    if entry.is_empty() {
        return nothing(NO_NAME);
    }
    let first = rules
        .iter()
        .filter(|r| r.on && r.has_name(&entry))
        .map(|r| r.resolve(packs).0)
        .find(|n| *n != 0);
    let Some(first) = first else {
        return send_name(rules, packs, number, &entry);
    };
    if first == number {
        return nothing(format!(
            "\"{entry}\" already goes to {}.",
            packs.label(number)
        ));
    }
    if rules
        .iter()
        .any(|r| r.on && r.has_name(&entry) && r.resolve(packs).0 == number)
    {
        return nothing(format!(
            "{} already takes \"{entry}\" when {} is full.",
            packs.label(number),
            packs.label(first)
        ));
    }
    if rules.len() >= MAX_RULES {
        return nothing(no_room_for_a_rule());
    }
    let mut r = rule_for_pack(packs, number);
    r.add_name(&entry);
    rules.push(r);
    changed(format!(
        "\"{entry}\" goes to {}, and to {} when it is full. Nothing has moved yet.",
        packs.label(first),
        packs.label(number)
    ))
}

/// One entry of a rule: a kind or a part of a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Kind(Class),
    Name(String),
}

/// Takes one entry out of rule `uid`; a rule with nothing left goes.
pub fn remove_entry(rules: &mut Vec<SortRule>, packs: &Packs, uid: u32, entry: &Entry) -> Edited {
    let Some(i) = rules.iter().position(|r| r.uid == uid) else {
        return nothing("That rule is gone already.");
    };
    let pack = match rules[i].resolve(packs).0 {
        0 => "that pack".to_owned(),
        n => packs.label(n),
    };
    let done = match entry {
        Entry::Kind(c) => rules[i].remove_class(*c),
        Entry::Name(n) => rules[i].remove_name(n),
    };
    if !done {
        return nothing("That is gone from the rule already.");
    }
    if rules[i].is_empty() {
        rules.remove(i);
    }
    changed(match entry {
        Entry::Kind(c) => format!("{} no longer go to {pack}.", kinds::chip(*c)),
        Entry::Name(n) => format!("\"{n}\" no longer goes to {pack}."),
    })
}

/// Turns rule `uid` on.
pub fn turn_on(rules: &mut [SortRule], uid: u32) -> Edited {
    match rules.iter_mut().find(|r| r.uid == uid) {
        None => nothing("That rule is gone already."),
        Some(r) if r.on => nothing("That rule is on already."),
        Some(r) => {
            r.on = true;
            changed(format!("Rule turned on: {}.", r.describe()))
        }
    }
}

/// The layout's rules, fitted to the packs carried, replace the character's.
pub fn use_layout(rules: &mut Vec<SortRule>, packs: &Packs, layout: &Layout) -> Edited {
    if packs.sides.is_empty() {
        return nothing("You carry no side packs, so a layout has nowhere to put things.");
    }
    *rules = layouts::rules(layout, packs);
    changed(format!(
        "Rules set from {}. Press Sort now when you're ready.",
        layout.name
    ))
}

/// How long the line after a change shows.
pub const TOAST_MS: i64 = 6000;

/// The line after a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub text: String,
    /// Undo is offered with it.
    pub undo: bool,
    pub until: i64,
}

/// The line showing, and the rules as they were before the last change.
#[derive(Debug, Clone, Default)]
pub struct Session {
    undo: Option<Vec<SortRule>>,
    pub toast: Option<Toast>,
}

impl Session {
    /// Runs a change on the rules, keeps what Undo needs and says what it did.
    pub fn edit(
        &mut self,
        rules: &mut Vec<SortRule>,
        now: i64,
        change: impl FnOnce(&mut Vec<SortRule>) -> Edited,
    ) -> bool {
        let before = rules.clone();
        let done = change(rules);
        if done.changed {
            self.undo = Some(before);
        }
        self.say(done.text, done.changed, now);
        done.changed
    }

    pub fn say(&mut self, text: impl Into<String>, undo: bool, now: i64) {
        self.toast = Some(Toast {
            text: text.into(),
            undo: undo && self.undo.is_some(),
            until: now + TOAST_MS,
        });
    }

    /// Puts the rules back as they were before the last change.
    pub fn undo(&mut self, rules: &mut Vec<SortRule>, now: i64) -> bool {
        let Some(before) = self.undo.take() else {
            return false;
        };
        *rules = before;
        self.say("Rules put back as they were.", false, now);
        true
    }

    /// Drops the line once its time is up.
    pub fn expire(&mut self, now: i64) {
        if self.toast.as_ref().is_some_and(|t| now >= t.until) {
            self.toast = None;
        }
    }
}
