use pyreal_primitives::{CellId, Frame, Quat, Vec3};

use super::*;
use crate::{portal_list, PortalWorld};

const PRIMARY: Recall = Recall::Spell(48);
const WHO: &str = "Ethangar";

fn at(cell: u32, x: f32, y: f32) -> Position {
    Position::new(
        CellId(cell),
        Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
    )
}

fn portal(wcid: u32, name: &str, position: Position) -> PortalSighting {
    PortalSighting {
        wcid: Some(wcid),
        name: name.to_owned(),
        position,
    }
}

/// Outside Arwic's gate, and in a dungeon.
fn arwic() -> Position {
    at(0xC6A9_001B, 79.2, 57.6)
}

fn dungeon() -> Position {
    at(0x01F5_0224, 40.0, -10.0)
}

/// A store holding `world`'s portal list as hints, as the travel puts them in.
fn seeded(world: PortalWorld) -> PortalStore {
    let mut s = PortalStore::new("Local");
    s.merge(portal_list(world).iter().cloned());
    s.fill_known(portal_list(world));
    s
}

fn reread(s: &PortalStore) -> PortalStore {
    PortalStore::from_text(&s.to_text()).expect("the store's own text")
}

#[test]
fn a_portal_s_name_gives_the_place_it_leads_to() {
    assert_eq!(portal_place("Portal to Arwic"), Some("Arwic"));
    assert_eq!(portal_place("Fort Tethana Portal"), Some("Fort Tethana"));
    assert_eq!(portal_place("Holtburg Dungeon"), Some("Holtburg Dungeon"));
    for none in [
        "",
        "Portal",
        "Gateway",
        "Surface",
        "Surface Portal",
        "Portal to the Surface",
        "Dungeon Exit",
    ] {
        assert_eq!(portal_place(none), None, "{none:?}");
    }
}

#[test]
fn a_tie_is_kept_in_the_store_s_text_and_names_the_place() {
    let mut s = PortalStore::new("Local");
    assert_eq!(s.recall_place(WHO, PRIMARY), None, "nothing is known yet");
    s.tie_recall(WHO, PRIMARY, Some("Portal to Arwic"), Some(&arwic()), 100);
    let kept = reread(&s);
    assert_eq!(kept.ties(), s.ties());
    let place = kept.recall_place(WHO, PRIMARY).expect("the tie");
    assert_eq!(place.name.as_deref(), Some("Arwic"));
    let to = place.to.expect("its landing");
    assert!(global_distance(&to, &arwic()) < 0.1);
    // Another character's recall is their own.
    assert_eq!(kept.recall_place("Tester", PRIMARY), None);
    assert_eq!(kept.recall_place(WHO, Recall::Spell(2647)), None);
}

#[test]
fn an_older_client_reads_a_store_with_ties() {
    let mut s = PortalStore::new("Local");
    s.tie_recall(WHO, PRIMARY, Some("Portal to Arwic"), Some(&arwic()), 100);
    // It passes over the lines that start with a hash, and has the landing still.
    let without: String = s
        .to_text()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| format!("{l}\n"))
        .collect();
    let old = PortalStore::from_text(&without).expect("a store");
    assert!(old.ties().is_empty());
    assert!(old.recall_destination(WHO, PRIMARY).is_some());
}

#[test]
fn a_tie_to_a_portal_of_unknown_destination_lets_go_of_the_old_landing() {
    let mut s = PortalStore::new("Local");
    s.tie_recall(WHO, PRIMARY, Some("Portal to Arwic"), Some(&arwic()), 100);
    // In the same second as the tie before it.
    s.tie_recall(WHO, PRIMARY, Some("Aerlinthe Portal"), None, 100);
    for s in [&s, &reread(&s)] {
        let place = s.recall_place(WHO, PRIMARY).expect("the portal's name");
        assert_eq!(place.to, None);
        assert_eq!(place.portal.as_deref(), Some("Aerlinthe Portal"));
    }
    // The recall then shows where it lands, and the tie still names it.
    s.learn_recall(WHO, PRIMARY, &dungeon(), 200);
    let place = reread(&s).recall_place(WHO, PRIMARY).expect("the landing");
    assert!(place.to.is_some());
    assert_eq!(place.name.as_deref(), Some("Aerlinthe"));
}

#[test]
fn a_recall_that_lands_elsewhere_corrects_the_tie() {
    let mut s = PortalStore::new("Local");
    s.tie_recall(WHO, PRIMARY, Some("Portal to Arwic"), Some(&arwic()), 100);
    // A few metres off is the same place.
    s.learn_recall(WHO, PRIMARY, &at(0xC6A9_001B, 82.0, 57.6), 150);
    let place = s.recall_place(WHO, PRIMARY).expect("the tie");
    assert_eq!(place.name.as_deref(), Some("Arwic"));
    // Tied again on another client, it lands in a dungeon nothing here names.
    s.learn_recall(WHO, PRIMARY, &dungeon(), 200);
    let place = reread(&s).recall_place(WHO, PRIMARY).expect("the landing");
    assert_eq!((place.name, place.portal), (None, None));
    assert_eq!(place.to.map(|p| p.cell), Some(dungeon().cell));
}

#[test]
fn a_forgotten_recall_stays_forgotten_when_an_older_copy_is_taken_in() {
    let mut s = PortalStore::new("Local");
    assert!(!s.forget_recall(WHO, PRIMARY, 50), "nothing to forget");
    s.tie_recall(WHO, PRIMARY, Some("Portal to Arwic"), Some(&arwic()), 100);
    let older = reread(&s);
    assert!(s.forget_recall(WHO, PRIMARY, 100));
    assert_eq!(s.recall_place(WHO, PRIMARY), None);
    s.take_in(&older);
    assert_eq!(s.recall_place(WHO, PRIMARY), None);
    // The copy that forgot corrects the older one too, and a later landing is kept.
    let mut other = older;
    other.take_in(&s);
    assert_eq!(other.recall_place(WHO, PRIMARY), None);
    other.learn_recall(WHO, PRIMARY, &dungeon(), 300);
    s.take_in(&other);
    assert!(s.recall_place(WHO, PRIMARY).is_some());
}

#[test]
fn the_marketplace_names_its_dungeon_and_a_seeded_list_names_nothing() {
    // The dungeon DreamWeave made its marketplace of, which the retail lists know as another.
    let mut s = seeded(PortalWorld::Eor);
    let stone = at(0x01F5_0229, 50.0, -10.0);
    assert_eq!(s.place_name(&stone), None);
    s.learn_recall(WHO, Recall::Lifestone, &stone, 5);
    let place = s.recall_place(WHO, Recall::Lifestone).expect("a landing");
    assert_eq!(place.name, None);
    s.learn_recall(WHO, Recall::Marketplace, &dungeon(), 10);
    let place = s.recall_place(WHO, Recall::Lifestone).expect("a landing");
    assert_eq!(place.name.as_deref(), Some("Marketplace"));
    assert_eq!(s.place_name(&arwic()), None, "elsewhere");
}

#[test]
fn a_portal_the_character_used_names_the_place_it_leads_to() {
    let mut s = PortalStore::new("Local");
    let stands = at(0x7D64_0010, 30.0, 30.0);
    s.learn_use(
        &portal(9001, "Portal to Town Network", stands),
        &dungeon(),
        5,
    );
    // One within the dungeon says nothing of the dungeon's name.
    let inner = at(0x01F5_0230, 10.0, -10.0);
    s.learn_use(&portal(9002, "Portal to the Vault", inner), &dungeon(), 9);
    let elsewhere_in_it = at(0x01F5_0229, 50.0, -10.0);
    assert_eq!(
        s.place_name(&elsewhere_in_it).as_deref(),
        Some("Town Network")
    );
}

#[test]
fn a_summoned_portal_has_no_kept_destination() {
    let mut s = PortalStore::new("Local");
    let stands = at(0x7D64_0010, 30.0, 30.0);
    s.learn_use(&portal(1955, "Gateway", stands), &arwic(), 5);
    s.learn_use(&portal(9001, "Portal to Arwic", stands), &arwic(), 5);
    assert_eq!(s.portal_destination(&portal(1955, "Gateway", stands)), None);
    assert!(s
        .portal_destination(&portal(9001, "Portal to Arwic", stands))
        .is_some());
}

#[test]
fn the_seeded_lists_know_the_portals_portal_recall_does_not_return_to() {
    for world in [
        PortalWorld::Eor,
        PortalWorld::Infiltration,
        PortalWorld::Launch,
    ] {
        let s = seeded(world);
        let kept = reread(&s);
        for s in [&s, &kept] {
            let marked: Vec<&PortalEdge> = s
                .portals()
                .iter()
                .filter(|e| e.traits.contains(&Trait::NoRecall))
                .collect();
            assert!(!marked.is_empty(), "{world:?}");
            for e in marked {
                let seen = PortalSighting {
                    wcid: e.wcid,
                    name: e.name.clone(),
                    position: e.from,
                };
                assert!(!s.recallable(&seen), "{world:?} {}", e.name);
            }
            let custom = portal(4_000_000, "Portal to a New Place", arwic());
            assert!(s.recallable(&custom));
        }
    }
}
