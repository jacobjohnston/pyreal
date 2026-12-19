//! DreamWeave's account mule (its storage is the "vault" of DreamWeave's own lines), read from the
//! System lines that answer `/mule` and its subcommands: the slots used, who it is shared with,
//! its recent activity, whether partial salvage is combined, a search across mules and the mules
//! others share with the character.
//! Every `/mule` command shares one five-second wait on DreamWeave, so the window sends them
//! [`GAP`] apart, the player's own first ([`Mule::say`]).

use std::collections::VecDeque;
use std::sync::LazyLock;

use pyreal_primitives::ObjectId;
use regex::Regex;
use serde::{Deserialize, Serialize};

/// The shortest time between two `/mule` commands, in seconds: DreamWeave's wait and a little.
pub const GAP: f64 = 5.5;

/// How long a search of every vault waits for its answer, in seconds.
pub const SEARCH_GIVE_UP: f64 = 10.0;

/// Where the mule opens its storage, as DreamWeave's own refusal names it, when the window has
/// not heard it.
pub const SUMMON_AREA: &str =
    "the Marketplace, the Town Network, the Drift Network or a housing settlement";

/// The Summon Mule button's tooltip, with the storage's area as DreamWeave last named it.
#[must_use]
pub fn summon_tip(area: Option<&str>) -> Vec<String> {
    let area = area.unwrap_or(SUMMON_AREA);
    vec![
        "Brings your mule to you.".to_owned(),
        format!("In {area} it opens its storage."),
        "Anywhere else it follows you and fights. Arenas, battlegrounds and trials refuse it."
            .to_owned(),
    ]
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

static ENTRIES: LazyLock<Regex> = LazyLock::new(|| re(r"^Vault: ([\d,]+) of ([\d,]+) entries\."));
static UPGRADED: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^\[MULE\] Upgrade #\d+ purchased\. Your account vault now holds up to ([\d,]+) entries\.")
});
static GRANT_ROW: LazyLock<Regex> =
    LazyLock::new(|| re(r"^  (\S.*) \((deposit only|deposit and withdraw)\)$"));
static LOG_ROW: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^  (\d{4})-(\d\d)-(\d\d) (\d\d):(\d\d):(\d\d)Z (.+?) (Deposit|Withdraw|Grant|Revoke|Return|Barrel|Restore|Fold|Combine)(?: (.*))?$",
    )
});
static SALVAGE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Auto-combine of partial salvage is (?:now )?(ON|OFF) for your vault\."));
static FILTER: LazyLock<Regex> =
    LazyLock::new(|| re(r#"^Vault filter "(.*)": ([\d,]+) of ([\d,]+) entries shown\.$"#));
static GRANTED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(\S.*?) may now deposit to (and withdraw from )?your vault\."));
static REVOKED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(\S.*?) no longer has access to your vault\.$"));
static SHARED_WITH_YOU: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(\S.*?) has shared their vault with you - use /mule .+ to open it\. You may (deposit only|deposit and withdraw)\.$",
    )
});
static GROUP: LazyLock<Regex> = LazyLock::new(|| re(r"^(\S.*): (\d+) match\(es\)$"));
static LOADING: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(\S.*): still loading - try again in a moment\.$"));
static MORE: LazyLock<Regex> = LazyLock::new(|| re(r"^  \+(\d+) more"));
static HIT: LazyLock<Regex> = LazyLock::new(|| re(r"^  (\S.*?)(?: x(\d+))?$"));
static TOTAL: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d+) match\(es\) in (\d+) mule\(s\)\.$"));
static NO_MATCH: LazyLock<Regex> =
    LazyLock::new(|| re(r#"^No matches for ".*" in (\d+) mule\(s\)\.$"#));
static AREA: LazyLock<Regex> =
    LazyLock::new(|| re(r"^You can only summon your vault vendor in (.+)\.$"));

const ACCESS_HEAD: &str = "Your vault is shared with:";
const ACCESS_NONE: &str = "You have not shared your vault with anyone.";
const LOG_HEAD: &str = "Recent vault activity:";
const LOG_NONE: &str = "There is no recent activity on your vault.";
const FILTER_CLEARED: &str = "Vault filter cleared.";
const DEPARTS: &str = "Your vault vendor departs.";
const SEARCH_NOTES: [&str; 4] = [
    "Shared mules are unavailable right now - showing your mule only.",
    "Search stopped early - try a narrower pattern.",
    "Showing the first ",
    "Searched the first ",
];
/// DreamWeave's refusals of a `/mule` command, by how they start.
const REFUSALS: [&str; 14] = [
    "Your vault is unavailable",
    "Your vault is still loading",
    "Your vault settings are unavailable",
    "You have used a vault command too recently",
    "You have summoned your vault vendor too recently",
    "You can only summon your vault vendor in ",
    "You cannot summon your vault vendor",
    "Couldn't summon your vault vendor",
    "You do not have permission to use this vault",
    "You do not have permission to withdraw from this vault",
    "No vault vendor is summoned",
    "A player name is one argument",
    "Usage: /mule",
    "[MULE] ",
];
/// Refusals the game gives other commands too: the vault's only just after a `/mule` command.
const SHARED_REFUSALS: [&str; 2] = ["You are too busy.", "You can't do that while in the air."];

/// How long after a `/mule` command a refusal the game shares with other commands is the vault's.
const SHARED_REFUSAL_SECONDS: f64 = 3.0;

/// Words that make a mule line not read before (the fighting mule's) a refusal.
const REFUSING: [&str; 6] = [
    "cannot",
    "can't",
    "can only",
    "not allowed",
    "too recently",
    "must wait",
];

/// A number the server writes with thousands' commas.
fn number(text: &str) -> Option<u32> {
    text.replace(',', "").parse().ok()
}

/// Whether `line` is one of DreamWeave's refusals of a `/mule` command.
#[must_use]
pub fn refusal(line: &str) -> bool {
    let line = line.trim();
    REFUSALS.iter().any(|r| line.starts_with(r))
}

/// Whether `line` is a refusal the game gives other commands too.
fn shared_refusal(line: &str) -> bool {
    SHARED_REFUSALS.contains(&line) || line.ends_with(" is not a known character.")
}

/// A name as `/mule` takes it: one argument, quoted when it has a space.
#[must_use]
pub fn arg(name: &str) -> String {
    let name = name.trim().replace('"', "");
    if name.contains(char::is_whitespace) {
        format!("\"{name}\"")
    } else {
        name
    }
}

/// Words for `/mule search`, which takes no double quotes.
#[must_use]
pub fn pattern(text: &str) -> String {
    text.replace('"', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether one who can use a vault may also take things out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    DepositOnly,
    Withdraw,
}

impl Level {
    fn of(words: &str) -> Self {
        if words == "deposit and withdraw" {
            Self::Withdraw
        } else {
            Self::DepositOnly
        }
    }

    /// The level in words.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::DepositOnly => "Deposit only",
            Self::Withdraw => "Deposit and withdraw",
        }
    }
}

/// A character the vault is shared with, or the owner of a vault shared with this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    pub name: String,
    /// Not known for a vault learned of from a search.
    pub level: Option<Level>,
}

/// One row of `/mule log`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// When, in seconds since 1970.
    pub at: i64,
    pub who: String,
    /// DreamWeave's word: Deposit, Withdraw, Grant, Revoke, Return, Barrel, Restore, Fold or
    /// Combine.
    pub action: String,
    /// The item or character, and the count or level DreamWeave wrote after it.
    pub what: String,
    pub count: String,
}

impl Activity {
    /// What happened, in plain words.
    #[must_use]
    pub fn verb(&self) -> &str {
        match self.action.as_str() {
            "Deposit" => "Stored",
            "Withdraw" => "Took out",
            "Grant" => "Shared",
            "Revoke" => "Removed",
            "Return" => "Returned",
            "Barrel" => "Barreled",
            "Restore" => "Restored",
            "Fold" => "Merged",
            "Combine" => "Combined",
            other => other,
        }
    }
}

/// One vault's part of a search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// DreamWeave's label: `Your mule`, `<name>'s mule` or `A shared mule`.
    pub label: String,
    pub total: u32,
    pub hits: Vec<(String, u32)>,
    pub more: u32,
    pub loading: bool,
}

impl Found {
    /// The owner whose vault this is, when it is another's and named.
    #[must_use]
    pub fn owner(&self) -> Option<&str> {
        self.label.strip_suffix("'s mule")
    }
}

/// A search's answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    pub vaults: Vec<Found>,
    /// DreamWeave's closing line, and its notes.
    pub summary: Option<String>,
    pub notes: Vec<String>,
}

/// Which answer the lines coming now belong to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Reading {
    #[default]
    Nothing,
    Access,
    Log,
    Search,
}

/// What a search looks through.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Every,
    Mine,
    One,
}

/// The vault as DreamWeave last told it.
#[derive(Debug, Clone, Default)]
pub struct Mule {
    pub used: Option<u32>,
    pub cap: Option<u32>,
    pub salvage: Option<bool>,
    /// Who the vault is shared with; `None` until read.
    pub access: Option<Vec<Share>>,
    /// The vaults others share with this character, as told or found.
    pub shared: Vec<Share>,
    /// The recent activity; `None` until read.
    pub log: Option<Vec<Activity>>,
    pub search: Option<Search>,
    /// The open vault's filter and what it shows: `(words, shown, total)`.
    pub filter: Option<(String, u32, u32)>,
    /// The owner of the vault vendor open now.
    pub open: Option<String>,
    /// Where DreamWeave lets the vault be summoned, once a refusal named it.
    pub area: Option<String>,
    /// DreamWeave's last answer to something the window did, and whether it refused.
    pub said: Option<(String, bool)>,
    /// When the access list, the log and the setting were read.
    pub access_at: Option<f64>,
    pub log_at: Option<f64>,
    reading: Reading,
    /// Commands the player asked for, waiting for DreamWeave's wait to pass.
    pub queue: VecDeque<String>,
    /// When the last `/mule` command went.
    pub last: Option<f64>,
    /// The Mule page's view and its form.
    pub view: usize,
    pub filter_text: String,
    pub search_text: String,
    pub scope: Scope,
    pub owner_text: String,
    pub share_name: String,
    pub share_withdraw: bool,
    /// The search the next quiet ask sends.
    pub search_command: Option<String>,
    /// A character whose access is asked to be removed: the question is up.
    pub removing: Option<String>,
    pub log_scroll: f32,
    pub search_scroll: f32,
    /// The page's controls drawn this frame, by name, and where.
    pub controls: Vec<(String, crate::draw::Rect)>,
}

impl Mule {
    /// One server line, as sent (rows start with two spaces); whether it was the vault's.
    pub fn hear(&mut self, raw: &str, now: f64) -> bool {
        let line = raw.trim_end();
        let row = line.starts_with("  ");
        let text = line.trim();
        if text.is_empty() {
            return false;
        }
        // Rows belong to the answer being read.
        if row {
            match self.reading {
                Reading::Access => {
                    if let Some(c) = GRANT_ROW.captures(line) {
                        let share = Share {
                            name: c[1].to_owned(),
                            level: Some(Level::of(&c[2])),
                        };
                        self.access.get_or_insert_with(Vec::new).push(share);
                        return true;
                    }
                }
                Reading::Log => {
                    if let Some(a) = activity(line) {
                        self.log.get_or_insert_with(Vec::new).push(a);
                        return true;
                    }
                }
                Reading::Search => {
                    let Some(found) = self.search.as_mut().and_then(|s| s.vaults.last_mut()) else {
                        return false;
                    };
                    if let Some(c) = MORE.captures(line) {
                        found.more = c[1].parse().unwrap_or(0);
                        return true;
                    }
                    if let Some(c) = HIT.captures(line) {
                        let count = c.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(1);
                        found.hits.push((c[1].to_owned(), count));
                        return true;
                    }
                }
                Reading::Nothing => {}
            }
            return false;
        }
        self.reading = Reading::Nothing;
        if let Some(c) = ENTRIES.captures(text) {
            self.used = number(&c[1]);
            self.cap = number(&c[2]);
            return true;
        }
        if let Some(c) = UPGRADED.captures(text) {
            self.cap = number(&c[1]);
            self.said = Some((text.to_owned(), false));
            return true;
        }
        if text == ACCESS_HEAD || text == ACCESS_NONE {
            self.access = Some(Vec::new());
            self.access_at = Some(now);
            if text == ACCESS_HEAD {
                self.reading = Reading::Access;
            }
            return true;
        }
        if text == LOG_HEAD || text == LOG_NONE {
            self.log = Some(Vec::new());
            self.log_at = Some(now);
            if text == LOG_HEAD {
                self.reading = Reading::Log;
            }
            return true;
        }
        if let Some(c) = SALVAGE.captures(text) {
            self.salvage = Some(&c[1] == "ON");
            if text.contains(" now ") {
                self.said = Some((text.to_owned(), false));
            }
            return true;
        }
        if let Some(c) = FILTER.captures(text) {
            self.filter = Some((
                c[1].to_owned(),
                number(&c[2]).unwrap_or(0),
                number(&c[3]).unwrap_or(0),
            ));
            return true;
        }
        if text == FILTER_CLEARED {
            self.filter = None;
            return true;
        }
        if text == DEPARTS {
            self.open = None;
            self.filter = None;
            return true;
        }
        if let Some(c) = GRANTED.captures(text) {
            let level = if c.get(2).is_some() {
                Level::Withdraw
            } else {
                Level::DepositOnly
            };
            self.set_access(&c[1], Some(level));
            self.said = Some((text.to_owned(), false));
            return true;
        }
        if let Some(c) = REVOKED.captures(text) {
            self.set_access(&c[1], None);
            self.said = Some((text.to_owned(), false));
            return true;
        }
        if let Some(c) = SHARED_WITH_YOU.captures(text) {
            self.learn_shared(&c[1], Some(Level::of(&c[2])));
            return true;
        }
        if let Some(c) = GROUP.captures(text) {
            let s = self.search_part(true);
            s.vaults.push(Found {
                label: c[1].to_owned(),
                total: c[2].parse().unwrap_or(0),
                ..Found::default()
            });
            self.reading = Reading::Search;
            if let Some(owner) = c[1].strip_suffix("'s mule").map(str::to_owned) {
                self.learn_shared(&owner, None);
            }
            return true;
        }
        if let Some(c) = LOADING.captures(text) {
            self.search_part(true).vaults.push(Found {
                label: c[1].to_owned(),
                loading: true,
                ..Found::default()
            });
            return true;
        }
        if TOTAL.is_match(text) || NO_MATCH.is_match(text) {
            self.search_part(false).summary = Some(text.to_owned());
            return true;
        }
        if SEARCH_NOTES.iter().any(|n| text.starts_with(n)) {
            // Only the note that shared vaults are unavailable comes before the vaults.
            let starts = text == SEARCH_NOTES[0];
            self.search_part(starts).notes.push(text.to_owned());
            return true;
        }
        if let Some(c) = AREA.captures(text) {
            self.area = Some(c[1].to_owned());
        }
        let just_sent = self.last.is_some_and(|t| now - t <= SHARED_REFUSAL_SECONDS);
        if refusal(text) || (just_sent && shared_refusal(text)) {
            self.said = Some((text.to_owned(), true));
            return true;
        }
        // The fighting mule's answers (`/mule` outside town, `/mule dismiss`) are not known word
        // for word: a line about the mule just after a `/mule` command is shown as said.
        let lower = text.to_lowercase();
        if just_sent && lower.contains("mule") && !lower.contains("/mule") {
            let refused = REFUSING.iter().any(|w| lower.contains(w));
            self.said = Some((text.to_owned(), refused));
            return true;
        }
        false
    }

    /// The search being read; a new one when `starts` and the last has closed.
    fn search_part(&mut self, starts: bool) -> &mut Search {
        if starts && self.search.as_ref().is_some_and(|s| s.summary.is_some()) {
            self.search = None;
        }
        self.search.get_or_insert_with(Search::default)
    }

    /// A search was sent: its answer replaces the last.
    pub fn searching(&mut self) {
        self.search = None;
        self.search_scroll = 0.0;
    }

    fn set_access(&mut self, name: &str, level: Option<Level>) {
        let Some(list) = self.access.as_mut() else {
            return;
        };
        let at = list.iter().position(|s| s.name.eq_ignore_ascii_case(name));
        match (at, level) {
            (Some(i), Some(l)) => list[i].level = Some(l),
            (None, Some(l)) => list.push(Share {
                name: name.to_owned(),
                level: Some(l),
            }),
            (Some(i), None) => {
                list.remove(i);
            }
            (None, None) => {}
        }
    }

    fn learn_shared(&mut self, name: &str, level: Option<Level>) {
        match self
            .shared
            .iter_mut()
            .find(|s| s.name.eq_ignore_ascii_case(name))
        {
            Some(s) => s.level = level.or(s.level),
            None => self.shared.push(Share {
                name: name.to_owned(),
                level,
            }),
        }
    }

    /// A vendor's note: `<owner>'s Vault[0x...]: BuyRate: ...` says whose vault opened.
    pub fn vendor_line(&mut self, text: &str) {
        let Some((head, _)) = text.split_once("]: BuyRate: ") else {
            return;
        };
        let Some((name, _)) = head.rsplit_once("[0x") else {
            return;
        };
        if let Some(owner) = name.strip_suffix("'s Vault") {
            self.open = Some(owner.to_owned());
        }
    }

    /// Send `command` when DreamWeave's wait has passed.
    pub fn say(&mut self, command: String) {
        if !self.queue.contains(&command) {
            self.queue.push_back(command);
        }
    }

    /// Whether a `/mule` command may go at `now`.
    #[must_use]
    pub fn ready(&self, now: f64) -> bool {
        self.last.is_none_or(|t| now - t >= GAP)
    }

    /// The player's next command at `now`, when one may go.
    pub fn next_said(&mut self, now: f64) -> Option<String> {
        if !self.ready(now) {
            return None;
        }
        let c = self.queue.pop_front()?;
        self.last = Some(now);
        Some(c)
    }

    /// Whether the page's buttons wait: a command is queued or DreamWeave's wait has not passed.
    #[must_use]
    pub fn waiting(&self, now: f64) -> bool {
        !self.queue.is_empty() || !self.ready(now)
    }
}

/// The name every Beast Effigy starts with: blank it is just this, attuned it is
/// `Beast Effigy (Tusker)`, and full `Beast Effigy of the Tusker`.
pub const EFFIGY: &str = "Beast Effigy";

/// Where a Beast Effigy stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EffigyState {
    /// Full: worn, it gives the mule its monster's body.
    Full,
    /// Attuned to a kind of monster and filling with its kills.
    Filling,
    /// Not attuned yet: used on a monster, it takes that kind.
    Blank,
}

/// A Beast Effigy the character carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effigy {
    pub id: ObjectId,
    /// The kind of monster it is attuned to.
    pub monster: Option<String>,
    /// The kills it holds and the most it holds, as its structure says.
    pub slain: Option<(u32, u32)>,
    pub state: EffigyState,
}

impl Effigy {
    /// The item `id` named `name` with structure `slain`, when it is a Beast Effigy.
    #[must_use]
    pub fn of(id: ObjectId, name: &str, slain: Option<(u32, u32)>) -> Option<Self> {
        let rest = name.trim().strip_prefix(EFFIGY)?;
        let slain = slain.filter(|(_, most)| *most > 0);
        let filled = slain.is_some_and(|(n, most)| n >= most);
        let (monster, state) = if rest.is_empty() {
            (None, EffigyState::Blank)
        } else if let Some(m) = rest.strip_prefix(" of the ") {
            (Some(m), EffigyState::Full)
        } else {
            let m = rest.strip_prefix(" (").and_then(|r| r.strip_suffix(')'))?;
            let state = if filled {
                EffigyState::Full
            } else {
                EffigyState::Filling
            };
            (Some(m), state)
        };
        Some(Self {
            id,
            monster: monster.map(str::to_owned),
            slain,
            state,
        })
    }

    /// What it says on the Form view: "12 of 50 slain", "Full" or "Blank".
    #[must_use]
    pub fn status(&self) -> String {
        match (self.state, self.slain) {
            (EffigyState::Full, _) => "Full".to_owned(),
            (EffigyState::Blank, _) => "Blank".to_owned(),
            (EffigyState::Filling, Some((n, most))) => format!("{n} of {most} slain"),
            (EffigyState::Filling, None) => "Filling".to_owned(),
        }
    }

    /// How full it is, 0 to 1.
    #[must_use]
    pub fn share(&self) -> f32 {
        match (self.state, self.slain) {
            (EffigyState::Full, _) => 1.0,
            #[allow(clippy::cast_precision_loss)]
            (_, Some((n, most))) => (n as f32 / most as f32).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}

/// The Beast Effigies among `items`: full first, then the fullest filling, then blank.
pub fn effigies<'a>(items: impl Iterator<Item = &'a crate::ui::game::Item>) -> Vec<Effigy> {
    let mut found: Vec<Effigy> = items
        .filter_map(|i| {
            let slain = i
                .decoration
                .as_ref()
                .map(|d| (d.structure, d.max_structure));
            Effigy::of(i.id, &i.name, slain)
        })
        .collect();
    found.sort_by(|a, b| {
        a.state
            .cmp(&b.state)
            .then(b.share().total_cmp(&a.share()))
            .then(a.monster.cmp(&b.monster))
    });
    found
}

/// A `/mule log` row, as sent.
#[must_use]
pub fn activity(line: &str) -> Option<Activity> {
    let c = LOG_ROW.captures(line)?;
    let n = |i: usize| c[i].parse::<i64>().ok();
    let days = days_from_civil(n(1)?, n(2)?, n(3)?);
    let at = days * 86_400 + n(4)? * 3600 + n(5)? * 60 + n(6)?;
    let detail = c.get(9).map_or("", |m| m.as_str()).trim();
    let (what, count) = split_detail(&c[8], detail);
    Some(Activity {
        at,
        who: c[7].to_owned(),
        action: c[8].to_owned(),
        what,
        count,
    })
}

/// A log row's detail cut into the item and what DreamWeave wrote after it.
fn split_detail(action: &str, detail: &str) -> (String, String) {
    if let Some((what, rest)) = detail.rsplit_once(" (") {
        let inner = rest.trim_end_matches(')');
        let count = match (action, inner) {
            ("Combine", i) if i.starts_with("combined away x") => {
                format!("{} out", &i["combined away x".len()..])
            }
            ("Combine", i) if i.starts_with("combined into x") => {
                format!("{} in", &i["combined into x".len()..])
            }
            (_, i) => i.to_owned(),
        };
        return (what.to_owned(), count);
    }
    if let Some((what, n)) = detail.rsplit_once(" x") {
        if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
            return (what.to_owned(), n.to_owned());
        }
    }
    (detail.to_owned(), String::new())
}

/// When `at` (seconds since 1970) was, in local time `offset` seconds from UTC, beside `now`:
/// `Today 3:44 PM`, `Yesterday 9:00 AM`, else the day, `Dec 15`.
#[must_use]
pub fn when(at: i64, now: i64, offset: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (local, today) = (at + offset, now + offset);
    let (day, today) = (local.div_euclid(86_400), today.div_euclid(86_400));
    let clock = || {
        let s = local.rem_euclid(86_400);
        let (h, m) = (s / 3600, s / 60 % 60);
        let half = if h < 12 { "AM" } else { "PM" };
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        format!("{h12}:{m:02} {half}")
    };
    match today - day {
        0 => format!("Today {}", clock()),
        1 => format!("Yesterday {}", clock()),
        _ => {
            let (_, m, d) = crate::chat_settings::civil_date(day);
            let month = MONTHS[usize::try_from(m.saturating_sub(1)).unwrap_or(0).min(11)];
            format!("{month} {d}")
        }
    }
}

/// The days from 1970-01-01 to the civil date `y-m-d`.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Whether `line` (as sent) is part of `/mule access`'s answer, and whether it is the whole.
#[must_use]
pub fn access_reply(line: &str) -> Option<bool> {
    let t = line.trim();
    if t == ACCESS_NONE || refusal(t) {
        return Some(true);
    }
    (t == ACCESS_HEAD || GRANT_ROW.is_match(line.trim_end())).then_some(false)
}

/// Whether `line` is part of `/mule log`'s answer, and whether it is the whole.
#[must_use]
pub fn log_reply(line: &str) -> Option<bool> {
    let t = line.trim();
    if t == LOG_NONE || refusal(t) {
        return Some(true);
    }
    (t == LOG_HEAD || LOG_ROW.is_match(line.trim_end())).then_some(false)
}

/// Whether `line` answers `/mule autosalvage`.
#[must_use]
pub fn salvage_reply(line: &str) -> Option<bool> {
    let t = line.trim();
    (SALVAGE.is_match(t) || refusal(t)).then_some(true)
}

/// Whether `line` is part of a search's answer, and whether it is the whole.
#[must_use]
pub fn search_reply(line: &str) -> Option<bool> {
    let raw = line.trim_end();
    let t = raw.trim();
    if TOTAL.is_match(t) || NO_MATCH.is_match(t) || refusal(t) || FILTER.is_match(t) {
        return Some(true);
    }
    let part = GROUP.is_match(t)
        || LOADING.is_match(t)
        || SEARCH_NOTES.iter().any(|n| t.starts_with(n))
        || (raw.starts_with("  ") && !t.is_empty());
    part.then_some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(lines: &[&str]) -> Mule {
        let mut m = Mule::default();
        for l in lines {
            m.hear(l, 1.0);
        }
        m
    }

    #[test]
    fn a_summon_says_how_full_the_vault_is_and_an_upgrade_raises_its_room() {
        let mut m = heard(&[
            "Your vault vendor is fetching your goods.",
            "Vault: 72 of 1000 entries. A whole stack of one item counts as a single entry, however many units it holds.",
            "Type /mule help for sharing, access and log options.",
        ]);
        assert_eq!((m.used, m.cap), (Some(72), Some(1000)));
        m.hear(
            "[MULE] Upgrade #2 purchased. Your account vault now holds up to 1,200 entries. Next upgrade: 60 MMD.",
            2.0,
        );
        assert_eq!(m.cap, Some(1200));
        assert!(m.said.as_ref().is_some_and(|(_, refused)| !refused));
        m.hear("[MULE] Upgrade #3 costs 60 MMD (15,000,000 pyreals), and your bank holds 2 pyreals. Use /bank deposit notes to bank the Trade Notes you are carrying.", 3.0);
        assert!(m.said.as_ref().is_some_and(|(_, refused)| *refused));
    }

    #[test]
    fn the_access_list_is_read_row_by_row_and_changes_follow_grants_and_revokes() {
        let mut m = heard(&[
            "Your vault is shared with:",
            "  Ethangar (deposit and withdraw)",
            "  Dark Anarchy (deposit only)",
        ]);
        let names: Vec<_> = m
            .access
            .as_ref()
            .unwrap()
            .iter()
            .map(|s| (s.name.as_str(), s.level))
            .collect();
        assert_eq!(
            names,
            [
                ("Ethangar", Some(Level::Withdraw)),
                ("Dark Anarchy", Some(Level::DepositOnly))
            ]
        );
        // A row with no header before it is not the list's.
        m.hear("You hit the drudge for 12 points of damage!", 2.0);
        assert!(!m.hear("  Borin (deposit only)", 2.0));
        m.hear("Dark Anarchy may now deposit to and withdraw from your vault. This grant covers only that character.", 3.0);
        m.hear("Ethangar no longer has access to your vault.", 4.0);
        let a = m.access.as_ref().unwrap();
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].level, Some(Level::Withdraw));
        m.hear("You have not shared your vault with anyone.", 5.0);
        assert!(m.access.as_ref().unwrap().is_empty());
    }

    #[test]
    fn the_log_reads_its_times_people_and_items() {
        let m = heard(&[
            "Recent vault activity:",
            "  2026-12-18 15:44:50Z Ethanbow Withdraw Pyreal Mote x6",
            "  2026-12-18 15:26:01Z (vault fold) Combine Salvaged Steel (combined into x1)",
            "  2026-12-17 09:00:00Z Dark Anarchy Grant Borin (deposit only)",
            "  2026-12-17 08:00:00Z Ethanbow Revoke Borin",
        ]);
        let log = m.log.as_ref().unwrap();
        assert_eq!(log.len(), 4);
        assert_eq!(log[0].at, 1_797_608_690);
        assert_eq!(
            (
                log[0].who.as_str(),
                log[0].verb(),
                log[0].what.as_str(),
                log[0].count.as_str()
            ),
            ("Ethanbow", "Took out", "Pyreal Mote", "6")
        );
        assert_eq!(
            (
                log[1].who.as_str(),
                log[1].what.as_str(),
                log[1].count.as_str()
            ),
            ("(vault fold)", "Salvaged Steel", "1 in")
        );
        assert_eq!(
            (log[2].who.as_str(), log[2].verb(), log[2].count.as_str()),
            ("Dark Anarchy", "Shared", "deposit only")
        );
        assert_eq!((log[3].what.as_str(), log[3].count.as_str()), ("Borin", ""));
        assert!(heard(&["There is no recent activity on your vault."])
            .log
            .is_some_and(|l| l.is_empty()));
    }

    #[test]
    fn a_time_reads_as_today_yesterday_or_its_day_in_local_time() {
        let at = 1_797_608_690; // 2026-12-18 15:44:50 UTC
        let pst = -8 * 3600;
        assert_eq!(when(at, at + 600, pst), "Today 7:44 AM");
        assert_eq!(when(at, at + 86_400, 0), "Yesterday 3:44 PM");
        assert_eq!(when(at, at + 5 * 86_400, 0), "Dec 18");
        assert_eq!(when(at - 14 * 3600 - 2700, at, 0), "Today 12:59 AM");
    }

    #[test]
    fn a_search_across_vaults_is_grouped_and_teaches_the_vaults_shared_with_you() {
        let m = heard(&[
            "Your mule: 3 match(es)",
            "  Armoredillo Hide x12",
            "  Ancient Armoredillo Hide x3",
            "  Armoredillo Spine",
            "Dark Anarchy's mule: 14 match(es)",
            "  Armoredillo Hide x220",
            "  +13 more - /mule search \"Dark Anarchy\" armoredillo",
            "Borin's mule: still loading - try again in a moment.",
            "17 match(es) in 2 mule(s).",
        ]);
        let s = m.search.as_ref().unwrap();
        assert_eq!(s.vaults.len(), 3);
        assert_eq!(s.vaults[0].hits[2], ("Armoredillo Spine".to_owned(), 1));
        assert_eq!(
            (s.vaults[1].owner(), s.vaults[1].more),
            (Some("Dark Anarchy"), 13)
        );
        assert!(s.vaults[2].loading);
        assert_eq!(s.summary.as_deref(), Some("17 match(es) in 2 mule(s)."));
        let shared: Vec<_> = m.shared.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(shared, ["Dark Anarchy"]);
    }

    #[test]
    fn a_vault_shared_with_you_is_learned_and_the_open_vault_is_known() {
        let mut m = heard(&["Dark Anarchy has shared their vault with you - use /mule \"Dark Anarchy\" to open it. You may deposit only."]);
        assert_eq!(
            m.shared,
            [Share {
                name: "Dark Anarchy".into(),
                level: Some(Level::DepositOnly)
            }]
        );
        m.vendor_line("Ethanbow's Vault[0x800DA672]: BuyRate: 0% SellRate: 0% MaxValue: 2,147,483,647 Buy: Disabled Sell: Disabled");
        assert_eq!(m.open.as_deref(), Some("Ethanbow"));
        m.hear("Vault filter \"sword\": 12 of 72 entries shown.", 2.0);
        assert_eq!(m.filter, Some(("sword".into(), 12, 72)));
        m.hear("Your vault vendor departs.", 3.0);
        assert_eq!((m.open.as_deref(), m.filter.as_ref()), (None, None));
    }

    #[test]
    fn a_refusal_is_told_and_names_where_the_vault_can_be_summoned() {
        let m = heard(&["You can only summon your vault vendor in the Marketplace."]);
        assert_eq!(m.area.as_deref(), Some("the Marketplace"));
        assert!(m.said.as_ref().is_some_and(|(_, r)| *r));
        let m = heard(&["Auto-combine of partial salvage is OFF for your vault."]);
        assert_eq!((m.salvage, m.said.is_some()), (Some(false), false));
        assert!(!heard(&["You hit the drudge."]).said.is_some());
        // The game's own refusals are the vault's only just after a `/mule` command.
        assert!(heard(&["You are too busy."]).said.is_none());
        let mut m = Mule {
            last: Some(0.0),
            ..Mule::default()
        };
        m.hear("You are too busy.", 1.0);
        assert!(m.said.is_some());
    }

    #[test]
    fn beast_effigies_are_known_by_name_and_say_how_full_they_are() {
        let id = ObjectId(7);
        let blank = Effigy::of(id, "Beast Effigy", Some((0, 50))).unwrap();
        assert_eq!(
            (blank.state, blank.monster.as_deref(), blank.status()),
            (EffigyState::Blank, None, "Blank".into())
        );
        let filling = Effigy::of(id, "Beast Effigy (Tusker Guard)", Some((12, 50))).unwrap();
        assert_eq!(filling.state, EffigyState::Filling);
        assert_eq!(filling.monster.as_deref(), Some("Tusker Guard"));
        assert_eq!(filling.status(), "12 of 50 slain");
        assert!((filling.share() - 0.24).abs() < 1e-6);
        let full = Effigy::of(id, "Beast Effigy of the Bokrok Lugian", Some((0, 0))).unwrap();
        assert_eq!(
            (full.state, full.monster.as_deref()),
            (EffigyState::Full, Some("Bokrok Lugian"))
        );
        // Full by its count before its new name comes.
        let counted = Effigy::of(id, "Beast Effigy (Tusker)", Some((50, 50))).unwrap();
        assert_eq!(counted.state, EffigyState::Full);
        for other in ["Beast Effigyx", "Mana Stone", "Beast Effigy Fragment"] {
            assert_eq!(Effigy::of(id, other, None), None, "{other}");
        }
    }

    #[test]
    fn a_line_about_the_mule_just_after_a_mule_command_is_shown_as_said() {
        let mut m = Mule {
            last: Some(0.0),
            ..Mule::default()
        };
        assert!(m.hear("Your mule cannot come here.", 1.0));
        assert_eq!(m.said, Some(("Your mule cannot come here.".into(), true)));
        assert!(m.hear("Your mule trots off.", 2.0));
        assert_eq!(m.said, Some(("Your mule trots off.".into(), false)));
        // The help hint is not an answer, and nothing is long after the command.
        assert!(!m.hear("Type /mule help for sharing, access and log options.", 2.5));
        assert!(!m.hear("Someone's mule waves.", 10.0));
        assert_eq!(
            m.said.as_ref().map(|s| s.0.as_str()),
            Some("Your mule trots off.")
        );
    }

    #[test]
    fn commands_wait_for_dreamweaves_gap_and_names_and_words_are_made_safe() {
        let mut m = Mule::default();
        m.say("/mule".into());
        m.say("/mule access".into());
        m.say("/mule".into());
        assert_eq!(m.next_said(0.0).as_deref(), Some("/mule"));
        assert_eq!(m.next_said(5.0), None, "DreamWeave's wait");
        assert!(m.waiting(5.0));
        assert_eq!(m.next_said(5.6).as_deref(), Some("/mule access"));
        assert_eq!(m.next_said(20.0), None);
        assert!(!m.waiting(20.0));
        assert_eq!(arg("Dark Anarchy"), "\"Dark Anarchy\"");
        assert_eq!(arg(" Borin "), "Borin");
        assert_eq!(pattern("  \"ancient\"   hide "), "ancient hide");
    }

    #[test]
    fn the_quiet_asks_know_their_answers() {
        assert_eq!(access_reply("Your vault is shared with:"), Some(false));
        assert_eq!(access_reply("  Borin (deposit only)"), Some(false));
        assert_eq!(
            access_reply("You have not shared your vault with anyone."),
            Some(true)
        );
        assert_eq!(
            access_reply("Borin (deposit only)"),
            None,
            "a row starts with two spaces"
        );
        assert_eq!(
            log_reply("  2026-12-17 08:00:00Z Ethanbow Revoke Borin"),
            Some(false)
        );
        assert_eq!(
            log_reply("You have used a vault command too recently. Try again in a few seconds."),
            Some(true)
        );
        assert_eq!(
            salvage_reply("Auto-combine of partial salvage is ON for your vault."),
            Some(true)
        );
        assert_eq!(search_reply("  Armoredillo Hide x12"), Some(false));
        assert_eq!(
            search_reply("No matches for \"x\" in 1 mule(s)."),
            Some(true)
        );
        assert_eq!(search_reply("You hit the drudge."), None);
    }
}
