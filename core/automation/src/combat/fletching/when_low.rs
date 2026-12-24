//! When Make ammo when low may start a top-off, and the waits after one, as RynthAi's `KitAuto`
//! has them for its own instance (`MissileCraftingManager.Auto`, named "Make ammo when low").
//!
//! A start needs every one of these. The setting is on and the run going. Fewer arrows, quarrels
//! or darts than the line are carried. Nothing else has the character. Health, stamina and mana
//! are over their lines. No monster is within the safe radius, and no hit came for 20 s. The pack
//! makes ammunition. Then the character is held still. Peace mode is asked for, and once in peace
//! and standing still for a second the top-off starts.
//!
//! The waits after a top-off follow how it ended. A stop for danger waits 60 s. One that made
//! nothing, or the player's Stop, waits 10 minutes. One that made some looks again in 30 s.
//! Before a start, a pack that can't make any is said once for each reason and looked at again
//! every 30 s.
//!
//! RynthAi's radius is 35 of its yards, which are the game's metres, so it is 35 m here.

use std::time::Duration;

use super::recipes::Kind;

/// Why a top-off ended, which sets the wait after it (RynthAi's `KitStopKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopKind {
    /// Settings gone or the setting turned off. No wait of its own.
    Other,
    /// It made what it planned, or the pack ran out.
    Finished,
    /// A monster, a hit, a heal line, buffing, moving or leaving peace mode.
    Danger,
    /// It made nothing, from a refusal or no answer.
    Refused,
    /// The player's Stop.
    User,
    /// The run was stopped while it went.
    MacroOff,
}

/// What stops a start, the first that holds, cheap ones first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    None,
    Off,
    MacroOff,
    Enough,
    Busy,
    Vitals,
    Monster,
    Hurt,
    Pack,
}

/// What the tick does about Make ammo when low.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing. The run goes on as usual.
    Wait,
    /// Hold the character still while it gets ready.
    Hold,
    /// Hold the character and ask for peace mode.
    GoPeace,
    /// Start the top-off now, and hold the character while it goes.
    Start,
}

/// One look at the character for a start.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub enabled: bool,
    pub macro_on: bool,
    /// Ammunition carried for the launcher in hand.
    pub carried: u32,
    /// A top-off starts with fewer than this.
    pub below: u32,
    /// The most `below` may be.
    pub below_max: u32,
    /// Why the pack makes nothing now, empty when it makes some.
    pub pack_why: String,
    pub in_peace: bool,
    /// The character moved since the last tick.
    pub moving: bool,
    /// The nearest live monster in metres, none for none known.
    pub nearest: Option<f64>,
    pub radius: f64,
    /// Since health last went down, none for not this session.
    pub since_hurt: Option<Duration>,
    /// Why a vital is under its line, empty when none is.
    pub vitals_why: String,
    /// What else has the character, empty for nothing.
    pub busy_why: String,
    /// Nothing to do for now and why (no launcher in hand), with no start and nothing said.
    pub idle_why: String,
    /// The launcher's kind, for the count in words.
    pub kind: Kind,
    /// What another instance counts ("kit" for "3 kits"), none for the launcher's kind (RynthAi's
    /// `CountText`).
    pub noun: Option<&'static str>,
}

impl Facts {
    /// `n` of what is counted, in words.
    #[must_use]
    pub fn counted(&self, n: u32) -> String {
        match self.noun {
            Some(noun) if n == 1 => format!("1 {noun}"),
            Some(noun) => format!("{n} {noun}s"),
            None => self.kind.count(n),
        }
    }
}

impl Default for Facts {
    fn default() -> Self {
        Self {
            enabled: true,
            macro_on: true,
            carried: 0,
            below: super::DEFAULT_BELOW,
            below_max: super::MAX_BELOW,
            pack_why: String::new(),
            in_peace: true,
            moving: false,
            nearest: None,
            radius: RADIUS,
            since_hurt: None,
            vitals_why: String::new(),
            busy_why: String::new(),
            idle_why: String::new(),
            kind: Kind::Bow,
            noun: None,
        }
    }
}

/// The feature's name in its lines.
pub const NAME: &str = "Make ammo when low";
/// No monster this near for a start, or within Monster Range when that is more. One coming this
/// near stops a top-off.
pub const RADIUS: f64 = 35.0;
/// No start this long after a hit.
pub const HURT_QUIET: Duration = Duration::from_secs(20);
/// The next look while something else has the character, or the ammunition is enough.
pub const CHECK: Duration = Duration::from_secs(5);
/// The next look after the pack couldn't make any, and after a top-off that made some.
pub const PACK_CHECK: Duration = Duration::from_secs(30);
/// The wait after a stop for danger.
pub const COOLDOWN: Duration = Duration::from_secs(60);
/// The wait after a top-off that made nothing, or the player's Stop.
pub const BACKOFF: Duration = Duration::from_secs(600);
/// Getting ready gives up after this.
pub const READY_TIMEOUT: Duration = Duration::from_secs(6);
/// Standing still this long in peace mode before the first combine.
pub const SETTLE: Duration = Duration::from_secs(1);
/// Peace mode is asked for again after this.
pub const PEACE_RESEND: Duration = Duration::from_secs(2);

/// The first thing that stops a start now, with why. [`Block::None`] when it can go, peace mode
/// aside.
#[must_use]
pub fn blocker(f: &Facts) -> (Block, String) {
    if !f.enabled {
        return (Block::Off, "it is off".into());
    }
    if !f.macro_on {
        return (Block::MacroOff, "the run is stopped".into());
    }
    if !f.idle_why.is_empty() {
        return (Block::Enough, f.idle_why.clone());
    }
    let below = f.below.clamp(1, f.below_max.max(1));
    if f.carried >= below {
        let n = f.counted(f.carried);
        let are = if f.carried == 1 { "is" } else { "are" };
        return (
            Block::Enough,
            format!("{n} {are} carried and it makes more under {below}"),
        );
    }
    if !f.busy_why.is_empty() {
        return (Block::Busy, f.busy_why.clone());
    }
    if !f.vitals_why.is_empty() {
        return (Block::Vitals, f.vitals_why.clone());
    }
    if let Some(d) = f.nearest.filter(|d| *d <= f.radius) {
        return (Block::Monster, format!("a monster is {d:.0} m away"));
    }
    if let Some(t) = f.since_hurt.filter(|t| *t < HURT_QUIET) {
        return (Block::Hurt, format!("a hit came {} s ago", t.as_secs()));
    }
    if !f.pack_why.is_empty() {
        return (Block::Pack, f.pack_why.clone());
    }
    (Block::None, String::new())
}

/// Why a top-off going must stop now, empty to go on. Buffing or a fight, a heal line, or a
/// monster within the radius.
#[must_use]
pub fn stop_reason(f: &Facts) -> String {
    if !f.busy_why.is_empty() {
        return f.busy_why.clone();
    }
    if !f.vitals_why.is_empty() {
        return f.vitals_why.clone();
    }
    if let Some(d) = f.nearest.filter(|d| *d <= f.radius) {
        return format!("a monster came within {d:.0} m");
    }
    String::new()
}

/// When a top-off may start, and the waits after one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhenLow {
    next_check_at: Duration,
    wait_why: String,
    ready_since: Option<Duration>,
    still_since: Option<Duration>,
    peace_sent_at: Option<Duration>,
    said: String,
    status: String,
    /// Lines for the chat, said once each.
    pub lines: Vec<String>,
    /// The feature's name in its lines, what a run does, and what a run is called (RynthAi's
    /// `Name` and `Doing`).
    name: &'static str,
    doing: &'static str,
    run: &'static str,
}

impl Default for WhenLow {
    fn default() -> Self {
        Self::named(NAME, "make ammo", "top-off")
    }
}

impl WhenLow {
    /// Another instance of the rules, as RynthAi's Make kits when low is.
    #[must_use]
    pub fn named(name: &'static str, doing: &'static str, run: &'static str) -> Self {
        Self {
            name,
            doing,
            run,
            next_check_at: Duration::ZERO,
            wait_why: String::new(),
            ready_since: None,
            still_since: None,
            peace_sent_at: None,
            said: String::new(),
            status: "Off.".into(),
            lines: Vec::new(),
        }
    }

    /// What it is doing, as a sentence.
    #[must_use]
    pub fn status(&self) -> &str {
        &self.status
    }

    /// Getting ready for a top-off, with the character held.
    #[must_use]
    pub const fn readying(&self) -> bool {
        self.ready_since.is_some()
    }

    /// The reason last said in the chat.
    #[must_use]
    pub fn said(&self) -> &str {
        &self.said
    }

    /// No look before this.
    #[must_use]
    pub const fn next_check_at(&self) -> Duration {
        self.next_check_at
    }

    /// One tick with no top-off going. `facts` is read only when a look is due, and every tick
    /// while getting ready.
    pub fn decide(&mut self, now: Duration, facts: impl FnOnce() -> Facts) -> Step {
        if self.ready_since.is_none() && now < self.next_check_at {
            let left = (self.next_check_at - now).as_millis().div_ceil(1000);
            self.status = if self.wait_why.is_empty() {
                format!("Next check in {left} s.")
            } else {
                format!("Waiting because {}. Next check in {left} s.", self.wait_why)
            };
            return Step::Wait;
        }
        let f = facts();
        let (block, why) = blocker(&f);
        if block != Block::None {
            let was_ready = self.ready_since.is_some();
            self.end_ready();
            match block {
                Block::Off => {
                    self.status = "Off.".into();
                    self.next_check_at = Duration::ZERO;
                }
                Block::MacroOff => {
                    self.status = "Waiting because the run is stopped.".into();
                    self.next_check_at = Duration::ZERO;
                }
                Block::Pack => {
                    // Said once for each reason, but not that the skill can't be read yet, since
                    // the skills come late after a login.
                    if self.said != why && !why.contains("skill can't be read") {
                        self.said.clone_from(&why);
                        let n = f.counted(f.carried);
                        self.lines.push(format!(
                            "{} has {n} left, and none can be made now because {why}.",
                            self.name
                        ));
                    }
                    self.wait(now, PACK_CHECK, &why);
                }
                Block::Enough => self.wait(now, CHECK, &why),
                _ => {
                    // Something came up while getting ready, so it waits as after a stop for
                    // danger.
                    let danger = matches!(block, Block::Monster | Block::Hurt | Block::Vitals);
                    let ms = if was_ready && danger { COOLDOWN } else { CHECK };
                    self.wait(now, ms, &why);
                }
            }
            if !matches!(block, Block::Off | Block::MacroOff) {
                self.status = format!("Waiting because {why}.");
            }
            return Step::Wait;
        }
        // Everything is clear. Hold the character, go to peace mode, stand still, then start.
        if self.ready_since.is_none() {
            self.ready_since = Some(now);
            self.still_since = None;
            self.peace_sent_at = None;
        }
        let since = self.ready_since.unwrap_or(now);
        if now.saturating_sub(since) > READY_TIMEOUT {
            self.end_ready();
            let why = if f.in_peace {
                "it couldn't stand still"
            } else {
                "it couldn't go to peace mode"
            };
            self.wait(now, COOLDOWN, why);
            self.status = format!("Waiting because {why}.");
            return Step::Wait;
        }
        if !f.in_peace {
            self.still_since = None;
            self.status = "Going to peace mode.".into();
            if self
                .peace_sent_at
                .is_none_or(|t| now.saturating_sub(t) >= PEACE_RESEND)
            {
                self.peace_sent_at = Some(now);
                return Step::GoPeace;
            }
            return Step::Hold;
        }
        if f.moving {
            self.still_since = None;
            self.status = format!("Stopping to {}.", self.doing);
            return Step::Hold;
        }
        let still = *self.still_since.get_or_insert(now);
        if now.saturating_sub(still) < SETTLE {
            self.status = "Getting ready.".into();
            return Step::Hold;
        }
        self.end_ready();
        self.status = "Starting.".into();
        Step::Start
    }

    /// The top-off went out, or goes on.
    pub fn running(&mut self, made: u32, planned: u32) {
        self.status = if planned > 0 {
            format!("Running, {made} of {planned} made.")
        } else {
            format!("Running, {made} made.")
        };
    }

    /// The crafter refused the start after all. Look again later.
    pub fn start_refused(&mut self, now: Duration, why: &str) {
        self.wait(now, PACK_CHECK, why);
        self.status = format!("Waiting because {why}.");
    }

    /// A top-off ended. Returns what its summary line adds about the next try.
    pub fn run_ended(&mut self, now: Duration, kind: StopKind, made: u32) -> String {
        self.end_ready();
        match kind {
            StopKind::MacroOff | StopKind::Other => {
                self.next_check_at = Duration::ZERO;
                self.wait_why.clear();
                self.status = if kind == StopKind::MacroOff {
                    "Waiting because the run is stopped.".into()
                } else {
                    "Idle.".into()
                };
                if made > 0 {
                    self.said.clear();
                }
                String::new()
            }
            StopKind::Danger => {
                if made > 0 {
                    self.said.clear();
                }
                let why = format!("the last {} was stopped", self.run);
                self.wait(now, COOLDOWN, &why);
                format!(" Next try in {} s at the earliest.", COOLDOWN.as_secs())
            }
            StopKind::User => {
                let why = format!("you stopped the last {}", self.run);
                self.wait(now, BACKOFF, &why);
                format!(
                    " Next try in {} min. Turn {} off to stop it for good.",
                    BACKOFF.as_secs() / 60,
                    self.name
                )
            }
            StopKind::Finished | StopKind::Refused => {
                if made == 0 {
                    let why = format!("the last {} made nothing", self.run);
                    self.wait(now, BACKOFF, &why);
                    return format!(" Next try in {} min.", BACKOFF.as_secs() / 60);
                }
                self.said.clear();
                self.wait(now, PACK_CHECK, "");
                String::new()
            }
        }
    }

    /// The setting was turned on or the player asked. Look on the next tick.
    pub fn look_now(&mut self) {
        self.end_ready();
        self.next_check_at = Duration::ZERO;
        self.wait_why.clear();
        self.said.clear();
    }

    /// The setting is off.
    pub fn off(&mut self) {
        self.end_ready();
        self.next_check_at = Duration::ZERO;
        self.wait_why.clear();
        self.status = "Off.".into();
    }

    fn wait(&mut self, now: Duration, wait: Duration, why: &str) {
        self.next_check_at = now + wait;
        why.clone_into(&mut self.wait_why);
    }

    fn end_ready(&mut self) {
        self.ready_since = None;
        self.still_since = None;
    }
}
