//! The log window's Automation tab: in while anything automated is on, last in the docked row.
//! Its lines are the automation log, each after its feature's coloured tag, and on its bar the
//! Pause glyph stands where the talk destination's chip does, beside one sentence saying where
//! the run stands; while the player's hold counts down, the Go button stands after the glyph.
//! Its lines are not chat: no other tab shows them.

use crate::art::Family;
use crate::draw::{Argb, Rect};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};
use crate::ui::panels::automation::{
    line_colour, line_tag, AutomationRequest, AutomationView, LogLine, RunState, AT, OK,
};

use pyreal_plugin_api::pace::PLAYER_YIELD_SECS;

use super::{ChatLog, CHIP_PAD, INPUT_H};

/// The bar's sentence while the run goes on.
pub const RUNNING: &str = "Automation is currently running.";
/// While it is paused.
pub const PAUSED: &str = "Automation is currently paused.";
/// After a stop with nothing left on: the world's rules, Stop All, Panic or the watchdog.
pub const STOPPED: &str = "Automation has stopped.";
/// While the player has the controls: movement and casting wait until they let go.
pub const HELD_CONTROLS: &str = "Automation is waiting while you control the character.";
/// While it waits for the player to come back to the keyboard.
pub const HELD_AWAY: &str = "Automation is waiting until you are back at the keyboard.";
/// The glyph's tooltip while it pauses.
pub const PAUSE_TIP: &str = "Pause all automation.";
/// While it resumes.
pub const RESUME_TIP: &str = "Resume all automation.";
/// After a stop, where the glyph opens the Automation window.
pub const STOPPED_TIP: &str = "No automations are enabled.";
/// The glyph's name among the log's controls.
pub const GLYPH: &str = "Automation Glyph";
/// The line that drains while the player holds the controls, among the log's controls.
pub const HOLD: &str = "Automation Hold";
/// The button that ends the player's hold, among the log's controls.
pub const GO: &str = "Automation Go";
/// Its label.
pub const GO_LABEL: &str = "Go";
/// Its tooltip.
pub const GO_TIP: &str = "Hand the controls back to automation now.";

/// The plain colour of a log line's text.
const TEXT: Argb = 0xFFE6_E2D6;

/// What the Automation tab shows, as the HUD hands it over from the Automation window's view.
#[derive(Debug, Default)]
pub(super) struct Feed {
    pub run: RunState,
    /// The lines a player cares about, each with its place among every line; routine detail is
    /// left to the Automation window's Log.
    pub lines: Vec<(usize, LogLine)>,
    /// How many lines there have been, routine ones and the ones left out included.
    pub total: usize,
    /// The view's line count, older lines left out and newest line, when the lines were taken.
    key: (usize, usize, Option<LogLine>),
    /// The player's last action and how much of their hold the engine last said was left, with
    /// the interface's time it said so: the bar's line drains from it.
    held: Option<((std::time::Duration, std::time::Duration), f64)>,
}

/// The bar's sentence for `run`.
#[must_use]
pub const fn sentence(run: RunState) -> &'static str {
    match run {
        RunState::Running => RUNNING,
        RunState::HeldByControls => HELD_CONTROLS,
        RunState::HeldAway => HELD_AWAY,
        RunState::Stopped => STOPPED,
        RunState::Off | RunState::Paused => PAUSED,
    }
}

/// How much of the hold is left with `left` seconds of it to go, from 1 to 0.
#[must_use]
#[allow(clippy::cast_possible_truncation)] // a fraction
pub fn held_left(left: f64) -> f32 {
    (left / PLAYER_YIELD_SECS).clamp(0.0, 1.0) as f32
}

/// Where the Go button stands after the glyph `glyph`.
#[must_use]
pub fn go_rect(glyph: Rect, k: f32) -> Rect {
    Rect::new(
        (glyph.right() + 4.0 * k).round(),
        glyph.y,
        (glyph.h * 2.0).round(),
        glyph.h,
    )
}

/// Where the glyph stands on the bar whose chip row is `row`: where the talk destination's chip
/// starts, as tall as it, whatever the run does.
#[must_use]
pub fn glyph_rect(row: Rect, k: f32) -> Rect {
    Rect::new(
        (row.x + 3.0 * k).round(),
        row.y.round(),
        (row.h * 1.2).round(),
        row.h.round(),
    )
}

impl ChatLog {
    /// Take the Automation window's view for the Automation tab: where the run stands and its
    /// lines, copied only when they changed.
    pub fn follow_automation(&mut self, view: &AutomationView, now: f64) {
        let feed = &mut self.auto;
        feed.run = view.run;
        // The engine's time left, drained by the interface's clock until it says again.
        let said = view.held_since.map(|at| {
            let full = std::time::Duration::from_secs_f64(PLAYER_YIELD_SECS);
            (at, view.held_left.unwrap_or(full))
        });
        feed.held = match (said, feed.held) {
            (Some(s), Some((was, seen))) if s == was => Some((was, seen)),
            (Some(s), _) => Some((s, now)),
            (None, _) => None,
        };
        let key = (view.log.len(), view.log_dropped, view.log.last().cloned());
        if feed.key != key {
            feed.lines = view
                .log
                .iter()
                .enumerate()
                .filter(|(_, l)| !l.routine)
                .map(|(i, l)| (view.log_dropped + i, l.clone()))
                .collect();
            feed.total = view.log_dropped + view.log.len();
            feed.key = key;
        }
    }

    /// What the glyph asked this frame, oldest first.
    pub fn take_automation_asks(&mut self) -> Vec<AutomationRequest> {
        std::mem::take(&mut self.auto_asks)
    }

    /// The glyph's tooltip this frame, if the pointer is on it.
    #[must_use]
    pub fn glyph_tip(&self) -> Option<&'static str> {
        self.glyph_tip
    }

    /// Each line the Automation tab drew this frame, its tag and text, with its text's colour;
    /// the bar's sentence last.
    #[must_use]
    pub fn automation_shown(&self) -> &[(String, Argb)] {
        &self.auto_shown
    }

    /// Whether tab `id` is the Automation tab.
    pub(super) fn is_automation(&self, id: u32) -> bool {
        self.tabs.tab(id).is_some_and(|t| t.automation)
    }

    /// The Automation tab's lines since it was last shown.
    pub(super) fn automation_unread(&self) -> usize {
        self.auto
            .lines
            .iter()
            .filter(|(at, _)| *at >= self.auto_seen)
            .count()
    }

    /// The Automation tab's lines are seen.
    pub(super) fn automation_seen(&mut self) {
        self.auto_seen = self.auto.total;
    }

    /// The Automation tab in while anything is on, as it last stood; out when nothing is, or
    /// when a stop with nothing left on was read there and the player went to another tab.
    pub(super) fn follow_automation_tab(&mut self) {
        let run = self.auto.run;
        if run == RunState::Stopped {
            let shown = self
                .tabs
                .automation()
                .map(|t| t.id)
                .and_then(|id| self.window_of(id).map(|w| self.shown_in(w) == id));
            match shown {
                Some(true) => self.stop_seen = true,
                Some(false) if self.stop_seen => self.stop_read = true,
                _ => {}
            }
        } else {
            self.stop_seen = false;
            self.stop_read = false;
        }
        if !self.automations_on {
            // Hidden by the switch: the tab goes, its place stays for when the switch is on again.
            if let Some(t) = self.tabs.automation().cloned() {
                self.tabs.automation_window = t.window;
                self.auto_was = Some(t);
                self.tabs.remove_automation();
            }
            if run == RunState::Stopped {
                self.stop_read = true;
            }
        } else if run.is_on() && !self.stop_read {
            if self.tabs.automation().is_none() {
                let was = self.auto_was.clone();
                self.tabs.add_automation(was.as_ref());
                if was.is_none() {
                    self.automation_seen();
                }
            }
            self.tabs.automation_last();
            self.auto_was = self.tabs.automation().cloned();
        } else if self.tabs.automation().is_some() {
            self.tabs.remove_automation();
            self.auto_was = None;
        }
    }

    /// The tab Enter on the Automation tab goes to: the one last talked from while it is still
    /// docked, else the docked window's first.
    pub(super) fn talk_tab(&self) -> u32 {
        let docked = self.tabs_in(0);
        self.talked_from
            .filter(|t| docked.contains(t) && !self.is_automation(*t))
            .or_else(|| docked.into_iter().find(|t| !self.is_automation(*t)))
            .unwrap_or(0)
    }

    /// The automation lines in `area`, newest at the foot, each one row: its tag in its
    /// feature's colour, then its text, amber for a pause or stop and red for a refusal. The
    /// wheel scrolls them.
    pub(super) fn automation_lines(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        tab: u32,
        area: Rect,
    ) {
        let body = self.body();
        let lh = p.line_height(&body);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let visible = (area.h / lh).floor().max(1.0) as usize;
        let count = self.auto.lines.len();
        let max = count.saturating_sub(visible);
        let scroll = self.scroll.entry(tab).or_insert(0);
        if ctx.over_quiet(&area) && ctx.input.wheel != 0.0 {
            if ctx.input.wheel > 0.0 {
                *scroll = (*scroll + 3).min(max);
            } else {
                *scroll = scroll.saturating_sub(3);
            }
            ctx.input.wheel = 0.0;
        }
        let scroll = (*scroll).min(max);
        let end = count - scroll;
        let start = end.saturating_sub(visible);
        let space = p.measure(&body, " ");
        p.list.push_clip(area);
        #[allow(clippy::cast_precision_loss)]
        let mut y = area.bottom() - lh * (end - start) as f32;
        for (_, line) in &self.auto.lines[start..end] {
            let (tag, tag_col, text) = line_tag(&line.text);
            let text = &capitalised(text);
            let tw = p.text(&body.colour(tag_col), area.x, y, &tag);
            let colour = line_colour(line.kind, TEXT);
            let shown = p.fit(&body, text, (area.w - tw - space).max(0.0));
            p.text(&body.colour(colour), area.x + tw + space, y, &shown);
            self.auto_shown.push((format!("{tag} {text}"), colour));
            y += lh;
        }
        p.list.pop_clip();
    }

    /// The Automation tab's bar over `input`, the input line's place, with `row` the chip's row:
    /// the glyph that pauses or resumes everything, and the sentence beside it.
    pub(super) fn automation_bar(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        input: Rect,
        row: Rect,
    ) {
        let k = p.scale;
        let run = self.auto.run;
        p.fill(input, 0xE020_1C14);
        p.fill(Rect::new(input.x, input.y, input.w, k), 0x80C8_B27A);
        let glyph = glyph_rect(row, k);
        self.controls.push((GLYPH.to_owned(), glyph));
        if kit::button(p, ctx, glyph, "", true) {
            self.auto_asks.push(if run.runs() {
                AutomationRequest::Pause
            } else {
                AutomationRequest::Resume
            });
        }
        let ink = 0xFFF2_DEB0;
        let mark = Rect::new(
            glyph.x + (glyph.w - glyph.h * 0.5) / 2.0,
            glyph.y + glyph.h * 0.25,
            glyph.h * 0.5,
            glyph.h * 0.5,
        );
        if run.runs() {
            pause_mark(p, mark, ink);
        } else {
            play_mark(p, mark, ink);
        }
        if ctx.input.hover(&glyph) {
            self.glyph_tip = Some(match run {
                _ if run.runs() => PAUSE_TIP,
                RunState::Stopped => STOPPED_TIP,
                _ => RESUME_TIP,
            });
        }
        let counting = match (run, self.auto.held) {
            (RunState::HeldByControls, Some(((_, left), seen))) => {
                Some(held_left(left.as_secs_f64() - (ctx.kit.time - seen)))
            }
            _ => None,
        };
        // While the hold counts down, Go hands the controls back at once.
        let mut after = glyph;
        if counting.is_some() {
            let go = go_rect(glyph, k);
            self.controls.push((GO.to_owned(), go));
            if kit::button_go(p, ctx, go, GO_LABEL, true) {
                self.auto_asks.push(AutomationRequest::HandBack);
            }
            if ctx.input.hover(&go) {
                self.glyph_tip = Some(GO_TIP);
            }
            after = go;
        }
        // While the player holds the controls a line along the top drains to the moment
        // automation goes on, full again with each action.
        if let Some(left) = counting {
            let line = Rect::new(
                input.x,
                input.y,
                (input.w * left).round(),
                (2.0 * k).round(),
            );
            p.fill(line, 0xFFF3_CF8A);
            self.controls.push((HOLD.to_owned(), line));
        }
        let said = sentence(run);
        let colour = match run {
            RunState::Running => 0xFFB9_E9C1,
            _ => 0xFFF3_CF8A,
        };
        let style = TextStyle::new(Family::Body, 12.0, colour).edge(0xFF00_0000);
        let x = after.right() + 8.0 * k;
        let shown = p.fit(&style, said, (input.right() - 6.0 * k - x).max(0.0));
        let top = p.text_top(&style, row.y, row.h);
        p.text(&style, x.round(), top, &shown);
        self.auto_shown.push((said.to_owned(), colour));
        self.controls.push((
            "Automation Sentence".to_owned(),
            Rect::new(x, input.y, input.right() - x, input.h),
        ));
    }

    /// The bar's place in a window of its own: along the foot of its lines `lines`, as the
    /// docked window's input line stands.
    pub(super) fn popped_bar(lines: Rect, k: f32) -> (Rect, Rect) {
        let input = Rect::new(
            lines.x + 4.0 * k,
            lines.bottom() - (INPUT_H + 4.0) * k,
            lines.w - 8.0 * k,
            INPUT_H * k,
        );
        (input, chip_row(input, k))
    }

    /// The Automation tab's mark on its tab `tr`, drawn with its label `label`: a dot before the
    /// name, green while the run goes on and amber while it is paused or stopped.
    pub(super) fn automation_dot(&self, p: &mut Painter<'_>, tr: Rect, label: &str) {
        let k = p.scale;
        let pal = *p.art.palette();
        let style = TextStyle::new(Family::Body, 12.0, pal.label).edge(pal.edge);
        let tw = p.measure(&style, label);
        let d = (8.0 * k).round();
        let x = tr.x + (tr.w - tw) / 2.0 + k;
        let dot = Rect::new(x.round(), (tr.y + (tr.h - d) / 2.0).round(), d, d);
        kit::pill(p, dot, if self.auto.run.runs() { OK } else { AT });
    }
}

/// The row the chip stands in on the input line `input`.
pub(super) fn chip_row(input: Rect, k: f32) -> Rect {
    let inner = Rect::new(input.x, input.y + k, input.w, input.h - k);
    Rect::new(
        inner.x,
        inner.y + CHIP_PAD * k,
        inner.w,
        inner.h - 2.0 * CHIP_PAD * k,
    )
}

/// `text` with its first letter a capital, as a line after its tag reads.
fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Two bars filling `r`: pause.
fn pause_mark(p: &mut Painter<'_>, r: Rect, colour: Argb) {
    let w = (r.w * 0.3).round().max(1.0);
    p.fill(Rect::new(r.x.round(), r.y.round(), w, r.h.round()), colour);
    p.fill(
        Rect::new((r.right() - w).round(), r.y.round(), w, r.h.round()),
        colour,
    );
}

/// A triangle pointing right, filling `r`, drawn a pixel column at a time: resume.
fn play_mark(p: &mut Painter<'_>, r: Rect, colour: Argb) {
    let cols = r.w.round().max(1.0);
    let mut x = 0.0;
    while x < cols {
        let half = r.h / 2.0 * (1.0 - x / cols);
        p.fill(
            Rect::new(
                (r.x + x).round(),
                (r.y + r.h / 2.0 - half).round(),
                1.0,
                (half * 2.0).round().max(1.0),
            ),
            colour,
        );
        x += 1.0;
    }
}
