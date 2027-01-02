//! The Dailies view of the DreamWeave window's Quests page: the server's repeatable activities by
//! system, each with its level, how far its count stands, when it is ready again and a way to its
//! place, under the clocks of the server's fixed resets ([`clock`]).
//!
//! The activities are a list built in (`dailies/dreamweave-dailies.tsv`, from DreamWeave's wiki).
//! Each names the server's quests whose timers it waits on, as `/myquests` writes them, and its
//! quest in the server's catalog, whose standing fills in where a timer's name is not known. The
//! timers are the Journal's Timers tab's: they are read again when the view comes on show and by
//! Refresh, at most once a minute, and never on a timer.

use std::collections::BTreeMap;
use std::ops::Bound;
use std::sync::LazyLock;

use pyreal_client_contract::journal::{short_time, QuestTimerView};

use super::dreamweave::abilities::num;
use super::dreamweave::native::{mule_page::RED, DAILIES_VIEW, QUESTS_PAGE};
use super::dreamweave::quest_search::{places, words};
use super::dreamweave::quests::Quests;
use super::equipment_sets::icon_button;
use super::journal::{QUEST_TIMERS, REFRESH_SECONDS};
use super::monsters_tab::{ago, coords};
use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::travel::{Destination, NAVIGATION};
use crate::ui::waypoint::Waypoint;
use crate::ui::Outcome;

pub mod clock;

/// The list built in.
const LIST: &str = include_str!("dailies/dreamweave-dailies.tsv");

/// The quests the Thread surveys keep: the day's first survey, and how many were filed in it.
const SURVEY_DAY: &str = "dyndungeonsurveywindow";
const SURVEY_COUNT: &str = "dyndungeonsurveycount";
/// The most surveys a day that pay.
const SURVEYS_PAID: u32 = 10;

/// How many times the standing in the catalog's quests is asked for when the view comes on show,
/// and the seconds between two asks: the tracker takes one every six.
const STANDING_ASKS: u8 = 3;
const STANDING_APART: f64 = 7.0;

const SHOW_ON_MAP: &str = "Show on Map";
const REFRESH: &str = "Refresh";
const ALL: &str = "All";

/// How sure an activity's quest names are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    /// Seen in an answer to `/myquests`.
    Seen,
    /// Read in the server's source, which is older than the server.
    Source,
    /// Guessed from its quest in the catalog.
    Guess,
    /// It keeps no quest.
    None,
}

/// How an activity comes round again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    None,
    /// This many seconds after it was last done.
    After(u32),
    /// Its trophy can be looted again this many seconds after the last one, and turned in at any
    /// time.
    Looted(u32),
    /// When the server's day turns over, at midnight US Eastern.
    Day,
}

/// How to get to an activity's place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    None,
    /// Outdoors, at these coordinates.
    At(f64, f64),
    /// By this recall command.
    Recall(&'static str),
}

/// One repeatable activity of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    pub group: &'static str,
    pub name: &'static str,
    /// Its level as the wiki gives it, and the lowest level in that.
    pub level: &'static str,
    pub min_level: u32,
    pub repeat: Repeat,
    /// The quests whose timers it waits on, lowercase; one ending in `*` is known by its start.
    pub quests: Vec<&'static str>,
    /// The quest that counts towards it.
    pub counter: &'static str,
    /// Its quest in DreamWeave's catalog.
    pub catalog: &'static str,
    pub known: Known,
    pub who: &'static str,
    pub place: &'static str,
    pub way: Way,
    pub note: &'static str,
}

/// Coordinates as the wiki writes them: `41.9N, 33.5E`.
fn coordinates(text: &str) -> Option<(f64, f64)> {
    let (ns, ew) = text.split_once(',')?;
    let part = |t: &str, plus: char, minus: char| {
        let t = t.trim();
        let side = t.chars().last()?;
        let v = t[..t.len() - side.len_utf8()].trim().parse::<f64>().ok()?;
        match side {
            s if s == plus => Some(v),
            s if s == minus => Some(-v),
            _ => None,
        }
    };
    Some((part(ns, 'N', 'S')?, part(ew, 'E', 'W')?))
}

/// One line of the list.
fn activity(line: &'static str) -> Option<Activity> {
    let mut fields = line.split('\t').map(str::trim);
    let mut next = || fields.next();
    let (group, name, level) = (next()?, next()?, next()?);
    let repeat = match next()? {
        "eastern" => Repeat::Day,
        looted if looted.starts_with("loot ") => Repeat::Looted(looted[5..].parse().ok()?),
        seconds => match seconds.parse::<u32>().ok()? {
            0 => Repeat::None,
            n => Repeat::After(n),
        },
    };
    let quests = next()?
        .split(',')
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .collect();
    let (counter, catalog) = (next()?, next()?);
    let known = match next()? {
        "seen" => Known::Seen,
        "source" => Known::Source,
        "guess" => Known::Guess,
        "none" => Known::None,
        _ => return None,
    };
    let (who, place, way) = (next()?, next()?, next()?);
    let way = match coordinates(way) {
        Some((ns, ew)) => Way::At(ns, ew),
        None if way.starts_with(['/', '@']) => Way::Recall(way),
        None => Way::None,
    };
    let digits = level.chars().take_while(char::is_ascii_digit).count();
    Some(Activity {
        group,
        name,
        level,
        min_level: level[..digits].parse().unwrap_or(0),
        repeat,
        quests,
        counter,
        catalog,
        known,
        who,
        place,
        way,
        note: next().unwrap_or_default(),
    })
}

/// The list in `text`, a line each; lines that start with `#` are passed over.
fn read(text: &'static str) -> Vec<Activity> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(activity)
        .collect()
}

/// DreamWeave's repeatable activities, in the list's order; read once.
pub static ACTIVITIES: LazyLock<Vec<Activity>> = LazyLock::new(|| read(LIST));

/// Where a recall command takes the character.
#[must_use]
pub fn recall_place(command: &str) -> &'static str {
    match command {
        "/dn" => "Drift Network",
        "/tn" => "Town Network",
        "@mp" => "Marketplace",
        _ => "",
    }
}

/// How an activity stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Standing {
    /// No timer holds it.
    Ready,
    /// Ready again in this many seconds.
    Wait(f64),
    /// Starts over with the server's day, in this many seconds.
    Day(f64),
    /// Nothing read tells.
    Unknown,
}

/// A row of the view.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub activity: &'static Activity,
    pub standing: Standing,
    /// How far its count stands, of how many.
    pub progress: Option<(u32, u32)>,
    /// The character is below its level.
    pub low: bool,
}

impl Row {
    /// Whether it can be done now.
    #[must_use]
    pub fn ready_now(&self) -> bool {
        self.standing == Standing::Ready && !self.low
    }
}

/// What the rows are read from.
#[derive(Debug, Clone, Copy)]
pub struct Read<'a> {
    pub state: &'a GameState,
    /// The quests the world last answered a quiet `/myquests` with.
    pub asked: &'a [QuestTimerView],
    /// When each quest of that answer was last solved, in Unix seconds, by its lowercase name.
    pub stamps: &'a BTreeMap<String, i64>,
    /// DreamWeave's quest tracker, for the standing in each catalog quest.
    pub tracker: &'a Quests,
}

/// A quest the character holds.
#[derive(Debug, Clone, Copy)]
struct Held {
    solves: u32,
    max_solves: i32,
    /// Seconds until its timer runs out, nothing or less once it has; `None` with no timer.
    left: Option<f64>,
}

/// The quests held, by lowercase name: the journal's, and those asked that it lacks.
fn held(read: &Read<'_>) -> BTreeMap<String, Held> {
    let now = read.state.clock;
    read.asked
        .iter()
        .chain(&read.state.journal.quests)
        .map(|q| {
            let left = (q.min_delta > 0).then(|| q.ready_at.map_or(0.0, |at| at - now));
            let h = Held {
                solves: q.solves,
                max_solves: q.max_solves,
                left,
            };
            (q.name.to_lowercase(), h)
        })
        .collect()
}

/// The quests held that `pattern` names: one by its name, or all that start as it does before `*`.
fn matching<'a>(
    held: &'a BTreeMap<String, Held>,
    pattern: &'a str,
) -> impl Iterator<Item = (&'a str, Held)> {
    let (start, open) = pattern
        .strip_suffix('*')
        .map_or((pattern, false), |s| (s, true));
    held.range::<str, _>((Bound::Included(start), Bound::Unbounded))
        .take_while(move |(k, _)| {
            if open {
                k.starts_with(start)
            } else {
                k.as_str() == start
            }
        })
        .map(|(k, h)| (k.as_str(), *h))
}

/// The standing in catalog quest `id`: seconds left on its cooldown or none; `None` when the
/// catalog or the standing is not held.
fn catalog_wait(tracker: &Quests, id: &str, wall: u64) -> Option<Option<f64>> {
    let c = &tracker.catalog;
    let i = c.entries.iter().position(|e| e.id == id)?;
    let s = c.status.get(i).copied().flatten()?;
    #[allow(clippy::cast_precision_loss)] // LINT-OK: seconds of a cooldown.
    let left = tracker.until(s.available_at, wall).map(|l| l as f64);
    Some(left.filter(|_| s.cooldown))
}

/// How many surveys were filed in the server's day, where the last answer tells.
fn surveys(read: &Read<'_>, held: &BTreeMap<String, Held>) -> Option<(u32, u32)> {
    if read.stamps.is_empty() {
        return None;
    }
    let now = i64::try_from(read.state.wall).unwrap_or(0);
    let today = read
        .stamps
        .get(SURVEY_DAY)
        .is_some_and(|at| clock::Zone::Eastern.day(*at) == clock::Zone::Eastern.day(now));
    let filed = held.get(SURVEY_COUNT).map_or(0, |h| h.solves);
    Some((if today { filed } else { 0 }, SURVEYS_PAID))
}

/// How `a` stands by the quests held.
fn standing(a: &Activity, read: &Read<'_>, held: &BTreeMap<String, Held>) -> Standing {
    let wall = read.state.wall;
    if a.repeat == Repeat::Day {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: seconds of a day.
        let left = clock::clocks(i64::try_from(wall).unwrap_or(0)).day_ends as f64;
        return Standing::Day(left);
    }
    if a.quests.is_empty() {
        return Standing::Unknown;
    }
    let timers: Vec<f64> = a
        .quests
        .iter()
        .flat_map(|q| matching(held, q))
        .filter_map(|(_, h)| h.left)
        .collect();
    let longest = timers.iter().copied().fold(0.0, f64::max);
    if longest > 0.0 {
        return Standing::Wait(longest);
    }
    let in_catalog = catalog_wait(read.tracker, a.catalog, wall);
    if let Some(Some(left)) = in_catalog {
        return Standing::Wait(left);
    }
    // A quest never done is not held: with the quests read, a name that is sure tells it is ready.
    let j = &read.state.journal;
    let quests_read = j.quests_known || !read.asked.is_empty();
    let sure = matches!(a.known, Known::Seen | Known::Source);
    if !timers.is_empty() || in_catalog.is_some() || (quests_read && sure) {
        Standing::Ready
    } else {
        Standing::Unknown
    }
}

/// How far `a`'s count stands.
fn progress(a: &Activity, read: &Read<'_>, held: &BTreeMap<String, Held>) -> Option<(u32, u32)> {
    if a.counter == SURVEY_COUNT {
        return surveys(read, held);
    }
    if a.counter.is_empty() {
        return None;
    }
    // A hunter's own rows share its counters' start.
    matching(held, a.counter)
        .filter(|(k, h)| h.left.is_none() && !k.ends_with("task") && !k.ends_with("wait"))
        .find_map(|(_, h)| {
            u32::try_from(h.max_solves)
                .ok()
                .filter(|m| *m > 0)
                .map(|m| (h.solves.min(m), m))
        })
}

/// Every activity of the list as it stands, in the list's order.
#[must_use]
pub fn rows(read: &Read<'_>) -> Vec<Row> {
    let held = held(read);
    let level = read.state.level;
    ACTIVITIES
        .iter()
        .map(|a| Row {
            activity: a,
            standing: standing(a, read, &held),
            progress: progress(a, read, &held),
            low: level > 0 && level < a.min_level,
        })
        .collect()
}

/// How an activity comes round again, in words.
#[must_use]
pub fn repeat_words(repeat: Repeat) -> Option<String> {
    match repeat {
        Repeat::None => None,
        Repeat::Day => Some("Starts over at midnight US Eastern.".to_owned()),
        Repeat::After(seconds) => Some(format!(
            "Ready again {} after you finish it.",
            days_or_hours(seconds)
        )),
        Repeat::Looted(seconds) => Some(format!(
            "You can loot its trophy again {} after the last one. You can turn in a trophy at any time.",
            days_or_hours(seconds)
        )),
    }
}

/// "20 hours", "1 day".
fn days_or_hours(seconds: u32) -> String {
    let (n, unit) = if seconds.is_multiple_of(86_400) {
        (seconds / 86_400, "day")
    } else {
        (seconds / 3_600, "hour")
    };
    let s = if n == 1 { "" } else { "s" };
    format!("{n} {unit}{s}")
}

/// What a row's Ready in column says, and its colour where it has one of its own.
#[must_use]
pub fn standing_words(row: &Row) -> (String, Option<u32>) {
    match row.standing {
        Standing::Wait(s) => (short_time(s), Some(super::notebook::RUNNING_COLOUR)),
        Standing::Day(s) => (format!("Resets in {}", short_time(s)), None),
        _ if row.low => (format!("Level {}", row.activity.min_level), Some(RED)),
        Standing::Ready => ("Ready".to_owned(), Some(super::notebook::READY_COLOUR)),
        Standing::Unknown if row.activity.quests.is_empty() => ("No timer".to_owned(), None),
        Standing::Unknown => ("Not known".to_owned(), None),
    }
}

/// The tooltip's line for an activity the character's level is too low for.
fn below_level(a: &Activity) -> String {
    format!("Your character is below level {}.", a.min_level)
}

/// What a row's tooltip says.
#[must_use]
pub fn row_tip(row: &Row) -> Vec<String> {
    let a = row.activity;
    let mut lines = Vec::new();
    if !a.who.is_empty() {
        lines.push(format!("Contact: {}", a.who));
    }
    lines.extend(repeat_words(a.repeat));
    if !a.note.is_empty() {
        lines.push(a.note.to_owned());
    }
    if row.low {
        lines.push(below_level(a));
    }
    if row.standing == Standing::Unknown {
        lines.push(
            if a.quests.is_empty() {
                "The server keeps no timer Pyreal can read for this."
            } else {
                "Pyreal has not read a timer for this yet."
            }
            .to_owned(),
        );
    }
    lines
}

/// Whether the search for the words `typed` finds `a`: `None` when it does not, else what matched
/// where neither its row nor its group's heading shows it.
#[must_use]
pub fn found(a: &Activity, typed: &[String]) -> Option<String> {
    let shown = words(&format!("{} {} {}", a.name, a.group, a.place));
    let at = places(typed, &[shown, words(a.who)])?;
    Some(if at.contains(&1) {
        format!("Contact: {}", a.who)
    } else {
        String::new()
    })
}

/// What the view says when the search finds nothing to list: `ready_only` while only Ready Now is
/// listed, and how many activities All would list.
#[must_use]
pub fn none_found(ready_only: bool, in_all: usize) -> String {
    match (ready_only, in_all) {
        (true, 1) => {
            "No activities in the Ready Now list match your search. 1 activity in the All list matches. Choose All to see it."
                .to_owned()
        }
        (true, n) if n > 1 => format!(
            "No activities in the Ready Now list match your search. {n} activities in the All list match. Choose All to see them."
        ),
        _ => "No activities match your search. Try fewer words, or check the spelling.".to_owned(),
    }
}

/// The view's own state.
#[derive(Debug, Default)]
pub struct View {
    /// Only what can be done now is listed.
    ready_only: bool,
    scroll: f32,
    /// The view was on show last frame.
    shown: bool,
    /// How many more times the standing in the catalog's quests is asked for, and when next.
    standing_asks: (u8, f64),
    /// When each quest of the last quiet answer was last solved, by its lowercase name.
    stamps: BTreeMap<String, i64>,
    /// The controls and the words drawn this frame, for tests.
    pub parts: Vec<(String, Rect)>,
}

impl View {
    /// A quiet answer's quests: when each was last solved.
    pub(super) fn heard(&mut self, quests: impl Iterator<Item = (String, i64)>) {
        self.stamps = quests.map(|(n, at)| (n.to_lowercase(), at)).collect();
    }

    /// Out of the world: the next character's quests are not the last one's.
    pub(super) fn forget(&mut self) {
        self.stamps.clear();
        self.shown = false;
    }
}

/// One line of the list on show: a group's heading with how many of it are ready, a row, or what
/// the search found in the row above it that the row does not show.
enum Line<'a> {
    Group(&'static str, usize, usize),
    Row(&'a Row),
    Why(String),
}

/// A clock's cell: its name, its words and what its tooltip says.
type Cell = (&'static str, String, Vec<String>);

/// The fixed clocks at `wall`, with `utc_offset` for the player's own clock.
fn clock_cells(wall: u64, utc_offset: i32) -> [Cell; 3] {
    let now = i64::try_from(wall).unwrap_or(0);
    let c = clock::clocks(now);
    let left = |seconds: i64| {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: seconds of a day.
        short_time(seconds as f64)
    };
    let local = |seconds: i64| {
        crate::chat_settings::Timestamps::TwelveHour
            .write(now + seconds + i64::from(utc_offset))
            .unwrap_or_default()
    };
    let (marks, marks_at) = match c.double_marks {
        clock::DoubleMarks::On(l) => (format!("on for {}", left(l)), None),
        clock::DoubleMarks::In(u) => (format!("in {}", left(u)), Some(local(u))),
    };
    let mut marks_tip = vec![
        "Battleground and arena matches pay double Marks of the Hopeslayer from 6 to 7 in the morning and in the evening US Pacific.".to_owned(),
    ];
    marks_tip.extend(marks_at.map(|at| format!("The next hour starts at {at} on your clock.")));
    [
        (
            "Daily Reset",
            format!("in {}", left(c.day_ends)),
            vec![
                "Thread surveys and the count of allegiance event rewards start over at midnight US Eastern.".to_owned(),
                format!("That is {} on your clock.", local(c.day_ends)),
            ],
        ),
        ("Double Marks", marks, marks_tip),
        (
            "World Event",
            format!("in {}", left(c.world_event)),
            vec![
                "The daily World Event starts at 5:30 in the evening US Pacific. A chat line names the town about a minute before.".to_owned(),
                format!("That is {} on your clock.", local(c.world_event)),
            ],
        ),
    ]
}

impl Windows {
    /// The Dailies view's controls and words this frame.
    #[must_use]
    pub fn dailies_parts(&self) -> &[(String, Rect)] {
        &self.dailies.parts
    }

    /// Seconds until `/myquests` may be sent again; `None` where the world has no use for it.
    fn quests_wait(&self, now: f64, state: &GameState) -> Option<f64> {
        let j = &state.journal;
        // The world's extension sends the timers itself.
        let sent = j.quests_known && j.quests_read.is_none();
        if j.quests_refused || sent || !state.allows_feature(QUEST_TIMERS) {
            return None;
        }
        let asked = self
            .my_quests_asked
            .map_or(0.0, |at| REFRESH_SECONDS - (now - at));
        #[allow(clippy::cast_precision_loss)] // LINT-OK: seconds of a minute.
        let read = j.quests_read.map_or(0.0, |at| {
            REFRESH_SECONDS - state.wall.saturating_sub(at) as f64
        });
        Some(asked.max(read).max(0.0))
    }

    /// Read the quests again with `/myquests`, quietly where the world allows, once the minute
    /// has passed. Whether they were asked.
    fn read_dailies(&mut self, now: f64, state: &GameState) -> bool {
        if self.asking_quests || self.quests_wait(now, state) != Some(0.0) {
            return false;
        }
        self.my_quests_asked = Some(now);
        self.ask_quests = true;
        true
    }

    /// Refresh: the quests are read again, and with them the standing in the catalog's quests.
    pub(super) fn refresh_dailies(&mut self, now: f64, state: &GameState) {
        if self.read_dailies(now, state) {
            self.dailies.standing_asks = (STANDING_ASKS, now);
        }
    }

    /// The timers are read when the Dailies view comes on show: the quests where the answer
    /// stays out of the chat, and the standing in the catalog's quests, asked again twice while
    /// none is held, as a login's first ask only checks the catalog kept.
    pub(super) fn follow_dailies(&mut self, now: f64, state: &GameState, out: &mut Outcome) {
        let dw = &self.dreamweave;
        let shown = self.on_dreamweave
            && self.is_open(WindowId::DreamWeave)
            && (dw.page, dw.quest_view) == (QUESTS_PAGE, DAILIES_VIEW);
        let came = shown && !self.dailies.shown;
        self.dailies.shown = shown;
        if !shown {
            self.dailies.parts.clear();
        }
        if came {
            self.dailies.standing_asks = (STANDING_ASKS, now);
            if state.allows_feature("quiet_replies") {
                self.read_dailies(now, state);
            }
        }
        let (left, due) = self.dailies.standing_asks;
        if !shown || left == 0 || now < due {
            return;
        }
        let held = &self.dreamweave.quests.catalog.status;
        if left < STANDING_ASKS && held.iter().any(Option::is_some) {
            self.dailies.standing_asks.0 = 0;
            return;
        }
        self.dreamweave.want_catalog(now, out);
        self.dailies.standing_asks = (left - 1, now + STANDING_APART);
    }

    /// The Dailies view: its filters and Refresh, the fixed clocks, and the activities by system.
    #[allow(clippy::too_many_lines)]
    pub(super) fn dailies_view(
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
        let gold =
            TextStyle::new(Family::Body, 13.0, ctx.colours.heading()).edge(ctx.colours.edge());
        self.dailies.parts.clear();
        // The search at the left, as over the other quest lists.
        let (dw, typing) = (&mut self.dreamweave, &mut self.typing_field);
        let before = dw.quest_searches[DAILIES_VIEW].clone();
        let typed = dw.quest_search_box(p, ctx, (body.x, body.y), typing);
        let search = dw.quest_search_at;
        if dw.quest_searches[DAILIES_VIEW] != before {
            self.dailies.scroll = 0.0;
        }
        let mut all = rows(&Read {
            state,
            asked: &self.asked_quests,
            stamps: &self.dailies.stamps,
            tracker: &self.dreamweave.quests,
        });
        all.retain(|r| found(r.activity, &typed).is_some());
        let ready = all.iter().filter(|r| r.ready_now()).count();
        // The filters beside it, and Refresh across from them.
        let strip = Rect::new(body.x, body.y, body.w, 24.0 * k);
        let mut cx = search.right() + 14.0 * k;
        for (caption, only) in [
            (ALL.to_owned(), false),
            (format!("Ready Now ({ready})"), true),
        ] {
            let w = kit::button_label_width(p, &caption) + 24.0 * k;
            let r = Rect::new(cx, strip.y, w, strip.h);
            let on = self.dailies.ready_only == only;
            if kit::button_lit(p, ctx, r, &caption, true, on) && !on {
                self.dailies.ready_only = only;
                self.dailies.scroll = 0.0;
            }
            self.dailies.parts.push((caption, r));
            cx += w + 4.0 * k;
        }
        let wait = self.quests_wait(ctx.time, state);
        let j = &state.journal;
        let status = if j.quests_refused {
            "This server disables /myquests.".to_owned()
        } else if self.asking_quests {
            "Reading your quest timers.".to_owned()
        } else if let Some(at) = j.quests_read {
            format!("Quest timers read {}.", ago(state.wall.saturating_sub(at)))
        } else if let Some(note) = &self.asked_note {
            note.clone()
        } else if j.quests_known {
            "The server sends your quest timers.".to_owned()
        } else {
            "Your quest timers have not been read yet.".to_owned()
        };
        if wait.is_some() {
            let bw = kit::button_label_width(p, REFRESH) + 24.0 * k;
            let button = Rect::new(strip.right() - bw, strip.y, bw, strip.h);
            self.dailies.parts.push((REFRESH.to_owned(), button));
            if ctx.input.hover(&button) {
                let mut lines = vec![
                    "Reads your quest timers again with /myquests. The answer stays out of your chat where the server allows it.".to_owned(),
                ];
                if let Some(w) = wait.filter(|w| *w > 0.0) {
                    lines.push(format!("Refresh works again in {} seconds.", w.ceil()));
                }
                self.tip = Some((REFRESH.to_owned(), lines));
            }
            let enabled = wait == Some(0.0) && !self.asking_quests;
            if kit::button(p, ctx, button, REFRESH, enabled) {
                self.refresh_dailies(ctx.time, state);
            }
        }
        // The fixed clocks, a cell each.
        let clocks = Rect::new(body.x, strip.bottom() + 6.0 * k, body.w, 24.0 * k);
        p.fill(clocks, 0x6010_0C08);
        let cells = clock_cells(state.wall, state.utc_offset);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: three cells.
        let cell_w = clocks.w / cells.len() as f32;
        for (i, (label, words, tip)) in cells.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: three cells.
            let r = Rect::new(clocks.x + cell_w * i as f32, clocks.y, cell_w, clocks.h);
            let lw = p.measure(&dim, label);
            let gap = 8.0 * k;
            let x = r.x + (r.w - lw - gap - p.measure(&gold, &words)).max(0.0) / 2.0;
            p.text_in(&dim, Rect::new(x, r.y, lw, r.h), Align::Left, label);
            let at = Rect::new(x + lw + gap, r.y, r.right() - x - lw - gap, r.h);
            p.text_in(&gold, at, Align::Left, &words);
            if ctx.input.hover(&r) {
                self.tip = Some((label.to_owned(), tip));
            }
            self.dailies.parts.push((format!("{label} {words}"), r));
        }
        // The columns.
        let icon_w = 32.0 * k;
        let cols = |r: Rect| {
            let go = Rect::new(r.right() - icon_w - 2.0 * k, r.y, icon_w, r.h);
            let show = Rect::new(go.x - icon_w - 4.0 * k, r.y, icon_w, r.h);
            let place = Rect::new(show.x - 204.0 * k, r.y, 196.0 * k, r.h);
            let left = Rect::new(place.x - 124.0 * k, r.y, 116.0 * k, r.h);
            let done = Rect::new(left.x - 92.0 * k, r.y, 84.0 * k, r.h);
            let level = Rect::new(done.x - 54.0 * k, r.y, 46.0 * k, r.h);
            let what = Rect::new(r.x + 16.0 * k, r.y, level.x - r.x - 24.0 * k, r.h);
            (what, level, done, left, place, show, go)
        };
        let head = Rect::new(body.x, clocks.bottom() + 4.0 * k, body.w, 22.0 * k);
        p.fill(
            Rect::new(head.x, head.bottom(), head.w, k.max(1.0)),
            0x80B3_9555,
        );
        let foot_h = 24.0 * k;
        let list = Rect::new(
            body.x,
            head.bottom() + 2.0 * k,
            body.w,
            body.bottom() - head.bottom() - 2.0 * k - foot_h,
        );
        p.fill(list, 0x6010_0C08);
        let foot = Rect::new(
            body.x + 8.0 * k,
            list.bottom() + 4.0 * k,
            body.w - 16.0 * k,
            foot_h - 4.0 * k,
        );
        self.cut_text(p, ctx, &dim, foot, &status);
        self.dailies.parts.push((status, foot));
        // The rows on show under their groups' headings.
        let only = self.dailies.ready_only;
        let mut lines: Vec<Line<'_>> = Vec::new();
        let mut at = 0;
        while at < all.len() {
            let group = all[at].activity.group;
            let of = all[at..]
                .iter()
                .take_while(|r| r.activity.group == group)
                .count();
            let rows = &all[at..at + of];
            at += of;
            let ready = rows.iter().filter(|r| r.ready_now()).count();
            if only && ready == 0 {
                continue;
            }
            lines.push(Line::Group(group, ready, of));
            let shown = rows.iter().filter(|r| !only || r.ready_now());
            for row in shown {
                lines.push(Line::Row(row));
                let why = found(row.activity, &typed).filter(|w| !w.is_empty());
                lines.extend(why.map(Line::Why));
            }
        }
        if lines.is_empty() {
            let says = if typed.is_empty() {
                "Nothing is ready right now.".to_owned()
            } else {
                none_found(only, all.len())
            };
            p.text_in(&dim, list, Align::Centre, &says);
            self.dailies.parts.push((says, list));
        }
        let here = state.here.filter(|_| !state.in_dungeon);
        let row_h = 28.0 * k;
        let scroll =
            kit::ScrollList::begin(p, ctx, list, lines.len(), row_h, &mut self.dailies.scroll);
        for (i, line) in lines.iter().enumerate() {
            let Some(r) = scroll.row(i, row_h - 2.0 * k) else {
                continue;
            };
            // A row scrolled partly out of the list is left out of the parts.
            let whole = r.y >= list.y && r.bottom() <= list.bottom();
            let row = match line {
                Line::Group(group, ready, of) => {
                    let at = Rect::new(r.x + 8.0 * k, r.y, r.w - 16.0 * k, r.h);
                    p.text_in(&gold, at, Align::Left, group);
                    let count = format!("{ready} of {of} ready");
                    p.text_in(&dim, at, Align::Right, &count);
                    if whole {
                        self.dailies.parts.push(((*group).to_owned(), r));
                    }
                    continue;
                }
                Line::Why(why) => {
                    let at = Rect::new(r.x + 28.0 * k, r.y, r.w - 36.0 * k, r.h);
                    self.cut_text(p, ctx, &dim, at, why);
                    if whole {
                        self.dailies.parts.push((why.clone(), r));
                    }
                    continue;
                }
                Line::Row(row) => *row,
            };
            let a = row.activity;
            if ctx.input.hover(&r) {
                crate::ui::pregame::list_highlight(p, r, false);
            }
            let (what, level, done, left, place, show, go) = cols(r);
            self.cut_text(p, ctx, if row.low { &dim } else { &name }, what, a.name);
            if ctx
                .input
                .hover(&Rect::new(r.x, r.y, left.right() - r.x, r.h))
            {
                let lines = row_tip(row);
                let low = row.low.then(|| below_level(a));
                let red = |l: &String| if low.as_ref() == Some(l) { RED } else { 0 };
                self.tip_colours = lines.iter().map(red).collect();
                self.tip = Some((a.name.to_owned(), lines));
            }
            p.text_in(&dim, level, Align::Left, a.level);
            if let Some((n, of)) = row.progress {
                let count = format!("{} of {}", num(n.into()), num(of.into()));
                p.text_in(&dim, done, Align::Left, &count);
            }
            let (words, colour) = standing_words(row);
            let colour = colour.unwrap_or_else(|| ctx.colours.dim());
            let style = TextStyle::new(Family::Body, 13.0, colour).edge(ctx.colours.edge());
            p.text_in(&style, left, Align::Left, &words);
            if whole {
                self.dailies.parts.push((format!("{}: {words}", a.name), r));
            }
            let slim = |b: Rect| Rect::new(b.x, b.y + 1.0 * k, b.w, b.h - 2.0 * k);
            match a.way {
                Way::None => {
                    self.cut_text(p, ctx, &dim, place, a.place);
                }
                Way::Recall(command) => {
                    self.cut_text(p, ctx, &dim, place, a.place);
                    let go = slim(go);
                    let to = recall_place(command);
                    if ctx.input.hover(&go) {
                        let says = format!("Recalls you there with {command}.");
                        self.tip = Some((format!("Go to the {to}"), vec![says]));
                    }
                    if whole {
                        self.dailies.parts.push((format!("Go: {}", a.name), go));
                    }
                    if icon_button(p, ctx, go, "marker.portal", true, false, 1.0) {
                        out.chat.push(command.to_owned());
                    }
                }
                Way::At(ns, ew) => {
                    let way = Waypoint {
                        ns,
                        ew,
                        name: Some(a.name.to_owned()),
                    };
                    // The place is a link that sets the waypoint there, its coordinates beside
                    // it where they fit.
                    #[allow(clippy::cast_possible_truncation)] // LINT-OK: written to a tenth.
                    let written = coords(ns as f32, ew as f32);
                    let exploring = self.waypoints.exploring();
                    let link = if exploring { &dim } else { &gold };
                    let (shown, cut) = kit::end_ellipsis(p, link, a.place, place.w);
                    let top = place.y + (place.h - p.line_height(link)) / 2.0;
                    let mut after = place.x + p.measure(link, &shown) + 8.0 * k;
                    if shown.is_empty() {
                        after = place.x;
                    } else if exploring {
                        p.text(link, place.x, top, &shown);
                        self.tip_when_cut(ctx, place, a.place, cut);
                    } else {
                        let (at, hit) = super::map::link_text(p, ctx, link, (place.x, top), &shown);
                        if whole {
                            self.dailies.parts.push((format!("Place: {}", a.name), at));
                        }
                        if ctx.input.hover(&at) {
                            // A name cut short is whole in the tooltip.
                            let mut says: Vec<String> =
                                cut.then(|| a.place.to_owned()).into_iter().collect();
                            says.push("Click to set a waypoint here.".to_owned());
                            if let Some(h) = here {
                                let (_, metres) = way.way_from(h);
                                let far = crate::ui::waypoint::distance_text(metres);
                                says.push(format!("{far} from here."));
                            }
                            self.tip = Some((crate::ui::waypoint::set_text(&way), says));
                        }
                        if hit {
                            self.waypoints.set(way.clone());
                        }
                    }
                    let room = Rect::new(after, place.y, place.right() - after, place.h);
                    if p.measure(&dim, &written) <= room.w {
                        p.text_in(&dim, room, Align::Left, &written);
                    }
                    let show = slim(show);
                    if ctx.input.hover(&show) {
                        let says = "Center the map on this place.".to_owned();
                        self.tip = Some((SHOW_ON_MAP.to_owned(), vec![says]));
                    }
                    if icon_button(p, ctx, show, "menu.map", true, false, 1.0) {
                        self.show_place_on_map((ns, ew), Some(a.name.to_owned()), ctx.time);
                    }
                    let to: Destination = (&way).into();
                    if let Some(b) = self.navigate_button(&to, state) {
                        let go = slim(go);
                        if ctx.input.hover(&go) {
                            self.tip = Some((b.label.to_owned(), vec![b.says.to_owned()]));
                        }
                        if whole {
                            self.dailies.parts.push((format!("Go: {}", a.name), go));
                        }
                        // Lit on the way there, where it reads Navigation.
                        let lit = b.label == NAVIGATION;
                        if icon_button(p, ctx, go, "icon.compass", b.enabled, lit, 1.0) {
                            self.navigate_pressed(to, state, ctx.time, out);
                        }
                    }
                }
            }
        }
        scroll.end(p, ctx);
        // Over the rows' columns, which the scrollbar narrows.
        let (what, level, done, left, place, _, _) =
            cols(Rect::new(head.x, head.y, scroll.width, head.h));
        for (r, words) in [
            (what, "Activity"),
            (level, "Level"),
            (done, "Progress"),
            (left, "Ready In"),
            (place, "Place"),
        ] {
            p.text_in(&dim, r, Align::Left, words);
        }
    }
}

#[cfg(test)]
mod tests;
