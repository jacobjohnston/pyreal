//! Auto-Buff: keeps the character's own buffs up from a profile of spell families, each at the
//! best level it casts reliably in this world's era, and Recharge Items keeps its worn items'
//! mana up from stones and charges.
//!
//! The profile's families are cast in pyramid order (the buffs that raise the casting skills
//! first, so the rest are cast at the levels the raised skills reach), each again a set time
//! before it runs out, or earlier while the character is idle. What can't be cast is skipped with
//! the reason, and the components a round needs are counted before it starts.
//!
//! Buffs go in a fight as RynthAi's BuffManager.BuffsWaitForFight has them: no new cast starts
//! while health is under Heal At, and with Recast dispelled buffs in a fight off a fight with only
//! gone buffs due waits for its end. The early top up before a buff's time is only for quiet
//! moments. Buffs go ahead of looting, as RynthAi's arbiter puts Buffing first. A cast that would
//! leave mana under the reserve for Stamina to Mana waits up to a minute for a refill first.
//!
//! Worn items are read beside the turn, one every few seconds at most and none in a fight: each
//! one's mana every 10 minutes, and what is on an item before a buff goes on it. A read never
//! takes the turn.
//!
//! Recharge Items is RynthAi's ManaStoneManager refilling worn gear. A charged stone or a Mana
//! Charge is used on the character, which refills every worn item at once. A stone is never used
//! on an item, since an empty stone would drain it. The ordinary stones and the charges are used,
//! a special stone only where the Items list names it, and an Eternal Mana Charge first. A stone
//! is used only once its charge is read and is more than nothing. A Mana Charge needs no read. With
//! the macro off it goes on while Auto-Buff and Auto-Heal are both off, as RynthAi's Mana tap with
//! macro off has it.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature, LogCat};

use crate::action::{Action, ActionKind};
use crate::activity::{
    Activity, After, Answer, BuffRun, Priority, Report, Signal, Step, View, Want,
};
use crate::character::{
    same_buff, Aim, Arms, BadCasters, Character, Effect, FamilyKey, Hands, Skill, Spell, Stance,
    PUT_BACK_TRIES, PUT_BACK_WAIT,
};
use crate::clock::Budget;
use crate::command::Command;
use crate::components::{self, Cast};
use crate::levels::SpellLevels;

/// The built-in profile's name: the buffs for this character's own skills.
pub const STANDARD: &str = "Standard";

/// A profile: the families it keeps up, by name, in the player's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// Families by name; empty for [`STANDARD`], which is worked out from the character.
    pub families: Vec<String>,
}

/// Recharge Items: refill a worn item's mana from a stone or charge when it is under a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recharge {
    pub on: bool,
    /// Refill an item when its mana is under this percent of its most.
    pub below_percent: u32,
    /// What to refill from, by name (a name contains one of these), first first.
    pub sources: Vec<String>,
    /// How often a worn item's mana is read again, beside the turn.
    pub read_every: Duration,
    /// Refill with the macro off too, while Auto-Buff and Auto-Heal are both off (the Rynth
    /// looter's `rynth_mana_tap_macro_off`, RynthAi's Mana tap with macro off).
    pub macro_off: bool,
}

impl Default for Recharge {
    fn default() -> Self {
        Self {
            on: true,
            below_percent: 25,
            sources: vec!["Mana Charge".into(), "Mana Stone".into()],
            read_every: Duration::from_secs(600),
            macro_off: false,
        }
    }
}

/// Auto-Buff's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuffSettings {
    /// The player's own profiles; [`STANDARD`] is always there besides them.
    pub profiles: Vec<Profile>,
    /// The profile in use.
    pub profile: String,
    /// Cast a buff again this long before it runs out.
    pub rebuff_before: Duration,
    /// And this long before, while the character isn't fighting.
    pub idle_top_up: Duration,
    /// Once a round is due, what has less than this left goes in it too (zero: only what is
    /// due). Never more than two thirds of a spell's time.
    pub refresh_under: Duration,
    /// How far the character's skill must be over a spell's difficulty to cast it reliably, where
    /// [`Self::levels`] is none: casting for others.
    pub skill_margin: u32,
    /// The skill each spell level asks for, on the character's own buffs.
    pub levels: Option<SpellLevels>,
    /// The highest level cast; none for every level.
    pub max_level: Option<u32>,
    /// Buff the weapon, caster and armour worn.
    pub items: bool,
    /// Cast a buff even where a worn item's own spell gives it for as long as it is worn.
    pub cast_over_item_buffs: bool,
    /// Hold a caster from the pack to cast, and put the weapon back after.
    pub swap_to_caster: bool,
    /// Buff with the best melee-defense wand: the pack caster taken out is the one with the most
    /// melee defense, then the usual order (RynthAi's `BuffWandPrefersDefense`).
    pub wand_defense: bool,
    pub recharge: Recharge,
    /// Families cast besides the profile's, by name.
    pub extra: Vec<String>,
    /// Families never cast, by name.
    pub skip: Vec<String>,
    /// Items named for item buffs: which buffs each takes, or none.
    pub buffed: Vec<BuffedItem>,
    /// Cast a dispelled buff again at once, a fight or not.
    pub recast_dispelled: bool,
    /// Leave out of the [`STANDARD`] profile the weapon buffs the character has nothing for.
    pub skip_unusable: bool,
    /// The least time between two buff casts.
    pub cast_interval: Duration,
    /// The longest any cast may stay unanswered before the engine breaks it; zero breaks none.
    pub stuck_cast_break: Duration,
    /// Use the [`BUFF_ITEMS`] carried while their buff isn't on.
    pub use_items: bool,
    /// In a fellowship, cast a buff's fellowship version in the place of the self buff.
    pub fellowship: bool,
    /// Cook field rations with the Cooking Pot while fewer than this are carried (RynthAi's
    /// Make Field Rations Below); 0 cooks none.
    pub make_rations_below: u32,
}

/// An item named for item buffs, by its name or object id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuffedItem {
    pub name: Option<String>,
    pub id: Option<u32>,
    /// The item buffs it takes, by family; empty with `never` for none.
    pub families: Vec<String>,
    pub never: bool,
}

impl BuffedItem {
    /// Whether this names the worn item `it`.
    #[must_use]
    pub fn names(&self, it: &crate::Item) -> bool {
        self.id == Some(it.id)
            || self
                .name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(&it.name))
    }
}

/// Marks the item named `name` in `rows` never buffed (`never`), or takes the mark off. A row
/// naming its buffs is left as it is when the mark comes off; a marked row of that name goes.
pub fn set_never(rows: &mut Vec<BuffedItem>, name: &str, never: bool) {
    let named = |r: &BuffedItem| {
        r.name
            .as_deref()
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
    };
    if never {
        match rows.iter_mut().find(|r| named(r)) {
            Some(r) => {
                r.never = true;
                r.families.clear();
            }
            None => rows.push(BuffedItem {
                name: Some(name.to_owned()),
                never: true,
                ..BuffedItem::default()
            }),
        }
    } else {
        rows.retain(|r| !(named(r) && r.never));
    }
}

impl Default for BuffSettings {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            profile: STANDARD.to_owned(),
            rebuff_before: Duration::from_secs(300),
            idle_top_up: Duration::from_secs(900),
            refresh_under: Duration::from_secs(1200),
            skill_margin: 20,
            levels: Some(SpellLevels::default()),
            max_level: None,
            items: true,
            cast_over_item_buffs: false,
            swap_to_caster: true,
            wand_defense: false,
            recharge: Recharge::default(),
            extra: Vec::new(),
            skip: Vec::new(),
            buffed: Vec::new(),
            recast_dispelled: true,
            skip_unusable: true,
            cast_interval: Duration::from_millis(400),
            stuck_cast_break: crate::stuck_cast::BREAK_AFTER,
            use_items: true,
            fellowship: false,
            make_rations_below: 5,
        }
    }
}

/// What the Out of components window says is done about a buff.
const LOWER: &str = "Auto-Buff casts a lower level of it instead.";
const LEFT_OUT: &str = "Auto-Buff skips it until you carry more.";

/// How the line for a component none is left of begins.
const RAN_OUT: &str = "You have run out of";

/// Why no buff is cast with nothing to cast from.
const NO_CASTER: &str =
    "Auto-Buff needs a wand, staff or orb to cast, and none is held or in the pack.";
/// The Cooking Pot and the dried rations it cooks from, and the field rations they make.
const COOKING_POT: &str = "Cooking Pot";
/// The least time between two cooks.
const RATION_EVERY: Duration = Duration::from_secs(6);
/// Cooks in a row that didn't raise the count before cooking rests, and for how long.
const RATION_TRIES: u32 = 3;
const RATION_REST: Duration = Duration::from_secs(600);

/// Whether an item named `name` counts for cooking field rations: the pot, dried or field rations.
#[must_use]
pub fn is_ration_item(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "cooking pot" || n.ends_with("dried rations") || n.ends_with("field rations")
}

/// What to cook field rations with: the Cooking Pot, the dried rations, and how many field
/// rations of that kind are carried. Elaborate from Elaborate Dried Rations when there are any,
/// else Simple from Simple ones; an Infinite stack goes before one that runs out. As RynthAi's
/// TryMakeRations.
#[must_use]
pub fn ration_plan(c: &Character) -> Option<(u32, u32, u32)> {
    let (mut pot, mut elaborate_dried, mut simple_dried) = (None, None, None);
    let (mut elaborate, mut simple) = (0, 0);
    let ends = |n: &str, end: &str| {
        n.len() >= end.len() && n[n.len() - end.len()..].eq_ignore_ascii_case(end)
    };
    let infinite = |n: &str| n.len() >= 8 && n[..8].eq_ignore_ascii_case("Infinite");
    for (id, name, count) in &c.ration_items {
        let n = name.as_str();
        let count = (*count).max(1);
        if n.eq_ignore_ascii_case(COOKING_POT) {
            pot = Some(*id);
        } else if ends(n, "Elaborate Dried Rations") {
            if elaborate_dried.is_none() || infinite(n) {
                elaborate_dried = Some(*id);
            }
        } else if ends(n, "Simple Dried Rations") {
            if simple_dried.is_none() || infinite(n) {
                simple_dried = Some(*id);
            }
        } else if n.eq_ignore_ascii_case("Elaborate Field Rations") {
            elaborate += count;
        } else if n.eq_ignore_ascii_case("Simple Field Rations") {
            simple += count;
        }
    }
    let pot = pot?;
    match (elaborate_dried, simple_dried) {
        (Some(d), _) => Some((pot, d, elaborate)),
        (None, Some(d)) => Some((pot, d, simple)),
        (None, None) => None,
    }
}

/// The items used for their buff, and the spells that mean it is on: either Benediction counts
/// for both. RynthAi's built in list.
pub const BUFF_ITEMS: [(&str, &[u32]); 5] = [
    ("Asheron's Benediction", &[3810, 4024]),
    ("Asheron's Lesser Benediction", &[3810, 4024]),
    ("Blackmoor's Favor", &[3811]),
    (THORSTENS_BENEDICTION, &[3208]),
    (NUHMUDIRAS_BENEDICTION, &[3206]),
];

/// Items servers add themselves: the spell the one carried casts counts over the one listed here
/// (Nuhmudira's is RynthAi's guess).
const THORSTENS_BENEDICTION: &str = "Thorsten's Lesser Benediction";
const NUHMUDIRAS_BENEDICTION: &str = "Nuhmudira's Lesser Benediction";

/// A buff item in the pack.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct BuffItem {
    pub id: u32,
    pub name: String,
    /// The spells the item says it casts, empty where it doesn't say.
    pub casts: Vec<u32>,
}

impl BuffItem {
    /// The spells that mean its buff is on, of those `listed` for its name.
    fn buffs<'a>(&'a self, listed: &'a [u32], c: &Character) -> Vec<u32> {
        let own = [THORSTENS_BENEDICTION, NUHMUDIRAS_BENEDICTION]
            .iter()
            .any(|n| n.eq_ignore_ascii_case(&self.name));
        // A spell with no time to run (a heal) never shows as one on the character.
        let lasts = |id: &&u32| {
            let sp = c.book.catalogue.spells.get(*id);
            sp.is_none_or(|sp| sp.duration.is_some())
        };
        let read: Vec<u32> = self.casts.iter().filter(lasts).copied().collect();
        if own && !read.is_empty() {
            read
        } else {
            listed.to_vec()
        }
    }
}

/// The least time between two uses of a buff item.
const ITEM_EVERY: Duration = Duration::from_secs(3);
/// The same item is not used again this soon, so its buff has time to show.
const ITEM_AGAIN: Duration = Duration::from_secs(15);
/// Uses whose buff never showed before an item is rested, and for how long.
const ITEM_TRIES: u32 = 2;
const ITEM_REST: Duration = Duration::from_secs(600);
/// A buff gone with more than this left to run was dispelled.
const DISPELLED_WITH: Duration = Duration::from_secs(5);

/// What is known of one buff item's use.
#[derive(Debug, Clone, Copy, Default)]
struct Used {
    at: Option<Duration>,
    /// Uses in a row whose buff hasn't shown.
    unshown: u32,
    rest_until: Duration,
}

/// Why the [`STANDARD`] profile leaves the weapon buff `name` out for `arms`; none for one it
/// casts.
fn no_use_for(arms: Arms, name: &str) -> Option<&'static str> {
    let is = |names: &[&str]| names.iter().any(|n| name.eq_ignore_ascii_case(n));
    if is(&["Blood Drinker", "Heart Seeker", "Swift Killer"]) {
        (!arms.physical).then_some("with no melee or missile weapon")
    } else if is(&["Spirit Drinker", "Hermetic Link"]) {
        (!arms.caster).then_some("with no wand, staff or orb")
    } else if is(&["Defender"]) {
        (!arms.physical && !arms.caster).then_some("with no weapon, wand, staff or orb")
    } else {
        None
    }
}

/// The buffs left out because the character can't use them, one line for each reason.
#[must_use]
pub fn left_out(c: &Character, s: &BuffSettings) -> Vec<String> {
    if !s.chosen().families.is_empty() {
        return vec![
            "Your buff profile casts what it lists, so nothing is left out for you.".to_owned(),
        ];
    }
    let cat = &c.book.catalogue;
    let mut groups: Vec<(&'static str, Vec<String>)> = Vec::new();
    let mut add = |why: &'static str, name: &str| {
        let name = name.strip_suffix(" Self").unwrap_or(name);
        let name = name.strip_suffix(" Mastery").unwrap_or(name).to_owned();
        match groups.iter_mut().find(|(w, _)| *w == why) {
            Some((_, names)) if !names.contains(&name) => names.push(name),
            Some(_) => {}
            None => groups.push((why, vec![name])),
        }
    };
    for skill in c.skills.values().filter(|s| !s.trained) {
        if let Some(n) = skill_buff_names(&skill.name)
            .into_iter()
            .find(|n| !cat.family_named(n).is_empty())
        {
            // The defenses are cast trained or not.
            if !CREATURE.iter().any(|d| d.eq_ignore_ascii_case(&n)) {
                add("for skills you haven't trained", &n);
            }
        }
    }
    if let (true, true, Some(arms)) = (s.skip_unusable, s.items, c.arms) {
        for n in ITEM_BUFFS {
            if let Some(why) = no_use_for(arms, n) {
                if !cat.family_named(n).is_empty() && !s.extra.iter().any(|e| same_buff(e, n)) {
                    add(why, n);
                }
            }
        }
    }
    if groups.is_empty() {
        return vec!["No buff is left out.".to_owned()];
    }
    groups
        .into_iter()
        .map(|(why, mut names)| {
            let more = names.len().saturating_sub(5);
            names.truncate(5);
            let mut list = names.join(", ");
            if more > 0 {
                list = format!("{list} and {more} more");
            }
            format!("Left out {why}: {list}.")
        })
        .collect()
}

impl BuffSettings {
    /// The profile in use; [`STANDARD`] when the name is not one of the player's.
    #[must_use]
    pub fn chosen(&self) -> Profile {
        self.profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(&self.profile))
            .cloned()
            .unwrap_or_else(|| Profile {
                name: STANDARD.to_owned(),
                families: Vec::new(),
            })
    }

    /// The profiles to choose from: the player's, then [`STANDARD`].
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.profiles.iter().map(|p| p.name.clone()).collect();
        if !v.iter().any(|n| n.eq_ignore_ascii_case(STANDARD)) {
            v.push(STANDARD.to_owned());
        }
        v
    }
}

/// Cast first, in this order: the buffs that raise the casting skills and then the one that
/// makes every cast after it cheaper, so the buffs after them are cast at the levels the raised
/// skills reach. Mana Conversion's comes after Focus and Willpower, which raise its skill too.
/// RynthAi's built-in list starts the same way.
pub const PYRAMID: [&str; 5] = [
    "Creature Enchantment Mastery Self",
    "Focus Self",
    "Willpower Self",
    "Life Magic Mastery Self",
    "Mana Conversion Mastery Self",
];

/// The attributes after the pyramid's two, and the three defenses every character casts whether
/// or not it trained them, as RynthAi's.
pub const CREATURE: [&str; 7] = [
    "Strength Self",
    "Endurance Self",
    "Coordination Self",
    "Quickness Self",
    "Magic Resistance Self",
    "Invulnerability Self",
    "Impregnability Self",
];

/// The regeneration and protections, after the skills' buffs.
pub const LIFE: [&str; 11] = [
    "Regeneration Self",
    "Rejuvenation Self",
    "Mana Renewal Self",
    "Armor Self",
    "Acid Protection Self",
    "Fire Protection Self",
    "Cold Protection Self",
    "Lightning Protection Self",
    "Blade Protection Self",
    "Piercing Protection Self",
    "Bludgeoning Protection Self",
];

/// The buffs for worn items, last: a weapon's and a caster's, then armour's. In the last era the
/// weapon's are auras cast on oneself, under the same names with "Aura of".
pub const ITEM_BUFFS: [&str; 14] = [
    "Blood Drinker",
    "Hermetic Link",
    "Heart Seeker",
    "Spirit Drinker",
    "Swift Killer",
    "Defender",
    "Impenetrability",
    "Acid Bane",
    "Blade Bane",
    "Bludgeon Bane",
    "Flame Bane",
    "Frost Bane",
    "Lightning Bane",
    "Piercing Bane",
];

/// The order the trained skills' buffs are cast in, as RynthAi's table: weapons, then the other
/// skills, the magic schools last. An older era's names stand beside the newer ones, and a
/// skill not here comes after these.
const SKILL_ORDER: [&str; 47] = [
    "Axe",
    "Mace",
    "Spear",
    "Staff",
    "Sword",
    "Heavy Weapons",
    "Light Weapons",
    "Dagger",
    "Unarmed Combat",
    "Finesse Weapons",
    "Bow",
    "Crossbow",
    "Thrown Weapons",
    "Missile Weapons",
    "Two Handed Combat",
    "Shield",
    "Dual Wield",
    "Recklessness",
    "Sneak Attack",
    "Dirty Fighting",
    "Assess Creature",
    "Assess Person",
    "Arcane Lore",
    "Appraise Armor",
    "Armor Tinkering",
    "Appraise Item",
    "Item Tinkering",
    "Appraise Magic Item",
    "Magic Item Tinkering",
    "Appraise Weapon",
    "Weapon Tinkering",
    "Salvaging",
    "Run",
    "Jump",
    "Loyalty",
    "Leadership",
    "Deception",
    "Healing",
    "Lockpick",
    "Cooking",
    "Fletching",
    "Alchemy",
    "Item Enchantment",
    "War Magic",
    "Void Magic",
    "Summoning",
    "Creature Enchantment",
];

/// The item types an item buff lands on, by its name; `None` for one this table doesn't know
/// (any item the spell can take).
#[must_use]
pub fn item_buff_types(name: &str) -> Option<u32> {
    const WEAPON: u32 = 0x0000_0101;
    const CASTER: u32 = 0x0000_8000;
    const ARMOR: u32 = 0x0000_0002;
    let n = name.to_lowercase();
    Some(match n.as_str() {
        "blood drinker" | "swift killer" | "heart seeker" => WEAPON,
        "hermetic link" | "spirit drinker" => CASTER,
        "defender" => WEAPON | CASTER,
        "impenetrability" => ARMOR,
        _ if n.ends_with(" bane") => ARMOR,
        _ => return None,
    })
}

/// Worn armor slots, chest to lower legs (the equip location bits).
const ARMOR_SLOTS: u32 = 0x0000_7E00;

/// Whether `it` takes an item buff for `types`. A spell cast on oneself for all armor also
/// reaches clothing worn in an armor slot (a robe, a coat), as the server casts it.
fn takes_type(it: &crate::character::Item, types: u32, all_armor: bool) -> bool {
    const ARMOR: u32 = 0x0000_0002;
    const CLOTHING: u32 = 0x0000_0004;
    it.item_type & types != 0
        || (all_armor
            && types & ARMOR != 0
            && it.item_type & CLOTHING != 0
            && it.worn & ARMOR_SLOTS != 0)
}

/// The family names a skill's buff goes by, most likely first.
pub(crate) fn skill_buff_names(skill: &str) -> Vec<String> {
    let fixed: &[&str] = match skill {
        "Melee Defense" => &["Invulnerability Self"],
        "Missile Defense" => &["Impregnability Self"],
        "Magic Defense" => &["Magic Resistance Self"],
        "Arcane Lore" => &["Arcane Enlightenment Self"],
        "Run" => &["Sprint Self"],
        "Jump" => &["Jumping Mastery Self"],
        "Loyalty" => &["Fealty Self"],
        "Assess Creature" => &["Monster Attunement Self"],
        "Assess Person" => &["Person Attunement Self"],
        "Appraise Armor" | "Armor Tinkering" => {
            &["Armor Tinkering Expertise Self", "Armor Expertise Self"]
        }
        "Appraise Item" | "Item Tinkering" => {
            &["Item Tinkering Expertise Self", "Item Expertise Self"]
        }
        "Appraise Magic Item" | "Magic Item Tinkering" => &[
            "Magic Item Tinkering Expertise Self",
            "Magic Item Expertise Self",
        ],
        "Appraise Weapon" | "Weapon Tinkering" => {
            &["Weapon Tinkering Expertise Self", "Weapon Expertise Self"]
        }
        "Salvaging" => &["Arcanum Salvaging Self"],
        _ => &[],
    };
    let mut v: Vec<String> = fixed.iter().map(|s| (*s).to_owned()).collect();
    v.push(format!("{skill} Mastery Self"));
    if let Some(one) = skill.strip_suffix('s') {
        v.push(format!("{one} Mastery Self"));
    }
    v
}

/// The [`STANDARD`] profile's families for `c`, in RynthAi's built-in order: the
/// [`PYRAMID`] (its masteries for skills trained), the other attributes and the three defenses,
/// a buff for each other trained skill, the regeneration and protections, and the item buffs.
#[must_use]
pub fn standard_families(c: &Character, items: bool) -> Vec<String> {
    let cat = &c.book.catalogue;
    let mut trained: Vec<&Skill> = c.skills.values().filter(|s| s.trained).collect();
    // A stable sort keeps the skills not in the table in the order they are kept.
    trained.sort_by_key(|s| {
        SKILL_ORDER
            .iter()
            .position(|n| n.eq_ignore_ascii_case(&s.name))
            .unwrap_or(SKILL_ORDER.len())
    });
    let skills: Vec<String> = trained
        .iter()
        .filter_map(|s| {
            skill_buff_names(&s.name)
                .into_iter()
                .find(|n| !cat.family_named(n).is_empty())
        })
        .collect();
    let has = |v: &[String], n: &str| v.iter().any(|o| o.eq_ignore_ascii_case(n));
    let mut out: Vec<String> = PYRAMID
        .iter()
        .filter(|p| !p.ends_with(" Mastery Self") || has(&skills, p))
        .map(|s| (*s).to_owned())
        .collect();
    for n in CREATURE.iter().map(|s| (*s).to_owned()).chain(skills) {
        if !has(&out, &n) {
            out.push(n);
        }
    }
    out.extend(LIFE.iter().map(|s| (*s).to_owned()));
    if items {
        out.extend(ITEM_BUFFS.iter().map(|s| (*s).to_owned()));
    }
    out
}

/// One buff the profile wants: a family on the character or on a worn item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// The family's name in this era.
    pub name: String,
    pub family: FamilyKey,
    pub item: Option<u32>,
    /// Cast on the character, the armor pieces it lands on: an armor spell that lands on all
    /// equipped armor. Empty for any other.
    pub armor: Vec<u32>,
}

/// The buffs the profile wants of `c`, in pyramid order, and the names it gives that are no spell
/// in this world (none for [`STANDARD`], which leaves out what the era lacks).
#[must_use]
pub fn wanted(c: &Character, s: &BuffSettings) -> (Vec<Wanted>, Vec<String>) {
    let profile = s.chosen();
    let standard = profile.families.is_empty();
    let mut names = if standard {
        standard_families(c, s.items)
    } else {
        profile.families.clone()
    };
    for e in &s.extra {
        if !names.iter().any(|n| same_buff(n, e)) {
            names.push(e.clone());
        }
    }
    names.retain(|n| !s.skip.iter().any(|k| same_buff(k, n)));
    if let (true, true, Some(arms)) = (standard, s.skip_unusable, c.arms) {
        names.retain(|n| no_use_for(arms, n).is_none() || s.extra.iter().any(|e| same_buff(e, n)));
    }
    let cat = &c.book.catalogue;
    let mut out: Vec<Wanted> = Vec::new();
    let mut missing = Vec::new();
    let mut seen = BTreeSet::new();
    for n in &names {
        let keys = cat.family_named(n);
        if keys.is_empty() {
            if !standard || s.extra.iter().any(|e| e.eq_ignore_ascii_case(n)) {
                missing.push(n.clone());
            }
            continue;
        }
        // A name can hold the buff on oneself and the same buff on an item (or another): the
        // one that lands on the character or its items.
        let keys: Vec<FamilyKey> = keys.into_iter().filter(|k| k.aim != Aim::Other).collect();
        let Some(&key) = keys
            .iter()
            .find(|k| k.aim == Aim::Caster)
            .or_else(|| keys.first())
        else {
            continue;
        };
        if !seen.insert(key) {
            continue;
        }
        let name = cat
            .family(&key)
            .map_or_else(|| n.clone(), |f| f.name.clone());
        match key.aim {
            Aim::Caster => out.push(Wanted {
                name,
                family: key,
                item: None,
                armor: Vec::new(),
            }),
            Aim::Item => {
                if standard && !s.items {
                    continue;
                }
                let types = item_buff_types(base_of(&name))
                    .or_else(|| {
                        cat.family(&key)
                            .and_then(|f| f.spells.first())
                            .and_then(|id| cat.spells.get(id))
                            .map(|sp| sp.item_types)
                    })
                    .unwrap_or(0);
                // Cast on oneself in this era, it lands on every enchantable piece of armor.
                let all_armor = cat.family(&key).is_some_and(|f| {
                    f.spells
                        .iter()
                        .filter_map(|id| cat.spells.get(id))
                        .any(|sp| sp.on_all_armor)
                });
                let pieces: Vec<u32> = c
                    .equipped
                    .iter()
                    .filter(|it| {
                        // An item named for item buffs takes only those it names.
                        let named = s.buffed.iter().find(|b| b.names(it));
                        let takes = named.is_none_or(|b| {
                            !b.never
                                && (b.families.is_empty()
                                    || b.families
                                        .iter()
                                        .any(|f| same_buff(f, n) || same_buff(f, &name)))
                        });
                        takes_type(it, types, all_armor) && takes && !it.unenchantable
                    })
                    .map(|it| it.id)
                    .collect();
                // One cast on oneself reaches what is worn: a piece put away for the caster
                // takes its own.
                let (worn, alone): (Vec<u32>, Vec<u32>) = pieces
                    .into_iter()
                    .partition(|id| all_armor && !c.stowed.iter().any(|it| it.id == *id));
                if !worn.is_empty() {
                    out.push(Wanted {
                        name: name.clone(),
                        family: key,
                        item: None,
                        armor: worn,
                    });
                }
                {
                    for id in alone {
                        out.push(Wanted {
                            name: name.clone(),
                            family: key,
                            item: Some(id),
                            armor: Vec::new(),
                        });
                    }
                }
            }
            Aim::Other => {}
        }
    }
    let rank = |w: &Wanted| {
        PYRAMID
            .iter()
            .position(|p| p.eq_ignore_ascii_case(&w.name))
            .unwrap_or(PYRAMID.len())
    };
    // A stable sort keeps the profile's order after the pyramid's.
    out.sort_by_key(|w| (rank(w), w.item.is_some()));
    (out, missing)
}

fn base_of(name: &str) -> &str {
    name.strip_prefix("Aura of ")
        .and_then(|n| n.strip_suffix(" Self"))
        .unwrap_or(name)
}

/// Why a wanted buff is not cast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skip {
    /// The character hasn't trained the school's skill.
    Untrained { family: String, skill: &'static str },
    /// It knows no spell of the family.
    NotKnown { family: String },
    /// It knows the family but casts none of its spells reliably.
    TooHard {
        spell: String,
        skill: &'static str,
        needs: u32,
        has: u32,
    },
    /// It carries none of a component the castable spells need.
    NoComponent { family: String, component: String },
    /// The server refused it, and why.
    Refused { family: String, why: String },
    /// It failed again and again.
    KeptFailing { spell: String, tries: u32 },
    /// It was cast again and again and never showed long enough on the character.
    NeverShowed {
        spell: String,
        tries: u32,
        wait: Duration,
    },
    /// The game won't let it be cast on this item.
    ItemRefused { family: String, item: String },
}

impl Skip {
    /// The sentence the window and the log give for it.
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::Untrained { family, skill } => {
                format!("{family} needs {skill}, which this character hasn't trained.")
            }
            Self::NotKnown { family } => {
                format!("This character doesn't know any {family} spell.")
            }
            Self::TooHard {
                spell,
                skill,
                needs,
                has,
            } => format!(
                "{spell} needs {skill} of {needs} to cast reliably, and this character has {has}."
            ),
            Self::NoComponent { family, component } => {
                format!("{family} is skipped because no {component} is left.")
            }
            Self::Refused { family, why } => format!("{family} is skipped: {why}"),
            Self::KeptFailing { spell, tries } => {
                format!("{spell} failed {tries} consecutive times. Retrying in 2 minutes.")
            }
            Self::ItemRefused { family, item } => {
                format!("{family} can't be cast on your {item}, so it is not tried on it again.")
            }
            Self::NeverShowed { spell, tries, wait } => format!(
                "{spell} did not stay active after {tries} casts. Retrying in {}.",
                about(*wait)
            ),
        }
    }
}

/// The best spell of `family` the character casts reliably, ignoring components.
///
/// # Errors
/// Why it casts none.
pub fn best<'a>(c: &'a Character, family: FamilyKey, s: &BuffSettings) -> Result<&'a Spell, Skip> {
    castable(c, family, s).map(|v| v[0])
}

/// Every spell of `family` the character knows and casts reliably, best first.
fn castable<'a>(
    c: &'a Character,
    family: FamilyKey,
    s: &BuffSettings,
) -> Result<Vec<&'a Spell>, Skip> {
    let cat = &c.book.catalogue;
    let name = cat
        .family(&family)
        .map_or_else(String::new, |f| f.name.clone());
    let skill_id = family.school.skill();
    let skill = c.skill(skill_id);
    if !skill.trained {
        return Err(Skip::Untrained {
            family: name,
            skill: family.school.skill_name(),
        });
    }
    let known: Vec<&Spell> = cat
        .family(&family)
        .map(|f| {
            f.spells
                .iter()
                .filter(|id| c.book.knows(**id))
                .filter_map(|id| cat.spells.get(id))
                .filter(|sp| s.max_level.is_none_or(|m| sp.level <= m))
                .collect()
        })
        .unwrap_or_default();
    if known.is_empty() {
        return Err(Skip::NotKnown { family: name });
    }
    let mut ok: Vec<&Spell> = known
        .iter()
        .copied()
        .filter(|sp| match &s.levels {
            Some(levels) => levels.allows(skill.current, sp.level),
            None => skill.current >= sp.difficulty + s.skill_margin,
        })
        .collect();
    if ok.is_empty() {
        let easiest = known[0];
        return Err(Skip::TooHard {
            spell: easiest.name.clone(),
            skill: family.school.skill_name(),
            needs: s
                .levels
                .map_or(easiest.difficulty + s.skill_margin, |levels| {
                    levels.needs(easiest.level)
                }),
            has: skill.current,
        });
    }
    ok.sort_by_key(|sp| std::cmp::Reverse((sp.difficulty, sp.level)));
    Ok(ok)
}

/// The best spell of `family` the character can cast now, its components counted: the best it
/// casts reliably, else the next best whose components it carries. With it, the component it
/// has run out of for a better one, if any.
///
/// # Errors
/// Why it casts none.
pub fn choose<'a>(
    c: &'a Character,
    family: FamilyKey,
    s: &BuffSettings,
) -> Result<(&'a Spell, Option<u32>), Skip> {
    let all = castable(c, family, s)?;
    if !c.components_required {
        return Ok((all[0], None));
    }
    let mut short = None;
    let mut last = None;
    for sp in &all {
        match components::lacking(c, sp.id) {
            None => return Ok((sp, short)),
            Some(comp) => {
                short.get_or_insert(comp);
                last = Some(comp);
            }
        }
    }
    // The one the easiest spell lacks: none of them can be cast without it.
    let short = last;
    let cat = &c.book.catalogue;
    Err(Skip::NoComponent {
        family: cat
            .family(&family)
            .map_or_else(String::new, |f| f.name.clone()),
        component: cat.component_name(short.unwrap_or(0)),
    })
}

/// How long before a spell lasting `lasts` runs out it is cast again, for a wish of `before`: at
/// most a third of its time (the first worlds' buffs lasted minutes).
#[must_use]
pub fn margin(lasts: Option<Duration>, before: Duration) -> Duration {
    lasts.map_or(before, |l| before.min(l / 3))
}

/// A wanted buff now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// To be cast now with this spell: missing, running out, or below the level the character
    /// casts now.
    Due {
        spell: u32,
        why: String,
    },
    /// On, with time to spare: cast again in this long.
    Fine {
        spell: u32,
        next_in: Duration,
    },
    /// Not cast: a spell of the family is already on at this level or higher, given by an item
    /// the character wears or already on the item. The sentence says which.
    Covered {
        spell: u32,
        why: String,
        /// The worn item that gives it, and the family's plain name, to group by item.
        by: Option<(String, String)>,
    },
    /// An item buff whose item is to be appraised first, to see what is on it; `otherwise` is
    /// where it stands when no appraisal says more.
    Unread {
        item: u32,
        otherwise: Box<Standing>,
    },
    Skipped(Skip),
}

/// How long an item read to see what is on it waits for the appraisal to say so.
const READ_WAIT: Duration = Duration::from_secs(30);

/// How long an appraisal of an item tells what is on it before it is read again.
pub const ITEM_READ_EVERY: Duration = Duration::from_secs(600);

/// A read with no answer is tried again after this long.
const READ_RETRY: Duration = Duration::from_secs(60);
/// Mana reads begin this long after Auto-Buff starts, so a read another makes first counts.
const READS_AFTER: Duration = Duration::from_secs(5);
/// An appraisal this fresh (Auto-Combat reading a weapon) counts as an item's first mana read.
const READ_FRESH: Duration = Duration::from_secs(30);

/// The buff on the character in `category` as `s` counts it: with buffs cast over items', an
/// item's own spell counts for nothing.
fn on_character<'a>(c: &'a Character, s: &BuffSettings, category: u32) -> Option<&'a Effect> {
    if s.cast_over_item_buffs {
        c.cast_effect_in(category)
    } else {
        c.effect_in(category)
    }
}

/// The buff on the character that counts against casting one of `difficulty` with no more than
/// `m` left: the strongest, or once that runs out one beneath it as good as the cast with time
/// to spare. The game keeps a cast that a stronger buff surpasses, and it takes over after it.
fn counted_against<'a>(
    c: &'a Character,
    s: &BuffSettings,
    category: u32,
    difficulty: u32,
    m: Duration,
) -> Option<&'a Effect> {
    let top = on_character(c, s, category)?;
    if top.left.is_none_or(|l| l > m) {
        return Some(top);
    }
    c.effects
        .iter()
        .filter(|e| e.category == category && e.difficulty >= difficulty && e.source.is_none())
        .find(|e| e.left.is_none_or(|l| l > m))
        .or(Some(top))
}

/// A caster held from the pack for casts that are no round's (the buff bot's), and what goes back
/// in hand after them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Lent {
    hands: Hands,
    /// The caster was asked for, and what it took the place of is not back.
    out: bool,
    putting_back: bool,
    tries: u32,
    next: Duration,
}

impl Lent {
    /// Something is still to go back in hand.
    #[must_use]
    pub const fn out(&self) -> bool {
        self.out
    }

    /// The wield that holds a caster from `c`'s pack: none yet while the last one is waited for,
    /// and why when there is none to hold or it won't go in hand.
    ///
    /// # Errors
    /// No caster can be held.
    pub fn hold(&mut self, c: &Character, now: Duration) -> Result<Option<Command>, &'static str> {
        let Some(&caster) = c.pack_casters.first() else {
            return Err("a wand, staff or orb must be equipped or available in your packs");
        };
        if self.putting_back || !self.out {
            *self = Self {
                next: self.next,
                ..Self::default()
            };
        }
        if now < self.next || !c.items_ready {
            return Ok(None);
        }
        if self.tries >= PUT_BACK_TRIES {
            self.tries = 0;
            return Err("the wand, staff or orb could not be equipped");
        }
        self.hands.take(c);
        self.out = true;
        self.tries += 1;
        self.next = now + PUT_BACK_WAIT;
        Ok(Some(Command::Wield(caster)))
    }

    /// The caster is in hand.
    pub fn held(&mut self) {
        self.tries = 0;
    }

    /// The wield that puts the next item back, the casts over. It is left once the caster went
    /// from the hand another way, or once an item will not go back.
    pub fn back(&mut self, c: &Character, now: Duration) -> Option<Command> {
        if !self.out || now < self.next || !c.items_ready {
            return None;
        }
        let next = self
            .hands
            .next_back(c)
            .filter(|_| c.caster.is_some() || self.putting_back);
        let Some((id, command)) = next else {
            *self = Self::default();
            return None;
        };
        if !self.putting_back {
            self.putting_back = true;
            self.tries = 0;
        }
        self.next = now + PUT_BACK_WAIT;
        if self.tries >= PUT_BACK_TRIES {
            self.hands.forget(id);
            self.tries = 0;
            return None;
        }
        self.tries += 1;
        Some(command)
    }
}

/// `c` as it counts for a round that took a caster out in place of a weapon. That caster goes
/// back to the pack afterwards, and what it gives for as long as it is held goes with it, so it
/// is not counted as on: counting it swaps the two over and over.
fn without_lent_caster(c: &Character, round: Option<Round>) -> Cow<'_, Character> {
    let lent = round
        .and_then(|r| r.hands.main)
        .and_then(|weapon| c.caster.filter(|held| *held != weapon));
    let gives = |e: &Effect| lent.is_some() && e.source == lent && e.left.is_none();
    if !c.effects.iter().any(gives) {
        return Cow::Borrowed(c);
    }
    let mut after = c.clone();
    after.effects.retain(|e| !gives(e));
    Cow::Owned(after)
}

/// What the hands put away to hold a caster add to each skill (their spells, an attribute's share).
/// The level a buff is cast at follows the skill held with the caster, so a level the hands alone
/// reach is not counted as due: judging it at their skill swaps the two over and over.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct HandSkills {
    /// The weapon and the off-hand item.
    hands: (Option<u32>, Option<u32>),
    /// Each skill with them in hand, as the caster was taken out.
    before: BTreeMap<u32, u32>,
    /// What they add to each skill, once the caster is held in their place.
    gives: Option<BTreeMap<u32, i64>>,
}

impl HandSkills {
    /// Learns what the hands add, once the caster is held and they are put away.
    fn learn(&mut self, c: &Character) {
        let away = self.hands.0.is_none_or(|w| c.weapon != Some(w))
            && self.hands.1.is_none_or(|o| c.off_hand != Some(o));
        if self.gives.is_some() || c.caster.is_none() || !away {
            return;
        }
        let gives = self
            .before
            .iter()
            .filter_map(|(id, was)| {
                let now = c.skills.get(id)?.current;
                let d = i64::from(*was) - i64::from(now);
                (d != 0).then_some((*id, d))
            })
            .collect();
        self.gives = Some(gives);
    }

    /// `c` with the skills it has with the caster in hand, while these hands are held, or some of
    /// them while a round puts them back.
    fn count<'a>(&self, c: Cow<'a, Character>, round: Option<Round>) -> Cow<'a, Character> {
        let Some(gives) = self.gives.as_ref().filter(|g| !g.is_empty()) else {
            return c;
        };
        let held = (c.weapon, c.off_hand);
        let going_back = round.is_some_and(|r| r.putting_back)
            && held != (None, None)
            && held.0.is_none_or(|w| self.hands.0 == Some(w))
            && held.1.is_none_or(|o| self.hands.1 == Some(o));
        if c.caster.is_some() || (held != self.hands && !going_back) {
            return c;
        }
        let mut c = c.into_owned();
        for (id, d) in gives {
            if let Some(s) = c.skills.get_mut(id) {
                s.current = u32::try_from((i64::from(s.current) - d).max(0)).unwrap_or(0);
            }
        }
        Cow::Owned(c)
    }
}

/// A family's name as the row says it covered: "Strength Self" is "Strength".
fn plain(family: &str) -> &str {
    family.strip_suffix(" Self").unwrap_or(family)
}

/// One line of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub wanted: Wanted,
    pub standing: Standing,
}

/// When an item buff was cast, how long it lasts and how strong it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemCast {
    pub at: Duration,
    pub lasts: Option<Duration>,
    pub difficulty: u32,
}

/// Every wanted buff and where it stands, at `now`: `idle` when the character isn't fighting (the
/// earlier top up applies), with the item buffs cast so far.
#[must_use]
pub fn plan(
    c: &Character,
    s: &BuffSettings,
    now: Duration,
    idle: bool,
    items: &BTreeMap<(u32, FamilyKey), ItemCast>,
) -> Vec<Entry> {
    let before = lead(s, idle);
    plan_within(c, s, now, items, |lasts| margin(lasts, before))
}

/// A meta's NeedToBuff while Auto-Buff is not looking (off, or rested by the meta): one of the
/// buffs the settings want on the character itself is due by the line in force now. Item buffs
/// are left out here, as only Auto-Buff knows when it last cast them.
#[must_use]
pub fn needs_buffing(c: &Character, s: &BuffSettings, now: Duration) -> bool {
    plan(c, s, now, !c.fighting, &BTreeMap::new())
        .iter()
        .any(|e| {
            e.wanted.item.is_none()
                && e.wanted.armor.is_empty()
                && matches!(e.standing, Standing::Due { .. })
        })
}

/// How long before they run out buffs are cast again: longer while idle.
fn lead(s: &BuffSettings, idle: bool) -> Duration {
    if idle {
        s.idle_top_up.max(s.rebuff_before)
    } else {
        s.rebuff_before
    }
}

/// [`plan`], with a buff due once it has no more than `within` its whole time left.
fn plan_within(
    c: &Character,
    s: &BuffSettings,
    now: Duration,
    items: &BTreeMap<(u32, FamilyKey), ItemCast>,
    within: impl Fn(Option<Duration>) -> Duration,
) -> Vec<Entry> {
    let (wanted, _) = wanted(c, s);
    wanted
        .into_iter()
        .map(|w| {
            let standing = match choose(c, w.family, s) {
                Err(skip) => Standing::Skipped(skip),
                Ok((own, _)) => {
                    let own_buff = w.item.is_none() && w.armor.is_empty();
                    let sp = if own_buff && w.family.aim == Aim::Caster {
                        fellowship_version(c, own, s).unwrap_or(own)
                    } else {
                        own
                    };
                    let m = within(sp.duration);
                    match w.item {
                        None if !w.armor.is_empty() => armor_standing(c, &w, sp, items, now, m),
                        None => match on_character(c, s, w.family.category) {
                            // A worn item's own spell at this level or higher: nothing to cast.
                            Some(e) if e.source.is_some() && e.difficulty >= sp.difficulty => {
                                let by = e.source.and_then(|i| c.item(i)).map_or_else(
                                    || "an item you wear".to_owned(),
                                    |it| format!("your {}", it.name),
                                );
                                Standing::Covered {
                                    spell: sp.id,
                                    why: format!("{} is covered by {by}.", plain(&w.name)),
                                    by: e
                                        .source
                                        .and_then(|i| c.item(i))
                                        .map(|it| (it.name.clone(), plain(&w.name).to_owned())),
                                }
                            }
                            _ => {
                                let on = counted_against(c, s, w.family.category, sp.difficulty, m);
                                standing(c, &w, sp, on.map(|e| (e.difficulty, e.left)), m)
                            }
                        },
                        Some(item) => {
                            item_standing(c, &w, sp, item, items.get(&(item, w.family)), now, m)
                        }
                    }
                }
            };
            Entry {
                wanted: w,
                standing,
            }
        })
        .collect()
}

/// The fellowship's spell to cast in the place of the self buff `own`, while in a fellowship
/// and set to: the same effect in the same school, never a lower level, by the same level rules
/// as the character's own buffs, with its components carried.
fn fellowship_version<'a>(c: &'a Character, own: &Spell, s: &BuffSettings) -> Option<&'a Spell> {
    if !s.fellowship || !c.in_fellowship {
        return None;
    }
    let cat = &c.book.catalogue;
    let skill = c.skill(own.family.school.skill()).current;
    cat.fellowship
        .iter()
        .filter(|id| c.book.knows(**id))
        .filter_map(|id| cat.spells.get(id))
        .filter(|sp| {
            sp.family.category == own.family.category
                && sp.family.school == own.family.school
                && sp.duration.is_some()
                && sp.level >= own.level
                && s.max_level.is_none_or(|m| sp.level <= m)
                && match &s.levels {
                    Some(levels) => levels.allows(skill, sp.level),
                    None => skill >= sp.difficulty + s.skill_margin,
                }
                && (!c.components_required || components::lacking(c, sp.id).is_none())
        })
        .max_by_key(|sp| (sp.level, sp.difficulty))
}

/// A buff that is on is cast again all the same.
fn force(s: &mut Standing, name: &str) {
    match s {
        Standing::Fine { spell, .. } => {
            *s = Standing::Due {
                spell: *spell,
                why: format!("{name} is cast again, as asked."),
            };
        }
        Standing::Unread { otherwise, .. } => force(otherwise, name),
        _ => {}
    }
}

/// Whether the buff is to be cast, once what it goes on has been read.
fn due_in(s: &Standing) -> bool {
    match s {
        Standing::Due { .. } => true,
        Standing::Unread { otherwise, .. } => due_in(otherwise),
        _ => false,
    }
}

/// Where a buff stands from the strongest of its family on: its difficulty and time left.
fn standing(
    c: &Character,
    w: &Wanted,
    sp: &Spell,
    on: Option<(u32, Option<Duration>)>,
    m: Duration,
) -> Standing {
    match on {
        None => Standing::Due {
            spell: sp.id,
            why: format!("{} is not on.", target_name(c, w)),
        },
        Some((d, _)) if d < sp.difficulty => Standing::Due {
            spell: sp.id,
            why: format!(
                "{} is on at a lower level than this character casts now.",
                target_name(c, w)
            ),
        },
        Some((_, None)) => Standing::Fine {
            spell: sp.id,
            next_in: Duration::MAX,
        },
        Some((_, Some(left))) if left <= m => Standing::Due {
            spell: sp.id,
            why: format!("{} runs out in {}.", target_name(c, w), about(left)),
        },
        Some((_, Some(left))) => Standing::Fine {
            spell: sp.id,
            next_in: left - m,
        },
    }
}

/// Where a buff on worn item `item` stands: from what its last appraisal says is on it and this
/// engine's own cast, never cast over a stronger one already on it, and read again first when
/// the appraisal is missing or old.
fn item_standing(
    c: &Character,
    w: &Wanted,
    sp: &Spell,
    item: u32,
    cast: Option<&ItemCast>,
    now: Duration,
    m: Duration,
) -> Standing {
    let read = c.item(item).and_then(|i| i.appraised.as_ref());
    let seen = read.and_then(|r| {
        r.spells
            .iter()
            .filter(|s| s.category == w.family.category)
            .map(|s| s.difficulty)
            .max()
    });
    if seen.is_some_and(|d| d > sp.difficulty) {
        return Standing::Covered {
            spell: sp.id,
            why: format!("{} is already on at a higher level.", target_name(c, w)),
            by: None,
        };
    }
    // This engine's own cast, unless an appraisal since shows it gone or weaker, on a server
    // whose appraisals tell the spells cast on an item.
    let read_at = read.map(|r| now.saturating_sub(r.ago));
    let own = cast.filter(|ic| {
        !(c.reads_tell_casts
            && read_at.is_some_and(|t| t > ic.at + Duration::from_secs(5))
            && seen.is_none_or(|d| d < ic.difficulty))
    });
    let fresh = read.filter(|r| r.ago < ITEM_READ_EVERY);
    let found = match (own, fresh, seen) {
        (Some(ic), _, _) => standing(
            c,
            w,
            sp,
            Some((
                ic.difficulty,
                ic.lasts.map(|l| (ic.at + l).saturating_sub(now)),
            )),
            m,
        ),
        // On at this level, its time not known: read again a while on.
        (None, Some(r), Some(d)) if d >= sp.difficulty => Standing::Fine {
            spell: sp.id,
            next_in: ITEM_READ_EVERY.saturating_sub(r.ago),
        },
        // The same, from an appraisal grown old: read again before deciding.
        (None, None, Some(d)) if d >= sp.difficulty => Standing::Unread {
            item,
            otherwise: Box::new(Standing::Fine {
                spell: sp.id,
                next_in: ITEM_READ_EVERY,
            }),
        },
        (None, _, seen) => standing(c, w, sp, seen.map(|d| (d, None)), m),
    };
    match found {
        // This engine's own cast tells its time without a read, in a fight too.
        Standing::Due { .. } if fresh.is_none() && own.is_none() => Standing::Unread {
            item,
            otherwise: Box::new(found),
        },
        other => other,
    }
}

/// Where an armor spell cast on oneself stands: as it stands on the piece that needs it most.
fn armor_standing(
    c: &Character,
    w: &Wanted,
    sp: &Spell,
    items: &BTreeMap<(u32, FamilyKey), ItemCast>,
    now: Duration,
    m: Duration,
) -> Standing {
    let rank = |s: &Standing| match s {
        Standing::Due { .. } | Standing::Skipped(_) => 0,
        Standing::Unread { .. } => 1,
        Standing::Fine { .. } => 2,
        Standing::Covered { .. } => 3,
    };
    let mut worst: Option<Standing> = None;
    for &piece in &w.armor {
        let one = Wanted {
            item: Some(piece),
            armor: Vec::new(),
            ..w.clone()
        };
        let st = item_standing(c, &one, sp, piece, items.get(&(piece, w.family)), now, m);
        worst = Some(match worst {
            None => st,
            Some(Standing::Fine { spell, next_in: a }) if matches!(st, Standing::Fine { .. }) => {
                let Standing::Fine { next_in: b, .. } = st else {
                    unreachable!()
                };
                Standing::Fine {
                    spell,
                    next_in: a.min(b),
                }
            }
            Some(old) if rank(&st) < rank(&old) => st,
            Some(old) => old,
        });
    }
    match worst {
        Some(Standing::Due { spell, .. }) => Standing::Due {
            spell,
            why: format!("{} is due on your armor.", w.name),
        },
        Some(s) => s,
        None => Standing::Covered {
            spell: sp.id,
            why: format!("No armor you wear can take {}.", w.name),
            by: None,
        },
    }
}

/// The buff's name, and on which item.
fn target_name(c: &Character, w: &Wanted) -> String {
    match w.item.and_then(|i| c.item(i)) {
        Some(it) => format!("{} on {}", w.name, it.name),
        None => w.name.clone(),
    }
}

/// A time as the window says it: "under a minute", "a minute", "4 minutes", "2 hours".
#[must_use]
pub fn about(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 {
        "under a minute".to_owned()
    } else if s < 120 {
        "a minute".to_owned()
    } else if s < 7200 {
        format!("{} minutes", (s + 30) / 60)
    } else {
        format!("{} hours", (s + 1800) / 3600)
    }
}

/// Each spell's cast as this account casts it, for the burn model.
fn casts(c: &Character, spells: impl Iterator<Item = u32>) -> Vec<Cast> {
    spells
        .filter_map(|id| c.book.catalogue.spells.get(&id))
        .map(|sp| components::cast_of(c, sp))
        .collect()
}

/// The components the casts due now may run short of before the round ends, as "2 Lead Scarabs
/// and 1 Hyssop": what each component's burns before its last cast could take (by
/// [`Burn::cautious`](components::Burn::cautious)) and the most one cast needs in hand, against
/// what is carried. `None` when none is short or components aren't needed.
#[must_use]
pub fn short_of(c: &Character, entries: &[Entry]) -> Option<String> {
    if !c.components_required {
        return None;
    }
    let due = entries.iter().filter_map(|e| match e.standing {
        Standing::Due { spell, .. } => Some(spell),
        _ => None,
    });
    let burn = components::to_finish(&casts(c, due));
    let cat = &c.book.catalogue;
    let short: Vec<String> = components::short(&c.components, &burn)
        .into_iter()
        .map(|(comp, lack)| {
            let name = cat.component_name(comp);
            if lack == 1 {
                format!("1 {name}")
            } else {
                format!("{lack} {}", plural(&name))
            }
        })
        .collect();
    (!short.is_empty()).then(|| join(&short))
}

/// The components the profile's buffs take that none is left of, by name in the plural; none when
/// components aren't needed.
#[must_use]
pub fn ran_out(c: &Character, entries: &[Entry]) -> Vec<String> {
    if !c.components_required {
        return Vec::new();
    }
    let spells = entries.iter().filter_map(|e| cast_by(&e.standing));
    let burn = components::per_round(&casts(c, spells));
    let mut out: BTreeSet<String> = burn
        .keys()
        .filter(|k| c.components.get(k).copied().unwrap_or(0) == 0)
        .map(|k| plural(&c.book.catalogue.component_name(*k)))
        .collect();
    for e in entries {
        if let Standing::Skipped(Skip::NoComponent { component, .. }) = &e.standing {
            out.insert(plural(component));
        }
    }
    out.into_iter().collect()
}

/// How many whole rounds of the profile the components carried last for on average, by how often
/// each burns; `None` when components aren't needed, nothing is cast or nothing it takes burns.
#[must_use]
pub fn rounds_left(c: &Character, entries: &[Entry]) -> Option<u32> {
    if !c.components_required {
        return None;
    }
    let spells = entries.iter().filter_map(|e| cast_by(&e.standing));
    let burn = components::per_round(&casts(c, spells));
    components::least(&c.components, &burn).map(|(_, r)| components::whole(r))
}

/// The spell a standing casts now or later; none for one covered or skipped.
fn cast_by(s: &Standing) -> Option<u32> {
    match s {
        Standing::Due { spell, .. } | Standing::Fine { spell, .. } => Some(*spell),
        Standing::Unread { otherwise, .. } => cast_by(otherwise),
        Standing::Covered { .. } | Standing::Skipped(_) => None,
    }
}

pub(crate) fn plural(name: &str) -> String {
    if name.ends_with('s') {
        name.to_owned()
    } else if let Some(stem) = name.strip_suffix('y') {
        format!("{stem}ies")
    } else {
        format!("{name}s")
    }
}

pub(crate) fn join(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What Auto-Buff is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Job {
    Cast {
        name: String,
        family: FamilyKey,
        spell: u32,
        item: Option<u32>,
        /// Cast on the character, the armor it lands on.
        armor: Vec<u32>,
        why: String,
    },
    Recharge {
        item: u32,
        source: u32,
        why: String,
    },
    /// A buff item whose buff isn't on.
    UseItem {
        item: u32,
        name: &'static str,
        why: String,
    },
    /// Field rations to cook: the Cooking Pot on the dried rations.
    Ration {
        pot: u32,
        dried: u32,
        have: u32,
        why: String,
    },
}

/// A cast that ended well, waiting for its buff to show.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Showing {
    family: FamilyKey,
    spell: u32,
    until: Duration,
}

/// What a round changed, to put back when it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Round {
    cast: u32,
    from_peace: bool,
    /// A buff came due at the regular line while it ran: it was not begun by the idle lead
    /// alone.
    regular: bool,
    /// What was put away to hold a caster.
    hands: Hands,
    /// They are on their way back, so the caster may be out of hand already.
    putting_back: bool,
    /// Tries that failed at the item now going back.
    failed: u32,
    /// The earliest the next try goes.
    not_before: Duration,
}

/// What was sent and waits for its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sent {
    Cast {
        name: String,
        family: FamilyKey,
        spell: u32,
        item: Option<u32>,
        armor: Vec<u32>,
    },
    Recharge {
        item: u32,
        source: u32,
    },
    Stance,
    /// This caster from the pack taken in hand.
    Wield(u32),
    /// A buff item used.
    UseItem,
    /// Field rations cooked.
    Ration,
    /// This item on its way back to hand.
    PutBack(u32),
}

/// How long a cast's buff is given to show before it is cast again.
const SHOW_WAIT: Duration = Duration::from_secs(4);
/// A refill with no answer by then did not go (ManaStoneManager's `ActionTimeoutMs`).
const REFILL_TIMEOUT: Duration = Duration::from_secs(8);
/// A stone whose refill had no answer is set aside this long (`StoneUseOnPlayerCooldownMs`), and
/// an Eternal Mana Charge, which can't be what went wrong, this long (`EternalRetryMs`).
const STONE_ASIDE: Duration = Duration::from_secs(5 * 60);
const ETERNAL_AGAIN: Duration = Duration::from_secs(20);
/// A stone whose charge can't be read is read at most this often (`StoneIdRetryMs`).
const STONE_READ_EVERY: Duration = Duration::from_secs(5 * 60);
/// No refill for this long after the server says the worn items are full (`RefillHoldMs`).
const REFILL_HOLD: Duration = Duration::from_secs(2 * 60);
/// With an Eternal Mana Charge carried, worn items are refilled under this percent
/// (`WornRefillPctOfMaxEternal`).
const ETERNAL_LINE: u32 = 75;
/// With the macro off and no stone or charge carried, the pack is looked at again this often.
const OFF_DUTY_IDLE: Duration = Duration::from_secs(60);
/// And that look waits this long for the character to be read again.
const OFF_DUTY_WAKE: Duration = Duration::from_secs(2);
/// Tries in a row before a spell is left for a while.
const TRIES: u32 = 5;
/// Casts of a buff that never shows before it is left, and for how long, as RynthAi's.
const UNSHOWN_TRIES: u32 = 2;
const UNSHOWN_REST: Duration = Duration::from_secs(1800);
/// A caster that won't be held is left out this long, and the next wield waits this long.
const WAND_REST: Duration = Duration::from_secs(1800);
const WIELD_AGAIN: Duration = Duration::from_secs(5);
/// A level the server refused for its components rests this long.
const LEVEL_REST: Duration = Duration::from_secs(600);
/// How long a cast waits for mana over the reserve before it goes anyway.
pub const MANA_WAIT: Duration = Duration::from_secs(60);
/// How long the client may stay busy before Auto-Buff steps aside.
const BUSY_STALE: Duration = Duration::from_secs(10);
/// The buffing coma (RynthAiPlugin.cs, BuffComaThresholdMs, BuffComaIdleMs and
/// BuffComaBypassEveryMs): buffs wanting the turn this long on end,
const COMA_WANTING: Duration = Duration::from_secs(300);
/// with nothing cast for this long,
const COMA_IDLE: Duration = Duration::from_secs(90);
/// give the others one turn this often.
const COMA_EVERY: Duration = Duration::from_secs(10);
/// Tries to go into the magic stance before Auto-Buff steps aside.
const STANCE_TRIES: u32 = 3;

/// A buff cast on a worn item, and the character's played seconds it lasts until.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeptCast {
    pub item: u32,
    pub spell: u32,
    pub until: u64,
}

/// The buffs cast on worn items, shared with the host, which keeps them over a login. Their time
/// stands still while the character is logged out, as RynthAi's bufftimers.txt has it.
#[derive(Debug, Clone, Default)]
pub struct KeptCasts(Arc<std::sync::Mutex<(Vec<KeptCast>, bool)>>);

impl KeptCasts {
    #[must_use]
    pub fn new(casts: Vec<KeptCast>) -> Self {
        Self(Arc::new(std::sync::Mutex::new((casts, false))))
    }

    /// The casts, when they changed since the last call.
    #[must_use]
    pub fn take_changed(&self) -> Option<Vec<KeptCast>> {
        let mut k = self.0.lock().ok()?;
        std::mem::take(&mut k.1).then(|| k.0.clone())
    }

    fn casts(&self) -> Vec<KeptCast> {
        self.0.lock().map_or_else(|_| Vec::new(), |k| k.0.clone())
    }

    fn set(&self, casts: Vec<KeptCast>) {
        if let Ok(mut k) = self.0.lock() {
            if k.0 != casts {
                *k = (casts, true);
            }
        }
    }
}

/// Whether Auto-Buff has a buff to cast now, shared with the host: a meta's `NeedToBuff` reads it.
/// It is set at each of Auto-Buff's looks while its feature runs, and cleared when its work is
/// forgotten (stopped, refused, turned off).
#[derive(Debug, Clone, Default)]
pub struct BuffNeed(Arc<std::sync::atomic::AtomicBool>);

impl BuffNeed {
    /// Whether a buff was due (or a force rebuff under way) at Auto-Buff's last look.
    #[must_use]
    pub fn due(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn set(&self, due: bool) {
        self.0.store(due, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The Auto-Buff activity.
#[derive(Debug)]
pub struct AutoBuff {
    pub settings: BuffSettings,
    /// What the host reads of whether a buff is due.
    need: BuffNeed,
    /// The item buffs cast, kept over a login, and whether they were taken up since this one.
    kept: KeptCasts,
    kept_read: bool,
    items: BTreeMap<(u32, FamilyKey), ItemCast>,
    /// Families or item buffs left until a time, and why.
    skipped: BTreeMap<(FamilyKey, Option<u32>), (Duration, Skip)>,
    /// Failures in a row of each family.
    tries: BTreeMap<(FamilyKey, Option<u32>), u32>,
    showing: Option<Showing>,
    sent: Option<Sent>,
    round: Option<Round>,
    /// No casting until then: no caster to hold, too little mana, the server refusing.
    hold_casting: Option<(Duration, String)>,
    /// Sources found empty, until a time.
    empty_sources: BTreeMap<u32, Duration>,
    /// Worn items appraised to see what is on them before an item buff, and when.
    spells_read: BTreeMap<u32, Duration>,
    /// Items whose mana was refilled, to be read again.
    reread: BTreeSet<u32>,
    /// Each refilled item's source and its mana before, to see the refill took.
    refills: BTreeMap<u32, (u32, u32)>,
    /// Items that hold no mana.
    no_mana: BTreeSet<u32>,
    /// When each worn item's mana was last read.
    read_at: BTreeMap<u32, Duration>,
    /// Items to read for what is on them before a buff goes on them, as the last look saw.
    unread: Vec<u32>,
    /// The item being read beside the turn.
    reading: Option<u32>,
    /// Items whose read had no answer, and when they are tried again.
    read_retry: BTreeMap<u32, Duration>,
    /// A buff due is on the character with its time running out, as the last look saw
    /// (RynthAi's AnyBuffOnTimer).
    due_on_timer: bool,
    /// Mana reads begin then.
    reads_from: Option<Duration>,
    /// Lines for the log.
    notes: Vec<String>,
    /// The Chat Messages lines since the controller last asked.
    routine: Vec<(crate::activity::Routine, String)>,
    /// The spells passed over for a component, for the Out of components window.
    short_spells: components::PassedSpells,
    /// What was last said of each skip and shortage, so each is said once.
    said: BTreeSet<String>,
    report: Report,
    last_look: Option<Duration>,
    job: Option<Job>,
    /// The fight holds new casts, as the last ask saw.
    fight_held: bool,
    /// Since when buffs due have waited for the fight.
    fight_wait: Option<Duration>,
    /// The rebuff that goes in this fight was said.
    fight_run_said: bool,
    /// Since when a cast has waited for mana over the reserve.
    mana_wait: Option<Duration>,
    /// What the cast waiting for mana waits on, while it does.
    mana_line: Option<String>,
    /// And the mana it waits to have, in points.
    mana_needed: Option<u32>,
    /// Since when the client has been busy.
    busy_since: Option<Duration>,
    /// Since when Auto-Buff has wanted a turn on end, and when a cast was last sent.
    wanting_since: Option<Duration>,
    last_cast: Option<Duration>,
    /// When the coma last gave the others a turn, and whether it was said.
    coma_yield_at: Option<Duration>,
    coma_said: bool,
    /// When it was last asked what it wants.
    asked: Option<Duration>,
    /// Stance changes sent without the magic stance showing.
    stance_tries: u32,
    /// Casts the server refused for mana in a row.
    mana_refused: u32,
    /// The pack's casters that would not go in hand.
    bad_casters: BadCasters,
    /// The spells the server refused for their components, and until when each rests.
    no_components: BTreeMap<u32, Duration>,
    /// The game said the cast out landed.
    landed: bool,
    /// Routine lines for the log.
    details: Vec<String>,
    /// Item buffs the client refused once on an item, by family and item.
    item_refusals: BTreeSet<(FamilyKey, u32)>,
    /// The buffs cast since the round began, by family and item.
    cast_this_round: BTreeSet<(FamilyKey, Option<u32>)>,
    /// A buff was due at the regular line, and not only by the idle lead, at the last look.
    due_now: bool,
    /// A force rebuff asked for and not finished: the buffs it has cast.
    forced: Option<BTreeSet<(FamilyKey, Option<u32>)>>,
    /// The deaths the world counted at the last look: one more clears the item buffs cast.
    deaths: Option<u32>,
    /// When the character last died: what an item's appraisal from before says is gone.
    died_at: Option<Duration>,
    /// The character's own buffs last seen on, by category: when each runs out.
    seen_on: BTreeMap<u32, Duration>,
    /// Those gone with time still to run, until they are back.
    dispelled: BTreeSet<u32>,
    /// There is a fight, as the last ask saw.
    fighting: bool,
    /// The cast in hand is of a dispelled buff, to go in the fight.
    job_dispelled: bool,
    /// What is known of each buff item's use, by name.
    used: BTreeMap<&'static str, Used>,
    /// No buff item is used before then.
    item_next: Duration,
    /// No field rations are cooked before then.
    ration_next: Duration,
    /// Cooks in a row that didn't raise the count, and the count before the last one.
    ration_tries: u32,
    ration_before: Option<u32>,
    /// Auto-Buff is off and Auto-Heal on: only Recharge Items runs, and nothing is cast.
    recharge_only: bool,
    /// Auto-Heal runs, as the controller last told.
    heal_running: bool,
    /// What the weapon and shield put away for a caster add to each skill.
    hand_skills: Option<HandSkills>,
    /// Stones that gave their mana, with the charge read then: a different read later is a newer
    /// appraisal and stands (`_stoneKnownEmpty`).
    stones_empty: BTreeMap<u32, Option<u32>>,
    /// Stones the server said are charged though their charge reads nothing (`_stoneKnownCharged`).
    stones_charged: BTreeSet<u32>,
    /// When each stone whose charge can't be read was last read.
    stones_asked: BTreeMap<u32, Duration>,
    /// A stone to read before it is used, as the last look found.
    stone_to_read: Option<u32>,
    /// A drain was heard then: the stones that read empty are read again once, as a stone
    /// filled by hand or by another plugin still reads empty (`_recheckStones`).
    recheck_stones: Option<Duration>,
    /// The last look found a stone whose charge is still unread, read lately or not.
    stone_unread: bool,
    /// No refill before then: the server said the worn items are full.
    refill_hold: Option<Duration>,
    /// The server said a worn item is low on or out of mana, by its name: that beats every read
    /// until it says the items are full.
    server_low: Option<String>,
    /// Each worn item's mana read when the server said the items are full: that same read counts
    /// as full (`_gearFullAtRead`).
    full_at_read: BTreeMap<u32, u32>,
    /// The server just said the items are full: the next look keeps each read it has.
    full_snapshot_due: bool,
    /// The refill last sent: its stone, when, what the server said of it.
    refill_out: Option<RefillOut>,
    /// The server's lines were last heard then.
    heard_at: Option<Duration>,
    /// With the macro off: no stone or charge was carried, so nothing is looked at until then,
    /// and the look after waits for the character to be read since.
    off_idle: Option<Duration>,
    off_waking: Option<Duration>,
}

/// A refill sent: the stone used on the character, and what the server said of it since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RefillOut {
    source: u32,
    at: Duration,
    /// "The Mana Stone gives ..."
    gave: bool,
    /// "You have no items equipped that need mana": the stone keeps its charge.
    kept: bool,
}

impl AutoBuff {
    #[must_use]
    pub fn new(settings: BuffSettings) -> Self {
        Self {
            settings,
            need: BuffNeed::default(),
            kept: KeptCasts::default(),
            kept_read: false,
            items: BTreeMap::new(),
            skipped: BTreeMap::new(),
            tries: BTreeMap::new(),
            showing: None,
            sent: None,
            round: None,
            hold_casting: None,
            empty_sources: BTreeMap::new(),
            spells_read: BTreeMap::new(),
            reread: BTreeSet::new(),
            refills: BTreeMap::new(),
            no_mana: BTreeSet::new(),
            read_at: BTreeMap::new(),
            unread: Vec::new(),
            reading: None,
            read_retry: BTreeMap::new(),
            due_on_timer: false,
            reads_from: None,
            notes: Vec::new(),
            routine: Vec::new(),
            short_spells: components::PassedSpells::default(),
            said: BTreeSet::new(),
            report: Report::default(),
            last_look: None,
            job: None,
            fight_held: false,
            fight_wait: None,
            fight_run_said: false,
            mana_wait: None,
            mana_line: None,
            mana_needed: None,
            busy_since: None,
            wanting_since: None,
            last_cast: None,
            coma_yield_at: None,
            coma_said: false,
            asked: None,
            stance_tries: 0,
            mana_refused: 0,
            bad_casters: BadCasters::default(),
            no_components: BTreeMap::new(),
            landed: false,
            details: Vec::new(),
            item_refusals: BTreeSet::new(),
            cast_this_round: BTreeSet::new(),
            due_now: false,
            forced: None,
            deaths: None,
            died_at: None,
            seen_on: BTreeMap::new(),
            dispelled: BTreeSet::new(),
            fighting: false,
            job_dispelled: false,
            used: BTreeMap::new(),
            item_next: Duration::ZERO,
            ration_next: Duration::ZERO,
            ration_tries: 0,
            ration_before: None,
            recharge_only: false,
            heal_running: false,
            hand_skills: None,
            stones_empty: BTreeMap::new(),
            stones_charged: BTreeSet::new(),
            stones_asked: BTreeMap::new(),
            stone_to_read: None,
            recheck_stones: None,
            stone_unread: false,
            refill_hold: None,
            server_low: None,
            full_at_read: BTreeMap::new(),
            full_snapshot_due: false,
            refill_out: None,
            heard_at: None,
            off_idle: None,
            off_waking: None,
        }
    }

    /// Which of the character's own buffs in `entries` are gone before their time.
    fn watch_dispels(&mut self, c: &Character, entries: &[Entry], now: Duration) {
        for e in entries {
            if e.wanted.item.is_some() || !e.wanted.armor.is_empty() {
                continue;
            }
            let category = e.wanted.family.category;
            match on_character(c, &self.settings, category) {
                Some(on) => {
                    self.dispelled.remove(&category);
                    match on.left {
                        Some(left) => self.seen_on.insert(category, now + left),
                        None => self.seen_on.remove(&category),
                    };
                }
                None => {
                    if let Some(until) = self.seen_on.remove(&category) {
                        if until > now + DISPELLED_WITH {
                            self.dispelled.insert(category);
                        }
                    }
                }
            }
        }
    }

    /// The next buff item to use, if one's buff isn't on.
    fn item_job(&mut self, c: &Character, now: Duration) -> Option<Job> {
        if !self.settings.use_items || self.fighting || now < self.item_next {
            return None;
        }
        for carried in &c.buff_items {
            let Some(&(name, listed)) = BUFF_ITEMS
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(&carried.name))
            else {
                continue;
            };
            let spells = carried.buffs(listed, c);
            let used = self.used.entry(name).or_default();
            if c.effects.iter().any(|e| spells.contains(&e.spell)) {
                used.unshown = 0;
                continue;
            }
            if now < used.rest_until || used.at.is_some_and(|t| now.saturating_sub(t) < ITEM_AGAIN)
            {
                continue;
            }
            if used.unshown >= ITEM_TRIES {
                used.unshown = 0;
                used.rest_until = now + ITEM_REST;
                self.notes.push(format!(
                    "No buff detected after using {name} {ITEM_TRIES} times. Retrying in 10 minutes."
                ));
                continue;
            }
            return Some(Job::UseItem {
                item: carried.id,
                name,
                why: format!("The buff of {name} isn't on."),
            });
        }
        None
    }

    /// Field rations to cook, while fewer than Make Field Rations Below are carried. Not in a
    /// fight.
    fn ration_job(&mut self, c: &Character, now: Duration) -> Option<Job> {
        let want = self.settings.make_rations_below;
        if want == 0 || self.fighting || now < self.ration_next {
            return None;
        }
        let plan = ration_plan(c).filter(|&(_, _, have)| have < want);
        let Some((pot, dried, have)) = plan else {
            self.ration_tries = 0;
            self.ration_before = None;
            return None;
        };
        Some(Job::Ration {
            pot,
            dried,
            have,
            why: format!("{have} field rations are left, fewer than {want}."),
        })
    }

    /// A cook is about to go with `have` carried: false when the last three raised nothing,
    /// and cooking rests for ten minutes.
    fn ration_send(&mut self, have: u32, now: Duration) -> bool {
        if self.ration_before.is_some_and(|b| have <= b) {
            self.ration_tries += 1;
        } else {
            self.ration_tries = 0;
        }
        if self.ration_tries >= RATION_TRIES {
            self.ration_tries = 0;
            self.ration_before = None;
            self.ration_next = now + RATION_REST;
            self.notes.push(format!(
                "Field rations weren't cooked after {RATION_TRIES} tries. Is Cooking high enough? \
                 They are tried again in 10 minutes."
            ));
            return false;
        }
        self.ration_before = Some(have);
        self.ration_next = now + RATION_EVERY;
        true
    }

    /// The buff item `name` is being used: neither it nor one giving the same buff again soon.
    fn note_use(&mut self, name: &'static str, now: Duration) {
        let spells = BUFF_ITEMS
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(&[][..], |(_, s)| *s);
        for (other, theirs) in BUFF_ITEMS {
            if other == name || theirs.iter().any(|s| spells.contains(s)) {
                self.used.entry(other).or_default().at = Some(now);
            }
        }
        self.used.entry(name).or_default().unshown += 1;
        self.item_next = now + ITEM_EVERY;
    }

    /// The same, telling `need` at each look whether a buff is due.
    #[must_use]
    pub fn with_need(mut self, need: BuffNeed) -> Self {
        self.need = need;
        self
    }

    /// The same, going on from the item buffs `kept` holds and keeping new ones in it.
    #[must_use]
    pub fn with_kept(mut self, kept: KeptCasts) -> Self {
        self.kept = kept;
        self
    }

    /// The item buffs of an earlier login that still have time to run, once the character's
    /// played time is known.
    fn take_up_kept(&mut self, c: &Character, now: Duration) {
        let known = !self.kept_read && !c.book.catalogue.spells.is_empty();
        let Some(played) = c.played.filter(|_| known) else {
            return;
        };
        self.kept_read = true;
        for k in self.kept.casts() {
            let Some(sp) = c.book.catalogue.spells.get(&k.spell) else {
                continue;
            };
            let left = k.until.saturating_sub(played);
            if left > 0 {
                self.items.entry((k.item, sp.family)).or_insert(ItemCast {
                    at: now,
                    lasts: Some(Duration::from_secs(left)),
                    difficulty: sp.difficulty,
                });
            }
        }
    }

    /// `spell` landed on `items` for `lasts`: kept over a login, with what has time left.
    fn keep_casts(&self, c: &Character, spell: u32, items: &[u32], lasts: Option<Duration>) {
        let (Some(played), Some(lasts)) = (c.played, lasts) else {
            return;
        };
        let family = |id: u32| c.book.catalogue.spells.get(&id).map(|s| s.family);
        let mut casts = self.kept.casts();
        casts.retain(|k| {
            k.until > played && !(items.contains(&k.item) && family(k.spell) == family(spell))
        });
        casts.extend(items.iter().map(|&item| KeptCast {
            item,
            spell,
            until: played + lasts.as_secs(),
        }));
        self.kept.set(casts);
    }

    /// The item buffs cast so far.
    #[must_use]
    pub fn item_casts(&self) -> &BTreeMap<(u32, FamilyKey), ItemCast> {
        &self.items
    }

    fn note_once(&mut self, line: String) {
        if self.said.insert(line.clone()) {
            self.notes.push(line);
        }
    }

    /// Say `line` in the log and in the chat, as RynthAi does.
    fn tell(&mut self, line: String) {
        self.routine
            .push((crate::activity::Routine::Always, line.clone()));
        self.notes.push(line);
    }

    /// The best spell of `family` was passed over for a component, if it was.
    fn note_short(
        &mut self,
        c: &Character,
        family: FamilyKey,
        instead: &'static str,
        now: Duration,
    ) {
        let Ok(all) = castable(c, family, &self.settings) else {
            return;
        };
        if let Some(sp) = all.first() {
            if components::lacking(c, sp.id).is_some() {
                self.short_spells
                    .note(Some(c), (sp.id, &sp.name), instead, now);
            }
        }
    }

    fn skip(&mut self, key: (FamilyKey, Option<u32>), until: Duration, why: Skip) {
        self.note_once(why.sentence());
        self.skipped.insert(key, (until, why));
    }

    /// Look again at what wants doing: the next job, and the row's lines.
    fn look(&mut self, c: &Character, now: Duration) {
        self.last_look = Some(now);
        self.take_up_kept(c, now);
        self.skipped.retain(|_, (until, _)| *until > now);
        self.empty_sources.retain(|_, until| *until > now);
        // A wand back from the corpse or the pack ends the wait for one.
        let can_hold =
            c.caster.is_some() || self.settings.swap_to_caster && !c.pack_casters.is_empty();
        if self
            .hold_casting
            .as_ref()
            .is_some_and(|(t, why)| *t <= now || why == NO_CASTER && can_hold)
        {
            self.hold_casting = None;
        }
        if self.recharge_only {
            self.look_recharge_only(c, now);
            return;
        }
        // The early top up only while idle: a fight brings the line back to Rebuff With
        // (BuffManager.IdleTopOffNow, EndIdleTopOffRun).
        let idle = !c.fighting && !self.fighting;
        // An appraisal from before the last death no longer says what is on an item.
        let read_since;
        let c = match self.died_at.map(|t| now.saturating_sub(t)) {
            Some(since)
                if c.equipped
                    .iter()
                    .chain(&c.stowed)
                    .any(|i| read_before(i, since)) =>
            {
                let mut c2 = c.clone();
                for i in c2.equipped.iter_mut().chain(c2.stowed.iter_mut()) {
                    if read_before(i, since) {
                        i.appraised = None;
                    }
                }
                read_since = c2;
                &read_since
            }
            _ => c,
        };
        // What was put away to hold a caster is buffed as if still in hand.
        let held;
        let away: Vec<_> = self
            .round
            .iter()
            .flat_map(|r| r.hands.ids())
            .filter(|w| !c.equipped.iter().any(|i| i.id == *w))
            .filter_map(|w| c.stowed.iter().find(|i| i.id == w).cloned())
            .collect();
        let c = if away.is_empty() {
            c
        } else {
            let mut c2 = c.clone();
            c2.equipped.extend(away);
            held = c2;
            &held
        };
        let counted = without_lent_caster(c, self.round);
        let counted = match self.hand_skills.as_mut() {
            Some(h) if self.settings.swap_to_caster => {
                h.learn(c);
                h.count(counted, self.round)
            }
            _ => counted,
        };
        let c: &Character = &counted;
        let mut entries = plan(c, &self.settings, now, idle, &self.items);
        self.watch_dispels(c, &entries, now);
        self.take_along(c, now, idle, &mut entries);
        let all_cast = self.take_all(&mut entries);
        let (_, missing) = wanted(c, &self.settings);
        let mut notes: Vec<String> = missing
            .iter()
            .map(|n| format!("{n} is not a spell in this world."))
            .collect();
        for n in &missing {
            self.note_once(format!("{n} is not a spell in this world."));
        }
        let mut next: Option<(Duration, String)> = None;
        let mut due = Vec::new();
        let mut unread = Vec::new();
        // The spells worn items give, by item, for one line each.
        let mut covered: Vec<(String, Vec<String>)> = Vec::new();
        for e in &entries {
            let key = (e.wanted.family, e.wanted.item);
            if let Some((_, skip)) = self.skipped.get(&key) {
                notes.push(skip.sentence());
                continue;
            }
            // An item read a short while ago that still says nothing: as if it were read.
            let standing = match &e.standing {
                Standing::Unread { item, otherwise }
                    if self
                        .spells_read
                        .get(item)
                        .is_some_and(|t| now.saturating_sub(*t) < READ_WAIT) =>
                {
                    otherwise.as_ref()
                }
                s => s,
            };
            match standing {
                Standing::Unread { item, .. } => {
                    if !unread.contains(item) {
                        unread.push(*item);
                    }
                }
                // The row's tooltip says it, by item; the log stays quiet.
                Standing::Covered {
                    by: Some((item, name)),
                    ..
                } => match covered.iter_mut().find(|(i, _)| i == item) {
                    Some((_, names)) => names.push(name.clone()),
                    None => covered.push((item.clone(), vec![name.clone()])),
                },
                Standing::Covered { why, .. } => notes.push(why.clone()),
                Standing::Skipped(skip) => {
                    if matches!(skip, Skip::NoComponent { .. }) {
                        self.note_short(c, e.wanted.family, LEFT_OUT, now);
                    }
                    notes.push(skip.sentence());
                    let line = skip.sentence();
                    self.note_once(line);
                }
                Standing::Due { spell, why } => due.push((e.wanted.clone(), *spell, why.clone())),
                Standing::Fine { spell, next_in } => {
                    let name = c
                        .book
                        .catalogue
                        .spells
                        .get(spell)
                        .map_or_else(|| e.wanted.name.clone(), |s| s.name.clone());
                    let name = match e.wanted.item.and_then(|i| c.item(i)) {
                        Some(it) => format!("{name} on {}", it.name),
                        None => name,
                    };
                    if next.as_ref().is_none_or(|(t, _)| next_in < t) {
                        next = Some((*next_in, name));
                    }
                }
            }
        }
        // A meta's NeedToBuff: a buff due by the line in force now, one set aside excepted.
        self.need.set(!due.is_empty());
        for (item, names) in covered {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            notes.push(format!(
                "Your {item} covers {}.",
                crate::combat::and_list(&names)
            ));
        }
        let short = short_of(c, &entries);
        let problem = short.as_ref().map(|s| format!("Short of {s}."));
        if let Some(s) = &short {
            if self.round.is_none() && !due.is_empty() {
                self.note_once(format!("This round is short of {s}."));
            }
        } else {
            self.said
                .retain(|l| !l.starts_with("This round is short of"));
        }
        for name in ran_out(c, &entries) {
            let line = format!(
                "{RAN_OUT} {name}. Buffs that need this component wait until you carry more."
            );
            notes.push(line.clone());
            if self.said.insert(line.clone()) {
                self.tell(line);
            }
        }
        // After what is missing, so a rebuff that cast nothing has said why.
        if all_cast {
            self.tell("The force rebuff is finished.".to_owned());
        }
        if let Some((_, why)) = &self.hold_casting {
            notes.push(why.clone());
        }
        // Recharge Items first: an item out of mana loses its spells.
        self.job = self.recharge_job(c, now, &mut notes);
        // What is on an item, read beside the turn before a buff goes on it.
        self.unread = if self.hold_casting.is_none() {
            unread
        } else {
            Vec::new()
        };
        // A buff due that is on with its time running out, an item's and the armor's counted
        // as such. With Recast dispelled buffs in a fight off, gone buffs alone wait for a
        // fight's end.
        self.due_on_timer = due.iter().any(|(w, ..)| {
            w.item.is_some()
                || !w.armor.is_empty()
                || on_character(c, &self.settings, w.family.category).is_some()
        });
        let cast = |(w, spell, why): &(Wanted, u32, String)| Job::Cast {
            name: w.name.clone(),
            family: w.family,
            spell: *spell,
            item: w.item,
            armor: w.armor.clone(),
            why: why.clone(),
        };
        if self.job.is_none() && self.hold_casting.is_none() {
            self.job = self.item_job(c, now);
            if self.job.is_none() {
                self.job = self.ration_job(c, now);
            }
            if self.job.is_none() {
                self.job = due.first().map(cast);
            }
        }
        // In a fight a dispelled buff goes first, ahead of a round that can wait.
        self.job_dispelled = false;
        if self.settings.recast_dispelled && self.fighting && self.hold_casting.is_none() {
            let gone = due.iter().find(|(w, ..)| {
                w.item.is_none()
                    && w.armor.is_empty()
                    && self.dispelled.contains(&w.family.category)
            });
            if let Some(gone) = gone {
                self.job = Some(cast(gone));
                self.job_dispelled = true;
            }
        }
        self.wait_for_mana(c, now);
        let mut doing = Vec::new();
        match (&self.job, due.len()) {
            (
                Some(Job::Cast {
                    spell, item, armor, ..
                }),
                n,
            ) => {
                let name = c
                    .book
                    .catalogue
                    .spells
                    .get(spell)
                    .map_or_else(String::new, |s| s.name.clone());
                let on = if armor.is_empty() {
                    item.and_then(|i| c.item(i))
                        .map_or_else(String::new, |it| format!(" on {}", it.name))
                } else {
                    " on your armor".to_owned()
                };
                doing.push(if n > 1 {
                    format!("Casting {name}{on}. {} more to go.", n - 1)
                } else {
                    format!("Casting {name}{on}.")
                });
            }
            (Some(Job::UseItem { name, .. }), _) => {
                doing.push(format!("Using {name}."));
            }
            (Some(Job::Ration { .. }), _) => {
                doing.push("Cooking field rations.".to_owned());
            }
            (Some(Job::Recharge { item, source, .. }), _) => {
                let it = c.item(*item).map_or("an item", |i| i.name.as_str());
                let src = c
                    .mana_sources
                    .iter()
                    .find(|m| m.id == *source)
                    .map_or("a mana stone", |m| m.name.as_str());
                doing.push(format!("Refilling {it} from {src}."));
            }
            _ if self.mana_line.is_some() => {
                doing.push(self.mana_line.clone().unwrap_or_default());
            }
            _ => {
                if let Some((t, name)) = &next {
                    if *t == Duration::MAX {
                        doing.push("Every buff is on.".to_owned());
                    } else {
                        doing.push(format!("Next is {name} in {}.", about(*t)));
                    }
                } else if entries.is_empty() {
                    doing.push("The profile has nothing this character can cast.".to_owned());
                } else if entries
                    .iter()
                    .all(|e| matches!(e.standing, Standing::Covered { .. }))
                {
                    doing.push("Worn items give every buff in the profile.".to_owned());
                }
            }
        }
        let supplies = rounds_left(c, &entries).map(|r| match r {
            0 => "Components for less than one more round.".to_owned(),
            1 => "Components for one more round.".to_owned(),
            n if n >= 1000 => "Components for over 1000 more rounds.".to_owned(),
            n => format!("Components for about {n} more rounds."),
        });
        // What no longer holds may be said again when it does.
        self.said
            .retain(|l| notes.contains(l) || l.starts_with("This round is short of"));
        let profile = self.settings.chosen().name;
        self.report = Report {
            settings: Some(format!(
                "Profile {profile}. Rebuff {} before a buff ends.",
                about(self.settings.rebuff_before)
            )),
            doing: (!doing.is_empty()).then(|| doing.join(" ")),
            problem,
            supplies,
            notes,
            ..Report::default()
        };
    }

    /// Let the others go for `wait`, with no mana for the next buff.
    fn hold_for_mana(&mut self, now: Duration, wait: Duration) {
        let line = "Auto-Buff is waiting for enough mana to cast the next buff.".to_owned();
        self.note_once(line.clone());
        self.hold_casting = Some((now + wait, line));
    }

    /// A cast that would leave mana under the reserve kept for Stamina to Mana waits up to
    /// [`MANA_WAIT`] for a refill. One mana can't pay for is not sent: after that long the
    /// turn goes to the others, the weapon back in hand, and it waits on.
    fn wait_for_mana(&mut self, c: &Character, now: Duration) {
        self.mana_needed = None;
        let Some(Job::Cast { spell, name, .. }) = &self.job else {
            self.mana_line = None;
            return;
        };
        let sp = c.book.catalogue.spells.get(spell);
        let cost = sp.map_or(0, |s| s.mana);
        if !c.spends_reserve(cost) {
            if self.mana_wait.take().is_some() {
                self.details.push("Mana is back over the reserve.".into());
            }
            self.mana_line = None;
            return;
        }
        let name = sp.map_or_else(|| name.clone(), |s| s.name.clone());
        let since = *self.mana_wait.get_or_insert(now);
        if now.saturating_sub(since) >= MANA_WAIT {
            // Over the most mana, no wait pays for it: only Mana Conversion's roll can.
            let rolls = c.mana.1 < cost && c.skill(crate::heal::MANA_CONVERSION).trained;
            if c.mana.0 < cost && !rolls {
                self.hold_for_mana(now, Duration::from_secs(10));
                (self.job, self.mana_line) = (None, None);
                return;
            }
            if self.mana_line.take().is_some() {
                self.details
                    .push(format!("{name} goes after a minute of waiting for mana."));
            }
            return;
        }
        let (cur, reserve) = (c.mana.0, c.mana_reserve());
        let line = if cur < cost {
            format!("{name} waits for mana: it costs {cost} and you have {cur}.")
        } else {
            format!(
                "Waiting for mana to cast {name}. Cost: {cost}. Current: {cur}. Reserved for Stamina to Mana: {reserve}."
            )
        };
        if self.mana_line.is_none() {
            self.details.push(line.clone());
        }
        self.mana_line = Some(line);
        self.mana_needed = Some(cost.saturating_add(reserve));
        self.job = None;
    }

    /// Once a round is due, what is near its time goes into it too, so that the buffs run out
    /// together again, each cast once in a round. A round the idle lead alone began takes nothing
    /// more once a fight starts.
    fn take_along(&mut self, c: &Character, now: Duration, idle: bool, entries: &mut [Entry]) {
        let any_due = entries.iter().any(|e| due_in(&e.standing));
        self.due_now = any_due
            && (!idle
                || plan(c, &self.settings, now, false, &self.items)
                    .iter()
                    .any(|e| due_in(&e.standing)));
        if let Some(r) = self.round.as_mut() {
            r.regular |= self.due_now;
        }
        let under_way = self.round.is_some() || any_due;
        let regular = self.due_now || self.round.is_some_and(|r| r.regular);
        let under = self.settings.refresh_under;
        if !under_way || under.is_zero() || !(idle || regular) {
            return;
        }
        let line = lead(&self.settings, idle);
        let near = plan_within(c, &self.settings, now, &self.items, |lasts| {
            // A short spell is left most of its time, or it would be cast over and over.
            let batch = lasts.map_or(under, |l| under.min(l * 2 / 3));
            margin(lasts, line).max(batch)
        });
        for (e, n) in entries.iter_mut().zip(near) {
            if matches!(e.standing, Standing::Fine { .. })
                && due_in(&n.standing)
                && !self
                    .cast_this_round
                    .contains(&(e.wanted.family, e.wanted.item))
            {
                e.standing = n.standing;
            }
        }
    }

    /// A force rebuff: every buff the character can cast is due until it has been cast once
    /// more, however long it has left. What is covered by something stronger stays covered.
    /// Whether that ended it: none is left to cast.
    fn take_all(&mut self, entries: &mut [Entry]) -> bool {
        let Some(cast) = &self.forced else {
            return false;
        };
        let mut left = false;
        for e in entries {
            let key = (e.wanted.family, e.wanted.item);
            if cast.contains(&key) || self.skipped.contains_key(&key) {
                continue;
            }
            force(&mut e.standing, &e.wanted.name);
            left |= due_in(&e.standing);
        }
        if !left {
            self.forced = None;
        }
        !left
    }

    /// Cast every buff again now, or with `false` leave off doing that.
    pub fn force_rebuff(&mut self, on: bool) {
        if on {
            self.forced = Some(BTreeSet::new());
            // Asked for outright: nothing set aside for failing before holds it back.
            self.skipped.clear();
            self.tries.clear();
            self.item_refusals.clear();
            self.hold_casting = None;
            self.said.retain(|l| !l.starts_with(RAN_OUT));
            self.tell("Starting a force rebuff.".to_owned());
        } else {
            self.forced = None;
            self.tell("The force rebuff is canceled.".to_owned());
        }
        self.job = None;
        self.last_look = None;
    }

    /// What Auto-Buff wants after its look and the fight's hold. Buffs go ahead of looting
    /// (RynthAi's arbiter puts Buffing first), so no want of it waits for the corpses.
    fn wants(&self, c: &Character) -> Option<Want> {
        if self.fight_held {
            return self
                .hands_for_fight(c)
                .map(|_| Want::because("The weapon goes back in hand for the fight."));
        }
        if self.showing.is_some() {
            return Some(Want::because("A buff was cast and is about to show."));
        }
        match &self.job {
            Some(
                Job::Cast { why, .. }
                | Job::Recharge { why, .. }
                | Job::UseItem { why, .. }
                | Job::Ration { why, .. },
            ) => return Some(Want::because(why.clone())),
            None => {}
        }
        if self.mana_line.is_some() {
            return None;
        }
        let r = self.round?;
        Some(Want::because(if r.hands.next_back(c).is_some() {
            "The weapon goes back in hand."
        } else if r.from_peace && c.stance != Stance::Peace {
            "Back to peace after buffing."
        } else {
            "The round of buffs is finished."
        }))
    }

    /// What goes back to hand while a fight holds the round: only while the caster is still
    /// held, or the rest is already on its way.
    fn hands_for_fight(&self, c: &Character) -> Option<(u32, Command)> {
        let r = self.round?;
        r.hands
            .next_back(c)
            .filter(|_| c.caster.is_some() || r.putting_back)
    }

    /// Send item `id` back to its hand.
    fn put_back<C: From<Command>>(
        &mut self,
        c: &Character,
        now: Duration,
        id: u32,
        cmd: Command,
        when: &str,
    ) -> Step<C> {
        let Some(r) = self.round.as_mut() else {
            return Step::Working;
        };
        if now < r.not_before || !c.items_ready {
            return Step::Working;
        }
        r.putting_back = true;
        let what = if r.hands.main == Some(id) {
            format!("putting the weapon back in hand{when}")
        } else {
            let name = c.item(id).map_or("off-hand item", |i| i.name.as_str());
            format!("putting the {name} back in the off hand{when}")
        };
        self.sent = Some(Sent::PutBack(id));
        Step::Act(command(ActionKind::Use, cmd, &what).yielding())
    }

    /// Whether the fight holds new casts now (BuffManager.BuffsWaitForFight). It does in a fight
    /// with health under Heal At. With Recast dispelled buffs in a fight off it also does in a
    /// fight with only gone buffs due and no round under way. The start and end of each wait with a cast due are
    /// said, and once a fight a rebuff that goes in it.
    fn hold_for_fight(&mut self, view: &View<'_>, now: Duration) -> bool {
        let fight = view.world.fight;
        let due = matches!(self.job, Some(Job::Cast { .. }));
        if !fight.on() {
            self.fight_run_said = false;
        }
        let hurt = fight.on() && crate::fight::under_heal_at(view.world);
        let dispel_wait = fight.on()
            && !hurt
            && !self.settings.recast_dispelled
            && self.forced.is_none()
            && self.round.is_none()
            && due
            && !self.due_on_timer;
        if !(hurt || dispel_wait) {
            if let Some(since) = self.fight_wait.take() {
                let why = if fight.on() {
                    "health is back over Heal At"
                } else {
                    "the fight is over"
                };
                self.details.push(format!(
                    "Buffs go on because {why}. They waited {}.",
                    crate::watchdog::spoken(Duration::from_secs(
                        now.saturating_sub(since).as_secs().max(1)
                    ))
                ));
            }
            if fight.on() && due && !self.fight_run_said {
                self.fight_run_said = true;
                self.details.push(if self.forced.is_some() {
                    format!(
                        "Rebuffing in the fight because {}. It is the force rebuff you asked for.",
                        fight.words()
                    )
                } else {
                    format!(
                        "Rebuffing in the fight because {}. A buff is at its time or gone, so it goes now.",
                        fight.words()
                    )
                });
            }
            return false;
        }
        if due && self.fight_wait.is_none() {
            self.fight_wait = Some(now);
            let line = if dispel_wait {
                format!(
                    "Buffs wait for the fight because {}. Only gone buffs are due, and Recast dispelled buffs in a fight is off.",
                    fight.words()
                )
            } else {
                let hp = view.world.character.as_deref().map_or(0, |c| {
                    u32::try_from(u64::from(c.health.0) * 100 / u64::from(c.health.1.max(1)))
                        .unwrap_or(100)
                });
                format!(
                    "Buffs wait for the fight because {} and health is {hp}%, under Heal At {}%. The heals go first.",
                    fight.words(),
                    view.world.heal_at.unwrap_or(0)
                )
            };
            self.details.push(line);
        }
        true
    }

    /// The buffing coma (RynthAiPlugin.cs): Auto-Buff has wanted a turn for [`COMA_WANTING`] on
    /// end and cast nothing for [`COMA_IDLE`]. It gives the others one turn every [`COMA_EVERY`]
    /// so combat can put a stuck stance right, says so once, and takes its turn back the next
    /// tick. Whether this ask is that one turn.
    fn coma_yields(&mut self, wanting: bool, now: Duration) -> bool {
        let asked = self.asked.replace(now);
        // Not asked for a while (switched off, paused): a new want.
        if !wanting || asked.is_none_or(|t| now.saturating_sub(t) > Duration::from_secs(5)) {
            self.wanting_since = None;
            self.coma_said = false;
        }
        if !wanting {
            return false;
        }
        let since = *self.wanting_since.get_or_insert(now);
        let idle = self
            .last_cast
            .map_or(Duration::MAX, |t| now.saturating_sub(t));
        let wanted = now.saturating_sub(since);
        if wanted <= COMA_WANTING
            || idle <= COMA_IDLE
            || self
                .coma_yield_at
                .is_some_and(|t| now.saturating_sub(t) <= COMA_EVERY)
        {
            return false;
        }
        self.coma_yield_at = Some(now);
        if !self.coma_said {
            self.coma_said = true;
            self.notes.push(format!(
                "Auto-Buff has wanted a turn for {} with buffs still due and cast nothing for 90 seconds, so it gives the others a turn every 10 seconds. The stance may be stuck.",
                crate::watchdog::spoken(Duration::from_secs(wanted.as_secs() / 60 * 60))
            ));
        }
        true
    }

    /// With Auto-Buff off and Auto-Heal on: Recharge Items alone, no buff cast or item used.
    fn look_recharge_only(&mut self, c: &Character, now: Duration) {
        let mut notes = Vec::new();
        self.job = self.recharge_job(c, now, &mut notes);
        self.round = None;
        self.unread.clear();
        self.due_on_timer = false;
        self.job_dispelled = false;
        self.mana_line = None;
        self.mana_needed = None;
        self.need.set(false);
        let doing = match &self.job {
            Some(Job::Recharge { item, source, .. }) => {
                let it = c.item(*item).map_or("an item", |i| i.name.as_str());
                let src = c
                    .mana_sources
                    .iter()
                    .find(|m| m.id == *source)
                    .map_or("a mana stone", |m| m.name.as_str());
                Some(format!("Refilling {it} from {src}."))
            }
            _ if self.settings.recharge.on => {
                Some("Auto-Buff is off: only Recharge Items runs, with Auto-Heal.".to_owned())
            }
            _ => None,
        };
        self.report = Report {
            doing,
            notes,
            ..Report::default()
        };
    }

    /// A worn item that needs mana and the stone or charge to use on the character for it
    /// (ManaStoneManager's WornEquipmentNeedsMana and FindChargedStone).
    fn recharge_job(
        &mut self,
        c: &Character,
        now: Duration,
        notes: &mut Vec<String>,
    ) -> Option<Job> {
        self.stone_to_read = None;
        if self.settings.recharge.on {
            self.stone_to_read = self.stone_to_recheck(c);
        }
        // Item use waits only for the client's own readiness (an attack swing, a move under way);
        // the stance never stops it.
        if !self.settings.recharge.on || !c.items_ready {
            return None;
        }
        let eternal = c.mana_sources.iter().any(|m| is_eternal(&m.name));
        let below = self.settings.recharge.below_percent;
        let line = if eternal {
            below.max(ETERNAL_LINE)
        } else {
            below
        };
        // The server said the items are full: each read they have now counts as full until it
        // changes.
        if std::mem::take(&mut self.full_snapshot_due) {
            for it in &c.equipped {
                if let Some((cur, _)) = it.mana {
                    self.full_at_read.insert(it.id, cur);
                }
            }
        }
        let full_at_read = &mut self.full_at_read;
        full_at_read.retain(|id, read| {
            c.equipped
                .iter()
                .any(|it| it.id == *id && it.mana.is_some_and(|(cur, _)| cur == *read))
        });
        let full_at_read = &self.full_at_read;
        let low = c.equipped.iter().find(|it| {
            it.mana.is_some_and(|(cur, most)| {
                most > 0 && u64::from(cur) * 100 < u64::from(most) * u64::from(line)
            }) && !self.reread.contains(&it.id)
                && !full_at_read.contains_key(&it.id)
        });
        // The server's word that an item is low beats every read: the item it names, or the one
        // that reads lowest.
        let low = low.or_else(|| {
            let said = self.server_low.as_deref()?;
            c.equipped
                .iter()
                .find(|it| it.name.eq_ignore_ascii_case(said))
                .or_else(|| {
                    c.equipped
                        .iter()
                        .filter_map(|it| {
                            let (cur, most) = it.mana.filter(|(_, most)| *most > 0)?;
                            Some((u64::from(cur) * 1000 / u64::from(most), it))
                        })
                        .min_by_key(|(share, _)| *share)
                        .map(|(_, it)| it)
                })
                .or_else(|| c.equipped.first())
        })?;
        if self.refill_hold.is_some_and(|t| now < t) {
            return None;
        }
        let (id, name) = (low.id, low.name.clone());
        let why = match low.mana {
            Some((cur, most)) => format!("{name} has {cur} of {most} mana."),
            None => format!("The server says {name} is low on mana."),
        };
        let Some(source) = self.refill_source(c, now) else {
            let line = if self.stone_unread {
                format!("{name} is low on mana. A mana stone is read for its charge first.")
            } else {
                format!("{name} is low on mana and no charged mana stone or Mana Charge is in the pack.")
            };
            notes.push(line.clone());
            self.note_once(line);
            return None;
        };
        Some(Job::Recharge {
            item: id,
            source,
            why,
        })
    }

    /// The stone or charge to refill from: an Eternal Mana Charge, else the one with the most
    /// charge read, a Mana Charge whose charge is unread counting as the least. A stone whose
    /// charge is unread is not used, and the first one not read for a while is read.
    fn refill_source(&mut self, c: &Character, now: Duration) -> Option<u32> {
        let named = self.named_sources();
        let mut best: Option<(u32, u32)> = None;
        let mut to_read = None;
        let mut unread = false;
        for m in &c.mana_sources {
            if !refill_stone(&m.name, &named) {
                continue;
            }
            if self.empty_sources.get(&m.id).is_some_and(|t| now < *t) {
                continue;
            }
            if is_eternal(&m.name) {
                return Some(m.id);
            }
            // It gave its mana since its charge was read: empty, unless a newer read says not.
            match self.stones_empty.get(&m.id) {
                Some(read) if *read == m.mana => continue,
                Some(_) => {
                    self.stones_empty.remove(&m.id);
                }
                None => {}
            }
            let mana = match m.mana {
                Some(n) if n > 0 => n,
                _ if self.stones_charged.contains(&m.id) || is_charge(&m.name) => 1,
                None => {
                    unread = true;
                    if to_read.is_none()
                        && self
                            .stones_asked
                            .get(&m.id)
                            .is_none_or(|t| now.saturating_sub(*t) >= STONE_READ_EVERY)
                    {
                        to_read = Some(m.id);
                    }
                    continue;
                }
                Some(_) => continue,
            };
            if best.is_none_or(|(_, most)| mana > most) {
                best = Some((m.id, mana));
            }
        }
        self.stone_to_read = to_read.or(self.stone_to_read);
        self.stone_unread = unread;
        best.map(|(id, _)| id)
    }

    /// After a drain was heard, a carried stone that reads empty and was not read since; the
    /// recheck ends once none is left.
    fn stone_to_recheck(&mut self, c: &Character) -> Option<u32> {
        let after = self.recheck_stones?;
        let named = self.named_sources();
        let stone = c
            .mana_sources
            .iter()
            .filter(|m| refill_stone(&m.name, &named) && !is_eternal(&m.name))
            .filter(|m| m.mana == Some(0))
            .find(|m| self.stones_asked.get(&m.id).is_none_or(|t| *t < after))
            .map(|m| m.id);
        if stone.is_none() {
            self.recheck_stones = None;
        }
        stone
    }

    /// The stones the Items list names, none where it names none.
    fn named_sources(&self) -> Vec<String> {
        let own = &self.settings.recharge.sources;
        let default = Recharge::default().sources;
        let same = own.len() == default.len()
            && own
                .iter()
                .zip(&default)
                .all(|(a, b)| a.trim().eq_ignore_ascii_case(b));
        if same {
            Vec::new()
        } else {
            own.iter().map(|n| n.trim().to_owned()).collect()
        }
    }

    /// What the server said since the last tick about the worn items' mana and the stone used
    /// (ManaStoneManager.OnChatWindowText), once a tick.
    fn hear(&mut self, lines: &[String], now: Duration) {
        if self.heard_at == Some(now) {
            return;
        }
        self.heard_at = Some(now);
        let mut out = self
            .refill_out
            .filter(|r| now.saturating_sub(r.at) <= REFILL_TIMEOUT);
        for l in lines {
            let l = l.trim();
            let lower = l.to_ascii_lowercase();
            if let Some(rest) = l.strip_prefix("Your ") {
                let said = [" is low on mana", " is out of mana"]
                    .iter()
                    .find_map(|w| lower.find(w));
                if let Some(at) = said {
                    let name = rest.get(..at.saturating_sub(5)).unwrap_or_default();
                    self.server_low = Some(name.trim().to_owned());
                    self.refill_hold = None;
                    self.full_at_read.clear();
                    self.full_snapshot_due = false;
                    self.last_look = None;
                    continue;
                }
            }
            if l.contains("Your items are fully charged") {
                self.server_low = None;
                self.full_snapshot_due = true;
                self.refill_hold = Some(now + REFILL_HOLD);
                self.details.push(
                    "The server says the worn items are fully charged, so nothing is refilled for 2 minutes."
                        .to_owned(),
                );
            }
            if l.contains("no items equipped that need mana") {
                self.server_low = None;
                self.full_snapshot_due = true;
                // Said only for a charged stone: it keeps its charge.
                if let Some(r) = out.as_mut() {
                    r.kept = true;
                    self.stones_empty.remove(&r.source);
                    self.stones_charged.insert(r.source);
                    self.refill_hold = Some(now + REFILL_HOLD);
                }
            }
            if l.contains("The Mana Stone drains") {
                self.recheck_stones = Some(now);
            }
            if l.contains("The Mana Stone gives") {
                if let Some(r) = out.as_mut() {
                    r.gave = true;
                }
            }
        }
        if let (Some(r), Some(o)) = (self.refill_out.as_mut(), out) {
            *r = o;
        }
    }

    /// The stone used on the character gave its mana: empty from now, an Eternal Mana Charge
    /// excepted, though its charge still reads what it did.
    fn mark_empty(&mut self, c: &Character, source: u32) {
        let Some(m) = c.mana_sources.iter().find(|m| m.id == source) else {
            return;
        };
        if is_eternal(&m.name) {
            return;
        }
        self.stones_charged.remove(&source);
        self.stones_empty.insert(source, m.mana);
    }

    /// The refill to send: the stone used on the character, which refills every worn item. It is
    /// never used on an item, which an empty stone would drain.
    fn refill_action<A: From<Command>>(
        &mut self,
        c: &Character,
        item: u32,
        source: u32,
        now: Duration,
    ) -> Action<A> {
        self.sent = Some(Sent::Recharge { item, source });
        self.refill_out = Some(RefillOut {
            source,
            at: now,
            gave: false,
            kept: false,
        });
        let it = c.item(item).map_or("an item", |i| i.name.as_str());
        let src = c
            .mana_sources
            .iter()
            .find(|m| m.id == source)
            .map_or("a mana stone", |m| m.name.as_str());
        command(
            ActionKind::Use,
            Command::UseOn {
                item: source,
                target: c.id,
            },
            &format!("using {src} on yourself for {it}"),
        )
        .with_timeout(REFILL_TIMEOUT)
    }

    /// The answer to a refill.
    fn refill_answered(
        &mut self,
        c: &Character,
        item: u32,
        source: u32,
        answer: &Answer,
        now: Duration,
    ) {
        let out = self.refill_out.filter(|r| r.source == source);
        let eternal = c
            .mana_sources
            .iter()
            .find(|m| m.id == source)
            .is_some_and(|m| is_eternal(&m.name));
        match answer {
            Answer::Done => {
                if !out.is_some_and(|r| r.kept) {
                    self.mark_empty(c, source);
                }
                self.reread.insert(item);
                let before = c.item(item).and_then(|i| i.mana).map_or(0, |(cur, _)| cur);
                self.refills.insert(item, (source, before));
            }
            // The client not ready for it (a swing, a move under way): tried again later.
            Answer::Failed(why) | Answer::Refused(why)
                if why.contains("refused by the client") || why == "busy" => {}
            _ if out.is_some_and(|r| r.gave) => {
                self.mark_empty(c, source);
                self.reread.insert(item);
            }
            _ => {
                let why = match answer {
                    Answer::Failed(why) | Answer::Refused(why) => {
                        format!("The answer was \"{why}\".")
                    }
                    _ => "No answer came in 8 seconds.".to_owned(),
                };
                let src = c
                    .mana_sources
                    .iter()
                    .find(|m| m.id == source)
                    .map_or("The mana stone", |m| m.name.as_str());
                let (aside, words) = if eternal {
                    (ETERNAL_AGAIN, "20 seconds")
                } else {
                    (STONE_ASIDE, "5 minutes")
                };
                self.notes.push(format!(
                    "{src} could not refill your items and is set aside for {words}. {why}"
                ));
                self.empty_sources.insert(source, now + aside);
            }
        }
    }

    /// With the macro off, whether Recharge Items works: Auto-Buff and Auto-Heal are both off.
    fn works_off_duty(&self) -> bool {
        let r = &self.settings.recharge;
        r.on && r.macro_off && !self.heal_running && !self.recharge_only
    }

    /// A worn item whose mana is due to be read.
    fn mana_due(&self, c: &Character, now: Duration) -> Option<u32> {
        if !self.settings.recharge.on {
            return None;
        }
        let every = self.settings.recharge.read_every;
        if self.reads_from.is_some_and(|t| now < t) {
            return None;
        }
        c.equipped
            .iter()
            .filter(|it| !self.no_mana.contains(&it.id))
            .filter(|it| self.read_retry.get(&it.id).is_none_or(|t| now >= *t))
            .find(|it| {
                self.reread.contains(&it.id)
                    || self
                        .read_at
                        .get(&it.id)
                        .is_none_or(|t| now.saturating_sub(*t) >= every)
            })
            .map(|it| it.id)
    }

    /// A worn item never read here whose appraisal is fresh (another's read) counts as read.
    fn note_fresh_reads(&mut self, c: &Character, now: Duration) {
        for it in &c.equipped {
            if self.read_at.contains_key(&it.id) || self.reread.contains(&it.id) {
                continue;
            }
            let Some(a) = it.appraised.as_ref().filter(|a| a.ago < READ_FRESH) else {
                continue;
            };
            self.read_at.insert(it.id, now.saturating_sub(a.ago));
            if it.mana.is_none_or(|(_, most)| most == 0) {
                self.no_mana.insert(it.id);
            }
        }
    }

    /// Note what an appraisal told: an item with no mana is not read again.
    fn after_read(&mut self, c: &Character, item: u32, now: Duration) {
        if c.mana_sources.iter().any(|m| m.id == item) {
            return;
        }
        self.reread.remove(&item);
        self.read_at.insert(item, now);
        // A refill that left the mana where it was: that source is set aside.
        if let Some((source, before)) = self.refills.remove(&item) {
            let after = c.item(item).and_then(|i| i.mana).map_or(0, |(cur, _)| cur);
            if after <= before {
                let src = c
                    .mana_sources
                    .iter()
                    .find(|m| m.id == source)
                    .map_or("The mana stone", |m| m.name.as_str());
                let it = c.item(item).map_or("the item", |i| i.name.as_str());
                self.notes.push(format!("{src} did not refill {it}."));
                self.empty_sources
                    .insert(source, now + Duration::from_secs(600));
            }
        }
        if c.item(item)
            .is_some_and(|it| it.mana.is_none_or(|(_, most)| most == 0))
        {
            self.no_mana.insert(item);
        }
    }

    fn character<'a>(view: &View<'a>) -> Option<&'a Arc<Character>> {
        view.world.character.as_ref()
    }

    /// The character without the casters left out, unless none is left, and without the spells
    /// the server refused for their components.
    fn own(&self, view: &View<'_>) -> Option<Character> {
        let mut c = Self::character(view)?.as_ref().clone();
        let good: Vec<u32> = c
            .pack_casters
            .iter()
            .copied()
            .filter(|id| !self.bad_casters.out(*id, view.now))
            .collect();
        if !good.is_empty() {
            c.pack_casters = good;
        }
        if self.no_components.values().any(|t| view.now < *t) {
            let mut book = c.book.as_ref().clone();
            for (id, t) in &self.no_components {
                if view.now < *t {
                    book.known.remove(id);
                }
            }
            c.book = Arc::new(book);
        }
        Some(c)
    }

    /// The game's line for the cast out: it landed, whoever has the turn when its answer comes.
    fn hear_cast(&mut self, view: &View<'_>) {
        let Some(Sent::Cast { spell, .. }) = &self.sent else {
            return;
        };
        let Some(sp) = Self::character(view).and_then(|c| c.book.catalogue.spells.get(spell))
        else {
            return;
        };
        self.landed |= view.world.loot_lines.iter().any(|l| {
            l.strip_prefix("You cast ")
                .and_then(|l| l.strip_prefix(sp.name.as_str()))
                .is_some_and(|l| l.starts_with(" on ") || l.starts_with(','))
        });
    }
}

/// An Eternal Mana Charge: never used up, the first choice to refill from.
fn is_eternal(name: &str) -> bool {
    name.trim().to_ascii_lowercase().starts_with("eternal mana")
}

/// A Mana Charge, bought charged to refill gear.
fn is_charge(name: &str) -> bool {
    name.to_ascii_lowercase().contains("mana charge")
}

/// What Recharge Items may refill from (ManaStoneManager.IsRefillStone): the charges, and the
/// ordinary stones where the Items list names none, or the stones it names. A special stone
/// (Aligned, Aetheria, Unstable, Adjanite) only where it is named.
fn refill_stone(name: &str, named: &[String]) -> bool {
    is_eternal(name)
        || is_charge(name)
        || if named.is_empty() {
            crate::rynth_loot::is_mana_stone(name)
        } else {
            named.iter().any(|n| n.eq_ignore_ascii_case(name.trim()))
        }
}

/// The code in a failure's text ("failed (0x0402)").
pub(crate) fn code_of(why: &str) -> Option<u32> {
    let hex = why.split("0x").nth(1)?;
    let hex: String = hex.chars().take_while(char::is_ascii_hexdigit).collect();
    u32::from_str_radix(&hex, 16).ok()
}

/// What a refusal the server gives means, when casting again can't mend it.
pub(crate) fn hopeless(code: u32) -> Option<&'static str> {
    Some(match code {
        0x03FE => "this character doesn't know the spell.",
        0x03FF => "the spell can't be cast on that.",
        0x0400 => "a component is missing.",
        0x0403 => "the target is gone.",
        0x0407 => "it can't be cast outside.",
        0x0408 => "it can't be cast inside.",
        _ => return None,
    })
}

impl<C: From<Command>> Activity<C> for AutoBuff {
    fn log_cat(&self) -> LogCat {
        LogCat::Buffing
    }

    fn id(&self) -> &str {
        "auto-buff"
    }

    fn name(&self) -> &str {
        "Auto-Buff"
    }

    fn priority(&self) -> Priority {
        Priority::Buffs
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::SelfBuff)
    }

    // Recharge Items goes on while the bot runs: with Auto-Buff off, Auto-Heal keeps it going.
    fn runs_under(&self) -> Option<BotFeature> {
        Some(BotFeature::Vitals)
    }

    // Told before each tick; while Auto-Buff is on but waits, the controller holds it whole.
    fn follow(&mut self, running: &dyn Fn(BotFeature) -> bool) {
        self.heal_running = running(BotFeature::Vitals);
        let only = !running(BotFeature::SelfBuff) && self.heal_running;
        if std::mem::replace(&mut self.recharge_only, only) != only {
            self.last_look = None;
            if only {
                self.job = None;
                self.showing = None;
            }
        }
    }

    fn gives_way_to_heals(&self) -> bool {
        true
    }

    // A round is under way while a buff is to be cast, shows, or waits for mana or for a read.
    fn buff_run(&mut self, view: &View<'_>) -> Option<BuffRun> {
        if view.world.fight.on() && (self.fight_held || crate::fight::under_heal_at(view.world)) {
            return None;
        }
        let c = self.own(view)?;
        if self
            .last_look
            .is_none_or(|t| view.now.saturating_sub(t) >= Duration::from_secs(1))
        {
            self.look(&c, view.now);
        }
        if self.hold_casting.is_some() {
            return None;
        }
        let waits_for = self.mana_line.as_ref().and(self.mana_needed);
        let under_way = waits_for.is_some()
            || matches!(self.job, Some(Job::Cast { .. }))
            || self.showing.is_some()
            || (self.round.is_some() && !self.unread.is_empty());
        under_way.then_some(BuffRun { waits_for })
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::BuffLanded]
    }

    fn stall_after(&self) -> Duration {
        Duration::from_secs(90)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let c = self.own(view)?;
        let now = view.now;
        let fighting = view.world.fight.on();
        let turned = std::mem::replace(&mut self.fighting, fighting) != fighting;
        // A new look each second, and at once after an answer.
        if turned
            || self
                .last_look
                .is_none_or(|t| now.saturating_sub(t) >= Duration::from_secs(1))
        {
            self.look(&c, now);
        }
        self.fight_held = self.hold_for_fight(view, now);
        let want = self.wants(&c);
        // The coma's one turn for the others.
        if self.coma_yields(want.is_some(), now) {
            return None;
        }
        want
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let Some(c) = self.own(view) else {
            return Step::Working;
        };
        let now = view.now;
        if self.fight_held {
            return match self.hands_for_fight(&c) {
                Some((id, cmd)) => self.put_back(&c, now, id, cmd, " for the fight"),
                None => Step::Working,
            };
        }
        if let Some(sh) = self.showing.clone() {
            let counted = without_lent_caster(&c, self.round);
            let sp = c.book.catalogue.spells.get(&sh.spell);
            let difficulty = sp.map_or(0, |s| s.difficulty);
            let m = margin(sp.and_then(|s| s.duration), self.settings.idle_top_up);
            let shown =
                counted_against(&counted, &self.settings, sh.family.category, difficulty, m)
                    .is_some_and(|e| e.difficulty >= difficulty && e.left.is_none_or(|l| l > m));
            if shown {
                self.showing = None;
                self.tries.remove(&(sh.family, None));
                self.last_look = None;
            } else if now < sh.until {
                return Step::Working;
            } else {
                let name = c
                    .book
                    .catalogue
                    .spells
                    .get(&sh.spell)
                    .map_or_else(String::new, |s| s.name.clone());
                self.showing = None;
                self.last_look = None;
                let key = (sh.family, None);
                let n = self.tries.entry(key).or_insert(0);
                *n += 1;
                if *n >= UNSHOWN_TRIES {
                    let tries = *n;
                    self.tries.remove(&key);
                    // One still on from before is cast again once it has run out.
                    let wait = counted
                        .effects
                        .iter()
                        .filter(|e| e.category == sh.family.category && e.source.is_none())
                        .find(|e| e.difficulty >= difficulty)
                        .and_then(|e| e.left)
                        .map_or(UNSHOWN_REST, |l| {
                            UNSHOWN_REST.min(l + Duration::from_secs(1))
                        });
                    self.skip(
                        key,
                        now + wait,
                        Skip::NeverShowed {
                            spell: name,
                            tries,
                            wait,
                        },
                    );
                } else {
                    self.notes.push(format!(
                        "{name} was cast and did not show on you, so it is cast again."
                    ));
                }
            }
        }
        if c.busy {
            let since = *self.busy_since.get_or_insert(now);
            if now.saturating_sub(since) < BUSY_STALE {
                return Step::Working;
            }
            let line =
                "The client has been busy for 10 seconds, so Auto-Buff steps aside for 30 seconds."
                    .to_owned();
            self.notes.push(line.clone());
            self.hold_casting = Some((now + Duration::from_secs(30), line));
            self.busy_since = None;
            self.last_look = None;
            return Step::Working;
        }
        self.busy_since = None;
        if c.stance == Stance::Magic {
            self.stance_tries = 0;
        }
        if self.last_look != Some(now) {
            self.look(&c, now);
        }
        if self.mana_line.is_some() {
            return Step::Working;
        }
        let Some(job) = self.job.clone() else {
            // Nothing more to do: put back what the round changed.
            let Some(r) = self.round else {
                return Step::Done("nothing is due".into());
            };
            if let Some((id, cmd)) = r.hands.next_back(&c) {
                return self.put_back(&c, now, id, cmd, "");
            }
            if r.from_peace && c.stance != Stance::Peace {
                self.sent = Some(Sent::Stance);
                self.round = Some(Round {
                    from_peace: false,
                    ..r
                });
                return Step::Act(command(
                    ActionKind::Mode,
                    Command::Fight(false),
                    "going back to peace",
                ));
            }
            self.round = None;
            self.cast_this_round.clear();
            if r.cast > 0 {
                let n = if r.cast == 1 {
                    "1 buff".to_owned()
                } else {
                    format!("{} buffs", r.cast)
                };
                self.routine.push((
                    crate::activity::Routine::Progress,
                    format!("The rebuff is done, with {n} cast."),
                ));
            }
            return Step::Done(match r.cast {
                1 => "one buff was cast".to_owned(),
                n => format!("{n} buffs were cast"),
            });
        };
        match job {
            Job::Ration {
                pot, dried, have, ..
            } => {
                if !c.items_ready {
                    return Step::Working;
                }
                self.job = None;
                if !self.ration_send(have, now) {
                    return Step::Working;
                }
                self.sent = Some(Sent::Ration);
                Step::Act(command(
                    ActionKind::Use,
                    Command::UseOn {
                        item: pot,
                        target: dried,
                    },
                    &format!("cooking field rations, {have} left"),
                ))
            }
            Job::UseItem { item, name, .. } => {
                if !c.items_ready {
                    return Step::Working;
                }
                self.note_use(name, now);
                self.job = None;
                self.sent = Some(Sent::UseItem);
                Step::Act(command(
                    ActionKind::Use,
                    Command::Use(item),
                    &format!("using {name}"),
                ))
            }
            Job::Recharge { item, source, .. } => {
                Step::Act(self.refill_action(&c, item, source, now))
            }
            Job::Cast {
                name,
                family,
                spell,
                item,
                armor,
                ..
            } => {
                if c.stance != Stance::Magic
                    && c.caster.is_some()
                    && self.stance_tries >= STANCE_TRIES
                {
                    let line = format!("Auto-Buff could not switch to magic mode after {STANCE_TRIES} attempts. Paused for 30 seconds.");
                    self.notes.push(line.clone());
                    self.hold_casting = Some((now + Duration::from_secs(30), line));
                    self.stance_tries = 0;
                    self.last_look = None;
                    return Step::Working;
                }
                let round = self.round.get_or_insert(Round {
                    cast: 0,
                    from_peace: c.stance == Stance::Peace,
                    regular: self.due_now,
                    ..Round::default()
                });
                if c.stance != Stance::Magic {
                    if c.caster.is_some() {
                        self.stance_tries += 1;
                        self.sent = Some(Sent::Stance);
                        return Step::Act(command(
                            ActionKind::Mode,
                            Command::Fight(true),
                            "switching to magic mode to cast",
                        ));
                    }
                    if let (true, Some(&caster)) =
                        (self.settings.swap_to_caster, c.pack_casters.first())
                    {
                        if !c.items_ready {
                            return Step::Working;
                        }
                        // Learned again at each swap: the hands' spells can change.
                        self.hand_skills = Some(HandSkills {
                            hands: (c.weapon, c.off_hand),
                            before: c.skills.iter().map(|(k, s)| (*k, s.current)).collect(),
                            gives: None,
                        });
                        round.hands.take(&c);
                        round.putting_back = false;
                        round.failed = 0;
                        self.sent = Some(Sent::Wield(caster));
                        return Step::Act(
                            command(
                                ActionKind::Use,
                                Command::Wield(caster),
                                "holding a caster to cast",
                            )
                            .yielding(),
                        );
                    }
                    let why = NO_CASTER.to_owned();
                    self.note_once(why.clone());
                    self.hold_casting = Some((now + Duration::from_secs(60), why));
                    self.last_look = None;
                    return Step::Working;
                }
                let sp = c.book.catalogue.spells.get(&spell);
                let spell_name = sp.map_or_else(|| name.clone(), |s| s.name.clone());
                let what = match item.and_then(|i| c.item(i)) {
                    Some(it) => format!("casting {spell_name} on {}", it.name),
                    None if !armor.is_empty() => {
                        format!("casting {spell_name} on yourself for all your armor")
                    }
                    None => format!("casting {spell_name}"),
                };
                if self
                    .last_cast
                    .is_some_and(|t| now.saturating_sub(t) < self.settings.cast_interval)
                {
                    return Step::Working;
                }
                // An armor spell cast on oneself names the character as its target, and so does
                // a fellowship's spell that is not cast on oneself, lest it go on what is
                // selected.
                let shared = c.book.catalogue.fellowship.contains(&spell)
                    && sp.is_some_and(|s| s.family.aim != Aim::Caster);
                let target = item.or_else(|| (!armor.is_empty() || shared).then_some(c.id));
                self.last_cast = Some(now);
                self.landed = false;
                self.note_short(&c, family, LOWER, now);
                self.routine.push((
                    crate::activity::Routine::Casting,
                    format!("Casting: {name}"),
                ));
                self.sent = Some(Sent::Cast {
                    name,
                    family,
                    spell,
                    item,
                    armor,
                });
                Step::Act(command(
                    ActionKind::Cast,
                    Command::Cast { spell, target },
                    &what,
                ))
            }
        }
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        self.hear(&view.world.loot_lines, now);
        self.last_look = None;
        let c = self.own(view).unwrap_or_default();
        let Some(sent) = self.sent.take() else {
            return After::More;
        };
        // It goes again once the player or the activity it gave way to is done, unless it landed.
        let landed = std::mem::take(&mut self.landed) && matches!(sent, Sent::Cast { .. });
        if answer.gave_way() && !landed {
            return After::More;
        }
        let failure = match answer {
            _ if landed => None,
            Answer::Done => None,
            Answer::Failed(why) | Answer::Refused(why) => Some(why.clone()),
            Answer::TimedOut => Some("no answer came".to_owned()),
        };
        // A buff item that did not take is tried again in its own time.
        if sent == Sent::UseItem {
            if let Some(why) = failure {
                self.details
                    .push(format!("A buff item was not used: {why}"));
            }
            return After::More;
        }
        // Field rations not cooked count as a try that raised nothing.
        if sent == Sent::Ration {
            if let Some(why) = failure {
                self.details
                    .push(format!("Field rations were not cooked: {why}"));
            }
            return After::More;
        }
        if let Answer::Refused(why) = answer {
            // The gate or the client refused it: no casting for a minute, or every tick would ask.
            let line = format!("Auto-Buff waits a minute: {why}");
            self.hold_casting = Some((now + Duration::from_secs(60), line));
            // A put back refused is counted and tried again like one that failed.
            if !matches!(sent, Sent::PutBack(_)) {
                return After::More;
            }
        }
        match sent {
            Sent::Cast {
                name,
                family,
                spell,
                item,
                armor,
            } => {
                let key = (family, item);
                let Some(why) = failure else {
                    if let Some(r) = self.round.as_mut() {
                        r.cast += 1;
                    }
                    self.mana_refused = 0;
                    self.cast_this_round.insert(key);
                    if let Some(f) = self.forced.as_mut() {
                        f.insert(key);
                    }
                    let sp = c.book.catalogue.spells.get(&spell);
                    let cast = ItemCast {
                        at: now,
                        lasts: c.lasts(sp.and_then(|s| s.duration)),
                        difficulty: sp.map_or(0, |s| s.difficulty),
                    };
                    let on: Vec<u32> = item.into_iter().chain(armor.iter().copied()).collect();
                    self.keep_casts(&c, spell, &on, cast.lasts);
                    match item {
                        None if !armor.is_empty() => {
                            for piece in armor {
                                self.items.insert((piece, family), cast);
                            }
                            self.tries.remove(&key);
                        }
                        Some(i) => {
                            self.items.insert((i, family), cast);
                            self.tries.remove(&key);
                        }
                        None => {
                            self.showing = Some(Showing {
                                family,
                                spell,
                                until: now + SHOW_WAIT,
                            });
                        }
                    }
                    return After::More;
                };
                let code = code_of(&why);
                if code == Some(0x0401) {
                    // An armor spell costs more for each piece worn: 10 seconds, then 20, 40, 60.
                    let wait = (10 << self.mana_refused.min(3)).min(60);
                    self.mana_refused += 1;
                    self.hold_for_mana(now, Duration::from_secs(wait));
                    return After::More;
                }
                // An item that won't take the spell never will: it is left alone for the session.
                if let Some(i) = item {
                    let named = why.contains("cannot be cast on") || code == Some(0x03FF);
                    let again = why.contains("refused by the client")
                        && self.item_refusals.contains(&(family, i));
                    if named || again {
                        let it = c
                            .item(i)
                            .map_or_else(|| "item".to_owned(), |x| x.name.clone());
                        self.skip(
                            key,
                            Duration::MAX,
                            Skip::ItemRefused {
                                family: name,
                                item: it,
                            },
                        );
                        return After::More;
                    }
                    if why.contains("refused by the client") {
                        self.item_refusals.insert((family, i));
                    }
                }
                // A component missing by the server's count: the next lower level goes meanwhile.
                let level = c.book.catalogue.spells.get(&spell).map_or(0, |s| s.level);
                let lower = c
                    .book
                    .catalogue
                    .spells
                    .values()
                    .any(|s| s.family == family && s.level < level && c.book.knows(s.id));
                if code == Some(0x0400) {
                    if let Some(sp) = c.book.catalogue.spells.get(&spell) {
                        let instead = if lower { LOWER } else { LEFT_OUT };
                        self.short_spells
                            .note(Some(&c), (spell, &sp.name), instead, now);
                    }
                }
                if code == Some(0x0400) && lower {
                    self.no_components.insert(spell, now + LEVEL_REST);
                    return After::More;
                }
                if let Some(h) = code.and_then(hopeless) {
                    self.skip(
                        key,
                        now + Duration::from_secs(600),
                        Skip::Refused {
                            family: name,
                            why: format!("the server said {h}"),
                        },
                    );
                    return After::More;
                }
                if why.contains("refused by the client") {
                    self.skip(
                        key,
                        now + Duration::from_secs(120),
                        Skip::Refused {
                            family: name,
                            why: "the client would not cast it.".to_owned(),
                        },
                    );
                    return After::More;
                }
                if why.contains("magic mode") || why.contains("magic stance") {
                    return After::More;
                }
                // A fizzle, too busy or no answer says nothing of the spell.
                if answer.is_soft() {
                    return After::More;
                }
                // A refusal of the server's: the same spell again, a few times.
                let n = self.tries.entry(key).or_insert(0);
                *n += 1;
                if *n >= TRIES {
                    let tries = *n;
                    self.tries.remove(&key);
                    let spell = c
                        .book
                        .catalogue
                        .spells
                        .get(&spell)
                        .map_or(name, |s| s.name.clone());
                    self.skip(
                        key,
                        now + Duration::from_secs(120),
                        Skip::KeptFailing { spell, tries },
                    );
                }
                After::More
            }
            Sent::Recharge { item, source } => {
                self.refill_answered(&c, item, source, answer, now);
                After::More
            }
            Sent::UseItem | Sent::Ration => After::More,
            // Asked again after 1, 2 and 4 seconds, and then as STANCE_TRIES goes.
            Sent::Stance => {
                if let Some(why) = failure {
                    let line = format!(
                        "Auto-Buff could not prepare to cast ({}).",
                        why.trim_end_matches('.')
                    );
                    self.details.push(line.clone());
                    let wait = 1 << self.stance_tries.saturating_sub(1).min(5);
                    self.hold_casting = Some((now + Duration::from_secs(wait), line));
                }
                After::More
            }
            Sent::Wield(caster) => {
                let Some(why) = failure else {
                    self.bad_casters.held(caster);
                    return After::More;
                };
                let line = format!(
                    "Auto-Buff could not prepare to cast ({}).",
                    why.trim_end_matches('.')
                );
                self.notes.push(line.clone());
                let too_low = code_of(&why) == Some(crate::character::SKILL_TOO_LOW);
                let left_out = self.bad_casters.failed(caster, now, too_low, WAND_REST);
                let more = c.pack_casters.iter().any(|id| *id != caster);
                if left_out && more {
                    self.notes.push(
                        "Auto-Buff will skip this casting weapon for 30 minutes and equip the next available one."
                            .to_owned(),
                    );
                    return After::More;
                }
                let wait = if left_out {
                    Duration::from_secs(60)
                } else {
                    WIELD_AGAIN
                };
                self.hold_casting = Some((now + wait, line));
                After::More
            }
            Sent::PutBack(id) => {
                let Some(r) = self.round.as_mut() else {
                    return After::More;
                };
                match failure {
                    None => {
                        r.hands.forget(id);
                        r.failed = 0;
                    }
                    Some(why) => {
                        r.failed += 1;
                        r.not_before = now + PUT_BACK_WAIT;
                        if r.failed >= PUT_BACK_TRIES {
                            r.hands.forget(id);
                            r.failed = 0;
                            let name = c.item(id).map_or("The weapon", |i| i.name.as_str());
                            self.notes
                                .push(format!("{name} could not be put back in hand: {why}"));
                        }
                    }
                }
                After::More
            }
        }
    }

    // Worn items are read beside the turn: what is on one before a buff goes on it, then each
    // one's mana when it is due.
    fn background(&mut self, view: &View<'_>) -> Option<Action<C>> {
        if self.reading.is_some() {
            return None;
        }
        let c = self.own(view)?;
        let now = view.now;
        if self
            .last_look
            .is_none_or(|t| now.saturating_sub(t) >= Duration::from_secs(1))
        {
            self.look(&c, now);
        }
        self.reads_from.get_or_insert(now + READS_AFTER);
        self.note_fresh_reads(&c, now);
        let ready = |i: &u32| self.read_retry.get(i).is_none_or(|t| now >= *t);
        let (item, what) = match self.unread.iter().copied().find(ready) {
            Some(i) => {
                self.spells_read.insert(i, now);
                (i, "reading what is on")
            }
            // In a fight nothing goes beside combat's attacks but a read a buff waits for.
            None if view.world.fight.on() => return None,
            None => match self.mana_due(&c, now) {
                Some(i) => (i, "reading the mana of"),
                None => {
                    let stone = self.stone_to_read.take()?;
                    self.stones_asked.insert(stone, now);
                    (stone, "reading the charge of")
                }
            },
        };
        self.reading = Some(item);
        let name = c
            .item(item)
            .map(|i| i.name.as_str())
            .or_else(|| {
                c.mana_sources
                    .iter()
                    .find(|m| m.id == item)
                    .map(|m| m.name.as_str())
            })
            .unwrap_or("an item");
        Some(
            Action::command(
                ActionKind::Use,
                None,
                C::from(Command::Appraise(item)),
                format!("{what} {name}"),
            )
            .routine(),
        )
    }

    fn background_answered(&mut self, answer: &Answer, view: &View<'_>) {
        let Some(item) = self.reading.take() else {
            return;
        };
        let now = view.now;
        self.last_look = None;
        match answer {
            Answer::Done => {
                self.read_retry.remove(&item);
                let c = Self::character(view).cloned().unwrap_or_default();
                self.after_read(&c, item, now);
            }
            Answer::Failed(_) => {
                self.no_mana.insert(item);
            }
            // Refused: a stone is asked again at the next look.
            Answer::Refused(_) if self.stones_asked.contains_key(&item) => {
                self.stones_asked.remove(&item);
            }
            // Lost on the way or refused: tried again in a while.
            Answer::TimedOut | Answer::Refused(_) => {
                self.read_retry.insert(item, now + READ_RETRY);
            }
        }
    }

    // The server's lines about the worn items' mana and the stone used.
    fn see(&mut self, view: &View<'_>) {
        self.hear(&view.world.loot_lines, view.now);
    }

    // With the macro off (Auto-Buff and Auto-Heal both off), Recharge Items goes on when the Rynth
    // looter's Mana tap with macro off is on: the worn items' reads and the refill, one at a time.
    fn off_duty(&mut self, view: &View<'_>) -> Option<Action<C>> {
        if !self.works_off_duty() {
            self.off_idle = None;
            self.off_waking = None;
            return None;
        }
        let now = view.now;
        if self.off_idle.is_some_and(|t| now < t) {
            return None;
        }
        if self.off_idle.take().is_some() {
            self.off_waking = Some(now);
        }
        if self
            .off_waking
            .is_some_and(|t| now.saturating_sub(t) < OFF_DUTY_WAKE)
        {
            return None;
        }
        self.off_waking = None;
        self.hear(&view.world.loot_lines, now);
        let c = Self::character(view)?.clone();
        if self.sent.is_some() || self.reading.is_some() {
            return None;
        }
        let named = self.named_sources();
        if !c.mana_sources.iter().any(|m| refill_stone(&m.name, &named)) {
            self.off_idle = Some(now + OFF_DUTY_IDLE);
            return None;
        }
        self.empty_sources.retain(|_, until| *until > now);
        let mut notes = Vec::new();
        if let Some(Job::Recharge { item, source, .. }) = self.recharge_job(&c, now, &mut notes) {
            return Some(self.refill_action(&c, item, source, now));
        }
        if view.world.fight.on() {
            return None;
        }
        self.reads_from.get_or_insert(now + READS_AFTER);
        self.note_fresh_reads(&c, now);
        let (item, what) = match self.mana_due(&c, now) {
            Some(i) => (i, "reading the mana of"),
            None => {
                let stone = self.stone_to_read.take()?;
                self.stones_asked.insert(stone, now);
                (stone, "reading the charge of")
            }
        };
        self.reading = Some(item);
        let name = c
            .item(item)
            .map(|i| i.name.as_str())
            .or_else(|| {
                c.mana_sources
                    .iter()
                    .find(|m| m.id == item)
                    .map(|m| m.name.as_str())
            })
            .unwrap_or("an item");
        Some(
            Action::command(
                ActionKind::Use,
                None,
                C::from(Command::Appraise(item)),
                format!("{what} {name}"),
            )
            .routine(),
        )
    }

    fn off_duty_answered(&mut self, answer: &Answer, view: &View<'_>) {
        let now = view.now;
        self.hear(&view.world.loot_lines, now);
        if self.reading.is_some() {
            Activity::<C>::background_answered(self, answer, view);
            return;
        }
        if let Some(Sent::Recharge { item, source }) = self.sent.take() {
            let c = Self::character(view).cloned().unwrap_or_default();
            self.refill_answered(&c, item, source, answer, now);
        }
    }

    fn off_duty_wanted(&self) -> bool {
        self.works_off_duty() && self.off_idle.is_none()
    }

    /// A death strips the spells cast on worn items, as RynthAi found in play: the records of
    /// them go, and each item is read again before its next buff.
    fn observe(&mut self, view: &View<'_>) {
        self.hear_cast(view);
        let deaths = view.world.deaths;
        if self.deaths.is_some_and(|d| deaths > d) {
            self.items.clear();
            self.kept.set(Vec::new());
            self.spells_read.clear();
            self.seen_on.clear();
            self.dispelled.clear();
            self.died_at = Some(view.now);
            self.last_look = None;
            self.details.push(
                "The character died: each worn item is read again for its buffs before they are cast."
                    .to_owned(),
            );
        }
        self.deaths = Some(deaths);
    }

    fn reset(&mut self) {
        self.showing = None;
        self.sent = None;
        self.reading = None;
        self.reads_from = None;
        self.round = None;
        self.cast_this_round.clear();
        self.due_now = false;
        self.need.set(false);
        self.forced = None;
        self.job = None;
        self.last_look = None;
        self.busy_since = None;
        self.seen_on.clear();
        self.dispelled.clear();
        self.job_dispelled = false;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn take_details(&mut self) -> Vec<String> {
        std::mem::take(&mut self.details)
    }

    fn take_passed(&mut self) -> Vec<components::PassedOver> {
        self.short_spells.take()
    }

    fn take_routine(&mut self) -> Vec<(crate::activity::Routine, String)> {
        std::mem::take(&mut self.routine)
    }

    fn set_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        match (key, value) {
            ("rebuff", "force") => self.force_rebuff(true),
            ("rebuff", "cancel") => self.force_rebuff(false),
            ("rebuff", _) => return Err("rebuff is force or cancel.".to_owned()),
            // How long before a buff ends it is cast again, and the earlier top up while idle
            // (0: none), in whole minutes: a meta's RebuffTimeRemainingSeconds and IdleBuffTopoff.
            ("rebuff_minutes" | "idle_minutes", m) => {
                let m = m
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|m| m.is_finite())
                    .ok_or_else(|| format!("{key} takes a number of minutes."))?;
                let secs = (m.clamp(0.0, 600.0) * 60.0).round();
                let d = Duration::from_secs_f64(secs);
                if key == "rebuff_minutes" {
                    self.settings.rebuff_before = d;
                } else {
                    self.settings.idle_top_up = d;
                }
                self.job = None;
                self.last_look = None;
            }
            ("refresh_minutes", m) => {
                let m = m
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("{key} takes a whole number of minutes."))?;
                self.settings.refresh_under = Duration::from_secs(u64::from(m.min(600)) * 60);
                self.job = None;
                self.last_look = None;
            }
            (
                "recast_dispelled" | "skip_unusable" | "use_buff_items" | "fellowship_buffs"
                | "wand_defense",
                v,
            ) => {
                let on = crate::loot::yes_no(key, v)?;
                match key {
                    "recast_dispelled" => self.settings.recast_dispelled = on,
                    "skip_unusable" => self.settings.skip_unusable = on,
                    "use_buff_items" => self.settings.use_items = on,
                    "wand_defense" => self.settings.wand_defense = on,
                    _ => self.settings.fellowship = on,
                }
                self.job = None;
                self.last_look = None;
            }
            ("cast_interval_ms", v) => {
                let ms = v
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| format!("{key} takes a whole number of milliseconds."))?;
                self.settings.cast_interval = Duration::from_millis(ms.min(1500));
            }
            ("make_rations_below", v) => {
                let n = v
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("{key} takes a whole number."))?;
                self.settings.make_rations_below = n.min(100);
                self.job = None;
                self.last_look = None;
            }
            ("cast_over_item_buffs", v) => {
                self.settings.cast_over_item_buffs = crate::loot::yes_no(key, v)?;
                self.job = None;
                self.last_look = None;
            }
            ("level_skills", v) => {
                self.settings.levels = Some(SpellLevels::parse(v)?);
                self.job = None;
                self.last_look = None;
            }
            // The families never cast, a name a line.
            ("skip", v) => {
                self.settings.skip = v
                    .lines()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
                    .collect();
                self.job = None;
                self.last_look = None;
            }
            ("profile", name) => {
                if name.trim().is_empty() {
                    return Err("A buff profile needs its name.".to_owned());
                }
                self.settings.profile = name.to_owned();
                self.job = None;
                self.last_look = None;
            }
            // The Items window's No buff on an item, by name, and off again.
            ("never", name) | ("buff", name) => {
                let name = name.trim();
                if name.is_empty() {
                    return Err("An item to buff or not needs its name.".to_owned());
                }
                set_never(&mut self.settings.buffed, name, key == "never");
                self.job = None;
                self.last_look = None;
            }
            // Recharge Items from the Items window: on or off, and its line in percent.
            ("recharge", v) => {
                self.settings.recharge.on = match v {
                    "yes" | "true" | "on" => true,
                    "no" | "false" | "off" => false,
                    _ => return Err("recharge is yes or no.".to_owned()),
                };
                self.job = None;
                self.last_look = None;
            }
            // The Rynth looter's Mana tap with macro off: Recharge Items goes on with the macro off.
            ("recharge_macro_off", v) => {
                self.settings.recharge.macro_off = match v {
                    "yes" | "true" | "on" => true,
                    "no" | "false" | "off" => false,
                    _ => return Err("recharge_macro_off is yes or no.".to_owned()),
                };
            }
            ("recharge_below", v) => {
                let p = v
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| "recharge_below is a percent.".to_owned())?;
                self.settings.recharge.below_percent = p.clamp(1, 99);
                self.last_look = None;
            }
            // What Recharge Items refills from, a name a line; none for the stones and charges.
            ("recharge_sources", v) => {
                let named: Vec<String> = v
                    .lines()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
                    .collect();
                self.settings.recharge.sources = if named.is_empty() {
                    Recharge::default().sources
                } else {
                    named
                };
                self.last_look = None;
            }
            _ => return Err(format!("Auto-Buff has no setting {key}.")),
        }
        Ok(())
    }

    fn report(&self) -> Report {
        self.report.clone()
    }
}

/// Whether `i` was last appraised longer ago than `since`.
fn read_before(i: &crate::Item, since: Duration) -> bool {
    i.appraised.as_ref().is_some_and(|a| a.ago > since)
}

/// An action of Auto-Buff's: every one acts in the buff domain.
fn command<C: From<Command>>(kind: ActionKind, c: Command, what: &str) -> Action<C> {
    Action::command(kind, Some(AutoDomain::Buff), C::from(c), what)
}
