//! Tidy Pack: the inventory's Tidy button, the pack menu's row and the key, what they ask for,
//! Stop, and the tidy ending when the pack it works on closes.

use pyreal_client_contract::actions::pyreal::TIDY_PACK;
use pyreal_client_contract::view::{
    DropTarget, ItemRunKind, ItemRunProgress, ItemStep, SlotDecoration,
};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const SACK: ObjectId = ObjectId(0x8000_0500);

fn item(id: u32, name: &str, obj_type: u32, wcid: u32, stack: Option<u32>) -> Item {
    Item {
        id: ObjectId(id),
        name: name.into(),
        stack,
        wcid,
        decoration: Some(SlotDecoration {
            obj_type,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    }
}

/// A main pack out of order with two part stacks of scarabs, and a sack holding two things.
fn carrying() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        main_pack: Some(item(ME.0, "Tester", 0, 1, None)),
        pack: vec![
            item(
                0x8000_0401,
                "Scarab",
                item_type::SPELL_COMPONENTS,
                691,
                Some(4),
            ),
            item(0x8000_0402, "Bronze Helm", item_type::ARMOR, 77, None),
            item(
                0x8000_0403,
                "Scarab",
                item_type::SPELL_COMPONENTS,
                691,
                Some(20),
            ),
            item(0x8000_0404, "Axe", item_type::MELEE_WEAPON, 78, None),
        ],
        side_packs: vec![(
            Item {
                container: true,
                ..item(SACK.0, "Sack", item_type::CONTAINER, 166, None)
            },
            vec![
                item(0x8000_0501, "Ruby", item_type::GEM, 90, Some(1)),
                item(0x8000_0502, "Axe", item_type::MELEE_WEAPON, 78, None),
            ],
        )],
        ..GameState::default()
    }
}

fn open(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    h.frame(state);
    h
}

fn click(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.press();
    let mut requests = h.frame(state).requests;
    h.release();
    requests.extend(h.frame(state).requests);
    requests
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// Where the inventory's Tidy button is: the point along its head whose tooltip names it.
fn tidy_button(h: &mut Harness, state: &GameState) -> (f32, f32) {
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Inventory)
            .map(|(_, r)| r)
            .expect("the inventory is open");
    let mut y = r.y;
    while y < r.y + 90.0 {
        let mut x = r.right() - 440.0;
        while x < r.right() - 20.0 {
            h.move_to(x, y);
            h.frame(state);
            if h.ui
                .windows
                .tip()
                .is_some_and(|(title, _)| title == "Tidy Pack")
            {
                return (x, y);
            }
            x += 8.0;
        }
        y += 4.0;
    }
    panic!("no Tidy button at the inventory's head");
}

fn tidy_steps(requests: &[UiRequest]) -> Option<&[ItemStep]> {
    requests.iter().find_map(|r| match r {
        UiRequest::ItemRun {
            kind: ItemRunKind::Tidy,
            steps,
        } => Some(steps.as_slice()),
        _ => None,
    })
}

fn going() -> Option<ItemRunProgress> {
    Some(ItemRunProgress {
        kind: ItemRunKind::Tidy,
        done: 1,
        total: 5,
    })
}

#[test]
fn the_tidy_button_tidies_the_open_pack_merging_first_and_reads_stop_while_it_goes() {
    let mut state = carrying();
    let mut h = open(&state);
    let at = tidy_button(&mut h, &state);
    let asked = click(&mut h, &state, at);
    let steps = tidy_steps(&asked).expect("a tidy was asked for");
    assert_eq!(
        steps[0],
        ItemStep::Merge {
            item: ObjectId(0x8000_0401),
            into: ObjectId(0x8000_0403),
        }
    );
    let order: Vec<u32> = steps[1..]
        .iter()
        .map(|s| match s {
            ItemStep::Arrange { item, container } if *container == ME => item.0,
            other => panic!("only arranging after the merge: {other:?}"),
        })
        .collect();
    assert_eq!(order, [0x8000_0404, 0x8000_0402, 0x8000_0403, 0x8000_0401]);
    // While it goes the button stops it, as Loot All's does.
    state.item_run = going();
    h.frame(&state);
    let asked = click(&mut h, &state, at);
    assert!(asked.contains(&UiRequest::StopItemRun), "{asked:?}");
    let (_, lines) = h.ui.windows.tip().unwrap();
    assert_eq!(lines, &["Stops tidying this pack."]);
}

#[test]
fn a_tidy_stops_when_the_inventory_closes() {
    let mut state = carrying();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    // The key opens the inventory when it is shut, and tidies the pack it shows.
    h.input.actions.push(TIDY_PACK.0);
    let asked = h.frame(&state).requests;
    assert!(h.ui.windows.is_open(WindowId::Inventory));
    assert!(tidy_steps(&asked).is_some(), "{asked:?}");
    // The game begins it a frame later; nothing stops it while the pack stays open.
    let asked = h.frame(&state).requests;
    assert!(!asked.contains(&UiRequest::StopItemRun), "{asked:?}");
    state.item_run = going();
    let asked = h.frame(&state).requests;
    assert!(!asked.contains(&UiRequest::StopItemRun), "{asked:?}");
    h.ui.windows.toggle(WindowId::Inventory, h.ui.time);
    let asked = h.frame(&state).requests;
    assert!(asked.contains(&UiRequest::StopItemRun), "{asked:?}");
}

#[test]
fn a_tidy_stops_when_another_pack_is_opened_and_a_sort_run_is_left_alone() {
    let mut state = carrying();
    let mut h = open(&state);
    let at = tidy_button(&mut h, &state);
    assert!(tidy_steps(&click(&mut h, &state, at)).is_some());
    state.item_run = going();
    h.frame(&state);
    let sack =
        h.ui.drops
            .iter()
            .find(|(_, t)| matches!(t, Some(Drop::Target(DropTarget::Container(c))) if *c == SACK))
            .map(|(r, _)| *r)
            .expect("the sack's tile");
    let asked = click(&mut h, &state, centre(sack));
    assert!(asked.contains(&UiRequest::StopItemRun), "{asked:?}");
    // A loot sorting run going is not the tidy's to stop.
    state.item_run = Some(ItemRunProgress {
        kind: ItemRunKind::Sort,
        done: 0,
        total: 2,
    });
    h.ui.windows.toggle(WindowId::Inventory, h.ui.time);
    for _ in 0..3 {
        let asked = h.frame(&state).requests;
        assert!(!asked.contains(&UiRequest::StopItemRun), "{asked:?}");
    }
}

#[test]
fn a_side_packs_menu_tidies_that_pack() {
    let state = carrying();
    let mut h = open(&state);
    let sack =
        h.ui.drops
            .iter()
            .find(|(_, t)| matches!(t, Some(Drop::Target(DropTarget::Container(c))) if *c == SACK))
            .map(|(r, _)| *r)
            .expect("the sack's tile");
    h.move_to(centre(sack).0, centre(sack).1);
    h.frame(&state);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(&state);
    let menu = h.ui.windows.item_menu.clone().expect("the sack's menu");
    assert_eq!(menu.item.id, SACK);
    h.frame(&state);
    let snap = h.input.nav.last.clone();
    let top = snap.layers.len();
    assert_eq!(snap.layers[top - 1].name, "Item Menu");
    let last = snap
        .targets
        .iter()
        .filter(|t| t.layer == top && t.rect.w > 100.0)
        .map(|t| t.rect)
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .expect("the menu's rows");
    let asked = click(&mut h, &state, centre(last));
    let steps = tidy_steps(&asked).expect("the last row tidies the sack");
    assert_eq!(
        steps,
        [
            ItemStep::Arrange {
                item: ObjectId(0x8000_0502),
                container: SACK,
            },
            ItemStep::Arrange {
                item: ObjectId(0x8000_0501),
                container: SACK,
            },
        ]
    );
}

#[test]
fn a_tidy_first_sends_what_a_sorting_rule_names_to_its_pack() {
    use pyreal_horizon::ui::panels::sort::SortBy;
    let state = carrying();
    let mut h = open(&state);
    h.ui.windows
        .sort_rules
        .set(SACK, SortBy::Kind(item_type::SPELL_COMPONENTS));
    // With loot sorting off, the tidy keeps to its pack.
    h.ui.windows.sort_loot = false;
    let Some(UiRequest::ItemRun { steps, .. }) = h.ui.windows.tidy_request(&state, 0) else {
        panic!("a tidy");
    };
    assert!(steps.iter().all(|s| !matches!(s, ItemStep::Move { .. })));
    h.ui.windows.sort_loot = true;
    let Some(UiRequest::ItemRun { steps, .. }) = h.ui.windows.tidy_request(&state, 0) else {
        panic!("a tidy");
    };
    let scarabs = [ObjectId(0x8000_0401), ObjectId(0x8000_0403)];
    assert_eq!(
        steps[..2],
        scarabs.map(|item| ItemStep::Move {
            item,
            container: SACK
        })
    );
    // The scarabs leave, so the rest is only put in order.
    assert_eq!(
        steps[2..],
        [0x8000_0404, 0x8000_0402].map(|i| ItemStep::Arrange {
            item: ObjectId(i),
            container: ME
        })
    );
    // Tidying the sack moves nothing out of it: no rule sends its things elsewhere.
    let Some(UiRequest::ItemRun { steps, .. }) = h.ui.windows.tidy_request(&state, 1) else {
        panic!("a tidy");
    };
    assert!(steps.iter().all(|s| !matches!(s, ItemStep::Move { .. })));
}

#[test]
fn a_world_that_turns_tidy_pack_off_has_no_tidy_and_the_key_reaches_the_interface() {
    let mut state = carrying();
    assert!(pyreal_horizon::ui::takes_action(TIDY_PACK.0));
    let h = open(&state);
    assert!(h.ui.windows.tidy_request(&state, 0).is_some());
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy
        .features
        .insert("tidy_pack".into(), pyreal_plugin_api::FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    assert!(h.ui.windows.tidy_request(&state, 0).is_none());
    assert!(h.ui.windows.tidy_request(&state, 1).is_none());
    // Nor while another run or Loot All goes.
    let mut busy = carrying();
    busy.looting_all = true;
    assert!(h.ui.windows.tidy_request(&busy, 0).is_none());
}

/// The broom's Use RynthSort for Tidy Pack: the click and the key ask RynthSort to sort, a
/// right-click opens its window, and nothing is tidied.
#[test]
fn the_broom_is_rynthsorts_where_the_player_chose_it() {
    let state = carrying();
    let mut h = open(&state);
    let at = tidy_button(&mut h, &state);
    assert!(
        tidy_steps(&click(&mut h, &state, at)).is_some(),
        "Pyreal's own to begin with"
    );
    h.ui.options.rynthsort_bags = true;
    h.move_to(at.0, at.1);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.windows.tip().expect("a tip").0, "RynthSort");
    h.press();
    let mut out = h.frame(&state);
    h.release();
    let after = h.frame(&state);
    out.chat.extend(after.chat);
    out.requests.extend(after.requests);
    assert_eq!(out.chat, ["/rsort now"]);
    assert!(tidy_steps(&out.requests).is_none());
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.pressed[1] = false;
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::RynthSort));
    h.ui.windows.close(WindowId::RynthSort);
    let mut out = pyreal_horizon::ui::Outcome::default();
    h.ui.windows.tidy_key(&state, 0.0, &mut out);
    assert_eq!(out.chat, ["/rsort now"]);
    // With RynthSuite off the broom is Pyreal's again.
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    assert!(tidy_steps(&click(&mut h, &state, at)).is_some());
}

#[test]
fn the_tidy_tooltip_lists_what_it_does_and_a_long_entry_hangs_under_its_text() {
    use pyreal_horizon::ui::panels::tidy::tip_lines;
    use pyreal_ui_kit::widgets::TOOLTIP_BULLET;
    let state = carrying();
    let mut h = open(&state);
    tidy_button(&mut h, &state);
    let (title, lines) = h.ui.windows.tip().unwrap();
    assert_eq!(title, "Tidy Pack");
    assert_eq!(lines, &tip_lines());
    assert!(!lines[0].starts_with(TOOLTIP_BULLET));
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.starts_with(TOOLTIP_BULLET))
            .count(),
        6
    );
    // Broken to a narrow measure, an entry's later lines stand under its text, past the bullet;
    // a plain line's do not.
    let art = pyreal_horizon::art::Art::new(std::sync::Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    ));
    let mut list = pyreal_horizon::draw::DrawList::default();
    let p = pyreal_horizon::ui::paint::Painter {
        list: &mut list,
        art: &art,
        scale: 1.0,
        screen: (1920.0, 1080.0),
        fade: 1.0,
    };
    let body = pyreal_horizon::ui::paint::TextStyle::new(
        pyreal_horizon::art::Family::Body,
        12.0,
        0xFFFF_FFFF,
    );
    let hang = p.measure(&body, TOOLTIP_BULLET);
    assert!(hang > 2.0);
    let rows = pyreal_ui_kit::widgets::tooltip_rows(&p, &body, lines, 160.0);
    assert!(rows.len() > lines.len(), "the lines wrap: {rows:?}");
    let first_entry = rows
        .iter()
        .position(|(l, _)| l.starts_with(TOOLTIP_BULLET))
        .unwrap();
    assert!(first_entry > 1, "the opening line wraps too: {rows:?}");
    assert!(rows[..first_entry].iter().all(|(_, x)| *x == 0.0));
    for (l, x) in &rows[first_entry..] {
        if l.starts_with(TOOLTIP_BULLET) {
            assert!(*x == 0.0, "{rows:?}");
        } else {
            assert!((*x - hang).abs() < 0.01, "{rows:?}");
        }
    }
    assert!(rows[first_entry..].iter().any(|(_, x)| *x > 0.0));
}

#[test]
fn the_keep_junk_and_filter_tooltips_say_what_each_button_does() {
    use pyreal_client_contract::actions::pyreal::{MARK_JUNK, MARK_KEEP};
    use pyreal_horizon::ui::game::{KeyBindingsView, KeyRow, Target};
    use pyreal_horizon::ui::panels::marks::{mark_tip, Mark};
    use pyreal_ui_kit::widgets::TOOLTIP_BULLET;
    let row = |action: u32, key: &str| KeyRow {
        map: 0,
        action,
        group: 3,
        caption: String::new(),
        keys: vec![key.into()],
        changed: false,
    };
    let state = GameState {
        target: Some(Target {
            id: ObjectId(0x8000_0404),
            name: "Axe".into(),
            ..Target::default()
        }),
        key_bindings: Some(KeyBindingsView {
            rows: vec![row(MARK_KEEP.0, "Ctrl+K"), row(MARK_JUNK.0, "Ctrl+J")],
            capture: None,
            refused: None,
        }),
        ..carrying()
    };
    let mut h = open(&state);
    // The square buttons in the inventory's heading.
    let mut squares: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 34.0).abs() < 0.5 && (r.h - 26.0).abs() < 0.5)
        .collect();
    // Not the Loot Sorting button at the foot.
    let top = squares.iter().map(|r| r.y).fold(f32::MAX, f32::min);
    squares.retain(|r| (r.y - top).abs() < 0.5);
    squares.sort_by(|a, b| a.x.total_cmp(&b.x));
    // Tidy, Keep, Junk, then Filter after the search box.
    assert_eq!(squares.len(), 4, "{squares:?}");
    for (r, mark, key) in [
        (squares[1], Mark::Keep, "Ctrl+K"),
        (squares[2], Mark::Junk, "Ctrl+J"),
    ] {
        h.move_to(centre(r).0, centre(r).1);
        h.frame(&state);
        let (title, lines) = h.ui.windows.tip().unwrap();
        assert_eq!(title, &format!("Mark as {}", mark.name()));
        assert_eq!(lines[0], format!("Marks Axe as {}.", mark.name()));
        assert_eq!(&lines[1..], &mark_tip(mark, Some(key))[..]);
        assert!(lines[1..].iter().all(|l| l.starts_with(TOOLTIP_BULLET)));
        assert!(lines.contains(&format!("{TOOLTIP_BULLET}{key} does the same.")));
    }
    // Filter, at the right, says what it opens and how many rules are on.
    h.move_to(centre(squares[3]).0, centre(squares[3]).1);
    h.frame(&state);
    let (title, lines) = h.ui.windows.tip().unwrap();
    assert_eq!(title, "Filter");
    assert_eq!(
        lines,
        &pyreal_horizon::ui::panels::pack_filter::filter_tip(0, false)
    );
    assert_eq!(lines.last().unwrap(), "No rules are on.");
    assert_eq!(
        pyreal_horizon::ui::panels::pack_filter::filter_tip(2, true)
            .last()
            .unwrap(),
        "2 rules are on."
    );
    // With no key bound, the list leaves the key out.
    assert!(!mark_tip(Mark::Keep, None)
        .iter()
        .any(|l| l.contains("does the same")));
    assert!(mark_tip(Mark::Junk, None)
        .iter()
        .any(|l| l.contains("Add Junk")));
    assert!(mark_tip(Mark::Keep, None)
        .iter()
        .any(|l| l.contains("asks before")));
}
