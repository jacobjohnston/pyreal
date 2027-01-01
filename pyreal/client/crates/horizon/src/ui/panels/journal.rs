//! The Journal (the contracts the player holds, each with its notes, contact and places, and
//! Abandon; the notebook, in its own module; every timer in one list; and the deaths, in the
//! recap module), and the Profile tab's
//! titles and life facts, doing what the game's contracts, titles and character information
//! panels do.

use pyreal_client_contract::journal::JournalAction;
use pyreal_client_contract::view::CharacterInfo;
use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::known_servers::QuestCommand;
use pyreal_primitives::EraFeatures;

use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::hud::glyphs::{self, Glyph};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// Seconds as the game counts an age: days, hours, minutes and seconds, the largest first and
/// the zero ones left out.
#[must_use]
pub fn duration_words(seconds: i64) -> String {
    let s = seconds.max(0);
    let parts = [
        (s / 86_400, "day"),
        (s / 3_600 % 24, "hour"),
        (s / 60 % 60, "minute"),
        (s % 60, "second"),
    ];
    let words: Vec<String> = parts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, w)| format!("{n} {w}{}", if *n == 1 { "" } else { "s" }))
        .collect();
    if words.is_empty() {
        "0 seconds".to_owned()
    } else {
        words.join(", ")
    }
}

/// The rows of the Profile tab's LIFE section above the innate attributes.
fn life_rows(info: &CharacterInfo, features: &EraFeatures) -> Vec<(&'static str, String)> {
    use pyreal_presentation::character as sheet;
    let mut rows = Vec::new();
    if let Some(t) = info.created {
        let born = pyreal_client_contract::ctime::strftime_c(i64::from(t), info.utc_offset_secs);
        rows.push(("Born", born));
    }
    if let Some(age) = info.age {
        rows.push(("Age", duration_words(i64::from(age))));
    }
    rows.push(("Deaths", info.num_deaths.to_string()));
    if features.endurance_benefits {
        let resists = sheet::resist_band(info.strength, info.endurance);
        // The two always share a word, so they share a row.
        rows.push(("Natural and drain resistances", resists.to_owned()));
        let regeneration = sheet::regeneration_band(info.strength, info.endurance);
        rows.push(("Regeneration bonus", regeneration.to_owned()));
    }
    // The weapon masteries stay off the sheet: since Spring 2014 they make no difference.
    if info.summoning_mastery > 0 {
        let mastery = sheet::summoning_mastery_name(info.summoning_mastery);
        rows.push(("Summoning mastery", mastery.to_owned()));
    }
    rows
}

/// The contract's labels.
const TIMER: &str = "Timer";
const CONTACT: &str = "Contact";
const CONTACT_AT: &str = "Contact is at";
const QUEST_AREA: &str = "Quest area";

/// The game's word for a contract with no timer.
const NO_TIMER: &str = "None";

/// One fact about a contract: words, or a place with its coordinates outdoors and the waypoint's
/// name.
enum Fact<'a> {
    Text(&'a str),
    Place(&'a str, Option<(f64, f64)>, &'a str),
}

/// `glyph` over `r`, gold where `lit`, else in the dim words' colour.
fn mark(p: &mut Painter<'_>, ctx: &Ctx<'_>, glyph: Glyph, r: Rect, lit: bool) {
    let colour = if lit {
        ctx.colours.heading()
    } else {
        ctx.colours.dim()
    };
    glyphs::draw(p, glyph, r, colour, ctx.colours.edge());
}

/// A faint gold line across the pane.
fn rule(p: &mut Painter<'_>, ctx: &Ctx<'_>, x: f32, y: f32, w: f32) {
    let k = p.scale;
    p.fill(
        Rect::new(x, y, w, k.max(1.0)),
        crate::draw::with_alpha(ctx.colours.heading(), 0.35),
    );
}

/// The quill over `text`, in the middle of `r`, where there is nothing to show.
fn empty_note(p: &mut Painter<'_>, ctx: &Ctx<'_>, style: &TextStyle, r: Rect, text: &str) {
    let k = p.scale;
    let side = 32.0 * k;
    let middle = r.y + r.h / 2.0;
    mark(
        p,
        ctx,
        glyphs::QUILL,
        Rect::new(
            r.x + (r.w - side) / 2.0,
            middle - side - 6.0 * k,
            side,
            side,
        ),
        false,
    );
    p.text_in(
        style,
        Rect::new(r.x, middle, r.w, p.line_height(style)),
        Align::Centre,
        text,
    );
}

/// The Journal's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalTab {
    Contracts,
    Notebook,
    Timers,
    Deaths,
    Sense,
    Spawns,
    Exploration,
}

impl JournalTab {
    /// The glyph before its name.
    #[must_use]
    pub(crate) const fn glyph(self) -> Glyph {
        match self {
            Self::Contracts => glyphs::QUILL,
            Self::Notebook => glyphs::PAGE,
            Self::Timers => glyphs::HOURGLASS,
            Self::Deaths => glyphs::TOMBSTONE,
            Self::Sense => glyphs::EYE,
            Self::Spawns => glyphs::TREASURE_CHEST,
            Self::Exploration => glyphs::PIN,
        }
    }
}

/// The world policy's key for the Timers tab's views, Refresh and notices for every timer.
pub const QUEST_TIMERS: &str = "quest_timers";

/// The least time, in seconds, between two Refresh presses: servers answer `/myquests` once a
/// minute.
pub const REFRESH_SECONDS: f64 = 60.0;

/// What the Timers tab lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TimersView {
    /// The timers running or lately ready.
    #[default]
    Running,
    /// Every quest the character has a flag for.
    Every,
    /// The kill tasks held.
    Kills,
}

/// One running or lately ready timer on the Timers tab: what it is called, when it is ready on
/// the game's clock, where it comes from, and what its button does.
#[derive(Debug, Clone, PartialEq)]
pub struct TimerRow {
    pub title: String,
    pub ready_at: f64,
    /// How many times it was solved, or a kill task's kills, with the most there are.
    pub done: String,
    /// Done for good: no more solves.
    pub from: &'static str,
    pub action: TimerAction,
    /// What the quest tracker pins for it.
    pub pin: Option<super::tracker::Pin>,
    pub finished: bool,
}

/// A quest's solves for the Done column: 3, or 3 of 10 where it has a limit.
#[must_use]
pub fn done_words(q: &pyreal_client_contract::journal::QuestTimerView) -> String {
    if q.max_solves > 0 {
        format!("{} of {}", q.solves, q.max_solves)
    } else {
        q.solves.to_string()
    }
}

/// Whether a quest is a kill task, by its name: one that counts up to a limit, as RynthOracle
/// tells one.
#[must_use]
pub fn is_kill_task(q: &pyreal_client_contract::journal::QuestTimerView) -> bool {
    let name = q.name.to_lowercase();
    let counter = name.contains("killcount")
        || name.contains("slayerquest")
        || name
            .split_once("totalgolem")
            .is_some_and(|(_, rest)| rest.contains("dead"))
        || name.ends_with("kills");
    name.contains("killtask")
        || q.title.to_lowercase().contains("kill task")
        || (counter && q.max_solves > 0)
}

/// Every quest the character holds, or its kill tasks: ready ones first, then the soonest, then
/// those done for good.
#[must_use]
pub fn quest_rows(state: &GameState, kill_tasks: bool) -> Vec<TimerRow> {
    let mut rows: Vec<TimerRow> = state
        .journal
        .quests
        .iter()
        .filter(|q| !kill_tasks || is_kill_task(q))
        .map(|q| TimerRow {
            title: q.title.clone(),
            ready_at: q.ready_at.unwrap_or(f64::INFINITY),
            done: done_words(q),
            from: if is_kill_task(q) {
                "Kill task"
            } else {
                "Quest"
            },
            action: TimerAction::Track,
            pin: Some(super::tracker::Pin::Quest(q.name.clone())),
            finished: q.ready_at.is_none(),
        })
        .collect();
    rows.sort_by(|a, b| {
        a.ready_at
            .total_cmp(&b.ready_at)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    rows
}

/// A Timers row's button.
#[derive(Debug, Clone, PartialEq)]
pub enum TimerAction {
    /// Open this notebook page.
    Open(u32),
    /// Start a notebook page's timer for this quest.
    Track,
    /// Show the contracts.
    Contracts,
}

/// Every timer for the Timers tab at `now`: the notebook's running ones, the contracts waiting
/// to repeat, the world's quest timers and those heard in chat, each that is running or ran out
/// since the player arrived; running ones soonest first, then the ready ones, latest first.
#[must_use]
pub fn timer_rows(state: &GameState) -> Vec<TimerRow> {
    timer_rows_with(state, &[])
}

/// [`timer_rows`], with the quests the world last answered `/myquests` with (`asked`) among the
/// world's quest timers.
#[must_use]
pub fn timer_rows_with(
    state: &GameState,
    asked: &[pyreal_client_contract::journal::QuestTimerView],
) -> Vec<TimerRow> {
    let j = &state.journal;
    let now = state.clock;
    let mut rows: Vec<TimerRow> = j
        .pages
        .iter()
        .filter(|p| p.timer_running && p.timer_stamp > 0.0)
        .map(|p| TimerRow {
            title: if p.name().is_empty() {
                format!("Page {}", p.page_number)
            } else {
                p.name().to_owned()
            },
            ready_at: p.timer_stamp,
            from: "Notebook page",
            action: TimerAction::Open(p.page_number),
            pin: super::tracker::Pin::page(p),
            done: String::new(),
            finished: false,
        })
        .collect();
    rows.extend(state.contracts.iter().filter_map(|c| {
        c.repeat_remaining.map(|left| TimerRow {
            title: c.name.clone(),
            ready_at: now + left,
            from: "Contract",
            action: TimerAction::Contracts,
            pin: Some(super::tracker::Pin::Contract(c.contract_id)),
            done: String::new(),
            finished: false,
        })
    }));
    let tracked = |title: &str| {
        j.pages
            .iter()
            .any(|p| p.timer_running && p.name().eq_ignore_ascii_case(title))
    };
    // The world's lines fill the journal's quests too: an asked quest it has is not twice.
    let asked = asked.iter().filter(|a| {
        !j.quests
            .iter()
            .any(|q| q.name.eq_ignore_ascii_case(&a.name))
    });
    rows.extend(j.quests.iter().chain(asked).filter_map(|q| {
        let at = q.ready_at?;
        (q.min_delta > 0 && at > j.since && !tracked(&q.title)).then(|| TimerRow {
            title: q.title.clone(),
            ready_at: at,
            from: if is_kill_task(q) {
                "Kill task"
            } else {
                "Quest"
            },
            action: TimerAction::Track,
            pin: Some(super::tracker::Pin::Quest(q.name.clone())),
            done: done_words(q),
            finished: false,
        })
    }));
    rows.extend(
        j.heard
            .iter()
            .filter(|h| !tracked(&h.title))
            .map(|h| TimerRow {
                title: h.title.clone(),
                ready_at: h.ready_at,
                from: "Heard in chat",
                action: TimerAction::Track,
                pin: Some(super::tracker::Pin::Heard(h.title.clone())),
                done: String::new(),
                finished: false,
            }),
    );
    rows.sort_by(|a, b| {
        let (ra, rb) = (a.ready_at <= now, b.ready_at <= now);
        ra.cmp(&rb).then(if ra {
            b.ready_at.total_cmp(&a.ready_at)
        } else {
            a.ready_at.total_cmp(&b.ready_at)
        })
    });
    rows
}

impl Windows {
    /// The Journal's tabs, in order: the contracts where the world has them, the notebook, the
    /// timers, the deaths, Sense, the monsters where allowed, and the Exploration Markers where
    /// the world has them.
    #[must_use]
    pub fn journal_tabs(&self) -> Vec<JournalTab> {
        let mut tabs = Vec::with_capacity(7);
        if self.has_contracts() {
            tabs.push(JournalTab::Contracts);
        }
        tabs.extend([
            JournalTab::Notebook,
            JournalTab::Timers,
            JournalTab::Deaths,
            JournalTab::Sense,
        ]);
        if self.monsters_allowed {
            tabs.push(JournalTab::Spawns);
        }
        if self.exploration_shown {
            tabs.push(JournalTab::Exploration);
        }
        tabs
    }

    /// The Journal's tab on show.
    #[must_use]
    pub fn journal_page(&self) -> JournalTab {
        let tabs = self.journal_tabs();
        tabs.get(self.journal_tab)
            .copied()
            .unwrap_or(JournalTab::Notebook)
    }

    /// Bring the Journal's `tab` up.
    pub fn show_journal_tab(&mut self, tab: JournalTab) {
        if let Some(i) = self.journal_tabs().iter().position(|t| *t == tab) {
            self.journal_tab = i;
        }
    }

    /// The Journal's tab up now.
    #[must_use]
    pub fn journal_tab_shown(&self) -> Option<JournalTab> {
        self.journal_tabs().get(self.journal_tab).copied()
    }

    /// The Journal: the contracts, the notebook, the timers, the deaths and Sense, a tab each.
    pub(super) fn journal(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let strip = Rect::new(body.x, body.y, body.w, 26.0 * k);
        let tabs = self.journal_tabs();
        let ready = timer_rows_with(state, &self.asked_quests)
            .iter()
            .filter(|r| r.ready_at <= state.clock)
            .count();
        let timers = if ready > 0 {
            format!("Timers ({ready})")
        } else {
            "Timers".to_owned()
        };
        let labels: Vec<&str> = tabs
            .iter()
            .map(|t| match t {
                JournalTab::Contracts => "Contracts",
                JournalTab::Notebook => "Notebook",
                JournalTab::Timers => timers.as_str(),
                JournalTab::Deaths => "Deaths",
                JournalTab::Spawns => "Spawns",
                JournalTab::Sense => "Sense",
                JournalTab::Exploration => "Exploration",
            })
            .collect();
        self.journal_tab = self.journal_tab.min(tabs.len() - 1);
        let page = kit::window_page(p, body);
        let edge = ctx.colours.edge();
        kit::tabs_on_marked(
            p,
            ctx,
            strip,
            page,
            &labels,
            &mut self.journal_tab,
            &mut |p, i, r, colour| {
                if let Some(t) = tabs.get(i) {
                    crate::ui::hud::glyphs::draw(p, t.glyph(), r, colour, edge);
                }
            },
        );
        let body = Rect::new(body.x, body.y + 34.0 * k, body.w, body.h - 34.0 * k);
        if self.journal_page() != JournalTab::Exploration {
            self.exploration_view.sort_open = false;
        }
        match self.journal_page() {
            JournalTab::Contracts => self.contracts(p, ctx, state, body),
            JournalTab::Notebook => self.notebook(p, ctx, state, body, out),
            JournalTab::Timers => self.journal_timers(p, ctx, state, body, out),
            JournalTab::Deaths => self.journal_deaths(p, ctx, state, body),
            JournalTab::Spawns => self.journal_monsters(p, ctx, state, body),
            JournalTab::Sense => self.sense_tab(p, ctx, state, body, out),
            JournalTab::Exploration => self.exploration_tab(p, ctx, state, body, out),
        }
    }

    /// The timers: what each is, how long is left, where it is from, and a button to open its
    /// page or start a page's timer for it.
    fn journal_timers(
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
        // With the world's leave, the views, the Done column, Refresh and the notice setting.
        let more = state.allows_feature(QUEST_TIMERS);
        self.timers_parts.clear();
        let (body, status) = if more {
            let status = self.timers_strip(
                p,
                ctx,
                state,
                Rect::new(body.x, body.y, body.w, 24.0 * k),
                out,
            );
            (
                Rect::new(body.x, body.y + 32.0 * k, body.w, body.h - 32.0 * k),
                status,
            )
        } else {
            self.timers_view = TimersView::Running;
            (body, None)
        };
        let rows = match self.timers_view {
            TimersView::Running => timer_rows_with(state, &self.asked_quests),
            TimersView::Every => quest_rows(state, false),
            TimersView::Kills => quest_rows(state, true),
        };
        let (from_w, button_w, pin_w) = (120.0 * k, 96.0 * k, 64.0 * k);
        let done_w = if more { 84.0 * k } else { 0.0 };
        let cols = |r: Rect| {
            let button = Rect::new(r.right() - button_w, r.y, button_w, r.h);
            let pin = Rect::new(button.x - pin_w - 4.0 * k, r.y, pin_w, r.h);
            let from = Rect::new(pin.x - from_w - 8.0 * k, r.y, from_w, r.h);
            let left = Rect::new(from.x - 100.0 * k, r.y, 92.0 * k, r.h);
            let done = Rect::new(left.x - done_w, r.y, done_w, r.h);
            let title = Rect::new(r.x + 8.0 * k, r.y, done.x - r.x - 16.0 * k, r.h);
            (title, done, left, from, pin, button)
        };
        let head = Rect::new(body.x, body.y, body.w, 22.0 * k);
        let (t, d, l, f, _, _) = cols(head);
        p.text_in(&dim, t, Align::Left, "Timer");
        if more {
            p.text_in(&dim, d, Align::Left, "Done");
        }
        p.text_in(&dim, l, Align::Left, "Ready in");
        p.text_in(&dim, f, Align::Left, "From");
        p.fill(
            Rect::new(head.x, head.bottom(), head.w, k.max(1.0)),
            0x80B3_9555,
        );
        let foot_h = if more {
            36.0 * k
        } else if state.journal.quests_known {
            0.0
        } else {
            40.0 * k
        };
        let list = Rect::new(
            body.x,
            head.bottom() + 2.0 * k,
            body.w,
            body.bottom() - head.bottom() - 2.0 * k - foot_h,
        );
        p.fill(list, 0x6010_0C08);
        if rows.is_empty() {
            let lines = p.wrap(
                &dim,
                match self.timers_view {
                    TimersView::Running => "No timers are running. Start one on a notebook page, or follow a quest timer from chat.",
                    TimersView::Every => "No quests recorded.",
                    TimersView::Kills => "No kill tasks are held.",
                },
                list.w - 60.0 * k,
            );
            let lh = p.line_height(&dim);
            #[allow(clippy::cast_precision_loss)]
            let mut y = list.y + list.h / 2.0 - lh * lines.len() as f32 / 2.0;
            for l in lines {
                p.text_in(&dim, Rect::new(list.x, y, list.w, lh), Align::Centre, &l);
                y += lh;
            }
        }
        let row_h = 30.0 * k;
        let scroll =
            kit::ScrollList::begin(p, ctx, list, rows.len(), row_h, &mut self.timers_scroll);
        for (i, row) in rows.iter().enumerate() {
            let Some(r) = scroll.row(i, row_h - 2.0 * k) else {
                continue;
            };
            if ctx.input.hover(&r) {
                crate::ui::pregame::list_highlight(p, r, false);
            }
            let (t, d, l, f, pin, b) = cols(r);
            self.cut_text(p, ctx, &name, t, &row.title);
            if more {
                p.text_in(&dim, d, Align::Left, &row.done);
            }
            let left = row.ready_at - state.clock;
            let (words, colour) = if row.finished {
                ("Finished".to_owned(), ctx.colours.dim())
            } else if left <= 0.0 {
                ("Ready".to_owned(), super::notebook::READY_COLOUR)
            } else {
                (
                    pyreal_presentation::journal::short_time(left),
                    super::notebook::RUNNING_COLOUR,
                )
            };
            let style = TextStyle::new(Family::Body, 13.0, colour).edge(ctx.colours.edge());
            p.text_in(&style, l, Align::Left, &words);
            p.text_in(&dim, f, Align::Left, row.from);
            let button = Rect::new(b.x, b.y + 2.0 * k, b.w, b.h - 4.0 * k);
            let pin = Rect::new(pin.x, button.y, pin.w, button.h);
            self.pin_button(p, ctx, pin, row.pin.clone(), state);
            match &row.action {
                TimerAction::Open(page) => {
                    if kit::button(p, ctx, button, "Open", true) {
                        self.show_journal_tab(JournalTab::Notebook);
                        out.requests
                            .push(UiRequest::Journal(JournalAction::Goto(*page)));
                    }
                }
                TimerAction::Contracts => {
                    if kit::button(p, ctx, button, "Contracts", true) {
                        self.show_journal_tab(JournalTab::Contracts);
                    }
                }
                TimerAction::Track => {
                    let seconds = left.max(0.0).ceil();
                    if kit::button(p, ctx, button, "Track", left > 0.0) {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let seconds = seconds.min(f64::from(u32::MAX)) as u32;
                        self.show_journal_tab(JournalTab::Notebook);
                        out.requests
                            .push(UiRequest::Journal(JournalAction::TrackTimer {
                                title: row.title.clone(),
                                seconds,
                            }));
                    }
                }
            }
        }
        scroll.end(p, ctx);
        if more {
            let r = Rect::new(
                body.x + 4.0 * k,
                list.bottom() + 8.0 * k,
                body.w - 8.0 * k,
                24.0 * k,
            );
            p.fill(
                Rect::new(body.x, list.bottom() + 3.0 * k, body.w, 1.0 * k),
                0x60C8_B27A,
            );
            let label = "Alert me when quest timers are ready";
            let label_w = 28.0 * k + p.measure(&name, label);
            self.timers_parts
                .push((label.to_owned(), Rect::new(r.x, r.y, label_w, r.h)));
            if let Some(on) = kit::check_row(p, ctx, r, self.quest_notices_all, &name, label) {
                out.settings
                    .push((super::tracker::NOTICES_ALL_KEY.into(), on.to_string()));
            }
            // Across from the setting: when the quests were read, or when Refresh works again.
            if let Some(status) = status {
                let room = (r.w - label_w - 16.0 * k).max(0.0);
                let sw = p.measure(&dim, &status).min(room);
                let at = Rect::new(r.right() - sw, r.y, sw, r.h);
                self.cut_text(p, ctx, &dim, at, &status);
                self.timers_parts.push(("Status".to_owned(), at));
            }
        } else if foot_h > 0.0 {
            let note = Rect::new(body.x, list.bottom() + 4.0 * k, body.w, foot_h - 4.0 * k);
            for (n, l) in p
                .wrap(
                    &dim,
                    "This server does not send quest timers. Timers from NPC chat appear here. Click a timer link in chat to start it on a journal page.",
                    note.w,
                )
                .into_iter()
                .take(2)
                .enumerate()
            {
                #[allow(clippy::cast_precision_loss)]
                p.text(&dim, note.x, note.y + n as f32 * 16.0 * k, &l);
            }
        }
    }

    /// A quiet ask for the character's quests ended: its quests for the Timers tab, and what the
    /// tab says of it.
    pub fn answered(&mut self, answer: &crate::ui::quiet::Answer, state: &GameState) {
        use crate::ui::quiet::{quest_line, Ask};
        if answer.ask != Ask::Quests {
            return;
        }
        if answer.later.is_some() {
            self.asked_note =
                Some("The server was not ready to list your quests. Try again in a moment.".into());
            return;
        }
        let now = i64::try_from(state.wall).unwrap_or(0);
        let at = crate::chat_settings::Timestamps::Minutes
            .write(now + i64::from(state.utc_offset))
            .unwrap_or_default();
        let quests: Vec<_> = answer
            .lines
            .iter()
            .filter_map(|l| quest_line(l))
            .map(|q| {
                let title = if q.message.trim().is_empty() || q.message.chars().count() > 40 {
                    q.name.clone()
                } else {
                    q.message.trim().to_owned()
                };
                #[allow(clippy::cast_precision_loss)]
                let ready_at = (q.min_delta > 0 && q.last > 0)
                    .then(|| state.clock + (q.last + i64::from(q.min_delta) - now) as f64);
                pyreal_client_contract::journal::QuestTimerView {
                    name: q.name,
                    title,
                    solves: q.solves,
                    max_solves: q.max_solves,
                    min_delta: q.min_delta,
                    ready_at,
                }
            })
            .collect();
        let refused = answer
            .lines
            .iter()
            .any(|l| l.starts_with("The command \"myquests\"") || l.starts_with("Unknown command"));
        let quietly = if self.asked_quiet {
            " Nothing was added to your chat."
        } else {
            " This world shows the answer in your chat."
        };
        self.asked_note = Some(if answer.gave_up {
            "The world did not answer. An answer it sends later shows in your chat.".to_owned()
        } else if refused {
            "This server does not respond to quest queries.".to_owned()
        } else if quests.is_empty() {
            format!("Checked at {at}. The server returned no quests for this character.{quietly}")
        } else {
            format!("Asked at {at}.{quietly}")
        });
        if !answer.gave_up && !refused {
            self.asked_quests = quests;
            let solved = answer.lines.iter().filter_map(|l| quest_line(l));
            self.dailies.heard(solved.map(|q| (q.name, q.last)));
        }
    }

    /// The Timers tab's top: the views, and on a world without the quest-timers extension
    /// Refresh, which sends `/myquests` or the server's own command at most once a minute. What the tab's foot says of it.
    fn timers_strip(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        strip: Rect,
        out: &mut Outcome,
    ) -> Option<String> {
        let k = p.scale;
        let j = &state.journal;
        let kills = j.quests.iter().filter(|q| is_kill_task(q)).count();
        let mut views = vec![("Running and ready".to_owned(), TimersView::Running)];
        if j.quests_known {
            views.push((
                format!("Every quest ({})", j.quests.len()),
                TimersView::Every,
            ));
        }
        if kills > 0 {
            views.push((format!("Kill tasks ({kills})"), TimersView::Kills));
        }
        if !views.iter().any(|(_, v)| *v == self.timers_view) {
            self.timers_view = TimersView::Running;
        }
        let mut cx = strip.x + 4.0 * k;
        for (caption, view) in &views {
            let w = kit::button_label_width(p, caption) + 24.0 * k;
            let r = Rect::new(cx, strip.y, w, strip.h);
            let on = self.timers_view == *view;
            if kit::button_lit(p, ctx, r, caption, true, on) && !on {
                self.timers_view = *view;
                self.timers_scroll = 0.0;
            }
            self.timers_parts.push((caption.clone(), r));
            cx += w + 4.0 * k;
        }
        // The world's extension sends the timers itself; elsewhere they are read with /myquests.
        let extension = j.quests_known && j.quests_read.is_none();
        if extension {
            return None;
        }
        let caption = "Refresh";
        let bw = kit::button_label_width(p, caption) + 24.0 * k;
        let button = Rect::new(strip.right() - bw, strip.y, bw, strip.h);
        let wait = self
            .my_quests_asked
            .map_or(0.0, |at| REFRESH_SECONDS - (ctx.time - at))
            .max(0.0);
        let command = state.server_facts().quests;
        let sent = command.command();
        let status = if j.quests_refused {
            format!("This server disables {sent}.")
        } else if wait > 0.0 {
            format!("Refresh works again in {} seconds.", wait.ceil())
        } else if let Some(at) = j.quests_read {
            format!(
                "Read with {sent} {}",
                super::monsters_tab::ago(state.wall.saturating_sub(at))
            )
        } else {
            format!("Press Refresh to read your quests with {sent}.")
        };
        self.timers_parts.push((caption.to_owned(), button));
        if ctx.input.hover(&button) {
            let mut lines = vec![match command {
                QuestCommand::MyQuests => "Sends /myquests to the world and reads your quests from its answer, which shows in chat.".to_owned(),
                QuestCommand::QuestLog => format!("Sends {sent} to the world and reads your quests from its answer."),
            }];
            if wait > 0.0 {
                lines.push(status.clone());
            }
            self.tip = Some((caption.to_owned(), lines));
        }
        if kit::button(p, ctx, button, caption, wait <= 0.0 && !j.quests_refused) {
            self.my_quests_asked = Some(ctx.time);
            match command {
                QuestCommand::MyQuests => out.chat.push(sent.to_owned()),
                // Its answer is written for a program to read.
                QuestCommand::QuestLog => self.ask_quests = true,
            }
        }
        Some(status)
    }

    /// The contracts: the list on the left; on the right the chosen one under the game's quill,
    /// its timer, contact and places (each a link that sets the waypoint there) and notes; and
    /// Abandon.
    fn contracts(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, state: &GameState, body: Rect) {
        let k = p.scale;
        let name = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let list = Rect::new(body.x, body.y, body.w * 0.42, body.h - 36.0 * k);
        p.fill(list, 0x6010_0C08);
        self.contract_places.clear();
        if state.contracts.is_empty() {
            empty_note(p, ctx, &dim, list, "No contracts held.");
        }
        let rows = kit::ScrollList::begin(
            p,
            ctx,
            list,
            state.contracts.len(),
            42.0 * k,
            &mut self.contracts_scroll,
        );
        for (i, c) in state.contracts.iter().enumerate() {
            let Some(row) = rows.row(i, 40.0 * k) else {
                continue;
            };
            let y = row.y;
            let on = self.contract_selected == Some(c.contract_id);
            if on || ctx.input.hover(&row) {
                crate::ui::pregame::list_highlight(p, row, on);
            }
            let w = row.w - 16.0 * k;
            p.text(
                &name,
                row.x + 8.0 * k,
                y + 3.0 * k,
                &p.fit(&name, &c.name, w),
            );
            p.text(
                &dim,
                row.x + 8.0 * k,
                y + 21.0 * k,
                &p.fit(&dim, &c.status, w),
            );
            if ctx.over(&row) && ctx.input.clicked(&row) {
                self.contract_selected = Some(c.contract_id);
            }
        }
        rows.end(p, ctx);
        let pane = Rect::new(
            list.right() + 12.0 * k,
            body.y,
            body.right() - list.right() - 12.0 * k,
            list.h,
        );
        kit::panel(p, pane, 0.5);
        let Some(c) = self
            .contract_selected
            .and_then(|id| state.contracts.iter().find(|c| c.contract_id == id))
        else {
            if !state.contracts.is_empty() {
                empty_note(p, ctx, &dim, pane, "Choose a contract.");
            }
            return;
        };
        let head = TextStyle::new(Family::Body, 15.0, 0xFFFF_FFFF).edge(ctx.colours.edge());
        let x = pane.x + 12.0 * k;
        let w = pane.w - 24.0 * k;
        let top = pane.y + 10.0 * k;
        // The heading: the quill, the name and the progress beside it.
        let seal = 26.0 * k;
        mark(
            p,
            ctx,
            glyphs::QUILL,
            Rect::new(x, top + 2.0 * k, seal, seal),
            true,
        );
        let tx = x + seal + 8.0 * k;
        let mut y = top;
        for l in p.wrap(&head, &c.name, w - seal - 8.0 * k) {
            p.text(&head, tx, y, &l);
            y += 20.0 * k;
        }
        p.text(&dim, tx, y, &c.status);
        y = (y + 18.0 * k).max(top + seal) + 8.0 * k;
        rule(p, ctx, x, y, w);
        y += 8.0 * k;
        // The facts, a row each under a label: a mark, the label, and its value.
        let mark_side = 16.0 * k;
        let row_h = 22.0 * k;
        let labels = [TIMER, CONTACT, CONTACT_AT, QUEST_AREA];
        let lx = x + mark_side + 8.0 * k;
        let vx = lx
            + labels
                .iter()
                .map(|l| p.measure(&dim, l))
                .fold(0.0, f32::max)
            + 10.0 * k;
        let exploring = self.waypoints.exploring();
        let timed = (!c.timed.is_empty() && c.timed != NO_TIMER).then_some(c.timed.as_str());
        let mut facts: Vec<(Option<Glyph>, &str, Fact<'_>)> = Vec::new();
        if let Some(t) = timed {
            facts.push((None, TIMER, Fact::Text(t)));
        }
        if !c.contact.is_empty() {
            facts.push((Some(glyphs::PERSON), CONTACT, Fact::Text(&c.contact)));
            if let Some(place) = &c.contact_location {
                facts.push((
                    Some(glyphs::PIN),
                    CONTACT_AT,
                    Fact::Place(place, c.contact_at, &c.contact),
                ));
            }
        }
        if let Some(place) = &c.area_location {
            facts.push((
                Some(glyphs::PIN),
                QUEST_AREA,
                Fact::Place(place, c.area_at, &c.name),
            ));
        }
        for (art, label, fact) in facts {
            let line = Rect::new(x, y, w, row_h);
            let text_y = y + (row_h - p.line_height(&dim)) / 2.0;
            p.text(&dim, lx, text_y, label);
            let lit = match fact {
                Fact::Text(t) => {
                    let t = p.fit(&name, t, line.right() - vx);
                    p.text(&name, vx, text_y, &t);
                    false
                }
                Fact::Place(place, Some(at), who) if !exploring => {
                    let link = TextStyle::new(Family::Body, 13.0, ctx.colours.heading())
                        .edge(ctx.colours.edge());
                    let (r, hit) = super::map::link_text(p, ctx, &link, (vx, text_y), place);
                    self.contract_places.push((r, at));
                    let here = Rect::new(x, y, r.right() - x, row_h);
                    let way = crate::ui::waypoint::Waypoint {
                        ns: at.0,
                        ew: at.1,
                        name: Some(who.to_owned()),
                    };
                    let followed = self
                        .waypoints
                        .active
                        .as_ref()
                        .is_some_and(|a| a.ns == way.ns && a.ew == way.ew);
                    let over = ctx.input.hover(&here);
                    if over {
                        let line = if followed {
                            "This is your waypoint.".to_owned()
                        } else {
                            "Click to set a waypoint here.".to_owned()
                        };
                        self.tip = Some((crate::ui::waypoint::set_text(&way), vec![line]));
                    }
                    if hit || (ctx.over(&here) && ctx.input.clicked(&here)) {
                        self.waypoints.set(way);
                    }
                    over || followed
                }
                Fact::Place(place, _, _) => {
                    p.text(&name, vx, text_y, place);
                    false
                }
            };
            if let Some(glyph) = art {
                let r = Rect::new(x, y + (row_h - mark_side) / 2.0, mark_side, mark_side);
                mark(p, ctx, glyph, r, lit);
            }
            y += row_h;
        }
        // The notes.
        if !c.description.is_empty() {
            y += 6.0 * k;
            rule(p, ctx, x, y, w);
            y += 10.0 * k;
            let area = Rect::new(x, y, w, pane.bottom() - 6.0 * k - y);
            let inner = self.contract_pane.begin(p, ctx, area, c.contract_id);
            let lh = p.line_height(&name);
            let mut y = inner.y;
            for l in p.wrap(&name, &c.description, inner.w) {
                p.text(&name, x, y, &l);
                y += lh;
            }
            self.contract_pane.end(p, inner, y);
        }
        let pin = Rect::new(
            body.right() - 224.0 * k,
            body.bottom() - 30.0 * k,
            96.0 * k,
            28.0 * k,
        );
        self.pin_button(
            p,
            ctx,
            pin,
            Some(super::tracker::Pin::Contract(c.contract_id)),
            state,
        );
        if kit::button(
            p,
            ctx,
            Rect::new(
                body.right() - 120.0 * k,
                body.bottom() - 30.0 * k,
                120.0 * k,
                28.0 * k,
            ),
            "Abandon",
            true,
        ) {
            self.abandon_asked = Some((c.contract_id, c.name.clone()));
        }
    }

    /// Whether the world has the Journal window's Contracts tab.
    fn has_contracts(&self) -> bool {
        !self.refuses(pyreal_client_contract::era::EraSurface::Contracts)
    }

    /// The question before a contract is abandoned.
    pub(super) fn abandon_question(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        out: &mut Outcome,
    ) {
        let Some((id, name)) = self.abandon_asked.clone() else {
            return;
        };
        let text = format!("Abandon {name}?");
        if let Some(b) = crate::ui::pregame::dialog_box(
            p,
            ctx,
            "Abandon Contract",
            &text,
            &["Yes", "No"],
            true,
            0,
        ) {
            self.abandon_asked = None;
            if b == 0 {
                out.requests
                    .push(UiRequest::AbandonContract { contract_id: id });
                self.contract_selected = None;
            }
        }
    }

    /// The Profile tab's lower half: the titles to choose from, and the character's life.
    pub(super) fn profile_extra(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let section =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let value = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let mut y = area.y;
        let row = |p: &mut Painter<'_>, y: f32, l: &str, v: &str| {
            super::stats::label_and_value(
                p,
                Rect::new(area.x, y - 2.0 * k, area.w, 18.0 * k),
                &label,
                area.x + 20.0 * k,
                l,
                &value,
                area.right() - 20.0 * k,
                v,
            );
        };
        if let Some(info) = &state.character_info {
            p.text(&section, area.x + 14.0 * k, y, "LIFE");
            y += 24.0 * k;
            for (l, v) in life_rows(info, &state.world_services.features) {
                row(p, y, l, &v);
                y += 18.0 * k;
            }
            let innate = info
                .innate
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" / ");
            // The short label when the long one would run into the six numbers.
            let room = area.w - 40.0 * k - p.measure(&value, &innate) - 12.0 * k;
            let name = if p.measure(&label, "Innate attributes") <= room {
                "Innate attributes"
            } else {
                "Innate"
            };
            row(p, y, name, &innate);
            y += 26.0 * k;
        }
        y = self.augmentations_section(p, ctx, state, area, y);
        y = self.enlightenment_section(p, ctx, state, area, y);
        // The titles: the one shown, and a list to choose another from.
        let titles = &state.titles;
        if titles.titles.is_empty() || self.refuses(pyreal_client_contract::era::EraSurface::Titles)
        {
            return;
        }
        // With the Titles tab, the title shown and a way there; else the list, as retail has it.
        if self.titles_tab_shown(state) {
            p.text(&section, area.x + 14.0 * k, y, "TITLE");
            y += 26.0 * k;
            let caption = "Choose Title";
            let bw = kit::button_label_width(p, caption) + 24.0 * k;
            let button = Rect::new(area.right() - 20.0 * k - bw, y - 3.0 * k, bw, 24.0 * k);
            let shown = titles
                .titles
                .iter()
                .find(|(id, _)| *id == titles.display)
                .map_or("None", |(_, n)| n.as_str());
            let held = match titles.titles.len() {
                1 => "your only title".to_owned(),
                n => format!("one of {n}"),
            };
            let tx = area.x + 20.0 * k;
            let top = super::stats::centred_top(p, &value, Rect::new(tx, button.y, 0.0, button.h));
            p.text(&value, tx, top, shown);
            let after = tx + p.measure(&value, shown) + 8.0 * k;
            p.text(
                &label,
                after,
                super::stats::beside_top(p, &value, top, &label),
                &held,
            );
            if kit::button(p, ctx, button, caption, true) {
                self.character_tab = super::titles::TAB;
            }
            return;
        }
        p.text(&section, area.x + 14.0 * k, y, "TITLES");
        // A little room between the heading and the first row, so a highlight on it does not crowd
        // the heading.
        y += 28.0 * k;
        let list = Rect::new(
            area.x + 10.0 * k,
            y,
            area.w - 20.0 * k,
            area.bottom() - y - 4.0 * k,
        );
        let row_h = 22.0 * k;
        // The rows end before the scrollbar.
        let scroll = kit::ScrollList::begin(
            p,
            ctx,
            list,
            titles.titles.len(),
            row_h,
            &mut self.titles_scroll,
        );
        // For the pad the titles are the page's one list of rows.
        {
            let input = &mut *ctx.input;
            input.nav.list_of_rows(list, &input.occluders);
        }
        for (i, (id, name)) in titles.titles.iter().enumerate() {
            let Some(r) = scroll.row(i, row_h) else {
                continue;
            };
            let on = *id == titles.display;
            if on || ctx.input.hover(&r) {
                crate::ui::pregame::list_highlight(p, r, on);
            }
            p.text_in(&value, r.offset(8.0 * k, 0.0), Align::Left, name);
            // The title shown is a stop too, though choosing it again changes nothing.
            if ctx.over(&r) && !on && ctx.input.clicked(&r) {
                out.requests
                    .push(UiRequest::SetDisplayCharacterTitle { title_id: *id });
            }
        }
        scroll.end(p, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::{quest_rows, TimerAction};
    use crate::ui::game::GameState;
    use pyreal_client_contract::journal::QuestTimerView;

    #[test]
    fn every_quest_lists_ready_ones_first_and_kill_tasks_on_their_own() {
        let q = |name: &str, solves, max, ready| QuestTimerView {
            name: name.into(),
            title: name.into(),
            solves,
            max_solves: max,
            min_delta: 100,
            ready_at: ready,
        };
        let mut state = GameState {
            clock: 50.0,
            ..GameState::default()
        };
        state.journal.quests = vec![
            q("colosseum", 41, -1, Some(500.0)),
            q("olthoikilltask", 12, 30, Some(90.0)),
            q("aerbax", 3, -1, Some(f64::NEG_INFINITY)),
            q("academy", 1, 1, None),
        ];
        // RynthOracle's names of the counters, told with a limit alone.
        for name in [
            "slayerquestgolem",
            "BansheeKillCount",
            "totalgolemsamberdead",
            "tuskerkills",
        ] {
            assert!(super::is_kill_task(&q(name, 1, 30, None)), "{name}");
            assert!(!super::is_kill_task(&q(name, 1, -1, None)), "{name}");
        }
        let every = quest_rows(&state, false);
        let names: Vec<&str> = every.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(names, ["aerbax", "olthoikilltask", "colosseum", "academy"]);
        assert!(every[3].finished);
        assert_eq!(every[1].done, "12 of 30");
        assert_eq!(every[1].from, "Kill task");
        assert!(matches!(every[0].action, TimerAction::Track));
        let kills = quest_rows(&state, true);
        assert_eq!(kills.len(), 1);
    }

    #[test]
    fn an_age_is_worded_largest_first_without_its_zero_parts() {
        assert_eq!(
            super::duration_words(90_061),
            "1 day, 1 hour, 1 minute, 1 second"
        );
        assert_eq!(super::duration_words(7_200), "2 hours");
        assert_eq!(super::duration_words(0), "0 seconds");
    }

    #[test]
    fn the_life_rows_tell_what_the_world_has() {
        let info = super::CharacterInfo {
            created: Some(0),
            strength: 100,
            endurance: 200,
            melee_mastery: 2,
            ranged_mastery: 8,
            summoning_mastery: 3,
            ..Default::default()
        };
        let all = super::EraFeatures::ALL;
        let rows = super::life_rows(&info, &all);
        let rows: Vec<(&str, &str)> = rows.iter().map(|(l, v)| (*l, v.as_str())).collect();
        assert_eq!(
            rows,
            [
                ("Born", "1/1/1970 12:00:00 AM"),
                ("Deaths", "0"),
                ("Natural and drain resistances", "Mediocre"),
                ("Regeneration bonus", "Hardy"),
                ("Summoning mastery", "Naturalist"),
            ],
            "the weapon masteries make no difference and are left out"
        );
        let early = super::EraFeatures {
            endurance_benefits: false,
            ..all
        };
        let rows = super::life_rows(&super::CharacterInfo::default(), &early);
        let labels: Vec<&str> = rows.iter().map(|(l, _)| *l).collect();
        assert_eq!(labels, ["Deaths"]);
    }
}
