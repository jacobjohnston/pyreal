//! The calculator's plan applied, ported from RynthAi's `TinkerRunner.cs`: one item, one salvage
//! at a time, each with the full bag that reaches Min Chance, waiting for each result. Auto-Combat
//! runs it, with the run stopped, as it runs Make kits by hand.
//!
//! A failed tinker destroys the item as well as the bag (ACE: "The target is destroyed."), so a
//! failure ends the run. The server's chance question is answered Yes only at Min Chance or more,
//! and No otherwise, which uses nothing and ends the run. A step no bag brings to Min Chance is
//! left out and the rest go on. The run stops when the run starts, the character leaves peace
//! mode, takes damage or moves, or the item leaves the pack.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Duration;

use super::{no_chance_why, percent, pick_bag, plan, Bag, Bench, Bonus, Item, Kind, Salvage};
use super::{Skill, MAX_TINKS};
use crate::combat::fletching::when_low::StopKind;
use crate::kits::{Do, Question};
use crate::world::Place;

/// The Min Chance a new character starts with.
pub const DEFAULT_FLOOR: u32 = 90;
/// A step's wait for its result.
const STEP_TIMEOUT: Duration = Duration::from_secs(15);
const RETRY_DELAY: Duration = Duration::from_millis(1500);
const STEP_GAP: Duration = Duration::from_millis(600);
/// After the bag went, how long the item has to stay before the step counts as a success.
const RESULT_GRACE: Duration = Duration::from_millis(1500);
const MAX_RETRIES: u32 = 3;
/// A result the pack showed before its chat line: that line, when it comes, is the old step's.
const LINE_OWED: Duration = Duration::from_secs(3);
/// The feature's name in its lines.
const NAME: &str = "Tinkering";

/// What a run sees this tick.
pub struct Look<'a> {
    pub now: Duration,
    /// The pack's items with a workmanship, worn ones left out.
    pub items: &'a [Item],
    /// The full salvage bags in the pack.
    pub bags: &'a [Bag],
    pub skill: &'a dyn Fn(u32) -> Skill,
    pub bonus: Bonus,
    pub peace: bool,
    pub health: Option<u32>,
    pub place: Option<Place>,
    /// The client waits on an action of its own.
    pub busy: bool,
    /// The run is going.
    pub run_on: bool,
    /// The chat lines since the last tick.
    pub lines: &'a [String],
    pub questions: &'a [Question],
}

impl std::fmt::Debug for Look<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Look")
            .field("now", &self.now)
            .field("items", &self.items.len())
            .field("bags", &self.bags.len())
            .field("peace", &self.peace)
            .field("run_on", &self.run_on)
            .finish_non_exhaustive()
    }
}

/// What a player asked to apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub bench: Bench,
    pub item: u32,
    pub counts: BTreeMap<u32, u32>,
    pub floor: u32,
}

/// A step sent and waited on.
#[derive(Debug, Clone)]
struct Waiting {
    salvage: Salvage,
    material: u32,
    name: &'static str,
    bag: u32,
    at: Duration,
    bag_gone_at: Option<Duration>,
    answered: Option<u32>,
}

/// A run under way.
#[derive(Debug, Clone)]
struct Run {
    item: u32,
    item_name: String,
    floor: u32,
    /// The steps left, each a salvage and the material it resolves to.
    steps: VecDeque<(Salvage, u32)>,
    tinks: u32,
    imbued: bool,
    used: BTreeSet<u32>,
    applied: u32,
    left_out: Vec<String>,
    waiting: Option<Waiting>,
    retries: u32,
    next_at: Duration,
    line_owed_until: Option<Duration>,
    start_place: Option<Place>,
    start_health: Option<u32>,
}

/// The calculator's plan applied, as Auto-Combat keeps it.
#[derive(Debug, Clone)]
pub struct Runner {
    run: Option<Run>,
    status: String,
    last: String,
    last_stop: StopKind,
    /// Lines for the chat.
    pub lines: Vec<String>,
}

impl Default for Runner {
    fn default() -> Self {
        Self {
            run: None,
            status: "Idle.".into(),
            last: String::new(),
            last_stop: StopKind::Other,
            lines: Vec::new(),
        }
    }
}

fn moved(a: Place, b: Place, by: f32) -> bool {
    let (dx, dy, dz) = (a.x - b.x, a.y - b.y, a.z - b.z);
    a.cell != b.cell || dx * dx + dy * dy + dz * dz > by * by
}

impl Runner {
    #[must_use]
    pub const fn running(&self) -> bool {
        self.run.is_some()
    }

    #[must_use]
    pub fn status(&self) -> &str {
        &self.status
    }

    /// The last run's closing line, empty before one ends.
    #[must_use]
    pub fn last(&self) -> &str {
        &self.last
    }

    #[must_use]
    pub const fn last_stop(&self) -> StopKind {
        self.last_stop
    }

    /// The item the run works on, while one goes.
    #[must_use]
    pub fn item(&self) -> Option<u32> {
        self.run.as_ref().map(|r| r.item)
    }

    /// Why `ask` can't start now, empty when it can.
    #[must_use]
    pub fn can_start(&self, ask: &Ask, look: &Look<'_>) -> String {
        if self.running() {
            return "tinkering is already in progress".into();
        }
        if look.run_on {
            return "the macro must be stopped before tinkering".into();
        }
        if !look.peace {
            return "the character is not in peace mode".into();
        }
        let Some(item) = look.items.iter().find(|i| i.id == ask.item) else {
            return "the item is not in your pack".into();
        };
        if !ask.bench.takes(item.item_type) {
            return format!(
                "the {} is incompatible with the {} bench",
                item.name,
                ask.bench.label()
            );
        }
        if item.tinks.is_none() || item.imbued.is_none() {
            return format!(
                "the {} must be assessed to determine its tink count",
                item.name
            );
        }
        let steps = plan(
            ask.bench,
            item,
            &ask.counts,
            look.skill,
            look.bags,
            look.bonus,
        );
        if steps.is_empty() {
            return format!("no tinkering steps are planned for the {}", item.name);
        }
        if !steps
            .iter()
            .any(|s| s.chance.is_some_and(|c| percent(c) >= ask.floor))
        {
            return format!("no step meets the minimum success chance of {}%", ask.floor);
        }
        String::new()
    }

    /// Start applying `ask`. Returns why not, empty when it started.
    pub fn start(&mut self, ask: &Ask, look: &Look<'_>) -> String {
        let why = self.can_start(ask, look);
        if !why.is_empty() {
            self.status = format!("Idle, because {why}.");
            return why;
        }
        let Some(item) = look.items.iter().find(|i| i.id == ask.item) else {
            return String::new();
        };
        let steps = plan(
            ask.bench,
            item,
            &ask.counts,
            look.skill,
            look.bags,
            look.bonus,
        );
        let n = steps.len();
        self.run = Some(Run {
            item: item.id,
            item_name: item.name.clone(),
            floor: ask.floor,
            steps: steps.iter().map(|s| (s.salvage, s.material)).collect(),
            tinks: item.tinks.unwrap_or(0),
            imbued: item.imbued.unwrap_or(false),
            used: BTreeSet::new(),
            applied: 0,
            left_out: Vec::new(),
            waiting: None,
            retries: 0,
            next_at: Duration::ZERO,
            line_owed_until: None,
            start_place: look.place,
            start_health: look.health,
        });
        self.status = format!("Applying {n} bag(s) of salvage to the {}.", item.name);
        String::new()
    }

    /// End the run and say its line. Nothing when idle.
    pub fn stop(&mut self, why: &str, kind: StopKind) {
        let Some(run) = self.run.take() else {
            return;
        };
        self.last_stop = kind;
        let mut line = format!(
            "{} applied to the {}.",
            match run.applied {
                1 => "1 bag of salvage".to_owned(),
                n => format!("{n} bags of salvage"),
            },
            run.item_name
        );
        if !run.left_out.is_empty() {
            line += &format!(" Left out: {}.", run.left_out.join("; "));
        }
        line += &format!(" Tinkering stopped because {why}.");
        self.lines.push(format!("{NAME}: {line}"));
        self.last = line;
        self.status = format!("Idle, because {why}.");
    }

    /// Logged out: the run ends.
    pub fn logged_out(&mut self) {
        self.stop("you logged out", StopKind::Other);
    }

    fn stop_reason(run: &mut Run, look: &Look<'_>) -> Option<(String, StopKind)> {
        if look.run_on {
            return Some(("the run was started".into(), StopKind::Other));
        }
        if !look.peace {
            return Some(("you left peace mode".into(), StopKind::Danger));
        }
        if let (Some(was), Some(h)) = (run.start_health, look.health) {
            if h > 0 && h < was {
                return Some(("you took damage".into(), StopKind::Danger));
            }
            if h > was {
                run.start_health = Some(h);
            }
        }
        if let (Some(a), Some(b)) = (run.start_place, look.place) {
            if moved(a, b, crate::kits::MOVE_TOLERANCE) {
                return Some(("you moved".into(), StopKind::Danger));
            }
        }
        if run.waiting.is_none() && !look.items.iter().any(|i| i.id == run.item) {
            return Some((
                format!("the {} is no longer in your packs", run.item_name),
                StopKind::Other,
            ));
        }
        None
    }

    /// One tick of the run: what to send, if anything.
    pub fn tick(&mut self, look: &Look<'_>) -> Option<Do> {
        let now = look.now;
        let run = self.run.as_mut()?;
        if let Some((why, kind)) = Self::stop_reason(run, look) {
            self.stop(&why, kind);
            return None;
        }
        if self.hear(look) {
            return None;
        }
        let run = self.run.as_mut()?;
        if run.waiting.is_some() {
            return self.wait(look);
        }
        if now < run.next_at || look.busy {
            return None;
        }
        let item = look.items.iter().find(|i| i.id == run.item)?.clone();
        loop {
            let run = self.run.as_mut()?;
            let Some((s, material)) = run.steps.pop_front() else {
                self.stop("all planned steps have been attempted", StopKind::Finished);
                return None;
            };
            let name = step_name(&s, material);
            if (s.slot && run.tinks >= MAX_TINKS) || (s.kind == Kind::Imbue && run.imbued) {
                run.left_out
                    .push(format!("{name} because the item has no remaining capacity"));
                continue;
            }
            let pick = pick_bag(
                &s,
                material,
                &item,
                run.tinks,
                look.skill,
                look.bags,
                &run.used,
                look.bonus,
                Some(run.floor),
            );
            let Some((bag, c)) = pick else {
                let best = pick_bag(
                    &s, material, &item, run.tinks, look.skill, look.bags, &run.used, look.bonus,
                    None,
                );
                let why = best.map_or_else(
                    || no_chance_why(&s, look.skill),
                    |(_, c)| {
                        format!(
                            "the best available chance of {}% is below the minimum of {}%",
                            percent(c),
                            run.floor
                        )
                    },
                );
                run.left_out.push(format!("{name} because {why}"));
                continue;
            };
            let p = percent(c);
            run.waiting = Some(Waiting {
                salvage: s,
                material,
                name,
                bag: bag.id,
                at: now,
                bag_gone_at: None,
                answered: None,
            });
            self.status = format!(
                "Applying {name} to the {}. Estimated success chance: {p}%. Already applied: {}.",
                run.item_name, run.applied
            );
            return Some(Do::UseOn {
                item: bag.id,
                target: run.item,
                what: format!(
                    "{name} on the {} (estimated success chance {p}%)",
                    run.item_name
                ),
            });
        }
    }

    /// The use went out, or the client or server refused it.
    pub fn answered(&mut self, refused: Option<(&str, bool)>, now: Duration) {
        let Some((why, soft)) = refused else {
            return;
        };
        let Some(run) = self.run.as_mut() else {
            return;
        };
        let Some(w) = run.waiting.as_ref() else {
            return;
        };
        if soft {
            let (s, m) = (w.salvage, w.material);
            run.steps.push_front((s, m));
            run.waiting = None;
            run.retries += 1;
            if run.retries > MAX_RETRIES {
                self.stop(&format!("it gave up after {why}"), StopKind::Refused);
                return;
            }
            run.next_at = now + RETRY_DELAY;
            self.status = format!(
                "Retrying after {why}, try {} of {MAX_RETRIES}.",
                run.retries
            );
        } else {
            let line = format!("the server rejected {} ({why})", w.name);
            self.stop(&line, StopKind::Refused);
        }
    }

    fn finished(&mut self, worked: bool, now: Duration) {
        let Some(run) = self.run.as_mut() else {
            return;
        };
        let Some(w) = run.waiting.take() else {
            return;
        };
        run.used.insert(w.bag);
        run.retries = 0;
        run.next_at = now + STEP_GAP;
        if worked {
            run.applied += 1;
            if w.salvage.slot {
                run.tinks += 1;
            }
            if w.salvage.kind == Kind::Imbue {
                run.imbued = true;
            }
            self.status = format!("{} applied. Total applied: {}.", w.name, run.applied);
        } else {
            let why = format!(
                "the {} attempt failed and the server destroyed the {}",
                w.name, run.item_name
            );
            self.stop(&why, StopKind::Refused);
        }
    }

    /// The server's lines about the step waited on. True when the tick is decided.
    fn hear(&mut self, look: &Look<'_>) -> bool {
        for t in look.lines {
            let t = t.trim();
            let result = t.contains(" successfully applies the ")
                || t.starts_with("You apply the ")
                || t.contains(" fails to apply the ");
            let Some(run) = self.run.as_mut() else {
                return false;
            };
            if result && run.line_owed_until.take().is_some_and(|u| look.now < u) {
                continue;
            }
            if run.waiting.is_none() {
                continue;
            }
            if t.contains(" successfully applies the ") || t.starts_with("You apply the ") {
                self.finished(true, look.now);
            } else if t.contains(" fails to apply the ") {
                self.finished(false, look.now);
                return true;
            } else if t.starts_with("The ") && t.contains(" cannot be used on the ") {
                let name = self
                    .run
                    .as_ref()
                    .and_then(|r| r.waiting.as_ref())
                    .map_or("", |w| w.name);
                self.stop(
                    &format!("the server has no recipe for applying {name} to this item"),
                    StopKind::Refused,
                );
                return true;
            }
        }
        false
    }

    fn wait(&mut self, look: &Look<'_>) -> Option<Do> {
        let now = look.now;
        let run = self.run.as_mut()?;
        let floor = run.floor;
        let item = run.item;
        let w = run.waiting.as_mut()?;
        if let Some(q) = look
            .questions
            .iter()
            .find(|q| q.item == w.bag && q.target == item && w.answered != Some(q.context))
        {
            // The server's chance question: Yes at Min Chance, else No, which uses nothing.
            w.answered = Some(q.context);
            let yes = q.percent.is_some_and(|p| p >= floor);
            if !yes {
                let name = w.name;
                let why = match q.percent {
                    Some(p) => format!(
                        "the server reported a success chance for {name} of {p}%, below the minimum of {floor}%"
                    ),
                    None => format!("the server did not report a success chance for {name}"),
                };
                self.stop(&why, StopKind::Refused);
            }
            return Some(Do::Answer {
                question: q.context,
                yes,
            });
        }
        let bag_here = look.bags.iter().any(|b| b.id == w.bag);
        let item_here = look.items.iter().any(|i| i.id == item);
        match (bag_here, item_here, w.bag_gone_at) {
            // Both went: the failure that destroys the item.
            (false, false, _) => self.finished(false, now),
            (true, false, _) => {
                let why = format!("the {} is no longer in your packs", run.item_name);
                self.stop(&why, StopKind::Other);
            }
            (false, true, None) => w.bag_gone_at = Some(now),
            (false, true, Some(at)) if now.saturating_sub(at) >= RESULT_GRACE => {
                // The item stayed: a success whose line has not come, and is owed.
                run.line_owed_until = Some(now + LINE_OWED);
                self.finished(true, now);
            }
            _ if now.saturating_sub(w.at) > STEP_TIMEOUT => {
                let (s, m) = (w.salvage, w.material);
                run.steps.push_front((s, m));
                run.waiting = None;
                run.retries += 1;
                if run.retries > MAX_RETRIES {
                    self.stop("no result came from the server", StopKind::Refused);
                } else {
                    run.next_at = now + RETRY_DELAY;
                    self.status = "No result received. Retrying.".into();
                }
            }
            _ => {}
        }
        None
    }
}

/// The name of what a step applies.
fn step_name(s: &Salvage, material: u32) -> &'static str {
    if s.material == super::REND {
        super::rend_name(material)
    } else {
        s.name
    }
}

#[cfg(test)]
mod tests;
