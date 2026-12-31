//! Locked items: `@lockeditems` answers `--- 3 locked ---` and the first forty names, with no ids,
//! and `@lockitem 0x...` and `@unlockitem 0x...` say what became of the item. A locked item is one
//! the server refuses to drop, give away, salvage, sell or drain.

use std::sync::LazyLock;

use regex::Regex;

use super::re;

/// The most names the server lists.
const LISTED: usize = 40;

/// The locked items as read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Locked {
    /// Their names, one for each item, so two of a name are there twice.
    pub names: Vec<String>,
    /// How many there are; the server names only the first forty.
    pub total: usize,
}

const NONE: &str = "You have no locked items.";

static HEADER: LazyLock<Regex> = LazyLock::new(|| re(r"^--- (\d+) locked ---$"));

fn total(line: &str) -> Option<usize> {
    HEADER.captures(line)?[1].parse().ok()
}

/// Whether `text` is a line of the list after `so_far`, and whether the list ends there. A name
/// is any line that follows the header, up to the count it gave.
#[must_use]
pub fn list_line(so_far: &[String], text: &str) -> Option<bool> {
    if text.starts_with(NONE) {
        return Some(true);
    }
    if let Some(n) = total(text) {
        return Some(n == 0);
    }
    let n = so_far.first().and_then(|l| total(l))?;
    (!text.trim().is_empty()).then_some(so_far.len() >= n.min(LISTED))
}

/// The list, `None` when `lines` don't hold it.
#[must_use]
pub fn read(lines: &[String]) -> Option<Locked> {
    if lines.iter().any(|l| l.starts_with(NONE)) {
        return Some(Locked::default());
    }
    let at = lines.iter().position(|l| total(l).is_some())?;
    let total = total(&lines[at])?;
    let names = lines[at + 1..].iter().take(total.min(LISTED)).cloned();
    Some(Locked {
        names: names.collect(),
        total,
    })
}

/// What the server said about one item's lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// It is locked now, or was already.
    Locked(String),
    /// It is unlocked now, or was already.
    Unlocked(String),
    /// Not among what the character carries.
    NotCarried,
    /// A locked item stayed where it was: its name and `dropped`, `sold` and so on.
    Refused { name: String, act: String },
}

static LOCKED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:(.+) is locked: it can't be dropped, given away, salvaged, sold or drained\. @unlockitem to undo\.|(.+) is already locked\.)$",
    )
});
static UNLOCKED: LazyLock<Regex> = LazyLock::new(|| re(r"^(.+?) is (?:already )?unlocked\.$"));
static NOT_CARRIED: LazyLock<Regex> = LazyLock::new(|| re(r#"^You have nothing called ".*"\.$"#));
static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^Your (.+) is locked, so it was not (.+?)\. To unlock it, type @unlockitem .+\.$")
});

/// What `text` says of an item's lock.
#[must_use]
pub fn said(text: &str) -> Option<Said> {
    if let Some(c) = REFUSED.captures(text) {
        return Some(Said::Refused {
            name: c[1].to_owned(),
            act: c[2].to_owned(),
        });
    }
    if let Some(c) = LOCKED.captures(text) {
        let name = c.get(1).or(c.get(2))?.as_str();
        return Some(Said::Locked(name.to_owned()));
    }
    if let Some(c) = UNLOCKED.captures(text) {
        return Some(Said::Unlocked(c[1].to_owned()));
    }
    NOT_CARRIED.is_match(text).then_some(Said::NotCarried)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|l| (*l).to_owned()).collect()
    }

    #[test]
    fn the_list_reads_its_names_and_stops_at_its_count() {
        let reply = lines(&["--- 2 locked ---", "Atlan Sword", "Atlan Sword"]);
        assert_eq!(list_line(&[], &reply[0]), Some(false));
        assert_eq!(list_line(&reply[..1], &reply[1]), Some(false));
        assert_eq!(list_line(&reply[..2], &reply[2]), Some(true));
        assert_eq!(list_line(&[], "Atlan Sword"), None, "no header yet");
        let read = read(&reply).expect("a list");
        assert_eq!(read.names, ["Atlan Sword", "Atlan Sword"]);
        assert_eq!(read.total, 2);
    }

    #[test]
    fn a_long_list_ends_at_its_fortieth_name() {
        let mut reply = lines(&["--- 55 locked ---"]);
        reply.resize(40, "Pyreal Mote".to_owned());
        assert_eq!(list_line(&reply, "Pyreal Mote"), Some(true));
        reply.push("Pyreal Mote".to_owned());
        reply.push("You feel a chill.".to_owned());
        let read = read(&reply).expect("a list");
        assert_eq!((read.names.len(), read.total), (40, 55));
    }

    #[test]
    fn an_empty_list_and_a_line_that_is_not_the_list() {
        let none = "You have no locked items. @lockitem <item name> to lock one.";
        assert_eq!(list_line(&[], none), Some(true));
        assert_eq!(read(&lines(&[none])), Some(Locked::default()));
        assert_eq!(read(&lines(&["--- Bounties ---"])), None);
    }

    #[test]
    fn a_lock_s_replies_say_what_became_of_the_item() {
        let sword = || "Atlan Sword".to_owned();
        for (text, want) in [
            (
                "Atlan Sword is locked: it can't be dropped, given away, salvaged, sold or drained. @unlockitem to undo.",
                Some(Said::Locked(sword())),
            ),
            ("Atlan Sword is already locked.", Some(Said::Locked(sword()))),
            ("Atlan Sword is unlocked.", Some(Said::Unlocked(sword()))),
            ("Atlan Sword is already unlocked.", Some(Said::Unlocked(sword()))),
            ("You have nothing called \"0x80001234\".", Some(Said::NotCarried)),
            (
                "Your Atlan Sword is locked, so it was not given away. To unlock it, type @unlockitem Atlan Sword.",
                Some(Said::Refused {
                    name: sword(),
                    act: "given away".to_owned(),
                }),
            ),
            ("The door is locked!", None),
        ] {
            assert_eq!(said(text), want, "{text}");
        }
    }
}
