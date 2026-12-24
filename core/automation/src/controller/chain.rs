//! What a switch brings on, and the meta's switch. Every switch stands on its own: a feature turns
//! on what it brings ([`BotFeature::brings`]), which stays on after it. The meta switches nothing
//! by being turned on; its lines switch features, choose its route and rest them.

use pyreal_plugin_api::{BotFeature, Gate, LogCat};

use super::Automation;
use crate::log::LineKind;
use crate::status::GateKind;
use crate::world::World;

/// The meta switched on: its name, the state it is in and the route it chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaSwitch {
    pub name: String,
    pub state: Option<String>,
    pub route: Option<String>,
}

/// What moves the character by itself: RynthAi's `EnableNavigation` is the one switch of them.
pub const NAVIGATION: [BotFeature; 3] = [
    BotFeature::CombatRoute,
    BotFeature::CombatRoam,
    BotFeature::Follow,
];

/// What the meta had turned on and what it rested.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaKept {
    pub on: Vec<BotFeature>,
    pub resting: Vec<BotFeature>,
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

    /// Why `f` is resting, as its row says it, while it rests.
    #[must_use]
    pub fn resting(&self, f: BotFeature) -> Option<&str> {
        self.resting.get(&f).map(String::as_str)
    }

    /// Whether the meta turned `f` on: it goes off with the meta.
    #[must_use]
    pub fn turned_on_by_meta(&self, f: BotFeature) -> bool {
        self.by_meta.contains(&f)
    }

    /// Why `f` can't be turned on by `by_player` because of what it needs, if it can't.
    pub(super) fn chain_refusal(
        &self,
        world: &W,
        f: BotFeature,
        by_player: bool,
    ) -> Option<String> {
        let now = self.clock.now();
        f.needs_allowed().iter().find_map(|k| {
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

    /// Turn on what `f` brings, each named in `f`'s line.
    pub(super) fn keep_on(&mut self, world: &mut W, f: BotFeature, by_player: bool) {
        for k in f.brings() {
            if self.on.contains(k) || self.leases.get(k).is_some_and(|l| l.runs) {
                continue;
            }
            let _ = self.switch_in(world, *k, true, by_player, true);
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
            return Some("This meta requires Auto-Combat, which the server blocks.".to_owned());
        }
        if self.on.contains(&c) {
            return None;
        }
        c.needs_allowed().iter().find_map(|k| {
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

    /// The player turns the meta `name` on or off. Turning it on switches nothing else: its own
    /// lines do. Turning it off puts back what those lines turned on and ends its rests. It counts
    /// as input.
    ///
    /// # Errors
    /// Why the meta can't be turned on here.
    pub fn set_meta(&mut self, world: &mut W, name: &str, on: bool) -> Result<(), String> {
        self.last_input = Some(self.clock.now());
        self.set_meta_by_timer(world, name, on)
    }

    /// [`Self::set_meta`] by the client's own timer (the Meta Manager). It does not count as
    /// input.
    ///
    /// # Errors
    /// Why the meta can't be turned on here.
    pub fn set_meta_by_timer(&mut self, world: &mut W, name: &str, on: bool) -> Result<(), String> {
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
            self.line_in(
                LogCat::Meta,
                LineKind::Refusal,
                &format!("The meta {name} was not turned on. {why}"),
            );
            return Err(why);
        }
        if self.on.is_empty() {
            self.run_started = Some(self.clock.now());
            self.stopped = None;
            self.hard = None;
            self.log_out_at = None;
        }
        self.meta = Some(MetaSwitch {
            name: name.to_owned(),
            state: None,
            route: None,
        });
        self.line_in(
            LogCat::Meta,
            LineKind::Note,
            &format!("The meta {name} was turned on."),
        );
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
        for f in std::mem::take(&mut self.by_meta) {
            let _ = self.switch_in(world, f, false, why.is_none(), true);
        }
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
        self.line_in(LogCat::Meta, LineKind::Note, &text);
    }

    /// A line of the meta's own for the log and the chat's Automation tab: "Meta: Went to state
    /// Sell because pack slots were at most 3."
    pub fn meta_note(&mut self, text: &str) {
        self.line_in(LogCat::Meta, LineKind::Note, &format!("Meta: {text}"));
    }

    /// What the meta switches now.
    pub(super) fn meta_kept(&self) -> MetaKept {
        MetaKept {
            on: self.by_meta.iter().copied().collect(),
            resting: self.resting.keys().copied().collect(),
        }
    }

    /// The meta, on again after a stop, has back what it had switched.
    pub fn meta_goes_on(&mut self, world: &mut W, kept: &MetaKept) {
        for f in &kept.on {
            let _ = self.meta_option(world, *f, true);
        }
        for f in &kept.resting {
            if self.on.contains(f) {
                let why = format!("{} turned {} off", self.meta_words(), doing(*f));
                self.rest(world, *f, why);
            }
        }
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
    /// `EnableNav` (Hunting a route) is all of navigation, see [`NAVIGATION`]. A feature a plugin
    /// holds is left to it.
    ///
    /// # Errors
    /// No meta is on, a plugin holds the feature, or Auto-Heal asked to rest.
    pub fn meta_option(&mut self, world: &mut W, f: BotFeature, on: bool) -> Result<(), String> {
        if self.meta.is_none() {
            return Err("No meta is on.".to_owned());
        }
        if f == BotFeature::CombatRoute {
            let moves: Vec<BotFeature> = NAVIGATION
                .into_iter()
                .filter(|m| self.on.contains(m))
                .collect();
            for m in &moves {
                self.meta_switch(world, *m, on)?;
            }
            if !moves.is_empty() {
                return Ok(());
            }
        }
        self.meta_switch(world, f, on)
    }

    /// The meta's own word for `f` (`/ra follow`): on as its option line, off for good, so
    /// `EnableNav` doesn't wake it.
    ///
    /// # Errors
    /// No meta is on, or a plugin holds the feature.
    pub fn meta_turn(&mut self, world: &mut W, f: BotFeature, on: bool) -> Result<(), String> {
        if self.meta.is_none() {
            return Err("No meta is on.".to_owned());
        }
        if on {
            return self.meta_switch(world, f, true);
        }
        let by = self.meta_words();
        self.meta_leased(f, false, &by)?;
        self.switch(world, f, false, false)
    }

    /// One feature rested, woken or switched on by the meta's option line.
    fn meta_switch(&mut self, world: &mut W, f: BotFeature, on: bool) -> Result<(), String> {
        let by = self.meta_words();
        self.meta_leased(f, on, &by)?;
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
            self.by_meta.insert(f);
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

    /// The meta chose a route to walk (`None`: it stopped its route). Hunting a route is turned
    /// on for it, or rests while it walks none.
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
                self.meta_leased(r, true, &by)?;
                if self.resting.remove(&r).is_some() {
                    self.line(
                        LineKind::Note,
                        &format!("{} works again for {by}.", r.name()),
                    );
                }
                if !self.on.contains(&r) {
                    // A route and an area aren't walked at once.
                    if self.on.contains(&BotFeature::CombatRoam) {
                        let _ = self.switch(world, BotFeature::CombatRoam, false, false);
                    }
                    self.switch(world, r, true, false)?;
                    self.by_meta.insert(r);
                }
                self.detail(LineKind::Note, &format!("{by} walks the route {name}."));
            }
        }
        Ok(())
    }

    /// The meta's switch of `f` refused while a plugin runs it, or turned it on and the meta
    /// would rest it.
    fn meta_leased(&mut self, f: BotFeature, on: bool, by: &str) -> Result<(), String> {
        let Some(l) = self.leases.get(&f).filter(|l| l.runs || !on) else {
            return Ok(());
        };
        let why = Self::held_by(f, l);
        let asked = if on { "on" } else { "off" };
        self.line(
            LineKind::Refusal,
            &format!("{by} asked to turn {} {asked}. {why}", f.name()),
        );
        Err(why)
    }

    /// `f` rests: its switch stays on, its activities stop until it wakes.
    fn rest(&mut self, world: &mut W, f: BotFeature, why: String) {
        self.line(LineKind::Note, &format!("{} rests: {why}.", f.name()));
        self.resting.insert(f, format!("Resting: {why}."));
        self.drop_feature(world, f, &crate::activity::ActivityState::Idle);
    }

    /// The strictest gate of `f` and what it needs, as the policy stands at the last tick.
    #[must_use]
    pub fn chain_gate(&self, f: BotFeature) -> GateKind {
        std::iter::once(f)
            .chain(f.needs_allowed().iter().copied())
            .map(|k| self.gates.get(&k).map_or(GateKind::Allowed, GateKind::of))
            .max_by_key(|g| strictness(*g))
            .unwrap_or(GateKind::Allowed)
    }
}
