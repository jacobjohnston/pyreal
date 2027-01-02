//! The Shop and the Inventory sized by their edges and corners: each opens at its own size, goes
//! from its least to the screen, fills its room with more rows and columns, keeps its controls
//! apart, takes drops where its slots stand, is sized popped out too, and comes back as it was.

use std::sync::Arc;

use pyreal_client_contract::view::{DropTarget, ShopRow, ShopView, SlotDecoration};
use pyreal_client_contract::window::PopoutEvent;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::pieces::Pieces;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::{places, sizes, WindowId};
use pyreal_horizon::ui::HorizonUi;
use pyreal_primitives::ObjectId;

use super::popout::{hosted_frame, pane, pane_events, popped};
use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const SCREEN: (f32, f32) = (2880.0, 1620.0);

fn item(id: u32, name: &str) -> Item {
    Item {
        id: ObjectId(0x8000_0000 + id),
        name: name.into(),
        stack: Some(1),
        ..Item::default()
    }
}

fn row(id: u32, name: &str) -> ShopRow {
    ShopRow {
        item: ObjectId(0x8000_0000 + id),
        name: name.into(),
        amount: -1,
        obj_type: 0x80,
        price: 12_500,
        ..ShopRow::default()
    }
}

/// A full main pack of 102, eight side packs, and a vendor of everything.
pub(crate) fn carrying() -> GameState {
    let stock = (0..60)
        .map(|n| ShopRow {
            max_stack_size: 100,
            stack_size: 1,
            ..row(0x900 + n, "Prismatic Taper of the Long and Winding Name")
        })
        .collect();
    GameState {
        player_id: Some(ME),
        pack: (0..102).map(|n| item(0x100 + n, "Gem")).collect(),
        pack_capacity: Some(102),
        burden: Some(0.8),
        side_packs: (0..8)
            .map(|n| {
                let pack = Item {
                    container: true,
                    decoration: Some(SlotDecoration {
                        items_capacity: 24,
                        ..SlotDecoration::default()
                    }),
                    ..item(0x300 + n, "Sack")
                };
                (pack, Vec::new())
            })
            .collect(),
        shop: Some(ShopView {
            open: true,
            stock,
            buy_list: (0..30)
                .map(|n| ShopRow {
                    amount: 1,
                    ..row(0xA00 + n, "Scroll of a Spell with a Very Long Name Indeed")
                })
                .collect(),
            total_value: 1_234_567,
            type_filters: vec![("Gems", 0x80), ("Scrolls", 0x2000)],
            sells_scrolls: true,
            sells_components: true,
            ..ShopView::default()
        }),
        ..super::common::in_world()
    }
}

/// Window `id` open at `scale` and `size`.
fn opened(state: &GameState, id: WindowId, scale: f32, size: Option<(f32, f32)>) -> Harness {
    // One set of pieces for all: each test opens many windows.
    static ART: std::sync::OnceLock<Arc<Art>> = std::sync::OnceLock::new();
    let art = ART.get_or_init(|| Arc::new(Art::new(Arc::new(Pieces::built_in()))));
    let mut h = Harness {
        ui: HorizonUi::new(
            Arc::clone(art),
            HorizonOptions {
                scale: Some(scale),
                // One window at a time.
                shop_opens_inventory: false,
                ..HorizonOptions::default()
            },
        ),
        list: Default::default(),
        input: Default::default(),
        screen: SCREEN,
    };
    h.frame(state);
    for w in [WindowId::Inventory, WindowId::Vendor] {
        h.ui.windows.close(w);
    }
    let shown = GameState {
        shop: state.shop.clone().filter(|_| id == WindowId::Vendor),
        ..state.clone()
    };
    h.ui.windows.sizes.give(id, size);
    h.ui.windows.open(id, -1.0);
    for _ in 0..3 {
        h.frame(&shown);
    }
    h
}

fn window(h: &Harness, id: WindowId) -> Rect {
    let k = h.ui.layout_scale(h.screen);
    h.ui.windows
        .rects(k)
        .into_iter()
        .find(|(w, _)| *w == id)
        .map(|(_, r)| r)
        .expect("the window is open")
}

/// Where a drop goes in the main pack, by its place.
fn slots(h: &Harness) -> Vec<(u32, Rect)> {
    let index = |t: &Option<Drop>| match t {
        Some(Drop::Target(DropTarget::ItemListSlot {
            container, index, ..
        })) if *container == ME => Some(*index),
        _ => None,
    };
    h.ui.drops
        .iter()
        .filter_map(|(r, t)| Some((index(t)?, *r)))
        .collect()
}

/// The inventory's columns and whole rows.
fn grid(h: &Harness) -> (usize, usize) {
    let slots = slots(h);
    let across = slots
        .iter()
        .filter(|(_, r)| (r.y - slots[0].1.y).abs() < 0.5)
        .count();
    (across, slots.len().div_ceil(across.max(1)))
}

fn drag(h: &mut Harness, state: &GameState, from: (f32, f32), to: (f32, f32)) -> Vec<UiRequest> {
    let mut requests = Vec::new();
    h.move_to(from.0, from.1);
    requests.extend(h.frame(state).requests);
    h.press();
    requests.extend(h.frame(state).requests);
    h.move_to(to.0, to.1);
    requests.extend(h.frame(state).requests);
    requests.extend(h.frame(state).requests);
    h.release();
    requests.extend(h.frame(state).requests);
    requests
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.6
}

/// The sizes looked at: the window's own, its least, wide and short, narrow and tall, and large.
pub(crate) fn shapes(id: WindowId) -> [(&'static str, Option<(f32, f32)>); 5] {
    let (w, h) = sizes::least(id).expect("the player sizes it");
    [
        ("own", None),
        ("least", Some((w, h))),
        ("wide", Some((w + 350.0, h))),
        ("tall", Some((w, 950.0))),
        ("large", Some((1200.0, 950.0))),
    ]
}

#[test]
fn a_corner_takes_each_window_from_its_own_size_to_its_least_and_to_the_screen() {
    let state = carrying();
    for id in [WindowId::Inventory, WindowId::Vendor] {
        for scale in [1.0, 1.5] {
            let mut h = opened(&state, id, scale, None);
            let mut state = state.clone();
            state.shop = state.shop.filter(|_| id == WindowId::Vendor);
            let own = window(&h, id);
            let ((w, tall), _) = id.geometry();
            assert!(
                near(own.w, w * scale) && near(own.h, tall * scale),
                "{id:?}"
            );
            let corner = |r: Rect| (r.right() - 3.0, r.bottom() - 3.0);
            drag(&mut h, &state, corner(own), (own.x, own.y));
            let small = window(&h, id);
            let least = sizes::least(id).expect("sized");
            assert!(near(small.w, least.0 * scale) && near(small.h, least.1 * scale));
            drag(&mut h, &state, corner(small), (5000.0, 5000.0));
            // The largest pack decides once it is drawn at the new width.
            h.frame(&state);
            let large = window(&h, id);
            if id == WindowId::Inventory {
                assert!(near(large.w, (w + 250.0) * scale) && near(large.h, own.h));
            } else {
                assert!(near(large.right(), SCREEN.0) && near(large.bottom(), SCREEN.1));
            }
        }
    }
}

#[test]
fn a_larger_inventory_shows_more_columns_and_rows_and_a_smaller_one_fewer() {
    let state = carrying();
    for scale in [1.0, 1.5] {
        let shown = |size| grid(&opened(&state, WindowId::Inventory, scale, size));
        let (w, h) = WindowId::Inventory.geometry().0;
        assert_eq!(shown(None), (8, 8), "its own, at {scale}");
        assert_eq!(shown(sizes::least(WindowId::Inventory)), (6, 4));
        assert_eq!(shown(Some((w + 100.0, h))).0, 10);
        assert_eq!(shown(Some((w, h + 100.0))), (8, 10));
        assert!(shown(Some((w - 1.0, h))).0 <= 8);
    }
}

/// It grows until the largest pack shows whole, and no further, whatever shape it is given.
#[test]
fn the_inventory_stops_growing_where_its_largest_pack_shows_whole() {
    let mut state = carrying();
    let (w, h) = WindowId::Inventory.geometry().0;
    let shown = |state: &GameState, size| {
        let h = opened(state, WindowId::Inventory, 1.0, Some(size));
        (window(&h, WindowId::Inventory), slots(&h).len(), grid(&h))
    };
    for (size, across, down) in [
        ((2000.0, 1500.0), 13, 8),
        ((w, 1500.0), 8, 13),
        ((w - 80.0, 1500.0), 6, 17),
    ] {
        let (r, all, cells) = shown(&state, size);
        assert_eq!((all, cells), (102, (across, down)), "{size:?}: {r:?}");
        #[allow(clippy::cast_precision_loss)]
        let tall = h + (down as f32 - 8.0) * 50.0;
        assert!(near(r.h, tall), "{size:?}: {r:?}");
    }
    // A pack larger than the main pack makes room for itself.
    if let Some(d) = state.side_packs[2].0.decoration.as_mut() {
        d.items_capacity = 200;
    }
    assert!(near(shown(&state, (2000.0, 600.0)).0.w, w + 850.0));
}

/// Slots, packs and bars keep off each other, and no slot stands in the scroll bar.
#[test]
fn the_grid_keeps_clear_of_the_packs_and_of_the_scroll_bars_at_each_size() {
    let state = carrying();
    for (shape, size) in shapes(WindowId::Inventory) {
        let h = opened(&state, WindowId::Inventory, 1.0, size);
        let r = window(&h, WindowId::Inventory);
        let slots = slots(&h);
        let packs: Vec<Rect> =
            h.ui.drops
                .iter()
                .filter(|(r, t)| {
                    near(r.w, 44.0)
                        && matches!(t, Some(Drop::Target(DropTarget::Container(c))) if *c != ME)
                })
                .map(|(r, _)| *r)
                .collect();
        assert!(!packs.is_empty(), "{shape}");
        let edge = packs.iter().map(|p| p.right()).fold(0.0, f32::max);
        for (i, s) in &slots {
            assert!(s.x > edge + 6.0, "{shape}: slot {i} {s:?} on the packs");
            assert!(s.right() < r.right() - 26.0, "{shape}: slot {i} on the bar");
        }
    }
}

#[test]
fn a_drop_goes_in_the_slot_under_the_pointer_at_each_size() {
    let state = carrying();
    for (shape, size) in shapes(WindowId::Inventory) {
        let mut h = opened(&state, WindowId::Inventory, 1.0, size);
        let held = GameState {
            shop: None,
            ..state.clone()
        };
        let slots = slots(&h);
        let centre = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (from, to) = (
            slots[0],
            *slots.iter().find(|(i, _)| *i == 13).expect("shown"),
        );
        let asked = drag(&mut h, &held, centre(from.1), centre(to.1));
        assert!(
            asked.iter().any(|r| matches!(
                r,
                UiRequest::DragDrop { target: DropTarget::ItemListSlot { container, index: 13, .. }, .. }
                    if *container == ME
            )),
            "{shape}: {asked:?}"
        );
    }
}

/// The buttons of window `id` inside it, clear of each other and of the corners it is held by.
fn buttons_stand_apart(h: &Harness, id: WindowId, scale: f32, what: &str) -> usize {
    let r = window(h, id);
    let nav = &h.input.nav.last;
    let own = nav.layers.iter().position(|l| l.rect == r);
    let own = own.expect("the window is a panel") + 1;
    let buttons: Vec<Rect> = nav
        .targets
        .iter()
        .filter(|t| t.layer == own)
        .map(|t| t.rect)
        .filter(|b| b.h >= 21.0 * scale && b.h <= 30.0 * scale)
        // Not a list's last row, half shown, as wide as its list.
        .filter(|b| b.w < 0.4 * r.w)
        .collect();
    for (i, a) in buttons.iter().enumerate() {
        assert!(
            a.x >= r.x && a.right() <= r.right() && a.bottom() <= r.bottom(),
            "{a:?} outside {r:?}: {what}"
        );
        for b in &buttons[i + 1..] {
            let over = a.intersect(b).is_some_and(|o| o.w > 0.5 && o.h > 0.5);
            assert!(!over || a == b, "{a:?} on {b:?}: {what}");
        }
    }
    buttons.len()
}

#[test]
fn the_controls_stand_apart_at_each_size() {
    let state = carrying();
    for id in [WindowId::Inventory, WindowId::Vendor] {
        for scale in [1.0, 1.5] {
            let count = |size, what: &str| {
                let h = opened(&state, id, scale, size);
                buttons_stand_apart(&h, id, scale, &format!("{id:?} {what} at {scale}"))
            };
            let own = count(None, "own");
            assert!(own >= 5, "{id:?}: {own}");
            for (shape, size) in shapes(id) {
                assert_eq!(count(size, shape), own, "{id:?} {shape}");
            }
        }
    }
}

/// With things picked, the group's buttons stand in a row inside the window; at its least, Keep and
/// Junk are left to the pair beside the search box.
#[test]
fn the_group_s_buttons_fit_the_inventory_at_each_size() {
    let mut state = carrying();
    state.shop = None;
    let id = WindowId::Inventory;
    for (shape, size) in shapes(id) {
        let mut h = opened(&state, id, 1.0, size);
        let before = buttons_stand_apart(&h, id, 1.0, shape);
        h.ui.windows.picked = state.pack[..3].iter().map(|i| i.id).collect();
        h.frame(&state);
        h.frame(&state);
        let added = buttons_stand_apart(&h, id, 1.0, shape) - before;
        let narrow = size.is_some_and(|(w, _)| w < 500.0);
        assert_eq!(added, if narrow { 4 } else { 6 }, "{shape}");
    }
}

#[test]
fn a_taller_shop_shows_more_of_its_stock() {
    let state = carrying();
    let rows = |size| {
        let h = opened(&state, WindowId::Vendor, 1.0, size);
        let r = window(&h, WindowId::Vendor);
        h.input
            .nav
            .last
            .targets
            .iter()
            .map(|t| t.rect)
            .filter(|t| r.contains(t.x + 1.0, t.y + 1.0) && near(t.h, 34.0))
            .filter(|t| t.x < r.x + r.w / 2.0 - 20.0)
            .count()
    };
    let (w, h) = WindowId::Vendor.geometry().0;
    let (own, least) = (rows(None), rows(sizes::least(WindowId::Vendor)));
    assert!(least >= 5 && own > least, "{least} then {own}");
    assert_eq!(rows(Some((w, h + 340.0))), own + 10);
}

/// A popped-out window is sized by its right and bottom edges; its left edge, which would have to
/// move the desktop's window, holds nothing.
#[test]
fn a_popped_out_window_is_sized_by_its_right_and_bottom() {
    let state = carrying();
    for id in [WindowId::Inventory, WindowId::Map, WindowId::Vendor] {
        let mut h = Harness::with_built_in_art();
        h.ui.popouts_offered = true;
        h.frame(&state);
        popped(&mut h, &state, id);
        let at = |x: f32, y: f32| PopoutEvent::PointerMoved {
            x: f64::from(x),
            y: f64::from(y),
        };
        let left = |pressed| PopoutEvent::Button { button: 0, pressed };
        #[allow(clippy::cast_precision_loss)]
        let size = |h: &mut Harness| {
            let (w, ht) = pane(h, id).size;
            (w as f32, ht as f32)
        };
        let (w, ht) = size(&mut h);
        pane_events(
            &mut h,
            &state,
            id,
            &[
                at(w - 3.0, ht - 3.0),
                left(true),
                at(w + 97.0, ht + 57.0),
                at(w + 147.0, ht + 87.0),
                left(false),
            ],
        );
        hosted_frame(&mut h, &state);
        assert_eq!(size(&mut h), (w + 150.0, ht + 90.0), "{id:?}");
        let middle = (ht + 90.0) / 2.0;
        pane_events(
            &mut h,
            &state,
            id,
            &[at(2.0, middle), left(true), at(-80.0, middle), left(false)],
        );
        assert_eq!(size(&mut h), (w + 150.0, ht + 90.0), "{id:?}: its left");
        pane_events(
            &mut h,
            &state,
            id,
            &[
                at(w + 148.0, middle),
                left(true),
                at(10.0, middle),
                left(false),
            ],
        );
        hosted_frame(&mut h, &state);
        let least = sizes::least(id).expect("sized");
        assert!(near(size(&mut h).0, least.0.round()), "{id:?}: its least");
        // Docked, it is as large as it was out.
        h.ui.windows.dock(id);
        h.frame(&state);
        h.frame(&state);
        let docked = window(&h, id);
        assert!(
            near(docked.w, least.0) && near(docked.h, ht + 90.0),
            "{id:?}"
        );
    }
}

/// A session of the character with its files under `dir` and both windows open.
fn session(dir: &std::path::Path, state: &GameState, screen: (f32, f32)) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.screen = screen;
    h.ui.options.scale = Some(1.0);
    h.ui.hud.settings_dir = Some(dir.to_owned());
    for _ in 0..4 {
        h.frame(state);
    }
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    h
}

#[test]
fn the_sizes_come_back_after_a_restart_and_an_older_file_gives_the_windows_their_own() {
    let dir = std::env::temp_dir().join(format!("pyreal-sizes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder of the test's own");
    let state = carrying();
    let file = dir.join(places::file_name(&state.address, &state.name));
    // Written before these windows had sizes.
    std::fs::write(
        &file,
        "window\tinventory\topen\t40\t60\nwindow\tshop\tshut\t300\t90\nsize\tmap\t700\t500\n",
    )
    .expect("written");
    let mut h = session(&dir, &state, (1920.0, 1080.0));
    let inventory = window(&h, WindowId::Inventory);
    let own = WindowId::Inventory.geometry().0;
    assert_eq!((inventory.x, inventory.y), (40.0, 60.0));
    assert!(near(inventory.w, own.0) && near(inventory.h, own.1));
    assert_eq!(h.ui.windows.sizes.kept(WindowId::Map), Some((700, 500)));

    h.ui.windows
        .sizes
        .give(WindowId::Inventory, Some((600.0, 700.0)));
    h.ui.windows
        .sizes
        .give(WindowId::Vendor, Some((1000.0, 700.0)));
    h.frame(&state);
    h.ui.windows.keep_places_now();
    let text = std::fs::read_to_string(&file).expect("kept");
    for line in [
        "size\tinventory\t600\t700\n",
        "size\tshop\t1000\t700\n",
        "size\tmap\t700\t500\n",
    ] {
        assert!(text.contains(line), "{line:?} in {text}");
    }

    // On a small screen each is brought in to it, and is as it was on the large one again.
    let mut h = session(&dir, &state, (1280.0, 720.0));
    let k = h.ui.layout_scale(h.screen);
    for id in [WindowId::Inventory, WindowId::Vendor] {
        let r = window(&h, id);
        assert!(r.x >= 0.0 && r.right() <= 1280.5 && r.bottom() <= 720.5);
        assert!(r.w > 200.0 * k);
    }
    h.screen = (1920.0, 1080.0);
    h.frame(&state);
    h.frame(&state);
    let r = window(&h, WindowId::Inventory);
    assert!(near(r.w, 600.0) && near(r.h, 700.0), "{r:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
