//! The loot profile reader and matcher, over hand-built items.

use std::time::Duration;

use pyreal_client_model::{Weenie, World};
use pyreal_primitives::ObjectId;
use pyreal_protocol::archive::PackedHash;
use pyreal_protocol::types::AppraisalProfile;
use pyreal_rules::weenie::item_type;

use super::{Character, LootAction, Profile, Req};
use pyreal_automation::KeepMatch;

/// A rule: its name, its action code, and its requirements, each a type and its body's lines.
type RuleSpec<'a> = (&'a str, i32, &'a [(i32, &'a [&'a str])]);

/// A version-1 profile of `rules`, with the length of each requirement's body before it.
fn utl(rules: &[RuleSpec<'_>]) -> String {
    let mut out = format!("UTL\r\n1\r\n{}\r\n", rules.len());
    for (name, action, reqs) in rules {
        out.push_str(&format!("{name}\r\n\r\n{};{action}", 0));
        for (ty, _) in *reqs {
            out.push_str(&format!(";{ty}"));
        }
        out.push_str("\r\n");
        for (_, lines) in *reqs {
            let body: String = lines.iter().map(|l| format!("{l}\r\n")).collect();
            out.push_str(&format!("{}\r\n{body}", body.len()));
        }
    }
    out
}

fn item(w: &mut World, id: u32, name: &str, ty: u32, value: u32) -> ObjectId {
    let oid = ObjectId(id);
    let mut it = Weenie::new(oid);
    it.pwd.name = name.to_owned();
    it.pwd.obj_type = ty;
    it.pwd.value = Some(value);
    it.valid = true;
    w.tables.weenies.insert(oid, it);
    oid
}

fn appraise(w: &mut World, id: ObjectId, ints: &[(u32, i32)], spells: &[u32]) {
    let p = AppraisalProfile {
        success_flag: 1,
        spell_book: Some(spells.to_vec()),
        tables: pyreal_protocol::types::PropertyTables {
            ints: Some(PackedHash {
                entries: ints.to_vec(),
                ..PackedHash::default()
            }),
            ..Default::default()
        },
        ..AppraisalProfile::default()
    };
    w.appraisal.set(id, p);
}

#[test]
fn the_first_rule_an_item_meets_decides_and_an_item_no_rule_meets_is_left() {
    let text = utl(&[
        // Value (19) at least 5000: keep.
        ("Valuable", 1, &[(3, &["5000", "19"])]),
        // Any melee weapon (class 1) with workmanship (105) at least 8: salvage.
        ("Good salvage", 2, &[(7, &["1"]), (3, &["8", "105"])]),
        // Any gem: keep up to 3.
        ("Gems", 10, &[(7, &["11"])]),
    ]);
    let text = text.replacen("Gems\r\n\r\n0;10;7\r\n", "Gems\r\n\r\n0;10;7\r\n3\r\n", 1);
    let p = Profile::read(&text).expect("the profile reads");
    assert_eq!(p.rules.len(), 3);
    let mut w = World::new();
    let ch = Character::default();
    let rich = item(&mut w, 1, "Gold Ring", item_type::JEWELRY, 9000);
    let sword = item(&mut w, 2, "Sword", item_type::MELEE_WEAPON, 100);
    let gem = item(&mut w, 3, "Opal", item_type::GEM, 10);
    let junk = item(&mut w, 4, "Rag", item_type::CLOTHING, 5);
    assert_eq!(
        p.classify(&w, &ch, rich).map(|r| r.action),
        Some(LootAction::Keep)
    );
    assert_eq!(
        p.classify(&w, &ch, gem).map(|r| r.action),
        Some(LootAction::KeepUpTo(3))
    );
    assert!(p.classify(&w, &ch, junk).is_none());
    // The sword's workmanship is known only from an appraisal.
    assert!(p.classify(&w, &ch, sword).is_none());
    assert!(p.needs_appraisal(&w, &ch, sword));
    appraise(&mut w, sword, &[(105, 9)], &[]);
    assert!(!p.needs_appraisal(&w, &ch, sword));
    assert_eq!(
        p.classify(&w, &ch, sword).map(|r| r.name.as_str()),
        Some("Good salvage")
    );
}

#[test]
fn a_metas_give_of_every_match_leaves_what_a_keep_or_keep_up_to_rule_takes_first() {
    let text = utl(&[
        ("Salvage work", 2, &[(3, &["8", "105"])]),
        ("Rings", 1, &[(7, &["4"])]),
        ("Gems", 10, &[(7, &["11"])]),
    ]);
    let text = text.replacen("Gems\r\n\r\n0;10;7\r\n", "Gems\r\n\r\n0;10;7\r\n3\r\n", 1);
    let p = Profile::read(&text).expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let gem = item(&mut w, 1, "Opal", item_type::GEM, 10);
    let ring = item(&mut w, 2, "Gold Ring", item_type::JEWELRY, 100);
    let rag = item(&mut w, 3, "Rag", item_type::MISC, 5);
    let kept = Some("kept by the loot profile");
    assert_eq!(p.kept(&w, &ch, ring, false), Some("unread"));
    assert_eq!(p.kept(&w, &ch, ring, true), kept);
    appraise(&mut w, ring, &[(105, 5)], &[]);
    assert_eq!(p.kept(&w, &ch, ring, false), kept);
    // An earlier Salvage rule takes it, so it is not kept.
    appraise(&mut w, ring, &[(105, 9)], &[]);
    assert_eq!(p.kept(&w, &ch, ring, false), None);
    appraise(&mut w, gem, &[], &[]);
    assert_eq!(p.kept(&w, &ch, gem, false), kept);
    appraise(&mut w, rag, &[], &[]);
    assert_eq!(p.kept(&w, &ch, rag, false), None);
}

#[test]
fn an_item_decided_from_what_every_client_sees_is_never_appraised() {
    let p = Profile::read(&utl(&[
        ("Valuable", 1, &[(3, &["5000", "19"])]),
        ("Spells", 1, &[(0, &["Epic"])]),
    ]))
    .expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let rich = item(&mut w, 1, "Idol", item_type::MISC, 6000);
    let plain = item(&mut w, 2, "Stick", item_type::MISC, 1);
    assert!(!p.needs_appraisal(&w, &ch, rich), "the first rule decides");
    assert!(
        !p.needs_appraisal(&w, &ch, plain),
        "not magical, so no spell can match"
    );
    let mut magic = w.weenie(plain).cloned().expect("item");
    magic.pwd.effects = Some(1);
    w.tables.weenies.insert(plain, magic);
    assert!(
        p.needs_appraisal(&w, &ch, plain),
        "a magical item's spells need an appraisal"
    );
}

#[test]
fn spell_and_character_requirements_read_the_named_spells_and_the_character() {
    let p = Profile::read(&utl(&[
        ("Two majors", 1, &[(9, &["^Major", "Armor", "2"])]),
        ("High level only", 3, &[(1002, &["100"]), (7, &["11"])]),
    ]))
    .expect("reads");
    let mut w = World::new();
    let wand = item(&mut w, 1, "Wand", item_type::CASTER, 1);
    appraise(&mut w, wand, &[], &[10, 11, 12]);
    let mut ch = Character::default();
    ch.spell_names.insert(10, "Major Strength".into());
    ch.spell_names.insert(11, "Major Armor".into());
    ch.spell_names.insert(12, "Major Focus".into());
    assert!(
        p.classify(&w, &ch, wand).is_some(),
        "two majors that are not Armor"
    );
    ch.spell_names.insert(12, "Minor Focus".into());
    assert!(p.classify(&w, &ch, wand).is_none());
    let gem = item(&mut w, 2, "Opal", item_type::GEM, 1);
    assert!(p.classify(&w, &ch, gem).is_none());
    ch.level = 120;
    assert_eq!(
        p.classify(&w, &ch, gem).map(|r| r.action),
        Some(LootAction::Sell)
    );
}

#[test]
fn a_version_zero_profile_and_an_unknown_requirement_read_and_a_broken_one_does_not() {
    let v0 = "1\r\nOld\r\n0;1;3\r\n100\r\n19\r\n";
    let p = Profile::read(v0).expect("version 0 reads");
    assert_eq!(p.rules[0].name, "Old");
    // A requirement type the reader does not know is skipped by its length and never matches.
    let text = utl(&[("Future", 1, &[(4242, &["x", "y"])])]);
    let p = Profile::read(&text).expect("an unknown requirement is skipped");
    let mut w = World::new();
    let any = item(&mut w, 1, "Thing", item_type::MISC, 1);
    assert!(p.classify(&w, &Character::default(), any).is_none());
    assert!(
        Profile::read("UTL\r\n2\r\n0\r\n").is_err(),
        "a newer file version"
    );
    assert!(Profile::read("rules\r\n").is_err());
}

#[test]
fn a_profile_whose_line_ends_were_changed_reads_the_same() {
    // An unknown requirement among them is skipped by the same lines either way.
    let crlf = utl(&[
        ("Valuable", 1, &[(3, &["5000", "19"]), (4242, &["10"])]),
        ("Gems", 2, &[(7, &["11"]), (0, &["Major"])]),
    ]);
    let lf = crlf.replace("\r\n", "\n");
    let a = Profile::read(&crlf).expect("reads");
    let b = Profile::read(&lf).expect("reads with bare line feeds");
    let names = |p: &Profile| {
        p.rules
            .iter()
            .map(|r| (r.name.clone(), r.action, r.reqs.len()))
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&a), names(&b));
}

/// Each rule's requirements read back in plain words, in the profile's order, for a window that
/// shows the profile: a value, a class, a spell's name, the character's level; a rule switched
/// on in the editor adds nothing, and a colour, which is not read, says so.
#[test]
fn a_rules_requirements_read_back_in_plain_words() {
    let text = utl(&[
        ("Valuables", 1, &[(3, &["2500", "19"])]),
        ("Gems", 1, &[(7, &["11"]), (9999, &["false"])]),
        (
            "Majors",
            1,
            &[
                (0, &["Major"]),
                (1002, &["50"]),
                (14, &["1", "2", "3", "4", "5"]),
            ],
        ),
    ]);
    let p = Profile::read(&text).expect("the profile reads");
    let words: Vec<Vec<String>> = p.rules.iter().map(super::Rule::conditions).collect();
    assert_eq!(
        words,
        [
            vec!["its value at least 2500".to_owned()],
            vec!["its class is gem".to_owned()],
            vec![
                "a spell whose name matches \"Major\"".to_owned(),
                "the character's level at least 50".to_owned(),
                "a color (not read by this client: never matches)".to_owned(),
            ],
        ]
    );
}

/// A profile's salvage combining block, after its rules, reads as the default ranges and each
/// material's own (a single workmanship standing for itself); a profile with an empty block has
/// no ranges, and one with none has no salvage combining.
#[test]
fn a_profiles_salvage_combine_ranges_read_after_its_rules() {
    let rules = utl(&[("Salvage", 2, &[(7, &["1"])])]);
    let body = "1\r\n1-9,10\r\n2\r\n64\r\n1-6, 7,8,9,10\r\n57\r\n3-1\r\n";
    let text = format!("{rules}SalvageCombine\r\n{}\r\n{body}", body.len());
    let p = Profile::read(&text).expect("the profile reads");
    assert_eq!(p.rules.len(), 1);
    let s = p.salvage_combine.expect("a salvage combining block");
    assert_eq!(s.default, [(1, 9), (10, 10)]);
    assert_eq!(
        s.materials,
        [
            (64, vec![(1, 6), (7, 7), (8, 8), (9, 9), (10, 10)]),
            (57, vec![(1, 3)]),
        ]
    );
    let empty = format!("{rules}SalvageCombine\r\n8\r\n1\r\n\r\n0\r\n");
    let s = Profile::read(&empty)
        .expect("reads")
        .salvage_combine
        .expect("a block");
    assert!(s.default.is_empty() && s.materials.is_empty());
    assert!(Profile::read(&rules)
        .expect("reads")
        .salvage_combine
        .is_none());
}

/// RynthAi's Keep # per day block sets a Keep # rule's window by its index and name; an entry
/// whose rule is not a Keep # of that name is not applied.
#[test]
fn a_keep_per_day_block_sets_the_window_of_the_keep_rule_it_names() {
    // Keep 2 maps (action 10 has its count after the head), then a plain Keep.
    let rules =
        "UTL\r\n1\r\n2\r\nMaps\r\n\r\n0;10;7\r\n2\r\n3\r\n1\r\nGold\r\n\r\n0;1;7\r\n3\r\n1\r\n";
    let body = "1\r\n3\r\n0\r\nMaps\r\n48\r\n1\r\nGold\r\n24\r\n0\r\nOther\r\n12\r\n";
    let text = format!("{rules}RynthKeepPerDay\r\n{}\r\n{body}", body.len());
    let p = Profile::read(&text).expect("the profile reads");
    assert_eq!(p.rules[0].per_day, Some(48));
    assert_eq!(p.rules[1].per_day, None, "Gold is a Keep rule, not Keep #");
}

/// A version-1 profile of one rule per pattern, named `R0`, `R1`, …, each matching an item's name.
fn of_patterns(patterns: &[String]) -> String {
    let mut out = format!("UTL\r\n1\r\n{}\r\n", patterns.len());
    for (i, p) in patterns.iter().enumerate() {
        let body = format!("{p}\r\n1\r\n");
        out.push_str(&format!("R{i}\r\n\r\n0;1;1\r\n{}\r\n{body}", body.len()));
    }
    out
}

/// `f`, failing the test if it takes longer than `limit`.
fn within<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(limit)
        .unwrap_or_else(|_| panic!("took longer than {limit:?}"))
}

#[test]
fn a_pattern_past_the_size_limit_is_refused_naming_its_rule() {
    let text = of_patterns(&["^Pyreal$".into(), r"\w{200}".into()]);
    let e = within(Duration::from_secs(2), move || Profile::read(&text))
        .expect_err("too large to load");
    assert!(
        e.0.contains("rule \"R1\"") && e.0.contains("too large"),
        "{e}"
    );
}

#[test]
fn a_profile_of_many_large_patterns_is_refused_within_a_moment() {
    let patterns: Vec<String> = (0..3000).map(|i| format!(r"\w{{12}}{i}")).collect();
    let text = of_patterns(&patterns);
    let e = within(Duration::from_secs(2), move || Profile::read(&text))
        .expect_err("too large together");
    assert!(e.0.contains("together"), "{e}");
}

#[test]
fn a_pattern_repeated_through_a_profile_is_compiled_once() {
    let text = of_patterns(&vec![r"\w{12}".to_owned(); 3000]);
    let p = within(Duration::from_secs(2), move || Profile::read(&text)).expect("loads");
    assert_eq!(p.rules.len(), 3000);
}

#[test]
fn a_pattern_that_does_not_compile_matches_as_text() {
    let p = Profile::read(&of_patterns(&["Salvaged (".into()])).expect("loads");
    let mut w = World::new();
    let literal = item(&mut w, 1, "Salvaged (Iron)", item_type::MISC, 1);
    let other = item(&mut w, 2, "Salvaged Iron", item_type::MISC, 1);
    let ch = Character::default();
    assert!(p.classify(&w, &ch, literal).is_some());
    assert!(p.classify(&w, &ch, other).is_none());
}

/// Loot profiles: those the Looter and Tank samples carried (`tests/fixtures/loot`) and the
/// conformance cases'.
const SAMPLES: [(&str, &str); 8] = [
    (
        "looter",
        include_str!("../../tests/fixtures/loot/looter.utl"),
    ),
    (
        "mao-newb",
        include_str!("../../tests/fixtures/loot/mao-newb.utl"),
    ),
    (
        "mao-small",
        include_str!("../../tests/fixtures/loot/mao-small.utl"),
    ),
    ("basic", include_str!("../../tests/fixtures/loot/basic.utl")),
    (
        "litmus",
        include_str!("../../tests/fixtures/loot/litmus.utl"),
    ),
    (
        "academy",
        include_str!("../../tests/fixtures/loot/academy.utl"),
    ),
    (
        "loot-by-hand",
        include_str!("../../../../docs/plugins/conformance/core/loot-by-hand/rules.utl"),
    ),
    (
        "trade-and-salvage",
        include_str!("../../../../docs/plugins/conformance/core/trade-and-salvage/rules.utl"),
    ),
];

/// Every sample loads, and each of its patterns matches what the `regex` crate's own compile
/// (ignoring case, an invalid pattern as plain text) matches, over every line of the samples.
#[test]
fn the_sample_profiles_load_and_match_as_before() {
    let corpus: std::collections::BTreeSet<&str> = SAMPLES
        .iter()
        .flat_map(|(_, t)| t.lines())
        .chain([
            "Pyreal Mote",
            "Salvaged Iron",
            "Legendary Strength",
            "Major Focus",
        ])
        .collect();
    let mut checked = std::collections::BTreeSet::new();
    for (name, text) in SAMPLES {
        let p = Profile::read(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        for q in p.rules.iter().flat_map(|r| &r.reqs) {
            let pats = match q {
                Req::SpellName(a) | Req::StringValue(a, _) => vec![a],
                Req::SpellMatch(a, b, _) => std::iter::once(a).chain(b.as_ref()).collect(),
                _ => vec![],
            };
            for pat in pats {
                if !checked.insert(pat.as_str().to_owned()) {
                    continue;
                }
                let build = |p: &str| regex::RegexBuilder::new(p).case_insensitive(true).build();
                let old = build(pat.as_str())
                    .unwrap_or_else(|_| build(&regex::escape(pat.as_str())).unwrap());
                for s in &corpus {
                    assert_eq!(
                        pat.is_match(s),
                        old.is_match(s),
                        "{name}: {:?} on {s:?}",
                        pat.as_str()
                    );
                }
            }
        }
    }
    assert!(checked.len() > 20, "{} patterns checked", checked.len());
}

#[test]
fn a_sale_waits_on_any_keep_rule_that_matches_or_might_and_on_an_unsure_sell_rule() {
    let p = Profile::read(&utl(&[
        // A colour requirement this client can't read, on any melee weapon: keep.
        (
            "Shiny",
            1,
            &[(15, &["0", "0", "0", "0", "0", "0"]), (7, &["1"])],
        ),
        // Value at most 1000: sell.
        ("Cheap", 3, &[(2, &["1000", "19"])]),
        // Workmanship (only an appraisal tells) at least 8: keep.
        ("Good work", 1, &[(3, &["8", "105"])]),
    ]))
    .expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let sword = item(&mut w, 1, "Sword", item_type::MELEE_WEAPON, 100);
    let stick = item(&mut w, 2, "Stick", item_type::MISC, 100);
    // The colour rule might take the sword, so its Sell rule is not sure and it may be kept.
    let s = p.sale(&w, &ch, sword);
    assert!(!s.certain);
    assert_eq!(
        s.kept_by.map(|(r, how)| (r.name.as_str(), how)),
        Some(("Shiny", KeepMatch::Unreadable))
    );
    // The stick is surely Cheap, but Good work might keep it until an appraisal tells.
    let s = p.sale(&w, &ch, stick);
    assert!(s.certain);
    assert_eq!(
        s.kept_by.map(|(r, how)| (r.name.as_str(), how)),
        Some(("Good work", KeepMatch::Unappraised))
    );
    appraise(&mut w, stick, &[(105, 5)], &[]);
    let s = p.sale(&w, &ch, stick);
    assert!(s.certain && s.kept_by.is_none());
    appraise(&mut w, stick, &[(105, 9)], &[]);
    let s = p.sale(&w, &ch, stick);
    assert_eq!(
        s.kept_by.map(|(r, how)| (r.name.as_str(), how)),
        Some(("Good work", KeepMatch::Matches))
    );
}

#[test]
fn a_rule_switched_on_still_asks_for_the_appraisal_it_needs() {
    let p = Profile::read(&utl(&[(
        "Good work",
        1,
        &[(3, &["8", "105"]), (9999, &["false"])],
    )]))
    .expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let sword = item(&mut w, 1, "Sword", item_type::MELEE_WEAPON, 100);
    assert!(p.needs_appraisal(&w, &ch, sword));
    appraise(&mut w, sword, &[(105, 9)], &[]);
    assert_eq!(
        p.classify(&w, &ch, sword).map(|r| r.name.as_str()),
        Some("Good work")
    );
    // Switched off, it never matches and needs nothing.
    let off = Profile::read(&utl(&[(
        "Good work",
        1,
        &[(3, &["8", "105"]), (9999, &["true"])],
    )]))
    .expect("reads");
    let fresh = item(&mut w, 2, "Mace", item_type::MELEE_WEAPON, 100);
    assert!(!off.needs_appraisal(&w, &ch, fresh));
}

#[test]
fn a_profiles_patterns_ignore_case() {
    let p = Profile::read(&utl(&[("Opals", 1, &[(1, &["black opal", "1"])])])).expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let gem = item(&mut w, 1, "Black Opal", item_type::GEM, 100);
    assert_eq!(
        p.classify(&w, &ch, gem).map(|r| r.name.as_str()),
        Some("Opals")
    );
}

/// `id` appraised as a weapon of `max` damage, `variance`, damage bonus `mod_`, with `ints` and
/// `spells`.
fn weapon(
    w: &mut World,
    id: ObjectId,
    max: i32,
    variance: f64,
    mod_: f64,
    ints: &[(u32, i32)],
    spells: &[u32],
) {
    appraise(w, id, ints, spells);
    let mut p = w.appraisal.get(id).cloned().expect("appraised");
    p.weapon_profile = Some(pyreal_protocol::types::WeaponProfile {
        weapon_damage: max,
        damage_variance: variance,
        damage_mod: mod_,
        ..Default::default()
    });
    w.appraisal.set(id, p);
}

#[test]
fn vtanks_buffed_and_calculated_requirements_match_as_vtank_figures_them() {
    let p = Profile::read(&utl(&[
        ("Xbow (Max 385)", 1, &[(2001, &["77"])]),
        ("Median 80", 1, &[(2000, &["80"])]),
        ("Tinked 108.5", 1, &[(2006, &["108.5"])]),
        ("Ratings 8", 1, &[(2007, &["8"])]),
        ("Damage 110", 1, &[(2003, &["110", "218103842"])]),
    ]))
    .expect("reads");
    assert_eq!(p.rules.len(), 5);
    let mut w = World::new();
    let ch = Character::default();
    let name = |p: &Profile, w: &World, id| p.classify(w, &ch, id).map(|r| r.name.clone());
    // A 2.65 crossbow with +22 elemental: 165 / 3 + 22 is 77.
    let xbow = item(&mut w, 1, "Crossbow", item_type::MISSILE_WEAPON, 100);
    assert!(p.needs_appraisal(&w, &ch, xbow));
    weapon(&mut w, xbow, 0, 0.0, 2.65, &[(204, 22)], &[]);
    assert_eq!(name(&p, &w, xbow).as_deref(), Some("Xbow (Max 385)"));
    // A sword of 100 with a 0.5 spread: its middle is 75, and Legendary Blood Thirst makes it 82.5.
    let sword = item(&mut w, 2, "Sword", item_type::MELEE_WEAPON, 100);
    weapon(&mut w, sword, 100, 0.5, 0.0, &[], &[]);
    // No tinks (no material): 124 at that spread over time is 108.5.
    assert_eq!(name(&p, &w, sword).as_deref(), Some("Tinked 108.5"));
    weapon(&mut w, sword, 100, 0.5, 0.0, &[], &[6089]);
    assert_eq!(name(&p, &w, sword).as_deref(), Some("Median 80"));
    let ring = item(&mut w, 3, "Ring", item_type::JEWELRY, 100);
    appraise(&mut w, ring, &[(370, 5), (371, 3)], &[]);
    assert_eq!(name(&p, &w, ring).as_deref(), Some("Ratings 8"));
    // MaxDamage (0x0D000022) with its cantrips: 100 + 10.
    let mut w2 = World::new();
    let axe = item(&mut w2, 4, "Axe", item_type::MELEE_WEAPON, 100);
    weapon(&mut w2, axe, 100, 1.0, 0.0, &[], &[6089]);
    let only =
        Profile::read(&utl(&[("Damage 110", 1, &[(2003, &["110", "218103842"])])])).expect("reads");
    assert_eq!(name(&only, &w2, axe).as_deref(), Some("Damage 110"));
}

/// A weapon's damage, speed, skill and the like come in its weapon profile alone, and armor's
/// protections in its armor profile.
#[test]
fn rules_on_a_weapons_and_an_armors_own_figures_read_the_games_numbers() {
    let p = Profile::read(&utl(&[
        ("Damage 40", 1, &[(3, &["40", "44"])]),
        ("Fast", 1, &[(2, &["20", "49"])]),
        ("Hollow", 1, &[(5, &["1.5", "13"])]),
    ]))
    .expect("reads");
    let ch = Character::default();
    let mut w = World::new();
    let name = |w: &World, id| p.classify(w, &ch, id).map(|r| r.name.clone());
    let sword = item(&mut w, 1, "Sword", item_type::MELEE_WEAPON, 100);
    weapon(&mut w, sword, 45, 0.5, 0.0, &[], &[]);
    assert_eq!(name(&w, sword).as_deref(), Some("Damage 40"));
    weapon(&mut w, sword, 30, 0.5, 0.0, &[], &[]);
    assert_eq!(name(&w, sword).as_deref(), Some("Fast"));
    let profile = |w: &World, id| w.appraisal.get(id).cloned().expect("appraised");
    let mut slow = profile(&w, sword);
    slow.weapon_profile.as_mut().expect("a weapon").weapon_time = 40;
    w.appraisal.set(sword, slow);
    assert_eq!(name(&w, sword), None);
    let shield = item(&mut w, 2, "Shield", item_type::ARMOR, 100);
    appraise(&mut w, shield, &[(49, 40)], &[]);
    assert_eq!(name(&w, shield), None);
    let mut strong = profile(&w, shield);
    strong.armor_profile = Some(pyreal_protocol::types::ArmorProfile {
        mod_vs_slash: 2.0,
        ..Default::default()
    });
    w.appraisal.set(shield, strong);
    assert_eq!(name(&w, shield).as_deref(), Some("Hollow"));
}

#[test]
fn pyreal_requirements_for_unknown_spells_and_level_viii_components_read_and_match() {
    let text = utl(&[
        ("Learn now", 4, &[(7001, &["1"])]),
        ("Keep for later", 1, &[(7000, &["1"])]),
        ("Spell research", 1, &[(7002, &["1"])]),
        ("Known scrolls", 3, &[(7000, &["0"]), (7, &["42"])]),
    ]);
    let p = Profile::read(&text).expect("reads");
    assert_eq!(p.rules.len(), 4);
    assert_eq!(
        p.rules[0].conditions(),
        ["it is a scroll of a spell the character doesn't know and can learn now"]
    );
    assert_eq!(
        p.rules[2].conditions(),
        ["it is a component a level VIII spell the character doesn't know needs"]
    );
    let mut w = World::new();
    let thing = item(&mut w, 1, "Thing", item_type::WRITABLE, 10);
    let name = |ch: &Character| p.classify(&w, ch, thing).map(|r| r.name.clone());
    let unknown = Character {
        item_spell_unknown: true,
        ..Character::default()
    };
    assert_eq!(name(&unknown).as_deref(), Some("Keep for later"));
    let learnable = Character {
        item_spell_unknown: true,
        item_learnable: true,
        ..Character::default()
    };
    assert_eq!(name(&learnable).as_deref(), Some("Learn now"));
    let needed = Character {
        item_viii_needed: true,
        ..Character::default()
    };
    assert_eq!(name(&needed).as_deref(), Some("Spell research"));
    // Known from the public description: never an appraisal.
    assert!(!p.needs_appraisal(&w, &unknown, thing));
    // The profile is written back as it was read, Pyreal's types and all.
    let u = crate::automation::files::utl::read(&text).expect("reads as lines");
    let back = crate::automation::files::utl::write(&u);
    assert_eq!(
        crate::automation::files::utl::read(&back).expect("reads back"),
        u
    );
    assert_eq!(Profile::read(&back).expect("reads").rules.len(), 4);
}

/// The shipped example profile for a character near level 45 still learning spells.
const LEVEL_45_LEARNER: &str = include_str!("../../../../docs/examples/loot/Level 45 Learner.utl");

#[test]
fn the_level_45_learner_profile_reads_whole_and_decides_its_sample_items() {
    let p = Profile::read(LEVEL_45_LEARNER).expect("the profile reads");
    assert_eq!(p.rules.len(), 30);
    for r in &p.rules {
        for q in &r.reqs {
            assert!(
                !matches!(q, Req::Unsupported | Req::DamagePercent),
                "{}: a requirement this client can't match",
                r.name
            );
        }
    }
    // Line for line, it is written back as it was read.
    let u = crate::automation::files::utl::read(LEVEL_45_LEARNER).expect("reads as lines");
    assert_eq!(crate::automation::files::utl::write(&u), LEVEL_45_LEARNER);
    let mut w = World::new();
    let ch = Character::default();
    let decided = |w: &World, ch: &Character, id| {
        assert!(!p.needs_appraisal(w, ch, id), "{id:?} decided unseen");
        p.classify(w, ch, id).map(|r| (r.name.clone(), r.action))
    };
    // A rare, by the underlay every rare carries.
    let rare = item(&mut w, 1, "Pearl of Spirit Drinking", item_type::GEM, 10);
    let mut r = w.weenie(rare).cloned().expect("item");
    r.pwd.icon_underlay_id = Some(0x0600_5B0C);
    w.tables.weenies.insert(rare, r);
    assert_eq!(
        decided(&w, &ch, rare),
        Some(("Rares, always".into(), LootAction::Keep))
    );
    // A scroll of a spell the character doesn't know and can't learn yet.
    let scroll = item(
        &mut w,
        2,
        "Scroll of Flame Bolt VI",
        item_type::WRITABLE,
        1500,
    );
    let unknown = Character {
        item_spell_unknown: true,
        ..Character::default()
    };
    assert_eq!(
        decided(&w, &unknown, scroll),
        Some((
            "Scrolls of spells you can't learn yet, kept for later".into(),
            LootAction::Keep
        ))
    );
    // A sword worth a little, of no material worth salvaging.
    let sword = item(&mut w, 3, "Long Sword", item_type::MELEE_WEAPON, 1200);
    assert_eq!(
        decided(&w, &ch, sword),
        Some((
            "Sell melee weapons worth 1,000 or more".into(),
            LootAction::Sell
        ))
    );
    // Junk is left.
    let rag = item(&mut w, 4, "Torn Cloak", item_type::CLOTHING, 5);
    assert_eq!(
        decided(&w, &ch, rag),
        Some(("Leave the rest".into(), LootAction::NoLoot))
    );
}

/// The shipped example profile for a level 65 mage.
const LEVEL_65_MAGE: &str = include_str!("../../../../docs/examples/loot/Level 65 Mage.utl");

#[test]
fn the_level_65_mage_profile_reads_whole_and_decides_its_sample_items() {
    let p = Profile::read(LEVEL_65_MAGE).expect("the profile reads");
    assert_eq!(p.rules.len(), 28);
    for r in &p.rules {
        for q in &r.reqs {
            assert!(
                !matches!(q, Req::Unsupported | Req::DamagePercent),
                "{}: a requirement this client can't match",
                r.name
            );
        }
    }
    let u = crate::automation::files::utl::read(LEVEL_65_MAGE).expect("reads as lines");
    assert_eq!(crate::automation::files::utl::write(&u), LEVEL_65_MAGE);
    let mut w = World::new();
    let ch = Character::default();
    let decided = |w: &World, ch: &Character, id| {
        assert!(!p.needs_appraisal(w, ch, id), "{id:?} decided unseen");
        p.classify(w, ch, id).map(|r| (r.name.clone(), r.action))
    };
    // A scroll of a spell the character doesn't know: read when it can be learned, else kept.
    let scroll = item(
        &mut w,
        1,
        "Scroll of Flame Bolt VII",
        item_type::WRITABLE,
        5000,
    );
    let learnable = Character {
        item_spell_unknown: true,
        item_learnable: true,
        ..Character::default()
    };
    assert_eq!(
        decided(&w, &learnable, scroll),
        Some((
            "Scrolls of spells you can learn now, to read".into(),
            LootAction::Read
        ))
    );
    let unknown = Character {
        item_spell_unknown: true,
        ..Character::default()
    };
    assert_eq!(
        decided(&w, &unknown, scroll),
        Some((
            "Scrolls of spells you can't learn yet, kept for later".into(),
            LootAction::Keep
        ))
    );
    // A scroll of a spell already known is left.
    assert_eq!(
        decided(&w, &ch, scroll),
        Some(("Leave the rest".into(), LootAction::NoLoot))
    );
    let scarab = item(
        &mut w,
        2,
        "Pyreal Scarab",
        item_type::SPELL_COMPONENTS,
        1000,
    );
    assert_eq!(
        decided(&w, &ch, scarab),
        Some((
            "Pyreal Scarabs for level VI spells".into(),
            LootAction::KeepUpTo(75)
        ))
    );
    let rag = item(&mut w, 3, "Torn Cloak", item_type::CLOTHING, 5);
    assert_eq!(
        decided(&w, &ch, rag),
        Some(("Leave the rest".into(), LootAction::NoLoot))
    );
}

#[test]
fn the_editors_test_says_the_rule_that_decides_and_how_each_requirement_fares() {
    use super::Decided;
    let p = Profile::read(&utl(&[
        // Value at least 5000 and a workmanship (only an appraisal tells) of 8 or more.
        ("Good", 1, &[(3, &["5000", "19"]), (3, &["8", "105"])]),
        // Any gem.
        ("Gems", 3, &[(7, &["11"])]),
        // A colour, which this client never matches.
        ("Red", 1, &[(17, &["1", "2"])]),
    ]))
    .expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let idol = item(&mut w, 1, "Idol", item_type::MISC, 9000);
    let gem = item(&mut w, 2, "Opal", item_type::GEM, 10);
    let rag = item(&mut w, 3, "Rag", item_type::CLOTHING, 1);
    assert_eq!(p.decide(&w, &ch, gem), Decided::Rule(1));
    assert_eq!(p.decide(&w, &ch, rag), Decided::Nothing);
    assert_eq!(p.decide(&w, &ch, idol), Decided::Appraise);
    assert_eq!(
        p.check(&w, &ch, idol),
        [vec![Some(true), None], vec![Some(false)], vec![Some(false)]]
    );
    appraise(&mut w, idol, &[(19, 9000), (105, 9)], &[]);
    assert_eq!(p.decide(&w, &ch, idol), Decided::Rule(0));
    assert_eq!(p.check(&w, &ch, idol)[0], [Some(true), Some(true)]);
}

// ---- The Rynth looter's reading of a profile (RynthAi's LootRuleMatchTests) ----

/// Material (131) gold.
const GOLD: (i32, &[&str]) = (12, &["60", "131"]);

fn named(p: &Profile, d: super::Decided) -> &str {
    match d {
        super::Decided::Rule(i) => p.rules[i].name.as_str(),
        super::Decided::Appraise => "(needs an appraisal)",
        super::Decided::Nothing => "(nothing)",
    }
}

#[test]
fn a_keep_rule_below_a_salvage_rule_wins_and_sell_keeps_the_lists_order() {
    let read = |rules: &[RuleSpec<'_>]| Profile::read(&utl(rules)).expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let ring = item(&mut w, 1, "Gold Ring", item_type::JEWELRY, 100);
    let mut gold = w.weenie(ring).cloned().expect("item");
    gold.pwd.material_type = Some(60);
    w.tables.weenies.insert(ring, gold);

    let salvage: RuleSpec<'_> = ("Salv gold", 2, &[GOLD]);
    let keep: RuleSpec<'_> = ("Keep gold", 1, &[GOLD]);
    let sell: RuleSpec<'_> = ("Sell gold", 3, &[GOLD]);
    for (rules, wins) in [
        ([salvage, keep], "Keep gold"),
        ([salvage, sell], "Salv gold"),
        ([sell, salvage], "Sell gold"),
    ] {
        let p = read(&rules);
        assert_eq!(named(&p, p.decide_rynth(&w, &ch, ring)), wins);
    }
    // Pyreal's own looter keeps the list's order.
    let p = read(&[salvage, keep]);
    assert_eq!(named(&p, p.decide(&w, &ch, ring)), "Salv gold");

    // A Keep rule below that needs the item's appraisal: no salvaging before it is in.
    let p = read(&[salvage, ("Keep gold wk 8+", 1, &[GOLD, (3, &["8", "105"])])]);
    assert_eq!(p.decide_rynth(&w, &ch, ring), super::Decided::Appraise);
    appraise(&mut w, ring, &[(105, 9)], &[]);
    assert_eq!(named(&p, p.decide_rynth(&w, &ch, ring)), "Keep gold wk 8+");
    appraise(&mut w, ring, &[(105, 3)], &[]);
    assert_eq!(named(&p, p.decide_rynth(&w, &ch, ring)), "Salv gold");
}

#[test]
fn a_rule_a_known_condition_fails_is_passed_over_whatever_order_its_conditions_are_in() {
    let p = Profile::read(&utl(&[
        // Workmanship (105, the appraisal's) first, then a class no gem is.
        ("Weapons", 1, &[(3, &["8", "105"]), (7, &["1"])]),
        ("Gems", 1, &[(7, &["11"])]),
    ]))
    .expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let gem = item(&mut w, 1, "Opal", item_type::GEM, 300);
    assert_eq!(named(&p, p.decide_rynth(&w, &ch, gem)), "Gems");
    // A weapon waits for its appraisal rather than reading its workmanship as nothing.
    let sword = item(&mut w, 2, "Sword", item_type::MELEE_WEAPON, 300);
    assert_eq!(p.decide_rynth(&w, &ch, sword), super::Decided::Appraise);
}

#[test]
fn a_similar_colour_counts_as_met_for_the_rynth_looter_only_and_a_palette_never() {
    let similar: &[&str] = &["255", "0", "0", "0.1", "0.1"];
    let p = Profile::read(&utl(&[("Red", 1, &[(14, similar)])])).expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let gem = item(&mut w, 1, "Opal", item_type::GEM, 1);
    assert_eq!(named(&p, p.decide_rynth(&w, &ch, gem)), "Red");
    assert!(p.classify(&w, &ch, gem).is_none(), "Pyreal's looter: never");
    let p = Profile::read(&utl(&[("Palette", 1, &[(17, &["1", "2"])])])).expect("reads");
    assert_eq!(p.decide_rynth(&w, &ch, gem), super::Decided::Nothing);
}

#[test]
fn an_imbue_test_sees_every_imbue_and_public_properties_need_no_appraisal() {
    let p = Profile::read(&utl(&[
        // ImbuedEffect (179) has the flag 0x200.
        ("Rend", 1, &[(11, &["512", "179"])]),
    ]))
    .expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let sword = item(&mut w, 1, "Sword", item_type::MELEE_WEAPON, 1);
    appraise(&mut w, sword, &[(179, 1), (304, 512)], &[]);
    assert_eq!(named(&p, p.decide_rynth(&w, &ch, sword)), "Rend");
    assert!(
        p.classify(&w, &ch, sword).is_none(),
        "Pyreal's reads 179 alone"
    );

    // The item type (1) is in the public description.
    let p = Profile::read(&utl(&[("Gems", 1, &[(12, &["2048", "1"])])])).expect("reads");
    let gem = item(&mut w, 2, "Opal", item_type::GEM, 1);
    assert_eq!(item_type::GEM, 2048);
    assert_eq!(named(&p, p.decide_rynth(&w, &ch, gem)), "Gems");
}

#[test]
fn a_keep_up_to_rule_counts_one_unit_of_a_stack() {
    // Value (19) at most 100.
    let text = utl(&[("Cheap", 10, &[(2, &["100", "19"])])]);
    let text = text.replacen("0;10;2\r\n", "0;10;2\r\n5\r\n", 1);
    let p = Profile::read(&text).expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let stack = item(&mut w, 1, "Motes", item_type::MISC, 500);
    assert!(p.keep_counts(&w, &ch, stack).is_empty(), "500 for one");
    let mut ten = w.weenie(stack).cloned().expect("item");
    ten.pwd.stack_size = Some(10);
    w.tables.weenies.insert(stack, ten);
    assert_eq!(p.keep_counts(&w, &ch, stack), ["1:Cheap"], "50 each");
}

#[test]
fn keep_up_to_rules_of_one_name_count_apart() {
    let text = utl(&[
        ("", 10, &[(1, &["Taper", "1"])]),
        ("", 10, &[(1, &["Scarab", "1"])]),
    ]);
    let text = text.replace("0;10;1\r\n", "0;10;1\r\n5\r\n");
    let p = Profile::read(&text).expect("reads");
    let (mut w, ch) = (World::new(), Character::default());
    let taper = item(&mut w, 1, "Prismatic Taper", item_type::MISC, 1);
    let scarab = item(&mut w, 2, "Lead Scarab", item_type::MISC, 1);
    assert_eq!(p.keep_counts(&w, &ch, taper), ["1:"]);
    assert_eq!(p.keep_counts(&w, &ch, scarab), ["2:"]);
}

#[test]
fn why_names_the_rules_that_came_close_and_a_switched_off_one() {
    let p = Profile::read(&utl(&[
        // A gem worth 5000 or more.
        ("Dear gems", 1, &[(7, &["11"]), (3, &["5000", "19"])]),
        // Any weapon: nothing about a gem comes close to it.
        ("Weapons", 1, &[(7, &["1"])]),
        // Any gem, switched off.
        ("All gems", 1, &[(7, &["11"]), (9999, &["true"])]),
    ]))
    .expect("reads");
    let mut w = World::new();
    let ch = Character::default();
    let gem = item(&mut w, 1, "Opal", item_type::GEM, 10);
    appraise(&mut w, gem, &[(19, 10)], &[]);
    let why = p.explain_rynth(&w, &ch, gem);
    assert_eq!(why.decided, super::Decided::Nothing);
    assert_eq!(why.near.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0]);
    assert_eq!(why.switched_off, Some(2));
}

#[test]
fn a_keep_rule_asking_an_exact_colour_stops_a_salvage_wherever_it_stands() {
    let salvage: RuleSpec<'_> = ("Salv gems", 2, &[(7, &["11"])]);
    let keep: RuleSpec<'_> = ("Keep dyed", 1, &[(7, &["11"]), (17, &["1", "2"])]);
    let mut w = World::new();
    let ch = Character::default();
    let gem = item(&mut w, 1, "Opal", item_type::GEM, 1);
    for rules in [[salvage, keep], [keep, salvage]] {
        let p = Profile::read(&utl(&rules)).expect("reads");
        assert_eq!(named(&p, p.decide_rynth(&w, &ch, gem)), "Keep dyed");
    }
}

#[test]
fn a_ware_is_bought_by_the_first_rule_sure_to_match_and_never_more_than_vtank_would() {
    // Value (19) at least 5; its name matching; workmanship (105), which a ware does not tell.
    let dear: &[(i32, &[&str])] = &[(3, &["5", "19"])];
    let unknown: &[(i32, &[&str])] = &[(3, &["8", "105"])];
    let mut w = World::new();
    let ch = Character::default();
    let ware = item(
        &mut w,
        1,
        "Prismatic Taper",
        item_type::SPELL_COMPONENTS,
        10,
    );
    let bought = |rules: &[RuleSpec<'_>]| {
        let mut text = utl(rules);
        // A Keep # rule's count is the line after its action.
        for (name, count) in [("Five", 5), ("Hundred", 100)] {
            let head = format!("{name}\r\n\r\n0;10;3\r\n");
            text = text.replace(&head, &format!("{head}{count}\r\n"));
        }
        let p = Profile::read(&text).expect("the profile reads");
        p.purchase(&w, &ch, ware)
            .map(|(r, keep)| (r.name.clone(), keep))
    };
    let yes = |name: &str, keep: Option<u32>| Some((name.to_owned(), keep));
    assert_eq!(bought(&[("All", 1, dear)]), yes("All", None));
    assert_eq!(bought(&[("Hundred", 10, dear)]), yes("Hundred", Some(100)));
    assert_eq!(bought(&[("Sold", 3, dear)]), None);
    assert_eq!(bought(&[("Maybe", 1, unknown)]), None);
    // A sale that might be the match ends it.
    assert_eq!(
        bought(&[("Maybe", 3, unknown), ("Hundred", 10, dear)]),
        None
    );
    // A Keep rule that might lowers the count, or leaves the later one's.
    assert_eq!(
        bought(&[("Five", 10, unknown), ("Hundred", 10, dear)]),
        yes("Hundred", Some(5))
    );
    assert_eq!(
        bought(&[("Maybe", 1, unknown), ("Hundred", 10, dear)]),
        yes("Hundred", Some(100))
    );
}

/// An item appraised with `use_text` as its Use string.
fn appraise_use(w: &mut World, id: ObjectId, use_text: &str) {
    let p = AppraisalProfile {
        success_flag: 1,
        tables: pyreal_protocol::types::PropertyTables {
            strings: Some(PackedHash {
                entries: vec![(0x0E, use_text.to_owned())],
                ..PackedHash::default()
            }),
            ..Default::default()
        },
        ..AppraisalProfile::default()
    };
    w.appraisal.set(id, p);
}

#[test]
fn pyreal_requirements_for_a_dreamweave_mod_read_its_roll_and_its_number() {
    let text = utl(&[
        ("Great Precision", 1, &[(7003, &["^Precision$", "85"])]),
        ("Heavy", 1, &[(7004, &["heft", "15"])]),
        ("Any Deadeye", 2, &[(7003, &["Deadeye", "0"])]),
        ("Stout", 1, &[(7004, &["Fortitude", "2"])]),
    ]);
    let p = Profile::read(&text).expect("reads");
    assert_eq!(
        p.rules[0].conditions(),
        ["a DreamWeave mod matching \"^Precision$\" with a roll of at least 85"]
    );
    assert_eq!(
        p.rules[1].conditions(),
        ["a DreamWeave mod matching \"heft\" with a number of at least 15"]
    );
    let ch = Character::default();
    let mut w = World::new();
    let name = |w: &World, id| p.classify(w, &ch, id).map(|r| r.name.clone());
    let bow = item(&mut w, 1, "Bow", item_type::MISSILE_WEAPON, 100);
    // Only the appraisal tells, so it is asked for first.
    assert!(p.needs_appraisal(&w, &ch, bow));
    assert_eq!(p.decide(&w, &ch, bow), super::Decided::Appraise);
    let mods = |precision: u32, heft: &str| {
        format!(
            "Weapon Mods:\n- Heft [70%]: +{heft} damage\n\
             - Precision [{precision}%]: +21.9% critical chance"
        )
    };
    appraise_use(&mut w, bow, &mods(88, "14.2"));
    assert!(!p.needs_appraisal(&w, &ch, bow));
    assert_eq!(name(&w, bow).as_deref(), Some("Great Precision"));
    // A lower roll passes the first rule by; the number decides the second.
    appraise_use(&mut w, bow, &mods(84, "15.5"));
    assert_eq!(name(&w, bow).as_deref(), Some("Heavy"));
    appraise_use(&mut w, bow, &mods(84, "14.2"));
    assert_eq!(name(&w, bow), None);
    // A roll of 0 asks only that the mod is there, and a bonus counts by its number.
    let helm = item(&mut w, 2, "Helm", item_type::ARMOR, 100);
    appraise_use(
        &mut w,
        helm,
        "Property Details:\n\
         - Deadeye [12%]: +0.3% missile damage (Works without the ability)\n- Mod Capacity: 1",
    );
    assert_eq!(name(&w, helm).as_deref(), Some("Any Deadeye"));
    let ring = item(&mut w, 3, "Ring", item_type::JEWELRY, 100);
    appraise_use(
        &mut w,
        ring,
        "Property Details:\n- Aspects: Attack 0 / Defense 3 / Utility 0 (3 of 10)\n\
         - Fortitude: 3% less damage taken",
    );
    assert_eq!(name(&w, ring).as_deref(), Some("Stout"));
    // An item with no mod text meets none of them.
    let plain = item(&mut w, 4, "Plain Bow", item_type::MISSILE_WEAPON, 100);
    appraise_use(&mut w, plain, "Use this item to equip it.");
    assert_eq!(name(&w, plain), None);
    // The profile is written back as it was read.
    let u = crate::automation::files::utl::read(&text).expect("reads as lines");
    let back = crate::automation::files::utl::write(&u);
    assert_eq!(Profile::read(&back).expect("reads").rules.len(), 4);
}
