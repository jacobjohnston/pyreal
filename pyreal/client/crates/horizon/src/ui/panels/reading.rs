//! Reading a book, scroll, letter or sign; the salvage window; and the spell components, doing
//! what the game's book, salvage and component panels do.
//!
//! A book opens when the game opens one, shows a page at a time with its author, asks the game
//! for a page it does not yet hold, and closes when the player walks away or closes it. The
//! salvage window opens when a salvage tool is used: items dropped on it are gathered (the game
//! decides which it takes), and Salvage breaks them down. The components tab lists every
//! component with how many are carried, the count to warn at and how many the player wants kept,
//! which the game's component buying fills to.

use crate::art::AcArt as _;
use pyreal_client_contract::panels::salvage::SalvageAction;
use pyreal_client_contract::UiRequest;

use super::{component_watch, item_counts, WindowId, Windows};
use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::game::GameState;
use crate::ui::input::vk;
use crate::ui::kit::{self, Ctx, Drop};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

impl Windows {
    /// The book and salvage windows follow the game: open with it, closed with it, and closing
    /// either closes it in the game.
    pub(super) fn follow_reading(
        &mut self,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        match (&state.book, self.book_opening) {
            (Some(b), seen) if seen != Some(b.opening) => {
                self.open(WindowId::Book, ctx.time);
                self.book_opening = Some(b.opening);
                self.book_writing = None;
            }
            (None, Some(_)) => {
                self.close(WindowId::Book);
                self.book_opening = None;
            }
            (Some(b), Some(_)) if !self.is_open(WindowId::Book) => {
                // Closing the window closes the book in the game, saving the page written on.
                out.requests.push(UiRequest::Book(
                    pyreal_client_contract::book::BookAction::Close { book: b.book_id },
                ));
                self.book_opening = None;
                self.book_writing = None;
                out.book_closed = true;
            }
            _ => {}
        }
        match (&state.salvage, self.salvage_shown) {
            (Some(_), false) => {
                // A world without tinkering never opens the window.
                if self.offers(WindowId::Salvage) {
                    self.open(WindowId::Salvage, ctx.time);
                    self.salvage_shown = true;
                }
            }
            (None, true) => {
                self.close(WindowId::Salvage);
                self.salvage_shown = false;
            }
            (Some(_), true) if !self.is_open(WindowId::Salvage) => {
                out.requests
                    .push(UiRequest::SalvageList(SalvageAction::Close));
                self.salvage_shown = false;
            }
            _ => {}
        }
    }

    /// The book open in the game, as the game's book session has it: the page it is turned to,
    /// that page's text, whether the player may write on it, and whether the game is still to
    /// send it. Writing edits the page; turning past the last page adds one; a page of the
    /// player's own left blank is deleted when the book turns away from it.
    #[allow(clippy::too_many_lines)]
    pub(super) fn book(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        use pyreal_client_contract::book::{author_label, BookAction};
        let Some(b) = &state.book else {
            return;
        };
        let session = &state.book_session;
        let book = b.book_id;
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        // The title is the window's; the page fills the window down to the page count and the
        // buttons.
        let foot = body.bottom() - 32.0 * k;
        let area = Rect::new(
            body.x,
            body.y + 2.0 * k,
            body.w,
            foot - 28.0 * k - body.y - 2.0 * k,
        );
        let page = usize::try_from(session.current_page).ok();
        let writable = session.editable && !session.pending;
        let pressed_in = writable && ctx.input.clicked(&area);
        if pressed_in {
            self.book_writing = Some(session.current_page);
        }
        let focused = writable && self.book_writing == Some(session.current_page);
        // Where the page's lines are written.
        let (page_x, page_top, page_w) = (area.x + 10.0 * k, area.y + 10.0 * k, area.w - 20.0 * k);
        let lh = p.line_height(&text);
        let lines_fit = |p: &Painter<'_>, words: &str| {
            let lh = p.line_height(&text);
            let lines: usize = words
                .split('\n')
                .map(|para| p.wrap(&text, para, area.w - 20.0 * k).len().max(1))
                .sum();
            #[allow(clippy::cast_precision_loss)]
            let need = lh * lines as f32;
            need <= area.h - 44.0 * k
        };
        if focused {
            use crate::ui::edit;
            ctx.input.text_focus = true;
            let mut draft = session.draft.clone();
            #[allow(clippy::cast_sign_loss)]
            let key = edit::line_key(area, 0xB00C_0000 ^ session.current_page as u32);
            edit::begin(ctx.input, key, &draft);
            let kept = ctx.input.edit.clone();
            let laid = edit::rows(p, &text, &draft, page_w);
            edit::lines_pointer(
                p,
                ctx.input,
                &text,
                &draft,
                &laid,
                (page_x, page_top),
                lh,
                pressed_in,
            );
            edit::lines_keys(p, &text, ctx.input, &mut draft, usize::MAX, page_w);
            if ctx.input.take_key(vk::ESCAPE) {
                self.book_writing = None;
            }
            // A page takes what fits on it, as the game's page does.
            if draft != session.draft {
                if lines_fit(p, &draft) {
                    out.requests.push(UiRequest::Book(BookAction::Edit {
                        book,
                        page: session.current_page,
                        text: draft,
                    }));
                } else {
                    ctx.input.edit = kept;
                }
            }
        }
        if session.pending {
            p.text_in(&dim, area, Align::Centre, "...");
        } else if session.draft.is_empty() && !focused {
            p.text_in(
                &dim,
                area,
                Align::Centre,
                if writable {
                    "This page is blank. Click to write on it."
                } else {
                    "This page is blank."
                },
            );
        } else {
            // The page's own lines, the rows past its foot not drawn.
            let laid = crate::ui::edit::rows(p, &text, &session.draft, page_w);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let fit = ((area.bottom() - 24.0 * k - page_top) / lh).max(0.0) as usize;
            crate::ui::edit::draw_lines(
                p,
                focused.then_some(&ctx.input.edit),
                &text,
                &session.draft,
                &laid[..laid.len().min(fit)],
                (page_x, page_top),
                lh,
                area,
                focused && (ctx.time * 2.0).fract() < 0.5,
            );
        }
        if let Some(pg) = page.and_then(|i| b.pages.get(i)) {
            let author = author_label(&pg.author_name, &pg.author_account, b.viewer_is_psr);
            if !author.is_empty() {
                p.text_in(
                    &dim,
                    Rect::new(
                        area.x,
                        area.bottom() - 22.0 * k,
                        area.w - 10.0 * k,
                        18.0 * k,
                    ),
                    Align::Right,
                    &author,
                );
            }
        }
        let turn = |page: i32| UiRequest::Book(BookAction::Turn { book, page });
        let bw = 92.0 * k;
        if kit::button(
            p,
            ctx,
            Rect::new(body.x + 8.0 * k, foot, bw, 28.0 * k),
            "Previous",
            session.current_page > 0 && !session.pending,
        ) {
            out.requests.push(turn(session.current_page - 1));
            self.book_writing = None;
        }
        let pages = i32::try_from(b.pages.len()).unwrap_or(i32::MAX);
        let max = i32::try_from(b.max_num_pages).unwrap_or(i32::MAX);
        p.text_in(
            &dim,
            Rect::new(body.x, foot - 26.0 * k, body.w, 22.0 * k),
            Align::Centre,
            &format!("Page {} of {}", session.current_page + 1, pages.max(1)),
        );
        // A new page: the book turned to one past its last, which the game adds.
        let room = pages < max && !session.pending;
        if kit::button(
            p,
            ctx,
            Rect::new(body.x + 16.0 * k + bw, foot, bw, 28.0 * k),
            "New Page",
            room,
        ) {
            out.requests.push(turn(pages));
            self.book_writing = Some(pages);
        }
        // Deleting the page: blanked, and the book turned back to itself, which saves it; a
        // blank page of the player's own is deleted on saving.
        let own = page
            .and_then(|i| b.pages.get(i))
            .is_some_and(|pg| pg.author_id == b.player_id);
        if kit::button(
            p,
            ctx,
            Rect::new(body.right() - 24.0 * k - 2.0 * bw, foot, bw, 28.0 * k),
            "Delete Page",
            writable && own,
        ) {
            out.requests.push(UiRequest::Book(BookAction::Edit {
                book,
                page: session.current_page,
                text: String::new(),
            }));
            out.requests
                .push(UiRequest::Book(BookAction::Flush { book }));
            self.book_writing = None;
        }
        if kit::button(
            p,
            ctx,
            Rect::new(body.right() - 8.0 * k - bw, foot, bw, 28.0 * k),
            "Next",
            session.current_page + 1 < max && !session.pending,
        ) {
            out.requests.push(turn(session.current_page + 1));
            self.book_writing = None;
        }
    }

    pub(super) fn salvage(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let Some((_, items)) = &state.salvage else {
            return;
        };
        let k = p.scale;
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        // The instruction, broken to the window's width.
        let lh = p.line_height(&dim);
        let mut y = body.y;
        for line in p.wrap(
            &dim,
            "Drag the items to salvage here. A click takes one back.",
            body.w - 16.0 * k,
        ) {
            p.text(&dim, body.x + 8.0 * k, y, &line);
            y += lh;
        }
        let area = Rect::new(
            body.x,
            y + 6.0 * k,
            body.w,
            body.bottom() - 40.0 * k - y - 6.0 * k,
        );
        ctx.drops.push((area, Some(Drop::Salvage)));
        // The game takes as many items as are dropped: the slots grow by rows, always with one
        // free, and scroll when there are more than the window shows.
        let slot = 44.0 * k;
        let gap = 6.0 * k;
        let cols = 6;
        let slots = salvage_slots(items.len(), cols);
        #[allow(clippy::cast_precision_loss)]
        let content = (slots / cols) as f32 * (slot + gap) + 6.0 * k;
        let offset = kit::scroll(p, ctx, area, content, &mut self.salvage_scroll);
        // The slots keep clear of the scrollbar, there or not, so they do not move when it comes.
        let bar = kit::scrollbar_width(p).unwrap_or(4.0) * k + 6.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let x0 = area.x + (area.w - bar - cols as f32 * (slot + gap) + gap) / 2.0;
        p.list.push_clip(area);
        for i in 0..slots {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                x0 + (i % cols) as f32 * (slot + gap),
                area.y + 6.0 * k + (i / cols) as f32 * (slot + gap) - offset,
                slot,
                slot,
            );
            if r.bottom() < area.y || r.y > area.bottom() {
                continue;
            }
            let item = items.get(i);
            // A slot half out of view answers only where it shows.
            let shown = ctx.input.hover(&area);
            let pressed = self.item_slot(p, ctx, r, item);
            if let Some(it) = item {
                super::stack_count(p, r, it, ctx.colours.edge());
            }
            if pressed && shown {
                if let Some(it) = item {
                    out.requests
                        .push(UiRequest::SalvageList(SalvageAction::Remove(it.id)));
                }
            }
        }
        p.list.pop_clip();
        if kit::button(
            p,
            ctx,
            Rect::new(
                body.right() - 128.0 * k,
                body.bottom() - 32.0 * k,
                120.0 * k,
                28.0 * k,
            ),
            "Salvage",
            !items.is_empty(),
        ) {
            // The game's salvage session sends the list, newest first, and empties it.
            out.requests
                .push(UiRequest::SalvageList(SalvageAction::Submit));
        }
    }

    /// The spell components: each category's components under column labels, with how many are
    /// carried, the count to warn at and the count wanted. Both counts are typed into their box
    /// (set when the box lets the keyboard go, Escape dropping it) or stepped with the arrows
    /// beside it (by ten with Shift). The world's components are listed, at 0 for none carried;
    /// with the Tracked Components box ticked, only those with a warning or a wanted count.
    pub(super) fn components(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let name = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let low =
            TextStyle::new(Family::Body, 13.0, item_counts::NONE_LEFT).edge(ctx.colours.edge());
        let faint = TextStyle::new(Family::Body, 13.0, ctx.colours.dim()).edge(ctx.colours.edge());
        // The rows keep clear of the scrollbar, there or not, so they do not move when it comes.
        let bar = kit::scrollbar_width(p).unwrap_or(4.0) * k + 6.0 * k;
        let head = component_columns(body, k, bar, 0, 0.0);
        p.text_in(&dim, head.label_name, Align::Left, "Component");
        p.text_in(&dim, head.carried_label, Align::Right, "Carried");
        p.text_in(&dim, head.warn_label, Align::Centre, "Warn At");
        p.text_in(&dim, head.wanted_label, Align::Centre, "Wanted");
        if ctx.input.hover(&head.warn_label) {
            self.tip = Some(("Warn At".into(), vec![WARN_TIP.into()]));
        }
        if ctx.input.hover(&head.wanted_label) {
            self.tip = Some(("Wanted".into(), vec![WANTED_TIP.into()]));
        }
        // A count still being typed whose box lost the keyboard elsewhere (the chat line, another
        // window) is set before the rows draw.
        if let Some((wcid, warn)) = self.component_typing {
            if self.typing_field != component_field(wcid, warn) {
                self.set_typed_count(state, out);
            }
        }
        let area = component_list_rect(body, k);
        let whole = component_watch::listed(
            &state.components,
            &state.components_in_world,
            &state.components_kept,
        );
        let any_tracked = whole
            .iter()
            .flat_map(|c| c.rows.iter())
            .any(|r| component_watch::is_tracked(r, &self.component_watch));
        let tracked_only = self.component_watch.tracked_only(any_tracked);
        let foot = component_filter_rect(body, k);
        let boxed = kit::checkbox(
            p,
            ctx,
            Rect::new(foot.x + 8.0 * k, foot.y, 20.0 * k, foot.h),
            tracked_only,
        );
        p.text(&dim, foot.x + 32.0 * k, foot.y + 2.0 * k, TRACKED);
        let label = Rect::new(
            foot.x + 30.0 * k,
            foot.y,
            p.measure(&dim, TRACKED) + 4.0 * k,
            foot.h,
        );
        // The label answers the pointer, but its box is the one stop for the pad.
        let labelled = ctx.over_quiet(&label) && ctx.input.clicked(&label);
        if boxed.is_some() || labelled {
            self.component_watch.set_tracked_only(!tracked_only);
            self.components_scroll = 0.0;
        }
        let listed = if tracked_only {
            component_watch::tracked(&whole, &self.component_watch)
        } else {
            whole
        };
        let rows: Vec<&pyreal_client_contract::view::ComponentRow> =
            listed.iter().flat_map(|c| c.rows.iter()).collect();
        let row_h = COMPONENT_ROW * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows.len() as f32;
        let offset = kit::scroll(p, ctx, area, content, &mut self.components_scroll);
        p.list.push_clip(area);
        if rows.is_empty() {
            let empty = if tracked_only {
                "No components are tracked. Clear Tracked Components and set a Warn At or Wanted \
                 count to track one."
            } else {
                "No components known."
            };
            p.text(&dim, area.x + 8.0 * k, area.y + 4.0 * k, empty);
        }
        for (i, c) in rows.iter().enumerate() {
            let r = component_columns(body, k, bar, i, offset);
            if r.row.bottom() < area.y || r.row.y > area.bottom() {
                continue;
            }
            // A component carried none of is drawn faint, its count 0.
            let none = c.owned <= 0;
            if let Some(icon) = c.icon.and_then(|d| p.art.ac_component(d.0)) {
                p.sprite(
                    &icon,
                    Rect::new(r.row.x + 6.0 * k, r.row.y + 4.0 * k, 32.0 * k, 32.0 * k),
                    if none {
                        crate::draw::with_alpha(WHITE, NONE_CARRIED_ALPHA)
                    } else {
                        WHITE
                    },
                );
            }
            p.text_in(
                if none { &faint } else { &name },
                r.name,
                Align::Left,
                &c.name,
            );
            let warn = self.component_watch.warn_at(c.wcid);
            let carried = u32::try_from(c.owned.max(0)).unwrap_or(u32::MAX);
            let style = if warn > 0 && c.owned <= i64::from(warn) {
                &low
            } else if none {
                &faint
            } else {
                &name
            };
            p.text_in(
                style,
                r.carried,
                Align::Right,
                &item_counts::thousands(carried),
            );
            // The warning: Pyreal's own, kept with the character.
            if let Some(n) = self.count_box(p, ctx, state, r.warn, c.wcid, true, warn, out) {
                self.component_watch.set_warn(c.wcid, n);
            }
            let step = if ctx.input.shift { 10 } else { 1 };
            if kit::step_button(p, ctx, r.warn_up, true, "", warn < MOST_WANTED) {
                self.component_watch
                    .set_warn(c.wcid, (warn + step).min(MOST_WANTED));
            }
            if kit::step_button(p, ctx, r.warn_down, false, "", warn > 0) {
                self.component_watch.set_warn(c.wcid, (warn - step).max(0));
            }
            // Wanted: the game's, which its component buying fills to.
            if let Some(level) =
                self.count_box(p, ctx, state, r.wanted, c.wcid, false, c.desired, out)
            {
                out.requests.push(UiRequest::SetDesiredComponentLevel {
                    wcid: c.wcid,
                    level,
                });
            }
            if kit::step_button(p, ctx, r.up, true, "", c.desired < MOST_WANTED) {
                out.requests.push(UiRequest::SetDesiredComponentLevel {
                    wcid: c.wcid,
                    level: (c.desired + step).min(MOST_WANTED),
                });
            }
            if kit::step_button(p, ctx, r.down, false, "", c.desired > 0) {
                out.requests.push(UiRequest::SetDesiredComponentLevel {
                    wcid: c.wcid,
                    level: (c.desired - step).max(0),
                });
            }
        }
        p.list.pop_clip();
    }

    /// A component's count, as a box that shows it and takes a typed one: a click empties it for
    /// typing, and what is typed is set when Enter is pressed or the box lets the keyboard go,
    /// unless Escape let it go. `warn` picks the warning's box over the wanted count's. Returns a
    /// count typed that differs from `shown`. A box taking the keyboard from another component
    /// box sets what was typed there first, since the press that moved it never reaches that box.
    #[allow(clippy::too_many_arguments)]
    fn count_box(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        wcid: u32,
        warn: bool,
        shown: i32,
        out: &mut Outcome,
    ) -> Option<i32> {
        let field = component_field(wcid, warn);
        let mine = self.component_typing == Some((wcid, warn));
        let dropped = mine && ctx.input.keys.contains(&vk::ESCAPE);
        let mut text = if mine {
            self.component_typed.clone()
        } else {
            shown.to_string()
        };
        let entered = kit::text_box_aligned(
            p,
            ctx,
            r,
            &mut text,
            &mut self.typing_field,
            field,
            crate::ui::paint::Align::Right,
        );
        text.retain(|ch| ch.is_ascii_digit());
        text.truncate(4);
        let held = self.typing_field == field;
        if mine {
            if entered || !held {
                let set = (!dropped)
                    .then(|| wanted_typed(&text))
                    .flatten()
                    .filter(|n| *n != shown);
                self.component_typing = None;
                self.component_typed.clear();
                if held {
                    self.typing_field = 0;
                }
                return set;
            }
            self.component_typed = text;
        } else if held {
            self.set_typed_count(state, out);
            // Just taken, the box starts empty, so what is typed replaces the count.
            self.component_typing = Some((wcid, warn));
            self.component_typed.clear();
        }
        None
    }

    /// Set the count typed in a component box that has lost the keyboard to something else.
    fn set_typed_count(&mut self, state: &GameState, out: &mut Outcome) {
        let Some((wcid, warn)) = self.component_typing.take() else {
            return;
        };
        let typed = wanted_typed(&std::mem::take(&mut self.component_typed));
        let Some(n) = typed else {
            return;
        };
        if warn {
            self.component_watch.set_warn(wcid, n);
            return;
        }
        let held = state
            .components
            .iter()
            .chain(&state.components_in_world)
            .flat_map(|c| c.rows.iter())
            .chain(state.components_kept.iter().map(|(_, r)| r))
            .find(|r| r.wcid == wcid)
            .map(|r| r.desired);
        if held.is_some_and(|held| held != n) {
            out.requests
                .push(UiRequest::SetDesiredComponentLevel { wcid, level: n });
        }
    }

    /// The components tab put away: a count being typed is set, as when its box lets go.
    pub(super) fn leave_components(&mut self, state: &GameState, out: &mut Outcome) {
        if let Some((wcid, warn)) = self.component_typing {
            if self.typing_field == component_field(wcid, warn) {
                self.typing_field = 0;
            }
        }
        self.set_typed_count(state, out);
    }
}

/// How strongly the picture of a component carried none of is drawn.
const NONE_CARRIED_ALPHA: f32 = 0.4;

/// The Components tab's filter: the components with a Warn At or Wanted count.
const TRACKED: &str = "Tracked Components";

/// The Warn At label's tooltip.
const WARN_TIP: &str = "When you carry this many or fewer, the component's picture shows beside \
     your harmful effects. 0 is no warning.";

/// The Wanted label's tooltip.
const WANTED_TIP: &str = "How many you want to keep. Fill Components at a shop that sells \
     components puts what you lack on your shopping list.";

/// A component row's height, in layout units.
const COMPONENT_ROW: f32 = 40.0;

/// Where one row of the components tab draws each part, for the row `i` places down with the
/// list scrolled by `offset`; row 0 unscrolled also places the column labels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComponentColumns {
    pub row: Rect,
    pub name: Rect,
    pub label_name: Rect,
    pub carried: Rect,
    pub carried_label: Rect,
    pub warn: Rect,
    pub warn_up: Rect,
    pub warn_down: Rect,
    pub warn_label: Rect,
    pub wanted: Rect,
    pub up: Rect,
    pub down: Rect,
    pub wanted_label: Rect,
}

/// The rows' area of the components tab in the window's `body`: under the tabs, the Tracked
/// Components box and the column labels.
#[must_use]
pub fn component_list_rect(body: Rect, k: f32) -> Rect {
    let top = component_filter_rect(body, k).bottom() + 6.0 * k + COMPONENT_LABELS * k;
    Rect::new(body.x, top, body.w, body.bottom() - 4.0 * k - top)
}

/// The Tracked Components box's row in the components tab in `body`: under the tabs, over
/// the column labels.
#[must_use]
pub fn component_filter_rect(body: Rect, k: f32) -> Rect {
    Rect::new(body.x, body.y + 34.0 * k, body.w, 18.0 * k)
}

/// The column labels' height, in layout units.
const COMPONENT_LABELS: f32 = 22.0;

/// The parts of the components tab's row `i` (see [`ComponentColumns`]), at scale `k` with
/// `bar` kept clear for the scrollbar.
#[must_use]
pub fn component_columns(body: Rect, k: f32, bar: f32, i: usize, offset: f32) -> ComponentColumns {
    let area = component_list_rect(body, k);
    let row_h = COMPONENT_ROW * k;
    #[allow(clippy::cast_precision_loss)]
    let y = area.y + i as f32 * row_h - offset;
    let right = area.right() - bar;
    let side = 24.0 * k;
    let ay = y + (row_h - side) / 2.0;
    let down = Rect::new(right - side, ay, side, side);
    let up = Rect::new(down.x - side - 2.0 * k, ay, side, side);
    let wanted = Rect::new(up.x - 60.0 * k, y + 6.0 * k, 56.0 * k, 28.0 * k);
    let warn_down = Rect::new(wanted.x - 14.0 * k - side, ay, side, side);
    let warn_up = Rect::new(warn_down.x - side - 2.0 * k, ay, side, side);
    let warn = Rect::new(warn_up.x - 52.0 * k, y + 6.0 * k, 48.0 * k, 28.0 * k);
    let carried = Rect::new(warn.x - 70.0 * k, y, 58.0 * k, row_h);
    let labels = Rect::new(
        area.x,
        area.y - COMPONENT_LABELS * k,
        area.w,
        COMPONENT_LABELS * k,
    );
    ComponentColumns {
        row: Rect::new(area.x, y, right - area.x, row_h),
        name: Rect::new(area.x + 48.0 * k, y, carried.x - area.x - 52.0 * k, row_h),
        label_name: Rect::new(
            area.x + 48.0 * k,
            labels.y,
            carried.x - area.x - 52.0 * k,
            labels.h,
        ),
        carried,
        carried_label: Rect::new(carried.x, labels.y, carried.w, labels.h),
        warn,
        warn_up,
        warn_down,
        warn_label: Rect::new(warn.x, labels.y, warn_down.right() - warn.x, labels.h),
        wanted,
        up,
        down,
        wanted_label: Rect::new(wanted.x, labels.y, down.right() - wanted.x, labels.h),
    }
}

/// How many slots the salvage window shows for `items` items in rows of `cols`: two rows at
/// least, and always a free slot for the next item.
fn salvage_slots(items: usize, cols: usize) -> usize {
    (items + 1).max(2 * cols).div_ceil(cols) * cols
}

/// The most of a component the game lets the player want kept.
const MOST_WANTED: i32 = 5000;

/// The text-field id of component `wcid`'s wanted box, or its warning's.
const fn component_field(wcid: u32, warn: bool) -> u32 {
    (if warn { 0x4400_0000 } else { 0x4300_0000 }) | (wcid & 0x00FF_FFFF)
}

/// The wanted count typed, held to what the game allows; `None` while nothing is typed.
fn wanted_typed(text: &str) -> Option<i32> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    // A number too long for the box is more than the game allows.
    Some(
        digits
            .parse::<i32>()
            .unwrap_or(MOST_WANTED)
            .clamp(0, MOST_WANTED),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_salvage_window_grows_by_rows_and_always_keeps_a_slot_free() {
        assert_eq!(salvage_slots(0, 6), 12, "two rows when empty");
        assert_eq!(salvage_slots(11, 6), 12);
        assert_eq!(salvage_slots(12, 6), 18, "a full grid gets another row");
        assert_eq!(salvage_slots(40, 6), 42);
        assert_eq!(salvage_slots(200, 6), 204, "the game sets no limit");
    }

    #[test]
    fn a_typed_wanted_count_is_held_to_what_the_game_allows() {
        assert_eq!(wanted_typed(""), None, "nothing typed sets nothing");
        assert_eq!(wanted_typed("0"), Some(0));
        assert_eq!(wanted_typed("025"), Some(25));
        assert_eq!(wanted_typed("9999"), Some(MOST_WANTED));
        assert_eq!(wanted_typed("99999999999"), Some(MOST_WANTED));
    }
}
