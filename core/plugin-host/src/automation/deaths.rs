//! The character's deaths since it logged in, which the engine counts, from the count the server
//! keeps over the character's whole life.

use pyreal_client_model::qualities::Qualities;
use pyreal_primitives::ObjectId;
use pyreal_rules::quality::QualityRead;

/// Integer property 43, the character's count of deaths, which the server raises at each. A
/// character that never died has none.
const DEATHS: u32 = 43;

/// The count as it stood at login, and the deaths seen since.
#[derive(Debug, Default)]
pub(super) struct DeathCount {
    /// The character counted for: its id, its name and the count it logged in with.
    login: Option<(ObjectId, String, u32)>,
    since: u32,
}

impl DeathCount {
    /// The deaths since `player`, called `name`, logged in, as its properties say once it is
    /// `described`. `None` until its description has arrived: before then its properties are
    /// empty, which reads as never having died, and the count arriving after would look like that
    /// many deaths at once.
    pub(super) fn since_login(
        &mut self,
        player: ObjectId,
        name: &str,
        described: Option<&Qualities>,
    ) -> Option<u32> {
        let q = described?;
        let count = u32::try_from(q.int(DEATHS).unwrap_or(0)).unwrap_or(0);
        match &self.login {
            // The count never falls: an older copy of the properties, put back for a moment,
            // must not make the next true one look like more deaths.
            Some((id, n, first)) if *id == player && n == name => {
                self.since = self.since.max(count.saturating_sub(*first));
            }
            _ => {
                self.login = Some((player, name.to_owned(), count));
                self.since = 0;
            }
        }
        Some(self.since)
    }
}

#[cfg(test)]
mod tests {
    use pyreal_client_model::qualities::{StatKey, StatType, StatValue};

    use super::*;

    const ME: ObjectId = ObjectId(0x5000_0001);

    fn described(deaths: Option<i32>) -> Qualities {
        let mut q = Qualities::new();
        if let Some(n) = deaths {
            q.set(StatKey::new(StatType::Int, DEATHS), StatValue::Int(n));
        }
        q
    }

    /// The log of 4 December: a character with 1594 deaths to its name logged in, and the run
    /// stopped for "1594 times within an hour".
    #[test]
    fn a_lifetime_of_deaths_arriving_after_the_login_is_none_since_it() {
        let mut count = DeathCount::default();
        assert_eq!(count.since_login(ME, "Alba", None), None);
        let q = described(Some(1594));
        assert_eq!(count.since_login(ME, "Alba", Some(&q)), Some(0));
        let q = described(Some(1595));
        assert_eq!(count.since_login(ME, "Alba", Some(&q)), Some(1));
    }

    #[test]
    fn a_first_death_counts_and_an_older_copy_does_not_count_it_twice() {
        let mut count = DeathCount::default();
        assert_eq!(
            count.since_login(ME, "Alba", Some(&described(None))),
            Some(0)
        );
        assert_eq!(
            count.since_login(ME, "Alba", Some(&described(Some(1)))),
            Some(1)
        );
        assert_eq!(
            count.since_login(ME, "Alba", Some(&described(None))),
            Some(1)
        );
        assert_eq!(
            count.since_login(ME, "Alba", Some(&described(Some(1)))),
            Some(1)
        );
    }

    #[test]
    fn another_character_starts_its_own_count() {
        let mut count = DeathCount::default();
        assert_eq!(
            count.since_login(ME, "Alba", Some(&described(Some(2)))),
            Some(0)
        );
        // Another world can give another character the same id.
        assert_eq!(
            count.since_login(ME, "Mule", Some(&described(Some(900)))),
            Some(0)
        );
        let other = ObjectId(0x5000_0002);
        assert_eq!(
            count.since_login(other, "Mule", Some(&described(Some(950)))),
            Some(0)
        );
    }
}
