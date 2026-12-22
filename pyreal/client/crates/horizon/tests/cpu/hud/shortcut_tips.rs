//! A shortcut's tooltip: an item on the shortcut bar shows the details an item tile in the packs
//! shows, asked about once as the pointer rests on it; a spell keeps its own tooltip, and an item
//! no longer carried says so.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::appraisals::Appraised;
use pyreal_horizon::ui::game::{ExaminePane, Examined, GameState, Item, Shortcut};
use pyreal_horizon::ui::panels::item_tip::DetailState;
use pyreal_primitives::ObjectId;

use crate::Harness;

const PLATE: ObjectId = ObjectId(0x8000_0700);
const SLOT: u32 = 4;

fn plate() -> Item {
    Item {
        id: PLATE,
        name: "Soldier's Breastplate".into(),
        stack: Some(1),
        equip_locations: 0x200,
        ..Item::default()
    }
}

fn shortcut_to(item: &Item) -> Shortcut {
    Shortcut {
        index: SLOT,
        name: item.name.clone(),
        object: Some(item.id),
        spell: None,
        ac_icon: None,
        cooldown: None,
        look: Some(item.clone()),
    }
}

/// The breastplate in the pack and on the shortcut bar.
fn carrying() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        pack: vec![plate()],
        shortcuts: vec![shortcut_to(&plate())],
        ..GameState::default()
    }
}

/// The breastplate's appraisal, of the Soldier's set when `set`.
fn appraised(set: bool) -> Appraised {
    let mut runs = vec![
        ("Value: 4,800".into(), false, 0),
        ("Armor Level: 220".into(), false, 0),
        ("Workmanship: Masterwork (8)".into(), false, 0),
        (
            "Spells: Impenetrability IV, Strength Self V".into(),
            false,
            0,
        ),
    ];
    if set {
        runs.push(("Set: Soldier's".into(), false, 0));
    }
    Appraised {
        id: PLATE,
        delivery: 1,
        success: true,
        detail: Examined {
            id: PLATE,
            pane: ExaminePane::Item,
            title: "Soldier's Breastplate".into(),
            runs,
            ..Examined::default()
        },
        ..Appraised::default()
    }
}

/// Items reaching the packs are not assessed on their own, so only the hover asks.
fn harness() -> Harness {
    Harness::new(pyreal_horizon::options::HorizonOptions {
        assess_looted: false,
        ..Default::default()
    })
}

fn slot_rect(h: &Harness, slot: u32) -> Rect {
    h.ui.hud
        .drop_slots
        .iter()
        .find(|(_, s)| *s == slot)
        .map(|(r, _)| *r)
        .expect("the slot is on screen")
}

/// The pointer resting on the shortcut for `frames` frames; every request made meanwhile.
fn rest_on_the_slot(h: &mut Harness, state: &GameState, frames: usize) -> Vec<UiRequest> {
    h.frame(state);
    let r = slot_rect(h, SLOT);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    (0..frames).flat_map(|_| h.frame(state).requests).collect()
}

fn appraisals_of(requests: &[UiRequest], id: ObjectId) -> usize {
    requests
        .iter()
        .filter(|r| **r == UiRequest::Appraise(id))
        .count()
}

fn lines(h: &Harness) -> Vec<String> {
    h.ui.windows.item_details()[0]
        .lines
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

#[test]
fn an_item_shortcut_is_assessed_once_and_shows_the_pack_s_item_details() {
    let mut h = harness();
    let mut state = carrying();
    // Two seconds of resting ask once.
    let asked = rest_on_the_slot(&mut h, &state, 120);
    assert_eq!(appraisals_of(&asked, PLATE), 1, "{asked:?}");
    let shown = h.ui.windows.item_details().to_vec();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].id, PLATE);
    assert_eq!(shown[0].state, DetailState::Assessing);
    assert!(
        h.ui.hud.shown_tip().is_none(),
        "the details stand in for the plain tooltip"
    );

    state.appraised = vec![appraised(false)];
    h.frame(&state);
    let shown = h.ui.windows.item_details().to_vec();
    assert_eq!(shown[0].state, DetailState::Ready);
    assert_eq!(shown[0].title, "Soldier's Breastplate");
    let lines = lines(&h);
    for want in [
        "Value: 4,800",
        "Armor Level: 220",
        "Workmanship: Masterwork (8)",
        "Spells: Impenetrability IV, Strength Self V",
    ] {
        assert!(lines.iter().any(|l| l == want), "{want} in {lines:?}");
    }
}

#[test]
fn a_set_item_s_shortcut_shows_its_set() {
    let mut h = harness();
    let mut state = carrying();
    state.appraised = vec![appraised(true)];
    rest_on_the_slot(&mut h, &state, 30);
    assert!(
        lines(&h).iter().any(|l| l == "Set: Soldier's"),
        "{:?}",
        lines(&h)
    );
}

#[test]
fn before_the_pointer_rests_an_unassessed_shortcut_shows_its_name() {
    let mut h = harness();
    let state = carrying();
    let asked = rest_on_the_slot(&mut h, &state, 3);
    assert_eq!(appraisals_of(&asked, PLATE), 0, "{asked:?}");
    assert!(h.ui.windows.item_details().is_empty());
    let (title, lines) = h.ui.hud.shown_tip().expect("the plain tooltip");
    assert_eq!(title, "Soldier's Breastplate");
    assert_eq!(lines, ["Shortcut"]);
}

#[test]
fn with_assess_on_hover_off_a_shortcut_asks_nothing_and_known_details_show() {
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        assess_on_hover: false,
        assess_looted: false,
        ..Default::default()
    });
    let mut state = carrying();
    let asked = rest_on_the_slot(&mut h, &state, 60);
    assert_eq!(appraisals_of(&asked, PLATE), 0, "{asked:?}");
    assert!(h.ui.windows.item_details().is_empty(), "the name alone");
    assert!(h.ui.hud.shown_tip().is_some());
    state.appraised = vec![appraised(false)];
    h.frame(&state);
    assert_eq!(h.ui.windows.item_details()[0].state, DetailState::Ready);
}

#[test]
fn a_spell_shortcut_keeps_its_own_tooltip() {
    let mut h = harness();
    let state = GameState {
        shortcuts: vec![Shortcut {
            index: SLOT,
            name: "Flame Bolt I".into(),
            object: None,
            spell: Some(27),
            ac_icon: None,
            cooldown: None,
            look: None,
        }],
        ..carrying()
    };
    let asked = rest_on_the_slot(&mut h, &state, 60);
    assert!(
        !asked.iter().any(|r| matches!(r, UiRequest::Appraise(_))),
        "{asked:?}"
    );
    assert!(h.ui.windows.item_details().is_empty());
    let (title, lines) = h.ui.hud.shown_tip().expect("its tooltip");
    assert_eq!(title, "Flame Bolt I");
    assert_eq!(lines, ["Shortcut"]);
}

#[test]
fn a_shortcut_to_an_item_no_longer_carried_says_so_and_asks_nothing() {
    let mut h = harness();
    let state = GameState {
        pack: Vec::new(),
        ..carrying()
    };
    let asked = rest_on_the_slot(&mut h, &state, 60);
    assert_eq!(appraisals_of(&asked, PLATE), 0, "{asked:?}");
    assert!(h.ui.windows.item_details().is_empty());
    let (title, lines) = h.ui.hud.shown_tip().expect("its tooltip");
    assert_eq!(title, "Soldier's Breastplate");
    assert_eq!(lines, ["Shortcut", "You are not carrying this item."]);
}

#[test]
fn a_shortcut_s_item_details_show_at_twice_the_scale() {
    let mut h = harness();
    h.ui.options.scale = Some(2.0);
    h.screen = (2560.0, 1440.0);
    let mut state = carrying();
    state.appraised = vec![appraised(false)];
    rest_on_the_slot(&mut h, &state, 30);
    assert_eq!(h.ui.windows.item_details()[0].id, PLATE);
    assert!(h.ui.hud.shown_tip().is_none());
}

#[test]
fn the_hotbars_moved_in_hud_layout_show_a_shortcut_s_item_details() {
    let dir = std::env::temp_dir().join(format!(
        "pyreal-horizon-shortcut-tips-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder");
    let file = dir.join("horizon-hud-Tester.txt");
    std::fs::write(&file, "hotbars 0.0 -300.0 1.00\n").expect("the layout");
    let mut h = Harness::with_built_in_art();
    h.ui.options.assess_looted = false;
    let mut state = carrying();
    state.appraised = vec![appraised(false)];
    h.frame(&state);
    let before = slot_rect(&h, SLOT);
    h.ui.hud.layout = pyreal_horizon::ui::layout::HudLayout::load(file);
    rest_on_the_slot(&mut h, &state, 30);
    assert!(slot_rect(&h, SLOT).y < before.y - 100.0, "the bar moved up");
    assert_eq!(h.ui.windows.item_details()[0].id, PLATE);
    let _ = std::fs::remove_dir_all(&dir);
}
