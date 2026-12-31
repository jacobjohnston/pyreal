//! `/ra follow` (`HandleFollowCommand`) and the Navigation window's Follow: whom Follow and Assist
//! follows, by the fellowship or by name, and RynthAi's one navigation switch (`EnableNav`).

use pyreal_automation::NAVIGATION;
use pyreal_plugin_api::{BotFeature, LogCat};
use pyreal_primitives::ObjectId;

use super::{Ask, Native};
use crate::trace::cat_log;
use crate::HookFrame;

/// What `/ra follow` and what follows it ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FollowAsk {
    /// Alone: on for the fellowship's leader, or off.
    Toggle,
    /// `on` and `leader`.
    Leader,
    /// `<name>`: the player or creature nearby of that name, else with it in its name.
    Named(String),
    Off,
    Status,
}

impl FollowAsk {
    /// The words after `/ra follow`.
    #[must_use]
    pub fn read(words: &[String]) -> Self {
        let first = words.first().map(|w| w.to_ascii_lowercase());
        match first.as_deref() {
            None => Self::Toggle,
            Some("on" | "leader") => Self::Leader,
            Some("off") => Self::Off,
            Some("status") => Self::Status,
            Some(_) => Self::Named(words.join(" ").trim_matches('"').trim().to_owned()),
        }
    }
}

/// Whom `/ra follow` has Follow and Assist follow, beside its settings.
#[derive(Debug, Default)]
pub(crate) struct Following {
    pub(super) asks: Vec<(FollowAsk, bool)>,
    /// The leader's object, for one of several with its name.
    id: Option<u32>,
    /// The leader the player's settings name, while a meta's is followed.
    kept: Option<Option<String>>,
    /// What moved the character when the player turned `EnableNav` off.
    rested: Vec<BotFeature>,
}

/// One the character can follow: a player or a creature here, not a corpse and not itself.
fn followed<'a>(frame: &'a HookFrame<'_>, id: ObjectId) -> Option<&'a str> {
    let w = frame.world.weenie(id)?;
    let can = (w.is_player() || w.is_creature()) && !w.is_corpse();
    (can && Some(id) != frame.world.player && frame.places.object(id).is_some())
        .then(|| w.pwd.name.trim())
}

/// The one named `name` nearby, else one with it in its name (`HandleFollowCommand`).
fn named<'a>(frame: &'a HookFrame<'_>, name: &str) -> Option<(ObjectId, &'a str)> {
    let near = || {
        let ids = frame.world.tables.weenies.keys();
        ids.into_iter()
            .filter_map(|id| followed(frame, id).map(|n| (id, n)))
    };
    let part = name.to_lowercase();
    near()
        .find(|(_, n)| n.eq_ignore_ascii_case(name))
        .or_else(|| near().find(|(_, n)| n.to_lowercase().contains(&part)))
}

impl Native {
    /// Follow asked by the player, or by the meta running (`by_meta`), for the next frame, which
    /// knows who is near.
    pub fn follow(&mut self, ask: FollowAsk, by_meta: bool) {
        let by_meta = by_meta && self.engine.meta().is_some();
        self.following.asks.push((ask, by_meta));
    }

    /// The Navigation window's Follow: it stops hunting an area and carries on a paused run.
    pub(super) fn nav_panel_follow(&mut self, who: FollowAsk) {
        if who != FollowAsk::Off {
            if self.engine.is_on(BotFeature::CombatRoam) {
                self.asks.push(Ask::Switch(BotFeature::CombatRoam, false));
            }
            if matches!(self.engine.phase(), pyreal_automation::Phase::Paused { .. }) {
                self.asks.push(Ask::Resume);
            }
        }
        self.follow(who, false);
    }

    /// What Follow is doing, while it is on.
    #[must_use]
    pub fn follow_doing(&self) -> Option<String> {
        let s = self.engine.status();
        let r = s.feature(BotFeature::Follow).filter(|r| r.on)?;
        Some(
            r.resting
                .clone()
                .or_else(|| r.report.doing.clone())
                .unwrap_or_default(),
        )
    }

    pub(super) fn follow_step(&mut self, frame: &HookFrame<'_>) {
        // What a meta followed goes with its Follow.
        if self.following.asks.is_empty() && !self.engine.is_on(BotFeature::Follow) {
            if let Some(kept) = self.following.kept.take() {
                self.set_leader(kept, None);
            }
        }
        for (ask, by_meta) in std::mem::take(&mut self.following.asks) {
            let said = self.follow_ask(&ask, by_meta, frame);
            let line = said.unwrap_or_else(|why| why);
            if by_meta {
                self.engine.meta_note(&line);
            } else {
                self.world.told.push(line);
            }
        }
    }

    fn follow_ask(
        &mut self,
        ask: &FollowAsk,
        by_meta: bool,
        frame: &HookFrame<'_>,
    ) -> Result<String, String> {
        let f = BotFeature::Follow;
        let on = self.engine.is_on(f) && self.engine.resting(f).is_none();
        let (leader, id) = match ask {
            FollowAsk::Status => return Ok(self.follow_status()),
            FollowAsk::Off => {
                self.follow_switch(false, by_meta)?;
                return Ok("Follow is now off.".to_owned());
            }
            FollowAsk::Toggle if on => {
                self.follow_switch(false, by_meta)?;
                return Ok("Follow is now off.".to_owned());
            }
            FollowAsk::Toggle | FollowAsk::Leader => (None, None),
            FollowAsk::Named(name) => {
                let (id, n) = named(frame, name).ok_or_else(|| {
                    format!(
                        "No nearby player named {name} was found. Usage: /ra follow [on|off|status|<name>]"
                    )
                })?;
                (Some(n.to_owned()), Some(id.0))
            }
        };
        if !by_meta {
            self.following.kept = None;
            self.keep_leader(leader.as_deref());
        } else if self.following.kept.is_none() {
            self.following.kept = Some(self.follow.leader.clone());
        }
        self.set_leader(leader.clone(), id);
        self.follow_switch(true, by_meta)?;
        let mut said = match leader {
            Some(n) => format!("Follow enabled. Following {n}."),
            None => "Follow enabled. Following the fellowship leader.".to_owned(),
        };
        if frame.view.fellowship().is_none() && id.is_none() {
            said.push_str(" You are not in a fellowship.");
        }
        if matches!(self.engine.phase(), pyreal_automation::Phase::Paused { .. }) {
            said.push_str(" Automation is paused. Resume automation to begin moving.");
        }
        Ok(said)
    }

    /// Follow and Assist on or off, for the player or for the meta.
    fn follow_switch(&mut self, on: bool, by_meta: bool) -> Result<(), String> {
        let f = BotFeature::Follow;
        if on {
            self.end_rounds();
        }
        if by_meta {
            return self.engine.meta_turn(&mut self.world, f, on);
        }
        if on && !self.engine.is_allowed() {
            return Err(pyreal_automation::AUTOMATIONS_OFF.to_owned());
        }
        if on {
            if let Some(why) = self.refusal(f) {
                return Err(why);
            }
        }
        self.carry_ask(Ask::Switch(f, on));
        Ok(())
    }

    /// `/ra follow status`.
    fn follow_status(&self) -> String {
        match self.follow_doing() {
            None => "Follow is off.".to_owned(),
            Some(doing) => format!("Follow is on. {doing}").trim().to_owned(),
        }
    }

    /// Whom to follow, in force: a character by name, else the fellowship's leader.
    fn set_leader(&mut self, leader: Option<String>, id: Option<u32>) {
        let name = leader.clone().unwrap_or_default();
        let _ = self.engine.set_option(BotFeature::Follow, "leader", &name);
        self.follow.leader = leader;
        self.following.id = id;
    }

    /// Whether the leader is healed and buffed too, in force and kept.
    ///
    /// # Errors
    /// The setting could not be kept.
    pub(super) fn set_assist(&mut self, on: bool) -> Result<(), String> {
        let word = if on { "yes" } else { "no" };
        self.engine.set_option(BotFeature::Follow, "assist", word)?;
        self.follow.assist = on;
        self.keep_follow("assist", Some(on.into()))
    }

    /// The player's own leader, kept in `follow.toml`.
    fn keep_leader(&mut self, leader: Option<&str>) {
        if let Err(e) = self.keep_follow("leader", leader.map(toml::Value::from)) {
            cat_log!(
                warn,
                "automation",
                LogCat::General,
                "The leader followed could not be kept: {e}"
            );
        }
    }

    /// `key` of `follow.toml` written, or taken out.
    fn keep_follow(&mut self, key: &str, value: Option<toml::Value>) -> Result<(), String> {
        let mut doc: toml::Table = self
            .doc
            .feature_text("follow.toml")
            .parse()
            .unwrap_or_default();
        if doc.get(key) == value.as_ref() {
            return Ok(());
        }
        match value {
            Some(v) => doc.insert(key.into(), v),
            None => doc.remove(key),
        };
        self.doc.set_feature_text("follow.toml", &doc.to_string())?;
        self.save().map_err(|e| e.to_string())
    }

    /// The leader named, for the party when it is neither a fellow nor another of the player's.
    pub(super) fn named_leader(&self, frame: &HookFrame<'_>) -> Option<pyreal_automation::Mate> {
        let name = self.follow.leader.as_deref()?;
        let is = |id: &ObjectId| followed(frame, *id).is_some_and(|n| n.eq_ignore_ascii_case(name));
        let id = self
            .following
            .id
            .map(ObjectId)
            .filter(is)
            .or_else(|| frame.world.tables.weenies.keys().into_iter().find(is))?;
        Some(pyreal_automation::Mate {
            name: name.to_owned(),
            id: Some(id.0),
            ..pyreal_automation::Mate::default()
        })
    }

    /// Follow goes off for another way to move the player starts.
    pub(super) fn follow_gives_way(&mut self) {
        if self.engine.is_on(BotFeature::Follow) {
            self.asks.push(Ask::Switch(BotFeature::Follow, false));
        }
    }

    /// A dungeon's patrol, hunt or explore ended, for Follow to lead.
    pub(super) fn end_rounds(&mut self) {
        let rounds = self.where_to_hunt.patrol
            || self.dun_patrol.is_starting()
            || self.dun_patrol.is_active()
            || self.dun_explore.is_active()
            || self.dun_hunt.is_busy()
            || self.dun_hunt.follows()
            || self.camp.is_on()
            || self.camp.waits();
        if rounds {
            self.stop_patrols("Follow was turned on");
            self.carry_ask(Ask::EndNavigation);
        }
    }

    /// RynthAi's `EnableNavigation`, set by the player: whatever moves the character stops and
    /// goes on again, the route and the leader kept.
    pub(super) fn switch_navigation(&mut self, on: bool) {
        let moving: Vec<BotFeature> = NAVIGATION
            .into_iter()
            .filter(|f| self.engine.is_on(*f))
            .collect();
        if !on {
            for f in &moving {
                self.carry_ask(Ask::Switch(*f, false));
            }
            if !moving.is_empty() {
                self.following.rested = moving;
            }
            return;
        }
        let rested = std::mem::take(&mut self.following.rested);
        if !moving.is_empty() {
            return;
        }
        if rested.is_empty() {
            self.carry_ask(Ask::Switch(BotFeature::CombatRoute, true));
        }
        for f in rested {
            self.carry_ask(Ask::Switch(f, true));
        }
    }

    /// Whether anything moves the character now: `EnableNav` as a meta reads it.
    pub(super) fn navigation_on(&self) -> bool {
        NAVIGATION
            .iter()
            .any(|f| self.engine.is_on(*f) && self.engine.resting(*f).is_none())
    }
}
