//! A scripted hunt for tests and pictures: Auto-Combat, Auto-Buff and Keep Hunting While I Am Away
//! over a field whose monsters come back, a character who can die, come back to life at its
//! lifestone with vitae, and leave a corpse, and journeys that take their time.

use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::combat::{DamageType, Side};
use pyreal_plugin_api::{BotFeature, CombatEvent};

use crate::away::{keep_hunting, AwayHandle, AwaySettings};
use crate::buff::{AutoBuff, BuffSettings, Profile};
use crate::character::{Effect, Stance};
use crate::combat::{CombatSettings, Monster};
use crate::command::Command;
use crate::inventory::{Container, Inventory, Pack, Source};
use crate::sample::{caster, catalogue, ME};
use crate::sample_combat::{monster, Fight, HERE};
use crate::world::{Journey, Place};
use crate::{ActionId, Body, Clock};

/// Where the character comes back to life: another landblock.
pub const LIFESTONE: Place = Place {
    cell: 0xA8B2_0021,
    x: 84.0,
    y: 7.0,
    z: 94.0,
};

/// The items the character's corpse holds, by id.
pub const CORPSE_ITEMS: [u32; 3] = [0x7000_0001, 0x7000_0002, 0x7000_0003];
/// The corpse's id.
pub const CORPSE_ID: u32 = 0x7000_1000;

/// How a journey goes: what it uses and how long it takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Way {
    pub journey: Journey,
}

/// The hunt.
#[derive(Debug)]
pub struct Hunt {
    pub fight: Fight,
    pub away: AwayHandle,
    /// Since when the character has lain dead.
    pub dead_since: Option<Duration>,
    pub respawn_after: Duration,
    /// The corpse: where it lies, what it holds, whether it is open.
    pub corpse: Option<(Place, Vec<u32>, bool)>,
    /// What every journey uses.
    pub way: Journey,
    /// Journeys under way: the action, where to, and when they arrive.
    pub journeys: Vec<(ActionId, Place, Duration)>,
    /// Experience a kill gives.
    pub per_kill: u64,
    /// How many monsters stand about at once.
    pub crowd: usize,
    next_monster: u32,
    /// The monsters of the hunt, kept while the character is elsewhere.
    stash: Vec<Monster>,
    /// The journeys' answers are refused with this, if set.
    pub refuse_journeys: Option<String>,
}

impl Hunt {
    /// Auto-Combat, Auto-Buff (Strength, Focus and Armor) and Keep Hunting with `away`, over three
    /// drudges that come back as they die.
    #[must_use]
    pub fn new(away: AwaySettings) -> Self {
        let mut fight = Fight::new(
            CombatSettings::default(),
            vec![
                monster(0x8000_0001, "Drudge Skulker", 6.0),
                monster(0x8000_0002, "Drudge Skulker", 9.0),
                monster(0x8000_0003, "Drudge Slinker", 12.0),
            ],
        );
        fight.engine.add(Box::new(AutoBuff::new(BuffSettings {
            profiles: vec![Profile {
                name: "Hunt".into(),
                families: vec![
                    "Strength Self".into(),
                    "Focus Self".into(),
                    "Armor Self".into(),
                ],
            }],
            profile: "Hunt".into(),
            ..BuffSettings::default()
        })));
        let (acts, handle) = keep_hunting::<Command>(away);
        for a in acts {
            fight.engine.add(a);
        }
        let mut c = caster(catalogue(1800), 400);
        c.name = "Ethangar".into();
        c.id = ME;
        c.skills.extend(crate::sample_combat::fighter().skills);
        c.health = (300, 300);
        c.stamina = (300, 300);
        c.mana = (300, 300);
        c.stance = Stance::Peace;
        c.caster = None;
        c.pack_casters = vec![crate::sample_combat::WAND];
        fight.character = c;
        let mut h = Self {
            fight,
            away: handle,
            dead_since: None,
            respawn_after: Duration::from_secs(8),
            corpse: None,
            way: Journey {
                portals: 0,
                recalls: 1,
                walked: 60.0,
                seconds: 40.0,
            },
            journeys: Vec::new(),
            per_kill: 1_500,
            crowd: 3,
            next_monster: 0x8000_0010,
            stash: Vec::new(),
            refuse_journeys: None,
        };
        h.set();
        h
    }

    /// Turn `f` on or off.
    ///
    /// # Errors
    /// The world does not allow it.
    pub fn switch(&mut self, f: BotFeature, on: bool) -> Result<(), String> {
        self.set();
        self.fight.engine.set_feature(&mut self.fight.world, f, on)
    }

    /// The hunt's state to the world.
    pub fn set(&mut self) {
        self.fight.set();
        let here = self.fight.world.obs.position;
        let mut inv = Inventory {
            packs: vec![Pack {
                id: ME,
                slots: 102,
                used: 20,
            }],
            ready: true,
            ..Inventory::default()
        };
        if let (Some((at, items, open)), Some(here)) = (&self.corpse, here) {
            let d = if at.cell == here.cell {
                ((at.x - here.x).powi(2) + (at.y - here.y).powi(2)).sqrt()
            } else {
                f32::MAX
            };
            if d < 60.0 {
                inv.containers.push(Container {
                    id: CORPSE_ID,
                    name: "Corpse of Ethangar".into(),
                    source: Source::Mine,
                    distance: d,
                    open: *open,
                    items: items.clone(),
                    described: true,
                    killer: None,
                    rare: false,
                    locked: false,
                    place: None,
                    use_radius: None,
                    resist: None,
                    pick_percent: None,
                });
            }
        }
        self.fight.world.obs.inventory = Some(Arc::new(inv));
    }

    /// The character dies to `by` where it stands: its buffs go, a corpse holding its items lies
    /// there, and it comes back to life at the lifestone a few seconds later.
    pub fn die(&mut self, by: &str) {
        let now = self.fight.clock.now();
        self.fight.world.obs.combat.push(CombatEvent::Damage {
            side: Side::Taken,
            other: None,
            name: by.into(),
            amount: 300,
            damage_type: DamageType::Slash,
            critical: false,
            share: None,
            location: None,
            spell: None,
        });
        let c = &mut self.fight.character;
        c.health.0 = 0;
        c.effects.retain(|e| e.left.is_none());
        self.fight.world.obs.deaths += 1;
        let at = self.fight.world.obs.position.unwrap_or(HERE);
        self.corpse = Some((
            Place {
                x: at.x + 4.0,
                ..at
            },
            CORPSE_ITEMS.to_vec(),
            false,
        ));
        self.dead_since = Some(now);
    }

    /// Move the clock on `secs` and tick: kills give experience, the dead come back to life, and
    /// journeys arrive.
    pub fn after(&mut self, secs: f64) {
        self.fight.clock.advance(Duration::from_secs_f64(secs));
        let now = self.fight.clock.now();
        if self
            .dead_since
            .is_some_and(|t| now.saturating_sub(t) >= self.respawn_after)
        {
            self.dead_since = None;
            let c = &mut self.fight.character;
            c.health.0 = c.health.1;
            self.fight.world.obs.vitae += 5;
            self.fight.world.obs.position = Some(LIFESTONE);
        }
        // Vitals come back as they do standing about, while alive.
        let c = &mut self.fight.character;
        if c.health.0 > 0 {
            let tenths = Duration::from_secs_f64(secs).as_millis() / 100;
            let regen = u32::try_from(tenths).unwrap_or(u32::MAX);
            for v in [&mut c.mana, &mut c.stamina] {
                v.0 = (v.0 + regen).min(v.1);
            }
        }
        let due: Vec<(ActionId, Place)> = self
            .journeys
            .iter()
            .filter(|(_, _, t)| now >= *t)
            .map(|(id, p, _)| (*id, *p))
            .collect();
        self.journeys.retain(|(_, _, t)| now < *t);
        for (id, to) in due {
            self.fight.world.obs.position = Some(to);
            self.fight.world.obs.journeys.push(self.way);
            self.fight.world.answer(id, Ok(()));
        }
        self.place_monsters();
        self.set();
        let kills = self
            .fight
            .world
            .obs
            .combat
            .iter()
            .filter(|e| matches!(e, CombatEvent::Kill { own: true, .. }))
            .count() as u64;
        self.fight.world.obs.experience += kills * self.per_kill;
        self.fight.engine.tick(&mut self.fight.world);
        self.fight.world.obs.combat.clear();
    }

    /// Tick and answer, `ticks` times a tenth of a second apart.
    pub fn run(&mut self, ticks: usize) {
        for _ in 0..ticks {
            self.after(0.1);
            self.serve();
        }
    }

    /// Run for `secs` seconds of the clock.
    pub fn run_for(&mut self, secs: f64) {
        let tenths = (Duration::from_secs_f64(secs).as_millis() + 50) / 100;
        self.run(usize::try_from(tenths).unwrap_or(usize::MAX));
    }

    /// The monsters stand about the hunt while the character is there, and more come as they die.
    fn place_monsters(&mut self) {
        let here = self.fight.world.obs.position.unwrap_or(HERE);
        let at_hunt = !here.moved_from(&HERE, 50.0);
        if !at_hunt {
            if !self.fight.field.monsters.is_empty() {
                self.stash = std::mem::take(&mut self.fight.field.monsters);
            }
            return;
        }
        if self.fight.field.monsters.is_empty() && !self.stash.is_empty() {
            self.fight.field.monsters = std::mem::take(&mut self.stash);
        }
        self.fight.bury();
        for m in &mut self.fight.field.monsters {
            if let Some(p) = m.place {
                m.distance = ((p.x - here.x).powi(2) + (p.y - here.y).powi(2)).sqrt();
            }
        }
        while self.fight.field.monsters.len() < self.crowd {
            self.next_monster += 1;
            let id = self.next_monster;
            #[allow(clippy::cast_precision_loss)]
            let metres = 6.0 + (id % 5) as f32 * 2.0;
            let mut m = monster(id, "Drudge Skulker", metres);
            m.place = Some(Place {
                x: here.x + metres,
                ..here
            });
            self.fight.field.monsters.push(m);
            self.fight.tough(id, 100);
        }
    }

    /// Every action out answered as the server would: buffs land and burn their components,
    /// journeys take their time, the corpse opens and gives its items back, the rest as the fight
    /// answers them.
    pub fn serve(&mut self) {
        let now = self.fight.clock.now();
        for id in self.fight.world.outstanding().to_vec() {
            let Some(cmd) = self
                .fight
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
            let c = &mut self.fight.character;
            match cmd {
                Command::Cast {
                    spell,
                    target: None,
                } if c.book.catalogue.spells.contains_key(&spell) => {
                    if c.health.0 == 0 {
                        self.fight.world.answer(id, Err("you are dead".into()));
                        continue;
                    }
                    let sp = c.book.catalogue.spells[&spell].clone();
                    c.effects.retain(|e| e.category != sp.family.category);
                    c.effects.push(Effect {
                        spell,
                        category: sp.family.category,
                        difficulty: sp.difficulty,
                        left: sp.duration,
                        source: None,
                    });
                    for comp in [20, 63] {
                        if let Some(n) = c.components.get_mut(&comp) {
                            *n = n.saturating_sub(1);
                        }
                    }
                    self.fight.world.obs.signals.push(crate::Signal::BuffLanded);
                    self.fight.world.answer(id, Ok(()));
                }
                Command::Wield(item) => {
                    // The fight answers it; the character holds the wand as its caster.
                    c.caster = (item == crate::sample_combat::WAND).then_some(item);
                }
                Command::Fight(true) => {
                    c.stance = if c.caster.is_some() {
                        Stance::Magic
                    } else {
                        Stance::Melee
                    };
                }
                Command::Journey(to) => {
                    self.fight.world.hold(id);
                    if let Some(why) = self.refuse_journeys.clone() {
                        self.fight.world.answer(id, Err(why));
                        continue;
                    }
                    let secs = Duration::from_secs_f64(self.way.seconds.max(0.1));
                    self.journeys.push((id, to, now + secs));
                }
                Command::WalkTo { object, .. } if object == CORPSE_ID => {
                    if let Some((at, ..)) = &self.corpse {
                        self.fight.world.obs.position = Some(*at);
                    }
                    self.fight.world.answer(id, Ok(()));
                }
                Command::Use(CORPSE_ID) => {
                    if let Some(c) = &mut self.corpse {
                        c.2 = true;
                    }
                    self.fight.world.answer(id, Ok(()));
                }
                Command::Take { item, .. } => {
                    if let Some(c) = &mut self.corpse {
                        c.1.retain(|i| *i != item);
                        if c.1.is_empty() {
                            self.corpse = None;
                        }
                    }
                    self.fight.world.answer(id, Ok(()));
                }
                _ => {}
            }
        }
        self.fight.serve();
        self.set();
    }

    /// The log's lines, as text.
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        self.fight
            .engine
            .log()
            .lines()
            .map(|l| l.text.clone())
            .collect()
    }

    /// Every command sent, in order.
    #[must_use]
    pub fn commands(&self) -> Vec<Command> {
        self.fight.commands()
    }
}
