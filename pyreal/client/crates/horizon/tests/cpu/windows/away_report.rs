//! The While You Were Away window: the report of a recorded night with its bars, rows and
//! buttons, the Log tab's button that asks for it, a character with no run yet, and every line
//! held to the interface's text rules.

use std::path::PathBuf;

use pyreal_automation::AwayReport;
use pyreal_horizon::ui::panels::automation::{CombatRequest, Tab, AWAY_REPORT};
use pyreal_horizon::ui::panels::away_report::{AwayReportView, NO_RUN};
use pyreal_horizon::ui::panels::WindowId;

use super::automation::{breaks_text_rules, click, in_world, opened, texts};
use crate::Harness;

/// The recorded night the engine's report tests read.
fn night() -> AwayReport {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../core/automation/fixtures/away-night");
    AwayReport::from_files(&dir, "Ethangar").expect("a run in the log")
}

/// The report as the shell hands it to the window.
fn view(r: &AwayReport) -> AwayReportView {
    AwayReportView {
        headline: r.headline(),
        hours: r.by_hour.clone(),
        hours_line: r.hours_line(),
        rows: r.rows(),
    }
}

fn showing(report: Option<AwayReportView>) -> Harness {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.automation.show_report(report);
    h.frame(&state);
    h.frame(&state);
    h
}

fn control(h: &Harness, label: &str) -> pyreal_horizon::draw::Rect {
    h.ui.windows
        .automation
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?}"))
        .1
}

#[test]
fn the_report_opens_with_its_headline_bars_and_rows() {
    let r = night();
    let h = showing(Some(view(&r)));
    assert!(h.ui.windows.is_open(WindowId::AwayReport));
    let said = texts(&h);
    for want in [
        "Auto-Combat ran for 7 hours 52 minutes around 42.3N 33.5E and stopped at 6:12 AM because it reached your limit of 8 hours. It logged out at 6:17 AM.",
        "Experience each hour. The fifth hour was slow after a death.",
        "Experience",
        "48,210,000",
        "Kills",
        "1,284",
        "Deaths",
        "At 2:31 AM to a Sclavus Bandit, with 5 percent vitae after. Took 12 items back from the corpse. It went back to hunting.",
        "Stuck",
        "4 times, 3 minutes in all. It got going again each time.",
        "Kept",
        "27 items.",
        "Sold",
        "140 items for 212,400 pyreals on 2 trips.",
        "Components",
        "Shop",
        "Mira sold 23 items for 34,600 pyreals. 3 trades started over after an offer changed.",
        "Before it stopped",
        "Open the Log",
        "Close",
    ] {
        assert!(said.iter().any(|t| t == want), "{want:?} in {said:#?}");
    }
    // One bar an hour, each as tall as its share of the best hour; the fifth is the lowest of the
    // full hours.
    let bars: Vec<f32> = (1..=8)
        .map(|i| control(&h, &format!("hour {i}")).h)
        .collect();
    let best = bars.iter().copied().fold(0.0_f32, f32::max);
    assert!(
        (bars[3] - best).abs() < 0.5,
        "the fourth hour was best: {bars:?}"
    );
    let lowest_full = bars[..7]
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i);
    assert_eq!(lowest_full, Some(4));
    let ratio = bars[4] / bars[3];
    assert!((ratio - 3_600_000.0 / 8_100_000.0).abs() < 0.03, "{ratio}");
    // Its rows stay inside the window.
    let close = control(&h, "Close");
    let last = control(&h, "hour 8");
    assert!(last.bottom() < close.y);
}

#[test]
fn open_the_log_goes_to_the_log_tab_and_close_closes() {
    let state = in_world();
    let mut h = showing(Some(view(&night())));
    let _ = click(&mut h, &state, "Open the Log");
    assert!(h.ui.windows.is_open(WindowId::Automation));
    assert_eq!(h.ui.windows.automation.tab, Tab::Log);
    let _ = click(&mut h, &state, "Close");
    assert!(!h.ui.windows.is_open(WindowId::AwayReport));
}

#[test]
fn a_shops_row_has_its_ledger_which_opens_the_shop_tab() {
    let state = in_world();
    let mut h = showing(Some(view(&night())));
    assert!(texts(&h).iter().any(|t| t == "Ledger"));
    let _ = click(&mut h, &state, "Ledger");
    assert!(h.ui.windows.is_open(WindowId::Automation));
    assert_eq!(h.ui.windows.automation.tab, Tab::Shop);
}

#[test]
fn the_log_tabs_button_asks_for_the_report_once() {
    let state = in_world();
    let mut h = opened(&state, Tab::Log);
    let _ = click(&mut h, &state, AWAY_REPORT);
    assert_eq!(
        h.ui.windows.automation.take_combat_requests(),
        [CombatRequest::ShowReport]
    );
}

#[test]
fn with_no_run_the_window_says_so() {
    let h = showing(None);
    assert!(h.ui.windows.is_open(WindowId::AwayReport));
    let said = texts(&h);
    assert!(said.contains(&NO_RUN.to_owned()), "{said:#?}");
    assert!(!said.iter().any(|t| t == "Kills"));
}

#[test]
fn every_line_of_the_report_and_its_button_follows_the_text_rules() {
    let state = in_world();
    let mut seen = texts(&showing(Some(view(&night()))));
    seen.extend(texts(&showing(None)));
    let mut h = opened(&state, Tab::Log);
    super::automation::hover(&mut h, &state, AWAY_REPORT);
    seen.extend(texts(&h));
    let bad: Vec<(&str, &String)> = seen
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}
