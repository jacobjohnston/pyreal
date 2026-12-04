//! Buff Others' answers with Claude: the instructions and profiles the bridge caches, the facts
//! about the player who spoke, its two tools of its own (`queue_buffs` and `status`), and the
//! activity behind the "AI answers for Buff Others" switch, which hands the bridge's requests to
//! the run controller and its answers back.
//!
//! `queue_buffs` joins the player to the line by the same request the keywords make, so the
//! line's rules, the components and the cast's `support` gate decide it as they decide a keyword
//! request, and the bot tells the player their place itself.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;
use serde_json::{Map, Value};

use super::{line, request, wait_words, Shared, State, TalkHow, Tell};
use crate::activity::{Activity, After, Answer, Priority, Report, Step, View, Want};
use crate::ai::{
    AiDesk, AiSettings, Bridge, Done, Hear, Helper, HelperTool, How, KeyState, Outgoing, Param,
    Speaker, Spend,
};
use crate::clock::Budget;
use crate::command::Command;

/// The instructions, the same bytes every request; the profiles follow them.
const PROMPT: &str = include_str!("ai_prompt.md");

const QUEUE_BUFFS: HelperTool = HelperTool {
    name: "queue_buffs",
    description: "Put the player who spoke in line for one of the bot's profiles. The bot then \
                  tells them their place and the wait itself.",
    params: &[Param {
        name: "profile",
        description: "The profile's name, exactly as the profiles list it.",
        longest: 60,
    }],
    ends: true,
};

const STATUS: HelperTool = HelperTool {
    name: "status",
    description: "Read the player's place in line, the spells each profile casts now, and \
                  whether the bot is short of components.",
    params: &[],
    ends: false,
};

impl State {
    /// `t` given to Claude; why not when it isn't, for the keywords to answer.
    pub(super) fn ask_ai(&mut self, t: &Tell, now: Duration) -> Option<String> {
        let mut b = self.ai.take()?;
        let who = Speaker {
            name: t.from.trim_start_matches('+').to_owned(),
            id: t.id,
        };
        let heard = b.hear(&who, &t.text, now);
        self.ai = Some(b);
        match heard {
            Hear::Asked => {
                self.talk_answered(&t.from, TalkHow::Waiting);
                None
            }
            Hear::Quiet => {
                self.talk_answered(&t.from, TalkHow::Unanswered);
                None
            }
            Hear::Keywords(why) => Some(why),
        }
    }

    /// The bridge's work for this tick, with this state as its helper.
    fn with_bridge<T>(&mut self, f: impl FnOnce(&mut Bridge, &mut Self) -> T) -> Option<T> {
        let mut b = self.ai.take()?;
        let out = f(&mut b, self);
        let notes = b.take_notes();
        self.ai = Some(b);
        // The owner's daily lines repeat by day, so they skip the note's de-duplication.
        self.notes.extend(notes);
        Some(out)
    }

    fn keyword_list_words(&self) -> String {
        self.keyword_list()
    }

    /// The player's place, in words.
    fn place_words(&self, name: &str) -> String {
        let k = line::key(name);
        if self.serving.as_ref().is_some_and(|s| s.entry.key() == k) {
            let shown = self
                .serving
                .as_ref()
                .map(|s| self.display(&s.entry.profile))
                .unwrap_or_default();
            return format!("being buffed now with {shown}");
        }
        if let Some(p) = self.line.place_of(name) {
            let profile = self
                .line
                .waiting
                .iter()
                .find(|e| e.key() == k)
                .map(|e| self.display(&e.profile))
                .unwrap_or_default();
            return format!(
                "{} in line for {profile}, {}",
                request::ordinal(p),
                wait_words(self.wait_for(p))
            );
        }
        match self.line.waiting.len() {
            0 => "not in line; no one is waiting".to_owned(),
            1 => "not in line; 1 player is waiting".to_owned(),
            n => format!("not in line; {n} players are waiting"),
        }
    }

    fn taking_words(&self) -> String {
        if let Some(super::Closed::Components(comp)) = &self.closed {
            format!(
                "not taking requests: too few {} for another player",
                crate::buff::plural(comp)
            )
        } else if self.restocking {
            "buying components; requests wait in line".to_owned()
        } else {
            "taking requests".to_owned()
        }
    }

    fn components_words(&self) -> String {
        let low: Vec<String> = self
            .desk
            .components
            .iter()
            .filter(|c| c.low || c.out)
            .map(|c| crate::buff::plural(&c.name))
            .collect();
        if low.is_empty() {
            "enough for more players".to_owned()
        } else {
            format!("running low on {}", crate::buff::join(&low))
        }
    }

    fn status_words(&self, who: &Speaker) -> String {
        let mut parts = vec![format!("{}: {}.", who.name, self.place_words(&who.name))];
        for p in self.single_offers() {
            let spells = self.plans.get(&p.key);
            parts.push(match spells {
                Some(v) if !v.is_empty() => {
                    let names: Vec<&str> = v.iter().map(|s| s.name.as_str()).collect();
                    format!("{} casts {}.", p.name, names.join(", "))
                }
                _ => format!("{} casts nothing the bot can cast right now.", p.name),
            });
        }
        parts.push(format!("Components: {}.", self.components_words()));
        parts.push(format!("The bot is {}.", self.taking_words()));
        if let Some(d) = self.line.cooling(&who.name, &self.s.rules, self.now) {
            parts.push(format!(
                "{} had buffs a short while ago and may ask again in {}.",
                who.name,
                wait_words(d)
            ));
        }
        parts.join(" ")
    }

    /// The profile `name` names, by its key.
    fn profile_key(&self, name: &str) -> Option<String> {
        let k = name.trim().to_lowercase();
        self.offers
            .iter()
            .find(|p| p.key == k)
            .map(|p| p.key.clone())
    }

    fn queue(&mut self, who: &Speaker, profile: &str) -> Done {
        let Some(key) = self.profile_key(profile) else {
            let names: Vec<String> = self.single_offers().map(|p| p.name.clone()).collect();
            return Done::no(format!(
                "There is no profile named {}. The profiles are {}.",
                crate::ai::clean::heard(profile),
                crate::buff::join(&names)
            ));
        };
        let seen = self
            .people
            .as_ref()
            .is_some_and(|p| p.find(&who.name, who.id).is_some());
        if !seen {
            return Done::no(format!(
                "{} is not in sight, so they can't join the line. They must come to the bot first.",
                who.name
            ));
        }
        let before = self.outbox.len();
        let tell = Tell {
            from: who.name.clone(),
            id: who.id,
            text: profile.to_owned(),
        };
        let now = self.now;
        self.request(&tell, &key, now);
        let told: Vec<String> = self
            .outbox
            .iter()
            .skip(before)
            .map(|t| t.text.clone())
            .collect();
        let k = line::key(&who.name);
        let queued = self.line.place_of(&who.name).is_some()
            || self.serving.as_ref().is_some_and(|s| s.entry.key() == k);
        let result = format!("The bot told them: {}", told.join(" "));
        if queued {
            Done::ok(result, !told.is_empty())
        } else {
            Done {
                result,
                ok: false,
                told: !told.is_empty(),
            }
        }
    }
}

impl Helper for State {
    fn system(&self) -> String {
        let mut text = PROMPT.to_owned();
        text.push_str("\n# The profiles\n\n");
        for p in self.single_offers() {
            text.push_str(&format!("- {}: {}.\n", p.name, p.families.join(", ")));
        }
        for (b, picks) in &self.which {
            text.push_str(&format!(
                "- {b} followed by one of {}: buffs and protections with that mastery (\"{b} {}\").{}\n",
                picks.join(", "),
                picks.first().cloned().unwrap_or_default(),
                self.extras_words(b)
            ));
        }
        text.push_str(
            "\nThe bot casts each spell at the highest level its character knows. A player may ask \
             for one profile at a time.\n",
        );
        text
    }

    fn tools(&self) -> Vec<HelperTool> {
        vec![QUEUE_BUFFS, STATUS]
    }

    fn facts(&self, who: &Speaker) -> Vec<(String, String)> {
        let mut f = Vec::new();
        if let Some(c) = &self.character {
            f.push(("bot".to_owned(), c.name.clone()));
        }
        let place = self
            .people
            .as_ref()
            .and_then(|p| p.find(&who.name, who.id).cloned());
        let distance = place
            .as_ref()
            .and_then(|p| p.place)
            .zip(self.here)
            .map(|(a, b)| super::distance(&a, &b));
        f.push((
            "player".to_owned(),
            match (place.is_some(), distance) {
                (true, Some(d)) => {
                    // Rounded to 5 metres, so a step or two is the same fact.
                    let m = ((d / 5.0).round() * 5.0).max(5.0);
                    format!("{}, about {m:.0} metres away", who.name)
                }
                (true, None) => format!("{}, in sight", who.name),
                (false, _) => format!("{}, not in sight", who.name),
            },
        ));
        f.push(("line".to_owned(), self.place_words(&who.name)));
        f.push((
            "turns".to_owned(),
            match self.line.cooling(&who.name, &self.s.rules, self.now) {
                Some(d) => format!("may ask again in {}", wait_words(d)),
                None => "may ask now".to_owned(),
            },
        ));
        f.push(("taking".to_owned(), self.taking_words()));
        f.push(("components".to_owned(), self.components_words()));
        f
    }

    fn carry_out(&mut self, who: &Speaker, name: &str, input: &Map<String, Value>) -> Done {
        match name {
            "queue_buffs" => {
                let profile = input.get("profile").and_then(Value::as_str).unwrap_or("");
                self.queue(who, profile)
            }
            "status" => Done::ok(self.status_words(who), false),
            other => Done::no(format!("There is no tool named {other}.")),
        }
    }

    fn fixed_reply(&self) -> String {
        format!(
            "I can only cast buffs. Tell me {} to join the line, or help for more.",
            self.keyword_list_words()
        )
    }

    fn most_lines(&self) -> usize {
        2
    }

    fn say(&mut self, who: &Speaker, line: String, after: Duration) {
        if !request::tellable(&who.name) {
            return;
        }
        let how = if line == self.fixed_reply() {
            TalkHow::Fixed
        } else {
            TalkHow::Ai
        };
        for told in super::tells(&who.name, &line, how) {
            if after.is_zero() {
                self.send(told);
            } else {
                self.later.push((self.now + after, told));
            }
        }
    }

    fn answered(&mut self, who: &Speaker, how: How, _log: String, detail: String) {
        // The Log has the exchange once, as the tagged lines; what Claude did rides on the tag.
        self.talk_answered_with(
            &who.name,
            match how {
                How::Ai => TalkHow::Ai,
                How::Declined => TalkHow::Declined,
                How::Fallback => TalkHow::Fixed,
            },
            Some(detail).filter(|d| !d.is_empty()),
        );
    }

    fn disclosure(&self) -> &'static str {
        crate::ai::DISCLOSURE
    }
}

/// The "AI answers for Buff Others" switch: it never acts in the world itself. While the switch
/// is on and allowed, the bot's lines its keywords can't place go to Claude; the requests it makes
/// go out through the run controller, which gates each.
#[derive(Debug)]
pub struct AiAnswers {
    s: Shared,
    live: bool,
}

impl AiAnswers {
    pub(super) const fn new(s: Shared) -> Self {
        Self { s, live: false }
    }
}

impl<C: From<Command>> Activity<C> for AiAnswers {
    fn id(&self) -> &str {
        "buff-others-ai"
    }

    fn name(&self) -> &str {
        "AI answers for Buff Others"
    }

    fn priority(&self) -> Priority {
        Priority::Idle
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBotAi)
    }

    fn set_live(&mut self, live: bool) {
        let was = self.live;
        self.live = live;
        let mut s = self.s.borrow_mut();
        s.ai_live = live;
        if was && !live {
            s.with_bridge(|b, h| b.abandon(h));
            let now = s.now;
            s.update_desk(now);
        }
    }

    fn observe(&mut self, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        let now = view.now;
        for d in view
            .world
            .claude
            .iter()
            .filter(|d| d.feature == BotFeature::BuffBotAi)
        {
            s.with_bridge(|b, h| b.delivered(d, h, now));
        }
        if !view.world.claude.is_empty() {
            s.update_desk(now);
        }
    }

    fn requests(&mut self, now: Duration) -> Vec<Outgoing> {
        let mut s = self.s.borrow_mut();
        let out = s.with_bridge(|b, h| b.requests(h, now)).unwrap_or_default();
        if !out.is_empty() {
            s.update_desk(now);
        }
        out
    }

    fn request_refused(&mut self, id: u64, why: &str) {
        let mut s = self.s.borrow_mut();
        s.with_bridge(|b, h| b.refused(id, why, h));
        let now = s.now;
        s.update_desk(now);
    }

    fn want(&mut self, _: &View<'_>) -> Option<Want> {
        None
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        Step::Working
    }

    fn answered(&mut self, _: &Answer, _: &View<'_>) -> After {
        After::More
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        let d = s.ai.as_ref().map(Bridge::desk).unwrap_or_default();
        Report {
            settings: Some(row_line(&d)),
            notes: d.keywords_why.into_iter().collect(),
            ..Report::default()
        }
    }
}

/// The AI row's line: "Claude Haiku 5.5. Today 38 replies, 4 cents. Limit 1 dollar a day."
#[must_use]
pub fn row_line(d: &AiDesk) -> String {
    let replies = match d.replies_today {
        1 => "1 reply".to_owned(),
        n => format!("{n} replies"),
    };
    format!(
        "{}. Today {replies}, {}. Limit {} a day.",
        d.model, d.today, d.limit
    )
}

impl crate::ai::SpendKeeper for AiHandle {
    fn spend(&self) -> Spend {
        Self::spend(self)
    }

    fn restore_spend(&self, sp: Spend) {
        Self::restore_spend(self, sp);
    }
}

/// What the client keeps of Buff Others' AI: it tells it of the owner's key, sets its limits, and
/// reads and keeps what it spent.
#[derive(Debug, Clone)]
pub struct AiHandle {
    pub(super) s: Shared,
}

impl AiHandle {
    pub fn set_key(&self, k: KeyState) {
        let mut s = self.s.borrow_mut();
        if let Some(b) = s.ai.as_mut() {
            b.set_key(k);
        }
        let now = s.now;
        s.update_desk(now);
    }

    #[must_use]
    pub fn key(&self) -> KeyState {
        self.s
            .borrow()
            .ai
            .as_ref()
            .map_or_else(KeyState::default, Bridge::key)
    }

    #[must_use]
    pub fn settings(&self) -> AiSettings {
        self.s
            .borrow()
            .ai
            .as_ref()
            .map(|b| b.settings().clone())
            .unwrap_or_default()
    }

    pub fn set_settings(&self, a: AiSettings) {
        let mut s = self.s.borrow_mut();
        if let Some(b) = s.ai.as_mut() {
            b.set_settings(a);
        }
        let now = s.now;
        s.update_desk(now);
    }

    #[must_use]
    pub fn spend(&self) -> Spend {
        self.s
            .borrow()
            .ai
            .as_ref()
            .map(Bridge::spend)
            .unwrap_or_default()
    }

    pub fn restore_spend(&self, sp: Spend) {
        let mut s = self.s.borrow_mut();
        if let Some(b) = s.ai.as_mut() {
            b.restore(sp);
        }
        let now = s.now;
        s.update_desk(now);
    }

    #[must_use]
    pub fn desk(&self) -> AiDesk {
        self.s
            .borrow()
            .ai
            .as_ref()
            .map(Bridge::desk)
            .unwrap_or_default()
    }

    /// The conversation with `name` as it will be sent, for tests.
    #[must_use]
    pub fn conversation(&self, name: &str) -> Vec<Value> {
        self.s
            .borrow()
            .ai
            .as_ref()
            .and_then(|b| b.conversation(name).map(<[Value]>::to_vec))
            .unwrap_or_default()
    }

    /// Whether `name` was told the disclosure this session.
    #[must_use]
    pub fn disclosed(&self, name: &str) -> bool {
        self.s
            .borrow()
            .ai
            .as_ref()
            .is_some_and(|b| b.disclosed(name))
    }

    /// The instructions and profiles the bridge caches.
    #[must_use]
    pub fn system(&self) -> String {
        self.s.borrow().system()
    }
}
