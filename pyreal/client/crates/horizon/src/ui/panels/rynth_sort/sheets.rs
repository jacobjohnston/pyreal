//! What opens over the packs, one at a time: an item, an item let go over a pack, a pack's job,
//! another rule for a pack, the starter layouts and the handy list.

use pyreal_automation::rynth_sort::edits::Entry;
use pyreal_automation::rynth_sort::jobs::JobKind;
use pyreal_automation::rynth_sort::kinds::{self, Class};
use pyreal_automation::rynth_sort::screen::{Has, KindChoice, LayoutCard, ScreenAsk};
use pyreal_automation::rynth_sort::selected::entry_for;
use pyreal_rynthai_panel::flat::{self, Look, CONTROL_H};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::mix;
use pyreal_rynthai_panel::ui::Face;

use super::pen::{ChipAct, Pen, CHIP_H, GAP, LINE, PAD};
use super::{Sheet, HANDY_NAME, MULE, RULE_NAME};
use crate::draw::Rect;

const JOB_HINT: &str = "A job fills the pack with what another tool picks, besides its own rules. A name rule still comes first; a job comes before a kind. Nothing moves until you sort.";
const JOBS: [(JobKind, Glyph, &str); 3] = [
    (
        JobKind::Salvage,
        Glyph::Flask,
        "Items RynthAi's loot profile marks Salvage.",
    ),
    (
        JobKind::Sell,
        Glyph::Coins,
        "Items RynthAi's AutoVendor would sell (its default.utl). With AutoVendor set to sell from the main pack only, it won't sell them from here.",
    ),
    (
        JobKind::Mule,
        Glyph::User,
        "Items set aside for your mule: what RynthAi's AutoTrade would give it (its <mule>.utl, else default.utl).",
    ),
];
const NAME_RULE: &str =
    "A rule by name. A name beats a kind, so these go here even if their kind goes elsewhere.";
const LAYOUTS_HINT: &str = "Each kind goes to the pack that already holds most of it, so the fewest items move. Nothing moves until you sort.";
const HANDY_HELP: &str = "The things you reach for sit in the main pack's first slots. Items you are using stay where you put them. A kind a pack's rule names goes to that pack instead.";
const HANDY_OFF: &str = "These items move once you turn on Keep Handy Items at the Front, on the Item Order tab of RynthSuite Settings.";

/// The sheets' width at most.
const WIDTH: f32 = 440.0;

impl Pen<'_, '_, '_, '_> {
    /// The open sheet, in the middle of `body`.
    pub fn sheet(&mut self, body: Rect) {
        let Some(open) = self.s.sheet else {
            return;
        };
        self.ui.flush_text();
        // Nothing under the sheet shows a tooltip.
        self.ui.clear_tip();
        let pad = self.u(PAD + 2.0);
        let head = self.u(26.0);
        let w = self.u(WIDTH).min(body.w - self.u(12.0)).round();
        let Some(tall) = self.s.sheet_height else {
            // Its first frame only measures it, out of sight.
            self.ui
                .p
                .list
                .push_clip(Rect::new(body.x, body.y, 0.0, 0.0));
            let y = self.sheet_body(open, body.x, body.y, w - 2.0 * pad);
            self.ui.flush_text();
            self.ui.p.list.pop_clip();
            self.s.sheet_height = Some(y - body.y);
            return;
        };
        self.ui.p.fill_as_is(body, 0x8C00_0000);
        let h = (tall + head + 2.0 * pad).min(body.h - self.u(8.0)).round();
        let r = Rect::new(
            (body.x + (body.w - w) / 2.0).round(),
            (body.y + (body.h - h) / 2.0).round(),
            w,
            h,
        );
        self.s.sheet_rect = Some(r);
        // A press beside the sheet closes it and presses nothing else.
        let input = &mut *self.ui.ctx.input;
        if input.pressed[0] && input.hover(&body) && !input.hover(&r) {
            input.pressed[0] = false;
            input.captured = true;
            self.s.sheet = None;
            return;
        }
        let t = self.ui.t;
        self.ui.ctx.over_quiet(&r);
        flat::fill(&mut self.ui, r, 6.0, t.bg | 0xFF00_0000);
        flat::edge(&mut self.ui, r, 6.0, mix(t.line, t.accent, 0.5));
        let title = self.sheet_title(open);
        let side = self.u(18.0);
        let x = Rect::new(
            r.right() - side - self.u(6.0),
            r.y + (head - side) / 2.0,
            side,
            side,
        );
        let line = Rect::new(r.x + pad, r.y, x.x - r.x - 2.0 * pad, head);
        self.words(line, Face::NarrowBold13, t.text, &title);
        flat::hairline(&mut self.ui, r.x + 1.0, r.y + head, r.w - 2.0, t.line);
        if flat::chip(&mut self.ui, "close sheet", x, Glyph::X, "Close", false) {
            self.s.sheet = None;
            return;
        }
        let area = Rect::new(
            r.x + pad,
            r.y + head + pad,
            r.w - 2.0 * pad,
            r.h - head - 2.0 * pad,
        );
        let mut offset = self.s.sheet_scroll;
        let bar = flat::scroll(&mut self.ui, "sheet scroll", area, tall, &mut offset);
        self.s.sheet_scroll = offset;
        self.ui.flush_text();
        self.ui.p.list.push_clip(Rect::new(
            area.x - self.u(2.0),
            area.y,
            area.w + self.u(4.0),
            area.h,
        ));
        let y = self.sheet_body(open, area.x, area.y - offset, area.w - bar);
        self.ui.flush_text();
        self.ui.p.list.pop_clip();
        // Another sheet may have opened from this one, to be measured on its own.
        if self.s.sheet == Some(open) {
            self.s.sheet_height = Some(y - (area.y - offset));
        }
    }

    fn sheet_title(&self, open: Sheet) -> String {
        let pack = |id| self.v.packs.iter().find(|p| p.id == id);
        let label = |id| pack(id).map_or("your pack", |p| p.label.as_str());
        let name = |id| self.v.tile(id).map_or("Item", |t| &*t.name);
        match open {
            Sheet::Item(id) => name(id).to_owned(),
            Sheet::Drop { item, pack } => format!("Send {} to {}", name(item), label(pack)),
            Sheet::Job(id) => format!("A job for {}", label(id)),
            Sheet::Rule(id) => format!("What goes to {}?", label(id)),
            Sheet::Layouts => "Start from a layout".to_owned(),
            Sheet::Handy => "Handy items".to_owned(),
        }
    }

    /// What is in the sheet, down from `y`; where it ends.
    fn sheet_body(&mut self, open: Sheet, x: f32, y: f32, w: f32) -> f32 {
        match open {
            Sheet::Item(id) => self.item_sheet(id, x, y, w),
            Sheet::Drop { item, pack } => self.drop_sheet(item, pack, x, y, w),
            Sheet::Job(id) => self.job_sheet(id, x, y, w),
            Sheet::Rule(id) => self.rule_sheet(id, x, y, w),
            Sheet::Layouts => self.layouts_sheet(x, y, w),
            Sheet::Handy => self.handy_sheet(x, y, w),
        }
    }

    /// Asks `asks` and closes the sheet.
    fn done(&mut self, asks: impl IntoIterator<Item = ScreenAsk>) {
        self.out.asks.extend(asks);
        self.s.sheet = None;
    }

    fn gone(&mut self, x: f32, mut y: f32, w: f32, says: &str) -> f32 {
        let dim = self.ui.t.dim;
        self.para(x, &mut y, w, Face::Narrow11, dim, says);
        y
    }

    /// An item: what it is, why it is where it is, and where it can go.
    fn item_sheet(&mut self, id: u32, x: f32, y: f32, w: f32) -> f32 {
        let v = self.v;
        let Some(tile) = v.tile(id) else {
            return self.gone(x, y, w, "That item isn't in your packs now.");
        };
        let t = self.ui.t;
        let mut at = y;
        let big = self.u(40.0).round();
        let r = Rect::new(x.round(), at.round(), big, big);
        flat::fill(&mut self.ui, r, 4.0, t.inset);
        self.picture(id, Some(tile.class), &tile.name, r.inset(self.u(2.0)), 1.0);
        let ix = r.right() + self.u(10.0);
        let line = self.u(17.0);
        let top = at + (big - 2.0 * line) / 2.0;
        let name = if tile.stack > 1 {
            format!("{} \u{d7}{}", tile.name, tile.stack)
        } else {
            tile.name.to_string()
        };
        let tw = x + w - ix;
        self.words(
            Rect::new(ix, top, tw, line),
            Face::NarrowBold13,
            t.text,
            &name,
        );
        let place = format!("{} in {}", kinds::chip(tile.class), v.pack_name(tile.pack));
        self.words(
            Rect::new(ix, top + line, tw, line),
            Face::Narrow10,
            t.dim,
            &place,
        );
        at += big + self.u(PAD);
        self.run_on(x, &mut at, w, &v.why(tile));
        if let Some(why) = &tile.held {
            let says = format!("Left alone: {why}.");
            self.para(x, &mut at, w, Face::Narrow11, Self::amber(), &says);
        } else if tile.settling {
            let says = "New: it settles before it moves.";
            self.para(x, &mut at, w, Face::Narrow11, Self::amber(), says);
        }
        at += self.u(GAP);
        at = flat::section(&mut self.ui, x, at, w, "Send to");
        if v.packs.is_empty() {
            self.para(
                x,
                &mut at,
                w,
                Face::Narrow11,
                t.dim,
                "You carry no side packs.",
            );
        } else {
            let gap = self.u(4.0);
            let (h, across) = (self.u(CONTROL_H), 3.0);
            let kw = ((w - (across - 1.0) * gap) / across).floor();
            let mut kx = x;
            for (i, p) in v.packs.iter().enumerate() {
                if i > 0 && i % 3 == 0 {
                    kx = x;
                    at += h + gap;
                }
                let here = tile.pack == p.number;
                let look = if here {
                    Look::Off("It is in this pack.")
                } else {
                    Look::Plain
                };
                let r = Rect::new(kx, at, kw, h);
                let label = format!("{}. {}", p.number, p.name);
                if flat::key(
                    &mut self.ui,
                    &format!("send to {}", p.number),
                    r,
                    &label,
                    look,
                ) {
                    self.done([ScreenAsk::MoveOnce {
                        pack: p.number,
                        item: id,
                    }]);
                }
                if !here && self.ui.ctx.over_quiet(&r) {
                    self.ui.tip(&p.label, &[&p.tip]);
                }
                kx += kw + gap;
            }
            at += h;
        }
        at += self.u(PAD + 2.0);
        let mut kx = x;
        let hold = v.settings.hold_mins;
        if tile.held.is_some() {
            let tip = "Stop leaving it alone: the next sort moves it like any other item.";
            let label = "Let RynthSort move it";
            if self.key_at("release", (&mut kx, at), None, label, Look::Plain, tip) {
                self.done([ScreenAsk::Release {
                    item: id,
                    say: true,
                }]);
            }
        } else {
            let label = if hold > 0 {
                format!("Leave it alone for {hold} min")
            } else {
                "Leave it alone (off)".to_owned()
            };
            let look = if hold > 0 {
                Look::Plain
            } else {
                Look::Off("Leaving items alone is off: turn it on in RynthSuite Settings, on the Sorting tab.")
            };
            let tip =
                "No sort moves it until the time is up. Leave Items I Use Alone For, on the Sorting tab of RynthSuite Settings, sets how long.";
            if self.key_at("hold", (&mut kx, at), Some(Glyph::Lock), &label, look, tip) {
                self.done([ScreenAsk::Hold(id)]);
            }
        }
        let h = self.u(CONTROL_H) + self.u(4.0);
        if tile.pack != 0 {
            let label = "Back to the main pack";
            if kx + self.key_room(None, label) > x + w {
                kx = x;
                at += h;
            }
            let tip = "It goes to the main pack now and is left alone for a while, so a sort doesn't send it back.";
            if self.key_at("to main", (&mut kx, at), None, label, Look::Plain, tip) {
                self.done([ScreenAsk::MoveOnce { pack: 0, item: id }]);
            }
        }
        let label = "Select in game";
        if kx + self.key_room(None, label) > x + w {
            kx = x;
            at += h;
        }
        let tip = "Selects it in the game, as clicking it in your inventory would. Nothing moves.";
        if self.key_at("select", (&mut kx, at), None, label, Look::Plain, tip) {
            self.out.select = Some(id);
        }
        at + self.u(CONTROL_H)
    }

    /// A large choice across `w`: a mark, what it does and a line on it; `true` when clicked.
    #[allow(clippy::too_many_arguments)]
    fn choice(
        &mut self,
        name: &str,
        x: f32,
        y: &mut f32,
        w: f32,
        mark: Result<u32, Glyph>,
        (title, says): (&str, &str),
        lit: bool,
    ) -> bool {
        let t = self.ui.t;
        let pad = self.u(PAD);
        let side = self.u(28.0).round();
        let ix = x + pad + side + pad;
        let tw = x + w - pad - ix;
        let style = self.ui.style(Face::Narrow10, t.dim, 0.0);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
        let lines = self.ui.p.wrap(&style, says, tw).len() as f32;
        let text = self.u(17.0) + lines * self.u(LINE);
        let h = (text.max(side) + 2.0 * self.u(6.0)).round();
        let r = Rect::new(x, *y, w, h);
        let hit = self.ui.hit(name, r, true);
        let ground = if hit.over || lit {
            mix(t.bg, t.accent, 0.14)
        } else {
            t.key
        };
        flat::fill(&mut self.ui, r, 5.0, ground);
        flat::edge(
            &mut self.ui,
            r,
            5.0,
            if hit.over || lit { t.accent } else { t.line },
        );
        let icon = Rect::new(
            (x + pad).round(),
            (r.y + (h - side) / 2.0).round(),
            side,
            side,
        );
        match mark {
            Ok(item) => {
                let tile = self.v.tile(item);
                let class = tile.map(|t| t.class);
                self.picture(item, class, tile.map_or("", |t| &t.name), icon, 1.0);
            }
            Err(g) => flat::icon(&mut self.ui, g, icon, 18.0, t.accent),
        }
        let mut at = r.y + (h - text) / 2.0;
        let line = self.u(17.0);
        self.words(
            Rect::new(ix, at, tw, line),
            Face::NarrowBold11,
            t.text,
            title,
        );
        at += line;
        self.para(ix, &mut at, tw, Face::Narrow10, t.dim, says);
        *y += h + self.u(GAP);
        hit.click
    }

    /// An item let go over a side pack: its kind, its name, or only this one.
    fn drop_sheet(&mut self, item: u32, pack: u32, x: f32, y: f32, w: f32) -> f32 {
        let v = self.v;
        let (Some(tile), Some(p)) = (v.tile(item), v.packs.iter().find(|p| p.id == pack)) else {
            return self.gone(x, y, w, "That item or pack isn't there now.");
        };
        let mut at = y;
        let n = p.number;
        let freed = ScreenAsk::Release { item, say: false };
        let kind = format!("All {}", kinds::chip(tile.class).to_lowercase());
        let says = format!(
            "A rule: all items of this kind you carry or loot go to {}. The kind leaves any other pack.",
            p.label
        );
        if self.choice("drop kind", x, &mut at, w, Ok(item), (&kind, &says), false) {
            self.done([
                freed.clone(),
                ScreenAsk::SendKind {
                    pack: n,
                    class: tile.class,
                    overflow: false,
                },
            ]);
        }
        let name = format!("Only \u{201c}{}\u{201d}", entry_for(&tile.name));
        let mark = Err(Glyph::TextAa);
        if self.choice("drop name", x, &mut at, w, mark, (&name, NAME_RULE), false) {
            self.done([freed, ScreenAsk::SendItem { pack: n, item }]);
        }
        let says = match v.settings.hold_mins {
            0 => "It goes there now. Leaving items alone is off in RynthSuite Settings, so a sort may move it back.".to_owned(),
            m => format!(
                "It goes there now and is left alone for {m} minute{}, so a sort won't pull it back.",
                if m == 1 { "" } else { "s" }
            ),
        };
        let words = ("Just move it, no rule", says.as_str());
        if self.choice(
            "drop once",
            x,
            &mut at,
            w,
            Err(Glyph::ArrowRight),
            words,
            false,
        ) {
            self.done([ScreenAsk::MoveOnce { pack: n, item }]);
        }
        at - self.u(GAP)
    }

    /// A side pack's job.
    fn job_sheet(&mut self, pack: u32, x: f32, y: f32, w: f32) -> f32 {
        let v = self.v;
        let Some(p) = v.packs.iter().find(|p| p.id == pack) else {
            return self.gone(x, y, w, "That pack isn't carried now.");
        };
        let t = self.ui.t;
        let mut at = y;
        self.para(x, &mut at, w, Face::Narrow10, t.dim, JOB_HINT);
        at += self.u(GAP);
        let now = p.job.as_ref().map(|j| j.kind);
        let mut entered = false;
        for (kind, g, says) in JOBS {
            let words = (kind.label(), says);
            let name = format!("job is {}", kind.label());
            if self.choice(&name, x, &mut at, w, Err(g), words, now == Some(kind)) {
                let mule = self.s.mule.trim().to_owned();
                self.done([ScreenAsk::SetJob {
                    pack: p.number,
                    kind: Some(kind),
                    mule: if kind == JobKind::Mule {
                        mule
                    } else {
                        String::new()
                    },
                }]);
            }
            if kind == JobKind::Mule {
                let r = Rect::new(x, at, w, self.u(CONTROL_H));
                entered = flat::entry(
                    &mut self.ui,
                    "mule name",
                    r,
                    &mut self.s.mule,
                    self.focus,
                    MULE,
                    flat::Entry {
                        hint: "The mule's name (optional)",
                        ..flat::Entry::words()
                    },
                );
                at += r.h + self.u(PAD);
            }
        }
        if entered {
            let mule = self.s.mule.trim().to_owned();
            self.done([ScreenAsk::SetJob {
                pack: p.number,
                kind: Some(JobKind::Mule),
                mule,
            }]);
        }
        if now.is_some() {
            let mut kx = x;
            let label = "No job: only its rules";
            let tip = "Take the job off. Items already in the pack stay; Clean sends back what no rule wants.";
            if self.key_at("no job", (&mut kx, at), None, label, Look::Plain, tip) {
                self.done([ScreenAsk::SetJob {
                    pack: p.number,
                    kind: None,
                    mule: String::new(),
                }]);
            }
            at += self.u(CONTROL_H);
        }
        at
    }

    /// Another rule for a side pack: a part of a name, the item selected, or a kind.
    fn rule_sheet(&mut self, pack: u32, x: f32, y: f32, w: f32) -> f32 {
        let v = self.v;
        let Some(p) = v.packs.iter().find(|p| p.id == pack) else {
            return self.gone(x, y, w, "That pack isn't carried now.");
        };
        let t = self.ui.t;
        let (n, h) = (p.number, self.u(CONTROL_H));
        let mut at = y;
        self.para(
            x,
            &mut at,
            w,
            Face::Narrow11,
            t.text,
            "Items whose name has:",
        );
        at += self.u(3.0);
        let keys = self.key_room(None, "Add") + self.key_room(None, "Also") + 2.0 * self.u(GAP);
        let r = Rect::new(x, at, w - keys, h);
        let entered = flat::entry(
            &mut self.ui,
            "rule name",
            r,
            &mut self.s.rule_name,
            self.focus,
            RULE_NAME,
            flat::Entry {
                hint: "Part of a name, like Pyreal or Scarab",
                ..flat::Entry::words()
            },
        );
        let text = self.s.rule_name.trim().to_owned();
        let look = if text.is_empty() {
            Look::Off("Type part of a name first.")
        } else {
            Look::Plain
        };
        let mut kx = r.right() + self.u(GAP);
        let tip = "Any item with this in its name goes here, whatever its kind (a name beats a kind). It leaves any other pack's rules.";
        let add = self.key_at("add name", (&mut kx, at), None, "Add", look, tip);
        let tip = "Keep the name with the pack that has it now; this pack takes those items when that one is full.";
        let also = self.key_at("also name", (&mut kx, at), None, "Also", look, tip);
        if !text.is_empty() && (add || also || entered) {
            self.done([ScreenAsk::SendName {
                pack: n,
                text,
                overflow: also,
            }]);
        }
        at += h + self.u(GAP);
        let label = "The item selected in the game (by name)";
        let tip = format!("Select an item in your inventory first: its name goes into this pack's rules, so items called that go here. Also: /rsort add {n}");
        let mut kx = x;
        if self.key_at(
            "add selected",
            (&mut kx, at),
            None,
            label,
            Look::Plain,
            &tip,
        ) {
            self.done([ScreenAsk::AddSelected(n)]);
        }
        at += h + self.u(PAD);
        self.para(
            x,
            &mut at,
            w,
            Face::Narrow11,
            t.text,
            "Or all items of a kind:",
        );
        at += self.u(3.0);
        for k in v.kinds.iter().filter(|k| k.has != Has::Pack(n)) {
            self.kind_row(k, n, x, &mut at, w);
        }
        at
    }

    /// A kind the picker offers, with the pack that has it now and Overflow.
    fn kind_row(&mut self, k: &KindChoice, pack: usize, x: f32, y: &mut f32, w: f32) {
        let t = self.ui.t;
        let r = Rect::new(x, *y, w, self.u(20.0));
        *y += r.h;
        let mut right = r.right() - self.u(4.0);
        let mut overflow = false;
        let whose = match k.has {
            Has::NoPack => String::new(),
            Has::Missing => "not carried".to_owned(),
            Has::Pack(at) => self.v.pack_name(at),
        };
        // Overflow stands on the row, so it takes its press first.
        let mut key = None;
        if !whose.is_empty() {
            let style = self.ui.style(Face::Narrow10, t.dim, 0.0);
            let ww = self.ui.measure(&style, &whose).min(w * 0.34).ceil();
            let at = Rect::new(right - ww, r.y, ww, r.h);
            right = at.x - self.u(8.0);
            if matches!(k.has, Has::Pack(_)) {
                let kw = self.key_room(None, "Overflow");
                let kr = Rect::new(right - kw, r.y + self.u(1.0), kw, r.h - self.u(2.0));
                right = kr.x - self.u(6.0);
                key = Some(kr);
            }
            self.words(at, Face::Narrow10, t.dim, &whose);
        }
        let row = Rect::new(r.x, r.y, right - r.x, r.h);
        let hit = self.ui.hit(&format!("kind {}", k.label), row, true);
        if hit.over {
            flat::fill(&mut self.ui, r, 3.0, t.key);
        }
        if let Some(kr) = key {
            let tip = format!(
                "Overflow\nKeep {} in {whose}; this pack takes them when {whose} is full.",
                k.label.to_lowercase()
            );
            let name = format!("overflow {}", k.label);
            overflow = flat::key_tip(&mut self.ui, &name, kr, "Overflow", Look::Plain, &tip);
        }
        self.dot(x + self.u(8.0), r.y + r.h / 2.0, k.class);
        let ix = x + self.u(18.0);
        let color = if hit.over {
            t.text
        } else {
            mix(t.dim, t.text, 0.6)
        };
        self.words(
            Rect::new(ix, r.y, (right - ix).max(0.0), r.h),
            Face::Narrow11,
            color,
            &k.label,
        );
        if hit.over {
            match k.has {
                Has::Pack(_) => self.ui.tip(&k.label, &["Its pack now; picking it here moves the kind to this pack (Undo puts it back)."]),
                Has::Missing => self.ui.tip(&k.label, &["Its rule names a pack you don't carry; picking it here sends the kind to this pack."]),
                Has::NoPack => {}
            }
        }
        if hit.click || overflow {
            self.done([ScreenAsk::SendKind {
                pack,
                class: k.class,
                overflow,
            }]);
        }
    }

    /// The starter layouts, and the one picked laid over the packs carried.
    fn layouts_sheet(&mut self, x: f32, y: f32, w: f32) -> f32 {
        let v = self.v;
        let t = self.ui.t;
        let mut at = y;
        self.para(x, &mut at, w, Face::Narrow10, t.dim, LAYOUTS_HINT);
        at += self.u(GAP);
        if v.packs.is_empty() {
            let says = "You carry no side packs, so a layout has nowhere to put things.";
            self.para(x, &mut at, w, Face::Narrow11, Self::amber(), says);
            return at;
        }
        if v.layouts.is_empty() {
            let says = "Fitting the layouts to your packs...";
            self.para(x, &mut at, w, Face::Narrow11, t.dim, says);
            return at;
        }
        let gap = self.u(GAP + 2.0);
        let across = if w >= self.u(360.0) { 2 } else { 1 };
        #[allow(clippy::cast_precision_loss)] // LINT-OK: one or two.
        let cw = ((w - gap * (across - 1) as f32) / across as f32).floor();
        for row in v.layouts.chunks(across) {
            let h = row
                .iter()
                .map(|c| self.layout_height(c, cw))
                .fold(0.0, f32::max);
            let mut cx = x;
            for c in row {
                self.layout_card(c, Rect::new(cx, at, cw, h));
                cx += cw + gap;
            }
            at += h + gap;
        }
        let Some(c) = v
            .layouts
            .iter()
            .find(|c| self.s.previewed == Some(c.layout.name))
        else {
            return at - gap;
        };
        at = flat::section(
            &mut self.ui,
            x,
            at,
            w,
            &format!("{} on your packs", c.layout.name),
        );
        let row_h = self.u(18.0);
        let name_w = self.u(120.0).min(w * 0.35);
        for (i, (name, classes)) in c.packs.iter().enumerate() {
            let label = format!("{}. {name}", i + 1);
            self.words(
                Rect::new(x, at, name_w, row_h),
                Face::NarrowBold11,
                t.text,
                &label,
            );
            let kx = x + name_w + self.u(8.0);
            if classes.is_empty() {
                let r = Rect::new(kx, at, w - name_w, row_h);
                self.words(r, Face::Narrow11, t.faint, "Stays free");
                at += row_h;
            } else {
                self.kinds_flow(classes, kx, &mut at, x + w - kx);
            }
            at += self.u(2.0);
        }
        at += self.u(4.0);
        let says = format!("{} {}", c.left, c.replaces);
        self.para(x, &mut at, w, Face::Narrow10, t.dim, says.trim());
        at += self.u(GAP);
        let mut kx = x;
        let tip = "Set these rules. Nothing moves: press Sort now afterwards, or turn on Auto-sort. Undo brings your rules back.";
        let label = "Use this layout";
        if self.key_at("use layout", (&mut kx, at), None, label, Look::Lit, tip) {
            self.done([ScreenAsk::UseLayout(c.layout.name)]);
        }
        let tip = "Close the preview.";
        if self.key_at(
            "cancel layout",
            (&mut kx, at),
            None,
            "Cancel",
            Look::Plain,
            tip,
        ) {
            self.s.previewed = None;
        }
        at + self.u(CONTROL_H)
    }

    /// Kinds with their dots, flowing across `w` from `x`.
    fn kinds_flow(&mut self, classes: &[Class], x: f32, y: &mut f32, w: f32) {
        let color = self.ui.t.text;
        let h = self.u(18.0);
        let mut cx = x;
        for class in classes {
            let label = kinds::chip(*class);
            let style = self.ui.style(Face::Narrow11, color, 0.0);
            let cw = self.ui.measure(&style, &label) + self.u(24.0);
            if cx > x && cx + cw > x + w {
                cx = x;
                *y += h;
            }
            self.dot(cx + self.u(5.0), *y + h / 2.0, *class);
            self.ui.text(style, cx + self.u(12.0), *y, h, &label);
            cx += cw;
        }
        *y += h;
    }

    fn layout_height(&self, c: &LayoutCard, w: f32) -> f32 {
        let style = self.ui.style(Face::Narrow10, self.ui.t.dim, 0.0);
        let inner = w - 2.0 * self.u(PAD);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
        let lines = self.ui.p.wrap(&style, c.layout.blurb, inner).len() as f32;
        (self.u(18.0 + 24.0 + 16.0 + 2.0 * PAD + 8.0) + lines * self.u(LINE)).round()
    }

    /// A layout's card over `r`: what it suits, a square per kind for each pack, what would move.
    fn layout_card(&mut self, c: &LayoutCard, r: Rect) {
        let t = self.ui.t;
        let name = c.layout.name;
        let picked = self.s.previewed == Some(name);
        let hit = self.ui.hit(&format!("layout {name}"), r, true);
        if hit.click {
            self.s.previewed = (!picked).then_some(name);
        }
        let ground = if picked {
            mix(t.bg, t.accent, 0.14)
        } else {
            t.key
        };
        flat::fill(&mut self.ui, r, 5.0, ground);
        let rim = if picked || hit.over { t.accent } else { t.line };
        flat::edge(&mut self.ui, r, 5.0, rim);
        if hit.over {
            let says = if picked {
                "Click to close the preview."
            } else {
                "Click to see which pack gets which kinds."
            };
            self.ui.tip(name, &[says]);
        }
        let pad = self.u(PAD);
        let (x, w) = (r.x + pad, r.w - 2.0 * pad);
        let mut at = r.y + pad;
        let line = self.u(18.0);
        self.words(Rect::new(x, at, w, line), Face::NarrowBold13, t.text, name);
        at += line;
        self.para(x, &mut at, w, Face::Narrow10, t.dim, c.layout.blurb);
        // A well for each pack.
        let (bh, gap) = (self.u(20.0), self.u(3.0));
        let by = r.bottom() - pad - self.u(16.0) - self.u(4.0) - bh;
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few packs.
        let n = c.packs.len().max(1) as f32;
        let bw = (w - gap * (n - 1.0)) / n;
        let square = self.u(5.0).round();
        let mut bx = x;
        for (_, classes) in &c.packs {
            flat::fill(&mut self.ui, Rect::new(bx, by, bw, bh), 3.0, t.inset);
            let (mut sx, mut sy) = (bx + 3.0, by + 3.0);
            for class in classes {
                if sx + square > bx + bw - 1.0 {
                    sx = bx + 3.0;
                    sy += square + 2.0;
                }
                let color = 0xFF00_0000 | mix(kinds::color(*class), 0x00FF_FFFF, 0.2);
                let dot = Rect::new(sx.round(), sy.round(), square, square);
                self.ui.p.fill_as_is(dot, color);
                sx += square + 2.0;
            }
            bx += bw + gap;
        }
        let foot = Rect::new(x, r.bottom() - pad - self.u(16.0), w, self.u(16.0));
        self.words(foot, Face::Narrow10, t.accent, &c.moves);
    }

    /// The handy list, which items kept at the main pack's front are on.
    fn handy_sheet(&mut self, x: f32, y: f32, w: f32) -> f32 {
        let dim = self.ui.t.dim;
        let mut at = y;
        self.para(x, &mut at, w, Face::Narrow10, dim, HANDY_HELP);
        if !self.v.settings.handy_front {
            self.para(x, &mut at, w, Face::Narrow10, self.ui.t.text, HANDY_OFF);
        }
        at += self.u(GAP);
        self.handy_list(x, &mut at, w);
        at
    }

    /// The handy list: its kinds and names, and what adds to it.
    fn handy_list(&mut self, x: f32, y: &mut f32, w: f32) {
        let v = self.v;
        let mut cx = x;
        if let Some((i, ChipAct::Remove)) = self.chips("handy", (&mut cx, y), w, &v.handy_chips) {
            self.ask(ScreenAsk::Handy {
                entry: v.handy_chips[i].entry.clone(),
                add: false,
            });
        }
        let tip = "Pick a kind of item to keep at the front of the main pack.";
        if self.add_chip("add handy", "+ Add a kind", tip, (&mut cx, y), (x, w)) {
            self.s.picking_handy = !self.s.picking_handy;
        }
        *y += self.u(CHIP_H).round() + self.u(GAP);
        if self.s.picking_handy {
            let handy = &v.settings.handy;
            let mut cx = x;
            for k in v.kinds.iter().filter(|k| !handy.classes.contains(&k.class)) {
                let name = format!("handy kind {}", k.label);
                let tip = "Keep these at the front of the main pack.";
                if self.add_chip(&name, &k.label, tip, (&mut cx, y), (x, w)) {
                    self.s.picking_handy = false;
                    self.ask(ScreenAsk::Handy {
                        entry: Entry::Kind(k.class),
                        add: true,
                    });
                }
            }
            *y += self.u(CHIP_H).round() + self.u(GAP);
        }
        let kw = self.key_room(None, "Add name");
        let r = Rect::new(x, *y, w - kw - self.u(GAP), self.u(CONTROL_H));
        let entered = flat::entry(
            &mut self.ui,
            "handy name",
            r,
            &mut self.s.handy_name,
            self.focus,
            HANDY_NAME,
            flat::Entry {
                hint: "Part of a name, like Potion",
                ..flat::Entry::words()
            },
        );
        let text = self.s.handy_name.trim().to_owned();
        let look = if text.is_empty() {
            Look::Off("Type part of a name first.")
        } else {
            Look::Plain
        };
        let mut kx = r.right() + self.u(GAP);
        let tip = "Items with this in their name count as handy, whatever their kind.";
        let add = self.key_at("add handy name", (&mut kx, *y), None, "Add name", look, tip);
        if (add || entered) && !text.is_empty() {
            self.s.handy_name.clear();
            self.ask(ScreenAsk::Handy {
                entry: Entry::Name(text),
                add: true,
            });
        }
        *y += r.h + self.u(PAD);
    }
}
