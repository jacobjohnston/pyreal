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

/// How long after a full effigy is used the mule's form is read back, in seconds.
pub const SWAP_SETTLE: f64 = 1.5;
/// How long after a read-back that settled nothing the form is read once more, in seconds.
const SWAP_AGAIN: f64 = 10.0;

/// How long the storage's rows hold before they are kept, in seconds: a filter's line can come
/// just after the rows it filters.
pub const SETTLE: f64 = 0.5;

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
/// The level, then the experience to the next or why the mule earns none.
static STATUS_LEVEL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^Your (.+?) mule is level ([\d,]+)(?: \(([\d,]+) XP to level ([\d,]+)\)|(, its highest level)|(, as high as your highest-level character\b.*|\. It earns no more XP\b.*?(?: passes level ([\d,]+))?))?\.?$",
    )
});
static LEVELLED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Your mule has reached level ([\d,]+)\.?$"));
static STATUS_BONUS: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^Mule bonus for your account: \+([\d,]+) vault entries, \+([\d,]+) market listings(?: \(highest mule level ([\d,]+)\))?\.?$",
    )
});
static STATUS_RECORD: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Monster kills: ([\d,]+)\. Mule duel wins: ([\d,]+)\.?$"));
/// The mule died to another player's mule, which turns its duels off for a time.
static SLAIN: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^Your mule was slain by another player's mule\. Mule kill is OFF for ([\d,]+) (second|minute|hour)s?:",
    )
});
/// What `/mk off` and `/mk on` answer.
static DUELS_OFF: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Mule kill OFF for ([\d,]+) (second|minute|hour)s? more:"));
const DUELS_ON: &str = "Mule kill ON:";
static RECOVERING: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^Your mule is still recovering\. Try again in ([\d,]+) (second|minute|hour)s?\.")
});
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
/// What a full effigy's refusal ends with: the form is kept though the mule was not summoned.
const FORM_SAVED: &str = "The form is saved and your mule will wear it at your next /mule.";
/// What using a full effigy prints, before its monster.
const USING_EFFIGY: &str = "Using the Beast Effigy of the ";
/// The `/mule` commands that summon no mule; a bare `/mule` and `/mule <owner>` do.
const NO_SUMMON: [&str; 15] = [
    "access",
    "autosalvage",
    "deposit",
    "dismiss",
    "element",
    "filter",
    "grant",
    "help",
    "log",
    "revoke",
    "role",
    "search",
    "status",
    "upgrade",
    "withdraw",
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

/// The seconds of a time DreamWeave writes as a number and its unit.
fn seconds(c: &regex::Captures<'_>) -> u64 {
    let unit = match &c[2] {
        "hour" => 3600,
        "minute" => 60,
        _ => 1,
    };
    u64::from(number(&c[1]).unwrap_or(0)) * unit
}

/// Whether `line` is one of DreamWeave's refusals of a `/mule` command, and not an effigy's.
#[must_use]
pub fn refusal(line: &str) -> bool {
    let line = line.trim();
    !line.ends_with(FORM_SAVED) && REFUSALS.iter().any(|r| line.starts_with(r))
}

/// Whether the command `text` is a `/mule` that summons a mule.
fn summons(text: &str) -> bool {
    let mut words = text.split_whitespace();
    words
        .next()
        .is_some_and(|w| w.eq_ignore_ascii_case("/mule") || w.eq_ignore_ascii_case("@mule"))
        && words
            .next()
            .is_none_or(|w| !NO_SUMMON.iter().any(|n| w.eq_ignore_ascii_case(n)))
}

/// Whether an effigy of `monster` gives the form DreamWeave names `form`.
#[must_use]
pub fn gives_form(monster: &str, form: &str) -> bool {
    let (m, f) = (monster.trim(), form.trim());
    !m.is_empty() && (m.eq_ignore_ascii_case(f) || f.eq_ignore_ascii_case(&format!("the {m}")))
}

/// A form the mule was told to take, until `/mule status` says what it wears.
#[derive(Debug, Clone, PartialEq)]
pub struct Swap {
    pub form: String,
    /// When it was told.
    at: f64,
    /// When the status is read next, and how many times it was.
    read_at: f64,
    reads: u8,
    /// DreamWeave had the form saved already, and `/mule` was to bring it.
    saved: bool,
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
            Self::DepositOnly => "Deposit Only",
            Self::Withdraw => "Deposit and Withdraw",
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// What an assessment of a row of the mule showed, kept to show while the mule is closed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Detail {
    /// The row's name when it was assessed: the details show only for that name.
    pub name: String,
    pub title: String,
    /// The details panel's lines and coloured pieces, in the examine window's colours.
    pub lines: Vec<(String, u8)>,
    pub pieces: Vec<Vec<(String, u8)>>,
    /// When, in seconds since 1970.
    pub assessed_at: u64,
}

/// How long a row asked about is watched for its answer, in seconds.
const REFRESH_WAIT: f64 = 6.0;

/// How many of the storage's next rows are watched ahead, so their known answers are in hand.
const REFRESH_AHEAD: usize = 6;

/// The open storage's rows assessed again once a login, one every
/// [`crate::ui::auto_assess::SPACING`] seconds, so what is kept of them is fresh.
#[derive(Debug, Clone, Default)]
pub struct Refresh {
    queued: VecDeque<ObjectId>,
    /// The rows asked about, or passed over with an answer of this login.
    done: std::collections::BTreeSet<ObjectId>,
    /// The rows asked about and watched for their answers, and when.
    awaiting: std::collections::BTreeMap<ObjectId, f64>,
    watched: std::collections::BTreeSet<ObjectId>,
    next_at: f64,
}

impl Refresh {
    /// The storage open with `stock` (none when it is not the account's or not open) at `now`:
    /// the next row with no answer this login is asked about.
    pub fn step(
        &mut self,
        stock: &[ObjectId],
        state: &crate::ui::game::GameState,
        appraisals: &mut crate::ui::appraisals::Appraisals,
        now: f64,
        out: &mut crate::ui::Outcome,
    ) {
        for id in stock {
            if !self.done.contains(id) && !self.queued.contains(id) {
                self.queued.push_back(*id);
            }
        }
        self.queued.retain(|id| stock.contains(id));
        if now >= self.next_at {
            while let Some(id) = self.queued.front().copied() {
                // Its known answer, if any, comes the frame after it is first watched.
                if !self.watched.contains(&id) {
                    break;
                }
                self.queued.pop_front();
                self.done.insert(id);
                let Some(item) = state.looks.iter().find(|l| l.id == id) else {
                    continue;
                };
                let known = crate::ui::appraisals::known(state, id);
                if appraisals.want(item, known, now) {
                    out.requests
                        .push(pyreal_client_contract::UiRequest::Appraise(id));
                    self.awaiting.insert(id, now);
                    self.next_at = now + crate::ui::auto_assess::SPACING;
                    break;
                }
            }
        }
        self.awaiting
            .retain(|id, at| now - *at < REFRESH_WAIT && stock.contains(id));
        self.watched = self.queued.iter().take(REFRESH_AHEAD).copied().collect();
        self.watched.extend(self.awaiting.keys().copied());
        out.watch_appraisals.extend(self.watched.iter().copied());
    }

    /// Assess the rows `ids` before the others that wait.
    pub fn first(&mut self, ids: &std::collections::BTreeSet<u32>) {
        if !ids.is_empty() {
            let rows = self.queued.make_contiguous();
            rows.sort_by_key(|id| !ids.contains(&id.0));
        }
    }

    /// How many rows wait to be assessed.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.queued.len()
    }
}

/// The name `/mule status` gives the mule wearing no Beast Effigy's form.
pub const PLAIN_FORM: &str = "Mule Vendor";

/// Why a mule earns no more experience.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Held {
    /// It is at the highest level there is.
    Top,
    /// Until one of the account's characters passes this level; 0 when the server names none.
    Characters(u32),
}

/// What `/mule status` says: the form the mule wears and its level, and the account's bonus.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    /// The form, as DreamWeave names it ([`PLAIN_FORM`] with none).
    pub form: String,
    /// That form's level, and the experience to the next.
    pub level: u32,
    pub to_next: Option<u64>,
    pub next_level: Option<u32>,
    /// Why it earns no more experience.
    pub held: Option<Held>,
    /// The slots and market listings the account's highest mule level adds, and that level.
    pub bonus_slots: Option<u32>,
    pub bonus_listings: Option<u32>,
    pub highest_level: Option<u32>,
    pub kills: Option<u32>,
    pub duel_wins: Option<u32>,
    /// The role and element chosen for the form.
    pub role: Option<String>,
    pub element: Option<String>,
}

impl Status {
    /// The effigy in use, by its monster's name; "None" for a mule that has used none.
    #[must_use]
    pub fn form_words(&self) -> &str {
        if self.form.eq_ignore_ascii_case(PLAIN_FORM) {
            "None"
        } else {
            &self.form
        }
    }
}

/// How long a mule killed by another recovers before it can be summoned, in seconds.
const RECOVERY: u64 = 60;

/// The mule's duels with other players' mules (DreamWeave's "mule kill"), as its lines last told.
/// They are on but for a time after a loss, and `/mk off` works only in that time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Duels {
    /// Until when they are off, in seconds since 1970; 0 while they are on.
    pub off_until: u64,
    /// Until when they may be turned off.
    pub choice_until: u64,
}

impl Duels {
    /// The seconds they stay off at `wall`; `None` while they are on.
    #[must_use]
    pub fn off_for(&self, wall: u64) -> Option<u64> {
        self.off_until.checked_sub(wall).filter(|s| *s > 0)
    }

    /// Whether `/mk off` works at `wall`.
    #[must_use]
    pub const fn may_turn_off(&self, wall: u64) -> bool {
        self.choice_until > wall
    }
}

/// The name of `character`'s fighting mule in the world.
#[must_use]
pub fn fighter_name(character: &str) -> String {
    format!("{character}'s Mule")
}

impl Mule {
    /// The mule is to take `form` at `now`: an effigy was used, or `/mule` sent with it `saved`.
    pub fn swap_to(&mut self, form: &str, saved: bool, now: f64) {
        // A press here is followed by the game's own line on it.
        if self
            .swap
            .as_ref()
            .is_some_and(|s| s.form == form && s.reads == 0 && now - s.at < SWAP_SETTLE)
        {
            return;
        }
        self.swap = Some(Swap {
            form: form.to_owned(),
            at: now,
            read_at: now + SWAP_SETTLE,
            reads: 0,
            saved,
        });
        self.saved_form = None;
        self.status_live = false;
        self.said = None;
        // One refused for coming too soon does not start DreamWeave's wait again.
        if self.summon_wait(now).is_none() {
            self.summoned = Some(now);
        }
    }

    /// The command `text`, a `/mule` or `/mk`, went at `now`.
    pub fn commanded(&mut self, text: &str, now: f64) {
        self.last = Some(now);
        if super::mule_style::chooses(text) {
            self.style.again();
        }
        if !summons(text) {
            return;
        }
        let own = text.split_whitespace().nth(1).is_none();
        if let Some(form) = self.saved_form.clone().filter(|_| own) {
            self.swap_to(&form, true, now);
        } else if self.summon_wait(now).is_none() {
            self.summoned = Some(now);
        }
    }

    /// The seconds at `now` until DreamWeave summons a mule again, by an effigy or `/mule`.
    #[must_use]
    pub fn summon_wait(&self, now: f64) -> Option<f64> {
        self.summoned
            .map(|t| t + GAP - now)
            .filter(|left| *left > 0.0)
    }

    /// The mule was not summoned at `now`; `kept` when DreamWeave saved the form all the same.
    fn summon_refused(&mut self, kept: bool, now: f64) {
        let Some(s) = &self.swap else { return };
        // After the read-back went, a plain refusal is the read's own.
        if kept || (s.saved && s.reads == 0) {
            self.saved_form = Some(s.form.clone());
        }
        // A summon not seen from here started the wait: it is counted from the refusal.
        if self.summon_wait(now).is_none() {
            self.summoned = Some(now);
        }
    }

    /// Whether the mule's status is to be read at `now` to see which form it took.
    pub fn read_back(&mut self, now: f64) -> bool {
        let Some(s) = self.swap.as_mut().filter(|s| now >= s.read_at) else {
            return false;
        };
        if s.reads == 2 {
            // Neither read was answered: the last form told stands.
            self.swap = None;
            return false;
        }
        s.reads += 1;
        s.read_at = now + SWAP_AGAIN;
        true
    }

    /// The status said the mule's form.
    fn settle(&mut self, form: &str) {
        let Some(s) = self.swap.as_ref().filter(|s| s.reads > 0) else {
            return;
        };
        if self.saved_form.is_some() || gives_form(&s.form, form) || s.reads == 2 {
            self.swap = None;
        }
    }

    /// Whether the mule standing near is known to wear [`Self::worn_form`].
    #[must_use]
    pub const fn look_known(&self) -> bool {
        self.swap.is_none() && self.saved_form.is_none()
    }

    /// The form the mule wears, as DreamWeave last named it, else as the last effigy worn here
    /// did.
    #[must_use]
    pub fn worn_form(&self) -> Option<&str> {
        self.status
            .as_ref()
            .map(|s| s.form.as_str())
            .or(self.form.as_deref())
    }

    /// The key `character`'s mule's look is kept under on the world at `address`, by the form
    /// it wears.
    #[must_use]
    pub fn look_key(&self, address: &str, character: &str) -> String {
        let form = self.worn_form().unwrap_or("");
        crate::looks::key(address, &format!("{character}'s Mule as {form}"))
    }
}

/// The name of the storage `character`'s mule opens in town, a vendor of the mule's own body.
#[must_use]
pub fn vault_name(character: &str) -> String {
    format!("{character}'s Vault")
}

/// Whether `name` is some character's fighting mule's ([`fighter_name`]).
#[must_use]
pub fn is_fighter(name: &str) -> bool {
    name.strip_suffix("'s Mule").is_some_and(|c| !c.is_empty())
}

/// One row of what the mule holds, as its storage last showed it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stored {
    /// The item's id while the storage was open.
    pub id: u32,
    pub name: String,
    pub plural_name: String,
    pub count: u32,
    pub icon: Option<u32>,
    pub obj_type: u32,
    /// Its weenie class, which DreamWeave's `/market vault` names an unnamed stack by.
    pub wcid: u32,
}

impl Stored {
    /// The name with its count: "Pyreal Mote x6".
    #[must_use]
    pub fn label(&self) -> String {
        if self.count > 1 {
            format!("{} x{}", self.name, self.count)
        } else {
            self.name.clone()
        }
    }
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
    /// The owner of the vault vendor open now, and the vendor.
    pub open: Option<String>,
    pub open_id: Option<u32>,
    /// What the mule holds, as its storage last showed it; `None` until seen.
    pub items: Option<Vec<Stored>>,
    /// When the storage last showed it, in seconds since 1970.
    pub seen_at: Option<u64>,
    /// What the mule holds was seen this login, not kept from an earlier one.
    pub live: bool,
    /// The monster whose body the mule wears, as the last effigy worn here said.
    pub form: Option<String>,
    /// What `/mule status` last said, when (in seconds since 1970), and whether this login.
    pub status: Option<Status>,
    pub status_seen: Option<u64>,
    pub status_live: bool,
    /// A line of `/mule status` was heard since the window last kept it.
    pub status_heard: bool,
    /// The form the mule is taking, until its status says which it wears.
    pub swap: Option<Swap>,
    /// A form DreamWeave saved for the mule's next summon while it refused this one.
    pub saved_form: Option<String>,
    /// When a mule was last summoned from here, by an effigy or `/mule`.
    summoned: Option<f64>,
    /// The mule gained a level since the window last looked.
    pub levelled: bool,
    /// The roles and elements its look offers, and what is chosen.
    pub style: super::mule_style::Style,
    /// The time now, in seconds since 1970, for the lines heard.
    pub wall: u64,
    /// The mule's duels; `None` until a line tells of them.
    pub duels: Option<Duels>,
    /// When a mule that died can be summoned again, in seconds since 1970.
    pub recovered_at: Option<u64>,
    /// The open storage's rows assessed again this login.
    pub refresh: Refresh,
    /// What each row's assessment showed, by its id.
    pub details: std::collections::BTreeMap<u32, Detail>,
    /// The Keep and Junk marks on what it holds.
    pub marks: super::mule_marks::MuleMarks,
    /// The row of the inventory whose kept details the pointer is on this frame.
    pub hovered: Option<u32>,
    /// The storage's rows waiting to hold for [`SETTLE`], and since when.
    pending: Option<(Vec<Stored>, f64)>,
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
    pub items_scroll: f32,
    /// The page's controls drawn this frame, by name, and where.
    pub controls: Vec<(String, crate::draw::Rect)>,
    /// The line under the page's title drawn this frame, and the inventory's last update.
    pub header: String,
    pub updated: String,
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
        if let Some(form) = text.strip_prefix(USING_EFFIGY) {
            self.swap_to(form, false, now);
            return true;
        }
        if let Some(why) = text.strip_suffix(FORM_SAVED).map(str::trim) {
            self.summon_refused(true, now);
            if let Some(c) = AREA.captures(why) {
                self.area = Some(c[1].to_owned());
            }
            self.hear_fighter(why, now);
            self.said = Some((text.to_owned(), true));
            return true;
        }
        if let Some(c) = ENTRIES.captures(text) {
            self.used = number(&c[1]);
            self.cap = number(&c[2]);
            return true;
        }
        let (text, chosen) = super::mule_style::chosen(text);
        if let Some((role, element)) = chosen {
            let s = self.status.get_or_insert_with(Status::default);
            s.role = Some(role);
            s.element = Some(element);
            self.status_heard = true;
            if text.is_empty() {
                return true;
            }
        }
        if self.style.hear(text) {
            return true;
        }
        if let Some(c) = STATUS_LEVEL.captures(text) {
            let form = c[1].to_owned();
            if !form.eq_ignore_ascii_case(PLAIN_FORM) {
                self.form = Some(form.clone());
            }
            self.settle(&form);
            let s = self.status.get_or_insert_with(Status::default);
            s.form = form;
            s.level = number(&c[2]).unwrap_or(0);
            s.to_next = c
                .get(3)
                .and_then(|m| m.as_str().replace(',', "").parse().ok());
            s.next_level = c.get(4).and_then(|m| number(m.as_str()));
            s.held = if c.get(5).is_some() {
                Some(Held::Top)
            } else {
                c.get(6).map(|_| {
                    Held::Characters(c.get(7).and_then(|m| number(m.as_str())).unwrap_or(0))
                })
            };
            self.status_live = true;
            self.status_heard = true;
            return true;
        }
        if let Some(c) = LEVELLED.captures(text) {
            // The experience to the next level is not in the line: the status is read again.
            if let (Some(s), Some(level)) = (self.status.as_mut(), number(&c[1])) {
                s.level = level;
                s.to_next = None;
                s.next_level = None;
                s.held = None;
                self.status_heard = true;
            }
            self.status_live = false;
            self.levelled = true;
            return true;
        }
        if let Some(c) = STATUS_BONUS.captures(text) {
            let s = self.status.get_or_insert_with(Status::default);
            s.bonus_slots = number(&c[1]);
            s.bonus_listings = number(&c[2]);
            s.highest_level = c.get(3).and_then(|m| number(m.as_str()));
            self.status_heard = true;
            return true;
        }
        if let Some(c) = STATUS_RECORD.captures(text) {
            let s = self.status.get_or_insert_with(Status::default);
            s.kills = number(&c[1]);
            s.duel_wins = number(&c[2]);
            self.status_heard = true;
            return true;
        }
        if self.hear_fighter(text, now) {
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
            self.summon_refused(false, now);
            self.said = Some((text.to_owned(), true));
            return true;
        }
        // The fighting mule's answers (`/mule` outside town, `/mule dismiss`) are not known word
        // for word: a line about the mule just after a `/mule` command is shown as said.
        let lower = text.to_lowercase();
        if just_sent && lower.contains("mule") && !lower.contains("/mule") {
            let refused = REFUSING.iter().any(|w| lower.contains(w));
            if refused {
                self.summon_refused(false, now);
            }
            self.said = Some((text.to_owned(), refused));
            return true;
        }
        false
    }

    /// A line about the mule's duels or its recovery.
    fn hear_fighter(&mut self, text: &str, now: f64) -> bool {
        let wall = self.wall;
        if let Some(c) = SLAIN.captures(text) {
            let until = wall + seconds(&c);
            self.duels = Some(Duels {
                off_until: until,
                choice_until: until,
            });
            self.recovered_at = Some(wall + RECOVERY);
            return true;
        }
        if let Some(c) = DUELS_OFF.captures(text) {
            // The line rounds up to a minute: the loss's own hour is nearer.
            let told = wall + seconds(&c);
            let until = self
                .duels
                .filter(|d| d.may_turn_off(wall))
                .map_or(told, |d| d.choice_until.min(told));
            self.duels = Some(Duels {
                off_until: until,
                choice_until: until,
            });
            self.said = Some((text.to_owned(), false));
            return true;
        }
        if text.starts_with(DUELS_ON) {
            self.duels.get_or_insert_with(Duels::default).off_until = 0;
            self.said = Some((text.to_owned(), false));
            return true;
        }
        if let Some(c) = RECOVERING.captures(text) {
            self.recovered_at = Some(wall + seconds(&c));
            self.summon_refused(false, now);
            self.said = Some((text.to_owned(), true));
            return true;
        }
        false
    }

    /// The seconds at `wall` until a mule that died can be summoned again.
    #[must_use]
    pub fn recovering(&self, wall: u64) -> Option<u64> {
        self.recovered_at?.checked_sub(wall).filter(|s| *s > 0)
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
            self.open_id = head
                .rsplit_once("[0x")
                .and_then(|(_, id)| u32::from_str_radix(id, 16).ok());
        }
    }

    /// The account's own storage, open at `wall` and `now` as the vendor `vendor` with `stock`:
    /// what the mule holds is what it shows once the rows have held for [`SETTLE`], unless a
    /// filter shows only part of it. A row more or fewer is a slot more or fewer until DreamWeave
    /// says. Whether it changed.
    pub fn mirror(
        &mut self,
        vendor: Option<u32>,
        stock: &[pyreal_client_contract::view::ShopRow],
        wcid_of: &dyn Fn(u32) -> u32,
        wall: u64,
        now: f64,
    ) -> bool {
        if self.filter.is_some() || vendor.is_none() || vendor != self.open_id {
            self.pending = None;
            return false;
        }
        let items: Vec<Stored> = stock
            .iter()
            .map(|r| Stored {
                id: r.item.0,
                name: r.name.clone(),
                plural_name: r.plural_name.clone(),
                count: u32::try_from(r.amount.max(1)).unwrap_or(1),
                icon: r.icon.map(|i| i.0),
                obj_type: r.obj_type,
                wcid: wcid_of(r.item.0),
            })
            .collect();
        if self.live && self.items.as_ref() == Some(&items) {
            self.pending = None;
            return false;
        }
        match &self.pending {
            Some((rows, at)) if *rows == items => {
                if now - at < SETTLE {
                    return false;
                }
            }
            _ => {
                self.pending = Some((items, now));
                return false;
            }
        }
        self.pending = None;
        if let (true, Some(old), Some(used)) = (self.live, &self.items, self.used) {
            let grown =
                i64::try_from(items.len()).unwrap_or(0) - i64::try_from(old.len()).unwrap_or(0);
            self.used = u32::try_from(i64::from(used) + grown).ok();
        }
        let ids: std::collections::BTreeSet<u32> = items.iter().map(|i| i.id).collect();
        self.details.retain(|id, _| ids.contains(id));
        self.items = Some(items);
        self.live = true;
        self.seen_at = Some(wall);
        self.settle_marks();
        true
    }

    /// Work out again which rows are marked. Those only their assessment can tell of are assessed
    /// first.
    pub fn settle_marks(&mut self) {
        let items = self.items.as_deref().unwrap_or_default();
        let unsure = self.marks.settle(items, &self.details);
        self.refresh.first(&unsure);
    }

    /// Put `mark` on the row `id`, or take it off when the row has it.
    pub fn toggle_mark(&mut self, id: u32, mark: crate::ui::panels::marks::Mark) {
        let Some(it) = self.stored(id).cloned() else {
            return;
        };
        let new = (self.marks.get(pyreal_primitives::ObjectId(id)) != Some(mark)).then_some(mark);
        if self.marks.put(&it, self.details.get(&id), new) {
            self.settle_marks();
        }
    }

    /// The row `id` of what the mule holds.
    #[must_use]
    pub fn stored(&self, id: u32) -> Option<&Stored> {
        self.items.as_ref()?.iter().find(|i| i.id == id)
    }

    /// The details row `id` shows, when they were kept under its name, whatever its count.
    #[must_use]
    pub fn detail(&self, id: u32) -> Option<&Detail> {
        let bare = |name| pyreal_rules::vendor::split_vault_count(name).map_or(name, |(b, _)| b);
        let name = bare(self.stored(id)?.name.as_str());
        self.details.get(&id).filter(|d| bare(&d.name) == name)
    }

    /// An assessment of a row of the open storage, at `wall`: what it shows is kept. Whether it
    /// changed.
    pub fn note_detail(&mut self, a: &crate::ui::appraisals::Appraised, wall: u64) -> bool {
        if !a.success {
            return false;
        }
        let Some(name) = self.stored(a.id.0).map(|s| s.name.clone()) else {
            return false;
        };
        let (title, lines, pieces) = crate::ui::panels::item_tip::kept_detail(a);
        let same = self.details.get(&a.id.0).is_some_and(|d| {
            d.name == name && d.title == title && d.lines == lines && d.pieces == pieces
        });
        if same {
            return false;
        }
        self.details.insert(
            a.id.0,
            Detail {
                name,
                title,
                lines,
                pieces,
                assessed_at: wall,
            },
        );
        true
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
        let waits = |c: &String| summons(c) && self.summon_wait(now).is_some();
        if !self.ready(now) || self.queue.front().is_some_and(waits) {
            return None;
        }
        let c = self.queue.pop_front()?;
        self.commanded(&c, now);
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
/// `today at 3:44 PM`, `yesterday at 9:00 AM`, else `on Dec 15`, to end a sentence.
#[must_use]
pub fn when_words(at: i64, now: i64, offset: i64) -> String {
    let w = when(at, now, offset);
    if let Some(t) = w.strip_prefix("Today ") {
        format!("today at {t}")
    } else if let Some(t) = w.strip_prefix("Yesterday ") {
        format!("yesterday at {t}")
    } else {
        format!("on {w}")
    }
}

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

/// Whether `line` is part of `/mule status`'s answer, and whether it is the whole: the kills
/// and duel wins come last.
#[must_use]
pub fn status_reply(line: &str) -> Option<bool> {
    let (t, chosen) = super::mule_style::chosen(line.trim());
    if chosen.is_some() && t.is_empty() {
        return Some(false);
    }
    if STATUS_RECORD.is_match(t) || refusal(t) {
        return Some(true);
    }
    (STATUS_LEVEL.is_match(t) || STATUS_BONUS.is_match(t)).then_some(false)
}

/// Whether `line` answers `/mule role` or `/mule element`.
#[must_use]
pub fn style_reply(line: &str, kind: super::mule_style::Kind) -> Option<bool> {
    let t = line.trim();
    let listed = super::mule_style::list(t).is_some_and(|(k, _)| k == kind);
    (listed || refusal(t)).then_some(true)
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

    /// `/mule status` as DreamWeave said it on 2026-12-20.
    const STATUS: [&str; 3] = [
        "Your Mule Vendor mule is level 10 (32134 XP to level 11).",
        "Mule bonus for your account: +45 vault entries, +9 market listings (highest mule level 10).",
        "Monster kills: 0. Mule duel wins: 0.",
    ];

    #[test]
    fn the_status_says_the_form_its_level_the_account_s_bonus_and_the_record() {
        let m = heard(&STATUS);
        let s = m.status.clone().unwrap();
        assert_eq!((s.form.as_str(), s.form_words()), ("Mule Vendor", "None"));
        assert_eq!(
            (s.level, s.to_next, s.next_level),
            (10, Some(32_134), Some(11))
        );
        assert_eq!(
            (s.bonus_slots, s.bonus_listings, s.highest_level),
            (Some(45), Some(9), Some(10))
        );
        assert_eq!((s.kills, s.duel_wins), (Some(0), Some(0)));
        assert!(m.status_live && m.form.is_none() && m.said.is_none());
        // A form's name, at the top level with no experience to go.
        let m = heard(&["Your Tusker Guard mule is level 1,200.", STATUS[2]]);
        let s = m.status.unwrap();
        assert_eq!(
            (s.form_words(), s.level, s.to_next),
            ("Tusker Guard", 1200, None)
        );
        assert_eq!(m.form.as_deref(), Some("Tusker Guard"));
        // One that earns no more says why in place of the experience to go.
        for (end, held) in [
            (", its highest level.", Held::Top),
            (
                ", as high as your highest-level character allows. It waits for that character.",
                Held::Characters(0),
            ),
            (
                ". It earns no more XP until a character passes level 1,275.",
                Held::Characters(1275),
            ),
        ] {
            let line = format!("Your Tusker Guard mule is level 275{end}");
            let s = heard(&[&line]).status.unwrap();
            assert_eq!(
                (s.form.as_str(), s.level, s.to_next, s.held),
                ("Tusker Guard", 275, None, Some(held)),
                "{line}"
            );
            assert_eq!(status_reply(&line), Some(false), "{line}");
        }
        // The quiet ask's answer ends on the record.
        assert_eq!(status_reply(STATUS[0]), Some(false));
        assert_eq!(status_reply(STATUS[1]), Some(false));
        assert_eq!(status_reply(STATUS[2]), Some(true));
        assert_eq!(status_reply("Vault: 72 of 1000 entries."), None);
    }

    /// The fighting mule's lines as DreamWeave said them on 2026-12-21.
    const SLAIN_LINE: &str = "Your mule was slain by another player's mule. Mule kill is OFF for 1 hour: your mule will not fight other players' mules. Type /mk on to fight again sooner.";
    const ON_LINE: &str = "Mule kill ON: your mule will fight other players' mules again.";
    const OFF_LINE: &str = "Mule kill OFF for 60 minutes more: your mule will not fight other players' mules. This only lasts until 1 hour after your mule was killed by another mule, then mule kill turns back on.";

    #[test]
    fn a_lost_duel_turns_duels_off_for_an_hour_and_mk_turns_them_on_and_off_in_it() {
        let mut m = Mule {
            wall: 1000,
            ..Mule::default()
        };
        assert!(m.hear(SLAIN_LINE, 1.0));
        assert_eq!(m.said, None, "nothing was asked");
        assert_eq!(m.duels.unwrap().off_for(1000), Some(3600));
        assert_eq!((m.recovering(1006), m.recovering(1060)), (Some(54), None));
        m.wall = 1048;
        assert!(m.hear(ON_LINE, 2.0));
        let d = m.duels.unwrap();
        assert_eq!((d.off_for(1048), d.may_turn_off(1048)), (None, true));
        // Off again: until the loss's own hour ends, not the line's rounded minute.
        assert!(m.hear(OFF_LINE, 3.0));
        assert!(m.said.as_ref().is_some_and(|(_, refused)| !refused));
        let d = m.duels.unwrap();
        assert_eq!((d.off_for(1048), d.off_for(4599)), (Some(3552), Some(1)));
        assert_eq!((d.off_for(4600), d.may_turn_off(4600)), (None, false));
        // The loss was not heard here.
        let mut m = Mule {
            wall: 10,
            ..Mule::default()
        };
        m.hear(
            "Mule kill OFF for 1 minute more: your mule will not fight.",
            1.0,
        );
        assert_eq!(m.duels.unwrap().off_for(10), Some(60));
    }

    #[test]
    fn a_mule_still_recovering_says_how_long_and_is_a_refusal() {
        let mut m = Mule {
            wall: 500,
            last: Some(0.0),
            ..Mule::default()
        };
        assert!(m.hear(
            "Your mule is still recovering. Try again in 46 seconds.",
            1.0
        ));
        assert_eq!((m.recovering(500), m.recovering(546)), (Some(46), None));
        assert!(m.said.as_ref().is_some_and(|(_, refused)| *refused));
        // Another player's words are not the mule's lines.
        let mut m = Mule::default();
        assert!(!m.hear(&format!("Borin says, \"{SLAIN_LINE}\""), 1.0));
        assert_eq!(m.duels, None);
    }

    #[test]
    fn an_effigy_s_refusal_keeps_its_form_and_still_says_why() {
        let saved = |why: &str| format!("{why} {FORM_SAVED}");
        let use_line = format!("{USING_EFFIGY}Tusker Guard");
        for (why, form) in [
            (
                "Your mule is still recovering. Try again in 54 seconds.",
                "Tusker Guard",
            ),
            (
                "You can only summon your vault vendor in the Marketplace.",
                "Tusker Guard",
            ),
        ] {
            let mut m = heard(&[&use_line, &saved(why)]);
            assert_eq!(m.saved_form.as_deref(), Some(form));
            assert_eq!(m.said, Some((saved(why), true)));
            assert_eq!(
                (m.recovering(0), m.area.as_deref()),
                if why.contains("recovering") {
                    (Some(54), None)
                } else {
                    (None, Some("the Marketplace"))
                }
            );
            // DreamWeave names the saved form while no mule stands: it is still to come.
            assert!(m.read_back(5.0));
            m.hear(
                "Your Tusker Guard mule is level 10 (32134 XP to level 11).",
                5.1,
            );
            assert_eq!((m.swap.is_none(), m.saved_form.is_some()), (true, true));
        }
        // It is no answer to a `/mule status` out at the time.
        assert_eq!(status_reply(&saved(REFUSALS[3])), None);
        assert_eq!(status_reply(REFUSALS[3]), Some(true));
    }

    #[test]
    fn a_form_not_yet_taken_is_read_once_more_and_then_the_status_stands() {
        let status = "Your Mule Vendor mule is level 27.";
        let mut m = heard(&[status, &format!("{USING_EFFIGY}Tusker Guard")]);
        assert!(!m.read_back(0.0), "too soon");
        assert!(m.read_back(3.0) && !m.read_back(3.1));
        m.hear(status, 3.5);
        assert!(m.swap.is_some());
        assert!(m.read_back(13.5));
        m.hear(status, 14.0);
        assert_eq!((m.swap.is_none(), m.worn_form()), (true, Some(PLAIN_FORM)));
        // Two reads with no answer end it as well.
        m.swap_to("Tusker Guard", false, 20.0);
        assert!(m.read_back(22.0) && m.read_back(33.0) && !m.read_back(44.0));
        assert_eq!(m.swap, None);
    }

    #[test]
    fn only_a_mule_called_starts_the_wait_between_summons() {
        for quiet in ["/mule status", "/mule log", "/mk on", "/mule search all x"] {
            let mut m = Mule::default();
            m.commanded(quiet, 0.0);
            assert_eq!(m.summon_wait(0.1), None, "{quiet}");
        }
        let mut m = Mule::default();
        m.commanded("/mule \"Dark Ivy\"", 0.0);
        assert!(m.summon_wait(5.0).is_some() && m.summon_wait(5.6).is_none());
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
    #[test]
    fn a_level_gained_shows_at_once_and_has_the_status_read_again() {
        let mut m = heard(&STATUS);
        assert!(m.status_live && !m.levelled);
        assert!(m.hear("Your mule has reached level 11.", 2.0));
        let s = m.status.clone().unwrap();
        assert_eq!((s.level, s.to_next, s.next_level), (11, None, None));
        assert!(m.levelled && !m.status_live);
        // Experience past what 32 bits hold is kept.
        let m = heard(&["Your Tusker Guard mule is level 295 (4,500,000,000 XP to level 296)."]);
        assert_eq!(m.status.unwrap().to_next, Some(4_500_000_000));
        // With no status read yet the line only asks for one.
        let mut m = Mule::default();
        assert!(m.hear("Your mule has reached level 12.", 1.0));
        assert!(m.levelled && m.status.is_none());
    }
}
