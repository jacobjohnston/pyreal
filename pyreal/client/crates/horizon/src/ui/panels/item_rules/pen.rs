//! What the Items window draws with: the Monsters window's flat controls in the skin's colours,
//! the box a number is typed into, and the type list a consumable's box opens.

use pyreal_rynthai_panel::theme::Theme;

use super::super::WindowId;
use super::{Data, ItemRulesPanel, ItemsAsk};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

/// What deletes.
const RED: u32 = 0xFFFF_8A8A;
/// A listed weapon no longer carried: RynthAi's amber.
pub(super) const AMBER: u32 = 0xFFFF_B347;
const BLACK: u32 = 0xFF00_0000;

/// The size of the panel's text, in points.
pub(super) const TEXT: f32 = 14.0;
pub(super) const SMALL: f32 = 12.0;

/// What the panel asks of its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Ask {
    Lists(ItemsAsk),
    Open(WindowId),
}

/// A number being typed into a box.
#[derive(Debug, Clone)]
pub(super) struct Typing {
    key: String,
    text: String,
    /// What the box showed when it took the keyboard.
    was: String,
    /// The press that gave it the keyboard is still down.
    taking: bool,
    /// The left button was down when the box was last drawn.
    down: bool,
    /// When it was last drawn: one not drawn for a while is forgotten.
    at: f64,
}

/// How long a box may go undrawn and keep what was typed into it, in seconds.
const TYPING_KEPT: f64 = 0.5;
/// The number the kit's text box knows a typed box by.
const BOX: u32 = 0x4974_6D31;

/// How a control looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Plain,
    /// A switch that is on.
    Lit,
    /// Nothing behind it: drawn faint, saying why.
    Greyed(&'static str),
    Danger,
}

/// The pointer taken from what lies under the type list, to be given back to it.
pub(super) struct Covered {
    pressed: [bool; 3],
    mouse: (f32, f32),
    wheel: f32,
}

/// One frame's drawing of the panel.
pub(super) struct Pen<'x, 'p, 'a, 'd> {
    pub p: &'x mut Painter<'p>,
    pub ctx: &'x mut Ctx<'a>,
    pub t: Theme,
    pub s: &'d mut ItemRulesPanel,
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
    /// click.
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

    /// A button that says what it does on hover; `true` when clicked.
    pub fn button_says(&mut self, name: &str, r: Rect, label: &str, says: &[&str]) -> bool {
        if self.ctx.over_quiet(&r) {
            self.tip(label, says);
        }
        self.button(name, r, label, Look::Plain)
    }

    /// A switch, lit while on; the state it is turned to when pressed.
    pub fn switch(
        &mut self,
        name: &str,
        r: Rect,
        on: bool,
        label: &str,
        says: &str,
    ) -> Option<bool> {
        if self.ctx.over_quiet(&r) {
            self.tip(label, &[says]);
        }
        let look = if on { Look::Lit } else { Look::Plain };
        self.button(name, r, label, look).then_some(!on)
    }

    /// A box that opens a list: its value and an arrow. `true` when clicked.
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

    /// A control with nothing behind it: what it would say, faint, and why on hover.
    pub fn greyed(&mut self, name: &str, r: Rect, value: &str, why: &str) {
        let (over, _) = self.hit(name, r, false);
        self.face(r, Look::Greyed(""), false);
        let inner = Rect::new(r.x + self.u(6.0), r.y, r.w - self.u(12.0), r.h);
        self.text(inner, TEXT, self.t.faint, Align::Left, value);
        if over {
            self.tip(name, &[why]);
        }
    }

    /// A section's heading.
    pub fn heading(&mut self, x: f32, y: &mut f32, w: f32, words: &str) {
        let h = self.u(26.0);
        self.text(
            Rect::new(x, *y, w, h),
            TEXT + 1.0,
            self.t.accent,
            Align::Left,
            words,
        );
        let line = Rect::new(x, *y + h - self.u(2.0), w, self.u(1.0).max(1.0));
        self.fill(line, self.t.line);
        *y += h + self.u(4.0);
    }

    /// A line of small words.
    pub fn plain(&mut self, x: f32, y: &mut f32, w: f32, colour: u32, words: &str) {
        let h = self.u(20.0);
        self.text(Rect::new(x, *y, w, h), SMALL, colour, Align::Left, words);
        *y += h;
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
                let inner = Rect::new(r.x + self.u(5.0), r.y, r.w - self.u(10.0), r.h);
                self.text(inner, TEXT, colour, align, shown);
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

    /// A whole number from `lo` to `hi`: minus, the box it is typed into, plus. The number to
    /// set, on the frame it changes.
    pub fn number(&mut self, name: &str, r: Rect, value: u32, (lo, hi): (u32, u32)) -> Option<u32> {
        let side = self.u(28.0);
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
            out = Some(value.saturating_sub(1).max(lo));
        }
        if self.button(&format!("{name} up"), plus, "+", Look::Plain) {
            out = Some((value + 1).min(hi));
        }
        if self.ctx.over_quiet(&field) {
            let says = format!("Type {lo} to {hi} and press Enter.");
            self.tip(name, &[&says]);
        }
        if let Some(text) = self.typed(name, field, &value.to_string(), self.t.accent) {
            if let Ok(n) = text.trim().parse::<u32>() {
                out = Some(n.clamp(lo, hi));
            }
        }
        out.filter(|n| *n != value)
    }

    /// Takes the pointer from what lies under the type list before it is drawn; a press beside
    /// the list closes it and presses nothing else.
    pub fn cover(&mut self) -> Option<Covered> {
        let r = self.s.picking.and(self.s.popup_rect)?;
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
        }
        None
    }

    /// Gives the pointer back for the type list.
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

    /// The type list hung from `anchor` in `body`, each kind with its name; the key chosen.
    pub fn kind_list(&mut self, body: Rect, anchor: Rect, at: &str) -> Option<&'static str> {
        let line = self.u(28.0);
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: nine kinds.
        let h = line * super::model::KINDS.len() as f32 + self.u(8.0);
        let w = anchor.w.max(self.u(180.0));
        let x = anchor.x.min(body.right() - w).max(body.x);
        let under = anchor.bottom() + self.u(2.0);
        let y = if under + h <= body.bottom() {
            under
        } else {
            (anchor.y - h - self.u(2.0)).max(body.y)
        };
        let r = Rect::new(x, y, w, h);
        self.s.popup_rect = Some(r);
        self.ctx.over_quiet(&r);
        self.fill(r, self.t.bg | BLACK);
        self.rim(r, self.t.accent);
        let mut chosen = None;
        for (n, (key, label)) in super::model::KINDS.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: nine kinds.
            let ir = Rect::new(
                r.x + self.u(4.0),
                r.y + self.u(4.0) + line * n as f32,
                w - self.u(8.0),
                line,
            );
            let (over, click) = self.hit(&format!("kind {label}"), ir, true);
            if over {
                self.fill(ir, 0x30FF_FFFF);
                self.tip(label, &[super::model::kind_says(key)]);
            }
            let colour = if *key == at {
                self.t.accent
            } else {
                self.t.text
            };
            let inner = Rect::new(ir.x + self.u(8.0), ir.y, ir.w - self.u(12.0), ir.h);
            self.text(inner, TEXT, colour, Align::Left, label);
            if click {
                chosen = Some(*key);
            }
        }
        chosen
    }

    /// Escape outside a box closes the type list.
    pub fn escape(&mut self) {
        if self.s.typing() || !self.ctx.input.keys.contains(&vk::ESCAPE) {
            return;
        }
        if self.s.picking.take().is_some() {
            self.ctx.input.take_key(vk::ESCAPE);
        }
    }

    pub fn ask(&mut self, a: ItemsAsk) {
        self.asks.push(Ask::Lists(a));
    }
}
