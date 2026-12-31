//! The trackers: the Legendary Key quests John in Arwic counts, and the exploration markers.

use std::sync::LazyLock;

use crate::csv;
use crate::flags::FlagStore;
use crate::time;

/// John's count of the different Legendary Key quests done.
const JOHN_COUNTER: &str = "legendaryquestcounter_0913";
/// The Legendary Key quests John asks for.
pub const JOHN_TARGET: i32 = 30;

/// One Legendary Key quest. Its first flag is its completion stamp; any others only add timers.
#[derive(Debug, Clone, Default)]
pub struct Legendary {
    pub group: String,
    pub name: String,
    /// The short name players use, or empty.
    pub common: String,
    pub luminance: i64,
    pub flags: Vec<String>,
    pub url: String,
    pub note: String,
    pub video: String,
}

impl Legendary {
    pub fn label(&self) -> String {
        if self.common.is_empty() {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, self.common)
        }
    }

    /// Done at least once.
    pub fn have(&self, flags: &FlagStore) -> bool {
        self.flags.iter().any(|f| flags.get(f).is_some())
    }

    /// Seconds until it can be run again: the longest wait of its flags. `None` when never done.
    pub fn time_left(&self, flags: &FlagStore, now: i64) -> Option<i64> {
        self.flags
            .iter()
            .filter_map(|f| flags.get(f))
            .map(|f| {
                if f.repeat > 0 && f.completed.is_some() {
                    f.wait(now).max(0)
                } else {
                    0
                }
            })
            .max()
    }

    /// "missing", "ready" or the time left.
    pub fn status(&self, flags: &FlagStore, now: i64) -> String {
        match self.time_left(flags, now) {
            None => "missing".into(),
            Some(0) => "ready".into(),
            Some(left) => time::friendly(left),
        }
    }

    /// When its latest flag was stamped.
    pub fn completed(&self, flags: &FlagStore) -> Option<i64> {
        self.flags
            .iter()
            .filter_map(|f| flags.get(f)?.completed)
            .max()
    }
}

/// John's counter; `None` when the character doesn't hold it.
pub fn john_count(flags: &FlagStore) -> Option<i32> {
    flags.get(JOHN_COUNTER).map(|f| f.solves)
}

/// Who wrote the Legendary Key list's notes.
pub const LEGENDARY_NOTES_BY: &str = "Notes by Billobs";

pub static LEGENDARY: LazyLock<Vec<Legendary>> =
    LazyLock::new(|| parse_legendary(include_str!("../data/legendary.csv")));

/// A Legendary list: a row with no quest name is left out, and a bad number reads as 0.
pub(crate) fn parse_legendary(text: &str) -> Vec<Legendary> {
    let (cols, rows) = csv::rows(text);
    let [group, name, common, lum, flags, url, note, video] = [
        "group",
        "quest",
        "commonname",
        "luminance",
        "flags",
        "url",
        "note",
        "video",
    ]
    .map(|n| cols.find(&[n]));
    rows.map(|f| {
        let at = |i| csv::field(&f, i).to_owned();
        Legendary {
            group: at(group),
            name: at(name),
            common: at(common),
            luminance: csv::number(&f, lum).unwrap_or(0),
            flags: at(flags)
                .to_lowercase()
                .split(';')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect(),
            url: at(url),
            note: at(note),
            video: at(video),
        }
    })
    .filter(|q| !q.name.is_empty())
    .collect()
}

/// One of the 100 exploration markers. Ten share a flag, whose solves are a bit for each found.
#[derive(Debug, Clone, Default)]
pub struct Marker {
    pub number: i32,
    pub name: String,
    pub location: String,
    pub bit: i32,
    pub flag: String,
    pub hint: String,
}

impl Marker {
    pub fn is_found(&self, flags: &FlagStore) -> bool {
        flags
            .get(&self.flag)
            .is_some_and(|f| f.solves & self.bit == self.bit)
    }

    pub fn label(&self) -> String {
        format!("#{} {}", self.number, self.name)
    }

    pub fn url(&self) -> String {
        format!(
            "https://acportalstorm.com/wiki/Dereth_Exploration/Markers_by_Efficiency#{}",
            self.location.replace(' ', "_")
        )
    }
}

pub static MARKERS: LazyLock<Vec<Marker>> = LazyLock::new(|| {
    csv::rows(include_str!("../data/markers.csv"))
        .1
        .map(|f| {
            let at = |i| csv::field(&f, Some(i)).to_owned();
            Marker {
                number: csv::number(&f, Some(0)).unwrap_or(0),
                name: at(1),
                location: at(2),
                bit: csv::number(&f, Some(3)).unwrap_or(0),
                flag: at(4).to_lowercase(),
                hint: at(5),
            }
        })
        .collect()
});
