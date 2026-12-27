//! Make kits in Auto-Combat's tick, as RynthAi's Crafting tab ticks its `KitRunner` and
//! `RynthAiPlugin.Kits.cs` its Make kits when low. A run by hand goes with Auto-Combat off or
//! the run stopped. Make kits when low goes with the run going, after the ammunition crafter,
//! and holds the turn while it gets ready or works, on the same rules as Make ammo when low. The
//! tinkering calculator's plan is applied the same way as a run by hand
//! ([`crate::tinker::runner`]), and goes before a kit run.

use std::time::Duration;

use super::fletching::when_low::{self, Facts, Step as LowStep, StopKind};
use super::{fletching, State};
use crate::kits::{self, Do, Kits, Look, Question, Skill, Stack};
use crate::tinker::runner::{self as tinker_run, Ask as TinkerAsk, Runner as TinkerRunner};
use crate::world::Observation;

/// The Crafting tab's kit settings, as the host hands them over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KitSettings {
    pub floor: u32,
    pub count: u32,
    pub when_low: bool,
    pub below: u32,
    pub up_to: u32,
}

impl Default for KitSettings {
    fn default() -> Self {
        Self {
            floor: kits::DEFAULT_FLOOR,
            count: 0,
            when_low: false,
            below: kits::DEFAULT_BELOW,
            up_to: kits::DEFAULT_UP_TO,
        }
    }
}

/// What Make kits keeps in Auto-Combat's state.
#[derive(Debug, Clone, Default)]
pub struct Kitting {
    pub kits: Kits,
    pub settings: KitSettings,
    /// A run by hand was asked for and waits for the off-duty tick.
    asked: Option<u32>,
    /// The when-low step decided in the want, for the turn that follows.
    decided: Option<LowStep>,
    /// The last thing sent.
    sent: Option<Do>,
    /// Free pack slots, as the client last read them.
    pub(in crate::combat) room: Option<u32>,
    /// The tinkering calculator's plan applied, one asked for, and the last thing it sent.
    pub tinker: TinkerRunner,
    tinker_asked: Option<TinkerAsk>,
    tinker_sent: Option<Do>,
}

/// The skill the character has, as the planner reads it.
fn skill_of(world: &Observation) -> impl Fn(u32) -> Skill + '_ {
    move |id| {
        world
            .character
            .as_deref()
            .and_then(|c| c.skills.get(&id))
            .map_or_else(Skill::default, |s| Skill {
                // A trained skill reads 0 until the qualities arrive: not read yet.
                known: !(s.trained && s.current == 0),
                buffed: s.current,
                trained: s.trained,
            })
    }
}

fn peace(world: &Observation) -> bool {
    world
        .character
        .as_deref()
        .is_none_or(|c| c.stance == crate::character::Stance::Peace)
}

fn health(world: &Observation) -> Option<u32> {
    world.character.as_deref().map(|c| c.health.0)
}

fn kit_action<C: From<crate::command::Command>>(d: &Do) -> crate::action::Action<C> {
    craft_action(d, "crafting kits", "a kit")
}

fn tinker_action<C: From<crate::command::Command>>(d: &Do) -> crate::action::Action<C> {
    craft_action(d, "tinkering", "a tinkering attempt")
}

fn craft_action<C: From<crate::command::Command>>(
    d: &Do,
    doing: &str,
    one: &str,
) -> crate::action::Action<C> {
    use crate::action::{Action, ActionKind};
    use crate::command::Command;
    use pyreal_plugin_api::AutoDomain;
    let (command, what) = match d {
        Do::UseOn { item, target, what } => (
            Command::UseOn {
                item: *item,
                target: *target,
            },
            format!("{doing}: {what}"),
        ),
        Do::Answer { question, yes } => (
            Command::Confirm {
                question: *question,
                yes: *yes,
            },
            format!("responding to the server's success chance prompt for {one}"),
        ),
    };
    Action::command(
        ActionKind::Use,
        Some(AutoDomain::Craft),
        C::from(command),
        what,
    )
}

impl State {
    fn kit_look<'a>(
        world: &'a Observation,
        now: Duration,
        skill: &'a dyn Fn(u32) -> Skill,
        run_on: bool,
        room: Option<u32>,
    ) -> Look<'a> {
        Look {
            now,
            pack: &world.kit_pack,
            room,
            skill,
            peace: peace(world),
            health: health(world),
            place: world.position,
            busy: world.character.as_deref().is_some_and(|c| c.busy),
            run_on,
            lines: &world.craft_lines,
            questions: &world.craft_questions,
        }
    }

    fn tinker_look<'a>(
        world: &'a Observation,
        now: Duration,
        skill: &'a dyn Fn(u32) -> Skill,
        run_on: bool,
    ) -> tinker_run::Look<'a> {
        tinker_run::Look {
            now,
            items: &world.tinker_items,
            bags: &world.tinker_bags,
            skill,
            bonus: world.tinker_bonus,
            peace: peace(world),
            health: health(world),
            place: world.position,
            busy: world.character.as_deref().is_some_and(|c| c.busy),
            run_on,
            lines: &world.craft_lines,
            questions: &world.craft_questions,
        }
    }

    /// A run by hand is asked for or going, a kit run or tinkering.
    pub(in crate::combat) fn kits_asked(&self) -> bool {
        let k = &self.kitting;
        k.asked.is_some() || k.kits.running() || k.tinker_asked.is_some() || k.tinker.running()
    }

    /// Every tick: a hit and a move noted, and a when-low run stopped at once by a fight,
    /// buffing, a heal line or a monster within the radius.
    pub(in crate::combat) fn kits_see(&mut self, world: &Observation, now: Duration) {
        self.kitting.kits.see(health(world), world.position, now);
        if !self.kitting.kits.auto_running() {
            return;
        }
        let scene = self.ammo_scene(world, now);
        let busy = self.kits_busy_why(world, &scene, false, false);
        let vitals = fletching::vitals_why(world);
        let nearest = if busy.is_empty() && vitals.is_empty() {
            fletching::nearest_monster(world)
        } else {
            None
        };
        let f = Facts {
            busy_why: busy,
            vitals_why: vitals,
            nearest,
            radius: fletching::safe_radius(self.settings.range),
            ..Facts::default()
        };
        let why = when_low::stop_reason(&f);
        if !why.is_empty() {
            self.kitting.kits.stop(&why, StopKind::Danger, now);
        }
    }

    /// What else has the character, empty for nothing (RynthAi's `KitBusyWhy`).
    fn kits_busy_why(
        &self,
        world: &Observation,
        scene: &fletching::Scene,
        starting: bool,
        readying: bool,
    ) -> String {
        let why = self.ammo_busy_why(world, scene, starting, readying);
        if !why.is_empty() {
            return why;
        }
        if starting && self.fletcher.auto.readying() {
            return "ammunition is being made".into();
        }
        String::new()
    }

    /// One full look for a when-low start (RynthAi's `KitStartFacts`).
    fn kits_start_facts(&self, world: &Observation, now: Duration) -> Facts {
        let s = self.kitting.settings;
        let mut f = Facts {
            enabled: s.when_low,
            macro_on: true,
            below: s.below,
            below_max: kits::MAX_BELOW,
            radius: fletching::safe_radius(self.settings.range),
            noun: Some("kit"),
            ..Facts::default()
        };
        if !f.enabled {
            return f;
        }
        f.carried = kits::count(kits::PLENTIFUL_HEALING_KIT, &world.kit_pack);
        if f.carried >= f.below.clamp(1, kits::MAX_BELOW) {
            return f;
        }
        let scene = self.ammo_scene(world, now);
        let readying = self.kitting.kits.auto.readying();
        f.busy_why = self.kits_busy_why(world, &scene, true, readying);
        f.vitals_why = fletching::vitals_why(world);
        f.nearest = fletching::nearest_monster(world);
        f.since_hurt = self.kitting.kits.since_hurt(now);
        let skill = skill_of(world);
        f.pack_why = kits::find(None).map_or_else(
            || "no kit recipe is known".to_owned(),
            |r| kits::next_that_fits(r, &world.kit_pack, &skill, s.floor, self.kitting.room).why,
        );
        f.in_peace = peace(world);
        f.moving = self.kitting.kits.moving();
        f
    }

    /// The want's look with the run going: why the turn is held for kits, none for not.
    pub(in crate::combat) fn kits_want(
        &mut self,
        world: &Observation,
        now: Duration,
    ) -> Option<String> {
        let k = &mut self.kitting;
        k.decided = None;
        k.kits.set_floor(k.settings.floor);
        if k.tinker.running() {
            // Tinkering stops on its next tick, as the run is going.
            let skill = skill_of(world);
            let look = Self::tinker_look(world, now, &skill, true);
            k.tinker.tick(&look);
        }
        if k.kits.running() {
            if !k.kits.auto_running() {
                // A run by hand stops on its next tick, as the run is going.
                let skill = skill_of(world);
                let look = Self::kit_look(world, now, &skill, true, k.room);
                k.kits.tick(&look);
                return None;
            }
            let (made, limit) = k.kits.made();
            k.kits.auto.running(made, limit);
            return Some("Making kits while they are low.".into());
        }
        if !k.settings.when_low {
            if k.kits.auto.status() != "Off." {
                k.kits.auto.off();
            }
            return None;
        }
        let facts = self.kits_start_facts(world, now);
        let step = self.kitting.kits.auto.decide(now, || facts);
        self.kitting.decided = Some(step);
        (step != LowStep::Wait).then(|| "Getting ready to make kits.".into())
    }

    /// The turn after the want held it: the run's next combine, peace mode, or a start.
    pub(in crate::combat) fn kits_next<C: From<crate::command::Command>>(
        &mut self,
        world: &Observation,
        now: Duration,
    ) -> Option<crate::action::Action<C>> {
        let skill = skill_of(world);
        let look = Self::kit_look(world, now, &skill, true, self.kitting.room);
        let k = &mut self.kitting;
        match k.decided.take() {
            Some(LowStep::GoPeace) => {
                return Some(crate::action::Action::command(
                    crate::action::ActionKind::Mode,
                    Some(pyreal_plugin_api::AutoDomain::Combat),
                    C::from(crate::command::Command::Fight(false)),
                    "to peace, to make kits".to_owned(),
                ));
            }
            Some(LowStep::Start) => {
                let why = kits::find(None).map_or_else(
                    || "no kit recipe is known".to_owned(),
                    |r| {
                        k.kits
                            .start(r, k.settings.up_to, k.settings.floor, true, &look)
                    },
                );
                if !why.is_empty() {
                    k.kits.auto.start_refused(now, &why);
                    return None;
                }
                k.kits.auto.running(0, k.settings.up_to);
            }
            _ => {}
        }
        let d = k.kits.tick(&look)?;
        let a = kit_action(&d);
        k.sent = Some(d);
        Some(a)
    }

    /// With Auto-Combat off or the run stopped: a run by hand goes, and a when-low run stops.
    pub(in crate::combat) fn kits_off_duty<C: From<crate::command::Command>>(
        &mut self,
        world: &Observation,
        now: Duration,
    ) -> Option<crate::action::Action<C>> {
        let skill = skill_of(world);
        if let Some(a) = self.tinker_off_duty(world, now, &skill) {
            return Some(a);
        }
        let look = Self::kit_look(world, now, &skill, false, self.kitting.room);
        let k = &mut self.kitting;
        if let Some(limit) = k.asked.take() {
            let why = kits::find(None).map_or_else(
                || "no kit recipe is known".to_owned(),
                |r| k.kits.start(r, limit, k.settings.floor, false, &look),
            );
            if !why.is_empty() {
                k.kits
                    .lines
                    .push(format!("Make kits can't start because {why}."));
            }
        }
        let d = k.kits.tick(&look)?;
        let a = kit_action(&d);
        k.sent = Some(d);
        Some(a)
    }

    /// Tinkering asked for starts, then goes: what it sends, if anything.
    fn tinker_off_duty<C: From<crate::command::Command>>(
        &mut self,
        world: &Observation,
        now: Duration,
        skill: &dyn Fn(u32) -> Skill,
    ) -> Option<crate::action::Action<C>> {
        let look = Self::tinker_look(world, now, skill, false);
        let k = &mut self.kitting;
        if let Some(ask) = k.tinker_asked.take() {
            let why = k.tinker.start(&ask, &look);
            if !why.is_empty() {
                k.tinker
                    .lines
                    .push(format!("Tinkering cannot start because {why}."));
            }
        }
        let d = k.tinker.tick(&look)?;
        let a = tinker_action(&d);
        k.tinker_sent = Some(d);
        Some(a)
    }

    /// The host's answer to what the run sent last.
    pub(in crate::combat) fn kits_answered(
        &mut self,
        answer: &crate::activity::Answer,
        now: Duration,
    ) {
        use crate::activity::Answer;
        let k = &mut self.kitting;
        let refused = match answer {
            Answer::Done => None,
            Answer::TimedOut => Some(("no answer came".to_owned(), true)),
            Answer::Failed(w) | Answer::Refused(w) => {
                Some((w.clone(), answer.is_soft() || w.contains("busy")))
            }
        };
        let refused = refused.as_ref().map(|(w, soft)| (w.as_str(), *soft));
        if let Some(d) = k.tinker_sent.take() {
            if matches!(d, Do::UseOn { .. }) {
                k.tinker.answered(refused, now);
            }
            return;
        }
        let Some(Do::UseOn { .. }) = k.sent.take() else {
            return;
        };
        k.kits.answered(refused, now);
    }

    /// A kit run goes or gets ready, so no ammunition top-off starts.
    pub(in crate::combat) fn kits_under_way(&self) -> bool {
        self.kitting.kits.running() || self.kitting.kits.auto.readying()
    }

    /// The want held the turn for kits.
    pub(in crate::combat) fn kits_holding(&self) -> bool {
        self.kitting.kits.auto_running() || self.kitting.decided.is_some_and(|s| s != LowStep::Wait)
    }
}

impl super::CombatHandle {
    /// Make kits by hand: `limit` kits, 0 for as many as the pack makes. It starts on the next
    /// tick with the run stopped.
    pub fn kits_make(&self, limit: u32) {
        self.s.borrow_mut().kitting.asked = Some(limit);
    }

    /// Apply the tinkering calculator's plan for `ask`. It starts on the next tick with the run
    /// stopped.
    pub fn tinker_apply(&self, ask: TinkerAsk) {
        self.s.borrow_mut().kitting.tinker_asked = Some(ask);
    }

    /// Stop tinkering, by the player.
    pub fn tinker_stop(&self) -> bool {
        let mut s = self.s.borrow_mut();
        let asked = s.kitting.tinker_asked.take().is_some();
        let was = asked || s.kitting.tinker.running();
        s.kitting.tinker.stop("you stopped it", StopKind::User);
        was
    }

    /// Tinkering as the Crafting window and `/ra tinker` say it.
    #[must_use]
    pub fn tinker_view(&self) -> TinkerRunView {
        let s = self.s.borrow();
        let t = &s.kitting.tinker;
        TinkerRunView {
            running: t.running() || s.kitting.tinker_asked.is_some(),
            item: t.item(),
            status: t.status().to_owned(),
            last: t.last().to_owned(),
        }
    }

    /// Stop the run going, by the player.
    pub fn kits_stop(&self, now: Duration) -> bool {
        let mut s = self.s.borrow_mut();
        s.kitting.asked = None;
        let was = s.kitting.kits.running();
        s.kitting.kits.stop("you stopped it", StopKind::User, now);
        was
    }

    /// The kit settings changed. Make kits when low looks again at once when it was turned on or
    /// its line moved, and a when-low run stops when it was turned off.
    pub fn set_kit_settings(&self, k: KitSettings, now: Duration) {
        let mut s = self.s.borrow_mut();
        let was = s.kitting.settings;
        s.kitting.settings = k;
        if !k.when_low {
            if s.kitting.kits.auto_running() {
                s.kitting
                    .kits
                    .stop("Make kits when low was turned off", StopKind::Other, now);
            }
            s.kitting.kits.auto.off();
        } else if !was.when_low || was.below != k.below {
            s.kitting.kits.auto.look_now();
        }
    }

    /// A run by hand is asked for or going, so the host reads the pack and skills for it.
    #[must_use]
    pub fn kits_asked(&self) -> bool {
        self.s.borrow().kits_asked()
    }

    /// Make kits as the Crafting window and `/ra kits` say it.
    #[must_use]
    pub fn kits_view(&self) -> KitsView {
        let s = self.s.borrow();
        let k = &s.kitting.kits;
        KitsView {
            running: k.running(),
            auto: k.auto_running(),
            made: k.made(),
            status: k.status().to_owned(),
            last: k.last_summary().to_owned(),
            auto_status: k.auto.status().to_owned(),
        }
    }

    /// The free pack slots, for what a combine makes.
    pub fn set_pack_room(&self, free: u32) {
        self.s.borrow_mut().kitting.room = Some(free);
    }

    /// The kit runner's lines for the chat since the last look, and the fight's.
    pub fn take_kit_lines(&self) -> Vec<String> {
        let mut s = self.s.borrow_mut();
        let k = &mut s.kitting.kits;
        let mut out = std::mem::take(&mut k.lines);
        out.append(&mut k.auto.lines);
        out.append(&mut s.kitting.tinker.lines);
        out.append(&mut s.fletcher.answers);
        out.append(&mut s.told);
        out
    }

    /// The character logged out: the run ends and nothing carries over.
    pub fn kits_logged_out(&self, now: Duration) {
        let mut s = self.s.borrow_mut();
        s.kitting.asked = None;
        s.fletcher.forget_unread();
        s.kitting.kits.logged_out(now);
        s.kitting.tinker_asked = None;
        s.kitting.tinker.logged_out();
    }
}

/// Tinkering, as the Crafting window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TinkerRunView {
    /// A run goes, or one is asked for and starts on the next tick.
    pub running: bool,
    pub item: Option<u32>,
    pub status: String,
    pub last: String,
}

/// Make kits, as the Crafting window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KitsView {
    pub running: bool,
    pub auto: bool,
    pub made: (u32, u32),
    pub status: String,
    pub last: String,
    pub auto_status: String,
}

/// The craft questions about the run's combines, as the planner reads them.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 100.
pub fn question(context: u32, item: u32, target: u32, chance: Option<f32>) -> Question {
    Question {
        context,
        item,
        target,
        percent: chance.map(|c| (c * 100.0).round() as u32),
    }
}

/// A stack carried, as the planner reads it.
#[must_use]
pub fn stack(id: u32, wcid: u32, name: &str, count: u32) -> Stack {
    Stack {
        id,
        wcid,
        name: name.to_owned(),
        count,
    }
}
