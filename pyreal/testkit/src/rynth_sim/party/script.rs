//! A party scenario, a TOML file: several players, each with a character, settings and a script of
//! what its player does, and what the run must come to. The ones the test kit carries are in
//! `rynth-sim/party/`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// One party scenario.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Party {
    pub name: String,
    pub about: String,
    /// The most game minutes it runs; it ends a little after every script has.
    pub minutes: f64,
    /// Why it fails for now, for one that shows a known gap.
    #[serde(default)]
    pub known: Option<String>,
    /// Lines at the server's console before the characters are made, and once they are.
    #[serde(default)]
    pub console: Vec<String>,
    #[serde(default)]
    pub console_after: Vec<String>,
    /// The world's policy, as it would publish it.
    #[serde(default)]
    pub policy: Option<toml::Table>,
    #[serde(rename = "player")]
    pub players: Vec<Player>,
    /// Item classes the players together must never have more or less of.
    #[serde(default)]
    pub conserved: Vec<u32>,
    /// Shops whose takings are checked against what they sold.
    #[serde(default, rename = "shop")]
    pub shops: Vec<ShopCheck>,
    #[serde(default, rename = "expect")]
    pub expects: Vec<Expect>,
}

/// One player.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Player {
    pub name: String,
    /// The recipe it is made from, by its file's name in `rynth-sim/party/recipes`.
    pub recipe: String,
    /// `<cell> <x> <y> <z> [<qw> <qx> <qy> <qz>]`, the cell in hex.
    pub at: String,
    /// `npk`, `pk` or `pklite`.
    #[serde(default = "npk")]
    pub pk: String,
    /// It knows every spell a scroll teaches.
    #[serde(default)]
    pub every_spell: bool,
    /// Items given on top of the recipe's, one stack for each line.
    #[serde(default)]
    pub items: Vec<Item>,
    /// Its RynthSuite settings, by section and key.
    #[serde(default)]
    pub settings: toml::Table,
    /// Files of its RynthSuite folder, by their path under the world's (`Nav/Follow.nav`).
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    #[serde(default, rename = "step")]
    pub steps: Vec<Step>,
}

fn npk() -> String {
    "npk".into()
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub class: u32,
    #[serde(default = "one")]
    pub count: u32,
}

const fn one() -> u32 {
    1
}

/// One step of a player's script: once `after` seconds have gone since the step before and what
/// `until` names has come since then, do each of `act` ([`Act`]).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(default)]
    pub after: f64,
    /// See [`Until`].
    pub until: Option<String>,
    #[serde(default = "a_minute")]
    pub max_wait: f64,
    /// Go on when the wait runs out; else that fails the run.
    #[serde(default)]
    pub or_go_on: bool,
    #[serde(default)]
    pub act: Vec<String>,
    #[serde(default)]
    pub say: String,
}

const fn a_minute() -> f64 {
    60.0
}

/// A shop's books: each item of `class` it no longer has brought at least `price`, in `money`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShopCheck {
    pub who: String,
    pub class: u32,
    pub price: i64,
    pub money: Vec<Money>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Money {
    pub class: u32,
    pub worth: i64,
}

/// How often something happened, or how a holding changed, by the run's end.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    /// What this proves, in a sentence.
    pub about: String,
    pub who: String,
    /// The chat its client showed holds this.
    pub chat: Option<String>,
    /// Its RynthSuite log holds this.
    pub log: Option<String>,
    /// The server's facts of this kind about it, those whose keys hold `with`'s values.
    pub fact: Option<String>,
    #[serde(default)]
    pub with: toml::Table,
    pub at_least: Option<usize>,
    pub at_most: Option<usize>,
    /// The class whose count changed by `change` from start to end.
    pub class: Option<u32>,
    pub change: Option<i64>,
}

impl Party {
    /// Read the scenario in `path`, its scripts checked.
    ///
    /// # Errors
    /// A file that does not read or parse, or a script line that is no act or wait.
    pub fn read(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let p: Self = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        for player in &p.players {
            for s in &player.steps {
                for a in &s.act {
                    Act::parse(a).map_err(|e| format!("{}: {}: {e}", p.name, player.name))?;
                }
                if let Some(u) = &s.until {
                    Until::parse(u).map_err(|e| format!("{}: {}: {e}", p.name, player.name))?;
                }
            }
        }
        for who in p
            .expects
            .iter()
            .map(|e| &e.who)
            .chain(p.shops.iter().map(|s| &s.who))
        {
            if !p.players.iter().any(|x| x.name == *who) {
                return Err(format!("{}: no player is called {who}", p.name));
            }
        }
        Ok(p)
    }
}

/// The party scenarios the test kit carries.
#[must_use]
pub fn folder() -> PathBuf {
    super::super::scenario::folder().join("party")
}

/// What a script waits for.
#[derive(Debug, Clone, PartialEq)]
pub enum Until {
    /// `chat <words>`: a chat line holding the words.
    Chat(String),
    /// `log <words>`: a RynthSuite log line holding them.
    Log(String),
    /// `sees <player>`: the player is in view.
    Sees(String),
    /// `trade open`, `closed`, `theirs <n>`, `mine <n>`, `they accepted`, `i accepted`.
    TradeOpen,
    TradeClosed,
    Theirs(usize),
    Mine(usize),
    TheyAccepted,
    IAccepted,
    /// `stance peace` or `stance combat`.
    Combat(bool),
    /// `fact <player> <kind>`: the server's fact of that kind about the player.
    Fact(String, String),
    /// `world in`, `world out`: this player, portal space being out of it.
    InWorld(bool),
    /// `navigated`: the journey by `navigate` is over, however it ended.
    Navigated,
}

impl Until {
    /// # Errors
    /// Words that are no wait.
    pub fn parse(s: &str) -> Result<Self, String> {
        let (verb, rest) = s.split_once(' ').unwrap_or((s, ""));
        let number = |s: &str| s.parse::<usize>().map_err(|_| format!("{s} is no number"));
        Ok(match (verb, rest) {
            ("chat", w) if !w.is_empty() => Self::Chat(w.into()),
            ("log", w) if !w.is_empty() => Self::Log(w.into()),
            ("sees", w) if !w.is_empty() => Self::Sees(w.into()),
            ("trade", "open") => Self::TradeOpen,
            ("trade", "closed") => Self::TradeClosed,
            ("trade", "they accepted") => Self::TheyAccepted,
            ("trade", "i accepted") => Self::IAccepted,
            ("trade", w) if w.starts_with("theirs ") => Self::Theirs(number(&w[7..])?),
            ("trade", w) if w.starts_with("mine ") => Self::Mine(number(&w[5..])?),
            ("stance", "peace") => Self::Combat(false),
            ("stance", "combat") => Self::Combat(true),
            ("navigated", "") => Self::Navigated,
            ("world", "in") => Self::InWorld(true),
            ("world", "out") => Self::InWorld(false),
            ("fact", w) => {
                // The kind is the last word; a player's name may be two.
                let (who, kind) = w.rsplit_once(' ').ok_or("fact <player> <kind>")?;
                Self::Fact(who.into(), kind.into())
            }
            _ => return Err(format!("\"{s}\" is no wait")),
        })
    }
}

/// A movement key a script holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Forward,
    Back,
    Left,
    Right,
}

/// What a player does, as the scripts write it.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// `say <line>`: the line typed in the chat entry (`/tell X, words` too).
    Say(String),
    /// `ra <words>`: RynthSuite's own command.
    Ra(Vec<String>),
    /// `on <feature>`, `off <feature>`: a RynthSuite switch.
    Switch(String, bool),
    /// `press hunt`, `press patrol`: the dashboard's Hunt key (`true`) or Patrol key, pressed as
    /// the RynthAi panel presses it.
    Press(bool),
    /// `set <key> <value>`: a setting by its name in `automation::knobs`, as the windows change it.
    Set(String, String),
    /// `trade <player>`: open a trade.
    Trade(String),
    /// `add <class> [<stack>]`: an item of the class, of that stack size, into the trade.
    Add(u32, Option<u32>),
    Accept,
    Decline,
    Reset,
    Close,
    /// `stance peace`, `stance combat`.
    Stance(bool),
    /// `cast <spell> <player or self>`.
    Cast(u32, String),
    /// `attack <player>`: one swing or shot.
    Attack(String),
    /// `fight <player> <spell or weapon>`: cast or swing at them again and again; `fight nobody`
    /// stops.
    Fight(Option<(String, Option<u32>)>),
    /// `go <cell> <x> <y> <z>`: walk there by the client's journey planner.
    Go(String),
    /// `hold <key>`, `release <key>`: a movement key pressed and let go by hand: `forward`,
    /// `back`, `left` or `right` (the turning keys).
    Key(Way, bool),
    /// `journey <cell>`: go there by the planner, through portals too.
    Journey(u32),
    /// `navigate <ns> <ew> [<up> [<cell>]]`: Navigate to those map coordinates, north and east
    /// positive, on the land there, or at height `up` and in `cell` as Navigate asks for a place
    /// its list gives them for.
    Navigate(f64, f64, Option<(f32, Option<u32>)>),
    /// `fellowship <name>`, `recruit <player>`, `leave`, and `join` for one who takes any
    /// invitation.
    Fellowship(String),
    Recruit(String),
    LeaveFellowship,
    TakeFellowship,
    /// `link down`, `link up`: the network cable.
    Link(bool),
    /// `logoff`: the character leaves, and the client with it.
    LogOff,
    /// `console <line>`: a line at the server's console (`{me}` is this character).
    Console(String),
    /// `chaos <seconds> <player>`: trade with them and press the window's buttons at random.
    Chaos(f64, String),
}

impl Act {
    /// # Errors
    /// Words that are no act.
    pub fn parse(s: &str) -> Result<Self, String> {
        let (verb, rest) = s.split_once(' ').unwrap_or((s, ""));
        let num = |s: &str| s.parse::<u32>().map_err(|_| format!("{s} is no number"));
        let named = |s: &str| {
            if s.is_empty() {
                Err(format!("{verb} whom?"))
            } else {
                Ok(s.to_owned())
            }
        };
        Ok(match verb {
            "say" => Self::Say(named(rest)?),
            "ra" => Self::Ra(rest.split_whitespace().map(str::to_owned).collect()),
            "on" => Self::Switch(named(rest)?, true),
            "off" => Self::Switch(named(rest)?, false),
            "press" if rest == "hunt" || rest == "patrol" => Self::Press(rest == "hunt"),
            "set" => {
                let (key, value) = rest.split_once(' ').ok_or("set <key> <value>")?;
                Self::Set(key.into(), value.into())
            }
            "trade" => Self::Trade(named(rest)?),
            "add" => match rest.split_once(' ') {
                Some((class, n)) => Self::Add(num(class)?, Some(num(n)?)),
                None => Self::Add(num(rest)?, None),
            },
            "accept" => Self::Accept,
            "decline" => Self::Decline,
            "reset" => Self::Reset,
            "close" => Self::Close,
            "stance" if rest == "peace" || rest == "combat" => Self::Stance(rest == "combat"),
            "cast" => {
                let (spell, whom) = rest.split_once(' ').ok_or("cast <spell> <whom>")?;
                Self::Cast(num(spell)?, whom.into())
            }
            "attack" => Self::Attack(named(rest)?),
            "fight" if rest == "nobody" => Self::Fight(None),
            "fight" => {
                let (whom, with) = rest.rsplit_once(' ').ok_or("fight <whom> <with>")?;
                let spell = if with == "weapon" {
                    None
                } else {
                    Some(num(with)?)
                };
                Self::Fight(Some((whom.into(), spell)))
            }
            "go" => Self::Go(named(rest)?),
            "hold" | "release" => {
                let way = match rest {
                    "forward" => Way::Forward,
                    "back" => Way::Back,
                    "left" => Way::Left,
                    "right" => Way::Right,
                    _ => return Err(format!("\"{rest}\" is no movement key")),
                };
                Self::Key(way, verb == "hold")
            }
            "journey" => Self::Journey(
                u32::from_str_radix(rest.trim_start_matches("0x"), 16)
                    .map_err(|_| format!("{rest} is no cell"))?,
            ),
            "navigate" => {
                let usage = "navigate <ns> <ew> [<up> [<cell>]]";
                let mut words = rest.split(' ');
                let part = |s: Option<&str>| {
                    let s = s.ok_or(usage)?;
                    s.parse::<f64>().map_err(|_| format!("{s} is no number"))
                };
                let (ns, ew) = (part(words.next())?, part(words.next())?);
                let up = words.next().map(|w| part(Some(w))).transpose()?;
                let cell = words
                    .next()
                    .map(|w| u32::from_str_radix(w, 16).map_err(|_| format!("{w} is no cell")))
                    .transpose()?;
                #[allow(clippy::cast_possible_truncation)] // LINT-OK: a height in metres.
                Self::Navigate(ns, ew, up.map(|z| (z as f32, cell)))
            }
            "fellowship" => Self::Fellowship(named(rest)?),
            "recruit" => Self::Recruit(named(rest)?),
            "leave" => Self::LeaveFellowship,
            "join" => Self::TakeFellowship,
            "link" if rest == "up" || rest == "down" => Self::Link(rest == "up"),
            "logoff" => Self::LogOff,
            "console" => Self::Console(named(rest)?),
            "chaos" => {
                let (secs, whom) = rest.split_once(' ').ok_or("chaos <seconds> <whom>")?;
                Self::Chaos(
                    secs.parse().map_err(|_| format!("{secs} is no number"))?,
                    whom.into(),
                )
            }
            _ => return Err(format!("\"{s}\" is no act")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_party_scenarios_the_test_kit_carries_read() {
        let mut n = 0;
        for e in std::fs::read_dir(folder()).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "toml") {
                let p = Party::read(&e.path()).unwrap();
                assert_eq!(
                    Some(p.name.as_str()),
                    e.path().file_stem().unwrap().to_str()
                );
                n += 1;
            }
        }
        assert!(n > 0);
    }

    #[test]
    fn acts_and_waits_read_names_of_two_words() {
        assert_eq!(
            Act::parse("set rynth.loot_names Iron Key"),
            Ok(Act::Set("rynth.loot_names".into(), "Iron Key".into()))
        );
        assert_eq!(
            Act::parse("fight Old Tam 81").unwrap(),
            Act::Fight(Some(("Old Tam".into(), Some(81))))
        );
        assert_eq!(
            Until::parse("fact Old Tam died").unwrap(),
            Until::Fact("Old Tam".into(), "died".into())
        );
        assert_eq!(
            Act::parse("navigate -14.6 62.05").unwrap(),
            Act::Navigate(-14.6, 62.05, None)
        );
        assert_eq!(
            Act::parse("navigate -14.6 62.05 12.5").unwrap(),
            Act::Navigate(-14.6, 62.05, Some((12.5, None)))
        );
        assert_eq!(
            Act::parse("navigate 12.7 28.4 12.5 A9B40102").unwrap(),
            Act::Navigate(12.7, 28.4, Some((12.5, Some(0xA9B4_0102))))
        );
        assert_eq!(Act::parse("press hunt"), Ok(Act::Press(true)));
        assert_eq!(Act::parse("press patrol"), Ok(Act::Press(false)));
        assert!(Act::parse("press").is_err());
        assert!(Act::parse("press combat").is_err());
        assert_eq!(Act::parse("hold left"), Ok(Act::Key(Way::Left, true)));
        assert_eq!(Act::parse("release left"), Ok(Act::Key(Way::Left, false)));
        assert!(Act::parse("hold up").is_err());
        assert!(Act::parse("dance").is_err());
        assert!(Until::parse("trade maybe").is_err());
    }
}
