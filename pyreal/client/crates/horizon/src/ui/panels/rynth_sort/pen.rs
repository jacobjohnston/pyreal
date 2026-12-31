//! What RynthSort's window draws with: lines cut to fit, wrapped text, chips, icons and the frame
//! round the packs.

use std::collections::HashMap;

use pyreal_automation::rynth_sort::edits::Entry;
use pyreal_automation::rynth_sort::kinds::{self, Class};
use pyreal_automation::rynth_sort::screen::{Chip, Screen, ScreenAsk};
use pyreal_rynthai_panel::flat::{self, Look, CONTROL_H};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::{accent, mix};
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::{Asked, RynthSortWindow, Sheet};
use crate::art::AcArt as _;
use crate::draw::{Argb, Rect, WHITE};
use crate::ui::game::Item;
use crate::ui::input::vk;
use crate::ui::kit;

/// The space between two controls, and between two cards.
pub(super) const GAP: f32 = 6.0;
/// A card's padding.
pub(super) const PAD: f32 = 8.0;
/// A chip's height.
pub(super) const CHIP_H: f32 = 18.0;
/// A line of small text.
pub(super) const LINE: f32 = 14.0;
/// The widths from which the packs stand beside the main pack, and the plan beside both.
const TWO: f32 = 560.0;
const THREE: f32 = 880.0;

/// What a chip's click asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChipAct {
    Remove,
    TurnOn,
}

/// One frame's drawing of the window.
pub(super) struct Pen<'x, 'p, 'a, 'd> {
    pub ui: Ui<'x, 'p, 'a>,
    pub s: &'d mut RynthSortWindow,
    pub v: &'d Screen,
    /// The items carried, by id, for their pictures.
    pub items: &'d HashMap<u32, &'d Item>,
    /// The text box with the keyboard.
    pub focus: &'d mut u32,
    /// The item being dragged, from here or from another window.
    pub in_hand: Option<u32>,
    pub out: Asked,
}

impl Pen<'_, '_, '_, '_> {
    /// `v` RynthAi pixels on the screen.
    pub fn u(&self, v: f32) -> f32 {
        self.ui.px(v)
    }

    pub fn ask(&mut self, a: ScreenAsk) {
        self.out.asks.push(a);
    }

    /// The color a warning stands in.
    pub const fn amber() -> Argb {
        accent::RED
    }

    /// `text` from the left of `r`, cut at the end to fit and whole in a tooltip while cut; its
    /// width.
    pub fn words(&mut self, r: Rect, face: Face, color: Argb, text: &str) -> f32 {
        let style = self.ui.style(face, color, 0.0);
        let (shown, cut) = kit::end_ellipsis(self.ui.p, &style, text, r.w.max(0.0));
        if cut && self.ui.ctx.over_quiet(&r) {
            self.ui.tip(text, &[]);
        }
        self.ui.text(style, r.x, r.y, r.h, &shown)
    }

    /// `text` against the right of `r`; its width.
    pub fn words_right(&mut self, r: Rect, face: Face, color: Argb, text: &str) -> f32 {
        let style = self.ui.style(face, color, 0.0);
        let w = self.ui.measure(&style, text).min(r.w);
        self.words(
            Rect::new(r.right() - w - 0.5, r.y, w + 0.5, r.h),
            face,
            color,
            text,
        );
        w
    }

    /// `text` broken over as many lines as it needs, down from `y`.
    pub fn para(&mut self, x: f32, y: &mut f32, w: f32, face: Face, color: Argb, text: &str) {
        let style = self.ui.style(face, color, 0.0);
        let h = self.u(LINE);
        for line in self.ui.p.wrap(&style, text, w.max(1.0)) {
            self.ui.text(style, x, *y, h, &line);
            *y += h;
        }
    }

    /// Pieces of text run on as one paragraph, the marked ones brighter.
    pub fn run_on(&mut self, x: f32, y: &mut f32, w: f32, pieces: &[(String, bool)]) {
        let t = self.ui.t;
        let h = self.u(LINE);
        let space = {
            let style = self.ui.style(Face::Narrow11, t.dim, 0.0);
            self.ui.measure(&style, "a a") - self.ui.measure(&style, "aa")
        };
        let mut at = x;
        for (text, strong) in pieces {
            let (face, color) = if *strong {
                (Face::NarrowBold11, t.text)
            } else {
                (Face::Narrow11, t.dim)
            };
            let style = self.ui.style(face, color, 0.0);
            for (i, word) in text.split(' ').enumerate() {
                if i > 0 {
                    at += space;
                }
                let ww = self.ui.measure(&style, word);
                if at > x && at + ww > x + w {
                    at = x;
                    *y += h;
                }
                if !word.is_empty() {
                    self.ui.text(style, at, *y, h, word);
                }
                at += ww;
            }
        }
        *y += h;
    }

    /// A key as wide as its label from `x`; `true` when clicked.
    #[allow(clippy::too_many_arguments)]
    pub fn key_at(
        &mut self,
        name: &str,
        (x, y): (&mut f32, f32),
        g: Option<Glyph>,
        label: &str,
        look: Look<'_>,
        tip: &str,
    ) -> bool {
        let w = (flat::key_width(&self.ui, g, label) + self.u(8.0)).round();
        let r = Rect::new(*x, y, w, self.u(CONTROL_H));
        *x += w + self.u(GAP);
        let click = flat::menu_key(&mut self.ui, name, r, g, label, look, false, false);
        if !matches!(look, Look::Off(_)) && self.ui.ctx.over_quiet(&r) {
            self.ui.tip(label, &[tip]);
        }
        click
    }

    /// How wide [`Self::key_at`] draws the key.
    pub fn key_room(&self, g: Option<Glyph>, label: &str) -> f32 {
        (flat::key_width(&self.ui, g, label) + self.u(8.0)).round()
    }

    /// The dot of a kind's own color.
    pub fn dot(&mut self, x: f32, y: f32, class: Class) {
        let r = self.u(3.5);
        let color = 0xFF00_0000 | mix(kinds::color(class), 0x00FF_FFFF, 0.2);
        kit::disc(self.ui.p, x, y, r, color);
    }

    /// The picture of item `id` over `r`, or a tile of its kind's color with its first letter.
    pub fn picture(&mut self, id: u32, class: Option<Class>, name: &str, r: Rect, strength: f32) {
        let sprite = self.items.get(&id).and_then(|i| self.ui.p.art.ac_item(i));
        if let Some(s) = sprite {
            self.ui.p.sprite(&s, r, Theme::a(WHITE, strength));
        } else if let Some(class) = class {
            let letter: String = name
                .chars()
                .find(|c| c.is_alphanumeric())
                .into_iter()
                .collect();
            let color = 0xFF00_0000 | kinds::color(class);
            flat::tile(
                &mut self.ui,
                r,
                color,
                &letter.to_uppercase(),
                strength < 0.9,
            );
        }
    }

    /// How wide a chip is.
    fn chip_width(&self, c: &Chip, most: f32) -> f32 {
        let style = self.ui.style(Face::Narrow10, WHITE, 0.0);
        (self.ui.measure(&style, &c.label) + self.u(40.0))
            .min(most)
            .ceil()
    }

    /// Chips flowing across `w` from (`x`, `y`), which is left after the last one; the chip whose
    /// x or whose face was clicked. `key` names their controls.
    pub fn chips(
        &mut self,
        key: &str,
        (x, y): (&mut f32, &mut f32),
        w: f32,
        chips: &[Chip],
    ) -> Option<(usize, ChipAct)> {
        let x0 = *x;
        let (h, gap) = (self.u(CHIP_H).round(), self.u(4.0));
        let mut act = None;
        for (i, c) in chips.iter().enumerate() {
            let cw = self.chip_width(c, w);
            if *x > x0 && *x + cw > x0 + w {
                *x = x0;
                *y += h + gap;
            }
            if let Some(a) = self.chip(key, Rect::new(*x, *y, cw, h), c) {
                act = Some((i, a));
            }
            *x += cw + gap;
        }
        act
    }

    fn chip(&mut self, key: &str, r: Rect, c: &Chip) -> Option<ChipAct> {
        let t = self.ui.t;
        let side = self.u(16.0);
        let cross = Rect::new(r.right() - side, r.y, side, r.h);
        let face = Rect::new(r.x, r.y, r.w - side, r.h);
        let on = self.ui.hit(&format!("{key} {}", c.label), face, true);
        let off = self
            .ui
            .hit(&format!("{key} remove {}", c.label), cross, true);
        flat::fill(&mut self.ui, r, 9.0, if c.off { t.inset } else { t.key });
        let rim = if on.over && c.off { t.accent } else { t.line };
        flat::edge(&mut self.ui, r, 9.0, rim);
        let color = if c.off {
            t.faint
        } else if c.overflow {
            t.dim
        } else {
            t.text
        };
        let mark = Rect::new(r.x + self.u(4.0), r.y, self.u(14.0), r.h);
        match &c.entry {
            Entry::Kind(class) => {
                self.dot(mark.x + mark.w / 2.0, r.y + r.h / 2.0, *class);
            }
            Entry::Name(_) => flat::icon(&mut self.ui, Glyph::TextAa, mark, 10.0, t.dim),
        }
        let x = mark.right() + self.u(3.0);
        let style = self.ui.style(Face::Narrow10, color, 0.0);
        let (shown, cut) = kit::end_ellipsis(self.ui.p, &style, &c.label, (cross.x - x).max(0.0));
        self.ui.text(style, x, r.y, r.h, &shown);
        let faint = if off.over { t.text } else { t.dim };
        flat::icon(&mut self.ui, Glyph::X, cross, 8.0, faint);
        if on.over {
            let title = if cut { c.label.as_str() } else { "" };
            self.ui.tip(title, &[&c.tip]);
        } else if off.over {
            self.ui.tip("Take it out", &[&c.tip]);
        }
        match (off.click, on.click && c.off) {
            (true, _) => Some(ChipAct::Remove),
            (_, true) => Some(ChipAct::TurnOn),
            _ => None,
        }
    }

    /// The dashed-looking key after a pack's chips; `true` when clicked.
    pub fn add_chip(
        &mut self,
        name: &str,
        label: &str,
        tip: &str,
        (x, y): (&mut f32, &mut f32),
        (x0, w): (f32, f32),
    ) -> bool {
        let t = self.ui.t;
        let style = self.ui.style(Face::Narrow10, t.accent, 0.0);
        let cw = (self.ui.measure(&style, label) + self.u(16.0))
            .min(w)
            .ceil();
        let h = self.u(CHIP_H).round();
        if *x > x0 && *x + cw > x0 + w {
            *x = x0;
            *y += h + self.u(4.0);
        }
        let r = Rect::new(*x, *y, cw, h);
        let hit = self.ui.hit(name, r, true);
        if hit.over {
            flat::fill(&mut self.ui, r, 9.0, t.key);
            self.ui.tip(label.trim_start_matches("+ "), &[tip]);
        }
        let rim = if hit.over {
            t.accent
        } else {
            mix(t.line, t.accent, 0.4)
        };
        flat::edge(&mut self.ui, r, 9.0, rim);
        self.ui.text(style, r.x + self.u(8.0), r.y, r.h, label);
        *x += cw + self.u(4.0);
        hit.click
    }

    /// A card's ground over `r`, lit while an item in hand is over it.
    pub fn card_ground(&mut self, r: Rect, lit: bool) {
        let t = self.ui.t;
        flat::fill(&mut self.ui, r, 5.0, mix(t.bg, t.inset, 0.55));
        flat::edge(&mut self.ui, r, 5.0, if lit { t.accent } else { t.line });
    }

    /// The whole window over `body`.
    pub fn frame(&mut self, body: Rect) {
        let not_ready = if self.v.main_id == 0 {
            Some(self.v.not_ready.unwrap_or("Log in to sort your packs."))
        } else {
            self.v.not_ready
        };
        if let Some(says) = not_ready {
            self.s.sheet = None;
            let style = self.ui.style(Face::Narrow11, self.ui.t.dim, 0.0);
            let w = self.ui.measure(&style, says);
            self.ui
                .text(style, body.x + (body.w - w) / 2.0, body.y, body.h, says);
            return;
        }
        self.offer_layouts();
        self.escape();
        // A sheet and the toast stand over the rest.
        let over = self.ui.ctx.input.occluders.len();
        if self.s.sheet.is_some() {
            self.ui.ctx.input.occluders.push(body);
        } else if let Some(r) = self.s.toast_rect {
            self.ui.ctx.input.occluders.push(r);
        }
        let mut y = body.y;
        self.header(body, &mut y);
        self.strips(body, &mut y);
        let area = Rect::new(body.x, y, body.w, (body.bottom() - y).max(0.0));
        self.packs(area);
        self.ui.ctx.input.occluders.truncate(over);
        self.sheet(body);
        self.toast(body);
        let wanted = self.s.sheet == Some(Sheet::Layouts);
        if wanted != self.s.fitting {
            self.s.fitting = wanted;
            self.ask(ScreenAsk::WantLayouts(wanted));
        }
    }

    /// The layouts open by themselves once for a character with no rules.
    fn offer_layouts(&mut self) {
        let who = format!("{}|{}", self.v.server, self.v.character);
        if self.s.offered == who || self.s.sheet.is_some() {
            return;
        }
        if self.v.no_rules && !self.v.packs.is_empty() {
            self.s.offered = who;
            self.s.previewed = Some("Everyday");
            self.s.show(Sheet::Layouts);
        }
    }

    /// Escape outside a box closes the sheet.
    fn escape(&mut self) {
        if self.s.sheet.is_some()
            && *self.focus == 0
            && self.ui.ctx.input.keys.contains(&vk::ESCAPE)
        {
            self.ui.ctx.input.take_key(vk::ESCAPE);
            self.s.sheet = None;
        }
    }

    /// The packs and the plan over `area`, scrolled together.
    fn packs(&mut self, area: Rect) {
        self.wheel_over_slots();
        let mut offset = self.s.scroll;
        let bar = flat::scroll(
            &mut self.ui,
            "packs scroll",
            area,
            self.s.content,
            &mut offset,
        );
        self.s.scroll = offset;
        self.ui.flush_text();
        self.ui.p.list.push_clip(area);
        let gap = self.u(GAP + 4.0).round();
        let (x, y, w) = (area.x, area.y - offset, area.w - bar);
        let units = w / self.u(1.0);
        let end = if units >= THREE {
            let main = (w * 0.27).round();
            let plan = (w * 0.24).round();
            let packs = w - main - plan - 2.0 * gap;
            let a = self.main_card(x, y, main);
            let b = self.side_cards(x + main + gap, y, packs, true);
            let c = self.plan(x + w - plan, y, plan);
            a.max(b).max(c)
        } else if units >= TWO {
            let half = ((w - gap) * 0.46).floor();
            let a = self.main_card(x, y, half);
            let b = self.side_cards(x + half + gap, y, w - half - gap, false);
            self.plan(x, a.max(b) + gap, w)
        } else {
            let a = self.main_card(x, y, w);
            let b = self.side_cards(x, a + gap, w, false);
            self.plan(x, b + gap, w)
        };
        // Room under the last line for the toast.
        self.s.content = end - y + self.u(if self.v.toast.is_some() { 40.0 } else { 0.0 });
        self.ui.flush_text();
        self.ui.p.list.pop_clip();
    }

    /// The wheel over the main pack's slots turns them until they reach their end, then the packs.
    fn wheel_over_slots(&mut self) {
        let Some((r, content)) = self.s.slots else {
            return;
        };
        let wheel = self.ui.ctx.input.wheel;
        let most = (content - r.h).max(0.0);
        let room = if wheel > 0.0 {
            self.s.slots_scroll > 0.0
        } else {
            self.s.slots_scroll < most
        };
        if wheel != 0.0 && room && self.ui.ctx.input.hover(&r) {
            self.s.slots_scroll = (self.s.slots_scroll - wheel * self.u(48.0)).clamp(0.0, most);
            self.ui.ctx.input.wheel = 0.0;
        }
    }
}
