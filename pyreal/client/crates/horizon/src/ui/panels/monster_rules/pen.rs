//! What the Monsters panel draws with: RynthSuite's flat kit at the dashboard's size, the box a
//! number or a name is typed into, and the changes the frame asks for.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::super::automation::{PetsAsk, RuleView};
use super::{model, Data, MonsterRulesPanel};
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit;
use crate::ui::paint::Align;

/// Whose rule a control changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    /// The rule for anything else: the DEFAULT row.
    Anything,
    /// One monster, by name; a change gives it a rule of its own.
    Monster(String),
    /// A rule in the list, by its place and name.
    Rule { at: usize, name: String },
}

impl Who {
    /// Its part of a control's name.
    pub(super) fn title(&self) -> &str {
        match self {
            Self::Anything => "DEFAULT",
            Self::Rule { name, .. } if name.trim().is_empty() => "Expression rule",
            Self::Monster(n) | Self::Rule { name: n, .. } => n,
        }
    }

    /// Its part of a typed box's key.
    pub(super) fn key(&self) -> String {
        match self {
            Self::Anything => "default".to_owned(),
            Self::Monster(n) => format!("monster {n}"),
            Self::Rule { at, .. } => format!("rule {at}"),
        }
    }
}

/// What the panel asks of its host.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Ask {
    /// Change the rule at `at`, or add it.
    Rule {
        at: Option<usize>,
        rule: Box<RuleView>,
    },
    Remove(usize),
    /// Forget what was observed of the monster of this name.
    Forget(String),
    /// Say in the Log what would be done with the monster selected.
    Test(u32),
    /// Start every monster's kills, times and damage again from nothing.
    ResetStats,
    /// A summoning or pull-away setting changed.
    Pets(PetsAsk),
}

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
const BOX: u32 = 0x4D6F_6E31;

/// A control's height, a table row's, and a form line's, in RynthAi pixels.
pub(super) const CONTROL: f32 = 22.0;
pub(super) const CELL: f32 = 20.0;
pub(super) const LINE: f32 = 26.0;

/// One frame's drawing of the panel.
pub(super) struct Pen<'x, 'p, 'a, 'd> {
    pub ui: Ui<'x, 'p, 'a>,
    pub s: &'d mut MonsterRulesPanel,
    pub data: &'d Data<'d>,
    /// The rules as this frame's changes leave them.
    pub rules: Vec<RuleView>,
    pub asks: Vec<Ask>,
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

    /// A label in small spaced capitals in `r`, placed by `align`.
    pub fn caps(&mut self, r: Rect, text: &str, colour: u32, align: Align) {
        let x = match align {
            Align::Left => r.x,
            _ => {
                let style = self.ui.style(Face::NarrowBold11, colour, 0.18);
                let w = self.ui.measure(&style, &text.to_uppercase());
                if align == Align::Right {
                    r.right() - w
                } else {
                    r.x + (r.w - w) / 2.0
                }
            }
        };
        flat::label(&mut self.ui, x.round(), r.y, r.h, text, colour);
        self.s.texts.push(text.to_owned());
    }

    /// The tooltip for this frame: the first asked for wins.
    pub fn tip(&mut self, title: &str, lines: &[&str]) {
        self.ui.tip(title, lines);
    }

    pub fn note(&mut self, name: &str, r: Rect) {
        self.ui.note(name, r);
    }

    /// The pointer on the control `name` over `r`: over it, and clicked.
    pub fn hit(&mut self, name: &str, r: Rect) -> (bool, bool) {
        let h = self.ui.hit(name, r, true);
        (h.over, h.click)
    }

    /// A key in spaced capitals; `true` when clicked.
    pub fn key(&mut self, name: &str, r: Rect, label: &str, look: Look<'_>) -> bool {
        self.s.texts.push(label.to_owned());
        flat::key(&mut self.ui, name, r, label, look)
    }

    /// A box that opens a list, its value in the accent where `set` here and dim where it
    /// follows another rule, lit while its list hangs from it. `true` when clicked.
    pub fn choice(&mut self, name: &str, r: Rect, value: &str, set: bool) -> bool {
        self.s.texts.push(value.to_owned());
        let look = if self.list_from(r) {
            Look::Lit
        } else {
            Look::Plain
        };
        flat::dropdown_set(&mut self.ui, name, r, value, set, look)
    }

    /// [`Self::choice`] for a table's row: its words and caret, edged only under the pointer or
    /// while its list is open.
    pub fn cell_choice(&mut self, name: &str, r: Rect, value: &str, set: bool) -> bool {
        self.s.texts.push(value.to_owned());
        let look = if self.list_from(r) {
            Look::Lit
        } else {
            Look::Plain
        };
        flat::cell_dropdown(&mut self.ui, name, r, value, set, look)
    }

    /// Whether the open list hangs from the box over `r`.
    fn list_from(&self, r: Rect) -> bool {
        self.s.popup.as_ref().is_some_and(|p| {
            (p.anchor.x - r.x).abs() < 0.5
                && (p.anchor.y - r.y).abs() < 0.5
                && (p.anchor.w - r.w).abs() < 0.5
        })
    }

    /// A control with nothing behind it: what it would say, faint, and why on hover.
    pub fn greyed(&mut self, name: &str, r: Rect, value: &str, why: &str) {
        let h = self.ui.hit(name, r, false);
        flat::field(&mut self.ui, r, value, false, false, false, false);
        self.s.texts.push(value.to_owned());
        if h.over {
            self.tip(name, &[why]);
        }
    }

    /// A typed box at rest: its ground, lit under the pointer, and `shown` in the accent where
    /// `set` here, dim where it follows another rule, with `unit` dim after it.
    fn resting(&mut self, r: Rect, shown: &str, set: bool, numeric: bool, unit: &str) {
        let t = self.ui.t;
        let over = self.ui.ctx.over_quiet(&r);
        flat::fill(&mut self.ui, r, 3.0, t.inset);
        flat::edge(
            &mut self.ui,
            r,
            3.0,
            if over {
                pyreal_rynthai_panel::icons::mix(t.line, t.accent, 0.5)
            } else {
                t.line
            },
        );
        let face = if numeric {
            Face::Dash10
        } else {
            Face::Narrow11
        };
        let colour = if set { t.accent } else { t.dim };
        let pad = self.u(6.0);
        let mut inner = Rect::new(r.x + pad, r.y, (r.w - 2.0 * pad).max(0.0), r.h);
        if !unit.is_empty() {
            let style = self.ui.style(Face::Narrow10, t.dim, 0.0);
            let w = self.ui.measure(&style, unit);
            self.ui
                .text(style, (inner.right() - w).round(), r.y, r.h, unit);
            inner.w = (inner.w - w - self.u(3.0)).max(0.0);
        }
        let align = if numeric { Align::Right } else { Align::Left };
        self.text(inner, face, colour, align, shown);
    }

    /// A box showing `shown` that can be typed into. A click gives it the keyboard with the
    /// whole of it selected, so typing replaces it; Enter or a press anywhere else enters it and
    /// Escape leaves it as it was. `numeric` shows figures against its right end. The text to
    /// enter, on the frame it is entered.
    #[allow(clippy::too_many_arguments)]
    pub fn typed(
        &mut self,
        name: &str,
        key: &str,
        r: Rect,
        shown: &str,
        set: bool,
        numeric: bool,
    ) -> Option<String> {
        self.typed_unit(name, key, r, shown, set, numeric, "")
    }

    /// [`Self::typed`] with `unit` dim after its number.
    #[allow(clippy::too_many_arguments)]
    pub fn typed_unit(
        &mut self,
        name: &str,
        key: &str,
        r: Rect,
        shown: &str,
        set: bool,
        numeric: bool,
        unit: &str,
    ) -> Option<String> {
        let kind = if numeric {
            flat::Entry::figures()
        } else {
            flat::Entry::words()
        }
        .with_unit(unit);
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
                self.note(name, r);
                let input = &mut *self.ui.ctx.input;
                input
                    .nav
                    .note(r, pyreal_ui_kit::nav::Kind::Text, &input.occluders);
                self.resting(r, shown, set, numeric, unit);
                return None;
            }
            let mut text = shown.to_owned();
            let mut focus = 0;
            flat::entry(&mut self.ui, name, r, &mut text, &mut focus, BOX, kind);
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
            self.resting(r, &typing.text, true, numeric, unit);
            self.note(name, r);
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
            kind,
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

    /// A free box of the panel's own, `text` typed into it while `focus` holds `id`, and `hint`
    /// faint in it while it is empty. `true` when Enter is pressed in it.
    #[allow(clippy::too_many_arguments)]
    pub fn entry(
        &mut self,
        name: &str,
        r: Rect,
        text: &mut String,
        focus: &mut u32,
        id: u32,
        hint: &str,
    ) -> bool {
        let entered = flat::entry(&mut self.ui, name, r, text, focus, id, flat::Entry::words());
        if text.is_empty() && *focus != id {
            let pad = self.u(6.0);
            let inner = Rect::new(r.x + pad, r.y, r.w - 2.0 * pad, r.h);
            let faint = self.ui.t.faint;
            self.text(inner, Face::Narrow11, faint, Align::Left, hint);
        }
        entered
    }

    /// The rule a change to `who` starts from, and its place; none when its rule has gone.
    pub fn resolve(&self, who: &Who) -> Option<(Option<usize>, RuleView)> {
        let rules = &self.rules;
        match who {
            Who::Anything => Some(model::default_at(rules).map_or_else(
                || (None, RuleView::default()),
                |i| (Some(i), rules[i].clone()),
            )),
            Who::Monster(name) => Some(model::own(rules, name).map_or_else(
                || (None, model::copy_for(rules, name)),
                |i| (Some(i), rules[i].clone()),
            )),
            // The rule at its place, else the first other of its name; never the DEFAULT row.
            Who::Rule { at, name } => rules
                .get(*at)
                .filter(|r| r.name == *name && !model::is_default(r))
                .map(|_| *at)
                .or_else(|| {
                    rules
                        .iter()
                        .position(|r| r.name == *name && !model::is_default(r))
                })
                .map(|i| (Some(i), rules[i].clone())),
        }
    }

    /// Changes `who`'s rule by `change`, giving a monster without one its own. Nothing is asked
    /// when nothing changes.
    pub fn edit(&mut self, who: &Who, change: impl FnOnce(&mut RuleView)) {
        let Some((at, was)) = self.resolve(who) else {
            return;
        };
        let mut rule = was.clone();
        change(&mut rule);
        if rule != was {
            self.set(at, rule);
        }
    }

    /// Asks for `rule` at `at`, or as a new one, and shows it at once.
    pub fn set(&mut self, at: Option<usize>, rule: RuleView) {
        model::put(&mut self.rules, at, rule.clone());
        self.asks.push(Ask::Rule {
            at,
            rule: Box::new(rule),
        });
    }

    /// Asks for the rule at `at` to go. The rule for anything else stays.
    pub fn remove(&mut self, at: usize) {
        if self.rules.get(at).is_some_and(|r| !model::is_default(r)) {
            self.rules.remove(at);
            self.asks.push(Ask::Remove(at));
        }
    }

    /// Removes the monster `name`'s own rules: it follows the rules that cover it again.
    pub fn back_to_default(&mut self, name: &str) {
        while let Some(at) = model::own(&self.rules, name) {
            self.remove(at);
        }
    }
}
