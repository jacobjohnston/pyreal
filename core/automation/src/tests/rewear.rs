//! What was worn before a death goes back on once it is back, before the hunt goes on.

use pyreal_plugin_api::combat::{DamageType, Side};
use pyreal_plugin_api::{BotFeature, CombatEvent};

use crate::sample_away::{Gear, GearAt, Hunt};
use crate::{AwaySettings, Command, Recovering};

const SHIRT: u32 = 0x5000_3001;
const COAT: u32 = 0x5000_3002;
const RING: u32 = 0x5000_3003;
const BAND: u32 = 0x5000_3004;
const ROBE: u32 = 0x5000_3005;
/// The slots of a shirt, a coat, and a ring on each hand.
const UNDER: u32 = 0x0000_000E;
const OVER: u32 = 0x0000_1E00;
const LEFT: u32 = 0x0004_0000;
const RIGHT: u32 = 0x0008_0000;

fn gear(id: u32, name: &str, slots: u32, at: GearAt) -> Gear {
    let name = name.to_owned();
    Gear {
        id,
        name,
        slots,
        at,
    }
}

/// A hunt with nothing to rebuff, in a coat over a shirt and with two rings on.
fn dressed(s: AwaySettings) -> Hunt {
    let mut h = Hunt::new(s);
    h.gear = vec![
        gear(COAT, "Leather Coat", OVER, GearAt::Worn),
        gear(SHIRT, "Shirt", UNDER, GearAt::Worn),
        gear(RING, "Gold Ring", RIGHT, GearAt::Worn),
        gear(BAND, "Silver Ring", LEFT, GearAt::Worn),
    ];
    h.switch(BotFeature::CombatUnattended, true)
        .expect("Keep Hunting on");
    h
}

fn at(h: &Hunt, id: u32) -> GearAt {
    h.gear.iter().find(|g| g.id == id).expect("the gear").at
}

fn worn(h: &Hunt) -> Vec<u32> {
    let ids = h.commands().into_iter().filter_map(|c| match c {
        Command::Wear { item, .. } => Some(item),
        _ => None,
    });
    ids.collect()
}

fn run_until(h: &mut Hunt, what: &str, done: impl Fn(&Hunt) -> bool) {
    for _ in 0..3_000 {
        if done(h) {
            return;
        }
        h.run(1);
    }
    panic!("never {what}: {:#?}", h.log());
}

fn back_in_the_packs(h: &mut Hunt) {
    run_until(h, "taken back", |h| {
        h.gear.iter().all(|g| g.at != GearAt::Corpse)
    });
}

/// It hunted on in nothing: what the corpse gave back stayed in the pack.
#[test]
fn what_was_worn_before_a_death_goes_back_on_before_the_hunt_goes_on() {
    let mut h = dressed(AwaySettings::default());
    h.run_for(20.0);
    h.die("Drudge Skulker");
    h.run_for(3.0);
    let from = h.commands().len();
    h.run_for(120.0);
    assert_eq!(
        worn(&h),
        [SHIRT, COAT, BAND, RING],
        "the shirt under the coat first: {:#?}",
        h.log()
    );
    assert!(h.gear.iter().all(|g| g.at == GearAt::Worn));
    let after: Vec<Command> = h.commands().into_iter().skip(from).collect();
    let last = after
        .iter()
        .rposition(|c| matches!(c, Command::Wear { .. }))
        .expect("put on");
    let taken = after
        .iter()
        .rposition(|c| matches!(c, Command::Take { .. }))
        .expect("taken");
    assert!(taken < last);
    assert!(
        after[..last]
            .iter()
            .all(|c| !matches!(c, Command::Attack { .. })),
        "no fight before: {after:?}"
    );
    assert_eq!(h.away.recovering(), Recovering::Hunting);
    assert!(
        h.log()
            .iter()
            .any(|l| l == "Death recovery: Put on again 4 items worn before the death."),
        "{:#?}",
        h.log()
    );
}

#[test]
fn only_what_was_worn_goes_on_and_a_slot_filled_since_is_left() {
    let mut h = dressed(AwaySettings::default());
    h.gear.push(gear(ROBE, "Spare Robe", OVER, GearAt::Pack));
    // The ring was taken off long before.
    h.gear[2].at = GearAt::Pack;
    h.run_for(20.0);
    h.die("Drudge Skulker");
    back_in_the_packs(&mut h);
    h.gear.last_mut().expect("the robe").at = GearAt::Worn;
    h.run_for(60.0);
    assert_eq!(worn(&h), [SHIRT, BAND], "{:#?}", h.log());
    assert_eq!(at(&h, COAT), GearAt::Pack);
}

#[test]
fn an_item_the_server_refuses_is_tried_twice_and_said_once() {
    let mut h = dressed(AwaySettings::default());
    h.refuse_wear = vec![COAT];
    h.run_for(20.0);
    h.die("Drudge Skulker");
    h.run_for(180.0);
    assert_eq!(worn(&h).iter().filter(|i| **i == COAT).count(), 2);
    assert_eq!(at(&h, RING), GearAt::Worn);
    let line = "Death recovery: The Leather Coat worn before the death would not go back on, so it stays in the pack.";
    assert_eq!(h.log().iter().filter(|l| *l == line).count(), 1);
    assert_eq!(h.away.recovering(), Recovering::Hunting);
}

/// A drudge at the character's side strikes it.
fn strike(h: &mut Hunt) {
    let Some(m) = h.fight.field.monsters.first_mut() else {
        return;
    };
    m.distance = 2.0;
    let e = CombatEvent::Damage {
        side: Side::Taken,
        other: Some(m.id),
        name: m.name.clone(),
        amount: 1,
        damage_type: DamageType::Slash,
        critical: false,
        share: None,
        location: None,
        spell: None,
    };
    h.fight.world.obs.combat.push(e);
}

#[test]
fn a_fight_that_hits_the_character_goes_first_and_not_for_ever() {
    let mut h = dressed(AwaySettings::default());
    h.fight.blow = 1;
    h.run_for(20.0);
    h.die("Drudge Skulker");
    back_in_the_packs(&mut h);
    let before = worn(&h).len();
    for _ in 0..250 {
        strike(&mut h);
        h.run(1);
    }
    assert_eq!(worn(&h).len(), before, "{:#?}", h.log());
    for _ in 0..250 {
        strike(&mut h);
        h.run(1);
    }
    let n = worn(&h).len();
    assert!(n > before, "no better moment came: {:#?}", h.log());
}

#[test]
fn a_pause_a_stop_and_another_character_end_it() {
    for what in ["pause", "stop", "another"] {
        let mut h = dressed(AwaySettings::default());
        h.run_for(20.0);
        h.die("Drudge Skulker");
        run_until(&mut h, "at the corpse", |h| {
            matches!(h.away.recovering(), Recovering::Corpse(_))
        });
        match what {
            "pause" => {
                h.fight.engine.pause(&mut h.fight.world);
                h.run_for(1.0);
                h.fight.engine.resume();
            }
            "stop" => {
                h.fight.engine.stop_all(&mut h.fight.world);
                h.run_for(1.0);
                h.switch(BotFeature::CombatUnattended, true).expect("on");
            }
            _ => {
                h.fight.character.name = "Alba".into();
                h.fight.character.id += 1;
            }
        }
        for g in &mut h.gear {
            g.at = GearAt::Pack;
        }
        h.run_for(120.0);
        assert!(worn(&h).is_empty(), "{what}: {:#?}", h.log());
    }
}

/// Corpse Recovery off: what Auto-Loot or the player takes back is put on all the same.
#[test]
fn with_corpse_recovery_off_what_comes_back_another_way_goes_on_too() {
    let mut h = dressed(AwaySettings {
        corpse: false,
        ..AwaySettings::default()
    });
    h.run_for(20.0);
    h.die("Drudge Skulker");
    h.run_for(90.0);
    assert!(worn(&h).is_empty(), "still in the corpse");
    for g in &mut h.gear {
        g.at = GearAt::Pack;
    }
    h.run_for(60.0);
    assert_eq!(worn(&h).len(), 4, "{:#?}", h.log());
}
