//! A sample of Auto-Loot and Auto-Sell for tests and pictures: a character's packs, corpses and
//! a vendor, and the engine over a world that answers as a server would, moving the items. Only
//! with `test-support`.

use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use crate::inventory::{
    Bag, Container, Inventory, Judgement, Pack, Shop, Source, Thing, Vendor, Verdict, Ware,
};
use crate::rynth_loot::{RynthLoot, RynthSettings};
use crate::sample::SampleWorld;
use crate::sell::{AutoSell, SellSettings};
use crate::{Automation, Body, Clock, Command, FakeClock, Log, Place, Settings, Status, WallTime};

/// The character, which is its main pack.
pub const ME: u32 = 0x5000_1000;
/// A side pack.
pub const SIDE: u32 = 0x5000_1001;
/// A salvaging tool.
pub const UST: u32 = 0x5000_1002;
pub const VENDOR: u32 = 0x8000_3000;
/// The item types a vendor buys in the sample: everything.
pub const BUYS_ALL: u32 = u32::MAX;
/// A weapon's item type bit.
pub const WEAPON: u32 = 0x0000_0001;
/// A gem's.
pub const GEM: u32 = 0x0000_0800;

/// An item `id` named `name` of class `id`'s low half in `container`: one of a kind, worth 100
/// and weighing 50.
#[must_use]
pub fn thing(id: u32, name: &str, container: u32) -> Thing {
    Thing {
        id,
        name: name.to_owned(),
        class: id & 0xFFFF,
        container,
        item_type: WEAPON,
        stack: 1,
        max_stack: 1,
        burden: 50,
        value: 100,
        mark: None,
        judged: Some(Judgement::new(Verdict::Leave, None)),
        bag: None,
        pack: false,
        worn: false,
        sellable: true,
        attuned: false,
        bonded: false,
        icon: 0,
        appraised: true,
        never_sell: None,
        learn: None,
        key: false,
        lockpick: false,
        unknown_spell: None,
        extra: crate::inventory::ItemExtra::default(),
    }
}

/// `t` judged `verdict` by the rule `rule`.
#[must_use]
pub fn judged(mut t: Thing, verdict: Verdict, rule: &str) -> Thing {
    let mut j = Judgement::new(verdict, Some(rule.to_owned()));
    if let Verdict::KeepUpTo(_) = verdict {
        j.count_key = Some(rule.to_owned());
        j.counts_for = vec![rule.to_owned()];
    }
    t.judged = Some(j);
    t
}

/// A salvage bag of `material` at `workmanship` holding `units`, in the main pack.
#[must_use]
pub fn bag(id: u32, material: u32, workmanship: f32, units: u32) -> Thing {
    let mut t = thing(id, &format!("Salvage ({units})"), ME);
    t.bag = Some(Bag {
        material,
        workmanship,
        units,
    });
    t
}

/// A character with a main pack of `slots` and nothing in it, carrying 100 of 1,000 burden and
/// 1,000 pyreals.
#[must_use]
pub fn inventory(slots: u32) -> Inventory {
    Inventory {
        packs: vec![Pack {
            id: ME,
            slots,
            used: 0,
        }],
        burden: 100,
        capacity: 1000,
        coins: 1000,
        ready: true,
        profile: Some("Loot.utl".into()),
        ..Inventory::default()
    }
}

/// Put `t` where it says, counting its slot and burden when it is carried.
pub fn put(inv: &mut Inventory, t: Thing) {
    if let Some(p) = inv.packs.iter_mut().find(|p| p.id == t.container) {
        p.used += 1;
        inv.burden += t.burden;
    }
    if let Some(c) = inv.containers.iter_mut().find(|c| c.id == t.container) {
        c.items.push(t.id);
    }
    inv.items.insert(t.id, t);
}

/// Take `id` out of wherever it is.
pub fn take_out(inv: &mut Inventory, id: u32) -> Option<Thing> {
    let t = inv.items.remove(&id)?;
    if let Some(p) = inv.packs.iter_mut().find(|p| p.id == t.container) {
        p.used = p.used.saturating_sub(1);
        inv.burden = inv.burden.saturating_sub(t.burden);
    }
    for c in &mut inv.containers {
        c.items.retain(|i| *i != id);
    }
    Some(t)
}

/// A corpse of the character's own kill, shut, `metres` away.
#[must_use]
pub fn corpse(id: u32, name: &str, metres: f32) -> Container {
    Container {
        id,
        name: name.to_owned(),
        source: Source::Own,
        distance: metres,
        open: false,
        items: Vec::new(),
        described: false,
        killer: None,
        rare: false,
        locked: false,
        locked_now: false,
        place: None,
        use_radius: None,
        resist: None,
        pick_percent: None,
    }
}

/// A corpse and its items, shut until it is used.
pub fn add_corpse(inv: &mut Inventory, c: Container, items: Vec<Thing>) {
    inv.containers.push(c);
    for t in items {
        put(inv, t);
    }
}

/// The sample's vendor, `metres` away.
#[must_use]
pub fn vendor(metres: f32) -> Vendor {
    Vendor {
        id: VENDOR,
        name: "Thomas the Shopkeeper".into(),
        distance: metres,
        place: Some(Place {
            cell: 0xA9B4_0021,
            x: 10.0,
            y: 10.0,
            z: 0.0,
        }),
    }
}

/// The engine with Auto-Loot and Auto-Sell over a world that answers as a server would.
#[derive(Debug)]
pub struct Errands {
    pub clock: Arc<FakeClock>,
    pub world: SampleWorld,
    pub engine: Automation<SampleWorld>,
    pub inv: Inventory,
    /// The vendor's wares, shown when it is used.
    pub wares: Vec<Ware>,
    /// The item types the vendor buys.
    pub buys: u32,
    /// Items the server refuses to move, packs it puts nothing in or containers it refuses to
    /// open, with the refusal.
    pub refuse: Vec<(u32, String)>,
    /// Items whose move, appraisal or containers whose use gets no answer.
    pub silent: Vec<u32>,
    /// Corpses and scrolls whose use the server answers with this line only.
    pub kept_shut: Vec<(u32, String)>,
    /// Whether the world answers at all.
    pub serving: bool,
    /// Keys and the chests each opens.
    pub fits: Vec<(u32, u32)>,
    /// The server calls every key used on a chest unusable.
    pub keys_unusable: bool,
    /// A walk gets stuck and fails.
    pub walks_fail: bool,
    /// The next this many walks are cut short, as the server's own moving of the character
    /// does.
    pub walks_cut: u32,
    /// Items whose mana shows only once they are appraised, as the game's do.
    pub hidden_mana: Vec<(u32, u32)>,
    /// Stones that read empty but are charged: the server says the item is already full of mana.
    pub full_stones: Vec<u32>,
    /// What the server says, given to the next tick as chat.
    pub said: Vec<String>,
}

impl Errands {
    /// The engine with Auto-Loot and Auto-Sell over `inv`.
    #[must_use]
    pub fn new(sell: SellSettings, inv: Inventory, settings: Settings) -> Self {
        Self::with(RynthLoot::default(), sell, inv, settings)
    }

    /// The engine with the looter set by `rynth`, over `inv`.
    #[must_use]
    pub fn rynth(rynth: RynthSettings, inv: Inventory) -> Self {
        Self::with(
            RynthLoot::new(rynth),
            SellSettings::default(),
            inv,
            Settings::default(),
        )
    }

    /// The engine with this looter over `inv`, for a test that keeps a handle of its own.
    #[must_use]
    pub fn looter(loot: RynthLoot, inv: Inventory) -> Self {
        Self::with(loot, SellSettings::default(), inv, Settings::default())
    }

    fn with(loot: RynthLoot, sell: SellSettings, inv: Inventory, settings: Settings) -> Self {
        let clock = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        let dyn_clock: Arc<dyn Clock> = clock.clone();
        let mut engine = Automation::new(dyn_clock, settings, Log::in_memory());
        engine.add(Box::new(loot));
        engine.add(Box::new(AutoSell::new(sell)));
        let mut world = SampleWorld::new();
        world.obs.position = Some(Place {
            cell: 0xA9B4_0021,
            x: 60.0,
            y: 60.0,
            z: 0.0,
        });
        let mut s = Self {
            clock,
            world,
            engine,
            inv,
            wares: Vec::new(),
            buys: BUYS_ALL,
            refuse: Vec::new(),
            silent: Vec::new(),
            kept_shut: Vec::new(),
            serving: true,
            fits: Vec::new(),
            keys_unusable: false,
            walks_fail: false,
            walks_cut: 0,
            hidden_mana: Vec::new(),
            full_stones: Vec::new(),
            said: Vec::new(),
        };
        s.set();
        s
    }

    /// Turn `f` on or off; the policy's sentence when it is refused.
    ///
    /// # Errors
    /// The world does not allow it.
    pub fn switch(&mut self, f: BotFeature, on: bool) -> Result<(), String> {
        self.set();
        self.engine.set_feature(&mut self.world, f, on)
    }

    /// The inventory as it stands, to the world.
    pub fn set(&mut self) {
        self.world.obs.pack_full = self.inv.loot_full();
        self.world.obs.inventory = Some(Arc::new(self.inv.clone()));
    }

    /// Move the clock on `secs` and tick.
    pub fn after(&mut self, secs: f64) {
        self.clock.advance(Duration::from_secs_f64(secs));
        self.set();
        self.world.obs.loot_lines = std::mem::take(&mut self.said);
        self.engine.tick(&mut self.world);
    }

    /// Tick, answering every action as the server would, `ticks` times a tenth of a second apart.
    pub fn run(&mut self, ticks: usize) {
        for _ in 0..ticks {
            self.after(0.1);
            if self.serving {
                self.serve();
            }
        }
    }

    /// Every command sent, in order.
    #[must_use]
    pub fn commands(&self) -> Vec<Command> {
        self.world
            .sent
            .iter()
            .filter_map(|(_, a)| match &a.body {
                Body::Command(c) => Some(c.clone()),
                Body::Line(_) => None,
            })
            .collect()
    }

    /// Answer every action out as the server would, changing the inventory.
    pub fn serve(&mut self) {
        for id in self.world.outstanding().to_vec() {
            let Some(cmd) = self
                .world
                .sent
                .iter()
                .find(|(i, _)| *i == id)
                .and_then(|(_, a)| match &a.body {
                    Body::Command(c) => Some(c.clone()),
                    Body::Line(_) => None,
                })
            else {
                continue;
            };
            let r = self.carry_out(&cmd);
            if let Some(r) = r {
                self.world.answer(id, r);
            }
        }
        self.set();
    }

    /// What the server makes of `cmd`; `None` for no answer.
    fn carry_out(&mut self, cmd: &Command) -> Option<Result<(), String>> {
        let inv = &mut self.inv;
        match cmd {
            Command::Use(id) if *id == VENDOR => {
                inv.shop = Some(Shop {
                    vendor: VENDOR,
                    buys: self.buys,
                    wares: self.wares.clone(),
                });
            }
            Command::Use(id) => {
                if self.silent.contains(id) {
                    return None;
                }
                if let Some((_, why)) = self.refuse.iter().find(|(i, _)| i == id) {
                    return Some(Err(why.clone()));
                }
                if let Some((_, line)) = self.kept_shut.iter().find(|(i, _)| i == id) {
                    self.said.push(line.clone());
                    return Some(Ok(()));
                }
                // A carried scroll read is used up.
                if inv.items.get(id).is_some_and(|t| t.learn.is_some()) {
                    take_out(inv, *id);
                }
                // A locked chest stays shut, and an open one is shut by using it again.
                if let Some(c) = inv.containers.iter_mut().find(|c| c.id == *id && !c.locked) {
                    c.open = !(c.open && c.source == Source::Chest);
                    c.distance = 1.0;
                    inv.open = c.open.then_some(c.id);
                }
            }
            Command::Take { item, container }
            | Command::Join {
                item,
                target: container,
            } => {
                if self.silent.contains(item) {
                    return None;
                }
                let no = |i: &u32| i == item || i == container;
                if let Some((_, why)) = self.refuse.iter().find(|(i, _)| no(i)) {
                    return Some(Err(why.clone()));
                }
                let join = matches!(cmd, Command::Join { .. });
                let mut t = take_out(inv, *item)?;
                if join {
                    if let Some(s) = inv.items.get_mut(container) {
                        s.stack += t.stack;
                        inv.burden += t.burden;
                    }
                } else {
                    t.container = *container;
                    put(inv, t);
                }
                inv.ground.retain(|g| g.id != *item);
            }
            Command::JoinSome {
                item,
                target,
                count,
            } => {
                if self.silent.contains(item) {
                    return None;
                }
                // One answered late moves no more than there still is.
                let count = (*count).min(inv.items.get(item)?.stack);
                inv.items.get_mut(target)?.stack += count;
                let left = inv.items.get_mut(item)?;
                left.stack -= count;
                if left.stack == 0 {
                    take_out(inv, *item);
                }
            }
            Command::OpenSalvagePanel => {
                let tool = inv.salvage_tool?;
                if let Some((_, why)) = self.refuse.iter().find(|(i, _)| *i == tool) {
                    return Some(Err(why.clone()));
                }
            }
            Command::Salvage(items) | Command::SalvageInPanel(items) => {
                let mut units = 0;
                for i in items {
                    if take_out(inv, *i).is_some() {
                        units += 10;
                    }
                }
                let id = 0x5000_4000 + u32::try_from(inv.items.len()).unwrap_or(0);
                put(inv, bag(id, 64, 5.0, units));
            }
            // A key on a chest: it unlocks if it fits.
            Command::UseOn { item, target } if inv.containers.iter().any(|c| c.id == *target) => {
                if self.keys_unusable {
                    return Some(Err("You can't use that (0x058D)".into()));
                }
                if !self.fits.contains(&(*item, *target)) {
                    return Some(Err("The key doesn't fit this lock (0x04B2)".into()));
                }
                if let Some(c) = inv.containers.iter_mut().find(|c| c.id == *target) {
                    if c.open {
                        return Some(Err("You can't lock or unlock what is open (0x04B1)".into()));
                    }
                    if c.locked_now {
                        self.said.push(format!("The {} has been unlocked.", c.name));
                    }
                    c.locked = false;
                    c.locked_now = false;
                }
            }
            // An Aetheria Mana Stone shows the sigil, which renames the piece.
            Command::UseOn { item, target }
                if inv
                    .items
                    .get(item)
                    .is_some_and(|t| t.name == "Aetheria Mana Stone") =>
            {
                if self.silent.contains(target) {
                    return None;
                }
                if let Some((_, why)) = self.refuse.iter().find(|(i, _)| i == target) {
                    return Some(Err(why.clone()));
                }
                "Aetheria".clone_into(&mut inv.items.get_mut(target)?.name);
            }
            // A mana stone takes the item's mana, which destroys the item.
            Command::UseOn { item, target }
                if inv
                    .items
                    .get(item)
                    .is_some_and(|t| crate::rynth_loot::is_mana_stone(&t.name)) =>
            {
                if self.silent.contains(target) {
                    return Some(Ok(()));
                }
                let name = inv.items.get(target)?.name.clone();
                if self.full_stones.contains(item) {
                    self.said
                        .push(format!("The {name} is already full of mana."));
                    return Some(Ok(()));
                }
                let mana = inv.items.get(target)?.extra.mana;
                take_out(inv, *target)?;
                inv.items.get_mut(item)?.extra.magic = true;
                self.said.push(format!(
                    "The Mana Stone drains {mana} points of mana from the {name}.
The {name} is destroyed."
                ));
            }
            Command::UseOn { item, target } => {
                let a = take_out(inv, *item)?;
                if let (Some(b), Some(ab)) = (inv.items.get_mut(target), a.bag) {
                    if let Some(bb) = b.bag.as_mut() {
                        bb.units += ab.units;
                        b.name = format!("Salvage ({})", bb.units);
                    }
                }
            }
            Command::Sell(items) => {
                for i in items {
                    if let Some(t) = take_out(inv, *i) {
                        inv.coins += u64::from(t.value) * u64::from(t.stack);
                    }
                }
            }
            Command::Buy(rows) => {
                for (ware, n) in rows {
                    let w = self.wares.iter().find(|w| w.id == *ware)?.clone();
                    inv.coins = inv.coins.saturating_sub(u64::from(w.price) * u64::from(*n));
                    let id = 0x5000_5000 + u32::try_from(inv.items.len()).unwrap_or(0);
                    let mut t = thing(id, &w.name, ME);
                    t.stack = *n;
                    t.max_stack = 100;
                    t.class = w.id & 0xFFFF;
                    put(inv, t);
                }
            }
            // A silent item's appraisal never comes.
            Command::Appraise(id) => {
                if self.silent.contains(id) {
                    return Some(Ok(()));
                }
                if let Some(t) = inv.items.get_mut(id) {
                    t.appraised = true;
                    if let Some((_, mana)) = self.hidden_mana.iter().find(|(i, _)| i == id) {
                        t.extra.mana = *mana;
                    }
                }
                if let Some(c) = inv.containers.iter_mut().find(|c| c.id == *id) {
                    c.described = true;
                }
            }
            Command::AppraiseAll(ids) => {
                for id in ids.iter().filter(|id| !self.silent.contains(id)) {
                    if let Some(t) = inv.items.get_mut(id) {
                        t.appraised = true;
                        if let Some((_, mana)) = self.hidden_mana.iter().find(|(i, _)| i == id) {
                            t.extra.mana = *mana;
                        }
                    }
                }
            }
            Command::CloseContainer(id) => {
                inv.open = inv.open.filter(|o| o != id);
                if let Some(c) = inv.containers.iter_mut().find(|c| c.id == *id) {
                    c.open = false;
                }
            }
            Command::CloseShop => inv.shop = None,
            Command::WalkTo { object, .. } => {
                if let Some(v) = inv.vendors.iter_mut().find(|v| v.id == *object) {
                    v.distance = 2.0;
                    self.world.obs.position = v.place;
                }
            }
            Command::WalkBack(p) => self.world.obs.position = Some(*p),
            // A walk to a place: the character stands there, and a container lying there is near.
            Command::Walk { to, within, .. } => {
                if self.walks_fail {
                    return Some(Err("stuck while moving".into()));
                }
                if self.walks_cut > 0 {
                    self.walks_cut -= 1;
                    return Some(Err(crate::activity::INTERRUPTED.into()));
                }
                self.world.obs.position = Some(*to);
                for c in &mut inv.containers {
                    if c.place == Some(*to) {
                        c.distance = *within;
                    }
                }
            }
            _ => {}
        }
        Some(Ok(()))
    }

    /// The lines shown to the player.
    #[must_use]
    pub fn world_told(&self) -> Vec<String> {
        self.world.told.clone()
    }

    #[must_use]
    pub fn status(&self) -> Status {
        self.engine.status()
    }
}
