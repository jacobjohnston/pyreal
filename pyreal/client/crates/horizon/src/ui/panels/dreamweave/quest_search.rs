//! The search of the quest lists: the words typed, what of a quest holds them, and what the pages
//! say of the matches. It reads only what the client already holds.

use std::collections::HashMap;
use std::sync::Arc;

use super::quest_find;
use super::quests::{reward_text, Catalog, CatalogEntry};

/// `text` as words to compare: lowercase, split at anything but letters and digits, apostrophes
/// left out so that "Warden's" and "wardens" are one.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    text.chars()
        .filter(|c| !matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '`'))
        .collect::<String>()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Where each of the words `typed` begins a word of `fields`: the places of the fields it takes,
/// the earliest for each word, in order. `None` when a word begins none.
#[must_use]
pub fn places(typed: &[String], fields: &[Vec<String>]) -> Option<Vec<usize>> {
    let mut at = typed
        .iter()
        .map(|t| {
            fields
                .iter()
                .position(|f| f.iter().any(|w| w.starts_with(t.as_str())))
        })
        .collect::<Option<Vec<usize>>>()?;
    at.sort_unstable();
    at.dedup();
    Some(at)
}

/// What of a catalog quest holds a word, where its name does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Giver,
    /// The reward line at this place.
    Reward(usize),
    /// A kind of reward: its group and its name.
    Kind(&'static str, &'static str),
}

/// Why a quest matches, in words; empty when its name alone does.
#[must_use]
pub fn why_words(e: &CatalogEntry, why: &[Why], span: Option<u64>) -> String {
    let parts: Vec<String> = why
        .iter()
        .map(|w| match w {
            Why::Giver => format!("Given by {}", e.giver),
            Why::Reward(i) => {
                let line = e.rewards.get(*i).map_or("", String::as_str);
                format!("Reward: {}", reward_text(line, span))
            }
            Why::Kind(group, name) => format!("Reward type: {group} ({name})"),
        })
        .collect();
    parts.join("  ·  ")
}

/// A catalog quest's words: its name's, then those of each [`Why`].
#[derive(Debug)]
struct Indexed {
    fields: Vec<Vec<String>>,
    why: Vec<Why>,
}

impl Indexed {
    fn of(e: &CatalogEntry) -> Self {
        let mut fields = vec![words(&e.title)];
        let mut why = Vec::new();
        let mut add = |w: Why, text: &str| {
            why.push(w);
            fields.push(words(text));
        };
        add(Why::Giver, &e.giver);
        for (i, line) in e.rewards.iter().enumerate() {
            add(Why::Reward(i), line);
        }
        for (group, name) in quest_find::kinds(e.categories) {
            add(Why::Kind(group, name), &format!("{group} {name} {name}s"));
        }
        Self { fields, why }
    }

    fn find(&self, typed: &[String]) -> Option<Vec<Why>> {
        let at = places(typed, &self.fields)?;
        // Place 0 is the name, which the row shows.
        let others = at.into_iter().filter_map(|i| i.checked_sub(1));
        Some(others.map(|i| self.why[i]).collect())
    }
}

/// The catalog's matches for what was typed: why each quest matches, by its place; `None` for one
/// that does not.
pub type Hits = Arc<Vec<Option<Vec<Why>>>>;

/// The catalog split into words once, and the matches of what was last typed.
#[derive(Debug, Default)]
pub struct Search {
    /// The catalog the index is of: its hash and how many quests it has.
    of: Option<(Option<[u8; 8]>, usize)>,
    index: Vec<Indexed>,
    by_id: HashMap<String, usize>,
    last: Option<(Vec<String>, Hits)>,
}

impl Search {
    /// The quests of `c` that match `typed`, looked for again only once either has changed.
    pub fn look(&mut self, c: &Catalog, typed: &[String]) -> Hits {
        let of = Some((c.held, c.entries.len()));
        if self.of != of {
            self.of = of;
            self.index = c.entries.iter().map(Indexed::of).collect();
            let ids = c.entries.iter().enumerate();
            self.by_id = ids.map(|(i, e)| (e.id.to_lowercase(), i)).collect();
            self.last = None;
        }
        if let Some((_, hits)) = self.last.as_ref().filter(|(t, _)| t == typed) {
            return Arc::clone(hits);
        }
        let hits: Hits = Arc::new(self.index.iter().map(|q| q.find(typed)).collect());
        self.last = Some((typed.to_vec(), Arc::clone(&hits)));
        hits
    }

    /// The place in the catalog last looked through of the quest `id`.
    #[must_use]
    pub fn place(&self, id: &str) -> Option<usize> {
        self.by_id.get(&id.to_lowercase()).copied()
    }
}

/// What the Find Quests page says beside its list while no quest is shown: `shown` quests listed
/// under the choice `list`, of `in_all` that the search finds; `None` with nothing typed.
#[must_use]
pub fn found_words(shown: usize, in_all: Option<usize>, list: &str) -> Vec<String> {
    let Some(in_all) = in_all else {
        return vec![match shown {
            0 => format!("No quests are in the {list} list."),
            1 => "1 quest. Choose it to see it.".to_owned(),
            n => format!("{n} quests. Choose one to see it."),
        }];
    };
    let mut says = vec![match (shown, in_all) {
        (0, 0) => "No quests match your search.".to_owned(),
        (0, _) => format!("No quests in the {list} list match your search."),
        _ => matching(shown),
    }];
    match in_all.saturating_sub(shown) {
        0 if shown == 0 => says.push("Try fewer words, or check the spelling.".to_owned()),
        0 => {}
        1 if shown == 0 => {
            says.push("1 quest in the All list matches. Choose All to see it.".to_owned());
        }
        n if shown == 0 => says.push(format!(
            "{n} quests in the All list match. Choose All to see them."
        )),
        1 => says.push("1 more quest in the All list matches. Choose All to see it.".to_owned()),
        n => says.push(format!(
            "{n} more quests in the All list match. Choose All to see them."
        )),
    }
    says
}

/// "12 quests match your search. Choose one to see it."
#[must_use]
pub fn matching(n: usize) -> String {
    if n == 1 {
        "1 quest matches your search. Choose it to see it.".to_owned()
    } else {
        format!("{n} quests match your search. Choose one to see it.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quest(title: &str, giver: &str, rewards: &[&str], categories: u32) -> CatalogEntry {
        CatalogEntry {
            id: title.to_lowercase(),
            title: title.into(),
            giver: giver.into(),
            rewards: rewards.iter().map(|r| (*r).to_owned()).collect(),
            categories,
            ..CatalogEntry::default()
        }
    }

    fn catalog() -> Catalog {
        let mut c = Catalog::default();
        c.entries = vec![
            quest(
                "The Warden's Drift-Door",
                "Ulla",
                &["Knotted Cord"],
                1 << 14,
            ),
            quest("Lost Pages", "Warden Ise", &["2,000 experience"], 0),
            quest("Frozen Fury", "Hrolf", &["Frost Shard", "Warden Cloak"], 1),
        ];
        c
    }

    fn found(typed: &str) -> Vec<usize> {
        let hits = Search::default().look(&catalog(), &words(typed));
        (0..hits.len()).filter(|i| hits[*i].is_some()).collect()
    }

    #[test]
    fn words_match_in_any_order_whatever_their_case_hyphens_and_apostrophes() {
        for typed in [
            "warden door",
            "DOOR warden",
            "warden's drift-door",
            "warden\u{2019}s",
            "wardens",
        ] {
            assert_eq!(found(typed), [0], "{typed}");
        }
        // The start of a word is enough; its middle is not, and each word has to be found.
        assert_eq!(found("froz"), [2]);
        assert!(found("rozen").is_empty());
        assert!(found("frozen door").is_empty());
        assert_eq!(found(" - ").len(), 3, "nothing to look for");
    }

    #[test]
    fn a_match_outside_the_name_says_what_matched() {
        let c = catalog();
        let why = |i: usize, typed: &str| {
            let hits = Search::default().look(&c, &words(typed));
            hits[i].as_ref().map(|w| why_words(&c.entries[i], w, None))
        };
        assert_eq!(found("warden"), [0, 1, 2]);
        assert_eq!(why(0, "warden").as_deref(), Some(""));
        assert_eq!(why(1, "warden").as_deref(), Some("Given by Warden Ise"));
        assert_eq!(why(2, "warden").as_deref(), Some("Reward: Warden Cloak"));
        assert_eq!(
            why(2, "frozen hrolf shard").as_deref(),
            Some("Given by Hrolf  ·  Reward: Frost Shard")
        );
        // A kind of reward, one or several.
        for typed in ["cloak", "cloaks", "armor"] {
            let says = why(0, typed);
            assert_eq!(says.as_deref(), Some("Reward type: Armor (Cloak)"));
        }
    }

    #[test]
    fn the_matches_are_looked_for_again_when_the_text_or_the_catalog_changes() {
        let mut c = catalog();
        let mut s = Search::default();
        let first = s.look(&c, &words("warden"));
        assert!(Arc::ptr_eq(&first, &s.look(&c, &words("Warden "))));
        assert!(!Arc::ptr_eq(&first, &s.look(&c, &words("lost"))));
        assert_eq!(s.place("Lost Pages"), Some(1));
        c.entries.push(quest("Warden Hunt", "", &[], 0));
        assert_eq!(s.look(&c, &words("warden")).iter().flatten().count(), 4);
    }

    #[test]
    fn the_page_counts_what_is_listed_and_says_where_more_matches_are() {
        let says = |shown, all| found_words(shown, all, "Can Do Now").join(" ");
        assert_eq!(says(577, None), "577 quests. Choose one to see it.");
        assert_eq!(
            says(3, Some(3)),
            "3 quests match your search. Choose one to see it."
        );
        assert!(says(3, Some(5))
            .ends_with("2 more quests in the All list match. Choose All to see them."));
        assert_eq!(
            says(0, Some(1)),
            "No quests in the Can Do Now list match your search. \
             1 quest in the All list matches. Choose All to see it."
        );
        assert!(says(0, Some(0)).starts_with("No quests match your search."));
    }
}
