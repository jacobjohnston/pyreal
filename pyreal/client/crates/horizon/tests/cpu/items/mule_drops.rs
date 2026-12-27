//! An item let go on a mule, or on a window that stands for one: the shop docked and popped out
//! over the game's window, the DreamWeave window, the target bar, a person's name and the ground
//! beside them, at several interface scales. None of them but the ground drops it there.

use std::sync::Arc;

use pyreal_client_contract::view::{DropTarget, ShopRow, ShopView};
use pyreal_client_contract::window::PopoutEvent;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::pieces::Pieces;
use pyreal_horizon::ui::game::{BlipKind, GameState, Item, Nameplate, Relation, Target};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::dreamweave::native::MULE_PAGE;
use pyreal_horizon::ui::panels::marks::Mark;
use pyreal_horizon::ui::panels::popout::Host;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::{HorizonUi, Outcome};
use pyreal_primitives::ObjectId;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0301);
const STORED: ObjectId = ObjectId(0x8000_0302);
const MULE: ObjectId = ObjectId(0x800D_A672);

const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

/// Where a full-screen game window's corner is on the desktop.
const GAME_AT: (i32, i32) = (0, 0);

/// A popped-out window and where its corner is on the desktop.
type Place = (WindowId, (i32, i32));

fn state(mule_open: bool) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Aldric".into(),
        host: "play.acdreamweave.com".into(),
        address: "play.acdreamweave.com:9000".into(),
        world: Some("DreamWeave".into()),
        server_id: Some("dreamweave".into()),
        player_id: Some(ME),
        pack: vec![Item {
            id: SWORD,
            name: "Ivory Long Sword".into(),
            stack: Some(1),
            ..Item::default()
        }],
        shop: mule_open.then(|| ShopView {
            open: true,
            vendor: Some(MULE),
            stock: vec![ShopRow {
                item: STORED,
                name: "Stored Helm".into(),
                amount: 1,
                ..ShopRow::default()
            }],
            ..ShopView::default()
        }),
        ..GameState::default()
    }
}

/// The game full screen at interface scale `scale`, with the inventory docked.
fn playing(scale: f32, state: &GameState) -> Harness {
    // One reading of the client's art for all of a test's sessions.
    thread_local! {
        static ART: Arc<Art> = Arc::new(Art::new(Arc::new(Pieces::built_in())));
    }
    let mut h = Harness::new(HorizonOptions {
        rynthsuite: true,
        allow_popouts: true,
        ..HorizonOptions::default()
    });
    h.ui = HorizonUi::new(ART.with(Arc::clone), h.ui.options.clone());
    h.screen = (2560.0, 1440.0);
    h.ui.popouts_offered = true;
    h.ui.options.scale = Some(scale);
    h.frame(state);
    h.ui.windows.open(WindowId::Inventory, -1.0);
    for _ in 0..3 {
        h.frame(state);
    }
    h
}

/// A frame with each popped-out window at its place in `at`, always in front of the game's window
/// or not.
fn frame(h: &mut Harness, state: &GameState, at: &[Place], front: bool) -> Outcome {
    h.ui.panes.game_origin = Some(GAME_AT);
    for (id, pane) in &mut h.ui.panes.by_id {
        let place = at.iter().find(|(w, _)| w == id).expect("placed").1;
        pane.host = Some(Host {
            size: pane.size,
            pixels_per_unit: 1.0,
            origin: Some(place),
            screen: Some((0, 2560)),
            in_front: front,
        });
    }
    h.frame(state)
}

fn pop(h: &mut Harness, state: &GameState, at: &[Place], front: bool) {
    for (id, _) in at {
        h.ui.windows.open(*id, -1.0);
        h.ui.windows.pop_out(*id);
    }
    for _ in 0..4 {
        frame(h, state, at, front);
    }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn docked(h: &Harness, id: WindowId) -> Rect {
    h.ui.windows
        .rects(h.ui.layout_scale(h.screen))
        .into_iter()
        .find(|(w, _)| *w == id)
        .map(|(_, r)| r)
        .expect("docked")
}

/// The sword picked up from the docked inventory and let go at `to`; what was asked in all.
fn dropped(
    h: &mut Harness,
    state: &GameState,
    to: (f32, f32),
    panes: (&[Place], bool),
) -> Vec<UiRequest> {
    let from =
        h.ui.drops
            .iter()
            .find(|(_, t)| {
                matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { container, index: 0, .. }))
                if *container == ME)
            })
            .map(|(r, _)| centre(*r))
            .expect("the sword's slot");
    let mut asked = Vec::new();
    h.move_to(from.0, from.1);
    h.press();
    asked.extend(frame(h, state, panes.0, panes.1).requests);
    h.move_to(to.0, to.1);
    for _ in 0..2 {
        asked.extend(frame(h, state, panes.0, panes.1).requests);
    }
    assert!(h.ui.drag.as_ref().is_some_and(|d| d.active), "in hand");
    h.release();
    asked.extend(frame(h, state, panes.0, panes.1).requests);
    // One carried to a popped-out window lands as that is drawn.
    asked.extend(frame(h, state, panes.0, panes.1).requests);
    assert!(h.ui.drag.is_none(), "let go");
    asked
}

fn targets(asked: &[UiRequest]) -> Vec<DropTarget> {
    asked
        .iter()
        .filter_map(|r| match r {
            UiRequest::DragDrop { item, target } if *item == SWORD => Some(*target),
            _ => None,
        })
        .collect()
}

fn listed(asked: &[UiRequest]) -> usize {
    let sold = UiRequest::VendorAddToSell { item: SWORD };
    asked.iter().filter(|r| **r == sold).count()
}

fn told(asked: &[UiRequest]) -> Vec<&str> {
    asked
        .iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } if text.contains("not moved") => {
                Some(text.as_str())
            }
            _ => None,
        })
        .collect()
}

/// Its title bar, its tabs, its middle and its foot.
fn points(r: Rect, scale: f32) -> [(f32, f32); 4] {
    [
        (r.x + r.w / 2.0, r.y + 6.0 * scale),
        (r.x + r.w / 2.0, r.y + 60.0 * scale),
        centre(r),
        (r.x + r.w / 2.0, r.bottom() - 14.0 * scale),
    ]
}

#[allow(clippy::cast_precision_loss)]
fn pane_rect(h: &Harness, id: WindowId, at: (i32, i32)) -> Rect {
    let (w, ht) = h.ui.panes.by_id[&id].size;
    Rect::new(at.0 as f32, at.1 as f32, w as f32, ht as f32)
}

#[test]
fn an_item_let_go_on_a_popped_out_shop_over_the_game_goes_on_its_sell_list() {
    let state = state(true);
    let at = [(WindowId::Vendor, (60, 40))];
    for scale in SCALES {
        for n in 0..4 {
            let mut h = playing(scale, &state);
            pop(&mut h, &state, &at, true);
            let to = points(pane_rect(&h, WindowId::Vendor, at[0].1), scale)[n];
            let asked = dropped(&mut h, &state, to, (&at, true));
            assert_eq!(targets(&asked), [], "scale {scale}, point {n}");
            assert_eq!(listed(&asked), 1, "scale {scale}, point {n}: {asked:?}");
            let still = &h.ui.panes.by_id[&WindowId::Vendor].drops;
            assert!(
                still.iter().any(|(_, t)| *t == Some(Drop::Sell)),
                "turned to selling"
            );
        }
    }
}

#[test]
fn nothing_of_the_world_behind_a_popped_out_shop_lights_up_for_the_item_held_over_it() {
    let state = state(true);
    let at = [(WindowId::Vendor, (60, 40))];
    for (front, lit) in [(true, false), (false, true)] {
        let mut h = playing(1.25, &state);
        pop(&mut h, &state, &at, front);
        let slot = h.ui.drops.iter().find(|(_, t)| {
            matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { container, index: 0, .. }))
                if *container == ME)
        });
        let from = centre(slot.expect("the sword's slot").0);
        h.move_to(from.0, from.1);
        h.press();
        frame(&mut h, &state, &at, front);
        h.move_to(200.0, 200.0);
        frame(&mut h, &state, &at, front);
        frame(&mut h, &state, &at, front);
        assert_eq!(h.ui.drag_over_world, lit, "in front {front}");
    }
}

/// Where a popped-out window does not stay in front, the press that picked the item up put the
/// game's window over it.
#[test]
fn a_popped_out_shop_behind_the_game_s_window_takes_nothing_let_go_over_it() {
    let state = state(true);
    let at = [(WindowId::Vendor, (60, 40))];
    let mut h = playing(1.0, &state);
    pop(&mut h, &state, &at, false);
    let asked = dropped(&mut h, &state, (200.0, 200.0), (&at, false));
    assert_eq!(targets(&asked), [DropTarget::World]);
    assert_eq!(listed(&asked), 0);
}

#[test]
fn of_two_popped_out_windows_the_one_last_used_takes_the_item() {
    let state = state(true);
    let at = [(WindowId::Vendor, (60, 40)), (WindowId::Map, (90, 70))];
    for (top, takes) in [(WindowId::Vendor, 1), (WindowId::Map, 0)] {
        let mut h = playing(1.0, &state);
        pop(&mut h, &state, &at, true);
        h.ui.popout_heard(
            pyreal_horizon::ui::panels::popout::host_id(top).expect("pops out"),
            PopoutEvent::Focused,
            0,
        );
        let asked = dropped(&mut h, &state, (300.0, 300.0), (&at, true));
        assert_eq!(targets(&asked), [], "{top:?} on top");
        assert_eq!(listed(&asked), takes, "{top:?} on top");
    }
}

#[test]
fn an_item_let_go_anywhere_on_the_docked_shop_goes_on_its_sell_list() {
    let state = state(true);
    for scale in SCALES {
        for n in 0..4 {
            let mut h = playing(scale, &state);
            let to = points(docked(&h, WindowId::Vendor), scale)[n];
            let asked = dropped(&mut h, &state, to, (&[], true));
            assert_eq!(targets(&asked), [], "scale {scale}, point {n}");
            assert_eq!(listed(&asked), 1, "scale {scale}, point {n}: {asked:?}");
        }
    }
}

/// The DreamWeave window docked on `page`, the mule known to be open or not.
fn dreamweave(h: &mut Harness, state: &GameState, page: usize, open: bool) {
    h.ui.windows.open(WindowId::DreamWeave, -1.0);
    let dw = &mut h.ui.windows.dreamweave;
    dw.page = page;
    dw.mule.open = open.then(|| "Aldric".into());
    dw.mule.open_id = open.then_some(MULE.0);
    // The inventory on top, to pick the sword up from.
    h.ui.windows.close(WindowId::Inventory);
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    h.frame(state);
}

#[test]
fn an_item_let_go_on_the_dreamweave_window_goes_to_the_open_mule_or_stays_with_a_line() {
    for scale in SCALES {
        for (page, open, lists) in [
            (MULE_PAGE, true, true),
            (MULE_PAGE, false, false),
            (0, true, false),
            (0, false, false),
        ] {
            for popped in [false, true] {
                let what = format!("scale {scale}, page {page}, open {open}, popped {popped}");
                let state = state(open);
                let mut h = playing(scale, &state);
                dreamweave(&mut h, &state, page, open);
                let at = [(WindowId::DreamWeave, (40, 60))];
                let at: &[_] = if popped { &at } else { &[] };
                let r = if popped {
                    pop(&mut h, &state, at, true);
                    pane_rect(&h, WindowId::DreamWeave, at[0].1)
                } else {
                    docked(&h, WindowId::DreamWeave)
                };
                // Its lower left corner, clear of the inventory over it.
                let to = (r.x + 20.0 * scale, r.bottom() - 20.0 * scale);
                assert!(
                    !docked(&h, WindowId::Inventory).contains(to.0, to.1),
                    "{what}"
                );
                let asked = dropped(&mut h, &state, to, (at, true));
                assert_eq!(targets(&asked), [], "{what}");
                assert_eq!(listed(&asked), usize::from(lists), "{what}: {asked:?}");
                assert_eq!(told(&asked).len(), usize::from(!lists), "{what}: {asked:?}");
            }
        }
    }
}

fn plate(kind: BlipKind, x: f32, y: f32) -> Nameplate {
    Nameplate {
        id: MULE,
        name: "Aldric's Vault".into(),
        x,
        y,
        kind,
        selected: kind == BlipKind::Selected,
        bounds: Rect::new(x - 40.0, y, 80.0, 200.0),
        distance: Some(3.0),
        nearness: 1.0,
    }
}

/// The mule standing with its name's foot at (900, 500), the drop `off` from there.
fn beside_the_name(state: &GameState, scale: f32, off: (f32, f32)) -> Vec<DropTarget> {
    let mut h = playing(scale, state);
    targets(&dropped(
        &mut h,
        state,
        (900.0 + off.0 * scale, 500.0 + off.1 * scale),
        (&[], true),
    ))
}

#[test]
fn an_item_let_go_on_a_person_s_name_is_for_them_and_beside_it_for_the_world() {
    for scale in SCALES {
        let mut s = state(false);
        s.nameplates = vec![plate(BlipKind::Npc, 900.0, 500.0)];
        let on_it = [DropTarget::Object(MULE)];
        assert_eq!(beside_the_name(&s, scale, (0.0, -10.0)), on_it, "{scale}");
        assert_eq!(beside_the_name(&s, scale, (20.0, -14.0)), on_it, "{scale}");
        // The body and what is beside it are the world's to pick.
        let world = [DropTarget::World];
        assert_eq!(beside_the_name(&s, scale, (0.0, 40.0)), world, "{scale}");
        assert_eq!(beside_the_name(&s, scale, (140.0, -10.0)), world, "{scale}");
        // Selected, it is a person still.
        s.nameplates = vec![plate(BlipKind::Selected, 900.0, 500.0)];
        s.target = Some(Target {
            id: MULE,
            name: "Aldric's Vault".into(),
            relation: Relation::Npc,
            ..Target::default()
        });
        assert_eq!(beside_the_name(&s, scale, (0.0, -10.0)), on_it, "{scale}");
        // Hidden behind a wall, its name is not there to be dropped on.
        s.in_sight = Some(std::collections::BTreeSet::new());
        assert_eq!(beside_the_name(&s, scale, (0.0, -10.0)), world, "{scale}");
        // A creature to fight is not a person.
        s.in_sight = None;
        s.target = None;
        s.nameplates = vec![plate(BlipKind::Creature, 900.0, 500.0)];
        assert_eq!(beside_the_name(&s, scale, (0.0, -10.0)), world, "{scale}");
    }
}

#[test]
fn an_item_let_go_where_names_lie_over_each_other_is_for_the_nearest() {
    let nearer = ObjectId(MULE.0 + 1);
    for scale in SCALES {
        let mut s = state(false);
        s.nameplates = vec![plate(BlipKind::Npc, 900.0, 500.0); 2];
        s.nameplates[1].id = nearer;
        s.nameplates[1].distance = Some(1.0);
        let own = beside_the_name(&s, scale, (0.0, -10.0));
        assert_eq!(own, [DropTarget::Object(nearer)], "{scale}");
    }
}

#[test]
fn an_item_let_go_on_the_target_bar_stays_in_the_pack() {
    for scale in SCALES {
        let mut s = state(false);
        s.target = Some(Target {
            id: MULE,
            name: "Aldric's Vault".into(),
            relation: Relation::Npc,
            ..Target::default()
        });
        let mut h = playing(scale, &s);
        // The bar is where the pointer is the interface's under the top of the window's middle.
        let y = (1..200_u16)
            .map(|y| f32::from(y * 2))
            .find(|y| {
                h.move_to(1280.0, *y);
                h.frame(&s);
                h.ui.pointer_over_ui
            })
            .expect("the target bar");
        let asked = dropped(&mut h, &s, (1280.0, y + 2.0), (&[], true));
        assert_eq!(targets(&asked), [], "scale {scale}");
    }
}

#[test]
fn an_item_let_go_outside_the_game_s_window_stays_in_the_pack() {
    let state = state(false);
    for to in [
        (-40.0, 300.0),
        (900.0, -20.0),
        (2600.0, 300.0),
        (900.0, 1500.0),
    ] {
        let mut h = playing(1.0, &state);
        let asked = dropped(&mut h, &state, to, (&[], true));
        assert_eq!(targets(&asked), [], "{to:?}");
    }
}

#[test]
fn a_keep_item_let_go_on_a_popped_out_shop_or_a_person_s_name_asks_first() {
    let at = [(WindowId::Vendor, (60, 40))];
    for shop in [true, false] {
        let mut s = state(shop);
        s.nameplates = vec![plate(BlipKind::Npc, 900.0, 500.0)];
        let mut h = playing(1.25, &s);
        h.ui.windows.marks.set(&s.pack[0], Some(Mark::Keep));
        let at: &[_] = if shop { &at } else { &[] };
        pop(&mut h, &s, at, true);
        let to = if shop { (200.0, 200.0) } else { (900.0, 488.0) };
        let asked = dropped(&mut h, &s, to, (at, true));
        assert_eq!((targets(&asked).len(), listed(&asked)), (0, 0), "{asked:?}");
        assert_eq!(h.ui.windows.keep_asked.len(), 1, "shop {shop}");
    }
}
