//! The turn order between Auto-Loot, Auto-Buff and Auto-Combat: the fight judged from reachable
//! monsters, buffs after the loot run, the stated rule for equal ranks, combat cutting into a
//! loot walk, and work beside the turn.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::combat::{CombatEvent, DamageType, Side};
use pyreal_plugin_api::BotFeature;

use super::{action, Rig};
use crate::fight::{self, Strikes};
use crate::{
    Action, ActionKind, Activity, After, Answer, Budget, Field, Monster, Place, Priority, Step,
    View, Want,
};

fn monster(id: u32, metres: f32, in_sight: Option<bool>) -> Monster {
    Monster {
        in_sight,
        ..crate::sample_combat::monster(id, "Goldenback Tusker", metres)
    }
}

fn blow(id: Option<u32>, name: &str) -> CombatEvent {
    CombatEvent::Damage {
        side: Side::Taken,
        other: id,
        name: name.into(),
        amount: 12,
        damage_type: DamageType::Slash,
        critical: false,
        share: None,
        location: None,
        spell: None,
    }
}

fn observed(monsters: Vec<Monster>) -> crate::Observation {
    crate::Observation {
        position: Some(Place::default()),
        field: Some(Arc::new(Field {
            monsters,
            ..Field::default()
        })),
        ..crate::Observation::default()
    }
}

#[test]
fn a_monster_behind_a_wall_counts_for_nothing_however_near() {
    let obs = observed(vec![monster(1, 2.0, Some(false))]);
    let (near, t) = fight::judge(&obs, &Strikes::default(), |_| false);
    assert!(!near);
    assert!(!t.close && !t.striking && !t.engaged());
    assert!(t.clear(), "no reachable monster is close");
}

#[test]
fn an_unseen_monster_close_that_struck_lately_is_a_fight() {
    let mut obs = observed(vec![monster(1, 2.0, Some(false))]);
    obs.combat = vec![blow(Some(1), "Goldenback Tusker")];
    let mut strikes = Strikes::default();
    strikes.note(&obs.combat, Duration::from_secs(10));
    let (near, t) = fight::judge(&obs, &strikes, |_| false);
    assert!(near && t.close && t.striking && t.pressing());
    assert_eq!(fight::fight(near, false, false), crate::Fight::MonsterNear);
    // Out of the few seconds a blow counts, it is behind its wall again.
    strikes.note(&[], Duration::from_secs(15));
    let (near, t) = fight::judge(&obs, &strikes, |_| false);
    assert!(!near && !t.close);
}

#[test]
fn a_blow_with_no_id_is_told_by_the_name() {
    let obs = observed(vec![monster(1, 3.0, Some(false))]);
    let mut strikes = Strikes::default();
    strikes.note(&[blow(None, "Goldenback Tusker")], Duration::ZERO);
    let (_, t) = fight::judge(&obs, &strikes, |_| false);
    assert!(t.striking);
}

#[test]
fn a_monster_on_another_floor_or_out_of_reach_is_no_fight() {
    let indoors = Place {
        cell: 0x0123_0105,
        ..Place::default()
    };
    let mut up = monster(1, 4.0, Some(true));
    up.place = Some(Place { z: 4.0, ..indoors });
    let mut obs = observed(vec![up]);
    obs.position = Some(indoors);
    let (near, t) = fight::judge(&obs, &Strikes::default(), |_| false);
    assert!(!near && !t.close, "a floor up");
    let obs = observed(vec![monster(2, 4.0, Some(true))]);
    let (near, t) = fight::judge(&obs, &Strikes::default(), |_| true);
    assert!(!near && !t.close, "the server said it is out of reach");
    let (near, t) = fight::judge(&obs, &Strikes::default(), |_| false);
    assert!(near && t.close, "in sight on the same floor");
}

#[test]
fn floors_indoors_are_other_cells_and_one_cell_is_one_floor_up_its_ramp() {
    let here = Place {
        cell: 0x0123_0105,
        ..Place::default()
    };
    let ramp = Place {
        x: 8.0,
        z: 5.0,
        ..here
    };
    assert!(!fight::other_floor(&here, &ramp, 9.4), "a ramp in one cell");
    let next = Place {
        cell: 0x0123_0106,
        x: 2.0,
        z: 3.0,
        ..here
    };
    assert!(fight::other_floor(&here, &next, 3.6), "the floor above");
    let outside = Place {
        cell: 0x0123_0031,
        x: 2.0,
        z: 3.0,
        ..here
    };
    assert!(
        !fight::other_floor(&here, &outside, 3.6),
        "a doorway's steps"
    );
}

/// What an [`OrderStub`] does.
#[derive(Debug, Default)]
struct Plan {
    want: Option<Want>,
    background: Option<Action<String>>,
    answers: Vec<Answer>,
    background_answers: Vec<Answer>,
}

/// An activity with its own class, its want's flags, fights cutting in and work beside the turn.
struct OrderStub {
    id: &'static str,
    priority: Priority,
    class: Priority,
    feature: BotFeature,
    fights_first: bool,
    plan: Rc<RefCell<Plan>>,
}

impl Activity<String> for OrderStub {
    fn id(&self) -> &str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn priority(&self) -> Priority {
        self.priority
    }
    fn class(&self) -> Priority {
        self.class
    }
    fn feature(&self) -> Option<BotFeature> {
        Some(self.feature)
    }
    fn gives_way_to_fights(&self) -> bool {
        self.fights_first
    }
    fn background(&mut self, _: &View<'_>) -> Option<Action<String>> {
        self.plan.borrow_mut().background.take()
    }
    fn background_answered(&mut self, answer: &Answer, _: &View<'_>) {
        self.plan
            .borrow_mut()
            .background_answers
            .push(answer.clone());
    }
    fn want(&mut self, _: &View<'_>) -> Option<Want> {
        self.plan.borrow().want.clone()
    }
    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<String> {
        Step::Act(action(ActionKind::Use, self.id))
    }
    fn answered(&mut self, answer: &Answer, _: &View<'_>) -> After {
        self.plan.borrow_mut().answers.push(answer.clone());
        After::More
    }
}

fn stub(
    r: &mut Rig,
    id: &'static str,
    priority: Priority,
    class: Priority,
    feature: BotFeature,
    want: Option<Want>,
) -> Rc<RefCell<Plan>> {
    let plan = Rc::new(RefCell::new(Plan {
        want,
        ..Plan::default()
    }));
    r.auto.add(Box::new(OrderStub {
        id,
        priority,
        class,
        feature,
        fights_first: id == "loot",
        plan: Rc::clone(&plan),
    }));
    plan
}

#[test]
fn a_round_of_buffs_waits_behind_the_corpses_near_unless_a_buff_runs_out_soon() {
    for soon in [false, true] {
        let mut r = Rig::new();
        let want = Want::because("Strength Self runs out in 3 minutes.");
        let want = if soon { want } else { want.after_loot() };
        stub(
            &mut r,
            "buff",
            Priority::Buffs,
            Priority::Buffs,
            BotFeature::SelfBuff,
            Some(want),
        );
        stub(
            &mut r,
            "loot",
            Priority::Loot,
            Priority::Loot,
            BotFeature::Loot,
            Some(Want::looting("The Corpse of Drudge is near.")),
        );
        r.on(BotFeature::SelfBuff).unwrap();
        r.on(BotFeature::Loot).unwrap();
        r.tick();
        let first = if soon { "buff" } else { "loot" };
        assert_eq!(r.auto.current(), Some(first), "soon: {soon}");
    }
}

#[test]
fn equal_ranks_go_urgent_first_then_own_class_then_the_one_added_first() {
    // Boost Loot raised into Buffs goes after Auto-Buff, though added first.
    let mut r = Rig::new();
    stub(
        &mut r,
        "loot",
        Priority::Buffs,
        Priority::Loot,
        BotFeature::Loot,
        Some(Want::looting("The Corpse of Drudge is near.")),
    );
    stub(
        &mut r,
        "buff",
        Priority::Buffs,
        Priority::Buffs,
        BotFeature::SelfBuff,
        Some(Want::because("Mana is low on the sword.")),
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.on(BotFeature::Loot).unwrap();
    r.tick();
    assert_eq!(r.auto.current(), Some("buff"));
    // An urgent want goes first, whatever its class or place.
    let mut r = Rig::new();
    stub(
        &mut r,
        "first",
        Priority::Vitals,
        Priority::Vitals,
        BotFeature::Vitals,
        Some(Want::because("Health is a little down.")),
    );
    stub(
        &mut r,
        "second",
        Priority::Vitals,
        Priority::Vitals,
        BotFeature::Vitals,
        Some(Want::urgent("Health is under the line.")),
    );
    r.on(BotFeature::Vitals).unwrap();
    r.tick();
    assert_eq!(r.auto.current(), Some("second"));
}

#[test]
fn combat_cuts_into_a_loot_walk_when_it_wants_a_turn() {
    let mut r = Rig::new();
    let loot = stub(
        &mut r,
        "loot",
        Priority::Loot,
        Priority::Loot,
        BotFeature::Loot,
        Some(Want::looting("The Corpse of Drudge is near.")),
    );
    let combat = stub(
        &mut r,
        "combat",
        Priority::Combat,
        Priority::Combat,
        BotFeature::Combat,
        None,
    );
    r.on(BotFeature::Loot).unwrap();
    r.on(BotFeature::Combat).unwrap();
    r.tick();
    assert_eq!(r.world.whats(), ["loot"]);
    // Combat wanting a turn for a monster 12 m off, within its range: the loot step stops, its
    // job kept, and combat has the turn (RynthAi's arbiter puts combat ahead of looting).
    combat.borrow_mut().want = Some(Want::because("A drudge is 12 metres off."));
    r.world.obs = observed(vec![monster(9, 12.0, Some(true))]);
    r.after(0.5);
    assert_eq!(r.world.count("cancel 1"), 1, "{:?}", r.world.calls);
    assert_eq!(
        loot.borrow().answers,
        [Answer::Failed(crate::GAVE_WAY.into())]
    );
    assert_eq!(r.auto.current(), Some("combat"));
}

#[test]
fn work_beside_the_turn_goes_with_an_action_in_flight_at_most_one_every_5_seconds() {
    let mut r = Rig::new();
    stub(
        &mut r,
        "loot",
        Priority::Loot,
        Priority::Loot,
        BotFeature::Loot,
        Some(Want::looting("The Corpse of Drudge is near.")),
    );
    let buff = stub(
        &mut r,
        "buff",
        Priority::Buffs,
        Priority::Buffs,
        BotFeature::SelfBuff,
        None,
    );
    let read = || Some(action(ActionKind::Use, "reading the mana of the sword").routine());
    buff.borrow_mut().background = read();
    r.on(BotFeature::Loot).unwrap();
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    // The loot step holds the turn; the read went beside it.
    assert_eq!(r.world.whats(), ["loot", "reading the mana of the sword"]);
    assert!(r.auto.in_flight());
    assert_eq!(r.auto.current(), Some("loot"));
    let id = r.world.sent[1].0;
    r.world.answer(id, Ok(()));
    r.after(0.5);
    assert_eq!(buff.borrow().background_answers, [Answer::Done]);
    // The next is held until 5 seconds after the last.
    buff.borrow_mut().background = read();
    let reads = |r: &Rig| {
        r.world
            .whats()
            .iter()
            .filter(|w| w.starts_with("reading"))
            .count()
    };
    r.run(4.0, 0.5);
    assert_eq!(reads(&r), 1);
    r.run(1.0, 0.5);
    assert_eq!(reads(&r), 2);
    assert_eq!(
        r.auto.current(),
        Some("loot"),
        "the read never took the turn"
    );
}

#[test]
fn a_route_or_loot_boosted_above_its_class_still_waits_out_autovendors_errand() {
    for (id, class, feature) in [
        ("route", Priority::Travel, BotFeature::CombatRoute),
        ("loot", Priority::Loot, BotFeature::Loot),
    ] {
        let mut r = Rig::new();
        stub(
            &mut r,
            id,
            Priority::Buffs,
            class,
            feature,
            Some(Want::because("The next point is 20 metres off.")),
        );
        r.on(feature).unwrap();
        r.tick();
        assert_eq!(r.world.whats(), [id]);
        r.auto.set_errand(&mut r.world, true);
        assert_eq!(r.world.count("halt"), 1, "{id}: {:?}", r.world.calls);
        r.run(3.0, 0.5);
        assert_eq!(r.world.whats(), [id], "{id} acted during the errand");
    }
}

// ActivityArbiter.Decide: with Boost Nav and Boost Loot both on, the route goes first. Both are
// raised to buffs, and the one raised from further down wins.
#[test]
fn boost_nav_goes_before_boost_loot() {
    let mut r = Rig::new();
    stub(
        &mut r,
        "boost-loot",
        Priority::Buffs,
        Priority::Loot,
        BotFeature::Loot,
        Some(Want::looting("The Corpse of Drudge is near.")),
    );
    stub(
        &mut r,
        "boost-nav",
        Priority::Buffs,
        Priority::Travel,
        BotFeature::CombatRoute,
        Some(Want::because("The next point of the route.")),
    );
    r.on(BotFeature::Loot).unwrap();
    r.on(BotFeature::CombatRoute).unwrap();
    r.tick();
    assert_eq!(r.auto.current(), Some("boost-nav"));
}

// RynthAi runs no combat, looting or navigation while AutoVendor works, and BuffManager still runs.
#[test]
fn autovendors_errand_holds_combat_and_lets_buffs_go() {
    let mut r = Rig::new();
    stub(
        &mut r,
        "combat",
        Priority::Combat,
        Priority::Combat,
        BotFeature::Combat,
        Some(Want::because("A drudge is near.")),
    );
    stub(
        &mut r,
        "buff",
        Priority::Buffs,
        Priority::Buffs,
        BotFeature::SelfBuff,
        None,
    );
    r.on(BotFeature::Combat).unwrap();
    r.on(BotFeature::SelfBuff).unwrap();
    r.auto.set_errand(&mut r.world, true);
    r.tick();
    assert_eq!(r.auto.current(), None, "combat waits for the errand");
    let buff = stub(
        &mut r,
        "buff-due",
        Priority::Buffs,
        Priority::Buffs,
        BotFeature::SelfBuff,
        Some(Want::because("Strength Self is due.")),
    );
    r.after(0.5);
    assert_eq!(r.auto.current(), Some("buff-due"));
    buff.borrow_mut().want = None;
    r.world.answer_last(Ok(()));
    r.auto.set_errand(&mut r.world, false);
    r.run(1.0, 0.5);
    assert_eq!(r.auto.current(), Some("combat"));
}

/// A monster Auto-Combat can't fight, a floor above, hits the character all the while: the corpse
/// is opened, as no fight would take the turn.
#[test]
fn a_monster_out_of_reach_does_not_keep_a_corpse_shut() {
    use crate::sample_loot::{add_corpse, corpse, inventory, Errands};
    let opened = |above: f32| {
        let mut inv = inventory(20);
        add_corpse(
            &mut inv,
            corpse(30, "Corpse of Drudge Skulker", 1.0),
            vec![],
        );
        let mut e = Errands::rynth(crate::RynthSettings::default(), inv);
        let mut m = crate::sample_combat::monster(1, "Drudge Slinker", 2.0);
        m.place = e.world.obs.position.map(|mut p| {
            p.z += above;
            p
        });
        e.world.obs.field = Some(std::sync::Arc::new(crate::Field {
            monsters: vec![m],
            ..crate::Field::default()
        }));
        e.switch(BotFeature::Loot, true).expect("allowed");
        for _ in 0..30 {
            e.world.obs.combat = vec![pyreal_plugin_api::CombatEvent::Evaded {
                side: pyreal_plugin_api::combat::Side::Taken,
                other: Some(1),
                name: "Drudge Slinker".into(),
            }];
            e.run(2);
        }
        e.commands().contains(&crate::Command::Use(30))
    };
    assert!(!opened(0.0), "beside it the fight goes first");
    assert!(opened(12.0));
}
