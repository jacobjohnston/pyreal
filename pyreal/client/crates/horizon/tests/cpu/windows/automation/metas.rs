//! The Metas tab and what a switch keeps on: a kept row's link and "for Auto-Combat", a resting
//! row's line, Where to Hunt set by the meta, the meta's report before it runs, its states and
//! what its state waits on while it runs, and the tab's requests.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, FeatureView, MetaRequest, MetaRule, MetaState, MetasView, Tab,
};
use pyreal_plugin_api::BotFeature;

use super::{click, in_world, opened, texts};
use crate::Harness;

fn running(doing: &str) -> FeatureView {
    FeatureView {
        on: true,
        doing: Some(doing.into()),
        ..FeatureView::default()
    }
}

/// A meta chosen, read, and off.
pub(crate) fn chosen() -> MetasView {
    MetasView {
        files: vec![
            ("Colier Mines Hunt.af".into(), "Colier Mines Hunt".into(), 6),
            ("Lugian Citadel.met".into(), "Lugian Citadel".into(), 11),
        ],
        chosen: Some("Colier Mines Hunt.af".into()),
        name: Some("Colier Mines Hunt".into()),
        status: "Off. Turning it on keeps Auto-Combat, Auto-Heal and Auto-Buff on with it.".into(),
        report: vec![
            "Read Colier Mines Hunt.af".into(),
            "6 states and 22 rules. One rule is turned off in the file.".into(),
            "It lets Auto-Combat and Auto-Loot work or rest, and walks 2 routes kept in the file: Colier Loop and To Mine Vendor.".into(),
            "On this server everything it uses is allowed.".into(),
            "Nothing runs until you turn it on.".into(),
        ],
        ..MetasView::default()
    }
}

/// The same meta on, in state Hunt.
pub(crate) fn hunting() -> MetasView {
    MetasView {
        on: true,
        status: "In state Hunt for 4 minutes. Last, it went to state Hunt because no buff was due."
            .into(),
        states: ["Default", "Buff", "Hunt", "Sell"]
            .iter()
            .map(|s| MetaState {
                name: (*s).into(),
                rules: 3,
                now: *s == "Hunt",
                when: if *s == "Hunt" {
                    "Now".into()
                } else {
                    "Last here 6 minutes ago".into()
                },
            })
            .collect(),
        waiting: vec![
            MetaRule {
                words: "Always: Walk the route Colier Loop.".into(),
                ran: true,
                ..MetaRule::default()
            },
            MetaRule {
                words: "When pack slots are at most 3, go to state Sell.".into(),
                reading: Some("Now 41.".into()),
                ..MetaRule::default()
            },
            MetaRule {
                words: "When a Yes or No window opens, type /say yes.".into(),
                cannot: true,
                ..MetaRule::default()
            },
        ],
        last_rule: Some("Last rule run: walk the route Colier Loop, 4 minutes ago.".into()),
        ..chosen()
    }
}

fn metas_tab(view: MetasView) -> (Harness, pyreal_horizon::ui::game::GameState) {
    let state = in_world();
    let mut h = opened(&state, Tab::Metas);
    h.ui.windows.automation.view.metas = Some(view);
    h.frame(&state);
    h.frame(&state);
    (h, state)
}

fn asked(h: &Harness) -> Vec<AutomationRequest> {
    h.ui.windows.automation.requests().to_vec()
}

#[test]
fn the_metas_tab_comes_after_auto_combat_and_keeps_its_saved_number() {
    let i = |t: Tab| Tab::ALL.iter().position(|x| *x == t).expect("a tab");
    assert_eq!(i(Tab::Metas), i(Tab::AutoCombat) + 1);
    assert_eq!(Tab::Metas.saved(), 7);
    assert_eq!(Tab::from_saved(7), Some(Tab::Metas));
    assert_eq!(Tab::from_saved(6), Some(Tab::CommandButtons));
}

#[test]
fn a_kept_row_shows_a_link_and_for_auto_combat_and_a_click_says_why() {
    let state = in_world();
    let mut h = opened(&state, Tab::PlayAssistance);
    {
        let v = &mut h.ui.windows.automation.view;
        v.features.insert(
            BotFeature::Vitals,
            FeatureView {
                kept_for: Some("Auto-Combat".into()),
                ..running("Every vital it watches is above its line.")
            },
        );
        v.features.insert(
            BotFeature::Loot,
            FeatureView {
                resting: Some("Resting: the meta's state Sell turned looting off.".into()),
                ..running("Looting Drudge Prowler.")
            },
        );
    }
    h.frame(&state);
    h.frame(&state);
    let shown = texts(&h);
    assert!(shown.iter().any(|t| t == "for Auto-Combat"), "{shown:?}");
    let loot =
        h.ui.windows
            .automation
            .row_lines
            .iter()
            .find(|(n, _)| n == "Auto-Loot")
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
    assert_eq!(
        loot.first().map(String::as_str),
        Some("Resting: the meta's state Sell turned looting off.")
    );
    let said = click(&mut h, &state, "switch Auto-Heal");
    assert!(
        said.iter()
            .any(|r| matches!(r, UiRequest::DisplayChatText { text, .. }
            if text == "Auto-Combat keeps this on. Turn Auto-Combat off first.")),
        "{said:?}"
    );
    assert!(
        !asked(&h)
            .iter()
            .any(|r| matches!(r, AutomationRequest::Switch { .. })),
        "a kept switch asks nothing"
    );
}

#[test]
fn where_to_hunt_says_the_meta_chooses_and_greys_the_route() {
    let state = in_world();
    let mut h = opened(&state, Tab::AutoCombat);
    h.ui.windows.automation.view.combat.hunt.meta_says = Some(
        "The meta chooses where to hunt. Now: the route Colier Loop, from its state Hunt.".into(),
    );
    h.ui.windows.automation.view.combat.hunt.routes = vec!["Colier Loop.nav".into()];
    h.frame(&state);
    h.frame(&state);
    let shown = texts(&h);
    assert!(shown
        .iter()
        .any(|t| t.starts_with("The meta chooses where to hunt.")));
    assert!(shown.iter().any(|t| t == "Set by the meta"));
}

#[test]
fn a_chosen_meta_shows_its_report_and_its_switch_turns_it_on() {
    let (mut h, state) = metas_tab(chosen());
    let shown = texts(&h);
    assert!(shown.iter().any(|t| t == "Meta: Colier Mines Hunt"));
    assert!(shown
        .iter()
        .any(|t| t == "Nothing runs until you turn it on."));
    assert!(
        !shown.iter().any(|t| t == "States"),
        "no states before it runs"
    );
    click(&mut h, &state, "switch Meta");
    assert!(asked(&h).contains(&AutomationRequest::Meta(MetaRequest::Switch(true))));
}

#[test]
fn choose_a_meta_lists_the_folder_and_asks_for_the_one_clicked() {
    let (mut h, state) = metas_tab(chosen());
    click(&mut h, &state, "Choose a Meta");
    let shown = texts(&h);
    assert!(shown.iter().any(|t| t == "11 states"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "Open the Metas Folder"));
    click(&mut h, &state, "meta Lugian Citadel.met");
    assert!(
        asked(&h).contains(&AutomationRequest::Meta(MetaRequest::Choose(
            "Lugian Citadel.met".into()
        )))
    );
    click(&mut h, &state, "Add a Meta File");
    assert!(
        h.ui.windows.automation.metas.pick,
        "the client opens the file window"
    );
}

#[test]
fn an_empty_folder_says_how_to_bring_metas_in() {
    let (h, _) = metas_tab(MetasView::default());
    let shown = texts(&h);
    assert!(shown.iter().any(|t| {
        t
        == "No metas yet. Add a .met or .af file, or bring a VTank folder in with Import Settings."
    }));
    assert!(shown.iter().any(|t| t == "No meta chosen"));
}

#[test]
fn a_running_meta_shows_its_states_and_what_its_state_waits_on() {
    let (mut h, state) = metas_tab(hunting());
    let shown = texts(&h);
    for t in [
        "States",
        "Waiting on, in Hunt",
        "When pack slots are at most 3, go to state Sell.",
        "Now 41.",
        "Last rule run: walk the route Colier Loop, 4 minutes ago.",
    ] {
        assert!(shown.iter().any(|s| s == t), "{t}: {shown:?}");
    }
    assert!(
        !shown.iter().any(|t| t == "Check Once"),
        "only while paused"
    );
    click(&mut h, &state, "state Sell");
    assert!(texts(&h).iter().any(|t| t == "Rules in Sell"));
    click(&mut h, &state, "Go to This State");
    assert!(asked(&h).contains(&AutomationRequest::Meta(MetaRequest::GoTo("Sell".into()))));
}

#[test]
fn check_once_shows_while_automation_is_paused() {
    let (mut h, state) = metas_tab(MetasView {
        paused: true,
        warning: Some("Paused from the chat's Automation tab.".into()),
        ..hunting()
    });
    assert!(texts(&h)
        .iter()
        .any(|t| t == "Paused from the chat's Automation tab."));
    click(&mut h, &state, "Check Once");
    assert!(asked(&h).contains(&AutomationRequest::Meta(MetaRequest::CheckOnce)));
}
