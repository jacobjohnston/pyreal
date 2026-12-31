//! The Leaderboards page the servers' windows share: the server's boards down the left, and the
//! one chosen as a table with the player's own place. A server gives its boards, and the patterns
//! its answers are read with, as [`Rules`]; its module keeps a [`Boards`].
//!
//! A board is asked for when it is chosen, when the page opens and on Refresh, and what was read
//! before stays shown with its age.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;

use super::asks::{Reading, Want};
use super::shell::{bar_room, View, RED};
use super::Heard;
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::quiet::ServerAsk;

/// A row's height in the lists, in layout units.
const ROW: f32 = 21.0;
/// The board list's width.
const LIST_W: f32 = 172.0;

/// A leaderboard. Its command is the ask's of the same place.
#[derive(Debug)]
pub struct Board {
    pub name: &'static str,
    /// The heading it stands under in the list, said once for each run of boards.
    pub group: &'static str,
    /// How its answer begins, or empty where the server's words for it are not known.
    pub heading: &'static str,
    /// The values' columns, in the order of the pattern's groups.
    pub columns: &'static [&'static str],
    /// What it lists, beside its name: "Top 25".
    pub lists: &'static str,
}

/// A server's leaderboards. The patterns are read over the answer's whole text, its messages a
/// line each, with `^` and `$` at each line's ends.
#[derive(Debug)]
pub struct Rules {
    pub boards: &'static [Board],
    pub ask: &'static ServerAsk,
    /// The line an answer begins with, on every board.
    pub heading: &'static str,
    /// A row: its `rank`, its `name`, its values `v1` to `v6`, and `you` where the server marks
    /// the player's own.
    pub row: &'static str,
    /// A line with the player's own place, in the same groups; empty where there is none.
    pub own: &'static str,
    /// Other lines that belong to an answer; empty where there are none.
    pub also: &'static str,
    /// The answer of a board with no one on it.
    pub none: &'static str,
    /// What the server says instead of a board; empty where nothing is known.
    pub refused: &'static str,
    /// What the player should know, under the table.
    pub note: &'static str,
    pub made: Made,
}

/// The patterns made, on first use.
#[derive(Debug)]
pub struct Made(OnceLock<Patterns>);

impl Made {
    #[must_use]
    pub const fn new() -> Self {
        Self(OnceLock::new())
    }
}

impl Default for Made {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
struct Patterns {
    heading: Option<Regex>,
    row: Option<Regex>,
    own: Option<Regex>,
    also: Option<Regex>,
    none: Option<Regex>,
    refused: Option<Regex>,
}

fn hits(pattern: Option<&Regex>, text: &str) -> bool {
    pattern.is_some_and(|p| p.is_match(text))
}

impl Rules {
    fn patterns(&self) -> &Patterns {
        let make = |p: &str| {
            let some = (!p.is_empty()).then(|| Regex::new(&format!("(?m){p}")));
            some.map(|r| r.expect("a leaderboard pattern")) // LINT-OK: each server's test reads with it.
        };
        self.made.0.get_or_init(|| Patterns {
            heading: make(self.heading),
            row: make(self.row),
            own: make(self.own),
            also: make(self.also),
            none: make(self.none),
            refused: make(self.refused),
        })
    }

    /// The boards' [`ServerAsk::answers`]: whether `text` belongs to the answer of board `which`
    /// after the messages `so_far`, and whether it ends it.
    #[must_use]
    pub fn answers(&self, text: &str, which: usize, so_far: &[String]) -> Option<bool> {
        let p = self.patterns();
        if hits(p.none.as_ref(), text) || hits(p.refused.as_ref(), text) {
            return Some(true);
        }
        let place = hits(p.own.as_ref(), text);
        if !so_far.iter().any(|l| hits(p.heading.as_ref(), l)) {
            let own = self.boards.get(which).map_or("", |b| b.heading);
            let begins = hits(p.heading.as_ref(), text) && text.trim_start().starts_with(own);
            // One message with the whole board in it ends it. The player's place may come first.
            let whole = begins.then(|| text.trim_end().contains('\n'));
            return whole.or(place.then_some(false));
        }
        let more = hits(p.row.as_ref(), text) || hits(p.also.as_ref(), text);
        (place || more).then_some(false)
    }
}

/// A row of a board.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Row {
    pub rank: u32,
    pub name: String,
    /// One for each of the board's columns.
    pub values: Vec<String>,
    pub you: bool,
}

/// A board as last read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Table {
    pub rows: Vec<Row>,
    /// The player's own place, where it is under those listed.
    pub own: Option<Row>,
}

/// Reads an answer for the player `you`; `None` where it holds no board.
#[must_use]
pub fn read(rules: &Rules, lines: &[String], you: &str) -> Option<Table> {
    let text = lines.join("\n");
    let p = rules.patterns();
    if !hits(p.heading.as_ref(), &text) && !hits(p.none.as_ref(), &text) {
        return None;
    }
    let row = |c: &regex::Captures<'_>| {
        let group = |g: &str| c.name(g).map(|m| m.as_str().trim().to_owned());
        let name = group("name").unwrap_or_default();
        let rank = group("rank").unwrap_or_default().replace(',', "");
        Row {
            rank: rank.parse().unwrap_or(0),
            you: c.name("you").is_some() || (!you.is_empty() && name == you),
            values: (1..=6).filter_map(|i| group(&format!("v{i}"))).collect(),
            name,
        }
    };
    let mut rows: Vec<Row> = p
        .row
        .iter()
        .flat_map(|r| r.captures_iter(&text))
        .map(|c| row(&c))
        .collect();
    let own = p.own.as_ref().and_then(|r| r.captures(&text));
    let mut own = own.map(|c| Row {
        you: true,
        ..row(&c)
    });
    // A player's own row after a gap in the ranks is under the list, not on it.
    let below = |rows: &[Row]| {
        let [.., before, last] = rows else {
            return false;
        };
        last.you && last.rank > before.rank + 1
    };
    if below(&rows) {
        own = rows.pop();
    }
    if own
        .as_ref()
        .is_some_and(|o| rows.iter().any(|r| r.you && r.rank == o.rank))
    {
        own = None;
    }
    Some(Table { rows, own })
}

/// A server's boards as this session has read them.
#[derive(Debug)]
pub struct Boards {
    rules: &'static Rules,
    /// The board shown.
    pub board: usize,
    tables: BTreeMap<usize, Table>,
    list: f32,
    scroll: f32,
    /// The boards' rows drawn this frame, for tests.
    pub rows_drawn: Vec<(usize, Rect)>,
}

impl Boards {
    #[must_use]
    pub fn new(rules: &'static Rules) -> Self {
        Self {
            rules,
            board: 0,
            tables: BTreeMap::new(),
            list: 0.0,
            scroll: 0.0,
            rows_drawn: Vec::new(),
        }
    }

    /// What the page is read with: the board shown.
    #[must_use]
    pub fn want(&self) -> Want {
        Want::of(self.rules.ask, self.board)
    }

    /// Board `which` as last read.
    #[must_use]
    pub fn table(&self, which: usize) -> Option<&Table> {
        self.tables.get(&which)
    }

    /// The player's place on board `which`, where it was read and has them.
    #[must_use]
    pub fn standing(&self, which: usize) -> Option<&Row> {
        let t = self.table(which)?;
        t.rows.iter().find(|r| r.you).or(t.own.as_ref())
    }

    /// Reads an answer for the player `you`; `false` where it held no board.
    pub fn answered(&mut self, heard: &Heard<'_>, you: &str) -> bool {
        let table = read(self.rules, heard.lines, you);
        let read = table.is_some();
        if let Some(t) = table {
            self.tables.insert(heard.which, t);
        }
        read
    }

    /// Draws the page in `r`.
    pub fn draw(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let boards = self.rules.boards;
        // The list begins beside the strip, where a page has one.
        let top = if v.strip.w > 0.0 { v.strip.y } else { r.y };
        let list = Rect::new(r.x, top, LIST_W * k, r.bottom() - top);
        self.list(v, list);
        let Some(board) = boards.get(self.board) else {
            return;
        };
        let x = list.right() + 14.0 * k;
        let head = Rect::new(x, top + 3.0 * k, r.right() - x, 20.0 * k);
        v.p.text(&v.st.head, head.x, head.y, board.name);
        let after = head.x + v.p.measure(&v.st.head, board.name) + 8.0 * k;
        v.p.text(&v.st.dim, after, head.y + 2.0 * k, board.lists);
        let from = r.y.max(head.bottom() + 6.0 * k);
        let mut area = Rect::new(x, from, r.right() - x, r.bottom() - from);
        let key = self.want().key();
        let table = self.tables.get(&self.board);
        if let (Reading::Failed(why), Some(_)) = (v.asks.state(key), table) {
            let why = why.to_owned();
            let bar = Rect::new(area.x, area.y, area.w, 24.0 * k);
            v.p.fill(bar, 0x18FF_FFFF);
            v.p.fill(Rect::new(bar.x, bar.y, 2.0 * k, bar.h), RED);
            let words = Rect::new(bar.x + 10.0 * k, bar.y, bar.w - 16.0 * k, bar.h);
            let style = v.st.text;
            v.cut(&style, words, Align::Left, &why);
            area = Rect::new(area.x, bar.bottom() + 6.0 * k, area.w, area.h - 30.0 * k);
        }
        let lines = v.p.wrap(&v.st.dim, self.rules.note, area.w);
        let lines = if self.rules.note.is_empty() {
            0
        } else {
            lines.len()
        };
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a line or two.
        let foot = if lines == 0 {
            0.0
        } else {
            16.0 * k * lines as f32 + 6.0 * k
        };
        area.h -= foot;
        kit::well(v.p, area);
        if lines > 0 {
            v.para(area.x, area.bottom() + 6.0 * k, area.w, self.rules.note);
        }
        match table {
            Some(t) if t.rows.is_empty() && t.own.is_none() => {
                v.cut(&v.st.dim.clone(), area, Align::Centre, &no_one(board));
            }
            Some(t) => draw_table(v, board, t, &mut self.scroll, area),
            None => {
                v.unread(key, area);
            }
        }
    }

    fn list(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let row_h = ROW * k;
        let boards = self.rules.boards;
        kit::well(v.p, r);
        let inner = Rect::new(r.x + 4.0 * k, r.y + 4.0 * k, r.w - 8.0 * k, r.h - 8.0 * k);
        let headed = |i: usize| {
            let group = boards[i].group;
            !group.is_empty() && (i == 0 || boards[i - 1].group != group)
        };
        let heads = (0..boards.len()).filter(|i| headed(*i)).count();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: tens of boards.
        let content = row_h * (boards.len() + heads) as f32;
        let offset = kit::scroll(v.p, v.ctx, inner, content, &mut self.list);
        let bar = bar_room(v.p, inner, content);
        let mut chosen = None;
        self.rows_drawn.clear();
        v.p.list.push_clip(inner);
        let mut y = inner.y - offset;
        for (i, b) in boards.iter().enumerate() {
            if headed(i) {
                let at = Rect::new(inner.x + 4.0 * k, y, inner.w - bar, row_h);
                v.p.text_in(&v.st.small, at, Align::Left, b.group);
                y += row_h;
            }
            let row = Rect::new(inner.x, y, inner.w - bar, row_h);
            y += row_h;
            if row.bottom() < inner.y || row.y > inner.bottom() {
                continue;
            }
            self.rows_drawn.push((i, row));
            if i == self.board {
                v.p.fill(row, 0x40C8_A862);
            } else if v.ctx.over(&row) && v.ctx.over(&inner) {
                v.p.fill(row, 0x20FF_FFFF);
                if v.ctx.input.clicked(&row) {
                    chosen = Some(i);
                }
            }
            let place = self
                .standing(i)
                .map_or_else(String::new, |r| format!("#{}", r.rank));
            let place_w = v.p.measure(&v.st.small, &place);
            let at = Rect::new(row.x + 8.0 * k, row.y, row.w - 14.0 * k, row_h);
            v.p.text_in(&v.st.small, at, Align::Right, &place);
            let name = Rect::new(at.x, at.y, at.w - place_w - 6.0 * k, row_h);
            let style = v.st.text;
            v.cut(&style, name, Align::Left, b.name);
        }
        v.p.list.pop_clip();
        if let Some(i) = chosen {
            self.board = i;
            self.scroll = 0.0;
            let now = v.now();
            v.asks.want_instead(self.want(), now);
        }
    }
}

fn no_one(board: &Board) -> String {
    format!("No one is ranked in {} yet.", board.name)
}

fn draw_table(v: &mut View<'_, '_, '_>, board: &Board, t: &Table, scroll: &mut f32, r: Rect) {
    let k = v.k();
    let row_h = ROW * k;
    let st = v.st;
    let inner = Rect::new(r.x + 6.0 * k, r.y + 4.0 * k, r.w - 12.0 * k, r.h - 8.0 * k);
    let foot = if t.own.is_some() {
        row_h + 6.0 * k
    } else {
        0.0
    };
    let area = Rect::new(inner.x, inner.y + row_h, inner.w, inner.h - row_h - foot);
    #[allow(clippy::cast_precision_loss)] // LINT-OK: tens of rows.
    let content = row_h * t.rows.len() as f32;
    let offset = kit::scroll(v.p, v.ctx, area, content, scroll);
    let w = inner.w - bar_room(v.p, area, content);
    let rank_w = 46.0 * k;
    let columns = board.columns.len().max(1);
    #[allow(clippy::cast_precision_loss)] // LINT-OK: at most six columns.
    let value_w = if columns == 1 {
        w * 0.36
    } else {
        (w * 0.62 / columns as f32).min(90.0 * k)
    };
    #[allow(clippy::cast_precision_loss)] // LINT-OK: at most six columns.
    let values_w = value_w * columns as f32;
    let name = |y: f32| {
        let x = inner.x + rank_w + 12.0 * k;
        Rect::new(x, y, inner.x + w - values_w - x - 6.0 * k, row_h)
    };
    #[allow(clippy::cast_precision_loss)] // LINT-OK: at most six columns.
    let value = |i: usize, y: f32| {
        let x = inner.x + w - values_w + value_w * i as f32;
        Rect::new(x, y, value_w - 6.0 * k, row_h)
    };
    let rank = |y: f32| Rect::new(inner.x, y, rank_w, row_h);
    v.p.text_in(&st.small, rank(inner.y), Align::Right, "Rank");
    v.p.text_in(&st.small, name(inner.y), Align::Left, "Name");
    for (i, c) in board.columns.iter().enumerate() {
        v.cut(&st.small, value(i, inner.y), Align::Right, c);
    }
    let draw = |v: &mut View<'_, '_, '_>, row: &Row, y: f32| {
        if row.you {
            v.p.fill(Rect::new(inner.x, y, w, row_h), 0x40C8_A862);
        }
        v.p.text_in(&st.dim, rank(y), Align::Right, &row.rank.to_string());
        v.cut(&st.text, name(y), Align::Left, &row.name);
        for (i, says) in row.values.iter().enumerate().take(columns) {
            v.cut(&st.text, value(i, y), Align::Right, says);
        }
    };
    v.p.list.push_clip(area);
    let mut y = area.y - offset;
    for row in &t.rows {
        if y + row_h > area.y && y < area.bottom() {
            draw(v, row, y);
        }
        y += row_h;
    }
    v.p.list.pop_clip();
    if t.rows.is_empty() {
        v.cut(&st.dim, area, Align::Centre, &no_one(board));
    }
    if let Some(own) = &t.own {
        draw(v, own, inner.bottom() - row_h);
    }
}
