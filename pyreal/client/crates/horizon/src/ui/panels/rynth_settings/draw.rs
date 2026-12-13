//! What the RynthSuite Settings window draws with: RynthSuite's flat kit at the dashboard's size,
//! the box a number is typed into and the lists and menus that hang over the rows.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::mix;
use pyreal_rynthai_panel::ui::{Face, Ui};
use pyreal_rynthai_panel::Setting;

use super::{Data, RynthSettingsPanel, Typing, Val};
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit;
use crate::ui::panels::WindowId;

/// What the window asks of its host.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Ask {
    /// Set the row of this id.
    Set(&'static str, Val),
    Open(WindowId),
    /// Pin the setting to the dashboard's My settings, or take it out.
    Pin(Setting),
}

/// How long a box may go undrawn and keep what was typed into it, in seconds.
const TYPING_KEPT: f64 = 0.5;
/// The number a typed box is known by while it has the keyboard.
const BOX: u32 = 0x5279_5331;
/// A number's stepper keys' and field's widths, in RynthAi pixels.
const STEP_W: f32 = 22.0;
pub(super) const NUMBER_W: f32 = 2.0 * STEP_W + 4.0 + 66.0;

/// A control that can't be used now: faint, taking no press; its row says why.
pub(super) const OFF: Look<'static> = Look::Off("");

/// The pointer taken from what lies under a list, to be given back to it.
pub(super) struct Covered {
    pressed: [bool; 3],
    mouse: (f32, f32),
    wheel: f32,
}

/// One frame's drawing of the window.
pub(super) struct Pen<'x, 'p, 'a, 'd> {
    pub ui: Ui<'x, 'p, 'a>,
    pub s: &'d mut RynthSettingsPanel,
    /// The player's hotkeys, which the Hotkeys tab edits.
    pub hk: &'d mut crate::ui::hotkeys::Hotkeys,
    pub data: &'d Data,
    pub asks: Vec<Ask>,
}

impl Pen<'_, '_, '_, '_> {
    /// `v` RynthAi pixels at the dashboard's size.
    pub fn u(&self, v: f32) -> f32 {
        self.ui.px(v)
    }

    /// `text` along `r` in `face`, cut at the end to fit and whole in a tooltip while cut.
    pub fn words(&mut self, r: Rect, face: Face, colour: u32, text: &str) {
        let style = self.ui.style(face, colour, 0.0);
        let (shown, cut) = kit::end_ellipsis(self.ui.p, &style, text, r.w);
        self.ui.text(style, r.x, r.y, r.h, &shown);
        if cut {
            self.s.texts.push(text.to_owned());
            if self.ui.ctx.over_quiet(&r) {
                self.ui.tip(text, &[]);
            }
        }
    }

    /// A square key bearing `g`; `true` when clicked.
    fn stepper(&mut self, name: &str, r: Rect, g: Glyph, usable: bool) -> bool {
        let click = flat::key(
            &mut self.ui,
            name,
            r,
            "",
            if usable { Look::Plain } else { OFF },
        );
        let t = self.ui.t;
        flat::icon(
            &mut self.ui,
            g,
            r,
            10.0,
            if usable { t.text } else { t.faint },
        );
        click
    }

    /// The badge's width: at least `least` RynthAi pixels, and room for its words.
    pub fn badge_w(&self, least: f32) -> f32 {
        let style = self.ui.style(Face::Narrow9, self.ui.t.hi, 0.06);
        let w = self.ui.measure(&style, &super::frame::BADGE.to_uppercase());
        (w + self.u(14.0)).max(self.u(least))
    }

    /// The badge at a row's right end that says its setting is not in Pyreal yet.
    pub fn badge(&mut self, r: Rect) {
        let t = self.ui.t;
        flat::fill(&mut self.ui, r, 3.0, mix(t.bg, t.hi, 0.12));
        flat::edge(&mut self.ui, r, 3.0, mix(t.line, t.hi, 0.55));
        let style = self.ui.style(Face::Narrow9, t.hi, 0.06);
        let label = super::frame::BADGE.to_uppercase();
        let w = self.ui.measure(&style, &label);
        self.ui
            .text(style, (r.x + (r.w - w) / 2.0).round(), r.y, r.h, &label);
        self.s.texts.push(super::frame::BADGE.to_owned());
    }

    /// A box showing `shown` that can be typed into (`numeric`: a number). A click gives it the
    /// keyboard with the whole of it selected, so typing replaces it; Enter or a press anywhere
    /// else enters it and Escape leaves it as it was. The text to enter, on the frame it is
    /// entered.
    pub fn typed(
        &mut self,
        name: &str,
        r: Rect,
        shown: &str,
        numeric: bool,
        unit: &str,
    ) -> Option<String> {
        let now = self.ui.ctx.time;
        let down = self.ui.ctx.input.down[0];
        self.s.typing.retain(|t| now - t.at < TYPING_KEPT);
        let held = self
            .s
            .typing
            .iter()
            .position(|t| t.key == name)
            .map(|i| self.s.typing.remove(i));
        let Some(mut typing) = held else {
            let mut text = shown.to_owned();
            let mut focus = 0;
            flat::entry(
                &mut self.ui,
                name,
                r,
                &mut text,
                &mut focus,
                BOX,
                kind(numeric).with_unit(unit),
            );
            if focus == BOX {
                self.select_all(&text);
                self.s.typing.push(Typing {
                    key: name.to_owned(),
                    text,
                    was: shown.to_owned(),
                    taking: down,
                    down,
                    at: now,
                });
            }
            return None;
        };
        self.s.texts.push(typing.text.clone());
        // A press elsewhere enters it, whatever control took the press.
        let (mx, my) = self.ui.ctx.input.mouse;
        if down && !typing.down && !r.contains(mx, my) {
            let mut focus = 0;
            flat::entry(
                &mut self.ui,
                name,
                r,
                &mut typing.text,
                &mut focus,
                BOX,
                kind(numeric).with_unit(unit),
            );
            return (typing.text != typing.was).then_some(typing.text);
        }
        let escaped = self.ui.ctx.input.keys.contains(&vk::ESCAPE);
        let before = typing.text.clone();
        let mut focus = BOX;
        let entered = flat::entry(
            &mut self.ui,
            name,
            r,
            &mut typing.text,
            &mut focus,
            BOX,
            kind(numeric).with_unit(unit),
        );
        if escaped {
            self.ui.ctx.input.take_key(vk::ESCAPE);
            return None;
        }
        if entered || focus != BOX {
            return (typing.text != typing.was).then_some(typing.text);
        }
        if typing.taking {
            if typing.text == before {
                self.select_all(&typing.text);
                typing.taking = down;
            } else {
                typing.taking = false;
            }
        }
        typing.down = down;
        typing.at = now;
        self.s.typing.push(typing);
        None
    }

    fn select_all(&mut self, text: &str) {
        self.ui.ctx.input.edit.anchor = 0;
        self.ui.ctx.input.edit.caret = text.chars().count();
    }

    /// The number of the row `label` (named `name`) from `lo` to `hi`: a minus key, the box it is
    /// typed into with `unit` after it, a plus key. The number to set, on the frame it changes. `whole` rounds what is
    /// typed and stepped to whole numbers. One that can't be used is faint and takes no press.
    #[allow(clippy::too_many_arguments)]
    pub fn number(
        &mut self,
        name: &str,
        label: &str,
        unit: &str,
        r: Rect,
        value: f64,
        (lo, hi, step): (f64, f64, f64),
        whole: bool,
        usable: bool,
    ) -> Option<f64> {
        let side = self.u(STEP_W).min(r.h);
        let gap = self.u(2.0);
        let minus = Rect::new(r.x, r.y, side, r.h);
        let plus = Rect::new(r.right() - side, r.y, side, r.h);
        let field = Rect::new(minus.right() + gap, r.y, r.w - 2.0 * side - 2.0 * gap, r.h);
        let mut out = None;
        if self.stepper(&format!("{name} down"), minus, Glyph::Minus, usable) {
            out = Some((value - step).clamp(lo, hi));
        }
        if self.stepper(&format!("{name} up"), plus, Glyph::Plus, usable) {
            out = Some((value + step).clamp(lo, hi));
        }
        let shown = shown(value, whole);
        if !usable {
            let _ = self.ui.hit(&format!("{name} box"), field, false);
            flat::field_unit(&mut self.ui, field, &shown, unit, true, true, false, false);
            return None;
        }
        if self.ui.ctx.over_quiet(&field) {
            let says = format!(
                "Type {} to {} and press Enter.",
                self::shown(lo, whole),
                self::shown(hi, whole)
            );
            self.ui.tip(label, &[&says]);
        }
        if let Some(text) = self.typed(&format!("{name} box"), field, &shown, true, unit) {
            if let Ok(n) = text.trim().parse::<f64>() {
                if n.is_finite() {
                    out = Some(if whole { n.round() } else { n }.clamp(lo, hi));
                }
            }
        }
        out.map(|n| {
            if whole {
                n.round()
            } else {
                (n * 1000.0).round() / 1000.0
            }
        })
        .filter(|n| (*n - value).abs() > f64::EPSILON)
    }

    /// Takes the pointer from what lies under a list or menu before it is drawn; a press beside
    /// it closes it and presses nothing else.
    pub fn cover(&mut self) -> Option<Covered> {
        let open = self.s.picking.is_some() || self.s.pin_menu.is_some();
        let r = self.s.popup_rect.filter(|_| open)?;
        let input = &mut *self.ui.ctx.input;
        if r.contains(input.mouse.0, input.mouse.1) {
            let covered = Covered {
                pressed: input.pressed,
                mouse: input.mouse,
                wheel: input.wheel,
            };
            input.pressed = [false; 3];
            input.mouse = (-1.0e6, -1.0e6);
            input.wheel = 0.0;
            return Some(covered);
        }
        if input.pressed[0] || input.pressed[1] {
            input.pressed = [false; 3];
            input.captured = true;
            self.s.picking = None;
            self.s.pin_menu = None;
            self.s.popup_rect = None;
        }
        None
    }

    /// Gives the pointer back for the list.
    pub fn uncover(&mut self, covered: Option<Covered>) {
        if let Some(c) = covered {
            let input = &mut *self.ui.ctx.input;
            input.pressed = c.pressed;
            input.mouse = c.mouse;
            input.wheel = c.wheel;
            // Only the list's own tooltips show over it.
            self.ui.clear_tip();
        }
    }

    /// Escape outside a box closes the open list or menu.
    pub fn escape(&mut self) {
        if self.s.typing() || !self.ui.ctx.input.keys.contains(&vk::ESCAPE) {
            return;
        }
        let was = self.s.picking.take().is_some() | self.s.pin_menu.take().is_some();
        if was {
            self.s.popup_rect = None;
            self.ui.ctx.input.take_key(vk::ESCAPE);
        }
    }
}

/// A number as the row shows it: whole, or with the decimals it has.
#[must_use]
pub(super) fn shown(n: f64, whole: bool) -> String {
    if whole {
        format!("{n:.0}")
    } else {
        let s = format!("{n:.3}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s.is_empty() || s == "-" {
            "0".to_owned()
        } else {
            s.to_owned()
        }
    }
}

/// How a typed box shows its words: figures against the right end, or words.
const fn kind(numeric: bool) -> flat::Entry<'static> {
    if numeric {
        flat::Entry::figures()
    } else {
        flat::Entry::words()
    }
}
