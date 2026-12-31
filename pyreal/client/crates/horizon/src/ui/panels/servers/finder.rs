//! The fellowship finder a server's list fills, in the Social window for a character in no
//! fellowship: the fellowships listed, Refresh, and Join. A server gives its list's ask, how the
//! answer reads and how one joins as a [`Finder`] in its [`About`](super::About).
//!
//! The list is asked for when the finder comes up and on Refresh, and joining takes the player's
//! click. DreamWeave has its own ([`crate::ui::panels::fellowship_tools`]).

use pyreal_client_contract::UiRequest;

use super::asks::{Reading, Want};
use super::shell::{ago, Styles, View, RED};
use super::ServerWindow;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter};
use crate::ui::panels::Windows;
use crate::ui::quiet::ServerAsk;
use crate::ui::Outcome;

const NAME_FIELD: u32 = 0x0D58_0003;
/// How tall a row of the list and a button along its foot are, in layout units.
const ROW_H: f32 = 38.0;
const BUTTON_H: f32 = 30.0;

/// A fellowship the server lists.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listed {
    pub name: String,
    /// Who leads it; empty where the server does not say.
    pub leader: String,
    /// Its members, and the most it holds, where the server says.
    pub members: Option<(usize, usize)>,
    /// Where it is, in words.
    pub place: String,
    /// More of it in words, such as whether anyone may join.
    pub note: String,
    /// It takes no more members.
    pub full: bool,
}

/// How a server's fellowships are found and joined.
#[derive(Debug)]
pub struct Finder {
    /// The ask that lists them.
    pub ask: &'static ServerAsk,
    /// Reads the answer; `None` where it is a refusal. No fellowship is an empty list.
    pub read: fn(&[String]) -> Option<Vec<Listed>>,
    /// The line that joins one, or asks to: a command or a tell.
    pub join: fn(fellowship: &Listed, player: &str) -> String,
    /// What Join does, for its tooltip.
    pub join_does: &'static str,
    /// Whether joining needs the name of a player in it, which the player types where the list
    /// has no leader.
    pub by_player: bool,
}

/// The finder's list, and the player's choice in it.
#[derive(Debug, Default)]
pub struct Found {
    /// The fellowships last listed.
    pub rows: Option<Vec<Listed>>,
    pub chosen: Option<usize>,
    /// A player of the fellowship chosen, as typed.
    pub player: String,
    scroll: f32,
    /// When it was last drawn: drawn again after a while, it is asked for anew.
    seen: Option<f64>,
    /// What was drawn this frame, for tests: each line, and each control with its place.
    pub texts: Vec<String>,
    pub controls: Vec<(String, Rect)>,
}

/// A character's name as typed, without what no name has: a command may put it in quotes.
#[must_use]
pub fn name(text: &str) -> String {
    let kept = |c: &char| c.is_alphabetic() || matches!(c, ' ' | '\'' | '-' | '+');
    let kept: String = text.chars().filter(kept).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Found {
    /// Takes the list's answer; `false` where it is a refusal.
    pub(super) fn answered(&mut self, finder: &Finder, lines: &[String]) -> bool {
        let rows = (finder.read)(lines);
        let read = rows.is_some();
        if read {
            // The one chosen stays chosen while it is listed.
            let was = self.chosen.take().and_then(|i| self.rows.as_ref()?.get(i));
            let name = was.map(|f| f.name.clone());
            self.rows = rows;
            let rows = self.rows.iter().flatten();
            self.chosen = rows
                .zip(0..)
                .find_map(|(f, i)| (Some(&f.name) == name.as_ref()).then_some(i));
        }
        read
    }

    fn draw(&mut self, v: &mut View<'_, '_, '_>, finder: &Finder, r: Rect) {
        let k = v.k();
        let now = v.now();
        self.texts.clear();
        self.controls.clear();
        let want = Want::new(finder.ask);
        if self.seen.is_none_or(|t| now - t > 1.0) {
            v.want(want.clone());
        }
        self.seen = Some(now);
        let head = Rect::new(r.x + 8.0 * k, r.y, r.w - 16.0 * k, 18.0 * k);
        let dim = v.st.dim;
        let caption = "Fellowships";
        v.p.text_in(&dim, head, Align::Left, caption);
        self.texts.push(caption.to_owned());
        let reading = v.asks.reading(want.key());
        if reading {
            kit::busy_text_in(v.p, &dim, head, Align::Right, now, "Reading");
        } else if let Reading::Failed(why) = v.asks.state(want.key()) {
            let why = why.to_owned();
            let at = Rect::new(head.x + head.w * 0.45, head.y, head.w * 0.55, head.h);
            v.cut(&dim.colour(RED), at, Align::Right, &why);
            self.texts.push(why);
        } else if let Some(at) = v.asks.read_at(want.key()) {
            let age = format!("Updated {}", ago(now - at));
            v.p.text_in(&dim, head, Align::Right, &age);
        }
        let foot = r.bottom() - BUTTON_H * k;
        let top = r.y + 22.0 * k;
        let list = Rect::new(r.x, top, r.w, (foot - 8.0 * k - top).max(0.0));
        self.list(v, list, reading);
        self.foot(v, finder, Rect::new(r.x, foot, r.w, BUTTON_H * k));
    }

    fn list(&mut self, v: &mut View<'_, '_, '_>, r: Rect, reading: bool) {
        let k = v.k();
        let rows: &[Listed] = self.rows.as_deref().unwrap_or_default();
        let empty = match &self.rows {
            None if reading => None,
            None => Some("Select Refresh to list the fellowships."),
            Some(rows) if rows.is_empty() => Some("No fellowship can be joined right now."),
            Some(_) => None,
        };
        if let Some(text) = empty {
            v.p.text(&v.st.dim, r.x + 8.0 * k, r.y + 4.0 * k, text);
            self.texts.push(text.to_owned());
        }
        let pitch = (ROW_H + 2.0) * k;
        let scroller = kit::ScrollList::begin(v.p, v.ctx, r, rows.len(), pitch, &mut self.scroll);
        for (i, f) in rows.iter().enumerate() {
            let Some(row) = scroller.row(i, ROW_H * k) else {
                continue;
            };
            let on = self.chosen == Some(i);
            if on || v.ctx.input.hover(&row) {
                crate::ui::pregame::list_highlight(v.p, row, on);
            }
            let count = match f.members {
                Some((n, most)) => format!("{n} of {most}"),
                None if f.full => "Full".to_owned(),
                None => String::new(),
            };
            let led = (!f.leader.is_empty()).then(|| format!("Led by {}", f.leader));
            let facts = [led.unwrap_or_default(), f.place.clone(), f.note.clone()];
            let facts: Vec<String> = facts.into_iter().filter(|s| !s.is_empty()).collect();
            let facts = facts.join("  ·  ");
            let (text, dim) = (v.st.text, v.st.dim);
            let inner = Rect::new(
                row.x + 8.0 * k,
                row.y + 2.0 * k,
                row.w - 16.0 * k,
                row.h - 4.0 * k,
            );
            let count_w = v.p.measure(&dim, &count) + 8.0 * k;
            v.p.text_in(&dim, inner, Align::Right, &count);
            let half = Rect::new(inner.x, inner.y, inner.w - count_w, inner.h / 2.0);
            v.cut(&text, half, Align::Left, &f.name);
            let under = Rect::new(half.x, half.bottom(), half.w, half.h);
            v.cut(&dim, under, Align::Left, &facts);
            self.texts.push(format!("{} | {facts} | {count}", f.name));
            self.controls.push((f.name.clone(), row));
            if v.ctx.over(&row) && v.ctx.input.clicked(&row) {
                self.chosen = Some(i);
                self.player.clear();
            }
        }
        scroller.end(v.p, v.ctx);
    }

    fn foot(&mut self, v: &mut View<'_, '_, '_>, finder: &Finder, r: Rect) {
        let k = v.k();
        let now = v.now();
        let bw = 96.0 * k;
        let refresh = Rect::new(r.x, r.y, bw, r.h);
        let want = Want::new(finder.ask);
        let wait = v.asks.wait(want.key(), now);
        let label = if wait > 0.0 {
            format!("Wait {:.0}s", wait.ceil())
        } else {
            "Refresh".to_owned()
        };
        let free = wait <= 0.0 && !v.asks.reading(want.key());
        if kit::button(v.p, v.ctx, refresh, &label, free) {
            v.want(want);
        }
        self.controls.push((label, refresh));
        let join = Rect::new(r.right() - bw, r.y, bw, r.h);
        let rows = self.rows.as_deref().unwrap_or_default();
        let chosen = self.chosen.and_then(|i| rows.get(i));
        let typed = finder.by_player && chosen.is_some_and(|f| f.leader.is_empty());
        if typed {
            let label = "Player in It";
            let dim = v.st.dim;
            let lw = v.p.measure(&dim, label);
            let x = refresh.right() + 16.0 * k;
            v.p.text_in(&dim, Rect::new(x, r.y, lw, r.h), Align::Left, label);
            let x = x + lw + 8.0 * k;
            let field = Rect::new(x, r.y, (join.x - 8.0 * k - x).max(0.0), r.h);
            kit::text_box(v.p, v.ctx, field, &mut self.player, v.typing, NAME_FIELD);
            self.controls.push((label.to_owned(), field));
        }
        let player = match chosen {
            Some(f) if !typed => f.leader.clone(),
            _ => name(&self.player),
        };
        let why_not = match chosen {
            None => Some("Select a fellowship to join."),
            Some(f) if f.full || f.members.is_some_and(|(n, most)| n >= most) => {
                Some("That fellowship is full.")
            }
            Some(_) if typed && player.is_empty() => {
                Some("Type the name of a player in the fellowship.")
            }
            Some(_) => None,
        };
        if kit::button(v.p, v.ctx, join, "Join", why_not.is_none()) {
            if let Some(f) = chosen {
                let text = (finder.join)(f, &player);
                v.asks.typed(now);
                let sent = UiRequest::ChatLineOnBehalf { text, window: 0 };
                v.out.requests.push(sent);
            }
        }
        self.controls.push(("Join".to_owned(), join));
        if v.ctx.input.hover(&join) {
            let says = why_not.unwrap_or(finder.join_does);
            *v.tip = Some(("Join".to_owned(), vec![says.to_owned()]));
        }
    }
}

impl ServerWindow {
    /// The finder of the server the session is on, where it has one.
    #[must_use]
    pub fn finder(&self) -> Option<&'static Finder> {
        let about = self.server.as_ref().filter(|_| self.offered)?.about();
        about.finder
    }
}

impl Windows {
    /// The server's finder over `r`, for a character in no fellowship; `false` where the server
    /// has none.
    pub(in crate::ui::panels) fn server_finder(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        out: &mut Outcome,
    ) -> bool {
        let Some(finder) = self.server_window.finder() else {
            return false;
        };
        let mut tip = None;
        let mut v = View {
            st: Styles::of(ctx),
            strip: Rect::new(r.x, r.y, 0.0, 0.0),
            p,
            ctx,
            state,
            out,
            asks: &mut self.server_window.asks,
            typing: &mut self.typing_field,
            tip: &mut tip,
            go: None,
        };
        self.server_window.found.draw(&mut v, finder, r);
        if tip.is_some() {
            self.tip = tip;
        }
        true
    }
}
