use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

use super::*;
use crate::journey::{land_realm, plan_journey, JourneyConfig, Leg, Realm};
use crate::portals::EdgeSource;
use crate::requirement::Requirement;
use crate::traits::Trait;

/// The outdoor position at map coordinates `ns`, `ew` (south and west negative).
fn map(ns: f32, ew: f32) -> Position {
    let gx = (ew + 101.95) * 240.0;
    let gy = (ns + 101.95) * 240.0;
    let (bx, by) = ((gx / 192.0).floor(), (gy / 192.0).floor());
    let (lx, ly) = (gx - bx * 192.0, gy - by * 192.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cell = ((bx as u32) << 24)
        | ((by as u32) << 16)
        | ((lx / 24.0).floor() as u32 * 8 + (ly / 24.0).floor() as u32 + 1);
    Position::new(
        CellId(cell),
        Frame::new(Vec3::new(lx, ly, 0.0), Quat::IDENTITY),
    )
}

/// A dungeon cell of landblock `block`.
fn dungeon(block: u32, x: f32) -> Position {
    Position::new(
        CellId(block << 16 | 0x0105),
        Frame::new(Vec3::new(x, -20.0, 0.0), Quat::IDENTITY),
    )
}

/// Land cells are outdoors; an interior cell is its landblock's dungeon.
fn realm(p: &Position) -> Option<Realm> {
    land_realm(p.cell).or_else(|| u16::try_from(p.cell.0 >> 16).ok().map(Realm::Dungeon))
}

fn portal(name: &str, from: Position, to: Position) -> PortalEdge {
    PortalEdge {
        source: EdgeSource::Published,
        wcid: None,
        name: name.to_owned(),
        from,
        to: Some(to),
        verified: 0,
        uses: 0,
        failures: 0,
        levels: (None, None),
        retired: None,
        requires: Vec::new(),
        traits: Vec::new(),
    }
}

/// The names of the portals `journey` goes through.
fn portals_of(journey: &crate::journey::Journey) -> Vec<&str> {
    journey
        .legs
        .iter()
        .filter_map(|l| match l {
            Leg::Portal { edge } => Some(edge.name.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn each_servers_list_holds_its_every_portal_with_what_it_asks_and_what_it_is() {
    for (world, count) in [
        (PortalWorld::Launch, 643),
        (PortalWorld::Infiltration, 3240),
        (PortalWorld::Eor, 5061),
        (PortalWorld::Ac1999, 647),
    ] {
        let list = portal_list(world);
        assert_eq!(list.len(), count, "{world:?}");
        assert!(list
            .iter()
            .all(|e| e.source == EdgeSource::Hint && e.to.is_some()));
        let with = |f: &dyn Fn(&PortalEdge) -> bool| list.iter().filter(|e| f(e)).count();
        let stands = with(&|e| {
            e.traits
                .iter()
                .any(|t| matches!(t, Trait::StandsAmongMonsters { .. }))
        });
        let leads = with(&|e| {
            e.traits
                .iter()
                .any(|t| matches!(t, Trait::LeadsAmongMonsters { .. }))
        });
        assert!(
            stands > count / 4 && leads > count / 10,
            "{world:?}: {stands} {leads}"
        );
    }
    let eor = portal_list(PortalWorld::Eor);
    let quests = eor
        .iter()
        .filter(|e| {
            e.requires
                .iter()
                .any(|r| matches!(r, Requirement::Quest(_)))
        })
        .count();
    let hidden = eor
        .iter()
        .filter(|e| e.traits.contains(&Trait::Hidden))
        .count();
    assert!(quests > 300 && hidden > 500, "{quests} {hidden}");
    // The settlement portal near Arwic asks nothing and is nothing more; the Town Network's hub
    // holds no monsters.
    let far_claw = eor
        .iter()
        .find(|e| e.name == "Far Claw Villas Portal")
        .expect("Far Claw Villas Portal");
    assert!(far_claw.requires.is_empty() && far_claw.traits.is_empty());
    assert!(eor
        .iter()
        .filter(|e| e.name == "Portal to Town Network")
        .all(|e| e.traits.is_empty()));
    assert_eq!(PortalWorld::of(EraId::Launch, true), PortalWorld::Ac1999);
    assert_eq!(
        PortalWorld::of(EraId::Infiltration, false),
        PortalWorld::Infiltration
    );
}

#[test]
fn each_worlds_senders_are_people_with_one_place_they_send_to() {
    for (world, count) in [
        (PortalWorld::Launch, 0),
        (PortalWorld::Infiltration, 56),
        (PortalWorld::Eor, 142),
        (PortalWorld::Ac1999, 0),
    ] {
        let list = sender_list(world);
        assert_eq!(list.len(), count, "{world:?}");
        assert!(list.iter().all(|e| e.source == EdgeSource::Hint
            && e.to.is_some()
            && e.is_sender()
            && e.traits.contains(&Trait::NoRecall)));
    }
    // Aun Firanauri sends any character up onto the small plateau of Timaru, in both eras.
    for world in [PortalWorld::Infiltration, PortalWorld::Eor] {
        let gate_keeper = sender_list(world)
            .iter()
            .find(|e| e.wcid == Some(11_406))
            .expect("Aun Firanauri the Gate Keeper");
        assert_eq!(gate_keeper.name, "Aun Firanauri the Gate Keeper");
        assert_eq!(gate_keeper.from.cell, CellId(0x1DB6_001E));
        assert_eq!(gate_keeper.to.map(|t| t.cell), Some(CellId(0x1DB6_0025)));
        assert!(gate_keeper.requires.is_empty() && gate_keeper.levels == (None, None));
    }
    let eor = sender_list(PortalWorld::Eor);
    let asks = |f: fn(&Requirement) -> bool| {
        let asking = eor.iter().filter(|e| e.requires.iter().any(f));
        asking.count()
    };
    assert!(asks(|r| matches!(r, Requirement::Quest(_))) > 50);
    assert!(asks(|r| matches!(r, Requirement::Test(_))) > 10);
}

#[test]
fn from_arwic_the_way_to_far_claw_villas_goes_through_its_settlement_portal() {
    // Arwic, and the waypoint the developer's Navigate walked to on a world that publishes no
    // portal table: just south of Far Claw Villas.
    let (arwic, villas) = (map(33.6, 56.2), map(51.8, 59.8));
    let config = JourneyConfig::default();
    let walk = plan_journey(&arwic, &villas, &[], &[], &realm, &config).expect("a walk");
    assert!(walk.legs.iter().all(|l| matches!(l, Leg::Walk { .. })));
    let edges: Vec<&PortalEdge> = portal_list(PortalWorld::Eor)
        .iter()
        .filter(|e| e.admits(Some(60)) && !e.shut())
        .collect();
    let journey = plan_journey(&arwic, &villas, &edges, &[], &realm, &config).expect("a journey");
    assert_eq!(
        portals_of(&journey),
        ["Far Claw Villas Portal"],
        "{journey:?}"
    );
    assert!(
        journey.seconds * 2.0 < walk.seconds,
        "{} s against {} s on foot",
        journey.seconds,
        walk.seconds
    );
}

#[test]
fn the_resonant_portal_takes_a_level_50_character_up_onto_the_crystalline_crag() {
    // It sends by a spell its use casts once the character's level passes, and carries no
    // destination of its own.
    let resonant = portal_list(PortalWorld::Eor)
        .iter()
        .find(|e| e.name == "Resonant Portal")
        .expect("the Resonant Portal");
    assert_eq!(resonant.from.cell, CellId(0x316D_002A));
    assert_eq!(resonant.to.map(|t| t.cell), Some(CellId(0x316D_003A)));
    assert!(resonant.admits(Some(50)) && !resonant.admits(Some(49)));
    // The plateau stands apart from the land below, as the cliffs make it.
    let crag = |p: &Position| {
        let gx = f32::from(u8::try_from(p.cell.0 >> 24).unwrap_or(0)) * 192.0 + p.frame.origin.x;
        let gy =
            f32::from(u8::try_from(p.cell.0 >> 16 & 0xFF).unwrap_or(0)) * 192.0 + p.frame.origin.y;
        let (ew, ns) = (gx / 240.0 - 101.95, gy / 240.0 - 101.95);
        land_realm(p.cell).is_some() && (-62.1..-60.5).contains(&ew) && (-17.5..-14.0).contains(&ns)
    };
    let split = |p: &Position| {
        if crag(p) {
            Some(Realm::Part(CellId(0x316D_003A)))
        } else {
            realm(p)
        }
    };
    let (foot, crystalline) = (map(-14.5, -62.5), map(-17.0, -61.2));
    let config = JourneyConfig::default();
    let way = |level: i32| {
        let edges: Vec<&PortalEdge> = portal_list(PortalWorld::Eor)
            .iter()
            .filter(|e| e.admits(Some(level)) && !e.shut())
            .collect();
        plan_journey(&foot, &crystalline, &edges, &[], &split, &config)
    };
    let up = way(50).expect("a way up");
    assert_eq!(portals_of(&up), ["Resonant Portal"], "{up:?}");
    assert!(way(49).is_none_or(|j| !portals_of(&j).contains(&"Resonant Portal")));
}

#[test]
fn a_portal_asking_a_quest_is_taken_only_where_nothing_else_leads_on() {
    let config = JourneyConfig::default();
    let (here, there) = (map(30.0, 50.0), map(40.0, 50.0));
    let mut shortcut = portal("Shortcut", map(30.1, 50.0), map(39.9, 50.0));
    shortcut.requires = vec![Requirement::Quest("Shortcut".into())];
    let plan = |p: &PortalEdge, to: &Position| {
        plan_journey(&here, to, &[p], &[], &realm, &config).expect("a journey")
    };
    let walked = plan(&shortcut, &there);
    assert!(portals_of(&walked).is_empty(), "{walked:?}");
    // Into a dungeon that only it leads to, it is taken, and its weight is not in the seconds.
    let mut only = portal("Only Way", map(30.1, 50.0), dungeon(0x0106, 10.0));
    only.requires.clone_from(&shortcut.requires);
    let inside = plan(&only, &dungeon(0x0106, 20.0));
    assert_eq!(portals_of(&inside), ["Only Way"]);
    assert!(inside.seconds < 1000.0, "{}", inside.seconds);
    // Hidden is kept off the same way.
    shortcut.requires.clear();
    assert_eq!(portals_of(&plan(&shortcut, &there)), ["Shortcut"]);
    shortcut.traits = vec![Trait::Hidden];
    assert!(portals_of(&plan(&shortcut, &there)).is_empty());
    // And one a spawner makes, which may not be standing.
    shortcut.traits = vec![Trait::Spawned];
    assert!(portals_of(&plan(&shortcut, &there)).is_empty());
}

#[test]
fn a_portal_is_left_out_for_the_status_it_turns_away_and_free_to_the_others() {
    use crate::requirement::PkStatus;
    let (here, there) = (map(30.0, 50.0), map(40.0, 50.0));
    let mut shortcut = portal("Shortcut", map(30.1, 50.0), map(39.9, 50.0));
    let mut store = crate::portals::PortalStore::new("W");
    let routes = |store: &crate::portals::PortalStore, pk: Option<PkStatus>| {
        let config = JourneyConfig {
            pk,
            ..JourneyConfig::default()
        };
        let edges = store.routable_for(None, pk);
        let journey = plan_journey(&here, &there, &edges, &[], &realm, &config).expect("a way");
        portals_of(&journey)
            .iter()
            .map(|n| (*n).to_owned())
            .collect::<Vec<_>>()
    };
    let took = |store: &crate::portals::PortalStore, pk| !routes(store, pk).is_empty();
    shortcut.requires = vec![Requirement::NoNpk];
    store.merge([shortcut.clone()]);
    assert!(!took(&store, Some(PkStatus::Npk)), "turned away");
    assert!(
        took(&store, Some(PkStatus::Pk)),
        "a player killer goes freely"
    );
    assert!(took(&store, Some(PkStatus::PkLite)));
    assert!(
        !took(&store, None),
        "kept off while the status is not known"
    );
    shortcut.requires = vec![Requirement::NoPk, Requirement::NoPkLite];
    store.merge([shortcut]);
    assert!(!took(&store, Some(PkStatus::Pk)));
    assert!(!took(&store, Some(PkStatus::PkLite)));
    assert!(took(&store, Some(PkStatus::Npk)));
    assert!(took(&store, None));
}

#[test]
fn a_dungeon_with_monsters_is_gone_through_only_from_or_to_it() {
    let config = JourneyConfig::default();
    let (here, there) = (map(30.0, 50.0), map(40.0, 50.0));
    let monsters = |stands: bool| {
        let (low, high) = (10, 30);
        if stands {
            Trait::StandsAmongMonsters { low, high }
        } else {
            Trait::LeadsAmongMonsters { low, high }
        }
    };
    let mut into = portal("Into the Warren", map(30.1, 50.0), dungeon(0x0106, 10.0));
    let mut out = portal("Out of the Warren", dungeon(0x0106, 12.0), map(39.9, 50.0));
    let plan = |a: &PortalEdge, b: &PortalEdge, from: &Position, to: &Position| {
        plan_journey(from, to, &[a, b], &[], &realm, &config).expect("a journey")
    };
    assert_eq!(
        portals_of(&plan(&into, &out, &here, &there)),
        ["Into the Warren", "Out of the Warren"],
        "without monsters the warren is the short way"
    );
    into.traits = vec![monsters(false)];
    out.traits = vec![monsters(true)];
    assert!(portals_of(&plan(&into, &out, &here, &there)).is_empty());
    // Going there, or starting there, it is used.
    assert_eq!(
        portals_of(&plan(&into, &out, &here, &dungeon(0x0106, 40.0))),
        ["Into the Warren"]
    );
    assert_eq!(
        portals_of(&plan(&into, &out, &dungeon(0x0106, 40.0), &there)),
        ["Out of the Warren"]
    );
}
