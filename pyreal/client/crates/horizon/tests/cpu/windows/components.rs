//! The Spellbook's Components tab: column labels, the count to warn at and the wanted count,
//! rows kept when none is carried, the warning on the HUD's status row, Fill Components at a
//! vendor that sells components, the wanted counts Pyreal keeps for a 1999 world, and the Mana
//! Stones under their own heading.

use pyreal_client_contract::combat_mode::MAGIC;
use pyreal_client_contract::view::{
    ComponentCategory, ComponentRow, ManaStoneRow, ShopRow, ShopView,
};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::kit::BODY_TOP;
use pyreal_horizon::ui::panels::component_watch::LowComponent;
use pyreal_horizon::ui::panels::{component_columns, component_filter_rect, WindowId};

use crate::Harness;

const LEAD_SCARAB: u32 = 691;
const PRISMATIC_TAPER: u32 = 20631;

fn settings_folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pyreal-horizon-components-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn row(wcid: u32, name: &str, owned: i64, desired: i32) -> ComponentRow {
    ComponentRow {
        wcid,
        name: name.into(),
        icon: None,
        owned,
        desired,
        object: None,
        tier: 0,
    }
}

fn caster() -> GameState {
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        combat_mode: MAGIC,
        components: vec![ComponentCategory {
            category: 0,
            rows: vec![row(LEAD_SCARAB, "Lead Scarab", 3, 10)],
        }],
        ..GameState::default()
    };
    state.world_services.era_ui.void_magic = true;
    state.world_services.features.spell_research = false;
    state
}

fn body(h: &Harness) -> Rect {
    let (x, y) =
        h.ui.windows
            .state(WindowId::Actions)
            .pos
            .expect("the window was drawn");
    let ((w, wh), _) = WindowId::Actions.geometry();
    Rect::new(x + 12.0, y + BODY_TOP, w - 24.0, wh - BODY_TOP - 10.0)
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.press();
    let mut requests = h.frame(state).requests;
    h.release();
    requests.extend(h.frame(state).requests);
    requests
}

/// The harness with the settings folder `dir`, the Spellbook open on its Components tab.
fn on_components(dir: &std::path::Path, state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.ui.hud.settings_dir = Some(dir.to_owned());
    h.frame(state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(state);
    }
    // The sixth tab (after the five schools), at the tabs' least width with no fonts.
    let b = body(&h);
    click(&mut h, state, (b.x + 66.0 * 5.0 + 35.0, b.y + 13.0));
    h
}

/// Row `i`'s parts, with no art (a scrollbar of 4 and its gap of 6).
fn columns(h: &Harness, i: usize) -> pyreal_horizon::ui::panels::ComponentColumns {
    component_columns(body(h), 1.0, 10.0, i, 0.0)
}

#[test]
fn the_columns_are_labelled_with_warn_at_and_wanted_explained() {
    let dir = settings_folder("labels");
    let state = caster();
    let mut h = on_components(&dir, &state);
    let c = columns(&h, 0);
    assert!(
        c.carried_label.bottom() <= c.row.y,
        "the labels sit over the rows"
    );
    assert!(c.carried.right() <= c.warn.x && c.warn_down.right() <= c.wanted.x);
    h.move_to(centre(c.warn_label).0, centre(c.warn_label).1);
    h.frame(&state);
    h.frame(&state);
    let tip = h.ui.windows.tip().map(|(t, _)| t.clone());
    assert_eq!(tip.as_deref(), Some("Warn At"));
}

#[test]
fn a_warning_typed_or_stepped_is_kept_with_the_character() {
    use pyreal_horizon::ui::input::vk;
    let dir = settings_folder("warn");
    let state = caster();
    let mut h = on_components(&dir, &state);
    let c = columns(&h, 0);
    click(&mut h, &state, centre(c.warn));
    h.input.chars = "25".chars().collect();
    h.frame(&state);
    h.input.keys = vec![vk::ENTER];
    let asked = h.frame(&state).requests;
    assert!(
        !asked
            .iter()
            .any(|r| matches!(r, UiRequest::SetDesiredComponentLevel { .. })),
        "a warning is Pyreal's own, not the game's: {asked:?}"
    );
    assert_eq!(h.ui.windows.component_watch.warn_at(LEAD_SCARAB), 25);
    click(&mut h, &state, centre(c.warn_up));
    assert_eq!(h.ui.windows.component_watch.warn_at(LEAD_SCARAB), 26);
    // Shift-click steps ten, down and back up, and the minus is on the number's left.
    assert!(c.warn_down.right() <= c.warn.x && c.warn.right() <= c.warn_up.x);
    h.input.shift = true;
    click(&mut h, &state, centre(c.warn_down));
    assert_eq!(h.ui.windows.component_watch.warn_at(LEAD_SCARAB), 16);
    click(&mut h, &state, centre(c.warn_up));
    h.input.shift = false;
    assert_eq!(h.ui.windows.component_watch.warn_at(LEAD_SCARAB), 26);
    let mut again = pyreal_horizon::ui::panels::component_watch::ComponentWatch::default();
    again.load_for(Some(&dir), &state.address, &state.name);
    assert_eq!(
        again.warn_at(LEAD_SCARAB),
        26,
        "kept in the settings folder"
    );
    // The wanted count beside it is still the game's.
    assert!(
        click(&mut h, &state, centre(c.up)).contains(&UiRequest::SetDesiredComponentLevel {
            wcid: LEAD_SCARAB,
            level: 11
        })
    );
}

/// Clicks the Show All Components box.
fn flip_the_box(h: &mut Harness, state: &GameState) {
    let foot = component_filter_rect(body(h), 1.0);
    click(h, state, (foot.x + 18.0, foot.y + foot.h / 2.0));
}

#[test]
fn a_component_carried_none_of_stays_listed_when_kept() {
    let dir = settings_folder("kept");
    let mut state = caster();
    state.components_kept = vec![(5, row(PRISMATIC_TAPER, "Prismatic Taper", 0, 250))];
    let mut h = on_components(&dir, &state);
    assert!(
        h.ui.windows.component_watch.tracked_only(true, true),
        "listed with the box clear"
    );
    // The second row is the taper's: its wanted count can still be changed.
    let c = columns(&h, 1);
    assert!(
        click(&mut h, &state, centre(c.down)).contains(&UiRequest::SetDesiredComponentLevel {
            wcid: PRISMATIC_TAPER,
            level: 249
        })
    );
}

#[test]
fn a_low_component_shows_beside_the_effects_and_a_click_opens_the_components() {
    let mut state = caster();
    state.low_components = vec![LowComponent {
        wcid: LEAD_SCARAB,
        name: "Lead Scarab".into(),
        icon: None,
        carried: 3,
        warn: 5,
    }];
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    // With no effects in force, the first icon of the status row: 260 from the right, 32 square.
    let icon = Rect::new(1920.0 - 260.0 - 32.0, 44.0, 32.0, 32.0);
    h.move_to(centre(icon).0, centre(icon).1);
    h.frame(&state);
    let (title, lines) = h.ui.hud.shown_tip().expect("its tooltip");
    assert_eq!(title, "Lead Scarab");
    assert_eq!(lines[0], "You have 3 left.");
    assert!(!h.ui.windows.is_open(WindowId::Actions));
    click(&mut h, &state, centre(icon));
    assert!(h.ui.windows.is_open(WindowId::Actions));
    for _ in 0..12 {
        h.frame(&state);
    }
    // It opened on the Components tab: the first row's up arrow asks for one more wanted.
    let c = columns(&h, 0);
    assert!(
        click(&mut h, &state, centre(c.up)).contains(&UiRequest::SetDesiredComponentLevel {
            wcid: LEAD_SCARAB,
            level: 11
        })
    );
    state.low_components.clear();
    h.move_to(centre(icon).0, centre(icon).1);
    h.frame(&state);
    assert!(
        h.ui.hud.shown_tip().is_none_or(|(t, _)| t != "Lead Scarab"),
        "nothing low, nothing shown"
    );
}

fn at_a_mage(sells_components: bool) -> GameState {
    GameState {
        shop: Some(ShopView {
            open: true,
            stock: vec![ShopRow {
                item: pyreal_primitives::ObjectId(0x8000_0101),
                name: "Prismatic Taper".into(),
                amount: -1,
                ..ShopRow::default()
            }],
            sells_components,
            ..ShopView::default()
        }),
        ..caster()
    }
}

/// The vendor's Fill Components button, the one 130 by 22 in its window.
fn fill_components(h: &Harness) -> Option<Rect> {
    let inside =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Vendor)
            .map(|(_, r)| r)?;
    h.input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 130.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
        .find(|r| inside.contains(r.x, r.y))
}

#[test]
fn fill_components_shows_where_components_are_sold_and_fills_the_list() {
    let state = at_a_mage(true);
    let mut h = Harness::new(Default::default());
    h.ui.windows.open(WindowId::Vendor, -1.0);
    for _ in 0..3 {
        h.frame(&state);
    }
    let button = fill_components(&h).expect("the button shows at a component vendor");
    let asked = click(&mut h, &state, centre(button));
    assert!(
        asked.contains(&UiRequest::VendorFillComponents {
            category: None,
            max_price: 0
        }),
        "{asked:?}"
    );
    let elsewhere = at_a_mage(false);
    h.frame(&elsewhere);
    h.frame(&elsewhere);
    assert!(fill_components(&h).is_none(), "not where none are sold");
}

#[test]
fn a_1999_world_s_wanted_counts_are_kept_and_given_back_after_the_description() {
    let dir = settings_folder("wire1999");
    let mut state = caster();
    state.address = "127.0.0.1:9030".into();
    state.wire_1999 = true;
    let file = dir.join(pyreal_horizon::ui::panels::component_watch::file_name(
        &state.address,
        &state.name,
    ));
    std::fs::write(&file, "691 0 50\n").unwrap();
    let mut h = Harness::new(Default::default());
    h.ui.hud.settings_dir = Some(dir.clone());
    assert!(
        h.frame(&state).requests.is_empty(),
        "nothing before the description"
    );
    state.player_desc_serial = Some(1);
    let asked = h.frame(&state).requests;
    assert!(
        asked.contains(&UiRequest::SetDesiredComponentLevel {
            wcid: LEAD_SCARAB,
            level: 50
        }),
        "{asked:?}"
    );
    assert!(h.frame(&state).requests.is_empty(), "given back once");
    // The game's count changes; the file follows it.
    state.desired_components = vec![(LEAD_SCARAB, 70)];
    h.frame(&state);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "691 0 70\n");
    // A world whose server keeps them is left to.
    let mut later = caster();
    later.player_desc_serial = Some(1);
    let mut h = Harness::new(Default::default());
    h.ui.hud.settings_dir = Some(dir);
    std::fs::write(
        h.ui.hud.settings_dir.as_ref().unwrap().join(
            pyreal_horizon::ui::panels::component_watch::file_name(&later.address, &later.name),
        ),
        "691 0 50\n",
    )
    .unwrap();
    assert!(h.frame(&later).requests.is_empty());
}

/// Two scarabs listed, Lead over Iron.
fn two_rows() -> GameState {
    let mut state = caster();
    state.components[0]
        .rows
        .push(row(IRON_SCARAB, "Iron Scarab", 7, 20));
    state.components[0].rows.sort_by(|a, b| a.name.cmp(&b.name));
    state
}

const IRON_SCARAB: u32 = 689;

fn type_into(h: &mut Harness, state: &GameState, field: Rect, text: &str) -> Vec<UiRequest> {
    let mut asked = click(h, state, centre(field));
    h.input.chars = text.chars().collect();
    asked.extend(h.frame(state).requests);
    asked
}

#[test]
fn a_count_typed_is_set_when_a_box_drawn_before_it_takes_the_keyboard() {
    let dir = settings_folder("handover");
    let state = two_rows();
    let mut h = on_components(&dir, &state);
    // Rows by name: Iron Scarab first, Lead Scarab second.
    let (iron, lead) = (columns(&h, 0), columns(&h, 1));
    type_into(&mut h, &state, lead.wanted, "64");
    // The same row's warning box, drawn before the wanted box, takes the keyboard.
    let asked = type_into(&mut h, &state, lead.warn, "9");
    assert!(
        asked.contains(&UiRequest::SetDesiredComponentLevel {
            wcid: LEAD_SCARAB,
            level: 64
        }),
        "the wanted count typed is set: {asked:?}"
    );
    // A box in the row above takes it from the warning box.
    let asked = type_into(&mut h, &state, iron.wanted, "33");
    assert_eq!(
        h.ui.windows.component_watch.warn_at(LEAD_SCARAB),
        9,
        "the warning typed is kept: {asked:?}"
    );
    // A click on nothing sets the last one.
    let b = body(&h);
    let away = click(&mut h, &state, (b.x + 100.0, b.bottom() - 20.0));
    assert!(
        away.contains(&UiRequest::SetDesiredComponentLevel {
            wcid: IRON_SCARAB,
            level: 33
        }),
        "{away:?}"
    );
}

#[test]
fn a_count_typed_is_set_when_a_box_drawn_after_it_takes_the_keyboard() {
    let dir = settings_folder("handover-later");
    let state = two_rows();
    let mut h = on_components(&dir, &state);
    let (iron, lead) = (columns(&h, 0), columns(&h, 1));
    type_into(&mut h, &state, iron.warn, "12");
    let asked = type_into(&mut h, &state, lead.wanted, "80");
    assert_eq!(
        h.ui.windows.component_watch.warn_at(IRON_SCARAB),
        12,
        "{asked:?}"
    );
    h.input.keys = vec![pyreal_horizon::ui::input::vk::ENTER];
    assert!(h
        .frame(&state)
        .requests
        .contains(&UiRequest::SetDesiredComponentLevel {
            wcid: LEAD_SCARAB,
            level: 80
        }));
}

/// A caster whose world lists the Lead Scarab carried with `wanted`, and the Iron Scarab and the
/// Prismatic Taper carried none of.
fn in_a_world(wanted: i32) -> GameState {
    let mut state = caster();
    state.components[0].rows[0].desired = wanted;
    state.player_desc_serial = Some(1);
    state.components_in_world = vec![
        ComponentCategory {
            category: 0,
            rows: vec![
                row(LEAD_SCARAB, "Lead Scarab", 3, wanted),
                row(IRON_SCARAB, "Iron Scarab", 0, 0),
            ],
        },
        ComponentCategory {
            category: 5,
            rows: vec![row(PRISMATIC_TAPER, "Prismatic Taper", 0, 0)],
        },
    ];
    state
}

#[test]
fn the_box_clear_lists_the_tracked_components_and_is_kept_with_the_character() {
    let dir = settings_folder("box");
    let state = in_a_world(10);
    let mut h = on_components(&dir, &state);
    let watch = &mut h.ui.windows.component_watch;
    assert!(
        watch.tracked_only(true, true),
        "clear with a component tracked"
    );
    assert_eq!(watch.tracked_choice(), None, "nothing set by the player");
    // Clear, the Lead Scarab with its wanted count is the one row.
    let (second, third) = (centre(columns(&h, 1).up), centre(columns(&h, 2).up));
    assert!(click(&mut h, &state, second).is_empty());
    flip_the_box(&mut h, &state);
    assert_eq!(h.ui.windows.component_watch.tracked_choice(), Some(false));
    // Ticked, the Iron Scarab carried none of is the second row and its wanted count can be set.
    assert!(
        click(&mut h, &state, second).contains(&UiRequest::SetDesiredComponentLevel {
            wcid: IRON_SCARAB,
            level: 1
        })
    );
    assert!(
        click(&mut h, &state, third).contains(&UiRequest::SetDesiredComponentLevel {
            wcid: PRISMATIC_TAPER,
            level: 1
        })
    );
    // Kept with the character: a new client for the same character starts ticked.
    let mut h = on_components(&dir, &state);
    assert!(!h.ui.windows.component_watch.tracked_only(true, true));
}

#[test]
fn the_box_shows_ticked_with_nothing_tracked_though_it_was_kept_clear() {
    let dir = settings_folder("kept-clear");
    let state = in_a_world(0);
    let file = dir.join(pyreal_horizon::ui::panels::component_watch::file_name(
        &state.address,
        &state.name,
    ));
    std::fs::write(&file, "tracked 1\n").unwrap();
    let mut h = on_components(&dir, &state);
    assert_eq!(h.ui.windows.component_watch.tracked_choice(), Some(true));
    let second = centre(columns(&h, 1).up);
    assert!(
        click(&mut h, &state, second).contains(&UiRequest::SetDesiredComponentLevel {
            wcid: IRON_SCARAB,
            level: 1
        }),
        "the world's components are listed"
    );
    // That count set, the list stays whole; a new login lists it alone.
    let mut counted = in_a_world(0);
    counted.components_in_world[0].rows[1].desired = 1;
    let third = centre(columns(&h, 2).up);
    assert!(!click(&mut h, &counted, third).is_empty());
    let mut h = on_components(&dir, &counted);
    assert!(click(&mut h, &counted, third).is_empty());
    let first = centre(columns(&h, 0).up);
    assert!(
        click(&mut h, &counted, first).contains(&UiRequest::SetDesiredComponentLevel {
            wcid: IRON_SCARAB,
            level: 2
        })
    );
}

#[test]
fn the_box_starts_ticked_when_nothing_is_tracked() {
    let dir = settings_folder("untracked");
    let state = in_a_world(0);
    let mut h = on_components(&dir, &state);
    assert!(!h.ui.windows.component_watch.tracked_only(true, true));
    assert_eq!(h.ui.windows.component_watch.tracked_choice(), None);
    let second = centre(columns(&h, 1).up);
    assert!(
        click(&mut h, &state, second).contains(&UiRequest::SetDesiredComponentLevel {
            wcid: IRON_SCARAB,
            level: 1
        }),
        "the world's components are listed"
    );
}

const MANA_STONE: u32 = 2435;
const TITAN_CHARGE: u32 = 9060;

/// One component wanted, and two kinds of Mana Stone: three carried with one filled, and none.
fn with_stones(wanted: i32) -> GameState {
    let mut state = caster();
    state.player_desc_serial = Some(1);
    state.mana_stones = vec![
        ManaStoneRow {
            row: row(MANA_STONE, "Mana Stone", 3, wanted),
            filled: 1,
        },
        ManaStoneRow {
            row: row(TITAN_CHARGE, "Titan Mana Charge", 0, 0),
            filled: 0,
        },
    ];
    if wanted > 0 {
        state.mana_stones_wanted = vec![(MANA_STONE, wanted)];
    }
    state
}

#[test]
fn mana_stones_follow_the_components_under_a_heading_and_ask_for_their_own_count() {
    let dir = settings_folder("stones");
    let state = with_stones(0);
    let mut h = on_components(&dir, &state);
    // The Lead Scarab has a wanted count, so the box starts clear and no stone is listed.
    let (heading, first, second) = (columns(&h, 1), columns(&h, 2), columns(&h, 3));
    assert!(click(&mut h, &state, centre(first.up)).is_empty());
    flip_the_box(&mut h, &state);
    assert!(
        click(&mut h, &state, centre(heading.up)).is_empty(),
        "the heading is no row"
    );
    let ask = |wcid, level| vec![UiRequest::SetManaStoneWanted { wcid, level }];
    assert_eq!(
        click(&mut h, &state, centre(first.up)),
        ask(MANA_STONE, 1),
        "never the count the server keeps for components"
    );
    let typed = type_into(&mut h, &state, second.wanted, "12");
    assert!(typed.is_empty(), "{typed:?}");
    h.input.keys = vec![pyreal_horizon::ui::input::vk::ENTER];
    assert_eq!(h.frame(&state).requests, ask(TITAN_CHARGE, 12));
    // The tooltip on the carried count tells the filled ones apart.
    h.move_to(centre(first.carried).0, centre(first.carried).1);
    h.frame(&state);
    h.frame(&state);
    let tip = h.ui.windows.tip().cloned();
    assert_eq!(
        tip,
        Some(("Mana Stone".into(), vec!["1 filled and 2 empty.".into()]))
    );
}

#[test]
fn a_mana_stone_with_a_count_is_listed_with_the_box_clear_and_its_count_outlives_the_login() {
    let dir = settings_folder("stones-kept");
    let mut state = with_stones(0);
    state.components[0].rows[0].desired = 0;
    let mut h = on_components(&dir, &state);
    let kept = with_stones(5);
    h.frame(&kept);
    // The next login gives the count back once the description comes, before the game has it.
    state.player_desc_serial = None;
    let mut h = Harness::new(Default::default());
    h.ui.hud.settings_dir = Some(dir.clone());
    assert!(h.frame(&state).requests.is_empty());
    state.player_desc_serial = Some(1);
    assert_eq!(
        h.frame(&state).requests,
        [UiRequest::SetManaStoneWanted {
            wcid: MANA_STONE,
            level: 5
        }]
    );
    // Clear, the box leaves the stone with the count alone, under its heading.
    let mut kept = kept;
    kept.components[0].rows[0].desired = 0;
    let mut h = on_components(&dir, &kept);
    let (first, second) = (centre(columns(&h, 1).up), centre(columns(&h, 2).up));
    assert_eq!(
        click(&mut h, &kept, first),
        [UiRequest::SetManaStoneWanted {
            wcid: MANA_STONE,
            level: 6
        }]
    );
    assert!(click(&mut h, &kept, second).is_empty());
}

/// A caster with more components than the tab shows at once, each with both counts set.
pub(crate) fn many_rows() -> GameState {
    let mut state = caster();
    state.components[0].rows = (0..30)
        .map(|i| row(LEAD_SCARAB + i, &format!("Scarab {i}"), 3, 10))
        .collect();
    state
}

/// The Components tab's number boxes' minus and plus boxes in sight among the pad's `targets`,
/// at scale `k` in the window's `inside`.
fn step_boxes(targets: &[pyreal_ui_kit::nav::Target], inside: Rect, k: f32) -> Vec<Rect> {
    let list = pyreal_horizon::ui::panels::component_list_rect(inside, k);
    targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - r.h).abs() < 1.0 && (r.h - 28.0 * k).abs() < 1.5)
        .filter(|r| list.contains(centre(*r).0, centre(*r).1))
        .collect()
}

/// The window's body in its frame `r`.
fn inside(r: Rect, k: f32) -> Rect {
    Rect::new(
        r.x + 12.0 * k,
        r.y + BODY_TOP * k,
        r.w - 24.0 * k,
        r.h - (BODY_TOP + 10.0) * k,
    )
}

/// The tooltip on a count's minus and plus is whole and over the rows drawn after it, on the first
/// rows in sight and the last, at `scale` on a `screen` it fits, with the window in the open and
/// in the screen's corner.
fn step_tips_are_whole(scale: f32, screen: (f32, f32)) {
    let state = many_rows();
    let mut h = Harness::with_built_in_art();
    h.ui.options.scale = Some(scale);
    h.screen = screen;
    h.frame(&state);
    for r in &state.components[0].rows {
        h.ui.windows.component_watch.set_warn(r.wcid, 5);
    }
    h.ui.windows
        .ask(pyreal_horizon::ui::panels::info::Ask::Components, 0.0);
    let k = h.ui.layout_scale(screen);
    assert!((k - scale).abs() < 0.01, "drawn at {k}");
    let ((w, wh), _) = WindowId::Actions.geometry();
    for pos in [(200.0, 100.0), (screen.0 / k - w, screen.1 / k - wh)] {
        let mut s = h.ui.windows.state(WindowId::Actions);
        s.pos = Some(pos);
        h.ui.windows.set_state(WindowId::Actions, s);
        h.move_to(1.0, 1.0);
        for _ in 0..3 {
            h.frame(&state);
        }
        let at =
            h.ui.windows
                .rects(k)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Actions)
                .map(|(_, r)| r)
                .expect("the Spellbook");
        let boxes = step_boxes(&h.input.nav.last.targets, inside(at, k), k);
        assert!(boxes.len() >= 16, "{boxes:?}");
        for b in boxes[..8].iter().chain(&boxes[boxes.len() - 8..]) {
            h.move_to(centre(*b).0, centre(*b).1);
            h.frame(&state);
            let ground = h.tooltip_over_all(&format!("{pos:?} {b:?}"));
            assert!(ground.w > 100.0 * k, "{ground:?} holds the whole line");
        }
    }
}

#[test]
fn a_step_boxs_tooltip_is_whole_and_over_every_row() {
    step_tips_are_whole(1.0, (1920.0, 1080.0));
}

#[test]
fn a_step_boxs_tooltip_is_whole_at_one_and_a_half_times_the_size() {
    step_tips_are_whole(1.5, (2880.0, 1620.0));
}

#[test]
fn a_step_boxs_tooltip_is_whole_at_twice_the_size() {
    step_tips_are_whole(2.0, (3840.0, 2160.0));
}

/// The same in a window of its own, which the tooltip stays on.
#[test]
fn a_step_boxs_tooltip_is_whole_in_a_popped_out_spellbook() {
    use super::popout::{hosted_frame, pane, popped};
    let state = GameState {
        connected: true,
        ..many_rows()
    };
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    h.frame(&state);
    for r in &state.components[0].rows {
        h.ui.windows.component_watch.set_warn(r.wcid, 5);
    }
    h.ui.windows
        .ask(pyreal_horizon::ui::panels::info::Ask::Components, 0.0);
    h.frame(&state);
    popped(&mut h, &state, WindowId::Actions);
    let p = pane(&mut h, WindowId::Actions);
    #[allow(clippy::cast_precision_loss)]
    let screen = (p.size.0 as f32, p.size.1 as f32);
    let body = inside(Rect::new(0.0, 0.0, screen.0, screen.1), 1.0);
    let boxes = step_boxes(&p.input.nav.last.targets, body, 1.0);
    assert!(boxes.len() >= 16, "{boxes:?}");
    for b in boxes[..8].iter().chain(&boxes[boxes.len() - 8..]).copied() {
        pane(&mut h, WindowId::Actions).input.mouse = centre(b);
        hosted_frame(&mut h, &state);
        let list = &pane(&mut h, WindowId::Actions).list;
        let ground = crate::tooltip_over_all(list, screen, &format!("popped out {b:?}"));
        assert!(ground.w > 100.0, "{ground:?} holds the whole line");
    }
}
