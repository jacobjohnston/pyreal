//! The server window's look, the same on each server: the row of tabs, the Refresh strip over a
//! page that is read, the Overview's cards, and a Server page made from the server's
//! [`About`] alone.

use super::asks::{Asks, Key, Reading, Want};
use super::{About, Page, Server, ServerWindow, Tab};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// What went well, what is waiting, and what was refused.
pub const GREEN: u32 = 0xFF9F_E08A;
pub const GOLD: u32 = 0xFFFF_CF6A;
pub const RED: u32 = 0xFFFF_8A78;

/// The Refresh strip's height over a page, in layout units.
const STRIP: f32 = 34.0;
/// How many cards stand in a row, and a card's height.
const CARDS_ACROSS: usize = 3;
const CARD_H: f32 = 158.0;
const GAP: f32 = 10.0;

const OVERVIEW: Tab = Tab {
    name: "Overview",
    mark: "menu.character",
};
const SERVER: Tab = Tab {
    name: "Server",
    mark: "menu.settings",
};

/// The window's text styles.
#[derive(Debug, Clone, Copy)]
pub struct Styles {
    /// A card's or a section's heading.
    pub head: TextStyle,
    pub text: TextStyle,
    pub dim: TextStyle,
    pub small: TextStyle,
    /// A card's large value.
    pub big: TextStyle,
}

impl Styles {
    #[must_use]
    pub fn of(ctx: &Ctx<'_>) -> Self {
        let c = &ctx.colours;
        let s = |f, pt, col| TextStyle::new(f, pt, col).edge(c.edge());
        Self {
            head: s(Family::Heading, 15.0, c.heading()),
            text: s(Family::Body, 13.0, c.text()),
            dim: s(Family::Body, 12.0, c.dim()),
            small: s(Family::Body, 11.0, c.dim()),
            big: s(Family::Heading, 20.0, c.text()),
        }
    }
}

/// What a page draws with.
#[derive(Debug)]
pub struct View<'v, 'p, 'c> {
    pub p: &'v mut Painter<'p>,
    pub ctx: &'v mut Ctx<'c>,
    pub state: &'v GameState,
    pub out: &'v mut Outcome,
    pub asks: &'v mut Asks,
    /// The text box with the keyboard ([`kit::text_box`]).
    pub typing: &'v mut u32,
    pub st: Styles,
    /// Left of Refresh, for a page's own buttons; empty on a page that is not read.
    pub strip: Rect,
    /// The tooltip to show, its title and its lines.
    pub tip: &'v mut Option<(String, Vec<String>)>,
    /// The page to turn to.
    pub go: Option<Page>,
}

impl View<'_, '_, '_> {
    /// Screen pixels per layout unit.
    #[must_use]
    pub fn k(&self) -> f32 {
        self.p.scale
    }

    #[must_use]
    pub fn now(&self) -> f64 {
        self.ctx.time
    }

    /// `text` in `r`, cut with an ellipsis where it does not fit, its hover then saying it whole.
    pub fn cut(&mut self, style: &TextStyle, r: Rect, align: Align, text: &str) {
        let (shown, cut) = kit::end_ellipsis(self.p, style, text, r.w);
        self.p.text_in(style, r, align, &shown);
        if cut && self.ctx.over_quiet(&r) {
            *self.tip = Some((text.to_owned(), Vec::new()));
        }
    }

    /// A heading with its mark before it, at `x`, `y`.
    pub fn titled(&mut self, x: f32, y: f32, mark: &str, text: &str) {
        let k = self.k();
        let side = 18.0 * k;
        self.mark(mark, Rect::new(x, y - k, side, side));
        self.p.text(&self.st.head, x + side + 6.0 * k, y, text);
    }

    /// The page's title, on the Refresh strip where it has one, else at `r`'s top; what is left
    /// of `r` under it.
    pub fn title(&mut self, mark: &str, text: &str, r: Rect) -> Rect {
        let k = self.k();
        if self.strip.w > 0.0 {
            self.titled(self.strip.x, self.strip.y + 3.0 * k, mark, text);
            return r;
        }
        self.titled(r.x, r.y, mark, text);
        Rect::new(r.x, r.y + 24.0 * k, r.w, r.h - 24.0 * k)
    }

    /// Dim words from `x`, `y`, wrapped at `w`; where they end.
    pub fn para(&mut self, x: f32, mut y: f32, w: f32, text: &str) -> f32 {
        for l in self.p.wrap(&self.st.dim, text, w) {
            self.p.text(&self.st.dim, x, y, &l);
            y += 16.0 * self.p.scale;
        }
        y
    }

    /// Sends the command `text` as if the player typed it.
    pub fn say(&mut self, text: String) {
        let now = self.now();
        self.asks.typed(now);
        self.out.chat.push(text);
    }

    /// One of the interface's own pieces in `r`.
    pub fn mark(&mut self, piece: &str, r: Rect) {
        if let Some(s) = self.p.piece(piece) {
            self.p.sprite(&s, r, 0xFFFF_FFFF);
        }
    }

    /// Asks for `want` now.
    pub fn want(&mut self, want: Want) {
        let now = self.now();
        self.asks.want(want, now);
    }

    /// Where nothing was read for `key` yet, says how it stands in the middle of `r`; `false`
    /// once it was read.
    pub fn unread(&mut self, key: Key, r: Rect) -> bool {
        if self.asks.read_at(key).is_some() {
            return false;
        }
        let (style, text) = match self.asks.state(key) {
            Reading::Reading => {
                kit::busy_text_in(
                    self.p,
                    &self.st.dim,
                    r,
                    Align::Centre,
                    self.ctx.time,
                    "Reading",
                );
                return true;
            }
            Reading::Failed(why) => (self.st.dim.colour(RED), why.to_owned()),
            Reading::None | Reading::At(_) => (self.st.dim, "Not read yet".to_owned()),
        };
        self.cut(&style, r, Align::Centre, &text);
        true
    }
}

/// A card on the Overview.
#[derive(Debug, Clone, Default)]
pub struct Card {
    pub title: &'static str,
    /// One of the interface's own pieces.
    pub mark: &'static str,
    /// The card's large value.
    pub big: Option<String>,
    /// Full from 0 to 1, under the large value.
    pub gauge: Option<f32>,
    /// Each row's name and value; a name alone stands across the card.
    pub rows: Vec<(String, String)>,
    /// Dim words under the rows.
    pub note: Option<String>,
    /// The buttons along its foot, at most two.
    pub buttons: Vec<(&'static str, Press)>,
}

/// What a card's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Turns to a page.
    Go(Page),
    /// The module's own, by its number ([`Server::pressed`]).
    Own(u32),
}

/// How far the shell's own lists are scrolled.
#[derive(Debug, Default)]
pub struct Scrolls {
    rules: f32,
    differs: f32,
    commands: f32,
    overview: f32,
}

/// How long ago `seconds` were, for "Updated".
#[must_use]
pub fn ago(seconds: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let s = seconds.max(0.0) as u64;
    let many = |n: u64, unit: &str| {
        let end = if n == 1 { "" } else { "s" };
        format!("{n} {unit}{end} ago")
    };
    match s {
        0..=9 => "just now".to_owned(),
        10..=59 => many(s, "second"),
        60..=3599 => many(s / 60, "minute"),
        _ => many(s / 3600, "hour"),
    }
}

/// The room the longest time of [`ago`] takes in `style`.
#[must_use]
pub fn ago_room(p: &mut Painter<'_>, style: &TextStyle) -> f32 {
    // Zero is as wide as any digit.
    ["00 seconds ago", "00 minutes ago", "000 hours ago"]
        .iter()
        .map(|t| p.measure(style, t))
        .fold(0.0, f32::max)
}

/// The inside of a card at `r`.
#[must_use]
pub fn inside(r: Rect, k: f32) -> Rect {
    Rect::new(
        r.x + 14.0 * k,
        r.y + 12.0 * k,
        r.w - 28.0 * k,
        r.h - 24.0 * k,
    )
}

/// The room a scrolling list's bar takes along its right edge, with a gap, when it has one.
#[must_use]
pub fn bar_room(p: &Painter<'_>, area: Rect, content: f32) -> f32 {
    if content <= area.h {
        return 0.0;
    }
    (kit::scrollbar_width(p).unwrap_or(10.0) + 6.0) * p.scale
}

impl ServerWindow {
    /// The window's body.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        typing: &mut u32,
        tip: &mut Option<(String, Vec<String>)>,
        out: &mut Outcome,
    ) {
        let Some(mut server) = self.server.take() else {
            return;
        };
        let k = p.scale;
        let now = ctx.time;
        let own = server.tabs();
        let tabs: Vec<Tab> = std::iter::once(OVERVIEW)
            .chain(own.iter().copied())
            .chain([SERVER])
            .collect();
        let names: Vec<&'static str> = tabs.iter().map(|t| t.name).collect();
        let last = tabs.len() - 1;
        let mut at = match self.page {
            Page::Overview => 0,
            Page::Own(i) => (i + 1).min(last),
            Page::Server => last,
        };
        // The tabs overlap each other a little, which the row's width makes up.
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of tabs.
        let overlap = 4.0 * k * last as f32;
        let row = Rect::new(body.x, body.y, body.w + overlap, 26.0 * k);
        let page = Rect::new(body.x, row.bottom(), body.w, body.bottom() - row.bottom());
        let before = at;
        kit::tabs_filling_on_marked(
            p,
            ctx,
            row,
            kit::window_page(p, page),
            &names,
            &mut at,
            &mut |p: &mut Painter<'_>, i: usize, r: Rect, colour: u32| {
                if let Some(s) = p.piece(tabs[i].mark) {
                    p.sprite(&s, r, colour);
                }
            },
        );
        self.tabs_drawn = names;
        self.page = match at {
            0 => Page::Overview,
            i if i == last => Page::Server,
            i => Page::Own(i - 1),
        };
        let wants = server.wants(self.page);
        if at != before {
            for want in &wants {
                self.asks.want(want.clone(), now);
            }
        }
        let mut inner = Rect::new(
            page.x + 10.0 * k,
            page.y + 10.0 * k,
            page.w - 20.0 * k,
            page.h - 18.0 * k,
        );
        let mut v = View {
            st: Styles::of(ctx),
            strip: Rect::new(inner.x, inner.y, 0.0, 0.0),
            p,
            ctx,
            state,
            out,
            asks: &mut self.asks,
            typing,
            tip,
            go: None,
        };
        if !wants.is_empty() {
            let strip = Rect::new(inner.x, inner.y, inner.w, STRIP * k);
            inner = Rect::new(
                inner.x,
                strip.bottom(),
                inner.w,
                inner.bottom() - strip.bottom(),
            );
            refresh_strip(&mut v, strip, &wants);
        }
        match self.page {
            Page::Overview => overview(&mut v, server.as_mut(), &mut self.scroll, inner),
            Page::Own(i) => server.page(i, &mut v, inner),
            Page::Server => server_page(&mut v, server.about(), &mut self.scroll, inner),
        }
        let go = v.go;
        self.server = Some(server);
        if let Some(page) = go {
            self.show(page, now);
        }
    }
}

/// Refresh at the right of `r`, and before it when what the page shows was read. A server that
/// makes the player wait between two reads has the button count the seconds.
fn refresh_strip(v: &mut View<'_, '_, '_>, r: Rect, wants: &[Want]) {
    let k = v.k();
    let now = v.now();
    let b = Rect::new(r.right() - 88.0 * k, r.y, 88.0 * k, 24.0 * k);
    let busy = v.asks.busy();
    let wait = wants
        .iter()
        .map(|w| v.asks.wait(w.key(), now))
        .fold(f64::INFINITY, f64::min);
    let label = match busy {
        Some(_) => String::new(),
        None if wait > 0.0 => format!("Wait {:.0}s", wait.ceil()),
        None => "Refresh".to_owned(),
    };
    if kit::button(v.p, v.ctx, b, &label, busy.is_none() && wait <= 0.0) {
        for w in wants {
            v.want(w.clone());
        }
    }
    if let Some(reads) = busy {
        kit::busy_text_in(v.p, &v.st.small, b, Align::Centre, now, "Reading");
        if v.ctx.over_quiet(&b) {
            *v.tip = Some((reads.to_owned(), Vec::new()));
        }
    }
    let said = Rect::new(b.x - 300.0 * k, r.y, 290.0 * k, 24.0 * k);
    v.strip = Rect::new(r.x, r.y, (said.x - r.x).max(0.0), 24.0 * k);
    let failed = wants.iter().find_map(|w| match v.asks.state(w.key()) {
        Reading::Failed(why) => Some(why.to_owned()),
        _ => None,
    });
    if let Some(why) = failed {
        let style = v.st.small.colour(RED);
        v.cut(&style, said, Align::Right, &why);
        return;
    }
    // The age is that of the oldest of what the page shows.
    let oldest = wants
        .iter()
        .filter_map(|w| v.asks.read_at(w.key()))
        .fold(f64::INFINITY, f64::min);
    let text = if oldest.is_finite() {
        format!("Updated {}", ago(now - oldest))
    } else {
        "Not read yet".to_owned()
    };
    v.p.text_in(&v.st.small, said, Align::Right, &text);
}

fn overview(v: &mut View<'_, '_, '_>, server: &mut dyn Server, scroll: &mut Scrolls, r: Rect) {
    let k = v.k();
    let cards = server.cards(v.state, v.asks);
    if cards.is_empty() {
        about_card(v, server.about(), scroll, r);
        return;
    }
    let gap = GAP * k;
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of cards.
    let w = (r.w - gap * (CARDS_ACROSS - 1) as f32) / CARDS_ACROSS as f32;
    let h = CARD_H * k;
    let mut pressed = None;
    let mut bottom = r.y;
    for (i, card) in cards.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of cards.
        let at = Rect::new(
            r.x + (w + gap) * (i % CARDS_ACROSS) as f32,
            r.y + (h + gap) * (i / CARDS_ACROSS) as f32,
            w,
            h,
        );
        bottom = at.bottom() + gap;
        if let Some(does) = draw_card(v, card, at) {
            pressed = Some(does);
        }
    }
    let rest = Rect::new(r.x, bottom, r.w, r.bottom() - bottom);
    if rest.h > 0.0 {
        server.under_cards(v, rest);
    }
    match pressed {
        Some(Press::Go(page)) => v.go = Some(page),
        Some(Press::Own(which)) => server.pressed(which, v),
        None => {}
    }
}

/// `card` in `r`; what its button pressed does.
fn draw_card(v: &mut View<'_, '_, '_>, card: &Card, r: Rect) -> Option<Press> {
    let k = v.k();
    kit::card(v.p, r);
    let c = inside(r, k);
    v.titled(c.x, c.y, card.mark, card.title);
    let foot = if card.buttons.is_empty() {
        c.bottom()
    } else {
        c.bottom() - 28.0 * k
    };
    let st = v.st;
    let mut y = c.y + 24.0 * k;
    if let Some(big) = &card.big {
        v.cut(&st.big, Rect::new(c.x, y, c.w, 26.0 * k), Align::Left, big);
        y += 28.0 * k;
    }
    if let Some(full) = card.gauge {
        kit::gauge(
            v.p,
            Rect::new(c.x, y, c.w, 10.0 * k),
            full.clamp(0.0, 1.0),
            GOLD,
        );
        y += 16.0 * k;
    }
    let line = 17.0 * k;
    for (name, value) in &card.rows {
        if y + line > foot + k {
            break;
        }
        let value_w = v.p.measure(&st.text, value).min(c.w * 0.6);
        let name_w = if value.is_empty() {
            c.w
        } else {
            c.w - value_w - 8.0 * k
        };
        v.cut(&st.dim, Rect::new(c.x, y, name_w, line), Align::Left, name);
        if !value.is_empty() {
            let at = Rect::new(c.right() - value_w, y, value_w, line);
            v.cut(&st.text, at, Align::Right, value);
        }
        y += line;
    }
    if let Some(note) = &card.note {
        y += 3.0 * k;
        for l in v.p.wrap(&st.small, note, c.w) {
            if y + 14.0 * k > foot + k {
                break;
            }
            v.p.text(&st.small, c.x, y, &l);
            y += 14.0 * k;
        }
    }
    let mut does = None;
    let mut right = c.right();
    for (label, press) in card.buttons.iter().rev() {
        let w = (kit::button_label_width(v.p, label) + 20.0 * k).max(84.0 * k);
        let b = Rect::new(right - w, c.bottom() - 24.0 * k, w, 24.0 * k);
        right = b.x - 8.0 * k;
        if kit::button(v.p, v.ctx, b, label, true) {
            does = Some(*press);
        }
    }
    does
}

/// The server's name, what it says of itself and its links, from `r`'s top; where they end.
fn heading(v: &mut View<'_, '_, '_>, about: &About, r: Rect) -> f32 {
    let k = v.k();
    v.titled(r.x, r.y, "icon.globe", about.name);
    let mut y = r.y + 24.0 * k;
    for l in v.p.wrap(&v.st.text, about.summary, r.w) {
        v.p.text(&v.st.text, r.x, y, &l);
        y += 17.0 * k;
    }
    if about.links.is_empty() {
        return y + 8.0 * k;
    }
    y += 6.0 * k;
    let mut x = r.x;
    for (label, url) in about.links {
        let w = (kit::button_label_width(v.p, label) + 24.0 * k).max(96.0 * k);
        let b = Rect::new(x, y, w, 26.0 * k);
        x = b.right() + 8.0 * k;
        // The browser is asked about first, as for a link in the chat.
        if kit::button(v.p, v.ctx, b, label, true) {
            v.out
                .requests
                .push(pyreal_client_contract::UiRequest::ChatLinkClicked(
                    (*url).to_owned(),
                ));
        }
        if v.ctx.over_quiet(&b) {
            *v.tip = Some(((*label).to_owned(), vec![(*url).to_owned()]));
        }
    }
    y + 36.0 * k
}

/// The Overview of a server whose module gives no cards.
fn about_card(v: &mut View<'_, '_, '_>, about: &About, scroll: &mut Scrolls, r: Rect) {
    let k = v.k();
    let bottom = heading(v, about, r);
    let rest = Rect::new(r.x, bottom, r.w, r.bottom() - bottom);
    if !about.differs.is_empty() {
        let rows = about.differs.iter().map(|(a, b)| (*a, *b));
        rows_card(
            v,
            "How This Server Differs",
            rows,
            &mut scroll.overview,
            rest,
        );
    } else if !about.commands.is_empty() {
        let text = "Select the Server tab for this server's commands.";
        v.p.text(&v.st.dim, rest.x, rest.y + 4.0 * k, text);
    }
}

/// A card titled `title` of rows, each a name and its words, scrolled in `offset`. A row with no
/// name has its words across the card.
fn rows_card<'a>(
    v: &mut View<'_, '_, '_>,
    title: &str,
    rows: impl Iterator<Item = (&'a str, &'a str)>,
    offset: &mut f32,
    r: Rect,
) {
    let k = v.k();
    let line = 17.0 * k;
    kit::card(v.p, r);
    let c = inside(r, k);
    v.p.text(&v.st.head, c.x, c.y, title);
    let area = Rect::new(c.x, c.y + 24.0 * k, c.w, c.h - 24.0 * k);
    let name_w = area.w * 0.32;
    let room = area.w - 16.0 * k;
    let rows: Vec<(Vec<String>, Vec<String>)> = rows
        .map(|(name, words)| {
            let across = if name.is_empty() { room } else { room - name_w };
            (
                v.p.wrap(&v.st.dim, name, name_w - 10.0 * k),
                v.p.wrap(&v.st.text, words, across),
            )
        })
        .collect();
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines a row.
    let height = |(a, b): &(Vec<String>, Vec<String>)| line * a.len().max(b.len()) as f32 + 5.0 * k;
    let content: f32 = rows.iter().map(height).sum();
    let scrolled = kit::scroll(v.p, v.ctx, area, content, offset);
    v.p.list.push_clip(area);
    let mut y = area.y - scrolled;
    for row in &rows {
        let h = height(row);
        if y + h > area.y && y < area.bottom() {
            let named = !row.0.iter().all(String::is_empty);
            let x = if named { area.x + name_w } else { area.x };
            for (lines, style, x) in [(&row.0, &v.st.dim, area.x), (&row.1, &v.st.text, x)] {
                let mut at = y;
                for l in lines {
                    let r = Rect::new(x, at, area.right() - x, line);
                    v.p.text_in(style, r, Align::Left, l);
                    at += line;
                }
            }
        }
        y += h;
    }
    v.p.list.pop_clip();
}

/// The Server page: what the server says of itself, its links, rules and differences, and its
/// commands, each of which a click puts on the chat line.
fn server_page(v: &mut View<'_, '_, '_>, about: &About, scroll: &mut Scrolls, r: Rect) {
    let k = v.k();
    let mut y = heading(v, about, r);
    let rules = !about.rules.is_empty();
    let differs = !about.differs.is_empty();
    if rules || differs {
        let h = 170.0 * k;
        let gap = GAP * k;
        let w = if rules && differs {
            (r.w - gap) / 2.0
        } else {
            r.w
        };
        let mut at = Rect::new(r.x, y, w, h);
        if rules {
            let rows = about.rules.iter().map(|(a, b)| (*a, *b));
            rows_card(v, "Rules", rows, &mut scroll.rules, at);
            at.x += w + gap;
        }
        if differs {
            let rows = about.differs.iter().map(|(a, b)| (*a, *b));
            let title = "How This Server Differs";
            rows_card(v, title, rows, &mut scroll.differs, at);
        }
        y += h + 12.0 * k;
    }
    if about.commands.is_empty() {
        return;
    }
    v.titled(r.x, y, "menu.settings", "Commands");
    let says = "Select a command to put it in the chat bar.";
    let line = Rect::new(r.x, y, r.w, 18.0 * k);
    v.p.text_in(&v.st.small, line, Align::Right, says);
    y += 24.0 * k;
    commands(v, about, scroll, Rect::new(r.x, y, r.w, r.bottom() - y));
}

fn commands(v: &mut View<'_, '_, '_>, about: &About, scroll: &mut Scrolls, list: Rect) {
    let k = v.k();
    let line = 17.0 * k;
    kit::well(v.p, list);
    let inner = Rect::new(
        list.x + 4.0 * k,
        list.y + 4.0 * k,
        list.w - 8.0 * k,
        list.h - 8.0 * k,
    );
    let gold = v.st.text.colour(GOLD);
    let shown: Vec<(String, &str, &str)> = about
        .commands
        .iter()
        .map(|(name, usage, does)| {
            let whole = format!("{name} {usage}").trim_end().to_owned();
            (whole, *name, *does)
        })
        .collect();
    // The names' column is as wide as the longest of them, up to two fifths of the list.
    let widest = shown
        .iter()
        .map(|(whole, ..)| v.p.measure(&gold, whole))
        .fold(0.0_f32, f32::max);
    let name_w = (widest + 24.0 * k).clamp(150.0 * k, inner.w * 0.4);
    let words: Vec<Vec<String>> = shown
        .iter()
        .map(|(_, _, does)| v.p.wrap(&v.st.text, does, inner.w - name_w - 30.0 * k))
        .collect();
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines a row.
    let height = |l: &Vec<String>| line * l.len().max(1) as f32 + 8.0 * k;
    let content: f32 = words.iter().map(height).sum();
    let offset = kit::scroll(v.p, v.ctx, inner, content, &mut scroll.commands);
    let bar = bar_room(v.p, inner, content);
    v.p.list.push_clip(inner);
    let mut y = inner.y - offset;
    for (i, ((whole, name, _), lines)) in shown.iter().zip(&words).enumerate() {
        let row = Rect::new(inner.x, y, inner.w - bar, height(lines));
        y += row.h;
        if row.bottom() < inner.y || row.y > inner.bottom() {
            continue;
        }
        if i % 2 == 1 {
            v.p.fill(row, 0x10FF_FFFF);
        }
        if v.ctx.over(&row) && v.ctx.over(&inner) {
            v.p.fill(row, 0x20FF_FFFF);
            if v.ctx.input.clicked(&row) {
                v.out.chat_prefill = Some(format!("{name} "));
            }
        }
        let at = Rect::new(row.x + 8.0 * k, row.y + 4.0 * k, name_w - 16.0 * k, line);
        v.cut(&gold, at, Align::Left, whole);
        let mut at = row.y + 4.0 * k;
        for l in lines {
            let r = Rect::new(row.x + name_w, at, row.w - name_w, line);
            v.p.text_in(&v.st.text, r, Align::Left, l);
            at += line;
        }
    }
    v.p.list.pop_clip();
}
