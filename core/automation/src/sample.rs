//! A sample of Auto-Buff and Auto-Heal for tests and pictures: an era of a few buffs and healing
//! spells, a character who knows them, healing kits, potions and food, and the engine over a world
//! the test answers for. Only with `test-support`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{BotFeature, PolicyOrigin, WorldPolicy};

use crate::heal::{KitRules, HEALING};
use crate::{
    Action, ActionId, Aim, AutoBuff, AutoHeal, Automation, BuffSettings, Catalogue, Character,
    Clock, Command, Effect, FakeClock, FamilyKey, HealSettings, Item, Log, Observation, Place,
    Profile, Restorative, RestorativeKind, School, Settings, Skill, Spell, Spellbook, Stance,
    Status, Vital, VitalEffect, VitalSpell, WallTime, World,
};

pub const CREATURE: u32 = 0x1F;
pub const ITEM: u32 = 0x20;
pub const LIFE: u32 = 0x21;
pub const WEAPON_TYPE: u32 = 0x0000_0001;
pub const ARMOR_TYPE: u32 = 0x0000_0002;
pub const CASTER_TYPE: u32 = 0x0000_8000;
pub const SWORD: u32 = 0x5000_0001;
pub const COAT: u32 = 0x5000_0002;
pub const WAND: u32 = 0x5000_0003;
pub const CHARGE: u32 = 0x5000_0010;
pub const STONE: u32 = 0x5000_0011;

pub const ROMAN: [&str; 7] = ["I", "II", "III", "IV", "V", "VI", "VII"];
pub const DIFFICULTY: [u32; 7] = [1, 50, 100, 150, 200, 250, 300];
/// Each level's component loss in ten-thousandths, as the last era's tables mostly have it.
pub const LOSS: [u32; 7] = [100, 500, 1000, 1500, 2000, 3000, 1500];

/// A family of seven levels, ids `first..first+7`, lasting `lasts` seconds.
pub fn family(
    out: &mut Vec<Spell>,
    first: u32,
    name: &str,
    category: u32,
    school: School,
    aim: Aim,
    lasts: u64,
) {
    for (i, (roman, diff)) in ROMAN.iter().zip(DIFFICULTY).enumerate() {
        let level = u32::try_from(i).unwrap_or(0) + 1;
        out.push(Spell {
            id: first + level - 1,
            name: format!("{name} {roman}"),
            family: FamilyKey {
                category,
                school,
                aim,
                stem: first,
            },
            level,
            difficulty: diff,
            duration: Some(Duration::from_secs(lasts)),
            item_types: match aim {
                Aim::Item => 0x0008_8B8F,
                _ => 0,
            },
            mana: 10 * level,
            component_loss: LOSS[i],
            on_all_armor: false,
        });
    }
}

/// The test era's spells: four creature buffs, a life buff, two item buffs and an "Other" form.
pub fn catalogue(lasts: u64) -> Catalogue {
    let mut s = Vec::new();
    let (c, l, i) = (School::Creature, School::Life, School::Item);
    family(&mut s, 1, "Strength Self", 1, c, Aim::Caster, lasts);
    family(&mut s, 11, "Focus Self", 9, c, Aim::Caster, lasts);
    family(&mut s, 21, "Willpower Self", 11, c, Aim::Caster, lasts);
    family(
        &mut s,
        31,
        "Creature Enchantment Mastery Self",
        43,
        c,
        Aim::Caster,
        lasts,
    );
    family(&mut s, 41, "Armor Self", 115, l, Aim::Caster, lasts);
    family(&mut s, 51, "Blood Drinker", 154, i, Aim::Item, lasts);
    family(&mut s, 61, "Impenetrability", 160, i, Aim::Item, lasts);
    family(&mut s, 71, "Strength Other", 1, c, Aim::Other, lasts);
    let names = [
        (1, "Lead Scarab"),
        (2, "Iron Scarab"),
        (3, "Copper Scarab"),
        (4, "Silver Scarab"),
        (5, "Gold Scarab"),
        (6, "Pyreal Scarab"),
        (7, "Platinum Scarab"),
        (20, "Hyssop"),
        (63, "Red Taper"),
    ];
    // Scarabs last (Platinum longer still); herbs and tapers burn at the spell's full loss.
    let burn = names
        .iter()
        .map(|(k, _)| {
            let cdm = match *k {
                7 => 300,
                1..=6 => 1000,
                _ => 10_000,
            };
            (*k, cdm)
        })
        .collect();
    Catalogue::new(
        s,
        names.iter().map(|(k, v)| (*k, (*v).to_owned())).collect(),
    )
    .with_burn(burn)
}

/// The character's own id.
pub const ME: u32 = 0x5000_0100;
pub const GIFTED_KIT: u32 = 0x5000_0020;
pub const HANDY_KIT: u32 = 0x5000_0021;
pub const STAMINA_KIT: u32 = 0x5000_0022;
pub const HEALTH_POTION: u32 = 0x5000_0030;
pub const STAMINA_POTION: u32 = 0x5000_0031;
pub const MANA_POTION: u32 = 0x5000_0032;
pub const APPLE: u32 = 0x5000_0040;

/// Heal Self, Revitalize Self and Mana Boost Self, I to VI, ids 101, 111 and 121 on; Stamina to
/// Mana Self and Mana to Health Self, ids 131 and 141 on. Their components are their level's
/// scarab and a Hyssop.
#[must_use]
pub fn vital_spells() -> Vec<VitalSpell> {
    let restore = [
        (
            101,
            "Heal Self",
            Vital::Health,
            [(8, 15), (11, 20), (16, 30), (26, 50), (38, 75), (51, 100)],
        ),
        (
            111,
            "Revitalize Self",
            Vital::Stamina,
            [(11, 20), (16, 30), (26, 50), (38, 75), (51, 100), (76, 150)],
        ),
        (
            121,
            "Mana Boost Self",
            Vital::Mana,
            [(6, 10), (11, 20), (16, 30), (26, 50), (38, 75), (51, 100)],
        ),
    ];
    let moves = [
        (131, "Stamina to Mana Self", Vital::Stamina, Vital::Mana),
        (141, "Mana to Health Self", Vital::Mana, Vital::Health),
    ];
    let mut out = Vec::new();
    for (first, name, vital, amounts) in restore {
        for (i, (low, high)) in amounts.iter().enumerate() {
            let level = u32::try_from(i).unwrap_or(0) + 1;
            out.push(VitalSpell {
                id: first + level - 1,
                name: format!("{name} {}", ROMAN[i]),
                level,
                difficulty: DIFFICULTY[i],
                mana: 5 + 10 * level,
                effect: VitalEffect::Restore {
                    vital,
                    low: *low,
                    high: *high,
                },
                component_loss: LOSS[i],
            });
        }
    }
    for (first, name, from, to) in moves {
        for (i, percent) in [75, 90, 105, 120, 135, 150].iter().enumerate() {
            let level = u32::try_from(i).unwrap_or(0) + 1;
            out.push(VitalSpell {
                id: first + level - 1,
                name: format!("{name} {}", ROMAN[i]),
                level,
                difficulty: DIFFICULTY[i],
                mana: 10 * level,
                effect: VitalEffect::Move {
                    from,
                    to,
                    percent: *percent,
                    most: None,
                },
                component_loss: LOSS[i],
            });
        }
    }
    out
}

/// A healing kit, potion or food that has been read.
#[must_use]
pub fn restorative(
    id: u32,
    name: &str,
    kind: RestorativeKind,
    vital: Vital,
    boost: u32,
    count: u32,
) -> Restorative {
    Restorative {
        id,
        name: name.to_owned(),
        kind,
        vital: Some(vital),
        boost: Some(boost),
        restoration: (kind == RestorativeKind::Kit).then_some(100),
        count,
        read: true,
    }
}

/// A pack of two health kits, a stamina kit, a potion for each vital and apples.
#[must_use]
pub fn healing_pack() -> Vec<Restorative> {
    use RestorativeKind::{Food, Kit, Potion};
    vec![
        restorative(
            GIFTED_KIT,
            "Gifted Healing Kit",
            Kit,
            Vital::Health,
            100,
            30,
        ),
        restorative(HANDY_KIT, "Handy Healing Kit", Kit, Vital::Health, 50, 20),
        restorative(
            STAMINA_KIT,
            "Lesser Stamina Kit",
            Kit,
            Vital::Stamina,
            100,
            50,
        ),
        restorative(HEALTH_POTION, "Health Potion", Potion, Vital::Health, 50, 5),
        restorative(
            STAMINA_POTION,
            "Stamina Potion",
            Potion,
            Vital::Stamina,
            50,
            5,
        ),
        restorative(MANA_POTION, "Mana Potion", Potion, Vital::Mana, 50, 5),
        restorative(APPLE, "Apple", Food, Vital::Stamina, 10, 12),
    ]
}

/// The sample caster as a healer: the era's healing spells known and their components carried,
/// `healing` in Healing (untrained at 0), full vitals, the healing pack, at the end of retail.
#[must_use]
pub fn healer(life: u32, healing: u32) -> Character {
    let cat = catalogue(1800).with_vital_spells(vital_spells());
    let mut c = caster(cat, life);
    let mut book = (*c.book).clone();
    for sp in book.catalogue.vital_spells.values() {
        book.known.insert(sp.id);
        book.formulas.insert(sp.id, vec![sp.level, 20]);
    }
    c.book = Arc::new(book);
    if healing > 0 {
        c.skills.insert(
            HEALING,
            Skill {
                name: "Healing".into(),
                current: healing,
                trained: true,
            },
        );
    }
    c.id = ME;
    c.health = (400, 400);
    c.stamina = (400, 400);
    c.mana = (400, 400);
    c.restoratives = healing_pack();
    c.kit_rules = KitRules::END_OF_RETAIL;
    c
}

/// An appraisal just now that found nothing on the item.
#[must_use]
pub fn read_now() -> crate::Appraised {
    crate::Appraised {
        spells: Vec::new(),
        ago: Duration::ZERO,
    }
}

/// A spell's components: its level's scarab, a Hyssop and a Red Taper.
pub fn formula(spell: &Spell) -> Vec<u32> {
    vec![spell.level, 20, 63]
}

/// A character that knows every spell of the catalogue, with `skill` in each school, plenty of
/// components, a wand held in the magic stance, a sword and a coat worn.
pub fn caster(cat: Catalogue, skill: u32) -> Character {
    let cat = Arc::new(cat);
    let known: BTreeSet<u32> = cat.spells.keys().copied().collect();
    let formulas = cat.spells.values().map(|s| (s.id, formula(s))).collect();
    let mut skills = BTreeMap::new();
    for (id, name) in [
        (CREATURE, "Creature Enchantment"),
        (ITEM, "Item Enchantment"),
        (LIFE, "Life Magic"),
    ] {
        skills.insert(
            id,
            Skill {
                name: name.to_owned(),
                current: skill,
                trained: true,
            },
        );
    }
    let mut components = BTreeMap::new();
    for comp in [1, 2, 3, 4, 5, 6, 7, 20, 63] {
        components.insert(comp, 1000);
    }
    Character {
        name: "Alba".into(),
        book: Arc::new(Spellbook {
            catalogue: cat,
            known,
            formulas,
        }),
        skills,
        effects: Vec::new(),
        components,
        components_required: true,
        equipped: vec![
            Item {
                id: SWORD,
                name: "Iron Sword".into(),
                item_type: WEAPON_TYPE,
                mana: None,
                appraised: Some(read_now()),
                unenchantable: false,
            },
            Item {
                id: COAT,
                name: "Chainmail Coat".into(),
                item_type: ARMOR_TYPE,
                mana: None,
                appraised: Some(read_now()),
                unenchantable: false,
            },
        ],
        caster: Some(WAND),
        weapon: None,
        pack_casters: Vec::new(),
        stowed: Vec::new(),
        mana_sources: Vec::new(),
        mana: (500, 500),
        stance: Stance::Magic,
        fighting: false,
        busy: false,
        items_ready: true,
        ..Character::default()
    }
}

/// A world whose answers the sample gives.
#[derive(Debug)]
pub struct SampleWorld {
    pub policy: WorldPolicy,
    pub origin: PolicyOrigin,
    pub obs: Observation,
    next: u64,
    /// Every action sent, in order.
    pub sent: Vec<(ActionId, Action<Command>)>,
    outstanding: Vec<ActionId>,
    /// Lines shown to the player.
    pub told: Vec<String>,
    /// Each halt and each call for peace, in order.
    pub calls: Vec<&'static str>,
    /// Every request for Claude handed to the world, in order.
    pub claude_out: Vec<crate::ai::Outgoing>,
    /// Why the world can't send to Claude, when it can't.
    pub claude_refuses: Option<String>,
}

impl SampleWorld {
    /// A world with no published policy, nothing sent.
    #[must_use]
    pub fn new() -> Self {
        Self {
            policy: WorldPolicy::unpublished(),
            origin: PolicyOrigin::unpublished(),
            obs: Observation::default(),
            next: 0,
            sent: Vec::new(),
            outstanding: Vec::new(),
            told: Vec::new(),
            calls: Vec::new(),
            claude_out: Vec::new(),
            claude_refuses: None,
        }
    }

    /// The actions sent and not answered yet, oldest first.
    #[must_use]
    pub fn outstanding(&self) -> &[ActionId] {
        &self.outstanding
    }

    /// Take action `id` out of those waiting, to answer it later.
    pub fn hold(&mut self, id: ActionId) {
        self.outstanding.retain(|i| *i != id);
    }

    /// Answer action `id`.
    pub fn answer(&mut self, id: ActionId, r: Result<(), String>) {
        self.outstanding.retain(|i| *i != id);
        self.obs.answers.push((id, r));
    }
}

impl Default for SampleWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl World for SampleWorld {
    type Command = Command;

    fn policy(&self) -> &WorldPolicy {
        &self.policy
    }

    fn policy_origin(&self) -> &PolicyOrigin {
        &self.origin
    }

    fn observe(&mut self) -> Observation {
        let o = self.obs.clone();
        self.obs.answers.clear();
        self.obs.signals.clear();
        self.obs.tells.clear();
        self.obs.hazard_hits.clear();
        self.obs.kit_results.clear();
        self.obs.claude.clear();
        self.obs.journeys.clear();
        o
    }

    fn send(&mut self, action: &Action<Command>) -> Result<ActionId, String> {
        self.next += 1;
        let id = ActionId(self.next);
        self.sent.push((id, action.clone()));
        self.outstanding.push(id);
        Ok(id)
    }

    fn halt(&mut self) {
        self.calls.push("halt");
    }

    // The action stopped never answers.
    fn cancel(&mut self, id: ActionId) {
        self.outstanding.retain(|i| *i != id);
        self.calls.push("cancel");
    }

    fn peace(&mut self) {
        self.calls.push("peace");
    }

    fn unstick(&mut self) {
        self.calls.push("unstick");
    }

    fn go_to(&mut self, _: &Place) {
        self.calls.push("go_to");
    }

    fn recall(&mut self) -> bool {
        self.calls.push("recall");
        false
    }

    fn log_out(&mut self) {
        self.calls.push("log_out");
    }

    fn tell(&mut self, line: &str) {
        self.told.push(line.to_owned());
    }

    fn ask_claude(&mut self, request: &crate::ai::Outgoing) -> Result<(), String> {
        if let Some(why) = &self.claude_refuses {
            return Err(why.clone());
        }
        self.claude_out.push(request.clone());
        Ok(())
    }
}

/// The engine with Auto-Buff on a profile of `families`, over the sample character.
#[derive(Debug)]
pub struct Sample {
    pub clock: Arc<FakeClock>,
    pub world: SampleWorld,
    pub engine: Automation<SampleWorld>,
    pub character: Character,
}

impl Sample {
    /// Auto-Buff on, with a profile of `families` and `skill` in each school.
    #[must_use]
    pub fn new(families: &[&str], skill: u32) -> Self {
        let clock = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        let dyn_clock: Arc<dyn Clock> = clock.clone();
        let mut engine = Automation::new(dyn_clock, Settings::default(), Log::in_memory());
        engine.add(Box::new(AutoBuff::new(BuffSettings {
            profiles: vec![Profile {
                name: "Melee".into(),
                families: families.iter().map(|f| (*f).to_owned()).collect(),
            }],
            profile: "Melee".into(),
            ..BuffSettings::default()
        })));
        let mut s = Self {
            clock,
            world: SampleWorld::new(),
            engine,
            character: caster(catalogue(1800), skill),
        };
        s.set();
        let _ = s
            .engine
            .set_feature(&mut s.world, BotFeature::SelfBuff, true);
        s
    }

    /// The character as it stands, to the world.
    pub fn set(&mut self) {
        self.world.obs.character = Some(Arc::new(self.character.clone()));
    }

    /// Move the clock on `secs` and tick.
    pub fn after(&mut self, secs: f64) {
        self.clock.advance(Duration::from_secs_f64(secs));
        self.set();
        self.engine.tick(&mut self.world);
    }

    /// Every action out answered done, a self buff landing and a heal raising its vital as they
    /// do.
    pub fn serve(&mut self) {
        for id in std::mem::take(&mut self.world.outstanding) {
            let cmd = self
                .world
                .sent
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, a)| a.body.clone());
            if let Some(crate::Body::Command(c)) = &cmd {
                self.heal(c.clone());
            }
            if let Some(crate::Body::Command(Command::Cast {
                spell,
                target: None,
            })) = cmd
            {
                if !self.character.book.catalogue.spells.contains_key(&spell) {
                    self.world.obs.answers.push((id, Ok(())));
                    continue;
                }
                let sp = self.character.book.catalogue.spells[&spell].clone();
                self.character
                    .effects
                    .retain(|e| e.category != sp.family.category);
                self.character.effects.push(Effect {
                    spell,
                    category: sp.family.category,
                    difficulty: sp.difficulty,
                    left: sp.duration,
                    source: None,
                });
            }
            self.world.obs.answers.push((id, Ok(())));
        }
    }

    /// Auto-Heal alone on, over the sample healer with `life` in each school and `healing` in
    /// Healing (untrained at 0).
    #[must_use]
    pub fn healing(life: u32, healing: u32) -> Self {
        let mut s = Self::new(&["Strength Self"], life);
        let _ = s
            .engine
            .set_feature(&mut s.world, BotFeature::SelfBuff, false);
        s.with_heal(healing)
    }

    /// Auto-Heal on as well, over the sample healer with `healing` in Healing.
    #[must_use]
    pub fn with_heal(mut self, healing: u32) -> Self {
        let skill = self.character.skill(School::Life.skill()).current;
        self.character = healer(skill, healing);
        self.engine
            .add(Box::new(AutoHeal::new(HealSettings::default())));
        self.set();
        let _ = self
            .engine
            .set_feature(&mut self.world, BotFeature::Vitals, true);
        self
    }

    /// A heal the server carries out: a potion, food or kit raises its vital by its boost, a
    /// heal spell by the most it restores.
    fn heal(&mut self, c: Command) {
        let c_ = &mut self.character;
        let (vital, by) = match c {
            Command::Use(item) | Command::UseOn { item, target: ME } => {
                match c_.restoratives.iter().find(|r| r.id == item) {
                    Some(r) => (r.vital, r.boost.unwrap_or(0)),
                    None => return,
                }
            }
            Command::Cast {
                spell,
                target: None,
            } => match c_.book.catalogue.vital_spells.get(&spell).map(|s| s.effect) {
                Some(VitalEffect::Restore { vital, high, .. }) => (Some(vital), high),
                _ => return,
            },
            _ => return,
        };
        let v = match vital {
            Some(Vital::Health) => &mut c_.health,
            Some(Vital::Stamina) => &mut c_.stamina,
            Some(Vital::Mana) => &mut c_.mana,
            None => return,
        };
        v.0 = (v.0 + by).min(v.1);
    }

    #[must_use]
    pub fn status(&self) -> Status {
        self.engine.status()
    }
}
