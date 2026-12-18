use std::collections::BTreeSet;

use pyreal_navigation::{Journey, JourneyConfig, Leg, PortalEdge, PortalStore, PortalWorld};
use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};

use super::*;
use crate::travel::{StoreFiles, TravelAllow};

/// The place at `ns` north and `ew` east on the map, on the ground at `z`.
fn map(ns: f64, ew: f64, z: f32) -> Position {
    let gx = (ew + 101.95) * 240.0;
    let gy = (ns + 101.95) * 240.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (bx, by) = ((gx / 192.0) as u32, (gy / 192.0) as u32);
    #[allow(clippy::cast_possible_truncation)]
    let (lx, ly) = (
        (gx - f64::from(bx) * 192.0) as f32,
        (gy - f64::from(by) * 192.0) as f32,
    );
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cell = 1 + (lx / 24.0) as u32 * 8 + (ly / 24.0) as u32;
    Position::new(
        CellId(bx << 24 | by << 16 | cell),
        Frame::new(Vec3::new(lx, ly, z), Quat::IDENTITY),
    )
}

fn at(cell: u32, x: f32, y: f32, z: f32) -> Position {
    Position::new(CellId(cell), Frame::new(Vec3::new(x, y, z), Quat::IDENTITY))
}

/// A travel on a world whose store holds what the developer's DreamWeave store held on the
/// morning of 2026-12-18: Portal Recall learned at Fort Tethana from a route's last portal the day
/// before, and no lifestone. The character knows Lifestone Recall and Portal Recall.
fn dreamweave() -> Travel {
    let mut t = Travel::new(StoreFiles::default());
    t.portals = PortalStore::new("DreamWeave@play.acdreamweave.com:9000#ethangar");
    t.portals.learn_recall(
        "Ethangar",
        Recall::Spell(PORTAL_RECALL),
        &at(0x2681_001D, 77.7, 108.1, 240.005),
        1_797_532_783,
    );
    t.character.name = String::from("Ethangar");
    t.character.can_cast = true;
    t.character.mana = Some(400);
    t.character.recall_spells = vec![
        (LIFESTONE_RECALL, String::from("Lifestone Recall"), 50),
        (PORTAL_RECALL, String::from("Portal Recall"), 50),
    ];
    t
}

/// Arwic's lifestone, where the developer's lifestone tie is.
fn arwic_lifestone() -> Position {
    map(33.59, 56.79, 30.0)
}

/// The journey from `from` to the developer's waypoint near Arwic (44.2N 62.8E).
fn to_the_waypoint(t: &Travel, from: &Position) -> Option<Journey> {
    journey(t, from, &map(44.2, 62.8, 0.0))
}

/// The journey from `from` to `to`, with the end-of-retail portals the world's server type has
/// and what the travel offers of teleports.
fn journey(t: &Travel, from: &Position, to: &Position) -> Option<Journey> {
    let realm = |p: &Position| {
        pyreal_navigation::land_realm(p.cell).or_else(|| {
            u16::try_from(p.cell.0 >> 16)
                .ok()
                .map(pyreal_navigation::Realm::Dungeon)
        })
    };
    let portals: Vec<&PortalEdge> = pyreal_navigation::portal_list(PortalWorld::Eor)
        .iter()
        .collect();
    pyreal_navigation::plan_journey(
        from,
        to,
        &portals,
        &t.teleports(TravelAllow::default(), &BTreeSet::new()),
        &realm,
        &JourneyConfig::default(),
    )
}

fn first_recall(j: &Journey) -> Option<Recall> {
    match j.legs.first()? {
        Leg::Teleport { teleport } => Some(teleport.recall),
        _ => None,
    }
}

#[test]
fn a_journey_near_arwic_starts_with_the_lifestone_recall_once_the_tie_there_is_learned() {
    let mut t = dreamweave();
    // On the Crystalline Crag, a long way from Arwic.
    let crag = map(-14.6, -62.0, 100.0);
    // As on main: only Portal Recall's landing is known, so the journey starts with it.
    let before = to_the_waypoint(&t, &crag).expect("a journey by Portal Recall");
    assert_eq!(
        first_recall(&before),
        Some(Recall::Spell(PORTAL_RECALL)),
        "{:?}",
        before.legs
    );
    // The player casts Lifestone Tie at Arwic's lifestone, and the server says it took.
    t.spell_cast_at(2644, &TieTarget::Lifestone(arwic_lifestone()), 10.0);
    t.server_errors(&[0x049D], 11.0, "Ethangar");
    let after = to_the_waypoint(&t, &crag).expect("a journey");
    assert_eq!(
        first_recall(&after),
        Some(Recall::Spell(LIFESTONE_RECALL)),
        "{:?}",
        after.legs
    );
    assert!(after.seconds < before.seconds);
}

#[test]
fn a_tie_is_learned_only_on_the_servers_word_that_it_took_and_in_time() {
    let mut t = dreamweave();
    let learned = |t: &Travel| {
        t.portals
            .recall_destination("Ethangar", Recall::Spell(LIFESTONE_RECALL))
    };
    t.spell_cast_at(2644, &TieTarget::Lifestone(arwic_lifestone()), 10.0);
    // It failed.
    t.server_errors(&[0x049B], 11.0, "Ethangar");
    assert_eq!(learned(&t), None);
    // The word came too late.
    t.server_errors(&[0x049D], 10.0 + RecallWatch::ANSWER + 1.0, "Ethangar");
    assert_eq!(learned(&t), None);
    // Lifestone Tie at a portal sets nothing.
    let portal = PortalSighting {
        wcid: Some(1),
        name: String::from("A Portal"),
        position: arwic_lifestone(),
    };
    t.spell_cast_at(2644, &TieTarget::Portal(portal), 20.0);
    t.server_errors(&[0x049D, 0x04A1], 21.0, "Ethangar");
    assert_eq!(learned(&t), None);
    t.spell_cast_at(2644, &TieTarget::Lifestone(arwic_lifestone()), 30.0);
    t.server_errors(&[0x049D], 31.0, "Ethangar");
    assert_eq!(learned(&t), Some(arwic_lifestone()));
}

#[test]
fn a_portal_tie_lands_where_the_store_says_the_portal_sends() {
    let mut t = dreamweave();
    let portal = PortalSighting {
        wcid: Some(43001),
        name: String::from("Fort Tethana Portal"),
        position: at(0x0007_013D, 69.989, -3.562, -0.063),
    };
    let landing = at(0x2681_001D, 77.7, 108.1, 240.005);
    // A portal the store has never seen sends nowhere known: nothing to learn.
    t.spell_cast_at(47, &TieTarget::Portal(portal.clone()), 1.0);
    t.server_errors(&[0x04A1], 2.0, "Ethangar");
    assert_eq!(
        t.portals.recall_destination("Ethangar", Recall::Spell(48)),
        None
    );
    t.portals.learn_use(&portal, &landing, 5);
    t.spell_cast_at(47, &TieTarget::Portal(portal), 3.0);
    t.server_errors(&[0x04A1], 4.0, "Ethangar");
    assert_eq!(
        t.portals.recall_destination("Ethangar", Recall::Spell(48)),
        Some(landing)
    );
}

#[test]
fn a_lifestone_used_teaches_the_lifestone_command_where_the_body_stands_when_it_answers() {
    let mut t = dreamweave();
    let stone = arwic_lifestone();
    let mut body = stone;
    body.frame.origin.x += 2.0;
    t.lifestone_used(stone, 1.0);
    // A line of another kind says nothing.
    t.server_lines(&[0], Some(&body), 1.5, "Ethangar");
    assert_eq!(
        t.portals.recall_destination("Ethangar", Recall::Lifestone),
        None
    );
    t.server_lines(&[MAGIC_LINE], Some(&body), 2.0, "Ethangar");
    assert_eq!(
        t.portals.recall_destination("Ethangar", Recall::Lifestone),
        Some(body)
    );
}

#[test]
fn a_recall_the_player_casts_is_learned_where_it_lands() {
    let mut t = dreamweave();
    let here = map(-14.6, -62.0, 100.0);
    let there = arwic_lifestone();
    t.recall_used(Recall::Spell(LIFESTONE_RECALL), 1.0);
    t.recall_landing(&here, false, 2.0, "Ethangar");
    t.recall_landing(&here, true, 5.0, "Ethangar");
    t.recall_landing(&here, true, 8.0, "Ethangar");
    t.recall_landing(&there, false, 12.0, "Ethangar");
    assert_eq!(
        t.portals
            .recall_destination("Ethangar", Recall::Spell(LIFESTONE_RECALL)),
        Some(there)
    );
    // One whose teleport never came teaches nothing.
    t.recall_used(Recall::Lifestone, 20.0);
    t.recall_landing(&here, false, 20.0 + RecallWatch::WAIT + 1.0, "Ethangar");
    t.recall_landing(&here, true, 60.0, "Ethangar");
    t.recall_landing(&there, false, 64.0, "Ethangar");
    assert_eq!(
        t.portals.recall_destination("Ethangar", Recall::Lifestone),
        None
    );
}

#[test]
fn the_positions_the_server_keeps_are_the_recalls_landings() {
    let mut t = dreamweave();
    let stone = arwic_lifestone();
    let portal = map(-17.0, -61.2, 0.0);
    // Sanctuary, LinkedLifestone, LastPortal, and LastOutsideDeath, which is none.
    t.recall_positions(
        "Ethangar",
        &[
            (4, stone),
            (15, stone),
            (9, portal),
            (14, map(0.0, 0.0, 0.0)),
        ],
    );
    let to = |r| t.portals.recall_destination("Ethangar", r);
    assert_eq!(to(Recall::Lifestone), Some(stone));
    assert_eq!(to(Recall::Spell(LIFESTONE_RECALL)), Some(stone));
    assert_eq!(to(Recall::Spell(PORTAL_RECALL)), Some(portal));
    assert_eq!(t.portals.recalls().len(), 3);
}

#[test]
fn a_recall_is_set_off_by_its_command_its_spell_or_an_item_in_the_pack_that_casts_it() {
    use pyreal_client_model::Request as R;
    use pyreal_protocol::combat::{
        CharacterTeleToLifestone, MagicCastTargetedSpell, MagicCastUntargetedSpell,
    };
    use pyreal_protocol::items::InventoryUseEvent;
    let recall_spell = |s: u32| s == LIFESTONE_RECALL || s == PORTAL_RECALL;
    let gem = ObjectId(0x8000_0001);
    let item_spell = |id: ObjectId| (id == gem).then_some(PORTAL_RECALL);
    let set_off = |r: &R| recall_set_off(r, &recall_spell, &item_spell);
    assert_eq!(
        set_off(&R::TeleToLifestone(CharacterTeleToLifestone)),
        Some(Recall::Lifestone)
    );
    assert_eq!(
        set_off(&R::CastUntargetedSpell(MagicCastUntargetedSpell {
            spell_id: LIFESTONE_RECALL
        })),
        Some(Recall::Spell(LIFESTONE_RECALL))
    );
    assert_eq!(
        set_off(&R::CastUntargetedSpell(MagicCastUntargetedSpell {
            spell_id: 6
        })),
        None
    );
    assert_eq!(
        set_off(&R::CastTargetedSpell(MagicCastTargetedSpell {
            target: gem,
            spell_id: LIFESTONE_RECALL
        })),
        None
    );
    assert_eq!(
        set_off(&R::UseEvent(InventoryUseEvent { object: gem })),
        Some(Recall::Spell(PORTAL_RECALL))
    );
    assert_eq!(
        set_off(&R::UseEvent(InventoryUseEvent {
            object: ObjectId(2)
        })),
        None
    );
}

/// The developer's journey of 2026-12-18 to 46.2S 71.8W, asked again at the Northwest Direlands
/// drop after the server refused the Obsidian Rim Portal: the plan is that portal, 7 metres off,
/// and the walk from where it lets out. Portal Recall lands at the drop, as the store said then.
#[test]
fn a_journey_asked_at_the_northwest_direlands_drop_goes_through_the_obsidian_rim_portal() {
    let mut t = dreamweave();
    let drop = at(0x1286_0003, 10.0, 68.0, 50.005);
    t.portals.learn_recall(
        "Ethangar",
        Recall::Spell(PORTAL_RECALL),
        &drop,
        1_797_618_152,
    );
    let j = journey(&t, &drop, &map(-46.2, -71.8, 0.0)).expect("a journey");
    let [Leg::Walk { to }, Leg::Portal { edge }, Leg::Walk { .. }] = &j.legs[..] else {
        panic!("{:?}", j.legs);
    };
    assert_eq!(edge.name, "Obsidian Rim Portal");
    assert!(
        pyreal_primitives::position::distance(to, &drop) < 10.0,
        "the portal is at hand: {to:?}"
    );
    assert_eq!(edge.to.map(|p| p.cell), Some(CellId(0x2E43_000C)));
}
