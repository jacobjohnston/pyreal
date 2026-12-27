//! The Spellbook window and the spell bar: what a click, a drag or a switch there asks the game
//! for, and when the spell bar is up.

use pyreal_client_contract::combat_mode::{MAGIC, MELEE, NONCOMBAT};
use pyreal_client_contract::spellbook::SpellTopic;
use pyreal_client_contract::view::SpellExamineView;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::{GameState, Spell};
use pyreal_horizon::ui::kit::{Drop, BODY_TOP};
use pyreal_horizon::ui::panels::spell_filters::{level_bit, Off, SpellFilters};
use pyreal_horizon::ui::panels::{
    component_columns, spell_all_filter_rect, spell_filter_rects, spell_level_row, spell_list_rect,
    WindowId,
};

use crate::Harness;

const FLAME_BOLT: u32 = 7;

fn caster(combat_mode: u32) -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode,
        spells: vec![Spell {
            charge: None,
            id: FLAME_BOLT,
            name: "Flame Bolt I".into(),
            school: 1,
            level: 1,
            ac_icon: 0,
            icon_power: 0,
            bitfield: 0,
            topic: None,
        }],
        spell_tabs: vec![vec![8, 9]],
        spell_detail: Some((
            FLAME_BOLT,
            SpellExamineView {
                name: "Flame Bolt I".into(),
                school: 1,
                ..SpellExamineView::default()
            },
        )),
        ..GameState::default()
    }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// The Spellbook window's body, as it was last laid out (the interface at scale 1).
fn body(h: &Harness) -> Rect {
    let (x, y) =
        h.ui.windows
            .state(WindowId::Actions)
            .pos
            .expect("the window was drawn");
    let ((w, wh), _) = WindowId::Actions.geometry();
    Rect::new(x + 12.0, y + BODY_TOP, w - 24.0, wh - BODY_TOP - 10.0)
}

/// The spell list's area, under the tabs, the search box and the row of level filters.
fn list(h: &Harness) -> Rect {
    spell_list_rect(body(h), 1.0)
}

/// The spellbook open on the War tab with its spell chosen.
fn open_on_flame_bolt(state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.frame(state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(state);
    }
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h
}

fn click(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.press();
    let mut requests = h.frame(state).requests;
    h.release();
    requests.extend(h.frame(state).requests);
    requests
}

#[test]
fn the_spell_bar_is_up_only_while_the_character_fights_with_magic_or_carries_a_spell() {
    let spell_slots = |state: &GameState| {
        let mut h = Harness::new(Default::default());
        h.frame(state);
        h.ui.drops
            .iter()
            .filter(|(_, d)| matches!(d, Some(Drop::SpellSlot { .. })))
            .count()
    };
    assert_eq!(spell_slots(&caster(MELEE)), 0);
    assert_eq!(spell_slots(&caster(MAGIC)), 12);
}

/// All's box, at the right end of the row of filters.
fn all_box(h: &Harness) -> (f32, f32) {
    let all = spell_all_filter_rect(spell_level_row(body(h), 1.0), 1.0);
    (all.x + 10.0, all.y + all.h / 2.0)
}

/// The level filters' icons in the window's row: as many as the world has levels.
fn level_icons(h: &Harness, count: usize) -> Vec<Rect> {
    spell_filter_rects(spell_level_row(body(h), 1.0), 1.0, &[count]).remove(0)
}

/// The levels off on the War tab.
fn war_levels_off(h: &Harness) -> u16 {
    h.ui.windows.spell_filters.off(0).levels
}

#[test]
fn a_level_icon_hides_that_level_s_spells_and_shows_them_again() {
    let mut state = caster(MAGIC);
    state.spells = vec![
        war(1, "Acid Stream I", SpellTopic::Acid),
        Spell {
            level: 8,
            ..war(2, "Incantation of Acid Stream", SpellTopic::Acid)
        },
    ];
    let mut h = open_on_flame_bolt(&state);
    let i = centre(level_icons(&h, 8)[0]);
    assert!(
        click(&mut h, &state, i).is_empty(),
        "the server hears nothing"
    );
    assert_eq!(war_levels_off(&h), level_bit(1));
    assert_eq!(first_listed(&mut h, &state), Some(2), "level I hidden");
    click(&mut h, &state, i);
    assert_eq!(first_listed(&mut h, &state), Some(1), "level I shown again");
}

#[test]
fn each_era_has_icons_for_its_own_levels_and_the_next_place_does_nothing() {
    use pyreal_primitives::EraId;
    for (era, count) in [(EraId::Infiltration, 7), (EraId::Launch, 6)] {
        let mut state = caster(MAGIC);
        state.world_services.era_ui = pyreal_client_contract::era::EraUiFacts::for_profile(era);
        let mut h = open_on_flame_bolt(&state);
        let icons = level_icons(&h, 8);
        let stops: Vec<Rect> = h.input.nav.last.targets.iter().map(|t| t.rect).collect();
        assert!(icons[..count].iter().all(|r| stops.contains(r)), "{era:?}");
        assert!(!stops.contains(&icons[count]), "{era:?}: no more levels");
        click(&mut h, &state, centre(icons[count - 1]));
        let last = level_bit(u32::try_from(count).unwrap());
        assert_eq!(war_levels_off(&h), last, "{era:?}");
        // All switches off the levels there are.
        let all = all_box(&h);
        click(&mut h, &state, all);
        assert_eq!(war_levels_off(&h), 0, "{era:?}: all on");
        click(&mut h, &state, all);
        assert_eq!(war_levels_off(&h), last * 2 - 1, "{era:?}: all off");
    }
}

/// Each level icon is a stop for the pad's focus, and its tooltip is the level's name, on or off.
#[test]
fn each_level_icon_is_a_pad_stop_with_a_tooltip_of_its_name() {
    let state = caster(MAGIC);
    let mut h = open_on_flame_bolt(&state);
    let icons = level_icons(&h, 8);
    click(&mut h, &state, centre(icons[2]));
    let stops: Vec<Rect> = h.input.nav.last.targets.iter().map(|t| t.rect).collect();
    for (i, r) in icons.iter().enumerate() {
        assert!(stops.contains(r), "level {} is a stop", i + 1);
    }
    let tip = |h: &mut Harness, at: Rect| {
        h.move_to(at.x + at.w / 2.0, at.y + at.h / 2.0);
        h.frame(&state);
        h.frame(&state);
        h.ui.windows.tip().cloned()
    };
    assert_eq!(
        tip(&mut h, icons[2]),
        Some(("Level III".into(), vec![])),
        "off"
    );
    assert_eq!(
        tip(&mut h, icons[3]),
        Some(("Level IV".into(), vec![])),
        "on"
    );
}

/// At interface scales 1, 1.5 and 2 Life's filters, the longest row, stay square, in their row,
/// apart, in order and clear of All.
#[test]
fn the_filter_icons_fit_their_row_at_each_interface_scale() {
    let ((w, h), _) = WindowId::Actions.geometry();
    for k in [1.0, 1.5, 2.0] {
        let body = Rect::new(0.0, 0.0, (w - 24.0) * k, (h - BODY_TOP - 10.0) * k);
        let row = spell_level_row(body, k);
        let groups = spell_filter_rects(row, k, &[8, 2, 8]);
        let icons: Vec<Rect> = groups.iter().flatten().copied().collect();
        assert_eq!(icons.len(), 18);
        for r in &icons {
            assert!((r.w - r.h).abs() < 0.5, "square at {k}");
            assert!(
                r.y >= row.y - 0.5 && r.bottom() <= row.bottom() + 0.5,
                "in the row at {k}"
            );
        }
        for pair in icons.windows(2) {
            assert!(pair[1].x - pair[0].right() >= 4.0 * k, "apart at {k}");
        }
        for pair in groups.windows(2) {
            assert!(
                pair[1][0].x - pair[0].last().unwrap().right() >= 12.0 * k,
                "room for a line at {k}"
            );
        }
        let all = spell_all_filter_rect(row, k);
        assert!(all.x - icons[17].right() >= 12.0 * k, "clear of All at {k}");
        assert!(all.right() <= body.right() + 0.5, "All at the end at {k}");
        assert!(
            row.bottom() <= spell_list_rect(body, k).y,
            "above the list at {k}"
        );
    }
}

/// The icons of the open school's own filters after eight levels, in groups of so many.
fn school_icons(h: &Harness, groups: &[usize]) -> Vec<Vec<Rect>> {
    let groups = [&[8], groups].concat();
    let mut rects = spell_filter_rects(spell_level_row(body(h), 1.0), 1.0, &groups);
    rects.remove(0);
    rects
}

/// A War spell and what it is about.
fn war(id: u32, name: &str, topic: SpellTopic) -> Spell {
    Spell {
        charge: None,
        id,
        name: name.into(),
        school: 1,
        level: 1,
        ac_icon: 0,
        icon_power: 0,
        bitfield: 0,
        topic: Some(topic),
    }
}

/// Which spell the list's first row chooses, after a click there; the one chosen
/// before with nothing listed.
fn first_listed(h: &mut Harness, state: &GameState) -> Option<u32> {
    let l = list(h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state).examine_spell
}

/// Three War spells, listed Acid Stream, Flame Bolt, Frost Bolt, and the War tab open.
fn three_elements() -> (GameState, Harness) {
    let mut state = caster(MAGIC);
    state.spells = vec![
        war(1, "Acid Stream I", SpellTopic::Acid),
        war(2, "Flame Bolt I", SpellTopic::Fire),
        war(3, "Frost Bolt I", SpellTopic::Cold),
    ];
    let h = open_on_flame_bolt(&state);
    (state, h)
}

#[test]
fn an_element_s_icon_hides_its_spells_alone_and_shows_them_again() {
    let (state, mut h) = three_elements();
    let icons = school_icons(&h, &[7]).remove(0);
    let (fire, acid) = (centre(icons[3]), centre(icons[5]));
    assert!(
        click(&mut h, &state, acid).is_empty(),
        "the server hears nothing"
    );
    assert_eq!(first_listed(&mut h, &state), Some(2), "acid hidden");
    let tip = |h: &mut Harness, at: (f32, f32)| {
        h.move_to(at.0, at.1);
        h.frame(&state);
        h.frame(&state);
        h.ui.windows.tip().cloned()
    };
    let named = |name: &str| Some((name.to_owned(), Vec::new()));
    assert_eq!(tip(&mut h, acid), named("Acid"));
    assert_eq!(tip(&mut h, fire), named("Fire"));
    click(&mut h, &state, fire);
    assert_eq!(first_listed(&mut h, &state), Some(3), "fire hidden too");
    click(&mut h, &state, acid);
    assert_eq!(first_listed(&mut h, &state), Some(1), "acid shown again");
}

/// All goes with the levels and the school's own filters: with any one off it switches them all
/// on, and with every one on, off.
#[test]
fn all_switches_the_levels_and_the_school_s_own_filters() {
    let (state, mut h) = three_elements();
    let acid = centre(school_icons(&h, &[7]).remove(0)[5]);
    let all = all_box(&h);
    click(&mut h, &state, acid);
    click(&mut h, &state, all);
    assert_eq!(h.ui.windows.spell_filters.off(0), Off::default());
    assert_eq!(first_listed(&mut h, &state), Some(1), "acid on again");
    assert!(
        click(&mut h, &state, all).is_empty(),
        "the server hears nothing"
    );
    let every = Off {
        levels: 0xFF,
        own: 0x7F,
    };
    assert_eq!(h.ui.windows.spell_filters.off(0), every);
    click(&mut h, &state, all);
    assert_eq!(first_listed(&mut h, &state), Some(1), "all on again");
}

/// Show the tab `label` of the spellbook's first ones.
fn open_tab(h: &mut Harness, state: &GameState, label: &str) {
    let labels = ["War", "Life", "Item", "Creature"];
    let b = body(h);
    let heads = pyreal_horizon::ui::kit::tab_rects_for(
        &pyreal_horizon::ui::paint::Painter {
            list: &mut pyreal_horizon::draw::DrawList::default(),
            art: &pyreal_horizon::art::Art::empty(),
            scale: 1.0,
            screen: h.screen,
            fade: 1.0,
        },
        Rect::new(b.x, b.y, b.w, 26.0),
        &labels,
        0,
    );
    let i = labels.iter().position(|l| *l == label).unwrap();
    click(h, state, centre(heads[i]));
}

/// Each tab has levels, filters and an All of its own.
#[test]
fn a_filter_switched_on_one_tab_leaves_the_other_tabs_as_they_were() {
    let (mut state, _) = three_elements();
    state.spells.push(Spell {
        school: 2,
        ..war(4, "Acid Protection Self I", SpellTopic::Acid)
    });
    let mut h = open_on_flame_bolt(&state);
    let all = all_box(&h);
    click(&mut h, &state, all);
    open_tab(&mut h, &state, "Life");
    assert_eq!(first_listed(&mut h, &state), Some(4), "Life's are all on");
    let level = centre(level_icons(&h, 8)[1]);
    click(&mut h, &state, level);
    let off = |h: &Harness, tab: usize| h.ui.windows.spell_filters.off(tab);
    assert_eq!(off(&h, 0).levels, 0xFF, "War's stay off");
    assert_eq!(off(&h, 1).levels, level_bit(2));
    // Life's All switches Life's alone.
    click(&mut h, &state, all);
    assert_eq!(off(&h, 1), Off::default());
    assert_eq!(off(&h, 0).levels, 0xFF, "War's are still off");
}

/// The filters are kept in the settings folder for each character, and come back with it.
#[test]
fn each_character_s_filters_are_kept_and_come_back() {
    let dir = std::env::temp_dir().join(format!("pyreal-horizon-spellbook-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut state = caster(MAGIC);
    let mut h = Harness::new(Default::default());
    h.ui.hud.settings_dir = Some(dir.clone());
    h.frame(&state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(&state);
    }
    let iii = centre(level_icons(&h, 8)[2]);
    click(&mut h, &state, iii);
    let kept = h.ui.windows.spell_filters.off(0);
    assert_eq!(kept.levels, level_bit(3));
    state.name = "Someone Else".into();
    h.frame(&state);
    assert_eq!(h.ui.windows.spell_filters.off(0), Off::default());
    let mut again = SpellFilters::default();
    again.load_for(Some(&dir), &state.address, "Tester");
    assert_eq!(again.off(0), kept);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fellowship's spell is for the caster and others, so it hides with both; a spell no filter
/// names stays.
#[test]
fn a_spell_hides_only_with_every_filter_it_belongs_to_off() {
    let mut state = caster(MAGIC);
    let creature = |id, name: &str, bitfield, topic| Spell {
        school: 4,
        bitfield,
        topic,
        ..war(id, name, SpellTopic::Skill)
    };
    let skill = Some(SpellTopic::Skill);
    state.spells = vec![
        creature(1, "A Mastery Self I", 0x8, skill),
        creature(2, "B Fellowship Mastery I", 0x2008, skill),
    ];
    let mut h = open_on_flame_bolt(&state);
    // A spell learned opens its school's tab.
    state.spells.push(creature(3, "C Dispel Other I", 0, None));
    h.frame(&state);
    h.frame(&state);
    let icons = school_icons(&h, &[2, 2]);
    assert_eq!(first_listed(&mut h, &state), Some(1));
    click(&mut h, &state, centre(icons[0][0]));
    assert_eq!(first_listed(&mut h, &state), Some(2), "Self off");
    click(&mut h, &state, centre(icons[1][1]));
    assert_eq!(first_listed(&mut h, &state), Some(3), "Skills off too");
}

#[test]
fn each_school_filter_is_a_pad_stop() {
    let (_, h) = three_elements();
    let icons = school_icons(&h, &[7]).remove(0);
    let stops: Vec<Rect> = h.input.nav.last.targets.iter().map(|t| t.rect).collect();
    assert!(icons.iter().all(|r| stops.contains(r)));
}

/// Each era's own spell table sorts its spells as their names say.
#[test]
#[ignore = "reads the three eras' data: PYREAL_TEST_DAT_DIR, PYREAL_TEST_PRETOD_DAT_DIR and PYREAL_TEST_LAUNCH_DAT_DIR"]
fn each_era_s_spells_are_sorted_as_their_names_say() {
    use pyreal_assets::Decode as _;
    use pyreal_dat::{testing, RetailDatStore};
    use pyreal_primitives::{AssetSource as _, EraId};
    use SpellTopic as T;
    let words: [(u32, &str, T); 26] = [
        (1, "Whirling Blade", T::Slashing),
        (1, "Force Bolt", T::Piercing),
        (1, "Shock Wave", T::Bludgeoning),
        (1, "Flame Bolt", T::Fire),
        (1, "Frost Volley", T::Cold),
        (1, "Acid Blast", T::Acid),
        (1, "Lightning Bolt", T::Lightning),
        (2, "Blade Protection", T::Slashing),
        (2, "Piercing Vulnerability", T::Piercing),
        (2, "Bludgeoning Protection", T::Bludgeoning),
        (2, "Fire Vulnerability", T::Fire),
        (2, "Cold Protection", T::Cold),
        (2, "Acid Protection", T::Acid),
        (2, "Lightning Vulnerability", T::Lightning),
        (2, "Heal Self", T::NoElement),
        (2, "Armor Other", T::NoElement),
        (3, "Swift Killer", T::Weapon),
        (3, "Blood Drinker", T::Weapon),
        (3, "Flame Bane", T::Armor),
        (3, "Impenetrability", T::Armor),
        (3, "Summon", T::Portal),
        (3, "Strengthen Lock", T::Lock),
        (4, "Strength Self", T::Attribute),
        (4, "Willpower Other", T::Attribute),
        (4, "Sprint Self", T::Skill),
        (4, "War Magic Mastery", T::Skill),
    ];
    let eras = [
        (EraId::Launch, testing::launch_dat_dir()),
        (EraId::Infiltration, testing::classic_dat_dir()),
        (EraId::Eor, None),
    ];
    for (era, dir) in eras {
        let store = if era == EraId::Eor {
            testing::open_store_or_fail()
        } else {
            RetailDatStore::open_classic_dir(&dir.expect("the older dats")).expect("they open")
        };
        let id = pyreal_primitives::DataId(0x0E00_000E);
        let table = pyreal_assets::tables::SpellTable::decode_payload_in(
            store.era_of(id),
            id,
            &store.read(id).expect("the spell table"),
        )
        .expect("the spell table decodes");
        for (school, word, topic) in words {
            // The numbered levels: the ones a player learns.
            let named: Vec<_> = table
                .spells
                .values()
                .filter(|b| b.school == school && b.name.contains(word))
                .filter(|b| b.name.ends_with(" III"))
                .collect();
            assert!(!named.is_empty(), "{era:?} has {word}");
            for b in named {
                assert_eq!(
                    pyreal_client_contract::spellbook::spell_topic(era, school, b.category),
                    Some(topic),
                    "{era:?}: {}",
                    b.name
                );
            }
        }
    }
}

/// The most common power among the spells of each level in a spell table, levels I to `levels`.
fn usual_powers(store: &pyreal_dat::RetailDatStore, levels: u32) -> Vec<u32> {
    use pyreal_assets::Decode as _;
    use pyreal_primitives::AssetSource as _;
    let id = pyreal_primitives::DataId(0x0E00_000E);
    let table = pyreal_assets::tables::SpellTable::decode_payload_in(
        store.era_of(id),
        id,
        &store.read(id).expect("the spell table"),
    )
    .expect("the spell table decodes");
    let mut counts = std::collections::HashMap::<(u32, u32), usize>::new();
    for b in table.spells.values() {
        let power = pyreal_rules::magic::scarab_power_level(
            pyreal_client_contract::spellbook::power_component(b.raw_comps[0], b.comp_key),
        );
        let level = pyreal_rules::magic::spell_level_by_rough_heuristic(power);
        *counts.entry((level, power)).or_default() += 1;
    }
    (1..=levels)
        .map(|level| {
            counts
                .iter()
                .filter(|((l, _), _)| *l == level)
                .max_by_key(|(_, n)| **n)
                .map_or(0, |((_, p), _)| *p)
        })
        .collect()
}

/// Each era's world gives each level filter the background most of that level's spells carry,
/// read from the End of Retail files beside it.
#[test]
#[ignore = "reads the three eras' data: PYREAL_TEST_DAT_DIR, PYREAL_TEST_PRETOD_DAT_DIR and PYREAL_TEST_LAUNCH_DAT_DIR"]
fn each_era_s_level_filters_take_their_spells_usual_background_from_end_of_retail() {
    use pyreal_dat::{testing, RetailDatStore};
    use pyreal_horizon::art::{AcArt as _, Art};
    use pyreal_horizon::ui::panels::level_icon_power;
    use pyreal_ui_logic::items::icon_background::SPELL_BACKGROUND_GROUP;
    let later = testing::dat_dir();
    let beside = |dir: Option<std::path::PathBuf>| {
        RetailDatStore::open_classic_with_modern(&dir.expect("the older dats"), &later)
            .expect("the older dats open with End of Retail's beside them")
    };
    let eor = testing::open_store_or_fail();
    let eras = [
        ("February 2005", beside(testing::classic_dat_dir()), 7),
        ("1999", beside(testing::launch_dat_dir()), 6),
        ("End of Retail", eor.clone(), 8),
    ];
    for (era, store, levels) in eras {
        let usual = usual_powers(&store, levels);
        let store = std::sync::Arc::new(store);
        let ui = store.interface_files();
        let art = Art::empty();
        art.set_ac_store(std::sync::Arc::clone(&store));
        for (level, power) in (1..=levels).zip(usual) {
            assert_eq!(
                level_icon_power(level),
                power,
                "{era}: level {level}'s usual power"
            );
            let ground = |s: &RetailDatStore| {
                pyreal_client_runtime::assets::enum_did(s, SPELL_BACKGROUND_GROUP, power)
            };
            assert!(
                ground(&eor).is_some(),
                "End of Retail has level {level}'s background"
            );
            assert_eq!(
                ground(&ui),
                ground(&eor),
                "{era}: level {level}'s is End of Retail's"
            );
            assert!(
                art.ac_spell_background(power).is_some(),
                "{era}: level {level} draws its background"
            );
        }
    }
}

#[test]
fn add_to_bar_puts_the_chosen_spell_at_the_end_of_the_current_spell_bar() {
    let state = caster(MAGIC);
    let mut h = open_on_flame_bolt(&state);
    let l = list(&h);
    let b = body(&h);
    let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
    // The details keep ten from the pane's sides and eight from its foot, with no art.
    let x = pane.x + 10.0;
    let bw = (pane.w - 20.0 - 8.0) / 2.0;
    let add = Rect::new(x, pane.bottom() - 36.0, bw, 28.0);
    assert!(
        click(&mut h, &state, centre(add)).contains(&UiRequest::AddSpellFavorite {
            spell_id: FLAME_BOLT,
            index: 2,
            tab: 0
        })
    );
}

/// The spell-bar requests among `requests`.
fn favourites(requests: Vec<UiRequest>) -> Vec<UiRequest> {
    requests
        .into_iter()
        .filter(|r| {
            matches!(
                r,
                UiRequest::AddSpellFavorite { .. } | UiRequest::RemoveSpellFavorite { .. }
            )
        })
        .collect()
}

#[test]
fn add_to_bar_moves_a_spell_the_tab_already_holds_to_its_end_instead_of_adding_it_twice() {
    let mut state = caster(MAGIC);
    state.spell_tabs = vec![vec![FLAME_BOLT, 8, 9]];
    let mut h = open_on_flame_bolt(&state);
    let l = list(&h);
    let b = body(&h);
    let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
    let x = pane.x + 10.0;
    let bw = (pane.w - 20.0 - 8.0) / 2.0;
    let add = Rect::new(x, pane.bottom() - 36.0, bw, 28.0);
    assert_eq!(
        favourites(click(&mut h, &state, centre(add))),
        vec![
            UiRequest::RemoveSpellFavorite {
                spell_id: FLAME_BOLT,
                tab: 0
            },
            UiRequest::AddSpellFavorite {
                spell_id: FLAME_BOLT,
                index: 2,
                tab: 0
            },
        ]
    );
}

#[test]
fn a_spell_dragged_from_the_spellbook_onto_a_tab_that_holds_it_moves_it_to_that_slot() {
    let mut state = caster(MAGIC);
    state.spell_tabs = vec![vec![8, 9, FLAME_BOLT]];
    let mut h = open_on_flame_bolt(&state);
    let target =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 0 }))
            .map(|(r, _)| *r)
            .expect("the spell bar's first slot");
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(&state);
    let (tx, ty) = centre(target);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    // It changes places with the spell in that slot, and the game's list follows the slots.
    assert_eq!(h.ui.hud.spell_slots.order(0), vec![FLAME_BOLT, 9, 8]);
    assert_eq!(
        crate::hud::hotbar::applied(&[8, 9, FLAME_BOLT], &favourites(dropped.requests)),
        vec![FLAME_BOLT, 9, 8]
    );
}

#[test]
fn a_spell_dragged_from_the_spellbook_onto_a_filled_slot_replaces_the_spell_there() {
    let mut state = caster(MAGIC);
    state.spell_tabs = vec![vec![8, 9]];
    let mut h = open_on_flame_bolt(&state);
    let target =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 0 }))
            .map(|(r, _)| *r)
            .expect("the spell bar's first slot");
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(&state);
    let (tx, ty) = centre(target);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    // The spell it lands on leaves the bar; the rest stay where they were.
    assert_eq!(h.ui.hud.spell_slots.order(0), vec![FLAME_BOLT, 9]);
    assert_eq!(h.ui.hud.spell_slots.get(0, 1), Some(9));
    assert_eq!(
        crate::hud::hotbar::applied(&[8, 9], &favourites(dropped.requests)),
        vec![FLAME_BOLT, 9]
    );
}

#[test]
fn a_spell_dragged_from_the_spellbook_onto_a_locked_bar_still_lands_there() {
    let mut state = caster(MAGIC);
    state.spell_tabs = vec![vec![8, 9]];
    let mut h = open_on_flame_bolt(&state);
    h.ui.options.bars_locked = true;
    h.frame(&state);
    let target =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 0 }))
            .map(|(r, _)| *r)
            .expect("the spell bar's first slot");
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(&state);
    let (tx, ty) = centre(target);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    assert_eq!(h.ui.hud.spell_slots.get(0, 0), Some(FLAME_BOLT));
    assert_eq!(
        crate::hud::hotbar::applied(&[8, 9], &favourites(dropped.requests)),
        vec![FLAME_BOLT, 9]
    );
}

#[test]
fn add_to_bar_on_locked_bars_still_adds_the_spell() {
    let mut state = caster(MAGIC);
    state.spell_tabs = vec![vec![8, 9]];
    let mut h = open_on_flame_bolt(&state);
    h.ui.options.bars_locked = true;
    h.frame(&state);
    let l = list(&h);
    let b = body(&h);
    let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
    let x = pane.x + 10.0;
    let bw = (pane.w - 20.0 - 8.0) / 2.0;
    let add = Rect::new(x, pane.bottom() - 36.0, bw, 28.0);
    assert!(
        click(&mut h, &state, centre(add)).contains(&UiRequest::AddSpellFavorite {
            spell_id: FLAME_BOLT,
            index: 2,
            tab: 0
        })
    );
}

#[test]
fn forget_asks_first_and_a_yes_removes_the_spell() {
    let state = caster(MAGIC);
    let mut h = open_on_flame_bolt(&state);
    let l = list(&h);
    let b = body(&h);
    let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
    // The details keep ten from the pane's sides and eight from its foot, with no art.
    let x = pane.x + 10.0;
    let bw = (pane.w - 20.0 - 8.0) / 2.0;
    let forget = Rect::new(x + bw + 8.0, pane.bottom() - 36.0, bw, 28.0);
    let asked = click(&mut h, &state, centre(forget));
    assert!(
        !asked
            .iter()
            .any(|r| matches!(r, UiRequest::RemoveSpell { .. })),
        "nothing is forgotten before the answer: {asked:?}"
    );
    h.input.keys = vec![pyreal_horizon::ui::input::vk::ENTER];
    let answered = h.frame(&state);
    assert!(answered.requests.contains(&UiRequest::RemoveSpell {
        spell_id: FLAME_BOLT
    }));
}

#[test]
fn a_spell_dragged_from_the_spellbook_onto_the_spell_bar_lands_in_that_slot() {
    let state = caster(MAGIC);
    let mut h = open_on_flame_bolt(&state);
    let target =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 1 }))
            .map(|(r, _)| *r)
            .expect("the spell bar's second slot");
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(&state);
    let (tx, ty) = centre(target);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    assert!(dropped.requests.contains(&UiRequest::AddSpellFavorite {
        spell_id: FLAME_BOLT,
        index: 1,
        tab: 0
    }));
}

#[test]
fn a_spell_dragged_from_the_spellbook_in_peace_brings_up_the_spell_bar_and_lands_there() {
    let state = caster(NONCOMBAT);
    let mut h = open_on_flame_bolt(&state);
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(&state);
    h.move_to(l.x + 60.0, l.y + 80.0);
    h.frame(&state);
    h.frame(&state);
    let target =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 1 }))
            .map(|(r, _)| *r)
            .expect("the spell bar is up while the spell is carried");
    let (tx, ty) = centre(target);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    assert!(dropped.requests.contains(&UiRequest::AddSpellFavorite {
        spell_id: FLAME_BOLT,
        index: 1,
        tab: 0
    }));
    // Dropped, the spell bar goes again with the stance.
    h.frame(&state);
    assert!(!h
        .ui
        .drops
        .iter()
        .any(|(_, d)| matches!(d, Some(Drop::SpellSlot { .. }))));
}

/// The chat lines among `requests`.
fn chat_text(requests: &[UiRequest]) -> Vec<String> {
    requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn add_to_bar_out_of_the_magic_stance_says_in_chat_where_the_spell_went() {
    for (mode, said) in [
        (
            NONCOMBAT,
            vec!["Flame Bolt I is on spell bar 1. Switch to magic mode to see it.".to_owned()],
        ),
        (MAGIC, Vec::new()),
    ] {
        let state = caster(mode);
        let mut h = open_on_flame_bolt(&state);
        let l = list(&h);
        let b = body(&h);
        let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
        let x = pane.x + 10.0;
        let bw = (pane.w - 20.0 - 8.0) / 2.0;
        let add = Rect::new(x, pane.bottom() - 36.0, bw, 28.0);
        let requests = click(&mut h, &state, centre(add));
        assert!(requests.contains(&UiRequest::AddSpellFavorite {
            spell_id: FLAME_BOLT,
            index: 2,
            tab: 0
        }));
        assert_eq!(chat_text(&requests), said, "combat mode {mode}");
    }
}

#[test]
fn a_click_on_a_spell_in_the_spell_bar_casts_it_when_the_button_comes_up() {
    let state = caster(MAGIC);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let slot =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 0 }))
            .map(|(r, _)| *r)
            .expect("the spell bar's first slot");
    assert!(click(&mut h, &state, centre(slot)).contains(&UiRequest::CastSpell { spell_id: 8 }));
}

const LEAD_SCARAB: u32 = 691;

/// The spellbook open on its Components tab, one component listed, ten of it wanted.
fn open_on_components() -> (Harness, GameState) {
    use pyreal_client_contract::view::{ComponentCategory, ComponentRow};
    let mut state = caster(MAGIC);
    state.world_services.era_ui.void_magic = true;
    state.world_services.features.spell_research = false;
    state.components = vec![ComponentCategory {
        category: 0,
        rows: vec![ComponentRow {
            wcid: LEAD_SCARAB,
            name: "Lead Scarab".into(),
            icon: None,
            owned: 3,
            desired: 10,
            object: None,
            tier: 1,
        }],
    }];
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(&state);
    }
    // The sixth tab (after the five schools), at the tabs' least width with no fonts.
    let b = body(&h);
    click(&mut h, &state, (b.x + 66.0 * 5.0 + 35.0, b.y + 13.0));
    (h, state)
}

/// The first component's wanted box and its up arrow, with no art (a scrollbar of 4 and its
/// gap of 6).
fn wanted(h: &Harness) -> (Rect, Rect) {
    let r = component_columns(body(h), 1.0, 10.0, 0, 0.0);
    (r.wanted, r.up)
}

fn sets(requests: &[UiRequest], level: i32) -> bool {
    requests.contains(&UiRequest::SetDesiredComponentLevel {
        wcid: LEAD_SCARAB,
        level,
    })
}

fn sets_any(requests: &[UiRequest]) -> bool {
    requests
        .iter()
        .any(|r| matches!(r, UiRequest::SetDesiredComponentLevel { .. }))
}

#[test]
fn a_wanted_count_typed_into_a_component_s_box_is_set_on_enter() {
    use pyreal_horizon::ui::input::vk;
    let (mut h, state) = open_on_components();
    let (field, _) = wanted(&h);
    assert!(!sets_any(&click(&mut h, &state, centre(field))));
    h.input.chars = "37".chars().collect();
    assert!(
        !sets_any(&h.frame(&state).requests),
        "nothing is set while typing"
    );
    h.input.keys = vec![vk::ENTER];
    assert!(sets(&h.frame(&state).requests, 37));
}

#[test]
fn a_typed_count_is_set_when_its_box_lets_go_and_dropped_on_escape() {
    use pyreal_horizon::ui::input::vk;
    let (mut h, state) = open_on_components();
    let (field, _) = wanted(&h);
    click(&mut h, &state, centre(field));
    h.input.chars = "5".chars().collect();
    h.frame(&state);
    h.input.keys = vec![vk::ESCAPE];
    assert!(!sets_any(&h.frame(&state).requests), "Escape drops it");
    click(&mut h, &state, centre(field));
    h.input.chars = "9999".chars().collect();
    h.frame(&state);
    let b = body(&h);
    let away = click(&mut h, &state, (b.x + 100.0, b.bottom() - 20.0));
    assert!(
        sets(&away, 5000),
        "held to the most the game allows: {away:?}"
    );
}

#[test]
fn a_component_s_up_arrow_wants_one_more() {
    let (mut h, state) = open_on_components();
    let (_, up) = wanted(&h);
    assert!(sets(&click(&mut h, &state, centre(up)), 11));
}

#[test]
fn a_count_being_typed_is_set_when_the_spellbook_turns_to_another_tab() {
    let (mut h, state) = open_on_components();
    let (field, _) = wanted(&h);
    click(&mut h, &state, centre(field));
    h.input.chars = "42".chars().collect();
    h.frame(&state);
    let b = body(&h);
    // The War tab.
    let turned = click(&mut h, &state, (b.x + 35.0, b.y + 13.0));
    assert!(sets(&turned, 42), "{turned:?}");
}

#[test]
fn a_spell_name_cut_short_in_the_spellbook_is_given_whole_under_the_pointer() {
    const LONG: &str = "Incantation of Flame Bolt Granted by the Great Lugian Shaman";
    let mut state = caster(MAGIC);
    state.spells[0].name = LONG.into();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(&state);
    }
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.frame(&state);
    assert_eq!(
        h.ui.windows.tip().map(|(title, _)| title.as_str()),
        Some(LONG)
    );
    // A name that fits is given no tooltip.
    state.spells[0].name = "Flame Bolt I".into();
    h.frame(&state);
    assert_eq!(h.ui.windows.tip(), None);
}

/// The next character in after character select brings its spellbook, which is not spells
/// learned: the Spellbook stays shut.
#[test]
fn the_next_character_s_spells_are_not_spells_learned() {
    let mut h = Harness::new(Default::default());
    let mut first = caster(MELEE);
    first.connected = true;
    h.frame(&first);
    h.frame(&GameState {
        connected: true,
        ..GameState::default()
    });
    h.frame(&GameState {
        connected: true,
        ..GameState::default()
    });
    let mut second = caster(MELEE);
    second.connected = true;
    second.name = "Other".into();
    second.spells[0].id = FLAME_BOLT + 1;
    h.frame(&second);
    assert!(!h.ui.windows.is_open(WindowId::Actions));
    // A spell learned in the world still opens it.
    second.spells.push(Spell {
        id: FLAME_BOLT + 2,
        ..second.spells[0].clone()
    });
    h.frame(&second);
    assert!(h.ui.windows.is_open(WindowId::Actions));
}

/// A spell of `school` named `name`, as learning it adds it to the spellbook.
fn learn(state: &mut GameState, id: u32, name: &str, school: u32) {
    let spell = Spell {
        id,
        name: name.into(),
        school,
        ..state.spells[0].clone()
    };
    state.spells.push(spell);
}

/// The spellbook open on the War tab with Flame Bolt I chosen and "flame" in its search box,
/// still being typed in.
fn open_searching(state: &GameState, opens: bool) -> Harness {
    let mut h = open_on_flame_bolt(state);
    h.ui.options.learned_spell_opens = opens;
    let b = body(&h);
    click(&mut h, state, (b.x + 60.0, b.y + 49.0));
    h.input.chars = "flame".chars().collect();
    assert_eq!(h.frame(state).examine_spell, Some(FLAME_BOLT));
    assert!(h.ui.windows.has_text_focus());
    h
}

/// Open Spellbook for New Spells on: the shut Spellbook opens on the learned spell's school with
/// it chosen.
#[test]
fn a_learned_spell_opens_the_spellbook_with_it_chosen() {
    let mut state = caster(MELEE);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    learn(&mut state, FLAME_BOLT + 1, "Heal Self I", 2);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Actions));
    assert_eq!(h.frame(&state).examine_spell, Some(FLAME_BOLT + 1));
}

/// Open Spellbook for New Spells off: the Spellbook stays shut, and the spell is in it when the
/// player opens it. On again, only the next spell learned opens it.
#[test]
fn a_learned_spell_leaves_the_spellbook_shut_with_its_switch_off() {
    let mut state = caster(MELEE);
    let mut h = Harness::new(HorizonOptions::parse("learned-spell-opens=false\n"));
    h.frame(&state);
    learn(&mut state, FLAME_BOLT + 1, "Acid Stream I", 1);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Actions));
    h.ui.options.learned_spell_opens = true;
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Actions));
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(&state);
    }
    assert_eq!(first_listed(&mut h, &state), Some(FLAME_BOLT + 1));
    h.ui.windows.close(WindowId::Actions);
    learn(&mut state, FLAME_BOLT + 2, "Heal Self I", 2);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Actions));
}

/// Open Spellbook for New Spells off: a Spellbook already open keeps its tab, its search, its
/// typing and its chosen spell, whichever school the spell learned is of.
#[test]
fn a_learned_spell_leaves_an_open_spellbook_alone_with_its_switch_off() {
    let mut state = caster(MAGIC);
    let mut h = open_searching(&state, false);
    learn(&mut state, FLAME_BOLT + 1, "Heal Self I", 2);
    assert_eq!(h.frame(&state).examine_spell, Some(FLAME_BOLT));
    learn(&mut state, FLAME_BOLT + 2, "Acid Stream I", 1);
    assert_eq!(h.frame(&state).examine_spell, Some(FLAME_BOLT));
    learn(&mut state, FLAME_BOLT + 3, "Flame Arc I", 1);
    assert_eq!(h.frame(&state).examine_spell, Some(FLAME_BOLT));
    assert!(h.ui.windows.is_open(WindowId::Actions));
    assert!(h.ui.windows.has_text_focus());
    // Still the War tab with "flame" searched for: Flame Arc I is first, with no Acid Stream I.
    assert_eq!(first_listed(&mut h, &state), Some(FLAME_BOLT + 3));
}

/// Open Spellbook for New Spells on: a Spellbook already open turns to the learned spell, its
/// search cleared.
#[test]
fn a_learned_spell_turns_an_open_spellbook_to_it() {
    let mut state = caster(MAGIC);
    let mut h = open_searching(&state, true);
    learn(&mut state, FLAME_BOLT + 1, "Heal Self I", 2);
    h.frame(&state);
    assert_eq!(h.frame(&state).examine_spell, Some(FLAME_BOLT + 1));
    assert_eq!(first_listed(&mut h, &state), Some(FLAME_BOLT + 1));
}
