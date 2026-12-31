//! JawnTide's Town Control: who owns each town from `/town-owners`, when the character's
//! allegiance can attack from `/town-control-respite`, and the battles announced to everyone.

use std::sync::LazyLock;

use regex::Regex;

use super::{re, too_soon, REST};
use crate::ui::quiet::ServerAsk;

pub static OWNERS: ServerAsk = ServerAsk {
    key: "town-owners",
    reads: "Reading who owns the towns",
    commands: &["/town-owners"],
    aliases: &[],
    give_up: 8.0,
    rest: REST,
    answers: |text, _, _| {
        let over = owners(text).is_some() || failed(text) || too_soon(text).is_some();
        over.then_some(true)
    },
};

/// When the allegiance can attack, a command for each of [`Town::ALL`].
pub static RESPITE: ServerAsk = ServerAsk {
    key: "town-respite",
    reads: "Reading when your allegiance can attack",
    commands: &[
        "/town-control-respite Holtburg",
        "/town-control-respite Shoushi",
        "/town-control-respite Yaraq",
    ],
    aliases: &[],
    give_up: 8.0,
    rest: REST,
    answers: |text, which, _| {
        let own = respite(text).is_some_and(|(town, _)| town.index() == which);
        (own || failed(text) || too_soon(text).is_some()).then_some(true)
    },
};

/// A town that can be fought over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Town {
    Holtburg,
    Shoushi,
    Yaraq,
}

impl Town {
    pub const ALL: [Self; 3] = [Self::Holtburg, Self::Shoushi, Self::Yaraq];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Holtburg => "Holtburg",
            Self::Shoushi => "Shoushi",
            Self::Yaraq => "Yaraq",
        }
    }

    /// Its place in [`Self::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub fn read(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// Who owns a town.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    Nobody,
    /// An allegiance, by its monarch.
    Monarch(String),
}

/// The owners in a `/town-owners` reply, in the order of [`Town::ALL`].
#[must_use]
pub fn owners(text: &str) -> Option<[Option<Owner>; Town::ALL.len()]> {
    let mut lines = text.trim().lines();
    if lines.next()?.trim() != "Town Owners:" {
        return None;
    }
    let mut out = [const { None }; Town::ALL.len()];
    for line in lines {
        let Some((town, owner)) = line.trim().split_once(" is owned by ") else {
            continue;
        };
        if let Some(t) = Town::read(town) {
            out[t.index()] = Some(match owner.trim() {
                "nobody" => Owner::Nobody,
                name => Owner::Monarch(name.to_owned()),
            });
        }
    }
    Some(out)
}

/// When the character's allegiance can attack a town.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Respite {
    AnyTime,
    /// After this many seconds.
    In(f64),
    /// It owns the town.
    Owned,
    /// The character has no allegiance.
    NoAllegiance,
}

static AGAIN: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Your clan can attack (.+) again in ([\d.,Ee+-]+) minutes$"));
static ANY_TIME: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^Your clan is not currently limited by a respite and can attack (.+) any time$")
});

/// The town and wait of a `/town-control-respite` reply.
#[must_use]
pub fn respite(text: &str) -> Option<(Town, Respite)> {
    let text = text.trim();
    if let Some(c) = AGAIN.captures(text) {
        let minutes: f64 = c[2].replace(',', "").parse().ok()?;
        return Some((Town::read(&c[1])?, Respite::In((minutes * 60.0).max(0.0))));
    }
    if let Some(c) = ANY_TIME.captures(text) {
        return Some((Town::read(&c[1])?, Respite::AnyTime));
    }
    if let Some(town) = text.strip_prefix("Your allegiance already owns ") {
        return Some((Town::read(town)?, Respite::Owned));
    }
    let town =
        text.strip_prefix("You are not part of a valid allegiance, unable to check respite for ")?;
    Some((Town::read(town)?, Respite::NoAllegiance))
}

/// Whether `text` says a town command failed on the server.
#[must_use]
pub fn failed(text: &str) -> bool {
    text.trim_start().starts_with("Server Error checking town ")
}

/// How a battle stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It began: whom the town is being taken from, if anyone.
    Began(Option<String>),
    /// The attackers took it, from its owner if it had one.
    Taken(Option<String>),
    /// Its owner kept it.
    Defended(String),
    /// The attack on a town nobody owns failed.
    Unclaimed,
}

/// One announcement of a battle. Allegiances go by their monarchs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Battle {
    pub town: Town,
    pub attackers: String,
    pub outcome: Outcome,
}

static BEGAN_OWNED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^.+ has slain .+ throwing (\w+) into conflict\.\s+A battle for town ownership has begun as clan (.+) attempts to wrest control of \w+ from clan (.+)\.\s+Will you join the fray",
    )
});
static BEGAN: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^.+ has slain .+ throwing (\w+) into conflict\.\s+With no current owner, clan (.+) is poised to claim ownership of ",
    )
});
static TAKEN_OWNED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^The battle for ownership of (\w+) has ended\.\s+Clan .+? has slain the .+?\.\s+(.+) has failed to defend \w+ from the attack of clan (.+) and the attackers have prevailed",
    )
});
static TAKEN: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^The battle for ownership of (\w+) has ended\.\s+Clan .+? has slain the .+?\.\s+Clan (.+) was victorious in their attack",
    )
});
static DEFENDED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^The battle for ownership of (\w+) has ended\.\s+Clan .+? has failed to kill .+ before the conflict period expired\.\s+Clan (.+) has successfully defended \w+ from the attack of clan (.+)\.\s+The defenders retain",
    )
});
static UNCLAIMED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^The battle for ownership of (\w+) has ended\.\s+Clan (.+?) has failed to kill .+ before the conflict period expired and have failed in their attack!",
    )
});

/// The battle `text` announces.
#[must_use]
pub fn battle(text: &str) -> Option<Battle> {
    let text = text.trim();
    let made = |town: &str, attackers: &str, outcome| {
        Some(Battle {
            town: Town::read(town)?,
            attackers: attackers.to_owned(),
            outcome,
        })
    };
    if let Some(c) = BEGAN_OWNED.captures(text) {
        return made(&c[1], &c[2], Outcome::Began(Some(c[3].to_owned())));
    }
    if let Some(c) = BEGAN.captures(text) {
        return made(&c[1], &c[2], Outcome::Began(None));
    }
    if let Some(c) = TAKEN_OWNED.captures(text) {
        return made(&c[1], &c[3], Outcome::Taken(Some(c[2].to_owned())));
    }
    if let Some(c) = TAKEN.captures(text) {
        return made(&c[1], &c[2], Outcome::Taken(None));
    }
    if let Some(c) = DEFENDED.captures(text) {
        return made(&c[1], &c[3], Outcome::Defended(c[2].to_owned()));
    }
    let c = UNCLAIMED.captures(text)?;
    made(&c[1], &c[2], Outcome::Unclaimed)
}

/// Town Control as last read.
#[derive(Debug, Clone, Default)]
pub struct Towns {
    pub owners: [Option<Owner>; Town::ALL.len()],
    /// Each town's answer and when it came: a wait runs down from there.
    pub respites: [Option<(Respite, f64)>; Town::ALL.len()],
    /// The battles announced since signing in, oldest first, with when.
    pub battles: Vec<(f64, Battle)>,
}

/// How many battles are kept.
const BATTLES_KEPT: usize = 50;

impl Towns {
    /// One System message at `now`; whether it was Town Control's.
    pub fn hear(&mut self, text: &str, now: f64) -> bool {
        if let Some(read) = owners(text) {
            self.owners = read;
        } else if let Some((town, wait)) = respite(text) {
            self.respites[town.index()] = Some((wait, now));
        } else if let Some(told) = battle(text) {
            let i = told.town.index();
            if let Outcome::Taken(_) = told.outcome {
                self.owners[i] = Some(Owner::Monarch(told.attackers.clone()));
            }
            // An attack starts its allegiance's wait, and an owner changed what can be attacked.
            self.respites[i] = None;
            self.battles.push((now, told));
            let over = self.battles.len().saturating_sub(BATTLES_KEPT);
            self.battles.drain(..over);
        } else {
            return failed(text);
        }
        true
    }

    /// When the allegiance can attack `town`, counted down to `now`.
    #[must_use]
    pub fn respite(&self, town: Town, now: f64) -> Option<Respite> {
        let (wait, at) = self.respites[town.index()]?;
        Some(match wait {
            Respite::In(s) if s <= now - at => Respite::AnyTime,
            Respite::In(s) => Respite::In(s - (now - at)),
            other => other,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{battle, owners, respite, Battle, Outcome, Owner, Respite, Town, Towns};

    #[test]
    fn the_owners_come_by_their_monarchs() {
        let mut t = Towns::default();
        assert!(t.hear("Town Owners:\nHoltburg is owned by Marrow Vane\nShoushi is owned by nobody\nYaraq is owned by Sel of Arwic\n", 3.0));
        assert_eq!(
            t.owners,
            [
                Some(Owner::Monarch("Marrow Vane".into())),
                Some(Owner::Nobody),
                Some(Owner::Monarch("Sel of Arwic".into()))
            ]
        );
        assert_eq!(owners("Holtburg is owned by Marrow Vane"), None);
    }

    #[test]
    fn a_wait_is_read_from_its_long_decimal_and_runs_down() {
        let mut t = Towns::default();
        assert!(t.hear(
            "Your clan can attack Holtburg again in 93.41666666666667 minutes",
            10.0
        ));
        let left = |t: &Towns, now| match t.respite(Town::Holtburg, now) {
            Some(Respite::In(s)) => s.round(),
            other => panic!("{other:?}"),
        };
        assert!((left(&t, 10.0) - 5605.0).abs() < 0.5);
        assert!((left(&t, 70.0) - 5545.0).abs() < 0.5);
        assert_eq!(t.respite(Town::Holtburg, 6000.0), Some(Respite::AnyTime));
        assert_eq!(t.respite(Town::Yaraq, 10.0), None);
    }

    #[test]
    fn every_answer_about_a_wait_is_read() {
        for (line, town, wait) in [
            (
                "Your clan is not currently limited by a respite and can attack Shoushi any time",
                Town::Shoushi,
                Respite::AnyTime,
            ),
            (
                "Your allegiance already owns yaraq",
                Town::Yaraq,
                Respite::Owned,
            ),
            (
                "You are not part of a valid allegiance, unable to check respite for Holtburg",
                Town::Holtburg,
                Respite::NoAllegiance,
            ),
        ] {
            assert_eq!(respite(line), Some((town, wait)), "{line}");
        }
        assert!(matches!(
            respite("Your clan can attack Yaraq again in 1.6E-05 minutes"),
            Some((Town::Yaraq, Respite::In(s))) if s < 0.01
        ));
        assert_eq!(
            respite("Arwic is not a valid town that is provisioned for Town Control"),
            None
        );
    }

    #[test]
    fn each_battle_line_gives_its_town_sides_and_outcome() {
        let one = |town, attackers: &str, outcome| {
            Some(Battle {
                town,
                attackers: attackers.into(),
                outcome,
            })
        };
        assert_eq!(
            battle("Quillon has slain Governor of Holtburg throwing Holtburg into conflict.  A battle for town ownership has begun as clan Marrow Vane attempts to wrest control of Holtburg from clan Sel of Arwic.  Will you join the fray and turn the tides of this battle?"),
            one(Town::Holtburg, "Marrow Vane", Outcome::Began(Some("Sel of Arwic".into())))
        );
        assert_eq!(
            battle("Quillon has slain Governor of Yaraq throwing Yaraq into conflict.  With no current owner, clan Tessaly Crow is poised to claim ownership of Yaraq.  Who will try to stop them?"),
            one(Town::Yaraq, "Tessaly Crow", Outcome::Began(None))
        );
        assert_eq!(
            battle("The battle for ownership of Holtburg has ended.  Clan Marrow Vane has slain the Governor of Holtburg.  Sel of Arwic has failed to defend Holtburg from the attack of clan Marrow Vane and the attackers have prevailed in taking ownership of Holtburg!"),
            one(Town::Holtburg, "Marrow Vane", Outcome::Taken(Some("Sel of Arwic".into())))
        );
        assert_eq!(
            battle("The battle for ownership of Yaraq has ended.  Clan Tessaly Crow has slain the Governor of Yaraq.  Clan Tessaly Crow was victorious in their attack and are the new owners of Yaraq!"),
            one(Town::Yaraq, "Tessaly Crow", Outcome::Taken(None))
        );
        assert_eq!(
            battle("The battle for ownership of Shoushi has ended.  Clan Corvane has failed to kill Governor of Shoushi before the conflict period expired.  Clan Marrow Vane has successfully defended Shoushi from the attack of clan Corvane.  The defenders retain their ownership of Shoushi!"),
            one(Town::Shoushi, "Corvane", Outcome::Defended("Marrow Vane".into()))
        );
        assert_eq!(
            battle("The battle for ownership of Yaraq has ended.  Clan Tessaly Crow has failed to kill Governor of Yaraq before the conflict period expired and have failed in their attack!  Ownership of Yaraq is still unclaimed."),
            one(Town::Yaraq, "Tessaly Crow", Outcome::Unclaimed)
        );
    }

    #[test]
    fn a_town_taken_changes_hands_and_its_wait_is_asked_again() {
        let mut t = Towns::default();
        t.hear("Town Owners:\nYaraq is owned by nobody", 0.0);
        t.hear(
            "Your clan is not currently limited by a respite and can attack Yaraq any time",
            0.0,
        );
        t.hear("The battle for ownership of Yaraq has ended.  Clan Tessaly Crow has slain the Governor of Yaraq.  Clan Tessaly Crow was victorious in their attack and are the new owners of Yaraq!", 9.0);
        assert_eq!(
            t.owners[Town::Yaraq.index()],
            Some(Owner::Monarch("Tessaly Crow".into()))
        );
        assert_eq!(t.respite(Town::Yaraq, 9.0), None);
        assert_eq!(t.battles.len(), 1);
    }
}
