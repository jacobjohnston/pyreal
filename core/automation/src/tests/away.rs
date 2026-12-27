//! Keep Hunting While I Am Away: recovery after a death, the death cap, the hard stops and the
//! clean ending, the policy and the attended timer, and the tally, over a scripted hunt with a
//! fake clock.

use std::time::Duration;

use pyreal_plugin_api::{
    AutoDomain, BotFeature, BotRule, DomainRule, PolicyOrigin, PolicySource, WorldPolicy,
};

use crate::away::{coords, way_back, where_words};
use crate::sample_away::{Hunt, CORPSE_ITEMS, LIFESTONE};
use crate::sample_combat::HERE;
use crate::{AwaySettings, Clock, Command, InputKind, Journey, Limits, Phase, Place, Recovering};

fn hunt() -> Hunt {
    hunt_with(AwaySettings::default())
}

// Keep Hunting's own stops as its Staying Safe settings set them: three deaths in an hour, and the
// components stop turned on.
fn hunt_with(s: AwaySettings) -> Hunt {
    let mut h = Hunt::new(s);
    h.fight.engine.set_limits(Limits {
        deaths: 3,
        components_stop: true,
        ..Limits::default()
    });
    h.switch(BotFeature::SelfBuff, true).expect("Auto-Buff on");
    h.switch(BotFeature::CombatUnattended, true)
        .expect("Keep Hunting on");
    h
}

/// A hunt that starts buffed: the buffs go on before the drudges come, as buffs wait for a fight.
fn buffed() -> Hunt {
    let mut h = hunt();
    let crowd = std::mem::replace(&mut h.crowd, 0);
    let drudges = std::mem::take(&mut h.fight.field.monsters);
    h.run_for(20.0);
    h.fight.field.monsters = drudges;
    h.crowd = crowd;
    h
}

/// A published policy: `rules` in `[bots]`, every domain allowed unless `domains` says.
fn policy(h: &mut Hunt, rules: &[(BotFeature, BotRule)], domains: &[(AutoDomain, DomainRule)]) {
    let mut p = WorldPolicy::published(domains.iter().copied().collect());
    p.default = DomainRule::Allow;
    p.pk_automation = true;
    for (f, r) in rules {
        p.bots.rules.insert(f.key().to_owned(), *r);
    }
    h.fight.world.policy = p;
    h.fight.world.origin = PolicyOrigin::new(PolicySource::Server, None, Some(1));
}

fn has(h: &Hunt, text: &str) -> bool {
    h.log().iter().any(|l| l.contains(text))
}

fn position_of(h: &Hunt, text: &str) -> usize {
    h.log()
        .iter()
        .position(|l| l.contains(text))
        .unwrap_or_else(|| panic!("no line with {text:?}: {:#?}", h.log()))
}

fn attacks(h: &Hunt) -> usize {
    h.commands()
        .iter()
        .filter(|c| {
            matches!(c, Command::Attack { .. })
                || matches!(
                    c,
                    Command::Cast {
                        target: Some(_),
                        ..
                    }
                )
        })
        .count()
}

/// The commands sent from `from` on.
fn since(h: &Hunt, from: usize) -> Vec<Command> {
    h.commands().into_iter().skip(from).collect()
}

#[test]
fn a_death_waits_out_the_respawn_counts_vitae_rebuffs_goes_back_and_takes_the_corpse() {
    let mut h = buffed();
    h.run_for(60.0);
    assert!(attacks(&h) > 0, "it hunts first");
    let before = h.commands().len();
    h.die("Drudge Skulker");
    h.run_for(2.0);
    assert_eq!(h.away.recovering(), Recovering::Dead);
    assert!(
        since(&h, before)
            .iter()
            .all(|c| !matches!(c, Command::Cast { .. } | Command::Attack { .. })),
        "nothing is cast or struck while dead: {:?}",
        since(&h, before)
    );
    // The respawn comes 8 seconds after the death, at the lifestone with vitae.
    h.run_for(7.0);
    assert!(h.fight.world.obs.position == Some(LIFESTONE));
    h.run_for(60.0);
    let died = position_of(
        &h,
        "Death recovery: Died around 42.3N 33.5E to a Drudge Skulker.",
    );
    let alive = position_of(
        &h,
        "Death recovery: Came back to life with 5 percent vitae.",
    );
    let buffs = position_of(&h, "Death recovery: All 3 buffs have been restored.");
    let went = position_of(
        &h,
        "Death recovery: Returned to the location of death via 1 recall, including 60 meters on foot.",
    );
    let took = position_of(&h, "Corpse recovery: Took 3 items back from the corpse.");
    let back = position_of(&h, "Death recovery: Back where the hunt began");
    assert!(died < alive && alive < buffs && buffs < went && went < took && took < back);
    // The buffs before the journey, the journey to where it died, then the corpse.
    let after = since(&h, before);
    let journey = after
        .iter()
        .position(|c| matches!(c, Command::Journey(_)))
        .expect("a journey back");
    let casts = after[..journey]
        .iter()
        .filter(|c| matches!(c, Command::Cast { target: None, .. }))
        .count();
    assert_eq!(casts, 3, "the three buffs the death took off");
    assert!(
        matches!(after[journey], Command::Journey(p) if !p.moved_from(&HERE, 1.0)),
        "back to where it died"
    );
    let takes: Vec<u32> = after
        .iter()
        .filter_map(|c| match c {
            Command::Take { item, .. } => Some(*item),
            _ => None,
        })
        .collect();
    assert_eq!(takes, CORPSE_ITEMS);
    assert!(after.contains(&Command::Use(crate::sample_away::CORPSE_ID)));
    assert_eq!(h.away.recovering(), Recovering::Hunting);
    assert_eq!(h.away.deaths(), 1);
    // It hunts again where it was.
    let n = attacks(&h);
    h.run_for(30.0);
    assert!(attacks(&h) > n, "it fights again after it is back");
    assert!(matches!(h.fight.engine.phase(), Phase::Running));
}

/// Auto-Combat and Auto-Buff on, Keep Hunting off, Travel Back To My Corpse as `corpse`.
fn without_keep_hunting(corpse: bool) -> Hunt {
    let mut h = Hunt::new(AwaySettings {
        corpse,
        ..AwaySettings::default()
    });
    h.switch(BotFeature::SelfBuff, true).expect("Auto-Buff on");
    h.switch(BotFeature::Combat, true).expect("Auto-Combat on");
    h.run_for(20.0);
    h
}

#[test]
fn travel_back_to_my_corpse_works_with_keep_hunting_off() {
    let mut h = without_keep_hunting(true);
    for deaths in 1..=2 {
        let before = h.commands().len();
        h.die("Drudge Skulker");
        // A fight by the corpse goes first, as in RynthAi.
        let crowd = std::mem::replace(&mut h.crowd, 0);
        h.fight.field.monsters = vec![crate::sample_combat::monster(9, "Drudge Skulker", 3.0)];
        h.fight.tough(9, 100_000);
        let n = attacks(&h);
        h.run_for(60.0);
        assert!(attacks(&h) > n, "it fights by the corpse");
        assert!(
            !since(&h, before)
                .iter()
                .any(|c| matches!(c, Command::Take { .. })),
            "the fight first: {:#?}",
            h.log()
        );
        h.fight.field.monsters.clear();
        h.run_for(120.0);
        h.crowd = crowd;
        let after = since(&h, before);
        assert!(
            after
                .iter()
                .any(|c| matches!(c, Command::Journey(p) if !p.moved_from(&HERE, 10.0))),
            "back to where it died: {after:?}"
        );
        let takes = after
            .iter()
            .filter(|c| matches!(c, Command::Take { .. }))
            .count();
        assert_eq!(takes, CORPSE_ITEMS.len(), "death {deaths}: {:#?}", h.log());
        assert_eq!(h.away.recovering(), Recovering::Hunting);
        assert!(matches!(h.fight.engine.phase(), Phase::Running));
    }
    // Only the corpse is seen to: nothing of a hunt's.
    assert!(!has(&h, "Back where the hunt began"), "{:#?}", h.log());
    assert!(!has(&h, "Hunting around"), "{:#?}", h.log());
    // Keep Hunting turned on afterwards begins a run of its own.
    let n = attacks(&h);
    h.switch(BotFeature::CombatUnattended, true)
        .expect("Keep Hunting on");
    h.run_for(30.0);
    assert!(has(&h, "Hunting around"), "{:#?}", h.log());
    assert!(attacks(&h) > n);
}

#[test]
fn with_travel_back_and_keep_hunting_off_a_death_sends_nobody_back() {
    let mut h = without_keep_hunting(false);
    let before = h.commands().len();
    h.die("Drudge Skulker");
    h.run_for(120.0);
    let after = since(&h, before);
    assert!(
        !after
            .iter()
            .any(|c| matches!(c, Command::Journey(_) | Command::Take { .. })),
        "{after:?}"
    );
}

#[test]
fn the_way_back_says_how_it_went_by_recall_portals_or_walking() {
    let j = |portals, recalls, walked| Journey {
        portals,
        recalls,
        walked,
        seconds: 30.0,
    };
    assert_eq!(
        way_back(Some(&j(0, 0, 140.4))),
        "Walked 140 meters back to the location of death."
    );
    assert_eq!(
        way_back(Some(&j(2, 1, 0.0))),
        "Returned to the location of death via 1 recall and 2 portals."
    );
    assert_eq!(
        way_back(Some(&j(3, 0, 85.0))),
        "Returned to the location of death via 3 portals, including 85 meters on foot."
    );
    assert_eq!(way_back(None), "Returned to the location of death.");
    // Through the hunt: the world's journey decides the way, and the line says it.
    for (way, line) in [
        (j(0, 0, 220.0), "Walked 220 meters back"),
        (
            j(2, 0, 40.0),
            "Returned to the location of death via 2 portals, including 40 meters on foot",
        ),
        (
            j(0, 1, 0.0),
            "Returned to the location of death via 1 recall.",
        ),
    ] {
        let mut h = hunt();
        h.way = way;
        h.run_for(20.0);
        h.die("Drudge Slinker");
        h.run_for(120.0);
        assert!(has(&h, line), "{line}: {:#?}", h.log());
        assert_eq!(h.away.recovering(), Recovering::Hunting);
    }
}

#[test]
fn a_failed_way_back_is_tried_again_and_said() {
    let mut h = hunt();
    h.run_for(20.0);
    h.refuse_journeys = Some("no way there is known".into());
    h.die("Drudge Skulker");
    h.run_for(60.0);
    assert!(has(
        &h,
        "Death recovery: The return attempt failed because no way there is known. Retrying in 5 seconds."
    ));
    let tries = h
        .commands()
        .iter()
        .filter(|c| matches!(c, Command::Journey(_)))
        .count();
    assert!((2..=6).contains(&tries), "{tries}");
    h.refuse_journeys = None;
    h.run_for(120.0);
    assert_eq!(h.away.recovering(), Recovering::Hunting);
}

/// A way back that ended a step short of the hunt, over the edge of a cell, was asked for again
/// and again.
#[test]
fn a_way_back_that_ends_just_short_of_the_hunt_is_over() {
    let journeys = |h: &Hunt| {
        let c = h.commands();
        c.iter()
            .filter(|c| matches!(c, Command::Journey(_)))
            .count()
    };
    let mut h = hunt();
    h.run_for(20.0);
    let start = h.fight.world.obs.position.expect("a place");
    h.ends_at = Some(crate::world::Place {
        cell: start.cell + 1,
        ..start
    });
    h.die("Drudge Skulker");
    h.run_for(120.0);
    assert_eq!(h.away.recovering(), Recovering::Hunting, "{:#?}", h.log());
    assert!(journeys(&h) <= 2, "{}", journeys(&h));
}

/// A mage whose only wand is in its corpse waited half a minute for buffs it could not cast.
#[test]
fn with_no_wand_left_the_corpse_comes_before_the_buffs() {
    let mut h = hunt();
    h.run_for(20.0);
    h.fight.character.caster = None;
    h.fight.character.pack_casters.clear();
    h.die("Drudge Skulker");
    h.run_for(16.0);
    assert!(
        matches!(h.away.recovering(), Recovering::Back { .. }),
        "{:#?}",
        h.log()
    );
}

/// The wand back in hand, the mage cast for a minute and a half with the rest still in the corpse.
#[test]
fn the_corpse_is_emptied_before_the_buffs_once_the_wand_is_back() {
    let mut h = hunt();
    h.run_for(20.0);
    let wand = h.fight.character.caster.take();
    let pack = std::mem::take(&mut h.fight.character.pack_casters);
    h.fight.character.stance = crate::Stance::Peace;
    h.die("Drudge Skulker");
    let taken = |h: &Hunt| {
        let c = h.commands();
        c.iter()
            .filter(|c| matches!(c, Command::Take { .. }))
            .count()
    };
    for _ in 0..1200 {
        h.run_for(0.1);
        if taken(&h) == 1 {
            break;
        }
    }
    assert_eq!(taken(&h), 1, "{:#?}", h.log());
    h.fight.character.caster = wand;
    h.fight.character.pack_casters = pack;
    h.fight.set();
    let before = h.commands().len();
    h.run_for(60.0);
    let after = h.commands().split_off(before);
    let last = after
        .iter()
        .rposition(|c| matches!(c, Command::Take { .. }))
        .expect("the rest is taken");
    let cast = after
        .iter()
        .position(|c| matches!(c, Command::Cast { .. }))
        .expect("then it buffs");
    assert!(last < cast, "{after:#?}");
}

/// With the main pack full, each item was refused and the corpse was left with all of them.
#[test]
fn a_full_main_pack_sends_the_corpses_items_to_a_side_pack_or_waits_for_room() {
    let mut h = hunt();
    h.run_for(20.0);
    (h.used, h.side) = (102, 1);
    h.die("Drudge Skulker");
    h.run_for(70.0);
    let left = |h: &Hunt| h.corpse.as_ref().map_or(0, |c| c.1.len());
    assert_eq!(left(&h), CORPSE_ITEMS.len() - 1, "{:#?}", h.log());
    assert_eq!(h.away.recovering(), Recovering::Hunting);
    let said = "Your packs are full.";
    assert!(h.log().iter().any(|l| l.contains(said)), "{:#?}", h.log());
    // Room again, with the corpse in view.
    h.used = 20;
    h.fight.world.obs.position = h.corpse.as_ref().map(|c| c.0);
    h.run_for(90.0);
    assert_eq!(left(&h), 0, "{:#?}", h.log());
    assert_eq!(h.away.recovering(), Recovering::Hunting);
}

/// With no way back to the corpse, a way was asked for 4 times a second without end.
#[test]
fn a_corpse_with_no_way_to_it_is_left_and_the_hunt_is_gone_back_to() {
    let journeys = |h: &Hunt| {
        let c = h.commands();
        c.iter()
            .filter(|c| matches!(c, Command::Journey(_)))
            .count()
    };
    let mut h = hunt();
    h.run_for(20.0);
    h.refuse_journeys = Some("no_route".into());
    h.die("Drudge Skulker");
    h.run_for(600.0);
    assert!(
        has(
            &h,
            "Death recovery: The corpse was left because no route was found, 6 times"
        ),
        "{:#?}",
        h.log()
    );
    // The way back to the hunt goes on being tried, once a minute.
    let tries = journeys(&h);
    assert!((8..=20).contains(&tries), "{tries}");
    assert!(matches!(h.away.recovering(), Recovering::Return { .. }));
    h.refuse_journeys = None;
    h.run_for(120.0);
    assert_eq!(h.away.recovering(), Recovering::Hunting);
}

#[test]
fn a_corpse_the_server_is_too_busy_to_open_is_opened_again() {
    let mut h = hunt();
    h.run_for(20.0);
    h.busy = 3;
    h.die("Drudge Skulker");
    h.run_for(120.0);
    assert!(
        has(&h, "Corpse recovery: Took 3 items back from the corpse."),
        "{:#?}",
        h.log()
    );
    assert_eq!(h.busy, 0);
    assert_eq!(h.away.recovering(), Recovering::Hunting);

    // One that never opens is left after a few tries.
    let mut h = hunt();
    h.run_for(20.0);
    h.busy = u32::MAX;
    h.die("Drudge Skulker");
    h.run_for(120.0);
    let opens = h
        .commands()
        .iter()
        .filter(|c| matches!(c, Command::Use(crate::sample_away::CORPSE_ID)))
        .count();
    assert!((2..=12).contains(&opens), "{opens}");
    assert_eq!(h.away.recovering(), Recovering::Hunting);
}

/// A walk cut short, or one item the corpse would not give up, left the rest of it behind.
#[test]
fn a_cut_walk_or_an_item_refused_does_not_leave_the_rest_of_the_corpse() {
    let mut h = hunt();
    h.run_for(20.0);
    h.cut_walks = 2;
    h.kept = Some(CORPSE_ITEMS[0]);
    h.die("Drudge Skulker");
    h.run_for(120.0);
    let left = h.corpse.as_ref().map(|c| c.1.clone());
    assert_eq!(left, Some(vec![CORPSE_ITEMS[0]]), "{:#?}", h.log());
    assert!(
        has(
            &h,
            "Took 2 items back from the corpse. One item remains on the corpse"
        ),
        "{:#?}",
        h.log()
    );
    assert_eq!(h.away.recovering(), Recovering::Hunting);
}

/// The character pushed against a monster 8 times, left the corpse behind it, then killed it.
#[test]
fn a_monster_in_the_way_to_the_corpse_is_fought_first() {
    let mut h = buffed();
    h.fight.field.monsters[0].place = Some(Place {
        x: HERE.x + 3.0,
        ..HERE
    });
    h.in_the_way = Some(h.fight.field.monsters[0].id);
    h.die("Drudge Skulker");
    h.run_for(240.0);
    assert!(
        has(&h, "Corpse recovery: Took 3 items back from the corpse."),
        "{:#?}",
        h.log()
    );
    assert!(!has(&h, "The corpse was left"), "{:#?}", h.log());
}

/// A hunt that walks on whenever it has the turn: how often it had it.
struct Patrol(std::rc::Rc<std::cell::Cell<u32>>);

impl crate::Activity<Command> for Patrol {
    fn id(&self) -> &str {
        "patrol"
    }
    fn name(&self) -> &str {
        "Patrol"
    }
    fn priority(&self) -> crate::Priority {
        crate::Priority::Travel
    }
    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::CombatUnattended)
    }
    fn want(&mut self, _: &crate::View<'_>) -> Option<crate::Want> {
        Some(crate::Want::because("The next room."))
    }
    fn next(&mut self, _: &crate::View<'_>, _: &mut crate::Budget<'_>) -> crate::Step<Command> {
        self.0.set(self.0.get() + 1);
        crate::Step::Working
    }
    fn answered(&mut self, _: &crate::Answer, _: &crate::View<'_>) -> crate::After {
        crate::After::More
    }
}

/// The hunt walked on from the corpse for half a minute, or it stood there, with nothing fighting
/// the monster in the way.
#[test]
fn a_monster_in_the_way_that_nothing_fights_holds_the_corpse_up_for_a_moment_only() {
    let mut h = buffed();
    h.fight.field.monsters[0].place = Some(Place {
        x: HERE.x + 3.0,
        ..HERE
    });
    let id = h.fight.field.monsters[0].id;
    h.in_the_way = Some(id);
    let patrolled = std::rc::Rc::new(std::cell::Cell::new(0));
    h.fight.engine.add(Box::new(Patrol(patrolled.clone())));
    h.die("Drudge Skulker");
    // It is left alone, as its rule says.
    let alone = crate::combat::MonsterRule {
        name: "Drudge Skulker".into(),
        priority: -1,
        ..Default::default()
    };
    h.fight.handle.set_settings(crate::combat::CombatSettings {
        rules: crate::combat::MonsterRules::new(vec![alone]),
        ..crate::sample_combat::settings()
    });
    for _ in 0..1200 {
        h.run(1);
        if has(&h, "Attacking the monster blocking the path to your corpse") {
            break;
        }
    }
    assert!(h.in_the_way.is_some() && has(&h, "Attacking the monster"));
    // It moves aside.
    let before = patrolled.get();
    h.run_for(1.0);
    h.in_the_way = None;
    assert_eq!(patrolled.get(), before, "the hunt walked on");
    h.run_for(12.0);
    assert!(
        has(&h, "Corpse recovery: Took 3 items back from the corpse."),
        "{:#?}",
        h.log()
    );
}

/// Killed again on the way back, a mage hunted on without its wand: the second corpse was never
/// looked for.
#[test]
fn both_corpses_are_taken_back_after_a_death_on_the_way_to_the_first() {
    let mut h = buffed();
    h.run_for(30.0);
    h.die("Drudge Skulker");
    // Back at the lifestone, about to set out.
    h.run_for(9.0);
    assert!(h.fight.world.obs.position == Some(LIFESTONE));
    h.die("Drudge Slinker");
    h.run_for(240.0);
    assert_eq!(h.away.deaths(), 2);
    assert!(h.corpse.is_none(), "the last corpse: {:#?}", h.log());
    assert!(
        h.older.iter().all(|o| o.2.is_empty()),
        "the first corpse: {:#?}",
        h.log()
    );
    let died = h.log();
    let died: Vec<_> = died.iter().filter(|l| l.contains(": Died ")).collect();
    assert_ne!(died[0], died[1], "each death says its own place");
    assert_eq!(h.away.recovering(), Recovering::Hunting);
}

/// Two corpses at one place: the first was emptied and the second left.
#[test]
fn two_corpses_at_one_place_are_both_emptied() {
    let mut h = buffed();
    h.run_for(30.0);
    let at = h.fight.world.obs.position;
    h.die("Drudge Skulker");
    h.run_for(8.5);
    h.fight.world.obs.position = at;
    h.run_for(0.5);
    h.die("Drudge Slinker");
    h.run_for(240.0);
    assert!(h.older.iter().all(|o| o.2.is_empty()), "{:#?}", h.log());
    assert!(h.corpse.is_none(), "{:#?}", h.log());
    assert_eq!(h.away.recovering(), Recovering::Hunting);
}

#[test]
fn the_corpse_is_left_where_the_world_does_not_allow_looting() {
    // Looting denied: the corpse run's first action is refused by Auto-Loot's rule.
    let mut h = hunt();
    policy(
        &mut h,
        &[
            (BotFeature::Combat, BotRule::Allow),
            (BotFeature::CombatUnattended, BotRule::Allow),
            (BotFeature::Loot, BotRule::Deny),
        ],
        &[],
    );
    h.run_for(20.0);
    h.die("Drudge Skulker");
    h.run_for(120.0);
    assert!(
        has(
            &h,
            "Corpse recovery: The corpse was left because this server blocks Auto-Loot."
        ),
        "{:#?}",
        h.log()
    );
    assert!(!h
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Use(_) | Command::Take { .. })));
    assert_eq!(
        h.away.recovering(),
        Recovering::Hunting,
        "it goes on hunting"
    );
    assert!(h.fight.engine.is_on(BotFeature::CombatUnattended));

    // Looting only at the keyboard, and nobody there: left too.
    let mut h = hunt();
    policy(
        &mut h,
        &[
            (BotFeature::Combat, BotRule::Allow),
            (BotFeature::CombatUnattended, BotRule::Allow),
            (BotFeature::Loot, BotRule::Attended),
        ],
        &[],
    );
    h.run_for(11.0 * 60.0);
    h.die("Drudge Skulker");
    h.run_for(120.0);
    assert!(has(
        &h,
        "Corpse recovery: The corpse was left because this server requires attended play for Auto-Loot."
    ));

    // Allowed: taken back.
    let mut h = hunt();
    policy(
        &mut h,
        &[
            (BotFeature::Combat, BotRule::Allow),
            (BotFeature::CombatUnattended, BotRule::Allow),
            (BotFeature::Loot, BotRule::Allow),
        ],
        &[],
    );
    h.run_for(20.0);
    h.die("Drudge Skulker");
    h.run_for(120.0);
    assert!(has(
        &h,
        "Corpse recovery: Took 3 items back from the corpse."
    ));
}

#[test]
fn the_corpse_is_left_as_set_and_when_it_is_not_found() {
    let mut h = hunt_with(AwaySettings {
        corpse: false,
        ..AwaySettings::default()
    });
    h.run_for(20.0);
    h.die("Drudge Skulker");
    h.run_for(120.0);
    assert!(has(&h, "Corpse recovery: Skipped by the current settings."));
    assert!(!h
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Take { .. })));

    let mut h = hunt();
    h.run_for(20.0);
    h.die("Drudge Skulker");
    h.corpse = None;
    h.run_for(120.0);
    assert!(has(
        &h,
        "Corpse recovery: No corpse was found at the location of death. Recovery skipped."
    ));
    assert_eq!(h.away.recovering(), Recovering::Hunting);
}

#[test]
fn three_deaths_in_an_hour_end_the_run_and_a_fourth_outside_the_hour_does_not() {
    let mut h = hunt();
    let die_at = |h: &mut Hunt, minute: f64| {
        let now = h.fight.clock.now().as_secs_f64() / 60.0;
        h.run_for((minute - now) * 60.0);
        h.die("Drudge Skulker");
        h.run_for(1.0);
    };
    die_at(&mut h, 1.0);
    die_at(&mut h, 30.0);
    die_at(&mut h, 70.0);
    h.run_for(60.0);
    assert!(
        matches!(h.fight.engine.phase(), Phase::Running),
        "deaths at 1, 30 and 70 minutes: two within any hour"
    );
    assert_eq!(h.away.deaths(), 3);
    die_at(&mut h, 80.0);
    let said =
        "Automation stopped because you died 3 times within an hour (Stop Macro After Deaths).";
    assert_eq!(h.fight.engine.phase(), Phase::Stopped(said.into()));
    assert!(h.fight.world.told.contains(&said.to_owned()));
    // The clean ending: everything off, nothing moves or casts, peace.
    assert!(!h.fight.engine.any_on());
    assert!(h.fight.world.calls.contains(&"halt"));
    assert!(h.fight.world.calls.contains(&"peace"));
    let n = h.commands().len();
    h.run_for(30.0);
    assert_eq!(h.commands().len(), n, "nothing more is sent");
}

/// Each hard stop with its own line, the clean ending after it, and the tally written as it
/// ends.
#[test]
fn every_hard_stop_ends_the_unattended_run_with_its_reason() {
    type Cause = fn(&mut Hunt);
    let cases: [(&str, Cause, &str); 7] = [
        (
            "the player's limit",
            |h| {
                h.fight.engine.set_limits(Limits {
                    session: Some(Duration::from_secs(2 * 3600)),
                    ..Limits::default()
                });
            },
            "Automation stopped because it reached your limit of 2 hours (Stop Macro After Hours).",
        ),
        (
            "the server's limit",
            |h| {
                let mut p = WorldPolicy::unpublished();
                p.bots.max_session_hours = 1;
                h.fight.world.policy = p;
            },
            "Automation stopped because this server allows it for at most 1 hour at a time.",
        ),
        (
            "pack full",
            |h| {
                h.fight.world.policy = WorldPolicy::unpublished();
                h.fight.engine.set_limits(Limits {
                    pack_full_stops: true,
                    ..Limits::default()
                });
                let _ = h.switch(BotFeature::Loot, true);
                h.fight.world.obs.pack_full = true;
            },
            "Automation stopped because your pack is full and Auto-Sell is off or not allowed here.",
        ),
        (
            "components",
            |h| h.fight.world.obs.components_out = true,
            "Automation stopped because you ran out of spell components.",
        ),
        (
            "lag",
            |h| h.fight.world.obs.lagging_for = Duration::from_secs(61),
            "Automation stopped because the game lagged for a minute.",
        ),
        (
            "disconnect",
            |h| h.fight.world.obs.connected = false,
            "Automation stopped because you were disconnected.",
        ),
        (
            "deaths",
            |h| {
                for _ in 0..3 {
                    h.die("Drudge Skulker");
                    h.run_for(1.5);
                }
            },
            "Automation stopped because you died 3 times within an hour (Stop Macro After Deaths).",
        ),
    ];
    for (what, cause, said) in cases {
        let mut h = hunt();
        h.run_for(30.0);
        cause(&mut h);
        h.run_for(if what.contains("limit") {
            2.2 * 3600.0
        } else {
            3.0
        });
        assert_eq!(
            h.fight.engine.phase(),
            Phase::Stopped(said.into()),
            "{what}: {:#?}",
            &h.log()[h.log().len().saturating_sub(8)..]
        );
        assert!(h.fight.world.told.contains(&said.to_owned()), "{what}");
        assert!(h.fight.world.calls.contains(&"peace"), "{what}");
        assert!(h.fight.world.calls.contains(&"halt"), "{what}");
        assert!(
            !h.fight.engine.is_on(BotFeature::CombatUnattended),
            "{what}"
        );
        let log = h.log();
        let stop = position_of(&h, said);
        assert!(
            log[stop..]
                .iter()
                .any(|l| l.starts_with("Keep Hunting While I Am Away: So far: ")),
            "{what}: the last tally follows the stop"
        );
        let record = h.fight.engine.log().crash_record();
        assert_eq!(record.stop.as_ref().map(|l| l.text.as_str()), Some(said));
        assert!(!record.decisions.is_empty(), "{what}");
    }
}

#[test]
fn the_clean_ending_logs_out_after_the_set_time_or_stays() {
    for log_out in [Some(Duration::from_secs(300)), None] {
        let mut h = hunt();
        h.fight.engine.set_limits(Limits {
            session: Some(Duration::from_secs(600)),
            log_out_after: log_out,
            ..Limits::default()
        });
        h.run_for(601.0);
        assert!(matches!(h.fight.engine.phase(), Phase::Stopped(_)));
        h.run_for(290.0);
        assert!(!h.fight.world.calls.contains(&"log_out"), "not yet");
        h.run_for(20.0);
        assert_eq!(
            h.fight.world.calls.contains(&"log_out"),
            log_out.is_some(),
            "{log_out:?}"
        );
        assert_eq!(
            has(&h, "Logged out after the stop, as set."),
            log_out.is_some()
        );
        h.run_for(600.0);
        assert!(
            h.fight
                .world
                .calls
                .iter()
                .filter(|c| **c == "log_out")
                .count()
                <= 1
        );
    }
    // Any input before the time keeps the character in the world.
    let mut h = hunt();
    h.fight.engine.set_limits(Limits {
        session: Some(Duration::from_secs(600)),
        log_out_after: Some(Duration::from_secs(300)),
        ..Limits::default()
    });
    h.run_for(700.0);
    h.fight.engine.note_input(InputKind::Other);
    h.run_for(600.0);
    assert!(!h.fight.world.calls.contains(&"log_out"));
}

#[test]
fn unattended_is_refused_by_its_own_rule_while_combat_is_allowed() {
    let mut h = Hunt::new(AwaySettings::default());
    policy(
        &mut h,
        &[
            (BotFeature::Combat, BotRule::Allow),
            (BotFeature::CombatUnattended, BotRule::Deny),
        ],
        &[],
    );
    assert_eq!(
        h.switch(BotFeature::CombatUnattended, true),
        Err("This server blocks Keep Hunting While I Am Away.".into())
    );
    assert!(
        !h.fight.engine.is_on(BotFeature::Combat),
        "nothing turned on"
    );
    assert!(h.switch(BotFeature::Combat, true).is_ok());
    // At the keyboard only, for a feature that runs with nobody there, is no.
    policy(
        &mut h,
        &[
            (BotFeature::Combat, BotRule::Allow),
            (BotFeature::CombatUnattended, BotRule::Attended),
        ],
        &[],
    );
    assert!(h.switch(BotFeature::CombatUnattended, true).is_err());
    // Movement kept to the keyboard refuses it too, with its own line.
    policy(
        &mut h,
        &[
            (BotFeature::Combat, BotRule::Allow),
            (BotFeature::CombatUnattended, BotRule::Allow),
        ],
        &[(AutoDomain::Nav, DomainRule::InteractiveOnly)],
    );
    assert_eq!(
        h.switch(BotFeature::CombatUnattended, true),
        Err("This server requires attended play for automated movement.".into())
    );
    // Allowed outright.
    policy(
        &mut h,
        &[
            (BotFeature::Combat, BotRule::Attended),
            (BotFeature::CombatUnattended, BotRule::Allow),
        ],
        &[],
    );
    assert!(h.switch(BotFeature::CombatUnattended, true).is_ok());
}

#[test]
fn at_the_keyboard_expires_into_unattended() {
    for keep_hunting in [true, false] {
        let mut h = Hunt::new(AwaySettings::default());
        policy(
            &mut h,
            &[
                (BotFeature::Combat, BotRule::Attended),
                (BotFeature::CombatUnattended, BotRule::Allow),
            ],
            &[],
        );
        let f = if keep_hunting {
            BotFeature::CombatUnattended
        } else {
            BotFeature::Combat
        };
        h.switch(f, true).unwrap();
        h.run_for(9.0 * 60.0);
        let at_nine = attacks(&h);
        assert!(at_nine > 0);
        // The ten minutes of `attended` run out.
        h.run_for(3.0 * 60.0);
        let after = attacks(&h);
        h.run_for(60.0);
        if keep_hunting {
            assert!(attacks(&h) > after, "it goes on fighting");
            assert!(has(
                &h,
                "Auto-Combat goes on while you are away because Keep Hunting While I Am Away is on."
            ));
            assert!(!h.fight.engine.status().features.iter().any(|s| s.away));
        } else {
            assert_eq!(attacks(&h), after, "it waits for the player");
            assert!(has(&h, "This server requires attended play. The feature resumes automatically when you return to the keyboard."));
        }
    }
}

#[test]
fn turning_keep_hunting_on_turns_auto_combat_on_and_auto_combat_off_turns_it_off() {
    let mut h = Hunt::new(AwaySettings::default());
    h.switch(BotFeature::CombatUnattended, true).unwrap();
    assert!(h.fight.engine.is_on(BotFeature::Combat));
    let log = h.log();
    let combat = position_of(&h, "Auto-Combat was turned on");
    let away = position_of(&h, "Keep Hunting While I Am Away was turned on.");
    assert!(combat < away, "{log:#?}");
    h.switch(BotFeature::Combat, false).unwrap();
    assert!(!h.fight.engine.is_on(BotFeature::CombatUnattended));
    assert!(!h.fight.engine.is_on(BotFeature::Combat));
    // Keep Hunting off leaves Auto-Combat on.
    h.switch(BotFeature::CombatUnattended, true).unwrap();
    h.switch(BotFeature::CombatUnattended, false).unwrap();
    assert!(h.fight.engine.is_on(BotFeature::Combat));
}

#[test]
fn a_policy_change_mid_run_stops_keep_hunting_and_auto_combat_waits_for_the_player() {
    let mut h = Hunt::new(AwaySettings::default());
    policy(
        &mut h,
        &[
            (BotFeature::Combat, BotRule::Attended),
            (BotFeature::CombatUnattended, BotRule::Allow),
        ],
        &[],
    );
    h.switch(BotFeature::CombatUnattended, true).unwrap();
    h.run_for(12.0 * 60.0);
    policy(
        &mut h,
        &[
            (BotFeature::Combat, BotRule::Attended),
            (BotFeature::CombatUnattended, BotRule::Deny),
        ],
        &[],
    );
    h.run_for(2.0);
    assert!(h.fight.world.told.contains(
        &"This server no longer allows Keep Hunting While I Am Away. It has stopped.".to_owned()
    ));
    assert!(!h.fight.engine.is_on(BotFeature::CombatUnattended));
    assert!(h.fight.engine.is_on(BotFeature::Combat));
    let n = attacks(&h);
    h.run_for(30.0);
    assert_eq!(attacks(&h), n, "Auto-Combat waits for the player now");
}

#[test]
fn the_tally_counts_kills_experience_and_components_every_ten_minutes() {
    let mut h = hunt();
    h.run_for(25.0 * 60.0);
    let tallies: Vec<String> = h
        .log()
        .into_iter()
        .filter(|l| l.starts_with("Keep Hunting While I Am Away: So far: "))
        .collect();
    assert_eq!(tallies.len(), 2, "at 10 and 20 minutes: {tallies:#?}");
    let kills = h.away.kills();
    assert!(kills > 10, "{kills}");
    h.switch(BotFeature::CombatUnattended, false).unwrap();
    h.run(1);
    let last = h
        .log()
        .into_iter()
        .rfind(|l| l.starts_with("Keep Hunting While I Am Away: So far: "))
        .unwrap();
    let xp = u64::from(kills) * h.per_kill;
    assert_eq!(
        last,
        format!(
            "Keep Hunting While I Am Away: So far: {kills} kills, {xp} experience, 0 luminance."
        )
    );
    assert!(
        has(
            &h,
            "Keep Hunting While I Am Away: Components used so far: Hyssops 3, Red Tapers 3."
        ),
        "{:#?}",
        h.log()
    );
    assert!(has(
        &h,
        "Keep Hunting While I Am Away: Hunting around 42.3N 33.5E."
    ));
}

#[test]
fn places_read_as_map_coordinates_or_indoors() {
    assert_eq!(coords(&HERE).as_deref(), Some("42.3N 33.5E"));
    assert_eq!(coords(&LIFESTONE).as_deref(), Some("40.5N 32.8E"));
    let inside = Place {
        cell: 0x0145_0102,
        ..HERE
    };
    assert_eq!(coords(&inside), None);
    assert_eq!(where_words(Some(&inside)), "indoors");
    assert_eq!(where_words(None), "indoors");
    let south_west = Place {
        cell: 0x0101_0001,
        x: 10.0,
        y: 10.0,
        z: 0.0,
    };
    assert_eq!(coords(&south_west).as_deref(), Some("101.1S 101.1W"));
}

/// What a tick costs while Keep Hunting runs: an hour of the scripted hunt at ten ticks a second,
/// with two deaths recovered from, each tick timed.
#[test]
#[ignore = "an instrument: run in release under the quiet lock"]
fn timing_an_unattended_hour() {
    use std::time::Instant;
    let mut h = hunt();
    h.crowd = 8;
    let mut ticks: Vec<Duration> = Vec::with_capacity(36_000);
    for i in 0..36_000_u32 {
        if [9_000, 24_000].contains(&i) {
            h.die("Drudge Skulker");
        }
        let t = Instant::now();
        h.after(0.1);
        ticks.push(t.elapsed());
        h.serve();
    }
    ticks.sort();
    let n = ticks.len();
    let mean = ticks.iter().sum::<Duration>() / u32::try_from(n).unwrap_or(1);
    println!(
        "unattended hour: {n} ticks, mean {:.1} us, p99 {:.1} us, slowest {:.1} us; {} kills, {} deaths, {} lines",
        mean.as_secs_f64() * 1e6,
        ticks[n * 99 / 100].as_secs_f64() * 1e6,
        ticks[n - 1].as_secs_f64() * 1e6,
        h.away.kills(),
        h.away.deaths(),
        h.log().len()
    );
    assert_eq!(h.away.deaths(), 2);
    assert!(h.fight.engine.any_on(), "still hunting at the hour");
}

/// With Auto-Buff resting for a meta after the first buffs, nothing puts them back after a death:
/// the way back waits the buff wait, says so, and goes.
#[test]
fn with_nothing_to_rebuff_the_way_back_waits_the_buff_wait_and_says_so() {
    let mut h = buffed();
    h.run_for(10.0);
    assert_eq!(h.fight.character.effects.len(), 3, "the first buffs are on");
    h.set();
    let e = &mut h.fight.engine;
    e.set_meta(&mut h.fight.world, "Hunt", true).unwrap();
    e.meta_option(&mut h.fight.world, BotFeature::SelfBuff, false)
        .unwrap();
    h.die("Drudge Skulker");
    let journeys = |h: &Hunt| {
        h.commands()
            .iter()
            .filter(|c| matches!(c, Command::Journey(_)))
            .count()
    };
    // Back to life 8 seconds after the death, 5 seconds before anything goes on, then the wait.
    h.run_for(28.0);
    assert_eq!(journeys(&h), 0, "still waiting for buffs: {:#?}", h.log());
    h.run_for(20.0);
    assert_eq!(journeys(&h), 1, "the wait is over");
    assert!(has(
        &h,
        "Death recovery: 0 of 3 buffs restored. Recovery continued without the remaining 3."
    ));
}
