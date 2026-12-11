//! The control lease: a plugin takes an activity to run itself, or switches native features on and
//! off, with one holder per activity, every step through the policy gate.
//!
//! A plugin that takes an activity holds it until it lets go, unloads or stops, the world's policy
//! refuses it, or the player stops everything; the native feature can't be turned on meanwhile. A
//! plugin that switches a native feature on drives it: another plugin can't take it, the player
//! can still turn it off or take it over, and it goes off when the plugin goes. The plugin's own
//! actions in the activity's domains pass the feature's gate as well as their domain's, and wait
//! while the run is paused or the player has the controls.
//!
//! A plugin's automated action waits too in a domain a feature of the client's own works in
//! while that feature is on and not the plugin's ([`Automation::plugin_wait`]).

use pyreal_plugin_api::{AutoDomain, BotFeature, Gate};

use super::Automation;
use crate::log::LineKind;
use crate::world::World;

/// Who holds an activity besides the player's own switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    /// The plugin's id.
    pub plugin: String,
    /// Its name for the player.
    pub name: String,
    /// It runs the activity itself (`true`), or drives the native feature it switched on.
    pub runs: bool,
    /// What it says it is doing, for an activity it runs.
    pub doing: Option<String>,
}

/// A lease that ended without the plugin letting go, for the host to tell it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseNews {
    pub plugin: String,
    pub feature: BotFeature,
    pub why: String,
}

impl<W: World> Automation<W> {
    /// Who holds `f` besides the player, if anyone.
    #[must_use]
    pub fn lease(&self, f: BotFeature) -> Option<&Lease> {
        self.leases.get(&f)
    }

    pub(super) fn held_by(f: BotFeature, l: &Lease) -> String {
        if l.runs {
            format!("{} is run by {} now.", f.name(), l.name)
        } else {
            format!("{} was turned on by {}.", f.name(), l.name)
        }
    }

    /// The gate's refusal of `f` now, counting an attended feature while the player is away.
    fn lease_refusal(
        &self,
        world: &W,
        f: BotFeature,
        domain: Option<AutoDomain>,
    ) -> Option<String> {
        if !self.allowed {
            return Some(super::AUTOMATIONS_OFF.to_owned());
        }
        let g = self.gate_now(world, f, domain, self.player_killer);
        let away = matches!(g, Gate::AtTheKeyboard { .. })
            && !self.attended(world.policy(), self.clock.now());
        (g.is_refused() || away).then(|| g.sentence().unwrap_or_default())
    }

    /// Plugin `plugin` (named `name`) takes `f` to run itself.
    ///
    /// # Errors
    /// Why not: the policy's sentence, the native feature is on, or another plugin holds it.
    pub fn take(
        &mut self,
        world: &W,
        plugin: &str,
        name: &str,
        f: BotFeature,
    ) -> Result<(), String> {
        if let Some(l) = self.leases.get(&f) {
            if l.plugin == plugin && l.runs {
                return Ok(());
            }
            return Err(Self::held_by(f, l));
        }
        if self.on.contains(&f) {
            return Err(format!(
                "{} is already on. The player switched it on.",
                f.name()
            ));
        }
        if let Some(why) = self.lease_refusal(world, f, None) {
            self.line(
                LineKind::Refusal,
                &format!("{name} could not take {}. {why}", f.name()),
            );
            return Err(why);
        }
        self.leases.insert(
            f,
            Lease {
                plugin: plugin.to_owned(),
                name: name.to_owned(),
                runs: true,
                doing: None,
            },
        );
        self.line(LineKind::Note, &format!("{name} took {}.", f.name()));
        Ok(())
    }

    /// Plugin `plugin` lets go of `f`: an activity it ran ends, a native feature it drove goes
    /// off. Whether it held it.
    pub fn release(&mut self, world: &mut W, plugin: &str, f: BotFeature) -> bool {
        let Some(l) = self.leases.get(&f).filter(|l| l.plugin == plugin).cloned() else {
            return false;
        };
        self.leases.remove(&f);
        if l.runs {
            self.line(
                LineKind::Note,
                &format!("{} let go of {}.", l.name, f.name()),
            );
        } else if self.switch(world, f, false, false).is_ok() {
            self.line(
                LineKind::Note,
                &format!("{} turned {} off.", l.name, f.name()),
            );
        }
        true
    }

    /// Plugin `plugin` stopped or unloaded: everything it held is let go.
    pub fn release_plugin(&mut self, world: &mut W, plugin: &str) {
        let held: Vec<BotFeature> = self
            .leases
            .iter()
            .filter(|(_, l)| l.plugin == plugin)
            .map(|(f, _)| *f)
            .collect();
        for f in held {
            self.release(world, plugin, f);
        }
    }

    /// Plugin `plugin` (named `name`) switches the native feature `f` on or off.
    ///
    /// # Errors
    /// Why not: the policy's sentence, or another holder.
    pub fn switch_by(
        &mut self,
        world: &mut W,
        plugin: &str,
        name: &str,
        f: BotFeature,
        on: bool,
    ) -> Result<(), String> {
        if let Some(l) = self.leases.get(&f) {
            if l.runs || l.plugin != plugin {
                return Err(Self::held_by(f, l));
            }
        }
        if !on {
            self.leases.remove(&f);
            if self.on.contains(&f) {
                self.switch(world, f, false, false)?;
                self.line(LineKind::Note, &format!("{name} turned {} off.", f.name()));
            }
            return Ok(());
        }
        if self.on.contains(&f) {
            // The player's own switch is on already: it stays theirs.
            return Ok(());
        }
        if let Some(why) = self.lease_refusal(world, f, None) {
            self.line(
                LineKind::Refusal,
                &format!("{name} could not turn {} on. {why}", f.name()),
            );
            return Err(why);
        }
        self.switch(world, f, true, false)?;
        self.leases.insert(
            f,
            Lease {
                plugin: plugin.to_owned(),
                name: name.to_owned(),
                runs: false,
                doing: None,
            },
        );
        self.line(LineKind::Note, &format!("{name} turned {} on.", f.name()));
        Ok(())
    }

    /// What plugin `plugin` says it is doing with the activity `f` it runs.
    ///
    /// # Errors
    /// It does not run `f`.
    pub fn publish(
        &mut self,
        plugin: &str,
        f: BotFeature,
        doing: Option<String>,
    ) -> Result<(), String> {
        match self.leases.get_mut(&f) {
            Some(l) if l.plugin == plugin && l.runs => {
                l.doing = doing;
                Ok(())
            }
            _ => Err(format!("This plugin does not run {}.", f.name())),
        }
    }

    /// The gate on an action in `domain` by plugin `plugin`: the refusal of the first activity it
    /// runs that acts in that domain, if the policy refuses it now.
    #[must_use]
    pub fn lease_gate(&self, world: &W, plugin: &str, domain: AutoDomain) -> Option<String> {
        self.leases
            .iter()
            .filter(|(f, l)| l.plugin == plugin && l.runs && f.domains().contains(&domain))
            .find_map(|(f, _)| self.lease_refusal(world, *f, Some(domain)))
    }

    /// Why plugin `plugin`'s automated action in `domain` can't go now, as its failure:
    /// `automation_running` while a feature of the client's own that works in the domain is on
    /// and not the plugin's; for a plugin holding an activity in the domain, `automation_paused`
    /// while the run is paused, and `player_moving` while the player has the controls and the
    /// action `yields` to them (a movement, cast, attack or stance change).
    #[must_use]
    pub fn plugin_wait(
        &self,
        plugin: &str,
        domain: AutoDomain,
        yields: bool,
    ) -> Option<&'static str> {
        let mine = |f: &BotFeature| self.leases.get(f).is_some_and(|l| l.plugin == plugin);
        if self
            .on
            .iter()
            .any(|f| !mine(f) && !self.resting.contains_key(f) && works_in(*f).contains(&domain))
        {
            return Some("automation_running");
        }
        let holds = self
            .leases
            .iter()
            .any(|(f, l)| l.plugin == plugin && f.domains().contains(&domain));
        if !holds {
            None
        } else if self.paused.is_some() {
            Some("automation_paused")
        } else if yields && self.controls_at.is_some() {
            Some("player_moving")
        } else {
            None
        }
    }

    /// Plugins holding an activity whose actions stopped since the last call: the run was paused
    /// or stopped.
    pub fn take_lease_stops(&mut self) -> Vec<String> {
        std::mem::take(&mut self.lease_stops)
    }

    /// Every plugin holding an activity is stopped with the run.
    pub(super) fn stop_lease_holders(&mut self) {
        for l in self.leases.values() {
            if !self.lease_stops.contains(&l.plugin) {
                self.lease_stops.push(l.plugin.clone());
            }
        }
    }

    /// Leases that ended since the last call without their plugin letting go.
    pub fn take_lease_news(&mut self) -> Vec<LeaseNews> {
        std::mem::take(&mut self.lease_news)
    }

    /// A lease ends for `why`, and its plugin is told.
    pub(super) fn revoke(&mut self, f: BotFeature, why: &str) {
        if let Some(l) = self.leases.remove(&f) {
            self.lease_news.push(LeaseNews {
                plugin: l.plugin,
                feature: f,
                why: why.to_owned(),
            });
        }
    }

    /// Every lease a plugin runs, checked against the policy: a refused one ends.
    pub(super) fn check_leases(&mut self, world: &mut W) {
        let refused: Vec<(BotFeature, String, String)> = self
            .leases
            .iter()
            .filter(|(_, l)| l.runs)
            .filter_map(|(f, l)| {
                let g = self.gate_now(world, *f, None, self.player_killer);
                g.is_refused()
                    .then(|| (*f, l.name.clone(), g.sentence().unwrap_or_default()))
            })
            .collect();
        for (f, name, sentence) in refused {
            self.revoke(f, &sentence);
            let text = format!("{sentence} {name} has stopped {}.", f.name());
            self.line(LineKind::Refusal, &text);
            world.tell(&text);
        }
    }

    /// Whether a plugin runs `f` and waits for the player, the server allowing it only while
    /// they are at the keyboard.
    pub(super) fn lease_away(&self, world_attended: bool, f: BotFeature) -> bool {
        !world_attended
            && self.leases.get(&f).is_some_and(|l| l.runs)
            && matches!(self.gates.get(&f), Some(Gate::AtTheKeyboard { .. }))
    }
}

/// The domains `f` does its own work in, where a plugin's automated action waits while it is on.
const fn works_in(f: BotFeature) -> &'static [AutoDomain] {
    use AutoDomain::{Buff, Combat, Heal, Loot, Nav, Vendor};
    match f {
        BotFeature::SelfBuff => &[Buff],
        BotFeature::Vitals => &[Heal],
        BotFeature::Loot => &[Loot],
        BotFeature::VendorTrip => &[Vendor],
        BotFeature::Follow | BotFeature::CombatRoute | BotFeature::CombatRoam => &[Nav],
        BotFeature::Combat => &[Combat],
        BotFeature::Macros | BotFeature::MultiClient | BotFeature::CombatUnattended => &[],
    }
}
