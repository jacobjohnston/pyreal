//! What the Navigation window draws with: RynthSuite's flat kit at the dashboard's size, the box a
//! number or a name is typed into, and the menus and lists its keys open.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::{NavRequest, NavigationPanel};
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit;
use crate::ui::paint::Align;

/// A control's height, a table row's and a menu line's, in RynthAi pixels.
pub(super) const CONTROL: f32 = 22.0;
pub(super) const ROW: f32 = 20.0;
const ITEM: f32 = 22.0;
/// The room a menu's rule takes between its groups.
const RULE: f32 = 7.0;
/// The lines a list shows before it scrolls.
const ITEMS: usize = 12;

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

/// One line of a menu or a list.
#[derive(Debug, Clone, Default)]
pub(super) struct Item {
    pub key: String,
    pub label: String,
    /// The one chosen now.
    pub on: bool,
    /// Why it can't be chosen now.
    pub not: Option<String>,
    /// A rule stands over it, closing the group before.
    pub rule: bool,
    /// What it does, said on hover.
    pub says: Option<String>,
}

impl Item {
    pub fn new(key: &str, label: &str) -> Self {
        Self {
            key: key.to_owned(),
            label: label.to_owned(),
            ..Self::default()
        }
    }

    /// Greyed with `why`, where there is one.
    #[must_use]
    pub fn not(mut self, why: Option<&str>) -> Self {
        self.not = why.map(str::to_owned);
        self
    }

    /// With a rule over it.
    #[must_use]
    pub const fn ruled(mut self) -> Self {
        self.rule = true;
        self
    }

    /// Saying `what` it does on hover.
    #[must_use]
    pub fn says(mut self, what: &str) -> Self {
        self.says = Some(what.to_owned());
        self
    }
}

/// The pointer and the press taken from under a list that is open, to give back to it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Covered {
    pressed: [bool; 3],
    mouse: (f32, f32),
    wheel: f32,
}

/// One frame's drawing of the window.
pub(super) struct Pen<'x, 'p, 'a, 'd> {
    pub ui: Ui<'x, 'p, 'a>,
    pub s: &'d mut NavigationPanel,
    /// What the map draws from.
    pub g: super::ground::Ground<'d>,
    pub asks: Vec<NavRequest>,
    /// The route switched on or off.
    pub run: Option<bool>,
    /// A waypoint is set, so the route list offers To Waypoint.
    pub waypoint: bool,
    /// To Waypoint was picked in the route list.
    pub to_waypoint: bool,
}

impl Pen<'_, '_, '_, '_> {
    /// `v` RynthAi pixels on the screen.
    pub fn u(&self, v: f32) -> f32 {
        self.ui.px(v)
    }

    /// `text` in `r` in `face`, cut at the end to fit and whole in a tooltip while cut.
    pub fn text(&mut self, r: Rect, face: Face, colour: u32, align: Align, text: &str) {
        let style = self.ui.style(face, colour, 0.0);
        let (shown, cut) = kit::end_ellipsis(self.ui.p, &style, text, r.w);
        let w = self.ui.measure(&style, &shown);
        let x = match align {
            Align::Left => r.x,
            Align::Centre => r.x + (r.w - w) / 2.0,
            Align::Right => r.right() - w,
        };
        self.ui.text(style, x.round(), r.y, r.h, &shown);
        self.s.texts.push(text.to_owned());
        if cut && self.ui.ctx.over_quiet(&r) {
            self.tip(text, &[]);
        }
    }

    /// A label in small spaced capitals in `r`, placed by `align`; its width.
    pub fn caps(&mut self, r: Rect, text: &str, colour: u32, align: Align) -> f32 {
        let style = self.ui.style(Face::NarrowBold11, colour, 0.18);
        let w = self.ui.measure(&style, &text.to_uppercase());
        let x = match align {
            Align::Left => r.x,
            Align::Right => r.right() - w,
            Align::Centre => r.x + (r.w - w) / 2.0,
        };
        self.s.texts.push(text.to_owned());
        flat::label(&mut self.ui, x.round(), r.y, r.h, text, colour)
    }

    /// The tooltip for this frame: the first asked for wins.
    pub fn tip(&mut self, title: &str, lines: &[&str]) {
        self.ui.tip(title, lines);
    }

    pub fn note(&mut self, name: &str, r: Rect) {
        self.ui.note(name, r);
    }

    /// A key in spaced capitals; `true` when clicked.
    pub fn key(&mut self, name: &str, r: Rect, label: &str, look: Look<'_>) -> bool {
        self.s.texts.push(label.to_owned());
        flat::key(&mut self.ui, name, r, label, look)
    }

    /// [`Self::key`] saying what it does on hover.
    pub fn key_tip(&mut self, name: &str, r: Rect, label: &str, look: Look<'_>, tip: &str) -> bool {
        self.s.texts.push(label.to_owned());
        self.s.texts.push(tip.to_owned());
        flat::key_tip(&mut self.ui, name, r, label, look, tip)
    }

    /// A key greyed with `why` where there is one.
    pub fn press(
        &mut self,
        name: &str,
        r: Rect,
        label: &str,
        look: Look<'_>,
        why: Option<&str>,
    ) -> bool {
        self.key(name, r, label, why.map_or(look, Look::Off))
    }

    /// A box that opens a list. `true` when clicked.
    pub fn choice(&mut self, name: &str, r: Rect, value: &str, look: Look<'_>) -> bool {
        self.s.texts.push(value.to_owned());
        flat::dropdown(&mut self.ui, name, r, value, look)
    }

    /// A typed box at rest: its ground, lit under the pointer, and `shown` in the accent.
    fn resting(&mut self, name: &str, r: Rect, shown: &str, numeric: bool) {
        self.note(name, r);
        let input = &mut *self.ui.ctx.input;
        input
            .nav
            .note(r, pyreal_ui_kit::nav::Kind::Text, &input.occluders);
        let over = self.ui.ctx.over_quiet(&r);
        flat::field(&mut self.ui, r, shown, numeric, numeric, true, over);
        self.s.texts.push(shown.to_owned());
    }

    /// A box showing `shown` that can be typed into. A click gives it the keyboard with the
    /// whole of it selected, so typing replaces it; Enter or a press anywhere else enters it and
    /// Escape leaves it as it was. `numeric` shows figures against its right end. The text to
    /// enter, on the frame it is entered.
    pub fn typed(&mut self, name: &str, r: Rect, shown: &str, numeric: bool) -> Option<String> {
        let key = name;
        let entry = if numeric {
            flat::Entry::figures()
        } else {
            flat::Entry::words()
        };
        let now = self.ui.ctx.time;
        let down = self.ui.ctx.input.down[0];
        self.s.typing.retain(|t| now - t.at < TYPING_KEPT);
        let held = self
            .s
            .typing
            .iter()
            .position(|t| t.key == key)
            .map(|i| self.s.typing.remove(i));
        let Some(mut typing) = held else {
            let pressed = self.ui.ctx.input.pressed[0] && self.ui.ctx.input.hover(&r);
            if !pressed {
                self.resting(name, r, shown, numeric);
                return None;
            }
            let mut text = shown.to_owned();
            let mut focus = 0;
            flat::entry(&mut self.ui, name, r, &mut text, &mut focus, BOX, entry);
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
            }
            return None;
        };
        self.s.texts.push(typing.text.clone());
        // A press elsewhere enters it, whatever control took the press.
        let (mx, my) = self.ui.ctx.input.mouse;
        if down && !typing.down && !r.contains(mx, my) {
            self.resting(name, r, &typing.text, numeric);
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
            entry,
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

    /// While a list is open, the pointer over it is kept from what lies under it; a press
    /// anywhere else closes it.
    pub fn cover(&mut self) -> Option<Covered> {
        let r = self.s.popup.as_ref().and(self.s.popup_rect)?;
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
            self.s.popup = None;
        }
        None
    }

    /// The pointer given back to the list drawn over the window.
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

    /// A menu or list of `items` under `anchor`, in `body`: the key of the one clicked and its
    /// line. A list longer than twelve lines scrolls; its rules are left out.
    pub fn list_popup(
        &mut self,
        body: Rect,
        anchor: Rect,
        items: &[Item],
    ) -> Option<(String, Rect)> {
        let line = self.u(ITEM);
        let pad = self.u(4.0);
        let scrolls = items.len() > ITEMS;
        let style = self.ui.style(Face::Narrow11, self.ui.t.text, 0.0);
        let widest = items
            .iter()
            .map(|i| self.ui.measure(&style, &i.label))
            .fold(0.0_f32, f32::max);
        let w = (widest + self.u(48.0)).max(anchor.w).min(self.u(340.0));
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a list's lines.
        let (shown, all) = (items.len().clamp(1, ITEMS) as f32, items.len() as f32);
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a menu's rules.
        let rules = if scrolls {
            0.0
        } else {
            items.iter().filter(|i| i.rule).count() as f32
        };
        let h = shown * line + rules * self.u(RULE) + 2.0 * pad;
        let x = anchor.x.min(body.right() - w).max(body.x);
        let under = anchor.bottom() + self.u(2.0);
        let y = if under + h <= body.bottom() {
            under
        } else if anchor.y - h - self.u(2.0) >= body.y {
            anchor.y - h - self.u(2.0)
        } else {
            (body.bottom() - h).max(body.y)
        };
        let r = Rect::new(x.round(), y.round(), w.round(), h.round());
        self.s.popup_rect = Some(r);
        self.ui.ctx.over_quiet(&r);
        // The window's words go down first, so the list covers them.
        self.ui.flush_text();
        flat::popup(&mut self.ui, r);
        let area = Rect::new(r.x + pad, r.y + pad, r.w - 2.0 * pad, h - 2.0 * pad);
        let (first, narrow) = if scrolls {
            let mut offset = self.s.popup_scroll;
            let room = flat::scroll(&mut self.ui, "list scroll", area, all * line, &mut offset);
            self.s.popup_scroll = offset;
            let first = usize::try_from(pyreal_primitives::num::to_i32((offset / line).round()))
                .unwrap_or(0);
            (first, room)
        } else {
            (0, 0.0)
        };
        let mut chosen = None;
        let mut y = area.y;
        let t = self.ui.t;
        for (n, item) in items.iter().enumerate().skip(first).take(ITEMS) {
            if item.rule && !scrolls && n > 0 {
                let (x, ry, w) = (
                    area.x + self.u(4.0),
                    y + self.u(RULE / 2.0),
                    area.w - self.u(8.0),
                );
                flat::hairline(&mut self.ui, x, ry, w, t.line);
                y += self.u(RULE);
            }
            let ir = Rect::new(area.x, y, area.w - narrow, line);
            y += line;
            let look = item.not.as_deref().map_or(Look::Plain, Look::Off);
            self.s.texts.push(item.label.clone());
            if flat::menu_row(
                &mut self.ui,
                &format!("item {}", item.label),
                ir,
                &item.label,
                item.on,
                look,
            ) {
                chosen = Some((item.key.clone(), ir));
            }
            if let (None, Some(says)) = (&item.not, &item.says) {
                if self.ui.ctx.over_quiet(&ir) {
                    self.ui.tip(&item.label, &[says]);
                }
            }
        }
        if items.is_empty() {
            let dim = t.dim;
            self.text(
                area,
                Face::Narrow11,
                dim,
                Align::Centre,
                "Nothing to choose.",
            );
        }
        self.ui.flush_text();
        chosen
    }
}
