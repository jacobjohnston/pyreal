//! Item details on hover: resting the pointer on an item in a pack for 200 ms asks the game to
//! appraise it once in that hover, the tooltip shows what came back or says plainly that the
//! appraisal failed, and with Shift held the item is shown beside what is worn in its place, its
//! differences marked.

use pyreal_client_contract::view::DropTarget;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::appraisals::{Appraised, Stat, StatKind};
use pyreal_horizon::ui::game::{ExaminePane, Examined, GameState, Item};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::item_tip::{Comparison, DetailState};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const NEW_HELM: ObjectId = ObjectId(0x8000_0020);
const OLD_HELM: ObjectId = ObjectId(0x8000_0021);
/// The head's place, as a helm is worn.
const HEAD: u32 = 0x1;

fn helm(id: ObjectId, name: &str, worn: u32) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(1),
        worn,
        equip_locations: HEAD,
        ..Item::default()
    }
}

fn carrying() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(ME),
        pack: vec![helm(NEW_HELM, "Steel Helm", 0)],
        equipped: vec![helm(OLD_HELM, "Leather Cap", HEAD)],
        ..GameState::default()
    }
}

fn appraised(id: ObjectId, title: &str, success: bool, armor: f64) -> Appraised {
    Appraised {
        id,
        delivery: 1,
        success,
        detail: Examined {
            id,
            pane: ExaminePane::Item,
            title: title.into(),
            runs: vec![
                ("Value: 1,200".into(), false, 0),
                ("Burden: 250".into(), true, 0),
                ("Workmanship: Well-crafted (6)".into(), false, 0),
                ("Spells: Impenetrability II".into(), false, 0),
            ],
            ..Examined::default()
        },
        stats: vec![
            Stat::plain(StatKind::ArmorLevel, armor),
            Stat::plain(StatKind::Burden, 250.0),
        ],
        ..Appraised::default()
    }
}

/// The inventory open, and the middle of its first slot.
fn first_slot(h: &mut Harness, state: &GameState) -> (f32, f32) {
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    let at = h
        .ui
        .drops
        .iter()
        .rev()
        .find(|(_, t)| {
            matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. })) if *container == ME)
        })
        .map(|(r, _)| *r)
        .expect("the first slot is on screen");
    (at.x + at.w / 2.0, at.y + at.w / 2.0)
}

/// The requests of `frames` frames, 60 a second.
fn frames(h: &mut Harness, state: &GameState, frames: usize) -> Vec<UiRequest> {
    (0..frames).flat_map(|_| h.frame(state).requests).collect()
}

/// The inventory open, the pointer resting on the first slot for half a second, and every
/// request made while it did.
fn rest_on_the_helm(h: &mut Harness, state: &GameState) -> Vec<UiRequest> {
    let (x, y) = first_slot(h, state);
    h.move_to(x, y);
    frames(h, state, 30)
}

fn appraisals_of(requests: &[UiRequest], id: ObjectId) -> usize {
    requests
        .iter()
        .filter(|r| **r == UiRequest::Appraise(id))
        .count()
}

#[test]
fn resting_on_an_item_appraises_it_once_and_shows_its_details() {
    let mut h = Harness::new(Default::default());
    let mut state = carrying();
    let asked = rest_on_the_helm(&mut h, &state);
    assert_eq!(appraisals_of(&asked, NEW_HELM), 1, "{asked:?}");
    let shown = h.ui.windows.item_details().to_vec();
    assert_eq!(shown.len(), 1, "no comparison without Shift");
    assert_eq!(shown[0].state, DetailState::Assessing);
    assert_eq!(shown[0].lines[0].0, "Assessing...");

    state.appraised = vec![appraised(NEW_HELM, "Steel Helm", true, 120.0)];
    let mut again = Vec::new();
    for _ in 0..30 {
        again.extend(h.frame(&state).requests);
    }
    assert_eq!(appraisals_of(&again, NEW_HELM), 0, "not asked twice");
    let shown = &h.ui.windows.item_details()[0];
    assert_eq!(shown.state, DetailState::Ready);
    let lines: Vec<&str> = shown.lines.iter().map(|(l, _)| l.as_str()).collect();
    for want in [
        "Value: 1,200",
        "Burden: 250",
        "Workmanship: Well-crafted (6)",
        "Spells: Impenetrability II",
    ] {
        assert!(lines.contains(&want), "{want} in {lines:?}");
    }
}

#[test]
fn a_failed_appraisal_and_a_missing_reply_say_so() {
    let mut h = Harness::new(Default::default());
    let mut state = carrying();
    rest_on_the_helm(&mut h, &state);
    state.appraised = vec![appraised(NEW_HELM, "Steel Helm", false, 0.0)];
    h.frame(&state);
    let shown = &h.ui.windows.item_details()[0];
    assert_eq!(shown.state, DetailState::Failed);
    assert_eq!(
        shown.lines[0].0,
        "You could not assess this item. Some details are unknown."
    );

    // No reply at all: after a while the tooltip says the server did not answer.
    let mut h = Harness::new(Default::default());
    let state = carrying();
    rest_on_the_helm(&mut h, &state);
    for _ in 0..(60 * 6) {
        h.frame(&state);
    }
    let shown = &h.ui.windows.item_details()[0];
    assert_eq!(shown.state, DetailState::NoReply);
    assert_eq!(
        shown.lines[0].0,
        "This item could not be assessed. The game did not answer."
    );
    assert!(
        shown.lines.len() == 1,
        "nothing stale under it: {:?}",
        shown.lines
    );
}

#[test]
fn shift_shows_the_worn_item_beside_it_with_the_differences_marked() {
    let mut h = Harness::new(Default::default());
    let mut state = carrying();
    h.input.shift = true;
    let asked = rest_on_the_helm(&mut h, &state);
    assert_eq!(appraisals_of(&asked, OLD_HELM), 1, "the worn cap too");
    state.appraised = vec![
        appraised(NEW_HELM, "Steel Helm", true, 120.0),
        appraised(OLD_HELM, "Leather Cap", true, 80.0),
    ];
    h.input.shift = true;
    h.frame(&state);
    let shown = h.ui.windows.item_details().to_vec();
    assert_eq!(shown.len(), 2, "the helm, then the cap");
    assert!(!shown[0].worn && shown[1].worn);
    assert_eq!(shown[1].title, "Leather Cap");
    let Comparison::Differences(c) = &shown[0].comparisons[0] else {
        panic!("{:?}", shown[0].comparisons);
    };
    assert_eq!(c.with, "Leather Cap");
    assert!(c.parts.is_empty() && !c.totals, "one piece on one part");
    let diffs = &c.rows;
    let armor = diffs
        .iter()
        .find(|d| d.kind == StatKind::ArmorLevel)
        .expect("armour compared");
    assert_eq!((armor.by(), armor.better), (Some(40.0), Some(true)));
    let burden = diffs.iter().find(|d| d.kind == StatKind::Burden).unwrap();
    assert_eq!(burden.better, None, "the same burden is not marked");

    // The worn cap's appraisal failed: the comparison says so.
    state.appraised[1].success = false;
    h.input.shift = true;
    h.frame(&state);
    assert_eq!(
        h.ui.windows.item_details()[0].comparisons,
        [Comparison::Missing(
            "No comparison. The worn item could not be assessed."
        )]
    );
    assert_eq!(h.ui.windows.item_details()[1].state, DetailState::Failed);

    // Let go of Shift and the comparison goes.
    h.input.shift = false;
    h.frame(&state);
    assert_eq!(h.ui.windows.item_details().len(), 1);
}

#[test]
fn the_setting_compares_without_shift() {
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        compare_worn: true,
        ..Default::default()
    });
    let state = carrying();
    rest_on_the_helm(&mut h, &state);
    assert_eq!(h.ui.windows.item_details().len(), 2);
}

#[test]
fn with_assess_on_hover_off_nothing_is_asked_and_known_details_still_show() {
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        assess_on_hover: false,
        assess_looted: false,
        ..Default::default()
    });
    let mut state = carrying();
    h.input.shift = true;
    let asked = rest_on_the_helm(&mut h, &state);
    assert_eq!(appraisals_of(&asked, NEW_HELM), 0, "{asked:?}");
    assert_eq!(appraisals_of(&asked, OLD_HELM), 0, "{asked:?}");
    assert!(h.ui.windows.item_details().is_empty(), "the name alone");

    // The helm was examined: its details show, and the cap says it is not assessed.
    state.appraised = vec![appraised(NEW_HELM, "Steel Helm", true, 120.0)];
    h.input.shift = true;
    let mut asked = Vec::new();
    for _ in 0..(60 * 6) {
        asked.extend(h.frame(&state).requests);
    }
    assert_eq!(appraisals_of(&asked, OLD_HELM), 0, "{asked:?}");
    let shown = h.ui.windows.item_details().to_vec();
    assert_eq!(shown[0].state, DetailState::Ready);
    assert_eq!(shown[1].state, DetailState::NotAssessed);
    assert_eq!(
        shown[1].lines[0].0,
        "Not assessed. Examine it to see its details."
    );
    assert_eq!(
        shown[0].comparisons,
        [Comparison::Missing(
            "No comparison. The worn item is not assessed."
        )]
    );
}

#[test]
fn nothing_is_asked_before_the_pointer_has_rested() {
    let mut h = Harness::new(Default::default());
    // Only this ask is counted, so looted items are not assessed on their own.
    h.ui.options.assess_looted = false;
    let state = carrying();
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(&state);
    let at: Rect =
        h.ui.drops
            .iter()
            .rev()
            .find(|(_, t)| {
                matches!(
                    t,
                    Some(Drop::Target(DropTarget::ItemListSlot { index: 0, .. }))
                )
            })
            .map(|(r, _)| *r)
            .unwrap();
    h.move_to(at.x + at.w / 2.0, at.y + at.w / 2.0);
    let mut asked = Vec::new();
    for _ in 0..10 {
        asked.extend(h.frame(&state).requests);
    }
    assert_eq!(appraisals_of(&asked, NEW_HELM), 0, "{asked:?}");
    assert!(h.ui.windows.item_details().is_empty());
}

/// An appraisal as the game sends it, read the way the runtime reads it: armour `level` with the
/// `active` spells on it (description and category).
fn appraised_from_view(
    id: ObjectId,
    title: &str,
    level: i32,
    burden: i32,
    active: &[(&str, u32)],
    delivery: u64,
) -> Appraised {
    use pyreal_client_contract::view::{AppraisalSpellView, AppraisalView, MagicInfoView};
    let view = AppraisalView {
        success: true,
        delivery,
        armor_level: Some(level),
        armor_mods: Some([1.0; 8]),
        burden: Some(burden),
        magic: MagicInfoView {
            spells: Some(
                active
                    .iter()
                    .enumerate()
                    .map(|(i, (description, category))| AppraisalSpellView {
                        resolved: true,
                        raw_id: 0x8000_0000 | (1000 + u32::try_from(i).unwrap()),
                        enchantment: true,
                        description: (*description).into(),
                        category: *category,
                        ..AppraisalSpellView::default()
                    })
                    .collect(),
            ),
            ..MagicInfoView::default()
        },
        ..AppraisalView::default()
    };
    let detail = Examined {
        id,
        pane: ExaminePane::Item,
        title: title.into(),
        ..Examined::default()
    };
    Appraised::of(id, &view, detail)
}

fn compared(h: &Harness) -> pyreal_horizon::ui::appraisals::Compared {
    match &h.ui.windows.item_details()[0].comparisons[..] {
        [Comparison::Differences(c)] => c.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_buffed_worn_helm_is_compared_without_its_spells_and_asked_about_again() {
    let mut h = Harness::new(Default::default());
    let mut state = carrying();
    h.input.shift = true;
    rest_on_the_helm(&mut h, &state);
    // The worn cap carries Impenetrability VI and its own Minor Impenetrability.
    state.appraised = vec![
        appraised_from_view(NEW_HELM, "Steel Helm", 300, 250, &[], 1),
        appraised_from_view(
            OLD_HELM,
            "Leather Cap",
            440,
            250,
            &[
                (
                    "Improves a shield or piece of armor's armor value by 200 points.",
                    160,
                ),
                (
                    "Improves a shield or piece of armor's Armor value by 20 points.",
                    391,
                ),
            ],
            2,
        ),
    ];
    h.input.shift = true;
    h.frame(&state);
    let c = compared(&h);
    let armor = c
        .rows
        .iter()
        .find(|d| d.kind == StatKind::ArmorLevel)
        .unwrap();
    assert_eq!(armor.worn, Some(220.0), "without its spells");
    assert_eq!((armor.by(), armor.better), (Some(80.0), Some(true)));
    assert_eq!(armor.worn_with_spells, Some(440.0));
    assert_eq!(
        pyreal_horizon::ui::panels::item_tip::spell_notes(&c),
        ["The worn numbers leave out spells. With its spells the worn Armor Level is 440."]
    );

    // Staying on the helm asks no more.
    let mut asked = Vec::new();
    for _ in 0..(60 * 3) {
        h.input.shift = true;
        asked.extend(h.frame(&state).requests);
    }
    asked.retain(|r| matches!(r, UiRequest::Appraise(_)));
    assert!(asked.is_empty(), "{asked:?}");
    // The next hover asks about both again, and compares as before meanwhile.
    let (x, y) = h.input.mouse;
    h.move_to(1.0, 1.0);
    h.frame(&state);
    h.move_to(x, y);
    for _ in 0..30 {
        h.input.shift = true;
        asked.extend(h.frame(&state).requests);
    }
    assert_eq!(appraisals_of(&asked, OLD_HELM), 1, "the cap once");
    assert_eq!(appraisals_of(&asked, NEW_HELM), 1, "the helm once");
    assert_eq!(h.ui.windows.item_details()[1].state, DetailState::Ready);
    assert_eq!(compared(&h).rows, c.rows);
    // The spell ran out: the new answer compares the same.
    state.appraised[1] = appraised_from_view(OLD_HELM, "Leather Cap", 220, 250, &[], 3);
    h.input.shift = true;
    h.frame(&state);
    let c = compared(&h);
    let armor = c
        .rows
        .iter()
        .find(|d| d.kind == StatKind::ArmorLevel)
        .unwrap();
    assert_eq!((armor.worn, armor.worn_with_spells), (Some(220.0), None));
    assert!(pyreal_horizon::ui::panels::item_tip::spell_notes(&c).is_empty());
}

#[test]
fn a_coat_is_compared_with_the_three_pieces_it_would_displace() {
    const COAT: ObjectId = ObjectId(0x8000_0030);
    let piece = |id: u32, name: &str, places: u32| Item {
        id: ObjectId(id),
        name: name.into(),
        stack: Some(1),
        worn: places,
        equip_locations: places,
        ..Item::default()
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(ME),
        pack: vec![Item {
            id: COAT,
            name: "Chainmail Coat".into(),
            stack: Some(1),
            equip_locations: 0x1E00,
            ..Item::default()
        }],
        equipped: vec![
            piece(0x8000_0031, "Breastplate", 0x200),
            piece(0x8000_0032, "Girth", 0x400),
            piece(0x8000_0033, "Sleeves", 0x1800),
            helm(OLD_HELM, "Leather Cap", HEAD),
        ],
        ..GameState::default()
    };
    let mut h = Harness::new(Default::default());
    // Only this ask is counted, so looted items are not assessed on their own.
    h.ui.options.assess_looted = false;
    h.input.shift = true;
    let asked = rest_on_the_helm(&mut h, &state);
    for id in [0x8000_0031, 0x8000_0032, 0x8000_0033] {
        assert_eq!(appraisals_of(&asked, ObjectId(id)), 1, "{id:x}");
    }
    assert_eq!(appraisals_of(&asked, OLD_HELM), 0, "not the cap");
    state.appraised = vec![
        appraised_from_view(COAT, "Chainmail Coat", 300, 900, &[], 1),
        appraised_from_view(ObjectId(0x8000_0031), "Breastplate", 350, 500, &[], 2),
        appraised_from_view(ObjectId(0x8000_0032), "Girth", 250, 300, &[], 3),
        appraised_from_view(ObjectId(0x8000_0033), "Sleeves", 200, 400, &[], 4),
    ];
    h.input.shift = true;
    h.frame(&state);
    let shown = h.ui.windows.item_details();
    assert_eq!(shown.len(), 4, "the coat and the three pieces");
    assert_eq!(shown[0].comparisons.len(), 1, "one comparison of them all");
    let c = compared(&h);
    assert_eq!(c.with, "Breastplate, Girth and Sleeves");
    let parts: Vec<(&str, f64, f64)> = c
        .parts
        .iter()
        .map(|p| (p.part.name(), p.item, p.worn))
        .collect();
    assert_eq!(
        parts,
        [
            ("Chest", 300.0, 350.0),
            ("Abdomen", 300.0, 250.0),
            ("Upper Arms", 300.0, 200.0),
            ("Lower Arms", 300.0, 200.0),
        ]
    );
    assert!(c.totals);
    let total = |k| *c.rows.iter().find(|d| d.kind == k).unwrap();
    assert_eq!(total(StatKind::ArmorLevel).by(), Some(200.0));
    assert_eq!(total(StatKind::Slashing).by(), Some(200.0));
    assert_eq!(total(StatKind::Burden).by(), Some(-300.0));
}

#[test]
fn an_inscribed_item_is_appraised_again_a_second_later() {
    use pyreal_horizon::ui::game::{Relation, Target};
    const SWORD: ObjectId = ObjectId(0x8000_0040);
    let mut h = Harness::new(Default::default());
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(ME),
        target: Some(Target {
            id: SWORD,
            name: "Sword".into(),
            label: String::new(),
            relation: Relation::Object,
            health: None,
            level: None,
            icon: None,
            look: None,
            loot: None,
        }),
        examine_opened: true,
        examined: Some(Examined {
            id: SWORD,
            pane: ExaminePane::Item,
            title: "Sword".into(),
            inscription_editable: true,
            ..Examined::default()
        }),
        ..GameState::default()
    };
    h.frame(&state);
    state.examine_opened = false;
    let w =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Examine)
            .map(|(_, r)| r)
            .expect("the examine window is open");
    h.move_to(w.x + 60.0, w.bottom() - 80.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.input.chars = vec!['M', 'i', 'n', 'e'];
    h.frame(&state);
    h.move_to(w.x + 60.0, w.y + 60.0);
    h.press();
    let sent = h.frame(&state).requests;
    assert!(
        sent.iter()
            .any(|r| matches!(r, UiRequest::SetInscription { object, .. } if *object == SWORD)),
        "{sent:?}"
    );
    h.release();
    let mut soon = Vec::new();
    for _ in 0..50 {
        soon.extend(h.frame(&state).requests);
    }
    assert_eq!(appraisals_of(&soon, SWORD), 0, "not at once: {soon:?}");
    let mut later = Vec::new();
    for _ in 0..30 {
        later.extend(h.frame(&state).requests);
    }
    assert_eq!(appraisals_of(&later, SWORD), 1, "a second later, once");
}

#[test]
fn a_known_answer_shows_the_moment_the_pointer_reaches_the_item() {
    let mut h = Harness::new(Default::default());
    let mut state = carrying();
    // Kept from an earlier session, so it is known before the pointer comes.
    state.appraised = vec![Appraised {
        remembered: true,
        ..appraised(NEW_HELM, "Steel Helm", true, 120.0)
    }];
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(&state);
    let at = h
        .ui
        .drops
        .iter()
        .rev()
        .find(|(_, t)| {
            matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. })) if *container == ME)
        })
        .map(|(r, _)| *r)
        .expect("the first slot is on screen");
    h.move_to(at.x + at.w / 2.0, at.y + at.w / 2.0);
    let mut asked = h.frame(&state).requests;
    asked.extend(h.frame(&state).requests);
    let shown = h.ui.windows.item_details().to_vec();
    assert_eq!(shown.len(), 1, "drawn without the rest");
    assert_eq!(shown[0].state, DetailState::Ready);
    assert_eq!(shown[0].title, "Steel Helm");
    assert_eq!(appraisals_of(&asked, NEW_HELM), 0, "not before it rests");
    for _ in 0..60 {
        asked.extend(h.frame(&state).requests);
    }
    assert_eq!(
        appraisals_of(&asked, NEW_HELM),
        1,
        "then once, to refresh it"
    );
    assert_eq!(h.ui.windows.item_details()[0].state, DetailState::Ready);
}

#[test]
fn resting_200_ms_asks_once_and_leaving_sooner_asks_nothing() {
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        assess_looted: false,
        ..Default::default()
    });
    let state = carrying();
    let (x, y) = first_slot(&mut h, &state);
    // A tenth of a second on it, then off: nothing.
    h.move_to(x, y);
    let mut asked = frames(&mut h, &state, 6);
    h.move_to(1.0, 1.0);
    asked.extend(frames(&mut h, &state, 1));
    h.move_to(x, y);
    asked.extend(frames(&mut h, &state, 10));
    assert_eq!(appraisals_of(&asked, NEW_HELM), 0, "{asked:?}");
    // On it for a quarter of a second: one request, and no more for as long as it stays.
    asked.extend(frames(&mut h, &state, 5));
    assert_eq!(appraisals_of(&asked, NEW_HELM), 1, "{asked:?}");
    asked.extend(frames(&mut h, &state, 60 * 5));
    assert_eq!(appraisals_of(&asked, NEW_HELM), 1, "{asked:?}");
}

#[test]
fn every_hover_refreshes_the_details_and_the_tooltip_shows_the_fresh_answer() {
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        assess_looted: false,
        ..Default::default()
    });
    let mut state = carrying();
    state.appraised = vec![appraised(NEW_HELM, "Steel Helm", true, 120.0)];
    let asked = rest_on_the_helm(&mut h, &state);
    assert_eq!(appraisals_of(&asked, NEW_HELM), 1, "{asked:?}");
    let lines = |h: &Harness| -> Vec<String> {
        h.ui.windows.item_details()[0]
            .lines
            .iter()
            .map(|(l, _)| l.clone())
            .collect()
    };
    assert!(
        lines(&h).contains(&"Value: 1,200".to_owned()),
        "the old answer meanwhile"
    );
    // The fresh answer comes: the tooltip shows it at once.
    let mut fresh = appraised(NEW_HELM, "Steel Helm", true, 120.0);
    fresh.delivery = 2;
    fresh.detail.runs[0].0 = "Value: 1,500".into();
    state.appraised = vec![fresh];
    h.frame(&state);
    assert_eq!(h.ui.windows.item_details()[0].state, DetailState::Ready);
    assert!(
        lines(&h).contains(&"Value: 1,500".to_owned()),
        "{:?}",
        lines(&h)
    );
    // Off and back within two seconds: no second request.
    let (x, y) = h.input.mouse;
    h.move_to(1.0, 1.0);
    h.frame(&state);
    h.move_to(x, y);
    let asked = frames(&mut h, &state, 30);
    assert_eq!(appraisals_of(&asked, NEW_HELM), 0, "{asked:?}");
    // A later hover asks again.
    h.move_to(1.0, 1.0);
    frames(&mut h, &state, 120);
    h.move_to(x, y);
    let asked = frames(&mut h, &state, 30);
    assert_eq!(appraisals_of(&asked, NEW_HELM), 1, "{asked:?}");
}

#[test]
fn an_item_gaining_experience_while_hovered_is_assessed_again() {
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        assess_looted: false,
        ..Default::default()
    });
    let mut state = carrying();
    let asked = rest_on_the_helm(&mut h, &state);
    assert_eq!(appraisals_of(&asked, NEW_HELM), 1, "{asked:?}");
    state.appraised = vec![appraised(NEW_HELM, "Steel Helm", true, 120.0)];
    let asked = frames(&mut h, &state, 60 * 3);
    assert_eq!(appraisals_of(&asked, NEW_HELM), 0, "nothing new: {asked:?}");
    // The server reports new experience for it.
    state.appraised[0].xp_updates = 1;
    let asked = frames(&mut h, &state, 60 * 3);
    assert_eq!(appraisals_of(&asked, NEW_HELM), 1, "{asked:?}");
}

/// Color Items by Rarity: on by default, a graded line and a graded spell keep their rarity
/// colors (6 to 9); off, both are plain and nothing else changes; on again, they are back.
#[test]
fn an_item_s_rarity_colors_follow_color_items_by_rarity() {
    let mut h = Harness::new(Default::default());
    let mut state = carrying();
    let mut a = appraised(NEW_HELM, "Steel Helm", true, 120.0);
    a.detail.runs[0] = ("Armor Level: 290".into(), false, 9);
    a.detail.runs[3] = ("Spells: Impenetrability II".into(), false, 6);
    a.detail.pieces = vec![vec![
        ("Spells: ".into(), 0),
        ("Impenetrability II".into(), 6),
    ]];
    state.appraised = vec![a];
    rest_on_the_helm(&mut h, &state);
    let colours = |h: &Harness| -> (Vec<u8>, Vec<u8>) {
        let shown = &h.ui.windows.item_details()[0];
        (
            shown.lines.iter().map(|(_, c)| *c).collect(),
            shown.pieces.iter().flatten().map(|(_, c)| *c).collect(),
        )
    };
    let graded = colours(&h);
    assert!(graded.0.contains(&9) && graded.0.contains(&6), "{graded:?}");
    assert_eq!(graded.1, [0, 6]);
    let texts: Vec<String> = h.ui.windows.item_details()[0]
        .lines
        .iter()
        .map(|(t, _)| t.clone())
        .collect();
    h.ui.options.rarity_colours = false;
    frames(&mut h, &state, 2);
    let plain = colours(&h);
    assert!(plain.0.iter().all(|c| !(6..=9).contains(c)), "{plain:?}");
    assert_eq!(plain.1, [0, 0]);
    let same: Vec<String> = h.ui.windows.item_details()[0]
        .lines
        .iter()
        .map(|(t, _)| t.clone())
        .collect();
    assert_eq!(same, texts, "the same lines, plain");
    h.ui.options.rarity_colours = true;
    frames(&mut h, &state, 2);
    assert_eq!(colours(&h), graded);
}

/// The lines of the details shown for the first slot's item, once its era's lists are read.
fn noted_lines(h: &mut Harness, state: &GameState) -> Vec<String> {
    rest_on_the_helm(h, state);
    for _ in 0..500 {
        let shown = h.ui.windows.item_details();
        let noted = |l: &str| l.starts_with("Give this") || l.contains("cook");
        if shown[0].lines.iter().any(|(l, _)| noted(l)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
        h.frame(state);
    }
    let shown = &h.ui.windows.item_details()[0];
    shown.lines.iter().map(|(l, _)| l.clone()).collect()
}

/// A Drudge Charm in the pack instead of the helm, of `wcid`.
fn carrying_a_charm(wcid: u32, era_id: pyreal_primitives::EraId) -> GameState {
    carrying_a("Drudge Charm", wcid, era_id)
}

fn carrying_a(name: &str, wcid: u32, era_id: pyreal_primitives::EraId) -> GameState {
    let mut state = carrying();
    state.era_id = era_id;
    state.pack[0].name = name.into();
    state.pack[0].wcid = wcid;
    state
}

#[test]
fn an_item_people_take_for_a_reward_ends_its_details_with_who() {
    use pyreal_primitives::EraId;
    let launch = "Give this to a Collector, Hardunna, Lou Ka, or others for a reward.";
    let mut h = Harness::with_built_in_art();
    let mut state = carrying_a_charm(3669, EraId::Launch);
    // Said while the assessment is waited for, and once, at the end, when it is in.
    let lines = noted_lines(&mut h, &state);
    assert_eq!(lines, ["Assessing...", "", launch]);
    state.appraised = vec![appraised(NEW_HELM, "Drudge Charm", true, 0.0)];
    let lines = noted_lines(&mut h, &state);
    assert!(lines.contains(&"Value: 1,200".to_owned()), "{lines:?}");
    assert_eq!(lines.last().unwrap(), launch);
    assert_eq!(
        lines.iter().filter(|l| l.starts_with("Give this")).count(),
        1
    );
    // The details kept and pasted to chat are the game's own text.
    let kept = &state.appraised[0].detail.runs;
    assert!(kept.iter().all(|(l, ..)| !l.starts_with("Give this")));
}

#[test]
fn an_item_of_unknown_class_says_nothing_of_a_turn_in() {
    use pyreal_primitives::EraId;
    let mut h = Harness::with_built_in_art();
    let mut state = carrying_a_charm(0, EraId::Eor);
    state.appraised = vec![appraised(NEW_HELM, "Drudge Charm", true, 0.0)];
    let lines = noted_lines(&mut h, &state);
    assert!(
        lines.iter().all(|l| !l.starts_with("Give this")),
        "{lines:?}"
    );
}

#[test]
fn an_item_used_in_crafting_says_so_in_its_details_and_not_in_what_is_pasted() {
    use pyreal_primitives::EraId;
    let mut h = Harness::with_built_in_art();
    let mut state = carrying_a("Tusker Spit", 29204, EraId::Eor);
    state.appraised = vec![appraised(NEW_HELM, "Tusker Spit", true, 0.0)];
    let lines = noted_lines(&mut h, &state);
    let [.., blank, rumor] = lines.as_slice() else {
        panic!("{lines:?}");
    };
    assert_eq!(blank, "");
    assert!(rumor.contains("cook"), "{rumor}");
    assert_eq!(lines.iter().filter(|l| *l == rumor).count(), 1);
    let kept = &state.appraised[0].detail.runs;
    assert!(kept.iter().all(|(l, ..)| !l.contains("cook")));
}
