//! AutoTrade's rules: what is never put in a trade, how much a `Keep #` rule gives, and whose
//! accept is answered. Ported from UtilityBelt's AutoTrade (MIT licensed) as RynthAi has it; see
//! `docs/plugins/THIRD-PARTY.md`.

use std::collections::BTreeMap;

/// What keeps an item from ever being put in a trade by AutoTrade.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    pub appraised: bool,
    pub worn: bool,
    /// A pack or a focus.
    pub pack: bool,
    /// Marked Keep by the player.
    pub keep_marked: bool,
    /// Named on the Items window's lists or by a monster rule.
    pub in_use: bool,
    pub attuned: bool,
    pub bonded: bool,
    pub retained: bool,
    pub rare: bool,
    pub tinkered: bool,
    pub imbued: bool,
    pub inscribed: bool,
}

impl Facts {
    /// Why the item is never added, or `None` when it may be.
    #[must_use]
    pub fn held_back(&self) -> Option<&'static str> {
        [
            (!self.appraised, "not identified"),
            (self.worn, "equipped"),
            (self.pack, "a pack or focus"),
            (self.keep_marked, "marked Keep"),
            (self.in_use, "on your weapon or consumable lists"),
            (self.attuned, "attuned"),
            (self.bonded, "bonded"),
            (self.retained, "retained"),
            (self.rare, "a rare"),
            (self.tinkered, "tinkered"),
            (self.imbued, "imbued"),
            (self.inscribed, "inscribed"),
        ]
        .into_iter()
        .find_map(|(so, why)| so.then_some(why))
    }
}

/// What the trade profile says of an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Say {
    /// A Keep or `Keep #` rule decides it, for sure: its name, what its items are counted under,
    /// and the number of a `Keep #`.
    Give {
        rule: String,
        key: String,
        up_to: Option<i32>,
    },
    /// A Keep rule (this one) matches or might, but not for sure.
    Unsure(String),
    /// No Keep rule wants it, or a rule of another kind decides it.
    No,
}

/// What is done with one item a rule gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    /// The whole stack goes in.
    Add,
    /// This many are split off and go in.
    Split(u32),
    /// None of it goes in.
    Stay,
}

/// How many each `Keep #` rule has given or held on to so far, by the rule's key. A number over
/// nought gives that many; one under nought keeps that many and gives the rest.
#[derive(Debug, Clone, Default)]
pub struct Counts(BTreeMap<String, u64>);

impl Counts {
    /// What to do with a stack of `stack` that `rule` matched, smallest stacks asked first.
    pub fn decide(&mut self, rule: &str, up_to: Option<i32>, stack: u32) -> Move {
        let Some(n) = up_to else {
            return Move::Add;
        };
        let count = self.0.entry(rule.to_owned()).or_default();
        let size = u64::from(stack);
        let limit = u64::from(n.unsigned_abs());
        let split = |part: u64| Move::Split(u32::try_from(part).unwrap_or(stack));
        if n < 0 {
            // Keep this many, give the rest.
            if *count >= limit {
                return Move::Add;
            }
            let still = limit - *count;
            if size > still {
                *count = limit;
                split(size - still)
            } else {
                *count += size;
                Move::Stay
            }
        } else {
            // Give this many.
            if *count >= limit {
                return Move::Stay;
            }
            let room = limit - *count;
            if size > room {
                *count = limit;
                split(room)
            } else {
                *count += size;
                Move::Add
            }
        }
    }

    /// A stack a rule matched that is in the trade window already: it counts towards what a rule
    /// gives, and not towards what it keeps.
    pub fn offered(&mut self, rule: &str, up_to: Option<i32>, stack: u32) {
        if up_to.is_some_and(|n| n >= 0) {
            *self.0.entry(rule.to_owned()).or_default() += u64::from(stack);
        }
    }
}

/// The most compiled size one name pattern may take.
const PATTERN_SIZE: usize = 1 << 20;

/// `pattern` as a test of a whole name, without regard to case: it must match from the first
/// letter to the last, so `Bob` is Bob alone and never Bobby.
///
/// # Errors
/// It is blank, or it does not compile.
pub fn name_pattern(pattern: &str) -> Result<regex::Regex, String> {
    let pattern = crate::pattern::translate(pattern.trim());
    let build = |p: &str| {
        regex::RegexBuilder::new(p)
            .case_insensitive(true)
            .size_limit(PATTERN_SIZE)
            .build()
            .map_err(|_| "Invalid regex".to_owned())
    };
    if pattern.is_empty() {
        return Err("a blank pattern names no one".to_owned());
    }
    // Alone first: a stray bracket must not close the group the anchors go around.
    build(&pattern)?;
    build(&format!(r"\A(?:{pattern})\z"))
}

/// The first of `patterns` that names the whole of `name`. Blank and broken patterns name no one.
#[must_use]
pub fn listed<'p>(name: &str, patterns: &'p [String]) -> Option<&'p str> {
    if name.trim().is_empty() {
        return None;
    }
    patterns
        .iter()
        .map(String::as_str)
        .find(|p| name_pattern(p).is_ok_and(|re| re.is_match(name)))
}
