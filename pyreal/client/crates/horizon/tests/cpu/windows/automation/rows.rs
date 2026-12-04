//! Each feature row is its name, one status line and at most one warning; the rest is in the info
//! icon's tooltip after the status line.

use pyreal_horizon::ui::panels::automation::{FeatureView, Tab};
use pyreal_plugin_api::{BotFeature, BotRule};

use super::{hover, in_world, opened, ruled, showing, showing_heal, texts};
use crate::Harness;

/// The lines under each row's name this frame, by row.
fn rows(h: &Harness) -> Vec<(String, Vec<String>)> {
    h.ui.windows.automation.row_lines.clone()
}

/// Row `name`'s info tooltip lines this frame.
fn details(h: &Harness, name: &str) -> Vec<String> {
    h.ui.windows
        .automation
        .row_details
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, d)| d.clone())
        .unwrap_or_default()
}

fn at_most_two(h: &Harness) {
    let drawn = rows(h);
    assert!(!drawn.is_empty());
    for (name, lines) in &drawn {
        assert!(
            (1..=2).contains(&lines.len()),
            "{name}: {lines:?} under its name"
        );
    }
}

#[test]
fn every_row_is_its_name_a_status_and_at_most_one_warning_whatever_it_carries() {
    // Every feature on, with a long settings line, many notes and a problem; and the world's
    // rules each of the three ways.
    let busy = || FeatureView {
        on: true,
        doing: Some("Casting Acid Protection Self VI. 13 more to go.".into()),
        detail: Some("Profile Standard. Rebuff 5 minutes before a buff ends.\nSecond line.".into()),
        problem: Some("Short of 3 Hyssop.".into()),
        supplies: Some("Components for about 41 more rounds.".into()),
        notes: (0..15)
            .map(|n| format!("Spell {n} is covered by your Driftwarden Ring."))
            .collect(),
        ..FeatureView::default()
    };
    for rule in [BotRule::Allow, BotRule::Attended, BotRule::Deny] {
        let rules: Vec<_> = BotFeature::ALL.iter().map(|f| (*f, rule)).collect();
        let state = ruled(&rules);
        for tab in [
            Tab::PlayAssistance,
            Tab::AutoCombat,
            Tab::BuffOthers,
            Tab::Shop,
        ] {
            let mut h = opened(&state, tab);
            for f in tab.features() {
                h.ui.windows.automation.view.features.insert(*f, busy());
            }
            h.frame(&state);
            h.frame(&state);
            at_most_two(&h);
            if rule != BotRule::Deny {
                // A row the world refuses has no detail of its own.
                let live: Vec<String> =
                    h.ui.windows
                        .automation
                        .rows_drawn
                        .iter()
                        .filter(|(_, _, greyed)| !greyed)
                        .map(|(n, _, _)| n.clone())
                        .collect();
                for f in tab
                    .features()
                    .iter()
                    .filter(|f| live.contains(&f.name().to_owned()))
                {
                    let d = details(&h, f.name());
                    assert!(
                        d.iter().any(|l| l == "Second line."),
                        "{f:?} {rule:?}: {d:?}"
                    );
                    assert_eq!(
                        d.iter().filter(|l| l.contains("Driftwarden")).count(),
                        15,
                        "{f:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn auto_buff_s_covered_spells_are_in_its_tooltip_by_item_and_not_on_the_row() {
    use pyreal_automation::sample::SWORD;
    let mut s = pyreal_automation::sample::Sample::new(&["Strength Self", "Focus Self"], 400);
    // Strength Self VII (category 1) and Focus Self VII (category 9), both from the sword.
    for (spell, category) in [(7, 1), (17, 9)] {
        s.character.effects.push(pyreal_automation::Effect {
            spell,
            category,
            difficulty: 300,
            left: None,
            source: Some(SWORD),
        });
    }
    s.after(0.0);
    let state = in_world();
    let mut h = showing(&s, &state);
    let row = rows(&h)
        .into_iter()
        .find(|(n, _)| n == "Auto-Buff")
        .expect("the row");
    assert_eq!(row.1, ["Worn items give every buff in the profile."]);
    assert!(!row.1.iter().any(|l| l.contains("covers")), "{row:?}");
    hover(&mut h, &state, "info Auto-Buff");
    let shown = &h.ui.windows.automation.texts;
    assert!(
        shown.contains(&"Your Iron Sword covers Focus and Strength.".to_owned()),
        "{shown:#?}"
    );
    assert!(
        shown.iter().any(|l| l.starts_with("Profile ")),
        "{shown:#?}"
    );
}

#[test]
fn auto_heal_s_chains_are_in_its_tooltip_a_line_each() {
    let mut s = pyreal_automation::sample::Sample::healing(300, 300);
    s.after(0.0);
    let state = in_world();
    let mut h = showing_heal(&s, &state);
    let row = rows(&h)
        .into_iter()
        .find(|(n, _)| n == "Auto-Heal")
        .expect("the row");
    assert_eq!(row.1, ["Every vital it watches is above its line."]);
    hover(&mut h, &state, "info Auto-Heal");
    let shown = &h.ui.windows.automation.texts;
    for start in [
        "When health is under 60 percent in a fight or 95 percent between fights: ",
        "When stamina is under 30 percent: ",
        "When mana is under 40 percent in a fight or 95 percent between fights: ",
    ] {
        assert!(
            shown.iter().any(|l| l.starts_with(start)),
            "{start} in {shown:#?}"
        );
    }
    assert!(texts(&h).iter().all(|l| !l.contains('\n')));
}

#[test]
fn a_row_with_nothing_more_to_say_has_no_info_icon() {
    let state = in_world();
    let h = opened(&state, Tab::PlayAssistance);
    let icons: Vec<_> =
        h.ui.windows
            .automation
            .controls
            .iter()
            .filter(|(n, _)| n.starts_with("info "))
            .collect();
    assert!(icons.is_empty(), "{icons:?}");
}

#[test]
fn how_to_fight_s_summary_never_ends_in_a_colon() {
    use pyreal_horizon::ui::panels::automation::combat::rules_summary;
    use pyreal_horizon::ui::panels::automation::RuleView;
    let other = RuleView {
        sentence: "Fight it at priority 1.".into(),
        ..RuleView::default()
    };
    let named = RuleView {
        name: "Drudge Skulker".into(),
        ..other.clone()
    };
    for (rules, want) in [
        (vec![], "No monster rules."),
        (
            vec![other.clone()],
            "No monster rules. Anything else: fight it at priority 1.",
        ),
        (
            vec![named.clone(), other.clone()],
            "1 monster rule. Anything else: fight it at priority 1.",
        ),
        (vec![named.clone(), named], "2 monster rules."),
    ] {
        let said = rules_summary(&rules);
        assert_eq!(said, want);
        assert!(!said.trim_end().ends_with(':'), "{said}");
    }
    // The tab with no page from the engine yet: no line of How to Fight ends in a colon.
    let state = in_world();
    let h = opened(&state, Tab::AutoCombat);
    let said = &h.ui.windows.automation.texts;
    assert!(said.iter().any(|t| t == "No monster rules."), "{said:#?}");
    for t in said {
        assert!(!t.trim_end().ends_with(':'), "{t:?} ends in a colon");
    }
}
