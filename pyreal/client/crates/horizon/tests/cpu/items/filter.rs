//! The inventory's filter by attributes: the Filter button and the Filter Items window, items
//! dimmed or marked as not assessed, the Assess button, and a world that turns it off.

use pyreal_client_contract::view::{DropTarget, SellSafety, SlotDecoration};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::pack_filter::{Attr, Rule, Test, Verdict};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0201);
const HELM: ObjectId = ObjectId(0x8000_0202);
const BOOTS: ObjectId = ObjectId(0x8000_0203);

fn item(id: ObjectId, name: &str, obj_type: u32, appraised: bool) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(1),
        wcid: id.0 & 0xFFFF,
        decoration: Some(SlotDecoration {
            obj_type,
            ..SlotDecoration::default()
        }),
        safety: SellSafety {
            appraised,
            value: Some(100),
            imbued: id == BOOTS,
            ..SellSafety::default()
        },
        ..Item::default()
    }
}

fn carrying() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        pack: vec![
            item(SWORD, "Long Sword", item_type::MELEE_WEAPON, true),
            item(HELM, "Steel Helm", item_type::ARMOR, false),
            item(BOOTS, "Leather Boots", item_type::ARMOR, true),
        ],
        pack_capacity: Some(102),
        ..GameState::default()
    }
}

fn open(state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    h.frame(state);
    h
}

fn slot(h: &Harness, index: u32) -> Rect {
    h.ui.drops
        .iter()
        .rev()
        .find(|(_, t)| {
            matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: i, container, .. }))
                if *i == index && *container == ME)
        })
        .map(|(r, _)| *r)
        .expect("the slot is on screen")
}

fn verdict(h: &Harness, state: &GameState, id: ObjectId) -> Verdict {
    let it = state.pack.iter().find(|i| i.id == id).unwrap();
    h.ui.windows.filter_verdict(state, it)
}

#[test]
fn the_filter_button_opens_filter_items_and_add_rule_adds_one() {
    let state = carrying();
    let mut h = open(&state);
    // The square button at the heading's right, after the search box.
    let button = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 34.0).abs() < 0.5 && r.y < slot(&h, 0).y)
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .expect("the Filter button");
    h.move_to(button.x + 20.0, button.y + 10.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::FilterItems));
    // Add Rule is the panel's 110-wide button with the most room above it.
    let add = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 110.0).abs() < 0.5)
        .min_by(|a, b| a.y.partial_cmp(&b.y).unwrap())
        .expect("Add Rule");
    h.move_to(add.x + 20.0, add.y + 10.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert_eq!(h.ui.windows.pack_filter.rules.len(), 1);
}

#[test]
fn items_that_fail_are_judged_so_and_those_not_assessed_wait() {
    let state = carrying();
    let mut h = open(&state);
    h.ui.windows.pack_filter.rules = vec![
        Rule {
            attr: Attr::Kind,
            test: Test::Is,
            value: "armor".into(),
        },
        Rule::new(Attr::Imbued),
    ];
    h.frame(&state);
    assert_eq!(verdict(&h, &state, SWORD), Verdict::Fail);
    assert_eq!(verdict(&h, &state, HELM), Verdict::Unknown);
    assert_eq!(verdict(&h, &state, BOOTS), Verdict::Pass);
}

#[test]
fn assess_asks_the_game_about_what_the_filter_cannot_judge() {
    let state = carrying();
    let mut h = open(&state);
    // Only this ask is counted, so looted items are not assessed on their own.
    h.ui.options.assess_looted = false;
    h.ui.windows.pack_filter.rules = vec![Rule::new(Attr::Imbued)];
    h.ui.windows.filter_assessing = true;
    let mut asked = Vec::new();
    for _ in 0..40 {
        asked.extend(h.frame(&state).requests);
    }
    assert_eq!(
        asked
            .iter()
            .filter(|r| matches!(r, UiRequest::Appraise(_)))
            .collect::<Vec<_>>(),
        [&UiRequest::Appraise(HELM)],
        "only the helm is not assessed, and it is asked about once"
    );
}

#[test]
fn a_rule_on_a_number_watches_the_carried_answers_and_waits_for_them() {
    use pyreal_horizon::ui::appraisals::{Appraised, Stat, StatKind};
    let mut state = carrying();
    let mut h = open(&state);
    h.ui.windows.pack_filter.rules = vec![Rule {
        attr: Attr::Stat(StatKind::ArmorLevel),
        test: Test::AtLeast,
        value: "100".into(),
    }];
    let out = h.frame(&state);
    for id in [SWORD, HELM, BOOTS] {
        assert!(out.watch_appraisals.contains(&id), "{id:?} watched");
    }
    // Assessed, but its answer not here yet: waiting, not failing.
    assert_eq!(verdict(&h, &state, BOOTS), Verdict::Unknown);
    state.appraised = vec![Appraised {
        id: BOOTS,
        success: true,
        stats: vec![Stat::plain(StatKind::ArmorLevel, 300.0)],
        ..Appraised::default()
    }];
    h.frame(&state);
    assert_eq!(verdict(&h, &state, BOOTS), Verdict::Pass);
}

#[test]
fn a_world_that_turns_it_off_judges_nothing() {
    let mut state = carrying();
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy
        .features
        .insert("pack_filters".into(), pyreal_plugin_api::FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    let mut h = open(&state);
    h.ui.windows.pack_filter.rules = vec![Rule::new(Attr::Imbued)];
    h.ui.windows.open(WindowId::FilterItems, 0.0);
    h.frame(&state);
    assert_eq!(verdict(&h, &state, SWORD), Verdict::Pass);
    assert!(
        !h.ui.windows.is_open(WindowId::FilterItems),
        "the window closes"
    );
}

/// The scales checked, each with a window that offers it.
const SCALES: [(f32, (f32, f32)); 4] = [
    (1.0, (1920.0, 1080.0)),
    (1.25, (1920.0, 1080.0)),
    (1.5, (2560.0, 1440.0)),
    (2.0, (3840.0, 2160.0)),
];

/// The inventory open at `scale` on a window `screen` pixels, with the client's own art.
fn open_at(state: &GameState, scale: f32, screen: (f32, f32)) -> Harness {
    use pyreal_horizon::options::HorizonOptions;
    let options = HorizonOptions {
        scale: Some(scale),
        ..HorizonOptions::default()
    };
    let mut h = Harness {
        screen,
        ..Harness::with_built_in_art()
    };
    h.ui = pyreal_horizon::ui::HorizonUi::new(
        std::sync::Arc::new(pyreal_horizon::art::Art::new(std::sync::Arc::new(
            pyreal_horizon::pieces::Pieces::built_in(),
        ))),
        options,
    );
    h.move_to(-50.0, -50.0);
    h.frame(state);
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    h.frame(state);
    h
}

fn window(h: &Harness, scale: f32, id: WindowId) -> Option<Rect> {
    h.ui.windows
        .rects(scale)
        .into_iter()
        .find(|(w, _)| *w == id)
        .map(|(_, r)| r)
}

/// The Filter button: the right-most square button over the grid.
fn filter_button(h: &Harness, scale: f32) -> Rect {
    let inventory = window(h, scale, WindowId::Inventory).expect("the inventory");
    h.input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 34.0 * scale).abs() < 0.5 && inventory.contains(r.x, r.y))
        .filter(|r| r.y < inventory.y + 120.0 * scale)
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .expect("the Filter button")
}

fn click_at(h: &mut Harness, state: &GameState, (x, y): (f32, f32)) {
    h.move_to(x, y);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

fn click_filter_button(h: &mut Harness, state: &GameState, scale: f32) {
    let b = filter_button(h, scale);
    click_at(h, state, (b.x + b.w / 2.0, b.y + b.h / 2.0));
}

#[test]
fn filter_items_opens_by_name_and_from_its_button_and_its_close_button_closes_it() {
    use pyreal_horizon::ui::kit::TITLE_BAR;
    assert_eq!(
        WindowId::from_name("filter-items"),
        Some(WindowId::FilterItems)
    );
    let state = carrying();
    for (scale, screen) in SCALES {
        let mut h = open_at(&state, scale, screen);
        click_filter_button(&mut h, &state, scale);
        let r = window(&h, scale, WindowId::FilterItems)
            .unwrap_or_else(|| panic!("{scale}: the button opens Filter Items"));
        assert!(
            r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen.0 && r.bottom() <= screen.1,
            "{scale}: {r:?} on the screen"
        );
        let bar = TITLE_BAR * scale;
        click_at(&mut h, &state, (r.right() - bar / 2.0, r.y + bar / 2.0));
        assert!(
            !h.ui.windows.is_open(WindowId::FilterItems),
            "{scale}: the close button closes it"
        );
        assert!(h.ui.windows.is_open(WindowId::Inventory), "{scale}");
        // The button opens it again, and closes it.
        click_filter_button(&mut h, &state, scale);
        assert!(h.ui.windows.is_open(WindowId::FilterItems), "{scale}");
        click_filter_button(&mut h, &state, scale);
        assert!(!h.ui.windows.is_open(WindowId::FilterItems), "{scale}");
    }
}

#[test]
fn escape_closes_filter_items_and_leaves_the_inventory_open() {
    use pyreal_horizon::ui::input::vk;
    let state = carrying();
    let mut h = open_at(&state, 1.0, (1920.0, 1080.0));
    click_filter_button(&mut h, &state, 1.0);
    assert!(h.ui.windows.is_open(WindowId::FilterItems));
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::FilterItems));
    assert!(h.ui.windows.is_open(WindowId::Inventory));
}

#[test]
fn escape_with_a_rules_list_open_closes_the_list_and_not_the_window() {
    use pyreal_horizon::ui::input::vk;
    let state = carrying();
    let mut h = open_at(&state, 1.0, (1920.0, 1080.0));
    h.ui.windows.pack_filter.rules = vec![Rule::new(Attr::Imbued)];
    click_filter_button(&mut h, &state, 1.0);
    let r = window(&h, 1.0, WindowId::FilterItems).expect("Filter Items");
    // The rule's first box: what it looks at.
    let attr = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .find(|b| (b.w - 170.0).abs() < 0.5 && r.contains(b.x, b.y))
        .expect("the rule's box");
    click_at(&mut h, &state, (attr.x + 20.0, attr.y + 10.0));
    let listed = h.list.quads.len();
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::FilterItems));
    assert!(h.list.quads.len() < listed, "the list closes");
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::FilterItems));
}

#[test]
fn filter_items_opens_beside_the_inventory_and_remembers_where_it_was_dragged() {
    use pyreal_horizon::ui::kit::TITLE_BAR;
    let state = carrying();
    for (scale, screen) in SCALES {
        let mut h = open_at(&state, scale, screen);
        let inventory = window(&h, scale, WindowId::Inventory).expect("the inventory");
        click_filter_button(&mut h, &state, scale);
        let r = window(&h, scale, WindowId::FilterItems).expect("Filter Items");
        assert!(
            r.right() <= inventory.x || r.x >= inventory.right(),
            "{scale}: {r:?} beside {inventory:?}"
        );
        assert!((r.right() - inventory.x).abs() < 20.0 * scale || r.x >= inventory.right());
        assert_eq!(r.y, inventory.y, "{scale}: level with the inventory");
        // Dragged by its title bar.
        let at = (r.x + r.w * 0.3, r.y + TITLE_BAR * scale / 2.0);
        h.move_to(at.0, at.1);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.move_to(at.0 - 40.0, at.1 + 30.0);
        h.frame(&state);
        h.release();
        h.frame(&state);
        let moved = window(&h, scale, WindowId::FilterItems).expect("Filter Items");
        assert_eq!((moved.x, moved.y), (r.x - 40.0, r.y + 30.0), "{scale}");
        // Closed and opened again, it stands where it was left.
        click_filter_button(&mut h, &state, scale);
        assert!(!h.ui.windows.is_open(WindowId::FilterItems));
        click_filter_button(&mut h, &state, scale);
        let again = window(&h, scale, WindowId::FilterItems).expect("Filter Items");
        assert_eq!((again.x, again.y), (moved.x, moved.y), "{scale}");
    }
}

#[test]
fn the_rules_filter_with_filter_items_open_or_closed() {
    let state = carrying();
    let mut h = open_at(&state, 1.0, (1920.0, 1080.0));
    h.ui.windows.pack_filter.rules = vec![Rule {
        attr: Attr::Kind,
        test: Test::Is,
        value: "armor".into(),
    }];
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::FilterItems));
    assert_eq!(verdict(&h, &state, SWORD), Verdict::Fail);
    assert_eq!(verdict(&h, &state, BOOTS), Verdict::Pass);
    click_filter_button(&mut h, &state, 1.0);
    assert!(h.ui.windows.is_open(WindowId::FilterItems));
    assert_eq!(verdict(&h, &state, SWORD), Verdict::Fail);
    assert_eq!(verdict(&h, &state, BOOTS), Verdict::Pass);
}

#[test]
fn many_rules_scroll_in_filter_items_which_keeps_its_size() {
    let state = carrying();
    let mut h = open_at(&state, 1.0, (1920.0, 1080.0));
    h.ui.windows.pack_filter.rules = vec![Rule::new(Attr::Imbued)];
    click_filter_button(&mut h, &state, 1.0);
    let one = window(&h, 1.0, WindowId::FilterItems).expect("Filter Items");
    h.ui.windows.pack_filter.rules = vec![Rule::new(Attr::Imbued); 8];
    h.frame(&state);
    h.frame(&state);
    let eight = window(&h, 1.0, WindowId::FilterItems).expect("Filter Items");
    assert_eq!(one, eight, "the window keeps its size");
    let rows = |h: &Harness| -> Vec<Rect> {
        h.input
            .nav
            .last
            .targets
            .iter()
            .map(|t| t.rect)
            .filter(|b| (b.w - 170.0).abs() < 0.5 && eight.contains(b.x, b.y))
            .collect()
    };
    let shown = rows(&h);
    assert!(shown.len() < 8, "{} rows shown of 8", shown.len());
    let first = shown.iter().map(|r| r.y).fold(f32::MAX, f32::min);
    h.move_to(eight.x + 100.0, eight.y + 100.0);
    for _ in 0..20 {
        h.input.wheel = -1.0;
        h.frame(&state);
    }
    h.frame(&state);
    let after = rows(&h);
    assert!(after.len() < 8, "{} rows shown of 8", after.len());
    assert!(
        after
            .iter()
            .all(|r| r.y >= first && r.bottom() <= eight.bottom()),
        "the rows stay inside the window"
    );
    assert_ne!(after, shown, "the wheel scrolls the rules");
    // Add Rule stays at the foot, inside the window.
    let add = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .find(|r| (r.w - 110.0).abs() < 0.5 && eight.contains(r.x, r.y))
        .expect("Add Rule");
    assert!(add.bottom() <= eight.bottom());
}

#[test]
fn the_pads_cancel_closes_filter_items() {
    use pyreal_horizon::ui::input::PadHints;
    let state = carrying();
    let mut h = open_at(&state, 1.0, (1920.0, 1080.0));
    h.input.pad.mode = Some(PadHints::Cursor);
    h.ui.windows.open(WindowId::FilterItems, 0.0);
    h.frame(&state);
    h.frame(&state);
    let r = window(&h, 1.0, WindowId::FilterItems).expect("Filter Items");
    h.input.pad.close = Some(r);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::FilterItems));
    assert!(h.ui.windows.is_open(WindowId::Inventory));
}

#[test]
fn filter_items_closes_with_the_inventory_and_opens_by_name_with_it() {
    let state = carrying();
    let mut h = open_at(&state, 1.0, (1920.0, 1080.0));
    click_filter_button(&mut h, &state, 1.0);
    assert!(h.ui.windows.is_open(WindowId::FilterItems));
    h.ui.windows.close(WindowId::Inventory);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::FilterItems));
    h.ui.windows.open_by_name("filter-items");
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Inventory));
    assert!(h.ui.windows.is_open(WindowId::FilterItems));
}

#[test]
fn a_test_picked_over_the_rules_below_changes_only_its_own_rule() {
    let state = carrying();
    let mut h = open(&state);
    let armor = Rule {
        attr: Attr::Kind,
        test: Test::Is,
        value: "armor".into(),
    };
    h.ui.windows.pack_filter.rules = vec![armor.clone(), armor.clone(), armor.clone()];
    h.ui.windows.open(WindowId::FilterItems, -1.0);
    h.frame(&state);
    h.frame(&state);
    let stops = |h: &Harness, w: f32| {
        let mut r: Vec<Rect> = h
            .input
            .nav
            .last
            .targets
            .iter()
            .map(|t| t.rect)
            .filter(|r| (r.w - w).abs() < 0.5 && (r.h - 26.0).abs() < 0.5)
            .collect();
        r.sort_by(|a, b| a.y.total_cmp(&b.y));
        r
    };
    let click = |h: &mut Harness, r: Rect| {
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
    };
    let tests = stops(&h, 104.0);
    assert_eq!(tests.len(), 3, "{tests:?}");
    click(&mut h, tests[0]);
    // The list, "is" and "is not", opens over the next rules' test boxes.
    let rows = stops(&h, 98.0);
    assert_eq!(rows.len(), 2, "{rows:?}");
    let middle = rows[1].y + rows[1].h / 2.0;
    assert!(tests[2].y < middle && middle < tests[2].bottom());
    click(&mut h, rows[1]);
    let picked: Vec<Test> =
        h.ui.windows
            .pack_filter
            .rules
            .iter()
            .map(|r| r.test)
            .collect();
    assert_eq!(picked, [Test::IsNot, Test::Is, Test::Is]);
}

#[test]
fn the_wheel_over_an_open_list_and_a_press_beside_it_leave_the_rules_alone() {
    let state = carrying();
    let mut h = open(&state);
    let armor = Rule {
        attr: Attr::Kind,
        test: Test::Is,
        value: "armor".into(),
    };
    h.ui.windows.pack_filter.rules = vec![armor; 12];
    h.ui.windows.open(WindowId::FilterItems, -1.0);
    h.frame(&state);
    h.frame(&state);
    let stops = |h: &Harness, w: f32| {
        let mut r: Vec<Rect> = h
            .input
            .nav
            .last
            .targets
            .iter()
            .map(|t| t.rect)
            .filter(|r| (r.w - w).abs() < 0.5 && (r.h - 26.0).abs() < 0.5)
            .collect();
        r.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
        r
    };
    let click = |h: &mut Harness, r: Rect| {
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
    };
    let first = stops(&h, 170.0)[0];
    click(&mut h, first);
    let rows = stops(&h, 164.0);
    assert!(rows.len() > 3, "{rows:?}");
    // The test boxes, beside the list of what a rule reads.
    let tests = stops(&h, 104.0);
    h.move_to(rows[2].x + rows[2].w / 2.0, rows[2].y + rows[2].h / 2.0);
    h.frame(&state);
    for _ in 0..3 {
        h.input.wheel = -1.0;
        h.frame(&state);
    }
    h.frame(&state);
    assert_eq!(stops(&h, 104.0), tests, "the rules stay put");
    assert!(!stops(&h, 164.0).is_empty(), "the list stays open");
    // The second rule's remove button, beside the list.
    let gone = stops(&h, 26.0);
    assert!(gone.len() >= 2, "{gone:?}");
    click(&mut h, gone[1]);
    assert!(stops(&h, 164.0).is_empty(), "the list closes");
    assert_eq!(
        h.ui.windows.pack_filter.rules.len(),
        12,
        "no rule is removed"
    );
}
