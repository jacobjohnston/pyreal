//! What a route does at its portal, recall, chat, person and vendor points, and while a point is
//! in another area, as RynthAi's navigation does (its `NavEngineTests` that translate).

use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use crate::character::Stance;
use crate::hunt::{Landblock, Route, RouteKind, Waypoint};
use crate::sample_hunt::{Beat, Portal};
use crate::{Command, Place};

/// A place on the land of another landblock, far from where the tests stand.
const FAR: Place = Place {
    cell: 0xA8B2_0021,
    x: 84.0,
    y: 7.0,
    z: 0.0,
};

fn once(points: Vec<Waypoint>) -> Arc<Route> {
    Arc::new(Route {
        name: "Points".into(),
        kind: RouteKind::Once,
        points,
    })
}

fn route_on(b: &mut Beat, r: Arc<Route>) {
    b.hunt.set_route(Some(r));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoute, true).expect("allowed");
}

fn said(b: &Beat, part: &str) -> usize {
    b.log().iter().filter(|l| l.contains(part)).count()
}

fn used_named(b: &Beat) -> usize {
    b.commands()
        .iter()
        .filter(|c| matches!(c, Command::UseNamed { .. }))
        .count()
}

/// `PortalNpcUseNotSent` and the portal dispatch: no walk to the portal first, a moment's stand,
/// then the nearest object holding the point's name is used however far it stands.
#[test]
fn a_portal_point_stands_still_then_uses_the_portal_holding_its_name_from_afar() {
    let route = once(vec![
        Waypoint::Walk(Beat::off(5.0, 0.0)),
        Waypoint::Portal {
            at: Beat::off(6.0, 0.0),
            name: "the Hills".into(),
            spot: None,
        },
        Waypoint::Walk(FAR.offset(10.0, 0.0)),
    ]);
    let mut b = Beat::new(vec![]);
    b.portals.push(Portal {
        id: 0x7100_0001,
        name: "Portal to the Hills".into(),
        at: Beat::off(60.0, 0.0),
        to: FAR,
    });
    route_on(&mut b, route);
    assert!(b.run_until(30.0, |b| b.here().across(&Beat::off(5.0, 0.0)) < 2.0));
    let came = crate::clock::Clock::now(b.fight.clock.as_ref());
    assert!(b.run_until(5.0, |b| used_named(b) > 0), "{:?}", b.log());
    let stood = crate::clock::Clock::now(b.fight.clock.as_ref()).saturating_sub(came);
    assert!(stood >= Duration::from_millis(600), "stood {stood:?}");
    assert!(
        b.walks()
            .iter()
            .all(|p| p.across(&Beat::off(60.0, 0.0)) > 5.0),
        "no walk to the portal: {:?}",
        b.walks()
    );
    assert!(
        b.run_until(30.0, |b| b.here().across(&FAR.offset(10.0, 0.0)) <= 3.0),
        "{:?}",
        b.log()
    );
    assert_eq!(said(&b, "Went through the Hills."), 1, "{:?}", b.log());
    assert_eq!(used_named(&b), 1, "used once");
}

/// `NavTargetPick`: of two portals of the point's name in sight, the one standing where the point
/// kept its portal is used, not the one nearer the character; with no spot kept, the nearer.
#[test]
fn a_portal_point_uses_the_same_named_portal_at_its_spot() {
    let (near, kept) = (Beat::off(9.0, 0.0), Beat::off(14.0, 0.0));
    for (spot, used) in [(Some(kept), 0x7100_0002), (None, 0x7100_0001)] {
        let route = once(vec![
            Waypoint::Walk(Beat::off(5.0, 0.0)),
            Waypoint::Portal {
                at: Beat::off(6.0, 0.0),
                name: "Portal to the Hills".into(),
                spot,
            },
            Waypoint::Walk(FAR.offset(10.0, 0.0)),
        ]);
        let mut b = Beat::new(vec![]);
        for (id, at) in [(0x7100_0001, near), (0x7100_0002, kept)] {
            b.portals.push(Portal {
                id,
                name: "Portal to the Hills".into(),
                at,
                to: FAR,
            });
        }
        route_on(&mut b, route);
        assert!(
            b.run_until(30.0, |b| b
                .commands()
                .iter()
                .any(|c| matches!(c, Command::Use(_)))),
            "{:?}",
            b.log()
        );
        let first = b
            .commands()
            .iter()
            .find_map(|c| match c {
                Command::Use(id) => Some(*id),
                _ => None,
            })
            .expect("a use");
        assert_eq!(first, used, "spot {spot:?}");
    }
}

/// `RecallTimeoutNear` and `RecallTimeoutFar`: a recall that takes the character nowhere in a
/// minute goes on to a next point near by, and stops the route when the next is far off. The
/// cast goes again as `RecallRetry` says, never while the last is still the server's.
#[test]
fn a_recall_that_never_lands_goes_on_when_the_next_point_is_near_and_stops_when_far() {
    for (next, stops) in [(Beat::off(8.0, 0.0), false), (FAR, true)] {
        let route = once(vec![
            Waypoint::Walk(Beat::off(5.0, 0.0)),
            Waypoint::Recall {
                spell: 1635,
                at: None,
            },
            Waypoint::Walk(next),
        ]);
        let mut b = Beat::new(vec![]);
        b.fight.character.caster = Some(0x5000_5001);
        b.fight.character.stance = crate::character::Stance::Magic;
        let mut fighting = b.fight.handle.settings();
        fighting.peace_when_idle = false;
        b.fight.handle.set_settings(fighting);
        route_on(&mut b, route);
        b.run_for(50.0);
        let casts = b
            .commands()
            .iter()
            .filter(|c| matches!(c, Command::Cast { spell: 1635, .. }))
            .count();
        // The test world refuses a recall it doesn't know at once: cast again a second after
        // each refusal, never sooner.
        assert!((20..=50).contains(&casts), "{casts} casts in 50 s");
        b.run_for(30.0);
        if stops {
            assert!(b.hunt.route_finished(), "{:?}", b.log());
            assert_eq!(said(&b, "so the route stopped"), 1, "{:?}", b.log());
        } else {
            assert!(
                b.run_until(10.0, |b| b.here().across(&next) <= 3.0),
                "{:?}",
                b.log()
            );
        }
    }
}

/// `ChatPoint` and `ChatLoadsRoute`: every line goes as typed, and a line that loads a route,
/// even the one walked, starts it afresh rather than going on to the old next point.
#[test]
fn a_chat_line_goes_as_typed_and_one_that_loads_the_route_starts_it_afresh() {
    let (a, z) = (Beat::off(5.0, 0.0), Beat::off(30.0, 0.0));
    let route = once(vec![
        Waypoint::Walk(a),
        Waypoint::Chat("Hello there".into()),
        Waypoint::Chat("/vt nav load Points".into()),
        Waypoint::Walk(z),
    ]);
    let mut b = Beat::new(vec![]);
    route_on(&mut b, Arc::clone(&route));
    assert!(
        b.run_until(30.0, |b| !b.commanded.is_empty()),
        "{:?}",
        b.log()
    );
    assert_eq!(b.said, ["Hello there"]);
    assert_eq!(b.commanded, ["/vt nav load Points"]);
    // The host carries the line out at once: the same route, loaded again, starts afresh and
    // says its first line again.
    b.hunt.load_route(Arc::new((*route).clone()));
    b.run_for(3.0);
    assert_eq!(b.said, ["Hello there", "Hello there"], "{:?}", b.log());
    assert_eq!(b.commanded.len(), 2);
}

/// `NpcPointUsesTheNpc`, `NpcPointNotFound`: a person is used by name once the point is
/// reached, and the route stays a few seconds for their answer; one not found in 15 seconds is
/// said and passed.
#[test]
fn a_person_is_talked_to_and_one_not_found_is_said_and_passed() {
    for found in [true, false] {
        let next = Beat::off(20.0, 0.0);
        let route = once(vec![
            Waypoint::Npc {
                at: Beat::off(5.0, 0.0),
                name: "Royal Guard".into(),
            },
            Waypoint::Walk(next),
        ]);
        let mut b = Beat::new(vec![]);
        if found {
            b.people.push((
                0x7200_0001,
                "Royal Guard Ostrem".into(),
                Beat::off(6.0, 0.0),
            ));
        }
        route_on(&mut b, route);
        assert!(b.run_until(30.0, |b| used_named(b) > 0), "{:?}", b.log());
        let used = crate::clock::Clock::now(b.fight.clock.as_ref());
        assert!(
            b.run_until(30.0, |b| b.here().across(&next) <= 3.0),
            "{:?}",
            b.log()
        );
        if found {
            assert_eq!(used_named(&b), 1, "used once");
            assert_eq!(said(&b, "wasn't found"), 0);
        } else {
            let waited = crate::clock::Clock::now(b.fight.clock.as_ref()).saturating_sub(used);
            assert!(waited >= Duration::from_secs(13), "looked for {waited:?}");
            assert!(used_named(&b) >= 8, "looked for every 1.5 s");
            assert_eq!(said(&b, "The NPC Royal Guard at point 1 wasn't found"), 1);
        }
    }
}

/// `VendorPointNeverOpens`: a vendor used whose shop never opens is said after 20 seconds, and
/// the route goes on.
#[test]
fn a_vendor_whose_shop_never_opens_is_said_and_passed() {
    let next = Beat::off(20.0, 0.0);
    let route = once(vec![
        Waypoint::Vendor {
            at: Beat::off(5.0, 0.0),
            id: None,
            name: "Shopkeeper".into(),
        },
        Waypoint::Walk(next),
    ]);
    let mut b = Beat::new(vec![]);
    b.people
        .push((0x7200_0002, "Shopkeeper Renald".into(), Beat::off(6.0, 0.0)));
    route_on(&mut b, route);
    assert!(b.run_until(30.0, |b| used_named(b) > 0), "{:?}", b.log());
    b.run_for(18.0);
    assert!(b.here().across(&next) > 3.0, "waits for the shop");
    assert!(
        b.run_until(10.0, |b| b.here().across(&next) <= 3.0),
        "{:?}",
        b.log()
    );
    assert_eq!(
        said(&b, "didn't open their shop in 20 seconds"),
        1,
        "{:?}",
        b.log()
    );
}

/// A vendor no walk gets to is walked to for as long as it takes, as RynthAi's is; and on the land
/// one whose step was saved at another height is reached.
#[test]
fn a_vendor_is_never_passed_over_and_its_steps_height_counts_only_indoors() {
    let next = Beat::off(-20.0, 0.0);
    let shop = |up: f32| {
        let mut at = Beat::off(20.0, 0.0);
        at.z += up;
        once(vec![
            Waypoint::Vendor {
                at,
                id: None,
                name: "Shopkeeper".into(),
            },
            Waypoint::Walk(next),
        ])
    };
    let mut b = Beat::new(vec![]);
    b.stuck.push((Beat::off(20.0, 0.0), 8.0));
    route_on(&mut b, shop(0.0));
    b.run_for(120.0);
    assert!(b.here().across(&next) > 20.0, "{:?}", b.log());
    assert_eq!(said(&b, "could not be reached"), 0);
    let mut b = Beat::new(vec![]);
    b.people.push((
        0x7200_0002,
        "Shopkeeper Renald".into(),
        Beat::off(21.0, 0.0),
    ));
    route_on(&mut b, shop(9.0));
    assert!(b.run_until(30.0, |b| used_named(b) > 0), "{:?}", b.log());
}

/// The land at the tests' landblock, and a dungeon at 0x0285 whose cells stand at
/// [`dungeon`]'s places.
fn blocks(b: &Beat, dungeon_here: bool) {
    b.hunt.learn_block(
        0x0285,
        Some(Landblock {
            dungeon: true,
            flat: true,
            cells: vec![dungeon(30.0), dungeon(60.0)],
        }),
    );
    b.hunt.learn_block(
        0xA9B4,
        Some(Landblock {
            dungeon: dungeon_here,
            flat: false,
            cells: Vec::new(),
        }),
    );
}

fn dungeon(x: f32) -> Place {
    Place {
        cell: 0x0285_0100,
        x,
        y: 20.0,
        z: 0.0,
    }
}

/// `AreaHold` and `AreaRecheck`: held, the point is looked at again every 3 seconds, said once,
/// and the route goes on by itself once the data says it is here.
#[test]
fn a_point_in_another_area_holds_the_route_until_it_matches_again() {
    let route = Arc::new(Route {
        name: "Mine".into(),
        kind: RouteKind::Circular,
        points: vec![Waypoint::Walk(dungeon(30.0)), Waypoint::Walk(dungeon(60.0))],
    });
    let mut b = Beat::new(vec![]);
    blocks(&b, false);
    route_on(&mut b, route);
    b.run_for(12.0);
    assert!(b.walks().is_empty(), "{:?}", b.walks());
    assert_eq!(said(&b, "different area"), 1, "{:?}", b.log());
    // The data answers otherwise now (a read mid-teleport, say): the recheck finds it.
    b.hunt.learn_block(0x0285, Some(Landblock::default()));
    assert!(b.run_until(4.0, |b| !b.walks().is_empty()), "{:?}", b.log());
    assert_eq!(said(&b, "is in your area again"), 1, "{:?}", b.log());
}

/// `AreaGraceWalk`: at the last point before an area change the route walks on through it, 4
/// metres past the way it came, for 6 seconds, then waits.
#[test]
fn at_the_last_point_before_another_area_the_route_walks_on_through_it_then_waits() {
    let route = Arc::new(Route {
        name: "Into the mine".into(),
        kind: RouteKind::Circular,
        points: vec![
            Waypoint::Walk(Beat::off(-20.0, 0.0)),
            Waypoint::Walk(Beat::off(0.0, 0.0)),
            Waypoint::Walk(dungeon(30.0)),
        ],
    });
    let mut b = Beat::new(vec![]);
    blocks(&b, false);
    b.stand(Beat::off(0.5, 0.0));
    route_on(&mut b, route);
    b.hunt.set_next(Some(2));
    b.run_for(1.0);
    let past = Beat::off(4.0, 0.0);
    assert!(
        b.walks().iter().any(|p| p.across(&past) < 0.5),
        "walks on through: {:?}",
        b.walks()
    );
    assert_eq!(said(&b, "different area"), 0, "nothing said yet");
    b.run_for(7.0);
    assert_eq!(said(&b, "different area"), 1, "{:?}", b.log());
    assert_eq!(b.hunt.next_point(), Some(2), "the point is kept");
}

/// `AreaCarryOnRecallHere` and `AreaNoneHereDungeon`: in a dungeon with the route's point
/// outside, the route carries on from the first point ahead that is here, a recall cast here
/// included; with none, it waits and offers the Patrol key.
#[test]
fn in_a_dungeon_the_route_carries_on_from_a_point_here_or_offers_the_patrol() {
    let route = Arc::new(Route {
        name: "Home and out".into(),
        kind: RouteKind::Circular,
        points: vec![
            Waypoint::Recall {
                spell: 4198,
                at: Some(dungeon(30.0)),
            },
            Waypoint::Walk(Beat::off(10.0, 0.0)),
            Waypoint::Walk(Beat::off(20.0, 0.0)),
        ],
    });
    let mut b = Beat::new(vec![]);
    blocks(&b, false);
    b.stand(dungeon(32.0));
    route_on(&mut b, route);
    b.hunt.set_next(Some(2));
    b.run_for(1.0);
    assert_eq!(b.hunt.next_point(), Some(0), "{:?}", b.log());
    assert_eq!(
        said(&b, "point 1 is here (dungeon 0x0285)"),
        1,
        "{:?}",
        b.log()
    );
    assert_eq!(said(&b, "different area"), 0);

    let away = Arc::new(Route {
        name: "Outside".into(),
        kind: RouteKind::Circular,
        points: vec![
            Waypoint::Walk(Beat::off(10.0, 0.0)),
            Waypoint::Walk(Beat::off(20.0, 0.0)),
        ],
    });
    let mut b = Beat::new(vec![]);
    blocks(&b, false);
    b.stand(dungeon(32.0));
    route_on(&mut b, away);
    b.run_for(12.0);
    assert!(b.walks().is_empty(), "{:?}", b.walks());
    assert_eq!(said(&b, "press Patrol to patrol it"), 1, "{:?}", b.log());
    assert!(b.hunt.area_hold_offers_patrol());
}

/// A portal takes whoever walks into it. A route's walk that stops short of its portal, as
/// Navigate's routes do, leaves the portal to the portal point, which goes through and on.
#[test]
fn a_walk_short_of_a_portal_walked_into_leaves_it_to_the_portal_point_which_goes_through() {
    let at = Beat::off(30.0, 0.0);
    let after = FAR.offset(10.0, 0.0);
    let route = once(vec![
        Waypoint::Walk(Beat::off(24.0, 0.0)),
        Waypoint::Portal {
            at,
            name: "Glenden Wood Dungeon".into(),
            spot: None,
        },
        Waypoint::Walk(after),
    ]);
    let mut b = Beat::new(vec![]);
    b.walk_in = true;
    b.portals.push(Portal {
        id: 0x7100_0002,
        name: "Glenden Wood Dungeon".into(),
        at,
        to: FAR,
    });
    route_on(&mut b, route);
    assert!(
        b.run_until(60.0, |b| b.here().across(&after) <= 3.0),
        "{:?}",
        b.log()
    );
    assert_eq!(
        said(&b, "Went through Glenden Wood Dungeon."),
        1,
        "{:?}",
        b.log()
    );
}

/// A walk onto its portal point's portal is taken through before the point uses it: the route
/// counts the portal as used and goes on after it, never using it from the far side.
#[test]
fn a_walk_into_the_next_portal_counts_as_using_it_and_the_route_goes_on_after_it() {
    let at = Beat::off(30.0, 0.0);
    let after = FAR.offset(10.0, 0.0);
    let route = once(vec![
        Waypoint::Walk(at),
        Waypoint::Portal {
            at,
            name: "Glenden Wood Dungeon".into(),
            spot: None,
        },
        Waypoint::Walk(after),
    ]);
    let mut b = Beat::new(vec![]);
    b.walk_in = true;
    b.portals.push(Portal {
        id: 0x7100_0003,
        name: "Glenden Wood Dungeon".into(),
        at,
        to: FAR,
    });
    route_on(&mut b, route);
    assert!(
        b.run_until(60.0, |b| b.here().across(&after) <= 3.0),
        "{:?}",
        b.log()
    );
    assert_eq!(used_named(&b), 0, "{:?}", b.log());
    assert_eq!(
        said(&b, "The walk went into the portal of point 2"),
        1,
        "{:?}",
        b.log()
    );
}

/// Two portals standing right at each other's exits, as Northwest Direlands Portal and Obsidian
/// Rim Portal do, on a server that refuses a portal within 3.5 seconds of the last arrival: how
/// the character comes out.
fn a_chain_of_portals(tunnel: f64) -> Beat {
    let (rim, after) = (FAR.offset(7.0, 0.0), Beat::off(300.0, 0.0));
    let portal = |name: &str, at: Place| Waypoint::Portal {
        at,
        name: name.into(),
        spot: Some(at),
    };
    let route = once(vec![
        portal("Northwest Direlands Portal", Beat::off(6.0, 0.0)),
        portal("Obsidian Rim Portal", rim),
        Waypoint::Walk(after.offset(5.0, 0.0)),
    ]);
    let mut b = Beat::new(vec![]);
    b.tunnel = Some(Duration::from_secs_f64(tunnel));
    for (id, name, at, to) in [
        (
            0x7100_0011,
            "Northwest Direlands Portal",
            Beat::off(6.0, 0.0),
            FAR,
        ),
        (0x7100_0012, "Obsidian Rim Portal", rim, after),
    ] {
        b.portals.push(Portal {
            id,
            name: name.into(),
            at,
            to,
        });
    }
    route_on(&mut b, route);
    b.run_until(45.0, |b| b.here().across(&after.offset(5.0, 0.0)) <= 3.0);
    b
}

/// The journey of 2026-12-22: the tunnel outlasts the stand after a portal, so the next portal
/// was used too soon, refused and never used again.
#[test]
fn a_route_waits_out_the_servers_delay_before_a_portal_at_the_last_ones_exit() {
    let there = Beat::off(305.0, 0.0);
    let b = a_chain_of_portals(6.0);
    assert!(b.here().across(&there) <= 3.0, "{:?}", b.log());
    assert_eq!(b.too_soon, 0, "never used too soon");
    assert_eq!(said(&b, "Went through Obsidian Rim Portal."), 1);
}

/// A route started just after a portal taken by hand doesn't know when the character arrived:
/// refused as too soon, the portal is used again once the delay is over, and that is one refusal.
#[test]
fn a_routes_portal_refused_as_too_soon_is_used_again() {
    let at = Beat::off(6.0, 0.0);
    let route = once(vec![
        Waypoint::Portal {
            at,
            name: "the Hills".into(),
            spot: None,
        },
        Waypoint::Walk(FAR.offset(10.0, 0.0)),
    ]);
    let mut b = Beat::new(vec![]);
    b.portals.push(Portal {
        id: 0x7100_0013,
        name: "Portal to the Hills".into(),
        at,
        to: FAR,
    });
    b.just_arrived();
    route_on(&mut b, route);
    let there = b.run_until(30.0, |b| b.here().across(&FAR.offset(10.0, 0.0)) <= 3.0);
    assert!(there, "{:?}", b.log());
    assert_eq!(b.too_soon, 1);
    let used = |c: &&Command| matches!(c, Command::Use(0x7100_0013));
    assert_eq!(b.commands().iter().filter(used).count(), 2);
}

/// A person a portal point names is talked to once, and the point says it waits for them until its
/// time is up.
#[test]
fn a_person_at_a_portal_point_is_talked_to_once_and_waited_for() {
    const KEEPER: u32 = 0x7100_0031;
    let mut b = Beat::new(vec![]);
    // Out of sight of the fixtures, as a person always is.
    b.portals.push(Portal {
        id: KEEPER,
        name: "The Gate Keeper".into(),
        at: Beat::off(60.0, 0.0),
        to: FAR,
    });
    b.dead_portals.push(KEEPER);
    route_on(
        &mut b,
        once(vec![
            Waypoint::Walk(Beat::off(5.0, 0.0)),
            Waypoint::Portal {
                at: Beat::off(6.0, 0.0),
                name: "The Gate Keeper".into(),
                spot: None,
            },
            Waypoint::Walk(FAR.offset(10.0, 0.0)),
        ]),
    );
    assert!(!b.hunt.waits_for_portal());
    assert!(b.run_until(30.0, |b| used_named(b) == 1), "{:?}", b.log());
    b.run(5);
    assert!(b.hunt.waits_for_portal());
    assert!(
        b.run_until(90.0, |b| b.hunt.route_finished()),
        "{:?}",
        b.log()
    );
    assert_eq!(used_named(&b), 1, "once");
    assert!(!b.hunt.waits_for_portal());
}

/// `PortalUnansweredRetried`: a portal used with no teleport is used again after a step back up
/// the route, twice at most.
#[test]
fn a_portal_that_takes_the_character_nowhere_is_used_again_from_a_step_back_twice_at_most() {
    const PORTAL: u32 = 0x7100_0021;
    let far = FAR.offset(10.0, 0.0);
    let beat = || {
        let mut b = Beat::new(vec![]);
        b.portals.push(Portal {
            id: PORTAL,
            name: "Portal to the Hills".into(),
            at: Beat::off(18.0, 0.0),
            to: FAR,
        });
        b.dead_portals.push(PORTAL);
        route_on(
            &mut b,
            once(vec![
                Waypoint::Walk(Beat::off(8.0, 0.0)),
                Waypoint::Walk(Beat::off(16.0, 0.0)),
                Waypoint::Portal {
                    at: Beat::off(16.0, 0.0),
                    name: "the Hills".into(),
                    spot: None,
                },
                Waypoint::Walk(far),
            ]),
        );
        b
    };
    let uses = |b: &Beat| {
        let used = |c: &&Command| matches!(c, Command::Use(PORTAL));
        b.commands().iter().filter(used).count()
    };
    let mut b = beat();
    assert!(b.run_until(30.0, |b| uses(b) == 1), "{:?}", b.log());
    b.run(60);
    assert_eq!(uses(&b), 1, "it has a moment to answer");
    assert!(b.run_until(10.0, |b| uses(b) == 2), "{:?}", b.log());
    assert!(b.here().across(&Beat::off(8.0, 0.0)) <= 3.0, "stepped back");
    b.run(400);
    assert_eq!(uses(&b), 3, "no more than two steps back");
    // Answered the second time, the route goes through and on.
    let mut b = beat();
    assert!(b.run_until(30.0, |b| uses(b) == 1));
    b.run(10);
    b.dead_portals.clear();
    assert!(
        b.run_until(40.0, |b| b.here().across(&far) <= 3.0),
        "{:?}",
        b.log()
    );
    assert_eq!(uses(&b), 2);
    assert_eq!(said(&b, "Went through the Hills."), 1, "{:?}", b.log());
}

const GEM: &str = "Stamped Town Network Gem";

/// A beat in a fighting stance on a route that uses [`GEM`], which refuses with `refusals` first.
fn with_gem(refusals: &[&str]) -> Beat {
    let mut b = Beat::new(vec![]);
    b.gems.push((
        GEM.into(),
        FAR,
        refusals.iter().map(|r| (*r).to_owned()).collect(),
    ));
    b.fight.character.stance = Stance::Melee;
    let route = once(vec![
        Waypoint::UseItem {
            name: GEM.into(),
            at: None,
        },
        Waypoint::Walk(FAR.offset(10.0, 0.0)),
    ]);
    route_on(&mut b, route);
    b
}

/// An item is used from peace, once, and the route goes on from where it lands.
#[test]
fn an_item_point_goes_to_peace_uses_the_item_once_and_walks_on_from_its_landing() {
    let mut b = with_gem(&[]);
    let after = FAR.offset(10.0, 0.0);
    assert!(
        b.run_until(60.0, |b| b.here().across(&after) <= 3.0),
        "{:?}",
        b.log()
    );
    assert_eq!(b.used_items, [(GEM.to_owned(), Stance::Peace)]);
}

/// A refusal is tried again, a cooldown waited out without counting, and an item that keeps
/// refusing or is not carried stops the route, for Navigate to plan another way.
#[test]
fn an_item_that_is_refused_is_used_again_and_given_up_after_three_tries() {
    let busy = "failed (0x001D)";
    let cooling = "Stamped Town Network Gem is still on cooldown";
    let mut b = with_gem(&[busy, cooling, cooling, cooling, cooling, busy]);
    let after = FAR.offset(10.0, 0.0);
    assert!(
        b.run_until(90.0, |b| b.here().across(&after) <= 3.0),
        "{:?}",
        b.log()
    );
    assert_eq!(b.used_items.len(), 7);

    let mut b = with_gem(&[busy; 9]);
    assert!(b.run_until(30.0, |b| said(b, "did not take you anywhere") > 0));
    assert_eq!(b.used_items.len(), 3, "{:?}", b.log());

    let mut b = with_gem(&[]);
    b.gems.clear();
    assert!(b.run_until(30.0, |b| said(b, "did not take you anywhere") > 0));
    assert_eq!(b.used_items.len(), 1, "{:?}", b.log());
}
