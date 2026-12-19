//! The Classic look's Meta Rule window without drawing, RynthCore's `MetaRuleDraft`. It is the rule
//! being written, made from a rule of the meta or new, and turned back into the rule Apply sends.
//!
//! The window has one condition and one action, each picked from a list with its value typed under
//! it. A rule whose condition is an All, Any or Not, or whose action is a Do All, keeps its parts
//! as they are. This window shows them and the Meta panel edits them. Switching a plain condition
//! to an All, Any or Not makes the old one its first part, as the Meta panel's "+ Add" does, and
//! switching back drops the parts.
//!
//! A condition's counts and distances are numbers with - and + buttons, N and a second N. RynthAi
//! keeps them in the condition's value, such as "count,distance" or "name,count", so the number
//! boxes edit those parts of it and the text box the rest. A value that doesn't read that way stays
//! one typed value.

use super::dto::MetaRuleDto;
use super::editing::{MetaRuleEdit, MetaStateName};
use super::net_len;

/// Where a condition keeps its numbers in its value. The value has `parts` comma-separated parts,
/// with the text part, N's part and the second N's part, and their labels. A text part is the first, so a
/// comma in it, as in a regex, is read from the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ConditionNumbers {
    pub(crate) parts: usize,
    pub(crate) text_part: Option<usize>,
    pub(crate) text_label: &'static str,
    pub(crate) n_part: usize,
    pub(crate) n_label: &'static str,
    pub(crate) n2_part: Option<usize>,
    pub(crate) n2_label: &'static str,
    /// The number may have decimals.
    pub(crate) decimal: bool,
}

impl ConditionNumbers {
    const fn new(
        parts: usize,
        text: Option<(usize, &'static str)>,
        n: (usize, &'static str),
        n2: Option<(usize, &'static str)>,
    ) -> Self {
        let (text_part, text_label) = match text {
            Some((p, l)) => (Some(p), l),
            None => (None, ""),
        };
        let (n2_part, n2_label) = match n2 {
            Some((p, l)) => (Some(p), l),
            None => (None, ""),
        };
        Self {
            parts,
            text_part,
            text_label,
            n_part: n.0,
            n_label: n.1,
            n2_part,
            n2_label,
            decimal: false,
        }
    }

    const fn one(label: &'static str) -> Self {
        Self::new(1, None, (0, label), None)
    }

    /// The numbers of a RynthAi condition, or none when it has none.
    #[must_use]
    pub(crate) fn for_condition(condition: i32) -> Option<Self> {
        Some(match condition {
            5 => Self::one("Slots"),
            6 | 21 => Self::one("Seconds"),
            10 | 11 => Self::new(2, Some((0, "Item name")), (1, "Count"), None),
            12 => Self::new(
                3,
                Some((0, "Monster name (regex)")),
                (2, "Count"),
                Some((1, "Distance")),
            ),
            13 => Self::new(2, None, (0, "Count"), Some((1, "Distance"))),
            15 | 25 => Self::one("Distance"),
            22 | 23 => Self::new(2, Some((0, "Spell id")), (1, "Seconds"), None),
            24 => Self::one("Burden %"),
            29 => Self::one("Health"),
            30 => Self::one("Health %"),
            31 => Self::one("Mana"),
            32 => Self::one("Mana %"),
            33 => Self::one("Stamina"),
            34 => Self::one("Vitae %"),
            MetaRuleEdit::NO_KILLS_WITHIN_MINUTES => Self {
                decimal: true,
                ..Self::one("Minutes")
            },
            _ => return None,
        })
    }

    #[must_use]
    pub(crate) fn has_text(&self) -> bool {
        self.text_part.is_some()
    }

    #[must_use]
    pub(crate) fn has_n2(&self) -> bool {
        self.n2_part.is_some()
    }

    /// The value's parts, or none when it doesn't read as this condition's numbers.
    #[must_use]
    pub(crate) fn try_split(&self, value: &str) -> Option<Vec<String>> {
        let v = value.trim();
        if v.is_empty() {
            return Some(vec![String::new(); self.parts]);
        }
        let cut: Vec<&str> = if self.has_text() {
            // The text first, and the numbers after its last commas.
            let mut cut = vec![""; self.parts];
            let mut rest = v;
            for i in (1..self.parts).rev() {
                let comma = rest.rfind(',')?;
                cut[i] = &rest[comma + 1..];
                rest = &rest[..comma];
            }
            cut[0] = rest;
            cut
        } else {
            let cut: Vec<&str> = v.split(',').collect();
            if cut.len() != self.parts {
                return None;
            }
            cut
        };
        let mut parts = Vec::with_capacity(self.parts);
        for (i, part) in cut.iter().enumerate() {
            let part = part.trim();
            if Some(i) != self.text_part && !part.is_empty() && Self::try_number(part).is_none() {
                return None;
            }
            parts.push(part.to_owned());
        }
        Some(parts)
    }

    /// The value from its parts, or nothing at all when every part is empty.
    #[must_use]
    pub(crate) fn join(&self, parts: &[String]) -> String {
        if parts.iter().all(|p| p.trim().is_empty()) {
            return String::new();
        }
        parts.iter().map(|p| p.trim()).collect::<Vec<_>>().join(",")
    }

    /// The text as a finite number, read as .NET's invariant culture reads a float.
    #[must_use]
    pub(crate) fn try_number(text: &str) -> Option<f64> {
        text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
    }

    /// The text one step down or up, never under 0. Whole numbers stay whole.
    #[must_use]
    pub(crate) fn step(&self, text: &str, delta: i32) -> String {
        let v = (Self::try_number(text).unwrap_or(0.0) + f64::from(delta)).max(0.0);
        if self.decimal {
            // .NET's "0.##", at most two decimals and no trailing zeros.
            let s = format!("{v:.2}");
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            // .NET's Math.Round rounds a half to the even number.
            format!("{}", v.round_ties_even())
        }
    }
}

/// The rule being written in the Meta Rule window.
#[derive(Debug, Clone)]
pub(crate) struct MetaRuleDraft {
    /// A copy of the rule this draft edits, or none for a new rule.
    original: Option<MetaRuleDto>,
    /// Where the original was in the meta's rules when the draft was made, or none for a new one.
    pub(crate) index: Option<usize>,
    pub(crate) state: String,
    condition: i32,
    pub(crate) condition_data: String,
    action: i32,
    pub(crate) action_data: String,
    pub(crate) children: Vec<MetaRuleDto>,
    pub(crate) action_children: Vec<MetaRuleDto>,
}

impl MetaRuleDraft {
    pub(crate) const ALWAYS: i32 = 1;

    fn make(original: Option<MetaRuleDto>, index: Option<usize>, from: &MetaRuleDto) -> Self {
        Self {
            original,
            index,
            state: from.state.clone(),
            condition: from.condition,
            condition_data: from.condition_data.clone(),
            action: from.action,
            action_data: from.action_data.clone(),
            children: from.children.clone(),
            action_children: from.action_children.clone(),
        }
    }

    /// A draft of the rule at `index`.
    #[must_use]
    pub(crate) fn of(rule: &MetaRuleDto, index: usize) -> Self {
        Self::make(Some(rule.clone()), Some(index), rule)
    }

    /// A new rule in the state, Always with no action. It does nothing until an action is picked.
    #[must_use]
    pub(crate) fn new(state: &str) -> Self {
        let from = MetaRuleDto {
            state: if state.trim().is_empty() {
                "Default".to_owned()
            } else {
                state.to_owned()
            },
            condition: Self::ALWAYS,
            action: MetaRuleEdit::NO_ACTION,
            ..MetaRuleDto::default()
        };
        Self::make(None, None, &from)
    }

    /// The rule this draft edits, as it was.
    #[must_use]
    pub(crate) fn original(&self) -> Option<&MetaRuleDto> {
        self.original.as_ref()
    }

    #[must_use]
    pub(crate) fn condition(&self) -> i32 {
        self.condition
    }

    #[must_use]
    pub(crate) fn action(&self) -> i32 {
        self.action
    }

    #[must_use]
    pub(crate) fn is_new(&self) -> bool {
        self.original.is_none()
    }

    #[must_use]
    pub(crate) fn is_composite(condition: i32) -> bool {
        matches!(
            condition,
            MetaRuleEdit::ALL | MetaRuleEdit::ANY | MetaRuleEdit::NOT
        )
    }

    #[must_use]
    pub(crate) fn condition_composite(&self) -> bool {
        Self::is_composite(self.condition)
    }

    #[must_use]
    pub(crate) fn action_composite(&self) -> bool {
        self.action == MetaRuleEdit::DO_ALL
    }

    /// This condition's numbers, or none when it has none or its value doesn't read as them.
    #[must_use]
    pub(crate) fn numbers(&self) -> Option<ConditionNumbers> {
        if self.condition_composite() {
            return None;
        }
        ConditionNumbers::for_condition(self.condition)
            .filter(|n| n.try_split(&self.condition_data).is_some())
    }

    /// What the condition's text box shows, the text part when it has numbers and else the whole value.
    #[must_use]
    pub(crate) fn condition_text(&self) -> String {
        let Some(n) = self.numbers() else {
            return self.condition_data.clone();
        };
        match (n.text_part, n.try_split(&self.condition_data)) {
            (Some(tp), Some(parts)) => parts[tp].clone(),
            _ => String::new(),
        }
    }

    /// Sets what the condition's text box holds.
    pub(crate) fn set_condition_text(&mut self, value: &str) {
        let Some(n) = self.numbers() else {
            self.condition_data = value.to_owned();
            return;
        };
        let Some(tp) = n.text_part else {
            return;
        };
        if let Some(mut parts) = n.try_split(&self.condition_data) {
            // The first part, where a comma is fine because the numbers are read from the right.
            parts[tp] = value.to_owned();
            self.condition_data = n.join(&parts);
        }
    }

    /// N, or the second N when `second`, as typed, or empty when the condition has none.
    #[must_use]
    pub(crate) fn number_text(&self, second: bool) -> String {
        let Some(n) = self.numbers() else {
            return String::new();
        };
        let at = if second { n.n2_part } else { Some(n.n_part) };
        match (at, n.try_split(&self.condition_data)) {
            (Some(at), Some(parts)) => parts[at].clone(),
            _ => String::new(),
        }
    }

    /// Sets N, or the second N when `second`, from what was typed. A number or nothing is taken, and anything
    /// else is left out.
    pub(crate) fn set_number(&mut self, second: bool, text: &str) {
        let Some(n) = self.numbers() else {
            return;
        };
        let Some(at) = (if second { n.n2_part } else { Some(n.n_part) }) else {
            return;
        };
        let t = text.trim();
        if !t.is_empty() && ConditionNumbers::try_number(t).is_none() {
            return;
        }
        let Some(mut parts) = n.try_split(&self.condition_data) else {
            return;
        };
        if parts[at] == t {
            return;
        }
        parts[at] = t.to_owned();
        self.condition_data = n.join(&parts);
    }

    /// N, or the second N when `second`, one step down with -1 or up with +1.
    pub(crate) fn step_number(&mut self, second: bool, delta: i32) {
        let Some(n) = self.numbers() else {
            return;
        };
        let Some(at) = (if second { n.n2_part } else { Some(n.n_part) }) else {
            return;
        };
        let Some(mut parts) = n.try_split(&self.condition_data) else {
            return;
        };
        parts[at] = n.step(&parts[at], delta);
        self.condition_data = n.join(&parts);
    }

    /// Picks the condition. From plain to an All, Any or Not, the old condition becomes the first
    /// part. Between All and Any the parts stay, and to a Not several parts go under one All. Back
    /// to plain, the parts go.
    pub(crate) fn set_condition(&mut self, kind: i32) {
        if kind == self.condition {
            return;
        }
        let was_composite = self.condition_composite();
        if Self::is_composite(kind) {
            if !was_composite {
                self.children.clear();
                self.children.push(MetaRuleDto {
                    state: self.state.clone(),
                    condition: self.condition,
                    condition_data: self.condition_data.trim().to_owned(),
                    ..MetaRuleDto::default()
                });
                self.condition_data.clear();
            } else if kind == MetaRuleEdit::NOT && self.children.len() > 1 {
                let mut all = MetaRuleDto {
                    state: self.state.clone(),
                    condition: MetaRuleEdit::ALL,
                    ..MetaRuleDto::default()
                };
                all.children.append(&mut self.children);
                self.children.push(all);
            }
        } else if was_composite {
            self.children.clear();
            self.condition_data.clear();
        } else {
            // Plain to plain, where the text and both Ns carry over as MossTank keeps them.
            let from = self.numbers();
            let text = self.condition_text();
            let n_text = self.number_text(false);
            let n2_text = self.number_text(true);
            self.condition = kind;
            if let Some(to) = ConditionNumbers::for_condition(kind) {
                let mut parts = vec![String::new(); to.parts];
                if let Some(tp) = to.text_part {
                    parts[tp] = text.trim().to_owned();
                }
                if from.is_some() {
                    parts[to.n_part] = n_text;
                    if let Some(n2) = to.n2_part {
                        parts[n2] = n2_text;
                    }
                }
                self.condition_data = to.join(&parts);
            } else if from.is_some() {
                self.condition_data = text;
            }
            if !MetaRuleEdit::condition_takes_data(kind) {
                self.condition_data.clear();
            }
            return;
        }
        self.condition = kind;
    }

    /// Picks the action. From plain to a Do All, the old action becomes the first step. Back to
    /// plain, the steps go.
    pub(crate) fn set_action(&mut self, kind: i32) {
        if kind == self.action {
            return;
        }
        if kind == MetaRuleEdit::DO_ALL {
            self.action_children.clear();
            self.action_children.push(MetaRuleDto {
                state: self.state.clone(),
                action: self.action,
                action_data: self.action_data.trim().to_owned(),
                ..MetaRuleDto::default()
            });
            self.action_data.clear();
        } else if self.action_composite() {
            self.action_children.clear();
            self.action_data.clear();
        }
        self.action = kind;
    }

    /// Why the state can't be used, or none. A blank one is Default.
    #[must_use]
    pub(crate) fn state_problem(&self) -> Option<String> {
        let s = self.state.trim();
        if net_len(s) > MetaStateName::MAX_LENGTH {
            return Some(format!(
                "A state name is at most {} characters.",
                MetaStateName::MAX_LENGTH
            ));
        }
        for c in s.chars() {
            if c == '{' || c == '}' {
                return Some("A state name can't contain { or }.".to_owned());
            }
            if c.is_control() {
                return Some("A state name can't contain tabs or line breaks.".to_owned());
            }
        }
        None
    }

    /// The rule Apply sends. The original's name, switch and the rest are kept, and what the draft
    /// changes is set.
    #[must_use]
    pub(crate) fn build(&self) -> MetaRuleDto {
        let mut r = self.original.clone().unwrap_or_default();
        let state = self.state.trim();
        r.state = if state.is_empty() {
            "Default".to_owned()
        } else {
            state.to_owned()
        };
        r.condition = self.condition;
        r.condition_data =
            if self.condition_composite() || !MetaRuleEdit::condition_takes_data(self.condition) {
                String::new()
            } else {
                self.condition_data.trim().to_owned()
            };
        r.children = if self.condition_composite() {
            self.children.clone()
        } else {
            Vec::new()
        };
        r.action = self.action;
        r.action_data = if self.action_composite() || !MetaRuleEdit::action_takes_data(self.action)
        {
            String::new()
        } else {
            self.action_data.trim().to_owned()
        };
        r.action_children = if self.action_composite() {
            self.action_children.clone()
        } else {
            Vec::new()
        };
        r
    }

    /// Whether Apply would change something. A new rule always would.
    #[must_use]
    pub(crate) fn changed(&self) -> bool {
        self.original
            .as_ref()
            .is_none_or(|o| !MetaRuleEdit::same_content(&self.build(), o))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(condition: i32, data: &str) -> MetaRuleDto {
        MetaRuleDto {
            condition,
            condition_data: data.to_owned(),
            ..MetaRuleDto::default()
        }
    }

    #[test]
    fn a_value_splits_into_its_text_and_numbers() {
        let mobs = ConditionNumbers::for_condition(12).unwrap();
        assert_eq!(
            mobs.try_split("Drudge|Mite, 20 ,3"),
            Some(vec![
                "Drudge|Mite".to_owned(),
                "20".to_owned(),
                "3".to_owned()
            ])
        );
        assert_eq!(
            mobs.try_split("a,b,20,3"),
            Some(vec!["a,b".to_owned(), "20".to_owned(), "3".to_owned()])
        );
        assert_eq!(mobs.try_split("Drudge,20"), None);
        assert_eq!(mobs.try_split("Drudge,x,3"), None);
        assert_eq!(mobs.try_split("  "), Some(vec![String::new(); 3]));
        let pri = ConditionNumbers::for_condition(13).unwrap();
        assert_eq!(
            pri.try_split("1,20"),
            Some(vec!["1".to_owned(), "20".to_owned()])
        );
        assert_eq!(pri.try_split("1,20,3"), None);
        assert_eq!(
            pri.try_split("1,"),
            Some(vec!["1".to_owned(), String::new()])
        );
        assert!(ConditionNumbers::for_condition(4).is_none());
        assert!(ConditionNumbers::for_condition(35).unwrap().decimal);
    }

    #[test]
    fn parts_join_back_and_empty_parts_join_to_nothing() {
        let items = ConditionNumbers::for_condition(10).unwrap();
        assert_eq!(
            items.join(&[" Taper ".to_owned(), "5".to_owned()]),
            "Taper,5"
        );
        assert_eq!(items.join(&[" ".to_owned(), String::new()]), "");
        assert_eq!(items.join(&[String::new(), "5".to_owned()]), ",5");
    }

    #[test]
    fn a_step_never_goes_under_zero() {
        let slots = ConditionNumbers::for_condition(5).unwrap();
        assert_eq!(slots.step("3", 1), "4");
        assert_eq!(slots.step("0", -1), "0");
        assert_eq!(slots.step("x", 1), "1");
        assert_eq!(slots.step("2.5", 1), "4");
        assert_eq!(slots.step("1.5", 1), "2");
        let mins = ConditionNumbers::for_condition(35).unwrap();
        assert_eq!(mins.step("2.5", 1), "3.5");
        assert_eq!(mins.step("0.25", -1), "0");
        assert_eq!(mins.step("1.333", 1), "2.33");
        assert_eq!(mins.step("4", 1), "5");
    }

    #[test]
    fn the_number_boxes_edit_their_parts_of_the_value() {
        let mut d = MetaRuleDraft::of(&rule(12, "Drudge,20,3"), 4);
        assert_eq!(d.index, Some(4));
        assert_eq!(d.condition_text(), "Drudge");
        assert_eq!(d.number_text(false), "3");
        assert_eq!(d.number_text(true), "20");
        d.set_number(false, "5");
        assert_eq!(d.condition_data, "Drudge,20,5");
        d.set_number(true, "far");
        assert_eq!(d.condition_data, "Drudge,20,5");
        d.step_number(true, -1);
        assert_eq!(d.condition_data, "Drudge,19,5");
        d.set_condition_text("A, B");
        assert_eq!(d.condition_data, "A, B,19,5");
        assert_eq!(d.condition_text(), "A, B");
    }

    #[test]
    fn a_value_that_does_not_read_as_numbers_stays_one_typed_value() {
        let mut d = MetaRuleDraft::of(&rule(13, "lots"), 0);
        assert!(d.numbers().is_none());
        assert_eq!(d.condition_text(), "lots");
        assert_eq!(d.number_text(false), "");
        d.set_number(false, "3");
        assert_eq!(d.condition_data, "lots");
        d.set_condition_text("1,20");
        assert_eq!(d.number_text(true), "20");
    }

    #[test]
    fn switching_a_plain_condition_carries_the_text_and_numbers_over() {
        let mut d = MetaRuleDraft::of(&rule(10, "Taper,5"), 0);
        d.set_condition(11);
        assert_eq!(d.condition_data, "Taper,5");
        d.set_condition(22);
        assert_eq!(d.condition_data, "Taper,5");
        d.set_condition(5);
        assert_eq!(d.condition_data, "5");
        d.set_condition(4);
        assert_eq!(d.condition_data, "");
        d.condition_data = "hello".to_owned();
        d.set_condition(10);
        assert_eq!(d.condition_data, "hello,");
        d.set_condition(1);
        assert_eq!(d.condition_data, "");
    }

    #[test]
    fn switching_to_a_composite_makes_the_old_condition_its_first_part() {
        let mut d = MetaRuleDraft::of(&rule(5, " 3 "), 0);
        d.set_condition(MetaRuleEdit::ANY);
        assert_eq!(d.children.len(), 1);
        assert_eq!(d.children[0].condition_data, "3");
        assert!(d.condition_data.is_empty());
        d.children.push(rule(1, ""));
        d.set_condition(MetaRuleEdit::NOT);
        assert_eq!(d.children.len(), 1);
        assert_eq!(d.children[0].condition, MetaRuleEdit::ALL);
        assert_eq!(d.children[0].children.len(), 2);
        d.set_condition(MetaRuleEdit::ALL);
        assert_eq!(d.children.len(), 1);
        d.set_condition(7);
        assert!(d.children.is_empty());
        assert_eq!(d.condition(), 7);
    }

    #[test]
    fn switching_actions_wraps_and_unwraps_a_do_all() {
        let mut d = MetaRuleDraft::new("  ");
        assert_eq!(d.state, "Default");
        assert!(d.is_new() && d.changed());
        d.action_data = " /say hi ".to_owned();
        d.set_action(1);
        d.set_action(MetaRuleEdit::DO_ALL);
        assert_eq!(d.action_children.len(), 1);
        assert_eq!(d.action_children[0].action_data, "/say hi");
        assert!(d.action_data.is_empty());
        d.set_action(2);
        assert!(d.action_children.is_empty());
        assert_eq!(d.action(), 2);
    }

    #[test]
    fn build_keeps_the_original_and_sets_what_changed() {
        let mut original = rule(5, "3");
        original.name = "slots".to_owned();
        original.enabled = false;
        original.action = 2;
        original.action_data = "Sell".to_owned();
        let mut d = MetaRuleDraft::of(&original, 2);
        assert!(!d.changed());
        d.state = "  Hunt ".to_owned();
        d.action_data = " Bank ".to_owned();
        let built = d.build();
        assert_eq!(built.state, "Hunt");
        assert_eq!(built.action_data, "Bank");
        assert_eq!(built.name, "slots");
        assert!(!built.enabled);
        assert!(d.changed());
        d.set_condition(7);
        assert_eq!(d.build().condition_data, "");
    }

    #[test]
    fn the_state_problem_says_what_a_name_cant_hold() {
        let mut d = MetaRuleDraft::new("Hunt");
        assert_eq!(d.state_problem(), None);
        d.state = "a}b".to_owned();
        assert_eq!(
            d.state_problem().as_deref(),
            Some("A state name can't contain { or }.")
        );
        d.state = "x".repeat(49);
        assert_eq!(
            d.state_problem().as_deref(),
            Some("A state name is at most 48 characters.")
        );
    }
}
