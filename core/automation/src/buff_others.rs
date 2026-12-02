//! Buff Others: a town buff bot. Players tell the character a profile's name; they join a line,
//! are told their place, and get the profile's buffs in turn. Help, list, cancel and place are
//! answered too ([`request`]). The line is kept fair ([`line`](mod@line)): a cooldown per player, a longest
//! line, an ignore list, friends first, and player killer and level rules.
//!
//! The feature is several activities over one shared state: replies by tell, the character's own
//! mana (Auto-Heal's, mana only) and buffs (Auto-Buff's), the turns of the line, walking back to
//! its post, and restocking components through Auto-Sell's vendor trip. Buffs on another player
//! are chosen as Auto-Buff chooses its own ([`buff::choose`]) among the era's spells cast on
//! another, and cast at the player's object. Components are counted by how often each burns
//! ([`components`]): the bot stops taking requests before what it carries runs out.

pub(crate) mod ai;
pub mod line;
pub mod request;
#[cfg(any(test, feature = "test-support"))]
pub mod sample;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind, Body};
use crate::activity::{Activity, After, Answer, Page, Priority, Report, Signal, Step, View, Want};
use crate::buff::{self, AutoBuff, BuffSettings, Profile};
use crate::character::{Aim, Character, Stance};
use crate::clock::Budget;
use crate::command::Command;
use crate::components::{self, Burn};
use crate::follow::distance;
use crate::heal::{AutoHeal, HealSettings};
use crate::sell::{AutoSell, Restock, SellSettings};
use crate::world::Place;

pub use ai::{AiAnswers, AiHandle};
pub use line::{Entry, Joined, Line, PkRule, Rules};
pub use request::Asked;

/// A tell to the character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tell {
    /// Who told it, as the line names them.
    pub from: String,
    /// Their character, when the line names it.
    pub id: Option<u32>,
    /// What they said.
    pub text: String,
}

/// A player the client sees.
#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub name: String,
    pub id: u32,
    pub place: Option<Place>,
    /// Their level, once appraised.
    pub level: Option<u32>,
    /// Whether they are a player killer, when the client knows.
    pub player_killer: Option<bool>,
    /// The buffs on them, when their own client says (one of the player's characters in another
    /// Pyreal on this computer); the client sees no one else's.
    pub buffs: Option<Vec<crate::follow::MateBuff>>,
}

/// The players about and the character's friends.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct People {
    pub players: Vec<Person>,
    /// The friends list's names.
    pub friends: Vec<String>,
}

impl People {
    /// The player `name` (or with object `id`).
    #[must_use]
    pub fn find(&self, name: &str, id: Option<u32>) -> Option<&Person> {
        id.and_then(|i| self.players.iter().find(|p| p.id == i))
            .or_else(|| {
                let k = line::key(name);
                self.players.iter().find(|p| line::key(&p.name) == k)
            })
    }

    #[must_use]
    pub fn is_friend(&self, name: &str) -> bool {
        let k = line::key(name);
        self.friends.iter().any(|f| line::key(f) == k)
    }
}

/// Buff Others' settings.
#[derive(Debug, Clone, PartialEq)]
pub struct BuffOthersSettings {
    /// The profiles players ask for, by name: families of spells cast on another.
    pub profiles: Vec<Profile>,
    pub rules: Rules,
    /// How close a player must stand to be buffed, in metres.
    pub range: f32,
    /// How long a player out of range is waited for once asked to come closer.
    pub come_closer: Duration,
    /// Failures of one spell on one player before it is left.
    pub tries: u32,
    /// How far the skill must be over a spell's difficulty to cast it reliably.
    pub skill_margin: u32,
    /// The highest level cast; none for every level.
    pub max_level: Option<u32>,
    /// Extra friends besides the friends list, by name.
    pub friends: Vec<String>,
    /// Keep the character's own buffs up by an Auto-Buff profile (none: not at all).
    pub own_profile: Option<String>,
    /// Get mana back under this percent.
    pub mana_below: u32,
    /// Warn, and restock, when components last fewer players than this.
    pub low_players: u32,
    /// Buy components at this vendor, in sight of the post; none never restocks.
    pub vendor: Option<String>,
    /// Buy enough for this many players.
    pub restock_players: u32,
    /// Other things to keep a stock of (mana potions), bought at the same vendor.
    pub restock_extra: Vec<Restock>,
    /// How far from its post it may stand before walking back, in metres.
    pub post_reach: f32,
    /// A post farther than this is too far to walk back to, in metres.
    pub walk_reach: f32,
    /// About how long one cast takes, for the wait players are told.
    pub cast_time: Duration,
}

/// The profiles a new buff bot offers.
#[must_use]
pub fn default_profiles() -> Vec<Profile> {
    let p = |name: &str, families: &[&str]| Profile {
        name: name.to_owned(),
        families: families.iter().map(|f| (*f).to_owned()).collect(),
    };
    vec![
        p(
            "Buffs",
            &[
                "Strength Other",
                "Endurance Other",
                "Coordination Other",
                "Quickness Other",
                "Invulnerability Other",
                "Armor Other",
                "Regeneration Other",
            ],
        ),
        p(
            "Melee",
            &[
                "Strength Other",
                "Endurance Other",
                "Coordination Other",
                "Quickness Other",
                "Invulnerability Other",
                "Heavy Weapon Mastery Other",
                "Light Weapon Mastery Other",
                "Finesse Weapon Mastery Other",
                "Armor Other",
            ],
        ),
        p(
            "Missile",
            &[
                "Coordination Other",
                "Quickness Other",
                "Endurance Other",
                "Invulnerability Other",
                "Impregnability Other",
                "Missile Weapon Mastery Other",
                "Armor Other",
            ],
        ),
        p(
            "Mage",
            &[
                "Focus Other",
                "Willpower Other",
                "Endurance Other",
                "Mana Renewal Other",
                "War Magic Mastery Other",
                "Life Magic Mastery Other",
                "Creature Enchantment Mastery Other",
                "Magic Resistance Other",
                "Armor Other",
            ],
        ),
    ]
}

impl Default for BuffOthersSettings {
    fn default() -> Self {
        Self {
            profiles: default_profiles(),
            rules: Rules::default(),
            range: 20.0,
            come_closer: Duration::from_secs(60),
            tries: 3,
            skill_margin: 20,
            max_level: None,
            friends: Vec::new(),
            own_profile: Some(buff::STANDARD.to_owned()),
            mana_below: 30,
            low_players: 5,
            vendor: None,
            restock_players: 20,
            restock_extra: Vec::new(),
            post_reach: 5.0,
            walk_reach: 400.0,
            cast_time: Duration::from_secs(3),
        }
    }
}

impl BuffOthersSettings {
    fn casting(&self) -> BuffSettings {
        BuffSettings {
            skill_margin: self.skill_margin,
            max_level: self.max_level,
            ..BuffSettings::default()
        }
    }

    /// The profile a player asked for, by the name as the bot keeps it.
    #[must_use]
    pub fn profile(&self, key: &str) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(key))
    }

    /// The profiles' names in lower case, as players tell them.
    #[must_use]
    pub fn keywords(&self) -> Vec<String> {
        self.profiles
            .iter()
            .map(|p| p.name.to_lowercase())
            .collect()
    }

    /// "buffs, melee, missile or mage".
    fn keyword_list(&self) -> String {
        or_list(&self.keywords())
    }

    /// The row's settings line.
    #[must_use]
    pub fn line(&self) -> String {
        let names: Vec<String> = self.profiles.iter().map(|p| p.name.clone()).collect();
        let minutes = self.rules.cooldown.as_secs().div_ceil(60);
        format!(
            "Profiles {}. One request per player every {}, at most {} in line.",
            buff::join(&names),
            minutes_words(minutes),
            self.rules.line_max
        )
    }
}

fn minutes_words(m: u64) -> String {
    if m == 1 {
        "minute".to_owned()
    } else {
        format!("{m} minutes")
    }
}

fn or_list(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// A wait as players are told it: "about 1 minute", "about 3 minutes".
#[must_use]
pub fn wait_words(d: Duration) -> String {
    let m = d.as_secs().div_ceil(60).max(1);
    if m == 1 {
        "about 1 minute".to_owned()
    } else {
        format!("about {m} minutes")
    }
}

/// How long ago, as the window says it: "just now", "a minute ago", "4 minutes ago".
#[must_use]
pub fn ago(d: Duration) -> String {
    let s = d.as_secs();
    if s < 45 {
        "just now".to_owned()
    } else if s < 120 {
        "a minute ago".to_owned()
    } else if s < 7200 {
        format!("{} minutes ago", (s + 30) / 60)
    } else {
        format!("{} hours ago", (s + 1800) / 3600)
    }
}

/// The post: where the bot stands to take requests, and what is there.
#[derive(Debug, Clone, PartialEq)]
pub struct Post {
    pub place: Place,
    /// What stands there ("the Holtburg Lifestone"), when the client could name it.
    pub label: Option<String>,
}

impl Post {
    /// The post as a setting's text: `cell x y z`, then `|label`.
    #[must_use]
    pub fn write(&self) -> String {
        let p = &self.place;
        let mut s = format!("{:08X} {:.2} {:.2} {:.2}", p.cell, p.x, p.y, p.z);
        if let Some(l) = &self.label {
            s.push('|');
            s.push_str(l);
        }
        s
    }

    /// A post from [`Post::write`]'s text.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let (place, label) = match text.split_once('|') {
            Some((p, l)) => (p, Some(l.trim().to_owned()).filter(|l| !l.is_empty())),
            None => (text, None),
        };
        let mut f = place.split_whitespace();
        let cell = u32::from_str_radix(f.next()?, 16).ok()?;
        let mut n = || f.next().and_then(|v| v.parse::<f32>().ok());
        let (x, y, z) = (n()?, n()?, n()?);
        Some(Self {
            place: Place { cell, x, y, z },
            label,
        })
    }
}

/// One player in the page's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    /// 0 for the one being buffed, then 1, 2...
    pub place: usize,
    pub name: String,
    pub profile: String,
    /// "casting 6 of 14", "about 1 minute".
    pub status: String,
}

/// One component the profiles use, on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentRow {
    pub name: String,
    pub carried: u32,
    /// "enough for about 5 players".
    pub lasts: String,
    /// Fewer players than the warning line.
    pub low: bool,
    /// Too few for one more cast.
    pub out: bool,
}

/// What the Buff Others page shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Desk {
    /// What it is doing, in a line: "Taking requests at the Holtburg Lifestone."
    pub headline: String,
    pub taking: bool,
    /// The post, by its label or "where it stood"; none before one is set.
    pub post: Option<String>,
    /// The post's place in centimetres, `cell x y z`, for the client to keep.
    pub post_place: Option<String>,
    pub line: Vec<Waiting>,
    pub components: Vec<ComponentRow>,
    /// The restock line: where and when it buys, or that it doesn't.
    pub restock: String,
    /// Each profile's name and how many of its spells the character casts.
    pub profiles: Vec<(String, u32)>,
    pub cooldown_minutes: u32,
    pub line_max: u32,
    pub friends_first: bool,
    /// The last player who told it something, and how long ago.
    pub last_tell: Option<(String, String)>,
    /// The owner's report since it was turned on.
    pub served: u32,
    pub buffs_cast: u32,
    pub buffs_failed: u32,
    /// Components used since it was turned on, by name.
    pub used: Vec<(String, u32)>,
    /// What the Low-Power card shows of it.
    pub card: Vec<(String, String)>,
    /// The AI answers: the model, today's answers and spend, and why it uses keywords now.
    pub ai: crate::ai::AiDesk,
    /// The tells heard and told lately, oldest first.
    pub talk: Vec<TalkLine>,
}

/// How a line in the conversation was answered, or who answered it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TalkHow {
    /// A keyword the bot knows.
    Keyword,
    /// Claude.
    Ai,
    /// Claude declined; the player had the fixed reply.
    Declined,
    /// The fixed reply: Claude could not or was not asked.
    Fixed,
    /// Not answered: the player's question was out, or they talk too fast.
    Unanswered,
    /// Asked, and Claude's answer not back yet.
    Waiting,
}

impl TalkHow {
    /// As the page's conversation tags it.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Keyword => "keyword",
            Self::Ai => "AI",
            Self::Declined => "declined",
            Self::Fixed => "fixed reply",
            Self::Unanswered => "not answered",
            Self::Waiting => "waiting",
        }
    }
}

/// One line of the conversation the page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TalkLine {
    /// The player who told it or was told it.
    pub player: String,
    /// The player said it; else the bot told it to them.
    pub heard: bool,
    pub text: String,
    pub how: TalkHow,
}

impl Desk {
    /// The owner's report in sentences.
    #[must_use]
    pub fn report_lines(&self) -> Vec<String> {
        let players = match self.served {
            1 => "1 player".to_owned(),
            n => format!("{n} players"),
        };
        let mut lines = vec![format!(
            "Served {players} with {} buffs since it was turned on.",
            self.buffs_cast
        )];
        if self.buffs_failed > 0 {
            lines.push(format!("{} buffs could not be cast.", self.buffs_failed));
        }
        if !self.used.is_empty() {
            let used: Vec<String> = self
                .used
                .iter()
                .map(|(n, c)| {
                    if *c == 1 {
                        format!("1 {n}")
                    } else {
                        format!("{c} {}", buff::plural(n))
                    }
                })
                .collect();
            lines.push(format!("Used {}.", buff::join(&used)));
        }
        lines
    }
}

/// A buff planned for the player being served.
#[derive(Debug, Clone, PartialEq)]
struct Planned {
    spell: u32,
    name: String,
    mana: u32,
}

/// What was sent last for the turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sent {
    Stance,
    Cast,
    Appraise,
}

/// The player being served.
#[derive(Debug, Clone, PartialEq)]
struct Serving {
    entry: Entry,
    spells: Vec<Planned>,
    next: usize,
    landed: u32,
    failed: Vec<String>,
    tries: u32,
    /// Asked to come closer, and waited for until then.
    closer: Option<Duration>,
    /// Not seen since then.
    gone_since: Option<Duration>,
    cancelled: bool,
    sent: Option<Sent>,
    /// Their level was asked for, then.
    appraised: Option<Duration>,
    /// The profile's buffs left out because they already had them, by spell name.
    had: Vec<String>,
}

/// Who stops it taking requests, if anything does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Closed {
    /// Too few components for another player, naming the one.
    Components(String),
}

/// What the activities share.
#[derive(Debug)]
struct State {
    s: BuffOthersSettings,
    line: Line,
    serving: Option<Serving>,
    outbox: VecDeque<(String, String)>,
    post: Option<Post>,
    /// The character's place at the last look.
    here: Option<Place>,
    looked_at: Option<Duration>,
    people: Option<Arc<crate::buff_others::People>>,
    character: Option<Arc<Character>>,
    /// Each profile's buffs as the character casts them now, by its key.
    plans: BTreeMap<String, Vec<Planned>>,
    /// Each profile's components per player.
    burns: BTreeMap<String, BTreeMap<u32, Burn>>,
    closed: Option<Closed>,
    /// Replies sent to each player lately, for the flood limit.
    replies: BTreeMap<String, VecDeque<Duration>>,
    /// When each player was last told the help line for words not understood.
    puzzled: BTreeMap<String, Duration>,
    /// When each ignored player was last noted.
    ignored_at: BTreeMap<String, Duration>,
    /// Players told "casting starts now" when they joined.
    told_start: BTreeSet<String>,
    last_tell: Option<(String, Duration)>,
    /// Deaths seen.
    deaths: Option<u32>,
    /// Components carried at the last look.
    carried: BTreeMap<u32, u32>,
    used: BTreeMap<u32, u32>,
    served: u32,
    cast: u32,
    failed: u32,
    /// The turn waits until then (no caster, a refusal).
    hold: Option<(Duration, String)>,
    /// Walking back waits until then (a walk failed).
    post_hold: Option<Duration>,
    /// The character needs mana for the next cast.
    need_mana: bool,
    /// A restock trip is wanted.
    restock_due: bool,
    restocking: bool,
    /// The restock activity's list for its next trip.
    restock_list: Vec<Restock>,
    restock_line: Option<String>,
    notes: Vec<String>,
    shown: Vec<String>,
    desk: Desk,
    doing: Option<String>,
    /// The AI bridge.
    ai: Option<crate::ai::Bridge>,
    /// AI answers are on and allowed now.
    ai_live: bool,
    /// Lines told later, each with when it goes.
    later: Vec<(Duration, String, String)>,
    /// The conversation the page shows, oldest first.
    talk: VecDeque<TalkLine>,
    /// The engine's time at the last look.
    now: Duration,
}

/// Lines of conversation the page keeps.
const TALK_KEPT: usize = 40;

/// How the lines saying where the post is begin.
const POST_LINE: &str = "Its post is ";
/// Replies one player may draw in a minute; more are not answered.
const REPLIES_PER_MINUTE: usize = 4;
/// The most replies waiting to go out.
const OUTBOX_MAX: usize = 24;
/// How often words not understood are answered, per player.
const PUZZLED_AGAIN: Duration = Duration::from_secs(120);
/// A player out of sight this long has left: their turn ends.
const GONE: Duration = Duration::from_secs(10);
/// How long a level is waited for once asked.
const LEVEL_WAIT: Duration = Duration::from_secs(5);

impl State {
    fn new(s: BuffOthersSettings) -> Self {
        Self {
            s,
            line: Line::default(),
            serving: None,
            outbox: VecDeque::new(),
            post: None,
            here: None,
            looked_at: None,
            people: None,
            character: None,
            plans: BTreeMap::new(),
            burns: BTreeMap::new(),
            closed: None,
            replies: BTreeMap::new(),
            puzzled: BTreeMap::new(),
            ignored_at: BTreeMap::new(),
            told_start: BTreeSet::new(),
            last_tell: None,
            deaths: None,
            carried: BTreeMap::new(),
            used: BTreeMap::new(),
            served: 0,
            cast: 0,
            failed: 0,
            hold: None,
            post_hold: None,
            need_mana: false,
            restock_due: false,
            restocking: false,
            restock_list: Vec::new(),
            restock_line: None,
            notes: Vec::new(),
            shown: Vec::new(),
            desk: Desk::default(),
            doing: None,
            ai: None,
            ai_live: false,
            later: Vec::new(),
            talk: VecDeque::new(),
            now: Duration::ZERO,
        }
    }

    /// A line of the conversation.
    fn talked(&mut self, player: &str, heard: bool, text: &str, how: TalkHow) {
        self.talk.push_back(TalkLine {
            player: player.to_owned(),
            heard,
            text: text.to_owned(),
            how,
        });
        while self.talk.len() > TALK_KEPT {
            self.talk.pop_front();
        }
    }

    /// The last line `player` said waits on how it is answered: now `how`.
    fn talk_answered(&mut self, player: &str, how: TalkHow) {
        let k = line::key(player);
        if let Some(t) = self
            .talk
            .iter_mut()
            .rev()
            .find(|t| t.heard && line::key(&t.player) == k)
        {
            t.how = how;
        }
    }

    /// Lines due by `now` join the replies.
    fn release(&mut self, now: Duration) {
        if self.later.is_empty() {
            return;
        }
        self.later.sort_by_key(|(at, _, _)| *at);
        while self.later.first().is_some_and(|(at, _, _)| *at <= now) {
            let (_, name, text) = self.later.remove(0);
            if self.outbox.len() < OUTBOX_MAX {
                self.outbox.push_back((name, text));
            }
        }
    }

    fn note(&mut self, line: String) {
        if !self.shown.contains(&line) {
            self.notes.push(line.clone());
            self.shown.push(line);
            if self.shown.len() > 20 {
                self.shown.remove(0);
            }
        }
    }

    /// Where its post is now, in place of what was said of the post before.
    fn note_post(&mut self, line: String) {
        self.shown.retain(|l| !l.starts_with(POST_LINE));
        self.note(line);
    }

    /// A reply to `name`, within the limits.
    fn reply(&mut self, name: &str, text: String) {
        if !request::tellable(name) {
            return;
        }
        if self.outbox.len() >= OUTBOX_MAX {
            self.note(
                "Replies are coming faster than they can be sent, so some were dropped.".into(),
            );
            return;
        }
        self.talked(name, false, &text, TalkHow::Keyword);
        self.outbox
            .push_back((name.trim_start_matches('+').to_owned(), text));
    }

    /// Whether `name` may draw another reply at `now`, counting it.
    fn may_reply(&mut self, name: &str, now: Duration) -> bool {
        let times = self.replies.entry(line::key(name)).or_default();
        while times
            .front()
            .is_some_and(|t| now.saturating_sub(*t) >= Duration::from_secs(60))
        {
            times.pop_front();
        }
        if times.len() >= REPLIES_PER_MINUTE {
            return false;
        }
        times.push_back(now);
        true
    }

    fn display(&self, key: &str) -> String {
        self.s
            .profile(key)
            .map_or_else(|| key.to_owned(), |p| p.name.clone())
    }

    /// How long the player at `place` (1 the next) waits, about.
    fn wait_for(&self, place: usize) -> Duration {
        let mut casts = self
            .serving
            .as_ref()
            .map_or(0, |s| s.spells.len().saturating_sub(s.next));
        for e in self.line.waiting.iter().take(place.saturating_sub(1)) {
            casts += self.plans.get(&e.profile).map_or(0, Vec::len);
        }
        self.s.cast_time * u32::try_from(casts).unwrap_or(u32::MAX)
    }

    /// Plan each profile's buffs and their components for the character now.
    fn plan_profiles(&mut self, c: &Character) {
        self.plans.clear();
        self.burns.clear();
        let casting = self.s.casting();
        let cat = &c.book.catalogue;
        for p in &self.s.profiles {
            let mut spells = Vec::new();
            let mut casts = Vec::new();
            for name in &p.families {
                let Some(key) = cat
                    .family_named(name)
                    .into_iter()
                    .find(|k| k.aim == Aim::Other)
                else {
                    continue;
                };
                if let Ok((sp, _)) = buff::choose(c, key, &casting) {
                    spells.push(Planned {
                        spell: sp.id,
                        name: sp.name.clone(),
                        mana: sp.mana,
                    });
                    casts.push(components::cast_of(c, sp));
                }
            }
            let k = p.name.to_lowercase();
            self.burns.insert(k.clone(), components::per_round(&casts));
            self.plans.insert(k, spells);
        }
    }

    /// The burn of the line as it stands: the one being served and each one waiting.
    fn line_burn(&self) -> Vec<BTreeMap<u32, Burn>> {
        let mut v = Vec::new();
        if let Some(s) = &self.serving {
            if let Some(b) = self.burns.get(&s.entry.profile) {
                // The share of the round still to cast.
                let left = s.spells.len().saturating_sub(s.next);
                let share = if s.spells.is_empty() {
                    0.0
                } else {
                    #[allow(clippy::cast_precision_loss)]
                    let share = left as f64 / s.spells.len() as f64;
                    share
                };
                v.push(
                    b.iter()
                        .map(|(k, b)| {
                            (
                                *k,
                                Burn {
                                    mean: b.mean * share,
                                    variance: b.variance * share,
                                    most: b.most,
                                },
                            )
                        })
                        .collect(),
                );
            }
        }
        for e in &self.line.waiting {
            if let Some(b) = self.burns.get(&e.profile) {
                v.push(b.clone());
            }
        }
        v
    }

    /// Whether components cover the line and one more player of `profile`; the component short
    /// otherwise.
    fn room_for(&self, profile: &str, c: &Character) -> Result<(), u32> {
        if !c.components_required {
            return Ok(());
        }
        let mut rounds = self.line_burn();
        if let Some(b) = self.burns.get(profile) {
            rounds.push(b.clone());
        }
        components::covers(&c.components, &components::add(&rounds))
    }

    /// Whether components cover the round of the player about to be served, `profile`; the
    /// component short otherwise.
    fn room_for_turn(&self, profile: &str, c: &Character) -> Result<(), u32> {
        if !c.components_required {
            return Ok(());
        }
        let rounds: Vec<_> = self.burns.get(profile).cloned().into_iter().collect();
        components::covers(&c.components, &components::add(&rounds))
    }

    /// The worst burn per player of each component over the profiles.
    fn worst_burn(&self) -> BTreeMap<u32, Burn> {
        let mut out: BTreeMap<u32, Burn> = BTreeMap::new();
        for b in self.burns.values() {
            for (k, v) in b {
                let o = out.entry(*k).or_default();
                if v.mean > o.mean {
                    o.mean = v.mean;
                    o.variance = v.variance;
                }
                o.most = o.most.max(v.most);
            }
        }
        out
    }

    /// Look at the world once a tick: the character, its place, deaths, components used, the
    /// tells heard.
    fn look(&mut self, view: &View<'_>) {
        if self.looked_at == Some(view.now) {
            return;
        }
        self.looked_at = Some(view.now);
        let now = view.now;
        self.now = now;
        let w = view.world;
        self.here = w.position;
        if self.post.is_none() {
            if let Some(p) = w.position {
                self.post = Some(Post {
                    place: p,
                    label: None,
                });
                self.note_post("Its post is where it stood when it was turned on.".into());
            }
        }
        if let Some(p) = &w.people {
            self.people = Some(Arc::clone(p));
        }
        match self.deaths {
            Some(d) if w.deaths > d => {
                self.note("The character died. It goes back to its post and carries on.".into());
                if let Some(s) = self.serving.take() {
                    let name = s.entry.name.clone();
                    self.line.put_back(s.entry);
                    self.reply(
                        &name,
                        "I was killed. I will be back at my post shortly, and you are next.".into(),
                    );
                }
                self.hold = None;
                self.post_hold = None;
            }
            _ => {}
        }
        self.deaths = Some(w.deaths);
        if let Some(c) = &w.character {
            let fresh = self
                .character
                .as_ref()
                .is_none_or(|old| !Arc::ptr_eq(old, c));
            if fresh {
                for (comp, n) in &c.components {
                    if let Some(was) = self.carried.get(comp) {
                        if n < was && !self.restocking {
                            *self.used.entry(*comp).or_insert(0) += was - n;
                        }
                    }
                }
                self.carried.clone_from(&c.components);
                self.plan_profiles(c);
                self.character = Some(Arc::clone(c));
                self.need_mana = self.need_mana && c.mana.0 < c.mana.1;
            }
        }
        self.line.tidy(&self.s.rules, now);
        self.check_components(now);
        self.update_desk(now);
    }

    /// Stop taking requests before components run out, and ask for a restock.
    fn check_components(&mut self, _now: Duration) {
        let Some(c) = self.character.clone() else {
            return;
        };
        if !c.components_required {
            self.closed = None;
            return;
        }
        // Closed when even the line as it stands and the cheapest profile can't be covered.
        let cheapest = self
            .burns
            .iter()
            .filter(|(k, _)| self.plans.get(*k).is_some_and(|p| !p.is_empty()))
            .min_by(|a, b| {
                let m = |x: &BTreeMap<u32, Burn>| x.values().map(|b| b.mean).sum::<f64>();
                m(a.1).total_cmp(&m(b.1))
            })
            .map(|(k, _)| k.clone());
        self.closed = match cheapest.map(|k| self.room_for(&k, &c)) {
            Some(Err(comp)) => Some(Closed::Components(c.book.catalogue.component_name(comp))),
            _ => None,
        };
        let low = self.worst_burn().iter().any(|(comp, b)| {
            let have = c.components.get(comp).copied().unwrap_or(0);
            components::rounds_left(have, b).is_some_and(|r| r < f64::from(self.s.low_players))
        });
        if self.s.vendor.is_some() && !self.restocking {
            let idle = self.serving.is_none() && self.line.waiting.is_empty();
            self.restock_due = self.closed.is_some() || (low && idle);
        } else {
            self.restock_due = false;
        }
        if self.restock_due {
            let burn = self.worst_burn();
            let wanted = components::wanted_for(self.s.restock_players, &burn);
            let cat = &c.book.catalogue;
            let mut list: Vec<Restock> = wanted
                .iter()
                .filter_map(|(comp, n)| {
                    cat.components.get(comp).map(|name| Restock {
                        name: name.clone(),
                        count: *n,
                    })
                })
                .collect();
            list.extend(self.s.restock_extra.iter().cloned());
            self.restock_list = list;
        }
    }

    /// A tell heard: what it asks, answered.
    fn heard(&mut self, t: &Tell, now: Duration) {
        let me = self.character.as_ref().map(|c| (c.name.clone(), c.id));
        if me
            .as_ref()
            .is_some_and(|(n, id)| line::key(n) == line::key(&t.from) || t.id == Some(*id))
        {
            return;
        }
        if !request::tellable(&t.from) {
            return;
        }
        let k = line::key(&t.from);
        if self.s.rules.ignores(&t.from) {
            let seen = self
                .ignored_at
                .get(&k)
                .is_some_and(|at| now.saturating_sub(*at) < Duration::from_secs(600));
            if !seen {
                self.ignored_at.insert(k.clone(), now);
                self.notes.push(format!(
                    "{} is on the ignore list, so they had no answer.",
                    t.from
                ));
            }
            return;
        }
        self.last_tell = Some((t.from.clone(), now));
        let asked = request::read(&t.text, &self.s.keywords());
        let shown_words = crate::ai::clean::heard(&t.text);
        self.talked(
            &t.from,
            true,
            &shown_words,
            if asked == Asked::Unknown {
                TalkHow::Fixed
            } else {
                TalkHow::Keyword
            },
        );
        // Words the keywords can't place go to Claude while AI answers are on.
        // Why not, when it isn't asked, is on the page; the owner's log has its daily lines.
        if asked == Asked::Unknown && self.ai_live && self.ask_ai(t, now).is_none() {
            return;
        }
        if asked == Asked::Unknown {
            let again = self
                .puzzled
                .get(&k)
                .is_none_or(|at| now.saturating_sub(*at) >= PUZZLED_AGAIN);
            if !again {
                return;
            }
            self.puzzled.insert(k.clone(), now);
        }
        if !self.may_reply(&t.from, now) {
            self.note(format!(
                "{} is sending tells faster than it answers, so some had no answer.",
                t.from
            ));
            return;
        }
        let name = t.from.clone();
        let keys = self.s.keyword_list();
        match asked {
            Asked::Help => self.reply(
                &name,
                format!(
                    "Tell me {keys} to join the line for those buffs. Tell me list for each one's spells, place for your place in line, or cancel to leave it."
                ),
            ),
            Asked::Unknown => self.reply(
                &name,
                format!("I can only cast buffs. Tell me {keys} to join the line, or help for more."),
            ),
            Asked::List => {
                let lines: Vec<String> = self
                    .s
                    .profiles
                    .iter()
                    .map(|p| {
                        let spells = self.plans.get(&p.name.to_lowercase());
                        match spells {
                            Some(v) if !v.is_empty() => {
                                let names: Vec<&str> =
                                    v.iter().map(|s| s.name.as_str()).collect();
                                format!("{}: {}.", p.name, names.join(", "))
                            }
                            _ => format!("{}: nothing I can cast right now.", p.name),
                        }
                    })
                    .collect();
                for l in lines {
                    for part in split_line(&l, 300) {
                        self.reply(&name, part);
                    }
                }
            }
            Asked::Cancel => {
                if self.line.leave(&name) {
                    self.reply(&name, "You have left the line.".into());
                    self.notes.push(format!("{name} left the line."));
                } else if self
                    .serving
                    .as_ref()
                    .is_some_and(|s| s.entry.key() == k)
                {
                    if let Some(s) = self.serving.as_mut() {
                        s.cancelled = true;
                    }
                    self.reply(&name, "Stopping your buffs.".into());
                    self.notes.push(format!("{name} asked to stop their buffs."));
                } else {
                    self.reply(&name, "You are not in the line.".into());
                }
            }
            Asked::Place => {
                if let Some(p) = self.line.place_of(&name) {
                    let wait = wait_words(self.wait_for(p));
                    self.reply(
                        &name,
                        format!("You are {} in line, {wait}.", request::ordinal(p)),
                    );
                } else if self.serving.as_ref().is_some_and(|s| s.entry.key() == k) {
                    self.reply(&name, "I am casting your buffs now.".into());
                } else {
                    self.reply(
                        &name,
                        format!("You are not in the line. Tell me {keys} to join it."),
                    );
                }
            }
            Asked::Profile(p) => self.request(t, &p, now),
        }
    }

    /// A request for profile `p`.
    fn request(&mut self, t: &Tell, p: &str, now: Duration) {
        let name = t.from.clone();
        let shown = self.display(p);
        let person = self
            .people
            .as_ref()
            .and_then(|pp| pp.find(&name, t.id).cloned());
        if let Some(why) = person.as_ref().and_then(|x| {
            self.s
                .rules
                .pk_refusal(x.player_killer)
                .or_else(|| self.s.rules.level_refusal(x.level))
        }) {
            self.reply(&name, why);
            self.notes.push(format!(
                "{name} asked for {shown} and was refused by the rules."
            ));
            return;
        }
        if self.plans.get(p).is_some_and(Vec::is_empty) {
            self.reply(
                &name,
                format!("I can't cast any of the {shown} buffs right now."),
            );
            return;
        }
        if let Some(c) = self.character.clone() {
            if let Err(comp) = self.room_for(p, &c) {
                let comp = c.book.catalogue.component_name(comp);
                self.reply(
                    &name,
                    format!(
                        "I am running low on {} and can't take more requests until I restock.",
                        buff::plural(&comp)
                    ),
                );
                self.notes.push(format!(
                    "{name} asked for {shown}, and was told no: too few {} for another player.",
                    buff::plural(&comp)
                ));
                return;
            }
        }
        let friend = self
            .s
            .friends
            .iter()
            .any(|f| line::key(f) == line::key(&name))
            || self.people.as_ref().is_some_and(|pp| pp.is_friend(&name));
        let idle = self.serving.is_none() && self.line.waiting.is_empty() && !self.restocking;
        let entry = Entry {
            name: name.clone(),
            id: t.id.or(person.map(|x| x.id)),
            profile: p.to_owned(),
            at: now,
            friend,
        };
        match self.line.join(entry, &self.s.rules, now) {
            Joined::At(place) => {
                self.notes.push(format!(
                    "{name} asked for {shown} and is {} in line.",
                    request::ordinal(place)
                ));
                let text = if self.restocking {
                    format!(
                        "I am buying components and will be back shortly. You are {} in line for {shown}.",
                        request::ordinal(place)
                    )
                } else if idle && place == 1 {
                    self.told_start.insert(line::key(&name));
                    format!("You are 1st in line for {shown}. Casting starts now.")
                } else {
                    format!(
                        "You are {} in line for {shown}, {}.",
                        request::ordinal(place),
                        wait_words(self.wait_for(place))
                    )
                };
                self.reply(&name, text);
            }
            Joined::Already(place) => self.reply(
                &name,
                format!("You are already {} in line.", request::ordinal(place)),
            ),
            Joined::BeingServed => self.reply(&name, "I am casting your buffs now.".into()),
            Joined::TooSoon(d) => self.reply(
                &name,
                format!(
                    "You had buffs a short while ago. Ask again in {}.",
                    wait_words(d)
                ),
            ),
            Joined::Full => {
                self.reply(
                    &name,
                    "The line is full. Ask again in a few minutes.".into(),
                );
                self.notes
                    .push(format!("{name} asked while the line was full."));
            }
        }
    }

    /// Metres from the character to its post.
    fn post_distance(&self) -> Option<f32> {
        let (here, post) = (self.here?, self.post.as_ref()?);
        Some(distance(&here, &post.place))
    }

    /// Whether it should walk back to its post before the next player.
    fn walk_back_due(&self, now: Duration) -> bool {
        self.post_distance().is_some_and(|d| {
            d > self.s.post_reach
                && d <= self.s.walk_reach
                && self.post_hold.is_none_or(|t| now >= t)
        })
    }

    /// The headline and the page.
    fn update_desk(&mut self, now: Duration) {
        let at = self.post.as_ref().map(|p| match &p.label {
            Some(l) => format!("at {l}"),
            None => "at its post".to_owned(),
        });
        let away = self.post_distance().filter(|d| *d > self.s.post_reach);
        let mut taking = true;
        let headline = if let Some(Closed::Components(comp)) = &self.closed {
            taking = false;
            format!(
                "Not taking requests: too few {} for another player.",
                buff::plural(comp)
            )
        } else if self.restocking {
            "Buying components. Requests wait in line.".to_owned()
        } else if let Some(s) = &self.serving {
            format!(
                "Buffing {}: {} of {}.",
                s.entry.name,
                (s.next + 1).min(s.spells.len().max(1)),
                s.spells.len()
            )
        } else if let Some(d) = away {
            if d > self.s.walk_reach {
                format!(
                    "Its post is {} metres away, too far to walk back. Taking requests here.",
                    d.round()
                )
            } else {
                "Walking back to its post.".to_owned()
            }
        } else {
            match &at {
                Some(a) => format!("Taking requests {a}."),
                None => "Taking requests.".to_owned(),
            }
        };
        let mut line = Vec::new();
        if let Some(s) = &self.serving {
            line.push(Waiting {
                place: 0,
                name: s.entry.name.clone(),
                profile: self.display(&s.entry.profile),
                status: format!(
                    "casting {} of {}",
                    (s.next + 1).min(s.spells.len().max(1)),
                    s.spells.len()
                ),
            });
        }
        for (i, e) in self.line.waiting.iter().enumerate() {
            line.push(Waiting {
                place: i + 1,
                name: e.name.clone(),
                profile: self.display(&e.profile),
                status: wait_words(self.wait_for(i + 1)),
            });
        }
        let mut comps: Vec<(u32, ComponentRow)> = Vec::new();
        if let Some(c) = &self.character {
            if c.components_required {
                for (comp, b) in self.worst_burn() {
                    let carried = c.components.get(&comp).copied().unwrap_or(0);
                    let left = components::rounds_left(carried, &b);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let players = left.map(|r| r.floor().clamp(0.0, 1e6) as u32);
                    let out = carried < b.most.max(1);
                    let lasts = match players {
                        _ if out => "none left".to_owned(),
                        None => "lasts".to_owned(),
                        Some(1) => "enough for about 1 player".to_owned(),
                        Some(n) if n >= 1000 => "enough for over 1000 players".to_owned(),
                        Some(n) => format!("enough for about {n} players"),
                    };
                    comps.push((
                        if out { 0 } else { players.unwrap_or(u32::MAX) },
                        ComponentRow {
                            name: c.book.catalogue.component_name(comp),
                            carried,
                            lasts,
                            low: out || players.is_some_and(|n| n < self.s.low_players),
                            out,
                        },
                    ));
                }
            }
        }
        // The least lasting first.
        comps.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
        let comps: Vec<ComponentRow> = comps.into_iter().map(|(_, r)| r).collect();
        let restock = match (&self.s.vendor, &self.restock_line) {
            (Some(v), _) if self.restocking => format!("Buying components at {v}."),
            (Some(v), Some(l)) => format!(
                "Restocks at {v} when components last fewer than {} players. {l}",
                self.s.low_players
            ),
            (Some(v), None) => format!(
                "Restocks at {v} when components last fewer than {} players.",
                self.s.low_players
            ),
            (None, _) => "Restocking is off: no vendor is set.".to_owned(),
        };
        let profiles = self
            .s
            .profiles
            .iter()
            .map(|p| {
                // Before the character is read, the spells the profile names.
                let n = match &self.character {
                    Some(_) => self.plans.get(&p.name.to_lowercase()).map_or(0, Vec::len),
                    None => p.families.len(),
                };
                (p.name.clone(), u32::try_from(n).unwrap_or(u32::MAX))
            })
            .collect();
        let used = self
            .used
            .iter()
            .filter_map(|(comp, n)| {
                self.character
                    .as_ref()
                    .map(|c| (c.book.catalogue.component_name(*comp), *n))
            })
            .collect();
        let last_tell = self
            .last_tell
            .as_ref()
            .map(|(n, at)| (n.clone(), ago(now.saturating_sub(*at))));
        // The card has the feature's line and the last tell already.
        let mut card = Vec::new();
        let names: Vec<String> = line.iter().map(|w| w.name.clone()).collect();
        card.push((
            "In line".to_owned(),
            match names.as_slice() {
                [] => "No one".to_owned(),
                [one] => one.clone(),
                [rest @ .., last] => format!("{}, then {last}", rest.join(", ")),
            },
        ));
        if let Some(r) = comps.first() {
            let all_fine = !r.low;
            card.push((
                "Components".to_owned(),
                if all_fine {
                    let mut s = r.lasts.clone();
                    if let Some(f) = s.get_mut(0..1) {
                        f.make_ascii_uppercase();
                    }
                    s
                } else {
                    format!("{} {}, {}", r.carried, buff::plural(&r.name), r.lasts)
                },
            ));
        }
        self.desk = Desk {
            headline: headline.clone(),
            taking,
            post: at,
            post_place: self.post.as_ref().map(Post::write),
            line,
            components: comps,
            restock,
            profiles,
            cooldown_minutes: u32::try_from(self.s.rules.cooldown.as_secs().div_ceil(60))
                .unwrap_or(u32::MAX),
            line_max: u32::try_from(self.s.rules.line_max).unwrap_or(u32::MAX),
            friends_first: self.s.rules.friends_first,
            last_tell,
            served: self.served,
            buffs_cast: self.cast,
            buffs_failed: self.failed,
            used,
            card,
            ai: self
                .ai
                .as_ref()
                .map(crate::ai::Bridge::desk)
                .unwrap_or_default(),
            talk: self.talk.iter().cloned().collect(),
        };
        self.doing = Some(headline);
    }

    /// The turn of the player being served is over.
    fn finish_turn(&mut self) {
        let Some(s) = self.serving.take() else {
            return;
        };
        self.line.done();
        self.told_start.remove(&s.entry.key());
        let name = s.entry.name.clone();
        if s.cancelled {
            self.notes
                .push(format!("Stopped {name}'s buffs: {} were cast.", s.landed));
            self.served += 1;
            return;
        }
        self.served += 1;
        let total = s.spells.len();
        let had = if s.had.is_empty() {
            String::new()
        } else {
            format!(" You already had {}.", buff::join(&s.had))
        };
        if s.failed.is_empty() {
            self.reply(&name, format!("Done: {} buffs cast on you.{had}", s.landed));
            self.notes
                .push(format!("Buffed {name}: {} buffs.", s.landed));
        } else {
            let failed = buff::join(&s.failed);
            self.reply(
                &name,
                format!(
                    "Done: {} of {total} buffs. Not cast: {failed}.{had}",
                    s.landed
                ),
            );
            self.notes.push(format!(
                "Buffed {name}: {} of {total} buffs. Not cast: {failed}.",
                s.landed
            ));
        }
    }

    /// The turn ends with a line to the player and the log, and no "Done".
    fn end_turn(&mut self, to_player: Option<String>, note: String) {
        let Some(s) = self.serving.take() else {
            return;
        };
        self.line.done();
        self.told_start.remove(&s.entry.key());
        if let Some(t) = to_player {
            self.reply(&s.entry.name, t);
        }
        self.notes.push(note);
    }
}

/// A profile's buffs split by what a player has on already: the ones to cast, and the names of
/// the ones on at their level or higher with more than the rebuff margin left.
fn already(
    c: &Character,
    planned: Vec<Planned>,
    on: Option<&[crate::follow::MateBuff]>,
) -> (Vec<Planned>, Vec<String>) {
    let Some(on) = on else {
        return (planned, Vec::new());
    };
    let cat = &c.book.catalogue;
    let mut had = Vec::new();
    let cast = planned
        .into_iter()
        .filter(|p| {
            let Some(sp) = cat.spells.get(&p.spell) else {
                return true;
            };
            let m = buff::margin(sp.duration, Duration::from_secs(300));
            let covered = on.iter().any(|b| {
                b.category == sp.family.category
                    && b.difficulty >= sp.difficulty
                    && b.left.is_none_or(|l| l > m)
            });
            if covered {
                had.push(p.name.clone());
            }
            !covered
        })
        .collect();
    (cast, had)
}

/// `text` cut into pieces of at most `most` characters at its commas or spaces.
fn split_line(text: &str, most: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ') {
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > most {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

type Shared = Rc<RefCell<State>>;

/// Buff Others' activities, in the order the engine should hold them: the turns first, so its
/// row is the feature's.
#[must_use]
pub fn buff_others<C: From<Command> + 'static>(
    settings: BuffOthersSettings,
) -> Vec<Box<dyn Activity<C>>> {
    let clock: Arc<dyn crate::clock::Clock> = Arc::new(crate::clock::SystemClock::new(0));
    buff_others_with(settings, crate::ai::AiSettings::default(), clock).0
}

/// Buff Others with its AI answers on `ai`'s limits, its day read from `clock`, and the handle
/// the client keeps to tell it of the key and read what it spent.
pub fn buff_others_with<C: From<Command> + 'static>(
    settings: BuffOthersSettings,
    ai: crate::ai::AiSettings,
    clock: Arc<dyn crate::clock::Clock>,
) -> (Vec<Box<dyn Activity<C>>>, AiHandle) {
    let own = settings.own_profile.clone();
    let mana_below = settings.mana_below;
    let restock = SellSettings {
        junk: false,
        profile: false,
        free_slots: 0,
        burden_percent: 0,
        vendor: settings.vendor.clone(),
        restock: Vec::new(),
    };
    let mut state = State::new(settings);
    state.ai = Some(crate::ai::Bridge::new(BotFeature::BuffBotAi, ai, clock));
    state.update_desk(Duration::ZERO);
    let s: Shared = Rc::new(RefCell::new(state));
    let handle = AiHandle { s: Rc::clone(&s) };
    let mut v: Vec<Box<dyn Activity<C>>> = vec![
        Box::new(AiAnswers::new(Rc::clone(&s))),
        Box::new(Turns { s: Rc::clone(&s) }),
        Box::new(Replies {
            s: Rc::clone(&s),
            sending: None,
        }),
        Box::new(Mana {
            s: Rc::clone(&s),
            inner: AutoHeal::new(HealSettings {
                health_below: 0,
                stamina_below: 0,
                mana_below: Some(mana_below),
                ..HealSettings::default()
            }),
            line: mana_below,
        }),
    ];
    if let Some(profile) = own {
        v.push(Box::new(OwnBuffs {
            s: Rc::clone(&s),
            inner: AutoBuff::new(BuffSettings {
                profile,
                ..BuffSettings::default()
            }),
        }));
    }
    v.push(Box::new(BackToPost { s: Rc::clone(&s) }));
    v.push(Box::new(Restocking {
        s,
        inner: AutoSell::new(restock).buying_only(),
    }));
    (v, handle)
}

const NAME: &str = "Buff Others";

/// The turns of the line: each player's buffs in turn.
#[derive(Debug)]
pub struct Turns {
    s: Shared,
}

impl Turns {
    fn cast<C: From<Command>>(s: &mut State, c: &Character, now: Duration) -> Step<C> {
        let Some(sv) = s.serving.as_mut() else {
            return Step::Working;
        };
        let name = sv.entry.name.clone();
        if sv.cancelled || sv.next >= sv.spells.len() {
            s.finish_turn();
            return Step::Working;
        }
        let person = s
            .people
            .as_ref()
            .and_then(|p| p.find(&name, sv.entry.id).cloned());
        let Some(person) = person else {
            let since = *sv.gone_since.get_or_insert(now);
            if now.saturating_sub(since) >= GONE {
                s.end_turn(
                    None,
                    format!("{name} went out of sight, so their turn ended."),
                );
            }
            return Step::Working;
        };
        sv.gone_since = None;
        sv.entry.id = Some(person.id);
        // The rules again, now the player is in sight.
        let rules = s.s.rules.clone();
        if rules.min_level > 0 || rules.max_level.is_some() {
            match person.level {
                None if sv.appraised.is_none() => {
                    sv.appraised = Some(now);
                    sv.sent = Some(Sent::Appraise);
                    return Step::Act(
                        Action::command(
                            ActionKind::Use,
                            None,
                            C::from(Command::Appraise(person.id)),
                            format!("assessing {name} for the level rule"),
                        )
                        .routine(),
                    );
                }
                None if sv
                    .appraised
                    .is_some_and(|t| now.saturating_sub(t) < LEVEL_WAIT) =>
                {
                    return Step::Working;
                }
                level => {
                    if let Some(why) = rules.level_refusal(level) {
                        s.end_turn(Some(why), format!("{name} was refused by the level rule."));
                        return Step::Working;
                    }
                }
            }
        }
        if let Some(why) = rules.pk_refusal(person.player_killer) {
            s.end_turn(
                Some(why),
                format!("{name} was refused by the player killer rule."),
            );
            return Step::Working;
        }
        let far = match (s.here, person.place) {
            (Some(me), Some(them)) => distance(&me, &them) > s.s.range,
            _ => false,
        };
        let sv = s.serving.as_mut().expect("serving");
        if far {
            match sv.closer {
                None => {
                    sv.closer = Some(now + s.s.come_closer);
                    let range = s.s.range.round();
                    let secs = s.s.come_closer.as_secs();
                    s.reply(
                        &name,
                        format!(
                            "Please come within {range} metres of me. I will wait {secs} seconds."
                        ),
                    );
                }
                Some(t) if now >= t => {
                    s.end_turn(
                        Some(
                            "You did not come near enough. Tell me again when you are close."
                                .into(),
                        ),
                        format!("{name} did not come near enough, so their turn ended."),
                    );
                }
                Some(_) => {}
            }
            return Step::Working;
        }
        sv.closer = None;
        if c.busy {
            return Step::Working;
        }
        let p = sv.spells[sv.next].clone();
        if c.mana.0 < p.mana + 5 {
            s.need_mana = true;
            s.doing = Some("Getting mana back.".into());
            return Step::Working;
        }
        if c.stance != Stance::Magic {
            if c.caster.is_some() {
                sv.sent = Some(Sent::Stance);
                return Step::Act(Action::command(
                    ActionKind::Mode,
                    None,
                    C::from(Command::Fight(true)),
                    "going into the magic stance to cast",
                ));
            }
            let why = "Buff Others needs a wand, staff or orb held to cast.".to_owned();
            s.note(why.clone());
            s.hold = Some((now + Duration::from_secs(60), why));
            return Step::Working;
        }
        sv.sent = Some(Sent::Cast);
        Step::Act(Action::command(
            ActionKind::Cast,
            Some(AutoDomain::Support),
            C::from(Command::Cast {
                spell: p.spell,
                target: Some(person.id),
            }),
            format!("casting {} on {name}", p.name),
        ))
    }
}

impl<C: From<Command>> Activity<C> for Turns {
    fn id(&self) -> &str {
        "buff-others"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Combat
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn observe(&mut self, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        s.look(view);
        // Every tick's tells, even two ticks at one time.
        for t in &view.world.tells {
            s.heard(t, view.now);
        }
        if !view.world.tells.is_empty() {
            s.check_components(view.now);
            s.update_desk(view.now);
        }
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        let now = view.now;
        if s.hold.as_ref().is_some_and(|(t, _)| now < *t) || s.restocking {
            return None;
        }
        s.hold = None;
        if let Some(sv) = &s.serving {
            return Some(Want::because(format!("Buffing {}.", sv.entry.name)));
        }
        if s.line.waiting.is_empty() || s.walk_back_due(now) {
            return None;
        }
        let c = s.character.clone()?;
        // Before the next player: components for them, else the turn waits for a restock.
        let first = s.line.waiting.front()?.clone();
        if let Err(comp) = s.room_for_turn(&first.profile, &c) {
            if s.s.vendor.is_some() {
                return None;
            }
            let comp = c.book.catalogue.component_name(comp);
            s.line.leave(&first.name);
            s.reply(
                &first.name,
                format!(
                    "I have run too low on {} to buff you. Sorry.",
                    buff::plural(&comp)
                ),
            );
            return None;
        }
        Some(Want::because(format!("{} is next in line.", first.name)))
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let now = view.now;
        let Some(c) = s.character.clone() else {
            return Step::Working;
        };
        if s.serving.is_none() {
            let Some(e) = s.line.next(now) else {
                return Step::Working;
            };
            let planned = s.plans.get(&e.profile).cloned().unwrap_or_default();
            let shown = s.display(&e.profile);
            // What their own client says they have already is left out.
            let on = s
                .people
                .as_ref()
                .and_then(|p| p.find(&e.name, e.id))
                .and_then(|p| p.buffs.clone());
            let (spells, had) = already(&c, planned, on.as_deref());
            if spells.is_empty() && !had.is_empty() {
                let name = e.name.clone();
                s.line.done();
                s.reply(
                    &name,
                    format!(
                        "You already have every {shown} buff I cast, so there is nothing to add."
                    ),
                );
                s.notes
                    .push(format!("{name} already had every {shown} buff."));
                return Step::Working;
            }
            if spells.is_empty() {
                let name = e.name.clone();
                s.line.done();
                s.reply(
                    &name,
                    format!("I can't cast any of the {shown} buffs right now."),
                );
                return Step::Working;
            }
            if !s.told_start.contains(&e.key()) {
                s.reply(
                    &e.name,
                    format!("Your turn: casting {shown} now, {} buffs.", spells.len()),
                );
            }
            s.notes.push(format!(
                "Buffing {}: {shown}, {} buffs.",
                e.name,
                spells.len()
            ));
            s.serving = Some(Serving {
                entry: e,
                spells,
                next: 0,
                landed: 0,
                failed: Vec::new(),
                tries: 0,
                closer: None,
                gone_since: None,
                cancelled: false,
                sent: None,
                appraised: None,
                had,
            });
        }
        let step = Turns::cast(&mut s, &c, now);
        s.update_desk(now);
        step
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        let now = view.now;
        let tries = s.s.tries;
        let Some(sv) = s.serving.as_mut() else {
            return After::More;
        };
        let Some(sent) = sv.sent.take() else {
            return After::More;
        };
        match sent {
            Sent::Appraise => return After::More,
            Sent::Stance => {
                if let Answer::Refused(_) | Answer::Failed(_) = answer {
                    s.hold = Some((now + Duration::from_secs(10), String::new()));
                }
                return After::More;
            }
            Sent::Cast => {}
        }
        let spell = sv.spells.get(sv.next).cloned();
        let Some(spell) = spell else {
            return After::More;
        };
        match answer {
            Answer::Done => {
                sv.landed += 1;
                sv.next += 1;
                sv.tries = 0;
                s.cast += 1;
                s.need_mana = false;
            }
            Answer::Refused(why) => {
                let line = format!("Buff Others waits a minute: {why}");
                s.note(line.clone());
                s.hold = Some((now + Duration::from_secs(60), line));
            }
            Answer::Failed(_) | Answer::TimedOut => {
                let why = match answer {
                    Answer::Failed(w) => w.clone(),
                    _ => "no answer came".to_owned(),
                };
                let code = buff::code_of(&why);
                if code == Some(0x0401) {
                    s.need_mana = true;
                } else if code.and_then(buff::hopeless).is_some() {
                    sv.failed.push(spell.name.clone());
                    sv.next += 1;
                    sv.tries = 0;
                    s.failed += 1;
                } else {
                    sv.tries += 1;
                    if sv.tries >= tries {
                        sv.failed.push(spell.name.clone());
                        sv.next += 1;
                        sv.tries = 0;
                        s.failed += 1;
                    }
                }
            }
        }
        if s.serving
            .as_ref()
            .is_some_and(|sv| sv.next >= sv.spells.len())
        {
            s.finish_turn();
        }
        s.update_desk(now);
        After::More
    }

    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        if let Some(sv) = s.serving.take() {
            s.line.put_back(sv.entry);
        }
        s.hold = None;
        s.need_mana = false;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.s.borrow_mut().notes)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        Report {
            settings: Some(s.s.line()),
            doing: s.doing.clone(),
            warning: !s.desk.taking,
            notes: s.shown.iter().rev().take(3).rev().cloned().collect(),
            page: Some(Page::BuffOthers(Box::new(s.desk.clone()))),
            ..Report::default()
        }
    }

    fn set_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        let mut s = self.s.borrow_mut();
        let number = || {
            value
                .trim()
                .parse::<u32>()
                .map_err(|_| format!("{key} takes a whole number."))
        };
        let yes = || match value.trim() {
            "yes" | "on" | "true" => Ok(true),
            "no" | "off" | "false" => Ok(false),
            _ => Err(format!("{key} takes yes or no.")),
        };
        match key {
            "post" => match value.trim() {
                "clear" => s.post = None,
                v if v == "here" || v.starts_with("here|") => {
                    let here = s.here.ok_or("The character's place isn't known yet.")?;
                    let label = v
                        .strip_prefix("here|")
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .map(str::to_owned);
                    let line = match &label {
                        Some(l) => format!("Its post is set at {l}."),
                        None => "Its post is set where the character stands.".to_owned(),
                    };
                    s.post = Some(Post { place: here, label });
                    s.post_hold = None;
                    s.note_post(line);
                }
                v => {
                    let post = Post::read(v).ok_or("A post is a cell and a point.")?;
                    if s.post.as_ref() != Some(&post) {
                        s.note_post(match &post.label {
                            Some(l) => format!("Its post is set at {l}."),
                            None => "Its post is set where the character stood.".to_owned(),
                        });
                    }
                    s.post = Some(post);
                    s.post_hold = None;
                }
            },
            "cooldown_minutes" => {
                s.s.rules.cooldown = Duration::from_secs(u64::from(number()?.min(24 * 60)) * 60);
            }
            "line_max" => s.s.rules.line_max = usize::try_from(number()?.clamp(1, 50)).unwrap_or(8),
            "friends_first" => s.s.rules.friends_first = yes()?,
            "pk" => s.s.rules.pk = PkRule::parse(value).ok_or("pk is everyone, non-pk or pk.")?,
            "min_level" => s.s.rules.min_level = number()?,
            "max_level" => {
                s.s.rules.max_level = match number()? {
                    0 => None,
                    n => Some(n),
                };
            }
            "ignore" => {
                s.s.rules.ignore = value
                    .split(',')
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            _ => return Err(format!("Buff Others has no setting {key}.")),
        }
        let now = s.looked_at.unwrap_or_default();
        s.update_desk(now);
        Ok(())
    }
}

/// Replies by tell, one line at a time within the chat limits.
#[derive(Debug)]
pub struct Replies {
    s: Shared,
    sending: Option<(String, String)>,
}

/// What the client answers a line its chat limit holds back, which goes again.
pub const CHAT_LIMIT: &str = "the chat limit is reached";

/// A tell's line as the chat box takes it.
#[must_use]
pub fn tell_line(name: &str, text: &str) -> String {
    format!("/t {name}, {text}")
}

impl<C: From<Command>> Activity<C> for Replies {
    fn id(&self) -> &str {
        "buff-others-tells"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Vitals
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        s.release(view.now);
        let (name, _) = s.outbox.front()?;
        Some(Want::because(format!("A reply to {name} waits.")))
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let Some((name, text)) = s.outbox.pop_front() else {
            return Step::Working;
        };
        let line = tell_line(&name, &text);
        self.sending = Some((name.clone(), text));
        Step::Act(Action {
            kind: ActionKind::Chat,
            domain: Some(AutoDomain::Support),
            body: Body::Line(line),
            timeout: ActionKind::Chat.default_timeout(),
            what: format!("telling {name}"),
            routine: false,
        })
    }

    fn answered(&mut self, answer: &Answer, _: &View<'_>) -> After {
        let sent = self.sending.take();
        match (answer, sent) {
            // The client's own chat limit held it: it goes again, first.
            (Answer::Failed(why), Some(line)) if why.contains(CHAT_LIMIT) => {
                self.s.borrow_mut().outbox.push_front(line);
            }
            (Answer::Failed(why) | Answer::Refused(why), Some((name, _))) => {
                self.s
                    .borrow_mut()
                    .notes
                    .push(format!("A tell to {name} did not go: {why}"));
            }
            _ => {}
        }
        After::More
    }

    fn reset(&mut self) {
        self.sending = None;
        self.s.borrow_mut().outbox.clear();
    }
}

/// The character's own mana, by Auto-Heal's methods, under the line or when a cast needs it.
#[derive(Debug)]
pub struct Mana {
    s: Shared,
    inner: AutoHeal,
    line: u32,
}

impl<C: From<Command>> Activity<C> for Mana {
    fn id(&self) -> &str {
        "buff-others-mana"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Vitals
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn yields_to(&self) -> Option<BotFeature> {
        Some(BotFeature::Vitals)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let need = {
            let mut s = self.s.borrow_mut();
            s.look(view);
            s.need_mana
        };
        self.inner.settings.mana_below = Some(if need { 100 } else { self.line });
        Activity::<C>::want(&mut self.inner, view)
    }

    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C> {
        own_step(self.inner.next(view, budget), "Its own healing")
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        own_after(
            Activity::<C>::answered(&mut self.inner, answer, view),
            "Its own healing",
        )
    }

    fn reset(&mut self) {
        Activity::<C>::reset(&mut self.inner);
    }

    fn take_notes(&mut self) -> Vec<String> {
        own_notes(
            Activity::<C>::take_notes(&mut self.inner),
            "Auto-Heal",
            "Its own healing",
        )
    }
}

/// The character's own buffs, by an Auto-Buff profile, while Auto-Buff itself is off.
#[derive(Debug)]
pub struct OwnBuffs {
    s: Shared,
    inner: AutoBuff,
}

impl<C: From<Command>> Activity<C> for OwnBuffs {
    fn id(&self) -> &str {
        "buff-others-own"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Buffs
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn yields_to(&self) -> Option<BotFeature> {
        Some(BotFeature::SelfBuff)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::BuffLanded]
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        self.s.borrow_mut().look(view);
        Activity::<C>::want(&mut self.inner, view)
    }

    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C> {
        own_step(self.inner.next(view, budget), "Its own buffing")
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        own_after(
            Activity::<C>::answered(&mut self.inner, answer, view),
            "Its own buffing",
        )
    }

    fn reset(&mut self) {
        Activity::<C>::reset(&mut self.inner);
    }

    fn take_notes(&mut self) -> Vec<String> {
        own_notes(
            Activity::<C>::take_notes(&mut self.inner),
            "Auto-Buff",
            "Its own buffing",
        )
    }
}

/// Walking back to its post between players: after a cast that moved it, a death or a relog.
#[derive(Debug)]
pub struct BackToPost {
    s: Shared,
}

impl<C: From<Command>> Activity<C> for BackToPost {
    fn id(&self) -> &str {
        "buff-others-post"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Travel
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved]
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        if s.serving.is_some() || s.restocking || !s.walk_back_due(view.now) {
            return None;
        }
        let d = s.post_distance()?;
        Some(Want::because(format!(
            "Its post is {} metres away.",
            d.round()
        )))
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let s = self.s.borrow();
        let (Some(post), Some(d)) = (s.post.clone(), s.post_distance()) else {
            return Step::Working;
        };
        let secs = (d / 2.0 + 10.0).clamp(10.0, 240.0);
        Step::Act(
            Action::command(
                ActionKind::Move,
                Some(AutoDomain::Nav),
                C::from(Command::MoveTo {
                    object: None,
                    place: post.place,
                    range: 1.0,
                }),
                "walking back to its post".to_owned(),
            )
            .with_timeout(Duration::from_secs_f32(secs)),
        )
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        match answer {
            Answer::Done => s.post_hold = None,
            Answer::Refused(_) => {
                s.post_hold = Some(view.now + crate::player_yield());
            }
            Answer::Failed(why) => {
                let wait = if why.contains("interrupted") || why.contains("player_moving") {
                    crate::player_yield()
                } else {
                    s.note(format!(
                        "It could not walk back to its post ({why}). It takes requests where it stands and tries again in a minute."
                    ));
                    Duration::from_secs(60)
                };
                s.post_hold = Some(view.now + wait);
            }
            Answer::TimedOut => {
                s.post_hold = Some(view.now + Duration::from_secs(60));
            }
        }
        After::More
    }
}

/// Restocking components through Auto-Sell's vendor trip: a walk to the vendor, the buying and
/// a walk back. Each action needs the vendor trip feature's rule as well as Buff Others'.
#[derive(Debug)]
pub struct Restocking {
    s: Shared,
    inner: AutoSell,
}

impl<C: From<Command>> Activity<C> for Restocking {
    fn id(&self) -> &str {
        "buff-others-restock"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Errands
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn also_gated_by(&self) -> &[BotFeature] {
        &[BotFeature::VendorTrip]
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved, Signal::QueueServed]
    }

    fn stall_after(&self) -> Duration {
        Duration::from_secs(90)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        if s.serving.is_some() {
            return None;
        }
        if !self.inner.on_trip() {
            if s.restocking {
                s.restocking = false;
                s.restock_line = self.inner.last_trip().map(str::to_owned);
                if let Some(l) = s.restock_line.clone() {
                    s.note(l);
                }
                s.update_desk(view.now);
            }
            if !s.restock_due || self.inner.held(view.now).is_some() {
                return None;
            }
            self.inner.settings.restock = s.restock_list.clone();
            self.inner.settings.vendor.clone_from(&s.s.vendor);
            self.inner.restock_now();
        }
        drop(s);
        let w = Activity::<C>::want(&mut self.inner, view);
        if w.is_some() {
            let mut s = self.s.borrow_mut();
            if !s.restocking {
                s.restocking = true;
                s.restock_due = false;
                if let Some((first, _)) = s.line.waiting.front().map(|e| (e.name.clone(), ())) {
                    s.reply(
                        &first,
                        "I am buying components and will be back shortly. You are next.".into(),
                    );
                }
                s.update_desk(view.now);
            }
        }
        w
    }

    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C> {
        own_step(self.inner.next(view, budget), "Its restocking trip")
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        own_after(
            Activity::<C>::answered(&mut self.inner, answer, view),
            "Its restocking trip",
        )
    }

    fn reset(&mut self) {
        Activity::<C>::reset(&mut self.inner);
        self.s.borrow_mut().restocking = false;
    }

    fn take_notes(&mut self) -> Vec<String> {
        own_notes(
            Activity::<C>::take_notes(&mut self.inner),
            "Auto-Sell",
            "Its restocking trip",
        )
    }
}

/// What one player of each profile burns of each component, by the profile's key, as the
/// character casts them now.
#[must_use]
pub fn profile_burns(
    c: &Character,
    settings: &BuffOthersSettings,
) -> BTreeMap<String, BTreeMap<u32, Burn>> {
    let mut st = State::new(settings.clone());
    st.plan_profiles(c);
    st.burns
}

/// A wrapped feature's lines said as Buff Others' own: "Auto-Heal waits for mana to cast." as
/// "Its own healing waits for mana to cast.", so the log never names a feature that may be off.
pub(crate) fn own_notes(notes: Vec<String>, inner: &str, words: &str) -> Vec<String> {
    notes
        .into_iter()
        .map(|n| match n.strip_prefix(inner) {
            Some(rest) => format!("{words}{rest}"),
            None => n,
        })
        .collect()
}

/// A wrapped feature's step, its why said as Buff Others' own.
fn own_step<C>(step: Step<C>, words: &str) -> Step<C> {
    match step {
        Step::Done(why) if !why.is_empty() => Step::Done(format!("{words}: {why}")),
        Step::Failed(why) if !why.is_empty() => Step::Failed(format!("{words}: {why}")),
        other => other,
    }
}

/// A wrapped feature's answer, its why said as Buff Others' own.
pub(crate) fn own_after(after: After, words: &str) -> After {
    match after {
        After::Done(why) if !why.is_empty() => After::Done(format!("{words}: {why}")),
        After::Failed(why) if !why.is_empty() => After::Failed(format!("{words}: {why}")),
        other => other,
    }
}
