//! The Arena page: a row for each kind of match, the matches being fought and the ladders.

use super::{commas, empty, notice, own_row, short, table, BUTTON_ROW, ROW};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::servers::asks::Reading;
use crate::ui::panels::servers::jawntide::arena::{Kind, INFO, LADDERS, LEAVE, STATS};
use crate::ui::panels::servers::jawntide::{number, JawnTide};
use crate::ui::panels::servers::shell::{View, GREEN, RED};

const KINDS: [super::Column; 8] = [
    ("Match", 1.5, Align::Left),
    ("Waiting", 0.8, Align::Right),
    ("Longest Wait", 1.1, Align::Right),
    ("Your Rank", 0.9, Align::Right),
    ("Rank Points", 1.0, Align::Right),
    ("Wins", 0.7, Align::Right),
    ("Losses", 0.7, Align::Right),
    ("", 1.1, Align::Right),
];
const MATCHES: [super::Column; 4] = [
    ("Match", 0.7, Align::Left),
    ("Players", 1.9, Align::Left),
    ("Time Left", 0.8, Align::Right),
    ("", 0.9, Align::Right),
];
const PLACES: [super::Column; 5] = [
    ("Rank", 0.5, Align::Right),
    ("Name", 1.7, Align::Left),
    ("Rank Points", 1.0, Align::Right),
    ("Wins", 0.6, Align::Right),
    ("Losses", 0.7, Align::Right),
];
/// A match's row, with its players on two lines.
const MATCH_ROW: f32 = 38.0;

/// What a button of the shared wait says: how long until it goes, once it was pressed.
fn counted(waiting: Option<&String>, command: &str, label: &str, wait: f64) -> String {
    if waiting.is_some_and(|w| w == command) {
        format!("{label} in {:.0}s", wait.ceil())
    } else {
        label.to_owned()
    }
}

/// `text` on up to two lines in `r`, its hover saying it whole where it does not fit them.
fn two_lines(v: &mut View<'_, '_, '_>, r: Rect, text: &str) {
    let k = v.k();
    let st = v.st;
    let lines = v.p.wrap(&st.text, text, r.w);
    let h = 16.0 * k;
    let Some((first, rest)) = lines.split_first().filter(|(_, rest)| !rest.is_empty()) else {
        v.p.text_in(&st.text, r, Align::Left, text);
        return;
    };
    let top = r.y + (r.h - 2.0 * h) / 2.0;
    v.p.text_in(&st.text, Rect::new(r.x, top, r.w, h), Align::Left, first);
    let (rest, cut) = kit::end_ellipsis(v.p, &st.text, &rest.join(" "), r.w);
    v.p.text_in(
        &st.text,
        Rect::new(r.x, top + h, r.w, h),
        Align::Left,
        &rest,
    );
    if cut && v.ctx.over_quiet(&r) {
        *v.tip = Some((text.to_owned(), Vec::new()));
    }
}

impl JawnTide {
    pub(in super::super) fn arena_page(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let mut r = v.title("icon.swords", "Queues and Your Record", r);
        if let Some(why) = &self.arena.refused {
            r = notice(v, r, &format!("JawnTide refused: {why}"), RED);
        } else if let Some(kind) = self.arena.queued {
            r = notice(
                v,
                r,
                &format!("You are in the {} queue.", kind.label()),
                GREEN,
            );
        }
        #[allow(clippy::cast_precision_loss)] // LINT-OK: six kinds.
        let h = (8.0 + ROW + BUTTON_ROW * Kind::ALL.len() as f32) * k;
        self.kinds(v, Rect::new(r.x, r.y, r.w, h));
        let y = r.y + h + 10.0 * k;
        let left = Rect::new(r.x, y, r.w * 0.45, r.bottom() - y);
        self.matches(v, left);
        let x = left.right() + 12.0 * k;
        self.ladder(v, Rect::new(x, y, r.right() - x, left.h));
    }

    /// A row for each kind of match: who waits, the character's record, and Join or Leave.
    fn kinds(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let (now, st) = (v.now(), v.st);
        let wait = self.shared_wait(v.asks, now);
        let since = v.asks.read_at((&INFO, 0)).map_or(0.0, |at| now - at);
        let reading = |v: &View<'_, '_, '_>, ask| v.asks.state((ask, 0)) == Reading::Reading;
        let absent = |reading: bool| if reading { "..." } else { "" }.to_owned();
        let (no_info, no_record) = (absent(reading(v, &INFO)), absent(reading(v, &STATS)));
        let (info, record) = (self.arena.info.as_ref(), self.arena.record.as_ref());
        let (queued, waiting) = (self.arena.queued, self.waiting.as_ref());
        let ui = &mut self.ui;
        let mut pressed = None;
        let rows = (Kind::ALL.len(), BUTTON_ROW * k);
        table(v, r, &KINDS, rows, &mut 0.0, &mut |v, i, c, _| {
            let kind = Kind::ALL[i];
            if queued == Some(kind) {
                own_row(v, c);
            }
            v.cut(&st.text, c[0], Align::Left, kind.label());
            let queue = info.map(|n| n.queues[i]);
            let longest = queue.filter(|q| q.players > 0);
            let longest = longest.map(|q| short(f64::from(q.longest) + since));
            let own = record.map(|all| all[i]);
            let fought = own.filter(|o| o.matches > 0);
            let of = |n: Option<i64>| match own {
                None => no_record.clone(),
                Some(_) => n.map_or_else(String::new, commas),
            };
            let values = [
                queue.map_or_else(|| no_info.clone(), |q| q.players.to_string()),
                longest.unwrap_or_default(),
                of(fought.and_then(|o| o.rank).map(i64::from)),
                of(fought.and_then(|o| o.points)),
                of(fought.map(|o| o.wins)),
                of(fought.map(|o| o.losses)),
            ];
            for (at, says) in c[1..].iter().zip(&values) {
                v.cut(&st.text, *at, Align::Right, says);
            }
            let leaves = queued == Some(kind);
            let (label, command) = if leaves {
                ("Leave", LEAVE.to_owned())
            } else {
                ("Join", kind.join())
            };
            let label = counted(waiting, &command, label, wait);
            let b = Rect::new(c[7].x, c[7].y + 2.0 * k, c[7].w, c[7].h - 4.0 * k);
            if ui.button(v, b, &label, leaves || queued.is_none()) {
                pressed = Some(command);
            }
        });
        if let Some(command) = pressed {
            self.press(command);
        }
    }

    /// The ladder chosen, its first ten.
    fn ladder(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        v.titled(r.x, r.y + 3.0 * k, "icon.crown", "Top Ten");
        let row = Rect::new(r.x, r.y + 27.0 * k, r.w, 20.0 * k);
        let names: Vec<&str> = LADDERS.boards.iter().map(|b| b.name).collect();
        let picked = kit::radios(v.p, v.ctx, row, &names, Some(self.ladders.board));
        if let Some(i) = picked.filter(|i| *i != self.ladders.board) {
            self.ladders.board = i;
            let now = v.now();
            v.asks.want_instead(self.ladders.want(), now);
        }
        let y = row.bottom() + 4.0 * k;
        let list = Rect::new(r.x, y, r.w, r.bottom() - y);
        let Some(t) = self.ladders.table(self.ladders.board) else {
            kit::well(v.p, list);
            v.unread(self.ladders.want().key(), list);
            return;
        };
        if t.rows.is_empty() {
            empty(v, list, "No one is ranked here yet.");
            return;
        }
        let rows = (t.rows.len(), ROW * k);
        table(
            v,
            list,
            &PLACES,
            rows,
            &mut self.ui.ladder,
            &mut |v, i, c, _| {
                let p = &t.rows[i];
                if p.you {
                    own_row(v, c);
                }
                v.p.text_in(&st.dim, c[0], Align::Right, &p.rank.to_string());
                v.cut(&st.text, c[1], Align::Left, &p.name);
                for (at, says) in c[2..].iter().zip(&p.values) {
                    let says = number(says).map_or_else(|| says.clone(), commas);
                    v.cut(&st.text, *at, Align::Right, &says);
                }
            },
        );
    }

    /// The matches being fought, each with Watch.
    fn matches(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        v.titled(r.x, r.y + 3.0 * k, "icon.hourglass", "Matches Now");
        let list = Rect::new(r.x, r.y + 27.0 * k, r.w, r.h - 27.0 * k);
        let (now, st) = (v.now(), v.st);
        let wait = self.shared_wait(v.asks, now);
        let Some(info) = &self.arena.info else {
            kit::well(v.p, list);
            v.unread((&INFO, 0), list);
            return;
        };
        if info.matches.is_empty() {
            empty(v, list, "No match is being fought.");
            return;
        }
        let since = v.asks.read_at((&INFO, 0)).map_or(0.0, |at| now - at);
        let waiting = self.waiting.as_ref();
        let ui = &mut self.ui;
        let mut pressed = None;
        let rows = (info.matches.len(), MATCH_ROW * k);
        let mut scroll = ui.matches;
        table(
            v,
            list,
            &MATCHES,
            rows,
            &mut scroll,
            &mut |v, i, c, whole| {
                let m = &info.matches[i];
                v.cut(&st.text, c[0], Align::Left, m.kind.label());
                let place = if m.arena.is_empty() {
                    m.players.clone()
                } else {
                    format!("{} in {}", m.players, m.arena)
                };
                two_lines(v, c[1], &place);
                let left = short(f64::from(m.left) - since);
                v.p.text_in(&st.text, c[2], Align::Right, &left);
                if let (Some(command), true) = (m.watch(), whole) {
                    let label = counted(waiting, &command, "Watch", wait);
                    let y = c[3].y + (c[3].h - 21.0 * k) / 2.0;
                    let b = Rect::new(c[3].x, y, c[3].w, 21.0 * k);
                    if ui.button(v, b, &label, true) {
                        pressed = Some(command);
                    }
                }
            },
        );
        self.ui.matches = scroll;
        if let Some(command) = pressed {
            self.press(command);
        }
    }
}
