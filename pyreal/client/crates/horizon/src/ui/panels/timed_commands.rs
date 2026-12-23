//! RynthSuite's Timed Commands window (RynthAi's `TimedCommandsWindow`): the three lists (this
//! character, this server, all characters) as tabs, one row a command: on or off, the command,
//! every how many seconds, the first run after login in seconds, only while the macro runs, when
//! it runs next, Run Now and Remove; Add Command under them. Every edit goes to the run controller
//! as a `/ra timed` word, which keeps the lists and their files.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::automation::TimedRow;
use super::Windows;
use crate::draw::Rect;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// The typed boxes' keyboard ids: a field's base and the row's number.
const COMMAND_FIELD: u32 = 0x0C4A_8000;
const SECONDS_FIELD: u32 = 0x0C4A_8100;
const FIRST_FIELD: u32 = 0x0C4A_8200;
/// The tabs, in the lists' order, and each one's word in `/ra timed`.
const TABS: [(&str, &str); 3] = [
    ("This character", "char"),
    ("This server", "server"),
    ("All characters", "all"),
];

/// A box being typed into: the list, the row, its field and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedTyping {
    pub list: usize,
    pub row: usize,
    pub field: u32,
    pub text: String,
    /// Its text changed since the box was entered.
    pub edited: bool,
}

impl Windows {
    /// The window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn timed_commands_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        panel: Rect,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.rynthai.state.prefs.size;
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        self.timed_body(&mut ui, panel);
        ui.flush_text();
        let (controls, _, tip) = ui.finish();
        self.timed_controls = controls;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
    }

    /// Send `/ra timed <list> <rest>`.
    fn timed_word(&mut self, list: usize, rest: &[&str]) {
        let mut words = vec!["timed", TABS[list].1];
        words.extend_from_slice(rest);
        self.automation_word(&words);
    }

    #[allow(clippy::too_many_lines)]
    fn timed_body(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect) {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let row_h = ui.px(26.0);
        let list = self.timed_tab.min(TABS.len() - 1);
        let tabs_r = Rect::new(panel.x, panel.y, panel.w, ctl);
        let labels: Vec<&str> = TABS.iter().map(|(l, _)| *l).collect();
        if let Some(chosen) = flat::tabs(ui, "list", tabs_r, &labels, Some(list), None) {
            self.timed_tab = chosen;
            self.timed_typing = None;
            self.timed_scroll = 0.0;
        }
        let head = Rect::new(
            panel.x,
            tabs_r.bottom() + ui.px(4.0),
            panel.w,
            ui.px(flat::ROW_H),
        );
        let foot = Rect::new(panel.x, panel.bottom() - ctl, panel.w, ctl);
        let area = Rect::new(
            panel.x,
            head.bottom() + ui.px(2.0),
            panel.w,
            foot.y - gap - head.bottom() - ui.px(2.0),
        );
        let w = area.w - ui.px(flat::SCROLL_W + 4.0);
        let x0 = area.x + ui.px(4.0);
        let on_x = x0;
        let command_x = on_x + ctl + gap;
        let gone_x = area.x + w - ctl;
        let run_x = gone_x - ui.px(2.0) - ctl;
        let next_w = ui.px(96.0);
        let next_x = run_x - gap - next_w;
        let macro_x = next_x - gap - ctl;
        let number_w = ui.px(56.0);
        let first_x = macro_x - gap - number_w;
        let seconds_x = first_x - gap - number_w;
        let command_w = (seconds_x - gap - command_x).max(ui.px(60.0));
        flat::table_head(
            ui,
            head,
            &[
                ("Command", command_x + ui.px(2.0)),
                ("Every (s)", seconds_x + ui.px(2.0)),
                ("First (s)", first_x + ui.px(2.0)),
                ("Next", next_x + ui.px(2.0)),
            ],
        );
        let rows: Vec<TimedRow> = self.automation.view.timed[list].clone();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen rows.
        let content = row_h * rows.len() as f32;
        let offset = flat::scroll(ui, "scroll", area, content, &mut self.timed_scroll);
        let top = area.y - offset;
        if rows.is_empty() {
            let style = ui.style(Face::Narrow11, t.dim, 0.0);
            let note = "No timed commands in this list. Click Add Command to make one.";
            ui.text(style, x0, area.y, ui.px(flat::ROW_H), note);
        }
        let mut words: Vec<Vec<String>> = Vec::new();
        ui.flush_text();
        ui.p.list.push_clip(area);
        // Another box may be entered on the frame this one is left.
        let was = self.timed_typing.clone();
        for (n, r) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen rows.
            let y = top + n as f32 * row_h;
            let band = Rect::new(area.x, y, w, row_h);
            if band.bottom() < area.y || band.y > area.bottom() {
                ui.ctx.input.nav.note_hidden(band);
                continue;
            }
            flat::table_row(ui, band, n, flat::RowMark::default());
            let cy = y + (row_h - ctl) / 2.0;
            let number = (n + 1).to_string();
            let n32 = u32::try_from(n).unwrap_or(0);
            if let Some(on) = flat::check(
                ui,
                &format!("on {n}"),
                Rect::new(on_x, cy, ctl, ctl),
                "",
                r.enabled,
                Look::Plain,
            ) {
                words.push(vec![if on { "on" } else { "off" }.into(), number.clone()]);
            }
            let boxes = [
                (
                    "command",
                    COMMAND_FIELD,
                    command_x,
                    command_w,
                    r.command.clone(),
                    flat::Entry {
                        max: 200,
                        ..flat::Entry::words()
                    },
                ),
                (
                    "seconds",
                    SECONDS_FIELD,
                    seconds_x,
                    number_w,
                    r.seconds.to_string(),
                    flat::Entry::figures(),
                ),
                (
                    "first",
                    FIRST_FIELD,
                    first_x,
                    number_w,
                    r.first_after.to_string(),
                    flat::Entry::figures(),
                ),
            ];
            for (field, base, x, bw, shown, kind) in boxes {
                let id = base + n32;
                // While it is typed into, the box holds what was typed, not the list's copy.
                let mut text = match &was {
                    Some(tt) if tt.list == list && tt.row == n && tt.field == base => {
                        tt.text.clone()
                    }
                    _ => shown.clone(),
                };
                let before = text.clone();
                flat::entry(
                    ui,
                    &format!("{field} {n}"),
                    Rect::new(x, cy, bw, ctl),
                    &mut text,
                    &mut self.typing_field,
                    id,
                    kind,
                );
                let held = |tt: &&TimedTyping| tt.list == list && tt.row == n && tt.field == base;
                let edited = was.as_ref().filter(held).is_some_and(|tt| tt.edited);
                if self.typing_field == id {
                    self.timed_typing = Some(TimedTyping {
                        list,
                        row: n,
                        field: base,
                        text: text.clone(),
                        edited: text != before || edited,
                    });
                    if text != before && (base == COMMAND_FIELD || !text.trim().is_empty()) {
                        let mut w = vec!["set".to_owned(), number.clone(), field.to_owned()];
                        w.extend(text.split_whitespace().map(str::to_owned));
                        words.push(w);
                    }
                } else {
                    if self.timed_typing.as_ref().filter(held).is_some() {
                        self.timed_typing = None;
                    }
                    if edited && base == SECONDS_FIELD {
                        // The interval starts again from the number the box was left at.
                        let typed = text.trim();
                        let left_at = if typed.is_empty() { &shown } else { typed };
                        words.push(vec![
                            "set".into(),
                            number.clone(),
                            "every".into(),
                            left_at.to_owned(),
                        ]);
                    }
                }
            }
            let only = r.macro_only;
            if let Some(on) = flat::check(
                ui,
                &format!("macro {n}"),
                Rect::new(macro_x, cy, ctl, ctl),
                "",
                only,
                Look::Plain,
            ) {
                words.push(vec![
                    "set".into(),
                    number.clone(),
                    "macro".into(),
                    if on { "on" } else { "off" }.into(),
                ]);
            }
            if ui.ctx.input.hover(&Rect::new(macro_x, cy, ctl, ctl)) {
                ui.tip(
                    "Only While the Macro Runs",
                    &["It waits while the macro is stopped."],
                );
            }
            let style = ui.style(Face::Narrow11, t.dim, 0.0);
            ui.text(style, next_x, y, row_h, &r.next);
            let run_look = if r.command.is_empty() {
                Look::Off("")
            } else {
                Look::Plain
            };
            if flat::icon_key(
                ui,
                &format!("run {n}"),
                Rect::new(run_x, cy, ctl, ctl),
                Glyph::Play,
                run_look,
                None,
                "Run Now\nSays this command now; the next run is one interval later.",
            ) {
                words.push(vec!["run".into(), number.clone()]);
            }
            if flat::icon_key(
                ui,
                &format!("remove {n}"),
                Rect::new(gone_x, cy, ctl, ctl),
                Glyph::X,
                Look::Danger,
                None,
                "Remove\nRemoves this command.",
            ) {
                words.push(vec!["remove".into(), number.clone()]);
                self.timed_typing = None;
                self.typing_field = 0;
            }
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        let add = Rect::new(foot.x, foot.y, ui.px(120.0), foot.h);
        if flat::key_tip(
            ui,
            "Add Command",
            add,
            "Add Command",
            Look::Plain,
            "Add Command\nAdds a command to this list, said every 600 seconds once you type it.",
        ) {
            words.push(vec!["blank".into()]);
            // The new row's command box takes the keyboard, scrolled into view.
            self.typing_field = COMMAND_FIELD + u32::try_from(rows.len()).unwrap_or(0);
            self.timed_scroll = f32::MAX;
        }
        for w in words {
            let rest: Vec<&str> = w.iter().map(String::as_str).collect();
            self.timed_word(list, &rest);
        }
    }
}
