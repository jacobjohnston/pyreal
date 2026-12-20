//! The player's own debuffs on the selection under the target bar: the ones its nameplate shows,
//! with their timers, a tooltip each, in rows that fit the bar at every interface scale.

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
        assert_eq!(on_its_nameplate(&h, &state).len(), 40);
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
