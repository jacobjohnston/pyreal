//! The Auto-Combat tab: where to hunt, how to fight and staying safe above its rows, its row fed
//! by the sample fight's own status in each state, and the monster rules editor with its Test
//! button: a rule chosen fills its fields, each change asks once, a rule from the selected monster,
//! Remove, and every line held to the interface's text rules.

use pyreal_automation::sample_combat::{monster, Fight};
use pyreal_automation::{CombatSettings, Debuff, MonsterRule, MonsterRules, WeaponChoice};
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, CombatPage, CombatRequest, FeatureView, RuleView, SafeChoice, Tab,
    WeaponPick,
};
use pyreal_plugin_api::combat::DamageType;
use pyreal_plugin_api::{BotFeature, BotRule};

use super::{breaks_text_rules, chip, click, hover, opened, ruled, texts};
use crate::Harness;

/// The window's rule for an engine rule, as the shell makes it.
fn view_of(r: &MonsterRule) -> RuleView {
    RuleView {
        name: r.name.clone(),
        priority: r.priority,
        attack: r.attack,
        damage: r.damage.map(|d| d.key().to_owned()),
        weapon: match &r.weapon {
            WeaponChoice::Default => WeaponPick::Default,
            WeaponChoice::Auto => WeaponPick::Auto,
            WeaponChoice::Named(n) => WeaponPick::Named(n.clone()),
        },
        debuffs: r.debuffs.iter().map(|d| d.key().to_owned()).collect(),
        sentence: r.sentence(),
    }
}

fn rules() -> MonsterRules {
    MonsterRules::new(vec![
        MonsterRule {
            name: "Drudge Skulker".into(),
            priority: 3,
            damage: Some(DamageType::Fire),
            weapon: WeaponChoice::Named("Fire Axe".into()),
            debuffs: vec![Debuff::Imperil, Debuff::Vulnerability],
            ..MonsterRule::default()
        },
        MonsterRule {
            name: "Mattekar".into(),
            priority: -1,
            ..MonsterRule::default()
        },
    ])
}

/// The page as the shell makes it from the engine, with `selected` and `tested`.
pub(crate) fn page(selected: Option<(u32, &str)>, tested: &[&str]) -> CombatPage {
    CombatPage {
        rules: rules().rules.iter().map(view_of).collect(),
        weapons: vec!["Fire Axe".into(), "Ivory Wand".into(), "Jagged Sword".into()],
        selected: selected.map(|(id, n)| (id, n.to_owned())),
        tested: tested.iter().map(|t| (*t).to_owned()).collect(),
        attack: "Attacks high at 85 percent power within 20 metres, with what you hold.".into(),
        drain_under: 80,
        safe: pyreal_horizon::ui::panels::automation::SafeView {
            choice: pyreal_horizon::ui::panels::automation::SafeChoice::default(),
            stop: "After 3 deaths in an hour, a full pack with nowhere to sell, after 8 hours, or when you stop it.".into(),
            then: "Stays where it stopped, at peace.".into(),
        },
        hunt: pyreal_horizon::ui::panels::automation::HuntView::default(),
    }
}

/// The Auto-Combat tab, its row from the sample fight after `ticks` tenths, and `page`.
fn showing(state: &GameState, ticks: usize, page: CombatPage) -> Harness {
    let mut f = Fight::new(
        CombatSettings {
            rules: rules(),
            ..CombatSettings::default()
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.switch(BotFeature::Combat, true).expect("allowed");
    f.run(ticks);
    let status = f.status();
    let s = status.feature(BotFeature::Combat).expect("the row");
    let mut h = opened(state, Tab::AutoCombat);
    let v = &mut h.ui.windows.automation.view;
    v.features.insert(
        BotFeature::Combat,
        FeatureView {
            on: s.on,
            doing: s.report.doing.clone(),
            warning: s.report.warning,
            detail: s.report.settings.clone(),
            notes: s.report.notes.clone(),
            ..FeatureView::default()
        },
    );
    v.combat = page;
    h.frame(state);
    h.frame(state);
    h
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .automation
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?}"))
        .1
}

/// The pointer away, so no tooltip stands over the next control.
fn rest(h: &mut Harness, state: &GameState) {
    h.move_to(0.0, 0.0);
    h.frame(state);
    h.frame(state);
}

/// Click a stepper's right arrow.
fn step(h: &mut Harness, state: &GameState, label: &str) {
    rest(h, state);
    let r = control(h, label);
    h.move_to(r.right() - 8.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.frame(state);
}

fn editing(state: &GameState, page: CombatPage) -> Harness {
    let mut h = showing(state, 3, page);
    click(&mut h, state, "Edit Monster Rules");
    h.move_to(0.0, 0.0);
    h.frame(state);
    assert!(h.ui.windows.automation.editing);
    h
}

#[test]
fn the_tab_shows_where_to_hunt_how_to_fight_and_staying_safe_above_its_four_rows() {
    let state = ruled(&[
        (BotFeature::Combat, BotRule::Allow),
        (BotFeature::CombatUnattended, BotRule::Deny),
    ]);
    let h = showing(&state, 3, page(None, &[]));
    let said = texts(&h);
    for want in [
        "Where to Hunt",
        "Start Test Mode",
        "Route",
        "None yet",
        "Record",
        "There are no routes yet. Record one, or import a route file.",
        "Area",
        "Within 60 metres",
        "Centre Here",
        "Rooms again after 10 minutes",
        "Centred on where you stand when it starts.",
        "How to Fight",
        "2 monster rules. Anything else: fight it at priority 1.",
        "Attacks high at 85 percent power within 20 metres, with what you hold.",
        "Staying Safe",
        "When I die",
        "Rebuff, go back and take the corpse back",
        "Stop after",
        "3 deaths in an hour",
        "8 hours",
        "Then",
        "Stay where it stops",
        "After 3 deaths in an hour, a full pack with nowhere to sell, after 8 hours, or when you stop it.",
        "Edit Monster Rules",
    ] {
        assert!(said.iter().any(|t| t == want), "{want:?} in {said:#?}");
    }
    let switches: Vec<String> =
        h.ui.windows
            .automation
            .controls
            .iter()
            .filter_map(|(l, _)| l.strip_prefix("switch ").map(str::to_owned))
            .collect();
    assert_eq!(
        switches,
        [
            "Auto-Combat",
            "Hunting a route",
            "Hunting an area",
            "Keep Hunting While I Am Away"
        ]
    );
    // The sections stand above the rows, Where to Hunt first.
    let test = control(&h, "Test Mode");
    let radius = control(&h, "Radius");
    let edit = control(&h, "Edit Monster Rules");
    assert!(test.bottom() <= radius.y && radius.bottom() <= edit.y);
    let then = control(&h, "Then");
    let row = control(&h, "switch Auto-Combat");
    assert!(edit.bottom() <= then.y, "{edit:?} above {then:?}");
    assert!(then.bottom() <= row.y, "{then:?} above {row:?}");
}

#[test]
fn the_row_says_its_rules_and_what_it_fights_and_each_state_shows_its_own_lines() {
    let allowed = ruled(&[(BotFeature::Combat, BotRule::Allow)]);
    let mut h = showing(&allowed, 3, page(None, &[]));
    let said = texts(&h);
    assert!(said.contains(
        &"2 monster rules. Anything else: fight. Attacks high at 85 percent power within 20 metres."
            .to_owned()
    ));
    assert!(
        said.contains(&"Casting Imperil Other V on Drudge Skulker.".to_owned()),
        "{said:#?}"
    );
    assert_eq!(chip(&mut h, &allowed, BotFeature::Combat), "Allowed");
    let attended = ruled(&[(BotFeature::Combat, BotRule::Attended)]);
    let mut h = showing(&attended, 3, page(None, &[]));
    assert_eq!(
        chip(&mut h, &attended, BotFeature::Combat),
        "At the keyboard"
    );
    assert!(texts(&h)
        .iter()
        .any(|t| t.starts_with("Casting Imperil Other V")));
    let refused = ruled(&[(BotFeature::Combat, BotRule::Deny)]);
    let mut h = showing(&refused, 3, page(None, &[]));
    assert_eq!(chip(&mut h, &refused, BotFeature::Combat), "Not allowed");
    assert!(
        !texts(&h).iter().any(|t| t.starts_with("Casting")),
        "a refused row shows none of the engine's lines"
    );
    // Its kills after a fight.
    let h = showing(&allowed, 80, page(None, &[]));
    assert!(
        texts(&h).iter().any(|t| t.ends_with("1 kill so far.")),
        "{:#?}",
        texts(&h)
    );
}

#[test]
fn edit_opens_the_rules_a_rule_chosen_fills_its_fields_and_done_goes_back() {
    let state = ruled(&[(BotFeature::Combat, BotRule::Allow)]);
    let mut h = editing(&state, page(None, &[]));
    let said = texts(&h);
    for want in [
        "Drudge Skulker",
        "Priority 3",
        "Mattekar",
        "Left alone",
        "Anything else",
        "Priority 1",
    ] {
        assert!(said.iter().any(|t| t == want), "{want:?} in {said:#?}");
    }
    // The first rule's fields.
    for want in ["3", "Fire", "Fire Axe", "Imperil", "Vulnerability"] {
        assert!(said.iter().any(|t| t == want), "{want:?} in {said:#?}");
    }
    assert!(said.contains(
        &"Fight it at priority 3 with fire damage, using the Fire Axe. Debuff with Imperil and Vulnerability first."
            .to_owned()
    ));
    click(&mut h, &state, "rule Mattekar");
    h.move_to(0.0, 0.0);
    h.frame(&state);
    assert_eq!(h.ui.windows.automation.rule_at, 1);
    let said = texts(&h);
    assert!(said.contains(&"Leave it alone".to_owned()));
    assert!(said.contains(&"Leave it alone.".to_owned()));
    assert!(said.contains(&"Picked for it".to_owned()));
    assert!(said.contains(&"As the fight says".to_owned()));
    click(&mut h, &state, "Done");
    assert!(!h.ui.windows.automation.editing);
    assert!(
        h.ui.windows.automation.take_combat_requests().is_empty(),
        "looking asks nothing"
    );
}

#[test]
fn each_change_to_a_rule_asks_once_with_the_rule_as_it_now_stands() {
    let state = ruled(&[(BotFeature::Combat, BotRule::Allow)]);
    let mut h = editing(&state, page(None, &[]));
    step(&mut h, &state, "Priority");
    let r = h.ui.windows.automation.take_combat_requests();
    assert_eq!(r.len(), 1, "{r:?}");
    let CombatRequest::SetRule { at: Some(0), rule } = &r[0] else {
        panic!("{r:?}");
    };
    assert_eq!(rule.priority, 4);
    assert_eq!(rule.name, "Drudge Skulker");
    step(&mut h, &state, "Damage");
    let r = h.ui.windows.automation.take_combat_requests();
    assert!(
        matches!(&r[..], [CombatRequest::SetRule { rule, .. }] if rule.damage.as_deref() == Some("cold") && rule.priority == 4),
        "{r:?}"
    );
    step(&mut h, &state, "Weapon");
    let r = h.ui.windows.automation.take_combat_requests();
    assert!(
        matches!(&r[..], [CombatRequest::SetRule { rule, .. }] if rule.weapon == WeaponPick::Named("Ivory Wand".into())),
        "{r:?}"
    );
    rest(&mut h, &state);
    click(&mut h, &state, "Attack it");
    let r = h.ui.windows.automation.take_combat_requests();
    assert!(
        matches!(&r[..], [CombatRequest::SetRule { rule, .. }] if !rule.attack),
        "{r:?}"
    );
    rest(&mut h, &state);
    click(&mut h, &state, "debuff Imperil");
    let r = h.ui.windows.automation.take_combat_requests();
    assert!(
        matches!(&r[..], [CombatRequest::SetRule { rule, .. }] if rule.debuffs == ["vulnerability"]),
        "{r:?}"
    );
    rest(&mut h, &state);
    click(&mut h, &state, "debuff Magic Yield");
    let r = h.ui.windows.automation.take_combat_requests();
    assert!(
        matches!(&r[..], [CombatRequest::SetRule { rule, .. }] if rule.debuffs == ["vulnerability", "yield"]),
        "{r:?}"
    );
}

#[test]
fn add_the_selected_monster_and_remove_ask_once_and_wait_when_they_cannot() {
    let state = ruled(&[(BotFeature::Combat, BotRule::Allow)]);
    // Nothing selected: Add asks nothing and says why.
    let mut h = editing(&state, page(None, &[]));
    click(&mut h, &state, "Add the Selected Monster");
    assert!(h.ui.windows.automation.take_combat_requests().is_empty());
    hover(&mut h, &state, "Add the Selected Monster");
    assert!(texts(&h).contains(&"Select a monster first.".to_owned()));
    // A monster with a rule already: nothing either.
    let mut h = editing(&state, page(Some((7, "Mattekar")), &[]));
    click(&mut h, &state, "Add the Selected Monster");
    assert!(h.ui.windows.automation.take_combat_requests().is_empty());
    // A new one: a rule before Anything else, chosen.
    let mut h = editing(&state, page(Some((9, "Wisp")), &[]));
    click(&mut h, &state, "Add the Selected Monster");
    let r = h.ui.windows.automation.take_combat_requests();
    assert!(
        matches!(&r[..], [CombatRequest::SetRule { at: None, rule }] if rule.name == "Wisp" && rule.priority == 1),
        "{r:?}"
    );
    assert_eq!(h.ui.windows.automation.rule_at, 2);
    let names: Vec<String> =
        h.ui.windows
            .automation
            .view
            .combat
            .rules
            .iter()
            .map(|r| r.title().to_owned())
            .collect();
    assert_eq!(
        names,
        ["Drudge Skulker", "Mattekar", "Wisp", "Anything else"]
    );
    // Remove the chosen; Anything else stays.
    h.move_to(0.0, 0.0);
    h.frame(&state);
    click(&mut h, &state, "Remove");
    let r = h.ui.windows.automation.take_combat_requests();
    assert_eq!(r, vec![CombatRequest::RemoveRule(2)]);
    click(&mut h, &state, "rule Anything else");
    click(&mut h, &state, "Remove");
    assert!(h.ui.windows.automation.take_combat_requests().is_empty());
}

#[test]
fn test_the_selected_monster_asks_once_and_its_answer_shows_under_the_rule() {
    let state = ruled(&[(BotFeature::Combat, BotRule::Allow)]);
    let mut h = editing(&state, page(None, &[]));
    click(&mut h, &state, "Test the Selected Monster");
    assert!(
        h.ui.windows.automation.take_combat_requests().is_empty(),
        "nothing selected"
    );
    let answer = [
        "Drudge Skulker: the rule for Drudge Skulker decides. Fight it at priority 3 with fire damage, using the Fire Axe.",
        "It would be fought with the Fire Axe, high at 85 percent power.",
    ];
    let mut h = editing(&state, page(Some((1, "Drudge Skulker")), &answer));
    click(&mut h, &state, "Test the Selected Monster");
    assert_eq!(
        h.ui.windows.automation.take_combat_requests(),
        vec![CombatRequest::Test(1)]
    );
    let said = texts(&h);
    for a in answer {
        assert!(said.iter().any(|t| t == a), "{a:?} in {said:#?}");
    }
    hover(&mut h, &state, "Test the Selected Monster");
    assert!(texts(&h).contains(&"Says what the rules would do with Drudge Skulker.".to_owned()));
}

#[test]
fn every_line_of_the_tab_and_the_editor_follows_the_text_rules() {
    let state = ruled(&[(BotFeature::Combat, BotRule::Attended)]);
    let mut h = showing(
        &state,
        25,
        page(
            Some((1, "Drudge Skulker")),
            &["Wisp: the rule for Anything else decides. Fight it at priority 1."],
        ),
    );
    let mut seen = texts(&h);
    for label in ["Edit Monster Rules", "switch Auto-Combat"] {
        hover(&mut h, &state, label);
        seen.extend(texts(&h));
    }
    let mut h = editing(
        &state,
        page(
            Some((1, "Drudge Skulker")),
            &["It would be fought with the Fire Axe, high at 85 percent power."],
        ),
    );
    seen.extend(texts(&h));
    for label in [
        "Priority",
        "Damage",
        "Weapon",
        "Attack it",
        "Add the Selected Monster",
        "Remove",
        "Test the Selected Monster",
    ] {
        hover(&mut h, &state, label);
        seen.extend(texts(&h));
    }
    let bad: Vec<(&str, &String)> = seen
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn hunting_a_route_and_an_area_are_live_rows_that_ask_to_turn_on_and_keep_the_servers_chip() {
    let state = ruled(&[
        (BotFeature::Combat, BotRule::Allow),
        (BotFeature::CombatRoute, BotRule::Allow),
        (BotFeature::CombatRoam, BotRule::Attended),
        (BotFeature::CombatUnattended, BotRule::Deny),
    ]);
    let mut h = showing(&state, 3, page(None, &[]));
    for f in [BotFeature::CombatRoute, BotFeature::CombatRoam] {
        assert!(pyreal_horizon::ui::panels::automation::built(f));
        let label = format!("switch {}", f.name());
        let _ = click(&mut h, &state, &label);
        assert_eq!(
            h.ui.windows.automation.take_requests(),
            [AutomationRequest::Switch {
                feature: f,
                on: true
            }],
            "{} asks once",
            f.name()
        );
        hover(&mut h, &state, &label);
        let t = texts(&h);
        assert!(
            !t.iter()
                .any(|l| l == pyreal_horizon::ui::panels::automation::NOT_BUILT_TIP),
            "{t:#?}"
        );
    }
    // Each reads as a live row, not greyed.
    h.move_to(0.0, 0.0);
    h.frame(&state);
    for f in [BotFeature::CombatRoute, BotFeature::CombatRoam] {
        let greyed =
            h.ui.windows
                .automation
                .rows_drawn
                .iter()
                .find(|(n, _, _)| n == f.name())
                .map(|(_, _, g)| *g)
                .unwrap_or_else(|| panic!("{} drawn", f.name()));
        assert!(!greyed, "{} live", f.name());
    }
    // The server's chips: Allowed, At the keyboard, Not allowed.
    assert_eq!(chip(&mut h, &state, BotFeature::CombatRoute), "Allowed");
    assert_eq!(
        chip(&mut h, &state, BotFeature::CombatRoam),
        "At the keyboard"
    );
    assert_eq!(
        chip(&mut h, &state, BotFeature::CombatUnattended),
        "Not allowed"
    );
}

#[test]
fn each_where_to_hunt_control_asks_once_and_the_section_says_how_far_the_hunt_has_got() {
    use pyreal_horizon::ui::panels::automation::{HuntAsk, HuntView};
    let state = ruled(&[(BotFeature::Combat, BotRule::Allow)]);
    let mut pg = page(None, &[]);
    pg.hunt = HuntView {
        routes: vec!["Glenden Wood.nav".into(), "Holtburg Loop.nav".into()],
        route: Some(0),
        route_line: "Glenden Wood: 24 points, circular.".into(),
        progress: "Walking the route: point 4 of 24. 1 round so far.".into(),
        centre: "around 42.3N 33.5E".into(),
        ..HuntView::default()
    };
    let mut h = showing(&state, 3, pg.clone());
    let said = texts(&h);
    for want in [
        "Glenden Wood",
        "Glenden Wood: 24 points, circular.",
        "Walking the route: point 4 of 24. 1 round so far.",
        "Centred on around 42.3N 33.5E.",
    ] {
        assert!(said.iter().any(|t| t == want), "{want:?} in {said:#?}");
    }
    let at = |h: &mut Harness, x: f32, y: f32| {
        h.move_to(x, y);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
    };
    let press = |h: &mut Harness, label: &str| {
        let r = control(h, label);
        at(h, r.right() - 6.0, r.y + r.h / 2.0);
        h.ui.windows.automation.take_combat_requests()
    };
    assert_eq!(
        press(&mut h, "Route"),
        [CombatRequest::Hunt(HuntAsk::Route(1))]
    );
    assert_eq!(
        press(&mut h, "Record"),
        [CombatRequest::Hunt(HuntAsk::Record(true))]
    );
    assert_eq!(
        press(&mut h, "Radius"),
        [CombatRequest::Hunt(HuntAsk::Radius(80))]
    );
    assert_eq!(
        press(&mut h, "Centre Here"),
        [CombatRequest::Hunt(HuntAsk::CentreHere)]
    );
    assert_eq!(
        press(&mut h, "Rooms"),
        [CombatRequest::Hunt(HuntAsk::Revisit(15))]
    );
    assert_eq!(
        press(&mut h, "Test Mode"),
        [CombatRequest::Hunt(HuntAsk::TestMode(true))]
    );
    // Recording and testing, the buttons say how to stop.
    pg.hunt.recording = Some(7);
    pg.hunt.testing = true;
    h.ui.windows.automation.view.combat = pg;
    h.frame(&state);
    let said = texts(&h);
    for want in [
        "Stop Recording",
        "Recording: 7 points so far.",
        "Stop Test Mode",
    ] {
        assert!(said.iter().any(|t| t == want), "{want:?} in {said:#?}");
    }
    assert_eq!(
        press(&mut h, "Record"),
        [CombatRequest::Hunt(HuntAsk::Record(false))]
    );
    assert_eq!(
        press(&mut h, "Test Mode"),
        [CombatRequest::Hunt(HuntAsk::TestMode(false))]
    );
    // Every line and tooltip of the section follows the text rules.
    let mut seen = texts(&h);
    for label in [
        "Test Mode",
        "Route",
        "Record",
        "Radius",
        "Centre Here",
        "Rooms",
    ] {
        hover(&mut h, &state, label);
        seen.extend(texts(&h));
    }
    let bad: Vec<(&str, &String)> = seen
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn keep_hunting_while_away_is_a_live_row_where_the_world_allows_it() {
    let state = ruled(&[
        (BotFeature::Combat, BotRule::Attended),
        (BotFeature::CombatUnattended, BotRule::Allow),
    ]);
    let mut h = showing(&state, 3, page(None, &[]));
    assert!(pyreal_horizon::ui::panels::automation::built(
        BotFeature::CombatUnattended
    ));
    assert_eq!(
        chip(&mut h, &state, BotFeature::CombatUnattended),
        "Allowed"
    );
    let _ = click(&mut h, &state, "switch Keep Hunting While I Am Away");
    assert_eq!(
        h.ui.windows.automation.requests(),
        [AutomationRequest::Switch {
            feature: BotFeature::CombatUnattended,
            on: true
        }]
    );
    h.move_to(0.0, 0.0);
    h.frame(&state);
    let greyed =
        h.ui.windows
            .automation
            .rows_drawn
            .iter()
            .find(|(n, _, _)| n == BotFeature::CombatUnattended.name())
            .map(|(_, _, g)| *g);
    assert_eq!(greyed, Some(false));
    // With it on, Auto-Combat's row says it goes on while the player is away.
    for f in [BotFeature::Combat, BotFeature::CombatUnattended] {
        h.ui.windows
            .automation
            .view
            .features
            .entry(f)
            .or_default()
            .on = true;
    }
    h.frame(&state);
    let said = texts(&h);
    assert!(
        said.contains(
            &"This server allows Auto-Combat only while you are at the keyboard. Keep Hunting While I Am Away keeps it going while you are away."
                .to_owned()
        ),
        "{said:#?}"
    );
    // Only the route's and the area's rows still pause.
    let pausing = said
        .iter()
        .filter(|t| t.ends_with("It pauses after 10 minutes with no key or click."))
        .count();
    assert_eq!(pausing, 2, "{said:#?}");
    // Kept to the keyboard with no rule of its own: Not allowed, and the line says why.
    let kept = ruled(&[(BotFeature::Combat, BotRule::Attended)]);
    let mut h = showing(&kept, 3, page(None, &[]));
    assert_eq!(
        chip(&mut h, &kept, BotFeature::CombatUnattended),
        "Not allowed"
    );
    assert!(texts(&h).contains(
        &"This server allows Auto-Combat only while you are at the keyboard.".to_owned()
    ));
    // A click on its greyed switch asks the engine nothing and says why in chat.
    let asked = click(&mut h, &kept, "switch Keep Hunting While I Am Away");
    assert!(h.ui.windows.automation.take_requests().is_empty());
    assert!(
        asked
            .iter()
            .all(|r| matches!(r, pyreal_client_contract::UiRequest::DisplayChatText { .. })),
        "{asked:?}"
    );
}

#[test]
fn each_staying_safe_stepper_asks_once_with_the_section_as_it_now_stands() {
    let state = ruled(&[(BotFeature::Combat, BotRule::Allow)]);
    let mut h = showing(&state, 3, page(None, &[]));
    let at = |h: &mut Harness, x: f32, y: f32| {
        h.move_to(x, y);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
    };
    let press = |h: &mut Harness, label: &str| {
        let r = control(h, label);
        at(h, r.right() - 6.0, r.y + r.h / 2.0);
        h.ui.windows.automation.take_combat_requests()
    };
    let asked = press(&mut h, "When I die");
    assert_eq!(
        asked,
        [CombatRequest::StaySafe(SafeChoice {
            after_death: 1,
            ..SafeChoice::default()
        })]
    );
    let asked = press(&mut h, "Deaths");
    assert_eq!(
        asked,
        [CombatRequest::StaySafe(SafeChoice {
            after_death: 1,
            deaths: 4,
            ..SafeChoice::default()
        })]
    );
    let asked = press(&mut h, "Hours");
    assert!(matches!(asked[..], [CombatRequest::StaySafe(c)] if c.hours == 10));
    let asked = press(&mut h, "Then");
    assert!(matches!(asked[..], [CombatRequest::StaySafe(c)] if c.log_out_minutes == 1));
    // The left arrow steps back round to the last.
    let r = control(&h, "Hours");
    at(&mut h, r.x + 6.0, r.y + r.h / 2.0);
    let asked = h.ui.windows.automation.take_combat_requests();
    assert!(matches!(asked[..], [CombatRequest::StaySafe(c)] if c.hours == 8));
    // Every line and tooltip of the section follows the text rules.
    let mut seen = texts(&h);
    for label in ["When I die", "Deaths", "Hours", "Then"] {
        hover(&mut h, &state, label);
        seen.extend(texts(&h));
    }
    let bad: Vec<(&str, &String)> = seen
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn the_drain_health_row_steps_its_line_and_asks_once() {
    let state = ruled(&[(BotFeature::Combat, BotRule::Allow)]);
    let mut h = showing(&state, 3, page(None, &[]));
    let said = texts(&h);
    for want in ["Drain Health", "Under 80 percent health"] {
        assert!(said.iter().any(|t| t == want), "{want:?} in {said:#?}");
    }
    // It stands in How to Fight, under its lines and above Staying Safe.
    let row = control(&h, "Drain Health");
    assert!(control(&h, "Edit Monster Rules").bottom() <= row.y);
    assert!(row.bottom() <= control(&h, "When I die").y);
    step(&mut h, &state, "Drain Health");
    assert_eq!(
        h.ui.windows.automation.take_combat_requests(),
        [CombatRequest::DrainUnder(90)]
    );
    assert!(texts(&h).iter().any(|t| t == "Under 90 percent health"));
    let mut seen = texts(&h);
    hover(&mut h, &state, "Drain Health");
    seen.extend(texts(&h));
    assert!(seen
        .iter()
        .any(|t| t.starts_with("Health under this share")));
    let bad: Vec<(&str, &String)> = seen
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}
