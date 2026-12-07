//! What the Monsters panel draws with: RynthAi's flat controls in the skin's colours, the box a
//! number or a name is typed into, and the changes the frame asks for.

use pyreal_rynthai_panel::theme::Theme;

use super::super::automation::{PetsAsk, RuleView};
use super::{model, Data, MonsterRulesPanel};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

/// What the player set: RynthAi's gold.
pub(super) const GOLD: u32 = 0xFFFF_D16A;
/// A switch that is on: RynthAi's green.
pub(super) const ON: u32 = 0xFF33_CC66;
/// A switch that is off.
pub(super) const OFF: u32 = 0xFF4D_4D4D;
/// What deletes.
pub(super) const RED: u32 = 0xFFFF_8A8A;
/// A monster in sight, and the one selected: RynthAi's green and teal washes.
pub(super) const NEAR_WASH: u32 = 0x2233_CC66;
pub(super) const SELECTED_WASH: u32 = 0x3322_C8C0;
pub(super) const SELECTED_RULE: u32 = 0xFF3A_D6C8;
const BLACK: u32 = 0xFF00_0000;

/// The size of the panel's text, in points.
pub(super) const TEXT: f32 = 14.0;
pub(super) const SMALL: f32 = 12.0;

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

/// One frame's drawing of the panel.
pub(super) struct Pen<'x, 'p, 'a, 'd> {
    pub p: &'x mut Painter<'p>,
    pub ctx: &'x mut Ctx<'a>,
    pub t: Theme,
    pub s: &'d mut MonsterRulesPanel,
    pub data: &'d Data<'d>,
    /// The rules as this frame's changes leave them.
    pub rules: Vec<RuleView>,
    pub asks: Vec<Ask>,
    pub tip: Option<(String, Vec<String>)>,
}

impl Pen<'_, '_, '_, '_> {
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

    /// A box that opens a list: its value in `colour` and an arrow. `true` when clicked.
    pub fn choice(&mut self, name: &str, r: Rect, value: &str, colour: u32) -> bool {
        let (over, click) = self.hit(name, r, true);
        self.face(r, Look::Plain, over);
        let arrow = self.u(16.0);
        let inner = Rect::new(r.x + self.u(6.0), r.y, r.w - arrow - self.u(8.0), r.h);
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
                // At rest it is the panel's own box, its value in the colour that says whose.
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
