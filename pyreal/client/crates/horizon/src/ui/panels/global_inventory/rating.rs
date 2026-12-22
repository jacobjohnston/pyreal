//! Rating words in Global Inventory's search (RynthInventory's `RatingSearch`): the tags RynthAi's
//! Item Info prints, so `cd3`, `cd 3`, `cd>=3` and `cd3+` find an item with Crit Damage 3 or
//! more; `>`, `=`, `<=` and `<` compare otherwise, and a bare `cd` finds any Crit Damage (or the
//! letters in a name). Ratings are known only for items assessed when they were recorded.

use super::record::ItemRecord;

/// A comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    AtLeast,
    More,
    Equal,
    AtMost,
    Less,
}

/// The gear ratings: property id, the tag, its name and other words for it.
pub const RATINGS: [(u32, &str, &str, &[&str]); 14] = [
    (370, "D", "Damage", &[]),
    (371, "DR", "Damage Resist", &[]),
    (372, "C", "Crit", &[]),
    (374, "CD", "Crit Damage", &[]),
    (373, "CR", "Crit Resist", &[]),
    (375, "CDR", "Crit Damage Resist", &[]),
    (376, "HB", "Healing Boost", &[]),
    (379, "V", "Vitality", &["vit"]),
    (377, "NR", "Nether Resist", &[]),
    (378, "LR", "Life Resist", &[]),
    (383, "PKD", "PK Damage", &[]),
    (384, "PKDR", "PK Damage Resist", &[]),
    (388, "OP", "Overpower", &[]),
    (389, "OPR", "Overpower Resist", &[]),
];

/// The search box's tooltip lines about ratings.
pub const HELP: [&str; 3] = [
    "Enter a rating code and minimum value, such as cd3, cdr 2, d>=2 or vit1.",
    "Rating codes: D, DR, C, CD, CR, CDR, HB, V, NR, LR, PKD, PKDR, OP and OPR. Supported comparisons include >, =, <= and <.",
    "Ratings are available only for items assessed before recording.",
];

/// A rating word: the property, the comparison and its number; `bare` when no number was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    pub stype: u32,
    pub op: Op,
    pub value: i32,
    pub bare: bool,
    /// The word as typed, lower case.
    pub text: String,
}

/// The rating a word names ("cd", "vit").
#[must_use]
pub fn find(word: &str) -> Option<u32> {
    RATINGS
        .iter()
        .find(|(_, tag, _, also)| {
            tag.eq_ignore_ascii_case(word) || also.iter().any(|a| a.eq_ignore_ascii_case(word))
        })
        .map(|(id, ..)| *id)
}

/// One search word read as a rating word.
#[must_use]
pub fn parse(term: &str) -> Option<Term> {
    let t = term.trim();
    let letters = t
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(t.len());
    if letters == 0 {
        return None;
    }
    let stype = find(&t[..letters])?;
    let rest: String = t[letters..].chars().filter(|c| *c != ' ').collect();
    let text = t.to_lowercase();
    if rest.is_empty() {
        return Some(Term {
            stype,
            op: Op::AtLeast,
            value: 1,
            bare: true,
            text,
        });
    }
    let (op, rest) = [
        (">=", Op::AtLeast),
        ("<=", Op::AtMost),
        (">", Op::More),
        ("<", Op::Less),
        ("=", Op::Equal),
    ]
    .iter()
    .find_map(|(p, op)| rest.strip_prefix(p).map(|r| (*op, r)))
    .unwrap_or((Op::AtLeast, rest.as_str()));
    let rest = if op == Op::AtLeast {
        rest.strip_suffix('+').unwrap_or(rest)
    } else {
        rest
    };
    if rest.is_empty() || rest.len() > 4 || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(Term {
        stype,
        op,
        value: rest.parse().ok()?,
        bare: false,
        text,
    })
}

fn tag_with_op(term: &str) -> bool {
    let s = term.trim_end_matches(['>', '<', '=']);
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphabetic()) && find(s).is_some()
}

fn number_part(term: &str) -> bool {
    let s = term
        .trim_start_matches(['>', '<', '='])
        .trim_end_matches('+');
    !s.is_empty() && term.len() - s.len() <= 3 && s.chars().all(|c| c.is_ascii_digit())
}

/// The search's words split into plain words and rating words; a tag and the number after it
/// ("cdr 2") are one word.
#[must_use]
pub fn split(terms: &[String]) -> (Vec<String>, Vec<Term>) {
    let (mut text, mut ratings) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < terms.len() {
        let term = &terms[i];
        if let Some(joined) = terms
            .get(i + 1)
            .filter(|next| tag_with_op(term) && number_part(next))
            .and_then(|next| parse(&format!("{term}{next}")))
        {
            ratings.push(joined);
            i += 2;
            continue;
        }
        match parse(term) {
            Some(r) => ratings.push(r),
            None => text.push(term.clone()),
        }
        i += 1;
    }
    (text, ratings)
}

/// The item's value for a rating; 0 when it has none.
#[must_use]
pub fn value_of(item: &ItemRecord, stype: u32) -> i32 {
    item.ratings
        .iter()
        .find(|(id, _)| *id == stype)
        .map_or(0, |(_, v)| *v)
}

/// Whether the item passes a rating word.
#[must_use]
pub fn matches(t: &Term, item: &ItemRecord) -> bool {
    let v = value_of(item, t.stype);
    if t.bare {
        return v > 0;
    }
    match t.op {
        Op::More => v > t.value,
        Op::Equal => v == t.value,
        Op::AtMost => v > 0 && v <= t.value,
        Op::Less => v > 0 && v < t.value,
        Op::AtLeast => v > 0 && v >= t.value,
    }
}

/// "D 3, CD 2" for an item's ratings in Item Info's order; empty for none.
#[must_use]
pub fn describe(item: &ItemRecord) -> String {
    RATINGS
        .iter()
        .filter_map(|(id, tag, ..)| {
            let v = value_of(item, *id);
            (v != 0).then(|| format!("{tag} {v}"))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn rating_words_read_as_rynthinventory_reads_them() {
        let item = ItemRecord {
            ratings: vec![(374, 3), (375, 1)],
            ..ItemRecord::default()
        };
        for (typed, hit) in [
            ("cd3", true),
            ("cd 3", true),
            ("cd>=3", true),
            ("cd3+", true),
            ("cd>3", false),
            ("cd=3", true),
            ("cd<3", false),
            ("cdr", true),
            ("d1", false),
            ("vit1", false),
        ] {
            let (text, ratings) = split(&words(typed));
            assert!(text.is_empty(), "{typed}: {text:?}");
            assert_eq!(ratings.len(), 1, "{typed}");
            assert_eq!(matches(&ratings[0], &item), hit, "{typed}");
        }
        let (text, ratings) = split(&words("gold cd 2"));
        assert_eq!((text, ratings.len()), (words("gold"), 1));
        assert_eq!(describe(&item), "CD 3, CDR 1");
        assert!(parse("cd12345").is_none());
    }
}
