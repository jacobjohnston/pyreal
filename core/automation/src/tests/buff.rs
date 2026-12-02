//! Auto-Buff over a scripted character and the fake clock: pyramid order, the best level, rebuff
//! timing, components, skips, item buffs, Recharge Items, the gate and the run controls.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{BotFeature, BotRule};

use super::Rig;
use crate::buff::{self, Profile, Standing};
use crate::{
    Aim, AutoBuff, BuffSettings, Catalogue, Character, Effect, InputKind, Item, LineKind,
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
    for it in c.equipped.iter_mut().chain(c.stowed.iter_mut()) {
        if text.contains(&format!("target: Some({})", it.id)) {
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
    // 230 casts up to difficulty 210: level V (200).
    let mut c = caster(catalogue(1800), 230);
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
    // It lands and raises Creature Enchantment to 280: the mastery climbs to VI first, as its
    // own skill rose, then Strength Self at VI.
    lands(&mut c, 35);
    c.skills.get_mut(&CREATURE).expect("skill").current = 280;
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
    assert_eq!(commands(&r), [cast(7, None)], "299 seconds left is due");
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
    let mut c = caster(catalogue(1800), 230);
    lands(&mut c, 7);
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
    book.known.retain(|id| !(11..=17).contains(id));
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
        "Blood Drinker I needs Item Enchantment of 21 to cast reliably, and this character has 15.",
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
    let mut r = rig(&c, s);
    // The worn items' mana is read first, one at a time.
    r.tick();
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
    // The sword at 20 percent: refilled before anything else, from a charge first, as the
    // sources list it.
    assert_eq!(
        commands(&r)[1],
        String::from(crate::Command::UseOn {
            item: CHARGE,
            target: SWORD
        })
    );
    let row = r
        .auto
        .status()
        .feature(BotFeature::SelfBuff)
        .cloned()
        .expect("row");
    assert_eq!(
        row.report.doing.as_deref(),
        Some("Refilling Iron Sword from Moderate Mana Charge.")
    );
    r.world.answer_last(Ok(()));
    r.run(1.5, 0.5);
    // Read again after the refill, then the coat, which holds no mana and is not read again.
    assert_eq!(
        commands(&r)[2],
        String::from(crate::Command::Appraise(SWORD))
    );
    c.equipped[0].mana = Some((1000, 1000));
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.5, 0.5);
    assert_eq!(
        commands(&r)[3],
        String::from(crate::Command::Appraise(COAT))
    );
    c.equipped[1].mana = Some((0, 0));
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(60.0, 1.0);
    assert_eq!(r.world.sent.len(), 4);
    // Five minutes on, the sword is read again; the coat never.
    r.clock.advance(Duration::from_secs(300));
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
    assert_eq!(
        commands(&r)[sent],
        String::from(crate::Command::UseOn {
            item: CHARGE,
            target: SWORD
        }),
        "then the refill"
    );
    r.world.answer_last(Err("refused by the client"));
    r.run(1.0, 0.5);
    assert_eq!(
        commands(&r)[sent + 1],
        String::from(crate::Command::UseOn {
            item: CHARGE,
            target: SWORD
        }),
        "a refusal for readiness keeps the charge"
    );
    c.equipped[0].mana = Some((1000, 1000));
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.0, 0.5);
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
        &"Iron Sword is low on mana and no Mana Charge or Mana Stone is in the pack.".to_owned()
    ));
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
        "This server does not allow Auto-Buff."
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
fn the_player_taking_the_controls_holds_casting_a_few_seconds() {
    let c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Strength Self"]));
    r.auto.note_input(InputKind::Movement);
    r.run(9.5, 0.5);
    assert!(r.world.sent.is_empty());
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(7, None)]);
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
fn a_fizzle_is_cast_again_and_five_in_a_row_leave_the_spell_for_a_while() {
    let c = caster(catalogue(1800), 400);
    let mut r = rig(&c, settings(&["Strength Self", "Focus Self"]));
    r.tick();
    for _ in 0..4 {
        r.world.answer_last(Err("failed (0x0402)"));
        r.run(1.5, 0.5);
    }
    assert_eq!(commands(&r), vec![cast(17, None); 5]);
    r.world.answer_last(Err("failed (0x0402)"));
    r.run(1.5, 0.5);
    assert_eq!(
        commands(&r)[5],
        cast(7, None),
        "Strength Self, Focus Self left"
    );
    assert!(r.lines(LineKind::Note).contains(
        &"Auto-Buff: Focus Self VII failed 5 times in a row. It is tried again in 2 minutes."
            .to_owned()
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
    // Two minutes on, the appraisal is old: the sword is read again first.
    sword_read(&mut c, &[(57, 300)], 130);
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
    // Two minutes later it has run out: the next read finds nothing, and Blood Drinker goes on.
    r.clock.advance(Duration::from_secs(120));
    sword_read(&mut c, &[(57, 300)], 130);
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
    // Into the last five minutes: read again first, then cast again.
    r.clock.advance(Duration::from_secs(1500));
    sword_read(&mut c, &[(57, 300)], 200);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(
        commands(&r)[1],
        String::from(crate::Command::Appraise(SWORD))
    );
    r.world.answer_last(Ok(()));
    sword_read(&mut c, &[(57, 300)], 0);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[2], cast(57, Some(SWORD)));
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
