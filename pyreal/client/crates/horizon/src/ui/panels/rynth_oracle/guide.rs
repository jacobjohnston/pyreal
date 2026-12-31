//! The Guide tab: the wiki's quests, kill tasks, society quests and contracts, with how far the
//! character's stamps are into each.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pyreal_rynth_oracle::catalog::Catalog;
use pyreal_rynth_oracle::command::GuideList;
use pyreal_rynth_oracle::flags::Flag;
use pyreal_rynth_oracle::guide::{stamp_key, Contract, Guide, GuideQuest};
use pyreal_rynth_oracle::places::Stop;
use pyreal_rynth_oracle::progress::{
    flag_label, kill_tag, rank_order, repeat_text, GuideState, KillState, StampState,
};
use pyreal_rynth_oracle::timer::{flag_state, is_kill_task, TimerState};
use pyreal_rynth_oracle::{matches_all, terms, time};
use pyreal_rynthai_panel::flat::Entry;
use pyreal_rynthai_panel::theme::{fixed, Theme};

use super::page::{Column, Page, Way};
use super::state::{Oracle, Want};
use super::GUIDE_SEARCH;
use crate::draw::Rect;
use crate::ui::panels::rynth_settings::GUIDE_TAB;

const PAGE: usize = 40;
/// How wide the list stands beside the quest opened.
const LIST_W: f32 = 310.0;
const MAX_STEPS: usize = 40;
const MAX_MISSING: usize = 12;
/// The places and the notes shown of one step.
const PER_STEP: usize = 4;

/// The colors a state is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Good,
    Wait,
    Gold,
    Plain,
}

impl Tone {
    const fn color(self, t: Theme) -> u32 {
        match self {
            Self::Good => fixed::ST_TEXT,
            Self::Wait => t.text,
            Self::Gold => fixed::GOLD,
            Self::Plain => t.dim,
        }
    }

    const fn of(s: GuideState) -> Self {
        match s {
            GuideState::Done => Self::Good,
            GuideState::PartWaiting => Self::Wait,
            GuideState::PartReady => Self::Gold,
            GuideState::NotDone => Self::Plain,
        }
    }

    const fn of_kill(s: KillState) -> Self {
        match s {
            KillState::TurnIn => Self::Gold,
            KillState::Counting | KillState::Waiting => Self::Wait,
            KillState::Ready | KillState::Completed => Self::Good,
            KillState::NotStarted => Self::Plain,
        }
    }
}

#[derive(Debug, Clone)]
struct Row {
    /// `w:` a quest's title, `k:` a kill counter's flag or `c:` a contract's title.
    key: String,
    label: String,
    status: String,
    tip: String,
    tone: Tone,
    /// A kill task's "1st" or "Again".
    done_before: Option<bool>,
    hide: bool,
    order: usize,
}

/// The tab's own state.
#[derive(Debug, Default)]
pub struct GuidePage {
    pub list: GuideList,
    search: String,
    page: usize,
    chosen: String,
    message: String,
    rows: Vec<Row>,
    key: String,
    /// The quest list's quests by name in lower case, as of a revision of the list.
    names: HashMap<String, String>,
    names_of: Option<u32>,
}

impl GuidePage {
    pub fn show(&mut self, list: GuideList, select: Option<String>) {
        self.list = list;
        self.search.clear();
        self.page = 0;
        if let Some(key) = select {
            self.chosen = key;
        }
    }

    fn read_names(&mut self, catalog: &Catalog) {
        if self.names_of == Some(catalog.revision) {
            return;
        }
        self.names_of = Some(catalog.revision);
        self.names.clear();
        for q in catalog.quests() {
            if !q.is_new && !q.name.is_empty() {
                self.names
                    .entry(q.name.to_lowercase())
                    .or_insert_with(|| q.flag.clone());
            }
        }
    }
}

fn haystack(q: &GuideQuest) -> String {
    format!(
        "{} {} {} {} {} {}",
        q.title,
        q.starts_with,
        q.starts_at,
        q.kind,
        q.loot.join(" "),
        q.stamps().join(" ")
    )
}

/// What a kill counter is of: the server's words, or its flag split into words.
fn counter_label(f: &Flag) -> String {
    if f.description.len() > 1 {
        f.description.clone()
    } else {
        flag_label(&f.key)
    }
}

impl Oracle {
    /// Whether the quest list's quest of this name is done; `None` without one.
    fn listed_done(&self, title: &str) -> Option<bool> {
        let flag = self.guide_page.names.get(&title.to_lowercase())?;
        Some(self.catalog.get(flag)?.is_complete(&self.flags))
    }

    fn quest_row(&self, q: &GuideQuest) -> Row {
        let r = self.progress().row(q, self.listed_done(&q.title));
        Row {
            key: format!("w:{}", q.title),
            label: q.title.clone(),
            status: r.status,
            tip: r.tip,
            tone: Tone::of(r.state),
            done_before: None,
            hide: r.hide_when_done,
            order: 0,
        }
    }

    /// A contract's row: how the first quest it is for stands.
    fn contract_row(&self, c: &Contract) -> Row {
        let mut row = Row {
            key: format!("c:{}", c.title),
            label: c.name.clone(),
            status: String::new(),
            tip: String::new(),
            tone: Tone::Plain,
            done_before: None,
            hide: false,
            order: 0,
        };
        if let Some(q) = c.quests.iter().find_map(|t| self.guide.find(t)) {
            let of = self.quest_row(q);
            row.status = of.status;
            row.tip = format!("{}: {}", q.title, of.tip);
            row.tone = of.tone;
            row.hide = of.hide;
        } else if !c.level.is_empty() {
            row.status = format!("L{}", c.level);
        }
        row
    }

    /// The rows of the list shown; made again when what they show changes, or each minute.
    fn guide_rows(&mut self) -> Vec<Row> {
        self.guide_page.read_names(&self.catalog);
        let p = &self.guide_page;
        let key = format!(
            "{:?}|{}|{}|{}|{}|{}|{}|{}|{}",
            p.list,
            p.search,
            self.settings.guide_hide_done,
            self.guide_revision,
            self.flags.revision,
            self.stamp_revision,
            self.kills.revision,
            self.catalog.revision,
            self.now / 60
        );
        if key == p.key {
            return std::mem::take(&mut self.guide_page.rows);
        }
        let words = terms(&p.search);
        let mut rows = match p.list {
            GuideList::KillTasks => self.kill_rows(&words),
            GuideList::Contracts => self
                .guide
                .contracts
                .iter()
                .filter(|c| {
                    let text = format!(
                        "{} {} {} {}",
                        c.name,
                        c.description,
                        c.source,
                        c.quests.join(" ")
                    );
                    matches_all(&text, &words)
                })
                .map(|c| self.contract_row(c))
                .collect(),
            GuideList::Society => self
                .guide
                .quests
                .iter()
                .filter_map(|q| {
                    let rank = self.guide.society_rank(q);
                    let text = format!("{rank} {}", haystack(q));
                    (!rank.is_empty() && matches_all(&text, &words)).then(|| Row {
                        label: format!("{rank}: {}", q.title),
                        order: rank_order(rank),
                        ..self.quest_row(q)
                    })
                })
                .collect(),
            list => self
                .guide
                .quests
                .iter()
                .filter(|q| match list {
                    GuideList::Story => q.is_one_time(),
                    GuideList::Dailies => q.is_daily(),
                    GuideList::Weekly => q.is_weekly(),
                    _ => true,
                })
                .filter(|q| matches_all(&haystack(q), &words))
                .map(|q| self.quest_row(q))
                .collect::<Vec<_>>(),
        };
        if self.settings.guide_hide_done {
            rows.retain(|r| !r.hide);
        }
        if matches!(
            p.list,
            GuideList::KillTasks | GuideList::Society | GuideList::Contracts
        ) {
            rows.sort_by_cached_key(|r| (r.order, r.label.to_lowercase()));
        }
        self.guide_page.key = key;
        rows
    }

    fn kill_rows(&self, words: &[String]) -> Vec<Row> {
        let mut named = HashSet::new();
        let mut rows = Vec::new();
        for q in self
            .guide
            .quests
            .iter()
            .filter(|q| self.guide.is_kill_task(q))
        {
            let k = self.progress().kill(q, self.listed_done(&q.title));
            named.extend(k.counter.as_deref().map(stamp_key));
            named.extend(q.stamps().into_iter().map(stamp_key));
            if matches_all(&haystack(q), words) {
                rows.push(Row {
                    key: format!("w:{}", q.title),
                    label: q.title.clone(),
                    status: k.status,
                    tip: String::new(),
                    tone: Tone::of_kill(k.state),
                    done_before: Some(k.done_before),
                    hide: matches!(k.state, KillState::Waiting | KillState::Completed),
                    order: k.state as usize,
                });
            }
        }
        // The counters no guide's kill task names are listed too.
        for f in self.flags.flags().values() {
            let text = format!("{} {}", f.key, f.description);
            if !is_kill_task(f) || named.contains(&stamp_key(&f.key)) || !matches_all(&text, words)
            {
                continue;
            }
            let (state, text) = flag_state(f, true, self.now);
            let (state, status) = match state {
                TimerState::InProgress => (
                    KillState::Counting,
                    format!("{} / {}", f.solves, f.max_solves),
                ),
                TimerState::Waiting => (KillState::Waiting, format!("Done {text}")),
                TimerState::Done => (KillState::Completed, "Completed".into()),
                TimerState::Ready => (KillState::Ready, "Ready".into()),
            };
            rows.push(Row {
                key: format!("k:{}", f.key),
                label: counter_label(f),
                status,
                tip: String::new(),
                tone: Tone::of_kill(state),
                done_before: Some(state != KillState::Counting),
                hide: matches!(state, KillState::Waiting | KillState::Completed),
                order: state as usize,
            });
        }
        rows
    }

    /// Why a stamp reads as it does: the flag it matched, or that none did.
    fn stamp_why(&self, stamp: &str) -> String {
        if self.stamps.contains(&stamp_key(stamp)) {
            return "Stamped this session: the server said so in chat.".into();
        }
        if let Some(f) = self.progress().flag_of(stamp) {
            let when = f.completed.map_or_else(String::new, |at| {
                format!(", last {}", time::date_time(at, self.offset))
            });
            let left = f.wait(self.now);
            let timer = if f.repeat <= 0 {
                String::new()
            } else if left > 0 {
                format!("; again in {}", time::short(left))
            } else {
                "; its timer is up".into()
            };
            return format!(
                "Your quest flag {}: {} solves{when}{timer}.",
                f.key, f.solves
            );
        }
        self.flags.last_read.map_or_else(
            || "Your quest flags haven't been read yet (Refresh).".into(),
            |at| {
                format!(
                    "No quest flag named like {stamp} in your /myquests ({} flags, read {}).",
                    self.flags.flags().len(),
                    time::hour_minute(at, self.offset)
                )
            },
        )
    }
}

impl Page<'_, '_, '_, '_> {
    pub fn guide(&mut self) {
        let t = self.t();
        let o = &*self.o;
        let status = &o.wiki_status;
        let says = if o.settings.wiki_on {
            let lead = if o.wiki_running { "reading... " } else { "" };
            format!("AC Community Wiki: {lead}{status}")
        } else if o.guide.is_empty() {
            "AC Community Wiki feed: off (nothing is fetched).".into()
        } else {
            format!("AC Community Wiki feed: off; the copy saved earlier: {status}")
        };
        let guide = Arc::clone(&self.o.guide);
        self.line(t.dim, &says);
        if guide.is_empty() {
            self.gap(6.0);
            self.para(t.text, "No quest guide yet. The AC Community Wiki feed gives one on any server once you turn it on.");
            if self.key(
                "guide settings",
                "Guide settings",
                "Opens RynthSuite Settings on its Guide page.",
            ) {
                self.o.wants.push(Want::Settings(GUIDE_TAB));
            }
            return;
        }
        let list = self.o.guide_page.list;
        for l in GuideList::ALL {
            if self.choice(&format!("guide {}", l.name()), l.name(), l == list) {
                self.o.guide_page.list = l;
                self.o.guide_page.page = 0;
            }
        }
        self.end_row();
        let hide = self.o.settings.guide_hide_done;
        if let Some(v) = self.check("guide hide done", "Hide done", hide, "Leaves out the quests that are done with nothing to do now: one-time quests done, and quests whose timer is running.") {
            self.o.settings.guide_hide_done = v;
            self.o.save();
            self.o.guide_page.page = 0;
        }
        let mut search = std::mem::take(&mut self.o.guide_page.search);
        let was = search.clone();
        self.entry(
            "guide search",
            GUIDE_SEARCH,
            180.0,
            &mut search,
            Entry::filter("Search"),
            "Words to find: a quest's name, who and where it starts, its items or stamps.",
        );
        if was != search {
            self.o.guide_page.page = 0;
        }
        self.o.guide_page.search = search;
        let says = self.o.guide_page.message.clone();
        if !says.is_empty() {
            self.say(t.dim, &says);
        }
        self.end_row();
        let rows = self.o.guide_rows();
        if self.o.guide_page.list == GuideList::KillTasks {
            self.kill_summary(&guide);
        }
        self.guide_list(&rows);
        self.guide_detail(&guide);
        self.o.guide_page.rows = rows;
    }

    fn kill_summary(&mut self, guide: &Guide) {
        let (mut counting, mut turn_in, mut ready) = (0, 0, 0);
        for q in guide.quests.iter().filter(|q| guide.is_kill_task(q)) {
            match self
                .o
                .progress()
                .kill(q, self.o.listed_done(&q.title))
                .state
            {
                KillState::Counting => counting += 1,
                KillState::TurnIn => turn_in += 1,
                KillState::Ready => ready += 1,
                _ => {}
            }
        }
        let read = self.o.flags.last_read.map_or_else(
            || "not read yet".into(),
            |at| format!("read {} ago", time::short(self.o.now - at)),
        );
        let dim = self.t().dim;
        self.line_tip(dim, &format!("Kill tasks: {counting} counting, {turn_in} to turn in, {ready} ready | /myquests {read}"), "The kills come from your quest flags (/myquests): each task's counter. A kill line in chat moves the count at once, and with this list open the flags are read again after kills, at most once a minute.");
    }

    /// The list on the left, and where it leaves the quest opened.
    fn guide_list(&mut self, rows: &[Row]) {
        let t = self.t();
        self.gap(2.0);
        let w = self.u(LIST_W).min(self.body.w * 0.5).round();
        let whole = self.rest();
        self.body = Rect::new(whole.x, whole.y, w, whole.h);
        self.area = self.body;
        let page = self.o.guide_page.page;
        let to = if rows.len() > PAGE {
            self.pager("guide page", page, rows.len(), PAGE)
        } else {
            0
        };
        self.o.guide_page.page = to;
        if to != page {
            self.scroll_to_top("guide scroll");
        }
        let left = self.rest();
        self.scrolled("guide scroll", left);
        let tags = rows.iter().any(|r| r.done_before.is_some());
        let mut columns = vec![Column("", 0.0)];
        if tags {
            columns.push(Column("", 42.0));
        }
        columns.push(Column("", 100.0));
        let at = self.columns(&columns);
        let state = at[at.len() - 1];
        for (i, r) in rows.iter().enumerate().skip(to * PAGE).take(PAGE) {
            let on = self.o.guide_page.chosen == r.key;
            let Some((y, click)) = self.table_row(&r.key, i, on) else {
                continue;
            };
            self.cell(&at[0], y, t.text, &r.label);
            let mut tag_tip = "";
            if let Some(before) = r.done_before {
                let (tag, tip) = kill_tag(before);
                let color = if before { fixed::ST_TEXT } else { fixed::GOLD };
                self.cell(&at[1], y, color, tag);
                tag_tip = tip;
            }
            self.cell(&state, y, r.tone.color(t), &r.status);
            self.row_tip(y, &r.label, &[&r.status, &r.tip, tag_tip]);
            if click {
                self.o.guide_page.chosen.clone_from(&r.key);
                self.scroll_to_top("guide detail");
            }
        }
        if rows.is_empty() {
            self.line(t.dim, "Nothing here matches.");
        }
        self.close();
        let gap = self.u(8.0);
        self.body = Rect::new(whole.x + w + gap, whole.y, whole.w - w - gap, whole.h);
        self.y = whole.y;
    }

    fn guide_detail(&mut self, guide: &Guide) {
        let t = self.t();
        let r = self.body;
        self.scrolled("guide detail", r);
        let chosen = self.o.guide_page.chosen.clone();
        let (kind, name) = chosen.split_at_checked(2).unwrap_or(("", ""));
        let contract = || guide.contracts.iter().find(|c| c.title == name);
        match kind {
            "w:" if guide.find(name).is_some() => {
                if let Some(q) = guide.find(name) {
                    self.guide_quest(guide, q);
                }
            }
            "k:" if self.o.flags.get(name).is_some() => self.kill_flag(name),
            "c:" if contract().is_some() => {
                if let Some(c) = contract() {
                    self.contract(guide, c);
                }
            }
            _ => self.line(t.dim, "Pick a quest on the left."),
        }
        self.close();
    }

    fn go_key(&mut self, name: &str, label: &str, place: &str) {
        let tip = format!("Navigation plans the way to {place} and walks it.");
        if self.key(name, label, &tip) {
            self.way = Some((Way::Go, Stop::place(place)));
        }
    }

    fn wiki_page(&mut self, url: &str) {
        if !url.is_empty()
            && self.key(
                "guide wiki page",
                "Wiki page",
                &format!("Prints the page's address in chat: {url}"),
            )
        {
            self.o.print(url);
        }
    }

    fn guide_quest(&mut self, guide: &Guide, q: &GuideQuest) {
        let t = self.t();
        self.para(fixed::GOLD, &q.title);
        let wait = self.o.progress().wait(q);
        let mut says = repeat_text(q);
        if wait > 0 {
            says.push_str(&format!(", again in {}", time::short(wait)));
        }
        self.para(t.dim, &says);
        let row = self.o.quest_row(q);
        self.para(row.tone.color(t), &row.tip);
        let rank = guide.society_rank(q);
        let facts: Vec<String> = [
            ("Level ", q.level.as_str()),
            ("rec. ", &q.recommended_level),
            ("", &q.kind),
            ("", &q.time),
            ("Society: ", rank),
        ]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}{v}"))
        .collect();
        if !facts.is_empty() {
            self.para(t.dim, &facts.join(" | "));
        }
        if guide.is_kill_task(q) {
            self.kill_line(q);
        }
        self.wiki_page(&q.url);
        self.say(t.dim, "From the AC Community Wiki");
        self.end_row();
        if !q.starts_with.is_empty() || !q.starts_at.is_empty() {
            let mut says = String::from("Starts");
            if !q.starts_with.is_empty() {
                says.push_str(&format!(" with {}", q.starts_with));
            }
            if !q.starts_at.is_empty() {
                says.push_str(&format!(" at {}", q.starts_at));
            }
            self.para(t.text, &says);
            let place = if q.starts_at.is_empty() {
                &q.starts_with
            } else {
                &q.starts_at
            };
            self.go_key("guide start", "Go", place);
            let says = self.o.pages.nav_message.clone();
            if !says.is_empty() {
                self.say(t.dim, &says);
            }
            self.end_row();
        }
        if !q.overview.is_empty() {
            self.para(t.text, &q.overview);
        }
        self.stamp_summary(q);
        self.section(if q.steps.is_empty() {
            "Steps (the page has no walkthrough)"
        } else {
            "Steps"
        });
        self.steps(q);
        if !q.extra_stamps.is_empty() {
            self.para(t.dim, "Also stamps (the page doesn't say which step):");
            for s in &q.extra_stamps {
                self.stamp_line(q, s);
            }
        }
        if !q.loot.is_empty() {
            self.section("Loot");
            self.para(t.text, &q.loot.join(", "));
        }
        if !q.rewards.is_empty() && self.fold("guide rewards", "Rewards", false) {
            for r in &q.rewards {
                if r.ends_with(':') {
                    self.para(t.text, r);
                } else {
                    self.para_in(10.0, t.text, &format!("- {r}"));
                }
            }
        }
    }

    /// The steps: done, passed without a stamp of their own, next or still to do.
    fn steps(&mut self, q: &GuideQuest) {
        let t = self.t();
        let p = self.o.progress();
        let done: Vec<bool> = q
            .steps
            .iter()
            .map(|s| {
                !s.stamps.is_empty()
                    && s.stamps
                        .iter()
                        .all(|x| p.stamp_state(q, x) == StampState::Done)
            })
            .collect();
        let last = done.iter().rposition(|d| *d).unwrap_or(0);
        let passed = |i: usize| i < last && !done[i] && q.steps[i].stamps.is_empty();
        let next = (0..q.steps.len()).find(|i| !done[*i] && !passed(*i));
        for (i, s) in q.steps.iter().enumerate().take(MAX_STEPS) {
            let (mark, color, tip) = if done[i] {
                ("[x]", fixed::ST_TEXT, "")
            } else if passed(i) {
                (
                    "[~]",
                    t.dim,
                    "No stamp of its own; a step after it is done, so the quest went past it.",
                )
            } else if next == Some(i) {
                ("[>]", fixed::GOLD, "The next step to do.")
            } else {
                ("[ ]", t.text, "")
            };
            let top = self.y;
            self.para(color, &format!("{mark} {}. {}", i + 1, s.text));
            let r = Rect::new(self.area.x, top, self.area.w, self.y - top);
            if !tip.is_empty() && self.ui.ctx.over_quiet(&r) {
                self.ui.tip(tip, &[]);
            }
            for (k, c) in s.coords.iter().enumerate().take(PER_STEP) {
                self.go_key(&format!("step {i} {k}"), &format!("Go {c}"), c);
            }
            for n in s.notes.iter().take(PER_STEP) {
                self.para_in(20.0, t.dim, n);
            }
            for x in &s.stamps {
                self.stamp_line(q, x);
            }
        }
        if q.steps.len() > MAX_STEPS {
            let more = q.steps.len() - MAX_STEPS;
            self.line(t.dim, &format!("... {more} more steps on the wiki page."));
        }
    }

    fn stamp_line(&mut self, q: &GuideQuest, stamp: &str) {
        let (color, says) = match self.o.progress().stamp_state(q, stamp) {
            StampState::Done => (fixed::ST_TEXT, format!("[x] stamped {stamp}")),
            StampState::Earlier => (
                fixed::GOLD,
                format!("[ ] {stamp}, done on an earlier run and ready again"),
            ),
            StampState::Missing => (fixed::HP_TEXT, format!("[ ] {stamp}, not stamped yet")),
        };
        self.end_row();
        let r = Rect::new(self.area.x, self.y, self.area.w, self.u(16.0));
        if self.ui.ctx.over_quiet(&r) {
            let why = self.o.stamp_why(stamp);
            self.ui.tip(stamp, &[&why]);
        }
        self.para_in(24.0, color, &says);
    }

    /// How many stamps count now, and each still to get with its step.
    fn stamp_summary(&mut self, q: &GuideQuest) {
        let t = self.t();
        let all = q.stamps();
        if all.is_empty() {
            self.para(t.dim, "The page lists no stamps for this quest, so its steps can't be ticked: they are a guide only.");
            return;
        }
        let step_of = |stamp: &str| {
            let key = stamp_key(stamp);
            let holds = |s: &&String| stamp_key(s) == key;
            q.steps
                .iter()
                .position(|s| s.stamps.iter().any(|x| holds(&x)))
        };
        let p = self.o.progress();
        let missing: Vec<(String, bool)> = all
            .iter()
            .filter_map(|s| {
                let state = p.stamp_state(q, s);
                let earlier = state == StampState::Earlier;
                let step =
                    step_of(s).map_or_else(|| "no step".into(), |i| format!("step {}", i + 1));
                let again = if earlier {
                    ", done on an earlier run: ready again"
                } else {
                    ""
                };
                (state != StampState::Done).then(|| (format!("- {s} ({step}{again})"), earlier))
            })
            .collect();
        let run = if q.repeat_secs == 0 { "" } else { " this run" };
        if missing.is_empty() {
            let says = format!("All {} stamps done{run}.", all.len());
            self.line(fixed::ST_TEXT, &says);
            return;
        }
        let now = all.len() - missing.len();
        let color = if now > 0 { fixed::GOLD } else { t.dim };
        let says = format!("{now} of {} stamps done{run}. Still to get:", all.len());
        self.para(color, &says);
        for (says, earlier) in missing.iter().take(MAX_MISSING) {
            let color = if *earlier {
                fixed::GOLD
            } else {
                fixed::HP_TEXT
            };
            self.para_in(12.0, color, says);
        }
        if missing.len() > MAX_MISSING {
            let more = missing.len() - MAX_MISSING;
            self.para_in(12.0, t.dim, &format!("... and {more} more."));
        }
        if self.o.flags.last_read.is_none() {
            self.para(
                t.dim,
                "Your quest flags haven't been read yet: press Refresh.",
            );
        }
    }

    fn kill_line(&mut self, q: &GuideQuest) {
        let t = self.t();
        let k = self.o.progress().kill(q, self.o.listed_done(&q.title));
        let says = if k.counter.is_some() || k.from_chat {
            let goal = if k.goal > 0 {
                k.goal.to_string()
            } else {
                "?".into()
            };
            let left = if k.goal > k.kills {
                format!(" ({} left)", k.goal - k.kills)
            } else {
                String::new()
            };
            format!("Kills: {} / {goal}{left}", k.kills)
        } else if k.goal > 0 {
            format!("Kills: not started (the task is {} kills)", k.goal)
        } else {
            "Kills: not started".into()
        };
        let before = if k.done_before {
            "done before"
        } else {
            "first time"
        };
        let says = format!("{says}. {} ({before})", k.status);
        self.para(Tone::of_kill(k.state).color(t), &says);
        let from = match k.counter.as_deref().and_then(|c| self.o.flags.get(c)) {
            _ if k.from_chat => "From the last kill line in chat.".into(),
            Some(f) => format!(
                "From /myquests: {} ({} of {}).",
                f.key, f.solves, f.max_solves
            ),
            None if q.starts_with.is_empty() => "No counter flag in /myquests yet.".into(),
            None => format!(
                "No counter flag in /myquests yet (talk to {} to start it).",
                q.starts_with
            ),
        };
        self.para(t.dim, &from);
    }

    /// A kill counter only `/myquests` knows.
    fn kill_flag(&mut self, flag: &str) {
        let t = self.t();
        let Some(f) = self.o.flags.get(flag).cloned() else {
            return;
        };
        self.para(fixed::GOLD, &counter_label(&f));
        let left = if f.solves < f.max_solves {
            format!(" ({} left)", f.max_solves - f.solves)
        } else {
            String::new()
        };
        self.line(
            t.text,
            &format!("Kills: {} / {}{left}", f.solves, f.max_solves),
        );
        let (state, text) = flag_state(&f, true, self.o.now);
        let again = if state == TimerState::Waiting {
            "again in "
        } else {
            ""
        };
        self.line(t.dim, &format!("State: {again}{text}"));
        if !f.description.is_empty() {
            self.para(t.text, &f.description);
        }
        self.para(
            t.dim,
            &format!("Flag {}: no guide's kill task names this counter.", f.key),
        );
    }

    fn contract(&mut self, guide: &Guide, c: &Contract) {
        let t = self.t();
        self.para(fixed::GOLD, &c.name);
        if !c.level.is_empty() {
            self.line(t.dim, &format!("Recommended level {}", c.level));
        }
        if !c.description.is_empty() {
            self.para(t.text, &c.description);
        }
        if !c.source.is_empty() {
            self.para(t.text, &format!("Where: {}", c.source));
        }
        if !c.npc.is_empty() {
            self.go_key("contract go", &format!("Go to {}", c.npc), &c.npc);
            let says = self.o.pages.nav_message.clone();
            if !says.is_empty() {
                self.say(t.dim, &says);
            }
            self.end_row();
        }
        if !c.quests.is_empty() {
            self.section(if c.quests.len() == 1 {
                "The quest it is for"
            } else {
                "The quests it is for"
            });
        }
        for (i, title) in c.quests.iter().enumerate().take(10) {
            let Some(q) = guide.find(title) else {
                self.para(t.dim, &format!("{title} (no page in the guide)"));
                continue;
            };
            let row = self.o.quest_row(q);
            if self.key(
                &format!("contract quest {i}"),
                "Open",
                "Opens the quest in the All list: its steps and where it stands.",
            ) {
                self.o
                    .guide_page
                    .show(GuideList::All, Some(row.key.clone()));
            }
            self.say(t.text, &q.title);
            self.say(row.tone.color(t), &row.status);
            self.end_row();
        }
        self.wiki_page(&c.url);
        self.end_row();
    }
}
