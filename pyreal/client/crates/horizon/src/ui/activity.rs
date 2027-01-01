//! DreamWeave's activity card and World Event notice: where a Thread run, a World Event or a
//! Gambler's Cache wave stands, read from the server's chat lines ([`lines`]) and counted on
//! locally between them, and the daily World Event's countdown ([`clock`]). Kill tasks in progress
//! join it from the quest tracker's messages ([`kill_tasks_section`]).
//!
//! The server tells all of it in chat alone. A Thread's three hours run from the line its gem
//! opens it with, so a Thread entered before the client started shows no closing time until
//! `/dd status` is typed. The HUD draws what [`Activity::sections`] gives
//! ([`crate::ui::hud::activity_card`]).

pub mod clock;
pub mod lines;

use crate::ui::game::GameState;
use crate::ui::panels::dreamweave::from_server;
use crate::ui::panels::dreamweave::kill_tasks::{share, KillTasks};
pub use lines::Place;
use lines::{Champion, EventLine, Line, ThreadLine, WaveLine};

/// What the HUD Layout window calls the card.
pub const TITLE: &str = "Activity";
/// The client feature a world's policy turns the card off with: the trackers'.
pub const FEATURE: &str = crate::ui::session_rates::FEATURE;

/// A Thread closes this long after its gem opens it, and collapses after standing empty this long.
const THREAD_OPEN: f64 = 3.0 * 3600.0;
const EMPTY_GRACE: f64 = 600.0;
/// The longest a World Event stops a Thread's clock, by the server's default.
const HOLD_MAX: f64 = 2.0 * 3600.0;
/// A World Event's reward is claimed within this long of its end, and a character who died in
/// it stays counted when back within this long.
const CLAIM_WINDOW: f64 = 300.0;
const RETURN_WINDOW: f64 = 120.0;
/// How near the event's place counts as taking part, and as back at it after a death, in metres.
pub const AT_EVENT: f64 = 150.0;
const BACK_AT_EVENT: f64 = 25.0;
/// How long before the daily World Event its countdown shows, and when its notice comes, in
/// seconds.
const DAILY_SHOWN: i64 = 30 * 60;
const DAILY_NOTICE: i64 = 10 * 60;
/// The chat type of the allegiance's lines, one of the types the server may send its World Event
/// lines as.
const ALLEGIANCE_CHAT_TYPE: u8 = 18;

/// A Thread's boss, as the kill count's line tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Boss {
    #[default]
    Unknown,
    Alive,
    Slain,
}

/// A cleared Thread's cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cache {
    #[default]
    Unknown,
    Formed,
    /// It found no room to form.
    Blocked,
}

/// The Thread the character has open.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Thread {
    pub dungeon: Option<String>,
    /// Monsters killed, of those the clear needs.
    pub kills: Option<(u32, u32)>,
    pub boss: Boss,
    /// The entries left on the gem.
    pub entries: Option<u32>,
    pub cleared: bool,
    pub cache: Cache,
    /// When it closes, on the interface's clock.
    pub closes_at: Option<f64>,
    /// When it collapses while it stands empty, and whether the server said so; else it is
    /// reckoned from when the character left.
    pub collapse: Option<(f64, bool)>,
    /// When a line of it was last heard.
    heard_at: f64,
}

/// A World Event stopping the clock of the character's Thread.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Hold {
    /// When the clock stopped, or its last reading since.
    since: f64,
    /// When it runs again, whether the event has ended or not.
    until: f64,
    /// The event has ended: this is the time to return.
    over: bool,
}

impl Hold {
    /// How long the clock has stood still by `now`.
    fn stood(&self, now: f64) -> f64 {
        (now.min(self.until) - self.since).max(0.0)
    }
}

/// How far a World Event has come.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// Warned of: it starts at about `starts_at`.
    Warned {
        starts_at: f64,
    },
    /// Its scene is open and its monsters are about to come.
    Starting,
    Running,
    Ended {
        at: f64,
        won: bool,
        cache: bool,
    },
}

/// The World Event the server is telling of.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// An allegiance's own event.
    pub private: bool,
    pub place: Option<Place>,
    pub stage: Stage,
    pub goal: Option<String>,
    /// What the server last said of its progress, and when.
    pub said: Option<(String, f64)>,
    pub wave: Option<u32>,
    pub ends_at: Option<f64>,
    /// The boss, once it has arrived, and its health in hundredths once said.
    pub boss: Option<(String, Option<u8>)>,
    /// A Champion Rush's champion last come, of how many.
    pub champion: Option<(u32, u32)>,
    /// The character stood at the event while it ran.
    pub took_part: bool,
    /// When the character died at it, while they can still get back and stay counted.
    pub died_at: Option<f64>,
    /// The claim's pay: the share present for and the crate's reward.
    pub pay: Option<(u32, String)>,
    pub claimed_at: Option<f64>,
    /// The allegiance event rewards taken today and the day's most, once the server counts them.
    pub rewards: Option<(u32, u32)>,
    /// The day's rewards are all taken: the time to the next, as the server wrote it.
    pub no_reward: Option<String>,
    /// The player put its section away.
    pub hidden: bool,
    /// The character has been away from the event since dying at it.
    away: bool,
    near_at: Option<f64>,
    heard_at: f64,
}

impl Event {
    fn new(private: bool, stage: Stage, now: f64) -> Self {
        Self {
            private,
            place: None,
            stage,
            goal: None,
            said: None,
            wave: None,
            ends_at: None,
            boss: None,
            champion: None,
            took_part: false,
            died_at: None,
            pay: None,
            claimed_at: None,
            rewards: None,
            no_reward: None,
            hidden: false,
            away: false,
            near_at: None,
            heard_at: now,
        }
    }

    /// "World Event", or an allegiance's own.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        if self.private {
            "Allegiance Event"
        } else {
            "World Event"
        }
    }

    /// Whether the reward waits to be claimed at `now`.
    fn claimable(&self, now: f64) -> bool {
        matches!(self.stage, Stage::Ended { at, cache: true, .. } if now - at < CLAIM_WINDOW)
            && self.took_part
            && self.claimed_at.is_none()
            && self.no_reward.is_none()
    }
}

/// A Gambler's Cache wave being fought.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wave {
    pub wave: u32,
    pub of: u32,
    pub ends_at: f64,
}

/// What a frame's lines call for beside the card.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Told {
    /// Notices for the top of the screen.
    pub notices: Vec<String>,
    /// A World Event was announced: the chime, where the player has it on.
    pub chime: bool,
}

/// How a row's value is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Warn,
    Urgent,
}

/// A row of the card: a name, its value, and a bar under it when it has a share to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: String,
    pub value: String,
    pub tone: Tone,
    pub share: Option<f32>,
    /// The row's tooltip.
    pub tip: &'static str,
    /// The kill task it tells of, by its id.
    pub task: Option<String>,
}

impl Row {
    fn new(name: &str, value: impl Into<String>, tone: Tone, tip: &'static str) -> Self {
        Self {
            name: name.to_owned(),
            value: value.into(),
            tone,
            share: None,
            tip,
            task: None,
        }
    }

    fn share(mut self, share: f32) -> Self {
        self.share = Some(share.clamp(0.0, 1.0));
        self
    }
}

/// Which of the card's sections one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Event,
    Thread,
    KillTasks,
}

/// A section of the card: a World Event or a Thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub kind: Kind,
    pub title: String,
    /// The line under the title: the Thread's dungeon or the event's goal.
    pub about: Option<String>,
    /// The event's town, a link that sets the waypoint.
    pub place: Option<Place>,
    /// What the server last said of the event's progress, its clock run on.
    pub said: Option<String>,
    pub rows: Vec<Row>,
}

/// Which of the card's parts the player shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    /// The card: Threads and World Events from start to claim.
    pub card: bool,
    /// World Event notices: an event warned of, and the daily event's countdown.
    pub notices: bool,
}

/// What the card follows across frames.
#[derive(Debug, Default)]
pub struct Activity {
    pub thread: Option<Thread>,
    pub event: Option<Event>,
    pub wave: Option<Wave>,
    /// The surveys filed, and the survey day they were counted in.
    surveys: Option<(u32, i64)>,
    /// The server said the character is in a Thread.
    inside: bool,
    /// When the character last died.
    died_at: Option<f64>,
    /// The daily World Event whose notice was given, by its time.
    daily_told: Option<i64>,
    /// The word that the day's rewards are all taken, and when: it may come before its event's own
    /// first line.
    no_reward: Option<(String, f64)>,
    /// A World Event has stopped the Thread's clock.
    hold: Option<Hold>,
    /// When the character last left a Thread.
    left_at: f64,
    /// The character followed.
    character: String,
}

const KILLS_TIP: &str =
    "Monsters killed, of the number this Thread needs. Clearing it also takes the boss.";
const BOSS_TIP: &str = "Whether this Thread's boss still stands.";
const ENTRIES_TIP: &str =
    "How many more times your gem brings you back into this Thread before it is cleared.";
const CLOSES_TIP: &str =
    "A Thread closes three hours after its gem opens it. A World Event stops its clock.";
const HELD_TIP: &str =
    "The World Event stopped your Thread's clock. It runs again once you have had time to return.";
const HELD_COLLAPSES_TIP: &str =
    "The World Event is over. Step back into your Thread before this runs out or it collapses.";
const COLLAPSES_TIP: &str =
    "An unfinished Thread collapses after standing empty for 10 minutes. Use your gem to step back in.";
const CACHE_TIP: &str = "Your Thread Cache holds the loot of this Thread's monsters.";
const CACHE_BLOCKED_TIP: &str =
    "Your Thread Cache found no room to form. Move to open ground and type /spawncache.";
const SURVEYS_TIP: &str =
    "Threads cleared today, of the next number the Survey-Archivist pays for: 1, 5 and 10. The count starts over at midnight US Eastern.";
const WAVE_TIP: &str =
    "Clear this wave of the Gambler's Cache before the time runs out or the prize is lost.";
const STARTS_TIP: &str = "The event's monsters come about half a minute after its scene opens.";
const DAILY_TIP: &str =
    "The daily World Event starts at 5:30 PM US Pacific in a random town. A chat line names the town about a minute before.";
const WAVE_COUNT_TIP: &str = "The wave of monsters the event is on.";
const TIME_TIP: &str = "The time left in the event, counted on from the server's last line.";
const EVENT_BOSS_TIP: &str = "The event's boss and its health as the server last said it.";
const CHAMPION_TIP: &str =
    "The champion the Champion Rush is on. The next one comes as soon as it dies.";
const REWARDS_TIP: &str =
    "Your account and household can take rewards from this many allegiance events a day. The count starts over at midnight US Eastern.";
const RETURN_TIP: &str =
    "You died at the event. Get back inside the ring of purple wisps in time and you stay counted for its reward.";
const NO_REWARD_TIP: &str =
    "Your account or household has taken all its allegiance event rewards for today, so this event gives you none.";
const RESULT_TIP: &str = "How the event ended.";
const CLAIM_TIP: &str =
    "Use the Weave Cache where the event stood to claim your reward before the time runs out.";
const PAY_TIP: &str = "The share of the event you were inside the ring for.";
const CRATE_TIP: &str = "What your Event Crate's reward is multiplied by.";

const TASK_TIP: &str =
    "Monsters killed for this kill task. The DreamWeave window's Quests page lists your kill tasks.";
const MORE_TASKS_TIP: &str =
    "Your other kill tasks in progress, listed on the DreamWeave window's Quests page.";
const READY_TASKS_TIP: &str =
    "Kill tasks with a full count. Their NPCs are on the DreamWeave window's Quests page.";
/// The most kill tasks the card shows.
const TASKS_SHOWN: usize = 5;

/// `seconds` as the card writes a time left: minutes and seconds under ten minutes, whole
/// minutes to an hour, then hours and minutes.
#[must_use]
pub fn span(seconds: f64) -> String {
    let s = pyreal_primitives::num::to_i64_f64(seconds.max(0.0).ceil());
    if s < 600 {
        format!("{}:{:02}", s / 60, s % 60)
    } else if s < 3600 {
        format!("{} min", (s + 59) / 60)
    } else {
        let minutes = (s + 59) / 60;
        if minutes % 60 == 0 {
            format!("{} h", minutes / 60)
        } else {
            format!("{} h {} min", minutes / 60, minutes % 60)
        }
    }
}

/// How far `here` is from `place`, both in the game's coordinates, in metres.
#[must_use]
pub fn metres(place: (f64, f64), here: (f64, f64)) -> f64 {
    pyreal_primitives::num::math::hypot(place.0 - here.0, place.1 - here.1)
        * crate::ui::waypoint::METRES_PER_UNIT
}

/// `said` with the first clock in it ("4:58") run on by `elapsed` seconds.
fn run_clock(said: &str, elapsed: f64) -> String {
    let bytes = said.as_bytes();
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    for (colon, _) in said.match_indices(':') {
        let start = (0..colon)
            .rev()
            .take_while(|i| digit(*i))
            .last()
            .unwrap_or(colon);
        let end = colon + 3;
        let alone = start < colon
            && digit(colon + 1)
            && digit(colon + 2)
            && !digit(end)
            && bytes.get(end) != Some(&b':')
            && (start == 0 || bytes[start - 1] != b':');
        if !alone {
            continue;
        }
        let (Ok(m), Ok(s)) = (
            said[start..colon].parse::<u32>(),
            said[colon + 1..end].parse::<u32>(),
        ) else {
            continue;
        };
        let left = (f64::from(m * 60 + s) - elapsed).max(0.0);
        return format!("{}{}{}", &said[..start], span(left), &said[end..]);
    }
    said.to_owned()
}

/// The next number of surveys the Survey-Archivist pays for after `count`.
const fn next_survey_mark(count: u32) -> Option<u32> {
    match count {
        0 => Some(1),
        1..=4 => Some(5),
        5..=9 => Some(10),
        _ => None,
    }
}

impl Activity {
    /// Take the frame's chat lines, the character's deaths and where they stand; what the lines
    /// call for beside the card.
    pub fn follow(&mut self, state: &GameState, now: f64) -> Told {
        let mut told = Told::default();
        if !state.in_world || self.character != state.name {
            *self = Self {
                daily_told: self.daily_told,
                character: state.name.clone(),
                ..Self::default()
            };
        }
        if !state.in_world {
            return told;
        }
        let wall = i64::try_from(state.wall).unwrap_or(0);
        for line in &state.new_chat {
            let text = crate::ui::combat_numbers::without_timestamp(line.text.trim());
            let ours = from_server(line.chat_type)
                || (line.chat_type == ALLEGIANCE_CHAT_TYPE && lines::is_event(text));
            if !ours {
                continue;
            }
            if let Some(line) = lines::read(text) {
                self.hear(line, now, wall, &mut told);
            }
        }
        self.locate(state, now);
        if !state.own_deaths.is_empty() {
            self.died(now);
        }
        self.expire(now);
        self.daily(wall, &mut told);
        told
    }

    /// Whether the server said the character is in a Thread.
    #[must_use]
    pub const fn inside(&self) -> bool {
        self.inside
    }

    fn hear(&mut self, line: Line, now: f64, wall: i64, told: &mut Told) {
        match line {
            Line::Event { private, line } => self.hear_event(private, line, now, told),
            Line::Pay { percent, reward } => {
                if let Some(e) = &mut self.event {
                    e.pay = Some((percent, reward));
                    e.claimed_at = Some(now);
                    e.took_part = true;
                }
            }
            Line::Claimed => {
                if let Some(e) = &mut self.event {
                    if matches!(e.stage, Stage::Ended { .. }) {
                        e.claimed_at.get_or_insert(now);
                    }
                }
            }
            Line::Rewards { taken, most } => {
                if let Some(e) = &mut self.event {
                    e.rewards = Some((taken, most));
                }
            }
            Line::NoReward { next, settled } => {
                self.no_reward = (!settled).then(|| (next.clone(), now));
                if let Some(e) = &mut self.event {
                    e.no_reward = Some(next);
                    if settled && matches!(e.stage, Stage::Ended { .. }) {
                        e.claimed_at.get_or_insert(now);
                    }
                }
            }
            Line::Thread(line) => self.hear_thread(line, now, wall),
            Line::Wave(WaveLine::Started { wave, of, seconds }) => {
                // A Gambler's Cache stands only in a Thread.
                self.thread.get_or_insert_with(Thread::default).heard_at = now;
                self.wave = Some(Wave {
                    wave,
                    of,
                    ends_at: now + seconds,
                });
            }
            Line::Wave(WaveLine::SecondsLeft(seconds)) => {
                if let Some(w) = &mut self.wave {
                    w.ends_at = now + seconds;
                }
            }
            Line::Wave(WaveLine::Over) => self.wave = None,
        }
    }

    fn hear_event(&mut self, private: bool, line: EventLine, now: f64, told: &mut Told) {
        let named = match &line {
            EventLine::Warning { place, .. }
            | EventLine::Started { place, .. }
            | EventLine::Progress { place, .. } => place.as_ref(),
            EventLine::Opening { place } => Some(place),
            _ => None,
        };
        let over = |e: &Event| matches!(e.stage, Stage::Ended { .. });
        // Another event's line: one at another town, or a start after the last one ended.
        let elsewhere = |e: &Event| match (&e.place, named) {
            (Some(was), Some(now)) => was.town != now.town,
            _ => false,
        };
        let fresh = match (&self.event, &line) {
            (None, EventLine::Ended { .. } | EventLine::SecondsLeft(_) | EventLine::BossFallen) => {
                return
            }
            (None, _) => true,
            (Some(e), EventLine::Warning { .. }) => {
                !matches!(e.stage, Stage::Warned { .. }) || elsewhere(e)
            }
            (
                Some(e),
                EventLine::Opening { .. } | EventLine::Started { .. } | EventLine::Progress { .. },
            ) => over(e) || elsewhere(e),
            (Some(e), EventLine::BossArrived { .. } | EventLine::BossHealth { .. }) => over(e),
            (
                Some(_),
                EventLine::Ended { .. } | EventLine::SecondsLeft(_) | EventLine::BossFallen,
            ) => false,
        };
        if fresh {
            let mut event = Event::new(private, Stage::Running, now);
            event.no_reward = self
                .no_reward
                .take()
                .filter(|(_, at)| now - at < 5.0)
                .map(|(next, _)| next);
            self.event = Some(event);
        }
        let Some(e) = &mut self.event else { return };
        e.heard_at = now;
        let near = |e: &Event| {
            e.place
                .as_ref()
                .filter(|p| !p.town.is_empty())
                .map_or_else(String::new, |p| match p.clicks {
                    Some(1) => format!(" 1 click from {}", p.town),
                    Some(n) => format!(" {n} clicks from {}", p.town),
                    None => format!(" near {}", p.town),
                })
        };
        // A line that gives no coordinates leaves those already told.
        let known = |place: Option<Place>, was: Option<Place>| match (place, was) {
            (Some(new), Some(was)) if new.at.is_none() && was.at.is_some() => Some(was),
            (new, was) => new.or(was),
        };
        let article = if private { "An" } else { "A" };
        match line {
            EventLine::Warning { place, lead } => {
                e.place = known(place, e.place.take());
                e.stage = Stage::Warned {
                    starts_at: now + lead,
                };
                let (kind, near) = (e.kind(), near(e));
                told.notices.push(if lead >= 90.0 {
                    let minutes = pyreal_primitives::num::to_i64_f64((lead / 60.0).round());
                    format!("{article} {kind} starts{near} in about {minutes} minutes.")
                } else if lead >= 45.0 {
                    format!("{article} {kind} starts{near} in about a minute.")
                } else {
                    format!("{article} {kind} is about to start{near}.")
                });
                told.chime = true;
            }
            EventLine::Opening { place } => {
                e.place = known(Some(place), e.place.take());
                e.stage = Stage::Starting;
                if fresh {
                    told.notices
                        .push(format!("{article} {} is starting{}.", e.kind(), near(e)));
                    told.chime = true;
                }
            }
            EventLine::Started { goal, place } => {
                e.goal = Some(goal);
                e.place = known(place, e.place.take());
                e.stage = Stage::Running;
                if fresh {
                    told.notices
                        .push(format!("{article} {} has started{}.", e.kind(), near(e)));
                    told.chime = true;
                }
            }
            EventLine::Progress {
                goal,
                place,
                said,
                wave,
                left,
            } => {
                e.goal = Some(goal);
                e.place = known(place, e.place.take());
                e.said = Some((said, now));
                e.wave = wave.or(e.wave);
                e.ends_at = left.map(|l| now + l).or(e.ends_at);
                e.stage = Stage::Running;
            }
            EventLine::SecondsLeft(seconds) => e.ends_at = Some(now + seconds),
            EventLine::BossArrived { name, champion } => {
                e.stage = Stage::Running;
                e.boss = Some((name, None));
                e.champion = match champion {
                    Some(Champion::Of(n, of)) => Some((n, of)),
                    Some(Champion::Last) => e.champion.map(|(_, of)| (of, of)),
                    None => None,
                };
            }
            EventLine::BossFallen => e.boss = None,
            EventLine::BossHealth { name, percent } => e.boss = Some((name, Some(percent))),
            EventLine::Ended { won, cache } => {
                e.stage = Stage::Ended {
                    at: now,
                    won,
                    cache,
                };
                e.ends_at = None;
                e.died_at = None;
                if e.claimable(now) {
                    told.notices.push(format!(
                        "The {} is over. Claim your reward at the Weave Cache within 5 minutes.",
                        e.kind()
                    ));
                }
            }
        }
    }

    /// The Thread a line names: the one followed, or a new one when it names another dungeon.
    fn thread_named(&mut self, dungeon: String, now: f64) -> &mut Thread {
        let other = self
            .thread
            .as_ref()
            .and_then(|t| t.dungeon.as_ref())
            .is_some_and(|d| *d != dungeon);
        if other {
            self.thread = None;
        }
        let t = self.thread.get_or_insert_with(Thread::default);
        t.dungeon = Some(dungeon);
        t.heard_at = now;
        t
    }

    fn cache(&mut self, cache: Cache, now: f64) {
        let t = self.thread.get_or_insert_with(Thread::default);
        t.cache = cache;
        t.heard_at = now;
    }

    fn hear_thread(&mut self, line: ThreadLine, now: f64, wall: i64) {
        match line {
            ThreadLine::Opened { dungeon, entries } => {
                if let Some(h) = &mut self.hold {
                    h.since = now;
                }
                self.thread = Some(Thread {
                    dungeon: Some(dungeon),
                    entries: Some(entries),
                    closes_at: Some(now + THREAD_OPEN),
                    heard_at: now,
                    ..Thread::default()
                });
            }
            ThreadLine::SteppedBack { dungeon, entries } => {
                let t = self.thread_named(dungeon, now);
                match entries {
                    Some(n) => t.entries = Some(n),
                    None => t.cleared = true,
                }
                t.collapse = None;
            }
            ThreadLine::Kills {
                killed,
                needed,
                boss_left,
            } => {
                let t = self.thread.get_or_insert_with(Thread::default);
                t.kills = Some((killed, needed));
                t.boss = if boss_left { Boss::Alive } else { Boss::Slain };
                t.collapse = None;
                t.heard_at = now;
            }
            ThreadLine::Cleared { dungeon } => {
                let t = self.thread_named(dungeon, now);
                t.cleared = true;
                t.boss = Boss::Slain;
                t.collapse = None;
            }
            ThreadLine::CacheFormed => self.cache(Cache::Formed, now),
            ThreadLine::CacheBlocked => self.cache(Cache::Blocked, now),
            ThreadLine::Collapses { dungeon, seconds } => {
                self.thread_named(dungeon, now).collapse = Some((now + seconds, true));
            }
            ThreadLine::StillOpen { dungeon } => {
                self.thread_named(dungeon, now);
            }
            ThreadLine::Sheltered => {
                let t = self.thread.get_or_insert_with(Thread::default);
                t.collapse = None;
                t.heard_at = now;
                // An event that follows before the clock runs again keeps it stopped.
                let hold = self.hold.get_or_insert(Hold {
                    since: now,
                    until: now + HOLD_MAX,
                    over: false,
                });
                if hold.over {
                    hold.until = hold.since.max(now) + HOLD_MAX;
                    hold.over = false;
                }
            }
            ThreadLine::ShelterEnds { seconds } => {
                let t = self.thread.get_or_insert_with(Thread::default);
                t.heard_at = now;
                let until = now + seconds;
                self.hold = Some(match self.hold {
                    Some(h) => Hold {
                        until: until.min(h.until),
                        over: true,
                        ..h
                    },
                    None => {
                        // How long the clock had stood is not known.
                        t.closes_at = None;
                        Hold {
                            since: now,
                            until,
                            over: true,
                        }
                    }
                });
            }
            ThreadLine::Closed | ThreadLine::NoneOpen => {
                self.thread = None;
                self.wave = None;
            }
            ThreadLine::Status {
                dungeon,
                cleared,
                killed,
                needed,
                boss_left,
                minutes,
            } => {
                let t = self.thread_named(dungeon, now);
                t.cleared = cleared;
                t.kills = Some((killed, needed));
                if let Some(left) = boss_left {
                    t.boss = if left { Boss::Alive } else { Boss::Slain };
                }
                // The server says whole minutes, rounded down.
                t.closes_at = Some(now + f64::from(minutes) * 60.0 + 30.0);
                // The minutes count what the clock has stood still so far.
                if let Some(h) = &mut self.hold {
                    h.since = now;
                }
            }
            ThreadLine::Survey(count) => self.surveys = Some((count, clock::survey_day(wall))),
            ThreadLine::SurveyCount { count, stamp } => {
                let today = clock::survey_day(wall);
                let filed = i64::try_from(stamp).map_or(today - 1, clock::survey_day);
                let count = if filed == today { count } else { 0 };
                let heard = self.surveys.filter(|(_, day)| *day == today);
                self.surveys = Some((heard.map_or(count, |(n, _)| n.max(count)), today));
            }
        }
    }

    /// The character died: at the event, the time to get back starts.
    fn died(&mut self, now: f64) {
        self.died_at = Some(now);
        if let Some(e) = &mut self.event {
            let running = matches!(e.stage, Stage::Starting | Stage::Running);
            if running && e.near_at.is_some_and(|t| now - t < 10.0) {
                e.died_at = Some(now);
                e.away = false;
            }
        }
    }

    /// Where the character stands: in the Thread or out of it, at the event or away.
    fn locate(&mut self, state: &GameState, now: f64) {
        match state.in_thread {
            Some(true) => {
                if let Some(t) = &mut self.thread {
                    t.collapse = None;
                }
                self.inside = true;
            }
            Some(false) if self.inside => {
                self.inside = false;
                self.left_at = now;
                self.wave = None;
                let held = self.hold.is_some();
                // Alone, an unfinished Thread now stands empty.
                if let Some(t) = &mut self.thread {
                    if !held && !t.cleared && t.collapse.is_none() && state.fellowship.is_empty() {
                        let left = self.died_at.filter(|d| now - d < 60.0).unwrap_or(now);
                        t.collapse = Some((left + EMPTY_GRACE, false));
                    }
                }
            }
            _ => {}
        }
        // Left alone in an event, it collapses when the time to return is out.
        if let (Some(h), Some(t)) = (self.hold.filter(|h| h.over), &mut self.thread) {
            let alone = state.in_thread == Some(false) && state.fellowship.is_empty();
            if alone && !t.cleared && t.collapse.is_none() {
                t.collapse = Some((h.until.max(self.left_at + EMPTY_GRACE), true));
            }
        }
        let Some(e) = &mut self.event else { return };
        let outside = !state.in_dungeon && state.in_thread != Some(true);
        let place = e.place.as_ref().and_then(|p| p.at);
        let (Some(place), Some(here)) = (place, state.here.filter(|_| outside)) else {
            if e.died_at.is_some() {
                e.away = true;
            }
            return;
        };
        let metres = metres(place, here);
        if metres <= AT_EVENT && matches!(e.stage, Stage::Starting | Stage::Running) {
            e.took_part = true;
            e.near_at = Some(now);
        }
        if e.died_at.is_some() {
            if metres > BACK_AT_EVENT {
                e.away = true;
            } else if e.away {
                e.died_at = None;
            }
        }
    }

    /// Drop what has run out with no word of its end.
    fn expire(&mut self, now: f64) {
        if let Some(h) = self.hold.filter(|h| now >= h.until) {
            if let Some(at) = self.thread.as_mut().and_then(|t| t.closes_at.as_mut()) {
                *at += h.stood(now);
            }
            self.hold = None;
        }
        if let Some(t) = &self.thread {
            let closed = self.hold.is_none() && t.closes_at.is_some_and(|at| now > at);
            let collapsed = t.collapse.is_some_and(|(at, _)| now > at + 20.0);
            let stale = !self.inside && t.closes_at.is_none() && now - t.heard_at > THREAD_OPEN;
            if closed || collapsed || stale {
                self.thread = None;
            }
        }
        if self.wave.is_some_and(|w| now > w.ends_at + 5.0) {
            self.wave = None;
        }
        if let Some(e) = &mut self.event {
            if e.died_at.is_some_and(|at| now - at > RETURN_WINDOW) {
                e.died_at = None;
            }
            let gone = match e.stage {
                Stage::Warned { starts_at } => now > starts_at + 240.0,
                Stage::Starting => now - e.heard_at > 240.0,
                Stage::Running => {
                    e.ends_at.is_some_and(|at| now > at + 45.0) || now - e.heard_at > 300.0
                }
                Stage::Ended { at, .. } => match e.claimed_at {
                    Some(claimed) => now - claimed > 60.0,
                    None if e.took_part => now - at > CLAIM_WINDOW,
                    None => now - at > 30.0,
                },
            };
            if gone {
                self.event = None;
            }
        }
    }

    /// The daily event's notice, once, ten minutes before.
    fn daily(&mut self, wall: i64, told: &mut Told) {
        if wall <= 0 || self.event.is_some() {
            return;
        }
        let next = clock::next_daily_event(wall);
        let left = next - wall;
        if left <= DAILY_NOTICE && left > DAILY_NOTICE - 60 && self.daily_told != Some(next) {
            self.daily_told = Some(next);
            told.notices
                .push("The daily World Event starts in 10 minutes.".to_owned());
        }
    }

    /// The surveys filed in the survey day `wall` falls in, once the count is known.
    #[must_use]
    pub fn surveys(&self, wall: u64) -> Option<u32> {
        let today = clock::survey_day(i64::try_from(wall).unwrap_or(0));
        self.surveys
            .map(|(n, day)| if day == today { n } else { 0 })
    }

    /// The card's sections at `now`, the event's first: none when there is nothing to show.
    #[must_use]
    pub fn sections(&self, now: f64, wall: u64, shown: Shown) -> Vec<Section> {
        let mut out = Vec::new();
        let early = |e: &Event| matches!(e.stage, Stage::Warned { .. } | Stage::Starting);
        match &self.event {
            Some(e) if !e.hidden && (shown.card || (shown.notices && early(e))) => {
                out.push(event_section(e, now));
            }
            None if shown.notices => {
                let wall = i64::try_from(wall).unwrap_or(0);
                let left = clock::next_daily_event(wall) - wall;
                if wall > 0 && left <= DAILY_SHOWN {
                    let left = f64::from(i32::try_from(left).unwrap_or(0));
                    out.push(Section {
                        kind: Kind::Event,
                        title: "World Event".to_owned(),
                        about: None,
                        place: None,
                        said: None,
                        rows: vec![Row::new("Starts in", span(left), Tone::Plain, DAILY_TIP)],
                    });
                }
            }
            _ => {}
        }
        if let Some(t) = self.thread.as_ref().filter(|_| shown.card) {
            let section = self.thread_section(t, now, wall);
            if !section.rows.is_empty() {
                out.push(section);
            }
        }
        out
    }

    fn thread_section(&self, t: &Thread, now: f64, wall: u64) -> Section {
        let mut rows = Vec::new();
        match (t.cleared, t.kills) {
            (true, _) => {
                rows.push(Row::new("Monsters", "Cleared", Tone::Good, KILLS_TIP).share(1.0));
            }
            (false, Some((killed, needed))) => {
                let share = f64::from(killed) / f64::from(needed.max(1));
                rows.push(
                    Row::new(
                        "Monsters",
                        format!("{killed} of {needed}"),
                        Tone::Plain,
                        KILLS_TIP,
                    )
                    .share(crate::ui::narrow(share)),
                );
            }
            (false, None) => {}
        }
        match t.boss {
            Boss::Alive => rows.push(Row::new("Boss", "Alive", Tone::Plain, BOSS_TIP)),
            Boss::Slain => rows.push(Row::new("Boss", "Slain", Tone::Good, BOSS_TIP)),
            Boss::Unknown => {}
        }
        if let Some(w) = &self.wave {
            let left = w.ends_at - now;
            let tone = if left < 15.0 {
                Tone::Urgent
            } else {
                Tone::Warn
            };
            rows.push(Row::new(
                &format!("Cache wave {} of {}", w.wave, w.of),
                span(left),
                tone,
                WAVE_TIP,
            ));
        }
        if let Some(n) = t.entries.filter(|_| !t.cleared) {
            let tone = if n == 0 { Tone::Warn } else { Tone::Plain };
            rows.push(Row::new("Entries left", n.to_string(), tone, ENTRIES_TIP));
        }
        match t.cache {
            Cache::Formed => rows.push(Row::new("Thread Cache", "Formed", Tone::Good, CACHE_TIP)),
            Cache::Blocked => rows.push(Row::new(
                "Thread Cache",
                "No room",
                Tone::Warn,
                CACHE_BLOCKED_TIP,
            )),
            Cache::Unknown => {}
        }
        if let Some((at, said)) = t.collapse.filter(|_| !t.cleared) {
            let left = span(at - now);
            let value = if said { left } else { format!("About {left}") };
            let tip = if self.hold.is_some() {
                HELD_COLLAPSES_TIP
            } else {
                COLLAPSES_TIP
            };
            rows.push(Row::new("Collapses in", value, Tone::Urgent, tip));
        }
        if let Some(h) = self.hold {
            let value = t.closes_at.map_or_else(
                || "Held".to_owned(),
                |at| format!("{}, held", span(at + h.stood(now) - now)),
            );
            rows.push(Row::new("Closes in", value, Tone::Good, HELD_TIP));
        } else if let Some(at) = t.closes_at {
            let left = at - now;
            let tone = if left < 600.0 {
                Tone::Warn
            } else {
                Tone::Plain
            };
            rows.push(Row::new("Closes in", span(left), tone, CLOSES_TIP));
        }
        if let Some(n) = self.surveys(wall) {
            let value =
                next_survey_mark(n).map_or_else(|| n.to_string(), |m| format!("{n} of {m}"));
            rows.push(Row::new("Surveys today", value, Tone::Plain, SURVEYS_TIP));
        }
        // The survey count alone is no Thread to show.
        if rows.len() == 1 && rows[0].tip == SURVEYS_TIP && t.dungeon.is_none() {
            rows.clear();
        }
        Section {
            kind: Kind::Thread,
            title: "Thread".to_owned(),
            about: t.dungeon.clone(),
            place: None,
            said: None,
            rows,
        }
    }
}

/// The kill tasks in progress at `now` on the server's clock, the last credited ones not hidden; none when
/// there are none or the player put them away.
#[must_use]
pub fn kill_tasks_section(tasks: &KillTasks, now: i64) -> Option<Section> {
    let (active, more) = tasks.active(now, TASKS_SHOWN);
    if active.is_empty() || tasks.put_away {
        return None;
    }
    let mut rows: Vec<Row> = active
        .iter()
        .map(|t| {
            let row = match t.count() {
                Some(count) => {
                    let value = format!("{} / {}", count.0, count.1);
                    Row::new(t.name(), value, Tone::Plain, TASK_TIP).share(share(count))
                }
                None => Row::new(t.name(), "", Tone::Plain, TASK_TIP),
            };
            Row {
                task: Some(t.id.clone()),
                ..row
            }
        })
        .collect();
    if more > 0 {
        let more = more.to_string();
        rows.push(Row::new(
            "More in progress",
            more,
            Tone::Plain,
            MORE_TASKS_TIP,
        ));
    }
    let ready = tasks.ready();
    if ready > 0 {
        let ready = ready.to_string();
        rows.push(Row::new(
            "Ready to turn in",
            ready,
            Tone::Good,
            READY_TASKS_TIP,
        ));
    }
    Some(Section {
        kind: Kind::KillTasks,
        title: "Kill Tasks".to_owned(),
        about: None,
        place: None,
        said: None,
        rows,
    })
}

fn event_section(e: &Event, now: f64) -> Section {
    let mut rows = Vec::new();
    match e.stage {
        Stage::Warned { starts_at } if starts_at > now => {
            rows.push(Row::new(
                "Starts in",
                span(starts_at - now),
                Tone::Warn,
                STARTS_TIP,
            ));
        }
        Stage::Warned { .. } | Stage::Starting => {
            rows.push(Row::new("Starts", "Any moment", Tone::Warn, STARTS_TIP));
        }
        Stage::Running => {
            if let Some(wave) = e.wave {
                rows.push(Row::new(
                    "Wave",
                    wave.to_string(),
                    Tone::Plain,
                    WAVE_COUNT_TIP,
                ));
            }
            if let Some(at) = e.ends_at {
                let left = at - now;
                let tone = if left < 60.0 {
                    Tone::Urgent
                } else {
                    Tone::Plain
                };
                rows.push(Row::new("Time left", span(left), tone, TIME_TIP));
            }
            if let Some((n, of)) = e.champion {
                let value = format!("{n} of {of}");
                rows.push(Row::new("Champion", value, Tone::Plain, CHAMPION_TIP));
            }
            match &e.boss {
                Some((name, Some(percent))) => rows.push(
                    Row::new(name, format!("{percent}%"), Tone::Plain, EVENT_BOSS_TIP)
                        .share(f32::from(*percent) / 100.0),
                ),
                Some((name, None)) => {
                    rows.push(Row::new(name, "Arrived", Tone::Warn, EVENT_BOSS_TIP));
                }
                None => {}
            }
            if let Some(died) = e.died_at {
                rows.push(Row::new(
                    "Back in the ring within",
                    span(RETURN_WINDOW - (now - died)),
                    Tone::Urgent,
                    RETURN_TIP,
                ));
            }
        }
        Stage::Ended { at, won, cache } => {
            let (result, tone) = match (won, cache) {
                (true, _) => ("Won", Tone::Good),
                (false, true) => ("Lost", Tone::Warn),
                (false, false) => ("Over", Tone::Plain),
            };
            rows.push(Row::new("Event", result, tone, RESULT_TIP));
            if e.claimable(now) {
                rows.push(Row::new(
                    "Claim within",
                    span(CLAIM_WINDOW - (now - at)),
                    Tone::Warn,
                    CLAIM_TIP,
                ));
            }
            if let Some((percent, reward)) = &e.pay {
                rows.push(Row::new(
                    "Present",
                    format!("{percent}%"),
                    Tone::Plain,
                    PAY_TIP,
                ));
                if !reward.is_empty() {
                    rows.push(Row::new(
                        "Event Crate",
                        format!("{reward} reward"),
                        Tone::Good,
                        CRATE_TIP,
                    ));
                }
            }
        }
    }
    if let Some(next) = &e.no_reward {
        rows.push(Row::new(
            "Next reward in",
            next.clone(),
            Tone::Warn,
            NO_REWARD_TIP,
        ));
    } else if let Some((taken, most)) = e.rewards {
        rows.push(Row::new(
            "Rewards today",
            format!("{taken} of {most}"),
            Tone::Plain,
            REWARDS_TIP,
        ));
    }
    let running = matches!(e.stage, Stage::Running);
    Section {
        kind: Kind::Event,
        title: e.kind().to_owned(),
        about: e.goal.clone(),
        place: e.place.clone(),
        said: e
            .said
            .as_ref()
            .filter(|_| running)
            .map(|(said, at)| run_clock(said, now - at)),
        rows,
    }
}

#[cfg(test)]
mod tests;
