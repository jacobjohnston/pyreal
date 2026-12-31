//! The packs as cards: the main pack's slots, and each side pack with its job, what its rules name
//! and what is in it.

use pyreal_automation::rynth_sort::plan::Scope;
use pyreal_automation::rynth_sort::screen::{found, PackCard, ScreenAsk, Tile};
use pyreal_rynthai_panel::flat::{self, Look, CONTROL_H};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::mix;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::Face;

use super::super::short_count;
use super::pen::{ChipAct, Pen, CHIP_H, GAP, LINE, PAD};
use super::Sheet;
use crate::draw::{Rect, WHITE};

/// A slot's side and the space between two.
const SLOT: f32 = 32.0;
const SLOT_GAP: f32 = 3.0;
/// The main pack's slots scroll past this height.
const SLOTS_SHOWN: f32 = 360.0;
/// The narrowest a side pack's card stands beside another.
const CARD_W: f32 = 210.0;
/// A card's heading.
const HEAD: f32 = 20.0;

const MAIN_HINT: &str =
    "Items no rule names stay here. Drag an item onto a pack to send its kind there, or click it.";
const RULES_HINT: &str =
    "Each pack takes what its rules name. Use + Add a rule on a pack, or drag an item onto one.";
const NO_RULES: &str =
    "No rules yet, so nothing goes to your side packs. A starter layout fills them in one click.";
const EMPTY_TIP: &str = "Moves the items in your side packs to the main pack. Auto-sort turns off so nothing moves back. Also: /rsort unpack";
const PICK_TIP: &str = "Everyday, Hunting, Crafting or Just the basics, fitted to your packs. You see what would move first.";
const ADD_TIP: &str = "Say what goes to this pack: type part of a name, or pick a kind of item. You can also drag an item onto the pack.";

impl Pen<'_, '_, '_, '_> {
    /// The main pack's card down from `y`; where it ends.
    pub fn main_card(&mut self, x: f32, y: f32, w: f32) -> f32 {
        let v = self.v;
        let main = &v.main;
        let height = self.s.heights.get(&0).copied().unwrap_or(0.0);
        self.card_ground(Rect::new(x, y, w, height), false);
        let pad = self.u(PAD);
        let (ix, iw) = (x + pad, w - 2.0 * pad);
        let mut at = y + pad;
        let head = Rect::new(ix, at, iw, self.u(HEAD));
        let left = self.fold_and_count(head, 0, main.folded, (main.tiles.len(), main.capacity));
        let t = self.ui.t;
        self.words(
            Rect::new(ix, at, left - ix, head.h),
            Face::NarrowBold13,
            t.text,
            "Main pack",
        );
        at += head.h + self.u(3.0);
        self.meter(ix, &mut at, iw, main.tiles.len(), main.capacity);
        if !main.folded {
            self.para(ix, &mut at, iw, Face::Narrow10, t.dim, MAIN_HINT);
            if !main.handy.is_empty() {
                self.para(ix, &mut at, iw, Face::Narrow10, t.accent, &main.handy);
            }
            at += self.u(4.0);
            self.main_slots(ix, &mut at, iw);
        }
        at += pad;
        self.s.heights.insert(0, at - y);
        at
    }

    /// The main pack's slots, which scroll by themselves once they are tall.
    fn main_slots(&mut self, x: f32, y: &mut f32, w: f32) {
        let v = self.v;
        let slots = v.main.tiles.len().max(v.main.capacity);
        let shown = self.u(SLOTS_SHOWN);
        let bar = self.u(flat::SCROLL_W + 4.0);
        let tall = self.slots_height(slots, self.columns(w, 3, 12));
        if tall <= shown {
            self.s.slots = None;
            self.slots(x, *y, self.columns(w, 3, 12), &v.main.tiles, &[], slots);
            *y += tall;
            return;
        }
        let columns = self.columns(w - bar, 3, 12);
        let tall = self.slots_height(slots, columns);
        let r = Rect::new(x, *y, w, shown);
        let mut offset = self.s.slots_scroll;
        let wheel = std::mem::take(&mut self.ui.ctx.input.wheel);
        flat::scroll(&mut self.ui, "main scroll", r, tall, &mut offset);
        self.ui.ctx.input.wheel = wheel;
        self.s.slots_scroll = offset;
        self.s.slots = Some((r, tall));
        self.ui.flush_text();
        self.ui.p.list.push_clip(r);
        self.slots(x, *y - offset, columns, &v.main.tiles, &[], slots);
        self.ui.flush_text();
        self.ui.p.list.pop_clip();
        *y += shown;
    }

    /// The side packs' heading and cards down from `y`; where they end.
    pub fn side_cards(&mut self, x: f32, y: f32, w: f32, wide: bool) -> f32 {
        let v = self.v;
        let t = self.ui.t;
        let mut at = y;
        let head = Rect::new(x, at, w, self.u(HEAD));
        let mut right = head.right();
        if v.packs.len() > 1 {
            let folded = v.packs.iter().all(|p| p.folded);
            let label = if folded { "Open all" } else { "Fold all" };
            right -= self.key_room(None, label);
            let tip = if folded {
                "Show each side pack's slots."
            } else {
                "Fold each side pack down to its name and rules."
            };
            let mut kx = right;
            if self.key_at("fold all", (&mut kx, at), None, label, Look::Plain, tip) {
                self.ask(ScreenAsk::FoldAll(!folded));
            }
        }
        if !v.packs.is_empty() {
            let label = "Empty all";
            let look = if v.busy {
                Look::Off("A sort is running.")
            } else {
                Look::Plain
            };
            right -= self.key_room(None, label) + self.u(GAP);
            let mut kx = right;
            if self.key_at("empty all", (&mut kx, at), None, label, look, EMPTY_TIP) {
                self.ask(ScreenAsk::Sort(Scope::Unpack(None)));
            }
        }
        self.words(
            Rect::new(x, at, right - x, head.h),
            Face::NarrowBold13,
            t.text,
            "Side packs",
        );
        at += self.u(CONTROL_H) + self.u(2.0);
        if v.packs.is_empty() {
            let says = "You carry no side packs, so items stay in the main pack.";
            self.para(x, &mut at, w, Face::Narrow11, t.dim, says);
            return at;
        }
        if v.no_rules {
            self.para(x, &mut at, w, Face::Narrow11, t.text, NO_RULES);
            at += self.u(4.0);
            let mut kx = x;
            let g = Some(Glyph::SquaresFour);
            let look = Look::Lit;
            if self.key_at(
                "pick a layout",
                (&mut kx, at),
                g,
                "Pick a layout",
                look,
                PICK_TIP,
            ) {
                self.s.previewed = Some("Everyday");
                self.s.show(Sheet::Layouts);
            }
            at += self.u(CONTROL_H);
        } else {
            self.para(x, &mut at, w, Face::Narrow10, t.dim, RULES_HINT);
        }
        at += self.u(GAP);
        // Each card goes under the shortest column so far.
        let gap = self.u(GAP + 2.0).round();
        let columns = if wide {
            self.fitting(w, CARD_W, gap).max(1)
        } else {
            1
        };
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few columns.
        let cw = ((w - gap * (columns - 1) as f32) / columns as f32).floor();
        let mut ends = vec![at; columns];
        for p in &v.packs {
            let c = (0..columns).fold(0, |best, i| if ends[i] < ends[best] { i } else { best });
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few columns.
            let cx = x + (cw + gap) * c as f32;
            ends[c] = self.side_card(p, cx, ends[c], cw) + gap;
        }
        ends.into_iter().fold(at, f32::max) - gap
    }

    /// How many things `each` RynthAi pixels wide fit across `w`.
    fn fitting(&self, w: f32, each: f32, gap: f32) -> usize {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: a few.
        let n = ((w + gap) / (self.u(each) + gap)).floor().max(0.0) as usize;
        n
    }

    fn side_card(&mut self, p: &PackCard, x: f32, y: f32, w: f32) -> f32 {
        let t = self.ui.t;
        let height = self.s.heights.get(&p.id).copied().unwrap_or(0.0);
        let card = Rect::new(x, y, w, height);
        let over = self.in_hand.is_some() && self.ui.ctx.input.hover(&card);
        self.card_ground(card, over);
        if over {
            self.dropped_on(p);
        }
        let pad = self.u(PAD);
        let (ix, iw) = (x + pad, w - 2.0 * pad);
        let mut at = y + pad;
        let head = Rect::new(ix, at, iw, self.u(HEAD));
        let mut left = self.fold_and_count(head, p.id, p.folded, (p.tiles.len(), p.capacity));
        left = self.job_key(p, head, left);
        // Its number, which picks it out in the game.
        let badge = Rect::new(ix, at, head.h, head.h);
        let number = p.number.to_string();
        let h = self.ui.hit(&format!("number {number}"), badge, true);
        flat::fill(
            &mut self.ui,
            badge,
            4.0,
            if h.over {
                mix(t.key, t.accent, 0.3)
            } else {
                t.key
            },
        );
        let style = self.ui.style(Face::NarrowBold11, t.accent, 0.0);
        let nw = self.ui.measure(&style, &number);
        self.ui.text(
            style,
            badge.x + (badge.w - nw) / 2.0,
            badge.y,
            badge.h,
            &number,
        );
        if h.over {
            let says = "Select this pack in the game, as clicking it in your inventory would, so you can see which one it is. Nothing moves.";
            self.ui.tip(&p.label, &[says]);
        }
        if h.click {
            self.out.select = Some(p.id);
        }
        let nx = badge.right() + self.u(6.0);
        let name = Rect::new(nx, at, (left - nx).max(0.0), head.h);
        self.words(name, Face::NarrowBold13, t.text, &p.name);
        if self.ui.ctx.over_quiet(&name) {
            self.ui.tip(&p.label, &[&p.tip]);
        }
        at += head.h + self.u(2.0);
        // Where it is, and what is coming.
        let line = Rect::new(ix, at, iw, self.u(LINE));
        let coming = match p.coming.len() {
            0 => 0.0,
            n => {
                let says = format!("+{n} coming");
                self.words_right(line, Face::NarrowBold11, t.accent, &says) + self.u(6.0)
            }
        };
        let place = Rect::new(ix, at, iw - coming, line.h);
        self.words(place, Face::Narrow10, t.dim, &p.place);
        at += line.h + self.u(3.0);
        self.meter(ix, &mut at, iw, p.tiles.len(), p.capacity);
        if let Some(job) = &p.job {
            let color = if job.problem { Self::amber() } else { t.dim };
            self.para(ix, &mut at, iw, Face::Narrow10, color, &job.line);
            at += self.u(3.0);
        }
        self.pack_rules(p, ix, &mut at, iw);
        for line in &p.warnings {
            self.para(ix, &mut at, iw, Face::Narrow10, Self::amber(), line);
            at += self.u(2.0);
        }
        if !p.folded {
            at += self.u(2.0);
            let columns = self.columns(iw, 3, 6);
            let slots = (p.tiles.len() + p.coming.len()).max(p.capacity);
            self.slots(ix, at, columns, &p.tiles, &p.coming, slots);
            at += self.slots_height(slots, columns);
        }
        at += pad;
        self.s.heights.insert(p.id, at - y);
        at
    }

    /// A pack's chips and + Add a rule.
    fn pack_rules(&mut self, p: &PackCard, x: f32, y: &mut f32, w: f32) {
        let t = self.ui.t;
        if p.chips.is_empty() && p.job.is_none() {
            let says = "No rules yet: nothing goes here.";
            self.para(x, y, w, Face::Narrow10, t.dim, says);
            *y += self.u(2.0);
        }
        let mut cx = x;
        let key = format!("rule {}", p.number);
        if let Some((i, act)) = self.chips(&key, (&mut cx, y), w, &p.chips) {
            let c = &p.chips[i];
            self.ask(match act {
                ChipAct::Remove => ScreenAsk::RemoveChip {
                    rule: c.rule,
                    entry: c.entry.clone(),
                },
                ChipAct::TurnOn => ScreenAsk::TurnOn(c.rule),
            });
        }
        let name = format!("add {}", p.number);
        if self.add_chip(&name, "+ Add a rule", ADD_TIP, (&mut cx, y), (x, w)) {
            self.s.show(Sheet::Rule(p.id));
        }
        *y += self.u(CHIP_H).round() + self.u(4.0);
    }

    /// The pack's job, or a key to give it one, right-aligned before `right`; its left end.
    fn job_key(&mut self, p: &PackCard, head: Rect, right: f32) -> f32 {
        let label = p.job.as_ref().map_or("Job", |j| j.label.as_str());
        let w = self
            .key_room(None, label)
            .min(head.w * if p.job.is_some() { 0.4 } else { 0.25 });
        let r = Rect::new(right - w, head.y, w, head.h);
        let look = if p.job.is_some() {
            Look::Lit
        } else {
            Look::Plain
        };
        let click = flat::key(&mut self.ui, &format!("job {}", p.number), r, label, look);
        if self.ui.ctx.over_quiet(&r) {
            let says = if p.job.is_some() {
                "Click to change it."
            } else {
                "Give this pack a job: what RynthAi would salvage, sell, or give your mule goes here."
            };
            let title = p
                .job
                .as_ref()
                .map_or("This pack's job", |j| j.label.as_str());
            self.ui.tip(title, &[says]);
        }
        if click {
            self.s.mule = p.job.as_ref().map(|j| j.mule.clone()).unwrap_or_default();
            self.s.show(Sheet::Job(p.id));
        }
        r.x - self.u(6.0)
    }

    /// The fold key and "34 / 102" at the right of `head`; their left end.
    fn fold_and_count(
        &mut self,
        head: Rect,
        pack: u32,
        folded: bool,
        (held, capacity): (usize, usize),
    ) -> f32 {
        let t = self.ui.t;
        let side = self.u(flat::CHIP);
        let r = Rect::new(head.right() - side, head.y, side, head.h);
        let (g, tip) = match (folded, pack) {
            (true, 0) => (Glyph::CaretRight, "Show the main pack's slots"),
            (false, 0) => (Glyph::CaretDown, "Fold the main pack down to its name"),
            (true, _) => (Glyph::CaretRight, "Show this pack's slots"),
            (false, _) => (
                Glyph::CaretDown,
                "Fold this pack down to its name and rules",
            ),
        };
        if flat::chip(&mut self.ui, &format!("fold {pack}"), r, g, tip, false) {
            self.ask(ScreenAsk::Fold {
                pack,
                folded: !folded,
            });
        }
        let count = Rect::new(head.x, head.y, r.x - self.u(3.0) - head.x, head.h);
        let says = format!("{held}/{capacity}");
        let w = self.words_right(count, Face::Dash10, t.dim, &says);
        count.right() - w - self.u(6.0)
    }

    /// How full a pack is: amber when nearly full, red-gold when full.
    fn meter(&mut self, x: f32, y: &mut f32, w: f32, held: usize, capacity: usize) {
        let t = self.ui.t;
        let h = self.u(3.0).round().max(2.0);
        flat::fill(&mut self.ui, Rect::new(x, *y, w, h), 1.5, t.inset);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a pack's slots.
        let full = (held as f32 / capacity.max(1) as f32).min(1.0);
        let color = if full > 0.85 { Self::amber() } else { t.accent };
        if held > 0 {
            flat::fill(
                &mut self.ui,
                Rect::new(x, *y, (w * full).max(h), h),
                1.5,
                color,
            );
        }
        *y += h + self.u(5.0);
    }

    /// How many slots stand in a row across `w`.
    fn columns(&self, w: f32, least: usize, most: usize) -> usize {
        self.fitting(w, SLOT, self.u(SLOT_GAP)).clamp(least, most)
    }

    fn slots_height(&self, slots: usize, columns: usize) -> f32 {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a pack's rows.
        let rows = slots.div_ceil(columns.max(1)) as f32;
        (rows * self.u(SLOT + SLOT_GAP) - self.u(SLOT_GAP)).max(0.0)
    }

    /// `slots` slots down from `y`: the pack's items, those coming to it, then empty ones.
    fn slots(
        &mut self,
        x: f32,
        y: f32,
        columns: usize,
        tiles: &[Tile],
        coming: &[(u32, String)],
        slots: usize,
    ) {
        let v = self.v;
        let t = self.ui.t;
        let (side, step) = (self.u(SLOT).round(), self.u(SLOT + SLOT_GAP));
        let clip = pyreal_ui_kit::draw::current_clip();
        for i in 0..slots {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a pack's slots.
            let (c, row) = ((i % columns) as f32, (i / columns) as f32);
            let r = Rect::new((x + c * step).round(), (y + row * step).round(), side, side);
            if clip.is_some_and(|c| c.intersect(&r).is_none()) {
                continue;
            }
            flat::fill(&mut self.ui, r, 3.0, t.inset);
            if let Some(tile) = tiles.get(i) {
                self.tile(tile, r);
            } else if let Some((id, says)) = coming.get(i - tiles.len()) {
                let class = v.tile(*id).map(|t| t.class);
                self.picture(*id, class, says, r.inset(self.u(2.0)), 0.35);
                flat::edge(&mut self.ui, r, 3.0, mix(t.line, t.accent, 0.6));
                if self.ui.ctx.over_quiet(&r) {
                    self.ui.tip(says, &[]);
                }
            }
        }
    }

    /// An item in its slot `r`: its picture, its stack and what a sort makes of it.
    fn tile(&mut self, tile: &Tile, r: Rect) {
        let t = self.ui.t;
        let hit = self.ui.hit(&format!("tile {}", tile.id), r, true);
        let query = self.s.find.trim();
        let lit = !query.is_empty() && found(tile, query);
        let dim = (!query.is_empty() && !lit) || self.in_hand == Some(tile.id);
        let strength = if dim { 0.25 } else { 1.0 };
        let inside = r.inset(self.u(1.0));
        self.picture(tile.id, Some(tile.class), &tile.name, inside, strength);
        let rim = if lit || hit.over {
            Some(t.accent)
        } else if tile.settling {
            Some(Self::amber())
        } else if tile.moving {
            Some(t.hi)
        } else {
            None
        };
        if let Some(rim) = rim {
            flat::edge(&mut self.ui, r, 3.0, rim);
        }
        if lit {
            flat::edge(&mut self.ui, r.inset(1.0), 3.0, t.accent);
        }
        if tile.stack > 1 {
            let count = short_count(tile.stack);
            let style = self
                .ui
                .style(
                    Face::Dash9,
                    Theme::a(WHITE, if dim { 0.4 } else { 1.0 }),
                    0.0,
                )
                .edge(0xFF00_0000)
                .as_is(true);
            let w = self.ui.measure(&style, &count);
            let h = self.u(11.0);
            self.ui.text(
                style,
                r.right() - w - self.u(2.0),
                r.bottom() - h,
                h,
                &count,
            );
        }
        let badge = self.u(11.0).round();
        if tile.held.is_some() {
            self.badge(Rect::new(r.x, r.y, badge, badge), Glyph::Lock);
        }
        if tile.outgoing || tile.moving {
            self.badge(
                Rect::new(r.right() - badge, r.y, badge, badge),
                Glyph::ArrowRight,
            );
        }
        if hit.over && self.in_hand.is_none() {
            self.tile_tip(tile);
        }
        if hit.click {
            self.s.pressed = Some(tile.id);
            self.s.dragging = false;
            self.out.lift = Some(tile.id);
        }
    }

    fn badge(&mut self, r: Rect, g: Glyph) {
        let t = self.ui.t;
        flat::fill(&mut self.ui, r, 3.0, t.bg | 0xFF00_0000);
        flat::icon(&mut self.ui, g, r, 8.0, t.accent);
    }

    fn tile_tip(&mut self, tile: &Tile) {
        let title = if tile.stack > 1 {
            format!("{} ({})", tile.name, tile.stack)
        } else {
            tile.name.to_string()
        };
        let state = match &tile.held {
            Some(why) => format!("Left alone: {why}."),
            None if tile.settling => "New: it settles before it moves.".to_owned(),
            None if tile.outgoing => "A sort would move it.".to_owned(),
            None => String::new(),
        };
        let more = "Click for more. Drag it onto a pack to send it there.";
        if state.is_empty() {
            self.ui.tip(&title, &[more]);
        } else {
            self.ui.tip(&title, &[&state, more]);
        }
    }

    /// The item in hand is over pack `p`: what letting go does, and doing it.
    fn dropped_on(&mut self, p: &PackCard) {
        let Some(item) = self.in_hand else {
            return;
        };
        let says = match self.v.tile(item) {
            None => "That isn't a loose item in your packs.",
            Some(t) if t.pack == p.number => "It is in that pack already.",
            Some(_) => {
                if !self.ui.ctx.input.down[0] {
                    self.s.show(Sheet::Drop { item, pack: p.id });
                }
                return;
            }
        };
        self.ui.tip(says, &[]);
    }
}
