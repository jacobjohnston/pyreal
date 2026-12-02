//! Auto-Sell: once the pack fills up, a walk to a vendor in sight, the Junk-marked items and the
//! loot profile's sell items sold, a restock list bought, and a walk back.
//!
//! Making the sell list is a job spread over ticks within the tick's budget. A Keep-marked item,
//! a worn one and a side pack are never sold, and an item the vendor would not buy is not offered
//! again. A restock trip ([`AutoSell::restock_now`]) only buys: Buff Others uses one to buy
//! components.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind};
use crate::activity::{Activity, After, Answer, Priority, Report, Signal, Step, View, Want};
use crate::clock::Budget;
use crate::command::Command;
use crate::inventory::{Inventory, Mark, Thing, Verdict};
use crate::world::Place;

/// One row of the restock list: a ware's name, and how many to carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restock {
    pub name: String,
    pub count: u32,
}

/// Auto-Sell's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SellSettings {
    /// Sell the items marked Junk.
    pub junk: bool,
    /// Sell what the loot profile says to sell.
    pub profile: bool,
    /// Go when the packs have this many free slots or fewer.
    pub free_slots: u32,
    /// Go too when the burden reaches this share of capacity, in percent; 0 never.
    pub burden_percent: u32,
    /// The vendor to go to, by name; the nearest one when none is named.
    pub vendor: Option<String>,
    pub restock: Vec<Restock>,
}

impl Default for SellSettings {
    fn default() -> Self {
        Self {
            junk: true,
            profile: true,
            free_slots: 2,
            burden_percent: 0,
            vendor: None,
            restock: Vec::new(),
        }
    }
}

/// How close to the vendor the walk ends, in metres.
const AT_VENDOR: f32 = 3.0;
/// How long the vendor's wares are waited for once it is used.
const SHOP_WAIT: Duration = Duration::from_secs(3);
/// The most items one sale offers.
const SELL_BATCH: usize = 25;
/// How long Auto-Sell waits after a trip could not be made.
const TRIP_HOLD: Duration = Duration::from_secs(120);
/// How long after the policy or the client refuses an action.
const REFUSED_HOLD: Duration = Duration::from_secs(60);
/// A walk's time: this much, and a second for every two metres.
const WALK_BASE: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq)]
enum Stage {
    Walk,
    Open { until: Option<Duration> },
    Sell { offered: Vec<u32> },
    Buy,
    Close,
    Back,
}

#[derive(Debug, Clone, PartialEq)]
struct Trip {
    vendor: u32,
    vendor_name: String,
    home: Option<Place>,
    /// Items still to sell.
    list: Vec<u32>,
    stage: Stage,
    coins_before: u64,
    /// Pyreals the sale brought, once it is over.
    earned: Option<u64>,
    sold: u32,
    bought: Vec<(String, u32)>,
}

/// The sell list in the making, a few items a tick.
#[derive(Debug, Clone, Default)]
struct Planning {
    ids: Vec<u32>,
    cursor: usize,
    list: Vec<u32>,
}

/// The Auto-Sell activity.
#[derive(Debug)]
pub struct AutoSell {
    pub settings: SellSettings,
    planning: Option<Planning>,
    trip: Option<Trip>,
    sent: bool,
    /// Items a vendor would not buy, by id.
    unsold: BTreeSet<u32>,
    /// No trip until then, and why.
    hold: Option<(Duration, String)>,
    notes: Vec<String>,
    /// The last trip's line, for the row.
    last: Option<String>,
    report: Report,
    /// A restock trip was asked for: the next trip buys even with nothing to sell.
    asked: bool,
    /// Trips only buy, never sell.
    buy_only: bool,
}

impl Default for AutoSell {
    fn default() -> Self {
        Self::new(SellSettings::default())
    }
}

impl AutoSell {
    #[must_use]
    pub fn new(settings: SellSettings) -> Self {
        Self {
            settings,
            planning: None,
            trip: None,
            sent: false,
            unsold: BTreeSet::new(),
            hold: None,
            notes: Vec::new(),
            last: None,
            report: Report::default(),
            asked: false,
            buy_only: false,
        }
    }

    /// Trips that only buy the restock list, never selling.
    #[must_use]
    pub fn buying_only(mut self) -> Self {
        self.buy_only = true;
        self
    }

    /// Go and buy the restock list now, with or without anything to sell.
    pub fn restock_now(&mut self) {
        self.asked = true;
    }

    /// Whether a trip is planned or under way.
    #[must_use]
    pub fn on_trip(&self) -> bool {
        self.trip.is_some() || self.planning.is_some()
    }

    /// The last trip's line.
    #[must_use]
    pub fn last_trip(&self) -> Option<&str> {
        self.last.as_deref()
    }

    /// Why no trip is made for now, if one waits.
    #[must_use]
    pub fn held(&self, now: Duration) -> Option<&str> {
        self.hold
            .as_ref()
            .filter(|(t, _)| now < *t)
            .map(|(_, why)| why.as_str())
    }

    fn inventory<'a>(view: &View<'a>) -> Option<&'a Arc<Inventory>> {
        view.world.inventory.as_ref()
    }

    /// Whether `t` goes on the sell list.
    #[must_use]
    pub fn sells(&self, t: &Thing) -> bool {
        let junk = self.settings.junk && t.mark == Some(Mark::Junk);
        let profile =
            self.settings.profile && t.mark.is_none() && t.verdict() == Some(Verdict::Sell);
        (junk || profile)
            && t.sellable
            && !t.worn
            && !t.pack
            && t.value > 0
            && !self.unsold.contains(&t.id)
    }

    /// Whether anything carried is to be sold.
    fn anything_to_sell(&self, inv: &Inventory) -> bool {
        inv.carried().any(|t| self.sells(t))
    }

    /// Whether the pack is short of room or heavy enough to call for a trip.
    fn room_short(&self, inv: &Inventory) -> bool {
        let slots = inv.free_slots() <= self.settings.free_slots || inv.pack_full();
        let burden = self.settings.burden_percent > 0
            && inv.burden_percent() >= self.settings.burden_percent;
        slots || burden
    }

    /// Whether the pack calls for a trip.
    fn due(&self, inv: &Inventory) -> bool {
        self.room_short(inv) && self.anything_to_sell(inv)
    }

    fn act<C: From<Command>>(
        &mut self,
        kind: ActionKind,
        domain: AutoDomain,
        c: Command,
        what: String,
        timeout: Option<Duration>,
    ) -> Step<C> {
        self.sent = true;
        let a = Action::command(kind, Some(domain), C::from(c), what);
        Step::Act(match timeout {
            Some(t) => a.with_timeout(t),
            None => a,
        })
    }

    fn walk_time(metres: f32) -> Duration {
        WALK_BASE + Duration::from_secs_f32((metres.max(0.0) / 2.0).min(600.0))
    }

    /// Give up the trip for a while, with a line.
    fn give_up(&mut self, now: Duration, line: String) {
        self.trip = None;
        self.planning = None;
        self.hold = Some((now + TRIP_HOLD, line.clone()));
        self.notes.push(line);
    }

    /// The trip's end: what was sold and bought.
    fn finish(&mut self, trip: &Trip, inv: &Inventory) -> String {
        let earned = trip
            .earned
            .unwrap_or_else(|| inv.coins.saturating_sub(trip.coins_before));
        let mut line = match trip.sold {
            0 if self.buy_only => format!("At {}:", trip.vendor_name),
            0 => format!("Nothing was sold to {}.", trip.vendor_name),
            1 => format!("Sold 1 item to {} for {earned} pyreals.", trip.vendor_name),
            n => format!(
                "Sold {n} items to {} for {earned} pyreals.",
                trip.vendor_name
            ),
        };
        for (name, n) in &trip.bought {
            line.push_str(&format!(" Bought {n} {name}."));
        }
        if self.buy_only && trip.bought.is_empty() {
            line.push_str(" Nothing was bought.");
        }
        self.notes.push(line.clone());
        self.last = Some(line.clone());
        line
    }

    #[allow(clippy::too_many_lines)]
    fn step<C: From<Command>>(
        &mut self,
        inv: &Inventory,
        view: &View<'_>,
        budget: &mut Budget<'_>,
    ) -> Step<C> {
        let now = view.now;
        // The sell list first, a few items a tick.
        if let Some(mut p) = self.planning.take() {
            while p.cursor < p.ids.len() {
                if !budget.spend() {
                    self.planning = Some(p);
                    return Step::Working;
                }
                let id = p.ids[p.cursor];
                if inv.items.get(&id).is_some_and(|t| self.sells(t)) {
                    p.list.push(id);
                }
                p.cursor += 1;
            }
            if p.list.is_empty() && !self.asked {
                return Step::Done("nothing was left to sell".into());
            }
            let vendor = match &self.settings.vendor {
                Some(name) => inv
                    .vendors
                    .iter()
                    .find(|v| v.name.eq_ignore_ascii_case(name)),
                None => inv.vendors.first(),
            };
            let Some(v) = vendor else {
                let nothing = if self.asked {
                    "nothing was bought"
                } else {
                    "nothing was sold"
                };
                let line = match &self.settings.vendor {
                    Some(name) => format!("{name} is not in sight, so {nothing}."),
                    None => format!("No vendor is in sight, so {nothing}."),
                };
                self.asked = false;
                self.give_up(now, line);
                return Step::Failed("no vendor is in sight".into());
            };
            self.asked = false;
            self.trip = Some(Trip {
                vendor: v.id,
                vendor_name: v.name.clone(),
                home: view.world.position,
                list: p.list,
                stage: Stage::Walk,
                coins_before: inv.coins,
                earned: None,
                sold: 0,
                bought: Vec::new(),
            });
        }
        let Some(mut trip) = self.trip.take() else {
            return Step::Done("no trip is planned".into());
        };
        let vendor = inv.vendors.iter().find(|v| v.id == trip.vendor);
        let shop_open = inv.shop.as_ref().is_some_and(|s| s.vendor == trip.vendor);
        match trip.stage.clone() {
            Stage::Walk => {
                let Some(v) = vendor else {
                    let line =
                        format!("{} is out of sight, so nothing was sold.", trip.vendor_name);
                    self.give_up(now, line);
                    return Step::Failed("the vendor is out of sight".into());
                };
                let what = if trip.list.is_empty() {
                    format!("walking to {} to buy the restock list", trip.vendor_name)
                } else {
                    format!(
                        "walking to {} to sell {} items",
                        trip.vendor_name,
                        trip.list.len()
                    )
                };
                let t = Self::walk_time(v.distance);
                let c = Command::WalkTo {
                    object: trip.vendor,
                    metres: AT_VENDOR,
                };
                self.trip = Some(trip);
                self.act(ActionKind::Move, AutoDomain::Nav, c, what, Some(t))
            }
            Stage::Open { until } => {
                if shop_open {
                    trip.stage = Stage::Sell {
                        offered: Vec::new(),
                    };
                    self.trip = Some(trip);
                    return self.step(inv, view, budget);
                }
                match until {
                    Some(t) if now >= t => {
                        let line = format!(
                            "{} did not show their wares, so nothing was sold.",
                            trip.vendor_name
                        );
                        trip.stage = Stage::Back;
                        self.trip = Some(trip);
                        self.notes.push(line.clone());
                        self.last = Some(line);
                        Step::Working
                    }
                    Some(_) => {
                        self.trip = Some(trip);
                        Step::Working
                    }
                    None => {
                        if !inv.ready {
                            self.trip = Some(trip);
                            return Step::Working;
                        }
                        let what = format!("asking {} for their wares", trip.vendor_name);
                        let c = Command::Use(trip.vendor);
                        self.trip = Some(trip);
                        self.act(ActionKind::Vendor, AutoDomain::Vendor, c, what, None)
                    }
                }
            }
            Stage::Sell { offered } => {
                // What was offered and is still carried: the vendor would not buy it.
                for id in &offered {
                    if let Some(t) = inv.items.get(id).filter(|t| inv.is_pack(t.container)) {
                        self.unsold.insert(*id);
                        self.notes.push(format!(
                            "{} would not buy the {}.",
                            trip.vendor_name, t.name
                        ));
                    } else {
                        trip.sold += 1;
                    }
                }
                let buys = inv.shop.as_ref().map_or(u32::MAX, |s| s.buys);
                let mut refused = Vec::new();
                trip.list.retain(|id| {
                    let Some(t) = inv.items.get(id) else {
                        return false;
                    };
                    if t.item_type & buys == 0 {
                        refused.push(t.name.clone());
                        return false;
                    }
                    self.sells(t) && inv.is_pack(t.container)
                });
                if !refused.is_empty() {
                    self.notes.push(format!(
                        "{} does not buy {} of the items, so they were kept.",
                        trip.vendor_name,
                        refused.len()
                    ));
                }
                if !shop_open && !trip.list.is_empty() {
                    trip.stage = Stage::Open { until: None };
                    self.trip = Some(trip);
                    return Step::Working;
                }
                if trip.list.is_empty() {
                    trip.earned = Some(inv.coins.saturating_sub(trip.coins_before));
                    trip.stage = Stage::Buy;
                    self.trip = Some(trip);
                    return self.step(inv, view, budget);
                }
                if !inv.ready {
                    trip.stage = Stage::Sell {
                        offered: Vec::new(),
                    };
                    self.trip = Some(trip);
                    return Step::Working;
                }
                let n = trip.list.len().min(SELL_BATCH);
                let batch: Vec<u32> = trip.list.drain(..n).collect();
                let what = format!("selling {} items to {}", batch.len(), trip.vendor_name);
                trip.stage = Stage::Sell {
                    offered: batch.clone(),
                };
                self.trip = Some(trip);
                self.act(
                    ActionKind::Vendor,
                    AutoDomain::Vendor,
                    Command::Sell(batch),
                    what,
                    None,
                )
            }
            Stage::Buy => {
                let Some(shop) = inv.shop.as_ref().filter(|_| shop_open) else {
                    trip.stage = Stage::Back;
                    self.trip = Some(trip);
                    return self.step(inv, view, budget);
                };
                let mut coins = inv.coins;
                let mut buy = Vec::new();
                for r in &self.settings.restock {
                    let have: u32 = inv
                        .carried()
                        .filter(|t| t.name.eq_ignore_ascii_case(&r.name))
                        .map(|t| t.stack)
                        .sum();
                    let need = r.count.saturating_sub(have);
                    if need == 0 {
                        continue;
                    }
                    let Some(w) = shop
                        .wares
                        .iter()
                        .find(|w| w.name.eq_ignore_ascii_case(&r.name))
                    else {
                        self.notes
                            .push(format!("{} does not sell {}.", trip.vendor_name, r.name));
                        continue;
                    };
                    let afford = if w.price == 0 {
                        need
                    } else {
                        u32::try_from(coins / u64::from(w.price)).unwrap_or(u32::MAX)
                    };
                    let n = need.min(afford);
                    if n < need {
                        self.notes.push(format!(
                            "There were pyreals for {n} {} of the {need} wanted.",
                            w.name
                        ));
                    }
                    if n > 0 {
                        coins -= u64::from(w.price) * u64::from(n);
                        buy.push((w.id, n));
                        trip.bought.push((w.name.clone(), n));
                    }
                }
                if buy.is_empty() {
                    trip.stage = Stage::Close;
                    self.trip = Some(trip);
                    return self.step(inv, view, budget);
                }
                if !inv.ready {
                    trip.bought.clear();
                    self.trip = Some(trip);
                    return Step::Working;
                }
                let what = format!("buying the restock list from {}", trip.vendor_name);
                self.trip = Some(trip);
                self.act(
                    ActionKind::Vendor,
                    AutoDomain::Vendor,
                    Command::Buy(buy),
                    what,
                    None,
                )
            }
            Stage::Close => {
                if !shop_open {
                    trip.stage = Stage::Back;
                    self.trip = Some(trip);
                    return self.step(inv, view, budget);
                }
                let what = format!("closing {}'s wares", trip.vendor_name);
                self.trip = Some(trip);
                self.act(
                    ActionKind::Vendor,
                    AutoDomain::Vendor,
                    Command::CloseShop,
                    what,
                    None,
                )
            }
            Stage::Back => {
                let Some(home) = trip.home else {
                    let line = self.finish(&trip, inv);
                    return Step::Done(line);
                };
                let here = view.world.position;
                if here.is_some_and(|p| !p.moved_from(&home, 2.0)) {
                    let line = self.finish(&trip, inv);
                    return Step::Done(line);
                }
                let metres = here.map_or(0.0, |p| {
                    let (dx, dy) = (p.x - home.x, p.y - home.y);
                    (dx * dx + dy * dy).sqrt()
                });
                self.trip = Some(trip);
                self.act(
                    ActionKind::Move,
                    AutoDomain::Nav,
                    Command::WalkBack(home),
                    "walking back".to_owned(),
                    Some(Self::walk_time(metres.max(60.0))),
                )
            }
        }
    }

    fn update_report(&mut self, inv: Option<&Inventory>, now: Duration) {
        let what = match (
            self.settings.junk,
            self.settings.profile,
            inv.and_then(|i| i.profile.clone()),
        ) {
            (true, true, Some(p)) => format!("Junk-marked items and {p}'s sell items"),
            (false, true, Some(p)) => format!("{p}'s sell items"),
            (true, _, _) => "Junk-marked items".to_owned(),
            _ => "nothing".to_owned(),
        };
        let at = self
            .settings
            .vendor
            .clone()
            .unwrap_or_else(|| "the nearest vendor".to_owned());
        let mut settings = format!("Sells {what} at {at} and walks back.");
        for r in &self.settings.restock {
            settings.push_str(&format!(" Restocks {} to {}.", r.name, r.count));
        }
        let mut warning = false;
        let doing = match (&self.planning, &self.trip) {
            (Some(_), _) => "Making the sell list.".to_owned(),
            (_, Some(t)) => match &t.stage {
                Stage::Walk if t.list.is_empty() => {
                    format!("Walking to {} to buy the restock list.", t.vendor_name)
                }
                Stage::Walk => format!(
                    "Walking to {} to sell {} items.",
                    t.vendor_name,
                    t.list.len()
                ),
                Stage::Open { .. } => format!("Asking {} for their wares.", t.vendor_name),
                Stage::Sell { offered } => format!(
                    "Selling {} items to {}.",
                    offered.len() + t.list.len(),
                    t.vendor_name
                ),
                Stage::Buy => format!("Buying from {}.", t.vendor_name),
                Stage::Close => format!("Closing {}'s wares.", t.vendor_name),
                Stage::Back => "Walking back.".to_owned(),
            },
            (None, None) => match self.hold.as_ref().filter(|(t, _)| now < *t) {
                Some((_, why)) => {
                    warning = true;
                    why.clone()
                }
                // Nothing to sell is a problem only once the pack calls for a trip.
                None if inv.is_some_and(|i| !self.anything_to_sell(i) && self.room_short(i)) => {
                    warning = true;
                    "Nothing carried is marked to sell, so no trip is made.".to_owned()
                }
                None if inv.is_some_and(|i| !self.anything_to_sell(i)) => {
                    "Nothing carried is marked to sell.".to_owned()
                }
                None => match self.settings.free_slots {
                    1 => "Goes when the pack has 1 free slot or none.".to_owned(),
                    n => format!("Goes when the pack has {n} free slots or fewer."),
                },
            },
        };
        let mut notes = Vec::new();
        if let Some(l) = &self.last {
            notes.push(l.clone());
        }
        self.report = Report {
            settings: Some(settings),
            doing: Some(doing),
            warning,
            notes,
            ..Report::default()
        };
    }
}

impl<C: From<Command>> Activity<C> for AutoSell {
    fn id(&self) -> &str {
        "auto-sell"
    }

    fn name(&self) -> &str {
        "Auto-Sell"
    }

    fn priority(&self) -> Priority {
        Priority::Errands
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::VendorTrip)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved, Signal::QueueServed]
    }

    fn stall_after(&self) -> Duration {
        Duration::from_secs(90)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let inv = Self::inventory(view).cloned();
        self.update_report(inv.as_deref(), view.now);
        let inv = inv?;
        if let Some(t) = &self.trip {
            return Some(Want::because(format!(
                "A trip to {} is under way.",
                t.vendor_name
            )));
        }
        if self.planning.is_some() {
            return Some(Want::because("The sell list is being made."));
        }
        if self.hold.as_ref().is_some_and(|(t, _)| view.now < *t) {
            return None;
        }
        if self.asked {
            return Some(Want::because("A restock trip was asked for."));
        }
        (!self.buy_only && self.due(&inv))
            .then(|| Want::because("The pack is filling up with items to sell."))
    }

    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C> {
        let Some(inv) = Self::inventory(view).cloned() else {
            return Step::Working;
        };
        if self.sent {
            return Step::Working;
        }
        if self.trip.is_none() && self.planning.is_none() {
            if inv.busy {
                return Step::Working;
            }
            let ids = if self.buy_only {
                Vec::new()
            } else {
                inv.carried().map(|t| t.id).collect()
            };
            self.planning = Some(Planning {
                ids,
                ..Planning::default()
            });
        }
        let step = self.step(&inv, view, budget);
        self.update_report(Some(&inv), view.now);
        step
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        self.sent = false;
        let inv = Self::inventory(view).cloned().unwrap_or_default();
        let Some(mut trip) = self.trip.take() else {
            return After::More;
        };
        let failed = match answer {
            Answer::Done => None,
            Answer::Failed(why) | Answer::Refused(why) => Some(why.clone()),
            Answer::TimedOut => Some("no answer came".to_owned()),
        };
        if let Answer::Refused(why) = answer {
            // The gate or the client refused: the trip ends here for now.
            self.hold = Some((
                now + REFUSED_HOLD,
                format!("Auto-Sell waits a minute: {why}"),
            ));
            self.notes
                .push(format!("Auto-Sell stopped its trip: {why}"));
            self.update_report(Some(&inv), now);
            return After::Done(String::new());
        }
        match (&trip.stage, failed) {
            (Stage::Walk, None) => trip.stage = Stage::Open { until: None },
            (Stage::Walk, Some(why)) => {
                let line = format!(
                    "Auto-Sell could not reach {}, so nothing was sold.",
                    trip.vendor_name
                );
                self.notes.push(line.clone());
                self.last = Some(line.clone());
                self.hold = Some((now + TRIP_HOLD, line.clone()));
                // The player took the controls: no walk back against them.
                if why.contains("interrupted") || why.contains("player") {
                    self.update_report(Some(&inv), now);
                    return After::Done(line);
                }
                trip.list.clear();
                trip.stage = Stage::Back;
            }
            (Stage::Open { .. }, None) => {
                trip.stage = Stage::Open {
                    until: Some(now + SHOP_WAIT),
                }
            }
            (Stage::Open { .. }, Some(_)) => {
                let line = format!(
                    "{} would not show their wares, so nothing was sold.",
                    trip.vendor_name
                );
                self.notes.push(line.clone());
                self.last = Some(line);
                trip.stage = Stage::Back;
            }
            (Stage::Sell { offered }, Some(_)) => {
                // The whole sale was refused: none of it is offered again.
                self.unsold.extend(offered.iter().copied());
                self.notes.push(format!(
                    "{} would not buy {} items, so they were kept.",
                    trip.vendor_name,
                    offered.len()
                ));
                trip.stage = Stage::Sell {
                    offered: Vec::new(),
                };
            }
            (Stage::Sell { .. }, None) => {}
            (Stage::Buy, Some(_)) => {
                self.notes.push(format!(
                    "{} would not sell the restock list.",
                    trip.vendor_name
                ));
                trip.bought.clear();
                trip.stage = Stage::Close;
            }
            (Stage::Buy, None) => trip.stage = Stage::Close,
            (Stage::Close, _) => trip.stage = Stage::Back,
            (Stage::Back, None) => {
                let line = self.finish(&trip, &inv);
                self.update_report(Some(&inv), now);
                return After::Done(line);
            }
            (Stage::Back, Some(_)) => {
                let mut line = self.finish(&trip, &inv);
                line.push_str(" The walk back did not get all the way.");
                self.last = Some(line.clone());
                self.update_report(Some(&inv), now);
                return After::Done(line);
            }
        }
        self.trip = Some(trip);
        self.update_report(Some(&inv), now);
        After::More
    }

    fn reset(&mut self) {
        self.trip = None;
        self.planning = None;
        self.sent = false;
        self.asked = false;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn report(&self) -> Report {
        self.report.clone()
    }
}
