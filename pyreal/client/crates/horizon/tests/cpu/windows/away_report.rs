//! The While You Were Away window: the report of a recorded night with its bars, rows and Close,
//! a character with no run yet, and every line held to the interface's text rules.

use std::path::PathBuf;

use pyreal_automation::AwayReport;
use pyreal_horizon::ui::panels::away_report::{AwayReportView, NO_RUN};
use pyreal_horizon::ui::panels::WindowId;

use super::common::{breaks_text_rules, click_rect, in_world};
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

/// Every line the window showed this frame.
fn texts(h: &Harness) -> Vec<String> {
    h.ui.windows.away_drawn.texts.clone()
}

fn control(h: &Harness, label: &str) -> pyreal_horizon::draw::Rect {
    h.ui.windows
        .away_drawn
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
        "Before it stopped",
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
fn close_closes_and_no_link_leads_to_a_window_that_is_gone() {
    let state = in_world();
    let mut h = showing(Some(view(&night())));
    let said = texts(&h);
    assert!(!said.iter().any(|t| t == "Open the Log" || t == "Ledger"));
    let close = control(&h, "Close");
    let _ = click_rect(&mut h, &state, close);
    assert!(!h.ui.windows.is_open(WindowId::AwayReport));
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
fn every_line_of_the_report_follows_the_text_rules() {
    let mut seen = texts(&showing(Some(view(&night()))));
    seen.extend(texts(&showing(None)));
    let bad: Vec<(&str, &String)> = seen
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}
