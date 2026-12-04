//! A sample of the Shop for tests and pictures: Mira at the Holtburg Lifestone with keys, kits,
//! tapers and a sword priced for sale, and Kaelis, Grib and Borin in sight to buy them. The
//! sample's trade window answers as a server does: opening, adding, a reset that clears both
//! sides, the accepts cleared by any change, and the goods and the money changing hands when both
//! have accepted. Only with `test-support`.

use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use super::ai::ShopAiHandle;
use super::deal::{Offered, TradeSeen};
use super::stock::{Coin, Price, PriceKey, Prices, PYREAL};
use super::{shop_with, ShopDesk, ShopSettings};
use crate::ai::fake::FakeClaude;
use crate::ai::AiSettings;
use crate::buff_others::{People, Person, Post, Tell};
use crate::inventory::Thing;
use crate::sample::{Sample, ME};
use crate::sample_loot::{inventory, put, take_out, thing, ME as PACK};
use crate::{Body, Command, Inventory, Place, Status};

/// The landblock everyone stands in.
pub const CELL: u32 = 0xA9B4_0031;
pub const KAELIS: u32 = 0x5000_3001;
pub const GRIB: u32 = 0x5000_3002;
pub const BORIN: u32 = 0x5000_3003;

pub const KEYS: u32 = 0x6000_0001;
pub const STEEL: u32 = 0x6000_0002;
pub const KITS: u32 = 0x6000_0003;
pub const TAPERS: u32 = 0x6000_0004;
pub const SWORD: u32 = 0x6000_0005;
pub const WORN: u32 = 0x6000_0006;
pub const ATTUNED: u32 = 0x6000_0007;
pub const BONDED: u32 = 0x6000_0008;
pub const COINS: u32 = 0x6000_0009;

/// The classes of the sample's goods.
pub const KEY_CLASS: u32 = 9001;
pub const STEEL_CLASS: u32 = 9002;
pub const KIT_CLASS: u32 = 9003;
pub const TAPER_CLASS: u32 = 9004;
pub const SWORD_CLASS: u32 = 9005;

/// A stack of `n` of `name`, class `class`, in the main pack.
#[must_use]
pub fn stack(id: u32, name: &str, class: u32, n: u32) -> Thing {
    let mut t = thing(id, name, PACK);
    t.class = class;
    t.stack = n;
    t.max_stack = 100;
    t.icon = 0x0600_1000 + (class & 0xFFF);
    t
}

/// The sample's pack: 14 Sturdy Iron Keys, 6 Steel Keys, 3 Peerless Healing Kits, 9 Packs of
/// Prismatic Tapers, a Gold Sword; a worn sword, an attuned and a bonded item; and coins.
#[must_use]
pub fn pack() -> Inventory {
    let mut inv = inventory(40);
    put(&mut inv, stack(KEYS, "Sturdy Iron Key", KEY_CLASS, 14));
    put(&mut inv, stack(STEEL, "Steel Key", STEEL_CLASS, 6));
    put(&mut inv, stack(KITS, "Peerless Healing Kit", KIT_CLASS, 3));
    put(
        &mut inv,
        stack(TAPERS, "Pack of Prismatic Tapers", TAPER_CLASS, 9),
    );
    let mut sword = thing(SWORD, "Gold Sword", PACK);
    sword.class = SWORD_CLASS;
    sword.icon = 0x0600_2000;
    put(&mut inv, sword);
    let mut worn = thing(WORN, "Silver Sword", PACK);
    worn.worn = true;
    put(&mut inv, worn);
    let mut attuned = thing(ATTUNED, "Shadow Ring", PACK);
    attuned.attuned = true;
    put(&mut inv, attuned);
    let mut bonded = thing(BONDED, "Bound Amulet", PACK);
    bonded.bonded = true;
    put(&mut inv, bonded);
    put(&mut inv, stack(COINS, "Pyreal", PYREAL, 5000));
    inv
}

/// The owner's prices: the keys 120 and 400 pyreals, the kits 1,500, the tapers 250, and the
/// sword 2,000 in trade notes.
#[must_use]
pub fn prices() -> Prices {
    let kind = |class: u32, name: &str| PriceKey::Kind {
        class,
        name: name.to_owned(),
    };
    let p = |amount: u64| Price {
        amount,
        coin: Coin::Pyreals,
    };
    let mut rows = std::collections::BTreeMap::new();
    rows.insert(kind(KEY_CLASS, "Sturdy Iron Key"), p(120));
    rows.insert(kind(STEEL_CLASS, "Steel Key"), p(400));
    rows.insert(kind(KIT_CLASS, "Peerless Healing Kit"), p(1500));
    rows.insert(kind(TAPER_CLASS, "Pack of Prismatic Tapers"), p(250));
    rows.insert(
        PriceKey::One(SWORD),
        Price {
            amount: 2000,
            coin: Coin::TradeNotes,
        },
    );
    Prices {
        rows,
        unpriced: std::collections::BTreeSet::new(),
    }
}

/// The sample's settings: its prices, otherwise the defaults.
#[must_use]
pub fn settings() -> ShopSettings {
    ShopSettings {
        prices: prices(),
        ..ShopSettings::default()
    }
}

/// A player `metres` east of the post.
#[must_use]
pub fn person(name: &str, id: u32, metres: f32) -> Person {
    Person {
        name: name.to_owned(),
        id,
        place: Some(Place {
            cell: CELL,
            x: 96.0 + metres,
            y: 96.0,
            z: 0.0,
        }),
        level: Some(60),
        player_killer: Some(false),
        buffs: None,
        wielded: Vec::new(),
    }
}

/// Coins: `n` pyreals as one stack, by the real class.
#[must_use]
pub fn pyreals(id: u32, n: u32) -> Offered {
    Offered {
        id,
        class: PYREAL,
        name: "Pyreal".into(),
        stack: n,
    }
}

/// A trade note of the class `class`.
#[must_use]
pub fn note(id: u32, class: u32, n: u32) -> Offered {
    Offered {
        id,
        class,
        name: "Trade Note".into(),
        stack: n,
    }
}

/// The engine with the Shop on, Mira at the post, Kaelis 10 metres off, Grib 12, Borin 20.
#[derive(Debug)]
pub struct ShopSample {
    pub sample: Sample,
    pub people: People,
    pub inv: Inventory,
    pub trade: TradeSeen,
    /// The next id a split or a buyer's item gets.
    next_id: u32,
    /// A trade open asked of a buyer this far off or farther fails, as the server's walk does.
    pub open_reach: f32,
    /// Trade actions the server refuses, by name, with its answer.
    pub refuse: Vec<(&'static str, String)>,
    /// The Shop's AI answers, as the client keeps them.
    pub ai: ShopAiHandle,
    /// Claude as the test scripts it.
    pub claude: FakeClaude,
    /// The Claude requests answered so far.
    answered_out: usize,
}

impl ShopSample {
    /// The Shop on with `settings`.
    #[must_use]
    pub fn new(settings: ShopSettings) -> Self {
        Self::new_with_ai(settings, AiSettings::default())
    }

    /// The Shop on with `settings` and its AI answers on `ai`'s limits (the switch off and no key
    /// until a test gives them).
    #[must_use]
    pub fn new_with_ai(settings: ShopSettings, ai: AiSettings) -> Self {
        let mut sample = Sample::new(&[], 400);
        let _ = sample
            .engine
            .set_feature(&mut sample.world, BotFeature::SelfBuff, false);
        sample.character.name = "Mira".into();
        sample.character.id = ME;
        let clock: Arc<dyn crate::Clock> = sample.clock.clone();
        let (acts, ai) = shop_with::<Command>(settings, ai, clock);
        for a in acts {
            sample.engine.add(a);
        }
        sample.world.obs.position = Some(Place {
            cell: CELL,
            x: 96.0,
            y: 96.0,
            z: 0.0,
        });
        let mut s = Self {
            sample,
            people: People {
                players: vec![
                    person("Kaelis", KAELIS, 10.0),
                    person("Grib", GRIB, 12.0),
                    person("Borin", BORIN, 20.0),
                ],
                friends: Vec::new(),
            },
            inv: pack(),
            trade: TradeSeen::default(),
            next_id: 0x7000_0001,
            open_reach: 6.0,
            refuse: Vec::new(),
            ai,
            claude: FakeClaude::default(),
            answered_out: 0,
        };
        s.set();
        let _ = s
            .sample
            .engine
            .set_feature(&mut s.sample.world, BotFeature::Shop, true);
        let _ = s.sample.engine.set_option(
            BotFeature::Shop,
            "post",
            &Post {
                place: Place {
                    cell: CELL,
                    x: 96.0,
                    y: 96.0,
                    z: 0.0,
                },
                label: Some("the Holtburg Lifestone".into()),
            }
            .write(),
        );
        s.after(0.1);
        s
    }

    /// The world as it stands, to the engine.
    pub fn set(&mut self) {
        self.sample.set();
        self.sample.world.obs.people = Some(Arc::new(self.people.clone()));
        self.sample.world.obs.inventory = Some(Arc::new(self.inv.clone()));
        self.sample.world.obs.trade = Some(Arc::new(self.trade.clone()));
    }

    /// `from` tells the character `text`, heard at the next tick.
    pub fn tell(&mut self, from: &str, text: &str) {
        let id = self
            .people
            .players
            .iter()
            .find(|p| p.name == from)
            .map(|p| p.id);
        self.sample.world.obs.tells.push(Tell {
            from: from.to_owned(),
            id,
            text: text.to_owned(),
        });
    }

    /// Move `name` to `metres` east of the post; off out of sight with `None`.
    pub fn stand(&mut self, name: &str, metres: Option<f32>) {
        let id = match name {
            "Kaelis" => KAELIS,
            "Grib" => GRIB,
            _ => BORIN,
        };
        self.people.players.retain(|p| p.name != name);
        if let Some(m) = metres {
            self.people.players.push(person(name, id, m));
            self.people.players.sort_by_key(|p| p.id);
        }
    }

    /// Move the clock on `secs` and tick; Claude answers what was asked of it.
    pub fn after(&mut self, secs: f64) {
        self.set();
        let fresh: Vec<_> = self.sample.world.claude_out[self.answered_out..].to_vec();
        self.answered_out = self.sample.world.claude_out.len();
        for out in &fresh {
            if let Some(d) = self.claude.answer(out) {
                self.sample.world.obs.claude.push(d);
            }
        }
        self.sample.after(secs);
    }

    /// AI answers on, with a key kept.
    pub fn ai_on(&mut self) {
        self.ai.set_key(crate::ai::KeyState::Kept);
        let r = self
            .sample
            .engine
            .set_feature(&mut self.sample.world, BotFeature::ShopAi, true);
        assert_eq!(r, Ok(()), "AI answers turn on");
        self.after(0.1);
    }

    /// Every request body sent to Claude, in order.
    #[must_use]
    pub fn bodies(&self) -> Vec<serde_json::Value> {
        self.sample
            .world
            .claude_out
            .iter()
            .map(|o| serde_json::from_str(&o.body).unwrap_or_default())
            .collect()
    }

    /// Every action out answered as a server would.
    pub fn serve(&mut self) {
        for id in self.sample.world.outstanding().to_vec() {
            let body = self
                .sample
                .world
                .sent
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, a)| a.body.clone());
            let mut answer = Ok(());
            if let Some(Body::Command(c)) = body {
                answer = self.carry_out(&c);
            }
            self.sample.world.answer(id, answer);
        }
        self.set();
    }

    fn refused(&self, name: &str) -> Option<String> {
        self.refuse
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, w)| w.clone())
    }

    fn distance_of(&self, id: u32) -> Option<f32> {
        let p = self.people.players.iter().find(|p| p.id == id)?;
        let here = self.sample.world.obs.position?;
        let at = p.place?;
        Some(crate::follow::distance(&here, &at))
    }

    fn offered(&self, id: u32) -> Option<Offered> {
        self.inv.items.get(&id).map(|t| Offered {
            id,
            class: t.class,
            name: t.name.clone(),
            stack: t.stack,
        })
    }

    fn changed(&mut self) {
        self.trade.accepted = false;
        self.trade.partner_accepted = false;
    }

    fn carry_out(&mut self, c: &Command) -> Result<(), String> {
        match c {
            Command::MoveTo { place, .. } | Command::WalkBack(place) => {
                self.sample.world.obs.position = Some(*place);
            }
            Command::Split { item, count } => {
                if let Some(why) = self.refused("split") {
                    return Err(why);
                }
                let t = self.inv.items.get_mut(item).ok_or("no such item")?;
                if t.stack <= *count {
                    return Err("the stack is too small".into());
                }
                t.stack -= count;
                let mut new = t.clone();
                new.id = self.next_id;
                new.stack = *count;
                self.next_id += 1;
                put(&mut self.inv, new);
            }
            Command::TradeOpen(id) => {
                if let Some(why) = self.refused("open") {
                    return Err(why);
                }
                let d = self.distance_of(*id).ok_or("they are not in sight")?;
                if d > self.open_reach {
                    return Err("too far away to trade".into());
                }
                let name = self
                    .people
                    .players
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                self.trade.open = true;
                self.trade.partner = Some(*id);
                self.trade.partner_name = name;
                self.trade.mine.clear();
                self.trade.theirs.clear();
                self.changed();
            }
            Command::TradeAdd(item) => {
                if let Some(why) = self.refused("add") {
                    return Err(why);
                }
                let o = self.offered(*item).ok_or("not carried")?;
                if !self.trade.mine.iter().any(|m| m.id == o.id) {
                    self.trade.mine.push(o);
                }
                self.changed();
            }
            Command::TradeReset => {
                self.trade.mine.clear();
                self.trade.theirs.clear();
                self.changed();
            }
            Command::TradeAccept => {
                if let Some(why) = self.refused("accept") {
                    return Err(why);
                }
                self.trade.accepted = true;
                if self.trade.partner_accepted {
                    self.complete();
                }
            }
            Command::TradeClose => {
                self.trade.open = false;
                self.trade.partner = None;
                self.trade.partner_name.clear();
                self.trade.mine.clear();
                self.trade.theirs.clear();
                self.changed();
            }
            _ => {}
        }
        Ok(())
    }

    /// Both accepted: the goods go, the money comes, both sides clear and the window stays.
    fn complete(&mut self) {
        for o in std::mem::take(&mut self.trade.mine) {
            take_out(&mut self.inv, o.id);
        }
        for o in std::mem::take(&mut self.trade.theirs) {
            let mut t = stack(o.id, &o.name, o.class, o.stack);
            t.max_stack = 100_000;
            if let Some(c) = self
                .inv
                .items
                .values_mut()
                .find(|c| c.class == o.class && o.class == PYREAL)
            {
                c.stack += o.stack;
            } else {
                put(&mut self.inv, t);
            }
        }
        self.trade.completed += 1;
        self.changed();
    }

    /// The buyer puts `items` in, as the server shows the shop.
    pub fn offer(&mut self, items: &[Offered]) {
        for o in items {
            if !self.trade.theirs.iter().any(|t| t.id == o.id) {
                self.trade.theirs.push(o.clone());
            }
        }
        self.changed();
    }

    /// The buyer's side becomes `items` (something taken out or swapped).
    pub fn replace_offer(&mut self, items: &[Offered]) {
        self.trade.theirs = items.to_vec();
        self.changed();
    }

    /// The buyer accepts; with the shop's accept in, the trade completes.
    pub fn buyer_accepts(&mut self) {
        if !self.trade.open {
            return;
        }
        self.trade.partner_accepted = true;
        if self.trade.accepted {
            self.complete();
        }
    }

    /// The buyer closes the window.
    pub fn buyer_closes(&mut self) {
        self.trade.open = false;
        self.trade.partner = None;
        self.trade.mine.clear();
        self.trade.theirs.clear();
        self.changed();
    }

    /// A fresh id for a buyer's item.
    pub fn fresh(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// Tick and answer every action, `n` times, `secs` apart.
    pub fn run(&mut self, n: usize, secs: f64) {
        for _ in 0..n {
            self.after(secs);
            self.serve();
        }
    }

    /// Every tell sent, as `(to, text)`.
    #[must_use]
    pub fn tells(&self) -> Vec<(String, String)> {
        self.sample
            .world
            .sent
            .iter()
            .filter_map(|(_, a)| match &a.body {
                Body::Line(l) => {
                    let rest = l.strip_prefix("/t ")?;
                    let (to, text) = rest.split_once(", ")?;
                    Some((to.to_owned(), text.to_owned()))
                }
                Body::Command(_) => None,
            })
            .collect()
    }

    /// The tells sent to `name`.
    #[must_use]
    pub fn told(&self, name: &str) -> Vec<String> {
        self.tells()
            .into_iter()
            .filter(|(to, _)| to == name)
            .map(|(_, t)| t)
            .collect()
    }

    /// The trade commands sent, in order.
    #[must_use]
    pub fn trade_commands(&self) -> Vec<Command> {
        self.sample
            .world
            .sent
            .iter()
            .filter_map(|(_, a)| match &a.body {
                Body::Command(
                    c @ (Command::Split { .. }
                    | Command::TradeOpen(_)
                    | Command::TradeAdd(_)
                    | Command::TradeAccept
                    | Command::TradeReset
                    | Command::TradeClose),
                ) => Some(c.clone()),
                _ => None,
            })
            .collect()
    }

    /// How many times the shop accepted.
    #[must_use]
    pub fn accepts(&self) -> usize {
        self.trade_commands()
            .iter()
            .filter(|c| **c == Command::TradeAccept)
            .count()
    }

    #[must_use]
    pub fn status(&self) -> Status {
        self.sample.status()
    }

    /// The tab as the window shows it.
    #[must_use]
    pub fn desk(&self) -> ShopDesk {
        match self
            .status()
            .feature(BotFeature::Shop)
            .and_then(|f| f.report.page.clone())
        {
            Some(crate::Page::Shop(d)) => *d,
            _ => ShopDesk::default(),
        }
    }

    /// The owner's click on Accept or Decline.
    pub fn click(&mut self, what: &str) -> Result<(), String> {
        self.sample
            .engine
            .set_option(BotFeature::Shop, "sale", what)
    }

    /// Run until nothing is in flight, at most `secs` of clock, half a second a step.
    pub fn settle(&mut self, secs: f64) {
        let steps = (secs / 0.5).ceil();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = steps.max(1.0) as usize;
        self.run(steps, 0.5);
    }

    /// The clock's time.
    #[must_use]
    pub fn now(&self) -> Duration {
        crate::Clock::now(&*self.sample.clock)
    }
}
