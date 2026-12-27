use std::collections::BTreeSet;

use pyreal_navigation::{Journey, JourneyConfig, Leg, PortalEdge, PortalStore, PortalWorld};
use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};

use super::*;
use crate::travel::{StoreFiles, TravelAllow};

/// What a lifestone says as it takes a spirit.
const ATTUNED: &str =
    "You have attuned your spirit to this Lifestone. You will resurrect here after you die.";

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
    t.server_lines(&[(0, "Hail.")], Some(&body), 1.5, "Ethangar");
    assert_eq!(
        t.portals.recall_destination("Ethangar", Recall::Lifestone),
        None
    );
    t.server_lines(&[(MAGIC_LINE, ATTUNED)], Some(&body), 2.0, "Ethangar");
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
    let set_off = |r: &R| recall_set_off(r, &recall_spell, &item_spell, &|_| None);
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

const PRIMARY: Recall = Recall::Spell(48);
const LAST_PORTAL: Recall = Recall::Spell(PORTAL_RECALL);

/// A portal of class `wcid` called `name`, standing at `position`.
fn seen(wcid: u32, name: &str, position: Position) -> PortalSeen {
    PortalSeen {
        id: ObjectId(0x7000_0001),
        no_recall: false,
        sender: false,
        sighting: PortalSighting {
            wcid: Some(wcid),
            name: name.to_owned(),
            position,
        },
    }
}

/// The spells `t` can name a place for, for the developer's character.
fn told(t: &Travel) -> Vec<u32> {
    t.spell_places("Ethangar").into_keys().collect()
}

/// What `spell`'s tooltip has of the place's name.
fn name_of(t: &Travel, spell: u32) -> Option<String> {
    t.spell_places("Ethangar").get(&spell)?.place.name.clone()
}

/// The character teleports from `from` to `to` with nothing asked for, `near` the portal it stood
/// at, from `now`.
fn swept(t: &mut Travel, from: &Position, near: Option<PortalSeen>, to: &Position, now: f64) {
    let frame = |t: &mut Travel, at: &Position, space: bool, now: f64| {
        let stood = t.left_unexplained(at, space, now);
        if let (Some(_), Some(p)) = (stood, near.clone()) {
            t.walked_into(p);
        }
        t.walked_landing(at, space, "Ethangar");
        t.recall_landing(at, space, now, "Ethangar");
    };
    frame(t, from, false, now);
    frame(t, from, true, now + 1.0);
    frame(t, to, true, now + 3.0);
    frame(t, to, false, now + 5.0);
}

#[test]
fn a_tie_is_learned_from_the_words_an_ace_server_says_it_took_with() {
    let mut t = dreamweave();
    let portal = seen(43001, "Portal to Arwic", map(-14.6, -62.0, 100.0));
    t.portals.learn_use(&portal.sighting, &arwic_lifestone(), 5);
    let took = [(MAGIC_LINE, "You have successfully linked with the portal.")];
    // The words alone, or of another kind, say nothing.
    t.server_lines(&took, None, 1.0, "Ethangar");
    t.spell_cast_at(47, &TieTarget::Portal(portal.sighting), 2.0);
    t.server_lines(&[(0, took[0].1)], None, 3.0, "Ethangar");
    let stone = [(
        MAGIC_LINE,
        "You have successfully linked with the life stone.",
    )];
    t.server_lines(&stone, None, 3.0, "Ethangar");
    assert_eq!(name_of(&t, 48), None);
    t.server_lines(&took, None, 4.0, "Ethangar");
    assert_eq!(name_of(&t, 48).as_deref(), Some("Arwic"));
    t.spell_cast_at(2644, &TieTarget::Lifestone(arwic_lifestone()), 10.0);
    t.server_lines(&stone, None, 11.0, "Ethangar");
    assert_eq!(
        t.portals
            .recall_destination("Ethangar", Recall::Spell(LIFESTONE_RECALL)),
        Some(arwic_lifestone())
    );
}

#[test]
fn a_tie_s_words_are_not_a_lifestone_s() {
    let mut t = dreamweave();
    // The lifestone used, then tied to: the tie's words leave the use waiting for its own.
    t.lifestone_used(arwic_lifestone(), 1.0);
    t.server_lines(
        &[(
            MAGIC_LINE,
            "You have successfully linked with the life stone.",
        )],
        Some(&arwic_lifestone()),
        2.0,
        "Ethangar",
    );
    let to = |t: &Travel| t.portals.recall_destination("Ethangar", Recall::Lifestone);
    assert_eq!(to(&t), None);
    let attuned = [(MAGIC_LINE, ATTUNED)];
    t.server_lines(&attuned, Some(&arwic_lifestone()), 3.0, "Ethangar");
    assert_eq!(to(&t), Some(arwic_lifestone()));
}

#[test]
fn only_the_spells_whose_place_is_known_say_one() {
    let mut t = dreamweave();
    assert_eq!(told(&t), [PORTAL_RECALL]);
    assert!(t.spell_places("Tester").is_empty(), "another character");
    // A portal tie serves the tie, the recall and the summoning spells.
    let portal = seen(43001, "Aerlinthe Portal", map(-14.6, -62.0, 100.0));
    t.spell_cast_at(47, &TieTarget::Portal(portal.sighting), 1.0);
    t.server_errors(&[0x04A1], 2.0, "Ethangar");
    assert_eq!(told(&t), [47, 48, 157, 158, 1637, PORTAL_RECALL]);
    let places = t.spell_places("Ethangar");
    let ties: Vec<u32> = places
        .iter()
        .filter(|(_, p)| p.ties)
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(ties, [47]);
    assert_eq!(places[&48].place.to, None, "never been through");
    assert_eq!(
        places[&48].place.portal.as_deref(),
        Some("Aerlinthe Portal")
    );
    // The lifestone last used is Lifestone Sending's.
    t.portals
        .learn_recall("Ethangar", Recall::Lifestone, &arwic_lifestone(), 9);
    assert!(told(&t).contains(&1636));
}

#[test]
fn what_the_tooltips_read_follows_the_store() {
    let mut t = dreamweave();
    assert!(t.told_spell_places().is_empty());
    t.note_spell_places("Ethangar");
    let first = Arc::clone(t.told_spell_places());
    assert!(first.contains_key(&PORTAL_RECALL));
    t.note_spell_places("Ethangar");
    assert!(
        Arc::ptr_eq(&first, t.told_spell_places()),
        "nothing changed"
    );
    t.portals
        .learn_recall("Ethangar", PRIMARY, &arwic_lifestone(), 9);
    t.note_spell_places("Ethangar");
    assert!(t.told_spell_places().contains_key(&48));
    t.note_spell_places("Tester");
    assert!(t.told_spell_places().is_empty(), "another character");
    t.note_spell_places("Ethangar");
    t.end_session();
    assert!(t.told_spell_places().is_empty());
}

#[test]
fn a_recall_refused_for_want_of_a_tie_is_forgotten() {
    let mut t = dreamweave();
    t.portals
        .learn_recall("Ethangar", PRIMARY, &arwic_lifestone(), 9);
    // The refusal of no recall set off, and that of the other kind, change nothing.
    t.server_errors(&[0x04A3], 1.0, "Ethangar");
    t.recall_used(PRIMARY, 2.0);
    t.server_errors(&[0x049E], 3.0, "Ethangar");
    assert!(told(&t).contains(&48));
    t.server_errors(&[0x04A3], 4.0, "Ethangar");
    assert_eq!(told(&t), [PORTAL_RECALL]);
}

#[test]
fn a_recall_that_lands_elsewhere_changes_what_its_spell_says() {
    let mut t = dreamweave();
    let portal = seen(43001, "Portal to Arwic", map(-14.6, -62.0, 100.0));
    t.portals.learn_use(&portal.sighting, &arwic_lifestone(), 5);
    t.spell_cast_at(47, &TieTarget::Portal(portal.sighting), 1.0);
    t.server_errors(&[0x04A1], 2.0, "Ethangar");
    assert_eq!(name_of(&t, 48).as_deref(), Some("Arwic"));
    // Tied again on another client: the recall lands across the world.
    let there = map(20.0, 30.0, 0.0);
    t.recall_used(PRIMARY, 10.0);
    swept(&mut t, &map(-14.6, -62.0, 100.0), None, &there, 11.0);
    let places = t.spell_places("Ethangar");
    assert_eq!(places[&48].place.to, Some(there));
    assert_eq!(places[&48].place.name, None);
    assert_eq!(places[&47].place.to, Some(there));
}

#[test]
fn a_portal_portal_recall_does_not_return_to_leaves_it_as_it_was() {
    let mut t = dreamweave();
    let before = t.portals.recall_destination("Ethangar", LAST_PORTAL);
    let here = map(-14.6, -62.0, 100.0);
    let there = map(20.0, 30.0, 0.0);
    let mut portal = seen(4_000_001, "Portal to a Quest", here);
    portal.no_recall = true;
    let use_it = |t: &mut Travel, p: &PortalSeen, now: f64| {
        t.portal_used(p.clone(), "Ethangar", now);
        t.watch_outside_use(Some(&here), false, now + 1.0);
        t.watch_outside_use(Some(&there), true, now + 5.0);
    };
    use_it(&mut t, &portal, 1.0);
    assert_eq!(
        t.portals.portal_destination(&portal.sighting).map(|d| d.1),
        Some(there),
        "where it sends is learned"
    );
    assert_eq!(
        t.portals.recall_destination("Ethangar", LAST_PORTAL),
        before
    );
    // One that says nothing of the kind sets it.
    portal.no_recall = false;
    use_it(&mut t, &portal, 100.0);
    assert_eq!(
        t.portals.recall_destination("Ethangar", LAST_PORTAL),
        Some(there)
    );
    assert_eq!(name_of(&t, PORTAL_RECALL).as_deref(), Some("a Quest"));
}

#[test]
fn a_portal_walked_into_sets_portal_recall_where_it_is_known_to_send() {
    let mut t = dreamweave();
    let here = map(-14.6, -62.0, 100.0);
    let there = map(20.0, 30.0, 0.0);
    let portal = seen(43001, "Portal to Arwic", here);
    t.portals.learn_use(&portal.sighting, &there, 5);
    swept(&mut t, &here, Some(portal), &there, 1.0);
    assert_eq!(
        t.portals.recall_destination("Ethangar", LAST_PORTAL),
        Some(there)
    );
}

#[test]
fn a_portal_walked_into_with_no_known_destination_leaves_portal_recall_unknown() {
    let mut t = dreamweave();
    let here = map(-14.6, -62.0, 100.0);
    let there = map(20.0, 30.0, 0.0);
    let portal = seen(4_000_001, "Portal to a New Place", here);
    // Swept off with no portal at hand: something else did it.
    swept(&mut t, &here, None, &there, 1.0);
    assert_eq!(told(&t), [PORTAL_RECALL]);
    // Standing at the portal as a house recall takes the character.
    t.sent_elsewhere(99.0);
    swept(&mut t, &here, Some(portal.clone()), &there, 100.0);
    assert_eq!(told(&t), [PORTAL_RECALL]);
    swept(&mut t, &here, Some(portal.clone()), &there, 200.0);
    assert!(told(&t).is_empty());
    assert!(
        t.portals.portal_destination(&portal.sighting).is_none(),
        "where it sends is a guess, and is not kept"
    );
}

#[test]
fn a_teleport_beside_a_portal_that_sends_elsewhere_changes_nothing() {
    let mut t = dreamweave();
    let here = map(-14.6, -62.0, 100.0);
    let portal = seen(43001, "Portal to Arwic", here);
    t.portals.learn_use(&portal.sighting, &arwic_lifestone(), 5);
    let before = t.portals.recall_destination("Ethangar", LAST_PORTAL);
    swept(&mut t, &here, Some(portal), &map(20.0, 30.0, 0.0), 1.0);
    assert_eq!(
        t.portals.recall_destination("Ethangar", LAST_PORTAL),
        before
    );
}

/// What was learned is in the world's file for the next session, and for this account alone.
#[test]
fn a_tie_is_kept_between_sessions() {
    let scratch = pyreal_dat::testing::ScratchDir::new("recall-ties").expect("scratch");
    let files = || StoreFiles {
        dir: Some(scratch.path().to_path_buf()),
        ..StoreFiles::default()
    };
    let world = "DreamWeave@play.acdreamweave.com:9000#ethangar";
    let mut t = Travel::new(files());
    t.note_world(world);
    let portal = seen(4_000_001, "Portal to a New Place", map(-14.6, -62.0, 100.0));
    t.spell_cast_at(47, &TieTarget::Portal(portal.sighting), 1.0);
    t.server_errors(&[0x04A1], 2.0, "Ethangar");
    let mut next = Travel::new(files());
    next.note_world(world);
    assert_eq!(name_of(&next, 48).as_deref(), Some("a New Place"));
    let mut other = Travel::new(files());
    other.note_world("Local@127.0.0.1:9000#ethangar");
    assert!(told(&other).is_empty());
    // The recall refused, both copies forget it.
    next.recall_used(PRIMARY, 5.0);
    next.server_errors(&[0x04A3], 6.0, "Ethangar");
    let mut last = Travel::new(files());
    last.note_world(world);
    assert!(told(&last).is_empty());
}

/// Every number an era has is the spell meant here. The launch had one portal tie, which it called
/// neither primary nor secondary, and no lifestone tie.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_spells_that_name_a_place_are_the_recalls_ties_and_summonings_of_each_era() {
    use pyreal_assets::Decode as _;
    use pyreal_dat::testing;
    let names = [
        (47, "Primary Portal Tie"),
        (48, "Primary Portal Recall"),
        (157, "Summon Primary Portal I"),
        (158, "Summon Primary Portal II"),
        (1635, "Lifestone Recall"),
        (1636, "Lifestone Sending"),
        (1637, "Summon Primary Portal III"),
        (2644, "Lifestone Tie"),
        (2645, "Portal Recall"),
        (2646, "Secondary Portal Tie"),
        (2647, "Secondary Portal Recall"),
        (2648, "Summon Secondary Portal I"),
        (2649, "Summon Secondary Portal II"),
        (2650, "Summon Secondary Portal III"),
    ];
    let mut ours: Vec<u32> = SPELLS
        .iter()
        .flat_map(|(_, tie, spells)| tie.iter().chain(*spells).copied())
        .collect();
    ours.sort_unstable();
    assert_eq!(ours, names.map(|(id, _)| id));
    let classic = testing::classic_dat_dir().expect("the February 2005 dats");
    let stores = [
        (testing::open_store_or_fail(), names.len()),
        (
            pyreal_dat::RetailDatStore::open_classic_dir(&classic).expect("they open"),
            names.len(),
        ),
        (testing::open_launch_store_or_fail(), 7),
    ];
    for (store, count) in stores {
        let id = crate::hud::SPELL_TABLE;
        let bytes = store.read_portal(id).expect("the spell table");
        let table =
            pyreal_assets::tables::SpellTable::decode_payload_in(store.era_of(id), id, &bytes)
                .expect("decodes");
        let has: Vec<(u32, &str)> = names
            .iter()
            .filter_map(|(id, _)| Some((*id, table.spells.get(id)?.name.as_str())))
            .collect();
        assert_eq!(has.len(), count, "{has:?}");
        for (id, name) in has {
            let meant = names.iter().find(|(n, _)| *n == id).map(|(_, n)| *n);
            let old = meant.map(|n| n.replace("Primary ", ""));
            let launch = count != names.len();
            assert!(
                meant == Some(name) || launch && old.as_deref() == Some(name),
                "{id} is {name}"
            );
        }
    }
}
