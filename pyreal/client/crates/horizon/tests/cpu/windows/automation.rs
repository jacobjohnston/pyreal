//! The Automation window: the three ways in, every tab, every feature row in each of its four
//! states (the gate's three, and Unknown where no published rule covers the feature), Server Rules
//! with and without the world's rules, a refused switch, the chat's Pause glyph, Stop All and Panic
//! each asking once, the window's place kept per character, and every line it shows held to the
//! interface's text rules.

use std::collections::BTreeMap;
use std::sync::Arc;

use pyreal_client_contract::actions::names::enum_name_for_action;
use pyreal_client_contract::actions::pyreal::{
    AUTOMATION_PANIC, STOP_ALL_AUTOMATION, TOGGLE_AUTOMATION,
};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::chat::automation_tab::{self, GLYPH};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::{
    self, AutomationRequest, FeatureView, LogKind, LogLine, RowToggle, RunState, Tab,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_plugin_api::{BotFeature, BotRule, PolicyOrigin, PolicySource, WorldPolicy};

use crate::Harness;

pub(crate) mod combat;
pub(crate) mod files;
mod follow;
pub(crate) mod metas;
mod rows;

const WALL: u64 = 1_800_000_000;
const NOTE: &str = "Automation is fine while you are at the keyboard. One character at a time.";
const RULES_URL: &str = "https://thistledown.example/rules";

pub(crate) fn in_world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        world: Some("Thistledown".into()),
        wall: WALL,
        ..GameState::default()
    }
}

/// A world whose `[bots]` table gives each of `rules`, its words and its link, read from its
/// server a minute ago. It has no `[automation]` table or `[bots]` default, so a feature it does
/// not name reads Unknown.
pub(crate) fn ruled(rules: &[(BotFeature, BotRule)]) -> GameState {
    let mut policy = WorldPolicy::unpublished();
    policy.published = true;
    for (f, r) in rules {
        policy.bots.rules.insert(f.key().to_owned(), *r);
    }
    policy.notes = Some(NOTE.into());
    policy.notes_url = Some(RULES_URL.into());
    GameState {
        world_policy: Arc::new(policy),
        policy_origin: Arc::new(PolicyOrigin::new(
            PolicySource::Server,
            None,
            Some(WALL - 60),
        )),
        ..in_world()
    }
}

/// Every feature at `rule`.
fn all_at(rule: BotRule) -> GameState {
    let rules: Vec<_> = BotFeature::ALL.iter().map(|f| (*f, rule)).collect();
    ruled(&rules)
}

fn labels(h: &Harness) -> Vec<String> {
    h.ui.windows
        .automation
        .controls
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

/// Every line the window showed this frame, its tooltips' too, and each row's info tooltip.
pub(crate) fn texts(h: &Harness) -> Vec<String> {
    let a = &h.ui.windows.automation;
    a.texts
        .iter()
        .chain(a.row_details.iter().flat_map(|(_, d)| d))
        .cloned()
        .collect()
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .automation
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(h)))
        .1
}

/// Point at the middle of `label` and draw a frame there.
pub(crate) fn hover(h: &mut Harness, state: &GameState, label: &str) {
    let r = control(h, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.frame(state);
}

/// Click the middle of `r`; the game's requests the click and the frames after it made.
pub(crate) fn click_rect(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut requests = h.frame(state).requests;
    h.press();
    requests.extend(h.frame(state).requests);
    h.release();
    requests.extend(h.frame(state).requests);
    requests.extend(h.frame(state).requests);
    requests
}

/// Click `label`; the game's requests the click and the frames after it made.
pub(crate) fn click(h: &mut Harness, state: &GameState, label: &str) -> Vec<UiRequest> {
    let r = control(h, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut requests = h.frame(state).requests;
    h.press();
    requests.extend(h.frame(state).requests);
    h.release();
    requests.extend(h.frame(state).requests);
    requests.extend(h.frame(state).requests);
    requests
}

/// The window opened by its key, at `tab`.
pub(crate) fn opened(state: &GameState, tab: Tab) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.input.actions.push(TOGGLE_AUTOMATION.0);
    h.frame(state);
    h.frame(state);
    assert!(h.ui.windows.is_open(WindowId::Automation));
    if tab != Tab::PlayAssistance {
        click(&mut h, state, &format!("tab {}", tab.name()));
    }
    assert_eq!(h.ui.windows.automation.tab, tab);
    h.move_to(0.0, 0.0);
    h.frame(state);
    h
}

/// The chip a row shows.
pub(crate) fn chip(h: &mut Harness, state: &GameState, f: BotFeature) -> String {
    hover(h, state, &format!("chip {}", f.name()));
    let shown = texts(h);
    ["Allowed", "Unknown", "At the keyboard", "Not allowed"]
        .into_iter()
        .find(|c| {
            let at = shown
                .iter()
                .position(|t| t == f.name())
                .expect("the row's name");
            shown.get(at + 1).is_some_and(|t| t == c)
        })
        .unwrap_or_else(|| panic!("no chip after {} in {shown:?}", f.name()))
        .to_owned()
}

#[test]
fn the_key_the_system_menu_and_the_open_name_each_reach_the_window() {
    let state = in_world();
    let mut h = opened(&state, Tab::PlayAssistance);
    // The key again shuts it.
    h.input.actions.push(TOGGLE_AUTOMATION.0);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Automation));
    assert_eq!(
        WindowId::from_name("automation"),
        Some(WindowId::Automation)
    );
    assert_eq!(
        pyreal_horizon::ui::hud::window_key_action(WindowId::Automation),
        Some(TOGGLE_AUTOMATION.0)
    );
    for a in [TOGGLE_AUTOMATION, STOP_ALL_AUTOMATION, AUTOMATION_PANIC] {
        assert!(pyreal_horizon::ui::takes_action(a.0), "{a:?}");
    }
    assert_eq!(enum_name_for_action(TOGGLE_AUTOMATION), "ToggleAutomation");
    assert_eq!(
        enum_name_for_action(STOP_ALL_AUTOMATION),
        "StopAllAutomation"
    );
    assert_eq!(enum_name_for_action(AUTOMATION_PANIC), "AutomationPanic");
}

#[test]
fn each_tab_shows_its_own_features_and_the_others_their_pages() {
    let state = ruled(&[]);
    let mut h = opened(&state, Tab::PlayAssistance);
    for tab in Tab::ALL {
        click(&mut h, &state, &format!("tab {}", tab.name()));
        h.move_to(0.0, 0.0);
        h.frame(&state);
        assert_eq!(h.ui.windows.automation.tab, tab);
        let shown = labels(&h);
        let switches: Vec<&str> = shown
            .iter()
            .filter_map(|l| l.strip_prefix("switch "))
            .collect();
        let mut want: Vec<&str> = tab.features().iter().map(|f| f.name()).collect();
        if tab == Tab::Metas {
            want.push("Meta");
        }
        assert_eq!(switches, want, "{tab:?}");
        let said = texts(&h);
        match tab {
            Tab::ServerRules => {
                assert!(said.contains(&"Rules for Automation on Thistledown".to_owned()));
                let rules = shown.iter().filter(|l| l.starts_with("rule ")).count();
                assert_eq!(rules, BotFeature::ALL.len());
            }
            Tab::Log => assert!(
                said.contains(&"Nothing has run yet. What automation does shows here.".to_owned()),
                "{said:?}"
            ),
            Tab::CommandButtons => assert!(h
                .ui
                .windows
                .buttons_controls
                .iter()
                .any(|(l, _)| l == "Edit")),
            _ => {
                assert!(
                    said[0].starts_with("Rules for automation on Thistledown: from this server"),
                    "{said:?}"
                );
                for f in tab.features() {
                    assert!(said.contains(&automation::description(*f).to_owned()));
                }
            }
        }
    }
}

/// The tabs with feature rows.
const FEATURE_TABS: [Tab; 4] = [
    Tab::PlayAssistance,
    Tab::BuffOthers,
    Tab::Shop,
    Tab::AutoCombat,
];

#[test]
fn every_feature_row_shows_each_of_the_four_states() {
    for tab in FEATURE_TABS {
        for (rule, want) in [
            (None, "Unknown"),
            (Some(BotRule::Allow), "Allowed"),
            (Some(BotRule::Attended), "At the keyboard"),
            (Some(BotRule::Deny), "Not allowed"),
        ] {
            let state = rule.map_or_else(in_world, all_at);
            let mut h = opened(&state, tab);
            for f in tab.features() {
                // Kept to the keyboard, hunting while away can't run at all.
                let want = if f.runs_unattended() && rule == Some(BotRule::Attended) {
                    "Not allowed"
                } else {
                    want
                };
                assert_eq!(chip(&mut h, &state, *f), want, "{f:?} at {rule:?}");
            }
            h.move_to(0.0, 0.0);
            h.frame(&state);
            let said = texts(&h);
            match rule {
                // Neither row says anything for its state; the head says where the rules are from.
                None | Some(BotRule::Allow) => {
                    assert!(
                        !said[1..].iter().any(|t| t.starts_with("This server")),
                        "{said:?}"
                    );
                }
                Some(BotRule::Attended) => {
                    let f = tab.features()[0];
                    let line = format!(
                        "This server allows {} only while you are at the keyboard. It pauses \
                         after 10 minutes with no key or click.",
                        f.name()
                    );
                    assert!(said.contains(&line), "{said:?}");
                }
                Some(BotRule::Deny) => {
                    let f = tab.features()[0];
                    assert!(said.contains(&format!("This server does not allow {}.", f.name())));
                    assert!(said.contains(&format!("Thistledown says: \"{NOTE}\"")));
                }
            }
        }
    }
}

#[test]
fn one_world_can_hold_all_four_states_at_once_and_a_child_follows_its_parent() {
    let state = ruled(&[
        (BotFeature::SelfBuff, BotRule::Allow),
        (BotFeature::VendorTrip, BotRule::Attended),
        (BotFeature::Follow, BotRule::Deny),
        (BotFeature::Combat, BotRule::Deny),
    ]);
    let mut h = opened(&state, Tab::PlayAssistance);
    assert_eq!(chip(&mut h, &state, BotFeature::SelfBuff), "Allowed");
    assert_eq!(
        chip(&mut h, &state, BotFeature::VendorTrip),
        "At the keyboard"
    );
    assert_eq!(chip(&mut h, &state, BotFeature::Follow), "Not allowed");
    assert_eq!(chip(&mut h, &state, BotFeature::Loot), "Unknown");
    // Hunting a route runs inside Auto-Combat, which the world refuses.
    click(&mut h, &state, "tab Auto-Combat");
    assert_eq!(chip(&mut h, &state, BotFeature::CombatRoute), "Not allowed");
    assert!(texts(&h).contains(&"This server does not allow Auto-Combat.".to_owned()));
}

const NO_RULES: &str = "This server has not published rules for automation. Every feature reads \
                        Unknown and can be used.";

#[test]
fn a_world_with_no_rules_says_so_and_every_feature_reads_unknown() {
    let state = in_world();
    let mut h = opened(&state, Tab::ServerRules);
    let said = texts(&h);
    let none = NO_RULES;
    assert!(said.contains(&none.to_owned()), "{said:?}");
    assert!(said.contains(
        &"Where rules can come from: this server, the world list, the server's welcome \
          message, or Pyreal's list of server rules."
            .to_owned()
    ));
    for f in BotFeature::ALL {
        let at = said.iter().position(|t| t == f.name()).expect("a row");
        assert_eq!(said[at + 1], "Unknown", "{f:?}");
    }
    assert!(!labels(&h).contains(&"Read the server's rules".to_owned()));
    // A rule's tooltip says what the feature does, then what Unknown means.
    hover(&mut h, &state, "rule Auto-Buff");
    let tip = h.ui.windows.tip().cloned().expect("a tooltip");
    assert_eq!(tip.0, "Auto-Buff");
    assert_eq!(
        tip.1,
        [
            automation::description(BotFeature::SelfBuff).to_owned(),
            "This server has not published a rule for Auto-Buff, so Pyreal can't tell whether it \
             allows it. You can use it. Check the server's own rules before you leave it running."
                .to_owned(),
        ]
    );
    // Every feature tab says the same at its head, every row is Unknown, and each chip's tooltip
    // says what that means and that a click turns it on, or that it isn't in this version yet.
    for tab in FEATURE_TABS {
        click(&mut h, &state, &format!("tab {}", tab.name()));
        h.move_to(0.0, 0.0);
        h.frame(&state);
        assert_eq!(texts(&h)[0], none);
        for f in tab.features() {
            assert_eq!(chip(&mut h, &state, *f), "Unknown", "{f:?}");
            let tip = h.ui.windows.tip().cloned().expect("a tooltip");
            assert_eq!(tip.0, f.name());
            assert_eq!(
                tip.1,
                [
                    automation::unknown_tip(*f),
                    if automation::built(*f) {
                        "Click to turn it on.".to_owned()
                    } else {
                        automation::NOT_BUILT_TIP.to_owned()
                    }
                ],
                "{f:?}"
            );
        }
    }
}

/// A world whose rules cover some features: what it names reads its rule, the rest Unknown; with
/// a `[bots]` default, or with an `[automation]` table for the features that act in a domain,
/// nothing it covers reads Unknown.
#[test]
fn a_partly_covered_world_reads_unknown_only_where_no_published_rule_covers_a_feature() {
    let named = [
        (BotFeature::Loot, BotRule::Allow),
        (BotFeature::Follow, BotRule::Deny),
        (BotFeature::BuffBot, BotRule::Allow),
        (BotFeature::Combat, BotRule::Attended),
    ];
    let partly = ruled(&named);
    let want = |f: BotFeature| match f {
        BotFeature::Loot | BotFeature::BuffBot => "Allowed",
        BotFeature::Follow => "Not allowed",
        BotFeature::Combat | BotFeature::CombatRoute | BotFeature::CombatRoam => "At the keyboard",
        // Auto-Combat is kept to the keyboard and hunting while away has no rule of its own.
        BotFeature::CombatUnattended => "Not allowed",
        _ => "Unknown",
    };
    for tab in FEATURE_TABS {
        let mut h = opened(&partly, tab);
        for f in tab.features() {
            assert_eq!(chip(&mut h, &partly, *f), want(*f), "{f:?}");
        }
    }
    let mut h = opened(&partly, Tab::ServerRules);
    let said = texts(&h);
    for f in BotFeature::ALL {
        let at = said.iter().position(|t| t == f.name()).expect("a row");
        assert_eq!(said[at + 1], want(f), "{f:?}");
    }
    // A `[bots]` default covers every feature.
    let mut policy = (*partly.world_policy).clone();
    policy.bots.default_published = true;
    let defaulted = GameState {
        world_policy: Arc::new(policy),
        ..partly.clone()
    };
    h.frame(&defaulted);
    let said = texts(&h);
    assert!(!said.contains(&"Unknown".to_owned()), "{said:?}");
    // An `[automation]` table covers every feature that acts in a domain.
    let mut policy = (*partly.world_policy).clone();
    policy.automation_published = true;
    let domains = GameState {
        world_policy: Arc::new(policy),
        ..partly.clone()
    };
    h.frame(&domains);
    let said = texts(&h);
    for f in BotFeature::ALL {
        let at = said.iter().position(|t| t == f.name()).expect("a row");
        let unknown = f.domains().is_empty() && want(f) == "Unknown";
        assert_eq!(
            said[at + 1] == "Unknown",
            unknown,
            "{f:?}: {}",
            said[at + 1]
        );
    }
}

#[test]
fn an_unknown_switch_still_turns_its_feature_on_and_off() {
    let state = in_world();
    let mut h = opened(&state, Tab::PlayAssistance);
    assert_eq!(chip(&mut h, &state, BotFeature::SelfBuff), "Unknown");
    assert!(click(&mut h, &state, "switch Auto-Buff").is_empty());
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Switch {
            feature: BotFeature::SelfBuff,
            on: true
        }]
    );
    hover(&mut h, &state, "switch Auto-Buff");
    let tip = h.ui.windows.tip().cloned().expect("a tooltip");
    assert_eq!(
        tip.1.last().map(String::as_str),
        Some("Click to turn it off.")
    );
    click(&mut h, &state, "switch Auto-Buff");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Switch {
            feature: BotFeature::SelfBuff,
            on: false
        }]
    );
    click(&mut h, &state, "tab Buff Others");
    click(&mut h, &state, "switch Buff Others");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Switch {
            feature: BotFeature::BuffBot,
            on: true
        }]
    );
}

#[test]
fn server_rules_names_each_feature_with_its_state_the_servers_words_and_where_they_came_from() {
    let state = ruled(&[
        (BotFeature::VendorTrip, BotRule::Attended),
        (BotFeature::CombatUnattended, BotRule::Deny),
    ]);
    let mut h = opened(&state, Tab::ServerRules);
    let said = texts(&h);
    assert!(said.contains(&"Rules for Automation on Thistledown".to_owned()));
    let from = said
        .iter()
        .find(|t| t.starts_with("From this server, read at "))
        .unwrap_or_else(|| panic!("{said:?}"));
    assert!(from.ends_with(" AM.") || from.ends_with(" PM."), "{from}");
    assert!(said.contains(&format!("\"{NOTE}\"")));
    let state_of = |f: BotFeature| {
        let at = said.iter().position(|t| t == f.name()).expect("a row");
        said[at + 1].clone()
    };
    assert_eq!(state_of(BotFeature::SelfBuff), "Unknown");
    assert_eq!(state_of(BotFeature::VendorTrip), "At the keyboard");
    assert_eq!(state_of(BotFeature::CombatUnattended), "Not allowed");
    assert!(said
        .iter()
        .any(|t| t.starts_with("At the keyboard means you pressed a key")));
    // The link asks the player before anything opens it, once.
    let asked = click(&mut h, &state, "Read the server's rules");
    assert_eq!(asked, [UiRequest::ChatLinkClicked(RULES_URL.into())]);
    // Each source says itself; a document that could not be read says so.
    for (source, says) in [
        (PolicySource::WorldList, "From the world list"),
        (
            PolicySource::WelcomeMessage,
            "From this server's welcome message",
        ),
        (
            PolicySource::KnownServers {
                checked: "2026-11-30".into(),
            },
            "From Pyreal's list of server rules, checked 2026-11-30",
        ),
    ] {
        let s = GameState {
            policy_origin: Arc::new(PolicyOrigin::new(source, None, Some(WALL - 4 * 86_400))),
            ..state.clone()
        };
        h.frame(&s);
        let line = format!("{says}, read 4 days ago.");
        assert!(texts(&h).contains(&line), "{:?}", texts(&h));
    }
    let mut refused = PolicyOrigin::new(PolicySource::Server, None, Some(WALL));
    refused.refused = Some("a bad value".into());
    let s = GameState {
        world_policy: Arc::new(WorldPolicy::unpublished()),
        policy_origin: Arc::new(refused),
        ..state.clone()
    };
    h.frame(&s);
    let said = texts(&h);
    assert!(said.contains(
        &"This server's rules for automation could not be read. Every feature reads Unknown and \
          can be used."
            .to_owned()
    ));
    let at = said.iter().position(|t| t == "Auto-Buff").expect("a row");
    assert_eq!(said[at + 1], "Unknown");
}

#[test]
fn a_refused_switch_is_greyed_quotes_the_server_in_its_tip_and_a_click_starts_nothing() {
    let state = ruled(&[(BotFeature::Follow, BotRule::Deny)]);
    let mut h = opened(&state, Tab::PlayAssistance);
    hover(&mut h, &state, "switch Follow and Assist");
    let tip = h.ui.windows.tip().cloned().expect("a tooltip");
    assert_eq!(tip.0, "Follow and Assist");
    assert_eq!(
        tip.1,
        [
            "This server does not allow Follow and Assist.".to_owned(),
            format!("Thistledown says: \"{NOTE}\""),
        ]
    );
    let requests = click(&mut h, &state, "switch Follow and Assist");
    assert!(h.ui.windows.automation.requests().is_empty());
    assert!(!h
        .ui
        .windows
        .automation
        .view
        .features
        .get(&BotFeature::Follow)
        .is_some_and(|f| f.on));
    // The click answers in chat with the same sentence.
    assert!(
        matches!(&requests[..], [UiRequest::DisplayChatText { text, .. }]
            if text == "This server does not allow Follow and Assist."),
        "{requests:?}"
    );
    // The row's own link to the server's rules.
    let asked = click(&mut h, &state, "Read the server's rules");
    assert_eq!(asked, [UiRequest::ChatLinkClicked(RULES_URL.into())]);
}

#[test]
fn an_allowed_switch_asks_once_to_turn_on_and_once_to_turn_off_and_says_what_it_is_doing() {
    let state = ruled(&[(BotFeature::VendorTrip, BotRule::Attended)]);
    let mut h = opened(&state, Tab::PlayAssistance);
    assert!(click(&mut h, &state, "switch Auto-Buff").is_empty());
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Switch {
            feature: BotFeature::SelfBuff,
            on: true
        }]
    );
    click(&mut h, &state, "switch Auto-Buff");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Switch {
            feature: BotFeature::SelfBuff,
            on: false
        }]
    );
    // An attended feature turns on as an allowed one does.
    click(&mut h, &state, "switch Auto-Sell");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Switch {
            feature: BotFeature::VendorTrip,
            on: true
        }]
    );
    // What a running feature is doing shows on its row, only while it is on.
    let doing = "Running. Next is Strength Self VII in 4 minutes.";
    h.ui.windows.automation.view.features.insert(
        BotFeature::SelfBuff,
        FeatureView {
            on: true,
            doing: Some(doing.into()),
            ..FeatureView::default()
        },
    );
    h.frame(&state);
    assert!(texts(&h).contains(&doing.to_owned()));
    h.ui.windows
        .automation
        .view
        .features
        .get_mut(&BotFeature::SelfBuff)
        .expect("the view")
        .on = false;
    h.frame(&state);
    assert!(!texts(&h).contains(&doing.to_owned()));
}

#[test]
fn pause_resume_stop_all_and_panic_each_ask_exactly_once() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.ui.options.automation_menu = true;
    h.ui.hud.log.automations_on = true;
    h.frame(&state);
    h.ui.windows.automation.view.features.insert(
        BotFeature::SelfBuff,
        FeatureView {
            on: true,
            ..FeatureView::default()
        },
    );
    h.ui.windows.automation.view.run = RunState::Running;
    h.frame(&state);
    let tab =
        h.ui.hud
            .log
            .control("Automation")
            .expect("the Automation tab");
    click_rect(&mut h, &state, tab);
    for (run, want) in [
        (RunState::Running, AutomationRequest::Pause),
        (RunState::HeldByControls, AutomationRequest::Pause),
        (RunState::Paused, AutomationRequest::Resume),
    ] {
        h.ui.windows.automation.view.run = run;
        h.frame(&state);
        let glyph = h.ui.hud.log.control(GLYPH).expect("the glyph");
        let game = click_rect(&mut h, &state, glyph);
        for _ in 0..30 {
            h.frame(&state);
        }
        assert_eq!(h.ui.windows.automation.take_requests(), [want], "{run:?}");
        // The click goes to the glyph, never the world.
        assert!(game.is_empty(), "{game:?}");
    }
    // Stopped with nothing left on: the glyph opens the window where features are switched on.
    h.ui.windows.automation.view.features.clear();
    h.ui.windows.automation.view.run = RunState::Stopped;
    h.frame(&state);
    let glyph = h.ui.hud.log.control(GLYPH).expect("the glyph");
    click_rect(&mut h, &state, glyph);
    assert!(h.ui.windows.automation.take_requests().is_empty());
    assert!(h.ui.windows.is_open(WindowId::Automation));
    assert_eq!(h.ui.windows.automation.tab, Tab::PlayAssistance);
    h.ui.windows.close(WindowId::Automation);
    // The keys, with or without the tab and the window.
    h.ui.windows.automation.view.run = RunState::Off;
    h.move_to(0.0, 0.0);
    for (key, want) in [
        (STOP_ALL_AUTOMATION, AutomationRequest::StopAll),
        (AUTOMATION_PANIC, AutomationRequest::Panic),
    ] {
        h.input.actions.push(key.0);
        h.frame(&state);
        for _ in 0..30 {
            h.frame(&state);
        }
        assert_eq!(h.ui.windows.automation.take_requests(), [want]);
    }
    assert!(!h.ui.windows.is_open(WindowId::Automation));
}

#[test]
fn the_log_shows_what_ran_with_its_time() {
    let state = in_world();
    let mut h = opened(&state, Tab::Log);
    h.ui.windows.automation.view.log = vec![
        LogLine {
            at: WALL - 120,
            kind: LogKind::Plain,
            routine: false,
            text: "Auto-Buff cast Strength Self VII.".into(),
        },
        LogLine {
            at: WALL,
            kind: LogKind::Plain,
            routine: false,
            text: "Auto-Buff stopped because you clicked Stop All.".into(),
        },
    ];
    h.frame(&state);
    let said = texts(&h);
    assert_eq!(
        said,
        [
            automation::LOW_POWER_SWITCH,
            automation::LOW_POWER_NOTE,
            "Client Monitor",
            "Clients",
            automation::AWAY_REPORT,
            "Import Settings",
            "Export Settings",
            "Auto-Buff cast Strength Self VII.",
            "Auto-Buff stopped because you clicked Stop All."
        ]
    );
}

#[test]
fn a_long_log_shows_its_newest_line_and_stays_where_the_player_scrolled() {
    let state = in_world();
    let mut h = opened(&state, Tab::Log);
    let line = |n: u64| LogLine {
        at: WALL - 600 + n,
        kind: LogKind::Plain,
        routine: false,
        text: format!("Line {n}."),
    };
    h.ui.windows.automation.view.log = (0..60).map(line).collect();
    h.frame(&state);
    let said = texts(&h);
    assert!(said.contains(&"Line 59.".to_owned()), "{said:?}");
    assert!(!said.contains(&"Line 0.".to_owned()));
    // The wheel over the log scrolls it back, and a new line leaves it there.
    let w =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Automation)
            .map(|(_, r)| r)
            .expect("open");
    h.move_to(w.x + w.w / 2.0, w.y + w.h / 2.0);
    for _ in 0..40 {
        h.input.wheel = 1.0;
        h.frame(&state);
    }
    assert!(texts(&h).contains(&"Line 0.".to_owned()), "{:?}", texts(&h));
    h.ui.windows.automation.view.log.push(line(60));
    h.frame(&state);
    assert!(texts(&h).contains(&"Line 0.".to_owned()));
    assert!(!texts(&h).contains(&"Line 60.".to_owned()));
}

#[test]
fn the_window_comes_back_where_the_character_left_it_on_its_tab() {
    let dir = std::env::temp_dir().join(format!("pyreal-automation-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a settings folder");
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.clone());
    h.frame(&state);
    h.input.actions.push(TOGGLE_AUTOMATION.0);
    h.frame(&state);
    h.frame(&state);
    click(&mut h, &state, "tab Server Rules");
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Automation)
            .map(|(_, r)| r)
            .expect("the window is open");
    h.move_to(r.x + r.w / 2.0, r.y + 12.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(r.x + r.w / 2.0 - 120.0, r.y + 62.0);
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.frame(&state);
    let moved =
        h.ui.windows
            .state(WindowId::Automation)
            .pos
            .expect("placed");
    assert_eq!(moved, (r.x - 120.0, r.y + 50.0));
    let text =
        std::fs::read_to_string(dir.join(automation::file_name(&state.address, &state.name)))
            .expect("the character's file");
    assert!(
        text.contains("shown\tyes") && text.contains("tab\t4"),
        "{text}"
    );

    let mut again = Harness::with_built_in_art();
    again.ui.hud.settings_dir = Some(dir.clone());
    again.frame(&state);
    again.frame(&state);
    assert!(again.ui.windows.is_open(WindowId::Automation));
    assert_eq!(
        again.ui.windows.state(WindowId::Automation).pos,
        Some(moved)
    );
    assert_eq!(again.ui.windows.automation.tab, Tab::ServerRules);
    // Another character has its own place: closed, at the default.
    let other = GameState {
        name: "Someone Else".into(),
        ..in_world()
    };
    let mut theirs = Harness::with_built_in_art();
    theirs.ui.hud.settings_dir = Some(dir.clone());
    theirs.frame(&other);
    assert!(!theirs.ui.windows.is_open(WindowId::Automation));
    // Shut, it stays shut for the first character.
    again.input.actions.push(TOGGLE_AUTOMATION.0);
    again.frame(&state);
    again.frame(&state);
    let mut third = Harness::with_built_in_art();
    third.ui.hud.settings_dir = Some(dir.clone());
    third.frame(&state);
    third.frame(&state);
    assert!(!third.ui.windows.is_open(WindowId::Automation));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Why `text` breaks the interface's text rules: an em-dash or en-dash, contrast framing, or a
/// thing named by its unit alone.
pub(crate) fn breaks_text_rules(text: &str) -> Option<&'static str> {
    let lower = format!(" {} ", text.to_lowercase());
    if text.contains('\u{2014}') || text.contains('\u{2013}') || text.contains(" - ") {
        return Some("a dash");
    }
    for frame in [", not ", " rather than ", " instead of ", " but not "] {
        if lower.contains(frame) {
            return Some("contrast framing");
        }
    }
    for unit in [
        "(m)", "(s)", "(%)", "(min)", "(sec)", "(h)", "%", " min ", " mins ", " sec ", " secs ",
        " hr ", " hrs ", " ms ", " m.", " s.",
    ] {
        if lower.contains(unit) {
            return Some("a unit for a name");
        }
    }
    None
}

#[test]
fn every_line_the_window_and_the_automation_tab_show_follows_the_text_rules() {
    let mut all: Vec<String> = Vec::new();
    let mixed = ruled(&[
        (BotFeature::VendorTrip, BotRule::Attended),
        (BotFeature::Follow, BotRule::Deny),
        (BotFeature::Shop, BotRule::Attended),
        (BotFeature::ShopAdvertise, BotRule::Deny),
        (BotFeature::CombatUnattended, BotRule::Deny),
    ]);
    let states = [
        in_world(),
        all_at(BotRule::Allow),
        all_at(BotRule::Attended),
        all_at(BotRule::Deny),
        mixed,
    ];
    for state in &states {
        let mut h = opened(state, Tab::PlayAssistance);
        for tab in Tab::ALL {
            click(&mut h, state, &format!("tab {}", tab.name()));
            h.move_to(0.0, 0.0);
            h.frame(state);
            all.extend(texts(&h));
            // Every tooltip of the tab.
            let tips: Vec<String> = labels(&h)
                .into_iter()
                .filter(|l| {
                    l.starts_with("switch ") || l.starts_with("chip ") || l.starts_with("rule ")
                })
                .collect();
            for l in tips {
                let r = control(&h, &l);
                if r.bottom() > h.screen.1 {
                    continue;
                }
                hover(&mut h, state, &l);
                all.extend(texts(&h));
            }
        }
    }
    // The chat's Automation tab: its sentences, the glyph's tooltips and the window's foot.
    all.extend(
        [
            automation_tab::RUNNING,
            automation_tab::PAUSED,
            automation_tab::STOPPED,
            automation_tab::STOPPED_TIP,
            automation_tab::HELD_CONTROLS,
            automation_tab::HELD_AWAY,
            automation_tab::PAUSE_TIP,
            automation_tab::RESUME_TIP,
            automation::FOOT,
            automation::HELD_TIP,
        ]
        .map(str::to_owned),
    );
    all.sort();
    all.dedup();
    assert!(all.len() > 60, "{}", all.len());
    assert!(all.contains(&NO_RULES.to_owned()));
    for f in BotFeature::ALL {
        assert!(all.contains(&automation::unknown_tip(f)), "{f:?}");
    }
    let broken: Vec<(&str, &String)> = all
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(broken.is_empty(), "{broken:#?}");
    // And the key names on the Key Bindings page.
    for a in [TOGGLE_AUTOMATION, STOP_ALL_AUTOMATION, AUTOMATION_PANIC] {
        let name = enum_name_for_action(a);
        let row = pyreal_input::presentation::ROWS
            .iter()
            .find(|r| r.action_name == name)
            .expect("a Key Bindings row");
        assert!(breaks_text_rules(row.label).is_none(), "{}", row.label);
    }
    // The rule catches what it is for.
    assert!(breaks_text_rules("Attack range (m)").is_some());
    assert!(breaks_text_rules("Paused \u{2014} away").is_some());
    assert!(breaks_text_rules("At the keyboard, not away").is_some());
}

/// The view model starts empty: nothing on, nothing running, no log.
#[test]
fn the_view_starts_with_nothing_running() {
    let h = Harness::with_built_in_art();
    let v = &h.ui.windows.automation.view;
    assert!(v.features.is_empty() && v.run == RunState::Off && v.log.is_empty());
    let _: BTreeMap<BotFeature, FeatureView> = BTreeMap::new();
}

// Auto-Buff's row, fed by the engine
// ---------------------------------------------------------------------------------------------

/// Auto-Buff's row and the run as the shell hands them over from the sample engine's status.
/// A feature's row as the shell hands it over.
pub(crate) fn row_of(f: &pyreal_automation::FeatureStatus) -> FeatureView {
    FeatureView {
        on: f.on,
        doing: f.report.doing.clone(),
        warning: f.report.warning,
        detail: f.report.settings.clone(),
        problem: f.report.problem.clone(),
        supplies: f.report.supplies.clone(),
        notes: f.report.notes.clone(),
        holder: None,
        held: false,
        toggles: f
            .report
            .toggles
            .iter()
            .map(|t| RowToggle {
                label: t.label.clone(),
                on: t.on,
                tip: t.tip.clone(),
            })
            .collect(),
        kept_for: f.kept_for.clone(),
        resting: f.resting.clone(),
    }
}

fn from_engine(s: &pyreal_automation::sample::Sample) -> (FeatureView, RunState) {
    let status = s.status();
    let f = status
        .feature(BotFeature::SelfBuff)
        .expect("Auto-Buff's row");
    let row = row_of(f);
    let run = match (f.on, status.paused) {
        (false, _) => RunState::Off,
        (true, true) => RunState::Paused,
        (true, false) => RunState::Running,
    };
    (row, run)
}

/// The window open on Play Assistance in `state` showing the sample engine's Auto-Buff.
pub(crate) fn showing(s: &pyreal_automation::sample::Sample, state: &GameState) -> Harness {
    let mut h = opened(state, Tab::PlayAssistance);
    let (row, run) = from_engine(s);
    h.ui.windows
        .automation
        .view
        .features
        .insert(BotFeature::SelfBuff, row);
    h.ui.windows.automation.view.run = run;
    h.frame(state);
    h.frame(state);
    h
}

const DESCRIPTION: &str = "Keeps your own buffs up and casts each again before it ends.";

#[test]
fn the_auto_buff_row_says_its_profile_what_it_casts_and_how_long_its_components_last() {
    let mut s = pyreal_automation::sample::Sample::new(
        &["Strength Self", "Focus Self", "Willpower Self"],
        400,
    );
    // 100 Hyssops, each of the three level VII casts burning one 0.15 x 300/400 of the time.
    s.character.components.insert(20, 100);
    s.after(0.0);
    let h = showing(&s, &in_world());
    let t = texts(&h);
    for want in [
        "Profile Melee. Rebuff 5 minutes before a buff ends.",
        "Casting Focus Self VII. 2 more to go.",
        "Components for about 296 more rounds.",
    ] {
        assert!(t.contains(&want.to_owned()), "{want} in {t:#?}");
    }
    assert!(
        !t.contains(&DESCRIPTION.to_owned()),
        "its settings take the description's place"
    );
    // Every buff on: what comes next.
    for _ in 0..20 {
        s.serve();
        s.after(1.0);
    }
    let h = showing(&s, &in_world());
    let t = texts(&h);
    for want in [
        "Next is Focus Self VII in 20 minutes.",
        "Components for about 296 more rounds.",
    ] {
        assert!(t.contains(&want.to_owned()), "{want} in {t:#?}");
    }
    for l in &t {
        assert!(breaks_text_rules(l).is_none(), "{l}");
    }
}

/// The Low-Power card carries Auto-Buff's line from the engine: the rounds its components last
/// by how often each burns, as the row says it.
#[test]
fn the_low_power_card_says_how_many_rounds_auto_buffs_components_last() {
    let mut s = pyreal_automation::sample::Sample::new(
        &["Strength Self", "Focus Self", "Willpower Self"],
        400,
    );
    s.character.components.insert(20, 100);
    s.after(0.0);
    for _ in 0..20 {
        s.serve();
        s.after(1.0);
    }
    let mut h = showing(&s, &in_world());
    let state = GameState {
        low_power_for: Some(60.0),
        ..in_world()
    };
    h.frame(&state);
    let card = h.ui.low_power.texts.join(" ");
    assert!(card.contains(BotFeature::SelfBuff.name()), "{card}");
    assert!(
        card.contains(
            "Next is Focus Self VII in 20 minutes. Components for about 296 more rounds."
        ),
        "{card}"
    );
}

#[test]
fn the_auto_buff_row_lists_what_it_skipped_and_why() {
    let mut s =
        pyreal_automation::sample::Sample::new(&["Armor Self", "Frost Bane", "Strength Self"], 400);
    s.character
        .skills
        .get_mut(&pyreal_automation::sample::LIFE)
        .expect("Life Magic")
        .trained = false;
    s.character.components.insert(63, 0);
    s.after(0.0);
    let h = showing(&s, &in_world());
    let t = texts(&h);
    for want in [
        "Frost Bane is not a spell in this world.",
        "Armor Self needs Life Magic, which this character hasn't trained.",
        "Strength Self is skipped because no Red Taper is left.",
    ] {
        assert!(t.contains(&want.to_owned()), "{want} in {t:#?}");
        assert!(breaks_text_rules(want).is_none(), "{want}");
    }
}

#[test]
fn the_auto_buff_row_says_what_worn_items_and_the_items_themselves_already_have() {
    use pyreal_automation::sample::{COAT, SWORD};
    let mut s = pyreal_automation::sample::Sample::new(&["Strength Self", "Impenetrability"], 400);
    // The sword casts Strength Self VII on its wearer; the coat has a stronger Impenetrability.
    s.character.effects.push(pyreal_automation::Effect {
        spell: 7,
        category: 1,
        difficulty: 300,
        left: None,
        source: Some(SWORD),
    });
    if let Some(coat) = s.character.equipped.iter_mut().find(|i| i.id == COAT) {
        coat.appraised = Some(pyreal_automation::Appraised {
            spells: vec![pyreal_automation::ItemSpell {
                spell: 69,
                category: 160,
                difficulty: 400,
            }],
            ago: std::time::Duration::ZERO,
        });
    }
    s.after(0.0);
    let h = showing(&s, &in_world());
    let t = texts(&h);
    for want in [
        "Your Iron Sword covers Strength.",
        "Impenetrability on Chainmail Coat is already on at a higher level.",
    ] {
        assert!(t.contains(&want.to_owned()), "{want} in {t:#?}");
        assert!(breaks_text_rules(want).is_none(), "{want}");
    }
}

#[test]
fn the_auto_buff_row_shows_the_engines_lines_only_while_it_is_on_and_allowed() {
    let mut s = pyreal_automation::sample::Sample::new(&["Strength Self"], 400);
    s.after(0.0);
    let casting = "Casting Strength Self VII.";
    // At the keyboard: what it does, and when it pauses.
    let attended = ruled(&[(BotFeature::SelfBuff, BotRule::Attended)]);
    let h = showing(&s, &attended);
    let t = texts(&h);
    assert!(t.contains(&casting.to_owned()), "{t:#?}");
    assert!(t
        .iter()
        .any(|l| l.contains("only while you are at the keyboard")));
    // Not allowed: greyed, the server's words, none of the engine's.
    let denied = ruled(&[(BotFeature::SelfBuff, BotRule::Deny)]);
    let h = showing(&s, &denied);
    let t = texts(&h);
    assert!(!t.contains(&casting.to_owned()));
    assert!(!t.iter().any(|l| l.starts_with("Profile Melee")));
    assert!(t.contains(&DESCRIPTION.to_owned()));
    // Off: its description.
    let _ = s
        .engine
        .set_feature(&mut s.world, BotFeature::SelfBuff, false);
    s.after(1.0);
    let h = showing(&s, &in_world());
    let t = texts(&h);
    assert!(t.contains(&DESCRIPTION.to_owned()));
    assert!(!t.contains(&casting.to_owned()));
    assert!(h.ui.windows.automation.view.run == RunState::Off);
}

// Auto-Heal's row, from the sample engine's own status
// -------------------------------------------------------------------------------------------------

/// The window open on Play Assistance in `state` showing the sample engine's Auto-Heal row and
/// the run.
pub(crate) fn showing_heal(s: &pyreal_automation::sample::Sample, state: &GameState) -> Harness {
    let mut h = opened(state, Tab::PlayAssistance);
    let status = s.status();
    let f = status.feature(BotFeature::Vitals).expect("Auto-Heal's row");
    h.ui.windows
        .automation
        .view
        .features
        .insert(BotFeature::Vitals, row_of(f));
    h.ui.windows.automation.view.run = if f.on {
        RunState::Running
    } else {
        RunState::Off
    };
    h.frame(state);
    h.frame(state);
    h
}

const HEAL_DESCRIPTION: &str = "Heals you and restores mana and stamina when they run low.";

#[test]
fn the_auto_heal_row_lists_each_vitals_methods_with_their_chances_and_a_hold_for_each() {
    let mut s = pyreal_automation::sample::Sample::healing(300, 300);
    s.after(0.0);
    let h = showing_heal(&s, &in_world());
    let t = texts(&h);
    // Each vital's chain, a line each in the row's info tooltip.
    let chain = |start: &str| {
        t.iter()
            .find(|l| l.starts_with(start))
            .cloned()
            .unwrap_or_else(|| panic!("{start} in {t:#?}"))
    };
    let detail = chain("When health is under 60 percent in a fight or 95 percent between fights: ");
    assert!(
        detail.starts_with(
            "When health is under 60 percent in a fight or 95 percent between fights: Gifted Healing Kit ("
        ) && detail.contains(" percent chance), then Heal Self VI ("),
        "{detail}"
    );
    chain("When stamina is under 30 percent: Lesser Stamina Kit (");
    chain("When mana is under 40 percent in a fight or 95 percent between fights: Mana Boost Self VI (");
    // Each spell with about how many casts its components last.
    assert!(
        detail.contains(" percent chance, over 1000 casts left), then "),
        "{detail}"
    );
    assert!(t.contains(&"Every vital it watches is above its line.".to_owned()));
    assert!(!t.contains(&HEAL_DESCRIPTION.to_owned()));
    for b in ["Hold health", "Hold stamina", "Hold mana"] {
        control(&h, &format!("toggle Auto-Heal {b}"));
    }
    for l in &t {
        assert!(breaks_text_rules(l).is_none(), "{l}");
    }
}

#[test]
fn the_auto_heal_row_greys_what_the_character_cannot_use_and_says_when_nothing_restores_a_vital() {
    let mut s = pyreal_automation::sample::Sample::healing(300, 0);
    s.character
        .skills
        .get_mut(&pyreal_automation::sample::LIFE)
        .expect("Life Magic")
        .trained = false;
    s.character
        .restoratives
        .retain(|r| r.vital != Some(pyreal_automation::Vital::Stamina));
    s.after(0.0);
    let h = showing_heal(&s, &in_world());
    let t = texts(&h);
    for want in [
        "Healing Kits need the Healing skill, which this character hasn't trained.",
        "Life Magic spells need the Life Magic skill, which this character hasn't trained.",
        "Nothing can restore stamina: no Healing, no stamina spells, no potions or food.",
    ] {
        assert!(t.contains(&want.to_owned()), "{want} in {t:#?}");
        assert!(breaks_text_rules(want).is_none(), "{want}");
    }
    assert!(t.contains(
        &"When health is under 60 percent in a fight or 95 percent between fights: Health Potion. Under 30 percent, kits and potions come first."
            .to_owned()
    ));
    assert!(t.contains(&"When stamina is under 30 percent: nothing.".to_owned()));
}

#[test]
fn the_auto_heal_row_says_what_it_is_doing_while_it_heals() {
    let mut s = pyreal_automation::sample::Sample::healing(300, 300);
    s.character.health = (230, 400);
    s.after(0.0);
    let h = showing_heal(&s, &in_world());
    let t = texts(&h);
    assert!(
        t.iter()
            .any(|l| l.starts_with("Using Gifted Healing Kit on health (")
                && l.ends_with(" percent chance).")),
        "{t:#?}"
    );
    // Kits used until health is over the top-off line between fights: back to watching.
    for _ in 0..6 {
        s.serve();
        s.after(1.0);
        s.after(1.0);
        if s.character.health.0 * 100 >= s.character.health.1 * 95 {
            break;
        }
    }
    let h = showing_heal(&s, &in_world());
    assert!(texts(&h).contains(&"Every vital it watches is above its line.".to_owned()));
}

#[test]
fn pressing_hold_asks_the_engine_and_the_engines_row_shows_the_vital_held() {
    let mut s = pyreal_automation::sample::Sample::healing(300, 300);
    s.after(0.0);
    let state = in_world();
    let mut h = showing_heal(&s, &state);
    assert!(click(&mut h, &state, "toggle Auto-Heal Hold stamina").is_empty());
    let asked = h.ui.windows.automation.take_requests();
    assert_eq!(
        asked,
        [AutomationRequest::Toggle {
            feature: BotFeature::Vitals,
            index: 1,
            on: true
        }]
    );
    // The engine told, as the shell tells it.
    s.engine.set_toggle(BotFeature::Vitals, 1, true);
    s.after(1.0);
    let mut h = showing_heal(&s, &state);
    let t = texts(&h);
    assert!(
        t.iter().any(|l| l.contains("Stamina is held for now.")),
        "{t:#?}"
    );
    let row = &h.ui.windows.automation.view.features[&BotFeature::Vitals];
    assert!(row.toggles[1].on);
    hover(&mut h, &state, "toggle Auto-Heal Hold stamina");
    let tip = "Auto-Heal leaves stamina alone for now. Click to restore it again.";
    assert!(texts(&h).contains(&tip.to_owned()), "{:#?}", texts(&h));
    assert!(breaks_text_rules(tip).is_none());
}

#[test]
fn the_auto_heal_row_shows_the_engines_lines_and_holds_only_while_on_and_allowed() {
    let mut s = pyreal_automation::sample::Sample::healing(300, 300);
    s.after(0.0);
    let watching = "Every vital it watches is above its line.";
    let attended = ruled(&[(BotFeature::Vitals, BotRule::Attended)]);
    let h = showing_heal(&s, &attended);
    let t = texts(&h);
    assert!(t.contains(&watching.to_owned()), "{t:#?}");
    assert!(t
        .iter()
        .any(|l| l.contains("only while you are at the keyboard")));
    assert!(t.contains(&"Hold health".to_owned()));
    let denied = ruled(&[(BotFeature::Vitals, BotRule::Deny)]);
    let h = showing_heal(&s, &denied);
    let t = texts(&h);
    assert!(!t.contains(&watching.to_owned()));
    assert!(!t.contains(&"Hold health".to_owned()));
    assert!(t.contains(&HEAL_DESCRIPTION.to_owned()));
    let _ = s
        .engine
        .set_feature(&mut s.world, BotFeature::Vitals, false);
    s.after(1.0);
    let h = showing_heal(&s, &in_world());
    let t = texts(&h);
    assert!(t.contains(&HEAL_DESCRIPTION.to_owned()));
    assert!(!t.contains(&"Hold health".to_owned()));
}
