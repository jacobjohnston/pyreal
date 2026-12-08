//! What the loot editor draws with: RynthAi's flat controls in the skin's colours (as the
//! Monsters window draws them), the box a number or a name is typed into, and the steppers beside
//! a number.

use pyreal_rynthai_panel::theme::Theme;

use super::LootEditorPanel;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

pub(super) const RED: u32 = 0xFFFF_8A8A;
pub(super) const OVER_WASH: u32 = 0x18FF_FFFF;
const BLACK: u32 = 0xFF00_0000;

/// The size of the editor's text, in points.
pub(super) const TEXT: f32 = 14.0;
pub(super) const SMALL: f32 = 12.0;

/// A number or name being typed into a box.
#[derive(Debug, Clone)]
pub(super) struct Typing {
    key: String,
    text: String,
    was: String,
    taking: bool,
    down: bool,
    at: f64,
}

/// How long a box may go undrawn and keep what was typed into it, in seconds.
const TYPING_KEPT: f64 = 0.5;
/// The number the kit's text box knows a typed box by.
const BOX: u32 = 0x4C6F_6F31;

/// How a control looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Plain,
    /// Pressed in, or the one chosen.
    Lit,
    /// Nothing behind it now: drawn faint, saying why.
    Greyed(&'static str),
    Danger,
}

/// One frame's drawing of the editor.
pub(super) struct Pen<'x, 'p, 'a> {
    pub p: &'x mut Painter<'p>,
    pub ctx: &'x mut Ctx<'a>,
    pub t: Theme,
    pub s: &'x mut LootEditorPanel,
    pub tip: Option<(String, Vec<String>)>,
}

impl Pen<'_, '_, '_> {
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

    /// The width `text` takes at `points`.
    pub fn measure(&self, points: f32, text: &str) -> f32 {
        let style = self.style(points, self.t.text);
        self.p.measure(&style, text)
    }

    /// The tooltip for this frame: the first asked for wins.
    pub fn tip(&mut self, title: &str, lines: &[&str]) {
        if self.tip.is_none() {
            self.tip = Some((
                title.to_owned(),
                lines.iter().map(|l| (*l).to_owned()).collect(),
            ));
        }
    }

    pub fn note(&mut self, name: &str, r: Rect) {
        self.s.controls.push((name.to_owned(), r));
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
    /// click.
    pub fn hit(&mut self, name: &str, r: Rect, usable: bool) -> (bool, bool) {
        self.note(name, r);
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
            Look::Lit => (Theme::a(self.t.accent, 0.28), self.t.accent, t.text),
            Look::Greyed(_) => (t.inset, t.line, t.faint),
            Look::Danger => (Theme::a(RED, 0.16), if over { RED } else { t.line }, RED),
        };
        self.fill(r, ground);
        if over && matches!(look, Look::Plain | Look::Lit) {
            self.fill(r, Theme::a(t.text, 0.08));
        }
        self.rim(r, rim);
        text
    }

    /// A button; `true` when clicked.
    pub fn button(&mut self, name: &str, r: Rect, label: &str, look: Look) -> bool {
        let greyed = matches!(look, Look::Greyed(_));
        let (over, click) = self.hit(name, r, !greyed);
        let colour = self.face(r, look, over);
        let inner = Rect::new(r.x + self.u(4.0), r.y, r.w - self.u(8.0), r.h);
        self.text(inner, TEXT, colour, Align::Centre, label);
        if let (Look::Greyed(why), true) = (look, over) {
            self.tip(label, &[why]);
        }
        click
    }

    /// A button as wide as its label: its rect, from `x`, and whether it was clicked.
    pub fn button_at(
        &mut self,
        name: &str,
        x: f32,
        y: f32,
        label: &str,
        look: Look,
        tip: &str,
    ) -> (Rect, bool) {
        let w = self.measure(TEXT, label) + self.u(22.0);
        let r = Rect::new(x, y, w.max(self.u(30.0)), self.u(24.0));
        let click = self.button(name, r, label, look);
        if !tip.is_empty() && !matches!(look, Look::Greyed(_)) && self.ctx.over_quiet(&r) {
            self.tip(label, &[tip]);
        }
        (r, click)
    }

    /// A box that opens a list: its value in `colour` and an arrow. `true` when clicked.
    pub fn choice(&mut self, name: &str, r: Rect, value: &str, colour: u32) -> bool {
        let (over, click) = self.hit(name, r, true);
        self.face(r, Look::Plain, over);
        let arrow = self.u(16.0);
        let inner = Rect::new(r.x + self.u(6.0), r.y, r.w - arrow - self.u(8.0), r.h);
        self.text(inner, TEXT, colour, Align::Left, value);
        let a = Rect::new(r.right() - arrow - self.u(2.0), r.y, arrow, r.h);
        let (w, h) = (self.u(10.0), self.u(6.0));
        let mark = Rect::new(a.x + (a.w - w) / 2.0, a.y + (a.h - h) / 2.0, w, h);
        kit::down_arrow(self.p, mark, self.t.dim);
        click
    }

    /// A check box over `r`: its new state when clicked.
    pub fn check(&mut self, name: &str, r: Rect, on: bool, usable: bool) -> Option<bool> {
        self.note(name, r);
        if usable {
            kit::checkbox(self.p, self.ctx, r, on)
        } else {
            kit::checkbox_greyed(self.p, r, on);
            self.ctx.stop(&r);
            None
        }
    }

    /// A box showing `shown` that can be typed into. A click gives it the keyboard with the
    /// whole of it selected, so typing replaces it; Enter or a press anywhere else enters it and
    /// Escape leaves it as it was. The text to enter, on the frame it is entered.
    pub fn typed(
        &mut self,
        name: &str,
        key: &str,
        r: Rect,
        shown: &str,
        colour: u32,
        align: Align,
    ) -> Option<String> {
        self.note(name, r);
        let now = self.ctx.time;
        let down = self.ctx.input.down[0];
        self.s.typing.retain(|t| now - t.at < TYPING_KEPT);
        let held = self
            .s
            .typing
            .iter()
            .position(|t| t.key == key)
            .map(|i| self.s.typing.remove(i));
        let Some(mut typing) = held else {
            let mut text = shown.to_owned();
            let mut focus = 0;
            kit::text_box_aligned(self.p, self.ctx, r, &mut text, &mut focus, BOX, align);
            if focus == BOX {
                self.select_all(&text);
                self.s.typing.push(Typing {
                    key: key.to_owned(),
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
                let inner = Rect::new(r.x + self.u(5.0), r.y, r.w - self.u(10.0), r.h);
                self.text(inner, TEXT, colour, align, shown);
            }
            return None;
        };
        self.s.texts.push(typing.text.clone());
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

    /// A box a whole number is typed into with - and + beside it, `w` wide in all: the number
    /// entered or stepped to.
    pub fn number(&mut self, name: &str, r: Rect, value: i64, least: i64) -> Option<i64> {
        let side = r.h;
        let minus = Rect::new(r.x, r.y, side, r.h);
        let plus = Rect::new(r.right() - side, r.y, side, r.h);
        let mid = Rect::new(
            minus.right() + self.u(2.0),
            r.y,
            r.w - 2.0 * side - self.u(4.0),
            r.h,
        );
        let mut out = None;
        let down_look = if value > least {
            Look::Plain
        } else {
            Look::Greyed("It is as low as it goes.")
        };
        if self.button(&format!("{name} down"), minus, "-", down_look) {
            out = Some(value - 1);
        }
        if let Some(t) = self.typed(
            name,
            name,
            mid,
            &value.to_string(),
            self.t.accent,
            Align::Centre,
        ) {
            match t.trim().parse::<i64>() {
                Ok(v) => out = Some(v.max(least)),
                Err(_) => self.s.say_bad("That isn't a whole number."),
            }
        }
        if self.button(&format!("{name} up"), plus, "+", Look::Plain) {
            out = Some(value + 1);
        }
        out
    }
}
