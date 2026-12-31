//! Fellowships by `/fcmd`: the list of every one, the player's own, and asking to join. The list
//! names no leader and no member, and `/fcmd join` takes a member's name, so joining needs a name
//! from elsewhere.

/// The command that lists every fellowship.
pub const LIST: &str = "/fcmd list";
/// The command that lists the members of the player's own, and who may join it.
pub const OWN: &str = "/fcmd players";

/// How a fellowship answers a player who asks to join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joining {
    /// The leader is asked.
    Asks,
    Open,
    Closed,
}

/// One fellowship of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fellowship {
    pub name: String,
    pub members: usize,
    pub most: usize,
    /// The landblock its leader is in, where the server knows it.
    pub landblock: Option<u16>,
    pub joining: Joining,
    pub locked: bool,
}

impl Fellowship {
    /// The middle of its landblock on the map, north and east. A dungeon's landblock has a place
    /// there too, which is not where the dungeon is.
    #[must_use]
    pub fn map_middle(&self) -> Option<(f64, f64)> {
        let [east, north] = self.landblock?.to_be_bytes();
        let middle = |block: u8| i32::from(block) * 8 + 4;
        Some(pyreal_primitives::position::landscape_coordinates(
            middle(east),
            middle(north),
        ))
    }
}

/// A line of the list's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListLine {
    /// How many fellowships follow, a line each.
    Heading(usize),
    One(Fellowship),
}

/// The list's line `text` is, if it is one.
#[must_use]
pub fn list_line(text: &str) -> Option<ListLine> {
    let text = text.trim_end();
    if text == "There are no active fellowships." {
        return Some(ListLine::Heading(0));
    }
    if let Some(n) = text.strip_prefix("Active fellowships (") {
        return Some(ListLine::Heading(n.strip_suffix("):")?.parse().ok()?));
    }
    // From the right: a fellowship's name may hold anything.
    let (name, rest) = text.strip_prefix("  ")?.rsplit_once(" - ")?;
    let (count, rest) = rest.split_once(" members, landblock ")?;
    let (block, rest) = rest.split_once(", join: ")?;
    let (joining, locked) = match rest.strip_suffix(", locked") {
        Some(joining) => (joining, true),
        None => (rest, false),
    };
    let (members, most) = count.split_once('/')?;
    Some(ListLine::One(Fellowship {
        name: name.to_owned(),
        members: members.parse().ok()?,
        most: most.parse().ok()?,
        landblock: match block {
            "unknown" => None,
            hex => Some(u16::from_str_radix(hex.strip_prefix("0x")?, 16).ok()?),
        },
        joining: match joining {
            "ask" => Joining::Asks,
            "allow" => Joining::Open,
            "deny" => Joining::Closed,
            _ => return None,
        },
        locked,
    }))
}

/// The fellowships of an answer's `lines`, once every one its heading counts has come.
#[must_use]
pub fn read_list(lines: &[String]) -> Option<Vec<Fellowship>> {
    let mut expected = None;
    let mut all = Vec::new();
    for line in lines.iter().filter_map(|l| list_line(l)) {
        match line {
            ListLine::Heading(n) => {
                expected = Some(n);
                all.clear();
            }
            ListLine::One(f) => all.push(f),
        }
    }
    (expected == Some(all.len())).then_some(all)
}

/// How the server words a fellowship's way of joining in `/fcmd players` and after a change.
fn joining_words(text: &str) -> Option<Joining> {
    match text {
        "leader approval required" => Some(Joining::Asks),
        "allowed automatically" => Some(Joining::Open),
        "disabled" => Some(Joining::Closed),
        _ => None,
    }
}

/// How the player's own fellowship can be joined: from the first line of `/fcmd players`, or the
/// line after its leader changed it.
#[must_use]
pub fn own_joining(text: &str) -> Option<Joining> {
    let text = text.trim_end();
    if let Some((_, words)) = text.rsplit_once(") - join requests: ") {
        return joining_words(words);
    }
    let (_, words) = text
        .strip_prefix("Join requests for ")?
        .rsplit_once(" are now: ")?;
    joining_words(words.strip_suffix('.')?)
}

/// Whether `text` is part of the answer to [`OWN`] after the lines `so_far`, and whether it is
/// the last.
#[must_use]
pub fn own_line(text: &str, so_far: &[String]) -> Option<bool> {
    // The heading's own count of the members, a line each.
    let count = |heading: &str| -> Option<usize> {
        let (named, _) = heading.rsplit_once(") - join requests: ")?;
        named.rsplit_once(" (")?.1.split_once('/')?.0.parse().ok()
    };
    let Some(first) = so_far.first() else {
        let none = text.trim_end() == "You are not in a fellowship.";
        return none.then_some(true).or_else(|| count(text).map(|n| n == 0));
    };
    (text.starts_with("  ") && list_line(text).is_none()).then_some(so_far.len() >= count(first)?)
}

/// A player asking the leader to be let in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asker {
    pub name: String,
    pub level: u32,
    /// Seconds the leader has to answer.
    pub seconds: u32,
}

/// The player `text` tells the leader is asking to join.
#[must_use]
pub fn asker(text: &str) -> Option<Asker> {
    let (who, rest) = text
        .trim_end()
        .split_once(") is asking to join your fellowship. Type /fcmd accept ")?;
    let (name, level) = who.rsplit_once(" (level ")?;
    let (_, seconds) = rest.rsplit_once(" within ")?;
    Some(Asker {
        name: name.to_owned(),
        level: level.parse().ok()?,
        seconds: seconds.strip_suffix(" seconds.")?.parse().ok()?,
    })
}

/// The player whose asking ended by itself, or by their joining, as the leader is told.
#[must_use]
pub fn asker_done(text: &str) -> Option<&str> {
    let text = text.trim_end();
    text.strip_suffix("'s request to join the fellowship has expired.")
        .or_else(|| text.strip_suffix(" has joined the fellowship."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|&l| l.to_owned()).collect()
    }

    #[test]
    fn the_list_reads_whole_with_names_that_look_like_its_own_words() {
        let list = read_list(&lines(&[
            "Active fellowships (3):",
            "  Mules - 2/10 members, landblock unknown, join: deny, locked",
            "  Olthoi - 1/10 members, landblock 0x01C9, join: ask",
            "  Tuskers - now - 10/10 members, landblock 0xC6A9, join: allow",
        ]))
        .expect("a whole list");
        assert_eq!(
            list[0],
            Fellowship {
                name: "Mules".into(),
                members: 2,
                most: 10,
                landblock: None,
                joining: Joining::Closed,
                locked: true,
            }
        );
        assert_eq!(list[1].joining, Joining::Asks);
        assert_eq!(list[2].name, "Tuskers - now");
        assert_eq!((list[2].members, list[2].joining), (10, Joining::Open));
        // Arwic's landblock.
        let (north, east) = list[2].map_middle().unwrap();
        assert!((north - 33.7).abs() < 1e-6 && (east - 56.9).abs() < 1e-6);
        assert_eq!(list[0].map_middle(), None);
    }

    #[test]
    fn a_list_short_of_its_count_is_not_read_and_an_empty_one_is() {
        let one = "  Olthoi - 1/10 members, landblock 0x01C9, join: ask";
        assert_eq!(read_list(&lines(&["Active fellowships (2):", one])), None);
        assert_eq!(read_list(&lines(&[one])), None);
        assert_eq!(
            read_list(&lines(&["There are no active fellowships."])),
            Some(Vec::new())
        );
        for other in [
            "  Lark",
            "  Lark - hello",
            "  Lark - 1/10 members, landblock 0xZZ, join: ask",
            "Olthoi - 1/10 members, landblock 0x01C9, join: ask",
        ] {
            assert_eq!(list_line(other), None, "{other}");
        }
    }

    #[test]
    fn the_player_s_own_fellowship_says_how_it_is_joined() {
        for (words, joining) in [
            ("leader approval required", Joining::Asks),
            ("allowed automatically", Joining::Open),
            ("disabled", Joining::Closed),
        ] {
            let players = format!("Lark's Fellowship (3/10) - join requests: {words}");
            assert_eq!(own_joining(&players), Some(joining));
            let set = format!("Join requests for Lark's Fellowship are now: {words}.");
            assert_eq!(own_joining(&set), Some(joining));
        }
        assert_eq!(own_joining("  Lark (Leader)"), None);
    }

    #[test]
    fn the_leader_hears_who_asks_and_when_it_is_over() {
        let text = "Old Lark (level 126) is asking to join your fellowship. Type /fcmd accept Old Lark or /fcmd decline Old Lark within 15 seconds.";
        assert_eq!(
            asker(text),
            Some(Asker {
                name: "Old Lark".into(),
                level: 126,
                seconds: 15,
            })
        );
        assert_eq!(
            asker_done("Old Lark's request to join the fellowship has expired."),
            Some("Old Lark")
        );
        assert_eq!(
            asker_done("Old Lark has joined the fellowship."),
            Some("Old Lark")
        );
        assert_eq!(asker_done(text), None);
    }
}
