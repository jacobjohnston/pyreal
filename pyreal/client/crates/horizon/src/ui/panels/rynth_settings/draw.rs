//! What the RynthAi Settings window draws with: the flat controls of the other RynthAi windows in
//! the skin's colours, the box a number is typed into and the lists and menus that hang over the
//! rows.

use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::Setting;

use super::{Data, RynthSettingsPanel, Typing, Val};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::panels::WindowId;

/// What is not there yet: RynthAi's amber.
pub(super) const AMBER: u32 = 0xFFFF_B347;
const BLACK: u32 = 0xFF00_0000;

/// The size of the window's text, in points.
pub(super) const TEXT: f32 = 14.0;
pub(super) const SMALL: f32 = 12.0;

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
/// The number the kit's text box knows a typed box by.
const BOX: u32 = 0x5279_5331;

/// How a control looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Plain,
    /// Nothing behind it, or not usable now: drawn faint.
    Greyed,
}

/// The pointer taken from what lies under a list, to be given back to it.
pub(super) struct Covered {
    pressed: [bool; 3],
    mouse: (f32, f32),
    wheel: f32,
}

/// One frame's drawing of the window.
pub(super) struct Pen<'x, 'p, 'a, 'd> {
    pub p: &'x mut Painter<'p>,
    pub ctx: &'x mut Ctx<'a>,
    pub t: Theme,
    pub s: &'d mut RynthSettingsPanel,
    pub data: &'d Data,
    pub asks: Vec<Ask>,
    pub tip: Option<(String, Vec<String>)>,
}

impl Pen<'_, '_, '_, '_> {
    /// `v` layout units on the screen.
    pub fn u(&self, v: f32) -> f32 {
        v * self.p.scale
    }

    pub fn style(&self, points: f32, colour: u32) -> TextStyle {
        TextStyle::new(Family::Body, points, self.t.text_colour(self.p.art, colour))
            .edge(self.ctx.colours.edge())
            .as_is(self.t.as_is)
    }

    /// `text` in `r`, cut at the end to fit and whole in a tooltip while cut.
    pub fn text(&mut self, r: Rect, points: f32, colour: u32, align: Align, text: &str) {
        let style = self.style(points, colour);
        let (shown, cut) = kit::end_ellipsis(self.p, &style, text, r.w);
        self.p.text_in(&style, r, align, &shown);
        self.s.texts.push(text.to_owned());
        if cut && self.ctx.over_quiet(&r) {
            self.tip(text, &[]);
        }
    }

    /// The tooltip for this frame: the first asked for wins.
    pub fn tip(&mut self, title: &str, lines: &[&str]) {
        if self.tip.is_none() {
            self.s.texts.push(title.to_owned());
            self.s.texts.extend(lines.iter().map(|l| (*l).to_owned()));
            self.tip = Some((
                title.to_owned(),
                lines.iter().map(|l| (*l).to_owned()).collect(),
            ));
        }
    }

    pub fn fill(&mut self, r: Rect, colour: u32) {
        if self.t.fills_as_is(colour) {
            self.p.fill_as_is(r, colour);
        } else {
            self.p.fill(r, colour);
        }
    }

    /// A one-unit rim round `r`.
    pub fn rim(&mut self, r: Rect, colour: u32) {
        let w = self.u(1.0).max(1.0);
        self.fill(Rect::new(r.x, r.y, r.w, w), colour);
        self.fill(Rect::new(r.x, r.bottom() - w, r.w, w), colour);
        self.fill(Rect::new(r.x, r.y, w, r.h), colour);
        self.fill(Rect::new(r.right() - w, r.y, w, r.h), colour);
    }

    /// The pointer on the control `name` over `r`: over it, and clicked. A greyed one takes no
    /// click, and the pointer over it reaches nothing under it.
    pub fn hit(&mut self, name: &str, r: Rect, usable: bool) -> (bool, bool) {
        self.s.controls.push((name.to_owned(), r));
        if !usable {
            self.ctx.stop(&r);
            return (self.ctx.over_quiet(&r), false);
        }
        let over = self.ctx.over(&r);
        (over, over && self.ctx.input.clicked(&r))
    }

    fn face(&mut self, r: Rect, look: Look, over: bool) -> u32 {
        let t = self.t;
        let (ground, rim, text) = match look {
            Look::Plain => (t.key, if over { t.accent } else { t.line }, t.text),
            Look::Greyed => (t.inset, t.line, t.faint),
        };
        self.fill(r, ground);
        if over && look == Look::Plain {
            self.fill(r, Theme::a(t.text, 0.08));
        }
        self.rim(r, rim);
        text
    }

    /// A button; `true` when clicked. A greyed one says nothing here: its row says why.
    pub fn button(&mut self, name: &str, r: Rect, label: &str, look: Look) -> bool {
        let (over, click) = self.hit(name, r, look != Look::Greyed);
        let colour = self.face(r, look, over);
        let inner = Rect::new(r.x + self.u(4.0), r.y, r.w - self.u(8.0), r.h);
        self.text(inner, SMALL + 1.0, colour, Align::Centre, label);
        click
    }

    /// A box that opens a list: its value and an arrow. `true` when clicked; a greyed one is faint
    /// and takes no click.
    pub fn choice(&mut self, name: &str, r: Rect, value: &str, usable: bool) -> bool {
        let (over, click) = self.hit(name, r, usable);
        let look = if usable { Look::Plain } else { Look::Greyed };
        let colour = self.face(r, look, over);
        let arrow = self.u(16.0);
        let inner = Rect::new(r.x + self.u(6.0), r.y, r.w - arrow - self.u(8.0), r.h);
        let colour = if usable { self.t.accent } else { colour };
        self.text(inner, SMALL + 1.0, colour, Align::Left, value);
        let a = Rect::new(r.right() - arrow - self.u(2.0), r.y, arrow, r.h);
        let (w, h) = (self.u(10.0), self.u(6.0));
        let mark = Rect::new(a.x + (a.w - w) / 2.0, a.y + (a.h - h) / 2.0, w, h);
        kit::down_arrow(self.p, mark, if usable { self.t.dim } else { self.t.faint });
        click
    }

    /// RynthAi's toggle: a small square, lit green while on. `true` when clicked.
    pub fn dot(&mut self, name: &str, r: Rect, on: bool, usable: bool) -> bool {
        let (over, click) = self.hit(name, r, usable);
        let side = self.u(12.0);
        let sq = Rect::new(r.x, r.y + (r.h - side) / 2.0, side, side);
        let ground = if on { self.t.accent } else { self.t.key };
        let ground = if usable {
            ground
        } else {
            Theme::a(ground, 0.4)
        };
        self.fill(sq, ground);
        if over && usable {
            self.rim(sq, self.t.accent);
        }
        click
    }

    /// The badge at a row's right end that says its setting is not in Pyreal yet.
    pub fn badge(&mut self, r: Rect) {
        let label = super::frame::BADGE;
        self.fill(r, Theme::a(AMBER, 0.16));
        self.rim(r, Theme::a(AMBER, 0.7));
        self.text(r, SMALL - 2.0, AMBER, Align::Centre, label);
    }

    /// A box showing `shown` that can be typed into. A click gives it the keyboard with the
    /// whole of it selected, so typing replaces it; Enter or a press anywhere else enters it and
    /// Escape leaves it as it was. The text to enter, on the frame it is entered.
    pub fn typed(&mut self, name: &str, r: Rect, shown: &str, colour: u32) -> Option<String> {
        self.s.controls.push((name.to_owned(), r));
        let align = Align::Centre;
        let now = self.ctx.time;
        let down = self.ctx.input.down[0];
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
            kit::text_box_aligned(self.p, self.ctx, r, &mut text, &mut focus, BOX, align);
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
            } else {
                let over = self.ctx.over_quiet(&r);
                self.fill(r, self.t.inset | BLACK);
                self.rim(r, if over { self.t.accent } else { self.t.line });
                let inner = Rect::new(r.x + self.u(4.0), r.y, r.w - self.u(8.0), r.h);
                self.text(inner, SMALL + 1.0, colour, align, shown);
            }
            return None;
        };
        self.s.texts.push(typing.text.clone());
        // A press elsewhere enters it, whatever control took the press.
        let (mx, my) = self.ctx.input.mouse;
        if down && !typing.down && !r.contains(mx, my) {
            let mut focus = 0;
            kit::text_box_aligned(
                self.p,
                self.ctx,
                r,
                &mut typing.text,
                &mut focus,
                BOX,
                align,
            );
            return (typing.text != typing.was).then_some(typing.text);
        }
        let escaped = self.ctx.input.keys.contains(&vk::ESCAPE);
        let before = typing.text.clone();
        let mut focus = BOX;
        let entered = kit::text_box_aligned(
            self.p,
            self.ctx,
            r,
            &mut typing.text,
            &mut focus,
            BOX,
            align,
        );
        if escaped {
            self.ctx.input.take_key(vk::ESCAPE);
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
        self.ctx.input.edit.anchor = 0;
        self.ctx.input.edit.caret = text.chars().count();
    }

    /// A number from `lo` to `hi`: minus, the box it is typed into, plus. The number to set, on
    /// the frame it changes. `whole` rounds what is typed and stepped to whole numbers.
    pub fn number(
        &mut self,
        name: &str,
        r: Rect,
        value: f64,
        (lo, hi, step): (f64, f64, f64),
        whole: bool,
    ) -> Option<f64> {
        let side = self.u(26.0);
        let minus = Rect::new(r.x, r.y, side, r.h);
        let plus = Rect::new(r.right() - side, r.y, side, r.h);
        let field = Rect::new(
            minus.right() + self.u(3.0),
            r.y,
            r.w - 2.0 * side - self.u(6.0),
            r.h,
        );
        let mut out = None;
        if self.button(&format!("{name} down"), minus, "-", Look::Plain) {
            out = Some((value - step).clamp(lo, hi));
        }
        if self.button(&format!("{name} up"), plus, "+", Look::Plain) {
            out = Some((value + step).clamp(lo, hi));
        }
        if self.ctx.over_quiet(&field) {
            let says = format!(
                "Type {} to {} and press Enter.",
                shown(lo, whole),
                shown(hi, whole)
            );
            self.tip(name, &[&says]);
        }
        if let Some(text) = self.typed(
            &format!("{name} box"),
            field,
            &shown(value, whole),
            self.t.accent,
        ) {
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

    /// The number control with nothing behind it: faint, taking no press.
    pub fn greyed_number(&mut self, name: &str, r: Rect, value: f64, whole: bool) {
        let side = self.u(26.0);
        let minus = Rect::new(r.x, r.y, side, r.h);
        let plus = Rect::new(r.right() - side, r.y, side, r.h);
        let field = Rect::new(
            minus.right() + self.u(3.0),
            r.y,
            r.w - 2.0 * side - self.u(6.0),
            r.h,
        );
        self.button(&format!("{name} down"), minus, "-", Look::Greyed);
        self.button(&format!("{name} up"), plus, "+", Look::Greyed);
        self.s.controls.push((format!("{name} box"), field));
        self.ctx.stop(&field);
        self.fill(field, self.t.inset | BLACK);
        self.rim(field, self.t.line);
        let inner = Rect::new(
            field.x + self.u(4.0),
            field.y,
            field.w - self.u(8.0),
            field.h,
        );
        self.text(
            inner,
            SMALL + 1.0,
            self.t.faint,
            Align::Centre,
            &shown(value, whole),
        );
    }

    /// Takes the pointer from what lies under a list or menu before it is drawn; a press beside
    /// it closes it and presses nothing else.
    pub fn cover(&mut self) -> Option<Covered> {
        let open = self.s.picking.is_some() || self.s.pin_menu.is_some();
        let r = self.s.popup_rect.filter(|_| open)?;
        let input = &mut *self.ctx.input;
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
            let input = &mut *self.ctx.input;
            input.pressed = c.pressed;
            input.mouse = c.mouse;
            input.wheel = c.wheel;
            // Only the list's own tooltips show over it.
            self.tip = None;
        }
    }

    /// Escape outside a box closes the open list or menu.
    pub fn escape(&mut self) {
        if self.s.typing() || !self.ctx.input.keys.contains(&vk::ESCAPE) {
            return;
        }
        let was = self.s.picking.take().is_some() | self.s.pin_menu.take().is_some();
        if was {
            self.s.popup_rect = None;
            self.ctx.input.take_key(vk::ESCAPE);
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
