//! Chat rules: text a line is looked for in, and what is done with the lines that have it. A
//! rule moves them to a tab, also shows them in one, hides them, or only colours them. Rules run
//! top to bottom: the first that moves or hides a line decides where it goes, rules that also show
//! it add up, and lines no rule moved go to the tabs whose channels take them. The rules are this
//! interface's own, kept in its settings file.
//!
//! A rule looks at the line's text as the game wrote it, without the log's timestamp. Contains,
//! Starts With and Ends With take plain text in any case; Pattern is a regular expression in any
//! case, matched in time that grows with the line only, so no rule can stall the chat.

use crate::draw::Argb;

/// The longest text a rule keeps, in characters.
pub const TEXT_MAX: usize = 300;

/// How a rule's text is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Find {
    #[default]
    Contains,
    StartsWith,
    EndsWith,
    Pattern,
}

/// What is done with a line a rule finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Then {
    #[default]
    MoveTo,
    AlsoShowIn,
    Hide,
    ColourOnly,
}

/// How a rule colours the lines it finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Colouring {
    #[default]
    None,
    WholeLine,
    FoundText,
    Band,
}

/// A rule's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Swatch {
    #[default]
    Gold,
    Green,
    Blue,
    Pink,
    Red,
    Orange,
    White,
    Grey,
}

/// A choice's name in Settings and its word in the settings file, for each of the enums above.
macro_rules! words {
    ($t:ty, $( $v:ident => $name:literal, $word:literal ),+ $(,)?) => {
        impl $t {
            /// Every choice, in the order Settings lists them.
            pub const ALL: &'static [Self] = &[$(Self::$v),+];

            /// Its name in Settings.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Self::$v => $name),+ }
            }

            /// Its word in the settings file.
            #[must_use]
            pub const fn word(self) -> &'static str {
                match self { $(Self::$v => $word),+ }
            }

            /// The choice a settings file's word names.
            #[must_use]
            pub fn from_word(word: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|c| c.word() == word.trim())
            }
        }
    };
}

words!(Find,
    Contains => "Contains", "contains",
    StartsWith => "Starts With", "starts-with",
    EndsWith => "Ends With", "ends-with",
    Pattern => "Pattern", "pattern",
);
words!(Then,
    MoveTo => "Move To", "move",
    AlsoShowIn => "Also Show In", "also",
    Hide => "Hide", "hide",
    ColourOnly => "Colour Only", "colour",
);
words!(Colouring,
    None => "No Colour", "none",
    WholeLine => "Whole Line", "line",
    FoundText => "Found Text", "found",
    Band => "Band", "band",
);
words!(Swatch,
    Gold => "Gold", "gold",
    Green => "Green", "green",
    Blue => "Blue", "blue",
    Pink => "Pink", "pink",
    Red => "Red", "red",
    Orange => "Orange", "orange",
    White => "White", "white",
    Grey => "Grey", "grey",
);

impl Swatch {
    /// The colour, as the log draws it.
    #[must_use]
    pub const fn argb(self) -> Argb {
        match self {
            Self::Gold => 0xFFF2_B541,
            Self::Green => 0xFF7C_E07C,
            Self::Blue => 0xFF7C_C4FF,
            Self::Pink => 0xFFFF_8FC8,
            Self::Red => 0xFFFF_6A6A,
            Self::Orange => 0xFFFF_A040,
            Self::White => 0xFFFF_FFFF,
            Self::Grey => 0xFF9A_A4A9,
        }
    }
}

/// One rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// Its number in the settings file, kept while it lives.
    pub id: u32,
    pub on: bool,
    pub find: Find,
    pub text: String,
    /// The channel group it looks in, by its caption (`Combat`, `Tells`, ...); every line for
    /// `None`.
    pub within: Option<String>,
    /// The chat types it looks in, a bit each, when it names single types or a set no group is:
    /// these take the place of [`Self::within`], which then holds the nearest group for a build
    /// that does not read them. `0` for none.
    pub types: u64,
    pub then: Then,
    /// The tab it moves lines to or also shows them in.
    pub tab: Option<u32>,
    pub colouring: Colouring,
    pub swatch: Swatch,
}

impl Rule {
    /// A rule numbered `id`, on, looking for nothing yet.
    #[must_use]
    pub fn new(id: u32) -> Self {
        Self {
            id,
            on: true,
            find: Find::Contains,
            text: String::new(),
            within: None,
            types: 0,
            then: Then::MoveTo,
            tab: None,
            colouring: Colouring::None,
            swatch: Swatch::Gold,
        }
    }

    /// The chat types it looks in, as the words "chat types 6, 7 and 17"; `None` when it looks in
    /// a group or every line.
    #[must_use]
    pub fn types_words(&self) -> Option<String> {
        (self.types != 0).then(|| {
            let list: Vec<String> = (0..64)
                .filter(|t| (self.types >> t) & 1 != 0)
                .map(|t| t.to_string())
                .collect();
            match list.as_slice() {
                [one] => format!("chat type {one}"),
                [init @ .., last] => format!("chat types {} and {last}", init.join(", ")),
                [] => String::new(),
            }
        })
    }

    /// Whether it needs a tab and has none that exists.
    #[must_use]
    pub fn lacks_tab(&self, tabs: &crate::chat_tabs::ChatTabs) -> bool {
        matches!(self.then, Then::MoveTo | Then::AlsoShowIn)
            && self.tab.and_then(|t| tabs.tab(t)).is_none()
    }

    /// The rule in a few words, as the Rules list shows it.
    #[must_use]
    pub fn summary(&self, tabs: &crate::chat_tabs::ChatTabs) -> String {
        let types = self.types_words();
        let within = types
            .as_deref()
            .or(self.within.as_deref())
            .unwrap_or("Any Line");
        let tab = || {
            self.tab
                .and_then(|t| tabs.tab(t))
                .map_or_else(|| "no tab".to_owned(), crate::chat_tabs::Tab::title)
        };
        let then = match self.then {
            Then::MoveTo => format!("move to {}", tab()),
            Then::AlsoShowIn => format!("also show in {}", tab()),
            Then::Hide => "hide".to_owned(),
            Then::ColourOnly => "colour".to_owned(),
        };
        format!(
            "{} '{}' in {within}, then {then}",
            self.find.name(),
            self.text
        )
    }
}

/// The rules, in the order they run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatRules {
    pub rules: Vec<Rule>,
}

impl ChatRules {
    /// The rule numbered `id`.
    #[must_use]
    pub fn rule(&self, id: u32) -> Option<&Rule> {
        self.rules.iter().find(|r| r.id == id)
    }

    /// The rule numbered `id`, to change.
    pub fn rule_mut(&mut self, id: u32) -> Option<&mut Rule> {
        self.rules.iter_mut().find(|r| r.id == id)
    }

    /// A new rule at the end, `rule` with a number of its own: its number.
    pub fn add(&mut self, rule: Rule) -> u32 {
        let id = self.rules.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        self.rules.push(Rule { id, ..rule });
        id
    }

    /// Remove rule `id`.
    pub fn remove(&mut self, id: u32) {
        self.rules.retain(|r| r.id != id);
    }

    /// Move rule `id` one place up (`-1`) or down (`1`).
    pub fn shift(&mut self, id: u32, by: i32) {
        let Some(i) = self.rules.iter().position(|r| r.id == id) else {
            return;
        };
        let j = if by < 0 {
            i.checked_sub(1)
        } else {
            Some(i + 1).filter(|j| *j < self.rules.len())
        };
        if let Some(j) = j {
            self.rules.swap(i, j);
        }
    }

    /// How many rules on move lines to or also show them in tab `tab`.
    #[must_use]
    pub fn feeding(&self, tab: u32) -> usize {
        self.rules
            .iter()
            .filter(|r| {
                r.on && r.tab == Some(tab) && matches!(r.then, Then::MoveTo | Then::AlsoShowIn)
            })
            .count()
    }

    /// Every key and value, as the settings file writes them; the order first, so a settings
    /// change made of these lines replaces the rules as a whole.
    #[must_use]
    pub fn entries(&self) -> Vec<(String, String)> {
        let order: Vec<String> = self.rules.iter().map(|r| r.id.to_string()).collect();
        let mut out = vec![("chat-rule-order".to_owned(), order.join(","))];
        for r in &self.rules {
            let key = |what: &str| format!("chat-rule-{}-{what}", r.id);
            out.push((key("on"), r.on.to_string()));
            out.push((key("find"), r.find.word().to_owned()));
            out.push((key("text"), r.text.clone()));
            out.push((key("in"), r.within.clone().unwrap_or_default()));
            out.push((key("types"), types_list(r.types)));
            out.push((key("then"), r.then.word().to_owned()));
            out.push((key("tab"), r.tab.map(|t| t.to_string()).unwrap_or_default()));
            out.push((key("colour"), r.colouring.word().to_owned()));
            out.push((key("swatch"), r.swatch.word().to_owned()));
        }
        out
    }

    /// Set what the settings file's `key` names to `value`; `false` when the key is not one of
    /// these.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        if key == "chat-rule-order" {
            let ids: Vec<u32> = value
                .split(',')
                .filter_map(|v| v.trim().parse().ok())
                .filter(|id| *id > 0)
                .collect();
            let mut rules: Vec<Rule> = Vec::new();
            for id in ids {
                if !rules.iter().any(|r| r.id == id) {
                    rules.push(self.rule(id).cloned().unwrap_or_else(|| Rule::new(id)));
                }
            }
            self.rules = rules;
            return true;
        }
        let Some(rest) = key.strip_prefix("chat-rule-") else {
            return false;
        };
        let Some((id, what)) = rest.split_once('-') else {
            return false;
        };
        let Some(id) = id.parse::<u32>().ok().filter(|id| *id > 0) else {
            return false;
        };
        if !matches!(
            what,
            "on" | "find" | "text" | "in" | "types" | "then" | "tab" | "colour" | "swatch"
        ) {
            return false;
        }
        if self.rule(id).is_none() {
            self.rules.push(Rule::new(id));
        }
        let Some(r) = self.rule_mut(id) else {
            return false;
        };
        let v = value.trim();
        match what {
            "on" => r.on = crate::options::parse_switch(v),
            "find" => r.find = Find::from_word(v).unwrap_or_default(),
            // A rule's text keeps its spaces: a pattern may need them.
            "text" => r.text = value.chars().take(TEXT_MAX).collect(),
            "in" => r.within = (!v.is_empty()).then(|| v.to_owned()),
            "types" => {
                r.types = v
                    .split(',')
                    .filter_map(|t| t.trim().parse::<u32>().ok())
                    .filter(|t| *t < 64)
                    .fold(0, |m, t| m | 1 << t);
            }
            "then" => r.then = Then::from_word(v).unwrap_or_default(),
            "tab" => r.tab = v.parse().ok(),
            "colour" => r.colouring = Colouring::from_word(v).unwrap_or_default(),
            _ => r.swatch = Swatch::from_word(v).unwrap_or_default(),
        }
        true
    }
}

/// What the rules did with one line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    /// The tab a rule moved it to; it shows there and in [`Self::also`] only.
    pub moved: Option<u32>,
    /// The tabs rules also show it in.
    pub also: Vec<u32>,
    /// A rule hid it: it shows nowhere.
    pub hidden: bool,
    /// The colour of the whole line, a band behind it, and the stretches of found text, each its
    /// first and last-plus-one character in the line's text and its colour.
    pub line: Option<Argb>,
    pub band: Option<Argb>,
    pub found: Vec<(usize, usize, Argb)>,
    /// The first rule that did something with it, and the one that moved or hid it.
    pub by: Option<u32>,
    pub decided: Option<u32>,
}

impl Verdict {
    /// Whether the line shows in tab `tab`, whose channels take it when `channels` holds.
    #[must_use]
    pub fn shows_in(&self, tab: u32, channels: bool) -> bool {
        !self.hidden
            && (self.moved == Some(tab)
                || self.also.contains(&tab)
                || (self.moved.is_none() && channels))
    }
}

/// How a rule's text is matched, made once.
#[derive(Debug, Clone)]
enum Matcher {
    Plain(Find, String),
    Pattern(regex::Regex),
    /// A pattern that is not a pattern: it matches nothing.
    Broken,
}

/// The rules made ready to run.
#[derive(Debug, Clone, Default)]
pub struct Compiled {
    rules: Vec<(Rule, Option<u64>, Matcher)>,
}

/// Whether `pattern` is a pattern a rule may use; why not, in the player's words, when it is
/// not.
#[must_use]
pub fn pattern_problem(pattern: &str) -> Option<String> {
    compile_pattern(pattern)
        .err()
        .map(|_| "This pattern cannot be read: it matches nothing until it is fixed.".to_owned())
}

/// A rule's pattern made a case-blind regular expression of bounded size.
fn compile_pattern(pattern: &str) -> Result<regex::Regex, regex::Error> {
    regex::RegexBuilder::new(pattern)
        .case_insensitive(true)
        .size_limit(1 << 20)
        .dfa_size_limit(1 << 20)
        .build()
}

/// The mask of the channel group captioned `caption`; `None` for one there is not. Magic, which
/// rules saved before the split name, is Magic Effects and Spell Words together.
#[must_use]
pub fn group_mask(caption: &str) -> Option<u64> {
    every_group()
        .into_iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(caption))
        .map(|(_, m)| m)
}

/// Every channel group's caption and mask, as a tab's channels list them.
#[must_use]
pub fn group_captions() -> Vec<(&'static str, u64)> {
    crate::ui::chat::filter_groups(
        pyreal_client_contract::options::sheet::window::FLOATY_1,
        None,
    )
}

/// [`group_captions`] and the Magic group rules saved before the split name.
#[must_use]
pub fn every_group() -> Vec<(&'static str, u64)> {
    let mut groups = group_captions();
    groups.push(crate::ui::chat::MAGIC);
    groups
}

/// A set of chat types as the settings file writes it: numbers with commas between.
#[must_use]
pub fn types_list(mask: u64) -> String {
    let list: Vec<String> = (0..64)
        .filter(|t| (mask >> t) & 1 != 0)
        .map(|t| t.to_string())
        .collect();
    list.join(",")
}

/// The caption of the channel group that holds the most of `types` (the smaller group when two
/// hold as many): what a build that reads groups only is left with. `None` when no group holds
/// any of them.
#[must_use]
pub fn nearest_group(types: u64) -> Option<&'static str> {
    every_group()
        .into_iter()
        .map(|(c, m)| ((m & types).count_ones(), m.count_ones(), c))
        .filter(|(held, _, _)| *held > 0)
        .max_by_key(|(held, size, _)| (*held, std::cmp::Reverse(*size)))
        .map(|(_, _, c)| c)
}

/// The caption of the first channel group that takes chat type `ty`.
#[must_use]
pub fn group_of(ty: u8) -> Option<&'static str> {
    group_captions()
        .into_iter()
        .find(|(_, m)| ty < 64 && (m >> ty) & 1 != 0)
        .map(|(c, _)| c)
}

impl Compiled {
    /// `rules` made ready, leaving out the ones off, the ones looking for nothing and the ones
    /// with no tab to send lines to.
    #[must_use]
    pub fn new(rules: &ChatRules, tabs: &crate::chat_tabs::ChatTabs) -> Self {
        let rules = rules
            .rules
            .iter()
            .filter(|r| r.on && !r.text.is_empty() && !r.lacks_tab(tabs))
            .map(|r| {
                let within = if r.types != 0 {
                    Some(r.types)
                } else {
                    r.within.as_deref().and_then(group_mask)
                };
                let m = match r.find {
                    Find::Pattern => {
                        compile_pattern(&r.text).map_or(Matcher::Broken, Matcher::Pattern)
                    }
                    f => Matcher::Plain(f, r.text.to_lowercase()),
                };
                (r.clone(), within, m)
            })
            .collect();
        Self { rules }
    }

    /// What the rules do with a line of chat type `ty` whose text is `text`.
    #[must_use]
    pub fn judge(&self, ty: u8, text: &str) -> Verdict {
        let mut v = Verdict::default();
        let lower = text.to_lowercase();
        for (rule, within, m) in &self.rules {
            if within.is_some_and(|mask| ty >= 64 || (mask >> ty) & 1 == 0) {
                continue;
            }
            let Some(spans) = find_in(m, text, &lower) else {
                continue;
            };
            v.by.get_or_insert(rule.id);
            let colour = rule.swatch.argb();
            match rule.colouring {
                Colouring::None => {}
                Colouring::WholeLine => {
                    v.line.get_or_insert(colour);
                }
                Colouring::Band => {
                    v.band.get_or_insert(colour);
                }
                Colouring::FoundText => {
                    for (s, e) in spans {
                        if !v.found.iter().any(|(a, b, _)| *a < e && s < *b) {
                            v.found.push((s, e, colour));
                        }
                    }
                }
            }
            match rule.then {
                Then::MoveTo => {
                    v.moved = rule.tab;
                    v.decided = Some(rule.id);
                    break;
                }
                Then::Hide => {
                    v.hidden = true;
                    v.decided = Some(rule.id);
                    break;
                }
                Then::AlsoShowIn => {
                    if let Some(t) = rule.tab.filter(|t| !v.also.contains(t)) {
                        v.also.push(t);
                    }
                }
                Then::ColourOnly => {}
            }
        }
        v.found.sort_by_key(|f| f.0);
        v
    }

    /// What `rules` do with a line of `text` whatever its channel, for the Rules page's Try box.
    #[must_use]
    pub fn tried(rules: &ChatRules, tabs: &crate::chat_tabs::ChatTabs, text: &str) -> Verdict {
        let any = ChatRules {
            rules: rules
                .rules
                .iter()
                .map(|r| Rule {
                    within: None,
                    types: 0,
                    ..r.clone()
                })
                .collect(),
        };
        Self::new(&any, tabs).judge(0, text)
    }

    /// Whether any rule runs.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

/// Where matcher `m` finds its text in `text` (`lower` its lower case): each stretch's first and
/// last-plus-one character; `None` when it is not there.
fn find_in(m: &Matcher, text: &str, lower: &str) -> Option<Vec<(usize, usize)>> {
    let chars = |byte: usize, of: &str| of[..byte].chars().count();
    match m {
        Matcher::Broken => None,
        Matcher::Plain(f, needle) => {
            if needle.is_empty() || lower.chars().count() != text.chars().count() {
                // A line whose lower case changes its length is matched on its own letters.
                let found = match f {
                    Find::StartsWith => lower.starts_with(needle.as_str()),
                    Find::EndsWith => lower.ends_with(needle.as_str()),
                    _ => lower.contains(needle.as_str()),
                };
                return found.then(Vec::new);
            }
            let n = needle.chars().count();
            match f {
                Find::StartsWith => lower.starts_with(needle.as_str()).then(|| vec![(0, n)]),
                Find::EndsWith => lower.ends_with(needle.as_str()).then(|| {
                    let len = text.chars().count();
                    vec![(len - n, len)]
                }),
                _ => {
                    let spans: Vec<(usize, usize)> = lower
                        .match_indices(needle.as_str())
                        .map(|(b, _)| {
                            let s = chars(b, lower);
                            (s, s + n)
                        })
                        .collect();
                    (!spans.is_empty()).then_some(spans)
                }
            }
        }
        Matcher::Pattern(rx) => {
            let spans: Vec<(usize, usize)> = rx
                .find_iter(text)
                .map(|mm| (chars(mm.start(), text), chars(mm.end(), text)))
                .collect();
            (!spans.is_empty()).then_some(spans)
        }
    }
}

/// A rule for lines like `text`, of chat type `ty`: for a player's speech, the speaker and how
/// they spoke (`Borin says, "`); for anything else, the whole line with each run of digits made
/// general, cut to its first 140 characters at a word. Held to the line's channel group.
#[must_use]
pub fn like(ty: u8, text: &str) -> Rule {
    let within = group_of(ty).map(str::to_owned);
    let speech = matches!(ty, 2 | 3 | 4 | 10 | 11 | 12 | 18 | 19 | 27..=32);
    if speech {
        if let Some(at) = text.find(", \"") {
            return Rule {
                find: Find::StartsWith,
                text: text[..at + 3].to_owned(),
                within,
                ..Rule::new(0)
            };
        }
    }
    let mut cut: String = text.chars().take(140).collect();
    let mut whole = cut.chars().count() == text.chars().count();
    if !whole {
        if let Some(space) = cut.rfind(' ') {
            cut.truncate(space);
        }
    }
    let build = |cut: &str, whole: bool| {
        let mut pattern = String::from("^");
        let mut digits = false;
        for c in cut.chars() {
            if c.is_ascii_digit() {
                if !digits {
                    pattern.push_str("\\d+");
                }
                digits = true;
                continue;
            }
            digits = false;
            // A line break is written as one, so the rule stays on its line of the settings file.
            if c.is_control() {
                pattern.push_str(&format!("\\x{{{:X}}}", u32::from(c)));
            } else {
                pattern.push_str(&regex::escape(&c.to_string()));
            }
        }
        if whole {
            pattern.push('$');
        }
        pattern
    };
    // Escapes lengthen it: cut at a word until it fits what the settings file keeps.
    let mut pattern = build(&cut, whole);
    while pattern.chars().count() > TEXT_MAX {
        let end = cut.trim_end().rfind(' ').unwrap_or(0);
        let end = if end == 0 {
            cut.char_indices()
                .nth(cut.chars().count() / 2)
                .map_or(0, |(i, _)| i)
        } else {
            end
        };
        cut.truncate(end);
        whole = false;
        pattern = build(&cut, whole);
    }
    Rule {
        find: Find::Pattern,
        text: pattern,
        within,
        ..Rule::new(0)
    }
}

/// The ready-made rules Settings offers, each an ordinary rule once added: its name, and the
/// rule.
#[must_use]
pub fn common() -> Vec<(&'static str, Rule)> {
    let rule = |find, text: &str, within: &str| Rule {
        find,
        text: text.to_owned(),
        within: Some(within.to_owned()),
        then: Then::Hide,
        ..Rule::new(0)
    };
    vec![
        (
            "Your Spell Words",
            rule(Find::StartsWith, "You say, \"", "Spell Words"),
        ),
        (
            "Others' Spell Words",
            rule(Find::Contains, " says, \"", "Spell Words"),
        ),
        (
            "Components Used",
            rule(
                Find::StartsWith,
                "The spell consumed the following components",
                "Magic Effects",
            ),
        ),
        (
            "You Evaded",
            rule(Find::StartsWith, "You evaded ", "Combat"),
        ),
        (
            "Evaded Your Attack",
            rule(Find::EndsWith, " evaded your attack.", "Combat"),
        ),
        (
            "You're Too Busy",
            rule(Find::Pattern, "^You're too busy!$", "Errors"),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_tabs::ChatTabs;

    fn rule(find: Find, text: &str, then: Then, tab: Option<u32>) -> Rule {
        Rule {
            find,
            text: text.to_owned(),
            then,
            tab,
            ..Rule::new(0)
        }
    }

    #[test]
    fn the_first_rule_that_moves_or_hides_decides_and_also_show_adds_up() {
        let tabs = ChatTabs::default();
        let mut rules = ChatRules::default();
        rules.add(rule(Find::Contains, "scarab", Then::AlsoShowIn, Some(3)));
        rules.add(rule(Find::StartsWith, "you find", Then::MoveTo, Some(2)));
        rules.add(rule(Find::Contains, "scarab", Then::Hide, None));
        let c = Compiled::new(&rules, &tabs);
        let v = c.judge(0, "You find 3 Pyreal Scarabs.");
        assert_eq!(v.moved, Some(2));
        assert_eq!(v.also, [3]);
        assert!(!v.hidden, "the move came first");
        assert!(v.shows_in(2, false) && v.shows_in(3, false) && !v.shows_in(1, true));
        let v = c.judge(0, "A scarab scuttles past.");
        assert!(v.hidden && !v.shows_in(3, true));
        let v = c.judge(0, "Nothing here.");
        assert_eq!(v, Verdict::default());
        assert!(v.shows_in(1, true) && !v.shows_in(1, false));
    }

    #[test]
    fn a_tried_line_names_the_rule_that_moved_it_and_finds_rules_held_to_types() {
        let tabs = ChatTabs::default();
        let mut rules = ChatRules::default();
        let also = rules.add(rule(Find::Contains, "scarab", Then::AlsoShowIn, Some(3)));
        let mover = rules.add(rule(Find::StartsWith, "you find", Then::MoveTo, Some(2)));
        let v = Compiled::tried(&rules, &tabs, "You find 3 Pyreal Scarabs.");
        assert_eq!((v.by, v.decided), (Some(also), Some(mover)));
        let mut rules = ChatRules::default();
        let hider = rules.add(Rule {
            types: 1 << 17,
            ..rule(Find::Contains, "fizzle", Then::Hide, None)
        });
        let v = Compiled::tried(&rules, &tabs, "Your spell fizzled.");
        assert!(v.hidden);
        assert_eq!(v.decided, Some(hider));
    }

    #[test]
    fn a_rule_held_to_a_channel_passes_other_channels_by() {
        let tabs = ChatTabs::default();
        let mut rules = ChatRules::default();
        rules.add(Rule {
            within: Some("Magic".into()),
            ..rule(Find::StartsWith, "You say, \"", Then::Hide, None)
        });
        let c = Compiled::new(&rules, &tabs);
        assert!(c.judge(17, "You say, \"Zojak Equin\"").hidden);
        assert!(!c.judge(2, "You say, \"anyone selling keys?\"").hidden);
    }

    #[test]
    fn plain_text_is_any_case_and_a_pattern_finds_its_stretches_for_colour() {
        let tabs = ChatTabs::default();
        let mut rules = ChatRules::default();
        rules.add(Rule {
            colouring: Colouring::FoundText,
            swatch: Swatch::Green,
            ..rule(Find::Contains, "KEY", Then::ColourOnly, None)
        });
        rules.add(Rule {
            colouring: Colouring::WholeLine,
            ..rule(Find::Pattern, r"^\w+ tells you", Then::ColourOnly, None)
        });
        let c = Compiled::new(&rules, &tabs);
        let v = c.judge(3, "Alba tells you, \"Mana Forge Key and a key\"");
        assert_eq!(
            v.found,
            [
                (28, 31, Swatch::Green.argb()),
                (38, 41, Swatch::Green.argb())
            ]
        );
        assert_eq!(v.line, Some(Swatch::Gold.argb()));
        assert!(v.moved.is_none() && !v.hidden);
    }

    #[test]
    fn a_rule_off_empty_unreadable_or_without_its_tab_does_nothing() {
        let mut tabs = ChatTabs::default();
        let mut rules = ChatRules::default();
        rules.add(Rule {
            on: false,
            ..rule(Find::Contains, "a", Then::Hide, None)
        });
        rules.add(rule(Find::Contains, "", Then::Hide, None));
        rules.add(rule(Find::Pattern, "(unclosed", Then::Hide, None));
        rules.add(rule(Find::Contains, "a", Then::MoveTo, Some(4)));
        assert!(tabs.remove(4));
        let c = Compiled::new(&rules, &tabs);
        assert_eq!(c.judge(2, "a line"), Verdict::default());
        assert!(rules.rules[3].lacks_tab(&tabs));
        assert!(pattern_problem("(unclosed").is_some());
        assert!(pattern_problem(r"^\d+ things$").is_none());
    }

    #[test]
    fn rules_read_back_from_their_settings_and_move_up_and_down() {
        let mut rules = ChatRules::default();
        let a = rules.add(Rule {
            within: Some("Combat".into()),
            colouring: Colouring::Band,
            swatch: Swatch::Red,
            ..rule(Find::Pattern, r"^You evaded \w+ ", Then::Hide, None)
        });
        let b = rules.add(rule(
            Find::EndsWith,
            " evaded your attack.",
            Then::MoveTo,
            Some(2),
        ));
        rules.shift(b, -1);
        assert_eq!(rules.rules[0].id, b);
        let mut back = ChatRules::default();
        for (k, v) in rules.entries() {
            assert!(back.set(&k, &v), "{k}");
        }
        assert_eq!(back, rules);
        rules.remove(a);
        let mut back = ChatRules {
            rules: vec![Rule::new(9)],
        };
        for (k, v) in rules.entries() {
            back.set(&k, &v);
        }
        assert_eq!(back, rules, "the order replaces the rules as a whole");
        assert!(!back.set("chat-tab-1", "Main"));
        assert_eq!(back.feeding(2), 1);
    }

    #[test]
    fn a_rule_for_lines_like_one_keeps_the_speaker_or_makes_numbers_general() {
        let r = like(2, "Borin says, \"Anyone heading to the Shoushi drudges?\"");
        assert_eq!(
            (r.find, r.text.as_str()),
            (Find::StartsWith, "Borin says, \"")
        );
        assert_eq!(r.within.as_deref(), Some("Area Speech"));
        let r = like(
            0,
            "You obtain 12 granite (workmanship 7.00) using your knowledge of Salvaging.",
        );
        assert_eq!(r.find, Find::Pattern);
        assert_eq!(
            r.text,
            r"^You obtain \d+ granite \(workmanship \d+\.\d+\) using your knowledge of Salvaging\.$"
        );
        let c = Compiled::new(
            &ChatRules {
                rules: vec![Rule {
                    then: Then::Hide,
                    within: None,
                    ..r
                }],
            },
            &ChatTabs::default(),
        );
        assert!(
            c.judge(
                0,
                "You obtain 30 granite (workmanship 9.50) using your knowledge of Salvaging."
            )
            .hidden
        );
        let long = format!("{} end", "word ".repeat(40));
        let r = like(0, &long);
        assert!(!r.text.ends_with('$') && r.text.len() < 150);
        // A line of two paragraphs keeps its break as an escape, and still finds the line.
        let r = like(0, "The portal opens.\nYou step through.");
        assert!(!r.text.contains('\n'), "{}", r.text);
        let c = Compiled::new(
            &ChatRules {
                rules: vec![Rule {
                    then: Then::Hide,
                    within: None,
                    ..r
                }],
            },
            &ChatTabs::default(),
        );
        assert!(c.judge(0, "The portal opens.\nYou step through.").hidden);
        // Punctuation and numbers that escape longer still fit what the file keeps.
        for dense in ["1.".repeat(70), "a.b. ".repeat(28)] {
            let r = like(0, &dense);
            assert!(r.text.chars().count() <= TEXT_MAX, "{}", r.text.len());
            assert!(compile_pattern(&r.text).is_ok());
        }
    }

    #[test]
    fn the_common_rules_hide_what_they_name_and_leave_a_player_saying_the_same_words() {
        let tabs = ChatTabs::default();
        let rules = ChatRules {
            rules: common()
                .into_iter()
                .enumerate()
                .map(|(i, (_, r))| Rule {
                    id: u32::try_from(i).unwrap() + 1,
                    ..r
                })
                .collect(),
        };
        let c = Compiled::new(&rules, &tabs);
        for (ty, line) in [
            (17, "You say, \"Malar Zhavik\""),
            (17, "Drudge Sorcerer says, \"Zojak Equin\""),
            (
                7,
                "The spell consumed the following components: Prismatic Taper",
            ),
            (21, "You evaded Tusker Guard!"),
            (22, "Drudge Slinker evaded your attack."),
            (26, "You're too busy!"),
        ] {
            assert!(c.judge(ty, line).hidden, "{line}");
        }
        for (ty, line) in [
            (2, "You say, \"anyone selling keys?\""),
            (3, "Bob tells you, \"You evaded my question\""),
            (2, "Bob says, \"it evaded your attack.\""),
        ] {
            assert!(!c.judge(ty, line).hidden, "{line}");
        }
    }
}

#[cfg(test)]
mod types_tests {
    use super::*;

    #[test]
    fn a_rule_over_single_chat_types_keeps_them_and_a_group_for_an_older_build() {
        let rule = Rule {
            id: 1,
            text: "x".into(),
            then: Then::Hide,
            within: nearest_group(1 << 17 | 1 << 7 | 1 << 6).map(str::to_owned),
            types: 1 << 17 | 1 << 7 | 1 << 6,
            ..Rule::new(0)
        };
        assert_eq!(rule.within.as_deref(), Some("Magic"));
        assert_eq!(
            rule.types_words().as_deref(),
            Some("chat types 6, 7 and 17")
        );
        let mut rules = ChatRules {
            rules: vec![rule.clone()],
        };
        let entries = rules.entries();
        assert!(entries.contains(&("chat-rule-1-types".to_owned(), "6,7,17".to_owned())));
        let mut back = ChatRules::default();
        for (k, v) in &entries {
            assert!(back.set(k, v));
        }
        assert_eq!(back, rules);
        // It judges by the types, not the group's.
        let tabs = crate::chat_tabs::ChatTabs::default();
        let c = Compiled::new(&back, &tabs);
        assert!(c.judge(6, "x").hidden);
        assert!(c.judge(17, "x").hidden);
        assert!(!c.judge(21, "x").hidden);
        // Choosing a group in Settings takes the types away.
        rules.rules[0].types = 0;
        assert!(!Compiled::new(&rules, &tabs).judge(6, "x").hidden);
        assert!(Compiled::new(&rules, &tabs).judge(7, "x").hidden);
    }

    #[test]
    fn a_file_with_no_types_key_reads_as_before() {
        let mut rules = ChatRules::default();
        for (k, v) in [
            ("chat-rule-order", "1"),
            ("chat-rule-1-text", "a"),
            ("chat-rule-1-in", "Combat"),
        ] {
            assert!(rules.set(k, v));
        }
        assert_eq!(rules.rules[0].types, 0);
        assert_eq!(nearest_group(1 << 6 | 1 << 21 | 1 << 7), Some("Combat"));
        assert_eq!(nearest_group(1 << 60), None);
    }
}
