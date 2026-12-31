//! Every character title and how to earn it.

use std::sync::LazyLock;

use crate::csv;

/// One title.
#[derive(Debug, Clone, Default)]
pub struct Title {
    pub number: i32,
    pub name: String,
    pub id: u32,
    kind: String,
    category: String,
    pub level: i32,
    pub url: String,
    pub hint: String,
}

impl Title {
    /// It can no longer be earned.
    pub fn unavailable(&self) -> bool {
        self.category == "Unavailable"
    }

    /// Where it is earned.
    pub fn group(&self) -> &str {
        if self.kind.is_empty() {
            &self.category
        } else {
            &self.kind
        }
    }
}

/// Every title, by where it is earned, then level.
pub static ALL: LazyLock<Vec<Title>> = LazyLock::new(|| {
    let mut all: Vec<Title> = csv::rows(include_str!("../data/titles.csv"))
        .1
        .map(|f| {
            let at = |i| csv::field(&f, Some(i)).to_owned();
            Title {
                number: csv::number(&f, Some(0)).unwrap_or(0),
                name: at(1),
                id: csv::number(&f, Some(2)).unwrap_or(0),
                kind: at(3),
                category: at(4),
                level: csv::number(&f, Some(5)).unwrap_or(0),
                url: at(6),
                hint: at(7),
            }
        })
        .collect();
    all.sort_by_cached_key(|t| (t.group().to_lowercase(), t.level, t.number));
    all
});
