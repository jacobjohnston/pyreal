//! What ends a run and where the character goes then: stops of Pyreal's own beside RynthAi's
//! (too encumbered, healing kits or ammunition low, vitae, the route's end), and for each stop
//! the recall that follows it. The recall is tried until it lands, once for a stop.
//!
//! Kept in the character's `[keep_hunting]` table beside the recalls' ([`super::recall`]), each
//! key only where it differs from its default. Every new stop starts off and every recall starts
//! as it was before there was a choice.

use pyreal_automation::HardStop;

use super::recall::{Seen, Tries, TryStep, GIVE_UP_AFTER, LIFESTONE_RETRY, SPELL_RETRY};

/// Said in place of a recall where the world's policy refuses automated travel.
pub const NOT_ALLOWED: &str =
    "This server does not allow automated travel. Your character will remain here.";

/// The recall after a stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Home {
    /// The character stays where it stopped.
    #[default]
    Stay,
    /// The game's `/lifestone` command.
    Lifestone,
    /// This recall spell.
    Spell(u32),
}

/// Portal Recall, to the last portal the character went through.
const PORTAL_RECALL: u32 = 2645;

/// Lifestone Recall and the three portal recalls, with their names.
pub const SPELLS: [(u32, &str); 4] = [
    (1635, "Lifestone Recall"),
    (48, "Primary Portal Recall"),
    (2647, "Secondary Portal Recall"),
    (PORTAL_RECALL, "Portal Recall"),
];

impl Home {
    /// Its word in the settings.
    #[must_use]
    pub fn word(self) -> String {
        match self {
            Self::Stay => "none".to_owned(),
            Self::Lifestone => "lifestone".to_owned(),
            Self::Spell(id) => id.to_string(),
        }
    }

    /// The recall `word` names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        match word.trim() {
            "none" => Some(Self::Stay),
            "lifestone" => Some(Self::Lifestone),
            w => w
                .parse()
                .ok()
                .filter(|id| SPELLS.iter().any(|(s, _)| s == id))
                .map(Self::Spell),
        }
    }

    /// The spell's name, or the recall in words.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Stay => "no recall",
            Self::Lifestone => "the recall to the lifestone",
            Self::Spell(id) => SPELLS
                .iter()
                .find(|(s, _)| *s == id)
                .map_or("the recall spell", |(_, n)| n),
        }
    }

    /// What the stop's line adds.
    #[must_use]
    pub fn then(self) -> String {
        match self {
            Self::Stay => String::new(),
            Self::Lifestone => ", recalling to the lifestone".to_owned(),
            Self::Spell(_) => format!(", casting {}", self.name()),
        }
    }
}

/// One stop with a line of its own: whether it is on, where it stops, and the recall then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub on: bool,
    pub at: u32,
    pub home: Home,
}

const fn off(at: u32) -> Rule {
    Rule {
        on: false,
        at,
        home: Home::Stay,
    }
}

/// Every stop's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndRules {
    /// Burden at or over this percent of capacity.
    pub burden: Rule,
    /// Healing kits at or under this many.
    pub kits: Rule,
    /// Ammunition for the launcher in hand at or under this many.
    pub ammo: Rule,
    /// Vitae penalty at or over this percent.
    pub vitae: Rule,
    /// A route walked once at its end, or a dungeon explored; `at` is not used.
    pub route: Rule,
    /// After Stop Macro On No Components.
    pub no_components: Home,
    /// After Recall When Low On Components.
    pub low_components: Home,
    /// After Stop Macro When Pack Full.
    pub pack_full: Home,
    /// After the time limit, or no progress.
    pub other: Home,
}

impl Default for EndRules {
    fn default() -> Self {
        Self {
            burden: off(100),
            kits: off(2),
            ammo: off(50),
            vitae: off(10),
            route: off(0),
            no_components: Home::Stay,
            low_components: Home::Lifestone,
            pack_full: Home::Stay,
            other: Home::Stay,
        }
    }
}

/// The bounds of each rule's line.
pub const BURDEN: (u32, u32) = (10, 300);
pub const KITS: (u32, u32) = (0, 1000);
pub const AMMO: (u32, u32) = (0, 5000);
pub const VITAE: (u32, u32) = (1, 40);

/// A rule and its keys in the file: the switch, the line with its bounds, and the recall.
struct Kept<'a> {
    rule: &'a mut Rule,
    on: &'static str,
    at: &'static str,
    bounds: (u32, u32),
    home: &'static str,
}

impl EndRules {
    /// Each rule with its keys.
    fn rules(&mut self) -> [Kept<'_>; 5] {
        let kept = |rule, on, at, bounds, home| Kept {
            rule,
            on,
            at,
            bounds,
            home,
        };
        [
            kept(
                &mut self.burden,
                "stop_encumbered",
                "encumbered_at",
                BURDEN,
                "encumbered_recall",
            ),
            kept(
                &mut self.kits,
                "stop_low_kits",
                "low_kits",
                KITS,
                "low_kits_recall",
            ),
            kept(
                &mut self.ammo,
                "stop_low_ammo",
                "low_ammo",
                AMMO,
                "low_ammo_recall",
            ),
            kept(
                &mut self.vitae,
                "stop_vitae",
                "vitae_at",
                VITAE,
                "vitae_recall",
            ),
            kept(
                &mut self.route,
                "stop_route_end",
                "",
                (0, 0),
                "route_end_recall",
            ),
        ]
    }

    fn homes(&mut self) -> [(&mut Home, &'static str); 4] {
        [
            (&mut self.no_components, "no_components_recall"),
            (&mut self.low_components, "low_components_recall"),
            (&mut self.pack_full, "pack_full_recall"),
            (&mut self.other, "other_stop_recall"),
        ]
    }

    /// From the `[keep_hunting]` table; what was wrong, if anything.
    #[must_use]
    pub fn read(doc: &toml::Table) -> (Self, Option<String>) {
        let mut s = Self::default();
        let mut why = None;
        let mut home = |key: &str, into: &mut Home| {
            let Some(v) = doc.get(key) else { return };
            match v.as_str().and_then(Home::from_word) {
                Some(h) => *into = h,
                None => why = Some(format!("{key} {v} is not one it knows.")),
            }
        };
        for (h, key) in s.homes() {
            home(key, h);
        }
        for k in s.rules() {
            home(k.home, &mut k.rule.home);
            if let Some(b) = doc.get(k.on).and_then(toml::Value::as_bool) {
                k.rule.on = b;
            }
            if let Some(v) = doc.get(k.at).and_then(toml::Value::as_integer) {
                let (lo, hi) = k.bounds;
                k.rule.at = u32::try_from(v.clamp(i64::from(lo), i64::from(hi))).unwrap_or(lo);
            }
        }
        (s, why)
    }

    /// Into the `[keep_hunting]` table, what differs from the defaults.
    pub fn write_into(mut self, doc: &mut toml::Table) {
        let mut usual = Self::default();
        for ((h, key), (d, _)) in self.homes().into_iter().zip(usual.homes()) {
            if h != d {
                doc.insert(key.into(), h.word().into());
            }
        }
        for (k, d) in self.rules().into_iter().zip(usual.rules()) {
            if k.rule.on != d.rule.on {
                doc.insert(k.on.into(), k.rule.on.into());
            }
            if k.rule.at != d.rule.at {
                doc.insert(k.at.into(), i64::from(k.rule.at).into());
            }
            if k.rule.home != d.rule.home {
                doc.insert(k.home.into(), k.rule.home.word().into());
            }
        }
    }

    /// The recall after the watchdog's `stop`.
    #[must_use]
    pub fn after(&self, stop: &HardStop) -> Home {
        match stop {
            HardStop::PackFull => self.pack_full,
            HardStop::ComponentsOut => self.no_components,
            HardStop::SessionLimit(_) | HardStop::NoProgress { .. } => self.other,
            // At the lifestone already, not in the world, or not to go on without the player.
            HardStop::Died
            | HardStop::Deaths { .. }
            | HardStop::ServerSessionLimit(_)
            | HardStop::Away(_)
            | HardStop::Lag(_)
            | HardStop::Disconnected => Home::Stay,
        }
    }
}

/// What the stops look at. `None` where it isn't known now: the stop waits as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Facts {
    /// The burden in percent of capacity.
    pub burden: Option<u32>,
    pub kits: Option<u32>,
    /// The launcher in hand's kind of ammunition, and how many of it are carried.
    pub ammo: Option<(u32, u32)>,
    /// The bundles carried make more of it, so it isn't low yet.
    pub ammo_makes: bool,
    pub vitae: Option<u32>,
    pub route_done: Option<bool>,
}

/// How long the ammunition must stay low, seconds: the crafter may be making more.
pub const AMMO_HOLD: f64 = 15.0;
/// How long anything else must hold.
pub const HOLD: f64 = 2.0;
/// A stop of the watchdog's this soon after the start recalls nowhere, seconds: what caused it
/// was so before the run.
pub const JUST_STARTED: f64 = 10.0;

/// One stop's state in a run: it fires only once it has been seen not to hold.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Arm {
    seen: bool,
    armed: bool,
    since: Option<f64>,
}

impl Arm {
    /// One look: whether it holds since long enough, and whether the run began with it so.
    fn see(&mut self, holds: bool, now: f64, hold: f64) -> (bool, bool) {
        let first = !std::mem::replace(&mut self.seen, true);
        if !holds {
            self.armed = true;
            self.since = None;
            return (false, false);
        }
        let since = *self.since.get_or_insert(now);
        (self.armed && now - since >= hold, first)
    }
}

/// The stops watched over a run.
#[derive(Debug, Clone, Default)]
pub struct EndWatch {
    began: Option<f64>,
    arms: [Arm; 5],
    ammo_kind: u32,
    /// Rules as they were last look: one switched on or moved is looked at afresh.
    rules: Option<EndRules>,
}

/// What the stops say of a look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    No,
    /// Said once: the run began past this stop's line.
    Note(String),
    /// The run stops: why, and the recall then.
    Stop(String, Home),
}

impl EndWatch {
    /// How long the run has gone, or went until it stopped just now.
    #[must_use]
    pub fn ran(&self, now: f64) -> f64 {
        self.began.map_or(0.0, |t| now - t)
    }

    /// The run is over: the next one starts afresh.
    pub fn over(&mut self) {
        *self = Self::default();
    }

    /// One look while the run goes.
    pub fn look(&mut self, rules: &EndRules, now: f64, f: &Facts) -> Ended {
        self.began.get_or_insert(now);
        let was = self.rules.replace(*rules).unwrap_or(*rules);
        for (arm, (old, new)) in self.arms.iter_mut().zip([
            (was.burden, rules.burden),
            (was.kits, rules.kits),
            (was.ammo, rules.ammo),
            (was.vitae, rules.vitae),
            (was.route, rules.route),
        ]) {
            if (old.on, old.at) != (new.on, new.at) {
                *arm = Arm::default();
            }
        }
        if let Some((kind, _)) = f.ammo {
            if std::mem::replace(&mut self.ammo_kind, kind) != kind {
                self.arms[2] = Arm::default();
            }
        }
        let looks = [
            (
                rules.burden,
                f.burden
                    .map(|b| (b >= rules.burden.at, format!("Burden limit reached ({b}%)"))),
                HOLD,
            ),
            (
                rules.kits,
                f.kits.map(|n| {
                    (
                        n <= rules.kits.at,
                        format!("Low healing kit supply ({n} remaining)"),
                    )
                }),
                HOLD,
            ),
            (
                rules.ammo,
                f.ammo.map(|(_, n)| {
                    (
                        n <= rules.ammo.at && !f.ammo_makes,
                        format!("Low ammunition ({n} remaining)"),
                    )
                }),
                AMMO_HOLD,
            ),
            (
                rules.vitae,
                f.vitae
                    .map(|v| (v >= rules.vitae.at, format!("High Vitae Penalty ({v}%)"))),
                HOLD,
            ),
            (
                rules.route,
                f.route_done.map(|done| (done, "Route complete".to_owned())),
                0.0,
            ),
        ];
        let mut note = Ended::No;
        for (i, (rule, look, hold)) in looks.into_iter().enumerate() {
            let Some((holds, why)) = look.filter(|_| rule.on) else {
                continue;
            };
            let (fires, began_so) = self.arms[i].see(holds, now, hold);
            if fires {
                return Ended::Stop(why, rule.home);
            }
            // A route finished before the start is said by the route walk itself.
            if began_so && i < 4 {
                note = Ended::Note(format!(
                    "{why} at startup. The macro will stop for this reason only if it clears and then returns."
                ));
            }
        }
        note
    }
}

/// What a spell recall needs to know, read when it may act.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Caster {
    pub knows: bool,
    pub trained: bool,
    /// A wand, staff or orb is in hand.
    pub held: bool,
    /// How many casters the pack holds.
    pub in_pack: usize,
    pub magic_mode: bool,
    pub mana: u32,
    pub cost: u32,
}

/// What the recall does this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Go {
    Wait,
    /// Send `/lifestone`.
    Lifestone,
    /// Take up the pack's caster of this number.
    Wield(usize),
    MagicMode,
    Cast(u32),
    /// It is over, and this is why.
    Over(String),
    /// It took the character away.
    Landed,
}

/// Why a spell has not gone yet.
const LOW_MANA: &str = "insufficient mana is available";
const NO_COMPS: &str = "required spell components are missing";

/// Between tries to take up a caster or switch to magic mode, seconds.
const READY_RETRY: f64 = 2.0;

/// The refusals that no other try would change, and what they say.
pub const NO_LIFESTONE_TIE: u32 = 0x049E;
pub const NO_PORTAL_TIE: u32 = 0x04A3;

/// The recall under way after a stop.
#[derive(Debug, Clone, PartialEq)]
pub struct Recall {
    home: Home,
    began: f64,
    tries: Tries,
    ready_at: f64,
    wields: usize,
    /// Another way to say why it has not gone: too little mana, or no components.
    trouble: Option<&'static str>,
}

impl Recall {
    #[must_use]
    pub fn new(home: Home, s: &Seen) -> Option<Self> {
        (home != Home::Stay).then(|| Self {
            home,
            began: s.now,
            tries: Tries::ready(s),
            ready_at: s.now,
            wields: 0,
            trouble: None,
        })
    }

    #[must_use]
    pub const fn home(&self) -> Home {
        self.home
    }

    fn over(&self, why: &str) -> Go {
        Go::Over(format!("{why} Your character will remain here."))
    }

    fn gave_up(&self, n: u32) -> Go {
        if let Some(t) = self.trouble {
            return self.over(&format!("{} could not be cast: {t}.", self.home.name()));
        }
        if self.home == Home::Lifestone {
            return Go::Over(format!(
                "The lifestone recall command failed to teleport your character after {n} attempts."
            ));
        }
        self.over(&format!(
            "{} failed to teleport your character after {n} attempts.",
            self.home.name()
        ))
    }

    /// The server's refusal code: a tie that was never made ends it at once.
    pub fn refused(&mut self, code: u32) -> Option<Go> {
        let Home::Spell(_) = self.home else {
            return None;
        };
        let name = self.home.name();
        match code {
            NO_LIFESTONE_TIE => Some(self.over(&format!(
                "{name} requires a lifestone linked with Lifestone Tie."
            ))),
            NO_PORTAL_TIE => Some(self.over(&match self.home {
                Home::Spell(PORTAL_RECALL) => {
                    format!(
                        "{name} requires a previously used portal. No destination is available."
                    )
                }
                _ => format!(
                    "{name} requires a portal linked with the corresponding Portal Tie spell."
                ),
            })),
            pyreal_automation::activity::NO_COMPONENTS => {
                self.trouble = Some(NO_COMPS);
                None
            }
            _ => None,
        }
    }

    /// One frame. `busy` is the client still at another action, or the player at the controls;
    /// `caster` is read only when a spell may go.
    pub fn step(&mut self, s: &Seen, busy: bool, caster: impl FnOnce() -> Option<Caster>) -> Go {
        match self.tries.travel(s) {
            Some(TryStep::Landed) => return Go::Landed,
            Some(_) => return Go::Wait,
            None => {}
        }
        let Home::Spell(id) = self.home else {
            return match self.tries.due(LIFESTONE_RETRY, s) {
                TryStep::Fire => Go::Lifestone,
                TryStep::GaveUp(n) => self.gave_up(n),
                TryStep::Wait | TryStep::Landed => Go::Wait,
            };
        };
        if !s.alive {
            return Go::Over("Recall canceled on death.".to_owned());
        }
        if s.now - self.began >= GIVE_UP_AFTER {
            return self.gave_up(self.tries.fires());
        }
        if busy || s.now < self.ready_at || !self.tries.is_due(SPELL_RETRY, s) {
            return Go::Wait;
        }
        let Some(c) = caster() else {
            return Go::Wait;
        };
        let name = self.home.name();
        if !c.knows {
            return self.over(&format!("You have not learned {name}."));
        }
        if !c.trained {
            return self.over(&format!("{name} requires Item Enchantment."));
        }
        if !c.held {
            if c.in_pack == 0 || self.wields >= 2 * c.in_pack {
                return self.over(&format!(
                    "{name} requires a wand, staff or orb you can equip."
                ));
            }
            self.ready_at = s.now + READY_RETRY;
            self.wields += 1;
            return Go::Wield((self.wields - 1) % c.in_pack);
        }
        if !c.magic_mode {
            self.ready_at = s.now + READY_RETRY;
            return Go::MagicMode;
        }
        // It comes back with time; the give up says so if it doesn't.
        if c.mana < c.cost {
            self.trouble = Some(LOW_MANA);
            return Go::Wait;
        }
        if self.trouble == Some(LOW_MANA) {
            self.trouble = None;
        }
        match self.tries.due(SPELL_RETRY, s) {
            TryStep::Fire => Go::Cast(id),
            TryStep::GaveUp(n) => self.gave_up(n),
            TryStep::Wait | TryStep::Landed => Go::Wait,
        }
    }
}

#[cfg(test)]
#[path = "end_rules_tests.rs"]
mod tests;
