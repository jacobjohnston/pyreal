//! The Quests tab: the quest list with this character's flags on it, the Legendary Key quests and
//! the exploration markers, and what is known of the row chosen.

use std::cmp::Reverse;

use pyreal_rynth_oracle::catalog::Quest;
use pyreal_rynth_oracle::command::Kind;
use pyreal_rynth_oracle::flags::FlagStore;
use pyreal_rynth_oracle::places::{stops, Stop};
use pyreal_rynth_oracle::rewards::{Reward, LABELS};
use pyreal_rynth_oracle::time;
use pyreal_rynth_oracle::timer::{is_kill_task, sort_key, state as timer_state, TimerState};
use pyreal_rynth_oracle::trackers::{
    john_count, JOHN_TARGET, LEGENDARY, LEGENDARY_NOTES_BY, MARKERS,
};
use pyreal_rynth_oracle::{matches_all, terms};
use pyreal_rynthai_panel::flat::Entry;
use pyreal_rynthai_panel::theme::{fixed, Theme};

use super::page::{Column, Page, Way};
use super::state::{Oracle, Pane, Want};
use super::{QUEST_SEARCH, REWARD};
use crate::draw::Rect;

const PAGE: usize = 40;
const SORTS: [&str; 7] = [
    "Flag",
    "Name",
    "Done first",
    "Not done first",
    "Ready soonest",
    "Most solves",
    "Recently completed",
];
const READY: usize = 4;
const RECENT: usize = 6;
/// How long an order by the time left stands, in milliseconds.
const REORDER: u64 = 5_000;
const JOHN_TIP: &str = "John in Arwic (33.6N 56.7E) rewards 30 different Legendary Key quests: 500,000 luminance and a 25-use Legendary Key. The bar is his own counter when your quest flags have it, else the Legendary quests you have done.";

/// The checks over the list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Shown {
    done: bool,
    not_done: bool,
    repeatable: bool,
    one_time: bool,
    not_listed: bool,
    server: bool,
    tracked: bool,
    kills: bool,
    trackers: bool,
}

/// The row whose panel is open.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Chosen {
    Quest(String),
    Legendary(usize),
    Marker(usize),
}

#[derive(Debug, Clone)]
struct Row {
    kind: Kind,
    /// Its place in its own list.
    at: usize,
    done: bool,
}

/// The tab's own state.
#[derive(Debug, Default)]
pub struct QuestsPage {
    search: String,
    shown: Shown,
    kind: Option<Kind>,
    sort: usize,
    page: usize,
    rows: Vec<Row>,
    key: String,
    built: u64,
    chosen: Option<Chosen>,
    reward: [String; 9],
    reward_message: String,
    stop: usize,
}

impl QuestsPage {
    /// The trackers alone, or one kind of them.
    pub fn show_trackers(&mut self, kind: Option<Kind>) {
        self.shown.trackers = kind != Some(Kind::Quest);
        self.kind = kind;
        self.page = 0;
    }

    fn lists(&self, kind: Kind) -> bool {
        self.kind.is_none_or(|k| k == kind) && !(self.shown.trackers && kind == Kind::Quest)
    }

    /// Whether a row passes the Done and Repeatable checks: a pair with both or neither ticked
    /// leaves nothing out.
    const fn keeps(&self, done: bool, repeatable: bool) -> bool {
        let s = &self.shown;
        (s.done == s.not_done || done == s.done)
            && (s.repeatable == s.one_time || repeatable == s.repeatable)
    }
}

/// When a row was last done.
fn completed(o: &Oracle, r: &Row) -> Option<i64> {
    match r.kind {
        Kind::Quest => o.flags.get(&o.catalog.quests()[r.at].flag)?.completed,
        Kind::Legendary => LEGENDARY[r.at].completed(&o.flags),
        Kind::Marker => None,
    }
}

/// What the ready order goes by: the seconds left, the rows with no timer last.
fn ready_in(o: &Oracle, r: &Row) -> i64 {
    match r.kind {
        Kind::Quest => {
            let q = &o.catalog.quests()[r.at];
            let timed = o
                .flags
                .get(&q.flag)
                .is_some_and(|f| q.is_repeatable(&o.flags) || is_kill_task(f));
            if timed {
                sort_key(q, &o.flags, o.now)
            } else {
                i64::MAX
            }
        }
        Kind::Legendary => LEGENDARY[r.at]
            .time_left(&o.flags, o.now)
            .map_or(i64::MAX, |left| left.max(0)),
        Kind::Marker => i64::MAX,
    }
}

fn solves(o: &Oracle, r: &Row) -> i32 {
    if r.kind != Kind::Quest {
        return 0;
    }
    let q = &o.catalog.quests()[r.at];
    o.flags
        .get(&q.flag)
        .filter(|_| q.is_repeatable(&o.flags))
        .map_or(0, |f| f.solves)
}

fn label(o: &Oracle, r: &Row) -> String {
    match r.kind {
        Kind::Quest => o.catalog.quests()[r.at].label(),
        Kind::Legendary => LEGENDARY[r.at].label(),
        Kind::Marker => format!("#{} {}", MARKERS[r.at].number, MARKERS[r.at].name),
    }
}

/// A quest's timer in words, and their color.
pub(super) fn timer_words(q: &Quest, flags: &FlagStore, now: i64, t: Theme) -> (u32, String) {
    let done = q.is_complete(flags);
    let (state, text) = timer_state(q, flags, now);
    let color = match state {
        TimerState::Ready if done => fixed::ST_TEXT,
        TimerState::InProgress => fixed::GOLD,
        TimerState::Done => t.dim,
        _ => t.text,
    };
    (color, text)
}

impl Oracle {
    /// The rows the checks leave, in their order; made again when something they show changes.
    fn quest_rows(&mut self) -> Vec<Row> {
        let p = &self.quests_page;
        let key = format!(
            "{}|{:?}|{:?}|{}|{}|{}|{}",
            p.search,
            p.shown,
            p.kind,
            p.sort,
            self.flags.revision,
            self.catalog.revision,
            if p.shown.tracked {
                self.book.revision
            } else {
                0
            }
        );
        let stale = p.sort == READY && self.now_ms.saturating_sub(p.built) >= REORDER;
        if key == p.key && !stale {
            return std::mem::take(&mut self.quests_page.rows);
        }
        let mut rows = self.rows_kept();
        match p.sort {
            1 => rows.sort_by_cached_key(|r| label(self, r).to_lowercase()),
            2 => rows.sort_by_key(|r| !r.done),
            3 => rows.sort_by_key(|r| r.done),
            READY => rows.sort_by_cached_key(|r| ready_in(self, r)),
            5 => rows.sort_by_cached_key(|r| Reverse(solves(self, r))),
            RECENT => rows.sort_by_cached_key(|r| Reverse(completed(self, r))),
            _ => {}
        }
        self.quests_page.key = key;
        self.quests_page.built = self.now_ms;
        rows
    }

    /// The rows the checks leave, by kind and then by flag or number.
    fn rows_kept(&self) -> Vec<Row> {
        let p = &self.quests_page;
        let words = terms(&p.search);
        let mut rows = Vec::new();
        if p.lists(Kind::Quest) {
            let mut quests: Vec<Row> = self
                .catalog
                .quests()
                .iter()
                .enumerate()
                .filter_map(|(at, q)| {
                    let s = &p.shown;
                    let kill = || self.flags.get(&q.flag).is_some_and(is_kill_task);
                    if s.not_listed && !q.is_new
                        || s.server && q.server.is_empty()
                        || s.tracked && !self.book.is_tracked(&q.flag)
                        || s.kills && !kill()
                    {
                        return None;
                    }
                    let done = q.is_complete(&self.flags);
                    if !p.keeps(done, q.is_repeatable(&self.flags)) {
                        return None;
                    }
                    let text = format!("{} {} {} {}", q.flag, q.label(), q.info, q.hint);
                    matches_all(&text, &words).then_some(Row {
                        kind: Kind::Quest,
                        at,
                        done,
                    })
                })
                .collect();
            quests.sort_by(|a, b| {
                let all = self.catalog.quests();
                all[a.at].flag.cmp(&all[b.at].flag)
            });
            rows.append(&mut quests);
        }
        if p.shown.not_listed || p.shown.server || p.shown.kills {
            return rows;
        }
        if p.lists(Kind::Legendary) {
            for (at, l) in LEGENDARY.iter().enumerate() {
                let done = l.have(&self.flags);
                let tracked = l.flags.first().is_some_and(|f| self.book.is_tracked(f));
                let text = format!("{} {} {} {}", l.label(), l.group, l.note, l.flags.join(" "));
                if (!p.shown.tracked || tracked)
                    && p.keeps(done, true)
                    && matches_all(&text, &words)
                {
                    rows.push(Row {
                        kind: Kind::Legendary,
                        at,
                        done,
                    });
                }
            }
        }
        if p.lists(Kind::Marker) && !p.shown.tracked {
            for (at, m) in MARKERS.iter().enumerate() {
                let done = m.is_found(&self.flags);
                let text = format!("#{} {} {} {}", m.number, m.name, m.location, m.hint);
                if p.keeps(done, false) && matches_all(&text, &words) {
                    rows.push(Row {
                        kind: Kind::Marker,
                        at,
                        done,
                    });
                }
            }
        }
        rows
    }

    fn choose(&mut self, chosen: Chosen) {
        match &chosen {
            Chosen::Quest(flag) => {
                let q = self.catalog.get_or_unknown(flag);
                self.print_quest(&q);
            }
            Chosen::Marker(at) => self.print_marker(&MARKERS[*at]),
            Chosen::Legendary(_) => {}
        }
        if self.quests_page.chosen.as_ref() == Some(&chosen) {
            self.quests_page.chosen = None;
        } else {
            self.open_quest(chosen);
        }
    }

    fn open_quest(&mut self, chosen: Chosen) {
        if let Chosen::Quest(flag) = &chosen {
            self.read_reward(&flag.clone());
        }
        let p = &mut self.quests_page;
        p.chosen = Some(chosen);
        p.stop = 0;
        p.reward_message.clear();
        self.pages.nav_message.clear();
    }

    /// The Quests tab on the quest with this flag, with its name searched for.
    pub fn show_quest(&mut self, flag: &str, name: &str) {
        if self.catalog.get(flag).is_none() {
            return;
        }
        let p = &mut self.quests_page;
        *p = QuestsPage {
            search: if name.is_empty() { flag } else { name }.into(),
            sort: p.sort,
            ..QuestsPage::default()
        };
        self.open_quest(Chosen::Quest(flag.into()));
        self.show_tab(pyreal_rynth_oracle::command::Tab::Quests);
    }

    fn read_reward(&mut self, flag: &str) {
        self.quests_page.reward = self
            .book
            .reward(flag)
            .map(Reward::fields)
            .unwrap_or_default();
    }

    fn save_reward(&mut self, flag: &str, level: u32) {
        let level = i32::try_from(level).unwrap_or(0);
        let before = self.book.reward(flag);
        self.quests_page.reward_message =
            match Reward::from_fields(&self.quests_page.reward, before, level) {
                Ok(r) => {
                    let says = if r.is_empty() {
                        "Cleared.".into()
                    } else {
                        format!("Saved: {}", r.short_summary())
                    };
                    self.book.set_reward(flag, r);
                    self.read_reward(flag);
                    says
                }
                Err(why) => why,
            };
    }
}

/// The list's columns.
const COLUMNS: [Column; 6] = [
    Column("*", 38.0),
    Column("Done", 42.0),
    Column("Quest", 0.0),
    Column("Ready in", 92.0),
    Column("Solves", 58.0),
    Column("Rewards", 118.0),
];

impl Page<'_, '_, '_, '_> {
    pub fn quests(&mut self) {
        self.read_state();
        self.quest_checks();
        let rows = self.o.quest_rows();
        self.quest_list(&rows);
        self.o.quests_page.rows = rows;
    }

    /// How the last read of the flags stands.
    fn read_state(&mut self) {
        let t = self.t();
        let f = &self.o.flags;
        let (color, says) = if f.server_disabled {
            (
                fixed::HP_TEXT,
                "This server has /myquests turned off, so quest flags can't be read.".into(),
            )
        } else if f.loading() {
            (fixed::GOLD, "Reading your quest flags...".into())
        } else if let Some(at) = f.last_read {
            let at = time::hour_minute(at, self.o.offset);
            (
                t.text,
                format!(
                    "{} quest flags on this character, read at {at}.",
                    f.flags().len()
                ),
            )
        } else {
            (
                t.dim,
                "Quest flags not read yet. Press Refresh, or type /myquests.".into(),
            )
        };
        let wait = f.throttle_left(self.o.now_ms);
        let reading = f.loading();
        self.line(color, &says);
        if wait > 0 && !reading {
            self.line(
                t.dim,
                &format!(
                    "The server answers one /myquests a minute: Refresh works again in {wait}s."
                ),
            );
        }
    }

    /// The keys and checks over the list.
    fn quest_checks(&mut self) {
        let t = self.t();
        let open = self.o.shown.timers;
        let says = if open {
            "Hide quest timers"
        } else {
            "Show quest timers"
        };
        if self.key(
            "quest timers",
            says,
            "A small window with the quests you track (the * column) and the time left on each.",
        ) {
            self.o.wants.push(if open {
                Want::Close(Pane::Timers)
            } else {
                Want::Open(Pane::Timers)
            });
        }
        let counts = self.o.counts();
        self.say(t.dim, &counts);
        self.end_row();

        let mut p = std::mem::take(&mut self.o.quests_page);
        let before = (p.search.clone(), p.shown, p.kind, p.sort);
        self.entry(
            "quest search",
            QUEST_SEARCH,
            180.0,
            &mut p.search,
            Entry::filter("Search"),
            "Words to find in a row: a quest's flag or name, or a tracker's place, area or notes.",
        );
        let kinds: Vec<String> = std::iter::once("Everything")
            .chain(Kind::ALL.iter().map(|k| k.name()))
            .map(str::to_owned)
            .collect();
        let at = p
            .kind
            .and_then(|k| Kind::ALL.iter().position(|x| *x == k))
            .map_or(0, |i| i + 1);
        if let Some(i) = self.pick("quest kind", 100.0, &kinds, at) {
            p.kind = i.checked_sub(1).map(|i| Kind::ALL[i]);
            if p.kind == Some(Kind::Quest) {
                p.shown.trackers = false;
            }
        }
        self.say(t.dim, "Sort");
        let sorts: Vec<String> = SORTS.iter().map(|s| (*s).to_owned()).collect();
        if let Some(i) = self.pick("quest sort", 140.0, &sorts, p.sort) {
            p.sort = i;
        }
        self.end_row();
        let pack = self.o.catalog.pack.as_ref().map(|(name, _)| name.clone());
        let s = &mut p.shown;
        let check = |page: &mut Self, name: &str, label: &str, on: &mut bool, tip: &str| {
            if let Some(v) = page.check(name, label, *on, tip) {
                *on = v;
            }
        };
        check(
            self,
            "quests done",
            "Done",
            &mut s.done,
            "Done quests, Legendary quests you have and markers you found.",
        );
        check(self, "quests not done", "Not done", &mut s.not_done, "");
        check(
            self,
            "quests repeatable",
            "Repeatable",
            &mut s.repeatable,
            "",
        );
        check(self, "quests one-time", "One-time", &mut s.one_time, "");
        check(
            self,
            "quests not in list",
            "Not in list",
            &mut s.not_listed,
            "Flags this character holds that no quest list knows.",
        );
        check(
            self,
            "quests tracked",
            "Tracked",
            &mut s.tracked,
            "Only the quests you track (the * column).",
        );
        check(
            self,
            "quests kill tasks",
            "Kill tasks",
            &mut s.kills,
            "Only kill task counters you hold: kills left, then the reset timer.",
        );
        match &pack {
            Some(name) => check(
                self,
                "quests server",
                &format!("{name} only"),
                &mut s.server,
                &format!("Quests only {name} has."),
            ),
            None => s.server = false,
        }
        let trackers = s.trackers;
        check(self, "quests trackers", "Trackers only", &mut s.trackers, "Only the trackers, with their status above the list: Legendary Key quests and exploration markers.");
        if s.trackers && !trackers && p.kind == Some(Kind::Quest) {
            p.kind = None;
        }
        self.end_row();
        if before != (p.search.clone(), p.shown, p.kind, p.sort) {
            p.page = 0;
        }
        let bars = p.shown.trackers || matches!(p.kind, Some(Kind::Legendary | Kind::Marker));
        let kind = p.kind;
        self.o.quests_page = p;
        if bars {
            self.tracker_bars(kind);
        }
    }

    /// John's thirty and the markers found.
    fn tracker_bars(&mut self, kind: Option<Kind>) {
        let t = self.t();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: small counts.
        let share = |n: i32, of: i32| n as f32 / of.max(1) as f32;
        if kind != Some(Kind::Marker) {
            let left: Vec<i64> = LEGENDARY
                .iter()
                .filter_map(|l| l.time_left(&self.o.flags, self.o.now))
                .collect();
            let ready = left.iter().filter(|s| **s <= 0).count();
            let have = i32::try_from(left.len()).unwrap_or(0);
            let john = john_count(&self.o.flags);
            let says = match john {
                Some(n) => format!(
                    "John: {n} / {JOHN_TARGET} legendary quests ({ready} ready to run again)"
                ),
                None => format!("{have} / {JOHN_TARGET} toward John, {ready} ready to run again"),
            };
            self.bar(share(john.unwrap_or(have), JOHN_TARGET), &says, JOHN_TIP);
        }
        if kind != Some(Kind::Legendary) {
            let found = MARKERS.iter().filter(|m| m.is_found(&self.o.flags)).count();
            let of = i32::try_from(MARKERS.len()).unwrap_or(0);
            let says = format!("{found} / {of} markers found");
            self.bar(share(i32::try_from(found).unwrap_or(0), of), &says, "");
            let next = MARKERS.iter().position(|m| !m.is_found(&self.o.flags));
            if let Some(at) = next {
                let m = &MARKERS[at];
                self.say(t.dim, "Next marker:");
                let says = format!("#{} {} ({})", m.number, m.name, m.location);
                if self.key(
                    "next marker",
                    &says,
                    "Opens it below the list and prints the directions in chat.",
                ) {
                    self.o.choose(Chosen::Marker(at));
                }
                self.end_row();
            }
        }
    }

    fn quest_list(&mut self, rows: &[Row]) {
        let t = self.t();
        self.say(t.text, &format!("{} shown", rows.len()));
        let page = self.o.quests_page.page;
        let to = self.pager("quests page", page, rows.len(), PAGE);
        if to != page {
            self.o.quests_page.page = to;
            self.scroll_to_top("quests scroll");
        }
        self.end_row();
        let columns = &COLUMNS;
        // A narrow window gives the names the last column's room.
        let recent = self.o.quests_page.sort == RECENT;
        let narrow = !recent && self.area.w < self.u(520.0);
        let columns = if narrow { &columns[..5] } else { columns };
        let mut at = self.columns(columns);
        // The scroll bar's room is kept free under the heads too.
        let bar = self.u(12.0);
        for r in &mut at[3..] {
            r.x -= bar;
        }
        at[2].w = (at[2].w - bar).max(0.0);
        at.resize(6, Rect::new(0.0, 0.0, 0.0, 0.0));
        let head = self.y;
        self.table_head(columns, &at);
        self.row_tip(head, "The list's columns", &["* tracks a quest in the Quest Timers window. Trackers show their kind there instead (LEG or MRK).", "Rewards are what you recorded for a quest: click the quest to edit them. A Legendary quest shows its luminance there, and a marker its location."]);
        let rest = self.rest();
        let chosen = self.o.quests_page.chosen.clone();
        let list_h = if chosen.is_some() {
            (rest.h * 0.5).round()
        } else {
            rest.h
        };
        let area = Rect::new(rest.x, rest.y, rest.w, list_h);
        self.scrolled("quests scroll", area);
        let mut clicked = None;
        for (i, r) in rows.iter().enumerate().skip(to * PAGE).take(PAGE) {
            if let Some(c) = self.quest_row(i, r, &at, chosen.as_ref()) {
                clicked = Some(c);
            }
        }
        if rows.is_empty() {
            let says = if self.o.quests_page.shown.tracked {
                "No tracked quests match. Click * on a quest to track it."
            } else {
                "No rows match."
            };
            self.line(t.dim, says);
        }
        self.close();
        if let Some(chosen) = chosen {
            let r = Rect::new(rest.x, rest.y + list_h, rest.w, rest.h - list_h);
            self.scrolled("quest panel", r);
            self.chosen_panel(&chosen);
            self.close();
        }
        if let Some(c) = clicked {
            self.scroll_to_top("quest panel");
            self.o.choose(c);
        }
    }

    fn quest_row(
        &mut self,
        i: usize,
        r: &Row,
        at: &[Rect],
        chosen: Option<&Chosen>,
    ) -> Option<Chosen> {
        let t = self.t();
        let recent = self.o.quests_page.sort == RECENT;
        let offset = self.o.offset;
        let done_at = completed(self.o, r)
            .filter(|at| *at > 0)
            .map_or_else(String::new, |at| time::month_day_time(at, offset));
        match r.kind {
            Kind::Quest => {
                let q = self.o.catalog.quests()[r.at].clone();
                let me = Chosen::Quest(q.flag.clone());
                let y = self.keyed_row(i, chosen == Some(&me))?;
                let star = Rect::new(at[0].x, y, at[0].w, at[0].h);
                let tracked = self.o.book.is_tracked(&q.flag);
                let hit = self.ui.hit(&format!("track {}", q.flag), star, true);
                let color = if tracked || hit.over {
                    t.accent
                } else {
                    t.faint
                };
                self.cell(&at[0], y, color, "*");
                self.done_cell(&at[1], y, r.done);
                self.cell(&at[2], y, t.text, &q.label());
                let (color, says) = timer_words(&q, &self.o.flags, self.o.now, t);
                self.cell(&at[3], y, color, &says);
                if let Some(n) = q.solves(&self.o.flags) {
                    self.cell(&at[4], y, t.text, &n.to_string());
                }
                let reward = if recent {
                    done_at.clone()
                } else {
                    self.o.book.reward_text(&q.flag)
                };
                self.cell(&at[5], y, t.text, &reward);
                if hit.over {
                    let says = if tracked { "Stop tracking" } else { "Track" };
                    self.ui.clear_tip();
                    self.ui.tip(
                        says,
                        &["Tracked quests are listed in the Quest Timers window."],
                    );
                }
                let last = if done_at.is_empty() {
                    String::new()
                } else {
                    format!("Last completed {done_at}.")
                };
                self.row_tip(
                    y,
                    &q.label(),
                    &[
                        &q.flag,
                        &last,
                        "Click to open it below and print its texts in chat.",
                    ],
                );
                if hit.click {
                    self.o.book.set_tracked(&q.flag, !tracked);
                    return None;
                }
                self.row_click(&format!("quest {}", q.flag), y)
                    .then_some(me)
            }
            Kind::Legendary => {
                let l = &LEGENDARY[r.at];
                let me = Chosen::Legendary(r.at);
                let (y, click) =
                    self.table_row(&format!("legendary {}", l.name), i, chosen == Some(&me))?;
                self.cell(&at[0], y, fixed::GOLD, "LEG");
                let (color, says) = if r.done {
                    (fixed::ST_TEXT, "have")
                } else {
                    (fixed::HP_TEXT, "need")
                };
                self.cell(&at[1], y, color, says);
                self.cell(&at[2], y, t.text, &l.label());
                let (color, says) = match l.time_left(&self.o.flags, self.o.now) {
                    None => (t.dim, "not done".into()),
                    Some(left) if left <= 0 => (fixed::ST_TEXT, "ready".into()),
                    Some(left) => (fixed::GOLD, time::friendly(left)),
                };
                self.cell(&at[3], y, color, &says);
                if recent {
                    self.cell(&at[5], y, t.text, &done_at);
                } else if l.luminance > 0 {
                    let says = format!("{} lum", time::number(l.luminance));
                    self.cell(&at[5], y, t.dim, &says);
                }
                self.row_tip(y, &l.label(), &[&l.group, &l.note, LEGENDARY_NOTES_BY]);
                click.then_some(me)
            }
            Kind::Marker => {
                let m = &MARKERS[r.at];
                let me = Chosen::Marker(r.at);
                let (y, click) =
                    self.table_row(&format!("marker {}", m.number), i, chosen == Some(&me))?;
                self.cell(&at[0], y, fixed::GOLD, "MRK");
                self.done_cell(&at[1], y, r.done);
                self.cell(&at[2], y, t.text, &format!("#{} {}", m.number, m.name));
                self.cell(&at[5], y, t.dim, &m.location);
                self.row_tip(y, &m.name, &[&m.location, &m.hint]);
                click.then_some(me)
            }
        }
    }

    // ── The row chosen ───────────────────────────────────────────────

    fn chosen_panel(&mut self, chosen: &Chosen) {
        match chosen {
            Chosen::Quest(flag) => self.quest_panel(flag),
            Chosen::Legendary(at) => self.legendary_panel(*at),
            Chosen::Marker(at) => self.marker_panel(*at),
        }
    }

    fn quest_panel(&mut self, flag: &str) {
        let t = self.t();
        let q = self.o.catalog.get_or_unknown(flag);
        self.section(&q.label());
        self.field("Flag", t.text, &q.flag);
        let (color, says) = timer_words(&q, &self.o.flags, self.o.now, t);
        self.field("Status", color, &says);
        if let Some(f) = self.o.flags.get(flag) {
            let says = if f.max_solves > 0 {
                format!("{} of {}", f.solves, f.max_solves)
            } else {
                f.solves.to_string()
            };
            self.field("Solves", t.text, &says);
        }
        let details = q.details();
        if !details.is_empty() {
            self.para(t.text, &details);
        }
        self.go_to(&stops(&format!("{} - {}", q.info, q.hint)));
        let tracked = self.o.book.is_tracked(flag);
        let says = if tracked { "Untrack" } else { "Track" };
        if self.key(
            "quest track",
            says,
            "Lists this quest in the Quest Timers window.",
        ) {
            self.o.book.set_tracked(flag, !tracked);
        }
        if self.key("quest print", "Print in chat", "") {
            self.o.print_quest(&q);
        }
        if self.key("quest close", "Close", "") {
            self.o.quests_page.chosen = None;
        }
        self.section("Rewards");
        if !self.o.book.loaded() {
            self.line(
                t.dim,
                "Rewards can be saved once the character's own file is read.",
            );
            return;
        }
        let level = self
            .o
            .book
            .reward(flag)
            .map(|r| r.level)
            .filter(|l| *l > 0)
            .map_or_else(|| self.g.level.to_string(), |l| l.to_string());
        self.line(
            t.dim,
            &format!("Level {level} (XP % and Lum % are for this level)"),
        );
        let mut fields = std::mem::take(&mut self.o.quests_page.reward);
        for ((i, name), text) in (0_u32..).zip(LABELS).zip(&mut fields) {
            self.say(t.dim, name);
            self.entry(
                &format!("reward {name}"),
                REWARD + i,
                60.0,
                text,
                Entry::figures(),
                "",
            );
        }
        self.o.quests_page.reward = fields;
        self.end_row();
        if self.key(
            "reward save",
            "Save rewards",
            "Keeps what this quest gave you, for the Rewards column.",
        ) {
            self.o.save_reward(flag, self.g.level);
        }
        if self.key(
            "reward clear",
            "Clear",
            "Forgets the rewards you recorded for this quest.",
        ) {
            self.o.book.set_reward(flag, Reward::default());
            self.o.read_reward(flag);
            self.o.quests_page.reward_message = "Cleared.".into();
        }
        let says = self.o.quests_page.reward_message.clone();
        if !says.is_empty() {
            self.say(t.dim, &says);
        }
    }

    fn legendary_panel(&mut self, at: usize) {
        let t = self.t();
        let l = &LEGENDARY[at];
        self.section(&l.label());
        self.field("Area", t.text, &l.group);
        self.field("Flags", t.text, &l.flags.join(", "));
        let status = l.status(&self.o.flags, self.o.now);
        let color = match status.as_str() {
            "missing" => fixed::HP_TEXT,
            "ready" => fixed::ST_TEXT,
            _ => fixed::GOLD,
        };
        self.field("Status", color, &status);
        if l.luminance > 0 {
            self.field("Luminance", t.text, &time::number(l.luminance));
        }
        if !l.note.is_empty() {
            self.para(t.text, &l.note);
            self.say(t.dim, LEGENDARY_NOTES_BY);
        }
        self.go_to(&stops(&l.note));
        if self.key(
            "legendary print",
            "Print in chat",
            "Prints the quest, its flags and status, the notes, and the wiki and video links.",
        ) {
            self.o.print_legendary(l);
        }
        if self.key("legendary close", "Close", "") {
            self.o.quests_page.chosen = None;
        }
    }

    fn marker_panel(&mut self, at: usize) {
        let t = self.t();
        let m = &MARKERS[at];
        self.section(&format!("Marker {}: {}", m.number, m.name));
        self.field("Location", t.text, &m.location);
        let (color, says) = if m.is_found(&self.o.flags) {
            (fixed::ST_TEXT, "found")
        } else {
            (t.dim, "not found yet")
        };
        self.field("Status", color, says);
        if !m.hint.is_empty() {
            self.para(t.text, &m.hint);
        }
        let mut places = stops(&m.hint);
        if places.is_empty() && !m.location.is_empty() {
            places.push(Stop::place(&m.location));
        }
        self.go_to(&places);
        if self.key("marker print", "Print in chat", "") {
            self.o.print_marker(m);
        }
        if self.key("marker close", "Close", "") {
            self.o.quests_page.chosen = None;
        }
    }

    /// The places the notes give, and the keys that lead to the one chosen.
    fn go_to(&mut self, places: &[Stop]) {
        if places.is_empty() {
            return;
        }
        let t = self.t();
        let at = self.o.quests_page.stop.min(places.len() - 1);
        if places.len() == 1 {
            self.section("Go to");
            self.line(t.text, &places[0].display());
        } else {
            self.section(&format!("Go to ({} places in these notes)", places.len()));
            let rows: Vec<String> = places
                .iter()
                .enumerate()
                .map(|(i, s)| format!("{}. {}", i + 1, s.display()))
                .collect();
            if let Some(i) = self.pick("quest place", 380.0, &rows, at) {
                self.o.quests_page.stop = i;
                self.way = Some((Way::Route, places[i].clone()));
            }
            self.end_row();
        }
        let ways = [
            (
                Way::Go,
                "Go",
                "Plans the way there, by foot, portals and recalls, and walks it.",
            ),
            (
                Way::Route,
                "Route",
                "Only plans the way. The Navigation window shows it.",
            ),
            (
                Way::Arrow,
                "Arrow",
                "Only makes it your waypoint, so the arrow points at it.",
            ),
        ];
        for (way, label, tip) in ways {
            if self.key(&format!("quest {label}"), label, tip) {
                self.way = Some((way, places[at].clone()));
            }
        }
        let says = self.o.pages.nav_message.clone();
        if !says.is_empty() {
            self.say(t.dim, &says);
        }
        self.end_row();
    }
}
