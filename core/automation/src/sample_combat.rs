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
    auto_combat, Ammo, Arm, CombatHandle, CombatSettings, CombatSpell, Debuff, Field, Monster,
    PetLine, PetOut, Shape, Shield, SpellKind, Weapon,
};
use crate::heal::Vital;
use crate::sample::SampleWorld;
use crate::{Automation, Body, Clock, Command, FakeClock, Log, Place, Settings, Status, WallTime};

/// The settings the fights' tests and samples are laid out for: a 20 metre range, the nearest
/// first, the player's selection first, a fixed 85 percent aimed high, two monsters for a blast
/// or a wall, and a monster left after a minute of unchanged health.
/// [`CombatSettings::default`] is RynthAi's own.
#[must_use]
pub fn settings() -> CombatSettings {
    CombatSettings {
        range: 20.0,
        blast_targets: 2,
        wall_targets: 2,
        height: pyreal_plugin_api::combat::Height::High,
        power_auto: false,
        selected_first: true,
        ranking: crate::combat::Ranking::Nearest,
        give_up: Duration::from_secs(60),
        ..CombatSettings::default()
    }
}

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
pub const BUCKLER: u32 = 0x5000_2005;
pub const ARROWS: u32 = 0x5000_2006;
pub const QUARRELS: u32 = 0x5000_2007;

/// A pet summoned from essence `id` is creature `PET_OUT + id`.
pub const PET_OUT: u32 = 0x0100_0000;
/// The first id of the ammunition the server crafts.
pub const FLETCHED: u32 = 0x5000_4000;
/// The charges a spirit fills an essence with.
pub const SPIRIT_CHARGES: u32 = 50;

/// The game's ammunition types of arrows and of quarrels.
pub const ARROW: u32 = 1;
pub const QUARREL: u32 = 2;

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
        lob: None,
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
        held,
        ..Weapon::default()
    }
}

/// A stack of `count` of ammunition of the game's `kind`.
#[must_use]
pub fn ammo(id: u32, name: &str, kind: u32, count: u32, held: bool) -> Ammo {
    Ammo {
        id,
        name: name.to_owned(),
        kind,
        count,
        damage: DamageType::Pierce.mask(),
        held,
        unlimited: false,
    }
}

/// A shield.
#[must_use]
pub fn shield(id: u32, name: &str, held: bool) -> Shield {
    Shield {
        id,
        name: name.to_owned(),
        held,
        unmet: None,
    }
}

/// Drain Health Other I to VI, Vitality Siphon and the Incantation: the share taken and the share
/// of that given back, as the 2005 and End of Retail descriptions say.
const DRAIN_HEALTH: [(f32, f32); 8] = [
    (0.25, 2.0),
    (0.25, 1.6),
    (0.25, 1.33),
    (0.25, 1.0),
    (0.3, 1.0),
    (0.4, 0.75),
    (0.5, 0.5),
    (0.6, 0.35),
];
/// The stamina and mana drains' shares taken by level; they give all of it back.
const DRAIN_OTHER: [f32; 8] = [0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.6];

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
        SpellKind::Drain(_) | SpellKind::Harm => School::Life,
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
        // 8-16 points a level, as the retail bolts go.
        damage: matches!(kind, SpellKind::Attack(..) | SpellKind::Harm)
            .then_some((level * 8, level * 16)),
        projectiles: match kind {
            SpellKind::Attack(Shape::Ring, _) => 8,
            SpellKind::Attack(Shape::Blast, _) => 3,
            SpellKind::Attack(Shape::Wall, _) => 5,
            _ => 1,
        },
        drain: match kind {
            SpellKind::Drain(Vital::Health) => Some(DRAIN_HEALTH[level.clamp(1, 8) as usize - 1]),
            SpellKind::Drain(_) => Some((DRAIN_OTHER[level.clamp(1, 8) as usize - 1], 1.0)),
            _ => None,
        },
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
    /// A turn asked for is answered and not made.
    pub stiff: bool,
    /// The weapons whose swing hits every monster within 3 metres of the target.
    pub cleaves: Vec<u32>,
    /// Debuff casts the monster resists, in order.
    pub resists: VecDeque<bool>,
    /// A debuff's line comes a second before its cast's answer, as ACE sends them.
    pub line_first: bool,
    /// The debuff cast whose line went out, answered after this many more ticks.
    told: Option<(crate::ActionId, u32)>,
    /// No line tells of a debuff that lands, as when a bolt meets a wall.
    pub untold: bool,
    /// Attacks the server refuses, with why.
    pub refuse: VecDeque<String>,
    /// Casts the server refuses, with why.
    pub refuse_casts: VecDeque<String>,
    /// Debuff casts alone the server refuses, with why.
    pub refuse_debuffs: VecDeque<String>,
    /// Why each walk fails, if it does.
    pub refuse_walks: Option<String>,
    /// Monsters whose health never changes.
    pub ghosts: Vec<u32>,
    /// Monsters every blow and spell hits for no damage.
    pub immune: Vec<u32>,
    /// Monsters whose attacks the server answers "too busy", as with one it no longer knows.
    pub stuck: Vec<u32>,
    /// Monsters the character's blows never reach: each attack is evaded.
    pub evaders: Vec<u32>,
    /// Weapons, shields and ammunition the server refuses to wield.
    pub refuse_wield: Vec<u32>,
    /// The code those wields are refused with, when not for a skill too low.
    pub refuse_wield_with: Option<u32>,
    /// The packs have no room for what is put away.
    pub no_room: bool,
    /// The monsters drained, in order.
    pub drained: Vec<u32>,
    /// Monsters whose appraisal tells nothing of their health.
    pub hidden_health: Vec<u32>,
    /// Whether the world answers at all.
    pub serving: bool,
    /// A weapon taken up shows held only at the next answer, as a field a frame behind.
    pub wield_lag: bool,
    lagging: Option<u32>,
    /// When a pet was last summoned. Every essence shares the 45 second cooldown.
    pub summoned_at: Option<Duration>,
    /// Essences that ask for more Summoning than the character has.
    pub too_high: Vec<u32>,
    /// Combines of a head on a shaft the server takes and never answers.
    pub silent_combines: bool,
    /// Monsters whose attacks the server answers nothing about.
    pub unanswered: Vec<u32>,
    /// Combines the server fails, in order, destroying both bundles.
    pub failed_combines: u32,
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
            through_walls: std::collections::BTreeSet::new(),
            vulned: std::collections::BTreeSet::new(),
            told: BTreeMap::new(),
            told_here: None,
            selected: None,
            weapons: vec![
                weapon(SWORD, "Jagged Sword", Arm::Melee, DamageType::Slash, true),
                weapon(AXE, "Fire Axe", Arm::Melee, DamageType::Fire, false),
                weapon(BOW, "Longbow", Arm::Missile, DamageType::Pierce, false),
                weapon(WAND, "Ivory Wand", Arm::Caster, DamageType::Other(0), false),
            ],
            ammo: Vec::new(),
            shields: Vec::new(),
            spells: spells(),
            fixtures: Vec::new(),
            portals: Vec::new(),
            listed: Vec::new(),
            unlisted: Vec::new(),
            pets: Vec::new(),
            spirits: Vec::new(),
            pets_out: Vec::new(),
            hazard_cells: std::collections::BTreeSet::new(),
            fletching: Vec::new(),
            quiver: false,
            unusable: std::collections::BTreeMap::new(),
        };
        let mut f = Self {
            clock,
            world,
            engine,
            handle,
            field,
            character: fighter(),
            bodies,
            stiff: false,
            blow: 40,
            cleaves: Vec::new(),
            resists: VecDeque::new(),
            line_first: false,
            told: None,
            untold: false,
            refuse: VecDeque::new(),
            refuse_casts: VecDeque::new(),
            refuse_debuffs: VecDeque::new(),
            refuse_walks: None,
            ghosts: Vec::new(),
            immune: Vec::new(),
            stuck: Vec::new(),
            evaders: Vec::new(),
            refuse_wield: Vec::new(),
            refuse_wield_with: None,
            no_room: false,
            drained: Vec::new(),
            hidden_health: Vec::new(),
            serving: true,
            wield_lag: false,
            lagging: None,
            summoned_at: None,
            too_high: Vec::new(),
            silent_combines: false,
            unanswered: Vec::new(),
            failed_combines: 0,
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
        self.field.load_launchers();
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
        self.world.obs.fight_lines.clear();
        self.world.obs.craft_lines.clear();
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

    fn is_debuff(&self, cmd: &Command) -> bool {
        let Command::Cast { spell, .. } = cmd else {
            return false;
        };
        self.field
            .spells
            .iter()
            .any(|s| s.id == *spell && matches!(s.kind, SpellKind::Debuff(..)))
    }

    /// Give `id` `hp` points of health.
    pub fn tough(&mut self, id: u32, hp: i32) {
        self.bodies.insert(id, Hp { hp, most: hp });
    }

    /// `id` has `hp` points of health left of `most`.
    pub fn wound(&mut self, id: u32, hp: i32, most: i32) {
        self.bodies.insert(id, Hp { hp, most });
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
        let amount = if self.immune.contains(&id) { 0 } else { amount };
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

    /// Tell `e` at the next tick.
    pub fn event(&mut self, e: CombatEvent) {
        self.events.push(e);
    }

    /// Monster `id` hits the character.
    pub fn hit_by(&mut self, id: u32) {
        let name = self
            .field
            .monster(id)
            .map(|m| m.name.clone())
            .unwrap_or_default();
        self.events.push(CombatEvent::Damage {
            side: Side::Taken,
            other: Some(id),
            name,
            amount: 5,
            damage_type: DamageType::Slash,
            critical: false,
            share: None,
            location: None,
            spell: None,
        });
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
            if matches!(&cmd, Command::Attack { target, .. } if self.unanswered.contains(target)) {
                continue;
            }
            if self.line_first && self.is_debuff(&cmd) {
                match self.told {
                    Some((told, 0)) if told == id => self.world.answer(id, Ok(())),
                    Some((told, left)) if told == id => self.told = Some((id, left - 1)),
                    _ => match self.carry_out(&cmd) {
                        Ok(()) => self.told = Some((id, 9)),
                        r => self.world.answer(id, r),
                    },
                }
                continue;
            }
            let r = self.carry_out(&cmd);
            self.world.answer(id, r);
        }
        self.set();
    }

    /// A head used on a shaft, as the server crafts it.
    fn combine(&mut self, head: u32, shaft: u32) {
        use crate::combat::fletching::recipes;
        if self.silent_combines {
            return;
        }
        let name = |id: u32| {
            self.field
                .fletching
                .iter()
                .find(|b| b.id == id)
                .map(|b| b.name.clone())
                .unwrap_or_default()
        };
        let (h, sh) = (name(head), name(shaft));
        let Some(r) = recipes::all()
            .iter()
            .find(|r| r.is_head(&h) && r.is_shaft(&sh))
        else {
            self.world
                .obs
                .craft_lines
                .push("You cannot combine these.".into());
            return;
        };
        for b in &mut self.field.fletching {
            if (b.id == head && !recipes::head_is_infinite(r)) || b.id == shaft {
                b.count = b.count.saturating_sub(1);
            }
        }
        self.field.fletching.retain(|b| b.count > 0);
        if self.failed_combines > 0 {
            self.failed_combines -= 1;
            self.world
                .obs
                .craft_lines
                .push(format!("You fail to make {}.", r.output));
            return;
        }
        let n = recipes::estimated_yield(r);
        let kind = match r.kind {
            recipes::Kind::Bow => ARROW,
            recipes::Kind::Crossbow => QUARREL,
            recipes::Kind::Atlatl => 4,
        };
        if let Some(a) = self.field.ammo.iter_mut().find(|a| a.name == r.output) {
            a.count += n;
        } else {
            let id = FLETCHED + u32::try_from(self.field.ammo.len()).unwrap_or(0);
            self.field.ammo.push(ammo(id, r.output, kind, n, false));
        }
        self.world
            .obs
            .craft_lines
            .push(format!("You make {n} {}s.", r.output));
    }

    fn held(&self) -> Option<&Weapon> {
        self.field.held()
    }

    fn carry_out(&mut self, cmd: &Command) -> Result<(), String> {
        match cmd {
            Command::Walk { .. } if self.refuse_walks.is_some() => {
                return Err(self.refuse_walks.clone().unwrap_or_default());
            }
            Command::Wield(id) if self.wield_lag && self.lagging.is_none() => {
                self.lagging = Some(*id);
            }
            Command::Wield(id) if self.refuse_wield.contains(id) => {
                let code = self.refuse_wield_with.unwrap_or(0x0468);
                return Err(format!("failed (0x{code:04X})"));
            }
            Command::Wield(id) if self.field.ammo.iter().any(|a| a.id == *id) => {
                for a in &mut self.field.ammo {
                    a.held = a.id == *id;
                }
            }
            Command::Wield(id) if self.field.shields.iter().any(|sh| sh.id == *id) => {
                for sh in &mut self.field.shields {
                    sh.held = sh.id == *id;
                }
            }
            Command::Wield(id) => {
                let Some(w) = self.field.weapons.iter().find(|w| w.id == *id).cloned() else {
                    return Err("failed (0x0036)".into());
                };
                for x in &mut self.field.weapons {
                    // What is taken up takes the place of what was held.
                    x.held = x.id == *id;
                }
                // As the client does: a shield comes off for what has no room beside it, and a
                // launcher's ammunition of another type comes off.
                if !w.shares_hands() {
                    for sh in &mut self.field.shields {
                        sh.held = false;
                    }
                }
                for a in &mut self.field.ammo {
                    if a.held && w.arm == Arm::Missile && w.ammo != 0 && a.kind != w.ammo {
                        a.held = false;
                    }
                }
                if self.character.stance != Stance::Peace {
                    self.character.stance = stance_for(Some(w.arm));
                }
            }
            Command::WieldOff(id) => {
                for w in &mut self.field.weapons {
                    if w.id == *id {
                        w.held = true;
                        w.off_hand = true;
                    } else if w.off_hand {
                        w.held = false;
                        w.off_hand = false;
                    }
                }
                for sh in &mut self.field.shields {
                    sh.held = false;
                }
            }
            // An essence with charges brings out a pet and spends one. As on ACE, a refused summon
            // is answered as done, and only the server's line says why.
            Command::Use(id) if self.field.pets.iter().any(|p| p.id == *id) => {
                let now = self.clock.now();
                let Some(p) = self.field.pets.iter_mut().find(|p| p.id == *id) else {
                    return Ok(());
                };
                // The essence of the pet out puts its pet away, as a passive pet's does on ACE.
                let own = PET_OUT + *id;
                if self.field.pets_out.iter().any(|o| o.id == own) {
                    self.field.pets_out.retain(|o| o.id != own);
                    return Ok(());
                }
                let line = if !self.field.pets_out.is_empty() {
                    Some("You already have a pet that is already active.")
                } else if self
                    .summoned_at
                    .is_some_and(|t| now.saturating_sub(t) < Duration::from_secs(45))
                {
                    Some("You have used this item too recently.")
                } else if p.charges == Some(0) {
                    Some("The essence does not have enough charges to function.")
                } else if self.too_high.contains(id) {
                    Some("Your Summoning is too low to use that item's magic.")
                } else {
                    None
                };
                if let Some(line) = line {
                    self.world.obs.pet_lines.extend(PetLine::read(line));
                    return Ok(());
                }
                p.charges = p.charges.map(|n| n - 1);
                let base = p.name.split(" Essence").next().unwrap_or("Pet").to_owned();
                self.summoned_at = Some(now);
                self.field.pets_out.push(PetOut {
                    id: PET_OUT + *id,
                    name: format!("Ethangar's {base}"),
                });
            }
            // A spirit used on an essence fills it, or is refused while the essence is full.
            Command::UseOn { item, target } if self.field.spirits.contains(item) => {
                let full = self
                    .field
                    .pets
                    .iter()
                    .any(|p| p.id == *target && p.charges == Some(SPIRIT_CHARGES));
                if full {
                    self.world
                        .obs
                        .pet_lines
                        .extend(PetLine::read("That essence is already full."));
                    return Ok(());
                }
                self.field.spirits.retain(|s| s != item);
                for p in self.field.pets.iter_mut().filter(|p| p.id == *target) {
                    p.charges = Some(SPIRIT_CHARGES);
                }
                self.world
                    .obs
                    .pet_lines
                    .extend(PetLine::read("You add the spirit to the essence."));
            }
            // A head used on a shaft takes one of each and makes the recipe's ammunition, and
            // the server says so in the chat.
            Command::UseOn { item, target }
                if self.field.fletching.iter().any(|b| b.id == *item)
                    && self.field.fletching.iter().any(|b| b.id == *target) =>
            {
                self.combine(*item, *target);
            }
            Command::Take { .. } if self.no_room => {
                return Err("No free pack space is available.".into());
            }
            Command::Take { item, .. } => {
                for w in self.field.weapons.iter_mut().filter(|w| w.id == *item) {
                    w.held = false;
                    w.off_hand = false;
                }
                for sh in self.field.shields.iter_mut().filter(|sh| sh.id == *item) {
                    sh.held = false;
                }
                for a in self.field.ammo.iter_mut().filter(|a| a.id == *item) {
                    a.held = false;
                }
            }
            Command::Ready => {
                self.character.stance = stance_for(self.held().map(|w| w.arm));
            }
            Command::Face(to) => {
                if !self.stiff {
                    self.world.obs.heading = Some(*to);
                }
            }
            Command::Fight(false) => self.character.stance = Stance::Peace,
            Command::Attack { target, .. } => {
                if let Some(why) = self.refuse.pop_front() {
                    return Err(why);
                }
                if self.stuck.contains(target) {
                    return Err("failed (0x001D)".into());
                }
                let held = self.held().cloned();
                // A launcher of a known type shoots only its own ammunition, one at a shot.
                if let Some(l) = held
                    .as_ref()
                    .filter(|w| w.arm == Arm::Missile && w.ammo != 0)
                    .filter(|_| !self.field.quiver || self.field.ammo.iter().any(|a| a.held))
                {
                    let Some(a) = self
                        .field
                        .ammo
                        .iter_mut()
                        .find(|a| a.held && a.kind == l.ammo && a.count > 0)
                    else {
                        return Err("failed (0x0467)".into());
                    };
                    a.count -= 1;
                    self.field.ammo.retain(|a| a.count > 0);
                }
                if self.evaders.contains(target) {
                    let name = self
                        .field
                        .monster(*target)
                        .map(|m| m.name.clone())
                        .unwrap_or_default();
                    self.events.push(CombatEvent::Evaded {
                        side: Side::Dealt,
                        other: Some(*target),
                        name,
                    });
                    return Ok(());
                }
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
                if let Some(why) = self.refuse_casts.pop_front() {
                    return Err(why);
                }
                let Some(sp) = self.field.spells.iter().find(|s| s.id == *spell).cloned() else {
                    return Err("unknown spell".into());
                };
                if self.is_debuff(cmd) {
                    if let Some(why) = self.refuse_debuffs.pop_front() {
                        return Err(why);
                    }
                }
                self.character.mana.0 = self.character.mana.0.saturating_sub(sp.mana);
                // A spell does its mean damage, a bolt the sample's blow.
                let mean = sp.damage.map_or(self.blow, |(lo, hi)| {
                    i32::try_from((lo + hi) / 2).unwrap_or(0)
                });
                // A ring needs no target: it hits everything near the caster.
                if let SpellKind::Attack(Shape::Ring, d) = sp.kind {
                    let near: Vec<u32> = self
                        .field
                        .monsters
                        .iter()
                        .filter(|m| m.distance <= 5.0)
                        .map(|m| m.id)
                        .collect();
                    for id in near {
                        self.strike(id, mean, d);
                    }
                    return Ok(());
                }
                let Some(t) = *target else { return Ok(()) };
                let name = self
                    .field
                    .monster(t)
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                match sp.kind {
                    SpellKind::Attack(Shape::Ring, _) => {}
                    SpellKind::Attack(_, d) => {
                        let blow = self.blow;
                        self.strike(t, blow, d);
                    }
                    SpellKind::Harm => self.strike(t, mean, DamageType::Other(0)),
                    SpellKind::Drain(_) => {
                        let (taken, gives) = sp.drain.unwrap_or((0.25, 1.0));
                        let hp = self.hp(t).max(0);
                        #[allow(clippy::cast_possible_truncation)]
                        // LINT-OK: a share of a health value, already rounded and in range.
                        let amount = (hp as f32 * taken).round() as i32;
                        self.strike(t, amount, DamageType::Other(0));
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let back = (amount as f32 * gives) as u32;
                        let (cur, most) = self.character.health;
                        self.character.health = ((cur + back).min(most), most);
                        self.drained.push(t);
                    }
                    SpellKind::Debuff(..) => {
                        if self.resists.pop_front().unwrap_or(false) {
                            self.events.push(CombatEvent::Resisted {
                                side: Side::Dealt,
                                other: Some(t),
                                name,
                            });
                        } else if !self.untold {
                            self.events.push(CombatEvent::Landed {
                                other: Some(t),
                                name,
                                spell: sp.name.clone(),
                            });
                        }
                    }
                }
            }
            // An appraisal of a monster tells its most health.
            Command::Appraise(id) if !self.hidden_health.contains(id) => {
                let most = self.bodies.get(id).map(|b| b.most);
                if let (Some(m), Some(most)) =
                    (self.field.monsters.iter_mut().find(|m| m.id == *id), most)
                {
                    m.max_health = u32::try_from(most).ok();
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
