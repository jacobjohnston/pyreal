//! Salvage and bag combining, as RynthAi's `SalvageManager` does them: the items this looter
//! picked up by a Salvage rule are salvaged. Items already carried are salvaged only when the
//! player asks for it by command, which `carried` sees to.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Duration;

use super::carried;
use crate::inventory::{Inventory, Mark, Thing};

/// How long salvage items gather before a batch goes.
const GATHER: Duration = Duration::from_secs(1);
/// The most in one salvage request.
pub(crate) const MOST_IN_A_BATCH: usize = 50;
/// How often the items waiting for salvage are looked for in the pack.
const SWEEP: Duration = Duration::from_secs(2);
/// How long an item picked up may take to show in the pack.
const ARRIVAL: Duration = Duration::from_secs(60);
/// How long a salvaged item has to leave the pack after the request is answered.
const RESULT_WAIT: Duration = Duration::from_secs(3);
/// Failed tries before an item rests, and rests before it is given up.
const TRIES: u32 = 3;
const REST: Duration = Duration::from_secs(60);
const RESTS: u32 = 3;
/// How often it is said that there is no salvaging tool.
const SAY_NO_TOOL: Duration = Duration::from_secs(300);
/// How often bags are looked over for combining with nothing salvaged.
const COMBINE_EVERY: Duration = Duration::from_secs(30);
/// The units a full bag holds.
const FULL_BAG: u32 = 100;
/// The item type of a salvaging tool.
const TINKERING_TOOL: u32 = 0x2000_0000;

/// A salvage bag by its name: "Salvage (42)" or "Iron Salvage (91)".
pub(crate) fn is_bag_name(name: &str) -> bool {
    name.to_ascii_lowercase().contains("salvage (")
}

/// A Foolproof tinkering material, which salvaging would turn into plain salvage.
pub(crate) fn is_foolproof(name: &str) -> bool {
    name.to_ascii_lowercase().contains("foolproof")
}

#[derive(Debug, Clone)]
struct Tracked {
    name: String,
    noted: Duration,
    seen: bool,
    tries: u32,
    rests: u32,
    rest_until: Duration,
    /// It was carried already and salvage was asked for by command.
    commanded: bool,
}

impl Tracked {
    fn new(name: &str, now: Duration) -> Self {
        Self {
            name: name.to_owned(),
            noted: now,
            seen: false,
            tries: 0,
            rests: 0,
            rest_until: Duration::ZERO,
            commanded: false,
        }
    }
}

/// What salvaging has done this session, and what waits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub queued: usize,
    pub watched: usize,
    pub salvaged: u32,
    pub requests: u32,
    pub kept: u32,
    pub combines: u32,
    pub merged: u32,
    pub failed: u32,
}

/// What a request out is for.
#[derive(Debug, Clone)]
pub(crate) enum Batch {
    /// Items to salvage, and the part-full bags that go with them.
    Items { items: Vec<u32>, bags: Vec<u32> },
    /// Part-full bags to combine.
    Bags(Vec<u32>),
}

impl Batch {
    /// Everything in the request.
    pub(crate) fn ids(&self) -> Vec<u32> {
        match self {
            Self::Items { items, bags } => items.iter().chain(bags).copied().collect(),
            Self::Bags(b) => b.clone(),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Salvager {
    tracked: BTreeMap<u32, Tracked>,
    queue: VecDeque<u32>,
    last_queued: Duration,
    last_sweep: Option<Duration>,
    /// The request answered, waiting for its items to go, until when.
    checking: Option<(Batch, Duration)>,
    told_no_tool: Option<Duration>,
    combine_pending: bool,
    last_combine: Option<Duration>,
    /// Bag sets that did not combine.
    stuck: BTreeSet<Vec<u32>>,
    tally: Tally,
}

/// Whether `t` is carried: in a pack, and neither worn nor a pack itself.
fn carried(inv: &Inventory, id: u32) -> Option<&Thing> {
    inv.items
        .get(&id)
        .filter(|t| inv.is_pack(t.container) && !t.worn && !t.pack)
}

/// The grouping a bag or an item combines in: its material and, where the profile has workmanship
/// ranges, its range (or its own whole workmanship outside them).
fn group_of(inv: &Inventory, material: u32, workmanship: f32) -> Option<(u32, u32, u32)> {
    if material == 0 {
        return None;
    }
    let Some(ranges) = &inv.combine else {
        return Some((material, 0, 0));
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = workmanship.max(0.0).floor() as u32;
    if whole == 0 {
        return Some((material, u32::MAX, u32::MAX));
    }
    Some(
        ranges
            .range(material, workmanship)
            .map_or((material, whole, whole), |(a, b)| (material, a, b)),
    )
}

/// The carried part-full bags with their groups.
fn part_full(inv: &Inventory) -> impl Iterator<Item = ((u32, u32, u32), u32)> + '_ {
    inv.carried().filter_map(|t| {
        let b = t.bag.filter(|b| b.units < FULL_BAG)?;
        if !is_bag_name(&t.name)
            || is_foolproof(&t.name)
            || t.mark == Some(Mark::Keep)
            || inv.held.contains(&t.id)
        {
            return None;
        }
        Some((group_of(inv, b.material, b.workmanship)?, t.id))
    })
}

impl Salvager {
    /// A pickup by a Salvage rule has been sent: the item is watched for, so that one that
    /// arrives with its corpse already shut is still salvaged.
    pub(crate) fn noted(&mut self, id: u32, name: &str, now: Duration) {
        if !is_bag_name(name) && !is_foolproof(name) {
            self.tracked
                .entry(id)
                .or_insert_with(|| Tracked::new(name, now));
        }
    }

    /// The pickup of `id` was refused or given up: unless it is here already, it is not salvaged.
    pub(crate) fn forget_unarrived(&mut self, id: u32) {
        if self.tracked.get(&id).is_some_and(|t| !t.seen) && !self.queue.contains(&id) {
            self.tracked.remove(&id);
        }
    }

    /// Looting stopped: nothing still on its way is waited for.
    pub(crate) fn forget_all_unarrived(&mut self) {
        let queue = &self.queue;
        self.tracked.retain(|id, t| t.seen || queue.contains(id));
    }

    /// A carried item the player asked to have salvaged.
    pub(crate) fn commanded(&mut self, id: u32, name: &str, now: Duration) {
        self.tracked.entry(id).or_insert_with(|| Tracked {
            seen: true,
            commanded: true,
            ..Tracked::new(name, now)
        });
        self.enqueue(id, now);
    }

    /// Drop what was asked for by command and has not gone yet.
    pub(crate) fn drop_commanded(&mut self) {
        let tracked = &self.tracked;
        self.queue
            .retain(|id| tracked.get(id).is_none_or(|t| !t.commanded));
        self.tracked.retain(|_, t| !t.commanded);
    }

    pub(crate) fn tally(&self) -> Tally {
        Tally {
            queued: self.queue.len(),
            watched: self.tracked.len(),
            ..self.tally
        }
    }

    /// An item picked up by a Salvage rule has arrived.
    pub(crate) fn looted(&mut self, id: u32, name: &str, now: Duration) {
        if is_bag_name(name) {
            self.combine_pending = true;
            return;
        }
        if is_foolproof(name) {
            return;
        }
        self.tracked
            .entry(id)
            .or_insert_with(|| Tracked::new(name, now));
        self.enqueue(id, now);
    }

    fn enqueue(&mut self, id: u32, now: Duration) {
        if !self.queue.contains(&id) {
            self.queue.push_back(id);
            self.last_queued = now;
        }
    }

    /// How many looted items are still to be salvaged.
    pub(crate) fn waiting(&self) -> usize {
        self.tracked.len()
    }

    /// Why `t` must not be salvaged, if anything says so.
    pub(crate) fn skip(inv: &Inventory, t: &Thing) -> Option<&'static str> {
        if t.bag.is_some() && is_bag_name(&t.name) {
            Some("it is already a salvage bag")
        } else if is_foolproof(&t.name) {
            Some("it is a Foolproof material")
        } else if t.bag.is_some() {
            Some("it is a tinkering material already")
        } else if t.worn {
            Some("you are wearing it")
        } else if inv.salvage_tool == Some(t.id) || t.item_type & TINKERING_TOOL != 0 {
            Some("it is a salvaging tool")
        } else if t.mark == Some(Mark::Keep) {
            Some("you marked it Keep")
        } else if t.extra.retained {
            Some("it is retained")
        } else if t.extra.listed {
            Some("it is on your weapons or items list")
        } else if t.pack {
            Some("it is a pack")
        } else if t.extra.material == 0 {
            Some("it has no material")
        } else {
            None
        }
    }

    /// Look for the tracked items in the pack, and judge a request that was answered. Lines for
    /// the log.
    pub(crate) fn tick(&mut self, inv: &Inventory, now: Duration, notes: &mut Vec<String>) {
        if let Some((batch, until)) = &self.checking {
            let ids = batch.ids();
            if ids.iter().all(|i| carried(inv, *i).is_some()) && now < *until {
                return;
            }
            let (batch, _) = self.checking.take().expect("checked above");
            self.judge(&batch, inv, now, notes);
        }
        if !self.queue.is_empty()
            && inv.salvage_tool.is_none()
            && self
                .told_no_tool
                .is_none_or(|t| now.saturating_sub(t) >= SAY_NO_TOOL)
        {
            self.told_no_tool = Some(now);
            notes.push(
                "Items to salvage are kept because there is no salvaging tool in the pack."
                    .to_owned(),
            );
        }
        if self
            .last_sweep
            .is_some_and(|t| now.saturating_sub(t) < SWEEP)
        {
            return;
        }
        self.last_sweep = Some(now);
        let mut forget = Vec::new();
        let mut again = Vec::new();
        for (id, t) in &mut self.tracked {
            if inv.items.get(id).is_some_and(|x| x.worn) {
                notes.push(format!(
                    "The {} is not salvaged because you are wearing it.",
                    t.name
                ));
                self.tally.kept += 1;
                forget.push(*id);
            } else if carried(inv, *id).is_some() {
                t.seen = true;
                if now >= t.rest_until && !self.queue.contains(id) && !inv.held.contains(id) {
                    again.push(*id);
                }
            } else if t.seen || now.saturating_sub(t.noted) >= ARRIVAL {
                forget.push(*id);
            }
        }
        for id in forget {
            self.tracked.remove(&id);
            self.queue.retain(|q| *q != id);
        }
        for id in again {
            self.enqueue(id, now);
        }
    }

    fn judge(&mut self, batch: &Batch, inv: &Inventory, now: Duration, notes: &mut Vec<String>) {
        match batch {
            Batch::Items { items, .. } => {
                let mut gone = 0;
                for id in items {
                    if carried(inv, *id).is_none() {
                        gone += 1;
                        self.tracked.remove(id);
                        continue;
                    }
                    let Some(t) = self.tracked.get_mut(id) else {
                        continue;
                    };
                    t.tries += 1;
                    if t.tries < TRIES {
                        self.enqueue(*id, now);
                    } else if t.rests + 1 < RESTS {
                        t.tries = 0;
                        t.rests += 1;
                        t.rest_until = now + REST;
                    } else {
                        notes.push(format!(
                            "The {} could not be salvaged, so it stays in the pack.",
                            t.name
                        ));
                        self.tally.kept += 1;
                        self.tracked.remove(id);
                    }
                }
                self.tally.salvaged += gone;
                self.tally.requests += u32::from(gone > 0);
                match gone {
                    0 => {}
                    1 => notes.push("Salvaged 1 item.".to_owned()),
                    n => notes.push(format!("Salvaged {n} items.")),
                }
                if self.queue.is_empty() {
                    self.combine_pending = true;
                }
            }
            Batch::Bags(bags) => {
                let left = bags.iter().filter(|i| carried(inv, **i).is_some()).count();
                if left == bags.len() {
                    self.stuck.insert(bags.clone());
                    self.tally.failed += 1;
                    notes.push(
                        "Salvage bags could not be combined, so they are left as they are."
                            .to_owned(),
                    );
                } else {
                    notes.push(format!("Combined {} salvage bags.", bags.len()));
                    self.tally.combines += 1;
                    self.tally.merged += u32::try_from(bags.len()).unwrap_or(0);
                    // More may merge now.
                    self.combine_pending = true;
                }
            }
        }
    }

    /// A batch of looted items ready to go, with the part-full bags that go with them: the queue
    /// is full or has gathered long enough, and there is a salvaging tool. With `one_material`
    /// the batch holds one material, as the salvage panel takes only one unless the player's
    /// Salvage Multiple option is on.
    pub(crate) fn batch(
        &mut self,
        inv: &Inventory,
        now: Duration,
        with_bags: bool,
        main_only: bool,
        one_material: bool,
        notes: &mut Vec<String>,
    ) -> Option<Batch> {
        if !self.items_due(now) || inv.salvage_tool.is_none() {
            return None;
        }
        let mut items = Vec::new();
        let queued: Vec<u32> = self.queue.drain(..).collect();
        let mut later = Vec::new();
        // The server pours everything of one material in a request into one bag, so a request
        // takes one workmanship band of each; the others wait for the next.
        let mut bands: BTreeMap<u32, (u32, u32, u32)> = BTreeMap::new();
        for id in queued {
            let Some(commanded) = self.tracked.get(&id).map(|t| t.commanded) else {
                continue;
            };
            if items.len() >= MOST_IN_A_BATCH {
                later.push(id);
                continue;
            }
            // Not in the pack, or in a trade or sale: the sweep queues it again when it can go.
            let Some(t) = inv
                .items
                .get(&id)
                .filter(|t| (inv.is_pack(t.container) || t.worn) && !inv.held.contains(&id))
            else {
                continue;
            };
            // Asked for by command, it is held to everything again as it goes.
            if commanded && t.judged.is_none() {
                later.push(id);
                continue;
            }
            let why = if commanded {
                carried::refusal(inv, t, main_only)
            } else {
                Self::skip(inv, t).map(str::to_owned)
            };
            if let Some(why) = why {
                notes.push(format!("The {} is not salvaged because {why}.", t.name));
                self.tracked.remove(&id);
                self.tally.kept += 1;
                continue;
            }
            if let Some(band) = group_of(inv, t.extra.material, t.extra.workmanship) {
                if one_material && !bands.is_empty() && !bands.contains_key(&band.0) {
                    later.push(id);
                    continue;
                }
                if *bands.entry(band.0).or_insert(band) != band {
                    later.push(id);
                    continue;
                }
            }
            items.push(id);
        }
        self.queue.extend(later);
        if items.is_empty() {
            return None;
        }
        let mut bags = Vec::new();
        if with_bags {
            let groups: BTreeSet<_> = items
                .iter()
                .filter_map(|id| inv.items.get(id))
                .filter_map(|t| {
                    // With ranges, an item of unknown workmanship joins no bag.
                    if inv.combine.is_some()
                        && (t.extra.workmanship < 1.0
                            || inv
                                .combine
                                .as_ref()?
                                .range(t.extra.material, t.extra.workmanship)
                                .is_none())
                    {
                        return None;
                    }
                    group_of(inv, t.extra.material, t.extra.workmanship)
                })
                .collect();
            bags = part_full(inv)
                .filter(|(g, id)| groups.contains(g) && !items.contains(id))
                .map(|(_, id)| id)
                .take(MOST_IN_A_BATCH - items.len())
                .collect();
        }
        Some(Batch::Items { items, bags })
    }

    /// Whether a batch of items is due.
    pub(crate) fn items_due(&self, now: Duration) -> bool {
        self.checking.is_none()
            && !self.queue.is_empty()
            && (self.queue.len() >= MOST_IN_A_BATCH
                || now.saturating_sub(self.last_queued) >= GATHER)
    }

    /// Whether an item is on its way, queued or being salvaged.
    pub(crate) fn at_work(&self) -> bool {
        self.checking.is_some() || !self.queue.is_empty() || self.tracked.values().any(|t| !t.seen)
    }

    /// Part-full bags of one group to combine, when it is time to look: after salvaging, and
    /// every half minute.
    pub(crate) fn bags(&self, inv: &Inventory, now: Duration) -> Option<Vec<u32>> {
        if self.checking.is_some() || !self.queue.is_empty() || inv.salvage_tool.is_none() {
            return None;
        }
        let due = self.combine_pending
            || self
                .last_combine
                .is_none_or(|t| now.saturating_sub(t) >= COMBINE_EVERY);
        if !due {
            return None;
        }
        let mut groups: BTreeMap<(u32, u32, u32), Vec<u32>> = BTreeMap::new();
        for (g, id) in part_full(inv) {
            groups.entry(g).or_default().push(id);
        }
        groups.into_values().find_map(|mut ids| {
            ids.sort_unstable();
            ids.truncate(MOST_IN_A_BATCH);
            (ids.len() >= 2 && !self.stuck.contains(&ids)).then_some(ids)
        })
    }

    /// The bags were looked over and there was nothing to combine.
    pub(crate) fn looked(&mut self, now: Duration) {
        self.combine_pending = false;
        self.last_combine = Some(now);
    }

    /// The request went: it is judged once it is answered.
    pub(crate) fn sent(&mut self, batch: &Batch, now: Duration) {
        if matches!(batch, Batch::Bags(_)) {
            self.looked(now);
        }
    }

    /// The request was answered, or came to nothing: its items are looked for.
    pub(crate) fn answered(&mut self, batch: Batch, now: Duration) {
        self.checking = Some((batch, now + RESULT_WAIT));
    }

    /// The request was stopped before it was answered: its items go again.
    pub(crate) fn stopped(&mut self, batch: &Batch, now: Duration) {
        match batch {
            Batch::Items { items, .. } => {
                for id in items {
                    self.enqueue(*id, now);
                }
            }
            Batch::Bags(_) => self.combine_pending = true,
        }
    }
}
