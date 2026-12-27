use pyreal_navigation::{hubs::Hub, PortalSighting, PortalStore, Recall, RecallGem};
use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};

use super::super::{
    recall_set_off, Purpose, Stance, StoreFiles, Travel, TravelAllow, TravelCommand, TravelTarget,
    Trip, Way,
};
use super::*;

const TOWN: Recall = Recall::Hub(Hub::TownNetwork);
const DRIFT: Recall = Recall::Hub(Hub::DriftNetwork);
const BASE: &str = "[REALM] id=0 inst=0 eph=0 name=Base";
const HUB: &str = "[REALM] id=1 inst=0 eph=0 name=Dereth";
const THREAD: &str = "[REALM] id=0 inst=7841 eph=1 name=Base World";

fn at(cell: u32, x: f32, y: f32) -> Position {
    Position::new(
        CellId(cell),
        Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
    )
}

/// A travel on `DreamWeave` with the Town Network gem and both networks' commands.
fn weaver() -> Travel {
    let mut t = Travel::new(StoreFiles::default());
    t.portals = PortalStore::new("DreamWeave");
    t.character.name = String::from("me");
    t.character.recall_gems = vec![RecallGem {
        item: ObjectId(9),
        recall: TOWN,
        name: String::from("Stamped Town Network Gem"),
        wait: 0.0,
    }];
    t.character.recall_commands = pyreal_navigation::hubs::COMMANDS
        .iter()
        .map(|(r, n)| (*r, String::from(*n)))
        .collect();
    t.character.landings = pyreal_navigation::hubs::landings();
    t
}

/// The recalls `t` offers, each with whether by a gem.
fn offered(t: &Travel) -> Vec<Way> {
    t.teleports(TravelAllow::default(), &std::collections::BTreeSet::new())
        .iter()
        .map(|x| (x.recall, x.item.is_some()))
        .collect()
}

/// Teleport from copy to copy: portal space, then out of it.
fn travels(t: &mut Travel) {
    t.copies.frame(true);
    t.copies.frame(false);
    t.copies.frame(true);
}

#[test]
fn the_copy_is_read_from_the_servers_line_alone() {
    assert_eq!(realm_line(BASE), Some((0, false)));
    assert_eq!(realm_line(HUB), Some((1, false)));
    assert_eq!(realm_line(THREAD), Some((0, true)));
    for line in [
        "Mage says, \"[REALM] id=1 inst=0 eph=0 name=x\"",
        "[REALM] inst=0 eph=0 name=id=4",
        "[REALM] id=1 inst=0 eph=12 name=x",
        "[REALM]",
    ] {
        assert_eq!(realm_line(line), None, "{line}");
    }
}

#[test]
fn a_recall_s_landing_is_kept_with_its_copy_whichever_comes_first() {
    for told_first in [true, false] {
        let mut t = weaver();
        assert!(t.told_copy(BASE, 0.0));
        travels(&mut t);
        let hall = at(0x0007_0145, 70.0, -85.0);
        if told_first {
            t.told_copy(HUB, 1.0);
        }
        t.portals.learn_recall("me", DRIFT, &hall, 1);
        t.landed_by(By::Recall(String::from("me"), DRIFT));
        if !told_first {
            t.told_copy(HUB, 1.0);
        }
        let copy = t.portals.recall_landing("me", DRIFT).map(|(_, c)| c);
        assert_eq!(copy, Some(1), "told first: {told_first}");
        assert_eq!(t.copies.copy(), 1);
    }
}

#[test]
fn a_portal_out_of_the_drift_network_is_kept_as_standing_there() {
    let mut t = weaver();
    t.told_copy(HUB, 0.0);
    travels(&mut t);
    let portal = PortalSighting {
        wcid: Some(7),
        name: String::from("Drift Holtburg"),
        position: at(0x0007_0145, 90.0, -80.0),
    };
    t.portals.learn_use(&portal, &at(0xA9B4_0021, 1.0, 1.0), 1);
    t.landed_by(By::Portal(portal));
    assert_eq!(t.portals.portals()[0].copies(), (1, 1));
    t.told_copy(BASE, 2.0);
    assert_eq!(t.portals.portals()[0].copies(), (1, 0));
}

#[test]
fn a_thread_offers_no_way_to_the_networks_and_a_failed_gem_leaves_its_command() {
    let mut t = weaver();
    assert_eq!(offered(&t), [(TOWN, false), (DRIFT, false), (TOWN, true)]);
    t.told_copy(THREAD, 0.0);
    assert!(offered(&t).is_empty());
    assert_eq!(t.copies.copy(), 0);
    t.told_copy(BASE, 0.0);
    t.leave_recall_out((TOWN, true), 60.0);
    assert_eq!(offered(&t), [(TOWN, false), (DRIFT, false)]);
    t.leave_recall_out((TOWN, false), 60.0);
    assert_eq!(offered(&t), [(DRIFT, false)]);
    t.wall += 61.0;
    assert_eq!(offered(&t).len(), 3);
}

/// A journey's gem is used from peace: out of the combat stance first, asked once, and only when
/// the character is no longer busy.
#[test]
fn a_journey_goes_to_peace_before_it_uses_a_gem() {
    let mut t = weaver();
    let here = at(0xA9B4_0021, 1.0, 1.0);
    t.trip = Some(Trip::new(
        1,
        Purpose::Go,
        TravelTarget::Place(here),
        TravelAllow::default(),
        0.0,
        0.0,
    ));
    let stance = |combat, busy| Stance {
        combat,
        busy,
        ..Stance::default()
    };
    let mut out = Vec::new();
    t.stance = stance(true, false);
    t.start_recall(&here, TOWN, Some(ObjectId(9)), &mut out);
    t.ready(&here, &mut out);
    assert!(matches!(out[..], [TravelCommand::ToggleCombat]), "{out:?}");
    out.clear();
    t.stance = stance(false, true);
    t.ready(&here, &mut out);
    assert!(out.is_empty(), "{out:?}");
    t.stance = stance(false, false);
    t.ready(&here, &mut out);
    assert!(
        matches!(out[..], [TravelCommand::Use(ObjectId(9))]),
        "{out:?}"
    );
    out.clear();
    t.start_recall(&here, DRIFT, None, &mut out);
    assert!(matches!(&out[..], [TravelCommand::Chat(line)] if line == "/dn"));
}

#[test]
fn a_hub_gem_and_a_typed_command_are_recalls_the_player_sets_off() {
    use pyreal_client_model::Request as R;
    let gem = |id: ObjectId| (id == ObjectId(9)).then_some(TOWN);
    let set_off = |r: &R| recall_set_off(r, &|_| false, &|_| None, &gem);
    let used = |id| {
        R::UseEvent(pyreal_protocol::items::InventoryUseEvent {
            object: ObjectId(id),
        })
    };
    let typed = |line: &str| {
        R::Talk(pyreal_protocol::comms::CommunicationTalk {
            message: line.into(),
        })
    };
    assert_eq!(set_off(&used(9)), Some(TOWN));
    assert_eq!(set_off(&used(8)), None);
    assert_eq!(set_off(&typed("/dn")), Some(DRIFT));
    assert_eq!(set_off(&typed("/dn now")), None);
    assert_eq!(set_off(&typed("tn")), None);
}

/// With the end-of-retail portals `DreamWeave` has: a long journey starts with the gem, with the
/// command once the gem has failed, and as before with neither.
#[test]
fn a_long_journey_goes_by_the_town_network_by_gem_then_command_then_as_before() {
    use pyreal_navigation::{land_realm, Leg, PortalEdge, PortalWorld, Realm};
    let mut t = weaver();
    let (crag, yaraq) = (at(0x6E5C_0011, 60.0, 10.0), at(0x7D64_0011, 60.0, 10.0));
    let realm = |p: &Position| {
        land_realm(p.cell).or_else(|| u16::try_from(p.cell.0 >> 16).ok().map(Realm::Dungeon))
    };
    let portals: Vec<&PortalEdge> = pyreal_navigation::portal_list(PortalWorld::Eor)
        .iter()
        .collect();
    let plan = |t: &Travel| {
        pyreal_navigation::plan_journey(
            &crag,
            &yaraq,
            &portals,
            &t.teleports(TravelAllow::default(), &std::collections::BTreeSet::new()),
            &realm,
            &pyreal_navigation::JourneyConfig::default(),
        )
        .expect("a journey")
    };
    let first = |j: &pyreal_navigation::Journey| match &j.legs[0] {
        Leg::Teleport { teleport } => Some((teleport.recall, teleport.item.is_some())),
        _ => None,
    };
    let gem = plan(&t);
    assert_eq!(first(&gem), Some((TOWN, true)), "{:?}", gem.legs);
    assert!(matches!(gem.legs[1..], [_, Leg::Portal { .. }, ..]));
    t.leave_recall_out((TOWN, true), 60.0);
    let typed = plan(&t);
    assert_eq!(first(&typed), Some((TOWN, false)));
    t.leave_recall_out((TOWN, false), 60.0);
    let before = plan(&t);
    assert_eq!(first(&before), None);
    assert!(gem.seconds < typed.seconds && typed.seconds < before.seconds);
}
