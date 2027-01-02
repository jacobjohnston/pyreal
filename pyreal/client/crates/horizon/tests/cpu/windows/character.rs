//! The character window's values: a value raised or lowered by magic, and its breakdown over its
//! row.

use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::pieces::Pieces;
use pyreal_horizon::ui::game::{GameState, Modifiers, NextSkillCredit, Skill, StatRow};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::HorizonUi;
use pyreal_ui_kit::widgets::TOOLTIP_GAP;

use crate::Harness;

fn character() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        stats: vec![
            StatRow {
                name: "Strength".into(),
                wire: 1,
                shown: "110".into(),
                modifiers: Modifiers::of(100, 110, 0),
                ..StatRow::default()
            },
            StatRow {
                name: "Health".into(),
                wire: 1,
                vital: true,
                shown: "120 / 130".into(),
                modifiers: Modifiers::of(150, 130, 0),
                ..StatRow::default()
            },
        ],
        skills: vec![
            Skill {
                name: "Melee Defense".into(),
                value: 235,
                modifiers: Modifiers::of(200, 235, 0),
                training: 3,
                id: 6,
                ..Skill::default()
            },
            Skill {
                name: "Healing".into(),
                value: 120,
                modifiers: Modifiers::of(150, 120, 0),
                training: 2,
                id: 21,
                ..Skill::default()
            },
            Skill {
                name: "Run".into(),
                value: 190,
                modifiers: Modifiers::of(200, 190, -10),
                training: 2,
                id: 24,
                ..Skill::default()
            },
        ],
        ..GameState::default()
    }
}

/// The rows of the page the character window shows, top to bottom: the stop at the left of each.
pub(crate) fn rows(h: &Harness) -> Vec<Rect> {
    let snap = &h.input.nav.last;
    let mut rows: Vec<Rect> = snap
        .targets
        .iter()
        .filter(|t| snap.list_of(t).is_some())
        .map(|t| t.rect)
        .collect();
    rows.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
    rows.dedup_by(|b, a| (a.y - b.y).abs() < 1.0);
    rows
}

/// The tooltip over the middle of `row`, a frame after the pointer is put there.
fn tip_over(h: &mut Harness, state: &GameState, row: Rect) -> Option<(String, Vec<String>)> {
    h.move_to(row.x + row.w / 2.0, row.y + row.h / 2.0);
    h.frame(state);
    h.ui.windows.tip().cloned()
}

fn opened(state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(state);
    h.frame(state);
    h
}

/// Turn the character window to its skills.
pub(crate) fn to_skills(h: &mut Harness, state: &GameState) {
    let snap = h.input.nav.last.clone();
    let bar = snap
        .tabs_in(snap.layers.len())
        .expect("the character window's tabs are noted");
    h.input.pad.tab_step = Some((bar, 1));
    h.frame(state);
    h.frame(state);
}

/// The colours of the text drawn inside `row`.
fn colours_in(h: &Harness, row: Rect) -> Vec<u32> {
    h.list
        .quads
        .iter()
        .filter(|q| {
            q.tex.is_some() && row.contains(q.dst.x + q.dst.w / 2.0, q.dst.y + q.dst.h / 2.0)
        })
        .map(|q| q.colour)
        .collect()
}

#[test]
fn an_attribute_row_s_tooltip_gives_its_base_and_what_magic_adds() {
    let state = character();
    let mut h = opened(&state);
    let rows = rows(&h);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(
        tip_over(&mut h, &state, rows[0]),
        Some(("Strength".into(), vec!["100 (+10)".into()]))
    );
    assert_eq!(
        tip_over(&mut h, &state, rows[1]),
        Some(("Health".into(), vec!["Maximum: 150 (-20)".into()]))
    );
}

#[test]
fn a_skill_row_s_tooltip_gives_its_base_and_what_magic_and_vitae_add() {
    let state = character();
    let mut h = opened(&state);
    to_skills(&mut h, &state);
    let rows = rows(&h);
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert_eq!(
        tip_over(&mut h, &state, rows[0]),
        Some(("Melee Defense".into(), vec!["200 (+35)".into()]))
    );
    assert_eq!(
        tip_over(&mut h, &state, rows[1]),
        Some(("Healing".into(), vec!["150 (-30)".into()]))
    );
    assert_eq!(
        tip_over(&mut h, &state, rows[2]),
        Some(("Run".into(), vec!["200".into(), "Vitae: -10".into()]))
    );
}

/// With Show Skill Formulas on, a skill's tooltip adds how attributes make its base and what they
/// give now; a skill no attribute adds to says so, and an unusable one gives nothing untrained.
#[test]
fn show_skill_formulas_adds_each_skill_s_formula_to_its_tooltip() {
    let mut state = character();
    state.skills[0].formula = Some("(Quickness + Coordination) / 3".into());
    state.skills[0].from_attributes = 93;
    state.skills[1].formula = Some("(Focus + Coordination) / 3".into());
    state.skills[1].training = 1;
    state.skills[1].unusable = true;
    let mut h = opened(&state);
    to_skills(&mut h, &state);
    let rows = rows(&h);
    assert_eq!(
        tip_over(&mut h, &state, rows[0]),
        Some(("Melee Defense".into(), vec!["200 (+35)".into()])),
        "off by default"
    );
    h.ui.options.skill_formulas = true;
    let rows = self::rows(&h);
    let lines = |h: &mut Harness, row| tip_over(h, &state, row).expect("a tooltip").1;
    let by_name = |h: &mut Harness, name: &str| {
        let row = rows
            .iter()
            .copied()
            .find(|r| tip_over(h, &state, *r).is_some_and(|t| t.0 == name))
            .expect("the skill's row");
        lines(h, row)
    };
    assert_eq!(
        by_name(&mut h, "Melee Defense"),
        [
            "200 (+35)",
            "Formula: (Quickness + Coordination) / 3",
            "From Attributes: 93"
        ]
    );
    assert_eq!(
        by_name(&mut h, "Healing"),
        [
            "150 (-30)",
            "Formula: (Focus + Coordination) / 3",
            "From Attributes: 0 until trained"
        ]
    );
    assert_eq!(
        by_name(&mut h, "Run"),
        ["200", "Vitae: -10", "No attributes add to this skill."]
    );
}

/// A skill's tooltip says what the skill does, in the game's words, whatever its training: under
/// its value and over its formula. A skill the game's data says nothing of adds nothing.
#[test]
fn a_skill_s_tooltip_says_what_it_does() {
    let mut state = character();
    for (i, (training, unusable)) in [(3, false), (2, false), (1, false), (1, true)]
        .into_iter()
        .enumerate()
    {
        let mut h = Harness::new(Default::default());
        state.skills.truncate(1);
        let s = &mut state.skills[0];
        (s.training, s.unusable) = (training, unusable);
        s.description = format!("What skill {i} does.");
        s.formula = Some("Focus".into());
        s.from_attributes = 60;
        h.ui.windows.open(WindowId::Character, -1.0);
        h.frame(&state);
        h.frame(&state);
        to_skills(&mut h, &state);
        let row = rows(&h)[0];
        let says = format!("What skill {i} does.");
        assert_eq!(
            tip_over(&mut h, &state, row).expect("a tooltip").1,
            ["200 (+35)", TOOLTIP_GAP, says.as_str()]
        );
        h.ui.options.skill_formulas = true;
        h.frame(&state);
        let given = if unusable { "0 until trained" } else { "60" };
        assert_eq!(
            tip_over(&mut h, &state, row).expect("a tooltip").1,
            [
                "200 (+35)",
                TOOLTIP_GAP,
                says.as_str(),
                TOOLTIP_GAP,
                "Formula: Focus",
                &format!("From Attributes: {given}"),
            ]
        );
        state.skills[0].description.clear();
        assert_eq!(
            tip_over(&mut h, &state, row).expect("a tooltip").1.len(),
            3,
            "no text, no gap"
        );
    }
}

/// The Train button's tooltip says what the skill does under what training it costs.
#[test]
fn the_train_button_s_tooltip_says_what_the_skill_does() {
    let mut state = character();
    state.skills.truncate(1);
    state.skills[0].training = 1;
    state.skills[0].cost = 4;
    state.skills[0].description = "What it does.".into();
    state.skill_credits = 10;
    let mut h = opened(&state);
    to_skills(&mut h, &state);
    let row = rows(&h)[0];
    h.move_to(row.right() + 40.0, row.y + row.h / 2.0);
    h.frame(&state);
    assert_eq!(
        h.ui.windows.tip().cloned(),
        Some((
            "Train Melee Defense".into(),
            vec![
                "4 skill credits".into(),
                TOOLTIP_GAP.into(),
                "What it does.".into()
            ]
        ))
    );
}

/// A text twice as long as any the game has stays on the smallest window each interface scale is
/// offered on, with the formula under it.
#[test]
fn a_long_skill_description_stays_on_the_screen() {
    let mut state = character();
    state.skills.truncate(1);
    state.skills[0].description = "Some words on what this skill does. ".repeat(15);
    state.skills[0].formula = Some("(Quickness + Coordination) / 3".into());
    let art = Arc::new(Art::new(Arc::new(Pieces::built_in())));
    for step in [1.0, 1.5, 2.0, 3.0] {
        let (w, h) = pyreal_horizon::scale::smallest_window(step);
        let mut h = Harness {
            screen: (w as f32, h as f32),
            ..Harness::new(Default::default())
        };
        let options = pyreal_horizon::options::HorizonOptions {
            scale: Some(step),
            skill_formulas: true,
            ..Default::default()
        };
        h.ui = HorizonUi::new(Arc::clone(&art), options);
        h.ui.windows.open(WindowId::Character, -1.0);
        h.frame(&state);
        h.frame(&state);
        to_skills(&mut h, &state);
        let row = rows(&h)[0];
        assert!(tip_over(&mut h, &state, row).is_some(), "at {step}");
        h.tooltip_over_all(&format!("the skill's tooltip at {step}"));
    }
}

#[test]
fn a_skill_raised_by_magic_is_drawn_green_one_lowered_red_and_one_under_vitae_alone_plain() {
    const GREEN: u32 = 0xFF7C_E07C;
    const RED: u32 = 0xFFF0_6A5A;
    let state = character();
    let art = Art::new(Arc::new(Pieces::built_in()));
    let mut h = Harness::new(Default::default());
    h.ui = HorizonUi::new(Arc::new(art), Default::default());
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    h.frame(&state);
    to_skills(&mut h, &state);
    let rows = rows(&h);
    assert_eq!(rows.len(), 3, "{rows:?}");
    // The value stands right of the row's stop, in the same line.
    let line = |r: Rect| Rect::new(r.x, r.y, 10_000.0, r.h);
    let buffed = colours_in(&h, line(rows[0]));
    assert!(buffed.contains(&GREEN), "Melee Defense: {buffed:x?}");
    assert!(!buffed.contains(&RED));
    let lowered = colours_in(&h, line(rows[1]));
    assert!(lowered.contains(&RED), "Healing: {lowered:x?}");
    assert!(!lowered.contains(&GREEN));
    let vitae = colours_in(&h, line(rows[2]));
    assert!(!vitae.is_empty(), "Run is drawn");
    assert!(
        !vitae.contains(&GREEN) && !vitae.contains(&RED),
        "Run: {vitae:x?}"
    );
}

/// A skill row the list cuts off at its foot draws only inside the list; a press just below the
/// list, on the part of its "+1" the list hides, raises nothing.
#[test]
fn a_press_just_below_the_skill_list_raises_no_row_cut_off_there() {
    let names = [
        "Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India",
        "Juliet", "Kilo", "Lima", "Mike", "November", "Oscar", "Papa", "Quebec", "Romeo", "Sierra",
        "Tango", "Uniform", "Victor", "Whiskey", "Xray", "Yankee", "Zulu",
    ];
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        skills: (100u32..)
            .zip(names)
            .map(|(id, n)| Skill {
                name: n.into(),
                value: 100,
                modifiers: Modifiers::of(100, 100, 0),
                training: 2,
                id,
                cost: 1000,
                cost_10: 10_000,
                ..Skill::default()
            })
            .collect(),
        unassigned_xp: 1_000_000,
        ..GameState::default()
    };
    let mut h = opened(&state);
    to_skills(&mut h, &state);
    for _ in 0..12 {
        let snap = h.input.nav.last.clone();
        let list = snap
            .lists
            .iter()
            .map(|l| l.area)
            .max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
            .expect("the skills list");
        let plus_one = snap
            .targets
            .iter()
            .chain(snap.hidden.iter())
            .map(|t| t.rect)
            .filter(|r| (r.w - 32.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
            .find(|b| b.contains(b.x + b.w / 2.0, list.bottom() + 3.0));
        if let Some(b) = plus_one {
            let (x, y) = (b.x + b.w / 2.0, list.bottom() + 3.0);
            h.move_to(x, y);
            h.frame(&state);
            h.press();
            let mut requests = h.frame(&state).requests;
            h.release();
            requests.extend(h.frame(&state).requests);
            assert!(
                requests.is_empty(),
                "a press {} px below the list raised: {requests:?}",
                y - list.bottom()
            );
            return;
        }
        h.move_to(list.x + list.w / 2.0, list.y + list.h / 2.0);
        h.input.wheel = -1.0;
        h.frame(&state);
        h.frame(&state);
    }
    panic!("no row straddled the list's foot");
}

/// Train spends skill credits, which can't be had back: it asks first, and only a Yes trains.
#[test]
fn train_asks_before_it_spends_skill_credits_and_only_a_yes_trains() {
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        skills: vec![Skill {
            name: "Alchemy".into(),
            value: 10,
            modifiers: Modifiers::of(10, 10, 0),
            training: 1,
            id: 34,
            cost: 6,
            ..Skill::default()
        }],
        skill_credits: 20,
        ..GameState::default()
    };
    let train = |answer: usize| {
        let mut h = opened(&state);
        to_skills(&mut h, &state);
        let snap = h.input.nav.last.clone();
        let b = snap
            .targets
            .iter()
            .map(|t| t.rect)
            .find(|r| (r.w - 76.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
            .expect("the Train button");
        h.move_to(b.x + b.w / 2.0, b.y + b.h / 2.0);
        h.frame(&state);
        h.press();
        let mut asked = h.frame(&state).requests;
        h.release();
        asked.extend(h.frame(&state).requests);
        assert!(
            !asked
                .iter()
                .any(|r| matches!(r, UiRequest::TrainSkillAdvancementClass { .. })),
            "nothing is trained before the answer: {asked:?}"
        );
        h.input.keys = vec![answer];
        let mut answered = h.frame(&state).requests;
        answered.extend(h.frame(&state).requests);
        answered
    };
    use pyreal_horizon::ui::input::vk;
    assert!(
        train(vk::ENTER).contains(&UiRequest::TrainSkillAdvancementClass {
            skill: 34,
            credits: 6
        })
    );
    assert!(!train(vk::ESCAPE)
        .iter()
        .any(|r| matches!(r, UiRequest::TrainSkillAdvancementClass { .. })));
}

/// A character short of credits for Alchemy, which costs six.
fn short_of_credits(have: i64, next: NextSkillCredit) -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        level: 11,
        skills: vec![Skill {
            name: "Alchemy".into(),
            value: 10,
            modifiers: Modifiers::of(10, 10, 0),
            training: 1,
            id: 34,
            cost: 6,
            ..Skill::default()
        }],
        skill_credits: have,
        next_skill_credit: next,
        ..GameState::default()
    }
}

/// The tooltip over the Train button.
fn train_tip(state: &GameState) -> (String, Vec<String>) {
    let mut h = opened(state);
    to_skills(&mut h, state);
    let b = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .find(|r| (r.w - 76.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
        .expect("the Train button");
    tip_over(&mut h, state, b).expect("a tooltip")
}

/// The tooltip over the footer's Skill Credits, found by sweeping down the right of the
/// footer's rule.
fn credits_tip(state: &GameState) -> Option<(String, Vec<String>)> {
    let mut h = opened(state);
    to_skills(&mut h, state);
    let rule = h
        .list
        .quads
        .iter()
        .find(|q| q.tex.is_none() && q.colour == 0x60C8_B27A && q.dst.h <= 2.0)
        .map(|q| q.dst)
        .expect("the footer's rule");
    let mut found = None;
    for dy in (2..60).step_by(3) {
        #[allow(clippy::cast_precision_loss)]
        let y = rule.y + dy as f32;
        h.move_to(rule.right() - 30.0, y);
        h.frame(state);
        if let Some(t) = h.ui.windows.tip().cloned() {
            found = Some(t);
            break;
        }
    }
    found
}

/// Short of credits, Train's tooltip says what training costs and the level the next credit
/// comes at; with enough, it gives the cost alone.
#[test]
fn train_s_tooltip_names_the_next_credit_level_when_credits_are_short() {
    let next = NextSkillCredit::At {
        level: 12,
        credits: 1,
    };
    assert_eq!(
        train_tip(&short_of_credits(3, next)),
        (
            "Train Alchemy".to_owned(),
            vec![
                "Training costs 6 skill credits, and you have 3.".to_owned(),
                "You gain 1 skill credit at level 12.".to_owned(),
            ]
        )
    );
    assert_eq!(
        train_tip(&short_of_credits(3, NextSkillCredit::None)).1,
        [
            "Training costs 6 skill credits, and you have 3.",
            "No later level grants skill credits.",
        ]
    );
    assert_eq!(
        train_tip(&short_of_credits(3, NextSkillCredit::Unknown)).1,
        ["Training costs 6 skill credits, and you have 3."]
    );
    assert_eq!(
        train_tip(&short_of_credits(20, next)).1,
        ["6 skill credits"],
        "enough credits"
    );
}

/// Over the footer's Skill Credits, the tooltip names the next level that grants credits.
#[test]
fn the_skill_credits_tooltip_names_the_next_credit_level() {
    let state = short_of_credits(
        3,
        NextSkillCredit::At {
            level: 5,
            credits: 2,
        },
    );
    assert_eq!(
        credits_tip(&state),
        Some((
            "Skill Credits".to_owned(),
            vec!["You gain 2 skill credits at level 5.".to_owned()]
        ))
    );
    assert_eq!(
        credits_tip(&short_of_credits(3, NextSkillCredit::None)).map(|t| t.1),
        Some(vec!["No later level grants skill credits.".to_owned()]),
        "at the cap"
    );
    assert_eq!(
        credits_tip(&short_of_credits(3, NextSkillCredit::Unknown)),
        None,
        "no table"
    );
}

/// Near the cap the "+10" buys fewer than ten, and its tooltip says how many.
/// Press the "+1" of `row`, right of its stop: the raises asked for.
fn press_raise(h: &mut Harness, state: &GameState, row: Rect) -> Vec<UiRequest> {
    h.move_to(row.right() + 20.0, row.y + row.h / 2.0);
    h.frame(state);
    h.press();
    let mut sent = h.frame(state).requests;
    h.release();
    sent.extend(h.frame(state).requests);
    sent.retain(|r| {
        matches!(
            r,
            UiRequest::TrainAttribute { .. }
                | UiRequest::TrainAttribute2nd { .. }
                | UiRequest::TrainSkill { .. }
        )
    });
    sent
}

#[test]
fn a_raise_waits_for_its_new_price_whatever_the_row_shows_meanwhile() {
    let mut state = character();
    state.unassigned_xp = 1_000_000;
    for row in &mut state.stats {
        row.cost = 100;
    }
    state.skills.iter_mut().for_each(|s| s.cost = 100);
    // Strength, Health and the first skill.
    for (skills, at) in [(false, 0), (false, 1), (true, 0)] {
        let mut state = state.clone();
        let mut h = opened(&state);
        if skills {
            to_skills(&mut h, &state);
        }
        let row = rows(&h)[at];
        assert_eq!(press_raise(&mut h, &state, row).len(), 1, "{row:?}");
        // Health spent and a spell ending change the values, and the price is still the old one.
        state.stats[0].shown = "100".into();
        state.stats[1].shown = "90 / 130".into();
        state.skills.iter_mut().for_each(|s| s.value -= 5);
        assert!(press_raise(&mut h, &state, row).is_empty(), "{row:?}");
        // The answer brings the next price.
        state.stats.iter_mut().for_each(|r| r.cost = 120);
        state.skills.iter_mut().for_each(|s| s.cost = 120);
        assert_eq!(press_raise(&mut h, &state, row).len(), 1, "{row:?}");
        // With no answer the row opens again after a while.
        h.ui.time += 4.0;
        assert_eq!(press_raise(&mut h, &state, row).len(), 1, "{row:?}");
    }
}

#[test]
fn raising_another_row_leaves_the_first_still_waiting() {
    let mut state = character();
    state.unassigned_xp = 1_000_000;
    state.stats.iter_mut().for_each(|r| r.cost = 100);
    let mut h = opened(&state);
    let (strength, health) = (rows(&h)[0], rows(&h)[1]);
    assert_eq!(press_raise(&mut h, &state, health).len(), 1);
    assert_eq!(press_raise(&mut h, &state, strength).len(), 1);
    assert!(press_raise(&mut h, &state, health).is_empty());
    assert!(press_raise(&mut h, &state, strength).is_empty());
    // Health's answer opens Health alone.
    state.stats[1].cost = 120;
    assert!(press_raise(&mut h, &state, strength).is_empty());
    assert_eq!(press_raise(&mut h, &state, health).len(), 1);
}

#[test]
fn the_raise_by_ten_tooltip_says_how_many_it_buys_near_the_cap() {
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        skills: vec![Skill {
            name: "Run".into(),
            value: 225,
            modifiers: Modifiers::of(225, 225, 0),
            training: 2,
            id: 24,
            cost: 1000,
            cost_10: 3000,
            count_10: 3,
            ..Skill::default()
        }],
        unassigned_xp: 1_000_000,
        ..GameState::default()
    };
    let mut h = opened(&state);
    to_skills(&mut h, &state);
    let ten = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .find(|r| (r.w - 40.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
        .expect("the +10 button");
    let tip = tip_over(&mut h, &state, ten).expect("a tooltip");
    assert_eq!(tip.0, "Raise Run by 3");
}

/// At its default size and interface scales 1, 1.5 and 2, every tab of the window shows its
/// whole name, with the five tabs the Titles tab makes, and the sheet stands close beside the
/// figure's slots.
#[test]
fn no_tab_label_is_cut_and_the_sheet_stands_by_the_slots_at_each_scale() {
    use pyreal_client_contract::view::{CharacterTitles, DropTarget};
    use pyreal_horizon::art::Family;
    use pyreal_horizon::draw::DrawList;
    use pyreal_horizon::ui::kit::{self, Drop};
    use pyreal_horizon::ui::paint::{Painter, TextStyle};
    let art = Art::new(Arc::new(Pieces::built_in()));
    for step in [1.0_f32, 1.5, 2.0] {
        let mut state = character();
        state.titles = CharacterTitles {
            display: 1,
            titles: vec![(1, "Swordsman".into())],
        };
        let mut h = Harness::with_built_in_art();
        h.screen = (1920.0 * step, 1080.0 * step);
        h.ui.options.scale = Some(step);
        h.ui.windows.open(WindowId::Character, -1.0);
        h.frame(&state);
        h.frame(&state);
        let window =
            h.ui.windows
                .rects(step)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Character)
                .map(|(_, r)| r)
                .expect("the Character window");
        let k = window.w / WindowId::Character.geometry().0 .0;
        assert!(
            (k - step).abs() < 1e-3,
            "the window keeps its size at {step}"
        );
        let snap = h.input.nav.last.clone();
        let bar = snap.tabs_in(snap.layers.len()).expect("the tabs are noted");
        let mut list = DrawList::default();
        let p = Painter {
            list: &mut list,
            art: &art,
            scale: k,
            screen: h.screen,
            fade: 1.0,
        };
        let style = TextStyle::new(Family::Body, 12.0, 0xFFFF_FFFF);
        let labels = ["Attributes", "Skills", "Profile", "Titles", "Sets"];
        let tabs = kit::filled_tab_rects(&p, bar, &labels);
        // Each name is kept 8 units from both sides of its tab, as the tabs draw it.
        for (l, t) in labels.iter().zip(&tabs) {
            let need = p.measure(&style, l) + 16.0 * k;
            assert!(
                need <= t.w + 0.01,
                "{l} needs {need} of the {} its tab has at {step}",
                t.w
            );
        }
        let last = tabs.last().expect("the tabs");
        assert!(
            last.right() <= bar.right() + 0.01,
            "the tabs stay in their row at {step}"
        );
        // The tabs start 12 units into the sheet, the sheet 12 units past the slots.
        let gear =
            h.ui.drops
                .iter()
                .find(|(_, t)| matches!(t, Some(Drop::Target(DropTarget::EquipCanvas))))
                .map(|(r, _)| *r)
                .expect("the figure and its slots");
        let gap = bar.x - gear.right();
        assert!(
            gap <= 26.0 * k,
            "the tabs stand {gap} past the slots at {step}"
        );
    }
}

/// DreamWeave retired enlightenment: a planner left open shuts there, and stays open elsewhere.
#[test]
fn the_enlightenment_planner_shuts_on_dreamweave() {
    for (server, open) in [
        (None, true),
        (Some("levistras"), true),
        (Some("dreamweave"), false),
    ] {
        let mut h = Harness::with_built_in_art();
        let state = GameState {
            connected: true,
            server_id: server.map(Into::into),
            ..character()
        };
        h.ui.windows.open(WindowId::Enlightenment, 0.0);
        h.frame(&state);
        h.frame(&state);
        assert_eq!(
            h.ui.windows.is_open(WindowId::Enlightenment),
            open,
            "{server:?}"
        );
    }
}

/// [`character`] with auras, a Seer's among them, and augmentations.
pub(crate) fn augmented() -> GameState {
    let info = pyreal_client_contract::view::CharacterInfo {
        aug_ints: [(333, 10), (335, 7), (336, 3), (218, 3), (238, 2)].into(),
        ..Default::default()
    };
    GameState {
        connected: true,
        luminance: (412_000, 1_500_000),
        character_info: Some(info),
        ..character()
    }
}

/// View on the Profile tab opens the Augmentations window, whose rows tell what each gives.
#[test]
fn the_profile_tab_opens_the_augmentations_window_and_its_rows_have_tooltips() {
    let state = augmented();
    let mut h = Harness::with_built_in_art();
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    h.frame(&state);
    let snap = h.input.nav.last.clone();
    let bar = snap.tabs_in(snap.layers.len()).expect("the tabs");
    h.input.pad.tab_step = Some((bar, 2));
    h.frame(&state);
    h.frame(&state);
    // The section's button is the first on the tab.
    let view = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| r.y > bar.bottom() && r.x > bar.x)
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .expect("View");
    h.move_to(view.x + view.w / 2.0, view.y + view.h / 2.0);
    h.input.pressed[0] = true;
    h.input.down[0] = true;
    h.frame(&state);
    h.input.released[0] = true;
    h.input.down[0] = false;
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Augmentations));
    h.ui.windows.close(WindowId::Character);
    h.move_to(0.0, 0.0);
    h.frame(&state);
    h.frame(&state);
    let auras = rows(&h);
    let (title, lines) = tip_over(&mut h, &state, auras[3]).expect("a tooltip");
    assert_eq!(title, "Aura of Temperance");
    assert!(lines[1].starts_with("Rank 4 costs 250,000"), "{lines:?}");
    // The other tab lists the gems, those held first.
    let snap = h.input.nav.last.clone();
    let bar = snap.tabs_in(snap.layers.len()).expect("the window's tabs");
    h.input.pad.tab_step = Some((bar, 1));
    h.move_to(0.0, 0.0);
    h.frame(&state);
    h.frame(&state);
    let gems = rows(&h);
    let tip = tip_over(&mut h, &state, gems[0]).expect("a tooltip");
    assert_eq!(tip.0, "Reinforcement of the Lugians");
}

/// A world without augmentations has no window for them; one without luminance has no auras.
#[test]
fn the_augmentations_window_follows_what_the_world_has() {
    for (augmentations, luminance, first) in [
        (true, true, Some("Aura of Valor")),
        (true, false, Some("Reinforcement of the Lugians")),
        (false, false, None),
    ] {
        let mut h = Harness::with_built_in_art();
        h.ui.windows.open(WindowId::Augmentations, 0.0);
        let mut state = augmented();
        state.in_world = true;
        state.world_services.features = pyreal_primitives::EraFeatures {
            augmentations,
            luminance,
            ..pyreal_primitives::EraFeatures::ALL
        };
        h.frame(&state);
        h.frame(&state);
        assert_eq!(
            h.ui.windows.is_open(WindowId::Augmentations),
            first.is_some()
        );
        if let Some(first) = first {
            let row = rows(&h)[0];
            let tip = tip_over(&mut h, &state, row).expect("a tooltip");
            assert_eq!(tip.0, first);
        }
    }
}

/// The tooltip over the Profile tab's Pyreals row, found by sweeping down the tab.
fn pyreals_tip(state: &GameState) -> Option<(String, Vec<String>)> {
    let mut h = opened(state);
    let snap = h.input.nav.last.clone();
    let bar = snap.tabs_in(snap.layers.len()).expect("the tabs");
    h.input.pad.tab_step = Some((bar, 2));
    h.frame(state);
    h.frame(state);
    let mut found = None;
    for dy in (0..160).step_by(4) {
        #[allow(clippy::cast_precision_loss)]
        let y = bar.bottom() + dy as f32;
        h.move_to(bar.x + bar.w / 2.0, y);
        h.frame(state);
        if let Some(t) = h.ui.windows.tip().cloned().filter(|t| t.0 == "Pyreals") {
            found = Some(t);
            break;
        }
    }
    found
}

/// DreamWeave's pyreal total counts the bank, and the Profile tab's Pyreals row says so there.
#[test]
fn the_pyreals_row_says_the_total_counts_the_bank_on_dreamweave() {
    let on = |server: Option<&str>| GameState {
        connected: true,
        server_id: server.map(Into::into),
        pyreals: 1_250_000,
        ..character()
    };
    assert_eq!(
        pyreals_tip(&on(Some("dreamweave"))),
        Some((
            "Pyreals".to_owned(),
            vec![pyreal_horizon::ui::game::PYREALS_WITH_BANK.to_owned()]
        ))
    );
    assert_eq!(pyreals_tip(&on(Some("levistras"))), None);
    assert_eq!(pyreals_tip(&on(None)), None);
    assert!(
        super::common::breaks_text_rules(pyreal_horizon::ui::game::PYREALS_WITH_BANK).is_none()
    );
}

/// With all the Profile tab can say of a character, Choose Title stands inside the sheet, and in a
/// world without the Titles tab the list still shows a whole title.
#[test]
fn a_full_profile_tab_leaves_room_for_the_titles() {
    use pyreal_plugin_api::{FeatureRule, WorldPolicy};
    let mut state = augmented();
    state.burden = Some(0.45);
    state.titles.titles = (1..=6).map(|i| (i, format!("Title {i}"))).collect();
    state.titles.display = 2;
    let info = state.character_info.as_mut().expect("the character's life");
    info.created = Some(1_047_683_333);
    info.age = Some(12_345_678);
    info.encumbrance = 41_250;
    info.capacity = 91_500;
    info.strength = 290;
    info.endurance = 200;
    info.summoning_mastery = 3;
    for denied in [false, true] {
        if denied {
            let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
            policy.features.insert("titles".into(), FeatureRule::Deny);
            state.world_policy = Arc::new(policy);
        }
        let mut h = Harness::with_built_in_art();
        h.ui.windows.open(WindowId::Character, -1.0);
        h.frame(&state);
        h.frame(&state);
        let snap = h.input.nav.last.clone();
        let bar = snap.tabs_in(snap.layers.len()).expect("the tabs");
        h.input.pad.tab_step = Some((bar, 2));
        h.frame(&state);
        h.frame(&state);
        let (_, window) = h.ui.windows.rects(1.0)[0];
        // The sheet's frame is the last 16 pixels of the window.
        let foot = window.bottom() - 16.0;
        if denied {
            // A row cut off at the list's foot is noted cut.
            let first = rows(&h)[0];
            assert!(first.h > 21.0 && first.bottom() <= foot, "{first:?}");
        } else {
            let lowest = h
                .input
                .nav
                .last
                .targets
                .iter()
                .map(|t| t.rect)
                .filter(|r| r.x > bar.x && r.bottom() < window.bottom() + 40.0)
                .map(|r| r.bottom())
                .fold(0.0, f32::max);
            assert!(lowest <= foot, "{lowest} is past {foot}");
        }
    }
}
