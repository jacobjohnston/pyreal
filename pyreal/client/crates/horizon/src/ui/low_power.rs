//! Low-Power Mode's card: the only thing drawn while the world isn't. The character and where
//! they stand, their vitals, what automation is doing, the last tells, what the running feature
//! adds (components, takings, AI spend) and the client's own CPU, memory and power.

use std::collections::VecDeque;

use pyreal_client_runtime::monitor;

use super::game::{ChatLine, GameState};
use super::paint::{Painter, TextStyle};
use crate::art::Family;
use crate::draw::{DrawList, Rect};

/// The tells kept for the card.
pub const TELLS_KEPT: usize = 3;

/// What the card remembers between frames: the last tells, whoever sent them and when, and the
/// rows the running feature asked for.
#[derive(Debug, Default)]
pub struct CardMemory {
    /// Newest last: who, and when in seconds since 1970.
    pub tells: VecDeque<(String, u64)>,
    /// Rows the running feature adds, by name: "Components", "AI today", "Today".
    pub rows: Vec<(String, String)>,
    /// Every line the card showed when it was last drawn, for tests.
    pub texts: Vec<String>,
}

impl CardMemory {
    /// Keep the tells among this frame's chat lines.
    pub fn note_chat(&mut self, lines: &[ChatLine], wall: u64) {
        for l in lines.iter().filter(|l| l.chat_type == 3) {
            let Some(who) = crate::ui::chat::tell_partner(l) else {
                continue;
            };
            self.tells.retain(|(w, _)| *w != who);
            self.tells.push_back((who, wall));
            while self.tells.len() > TELLS_KEPT {
                self.tells.pop_front();
            }
        }
    }
}

/// How long ago `then` was, at `now`, both in seconds since 1970: "just now", "a minute ago",
/// "5 minutes ago", "an hour ago", "3 hours ago".
#[must_use]
pub fn ago(then: u64, now: u64) -> String {
    let secs = now.saturating_sub(then);
    match secs {
        0..60 => "just now".to_owned(),
        60..120 => "a minute ago".to_owned(),
        120..3_600 => format!("{} minutes ago", secs / 60),
        3_600..7_200 => "an hour ago".to_owned(),
        _ => format!("{} hours ago", secs / 3_600),
    }
}

/// How long something has lasted: "a minute", "12 minutes", "an hour", "6 hours".
#[must_use]
pub fn lasted(secs: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // whole minutes
    let minutes = (secs.max(0.0) / 60.0) as u64;
    match minutes {
        0 | 1 => "a minute".to_owned(),
        2..60 => format!("{minutes} minutes"),
        60..120 => "an hour".to_owned(),
        _ => format!("{} hours", minutes / 60),
    }
}

/// Where the character stands, in the map's coordinates: "42.1N, 33.6E".
#[must_use]
pub fn coords_words((ns, ew): (f32, f32)) -> String {
    let (n, e) = (
        if ns < 0.0 { 'S' } else { 'N' },
        if ew < 0.0 { 'W' } else { 'E' },
    );
    format!("{:.1}{n}, {:.1}{e}", ns.abs(), ew.abs())
}

/// The card's rows: name and value.
#[must_use]
pub fn card_rows(
    state: &GameState,
    view: &crate::ui::panels::automation::AutomationView,
    memory: &CardMemory,
) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for (f, v) in view.features.iter().filter(|(_, v)| v.on) {
        let doing = v
            .doing
            .clone()
            .filter(|d| !d.trim().is_empty())
            .map(|d| match &v.supplies {
                Some(s) => format!("{d} {s}"),
                None => d,
            })
            .unwrap_or_else(|| "On".to_owned());
        rows.push((f.name().to_owned(), doing));
    }
    {
        use crate::ui::panels::automation::RunState;
        match view.run {
            RunState::Paused | RunState::HeldAway | RunState::Stopped => {
                rows.push(("Automation".to_owned(), view.run_line.clone()));
            }
            RunState::Off if rows.is_empty() => {
                rows.push(("Automation".to_owned(), "Nothing is running".to_owned()));
            }
            _ => {}
        }
    }
    if let Some((who, at)) = memory.tells.back() {
        rows.push((
            "Last tell".to_owned(),
            format!("{who}, {}", ago(*at, state.wall)),
        ));
    }
    rows.extend(memory.rows.iter().cloned());
    if let Some(f) = &state.monitor {
        rows.push(("CPU".to_owned(), monitor::cpu_short(f)));
        rows.push(("Memory".to_owned(), monitor::memory_words(f.memory)));
        rows.push((monitor::power_label(f).to_owned(), monitor::power_words(f)));
    }
    rows
}

/// The line under the card.
pub const FOOT: &str = "The world isn't drawn to save power. Click or press a key to see it.";

/// The card's colours.
const CARD: u32 = 0xF014_1210;
const EDGE: u32 = 0x90C8_B080;
const HEALTH: u32 = 0xFFC8_1E22;
const STAMINA: u32 = 0xFFE0_9E1C;
const MANA: u32 = 0xFF1A_70B4;

/// Draw the card, alone, in the middle of a cleared screen.
#[allow(clippy::too_many_arguments)]
pub fn draw_card(
    list: &mut DrawList,
    art: &crate::art::Art,
    colours: &crate::ui::colours::Colours,
    scale: f32,
    screen: (f32, f32),
    state: &GameState,
    view: &crate::ui::panels::automation::AutomationView,
    memory: &mut CardMemory,
) {
    list.clear();
    let mut p = Painter {
        list,
        art,
        scale,
        screen,
        fade: 1.0,
    };
    let k = scale;
    let text = TextStyle::new(Family::Body, 14.0, colours.text()).edge(colours.edge());
    let name_style = TextStyle::new(Family::Body, 13.0, colours.dim()).edge(colours.edge());
    let value = TextStyle::new(Family::Body, 13.0, colours.text()).edge(colours.edge());
    let head = TextStyle::new(Family::Heading, 18.0, colours.text()).edge(colours.edge());
    let foot = TextStyle::new(Family::Body, 12.0, colours.dim()).edge(colours.edge());

    let w = (440.0 * k).min(screen.0 - 16.0 * k);
    let pad = 18.0 * k;
    let inner = w - 2.0 * pad;
    let name_w = 120.0 * k;
    let rows = card_rows(state, view, memory);
    let who = if state.name.is_empty() {
        "Pyreal".to_owned()
    } else {
        match state.coords.filter(|_| !state.in_dungeon) {
            Some(c) => format!("{} at {}", state.name, coords_words(c)),
            None => state.name.clone(),
        }
    };
    let wrapped: Vec<(String, Vec<String>)> = rows
        .iter()
        .map(|(n, v)| (n.clone(), p.wrap(&value, v, inner - name_w)))
        .collect();
    let foot_lines = p.wrap(&foot, FOOT, inner);
    let row_h = 18.0 * k;
    #[allow(clippy::cast_precision_loss)] // a handful of lines
    let h = pad
        + 26.0 * k
        + 22.0 * k
        + if state.in_world { 20.0 * k } else { 0.0 }
        + 10.0 * k
        + row_h * wrapped.iter().map(|(_, v)| v.len().max(1)).sum::<usize>() as f32
        + 10.0 * k
        + 16.0 * k * foot_lines.len() as f32
        + pad;
    let r = Rect::new(
        ((screen.0 - w) / 2.0).round(),
        ((screen.1 - h) / 2.0).round().max(0.0),
        w,
        h,
    );
    p.fill(Rect::new(0.0, 0.0, screen.0, screen.1), 0xFF08_0808);
    p.fill(r, CARD);
    p.outline(r, 1.0_f32.max(k.floor()), EDGE);
    memory.texts.clear();
    let (x, mut y) = (r.x + pad, r.y + pad);
    p.text(&head, x, y, "Low-Power Mode");
    memory.texts.push("Low-Power Mode".to_owned());
    y += 26.0 * k;
    p.text(&text, x, y, &who);
    memory.texts.push(who);
    y += 22.0 * k;
    if state.in_world {
        let gap = 8.0 * k;
        let bw = (inner - 2.0 * gap) / 3.0;
        for (i, (v, colour)) in [
            (&state.health, HEALTH),
            (&state.stamina, STAMINA),
            (&state.mana, MANA),
        ]
        .into_iter()
        .enumerate()
        {
            #[allow(clippy::cast_precision_loss)] // three bars
            let bx = x + (bw + gap) * i as f32;
            let bar = Rect::new(bx, y, bw, 8.0 * k);
            p.fill(bar, 0xFF20_2020);
            p.fill(
                Rect::new(bx, y, bw * v.ratio().clamp(0.0, 1.0), 8.0 * k),
                colour,
            );
        }
        y += 20.0 * k;
    }
    y += 10.0 * k;
    for (name, lines) in &wrapped {
        p.text(&name_style, x, y, name);
        memory.texts.push(name.clone());
        for l in lines {
            p.text(&value, x + name_w, y, l);
            y += row_h;
        }
        if lines.is_empty() {
            y += row_h;
        }
    }
    for (_, v) in &rows {
        memory.texts.push(v.clone());
    }
    y += 10.0 * k;
    for l in &foot_lines {
        p.text(&foot, x, y, l);
        y += 16.0 * k;
    }
    memory.texts.push(FOOT.to_owned());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_words() {
        assert_eq!(ago(100, 130), "just now");
        assert_eq!(ago(100, 170), "a minute ago");
        assert_eq!(ago(100, 400), "5 minutes ago");
        assert_eq!(ago(0, 4_000), "an hour ago");
        assert_eq!(ago(0, 3 * 3_600 + 5), "3 hours ago");
        assert_eq!(lasted(30.0), "a minute");
        assert_eq!(lasted(12.0 * 60.0), "12 minutes");
        assert_eq!(lasted(61.0 * 60.0), "an hour");
        assert_eq!(lasted(6.0 * 3_600.0 + 9.0), "6 hours");
        assert_eq!(coords_words((42.06, -33.61)), "42.1N, 33.6W");
        assert_eq!(coords_words((-0.5, 12.0)), "0.5S, 12.0E");
    }

    /// Only tells to the player are kept, the newest last, one per person, three at most.
    #[test]
    fn the_card_keeps_the_last_three_tells_to_the_player() {
        let mut m = CardMemory::default();
        let line = |t: u8, s: &str| ChatLine {
            chat_type: t,
            text: s.to_owned(),
            window: 0,
        };
        m.note_chat(
            &[
                line(3, "Alba tells you, \"buffs please\""),
                line(4, "You tell Alba, \"coming\""),
                line(2, "Borin says, \"hi\""),
                line(3, "Kaelis tells you, \"str 7?\""),
            ],
            100,
        );
        m.note_chat(
            &[
                line(3, "Mira tells you, \"hi\""),
                line(3, "Dun tells you, \"hey\""),
            ],
            200,
        );
        m.note_chat(&[line(3, "Kaelis tells you, \"again\"")], 300);
        let who: Vec<&str> = m.tells.iter().map(|(w, _)| w.as_str()).collect();
        assert_eq!(who, ["Mira", "Dun", "Kaelis"]);
        assert_eq!(m.tells.back(), Some(&("Kaelis".to_owned(), 300)));
    }
}
