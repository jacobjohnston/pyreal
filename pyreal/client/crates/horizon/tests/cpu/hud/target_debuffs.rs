//! The player's own debuffs on the selection under the target bar: the ones its nameplate shows,
//! with their timers, a tooltip each, in rows that fit the bar at every interface scale.

use std::sync::Arc;

use pyreal_client_model::chat::text_type;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::awareness::{HealthBars, Settings, PLATES_FEATURE};
use pyreal_horizon::ui::game::{BlipKind, ChatLine, GameState, Nameplate, Relation, Target};
use pyreal_horizon::ui::plates::Plates;
use pyreal_primitives::ObjectId;

use crate::Harness;

const RAVENER: ObjectId = ObjectId(0x8000_0811);

/// The spells the tests cast: `n` of them, each of its own category, the first lasting `first`
/// seconds and the rest a minute more each.
fn spells(n: u32, first: f64) -> Vec<(String, u32, u32, f64)> {
    (0..n)
        .map(|i| {
            let name = format!("Debuff Other {}", i + 1);
            (name, 0x0600_1000 + i, i + 1, first + f64::from(i) * 60.0)
        })
        .collect()
}

fn ravener() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        target: Some(Target {
            id: RAVENER,
            name: "Drudge Ravener".into(),
            relation: Relation::Engaged,
            health: Some(0.6),
            ..Target::default()
        }),
        nameplates: vec![Nameplate {
            id: RAVENER,
            name: "Drudge Ravener".into(),
            x: 960.0,
            y: 500.0,
            kind: BlipKind::Selected,
            selected: true,
            bounds: Rect::new(920.0, 500.0, 80.0, 200.0),
            distance: Some(12.0),
            nearness: 1.0,
        }],
        ..GameState::default()
    }
}

/// The interface at scale `k` on a screen as many times 1920x1080, knowing `spells`.
fn harness(k: f32, spells: &[(String, u32, u32, f64)]) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.screen = (1920.0 * k, 1080.0 * k);
    h.ui.options.scale = Some(k);
    let known: Vec<(&str, u32, u32, f64)> = spells
        .iter()
        .map(|(n, i, c, d)| (n.as_str(), *i, *c, *d))
        .collect();
    h.ui.hud.plates = Plates::knowing(&known);
    h
}

/// The game's line for each spell landing on the Ravener, in one frame.
fn cast(h: &mut Harness, state: &mut GameState, spells: &[(String, u32, u32, f64)]) {
    state.new_chat = spells
        .iter()
        .map(|(name, ..)| ChatLine {
            chat_type: u8::try_from(text_type::MAGIC).unwrap_or(0),
            text: format!("You cast {name} on Drudge Ravener"),
            window: 0,
        })
        .collect();
    h.frame(state);
    state.new_chat.clear();
    h.frame(state);
}

/// The debuffs the Ravener's nameplate shows now: spell and icon.
fn on_its_nameplate(h: &Harness, state: &GameState) -> Vec<(String, u32)> {
    let settings = h.ui.hud.awareness;
    h.ui.hud
        .plates
        .bar(&state.nameplates[0], state, settings, h.ui.time)
        .map(|b| b.debuffs.into_iter().map(|d| (d.spell, d.icon)).collect())
        .unwrap_or_default()
}

/// The tooltip over each of the target bar's first `n` debuff places, scale `k`.
fn tips(h: &mut Harness, state: &GameState, n: usize, k: f32) -> Vec<Option<(String, String)>> {
    let cells = h.ui.hud.target_debuff_rects(n, k, h.screen);
    cells
        .iter()
        .map(|r| {
            h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
            h.frame(state);
            let tip = h.ui.hud.shown_tip().map(|(title, lines)| {
                (title.to_owned(), lines.first().cloned().unwrap_or_default())
            });
            assert_eq!(
                h.ui.pointer_over_ui,
                tip.is_some(),
                "a debuff holds the pointer"
            );
            tip
        })
        .collect()
}

/// The target bar's outline after its placement.
fn target_outline(h: &Harness) -> Rect {
    h.ui.hud
        .layout
        .outlines
        .iter()
        .find(|(n, _)| n == "target")
        .map(|(_, r)| *r)
        .expect("the target bar drew")
}

#[test]
fn a_creature_with_no_debuffs_shows_none_under_the_target_bar() {
    let mut h = harness(1.0, &spells(3, 30.0));
    let state = ravener();
    h.frame(&state);
    h.frame(&state);
    let bare = target_outline(&h);
    let first = h.ui.hud.target_debuff_rects(1, 1.0, h.screen)[0];
    assert!(
        bare.bottom() < first.y,
        "nothing drawn where a debuff would stand"
    );
    h.move_to(first.x + first.w / 2.0, first.y + first.h / 2.0);
    h.frame(&state);
    assert_eq!(h.ui.hud.shown_tip(), None);
    assert!(on_its_nameplate(&h, &state).is_empty());
}

#[test]
fn a_few_debuffs_show_in_one_row_with_the_nameplate_s_icons_and_a_tooltip_each() {
    for k in [1.0, 1.5, 2.0] {
        let known = spells(3, 30.0);
        let mut h = harness(k, &known);
        let mut state = ravener();
        h.frame(&state);
        cast(&mut h, &mut state, &known);
        let shown = on_its_nameplate(&h, &state);
        let expected: Vec<(String, u32)> = known.iter().map(|(n, i, ..)| (n.clone(), *i)).collect();
        assert_eq!(shown, expected, "the nameplate's debuffs");
        let cells = h.ui.hud.target_debuff_rects(3, k, h.screen);
        assert!(
            cells.iter().all(|r| (r.y - cells[0].y).abs() < 0.5),
            "one row"
        );
        assert!(
            target_outline(&h).bottom() >= cells[0].bottom() - 0.5,
            "the bar's outline takes in its debuffs at scale {k}"
        );
        let tips = tips(&mut h, &state, 3, k);
        let titles: Vec<Option<String>> = tips
            .iter()
            .map(|t| t.as_ref().map(|t| t.0.clone()))
            .collect();
        let names: Vec<Option<String>> = known.iter().map(|(n, ..)| Some(n.clone())).collect();
        assert_eq!(titles, names, "each icon names its spell at scale {k}");
        let lines: Vec<String> = tips.into_iter().flatten().map(|t| t.1).collect();
        assert_eq!(lines[0], "It has 30 seconds left.", "{lines:?}");
        assert_eq!(lines[1], "It has 1 minute 30 seconds left.", "{lines:?}");
        assert_eq!(lines[2], "It has 2 minutes 30 seconds left.", "{lines:?}");
    }
}

#[test]
fn many_debuffs_shrink_and_wrap_within_the_bar_s_width_at_every_scale() {
    for k in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let known = spells(40, 30.0);
        let mut h = harness(k, &known);
        let mut state = ravener();
        h.frame(&state);
        cast(&mut h, &mut state, &known);
        let settings = h.ui.hud.awareness;
        let shown =
            h.ui.hud
                .plates
                .debuffs_on(RAVENER, &state, settings, h.ui.time);
        assert_eq!(shown.len(), 40);
        let few = h.ui.hud.target_debuff_rects(3, k, h.screen);
        let cells = h.ui.hud.target_debuff_rects(40, k, h.screen);
        assert!(cells[0].w < few[0].w, "smaller past one row at scale {k}");
        let (left, right) = (
            cells[0].x,
            cells.iter().map(|r| r.right()).fold(0.0, f32::max),
        );
        assert!(
            right - left <= 440.0 * k + 0.5,
            "{} wide at scale {k}",
            right - left
        );
        let rows = cells.iter().filter(|r| (r.x - left).abs() < 0.5).count();
        assert_eq!(rows, 2, "two rows at scale {k}");
        for pair in cells.windows(2) {
            assert!(
                pair[0].intersect(&pair[1]).is_none(),
                "icons apart at scale {k}"
            );
        }
        assert!(target_outline(&h).bottom() >= cells[39].bottom() - 0.5);
        // The last one, on the second row, has its own tooltip.
        let last = cells[39];
        h.move_to(last.x + last.w / 2.0, last.y + last.h / 2.0);
        h.frame(&state);
        assert_eq!(
            h.ui.hud.shown_tip().map(|(t, _)| t.to_owned()),
            Some("Debuff Other 40".to_owned())
        );
    }
}

#[test]
fn debuffs_come_and_go_on_the_target_bar_as_they_land_and_end() {
    let known = spells(2, 1.0);
    let mut h = harness(1.0, &known);
    let mut state = ravener();
    h.frame(&state);
    cast(&mut h, &mut state, &known[..1]);
    let first = h.ui.hud.target_debuff_rects(2, 1.0, h.screen);
    assert_eq!(
        tips(&mut h, &state, 2, 1.0)[0]
            .as_ref()
            .map(|t| t.0.as_str()),
        Some("Debuff Other 1")
    );
    cast(&mut h, &mut state, &known[1..]);
    let both = tips(&mut h, &state, 2, 1.0);
    assert!(both.iter().all(Option::is_some), "{both:?}");
    // The first ends after a second; the second moves into its place.
    h.move_to(-100.0, -100.0);
    for _ in 0..70 {
        h.frame(&state);
    }
    assert_eq!(on_its_nameplate(&h, &state).len(), 1);
    h.move_to(first[0].x + 4.0, first[0].y + 4.0);
    h.frame(&state);
    assert_eq!(
        h.ui.hud.shown_tip().map(|(t, _)| t.to_owned()),
        Some("Debuff Other 2".to_owned())
    );
    h.move_to(first[1].x + 4.0, first[1].y + 4.0);
    h.frame(&state);
    assert_eq!(h.ui.hud.shown_tip(), None);
}

#[test]
fn the_target_bar_s_debuffs_follow_health_bars_creature_debuff_bars_and_the_world() {
    use pyreal_plugin_api::{FeatureRule, WorldPolicy};
    let known = spells(1, 30.0);
    let mut h = harness(1.0, &known);
    let mut state = ravener();
    h.frame(&state);
    cast(&mut h, &mut state, &known);
    let cell = h.ui.hud.target_debuff_rects(1, 1.0, h.screen)[0];
    h.move_to(cell.x + cell.w / 2.0, cell.y + cell.h / 2.0);
    h.frame(&state);
    assert!(h.ui.hud.shown_tip().is_some());
    // Health Bars off: none, as the nameplate has no bar.
    h.ui.options.awareness = Settings {
        health_bars: HealthBars::Off,
        ..Settings::default()
    };
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.hud.shown_tip(), None);
    // Creature Debuff Bars off: none.
    h.ui.options.awareness = Settings {
        bar_debuffs: false,
        ..Settings::default()
    };
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.hud.shown_tip(), None);
    // A world that turns the bars off: none.
    h.ui.options.awareness = Settings::default();
    let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
    policy
        .features
        .insert(PLATES_FEATURE.into(), FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.hud.shown_tip(), None);
}

/// The times the interface asked DreamWeave for its debuffs in one frame.
fn asks(h: &mut Harness, state: &GameState) -> usize {
    use pyreal_client_contract::UiRequest;
    let whole = [0x12, 0, 0x57, 0x44, 1, 0, 0, 0, 0, 0, 0, 0];
    h.frame(state)
        .requests
        .iter()
        .filter(|r| matches!(r, UiRequest::DreamWeaveMessage(b) if *b == whole))
        .count()
}

#[test]
fn dreamweave_is_asked_for_its_debuffs_once_each_time_in_the_world() {
    let mut h = Harness::with_built_in_art();
    let mut state = ravener();
    state.player_id = Some(ObjectId(0x5000_0001));
    // Another world: never.
    for _ in 0..3 {
        assert_eq!(asks(&mut h, &state), 0);
    }
    // Not with Creature Debuff Bars off, nor on the way in.
    h.ui.options.awareness.bar_debuffs = false;
    h.frame(&state);
    state.server_id = Some("dreamweave".into());
    assert_eq!(asks(&mut h, &state), 0);
    state.teleporting = true;
    h.ui.options.awareness.bar_debuffs = true;
    h.frame(&state);
    assert_eq!(asks(&mut h, &state), 0);
    // Nor with Show Debuffs on All Monsters or Show DreamWeave Interface off.
    for (all_debuffs, interface) in [(false, true), (true, false)] {
        h.ui.options.awareness.all_debuffs = all_debuffs;
        h.ui.options.server_interfaces = interface;
        state.teleporting = true;
        h.frame(&state);
        state.teleporting = false;
        assert_eq!(asks(&mut h, &state) + asks(&mut h, &state), 0);
    }
    h.ui.options.server_interfaces = true;
    let asked: usize = (0..5).map(|_| asks(&mut h, &state)).sum();
    assert_eq!(asked, 1);
    // Out to the characters and in again: once more.
    state.in_world = false;
    for _ in 0..3 {
        assert_eq!(asks(&mut h, &state), 0);
    }
    state.in_world = true;
    let asked: usize = (0..5).map(|_| asks(&mut h, &state)).sum();
    assert_eq!(asked, 1);
}

#[test]
fn a_world_s_own_debuffs_show_in_place_of_the_casts_read_from_the_chat() {
    let known = spells(9, 60.0);
    let mut h = harness(1.0, &known);
    let mut state = ravener();
    cast(&mut h, &mut state, &known[..1]);
    assert_eq!(on_its_nameplate(&h, &state).len(), 1);
    // The world's list has the same cast once, another player's with no end, and one spell the
    // data does not have.
    state.debuff_feed = Some([(RAVENER, vec![(1, Some(30.0)), (2, None), (999, None)])].into());
    h.frame(&state);
    let names: Vec<String> = on_its_nameplate(&h, &state)
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["Debuff Other 1", "Debuff Other 2"]);
    let said: Vec<_> = tips(&mut h, &state, 2, 1.0)
        .into_iter()
        .map(|t| t.expect("a tooltip").1)
        .collect();
    assert_eq!(
        said,
        ["It has 30 seconds left.", "This effect does not expire."]
    );
    // None on it now: the cast read from the chat does not come back.
    state.debuff_feed = Some(Default::default());
    h.frame(&state);
    assert!(on_its_nameplate(&h, &state).is_empty());
    // The world stopped sending them: it does.
    state.debuff_feed = None;
    h.frame(&state);
    assert_eq!(on_its_nameplate(&h, &state).len(), 1);
}

/// With Show Debuffs on All Monsters or Show DreamWeave Interface off, the player's own debuffs
/// show as in a world that sends none, and no one else's.
#[test]
fn only_the_player_s_own_debuffs_show_with_everyone_s_turned_off() {
    let known = spells(3, 60.0);
    let mut h = harness(1.0, &known);
    let mut state = ravener();
    cast(&mut h, &mut state, &known[..1]);
    state.debuff_feed = Some([(RAVENER, vec![(2, Some(30.0)), (3, None)])].into());
    let names = |h: &mut Harness| -> Vec<String> {
        h.frame(&state);
        let shown = on_its_nameplate(h, &state).into_iter();
        shown.map(|(n, _)| n).collect()
    };
    let (own, all) = (["Debuff Other 1"], ["Debuff Other 2", "Debuff Other 3"]);
    assert_eq!(names(&mut h), all);
    h.ui.options.awareness.all_debuffs = false;
    assert_eq!(names(&mut h), own);
    h.ui.options.awareness.all_debuffs = true;
    h.ui.options.server_interfaces = false;
    assert_eq!(names(&mut h), own);
    h.ui.options.server_interfaces = true;
    assert_eq!(names(&mut h), all);
    // Creature Debuff Bars off hides them all.
    h.ui.options.awareness.bar_debuffs = false;
    assert!(names(&mut h).is_empty());
}

#[test]
fn a_name_holds_six_debuffs_and_the_target_bar_all_of_them() {
    let mut h = harness(1.0, &spells(9, 60.0));
    let mut state = ravener();
    let nine: Vec<_> = (1..=9).map(|i| (i, Some(30.0))).collect();
    state.debuff_feed = Some([(RAVENER, nine)].into());
    h.frame(&state);
    let settings = h.ui.hud.awareness;
    let bar =
        h.ui.hud
            .plates
            .bar(&state.nameplates[0], &state, settings, h.ui.time)
            .expect("the target's bar");
    assert_eq!((bar.debuffs.len(), bar.more), (6, 3));
    assert!(tips(&mut h, &state, 9, 1.0).iter().all(Option::is_some));
}

#[test]
fn a_world_s_debuffs_show_over_a_pet_that_has_no_bar() {
    let mut h = harness(1.0, &spells(1, 60.0));
    let mut state = ravener();
    state.target = None;
    state.nameplates[0].kind = BlipKind::Creature;
    state.nameplates[0].selected = false;
    state.pets_near.insert(RAVENER, false);
    state.debuff_feed = Some([(RAVENER, vec![(1, Some(30.0))])].into());
    h.frame(&state);
    let bar = |h: &Harness, health_bars| {
        let settings = Settings {
            health_bars,
            ..Settings::default()
        };
        h.ui.hud
            .plates
            .bar(&state.nameplates[0], &state, settings, h.ui.time)
    };
    let b = bar(&h, HealthBars::Attackers).expect("its debuffs");
    assert_eq!((b.share, b.level, b.debuffs.len()), (None, None, 1));
    assert_eq!(bar(&h, HealthBars::Target), None, "the target's alone");
    assert_eq!(bar(&h, HealthBars::Off), None);
}

/// From the End of Retail spell table: Corrosion and Corruption show under the target bar and over
/// the name beside Destructive Curse, with their own pictures and the time each has left. A world
/// that sends the debuffs has them too, their time running down.
#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn corrosion_and_corruption_show_on_the_target_with_their_time_left() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::CastAt;
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(pyreal_horizon::art::Art::new(Arc::new(pieces)));
    art.set_ac_store(Arc::new(pyreal_dat::testing::open_store_or_fail()));
    let mut h = Harness::with_built_in_art();
    h.ui = pyreal_horizon::ui::HorizonUi::new(art, Default::default());
    h.ui.options.scale = Some(1.0);
    let mut state = ravener();
    h.frame(&state);
    let spells = ["Destructive Curse VI", "Corrosion VI", "Corruption VI"];
    for (count, spell) in (1..).zip(spells) {
        state.cast_at = Some(CastAt {
            count,
            on: RAVENER,
            name: "Drudge Ravener".into(),
            spell: spell.into(),
        });
        cast(&mut h, &mut state, &[(spell.to_owned(), 0, 0, 0.0)]);
    }
    let icons = [0x0600_6E5F, 0x0600_6E67, 0x0600_6E69];
    let want: Vec<(String, u32)> = spells.map(str::to_owned).into_iter().zip(icons).collect();
    assert_eq!(on_its_nameplate(&h, &state), want);
    let said = tips(&mut h, &state, 3, 1.0).into_iter().flatten();
    let said: Vec<(String, String)> = said.collect();
    for ((name, left), (spell, seconds)) in said.iter().zip(spells.into_iter().zip([30, 15, 30])) {
        assert_eq!(name, spell);
        assert_eq!(left, &format!("It has {seconds} seconds left."));
    }
    assert_eq!(said.len(), 3);
    state.debuff_feed = Some([(RAVENER, vec![(5392, Some(7.5))])].into());
    h.frame(&state);
    h.frame(&state);
    let settings = h.ui.hud.awareness;
    let sent =
        h.ui.hud
            .plates
            .debuffs_on(RAVENER, &state, settings, h.ui.time);
    assert_eq!(sent.len(), 1);
    assert!((sent[0].left - 0.5).abs() < 0.01, "{}", sent[0].left);
}
