//! Keep Hunting While I Am Away: Auto-Combat going on with nobody at the keyboard, recovery after a
//! death, and the tally the While You Were Away report reads back from the log.
//!
//! [`keep_hunting`] makes three activities of the `combat_unattended` feature over one shared
//! state. The tally never takes a turn: it notes where the hunt began, counts kills, experience
//! and components used, writes a line of them every ten minutes and when the run ends, and sees
//! each death. Death recovery then takes the turn at the buffs' priority, after Auto-Heal and
//! after Auto-Buff (added before it), so Auto-Combat waits: it waits out the respawn, counts the
//! vitae, waits for the buffs the death took off to come back, and goes back to where the
//! character died by the cheapest journey. The corpse run takes the corpse back, its actions gated
//! by Auto-Loot's rule as well, and death recovery then walks back to where the hunt began.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use pyreal_plugin_api::combat::Side;
use pyreal_plugin_api::{AutoDomain, BotFeature, CombatEvent, LogCat};

use crate::action::{Action, ActionKind};
use crate::activity::{Activity, After, Answer, Priority, Report, Signal, Step, View, Want};
use crate::clock::Budget;
use crate::command::Command;
use crate::inventory::Source;
use crate::world::Place;

/// The feature's name, which its tally lines start with.
pub const NAME: &str = "Keep Hunting While I Am Away";
/// Death recovery's name in the log.
pub const RECOVERY: &str = "Death recovery";
/// The corpse run's name in the log.
pub const CORPSE: &str = "Corpse recovery";

/// How the tally's lines begin, after the feature's name.
pub const SO_FAR: &str = "So far: ";
/// How the components' tally line begins.
pub const USED_SO_FAR: &str = "Components used so far: ";
/// How the line of where the hunt began starts.
pub const HUNTING: &str = "Hunting ";

/// Keep Hunting's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct AwaySettings {
    /// Take the corpse back after a death, where the world allows looting it.
    pub corpse: bool,
    /// The least time from a death to the respawn.
    pub respawn_after: Duration,
    /// How long the buffs are waited for once none has landed for this long.
    pub rebuff_wait: Duration,
    /// How long a journey back may take.
    pub journey_timeout: Duration,
    /// How long the corpse is looked for where the character died.
    pub corpse_wait: Duration,
    /// How often the tally is written.
    pub tally_every: Duration,
    /// Closer than this to where it is going, it does not go.
    pub near: f32,
}

impl Default for AwaySettings {
    fn default() -> Self {
        Self {
            corpse: true,
            respawn_after: Duration::from_secs(5),
            rebuff_wait: Duration::from_secs(30),
            journey_timeout: Duration::from_secs(15 * 60),
            corpse_wait: Duration::from_secs(10),
            tally_every: Duration::from_secs(10 * 60),
            near: 20.0,
        }
    }
}

/// Where recovery after a death stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Recovering {
    /// Hunting: no death to recover from.
    Hunting,
    /// Dead, waiting to come back to life.
    Dead,
    /// Back to life, waiting for the buffs the death took off.
    Rebuff { since: Duration, landed: Duration },
    /// Going back to where it died.
    Back { sent: bool, tries: u32 },
    /// Taking the corpse back.
    Corpse(CorpseStep),
    /// Walking back to where the hunt began.
    Return { sent: bool },
}

/// The corpse run's step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CorpseStep {
    /// Looking for the corpse since a time.
    Looking(Duration),
    /// Walking to it.
    Walking,
    /// Opening it.
    Opening,
    /// Taking an item out.
    Taking(u32),
}

/// A death, as the tally saw it.
#[derive(Debug, Clone, PartialEq)]
pub struct Death {
    pub at: Duration,
    pub place: Option<Place>,
    pub killer: Option<String>,
    /// The buffs on the character before it died, by category.
    pub buffs: BTreeSet<u32>,
}

#[derive(Debug, Default)]
struct State {
    settings: AwaySettings,
    /// The last tick the tally saw: a run begins when it has seen none.
    seen: bool,
    /// Where the hunt began.
    anchor: Option<Place>,
    /// Where a hunt of a route, an area or a dungeon's rooms goes on from.
    resume: Option<crate::hunt::Resume>,
    deaths_seen: u32,
    experience: (u64, u64),
    luminance: (u64, u64),
    kills: u32,
    /// Components carried at the last tick, and how many of each were used since the start.
    components: BTreeMap<u32, u32>,
    used: BTreeMap<u32, u32>,
    names: BTreeMap<u32, String>,
    tallied: Duration,
    /// The last monster to strike the character, and when.
    struck_by: Option<(String, Duration)>,
    position: Option<Place>,
    buffs: BTreeSet<u32>,
    phase: Option<Recovering>,
    death: Option<Death>,
    deaths: u32,
    corpse_items: u32,
    /// Each activity's lines for the log, which puts its name before each.
    notes: Vec<String>,
    recovery_notes: Vec<String>,
    corpse_notes: Vec<String>,
    doing: Option<String>,
}

type Shared = Rc<RefCell<State>>;

impl State {
    fn phase(&self) -> Recovering {
        self.phase.clone().unwrap_or(Recovering::Hunting)
    }

    fn tally(&self) -> Vec<String> {
        let mut out = vec![format!(
            "{SO_FAR}{} kills, {} experience, {} luminance.",
            self.kills,
            self.experience.1.saturating_sub(self.experience.0),
            self.luminance.1.saturating_sub(self.luminance.0)
        )];
        let used: Vec<String> = self
            .used
            .iter()
            .filter(|(_, n)| **n > 0)
            .map(|(id, n)| {
                let name = self
                    .names
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| format!("component {id}"));
                format!("{} {n}", crate::buff::plural(&name))
            })
            .collect();
        if !used.is_empty() {
            out.push(format!("{USED_SO_FAR}{}.", used.join(", ")));
        }
        out
    }
}

/// Map coordinates of an outdoor place, as the radar shows them; `None` indoors.
#[must_use]
pub fn coords(p: &Place) -> Option<String> {
    const BLOCK: f64 = 192.0;
    const UNIT: f64 = 240.0;
    const ORIGIN: f64 = 101.95;
    if p.cell & 0xFFFF >= 0x100 {
        return None;
    }
    let bx = f64::from(p.cell >> 24);
    let by = f64::from((p.cell >> 16) & 0xFF);
    let ew = (bx * BLOCK + f64::from(p.x)) / UNIT - ORIGIN;
    let ns = (by * BLOCK + f64::from(p.y)) / UNIT - ORIGIN;
    let half = |v: f64, plus: char, minus: char| {
        format!("{:.1}{}", v.abs(), if v < 0.0 { minus } else { plus })
    };
    Some(format!("{} {}", half(ns, 'N', 'S'), half(ew, 'E', 'W')))
}

/// Where a place is, as a line says it: "around 41.2N 33.6E", or "indoors".
#[must_use]
pub fn where_words(p: Option<&Place>) -> String {
    match p.and_then(coords) {
        Some(c) => format!("around {c}"),
        None => "indoors".to_owned(),
    }
}

/// Keep Hunting's activities, all of feature `combat_unattended`, and the client's hold on them.
/// Added after Auto-Buff, so the buffs come back before it goes on.
#[must_use]
pub fn keep_hunting<C: From<Command> + 'static>(
    settings: AwaySettings,
) -> (Vec<Box<dyn Activity<C>>>, AwayHandle) {
    let s: Shared = Rc::new(RefCell::new(State {
        settings,
        ..State::default()
    }));
    (
        vec![
            Box::new(Tally { s: Rc::clone(&s) }),
            Box::new(Recovery { s: Rc::clone(&s) }),
            Box::new(CorpseRun { s: Rc::clone(&s) }),
        ],
        AwayHandle { s },
    )
}

/// The client's hold on Keep Hunting.
#[derive(Debug, Clone)]
pub struct AwayHandle {
    s: Shared,
}

impl AwayHandle {
    #[must_use]
    pub fn settings(&self) -> AwaySettings {
        self.s.borrow().settings.clone()
    }

    pub fn set_settings(&self, settings: AwaySettings) {
        self.s.borrow_mut().settings = settings;
    }

    /// Where recovery after a death stands.
    #[must_use]
    pub fn recovering(&self) -> Recovering {
        self.s.borrow().phase()
    }

    /// The deaths since the run began.
    #[must_use]
    pub fn deaths(&self) -> u32 {
        self.s.borrow().deaths
    }

    /// The kills since the run began.
    #[must_use]
    pub fn kills(&self) -> u32 {
        self.s.borrow().kills
    }

    /// Where the hunt began.
    #[must_use]
    pub fn anchor(&self) -> Option<Place> {
        self.s.borrow().anchor
    }

    /// After a death, go back to where `resume` says the hunt left off (the last route point
    /// reached, the area's middle, the last room visited) rather than where it began.
    pub fn set_resume(&self, resume: crate::hunt::Resume) {
        self.s.borrow_mut().resume = Some(resume);
    }
}

fn act<C: From<Command>>(kind: ActionKind, domain: AutoDomain, c: Command, what: &str) -> Step<C> {
    Step::Act(Action::command(kind, Some(domain), C::from(c), what))
}

fn far(a: Option<Place>, b: Option<&Place>, metres: f32) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.moved_from(b, metres),
        _ => false,
    }
}

/// Sees everything while the feature is on and never takes a turn: the run's start, kills,
/// experience, components and deaths, and the tally lines.
struct Tally {
    s: Shared,
}

impl<C: From<Command>> Activity<C> for Tally {
    fn id(&self) -> &str {
        "keep-hunting"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Idle
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::CombatUnattended)
    }

    fn see(&mut self, view: &View<'_>) {
        let w = view.world;
        let now = view.now;
        let mut s = self.s.borrow_mut();
        if !s.seen {
            s.seen = true;
            s.anchor = w.position;
            s.deaths_seen = w.deaths;
            s.experience = (w.experience, w.experience);
            s.luminance = (w.luminance, w.luminance);
            s.kills = 0;
            s.deaths = 0;
            s.used.clear();
            s.components = w
                .character
                .as_ref()
                .map(|c| c.components.clone())
                .unwrap_or_default();
            s.tallied = now;
            s.phase = Some(Recovering::Hunting);
            s.death = None;
            s.struck_by = None;
            let line = format!("{HUNTING}{}.", where_words(w.position.as_ref()));
            s.notes.push(line);
        }
        s.experience.1 = s.experience.1.max(w.experience);
        s.luminance.1 = s.luminance.1.max(w.luminance);
        for e in &w.combat {
            match e {
                CombatEvent::Kill { own: true, .. } => s.kills += 1,
                CombatEvent::Damage {
                    side: Side::Taken,
                    name,
                    ..
                } => s.struck_by = Some((name.clone(), now)),
                _ => {}
            }
        }
        if let Some(c) = &w.character {
            for (id, n) in &c.components {
                let was = s.components.get(id).copied().unwrap_or(*n);
                if *n < was {
                    *s.used.entry(*id).or_default() += was - n;
                }
                if !s.names.contains_key(id) {
                    let name = c.book.catalogue.component_name(*id);
                    s.names.insert(*id, name);
                }
            }
            s.components.clone_from(&c.components);
            if c.health.0 > 0 && w.deaths <= s.deaths_seen {
                s.buffs = c
                    .effects
                    .iter()
                    .filter(|e| e.left.is_some())
                    .map(|e| e.category)
                    .collect();
            }
        }
        if w.deaths > s.deaths_seen {
            s.deaths_seen = w.deaths;
            s.deaths += 1;
            let killer = s
                .struck_by
                .take()
                .filter(|(_, t)| now.saturating_sub(*t) < Duration::from_secs(30))
                .map(|(n, _)| n);
            let place = s.position.or(w.position);
            let line = match &killer {
                Some(k) => format!("Died {} to {}.", where_words(place.as_ref()), a_name(k)),
                None => format!("Died {}.", where_words(place.as_ref())),
            };
            let buffs = std::mem::take(&mut s.buffs);
            s.death = Some(Death {
                at: now,
                place,
                killer,
                buffs,
            });
            s.phase = Some(Recovering::Dead);
            s.doing = Some("Waiting for respawn.".into());
            s.recovery_notes.push(line);
        }
        if matches!(s.phase(), Recovering::Hunting) && w.position.is_some() {
            s.position = w.position;
        }
        if now.saturating_sub(s.tallied) >= s.settings.tally_every {
            s.tallied = now;
            let t = s.tally();
            s.notes.extend(t);
        }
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

    /// The run ended: the last tally, and the next turn on begins a new one.
    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        if s.seen {
            let t = s.tally();
            s.notes.extend(t);
            s.seen = false;
            s.phase = None;
            s.doing = None;
        }
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.s.borrow_mut().notes)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        if !s.seen {
            return Report {
                settings: Some(settings_line(&s.settings)),
                ..Report::default()
            };
        }
        let deaths = match s.deaths {
            0 => String::new(),
            1 => " 1 death.".to_owned(),
            n => format!(" {n} deaths."),
        };
        Report {
            settings: Some(settings_line(&s.settings)),
            doing: Some(s.doing.clone().unwrap_or_else(|| {
                format!(
                    "Hunting {}. {} kills so far.{deaths}",
                    where_words(s.anchor.as_ref()),
                    s.kills
                )
            })),
            warning: !matches!(s.phase(), Recovering::Hunting),
            ..Report::default()
        }
    }
}

/// The row's settings line.
fn settings_line(s: &AwaySettings) -> String {
    if s.corpse {
        "After respawning, the character rebuffs and returns to recover items from the corpse."
            .to_owned()
    } else {
        "After respawning, the character rebuffs and returns to the location of death. The hunt resumes without recovering items from the corpse.".to_owned()
    }
}

/// A monster's name with "a" or "an" before it.
#[must_use]
pub fn a_name(name: &str) -> String {
    let vowel = name
        .chars()
        .next()
        .is_some_and(|c| "AEIOUaeiou".contains(c));
    if vowel {
        format!("an {name}")
    } else {
        format!("a {name}")
    }
}

/// Recovery after a death: the respawn, the vitae, the buffs, the way back and the walk back to
/// where the hunt began.
struct Recovery {
    s: Shared,
}

impl Recovery {
    fn note(s: &mut State, line: String) {
        s.recovery_notes.push(line);
    }
}

impl<C: From<Command>> Activity<C> for Recovery {
    fn id(&self) -> &str {
        "death-recovery"
    }

    fn name(&self) -> &str {
        RECOVERY
    }

    /// Safety while the character lies dead, so nothing casts or heals then; the buffs' after.
    fn priority(&self) -> Priority {
        if self.s.borrow().phase() == Recovering::Dead {
            Priority::Safety
        } else {
            Priority::Buffs
        }
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::CombatUnattended)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved, Signal::BuffLanded]
    }

    fn stall_after(&self) -> Duration {
        Duration::from_secs(5 * 60)
    }

    fn want(&mut self, _: &View<'_>) -> Option<Want> {
        let s = self.s.borrow();
        let why = match s.phase() {
            Recovering::Hunting | Recovering::Corpse(_) => return None,
            Recovering::Dead => "The character has died. Waiting for respawn.",
            Recovering::Rebuff { .. } => "Waiting for buffs lost on death to be restored.",
            Recovering::Back { .. } => "Returning to the location of death.",
            Recovering::Return { .. } => {
                "Returning to where the hunt left off or, if unknown, the starting point."
            }
        };
        Some(Want::because(why))
    }

    #[allow(clippy::too_many_lines)]
    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let w = view.world;
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let Some(death) = s.death.clone() else {
            s.phase = Some(Recovering::Hunting);
            return Step::Working;
        };
        match s.phase() {
            Recovering::Hunting | Recovering::Corpse(_) => Step::Working,
            Recovering::Dead => {
                let alive = w.character.as_ref().is_some_and(|c| c.health.0 > 0);
                let waited = now.saturating_sub(death.at) >= s.settings.respawn_after;
                if !(alive && waited) {
                    return Step::Working;
                }
                let line = if w.vitae > 0 {
                    format!("Came back to life with {} percent vitae.", w.vitae)
                } else {
                    "Came back to life with no vitae.".to_owned()
                };
                Self::note(&mut s, line);
                s.phase = Some(Recovering::Rebuff {
                    since: now,
                    landed: now,
                });
                s.doing = Some("Waiting for buffs lost on death to be restored.".into());
                Step::Working
            }
            Recovering::Rebuff { since, mut landed } => {
                if w.signals.contains(&Signal::BuffLanded) {
                    landed = now;
                }
                let back: BTreeSet<u32> = w
                    .character
                    .as_ref()
                    .map(|c| {
                        c.effects
                            .iter()
                            .filter(|e| e.left.is_some())
                            .map(|e| e.category)
                            .collect()
                    })
                    .unwrap_or_default();
                let all = death.buffs.is_subset(&back);
                let quiet = now.saturating_sub(landed.max(since)) >= s.settings.rebuff_wait;
                if !all && !quiet {
                    s.phase = Some(Recovering::Rebuff { since, landed });
                    return Step::Working;
                }
                let had = death.buffs.len();
                if had > 0 {
                    let on = death.buffs.intersection(&back).count();
                    let line = if on == had {
                        format!("All {had} buffs have been restored.")
                    } else {
                        format!(
                            "{on} of {had} buffs restored. Recovery continued without the remaining {}.",
                            had - on
                        )
                    };
                    Self::note(&mut s, line);
                }
                s.phase = Some(Recovering::Back {
                    sent: false,
                    tries: 0,
                });
                s.doing = Some("Returning to the location of death.".into());
                Step::Working
            }
            Recovering::Back { sent: true, .. } | Recovering::Return { sent: true } => {
                Step::Working
            }
            Recovering::Back { sent: false, tries } => {
                let to = death.place.or(s.anchor);
                if !far(to, w.position.as_ref(), s.settings.near) || to.is_none() {
                    s.phase = Some(Recovering::Corpse(CorpseStep::Looking(now)));
                    s.doing = Some("Searching for the corpse.".into());
                    return Step::Working;
                }
                s.phase = Some(Recovering::Back { sent: true, tries });
                let timeout = s.settings.journey_timeout;
                let Some(to) = to else {
                    return Step::Working;
                };
                Step::Act(
                    Action::command(
                        ActionKind::Move,
                        Some(AutoDomain::Nav),
                        C::from(Command::Journey(to)),
                        "going back to where the character died",
                    )
                    .with_timeout(timeout),
                )
            }
            Recovering::Return { sent: false } => {
                let left_off = s.resume.as_ref().and_then(|r| *r.borrow());
                let to = left_off.or(s.anchor);
                if !far(to, w.position.as_ref(), s.settings.near) {
                    let mins = now.saturating_sub(death.at).as_secs() / 60;
                    let back = if left_off.is_some() {
                        "Back where the hunt left off"
                    } else {
                        "Back where the hunt began"
                    };
                    let line = match mins {
                        0 => format!("{back} within a minute of the death."),
                        1 => format!("{back} a minute after the death."),
                        n => format!("{back} {n} minutes after the death."),
                    };
                    Self::note(&mut s, line);
                    s.phase = Some(Recovering::Hunting);
                    s.death = None;
                    s.doing = None;
                    return Step::Done(String::new());
                }
                s.phase = Some(Recovering::Return { sent: true });
                let timeout = s.settings.journey_timeout;
                let Some(to) = to else {
                    return Step::Working;
                };
                Step::Act(
                    Action::command(
                        ActionKind::Move,
                        Some(AutoDomain::Nav),
                        C::from(Command::Journey(to)),
                        "walking back to where the hunt began",
                    )
                    .with_timeout(timeout),
                )
            }
        }
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        let ok = matches!(answer, Answer::Done);
        let why = match answer {
            Answer::Done => String::new(),
            Answer::Failed(w) | Answer::Refused(w) => w.clone(),
            Answer::TimedOut => "it took too long".into(),
        };
        match s.phase() {
            Recovering::Back { tries, .. } => {
                if ok {
                    let line = way_back(view.world.journeys.last());
                    Self::note(&mut s, line);
                    s.phase = Some(Recovering::Corpse(CorpseStep::Looking(view.now)));
                    s.doing = Some("Searching for the corpse.".into());
                } else {
                    Self::note(
                        &mut s,
                        format!("The return attempt failed because {why}. Retrying."),
                    );
                    s.phase = Some(Recovering::Back {
                        sent: false,
                        tries: tries + 1,
                    });
                }
            }
            Recovering::Return { .. } => {
                if !ok {
                    Self::note(
                        &mut s,
                        format!("The return to the hunt failed because {why}. Retrying."),
                    );
                }
                s.phase = Some(Recovering::Return { sent: false });
            }
            _ => {}
        }
        After::More
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.s.borrow_mut().recovery_notes)
    }

    /// Told to try again: what was sent is forgotten, and the death is still recovered from.
    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        match s.phase() {
            Recovering::Back { tries, .. } => {
                s.phase = Some(Recovering::Back { sent: false, tries });
            }
            Recovering::Return { .. } => s.phase = Some(Recovering::Return { sent: false }),
            _ => {}
        }
    }
}

/// How the way back went, as the log says it.
#[must_use]
pub fn way_back(j: Option<&crate::world::Journey>) -> String {
    let Some(j) = j else {
        return "Returned to the location of death.".to_owned();
    };
    let mut by = Vec::new();
    match j.recalls {
        0 => {}
        1 => by.push("1 recall".to_owned()),
        n => by.push(format!("{n} recalls")),
    }
    match j.portals {
        0 => {}
        1 => by.push("1 portal".to_owned()),
        n => by.push(format!("{n} portals")),
    }
    // Whole metres, written without a cast.
    let walked = format!("{:.0}", j.walked.max(0.0));
    match (by.is_empty(), walked.as_str()) {
        (true, w) => format!("Walked {w} meters back to the location of death."),
        (false, "0") => format!(
            "Returned to the location of death via {}.",
            by.join(" and ")
        ),
        (false, w) => format!(
            "Returned to the location of death via {}, including {w} meters on foot.",
            by.join(" and ")
        ),
    }
}

/// The corpse run: walks to the character's own corpse, opens it and takes everything back. Its
/// actions are gated by Auto-Loot's rule as well, so a world that doesn't allow looting leaves
/// the corpse.
struct CorpseRun {
    s: Shared,
}

impl CorpseRun {
    fn done(s: &mut State, line: String) {
        s.corpse_notes.push(line);
        s.phase = Some(Recovering::Return { sent: false });
        s.doing =
            Some("Returning to where the hunt left off or, if unknown, the starting point.".into());
    }
}

impl<C: From<Command>> Activity<C> for CorpseRun {
    fn log_cat(&self) -> LogCat {
        LogCat::Looting
    }

    fn id(&self) -> &str {
        "corpse-recovery"
    }

    fn name(&self) -> &str {
        CORPSE
    }

    fn priority(&self) -> Priority {
        Priority::Buffs
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::CombatUnattended)
    }

    fn also_gated_by(&self) -> &[BotFeature] {
        &[BotFeature::Loot]
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved]
    }

    fn want(&mut self, _: &View<'_>) -> Option<Want> {
        let s = self.s.borrow();
        matches!(s.phase(), Recovering::Corpse(_))
            .then(|| Want::because("Recovering items from the corpse."))
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let Recovering::Corpse(step) = s.phase() else {
            return Step::Working;
        };
        if !s.settings.corpse {
            Self::done(
                &mut s,
                "Corpse recovery skipped according to the current settings.".into(),
            );
            return Step::Working;
        }
        let inv = view.world.inventory.as_deref();
        let corpse = inv.and_then(|i| i.containers.iter().find(|c| c.source == Source::Mine));
        let Some(c) = corpse else {
            if let CorpseStep::Looking(since) = step {
                if view.now.saturating_sub(since) >= s.settings.corpse_wait {
                    Self::done(
                        &mut s,
                        "No corpse was found at the location of death. Recovery skipped.".into(),
                    );
                }
            } else {
                let n = s.corpse_items;
                Self::done(&mut s, took(n));
            }
            return Step::Working;
        };
        let id = c.id;
        match step {
            CorpseStep::Looking(_) if c.distance > 2.0 => {
                s.phase = Some(Recovering::Corpse(CorpseStep::Walking));
                act(
                    ActionKind::Move,
                    AutoDomain::Nav,
                    Command::WalkTo {
                        object: id,
                        metres: 1.5,
                    },
                    "walking to the corpse",
                )
            }
            CorpseStep::Looking(_) | CorpseStep::Walking if !c.open => {
                s.corpse_items = 0;
                s.phase = Some(Recovering::Corpse(CorpseStep::Opening));
                act(
                    ActionKind::Use,
                    AutoDomain::Loot,
                    Command::Use(id),
                    "opening the corpse",
                )
            }
            CorpseStep::Opening if !c.open => Step::Working,
            CorpseStep::Taking(_)
            | CorpseStep::Opening
            | CorpseStep::Looking(_)
            | CorpseStep::Walking => {
                let Some(me) = inv.and_then(crate::inventory::Inventory::me) else {
                    return Step::Working;
                };
                match c.items.first().copied() {
                    Some(item) => {
                        s.phase = Some(Recovering::Corpse(CorpseStep::Taking(item)));
                        act(
                            ActionKind::PickUp,
                            AutoDomain::Loot,
                            Command::Take {
                                item,
                                container: me,
                            },
                            "taking an item back from the corpse",
                        )
                    }
                    None => {
                        let n = s.corpse_items;
                        Self::done(&mut s, took(n));
                        Step::Working
                    }
                }
            }
        }
    }

    fn answered(&mut self, answer: &Answer, _: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        match answer {
            Answer::Done => {
                if let Recovering::Corpse(CorpseStep::Taking(_)) = s.phase() {
                    s.corpse_items += 1;
                }
            }
            Answer::Refused(why) => {
                Self::done(
                    &mut s,
                    format!("The corpse was left because {}", lower(why)),
                );
            }
            Answer::Failed(why) => {
                let n = s.corpse_items;
                Self::done(&mut s, format!("{} It stopped because {why}.", took(n)));
            }
            Answer::TimedOut => {
                let n = s.corpse_items;
                Self::done(&mut s, format!("{} The server stopped answering.", took(n)));
            }
        }
        After::More
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.s.borrow_mut().corpse_notes)
    }
}

/// A sentence with its first letter in lower case, to follow "because".
fn lower(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

fn took(n: u32) -> String {
    match n {
        0 => "The corpse was empty.".to_owned(),
        1 => "Took 1 item back from the corpse.".to_owned(),
        n => format!("Took {n} items back from the corpse."),
    }
}
