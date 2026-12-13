//! Report a Bug: the player's title and words, the crash log, the automation logs, and in the
//! world the scene in text, sent to the developer. The client fills [`BugReportView`] each frame
//! and carries out [`BugReportRequest`]s; this window only draws and asks.

use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

/// The text box ids the window's fields take the keyboard under.
pub mod field {
    pub const TITLE: u32 = 1100;
    pub const DESCRIPTION: u32 = 1101;
    pub const SHOWN: u32 = 1102;
    pub const RANGE: std::ops::Range<u32> = 1100..1110;
}

/// The description box's label, which the tests find it by.
pub const DESCRIPTION_LABEL: &str = "Describe the issue you encountered";

/// The automation logs' check box.
pub const AUTOMATION_LABEL: &str = "Send Automation Logs";

/// The most letters in a title and a description, as the service takes them.
pub const TITLE_MAX: usize = 120;
pub const DESCRIPTION_MAX: usize = 4000;

/// What the player wrote and chose.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub title: String,
    pub description: String,
    pub crash_log: bool,
    /// Send the automation log, its last stop and the plugin consoles.
    pub automation_logs: bool,
}

/// What the window asks of the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BugReportRequest {
    /// The window opened: read the crash logs and the sent list again.
    Opened,
    /// Show the exact text that would be sent.
    ShowDetails(Draft),
    Send(Draft),
    /// Delete a sent report from the service, by its number.
    Delete(String),
    /// Clear the form for another report.
    NewReport,
}

/// How the report stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Writing,
    /// Sending, and which part.
    Sending(String),
    /// Sent, with its number.
    Sent(String),
    /// Not sent: the sentence to show, and whether trying again could help.
    Failed { message: String, retry: bool },
}

/// A sent report in the Sent Reports list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentRow {
    pub id: String,
    /// When it was sent, as shown.
    pub date: String,
    pub title: String,
}

/// The texts Show Details shows, exactly as sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    pub details: String,
    pub log: String,
    pub crash: Option<String>,
    /// The place and the objects around the player, in the world.
    pub scene: Option<String>,
    /// The automation logs, when asked for.
    pub automation: Option<String>,
}

/// What the client tells the window each frame.
#[derive(Debug, Clone, Default)]
pub struct BugReportView {
    /// This build names the report service: Send is offered.
    pub can_send: bool,
    /// How many days the service keeps a report.
    pub kept_days: u32,
    /// When the newest crash log not yet reported was written ("today at 14:02").
    pub crash_log: Option<String>,
    /// There are automation logs to send: the check box is offered.
    pub automation_logs: bool,
    pub status: Status,
    pub sent: Vec<SentRow>,
    /// While Show Details is open, once the client has made them.
    pub shown: Option<Shown>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Write,
    Details,
    Sent,
}

/// The window's own state, and its two ways to the client.
#[derive(Debug, Default)]
pub struct BugReportWindow {
    /// Written by the client each frame.
    pub view: BugReportView,
    /// Emptied by the client each frame.
    pub requests: Vec<BugReportRequest>,
    /// Each button and box drawn last frame, by its label, for the tests.
    pub controls: Vec<(String, Rect)>,
    title: String,
    description: String,
    description_scroll: f32,
    /// Whether the boxes have been set for this opening.
    primed: bool,
    crash_log: bool,
    automation_logs: bool,
    /// Set as RynthSuite opens the window: the automation logs start ticked.
    pub from_automation: bool,
    page: Page,
    details_tab: usize,
    shown_text: String,
    shown_scroll: f32,
    sent_scroll: f32,
    /// The report whose Delete was pressed once, to be pressed again.
    delete_armed: Option<String>,
    was_open: bool,
    in_world: bool,
}

impl BugReportWindow {
    fn draft(&self) -> Draft {
        Draft {
            title: self.title.trim().to_owned(),
            description: self.description.clone(),
            crash_log: self.crash_log && self.view.crash_log.is_some(),
            automation_logs: self.automation_logs && self.view.automation_logs,
        }
    }
}

impl Windows {
    /// Every frame: note the window opening and closing.
    pub(super) fn follow_bug_report(&mut self, state: &GameState) {
        let open = self.is_open(WindowId::BugReport);
        let b = &mut self.bug_report;
        b.in_world = state.in_world;
        if open && !b.was_open {
            if !b.primed {
                b.crash_log = true;
                b.primed = true;
            }
            // Ticked when RynthSuite opened it, else not.
            b.automation_logs = b.from_automation;
            b.page = Page::Write;
            b.view.shown = None;
            b.requests.push(BugReportRequest::Opened);
        }
        b.from_automation = false;
        if !open && field::RANGE.contains(&self.typing_field) {
            self.typing_field = 0;
        }
        b.was_open = open;
    }

    pub(super) fn bug_report_window(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, body: Rect) {
        self.bug_report.controls.clear();
        match self.bug_report.page {
            Page::Write => self.bug_report_write(p, ctx, body),
            Page::Details => self.bug_report_details(p, ctx, body),
            Page::Sent => self.bug_report_sent(p, ctx, body),
        }
    }

    fn bug_report_write(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, body: Rect) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let pad = 14.0 * k;
        let x = body.x + pad;
        let w = body.w - 2.0 * pad;
        let mut y = body.y + 10.0 * k;
        let busy = matches!(self.bug_report.view.status, Status::Sending(_));
        let done = matches!(self.bug_report.view.status, Status::Sent(_));

        p.text_in(&text, Rect::new(x, y, w, 20.0 * k), Align::Left, "Title");
        y += 22.0 * k;
        let title_r = Rect::new(x, y, w, 28.0 * k);
        self.bug_report.controls.push(("Title".into(), title_r));
        if busy || done {
            p.text_in(
                &text,
                title_r.offset(8.0 * k, 0.0),
                Align::Left,
                &self.bug_report.title.clone(),
            );
        } else {
            kit::text_box_holding(
                p,
                ctx,
                title_r,
                &mut self.bug_report.title,
                &mut self.typing_field,
                field::TITLE,
                Align::Left,
                TITLE_MAX,
            );
            if self.bug_report.title.is_empty() && self.typing_field != field::TITLE {
                p.text_in(
                    &dim,
                    title_r.offset(8.0 * k, 0.0),
                    Align::Left,
                    "A few words about the problem",
                );
            }
        }
        y += 36.0 * k;
        p.text_in(
            &text,
            Rect::new(x, y, w, 20.0 * k),
            Align::Left,
            DESCRIPTION_LABEL,
        );
        y += 22.0 * k;
        let b = &mut self.bug_report;
        let row_h = 22.0 * k;
        let crash = b
            .view
            .crash_log
            .clone()
            .map(|when| format!("Include the crash log from {when}"));
        let scene = b.in_world.then_some(
            "The report also lists where you are and every object around you, so the developer can set up the same scene.",
        );
        let where_to = if b.view.can_send {
            "Show Details shows what raw information will be sent."
        } else {
            "This build can't send reports. Show Details shows what raw information a report holds."
        };
        let status = match &b.view.status {
            Status::Writing => None,
            Status::Sending(part) => Some(format!("Sending {part}...")),
            Status::Sent(id) => Some(format!("Your report was sent. Its number is {id}.")),
            Status::Failed { message, .. } => Some(message.clone()),
        };

        // The rows under the description, so it takes the rest of the window.
        let bh = 30.0 * k;
        let by = body.bottom() - bh - 12.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let lines = |p: &Painter<'_>, style: &TextStyle, t: &str| {
            p.wrap(style, t, w).len() as f32 * p.line_height(style)
        };
        let mut below = 10.0 * k;
        if crash.is_some() {
            below += row_h + 6.0 * k;
        }
        if b.view.automation_logs {
            below += row_h + 6.0 * k;
        }
        if let Some(t) = scene {
            below += lines(p, &dim, t) + 6.0 * k;
        }
        below += 4.0 * k + lines(p, &dim, where_to) + 6.0 * k;
        if let Some(t) = &status {
            below += lines(p, &text, t);
        }
        let desc_h = (by - 10.0 * k - below - y).max(120.0 * k);
        b.controls
            .push((DESCRIPTION_LABEL.into(), Rect::new(x, y, w, desc_h)));
        kit::text_area(
            p,
            ctx,
            Rect::new(x, y, w, desc_h),
            &mut b.description,
            &mut self.typing_field,
            field::DESCRIPTION,
            &mut b.description_scroll,
            !busy && !done,
            "What you were doing, what you saw, and what you expected to see.",
            DESCRIPTION_MAX,
        );
        y += desc_h + 10.0 * k;

        // The crash log, and what the scene holds.
        if let Some(label) = crash {
            if let Some(on) = check_row(
                &mut b.controls,
                p,
                ctx,
                Rect::new(x, y, w, row_h),
                b.crash_log,
                &text,
                &label,
            ) {
                if !busy && !done {
                    b.crash_log = on;
                }
            }
            y += row_h + 6.0 * k;
        }
        if b.view.automation_logs {
            if let Some(on) = check_row(
                &mut b.controls,
                p,
                ctx,
                Rect::new(x, y, w, row_h),
                b.automation_logs,
                &text,
                AUTOMATION_LABEL,
            ) {
                if !busy && !done {
                    b.automation_logs = on;
                }
            }
            y += row_h + 6.0 * k;
        }
        if let Some(t) = scene {
            y = paragraph(p, &dim, x, y, w, t);
            y += 6.0 * k;
        }

        // What Show Details holds, and how the report stands.
        y += 4.0 * k;
        y = paragraph(p, &dim, x, y, w, where_to);
        y += 6.0 * k;
        if let Some(s) = status {
            paragraph(p, &text, x, y, w, &s);
        }

        // The buttons along the foot, each as wide as its label.
        let mut foot = Foot {
            right: body.right() - pad,
            by,
            bh,
            k,
        };
        let r = Rect::new(x, by, fit(p, "Sent Reports", k), bh);
        if button(&mut b.controls, p, ctx, r, "Sent Reports", !busy) {
            b.page = Page::Sent;
        }
        let draft = b.draft();
        let ready = !draft.title.is_empty();
        let new_report = |b: &mut BugReportWindow, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r| {
            if button(&mut b.controls, p, ctx, r, "New Report", true) {
                b.title.clear();
                b.description.clear();
                b.requests.push(BugReportRequest::NewReport);
            }
        };
        match b.view.status.clone() {
            Status::Sent(id) => {
                let r = foot.next(p, "New Report");
                new_report(b, p, ctx, r);
                let r = foot.next(p, "Copy the Number");
                if button(&mut b.controls, p, ctx, r, "Copy the Number", true) {
                    ctx.input.copied = Some(id);
                }
            }
            Status::Failed { retry, .. } => {
                if retry {
                    let r = foot.next(p, "Try Again");
                    if button(&mut b.controls, p, ctx, r, "Try Again", ready) {
                        b.requests.push(BugReportRequest::Send(draft));
                    }
                } else {
                    let r = foot.next(p, "New Report");
                    new_report(b, p, ctx, r);
                }
            }
            Status::Writing | Status::Sending(_) => {
                if b.view.can_send {
                    let r = foot.next(p, "Send");
                    if button(&mut b.controls, p, ctx, r, "Send", ready && !busy) {
                        b.requests.push(BugReportRequest::Send(draft.clone()));
                    }
                }
                let r = foot.next(p, "Show Details");
                if button(&mut b.controls, p, ctx, r, "Show Details", !busy) {
                    b.page = Page::Details;
                    b.details_tab = 0;
                    b.view.shown = None;
                    b.requests.push(BugReportRequest::ShowDetails(draft));
                }
            }
        }
    }

    fn bug_report_details(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, body: Rect) {
        let k = p.scale;
        let pad = 14.0 * k;
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let b = &mut self.bug_report;
        let labels = details_tabs(b.view.shown.as_ref());
        let tabs = Rect::new(
            body.x + pad,
            body.y + 10.0 * k,
            body.w - 2.0 * pad,
            28.0 * k,
        );
        let before = b.details_tab;
        kit::tabs_on(
            p,
            ctx,
            tabs,
            kit::window_page(p, body),
            &labels,
            &mut b.details_tab,
        );
        if b.details_tab != before {
            b.shown_scroll = 0.0;
        }
        let area = Rect::new(
            body.x + pad,
            tabs.bottom() + 8.0 * k,
            body.w - 2.0 * pad,
            body.h - 128.0 * k,
        );
        match &b.view.shown {
            Some(shown) => {
                let want = match labels.get(b.details_tab).copied() {
                    Some("Log") => &shown.log,
                    Some("Scene") => shown.scene.as_ref().unwrap_or(&shown.log),
                    Some("Crash Log") => shown.crash.as_ref().unwrap_or(&shown.log),
                    Some("Automation") => shown.automation.as_ref().unwrap_or(&shown.log),
                    _ => &shown.details,
                };
                if b.shown_text != *want {
                    b.shown_text.clone_from(want);
                }
                kit::text_area(
                    p,
                    ctx,
                    area,
                    &mut b.shown_text,
                    &mut self.typing_field,
                    field::SHOWN,
                    &mut b.shown_scroll,
                    false,
                    "Nothing",
                    usize::MAX,
                );
            }
            None => {
                p.text_in(
                    &dim,
                    Rect::new(area.x, area.y, area.w, 20.0 * k),
                    Align::Left,
                    "Preparing the details...",
                );
            }
        }
        let bh = 30.0 * k;
        let by = body.bottom() - bh - 12.0 * k;
        p.text_in(
            &dim,
            Rect::new(area.x, area.bottom() + 6.0 * k, area.w, 20.0 * k),
            Align::Left,
            "This is exactly what the report holds.",
        );
        if button(
            &mut b.controls,
            p,
            ctx,
            Rect::new(body.right() - pad - 128.0 * k, by, 128.0 * k, bh),
            "Back",
            true,
        ) {
            b.page = Page::Write;
        }
    }

    fn bug_report_sent(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, body: Rect) {
        let k = p.scale;
        let pad = 14.0 * k;
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let b = &mut self.bug_report;
        let x = body.x + pad;
        let w = body.w - 2.0 * pad;
        let mut y = body.y + 10.0 * k;
        let kept = b.view.kept_days;
        y = paragraph(p, &dim, x, y, w, &format!("The reports sent from this computer in the last {kept} days. Delete takes a report off the service."));
        y += 8.0 * k;
        let bh = 30.0 * k;
        let by = body.bottom() - bh - 12.0 * k;
        let area = Rect::new(x, y, w, by - y - 10.0 * k);
        let row_h = 44.0 * k;
        if b.view.sent.is_empty() {
            p.text_in(
                &dim,
                Rect::new(x, y, w, 20.0 * k),
                Align::Left,
                "No reports have been sent from this computer.",
            );
        } else {
            #[allow(clippy::cast_precision_loss)]
            let content = b.view.sent.len() as f32 * row_h;
            let off = kit::scroll(p, ctx, area, content, &mut b.sent_scroll);
            p.list.push_clip(area);
            let del_w = 90.0 * k;
            for (i, row) in b.view.sent.iter().rev().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let top = area.y + i as f32 * row_h - off;
                if top + row_h < area.y || top > area.bottom() {
                    continue;
                }
                p.text_in(
                    &text,
                    Rect::new(x, top, w - del_w - 10.0 * k, 20.0 * k),
                    Align::Left,
                    &row.title,
                );
                p.text_in(
                    &dim,
                    Rect::new(x, top + 20.0 * k, w - del_w - 10.0 * k, 18.0 * k),
                    Align::Left,
                    &format!("{}, sent {}", row.id, row.date),
                );
                let armed = b.delete_armed.as_deref() == Some(row.id.as_str());
                let label = if armed { "Delete Now" } else { "Delete" };
                let r = Rect::new(x + w - del_w, top + 6.0 * k, del_w, 28.0 * k);
                b.controls.push((format!("{label} {}", row.id), r));
                if kit::button_danger(p, ctx, r, label, true) {
                    if armed {
                        b.requests.push(BugReportRequest::Delete(row.id.clone()));
                        b.delete_armed = None;
                    } else {
                        b.delete_armed = Some(row.id.clone());
                    }
                }
            }
            p.list.pop_clip();
        }
        if button(
            &mut b.controls,
            p,
            ctx,
            Rect::new(body.right() - pad - 128.0 * k, by, 128.0 * k, bh),
            "Back",
            true,
        ) {
            b.page = Page::Write;
            b.delete_armed = None;
        }
    }
}

/// Show Details' tabs: one for each part the report holds.
fn details_tabs(shown: Option<&Shown>) -> Vec<&'static str> {
    let mut labels = vec!["Details", "Log"];
    if shown.is_some_and(|s| s.scene.is_some()) {
        labels.push("Scene");
    }
    if shown.is_some_and(|s| s.crash.is_some()) {
        labels.push("Crash Log");
    }
    if shown.is_some_and(|s| s.automation.is_some()) {
        labels.push("Automation");
    }
    labels
}

/// A button's width for `label`.
fn fit(p: &Painter<'_>, label: &str, k: f32) -> f32 {
    (kit::button_label_width(p, label) + 36.0 * k).max(100.0 * k)
}

/// The foot's buttons, placed from the right.
struct Foot {
    right: f32,
    by: f32,
    bh: f32,
    k: f32,
}

impl Foot {
    fn next(&mut self, p: &Painter<'_>, label: &str) -> Rect {
        let w = fit(p, label, self.k);
        self.right -= w;
        let r = Rect::new(self.right, self.by, w, self.bh);
        self.right -= 8.0 * self.k;
        r
    }
}

/// [`kit::button`], noted in `controls`.
fn button(
    controls: &mut Vec<(String, Rect)>,
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    label: &str,
    enabled: bool,
) -> bool {
    controls.push((label.to_owned(), r));
    kit::button(p, ctx, r, label, enabled)
}

/// [`kit::check_row`], noted in `controls`.
fn check_row(
    controls: &mut Vec<(String, Rect)>,
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    on: bool,
    style: &TextStyle,
    label: &str,
) -> Option<bool> {
    controls.push((label.to_owned(), r));
    kit::check_row(p, ctx, r, on, style, label)
}

/// `text` wrapped to `w` from `(x, y)`; the y under it.
fn paragraph(p: &mut Painter<'_>, style: &TextStyle, x: f32, y: f32, w: f32, text: &str) -> f32 {
    let lh = p.line_height(style);
    let mut y = y;
    for line in p.wrap(style, text, w) {
        p.text_in(style, Rect::new(x, y, w, lh), Align::Left, &line);
        y += lh;
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_rynthai_panel::{Request, Window};

    /// The automation logs' box as the window first shows it.
    fn ticked_on_open(w: &mut Windows) -> bool {
        w.follow_bug_report(&GameState::default());
        assert!(w.is_open(WindowId::BugReport));
        w.bug_report.automation_logs
    }

    #[test]
    fn the_automation_logs_start_off_unless_rynthsuite_opened_the_window() {
        let mut w = Windows::default();
        w.open(WindowId::BugReport, 0.0);
        assert!(!ticked_on_open(&mut w), "opened as usual: off");
        w.close(WindowId::BugReport);
        w.follow_bug_report(&GameState::default());

        let mut out = crate::ui::Outcome::default();
        let state = GameState::default();
        w.rynthai_request(
            &state,
            0.0,
            Request::Toggle(Window::ReportProblem),
            &mut out,
        );
        assert!(ticked_on_open(&mut w), "from RynthSuite's button: on");
        w.close(WindowId::BugReport);
        w.follow_bug_report(&state);

        w.rynthai_request(&state, 0.0, Request::Open(Window::ReportProblem), &mut out);
        assert!(ticked_on_open(&mut w), "from RynthSuite's menu: on");
        w.close(WindowId::BugReport);
        w.follow_bug_report(&state);

        w.open(WindowId::BugReport, 0.0);
        assert!(
            !ticked_on_open(&mut w),
            "the next usual opening is off again"
        );
    }

    #[test]
    fn show_details_has_an_automation_tab_when_the_logs_are_asked_for() {
        let mut shown = Shown {
            details: "{}".into(),
            log: "log".into(),
            ..Shown::default()
        };
        assert_eq!(details_tabs(Some(&shown)), ["Details", "Log"]);
        shown.automation = Some("=== automation log: Tester.log ===\n".into());
        shown.crash = Some("panic\n".into());
        assert_eq!(
            details_tabs(Some(&shown)),
            ["Details", "Log", "Crash Log", "Automation"]
        );
    }

    #[test]
    fn the_box_only_counts_when_there_are_logs_to_send() {
        let mut b = BugReportWindow {
            automation_logs: true,
            ..BugReportWindow::default()
        };
        assert!(!b.draft().automation_logs);
        b.view.automation_logs = true;
        assert!(b.draft().automation_logs);
    }
}
