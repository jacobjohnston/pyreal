//! A character whose only weapon stays in its corpse stops, and no other does.

use pyreal_plugin_api::BotFeature;

use crate::combat::Arm;
use crate::sample_away::Hunt;
use crate::sample_combat::{SWORD, WAND};
use crate::{AwaySettings, Phase, Recovering};

const LINE: &str =
    "The Jagged Sword was lost on death. The macro stopped because no weapon remains for combat.";

/// A swordsman with no attack spell, whose sword and wand are all it has to fight with.
fn swordsman(s: AwaySettings) -> Hunt {
    let mut h = Hunt::new(s);
    h.fight
        .field
        .weapons
        .retain(|w| [SWORD, WAND].contains(&w.id));
    h.fight.field.spells.clear();
    h.loses = vec![SWORD];
    h.switch(BotFeature::CombatUnattended, true)
        .expect("Keep Hunting on");
    h
}

fn stopped(h: &Hunt) -> bool {
    h.fight.engine.phase() == Phase::Stopped(LINE.into())
}

/// It hunted on with the wand, casting nothing, and died again.
#[test]
fn a_weapon_the_corpse_can_not_give_back_stops_the_run_and_says_so() {
    let mut h = swordsman(AwaySettings::default());
    h.run_for(20.0);
    h.refuse_journeys = Some("no way there is known".into());
    h.die("Drudge Skulker");
    h.run_for(60.0);
    assert!(
        matches!(h.away.recovering(), Recovering::Back { .. }),
        "still on the way: {:#?}",
        h.log()
    );
    assert!(matches!(h.fight.engine.phase(), Phase::Running));
    h.run_for(200.0);
    assert!(stopped(&h), "{:#?}", h.log());
    assert_eq!(h.log().iter().filter(|l| *l == LINE).count(), 1);
}

#[test]
fn with_corpse_recovery_off_it_stops_once_back_to_life() {
    let mut h = swordsman(AwaySettings {
        corpse: false,
        ..AwaySettings::default()
    });
    h.run_for(20.0);
    h.die("Drudge Skulker");
    h.run_for(120.0);
    assert!(stopped(&h), "{:#?}", h.log());
}

#[test]
fn a_weapon_taken_back_from_the_corpse_is_fought_with_again() {
    let mut h = swordsman(AwaySettings::default());
    h.run_for(20.0);
    h.die("Drudge Skulker");
    h.run_for(180.0);
    assert_eq!(h.away.recovering(), Recovering::Hunting);
    assert!(h.fight.field.weapons.iter().any(|w| w.id == SWORD));
    assert!(
        matches!(h.fight.engine.phase(), Phase::Running),
        "{:#?}",
        h.log()
    );
}

/// None of these hunts without a weapon it means to fight with.
#[test]
fn a_mage_an_unarmed_fighter_and_one_with_another_weapon_hunt_on() {
    for who in [
        "another weapon",
        "attack spells",
        "a mage",
        "bare hands",
        "nothing lost",
    ] {
        let mut h = Hunt::new(AwaySettings {
            corpse: false,
            ..AwaySettings::default()
        });
        h.loses = vec![SWORD];
        let f = &mut h.fight.field;
        match who {
            "another weapon" => f.spells.clear(),
            "attack spells" => f.weapons.retain(|w| [SWORD, WAND].contains(&w.id)),
            "a mage" => {
                f.weapons.retain(|w| [SWORD, WAND].contains(&w.id));
                for w in &mut f.weapons {
                    w.held = w.arm == Arm::Caster;
                }
            }
            "bare hands" => {
                f.weapons.clear();
                f.spells.clear();
            }
            _ => {
                f.weapons.retain(|w| w.id == SWORD);
                f.spells.clear();
                h.loses.clear();
            }
        }
        h.switch(BotFeature::CombatUnattended, true).expect("on");
        h.run_for(20.0);
        h.die("Drudge Skulker");
        h.run_for(150.0);
        assert!(
            matches!(h.fight.engine.phase(), Phase::Running),
            "{who}: {:#?}",
            h.log()
        );
    }
}
