//! Play Several: the characters kept from each account's character list, which of the ticked
//! ones play ([`choose`]), the order they sign in a few seconds apart ([`Stagger`]), the command
//! line each one's own client is started with ([`child_args`]) and the file its window's place is
//! kept in ([`place_file`]).
//!
//! A world's `[bots]` key `multi_client` decides whether more than one of the player's characters
//! plays there at once: denied, the first ticked plays and the others are held with
//! [`ONE_AT_A_TIME`]. An account plays one character at a time on any world, so a second ticked
//! character of an account already playing is held too.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A character named in an account's character list.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SavedCharacter {
    pub world_slug: String,
    pub account: String,
    pub name: String,
}

impl SavedCharacter {
    /// Whether `other` is this character: the world the same, the account and name in any case.
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        self.world_slug == other.world_slug
            && self.account.eq_ignore_ascii_case(&other.account)
            && self.name.eq_ignore_ascii_case(&other.name)
    }
}

/// A world's rule for several of the player's characters at once, from its `multi_client` key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WorldRule {
    Allowed,
    /// Allowed while the player is at the keyboard, which a set of clients started together is.
    AtTheKeyboard,
    NotAllowed,
    /// The world published no rule that covers it: allowed.
    #[default]
    Unknown,
}

impl WorldRule {
    #[must_use]
    pub const fn allows_several(self) -> bool {
        !matches!(self, Self::NotAllowed)
    }
}

/// What a held character's row says when its world allows one character at a time.
pub const ONE_AT_A_TIME: &str =
    "This server allows you to log in with only one character at a time.";

/// What a held character's row says when another character of its account plays.
pub const ONE_PER_ACCOUNT: &str = "You can log in with only one character per account at a time.";

/// Whether a ticked character plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Play,
    /// Not started, and why.
    Held(&'static str),
}

/// A ticked character and whether it plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub character: SavedCharacter,
    pub outcome: Outcome,
}

/// Which of the `ticked` characters play, in the order ticked: each world's `rule`, and the
/// clients `running` on this machine already (world and account each).
#[must_use]
pub fn choose(
    ticked: &[SavedCharacter],
    rule: impl Fn(&str) -> WorldRule,
    running: &[(String, String)],
) -> Vec<Choice> {
    let mut on_world: BTreeMap<String, usize> = BTreeMap::new();
    let mut accounts: BTreeSet<(String, String)> = BTreeSet::new();
    for (world, account) in running {
        *on_world.entry(world.clone()).or_default() += 1;
        accounts.insert((world.clone(), account.to_lowercase()));
    }
    let mut out = Vec::new();
    for c in ticked {
        if out.iter().any(|o: &Choice| o.character.same(c)) {
            continue;
        }
        let account = (c.world_slug.clone(), c.account.to_lowercase());
        let outcome = if accounts.contains(&account) {
            Outcome::Held(ONE_PER_ACCOUNT)
        } else if !rule(&c.world_slug).allows_several()
            && on_world.get(&c.world_slug).copied().unwrap_or(0) > 0
        {
            Outcome::Held(ONE_AT_A_TIME)
        } else {
            *on_world.entry(c.world_slug.clone()).or_default() += 1;
            accounts.insert(account);
            Outcome::Play
        };
        out.push(Choice {
            character: c.clone(),
            outcome,
        });
    }
    out
}

/// Seconds between one client's start and the next.
pub const SPACING_SECS: f64 = 5.0;

/// Things handed out one at a time, [`SPACING_SECS`] apart, on a clock the caller gives.
#[derive(Debug, Clone, PartialEq)]
pub struct Stagger<T> {
    queue: VecDeque<T>,
    next_at: Option<f64>,
}

impl<T> Default for Stagger<T> {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            next_at: None,
        }
    }
}

impl<T> Stagger<T> {
    /// Queue `items` after any still waiting.
    pub fn extend(&mut self, items: impl IntoIterator<Item = T>) {
        self.queue.extend(items);
    }

    /// The next item, when its time has come at `now`: the first at once, each later one
    /// [`SPACING_SECS`] after the one before was handed out.
    pub fn due(&mut self, now: f64) -> Option<T> {
        if self.next_at.is_some_and(|at| now < at) {
            return None;
        }
        let item = self.queue.pop_front()?;
        self.next_at = Some(now + SPACING_SECS);
        Some(item)
    }

    /// How many still wait.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.queue.len()
    }

    /// The items still waiting, first to last.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.queue.iter()
    }
}

/// The switches a client for `c` is started with: its world, account and character, and
/// Low-Power in the background when `background_low_power`.
#[must_use]
pub fn child_args(c: &SavedCharacter, background_low_power: bool) -> Vec<String> {
    let mut args = vec![
        "--play-world".to_owned(),
        c.world_slug.clone(),
        "--play-account".to_owned(),
        c.account.clone(),
        "--play-character".to_owned(),
        c.name.clone(),
    ];
    if background_low_power {
        args.push("--background-low-power".to_owned());
    }
    args
}

/// The folder, in the settings folder, of each character's window place.
pub const PLACES_DIR: &str = "window-places";

/// The file `c`'s window place is kept in, under the settings folder `settings`: one for each
/// world, account and character, the account and name in any case the same.
#[must_use]
pub fn place_file(settings: &Path, c: &SavedCharacter) -> PathBuf {
    settings
        .join(PLACES_DIR)
        .join(file_part(&c.world_slug))
        .join(file_part(&c.account.to_lowercase()))
        .join(format!("{}.ini", file_part(&c.name.to_lowercase())))
}

/// `s` as a file name on any system: letters, digits, `-` and `_` as they are, every other byte
/// as `%XX`.
fn file_part(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    if out.is_empty() {
        out.push('%');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(world: &str, account: &str, name: &str) -> SavedCharacter {
        SavedCharacter {
            world_slug: world.into(),
            account: account.into(),
            name: name.into(),
        }
    }

    fn outcomes(choices: &[Choice]) -> Vec<(&str, &Outcome)> {
        choices
            .iter()
            .map(|c| (c.character.name.as_str(), &c.outcome))
            .collect()
    }

    /// Behaviour: none (Pyreal's own: Play Several's `multi_client` gate)
    #[test]
    fn a_world_that_denies_several_plays_only_the_first_ticked() {
        let ticked = [
            c("eor", "a1", "Aldric"),
            c("eor", "a2", "Mira"),
            c("eor", "a3", "Borin"),
        ];
        for (rule, plays) in [
            (WorldRule::Allowed, 3),
            (WorldRule::AtTheKeyboard, 3),
            (WorldRule::Unknown, 3),
            (WorldRule::NotAllowed, 1),
        ] {
            let got = choose(&ticked, |_| rule, &[]);
            assert_eq!(
                got.len(),
                3,
                "every ticked character is listed under {rule:?}"
            );
            let played: Vec<&str> = got
                .iter()
                .filter(|c| c.outcome == Outcome::Play)
                .map(|c| c.character.name.as_str())
                .collect();
            assert_eq!(played.len(), plays, "{rule:?}");
            assert_eq!(played[0], "Aldric", "the first ticked plays under {rule:?}");
        }
        let denied = choose(&ticked, |_| WorldRule::NotAllowed, &[]);
        assert_eq!(
            outcomes(&denied),
            vec![
                ("Aldric", &Outcome::Play),
                ("Mira", &Outcome::Held(ONE_AT_A_TIME)),
                ("Borin", &Outcome::Held(ONE_AT_A_TIME)),
            ]
        );
    }

    /// Behaviour: none (Pyreal's own: Play Several's `multi_client` gate)
    #[test]
    fn the_rule_is_each_worlds_own_and_counts_clients_already_running() {
        let ticked = [
            c("eor", "a1", "Aldric"),
            c("2005", "b1", "Kaelis"),
            c("eor", "a2", "Mira"),
            c("2005", "b2", "Hamar"),
        ];
        let rule = |w: &str| {
            if w == "eor" {
                WorldRule::NotAllowed
            } else {
                WorldRule::Allowed
            }
        };
        let got = choose(&ticked, rule, &[]);
        assert_eq!(
            outcomes(&got),
            vec![
                ("Aldric", &Outcome::Play),
                ("Kaelis", &Outcome::Play),
                ("Mira", &Outcome::Held(ONE_AT_A_TIME)),
                ("Hamar", &Outcome::Play),
            ]
        );
        // A client already on the denying world: none of the ticked there plays.
        let running = [("eor".to_owned(), "zz".to_owned())];
        let got = choose(&ticked, rule, &running);
        assert_eq!(got[0].outcome, Outcome::Held(ONE_AT_A_TIME));
        assert_eq!(got[2].outcome, Outcome::Held(ONE_AT_A_TIME));
        assert_eq!(got[1].outcome, Outcome::Play);
    }

    /// Behaviour: none (Pyreal's own: an account plays one character at a time)
    #[test]
    fn a_second_character_of_one_account_is_held() {
        let ticked = [
            c("eor", "acct", "Aldric"),
            c("eor", "ACCT", "Mira"),
            c("2005", "acct", "Borin"),
        ];
        let got = choose(&ticked, |_| WorldRule::Allowed, &[]);
        assert_eq!(
            outcomes(&got),
            vec![
                ("Aldric", &Outcome::Play),
                ("Mira", &Outcome::Held(ONE_PER_ACCOUNT)),
                // The same name on another world is another account.
                ("Borin", &Outcome::Play),
            ]
        );
        let running = [("eor".to_owned(), "Acct".to_owned())];
        let got = choose(&ticked[..1], |_| WorldRule::Allowed, &running);
        assert_eq!(got[0].outcome, Outcome::Held(ONE_PER_ACCOUNT));
        // Ticked twice, listed once.
        let twice = [c("eor", "a", "Aldric"), c("eor", "A", "aldric")];
        assert_eq!(choose(&twice, |_| WorldRule::Allowed, &[]).len(), 1);
    }

    /// Behaviour: none (Pyreal's own: Play Several signs in a few seconds apart)
    #[test]
    fn the_clients_start_in_order_a_few_seconds_apart_on_the_clock_given() {
        let mut s = Stagger::default();
        s.extend(["Aldric", "Mira", "Borin", "Kaelis"]);
        let mut started = Vec::new();
        // A fake clock stepped a tenth of a second at a time for half a minute.
        for tick in 0..300 {
            let now = 100.0 + f64::from(tick) * 0.1;
            if let Some(name) = s.due(now) {
                started.push((name, now));
            }
        }
        let names: Vec<&str> = started.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["Aldric", "Mira", "Borin", "Kaelis"]);
        assert!(
            (started[0].1 - 100.0).abs() < 1e-9,
            "the first starts at once"
        );
        for pair in started.windows(2) {
            let gap = pair[1].1 - pair[0].1;
            assert!(
                (gap - SPACING_SECS).abs() < 0.11,
                "{} then {}: {gap} s apart",
                pair[0].0,
                pair[1].0
            );
        }
        assert_eq!(s.waiting(), 0);
        // A frame that comes late hands out one, and the next waits its full spacing from then.
        let mut s = Stagger::default();
        s.extend([1, 2, 3]);
        assert_eq!(s.due(0.0), Some(1));
        assert_eq!(s.due(60.0), Some(2));
        assert_eq!(s.due(60.0), None);
        assert_eq!(s.due(60.0 + SPACING_SECS - 0.01), None);
        assert_eq!(s.due(60.0 + SPACING_SECS), Some(3));
        assert_eq!(s.due(1000.0), None);
    }

    /// Behaviour: none (Pyreal's own: each client's command line)
    #[test]
    fn a_child_is_started_with_its_character_and_no_password() {
        let ch = c("custom-3", "acct", "Aldric Thistledown");
        assert_eq!(
            child_args(&ch, true),
            [
                "--play-world",
                "custom-3",
                "--play-account",
                "acct",
                "--play-character",
                "Aldric Thistledown",
                "--background-low-power",
            ]
        );
        assert!(!child_args(&ch, false).contains(&"--background-low-power".to_owned()));
        assert!(!child_args(&ch, false).iter().any(|a| a == "-v"));
    }

    /// Behaviour: none (Pyreal's own: each character's window place)
    #[test]
    fn each_character_keeps_its_own_place_file() {
        let dir = Path::new("/settings");
        let a = place_file(dir, &c("eor", "acct", "Aldric"));
        let b = place_file(dir, &c("eor", "acct2", "Mira"));
        let same = place_file(dir, &c("eor", "ACCT", "aldric"));
        let other_world = place_file(dir, &c("2005", "acct", "Aldric"));
        assert_eq!(a, same, "accounts and names in any case are one file");
        assert_ne!(a, b, "two characters on one world have their own");
        assert_ne!(a, other_world);
        assert!(a.starts_with(dir.join(PLACES_DIR)));
        // A name with a space, a quote or a slash stays one file under the folder.
        let odd = place_file(dir, &c("eor", "a/b", "Ki'ra of ..\\x"));
        assert_eq!(
            odd.parent().and_then(Path::parent),
            Some(&*dir.join(PLACES_DIR).join("eor"))
        );
        assert_eq!(
            odd.file_name().and_then(|n| n.to_str()),
            Some("ki%27ra%20of%20%2E%2E%5Cx.ini")
        );
    }
}
