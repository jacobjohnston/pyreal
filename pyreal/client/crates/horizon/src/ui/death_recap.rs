//! The death recap: what killed the player and the last hits they took, on the Journal's Deaths
//! tab, which opens on a death. Each character keeps its own deaths on each world, the newest
//! first, in a file in the settings folder ([`file_name`]), until the player removes them.
//!
//! The client keeps a rolling record of the damage, drains and healing the player took, read from
//! the combat lines in chat as the floating combat numbers read them: the last fifteen seconds,
//! and no more than twenty entries. It also keeps the player's health over those seconds. A death
//! is the character's death count going up, as the corpse marker reads it, or the game's own
//! line telling the player they died, which also names the killer. Without that line the killer
//! is the one who dealt the last hit.
//!
//! The killer is the one the game's death report names by object id, else the one its death line
//! names, else the last dealer; a report with no killer, or the player, means none (a fall,
//! `@die`). The items lost, from the line that comes a few seconds after the death, and the vitae
//! penalty, from its enchantment, are shown too.
//!
//! The game sends no hit line for the blow that kills, only its death line. Unless the last hit
//! seen took all the health the player had, the killing blow is added from the health they had
//! left, with the killer and damage type the death line gives.
//!
//! DreamWeave ends its death line with the killing blow's numbers, " (Killing blow: 30 damage.
//! You had 16/343 health.)". The ending is read wherever a line has it, and the blow takes its
//! damage from it.
//!
//! The file holds a line of JSON for a death. A death is added at its end as it comes, and again
//! whenever more of it is learnt: the last line with its number is the one that counts. Only
//! removing a death, and reading a file with outdated lines, write the file anew.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

use crate::ui::combat_numbers::{self, Element, Over, Shown, Side};
use crate::ui::corpse::{CorpseMarker, CorpseNews};
use crate::ui::game::GameState;

/// How long the record reaches back, in seconds.
pub const KEEP_SECONDS: f64 = 15.0;

/// The most entries the record keeps.
pub const KEEP_ENTRIES: usize = 20;

/// How often the health is sampled, in seconds.
pub const HEALTH_STEP: f64 = 0.25;

/// How long after a death, in seconds, its other signal (the death count or the game's line) and
/// its last hits may still arrive and count towards it.
pub const LATE_SECONDS: f64 = 3.0;

/// How long after a death, in seconds, the game's line about the items it cost still counts.
pub const LOSS_SECONDS: f64 = 30.0;

/// The settings file's key for opening the recap on a death.
pub const OPENS_KEY: &str = "death-recap-opens";

/// The lines the game sends the player who died, with the killing blow's damage type and whether
/// it was critical, as far as each line tells: `{1}` is the killer, `{0}` the player.
pub const DEATH_LINES: [(&str, Option<Element>, bool); 38] = [
    ("{1} splits you apart!", Some(Element::Physical), false),
    ("{1} cleaves you in twain!", Some(Element::Physical), false),
    (
        "You are torn to ribbons by {1}'s assault!",
        Some(Element::Physical),
        false,
    ),
    (
        "{1}'s killing blow nearly turns you inside-out!",
        Some(Element::Physical),
        false,
    ),
    ("{1} runs you through!", Some(Element::Physical), false),
    (
        "You are fatally punctured by {1}!",
        Some(Element::Physical),
        false,
    ),
    (
        "Your perforated corpse falls before {1}!",
        Some(Element::Physical),
        false,
    ),
    (
        "Your death is preceded by a sharp, stabbing pain, courtesy of {1}!",
        Some(Element::Physical),
        false,
    ),
    (
        "{1} beats you to a lifeless pulp!",
        Some(Element::Physical),
        false,
    ),
    (
        "Your body is shattered by {1}'s attack!",
        Some(Element::Physical),
        false,
    ),
    (
        "The force of {1}'s assault flattens you!",
        Some(Element::Physical),
        false,
    ),
    (
        "The thunder of {1} crushing {0} is followed by the deafening silence of your death!",
        Some(Element::Physical),
        false,
    ),
    ("{1} brings you to a fiery end!", Some(Element::Fire), false),
    (
        "You are reduced to cinders by {1}!",
        Some(Element::Fire),
        false,
    ),
    (
        "You are incinerated by {1}'s assault!",
        Some(Element::Fire),
        false,
    ),
    (
        "Your seared corpse smolders before {1}!",
        Some(Element::Fire),
        false,
    ),
    ("{1}'s attack stops you cold!", Some(Element::Cold), false),
    (
        "{1}'s assault sends you to an icy death!",
        Some(Element::Cold),
        false,
    ),
    (
        "You suffer a frozen fate at the hands of {1}!",
        Some(Element::Cold),
        false,
    ),
    (
        "You are liquified by {1}'s attack!",
        Some(Element::Acid),
        false,
    ),
    (
        "Your last strength dissolves before {1}!",
        Some(Element::Acid),
        false,
    ),
    (
        "{1} reduces you to a sizzling, oozing mass!",
        Some(Element::Acid),
        false,
    ),
    (
        "Blistered by {1}'s lightning, you die!",
        Some(Element::Electric),
        false,
    ),
    (
        "Electricity from {1}'s attack tears you apart!",
        Some(Element::Electric),
        false,
    ),
    (
        "{1}'s lightning coruscates over your mortal remains!",
        Some(Element::Electric),
        false,
    ),
    (
        "You are dessicated by {1}'s attack!",
        Some(Element::Nether),
        false,
    ),
    (
        "Your last strength withers before {1}!",
        Some(Element::Nether),
        false,
    ),
    (
        "{1} reduces you to a drained, twisted corpse!",
        Some(Element::Nether),
        false,
    ),
    ("{1} obliterates you!", None, true),
    ("{1} smites you mightily!", None, true),
    ("{1} knocks you into next Morningthaw!", None, true),
    ("You are utterly destroyed by {1}'s attack!", None, true),
    (
        "You catch {1}'s attack, with dire consequences!",
        None,
        true,
    ),
    (
        "{1} slays you viciously enough to impart death several times over!",
        None,
        true,
    ),
    (
        "The deadly force of {1}'s attack is so strong that your ancestors feel it!",
        None,
        true,
    ),
    (
        "{1} sends you to your death so violently that even the lifestone flinches!",
        None,
        true,
    ),
    ("You were killed by {1}!", None, false),
    ("You died!", None, false),
];

/// What the game's death line tells of a death.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Death {
    pub killer: Option<String>,
    pub element: Option<Element>,
    pub critical: bool,
    /// The line, without its timestamp and without the killing blow's numbers.
    pub line: String,
    /// The killing blow's numbers, when the line ends with them.
    pub blow: Option<Blow>,
}

/// The killing blow's numbers, as a death line's ending gives them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blow {
    /// The damage it dealt.
    pub damage: u32,
    /// The health the player had before it.
    pub health: u32,
    /// The most health the player had.
    pub max: u32,
}

/// What opens the ending a death line gives the killing blow's numbers in.
const BLOW_OPENS: &str = "(Killing blow: ";

/// `text` without the ending " (Killing blow: N damage. You had x/max health.)", and the
/// ending's numbers; `None` for a line without one.
#[must_use]
pub fn split_blow(text: &str) -> Option<(String, Blow)> {
    /// The whole number `s` starts with, commas and all, and what follows it.
    fn number(s: &str) -> Option<(u32, &str)> {
        let end = s
            .find(|c: char| !c.is_ascii_digit() && c != ',')
            .unwrap_or(s.len());
        let n = s[..end].replace(',', "").parse().ok()?;
        Some((n, &s[end..]))
    }
    let at = text.find(BLOW_OPENS)?;
    let (damage, rest) = number(&text[at + BLOW_OPENS.len()..])?;
    let (health, rest) = number(rest.strip_prefix(" damage. You had ")?)?;
    let (max, rest) = number(rest.strip_prefix('/')?)?;
    let after = rest.strip_prefix(" health.)")?;
    let line = format!("{}{after}", text[..at].trim_end());
    Some((
        line,
        Blow {
            damage,
            health,
            max,
        },
    ))
}

/// What an entry of the record did to the player's health.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Damage,
    /// Health drained by life magic.
    Drain,
    Healing,
    /// An attack the player evaded.
    Evaded,
    /// A spell the player resisted.
    Resisted,
}

impl Kind {
    /// Whether it took health.
    #[must_use]
    pub const fn hurts(self) -> bool {
        matches!(self, Self::Damage | Self::Drain)
    }
}

/// One hit the player took, or healing they got.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Taken {
    /// When it came, on its death's clock ([`Recap::at`]).
    pub at: f64,
    /// Who dealt or gave it, when the line names them.
    pub by: Option<Over>,
    pub kind: Kind,
    pub amount: u32,
    pub element: Element,
    pub critical: bool,
    /// Whether this was the blow that killed, and whether it was seen or worked out.
    pub killing: Option<Killing>,
}

/// How the killing blow is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Killing {
    /// Its hit line came and took all the health left.
    Seen,
    /// No hit line came: its amount is the health left, and its type is the death line's.
    FromHealth,
    /// No hit line came: its amount is the damage the death line's ending gives.
    Told,
}

impl Taken {
    /// The words for who dealt or gave it.
    #[must_use]
    pub fn source(&self) -> &str {
        match &self.by {
            Some(Over::Named(name)) => name,
            Some(Over::Player) => "You",
            None => "Unknown",
        }
    }

    /// The words for what it was: the damage's type, a drain or healing, and a critical hit.
    #[must_use]
    pub fn type_words(&self) -> String {
        let worked_out = matches!(self.killing, Some(Killing::FromHealth | Killing::Told));
        if worked_out && self.element == Element::Health {
            return if self.critical {
                "Killing blow, critical".to_owned()
            } else {
                "Killing blow".to_owned()
            };
        }
        let kind = match (self.kind, self.element) {
            (Kind::Evaded | Kind::Resisted, _) => return String::new(),
            (Kind::Healing, _) => "Healing",
            (Kind::Drain, _) => "Drain",
            (Kind::Damage, Element::Physical) => "Physical",
            (Kind::Damage, Element::Fire) => "Fire",
            (Kind::Damage, Element::Cold) => "Cold",
            (Kind::Damage, Element::Acid) => "Acid",
            (Kind::Damage, Element::Electric) => "Lightning",
            (Kind::Damage, Element::Nether) => "Nether",
            (Kind::Damage, Element::Health) => "Health",
            (Kind::Damage, Element::Stamina) => "Stamina",
            (Kind::Damage, Element::Mana) => "Mana",
        };
        let mut words = kind.to_owned();
        if self.critical {
            words.push_str(", critical");
        }
        if self.killing.is_some() {
            words.push_str(", killing blow");
        }
        words
    }

    /// The amount as the tab shows it: healing with a plus, the rest with a minus.
    #[must_use]
    pub fn amount_words(&self) -> String {
        match self.kind {
            Kind::Healing => format!("+{}", self.amount),
            Kind::Evaded => "Evaded".to_owned(),
            Kind::Resisted => "Resisted".to_owned(),
            Kind::Damage | Kind::Drain => format!("-{}", self.amount),
        }
    }
}

/// What is known of a death's corpse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CorpseState {
    /// A corpse marker stands where it lies.
    Marked,
    /// The player opened it.
    #[serde(alias = "Emptied")]
    Opened,
    /// It was seen to be gone.
    Gone,
}

/// One death, as the Deaths tab shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recap {
    /// Its number among the character's deaths, which the later ones' are above.
    pub number: u64,
    /// When the death came, on the wall clock in Unix seconds.
    pub wall: u64,
    /// When the death came, in the interface's seconds; 0 for one read from the file.
    #[serde(skip)]
    pub at: f64,
    /// The killer the game's death line names.
    pub named: Option<String>,
    /// The game's death line, when it came.
    pub line: Option<String>,
    /// The hits taken before the death, oldest first.
    pub taken: Vec<Taken>,
    /// The health before the death as a share of the most, oldest first, [`HEALTH_STEP`] apart
    /// and the last at the death.
    pub health: Vec<f32>,
    /// Whether the player died in a dungeon.
    pub in_dungeon: bool,
    /// The killer the game's death report gives by object id: `Some(None)` for none.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "reported")]
    pub reported: Option<Option<String>>,
    /// What the death cost in items, once the game has said.
    pub loss: Option<Loss>,
    /// The killing blow's numbers, when the game's death line gave them.
    pub blow: Option<Blow>,
    /// What is known of the corpse.
    pub corpse: Option<CorpseState>,
    /// The number of the corpse's marker, while there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<u64>,
}

/// A report in the file: `null` is one with no killer, and no report is not written.
fn reported<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(d).map(Some)
}

/// What a death cost in items, as the game says a few seconds after it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Loss {
    /// The items lost, as the game words each; none when all were kept.
    pub items: Vec<String>,
    /// How many fewer items Clutch of the Miser let the death take.
    pub miser: Option<u32>,
    /// The game said every item was kept.
    pub kept: bool,
}

impl Loss {
    /// The line the tab shows.
    #[must_use]
    pub fn words(&self) -> String {
        let mut words = if self.items.is_empty() {
            "You kept all your items.".to_owned()
        } else {
            format!("Lost {}.", self.items.join(", "))
        };
        if let Some(n) = self.miser {
            words.push_str(&format!(" Clutch of the Miser saved up to {n}."));
        }
        words
    }
}

/// What a death cost, from one of the game's lines after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LossLine {
    /// "You've lost ...!": the items, as the game words each.
    Lost(Vec<String>),
    /// All kept: "You have retained all your items", or a PK Lite death's return to the light.
    Kept,
    /// Clutch of the Miser took this many items off the count.
    Miser(u32),
}

/// One of the game's lines about what a death cost.
#[must_use]
pub fn loss_line(text: &str) -> Option<LossLine> {
    let text = combat_numbers::without_timestamp(text.trim());
    if let Some(list) = text.strip_prefix("You've lost ") {
        let list = list.trim_end_matches('!');
        let items = list
            .split(", ")
            .map(|i| {
                let i = i.strip_prefix("and ").unwrap_or(i);
                i.strip_prefix("your ").unwrap_or(i).to_owned()
            })
            .filter(|i| !i.is_empty())
            .collect();
        return Some(LossLine::Lost(items));
    }
    if text.starts_with("You have retained all your items.")
        || text.starts_with("You are enveloped in a feeling of warmth")
    {
        return Some(LossLine::Kept);
    }
    let n = text
        .strip_prefix("Your augmentation has reduced the number of items you can lose by ")?
        .trim_end_matches('!');
    Some(LossLine::Miser(n.parse().ok()?))
}

impl Recap {
    /// Who killed the player: the one the game's line names, else the one who dealt the last
    /// damage or drain.
    #[must_use]
    pub fn killer(&self) -> Option<&str> {
        match &self.reported {
            Some(Some(name)) => return Some(name),
            Some(None) => return None,
            None => {}
        }
        if let Some(name) = &self.named {
            return Some(name);
        }
        self.taken
            .iter()
            .rev()
            .find(|t| t.kind.hurts() && t.by.is_some())
            .map(Taken::source)
    }

    /// The tab's heading.
    #[must_use]
    pub fn heading(&self) -> String {
        match self.killer() {
            Some("You") => "You killed yourself".to_owned(),
            Some(killer) => format!("Killed by {killer}"),
            None => "You died".to_owned(),
        }
    }

    /// The line under the heading: the game's own death line when it names the killer, else where
    /// the killer's name came from.
    #[must_use]
    pub fn detail(&self) -> String {
        if let (Some(line), Some(_)) = (&self.line, self.killer()) {
            if self.named.is_some() || matches!(self.reported, Some(Some(_))) {
                return line.clone();
            }
        }
        if self.reported == Some(None) {
            "The game names no killer.".to_owned()
        } else if self.killer().is_some() {
            "Named from the last hit you took.".to_owned()
        } else if self
            .taken
            .iter()
            .all(|t| matches!(t.killing, Some(Killing::FromHealth | Killing::Told)))
        {
            "No hits were seen before your death.".to_owned()
        } else {
            "The hits before your death did not name who dealt them.".to_owned()
        }
    }

    /// The killing blow no hit line came for, if there is one.
    pub fn inferred_mut(&mut self) -> Option<&mut Taken> {
        self.taken
            .iter_mut()
            .find(|t| matches!(t.killing, Some(Killing::FromHealth | Killing::Told)))
    }

    /// The health graph's label: with the health before the killing blow, when the game told it.
    #[must_use]
    pub fn health_words(&self) -> String {
        match self.blow {
            Some(b) => format!("Health, {} of {} before the killing blow", b.health, b.max),
            None => "Health".to_owned(),
        }
    }

    /// Take the game's death report: the killer by object id, which also deals the worked-out
    /// blow. A killer the client does not know (`None`) leaves it to the death line.
    pub fn learn_report(&mut self, killer: Option<Option<String>>) {
        let Some(killer) = killer else {
            return;
        };
        if let Some(blow) = self.inferred_mut() {
            blow.by = killer.clone().map(Over::Named);
        }
        self.reported = Some(killer);
    }

    /// Take a line about what the death cost.
    pub fn learn_loss(&mut self, line: LossLine) {
        let loss = self.loss.get_or_insert_with(Loss::default);
        match line {
            LossLine::Lost(items) => {
                loss.items = items;
                loss.kept = false;
            }
            LossLine::Kept => {
                loss.items.clear();
                loss.kept = true;
            }
            LossLine::Miser(n) => loss.miser = Some(n),
        }
    }

    /// Take what the game's death line tells: the killer, and the worked-out blow's dealer, type
    /// and critical. The blow takes its damage from the line's ending, and is added from it when
    /// no blow was seen or worked out.
    pub fn learn(&mut self, death: Death) {
        let reported = self.reported.is_some();
        if let Some(told) = death.blow {
            self.blow = Some(told);
            if self.taken.iter().all(|t| t.killing.is_none()) {
                if self.taken.len() >= KEEP_ENTRIES {
                    self.taken.remove(0);
                }
                // The reported killer's, else the last dealer's; the line's own killer follows.
                let by = match &self.reported {
                    Some(killer) => killer.clone().map(Over::Named),
                    None => self
                        .taken
                        .iter()
                        .rev()
                        .find(|t| t.kind.hurts() && t.by.is_some())
                        .and_then(|t| t.by.clone()),
                };
                self.taken.push(Taken {
                    at: self.at,
                    by,
                    kind: Kind::Damage,
                    amount: told.damage,
                    element: Element::Health,
                    critical: false,
                    killing: Some(Killing::Told),
                });
            }
            if let Some(blow) = self.inferred_mut() {
                blow.amount = told.damage;
                blow.killing = Some(Killing::Told);
            }
        }
        if let Some(blow) = self.inferred_mut() {
            if let (Some(killer), false) = (&death.killer, reported) {
                blow.by = Some(Over::Named(killer.clone()));
            }
            if let Some(element) = death.element {
                blow.element = element;
            }
            blow.critical |= death.critical;
        }
        self.named = self.named.take().or(death.killer);
        self.line = self.line.take().or(Some(death.line));
    }

    /// The damage and drains taken, all told.
    #[must_use]
    pub fn damage_total(&self) -> u32 {
        self.taken
            .iter()
            .filter(|t| t.kind.hurts())
            .map(|t| t.amount)
            .sum()
    }

    /// Its line in the file: the hits' times from the death, and short numbers.
    fn to_line(&self) -> Option<String> {
        let mut r = self.clone();
        for t in &mut r.taken {
            t.at = ((t.at - self.at) * 100.0).round() / 100.0;
        }
        for h in &mut r.health {
            *h = (*h * 1000.0).round() / 1000.0;
        }
        serde_json::to_string(&r)
            .inspect_err(|e| tracing::warn!("a death was not kept: {e}"))
            .ok()
            .map(|line| line + "\n")
    }
}

/// The file, in the settings folder, the deaths of character `name` on the world at `address` are
/// kept in. No two characters share one: what is no letter or digit is written as its bytes.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    let safe = |t: &str| -> String {
        t.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() {
                    char::from(b).to_string()
                } else {
                    format!("_{b:02X}")
                }
            })
            .collect()
    };
    format!("horizon-deaths-{}-{}.jsonl", safe(address), safe(name))
}

/// The deaths a file holds, the oldest first, and whether it is to be written anew: it has
/// outdated lines, or its last one is cut short. A line it cannot read is passed over.
fn parse(text: &str) -> (Vec<Recap>, bool) {
    let mut deaths = BTreeMap::new();
    let mut stale = !text.is_empty() && !text.ends_with('\n');
    for line in text.lines() {
        if let Ok(r) = serde_json::from_str::<Recap>(line) {
            stale |= deaths.insert(r.number, r).is_some();
        }
    }
    (deaths.into_values().collect(), stale)
}

/// The deaths whose removing is being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// The one with this number.
    One(u64),
    All,
}

/// The rolling record, the character's deaths, and the death count it watches.
#[derive(Debug, Default)]
pub struct DeathRecap {
    /// The hits taken, oldest first.
    pub record: VecDeque<Taken>,
    /// The health samples, `(when, share of the most)`, oldest first.
    health: VecDeque<(f64, f32)>,
    /// The death count last seen, after the first.
    deaths: Option<i32>,
    /// The last health above nothing seen, in points.
    alive_health: Option<u32>,
    /// The newest death kept.
    pub last: Option<Recap>,
    /// The deaths before it, the newest first.
    pub earlier: VecDeque<Recap>,
    /// When a death last came since entering the world, and how many of the newest deaths came
    /// since then.
    died_at: Option<f64>,
    here: usize,
    /// The removing being asked.
    pub asked: Option<Asked>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
}

impl DeathRecap {
    /// Read the deaths kept for character `name` on the world at `address` in `dir`, once per
    /// character. Whether they were read now. With no folder, they last until another character's.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) -> bool {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return false;
        }
        let path = dir.map(|d| d.join(file_name(address, name)));
        let text = path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .unwrap_or_default();
        let (mut deaths, stale) = parse(&text);
        let last = deaths.pop();
        *self = Self {
            last,
            earlier: deaths.into_iter().rev().collect(),
            path,
            loaded_for: Some(key),
            ..Self::default()
        };
        if stale {
            self.rewrite();
        }
        true
    }

    /// Follow a frame at `now`: keep this frame's hits and health, and make a recap on a death.
    /// Whether a new death came this frame.
    pub fn follow(&mut self, state: &GameState, now: f64) -> bool {
        if state.explore.is_some() || (state.in_world && state.name.is_empty()) {
            // Nobody's deaths.
            *self = Self::default();
            return false;
        }
        if !state.in_world {
            self.out_of_world();
            return false;
        }
        if state.health.max > 0
            && self
                .health
                .back()
                .is_none_or(|(t, _)| now - t >= HEALTH_STEP)
        {
            self.health.push_back((now, state.health.ratio()));
        }
        let mut named: Option<Death> = None;
        let before = self.alive_health;
        for line in combat_numbers::frame_lines(state) {
            if let Some(death) = death_line(line.chat_type, &line.text, &state.name) {
                named = Some(death);
                continue;
            }
            if let Some(mut t) = taken(line.chat_type, &line.text, now) {
                // A hit that takes all the health left is the killing blow.
                if t.kind.hurts() && before.is_some_and(|h| t.amount >= h) {
                    t.killing = Some(Killing::Seen);
                }
                self.take(t);
            }
        }
        if state.health.current > 0 {
            self.alive_health = Some(state.health.current);
        }
        self.trim(now);
        let counted = state
            .deaths
            .is_some_and(|n| self.deaths.is_some_and(|m| n > m));
        if state.deaths.is_some() {
            self.deaths = state.deaths;
        }
        self.follow_loss(state, now);
        let reported = state.own_deaths.last().cloned();
        if !(counted || named.is_some() || reported.is_some()) {
            return false;
        }
        // Another signal of a death already recapped.
        if self.died_at.is_some_and(|t| now - t <= LATE_SECONDS) {
            if let Some(r) = self.fresh_mut(now, LATE_SECONDS) {
                if let Some(killer) = reported {
                    r.learn_report(killer);
                }
                if let Some(death) = named {
                    r.learn(death);
                }
                self.append(0);
            }
            return false;
        }
        // The health at the death closes the samples.
        if state.health.max > 0 {
            if self.health.back().is_some_and(|(t, _)| *t == now) {
                self.health.pop_back();
            }
            self.health.push_back((now, state.health.ratio()));
        }
        let mut taken: Vec<Taken> = self.record.iter().cloned().collect();
        let seen = taken
            .iter()
            .rev()
            .find(|t| t.kind.hurts())
            .is_some_and(|t| t.killing.is_some());
        if !seen {
            if let Some(left) = before.or(self.alive_health) {
                if taken.len() >= KEEP_ENTRIES {
                    taken.remove(0);
                }
                taken.push(Taken {
                    at: now,
                    by: None,
                    kind: Kind::Damage,
                    amount: left,
                    // Health stands for a type the death line does not tell.
                    element: Element::Health,
                    critical: false,
                    killing: Some(Killing::FromHealth),
                });
            }
        }
        let mut recap = Recap {
            number: self.last.as_ref().map_or(1, |r| r.number + 1),
            wall: state.wall,
            at: now,
            taken,
            health: self.health.iter().map(|(_, h)| *h).collect(),
            in_dungeon: state.in_dungeon,
            ..Recap::default()
        };
        // Without a death line, the worked-out blow is the last dealer's.
        let dealer = recap
            .taken
            .iter()
            .rev()
            .find(|t| t.kind.hurts() && t.killing.is_none() && t.by.is_some())
            .and_then(|t| t.by.clone());
        if let Some(blow) = recap.inferred_mut() {
            blow.by = dealer;
        }
        if let Some(killer) = reported {
            recap.learn_report(killer);
        }
        if let Some(death) = named {
            recap.learn(death);
        }
        if let Some(before) = self.last.replace(recap) {
            self.earlier.push_front(before);
        }
        self.died_at = Some(now);
        self.here += 1;
        self.append(0);
        self.record.clear();
        self.alive_health = None;
        true
    }

    /// The game's lines about what the last death cost, which come a few seconds after it.
    fn follow_loss(&mut self, state: &GameState, now: f64) {
        let Some(r) = self.fresh_mut(now, LOSS_SECONDS) else {
            return;
        };
        let mut learnt = false;
        for line in &state.new_chat {
            if let Some(loss) = loss_line(&line.text) {
                r.learn_loss(loss);
                learnt = true;
            }
        }
        if learnt {
            self.append(0);
        }
    }

    /// The death that came at most `seconds` before `now`, since entering the world.
    #[must_use]
    pub fn fresh(&self, now: f64, seconds: f64) -> Option<&Recap> {
        self.last
            .as_ref()
            .filter(|r| self.here > 0 && now - r.at <= seconds)
    }

    fn fresh_mut(&mut self, now: f64, seconds: f64) -> Option<&mut Recap> {
        let fresh = self.here > 0;
        self.last
            .as_mut()
            .filter(|r| fresh && now - r.at <= seconds)
    }

    /// Follow the corpse markers and their `news`: each death says what became of its own corpse.
    /// A marker set for a death this client did not see belongs to none of these.
    pub fn follow_corpses(&mut self, news: &[(CorpseNews, u64)], marker: &CorpseMarker) {
        for (_, id) in news.iter().filter(|(n, _)| *n == CorpseNews::Marked) {
            let Some(died) = marker.get(*id).and_then(|m| m.died_at) else {
                continue;
            };
            let its = self
                .deaths()
                .take(self.here)
                .position(|r| r.mark.is_none() && (r.at - died).abs() <= LATE_SECONDS);
            if let Some(i) = its {
                self.set_corpse(i, Some(CorpseState::Marked), Some(*id));
            }
        }
        let changed: Vec<_> = self
            .deaths()
            .enumerate()
            .filter_map(|(i, r)| {
                let now = match (r.mark, r.corpse) {
                    (Some(id), was) => match marker.get(id) {
                        Some(m) if m.gone => (Some(CorpseState::Gone), Some(id)),
                        Some(_) => (Some(CorpseState::Marked), Some(id)),
                        None if news.contains(&(CorpseNews::Opened, id)) => {
                            (Some(CorpseState::Opened), None)
                        }
                        None => (was.filter(|c| *c != CorpseState::Marked), None),
                    },
                    // Kept before deaths had their marker's number: the one marked then.
                    (None, Some(CorpseState::Marked)) => {
                        let id = marker.recorded_mark().map(|m| m.id);
                        (id.map(|_| CorpseState::Marked), id)
                    }
                    (None, was) => (was, None),
                };
                (now != (r.corpse, r.mark)).then_some((i, now))
            })
            .collect();
        for (i, (corpse, mark)) in changed {
            self.set_corpse(i, corpse, mark);
        }
    }

    /// Set what is known of the corpse of the `i`th death, the newest being 0.
    fn set_corpse(&mut self, i: usize, corpse: Option<CorpseState>, mark: Option<u64>) {
        let r = match i {
            0 => self.last.as_mut(),
            _ => self.earlier.get_mut(i - 1),
        };
        if let Some(r) = r {
            r.corpse = corpse;
            r.mark = mark;
        }
        self.append(i);
    }

    /// Remove the deaths `asked` names, from the file too.
    pub fn remove(&mut self, asked: Asked) {
        match asked {
            Asked::All => {
                self.last = None;
                self.earlier.clear();
                self.here = 0;
            }
            Asked::One(number) => {
                let Some(i) = self.deaths().position(|r| r.number == number) else {
                    return;
                };
                if i < self.here {
                    self.here -= 1;
                }
                if i == 0 {
                    self.last = self.earlier.pop_front();
                } else {
                    self.earlier.remove(i - 1);
                }
            }
        }
        self.rewrite();
    }

    /// Add the `i`th death, the newest being 0, at the file's end as it now is.
    fn append(&self, i: usize) {
        use std::io::Write as _;
        let (Some(path), Some(line)) = (&self.path, self.deaths().nth(i).and_then(Recap::to_line))
        else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
            })
            .and_then(|mut file| file.write_all(line.as_bytes()));
        if let Err(e) = written {
            tracing::warn!("a death was not kept: {e}");
        }
    }

    /// Write the file anew with each death once, or remove it when there are none.
    fn rewrite(&self) {
        use pyreal_client_runtime::platform::files;
        let Some(path) = &self.path else {
            return;
        };
        let text: String = self
            .earlier
            .iter()
            .rev()
            .chain(&self.last)
            .filter_map(Recap::to_line)
            .collect();
        let done = if !text.is_empty() {
            files::write(path, text)
        } else if files::exists(path) {
            files::remove_file(path)
        } else {
            Ok(())
        };
        if let Err(e) = done {
            tracing::warn!("the deaths were not kept: {e}");
        }
    }

    /// Keep `t`, and a hit that arrives just after a death in that death's recap.
    fn take(&mut self, t: Taken) {
        let hurts = t.kind.hurts();
        if let Some(r) = self.fresh_mut(t.at, LATE_SECONDS).filter(|_| hurts) {
            // The killing blow's own line, come late, replaces the one worked out.
            let mut t = t;
            if let Some(i) = r
                .taken
                .iter()
                .position(|b| matches!(b.killing, Some(Killing::FromHealth | Killing::Told)))
            {
                r.taken.remove(i);
                t.killing = Some(Killing::Seen);
            }
            if r.taken.len() >= KEEP_ENTRIES {
                r.taken.remove(0);
            }
            r.taken.push(t);
            self.append(0);
            return;
        }
        self.record.push_back(t);
    }

    /// Let go of what is older than [`KEEP_SECONDS`], and of the oldest past [`KEEP_ENTRIES`].
    fn trim(&mut self, now: f64) {
        while self
            .record
            .front()
            .is_some_and(|t| now - t.at > KEEP_SECONDS)
            || self.record.len() > KEEP_ENTRIES
        {
            self.record.pop_front();
        }
        while self
            .health
            .front()
            .is_some_and(|(t, _)| now - t > KEEP_SECONDS)
        {
            self.health.pop_front();
        }
    }

    /// The deaths kept, the newest first.
    pub fn deaths(&self) -> impl Iterator<Item = &Recap> {
        self.last.iter().chain(&self.earlier)
    }

    /// Out of the world: the record and the death count are let go, and the deaths stay.
    pub fn out_of_world(&mut self) {
        *self = Self {
            last: self.last.take(),
            earlier: std::mem::take(&mut self.earlier),
            path: self.path.take(),
            loaded_for: self.loaded_for.take(),
            ..Self::default()
        };
    }
}

/// A combat line of `chat_type` read as a hit the player took or healing they got at `now`.
#[must_use]
pub fn taken(chat_type: u8, text: &str, now: f64) -> Option<Taken> {
    let read = combat_numbers::read(chat_type, text)?;
    let hit = read.hit;
    if hit.over != Over::Player {
        return None;
    }
    let amount = match hit.shown {
        Shown::Amount(n) => n,
        Shown::Evaded | Shown::Resisted | Shown::Killed | Shown::Proc(_) | Shown::Gained(..) => 0,
    };
    let kind = match (hit.shown, hit.side, hit.element) {
        (_, Side::Outgoing, _) => return None,
        (Shown::Evaded, ..) => Kind::Evaded,
        (Shown::Resisted, ..) => Kind::Resisted,
        (_, Side::Healing, _) => Kind::Healing,
        (_, Side::Incoming, Element::Health) => Kind::Drain,
        (_, Side::Incoming, _) => Kind::Damage,
    };
    Some(Taken {
        at: now,
        by: read.by,
        kind,
        amount,
        element: hit.element,
        critical: hit.critical,
        killing: None,
    })
}

/// Whether a chat line of `chat_type` is the game telling the player called `name` they died, and
/// what it tells of the death.
#[must_use]
pub fn death_line(chat_type: u8, text: &str, name: &str) -> Option<Death> {
    use pyreal_client_model::chat::text_type;
    let ty = u32::from(chat_type);
    if ty != text_type::DEFAULT && ty != text_type::COMBAT {
        return None;
    }
    let text = combat_numbers::without_timestamp(text.trim());
    let (told, blow) = split_blow(text).unzip();
    let text = told.as_deref().unwrap_or(text);
    let known = DEATH_LINES
        .iter()
        .find_map(|(template, element, critical)| {
            let template = template.replace("{0}", name);
            let killer = match template.split_once("{1}") {
                None if text == template => None,
                None => return None,
                Some((before, after)) => {
                    let killer = text.strip_prefix(before)?.strip_suffix(after)?;
                    if killer.is_empty() {
                        return None;
                    }
                    Some(killer.to_owned())
                }
            };
            Some(Death {
                killer,
                element: *element,
                critical: *critical,
                line: text.to_owned(),
                blow,
            })
        });
    // The ending alone marks a death line whose words are not known here.
    known.or_else(|| {
        Some(Death {
            killer: None,
            element: None,
            critical: false,
            line: text.to_owned(),
            blow: Some(blow?),
        })
    })
}

/// The seconds before the death `at` that `t` came, as the tab shows them.
#[must_use]
pub fn before_words(at: f64, t: &Taken) -> String {
    format!("{:.1}s", (at - t.at).max(0.0))
}
