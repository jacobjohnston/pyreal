//! Scripted worlds with a fake clock: every test drives the engine tick by tick.

mod actions;
mod active_gear;
mod away;
mod buff;
mod chain;
mod combat;
mod combat_attacks;
mod combat_rynthai;
mod combat_stalls;
mod combat_swaps;
mod combat_targets;
mod components;
mod follow;
mod gate;
mod heal;
mod hold_source;
mod hunt;
mod hunt_area;
mod lease;
mod log;
mod order;
mod priority;
mod random;
mod report;
mod rewear;
mod route_points;
mod script_spells;
mod sell;
mod server_status;
mod shop_window;
mod status;
mod stuck_cast;
mod switches;
mod turns;
mod use_passing;
mod watchdog;
mod weakness;
mod weapon_lost;

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{
    AutoDomain, BotFeature, BotRule, DomainRule, PolicyOrigin, PolicySource, WorldPolicy,
};

use crate::{
    Action, ActionId, ActionKind, Activity, After, Answer, Automation, Budget, Clock, FakeClock,
    LineKind, Log, Observation, Place, Priority, Settings, Signal, Step, View, WallTime, Want,
    World,
};

/// 2026-11-30 12:00:00 UTC.
pub(crate) const START_MS: u64 = 1_796_040_000_000;

/// A world whose facts the test sets and whose calls it reads back.
#[derive(Debug)]
pub(crate) struct ScriptedWorld {
    pub policy: WorldPolicy,
    pub origin: PolicyOrigin,
    pub obs: Observation,
    next_id: u64,
    pub sent: Vec<(ActionId, Action<String>)>,
    pub outstanding: BTreeSet<ActionId>,
    pub refuse_send: Option<String>,
    pub recall_ok: bool,
    /// Whether a recall is possible here at all.
    pub can_recall: bool,
    /// Every call other than `observe` and `send`, in order.
    pub calls: Vec<String>,
    pub told: Vec<String>,
    /// The actions the engine stopped waiting for, which the world let go of.
    pub let_go: Vec<ActionId>,
}

impl ScriptedWorld {
    pub fn new() -> Self {
        Self {
            policy: WorldPolicy::unpublished(),
            origin: PolicyOrigin::unpublished(),
            obs: Observation {
                position: Some(Place::default()),
                ..Observation::default()
            },
            next_id: 0,
            sent: Vec::new(),
            outstanding: BTreeSet::new(),
            refuse_send: None,
            recall_ok: true,
            can_recall: true,
            calls: Vec::new(),
            told: Vec::new(),
            let_go: Vec::new(),
        }
    }

    /// The server answers the last action sent.
    pub fn answer_last(&mut self, r: Result<(), &str>) {
        let id = self.sent.last().expect("an action was sent").0;
        self.answer(id, r);
    }

    pub fn answer(&mut self, id: ActionId, r: Result<(), &str>) {
        self.outstanding.remove(&id);
        self.obs.answers.push((id, r.map_err(str::to_owned)));
    }

    pub fn count(&self, call: &str) -> usize {
        self.calls.iter().filter(|c| *c == call).count()
    }

    pub fn whats(&self) -> Vec<String> {
        self.sent.iter().map(|(_, a)| a.what.clone()).collect()
    }

    /// Set a published policy: `rules` in `[bots]`, every domain allowed unless `domains` says.
    pub fn set_policy(
        &mut self,
        rules: &[(BotFeature, BotRule)],
        domains: &[(AutoDomain, DomainRule)],
    ) {
        let mut p = WorldPolicy::published(domains.iter().copied().collect());
        p.default = DomainRule::Allow;
        p.pk_automation = true;
        for (f, r) in rules {
            p.bots.rules.insert(f.key().to_owned(), *r);
        }
        self.policy = p;
        self.origin = PolicyOrigin::new(PolicySource::Server, None, Some(1));
    }
}

impl World for ScriptedWorld {
    type Command = String;

    fn policy(&self) -> &WorldPolicy {
        &self.policy
    }

    fn policy_origin(&self) -> &PolicyOrigin {
        &self.origin
    }

    fn observe(&mut self) -> Observation {
        let o = self.obs.clone();
        self.obs.signals.clear();
        self.obs.answers.clear();
        self.obs.hazard_hits.clear();
        self.obs.kit_results.clear();
        self.obs.journeys.clear();
        o
    }

    fn send(&mut self, action: &Action<String>) -> Result<ActionId, String> {
        if let Some(why) = &self.refuse_send {
            return Err(why.clone());
        }
        self.next_id += 1;
        let id = ActionId(self.next_id);
        self.sent.push((id, action.clone()));
        self.outstanding.insert(id);
        Ok(id)
    }

    fn halt(&mut self) {
        self.calls.push("halt".into());
    }

    fn cancel(&mut self, id: ActionId) {
        self.outstanding.remove(&id);
        self.calls.push(format!("cancel {}", id.0));
    }

    fn timed_out(&mut self, id: ActionId) {
        self.outstanding.remove(&id);
        self.let_go.push(id);
    }

    fn peace(&mut self) {
        self.calls.push("peace".into());
    }

    fn unstick(&mut self) {
        self.calls.push("unstick".into());
    }

    fn face(&mut self, heading: f32) {
        self.calls.push(format!("face {heading:.0}"));
    }

    fn jump(&mut self) {
        self.calls.push("jump".into());
    }

    fn go_to(&mut self, place: &Place) {
        self.calls.push(format!("go_to {}", place.cell));
    }

    fn recall(&mut self) -> bool {
        self.calls.push("recall".into());
        self.recall_ok
    }

    fn can_recall(&self) -> bool {
        self.can_recall
    }

    fn refusal_words(&self, code: u32) -> Option<String> {
        (code == 0x0402).then(|| "Your spell fizzled.".to_owned())
    }

    fn log_out(&mut self) {
        self.calls.push("log_out".into());
    }

    fn tell(&mut self, line: &str) {
        self.told.push(line.to_owned());
    }
}

/// What a test activity does, which the test changes while the engine holds the activity.
#[derive(Debug, Default)]
pub(crate) struct Script {
    pub want: Option<String>,
    /// Its want is urgent: a vital is under its line.
    pub urgent: bool,
    pub steps: VecDeque<Step<String>>,
    /// Sent whenever no step is queued.
    pub repeat: Option<Action<String>>,
    pub answers: Vec<Answer>,
    pub after: Option<After>,
    pub resets: u32,
    pub nexts: u32,
    /// Work units left for a job spread over ticks, and the units it used each tick.
    pub job: Option<u32>,
    pub spent_per_tick: Vec<u32>,
}

pub(crate) type Shared = Rc<RefCell<Script>>;

/// An activity driven by its [`Script`].
pub(crate) struct TestActivity {
    pub id: String,
    pub priority: Priority,
    pub feature: Option<BotFeature>,
    pub signals: Vec<Signal>,
    pub stall: Duration,
    /// Its actions in flight stop for an urgent want, and it chooses again when one gives way.
    pub heals_first: bool,
    pub script: Shared,
    pub cat: pyreal_plugin_api::LogCat,
}

impl TestActivity {
    pub fn new(id: &str, priority: Priority, feature: Option<BotFeature>) -> Self {
        Self {
            id: id.to_owned(),
            priority,
            feature,
            signals: Vec::new(),
            stall: Duration::from_secs(60),
            heals_first: false,
            script: Shared::default(),
            cat: pyreal_plugin_api::LogCat::General,
        }
    }

    pub const fn in_cat(mut self, cat: pyreal_plugin_api::LogCat) -> Self {
        self.cat = cat;
        self
    }

    pub fn signals(mut self, s: &[Signal]) -> Self {
        self.signals = s.to_vec();
        self
    }

    pub fn heals_first(mut self) -> Self {
        self.heals_first = true;
        self
    }

    pub fn stall(mut self, secs: u64) -> Self {
        self.stall = Duration::from_secs(secs);
        self
    }
}

impl Activity<String> for TestActivity {
    fn id(&self) -> &str {
        &self.id
    }

    fn log_cat(&self) -> pyreal_plugin_api::LogCat {
        self.cat
    }

    fn name(&self) -> &str {
        &self.id
    }

    fn priority(&self) -> Priority {
        self.priority
    }

    fn feature(&self) -> Option<BotFeature> {
        self.feature
    }

    fn signals(&self) -> &[Signal] {
        &self.signals
    }

    fn stall_after(&self) -> Duration {
        self.stall
    }

    fn gives_way_to_heals(&self) -> bool {
        self.heals_first
    }

    fn want(&mut self, _: &View<'_>) -> Option<Want> {
        let s = self.script.borrow();
        let urgent = s.urgent;
        s.want.clone().map(|w| {
            if urgent {
                Want::urgent(w)
            } else {
                Want::because(w)
            }
        })
    }

    fn next(&mut self, _: &View<'_>, budget: &mut Budget<'_>) -> Step<String> {
        let mut s = self.script.borrow_mut();
        s.nexts += 1;
        if let Some(left) = s.job {
            let mut used = 0;
            let mut left = left;
            while left > 0 && budget.spend() {
                left -= 1;
                used += 1;
            }
            s.spent_per_tick.push(used);
            s.job = Some(left);
            if left > 0 {
                return Step::Working;
            }
            s.job = None;
            return Step::Done("the job is finished".into());
        }
        if let Some(step) = s.steps.pop_front() {
            return step;
        }
        s.repeat.clone().map_or(Step::Working, Step::Act)
    }

    fn answered(&mut self, answer: &Answer, _: &View<'_>) -> After {
        let mut s = self.script.borrow_mut();
        s.answers.push(answer.clone());
        s.after.clone().unwrap_or(After::More)
    }

    fn reset(&mut self) {
        self.script.borrow_mut().resets += 1;
    }
}

/// An action of `kind` the log calls `what`.
pub(crate) fn action(kind: ActionKind, what: &str) -> Action<String> {
    let domain = match kind {
        ActionKind::Move | ActionKind::Recall => Some(AutoDomain::Nav),
        ActionKind::Cast => Some(AutoDomain::Buff),
        ActionKind::Attack => Some(AutoDomain::Combat),
        ActionKind::Use | ActionKind::PickUp => Some(AutoDomain::Loot),
        ActionKind::Give => Some(AutoDomain::Support),
        ActionKind::Trade => Some(AutoDomain::Trade),
        ActionKind::Vendor => Some(AutoDomain::Vendor),
        ActionKind::Chat => Some(AutoDomain::Social),
        ActionKind::Mode => None,
    };
    Action::command(kind, domain, what.to_owned(), what)
}

/// The engine, its fake clock and its scripted world.
pub(crate) struct Rig {
    pub clock: Arc<FakeClock>,
    pub world: ScriptedWorld,
    pub auto: Automation<ScriptedWorld>,
}

impl Rig {
    pub fn new() -> Self {
        Self::with(Settings::default(), Log::in_memory())
    }

    pub fn with(settings: Settings, log: Log) -> Self {
        let clock = Arc::new(FakeClock::new(WallTime {
            unix_ms: START_MS,
            utc_offset_secs: 0,
        }));
        let dyn_clock: Arc<dyn Clock> = clock.clone();
        Self {
            auto: Automation::new(dyn_clock, settings, log),
            clock,
            world: ScriptedWorld::new(),
        }
    }

    /// Add `a`, wanting a turn with `why` (none if `None`), sending `repeat` whenever asked.
    pub fn add(
        &mut self,
        a: TestActivity,
        want: Option<&str>,
        repeat: Option<Action<String>>,
    ) -> Shared {
        let s = Rc::clone(&a.script);
        {
            let mut b = s.borrow_mut();
            b.want = want.map(str::to_owned);
            b.repeat = repeat;
        }
        self.auto.add(Box::new(a));
        s
    }

    pub fn on(&mut self, f: BotFeature) -> Result<(), String> {
        self.auto.set_feature(&mut self.world, f, true)
    }

    pub fn tick(&mut self) {
        self.auto.tick(&mut self.world);
    }

    /// Move the clock on `secs` and tick.
    pub fn after(&mut self, secs: f64) {
        // Whole milliseconds, so sums of steps land where the test says.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        self.clock
            .advance(Duration::from_millis((secs * 1000.0).round() as u64));
        self.tick();
    }

    /// Tick every `step` seconds for `secs`.
    pub fn run(&mut self, secs: f64, step: f64) {
        let mut t = 0.0;
        while t < secs - 1e-9 {
            self.after(step);
            t += step;
        }
    }

    pub fn lines(&self, kind: LineKind) -> Vec<String> {
        self.auto
            .log()
            .lines()
            .filter(|l| l.kind == kind)
            .map(|l| l.text.clone())
            .collect()
    }

    pub fn state(&self, id: &str) -> crate::ActivityState {
        self.auto
            .state_of(id)
            .cloned()
            .expect("the activity is there")
    }
}
