//! Report a Bug: what each button asks the client, what the window says as the report goes, and
//! the scene shown under Show Details.

use pyreal_client_contract::actions::pyreal::TOGGLE_BUG_REPORT;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::bug_report::{
    BugReportRequest, Draft, SentRow, Shown, Status, AUTOMATION_LABEL, DESCRIPTION_LABEL,
};
use pyreal_horizon::ui::panels::WindowId;

use crate::Harness;

fn in_world() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    }
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .bug_report
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", h.ui.windows.bug_report.controls))
        .1
}

fn labels(h: &Harness) -> Vec<String> {
    h.ui.windows
        .bug_report
        .controls
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

fn click(h: &mut Harness, state: &GameState, label: &str) {
    let r = control(h, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

/// A check row clicked on its box, at the row's left.
fn tick(h: &mut Harness, state: &GameState, label: &str) {
    let r = control(h, label);
    h.move_to(r.x + 8.0, r.y + r.h / 2.0);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

/// The window opened and drawn.
fn opened(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.ui.windows.open(WindowId::BugReport, 0.0);
    h.frame(state);
    h.frame(state);
    h
}

fn type_into(h: &mut Harness, state: &GameState, label: &str, text: &str) {
    click(h, state, label);
    h.input.chars = text.chars().collect();
    h.frame(state);
}

#[test]
fn the_window_draws_at_once_and_asks_the_client_for_its_news() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::BugReport, 0.0);
    h.frame(&state);
    let w = &h.ui.windows.bug_report;
    assert!(w.requests.contains(&BugReportRequest::Opened));
    assert!(!w.controls.is_empty(), "drawn the frame it opens");
    assert!(
        !labels(&h)
            .iter()
            .any(|l| l.contains("screenshot") || l.contains("picture")),
        "{:?}",
        labels(&h)
    );
}

#[test]
fn the_key_opens_the_window() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.input.actions.push(TOGGLE_BUG_REPORT.0);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::BugReport));
}

#[test]
fn send_asks_the_client_with_what_the_player_wrote() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.bug_report.view.can_send = true;
    h.ui.windows.bug_report.view.crash_log = Some("24 November at 14:02".into());
    h.frame(&state);
    type_into(&mut h, &state, "Title", "Trees flicker");
    type_into(&mut h, &state, DESCRIPTION_LABEL, "At dusk.");
    click(
        &mut h,
        &state,
        "Include the crash log from 24 November at 14:02",
    );
    h.ui.windows.bug_report.requests.clear();
    click(&mut h, &state, "Send");
    assert_eq!(
        h.ui.windows.bug_report.requests,
        [BugReportRequest::Send(Draft {
            title: "Trees flicker".into(),
            description: "At dusk.".into(),
            crash_log: false,
            automation_logs: false,
        })]
    );
}

#[test]
fn the_automation_logs_box_is_offered_off_and_can_be_ticked() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.bug_report.view.can_send = true;
    h.frame(&state);
    assert!(
        !labels(&h).iter().any(|l| l == AUTOMATION_LABEL),
        "no box with no automation logs"
    );
    h.ui.windows.bug_report.view.automation_logs = true;
    h.ui.windows.bug_report.view.crash_log = Some("24 November at 14:02".into());
    h.frame(&state);
    let crash = control(&h, "Include the crash log from 24 November at 14:02");
    let auto = control(&h, AUTOMATION_LABEL);
    assert!(
        auto.y > crash.y,
        "beside the crash log's: {crash:?} {auto:?}"
    );
    type_into(&mut h, &state, "Title", "Hunt stops");
    h.ui.windows.bug_report.requests.clear();
    click(&mut h, &state, "Send");
    assert!(
        matches!(
            &h.ui.windows.bug_report.requests[..],
            [BugReportRequest::Send(Draft {
                automation_logs: false,
                ..
            })]
        ),
        "off by default: {:?}",
        h.ui.windows.bug_report.requests
    );
    h.ui.windows.bug_report.view.status = Status::Writing;
    h.frame(&state);
    tick(&mut h, &state, AUTOMATION_LABEL);
    h.ui.windows.bug_report.requests.clear();
    click(&mut h, &state, "Send");
    assert!(
        matches!(
            &h.ui.windows.bug_report.requests[..],
            [BugReportRequest::Send(Draft {
                automation_logs: true,
                ..
            })]
        ),
        "{:?}",
        h.ui.windows.bug_report.requests
    );
}

#[test]
fn a_report_opened_from_rynthsuite_starts_with_the_automation_logs_ticked() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.bug_report.from_automation = true;
    h.ui.windows.open(WindowId::BugReport, 0.0);
    h.frame(&state);
    h.ui.windows.bug_report.view.can_send = true;
    h.ui.windows.bug_report.view.automation_logs = true;
    h.frame(&state);
    type_into(&mut h, &state, "Title", "Hunt stops");
    h.ui.windows.bug_report.requests.clear();
    click(&mut h, &state, "Send");
    assert!(
        matches!(
            &h.ui.windows.bug_report.requests[..],
            [BugReportRequest::Send(Draft {
                automation_logs: true,
                ..
            })]
        ),
        "{:?}",
        h.ui.windows.bug_report.requests
    );
    // The player can still untick it before sending.
    h.ui.windows.bug_report.view.status = Status::Writing;
    h.frame(&state);
    tick(&mut h, &state, AUTOMATION_LABEL);
    h.ui.windows.bug_report.requests.clear();
    click(&mut h, &state, "Send");
    assert!(
        matches!(
            &h.ui.windows.bug_report.requests[..],
            [BugReportRequest::Send(Draft {
                automation_logs: false,
                ..
            })]
        ),
        "{:?}",
        h.ui.windows.bug_report.requests
    );
}

#[test]
fn show_details_has_a_scene_tab_in_the_world() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "Show Details");
    h.ui.windows.bug_report.view.shown = Some(Shown {
        details: "{}".into(),
        log: "log".into(),
        crash: None,
        scene: Some("pyreal scene 1\n".into()),
        automation: None,
    });
    h.frame(&state);
    assert!(h
        .ui
        .windows
        .bug_report
        .requests
        .iter()
        .any(|r| matches!(r, BugReportRequest::ShowDetails(_))));
    assert!(labels(&h).iter().any(|l| l == "Back"));
}

#[test]
fn a_build_with_no_service_offers_no_send_and_no_file() {
    let state = in_world();
    let h = opened(&state);
    let labels = labels(&h);
    assert!(!labels.iter().any(|l| l == "Send"), "{labels:?}");
    assert!(!labels.iter().any(|l| l.contains("File")), "{labels:?}");
    assert!(labels.iter().any(|l| l == "Show Details"), "{labels:?}");
}

#[test]
fn the_description_fills_the_space_above_the_foot() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.bug_report.view.can_send = true;
    h.ui.windows.bug_report.view.crash_log = Some("24 November at 14:02".into());
    h.frame(&state);
    let desc = control(&h, DESCRIPTION_LABEL);
    let crash = control(&h, "Include the crash log from 24 November at 14:02");
    let send = control(&h, "Send");
    let sent = control(&h, "Sent Reports");
    assert!(desc.h > 120.0, "{desc:?}");
    assert!(crash.y > desc.y + desc.h, "{crash:?} under {desc:?}");
    assert!(send.y - (crash.y + crash.h) < 120.0, "{crash:?} {send:?}");
    assert_eq!(send.y, sent.y, "the foot's buttons share a row");
    assert!(
        send.x + send.w <= desc.x + desc.w + 0.5,
        "{send:?} {desc:?}"
    );
}

#[test]
fn nothing_is_sent_without_a_title() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.bug_report.view.can_send = true;
    h.frame(&state);
    h.ui.windows.bug_report.requests.clear();
    click(&mut h, &state, "Send");
    assert!(h.ui.windows.bug_report.requests.is_empty());
}

#[test]
fn a_sent_report_offers_its_number_to_copy() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.bug_report.view.status = Status::Sent("R-7Q3KXM2D4A".into());
    h.frame(&state);
    click(&mut h, &state, "Copy the Number");
    assert_eq!(h.input.copied.as_deref(), Some("R-7Q3KXM2D4A"));
}

#[test]
fn a_failed_send_offers_to_try_again() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.bug_report.view.can_send = true;
    type_into(&mut h, &state, "Title", "Trees flicker");
    h.ui.windows.bug_report.view.status = Status::Failed {
        message: "The report couldn't reach the Pyreal website.".into(),
        retry: true,
    };
    h.frame(&state);
    assert!(
        !labels(&h).iter().any(|l| l.contains("File")),
        "{:?}",
        labels(&h)
    );
    h.ui.windows.bug_report.requests.clear();
    click(&mut h, &state, "Try Again");
    let asked = &h.ui.windows.bug_report.requests;
    assert!(
        matches!(asked[..], [BugReportRequest::Send(_)]),
        "{asked:?}"
    );
}

#[test]
fn a_refused_report_offers_a_new_one() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.bug_report.view.can_send = true;
    h.ui.windows.bug_report.view.status = Status::Failed {
        message: "Bug reports are closed for now.".into(),
        retry: false,
    };
    h.frame(&state);
    h.ui.windows.bug_report.requests.clear();
    click(&mut h, &state, "New Report");
    assert_eq!(
        h.ui.windows.bug_report.requests,
        [BugReportRequest::NewReport]
    );
}

#[test]
fn deleting_a_sent_report_takes_a_second_press() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.bug_report.view.sent = vec![SentRow {
        id: "R-AAAAAAAAAA".into(),
        date: "24 November 2026".into(),
        title: "Trees flicker".into(),
    }];
    click(&mut h, &state, "Sent Reports");
    h.ui.windows.bug_report.requests.clear();
    click(&mut h, &state, "Delete R-AAAAAAAAAA");
    assert!(h.ui.windows.bug_report.requests.is_empty());
    click(&mut h, &state, "Delete Now R-AAAAAAAAAA");
    assert_eq!(
        h.ui.windows.bug_report.requests,
        [BugReportRequest::Delete("R-AAAAAAAAAA".into())]
    );
}
