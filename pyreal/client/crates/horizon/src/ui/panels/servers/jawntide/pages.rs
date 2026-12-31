//! What JawnTide's pages are drawn with: a table, a form's dropdowns, and the words for times and
//! for what was heard.

use super::arena::{Kind, News};
use super::towns::{Battle, Outcome};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::dreamweave::mule::when;
use crate::ui::panels::servers::shell::{bar_room, View};

mod arena;
mod bank;
mod mule;
mod overview;
mod towns;

/// A row's height in a list, and in one with a button on its rows.
const ROW: f32 = 21.0;
const BUTTON_ROW: f32 = 25.0;
/// The ground of a row that is the player's own.
const OWN: u32 = 0x40C8_A862;

/// What the pages keep of their own between frames.
#[derive(Debug, Default)]
pub(super) struct Ui {
    pub lists: Lists,
    news: f32,
    matches: f32,
    ladder: f32,
    battles: f32,
    guests: f32,
    guest: String,
    /// The buttons drawn this frame, by their words, for tests.
    pub controls: Vec<(String, Rect)>,
}

impl Ui {
    /// A button of the page's; `true` when it was pressed.
    fn button(&mut self, v: &mut View<'_, '_, '_>, r: Rect, label: &str, enabled: bool) -> bool {
        self.controls.push((label.to_owned(), r));
        kit::button(v.p, v.ctx, r, label, enabled)
    }
}

/// A form's open dropdown list.
#[derive(Debug)]
struct Open {
    id: u32,
    anchor: Rect,
    names: Vec<&'static str>,
    at: usize,
    top: usize,
}

/// The dropdowns of a form, one open at a time over all the rest.
#[derive(Debug, Default)]
pub(super) struct Lists {
    open: Option<Open>,
    /// What was chosen, until its box is drawn again.
    chosen: Option<(u32, usize)>,
}

impl Lists {
    /// Before the form: an open list takes the presses over it. What [`Self::end`] is given.
    fn begin(&mut self, v: &mut View<'_, '_, '_>) -> usize {
        let before = v.ctx.input.occluders.len();
        if let Some(o) = &self.open {
            if kit::dropdown_dismissed(v.p, v.ctx, o.anchor, o.names.len()) {
                self.open = None;
            } else {
                let list = kit::dropdown_list_rect(v.p, o.anchor, o.names.len());
                v.ctx.input.occluders.push(list);
            }
        }
        before
    }

    /// The box of dropdown `id` in `r`; the place of a name just chosen from its list.
    fn choice(
        &mut self,
        v: &mut View<'_, '_, '_>,
        id: u32,
        r: Rect,
        names: &[&'static str],
        at: usize,
    ) -> Option<usize> {
        if let Some((_, i)) = self.chosen.take_if(|(of, _)| *of == id) {
            return Some(i);
        }
        let open = self.open.as_ref().is_some_and(|o| o.id == id);
        let shown = names.get(at).copied().unwrap_or_default();
        if kit::dropdown_box(v.p, v.ctx, r, shown, open, true) {
            self.open = (!open).then(|| Open {
                id,
                anchor: r,
                names: names.to_vec(),
                at,
                top: 0,
            });
        } else if let Some(o) = self.open.as_mut().filter(|o| o.id == id) {
            o.anchor = r;
        }
        None
    }

    /// After the form: draws the open list over it.
    fn end(&mut self, v: &mut View<'_, '_, '_>, before: usize) {
        v.ctx.input.occluders.truncate(before);
        let Some(o) = &mut self.open else {
            return;
        };
        let picked = kit::dropdown_list(v.p, v.ctx, o.anchor, &o.names, o.at, &mut o.top);
        if let Some(i) = picked {
            self.chosen = Some((o.id, i));
            self.open = None;
        }
    }
}

/// A table's column: its heading, its share of the width and how it is set.
type Column = (&'static str, f32, Align);

/// Draws a table's row: its number, its cells and whether it is wholly in view.
type EachRow<'a> = dyn FnMut(&mut View<'_, '_, '_>, usize, &[Rect], bool) + 'a;

/// How far apart a table's columns stand.
const COLUMN_GAP: f32 = 10.0;

/// A table in `r` of `count` rows `row_h` high, scrolled in `offset`. `each` draws a row.
fn table(
    v: &mut View<'_, '_, '_>,
    r: Rect,
    columns: &[Column],
    (count, row_h): (usize, f32),
    offset: &mut f32,
    each: &mut EachRow<'_>,
) {
    let k = v.k();
    kit::well(v.p, r);
    let inner = Rect::new(r.x + 6.0 * k, r.y + 4.0 * k, r.w - 12.0 * k, r.h - 8.0 * k);
    let head = ROW * k;
    let area = Rect::new(inner.x, inner.y + head, inner.w, inner.h - head);
    #[allow(clippy::cast_precision_loss)] // LINT-OK: tens of rows.
    let content = row_h * count as f32;
    let scrolled = kit::scroll(v.p, v.ctx, area, content, offset);
    let w = inner.w - bar_room(v.p, area, content) - 8.0 * k;
    let shares: f32 = columns.iter().map(|c| c.1).sum();
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of columns.
    let room = w - COLUMN_GAP * k * columns.len().saturating_sub(1) as f32;
    let cells = |y: f32, h: f32| -> Vec<Rect> {
        let mut x = inner.x + 4.0 * k;
        let cell = |c: &Column| {
            let at = Rect::new(x, y, room * c.1 / shares, h);
            x = at.right() + COLUMN_GAP * k;
            at
        };
        columns.iter().map(cell).collect()
    };
    let st = v.st;
    for (c, at) in columns.iter().zip(cells(inner.y, head)) {
        v.cut(&st.small, at, c.2, c.0);
    }
    v.p.list.push_clip(area);
    let mut y = area.y - scrolled;
    for i in 0..count {
        if y + row_h > area.y && y < area.bottom() {
            if i % 2 == 0 {
                let ground = Rect::new(inner.x, y, w + 8.0 * k, row_h);
                v.p.fill(ground, 0x10FF_FFFF);
            }
            let whole = y >= area.y - 1.0 && y + row_h <= area.bottom() + 1.0;
            each(v, i, &cells(y, row_h), whole);
        }
        y += row_h;
    }
    v.p.list.pop_clip();
}

/// The ground of a table's row that is the player's own, from its cells.
fn own_row(v: &mut View<'_, '_, '_>, cells: &[Rect]) {
    if let [first, .., last] = cells {
        let k = v.k();
        let x = first.x - 4.0 * k;
        let r = Rect::new(x, first.y, last.right() + 4.0 * k - x, first.h);
        v.p.fill(r, OWN);
    }
}

/// `text` dim in the middle of an empty list in `r`.
fn empty(v: &mut View<'_, '_, '_>, r: Rect, text: &str) {
    kit::well(v.p, r);
    let style = v.st.dim;
    v.cut(&style, r, Align::Centre, text);
}

/// A bar across `r`'s top saying `text`, marked in `colour`; what is left of `r` under it.
fn notice(v: &mut View<'_, '_, '_>, r: Rect, text: &str, colour: u32) -> Rect {
    let k = v.k();
    let bar = Rect::new(r.x, r.y, r.w, 24.0 * k);
    v.p.fill(bar, 0x18FF_FFFF);
    v.p.fill(Rect::new(bar.x, bar.y, 2.0 * k, bar.h), colour);
    let words = Rect::new(bar.x + 10.0 * k, bar.y, bar.w - 16.0 * k, bar.h);
    let style = v.st.text;
    v.cut(&style, words, Align::Left, text);
    let y = bar.bottom() + 8.0 * k;
    Rect::new(r.x, y, r.w, r.bottom() - y)
}

/// `n` with its thousands apart.
fn commas(n: i64) -> String {
    let digits = crate::ui::hud::grouped(n.unsigned_abs());
    if n < 0 {
        format!("-{digits}")
    } else {
        digits
    }
}

/// `n` players, in words.
fn players(n: u32) -> String {
    format!("{n} player{}", if n == 1 { "" } else { "s" })
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: not below zero.
fn whole(seconds: f64) -> u64 {
    seconds.max(0.0) as u64
}

/// A short span for a table: `4m 10s`, `1h 2m`.
fn short(seconds: f64) -> String {
    let s = whole(seconds);
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m {s}s"),
        (h, m, _) => format!("{h}h {m}m"),
    }
}

/// A span in words, to the minute: `1 hour 33 minutes`.
fn lasting(seconds: f64) -> String {
    let minutes = whole((seconds / 60.0).ceil());
    let many = |n: u64, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    match (minutes / 60, minutes % 60) {
        (0, m) => many(m, "minute"),
        (h, 0) => many(h, "hour"),
        (h, m) => format!("{} {}", many(h, "hour"), many(m, "minute")),
    }
}

/// The time of day something heard at `at` came, the interface's clock standing at `now`.
fn clock(state: &GameState, now: f64, at: f64) -> String {
    let wall = i64::try_from(state.wall).unwrap_or(0);
    let then = wall - i64::try_from(whole(now - at)).unwrap_or(0);
    let said = when(then, wall, i64::from(state.utc_offset));
    said.trim_start_matches("Today ").to_owned()
}

/// Another player's send into the bank, told as news; `None` for every other line.
pub(super) fn received(line: &str) -> Option<String> {
    let (what, _) = line.split_once(" to your bank. Bank balance: ")?;
    what.contains(" sent ")
        .then(|| format!("{} to your bank.", what.trim()))
}

/// What an announcement of the arena's tells.
pub(super) fn arena_words(news: &News) -> String {
    let named = |kind: &Option<Kind>| kind.map_or("arena", Kind::label);
    match news {
        News::Queued(kind, n) => {
            let are = if *n == 1 { "is" } else { "are" };
            format!(
                "A player joined the {} queue. {} {are} waiting.",
                kind.label(),
                players(*n)
            )
        }
        News::Team(leader, n) => format!("{leader} queued a team of {n} for a group match."),
        News::Started {
            kind, players: who, ..
        } => format!("A match of {} began: {who}.", named(kind)),
        News::Won {
            winners,
            kind,
            losers,
            arena,
        } => format!(
            "{winners} won a match of {} against {losers} in {arena}.",
            named(kind)
        ),
    }
}

/// What an announcement of a battle tells. Allegiances go by their monarchs.
pub(super) fn battle_words(b: &Battle) -> String {
    let (town, attackers) = (b.town.name(), &b.attackers);
    match &b.outcome {
        Outcome::Began(Some(owner)) => {
            format!("{attackers}'s allegiance attacked {town}, which {owner} owns.")
        }
        Outcome::Began(None) => {
            format!("{attackers}'s allegiance attacked {town}, which has no owner.")
        }
        Outcome::Taken(Some(owner)) => {
            format!("{attackers}'s allegiance took {town} from {owner}.")
        }
        Outcome::Taken(None) => format!("{attackers}'s allegiance took {town}."),
        Outcome::Defended(owner) => {
            format!("{owner}'s allegiance defended {town} against {attackers}.")
        }
        Outcome::Unclaimed => {
            format!("{attackers}'s allegiance failed to take {town}, which still has no owner.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::panels::servers::jawntide::{arena, towns};

    #[test]
    fn spans_and_numbers_read_as_players_say_them() {
        assert_eq!(short(64.2), "1m 4s");
        assert_eq!(short(12.0), "12s");
        assert_eq!(short(3_725.0), "1h 2m");
        assert_eq!(lasting(5_605.0), "1 hour 34 minutes");
        assert_eq!(lasting(3_600.0), "1 hour");
        assert_eq!(lasting(20.0), "1 minute");
        assert_eq!(commas(-250_000), "-250,000");
    }

    #[test]
    fn what_is_heard_is_told_in_a_plain_sentence() {
        let arena = |line: &str| arena_words(&arena::news(line).expect("news"));
        assert_eq!(
            arena("A new player has queued for a 1v1 arena match. There is currently 1 player queued for 1v1"),
            "A player joined the 1v1 queue. 1 player is waiting."
        );
        assert_eq!(
            arena("Corvane just won a Tugak War arena event against Ondrick, Quillon in Pyramid"),
            "Corvane won a match of Tugak against Ondrick, Quillon in Pyramid."
        );
        let battle = |line: &str| battle_words(&towns::battle(line).expect("a battle"));
        assert_eq!(
            battle("The battle for ownership of Yaraq has ended.  Clan Tessaly Crow has slain the Governor of Yaraq.  Clan Tessaly Crow was victorious in their attack and are the new owners of Yaraq!"),
            "Tessaly Crow's allegiance took Yaraq."
        );
        assert_eq!(
            received("Ondrick sent 25 PK Trophies to your bank. Bank balance: 318.").as_deref(),
            Some("Ondrick sent 25 PK Trophies to your bank.")
        );
        assert_eq!(
            received("Sent 25 PK Trophies to Ondrick. Bank balance: 3."),
            None
        );
    }
}
