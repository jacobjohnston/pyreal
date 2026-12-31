//! What the client knows of the character, for the activities that cast and use items: the era's
//! spells by family, the spells it knows, its skills, the buffs on it, its components and the
//! items it wears.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use crate::command::Command;
use crate::heal::{Debuff, DispelSpell, KitRules, Restorative, Vital, VitalEffect, VitalSpell};

/// A school of magic, as the spell table numbers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum School {
    War,
    Life,
    Item,
    Creature,
    Void,
}

impl School {
    #[must_use]
    pub const fn from_table(n: u32) -> Option<Self> {
        match n {
            1 => Some(Self::War),
            2 => Some(Self::Life),
            3 => Some(Self::Item),
            4 => Some(Self::Creature),
            5 => Some(Self::Void),
            _ => None,
        }
    }

    /// The skill it is cast with, as the skill table numbers it.
    #[must_use]
    pub const fn skill(self) -> u32 {
        match self {
            Self::War => 0x22,
            Self::Life => 0x21,
            Self::Item => 0x20,
            Self::Creature => 0x1F,
            Self::Void => 0x2B,
        }
    }

    /// The skill's name.
    #[must_use]
    pub const fn skill_name(self) -> &'static str {
        match self {
            Self::War => "War Magic",
            Self::Life => "Life Magic",
            Self::Item => "Item Enchantment",
            Self::Creature => "Creature Enchantment",
            Self::Void => "Void Magic",
        }
    }
}

/// Where a spell lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Aim {
    /// On the caster.
    Caster,
    /// On an item the caster holds or wears.
    Item,
    /// On someone else.
    Other,
}

/// A spell family: the spell table's category, its school, where it lands, and its stem (the id
/// of its first spell), as a category can hold several families. Strength Self I to VII and the
/// Incantation of Strength Self are one family; Strength Other is another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FamilyKey {
    pub category: u32,
    pub school: School,
    pub aim: Aim,
    pub stem: u32,
}

/// One spell of the era's spell table that lasts (an enchantment).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spell {
    pub id: u32,
    pub name: String,
    pub family: FamilyKey,
    /// Its level, I to VIII, as the spell bar shows it.
    pub level: u32,
    /// The skill it asks for (the spell table's power).
    pub difficulty: u32,
    /// How long it lasts; `None` for one that does not run out.
    pub duration: Option<Duration>,
    /// The item types it can land on, for one aimed at an item.
    pub item_types: u32,
    pub mana: u32,
    /// The spell table's component loss in ten-thousandths: with each component's destruction
    /// modifier, how often a cast burns it.
    pub component_loss: u32,
    /// Cast on oneself it lands on every enchantable piece of armor worn, as its description says
    /// ("Target yourself to cast this spell on all of your equipped armor").
    pub on_all_armor: bool,
}

/// One family's spells and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Family {
    pub key: FamilyKey,
    /// Its name without a level ("Strength Self").
    pub name: String,
    /// Its spells' ids, easiest first.
    pub spells: Vec<u32>,
}

/// The era's lasting spells by family, read from the world's spell table, and its spell
/// components' names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalogue {
    pub spells: BTreeMap<u32, Spell>,
    pub families: BTreeMap<FamilyKey, Family>,
    /// Family names in lower case, with the names they also go by.
    names: BTreeMap<String, Vec<FamilyKey>>,
    /// The components' names by component id.
    pub components: BTreeMap<u32, String>,
    /// Each component's destruction modifier in ten-thousandths, by component id: 10000 for one
    /// that burns at the spell's full loss, less for one that lasts longer.
    pub burn: BTreeMap<u32, u32>,
    /// The Life Magic spells that restore a vital or move points between vitals, by id.
    pub vital_spells: BTreeMap<u32, VitalSpell>,
    /// The Life Magic spells that restore another character's vital, by id.
    pub other_vital_spells: BTreeMap<u32, VitalSpell>,
    /// The self dispels Cast Dispel Self casts, by id.
    pub dispels: BTreeMap<u32, DispelSpell>,
    /// The harmful spells that last on a character, which a dispel may take off, by id.
    pub debuffs: BTreeMap<u32, Debuff>,
    /// The ids in `spells` that are a fellowship's: in no family, so cast only in the place of
    /// a self buff.
    pub fellowship: BTreeSet<u32>,
}

/// A spell name without its level: "Strength Self VI" is "Strength Self", "Incantation of
/// Strength Self" is "Strength Self".
#[must_use]
pub fn base_name(name: &str) -> &str {
    let name = name.trim();
    let name = name.strip_prefix("Incantation of ").unwrap_or(name);
    match name.rsplit_once(' ') {
        Some((base, numeral))
            if !numeral.is_empty()
                && numeral.len() <= 4
                && numeral.chars().all(|c| matches!(c, 'I' | 'V' | 'X')) =>
        {
            base
        }
        _ => name,
    }
}

/// The family name here of one RynthAi keeps under another: it calls the bludgeon bane
/// "Bludgeoning Bane", the spells "Bludgeon Bane".
#[must_use]
pub fn buff_name(name: &str) -> &str {
    if name.trim().eq_ignore_ascii_case("Bludgeoning Bane") {
        "Bludgeon Bane"
    } else {
        name
    }
}

/// Whether two names are one buff family's.
#[must_use]
pub fn same_buff(a: &str, b: &str) -> bool {
    buff_name(a).eq_ignore_ascii_case(buff_name(b))
}

/// The names one family goes by in another era: the weapon buffs cast on a weapon became auras
/// cast on oneself.
fn aliases(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(inner) = name
        .strip_prefix("Aura of ")
        .and_then(|n| n.strip_suffix(" Self"))
    {
        out.push(inner.to_owned());
    }
    out
}

impl Catalogue {
    /// The catalogue of `spells` (the era's lasting spells) and the components' names.
    #[must_use]
    pub fn new(spells: Vec<Spell>, components: BTreeMap<u32, String>) -> Self {
        let mut c = Self {
            components,
            ..Self::default()
        };
        for s in spells {
            c.families
                .entry(s.family)
                .or_insert_with(|| Family {
                    key: s.family,
                    name: String::new(),
                    spells: Vec::new(),
                })
                .spells
                .push(s.id);
            c.spells.insert(s.id, s);
        }
        for f in c.families.values_mut() {
            let spells = &c.spells;
            f.spells
                .sort_by_key(|id| spells.get(id).map_or((0, *id), |s| (s.difficulty, *id)));
            // The name of its first numbered spell, else of its first spell.
            f.name = f
                .spells
                .iter()
                .filter_map(|id| spells.get(id))
                .find(|s| base_name(&s.name) != s.name.trim())
                .or_else(|| f.spells.first().and_then(|id| spells.get(id)))
                .map(|s| base_name(&s.name).to_owned())
                .unwrap_or_default();
        }
        for f in c.families.values() {
            let mut add = |n: &str| {
                let v = c.names.entry(n.to_lowercase()).or_default();
                if !v.contains(&f.key) {
                    v.push(f.key);
                }
            };
            add(&f.name);
            for a in aliases(&f.name) {
                add(&a);
            }
        }
        c
    }

    /// With each component's destruction modifier.
    #[must_use]
    pub fn with_burn(mut self, burn: BTreeMap<u32, u32>) -> Self {
        self.burn = burn;
        self
    }

    /// With the era's spells that restore a vital or move points between vitals.
    #[must_use]
    pub fn with_vital_spells(mut self, spells: Vec<VitalSpell>) -> Self {
        self.vital_spells = spells.into_iter().map(|s| (s.id, s)).collect();
        self
    }

    /// With the era's spells that restore another character's vital.
    #[must_use]
    pub fn with_other_vital_spells(mut self, spells: Vec<VitalSpell>) -> Self {
        self.other_vital_spells = spells.into_iter().map(|s| (s.id, s)).collect();
        self
    }

    /// With the era's self dispels.
    #[must_use]
    pub fn with_dispels(mut self, spells: Vec<DispelSpell>) -> Self {
        self.dispels = spells.into_iter().map(|s| (s.id, s)).collect();
        self
    }

    /// With the era's harmful spells that last on a character.
    #[must_use]
    pub fn with_debuffs(mut self, spells: Vec<Debuff>) -> Self {
        self.debuffs = spells.into_iter().map(|s| (s.id, s)).collect();
        self
    }

    /// With the era's lasting spells that reach a whole fellowship.
    #[must_use]
    pub fn with_fellowship_spells(mut self, spells: Vec<Spell>) -> Self {
        for s in spells {
            self.fellowship.insert(s.id);
            self.spells.insert(s.id, s);
        }
        self
    }

    /// The families a name names, in this era: "Strength Self", or "Blood Drinker" for the
    /// weapon's buff in one era and the aura in another.
    #[must_use]
    pub fn family_named(&self, name: &str) -> Vec<FamilyKey> {
        let key = buff_name(base_name(name)).to_lowercase();
        self.names.get(&key).cloned().unwrap_or_default()
    }

    #[must_use]
    pub fn family(&self, key: &FamilyKey) -> Option<&Family> {
        self.families.get(key)
    }

    /// A component's name, or a plain description of it.
    #[must_use]
    pub fn component_name(&self, id: u32) -> String {
        self.components
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("component {id}"))
    }
}

/// The spells the character knows, with the components each needs as this account casts it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spellbook {
    pub catalogue: Arc<Catalogue>,
    pub known: BTreeSet<u32>,
    /// The components each known spell takes, by component id (one entry each time it is used).
    pub formulas: BTreeMap<u32, Vec<u32>>,
}

impl Spellbook {
    #[must_use]
    pub fn knows(&self, spell: u32) -> bool {
        self.known.contains(&spell)
    }
}

/// One of the character's skills.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Skill {
    /// Its name in this era ("Axe", "Heavy Weapons").
    pub name: String,
    /// Its value with the buffs on it.
    pub current: u32,
    pub trained: bool,
}

/// A buff on the character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    pub spell: u32,
    pub category: u32,
    /// The spell table's power of the spell.
    pub difficulty: u32,
    /// Time left; `None` for one that does not run out.
    pub left: Option<Duration>,
    /// The worn item that casts it on the character, for an item's own spell; none for one cast.
    pub source: Option<u32>,
}

/// A spell on an item, as an appraisal of the item tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemSpell {
    pub spell: u32,
    pub category: u32,
    /// The spell table's power of the spell.
    pub difficulty: u32,
}

/// What the last appraisal of an item said is on it: the enchantments on it and, while it is
/// worn, its own spells. It gives no time left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appraised {
    pub spells: Vec<ItemSpell>,
    /// How long ago the appraisal came.
    pub ago: Duration,
}

/// An item the character wears or holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: u32,
    pub name: String,
    /// The item's type bits.
    pub item_type: u32,
    /// Its mana and the most it holds, as last appraised.
    pub mana: Option<(u32, u32)>,
    /// What is on it, once it has been appraised.
    pub appraised: Option<Appraised>,
    /// Its appraisal says Unenchantable: no spell can be cast on it.
    pub unenchantable: bool,
    /// The slots it is worn in (the equip location bits); 0 when it is not worn.
    pub worn: u32,
}

/// A mana stone or charge in the pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaSource {
    pub id: u32,
    pub name: String,
    /// The mana it holds, when known.
    pub mana: Option<u32>,
}

/// The character's stance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stance {
    #[default]
    Peace,
    Melee,
    Missile,
    Magic,
}

/// What the client knows of the character this tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Character {
    pub name: String,
    /// The character's object id.
    pub id: u32,
    pub book: Arc<Spellbook>,
    /// Skills by the skill table's number.
    pub skills: BTreeMap<u32, Skill>,
    /// The buffs on the character.
    pub effects: Vec<Effect>,
    /// Components carried, by component id.
    pub components: BTreeMap<u32, u32>,
    /// Whether this world asks for components at all.
    pub components_required: bool,
    pub equipped: Vec<Item>,
    /// The caster held, if any.
    pub caster: Option<u32>,
    /// The weapon in the main hand, if any (put away to hold a caster).
    pub weapon: Option<u32>,
    /// The shield or second weapon in the off hand, if any (put away to hold a caster too).
    pub off_hand: Option<u32>,
    /// Casters in the pack.
    pub pack_casters: Vec<u32>,
    /// Weapons and shields in the pack: those put away to hold a caster are still buffed.
    pub stowed: Vec<Item>,
    pub mana_sources: Vec<ManaSource>,
    /// Mana and the most it can be.
    pub mana: (u32, u32),
    /// Health and the most it can be.
    pub health: (u32, u32),
    /// Stamina and the most it can be.
    pub stamina: (u32, u32),
    /// The ranks of Archmage's Endurance, each a fifth longer for every spell cast.
    pub endurance: u32,
    /// The seconds this character has played, when known: what a buff on an item runs down by.
    pub played: Option<u64>,
    /// The skills specialized, by the skill table's number.
    pub specialized: BTreeSet<u32>,
    /// Healing kits, potions and food in the pack.
    pub restoratives: Vec<Restorative>,
    /// How this world's era works out a healing kit's chance.
    pub kit_rules: KitRules,
    pub stance: Stance,
    /// The character is fighting or was hurt lately.
    pub fighting: bool,
    /// The client is still finishing an action (a cast, a use).
    pub busy: bool,
    /// The character's body is playing a motion (a swing, a step).
    pub animating: bool,
    /// The player, not automation, cast a spell in the last few seconds.
    pub cast_lately: bool,
    /// The client is ready for an item to be used or moved: no attack swing and no other item
    /// request under way. The stance does not matter.
    pub items_ready: bool,
    /// What the character has to fight with; none when that isn't known.
    pub arms: Option<Arms>,
    /// The buff items in the pack ([`crate::buff::BUFF_ITEMS`]).
    pub buff_items: Vec<crate::buff::BuffItem>,
    /// The Cooking Pot, dried rations and field rations in the pack, by id, name and stack
    /// count, to cook field rations with.
    pub ration_items: Vec<(u32, String, u32)>,
    /// The dispel items in the pack: [`crate::heal::DISPEL_ITEMS`], and any other whose use
    /// takes only harmful spells off. By id and name.
    pub dispel_items: Vec<(u32, String)>,
    /// The character is in a fellowship.
    pub in_fellowship: bool,
    /// An appraisal has told a spell cast on an item. A GDLE server's never do, so there one
    /// without the spell says nothing of whether it is still on.
    pub reads_tell_casts: bool,
}

/// The kinds of weapon a character has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Arms {
    /// A melee or missile weapon in hand, or carried and listed to fight with.
    pub physical: bool,
    /// A wand, staff or orb in hand or carried.
    pub caster: bool,
}

/// A weapon of either kind, in the item type.
const WEAPON_TYPES: u32 = 0x0000_0101;
/// Tries at putting one item back in hand before it is left in the pack.
pub(crate) const PUT_BACK_TRIES: u32 = 3;
/// How long after a put back that failed the next try waits.
pub(crate) const PUT_BACK_WAIT: Duration = Duration::from_secs(2);

/// The server's refusal of an item the character's skill is too low to wield.
pub(crate) const SKILL_TOO_LOW: u32 = 0x0468;
/// Failed wields before a caster is left out, as RynthAi's `WandWieldFailMax`.
const WIELD_FAILS: u32 = 2;

/// The casters of the pack a wield failed for: how many times on end, and until when one is left
/// out.
#[derive(Debug, Clone, Default)]
pub(crate) struct BadCasters(BTreeMap<u32, (u32, Option<Duration>)>);

impl BadCasters {
    /// A wield of `id` failed, for good or not: whether it is left out for `rest` now.
    pub fn failed(&mut self, id: u32, now: Duration, for_good: bool, rest: Duration) -> bool {
        let (n, until) = self.0.entry(id).or_default();
        *n += 1;
        if *n < WIELD_FAILS && !for_good {
            return false;
        }
        (*n, *until) = (0, Some(now + rest));
        true
    }

    /// `id` went in hand.
    pub fn held(&mut self, id: u32) {
        self.0.remove(&id);
    }

    pub fn out(&self, id: u32, now: Duration) -> bool {
        self.0
            .get(&id)
            .is_some_and(|(_, until)| until.is_some_and(|t| now < t))
    }
}

/// What was in the hands when a caster was taken up from the pack, to be put back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Hands {
    pub main: Option<u32>,
    pub off: Option<u32>,
}

impl Hands {
    /// Remembers what `c` holds now. A hand that is empty keeps what was remembered of it.
    pub fn take(&mut self, c: &Character) {
        self.main = c.weapon.or(self.main);
        self.off = c.off_hand.or(self.off);
    }

    pub fn ids(self) -> impl Iterator<Item = u32> {
        self.main.into_iter().chain(self.off)
    }

    /// The next item to go back and the command that puts it where it was: the main hand first,
    /// as a second weapon goes only beside one. `None` once each is held again.
    pub fn next_back(self, c: &Character) -> Option<(u32, Command)> {
        if let Some(w) = self.main.filter(|w| c.weapon != Some(*w)) {
            return Some((w, Command::Wield(w)));
        }
        let o = self.off.filter(|o| c.off_hand != Some(*o))?;
        // A shield has one place to go; a second weapon must be told which hand.
        let weapon = c.item(o).is_some_and(|i| i.item_type & WEAPON_TYPES != 0);
        Some((
            o,
            if weapon {
                Command::WieldOff(o)
            } else {
                Command::Wield(o)
            },
        ))
    }

    /// `id` is back in hand, or is not going back.
    pub fn forget(&mut self, id: u32) {
        self.main = self.main.filter(|w| *w != id);
        self.off = self.off.filter(|o| *o != id);
    }
}

impl Character {
    /// How long a spell of `duration` lasts cast by this character.
    #[must_use]
    pub fn lasts(&self, duration: Option<Duration>) -> Option<Duration> {
        duration.map(|d| d * (5 + self.endurance.min(5)) / 5)
    }

    #[must_use]
    pub fn skill(&self, id: u32) -> Skill {
        self.skills.get(&id).cloned().unwrap_or_default()
    }

    /// The buff on the character in `category`: the strongest one, with its time left.
    #[must_use]
    pub fn effect_in(&self, category: u32) -> Option<&Effect> {
        self.effects
            .iter()
            .filter(|e| e.category == category)
            .max_by_key(|e| (e.difficulty, e.left.unwrap_or(Duration::MAX)))
    }

    /// [`Self::effect_in`] leaving out what an item gives for as long as it is worn.
    #[must_use]
    pub fn cast_effect_in(&self, category: u32) -> Option<&Effect> {
        self.effects
            .iter()
            .filter(|e| e.category == category && !(e.source.is_some() && e.left.is_none()))
            .max_by_key(|e| (e.difficulty, e.left.unwrap_or(Duration::MAX)))
    }

    #[must_use]
    pub fn item(&self, id: u32) -> Option<&Item> {
        self.equipped
            .iter()
            .chain(&self.stowed)
            .find(|i| i.id == id)
    }

    /// Whether the character lies dead: no health of its most.
    #[must_use]
    pub const fn dead(&self) -> bool {
        self.health.1 > 0 && self.health.0 == 0
    }

    /// The best Stamina to Mana the character can cast now: the hardest its Life Magic reaches,
    /// else the easiest, of those it knows and has the components for.
    #[must_use]
    pub fn stamina_to_mana(&self) -> Option<&VitalSpell> {
        let life = self.skill(School::Life.skill());
        if !life.trained {
            return None;
        }
        let mut known: Vec<&VitalSpell> = self
            .book
            .catalogue
            .vital_spells
            .values()
            .filter(|sp| {
                matches!(
                    sp.effect,
                    VitalEffect::Move {
                        from: Vital::Stamina,
                        to: Vital::Mana,
                        ..
                    }
                ) && self.book.knows(sp.id)
                    && crate::components::lacking(self, sp.id).is_none()
            })
            .collect();
        known.sort_by_key(|sp| (sp.difficulty, sp.id));
        known
            .iter()
            .rev()
            .find(|sp| life.current >= sp.difficulty)
            .or_else(|| known.first())
            .copied()
    }

    /// The mana kept for Stamina to Mana, as RynthAi's: 1.5 times what the best one costs, at
    /// most halfway from its cost to the most mana. It is 0 with none to cast or when it costs
    /// the most mana or more.
    #[must_use]
    pub fn mana_reserve(&self) -> u32 {
        let most = self.mana.1;
        match self.stamina_to_mana().map(|sp| sp.mana) {
            Some(cost) if cost > 0 && most > cost => {
                (cost * 3).div_ceil(2).min(cost + (most - cost) / 2)
            }
            _ => 0,
        }
    }

    /// Whether a cast of `cost` mana can't be paid, or would leave mana under the reserve; never
    /// while the mana isn't known.
    #[must_use]
    pub fn spends_reserve(&self, cost: u32) -> bool {
        let cur = self.mana.0;
        self.mana.1 > 0 && (cur < cost || cur - cost < self.mana_reserve())
    }
}
