//! The character's ratings (`/myratings`), one message of six lines, and the players online
//! (`/pop`), which the server may keep off.

/// The command that answers with the character's ratings.
pub const RATINGS: &str = "/myratings";
/// The command that answers with the players online.
pub const POPULATION: &str = "/pop";

/// One rating: all of it, and what worn gear and the active pet give.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rating {
    pub total: i64,
    pub gear: i64,
    pub pet: i64,
}

/// The pet that is out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivePet {
    pub name: String,
    /// The item that called it.
    pub device: Option<String>,
    /// The rating it gives, in the server's word.
    pub grants: Option<String>,
}

/// The character's ratings as the server counts them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ratings {
    pub pet: Option<ActivePet>,
    pub damage: Rating,
    pub damage_resist: Rating,
    pub crit: Rating,
    pub crit_damage: Rating,
    pub crit_damage_resist: Rating,
}

/// The pet of the message's first line, `None` inside where none is out.
#[allow(clippy::option_option)]
fn pet_line(line: &str) -> Option<Option<ActivePet>> {
    let pet = line.strip_prefix("Active pet: ")?;
    if pet == "NONE" {
        return Some(None);
    }
    let (rest, grants) = pet.rsplit_once(", grants ")?;
    let (name, device) = rest.rsplit_once(", device=")?;
    Some(Some(ActivePet {
        name: name.to_owned(),
        device: (device != "NULL").then(|| device.to_owned()),
        grants: (grants != "None").then(|| grants.to_owned()),
    }))
}

/// The rating of the line that begins with `label`.
fn rating_line(line: &str, label: &str) -> Option<Rating> {
    let mut parts = line.strip_prefix(label)?.split('|').map(str::trim);
    let mut part = |word: &str| super::number(parts.next()?.strip_prefix(word)?.trim());
    Some(Rating {
        total: part("total")?,
        gear: part("gear")?,
        pet: part("pet")?,
    })
}

/// The ratings the message `text` gives.
#[must_use]
pub fn ratings(text: &str) -> Option<Ratings> {
    let mut lines = text.lines().map(str::trim_end);
    let pet = pet_line(lines.next()?)?;
    let mut rating = |label| rating_line(lines.next()?, label);
    Some(Ratings {
        pet,
        damage: rating("Dmg:")?,
        damage_resist: rating("DRR:")?,
        crit: rating("Crit:")?,
        crit_damage: rating("CD:")?,
        crit_damage_resist: rating("CDR:")?,
    })
}

/// What the server says of the players online.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Population {
    Online(i64),
    /// The server keeps the command off.
    Off,
}

/// The answer `text` is to [`POPULATION`], if it is one.
#[must_use]
pub fn population(text: &str) -> Option<Population> {
    let text = text.trim_end();
    if text == "This command has been disabled." {
        return Some(Population::Off);
    }
    super::number(text.strip_prefix("Current world population: ")?).map(Population::Online)
}

/// What came of asking for the nearby monsters again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Resent {
    /// How many monsters and moving things came again.
    Sent(u32),
    /// The seconds until the server takes the command again.
    Wait(f64),
}

/// The answer `text` is to `/resendobjs`, if it is one. Other commands may ask for a wait in the
/// same words, so read it only after sending it.
#[must_use]
pub fn resent(text: &str) -> Option<Resent> {
    let text = text.trim_end();
    if let Some(rest) = text.strip_prefix("Please wait ") {
        let seconds = rest.strip_suffix(" second(s) before using this again.")?;
        return seconds.parse::<u32>().ok().map(|n| Resent::Wait(n.into()));
    }
    let (count, _) = text
        .strip_prefix("resendobjs: re-sent ")?
        .split_once(" object(s) to ")?;
    count.parse().ok().map(Resent::Sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATED: &str = "Active pet: Wasp, device=Wasp Essence, grants CritDamage\r\n\
        Dmg:  total 21 | gear 14 | pet 0\r\n\
        DRR:  total 12 | gear 12 | pet 0\r\n\
        Crit: total 3 | gear 3 | pet 0\r\n\
        CD:   total 1,015 | gear 9 | pet 5\r\n\
        CDR:  total -4 | gear 0 | pet 0\r\n";

    #[test]
    fn the_ratings_read_with_their_gear_and_pet() {
        let r = ratings(RATED).expect("the ratings");
        assert_eq!(
            r.pet,
            Some(ActivePet {
                name: "Wasp".into(),
                device: Some("Wasp Essence".into()),
                grants: Some("CritDamage".into()),
            })
        );
        let rating = |total, gear, pet| Rating { total, gear, pet };
        assert_eq!(r.damage, rating(21, 14, 0));
        assert_eq!(r.damage_resist, rating(12, 12, 0));
        assert_eq!(r.crit, rating(3, 3, 0));
        assert_eq!(r.crit_damage, rating(1015, 9, 5));
        assert_eq!(r.crit_damage_resist, rating(-4, 0, 0));
    }

    #[test]
    fn no_pet_and_a_pet_without_a_device_read_and_a_message_cut_short_does_not() {
        let (_, rest) = RATED.split_once("\r\n").unwrap();
        let none = ratings(&format!("Active pet: NONE\n{rest}")).unwrap();
        assert_eq!(none.pet, None);
        let bare = ratings(&format!(
            "Active pet: Wasp, device=NULL, grants None\n{rest}"
        ));
        let pet = bare.unwrap().pet.unwrap();
        assert_eq!((pet.device, pet.grants), (None, None));
        let (cut, _) = RATED.rsplit_once("CDR:").unwrap();
        assert_eq!(ratings(cut), None);
    }

    #[test]
    fn the_players_online_read_or_are_off() {
        assert_eq!(
            population("Current world population: 1,023"),
            Some(Population::Online(1023))
        );
        assert_eq!(
            population("This command has been disabled."),
            Some(Population::Off)
        );
        assert_eq!(
            population("Unique IPs connected in the last 24 hours: 12"),
            None
        );
    }

    #[test]
    fn sending_monsters_again_says_how_many_or_how_long_to_wait() {
        let sent = "resendobjs: re-sent 6 object(s) to Corvane Ashmere (within 40m).";
        assert_eq!(resent(sent), Some(Resent::Sent(6)));
        let wait = "Please wait 9 second(s) before using this again.";
        assert_eq!(resent(wait), Some(Resent::Wait(9.0)));
        assert_eq!(resent("Please wait for it to be answered."), None);
    }
}
