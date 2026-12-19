//! The Meta panel's Schedule view, RynthCore's MetaFace.Schedule: RynthAi's Meta Manager, which
//! loads a meta when a timer runs out.
//!
//! ```text
//!   [x Manager] Poll [5] min [poll now]
//!   Wait up to [60] s  Gap [30] s  [x While stopped]
//!   34 quest timer(s), /myquests 2m 00s ago.
//!   #  [on] [up][dn] [play][del]  quest x ready -> farm.af          ready
//!   [+ New Rule] [Re-arm all]
//! ```
//!
//! Every change is one of the Meta Manager's commands, which RynthAi carries out on its tick.
//! Nothing here loads a meta or says anything in chat. The times come as wall times, so the
//! countdowns tick here between views.

use pyreal_rynthai_panel::flat::{self, Look, RowMark};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::{Face, Ui};
use pyreal_ui_kit::draw::Argb;

use super::{faded, fit, index_of, off_unless, same, tip_on, BoxLook, MetaFace, Pal, View};
use crate::draw::Rect;
use crate::ui::panels::automation::{
    MetaRequest, MetaScheduleCmd, MetaScheduleRule, MetaScheduleView,
};

const TRIGGER_NAMES: [&str; 4] = [
    "Quest ready (/myquests timer)",
    "After N minutes on the meta",
    "Every N minutes",
    "Countdown (you start it)",
];

/// The Schedule view's own state: the rule open in its editor (`Some(None)` a new one), the
/// rule's settings as edited and its boxes, the settings' boxes, the meta pickers' lists, and how
/// far the lists are scrolled.
#[derive(Debug, Clone, Default)]
pub(super) struct Sched {
    edit: Option<Option<usize>>,
    rule: MetaScheduleRule,
    quest: String,
    minutes: String,
    poll: String,
    wait: String,
    gap: String,
    /// The settings the boxes were last filled from.
    filled: Option<(i32, i32, i32)>,
    meta_picks: Vec<String>,
    only_picks: Vec<String>,
    scroll: f32,
    editor_scroll: f32,
    editor_h: f32,
}

/// A number of minutes as RynthCore shows one, to two places at most.
fn num(text: &str) -> String {
    match text.trim().parse::<f64>() {
        Ok(v) => {
            let s = format!("{v:.2}");
            let s = s.trim_end_matches('0').trim_end_matches('.');
            if s.is_empty() || s == "-0" {
                "0".to_owned()
            } else {
                s.to_owned()
            }
        }
        Err(_) => text.trim().to_owned(),
    }
}

/// 12s, 4m 05s, 3h 20m, 2d 4h.
fn span(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 86_400 {
        format!("{}d {}h", s / 86_400, (s % 86_400) / 3600)
    } else if s >= 3600 {
        format!("{}h {:02}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

/// A rule in a line: its trigger, the meta it is held to, the meta it loads, once.
fn rule_text(r: &MetaScheduleRule) -> String {
    let trig = match r.trigger {
        0 => format!(
            "quest {} ready",
            if r.quest.is_empty() { "?" } else { &r.quest }
        ),
        1 => format!("{} min on the meta", num(&r.minutes)),
        2 => format!("every {} min", num(&r.minutes)),
        _ => format!("{} min countdown", num(&r.minutes)),
    };
    let on = if r.only_on_meta.is_empty() {
        String::new()
    } else {
        format!(" (on {})", r.only_on_meta)
    };
    format!(
        "{trig}{on} -> {}{}",
        if r.meta.is_empty() { "?" } else { &r.meta },
        if r.repeat { "" } else { "  [once]" }
    )
}

/// A long state cut short for the right-hand column.
fn short(state: &str) -> String {
    match state {
        "no /myquests yet" => "no data yet".to_owned(),
        "/myquests is off on this server" => "no /myquests".to_owned(),
        "not started" => "not started".to_owned(),
        _ if state.chars().count() > 18 => state.chars().take(18).collect::<String>() + "…",
        _ => state.to_owned(),
    }
}

/// The right-hand column: the state's words, else the time left, "ready" or "never".
fn when_text(pal: &Pal, r: &MetaScheduleRule, now_ms: i64) -> (String, Argb) {
    let state = r.state.as_str();
    if state.starts_with("error") {
        return ("error".to_owned(), pal.danger);
    }
    if state.starts_with("waiting") || state == "switching" {
        return (state.to_owned(), pal.amber);
    }
    if r.fired {
        return ("fired".to_owned(), pal.mute);
    }
    if state.contains("holding") {
        return ("holding".to_owned(), pal.teal);
    }
    match r.due_ms {
        None if !state.is_empty() => (short(state), pal.mute),
        Some(-1) => ("never".to_owned(), pal.mute),
        None => ("-".to_owned(), pal.mute),
        Some(due) => {
            let left = due - now_ms;
            if left <= 0 {
                ("ready".to_owned(), pal.ok)
            } else {
                (span(left), pal.text_dim)
            }
        }
    }
}

fn rule_tooltip(r: &MetaScheduleRule, i: usize, first: bool) -> String {
    let trigger = TRIGGER_NAMES[usize::try_from(r.trigger.clamp(0, 3)).unwrap_or(0)];
    let mut s = format!("Rule {}: {trigger}\n", i + 1);
    if r.trigger == 0 {
        s += &format!(
            "Quest: {}\n",
            if r.quest.is_empty() {
                "(none)"
            } else {
                &r.quest
            }
        );
    } else {
        s += &format!("Minutes: {}\n", num(&r.minutes));
    }
    s += &format!(
        "Loads: {}\n",
        if r.meta.is_empty() { "(none)" } else { &r.meta }
    );
    if !r.only_on_meta.is_empty() {
        s += &format!("Only while on: {}\n", r.only_on_meta);
    }
    s += if r.repeat { "Repeats" } else { "Once" };
    if r.fire_count > 0 {
        s += &format!(", fired {}x this session", r.fire_count);
    }
    if !r.state.is_empty() {
        s += &format!("\n{}", r.state);
    }
    if first {
        s += "\nThis rule is the first match and fires next.";
    }
    s += "\nClick to edit.";
    s
}

impl MetaFace {
    pub(super) fn show_schedule(&mut self) {
        self.view = View::Schedule;
        self.sched.edit = None;
    }

    fn mm(&mut self, cmd: MetaScheduleCmd) {
        self.out.push(MetaRequest::Schedule(cmd));
    }

    /// The meta pickers' lists, from the files.
    pub(super) fn refresh_schedule_picks(&mut self) {
        let metas: Vec<String> = self
            .data
            .files
            .iter()
            .filter(|(f, _)| !f.is_empty())
            .map(|(f, _)| f.clone())
            .collect();
        let mut only = vec!["(any meta)".to_owned()];
        only.extend(metas.iter().cloned());
        self.sched.meta_picks = metas;
        self.sched.only_picks = only;
    }

    /// The settings' boxes from a new view, unless one is being typed in.
    fn refresh_schedule_fields(&mut self, sc: &MetaScheduleView) {
        let now = (sc.poll_minutes, sc.max_wait_seconds, sc.min_gap_seconds);
        if self.sched.filled == Some(now) || self.focus != 0 {
            return;
        }
        self.sched.filled = Some(now);
        self.sched.poll = sc.poll_minutes.to_string();
        self.sched.wait = sc.max_wait_seconds.to_string();
        self.sched.gap = sc.min_gap_seconds.to_string();
    }

    /// The wall time now, in Unix milliseconds, counted on from the view's.
    fn wall_ms(&self, sc: &MetaScheduleView) -> i64 {
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: milliseconds.
        let since = ((self.now - self.snap_at).max(0.0) * 1000.0) as i64;
        sc.now_ms + since
    }

    pub(super) fn schedule_view(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let pal = Pal::of(&ui.t);
        let (x, w) = (area.x, area.w);
        let mut y = area.y;
        self.mode_row(ui, x, y, w);
        y += ui.px(22.0) + ui.px(4.0);
        y = Self::separator(ui, x, y, w) + ui.px(4.0);
        let Some(sc) = self.data.schedule.clone() else {
            let style = ui.style(Face::Narrow10, pal.mute, 0.0);
            ui.text(
                style,
                x,
                y,
                ui.px(16.0),
                "  The Meta Manager is not available.",
            );
            return;
        };
        self.refresh_schedule_fields(&sc);
        if self.sched.edit.is_some() {
            self.schedule_editor(ui, Rect::new(x, y, w, area.bottom() - y));
            return;
        }
        y = self.schedule_settings(ui, &sc, x, y);
        y = self.schedule_status_line(ui, &sc, x, y, w);
        y = Self::separator(ui, x, y, w) + ui.px(4.0);
        let bottom_h = ui.px(24.0);
        let list_h = (area.bottom() - y - bottom_h - ui.px(9.0)).max(ui.px(40.0));
        self.schedule_rules(ui, &sc, Rect::new(x, y, w, list_h));
        y += list_h + ui.px(4.0);
        y = Self::separator(ui, x, y, w) + ui.px(4.0);
        let new_w = self.btn_w(ui, Some(Glyph::Plus), "New Rule", 80.0);
        if self.button(
            ui,
            "schedule new rule",
            Rect::new(x, y, new_w, ui.px(24.0)),
            Some(Glyph::Plus),
            "New Rule",
            Look::Lit,
        ) {
            let rule = MetaScheduleRule {
                meta: self.sched.meta_picks.first().cloned().unwrap_or_default(),
                enabled: true,
                repeat: true,
                minutes: "30".to_owned(),
                ..MetaScheduleRule::default()
            };
            self.open_schedule_editor(None, &rule);
        }
        if !sc.rules.is_empty() {
            let rw = self.btn_w(ui, Some(Glyph::Undo), "Re-arm all", 86.0);
            let rr = Rect::new(x + new_w + ui.px(4.0), y, rw, ui.px(24.0));
            if self.button(
                ui,
                "schedule rearm all",
                rr,
                Some(Glyph::Undo),
                "Re-arm all",
                Look::Plain,
            ) {
                self.mm(MetaScheduleCmd::Reset(None));
            }
            tip_on(ui, rr, "Clear every rule's fired / error / holding state");
        }
    }

    /// [x Manager] Poll \[5\] min [poll now], then Wait up to \[60\] s  Gap \[30\] s  [x While stopped].
    /// The y under them.
    #[allow(clippy::too_many_lines)]
    fn schedule_settings(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        sc: &MetaScheduleView,
        x0: f32,
        y: f32,
    ) -> f32 {
        let mut x = x0;
        let on = sc.enabled;
        let tx = x;
        if self.toggle(
            ui,
            "manager",
            &mut x,
            y,
            Some(if on {
                Glyph::CheckSquare
            } else {
                Glyph::Square
            }),
            "Manager",
            on,
        ) {
            if let Some(s) = &mut self.data.schedule {
                s.enabled = !on;
            }
            self.mm(MetaScheduleCmd::Enabled(!on));
        }
        tip_on(
            ui,
            Rect::new(tx, y, x - tx, ui.px(22.0)),
            "Off by default. While on, it loads the first due rule's meta. /ra metamgr on and /ra metamgr off switch it too.",
        );
        x += ui.px(4.0);
        let mut poll = std::mem::take(&mut self.sched.poll);
        if let Some(n) = self.number_field(
            ui,
            "Poll",
            "poll minutes",
            &mut poll,
            "min",
            &mut x,
            y,
            30.0,
            "How often it sends /myquests, at least 1 minute apart. It sends only while on and with a quest rule.",
        ) {
            if n >= 1 {
                self.mm(MetaScheduleCmd::PollMinutes(n));
            }
        }
        self.sched.poll = poll;
        let pr = Rect::new(x, y, ui.px(24.0), ui.px(22.0));
        if self.icon_button(
            ui,
            "poll now",
            pr,
            Glyph::ArrowsClockwise,
            10.0,
            off_unless(Look::Plain, on),
        ) {
            self.mm(MetaScheduleCmd::PollNow);
        }
        tip_on(ui, pr, "Check /myquests now");

        let y = y + ui.px(22.0) + ui.px(4.0);
        let mut x = x0;
        let mut wait = std::mem::take(&mut self.sched.wait);
        if let Some(n) = self.number_field(
            ui,
            "Wait up to",
            "max wait",
            &mut wait,
            "s",
            &mut x,
            y,
            34.0,
            "A switch waits until the bot is not fighting, looting, buffing or in a portal. It waits at most this long, then it switches anyway.",
        ) {
            self.mm(MetaScheduleCmd::MaxWait(n.max(0)));
        }
        self.sched.wait = wait;
        let mut gap = std::mem::take(&mut self.sched.gap);
        if let Some(n) = self.number_field(
            ui,
            "Gap",
            "min gap",
            &mut gap,
            "s",
            &mut x,
            y,
            34.0,
            "At least this long between two switches.",
        ) {
            self.mm(MetaScheduleCmd::MinGap(n.max(0)));
        }
        self.sched.gap = gap;
        let stopped = sc.allow_while_stopped;
        let sx = x;
        if self.toggle(
            ui,
            "while stopped",
            &mut x,
            y,
            Some(if stopped {
                Glyph::CheckSquare
            } else {
                Glyph::Square
            }),
            "While stopped",
            stopped,
        ) {
            if let Some(s) = &mut self.data.schedule {
                s.allow_while_stopped = !stopped;
            }
            self.mm(MetaScheduleCmd::AllowStopped(!stopped));
        }
        tip_on(
            ui,
            Rect::new(sx, y, x - sx, ui.px(22.0)),
            "Also switch metas while the macro has not been started. With this off it waits for the macro to run. Nothing switches during a pause, after Stop All or with RynthSuite off.",
        );
        y + ui.px(24.0)
    }

    /// "Label \[box\] unit" at (`x`, `y`): a whole number once the box is left after an edit.
    #[allow(clippy::too_many_arguments)]
    fn number_field(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        label: &str,
        name: &str,
        text: &mut String,
        unit: &str,
        x: &mut f32,
        y: f32,
        box_w: f32,
        tip: &str,
    ) -> Option<i32> {
        let pal = Pal::of(&ui.t);
        let style = ui.style(Face::Narrow10, pal.mute, 0.0);
        let h = ui.px(22.0);
        *x += ui.text(style, *x, y, h, label) + ui.px(4.0);
        let r = Rect::new(*x, y, ui.px(box_w), h);
        let b = self.text_box(
            ui,
            name,
            r,
            text,
            BoxLook {
                numeric: true,
                max: 7,
                ..BoxLook::default()
            },
        );
        tip_on(ui, r, tip);
        *x += r.w + ui.px(3.0);
        *x += ui.text(style, *x, y, h, unit) + ui.px(8.0);
        (b.done || b.entered)
            .then(|| text.trim().parse::<i32>().ok())
            .flatten()
    }

    /// The poll line and the last switch. The y under them.
    fn schedule_status_line(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        sc: &MetaScheduleView,
        x: f32,
        y: f32,
        w: f32,
    ) -> f32 {
        let pal = Pal::of(&ui.t);
        let now = self.wall_ms(sc);
        let poll = if !sc.enabled {
            "Off. Nothing is loaded or polled.".to_owned()
        } else if sc.server_disabled {
            "The server has /myquests turned off, so quest rules can't fire.".to_owned()
        } else if !sc.polling {
            "There are no quest rules, so /myquests is not polled.".to_owned()
        } else {
            match sc.last_poll_ms.filter(|&ms| ms != 0) {
                None => "Waiting for the first /myquests.".to_owned(),
                Some(at) => format!(
                    "{} quest {}, /myquests {} ago.",
                    sc.quest_count,
                    if sc.quest_count == 1 {
                        "timer"
                    } else {
                        "timers"
                    },
                    span(now - at)
                ),
            }
        };
        let style = ui.style(
            Face::Narrow9,
            if sc.server_disabled {
                pal.amber
            } else {
                pal.mute
            },
            0.0,
        );
        let lh = ui.p.line_height(&style) + ui.px(2.0);
        let shown = fit(ui, &style, &poll, w);
        ui.text(style, x, y, lh, &shown);
        let mut y = y + lh;
        if !sc.last_switch.is_empty() {
            let last = match sc.last_switch_ms.filter(|&ms| ms > 0) {
                Some(at) => format!("Last: {}, {} ago", sc.last_switch, span(now - at)),
                None => format!("Last: {}", sc.last_switch),
            };
            let style = ui.style(Face::Narrow9, pal.teal, 0.0);
            let shown = fit(ui, &style, &last, w);
            ui.text(style, x, y, lh, &shown);
            y += lh;
        }
        y + ui.px(4.0)
    }

    #[allow(clippy::too_many_lines)]
    fn schedule_rules(&mut self, ui: &mut Ui<'_, '_, '_>, sc: &MetaScheduleView, list: Rect) {
        let pal = Pal::of(&ui.t);
        if sc.rules.is_empty() {
            let style = ui.style(Face::Narrow10, pal.mute, 0.0);
            let lh = ui.px(16.0);
            ui.text(
                style,
                list.x,
                list.y + ui.px(4.0),
                lh,
                "  No rules. New Rule adds one that loads a meta when a timer runs out.",
            );
            ui.text(
                style,
                list.x,
                list.y + ui.px(4.0) + lh,
                lh,
                "  The first due rule from the top wins.",
            );
            return;
        }
        let now = self.wall_ms(sc);
        let h = ui.px(20.0);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few rules.
        let content = sc.rules.len() as f32 * h;
        let mut scroll = self.sched.scroll;
        let bar = flat::scroll(ui, "schedule scroll", list, content, &mut scroll);
        self.sched.scroll = scroll;
        let w = list.w - bar;
        ui.flush_text();
        ui.p.list.push_clip(list);
        let look = Look::Plain;
        for (i, r) in sc.rules.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few rules.
            let p = Rect::new(list.x, list.y - scroll + i as f32 * h, w, h);
            if p.bottom() < list.y || p.y > list.bottom() {
                continue;
            }
            let first = sc.first_match == Some(i) && sc.enabled;
            // The first rule due is marked as the row the Manager is at.
            flat::table_row(
                ui,
                p,
                i,
                RowMark {
                    selected: false,
                    active: first,
                },
            );
            let mut x = p.x + ui.px(1.0);
            let ns = ui.style(Face::Narrow10, pal.mute, 0.0);
            ui.text(ns, x + ui.px(2.0), p.y, h, &(i + 1).to_string());
            x += ui.px(16.0);
            let y2 = p.y + ui.px(2.0);
            let er = Rect::new(x, y2, ui.px(14.0), ui.px(16.0));
            if self.icon_button(
                ui,
                &format!("schedule {i} enabled"),
                er,
                if r.enabled {
                    Glyph::CheckSquare
                } else {
                    Glyph::Square
                },
                10.0,
                if r.enabled { Look::Lit } else { Look::Plain },
            ) {
                self.mm(MetaScheduleCmd::RuleEnabled(i, !r.enabled));
                if let Some(s) = &mut self.data.schedule {
                    s.rules[i].enabled = !r.enabled;
                }
            }
            tip_on(
                ui,
                er,
                if r.enabled {
                    "On. Click to turn this rule off."
                } else {
                    "Off. Click to turn it on."
                },
            );
            x += ui.px(16.0);
            let small = ui.px(16.0);
            let ur = Rect::new(x + ui.px(1.0), y2, small, small);
            if self.icon_button(
                ui,
                &format!("schedule {i} up"),
                ur,
                Glyph::ArrowUp,
                9.0,
                off_unless(look, i > 0),
            ) {
                self.mm(MetaScheduleCmd::Move(i, -1));
                if let Some(s) = &mut self.data.schedule {
                    s.rules.swap(i, i - 1);
                }
                break;
            }
            tip_on(ui, ur, "Higher priority");
            x += ui.px(18.0);
            let dr = Rect::new(x + ui.px(1.0), y2, small, small);
            if self.icon_button(
                ui,
                &format!("schedule {i} down"),
                dr,
                Glyph::ArrowDown,
                9.0,
                off_unless(look, i + 1 < sc.rules.len()),
            ) {
                self.mm(MetaScheduleCmd::Move(i, 1));
                if let Some(s) = &mut self.data.schedule {
                    s.rules.swap(i, i + 1);
                }
                break;
            }
            tip_on(ui, dr, "Lower priority");
            x += ui.px(18.0);
            let cr = Rect::new(x + ui.px(1.0), y2, small, small);
            if r.trigger == 3 {
                let running = r.countdown_ends_ms.is_some();
                if self.icon_button(
                    ui,
                    &format!("schedule {i} countdown"),
                    cr,
                    if running { Glyph::Stop } else { Glyph::Play },
                    9.0,
                    if running { Look::Danger } else { Look::Plain },
                ) {
                    self.mm(if running {
                        MetaScheduleCmd::CountdownStop(i)
                    } else {
                        MetaScheduleCmd::CountdownStart(i, String::new())
                    });
                }
                tip_on(
                    ui,
                    cr,
                    &if running {
                        "Stop the countdown".to_owned()
                    } else {
                        format!("Start the countdown for {} min", num(&r.minutes))
                    },
                );
            } else if r.fired || r.state.starts_with("error") || r.state.contains("holding") {
                if self.icon_button(
                    ui,
                    &format!("schedule {i} rearm"),
                    cr,
                    Glyph::Undo,
                    9.0,
                    Look::Plain,
                ) {
                    self.mm(MetaScheduleCmd::Reset(Some(i)));
                }
                tip_on(ui, cr, "Re-arm this rule");
            }
            x += ui.px(18.0);
            let xr = Rect::new(x + ui.px(1.0), y2, ui.px(18.0), small);
            if self.icon_button(
                ui,
                &format!("schedule {i} delete"),
                xr,
                Glyph::Trash,
                9.0,
                Look::Danger,
            ) {
                self.mm(MetaScheduleCmd::Delete(i));
                if let Some(s) = &mut self.data.schedule {
                    s.rules.remove(i);
                }
                break;
            }
            tip_on(ui, xr, "Delete rule");
            x += ui.px(22.0);

            // The text and the time left or state. A click edits it.
            let text_w = p.right() - x;
            let tr = Rect::new(x, p.y, text_w.max(1.0), h);
            let open = ui.hit(&format!("schedule {i} edit"), tr, true);
            if open.over {
                ui.tip_text(&rule_tooltip(r, i, first));
            }
            if open.click {
                let rule = r.clone();
                self.open_schedule_editor(Some(i), &rule);
                break;
            }
            let (when, when_colour) = when_text(&pal, r, now);
            let ws = ui.style(
                Face::Narrow10,
                if r.enabled {
                    when_colour
                } else {
                    faded(when_colour)
                },
                0.0,
            );
            let when_w = ui.measure(&ws, &when);
            let ts = ui.style(
                Face::Narrow10,
                if r.enabled {
                    pal.text_dim
                } else {
                    faded(pal.text_dim)
                },
                0.0,
            );
            let shown = fit(
                ui,
                &ts,
                &rule_text(r),
                (text_w - when_w - ui.px(14.0)).max(ui.px(10.0)),
            );
            ui.text(ts, x + ui.px(3.0), p.y, h, &shown);
            ui.text(ws, p.right() - when_w - ui.px(4.0), p.y, h, &when);
        }
        ui.flush_text();
        ui.p.list.pop_clip();
    }

    fn open_schedule_editor(&mut self, index: Option<usize>, r: &MetaScheduleRule) {
        self.sched.edit = Some(index);
        self.sched.rule = r.clone();
        self.sched.quest.clone_from(&r.quest);
        self.sched.minutes = num(&r.minutes);
        self.sched.editor_scroll = 0.0;
    }

    /// The rule editor: When, the quest or minutes, the meta it loads, the meta it is held to,
    /// Repeat or Once, and Add Rule or Save Rule.
    #[allow(clippy::too_many_lines)]
    fn schedule_editor(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let pal = Pal::of(&ui.t);
        let editing = self.sched.edit.flatten();
        let mut scroll = self.sched.editor_scroll;
        let bar = flat::scroll(
            ui,
            "schedule editor scroll",
            area,
            self.sched.editor_h,
            &mut scroll,
        );
        self.sched.editor_scroll = scroll;
        let (x, w) = (area.x, area.w - bar);
        let h22 = ui.px(22.0);
        ui.flush_text();
        ui.p.list.push_clip(area);
        let y0 = area.y - scroll;
        let mut y = y0;
        let bold = ui.style(Face::NarrowBold11, pal.teal, 0.0);
        let lh = ui.p.line_height(&bold) + ui.px(4.0);
        let title =
            editing.map_or_else(|| "New rule".to_owned(), |i| format!("Edit rule {}", i + 1));
        ui.text(bold, x, y, lh, &title);
        y += lh;
        let field_label = |ui: &mut Ui<'_, '_, '_>, y: f32, text: &str| -> f32 {
            let style = ui.style(Face::Narrow10, pal.mute, 0.0);
            let lh = ui.p.line_height(&style) + ui.px(4.0);
            ui.text(style, x, y + ui.px(1.0), lh, text);
            y + ui.px(1.0) + lh
        };

        y = field_label(ui, y, "When:");
        let names: Vec<String> = TRIGGER_NAMES.iter().map(|s| (*s).to_owned()).collect();
        let trig = usize::try_from(self.sched.rule.trigger.clamp(0, 3)).unwrap_or(0);
        if let Some(p) = self.picker(
            ui,
            "schedule when",
            TRIGGER_NAMES[trig],
            &names,
            Some(trig),
            Rect::new(x, y, w, h22),
            None,
            None,
        ) {
            self.sched.rule.trigger = i32::try_from(p).unwrap_or(0);
        }
        y += h22 + ui.px(4.0);

        if self.sched.rule.trigger == 0 {
            y = field_label(ui, y, "Quest, as /myquests shows it in any case:");
            let mut quest = std::mem::take(&mut self.sched.quest);
            let b = self.text_box(
                ui,
                "schedule quest",
                Rect::new(x, y, w, h22),
                &mut quest,
                BoxLook {
                    hint: "e.g. blightlordlairwait1008",
                    ..BoxLook::default()
                },
            );
            if b.edited {
                quest.trim().clone_into(&mut self.sched.rule.quest);
            }
            self.sched.quest = quest;
        } else {
            y = field_label(
                ui,
                y,
                match self.sched.rule.trigger {
                    1 => "Minutes on the current meta:",
                    2 => "Every how many minutes:",
                    _ => "Countdown minutes, started with the play button or /ra metamgr start:",
                },
            );
            let mut minutes = std::mem::take(&mut self.sched.minutes);
            let b = self.text_box(
                ui,
                "schedule minutes",
                Rect::new(x, y, ui.px(80.0), h22),
                &mut minutes,
                BoxLook {
                    hint: "30",
                    numeric: true,
                    max: 15,
                    ..BoxLook::default()
                },
            );
            if b.edited && minutes.trim().parse::<f64>().is_ok_and(|m| m >= 0.0) {
                minutes.trim().clone_into(&mut self.sched.rule.minutes);
            }
            self.sched.minutes = minutes;
        }
        y += h22 + ui.px(4.0);

        y = field_label(ui, y, "Load meta:");
        let metas = self.sched.meta_picks.clone();
        let meta = self.sched.rule.meta.clone();
        let shown = if meta.is_empty() {
            "Select a meta...".to_owned()
        } else {
            meta.clone()
        };
        if let Some(p) = self.picker(
            ui,
            "schedule meta",
            &shown,
            &metas,
            index_of(&metas, &meta),
            Rect::new(x, y, w, h22),
            None,
            None,
        ) {
            self.sched.rule.meta.clone_from(&metas[p]);
        }
        y += h22 + ui.px(4.0);

        y = field_label(ui, y, "Only while this meta is loaded:");
        let only = self.sched.only_picks.clone();
        let on = self.sched.rule.only_on_meta.clone();
        let sel = if on.is_empty() {
            Some(0)
        } else {
            only.iter().position(|s| same(s, &on))
        };
        let shown = if on.is_empty() {
            only.first()
                .cloned()
                .unwrap_or_else(|| "(any meta)".to_owned())
        } else {
            on
        };
        if let Some(p) = self.picker(
            ui,
            "schedule only on",
            &shown,
            &only,
            sel,
            Rect::new(x, y, w, h22),
            None,
            None,
        ) {
            self.sched.rule.only_on_meta = if p == 0 {
                String::new()
            } else {
                only[p].clone()
            };
        }
        y += h22 + ui.px(4.0) + ui.px(2.0) + ui.px(4.0);

        let mut tx = x;
        let repeat = self.sched.rule.repeat;
        let rx = tx;
        if self.toggle(ui, "schedule repeat", &mut tx, y, None, "Repeat", repeat) {
            self.sched.rule.repeat = true;
        }
        tip_on(
            ui,
            Rect::new(rx, y, tx - rx, h22),
            "Fires every time its timer runs out",
        );
        let ox = tx;
        if self.toggle(ui, "schedule once", &mut tx, y, None, "Once", !repeat) {
            self.sched.rule.repeat = false;
        }
        tip_on(
            ui,
            Rect::new(ox, y, tx - ox, h22),
            "Fires once, then waits until you re-arm it",
        );
        y += h22 + ui.px(4.0) + ui.px(2.0) + ui.px(4.0);
        y = Self::separator(ui, x, y, w) + ui.px(4.0);

        let r = &self.sched.rule;
        let valid = !r.meta.is_empty() && (r.trigger != 0 || !r.quest.is_empty());
        let invalid_tip = if r.meta.is_empty() {
            "Pick a meta to load"
        } else {
            "Name the quest"
        };
        let save_label = if editing.is_none() {
            "Add Rule"
        } else {
            "Save Rule"
        };
        let style = ui.style(Face::Narrow10, ui.t.text, 0.0);
        let sw = ui.measure(&style, save_label) + ui.px(20.0);
        let sr = Rect::new(x, y, sw, h22);
        if self.button(
            ui,
            "schedule save",
            sr,
            None,
            save_label,
            off_unless(Look::Lit, valid),
        ) {
            let send = self.sched.rule.clone();
            self.mm(match editing {
                None => MetaScheduleCmd::Add(send),
                Some(i) => MetaScheduleCmd::Update(i, send),
            });
            self.sched.edit = None;
            self.focus = 0;
        }
        if !valid {
            tip_on(ui, sr, invalid_tip);
        }
        if self.button(
            ui,
            "schedule cancel",
            Rect::new(x + sw + ui.px(6.0), y, ui.px(60.0), h22),
            None,
            "Cancel",
            Look::Plain,
        ) {
            self.sched.edit = None;
            self.focus = 0;
        }
        y += h22 + ui.px(4.0);
        if editing.is_some() {
            let style = ui.style(Face::Narrow9, pal.mute, 0.0);
            let lh = ui.p.line_height(&style);
            ui.text(
                style,
                x,
                y,
                lh,
                "Saving re-arms the rule and clears its fired mark and its error.",
            );
            y += lh;
        }
        self.sched.editor_h = y - y0;
        ui.flush_text();
        ui.p.list.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_minutes_read_as_metaface_shows_them() {
        assert_eq!(span(12_400), "12s");
        assert_eq!(span(245_000), "4m 05s");
        assert_eq!(span(12_000_000), "3h 20m");
        assert_eq!(span(187_200_000), "2d 4h");
        assert_eq!(num("30"), "30");
        assert_eq!(num("2.50"), "2.5");
        assert_eq!(num("1.234"), "1.23");
    }

    #[test]
    fn a_rule_reads_as_its_trigger_and_the_meta_it_loads() {
        let r = MetaScheduleRule {
            trigger: 0,
            quest: "lairwait".into(),
            meta: "farm.af".into(),
            repeat: false,
            ..MetaScheduleRule::default()
        };
        assert_eq!(rule_text(&r), "quest lairwait ready -> farm.af  [once]");
        let r = MetaScheduleRule {
            trigger: 2,
            minutes: "15".into(),
            only_on_meta: "a.af".into(),
            meta: "b.af".into(),
            repeat: true,
            ..MetaScheduleRule::default()
        };
        assert_eq!(rule_text(&r), "every 15 min (on a.af) -> b.af");
    }
}
