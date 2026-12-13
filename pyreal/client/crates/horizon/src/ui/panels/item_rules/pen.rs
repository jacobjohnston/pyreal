//! What the Items window draws with: RynthSuite's flat kit at the dashboard's size, the box a
//! number is typed into, and the type list a consumable's box opens.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::super::WindowId;
use super::{Data, ItemRulesPanel, ItemsAsk};
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit;

/// A number typed into the window's boxes: figures against the right end, eight at most.
const NUMBER: flat::Entry<'static> = flat::Entry {
    max: 8,
    ..flat::Entry::figures()
};

/// What the panel asks of its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Ask {
    Lists(ItemsAsk),
    Open(WindowId),
    /// An engine setting, by its knob, with its new word.
    Knob(&'static str, String),
    /// A summoning setting of Auto-Combat's.
    Summons(super::super::automation::PetsAsk),
    /// Appraise this item.
    Appraise(u32),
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

/// The pointer taken from what lies under the type list, to be given back to it.
pub(super) struct Covered {
    pressed: [bool; 3],
    mouse: (f32, f32),
    wheel: f32,
}

/// One frame's drawing of the panel.
pub(super) struct Pen<'x, 'p, 'a, 'd> {
    pub ui: Ui<'x, 'p, 'a>,
    pub s: &'d mut ItemRulesPanel,
    pub data: &'d Data,
    pub asks: Vec<Ask>,
    /// Lines cut to fit, whole, for tests.
    pub whole: Vec<String>,
}

impl Pen<'_, '_, '_, '_> {
    /// `v` RynthAi pixels on the screen.
    pub fn u(&self, v: f32) -> f32 {
        self.ui.px(v)
    }

    /// `text` from the left of `r` in `face`, cut at the end to fit and whole in a tooltip while
    /// cut; its width.
    pub fn words(&mut self, r: Rect, face: Face, colour: u32, text: &str) -> f32 {
        let style = self.ui.style(face, colour, 0.0);
        let (shown, cut) = kit::end_ellipsis(self.ui.p, &style, text, r.w.max(0.0));
        if cut {
            self.whole.push(text.to_owned());
            if self.ui.ctx.over_quiet(&r) {
                self.ui.tip(text, &[]);
            }
        }
        self.ui.text(style, r.x, r.y, r.h, &shown)
    }

    /// A line of small dim words at `x`, down from `y`.
    pub fn plain(&mut self, x: f32, y: &mut f32, w: f32, words: &str) {
        let h = self.u(18.0);
        let dim = self.ui.t.dim;
        self.words(Rect::new(x, *y, w, h), Face::Narrow10, dim, words);
        *y += h;
    }

    /// A key of a row: an icon, a danger look for delete, and why it can't be used where `why`
    /// says. `true` when clicked.
    pub fn row_key(&mut self, name: &str, r: Rect, g: Glyph, look: Look<'_>, tip: &str) -> bool {
        flat::icon_key(&mut self.ui, name, r, g, look, None, tip)
    }

    /// A box showing `shown` that can be typed into. A click gives it the keyboard with the
    /// whole of it selected, so typing replaces it; Enter or a press anywhere else enters it and
    /// Escape leaves it as it was. The text to enter, on the frame it is entered.
    pub fn typed(&mut self, name: &str, r: Rect, shown: &str) -> Option<String> {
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
            flat::entry(&mut self.ui, name, r, &mut text, &mut focus, BOX, NUMBER);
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
        self.whole.push(typing.text.clone());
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
                NUMBER,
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
            NUMBER,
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

    /// A whole number from `lo` to `hi`, called `title` in its tooltip: minus, the box it is
    /// typed into, plus. The number to set, on the frame it changes.
    pub fn number(
        &mut self,
        name: &str,
        title: &str,
        r: Rect,
        value: u32,
        (lo, hi): (u32, u32),
    ) -> Option<u32> {
        let side = r.h;
        let minus = Rect::new(r.x, r.y, side, r.h);
        let plus = Rect::new(r.right() - side, r.y, side, r.h);
        let gap = self.u(2.0);
        let field = Rect::new(minus.right() + gap, r.y, r.w - 2.0 * (side + gap), r.h);
        let mut out = None;
        let fewer = format!("One less\nDown to {lo}.");
        if self.row_key(
            &format!("{name} down"),
            minus,
            Glyph::Minus,
            Look::Plain,
            &fewer,
        ) {
            out = Some(value.saturating_sub(1).max(lo));
        }
        let more = format!("One more\nUp to {hi}.");
        if self.row_key(&format!("{name} up"), plus, Glyph::Plus, Look::Plain, &more) {
            out = Some((value + 1).min(hi));
        }
        if self.ui.ctx.over_quiet(&field) {
            let says = format!("Type {lo} to {hi} and press Enter.");
            self.ui.tip(title, &[&says]);
        }
        if let Some(text) = self.typed(name, field, &value.to_string()) {
            if let Ok(n) = text.trim().parse::<u32>() {
                out = Some(n.clamp(lo, hi));
            }
        }
        out.filter(|n| *n != value)
    }

    /// Takes the pointer from what lies under the type list before it is drawn; a press beside
    /// the list closes it and presses nothing else.
    pub fn cover(&mut self) -> Option<Covered> {
        let open = self.s.picking.is_some() || self.s.pet_popup.is_some();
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
            self.s.pet_popup = None;
        }
        None
    }

    /// Gives the pointer back for the type list.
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

    /// The type list hung from `anchor` in `body`, each kind with its name; the key chosen.
    pub fn kind_list(&mut self, body: Rect, anchor: Rect, at: &str) -> Option<&'static str> {
        let kinds = &super::model::KINDS;
        let rows: Vec<(&str, &str)> = kinds
            .iter()
            .map(|(key, label)| (*label, super::model::kind_says(key)))
            .collect();
        let chosen = kinds.iter().position(|(key, _)| *key == at);
        let (r, clicked) = flat::menu(&mut self.ui, "kind", anchor, body, &rows, chosen);
        self.s.popup_rect = Some(r);
        clicked.map(|i| kinds[i].0)
    }

    /// Escape outside a box closes the type list.
    pub fn escape(&mut self) {
        if self.s.typing() || !self.ui.ctx.input.keys.contains(&vk::ESCAPE) {
            return;
        }
        if self.s.picking.take().is_some() || self.s.pet_popup.take().is_some() {
            self.ui.ctx.input.take_key(vk::ESCAPE);
        }
    }

    pub fn ask(&mut self, a: ItemsAsk) {
        self.asks.push(Ask::Lists(a));
    }

    /// Sets an engine setting by its knob.
    pub fn ask_knob(&mut self, key: &'static str, word: String) {
        self.asks.push(Ask::Knob(key, word));
    }
}
