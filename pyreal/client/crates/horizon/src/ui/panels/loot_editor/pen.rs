//! What the loot editor draws with: RynthSuite's flat kit at the dashboard's size, the box a
//! number or a name is typed into (all of it selected as it takes the keyboard), and the steppers
//! beside a number.

use pyreal_rynthai_panel::flat::{self, Entry, Look};
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::LootEditorPanel;
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit;
use crate::ui::paint::Align;

/// Words that say something went wrong.
pub(super) const RED: u32 = pyreal_rynthai_panel::icons::accent::RED_LIGHT;

/// A control's height, a table row's and a requirement row's, in RynthAi pixels.
pub(super) const KEY_H: f32 = 22.0;
pub(super) const ROW: f32 = 24.0;
pub(super) const FORM_ROW: f32 = 26.0;
/// A row key's side.
pub(super) const SIDE: f32 = 22.0;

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
/// The number a typed box is known by while it has the keyboard.
const BOX: u32 = 0x4C6F_6F31;
/// The letters' spacing of a key's capitals, as the kit spaces them.
const KEY_TRACK: f32 = 0.14;

/// One frame's drawing of the editor.
pub(super) struct Pen<'x, 'p, 'a> {
    pub ui: Ui<'x, 'p, 'a>,
    pub s: &'x mut LootEditorPanel,
}

impl Pen<'_, '_, '_> {
    /// `v` RynthAi pixels on the screen.
    pub fn u(&self, v: f32) -> f32 {
        self.ui.px(v)
    }

    pub const fn t(&self) -> Theme {
        self.ui.t
    }

    /// `text` in `r`, cut at the end to fit and whole in a tooltip while cut.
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

    /// The width `text` takes in `face`.
    pub fn measure(&self, face: Face, text: &str) -> f32 {
        let style = self.ui.style(face, self.ui.t.text, 0.0);
        self.ui.measure(&style, text)
    }

    /// The tooltip for this frame: the first asked for wins.
    pub fn tip(&mut self, title: &str, lines: &[&str]) {
        self.ui.tip(title, lines);
    }

    pub fn over(&mut self, r: &Rect) -> bool {
        self.ui.ctx.over_quiet(r)
    }

    /// A key; `true` when clicked.
    pub fn key(&mut self, name: &str, r: Rect, label: &str, look: Look<'_>) -> bool {
        flat::key(&mut self.ui, name, r, label, look)
    }

    /// The width of a key bearing `label`.
    pub fn key_w(&self, label: &str) -> f32 {
        let style = self.ui.style(Face::NarrowBold11, self.ui.t.text, KEY_TRACK);
        (self.ui.measure(&style, &label.to_uppercase()) + self.u(18.0)).max(self.u(32.0))
    }

    /// A key as wide as its label from `x`, saying what it does on hover: its rect, and whether
    /// it was clicked.
    pub fn key_at(
        &mut self,
        name: &str,
        x: f32,
        y: f32,
        label: &str,
        look: Look<'_>,
        tip: &str,
    ) -> (Rect, bool) {
        let r = Rect::new(x, y, self.key_w(label), self.u(KEY_H));
        let click = if tip.is_empty() {
            self.key(name, r, label, look)
        } else {
            flat::key_tip(
                &mut self.ui,
                name,
                r,
                label,
                look,
                &format!("{label}\n{tip}"),
            )
        };
        (r, click)
    }

    /// A row key bearing `g`, its tooltip `tip` (its first line the title); `true` when clicked.
    pub fn icon_key(
        &mut self,
        name: &str,
        r: Rect,
        g: pyreal_rynthai_panel::glyphs::Glyph,
        look: Look<'_>,
        tip: &str,
    ) -> bool {
        flat::icon_key(&mut self.ui, name, r, g, look, None, tip)
    }

    /// A box that opens a list, lit while its list hangs from it. `true` when clicked.
    pub fn choice(&mut self, name: &str, r: Rect, value: &str) -> bool {
        let look = if self.list_from(r) {
            Look::Lit
        } else {
            Look::Plain
        };
        flat::dropdown(&mut self.ui, name, r, value, look)
    }

    /// [`Self::choice`] showing `hint` faint while nothing is chosen.
    pub fn choice_hint(&mut self, name: &str, r: Rect, value: Option<&str>, hint: &str) -> bool {
        let look = if self.list_from(r) {
            Look::Lit
        } else {
            Look::Plain
        };
        flat::dropdown_hint(&mut self.ui, name, r, value, hint, look)
    }

    /// Whether the open list hangs from the box over `r`.
    fn list_from(&self, r: Rect) -> bool {
        self.s.popup.as_ref().is_some_and(|p| {
            (p.anchor.x - r.x).abs() < 0.5
                && (p.anchor.y - r.y).abs() < 0.5
                && (p.anchor.w - r.w).abs() < 0.5
        })
    }

    /// A check box over `r` with `label` after it: its new state when clicked.
    pub fn check(&mut self, name: &str, r: Rect, label: &str, on: bool) -> Option<bool> {
        flat::check(&mut self.ui, name, r, label, on, Look::Plain)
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
        entry: Entry<'_>,
    ) -> Option<String> {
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
            let mut text = shown.to_owned();
            let mut focus = 0;
            flat::entry(&mut self.ui, name, r, &mut text, &mut focus, BOX, entry);
            self.s.texts.push(shown.to_owned());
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
                entry,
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

    /// A box a whole number is typed into with - and + beside it, across `r`: the number entered
    /// or stepped to.
    pub fn number(&mut self, name: &str, r: Rect, value: i64, least: i64) -> Option<i64> {
        let down = if value > least {
            Look::Plain
        } else {
            Look::Off("It is as low as it goes.")
        };
        let names = [format!("{name} down"), format!("{name} up")];
        let (mid, step) = flat::plus_minus(
            &mut self.ui,
            [names[0].as_str(), names[1].as_str()],
            r,
            [down, Look::Plain],
        );
        let mut out = (step != 0).then_some(value + i64::from(step));
        let entry = Entry {
            numeric: true,
            align: Align::Centre,
            hint: "",
            max: 256,
            unit: "",
            clear: false,
            secret: false,
        };
        if let Some(t) = self.typed(name, name, mid, &value.to_string(), entry) {
            match t.trim().parse::<i64>() {
                Ok(v) => out = Some(v.max(least)),
                Err(_) => self.s.say_bad("That isn't a whole number."),
            }
        }
        out
    }
}

/// How a number's box shows it.
pub(super) const NUMBER: Entry<'static> = Entry {
    numeric: true,
    align: Align::Right,
    hint: "",
    max: 256,
    unit: "",
    clear: false,
    secret: false,
};
