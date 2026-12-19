//! The Meta editor's rules that don't draw, RynthCore's `MetaEditing`. They are what a new state's
//! name must be, when an edit is saved, what the save indicator shows, and the edits the editor
//! makes to a rule. The host makes the one `.bak` backup itself, so RynthCore's backup plan is not
//! here.

use super::dto::MetaRuleDto;
use super::{before_ignoring_case, net_len, same_ignoring_case};

/// A new meta state's name. RynthAi matches state names ignoring case, so "combat" next to "Combat"
/// would be the same state and is refused as a duplicate. The .af file writes `STATE: {name}` and
/// `SetState {name}`, so a name can't hold braces.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MetaStateName;

impl MetaStateName {
    pub(crate) const MAX_LENGTH: usize = 48;

    /// The typed name trimmed, and why it can't be a new state, or none when it can. The reason is
    /// short, to show under the box.
    #[must_use]
    pub(crate) fn problem<I>(typed: &str, existing: I) -> (String, Option<String>)
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let name = typed.trim().to_owned();
        if name.is_empty() {
            return (name, Some("Type a name for the new state.".to_owned()));
        }
        if net_len(&name) > Self::MAX_LENGTH {
            return (
                name,
                Some(format!("At most {} characters.", Self::MAX_LENGTH)),
            );
        }
        for c in name.chars() {
            if c == '{' || c == '}' {
                return (name, Some("A state name can't contain { or }.".to_owned()));
            }
            if c.is_control() {
                return (
                    name,
                    Some("A state name can't contain tabs or line breaks.".to_owned()),
                );
            }
        }
        for s in existing {
            let s = s.as_ref();
            if same_ignoring_case(s, &name) {
                let why = format!("There is already a state called '{s}'.");
                return (name, Some(why));
            }
        }
        (name, None)
    }
}

/// When the rule being edited is saved. Every change starts the debounce again, and the change is
/// saved once it runs out, but never while a text box is being typed in. So a half-typed chat
/// command or regex is not saved, and can't fire on a running meta, before the box is left. Back,
/// closing the panel and switching metas save at once with [`MetaAutosave::take`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MetaAutosave {
    dirty: bool,
    last_change: f64,
}

impl MetaAutosave {
    pub(crate) const DEBOUNCE_MS: f64 = 750.0;

    /// Whether there is an edit that is not saved yet.
    #[must_use]
    pub(crate) fn dirty(&self) -> bool {
        self.dirty
    }

    /// A change was made at `now`, in seconds.
    pub(crate) fn changed(&mut self, now: f64) {
        self.dirty = true;
        self.last_change = now;
    }

    /// Whether the pending edit should be saved now.
    #[must_use]
    pub(crate) fn due(&self, now: f64, typing: bool) -> bool {
        self.dirty && !typing && (now - self.last_change) * 1000.0 >= Self::DEBOUNCE_MS
    }

    /// Takes the pending edit for saving, a due one or a flush. True when there was one.
    pub(crate) fn take(&mut self) -> bool {
        let had = self.dirty;
        self.dirty = false;
        had
    }

    /// Drops the pending edit, when the rule was deleted or the draft thrown away.
    pub(crate) fn clear(&mut self) {
        self.dirty = false;
    }
}

/// RynthAi's last write of the meta file, or the edit it didn't apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MetaSaveResult {
    /// Counts the results in this plugin session, and 0 is none yet.
    pub(crate) seq: i64,
    pub(crate) ok: bool,
    /// What happened in a few words, such as "Saved farm.af (12 rules)".
    pub(crate) text: String,
    pub(crate) path: String,
}

impl Default for MetaSaveResult {
    fn default() -> Self {
        Self {
            seq: 0,
            ok: true,
            text: String::new(),
            path: String::new(),
        }
    }
}

/// What the Meta panel's save indicator shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MetaSaveState {
    /// Every change so far was written, or nothing was changed.
    Saved,
    /// A change was sent and RynthAi hasn't answered yet.
    Saving,
    /// RynthAi answered that the write failed or the edit wasn't applied. The result says why.
    Failed,
    /// The change never reached RynthAi.
    NotSent,
    /// Sent, but with no answer after [`MetaSaveWatch::CONFIRM_MS`].
    Unconfirmed,
}

/// The Meta panel's "Saved" indicator. It waits for RynthAi's answer, a save result with a newer
/// seq than the one seen when the change was sent. A RynthAi without results keeps the old timer.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MetaSaveWatch {
    /// When the change was sent, in seconds, while it waits for an answer.
    sent_at: Option<f64>,
    seq_at_send: i64,
    undelivered_at_send: u32,
}

impl MetaSaveWatch {
    /// How long a change waits for RynthAi's answer before the indicator says it's not confirmed.
    pub(crate) const CONFIRM_MS: f64 = 4000.0;
    /// The old timer, for a RynthAi that reports no results.
    pub(crate) const LEGACY_SAVING_MS: f64 = 2500.0;

    /// A change was sent at `now`, in seconds. `seen_seq` is the result seq the panel shows and
    /// `undelivered` the count of commands that never reached RynthAi.
    pub(crate) fn sent(&mut self, now: f64, seen_seq: i64, undelivered: u32) {
        // A burst of changes waits for the answer to the newest one. A send while still waiting
        // keeps the older count, so a command dropped earlier in the burst still shows.
        if self.sent_at.is_none() {
            self.undelivered_at_send = undelivered;
        }
        self.sent_at = Some(now);
        self.seq_at_send = seen_seq;
    }

    /// The panel opened or another meta loaded, so nothing is pending.
    pub(crate) fn reset(&mut self) {
        self.sent_at = None;
    }

    /// What the indicator shows at `now`, in seconds.
    pub(crate) fn state(
        &mut self,
        now: f64,
        result: Option<&MetaSaveResult>,
        undelivered: u32,
    ) -> MetaSaveState {
        if self.sent_at.is_some() && undelivered > self.undelivered_at_send {
            return MetaSaveState::NotSent;
        }
        let Some(result) = result else {
            return match self.sent_at {
                Some(at) if (now - at) * 1000.0 < Self::LEGACY_SAVING_MS => MetaSaveState::Saving,
                _ => MetaSaveState::Saved,
            };
        };
        if let Some(at) = self.sent_at {
            if result.seq <= self.seq_at_send {
                return if (now - at) * 1000.0 < Self::CONFIRM_MS {
                    MetaSaveState::Saving
                } else {
                    MetaSaveState::Unconfirmed
                };
            }
            // Answered.
            self.sent_at = None;
        }
        if result.seq > 0 && !result.ok {
            MetaSaveState::Failed
        } else {
            MetaSaveState::Saved
        }
    }
}

/// The rule edits the editor makes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MetaRuleEdit;

impl MetaRuleEdit {
    pub(crate) const NEVER: i32 = 0;
    pub(crate) const ALL: i32 = 2;
    pub(crate) const ANY: i32 = 3;
    pub(crate) const NOT: i32 = 20;
    pub(crate) const NO_ACTION: i32 = 0;
    pub(crate) const DO_ALL: i32 = 4;
    /// Embedded Nav Route.
    pub(crate) const EMBED_NAV: i32 = 3;
    /// No Kills Within Minutes, which the .af file writes as NoKillsInMins.
    pub(crate) const NO_KILLS_WITHIN_MINUTES: i32 = 35;
    /// The longest rule name the editor takes.
    pub(crate) const MAX_NAME_LENGTH: usize = 80;

    /// After an Embedded Nav Route's name, it asks RynthAi to copy the loaded route in under that
    /// name. "Embed loaded" sets it, the rule's next save carries it to RynthAi once, and RynthAi
    /// strips it. The editor strips its own copies right after sending.
    pub(crate) const LOADED_MARKER: &'static str = ";loaded";

    /// The route an Embedded Nav Route action names, without the loaded marker.
    #[must_use]
    pub(crate) fn route_name(action_data: &str) -> &str {
        before_ignoring_case(action_data, Self::LOADED_MARKER).unwrap_or(action_data)
    }

    /// Takes the loaded marker off the rule's Embedded Nav Route actions, a Do All's steps too.
    /// True when one was there.
    pub(crate) fn strip_loaded_marker(rule: &mut MetaRuleDto) -> bool {
        let mut any = false;
        if rule.action == Self::EMBED_NAV {
            if let Some(name) = before_ignoring_case(&rule.action_data, Self::LOADED_MARKER) {
                rule.action_data = name.to_owned();
                any = true;
            }
        }
        for a in &mut rule.action_children {
            any |= Self::strip_loaded_marker(a);
        }
        any
    }

    /// The minutes box's tip, what the condition means or why the typed value never holds.
    #[must_use]
    pub(crate) fn no_kills_tooltip(data: &str) -> String {
        const WHAT: &str = "True once you haven't killed anything for this many minutes. Decimals are allowed, and 0.5 is 30 s.\n\
            Before your first kill it counts from the macro start or from login. Only your own kills count.\n\
            Only RynthAi reads it. VTank and metaf can't. It is the same clock as secondssincelastkill[].";
        let t = data.trim();
        if t.is_empty() || Self::minutes_ok(t) {
            return WHAT.to_owned();
        }
        format!("'{t}' isn't a number of minutes, so this condition never holds.\n\n{WHAT}")
    }

    /// The plugin's reading of the minutes, a number that is not negative. A comma decimal is taken.
    #[must_use]
    pub(crate) fn minutes_ok(data: &str) -> bool {
        data.trim()
            .replace(',', ".")
            .parse::<f64>()
            .is_ok_and(|m| m.is_finite() && m >= 0.0)
    }

    /// The rule a new state starts with, Never to None, which never fires. A state exists only
    /// while a rule uses it, so this rule is what keeps an empty state.
    #[must_use]
    pub(crate) fn placeholder(state: &str) -> MetaRuleDto {
        MetaRuleDto {
            state: state.to_owned(),
            condition: Self::NEVER,
            action: Self::NO_ACTION,
            ..MetaRuleDto::default()
        }
    }

    /// A typed rule name on one line, as RynthAi writes it as a "~~ @name" line, and no longer than
    /// the most the editor takes. The editor trims the ends when it sends the rule.
    #[must_use]
    pub(crate) fn clean_name(typed: &str) -> String {
        let s: String = typed
            .chars()
            .map(|c| {
                if matches!(c, '\r' | '\n' | '\t') {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        if net_len(&s) <= Self::MAX_NAME_LENGTH {
            return s;
        }
        let mut out = String::new();
        let mut units = 0;
        for c in s.chars() {
            units += c.len_utf16();
            if units > Self::MAX_NAME_LENGTH {
                break;
            }
            out.push(c);
        }
        out
    }

    #[must_use]
    pub(crate) fn is_placeholder(r: &MetaRuleDto) -> bool {
        r.condition == Self::NEVER
            && r.action == Self::NO_ACTION
            && r.condition_data.is_empty()
            && r.action_data.is_empty()
            && r.children.is_empty()
            && r.action_children.is_empty()
            && r.name.is_empty()
    }

    /// False for the conditions with nothing to type, and for All, Any and Not.
    #[must_use]
    pub(crate) fn condition_takes_data(condition: i32) -> bool {
        !matches!(
            condition,
            Self::NEVER | 1 | 7 | 8 | 9 | 14 | 18 | 19 | 28 | Self::ALL | Self::ANY | Self::NOT
        )
    }

    /// False for the actions with nothing to type, and for a Do All, which has steps.
    #[must_use]
    pub(crate) fn action_takes_data(action: i32) -> bool {
        !matches!(action, Self::NO_ACTION | 6 | 10 | 15 | Self::DO_ALL)
    }

    /// A new rule is added by autosave only once it is filled in. Every condition and action that
    /// takes a value has one, and every All, Any, Not and Do All has something in it. Otherwise a
    /// rule built condition first would be added, and on a running meta fire, before its command
    /// was typed. Back and close add it as it is.
    #[must_use]
    pub(crate) fn ready_to_add(r: &MetaRuleDto) -> bool {
        condition_ready(r, 0) && action_ready(r)
    }

    /// A Not already has its one condition.
    #[must_use]
    pub(crate) fn can_add_condition(r: &MetaRuleDto) -> bool {
        r.condition != Self::NOT || r.children.is_empty()
    }

    /// "+ Add" in the Conditions column. An All or Any gets one more part, Never until it is
    /// picked so a half-made rule can't fire. An empty Not gets its part. Any other condition
    /// becomes the first part of an All, followed by the new one.
    pub(crate) fn add_condition(r: &mut MetaRuleDto) {
        let never = MetaRuleDto {
            state: r.state.clone(),
            condition: Self::NEVER,
            ..MetaRuleDto::default()
        };
        if r.condition == Self::ALL
            || r.condition == Self::ANY
            || (r.condition == Self::NOT && r.children.is_empty())
        {
            r.children.push(never);
            return;
        }
        if r.condition == Self::NOT {
            return;
        }
        let first = MetaRuleDto {
            state: r.state.clone(),
            condition: r.condition,
            condition_data: r.condition_data.clone(),
            ..MetaRuleDto::default()
        };
        r.condition = Self::ALL;
        r.condition_data.clear();
        r.children.clear();
        r.children.push(first);
        r.children.push(never);
    }

    /// "+ Add" in the Actions column. A Do All gets one more step, None until it is picked. Any
    /// other action becomes the first step of a Do All, followed by the new one.
    pub(crate) fn add_action(r: &mut MetaRuleDto) {
        let none = MetaRuleDto {
            state: r.state.clone(),
            action: Self::NO_ACTION,
            ..MetaRuleDto::default()
        };
        if r.action == Self::DO_ALL {
            r.action_children.push(none);
            return;
        }
        let first = MetaRuleDto {
            state: r.state.clone(),
            action: r.action,
            action_data: r.action_data.clone(),
            ..MetaRuleDto::default()
        };
        r.action = Self::DO_ALL;
        r.action_data.clear();
        r.action_children.clear();
        r.action_children.push(first);
        r.action_children.push(none);
    }

    /// The same state, name, condition, action, data, switch and parts. When it last fired is left
    /// out.
    #[must_use]
    pub(crate) fn same_content(a: &MetaRuleDto, b: &MetaRuleDto) -> bool {
        a.state == b.state
            && a.condition == b.condition
            && a.action == b.action
            && a.enabled == b.enabled
            && a.name == b.name
            && a.condition_data == b.condition_data
            && a.action_data == b.action_data
            && a.children.len() == b.children.len()
            && a.action_children.len() == b.action_children.len()
            && a.children
                .iter()
                .zip(&b.children)
                .all(|(x, y)| Self::same_content(x, y))
            && a.action_children
                .iter()
                .zip(&b.action_children)
                .all(|(x, y)| Self::same_content(x, y))
    }

    /// Where the rule last saved as `last_saved` is in a newer snapshot's rules. It is the hint when
    /// the rule is still there, else the nearest rule with the same content, else the hint, as the
    /// snapshot doesn't show the save yet. Commands address rules by index, so a save must not land
    /// on a rule that moved into the old place.
    #[must_use]
    pub(crate) fn locate(
        rules: &[MetaRuleDto],
        last_saved: &MetaRuleDto,
        hint: Option<usize>,
    ) -> Option<usize> {
        if let Some(h) = hint {
            if h < rules.len() && Self::same_content(&rules[h], last_saved) {
                return hint;
            }
        }
        // A hint of none counts as -1, before the first rule.
        let distance = |i: usize| hint.map_or(i + 1, |h| i.abs_diff(h));
        let mut best: Option<usize> = None;
        for (i, r) in rules.iter().enumerate() {
            if Self::same_content(r, last_saved) && best.is_none_or(|b| distance(i) < distance(b)) {
                best = Some(i);
            }
        }
        best.or(hint)
    }
}

fn condition_ready(c: &MetaRuleDto, depth: usize) -> bool {
    if matches!(
        c.condition,
        MetaRuleEdit::ALL | MetaRuleEdit::ANY | MetaRuleEdit::NOT
    ) {
        if c.children.is_empty() || depth > 8 {
            return false;
        }
        return c.children.iter().all(|k| condition_ready(k, depth + 1));
    }
    !MetaRuleEdit::condition_takes_data(c.condition) || !c.condition_data.trim().is_empty()
}

fn action_ready(a: &MetaRuleDto) -> bool {
    if a.action == MetaRuleEdit::DO_ALL {
        if a.action_children.is_empty() {
            return false;
        }
        return a.action_children.iter().all(action_ready);
    }
    !MetaRuleEdit::action_takes_data(a.action) || !a.action_data.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(condition: i32, data: &str, action: i32, act_data: &str) -> MetaRuleDto {
        MetaRuleDto {
            condition,
            condition_data: data.to_owned(),
            action,
            action_data: act_data.to_owned(),
            ..MetaRuleDto::default()
        }
    }

    #[test]
    fn a_new_state_name_is_refused_with_a_short_reason() {
        let existing = ["Default", "Combat"];
        assert_eq!(
            MetaStateName::problem("  Sell ", existing),
            ("Sell".to_owned(), None)
        );
        let why = |typed: &str| MetaStateName::problem(typed, existing).1;
        assert_eq!(
            why("   ").as_deref(),
            Some("Type a name for the new state.")
        );
        assert_eq!(
            why(&"x".repeat(49)).as_deref(),
            Some("At most 48 characters.")
        );
        assert_eq!(why(&"x".repeat(48)), None);
        assert_eq!(
            why("a{b").as_deref(),
            Some("A state name can't contain { or }.")
        );
        assert_eq!(
            why("a\tb").as_deref(),
            Some("A state name can't contain tabs or line breaks.")
        );
        assert_eq!(
            why("combat").as_deref(),
            Some("There is already a state called 'Combat'.")
        );
    }

    #[test]
    fn autosave_waits_out_the_debounce_and_never_saves_mid_typing() {
        let mut a = MetaAutosave::default();
        assert!(!a.due(10.0, false));
        a.changed(1.0);
        assert!(a.dirty());
        assert!(!a.due(1.5, false));
        a.changed(1.5);
        assert!(!a.due(2.0, false));
        assert!(a.due(2.25, false));
        assert!(!a.due(5.0, true));
        assert!(a.take());
        assert!(!a.take());
        assert!(!a.due(9.0, false));
        a.changed(1.0);
        a.clear();
        assert!(!a.dirty());
    }

    fn result(seq: i64, ok: bool) -> MetaSaveResult {
        MetaSaveResult {
            seq,
            ok,
            ..MetaSaveResult::default()
        }
    }

    #[test]
    fn the_save_watch_waits_for_a_newer_answer() {
        let mut w = MetaSaveWatch::default();
        assert_eq!(
            w.state(0.0, Some(&result(3, true)), 0),
            MetaSaveState::Saved
        );
        w.sent(10.0, 3, 0);
        assert_eq!(
            w.state(11.0, Some(&result(3, true)), 0),
            MetaSaveState::Saving
        );
        assert_eq!(
            w.state(14.0, Some(&result(3, true)), 0),
            MetaSaveState::Unconfirmed
        );
        assert_eq!(
            w.state(14.5, Some(&result(4, true)), 0),
            MetaSaveState::Saved
        );
        // Answered, so an older seq no longer counts as waiting.
        assert_eq!(
            w.state(14.6, Some(&result(3, true)), 0),
            MetaSaveState::Saved
        );
        w.sent(20.0, 4, 0);
        assert_eq!(
            w.state(20.5, Some(&result(5, false)), 0),
            MetaSaveState::Failed
        );
        assert_eq!(
            w.state(30.0, Some(&result(0, false)), 0),
            MetaSaveState::Saved
        );
    }

    #[test]
    fn a_change_that_never_left_shows_not_sent() {
        let mut w = MetaSaveWatch::default();
        w.sent(0.0, 1, 2);
        w.sent(0.1, 1, 3);
        assert_eq!(
            w.state(0.2, Some(&result(1, true)), 3),
            MetaSaveState::NotSent
        );
        w.reset();
        assert_eq!(
            w.state(0.3, Some(&result(1, true)), 3),
            MetaSaveState::Saved
        );
    }

    #[test]
    fn a_rynthai_without_results_keeps_the_old_timer() {
        let mut w = MetaSaveWatch::default();
        assert_eq!(w.state(0.0, None, 0), MetaSaveState::Saved);
        w.sent(1.0, 0, 0);
        assert_eq!(w.state(3.0, None, 0), MetaSaveState::Saving);
        assert_eq!(w.state(3.5, None, 0), MetaSaveState::Saved);
    }

    #[test]
    fn the_loaded_marker_comes_off_routes_and_steps() {
        assert_eq!(MetaRuleEdit::route_name("Loop;LOADED"), "Loop");
        assert_eq!(MetaRuleEdit::route_name("Loop"), "Loop");
        let mut r = rule(1, "", MetaRuleEdit::DO_ALL, "");
        r.action_children.push(rule(0, "", 3, "Loop;loaded"));
        r.action_children.push(rule(0, "", 1, "/say ;loaded"));
        assert!(MetaRuleEdit::strip_loaded_marker(&mut r));
        assert_eq!(r.action_children[0].action_data, "Loop");
        assert_eq!(r.action_children[1].action_data, "/say ;loaded");
        assert!(!MetaRuleEdit::strip_loaded_marker(&mut r));
    }

    #[test]
    fn the_minutes_tip_says_when_the_value_never_holds() {
        assert!(MetaRuleEdit::minutes_ok("2,5"));
        assert!(MetaRuleEdit::minutes_ok(" 0 "));
        assert!(!MetaRuleEdit::minutes_ok("-1"));
        assert!(!MetaRuleEdit::minutes_ok("inf"));
        assert!(!MetaRuleEdit::minutes_ok("five"));
        assert!(MetaRuleEdit::no_kills_tooltip("").starts_with("True once"));
        assert!(MetaRuleEdit::no_kills_tooltip("five").starts_with(
            "'five' isn't a number of minutes, so this condition never holds.\n\nTrue once"
        ));
    }

    #[test]
    fn a_rule_name_is_one_line_and_at_most_eighty_long() {
        assert_eq!(MetaRuleEdit::clean_name("a\r\nb\tc"), "a  b c");
        assert_eq!(MetaRuleEdit::clean_name(&"n".repeat(90)).len(), 80);
        assert_eq!(MetaRuleEdit::clean_name(""), "");
    }

    #[test]
    fn a_placeholder_keeps_an_empty_state() {
        let p = MetaRuleEdit::placeholder("Sell");
        assert_eq!(p.state, "Sell");
        assert!(MetaRuleEdit::is_placeholder(&p));
        let mut named = p.clone();
        named.name = "x".to_owned();
        assert!(!MetaRuleEdit::is_placeholder(&named));
    }

    #[test]
    fn a_rule_is_ready_to_add_once_every_value_is_filled_in() {
        assert!(!MetaRuleEdit::ready_to_add(&rule(1, "", 1, "")));
        assert!(MetaRuleEdit::ready_to_add(&rule(1, "", 1, "/say hi")));
        assert!(!MetaRuleEdit::ready_to_add(&rule(5, " ", 6, "")));
        let mut all = rule(2, "", 10, "");
        assert!(!MetaRuleEdit::ready_to_add(&all));
        all.children.push(rule(7, "", 0, ""));
        assert!(MetaRuleEdit::ready_to_add(&all));
        let mut steps = rule(1, "", 4, "");
        assert!(!MetaRuleEdit::ready_to_add(&steps));
        steps.action_children.push(rule(0, "", 2, "Hunt"));
        assert!(MetaRuleEdit::ready_to_add(&steps));
    }

    #[test]
    fn adding_a_condition_or_action_wraps_the_old_one() {
        let mut r = rule(5, "3", 2, "Sell");
        r.state = "Hunt".to_owned();
        MetaRuleEdit::add_condition(&mut r);
        assert_eq!(r.condition, MetaRuleEdit::ALL);
        assert!(r.condition_data.is_empty());
        assert_eq!(r.children.len(), 2);
        assert_eq!(
            (
                r.children[0].condition,
                r.children[0].condition_data.as_str()
            ),
            (5, "3")
        );
        assert_eq!(
            (r.children[1].condition, r.children[1].state.as_str()),
            (0, "Hunt")
        );
        MetaRuleEdit::add_condition(&mut r);
        assert_eq!(r.children.len(), 3);
        MetaRuleEdit::add_action(&mut r);
        assert_eq!(r.action, MetaRuleEdit::DO_ALL);
        assert_eq!(r.action_children[0].action_data, "Sell");
        assert_eq!(r.action_children.len(), 2);
        let mut not = rule(20, "", 0, "");
        assert!(MetaRuleEdit::can_add_condition(&not));
        MetaRuleEdit::add_condition(&mut not);
        assert!(!MetaRuleEdit::can_add_condition(&not));
        MetaRuleEdit::add_condition(&mut not);
        assert_eq!(not.children.len(), 1);
    }

    #[test]
    fn locate_finds_the_saved_rule_after_it_moved() {
        let a = rule(1, "", 1, "/a");
        let b = rule(1, "", 1, "/b");
        let mut fired = b.clone();
        fired.last_fired_ms = 5;
        assert!(MetaRuleEdit::same_content(&b, &fired));
        let rules = vec![a.clone(), b.clone(), a.clone(), b.clone()];
        assert_eq!(MetaRuleEdit::locate(&rules, &b, Some(1)), Some(1));
        assert_eq!(MetaRuleEdit::locate(&rules, &b, Some(2)), Some(1));
        assert_eq!(MetaRuleEdit::locate(&rules, &b, None), Some(1));
        let c = rule(0, "", 0, "/c");
        assert_eq!(MetaRuleEdit::locate(&rules, &c, Some(2)), Some(2));
        assert_eq!(MetaRuleEdit::locate(&rules, &c, None), None);
    }
}
