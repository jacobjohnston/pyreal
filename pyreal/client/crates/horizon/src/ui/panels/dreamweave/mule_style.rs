//! How the mule fights, as `/mule role` and `/mule element` tell it: what its look offers and what
//! is chosen. DreamWeave keeps a choice for each look, and it holds from the next summon.

use regex::Regex;
use std::sync::LazyLock;

/// The choice in `/mule status`, on a line of its own or after another's words.
static CHOSEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^| )Role: ([^.]+)\. Element: ([^.]+)\.?$").expect("a valid pattern")
});

/// What goes back to the creature's own style.
pub const AUTOMATIC: &str = "Automatic";

/// Which of the two is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Role,
    Element,
}

impl Kind {
    pub const BOTH: [Self; 2] = [Self::Role, Self::Element];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Role => "Role",
            Self::Element => "Element",
        }
    }

    const fn word(self) -> &'static str {
        match self {
            Self::Role => "role",
            Self::Element => "element",
        }
    }
}

/// What a look offers of one kind, and what is chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choice {
    /// As DreamWeave names them: "melee hybrid", "fire".
    pub options: Vec<String>,
    /// "automatic (melee hybrid)", "fire"; empty when the line gave none.
    pub now: String,
    /// Which elements are the weapon's and which the spells', as said.
    pub note: Vec<String>,
}

impl Choice {
    /// The list's rows: automatic, then what the look offers.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        std::iter::once(AUTOMATIC.to_owned())
            .chain(self.options.iter().map(|o| titled(o)))
            .collect()
    }

    /// The row chosen now.
    #[must_use]
    pub fn at(&self) -> usize {
        if self.now.is_empty() || self.now.starts_with("automatic") {
            return 0;
        }
        let word = typed(&self.now);
        self.options
            .iter()
            .position(|o| typed(o) == word)
            .map_or(0, |i| i + 1)
    }

    /// What the closed box says: "Automatic (Melee Hybrid)".
    #[must_use]
    pub fn shown(&self) -> String {
        match (self.now.is_empty(), self.options.as_slice()) {
            (false, _) => titled(&self.now),
            (true, [only]) => titled(only),
            _ => AUTOMATIC.to_owned(),
        }
    }
}

/// The word DreamWeave takes for `name`: the last of "melee hybrid".
fn typed(name: &str) -> &str {
    name.split(' ').next_back().unwrap_or(name)
}

/// `words` with a capital on each.
fn titled(words: &str) -> String {
    let mut start = true;
    words
        .chars()
        .map(|c| {
            let up = start && c.is_alphabetic();
            start = !c.is_alphanumeric();
            if up {
                c.to_ascii_uppercase()
            } else {
                c
            }
        })
        .collect()
}

/// What DreamWeave last told of the mule's role and element.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Style {
    /// The look both were asked for, until a choice is made.
    asked: Option<String>,
    role: Option<Choice>,
    element: Option<Choice>,
    /// The choice whose list is open, and its first row shown.
    pub open: Option<Kind>,
    pub top: usize,
}

impl Style {
    #[must_use]
    pub const fn get(&self, kind: Kind) -> Option<&Choice> {
        match kind {
            Kind::Role => self.role.as_ref(),
            Kind::Element => self.element.as_ref(),
        }
    }

    /// Whether both are to be asked for the look `form`; they are then held to be asked.
    pub fn ask(&mut self, form: &str) -> bool {
        if self.asked.as_deref() == Some(form) {
            return false;
        }
        // Another look's are not this one's.
        if self.asked.is_some() {
            self.role = None;
            self.element = None;
        }
        self.asked = Some(form.to_owned());
        true
    }

    /// Both are asked for again the next time they show.
    pub fn again(&mut self) {
        self.asked = None;
    }

    /// The command that chooses row `at` of `kind`'s list, which shows as chosen until it is read.
    pub fn choose(&mut self, kind: Kind, at: usize) -> Option<String> {
        let choice = match kind {
            Kind::Role => self.role.as_mut(),
            Kind::Element => self.element.as_mut(),
        }?;
        let (now, word) = match at.checked_sub(1) {
            None => ("automatic".to_owned(), "auto".to_owned()),
            Some(i) => {
                let name = choice.options.get(i)?;
                (name.clone(), typed(name).to_owned())
            }
        };
        choice.now = now;
        Some(format!("/mule {} {word}", kind.word()))
    }

    /// A list DreamWeave sent; whether `text` was one.
    pub fn hear(&mut self, text: &str) -> bool {
        let Some((kind, choice)) = list(text) else {
            return false;
        };
        match kind {
            Kind::Role => self.role = Some(choice),
            Kind::Element => self.element = Some(choice),
        }
        true
    }
}

/// Whether the command `text` chooses a role or an element.
#[must_use]
pub fn chooses(text: &str) -> bool {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    matches!(words.as_slice(), [_, kind, _, ..] if kind == "role" || kind == "element")
}

/// What `/mule role` or `/mule element` answers: "Your Tusker mule can be: mage, melee fighter.
/// Now: automatic (mage)." and "Your Tusker mule can use, weapon: cold. Spells: cold, fire."
#[must_use]
pub fn list(text: &str) -> Option<(Kind, Choice)> {
    let (_, rest) = text.strip_prefix("Your ")?.split_once(" mule can ")?;
    let (rest, now) = match rest.split_once(" Now: ") {
        Some((rest, now)) => (rest, now.trim_end_matches('.').to_owned()),
        None => (rest, String::new()),
    };
    let rest = rest.trim_end_matches('.');
    if let Some(roles) = rest.strip_prefix("be: ") {
        let options = roles.split(", ").map(str::to_owned).collect();
        let note = Vec::new();
        return Some((Kind::Role, Choice { options, now, note }));
    }
    let only = rest.strip_prefix("only be a");
    if let Some(role) = only.and_then(|r| r.trim_start_matches('n').strip_prefix(' ')) {
        let options = vec![role.split('.').next().unwrap_or(role).to_owned()];
        let note = Vec::new();
        return Some((Kind::Role, Choice { options, now, note }));
    }
    let of = rest
        .strip_prefix("use")
        .or_else(|| rest.strip_prefix("only use"))?;
    let of = of.trim_start_matches([',', ':', ' ']);
    let mut choice = Choice {
        now,
        ..Choice::default()
    };
    for part in of.split(". ") {
        let words = part.split_once(": ").map_or(part, |(_, words)| words);
        for word in words.split(", ").map(str::trim) {
            let plain = !word.is_empty() && word.chars().all(char::is_alphabetic);
            if plain && !choice.options.iter().any(|o| o == word) {
                choice.options.push(word.to_owned());
            }
        }
        if part.contains(": ") {
            let mut said = part.to_owned();
            if let Some(first) = said.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            choice.note.push(format!("{said}."));
        }
    }
    (!choice.options.is_empty()).then_some((Kind::Element, choice))
}

/// `text` without the choice `/mule status` ends with, and the role and element in it.
#[must_use]
pub fn chosen(text: &str) -> (&str, Option<(String, String)>) {
    if !text.starts_with("Role: ") && !text.starts_with("Your ") {
        return (text, None);
    }
    match CHOSEN.captures(text) {
        Some(c) => {
            let at = c.get(0).map_or(text.len(), |m| m.start());
            (&text[..at], Some((c[1].to_owned(), c[2].to_owned())))
        }
        None => (text, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROLES: &str = "Your Augmented Tumerok mule can be: mage, melee hybrid, melee fighter. Now: automatic (melee hybrid).";
    const ELEMENTS: &str = "Your Augmented Tumerok mule can use, weapon: slashing, fire. Spells: fire, acid. Now: automatic.";

    #[test]
    fn a_look_s_roles_and_elements_are_read_and_chosen() {
        let mut s = Style::default();
        assert!(s.ask("Augmented Tumerok") && !s.ask("Augmented Tumerok"));
        assert!(s.hear(ROLES) && s.hear(ELEMENTS));
        let role = s.get(Kind::Role).expect("the roles");
        assert_eq!(
            role.names(),
            ["Automatic", "Mage", "Melee Hybrid", "Melee Fighter"]
        );
        assert_eq!(
            (role.at(), role.shown()),
            (0, "Automatic (Melee Hybrid)".into())
        );
        let element = s.get(Kind::Element).expect("the elements");
        assert_eq!(element.names(), ["Automatic", "Slashing", "Fire", "Acid"]);
        assert_eq!(
            element.note,
            ["Weapon: slashing, fire.", "Spells: fire, acid."]
        );
        assert_eq!(
            s.choose(Kind::Role, 2).as_deref(),
            Some("/mule role hybrid")
        );
        assert_eq!(s.get(Kind::Role).map(Choice::at), Some(2));
        assert_eq!(
            s.choose(Kind::Element, 2).as_deref(),
            Some("/mule element fire")
        );
        assert_eq!(s.choose(Kind::Role, 0).as_deref(), Some("/mule role auto"));
        assert_eq!(s.choose(Kind::Role, 9), None);
        // Another look's choices are asked for anew.
        assert!(s.ask("Tusker Guard") && s.get(Kind::Role).is_none());
    }

    #[test]
    fn a_look_with_one_role_and_the_answers_that_are_no_list_are_told_apart() {
        let (kind, only) = list("Your Thief mule can only be a missile fighter.").expect("a role");
        assert_eq!((kind, only.shown()), (Kind::Role, "Missile Fighter".into()));
        for other in [
            "Your Thief mule cannot use fire. It can use: cold.",
            "Your Thief mule will be a mage from its next summon.",
            "Your Thief mule is level 27.",
            "Your mule is still recovering. Try again in 40 seconds.",
        ] {
            assert_eq!(list(other), None, "{other}");
        }
        assert!(chooses("/mule role mage") && chooses("/mule ELEMENT auto"));
        assert!(!chooses("/mule role") && !chooses("/mule grant Ardent withdraw"));
    }

    #[test]
    fn the_status_s_choice_is_read_wherever_it_stands() {
        let both = Some(("mage".to_owned(), "fire".to_owned()));
        assert_eq!(chosen("Role: mage. Element: fire."), ("", both.clone()));
        assert_eq!(
            chosen("Your Thief mule is level 27. Role: mage. Element: fire."),
            ("Your Thief mule is level 27.", both)
        );
        assert_eq!(chosen("Roles: mage. Elements: cold, fire.").1, None);
    }
}
