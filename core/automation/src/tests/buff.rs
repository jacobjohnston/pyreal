//! Auto-Buff over a scripted character and the fake clock: pyramid order, the best level, rebuff
//! timing, components, skips, item buffs, Recharge Items, the gate and the run controls.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{BotFeature, BotRule};

use super::Rig;
use crate::buff::{self, Lent, Profile, Standing};
use crate::{
    Aim, AutoBuff, BuffSettings, Catalogue, Character, Command, Effect, InputKind, Item, LineKind,
    ManaSource, Phase, School, Skill, Spell, Stance,
};

use crate::sample::{
    caster, catalogue, family, CASTER_TYPE, CHARGE, COAT, CREATURE, ITEM, LIFE, STONE, SWORD, WAND,
};

fn settings(families: &[&str]) -> BuffSettings {
    BuffSettings {
        profiles: vec![Profile {
            name: "Test".into(),
            families: families.iter().map(|s| (*s).to_owned()).collect(),
        }],
        profile: "Test".into(),
        recharge: crate::Recharge {
            on: false,
            ..crate::Recharge::default()
        },
        ..BuffSettings::default()
    }
}

/// The engine with Auto-Buff, the character set on the world, Auto-Buff on.
fn rig(c: &Character, s: BuffSettings) -> Rig {
    let mut r = Rig::new();
    r.auto.add(Box::new(AutoBuff::new(s)));
    set(&mut r, c);
    r.on(BotFeature::SelfBuff).expect("allowed");
    r
}

fn set(r: &mut Rig, c: &Character) {
    r.world.obs.character = Some(Arc::new(c.clone()));
}

/// The commands sent, as the world got them.
fn commands(r: &Rig) -> Vec<String> {
    r.world
        .sent
        .iter()
        .filter_map(|(_, a)| match &a.body {
            crate::Body::Command(c) => Some(c.clone()),
            crate::Body::Line(_) => None,
        })
        .collect()
}

fn cast(spell: u32, target: Option<u32>) -> String {
    String::from(crate::Command::Cast { spell, target })
}

/// The buff of `spell` lands on the character, lasting its full time.
fn lands(c: &mut Character, spell: u32) {
    let sp = c.book.catalogue.spells[&spell].clone();
    c.effects.retain(|e| e.category != sp.family.category);
    c.effects.push(Effect {
        spell,
        category: sp.family.category,
        difficulty: sp.difficulty,
        left: sp.duration,
        source: None,
    });
}

/// Answer each cast as the server would: done, and the buff on the character; until nothing more
/// is sent or `most` casts.
fn serve(r: &mut Rig, c: &mut Character, most: usize) -> Vec<String> {
    let start = r.world.sent.len();
    for _ in 0..most * 40 {
        r.after(0.5);
        let outstanding: Vec<_> = r.world.outstanding.iter().copied().collect();
        for id in outstanding {
            let cmd = r
                .world
                .sent
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, a)| a.body.clone());
            if let Some(crate::Body::Command(text)) = cmd {
                if let Some(spell) = spell_of(&text) {
                    if text.contains("target: Some") {
                        on_item(c, &text, spell);
                    } else {
                        lands(c, spell);
                    }
                    set(r, c);
                }
            }
            r.world.answer(id, Ok(()));
        }
        if r.world.sent.len() - start >= most {
            break;
        }
    }
    r.run(6.0, 0.5);
    commands(r)[start..].to_vec()
}

/// A buff cast on a worn item lands on it: an appraisal of it says so from now on.
fn on_item(c: &mut Character, text: &str, spell: u32) {
    let Some(sp) = c.book.catalogue.spells.get(&spell).cloned() else {
        return;
    };
    // An armor spell cast on oneself lands on every enchantable piece of armor or clothing worn,
    // as ACE does.
    let on_me = sp.on_all_armor && text.contains(&format!("target: Some({})", c.id));
    let worn = c.equipped.len();
    for (at, it) in c.equipped.iter_mut().chain(c.stowed.iter_mut()).enumerate() {
        let armor = it.item_type & (crate::sample::ARMOR_TYPE | 0x4) != 0 && !it.unenchantable;
        if text.contains(&format!("target: Some({})", it.id)) || (on_me && armor && at < worn) {
            let read = it.appraised.get_or_insert_with(crate::sample::read_now);
            read.spells.retain(|s| s.category != sp.family.category);
            read.spells.push(crate::ItemSpell {
                spell,
                category: sp.family.category,
                difficulty: sp.difficulty,
            });
        }
    }
}

fn spell_of(text: &str) -> Option<u32> {
    let rest = text.strip_prefix("Cast { spell: ")?;
    rest.split(',').next()?.trim().parse().ok()
}

fn age(c: &mut Character, by: Duration) {
    for e in &mut c.effects {
        if let Some(l) = &mut e.left {
            *l = l.saturating_sub(by);
        }
    }
}

#[test]
fn the_casting_skill_buffs_go_first_in_pyramid_order() {
    let c = caster(catalogue(1800), 400);
    let s = settings(&[
        "Strength Self",
        "Armor Self",
        "Willpower Self",
        "Focus Self",
        "Creature Enchantment Mastery Self",
    ]);
    let (w, missing) = buff::wanted(&c, &s);
    assert!(missing.is_empty());
    let names: Vec<&str> = w.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Creature Enchantment Mastery Self",
            "Focus Self",
            "Willpower Self",
            "Strength Self",
            "Armor Self"
        ]
    );
    let mut c = c;
    let mut r = rig(&c, s);
    let sent = serve(&mut r, &mut c, 5);
    assert_eq!(
        sent,
        [
            cast(37, None),
            cast(17, None),
            cast(27, None),
            cast(7, None),
            cast(47, None)
        ],
        "each at level VII, the masteries first"
    );
}

#[test]
fn the_best_level_the_skill_casts_reliably_is_chosen_and_climbs_as_the_mastery_lands() {
    // 240 meets level V's 235, and not VI's 285.
    let mut c = caster(catalogue(1800), 240);
    let s = settings(&["Strength Self", "Creature Enchantment Mastery Self"]);
    let key = c.book.catalogue.family_named("Strength Self")[0];
    assert_eq!(
        buff::best(&c, key, &s).expect("castable").name,
        "Strength Self V"
    );
    let mut r = rig(&c, s);
    // The mastery first, at V.
    r.tick();
    assert_eq!(commands(&r), [cast(35, None)]);
    // It lands and raises Creature Enchantment to 290: the mastery climbs to VI first, as its
    // own skill rose, then Strength Self at VI.
    lands(&mut c, 35);
    c.skills.get_mut(&CREATURE).expect("skill").current = 290;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(2.0, 0.5);
    assert_eq!(commands(&r), [cast(35, None), cast(36, None)]);
    lands(&mut c, 36);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(2.0, 0.5);
    assert_eq!(
        commands(&r),
        [cast(35, None), cast(36, None), cast(6, None)]
    );
    let lines = r.lines(LineKind::Decision).join("\n");
    assert!(
        lines.contains("Auto-Buff: casting Strength Self VI."),
        "{lines}"
    );
}

#[test]
fn a_buff_is_cast_again_its_rebuff_time_before_it_runs_out_and_earlier_when_idle() {
    let mut c = caster(catalogue(1800), 400);
    c.fighting = true;
    let mut s = settings(&["Strength Self"]);
    s.rebuff_before = Duration::from_secs(300);
    s.idle_top_up = Duration::from_secs(500);
    lands(&mut c, 7);
    let mut r = rig(&c, s.clone());
    // 30 minutes on: nothing to do until 5 minutes are left.
    let entries = buff::plan(&c, &s, Duration::ZERO, false, &BTreeMap::new());
    assert_eq!(
        entries[0].standing,
        Standing::Fine {
            spell: 7,
            next_in: Duration::from_secs(1500)
        }
    );
    for _ in 0..1499 {
        age(&mut c, Duration::from_secs(1));
        set(&mut r, &c);
        r.after(1.0);
    }
    assert!(r.world.sent.is_empty(), "301 seconds left is not due yet");
    age(&mut c, Duration::from_secs(2));
    set(&mut r, &c);
    r.run(1.5, 0.5);
    assert_eq!(
        commands(&r),
        [cast(7, None)],
        "299 seconds left is due, and goes in the fight too"
    );
    // Idle: 500 seconds before.
    let mut c2 = caster(catalogue(1800), 400);
    lands(&mut c2, 7);
    age(&mut c2, Duration::from_secs(1301));
    let idle = buff::plan(&c2, &s, Duration::ZERO, true, &BTreeMap::new());
    assert!(
        matches!(idle[0].standing, Standing::Due { .. }),
        "499 left, idle"
    );
    let fighting = buff::plan(&c2, &s, Duration::ZERO, false, &BTreeMap::new());
    assert!(
        matches!(fighting[0].standing, Standing::Fine { .. }),
        "499 left, fighting"
    );
}

#[test]
fn the_first_worlds_short_buffs_are_cast_again_a_third_of_their_time_before_they_end() {
    assert_eq!(
        buff::margin(Some(Duration::from_secs(150)), Duration::from_secs(300)),
        Duration::from_secs(50)
    );
    let mut c = caster(catalogue(150), 400);
    c.fighting = true;
    lands(&mut c, 7);
    age(&mut c, Duration::from_secs(99));
    let s = settings(&["Strength Self"]);
    let e = buff::plan(&c, &s, Duration::ZERO, false, &BTreeMap::new());
    assert_eq!(
        e[0].standing,
        Standing::Fine {
            spell: 7,
            next_in: Duration::from_secs(1)
        }
    );
    age(&mut c, Duration::from_secs(2));
    let e = buff::plan(&c, &s, Duration::ZERO, false, &BTreeMap::new());
    assert!(matches!(e[0].standing, Standing::Due { .. }));
}

#[test]
fn a_buff_on_at_a_lower_level_is_cast_again_at_the_level_the_character_casts_now() {
    let mut c = caster(catalogue(1800), 400);
    lands(&mut c, 3);
    let s = settings(&["Strength Self"]);
    let e = buff::plan(&c, &s, Duration::ZERO, false, &BTreeMap::new());
    assert!(
        matches!(&e[0].standing, Standing::Due { spell: 7, why } if why.contains("lower level")),
        "{e:?}"
    );
    // Another's stronger buff in the family counts as on.
    let mut c = caster(catalogue(1800), 240);
    lands(&mut c, 7);
    let e = buff::plan(&c, &s, Duration::ZERO, false, &BTreeMap::new());
    assert!(
        matches!(e[0].standing, Standing::Fine { spell: 5, .. }),
        "{e:?}"
    );
}

/// A stronger buff is running out and the character casts a weaker one now: the server keeps the
/// weaker one beneath it, so one cast is enough.
#[test]
fn a_buff_a_stronger_one_surpasses_is_cast_once_and_counts() {
    let mut c = caster(catalogue(1800), 240);
    lands(&mut c, 7);
    age(&mut c, Duration::from_secs(1700));
    let s = settings(&["Strength Self"]);
    let mut r = rig(&c, s.clone());
    for _ in 0..60 {
        r.after(0.5);
        let outstanding: Vec<_> = r.world.outstanding.iter().copied().collect();
        for id in outstanding {
            let body = r
                .world
                .sent
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, a)| a.body.clone());
            if let Some(crate::Body::Command(text)) = body {
                if let Some(spell) = spell_of(&text) {
                    let stronger = c.effects.clone();
                    lands(&mut c, spell);
                    c.effects.extend(stronger);
                    set(&mut r, &c);
                }
            }
            r.world.answer(id, Ok(()));
        }
    }
    let casts = commands(&r)
        .iter()
        .filter(|t| spell_of(t).is_some())
        .count();
    assert_eq!(casts, 1, "{:?}", commands(&r));
    let e = buff::plan(&c, &s, Duration::ZERO, false, &BTreeMap::new());
    assert!(
        matches!(e[0].standing, Standing::Fine { spell: 5, .. }),
        "{e:?}"
    );
}

#[test]
fn components_are_counted_before_a_round_and_the_short_ones_named() {
    let mut c = caster(catalogue(1800), 400);
    c.components.insert(7, 1);
    c.components.insert(20, 2);
    let s = settings(&["Strength Self", "Focus Self", "Willpower Self"]);
    let e = buff::plan(&c, &s, Duration::ZERO, false, &BTreeMap::new());
    // Three level VII casts at 400 skill: each burns a Platinum Scarab 0.15 x 0.03 x 300/400 =
    // 0.003375 of the time and a Hyssop 0.15 x 300/400 = 0.1125. Before the last cast, two
    // burns: a Platinum Scarab 0.00675 + 3 x 0.082 + 1 in hand = 1.25 needs 2; a Hyssop 0.225 +
    // 3 x 0.447 + 1 = 2.57 needs 3.
    assert_eq!(
        buff::short_of(&c, &e).as_deref(),
        Some("1 Platinum Scarab and 1 Hyssop")
    );
    // On average the two Hyssops last 2 / 0.3375 = 5.9 rounds, where counting every Hyssop of
    // every cast says none.
    assert_eq!(buff::rounds_left(&c, &e), Some(5));
    let mut r = rig(&c, s);
    r.tick();
    let notes = r.lines(LineKind::Note).join("\n");
    assert!(
        notes.contains("Auto-Buff: This round is short of 1 Platinum Scarab and 1 Hyssop."),
        "{notes}"
    );
    let row = r
        .auto
        .status()
        .feature(BotFeature::SelfBuff)
        .cloned()
        .expect("row");
    assert_eq!(
        row.report.problem.as_deref(),
        Some("Short of 1 Platinum Scarab and 1 Hyssop."),
        "the row's one warning"
    );
    // Plenty: the rounds they last for.
    let c = caster(catalogue(1800), 400);
    let e = buff::plan(
        &c,
        &settings(&["Strength Self"]),
        Duration::ZERO,
        false,
        &BTreeMap::new(),
    );
    assert_eq!(buff::short_of(&c, &e), None);
    // 1000 Hyssops at 0.1125 a round, where counting every Hyssop of every cast says 1000.
    assert_eq!(buff::rounds_left(&c, &e), Some(8888));
}

#[test]
fn a_spell_out_of_a_component_falls_back_a_level_and_a_family_with_none_is_skipped() {
    let mut c = caster(catalogue(1800), 400);
    c.components.insert(7, 0);
    let s = settings(&["Strength Self"]);
    let key = c.book.catalogue.family_named("Strength Self")[0];
    let (sp, short) = buff::choose(&c, key, &s).expect("a lower one");
    assert_eq!((sp.name.as_str(), short), ("Strength Self VI", Some(7)));
    c.components.insert(63, 0);
    assert_eq!(
        buff::choose(&c, key, &s).unwrap_err().sentence(),
        "Strength Self is skipped because no Red Taper is left."
    );
    let mut r = rig(&c, s);
    r.run(3.0, 0.5);
    assert!(r.world.sent.is_empty());
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Auto-Buff: Strength Self is skipped because no Red Taper is left.".to_owned()));
}

#[test]
fn a_spell_the_character_cannot_cast_is_skipped_with_its_reason() {
    let mut c = caster(catalogue(1800), 400);
    c.skills.get_mut(&LIFE).expect("life").trained = false;
    let mut book = (*c.book).clone();
    // No Blood Drinker I (51): level I is cast at any skill.
    book.known.retain(|id| !(11..=17).contains(id) && *id != 51);
    c.book = Arc::new(book);
    c.skills.get_mut(&ITEM).expect("item").current = 15;
    c.equipped.retain(|i| i.id == SWORD);
    let s = settings(&[
        "Armor Self",
        "Focus Self",
        "Blood Drinker",
        "Frost Bane",
        "Strength Self",
    ]);
    let mut r = rig(&c, s);
    r.run(2.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None)], "only Strength Self");
    let row = r
        .auto
        .status()
        .feature(BotFeature::SelfBuff)
        .cloned()
        .expect("row");
    let notes = row.report.notes.join("\n");
    for want in [
        "Frost Bane is not a spell in this world.",
        "Armor Self needs Life Magic, which this character hasn't trained.",
        "This character doesn't know any Focus Self spell.",
        "Blood Drinker II needs Item Enchantment of 85 to cast reliably, and this character has 15.",
    ] {
        assert!(notes.contains(want), "{want} in {notes}");
        assert!(
            r.lines(LineKind::Note)
                .contains(&format!("Auto-Buff: {want}")),
            "{want} logged once"
        );
    }
    // Said once, not every second.
    r.run(10.0, 0.5);
    let n = r
        .lines(LineKind::Note)
        .iter()
        .filter(|l| l.contains("Armor Self needs"))
        .count();
    assert_eq!(n, 1);
}

#[test]
fn item_and_weapon_buffs_go_on_the_worn_items_and_again_before_they_end() {
    let mut c = caster(catalogue(1800), 400);
    c.equipped.push(Item {
        id: WAND + 1,
        name: "Bone Wand".into(),
        item_type: CASTER_TYPE,
        mana: None,
        appraised: Some(crate::sample::read_now()),
        unenchantable: false,
        worn: 0,
    });
    let s = settings(&["Blood Drinker", "Impenetrability"]);
    let mut r = rig(&c, s);
    let sent = serve(&mut r, &mut c, 2);
    assert_eq!(
        sent,
        [cast(57, Some(SWORD)), cast(67, Some(COAT))],
        "Blood Drinker on the sword only, Impenetrability on the coat only"
    );
    let decisions = r.lines(LineKind::Decision).join("\n");
    assert!(
        decisions.contains("casting Blood Drinker VII on Iron Sword"),
        "{decisions}"
    );
    // Not again until five minutes before its 30 minutes end.
    r.run(60.0, 1.0);
    assert_eq!(r.world.sent.len(), 2);
    r.clock.advance(Duration::from_secs(1500));
    r.run(2.0, 0.5);
    assert_eq!(commands(&r)[2], cast(57, Some(SWORD)));
}

#[test]
fn a_fresh_appraisal_another_made_counts_as_the_first_mana_read() {
    let mut c = caster(catalogue(1800), 400);
    lands(&mut c, 7);
    c.equipped[0].mana = Some((900, 1000));
    // The sword was read a moment ago (Auto-Combat reading its damage); the coat never was.
    c.equipped[1].appraised = None;
    let mut s = settings(&[]);
    s.recharge.on = true;
    let mut r = rig(&c, s);
    r.run(20.0, 0.5);
    let reads: Vec<String> = commands(&r)
        .into_iter()
        .filter(|c| c.starts_with("Appraise"))
        .collect();
    assert_eq!(
        reads,
        [String::from(crate::Command::Appraise(COAT))],
        "only the coat is read"
    );
}

#[test]
fn with_auto_buff_off_auto_heal_keeps_recharge_items_going_and_nothing_is_cast() {
    let mut c = caster(catalogue(1800), 400);
    c.mana_sources = vec![ManaSource {
        id: CHARGE,
        name: "Moderate Mana Charge".into(),
        mana: None,
    }];
    // Strength Self is due: with Auto-Buff on it would be cast.
    let mut s = settings(&["Strength Self"]);
    s.recharge.on = true;
    for it in &mut c.equipped {
        it.appraised = None;
    }
    let mut r = rig(&c, s);
    assert!(r.auto.is_on(BotFeature::Vitals), "Auto-Heal came with it");
    r.auto
        .set_feature(&mut r.world, BotFeature::SelfBuff, false)
        .unwrap();
    assert_ne!(r.auto.phase(), crate::Phase::Off, "the bot keeps running");
    // The first read waits 5 seconds from the start.
    r.run(6.0, 0.5);
    assert_eq!(
        commands(&r),
        [String::from(crate::Command::Appraise(SWORD))]
    );
    c.equipped[0].mana = Some((200, 1000));
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.after(1.0);
    assert_eq!(commands(&r)[1..], [on_me(&c, CHARGE)]);
    never_on_gear(&r, &c);
    r.world.answer_last(Ok(()));
    c.equipped[0].mana = Some((1000, 1000));
    set(&mut r, &c);
    r.run(20.0, 0.5);
    assert!(
        commands(&r)
            .iter()
            .all(|c| !c.contains("Cast") && !c.contains("cast")),
        "{:?}",
        commands(&r)
    );
    // Auto-Heal off too: nothing runs, and nothing more goes.
    r.auto
        .set_feature(&mut r.world, BotFeature::Vitals, false)
        .unwrap();
    let sent = r.world.sent.len();
    r.run(20.0, 0.5);
    assert_eq!(r.world.sent.len(), sent);
}

#[test]
fn recharge_items_reads_worn_mana_and_refills_an_item_under_the_line_from_the_first_source() {
    let mut c = caster(catalogue(1800), 400);
    c.mana_sources = vec![
        ManaSource {
            id: STONE,
            name: "Mana Stone".into(),
            mana: Some(4000),
        },
        ManaSource {
            id: CHARGE,
            name: "Moderate Mana Charge".into(),
            mana: None,
        },
    ];
    let mut s = settings(&[]);
    s.profiles[0].families.push("Strength Self".into());
    s.recharge.on = true;
    lands(&mut c, 7);
    for it in &mut c.equipped {
        it.appraised = None;
    }
    let mut r = rig(&c, s);
    // The worn items' mana is read beside the turn, a few seconds after Auto-Buff starts and one
    // every 5 seconds at most.
    r.tick();
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    r.run(5.0, 0.5);
    assert_eq!(
        commands(&r),
        [String::from(crate::Command::Appraise(SWORD))]
    );
    let read: Vec<bool> = r
        .auto
        .log()
        .lines()
        .filter(|l| l.text.contains("reading the mana"))
        .map(|l| l.routine)
        .collect();
    assert_eq!(
        read,
        [true],
        "a mana read is routine detail, off the chat's tab"
    );
    c.equipped[0].mana = Some((200, 1000));
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.after(1.0);
    // The sword at 20 percent: refilled before anything else, from the stone with the most
    // charge read, used on the character so that every worn item is refilled.
    assert_eq!(commands(&r)[1], on_me(&c, STONE));
    let row = r
        .auto
        .status()
        .feature(BotFeature::SelfBuff)
        .cloned()
        .expect("row");
    assert_eq!(
        row.report.doing.as_deref(),
        Some("Refilling Iron Sword from Mana Stone.")
    );
    r.world.answer_last(Ok(()));
    r.run(5.0, 0.5);
    // Read again after the refill, then the coat, which holds no mana and is not read again.
    assert_eq!(
        commands(&r)[2],
        String::from(crate::Command::Appraise(SWORD))
    );
    c.equipped[0].mana = Some((1000, 1000));
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(5.0, 0.5);
    assert_eq!(
        commands(&r)[3],
        String::from(crate::Command::Appraise(COAT))
    );
    c.equipped[1].mana = Some((0, 0));
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(60.0, 1.0);
    assert_eq!(r.world.sent.len(), 4);
    // Ten minutes on, the sword is read again; the coat never.
    r.clock.advance(Duration::from_secs(600));
    r.run(1.0, 0.5);
    assert_eq!(
        commands(&r)[4],
        String::from(crate::Command::Appraise(SWORD))
    );
    r.world.answer_last(Ok(()));
    r.run(5.0, 0.5);
    assert_eq!(r.world.sent.len(), 5);
    // During an attack swing the client is not ready for an item: no refill until it is, and
    // a refusal for that sets no source aside.
    c.equipped[0].mana = Some((10, 1000));
    c.items_ready = false;
    set(&mut r, &c);
    let sent = r.world.sent.len();
    r.run(3.0, 0.5);
    assert_eq!(r.world.sent.len(), sent, "nothing during the swing");
    c.items_ready = true;
    set(&mut r, &c);
    r.run(1.0, 0.5);
    // The stone gave its mana, though its charge still reads 4000: the charge now.
    assert_eq!(commands(&r)[sent], on_me(&c, CHARGE), "then the refill");
    r.world.answer_last(Err("refused by the client"));
    r.run(1.0, 0.5);
    assert_eq!(
        commands(&r)[sent + 1],
        on_me(&c, CHARGE),
        "a refusal for readiness keeps the charge"
    );
    c.equipped[0].mana = Some((1000, 1000));
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(5.0, 0.5);
    assert_eq!(
        commands(&r)[sent + 2],
        String::from(crate::Command::Appraise(SWORD))
    );
    r.world.answer_last(Ok(()));
    r.run(1.0, 0.5);
    // Under the line with nothing to refill from: said on the row.
    c.mana_sources.clear();
    c.equipped[0].mana = Some((10, 1000));
    set(&mut r, &c);
    r.run(2.0, 0.5);
    let row = r
        .auto
        .status()
        .feature(BotFeature::SelfBuff)
        .cloned()
        .expect("row");
    assert!(row.report.notes.contains(
        &"Iron Sword is low on mana and no charged mana stone or Mana Charge is in the pack."
            .to_owned()
    ));
    never_on_gear(&r, &c);
}

/// The commands that used a stone or charge of `c`'s.
fn stone_uses(r: &Rig, c: &Character) -> Vec<String> {
    commands(r)
        .into_iter()
        .filter(|cmd| {
            c.mana_sources
                .iter()
                .any(|m| cmd.starts_with(&format!("UseOn {{ item: {},", m.id)))
        })
        .collect()
}

/// `stone` used on the character, which refills every worn item.
fn on_me(c: &Character, stone: u32) -> String {
    String::from(crate::Command::UseOn {
        item: stone,
        target: c.id,
    })
}

/// The rule that is never broken: a stone or charge is used on the character, never on an item,
/// which an empty stone would drain and destroy.
fn never_on_gear(r: &Rig, c: &Character) {
    for cmd in stone_uses(r, c) {
        for it in c.equipped.iter().chain(&c.stowed) {
            for m in &c.mana_sources {
                assert_ne!(
                    cmd,
                    String::from(crate::Command::UseOn {
                        item: m.id,
                        target: it.id
                    }),
                    "a stone was used on {}",
                    it.name
                );
            }
        }
        assert!(
            cmd.ends_with(&format!("target: {} }}", c.id)),
            "a stone went on something other than the character: {cmd}"
        );
    }
}

/// Recharge Items alone, with Auto-Buff off and Auto-Heal on: the sword at `sword` of 1000 mana
/// read a moment ago, the coat holding none, and `sources` in the pack.
fn refill_rig(sword: u32, sources: &[(u32, &str, Option<u32>)]) -> (Rig, Character) {
    let mut c = caster(catalogue(1800), 400);
    c.mana_sources = sources
        .iter()
        .map(|(id, name, mana)| ManaSource {
            id: *id,
            name: (*name).to_owned(),
            mana: *mana,
        })
        .collect();
    c.equipped[0].mana = Some((sword, 1000));
    c.equipped[1].mana = Some((0, 0));
    for it in &mut c.equipped {
        it.appraised = Some(crate::sample::read_now());
    }
    let mut s = settings(&[]);
    s.recharge.on = true;
    let mut r = rig(&c, s);
    r.auto
        .set_feature(&mut r.world, BotFeature::SelfBuff, false)
        .unwrap();
    (r, c)
}

/// The server's lines this tick, gone by the next.
fn hear(r: &mut Rig, lines: &[&str]) {
    r.world.obs.loot_lines = lines.iter().map(|l| (*l).to_owned()).collect();
    r.after(0.5);
    r.world.obs.loot_lines.clear();
}

const STONE_B: u32 = 0x5000_0012;
const STONE_C: u32 = 0x5000_0013;

#[test]
fn a_stone_or_charge_is_only_ever_used_on_the_character_and_never_on_a_worn_item() {
    // Every way to a refill: the sword's read under the line, the server's word for the coat,
    // a stone read first, and the macro off.
    let (mut r, mut c) = refill_rig(
        100,
        &[
            (STONE, "Major Mana Stone", Some(3000)),
            (CHARGE, "Titan Mana Charge", None),
            (STONE_B, "Greater Mana Stone", None),
        ],
    );
    r.run(2.0, 0.5);
    assert_eq!(stone_uses(&r, &c), [on_me(&c, STONE)]);
    r.world.answer_last(Ok(()));
    c.equipped[0].mana = Some((1000, 1000));
    set(&mut r, &c);
    r.run(10.0, 0.5);
    let outstanding: Vec<_> = r.world.outstanding.iter().copied().collect();
    for id in outstanding {
        r.world.answer(id, Ok(()));
    }
    hear(&mut r, &["Your Chainmail Coat is out of Mana."]);
    r.run(2.0, 0.5);
    assert_eq!(
        stone_uses(&r, &c).last(),
        Some(&on_me(&c, CHARGE)),
        "the server's word, with the stone empty: the charge"
    );
    r.world.answer_last(Ok(()));
    hear(&mut r, &["Your items are fully charged."]);
    r.run(5.0, 0.5);
    never_on_gear(&r, &c);
    // With the macro off as well.
    let (mut r, c) = refill_rig(50, &[(STONE, "Mana Stone", Some(5000))]);
    r.auto
        .set_option(BotFeature::SelfBuff, "recharge_macro_off", "yes")
        .unwrap();
    r.auto
        .set_feature(&mut r.world, BotFeature::Vitals, false)
        .unwrap();
    r.run(2.0, 0.5);
    assert_eq!(stone_uses(&r, &c), [on_me(&c, STONE)]);
    never_on_gear(&r, &c);
}

#[test]
fn only_the_ordinary_stones_and_charges_refill_and_a_special_stone_only_where_items_names_it() {
    let pack = [
        (STONE, "Aligned Mana Stone", Some(9000)),
        (STONE_B, "Unstable Mana Stone", Some(8000)),
        (STONE_C, "Major Mana Stone", Some(3000)),
        (CHARGE, "Titan Mana Charge", None),
    ];
    let (mut r, c) = refill_rig(100, &pack);
    r.run(2.0, 0.5);
    assert_eq!(
        stone_uses(&r, &c),
        [on_me(&c, STONE_C)],
        "the Major stone, never a special one"
    );
    // Named in the Items list: that stone, and the charges, but no stone it doesn't name.
    for (named, want) in [
        ("Aligned Mana Stone", STONE),
        ("Greater Mana Stone", CHARGE),
    ] {
        let (mut r, c) = refill_rig(100, &pack);
        r.auto
            .set_option(BotFeature::SelfBuff, "recharge_sources", named)
            .unwrap();
        r.run(2.0, 0.5);
        assert_eq!(stone_uses(&r, &c), [on_me(&c, want)], "{named}");
    }
    // An Eternal Mana Charge first, its charge unread.
    let mut eternal = pack.to_vec();
    eternal.push((0x5000_0014, "Eternal Mana Charge", None));
    let (mut r, c) = refill_rig(100, &eternal);
    r.run(2.0, 0.5);
    assert_eq!(stone_uses(&r, &c), [on_me(&c, 0x5000_0014)]);
}

#[test]
fn a_drain_heard_has_the_stones_that_read_empty_read_again_once() {
    let reads = |r: &Rig| {
        commands(r)
            .iter()
            .filter(|cmd| **cmd == String::from(crate::Command::Appraise(STONE)))
            .count()
    };
    // The sword is full, so nothing asks for the stone.
    let (mut r, _c) = refill_rig(1000, &[(STONE, "Greater Mana Stone", Some(0))]);
    r.run(4.0, 0.5);
    assert_eq!(reads(&r), 0, "{:?}", commands(&r));
    // A drain by hand: the stone may hold mana now.
    hear(
        &mut r,
        &["The Mana Stone drains 4,000 points of mana from the Pyreal Ring."],
    );
    r.run(2.0, 0.5);
    assert_eq!(reads(&r), 1, "{:?}", commands(&r));
    r.world.answer_last(Ok(()));
    r.run(8.0, 0.5);
    assert_eq!(reads(&r), 1, "once");
}

#[test]
fn a_stone_whose_charge_is_unread_is_read_first_then_used_and_an_empty_one_never() {
    let (mut r, mut c) = refill_rig(100, &[(STONE, "Greater Mana Stone", None)]);
    r.run(2.0, 0.5);
    assert_eq!(
        commands(&r),
        [String::from(crate::Command::Appraise(STONE))],
        "read, not used"
    );
    let row = r
        .auto
        .status()
        .feature(BotFeature::SelfBuff)
        .cloned()
        .expect("row");
    assert!(
        row.report.notes.contains(
            &"Iron Sword is low on mana. A mana stone is read for its charge first.".to_owned()
        ),
        "{:?}",
        row.report.notes
    );
    c.mana_sources[0].mana = Some(3000);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(6.0, 0.5);
    assert_eq!(stone_uses(&r, &c), [on_me(&c, STONE)], "then it refills");
    assert_eq!(
        commands(&r)
            .iter()
            .filter(|cmd| **cmd == String::from(crate::Command::Appraise(STONE)))
            .count(),
        1,
        "read once"
    );
    // A stone read as empty is never used, and is not read again for 5 minutes.
    let (mut r, c) = refill_rig(100, &[(STONE, "Greater Mana Stone", Some(0))]);
    r.run(60.0, 1.0);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    // A Mana Charge needs no read.
    let (mut r, c2) = refill_rig(100, &[(CHARGE, "Massive Mana Charge", Some(0))]);
    r.run(2.0, 0.5);
    assert_eq!(stone_uses(&r, &c2), [on_me(&c2, CHARGE)]);
    never_on_gear(&r, &c);
}

#[test]
fn the_servers_low_on_mana_refills_though_the_read_says_otherwise_until_it_says_full() {
    let (mut r, c) = refill_rig(
        900,
        &[
            (CHARGE, "Great Mana Charge", Some(1000)),
            (STONE, "Great Mana Charge", Some(1000)),
        ],
    );
    r.run(30.0, 1.0);
    assert!(stone_uses(&r, &c).is_empty(), "the read says 90 percent");
    hear(&mut r, &["Your Iron Sword is low on Mana."]);
    r.run(1.0, 0.5);
    assert_eq!(
        stone_uses(&r, &c),
        [on_me(&c, CHARGE)],
        "the server's word wins"
    );
    r.world.obs.loot_lines = vec![
        "The Mana Stone gives 1,000 points of mana to the following items: Iron Sword.\nYou need 2,000 more mana to fully charge your items.".to_owned(),
    ];
    r.world.answer_last(Ok(()));
    r.after(0.5);
    r.world.obs.loot_lines.clear();
    r.run(2.0, 0.5);
    assert_eq!(
        stone_uses(&r, &c),
        [on_me(&c, CHARGE), on_me(&c, STONE)],
        "still short of full: the next charge"
    );
    r.world.obs.loot_lines = vec![
        "The Mana Stone gives 1,000 points of mana to the following items: Iron Sword.".to_owned(),
        "Your items are fully charged.".to_owned(),
    ];
    r.world.answer_last(Ok(()));
    r.after(0.5);
    r.world.obs.loot_lines.clear();
    r.run(300.0, 2.0);
    assert_eq!(stone_uses(&r, &c).len(), 2, "full: back to the reads");
    never_on_gear(&r, &c);
}

#[test]
fn a_stone_that_gave_its_mana_is_not_used_again_and_fully_charged_holds_the_refills() {
    let (mut r, mut c) = refill_rig(
        0,
        &[
            (STONE, "Major Mana Stone", Some(3000)),
            (STONE_B, "Greater Mana Stone", Some(2000)),
            (STONE_C, "Mana Stone", Some(1000)),
        ],
    );
    // Each read of the sword answered at once; its read stays where the test puts it.
    let serve_reads = |r: &mut Rig| {
        let read = String::from(crate::Command::Appraise(SWORD));
        let ids: Vec<_> = r
            .world
            .sent
            .iter()
            .filter(|(id, a)| {
                r.world.outstanding.contains(id)
                    && matches!(&a.body, crate::Body::Command(t) if *t == read)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            r.world.answer(id, Ok(()));
        }
    };
    r.run(1.0, 0.5);
    assert_eq!(stone_uses(&r, &c), [on_me(&c, STONE)], "the fullest stone");
    r.world.obs.loot_lines = vec![
        "The Mana Stone gives 3,000 points of mana to the following items: Iron Sword.\nYou need 2,000 more mana to fully charge your items.".to_owned(),
    ];
    r.world.answer_last(Ok(()));
    r.after(0.5);
    r.world.obs.loot_lines.clear();
    for _ in 0..20 {
        r.after(0.5);
        serve_reads(&mut r);
    }
    assert_eq!(
        stone_uses(&r, &c),
        [on_me(&c, STONE), on_me(&c, STONE_B)],
        "the sword still reads empty: stone B, not A again, whose charge still reads 3000"
    );
    r.world.obs.loot_lines = vec![
        "The Mana Stone gives 2,000 points of mana to the following items: Iron Sword.\nYour items are fully charged.".to_owned(),
    ];
    r.world.answer_last(Ok(()));
    r.after(0.5);
    r.world.obs.loot_lines.clear();
    for _ in 0..1200 {
        r.after(1.0);
        serve_reads(&mut r);
    }
    assert_eq!(
        stone_uses(&r, &c).len(),
        2,
        "the same read as when the server said full counts as full, past the 2 minutes too"
    );
    // A newer read is real again.
    c.equipped[0].mana = Some((100, 1000));
    set(&mut r, &c);
    r.run(2.0, 0.5);
    assert_eq!(stone_uses(&r, &c).last(), Some(&on_me(&c, STONE_C)));
    never_on_gear(&r, &c);
}

#[test]
fn a_refill_with_no_answer_sets_the_stone_aside_five_minutes_and_an_eternal_charge_twenty_seconds()
{
    let (mut r, c) = refill_rig(100, &[(STONE, "Major Mana Stone", Some(3000))]);
    r.run(1.0, 0.5);
    assert_eq!(stone_uses(&r, &c).len(), 1);
    // No answer: it times out at 8 seconds.
    r.run(60.0, 1.0);
    assert_eq!(stone_uses(&r, &c).len(), 1, "set aside");
    r.run(250.0, 2.0);
    assert_eq!(stone_uses(&r, &c).len(), 2, "tried again after 5 minutes");
    let (mut r, c) = refill_rig(500, &[(CHARGE, "Eternal Mana Charge", None)]);
    r.run(1.0, 0.5);
    assert_eq!(
        stone_uses(&r, &c),
        [on_me(&c, CHARGE)],
        "under 75 percent with an Eternal Mana Charge"
    );
    r.run(9.0, 1.0);
    assert_eq!(stone_uses(&r, &c).len(), 1, "set aside after the timeout");
    r.run(21.0, 1.0);
    assert_eq!(stone_uses(&r, &c).len(), 2, "tried again within 20 seconds");
    never_on_gear(&r, &c);
}

#[test]
fn with_the_macro_off_stones_refill_while_auto_buff_and_auto_heal_are_both_off() {
    for macro_off in [true, false] {
        let (mut r, c) = refill_rig(100, &[(STONE, "Major Mana Stone", Some(3000))]);
        let word = if macro_off { "yes" } else { "no" };
        r.auto
            .set_option(BotFeature::SelfBuff, "recharge_macro_off", word)
            .unwrap();
        r.auto
            .set_feature(&mut r.world, BotFeature::Vitals, false)
            .unwrap();
        assert!(!r.auto.is_on(BotFeature::SelfBuff) && !r.auto.is_on(BotFeature::Vitals));
        r.run(3.0, 0.5);
        assert_eq!(r.auto.off_duty_wanted(), macro_off, "{word}");
        if macro_off {
            assert_eq!(stone_uses(&r, &c), [on_me(&c, STONE)]);
            assert!(
                r.auto
                    .log()
                    .lines()
                    .any(|l| l.text.contains("while its feature is off")),
                "said in the log"
            );
        } else {
            assert!(commands(&r).is_empty(), "{:?}", commands(&r));
        }
    }
    // With nothing to refill from, nothing is wanted with the macro off.
    let (mut r, _) = refill_rig(100, &[]);
    r.auto
        .set_option(BotFeature::SelfBuff, "recharge_macro_off", "yes")
        .unwrap();
    r.auto
        .set_feature(&mut r.world, BotFeature::Vitals, false)
        .unwrap();
    r.run(3.0, 0.5);
    assert!(!r.auto.off_duty_wanted());
    assert!(commands(&r).is_empty());
}

#[test]
fn the_gate_refuses_auto_buff_then_allows_it_then_at_the_keyboard_waits_when_the_player_is_away() {
    let mut c = caster(catalogue(1800), 400);
    let mut r = Rig::new();
    r.auto.add(Box::new(AutoBuff::new(settings(&[
        "Strength Self",
        "Focus Self",
    ]))));
    set(&mut r, &c);
    r.world
        .set_policy(&[(BotFeature::SelfBuff, BotRule::Deny)], &[]);
    assert_eq!(
        r.on(BotFeature::SelfBuff).unwrap_err(),
        "This server blocks Auto-Buff."
    );
    r.run(2.0, 0.5);
    assert!(r.world.sent.is_empty());
    r.world
        .set_policy(&[(BotFeature::SelfBuff, BotRule::Allow)], &[]);
    r.on(BotFeature::SelfBuff).expect("allowed now");
    r.tick();
    assert_eq!(commands(&r), [cast(17, None)]);
    // At the keyboard, ten minutes: the casts go on while the player is there...
    r.world
        .set_policy(&[(BotFeature::SelfBuff, BotRule::Attended)], &[]);
    r.world.policy.bots.attended_minutes = 10;
    lands(&mut c, 17);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(5.0, 0.5);
    assert_eq!(r.world.sent.len(), 2);
    r.world.answer_last(Ok(()));
    lands(&mut c, 7);
    set(&mut r, &c);
    // ...and wait once the player is away ten minutes.
    c.effects.clear();
    set(&mut r, &c);
    r.clock.advance(Duration::from_secs(600));
    r.run(3.0, 0.5);
    let sent = r.world.sent.len();
    r.run(30.0, 0.5);
    assert_eq!(r.world.sent.len(), sent, "no casts while away");
    assert!(r
        .auto
        .status()
        .feature(BotFeature::SelfBuff)
        .is_some_and(|f| f.away));
    // A key brings it back.
    r.auto.note_input(InputKind::Other);
    r.run(2.0, 0.5);
    assert!(r.world.sent.len() > sent);
}

#[test]
fn auto_buff_takes_up_its_wand_and_casts_while_the_player_moves() {
    // A fighter: sword in hand, the wand in the pack, at peace after a fight.
    let mut c = caster(catalogue(1800), 400);
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Peace;
    let mut r = rig(&c, settings(&["Strength Self"]));
    // The player keeps moving the whole time.
    let moves = |r: &mut Rig, secs: f64| {
        r.auto.note_input(InputKind::Movement);
        r.after(secs);
    };
    moves(&mut r, 0.1);
    assert_eq!(commands(&r), [String::from(crate::Command::Wield(WAND))]);
    c.caster = Some(WAND);
    c.weapon = None;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    moves(&mut r, 0.5);
    assert_eq!(commands(&r)[1], String::from(crate::Command::Fight(true)));
    moves(&mut r, 0.1);
    assert_eq!(r.world.count("halt"), 0, "a step stops no stance change");
    c.stance = Stance::Magic;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    moves(&mut r, 0.5);
    moves(&mut r, 0.5);
    assert_eq!(commands(&r)[2], cast(7, None));
    moves(&mut r, 0.5);
    assert_eq!(r.world.count("halt"), 0, "nor a cast");
    assert_eq!(r.auto.status().held, Some(crate::Held::Controls));
}

#[test]
fn pause_stop_all_and_panic_mid_profile_stop_the_casts() {
    let fams = [
        "Strength Self",
        "Focus Self",
        "Willpower Self",
        "Armor Self",
    ];
    let mut c = caster(catalogue(1800), 400);
    // Pause after the first cast; resume carries on with the next.
    let mut r = rig(&c, settings(&fams));
    r.tick();
    r.auto.pause(&mut r.world);
    lands(&mut c, 17);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(10.0, 0.5);
    assert_eq!(r.world.sent.len(), 1, "nothing while paused");
    assert!(matches!(r.auto.phase(), Phase::Paused { .. }));
    r.auto.resume();
    r.run(2.0, 0.5);
    assert_eq!(commands(&r)[1], cast(27, None), "Willpower next");
    // Stop All: off, nothing more, no peace asked.
    r.auto.stop_all(&mut r.world);
    r.run(10.0, 0.5);
    assert_eq!(r.world.sent.len(), 2);
    assert_eq!(r.auto.phase(), Phase::Stopped("Stopped by you.".into()));
    assert_eq!(r.world.count("peace"), 0);
    // Panic: the same, and peace.
    let mut c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&fams));
    r.tick();
    lands(&mut c, 17);
    set(&mut r, &c);
    r.auto.panic(&mut r.world);
    r.run(10.0, 0.5);
    assert_eq!(r.world.sent.len(), 1);
    assert_eq!(r.world.count("peace"), 1);
    assert!(!r.auto.is_on(BotFeature::SelfBuff));
}

#[test]
fn a_fizzle_is_cast_again_and_five_failures_in_a_row_leave_the_spell_for_a_while() {
    let c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Strength Self", "Focus Self"]));
    r.tick();
    // Fizzles, too busy and no answer say nothing of the spell.
    for why in [
        "failed (0x0402)",
        "failed (0x001D)",
        "busy",
        "failed (0x0402)",
    ] {
        r.world.answer_last(Err(why));
        r.run(1.5, 0.5);
    }
    assert_eq!(commands(&r), vec![cast(17, None); 5]);
    for _ in 0..4 {
        r.world.answer_last(Err("failed (0x04FF)"));
        r.run(1.5, 0.5);
    }
    assert_eq!(commands(&r), vec![cast(17, None); 9]);
    r.world.answer_last(Err("failed (0x04FF)"));
    r.run(1.5, 0.5);
    assert_eq!(
        commands(&r)[9],
        cast(7, None),
        "Strength Self, Focus Self left"
    );
    assert!(r.lines(LineKind::Note).contains(
        &"Auto-Buff: Focus Self VII failed 5 consecutive times. Retrying in 2 minutes.".to_owned()
    ));
}

#[test]
fn a_refusal_casting_again_cannot_mend_skips_the_family_with_the_servers_reason() {
    let c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Strength Self", "Focus Self"]));
    r.tick();
    r.world.answer_last(Err("refused (0x03FE)"));
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [cast(17, None), cast(7, None)]);
    assert!(r.lines(LineKind::Note).contains(
        &"Auto-Buff: Focus Self is skipped: the server said this character doesn't know the spell."
            .to_owned()
    ));
    // Too little mana: wait for it, then the same spell again.
    let c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.tick();
    r.world.answer_last(Err("failed (0x0401)"));
    r.run(5.0, 0.5);
    assert_eq!(r.world.sent.len(), 1);
    r.run(7.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None), cast(7, None)]);
}

#[test]
fn a_character_with_a_weapon_holds_a_caster_from_the_pack_and_puts_the_weapon_back() {
    let mut c = caster(catalogue(1800), 400);
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Peace;
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.tick();
    assert_eq!(commands(&r), [String::from(crate::Command::Wield(WAND))]);
    c.caster = Some(WAND);
    c.weapon = None;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.after(0.5);
    assert_eq!(commands(&r)[1], String::from(crate::Command::Fight(true)));
    c.stance = Stance::Magic;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[2], cast(7, None));
    lands(&mut c, 7);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.5, 0.5);
    assert_eq!(commands(&r)[3], String::from(crate::Command::Wield(SWORD)));
    c.caster = None;
    c.weapon = Some(SWORD);
    c.stance = Stance::Melee;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.5, 0.5);
    assert_eq!(commands(&r)[4], String::from(crate::Command::Fight(false)));
    c.stance = Stance::Peace;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(5.0, 0.5);
    assert_eq!(r.world.sent.len(), 5);
    assert!(r
        .lines(LineKind::Decision)
        .contains(&"Auto-Buff finished: One buff was cast.".to_owned()));
    // Its weapon buff goes on the sword put away for the round.
    let mut c = caster(catalogue(1800), 400);
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Melee;
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    r.tick();
    assert_eq!(commands(&r), [String::from(crate::Command::Wield(WAND))]);
    c.caster = Some(WAND);
    c.weapon = None;
    c.stance = Stance::Magic;
    let sword = c.equipped.remove(0);
    c.stowed = vec![sword];
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1], cast(57, Some(SWORD)));
    assert!(r
        .lines(LineKind::Decision)
        .contains(&"Auto-Buff: casting Blood Drinker VII on Iron Sword.".to_owned()));
    // No caster anywhere: said, and nothing sent.
    let mut c = caster(catalogue(1800), 400);
    c.caster = None;
    c.stance = Stance::Peace;
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(3.0, 0.5);
    assert!(r.world.sent.is_empty());
    let notes = r.lines(LineKind::Note).join("\n");
    assert!(
        notes.contains("needs a wand, staff or orb to cast"),
        "{notes}"
    );
    // The wand is back from the corpse: cast at once.
    c.caster = Some(WAND);
    c.stance = Stance::Magic;
    set(&mut r, &c);
    r.run(3.0, 0.5);
    assert!(!r.world.sent.is_empty(), "no buff with the wand back");
}

#[test]
fn a_caster_held_only_to_cast_does_not_count_as_giving_the_buff() {
    let mut c = caster(catalogue(1800), 400);
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Peace;
    let strength = c.book.catalogue.spells[&7].clone();
    // The wand gives Strength Self for as long as it is held.
    let given = Effect {
        spell: 7,
        category: strength.family.category,
        difficulty: strength.difficulty,
        left: None,
        source: Some(WAND),
    };
    let mut r = rig(&c, settings(&["Strength Self"]));
    let mut seen = 0;
    for _ in 0..120 {
        r.after(0.5);
        let sent = commands(&r);
        for text in &sent[seen..] {
            if *text == String::from(crate::Command::Wield(WAND)) {
                c.caster = Some(WAND);
                c.weapon = None;
                c.effects.push(given);
            } else if *text == String::from(crate::Command::Wield(SWORD)) {
                c.caster = None;
                c.weapon = Some(SWORD);
                c.effects.retain(|e| e.source != Some(WAND));
            } else if *text == String::from(crate::Command::Fight(true)) {
                c.stance = Stance::Magic;
            } else if *text == String::from(crate::Command::Fight(false)) {
                c.stance = Stance::Peace;
            } else if spell_of(text) == Some(7) {
                c.effects.push(Effect {
                    left: strength.duration,
                    source: None,
                    ..given
                });
            }
        }
        seen = sent.len();
        set(&mut r, &c);
        let outstanding: Vec<_> = r.world.outstanding.iter().copied().collect();
        for id in outstanding {
            r.world.answer(id, Ok(()));
        }
    }
    // One round: the wand out, one cast, the sword back. No swapping to and fro.
    assert_eq!(
        commands(&r),
        [
            String::from(crate::Command::Wield(WAND)),
            String::from(crate::Command::Fight(true)),
            cast(7, None),
            String::from(crate::Command::Wield(SWORD)),
            String::from(crate::Command::Fight(false)),
        ]
    );
    // A character who fights with the wand keeps what it gives.
    let mut c = caster(catalogue(1800), 400);
    c.effects.push(given);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(3.0, 0.5);
    assert!(r.world.sent.is_empty());
}

#[test]
fn the_row_says_its_profile_what_it_is_casting_and_what_is_next() {
    let mut c = caster(catalogue(1800), 400);
    // 100 Hyssops at 3 x 0.1125 a round.
    c.components.insert(20, 100);
    let mut r = rig(
        &c,
        settings(&["Strength Self", "Focus Self", "Willpower Self"]),
    );
    r.tick();
    let row = r
        .auto
        .status()
        .feature(BotFeature::SelfBuff)
        .cloned()
        .expect("row");
    assert_eq!(
        row.report.settings.as_deref(),
        Some("Profile Test. Rebuff 5 minutes before a buff ends.")
    );
    assert_eq!(
        row.report.doing.as_deref(),
        Some("Casting Focus Self VII. 2 more to go.")
    );
    serve(&mut r, &mut c, 3);
    r.run(2.0, 0.5);
    let row = r
        .auto
        .status()
        .feature(BotFeature::SelfBuff)
        .cloned()
        .expect("row");
    assert_eq!(
        row.report.doing.as_deref(),
        Some("Next is Focus Self VII in 20 minutes.")
    );
    assert_eq!(
        row.report.supplies.as_deref(),
        Some("Components for about 296 more rounds.")
    );
    assert!(row.report.notes.is_empty(), "{:?}", row.report.notes);
}

#[test]
fn the_standard_profile_takes_the_attributes_and_the_trained_skills_buffs() {
    let mut cat = catalogue(1800);
    let mut extra = Vec::new();
    family(
        &mut extra,
        81,
        "Axe Mastery Self",
        17,
        School::Creature,
        Aim::Caster,
        1800,
    );
    let mut spells: Vec<Spell> = cat.spells.values().cloned().collect();
    spells.extend(extra);
    cat = Catalogue::new(spells, cat.components.clone());
    let mut c = caster(cat, 400);
    c.skills.insert(
        0x1,
        Skill {
            name: "Axe".into(),
            current: 200,
            trained: true,
        },
    );
    let names = buff::standard_families(&c, true);
    assert!(names.contains(&"Axe Mastery Self".to_owned()));
    assert!(names.contains(&"Creature Enchantment Mastery Self".to_owned()));
    let (w, missing) = buff::wanted(&c, &BuffSettings::default());
    assert!(
        missing.is_empty(),
        "the standard profile leaves out what the era lacks"
    );
    assert_eq!(w[0].name, "Creature Enchantment Mastery Self");
    assert!(w
        .iter()
        .any(|w| w.name == "Blood Drinker" && w.item == Some(SWORD)));
}

#[test]
fn the_standard_profile_keeps_rynthais_order_and_casts_the_defenses_untrained() {
    let cat = catalogue(1800);
    let mut spells: Vec<Spell> = cat.spells.values().cloned().collect();
    for (n, name) in [
        "Life Magic Mastery Self",
        "Heavy Weapons Mastery Self",
        "Alchemy Mastery Self",
        "Invulnerability Self",
        "Impregnability Self",
    ]
    .into_iter()
    .enumerate()
    {
        let base = 82 + u32::try_from(n).expect("few");
        family(
            &mut spells,
            base,
            name,
            17,
            School::Creature,
            Aim::Caster,
            1800,
        );
    }
    let mut c = caster(Catalogue::new(spells, cat.components.clone()), 400);
    for (id, name, trained) in [
        (0x2, "Melee Defense", false),
        (0x3, "Alchemy", true),
        (0x4, "Heavy Weapons", true),
        (0x5, "Life Magic", true),
    ] {
        c.skills.insert(
            id,
            Skill {
                name: name.into(),
                current: 200,
                trained,
            },
        );
    }
    let names = buff::standard_families(&c, true);
    let at = |n: &str| {
        names
            .iter()
            .position(|o| o == n)
            .unwrap_or_else(|| panic!("{n} is on the list: {names:?}"))
    };
    assert_eq!(
        &names[..4],
        [
            "Creature Enchantment Mastery Self",
            "Focus Self",
            "Willpower Self",
            "Life Magic Mastery Self"
        ]
    );
    assert!(at("Strength Self") < at("Invulnerability Self"));
    assert!(at("Impregnability Self") < at("Heavy Weapons Mastery Self"));
    assert!(at("Heavy Weapons Mastery Self") < at("Alchemy Mastery Self"));
    assert!(at("Alchemy Mastery Self") < at("Regeneration Self"));
    assert!(at("Bludgeoning Protection Self") < at("Blood Drinker"));
    assert_eq!(names.last().map(String::as_str), Some("Piercing Bane"));
    assert!(!names.iter().any(|n| n == "Mana Conversion Mastery Self"));
    assert!(buff::left_out(&c, &BuffSettings::default())
        .iter()
        .all(|l| !l.contains("Invulnerability")));
}

#[test]
fn families_added_and_left_out_change_the_buffs_cast_and_a_name_not_in_this_world_is_said() {
    let c = caster(catalogue(1800), 400);
    let mut s = settings(&["Strength Self", "Armor Self"]);
    s.extra = vec![
        "Focus Self".into(),
        "strength self".into(),
        "Dragon Breath Self".into(),
    ];
    s.skip = vec!["Armor Self".into()];
    let (w, missing) = buff::wanted(&c, &s);
    let names: Vec<&str> = w.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(
        names,
        ["Focus Self", "Strength Self"],
        "added once each, the skipped one left out"
    );
    assert_eq!(missing, ["Dragon Breath Self"]);
    // An added family the standard profile already has is not cast twice.
    let std = BuffSettings {
        extra: vec!["Focus Self".into()],
        skip: vec!["Willpower Self".into()],
        ..BuffSettings::default()
    };
    let (w, _) = buff::wanted(&c, &std);
    assert_eq!(w.iter().filter(|w| w.name == "Focus Self").count(), 1);
    assert!(w.iter().all(|w| w.name != "Willpower Self"));
}

#[test]
fn a_named_item_takes_only_its_buffs_and_one_never_buffed_takes_none() {
    let c = caster(catalogue(1800), 400);
    let mut s = settings(&["Blood Drinker", "Impenetrability"]);
    s.buffed = vec![
        crate::BuffedItem {
            name: Some("iron sword".into()),
            never: true,
            ..crate::BuffedItem::default()
        },
        crate::BuffedItem {
            id: Some(COAT),
            families: vec!["Impenetrability".into()],
            ..crate::BuffedItem::default()
        },
    ];
    let (w, _) = buff::wanted(&c, &s);
    let on: Vec<(&str, Option<u32>)> = w.iter().map(|w| (w.name.as_str(), w.item)).collect();
    assert_eq!(
        on,
        [("Impenetrability", Some(COAT))],
        "the sword is never buffed"
    );
    s.buffed[1].families = vec!["Blood Drinker".into()];
    let (w, _) = buff::wanted(&c, &s);
    assert!(
        w.is_empty(),
        "the coat takes only Blood Drinker, which no coat takes: {w:?}"
    );
}

// Buffs given by worn items and buffs already on items
// -------------------------------------------------------------------------------------------------

/// Strength Self at `level` (1 to 7) given by the worn Iron Sword, for as long as it is worn.
fn from_sword(c: &mut Character, level: u32) {
    let sp = c.book.catalogue.spells[&level].clone();
    c.effects.push(Effect {
        spell: sp.id,
        category: sp.family.category,
        difficulty: sp.difficulty,
        left: None,
        source: Some(SWORD),
    });
}

fn notes(r: &Rig) -> Vec<String> {
    r.auto
        .status()
        .feature(BotFeature::SelfBuff)
        .map(|f| f.report.notes.clone())
        .unwrap_or_default()
}

#[test]
fn a_worn_items_spell_at_the_level_cast_or_higher_covers_the_buff_and_the_row_names_the_item() {
    for level in [7, 8] {
        let mut c = caster(catalogue(1800), 400);
        if level == 8 {
            // A stronger one than any the character knows: an item's own.
            let mut book = (*c.book).clone();
            let mut cat = (*book.catalogue).clone();
            let mut sp = cat.spells[&7].clone();
            sp.id = 8;
            sp.name = "Might of the Lugians".into();
            sp.difficulty = 350;
            cat.spells.insert(8, sp);
            book.catalogue = Arc::new(cat);
            c.book = Arc::new(book);
        }
        from_sword(&mut c, level);
        let mut r = rig(&c, settings(&["Strength Self", "Focus Self"]));
        r.run(3.0, 0.5);
        let sent = commands(&r);
        assert!(!sent.contains(&cast(7, None)), "level {level}: {sent:?}");
        assert!(
            sent.contains(&cast(17, None)),
            "the rest of the profile goes on"
        );
        assert!(
            notes(&r).contains(&"Your Iron Sword covers Strength.".to_owned()),
            "{:?}",
            notes(&r)
        );
        let logged = r
            .auto
            .log()
            .lines()
            .any(|l| l.text.contains("is covered by"));
        assert!(!logged, "the row says it, the log does not");
    }
}

#[test]
fn a_worn_items_weaker_spell_is_cast_over_at_the_characters_own_level() {
    let mut c = caster(catalogue(1800), 400);
    from_sword(&mut c, 6);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None)]);
    assert!(!notes(&r).iter().any(|n| n.contains("covered")));
}

#[test]
fn a_cantrip_from_an_item_stacks_and_covers_nothing() {
    let mut c = caster(catalogue(1800), 400);
    // Major Strength: its own stacking category.
    c.effects.push(Effect {
        spell: 3000,
        category: 0x105,
        difficulty: 999,
        left: None,
        source: Some(SWORD),
    });
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None)]);
}

#[test]
fn an_item_spell_of_an_item_not_worn_names_no_item() {
    let mut c = caster(catalogue(1800), 400);
    c.effects.push(Effect {
        spell: 7,
        category: 1,
        difficulty: 300,
        left: None,
        source: Some(0x5000_0999),
    });
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(1.0, 0.5);
    assert!(commands(&r).is_empty());
    assert!(notes(&r).contains(&"Strength is covered by an item you wear.".to_owned()));
}

#[test]
fn cast_over_item_buffs_casts_its_own_over_an_items_permanent_spell_once() {
    let mut c = caster(catalogue(1800), 400);
    from_sword(&mut c, 7);
    let s = BuffSettings {
        cast_over_item_buffs: true,
        ..settings(&["Strength Self"])
    };
    let mut r = rig(&c, s);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None)]);
    // The item's spell is still on and says nothing of whether the cast landed.
    r.world.answer_last(Ok(()));
    r.run(1.0, 0.5);
    let own = Effect {
        spell: 7,
        category: 1,
        difficulty: c.book.catalogue.spells[&7].difficulty,
        left: Some(Duration::from_secs(1800)),
        source: None,
    };
    c.effects.push(own);
    set(&mut r, &c);
    r.run(30.0, 0.5);
    assert_eq!(commands(&r).len(), 1, "{:?}", commands(&r));
    assert!(!notes(&r).iter().any(|n| n.contains("did not show")));
}

#[test]
fn cast_over_item_buffs_leaves_another_players_timed_buff_standing() {
    let mut c = caster(catalogue(1800), 400);
    c.effects.push(Effect {
        spell: 7,
        category: 1,
        difficulty: c.book.catalogue.spells[&7].difficulty,
        left: Some(Duration::from_secs(1800)),
        source: Some(0x5000_0999),
    });
    let s = BuffSettings {
        cast_over_item_buffs: true,
        ..settings(&["Strength Self"])
    };
    let mut r = rig(&c, s);
    r.run(3.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
}

#[test]
fn bludgeoning_bane_names_the_bludgeon_bane() {
    let base = catalogue(1800);
    let mut spells: Vec<Spell> = base.spells.values().cloned().collect();
    family(
        &mut spells,
        81,
        "Bludgeon Bane",
        164,
        School::Item,
        Aim::Item,
        1800,
    );
    let c = caster(Catalogue::new(spells, base.components.clone()), 400);
    let bane = |s: &BuffSettings| {
        buff::wanted(&c, s)
            .0
            .iter()
            .any(|w| w.name == "Bludgeon Bane")
    };
    assert!(bane(&settings(&["Bludgeon Bane"])));
    // RynthAi's name for it, in a profile, unticked, or on an item's row.
    assert!(bane(&settings(&["Bludgeoning Bane"])));
    assert!(!bane(&BuffSettings {
        skip: vec!["Bludgeoning Bane".into()],
        ..settings(&["Bludgeon Bane"])
    }));
    assert!(bane(&BuffSettings {
        buffed: vec![crate::BuffedItem {
            name: Some("Chainmail Coat".into()),
            families: vec!["Bludgeoning Bane".into()],
            ..crate::BuffedItem::default()
        }],
        ..settings(&["Bludgeon Bane"])
    }));
}

/// The sword's appraisal `ago` seconds ago, with `spells` (id, difficulty) of Blood Drinker on it.
fn sword_read(c: &mut Character, spells: &[(u32, u32)], ago: u64) {
    let it = c
        .equipped
        .iter_mut()
        .find(|i| i.id == SWORD)
        .expect("the sword");
    it.appraised = Some(crate::Appraised {
        spells: spells
            .iter()
            .map(|(spell, difficulty)| crate::ItemSpell {
                spell: *spell,
                category: 154,
                difficulty: *difficulty,
            })
            .collect(),
        ago: Duration::from_secs(ago),
    });
}

#[test]
fn a_stronger_buff_already_on_an_item_is_never_cast_over_and_the_row_says_so() {
    let mut c = caster(catalogue(1800), 400);
    sword_read(&mut c, &[(59, 350)], 0);
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    r.run(5.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    assert!(notes(&r)
        .contains(&"Blood Drinker on Iron Sword is already on at a higher level.".to_owned()));
}

#[test]
fn a_weaker_buff_on_an_item_is_cast_over() {
    let mut c = caster(catalogue(1800), 400);
    sword_read(&mut c, &[(55, 200)], 0);
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(57, Some(SWORD))]);
}

#[test]
fn an_item_buff_of_unknown_time_is_read_again_and_cast_once_it_is_gone() {
    let mut c = caster(catalogue(1800), 400);
    // On at the level cast, put there by someone else: its time is not known.
    sword_read(&mut c, &[(57, 300)], 0);
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    r.run(5.0, 0.5);
    assert!(commands(&r).is_empty());
    // Ten minutes on, the appraisal is old: the sword is read again first, beside the turn.
    sword_read(&mut c, &[(57, 300)], 610);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(
        commands(&r),
        [String::from(crate::Command::Appraise(SWORD))]
    );
    r.world.answer_last(Ok(()));
    // The new appraisal says it still is on: nothing is cast.
    sword_read(&mut c, &[(57, 300)], 0);
    set(&mut r, &c);
    r.run(3.0, 0.5);
    assert_eq!(commands(&r).len(), 1);
    // Ten minutes later it has run out: the next read finds nothing, and Blood Drinker goes on.
    r.clock.advance(Duration::from_secs(600));
    sword_read(&mut c, &[(57, 300)], 610);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    r.world.answer_last(Ok(()));
    sword_read(&mut c, &[], 0);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(
        commands(&r),
        [
            String::from(crate::Command::Appraise(SWORD)),
            String::from(crate::Command::Appraise(SWORD)),
            cast(57, Some(SWORD))
        ]
    );
}

#[test]
fn an_item_never_appraised_is_read_before_its_buff_and_a_read_that_tells_nothing_lets_it_go() {
    let mut c = caster(catalogue(1800), 400);
    c.equipped
        .iter_mut()
        .find(|i| i.id == SWORD)
        .expect("the sword")
        .appraised = None;
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    r.tick();
    assert_eq!(
        commands(&r),
        [String::from(crate::Command::Appraise(SWORD))]
    );
    r.world.answer_last(Ok(()));
    // The server's answer brought nothing the client could read: the buff goes on all the same.
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1], cast(57, Some(SWORD)));
}

#[test]
fn an_item_buff_with_time_left_waits_and_near_its_end_is_cast_again() {
    let mut c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    let sent = serve(&mut r, &mut c, 1);
    assert_eq!(sent, [cast(57, Some(SWORD))]);
    // A fresh read shows it on: its time is this engine's own, 30 minutes.
    r.run(60.0, 1.0);
    assert_eq!(r.world.sent.len(), 1, "time left: nothing");
    // Into the last five minutes: cast again on the engine's own time, its read grown old.
    r.clock.advance(Duration::from_secs(1500));
    sword_read(&mut c, &[(57, 300)], 700);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1], cast(57, Some(SWORD)));
}

#[test]
fn an_item_buff_near_its_end_is_cast_again_in_a_fight_and_an_unread_item_is_read_in_one() {
    let mut c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    assert_eq!(serve(&mut r, &mut c, 1), [cast(57, Some(SWORD))]);
    monster_at(&mut r, Some(10.0));
    r.clock.advance(Duration::from_secs(1560));
    sword_read(&mut c, &[(57, 300)], 700);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1..], [cast(57, Some(SWORD))]);
    // With no cast of its own to go by, the item is read, the monster still there.
    sword_read(&mut c, &[(57, 300)], 700);
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    monster_at(&mut r, Some(10.0));
    r.run(1.0, 0.5);
    assert_eq!(
        commands(&r),
        [String::from(crate::Command::Appraise(SWORD))]
    );
}

#[test]
fn an_item_buff_keeps_its_time_over_a_login() {
    let mut c = caster(catalogue(1800), 400);
    c.played = Some(5000);
    let kept = crate::KeptCasts::default();
    let login = |c: &Character, kept: &crate::KeptCasts| {
        let mut r = Rig::new();
        r.auto.add(Box::new(
            AutoBuff::new(settings(&["Blood Drinker"])).with_kept(kept.clone()),
        ));
        set(&mut r, c);
        r.on(BotFeature::SelfBuff).expect("allowed");
        r
    };
    let mut r = login(&c, &kept);
    assert_eq!(serve(&mut r, &mut c, 1), [cast(57, Some(SWORD))]);
    let casts = kept.take_changed().expect("a cast to keep");
    assert_eq!(
        casts,
        [crate::KeptCast {
            item: SWORD,
            spell: 57,
            until: 6800
        }]
    );
    // 10 minutes of play later it logs in again: 20 minutes left, and no read of the sword yet.
    c.equipped
        .iter_mut()
        .chain(c.stowed.iter_mut())
        .for_each(|i| i.appraised = None);
    c.played = Some(5600);
    let mut r = login(&c, &crate::KeptCasts::new(casts));
    r.run(120.0, 1.0);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
    r.clock.advance(Duration::from_secs(800));
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(57, Some(SWORD))], "near its end");
}

#[test]
fn archmages_endurance_makes_an_item_buff_last_longer() {
    let mut c = caster(catalogue(1800), 400);
    c.endurance = 5;
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    let _ = serve(&mut r, &mut c, 1);
    // An hour with all five ranks, not half an hour.
    r.clock.advance(Duration::from_secs(1800));
    sword_read(&mut c, &[(57, 300)], 60);
    set(&mut r, &c);
    r.run(5.0, 0.5);
    assert_eq!(commands(&r).len(), 1);
    r.clock.advance(Duration::from_secs(1600));
    r.run(1.0, 0.5);
    assert_eq!(commands(&r).len(), 2);
}

#[test]
fn a_cast_the_game_says_landed_is_not_cast_again_when_a_heal_takes_the_turn() {
    for landed in [true, false] {
        let mut c = caster(catalogue(1800), 400);
        let mut r = Rig::new();
        r.auto
            .add(Box::new(AutoBuff::new(settings(&["Blood Drinker"]))));
        let heal = super::TestActivity::new("heal", crate::Priority::Vitals, None);
        let wants = Rc::clone(&heal.script);
        r.auto.add(Box::new(heal));
        set(&mut r, &c);
        r.on(BotFeature::SelfBuff).expect("allowed");
        r.after(0.5);
        assert_eq!(commands(&r), [cast(57, Some(SWORD))]);
        r.run(3.0, 0.5);
        if landed {
            r.world.obs.loot_lines =
                vec!["You cast Blood Drinker VII on your Sword, refreshing it".into()];
        }
        wants.borrow_mut().want = Some("health".into());
        wants.borrow_mut().urgent = true;
        r.after(0.5);
        r.world.obs.loot_lines.clear();
        wants.borrow_mut().want = None;
        sword_read(&mut c, &[], 60);
        set(&mut r, &c);
        r.world.outstanding.clear();
        r.run(10.0, 0.5);
        let casts = commands(&r)
            .iter()
            .filter(|s| **s == cast(57, Some(SWORD)))
            .count();
        assert_eq!(casts == 1, landed, "{casts} casts, landed {landed}");
    }
}

#[test]
fn a_cast_refused_for_mana_waits_longer_each_time_in_a_row() {
    let c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Strength Self"]));
    let mut at = Vec::new();
    for half in 0..300 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            at.push(half / 2);
            r.world.answer_last(Err("failed (0x0401)"));
        }
    }
    let waits: Vec<i32> = at.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(waits.len(), 4, "{at:?}");
    for (got, want) in waits.iter().zip([10, 20, 40, 60]) {
        assert!((want..want + 3).contains(got), "{at:?}");
    }
}

/// A fighter with two casters in the pack.
fn two_wands() -> (Character, u32) {
    let mut c = caster(catalogue(1800), 400);
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND, WAND + 1];
    c.stance = Stance::Peace;
    (c, WAND + 1)
}

#[test]
fn a_caster_that_will_not_be_held_twice_is_left_out_and_the_next_is_tried() {
    let (c, other) = two_wands();
    let wield = |id| String::from(crate::Command::Wield(id));
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(1.0, 0.5);
    r.world.answer_last(Err("failed (0x0036)"));
    r.run(7.0, 0.5);
    assert_eq!(commands(&r), [wield(WAND), wield(WAND)]);
    r.world.answer_last(Err("failed (0x0036)"));
    r.run(3.0, 0.5);
    assert_eq!(commands(&r)[2..], [wield(other)]);
    // The server says the skill is too low: once is enough.
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(1.0, 0.5);
    r.world.answer_last(Err("failed (0x0468)"));
    r.run(3.0, 0.5);
    assert_eq!(commands(&r), [wield(WAND), wield(other)]);
}

#[test]
fn a_level_the_server_refuses_for_its_components_rests_and_the_next_lower_goes() {
    let c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(1.0, 0.5);
    r.world.answer_last(Err("failed (0x0400)"));
    r.run(3.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None), cast(6, None)]);
}

#[test]
fn an_item_buff_this_engine_cast_that_a_read_no_longer_shows_is_cast_again() {
    let mut c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    let _ = serve(&mut r, &mut c, 1);
    r.run(10.0, 1.0);
    assert_eq!(r.world.sent.len(), 1);
    // Dispelled: a read after the cast finds nothing.
    sword_read(&mut c, &[], 0);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1], cast(57, Some(SWORD)));
}

#[test]
fn an_item_buff_keeps_its_time_where_appraisals_never_tell_what_is_cast_on_an_item() {
    let mut c = caster(catalogue(1800), 400);
    c.reads_tell_casts = false;
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    assert_eq!(serve(&mut r, &mut c, 1), [cast(57, Some(SWORD))]);
    // Read again and again, the sword never says it is on: its 30 minutes run all the same.
    sword_read(&mut c, &[], 0);
    set(&mut r, &c);
    r.run(60.0, 1.0);
    assert_eq!(commands(&r).len(), 1, "{:?}", commands(&r));
    // Into the last five minutes it is cast again.
    r.clock.advance(Duration::from_secs(1500));
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1..], [cast(57, Some(SWORD))]);
}

/// The character dies after its bane on the sword was read: that read, from before the death,
/// still shows the bane. The clock runs on until something is sent after the hold.
fn died(r: &mut Rig, c: &mut Character) {
    let before = r.world.sent.len();
    r.world.obs.deaths += 1;
    sword_read(c, &[(57, 300)], 70);
    set(r, c);
    for _ in 0..40 {
        r.after(0.5);
        if r.world.sent.len() > before {
            break;
        }
    }
}

#[test]
fn after_a_death_each_item_is_read_again_and_a_buff_the_death_took_is_cast_again() {
    let mut c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    assert_eq!(serve(&mut r, &mut c, 1), [cast(57, Some(SWORD))]);
    r.run(60.0, 1.0);
    assert_eq!(r.world.sent.len(), 1, "its 30 minutes are still to run");
    // The character dies. Its last read of the sword, from before, still shows the bane, and
    // the engine's own record of the cast has most of its time to run.
    died(&mut r, &mut c);
    assert_eq!(
        commands(&r)[1..],
        [String::from(crate::Command::Appraise(SWORD))],
        "read again before anything is cast on it"
    );
    // The read since the death finds it gone: cast again.
    r.world.answer_last(Ok(()));
    sword_read(&mut c, &[], 0);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[2], cast(57, Some(SWORD)));
}

#[test]
fn after_a_death_a_buff_a_fresh_read_still_shows_is_not_cast_again() {
    let mut c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Blood Drinker"]));
    let _ = serve(&mut r, &mut c, 1);
    r.run(60.0, 1.0);
    died(&mut r, &mut c);
    r.world.answer_last(Ok(()));
    // This server left it on: the read since says so, and nothing is cast.
    sword_read(&mut c, &[(57, 300)], 0);
    set(&mut r, &c);
    r.run(30.0, 0.5);
    assert_eq!(
        commands(&r),
        [
            cast(57, Some(SWORD)),
            String::from(crate::Command::Appraise(SWORD))
        ]
    );
}

/// A monster `metres` off, in the field the controller reads the fight from.
fn monster_at(r: &mut Rig, metres: Option<f32>) {
    r.world.obs.field = metres.map(|m| {
        Arc::new(crate::Field {
            monsters: vec![crate::sample_combat::monster(
                0x8000_0001,
                "Drudge Skulker",
                m,
            )],
            ..crate::Field::default()
        })
    });
}

/// The routine lines of the log.
fn details(r: &Rig) -> Vec<String> {
    r.auto
        .log()
        .lines()
        .filter(|l| l.routine)
        .map(|l| l.text.clone())
        .collect()
}

// BuffManager.BuffsWaitForFight: buffs go in a fight, and only health under Heal At holds a new
// cast, until the heals bring it back over the line or the fight ends.
#[test]
fn buffs_go_in_a_fight_and_wait_only_while_health_is_under_heal_at() {
    let mut c = caster(catalogue(1800), 400);
    c.health = (300, 300);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.world.obs.heal_at = Some(60);
    monster_at(&mut r, Some(10.0));
    r.tick();
    assert_eq!(
        commands(&r),
        [cast(7, None)],
        "full health casts in the fight"
    );
    c.health = (150, 300);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.world.obs.heal_at = Some(60);
    monster_at(&mut r, Some(10.0));
    r.run(20.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
    assert!(
        details(&r).contains(
            &"Auto-Buff: Buffs wait for the fight because a monster is within 20 meters and health is 50%, under Heal At 60%. The heals go first."
                .to_owned()
        ),
        "{:?}",
        details(&r)
    );
    c.health = (200, 300);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None)]);
    assert!(details(&r)
        .iter()
        .any(|l| l.starts_with("Auto-Buff: Buffs go on because health is back over Heal At.")));
    // No Heal At known (nothing heals): nothing counts as under it.
    let mut r = rig(&c, settings(&["Strength Self"]));
    c.health = (60, 300);
    set(&mut r, &c);
    monster_at(&mut r, Some(10.0));
    r.tick();
    assert_eq!(commands(&r), [cast(7, None)]);
}

// With Recast dispelled buffs in a fight off, a fight with only gone buffs due waits for its end
// (BuffsWaitForFight's dispel wait).
#[test]
fn with_recast_dispelled_off_a_fight_holds_buffs_that_are_gone() {
    let mut c = caster(catalogue(1800), 400);
    c.health = (300, 300);
    let mut s = settings(&["Strength Self"]);
    s.recast_dispelled = false;
    let mut r = rig(&c, s);
    monster_at(&mut r, Some(10.0));
    r.run(5.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
    assert!(
        details(&r)
            .iter()
            .any(|l| l.contains("Only gone buffs are due")),
        "{:?}",
        details(&r)
    );
    monster_at(&mut r, None);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None)]);
}

#[test]
fn falling_health_counts_as_a_fight_for_5_seconds() {
    let mut c = caster(catalogue(1800), 400);
    c.health = (300, 300);
    let mut r = Rig::new();
    r.auto
        .add(Box::new(AutoBuff::new(settings(&["Strength Self"]))));
    r.world.obs.heal_at = Some(60);
    set(&mut r, &c);
    r.tick();
    c.health = (150, 300);
    set(&mut r, &c);
    r.on(BotFeature::SelfBuff).expect("allowed");
    r.run(4.5, 0.5);
    assert!(r.world.sent.is_empty(), "health fell 4.5 seconds ago");
    assert!(
        details(&r).contains(
            &"Auto-Buff: Buffs wait for the fight because something is hurting the character and health is 50%, under Heal At 60%. The heals go first."
                .to_owned()
        ),
        "{:?}",
        details(&r)
    );
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None)], "the fight is over");
}

#[test]
fn a_round_under_way_goes_on_in_a_fight_and_pauses_under_heal_at() {
    let mut c = caster(catalogue(1800), 400);
    c.health = (300, 300);
    let mut r = rig(&c, settings(&["Strength Self", "Focus Self"]));
    r.world.obs.heal_at = Some(60);
    r.tick();
    assert_eq!(commands(&r), [cast(17, None)]);
    lands(&mut c, 17);
    set(&mut r, &c);
    monster_at(&mut r, Some(8.0));
    r.world.answer_last(Ok(()));
    r.run(1.5, 0.5);
    assert_eq!(
        commands(&r),
        [cast(17, None), cast(7, None)],
        "the round goes on in the fight"
    );
    // Hurt in the fight: the round waits for the heals.
    let mut c = caster(catalogue(1800), 400);
    c.health = (150, 300);
    let mut r = rig(&c, settings(&["Strength Self", "Focus Self"]));
    r.tick();
    assert_eq!(commands(&r), [cast(17, None)]);
    lands(&mut c, 17);
    set(&mut r, &c);
    r.world.obs.heal_at = Some(60);
    monster_at(&mut r, Some(8.0));
    r.world.answer_last(Ok(()));
    r.run(30.0, 0.5);
    assert_eq!(commands(&r), [cast(17, None)], "the round waits");
    monster_at(&mut r, None);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [cast(17, None), cast(7, None)]);
}

#[test]
fn the_weapon_goes_back_in_hand_when_a_fight_pauses_a_round() {
    let mut c = caster(catalogue(1800), 400);
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Peace;
    c.health = (150, 300);
    let mut r = rig(&c, settings(&["Strength Self", "Focus Self"]));
    r.tick();
    assert_eq!(commands(&r), [String::from(crate::Command::Wield(WAND))]);
    c.caster = Some(WAND);
    c.weapon = None;
    c.stance = Stance::Magic;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    // A fight with health under Heal At pauses the round.
    r.world.obs.heal_at = Some(60);
    monster_at(&mut r, Some(8.0));
    r.run(1.0, 0.5);
    assert_eq!(
        commands(&r),
        [
            String::from(crate::Command::Wield(WAND)),
            String::from(crate::Command::Wield(SWORD))
        ],
        "the sword back for the fight"
    );
    c.caster = None;
    c.weapon = Some(SWORD);
    c.stance = Stance::Melee;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(10.0, 0.5);
    assert_eq!(r.world.sent.len(), 2, "nothing more in the fight");
    // After the fight the round takes the wand again, casts, and puts the sword back.
    monster_at(&mut r, None);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[2], String::from(crate::Command::Wield(WAND)));
}

#[test]
fn the_mana_reserve_is_one_and_a_half_times_the_best_stamina_to_mana_at_most_halfway_to_the_most() {
    // Stamina to Mana VI (difficulty 250) costs 60.
    let mut c = crate::sample::healer(400, 0);
    assert_eq!(c.stamina_to_mana().map(|s| s.level), Some(6));
    assert_eq!(c.mana_reserve(), 90);
    c.mana = (100, 150);
    assert_eq!(c.mana_reserve(), 90, "60 and half of the 90 over it is 105");
    c.mana = (100, 100);
    assert_eq!(c.mana_reserve(), 80, "halfway from 60 to 100");
    c.mana = (50, 60);
    assert_eq!(c.mana_reserve(), 0, "it costs all the mana there is");
    c.mana = (400, 400);
    // Life Magic 120 casts III (difficulty 100) at best: 30 mana.
    let mut c = crate::sample::healer(120, 0);
    assert_eq!(c.mana_reserve(), 45);
    assert!(c.spends_reserve(360), "400 less 360 is under 45");
    assert!(!c.spends_reserve(355));
    assert!(c.spends_reserve(401), "more than there is");
    let unknown = crate::Character::default();
    assert!(!unknown.spends_reserve(70), "mana not known yet");
    // No scarab for III: II at 20.
    c.components.remove(&3);
    assert_eq!(c.mana_reserve(), 30);
    // None known: no reserve.
    let mut book = (*c.book).clone();
    book.known.retain(|id| !(131..=136).contains(id));
    c.book = Arc::new(book);
    assert_eq!(c.stamina_to_mana(), None);
    assert_eq!(c.mana_reserve(), 0);
}

#[test]
fn a_buff_that_would_break_the_mana_reserve_waits_up_to_a_minute_for_a_refill() {
    // Strength Self VII costs 70; the reserve is 90.
    let mut c = crate::sample::healer(400, 0);
    c.mana = (150, 400);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(30.0, 0.5);
    assert!(r.world.sent.is_empty());
    assert!(details(&r).contains(
        &"Auto-Buff: Waiting for mana to cast Strength Self VII. Cost: 70. Current: 150. Reserved for Stamina to Mana: 90."
            .to_owned()
    ));
    let row = r.auto.status();
    assert!(row
        .activity("auto-buff")
        .and_then(|a| a.report.doing.clone())
        .is_some_and(|d| d.contains("Waiting for mana")));
    c.mana = (160, 400);
    set(&mut r, &c);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [cast(7, None)], "refilled");
    // No refill: it goes after a minute.
    c.mana = (150, 400);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(59.0, 0.5);
    assert!(r.world.sent.is_empty());
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [cast(7, None)]);
    // Too little to pay for it: it is never sent, and after the minute the others go on.
    c.mana = (50, 400);
    let mut r = rig(&c, settings(&["Strength Self"]));
    fighter(&mut r);
    r.run(5.0, 0.5);
    assert!(details(&r).contains(
        &"Auto-Buff: Strength Self VII waits for mana: it costs 70 and you have 50.".to_owned()
    ));
    assert!(attacks(&r) <= 1, "Auto-Buff keeps the turn at first");
    r.run(120.0, 0.5);
    assert!(!commands(&r).contains(&cast(7, None)), "never sent");
    assert!(attacks(&r) > 4, "{}", attacks(&r));
    c.mana = (75, 400);
    set(&mut r, &c);
    r.run(30.0, 0.5);
    assert!(commands(&r).contains(&cast(7, None)));
}

/// Its full mana is under the spell's cost: only Mana Conversion can bring the cost down to it, and
/// no wait helps.
#[test]
fn a_buff_over_the_most_mana_is_still_tried_with_mana_conversion() {
    for trained in [false, true] {
        let mut c = crate::sample::healer(400, 0);
        c.mana = (60, 60);
        let skill = crate::character::Skill {
            trained,
            ..c.skill(School::Creature.skill())
        };
        c.skills.insert(crate::heal::MANA_CONVERSION, skill);
        let mut r = rig(&c, settings(&["Strength Self"]));
        r.run(59.0, 0.5);
        assert!(r.world.sent.is_empty());
        r.run(3.0, 0.5);
        assert_eq!(commands(&r).contains(&cast(7, None)), trained);
    }
}

/// A lower activity that attacks whenever it has the turn.
fn fighter(r: &mut Rig) -> super::Shared {
    let s = r.add(
        super::TestActivity::new("fight", crate::Priority::Combat, Some(BotFeature::Combat)),
        Some("a monster"),
        Some(super::action(crate::ActionKind::Attack, "attacking")),
    );
    r.on(BotFeature::Combat).expect("allowed");
    s
}

fn attacks(r: &Rig) -> usize {
    r.world.whats().iter().filter(|w| *w == "attacking").count()
}

#[test]
fn a_client_busy_for_10_seconds_makes_auto_buff_step_aside_for_30() {
    let mut c = caster(catalogue(1800), 400);
    c.busy = true;
    let mut r = rig(&c, settings(&["Strength Self"]));
    fighter(&mut r);
    r.run(9.5, 0.5);
    assert_eq!(attacks(&r), 0, "Auto-Buff keeps the turn a while");
    r.run(1.5, 0.5);
    assert_eq!(attacks(&r), 1, "then steps aside");
    assert!(r.lines(LineKind::Note).contains(
        &"Auto-Buff: The client has been busy for 10 seconds, so Auto-Buff steps aside for 30 seconds."
            .to_owned()
    ));
    c.busy = false;
    set(&mut r, &c);
    for _ in 0..60 {
        if let Some(id) = r.world.outstanding.iter().next().copied() {
            r.world.answer(id, Ok(()));
        }
        r.after(0.5);
    }
    assert!(
        commands(&r).contains(&cast(7, None)),
        "back after 30 seconds"
    );
}

#[test]
fn auto_buff_steps_aside_after_three_stance_changes_that_do_not_take() {
    let mut c = caster(catalogue(1800), 400);
    c.stance = Stance::Peace;
    let mut r = rig(&c, settings(&["Strength Self"]));
    fighter(&mut r);
    // Each answered within RynthAi's 2 s for a stance change.
    for _ in 0..3 {
        r.run(1.5, 0.5);
        r.world.answer_last(Ok(()));
    }
    let stances = commands(&r)
        .iter()
        .filter(|c| **c == String::from(crate::Command::Fight(true)))
        .count();
    assert_eq!(stances, 3);
    r.run(2.0, 0.5);
    assert!(attacks(&r) > 0, "{:?}", r.world.whats());
    assert!(r.lines(LineKind::Note).contains(
        &"Auto-Buff: Auto-Buff could not switch to magic mode after 3 attempts. Paused for 30 seconds."
            .to_owned()
    ));
}

// RynthAiPlugin.cs, the buffing coma: buffs wanting the turn for 5 minutes with nothing cast for
// 90 seconds give the others one tick every 10 seconds, said once.
#[test]
fn auto_buff_gives_the_others_a_turn_after_wanting_one_for_5_minutes_with_nothing_cast() {
    // The wand can't be taken: the client never has its hands free.
    let mut c = caster(catalogue(1800), 400);
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Peace;
    c.items_ready = false;
    let mut r = rig(&c, settings(&["Strength Self"]));
    fighter(&mut r);
    r.run(299.0, 0.5);
    assert_eq!(attacks(&r), 0);
    r.run(2.0, 0.5);
    assert_eq!(attacks(&r), 1);
    let said = "Auto-Buff: Auto-Buff has wanted a turn for 5 minutes with buffs still due and cast nothing for 90 seconds, so it gives the others a turn every 10 seconds. The stance may be stuck.";
    let notes = r.lines(LineKind::Note);
    assert!(notes.contains(&said.to_owned()), "{notes:?}");
    r.world.answer_last(Ok(()));
    r.run(11.0, 0.5);
    assert_eq!(attacks(&r), 2, "one turn every 10 seconds");
    assert_eq!(
        r.lines(LineKind::Note)
            .iter()
            .filter(|l| *l == said)
            .count(),
        1,
        "said once"
    );
}

#[test]
fn a_buff_that_never_shows_is_left_after_two_casts() {
    // The server answers each cast, and the buff never shows, or shows with less time than the
    // rebuff margin: that one goes again once it has run out.
    for (shows, wait) in [(false, "30 minutes"), (true, "a minute")] {
        let mut c = caster(catalogue(1800), 400);
        let mut r = rig(&c, settings(&["Strength Self"]));
        for _ in 0..80 {
            r.after(0.5);
            if let Some(id) = r.world.outstanding.iter().next().copied() {
                if shows {
                    lands(&mut c, 7);
                    age(&mut c, Duration::from_secs(1710));
                    set(&mut r, &c);
                }
                r.world.answer(id, Ok(()));
            }
        }
        assert_eq!(commands(&r), vec![cast(7, None); 2], "two casts, then left");
        let said = format!(
            "Auto-Buff: Strength Self VII did not stay active after 2 casts. Retrying in {wait}."
        );
        let notes = r.lines(LineKind::Note);
        assert!(notes.contains(&said), "{notes:?}");
        c.effects.clear();
        set(&mut r, &c);
        for _ in 0..400 {
            if r.world.outstanding.is_empty() {
                r.after(0.5);
            }
        }
        assert_eq!(r.world.sent.len(), if shows { 3 } else { 2 });
    }
}

#[test]
fn auto_buff_says_once_when_a_component_the_profile_needs_runs_out() {
    let mut c = caster(catalogue(1800), 400);
    lands(&mut c, 7);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(3.0, 0.5);
    assert!(r.world.sent.is_empty(), "nothing is due");
    let said = |r: &Rig| {
        r.lines(LineKind::Note)
            .iter()
            .filter(|l| l.contains("You have run out of"))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(said(&r).is_empty());
    // The last Red Taper goes, while the buff is still on.
    c.components.remove(&63);
    set(&mut r, &c);
    r.run(10.0, 0.5);
    let name = c.book.catalogue.component_name(63);
    assert_eq!(
        said(&r),
        [format!(
            "Auto-Buff: You have run out of {}. Buffs that need this component wait until you carry more.",
            buff::plural(&name)
        )]
    );
    // More, then out again: said again.
    c.components.insert(63, 5);
    set(&mut r, &c);
    r.run(2.0, 0.5);
    c.components.remove(&63);
    set(&mut r, &c);
    r.run(2.0, 0.5);
    assert_eq!(said(&r).len(), 2);
}

const BREASTPLATE: u32 = 0x5000_0050;
const COVENANT: u32 = 0x5000_0051;

/// The sample caster in a coat, a breastplate and an Unenchantable Covenant helm, its id set.
fn armored(on_all_armor: bool) -> Character {
    let mut cat = catalogue(1800);
    for sp in cat.spells.values_mut() {
        if sp.name.starts_with("Impenetrability") {
            sp.on_all_armor = on_all_armor;
        }
    }
    let mut c = caster(cat, 400);
    c.id = crate::sample::ME;
    for (id, name, unenchantable) in [
        (BREASTPLATE, "Leather Breastplate", false),
        (COVENANT, "Covenant Helm", true),
    ] {
        c.equipped.push(Item {
            id,
            name: name.into(),
            item_type: crate::sample::ARMOR_TYPE,
            mana: None,
            appraised: Some(crate::sample::read_now()),
            unenchantable,
            worn: 0,
        });
    }
    c
}

#[test]
fn an_unenchantable_piece_is_never_targeted() {
    let mut c = armored(false);
    let mut r = rig(&c, settings(&["Impenetrability"]));
    let sent = serve(&mut r, &mut c, 4);
    assert_eq!(
        sent,
        [cast(67, Some(COAT)), cast(67, Some(BREASTPLATE))],
        "the coat and the breastplate, never the Covenant helm"
    );
}

#[test]
fn end_of_retail_casts_an_armor_bane_on_oneself_once_for_all_the_armor() {
    let mut c = armored(true);
    let mut r = rig(&c, settings(&["Impenetrability"]));
    let sent = serve(&mut r, &mut c, 4);
    assert_eq!(
        sent,
        [cast(67, Some(crate::sample::ME))],
        "once, on oneself"
    );
    assert!(r
        .lines(LineKind::Decision)
        .iter()
        .any(|l| l.contains("casting Impenetrability VII on yourself for all your armor")));
    r.run(120.0, 1.0);
    assert_eq!(r.world.sent.len(), 1, "up on every piece it landed on");
    // All the armor Unenchantable: nothing to cast at all.
    let mut c = armored(true);
    for it in &mut c.equipped {
        it.unenchantable = true;
    }
    let mut r = rig(&c, settings(&["Impenetrability"]));
    r.run(30.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
}

#[test]
fn a_robe_worn_as_armor_is_judged_with_the_armor_for_a_spell_on_all_armor() {
    const GAUNTLETS: u32 = 0x5000_0052;
    const ROBE: u32 = 0x5000_0053;
    const CLOTHING: u32 = 0x0000_0004;
    let with = |spell: u32, difficulty: u32| crate::Appraised {
        spells: vec![crate::character::ItemSpell {
            spell,
            category: 160,
            difficulty,
        }],
        ago: Duration::ZERO,
    };
    // Gauntlets already at the top level, and a robe worn in the chest-to-legs armor slots (or a
    // shirt in the underwear slots) with its own lower one.
    let dressed = |worn: u32| {
        let mut c = armored(true);
        c.equipped
            .retain(|it| it.item_type != crate::sample::ARMOR_TYPE);
        c.equipped.push(Item {
            id: GAUNTLETS,
            name: "Studded Leather Gauntlets".into(),
            item_type: crate::sample::ARMOR_TYPE,
            mana: None,
            appraised: Some(with(67, 300)),
            unenchantable: false,
            worn: 0x20,
        });
        c.equipped.push(Item {
            id: ROBE,
            name: "Robe of the Tundra".into(),
            item_type: CLOTHING,
            mana: None,
            appraised: Some(with(65, 200)),
            unenchantable: false,
            worn,
        });
        c
    };
    let mut c = dressed(0x7F01);
    let mut r = rig(&c, settings(&["Impenetrability"]));
    let sent = serve(&mut r, &mut c, 4);
    assert_eq!(sent, [cast(67, Some(crate::sample::ME))], "for the robe");
    // A shirt is no armor: the gauntlets alone are judged, and they have it.
    let c = dressed(0x1E);
    let mut r = rig(&c, settings(&["Impenetrability"]));
    r.run(30.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
}

#[test]
fn a_cannot_be_cast_on_refusal_is_never_retried() {
    let mut c = armored(false);
    c.equipped.retain(|it| it.id != BREASTPLATE);
    let mut r = rig(&c, settings(&["Impenetrability"]));
    r.tick();
    assert_eq!(commands(&r), [cast(67, Some(COAT))]);
    r.world.answer_last(Err(
        "refused by the client: This spell cannot be cast on Chainmail Coat",
    ));
    r.run(1800.0, 5.0);
    assert_eq!(r.world.sent.len(), 1, "{:?}", commands(&r));
    let notes = r.lines(LineKind::Note);
    assert_eq!(
        notes
            .iter()
            .filter(|l| l.contains("can't be cast on your Chainmail Coat"))
            .count(),
        1,
        "{notes:?}"
    );
    // A plain client refusal twice on one item: given up on as well.
    let mut c = armored(false);
    c.equipped.retain(|it| it.id != BREASTPLATE);
    let mut r = rig(&c, settings(&["Impenetrability"]));
    r.tick();
    r.world.answer_last(Err("refused by the client"));
    r.run(125.0, 1.0);
    assert_eq!(r.world.sent.len(), 2, "tried again once, two minutes on");
    r.world.answer_last(Err("refused by the client"));
    r.run(1800.0, 5.0);
    assert_eq!(r.world.sent.len(), 2);
}

#[test]
fn an_era_whose_armor_spells_land_only_where_aimed_casts_on_each_piece() {
    let mut c = armored(false);
    let mut r = rig(&c, settings(&["Impenetrability"]));
    let sent = serve(&mut r, &mut c, 4);
    assert_eq!(
        sent.len(),
        2,
        "one cast for each enchantable piece: {sent:?}"
    );
    assert!(sent
        .iter()
        .all(|s| !s.contains(&format!("{}", crate::sample::ME))));
}

const SHIELD: u32 = 0x5000_0060;
const DAGGER: u32 = 0x5000_0061;

/// The sample caster with the sword and `off` (a shield or a second weapon) in hand and the wand
/// in the pack.
fn two_handed_up(off: u32) -> Character {
    let mut c = caster(catalogue(1800), 400);
    let (name, item_type) = if off == SHIELD {
        ("Round Shield", crate::sample::ARMOR_TYPE)
    } else {
        ("Iron Dagger", crate::sample::WEAPON_TYPE)
    };
    c.equipped.push(Item {
        id: off,
        name: name.into(),
        item_type,
        mana: None,
        appraised: Some(crate::sample::read_now()),
        unenchantable: false,
        worn: 0,
    });
    c.caster = None;
    c.weapon = Some(SWORD);
    c.off_hand = Some(off);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Melee;
    c
}

/// The wand taken up: what was in both hands goes to the pack.
fn takes_wand(c: &mut Character) {
    for id in [c.weapon.take(), c.off_hand.take()].into_iter().flatten() {
        let at = c.equipped.iter().position(|it| it.id == id).expect("held");
        let it = c.equipped.remove(at);
        c.stowed.push(it);
    }
    c.caster = Some(WAND);
    c.stance = Stance::Magic;
}

/// `id` taken from the pack into a hand, the wand put away.
fn takes_up(c: &mut Character, id: u32) {
    let at = c.stowed.iter().position(|it| it.id == id).expect("stowed");
    let it = c.stowed.remove(at);
    c.equipped.push(it);
    if id == SWORD {
        c.weapon = Some(id);
    } else {
        c.off_hand = Some(id);
    }
    c.caster = None;
    c.stance = Stance::Melee;
}

/// Answers everything a round sends, as the world would, until nothing more goes: what was sent.
fn round_with_hands(r: &mut Rig, c: &mut Character) -> Vec<String> {
    let mut done = 0;
    for _ in 0..30 {
        r.run(1.5, 0.5);
        let sent = commands(r);
        if sent.len() == done {
            continue;
        }
        let last = sent[done].clone();
        done += 1;
        if last == String::from(crate::Command::Wield(WAND)) {
            takes_wand(c);
        } else if let Some(id) = [SWORD, SHIELD, DAGGER].into_iter().find(|&id| {
            last == String::from(crate::Command::Wield(id))
                || last == String::from(crate::Command::WieldOff(id))
        }) {
            takes_up(c, id);
        } else if let Some(spell) = spell_of(&last) {
            if last.contains("target: Some") {
                on_item(c, &last, spell);
            } else {
                lands(c, spell);
            }
        }
        set(r, c);
        r.world.answer_last(Ok(()));
    }
    commands(r)
}

#[test]
fn buffing_with_a_wand_puts_the_weapon_and_the_shield_back() {
    let mut c = two_handed_up(SHIELD);
    let mut r = rig(&c, settings(&["Strength Self"]));
    let sent = round_with_hands(&mut r, &mut c);
    assert_eq!(
        sent,
        [
            String::from(crate::Command::Wield(WAND)),
            cast(7, None),
            String::from(crate::Command::Wield(SWORD)),
            String::from(crate::Command::Wield(SHIELD)),
        ]
    );
}

#[test]
fn buffing_with_a_wand_puts_both_weapons_back_in_their_hands() {
    let mut c = two_handed_up(DAGGER);
    let mut r = rig(&c, settings(&["Strength Self"]));
    let sent = round_with_hands(&mut r, &mut c);
    assert_eq!(
        sent,
        [
            String::from(crate::Command::Wield(WAND)),
            cast(7, None),
            String::from(crate::Command::Wield(SWORD)),
            String::from(crate::Command::WieldOff(DAGGER)),
        ]
    );
}

#[test]
fn a_shield_put_away_for_the_wand_still_gets_its_armor_buffs() {
    // Item by item.
    let mut c = two_handed_up(SHIELD);
    let mut r = rig(&c, settings(&["Impenetrability"]));
    let sent = round_with_hands(&mut r, &mut c);
    assert_eq!(
        sent,
        [
            String::from(crate::Command::Wield(WAND)),
            cast(67, Some(COAT)),
            cast(67, Some(SHIELD)),
            String::from(crate::Command::Wield(SWORD)),
            String::from(crate::Command::Wield(SHIELD)),
        ]
    );
    // One cast on oneself reaches only what is worn: the shield in the pack takes its own.
    let mut c = two_handed_up(SHIELD);
    let mut cat = catalogue(1800);
    for sp in cat.spells.values_mut() {
        if sp.name.starts_with("Impenetrability") {
            sp.on_all_armor = true;
        }
    }
    c.book = caster(cat, 400).book;
    c.id = crate::sample::ME;
    let mut r = rig(&c, settings(&["Impenetrability"]));
    let sent = round_with_hands(&mut r, &mut c);
    assert_eq!(
        sent,
        [
            String::from(crate::Command::Wield(WAND)),
            cast(67, Some(crate::sample::ME)),
            cast(67, Some(SHIELD)),
            String::from(crate::Command::Wield(SWORD)),
            String::from(crate::Command::Wield(SHIELD)),
        ]
    );
}

#[test]
fn a_put_back_that_fails_is_tried_again_and_the_shield_still_follows() {
    let mut c = two_handed_up(SHIELD);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.tick();
    takes_wand(&mut c);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.0, 0.5);
    lands(&mut c, 7);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.5, 0.5);
    let sword = String::from(crate::Command::Wield(SWORD));
    assert_eq!(commands(&r)[2], sword);
    r.world.answer_last(Err("failed (0x001D)"));
    r.run(3.0, 0.5);
    assert_eq!(commands(&r)[3], sword, "tried again");
    takes_up(&mut c, SWORD);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.5, 0.5);
    let shield = String::from(crate::Command::Wield(SHIELD));
    assert_eq!(commands(&r)[4], shield);
    // It never goes on: three tries, then the round ends and says so.
    for _ in 0..3 {
        r.world.answer_last(Err("failed (0x001D)"));
        r.run(3.0, 0.5);
    }
    assert_eq!(commands(&r).len(), 7, "{:?}", commands(&r));
    assert!(commands(&r)[4..].iter().all(|c| *c == shield));
    let log = r.lines(LineKind::Note);
    assert!(
        log.iter()
            .any(|n| n.contains("Round Shield could not be put back in hand")),
        "{log:?}"
    );
}

#[test]
fn a_fight_gets_both_hands_back() {
    let mut c = two_handed_up(SHIELD);
    c.health = (150, 300);
    let mut r = rig(&c, settings(&["Strength Self", "Focus Self"]));
    r.tick();
    takes_wand(&mut c);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    // Health under Heal At in a fight pauses the round.
    r.world.obs.heal_at = Some(60);
    monster_at(&mut r, Some(8.0));
    r.run(1.0, 0.5);
    takes_up(&mut c, SWORD);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.0, 0.5);
    takes_up(&mut c, SHIELD);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(10.0, 0.5);
    assert_eq!(
        commands(&r),
        [
            String::from(crate::Command::Wield(WAND)),
            String::from(crate::Command::Wield(SWORD)),
            String::from(crate::Command::Wield(SHIELD)),
        ]
    );
}

/// Gives `c` the buff of `spell` with `left` seconds of it to run.
fn up_for(c: &mut Character, spell: u32, left: u64) {
    lands(c, spell);
    let category = c.book.catalogue.spells[&spell].family.category;
    let e = c
        .effects
        .iter_mut()
        .rev()
        .find(|e| e.category == category)
        .expect("landed");
    e.left = Some(Duration::from_secs(left));
}

/// Focus Self with `focus` seconds left, Strength Self with 15 minutes, Willpower Self with 25.
fn nearly_due(focus: u64) -> Character {
    let mut c = caster(catalogue(1800), 400);
    up_for(&mut c, 17, focus);
    up_for(&mut c, 7, 900);
    up_for(&mut c, 27, 1500);
    c
}

const THREE: [&str; 3] = ["Strength Self", "Focus Self", "Willpower Self"];

#[test]
fn one_due_buff_brings_what_is_near_its_time_into_the_round() {
    let mut c = nearly_due(250);
    let mut r = rig(&c, settings(&THREE));
    assert_eq!(serve(&mut r, &mut c, 3), [cast(17, None), cast(7, None)]);
    // Nothing due: what is only near its time starts no round.
    let c = nearly_due(1700);
    let mut r = rig(&c, settings(&THREE));
    r.run(60.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
    // Set to nothing, only what is due is cast.
    let mut c = nearly_due(250);
    let mut s = settings(&THREE);
    s.refresh_under = Duration::ZERO;
    let mut r = rig(&c, s);
    assert_eq!(serve(&mut r, &mut c, 3), [cast(17, None)]);
}

#[test]
fn a_buff_taken_into_a_round_is_cast_in_it_only_once() {
    // A server whose buffs run shorter than the catalogue says.
    let mut c = nearly_due(250);
    let mut r = rig(&c, settings(&["Strength Self", "Focus Self"]));
    for _ in 0..80 {
        r.after(0.5);
        let outstanding: Vec<_> = r.world.outstanding.iter().copied().collect();
        for id in outstanding {
            let last = commands(&r).pop().expect("sent");
            if last == cast(17, None) {
                lands(&mut c, 17);
            } else if last == cast(7, None) {
                up_for(&mut c, 7, 900);
            }
            set(&mut r, &c);
            r.world.answer(id, Ok(()));
        }
    }
    assert_eq!(commands(&r), [cast(17, None), cast(7, None)]);
}

/// A round begins with Focus Self at `focus` seconds, and a fight starts as it is cast: what is
/// sent in the two minutes and more of the fight.
fn sent_when_a_fight_starts(focus: u64) -> Vec<String> {
    let mut c = nearly_due(focus);
    let mut r = rig(&c, settings(&["Strength Self", "Focus Self"]));
    r.tick();
    assert_eq!(commands(&r), [cast(17, None)]);
    lands(&mut c, 17);
    c.fighting = true;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(140.0, 0.5);
    commands(&r)
}

#[test]
fn a_round_begun_early_while_idle_takes_nothing_more_in_a_fight() {
    // Nothing at the regular line: the idle lead began it.
    assert_eq!(sent_when_a_fight_starts(500), [cast(17, None)]);
    // A buff at the regular line began it: it carries on with what it takes along.
    let sent = sent_when_a_fight_starts(250);
    assert_eq!(sent[..2], [cast(17, None), cast(7, None)], "{sent:?}");
}

fn ask_rebuff(r: &mut Rig, what: &str) {
    r.auto
        .set_option(BotFeature::SelfBuff, "rebuff", what)
        .expect("taken");
}

#[test]
fn a_force_rebuff_casts_every_buff_again_once() {
    let mut c = caster(catalogue(1800), 400);
    let mut r = rig(
        &c,
        settings(&["Strength Self", "Focus Self", "Blood Drinker"]),
    );
    let first = serve(&mut r, &mut c, 6);
    assert_eq!(first.len(), 3, "{first:?}");
    r.run(30.0, 0.5);
    assert_eq!(r.world.sent.len(), 3, "everything is on");
    ask_rebuff(&mut r, "force");
    let again = serve(&mut r, &mut c, 8);
    assert_eq!(again, first, "each once more, the item's too");
    r.run(30.0, 0.5);
    assert_eq!(r.world.sent.len(), 6);
    let log = r.lines(LineKind::Note);
    assert!(
        log.iter()
            .any(|l| l.contains("The force rebuff is finished.")),
        "{log:?}"
    );
    assert!(r
        .auto
        .set_option(BotFeature::SelfBuff, "rebuff", "sideways")
        .is_err());
}

#[test]
fn the_need_to_buff_holds_while_a_buff_is_due_and_not_once_every_buff_is_on() {
    let need = crate::BuffNeed::default();
    let mut c = caster(catalogue(1800), 400);
    let mut r = Rig::new();
    r.auto.add(Box::new(
        AutoBuff::new(settings(&THREE)).with_need(need.clone()),
    ));
    set(&mut r, &c);
    assert!(!need.due(), "nothing looked at yet");
    r.on(BotFeature::SelfBuff).expect("allowed");
    r.run(1.0, 0.5);
    assert!(need.due(), "three buffs are due");
    for spell in [7, 17, 27] {
        lands(&mut c, spell);
    }
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(5.0, 0.5);
    assert!(!need.due(), "every buff is on: {:?}", commands(&r));
    ask_rebuff(&mut r, "force");
    r.run(1.0, 0.5);
    assert!(need.due(), "a force rebuff wants every buff again");
}

#[test]
fn the_need_to_buff_is_read_without_auto_buff_for_the_characters_own_buffs() {
    let mut c = caster(catalogue(1800), 400);
    let s = settings(&THREE);
    let now = Duration::from_secs(1);
    assert!(crate::buff::needs_buffing(&c, &s, now), "nothing is on");
    lands(&mut c, 7);
    assert!(crate::buff::needs_buffing(&c, &s, now), "two are still off");
    for spell in [17, 27] {
        lands(&mut c, spell);
    }
    assert!(!crate::buff::needs_buffing(&c, &s, now), "every buff is on");
}

#[test]
fn a_metas_rebuff_and_idle_minutes_set_auto_buffs_lines() {
    let c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Strength Self"]));
    for (key, value) in [("rebuff_minutes", "2"), ("idle_minutes", "0")] {
        r.auto
            .set_option(BotFeature::SelfBuff, key, value)
            .expect("taken");
    }
    assert!(r
        .auto
        .set_option(BotFeature::SelfBuff, "rebuff_minutes", "soon")
        .is_err());
    r.run(1.0, 0.5);
    let said = r
        .auto
        .status()
        .feature(BotFeature::SelfBuff)
        .and_then(|f| f.report.settings.clone())
        .unwrap_or_default();
    assert!(
        said.contains(&format!(
            "Rebuff {} before",
            crate::buff::about(Duration::from_secs(120))
        )),
        "{said}"
    );
}

/// The lines shown in the chat whatever its switches say, since the last look.
fn shown(r: &mut Rig) -> Vec<String> {
    r.auto
        .take_routine()
        .into_iter()
        .filter(|(kind, _)| *kind == crate::activity::Routine::Always)
        .map(|(_, line)| line)
        .collect()
}

#[test]
fn a_force_rebuff_that_can_cast_nothing_says_why_in_the_chat_each_time() {
    let mut c = caster(catalogue(1800), 400);
    c.components.clear();
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(3.0, 0.5);
    let ran_out = shown(&mut r);
    assert!(!ran_out.is_empty(), "said once when switched on");
    assert!(
        ran_out.iter().all(|l| l.starts_with("You have run out of")),
        "{ran_out:?}"
    );
    r.run(10.0, 0.5);
    assert!(shown(&mut r).is_empty(), "and not again by itself");
    for _ in 0..2 {
        ask_rebuff(&mut r, "force");
        r.run(3.0, 0.5);
        let mut want = vec!["Starting a force rebuff.".to_owned()];
        want.extend(ran_out.clone());
        want.push("The force rebuff is finished.".to_owned());
        assert_eq!(shown(&mut r), want);
    }
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
}

/// The spells passed over for a component since the last look, by name, and what is done instead.
fn passed(r: &mut Rig) -> Vec<(String, &'static str)> {
    let all = r.auto.take_passed().into_iter();
    all.map(|p| (p.spell, p.instead)).collect()
}

#[test]
fn a_buff_passed_over_for_its_components_is_told_once_until_more_are_carried() {
    let mut c = caster(catalogue(1800), 400);
    let best = c.book.catalogue.spells[&7].name.clone();
    c.components.clear();
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.run(60.0, 0.5);
    let skipped = [(best.clone(), "Auto-Buff skips it until you carry more.")];
    assert_eq!(passed(&mut r), skipped);
    // Some that make no spell castable, bought: it is worth telling again.
    c.components.insert(0xFFFF, 1);
    set(&mut r, &c);
    r.run(5.0, 0.5);
    assert_eq!(passed(&mut r), skipped);
    // Nothing is missing.
    let mut r = rig(&caster(catalogue(1800), 400), settings(&["Strength Self"]));
    r.run(3.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None)]);
    assert!(passed(&mut r).is_empty());
    // The server says one is.
    r.world.answer_last(Err("failed (0x0400)"));
    r.run(3.0, 0.5);
    assert_eq!(
        passed(&mut r),
        [(best, "Auto-Buff casts a lower level of it instead.")]
    );
}

#[test]
fn a_force_rebuff_can_be_cancelled() {
    let mut c = caster(catalogue(1800), 400);
    for spell in [7, 17, 27] {
        lands(&mut c, spell);
    }
    let mut r = rig(&c, settings(&THREE));
    r.run(5.0, 0.5);
    assert!(r.world.sent.is_empty());
    ask_rebuff(&mut r, "force");
    r.run(1.5, 0.5);
    assert_eq!(r.world.sent.len(), 1);
    ask_rebuff(&mut r, "cancel");
    r.world.answer_last(Ok(()));
    r.run(30.0, 0.5);
    assert_eq!(r.world.sent.len(), 1, "{:?}", commands(&r));
    assert_eq!(
        shown(&mut r),
        ["Starting a force rebuff.", "The force rebuff is canceled."]
    );
}

#[test]
fn another_buff_profile_chosen_from_the_window_is_cast() {
    let mut s = settings(&["Strength Self"]);
    s.profiles.push(Profile {
        name: "Other".into(),
        families: vec!["Focus Self".into()],
    });
    let mut c = caster(catalogue(1800), 400);
    lands(&mut c, 7);
    let mut r = rig(&c, s);
    r.run(3.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
    r.auto
        .set_option(BotFeature::SelfBuff, "profile", "Other")
        .expect("taken");
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [cast(17, None)]);
}

#[test]
fn the_items_windows_stones_and_no_buff_reach_auto_buff_while_it_runs() {
    let mut c = caster(catalogue(1800), 400);
    c.mana_sources = vec![
        ManaSource {
            id: STONE,
            name: "Mana Stone".into(),
            mana: Some(4000),
        },
        ManaSource {
            id: CHARGE,
            name: "Moderate Mana Charge".into(),
            mana: None,
        },
    ];
    let mut s = settings(&[]);
    s.profiles[0].families.push("Strength Self".into());
    lands(&mut c, 7);
    for it in &mut c.equipped {
        it.appraised = None;
    }
    let mut r = rig(&c, s);
    r.tick();
    // Recharge Items on from the window, refilling from the stones listed there only.
    for (key, value) in [
        ("recharge", "yes"),
        ("recharge_below", "30"),
        ("recharge_sources", "Mana Stone"),
    ] {
        r.auto
            .set_option(BotFeature::SelfBuff, key, value)
            .expect("taken");
    }
    r.run(5.0, 0.5);
    assert_eq!(
        commands(&r),
        [String::from(crate::Command::Appraise(SWORD))]
    );
    c.equipped[0].mana = Some((250, 1000));
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.after(1.0);
    assert!(
        commands(&r).contains(&on_me(&c, STONE)),
        "{:?}",
        commands(&r)
    );
    assert!(r
        .auto
        .set_option(BotFeature::SelfBuff, "recharge_below", "lots")
        .is_err());
    // No buff on an item and off again: a row naming its buffs keeps them.
    let mut rows = vec![buff::BuffedItem {
        name: Some("Iron Sword".into()),
        families: vec!["Blood Drinker".into()],
        ..buff::BuffedItem::default()
    }];
    buff::set_never(&mut rows, "Kite Shield", true);
    buff::set_never(&mut rows, "iron sword", true);
    assert!(rows.iter().all(|r| r.never && r.families.is_empty()));
    assert_eq!(rows.len(), 2);
    buff::set_never(&mut rows, "KITE SHIELD", false);
    assert_eq!(rows.len(), 1);
    r.auto
        .set_option(BotFeature::SelfBuff, "never", "Kite Shield")
        .expect("taken");
    assert!(r
        .auto
        .set_option(BotFeature::SelfBuff, "never", " ")
        .is_err());
}

#[test]
fn a_dispelled_buff_goes_back_on_in_a_fight_unless_set_to_wait() {
    for recast in [true, false] {
        let mut c = caster(catalogue(1800), 400);
        let mut r = rig(
            &c,
            BuffSettings {
                recast_dispelled: recast,
                ..settings(&["Strength Self"])
            },
        );
        assert_eq!(serve(&mut r, &mut c, 1), [cast(7, None)]);
        c.fighting = true;
        set(&mut r, &c);
        r.run(5.0, 0.5);
        c.effects.clear();
        set(&mut r, &c);
        r.run(5.0, 0.5);
        assert_eq!(commands(&r).len(), if recast { 2 } else { 1 }, "{recast}");
    }
}

#[test]
fn two_buff_casts_are_the_interval_apart() {
    let mut c = caster(catalogue(1800), 400);
    let mut r = rig(
        &c,
        BuffSettings {
            cast_interval: Duration::from_secs(5),
            ..settings(&["Strength Self", "Focus Self"])
        },
    );
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(17, None)]);
    lands(&mut c, 17);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(3.0, 0.5);
    assert_eq!(commands(&r).len(), 1);
    r.run(3.0, 0.5);
    assert_eq!(commands(&r), [cast(17, None), cast(7, None)]);
}

#[test]
fn weapon_buffs_with_nothing_to_go_on_are_left_out_and_said() {
    let mut c = caster(catalogue(1800), 400);
    c.arms = Some(crate::Arms {
        physical: false,
        caster: true,
    });
    let blood = |s: &BuffSettings| {
        buff::wanted(&c, s)
            .0
            .iter()
            .any(|w| w.name == "Blood Drinker")
    };
    let skip = BuffSettings::default();
    assert!(!blood(&skip));
    assert_eq!(
        buff::left_out(&c, &skip),
        ["Left out with no melee or missile weapon: Blood Drinker."]
    );
    let all = BuffSettings {
        skip_unusable: false,
        ..BuffSettings::default()
    };
    assert!(blood(&all));
    assert_eq!(buff::left_out(&c, &all), ["No buff is left out."]);
    // One the player added is cast all the same.
    assert!(blood(&BuffSettings {
        extra: vec!["Blood Drinker".into()],
        ..BuffSettings::default()
    }));
}

fn buff_item(id: u32, name: &str, casts: &[u32]) -> buff::BuffItem {
    buff::BuffItem {
        id,
        name: name.into(),
        casts: casts.to_vec(),
    }
}

#[test]
fn the_lesser_benedictions_servers_add_are_used_while_their_own_buff_is_off() {
    let uses = |name: &str, casts: &[u32], on: &[u32]| {
        let mut c = caster(catalogue(1800), 400);
        lands(&mut c, 7);
        c.buff_items = vec![buff_item(0x5000_0021, name, casts)];
        c.effects.extend(on.iter().map(|&spell| Effect {
            spell,
            category: 0x9000 + spell,
            difficulty: 1,
            left: Some(Duration::from_secs(9000)),
            source: None,
        }));
        let mut r = rig(&c, settings(&["Strength Self"]));
        r.run(5.0, 0.5);
        !r.world.sent.is_empty()
    };
    let (thorsten, nuhmudira) = (
        "Thorsten's Lesser Benediction",
        "Nuhmudira's Lesser Benediction",
    );
    assert!(uses(thorsten, &[], &[]));
    assert!(!uses(thorsten, &[], &[3208]), "Innervate is on");
    assert!(!uses(nuhmudira, &[], &[3206]), "Enliven is on");
    // What the item itself casts counts over the listed spell.
    assert!(uses(nuhmudira, &[3204], &[3206]));
    assert!(!uses(nuhmudira, &[3204], &[3204]));
    assert!(!uses("Blackmoor's Favor", &[3204], &[3811]));
}

#[test]
fn a_buff_item_is_used_by_default_and_rested_when_its_buff_never_shows() {
    let favor = 0x5000_0020;
    let mut c = caster(catalogue(1800), 400);
    c.buff_items = vec![buff_item(favor, "Blackmoor's Favor", &[])];
    lands(&mut c, 7);
    let used = String::from(crate::Command::Use(favor));
    let mut r = rig(
        &c,
        BuffSettings {
            use_items: false,
            ..settings(&["Strength Self"])
        },
    );
    r.run(10.0, 0.5);
    assert!(r.world.sent.is_empty(), "off");
    let mut r = rig(&c, settings(&["Strength Self"]));
    for _ in 0..200 {
        r.after(0.5);
        for id in r.world.outstanding.iter().copied().collect::<Vec<_>>() {
            r.world.answer(id, Ok(()));
        }
    }
    assert_eq!(commands(&r), [used.clone(), used]);
}

#[test]
fn field_rations_cook_from_elaborate_and_infinite_first_and_need_the_pot() {
    let items = |list: &[(u32, &str, u32)]| {
        let c = Character {
            ration_items: list.iter().map(|(i, n, k)| (*i, (*n).into(), *k)).collect(),
            ..Character::default()
        };
        buff::ration_plan(&c)
    };
    let pot = (1, "Cooking Pot", 1);
    assert_eq!(items(&[(2, "Simple Dried Rations", 10)]), None, "no pot");
    assert_eq!(items(&[pot]), None, "nothing to cook");
    assert_eq!(
        items(&[
            pot,
            (2, "Simple Dried Rations", 10),
            (3, "Simple Field Rations", 4),
        ]),
        Some((1, 2, 4))
    );
    assert_eq!(
        items(&[
            pot,
            (2, "Simple Dried Rations", 10),
            (3, "Elaborate Dried Rations", 10),
            (4, "Infinite Elaborate Dried Rations", 1),
            (5, "Simple Field Rations", 9),
            (6, "Elaborate Field Rations", 2),
        ]),
        Some((1, 4, 2))
    );
}

#[test]
fn field_rations_are_cooked_under_the_line_and_rest_after_three_tries_that_raise_nothing() {
    let (pot, dried) = (0x5000_0030, 0x5000_0031);
    let mut c = caster(catalogue(1800), 400);
    c.ration_items = vec![
        (pot, "Cooking Pot".into(), 1),
        (dried, "Simple Dried Rations".into(), 20),
        (0x5000_0032, "Simple Field Rations".into(), 2),
    ];
    lands(&mut c, 7);
    let cook = String::from(crate::Command::UseOn {
        item: pot,
        target: dried,
    });
    let answered = |r: &mut Rig, secs: u32| {
        for _ in 0..secs * 2 {
            r.after(0.5);
            for id in r.world.outstanding.iter().copied().collect::<Vec<_>>() {
                r.world.answer(id, Ok(()));
            }
        }
    };
    let mut r = rig(&c, settings(&["Strength Self"]));
    answered(&mut r, 100);
    assert_eq!(commands(&r), [cook.clone(), cook.clone(), cook.clone()]);
    assert!(
        r.lines(LineKind::Note)
            .iter()
            .any(|n| n.contains("tried again in 10 minutes")),
        "{:?}",
        r.lines(LineKind::Note)
    );
    // At the line, or with the line at 0, none is cooked.
    for (left, below) in [(5, 5), (2, 0)] {
        c.ration_items[2].2 = left;
        let mut r = rig(
            &c,
            BuffSettings {
                make_rations_below: below,
                ..settings(&["Strength Self"])
            },
        );
        answered(&mut r, 20);
        assert!(commands(&r).is_empty(), "{left} {below}");
    }
}

#[test]
fn in_a_fellowship_the_fellowship_version_is_cast_when_asked() {
    let mut spells = Vec::new();
    family(
        &mut spells,
        901,
        "Fellowship Strength",
        1,
        School::Creature,
        Aim::Caster,
        1800,
    );
    let cat = catalogue(1800).with_fellowship_spells(spells);
    for (asked, in_one, spell) in [(true, true, 907), (true, false, 7), (false, true, 7)] {
        let mut c = caster(cat.clone(), 400);
        c.in_fellowship = in_one;
        let r = &mut rig(
            &c,
            BuffSettings {
                fellowship: asked,
                ..settings(&["Strength Self"])
            },
        );
        r.run(1.0, 0.5);
        assert_eq!(commands(r), [cast(spell, None)], "{asked} {in_one}");
    }
}

#[test]
fn a_level_only_the_shields_skill_reaches_does_not_swap_the_wand_in_over_and_over() {
    // The shield raises Item Enchantment to Impenetrability VII; with the wand in its place the
    // character casts VI, already on the coat and the shield.
    let mut c = two_handed_up(SHIELD);
    let mut cat = catalogue(1800);
    for sp in cat.spells.values_mut() {
        if sp.name.starts_with("Impenetrability") {
            sp.on_all_armor = true;
        }
    }
    c.book = caster(cat, 300).book;
    c.id = crate::sample::ME;
    let item = crate::sample::ITEM;
    let skill = |c: &mut Character, v: u32| c.skills.get_mut(&item).expect("item").current = v;
    skill(&mut c, 340);
    on_item(&mut c, &format!("target: Some({COAT})"), 66);
    on_item(&mut c, &format!("target: Some({SHIELD})"), 66);
    let mut r = rig(&c, settings(&["Impenetrability"]));
    let mut done = 0;
    for _ in 0..400 {
        r.run(1.5, 0.5);
        let sent = commands(&r);
        if sent.len() == done {
            continue;
        }
        let last = sent[done].clone();
        done += 1;
        if last == String::from(crate::Command::Wield(WAND)) {
            takes_wand(&mut c);
            skill(&mut c, 300);
        } else if let Some(id) = [SWORD, SHIELD]
            .into_iter()
            .find(|&id| last == String::from(crate::Command::Wield(id)))
        {
            takes_up(&mut c, id);
            if id == SHIELD {
                skill(&mut c, 340);
            }
        }
        set(&mut r, &c);
        r.world.answer_last(Ok(()));
    }
    assert_eq!(
        commands(&r),
        [
            String::from(crate::Command::Wield(WAND)),
            String::from(crate::Command::Wield(SWORD)),
            String::from(crate::Command::Wield(SHIELD)),
        ],
        "one look with the wand, then the hands stay as they are"
    );
}

#[test]
fn a_caster_lent_for_casts_goes_back_for_the_weapon_and_shield() {
    let mut c = caster(catalogue(1800), 400);
    c.caster = None;
    (c.weapon, c.off_hand) = (Some(SWORD), Some(SHIELD));
    let secs = Duration::from_secs;
    let mut lent = Lent::default();
    c.pack_casters.clear();
    assert!(lent.hold(&c, secs(1)).is_err(), "none to hold");
    c.pack_casters = vec![WAND];
    assert_eq!(lent.hold(&c, secs(1)), Ok(Some(Command::Wield(WAND))));
    assert_eq!(lent.hold(&c, secs(2)), Ok(None), "one at a time");
    (c.caster, c.weapon, c.off_hand) = (Some(WAND), None, None);
    lent.held();
    assert_eq!(lent.back(&c, secs(9)), Some(Command::Wield(SWORD)));
    assert_eq!(lent.back(&c, secs(10)), None);
    (c.caster, c.weapon) = (None, Some(SWORD));
    assert_eq!(lent.back(&c, secs(12)), Some(Command::Wield(SHIELD)));
    c.off_hand = Some(SHIELD);
    assert_eq!(lent.back(&c, secs(15)), None);
    assert!(!lent.out());
    // Another weapon taken up in the meantime stays.
    c.off_hand = None;
    assert!(lent.hold(&c, secs(20)).is_ok());
    c.weapon = Some(SWORD + 1);
    assert_eq!(lent.back(&c, secs(30)), None);
    assert!(!lent.out());
    // A wand that never comes to hand is given up on.
    for t in [40, 43, 46] {
        assert_eq!(lent.hold(&c, secs(t)), Ok(Some(Command::Wield(WAND))));
    }
    assert!(lent.hold(&c, secs(49)).is_err());
}
