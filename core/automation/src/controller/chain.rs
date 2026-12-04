//! What a switch keeps on, and the meta's switch: a feature turns on what it needs
//! ([`BotFeature::keeps`]) and locks it on while it runs; turning it off puts back only what it
//! turned on. The meta keeps Auto-Combat on, chooses its route, and rests features with its option
//! lines instead of switching them. A chain is as strict as its strictest part.

use pyreal_plugin_api::{BotFeature, Gate};

use super::Automation;
use crate::log::LineKind;
use crate::status::GateKind;
use crate::world::World;

/// What keeps a feature on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeper {
    /// The meta's switch.
    Meta,
    Feature(BotFeature),
}

impl Keeper {
    /// The keeper as a row names it: "for Auto-Combat", "for the meta".
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Meta => "the meta",
            Self::Feature(f) => f.name(),
        }
    }

    /// Why the player can't turn a kept feature off.
    #[must_use]
    pub fn lock_sentence(self) -> String {
        match self {
            Self::Meta => "The meta keeps this on. Turn the meta off first.".to_owned(),
            Self::Feature(f) => format!("{} keeps this on. Turn {} off first.", f.name(), f.name()),
        }
    }
}

/// The meta switched on: its name, the state it is in and the route it chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaSwitch {
    pub name: String,
    pub state: Option<String>,
    pub route: Option<String>,
}

/// What a feature does, for a rest's sentence: "turned fighting off".
const fn doing(f: BotFeature) -> &'static str {
    match f {
        BotFeature::Combat => "fighting",
        BotFeature::Loot => "looting",
        BotFeature::SelfBuff => "buffing",
        BotFeature::Vitals => "healing",
        BotFeature::CombatRoute => "the route",
        BotFeature::Follow => "following",
        BotFeature::VendorTrip => "selling",
        _ => "it",
    }
}

/// Features for a sentence, in the order given: "A", "A and B", "A, B and C".
pub(super) fn listed(v: &[BotFeature]) -> String {
    let v: Vec<&str> = v.iter().map(|f| f.name()).collect();
    match v.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// How strict a gate is, the strictest highest.
pub(crate) const fn strictness(g: GateKind) -> u8 {
    match g {
        GateKind::Allowed => 0,
        GateKind::AtTheKeyboard => 1,
        GateKind::NotAllowed => 2,
    }
}

impl<W: World> Automation<W> {
    /// The meta switched on, if one is.
    #[must_use]
    pub fn meta(&self) -> Option<&MetaSwitch> {
        self.meta.as_ref()
    }

    /// What keeps `f` locked on now, if anything: the meta keeps Auto-Combat and the route it
    /// walks, and a feature that is on keeps what it keeps.
    #[must_use]
    pub fn kept_for(&self, f: BotFeature) -> Option<Keeper> {
        if let Some(m) = &self.meta {
            if f == BotFeature::Combat || (f == BotFeature::CombatRoute && m.route.is_some()) {
                return Some(Keeper::Meta);
            }
        }
        self.on
            .iter()
            .find(|k| k.keeps().contains(&f))
            .map(|k| Keeper::Feature(*k))
    }

    /// What turned `f` on, where a keeper did: it goes off with that keeper.
    #[must_use]
    pub fn kept_by(&self, f: BotFeature) -> Option<Keeper> {
        self.kept_by.get(&f).copied()
    }

    /// Why `f` is resting, as its row says it, while it rests.
    #[must_use]
    pub fn resting(&self, f: BotFeature) -> Option<&str> {
        self.resting.get(&f).map(String::as_str)
    }

    /// Whether `f` stays on only because of the meta, which turned it on.
    pub(crate) fn turned_on_by_meta(&self, f: BotFeature) -> bool {
        self.kept_by.get(&f) == Some(&Keeper::Meta)
    }

    /// Why `f` can't be turned on by `by_player` because of what it keeps, if it can't.
    pub(super) fn chain_refusal(
        &self,
        world: &W,
        f: BotFeature,
        by_player: bool,
    ) -> Option<String> {
        let now = self.clock.now();
        f.keeps().iter().find_map(|k| {
            if self.on.contains(k) || self.leases.get(k).is_some_and(|l| l.runs) {
                return None;
            }
            let g = self.gate_now(world, *k, None, self.player_killer);
            let away = matches!(g, Gate::AtTheKeyboard { .. })
                && !by_player
                && !self.attended(world.policy(), now);
            (g.is_refused() || away).then(|| {
                format!(
                    "{} needs {}, which this server doesn't allow.",
                    f.name(),
                    k.name()
                )
            })
        })
    }

    /// Turn on what `f` keeps, each recorded as kept by `f`.
    pub(super) fn keep_on(&mut self, world: &mut W, f: BotFeature, by_player: bool) {
        for k in f.keeps() {
            if self.on.contains(k) || self.leases.get(k).is_some_and(|l| l.runs) {
                continue;
            }
            let _ = self.switch_kept(world, *k, true, by_player, Some(Keeper::Feature(f)));
        }
    }

    /// Turn off what `keeper` turned on.
    pub(super) fn let_go_kept(&mut self, world: &mut W, keeper: Keeper, by_player: bool) {
        let kept: Vec<BotFeature> = self
            .kept_by
            .iter()
            .filter(|(_, k)| **k == keeper)
            .map(|(f, _)| *f)
            .collect();
        for f in kept {
            self.kept_by.remove(&f);
            let _ = self.switch_kept(world, f, false, by_player, Some(keeper));
        }
    }

    /// Why the meta can't be turned on here: its chain is as strict as its strictest part.
    fn meta_refusal(&self, world: &W) -> Option<String> {
        if !self.allowed {
            return Some(super::AUTOMATIONS_OFF.to_owned());
        }
        let c = BotFeature::Combat;
        if let Some(l) = self.leases.get(&c).filter(|l| l.runs) {
            return Some(format!("{} is run by {} now.", c.name(), l.name));
        }
        if self
            .gate_now(world, c, None, self.player_killer)
            .is_refused()
        {
            return Some("The meta needs Auto-Combat, which this server doesn't allow.".to_owned());
        }
        if self.on.contains(&c) {
            return None;
        }
        c.keeps().iter().find_map(|k| {
            let runs = self.on.contains(k) || self.leases.get(k).is_some_and(|l| l.runs);
            (!runs
                && self
                    .gate_now(world, *k, None, self.player_killer)
                    .is_refused())
            .then(|| {
                format!(
                    "The meta needs Auto-Combat, which needs {}. This server doesn't allow {}.",
                    k.name(),
                    k.name()
                )
            })
        })
    }

    /// The player turns the meta `name` on or off. Turning it on turns on Auto-Combat, and with
    /// it Auto-Heal and Auto-Buff; turning it off puts back only what it turned on and ends its
    /// rests. It counts as input.
    ///
    /// # Errors
    /// Why the meta can't be turned on here.
    pub fn set_meta(&mut self, world: &mut W, name: &str, on: bool) -> Result<(), String> {
        self.last_input = Some(self.clock.now());
        if !on {
            self.meta_off(world, None);
            return Ok(());
        }
        match &self.meta {
            Some(m) if m.name == name => return Ok(()),
            Some(_) => self.meta_off(world, None),
            None => {}
        }
        if let Some(why) = self.meta_refusal(world) {
            self.line(
                LineKind::Refusal,
                &format!("The meta {name} was not turned on. {why}"),
            );
            return Err(why);
        }
        if self.on.contains(&BotFeature::CombatRoam) {
            let _ = self.switch(world, BotFeature::CombatRoam, false, true);
        }
        let mark = self.joined.len();
        if self.on.contains(&BotFeature::Combat) {
            self.keep_on(world, BotFeature::Combat, true);
        } else if let Err(why) =
            self.switch_kept(world, BotFeature::Combat, true, true, Some(Keeper::Meta))
        {
            self.joined.truncate(mark);
            self.line(
                LineKind::Refusal,
                &format!("The meta {name} was not turned on. {why}"),
            );
            return Err(why);
        }
        let with = self.joined.split_off(mark);
        self.meta = Some(MetaSwitch {
            name: name.to_owned(),
            state: None,
            route: None,
        });
        let text = if with.is_empty() {
            format!("The meta {name} was turned on.")
        } else {
            format!("The meta {name} was turned on, with {}.", listed(&with))
        };
        self.line(LineKind::Note, &text);
        Ok(())
    }

    /// The meta goes off: what it turned on goes off, its rests end. `why` says what turned it
    /// off when the player didn't.
    pub(super) fn meta_off(&mut self, world: &mut W, why: Option<&str>) {
        let Some(m) = self.meta.take() else {
            return;
        };
        self.resting.clear();
        let mark = self.joined.len();
        self.let_go_kept(world, Keeper::Meta, why.is_none());
        let with = self.joined.split_off(mark);
        let mut text = if with.is_empty() {
            format!("The meta {} was turned off.", m.name)
        } else {
            format!(
                "The meta {} was turned off, with {}.",
                m.name,
                listed(&with)
            )
        };
        if let Some(w) = why {
            text = format!("{text} {w}");
        }
        self.line(LineKind::Note, &text);
    }

    /// A line of the meta's own for the log and the chat's Automation tab: "Meta: Went to state
    /// Sell because pack slots were at most 3."
    pub fn meta_note(&mut self, text: &str) {
        self.line(LineKind::Note, &format!("Meta: {text}"));
    }

    /// The meta is in `state` now: its rests and switches name it.
    pub fn meta_state(&mut self, state: &str) {
        if let Some(m) = &mut self.meta {
            m.state = Some(state.to_owned());
        }
    }

    /// "the meta's state Sell" or "the meta".
    fn meta_words(&self) -> String {
        match self.meta.as_ref().and_then(|m| m.state.as_deref()) {
            Some(s) => format!("the meta's state {s}"),
            None => "the meta".to_owned(),
        }
    }

    /// A meta's option line (`EnableCombat`, `EnableBuffing`, `EnableLooting`, `EnableNav`) while
    /// the meta is on: off rests a feature that is on, on wakes it. A free feature that is off is
    /// switched on, and goes off with the meta. Auto-Heal never rests while Auto-Combat is on.
    /// `EnableNav` rests the meta's route when it walks one.
    ///
    /// # Errors
    /// No meta is on, or Auto-Heal asked to rest.
    pub fn meta_option(&mut self, world: &mut W, f: BotFeature, on: bool) -> Result<(), String> {
        if self.meta.is_none() {
            return Err("No meta is on.".to_owned());
        }
        let f = if f == BotFeature::Follow
            && !self.on.contains(&BotFeature::Follow)
            && self.on.contains(&BotFeature::CombatRoute)
        {
            BotFeature::CombatRoute
        } else {
            f
        };
        let by = self.meta_words();
        if on {
            if self.resting.remove(&f).is_some() {
                self.line(
                    LineKind::Note,
                    &format!("{} works again for {by}.", f.name()),
                );
                return Ok(());
            }
            if self.on.contains(&f) {
                return Ok(());
            }
            self.switch(world, f, true, false)?;
            self.kept_by.entry(f).or_insert(Keeper::Meta);
            self.line(LineKind::Note, &format!("{by} turned {} on.", f.name()));
            return Ok(());
        }
        if !self.on.contains(&f) || self.resting.contains_key(&f) {
            return Ok(());
        }
        if f == BotFeature::Vitals && self.on.contains(&BotFeature::Combat) {
            let why = "Auto-Heal never rests while Auto-Combat is on.".to_owned();
            self.line(
                LineKind::Refusal,
                &format!("{by} asked Auto-Heal to rest. {why}"),
            );
            return Err(why);
        }
        self.rest(world, f, format!("{by} turned {} off", doing(f)));
        Ok(())
    }

    /// The meta chose a route to walk (`None`: it stopped its route). Hunting a route is kept on
    /// for it, or rests while it walks none.
    ///
    /// # Errors
    /// No meta is on, or hunting a route couldn't be turned on.
    pub fn meta_route(&mut self, world: &mut W, route: Option<&str>) -> Result<(), String> {
        let Some(m) = &mut self.meta else {
            return Err("No meta is on.".to_owned());
        };
        m.route = route.map(str::to_owned);
        let r = BotFeature::CombatRoute;
        let by = self.meta_words();
        match route {
            None => {
                if self.on.contains(&r) && !self.resting.contains_key(&r) {
                    self.rest(world, r, format!("{by} stopped the route"));
                }
            }
            Some(name) => {
                if self.resting.remove(&r).is_some() {
                    self.line(
                        LineKind::Note,
                        &format!("{} works again for {by}.", r.name()),
                    );
                }
                if !self.on.contains(&r) {
                    self.switch(world, r, true, false)?;
                    self.kept_by.insert(r, Keeper::Meta);
                }
                self.detail(LineKind::Note, &format!("{by} walks the route {name}."));
            }
        }
        Ok(())
    }

    /// `f` rests: its switch stays on, its activities stop until it wakes.
    fn rest(&mut self, world: &mut W, f: BotFeature, why: String) {
        self.line(LineKind::Note, &format!("{} rests: {why}.", f.name()));
        self.resting.insert(f, format!("Resting: {why}."));
        self.drop_feature(world, f, &crate::activity::ActivityState::Idle);
    }

    /// The strictest gate of `f` and what it keeps, as the policy stands at the last tick.
    #[must_use]
    pub fn chain_gate(&self, f: BotFeature) -> GateKind {
        std::iter::once(f)
            .chain(f.keeps().iter().copied())
            .map(|k| self.gates.get(&k).map_or(GateKind::Allowed, GateKind::of))
            .max_by_key(|g| strictness(*g))
            .unwrap_or(GateKind::Allowed)
    }
}
