//! The Journal's Sense tab: the names to look for, each on or off, and what was found, nearest first,
//! with the way to it and how far. A click on a find selects it.

use pyreal_client_contract::UiRequest;

use super::file_exchange::{self, Click, FileRequest, Subject};
use super::{JournalTab, WindowId, Windows};
use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::awareness::mark_colour;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::sense::{kind_word, FEATURE};
use crate::ui::Outcome;

/// The text box's id among the window's.
const FIELD: u32 = 1;

impl Windows {
    /// The Sense key: the Journal at its Sense tab, or shut while it shows it.
    pub fn toggle_sense(&mut self, now: f64) {
        if self.is_open(WindowId::Journal) && self.journal_page() == JournalTab::Sense {
            self.toggle(WindowId::Journal, now);
        } else {
            self.show_sense(now);
        }
    }

    /// Open the Journal at its Sense tab.
    fn show_sense(&mut self, now: f64) {
        self.open(WindowId::Journal, now);
        self.show_journal_tab(JournalTab::Sense);
    }

    /// `@sense`, with what was typed after it: that name added to the list, or the Sense tab opened
    /// when nothing was typed. `refusal` is the world's, where it turns Sense off.
    pub fn sense_command(&mut self, name: &str, refusal: Option<String>, now: f64) -> String {
        if let Some(why) = refusal {
            return why;
        }
        if name.trim().is_empty() {
            self.show_sense(now);
            return String::new();
        }
        self.sense.add_typed(name)
    }

    pub(super) fn sense_tab(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let heading = TextStyle::new(Family::Heading, 20.0, 0xFFF3_D36C).edge(0xFF00_0000);
        let x = body.x + 12.0 * k;
        let w = body.w - 24.0 * k;
        let mut y = body.y + 8.0 * k;
        if let Some(why) = state.feature_refusal(FEATURE) {
            for line in p.wrap(&dim, &why, w) {
                p.text(&dim, x, y, &line);
                y += 18.0 * k;
            }
            return;
        }
        p.text(&text, x, y, "Names to look for");
        self.sense_files(ctx.time);
        let files = Rect::new(x + w - 160.0 * k, y - 4.0 * k, 160.0 * k, 22.0 * k);
        if let Some(said) = self.exchange.note(Subject::Sense, ctx.time) {
            let left = x + 150.0 * k;
            let said = p.fit(&dim, said, files.x - left - 8.0 * k);
            p.text(&dim, left, y + 2.0 * k, &said);
        }
        match self.exchange.buttons(p, ctx, files) {
            Click::Import => self
                .exchange
                .requests
                .push(FileRequest::Import(Subject::Sense, &["txt"])),
            Click::Export => {
                let s = &self.sense;
                let got =
                    crate::interchange::sense_list::export(&s.names, s.chat_alerts, s.in_world);
                self.exchange.requests.push(FileRequest::Export {
                    subject: Subject::Sense,
                    text: got.text,
                    name: "sense.txt".to_owned(),
                    done: file_exchange::exported(got.report.kept, 0, "names"),
                });
            }
            Click::None => {}
        }
        y += 22.0 * k;
        let add_w = 78.0 * k;
        let field = Rect::new(x, y, w - add_w - 8.0 * k, 26.0 * k);
        let sense = &mut self.sense;
        let entered = kit::text_box(p, ctx, field, &mut sense.typing, &mut sense.focus, FIELD);
        if sense.typing.is_empty() && sense.focus != FIELD {
            p.text(
                &dim,
                field.x + 8.0 * k,
                field.y + 5.0 * k,
                "Type a name, or part of one",
            );
        }
        let add = kit::button(
            p,
            ctx,
            Rect::new(field.right() + 8.0 * k, y, add_w, 26.0 * k),
            "Add",
            !sense.typing.trim().is_empty(),
        );
        if entered || add {
            let typed = std::mem::take(&mut sense.typing);
            sense.add(&typed);
        }
        y += 34.0 * k;
        // The names, two to a row, each with its box and a button that takes it off.
        let mut changed = false;
        let mut remove = None;
        let col_w = w / 2.0;
        for (i, (name, on)) in sense.names.iter_mut().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few hundred names.
            let (cx, cy) = (x + (i % 2) as f32 * col_w, y + (i / 2) as f32 * 28.0 * k);
            let r = Rect::new(cx, cy, col_w - 36.0 * k, 24.0 * k);
            let shown = p.fit(&text, name, r.w - 32.0 * k);
            if let Some(now) = kit::check_row(p, ctx, r, *on, &text, &shown) {
                *on = now;
                changed = true;
            }
            if kit::button(
                p,
                ctx,
                Rect::new(r.right() + 4.0 * k, cy, 26.0 * k, 24.0 * k),
                "X",
                true,
            ) {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            sense.names.remove(i);
            changed = true;
        }
        if changed {
            sense.save();
        }
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few hundred names.
        let rows = sense.names.len().div_ceil(2) as f32;
        y += rows * 28.0 * k + 6.0 * k;
        p.text(&heading, x, y, "Found");
        y += 28.0 * k;
        let found = sense.found(state);
        let foot = body.bottom() - 34.0 * k;
        let list = Rect::new(x, y, w, (foot - y - 22.0 * k).max(0.0));
        if found.is_empty() {
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: 250.
            let reach = crate::ui::sense::REACH as i32;
            let line = if sense.names.is_empty() {
                format!(
                    "Add a name to look for anything with that name within {reach} meters of you."
                )
            } else {
                format!("Nothing with those names is within {reach} meters of you.")
            };
            p.text(&dim, x, y + 4.0 * k, &line);
        }
        let row_h = 32.0 * k;
        let scroll = kit::ScrollList::begin(
            p,
            ctx,
            list,
            found.len(),
            row_h + 4.0 * k,
            &mut sense.scroll,
        );
        for (i, f) in found.iter().enumerate() {
            let Some(r) = scroll.row(i, row_h) else {
                continue;
            };
            let selected = state.target.as_ref().is_some_and(|t| t.id == f.id);
            p.fill(r, if selected { 0x50A0_7C48 } else { 0x3000_0000 });
            if let Some(arrow) = p.piece("minimap.arrow") {
                let ah = 18.0 * k;
                let aw = ah * arrow.w / arrow.h.max(1.0);
                let bearing = pyreal_primitives::num::math::atan2f(f.dx, f.dy).to_degrees();
                p.sprite_turned(
                    &arrow,
                    Rect::new(
                        r.x + 14.0 * k - aw / 2.0,
                        r.y + r.h / 2.0 - ah / 2.0,
                        aw,
                        ah,
                    ),
                    WHITE,
                    (bearing - state.heading).to_radians(),
                );
            }
            let name = TextStyle::new(Family::Body, 14.0, mark_colour(f.mark, 0)).edge(0xFF00_0000);
            let shown = p.fit(&name, &f.name, r.w * 0.5);
            p.text(&name, r.x + 34.0 * k, r.y + 6.0 * k, &shown);
            let metres = format!("{} m", pyreal_primitives::num::to_i32(f.distance.round()));
            p.text_in(
                &text,
                Rect::new(r.x + r.w * 0.58, r.y, r.w * 0.18, r.h),
                Align::Right,
                &metres,
            );
            p.text_in(
                &dim,
                Rect::new(r.x + r.w * 0.8, r.y, r.w * 0.2, r.h),
                Align::Left,
                kind_word(f.mark),
            );
            if ctx.over(&r) && ctx.input.clicked(&r) {
                out.requests.push(UiRequest::Select(f.id));
            }
        }
        scroll.end(p, ctx);
        if !found.is_empty() {
            p.text(&dim, x, foot - 20.0 * k, "Click a row to select it.");
        }
        let toggle = Rect::new(x, foot, 200.0 * k, 24.0 * k);
        if let Some(on) =
            kit::check_row(p, ctx, toggle, sense.chat_alerts, &text, "Tell Me in Chat")
        {
            sense.chat_alerts = on;
            sense.save();
        }
        let toggle = Rect::new(x + 220.0 * k, foot, 220.0 * k, 24.0 * k);
        if let Some(on) = kit::check_row(p, ctx, toggle, sense.in_world, &text, "Show in the World")
        {
            sense.in_world = on;
            sense.save();
        }
    }
}

impl Windows {
    /// A Sense list the host read, added to the names, and a save's result.
    fn sense_files(&mut self, now: f64) {
        self.exchange.follow_save(Subject::Sense, now);
        let Some(read) = self.exchange.take_reply(Subject::Sense) else {
            return;
        };
        let line = match read.and_then(|text| crate::interchange::sense_list::import(&text)) {
            Ok(got) => {
                let (list, added) =
                    crate::interchange::sense_list::merged(&self.sense.names, &got.names);
                self.sense.names = list;
                self.sense.save();
                if added == 0 {
                    "Those names are here already.".to_owned()
                } else {
                    file_exchange::imported(added, got.report.skipped.len(), "names")
                }
            }
            Err(why) => why,
        };
        self.exchange.tell(Subject::Sense, line, now);
    }
}
