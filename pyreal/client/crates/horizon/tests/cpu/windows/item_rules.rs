//! The Items window, RynthAi's Items panel: it opens by name, lists the weapons by kind and the
//! consumables with their types, asks for each change as the Automation window's request, takes
//! typed numbers, asks nothing for what Pyreal has nothing behind, opens the windows that keep
//! the rest, and follows the text rules. An instrument draws it into PNG files for a person to
//! look at.

use std::collections::BTreeMap;
use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::{GameState, Item, Target};
use pyreal_horizon::ui::input::{vk, InputFrame};
use pyreal_horizon::ui::panels::automation::loot::LootView;
use pyreal_horizon::ui::panels::automation::AutomationRequest;
use pyreal_horizon::ui::panels::item_rules::{
    model, Carried, CarriedKind, ItemsAsk, ItemsView, PetCareView, PetKind, PetRowView, PetsTabView,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;
use pyreal_primitives::ObjectId;

use super::common::{breaks_text_rules, click_rect, in_world};
use crate::Harness;

fn carried(id: u32, name: &str, kind: CarriedKind, held: bool, element: Option<&str>) -> Carried {
    Carried {
        id,
        name: name.into(),
        kind,
        held,
        element: element.map(str::to_owned),
    }
}

/// A character with a sword in hand, a bow, a wand, a shield and an essence, whose lists name
/// some of them, an axe it sold, a kit and a stone.
fn lists() -> ItemsView {
    ItemsView {
        loaded: true,
        weapons: vec![
            "Bone Wand".into(),
            "Iron Sword".into(),
            "Old Axe".into(),
            "Kite Shield".into(),
            "Fire Axe".into(),
        ],
        weapon: Some("Iron Sword".into()),
        caster: None,
        no_buff: Vec::new(),
        consumables: vec![
            ("Plentiful Healing Kit".into(), "kit".into()),
            ("Mana Stone".into(), "stone".into()),
            ("Pumpkin Pie".into(), "general".into()),
        ],
        recharge: true,
        recharge_below: 25,
        pets: None,
        unusable: BTreeMap::new(),
        carried: vec![
            carried(1, "Iron Sword", CarriedKind::Melee, true, Some("Slash")),
            carried(2, "Fire Axe", CarriedKind::Melee, false, Some("Fire")),
            carried(3, "Longbow", CarriedKind::Missile, false, Some("Pierce")),
            carried(4, "Bone Wand", CarriedKind::Caster, false, None),
            carried(5, "Kite Shield", CarriedKind::Shield, false, None),
            carried(
                6,
                "Frost K'nath Essence (50)",
                CarriedKind::Essence,
                false,
                None,
            ),
        ],
    }
}

fn item(id: u32, name: &str) -> Item {
    Item {
        id: ObjectId(id),
        name: name.into(),
        ..Item::default()
    }
}

/// In the world with the packs holding the kit, a lockpick, the stone and the essence.
fn world() -> GameState {
    GameState {
        pack: vec![
            item(20, "Plentiful Healing Kit"),
            item(21, "Intricate Lockpick"),
            item(22, "Mana Stone"),
            item(6, "Frost K'nath Essence (50)"),
            item(23, "Mana Potion"),
        ],
        ..in_world()
    }
}

fn harness_and_art(scheme: ColourScheme) -> (Harness, Arc<Art>) {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)).with_scheme(scheme.scheme()));
    let options = HorizonOptions {
        colour_scheme: scheme,
        rynthsuite: true,
        ..HorizonOptions::default()
    };
    let h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    (h, art)
}

fn opened_with(state: &GameState, view: ItemsView) -> (Harness, Arc<Art>) {
    let (mut h, art) = harness_and_art(ColourScheme::Horizon);
    h.frame(state);
    h.ui.windows.open_by_name("items");
    h.ui.windows.item_rules.set_view(view);
    for _ in 0..3 {
        h.frame(state);
    }
    let _ = h.ui.windows.automation.take_requests();
    (h, art)
}

fn opened(state: &GameState) -> Harness {
    opened_with(state, lists()).0
}

fn find(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .item_rules
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn control(h: &Harness, name: &str) -> Rect {
    find(h, name).unwrap_or_else(|| {
        let all: Vec<&String> =
            h.ui.windows
                .item_rules
                .controls
                .iter()
                .map(|(n, _)| n)
                .collect();
        panic!("no control {name:?} in {all:?}")
    })
}

fn click(h: &mut Harness, state: &GameState, name: &str) {
    let r = control(h, name);
    click_rect(h, state, r);
}

/// The Items window's asks since the last call.
fn asked(h: &mut Harness) -> Vec<ItemsAsk> {
    h.ui.windows
        .automation
        .take_requests()
        .into_iter()
        .filter_map(|r| match r {
            AutomationRequest::Items(a) => Some(a),
            _ => None,
        })
        .collect()
}

fn shows(h: &Harness, text: &str) -> bool {
    h.ui.windows.item_rules.texts.iter().any(|t| t == text)
}

#[test]
fn it_opens_by_name_and_lists_weapons_by_kind_and_the_consumables() {
    let state = world();
    let h = opened(&state);
    assert!(h.ui.windows.is_open(WindowId::Items));
    assert_eq!(WindowId::from_name("item-rules"), Some(WindowId::Items));
    // Section and group heads in small capitals, as the RynthAi panel's labels are.
    for text in [
        "WEAPONS",
        "CONSUMABLE ITEMS",
        "MANA",
        "MELEE",
        "WANDS AND CASTERS",
        "SHIELDS",
        "NOT CARRIED",
        "Old Axe  (missing)",
        "Healing Kit",
        "Mana Stone",
        "General",
        "Recharge Items",
    ] {
        assert!(
            shows(&h, text),
            "{text:?} in {:?}",
            h.ui.windows.item_rules.texts
        );
    }
    // Each group's count follows its name.
    let texts = &h.ui.windows.item_rules.texts;
    let melee = texts.iter().position(|t| t == "MELEE").expect("melee");
    assert_eq!(texts.get(melee + 1).map(String::as_str), Some("2"));
    // The default weapon and the caster that debuffs are named on their rows.
    assert!(shows(&h, "default weapon"));
    assert!(shows(&h, "debuffs"));
    assert!(shows(&h, "put on first"));
    // No character: nothing to show.
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    h.frame(&in_world());
    h.ui.windows.open_by_name("items");
    h.frame(&in_world());
    assert!(shows(&h, "No character in the world."));
}

#[test]
fn it_draws_at_the_rynthai_panels_size() {
    let state = world();
    let mut h = opened(&state);
    let at_100 = control(&h, "Remove Missing");
    h.ui.windows.rynthai.state.prefs.size = 150;
    h.frame(&state);
    let at_150 = control(&h, "Remove Missing");
    assert!(
        (at_150.h - at_100.h * 1.5).abs() < 1.0 && (at_150.w - at_100.w * 1.5).abs() < 1.0,
        "{at_100:?} then {at_150:?}"
    );
}

#[test]
fn rows_move_within_their_kind_and_go() {
    let state = world();
    let mut h = opened(&state);
    // The sword is the first melee weapon; the axe after it, beyond the wand and the gone axe.
    click(&mut h, &state, "weapon Fire Axe up");
    assert_eq!(
        asked(&mut h),
        [ItemsAsk::Weapons(vec![
            "Bone Wand".into(),
            "Fire Axe".into(),
            "Old Axe".into(),
            "Kite Shield".into(),
            "Iron Sword".into(),
        ])]
    );
    let mut h = opened(&state);
    // The first of its kind goes no higher: greyed, nothing asked.
    click(&mut h, &state, "weapon Iron Sword up");
    assert!(asked(&mut h).is_empty());
    click(&mut h, &state, "weapon Old Axe delete");
    assert_eq!(
        asked(&mut h),
        [ItemsAsk::Weapons(vec![
            "Bone Wand".into(),
            "Iron Sword".into(),
            "Kite Shield".into(),
            "Fire Axe".into(),
        ])]
    );
    let mut h = opened(&state);
    click(&mut h, &state, "consumable Mana Stone up");
    let want: Vec<(String, String)> = vec![
        ("Mana Stone".into(), "stone".into()),
        ("Plentiful Healing Kit".into(), "kit".into()),
        ("Pumpkin Pie".into(), "general".into()),
    ];
    assert_eq!(asked(&mut h), [ItemsAsk::Consumables(want.clone())]);
    // Shown at once, before the client's word.
    assert_eq!(h.ui.windows.item_rules.view.consumables, want);
}

#[test]
fn remove_missing_and_add_from_pack_change_both_lists() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "Remove Missing");
    assert_eq!(
        asked(&mut h),
        [
            ItemsAsk::Weapons(vec![
                "Bone Wand".into(),
                "Iron Sword".into(),
                "Kite Shield".into(),
                "Fire Axe".into(),
            ]),
            ItemsAsk::Consumables(vec![
                ("Plentiful Healing Kit".into(), "kit".into()),
                ("Mana Stone".into(), "stone".into()),
            ]),
        ]
    );
    assert!(shows(&h, "Removed 2 items no longer carried."));
    let mut h = opened(&state);
    click(&mut h, &state, "Add From Pack");
    let all = asked(&mut h);
    assert_eq!(all.len(), 2, "{all:?}");
    let ItemsAsk::Weapons(w) = &all[0] else {
        panic!("the weapons first: {all:?}")
    };
    assert_eq!(w.last().map(String::as_str), Some("Longbow"), "{w:?}");
    let ItemsAsk::Consumables(c) = &all[1] else {
        panic!("then the consumables: {all:?}")
    };
    assert!(c.contains(&("Frost K'nath Essence (50)".into(), "pet".into())));
    assert!(c.contains(&("Intricate Lockpick".into(), "lockpick".into())));
    assert!(
        !c.iter().any(|(n, _)| n == "Mana Potion"),
        "a potion is added by hand"
    );
}

#[test]
fn add_from_pack_leaves_out_what_the_character_cannot_use_and_says_why() {
    let state = world();
    let mut h = opened(&state);
    let unusable = BTreeMap::from([
        (
            "longbow".to_owned(),
            "Missile Weapons must be trained.".to_owned(),
        ),
        (
            "intricate lockpick".to_owned(),
            "Lockpick must be trained.".to_owned(),
        ),
    ]);
    h.ui.windows.item_rules.set_view(ItemsView {
        unusable,
        ..lists()
    });
    h.frame(&state);
    click(&mut h, &state, "Add From Pack");
    let all = asked(&mut h);
    assert_eq!(all.len(), 1, "no weapon is added: {all:?}");
    let ItemsAsk::Consumables(c) = &all[0] else {
        panic!("the consumables: {all:?}")
    };
    assert!(c.contains(&("Frost K'nath Essence (50)".into(), "pet".into())));
    assert!(!c.iter().any(|(n, _)| n == "Intricate Lockpick"), "{c:?}");
    let said = "Added 1 item from the packs. Skipped 2 unusable items: Longbow \
                (Missile Weapons must be trained), Intricate Lockpick (Lockpick must be trained).";
    assert!(shows(&h, said));
    assert_eq!(breaks_text_rules(said), None);
}

#[test]
fn a_shields_no_buff_and_a_consumables_type_are_asked_for() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "weapon Kite Shield no buff");
    assert_eq!(
        asked(&mut h),
        [ItemsAsk::NoBuff("Kite Shield".into(), true)]
    );
    // Only a shield has the switch.
    assert!(find(&h, "weapon Iron Sword no buff").is_none());
    click(&mut h, &state, "consumable Pumpkin Pie type");
    assert!(h.ui.windows.has_text_focus() || h.ui.windows.item_rules.takes_escape());
    click(&mut h, &state, "kind Mana Potion");
    assert_eq!(
        asked(&mut h),
        [ItemsAsk::Consumables(vec![
            ("Plentiful Healing Kit".into(), "kit".into()),
            ("Mana Stone".into(), "stone".into()),
            ("Pumpkin Pie".into(), "mana".into()),
        ])]
    );
    assert!(!h.ui.windows.item_rules.takes_escape(), "the list closed");
    // Escape closes the list and leaves the window open.
    click(&mut h, &state, "consumable Pumpkin Pie type");
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.item_rules.takes_escape());
    assert!(h.ui.windows.is_open(WindowId::Items));
}

#[test]
fn recharge_items_and_its_line_take_presses_and_typed_numbers() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "recharge items");
    assert_eq!(asked(&mut h), [ItemsAsk::Recharge(false)]);
    click(&mut h, &state, "refill under up");
    assert_eq!(asked(&mut h), [ItemsAsk::RechargeBelow(26)]);
    for (typed, want) in [("40", 40), ("500", 99)] {
        click(&mut h, &state, "refill under");
        h.input.chars = typed.chars().collect();
        h.frame(&state);
        h.input.keys.push(vk::ENTER);
        h.frame(&state);
        h.frame(&state);
        assert_eq!(asked(&mut h), [ItemsAsk::RechargeBelow(want)], "{typed}");
    }
    // The number's box is big enough to use.
    let r = control(&h, "refill under");
    assert!(r.w >= 60.0 && r.h >= 20.0, "{r:?}");
}

/// The engine settings the window set since the last call.
fn knobs_set(h: &mut Harness) -> Vec<(&'static str, String)> {
    h.ui.windows
        .automation
        .take_requests()
        .into_iter()
        .filter_map(|r| match r {
            AutomationRequest::Knob(k, w) => Some((k, w)),
            _ => None,
        })
        .collect()
}

fn tapping_told(h: &mut Harness, on: bool) {
    let v = &mut h.ui.windows.automation.view;
    v.knobs
        .insert("rynth.mana_tapping", if on { "yes" } else { "no" }.into());
    v.knobs.insert("rynth.mana_stones_keep", "5".into());
    v.knobs.insert("rynth.mana_tap_min", "2500".into());
    v.knobs.insert("rynth.mana_tap_macro_off", "yes".into());
    v.loot = Some(LootView::default());
}

#[test]
fn stone_tapping_sets_the_rynth_looters_mana_tap() {
    let state = world();
    let mut h = opened(&state);
    tapping_told(&mut h, false);
    h.frame(&state);
    // Off: the least mana is not shown.
    assert!(find(&h, "least mana").is_none());
    click(&mut h, &state, "enable tapping");
    assert_eq!(
        knobs_set(&mut h),
        [("rynth.mana_tapping", "yes".to_owned())]
    );
    h.frame(&state);
    click(&mut h, &state, "keep count up");
    assert_eq!(
        knobs_set(&mut h),
        [("rynth.mana_stones_keep", "6".to_owned())]
    );
    click(&mut h, &state, "least mana down");
    assert_eq!(
        knobs_set(&mut h),
        [("rynth.mana_tap_min", "2499".to_owned())]
    );
    // With macro off is on, as in RynthAi, and turns off.
    click(&mut h, &state, "with macro off");
    assert_eq!(
        knobs_set(&mut h),
        [("rynth.mana_tap_macro_off", "no".to_owned())]
    );
}

#[test]
fn a_weapon_has_no_element_to_pick() {
    let state = world();
    let h = opened(&state);
    // Pyreal reads a weapon's element from the weapon itself.
    control(&h, "weapon Fire Axe delete");
    assert!(find(&h, "weapon Fire Axe element").is_none());
}

#[test]
fn the_selected_item_is_added_and_the_buttons_say_why_when_they_cant() {
    let mut state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "Add Selected Weapon");
    click(&mut h, &state, "Add Selected Consumable");
    assert!(asked(&mut h).is_empty(), "nothing selected");
    state.target = Some(Target {
        id: ObjectId(3),
        name: "Longbow".into(),
        ..Target::default()
    });
    click(&mut h, &state, "Add Selected Weapon");
    let all = asked(&mut h);
    assert!(
        matches!(&all[..], [ItemsAsk::Weapons(w)] if w.last().map(String::as_str) == Some("Longbow")),
        "{all:?}"
    );
    state.target = Some(Target {
        id: ObjectId(21),
        name: "Intricate Lockpick".into(),
        ..Target::default()
    });
    click(&mut h, &state, "Add Selected Consumable");
    let all = asked(&mut h);
    assert!(
        matches!(&all[..], [ItemsAsk::Consumables(c)]
            if c.last() == Some(&("Intricate Lockpick".to_owned(), "lockpick".to_owned()))),
        "{all:?}"
    );
}

#[test]
fn the_marks_open_the_inventory() {
    let state = world();
    let mut h = opened(&state);
    assert!(!shows(&h, "Open Auto-Sell"));
    // The links are at the bottom: the wheel over the lists brings them up.
    let top = control(&h, "Remove Missing");
    h.move_to(top.x + top.w / 2.0, top.bottom() + 120.0);
    for _ in 0..40 {
        h.input.wheel = -1.0;
        h.frame(&state);
    }
    h.input.wheel = 0.0;
    h.frame(&state);
    click(&mut h, &state, "Open Inventory");
    assert!(h.ui.windows.is_open(WindowId::Inventory));
}

#[test]
fn every_control_is_big_enough_and_every_line_follows_the_text_rules() {
    let state = world();
    let mut h = opened(&state);
    // Hover each control so its tooltip is read too.
    let names: Vec<String> =
        h.ui.windows
            .item_rules
            .controls
            .iter()
            .map(|(n, _)| n.clone())
            .collect();
    let mut all: Vec<String> = h.ui.windows.item_rules.texts.clone();
    for name in &names {
        let r = control(&h, name);
        assert!(r.h >= 20.0 && r.w >= 20.0, "{name}: {r:?}");
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        for _ in 0..30 {
            h.frame(&state);
        }
        all.extend(h.ui.windows.item_rules.texts.clone());
    }
    for kind in model::KINDS {
        all.push(model::kind_says(kind.0).to_owned());
    }
    for t in &all {
        assert_eq!(breaks_text_rules(t), None, "{t:?}");
    }
}

/// A listed lockpick says which settings pick locks with it.
#[test]
fn a_lockpick_says_what_picks_locks() {
    use pyreal_horizon::ui::panels::rynth_settings::setting_rows;
    let says = model::kind_says("lockpick");
    for id in [
        "navigation/doors/auto-unlock-doors",
        "looting/top/loot-nearby-chests",
    ] {
        let (_, row) = setting_rows().find(|(_, r)| r.id == id).expect(id);
        assert!(says.contains(row.label), "{}: {says}", row.label);
    }
}

#[test]
fn the_model_guesses_kinds_by_name_and_keeps_moves_within_a_kind() {
    assert_eq!(model::kind_of_name("Frost K'nath Essence (50)"), "pet");
    assert_eq!(model::kind_of_name("Common Golem Essence"), "pet");
    assert_eq!(model::kind_of_name("Coal Fist Essense"), "pet");
    assert_ne!(model::kind_of_name("Essence of Zerzelikyr"), "pet");
    assert_eq!(model::kind_of_name("Plentiful Healing Kit"), "kit");
    assert_eq!(model::kind_of_name("Mana Stone"), "stone");
    assert_eq!(model::kind_of_name("Major Mana Potion"), "mana");
    assert_eq!(model::kind_of_name("Stamina Elixir"), "stamina");
    assert_eq!(model::kind_of_name("Health Draught"), "health");
    assert_eq!(model::kind_of_name("Pumpkin Pie"), "general");
    assert_eq!(model::kind_name("kit"), "Healing Kit");
    assert_eq!(model::kind_name("kind 7"), "kind 7");
    let v = lists();
    assert_eq!(model::moved(&v.weapons, &v.carried, 0, true), None);
    assert_eq!(
        model::moved(&v.weapons, &v.carried, 3, false),
        None,
        "one shield"
    );
}

/// An instrument: the window as a character would have it, and with a type list open, into
/// `<PYREAL_UI_SHOTS>/items-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_items_window_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = world();
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
        (ColourScheme::Horizon, "custom"),
    ] {
        let (mut h, art) = harness_and_art(scheme);
        if name == "custom" {
            use pyreal_horizon::rynth_colours::{COLOUR_KEYS, THEME_KEY};
            h.ui.options.rynth_colours.set(THEME_KEY, "custom");
            for (key, colour) in COLOUR_KEYS.iter().zip([
                "#5BD6C8", "#F0E070", "#141C24", "#0E141A", "#222E3A", "#3A4A5A", "#E6EEF4",
                "#8A9AA8",
            ]) {
                h.ui.options.rynth_colours.set(key, colour);
            }
        }
        h.frame(&state);
        h.ui.windows.open_by_name("items");
        h.ui.windows.item_rules.set_view(lists());
        for _ in 0..30 {
            h.frame(&state);
        }
        h.move_to(0.0, 0.0);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("items-{name}.png")), &h, &art);
        // The Mana section, with Mana Tap on.
        let top = control(&h, "Remove Missing");
        for shot in ["tapping"] {
            tapping_told(&mut h, true);
            h.move_to(top.x + top.w / 2.0, top.bottom() + 120.0);
            for _ in 0..40 {
                h.input.wheel = -1.0;
                h.frame(&state);
            }
            h.input.wheel = 0.0;
            h.move_to(0.0, 0.0);
            h.frame(&state);
            crate::ui_shots::write(&dir.join(format!("items-{name}-{shot}.png")), &h, &art);
        }
        h.move_to(top.x + top.w / 2.0, top.bottom() + 120.0);
        for _ in 0..40 {
            h.input.wheel = 1.0;
            h.frame(&state);
        }
        h.input.wheel = 0.0;
        h.frame(&state);
        click(&mut h, &state, "consumable Pumpkin Pie type");
        h.move_to(0.0, 0.0);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("items-{name}-types.png")), &h, &art);
    }
}

fn pet_row(
    id: u32,
    name: &str,
    kind: PetKind,
    chosen: bool,
    priority: Option<usize>,
) -> PetRowView {
    PetRowView {
        id,
        name: name.into(),
        kind,
        chosen,
        priority,
        lines: [
            format!("{name}  level 50"),
            format!("Bond {id}, potency 3 of 5"),
            if id == 32 {
                "No uses left of 50".to_owned()
            } else {
                "Uses 40 of 50".to_owned()
            },
        ],
        damage: "Fire".into(),
        empty: id == 32,
        appraised: id != 32,
        bond: i32::try_from(id).unwrap_or(0),
        ..PetRowView::default()
    }
}

/// Three combat essences, two on the summon list, and a healing one, with a pet out.
fn pets() -> PetsTabView {
    PetsTabView {
        rows: vec![
            pet_row(30, "Fire Banshee Essence", PetKind::Combat, true, Some(1)),
            pet_row(
                31,
                "Frost K'nath Essence (50)",
                PetKind::Combat,
                true,
                Some(0),
            ),
            pet_row(32, "Acid Wasp Essence", PetKind::Combat, false, None),
            pet_row(33, "Healing Buddy Essence", PetKind::Healing, false, None),
        ],
        active: Some("Frost K'nath".into()),
        heal_status: "Off.".into(),
        cosmetic_status: String::new(),
        care: PetCareView::default(),
        summon: true,
        monsters: 2,
        refill: true,
        refill_at: 0,
        element: None,
    }
}

/// The window open at its Pets section, as the Character menu's Pets opens it; the requests the
/// frames made.
fn pets_open(state: &GameState) -> (Harness, Vec<UiRequest>) {
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    h.frame(state);
    h.ui.windows.pets_window("show", 0.0);
    h.ui.windows.item_rules.set_view(ItemsView {
        pets: Some(pets()),
        ..lists()
    });
    let mut requests = Vec::new();
    for _ in 0..4 {
        requests.extend(h.frame(state).requests);
    }
    let _ = h.ui.windows.automation.take_requests();
    (h, requests)
}

fn appraised(requests: &[UiRequest]) -> Vec<u32> {
    requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::Appraise(id) => Some(id.0),
            _ => None,
        })
        .collect()
}

#[test]
fn the_pets_section_lists_the_type_shown_with_three_lines_and_asks_for_each_change() {
    let state = world();
    let (mut h, requests) = pets_open(&state);
    assert!(h.ui.windows.is_open(WindowId::Items));
    for text in [
        "PETS",
        "Active summon: Frost K'nath",
        "Frost K'nath Essence (50)  level 50",
        "Bond 31, potency 3 of 5",
        "No uses left of 50",
        "HEALING PET SETTINGS",
    ] {
        assert!(
            shows(&h, text),
            "{text:?} in {:?}",
            h.ui.windows.item_rules.texts
        );
    }
    // Priority: the ticked ones first in their summon order.
    let at = |h: &Harness, t: &str| {
        h.ui.windows
            .item_rules
            .texts
            .iter()
            .position(|x| x.starts_with(t))
    };
    assert!(at(&h, "Frost") < at(&h, "Fire Banshee") && at(&h, "Fire Banshee") < at(&h, "Acid"));
    assert!(
        !shows(&h, "Healing Buddy Essence  level 50"),
        "the Combat type is shown"
    );
    // The essence no appraisal came for is appraised on its own.
    assert_eq!(appraised(&requests), [32]);
    click(&mut h, &state, "pet tick 32");
    assert_eq!(
        asked(&mut h),
        [ItemsAsk::PetPick(
            "Acid Wasp Essence".into(),
            PetKind::Combat,
            true
        )]
    );
    click(&mut h, &state, "pet up 30");
    assert_eq!(
        asked(&mut h),
        [ItemsAsk::PetMove("Fire Banshee Essence".into(), true)]
    );
    assert!(
        find(&h, "pet up 32").is_none(),
        "an unticked pet has no place to move"
    );
    click(&mut h, &state, "pet summon");
    assert_eq!(asked(&mut h), [ItemsAsk::PetSummon(None, PetKind::Combat)]);
    click(&mut h, &state, "pet row 30");
    click(&mut h, &state, "pet summon");
    assert_eq!(
        asked(&mut h),
        [ItemsAsk::PetSummon(Some(30), PetKind::Combat)]
    );
    click(&mut h, &state, "pet despawn");
    assert_eq!(asked(&mut h), [ItemsAsk::PetDespawn]);
    click(&mut h, &state, "pet heal on");
    assert_eq!(
        asked(&mut h),
        [ItemsAsk::PetCare(PetCareView {
            heal: true,
            ..PetCareView::default()
        })]
    );
    // Auto-Combat's summoning is asked for as the Monsters window asks it.
    click(&mut h, &state, "pet summon near");
    let combat = h.ui.windows.automation.combat_requests().to_vec();
    assert_eq!(
        combat,
        [pyreal_horizon::ui::panels::automation::CombatRequest::Pets(
            pyreal_horizon::ui::panels::automation::PetsAsk::Summon(false)
        )]
    );
    // Refill at or below, typed.
    click(&mut h, &state, "pet refill at");
    h.input.chars = "3".chars().collect();
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    h.frame(&state);
    let combat = h.ui.windows.automation.combat_requests().to_vec();
    assert_eq!(
        combat.last(),
        Some(
            &pyreal_horizon::ui::panels::automation::CombatRequest::Pets(
                pyreal_horizon::ui::panels::automation::PetsAsk::RefillAt(3)
            )
        )
    );
    // Scan pack appraises every essence.
    let r = control(&h, "pet scan");
    let mut sent = appraised(&click_rect(&mut h, &state, r));
    sent.sort_unstable();
    sent.dedup();
    assert_eq!(sent, [30, 31, 32, 33]);
    assert!(shows(&h, "Appraising 4 pets."));
}

#[test]
fn the_type_list_shows_another_type_and_a_rows_menu_moves_it_there() {
    let state = world();
    let (mut h, _) = pets_open(&state);
    click(&mut h, &state, "pet type");
    click(&mut h, &state, "pet type Healing");
    assert_eq!(h.ui.windows.item_rules.pet_kind, PetKind::Healing);
    h.frame(&state);
    assert!(shows(&h, "Healing Buddy Essence  level 50"));
    assert!(!shows(&h, "Acid Wasp Essence  level 50"));
    click(&mut h, &state, "pet type");
    click(&mut h, &state, "pet type Cosmetic");
    h.frame(&state);
    assert!(shows(&h, "No cosmetic pets yet. Select an essence in your pack and press Add sel., or right-click a pet of another type."));
    click(&mut h, &state, "pet type");
    click(&mut h, &state, "pet type Combat");
    // A right-click on a row opens its menu.
    let r = control(&h, "pet row 31");
    h.move_to(r.x + 20.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.frame(&state);
    click(&mut h, &state, "pet row Move to Healing");
    assert_eq!(
        asked(&mut h),
        [ItemsAsk::PetKind(
            "Frost K'nath Essence (50)".into(),
            Some(PetKind::Healing)
        )]
    );
    // Escape closes an open list.
    click(&mut h, &state, "pet sort");
    assert!(h.ui.windows.item_rules.takes_escape());
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    assert!(!h.ui.windows.item_rules.takes_escape());
}

#[test]
fn ra_pets_shows_hides_and_toggles_the_window() {
    let state = world();
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    h.frame(&state);
    h.ui.windows.pets_window("toggle", 0.0);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Items));
    h.ui.windows.pets_window("show", 0.0);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Items));
    h.ui.windows.pets_window("toggle", 0.0);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Items));
    h.ui.windows.pets_window("hide", 0.0);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Items));
}

#[test]
fn every_pets_control_is_big_enough_and_every_line_follows_the_text_rules() {
    let state = world();
    let (mut h, _) = pets_open(&state);
    for kind in ["Combat", "Healing", "Cosmetic"] {
        click(&mut h, &state, "pet type");
        click(&mut h, &state, &format!("pet type {kind}"));
        h.frame(&state);
        let names: Vec<String> =
            h.ui.windows
                .item_rules
                .controls
                .iter()
                .filter(|(n, _)| n.starts_with("pet"))
                .map(|(n, _)| n.clone())
                .collect();
        let mut all: Vec<String> = h.ui.windows.item_rules.texts.clone();
        for name in &names {
            let r = control(&h, name);
            assert!(r.h >= 20.0 && r.w >= 20.0, "{name}: {r:?}");
            h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
            for _ in 0..30 {
                h.frame(&state);
            }
            all.extend(h.ui.windows.item_rules.texts.clone());
        }
        for t in &all {
            assert_eq!(breaks_text_rules(t), None, "{t:?}");
        }
    }
}
