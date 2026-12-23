//! Hunting an area outdoors as RynthAi's outdoor hunt goes: a walk that ends short of where it
//! went is not sent again and again, the area is where the character stands each time the hunt
//! goes on, and only what Auto-Combat would fight is walked to, its rule's priority first.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use crate::combat::{CombatSettings, MonsterRule, MonsterRules};
use crate::hunt::{Area, HuntPick, HuntSettings};
use crate::sample_combat::HERE;
use crate::sample_hunt::Beat;
use crate::Place;

/// The most walks in a row sent to one place.
fn most_in_a_row(walks: &[Place]) -> usize {
    let mut most = 0;
    let mut run = 0;
    for (i, w) in walks.iter().enumerate() {
        run = if i > 0 && walks[i - 1] == *w {
            run + 1
        } else {
            1
        };
        most = most.max(run);
    }
    most
}

/// How many different places were walked to.
fn places_walked(walks: &[Place]) -> usize {
    let mut seen: Vec<Place> = Vec::new();
    for w in walks {
        if !seen.iter().any(|s| s.across(w) < 1.0) {
            seen.push(*w);
        }
    }
    seen.len()
}

fn area_here(b: &Beat, radius: f32) {
    b.hunt.set_area(Area {
        centre: Some(HERE),
        radius,
    });
}

/// The case of 2026-12-05 (43.8N 55.0E): on rising ground each roaming place stood at
/// the height of the area's middle, so the walk there arrived across the ground but never "within
/// 3 metres of its height", and the same walk was sent again every frame or two.
#[test]
fn roaming_on_a_slope_arrives_at_each_place_and_never_walks_to_it_over_and_over() {
    let mut b = Beat::new(vec![]);
    b.slope = 0.3;
    area_here(&b, 60.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(120.0);
    let walks = b.walks();
    assert!(
        most_in_a_row(&walks) <= 2,
        "one place walked to {} times in a row, {} walks in all",
        most_in_a_row(&walks),
        walks.len()
    );
    assert!(
        places_walked(&walks) >= 6,
        "it roamed only {} places",
        places_walked(&walks)
    );
}

/// The travel arrives as near as a body can stand to a goal in water or a rock: the place is
/// given up at once and another chosen, as RynthAi leaves out a square its walk stopped short of.
#[test]
fn a_roaming_place_the_walk_stops_short_of_is_given_up_and_another_chosen() {
    let mut b = Beat::new(vec![]);
    // A lake over the whole north of the area.
    b.short.push((Beat::off(0.0, 60.0), 50.0));
    area_here(&b, 60.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(180.0);
    let walks = b.walks();
    assert!(
        most_in_a_row(&walks) <= 2,
        "one place walked to {} times in a row, {} walks in all",
        most_in_a_row(&walks),
        walks.len()
    );
    assert!(
        places_walked(&walks) >= 8,
        "it roamed only {} places",
        places_walked(&walks)
    );
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("A roaming place could not be got to")),
        "{:?}",
        b.log()
    );
}

/// A place at the water's edge: a walk that stops three meters from it counts as there, so the
/// hunt goes on to the next place.
#[test]
fn a_roaming_place_the_walk_stops_just_short_of_is_not_walked_to_without_end() {
    let mut b = Beat::new(vec![]);
    area_here(&b, 60.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    for _ in 0..1800 {
        b.run_for(0.1);
        if let Some(to) = b.walks().last().copied() {
            if b.short.iter().all(|(c, _)| c.across(&to) > 0.1) {
                b.short.push((to, 3.0));
            }
        }
    }
    let walks = b.walks();
    assert!(
        most_in_a_row(&walks) <= 2,
        "one place walked to {} times in a row, {} walks in all",
        most_in_a_row(&walks),
        walks.len()
    );
    assert!(places_walked(&walks) >= 6, "{}", places_walked(&walks));
}

/// A monster across water: the walk to it ends at the shore, out of Auto-Combat's reach. It is
/// left alone a while, not walked to again and again.
#[test]
fn a_monster_the_walk_stops_short_of_is_left_alone_not_walked_to_again_and_again() {
    let across = Beat::at(0x8000_0051, "Drudge Skulker", Beat::off(0.0, 50.0));
    let mut b = Beat::new(vec![across]);
    b.short.push((Beat::off(0.0, 50.0), 30.0));
    area_here(&b, 60.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(30.0);
    let to_it = b
        .walks()
        .iter()
        .filter(|w| w.across(&Beat::off(0.0, 50.0)) < 1.0)
        .count();
    assert!(to_it <= 2, "walked to it {to_it} times");
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Leaving the Drudge Skulker alone for two minutes")),
        "{:?}",
        b.log()
    );
}

/// RynthAi's hunt starts where the character stands each time it is started. Turned off, walked
/// far off and turned on again, the hunt is round the new place: it neither walks back to the old
/// one nor keeps Auto-Combat to it.
#[test]
fn turned_on_again_elsewhere_the_hunt_is_round_where_the_character_stands_now() {
    let there = Beat::off(150.0, 0.0);
    let near_there = Beat::at(0x8000_0061, "Drudge Skulker", Beat::off(165.0, 0.0));
    let mut b = Beat::new(vec![near_there]);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(5.0);
    b.switch(BotFeature::CombatRoam, false).expect("allowed");
    // The walk under way runs out.
    b.run_for(30.0);
    b.stand(there);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(60.0);
    assert_eq!(
        b.hunt.area().centre.map(|c| c.across(&there) < 0.1),
        Some(true),
        "{:?}",
        b.hunt.area()
    );
    let far = b
        .trail
        .iter()
        .rev()
        .take(55)
        .map(|p| p.across(&there))
        .fold(0.0_f32, f32::max);
    assert!(
        far <= 60.0,
        "it went {far} metres from where it was turned on"
    );
    assert!(
        b.fight.struck().contains(&0x8000_0061),
        "the monster by the new place was fought: {:?}",
        b.log()
    );
}

/// The hunt walks only to what Auto-Combat would fight: a monster whose rule leaves it alone
/// is not walked to (RynthAi's hunt takes its monsters from combat's own list).
#[test]
fn a_monster_its_rule_leaves_alone_is_not_walked_to() {
    let left = Beat::at(0x8000_0071, "Mite Scion", Beat::off(-35.0, 0.0));
    let mut b = Beat::with(
        CombatSettings {
            rules: MonsterRules::new(vec![MonsterRule {
                name: "Mite Scion".into(),
                priority: -1,
                ..MonsterRule::default()
            }]),
            ..crate::sample_combat::settings()
        },
        HuntSettings::default(),
        vec![left],
    );
    area_here(&b, 60.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(30.0);
    assert!(
        !b.log()
            .iter()
            .any(|l| l.contains("walking to the Mite Scion")),
        "{:?}",
        b.log()
    );
}

/// As RynthAi's: a monster of a higher priority is gone for first, nearest among equals.
#[test]
fn an_outdoor_hunt_goes_for_the_higher_priority_first() {
    let near = Beat::at(0x8000_0081, "Drudge Skulker", Beat::off(-30.0, 0.0));
    let wanted = Beat::at(0x8000_0082, "Drudge Ravener", Beat::off(45.0, 0.0));
    let b = Beat::with(
        CombatSettings {
            rules: MonsterRules::new(vec![MonsterRule {
                name: "Drudge Ravener".into(),
                priority: 5,
                ..MonsterRule::default()
            }]),
            ..crate::sample_combat::settings()
        },
        HuntSettings {
            pick: HuntPick::Nearest,
            ..HuntSettings::default()
        },
        vec![near, wanted],
    );
    let mut b = b;
    area_here(&b, 60.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(b.run_until(30.0, |b| !b.walks().is_empty()));
    let first = b.walks()[0];
    assert!(
        first.across(&Beat::off(45.0, 0.0)) < 1.0,
        "the first walk is to the Drudge Ravener: {first:?}"
    );
}

/// The case of 09:41 on 2026-12-05: Hunting an area came on with the login, in portal space. The
/// middle is where the character lands, not where it stood before.
#[test]
fn turned_on_in_portal_space_the_hunt_is_round_where_the_character_lands() {
    let mut b = Beat::new(vec![]);
    b.fight.world.obs.portal_space = true;
    b.stand(Beat::off(-150.0, 0.0));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(2.0);
    b.fight.world.obs.portal_space = false;
    b.stand(HERE);
    b.run_for(20.0);
    assert_eq!(
        b.hunt.area().centre.map(|c| c.across(&HERE) < 0.1),
        Some(true),
        "{:?}",
        b.hunt.area()
    );
}

/// As RynthAi's Hunt Radius: the area leashes the hunt's walks, not Auto-Combat. Taken past the
/// edge, a monster beside the character is fought at once, not passed over as outside the area
/// until it strikes (09:43 on 2026-12-05).
#[test]
fn a_monster_beside_the_character_past_the_areas_edge_is_fought() {
    let beside = Beat::at(0x8000_0091, "Olthoi Eviscerator", Beat::off(83.0, 0.0));
    let mut b = Beat::new(vec![beside]);
    area_here(&b, 60.0);
    b.stand(Beat::off(80.0, 0.0));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.switch(BotFeature::Combat, true).ok();
    assert!(
        b.run_until(30.0, |b| b.fight.struck().contains(&0x8000_0091)),
        "{:?}",
        b.log()
    );
}

/// RynthAi's Hunt Range: a monster farther than it is not gone for.
#[test]
fn a_monster_past_the_hunt_range_is_not_walked_to() {
    let far = Beat::at(0x8000_00a1, "Drudge Skulker", Beat::off(50.0, 0.0));
    let mut b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings {
            range: 40.0,
            roam: false,
            ..HuntSettings::default()
        },
        vec![far],
    );
    area_here(&b, 100.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(20.0);
    assert!(b.walks().is_empty(), "{:?}", b.walks());
}

/// RynthAi's Hunt Radius at Anywhere: a monster in range is gone for however far it is from
/// where the hunt began.
#[test]
fn an_area_of_anywhere_goes_for_a_monster_far_from_its_middle() {
    // 110 metres from the middle, 40 from where the character has got to.
    let far = Beat::at(0x8000_00b1, "Drudge Skulker", Beat::off(110.0, 0.0));
    let mut b = Beat::new(vec![far]);
    area_here(&b, 0.0);
    b.stand(Beat::off(70.0, 0.0));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(b.run_until(30.0, |b| !b.walks().is_empty()));
    assert!(
        b.walks()[0].across(&Beat::off(110.0, 0.0)) < 1.0,
        "{:?}",
        b.walks()
    );
    assert_eq!(b.hunt.area().words(), "anywhere from");
}

/// With Hunt Radius at Anywhere, roaming stays within the Hunt Range of the middle.
#[test]
fn roaming_anywhere_stays_within_the_hunt_range_of_the_middle() {
    let mut b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings {
            range: 50.0,
            ..HuntSettings::default()
        },
        vec![],
    );
    area_here(&b, 0.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(120.0);
    let walks = b.walks();
    assert!(places_walked(&walks) >= 4, "{walks:?}");
    assert!(walks.iter().all(|w| w.across(&HERE) <= 50.0), "{walks:?}");
}

/// RynthAi's "Roam when nothing is in range" off: it waits where it is.
#[test]
fn with_roaming_off_it_waits_where_it_is() {
    let mut b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings {
            roam: false,
            ..HuntSettings::default()
        },
        vec![],
    );
    area_here(&b, 60.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(60.0);
    assert!(b.walks().is_empty(), "{:?}", b.walks());
}

/// A new radius set while hunting keeps the middle the hunt took.
#[test]
fn a_new_radius_keeps_the_middle_the_hunt_took() {
    let mut b = Beat::new(vec![]);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(5.0);
    let took = b.hunt.area().centre.expect("a middle");
    b.stand(Beat::off(40.0, 0.0));
    b.hunt.set_area(Area {
        centre: None,
        radius: 100.0,
    });
    b.run_for(2.0);
    assert_eq!(b.hunt.area().centre, Some(took));
}

/// The area the maps draw: none until Hunting an area goes on, where it started while it is on,
/// none with a radius of anywhere or once it is off, and the new start when it goes on elsewhere.
#[test]
fn the_hunt_area_is_where_hunting_started_while_it_is_on() {
    let mut b = Beat::new(vec![]);
    b.run_for(1.0);
    assert_eq!(b.hunt.hunt_area(), None, "not hunting yet");
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(2.0);
    assert_eq!(b.hunt.hunt_area(), Some((HERE, 60.0)));
    // Anywhere has no edge to draw; a radius again draws round the same start.
    b.hunt.set_area(Area {
        centre: None,
        radius: 0.0,
    });
    b.run_for(1.0);
    assert_eq!(b.hunt.hunt_area(), None, "anywhere");
    b.hunt.set_area(Area {
        centre: None,
        radius: 80.0,
    });
    b.run_for(1.0);
    assert_eq!(b.hunt.hunt_area(), Some((HERE, 80.0)));
    b.switch(BotFeature::CombatRoam, false).expect("allowed");
    b.run_for(1.0);
    assert_eq!(b.hunt.hunt_area(), None, "stopped");
    let there = Beat::off(150.0, 0.0);
    b.stand(there);
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(1.0);
    let (centre, radius) = b.hunt.hunt_area().expect("hunting again");
    assert!(centre.across(&there) < 0.1, "{centre:?}");
    assert!((radius - 80.0).abs() < f32::EPSILON);
}

/// A dungeon patrol keeps to the rooms, so it has no area to draw.
#[test]
fn a_dungeon_patrol_has_no_hunt_area() {
    let mut b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings {
            patrol: true,
            ..HuntSettings::default()
        },
        vec![],
    );
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(2.0);
    assert_eq!(b.hunt.hunt_area(), None);
}

/// The developer's call: a teleport the hunt didn't make (a portal storm, a lifestone recall, an
/// admin's) that lands outside the area pauses Hunting an area, saying why, rather than walking
/// back. It goes on once the character is back in the area.
#[test]
fn a_teleport_the_hunt_did_not_make_out_of_the_area_pauses_it_until_the_character_is_back() {
    let mut b = Beat::new(vec![]);
    area_here(&b, 60.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(10.0);
    b.fight.world.obs.portal_space = true;
    b.run_for(2.0);
    let away = Beat::off(1000.0, 0.0);
    b.fight.world.obs.portal_space = false;
    b.stand(away);
    let before = b.walks().len();
    b.run_for(30.0);
    assert_eq!(b.walks().len(), before, "no walk back: {:?}", b.log());
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("A teleport it didn't make moved you 1000 m from the center.")),
        "{:?}",
        b.log()
    );
    // The player walks back themselves.
    b.stand(HERE);
    b.run_for(30.0);
    assert!(b.walks().len() > before, "it roams again: {:?}", b.log());
    assert!(b
        .log()
        .iter()
        .any(|l| l.ends_with("Back in the hunting area. Resuming.")));
}

/// A lag as the hunt walks: the server puts the character back on its own way, outside the area,
/// or on ahead, where its last heading took it while nothing was heard.
#[test]
fn a_character_put_elsewhere_by_the_server_after_a_lag_hunts_on() {
    for silent in [false, true] {
        let mut b = Beat::new(vec![]);
        area_here(&b, 60.0);
        b.switch(BotFeature::Combat, true).expect("allowed");
        b.switch(BotFeature::CombatRoam, true).expect("allowed");
        for m in 0..=18_u8 {
            b.stand(Beat::off(10.0 * f32::from(m), 0.0));
            b.run_for(1.0);
        }
        if silent {
            b.fight.world.obs.lagging_for = Duration::from_secs(10);
            b.run_for(1.0);
            b.fight.world.obs.lagging_for = Duration::ZERO;
        }
        let before = b.walks().len();
        b.stand(Beat::off(if silent { 290.0 } else { 85.0 }, 0.0));
        b.run_for(30.0);
        assert!(b.walks().len() > before, "it hunts on: {:?}", b.log());
        assert!(
            !b.log().iter().any(|l| l.contains("A teleport it didn't")),
            "{:?}",
            b.log()
        );
    }
}

/// The player's own trip from Travel that ends outside the area pauses it the same way.
#[test]
fn the_player_s_trip_from_travel_ending_out_of_the_area_pauses_it() {
    let mut b = Beat::new(vec![]);
    area_here(&b, 60.0);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(10.0);
    b.fight.world.obs.travelling = true;
    b.run_for(5.0);
    b.stand(Beat::off(300.0, 0.0));
    b.run_for(5.0);
    b.fight.world.obs.travelling = false;
    let before = b.walks().len();
    b.run_for(30.0);
    assert_eq!(b.walks().len(), before, "no walk back: {:?}", b.log());
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Your trip from Travel moved you 300 m from the center.")),
        "{:?}",
        b.log()
    );
}
