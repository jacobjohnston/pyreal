//! DreamWeave's quest tracker, read from its own messages as its web client reads them (the wire
//! facts are in the shared notes' `dreamweave-quest-wire.md`; no code of the web client is used):
//! the client subscribes once a session (`0x4457000C`, version 10) and the server, in that version
//! or its own lower one, pushes the tracked quest with its steps, the quests started, the kill
//! tasks ([`super::kill_tasks`]) and the quest stamps (`0x4457000D`); the
//! quest log, the catalog of every quest and the character's standing in each come on request
//! (`0x4457000E`), at most eight requests in two seconds. Directions to the tracked quest's next
//! step come from the route feed (`0x44570014` and `0x44570015`).
//!
//! Every message is a top-level game message: a `u32` opcode and its body, little-endian, strings
//! a `u16` byte length and UTF-8 with no padding. A broken message is dropped and the state it
//! would have replaced is kept.

use super::kill_tasks::{self, KillTasks};
use pyreal_client_model::server_feed::quest_givers::QuestMark;
use std::collections::{BTreeMap, VecDeque};

use sha2::{Digest, Sha256};

pub const SUBSCRIBE: u32 = 0x4457_000C;
pub const UPDATE: u32 = 0x4457_000D;
pub const REQUEST: u32 = 0x4457_000E;
pub const NAV_REQUEST: u32 = 0x4457_0014;
pub const NAV_ROUTE: u32 = 0x4457_0015;

/// The highest version of the tracker's messages read here.
pub const VERSION: u32 = 11;
/// From this version a Random is answered with an [`Offer`] and tracks nothing by itself.
pub const OFFERS: u32 = 9;
/// From this version a step's parts can be chosen among.
pub const PARTS: u32 = 10;
/// From this version the server says what each quest pays ([`Amounts`]) and when it was last done.
pub const AMOUNTS: u32 = 11;

/// Requests the server takes in [`LIMIT_SECONDS`]; more are dropped unanswered.
pub const LIMIT: usize = 8;
pub const LIMIT_SECONDS: f64 = 2.0;

/// A quest id is cut to this many bytes, on a character's boundary.
pub const ID_BYTES: usize = 48;

/// The request ops.
pub mod op {
    pub const TRACK: u8 = 1;
    pub const UNTRACK: u8 = 2;
    pub const RANDOM: u8 = 3;
    pub const LOG: u8 = 4;
    pub const DONE: u8 = 5;
    pub const MARK: u8 = 6;
    pub const UNMARK: u8 = 7;
    pub const LIST: u8 = 8;
    pub const CATALOG: u8 = 9;
    pub const STATUS: u8 = 10;
    /// The part of an any-order step to do next, its `page` as a part's mark has it.
    pub const CHOOSE_PART: u8 = 12;
    pub const AMOUNTS: u8 = 13;
}

/// The `page` that names part `part` of step `step`.
#[must_use]
pub fn part_page(step: usize, part: usize) -> u16 {
    u16::try_from(step).unwrap_or(0) & 0xFF | (u16::try_from(part + 1).unwrap_or(0) << 8)
}

/// Why a message was dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    TooShort,
    Version,
    Kind,
    Count,
    Truncated,
    Entry,
    Utf8,
}

/// A reader over a message or one of its blocks.
#[derive(Debug, Clone)]
pub(super) struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub(super) const fn new(b: &'a [u8]) -> Self {
        Self { b, at: 0 }
    }

    fn left(&self) -> usize {
        self.b.len() - self.at
    }

    fn bytes(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let s = self.b.get(self.at..self.at + n).ok_or(Error::Truncated)?;
        self.at += n;
        Ok(s)
    }

    pub(super) fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.bytes(1)?[0])
    }

    pub(super) fn u16(&mut self) -> Result<u16, Error> {
        let b = self.bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub(super) fn u32(&mut self) -> Result<u32, Error> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub(super) fn f32(&mut self) -> Result<f32, Error> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn hash(&mut self) -> Result<[u8; 8], Error> {
        let mut h = [0; 8];
        h.copy_from_slice(self.bytes(8)?);
        Ok(h)
    }

    pub(super) fn str(&mut self) -> Result<String, Error> {
        let n = usize::from(self.u16()?);
        let b = self.bytes(n)?;
        std::str::from_utf8(b)
            .map(str::to_owned)
            .map_err(|_| Error::Utf8)
    }

    /// A string of at most `most` bytes.
    pub(super) fn short(&mut self, most: usize) -> Result<String, Error> {
        let at = self.at;
        let s = self.str()?;
        if self.at - at - 2 > most {
            return Err(Error::Entry);
        }
        Ok(s)
    }

    /// A block: its `u16` length, at least `min`, and a reader over it; this reader moves past it.
    pub(super) fn block(&mut self, min: usize) -> Result<Reader<'a>, Error> {
        let n = usize::from(self.u16()?);
        let b = self.bytes(n)?;
        if n < min {
            return Err(Error::Entry);
        }
        Ok(Reader::new(b))
    }
}

/// A quest's kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Unknown,
    Once,
    Daily,
    Repeatable,
}

impl Kind {
    const fn of(b: u8) -> Self {
        match b {
            1 => Self::Once,
            2 => Self::Daily,
            3 => Self::Repeatable,
            _ => Self::Unknown,
        }
    }

    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Unknown => "Quest",
            Self::Once => "Once",
            Self::Daily => "Daily",
            Self::Repeatable => "Repeatable",
        }
    }
}

/// A step's state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StepState {
    #[default]
    Todo,
    Current,
    Done,
    Hidden,
}

/// One step of the tracked quest, or of a quest it wraps.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Step {
    pub state: StepState,
    pub optional: bool,
    pub manual: bool,
    /// The server takes a mark for it now.
    pub markable: bool,
    /// Done because the player marked it.
    pub marked: bool,
    pub earns_stamp: bool,
    /// An optional step that can be current; marking it skips it.
    pub guided: bool,
    pub counter: Option<(u16, u16)>,
    pub npc: Option<u32>,
    pub text: String,
}

fn step(r: &mut Reader<'_>) -> Result<Step, Error> {
    let mut b = r.block(4)?;
    let state = match b.u8()? {
        0 => StepState::Todo,
        1 => StepState::Current,
        2 => StepState::Done,
        _ => StepState::Hidden,
    };
    let f = b.u8()?;
    let counter = if f & 1 != 0 {
        Some((b.u16()?, b.u16()?))
    } else {
        None
    };
    let npc = if f & 8 != 0 { Some(b.u32()?) } else { None };
    let text = b.str()?;
    if state == StepState::Hidden {
        // A hidden step reveals nothing, whatever its bytes say.
        return Ok(Step {
            state,
            optional: f & 2 != 0,
            ..Step::default()
        });
    }
    Ok(Step {
        state,
        optional: f & 2 != 0,
        manual: f & 4 != 0,
        markable: f & 16 != 0,
        marked: f & 32 != 0,
        earns_stamp: f & 64 != 0,
        guided: f & 128 != 0,
        counter,
        npc,
        text,
    })
}

/// Where the tracked quest's target is.
#[derive(Debug, Clone, PartialEq)]
pub struct Pin {
    /// 1 out of doors, 2 indoors, 3 out of reach.
    pub mode: u8,
    pub other_realm: bool,
    pub cell: u32,
    pub pos: [f32; 3],
    pub label: String,
    pub place: String,
}

fn pin(b: &mut Reader<'_>) -> Result<Pin, Error> {
    if b.left() < 24 {
        return Err(Error::Entry);
    }
    let mode = b.u8()?;
    if !(1..=3).contains(&mode) {
        return Err(Error::Entry);
    }
    let flags = b.u8()?;
    let cell = b.u32()?;
    let pos = [b.f32()?, b.f32()?, b.f32()?];
    let _realm = b.u16()?;
    Ok(Pin {
        mode,
        other_realm: flags & 4 != 0,
        cell,
        pos,
        label: b.str()?,
        place: b.str()?,
    })
}

/// The steps of a quest the tracked one wraps, shown under one of its steps.
#[derive(Debug, Clone, PartialEq)]
pub struct SubSteps {
    pub parent: u8,
    pub current: Option<u8>,
    pub title: String,
    pub steps: Vec<Step>,
    /// They are the parts of one step, done in any order.
    pub any_order: bool,
    /// The open ones the server can show the way to, a bit each.
    places: u32,
}

impl SubSteps {
    /// Whether the way to part `j` can be shown.
    #[must_use]
    pub fn has_place(&self, j: usize) -> bool {
        let open = self
            .steps
            .get(j)
            .is_some_and(|s| matches!(s.state, StepState::Todo | StepState::Current));
        self.any_order && open && j < 32 && (self.places >> j) & 1 != 0
    }
}

fn sub_steps(b: &mut Reader<'_>, version: u32, parents: usize) -> Result<SubSteps, Error> {
    let parent = b.u8()?;
    let current = b.u8()?;
    let n = b.u8()?;
    let flags = b.u8()?;
    let _id = b.str()?;
    let title = b.str()?;
    if usize::from(parent) >= parents || n == 0 || n > 32 || (current != 0xFF && current >= n) {
        return Err(Error::Entry);
    }
    let steps = (0..n).map(|_| step(b)).collect::<Result<_, _>>()?;
    let places = if version >= PARTS { b.u32()? } else { 0 };
    Ok(SubSteps {
        parent,
        current: (current != 0xFF).then_some(current),
        title,
        steps,
        any_order: version >= PARTS && flags & 1 != 0,
        places,
    })
}

/// The tracked quest.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tracked {
    pub has_quest: bool,
    pub exclusive: bool,
    pub complete: bool,
    pub cooldown: bool,
    pub attributed: bool,
    pub guide_missing: bool,
    /// Finished by hand: the player may say it is done.
    pub manual_finish: bool,
    pub season_closed: bool,
    pub tier: u8,
    pub current_step: Option<u8>,
    /// When it can be done again, on the server's clock; 0 for none.
    pub available_at: u32,
    pub id: String,
    pub title: String,
    pub wiki: String,
    pub attribution: String,
    pub levels: (u16, u16),
    pub kind: Kind,
    pub rewards: Vec<String>,
    pub steps: Vec<Step>,
    pub pin: Option<Pin>,
    pub subs: Option<SubSteps>,
}

impl Tracked {
    /// The step the player is on and the part of it, where it has parts.
    #[must_use]
    pub fn at(&self) -> (Option<usize>, Option<u8>) {
        (self.current(), self.subs.as_ref().and_then(|s| s.current))
    }

    /// The step the player is on.
    #[must_use]
    pub fn current(&self) -> Option<usize> {
        if let Some(i) = self
            .steps
            .iter()
            .position(|s| s.state == StepState::Current)
        {
            return Some(i);
        }
        if self.complete {
            return None;
        }
        let at = self.current_step.map(usize::from);
        at.filter(|i| {
            self.steps
                .get(*i)
                .is_some_and(|s| s.state == StepState::Todo)
        })
        .or_else(|| self.steps.iter().position(|s| s.state == StepState::Todo))
    }
}

/// The levels, the kind and at most four reward lines a quest's block ends in.
#[allow(clippy::type_complexity)]
fn quest_tail(q: &mut Reader<'_>) -> Result<((u16, u16), Kind, Vec<String>), Error> {
    let levels = (q.u16()?, q.u16()?);
    let kind = Kind::of(q.u8()?);
    let _status = q.u8()?;
    let _flags = q.u8()?;
    let n = q.u8()?;
    let mut rewards = (0..n).map(|_| q.str()).collect::<Result<Vec<_>, _>>()?;
    rewards.truncate(4);
    Ok((levels, kind, rewards))
}

/// The quest a Random picked, for the player to accept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    pub exclusive: bool,
    /// It needs a fellowship.
    pub group: bool,
    /// Accepted, it joins the kill tasks and the tracked quest stays.
    pub kill_task: bool,
    /// The same offer again, its rewards now known.
    pub update: bool,
    /// The recommended levels; 0 for none.
    pub recommended: (u16, u16),
    pub id: String,
    pub title: String,
    pub levels: (u16, u16),
    pub kind: Kind,
    pub rewards: Vec<String>,
}

fn offer(r: &mut Reader<'_>) -> Result<Offer, Error> {
    let mut b = r.block(0)?;
    let f = b.u8()?;
    let mut o = Offer {
        exclusive: f & 1 != 0,
        group: f & 2 != 0,
        kill_task: f & 4 != 0,
        update: f & 8 != 0,
        recommended: (b.u16()?, b.u16()?),
        id: b.short(ID_BYTES)?,
        title: b.short(64)?,
        ..Offer::default()
    };
    (o.levels, o.kind, o.rewards) = quest_tail(&mut b)?;
    Ok(o)
}

fn tracker(r: &mut Reader<'_>, version: u32, count: usize) -> Result<Tracked, Error> {
    let mut q = r.block(16)?;
    let f = q.u8()?;
    let mut t = Tracked {
        has_quest: f & 1 != 0,
        exclusive: f & 2 != 0,
        complete: f & 4 != 0,
        cooldown: f & 8 != 0,
        attributed: f & 16 != 0,
        guide_missing: f & 32 != 0,
        manual_finish: f & 64 != 0,
        season_closed: version >= 5 && f & 128 != 0,
        tier: q.u8()?,
        ..Tracked::default()
    };
    t.current_step = Some(q.u8()?).filter(|s| *s != 0xFF);
    let _ = q.u8()?;
    t.available_at = q.u32()?;
    t.id = q.str()?;
    t.title = q.str()?;
    t.wiki = q.str()?;
    t.attribution = q.str()?;
    if version >= 2 {
        (t.levels, t.kind, t.rewards) = quest_tail(&mut q)?;
    }
    t.steps = (0..count).map(|_| step(r)).collect::<Result<_, _>>()?;
    // The pin and the sub-steps only cost themselves when broken inside.
    let mut p = r.block(0)?;
    t.pin = if p.left() == 0 {
        None
    } else {
        pin(&mut p).ok()
    };
    if version >= 6 && r.left() >= 2 {
        let mut s = r.block(0)?;
        t.subs = if s.left() == 0 {
            None
        } else {
            sub_steps(&mut s, version, t.steps.len()).ok()
        };
    }
    Ok(t)
}

/// One quest of the quest log.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogEntry {
    pub tracked: bool,
    pub started: bool,
    pub complete: bool,
    pub cooldown: bool,
    pub exclusive: bool,
    pub eligible: bool,
    pub tier: u8,
    pub levels: (u16, u16),
    pub available_at: u32,
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub max_solves: bool,
}

/// A page of the quest log.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Log {
    pub page: u16,
    pub pages: u16,
    pub entries: Vec<LogEntry>,
}

fn log(r: &mut Reader<'_>, version: u32, count: usize) -> Result<Log, Error> {
    let page = r.u16()?;
    let pages = r.u16()?;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let mut e = r.block(14)?;
        let f = e.u8()?;
        let mut l = LogEntry {
            tracked: f & 1 != 0,
            started: f & 2 != 0,
            complete: f & 4 != 0,
            cooldown: f & 8 != 0,
            exclusive: f & 16 != 0,
            eligible: f & 32 != 0,
            tier: e.u8()?,
            levels: (e.u16()?, e.u16()?),
            available_at: e.u32()?,
            id: e.str()?,
            title: e.str()?,
            ..LogEntry::default()
        };
        if version >= 2 && e.left() >= 2 {
            l.kind = Kind::of(e.u8()?);
            l.max_solves = e.u8()? & 1 != 0;
        }
        entries.push(l);
    }
    Ok(Log {
        page,
        pages,
        entries,
    })
}

/// A quest the character just began.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Started {
    pub id: String,
    pub title: String,
    pub level: u16,
    pub kind: Kind,
}

/// One rung of the quest stamp ladder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StampRow {
    pub threshold: u32,
    pub reached: bool,
    pub gem: bool,
    pub gem_claimed: bool,
    /// It gives a reward crate, or a Drift Pack; neither is sent while DreamWeave takes no claims.
    pub crate_due: bool,
    pub crate_claimed: bool,
    pub pack_due: bool,
    pub pack_claimed: bool,
    pub label: String,
}

impl StampRow {
    /// A rung as sent: its flags, and its label with the crate and pack it leaves out.
    fn read(threshold: u32, f: u8, mut label: String) -> Self {
        let tier = ["", "Low", "Medium", "High"][usize::from((f >> 3) & 3)];
        let mut add = |due: bool, word: &str, name: String| {
            if due && !label.to_ascii_lowercase().contains(word) {
                if !label.trim().is_empty() {
                    label.push_str(", ");
                }
                label.push_str(&name);
            }
        };
        add(
            !tier.is_empty(),
            "crate",
            format!("{tier} Quest Reward Crate"),
        );
        add(f & 0x40 != 0, "drift pack", "Drift Pack".to_owned());
        Self {
            threshold,
            reached: f & 1 != 0,
            gem: f & 2 != 0,
            gem_claimed: f & 4 != 0,
            crate_due: !tier.is_empty(),
            crate_claimed: f & 0x20 != 0,
            pack_due: f & 0x40 != 0,
            pack_claimed: f & 0x80 != 0,
            label,
        }
    }
}

/// The quest stamps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stamps {
    pub own: u32,
    pub account: u32,
    pub high_water: u32,
    pub enabled: bool,
    pub rows: Vec<StampRow>,
}

/// A quest stamp DreamWeave says was just earned:
/// `You've earned a quest stamp: <flag>. (Account total: <n>)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earned {
    /// The quest flag that earned it, as the server names it (`BreathingDoorCaptainKill`).
    pub flag: String,
    pub account: u32,
    /// The account had no stamp for this flag before. Otherwise only the character's count rose.
    pub new_to_account: bool,
}

const EARNED: &str = "You've earned a quest stamp: ";
const EARNED_TOTAL: &str = " (Account total: ";
const EARNED_ALT: &str = ". Another character on your account already claimed this quest, so the account total is unchanged.";

/// The stamp `text` says was earned, when it is DreamWeave's line for one.
#[must_use]
pub fn earned_line(text: &str) -> Option<Earned> {
    let rest = text.trim().strip_prefix(EARNED)?;
    let (head, total) = rest.rsplit_once(EARNED_TOTAL)?;
    let account = total.strip_suffix(')')?.replace(',', "").parse().ok()?;
    let (flag, new_to_account) = match head.strip_suffix(EARNED_ALT) {
        Some(flag) => (flag, false),
        None => (head.strip_suffix('.')?, true),
    };
    (!flag.is_empty()).then(|| Earned {
        flag: flag.to_owned(),
        account,
        new_to_account,
    })
}

/// A quest flag in words: `BreathingDoorCaptainKill` is `Breathing Door Captain Kill`,
/// `OlthoiHunting2` is `Olthoi Hunting 2`, and `Mite_Maze` is `Mite Maze`.
#[must_use]
pub fn flag_words(flag: &str) -> String {
    let mut out = String::new();
    let mut last: Option<char> = None;
    for c in flag.chars() {
        if c == '_' || c == ' ' {
            last = None;
            continue;
        }
        let gap = last.is_some_and(|l| {
            (l.is_lowercase() && c.is_uppercase())
                || (l.is_alphabetic() && c.is_ascii_digit())
                || (l.is_ascii_digit() && c.is_alphabetic())
        });
        if (gap || last.is_none()) && !out.is_empty() {
            out.push(' ');
        }
        out.push(c);
        last = Some(c);
    }
    out
}

/// Letters and digits only, lowercase: how a quest's id or title is matched to a flag.
fn bare(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

impl Catalog {
    /// The quest of the catalog whose id or title starts `flag`, and the rest of the flag: the
    /// step it names (`BreathingDoorCaptainKill` is The Breathing Door's `CaptainKill`). The
    /// longest match wins, and one under six letters is no match.
    #[must_use]
    pub fn quest_of_flag<'a>(&'a self, flag: &'a str) -> Option<(&'a CatalogEntry, &'a str)> {
        let want = bare(flag);
        let (entry, len) = self
            .entries
            .iter()
            .flat_map(|e| {
                let title = e.title.strip_prefix("The ").unwrap_or(&e.title);
                [bare(&e.id), bare(&e.title), bare(title)].map(|k| (e, k))
            })
            .filter(|(_, k)| k.len() >= 6 && want.starts_with(k.as_str()))
            .max_by_key(|(_, k)| k.len())
            .map(|(e, k)| (e, k.len()))?;
        // The rest begins after as many letters and digits of the flag as matched.
        let mut seen = 0;
        let at = flag
            .char_indices()
            .find(|(_, c)| {
                if c.is_ascii_alphanumeric() {
                    seen += 1;
                }
                seen > len
            })
            .map_or(flag.len(), |(i, _)| i);
        Some((entry, &flag[at..]))
    }
}

/// DreamWeave's earned-stamp line told plainly: the quest by its catalog title where one starts
/// the flag, else the flag in words, and the account's count.
#[must_use]
pub fn earned_told(e: &Earned, catalog: &Catalog) -> String {
    let what = match catalog.quest_of_flag(&e.flag) {
        Some((q, rest)) if !rest.is_empty() => format!("{} ({})", q.title, flag_words(rest)),
        Some((q, _)) => q.title.clone(),
        None => flag_words(&e.flag),
    };
    let count = super::abilities::num(u64::from(e.account));
    let stamps = if e.account == 1 { "stamp" } else { "stamps" };
    if e.new_to_account {
        format!("You earned a quest stamp for {what}. Your account has {count} {stamps}.")
    } else {
        format!(
            "You earned a quest stamp for {what}. Another character on your account has it \
             already, so your account has {count} {stamps}."
        )
    }
}

/// Portal gems, crates and Drift Packs counted, in words; `None` for none.
fn reward_words([gems, crates, packs]: [usize; 3]) -> Option<String> {
    let parts: Vec<String> = [
        (gems, "portal gem"),
        (crates, "crate"),
        (packs, "Drift Pack"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, name)| format!("{n} {name}{}", if n == 1 { "" } else { "s" }))
    .collect();
    let (last, rest) = parts.split_last()?;
    Some(if rest.is_empty() {
        last.clone()
    } else {
        format!("{} and {last}", rest.join(", "))
    })
}

impl Stamps {
    /// A stamp just earned: the character's count rises by one, the account's is the line's,
    /// and the rungs the account's best has reached are marked.
    pub fn earned(&mut self, e: &Earned) {
        self.own = self.own.saturating_add(1);
        self.account = e.account;
        self.high_water = self.high_water.max(e.account);
        for row in &mut self.rows {
            if row.threshold <= self.high_water {
                row.reached = true;
            }
        }
    }

    /// The next rung not reached.
    #[must_use]
    pub fn next(&self) -> Option<&StampRow> {
        self.rows.iter().find(|r| !r.reached)
    }

    /// Whether `row`'s portal gem can be claimed: by the stamps the account has now, where the
    /// other rewards go by its best.
    #[must_use]
    pub fn gem_waits(&self, row: &StampRow) -> bool {
        row.gem && !row.gem_claimed && row.threshold <= self.account
    }

    /// Portal gems, crates and Drift Packs earned and not yet claimed.
    #[must_use]
    pub fn waiting(&self) -> [usize; 3] {
        self.waiting_past(0)
    }

    /// [`Self::waiting`] on the rungs past `best` alone.
    fn waiting_past(&self, best: u32) -> [usize; 3] {
        let past = |r: &&StampRow| self.enabled && r.threshold > best;
        let count =
            |f: &dyn Fn(&StampRow) -> bool| self.rows.iter().filter(past).filter(|r| f(r)).count();
        [
            count(&|r| self.gem_waits(r)),
            count(&|r| r.crate_due && r.reached && !r.crate_claimed),
            count(&|r| r.pack_due && r.reached && !r.pack_claimed),
        ]
    }

    /// What waits on the rungs reached since the count was `best`, in words; `None` with no count
    /// before, as at sign-in.
    #[must_use]
    pub fn newly_waiting(&self, best: Option<u32>) -> Option<String> {
        reward_words(self.waiting_past(best?))
    }

    /// [`Self::waiting`] in words: "2 portal gems, 1 crate and 1 Drift Pack".
    #[must_use]
    pub fn waiting_words(&self) -> Option<String> {
        reward_words(self.waiting())
    }

    /// How far from the last rung reached to the next one the account's best has come, 0 to 1,
    /// and the stamps still to go.
    #[must_use]
    pub fn progress(&self) -> Option<(f32, u32)> {
        let i = self.rows.iter().position(|r| !r.reached)?;
        let to = self.rows[i].threshold;
        let from = if i == 0 {
            0
        } else {
            self.rows[i - 1].threshold
        };
        #[allow(clippy::cast_precision_loss)]
        let fill =
            (self.high_water.saturating_sub(from)) as f32 / (to.saturating_sub(from)).max(1) as f32;
        Some((fill.clamp(0.0, 1.0), to.saturating_sub(self.high_water)))
    }

    /// The bonuses that add up along the ladder: name, unit, the amount received so far and the
    /// amount at the top, in the order the ladder first names them.
    #[must_use]
    pub fn totals(&self) -> Vec<(String, &'static str, f64, f64)> {
        let mut out: Vec<(String, &'static str, f64, f64)> = Vec::new();
        for row in &self.rows {
            for r in rewards(&row.label) {
                let Reward::Bonus { name, amount, unit } = r else {
                    continue;
                };
                let at = if let Some(i) = out.iter().position(|t| t.0 == name && t.1 == unit) {
                    i
                } else {
                    out.push((name, unit, 0.0, 0.0));
                    out.len() - 1
                };
                out[at].3 += amount;
                if row.reached {
                    out[at].2 += amount;
                }
            }
        }
        out
    }
}

/// One reward of a rung.
#[derive(Debug, Clone, PartialEq)]
pub enum Reward {
    /// A bonus that adds up along the ladder ("Market +5", "Buff +5%"): name, amount and unit.
    Bonus {
        name: String,
        amount: f64,
        unit: &'static str,
    },
    /// A portal gem, to the place named.
    Gem(String),
    /// Anything else: a crate, a pack, a title.
    Item(String),
}

/// A rung's rewards, from its label's comma-separated parts.
#[must_use]
pub fn rewards(label: &str) -> Vec<Reward> {
    label
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|part| {
            if let Some(place) = part.strip_prefix("Portal gem:") {
                return Reward::Gem(place.trim().to_owned());
            }
            if let Some((name, n)) = part.rsplit_once('+') {
                let (n, unit) = n.strip_suffix('%').map_or((n, ""), |n| (n, "%"));
                if let (false, Ok(amount)) = (name.trim().is_empty(), n.trim().parse::<f64>()) {
                    return Reward::Bonus {
                        name: name.trim().to_owned(),
                        amount,
                        unit,
                    };
                }
            }
            Reward::Item(part.to_owned())
        })
        .collect()
}

/// What the server says beside a catalog quest's reward lines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RewardNote {
    #[default]
    Listed,
    /// They hold by chance, differ from player to player, or are not all of it.
    Some {
        chance: bool,
        varies: bool,
        partial: bool,
    },
    /// The server is still working them out.
    Pending,
    Unlisted,
}

/// A quest of the catalog: every quest DreamWeave has a guide for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogEntry {
    pub exclusive: bool,
    pub tier: u8,
    /// Lowest, recommended and highest level.
    pub levels: (u16, u16, u16),
    /// The top of the recommended levels; 0 for none.
    pub recommended_to: u16,
    pub id: String,
    pub title: String,
    pub giver: String,
    /// The weenie class of who gives it; 0 for none.
    pub giver_wcid: u32,
    pub rewards: Vec<String>,
    pub reward_note: RewardNote,
    /// The kinds of reward it has, a bit each ([`super::quest_find::reward_types`]).
    pub categories: u32,
    pub requires: Vec<String>,
    /// Seasonal, with its window when it has one.
    pub season: Option<Option<(u32, u32)>>,
}

fn catalog_entry(e: &mut Reader<'_>, version: u32) -> Result<CatalogEntry, Error> {
    let f = e.u8()?;
    let mut c = CatalogEntry {
        exclusive: f & 1 != 0,
        tier: e.u8()?,
        levels: (e.u16()?, e.u16()?, e.u16()?),
        ..CatalogEntry::default()
    };
    c.giver_wcid = e.u32()?;
    c.id = e.str()?;
    c.title = e.str()?;
    c.giver = e.str()?;
    let status = e.u8()?;
    let f = e.u8()?;
    c.reward_note = match status {
        0 => RewardNote::Pending,
        1 if f & 7 == 0 => RewardNote::Listed,
        1 => RewardNote::Some {
            chance: f & 1 != 0,
            varies: f & 2 != 0,
            partial: f & 4 != 0,
        },
        _ => RewardNote::Unlisted,
    };
    c.categories = e.u32()?;
    let n = e.u8()?;
    for _ in 0..n {
        let line = e.str()?;
        if c.rewards.len() < 4 {
            c.rewards.push(line);
        }
    }
    if version >= 4 {
        let n = e.u8()?;
        if n > 4 {
            return Err(Error::Entry);
        }
        for _ in 0..n {
            let id = e.str()?;
            if id.len() > ID_BYTES {
                return Err(Error::Entry);
            }
            c.requires.push(id);
        }
    }
    if version >= 5 {
        let season = e.u8()?;
        c.season = match season {
            1 => Some(None),
            2 => Some(Some((e.u32()?, e.u32()?))),
            _ => None,
        };
        // Added with version 9, where the kind of season before it is one known here.
        if season <= 2 && e.left() >= 2 {
            c.recommended_to = e.u16()?;
        }
    }
    Ok(c)
}

impl CatalogEntry {
    /// The experience its rewards name: the largest amount on a line about experience
    /// ("2,400,000,000 experience", "1.5M XP"), with a share of a level worth what it pays across
    /// `span` ([`LevelShare::worth`]); 0 when none says, or for a share without a span.
    #[must_use]
    pub fn experience(&self, span: Option<u64>) -> u64 {
        self.rewards
            .iter()
            .flat_map(|l| match LevelShare::parse(l) {
                Some(s) => vec![span.map_or(0, |n| s.worth(n))],
                None if is_experience(l) => amounts(l),
                None => Vec::new(),
            })
            .max()
            .unwrap_or(0)
    }
}

fn is_experience(line: &str) -> bool {
    let l = line.to_lowercase();
    l.contains("experience") || l.split(|c: char| !c.is_alphanumeric()).any(|w| w == "xp")
}

/// A reward of a share of a level's experience ("10% of a level's XP", "100% of your level's
/// experience (max 5,000,000 XP)"), which DreamWeave pays as ACE's `AwardLevelProportionalXP`:
/// the share of the span from the character's level to the next, rounded, held to the cap and
/// raised to the floor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelShare {
    /// 0.1 for 10%.
    pub fraction: f64,
    /// The most it pays; 0 for no cap.
    pub cap: u64,
    /// The least it pays; 0 for no floor.
    pub floor: u64,
}

impl LevelShare {
    /// The share a reward line names: a percentage followed by words about a level, with a cap or
    /// floor named after it ("max", "up to", "at least"). A bonus ("+10% XP") is not a share.
    #[must_use]
    pub fn parse(line: &str) -> Option<Self> {
        let l = line.to_lowercase();
        let b = l.as_bytes();
        for (at, _) in l.match_indices('%') {
            let head = l[..at].trim_end();
            let start = head
                .trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ',')
                .len();
            let digits = head[start..].trim_matches(',').replace(',', "");
            let Ok(percent) = digits.parse::<f64>() else {
                continue;
            };
            if start > 0 && b[start - 1] == b'+' {
                continue;
            }
            let rest = &l[at + 1..];
            let end = rest.find([',', ';', '(', ')']).unwrap_or(rest.len());
            let phrase = rest[..end].trim_start();
            let words: Vec<&str> = phrase
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .collect();
            let about_level = matches!(words.first(), Some(&"of" | &"level"))
                && words
                    .iter()
                    .take(8)
                    .any(|w| *w == "level" || *w == "levels");
            if !about_level || !percent.is_finite() || percent <= 0.0 {
                continue;
            }
            let after = &rest[end..];
            let named = |keys: &[&str]| {
                keys.iter()
                    .filter_map(|k| word_at(after, k).map(|i| i + k.len()))
                    .min()
                    .and_then(|i| amounts(&after[i..]).first().copied())
                    .unwrap_or(0)
            };
            return Some(Self {
                fraction: percent / 100.0,
                cap: named(&[
                    "max",
                    "maximum",
                    "up to",
                    "capped at",
                    "at most",
                    "no more than",
                ]),
                floor: named(&["min", "minimum", "at least", "no less than"]),
            });
        }
        None
    }

    /// What it pays a character whose level spans `span` experience to the next: rounded half to
    /// even as the server's `Math.Round`, then held to the cap and raised to the floor. A span of 0
    /// is the chart's top, where the server adds no more experience.
    #[must_use]
    pub fn worth(self, span: u64) -> u64 {
        if span == 0 {
            return 0;
        }
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        #[allow(clippy::cast_sign_loss)]
        // LINT-OK: the server multiplies in double too; the cast saturates.
        let mut v = (span as f64 * self.fraction).round_ties_even() as u64;
        if self.cap > 0 {
            v = v.min(self.cap);
        }
        if self.floor > 0 {
            v = v.max(self.floor);
        }
        v
    }
}

/// The experience between the character's level and the next, as the server reckons a share of a
/// level: `next` is the level's span (DreamWeave's own chart past 275), and at the chart's top
/// (`capped`) the server pays nothing more.
#[must_use]
pub fn level_span(next: Option<u64>, capped: bool) -> Option<u64> {
    if capped {
        Some(0)
    } else {
        next
    }
}

/// A reward line as shown: a share of a level gets what it pays this character now after it,
/// "10% of a level (1,234,567 XP now)".
#[must_use]
pub fn reward_text(line: &str, span: Option<u64>) -> String {
    match (LevelShare::parse(line), span) {
        (Some(s), Some(n)) => format!("{line} ({} XP now)", crate::ui::hud::grouped(s.worth(n))),
        _ => line.to_owned(),
    }
}

/// Where `key` starts in `text` as a whole word.
fn word_at(text: &str, key: &str) -> Option<usize> {
    text.match_indices(key).map(|(i, _)| i).find(|&i| {
        let before = text[..i].chars().next_back();
        let after = text[i + key.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// The amounts written in `line`: "2,400,000,000", "1.5M", "250k". A percentage is not one.
fn amounts(line: &str) -> Vec<u64> {
    let mut found = Vec::new();
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b',' || b[i] == b'.') {
            i += 1;
        }
        let digits = line[start..i].trim_end_matches(['.', ',']).replace(',', "");
        let Ok(v) = digits.parse::<f64>() else {
            continue;
        };
        if line[i..].trim_start().starts_with('%') {
            continue;
        }
        let scale = match b.get(i).map(u8::to_ascii_lowercase) {
            Some(b'k') => 1e3,
            Some(b'm') => 1e6,
            Some(b'b') => 1e9,
            Some(b't') => 1e12,
            _ => 1.0,
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: an amount for ordering, clamped to u64.
        found.push((v * scale).min(1.8e19) as u64);
    }
    found
}

/// The character's standing in one catalog quest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Status {
    pub tracked: bool,
    pub started: bool,
    pub complete: bool,
    pub cooldown: bool,
    pub eligible: bool,
    pub max_solves: bool,
    pub locked: bool,
    pub out_of_season: bool,
    pub kind: Kind,
    /// 0 in progress, 1 not started, 2 repeatable, 3 complete.
    pub group: u8,
    pub available_at: u32,
    /// When it was last completed, on the server's clock; 0 when never or not known.
    pub completed_at: u32,
}

/// What a catalog quest pays this character, each at most that much where its `up_to` says so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Amounts {
    pub xp: u64,
    pub luminance: u32,
    /// The pyreals its trade notes are worth.
    pub notes: u32,
    pub stamps: u8,
    /// Of the experience, the luminance and the notes.
    pub up_to: [bool; 3],
}

impl Status {
    /// The medallion that stands for it over a quest giver, and whether it is dim: there is
    /// nothing to do in it now.
    #[must_use]
    pub const fn medallion(&self) -> (QuestMark, bool) {
        let done = self.complete || self.group == 3;
        if self.tracked || (self.started && !done) {
            (QuestMark::InProgress, false)
        } else if done {
            (QuestMark::TurnIn, true)
        } else {
            let shut = self.out_of_season || self.locked || !self.eligible || self.cooldown;
            (QuestMark::Available, shut)
        }
    }
}

/// One message of the tracker's feed.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Tracker(Box<Tracked>),
    Log(Log),
    Disabled,
    Started(Started),
    Stamps(Stamps),
    CatalogState {
        hash: [u8; 8],
        count: u16,
    },
    CatalogChunk {
        hash: [u8; 8],
        index: u16,
        chunks: u16,
        total: u16,
        /// Each entry's bytes as sent, its length first, and the entry read.
        entries: Vec<(Vec<u8>, CatalogEntry)>,
    },
    Status {
        hash: [u8; 8],
        first: u16,
        total: u16,
        records: Vec<Status>,
    },
    KillTasks(kill_tasks::Rows),
    Offer(Offer),
    Amounts {
        hash: [u8; 8],
        first: u16,
        total: u16,
        records: Vec<Amounts>,
    },
}

/// A `0x4457000D` body: its version, the server's time and what it says.
///
/// # Errors
/// Why it was dropped.
pub fn decode(body: &[u8]) -> Result<(u32, u32, Update), Error> {
    let mut r = Reader::new(body);
    if body.len() >= 4 {
        let v = u32::from_le_bytes([body[0], body[1], body[2], body[3]]);
        if !(1..=VERSION).contains(&v) {
            return Err(Error::Version);
        }
    }
    if body.len() < 12 {
        return Err(Error::TooShort);
    }
    let version = r.u32()?;
    let kind = r.u8()?;
    let _ = r.u8()?;
    let count = usize::from(r.u16()?);
    let now = r.u32()?;
    let needs = match kind {
        0..=2 => 1,
        3 | 4 => 2,
        5..=7 => 3,
        8 => 8,
        9 => OFFERS,
        10 => AMOUNTS,
        _ => return Err(Error::Kind),
    };
    if version < needs {
        return Err(Error::Kind);
    }
    let cap = match kind {
        0 => 32,
        1 => 256,
        4 => 64,
        8 => kill_tasks::MAX_ROWS,
        9 => 1,
        _ => usize::MAX,
    };
    if count > cap {
        return Err(Error::Count);
    }
    let update = match kind {
        0 => Update::Tracker(Box::new(tracker(&mut r, version, count)?)),
        1 => Update::Log(log(&mut r, version, count)?),
        2 => Update::Disabled,
        3 => {
            let mut b = r.block(0)?;
            Update::Started(Started {
                id: b.str()?,
                title: b.str()?,
                level: b.u16()?,
                kind: Kind::of(b.u8()?),
            })
        }
        4 => {
            let (own, account, high_water) = (r.u32()?, r.u32()?, r.u32()?);
            let enabled = r.u8()? & 1 != 0;
            let mut rows = Vec::with_capacity(count);
            for _ in 0..count {
                let mut b = r.block(5)?;
                let threshold = b.u32()?;
                let f = b.u8()?;
                rows.push(StampRow::read(threshold, f, b.str()?));
            }
            Update::Stamps(Stamps {
                own,
                account,
                high_water,
                enabled,
                rows,
            })
        }
        5 => Update::CatalogState {
            hash: r.hash()?,
            count: r.u16()?,
        },
        6 => {
            let hash = r.hash()?;
            let (index, chunks, total) = (r.u16()?, r.u16()?, r.u16()?);
            if chunks == 0 || index >= chunks {
                return Err(Error::Entry);
            }
            let mut entries = Vec::with_capacity(count);
            for _ in 0..count {
                let start = r.at;
                let mut e = r.block(25)?;
                let entry = catalog_entry(&mut e, version)?;
                entries.push((r.b[start..r.at].to_vec(), entry));
            }
            Update::CatalogChunk {
                hash,
                index,
                chunks,
                total,
                entries,
            }
        }
        8 => Update::KillTasks(kill_tasks::read(&mut r, count)?),
        9 => Update::Offer(offer(&mut r)?),
        10 => {
            let hash = r.hash()?;
            let (first, total) = (r.u16()?, r.u16()?);
            let len = usize::from(r.u8()?);
            if len < 18 {
                return Err(Error::Entry);
            }
            let mut records = Vec::with_capacity(count);
            for _ in 0..count {
                let mut s = Reader::new(r.bytes(len)?);
                let f = s.u8()?;
                records.push(Amounts {
                    stamps: s.u8()?,
                    xp: u64::from(s.u32()?) | u64::from(s.u32()?) << 32,
                    luminance: s.u32()?,
                    notes: s.u32()?,
                    up_to: [f & 1 != 0, f & 2 != 0, f & 4 != 0],
                });
            }
            Update::Amounts {
                hash,
                first,
                total,
                records,
            }
        }
        _ => {
            let hash = r.hash()?;
            let (first, total) = (r.u16()?, r.u16()?);
            let len = usize::from(r.u8()?);
            if len < 6 {
                return Err(Error::Entry);
            }
            let mut records = Vec::with_capacity(count);
            for _ in 0..count {
                let mut s = Reader::new(r.bytes(len)?);
                let f = s.u8()?;
                let g = s.u8()?;
                records.push(Status {
                    tracked: f & 1 != 0,
                    started: f & 2 != 0,
                    complete: f & 4 != 0,
                    cooldown: f & 8 != 0,
                    eligible: f & 16 != 0,
                    max_solves: f & 32 != 0,
                    locked: version >= 4 && f & 64 != 0,
                    out_of_season: version >= 5 && f & 128 != 0,
                    kind: Kind::of(g & 3),
                    group: (g >> 2) & 3,
                    available_at: s.u32()?,
                    completed_at: if version >= AMOUNTS && len >= 10 {
                        s.u32()?
                    } else {
                        0
                    },
                });
            }
            Update::Status {
                hash,
                first,
                total,
                records,
            }
        }
    };
    Ok((version, now, update))
}

/// The catalog's hash: the first eight bytes of SHA-256 over every entry as sent, the first byte
/// made 1 when all eight are 0.
#[must_use]
pub fn catalog_hash(entries: &[u8]) -> [u8; 8] {
    let digest = Sha256::digest(entries);
    let mut h = [0; 8];
    h.copy_from_slice(&digest[..8]);
    if h == [0; 8] {
        h[0] = 1;
    }
    h
}

/// A step of a route to the tracked quest.
#[derive(Debug, Clone, PartialEq)]
pub struct Leg {
    /// 0 walk, 1 portal, 2 talk, 3 recall, 4 portal gem.
    pub kind: u8,
    pub cell: u32,
    pub pos: [f32; 3],
    pub label: String,
}

/// What the route feed says.
#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Legs {
        current: u8,
        legs: Vec<Leg>,
    },
    /// 2 arrived, 3 target gone, 4 no route, 5 another realm, 6 not here, 7 no map.
    Cleared(u8),
    Disabled,
    Pending,
}

/// A `0x44570015` body: whether it is for the tracked quest (0) or a pin (its slot), and the
/// route; `None` for a broken one.
#[must_use]
pub fn decode_route(body: &[u8]) -> Option<(u8, Route)> {
    let mut r = Reader::new(body);
    if r.u32().ok()? != 1 || body.len() < 16 {
        return None;
    }
    let kind = r.u8().ok()?;
    let indicator = r.u8().ok()?;
    let count = r.u16().ok()?;
    let _now = r.u32().ok()?;
    let current = r.u8().ok()?;
    let reason = r.u8().ok()?;
    let _ = r.u16().ok()?;
    let route = match kind {
        0 => {
            if count > 16 {
                return None;
            }
            let mut legs = Vec::new();
            for _ in 0..count {
                let mut e = r.block(42).ok()?;
                let kind = e.u8().ok()?;
                let _flags = e.u8().ok()?;
                let cell = e.u32().ok()?;
                let pos = [e.f32().ok()?, e.f32().ok()?, e.f32().ok()?];
                e.bytes(22).ok()?;
                legs.push(Leg {
                    kind,
                    cell,
                    pos,
                    label: e.str().ok()?,
                });
            }
            Route::Legs { current, legs }
        }
        1 => Route::Cleared(reason),
        2 => Route::Disabled,
        3 => Route::Pending,
        _ => return None,
    };
    Some((indicator, route))
}

/// A message: its opcode, then its body.
pub(super) fn message(opcode: u32, body: &[u8]) -> Vec<u8> {
    let mut m = opcode.to_le_bytes().to_vec();
    m.extend_from_slice(body);
    m
}

/// The tracker's subscription, at [`VERSION`].
#[must_use]
pub fn subscribe() -> Vec<u8> {
    let mut b = VERSION.to_le_bytes().to_vec();
    b.extend(0u32.to_le_bytes());
    message(SUBSCRIBE, &b)
}

/// The route feed's subscription (`op` 0), and its start (1) and stop (2) for the tracked quest
/// (`to` 0) or the pin `to`.
#[must_use]
pub fn nav(op: u8, to: u8) -> Vec<u8> {
    nav_numbered(op, to, 0)
}

/// [`nav`] with the ask's number, which the server's answer carries back.
#[must_use]
pub fn nav_numbered(op: u8, to: u8, number: u16) -> Vec<u8> {
    let mut b = 1u32.to_le_bytes().to_vec();
    b.extend([op, to]);
    b.extend(number.to_le_bytes());
    message(NAV_REQUEST, &b)
}

/// The ask for the way to a kill task's NPC, by the task's id.
#[must_use]
pub fn nav_guide(id: &str, number: u16) -> Vec<u8> {
    let mut m = nav_numbered(3, kill_tasks::WAY, number);
    m.extend(u16::try_from(id.len()).unwrap_or(0).to_le_bytes());
    m.extend(id.as_bytes());
    m
}

/// The number of the ask a `0x44570015` body answers, 0 when it carries none.
#[must_use]
pub fn route_number(body: &[u8]) -> u16 {
    body.get(14..16)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u16::from_le_bytes)
}

/// Why the server sent no way, in words; empty for a way the player stopped.
#[must_use]
pub const fn reason_words(why: u8) -> &'static str {
    match why {
        2 => "You have arrived.",
        3 => "The place it led to is gone.",
        4 => "DreamWeave found no way there.",
        5 => "It is in another realm.",
        6 => "It cannot be reached from here.",
        7 => "DreamWeave could not work out the way.",
        8 => "Directions are turned off on DreamWeave.",
        9 | 10 => "DreamWeave was not ready to give directions. Try again in a moment.",
        _ => "",
    }
}

/// Whether a reason means the same ask will be answered a moment later.
#[must_use]
pub const fn asks_again(why: u8) -> bool {
    matches!(why, 9 | 10)
}

/// How long after the server put an ask off it is sent again, and how often in a row.
pub const PUT_OFF_SECONDS: f64 = 2.0;
pub const PUT_OFF_TRIES: u8 = 10;
/// How long after a landing the way is asked for from the new place.
pub const LANDED_SECONDS: f64 = 1.0;
/// How long the server is waited for after a part is chosen.
pub const CHOOSE_SECONDS: f64 = 5.0;

/// The most ways there are: the quest's, five pins' and a kill task's.
const WAYS: usize = kill_tasks::WAY as usize + 1;

/// The asks behind the ways shown, the quest's (0), each pin's (1 to 5) and a kill task's
/// ([`kill_tasks::WAY`]). The server answers
/// an ask with one route and keeps nothing, so a way is asked for again when the character
/// lands somewhere new, when the quest's step changes, and when the server was not ready.
#[derive(Debug, Clone, Default)]
pub struct Watch {
    /// The number of the last ask.
    last: u16,
    /// The number of the newest ask for each way, 0 for none.
    newest: [u16; WAYS],
    /// When each way is to be asked for again.
    again: [Option<f64>; WAYS],
    /// How often in a row the server put each off.
    put_off: [u8; WAYS],
}

impl Watch {
    /// The message that asks for the way `to`, numbered anew.
    pub fn ask(&mut self, to: u8) -> Vec<u8> {
        let number = self.number(to);
        nav_numbered(1, to, number)
    }

    /// The message that asks for the way to kill task `id`'s NPC, numbered anew.
    pub fn ask_guide(&mut self, id: &str) -> Vec<u8> {
        let number = self.number(kill_tasks::WAY);
        nav_guide(id, number)
    }

    fn number(&mut self, to: u8) -> u16 {
        self.last = if self.last == u16::MAX {
            1
        } else {
            self.last + 1
        };
        let i = usize::from(to).min(WAYS - 1);
        self.newest[i] = self.last;
        self.again[i] = None;
        self.last
    }

    /// Whether an answer numbered `number` for `to` is to its newest ask. One with no number
    /// (a server that sends none) always is.
    #[must_use]
    pub fn newest(&self, to: u8, number: u16) -> bool {
        number == 0 || self.newest[usize::from(to).min(WAYS - 1)] == number
    }

    /// Ask for `to` again at `at`, or sooner if that was already set.
    pub fn later(&mut self, to: u8, at: f64) {
        let slot = &mut self.again[usize::from(to).min(WAYS - 1)];
        *slot = Some(slot.map_or(at, |was| was.min(at)));
    }

    /// The server put `to` off at `now`: whether it is asked again, which it is a few times.
    pub fn put_off(&mut self, to: u8, now: f64) -> bool {
        let i = usize::from(to).min(WAYS - 1);
        self.put_off[i] = self.put_off[i].saturating_add(1);
        let again = self.put_off[i] <= PUT_OFF_TRIES;
        if again {
            self.later(to, now + PUT_OFF_SECONDS);
        }
        again
    }

    /// A route or a final answer came for `to`.
    pub fn answered(&mut self, to: u8) {
        self.put_off[usize::from(to).min(WAYS - 1)] = 0;
    }

    /// The way `to` is no longer shown.
    pub fn stop(&mut self, to: u8) {
        let i = usize::from(to).min(WAYS - 1);
        (self.newest[i], self.again[i], self.put_off[i]) = (0, None, 0);
    }

    /// The ways to ask for again at `now`, each taken off the list.
    pub fn due(&mut self, now: f64) -> Vec<u8> {
        let mut due = Vec::new();
        for (to, at) in (0u8..).zip(self.again.iter_mut()) {
            if at.is_some_and(|t| now >= t) {
                *at = None;
                due.push(to);
            }
        }
        due
    }
}

/// A request: `op`, its `page`, a quest id cut to [`ID_BYTES`], and for the catalog and the
/// status the catalog hash held.
#[must_use]
pub fn request(op: u8, page: u16, id: &str, hash: Option<[u8; 8]>) -> Vec<u8> {
    let mut cut = id.len().min(ID_BYTES);
    while !id.is_char_boundary(cut) {
        cut -= 1;
    }
    let id = &id.as_bytes()[..cut];
    let mut b = 1u32.to_le_bytes().to_vec();
    b.extend([op, 0]);
    b.extend(page.to_le_bytes());
    b.extend(u16::try_from(id.len()).unwrap_or(0).to_le_bytes());
    b.extend(id);
    if matches!(op, op::CATALOG | op::STATUS | op::AMOUNTS) {
        b.extend(hash.unwrap_or([0; 8]));
    }
    message(REQUEST, &b)
}

/// The catalog as it comes in, and once whole and checked, its quests.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    /// The hash of the chunks coming in, and those come so far by index.
    hash: Option<[u8; 8]>,
    chunks: BTreeMap<u16, Vec<(Vec<u8>, CatalogEntry)>>,
    expect: (u16, u16),
    /// The checked catalog and its hash.
    pub held: Option<[u8; 8]>,
    pub entries: Vec<CatalogEntry>,
    /// The checked catalog's entries as sent, and the version they were read in: what is kept
    /// on disk for the next login.
    pub raw: Vec<u8>,
    pub entry_version: u32,
    /// The hash of the catalog the server last said it has.
    pub announced: Option<[u8; 8]>,
    /// Each quest's standing, by its place in [`Self::entries`].
    pub status: Vec<Option<Status>>,
    /// What each quest pays, by its place in [`Self::entries`]; empty until the server has said.
    pub amounts: Vec<Option<Amounts>>,
    /// The character's level [`Self::amounts`] was asked at, while it still stands.
    amounts_at: Option<u32>,
}

impl Catalog {
    fn chunk(
        &mut self,
        version: u32,
        hash: [u8; 8],
        index: u16,
        chunks: u16,
        total: u16,
        entries: Vec<(Vec<u8>, CatalogEntry)>,
    ) {
        if self.hash != Some(hash) || self.expect != (chunks, total) {
            if index != 0 && self.hash.is_some_and(|h| h != hash) {
                return;
            }
            self.hash = Some(hash);
            self.expect = (chunks, total);
            self.chunks.clear();
        }
        self.chunks.insert(index, entries);
        if self.chunks.len() < usize::from(chunks) {
            return;
        }
        let all: Vec<(Vec<u8>, CatalogEntry)> = std::mem::take(&mut self.chunks)
            .into_values()
            .flatten()
            .collect();
        let raw: Vec<u8> = all.iter().flat_map(|(b, _)| b.iter().copied()).collect();
        if all.len() == usize::from(total) && catalog_hash(&raw) == hash {
            self.held = Some(hash);
            self.entries = all.into_iter().map(|(_, e)| e).collect();
            self.status = vec![None; self.entries.len()];
            self.amounts.clear();
            self.amounts_at = None;
            self.raw = raw;
            self.entry_version = version;
        }
        self.hash = None;
    }

    /// A catalog kept from an earlier login: its entries as sent, read in `version`, held when
    /// they still give `hash`. Whether they did.
    pub fn restore(&mut self, hash: [u8; 8], version: u32, raw: Vec<u8>) -> bool {
        if raw.is_empty() || catalog_hash(&raw) != hash {
            return false;
        }
        let mut r = Reader::new(&raw);
        let mut entries = Vec::new();
        while r.left() > 0 {
            let Ok(entry) = r.block(25).and_then(|mut e| catalog_entry(&mut e, version)) else {
                return false;
            };
            entries.push(entry);
        }
        self.held = Some(hash);
        self.status = vec![None; entries.len()];
        self.amounts.clear();
        self.amounts_at = None;
        self.entries = entries;
        self.raw = raw;
        self.entry_version = version;
        true
    }

    /// The quests the person of weenie class `wcid` called `name` gives, with the standing in each.
    /// One found by no class is found by name, where all of that name in the catalog are one.
    #[must_use]
    pub fn given_by(&self, wcid: u32, name: &str) -> Vec<(&CatalogEntry, Option<Status>)> {
        let of = |wcid: u32| -> Vec<_> {
            let standing = |i: usize| self.status.get(i).copied().flatten();
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, e)| wcid != 0 && e.giver_wcid == wcid)
                .map(|(i, e)| (e, standing(i)))
                .collect()
        };
        let found = of(wcid);
        if !found.is_empty() {
            return found;
        }
        let mut named = self.entries.iter().filter(|e| e.giver == name);
        match named.next().map(|e| e.giver_wcid) {
            Some(one) if named.all(|e| e.giver_wcid == one) => of(one),
            _ => Vec::new(),
        }
    }

    fn status(&mut self, hash: [u8; 8], first: u16, total: u16, records: &[Status]) -> bool {
        if self.held != Some(hash) || usize::from(total) != self.entries.len() {
            return false;
        }
        for (i, s) in records.iter().enumerate() {
            if let Some(slot) = self.status.get_mut(usize::from(first) + i) {
                // What is left to earn changes as a quest is done or opens again.
                if slot.is_some_and(|was| {
                    (was.complete, was.cooldown, was.completed_at)
                        != (s.complete, s.cooldown, s.completed_at)
                }) {
                    self.amounts_at = None;
                }
                *slot = Some(*s);
            }
        }
        true
    }

    /// Whether what each quest pays a character of `level` is to be asked for; it is then held to
    /// be asked.
    pub fn ask_amounts(&mut self, level: u32) -> bool {
        if self.held.is_none() || self.amounts_at == Some(level) {
            return false;
        }
        self.amounts_at = Some(level);
        true
    }

    /// The ask for [`Self::amounts`] did not go, or was never answered: it is made again.
    pub fn amounts_again(&mut self) {
        self.amounts_at = None;
    }

    fn pays(&mut self, hash: [u8; 8], first: u16, total: u16, records: &[Amounts]) {
        if self.held != Some(hash) || usize::from(total) != self.entries.len() {
            return;
        }
        self.amounts.resize(self.entries.len(), None);
        for (slot, a) in self
            .amounts
            .iter_mut()
            .skip(usize::from(first))
            .zip(records)
        {
            *slot = Some(*a);
        }
    }

    /// What the quest at `i` pays, once the server has said.
    #[must_use]
    pub fn pay(&self, i: usize) -> Option<Amounts> {
        self.amounts.get(i).copied().flatten()
    }
}

/// The tracker's state this session.
#[derive(Debug, Clone, Default)]
pub struct Quests {
    pub subscribed: bool,
    /// The version the server answers in.
    pub version: u32,
    /// The server's clock less ours, in seconds.
    pub skew: i64,
    pub disabled: bool,
    pub tracked: Option<Tracked>,
    pub log: Option<Log>,
    pub stamps: Option<Stamps>,
    /// The account's best count of stamps the server last told, to tell a rung just reached.
    stamps_best: Option<u32>,
    /// The rewards of rungs just reached, in words, until their notice is given.
    pub stamps_due: Option<String>,
    /// Quests begun this session, newest last.
    pub started: Vec<Started>,
    pub kill_tasks: KillTasks,
    /// The quest a Random picked, until the player answers.
    pub offer: Option<Offer>,
    pub catalog: Catalog,
    /// The route to the tracked quest's next step, while Show the Way is on.
    pub route: Option<Route>,
    pub showing_way: bool,
    /// The quest or its step changed while the way was shown: the way is asked for again.
    pub ask_way_again: bool,
    /// When each recent request went, for the server's limit.
    sent: VecDeque<f64>,
}

impl Quests {
    /// A message of the feed, read at `wall` (seconds since 1970). Whether it changed anything.
    pub fn hear(&mut self, opcode: u32, body: &[u8], wall: u64) -> bool {
        if !self.subscribed {
            return false;
        }
        if opcode == NAV_ROUTE {
            let Some((0, route) | (_, route @ Route::Disabled)) = decode_route(body) else {
                return false;
            };
            // Put off, the way is asked for again and stays shown.
            if matches!(route, Route::Cleared(why) if asks_again(why)) {
                self.route = Some(Route::Pending);
                return true;
            }
            if matches!(route, Route::Cleared(_) | Route::Disabled) {
                self.showing_way = false;
            }
            self.route = Some(route);
            return true;
        }
        if opcode != UPDATE {
            return false;
        }
        let Ok((version, now, update)) = decode(body) else {
            return false;
        };
        self.version = version;
        self.skew = i64::from(now) - i64::try_from(wall).unwrap_or(0);
        match update {
            Update::Tracker(t) => {
                self.disabled = false;
                // A new quest or step ends the way shown to the last.
                if self
                    .tracked
                    .as_ref()
                    .is_some_and(|o| o.id != t.id || o.at() != t.at())
                {
                    // Shown, the way to the new step is asked for.
                    self.ask_way_again = self.showing_way;
                    self.route = self.showing_way.then_some(Route::Pending);
                }
                self.tracked = Some(*t);
            }
            // Pages after the first join it (a server before version 2 sends the log in pages).
            Update::Log(l) => match self.log.as_mut() {
                Some(held) if l.page > 0 && l.page == held.page + 1 => {
                    held.entries.extend(l.entries);
                    held.page = l.page;
                    held.pages = l.pages;
                }
                _ => self.log = Some(l),
            },
            Update::Disabled => {
                self.disabled = true;
                self.tracked = None;
                self.log = None;
                self.stamps = None;
                self.kill_tasks.clear();
                self.offer = None;
            }
            Update::Started(s) => {
                self.started.push(s);
                if self.started.len() > 8 {
                    self.started.remove(0);
                }
            }
            Update::Stamps(s) => {
                self.stamps_due = s.newly_waiting(self.stamps_best).or(self.stamps_due.take());
                if s.enabled {
                    self.stamps_best = Some(s.high_water);
                }
                self.stamps = Some(s);
            }
            Update::KillTasks(rows) => self.kill_tasks.hear(now, rows),
            Update::Offer(o) => {
                // An update is only for the offer still up.
                let up = self.offer.as_ref().is_some_and(|up| up.id == o.id);
                if up || !o.update {
                    self.offer = Some(o);
                }
            }
            Update::CatalogState { hash, .. } => self.catalog.announced = Some(hash),
            Update::CatalogChunk {
                hash,
                index,
                chunks,
                total,
                entries,
            } => self
                .catalog
                .chunk(version, hash, index, chunks, total, entries),
            Update::Status {
                hash,
                first,
                total,
                records,
            } => {
                self.catalog.status(hash, first, total, &records);
            }
            Update::Amounts {
                hash,
                first,
                total,
                records,
            } => self.catalog.pays(hash, first, total, &records),
        }
        true
    }

    /// The next page of the quest log to ask for, while a server that sends it in pages has more.
    #[must_use]
    pub fn log_next_page(&self) -> Option<u16> {
        self.log
            .as_ref()
            .filter(|l| l.page + 1 < l.pages)
            .map(|l| l.page + 1)
    }

    /// Whether a request may go at `now` under the server's limit; if so it is counted.
    pub fn may_send(&mut self, now: f64) -> bool {
        while self.sent.front().is_some_and(|t| now - t >= LIMIT_SECONDS) {
            self.sent.pop_front();
        }
        if self.sent.len() >= LIMIT {
            return false;
        }
        self.sent.push_back(now);
        true
    }

    /// The server's clock, in seconds since 1970, when ours says `wall`.
    #[must_use]
    pub fn server_now(&self, wall: u64) -> i64 {
        i64::try_from(wall).unwrap_or(0) + self.skew
    }

    /// Seconds until `at` on the server's clock, from `wall` on ours; `None` when it has come.
    #[must_use]
    pub fn until(&self, at: u32, wall: u64) -> Option<u64> {
        let left = i64::from(at) - self.server_now(wall);
        u64::try_from(left).ok().filter(|l| *l > 0)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A message body built field by field, for the tests.
    #[derive(Default)]
    pub(crate) struct W(pub Vec<u8>);

    impl W {
        pub(crate) fn u8(mut self, v: u8) -> Self {
            self.0.push(v);
            self
        }
        pub(crate) fn u16(mut self, v: u16) -> Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        pub(crate) fn u32(mut self, v: u32) -> Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        pub(crate) fn f32(self, v: f32) -> Self {
            self.u32(v.to_bits())
        }
        pub(crate) fn s(self, v: &str) -> Self {
            let n = u16::try_from(v.len()).unwrap();
            let mut w = self.u16(n);
            w.0.extend(v.as_bytes());
            w
        }
        pub(crate) fn block(self, inner: W) -> Self {
            let n = u16::try_from(inner.0.len()).unwrap();
            let mut w = self.u16(n);
            w.0.extend(inner.0);
            w
        }
        pub(crate) fn bytes(mut self, b: &[u8]) -> Self {
            self.0.extend(b);
            self
        }
    }

    pub(crate) fn header(version: u32, kind: u8, count: u16) -> W {
        W::default()
            .u32(version)
            .u8(kind)
            .u8(0)
            .u16(count)
            .u32(1_800_000_000)
    }

    pub(crate) fn tracker_body() -> Vec<u8> {
        let quest = W::default()
            .u8(1 | 64)
            .u8(2)
            .u8(1)
            .u8(0)
            .u32(0)
            .s("knot_shrines")
            .s("Sealed Shrines of the Knot")
            .s("https://wiki.acdreamweave.com/Knot")
            .s("")
            .u16(275)
            .u16(0)
            .u8(3)
            .u8(1)
            .u8(0)
            .u8(2)
            .s("2,400,000,000 experience")
            .s("1 quest stamp");
        let done = W::default().u8(2).u8(0).s("Speak with Thread-Guide Oren");
        let counting = W::default()
            .u8(1)
            .u8(1 | 16)
            .u16(3)
            .u16(5)
            .s("Find the sealed shrines");
        let npc = W::default()
            .u8(0)
            .u8(8)
            .u32(1_007_741)
            .s("Bring the sigil to Oren");
        let hidden = W::default().u8(3).u8(1).u16(9).u16(9).s("A secret");
        let pin = W::default()
            .u8(1)
            .u8(0)
            .u32(0xA9B4_0021)
            .f32(84.0)
            .f32(12.5)
            .f32(0.0)
            .u16(0)
            .s("Shrine")
            .s("Holtburg");
        let sub_step = W::default().u8(0).u8(0).s("Fetch the key");
        let subs = W::default()
            .u8(1)
            .u8(0)
            .u8(1)
            .u8(0)
            .s("inner")
            .s("Inner")
            .block(sub_step);
        header(6, 0, 4)
            .block(quest)
            .block(done)
            .block(counting)
            .block(npc)
            .block(hidden)
            .block(pin)
            .block(subs)
            .0
    }

    #[test]
    fn the_tracked_quest_reads_with_its_steps_pin_and_sub_steps() {
        let (v, now, u) = decode(&tracker_body()).expect("decodes");
        assert_eq!((v, now), (6, 1_800_000_000));
        let Update::Tracker(t) = u else {
            panic!("a tracker")
        };
        assert!(t.has_quest && t.manual_finish && !t.complete);
        assert_eq!(
            (t.title.as_str(), t.levels, t.kind, t.tier),
            ("Sealed Shrines of the Knot", (275, 0), Kind::Repeatable, 2)
        );
        assert_eq!(t.rewards, ["2,400,000,000 experience", "1 quest stamp"]);
        assert_eq!(t.steps.len(), 4);
        assert_eq!(t.steps[1].counter, Some((3, 5)));
        assert!(t.steps[1].markable);
        assert_eq!(t.steps[2].npc, Some(1_007_741));
        assert_eq!(t.steps[3].text, "", "a hidden step shows nothing");
        assert_eq!(t.current(), Some(1));
        let pin = t.pin.expect("a pin");
        assert_eq!(
            (pin.mode, pin.cell, pin.place.as_str()),
            (1, 0xA9B4_0021, "Holtburg")
        );
        let subs = t.subs.expect("sub-steps");
        assert_eq!(
            (subs.parent, subs.current, subs.steps[0].text.as_str()),
            (1, Some(0), "Fetch the key")
        );
    }

    /// The tracked quest at `version`, its second step's parts block ending in `tail`.
    pub(crate) fn parts_body(version: u32, flags: u8, current: u8, tail: &[u8]) -> Vec<u8> {
        let quest = W::default()
            .bytes(&[1, 1, 1, 0])
            .u32(0)
            .s("three_keys")
            .s("The Three Keys")
            .s("")
            .s("")
            .u16(80)
            .u16(0)
            .bytes(&[1, 1, 0, 0]);
        let step = |state: u8, text: &str| W::default().u8(state).u8(0).s(text);
        let part = |j: u8, text: &str| step(if j == current { 1 } else { 0 }, text);
        let subs = W::default()
            .bytes(&[1, current, 3, flags])
            .s("")
            .s("Keys")
            .block(part(0, "Find the red key"))
            .block(part(1, "Find the blue key"))
            .block(step(2, "Find the green key"))
            .bytes(tail);
        header(version, 0, 3)
            .block(quest)
            .block(step(2, "Speak with the locksmith"))
            .block(step(1, "Find the three keys"))
            .block(step(0, "Return to the locksmith"))
            .block(W::default())
            .block(subs)
            .0
    }

    fn parts(body: &[u8]) -> Option<SubSteps> {
        match decode(body).expect("decodes").2 {
            Update::Tracker(t) => t.subs,
            other => panic!("not a tracker: {other:?}"),
        }
    }

    #[test]
    fn a_step_s_parts_read_from_version_10_with_the_places_of_the_open_ones() {
        // The mask has all three; the third is done, so it has no way to show.
        let subs = parts(&parts_body(10, 1, 0, &[7, 0, 0, 0, 9])).expect("parts");
        assert!(subs.any_order);
        assert_eq!(
            [0, 1, 2, 3].map(|j| subs.has_place(j)),
            [true, true, false, false]
        );
        // Below 10 the flags say nothing and there is no mask.
        let old = parts(&parts_body(9, 1, 0, &[])).expect("sub-steps");
        assert!(!old.any_order && !old.has_place(0));
        // At 10 a block without its mask costs only itself.
        assert_eq!(parts(&parts_body(10, 1, 0, &[7, 0])), None);
        assert_eq!(part_page(1, 2), 0x0301);
    }

    #[test]
    fn a_new_part_has_the_way_shown_asked_for_again() {
        let mut q = Quests {
            subscribed: true,
            ..Quests::default()
        };
        q.hear(UPDATE, &parts_body(10, 1, 0, &[3, 0, 0, 0]), 0);
        q.showing_way = true;
        q.hear(UPDATE, &parts_body(10, 1, 0, &[3, 0, 0, 0]), 0);
        assert!(!q.ask_way_again);
        q.hear(UPDATE, &parts_body(10, 1, 1, &[3, 0, 0, 0]), 0);
        assert!(q.ask_way_again);
    }

    /// The offer of quest `id`, `flags` with 4 a kill task's and 8 an update's.
    pub(crate) fn offer_body(version: u32, flags: u8, id: &str, rewards: &[&str]) -> Vec<u8> {
        let mut b = W::default()
            .u8(flags)
            .u16(80)
            .u16(100)
            .s(id)
            .s("Gromnie Cull")
            .u16(60)
            .u16(120)
            .bytes(&[3, 1, 0])
            .u8(u8::try_from(rewards.len()).unwrap());
        for l in rewards {
            b = b.s(l);
        }
        header(version, 9, 1).block(b.u8(77)).0
    }

    #[test]
    fn a_random_quest_is_offered_and_an_update_fills_only_the_one_still_up() {
        let mut q = Quests {
            subscribed: true,
            ..Quests::default()
        };
        assert_eq!(decode(&offer_body(8, 0, "cull", &[])), Err(Error::Kind));
        assert!(q.hear(UPDATE, &offer_body(9, 2 | 4, "cull", &[]), 0));
        let o = q.offer.clone().expect("an offer");
        assert!(o.group && o.kill_task && !o.exclusive);
        assert_eq!((o.recommended, o.levels), ((80, 100), (60, 120)));
        assert_eq!((o.id.as_str(), o.kind), ("cull", Kind::Repeatable));
        q.hear(UPDATE, &offer_body(9, 8, "cull", &["1 quest stamp"]), 0);
        assert_eq!(q.offer.as_ref().unwrap().rewards, ["1 quest stamp"]);
        q.hear(UPDATE, &offer_body(9, 8, "other", &[]), 0);
        assert_eq!(
            q.offer.as_ref().unwrap().id,
            "cull",
            "an update for another"
        );
        q.offer = None;
        q.hear(UPDATE, &offer_body(9, 8, "cull", &[]), 0);
        assert_eq!(q.offer, None, "an update after it was closed");
    }

    #[test]
    fn a_catalog_entry_s_recommended_top_reads_after_its_season() {
        let entry = |tail: &[u8]| {
            W::default()
                .bytes(&[0, 1])
                .u16(60)
                .u16(80)
                .u16(120)
                .u32(0)
                .s("cull")
                .s("Gromnie Cull")
                .s("")
                .bytes(&[1, 0])
                .u32(0)
                .bytes(&[0, 0])
                .bytes(tail)
                .0
        };
        let top = |tail: &[u8]| {
            catalog_entry(&mut Reader::new(&entry(tail)), 10)
                .expect("reads")
                .recommended_to
        };
        assert_eq!(top(&[0]), 0, "none sent");
        assert_eq!(top(&[0, 100, 0]), 100);
        assert_eq!(top(&[2, 1, 0, 0, 0, 2, 0, 0, 0, 100, 0]), 100);
        assert_eq!(top(&[9, 100, 0]), 0, "after a season not known here");
    }

    #[test]
    fn a_broken_pin_costs_only_itself_and_a_broken_message_is_dropped() {
        let quest = W::default()
            .u8(1)
            .u8(0)
            .u8(0xFF)
            .u8(0)
            .u32(0)
            .s("q")
            .s("Q")
            .s("")
            .s("");
        let body = header(1, 0, 0)
            .block(quest)
            .block(W::default().u8(9).bytes(&[0; 30]))
            .0;
        let Ok((_, _, Update::Tracker(t))) = decode(&body) else {
            panic!("kept")
        };
        assert!(t.pin.is_none() && t.has_quest);
        assert_eq!(decode(&header(12, 0, 0).0), Err(Error::Version));
        assert_eq!(decode(&[6, 0, 0, 0, 0]), Err(Error::TooShort));
        assert_eq!(
            decode(&header(2, 5, 0).0),
            Err(Error::Kind),
            "the catalog needs version 3"
        );
        assert_eq!(decode(&header(6, 0, 33).0), Err(Error::Count));
        let bad = header(6, 0, 0)
            .block(
                W::default()
                    .u8(1)
                    .u8(0)
                    .u8(0)
                    .u8(0)
                    .u32(0)
                    .u16(2)
                    .bytes(&[0xFF, 0xFE])
                    .s("")
                    .s("")
                    .s(""),
            )
            .block(W::default())
            .0;
        assert_eq!(decode(&bad), Err(Error::Utf8));
    }

    #[test]
    fn the_log_stamps_and_a_started_quest_read() {
        let entry = W::default()
            .u8(2 | 32)
            .u8(1)
            .u16(40)
            .u16(80)
            .u32(0)
            .s("gromnie")
            .s("Gromnie Cull")
            .u8(2)
            .u8(0);
        let Ok((_, _, Update::Log(l))) = decode(&header(6, 1, 1).u16(0).u16(3).block(entry).0)
        else {
            panic!("a log")
        };
        assert_eq!((l.page, l.pages), (0, 3));
        assert!(l.entries[0].started && l.entries[0].eligible);
        assert_eq!(
            (l.entries[0].kind, l.entries[0].levels),
            (Kind::Daily, (40, 80))
        );
        let rung = |t: u32, f: u8, label: &str| W::default().u32(t).u8(f).s(label);
        let stamps = header(6, 4, 2)
            .u32(88)
            .u32(137)
            .u32(137)
            .u8(1)
            .block(rung(100, 1 | 2, "Portal gem"))
            .block(rung(250, 2, "Portal gem"));
        let Ok((_, _, Update::Stamps(s))) = decode(&stamps.0) else {
            panic!("stamps")
        };
        assert_eq!(
            (s.own, s.account, s.next().map(|r| r.threshold), s.waiting()),
            (88, 137, Some(250), [1, 0, 0])
        );
        assert_eq!(s.progress(), Some((37.0 / 150.0, 113)));
        let mut s = s;
        s.rows[0].label = "Market +5, Portal gem: Marketplace".into();
        s.rows[1].label = "Market +5, Buff +2.5%, Low Quest Reward Crate".into();
        assert_eq!(
            rewards(&s.rows[1].label),
            [
                Reward::Bonus {
                    name: "Market".into(),
                    amount: 5.0,
                    unit: ""
                },
                Reward::Bonus {
                    name: "Buff".into(),
                    amount: 2.5,
                    unit: "%"
                },
                Reward::Item("Low Quest Reward Crate".into()),
            ]
        );
        assert_eq!(
            rewards(&s.rows[0].label)[1],
            Reward::Gem("Marketplace".into())
        );
        assert_eq!(
            s.totals(),
            [
                ("Market".to_owned(), "", 5.0, 10.0),
                ("Buff".to_owned(), "%", 0.0, 2.5)
            ]
        );
        let started = header(6, 3, 0).block(
            W::default()
                .s("kiree")
                .s("The Hunt for Kiree")
                .u16(180)
                .u8(2),
        );
        let Ok((_, _, Update::Started(st))) = decode(&started.0) else {
            panic!("started")
        };
        assert_eq!(
            (st.title.as_str(), st.kind),
            ("The Hunt for Kiree", Kind::Daily)
        );
    }

    #[test]
    fn the_catalog_joins_its_chunks_checks_its_hash_and_takes_the_status() {
        let entry = |id: &str| {
            W::default().block(
                W::default()
                    .u8(0)
                    .u8(1)
                    .u16(10)
                    .u16(20)
                    .u16(30)
                    .u32(7)
                    .s(id)
                    .s(&id.to_uppercase())
                    .s("Giver")
                    .u8(1)
                    .u8(0)
                    .u32(1 << 20)
                    .u8(1)
                    .s("Experience")
                    .u8(0)
                    .u8(2)
                    .u32(100)
                    .u32(200),
            )
        };
        let (a, b) = (entry("alpha").0, entry("beta").0);
        let hash = catalog_hash(&[a.clone(), b.clone()].concat());
        let chunk = |i: u16, e: &[u8]| header(5, 6, 1).bytes(&hash).u16(i).u16(2).u16(2).bytes(e).0;
        let mut q = Quests {
            subscribed: true,
            ..Quests::default()
        };
        assert!(q.hear(UPDATE, &chunk(1, &b), 0));
        assert!(q.catalog.entries.is_empty(), "waits for every chunk");
        q.hear(UPDATE, &chunk(0, &a), 0);
        assert_eq!(q.catalog.held, Some(hash));
        assert_eq!(q.catalog.entries[1].title, "BETA");
        assert_eq!(q.catalog.entries[0].season, Some(Some((100, 200))));
        let status = header(5, 7, 2)
            .bytes(&hash)
            .u16(0)
            .u16(2)
            .u8(6)
            .u8(2 | 16)
            .u8(2 | (1 << 2))
            .u32(0)
            .u8(4)
            .u8(1 | (3 << 2))
            .u32(0);
        q.hear(UPDATE, &status.0, 0);
        let s = q.catalog.status[0].expect("a status");
        assert!(s.started && s.eligible && s.kind == Kind::Daily && s.group == 1);
        assert_eq!(q.catalog.status[1].map(|s| s.group), Some(3));
        // A chunk whose hash is wrong is never held.
        let mut q2 = Quests {
            subscribed: true,
            ..Quests::default()
        };
        let wrong = header(5, 6, 1)
            .bytes(&[9; 8])
            .u16(0)
            .u16(1)
            .u16(1)
            .bytes(&a)
            .0;
        q2.hear(UPDATE, &wrong, 0);
        assert!(q2.catalog.held.is_none());
        // Kept for the next login, the catalog comes back whole; a changed byte keeps nothing.
        let (raw, version) = (q.catalog.raw.clone(), q.catalog.entry_version);
        assert_eq!(version, 5);
        let mut kept = Catalog::default();
        assert!(kept.restore(hash, version, raw.clone()));
        assert_eq!(kept.entries, q.catalog.entries);
        assert_eq!((kept.held, kept.status.len()), (Some(hash), 2));
        let mut bad = raw;
        *bad.last_mut().unwrap() ^= 1;
        let mut broken = Catalog::default();
        assert!(!broken.restore(hash, version, bad));
        assert!(broken.held.is_none() && broken.entries.is_empty());
    }

    #[test]
    fn a_person_s_quests_are_found_by_class_and_by_a_name_only_one_class_has() {
        let e = |title: &str, giver: &str, giver_wcid| CatalogEntry {
            title: title.into(),
            giver: giver.into(),
            giver_wcid,
            ..CatalogEntry::default()
        };
        let c = Catalog {
            entries: vec![
                e("Fire", "Agent", 5),
                e("Ice", "Agent", 5),
                e("Gate", "Warden", 6),
                e("Wall", "Warden", 7),
                e("Loose", "", 0),
            ],
            ..Catalog::default()
        };
        let titles = |wcid, name: &str| -> Vec<String> {
            let given = c.given_by(wcid, name);
            given.iter().map(|(e, _)| e.title.clone()).collect()
        };
        assert_eq!(titles(5, "Agent"), ["Fire", "Ice"]);
        assert_eq!(titles(7, "Warden"), ["Wall"]);
        // An Agent of another town's class.
        assert_eq!(titles(9, "Agent"), ["Fire", "Ice"]);
        // Which Warden is not known.
        assert!(titles(9, "Warden").is_empty());
        assert!(titles(0, "").is_empty());
    }

    #[test]
    fn a_quest_s_experience_reads_from_its_reward_lines() {
        let e = |lines: &[&str]| CatalogEntry {
            rewards: lines.iter().map(|l| (*l).to_owned()).collect(),
            ..CatalogEntry::default()
        };
        assert_eq!(
            e(&["2,400,000,000 experience", "1 quest stamp"]).experience(None),
            2_400_000_000
        );
        assert_eq!(e(&["1.5M XP"]).experience(None), 1_500_000);
        assert_eq!(e(&["250k xp and a sword"]).experience(None), 250_000);
        assert_eq!(e(&["A random weapon", "3 trade notes"]).experience(None), 0);
        assert_eq!(
            e(&["+50% XP"]).experience(None),
            0,
            "a bonus's percentage is not experience"
        );
        // A share of a level is worth what it pays across the character's span, and sorts by it.
        let share = e(&["10% of a level's XP", "A sword"]);
        assert_eq!(share.experience(None), 0, "no character yet");
        assert_eq!(share.experience(Some(4_000)), 400);
        let fixed = e(&["1,000,000 XP"]);
        let big = Some(3_439_410_036);
        assert!(share.experience(big) > fixed.experience(big));
        assert!(share.experience(Some(4_000)) < fixed.experience(Some(4_000)));
    }

    /// Every wording of a share of a level the reader takes, and lines that only look like one.
    #[test]
    fn a_share_of_a_level_reads_from_its_wording() {
        let s = |f: f64, cap: u64, floor: u64| {
            Some(LevelShare {
                fraction: f,
                cap,
                floor,
            })
        };
        for (line, want) in [
            ("10% of a level's XP", s(0.1, 0, 0)),
            ("10% of your level's experience", s(0.1, 0, 0)),
            ("10% of a level", s(0.1, 0, 0)),
            ("10 % of a level's experience", s(0.1, 0, 0)),
            ("2.5% of a level-up", s(0.025, 0, 0)),
            (
                "Up to 25% of the experience to your next level",
                s(0.25, 0, 0),
            ),
            ("100% of a level (max 5,000,000 XP)", s(1.0, 5_000_000, 0)),
            (
                "50% of a level's experience, up to 2.5M XP",
                s(0.5, 2_500_000, 0),
            ),
            ("50% of a level's XP (at least 1,000 XP)", s(0.5, 0, 1_000)),
            (
                "20% of a level (minimum 500 XP, maximum 1B XP)",
                s(0.2, 1_000_000_000, 500),
            ),
            ("200% of a level", s(2.0, 0, 0)),
        ] {
            assert_eq!(LevelShare::parse(line), want, "{line}");
        }
        for line in [
            "+100% XP and Luminance for 1h 16m",
            "+10% of a level's XP",
            "10% more loot",
            "A level 50 sword",
            "10% of your luminance",
            "0% of a level",
            "30,000,000 XP",
        ] {
            assert_eq!(LevelShare::parse(line), None, "{line}");
        }
    }

    /// The share at a low level, at and past 275 on DreamWeave's chart, at a cap and floor, and at
    /// the chart's top.
    #[test]
    fn a_share_of_a_level_pays_what_the_server_pays() {
        let tenth = LevelShare::parse("10% of a level").expect("a share");
        // Low levels: the table's own span, rounded half to even as Math.Round.
        assert_eq!(tenth.worth(4_590), 459);
        assert_eq!(tenth.worth(5), 0, "0.5 rounds to even");
        assert_eq!(tenth.worth(15), 2, "1.5 rounds to even");
        // Past 275 the span is DreamWeave's own chart's.
        let mut retail = vec![0; 273];
        retail.extend([184_493_669_177, 187_835_858_847, 191_226_310_247]);
        let chart = pyreal_client_runtime::known_servers::facts(Some("dreamweave"))
            .levels
            .expect("levels past the table")
            .extend(&retail, 400);
        let span = |level: usize| chart[level + 1] - chart[level];
        assert_eq!(span(275), 3_439_410_036);
        assert_eq!(tenth.worth(span(275)), 343_941_004);
        assert_eq!(span(344), 9_249_274_742);
        assert_eq!(tenth.worth(span(344)), 924_927_474);
        // A cap holds it and a floor raises it.
        let capped = LevelShare::parse("100% of a level (max 5,000,000 XP)").expect("a share");
        assert_eq!(capped.worth(span(344)), 5_000_000);
        assert_eq!(capped.worth(4_590), 4_590);
        let floored = LevelShare::parse("1% of a level, at least 1,000 XP").expect("a share");
        assert_eq!(floored.worth(4_590), 1_000);
        assert_eq!(floored.worth(span(344)), 92_492_747);
        // At the chart's top the server adds nothing, floor or not.
        assert_eq!(level_span(Some(span(344)), true), Some(0));
        assert_eq!(floored.worth(0), 0);
        assert_eq!(level_span(Some(span(344)), false), Some(span(344)));
        assert_eq!(level_span(None, false), None);
    }

    #[test]
    fn a_share_of_a_level_shows_what_it_pays_now() {
        assert_eq!(
            reward_text("10% of a level", Some(3_439_410_036)),
            "10% of a level (343,941,004 XP now)"
        );
        assert_eq!(reward_text("10% of a level", None), "10% of a level");
        assert_eq!(reward_text("1,000 XP", Some(5)), "1,000 XP");
    }

    #[test]
    fn a_log_sent_in_pages_joins_them() {
        let mut q = Quests {
            subscribed: true,
            ..Quests::default()
        };
        let entry = |t: &str| W::default().u8(2).u8(1).u16(1).u16(2).u32(0).s(t).s(t);
        q.hear(
            UPDATE,
            &header(1, 1, 1).u16(0).u16(2).block(entry("a")).0,
            0,
        );
        assert_eq!(q.log_next_page(), Some(1));
        q.hear(
            UPDATE,
            &header(1, 1, 1).u16(1).u16(2).block(entry("b")).0,
            0,
        );
        assert_eq!(q.log.as_ref().map(|l| l.entries.len()), Some(2));
        assert_eq!(q.log_next_page(), None);
    }

    #[test]
    fn requests_are_framed_as_the_server_reads_them_and_kept_under_its_limit() {
        assert_eq!(subscribe(), [0x0C, 0, 0x57, 0x44, 11, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            request(op::DONE, 0, "", None)[4..],
            [1, 0, 0, 0, 5, 0, 0, 0, 0, 0]
        );
        let mark = request(op::MARK, 0x0202, "WrapSample", None);
        assert_eq!(&mark[4..14], &[1, 0, 0, 0, 6, 0, 2, 2, 10, 0]);
        let long = "é".repeat(30);
        assert_eq!(
            request(op::TRACK, 0, &long, None).len(),
            4 + 10 + 48,
            "cut on a character"
        );
        assert_eq!(request(op::CATALOG, 0, "", Some([7; 8])).len(), 4 + 18);
        assert_eq!(nav(1, 0), [0x14, 0, 0x57, 0x44, 1, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(nav(2, 5), [0x14, 0, 0x57, 0x44, 1, 0, 0, 0, 2, 5, 0, 0]);
        let mut q = Quests::default();
        assert!((0..8).all(|_| q.may_send(10.0)));
        assert!(!q.may_send(11.0), "eight in two seconds");
        assert!(q.may_send(12.0));
    }

    #[test]
    fn the_route_to_the_tracked_quest_reads_and_others_are_left() {
        let leg = W::default()
            .u8(1)
            .u8(0)
            .u32(0xA9B4_0021)
            .f32(1.0)
            .f32(2.0)
            .f32(3.0)
            .u16(0)
            .f32(40.0)
            .u32(0)
            .f32(0.0)
            .f32(0.0)
            .f32(0.0)
            .s("Take Portal to Holtburg");
        let body = W::default()
            .u32(1)
            .u8(0)
            .u8(0)
            .u16(1)
            .u32(0)
            .u8(0)
            .u8(0)
            .u16(0)
            .block(leg)
            .0;
        let Some((0, Route::Legs { current, legs })) = decode_route(&body) else {
            panic!("a route")
        };
        assert_eq!(
            (current, legs[0].kind, legs[0].label.as_str()),
            (0, 1, "Take Portal to Holtburg")
        );
        let pin2 = W::default()
            .u32(1)
            .u8(3)
            .u8(2)
            .u16(0)
            .u32(0)
            .u8(0)
            .u8(0)
            .u16(0)
            .0;
        let to = decode_route(&pin2).map(|(to, _)| to);
        assert_eq!(to, Some(2), "a player pin's route");
        let arrived = W::default()
            .u32(1)
            .u8(1)
            .u8(0)
            .u16(0)
            .u32(0)
            .u8(0)
            .u8(2)
            .u16(0)
            .0;
        assert_eq!(decode_route(&arrived), Some((0, Route::Cleared(2))));
    }

    #[test]
    fn asks_for_a_way_are_numbered_and_only_the_newest_answer_counts() {
        let mut w = Watch::default();
        let first = w.ask(0);
        assert_eq!(first, [0x14, 0, 0x57, 0x44, 1, 0, 0, 0, 1, 0, 1, 0]);
        let second = w.ask(0);
        assert_eq!(&second[8..], &[1, 0, 2, 0]);
        assert!(
            w.newest(0, 2) && !w.newest(0, 1),
            "the older answer is left out"
        );
        assert!(w.newest(0, 0), "an answer with no number counts");
        assert_eq!(&w.ask(3)[8..], &[1, 3, 3, 0]);
        assert!(w.newest(3, 3) && w.newest(0, 2));
        // The number an answer carries back is at its 14th byte.
        let answer = W::default()
            .u32(1)
            .u8(1)
            .u8(0)
            .u16(0)
            .u32(0)
            .u8(0)
            .u8(9)
            .u16(0x0102)
            .0;
        assert_eq!(route_number(&answer), 0x0102);
        assert_eq!(route_number(&answer[..10]), 0);
        // Put off, a way is asked again after a moment, and only so many times.
        assert!(w.put_off(0, 10.0));
        assert!(w.due(11.0).is_empty());
        assert_eq!(w.due(10.0 + PUT_OFF_SECONDS), [0]);
        assert!(w.due(99.0).is_empty(), "taken once");
        for _ in 1..PUT_OFF_TRIES {
            assert!(w.put_off(0, 20.0));
        }
        assert!(!w.put_off(0, 20.0), "given up");
        w.answered(0);
        assert!(w.put_off(0, 30.0), "an answer starts the count again");
        // The sooner of two times is kept, and a stopped way is forgotten.
        w.later(2, 50.0);
        w.later(2, 40.0);
        w.later(2, 60.0);
        assert_eq!(w.due(41.0), [0, 2]);
        w.later(4, 1.0);
        w.stop(4);
        assert!(w.due(100.0).is_empty());
        for why in 2..=10 {
            assert!(!reason_words(why).is_empty(), "{why}");
        }
        assert!(reason_words(1).is_empty() && asks_again(9) && asks_again(10) && !asks_again(4));
    }

    fn breathing_door() -> Catalog {
        Catalog {
            entries: vec![
                CatalogEntry {
                    id: "Breathing_Door".into(),
                    title: "The Breathing Door".into(),
                    ..CatalogEntry::default()
                },
                CatalogEntry {
                    id: "Door".into(),
                    title: "Doors".into(),
                    ..CatalogEntry::default()
                },
            ],
            ..Catalog::default()
        }
    }

    #[test]
    fn an_earned_stamp_line_reads_in_both_forms() {
        let e =
            earned_line("You've earned a quest stamp: BreathingDoorAccepted. (Account total: 186)")
                .expect("a stamp");
        assert_eq!(
            e,
            Earned {
                flag: "BreathingDoorAccepted".into(),
                account: 186,
                new_to_account: true
            }
        );
        let alt = earned_line(
            "You've earned a quest stamp: BusyDoorReward. Another character on your account \
             already claimed this quest, so the account total is unchanged. (Account total: 1,204)",
        )
        .expect("a stamp");
        assert_eq!(
            (alt.flag.as_str(), alt.account, alt.new_to_account),
            ("BusyDoorReward", 1_204, false)
        );
        assert_eq!(earned_line("You've earned 1,000 experience."), None);
        assert_eq!(
            earned_line("You've earned a quest stamp: . (Account total: 3)"),
            None
        );
    }

    #[test]
    fn a_flag_reads_as_words() {
        assert_eq!(
            flag_words("BreathingDoorCaptainKill"),
            "Breathing Door Captain Kill"
        );
        assert_eq!(flag_words("OlthoiHunting2"), "Olthoi Hunting 2");
        assert_eq!(flag_words("Mite_Maze"), "Mite Maze");
        assert_eq!(flag_words("cowtipcounter"), "cowtipcounter");
    }

    #[test]
    fn a_flag_finds_its_quest_by_the_longest_match_and_names_the_step() {
        let c = breathing_door();
        let (q, rest) = c
            .quest_of_flag("BreathingDoorCaptainKill")
            .expect("the quest");
        assert_eq!(
            (q.title.as_str(), rest),
            ("The Breathing Door", "CaptainKill")
        );
        assert_eq!(c.quest_of_flag("DoorOfDoom"), None, "under six letters");
        assert_eq!(c.quest_of_flag("HiddenPassage"), None);
    }

    #[test]
    fn the_earned_line_is_told_by_the_quest_s_title() {
        let c = breathing_door();
        let e = |flag: &str, account, new_to_account| Earned {
            flag: flag.into(),
            account,
            new_to_account,
        };
        assert_eq!(
            earned_told(&e("BreathingDoorCaptainKill", 186, true), &c),
            "You earned a quest stamp for The Breathing Door (Captain Kill). Your account has 186 stamps."
        );
        assert_eq!(
            earned_told(&e("BreathingDoor", 1, true), &c),
            "You earned a quest stamp for The Breathing Door. Your account has 1 stamp."
        );
        assert_eq!(
            earned_told(&e("OlthoiHunting2", 1_204, false), &c),
            "You earned a quest stamp for Olthoi Hunting 2. Another character on your account has \
             it already, so your account has 1,204 stamps."
        );
    }

    #[test]
    fn a_rung_s_crate_and_pack_are_named_and_counted_until_claimed() {
        let row = |t, f, label: &str| StampRow::read(t, f, label.to_owned());
        let mut s = Stamps {
            own: 500,
            account: 900,
            high_water: 1_000,
            enabled: true,
            rows: vec![
                row(250, 1 | 2 | 0x08 | 0x20, "Portal gem: Holtburg"),
                row(500, 1 | 0x10, ""),
                row(1_000, 1 | 2 | 0x18 | 0x40, "Buff +5%"),
                row(1_250, 0x18 | 0x40, ""),
            ],
        };
        let labels: Vec<&str> = s.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Portal gem: Holtburg, Low Quest Reward Crate",
                "Medium Quest Reward Crate",
                "Buff +5%, High Quest Reward Crate, Drift Pack",
                "High Quest Reward Crate, Drift Pack",
            ]
        );
        // The gem at 1,000 waits for the account to have that many stamps again.
        assert_eq!(s.waiting(), [1, 2, 1]);
        assert_eq!(
            s.waiting_words().as_deref(),
            Some("1 portal gem, 2 crates and 1 Drift Pack")
        );
        s.account = 1_000;
        assert_eq!(s.waiting(), [2, 2, 1]);
        s.rows.truncate(1);
        assert_eq!(s.waiting_words().as_deref(), Some("1 portal gem"));
        s.rows[0].gem_claimed = true;
        assert_eq!(s.waiting_words(), None);
    }

    #[test]
    fn an_earned_stamp_moves_the_counts_and_reaches_a_rung() {
        let rung = |threshold| StampRow {
            threshold,
            gem: true,
            ..StampRow::default()
        };
        let mut s = Stamps {
            own: 184,
            account: 99,
            high_water: 99,
            enabled: true,
            rows: vec![rung(100), rung(250)],
        };
        let e = |account, new_to_account| Earned {
            flag: "x".into(),
            account,
            new_to_account,
        };
        s.earned(&e(100, true));
        assert_eq!((s.own, s.account, s.high_water), (185, 100, 100));
        assert!(s.rows[0].reached && !s.rows[1].reached);
        assert_eq!(s.waiting(), [1, 0, 0]);
        s.earned(&e(100, false));
        assert_eq!((s.own, s.account, s.high_water), (186, 100, 100));
    }
    /// A tracker at version 11 holding a catalog of two quests, and the catalog's hash.
    fn with_two() -> (Quests, [u8; 8]) {
        let entry = |id: &str| {
            let e = W::default().u8(0).u8(1).u16(10).u16(20).u16(30).u32(7);
            let e = e.s(id).s(id).s("Giver").u8(1).u8(0).u32(0).u8(0);
            W::default().block(e.u8(0).u8(0)).0
        };
        let raw = [entry("alpha"), entry("beta")].concat();
        let hash = catalog_hash(&raw);
        let mut q = Quests {
            subscribed: true,
            ..Quests::default()
        };
        let chunk = header(11, 6, 2).bytes(&hash).u16(0).u16(1).u16(2);
        assert!(q.hear(UPDATE, &chunk.bytes(&raw).0, 0));
        assert_eq!(q.catalog.held, Some(hash));
        (q, hash)
    }

    #[test]
    fn version_11_says_when_a_quest_was_done_and_what_each_pays() {
        let (mut q, hash) = with_two();
        // A record longer than is known here is stepped over by its length.
        let status = |done: u32| {
            let rows = header(11, 7, 2).bytes(&hash).u16(0).u16(2).u8(12);
            let rows = rows.u8(16).u8(2 | (2 << 2)).u32(0).u32(done).u16(9);
            rows.u8(16).u8(1 | (1 << 2)).u32(0).u32(0).u16(9).0
        };
        assert!(q.hear(UPDATE, &status(1_000), 0));
        let at = |q: &Quests, i: usize| q.catalog.status[i].map(|s| s.completed_at);
        assert_eq!((at(&q, 0), at(&q, 1)), (Some(1_000), Some(0)));
        // What each pays is asked for once a level, and again once a quest is done.
        assert!(q.catalog.ask_amounts(80));
        assert!(!q.catalog.ask_amounts(80));
        assert!(q.catalog.ask_amounts(81));
        q.hear(UPDATE, &status(1_000), 0);
        assert!(!q.catalog.ask_amounts(81));
        q.hear(UPDATE, &status(2_000), 0);
        assert!(q.catalog.ask_amounts(81));
        let pays = header(11, 10, 2).bytes(&hash).u16(0).u16(2).u8(19);
        let pays = pays.u8(1).u8(2).u32(5).u32(1).u32(1_500).u32(250_000).u8(0);
        let pays = pays.u8(4).u8(0).u32(0).u32(0).u32(0).u32(7).u8(0).0;
        assert!(q.hear(UPDATE, &pays, 0));
        assert_eq!(
            q.catalog.pay(0),
            Some(Amounts {
                xp: (1 << 32) + 5,
                luminance: 1_500,
                notes: 250_000,
                stamps: 2,
                up_to: [true, false, false],
            })
        );
        assert_eq!(
            q.catalog.pay(1).map(|a| a.up_to),
            Some([false, false, true])
        );
        // A version before it has no such message.
        let mut old = pays;
        old[0] = 10;
        assert_eq!(decode(&old), Err(Error::Kind));
        let ask = request(op::AMOUNTS, 0, "", Some(hash));
        assert!(ask.ends_with(&hash), "the ask names the catalog");
    }

    #[test]
    fn a_stamp_milestone_just_reached_gives_one_notice_of_its_rewards() {
        let mut q = Quests {
            subscribed: true,
            ..Quests::default()
        };
        let feed = |best: u32| {
            let rung = |t: u32| {
                let f = 1 | if best >= t { 2 } else { 0 };
                W::default().u32(t).u8(f).s("Portal gem")
            };
            let s = header(6, 4, 2).u32(best).u32(best).u32(best).u8(1);
            s.block(rung(100)).block(rung(250)).0
        };
        // What already waits at sign-in has no notice.
        q.hear(UPDATE, &feed(120), 0);
        assert_eq!(q.stamps_due, None);
        // The chat line moves the count first; the rung still counts as just reached.
        let line = "You've earned a quest stamp: Kiree. (Account total: 250)";
        let e = earned_line(line).expect("an earned stamp");
        q.stamps.as_mut().expect("the stamps").earned(&e);
        q.hear(UPDATE, &feed(250), 0);
        assert_eq!(q.stamps_due.take().as_deref(), Some("1 portal gem"));
        q.hear(UPDATE, &feed(251), 0);
        assert_eq!(q.stamps_due, None);
    }
}
