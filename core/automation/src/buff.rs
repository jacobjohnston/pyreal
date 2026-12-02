//! Auto-Buff: keeps the character's own buffs up from a profile of spell families, each at the
//! best level it casts reliably in this world's era, and Recharge Items keeps its worn items'
//! mana up from stones and charges.
//!
//! The profile's families are cast in pyramid order (the buffs that raise the casting skills
//! first, so the rest are cast at the levels the raised skills reach), each again a set time
//! before it runs out, or earlier while the character is idle. What can't be cast is skipped with
//! the reason, and the components a round needs are counted before it starts.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind};
use crate::activity::{Activity, After, Answer, Priority, Report, Signal, Step, View, Want};
use crate::character::{Aim, Character, FamilyKey, Spell, Stance};
use crate::clock::Budget;
use crate::command::Command;
use crate::components::{self, Cast};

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
    /// How often a worn item's mana is read again.
    pub read_every: Duration,
}

impl Default for Recharge {
    fn default() -> Self {
        Self {
            on: true,
            below_percent: 25,
            sources: vec!["Mana Charge".into(), "Mana Stone".into()],
            read_every: Duration::from_secs(300),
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
    /// How far the character's skill must be over a spell's difficulty to cast it reliably.
    pub skill_margin: u32,
    /// The highest level cast; none for every level.
    pub max_level: Option<u32>,
    /// Buff the weapon, caster and armour worn.
    pub items: bool,
    /// Hold a caster from the pack to cast, and put the weapon back after.
    pub swap_to_caster: bool,
    pub recharge: Recharge,
    /// Families cast besides the profile's, by name.
    pub extra: Vec<String>,
    /// Families never cast, by name.
    pub skip: Vec<String>,
    /// Items named for item buffs: which buffs each takes, or none.
    pub buffed: Vec<BuffedItem>,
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

impl Default for BuffSettings {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            profile: STANDARD.to_owned(),
            rebuff_before: Duration::from_secs(300),
            idle_top_up: Duration::from_secs(900),
            skill_margin: 20,
            max_level: None,
            items: true,
            swap_to_caster: true,
            recharge: Recharge::default(),
            extra: Vec::new(),
            skip: Vec::new(),
            buffed: Vec::new(),
        }
    }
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

/// Cast first, in this order: the buffs that raise the casting skills, so the buffs after them
/// are cast at the levels the raised skills reach.
pub const PYRAMID: [&str; 6] = [
    "Creature Enchantment Mastery Self",
    "Focus Self",
    "Willpower Self",
    "Item Enchantment Mastery Self",
    "Life Magic Mastery Self",
    "Mana Conversion Mastery Self",
];

/// The buffs every character wants: its attributes, its protections and its regeneration.
pub const ALWAYS: [&str; 17] = [
    "Strength Self",
    "Endurance Self",
    "Coordination Self",
    "Quickness Self",
    "Focus Self",
    "Willpower Self",
    "Armor Self",
    "Blade Protection Self",
    "Piercing Protection Self",
    "Bludgeoning Protection Self",
    "Fire Protection Self",
    "Cold Protection Self",
    "Acid Protection Self",
    "Lightning Protection Self",
    "Regeneration Self",
    "Rejuvenation Self",
    "Mana Renewal Self",
];

/// The buffs for worn items: a weapon's, a caster's and armour's. In the last era the weapon's
/// are auras cast on oneself, under the same names with "Aura of".
pub const ITEM_BUFFS: [&str; 14] = [
    "Blood Drinker",
    "Swift Killer",
    "Heart Seeker",
    "Defender",
    "Hermetic Link",
    "Spirit Drinker",
    "Impenetrability",
    "Blade Bane",
    "Piercing Bane",
    "Bludgeon Bane",
    "Flame Bane",
    "Frost Bane",
    "Acid Bane",
    "Lightning Bane",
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

/// The family names a skill's buff goes by, most likely first.
fn skill_buff_names(skill: &str) -> Vec<String> {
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

/// The [`STANDARD`] profile's families for `c`: the attributes, protections and regeneration,
/// a buff for each trained skill, and the item buffs.
#[must_use]
pub fn standard_families(c: &Character, items: bool) -> Vec<String> {
    let cat = &c.book.catalogue;
    let mut out: Vec<String> = ALWAYS.iter().map(|s| (*s).to_owned()).collect();
    for s in c.skills.values().filter(|s| s.trained) {
        if let Some(n) = skill_buff_names(&s.name)
            .into_iter()
            .find(|n| !cat.family_named(n).is_empty())
        {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(&n)) {
                out.push(n);
            }
        }
    }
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
        if !names.iter().any(|n| n.eq_ignore_ascii_case(e)) {
            names.push(e.clone());
        }
    }
    names.retain(|n| !s.skip.iter().any(|k| k.eq_ignore_ascii_case(n)));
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
                for it in &c.equipped {
                    // An item named for item buffs takes only those it names.
                    let named = s.buffed.iter().find(|b| b.names(it));
                    let takes = named.is_none_or(|b| {
                        !b.never
                            && (b.families.is_empty()
                                || b.families.iter().any(|f| {
                                    f.eq_ignore_ascii_case(n) || f.eq_ignore_ascii_case(&name)
                                }))
                    });
                    if it.item_type & types != 0 && takes {
                        out.push(Wanted {
                            name: name.clone(),
                            family: key,
                            item: Some(it.id),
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
                format!("{spell} failed {tries} times in a row. It is tried again in 2 minutes.")
            }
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
        .filter(|sp| skill.current >= sp.difficulty + s.skill_margin)
        .collect();
    if ok.is_empty() {
        let easiest = known[0];
        return Err(Skip::TooHard {
            spell: easiest.name.clone(),
            skill: family.school.skill_name(),
            needs: easiest.difficulty + s.skill_margin,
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
pub const ITEM_READ_EVERY: Duration = Duration::from_secs(120);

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
    let (wanted, _) = wanted(c, s);
    let before = if idle {
        s.idle_top_up.max(s.rebuff_before)
    } else {
        s.rebuff_before
    };
    wanted
        .into_iter()
        .map(|w| {
            let standing = match choose(c, w.family, s) {
                Err(skip) => Standing::Skipped(skip),
                Ok((sp, _)) => {
                    let m = margin(sp.duration, before);
                    match w.item {
                        None => match c.effect_in(w.family.category) {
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
                            on => standing(c, &w, sp, on.map(|e| (e.difficulty, e.left)), m),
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
    // This engine's own cast, unless an appraisal since shows it gone or weaker.
    let read_at = read.map(|r| now.saturating_sub(r.ago));
    let own = cast.filter(|ic| {
        !(read_at.is_some_and(|t| t > ic.at + Duration::from_secs(5))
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
        Standing::Due { .. } if fresh.is_none() => Standing::Unread {
            item,
            otherwise: Box::new(found),
        },
        other => other,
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
        why: String,
    },
    Recharge {
        item: u32,
        source: u32,
        why: String,
    },
    Appraise(u32),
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
    /// The weapon put away to hold a caster.
    weapon: Option<u32>,
}

/// What was sent and waits for its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sent {
    Cast {
        name: String,
        family: FamilyKey,
        spell: u32,
        item: Option<u32>,
    },
    Recharge {
        item: u32,
        source: u32,
    },
    Appraise(u32),
    Stance,
    Wield,
    PutBack,
}

/// How long a cast's buff is given to show before it is cast again.
const SHOW_WAIT: Duration = Duration::from_secs(4);
/// Tries in a row before a spell is left for a while.
const TRIES: u32 = 5;

/// The Auto-Buff activity.
#[derive(Debug)]
pub struct AutoBuff {
    pub settings: BuffSettings,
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
    /// Lines for the log.
    notes: Vec<String>,
    /// What was last said of each skip and shortage, so each is said once.
    said: BTreeSet<String>,
    report: Report,
    last_look: Option<Duration>,
    job: Option<Job>,
}

impl AutoBuff {
    #[must_use]
    pub fn new(settings: BuffSettings) -> Self {
        Self {
            settings,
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
            notes: Vec::new(),
            said: BTreeSet::new(),
            report: Report::default(),
            last_look: None,
            job: None,
        }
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

    fn skip(&mut self, key: (FamilyKey, Option<u32>), until: Duration, why: Skip) {
        self.note_once(why.sentence());
        self.skipped.insert(key, (until, why));
    }

    /// Look again at what wants doing: the next job, and the row's lines.
    fn look(&mut self, c: &Character, now: Duration) {
        self.last_look = Some(now);
        self.skipped.retain(|_, (until, _)| *until > now);
        self.empty_sources.retain(|_, until| *until > now);
        if self.hold_casting.as_ref().is_some_and(|(t, _)| *t <= now) {
            self.hold_casting = None;
        }
        let idle = !c.fighting;
        // The weapon put away to hold a caster is buffed as if still in hand.
        let held;
        let c = match self.round.and_then(|r| r.weapon) {
            Some(w) if !c.equipped.iter().any(|i| i.id == w) => {
                let mut c2 = c.clone();
                if let Some(it) = c.stowed.iter().find(|i| i.id == w) {
                    c2.equipped.push(it.clone());
                }
                held = c2;
                &held
            }
            _ => c,
        };
        let entries = plan(c, &self.settings, now, idle, &self.items);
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
        if let Some((_, why)) = &self.hold_casting {
            notes.push(why.clone());
        }
        // Recharge Items first: an item out of mana loses its spells.
        self.job = self.recharge_job(c, &mut notes);
        // What is on an item, read before a buff goes on it.
        if self.job.is_none() && self.hold_casting.is_none() {
            self.job = unread.first().map(|i| Job::Appraise(*i));
        }
        if self.job.is_none() && self.hold_casting.is_none() {
            self.job = due.first().map(|(w, spell, why)| Job::Cast {
                name: w.name.clone(),
                family: w.family,
                spell: *spell,
                item: w.item,
                why: why.clone(),
            });
        }
        if self.job.is_none() {
            self.job = self.appraise_job(c, now);
        }
        let mut doing = Vec::new();
        match (&self.job, due.len()) {
            (Some(Job::Cast { spell, item, .. }), n) => {
                let name = c
                    .book
                    .catalogue
                    .spells
                    .get(spell)
                    .map_or_else(String::new, |s| s.name.clone());
                let on = item
                    .and_then(|i| c.item(i))
                    .map_or_else(String::new, |it| format!(" on {}", it.name));
                doing.push(if n > 1 {
                    format!("Casting {name}{on}. {} more to go.", n - 1)
                } else {
                    format!("Casting {name}{on}.")
                });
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

    /// A worn item under the line and a source to refill it from.
    fn recharge_job(&mut self, c: &Character, notes: &mut Vec<String>) -> Option<Job> {
        let r = &self.settings.recharge;
        // Item use waits only for the client's own readiness (an attack swing, a move under way);
        // the stance never stops it.
        if !r.on || !c.items_ready {
            return None;
        }
        let low = c.equipped.iter().find(|it| {
            it.mana.is_some_and(|(cur, most)| {
                most > 0 && u64::from(cur) * 100 < u64::from(most) * u64::from(r.below_percent)
            }) && !self.reread.contains(&it.id)
        })?;
        let source = r.sources.iter().find_map(|want| {
            let want = want.to_lowercase();
            c.mana_sources.iter().find(|m| {
                m.name.to_lowercase().contains(&want)
                    && m.mana != Some(0)
                    && !self.empty_sources.contains_key(&m.id)
            })
        });
        let Some(source) = source else {
            let line = format!(
                "{} is low on mana and no {} is in the pack.",
                low.name,
                or_list(&r.sources)
            );
            notes.push(line.clone());
            self.note_once(line);
            return None;
        };
        let (cur, most) = low.mana.unwrap_or_default();
        Some(Job::Recharge {
            item: low.id,
            source: source.id,
            why: format!("{} has {cur} of {most} mana.", low.name),
        })
    }

    /// A worn item whose mana is due to be read.
    fn appraise_job(&mut self, c: &Character, now: Duration) -> Option<Job> {
        if !self.settings.recharge.on {
            return None;
        }
        let every = self.settings.recharge.read_every;
        c.equipped
            .iter()
            .filter(|it| !self.no_mana.contains(&it.id))
            .find(|it| {
                self.reread.contains(&it.id)
                    || self
                        .read_at
                        .get(&it.id)
                        .is_none_or(|t| now.saturating_sub(*t) >= every)
            })
            .map(|it| Job::Appraise(it.id))
    }

    /// Note what an appraisal told: an item with no mana is not read again.
    fn after_read(&mut self, c: &Character, item: u32, now: Duration) {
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
}

fn or_list(names: &[String]) -> String {
    match names {
        [] => "mana stone".to_owned(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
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

    fn signals(&self) -> &[Signal] {
        &[Signal::BuffLanded]
    }

    fn stall_after(&self) -> Duration {
        Duration::from_secs(90)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let c = Self::character(view)?.clone();
        let now = view.now;
        // A new look each second, and at once after an answer.
        if self
            .last_look
            .is_none_or(|t| now.saturating_sub(t) >= Duration::from_secs(1))
        {
            self.look(&c, now);
        }
        if self.showing.is_some() {
            return Some(Want::because("A buff was cast and is about to show."));
        }
        match &self.job {
            Some(Job::Cast { why, .. } | Job::Recharge { why, .. }) => {
                return Some(Want::because(why.clone()))
            }
            Some(Job::Appraise(_)) => {
                return Some(Want::because("A worn item's mana is due to be read."))
            }
            None => {}
        }
        let r = self.round?;
        Some(Want::because(if r.weapon.is_some() {
            "The weapon goes back in hand."
        } else if r.from_peace && c.stance != Stance::Peace {
            "Back to peace after buffing."
        } else {
            "The round of buffs is finished."
        }))
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let Some(c) = Self::character(view).cloned() else {
            return Step::Working;
        };
        let now = view.now;
        if let Some(sh) = self.showing.clone() {
            let shown = c.effect_in(sh.family.category).is_some_and(|e| {
                let sp = c.book.catalogue.spells.get(&sh.spell);
                e.difficulty >= sp.map_or(0, |s| s.difficulty)
                    && e.left.is_none_or(|l| {
                        l > margin(sp.and_then(|s| s.duration), self.settings.idle_top_up)
                    })
            });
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
                self.notes.push(format!(
                    "{name} was cast and did not show on you, so it is cast again."
                ));
                self.showing = None;
                self.last_look = None;
            }
        }
        if c.busy {
            return Step::Working;
        }
        if self.last_look != Some(now) {
            self.look(&c, now);
        }
        let Some(job) = self.job.clone() else {
            // Nothing more to do: put back what the round changed.
            let Some(r) = self.round else {
                return Step::Done("nothing is due".into());
            };
            if let Some(w) = r.weapon {
                self.sent = Some(Sent::PutBack);
                return Step::Act(command(
                    ActionKind::Use,
                    Command::Wield(w),
                    "putting the weapon back in hand",
                ));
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
            return Step::Done(match r.cast {
                1 => "one buff was cast".to_owned(),
                n => format!("{n} buffs were cast"),
            });
        };
        match job {
            Job::Appraise(item) => {
                self.sent = Some(Sent::Appraise(item));
                self.spells_read.insert(item, now);
                let name = c.item(item).map_or("an item", |i| i.name.as_str());
                Step::Act(
                    Action::command(
                        ActionKind::Use,
                        None,
                        C::from(Command::Appraise(item)),
                        format!("reading the mana of {name}"),
                    )
                    .routine(),
                )
            }
            Job::Recharge { item, source, .. } => {
                self.sent = Some(Sent::Recharge { item, source });
                let it = c.item(item).map_or("an item", |i| i.name.as_str());
                let src = c
                    .mana_sources
                    .iter()
                    .find(|m| m.id == source)
                    .map_or("a mana stone", |m| m.name.as_str());
                Step::Act(command(
                    ActionKind::Use,
                    Command::UseOn {
                        item: source,
                        target: item,
                    },
                    &format!("refilling {it} from {src}"),
                ))
            }
            Job::Cast {
                name,
                family,
                spell,
                item,
                ..
            } => {
                let round = self.round.get_or_insert(Round {
                    cast: 0,
                    from_peace: c.stance == Stance::Peace,
                    weapon: None,
                });
                if c.stance != Stance::Magic {
                    if c.caster.is_some() {
                        self.sent = Some(Sent::Stance);
                        return Step::Act(command(
                            ActionKind::Mode,
                            Command::Fight(true),
                            "going into the magic stance to cast",
                        ));
                    }
                    if let (true, Some(&caster)) =
                        (self.settings.swap_to_caster, c.pack_casters.first())
                    {
                        if !c.items_ready {
                            return Step::Working;
                        }
                        if round.weapon.is_none() {
                            round.weapon = c.weapon;
                        }
                        self.sent = Some(Sent::Wield);
                        return Step::Act(command(
                            ActionKind::Use,
                            Command::Wield(caster),
                            "holding a caster to cast",
                        ));
                    }
                    let why = "Auto-Buff needs a wand, staff or orb to cast, and none is held or in the pack.".to_owned();
                    self.note_once(why.clone());
                    self.hold_casting = Some((now + Duration::from_secs(60), why));
                    self.last_look = None;
                    return Step::Working;
                }
                let sp = c.book.catalogue.spells.get(&spell);
                let spell_name = sp.map_or_else(|| name.clone(), |s| s.name.clone());
                let what = match item.and_then(|i| c.item(i)) {
                    Some(it) => format!("casting {spell_name} on {}", it.name),
                    None => format!("casting {spell_name}"),
                };
                self.sent = Some(Sent::Cast {
                    name,
                    family,
                    spell,
                    item,
                });
                Step::Act(command(
                    ActionKind::Cast,
                    Command::Cast {
                        spell,
                        target: item,
                    },
                    &what,
                ))
            }
        }
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        self.last_look = None;
        let c = Self::character(view).cloned().unwrap_or_default();
        let Some(sent) = self.sent.take() else {
            return After::More;
        };
        let failure = match answer {
            Answer::Done => None,
            Answer::Failed(why) | Answer::Refused(why) => Some(why.clone()),
            Answer::TimedOut => Some("no answer came".to_owned()),
        };
        if let Answer::Refused(why) = answer {
            // The gate or the client refused it: no casting for a minute, or every tick would ask.
            let line = format!("Auto-Buff waits a minute: {why}");
            self.hold_casting = Some((now + Duration::from_secs(60), line));
            return After::More;
        }
        match sent {
            Sent::Cast {
                name,
                family,
                spell,
                item,
            } => {
                let key = (family, item);
                let Some(why) = failure else {
                    if let Some(r) = self.round.as_mut() {
                        r.cast += 1;
                    }
                    let sp = c.book.catalogue.spells.get(&spell);
                    match item {
                        Some(i) => {
                            self.items.insert(
                                (i, family),
                                ItemCast {
                                    at: now,
                                    lasts: sp.and_then(|s| s.duration),
                                    difficulty: sp.map_or(0, |s| s.difficulty),
                                },
                            );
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
                    let line = "Auto-Buff waits for mana to cast the next buff.".to_owned();
                    self.note_once(line.clone());
                    self.hold_casting = Some((now + Duration::from_secs(10), line));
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
                // A fizzle, a timeout: the same spell again, a few times.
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
                match failure {
                    None => {
                        self.reread.insert(item);
                        let before = c.item(item).and_then(|i| i.mana).map_or(0, |(cur, _)| cur);
                        self.refills.insert(item, (source, before));
                    }
                    // The client not ready for it (a swing, a move under way): tried again later.
                    Some(why) if why.contains("refused by the client") || why == "busy" => {}
                    Some(why) => {
                        let src = c
                            .mana_sources
                            .iter()
                            .find(|m| m.id == source)
                            .map_or("The mana stone", |m| m.name.as_str());
                        self.notes
                            .push(format!("{src} could not refill the item: {why}"));
                        self.empty_sources
                            .insert(source, now + Duration::from_secs(600));
                    }
                }
                After::More
            }
            Sent::Appraise(item) => {
                if failure.is_some() {
                    self.no_mana.insert(item);
                } else {
                    self.after_read(&c, item, now);
                }
                After::More
            }
            Sent::Stance | Sent::Wield => {
                if let Some(why) = failure {
                    let line = format!("Auto-Buff could not get ready to cast: {why}");
                    self.notes.push(line.clone());
                    self.hold_casting = Some((now + Duration::from_secs(60), line));
                }
                After::More
            }
            Sent::PutBack => {
                if let Some(r) = self.round.as_mut() {
                    r.weapon = None;
                }
                if let Some(why) = failure {
                    self.notes
                        .push(format!("The weapon could not be put back in hand: {why}"));
                }
                After::More
            }
        }
    }

    fn reset(&mut self) {
        self.showing = None;
        self.sent = None;
        self.round = None;
        self.job = None;
        self.last_look = None;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn report(&self) -> Report {
        self.report.clone()
    }
}

/// An action of Auto-Buff's: every one acts in the buff domain.
fn command<C: From<Command>>(kind: ActionKind, c: Command, what: &str) -> Action<C> {
    Action::command(kind, Some(AutoDomain::Buff), C::from(c), what)
}
