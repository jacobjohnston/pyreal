//! A sample of Auto-Combat for tests and pictures: monsters with health, the character's weapons
//! and spells, and the engine over a world that answers as a server would, landing blows, telling
//! kills by id and taking stances. Only with `test-support`.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::combat::{CombatEvent, DamageType, Side};
use pyreal_plugin_api::BotFeature;

use crate::character::{Character, School, Skill, Stance};
use crate::combat::{
    auto_combat, Arm, CombatHandle, CombatSettings, CombatSpell, Debuff, Field, Monster, Shape,
    SpellKind, Weapon,
};
use crate::sample::SampleWorld;
use crate::{Automation, Body, Clock, Command, FakeClock, Log, Place, Settings, Status, WallTime};

/// Where the character stands.
pub const HERE: Place = Place {
    cell: 0xA9B4_0021,
    x: 60.0,
    y: 60.0,
    z: 0.0,
};

pub const SWORD: u32 = 0x5000_2001;
pub const AXE: u32 = 0x5000_2002;
pub const BOW: u32 = 0x5000_2003;
pub const WAND: u32 = 0x5000_2004;

/// A monster `id` named `name`, `metres` off along the east, with `health` points.
#[must_use]
pub fn monster(id: u32, name: &str, metres: f32) -> Monster {
    Monster {
        id,
        name: name.to_owned(),
        distance: metres,
        health: Some(1.0),
        max_health: Some(100),
        place: Some(Place {
            x: HERE.x + metres,
            ..HERE
        }),
        wcid: None,
        species: None,
        in_sight: None,
    }
}

/// A weapon of `arm` striking with `damage`.
#[must_use]
pub fn weapon(id: u32, name: &str, arm: Arm, damage: DamageType, held: bool) -> Weapon {
    Weapon {
        id,
        name: name.to_owned(),
        arm,
        damage: damage.mask(),
        imbued: 0,
        held,
    }
}

/// A combat spell of `kind` at `level` (difficulty 50 a level, 10 mana a level).
#[must_use]
pub fn spell(id: u32, name: &str, kind: SpellKind, level: u32) -> CombatSpell {
    let school = match kind {
        SpellKind::Attack(_, DamageType::Nether) => School::Void,
        SpellKind::Attack(..) => School::War,
        SpellKind::Debuff(
            Debuff::Corruption | Debuff::Destructive | Debuff::Corrosion | Debuff::FesteringCurse,
            _,
        ) => School::Void,
        SpellKind::Debuff(Debuff::Imperil | Debuff::Vulnerability | Debuff::Yield, _) => {
            School::Item
        }
        SpellKind::Debuff(..) => School::Creature,
        SpellKind::Drain => School::Life,
    };
    CombatSpell {
        id,
        name: name.to_owned(),
        kind,
        level,
        difficulty: level * 50,
        school,
        mana: level * 10,
        duration: matches!(kind, SpellKind::Debuff(..)).then(|| Duration::from_secs(120)),
    }
}

/// The sample's spells: bolts of fire and lightning, Imperil, the fire and blade vulnerabilities.
#[must_use]
pub fn spells() -> Vec<CombatSpell> {
    vec![
        spell(
            0x1001,
            "Flame Bolt V",
            SpellKind::Attack(Shape::Bolt, DamageType::Fire),
            5,
        ),
        spell(
            0x1002,
            "Flame Bolt III",
            SpellKind::Attack(Shape::Bolt, DamageType::Fire),
            3,
        ),
        spell(
            0x1003,
            "Lightning Bolt V",
            SpellKind::Attack(Shape::Bolt, DamageType::Lightning),
            5,
        ),
        spell(
            0x1004,
            "Imperil Other V",
            SpellKind::Debuff(Debuff::Imperil, None),
            5,
        ),
        spell(
            0x1005,
            "Fire Vulnerability Other V",
            SpellKind::Debuff(Debuff::Vulnerability, Some(DamageType::Fire)),
            5,
        ),
        spell(
            0x1006,
            "Blade Vulnerability Other V",
            SpellKind::Debuff(Debuff::Vulnerability, Some(DamageType::Slash)),
            5,
        ),
    ]
}

/// A fighter with every magic school at 400, full vitals, holding nothing in particular.
#[must_use]
pub fn fighter() -> Character {
    let mut skills = BTreeMap::new();
    for school in [School::War, School::Item, School::Creature, School::Life] {
        skills.insert(
            school.skill(),
            Skill {
                name: school.skill_name().into(),
                current: 400,
                trained: true,
            },
        );
    }
    Character {
        name: "Ethangar".into(),
        id: 0x5000_1000,
        skills,
        health: (300, 300),
        stamina: (300, 300),
        mana: (300, 300),
        items_ready: true,
        ..Character::default()
    }
}

/// A monster's health in points, by id.
#[derive(Debug, Clone, Copy)]
struct Hp {
    hp: i32,
    most: i32,
}

/// The engine with Auto-Combat over a world that answers as a server would.
#[derive(Debug)]
pub struct Fight {
    pub clock: Arc<FakeClock>,
    pub world: SampleWorld,
    pub engine: Automation<SampleWorld>,
    pub handle: CombatHandle,
    pub field: Field,
    pub character: Character,
    bodies: BTreeMap<u32, Hp>,
    /// Damage a blow does.
    pub blow: i32,
    /// The weapons whose swing hits every monster within 3 metres of the target.
    pub cleaves: Vec<u32>,
    /// Debuff casts the monster resists, in order.
    pub resists: VecDeque<bool>,
    /// Attacks the server refuses, with why.
    pub refuse: VecDeque<String>,
    /// Monsters whose health never changes.
    pub ghosts: Vec<u32>,
    /// Whether the world answers at all.
    pub serving: bool,
    /// A weapon taken up shows held only at the next answer, as a field a frame behind.
    pub wield_lag: bool,
    lagging: Option<u32>,
    /// Events still to tell.
    events: Vec<CombatEvent>,
}

impl Fight {
    /// Auto-Combat with `settings` over `monsters`, the character holding the sword (and
    /// carrying the axe, the bow and the wand), with the sample's spells.
    #[must_use]
    pub fn new(settings: CombatSettings, monsters: Vec<Monster>) -> Self {
        let clock = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        let dyn_clock: Arc<dyn Clock> = clock.clone();
        let mut engine = Automation::new(dyn_clock, Settings::default(), Log::in_memory());
        let (acts, handle) = auto_combat::<Command>(settings);
        for a in acts {
            engine.add(a);
        }
        let mut world = SampleWorld::new();
        world.obs.position = Some(HERE);
        let bodies = monsters
            .iter()
            .map(|m| (m.id, Hp { hp: 100, most: 100 }))
            .collect();
        let field = Field {
            monsters,
            selected: None,
            weapons: vec![
                weapon(SWORD, "Jagged Sword", Arm::Melee, DamageType::Slash, true),
                weapon(AXE, "Fire Axe", Arm::Melee, DamageType::Fire, false),
                weapon(BOW, "Longbow", Arm::Missile, DamageType::Pierce, false),
                weapon(WAND, "Ivory Wand", Arm::Caster, DamageType::Other(0), false),
            ],
            spells: spells(),
            fixtures: Vec::new(),
        };
        let mut f = Self {
            clock,
            world,
            engine,
            handle,
            field,
            character: fighter(),
            bodies,
            blow: 40,
            cleaves: Vec::new(),
            resists: VecDeque::new(),
            refuse: VecDeque::new(),
            ghosts: Vec::new(),
            serving: true,
            wield_lag: false,
            lagging: None,
            events: Vec::new(),
        };
        f.character.stance = Stance::Peace;
        f.set();
        f
    }

    /// Turn `f` on or off.
    ///
    /// # Errors
    /// The world does not allow it.
    pub fn switch(&mut self, f: BotFeature, on: bool) -> Result<(), String> {
        self.set();
        self.engine.set_feature(&mut self.world, f, on)
    }

    /// The field and the character as they stand, and the events since the last tick, to the
    /// world.
    pub fn set(&mut self) {
        for m in &mut self.field.monsters {
            if let Some(b) = self.bodies.get(&m.id) {
                #[allow(clippy::cast_precision_loss)]
                let h = (b.hp.max(0) as f32) / (b.most as f32);
                m.health = Some(h);
            }
        }
        self.world.obs.field = Some(Arc::new(self.field.clone()));
        self.world.obs.character = Some(Arc::new(self.character.clone()));
        let fresh = std::mem::take(&mut self.events);
        self.world.obs.combat.extend(fresh);
    }

    /// Move the clock on `secs` and tick.
    pub fn after(&mut self, secs: f64) {
        self.clock.advance(Duration::from_secs_f64(secs));
        self.set();
        self.engine.tick(&mut self.world);
        self.world.obs.combat.clear();
    }

    /// Tick, answering every action as the server would, `ticks` times a tenth of a second
    /// apart.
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

    /// The monsters attacked, by id, in order (swings, shots and bolts).
    #[must_use]
    pub fn struck(&self) -> Vec<u32> {
        self.commands()
            .into_iter()
            .filter_map(|c| match c {
                Command::Attack { target, .. } => Some(target),
                Command::Cast { spell, target } if self.is_bolt(spell) => target,
                _ => None,
            })
            .collect()
    }

    fn is_bolt(&self, spell: u32) -> bool {
        self.field
            .spells
            .iter()
            .any(|s| s.id == spell && matches!(s.kind, SpellKind::Attack(..)))
    }

    /// Give `id` `hp` points of health.
    pub fn tough(&mut self, id: u32, hp: i32) {
        self.bodies.insert(id, Hp { hp, most: hp });
    }

    /// A monster's health in points.
    #[must_use]
    pub fn hp(&self, id: u32) -> i32 {
        self.bodies.get(&id).map_or(0, |b| b.hp)
    }

    /// Strike `id` for `amount`: the event, and its death when it falls.
    pub fn strike(&mut self, id: u32, amount: i32, damage: DamageType) {
        if self.ghosts.contains(&id) {
            return;
        }
        let Some(b) = self.bodies.get_mut(&id) else {
            return;
        };
        if b.hp <= 0 {
            return;
        }
        b.hp -= amount;
        let dead = b.hp <= 0;
        self.world.obs.signals.push(crate::Signal::TargetHealth);
        let name = self
            .field
            .monster(id)
            .map(|m| m.name.clone())
            .unwrap_or_default();
        self.events.push(CombatEvent::Damage {
            side: Side::Dealt,
            other: Some(id),
            name: name.clone(),
            amount: u32::try_from(amount).unwrap_or(0),
            damage_type: damage,
            critical: false,
            share: None,
            location: None,
            spell: None,
        });
        if dead {
            self.events.push(CombatEvent::Kill {
                id,
                name,
                own: true,
            });
        }
    }

    /// The corpses fall: dead monsters leave the field.
    pub fn bury(&mut self) {
        let bodies = &self.bodies;
        self.field
            .monsters
            .retain(|m| bodies.get(&m.id).is_none_or(|b| b.hp > 0));
    }

    /// Answer every action out as the server would.
    pub fn serve(&mut self) {
        if let Some(id) = self.lagging.take() {
            for w in &mut self.field.weapons {
                w.held = w.id == id;
            }
        }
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
            self.world.answer(id, r);
        }
        self.set();
    }

    fn held(&self) -> Option<&Weapon> {
        self.field.held()
    }

    fn carry_out(&mut self, cmd: &Command) -> Result<(), String> {
        match cmd {
            Command::Wield(id) if self.wield_lag && self.lagging.is_none() => {
                self.lagging = Some(*id);
            }
            Command::Wield(id) => {
                let arm = self
                    .field
                    .weapons
                    .iter()
                    .find(|w| w.id == *id)
                    .map(|w| w.arm);
                for w in &mut self.field.weapons {
                    // What is taken up takes the place of what was held.
                    w.held = w.id == *id;
                }
                if self.character.stance != Stance::Peace {
                    self.character.stance = stance_for(arm);
                }
            }
            Command::Ready => {
                self.character.stance = stance_for(self.held().map(|w| w.arm));
            }
            Command::Fight(false) => self.character.stance = Stance::Peace,
            Command::Attack { target, .. } => {
                if let Some(why) = self.refuse.pop_front() {
                    return Err(why);
                }
                let held = self.held().cloned();
                let damage = held
                    .as_ref()
                    .map_or(DamageType::Bludgeon, |w| DamageType::from_mask(w.damage));
                let blow = self.blow;
                self.strike(*target, blow, damage);
                if held.as_ref().is_some_and(|w| self.cleaves.contains(&w.id)) {
                    let at = self.field.monster(*target).map_or(0.0, |m| m.distance);
                    let others: Vec<u32> = self
                        .field
                        .monsters
                        .iter()
                        .filter(|m| m.id != *target && (m.distance - at).abs() <= 3.0)
                        .map(|m| m.id)
                        .collect();
                    for o in others {
                        self.strike(o, blow, damage);
                    }
                }
            }
            Command::Cast { spell, target } => {
                let Some(sp) = self.field.spells.iter().find(|s| s.id == *spell).cloned() else {
                    return Err("unknown spell".into());
                };
                self.character.mana.0 = self.character.mana.0.saturating_sub(sp.mana);
                let Some(t) = *target else { return Ok(()) };
                let name = self
                    .field
                    .monster(t)
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                match sp.kind {
                    SpellKind::Attack(_, d) => {
                        let blow = self.blow;
                        self.strike(t, blow, d);
                    }
                    SpellKind::Debuff(..) => {
                        if self.resists.pop_front().unwrap_or(false) {
                            self.events.push(CombatEvent::Resisted {
                                side: Side::Dealt,
                                other: Some(t),
                                name,
                            });
                        } else {
                            self.events.push(CombatEvent::Landed {
                                other: Some(t),
                                name,
                                spell: sp.name.clone(),
                            });
                        }
                    }
                    SpellKind::Drain => {}
                }
            }
            Command::MoveTo { place, .. } => {
                self.world.obs.position = Some(*place);
                for m in &mut self.field.monsters {
                    if let Some(p) = m.place {
                        let (dx, dy) = (p.x - place.x, p.y - place.y);
                        m.distance = (dx * dx + dy * dy).sqrt();
                    }
                }
            }
            _ => {}
        }
        Ok(())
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

fn stance_for(arm: Option<Arm>) -> Stance {
    match arm {
        Some(Arm::Caster) => Stance::Magic,
        Some(Arm::Missile | Arm::Thrown) => Stance::Missile,
        _ => Stance::Melee,
    }
}
