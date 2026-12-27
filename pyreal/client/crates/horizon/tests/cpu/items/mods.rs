//! DreamWeave's item mods: an item's details mark a mod's high roll and an ability the character
//! has no rank in, a comparison lists its mods beside the worn item's, a weapon's details name
//! its aura, and the DreamWeave window's Mods page assesses what is worn and adds its mods up.
//! Off DreamWeave, and with Show DreamWeave Interface off, none of it shows.

use pyreal_client_contract::view::DropTarget;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::appraisals::Appraised;
use pyreal_horizon::ui::game::{ExaminePane, Examined, GameState, Item};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::dreamweave::catalog::Ability;
use pyreal_horizon::ui::panels::dreamweave::native::{self, MODS_PAGE};
use pyreal_horizon::ui::panels::item_tip::Comparison;
use pyreal_horizon::ui::panels::loot_editor::model;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_presentation::item_mods;
use pyreal_primitives::ObjectId;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const NEW_HELM: ObjectId = ObjectId(0x8000_0030);
const OLD_HELM: ObjectId = ObjectId(0x8000_0031);
const BOW: ObjectId = ObjectId(0x8000_0032);
const HEAD: u32 = 0x1;
const MISSILE: u32 = 0x0040_0000;

const NEW_MODS: &str = "Property Details:\n\
- Deadeye [92%]: +2.5% missile damage (Works without the ability)\n\
- Splitshot [40%]: +3.5% extra-arrow damage multiplier (Requires Multishot trained)\n\
- Mod Capacity: 2";
const OLD_MODS: &str = "Property Details:\n\
- Bulwark [75%]: +1.5% damage reduction (Works without the ability)\n\
- Deadeye [50%]: +1.4% missile damage (Works without the ability)";
const BOW_MODS: &str = "Weapon Mods:\n\
- Ambush [80%]: +24% damage against a full-health target\n\
- Devastation [83%]: +5 critical damage rating\n\
- Heft [72%]: +15.8 damage\n\
- Precision [84%]: +20.9% critical chance";

fn thing(id: ObjectId, name: &str, worn: u32, place: u32) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(1),
        worn,
        equip_locations: place,
        ..Item::default()
    }
}

/// On `server`, a helm and a bow in the pack and a cap on the head, all assessed.
fn carrying(server: Option<&str>) -> GameState {
    let assessed = |id, title: &str, use_text: &str| Appraised {
        id,
        delivery: 1,
        success: true,
        detail: Examined {
            id,
            pane: ExaminePane::Item,
            title: title.into(),
            runs: vec![
                ("Value: 1,200".into(), false, 0),
                (use_text.into(), false, 0),
            ],
            ..Examined::default()
        },
        mods: item_mods::read(use_text),
        ..Appraised::default()
    };
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "dreamweave.test:9000".into(),
        server_id: server.map(Into::into),
        player_id: Some(ME),
        pack: vec![
            thing(NEW_HELM, "Steel Helm", 0, HEAD),
            thing(BOW, "Yew Bow", 0, MISSILE),
        ],
        equipped: vec![thing(OLD_HELM, "Leather Cap", HEAD, HEAD)],
        appraised: vec![
            assessed(NEW_HELM, "Steel Helm", NEW_MODS),
            assessed(OLD_HELM, "Leather Cap", OLD_MODS),
            assessed(BOW, "Yew Bow", BOW_MODS),
        ],
        ..GameState::default()
    }
}

/// The inventory open with Shift held, the pointer rested on pack slot `index`.
fn rest_on(h: &mut Harness, state: &GameState, index: u32) {
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.input.shift = true;
    h.frame(state);
    // The character has no rank in Multishot.
    h.ui.windows.dreamweave.catalog.abilities = vec![Ability {
        display: "Multishot".into(),
        rank: 0,
        ..Ability::default()
    }];
    let at = h
        .ui
        .drops
        .iter()
        .rev()
        .find(|(_, t)| {
            matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: i, container, .. })) if *i == index && *container == ME)
        })
        .map(|(r, _)| *r)
        .expect("the slot is on screen");
    h.move_to(at.x + at.w / 2.0, at.y + at.w / 2.0);
    for _ in 0..30 {
        h.input.shift = true;
        h.frame(state);
    }
}

#[test]
fn a_modded_item_s_details_mark_its_mods_and_compare_them_on_dreamweave() {
    let state = carrying(Some("dreamweave"));
    let mut h = Harness::new(Default::default());
    rest_on(&mut h, &state, 0);
    let shown = h.ui.windows.item_details().to_vec();
    assert_eq!(shown.len(), 2, "the helm, then the cap it would replace");
    // The high roll is green and the untrained ability's note is red.
    let marked = |text: &str, colour: u8| {
        let pieces = shown[0].pieces.iter().flatten();
        pieces.filter(|(t, c)| t == text && *c == colour).count()
    };
    assert_eq!(marked("[92%]", 1), 1);
    assert_eq!(marked("(Requires Multishot trained)", 2), 1);
    assert_eq!(marked("[40%]", 1), 0, "a low roll is left plain");
    // The mods beside the worn cap's: more Deadeye, a mod the cap lacks, one only it has.
    let Comparison::Differences(c) = &shown[0].comparisons[0] else {
        panic!("{:?}", shown[0].comparisons);
    };
    let rows: Vec<(&str, String, String, Option<bool>)> = c
        .mods
        .iter()
        .map(|d| (d.name.as_str(), d.shown_item(), d.shown_by(), d.better))
        .collect();
    assert_eq!(
        rows,
        [
            ("Deadeye", "+2.5%".into(), "+1.1%".into(), Some(true)),
            ("Splitshot", "+3.5%".into(), "+3.5%".into(), Some(true)),
            ("Bulwark", "+0%".into(), "-1.5%".into(), Some(false)),
        ]
    );
    // Armor has no weapon mods, so no line about an aura.
    assert!(shown[0].lines.iter().all(|(l, _)| !l.contains("aura")));
}

#[test]
fn a_weapon_s_details_end_with_its_summed_rolls_and_its_aura() {
    let state = carrying(Some("dreamweave"));
    let mut h = Harness::new(Default::default());
    rest_on(&mut h, &state, 1);
    let shown = h.ui.windows.item_details().to_vec();
    let last = shown[0].lines.last().map(|(l, _)| l.as_str());
    assert_eq!(
        last,
        Some(
            "Its weapon mod rolls add up to 319%. That earns the Exceptional aura. The Elite aura starts at 350%."
        )
    );
}

#[test]
fn off_dreamweave_and_with_its_interface_off_the_mods_are_plain_text() {
    for (server, shown_option) in [(None, true), (Some("dreamweave"), false)] {
        let state = carrying(server);
        let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
            server_interfaces: shown_option,
            ..Default::default()
        });
        for slot in 0..2 {
            rest_on(&mut h, &state, slot);
            let shown = h.ui.windows.item_details().to_vec();
            assert!(shown[0].pieces.is_empty(), "{server:?}: no marks");
            assert!(shown[0].lines.iter().all(|(l, _)| !l.contains("aura")));
            for c in &shown[0].comparisons {
                let Comparison::Differences(c) = c else {
                    panic!("{c:?}");
                };
                assert!(c.mods.is_empty(), "{server:?}: no mods compared");
            }
            // The text itself is there as the server sent it.
            assert!(shown[0]
                .lines
                .iter()
                .any(|(l, _)| l.starts_with("- Deadeye") || l.starts_with("- Ambush")));
        }
    }
}

/// The DreamWeave window opened on `page`, where it is offered: what the next frames asked for.
fn open_on(h: &mut Harness, state: &GameState, page: usize) -> Vec<UiRequest> {
    h.frame(state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.ui.windows.dreamweave.page = page;
    (0..60).flat_map(|_| h.frame(state).requests).collect()
}

/// Assess Looted Items off, so nothing but the Mods page asks about what is worn.
fn quiet() -> pyreal_horizon::options::HorizonOptions {
    pyreal_horizon::options::HorizonOptions {
        assess_looted: false,
        ..Default::default()
    }
}

type Tip = (String, Vec<String>);

/// The tooltips met going down the DreamWeave window `from_right` of its right edge, in order,
/// and where the last was met.
fn tips_down(h: &mut Harness, state: &GameState, from_right: f32) -> (Vec<Tip>, (f32, f32)) {
    let rects = h.ui.windows.rects(1.0);
    let (_, r) = rects
        .into_iter()
        .find(|(w, _)| *w == WindowId::DreamWeave)
        .expect("the window is open");
    let mut seen: Vec<Tip> = Vec::new();
    let mut last = (0.0, 0.0);
    let mut y = r.y + 100.0;
    while y < r.bottom() {
        h.move_to(r.right() - from_right, y);
        h.frame(state);
        if let Some(tip) = h.ui.windows.tip().filter(|t| seen.last() != Some(t)) {
            seen.push(tip.clone());
            last = (r.right() - from_right, y);
        }
        y += 4.0;
    }
    (seen, last)
}

#[test]
fn the_character_window_has_no_mods_tab_on_dreamweave() {
    let assess = |r: &UiRequest| matches!(r, UiRequest::Appraise(id) if *id == OLD_HELM);
    let mut state = carrying(Some("dreamweave"));
    state.appraised.retain(|a| a.id != OLD_HELM);
    let mut h = Harness::new(quiet());
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    h.frame(&state);
    let tabs = h.ui.windows.character_tabs(&state);
    assert_eq!(tabs, ["Attributes", "Skills", "Profile", "Sets"]);
    // Each of its tabs shown in turn, none asks about what is worn.
    let mut asked = Vec::new();
    for _ in 0..tabs.len() {
        let snap = h.input.nav.last.clone();
        let bar = snap.tabs_in(snap.layers.len()).expect("the tabs are noted");
        h.input.pad.tab_step = Some((bar, 1));
        asked.extend((0..30).flat_map(|_| h.frame(&state).requests));
    }
    assert_eq!(asked.iter().filter(|r| assess(r)).count(), 0);
}

#[test]
fn the_dreamweave_window_offers_the_mods_page_which_assesses_what_is_worn() {
    let assess = |r: &UiRequest| matches!(r, UiRequest::Appraise(id) if *id == OLD_HELM);
    // Mods stands between Abilities and Bank.
    assert_eq!(
        native::PAGES[MODS_PAGE - 1..=MODS_PAGE + 1],
        ["Abilities", "Mods", "Bank"]
    );
    // The worn cap is not assessed yet: the page asks about it once.
    let mut state = carrying(Some("dreamweave"));
    state.appraised.retain(|a| a.id != OLD_HELM);
    let mut h = Harness::new(quiet());
    let asked = open_on(&mut h, &state, MODS_PAGE);
    assert!(h.ui.windows.is_open(WindowId::DreamWeave));
    assert_eq!(asked.iter().filter(|r| assess(r)).count(), 1);
    // Another page of the window asks nothing about it.
    let mut h = Harness::new(quiet());
    let asked = open_on(&mut h, &state, native::BANK_PAGE);
    assert_eq!(asked.iter().filter(|r| assess(r)).count(), 0);
    // Off DreamWeave the window is not offered, and nothing is asked.
    let mut state = carrying(None);
    state.appraised.retain(|a| a.id != OLD_HELM);
    let mut h = Harness::new(quiet());
    let asked = open_on(&mut h, &state, MODS_PAGE);
    assert!(!h.ui.windows.is_open(WindowId::DreamWeave));
    assert_eq!(asked.iter().filter(|r| assess(r)).count(), 0);
}

#[test]
fn the_mods_page_reads_the_class_ability_ranks_as_it_opens() {
    use pyreal_horizon::ui::quiet::Ask;
    let state = carrying(Some("dreamweave"));
    let mut h = Harness::new(quiet());
    h.frame(&state);
    h.ui.windows.dreamweave.page = MODS_PAGE;
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.frame(&state);
    assert!(h.ui.windows.dreamweave.reading(Ask::AbilityList));
}

#[test]
fn a_row_of_the_mods_page_names_the_items_that_carry_its_mod() {
    let state = carrying(Some("dreamweave"));
    let mut h = Harness::new(quiet());
    open_on(&mut h, &state, MODS_PAGE);
    let line = |name: &str, item: &str| (name.to_owned(), vec![item.to_owned()]);
    assert_eq!(
        tips_down(&mut h, &state, 450.0).0,
        [
            line("Bulwark", "Leather Cap [75%]: +1.5% damage reduction"),
            line("Deadeye", "Leather Cap [50%]: +1.4% missile damage"),
        ]
    );
}

#[test]
fn a_mods_page_tooltip_at_the_screen_s_edge_stays_on_the_screen() {
    let state = carrying(Some("dreamweave"));
    // With the interface's own art, so the tooltip's words have their width.
    let mut h = Harness::with_built_in_art();
    // A screen that ends just past the window's right side, as tall as before so nothing is
    // made smaller.
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.frame(&state);
    let rects = h.ui.windows.rects(1.0);
    let (_, r) = rects
        .into_iter()
        .find(|(w, _)| *w == WindowId::DreamWeave)
        .expect("the window is open");
    h.screen = (r.right() + 6.0, h.screen.1);
    h.ui.windows.dreamweave.page = MODS_PAGE;
    h.frame(&state);
    // The pointer on a row's rolls, at the right of the list.
    let (seen, at) = tips_down(&mut h, &state, 60.0);
    assert_eq!(seen.len(), 2, "{seen:?}");
    h.move_to(at.0, at.1);
    h.frame(&state);
    assert_eq!(h.ui.windows.tip(), seen.last(), "the row's tooltip shows");
    let (sw, sh) = h.screen;
    let off = h
        .list
        .quads
        .iter()
        .filter(|q| q.dst.right() > sw + 0.5 || q.dst.bottom() > sh + 0.5 || q.dst.x < -0.5)
        .count();
    assert_eq!(off, 0, "quads drawn off the screen");
}

#[test]
fn the_loot_editor_offers_the_two_dreamweave_mod_requirements() {
    for ty in [7003, 7004] {
        assert!(model::ADDABLE.contains(&ty));
        assert_eq!(model::fields(ty).map(<[_]>::len), Some(2));
        assert_eq!(model::blank(ty).lines, ["", "0"]);
        assert!(model::never_matches(ty).is_none());
    }
    let q = model::LootReq {
        ty: 7003,
        lines: vec!["^Precision$".into(), "90".into()],
    };
    assert_eq!(model::type_name(7003), "DreamWeave mod roll at least");
    assert_eq!(
        model::words(&q),
        "a DreamWeave mod matching \"^Precision$\" with a roll of at least 90"
    );
    let q = model::LootReq { ty: 7004, ..q };
    assert_eq!(
        model::words(&q),
        "a DreamWeave mod matching \"^Precision$\" with a number of at least 90"
    );
}

/// Not a claim: an instrument that draws DreamWeave's item mods with the interface's own art
/// into `<PYREAL_UI_SHOTS>/`: the DreamWeave window's Mods page (`mods-page.png`), its end with
/// a row's tooltip (`mods-page-end.png`), that tooltip at the screen's edge
/// (`mods-page-edge.png`), the page with the ranks not read (`mods-page-unread.png`), the
/// Character window (`mods-character.png`), a helm's details beside the worn cap's
/// (`mods-helm.png`) and a bow's with its aura (`mods-bow.png`).
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_dreamweave_s_item_mods_for_a_person_to_look_at() {
    use std::sync::Arc;

    use pyreal_horizon::art::Art;
    use pyreal_horizon::draw::Rect;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    pyreal_client_contract::options::store::init();
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)));
    let harness = || Harness {
        ui: pyreal_horizon::ui::HorizonUi::new(Arc::clone(&art), Default::default()),
        list: pyreal_horizon::draw::DrawList::default(),
        input: pyreal_horizon::ui::input::InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    // What is worn: the cap, a coat with two mods that need an ability, a bow, a ring and more
    // armor, so the list is longer than its page.
    let mut state = carrying(Some("dreamweave"));
    let more = [
        (
            ObjectId(0x8000_0040),
            "Leather Coat",
            0x2,
            "Property Details:\n\
- Deadeye [92%]: +2.5% missile damage (Works without the ability)\n\
- Lingering Fury [75%]: +1.5s Frenzy stack window (Requires Frenzy trained)\n\
- Splitshot [40%]: +3.5% extra-arrow damage multiplier (Requires Multishot trained)",
        ),
        (
            ObjectId(0x8000_0041),
            "Yew Longbow",
            MISSILE,
            "Property Details:\n\
- Harbinger's Guard [70%]: +84 shield armor\n\n\
Weapon Mods:\n\
- Devastation [67%]: +4 critical damage rating\n\
- Execution [85%]: +42.5% critical damage\n\
- Precision [78%]: +19.6% critical chance",
        ),
        (
            ObjectId(0x8000_0042),
            "Gold Ring",
            0x0004_0000,
            "Property Details:\n\
- Aspects: Attack 1 / Defense 2 / Utility 0 (3 of 10)\n\
- Fortitude: 2% less damage taken\n\
- Penetration: +0.4% elemental damage, or 0.8% of elemental resistance ignored if that is greater",
        ),
        (
            ObjectId(0x8000_0043),
            "Steel Gauntlets",
            0x20,
            "Property Details:\n\
- Riposte [81%]: +4.1% riposte chance (Requires Riposte trained)\n\
- Thorns [66%]: +12 thorns damage (Works without the ability)",
        ),
        (
            ObjectId(0x8000_0044),
            "Steel Greaves",
            0x4000,
            "Property Details:\n\
- Echo Cast [33%]: +1.7% echo chance (Requires Echo Cast trained)\n\
- Heavy Blows [58%]: +2.9% melee damage (Works without the ability)",
        ),
        (
            ObjectId(0x8000_0045),
            "Leather Boots",
            0x100,
            "Property Details:\n\
- Attack Speed [73%]: +3.7% attack speed (Works without the ability)\n\
- Bloodlust [88%]: +2.2% damage after a kill (Works without the ability)",
        ),
        (
            ObjectId(0x8000_0046),
            "Steel Bracers",
            0x1000,
            "Property Details:\n\
- Executioner [91%]: +4.6% damage against a wounded target (Works without the ability)\n\
- Venom [45%]: +9 poison damage a second (Works without the ability)",
        ),
    ];
    for (id, name, place, use_text) in more {
        state.equipped.push(thing(id, name, place, place));
        let mut a = state.appraised[0].clone();
        a.id = id;
        a.detail.id = id;
        a.detail.title = name.into();
        a.detail.runs[1].0 = use_text.into();
        a.mods = item_mods::read(use_text);
        state.appraised.push(a);
    }
    let window = |h: &Harness, id: WindowId| {
        let rects = h.ui.windows.rects(1.0);
        let r = rects.into_iter().find(|(w, _)| *w == id).map(|(_, r)| r);
        r.map(|r| Rect::new(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0))
    };
    // The ranks as read: none in Multishot and Echo Cast, some in Frenzy and Riposte.
    let ranks = |h: &mut Harness| {
        for line in [
            "Class abilities:",
            "  Multishot (multishot) - rank 0/3, next rank costs 2 points",
            "  Frenzy (frenzy) - rank 1/3, next rank costs 4 points",
            "  Echo Cast (echocast) - rank 0/3, next rank costs 2 points",
            "  Riposte (riposte) - rank 2/3, next rank costs 6 points",
        ] {
            h.ui.windows.dreamweave.catalog.hear(line);
        }
    };
    // Its reads have nobody to answer here: they are let go before the pictures.
    let settle = |h: &mut Harness, state: &GameState| {
        for _ in 0..400 {
            h.ui.windows.dreamweave.wanted.clear();
            h.frame(state);
        }
    };
    let mut h = harness();
    open_on(&mut h, &state, MODS_PAGE);
    settle(&mut h, &state);
    let part = window(&h, WindowId::DreamWeave);
    crate::ui_shots::write_part(&dir.join("mods-page-unread.png"), &h, &art, part);
    ranks(&mut h);
    h.frame(&state);
    crate::ui_shots::write_part(&dir.join("mods-page.png"), &h, &art, part);
    // The list scrolled to its end, the pointer on a row.
    let at = part.expect("the window is open");
    h.move_to(at.x + at.w * 0.5, at.y + at.h * 0.5);
    h.input.wheel = -40.0;
    for _ in 0..30 {
        h.frame(&state);
    }
    crate::ui_shots::write_part(&dir.join("mods-page-end.png"), &h, &art, part);
    // A screen that ends just past the window, the pointer on a row's rolls.
    h.screen = (at.right() + 4.0, h.screen.1);
    h.move_to(at.right() - 70.0, at.y + at.h * 0.5);
    for _ in 0..30 {
        h.frame(&state);
    }
    crate::ui_shots::write(&dir.join("mods-page-edge.png"), &h, &art);
    // The Character window, with titles: no Mods tab.
    let mut h = harness();
    state.titles.titles = vec![(1, "Swordsman".into())];
    h.frame(&state);
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    h.frame(&state);
    let part = window(&h, WindowId::Character);
    crate::ui_shots::write_part(&dir.join("mods-character.png"), &h, &art, part);
    state.titles.titles.clear();
    for (slot, name) in [(0, "mods-helm.png"), (1, "mods-bow.png")] {
        let mut h = harness();
        rest_on(&mut h, &state, slot);
        crate::ui_shots::write(&dir.join(name), &h, &art);
    }
}
