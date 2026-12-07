//! What the Navigation window draws with: RynthAi's flat controls in the skin's colours (as the
//! Monsters window draws them), the box a number or a name is typed into, and the lists its boxes
//! open.

use pyreal_rynthai_panel::theme::Theme;

use super::{NavRequest, NavigationPanel};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

/// A switch that is on: RynthAi's green.
pub(super) const ON: u32 = 0xFF33_CC66;
/// What deletes and what stops: RynthAi's red.
pub(super) const RED: u32 = 0xFFFF_8A8A;
/// What the player set: RynthAi's gold.
pub(super) const GOLD: u32 = 0xFFFF_D16A;
/// The step walked to next: RynthAi's teal.
pub(super) const NEXT: u32 = 0xFF3A_D6C8;
const BLACK: u32 = 0xFF00_0000;

/// The size of the window's text, in points.
pub(super) const TEXT: f32 = 14.0;
pub(super) const SMALL: f32 = 12.0;

/// A number or name being typed into a box.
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
const BOX: u32 = 0x4E61_7631;

/// How a control looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Plain,
    /// A switch that is on, or the choice made.
    Lit,
    /// It can't be used now: drawn faint, saying why.
    Greyed(&'static str),
    Danger,
}

/// One entry of a list a box opens.
#[derive(Debug, Clone)]
pub(super) struct Item {
    pub key: String,
    pub label: String,
    /// The one chosen now.
    pub on: bool,
}

/// The lines a list shows before it scrolls, and a line's height.
const ITEMS: usize = 12;
const ITEM: f32 = 24.0;

/// The pointer and the press taken from under a list that is open, to give back to it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Covered {
    pressed: [bool; 3],
    mouse: (f32, f32),
    wheel: f32,
}

/// One frame's drawing of the window.
pub(super) struct Pen<'x, 'p, 'a> {
    pub p: &'x mut Painter<'p>,
    pub ctx: &'x mut Ctx<'a>,
    pub t: Theme,
    pub s: &'x mut NavigationPanel,
    pub asks: Vec<NavRequest>,
    /// The route switched on or off.
    pub run: Option<bool>,
    /// A nav reach typed, tenths of a metre.
    pub reach: Option<u32>,
    pub tip: Option<(String, Vec<String>)>,
}

impl Pen<'_, '_, '_> {
    /// `v` layout units on the screen.
    pub fn u(&self, v: f32) -> f32 {
        v * self.p.scale
    }

    pub fn style(&self, points: f32, colour: u32) -> TextStyle {
        TextStyle::new(Family::Body, points, colour).edge(self.ctx.colours.edge())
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
        self.p.fill(r, colour);
    }

    /// A one-unit rim round `r`.
    pub fn rim(&mut self, r: Rect, colour: u32) {
        let w = self.u(1.0).max(1.0);
        self.p.fill(Rect::new(r.x, r.y, r.w, w), colour);
        self.p.fill(Rect::new(r.x, r.bottom() - w, r.w, w), colour);
        self.p.fill(Rect::new(r.x, r.y, w, r.h), colour);
        self.p.fill(Rect::new(r.right() - w, r.y, w, r.h), colour);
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
            Look::Lit => (Theme::a(ON, 0.28), ON, t.text),
            Look::Greyed(_) => (t.inset, t.line, t.faint),
            Look::Danger => (Theme::a(RED, 0.16), if over { RED } else { t.line }, RED),
        };
        self.fill(r, ground);
        if over && matches!(look, Look::Plain | Look::Lit | Look::Danger) {
            self.fill(r, Theme::a(t.text, 0.08));
        }
        self.rim(r, rim);
        text
    }

    /// A button; `true` when clicked. A greyed one says why on hover.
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

    /// A button with a tooltip of what it does.
    pub fn button_tip(&mut self, name: &str, r: Rect, label: &str, look: Look, tip: &str) -> bool {
        let click = self.button(name, r, label, look);
        if !matches!(look, Look::Greyed(_)) && self.ctx.over_quiet(&r) {
            self.tip(label, &[tip]);
        }
        click
    }

    /// A box that opens a list: its value and an arrow. `true` when clicked.
    pub fn choice(&mut self, name: &str, r: Rect, value: &str, colour: u32, usable: bool) -> bool {
        let (over, click) = self.hit(name, r, usable);
        let look = if usable {
            Look::Plain
        } else {
            Look::Greyed("")
        };
        self.face(r, look, over);
        let arrow = self.u(16.0);
        let inner = Rect::new(r.x + self.u(6.0), r.y, r.w - arrow - self.u(8.0), r.h);
        let colour = if usable { colour } else { self.t.faint };
        self.text(inner, TEXT, colour, Align::Left, value);
        let a = Rect::new(r.right() - arrow - self.u(2.0), r.y, arrow, r.h);
        let mark = self.middle(a, 10.0, 6.0);
        kit::down_arrow(self.p, mark, self.t.dim);
        click
    }

    /// A mark of `w` by `h` layout units in the middle of `r`, for an arrow to fill.
    pub fn middle(&self, r: Rect, w: f32, h: f32) -> Rect {
        let (w, h) = (self.u(w), self.u(h));
        Rect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h)
    }

    /// A box showing `shown` that can be typed into. A click gives it the keyboard with the
    /// whole of it selected, so typing replaces it; Enter or a press anywhere else enters it and
    /// Escape leaves it as it was. The text to enter, on the frame it is entered. Greyed, it
    /// shows `shown` faint and says why.
    #[allow(clippy::too_many_arguments)]
    pub fn typed(
        &mut self,
        name: &str,
        key: &str,
        r: Rect,
        shown: &str,
        colour: u32,
        align: Align,
        greyed: Option<&str>,
    ) -> Option<String> {
        if let Some(why) = greyed {
            let (over, _) = self.hit(name, r, false);
            self.face(r, Look::Greyed(""), false);
            let inner = Rect::new(r.x + self.u(5.0), r.y, r.w - self.u(10.0), r.h);
            self.text(inner, TEXT, self.t.faint, align, shown);
            if over {
                self.tip(name, &[why]);
            }
            return None;
        }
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

    /// While a list is open, the pointer over it is kept from what lies under it; a press
    /// anywhere else closes it.
    pub fn cover(&mut self) -> Option<Covered> {
        let r = self.s.popup.as_ref().and(self.s.popup_rect)?;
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
            self.s.popup = None;
        }
        None
    }

    /// The pointer given back to the list drawn over the window.
    pub fn uncover(&mut self, covered: Option<Covered>) {
        if let Some(c) = covered {
            let input = &mut *self.ctx.input;
            input.pressed = c.pressed;
            input.mouse = c.mouse;
            input.wheel = c.wheel;
            self.tip = None;
        }
    }

    /// A list of `items` under `anchor`, in `body`: the key of the one clicked.
    pub fn list_popup(&mut self, body: Rect, anchor: Rect, items: &[Item]) -> Option<String> {
        let line = self.u(ITEM);
        let shown = items.len().clamp(1, ITEMS);
        let widest = items
            .iter()
            .map(|i| {
                let style = self.style(TEXT, self.t.text);
                self.p.measure(&style, &i.label)
            })
            .fold(0.0_f32, f32::max);
        let w = (widest + self.u(48.0)).max(anchor.w).min(self.u(420.0));
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a list's lines.
        let (lines, all) = (shown as f32, items.len() as f32);
        let h = lines * line + self.u(8.0);
        let x = anchor.x.min(body.right() - w).max(body.x);
        let under = anchor.bottom() + self.u(2.0);
        let y = if under + h <= body.bottom() {
            under
        } else if anchor.y - h >= body.y {
            anchor.y - h - self.u(2.0)
        } else {
            (body.bottom() - h).max(body.y)
        };
        let r = Rect::new(x, y, w, h);
        self.s.popup_rect = Some(r);
        self.ctx.over_quiet(&r);
        self.fill(r, self.t.bg | BLACK);
        self.rim(r, self.t.accent);
        let area = Rect::new(
            r.x + self.u(4.0),
            r.y + self.u(4.0),
            r.w - self.u(8.0),
            lines * line,
        );
        let mut offset = self.s.popup_scroll;
        kit::scroll(self.p, self.ctx, area, all * line, &mut offset);
        self.s.popup_scroll = offset;
        let first =
            usize::try_from(pyreal_primitives::num::to_i32((offset / line).round())).unwrap_or(0);
        let narrow = if items.len() > ITEMS {
            self.u(14.0)
        } else {
            0.0
        };
        let mut chosen = None;
        if items.is_empty() {
            self.text(area, TEXT, self.t.dim, Align::Centre, "Nothing to choose.");
        }
        for (n, item) in items.iter().skip(first).take(ITEMS).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: at most twelve lines.
            let y = area.y + line * n as f32;
            let ir = Rect::new(area.x, y, area.w - narrow, line);
            let (over, click) = self.hit(&format!("item {}", item.label), ir, true);
            if over {
                self.fill(ir, 0x30FF_FFFF);
            }
            let colour = if item.on { GOLD } else { self.t.text };
            let inner = Rect::new(ir.x + self.u(8.0), ir.y, ir.w - self.u(12.0), ir.h);
            self.text(inner, TEXT, colour, Align::Left, &item.label);
            if click {
                chosen = Some(item.key.clone());
            }
        }
        chosen
    }
}
