//! Open Inventory With Shop: the Inventory window opens with a vendor's Shop window, beside it, and
//! closes with it unless the player has arranged it.

use pyreal_client_contract::view::ShopView;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::{HorizonOptions, INTERFACE_KEYS, SHOP_OPENS_INVENTORY_KEY};
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use crate::windows as panels;
use crate::Harness;
use panels::popout::hosted_frame;

const SHOP: WindowId = WindowId::Vendor;
const BAG: WindowId = WindowId::Inventory;

fn world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        side_packs: (1..3)
            .map(|n| {
                let pack = Item {
                    id: ObjectId(0x8000_0500 + n),
                    name: "Sack".into(),
                    container: true,
                    ..Item::default()
                };
                (pack, Vec::new())
            })
            .collect(),
        ..GameState::default()
    }
}

fn shopping() -> GameState {
    GameState {
        shop: Some(ShopView {
            open: true,
            vendor: Some(ObjectId(0x7000_0001)),
            ..ShopView::default()
        }),
        ..world()
    }
}

fn started(screen: (f32, f32)) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    h.screen = screen;
    settle(&mut h, &world());
    h
}

fn settle(h: &mut Harness, s: &GameState) {
    for _ in 0..3 {
        hosted_frame(h, s);
    }
}

fn place(h: &mut Harness, id: WindowId, at: (f32, f32)) {
    let mut s = h.ui.windows.state(id);
    s.pos = Some(at);
    h.ui.windows.set_state(id, s);
}

fn rect(h: &Harness, id: WindowId) -> Rect {
    let rects = h.ui.windows.rects(h.ui.layout_scale(h.screen));
    rects.into_iter().find(|(w, _)| *w == id).expect("open").1
}

fn apart(h: &Harness) -> bool {
    rect(h, SHOP).intersect(&rect(h, BAG)).is_none()
}

/// Drag window `id` by its title bar by `by`.
fn drag(h: &mut Harness, s: &GameState, id: WindowId, by: (f32, f32)) {
    let r = rect(h, id);
    let from = (r.x + r.w * 0.3, r.y + 14.0);
    h.move_to(from.0, from.1);
    hosted_frame(h, s);
    h.press();
    hosted_frame(h, s);
    h.move_to(from.0 + by.0, from.1 + by.1);
    hosted_frame(h, s);
    h.release();
    settle(h, s);
}

#[test]
fn the_inventory_opens_beside_the_shop_and_closes_with_it() {
    for screen in [
        (1920.0, 1080.0),
        (1440.0, 1080.0),
        (1280.0, 720.0),
        (1024.0, 768.0),
    ] {
        let mut h = started(screen);
        h.ui.windows.inventory_bag = 2;
        settle(&mut h, &shopping());
        assert!(h.ui.windows.is_open(BAG) && h.ui.windows.is_open(SHOP));
        assert!(
            apart(&h),
            "{screen:?}: {:?} {:?}",
            rect(&h, SHOP),
            rect(&h, BAG)
        );
        assert_eq!(h.ui.windows.inventory_bag, 0, "the main pack");
        let top = h.ui.windows.rects(1.0).last().map(|(w, _)| *w);
        assert_eq!(top, Some(SHOP), "the Shop is in front");
        settle(&mut h, &world());
        assert!(!h.ui.windows.is_open(BAG) && !h.ui.windows.is_open(SHOP));
    }
}

#[test]
fn switched_off_and_for_a_shop_opened_on_the_player_s_behalf_it_stays_shut() {
    let mut h = started((1920.0, 1080.0));
    h.ui.options.shop_opens_inventory = false;
    settle(&mut h, &shopping());
    assert!(h.ui.windows.is_open(SHOP) && !h.ui.windows.is_open(BAG));

    let mut h = started((1440.0, 1080.0));
    settle(&mut h, &world());
    let mut s = shopping();
    s.shop_on_behalf = true;
    settle(&mut h, &s);
    assert!(!h.ui.windows.is_open(BAG));
    let at = rect(&h, SHOP);
    assert_eq!(
        (at.x, at.y),
        (240.0, 140.0),
        "the Shop where it opens without"
    );
    // Nor once another window of the player's has changed whose use came last.
    s.shop_on_behalf = false;
    settle(&mut h, &s);
    assert!(!h.ui.windows.is_open(BAG));
}

#[test]
fn an_inventory_already_open_is_left_as_it_is() {
    let mut h = started((1440.0, 1080.0));
    h.ui.windows.open(BAG, h.ui.time);
    h.ui.windows.inventory_bag = 1;
    settle(&mut h, &world());
    let was = rect(&h, BAG);
    settle(&mut h, &shopping());
    assert_eq!(rect(&h, BAG), was);
    assert_eq!(h.ui.windows.inventory_bag, 1);
    settle(&mut h, &world());
    assert!(h.ui.windows.is_open(BAG));
}

#[test]
fn a_window_the_player_placed_is_not_moved() {
    // The Inventory: the Shop goes beside it, and back where it was.
    let mut h = started((1920.0, 1080.0));
    place(&mut h, BAG, (300.0, 200.0));
    settle(&mut h, &shopping());
    assert_eq!((rect(&h, BAG).x, rect(&h, BAG).y), (300.0, 200.0));
    assert!(apart(&h));
    settle(&mut h, &world());
    assert_eq!(h.ui.windows.state(SHOP).pos, None);

    // The Shop: the Inventory goes beside it.
    let mut h = started((1920.0, 1080.0));
    place(&mut h, SHOP, (900.0, 300.0));
    settle(&mut h, &shopping());
    assert_eq!((rect(&h, SHOP).x, rect(&h, SHOP).y), (900.0, 300.0));
    assert!(apart(&h));

    // Both: neither, with the Shop in front.
    let mut h = started((1920.0, 1080.0));
    place(&mut h, SHOP, (400.0, 300.0));
    place(&mut h, BAG, (500.0, 300.0));
    settle(&mut h, &shopping());
    assert_eq!((rect(&h, SHOP).x, rect(&h, BAG).x), (400.0, 500.0));
    let top = h.ui.windows.rects(1.0).last().map(|(w, _)| *w);
    assert_eq!(top, Some(SHOP));
}

#[test]
fn an_inventory_the_player_arranged_stays_open() {
    let s = shopping();
    let mut h = started((1920.0, 1080.0));
    settle(&mut h, &s);
    drag(&mut h, &s, BAG, (-60.0, 80.0));
    let at = rect(&h, BAG);
    settle(&mut h, &world());
    assert!(h.ui.windows.is_open(BAG), "moved");
    assert_eq!(rect(&h, BAG), at);

    let mut h = started((1920.0, 1080.0));
    settle(&mut h, &s);
    h.ui.windows.pop_out(BAG);
    settle(&mut h, &s);
    settle(&mut h, &world());
    assert!(h.ui.windows.is_open(BAG), "popped out");

    let mut h = started((1920.0, 1080.0));
    settle(&mut h, &s);
    h.ui.windows.close(BAG);
    settle(&mut h, &s);
    assert!(!h.ui.windows.is_open(BAG), "closed, it does not come back");
    h.ui.windows.open(BAG, h.ui.time);
    settle(&mut h, &s);
    settle(&mut h, &world());
    assert!(h.ui.windows.is_open(BAG), "opened by the player");
}

#[test]
fn a_press_on_the_inventory_s_title_bar_does_not_keep_it_open() {
    let s = shopping();
    let mut h = started((1440.0, 1080.0));
    settle(&mut h, &s);
    drag(&mut h, &s, BAG, (0.0, 0.0));
    settle(&mut h, &world());
    assert!(!h.ui.windows.is_open(BAG));
}

#[test]
fn a_shop_the_player_moved_keeps_its_new_place() {
    let s = shopping();
    let mut h = started((1440.0, 1080.0));
    settle(&mut h, &s);
    drag(&mut h, &s, SHOP, (20.0, 60.0));
    let at = rect(&h, SHOP);
    settle(&mut h, &world());
    settle(&mut h, &s);
    assert_eq!((rect(&h, SHOP).x, rect(&h, SHOP).y), (at.x, at.y));
}

#[test]
fn popped_out_windows_open_as_they_are() {
    let mut h = started((1440.0, 1080.0));
    h.ui.windows.pop_out(SHOP);
    h.ui.windows.pop_out(BAG);
    settle(&mut h, &shopping());
    assert_eq!(h.ui.windows.popped_open().len(), 2);
    settle(&mut h, &world());
    assert!(h.ui.windows.popped_open().is_empty());
    assert!(h.ui.windows.popped_list().iter().any(|(id, _)| *id == BAG));
}

#[test]
fn the_places_given_for_the_shop_are_not_kept_for_the_character() {
    let dir = std::env::temp_dir().join(format!("pyreal-shop-bag-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let mut h = started((1440.0, 1080.0));
    h.ui.hud.settings_dir = Some(dir.clone());
    settle(&mut h, &world());
    settle(&mut h, &shopping());
    assert!(h.ui.windows.is_open(BAG));
    h.ui.windows.keep_places_now();
    let file = pyreal_horizon::ui::panels::places::file_name("127.0.0.1:9000", "Tester");
    let text = std::fs::read_to_string(dir.join(file)).unwrap_or_default();
    std::fs::remove_dir_all(&dir).expect("removed");
    assert!(!text.contains("window\tinventory\topen"), "{text}");
    assert!(!text.contains("window\tvendor\topen\t72\t"), "{text}");
}

#[test]
fn leaving_the_world_with_a_shop_open_closes_its_inventory() {
    let mut h = started((1920.0, 1080.0));
    settle(&mut h, &shopping());
    let gone = GameState {
        in_world: false,
        ..world()
    };
    settle(&mut h, &gone);
    settle(&mut h, &world());
    assert!(!h.ui.windows.is_open(BAG));
}

#[test]
fn the_setting_is_on_by_default_and_kept() {
    assert!(HorizonOptions::default().shop_opens_inventory);
    assert!(HorizonOptions::parse("vendor-terms=true\nsettings-version=2\n").shop_opens_inventory);
    assert!(INTERFACE_KEYS.contains(&SHOP_OPENS_INVENTORY_KEY));
    let off = HorizonOptions::parse("shop-opens-inventory=false\n");
    assert!(!off.shop_opens_inventory);
    assert!(!HorizonOptions::parse(&off.to_text()).shop_opens_inventory);
}

/// The pad's focus goes to the Shop window, not the Inventory window opened with it.
#[test]
fn the_pad_s_focus_goes_to_the_shop() {
    let mut h = started((1920.0, 1080.0));
    let mut cursor = pyreal_horizon::ui::nav::Cursor::default();
    cursor.follow(&h.input.nav.last);
    for _ in 0..3 {
        hosted_frame(&mut h, &shopping());
        cursor.follow(&h.input.nav.last);
    }
    let layer = cursor.focus.expect("a focus").layer;
    let name = h.input.nav.last.layer(layer).map(|l| l.name.clone());
    assert_eq!(name.as_deref(), Some("Shop"));
}
