//! Societies: the rank a ribbon count stands for, today's ribbons, and the society quests.

use std::sync::LazyLock;

use crate::csv;
use crate::flags::FlagStore;

/// Membership and rank, from the three rank properties: the ribbon count of the one joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    pub value: i32,
    pub society: &'static str,
}

impl Standing {
    /// `ranks`: Celestial Hand, Eldrytch Web, Radiant Blood.
    pub fn new(ranks: [i32; 3]) -> Self {
        ["Celestial Hand", "Eldrytch Web", "Radiant Blood"]
            .into_iter()
            .zip(ranks)
            .find(|(_, v)| *v > 0)
            .map_or(
                Self {
                    value: 0,
                    society: "None",
                },
                |(society, value)| Self { value, society },
            )
    }

    pub fn is_member(self) -> bool {
        self.value > 0
    }

    /// 0 for none, then Initiate to Master.
    fn rank(self) -> usize {
        [0, 100, 300, 600, 1000]
            .iter()
            .filter(|floor| self.value > **floor)
            .count()
    }

    pub fn rank_name(self) -> &'static str {
        ["None", "Initiate", "Adept", "Knight", "Lord", "Master"][self.rank()]
    }

    /// Empty once the ribbons for Master are in.
    pub fn next_rank_name(self) -> &'static str {
        if self.value > 994 {
            return "";
        }
        ["", "Adept", "Knight", "Lord", "Master", ""][self.rank()]
    }

    /// Ribbons a day by rank; 0 at Master, which has no limit.
    pub fn daily_limit(self) -> i32 {
        [0, 50, 100, 150, 200, 0][self.rank()]
    }

    /// The rank bar's end: ribbons go in five at a time.
    pub fn rank_max(self) -> i32 {
        [0, 95, 295, 595, 995, 1000][self.rank()]
    }

    /// At a rank's floor, whose last ribbon came from the promotion.
    fn freshly_promoted(self) -> bool {
        matches!(self.value, 1 | 101 | 301 | 601 | 1001)
    }

    /// Ribbons turned in, without a promotion's own.
    pub fn progress(self) -> i32 {
        self.value - i32::from(self.freshly_promoted())
    }

    pub fn ribbons_to_next(self) -> i32 {
        if self.next_rank_name().is_empty() {
            0
        } else {
            self.rank_max() - self.progress()
        }
    }

    fn has_reached(self, rank: &str) -> bool {
        ["Initiate", "Adept", "Knight", "Lord", "Master"]
            .iter()
            .position(|r| *r == rank)
            .is_some_and(|i| self.rank() > i)
    }

    /// Ribbons turned in today. The counter is reset by the next turn-in, so once its timer has run
    /// out it is stale and today's count is 0.
    pub fn ribbons_today(self, flags: &FlagStore, now: i64) -> i32 {
        let running = flags
            .get("societyribbonsperdaytimer")
            .is_some_and(|t| !t.ready(now));
        if self.freshly_promoted() || !running {
            return 0;
        }
        flags
            .get("societyribbonsperdaycounter")
            .map_or(0, |c| c.solves)
    }
}

/// A row of the society list: a quest, a "Rank: ..." heading or a gap.
#[derive(Debug, Clone, Default)]
pub struct SocietyQuest {
    pub name: String,
    pub flag: String,
    pub area: String,
    pub url: String,
    pub hint: String,
}

impl SocietyQuest {
    pub fn is_blank(&self) -> bool {
        self.name == "Blank"
    }

    pub fn is_heading(&self) -> bool {
        self.name.starts_with("Rank:")
    }

    fn rank_test(&self) -> Option<&str> {
        self.name
            .strip_suffix(" Test")
            .filter(|r| ["Adept", "Knight", "Lord", "Master"].contains(r))
    }

    fn is_membership(&self) -> bool {
        matches!(
            self.flag.as_str(),
            "celestialhandmember" | "eldrytchwebmember" | "radiantbloodmember"
        )
    }

    /// A rank test once the rank is reached, membership by the rank, a one-time quest by a solve,
    /// and a repeatable one while its timer runs.
    pub fn is_complete(&self, s: Standing, flags: &FlagStore, now: i64) -> bool {
        if let Some(rank) = self.rank_test() {
            return s.has_reached(rank);
        }
        if self.is_membership() {
            return s.is_member() && self.name.starts_with(s.society);
        }
        flags.get(&self.flag).is_some_and(|f| {
            if f.repeat == 0 {
                f.solves > 0
            } else {
                !f.ready(now)
            }
        })
    }

    pub fn status(&self, s: Standing, flags: &FlagStore, now: i64) -> String {
        if self.rank_test().is_some() || self.is_membership() {
            let done = self.is_complete(s, flags, now);
            return if done { "completed" } else { "" }.into();
        }
        match flags.get(&self.flag) {
            None => "ready".into(),
            Some(f) if f.repeat == 0 => if f.solves > 0 { "completed" } else { "ready" }.into(),
            Some(f) => f.next_available(now),
        }
    }
}

pub static ALL: LazyLock<Vec<SocietyQuest>> = LazyLock::new(|| {
    csv::rows(include_str!("../data/society.csv"))
        .1
        .map(|f| {
            let at = |i| csv::field(&f, Some(i)).to_owned();
            SocietyQuest {
                name: at(0),
                flag: at(1).to_lowercase(),
                area: at(2),
                url: at(3),
                hint: at(4),
            }
        })
        .collect()
});

/// The rows shown: a member sees neither the first quest nor the other societies' initiations.
pub fn visible(s: Standing) -> impl Iterator<Item = &'static SocietyQuest> {
    ALL.iter().filter(move |q| {
        !s.is_member()
            || q.name != "Investigating the Societies"
                && (!q.name.ends_with(" Initiation") || q.name.starts_with(s.society))
    })
}
