//! The attack and heal spells a script chooses: asked of its owner, cast with the automation's own
//! checks, and left to the automation with no answer or a bad one.

use std::sync::Arc;

use pyreal_plugin_api::BotFeature;

use crate::character::Spellbook;
use crate::combat::{CombatSettings, MonsterRule, MonsterRules, Shape, SpellKind};
use crate::heal::Vital;
use crate::sample_combat::{monster, spell, Fight};
use crate::script_spells::{Kind, Pick, Request, ScriptSpells};
use crate::Command;

const FLAME_BOLT: u32 = 0x1001;
const LIGHTNING_BOLT: u32 = 0x1003;
const DRAIN: u32 = 0x1010;
const RING: u32 = 0x1012;
const OWNER: &str = "handler";

/// A mage who knows the sample's spells, a drain and a ring, with a script on the attacks.
fn mage(monsters: usize) -> (Fight, ScriptSpells) {
    let bolts = MonsterRule {
        shapes: vec![Shape::Bolt],
        ..MonsterRule::anything_else()
    };
    let settings = CombatSettings {
        weapon: Some("Ivory Wand".into()),
        rules: MonsterRules::new(vec![bolts]),
        ..crate::sample_combat::settings()
    };
    let ids = 1..=u32::try_from(monsters).expect("a few");
    let near = ids.map(|i| {
        monster(
            i,
            "Drudge Skulker",
            8.0 + f32::from(u8::try_from(i).unwrap()),
        )
    });
    let mut f = Fight::new(settings, near.collect());
    let drain = SpellKind::Drain(Vital::Health);
    f.field
        .spells
        .push(spell(DRAIN, "Drain Health Other VI", drain, 6));
    let ring = SpellKind::Attack(Shape::Ring, pyreal_plugin_api::combat::DamageType::Fire);
    f.field
        .spells
        .push(spell(RING, "Cassius' Ring of Fire", ring, 7));
    let known = f.field.spells.iter().map(|s| s.id).collect();
    f.character.book = Arc::new(Spellbook {
        known,
        ..Spellbook::default()
    });
    f.character.mana = (100_000, 100_000);
    for m in 1..=u32::try_from(monsters).expect("a few") {
        f.tough(m, 100_000);
    }
    let scripts = f.handle.scripts();
    assert_eq!(scripts.take(OWNER, &[Kind::Attack]), [Kind::Attack]);
    f.switch(BotFeature::Combat, true).expect("allowed");
    (f, scripts)
}

/// Runs the fight, each request answered with `pick` at once.
fn answered(
    f: &mut Fight,
    s: &ScriptSpells,
    ticks: usize,
    pick: impl Fn(&Request) -> Pick,
) -> Vec<Request> {
    let mut asked = Vec::new();
    for _ in 0..ticks {
        f.run(1);
        for (owner, r) in s.asked() {
            assert_eq!(owner, OWNER);
            assert!(s.answer(OWNER, r.kind, r.seq, pick(&r), r.deadline));
            asked.push(r);
        }
    }
    asked
}

fn casts(f: &Fight) -> Vec<(u32, Option<u32>)> {
    let all = f.commands().into_iter();
    all.filter_map(|c| match c {
        Command::Cast { spell, target } => Some((spell, target)),
        _ => None,
    })
    .collect()
}

fn of(spell: u32) -> impl Fn(&Request) -> Pick {
    move |_| Pick {
        spell,
        ..Pick::default()
    }
}

#[test]
fn a_script_chooses_the_attack_spell_and_hears_of_the_last_cast() {
    let (mut f, s) = mage(1);
    let asked = answered(&mut f, &s, 200, of(LIGHTNING_BOLT));
    let sent = casts(&f);
    assert!(sent.len() > 3, "{sent:?}");
    assert!(
        sent.iter().all(|c| *c == (LIGHTNING_BOLT, Some(1))),
        "{sent:?}"
    );
    let (first, later) = (&asked[0], &asked[2]);
    assert_eq!(
        (first.kind, first.target, first.last),
        (Kind::Attack, 1, None)
    );
    assert_eq!(first.health, Some(100));
    assert_eq!(first.monsters.len(), 1);
    let last = later.last.expect("a cast before it");
    assert_eq!(
        (last.spell, last.target, last.error),
        (LIGHTNING_BOLT, 1, Some(0))
    );
    assert!(last.seq < later.seq);
}

#[test]
fn another_monster_in_reach_may_be_the_target_and_a_stranger_may_not() {
    let (mut f, s) = mage(2);
    answered(&mut f, &s, 60, |r| Pick {
        spell: DRAIN,
        target: 3 - r.target,
        ..Pick::default()
    });
    let sent = casts(&f);
    let fought = sent.first().and_then(|c| c.1).expect("a cast");
    assert!(sent.iter().all(|c| *c == (DRAIN, Some(fought))), "{sent:?}");
    let (mut f, s) = mage(1);
    answered(&mut f, &s, 60, |_| Pick {
        spell: DRAIN,
        target: 0x5000_2222,
        ..Pick::default()
    });
    let sent = casts(&f);
    assert!(
        !sent.is_empty() && sent.iter().all(|c| *c == (FLAME_BOLT, Some(1))),
        "{sent:?}"
    );
}

#[test]
fn a_ring_goes_out_with_no_target_and_an_unknown_spell_is_auto_combats_own() {
    let (mut f, s) = mage(1);
    answered(&mut f, &s, 60, of(RING));
    assert!(casts(&f).iter().all(|c| *c == (RING, None)));
    let (mut f, s) = mage(1);
    answered(&mut f, &s, 60, of(0x7777));
    let sent = casts(&f);
    assert!(
        !sent.is_empty() && sent.iter().all(|c| c.0 == FLAME_BOLT),
        "{sent:?}"
    );
}

#[test]
fn with_no_answer_or_a_decline_auto_combat_chooses() {
    // No one answers: each cast waits out the second.
    let (mut f, s) = mage(1);
    let mut seqs = Vec::new();
    for _ in 0..100 {
        f.run(1);
        seqs.extend(s.asked().into_iter().map(|(_, r)| r.seq));
    }
    let told = seqs.len();
    seqs.dedup();
    assert!(told > 1 && seqs.len() == told, "each request is told once");
    let late = casts(&f);
    assert!(
        !late.is_empty() && late.iter().all(|c| c.0 == FLAME_BOLT),
        "{late:?}"
    );
    let (mut f, s) = mage(1);
    answered(&mut f, &s, 100, |_| Pick::default());
    let declined = casts(&f);
    assert!(
        declined.len() > late.len(),
        "{} {}",
        declined.len(),
        late.len()
    );
}

#[test]
fn a_late_or_strange_answer_is_refused_and_one_script_holds_a_kind() {
    let (mut f, s) = mage(1);
    while s.0.borrow().slots[&Kind::Attack].open.is_none() {
        f.run(1);
    }
    let (_, r) = s.asked().remove(0);
    let pick = of(LIGHTNING_BOLT)(&r);
    let after = r.deadline + std::time::Duration::from_millis(1);
    assert!(!s.answer("other", r.kind, r.seq, pick, r.deadline));
    assert!(!s.answer(OWNER, r.kind, r.seq + 1, pick, r.deadline));
    assert!(!s.answer(OWNER, r.kind, r.seq, pick, after));
    assert!(s.answer(OWNER, r.kind, r.seq, pick, r.deadline));
    assert!(!s.answer(OWNER, r.kind, r.seq, pick, r.deadline), "once");
    assert_eq!(s.take("other", &Kind::ALL), [Kind::Heal]);
    assert_eq!(s.owner(Kind::Attack).as_deref(), Some(OWNER));
    // Letting go gives the choice back at once.
    assert!(s.take(OWNER, &[]).is_empty());
    assert_eq!(s.take("other", &Kind::ALL), Kind::ALL);
}
