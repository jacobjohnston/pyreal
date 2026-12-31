//! Where Conquest's treasure maps lead: in their details, their tooltip and the window's list.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::appraisals::Appraised;
use pyreal_horizon::ui::game::{ChatLine, ExaminePane, Examined, Item};
use pyreal_horizon::ui::panels::servers::Page;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::waypoint::Waypoint;
use pyreal_primitives::ObjectId;

use crate::conquest_pages::Shown;
use crate::Harness;

const SLINKER: ObjectId = ObjectId(0x8000_0101);
const BOVINE: ObjectId = ObjectId(0x8000_0102);
const REROLLED: &str = "[Treasure Map] Coordinates updated from 10.5N, 34.6W to 11.2N, 35.9W.";

fn thing(id: ObjectId, name: &str) -> Item {
    Item {
        id,
        name: name.into(),
        wcid: 13_370_024,
        ..Item::default()
    }
}

/// The game's details of `item`, a map that leads to `at` where it says.
fn details(item: &Item, at: Option<(f64, f64)>) -> Examined {
    Examined {
        id: item.id,
        pane: ExaminePane::Item,
        title: item.name.clone(),
        look: Some(item.clone()),
        runs: vec![("It leads to a hidden treasure.".to_owned(), false, 0)],
        leads_to: at,
        ..Examined::default()
    }
}

/// A reply about `item`, the `delivery`th.
fn reply(item: &Item, at: Option<(f64, f64)>, delivery: u64) -> Appraised {
    Appraised {
        id: item.id,
        delivery,
        success: true,
        detail: details(item, at),
        ..Appraised::default()
    }
}

/// The window's Overview, two maps in the pack and a sword beside them.
fn carrying(h: Harness) -> Shown {
    let mut s = Shown::new(h);
    s.state.here = Some((10.5, -30.6));
    s.state.player_id = Some(ObjectId(0x5000_0001));
    s.state.pack = vec![
        thing(SLINKER, "Drudge Slinker's Treasure Map"),
        thing(ObjectId(0x8000_0103), "Iron Sword"),
        thing(BOVINE, "Hell Bovine's Treasure Map"),
    ];
    // It asks about new items on its own.
    s.h.ui.options.assess_looted = false;
    s.turn(Page::Overview);
    s
}

/// A tenth of a second a frame for `seconds`; the items asked about.
fn asked(s: &mut Shown, seconds: u32) -> Vec<ObjectId> {
    let mut ids = Vec::new();
    for _ in 0..seconds * 10 {
        let out =
            s.h.ui
                .frame(&mut s.h.list, s.h.screen, 0.1, &s.state, &mut s.h.input);
        s.h.input.next_frame();
        ids.extend(out.requests.iter().filter_map(|r| match r {
            UiRequest::Appraise(id) => Some(*id),
            _ => None,
        }));
    }
    ids
}

fn rows(s: &Shown) -> Vec<String> {
    s.c.borrow().maps.rows_drawn.clone()
}

/// Examines `item`, which leads to `at`; the lines that are links.
fn examine(s: &mut Shown, item: &Item, at: Option<(f64, f64)>) -> Vec<(Rect, Waypoint)> {
    s.state.examine_opened = true;
    s.state.examined = Some(details(item, at));
    s.h.frame(&s.state);
    s.state.examine_opened = false;
    s.h.frame(&s.state);
    s.h.ui.windows.taker_links.clone()
}

#[test]
fn a_map_s_details_name_its_place_and_a_click_on_it_sets_the_waypoint() {
    for (at, says) in [
        ((10.5, -34.6), "10.5N 34.6W"),
        ((-72.0, 19.0), "72.0S 19.0E"),
        ((0.0, 0.0), "0.0N 0.0E"),
    ] {
        let mut s = carrying(Harness::with_built_in_art());
        let map = s.state.pack[0].clone();
        let links = examine(&mut s, &map, Some(at));
        let [(r, way)] = &links[..] else {
            panic!("{links:?}");
        };
        assert_eq!((way.ns, way.ew), at);
        s.h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        s.h.frame(&s.state);
        s.h.frame(&s.state);
        let (title, lines) = s.h.ui.windows.tip().expect("a tooltip");
        assert_eq!(*title, format!("Drudge Slinker's Treasure Map at {says}"));
        assert_eq!(lines[..], ["Click to set a waypoint here."]);
        s.click(*r);
        assert_eq!(s.h.ui.windows.waypoints.active.as_ref(), Some(way));
    }
}

#[test]
fn nothing_is_said_of_an_item_with_no_place_or_that_is_no_map_or_on_another_server() {
    let mut s = carrying(Harness::with_built_in_art());
    let map = s.state.pack[0].clone();
    let sword = s.state.pack[1].clone();
    let at = Some((10.5, -34.6));
    assert_eq!(examine(&mut s, &map, at).len(), 1);
    assert!(examine(&mut s, &map, None).is_empty());
    assert!(examine(&mut s, &sword, at).is_empty());
    for other in [None, Some("dreamweave"), Some("hollowtide")] {
        s.state.server_id = other.map(Into::into);
        assert!(examine(&mut s, &map, at).is_empty(), "{other:?}");
    }
}

#[test]
fn a_map_sets_no_waypoint_in_exploration_mode() {
    let mut s = carrying(Harness::with_built_in_art());
    let map = s.state.pack[0].clone();
    s.state.appraised = vec![reply(&map, Some((10.5, -34.6)), 1)];
    asked(&mut s, 1);
    assert_eq!(s.c.borrow().maps.controls.len(), 1);
    s.state.explore = Some(pyreal_client_runtime::explore::ExploreView::default());
    assert!(examine(&mut s, &map, Some((10.5, -34.6))).is_empty());
    assert!(s.c.borrow().maps.controls.is_empty());
}

#[test]
fn the_list_reads_each_map_once_and_sets_a_waypoint_to_it() {
    let mut s = carrying(Harness::with_built_in_art());
    let mut ids = asked(&mut s, 3);
    ids.sort_unstable();
    assert_eq!(ids, [SLINKER, BOVINE]);
    let (map, other) = (s.state.pack[0].clone(), s.state.pack[2].clone());
    assert_eq!(rows(&s)[0], "Drudge Slinker's Treasure Map | Reading | ");
    s.state.appraised = vec![reply(&map, Some((10.5, -34.6)), 1)];
    // One is never answered: it is not asked about again, however long the list stays up.
    assert!(asked(&mut s, 60).is_empty());
    let read = rows(&s);
    assert_eq!(
        read[0],
        "Drudge Slinker's Treasure Map | 10.5N 34.6W | 960 m west"
    );
    assert_eq!(
        read[1],
        "Hell Bovine's Treasure Map | Examine it to read it | "
    );
    assert_eq!(read.len(), 2, "the sword is no map");
    s.state.appraised.push(reply(&other, None, 2));
    asked(&mut s, 1);
    assert_eq!(
        rows(&s)[1],
        "Hell Bovine's Treasure Map | It names no place | "
    );
    let controls = s.c.borrow().maps.controls.clone();
    let [(label, r)] = &controls[..] else {
        panic!("{controls:?}");
    };
    assert_eq!(label, "Set Waypoint");
    s.click(*r);
    let way = s.h.ui.windows.waypoints.active.clone().expect("a waypoint");
    assert_eq!((way.ns, way.ew), (10.5, -34.6));
    // In a dungeon the way there is not known.
    s.state.in_dungeon = true;
    asked(&mut s, 1);
    assert_eq!(
        rows(&s)[0],
        "Drudge Slinker's Treasure Map | 10.5N 34.6W | "
    );
}

#[test]
fn a_map_assess_looted_items_asks_about_is_not_asked_about_twice() {
    let mut s = carrying(Harness::with_built_in_art());
    s.h.ui.options.assess_looted = true;
    let ids = asked(&mut s, 4);
    for map in [SLINKER, BOVINE] {
        let times = ids.iter().filter(|id| **id == map).count();
        assert_eq!(times, 1, "{ids:?}");
    }
}

#[test]
fn no_map_is_asked_about_until_the_list_is_shown() {
    let mut s = carrying(Harness::with_built_in_art());
    s.turn(Page::Server);
    assert!(asked(&mut s, 5).is_empty());
    s.h.ui.windows.close(WindowId::Server);
    s.turn(Page::Overview);
    assert!(asked(&mut s, 5).is_empty());
    s.h.ui.windows.open(WindowId::Server, 0.0);
    assert_eq!(asked(&mut s, 5).len(), 2);
}

#[test]
fn a_rerolled_map_s_old_place_is_gone_at_once_and_it_is_read_again() {
    let mut s = carrying(Harness::with_built_in_art());
    let (map, other) = (s.state.pack[0].clone(), s.state.pack[2].clone());
    let old = Some((10.5, -34.6));
    s.state.appraised = vec![reply(&map, old, 1), reply(&other, Some((-3.0, 8.0)), 2)];
    assert!(asked(&mut s, 2).is_empty(), "both were known");
    // The window need not be open.
    s.h.ui.windows.close(WindowId::Server);
    s.state.new_chat = vec![ChatLine {
        chat_type: 0,
        text: REROLLED.to_owned(),
        window: 0,
    }];
    let out = s.h.frame(&s.state);
    s.state.new_chat.clear();
    let ids = out.requests.iter().filter_map(|r| match r {
        UiRequest::Appraise(id) => Some(*id),
        _ => None,
    });
    assert_eq!(ids.collect::<Vec<_>>(), [SLINKER], "the map that lay there");
    assert!(asked(&mut s, 20).is_empty(), "once, answered or not");
    assert!(examine(&mut s, &map, old).is_empty(), "the place it had");
    s.state.appraised[0] = reply(&map, Some((11.21, -35.88)), 3);
    asked(&mut s, 1);
    let links = examine(&mut s, &map, Some((11.21, -35.88)));
    assert_eq!((links[0].1.ns, links[0].1.ew), (11.21, -35.88));
}

/// The hovered map's tooltip, as the pointer rests on it in the pack.
fn tooltip(s: &mut Shown) -> Vec<String> {
    use pyreal_client_contract::view::DropTarget;
    use pyreal_horizon::ui::kit::Drop;
    s.h.ui.windows.close(WindowId::Server);
    s.h.ui.windows.open(WindowId::Inventory, 0.0);
    s.h.frame(&s.state);
    let slot = s.h.ui.drops.iter().rev().find(|(_, t)| {
        matches!(
            t,
            Some(Drop::Target(DropTarget::ItemListSlot { index: 0, .. }))
        )
    });
    let r = slot.expect("the slot").0;
    s.h.move_to(r.x + r.w / 2.0, r.y + r.w / 2.0);
    asked(s, 2);
    let shown = s.h.ui.windows.item_details();
    let lines = shown.iter().flat_map(|d| d.lines.iter());
    lines.map(|(l, _)| l.clone()).collect()
}

#[test]
fn the_tooltip_names_the_place_where_it_is_known() {
    let mut s = carrying(Harness::with_built_in_art());
    let map = s.state.pack[0].clone();
    s.state.appraised = vec![reply(&map, Some((10.5, -34.6)), 1)];
    let line = "Treasure: 10.5N 34.6W".to_owned();
    assert_eq!(tooltip(&mut s).last(), Some(&line));
    s.state.appraised = vec![reply(&map, None, 2)];
    assert!(!tooltip(&mut s).iter().any(|l| l.contains("Treasure:")));
    s.state.appraised = vec![reply(&map, Some((10.5, -34.6)), 3)];
    s.state.server_id = None;
    assert!(!tooltip(&mut s).iter().any(|l| l.contains("Treasure:")));
}

/// The line, the tooltip and the list, for a person to look at.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_treasure_maps_for_a_person_to_look_at() {
    let Some(dir) = crate::server_shots::folder() else {
        return;
    };
    let (h, art) = crate::server_shots::drawn();
    let mut s = carrying(h);
    s.state.pack.extend([
        thing(ObjectId(0x8000_0104), "Mosswart Townsfolk's Treasure Map"),
        thing(ObjectId(0x8000_0105), "Olthoi Soldier's Treasure Map"),
    ]);
    let places = [
        Some((10.5, -34.6)),
        None,
        Some((-72.0, 19.0)),
        Some((41.0, 33.0)),
    ];
    let known = s.state.pack.iter().zip(places).zip(1..);
    let known = known.filter(|((_, at), _)| at.is_some());
    s.state.appraised = known.map(|((i, at), n)| reply(i, at, n)).collect();
    let write = |s: &Shown, id, name: &str| {
        let r = crate::server_shots::window(&s.h, id);
        let file = dir.join(format!("conquest-{name}.png"));
        crate::ui_shots::write_part(&file, &s.h, &art, Some(r));
    };
    s.plays(8);
    write(&s, WindowId::Server, "maps");
    let map = s.state.pack[0].clone();
    let links = examine(&mut s, &map, Some((10.5, -34.6)));
    let r = links[0].0;
    s.h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    asked(&mut s, 1);
    write(&s, WindowId::Examine, "map-examined");
    s.h.ui.windows.close(WindowId::Examine);
    tooltip(&mut s);
    write(&s, WindowId::Inventory, "map-tooltip");
}
