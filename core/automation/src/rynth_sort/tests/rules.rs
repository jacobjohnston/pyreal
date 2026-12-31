//! Rules, kinds, the pack fix, layouts and the window's rule changes.

use super::*;
use crate::rynth_sort::command::SortCommand;
use crate::rynth_sort::edits::{self, Entry, Session};
use crate::rynth_sort::fix;
use crate::rynth_sort::layouts::{fit, rules as layout_rules, LAYOUTS};
use crate::rynth_sort::rules::{rule_for, MAX_CLASSES, MAX_NAMES, MAX_RULES};
use crate::rynth_sort::selected::{add, entry_for, Selected};
use crate::rynth_sort::Verb;

#[test]
fn a_name_beats_a_kind_and_the_first_saved_wins_between_equals() {
    let rules = [
        SortRule::of(1, &[kinds::GEM], &[]),
        SortRule::of(2, &[kinds::GEM], &["opal"]),
    ];
    let to = |it: &SortItem| rule_for(&rules, it).map(|r| r.pack);
    assert_eq!(to(&gem(1, "Black Opal")), Some(2), "whatever the case");
    assert_eq!(to(&gem(1, "Ruby")), Some(1));
    assert_eq!(to(&item(1, "Sword", kinds::MELEE_WEAPON)), None);
    let mut off = rules.clone();
    off[1].on = false;
    assert_eq!(
        rule_for(&off, &gem(1, "Black Opal")).map(|r| r.pack),
        Some(1)
    );
}

#[test]
fn a_rule_holds_only_so_much_and_no_entry_twice() {
    let mut r = SortRule::new(1);
    assert!(r.add_name("  Opal "));
    assert!(!r.add_name("OPAL"), "the same name");
    assert!(!r.add_name("   "));
    assert_eq!(r.names, ["Opal"]);
    for i in 0..40 {
        r.add_name(&format!("n{i}"));
        r.add_class(i);
    }
    assert_eq!((r.names.len(), r.classes.len()), (MAX_NAMES, MAX_CLASSES));
    r.names.clear();
    r.add_name(&"x".repeat(100));
    assert_eq!(r.names[0].len(), 64);
}

#[test]
fn kinds_are_told_by_type_then_bits_then_name() {
    use kinds::classify;
    assert_eq!(classify(0x1000, 0, "Taper"), kinds::SPELL_COMPONENT);
    assert_eq!(classify(0x800, 0, "Ruby"), kinds::GEM);
    assert_eq!(classify(0x4000_0000, 0, "Salvaged Iron"), kinds::SALVAGE);
    assert_eq!(
        classify(0x80, 0x1_0000, "Peerless Healing Kit"),
        kinds::HEALING_KIT
    );
    assert_eq!(classify(0x80, 0x2_0000, "Lockpick"), kinds::LOCKPICK);
    assert_eq!(classify(0x2000, 0, "Scroll of Strength"), kinds::SCROLL);
    assert_eq!(classify(0x2000, 0, "Diary"), kinds::BOOK);
    assert_eq!(classify(0x200, 0, "Foci of Strife"), kinds::FOCI);
    assert_eq!(classify(0x80, 0x8000, "Stew"), kinds::FOOD);
    assert_eq!(classify(0, 0x8000, "Stew"), kinds::FOOD);
    assert_eq!(classify(0x10, 0x1_0000, "Drudge"), kinds::MONSTER);
    assert_eq!(classify(0, 0, ""), kinds::UNKNOWN);
}

#[test]
fn what_kinds_are_called() {
    assert_eq!(kinds::label(kinds::CASTER), "Wand Staff Orb");
    assert_eq!(kinds::chip(kinds::SPELL_COMPONENT), "Spell components");
    assert_eq!(kinds::chip(kinds::MANA_STONE), "Mana stones");
}

#[test]
fn a_rule_follows_its_pack_and_falls_back_on_the_number() {
    let p = packs(vec![], vec![], vec![]);
    let mut r = SortRule::of(1, &[kinds::GEM], &[]);
    assert_eq!(r.resolve(&p), (1, false));
    r.pack_id = POUCH;
    assert_eq!(r.resolve(&p), (2, false), "the pack itself wins");
    r.pack_id = 0x8000_0099;
    assert_eq!(r.resolve(&p), (1, true), "its own pack isn't carried");
    r.pack = 7;
    assert_eq!(r.resolve(&p), (0, false));
}

#[test]
fn imported_numbers_count_foci_and_are_fixed_once() {
    let mut p = packs(vec![], vec![gem(9, "Ruby")], vec![]);
    p.slots.insert(
        0,
        SortSlot {
            id: 0x8000_0001,
            capacity: Some(0),
        },
    );
    assert!(fix::ready(&p));
    // As the script saved them: slot 1 is the focus, slot 3 the pouch.
    let script = vec![
        SortRule::of(1, &[kinds::KEY], &[]),
        SortRule::of(3, &[kinds::GEM], &[]),
    ];
    let mut rules = script.clone();
    rules.push(SortRule::of(2, &[kinds::FOOD], &[]));
    assert_eq!(fix::apply(&mut rules, &p, true, Some(&script)), (2, 3));
    assert_eq!(rules[0].pack_id, 0, "it named the focus");
    assert_eq!((rules[1].pack, rules[1].pack_id), (2, POUCH));
    assert_eq!(rules[2].pack_id, POUCH, "made since: numbered as packs are");

    p.slots[1].capacity = None;
    assert!(
        !fix::ready(&p),
        "a pack not seen yet could pass for a focus"
    );
    p.sides.swap(0, 1);
    assert!(fix::sync(&mut rules, &p));
    assert_eq!(rules[1].pack, 1, "its number follows the pack");
}

#[test]
fn packs_that_share_a_name_say_their_number() {
    let mut p = packs(vec![], vec![], vec![]);
    p.sides[1].name = "sack".into();
    assert_eq!(p.label(0), "main pack");
    assert_eq!(p.label(1), "Sack (1)");
    assert_eq!(p.label(2), "sack (2)");
    assert_eq!(p.label(5), "pack 5");
    p.sides[1].name = "".into();
    assert_eq!(
        (p.label(1).as_str(), p.label(2).as_str()),
        ("Sack", "pack 2")
    );
}

#[test]
fn the_pack_column_numbers_the_packs() {
    let mut p = packs(vec![], vec![], vec![]);
    p.order_by_column(&[0x8000_0001, POUCH, SACK]);
    assert_eq!(
        p.sides.iter().map(|p| p.id).collect::<Vec<_>>(),
        [POUCH, SACK]
    );
    assert_eq!(p.sides[0].column, 2, "foci count in the column");
}

#[test]
fn an_items_rule_name_leaves_its_count_out() {
    assert_eq!(entry_for("Salvaged Iron (100)"), "Salvaged Iron");
    assert_eq!(entry_for("Opal (rare)"), "Opal (rare)");
    assert_eq!(entry_for("(3)"), "(3)");
}

#[test]
fn adding_the_selected_item() {
    let mut p = packs(vec![gem(1, "Black Opal")], vec![], vec![]);
    p.main.items.push(item(2, "", kinds::GEM));
    let mut rules = vec![SortRule::of(2, &[kinds::GEM], &[])];
    let selected = |id| Selected::find(&p, id, "Thing");
    for (sel, says) in [
        (selected(0), "Nothing is selected."),
        (selected(SACK), "\"Thing\" is a pack"),
        (selected(77), "\"Thing\" isn't an item in your packs"),
        (selected(2), "has no name the client can read yet"),
        (Selected::NoPacks, "aren't read yet"),
    ] {
        let a = add(&mut rules, &p, 1, &sel);
        assert!(!a.changed && a.text.contains(says), "{}", a.text);
    }
    let a = add(&mut rules, &p, 9, &selected(1));
    assert!(a.text.contains("You don't carry a pack 9 (you have 2)"));
    let a = add(&mut rules, &p, 1, &selected(1));
    assert_eq!(
        a.text,
        "Added \"Black Opal\" to pack 1 (Sack) as a new rule. It was going to pack 2 (Pouch) (Gem). Now it goes here."
    );
    assert!(a.changed && rules[1].pack_id == SACK);
    let again = add(&mut rules, &p, 1, &selected(1));
    assert!(again.there && !again.changed, "{}", again.text);
    let kind = add(&mut rules, &p, 2, &Selected::Item(gem(5, "Ruby")));
    assert_eq!(
        kind.text,
        "\"Ruby\" already goes to pack 2 (Pouch) (Gem). Nothing was added."
    );
}

#[test]
fn a_kind_sent_to_a_pack_leaves_the_others_and_undo_brings_it_back() {
    let p = packs(vec![], vec![], vec![]);
    let mut rules = vec![SortRule::of(1, &[kinds::GEM, kinds::KEY], &[])];
    let before = rules.clone();
    let mut s = Session::default();
    assert!(s.edit(&mut rules, 0, |r| edits::send_kind(r, &p, 2, kinds::GEM)));
    assert_eq!(rules.len(), 2);
    assert_eq!(
        (&rules[0].classes, &rules[1].classes),
        (&vec![kinds::KEY], &vec![kinds::GEM])
    );
    let toast = s.toast.clone().expect("a line");
    assert_eq!(
        toast.text,
        "All gems now go to Pouch (taken from Sack). Nothing has moved yet."
    );
    assert!(toast.undo);
    assert!(!s.edit(&mut rules, 0, |r| edits::send_kind(r, &p, 2, kinds::GEM)));
    assert!(s.undo(&mut rules, 0));
    assert_eq!(rules, before);
    assert!(!s.undo(&mut rules, 0), "one step only");
    s.expire(edits::TOAST_MS);
    assert!(s.toast.is_none());
}

#[test]
fn overflow_adds_a_second_pack() {
    let p = packs(vec![], vec![], vec![]);
    let mut rules = vec![SortRule::of(1, &[kinds::GEM], &["Opal"])];
    assert!(
        !edits::overflow_kind(&mut rules, &p, 2, kinds::KEY).changed,
        "no pack has it"
    );
    assert!(!edits::overflow_kind(&mut rules, &p, 1, kinds::GEM).changed);
    let e = edits::overflow_kind(&mut rules, &p, 2, kinds::GEM);
    assert_eq!(
        e.text,
        "Gems go to Sack, and to Pouch when it is full. Nothing has moved yet."
    );
    assert!(
        !edits::overflow_kind(&mut rules, &p, 2, kinds::GEM).changed,
        "there already"
    );
    assert!(edits::overflow_name(&mut rules, &p, 2, "opal").changed);
    assert_eq!(rules.len(), 3);
}

#[test]
fn names_typed_and_entries_taken_out() {
    let p = packs(vec![gem(1, "Black Opal")], vec![], vec![]);
    let mut rules = Vec::new();
    assert!(!edits::send_name(&mut rules, &p, 1, "  ").changed);
    assert!(edits::send_name(&mut rules, &p, 1, "Opal").changed);
    assert!(edits::send_name(&mut rules, &p, 2, "OPAL").changed);
    assert_eq!(rules.len(), 1, "the emptied rule is gone");
    assert_eq!(rules[0].resolve(&p).0, 2);
    assert!(edits::send_item(&mut rules, &p, 1, &p.main.items[0]).changed);
    let uid = rules[0].uid;
    rules[0].on = false;
    assert!(edits::turn_on(&mut rules, uid).changed);
    let out = edits::remove_entry(&mut rules, &p, uid, &Entry::Name("OPAL".to_owned()));
    assert_eq!(out.text, "\"OPAL\" no longer goes to Pouch.");
    assert_eq!(rules.len(), 1);
}

#[test]
fn there_is_a_limit_to_the_rules() {
    let p = packs(vec![], vec![], vec![]);
    let mut rules: Vec<SortRule> = (0..MAX_RULES)
        .map(|_| SortRule::of(2, &[], &["x"]))
        .collect();
    let e = edits::send_kind(&mut rules, &p, 1, kinds::GEM);
    assert!(!e.changed && e.text.contains("the limit is 64"));
}

#[test]
fn layouts_give_a_pack_what_it_already_holds() {
    let p = packs(
        vec![item(1, "Taper", kinds::SPELL_COMPONENT)],
        gems(3, 10),
        vec![],
    );
    let basics = &LAYOUTS[3];
    let given = fit(basics, &p);
    assert_eq!(
        given[0],
        Some(&[kinds::GEM, kinds::MANA_STONE, kinds::KEY][..])
    );
    assert_eq!(
        given[1],
        Some(&[kinds::SPELL_COMPONENT][..]),
        "most wanted next"
    );
    let rules = layout_rules(basics, &p);
    assert_eq!(rules.len(), 2);
    assert_eq!((rules[0].pack, rules[0].pack_id), (1, SACK));
    let mut mine = vec![SortRule::of(1, &[kinds::FOOD], &[])];
    assert!(edits::use_layout(&mut mine, &p, basics).changed);
    assert_eq!(mine.len(), 2, "it replaces the rules");
    assert!(!edits::use_layout(&mut mine, &Packs::default(), basics).changed);
}

#[test]
fn rsort_words() {
    let verb = |w| SortCommand::parse(w).verb;
    assert_eq!(verb(""), Verb::Window);
    assert_eq!(verb("Now"), Verb::Sort(Scope::All));
    assert_eq!(verb("tidy"), Verb::Sort(Scope::All));
    assert_eq!(verb("clean"), Verb::Sort(Scope::Clean));
    assert_eq!(verb("unpack"), Verb::Unpack(None));
    assert_eq!(verb("unpack 2"), Verb::Unpack(Some(2)));
    assert_eq!(verb("undo"), Verb::Back);
    assert_eq!(verb("add"), Verb::Add(None));
    assert_eq!(verb("add 3"), Verb::Add(Some(3)));
    assert_eq!(verb("?"), Verb::Help);
    assert_eq!(verb("dance"), Verb::Unknown("dance".to_owned()));
    assert!(SortCommand::parse("on quiet").quiet);
    assert!(!SortCommand::parse("now quiet").quiet);
}
