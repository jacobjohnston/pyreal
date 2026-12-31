//! RynthSuite's Day/Night timer on the HUD (RynthAi's `DayNightWindow`): the sun or the moon, the
//! real time until the next dusk or dawn, and the hour's name, on a clear background or a dark box.
//! It is dragged where it stands, sized with Ctrl and the wheel, and hidden with a right-click or
//! `/ra daynight`. Whether it shows and its box are the RynthAi panel's prefs; its place is the
//! HUD layout's.

use pyreal_client_contract::view::DayClock;
use pyreal_rynthai_panel::flat;
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::Windows;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::layout::Touch;
use crate::ui::paint::Painter;

/// Its name in the HUD layout, and what the HUD Layout window calls it.
pub const ELEMENT: &str = "day-night";
pub const TITLE: &str = "Day/Night Timer";

/// Its size, in RynthAi pixels: wide enough for the longest countdown beside the longest hour.
const SIZE: (f32, f32) = (186.0, 26.0);
/// Where it starts, in layout units: beside the radar, under the effects and those ending soon.
const FROM_RIGHT: f32 = 446.0;
const TOP: f32 = 154.0;

const PAD: f32 = 5.0;
const ROW: f32 = 16.0;
const MARK: f32 = 14.0;
const GAP: f32 = 4.0;
const RADIUS: f32 = 4.0;
const SUN: u32 = 0xFFF2_C14E;
const MOON: u32 = 0xFFB8_C7F0;
/// Under the words and the mark on a clear background.
const SHADOW: u32 = 0xD800_0000;

/// What it shows before the world has given its time.
const UNKNOWN: &str = "\u{2014}";

const LENGTHS: &str =
    "A Dereth day is 2 h 7 min of real time: 63.5 minutes of day, then 63.5 of night.";
const HELP: &str =
    "Drag to move it. Ctrl and the mouse wheel change its size. Right-click to hide it.";
const BOX_HELP: &str =
    "/ra daynight box puts it on a dark box, and /ra daynight clear takes the box away.";

/// A countdown in real time: "1h 4m" and "23m" from ten minutes (whole minutes, rounded up),
/// "4m 10s" under ten, "45s" under one.
#[must_use]
pub fn countdown(left: u32) -> String {
    match left {
        0..60 => format!("{left}s"),
        60..600 => format!("{}m {}s", left / 60, left % 60),
        _ => match left.div_ceil(60) {
            m @ 0..60 => format!("{m}m"),
            m => format!("{}h {}m", m / 60, m % 60),
        },
    }
}

/// What comes next, and what it is now.
const fn names(clock: &DayClock) -> (&'static str, &'static str) {
    if clock.day {
        ("Night", "Day")
    } else {
        ("Day", "Night")
    }
}

/// The timer's words: "Night in 23m".
#[must_use]
pub fn label(clock: &DayClock) -> String {
    format!("{} in {}", names(clock).0, countdown(clock.left))
}

/// What the tooltip and `/ra daynight` say of the time.
fn says(clock: &DayClock) -> String {
    let (next, now) = names(clock);
    let left = match (clock.left / 60, clock.left % 60) {
        (0, s) => format!("{s} s"),
        (m, s) => format!("{m} min {s} s"),
    };
    format!(
        "{now} now ({}). {next} comes at {}, in {left} of real time.",
        clock.hour, clock.next_hour
    )
}

impl Windows {
    /// Whether the timer shows: RynthSuite is on and the player has turned it on.
    #[must_use]
    pub const fn day_night_shown(&self) -> bool {
        self.rynthsuite && self.rynthai.state.prefs.day_night
    }

    /// Show or hide the timer, and keep that.
    pub fn show_day_night(&mut self, on: bool) {
        self.rynthai.state.prefs.day_night = on;
        self.rynthai.save();
    }

    /// Put the timer on its dark box or a clear background, and keep that.
    pub fn box_day_night(&mut self, on: bool) {
        self.rynthai.state.prefs.day_night_box = on;
        self.rynthai.save();
    }

    /// `/ra daynight [show|hide|toggle|box|clear]`: what to tell the player.
    pub(super) fn day_night_word(&mut self, rest: &str, state: &GameState) -> String {
        match rest {
            "box" | "background" => {
                self.box_day_night(true);
                return "The Day/Night timer is on a dark box. Use /ra daynight clear to take the box away.".to_owned();
            }
            "clear" | "transparent" | "nobox" => {
                self.box_day_night(false);
                return "The Day/Night timer has a clear background. Use /ra daynight box to put it on a dark box.".to_owned();
            }
            _ => {}
        }
        let show = match rest {
            "" | "toggle" => !self.day_night_shown(),
            "show" | "open" | "on" => true,
            "hide" | "close" | "off" => false,
            _ => return "/ra daynight takes show, hide, box or clear.".to_owned(),
        };
        self.show_day_night(show);
        let mut said = format!("Day/Night timer {}.", if show { "shown" } else { "hidden" });
        if let Some(clock) = &state.day_clock {
            said.push(' ');
            said.push_str(&says(clock));
        }
        said
    }

    /// The timer on the HUD, and what the pointer does to it this frame. Its tooltip goes in `tip`.
    pub fn day_night(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        tip: &mut Option<(String, Vec<String>)>,
    ) -> Touch {
        let mut touch = Touch::default();
        if !self.day_night_shown() || !state.in_world {
            return touch;
        }
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let boxed = self.rynthai.state.prefs.day_night_box;
        let x = (p.screen.0 - FROM_RIGHT * p.scale).max(0.0).round();
        let y = (TOP * p.scale).round();
        let mut ui = Ui::with_theme(p, &mut ctx.kit, 100, theme);
        let t = ui.t;
        let r = Rect::new(x, y, ui.px(SIZE.0).round(), ui.px(SIZE.1).round());
        // The whole of it takes the pointer, a clear background too.
        crate::ui::layout::stand_in(ui.p, r);
        let hit = ui.hit(ELEMENT, r, true);
        if boxed {
            flat::fill(&mut ui, r, RADIUS, Theme::a(t.bg, 0.94));
            flat::edge(&mut ui, r, RADIUS, t.line);
        } else if hit.over {
            flat::fill(&mut ui, r, RADIUS, Theme::a(t.bg, 0.45));
        }

        let clock = state.day_clock.as_ref();
        let (glyph, colour) = match clock {
            Some(c) if !c.day => (Glyph::Moon, MOON),
            Some(_) => (Glyph::Sun, SUN),
            None => (Glyph::Sun, t.faint),
        };
        let (pad, row) = (ui.px(PAD), ui.px(ROW));
        let shadow = ui.px(1.0).round().max(1.0);
        let mark = Rect::new(r.x + pad, r.y + pad, ui.px(MARK), row);
        if !boxed {
            flat::icon(&mut ui, glyph, mark.offset(shadow, shadow), 13.0, SHADOW);
        }
        flat::icon(&mut ui, glyph, mark, 13.0, colour);

        let text = clock.map_or_else(|| UNKNOWN.to_owned(), label);
        let ink = if clock.is_some() { t.text } else { t.faint };
        let tx = mark.right() + ui.px(GAP);
        let words = ui.measure(&ui.style(Face::NarrowBold11, ink, 0.0), &text);
        let mut lines = vec![(Face::NarrowBold11, ink, tx, text)];
        // The hour's name at the right, only where it fits whole.
        if let Some(c) = clock {
            let faded = if boxed {
                t.faint
            } else {
                Theme::a(t.text, 0.8)
            };
            let w = ui.measure(&ui.style(Face::Narrow9, faded, 0.0), &c.hour);
            let at = r.right() - pad - w;
            if tx + words + ui.px(8.0) <= at {
                lines.push((Face::Narrow9, faded, at, c.hour.clone()));
            }
        }
        for (face, ink, x, text) in lines {
            if !boxed {
                let under = ui.style(face, SHADOW, 0.0);
                ui.text(under, x + shadow, mark.y + shadow, row, &text);
            }
            let style = ui.style(face, ink, 0.0);
            ui.text(style, x, mark.y, row, &text);
        }
        ui.flush_text();

        if hit.over {
            let input = &mut *ui.ctx.input;
            touch.take = hit.click;
            if input.ctrl {
                touch.wheel = std::mem::take(&mut input.wheel);
            }
            if !input.down[0] {
                let now = clock.map_or_else(
                    || "The time of this world isn't known yet.".to_owned(),
                    says,
                );
                let lines = [&now, LENGTHS, HELP, BOX_HELP].map(str::to_owned).to_vec();
                *tip = Some((TITLE.to_owned(), lines));
            }
        }
        if hit.right {
            self.show_day_night(false);
        }
        touch
    }
}

#[cfg(test)]
mod tests {
    use super::countdown;

    #[test]
    fn the_countdown_is_rynthsuites() {
        for (left, says) in [
            (0, "0s"),
            (45, "45s"),
            (60, "1m 0s"),
            (250, "4m 10s"),
            (599, "9m 59s"),
            (600, "10m"),
            (1_321, "23m"),
            (3_540, "59m"),
            (3_541, "1h 0m"),
            (3_810, "1h 4m"),
        ] {
            assert_eq!(countdown(left), says);
        }
    }
}
