//! Windows over windows: a press, a hover or the wheel goes only to what is on top under the
//! pointer, never to a window, list, menu, box or HUD piece it covers.

use pyreal_client_contract::view::{DropTarget, ItemRunKind, SlotDecoration};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item, Modifiers, Skill};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::options::OpenMenu;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const FIRST_SCROLL: u32 = 0x8000_0501;

fn scroll(i: u32) -> Item {
    Item {
        id: ObjectId(FIRST_SCROLL + i),
        name: format!("Scroll of Heal Self {i}"),
        stack: Some(1),
        wcid: 0x501 + i,
        decoration: Some(SlotDecoration {
            obj_type: item_type::WRITABLE,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    }
}

/// Two scrolls of unknown spells carried, and forty trained skills with the experience to raise
/// each of them.
fn state() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        pack: (0..2).map(scroll).collect(),
        unknown_scrolls: (0..2).map(|i| ObjectId(FIRST_SCROLL + i)).collect(),
        learnable_scrolls: pyreal_client_contract::view::LearnableScrolls {
            read: (0..2).map(|i| ObjectId(FIRST_SCROLL + i)).collect(),
            ..Default::default()
        },
        unassigned_xp: 10_000_000,
        skills: (0..40)
            .map(|i| Skill {
                name: format!("Skill {i}"),
                value: 100,
                modifiers: Modifiers::of(100, 100, 0),
                training: 2,
                id: 6 + i,
                cost: 100,
                cost_10: 1000,
                ..Skill::default()
            })
            .collect(),
        ..GameState::default()
    }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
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

fn right_click(h: &mut Harness, state: &GameState, r: Rect) {
    let (x, y) = centre(r);
    h.move_to(x, y);
    h.frame(state);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(state);
    h.frame(state);
}

/// A left click on the middle of `r`, the pointer resting there a frame first; what the frames
/// asked for.
fn click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    let (x, y) = centre(r);
    h.move_to(x, y);
    let mut asked = h.frame(state).requests;
    h.press();
    asked.extend(h.frame(state).requests);
    h.release();
    asked.extend(h.frame(state).requests);
    asked.extend(h.frame(state).requests);
    asked
}

/// The open item menu's rows, top to bottom.
fn menu_rows(h: &Harness) -> Vec<Rect> {
    let menu = h.ui.windows.pad_box.expect("the menu is open");
    let mut rows: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.h - 26.0).abs() < 0.5 && menu.contains(r.x + 1.0, r.y + 1.0))
        .collect();
    rows.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
    rows
}

/// The character window on its skills.
fn character_on_skills(s: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(s);
    h.frame(s);
    let snap = h.input.nav.last.clone();
    let bar = snap
        .tabs_in(snap.layers.len())
        .expect("the character window's tabs are noted");
    h.input.pad.tab_step = Some((bar, 1));
    h.frame(s);
    h.frame(s);
    h
}

/// The character window on its skills, `over` opened after it.
fn character_under(s: &GameState, over: WindowId) -> Harness {
    let mut h = character_on_skills(s);
    h.ui.windows.open(over, 0.0);
    h.frame(s);
    h.frame(s);
    h
}

/// The skills' "+1" buttons, top to bottom, as the character window last drew them.
fn raise_buttons(h: &Harness) -> Vec<Rect> {
    let character = window(h, WindowId::Character);
    let mut ones: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 32.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
        .filter(|r| character.contains(r.x, r.y))
        .collect();
    ones.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
    ones
}

fn window(h: &Harness, id: WindowId) -> Rect {
    h.ui.windows
        .rects(1.0)
        .into_iter()
        .find(|(w, _)| *w == id)
        .map(|(_, r)| r)
        .expect("the window is open")
}

/// Move window `id` by `by` pixels.
fn move_window(h: &mut Harness, s: &GameState, id: WindowId, by: (f32, f32)) {
    let r = window(h, id);
    let mut st = h.ui.windows.state(id);
    st.pos = Some((r.x + by.0, r.y + by.1));
    h.ui.windows.set_state(id, st);
    h.frame(s);
    h.frame(s);
}

/// The third skill's "+1", wherever the character window stands: found with nothing over it,
/// since a covered control is not offered to the pad's focus.
fn raise_button(h: &Harness) -> Rect {
    let s = state();
    let alone = character_on_skills(&s);
    let at = window(&alone, WindowId::Character);
    let r = raise_buttons(&alone)[2];
    let now = window(h, WindowId::Character);
    Rect::new(r.x - at.x + now.x, r.y - at.y + now.y, r.w, r.h)
}

/// Move the character window so the middle of a skill's "+1" is at `at`: the third skill's, or
/// a lower one's where that keeps the window on the screen.
fn raise_under(h: &mut Harness, s: &GameState, at: (f32, f32)) -> Rect {
    let r = raise_button(h);
    let character = window(h, WindowId::Character);
    let fits = |r: Rect| {
        let (x, y) = centre(r);
        let top = character.y + at.1 - y;
        top >= 0.0 && top + character.h <= h.screen.1 && character.x + at.0 - x >= 0.0
    };
    let row = (0..8)
        .map(|n| r.offset(0.0, 26.0 * n as f32))
        .find(|r| fits(*r))
        .expect("a row that keeps the window on the screen");
    let (x, y) = centre(row);
    move_window(h, s, WindowId::Character, (at.0 - x, at.1 - y));
    let moved = window(h, WindowId::Character);
    let raise = row.offset(moved.x - character.x, moved.y - character.y);
    assert!(
        raise.contains(at.0, at.1),
        "the raise button is under the spot"
    );
    raise
}

fn raises(asked: &[UiRequest]) -> bool {
    asked
        .iter()
        .any(|r| matches!(r, UiRequest::TrainSkill { .. }))
}

/// The tooltip the windows show with the pointer resting at `at`.
fn tip_at(h: &mut Harness, s: &GameState, at: (f32, f32)) -> Option<String> {
    h.move_to(at.0, at.1);
    h.frame(s);
    h.frame(s);
    h.ui.windows.tip().map(|(title, _)| title.clone())
}

/// What stands over a raise button takes the press and the hover; the button raises nothing and
/// shows no tooltip.
fn assert_nothing_raised(asked: &[UiRequest], tip: Option<&String>) {
    assert!(!raises(asked), "the press went through: {asked:?}");
    assert!(
        !tip.is_some_and(|t| t.starts_with("Raise")),
        "the raise button under it showed its tooltip: {tip:?}"
    );
}

#[test]
fn the_learn_all_new_spells_question_s_read_over_a_raise_button_reads_and_raises_nothing() {
    let s = state();
    let mut h = character_under(&s, WindowId::Inventory);
    let scroll = slot(&h, 0);
    right_click(&mut h, &s, scroll);
    let learn = menu_rows(&h)[1];
    click(&mut h, &s, learn);
    assert!(h.ui.windows.group_asked.is_some(), "the question is up");
    // Its first button is Read; the third skill's "+1" put under it.
    let mut buttons: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| r.h < 40.0)
        .collect();
    buttons.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
    assert_eq!(buttons.len(), 2, "Read and Cancel: {buttons:?}");
    let read = buttons[0];
    raise_under(&mut h, &s, centre(read));
    assert!(
        h.ui.windows.group_asked.is_some(),
        "the question is still up"
    );
    let tip = tip_at(&mut h, &s, centre(read));
    let asked = click(&mut h, &s, read);
    assert_nothing_raised(&asked, tip.as_ref());
    assert!(
        asked.iter().any(|r| matches!(
            r,
            UiRequest::ItemRun {
                kind: ItemRunKind::Learn,
                ..
            }
        )),
        "Read took the press: {asked:?}"
    );
}

#[test]
fn the_learn_all_new_spells_row_over_a_raise_button_asks_and_raises_nothing() {
    let s = state();
    let mut h = character_under(&s, WindowId::Inventory);
    // The menu opened once to find where its row stands, then the raise button put under it.
    let scroll = slot(&h, 0);
    right_click(&mut h, &s, scroll);
    let learn = menu_rows(&h)[1];
    raise_under(&mut h, &s, centre(learn));
    assert!(h.ui.windows.item_menu.is_some(), "the menu is still open");
    let tip = tip_at(&mut h, &s, centre(learn));
    let asked = click(&mut h, &s, learn);
    assert_nothing_raised(&asked, tip.as_ref());
    assert!(h.ui.windows.group_asked.is_some(), "the row took the press");
}

#[test]
fn a_question_box_keeps_the_wheel_from_the_list_under_it() {
    let s = state();
    let mut h = character_under(&s, WindowId::Inventory);
    let before = raise_buttons(&h);
    let scroll = slot(&h, 0);
    right_click(&mut h, &s, scroll);
    let learn = menu_rows(&h)[1];
    click(&mut h, &s, learn);
    assert!(h.ui.windows.group_asked.is_some(), "the question is up");
    // The wheel over the skills' list, under the box's dimmed ground.
    let (x, y) = centre(before[1]);
    h.move_to(x - 60.0, y);
    h.input.wheel = -3.0;
    h.frame(&s);
    h.frame(&s);
    h.ui.windows.group_asked = None;
    h.frame(&s);
    h.frame(&s);
    assert_eq!(raise_buttons(&h), before, "the list under the box scrolled");
    // The control: with no box up, the same wheel scrolls it.
    h.input.wheel = -3.0;
    h.frame(&s);
    h.frame(&s);
    assert_ne!(raise_buttons(&h), before, "the wheel scrolls the list");
}

#[test]
fn a_settings_list_hanging_past_its_window_takes_the_press_from_the_window_under_it() {
    let s = state();
    let mut h = character_under(&s, WindowId::Options);
    let settings = window(&h, WindowId::Options);
    // A list open from a box at the foot of the window, hanging past its bottom edge, far enough
    // in that a skill's "+1" can be put under it.
    let anchor = Rect::new(settings.x + 100.0, settings.bottom() - 40.0, 220.0, 24.0);
    h.ui.windows.options_page.menu = Some(OpenMenu {
        key: "Test".into(),
        anchor,
        names: (0..6).map(|i| format!("Choice {i}")).collect(),
        tips: Vec::new(),
        at: 0,
        top: 0,
    });
    h.frame(&s);
    // Its fifth row, below the window's edge.
    let row = Rect::new(
        anchor.x + 3.0,
        anchor.bottom() + 5.0 + 4.0 * 24.0,
        214.0,
        24.0,
    );
    assert!(row.y > settings.bottom(), "the row is past the window");
    raise_under(&mut h, &s, centre(row));
    assert!(
        h.ui.windows.options_page.menu.is_some(),
        "the list is still open"
    );
    let tip = tip_at(&mut h, &s, centre(row));
    let asked = click(&mut h, &s, row);
    assert_nothing_raised(&asked, tip.as_ref());
    assert!(
        h.ui.windows.options_page.menu.is_none(),
        "the row took the press"
    );
    assert_eq!(
        h.ui.windows.rects(1.0).last().map(|(w, _)| *w),
        Some(WindowId::Options),
        "the press on the list raised the window under it"
    );
}

#[test]
fn a_window_over_another_takes_the_press_and_the_hover_where_it_covers_it() {
    let s = state();
    let mut h = character_under(&s, WindowId::Inventory);
    let inventory = window(&h, WindowId::Inventory);
    // An empty spot near the inventory's foot, the raise button under it.
    let spot = (inventory.x + 30.0, inventory.y + 300.0);
    raise_under(&mut h, &s, spot);
    let tip = tip_at(&mut h, &s, spot);
    let asked = click(&mut h, &s, Rect::new(spot.0 - 1.0, spot.1 - 1.0, 2.0, 2.0));
    assert_nothing_raised(&asked, tip.as_ref());
    // The control: with the inventory moved off it, the same press raises.
    move_window(&mut h, &s, WindowId::Inventory, (600.0, 0.0));
    let raise = raise_button(&h);
    assert!(raises(&click(&mut h, &s, raise)), "the button raises");
}

#[test]
fn a_drop_on_a_window_over_the_shortcut_bar_makes_no_shortcut() {
    let s = state();
    let mut h = Harness::with_built_in_art();
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(&s);
    h.frame(&s);
    let shortcut =
        h.ui.hud
            .drop_slots
            .iter()
            .find(|(_, n)| *n == 3)
            .map(|(r, _)| *r)
            .expect("shortcut slot 3 is on screen");
    // The inventory moved so its lower left corner is over the shortcut slot.
    let inventory = window(&h, WindowId::Inventory);
    let (sx, sy) = centre(shortcut);
    move_window(
        &mut h,
        &s,
        WindowId::Inventory,
        (sx - 20.0 - inventory.x, sy + 20.0 - inventory.bottom()),
    );
    assert!(window(&h, WindowId::Inventory).contains(sx, sy));
    let from = centre(slot(&h, 0));
    h.move_to(from.0, from.1);
    h.press();
    h.frame(&s);
    h.move_to(sx, sy);
    h.frame(&s);
    h.release();
    let asked = h.frame(&s).requests;
    assert!(
        !asked.iter().any(|r| matches!(
            r,
            UiRequest::DragDrop {
                target: DropTarget::ShortcutSlot(_),
                ..
            }
        )),
        "the drop went through the window to the shortcut bar: {asked:?}"
    );
}

/// The middle of the main menu's System button, found by its tooltip along the menu bar.
fn system_button(h: &mut Harness, s: &GameState) -> (f32, f32) {
    let y = h.screen.1 - 14.0 - 24.0;
    let mut x = 1500.0;
    while x < h.screen.0 - 10.0 {
        h.move_to(x, y);
        h.frame(s);
        h.frame(s);
        if h.ui
            .hud
            .shown_tip()
            .is_some_and(|(t, _)| t.starts_with("System"))
        {
            return (x + 8.0, y);
        }
        x += 4.0;
    }
    panic!("no System button on the bar");
}

/// Shortcut slot `n` as the HUD last laid it out.
fn shortcut_slot(h: &Harness, n: u32) -> Rect {
    h.ui.hud
        .drop_slots
        .iter()
        .find(|(_, i)| *i == n)
        .map(|(r, _)| *r)
        .expect("the shortcut slot is on screen")
}

#[test]
fn the_main_menu_s_list_takes_the_press_from_the_shortcut_bar_under_it() {
    const SWORD: ObjectId = ObjectId(0x8000_0042);
    let mut h = Harness::with_built_in_art();
    h.frame(&state());
    // The bar's last slot holds a shortcut.
    let last =
        h.ui.hud
            .drop_slots
            .iter()
            .max_by(|a, b| a.0.x.partial_cmp(&b.0.x).unwrap())
            .map(|(_, n)| *n)
            .expect("the shortcut bar");
    let s = GameState {
        shortcuts: vec![pyreal_horizon::ui::game::Shortcut {
            index: last,
            name: "Sword".into(),
            object: Some(SWORD),
            spell: None,
            ac_icon: None,
            cooldown: None,
            look: None,
        }],
        ..state()
    };
    let (x, y) = system_button(&mut h, &s);
    click(&mut h, &s, Rect::new(x - 1.0, y - 1.0, 2.0, 2.0));
    let menu_key = pyreal_horizon::ui::surface::menu(pyreal_horizon::ui::on_top::BAR_MENU).key;
    let open = |h: &Harness| {
        h.input
            .popups_last
            .iter()
            .find(|p| p.by.key == menu_key)
            .map(|p| p.rect)
    };
    let menu = open(&h).expect("System's list is open");
    // The shortcut bar moved so its last slot is under the list's first row.
    let row = Rect::new(menu.x, menu.y + 12.0, menu.w, 26.0);
    let (sx, sy) = centre(shortcut_slot(&h, last));
    let (rx, ry) = centre(row);
    h.ui.hud.layout.placements.insert(
        "hotbars".into(),
        pyreal_horizon::ui::layout::Placement {
            dx: rx - sx,
            dy: ry - sy,
            scale: 1.0,
        },
    );
    h.frame(&s);
    h.frame(&s);
    assert!(
        shortcut_slot(&h, last).contains(rx, ry),
        "the slot is under the row"
    );
    assert!(open(&h).is_some(), "the list is still open");
    let asked = click(&mut h, &s, row);
    assert!(
        !asked
            .iter()
            .any(|r| matches!(r, UiRequest::Select(id) | UiRequest::Use(id) if *id == SWORD)),
        "the press went through to the shortcut: {asked:?}"
    );
    assert!(
        open(&h).is_none(),
        "the row took the press and closed the list"
    );
}
