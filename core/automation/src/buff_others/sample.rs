//! A sample of Buff Others for tests and pictures: Aldric at the Holtburg Lifestone with three
//! profiles of spells cast on another, and Alba, Kaelis and Borin in sight to ask for them. Only
//! with `test-support`.

use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use super::{buff_others_with, AiHandle, BuffOthersSettings, People, Person, Tell};
use crate::ai::fake::FakeClaude;
use crate::ai::{AiSettings, Delivery};
use crate::buff::Profile;
use crate::inventory::{Shop, Ware};
use crate::sample::{caster, catalogue, family, Sample, ME};
use crate::sample_loot::{inventory, thing, vendor, ME as ME_PACK, VENDOR};
use crate::{Aim, Body, Catalogue, Command, Inventory, Place, School, Status};

/// The landblock everyone stands in.
pub const CELL: u32 = 0xA9B4_0031;
pub const ALBA: u32 = 0x5000_2001;
pub const KAELIS: u32 = 0x5000_2002;
pub const BORIN: u32 = 0x5000_2003;

/// The sample era with more buffs cast on another: Endurance, Coordination, Quickness, Focus,
/// Willpower and Armor Other beside Strength Other.
#[must_use]
pub fn other_catalogue() -> Catalogue {
    let base = catalogue(1800);
    let mut spells: Vec<crate::Spell> = base.spells.values().cloned().collect();
    let (c, l) = (School::Creature, School::Life);
    family(&mut spells, 201, "Endurance Other", 2, c, Aim::Other, 1800);
    family(
        &mut spells,
        211,
        "Coordination Other",
        3,
        c,
        Aim::Other,
        1800,
    );
    family(&mut spells, 221, "Quickness Other", 4, c, Aim::Other, 1800);
    family(&mut spells, 231, "Focus Other", 9, c, Aim::Other, 1800);
    family(&mut spells, 241, "Willpower Other", 11, c, Aim::Other, 1800);
    family(&mut spells, 251, "Armor Other", 115, l, Aim::Other, 1800);
    Catalogue::new(spells, base.components.clone()).with_burn(base.burn.clone())
}

/// The sample's profiles: Buffs (four), Melee (three) and Mage (three).
#[must_use]
pub fn profiles() -> Vec<Profile> {
    let p = |name: &str, f: &[&str]| Profile {
        name: name.to_owned(),
        families: f.iter().map(|x| (*x).to_owned()).collect(),
    };
    vec![
        p(
            "Buffs",
            &[
                "Strength Other",
                "Endurance Other",
                "Coordination Other",
                "Quickness Other",
            ],
        ),
        p(
            "Melee",
            &["Strength Other", "Endurance Other", "Armor Other"],
        ),
        p("Mage", &["Focus Other", "Willpower Other", "Armor Other"]),
    ]
}

/// The sample's settings: its profiles, no buffs of its own, otherwise the defaults.
#[must_use]
pub fn settings() -> BuffOthersSettings {
    BuffOthersSettings {
        profiles: profiles(),
        own_buffs: false,
        bundles: Vec::new(),
        ..BuffOthersSettings::default()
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
        level: Some(80),
        player_killer: Some(false),
        buffs: None,
        wielded: Vec::new(),
    }
}

/// The components the sample's vendor sells, by ware id: a Platinum Scarab, a Hyssop and a Red
/// Taper.
#[must_use]
pub fn component_wares() -> Vec<Ware> {
    vec![
        Ware {
            id: 0x7000_0007,
            name: "Platinum Scarab".into(),
            price: 10,
        },
        Ware {
            id: 0x7000_0014,
            name: "Hyssop".into(),
            price: 1,
        },
        Ware {
            id: 0x7000_003F,
            name: "Red Taper".into(),
            price: 1,
        },
    ]
}

/// The engine with Buff Others on, Aldric at the post, Alba, Kaelis and Borin a few metres off.
#[derive(Debug)]
pub struct BuffOthersSample {
    pub sample: Sample,
    pub people: People,
    /// The pack and the vendors in sight, for restocking; none until a test gives one.
    pub inv: Option<Inventory>,
    /// Casts the server refuses, by spell id, with its answer.
    pub refuse: Vec<(u32, String)>,
    /// Players whose tells the client won't send, with why.
    pub refuse_tells: Vec<(String, String)>,
    /// What the client keeps of its AI answers.
    pub ai: AiHandle,
    /// Claude as the tests script it; it answers each request handed to the world.
    pub claude: FakeClaude,
    /// The Claude requests answered so far.
    answered_out: usize,
}

impl BuffOthersSample {
    /// Buff Others on with `settings`.
    #[must_use]
    pub fn new(settings: BuffOthersSettings) -> Self {
        Self::new_with(settings, |_| {})
    }

    /// Buff Others on with `settings`, the character changed by `f` before it is first read.
    #[must_use]
    pub fn new_with(settings: BuffOthersSettings, f: impl FnOnce(&mut crate::Character)) -> Self {
        Self::new_with_ai(settings, AiSettings::default(), f)
    }

    /// Buff Others on with `settings` and its AI answers on `ai`'s limits (the switch off and no
    /// key until a test gives them).
    #[must_use]
    pub fn new_with_ai(
        settings: BuffOthersSettings,
        ai: AiSettings,
        f: impl FnOnce(&mut crate::Character),
    ) -> Self {
        let mut sample = Sample::new(&[], 400);
        let _ = sample
            .engine
            .set_feature(&mut sample.world, BotFeature::SelfBuff, false);
        let mut c = caster(other_catalogue(), 400);
        c.name = "Aldric".into();
        c.id = ME;
        f(&mut c);
        sample.character = c;
        let clock: Arc<dyn crate::Clock> = sample.clock.clone();
        let (acts, handle) = buff_others_with::<Command>(settings, ai, clock);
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
            inv: None,
            refuse: Vec::new(),
            refuse_tells: Vec::new(),
            ai: handle,
            claude: FakeClaude::default(),
            answered_out: 0,
            sample,
            people: People {
                players: vec![
                    person("Alba", ALBA, 4.0),
                    person("Kaelis", KAELIS, 6.0),
                    person("Borin", BORIN, 8.0),
                ],
                friends: Vec::new(),
            },
        };
        s.set();
        let _ = s
            .sample
            .engine
            .set_feature(&mut s.sample.world, BotFeature::BuffBot, true);
        s.after(0.1);
        s
    }

    /// The people as they stand, to the world.
    pub fn set(&mut self) {
        self.sample.set();
        self.sample.world.obs.people = Some(Arc::new(self.people.clone()));
        // The components carried are in the pack too, as the client lists them.
        if let Some(inv) = self.inv.as_mut() {
            let names = self.sample.character.book.catalogue.components.clone();
            inv.items.retain(|id, _| id & 0xFF00_0000 != 0x5100_0000);
            for (comp, n) in &self.sample.character.components {
                let id = 0x5100_0000 + comp;
                let name = names.get(comp).cloned().unwrap_or_default();
                let mut t = thing(id, &name, ME_PACK);
                t.stack = *n;
                inv.items.insert(id, t);
            }
        }
        self.sample.world.obs.inventory = self.inv.clone().map(Arc::new);
    }

    /// A pack with room and the component vendor 30 metres off, named `name`.
    pub fn with_vendor(&mut self, name: &str) {
        let mut inv = inventory(20);
        let mut v = vendor(30.0);
        v.name = name.to_owned();
        v.place = Some(Place {
            cell: CELL,
            x: 126.0,
            y: 96.0,
            z: 0.0,
        });
        inv.vendors.push(v);
        self.inv = Some(inv);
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

    /// Move the clock on `secs` and tick; Claude's answers to requests the last tick handed out
    /// come back in this one.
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
            .set_feature(&mut self.sample.world, BotFeature::BuffBotAi, true);
        assert_eq!(r, Ok(()), "AI answers turn on");
        self.after(0.1);
    }

    /// An answer for a request held back by the fake ([`FakeClaude::hold`]).
    pub fn deliver(&mut self, d: Delivery) {
        self.sample.world.obs.claude.push(d);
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

    /// Every action out answered as a server would: a chat line goes, a cast lands, a walk
    /// arrives, a vendor shows its wares and sells.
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
            match body {
                Some(Body::Command(c)) => answer = self.carry_out(&c),
                Some(Body::Line(l)) => {
                    if let Some((_, why)) = self
                        .refuse_tells
                        .iter()
                        .find(|(n, _)| l.starts_with(&format!("/t {n}, ")))
                    {
                        answer = Err(why.clone());
                    }
                }
                None => {}
            }
            self.sample.world.answer(id, answer);
        }
        self.set();
    }

    fn carry_out(&mut self, c: &Command) -> Result<(), String> {
        let here = |p: Place| Some(p);
        match c {
            Command::Cast { spell, .. } => {
                if let Some((_, why)) = self.refuse.iter().find(|(s, _)| s == spell) {
                    return Err(why.clone());
                }
            }
            Command::MoveTo { place, .. } | Command::WalkBack(place) => {
                self.sample.world.obs.position = here(*place);
            }
            Command::WalkTo { object, .. } => {
                if let Some(inv) = self.inv.as_mut() {
                    if let Some(v) = inv.vendors.iter_mut().find(|v| v.id == *object) {
                        v.distance = 2.0;
                        self.sample.world.obs.position = v.place;
                    }
                }
            }
            Command::Use(id) if *id == VENDOR => {
                if let Some(inv) = self.inv.as_mut() {
                    inv.shop = Some(Shop {
                        vendor: VENDOR,
                        buys: u32::MAX,
                        wares: component_wares(),
                    });
                }
            }
            Command::Buy(rows) => {
                let names = self.sample.character.book.catalogue.components.clone();
                for (ware, n) in rows {
                    let Some(w) = component_wares().into_iter().find(|w| w.id == *ware) else {
                        continue;
                    };
                    if let Some((comp, _)) = names.iter().find(|(_, name)| **name == w.name) {
                        *self.sample.character.components.entry(*comp).or_insert(0) += n;
                    }
                }
            }
            Command::CloseShop => {
                if let Some(inv) = self.inv.as_mut() {
                    inv.shop = None;
                }
            }
            _ => {}
        }
        Ok(())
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

    /// The log's lines so far.
    #[must_use]
    pub fn log_lines(&self) -> Vec<String> {
        self.sample
            .engine
            .log()
            .lines()
            .map(|l| l.text.clone())
            .collect()
    }

    /// The casts sent, as `(spell, target)`.
    #[must_use]
    pub fn casts(&self) -> Vec<(u32, Option<u32>)> {
        self.sample
            .world
            .sent
            .iter()
            .filter_map(|(_, a)| match &a.body {
                Body::Command(Command::Cast { spell, target }) => Some((*spell, *target)),
                _ => None,
            })
            .collect()
    }

    /// The casts sent at `target`.
    #[must_use]
    pub fn casts_on(&self, target: u32) -> usize {
        self.casts()
            .iter()
            .filter(|(_, t)| *t == Some(target))
            .count()
    }

    #[must_use]
    pub fn status(&self) -> Status {
        self.sample.status()
    }

    /// The page as the window shows it.
    #[must_use]
    pub fn desk(&self) -> super::Desk {
        match self
            .status()
            .feature(BotFeature::BuffBot)
            .and_then(|f| f.report.page.clone())
        {
            Some(crate::Page::BuffOthers(d)) => *d,
            _ => super::Desk::default(),
        }
    }

    /// Run until nothing is in flight and nothing more is wanted, at most `secs` of clock.
    pub fn settle(&mut self, secs: f64) {
        let steps = (secs / 0.5).ceil();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = steps.max(1.0) as usize;
        for _ in 0..steps {
            self.after(0.5);
            self.serve();
        }
    }

    /// The clock's time.
    #[must_use]
    pub fn now(&self) -> Duration {
        crate::Clock::now(&*self.sample.clock)
    }
}
