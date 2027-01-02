//! RynthSuite's Active Gear window (RynthAi's `ActiveGearWindow`): the worn items with spells, one
//! row each, with whether its magic is on and why not, its mana, how long that lasts and how many
//! of its spells are on. Check Items identifies them again. The run controller reads and judges
//! them (`pyreal_automation::active_gear`).

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::{fixed, Theme};
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::automation::{AutomationRequest, GearRow, GearState, GearView};
use super::crafting::wrapped;
use super::Windows;
use crate::draw::Rect;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// The columns: a name, its share of the width and what it says.
const COLUMNS: [(&str, f32, &str); 6] = [
    ("Item", 2.4, "The item's name."),
    ("Slot", 1.0, "Where it is worn."),
    (
        "Active",
        0.6,
        "Yes, No, or ? when it can't be told yet. Point at one for the reason.",
    ),
    (
        "Mana",
        1.1,
        "Its mana and the most it holds, from when it was last identified.",
    ),
    (
        "Time Left",
        0.9,
        "An estimate of how long its mana lasts, from when it was last identified.",
    ),
    (
        "Spells",
        0.7,
        "How many of its spells are on. Point at one for the list.",
    ),
];

/// The info key's words.
const HELP: &str = "Active Gear\nThe items you wear that have spells, as in Mag-Tools' mana tracker.\n\nActive is Yes when one of an item's spells is on you or on the item itself. It is No when the item is out of mana, when you lack the Arcane Lore or the skill it needs, or when none of its spells were on when it was last identified. It is ? when that can't be told yet, because the item has not been identified since you put it on.\n\nThe server doesn't say how mana burns down. The time left is an estimate from the item's mana and its mana rate when it was last identified.\n\nCheck Items identifies each worn item again, one every 1.5 seconds.\n\n/ra gear says the summary in chat and opens this window. /ra gear list says a line for each item.";

impl Windows {
    /// The window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn active_gear_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        panel: Rect,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.drawn_size();
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        self.gear_body(&mut ui, panel);
        ui.flush_text();
        let (controls, texts, tip) = ui.finish();
        self.gear_controls = controls;
        self.gear_texts = texts;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
    }

    fn gear_body(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect) {
        let t = ui.t;
        let view = self.automation.view.gear.clone();
        let y = self.gear_top(ui, panel, view.as_ref());
        let Some(view) = view.filter(|v| !v.summary.is_empty() && !v.rows.is_empty()) else {
            return;
        };
        let head = Rect::new(panel.x, y, panel.w, ui.px(flat::ROW_H));
        let top = head.bottom() + ui.px(2.0);
        let area = Rect::new(panel.x, top, panel.w, (panel.bottom() - top).max(0.0));
        let w = area.w - ui.px(flat::SCROLL_W + 4.0);
        let pad = ui.px(6.0);
        let total: f32 = COLUMNS.iter().map(|c| c.1).sum();
        let mut x = area.x;
        let cells = COLUMNS.map(|(_, share, _)| {
            let cell = (x, w * share / total);
            x += cell.1;
            cell
        });
        let names: Vec<(&str, f32)> = COLUMNS
            .iter()
            .zip(cells)
            .map(|(c, (x, _))| (c.0, x + pad))
            .collect();
        flat::table_head(ui, head, &names);
        for ((name, _, tip), (x, cw)) in COLUMNS.iter().zip(cells) {
            if ui.ctx.over_quiet(&Rect::new(x, head.y, cw, head.h)) {
                ui.tip(name, &[tip]);
            }
        }
        let row_h = ui.px(flat::ROW_H);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen rows.
        let content = row_h * view.rows.len() as f32;
        flat::scroll(ui, "scroll", area, content, &mut self.gear_scroll);
        let offset = self.gear_scroll;
        ui.flush_text();
        ui.p.list.push_clip(area);
        for (n, r) in view.rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen rows.
            let y = area.y - offset + n as f32 * row_h;
            let band = Rect::new(area.x, y, w, row_h);
            if band.bottom() < area.y || band.y > area.bottom() {
                ui.ctx.input.nav.note_hidden(band);
                continue;
            }
            flat::table_row(ui, band, n, flat::RowMark::default());
            let time_faded = matches!(r.time_left.as_str(), "-" | "?");
            let texts = [
                (r.name.as_str(), t.text),
                (r.slot.as_str(), t.dim),
                match r.state {
                    GearState::On => ("Yes", fixed::ST_TEXT),
                    GearState::Off => ("No", fixed::HP_TEXT),
                    GearState::Unknown => ("?", fixed::GOLD),
                },
                (r.mana.as_str(), if r.mana_low { t.hi } else { t.text }),
                (
                    r.time_left.as_str(),
                    match (time_faded, r.time_short) {
                        (true, _) => t.faint,
                        (_, true) => t.hi,
                        _ => t.text,
                    },
                ),
                (r.spells.as_str(), t.text),
            ];
            for ((text, colour), (x, cw)) in texts.into_iter().zip(cells) {
                let style = ui.style(Face::Narrow11, colour, 0.0);
                let shown = flat::fitted(ui, &style, text, cw - 2.0 * pad);
                ui.text(style, x + pad, y, row_h, &shown);
            }
            // The part of the row in the list's own area.
            let (from, to) = (y.max(area.y), band.bottom().min(area.bottom()));
            let cell = |c: usize| Rect::new(cells[c].0, from, cells[c].1, (to - from).max(0.0));
            ui.note(&format!("item {n}"), cell(0));
            ui.note(&format!("active {n}"), cell(2));
            ui.note(&format!("spells {n}"), cell(5));
            if ui.ctx.over_quiet(&cell(0)) || ui.ctx.over_quiet(&cell(2)) {
                row_tip(ui, r, true);
            } else if ui.ctx.over_quiet(&cell(5)) {
                row_tip(ui, r, false);
            }
        }
        ui.flush_text();
        ui.p.list.pop_clip();
    }

    /// The summary with Check Items and the info key beside it, and what is under way under
    /// them. Where the list starts.
    fn gear_top(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect, view: Option<&GearView>) -> f32 {
        let t = ui.t;
        let (gap, ctl) = (ui.px(4.0), ui.px(flat::CONTROL_H));
        let line_h = ui.px(16.0);
        let info = Rect::new(panel.right() - ctl, panel.y, ctl, ctl);
        flat::icon_key(ui, "info", info, Glyph::Info, Look::Plain, None, HELP);
        let check_w = ui.px(92.0);
        let check = Rect::new(info.x - gap - check_w, panel.y, check_w, ctl);
        let checking = view.and_then(|v| v.checking);
        let asked = checking.map(|(n, of)| format!("Identifying: {n} of {of} asked so far."));
        let look = match (&asked, view) {
            (Some(why), _) => Look::Off(why),
            (_, None) => Look::Off("You are not in the world."),
            _ => Look::Plain,
        };
        let tip = "Check Items\nIdentifies each worn item again, one every 1.5 seconds, so its mana and spells are up to date. Also /ra gear check.";
        if flat::key_tip(ui, "Check Items", check, "Check Items", look, tip) {
            self.automation.request(AutomationRequest::CheckGear);
        }

        let (status, listed) = match view {
            None => ("Active Gear shows once you are in the world.", false),
            Some(v) if v.summary.is_empty() => ("Reading your gear\u{2026}", false),
            Some(v) => (v.summary.as_str(), !v.rows.is_empty()),
        };
        let style = ui.style(Face::Narrow11, if listed { t.text } else { t.dim }, 0.0);
        let room = check.x - gap - ui.px(8.0) - panel.x;
        let lines = wrapped(ui, &style, room, status);
        let mut y = panel.y;
        // A line alone stands level with the keys beside it.
        let first_h = if lines.len() == 1 { ctl } else { line_h };
        for line in &lines {
            ui.text(style, panel.x + ui.px(4.0), y, first_h, line);
            y += first_h;
        }
        y = y.max(check.bottom()) + gap;
        let note = match (checking, view) {
            (Some((n, of)), _) => Some((
                format!("Identifying worn items: {n} of {of} asked\u{2026}"),
                t.dim,
            )),
            (_, Some(v)) if !v.summary.is_empty() && !v.readable => Some((
                "Your enchantments can't be read yet, so only mana and requirements are judged."
                    .to_owned(),
                t.hi,
            )),
            _ => None,
        };
        if let Some((note, colour)) = note {
            let style = ui.style(Face::Narrow11, colour, 0.0);
            ui.text(style, panel.x + ui.px(4.0), y, line_h, &note);
            y += line_h + gap;
        }
        y
    }
}

/// The tooltip of a row: its name, whether it is active and why with `verdict`, and its spells.
fn row_tip(ui: &mut Ui<'_, '_, '_>, r: &GearRow, verdict: bool) {
    let mut lines = Vec::new();
    if verdict {
        let head = match r.state {
            GearState::On => "Active",
            GearState::Off => "Not active",
            GearState::Unknown => "Can't tell yet",
        };
        lines.push(if r.reason.is_empty() {
            head.to_owned()
        } else {
            format!("{head}: {}", r.reason)
        });
    }
    let mark = |on: bool| if on { "on" } else { "--" };
    let spells = r.spell_list.iter();
    lines.extend(spells.map(|(name, on)| format!("{}   {name}", mark(*on))));
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    ui.tip(&r.name, &lines);
}
