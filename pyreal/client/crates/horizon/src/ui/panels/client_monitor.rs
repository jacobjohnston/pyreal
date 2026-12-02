//! The Client Monitor window: the client's own CPU now and over ten minutes, memory in use, frames
//! each second and power, from the monitor's figures ([`crate::ui::game::GameState::monitor`]).
//! Opened from the Automation window's Log tab.

use pyreal_client_runtime::monitor;

use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::{Painter, TextStyle};

/// The window's first line: who, where, and Low-Power's time.
#[must_use]
pub fn head_line(state: &GameState) -> String {
    let who = match (state.name.trim(), state.world.as_deref().map(str::trim)) {
        ("", _) => "This client".to_owned(),
        (name, Some(world)) if !world.is_empty() => format!("{name} on {world}"),
        (name, _) => name.to_owned(),
    };
    match state.low_power_for {
        Some(secs) => format!(
            "{who}, in Low-Power Mode for the last {}.",
            crate::ui::low_power::lasted(secs)
        ),
        None => format!("{who}."),
    }
}

/// The window's rows, name and value, from the monitor's figures.
#[must_use]
pub fn rows(f: &monitor::Figures) -> [(&'static str, String); 4] {
    [
        ("CPU", monitor::cpu_words(f)),
        (
            "Memory",
            format!("{} in use", monitor::memory_words(f.memory)),
        ),
        ("Frames", monitor::frames_words(f.frames)),
        (monitor::power_label(f), monitor::power_words(f)),
    ]
}

/// What the window says before the first figures.
pub const WAITING: &str = "The first figures show a second after the client starts.";

impl Windows {
    /// The Client Monitor: who and where, then CPU, memory, frames and power.
    pub(super) fn client_monitor_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
    ) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let name = TextStyle::new(Family::Body, 14.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let left = body.x + 10.0 * k;
        let width = body.w - 20.0 * k;
        let mut y = body.y + 4.0 * k;
        let head = head_line(state);
        for l in p.wrap(&text, &head, width) {
            p.text(&text, left, y, &l);
            y += 20.0 * k;
        }
        self.automation.texts.push(head);
        y += 8.0 * k;
        let Some(f) = state.monitor.as_ref() else {
            p.text(&name, left, y, WAITING);
            self.automation.texts.push(WAITING.to_owned());
            return;
        };
        let value_x = left + 130.0 * k;
        for (n, v) in rows(f) {
            p.text(&name, left, y, n);
            for l in p.wrap(&text, &v, width - 130.0 * k) {
                p.text(&text, value_x, y, &l);
                y += 20.0 * k;
            }
            self.automation.texts.push(n.to_owned());
            self.automation.texts.push(v);
            y += 4.0 * k;
        }
        if ctx.input.hover(&body) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }
}
