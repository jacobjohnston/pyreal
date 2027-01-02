//! RynthSuite's Dirty Fighting window (RynthAi's `RenderDfHeightPanel`): the rotation of attack
//! heights switched on or off, its order, the height once the order's effects are on, and how it
//! stands on the monster fought. The settings are the Settings window's own rows, and the run
//! controller writes the last line (`pyreal_automation::power::Rotation`).

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};
use pyreal_ui_kit::input::vk;

use super::automation::AutomationRequest;
use super::crafting::wrapped;
use super::rynth_settings::{ports, setting_rows, Bind, Kind, Val};
use super::Windows;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// The Settings window's rows shown here.
const ROTATION: &str = "combat/attack-power-height/dirty-fighting-rotation";
const ORDER: &str = "combat/attack-power-height/effect-order";
const THEN: &str = "combat/attack-power-height/then-attack";

const ABOUT: &str = "Melee and missile attacks aim at the height of the next Dirty Fighting effect the target is without. High lowers its attack skills and the healing it gets, Medium makes it bleed, and Low lowers its defense skills. Dirty Fighting must be trained. A monster rule with its own attack height keeps it.";
const TIMING: &str = "An order of one or two heights puts on just those effects. Once they are on, attacks use the Then Attack height, and go back to an effect about 5 seconds before it runs out. An effect lasts 20 seconds and lands on up to 1 hit in 4. Pyreal knows it landed from the Dirty Fighting line in your combat chat.";

/// The window's own state.
#[derive(Debug, Default)]
pub struct DirtyFightingWindow {
    /// The row whose list is open, and the list's box.
    pick: Option<(&'static str, Rect)>,
    scroll: f32,
    /// Its controls and texts this frame, for tests.
    pub controls: Vec<(String, Rect)>,
    pub texts: Vec<String>,
}

impl DirtyFightingWindow {
    /// Escape closes the list open here first.
    #[must_use]
    pub const fn takes_escape(&self) -> bool {
        self.pick.is_some()
    }

    /// The window is closed: its list is let go.
    pub fn closed(&mut self) {
        self.pick = None;
    }
}

/// One of the rows as it stands: its engine setting, choices, tooltip and the one chosen.
struct Choice {
    id: &'static str,
    items: &'static [&'static str],
    tip: &'static str,
    now: Option<Val>,
}

impl Windows {
    /// The window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn dirty_fighting_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.drawn_size();
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        self.dirty_fighting_body(&mut ui, state, panel);
        ui.flush_text();
        let (controls, texts, tip) = ui.finish();
        self.dirty_fighting.controls = controls;
        self.dirty_fighting.texts = texts;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
    }

    /// The Settings row `id` as the engine has it now.
    fn dirty_choice(&self, id: &'static str) -> Choice {
        let row = setting_rows().find(|(_, r)| r.id == id).map(|(_, r)| r);
        let now = ports::port_of(id).and_then(|p| match p.bind {
            Bind::Engine(key, code) => code.read(self.automation.view.knobs.get(key)?),
            _ => None,
        });
        Choice {
            id,
            items: match row.map(|r| r.kind) {
                Some(Kind::Combo { items, .. }) => items,
                _ => &[],
            },
            tip: row.map_or("", |r| r.tip),
            now,
        }
    }

    /// The Settings row `id` set: shown at once, and asked of the client.
    fn set_dirty(&mut self, id: &str, val: &Val) {
        let Some(Bind::Engine(key, code)) = ports::port_of(id).map(|p| p.bind) else {
            return;
        };
        if let Some(word) = code.write(val) {
            self.automation.view.knobs.insert(key, word.clone());
            self.automation.request(AutomationRequest::Knob(key, word));
        }
    }

    fn dirty_fighting_body(&mut self, ui: &mut Ui<'_, '_, '_>, state: &GameState, panel: Rect) {
        let t = ui.t;
        let (gap, ctl, line_h) = (ui.px(6.0), ui.px(flat::CONTROL_H), ui.px(16.0));
        let w = panel.w - ui.px(flat::SCROLL_W + 4.0);
        let rotation = self.dirty_choice(ROTATION);
        // Nothing is known of the settings until a character is in the world.
        let held = (!state.in_world || rotation.now.is_none())
            .then_some("These are set once a character is in the world.");
        let on = matches!(rotation.now, Some(Val::Bool(true)));
        let plain = ui.style(Face::Narrow11, t.text, 0.0);
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let now = self.automation.view.dirty_fighting.as_deref();
        let now = now.unwrap_or("Reading your skills\u{2026}");
        let about = wrapped(ui, &plain, w, ABOUT);
        let timing = wrapped(ui, &dim, w, TIMING);
        let now = wrapped(ui, &plain, w, now);
        let count = about.len() + timing.len() + now.len();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen lines.
        let content = 3.0 * ctl + 7.0 * gap + ui.px(16.0) + line_h * count as f32;
        flat::scroll(
            ui,
            "scroll",
            panel,
            content,
            &mut self.dirty_fighting.scroll,
        );
        ui.flush_text();
        ui.p.list.push_clip(panel);
        let mut y = panel.y - self.dirty_fighting.scroll;

        let look = held.map_or(Look::Plain, Look::Off);
        let r = Rect::new(panel.x, y, w, ctl);
        if let Some(v) = flat::check(ui, "rotation", r, "Dirty Fighting Rotation", on, look) {
            self.set_dirty(ROTATION, &Val::Bool(v));
        }
        y += ctl + gap;
        for l in &about {
            ui.text(plain, panel.x, y, line_h, l);
            y += line_h;
        }
        y += gap;
        flat::hairline(ui, panel.x, y, w, t.line);
        y += gap;

        let off = held.or((!on).then_some("Turn on Dirty Fighting Rotation first."));
        let label_w = ui.px(90.0);
        let mut anchor = None;
        for (id, name) in [(ORDER, "Order"), (THEN, "Then Attack")] {
            let c = self.dirty_choice(id);
            flat::label(ui, panel.x, y, ctl, name, t.dim);
            let r = Rect::new(
                panel.x + label_w,
                y,
                ui.px(210.0).min(w - label_w).max(0.0),
                ctl,
            );
            let open = self.dirty_fighting.pick.is_some_and(|(p, _)| p == id);
            let shown = match c.now {
                Some(Val::Pick(i)) => c.items.get(i).copied().unwrap_or_default(),
                _ => "",
            };
            let look = match off {
                Some(why) => Look::Off(why),
                None if open => Look::Lit,
                None => Look::Plain,
            };
            if flat::dropdown(ui, name, r, shown, look) && off.is_none() {
                self.dirty_fighting.pick = (!open).then_some((c.id, r));
            }
            if !open && off.is_none() && ui.ctx.over_quiet(&r) {
                ui.tip_text(&format!("{name}\n{}", c.tip));
            }
            if self.dirty_fighting.pick.is_some_and(|(p, _)| p == id) {
                anchor = Some((c, r));
            }
            y += ctl + gap;
        }
        for l in &timing {
            ui.text(dim, panel.x, y, line_h, l);
            y += line_h;
        }
        y += gap;
        y = flat::section(ui, panel.x, y, w, "Now");
        for l in &now {
            ui.text(plain, panel.x, y, line_h, l);
            y += line_h;
        }
        ui.flush_text();
        ui.p.list.pop_clip();

        match anchor {
            Some((c, r)) if off.is_none() => self.dirty_list(ui, panel, &c, r),
            _ => self.dirty_fighting.pick = None,
        }
    }

    /// The list open under the dropdown at `anchor`.
    fn dirty_list(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect, c: &Choice, anchor: Rect) {
        let rows: Vec<(&str, &str)> = c.items.iter().map(|i| (*i, "")).collect();
        let chosen = match c.now {
            Some(Val::Pick(i)) => Some(i),
            _ => None,
        };
        let (r, clicked) = flat::menu(ui, "pick", anchor, panel, &rows, chosen);
        let input = &mut *ui.ctx.input;
        let away = (input.pressed[0] || input.pressed[1])
            && !r.contains(input.mouse.0, input.mouse.1)
            && !anchor.contains(input.mouse.0, input.mouse.1);
        let escaped = input.keys.contains(&vk::ESCAPE);
        if escaped {
            input.take_key(vk::ESCAPE);
        }
        if let Some(i) = clicked {
            self.set_dirty(c.id, &Val::Pick(i));
        }
        if clicked.is_some() || away || escaped {
            self.dirty_fighting.pick = None;
        }
    }
}
