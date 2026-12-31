//! RynthSort's window over the sample packs: its keys ask the sorter, an item clicked or dragged
//! onto a side pack offers where it goes, and its sheets open one at a time.

use std::sync::Arc;

use pyreal_automation::rynth_sort::edits::Entry;
use pyreal_automation::rynth_sort::jobs::JobKind;
use pyreal_automation::rynth_sort::plan::Scope;
use pyreal_automation::rynth_sort::{kinds, ScreenAsk};
use pyreal_automation::sample_sort::{rules, SampleSort, FIRST, ITEMS, ME, POUCH, SACK};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::input::{vk, InputFrame};
use pyreal_horizon::ui::panels::automation::AutomationRequest;
use pyreal_horizon::ui::panels::rynth_sort::Sheet;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::HorizonUi;
use pyreal_primitives::ObjectId;

use crate::Harness;

const SAPPHIRE: u32 = FIRST + 1;
const HELM: u32 = FIRST + 7;
const APPLE: u32 = FIRST + 11;

/// The game's own icons for the sample items, in their order, and each one's item type.
const LOOKS: [(u32, u32); 16] = [
    (0x0600_2209, 0x80),
    (0x0600_2C9B, 0x800),
    (0x0600_1624, 0x1),
    (0x0600_1056, 0x1000),
    (0x0600_33A4, 0x4000_0000),
    (0x0600_103F, 0x20),
    (0x0600_229F, 0x40),
    (0x0600_1393, 0x2),
    (0x0600_2CAB, 0x800),
    (0x0600_2C9A, 0x800),
    (0x0600_10E6, 0x800),
    (0x0600_1049, 0x20),
    (0x0600_1056, 0x1000),
    (0x0600_32D0, 0x8_0000),
    (0x0600_33A4, 0x4000_0000),
    (0x0600_10B2, 0x8),
];

/// The sample character in the world, carrying the sample items.
fn state() -> GameState {
    let item = |id: u32, name: &str, icon: u32, kind: u32, stack: u32| Item {
        id: ObjectId(id),
        name: name.to_owned(),
        ac_icon: Some(icon),
        stack: (stack > 1).then_some(stack),
        decoration: Some(pyreal_client_contract::view::SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            ..Default::default()
        }),
        ..Item::default()
    };
    let inside = |pack: u32| -> Vec<Item> {
        (FIRST..)
            .zip(ITEMS.iter().zip(LOOKS))
            .filter(|(_, ((at, ..), _))| *at == pack)
            .map(|(id, ((_, name, _, stack), (icon, kind)))| item(id, name, icon, kind, *stack))
            .collect()
    };
    let side = |id, name| (item(id, name, 0x0600_1080, 0x200, 1), inside(id));
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        pack: inside(ME),
        side_packs: vec![
            side(SACK, "Sack"),
            side(POUCH, "Pouch"),
            side(pyreal_automation::sample_sort::SATCHEL, "Satchel"),
        ],
        ..GameState::default()
    }
}

fn labels(h: &Harness) -> Vec<&str> {
    let controls = &h.ui.windows.rynth_sort.controls;
    controls.iter().map(|(l, _)| l.as_str()).collect()
}

fn control(h: &Harness, label: &str) -> Rect {
    let controls = &h.ui.windows.rynth_sort.controls;
    controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(h)))
        .1
}

const fn middle(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(h: &mut Harness, state: &GameState, label: &str) -> Vec<UiRequest> {
    let (x, y) = middle(control(h, label));
    h.move_to(x, y);
    h.frame(state);
    h.press();
    let mut out = h.frame(state).requests;
    h.release();
    out.extend(h.frame(state).requests);
    out.extend(h.frame(state).requests);
    h.frame(state);
    out
}

/// What the window asked of the sorter since the last call, but for the layouts being fitted.
fn asked(h: &mut Harness) -> Vec<ScreenAsk> {
    let all = h.ui.windows.automation.take_requests();
    all.into_iter()
        .filter_map(|r| match r {
            AutomationRequest::Sort(a) if !matches!(a, ScreenAsk::WantLayouts(_)) => Some(a),
            _ => None,
        })
        .collect()
}

fn show(h: &mut Harness, sample: &SampleSort) {
    h.ui.windows.automation.view.sort = Some(Arc::new(sample.screen()));
}

/// The window open on `sample`, `w` by `ht` layout units.
fn opened(state: &GameState, sample: &SampleSort, size: (i32, i32)) -> Harness {
    open_in(Harness::with_built_in_art(), state, sample, size)
}

fn open_in(mut h: Harness, state: &GameState, sample: &SampleSort, size: (i32, i32)) -> Harness {
    show(&mut h, sample);
    h.frame(state);
    h.ui.windows.open(WindowId::RynthSort, 0.0);
    h.ui.windows.rynthai.state.prefs.sort = Some(size);
    let mut s = h.ui.windows.state(WindowId::RynthSort);
    s.pos = Some((20.0, 20.0));
    h.ui.windows.set_state(WindowId::RynthSort, s);
    for _ in 0..4 {
        h.frame(state);
    }
    let _ = asked(&mut h);
    h
}

const WIDE: (i32, i32) = (1180, 900);

#[test]
fn the_keys_ask_the_sorter() {
    let state = state();
    let mut h = opened(&state, &SampleSort::new(rules()), WIDE);
    assert_eq!(h.ui.windows.rynth_sort.sheet, None);
    click(&mut h, &state, "auto-sort");
    assert_eq!(asked(&mut h), [ScreenAsk::Auto(true)]);
    click(&mut h, &state, "sort now");
    assert_eq!(asked(&mut h), [ScreenAsk::Sort(Scope::All)]);
    click(&mut h, &state, "clean");
    assert_eq!(asked(&mut h), [ScreenAsk::Sort(Scope::Clean)]);
    assert!(
        !labels(&h).contains(&"put back"),
        "there is nothing to put back"
    );
    click(&mut h, &state, "fold all");
    assert_eq!(asked(&mut h), [ScreenAsk::FoldAll(true)]);
    let selected = click(&mut h, &state, "number 2");
    assert!(selected.contains(&UiRequest::Select(ObjectId(POUCH))));
    click(&mut h, &state, "rule 1 remove Gems");
    let removed = asked(&mut h);
    assert!(
        matches!(&removed[..], [ScreenAsk::RemoveChip { entry: Entry::Kind(k), .. }] if *k == kinds::GEM),
        "{removed:?}"
    );
}

#[test]
fn an_item_clicked_offers_the_packs_and_a_hold() {
    let state = state();
    let mut h = opened(&state, &SampleSort::new(rules()), WIDE);
    let apple = format!("tile {APPLE}");
    click(&mut h, &state, &apple);
    assert_eq!(h.ui.windows.rynth_sort.sheet, Some(Sheet::Item(APPLE)));
    assert!(asked(&mut h).is_empty(), "a click is no drag");
    // Its own pack takes no click.
    click(&mut h, &state, "send to 1");
    assert!(asked(&mut h).is_empty());
    click(&mut h, &state, "send to 2");
    assert_eq!(
        asked(&mut h),
        [ScreenAsk::MoveOnce {
            pack: 2,
            item: APPLE
        }]
    );
    assert_eq!(h.ui.windows.rynth_sort.sheet, None);
    click(&mut h, &state, &apple);
    click(&mut h, &state, "to main");
    assert_eq!(
        asked(&mut h),
        [ScreenAsk::MoveOnce {
            pack: 0,
            item: APPLE
        }]
    );
    click(&mut h, &state, &apple);
    click(&mut h, &state, "hold");
    assert_eq!(asked(&mut h), [ScreenAsk::Hold(APPLE)]);
}

/// Drags item `id` from its tile onto side pack `number`'s card.
fn drag(h: &mut Harness, state: &GameState, id: u32, number: usize) -> Vec<UiRequest> {
    let (x, y) = middle(control(h, &format!("tile {id}")));
    let (tx, ty) = middle(control(h, &format!("number {number}")));
    h.move_to(x, y);
    h.frame(state);
    h.press();
    let mut out = h.frame(state).requests;
    for t in [0.3, 0.7, 1.0, 1.0] {
        h.move_to(x + (tx - x) * t, y + (ty - y) * t);
        out.extend(h.frame(state).requests);
    }
    h.release();
    for _ in 0..4 {
        out.extend(h.frame(state).requests);
    }
    out
}

#[test]
fn an_item_dragged_onto_a_pack_offers_its_kind_its_name_or_only_itself() {
    let state = state();
    let mut h = opened(&state, &SampleSort::new(rules()), WIDE);
    let sent = drag(&mut h, &state, SAPPHIRE, 2);
    assert!(
        sent.is_empty(),
        "the game moves and selects nothing: {sent:?}"
    );
    assert_eq!(
        asked(&mut h),
        [ScreenAsk::Dragged(SAPPHIRE), ScreenAsk::Dropped(SAPPHIRE)]
    );
    assert_eq!(
        h.ui.windows.rynth_sort.sheet,
        Some(Sheet::Drop {
            item: SAPPHIRE,
            pack: POUCH
        })
    );
    let freed = ScreenAsk::Release {
        item: SAPPHIRE,
        say: false,
    };
    click(&mut h, &state, "drop kind");
    let kind = ScreenAsk::SendKind {
        pack: 2,
        class: kinds::GEM,
        overflow: false,
    };
    assert_eq!(asked(&mut h), [freed.clone(), kind]);
    drag(&mut h, &state, SAPPHIRE, 2);
    let _ = asked(&mut h);
    click(&mut h, &state, "drop name");
    let name = ScreenAsk::SendItem {
        pack: 2,
        item: SAPPHIRE,
    };
    assert_eq!(asked(&mut h), [freed, name]);
    drag(&mut h, &state, SAPPHIRE, 2);
    let _ = asked(&mut h);
    click(&mut h, &state, "drop once");
    let once = ScreenAsk::MoveOnce {
        pack: 2,
        item: SAPPHIRE,
    };
    assert_eq!(asked(&mut h), [once]);
}

#[test]
fn a_tile_says_how_many_only_for_a_stack() {
    let h = opened(&state(), &SampleSort::new(rules()), WIDE);
    let lines = &h.ui.windows.rynth_sort.lines;
    assert!(lines.iter().any(|l| l == "320"), "{lines:?}");
    // Pack 1's number is the only "1" drawn, beside the counts of moves and orphaned rules.
    let ones = lines.iter().filter(|l| *l == "1").count();
    assert!(ones <= 2, "{lines:?}");
}

#[test]
fn an_item_dragged_out_of_the_inventory_window_offers_the_same() {
    use pyreal_client_contract::view::DropTarget;
    use pyreal_horizon::ui::kit::Drop;
    let state = GameState {
        player_id: Some(ObjectId(ME)),
        ..state()
    };
    let mut h = opened(&state, &SampleSort::new(rules()), (560, 900));
    h.ui.windows.open(WindowId::Inventory, 0.0);
    let mut s = h.ui.windows.state(WindowId::Inventory);
    s.pos = Some((1200.0, 100.0));
    h.ui.windows.set_state(WindowId::Inventory, s);
    h.frame(&state);
    h.frame(&state);
    // The main pack's second slot holds the sapphire.
    let second = |t: &Option<Drop>| {
        matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 1, container, .. }))
            if container.0 == ME)
    };
    let slot = h.ui.drops.iter().rev().find(|(_, t)| second(t));
    let (x, y) = middle(slot.expect("the slot is on screen").0);
    let to = middle(control(&h, "number 1"));
    h.move_to(x, y);
    h.press();
    h.frame(&state);
    h.move_to(to.0, to.1);
    h.frame(&state);
    h.release();
    let mut sent = h.frame(&state).requests;
    sent.extend(h.frame(&state).requests);
    let drop = Sheet::Drop {
        item: SAPPHIRE,
        pack: SACK,
    };
    assert_eq!(h.ui.windows.rynth_sort.sheet, Some(drop));
    assert!(sent.is_empty(), "the game moves nothing: {sent:?}");
}

#[test]
fn an_item_let_go_over_its_own_pack_offers_nothing() {
    let state = state();
    let mut h = opened(&state, &SampleSort::new(rules()), WIDE);
    drag(&mut h, &state, APPLE, 1);
    assert_eq!(h.ui.windows.rynth_sort.sheet, None);
}

#[test]
fn a_rule_a_job_and_the_handy_list_ask_from_their_sheets() {
    let state = state();
    let mut h = opened(&state, &SampleSort::new(rules()), WIDE);
    click(&mut h, &state, "add 1");
    assert_eq!(h.ui.windows.rynth_sort.sheet, Some(Sheet::Rule(SACK)));
    // Its own kind is not offered again.
    assert!(!labels(&h).contains(&"kind Gems"));
    click(&mut h, &state, "add name");
    assert!(asked(&mut h).is_empty(), "nothing is typed yet");
    h.ui.windows.rynth_sort.rule_name = " Scarab ".into();
    h.frame(&state);
    click(&mut h, &state, "also name");
    let name = ScreenAsk::SendName {
        pack: 1,
        text: "Scarab".into(),
        overflow: true,
    };
    assert_eq!(asked(&mut h), [name]);
    click(&mut h, &state, "add 1");
    click(&mut h, &state, "overflow Spell components");
    let kind = ScreenAsk::SendKind {
        pack: 1,
        class: kinds::SPELL_COMPONENT,
        overflow: true,
    };
    assert_eq!(asked(&mut h), [kind]);
    click(&mut h, &state, "job 3");
    click(&mut h, &state, "job is Salvage");
    let job = ScreenAsk::SetJob {
        pack: 3,
        kind: Some(JobKind::Salvage),
        mule: String::new(),
    };
    assert_eq!(asked(&mut h), [job]);
    click(&mut h, &state, "empty all");
    assert_eq!(asked(&mut h), [ScreenAsk::Sort(Scope::Unpack(None))]);
    h.ui.windows.rynth_sort.show(Sheet::Handy);
    h.frame(&state);
    h.frame(&state);
    h.ui.windows.rynth_sort.handy_name = "Potion".into();
    h.frame(&state);
    click(&mut h, &state, "add handy name");
    let name = ScreenAsk::Handy {
        entry: Entry::Name("Potion".into()),
        add: true,
    };
    assert_eq!(asked(&mut h), [name]);
    // Escape closes the sheet and leaves the window open.
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.windows.rynth_sort.sheet, None);
    assert!(h.ui.windows.is_open(WindowId::RynthSort));
}

#[test]
fn the_layouts_open_once_for_a_character_with_no_rules() {
    let state = state();
    let mut sample = SampleSort::new(Vec::new());
    let mut h = opened(&state, &sample, WIDE);
    assert_eq!(h.ui.windows.rynth_sort.sheet, Some(Sheet::Layouts));
    sample.ask(ScreenAsk::WantLayouts(true), 100);
    show(&mut h, &sample);
    h.frame(&state);
    h.frame(&state);
    click(&mut h, &state, "layout Hunting");
    click(&mut h, &state, "use layout");
    assert_eq!(asked(&mut h), [ScreenAsk::UseLayout("Hunting")]);
    for _ in 0..3 {
        h.frame(&state);
    }
    assert_eq!(h.ui.windows.rynth_sort.sheet, None, "offered once");
}

#[test]
fn the_corner_sizes_the_window_and_the_size_is_kept() {
    let state = state();
    let mut h = opened(&state, &SampleSort::new(rules()), (980, 640));
    let rects = h.ui.windows.rects(1.0);
    let (_, r) = rects[rects.len() - 1];
    h.move_to(r.right() - 4.0, r.bottom() - 4.0);
    h.press();
    h.frame(&state);
    h.move_to(r.right() - 204.0, r.bottom() - 2000.0);
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.frame(&state);
    let kept = h.ui.windows.rynthai.state.prefs.sort;
    assert_eq!(kept, Some((780, 360)), "no smaller than its least");
}

/// A press beside a sheet closes it and presses nothing under it.
#[test]
fn a_press_beside_a_sheet_only_closes_it() {
    let state = state();
    let mut h = opened(&state, &SampleSort::new(rules()), WIDE);
    click(&mut h, &state, &format!("tile {HELM}"));
    click(&mut h, &state, "auto-sort");
    assert_eq!(h.ui.windows.rynth_sort.sheet, None);
    assert!(asked(&mut h).is_empty());
}

/// The window wide, narrow and with each sheet open, at 100% and 150%, into
/// `<PYREAL_UI_SHOTS>/rynth-sort-*.png`. With `PYREAL_TEST_DAT_DIR` the items have the game's own
/// pictures.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_rynth_sort_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    let Some(dir) = env("PYREAL_UI_SHOTS").map(std::path::PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = env("PYREAL_TEST_DAT_DIR").map(|d| {
        let d = std::path::PathBuf::from(d);
        Arc::new(pyreal_dat::RetailDatStore::open_dir(&d).expect("the data files open"))
    });
    let state = state();
    let mut sample = SampleSort::new(rules());
    sample.ask(ScreenAsk::Hold(APPLE), 60_000);
    let job = ScreenAsk::SetJob {
        pack: 3,
        kind: Some(JobKind::Salvage),
        mule: String::new(),
    };
    sample.ask(job, 61_000);
    sample.ask(ScreenAsk::WantLayouts(true), 62_000);
    let shots: [(&str, (i32, i32), Option<Sheet>); 8] = [
        ("wide", (1080, 660), None),
        ("medium", (700, 660), None),
        ("narrow", (420, 660), None),
        ("item", (980, 640), Some(Sheet::Item(APPLE))),
        (
            "drop",
            (980, 640),
            Some(Sheet::Drop {
                item: SAPPHIRE,
                pack: POUCH,
            }),
        ),
        ("rule", (980, 640), Some(Sheet::Rule(SACK))),
        ("layouts", (980, 640), Some(Sheet::Layouts)),
        ("handy", (980, 640), Some(Sheet::Handy)),
    ];
    for (percent, screen) in [(100_u8, (1200.0, 760.0)), (150, (1800.0, 1140.0))] {
        for (name, size, sheet) in shots {
            let art = Arc::new(Art::new(Arc::new(
                pyreal_horizon::pieces::Pieces::built_in(),
            )));
            if let Some(s) = &store {
                art.set_ac_store(Arc::clone(s));
            }
            let options = HorizonOptions {
                rynthsuite: true,
                scale: Some(f32::from(percent) / 100.0),
                ..HorizonOptions::default()
            };
            let h = Harness {
                ui: HorizonUi::new(Arc::clone(&art), options),
                list: DrawList::default(),
                input: InputFrame::default(),
                screen,
            };
            let mut h = open_in(h, &state, &sample, size);
            if let Some(sheet) = sheet {
                h.ui.windows.rynth_sort.previewed = Some("Everyday");
                h.ui.windows.rynth_sort.show(sheet);
            }
            for _ in 0..6 {
                h.frame(&state);
            }
            crate::ui_shots::write(
                &dir.join(format!("rynth-sort-{name}-{percent}.png")),
                &h,
                &art,
            );
        }
    }
}

#[test]
fn the_gear_opens_the_sorting_tab_of_rynthsuite_settings() {
    let state = state();
    let mut h = opened(&state, &SampleSort::new(rules()), WIDE);
    click(&mut h, &state, "settings");
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    assert_eq!(super::common::settings_tab(&h), "Sorting");
}
