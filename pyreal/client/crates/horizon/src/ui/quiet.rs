//! Quiet asks: a command the interface sends for one of its windows, whose answer it keeps out
//! of the chat. Nothing is lost: a line is taken only when it has the answer's own shape and
//! arrives while the ask is open, every other line goes on at once, and the ask gives up after
//! [`GIVE_UP`] seconds, after which a late answer shows in the chat as any line does. A player who
//! types the same command while it is open gets the answer in the chat. Lines taken still go to
//! the chat file.

use crate::ui::game::ChatLine;
use pyreal_client_contract::journal::{quest_log_line, MyQuestsLine};
use pyreal_client_runtime::known_servers::QuestWait;

/// How long an ask waits for its answer before it gives up, in seconds.
pub const GIVE_UP: f64 = 5.0;

/// How long a website sign-in waits for its code, in seconds.
pub const WEB_GIVE_UP: f64 = 10.0;

/// How long the list of every class ability sold may take, in seconds: a few hundred lines.
pub const TOKENS_GIVE_UP: f64 = 10.0;

/// How long after the answer's last line the ask ends, in seconds: answers come in a burst.
pub const SETTLED: f64 = 1.0;

/// The chat types an answer comes as: the world's broadcast, every channel and its help.
const ANSWER_TYPES: [u8; 3] = [0, 1, 0x0F];

/// How long the character stands in the world after a sign-in before its quests are asked, in
/// seconds: the world takes commands once the portal is left.
pub const SIGN_IN_SETTLE: f64 = 1.0;

/// How many times one sign-in asks a server that was not ready again.
const MOST_UNREADY: u8 = 3;

/// What the interface asks the world quietly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The character's quests and their timers, with `/myquests` or the server's own command
    /// ([`pyreal_client_runtime::known_servers::QuestCommand`]).
    Quests,
    /// DreamWeave's bank, with `/b`.
    Bank,
    /// Whether DreamWeave banks what a vendor pays, with `/b ad`.
    BankProceeds,
    /// DreamWeave's offline bonus, with `/offlinebonus`.
    OfflineBonus,
    /// One of DreamWeave's leaderboards, by its place in [`boards::BOARDS`].
    Board(usize),
    /// DreamWeave's class ability points, with `/abilities points`.
    AbilityPoints,
    /// Every one of DreamWeave's class abilities the character has learned, with `/abilities`.
    AbilityLearned,
    /// Every class ability DreamWeave's trainers sell, with `/abilities token list`.
    AbilityTokens,
    /// DreamWeave's combat abilities and the character's ranks, with `/abilities all`.
    AbilityList,
    /// DreamWeave's Enhanced ability families, with `/abilities enhanced`.
    AbilityEnhanced,
    /// What one of DreamWeave's class abilities does, with `/abilities info <ability>`: the
    /// ability is named in the command sent ([`QuietAsks::ask_as`]).
    AbilityInfo,
    /// The realm and instance the character is in on DreamWeave, with `/realm`.
    Realm,
    /// A code that signs in to DreamWeave's website, with `/weblogin`.
    WebLogin,
    /// Who may use DreamWeave's account vault, with `/mule access`.
    MuleAccess,
    /// The vault's recent activity, with `/mule log`.
    MuleLog,
    /// Whether the vault combines partial salvage, with `/mule autosalvage`.
    MuleSalvage,
    /// The mule's form, level and record, and the account's bonus, with `/mule status`.
    MuleStatus,
    /// The roles the mule's look can take, with `/mule role`.
    MuleRole,
    /// The elements the mule's look can use, with `/mule element`.
    MuleElement,
    /// A search of the vaults, with `/mule search all|mine|<owner> <words>`: the words are in the
    /// command sent ([`QuietAsks::ask_as`]).
    MuleSearch,
    /// DreamWeave's market listings matching some words, with `/market search <words>`: only
    /// when its website could not be read.
    MarketSearch,
    /// The account's mule numbered for selling, with `/market vault`.
    MarketVault,
    /// The player's listings, with `/market mine [page]`.
    MarketMine,
    /// The player's last market deals, with `/market history 25`.
    MarketHistory,
    /// One of a server window's asks, and which of its commands.
    Server(&'static ServerAsk, usize),
}

/// A quiet ask a server's own module defines ([`crate::ui::panels::servers`]).
#[derive(Debug)]
pub struct ServerAsk {
    /// Its name among its server's asks.
    pub key: &'static str,
    /// What it reads, for the busy mark's tooltip: "Reading your bank".
    pub reads: &'static str,
    /// The command of each thing it asks: one, or one for each board of several.
    pub commands: &'static [&'static str],
    /// Other ways a player types a command, and which of them it is.
    pub aliases: &'static [(&'static str, usize)],
    /// How long it waits for its answer, in seconds.
    pub give_up: f64,
    /// How long until the same command may be asked again, in seconds.
    pub rest: f64,
    /// Whether a message is part of the answer to the command of that number, after the messages
    /// taken so far, and whether it is the answer's last or whole ([`Ask::answers`]). A message
    /// may hold several lines.
    pub answers: fn(text: &str, which: usize, so_far: &[String]) -> Option<bool>,
}

/// Two are the same ask by name: a name is one server's, and a session is on one server.
impl PartialEq for ServerAsk {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for ServerAsk {}

impl ServerAsk {
    #[must_use]
    pub fn command(&self, which: usize) -> &'static str {
        self.commands.get(which).copied().unwrap_or_default()
    }

    /// Which of its commands the player typing `text` sends, if any.
    #[must_use]
    pub fn typed_by(&self, text: &str) -> Option<usize> {
        let words = |t: &str| -> Vec<String> {
            let t = t.trim().trim_start_matches(['/', '@']);
            t.split_whitespace().map(str::to_lowercase).collect()
        };
        let typed = words(text);
        let own = self.commands.iter().zip(0..).map(|(c, i)| (*c, i));
        own.chain(self.aliases.iter().copied())
            .find_map(|(c, i)| (words(c) == typed).then_some(i))
    }
}

use crate::ui::panels::dreamweave::{
    abilities, bank, boards, catalog, market, mule, mule_style, web, xp_bonus,
};

impl Ask {
    /// The command sent.
    #[must_use]
    pub fn command(self) -> &'static str {
        match self {
            Self::Quests => "/myquests",
            Self::Bank => "/b",
            Self::BankProceeds => "/b ad",
            Self::OfflineBonus => "/offlinebonus",
            Self::Board(i) => boards::BOARDS.get(i).map_or("/top", |b| b.command),
            Self::AbilityPoints => "/abilities points",
            Self::AbilityLearned => "/abilities",
            Self::AbilityTokens => "/abilities token list",
            Self::AbilityList => "/abilities all",
            Self::AbilityEnhanced => "/abilities enhanced",
            Self::AbilityInfo => "/abilities info",
            Self::Realm => "/realm",
            Self::WebLogin => web::COMMAND,
            Self::MuleAccess => "/mule access",
            Self::MuleLog => "/mule log",
            Self::MuleSalvage => "/mule autosalvage",
            Self::MuleSearch => "/mule search",
            Self::MuleStatus => "/mule status",
            Self::MuleRole => "/mule role",
            Self::MuleElement => "/mule element",
            Self::MarketSearch => "/market search",
            Self::MarketVault => "/market vault",
            Self::MarketMine => "/market mine",
            Self::MarketHistory => "/market history 25",
            Self::Server(ask, which) => ask.command(which),
        }
    }

    /// Whether it is one of the `/mule` commands, which share DreamWeave's wait.
    #[must_use]
    pub const fn is_mule(self) -> bool {
        matches!(
            self,
            Self::MuleAccess
                | Self::MuleLog
                | Self::MuleSalvage
                | Self::MuleSearch
                | Self::MuleStatus
                | Self::MuleRole
                | Self::MuleElement
        )
    }

    /// How long it waits for its answer.
    #[must_use]
    pub const fn give_up(self) -> f64 {
        match self {
            Self::WebLogin => WEB_GIVE_UP,
            Self::Board(_) => boards::REPLY_SECONDS,
            Self::AbilityTokens => TOKENS_GIVE_UP,
            Self::MuleSearch => mule::SEARCH_GIVE_UP,
            Self::MarketSearch | Self::MarketVault | Self::MarketMine | Self::MarketHistory => {
                market::GIVE_UP
            }
            Self::Server(ask, _) => ask.give_up,
            _ => GIVE_UP,
        }
    }

    /// Whether its answer comes as a line of `chat_type`: the world's broadcast, every channel
    /// and its help for `/myquests`; any type but a player's for DreamWeave's.
    #[must_use]
    pub fn takes_type(self, chat_type: u8) -> bool {
        match self {
            Self::Quests => ANSWER_TYPES.contains(&chat_type),
            _ => crate::ui::panels::dreamweave::from_server(chat_type),
        }
    }

    /// Whether the player typing `text` asks the same.
    #[must_use]
    pub fn typed_by(self, text: &str) -> bool {
        let t = text.trim().trim_start_matches(['/', '@']);
        let same = |w: &str| t.eq_ignore_ascii_case(w.trim_start_matches('/'));
        match self {
            Self::Quests => same("/myquests") || same("/questlog"),
            Self::Bank => same("/b") || same("/bank"),
            Self::Board(i) => {
                boards::key_of_command(&format!("/{t}")) == boards::BOARDS.get(i).map(|b| b.key)
            }
            Self::AbilityPoints => {
                t.split_whitespace()
                    .map(str::to_lowercase)
                    .collect::<Vec<_>>()
                    == ["abilities", "points"]
            }
            Self::AbilityLearned => same("/abilities") || same("/abilities list"),
            Self::AbilityTokens => same("/abilities token") || same("/abilities token list"),
            Self::AbilityInfo => t
                .get(..13)
                .is_some_and(|w| w.eq_ignore_ascii_case("abilities inf")),
            Self::Server(ask, which) => ask.typed_by(t) == Some(which),
            Self::OfflineBonus => t
                .split_whitespace()
                .next()
                .is_some_and(|w| w.eq_ignore_ascii_case("offlinebonus")),
            Self::MuleSearch => {
                let mut w = t.split_whitespace();
                w.next().is_some_and(|w| w.eq_ignore_ascii_case("mule"))
                    && w.next().is_some_and(|w| w.eq_ignore_ascii_case("search"))
            }
            Self::MarketSearch | Self::MarketVault | Self::MarketMine | Self::MarketHistory => {
                let mut w = t.split_whitespace();
                let sub = self.command().split_whitespace().nth(1).unwrap_or_default();
                w.next().is_some_and(|w| w.eq_ignore_ascii_case("market"))
                    && w.next().is_some_and(|w| {
                        w.eq_ignore_ascii_case(sub) || w.eq_ignore_ascii_case(&sub[..1])
                    })
            }
            _ => same(self.command()),
        }
    }

    /// Whether `text` is a line of this command's answer, and whether it is the answer's whole
    /// (a refusal or an empty list, after which nothing more comes).
    #[must_use]
    pub fn answers(self, text: &str) -> Option<bool> {
        self.answers_after(text, &[])
    }

    /// [`Self::answers`] after the messages `so_far` of the same answer.
    fn answers_after(self, text: &str, so_far: &[String]) -> Option<bool> {
        match self {
            Self::Server(ask, which) => {
                if refusal(text) {
                    Some(true)
                } else {
                    (ask.answers)(text, which, so_far)
                }
            }
            Self::Bank => bank::reply_line(text),
            Self::BankProceeds => bank::proceeds_line(text).map(|_| true),
            Self::OfflineBonus => xp_bonus::kind(text)
                .filter(|k| k.answers_command())
                .map(|_| true),
            Self::Board(i) => {
                let key = boards::BOARDS.get(i)?.key;
                boards::read(text, Some(key))
                    .filter(|(k, _)| *k == key)
                    .map(|_| true)
            }
            Self::AbilityPoints => abilities::reply_line(text),
            // The lists end on the points line.
            Self::AbilityLearned
            | Self::AbilityTokens
            | Self::AbilityList
            | Self::AbilityEnhanced => {
                let started = !so_far.is_empty();
                let part = match self {
                    Self::AbilityLearned => catalog::learned_reply_line(text, started),
                    Self::AbilityTokens => catalog::token_reply_line(text, started),
                    _ => catalog::reply_line(text),
                };
                if abilities::reply_line(text).is_some() {
                    Some(true)
                } else {
                    part.then_some(false)
                }
            }
            Self::AbilityInfo => catalog::info_reply_line(text),
            Self::Realm => crate::ui::panels::dreamweave::realm_line(text).map(|_| true),
            Self::WebLogin => web::reply(text).map(|_| true),
            Self::MuleAccess => mule::access_reply(text),
            Self::MuleLog => mule::log_reply(text),
            Self::MuleSalvage => mule::salvage_reply(text),
            Self::MuleSearch => mule::search_reply(text),
            Self::MuleStatus => mule::status_reply(text),
            Self::MuleRole => mule::style_reply(text, mule_style::Kind::Role),
            Self::MuleElement => mule::style_reply(text, mule_style::Kind::Element),
            Self::MarketSearch => market::answers("search", text),
            Self::MarketVault => market::answers("vault", text),
            Self::MarketMine => market::answers("mine", text),
            Self::MarketHistory => market::answers("history", text),
            Self::Quests => {
                if quest_log_line(text) == Some(MyQuestsLine::End) {
                    Some(true)
                } else if quest_line(text).is_some() {
                    Some(false)
                } else {
                    let whole = text == "Quest list is empty."
                        || text.starts_with("The command \"myquests\" is not currently enabled")
                        || refusal(text);
                    whole.then_some(true)
                }
            }
        }
    }
}

/// Whether `text` is a world saying it has no such command: ACE's `Unknown command: myquests`
/// and GDLE's `Unknown command!`.
#[must_use]
pub fn refusal(text: &str) -> bool {
    text.get(..15)
        .is_some_and(|s| s.eq_ignore_ascii_case("Unknown command"))
}

/// The quests asked once a sign-in, quietly, as soon as the world takes commands, where it can
/// answer `/myquests` and sends no quest timers itself.
#[derive(Debug, Clone, Default)]
pub struct SignInAsk {
    /// When the character stood in the world out of the portal this sign-in.
    ready_since: Option<f64>,
    /// This sign-in's ask was decided.
    decided: bool,
    /// When to ask again after a server that was not ready, and how often it was.
    again: Option<f64>,
    unready: u8,
    /// The worlds that refused or never answered the ask this run, by address.
    refused: std::collections::BTreeSet<String>,
}

impl SignInAsk {
    /// Whether the quests are asked this frame: once a sign-in, a character switch or a log-in
    /// again after a lost connection being a sign-in of its own.
    pub fn due(&mut self, state: &crate::ui::game::GameState, now: f64) -> bool {
        if !state.in_world {
            self.ready_since = None;
            self.decided = false;
            self.again = None;
            self.unready = 0;
            return false;
        }
        let j = &state.journal;
        if self.again.is_some_and(|at| now >= at) && !state.teleporting {
            self.again = None;
            // Another ask's answer may have filled the list meanwhile.
            self.decided = j.quests_read.is_some();
        }
        if self.decided {
            return false;
        }
        if state.teleporting || state.entering || state.player_id.is_none() {
            self.ready_since = None;
            return false;
        }
        if now - *self.ready_since.get_or_insert(now) < SIGN_IN_SETTLE {
            return false;
        }
        self.decided = true;
        // A world that keeps quiet replies off would put the answer in the chat.
        !j.quests_sent
            && answers_quests(state)
            && state.allows_feature("quiet_replies")
            && !self.refused.contains(&state.address)
    }

    /// An ask of `address` ended in `answer` at `now`: a world that refused it or never answered
    /// is not asked again this run, and one that was not ready is asked again after its wait.
    pub fn answered(&mut self, address: &str, answer: &Answer, now: f64) {
        if let (Ask::Quests, Some(seconds)) = (answer.ask, answer.later) {
            self.unready += 1;
            if self.unready <= MOST_UNREADY {
                self.again = Some(now + seconds + SIGN_IN_SETTLE);
            }
            return;
        }
        if answer.ask == Ask::Quests
            && (answer.gave_up
                || answer.lines.iter().any(|l| {
                    refusal(l) || l.starts_with("The command \"myquests\" is not currently enabled")
                }))
        {
            self.refused.insert(address.to_owned());
        }
    }
}

/// Whether the world may be asked for the quests. A 1999 world's server keeps `/myquests` for its
/// staff.
#[must_use]
pub fn answers_quests(state: &crate::ui::game::GameState) -> bool {
    !state.wire_1999 && !state.journal.quests_refused && state.allows_feature("quest_timers")
}

/// One quest as `/myquests` gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeardQuest {
    /// The quest's registry name, as the world writes it.
    pub name: String,
    pub solves: u32,
    /// When it was last solved, in seconds since 1970.
    pub last: i64,
    /// The quest's message, when it has one.
    pub message: String,
    /// `-1` for no limit.
    pub max_solves: i32,
    /// Seconds between solves.
    pub min_delta: u32,
}

/// A `/myquests` line: `name - 3 solves (1764000000)"A message" -1 72000`, or one that ends at
/// the time; or a `@questlog` line.
#[must_use]
pub fn quest_line(text: &str) -> Option<HeardQuest> {
    if let Some(line) = quest_log_line(text) {
        let MyQuestsLine::Quest {
            name,
            solves,
            last,
            message,
            max_solves,
            min_delta,
        } = line
        else {
            return None;
        };
        return Some(HeardQuest {
            name,
            solves,
            last: i64::try_from(last).unwrap_or(0),
            message,
            max_solves,
            min_delta,
        });
    }
    let (head, rest) = text.split_once(" solves (")?;
    let (name, solves) = head.rsplit_once(" - ")?;
    // Some servers put a space between the time and the message.
    let (last, rest) = rest.split_once(')')?;
    let name = name.trim();
    (!name.is_empty()).then_some(())?;
    // One with no record of the quest's limits ends the line at the time.
    let (message, max, delta) = if rest.trim().is_empty() {
        ("", "-1", "0")
    } else {
        let rest = rest.trim_start().strip_prefix('"')?;
        let (message, rest) = rest.rsplit_once("\" ")?;
        let (max, delta) = rest.split_once(' ')?;
        (message, max, delta)
    };
    Some(HeardQuest {
        name: name.to_owned(),
        solves: solves.trim().parse().ok()?,
        last: last.trim().parse().ok()?,
        message: message.to_owned(),
        max_solves: max.trim().parse().ok()?,
        min_delta: delta.trim().parse().ok()?,
    })
}

/// An open ask.
#[derive(Debug, Clone)]
struct Open {
    ask: Ask,
    sent_at: f64,
    /// When its answer's last line came.
    last: Option<f64>,
    /// The answer has all come.
    whole: bool,
    /// Its lines are left in the chat: the world keeps quiet asks off, or the player asked too.
    shown: bool,
    /// The server was not ready for it: the seconds it wants.
    later: Option<f64>,
    lines: Vec<String>,
}

/// An ask that ended: what was asked, the answer's lines, and whether it gave up with no answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub ask: Ask,
    pub lines: Vec<String>,
    pub gave_up: bool,
    /// The server was not ready for it, and takes it after so many seconds.
    pub later: Option<f64>,
}

/// The asks open, one of each kind.
#[derive(Debug, Clone, Default)]
pub struct QuietAsks {
    open: Vec<Open>,
    /// How the server refuses the quests' command too soon after another.
    pub quests_wait: Option<QuestWait>,
}

impl QuietAsks {
    /// Send `ask` unless one like it is open: quietly where `quiet` (the world allows it), else
    /// as if typed, its answer left in the chat. Whether it was sent.
    pub fn ask(&mut self, ask: Ask, now: f64, quiet: bool, out: &mut crate::ui::Outcome) -> bool {
        self.ask_as(ask, ask.command(), now, quiet, out)
    }

    /// [`Self::ask`] sending `text`, the ask's command with its words (the ability named).
    pub fn ask_as(
        &mut self,
        ask: Ask,
        text: &str,
        now: f64,
        quiet: bool,
        out: &mut crate::ui::Outcome,
    ) -> bool {
        if self.open.iter().any(|o| o.ask == ask) {
            return false;
        }
        out.requests
            .push(pyreal_client_contract::UiRequest::ChatLine {
                text: text.to_owned(),
                window: pyreal_client_contract::chat::interface::window::MAIN,
            });
        self.open.push(Open {
            ask,
            sent_at: now,
            last: None,
            whole: false,
            shown: !quiet,
            later: None,
            lines: Vec::new(),
        });
        true
    }

    /// The player's own command makes `ask` at `now`: its answer is read and stays in the chat.
    pub fn follow(&mut self, ask: Ask, now: f64) {
        if !self.asking(ask) {
            self.open.push(Open {
                ask,
                sent_at: now,
                last: None,
                whole: false,
                shown: true,
                later: None,
                lines: Vec::new(),
            });
        }
    }

    /// Whether `ask` is open.
    #[must_use]
    pub fn asking(&self, ask: Ask) -> bool {
        self.open.iter().any(|o| o.ask == ask)
    }

    /// The asks open.
    pub fn open_asks(&self) -> impl Iterator<Item = Ask> + '_ {
        self.open.iter().map(|o| o.ask)
    }

    /// The player typed `text`: an ask of the same command leaves its answer in the chat.
    pub fn typed(&mut self, text: &str) {
        for o in &mut self.open {
            // A website code never shows.
            if o.ask != Ask::WebLogin && o.ask.typed_by(text) {
                o.shown = true;
            }
        }
    }

    /// This frame's `lines` at `now`: the open asks take the lines of their answers; which of
    /// `lines` they keep out of the chat, by place.
    pub fn sort(&mut self, lines: &[ChatLine], now: f64) -> Vec<usize> {
        let mut hidden = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let text = crate::ui::hud::chat_links(&line.text).0;
            for o in &mut self.open {
                // The world answers as its own messages, never as a player speaking.
                if o.whole || now - o.sent_at > o.ask.give_up() || !o.ask.takes_type(line.chat_type)
                {
                    continue;
                }
                if let Some(whole) = o.ask.answers_after(&text, &o.lines) {
                    o.lines.push(text.clone());
                    o.last = Some(now);
                    o.whole |= whole;
                    if !o.shown {
                        hidden.push(i);
                    }
                    break;
                }
                // A server answers commands in order, so the first refusal is this ask's.
                let wait = self.quests_wait.filter(|w| {
                    o.ask == Ask::Quests && o.lines.is_empty() && text.starts_with(w.refusal)
                });
                if let Some(wait) = wait {
                    o.later = Some(wait.seconds);
                    o.whole = true;
                    if !o.shown {
                        hidden.push(i);
                    }
                    break;
                }
            }
        }
        hidden
    }

    /// The asks that ended by `now`: answered and settled, or given up.
    pub fn finished(&mut self, now: f64) -> Vec<Answer> {
        let mut done = Vec::new();
        self.open.retain(|o| {
            let settled = o.whole || o.last.is_some_and(|t| now - t >= SETTLED);
            let gave_up = now - o.sent_at > o.ask.give_up();
            if settled || gave_up {
                done.push(Answer {
                    ask: o.ask,
                    lines: o.lines.clone(),
                    gave_up: o.lines.is_empty() && o.later.is_none(),
                    later: o.later,
                });
                false
            } else {
                true
            }
        });
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> ChatLine {
        ChatLine {
            chat_type: 0,
            text: text.into(),
            window: 0,
        }
    }

    const QUEST: &str = "stipendtimer_0812 - 4 solves (1764000000)\"Stipend\" -1 604800";

    #[test]
    fn a_quest_log_reads_its_quests_and_ends_at_its_last_line() {
        let mut q = QuietAsks::default();
        let mut out = crate::ui::Outcome::default();
        q.ask_as(Ask::Quests, "@questlog", 0.0, true, &mut out);
        let lines = [
            line("\u{7}QL|depotquest|3|500|-1|72000|Depot run"),
            line("Someone nearby waves."),
            line("\u{7}QL|END"),
        ];
        assert_eq!(q.sort(&lines, 0.5), [0, 2]);
        let done = q.finished(0.5);
        assert!(done.len() == 1 && !done[0].gave_up, "it ends at once");
        let quests: Vec<_> = done[0].lines.iter().filter_map(|l| quest_line(l)).collect();
        assert_eq!(quests.len(), 1);
        assert_eq!((quests[0].solves, quests[0].min_delta), (3, 72_000));
        assert!(Ask::Quests.typed_by("@questlog"));
    }

    #[test]
    fn a_server_that_was_not_ready_is_kept_out_of_the_chat_only_for_an_ask_of_ours() {
        let early = "To prevent abuse, you can only issue this player command every 3 seconds.";
        let mut q = QuietAsks::default();
        let mut out = crate::ui::Outcome::default();
        // Elsewhere the words mean nothing.
        q.ask(Ask::Quests, 0.0, true, &mut out);
        assert!(q.sort(&[line(early)], 0.1).is_empty());
        let mut q = QuietAsks {
            quests_wait: pyreal_client_runtime::known_servers::facts(Some("jawntide")).quests_wait,
            ..QuietAsks::default()
        };
        assert!(q.sort(&[line(early)], 0.0).is_empty(), "the player's own");
        q.ask(Ask::Quests, 1.0, true, &mut out);
        assert_eq!(
            q.sort(&[line(early), line(early)], 1.2),
            [0],
            "one ask, one"
        );
        let done = q.finished(1.2);
        assert_eq!((done[0].later, done[0].gave_up), (Some(3.0), false));
        // Once the list has begun a refusal answers something else.
        q.ask(Ask::Quests, 5.0, true, &mut out);
        assert_eq!(q.sort(&[line(QUEST), line(early)], 5.1), [0]);
    }

    #[test]
    fn a_quest_without_a_record_ends_at_its_time() {
        let bare = quest_line("customkill - 3 solves (1797602179)").expect("a quest");
        assert_eq!((bare.solves, bare.last), (3, 1_797_602_179));
        assert_eq!((bare.max_solves, bare.min_delta), (-1, 0));
        assert_eq!(quest_line("customkill - 3 solves (12) or so"), None);
    }

    #[test]
    fn a_myquests_line_reads_its_quest() {
        let q = quest_line(QUEST).expect("a quest");
        assert_eq!(q.name, "stipendtimer_0812");
        assert_eq!(
            (q.solves, q.last, q.max_solves, q.min_delta),
            (4, 1_764_000_000, -1, 604_800)
        );
        assert_eq!(q.message, "Stipend");
        let odd = "a - b - 1 solves (5)\"Say \"hi\" twice\" 3 60";
        let q = quest_line(odd).expect("a quest with quotes in its message");
        assert_eq!(
            (q.name.as_str(), q.message.as_str()),
            ("a - b", "Say \"hi\" twice")
        );
        let spaced = quest_line("a - 1 solves (5) \"With a space\" -1 60").expect("Conquest's");
        assert_eq!((spaced.last, spaced.message.as_str()), (5, "With a space"));
        for not in ["You have 4 solves left.", ""] {
            assert!(quest_line(not).is_none(), "{not}");
        }
    }

    #[test]
    fn a_quiet_ask_takes_only_its_answer_in_the_order_lines_come_and_the_rest_go_on() {
        let mut q = QuietAsks::default();
        let mut out = crate::ui::Outcome::default();
        assert!(q.ask(Ask::Quests, 10.0, true, &mut out));
        assert!(
            !q.ask(Ask::Quests, 10.1, true, &mut out),
            "one of a kind at a time"
        );
        assert_eq!(out.requests.len(), 1);
        let burst = [
            line("Borin says, \"hello\""),
            line(QUEST),
            line("You hit the drudge for 12 points of damage!"),
            line("pathwardenfound - 1 solves (1764000100)\"\" 1 0"),
        ];
        assert_eq!(q.sort(&burst, 10.5), [1, 3]);
        assert!(q.finished(11.0).is_empty(), "not yet settled");
        let done = q.finished(11.6);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].lines.len(), 2);
        assert!(!done[0].gave_up);
        // Ended, a later answer line shows in the chat.
        assert!(q.sort(&[line(QUEST)], 12.0).is_empty());
        // A player saying the answer's words is never taken.
        q.ask(Ask::Quests, 20.0, true, &mut out);
        let said = ChatLine {
            chat_type: 2,
            ..line(QUEST)
        };
        assert!(q.sort(&[said], 20.1).is_empty());
    }

    #[test]
    fn dreamweave_s_asks_take_their_system_lines_and_a_typed_command_shows_its_answer() {
        let mut q = QuietAsks::default();
        let mut out = crate::ui::Outcome::default();
        assert!(q.ask(Ask::Bank, 0.0, true, &mut out));
        let sys = |t: &str| ChatLine {
            chat_type: 5,
            ..line(t)
        };
        let reply = [
            sys("[BANK] Your balances:"),
            ChatLine {
                chat_type: 3,
                ..line("[BANK] Luminance: 1")
            },
            sys("[BANK] Luminance: 8,904,758"),
            sys("You hit the drudge for 12 points of damage!"),
            sys("[BANK] Type /bank for the full list of commands."),
        ];
        assert_eq!(q.sort(&reply, 0.5), [0, 2, 4], "a tell is never taken");
        assert_eq!(q.finished(0.5)[0].ask, Ask::Bank);
        let level = boards::by_key("level").expect("a board");
        q.ask(Ask::Board(level), 1.0, true, &mut out);
        q.typed("/top level");
        let board = line("=== Level Leaderboard (Top 20) ===\n1. Alpha - 344");
        assert!(q.sort(&[board], 1.5).is_empty(), "the player asked too");
        q.ask(Ask::WebLogin, 2.0, true, &mut out);
        q.typed("/weblogin");
        let code = line("[WEB] Launch code: x (single use)");
        assert_eq!(
            q.sort(&[code], 9.0),
            [0],
            "a code is never shown, and waits longer"
        );
        assert!(Ask::Bank.typed_by("/bank") && Ask::AbilityPoints.typed_by("/Abilities  points"));
        assert!(!Ask::OfflineBonus.typed_by("/offlinebonuses"));
    }

    #[test]
    fn an_ask_with_no_answer_gives_up_and_a_late_answer_shows() {
        let mut q = QuietAsks::default();
        let mut out = crate::ui::Outcome::default();
        q.ask(Ask::Quests, 0.0, true, &mut out);
        assert!(q.finished(4.9).is_empty());
        assert!(
            q.sort(&[line(QUEST)], 5.5).is_empty(),
            "too late to be taken"
        );
        let done = q.finished(5.5);
        assert!(done[0].gave_up);
        assert!(!q.asking(Ask::Quests));
    }

    #[test]
    fn a_refusal_ends_the_ask_at_once_and_the_player_s_own_ask_shows_its_answer() {
        let mut q = QuietAsks::default();
        let mut out = crate::ui::Outcome::default();
        q.ask(Ask::Quests, 0.0, true, &mut out);
        let refused = line("The command \"myquests\" is not currently enabled on this server.");
        assert_eq!(q.sort(&[refused], 0.2), [0]);
        assert_eq!(q.finished(0.2).len(), 1);
        q.ask(Ask::Quests, 1.0, true, &mut out);
        q.typed("@myquests");
        assert!(
            q.sort(&[line(QUEST)], 1.2).is_empty(),
            "the player asked too"
        );
        let mut q = QuietAsks::default();
        q.ask(Ask::Quests, 0.0, false, &mut out);
        assert!(
            q.sort(&[line("Quest list is empty.")], 0.1).is_empty(),
            "a world that keeps quiet asks off sees the answer"
        );
        assert_eq!(q.finished(0.1)[0].lines, ["Quest list is empty."]);
    }
}
