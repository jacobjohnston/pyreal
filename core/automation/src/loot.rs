//! Auto-Loot: the character's own kills looted by its loot profile and the player's Keep and Junk
//! marks (fellows' kills and chests by option), items to salvage salvaged, salvage bags combined
//! and the pack tidied.
//!
//! Every corpse, chest and item is known by its object id, never by its name: two corpses of one
//! name are two jobs, and a corpse is looted once. Judging a container's items is a job spread
//! over ticks within the tick's budget. An item the character could not carry (too heavy, once
//! only, a quest's, or refused by the server) is left with a line and never tried again.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind};
use crate::activity::{Activity, After, Answer, Priority, Report, Step, View, Want};
use crate::clock::Budget;
use crate::command::Command;
use crate::inventory::{Container, Inventory, Mark, Room, Source, Thing, Verdict};

/// A workmanship range, both ends counted.
pub type Range = (u32, u32);

/// Workmanship ranges, both ends counted, by which salvage bags of one material are combined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combine {
    /// The ranges for a material with none of its own.
    pub default: Vec<(u32, u32)>,
    /// Each material's own ranges.
    pub materials: BTreeMap<u32, Vec<(u32, u32)>>,
}

impl Default for Combine {
    fn default() -> Self {
        Self {
            default: vec![(1, 6), (7, 7), (8, 8), (9, 9), (10, 10)],
            materials: BTreeMap::new(),
        }
    }
}

impl Combine {
    /// The range a bag of `material` at `workmanship` falls in, if any.
    #[must_use]
    pub fn range(&self, material: u32, workmanship: f32) -> Option<(u32, u32)> {
        let ranges = self.materials.get(&material).unwrap_or(&self.default);
        // Whole workmanship, as a profile writes its ranges.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let w = workmanship.max(0.0).floor() as u32;
        ranges.iter().copied().find(|(a, b)| (*a..=*b).contains(&w))
    }
}

/// Auto-Loot's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct LootSettings {
    /// Loot fellows' kills too.
    pub fellows: bool,
    /// Loot chests too.
    pub chests: bool,
    /// Corpses and chests within this many metres.
    pub range: f32,
    /// Salvage what the profile says to salvage.
    pub salvage: bool,
    /// Combine salvage bags of one material.
    pub combine_bags: bool,
    /// Tidy the main pack after looting, as its Tidy button does.
    pub tidy: bool,
    pub combine: Combine,
}

impl Default for LootSettings {
    fn default() -> Self {
        Self {
            fellows: false,
            chests: false,
            range: 20.0,
            salvage: true,
            combine_bags: true,
            tidy: true,
            combine: Combine::default(),
        }
    }
}

/// How long a container is waited for to show its contents once it is used.
const OPEN_WAIT: Duration = Duration::from_secs(3);
/// How long a use of a container may take: the server walks the character to it first.
const USE_TIMEOUT: Duration = Duration::from_secs(20);
/// How long an appraised item is waited for to be judged again.
const APPRAISAL_WAIT: Duration = Duration::from_secs(5);
/// The most items one salvage takes.
const SALVAGE_BATCH: usize = 10;
/// Units a salvage bag holds.
const BAG_UNITS: u32 = 100;
/// The least time between tidies.
const TIDY_GAP: Duration = Duration::from_secs(60);
/// How long salvaging waits after the server refuses it.
const SALVAGE_HOLD: Duration = Duration::from_secs(300);
/// How long looting waits after the policy or the client refuses an action.
const REFUSED_HOLD: Duration = Duration::from_secs(60);
/// How many lines of what was left the row shows.
const ROW_LINES: usize = 3;

#[derive(Debug, Clone)]
enum Job {
    /// Opening a container; once the use is answered, waiting until then for its contents.
    Open {
        container: u32,
        name: String,
        until: Option<Duration>,
    },
    /// Deciding which of its items to take, a few each tick.
    Judge {
        container: u32,
        name: String,
        cursor: usize,
        take: Vec<u32>,
        /// Items appraised, and when.
        asked: BTreeMap<u32, Duration>,
    },
    /// Taking them, one at a time.
    Take {
        container: u32,
        name: String,
        plan: VecDeque<u32>,
        total: u32,
        taken: u32,
        /// A move the server said was done, to see it really left the container.
        check: Option<u32>,
        /// Items given a second try after no answer.
        retried: BTreeSet<u32>,
    },
    Salvage(Vec<u32>),
    Combine(u32, u32),
    Tidy,
}

#[derive(Debug, Clone)]
enum Sent {
    Open,
    Appraise,
    Take(u32),
    Salvage,
    Combine(u32, u32),
    Tidy,
}

/// The Auto-Loot activity.
#[derive(Debug)]
pub struct AutoLoot {
    pub settings: LootSettings,
    /// Containers finished, by id.
    done: BTreeSet<u32>,
    /// Containers left part looted because the pack was full, by id.
    unfinished: BTreeSet<u32>,
    /// Items left for good, by id, and why.
    left: BTreeMap<u32, String>,
    job: Option<Job>,
    sent: Option<Sent>,
    /// Items taken since the last tidy.
    since_tidy: u32,
    last_tidy: Option<Duration>,
    /// No salvaging until then.
    salvage_hold: Option<Duration>,
    /// Bag pairs the server would not combine.
    no_combine: BTreeSet<(u32, u32)>,
    /// No looting until then: the policy or the client refused.
    hold: Option<Duration>,
    /// Lines for the log.
    notes: Vec<String>,
    /// What was said once.
    said: BTreeSet<String>,
    /// The last lines of what was left, for the row.
    recent: VecDeque<String>,
    /// What the pack filling up left behind, while it is full.
    full: Option<String>,
    report: Report,
}

impl Default for AutoLoot {
    fn default() -> Self {
        Self::new(LootSettings::default())
    }
}

impl AutoLoot {
    #[must_use]
    pub fn new(settings: LootSettings) -> Self {
        Self {
            settings,
            done: BTreeSet::new(),
            unfinished: BTreeSet::new(),
            left: BTreeMap::new(),
            job: None,
            sent: None,
            since_tidy: 0,
            last_tidy: None,
            salvage_hold: None,
            no_combine: BTreeSet::new(),
            hold: None,
            notes: Vec::new(),
            said: BTreeSet::new(),
            recent: VecDeque::new(),
            full: None,
            report: Report::default(),
        }
    }

    /// Items left for good, by id, and why.
    #[must_use]
    pub fn left(&self) -> &BTreeMap<u32, String> {
        &self.left
    }

    /// Containers finished, by id.
    #[must_use]
    pub fn done(&self) -> &BTreeSet<u32> {
        &self.done
    }

    fn inventory<'a>(view: &View<'a>) -> Option<&'a Arc<Inventory>> {
        view.world.inventory.as_ref()
    }

    /// Whether the character is fighting, as far as the client knows.
    fn fighting(view: &View<'_>) -> bool {
        view.world.character.as_ref().is_some_and(|c| c.fighting)
    }

    fn say_once(&mut self, line: String) {
        if self.said.insert(line.clone()) {
            self.notes.push(line);
        }
    }

    fn leave(&mut self, thing: &Thing, container: &str, because: &str) {
        self.left.insert(thing.id, because.to_owned());
        let line = format!(
            "Left the {} in the {container} because {because}.",
            thing.name
        );
        self.notes.push(line.clone());
        self.recent.push_back(line);
        while self.recent.len() > ROW_LINES {
            self.recent.pop_front();
        }
    }

    /// Whether `c` is to be looted.
    fn wanted(&self, inv: &Inventory, c: &Container) -> bool {
        let source = match c.source {
            Source::Own => true,
            Source::Fellow => self.settings.fellows,
            Source::Chest => self.settings.chests,
            Source::Mine => false,
        };
        source
            && c.distance <= self.settings.range
            && !self.done.contains(&c.id)
            && (!self.unfinished.contains(&c.id) || !inv.pack_full())
    }

    /// The next container to loot: the nearest one wanted.
    fn next_container<'a>(&self, inv: &'a Inventory) -> Option<&'a Container> {
        inv.containers.iter().find(|c| self.wanted(inv, c))
    }

    /// Carried items to salvage, at most a batch.
    fn to_salvage(&self, inv: &Inventory, now: Duration) -> Vec<u32> {
        if !self.settings.salvage || self.salvage_hold.is_some_and(|t| now < t) {
            return Vec::new();
        }
        inv.carried()
            .filter(|t| {
                t.verdict() == Some(Verdict::Salvage)
                    && t.mark != Some(Mark::Keep)
                    && t.bag.is_none()
                    && !t.pack
                    && !self.left.contains_key(&t.id)
            })
            .map(|t| t.id)
            .take(SALVAGE_BATCH)
            .collect()
    }

    /// Two carried bags of one material and range whose units fit in one bag: the smaller and
    /// the larger.
    fn to_combine(&self, inv: &Inventory) -> Option<(u32, u32)> {
        if !self.settings.combine_bags {
            return None;
        }
        let mut groups: BTreeMap<(u32, Range), Vec<(u32, u32)>> = BTreeMap::new();
        for t in inv.carried() {
            let Some(b) = t.bag else { continue };
            if b.units >= BAG_UNITS {
                continue;
            }
            if let Some(range) = self.settings.combine.range(b.material, b.workmanship) {
                groups
                    .entry((b.material, range))
                    .or_default()
                    .push((b.units, t.id));
            }
        }
        for bags in groups.values_mut() {
            bags.sort_unstable();
            for (i, (units, small)) in bags.iter().enumerate() {
                if let Some((_, big)) = bags[i + 1..].iter().rev().find(|(u, big)| {
                    units + u <= BAG_UNITS && !self.no_combine.contains(&(*small, *big))
                }) {
                    return Some((*small, *big));
                }
            }
        }
        None
    }

    fn tidy_due(&self, now: Duration) -> bool {
        self.settings.tidy
            && self.since_tidy > 0
            && self
                .last_tidy
                .is_none_or(|t| now.saturating_sub(t) >= TIDY_GAP)
    }

    /// The next job, in order: a container, salvage, a bag to combine, a tidy.
    fn pick(&mut self, inv: &Inventory, now: Duration, fighting: bool) -> Option<Job> {
        if let Some(c) = self.next_container(inv) {
            if c.open {
                return Some(Job::Judge {
                    container: c.id,
                    name: c.name.clone(),
                    cursor: 0,
                    take: Vec::new(),
                    asked: BTreeMap::new(),
                });
            }
            // Opening walks to it: not while fighting.
            if !fighting {
                return Some(Job::Open {
                    container: c.id,
                    name: c.name.clone(),
                    until: None,
                });
            }
        }
        let salvage = self.to_salvage(inv, now);
        if !salvage.is_empty() {
            if inv.salvage_tool.is_some() {
                return Some(Job::Salvage(salvage));
            }
            self.say_once(
                "Items to salvage are kept because there is no salvaging tool in the pack."
                    .to_owned(),
            );
        }
        if let Some((a, b)) = self.to_combine(inv) {
            return Some(Job::Combine(a, b));
        }
        self.tidy_due(now).then_some(Job::Tidy)
    }

    /// Whether an item in a container is to be taken, from the marks and the profile; `None`
    /// while the profile has not judged it yet.
    fn takes(&self, inv: &Inventory, t: &Thing) -> Option<Decision> {
        if self.left.contains_key(&t.id) {
            return Some(Decision::Leave);
        }
        match t.mark {
            Some(Mark::Keep) => return Some(Decision::Take),
            Some(Mark::Junk) => return Some(Decision::Leave),
            None => {}
        }
        Some(match t.judged.as_ref()?.verdict {
            Verdict::Appraise => Decision::Appraise,
            Verdict::KeepUpTo(n) => {
                if inv.carried_of_class(t.class) < n {
                    Decision::Take
                } else {
                    Decision::Leave
                }
            }
            v if v.loots() => Decision::Take,
            _ => Decision::Leave,
        })
    }

    fn act<C: From<Command>>(
        &mut self,
        sent: Sent,
        kind: ActionKind,
        domain: AutoDomain,
        c: Command,
        what: String,
    ) -> Step<C> {
        self.sent = Some(sent);
        let timeout = if let Command::Use(_) = c {
            USE_TIMEOUT
        } else {
            kind.default_timeout()
        };
        Step::Act(Action::command(kind, Some(domain), C::from(c), what).with_timeout(timeout))
    }

    /// One step of the job in hand.
    #[allow(clippy::too_many_lines)]
    fn step<C: From<Command>>(
        &mut self,
        inv: &Inventory,
        view: &View<'_>,
        budget: &mut Budget<'_>,
    ) -> Step<C> {
        let now = view.now;
        let Some(job) = self.job.take() else {
            return Step::Done("nothing is left to loot".into());
        };
        let open = |c: u32| inv.containers.iter().find(|x| x.id == c);
        match job {
            Job::Open {
                container,
                name,
                until,
            } => {
                if open(container).is_some_and(|c| c.open) {
                    self.job = Some(Job::Judge {
                        container,
                        name,
                        cursor: 0,
                        take: Vec::new(),
                        asked: BTreeMap::new(),
                    });
                    return self.step(inv, view, budget);
                }
                match until {
                    Some(t) if now >= t => {
                        self.done.insert(container);
                        self.notes
                            .push(format!("The {name} did not open, so it was left."));
                        Step::Working
                    }
                    Some(_) => {
                        self.job = Some(Job::Open {
                            container,
                            name,
                            until,
                        });
                        Step::Working
                    }
                    None if open(container).is_none() => Step::Working,
                    None if Self::fighting(view) => Step::Working,
                    None => {
                        let what = format!("opening the {name}");
                        self.job = Some(Job::Open {
                            container,
                            name,
                            until: None,
                        });
                        self.act(
                            Sent::Open,
                            ActionKind::Use,
                            AutoDomain::Loot,
                            Command::Use(container),
                            what,
                        )
                    }
                }
            }
            Job::Judge {
                container,
                name,
                mut cursor,
                mut take,
                mut asked,
            } => {
                let Some(c) = open(container).filter(|c| c.open) else {
                    // Closed under it: opened again from the start.
                    return Step::Working;
                };
                let items = c.items.clone();
                while cursor < items.len() {
                    let id = items[cursor];
                    let Some(t) = inv.items.get(&id) else {
                        cursor += 1;
                        continue;
                    };
                    if !budget.spend() {
                        self.job = Some(Job::Judge {
                            container,
                            name,
                            cursor,
                            take,
                            asked,
                        });
                        return Step::Working;
                    }
                    match self.takes(inv, t) {
                        // The client judges a few items a frame: this one next frame.
                        None => {
                            self.job = Some(Job::Judge {
                                container,
                                name,
                                cursor,
                                take,
                                asked,
                            });
                            return Step::Working;
                        }
                        Some(Decision::Appraise) if !asked.contains_key(&id) => {
                            asked.insert(id, now);
                            let what = format!("appraising the {}", t.name);
                            self.job = Some(Job::Judge {
                                container,
                                name,
                                cursor,
                                take,
                                asked,
                            });
                            return self.act(
                                Sent::Appraise,
                                ActionKind::Use,
                                AutoDomain::Loot,
                                Command::Appraise(id),
                                what,
                            );
                        }
                        // Appraised: the client judges it again once the appraisal is in.
                        Some(Decision::Appraise)
                            if asked.get(&id).is_some_and(|t| now < *t + APPRAISAL_WAIT) =>
                        {
                            self.job = Some(Job::Judge {
                                container,
                                name,
                                cursor,
                                take,
                                asked,
                            });
                            return Step::Working;
                        }
                        Some(Decision::Take) => take.push(id),
                        Some(Decision::Leave | Decision::Appraise) => {}
                    }
                    cursor += 1;
                }
                if take.is_empty() {
                    self.done.insert(container);
                    self.unfinished.remove(&container);
                    self.notes
                        .push(format!("Nothing in the {name} was wanted."));
                    return Step::Working;
                }
                let total = u32::try_from(take.len()).unwrap_or(u32::MAX);
                self.job = Some(Job::Take {
                    container,
                    name,
                    plan: take.into(),
                    total,
                    taken: 0,
                    check: None,
                    retried: BTreeSet::new(),
                });
                self.step(inv, view, budget)
            }
            Job::Take {
                container,
                name,
                mut plan,
                mut total,
                mut taken,
                check,
                retried,
            } => {
                let Some(c) = open(container) else {
                    self.done.insert(container);
                    self.notes.push(format!(
                        "The {name} is gone, with {} items not taken.",
                        plan.len()
                    ));
                    return Step::Working;
                };
                if let Some(id) = check {
                    match inv.items.get(&id) {
                        // Still there: the server would not let it go.
                        Some(t) if t.container == container => {
                            let t = t.clone();
                            self.leave(&t, &name, "the server would not let it go to the pack");
                            total = total.saturating_sub(1);
                        }
                        _ => taken += 1,
                    }
                }
                if !c.open {
                    // Closed under it: opened again, and the rest judged again.
                    self.job = Some(Job::Open {
                        container,
                        name,
                        until: None,
                    });
                    return Step::Working;
                }
                if !inv.ready {
                    self.job = Some(Job::Take {
                        container,
                        name,
                        plan,
                        total,
                        taken,
                        check: None,
                        retried,
                    });
                    return Step::Working;
                }
                while let Some(id) = plan.pop_front() {
                    let Some(t) = inv.items.get(&id).filter(|t| t.container == container) else {
                        continue;
                    };
                    if self.left.contains_key(&id) {
                        continue;
                    }
                    if inv.too_heavy(t) {
                        let t = t.clone();
                        self.leave(&t, &name, "it is too heavy to carry");
                        total = total.saturating_sub(1);
                        continue;
                    }
                    let Some(room) = inv.room_for(t) else {
                        plan.push_front(id);
                        self.unfinished.insert(container);
                        self.done.remove(&container);
                        let line = format!(
                            "Your pack is full, so {} items were left in the {name}.",
                            plan.len()
                        );
                        self.notes.push(line.clone());
                        self.full = Some(line);
                        return Step::Working;
                    };
                    let what = format!("taking the {} from the {name}", t.name);
                    let command = match room {
                        Room::Join(target) => Command::Join { item: id, target },
                        Room::Pack(pack) => Command::Take {
                            item: id,
                            container: pack,
                        },
                    };
                    self.job = Some(Job::Take {
                        container,
                        name,
                        plan,
                        total,
                        taken,
                        check: None,
                        retried,
                    });
                    return self.act(
                        Sent::Take(id),
                        ActionKind::PickUp,
                        AutoDomain::Loot,
                        command,
                        what,
                    );
                }
                self.done.insert(container);
                self.unfinished.remove(&container);
                self.since_tidy += taken;
                self.notes.push(match taken {
                    1 => format!("Took 1 item from the {name}."),
                    n => format!("Took {n} items from the {name}."),
                });
                Step::Working
            }
            Job::Salvage(items) => {
                let items: Vec<u32> = items
                    .into_iter()
                    .filter(|i| inv.items.get(i).is_some_and(|t| inv.is_pack(t.container)))
                    .collect();
                if items.is_empty() {
                    return Step::Working;
                }
                if !inv.ready {
                    self.job = Some(Job::Salvage(items));
                    return Step::Working;
                }
                let what = match items.len() {
                    1 => "salvaging 1 item".to_owned(),
                    n => format!("salvaging {n} items"),
                };
                self.job = Some(Job::Salvage(items.clone()));
                self.act(
                    Sent::Salvage,
                    ActionKind::Use,
                    AutoDomain::Craft,
                    Command::Salvage(items),
                    what,
                )
            }
            Job::Combine(a, b) => {
                if !inv.items.contains_key(&a) || !inv.items.contains_key(&b) {
                    return Step::Working;
                }
                if !inv.ready {
                    self.job = Some(Job::Combine(a, b));
                    return Step::Working;
                }
                let what = format!(
                    "combining the {} with the {}",
                    inv.items[&a].name, inv.items[&b].name
                );
                self.job = Some(Job::Combine(a, b));
                self.act(
                    Sent::Combine(a, b),
                    ActionKind::Use,
                    AutoDomain::Craft,
                    Command::UseOn { item: a, target: b },
                    what,
                )
            }
            Job::Tidy => {
                self.job = Some(Job::Tidy);
                self.act(
                    Sent::Tidy,
                    ActionKind::Use,
                    AutoDomain::Loot,
                    Command::Tidy,
                    "tidying the pack".to_owned(),
                )
            }
        }
    }

    fn update_report(&mut self, inv: Option<&Inventory>) {
        let profile = inv.and_then(|i| i.profile.clone());
        let mut settings = match &profile {
            Some(p) => format!("Items you marked Keep, and {p}."),
            None => "Items you marked Keep.".to_owned(),
        };
        if self.settings.fellows {
            settings.push_str(" Fellows' kills too.");
        }
        if self.settings.chests {
            settings.push_str(" Chests too.");
        }
        let pack_full = inv.is_some_and(Inventory::pack_full);
        if !pack_full {
            self.full = None;
        }
        let warning = self.job.is_none() && pack_full;
        let doing = match &self.job {
            Some(Job::Open { name, .. }) => format!("Opening the {name}."),
            Some(Job::Judge { name, .. }) => format!("Looking through the {name}."),
            Some(Job::Take {
                name, total, taken, ..
            }) => format!("Looting the {name}: {} of {total} items.", taken + 1),
            Some(Job::Salvage(items)) if items.len() == 1 => "Salvaging 1 item.".to_owned(),
            Some(Job::Salvage(items)) => format!("Salvaging {} items.", items.len()),
            Some(Job::Combine(..)) => "Combining two salvage bags.".to_owned(),
            Some(Job::Tidy) => "Tidying the pack.".to_owned(),
            None if pack_full => self
                .full
                .clone()
                .unwrap_or_else(|| "Your pack is full, so nothing more is looted.".to_owned()),
            None => "Waiting for a kill.".to_owned(),
        };
        let mut notes = Vec::new();
        if let Some(e) = inv.and_then(|i| i.profile_error.clone()) {
            notes.push(e);
        }
        if self.settings.salvage
            && inv.is_some_and(|i| {
                i.salvage_tool.is_none() && !self.to_salvage(i, Duration::ZERO).is_empty()
            })
        {
            notes.push(
                "Items to salvage are kept because there is no salvaging tool in the pack."
                    .to_owned(),
            );
        }
        notes.extend(self.recent.iter().cloned());
        self.report = Report {
            settings: Some(settings),
            doing: Some(doing),
            warning,
            notes,
            ..Report::default()
        };
    }
}

/// What becomes of an item in a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    Take,
    Leave,
    Appraise,
}

/// Why the server refused to let an item go to the pack, from its refusal's code.
#[must_use]
pub fn refusal(why: &str) -> String {
    let code = why
        .rsplit_once("0x")
        .and_then(|(_, c)| u32::from_str_radix(c.trim_end_matches(')'), 16).ok());
    match code {
        Some(0x0584) => "you can carry only one".into(),
        Some(0x043E) => "you finished its quest too recently".into(),
        Some(0x043F) => "you have finished its quest as many times as you can".into(),
        Some(0x0445) => "it needs a quest you have not finished".into(),
        Some(0x002A) => "it is too heavy to carry".into(),
        _ => "the server would not let it go to the pack".into(),
    }
}

impl<C: From<Command>> Activity<C> for AutoLoot {
    fn id(&self) -> &str {
        "auto-loot"
    }

    fn name(&self) -> &str {
        "Auto-Loot"
    }

    fn priority(&self) -> Priority {
        Priority::Loot
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Loot)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let inv = Self::inventory(view).cloned();
        self.update_report(inv.as_deref());
        let inv = inv?;
        let now = view.now;
        if self.hold.is_some_and(|t| now < t) {
            return None;
        }
        if let Some(job) = &self.job {
            return Some(Want::because(match job {
                Job::Open { name, .. } | Job::Judge { name, .. } | Job::Take { name, .. } => {
                    format!("The {name} is being looted.")
                }
                Job::Salvage(_) => "Items are being salvaged.".to_owned(),
                Job::Combine(..) => "Salvage bags are being combined.".to_owned(),
                Job::Tidy => "The pack is being tidied.".to_owned(),
            }));
        }
        if inv.busy {
            return None;
        }
        if let Some(c) = self.next_container(&inv) {
            if c.open || !Self::fighting(view) {
                return Some(Want::because(format!("The {} is near.", c.name)));
            }
        }
        if !self.to_salvage(&inv, now).is_empty() && inv.salvage_tool.is_some() {
            return Some(Want::because("Items are marked for salvage."));
        }
        if self.to_combine(&inv).is_some() {
            return Some(Want::because("Two salvage bags can be combined."));
        }
        self.tidy_due(now)
            .then(|| Want::because("Loot came in since the pack was tidied."))
    }

    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C> {
        let Some(inv) = Self::inventory(view).cloned() else {
            return Step::Working;
        };
        if self.sent.is_some() {
            return Step::Working;
        }
        if self.job.is_none() {
            if inv.busy {
                return Step::Working;
            }
            self.job = self.pick(&inv, view.now, Self::fighting(view));
            if self.job.is_none() {
                return Step::Done("nothing is left to loot".into());
            }
        }
        let step = self.step(&inv, view, budget);
        self.update_report(Some(&inv));
        step
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        let Some(sent) = self.sent.take() else {
            return After::More;
        };
        if let Answer::Refused(why) = answer {
            // The gate or the client refused: no looting for a minute, or every tick would ask.
            self.hold = Some(now + REFUSED_HOLD);
            self.job = None;
            self.say_once(format!("Auto-Loot waits a minute: {why}"));
            return After::Done(String::new());
        }
        let failed = match answer {
            Answer::Done => None,
            Answer::Failed(why) => Some(why.clone()),
            Answer::TimedOut => Some(String::new()),
            Answer::Refused(_) => unreachable!("handled above"),
        };
        let inv = Self::inventory(view).cloned().unwrap_or_default();
        match (sent, self.job.take()) {
            (
                Sent::Open,
                Some(Job::Open {
                    container, name, ..
                }),
            ) => match failed {
                None => {
                    self.job = Some(Job::Open {
                        container,
                        name,
                        until: Some(now + OPEN_WAIT),
                    });
                }
                Some(why) => {
                    self.done.insert(container);
                    let because = if why.is_empty() {
                        "no answer came".to_owned()
                    } else {
                        "the server refused".to_owned()
                    };
                    self.notes.push(format!(
                        "The {name} could not be opened because {because}, so it was left."
                    ));
                }
            },
            (Sent::Appraise, job) => self.job = job,
            (
                Sent::Take(id),
                Some(Job::Take {
                    container,
                    name,
                    mut plan,
                    mut total,
                    taken,
                    mut retried,
                    ..
                }),
            ) => {
                let mut check = None;
                match failed {
                    None => check = Some(id),
                    Some(why) if why.is_empty() && retried.insert(id) => plan.push_front(id),
                    Some(why) => {
                        let because = if why.is_empty() {
                            "the server did not answer".to_owned()
                        } else {
                            refusal(&why)
                        };
                        if let Some(t) = inv.items.get(&id).cloned() {
                            self.leave(&t, &name, &because);
                        } else {
                            self.left.insert(id, because);
                        }
                        total = total.saturating_sub(1);
                    }
                }
                self.job = Some(Job::Take {
                    container,
                    name,
                    plan,
                    total,
                    taken,
                    check,
                    retried,
                });
            }
            (Sent::Salvage, Some(Job::Salvage(items))) => {
                if failed.is_some() {
                    self.salvage_hold = Some(now + SALVAGE_HOLD);
                    self.notes.push(format!(
                        "Salvaging {} items was refused, so salvaging waits 5 minutes.",
                        items.len()
                    ));
                } else {
                    self.since_tidy += 1;
                    self.notes.push(match items.len() {
                        1 => "Salvaged 1 item.".to_owned(),
                        n => format!("Salvaged {n} items."),
                    });
                }
            }
            (Sent::Combine(a, b), _) => {
                // A pair is tried once: a combine the server says was done but left both bags
                // as they were is not tried again.
                self.no_combine.insert((a, b));
                if failed.is_some() {
                    self.notes.push(
                        "Two salvage bags could not be combined, so they are left as they are."
                            .to_owned(),
                    );
                } else {
                    self.since_tidy += 1;
                    self.notes.push("Combined two salvage bags.".to_owned());
                }
            }
            (Sent::Tidy, _) => {
                self.since_tidy = 0;
                self.last_tidy = Some(now);
            }
            (_, job) => self.job = job,
        }
        self.update_report(Some(&inv));
        After::More
    }

    fn reset(&mut self) {
        self.job = None;
        self.sent = None;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn report(&self) -> Report {
        self.report.clone()
    }
}
