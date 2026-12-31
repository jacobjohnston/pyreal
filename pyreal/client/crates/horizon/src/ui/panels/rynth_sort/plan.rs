//! What stands round the packs: the header with Auto-sort and the keys, what went wrong, what a
//! sort would move next, what is left alone, the rules of packs not carried and what happened.

use pyreal_automation::rynth_sort::plan::Scope;
use pyreal_automation::rynth_sort::screen::{Row, ScreenAsk, Tone, AUTO_TIP};
use pyreal_rynthai_panel::flat::{self, Look, CONTROL_H};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::{accent, mix};
use pyreal_rynthai_panel::ui::Face;

use super::pen::{ChipAct, Pen, CHIP_H, GAP, LINE, PAD};
use super::{Sheet, FIND};
use crate::draw::Rect;

const SORT_TIP: &str = "Sort all packs once, now: items go to their packs, stacks are joined and packs put in order. It doesn't wait for new items to settle; items you used lately are still left alone. Also: /rsort now";
const CLEAN_TIP: &str =
    "Sort now, and side-pack items no rule wants go back to the main pack. Also: /rsort clean";
const BACK_TIP: &str = "Put back what the last sort moved. Also: /rsort back";
const FIND_TIP: &str = "Type part of an item's name: matching items light up, the rest dim.";
const LAYOUTS_TIP: &str = "Starter layouts: a kind of item for each pack, fitted to the packs you carry. You see what would move first.";
const HELD_HINT: &str = "You used these lately, so they stay where you put them.";
const ORPHANS_HINT: &str =
    "Their items stay where they are. Remove them, or send their kinds to a pack you carry.";

/// Find an item's narrowest box.
const FIND_W: f32 = 130.0;
/// A row of the plan.
const ROW: f32 = 28.0;

impl Pen<'_, '_, '_, '_> {
    /// Auto-sort's switch and state, then the keys, on more rows when the window is narrow.
    pub fn header(&mut self, body: Rect, y: &mut f32) {
        let v = self.v;
        let gap = self.u(GAP);
        let h = self.u(CONTROL_H);
        // The keys' room, with Find an item's, tells whether the state stands beside them.
        let back = v.put_back > 0 && !v.busy;
        let mut keys = self.key_room(None, "Sort now")
            + self.key_room(None, "Clean")
            + self.key_room(Some(Glyph::SquaresFour), "Layouts")
            + h
            + self.u(FIND_W)
            + 4.0 * gap;
        if back {
            keys += self.key_room(Some(Glyph::Undo), "Put back") + gap;
        }
        let beside = body.w - keys - gap >= self.u(300.0);
        let state = if beside { body.w - keys - gap } else { body.w };
        self.status(Rect::new(body.x, *y, state, h));
        let mut x = if beside {
            body.x + state + gap
        } else {
            *y += h + gap;
            body.x
        };
        let sort = if v.busy {
            Look::Off("A sort is running.")
        } else {
            Look::Lit
        };
        if self.key_at("sort now", (&mut x, *y), None, "Sort now", sort, SORT_TIP) {
            self.ask(ScreenAsk::Sort(Scope::All));
        }
        let clean = if v.busy { sort } else { Look::Plain };
        if self.key_at("clean", (&mut x, *y), None, "Clean", clean, CLEAN_TIP) {
            self.ask(ScreenAsk::Sort(Scope::Clean));
        }
        let undo = Some(Glyph::Undo);
        if back
            && self.key_at(
                "put back",
                (&mut x, *y),
                undo,
                "Put back",
                Look::Plain,
                BACK_TIP,
            )
        {
            self.ask(ScreenAsk::Sort(Scope::PutBack));
        }
        // Find an item takes what is left, on a row of its own when that is too little.
        let tail = self.key_room(Some(Glyph::SquaresFour), "Layouts") + h + 2.0 * gap;
        let mut room = body.right() - x - tail;
        if room < self.u(90.0) {
            *y += h + gap;
            x = body.x;
            room = body.w - tail;
        }
        let find = Rect::new(x, *y, room, h);
        flat::entry(
            &mut self.ui,
            "find",
            find,
            &mut self.s.find,
            self.focus,
            FIND,
            flat::Entry::filter("Find an item"),
        );
        if self.ui.ctx.over_quiet(&find) {
            self.ui.tip("Find an item", &[FIND_TIP]);
        }
        x = find.right() + gap;
        let g = Some(Glyph::SquaresFour);
        if self.key_at(
            "layouts",
            (&mut x, *y),
            g,
            "Layouts",
            Look::Plain,
            LAYOUTS_TIP,
        ) {
            self.s.previewed = None;
            self.s.show(Sheet::Layouts);
        }
        let gear = Rect::new(x, *y, h, h);
        if crate::ui::panels::rynth_settings::gear(&mut self.ui, gear) {
            self.out.settings = true;
        }
        *y += h + self.u(GAP + 2.0);
    }

    /// Auto-sort's switch, its state and what it is doing, across `r`.
    fn status(&mut self, r: Rect) {
        let v = self.v;
        let t = self.ui.t;
        let auto = v.settings.auto;
        let w = self.key_room(None, "Auto-sort");
        let key = Rect::new(r.x, r.y, w, r.h);
        let look = if auto { Look::Lit } else { Look::Plain };
        if flat::key(&mut self.ui, "auto-sort", key, "Auto-sort", look) {
            self.ask(ScreenAsk::Auto(!auto));
        }
        let color = match v.status.tone {
            Tone::Off => t.dim,
            Tone::Moving => t.accent,
            Tone::Waiting => Self::amber(),
            Tone::Tidy => accent::GREEN,
        };
        let style = self.ui.style(Face::NarrowBold11, color, 0.0);
        let pw = self.ui.measure(&style, v.status.pill) + self.u(14.0);
        let ph = self.u(CHIP_H).round();
        let pill = Rect::new(
            key.right() + self.u(GAP),
            r.y + (r.h - ph) / 2.0,
            pw.ceil(),
            ph,
        );
        flat::fill(&mut self.ui, pill, 9.0, mix(t.bg, color, 0.16));
        flat::edge(&mut self.ui, pill, 9.0, mix(t.bg, color, 0.55));
        self.ui
            .text(style, pill.x + self.u(7.0), r.y, r.h, v.status.pill);
        let x = pill.right() + self.u(GAP + 2.0);
        let line = Rect::new(x, r.y, (r.right() - x).max(0.0), r.h);
        self.words(line, Face::Narrow11, t.text, &v.status.text);
        if self.ui.ctx.over_quiet(&r) {
            let title = if auto {
                "Auto-sort is on"
            } else {
                "Auto-sort is off"
            };
            self.ui.tip(title, &[AUTO_TIP]);
        }
    }

    /// The items no pack had room for, then the other warnings.
    pub fn strips(&mut self, body: Rect, y: &mut f32) {
        let v = self.v;
        let t = self.ui.t;
        for line in v.no_fit.iter().chain(&v.warnings) {
            let (ix, w) = (body.x + self.u(24.0), body.w - self.u(32.0));
            let style = self.ui.style(Face::Narrow11, t.text, 0.0);
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
            let lines = self.ui.p.wrap(&style, line, w).len() as f32;
            let h = lines * self.u(LINE) + self.u(8.0);
            let r = Rect::new(body.x, *y, body.w, h);
            flat::fill(&mut self.ui, r, 4.0, mix(t.bg, Self::amber(), 0.14));
            flat::edge(&mut self.ui, r, 4.0, mix(t.bg, Self::amber(), 0.6));
            let mark = Rect::new(body.x + self.u(4.0), *y, self.u(16.0), h);
            flat::icon(&mut self.ui, Glyph::Warning, mark, 12.0, Self::amber());
            let mut at = *y + self.u(4.0);
            self.para(ix, &mut at, w, Face::Narrow11, t.text, line);
            *y += h + self.u(4.0);
        }
    }

    /// Next moves, Left alone, the rules of packs not carried and Activity; where they end.
    pub fn plan(&mut self, x: f32, y: f32, w: f32) -> f32 {
        let v = self.v;
        let t = self.ui.t;
        let mut at = y + self.u(2.0);
        self.heading(x, &mut at, w, "Next moves", v.moves_count);
        if v.moves.is_empty() && v.order_hint.is_empty() {
            let r = Rect::new(x, at, self.u(16.0), self.u(LINE));
            flat::icon(&mut self.ui, Glyph::Check, r, 12.0, accent::GREEN);
            let says = "All items are in their packs.";
            let ix = r.right() + self.u(4.0);
            self.para(ix, &mut at, w - (ix - x), Face::Narrow11, t.dim, says);
        }
        for (i, row) in v.moves.iter().enumerate() {
            self.row(&format!("move {i}"), x, &mut at, w, row, true);
        }
        if v.moves_count > v.moves.len() {
            let more = format!("... and {} more", v.moves_count - v.moves.len());
            self.para(x, &mut at, w, Face::Narrow10, t.dim, &more);
        }
        at += self.u(3.0);
        for says in [v.order_hint.as_str(), v.moves_hint] {
            if !says.is_empty() {
                self.para(x, &mut at, w, Face::Narrow10, t.dim, says);
            }
        }
        if !v.held.is_empty() {
            at += self.u(PAD);
            self.heading(x, &mut at, w, "Left alone", v.held.len());
            self.para(x, &mut at, w, Face::Narrow10, t.dim, HELD_HINT);
            at += self.u(2.0);
            for row in &v.held {
                self.held_row(x, &mut at, w, row);
            }
        }
        if !v.orphans.is_empty() {
            at += self.u(PAD);
            let title = "Rules for packs you don't carry";
            self.heading(x, &mut at, w, title, v.orphans.len());
            self.para(x, &mut at, w, Face::Narrow10, t.dim, ORPHANS_HINT);
            at += self.u(2.0);
            let mut cx = x;
            if let Some((i, act)) = self.chips("orphan", (&mut cx, &mut at), w, &v.orphans) {
                let c = &v.orphans[i];
                self.ask(match act {
                    ChipAct::Remove => ScreenAsk::RemoveChip {
                        rule: c.rule,
                        entry: c.entry.clone(),
                    },
                    ChipAct::TurnOn => ScreenAsk::TurnOn(c.rule),
                });
            }
            at += self.u(CHIP_H);
        }
        at += self.u(PAD);
        self.heading(x, &mut at, w, "Activity", 0);
        if v.feed.is_empty() {
            let says = "Nothing has happened yet.";
            self.para(x, &mut at, w, Face::Narrow10, t.dim, says);
        }
        for row in &v.feed {
            let r = Rect::new(x, at, w, self.u(LINE + 1.0));
            let right = self.words_right(r, Face::Dash9, t.faint, &row.right) + self.u(6.0);
            let line = Rect::new(x, at, w - right, r.h);
            self.words(line, Face::Narrow10, t.text, &row.text);
            at += r.h;
        }
        at
    }

    fn heading(&mut self, x: f32, y: &mut f32, w: f32, title: &str, count: usize) {
        let t = self.ui.t;
        let r = Rect::new(x, *y, w, self.u(18.0));
        let tw = self.words(r, Face::NarrowBold13, t.text, title);
        if count > 0 {
            let at = Rect::new(x + tw + self.u(6.0), *y, w, r.h);
            self.words(at, Face::Dash10, t.dim, &count.to_string());
        }
        *y += r.h;
        flat::hairline(&mut self.ui, x, *y, w, t.line);
        *y += self.u(4.0);
    }

    /// A row with an item's picture, its name over what is said of it, and where it goes.
    fn row(&mut self, name: &str, x: f32, y: &mut f32, w: f32, row: &Row, goes: bool) -> Rect {
        let t = self.ui.t;
        let h = self.u(ROW);
        let r = Rect::new(x, *y, w, h);
        *y += h;
        let hit = self.ui.hit(name, r, true);
        if hit.over {
            flat::fill(&mut self.ui, r, 3.0, mix(t.bg, t.key, 0.6));
        }
        let side = self.u(22.0).round();
        let icon = Rect::new(
            x + self.u(2.0),
            (r.y + (h - side) / 2.0).round(),
            side,
            side,
        );
        let class = self.v.tile(row.item).map(|t| t.class);
        self.picture(row.item, class, &row.text, icon, 1.0);
        let ix = icon.right() + self.u(6.0);
        let mut right = r.right() - self.u(2.0);
        if goes && !row.right.is_empty() {
            let most = (w * 0.38).max(self.u(40.0));
            let at = Rect::new(right - most, r.y, most, h);
            let style = self.ui.style(Face::Narrow10, t.accent, 0.0);
            let rw = self.ui.measure(&style, &row.right).min(most);
            self.words_right(at, Face::Narrow10, t.accent, &row.right);
            let arrow = Rect::new(right - rw - self.u(14.0), r.y, self.u(12.0), h);
            flat::icon(&mut self.ui, Glyph::ArrowRight, arrow, 10.0, t.dim);
            right = arrow.x - self.u(4.0);
        }
        let half = self.u(13.0);
        let tw = (right - ix).max(0.0);
        let top = r.y + (h - 2.0 * half) / 2.0;
        self.words(
            Rect::new(ix, top, tw, half),
            Face::Narrow11,
            t.text,
            &row.text,
        );
        let under = Rect::new(ix, top + half, tw, half);
        self.words(under, Face::Narrow9, t.dim, &row.sub);
        if hit.over && !row.tip.is_empty() {
            self.ui.tip(&row.text, &[&row.tip]);
        }
        if hit.click && self.v.tile(row.item).is_some() {
            self.s.show(Sheet::Item(row.item));
        }
        r
    }

    /// An item left alone, with Sort it at its right.
    fn held_row(&mut self, x: f32, y: &mut f32, w: f32, row: &Row) {
        let kw = self.key_room(None, "Sort it");
        let key = Rect::new(
            x + w - kw,
            *y + self.u((ROW - 18.0) / 2.0),
            kw,
            self.u(18.0),
        );
        let name = format!("held {}", row.item);
        let r = self.row(&name, x, y, w - kw - self.u(GAP), row, false);
        debug_assert!(r.right() <= key.x);
        let tip = "Sort it\nStop leaving it alone: the next sort moves it like any other item.";
        let id = format!("sort it {}", row.item);
        if flat::key_tip(&mut self.ui, &id, key, "Sort it", Look::Plain, tip) {
            self.ask(ScreenAsk::Release {
                item: row.item,
                say: true,
            });
        }
    }

    /// What the last change did, with Undo, along the bottom of `body`.
    pub fn toast(&mut self, body: Rect) {
        let Some(toast) = self.v.toast.clone() else {
            self.s.toast_rect = None;
            return;
        };
        self.ui.flush_text();
        let t = self.ui.t;
        let h = self.u(28.0);
        let style = self.ui.style(Face::Narrow11, t.text, 0.0);
        let undo = if toast.undo {
            self.key_room(None, "Undo") + self.u(GAP)
        } else {
            0.0
        };
        let side = self.u(18.0);
        let extra = undo + side + self.u(3.0 * PAD);
        let w = (self.ui.measure(&style, &toast.text) + extra).min(body.w - self.u(2.0 * PAD));
        let r = Rect::new(
            (body.x + (body.w - w) / 2.0).round(),
            (body.bottom() - h - self.u(PAD)).round(),
            w.ceil(),
            h,
        );
        self.s.toast_rect = Some(r);
        flat::popup(&mut self.ui, r);
        flat::edge(&mut self.ui, r, 4.0, mix(t.line, t.accent, 0.6));
        let ix = r.x + self.u(PAD);
        let line = Rect::new(ix, r.y, w - extra + self.u(2.0), h);
        self.words(line, Face::Narrow11, t.text, &toast.text);
        let x = Rect::new(
            r.right() - side - self.u(6.0),
            r.y + (h - side) / 2.0,
            side,
            side,
        );
        if toast.undo {
            let kw = undo - self.u(GAP);
            let key = Rect::new(
                x.x - kw - self.u(GAP),
                r.y + self.u(4.0),
                kw,
                h - self.u(8.0),
            );
            let tip = "Undo\nPut the rules back as they were before this change. Nothing moves.";
            if flat::key_tip(&mut self.ui, "undo", key, "Undo", Look::Lit, tip) {
                self.ask(ScreenAsk::Undo);
            }
        }
        if flat::chip(&mut self.ui, "dismiss", x, Glyph::X, "Close", false) {
            self.ask(ScreenAsk::DismissToast);
        }
    }
}
