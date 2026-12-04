//! Buff Others: a town buff bot. Players tell the character a profile's name; they join a line,
//! are told their place, and get the profile's buffs in turn. Help, list, cancel and place are
//! answered too ([`request`]). The line is kept fair ([`line`](mod@line)): a cooldown per player, a longest
//! line, an ignore list, friends first, and player killer and level rules.
//!
//! The feature is several activities over one shared state: replies by tell, the character's own
//! mana (Auto-Heal's, mana only) and buffs (Auto-Buff's), the turns of the line, walking back to
//! its post, and restocking components through Auto-Sell's vendor trip. Buffs on another player
//! are chosen as Auto-Buff chooses its own ([`buff::choose`]) among the era's spells cast on
//! another, and cast at the player's object. Components are counted by how often each burns
//! ([`components`]): the bot stops taking requests before what it carries runs out.

pub(crate) mod ai;
pub mod line;
pub mod request;
#[cfg(any(test, feature = "test-support"))]
pub mod sample;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::pace::CHAT_LINE_MAX;
use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind, Body};
use crate::activity::{Activity, After, Answer, Page, Priority, Report, Signal, Step, View, Want};
use crate::buff::{self, AutoBuff, BuffSettings, Profile};
use crate::character::{Aim, Character, Stance};
use crate::clock::Budget;
use crate::command::Command;
use crate::components::{self, Burn};
use crate::follow::distance;
use crate::heal::{AutoHeal, HealSettings};
use crate::sell::{AutoSell, Restock, SellSettings};
use crate::world::Place;

pub use ai::{AiAnswers, AiHandle};
pub use line::{Entry, Joined, Line, PkRule, Rules};
pub use request::Asked;

/// A tell to the character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tell {
    /// Who told it, as the line names them.
    pub from: String,
    /// Their character, when the line names it.
    pub id: Option<u32>,
    /// What they said.
    pub text: String,
}

/// A player the client sees.
#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub name: String,
    pub id: u32,
    pub place: Option<Place>,
    /// Their level, once appraised.
    pub level: Option<u32>,
    /// Whether they are a player killer, when the client knows.
    pub player_killer: Option<bool>,
    /// The buffs on them, when their own client says (one of the player's characters in another
    /// Pyreal on this computer); the client sees no one else's.
    pub buffs: Option<Vec<crate::follow::MateBuff>>,
    /// What they hold that the client sees: a weapon, a caster or a shield.
    pub wielded: Vec<Held>,
}

/// Something another player holds, as the client sees it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Held {
    pub id: u32,
    pub name: String,
    /// Its item type bits.
    pub item_type: u32,
    /// Its appraisal says Unenchantable.
    pub unenchantable: bool,
}

/// The players about and the character's friends.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct People {
    pub players: Vec<Person>,
    /// The friends list's names.
    pub friends: Vec<String>,
}

impl People {
    /// The player `name` (or with object `id`).
    #[must_use]
    pub fn find(&self, name: &str, id: Option<u32>) -> Option<&Person> {
        id.and_then(|i| self.players.iter().find(|p| p.id == i))
            .or_else(|| {
                let k = line::key(name);
                self.players.iter().find(|p| line::key(&p.name) == k)
            })
    }

    #[must_use]
    pub fn is_friend(&self, name: &str) -> bool {
        let k = line::key(name);
        self.friends.iter().any(|f| line::key(f) == k)
    }
}

/// Buff Others' settings.
#[derive(Debug, Clone, PartialEq)]
pub struct BuffOthersSettings {
    /// The profiles players ask for, by name: families of spells cast on another.
    pub profiles: Vec<Profile>,
    pub rules: Rules,
    /// How close a player must stand to be buffed, in metres.
    pub range: f32,
    /// How long a player out of range is waited for once asked to come closer.
    pub come_closer: Duration,
    /// Failures of one spell on one player before it is left.
    pub tries: u32,
    /// How far the skill must be over a spell's difficulty to cast it reliably.
    pub skill_margin: u32,
    /// The highest level cast; none for every level.
    pub max_level: Option<u32>,
    /// Extra friends besides the friends list, by name.
    pub friends: Vec<String>,
    /// Keep the buffs its casting needs up between players: Focus, Willpower, its schools'
    /// masteries, Mana Conversion and mana renewal. The rest of its own buffs are Auto-Buff's.
    pub own_buffs: bool,
    /// Get mana back under this percent.
    pub mana_below: u32,
    /// Warn, and restock, when components last fewer players than this.
    pub low_players: u32,
    /// Buy components at this vendor, in sight of the post; none never restocks.
    pub vendor: Option<String>,
    /// Buy enough for this many players.
    pub restock_players: u32,
    /// Other things to keep a stock of (mana potions), bought at the same vendor.
    pub restock_extra: Vec<Restock>,
    /// How far from its post it may stand before walking back, in metres.
    pub post_reach: f32,
    /// A post farther than this is too far to walk back to, in metres.
    pub walk_reach: f32,
    /// About how long one cast takes, for the wait players are told.
    pub cast_time: Duration,
    /// How often to advertise in local chat, in minutes; never less than five.
    pub advertise_minutes: u32,
    /// The advert's own words; none for the line made from the profiles.
    pub advert: Option<String>,
    /// Words that ask for several profiles and a mastery at once ("melee sword").
    pub bundles: Vec<Bundle>,
}

/// The profiles a new buff bot offers: buffs, protections, and one word for each weapon's or
/// magic school's mastery. Each world offers those whose spells it has: End of Retail its weapon
/// masteries (heavy, light, finesse, two-handed, missile), the earlier worlds theirs (sword, axe,
/// mace, spear, staff, dagger, unarmed, bow, crossbow, thrown).
#[must_use]
pub fn default_profiles() -> Vec<Profile> {
    let p = |name: &str, families: &[&str]| Profile {
        name: name.to_owned(),
        families: families.iter().map(|f| (*f).to_owned()).collect(),
    };
    let mut v = vec![
        p(
            "buffs",
            &[
                "Strength Other",
                "Endurance Other",
                "Coordination Other",
                "Quickness Other",
                "Focus Other",
                "Willpower Other",
                "Invulnerability Other",
                "Impregnability Other",
                "Magic Resistance Other",
                "Armor Other",
                "Regeneration Other",
                "Rejuvenation Other",
                "Mana Renewal Other",
            ],
        ),
        p(
            "protections",
            &[
                "Blade Protection Other",
                "Piercing Protection Other",
                "Bludgeoning Protection Other",
                "Fire Protection Other",
                "Cold Protection Other",
                "Acid Protection Other",
                "Lightning Protection Other",
            ],
        ),
    ];
    for (word, family) in MASTERIES {
        v.push(p(word, &[family]));
    }
    v.push(p("weapon", &WEAPON_BUFFS));
    v
}

/// What the help and an ask for armor say: another player's worn armor is out of the bot's reach.
pub const ARMOR_OUT_OF_REACH: &str =
    "I can't cast on the armor you wear: the game only lets me reach what you hold.";

/// Whether a tell asks for armor or item buffs by name.
fn asks_for_armor(text: &str) -> bool {
    let t = text.to_lowercase();
    ["armor", "armour", "items", "banes", "impen"]
        .iter()
        .any(|w| t.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w))
}

/// The words for buffs on what a player holds.
pub const ITEM_WORDS: [&str; 1] = ["weapon"];

/// The weapon and caster buffs, each as an aura on the player (End of Retail) or on the held
/// item itself (the earlier worlds).
pub const WEAPON_BUFFS: [&str; 6] = [
    "Aura of Blood Drinker Other|Blood Drinker",
    "Aura of Swift Killer Other|Swift Killer",
    "Aura of Heart Seeker Other|Heart Seeker",
    "Aura of Defender Other|Defender",
    "Aura of Hermetic Link Other|Hermetic Link",
    "Aura of Spirit Drinker Other|Spirit Drinker",
];

/// The mastery words and their families, for every world: each offers those it has.
pub const MASTERIES: [(&str, &str); 27] = [
    ("heavy", "Heavy Weapon Mastery Other"),
    ("light", "Light Weapon Mastery Other"),
    ("finesse", "Finesse Weapon Mastery Other"),
    ("two-handed", "Two Handed Combat Mastery Other"),
    ("missile", "Missile Weapon Mastery Other"),
    ("sword", "Sword Mastery Other"),
    ("axe", "Axe Mastery Other"),
    ("mace", "Mace Mastery Other"),
    ("spear", "Spear Mastery Other"),
    ("staff", "Staff Mastery Other"),
    ("dagger", "Dagger Mastery Other"),
    ("unarmed", "Unarmed Combat Mastery Other"),
    ("bow", "Bow Mastery Other"),
    ("crossbow", "Crossbow Mastery Other"),
    ("thrown", "Thrown Weapons Mastery Other"),
    ("war", "War Magic Mastery Other"),
    ("void", "Void Magic Mastery Other"),
    ("life", "Life Magic Mastery Other"),
    ("creature", "Creature Enchantment Mastery Other"),
    ("item", "Item Enchantment Mastery Other"),
    ("shield", "Shield Mastery Other"),
    ("dual-wield", "Dual Wield Mastery Other"),
    ("recklessness", "Recklessness Mastery Other"),
    ("sneak-attack", "Sneak Attack Mastery Other"),
    ("dirty-fighting", "Dirty Fighting Mastery Other"),
    ("summoning", "Summoning Mastery Other"),
    ("mana-conversion", "Mana Conversion Mastery Other"),
];

/// The masteries a bundle takes besides its weapon or school, as more words after it ("melee
/// heavy shield").
pub const EXTRAS: [&str; 8] = [
    "weapon",
    "shield",
    "dual-wield",
    "recklessness",
    "sneak-attack",
    "dirty-fighting",
    "summoning",
    "mana-conversion",
];

/// A word that asks for several profiles at once, and one mastery the player names after it
/// ("melee sword"): its buffs, protections and the weapon's mastery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    pub name: String,
    /// The profiles it always casts, by name.
    pub profiles: Vec<String>,
    /// The profiles a second word may name, one of which it casts too.
    pub picks: Vec<String>,
    /// The profiles more words may name, any of which it casts too.
    pub extras: Vec<String>,
}

/// The bundles a new buff bot offers: melee, missile and mage.
#[must_use]
pub fn default_bundles() -> Vec<Bundle> {
    let b = |name: &str, picks: &[&str]| Bundle {
        name: name.to_owned(),
        profiles: vec!["buffs".to_owned(), "protections".to_owned()],
        picks: picks.iter().map(|p| (*p).to_owned()).collect(),
        extras: EXTRAS.iter().map(|e| (*e).to_owned()).collect(),
    };
    vec![
        b(
            "melee",
            &[
                "heavy",
                "light",
                "finesse",
                "two-handed",
                "sword",
                "axe",
                "mace",
                "spear",
                "staff",
                "dagger",
                "unarmed",
            ],
        ),
        b("missile", &["missile", "bow", "crossbow", "thrown"]),
        b("mage", &["war", "void", "life", "creature", "item"]),
    ]
}

/// The spells of `families` the character casts on another now, and their components' burn.
fn plan_one(
    c: &Character,
    casting: &BuffSettings,
    families: &[String],
) -> (Vec<Planned>, BTreeMap<u32, Burn>) {
    let cat = &c.book.catalogue;
    let mut spells = Vec::new();
    let mut casts = Vec::new();
    for name in families {
        let Some((key, base)) = family_for(cat, name) else {
            continue;
        };
        if let Ok((sp, _)) = buff::choose(c, key, casting) {
            spells.push(Planned {
                spell: sp.id,
                name: sp.name.clone(),
                mana: sp.mana,
                types: buff::item_buff_types(&base).unwrap_or(0),
                on_item: key.aim == Aim::Item,
                target: None,
            });
            casts.push(components::cast_of(c, sp));
        }
    }
    (spells, components::per_round(&casts))
}

/// The family a profile names in this world, and its buff's plain name: a spell cast on another,
/// or a weapon or caster buff cast on the item another holds. A name may give several forms, `|`
/// between them, the first this world has winning ("Aura of Blood Drinker Other|Blood Drinker").
#[must_use]
pub fn family_for(cat: &crate::Catalogue, name: &str) -> Option<(crate::FamilyKey, String)> {
    name.split('|').map(str::trim).find_map(|alt| {
        let plain = alt
            .strip_prefix("Aura of ")
            .unwrap_or(alt)
            .trim_end_matches(" Other")
            .to_owned();
        let keys = cat.family_named(alt);
        keys.iter()
            .copied()
            .find(|k| k.aim == Aim::Other)
            .or_else(|| {
                // A weapon or caster buff aimed at an item: the item another player holds.
                buff::item_buff_types(&plain)
                    .filter(|t| t & 0x0000_8101 != 0)
                    .and_then(|_| keys.iter().copied().find(|k| k.aim == Aim::Item))
            })
            .map(|k| (k, plain))
    })
}

/// The weapon and caster buffs a player's held item takes: aimed at the item itself, or, as an
/// aura on the player, for the kind of item they hold, every aura when nothing held is seen. A
/// buff for another kind than they hold is left out quietly; why only when none is left.
fn fit_to_hands(
    planned: Vec<Planned>,
    person: Option<&Person>,
    refused: &BTreeSet<u32>,
) -> (Vec<Planned>, Option<String>) {
    const HELD_KINDS: u32 = 0x0000_8101;
    let wielded: &[Held] = person.map_or(&[], |x| x.wielded.as_slice());
    let holds_any = wielded.iter().any(|h| h.item_type & HELD_KINDS != 0);
    let typed = planned.iter().filter(|p| p.types != 0).count();
    let mut dropped = 0;
    let mut cant_take = false;
    let kept: Vec<Planned> = planned
        .into_iter()
        .filter_map(|mut p| {
            if p.types == 0 {
                return Some(p);
            }
            let held = wielded.iter().find(|h| {
                h.item_type & p.types != 0 && !h.unenchantable && !refused.contains(&h.id)
            });
            if let Some(h) = held {
                if p.on_item {
                    p.target = Some(h.id);
                }
                return Some(p);
            }
            // An aura goes on the player: with nothing seen in their hands, it goes anyway.
            if !p.on_item && !holds_any {
                return Some(p);
            }
            cant_take |= wielded.iter().any(|h| h.item_type & p.types != 0);
            dropped += 1;
            None
        })
        .collect();
    let why = (typed > 0 && dropped == typed).then(|| {
        if cant_take {
            "what you hold can't take my spells".to_owned()
        } else {
            "I can't see a weapon or caster in your hands".to_owned()
        }
    });
    (kept, why)
}

/// One word a player may ask for in this world, with the families it casts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// As players tell it, in lower case: "buffs", "heavy", "melee sword".
    pub key: String,
    /// As the owner named it.
    pub name: String,
    pub families: Vec<String>,
    /// Named in the help, the advert and the window (not a mastery alone, not a bundle with its
    /// weapon).
    pub main: bool,
}

/// What a bot with `s` offers: in the world of `cat` only the words whose spells it has (a
/// profile keeps the families the world has), before the world is known every word. A bundle
/// with one weapon in this world needs no second word.
#[must_use]
pub fn offers(
    s: &BuffOthersSettings,
    cat: Option<&crate::Catalogue>,
) -> (Vec<Offer>, Vec<(String, Vec<String>)>) {
    let has = |f: &str| cat.is_none_or(|c| family_for(c, f).is_some());
    let picked: BTreeSet<String> = s
        .bundles
        .iter()
        .flat_map(|b| b.picks.iter().chain(&b.extras).map(|p| p.to_lowercase()))
        .collect();
    let mut out: Vec<Offer> = Vec::new();
    for p in &s.profiles {
        let families: Vec<String> = p.families.iter().filter(|f| has(f)).cloned().collect();
        if families.is_empty() {
            continue;
        }
        let key = p.name.to_lowercase();
        out.push(Offer {
            main: !picked.contains(&key) || ITEM_WORDS.contains(&key.as_str()),
            key,
            name: p.name.clone(),
            families,
        });
    }
    let mut which = Vec::new();
    for b in &s.bundles {
        let name = b.name.to_lowercase();
        // A plain profile of the same name that isn't one of its picks is the owner's: it wins.
        if out.iter().any(|o| o.key == name)
            && !b.picks.iter().any(|p| p.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        let base: Vec<String> = b
            .profiles
            .iter()
            .filter_map(|n| out.iter().find(|o| o.key.eq_ignore_ascii_case(n)))
            .flat_map(|o| o.families.clone())
            .collect();
        let picks: Vec<Offer> = b
            .picks
            .iter()
            .filter_map(|n| out.iter().find(|o| o.key.eq_ignore_ascii_case(n)))
            .cloned()
            .collect();
        // A bundle whose weapons this world has none of is not offered.
        if (base.is_empty() && picks.is_empty()) || (!b.picks.is_empty() && picks.is_empty()) {
            continue;
        }
        let mut add = Vec::new();
        for pk in &picks {
            let mut families = base.clone();
            families.extend(pk.families.iter().cloned());
            add.push(Offer {
                key: format!("{name} {}", pk.key),
                name: format!("{} {}", b.name, pk.name),
                families: families.clone(),
                main: false,
            });
            if picks.len() == 1 {
                add.push(Offer {
                    key: name.clone(),
                    name: b.name.clone(),
                    families,
                    main: true,
                });
            }
        }
        if picks.is_empty() {
            add.push(Offer {
                key: name.clone(),
                name: b.name.clone(),
                families: base,
                main: true,
            });
        } else if picks.len() > 1 {
            which.push((name.clone(), picks.iter().map(|p| p.key.clone()).collect()));
        }
        for a in add {
            out.retain(|o| o.key != a.key);
            out.push(a);
        }
    }
    (out, which)
}

impl Default for BuffOthersSettings {
    fn default() -> Self {
        Self {
            profiles: default_profiles(),
            rules: Rules::default(),
            range: 20.0,
            come_closer: Duration::from_secs(60),
            tries: 3,
            skill_margin: 20,
            max_level: None,
            friends: Vec::new(),
            own_buffs: true,
            mana_below: 30,
            low_players: 5,
            vendor: None,
            restock_players: 20,
            restock_extra: Vec::new(),
            post_reach: 5.0,
            walk_reach: 400.0,
            cast_time: Duration::from_secs(3),
            advertise_minutes: 15,
            advert: None,
            bundles: default_bundles(),
        }
    }
}

impl BuffOthersSettings {
    fn casting(&self) -> BuffSettings {
        BuffSettings {
            skill_margin: self.skill_margin,
            max_level: self.max_level,
            ..BuffSettings::default()
        }
    }

    /// The profile a player asked for, by the name as the bot keeps it.
    #[must_use]
    pub fn profile(&self, key: &str) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(key))
    }

    /// The profiles' names in lower case, as players tell them.
    #[must_use]
    pub fn keywords(&self) -> Vec<String> {
        self.profiles
            .iter()
            .map(|p| p.name.to_lowercase())
            .collect()
    }

    /// The row's settings line.
    #[must_use]
    pub fn line(&self) -> String {
        let names: Vec<String> = self.profiles.iter().map(|p| p.name.clone()).collect();
        let minutes = self.rules.cooldown.as_secs().div_ceil(60);
        format!(
            "Profiles {}. One request per player every {}, at most {} in line.",
            buff::join(&names),
            minutes_words(minutes),
            self.rules.line_max
        )
    }
}

fn minutes_words(m: u64) -> String {
    if m == 1 {
        "minute".to_owned()
    } else {
        format!("{m} minutes")
    }
}

/// "any of a, b or c", or the one word alone.
fn any_of(words: &[String]) -> String {
    match words {
        [one] => one.clone(),
        _ => format!("any of {}", or_list(words)),
    }
}

fn or_list(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// A wait as players are told it: "about 1 minute", "about 3 minutes".
#[must_use]
pub fn wait_words(d: Duration) -> String {
    let m = d.as_secs().div_ceil(60).max(1);
    if m == 1 {
        "about 1 minute".to_owned()
    } else {
        format!("about {m} minutes")
    }
}

/// How long ago, as the window says it: "just now", "a minute ago", "4 minutes ago".
#[must_use]
pub fn ago(d: Duration) -> String {
    let s = d.as_secs();
    if s < 45 {
        "just now".to_owned()
    } else if s < 120 {
        "a minute ago".to_owned()
    } else if s < 7200 {
        format!("{} minutes ago", (s + 30) / 60)
    } else {
        format!("{} hours ago", (s + 1800) / 3600)
    }
}

/// The post: where the bot stands to take requests, and what is there.
#[derive(Debug, Clone, PartialEq)]
pub struct Post {
    pub place: Place,
    /// What stands there ("the Holtburg Lifestone"), when the client could name it.
    pub label: Option<String>,
}

impl Post {
    /// The post as a setting's text: `cell x y z`, then `|label`.
    #[must_use]
    pub fn write(&self) -> String {
        let p = &self.place;
        let mut s = format!("{:08X} {:.2} {:.2} {:.2}", p.cell, p.x, p.y, p.z);
        if let Some(l) = &self.label {
            s.push('|');
            s.push_str(l);
        }
        s
    }

    /// A post from [`Post::write`]'s text.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let (place, label) = match text.split_once('|') {
            Some((p, l)) => (p, Some(l.trim().to_owned()).filter(|l| !l.is_empty())),
            None => (text, None),
        };
        let mut f = place.split_whitespace();
        let cell = u32::from_str_radix(f.next()?, 16).ok()?;
        let mut n = || f.next().and_then(|v| v.parse::<f32>().ok());
        let (x, y, z) = (n()?, n()?, n()?);
        Some(Self {
            place: Place { cell, x, y, z },
            label,
        })
    }
}

/// One player in the page's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    /// 0 for the one being buffed, then 1, 2...
    pub place: usize,
    pub name: String,
    pub profile: String,
    /// "casting 6 of 14", "about 1 minute".
    pub status: String,
}

/// One component the profiles use, on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentRow {
    pub name: String,
    pub carried: u32,
    /// "enough for about 5 players".
    pub lasts: String,
    /// Fewer players than the warning line.
    pub low: bool,
    /// Too few for one more cast.
    pub out: bool,
}

/// What the Buff Others page shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Desk {
    /// What it is doing, in a line: "Taking requests at the Holtburg Lifestone."
    pub headline: String,
    pub taking: bool,
    /// The post, by its label or "where it stood"; none before one is set.
    pub post: Option<String>,
    /// The post's place in centimetres, `cell x y z`, for the client to keep.
    pub post_place: Option<String>,
    pub line: Vec<Waiting>,
    pub components: Vec<ComponentRow>,
    /// The restock line: where and when it buys, or that it doesn't.
    pub restock: String,
    /// Each profile's name and how many of its spells the character casts.
    pub profiles: Vec<(String, u32)>,
    pub cooldown_minutes: u32,
    pub line_max: u32,
    pub friends_first: bool,
    /// How often it advertises, in minutes, and the advert's own words (empty: from the
    /// profiles).
    pub advertise_minutes: u32,
    pub advert: String,
    /// The last player who told it something, and how long ago.
    pub last_tell: Option<(String, String)>,
    /// The owner's report since it was turned on.
    pub served: u32,
    pub buffs_cast: u32,
    pub buffs_failed: u32,
    /// Components used since it was turned on, by name.
    pub used: Vec<(String, u32)>,
    /// What the Low-Power card shows of it.
    pub card: Vec<(String, String)>,
    /// The AI answers: the model, today's answers and spend, and why it uses keywords now.
    pub ai: crate::ai::AiDesk,
    /// The tells heard and told lately, oldest first.
    pub talk: Vec<TalkLine>,
}

/// How a line in the conversation was answered, or who answered it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TalkHow {
    /// A keyword the bot knows.
    Keyword,
    /// Claude.
    Ai,
    /// Claude declined; the player had the fixed reply.
    Declined,
    /// The fixed reply: Claude could not or was not asked.
    Fixed,
    /// Not answered: the player's question was out, or they talk too fast.
    Unanswered,
    /// Asked, and Claude's answer not back yet.
    Waiting,
}

impl TalkHow {
    /// As the page's conversation tags it.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Keyword => "keyword",
            Self::Ai => "AI",
            Self::Declined => "declined",
            Self::Fixed => "fixed reply",
            Self::Unanswered => "not answered",
            Self::Waiting => "waiting",
        }
    }
}

/// One line of the conversation the page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TalkLine {
    /// The player who told it or was told it.
    pub player: String,
    /// The player said it; else the bot told it to them.
    pub heard: bool,
    pub text: String,
    pub how: TalkHow,
    /// What Claude did that the told lines don't show: what it queued, why it declined.
    pub detail: Option<String>,
}

impl Desk {
    /// The owner's report in sentences.
    #[must_use]
    pub fn report_lines(&self) -> Vec<String> {
        let players = match self.served {
            1 => "1 player".to_owned(),
            n => format!("{n} players"),
        };
        let mut lines = vec![format!(
            "Served {players} with {} buffs since it was turned on.",
            self.buffs_cast
        )];
        if self.buffs_failed > 0 {
            lines.push(format!("{} buffs could not be cast.", self.buffs_failed));
        }
        if !self.used.is_empty() {
            let used: Vec<String> = self
                .used
                .iter()
                .map(|(n, c)| {
                    if *c == 1 {
                        format!("1 {n}")
                    } else {
                        format!("{c} {}", buff::plural(n))
                    }
                })
                .collect();
            lines.push(format!("Used {}.", buff::join(&used)));
        }
        lines
    }
}

/// A buff planned for the player being served.
#[derive(Debug, Clone, PartialEq)]
struct Planned {
    spell: u32,
    name: String,
    mana: u32,
    /// The kinds of held item a weapon or caster buff is for (0 for any other buff).
    types: u32,
    /// Cast on the held item itself, not on the player.
    on_item: bool,
    /// The item it is cast on this turn.
    target: Option<u32>,
}

/// What was sent last for the turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sent {
    Stance,
    Cast,
    Appraise,
}

/// The player being served.
#[derive(Debug, Clone, PartialEq)]
struct Serving {
    entry: Entry,
    spells: Vec<Planned>,
    next: usize,
    landed: u32,
    failed: Vec<String>,
    tries: u32,
    /// Asked to come closer, and waited for until then.
    closer: Option<Duration>,
    /// Not seen since then.
    gone_since: Option<Duration>,
    cancelled: bool,
    sent: Option<Sent>,
    /// Their level was asked for, then.
    appraised: Option<Duration>,
    /// The profile's buffs left out because they already had them, by spell name.
    had: Vec<String>,
}

/// Who stops it taking requests, if anything does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Closed {
    /// Too few components for another player, naming the one.
    Components(String),
}

/// What the activities share.
#[derive(Debug)]
struct State {
    s: BuffOthersSettings,
    line: Line,
    serving: Option<Serving>,
    outbox: VecDeque<Told>,
    post: Option<Post>,
    /// The character's place at the last look.
    here: Option<Place>,
    looked_at: Option<Duration>,
    people: Option<Arc<crate::buff_others::People>>,
    character: Option<Arc<Character>>,
    /// Each profile's buffs as the character casts them now, by its key.
    plans: BTreeMap<String, Vec<Planned>>,
    /// Each profile's components per player.
    burns: BTreeMap<String, BTreeMap<u32, Burn>>,
    closed: Option<Closed>,
    /// Replies sent to each player lately, for the flood limit.
    replies: BTreeMap<String, VecDeque<Duration>>,
    /// When each player was last told the help line for words not understood.
    puzzled: BTreeMap<String, Duration>,
    /// When each ignored player was last noted.
    ignored_at: BTreeMap<String, Duration>,
    /// Players told "casting starts now" when they joined.
    told_start: BTreeSet<String>,
    last_tell: Option<(String, Duration)>,
    /// Deaths seen.
    deaths: Option<u32>,
    /// Components carried at the last look.
    carried: BTreeMap<u32, u32>,
    used: BTreeMap<u32, u32>,
    served: u32,
    cast: u32,
    failed: u32,
    /// The turn waits until then (no caster, a refusal).
    hold: Option<(Duration, String)>,
    /// Walking back waits until then (a walk failed).
    post_hold: Option<Duration>,
    /// The character needs mana for the next cast.
    need_mana: bool,
    /// A restock trip is wanted.
    restock_due: bool,
    restocking: bool,
    /// The restock activity's list for its next trip.
    restock_list: Vec<Restock>,
    restock_line: Option<String>,
    notes: Vec<String>,
    shown: Vec<String>,
    desk: Desk,
    doing: Option<String>,
    /// The AI bridge.
    ai: Option<crate::ai::Bridge>,
    /// AI answers are on and allowed now.
    ai_live: bool,
    /// Lines told later, each with when it goes.
    later: Vec<(Duration, Told)>,
    /// The conversation, oldest first.
    talk: VecDeque<TalkLine>,
    /// Lines heard and not yet in the log: each goes once it is known how it was answered.
    heard_unlogged: Vec<TalkLine>,
    /// The conversation's lines for the Log, as they settle.
    details: Vec<String>,
    /// The engine's time at the last look.
    now: Duration,
    /// The world's least minutes between adverts (0: none).
    server_advertise: u32,
    /// The words players may ask for in this world, and the bundles that need a second word.
    offers: Vec<Offer>,
    /// Items another player holds that refused a spell, never cast on again.
    refused_items: BTreeSet<u32>,
    which: Vec<(String, Vec<String>)>,
    /// When the next advert goes.
    next_advert: Option<Duration>,
}

/// Lines of conversation kept.
const TALK_KEPT: usize = 40;

/// One tell waiting to go, and how it came to be said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Told {
    pub name: String,
    pub text: String,
    pub how: TalkHow,
}

/// How the lines saying where the post is begin.
const POST_LINE: &str = "Its post is ";
/// Replies one player may draw in a minute; more are not answered.
const REPLIES_PER_MINUTE: usize = 4;
/// The most replies waiting to go out.
const OUTBOX_MAX: usize = 24;
/// How often words not understood are answered, per player.
const PUZZLED_AGAIN: Duration = Duration::from_secs(120);
/// A player out of sight this long has left: their turn ends.
const GONE: Duration = Duration::from_secs(10);
/// How long a level is waited for once asked.
const LEVEL_WAIT: Duration = Duration::from_secs(5);

impl State {
    fn new(s: BuffOthersSettings) -> Self {
        Self {
            s,
            line: Line::default(),
            serving: None,
            outbox: VecDeque::new(),
            post: None,
            here: None,
            looked_at: None,
            people: None,
            character: None,
            plans: BTreeMap::new(),
            burns: BTreeMap::new(),
            closed: None,
            replies: BTreeMap::new(),
            puzzled: BTreeMap::new(),
            ignored_at: BTreeMap::new(),
            told_start: BTreeSet::new(),
            last_tell: None,
            deaths: None,
            carried: BTreeMap::new(),
            used: BTreeMap::new(),
            served: 0,
            cast: 0,
            failed: 0,
            hold: None,
            post_hold: None,
            need_mana: false,
            restock_due: false,
            restocking: false,
            restock_list: Vec::new(),
            restock_line: None,
            notes: Vec::new(),
            shown: Vec::new(),
            desk: Desk::default(),
            doing: None,
            ai: None,
            ai_live: false,
            later: Vec::new(),
            talk: VecDeque::new(),
            heard_unlogged: Vec::new(),
            details: Vec::new(),
            now: Duration::ZERO,
            server_advertise: 0,
            next_advert: None,
            offers: Vec::new(),
            refused_items: BTreeSet::new(),
            which: Vec::new(),
        }
    }

    /// A line of the conversation: a heard one goes in the log once it is answered, a told one
    /// once it was sent.
    fn talked(&mut self, player: &str, heard: bool, text: &str, how: TalkHow) {
        let line = TalkLine {
            player: player.to_owned(),
            heard,
            text: text.to_owned(),
            how,
            detail: None,
        };
        if heard {
            self.heard_unlogged.push(line.clone());
        } else {
            self.details.push(talk_detail(&line));
        }
        self.talk.push_back(line);
        while self.talk.len() > TALK_KEPT {
            self.talk.pop_front();
        }
    }

    /// The heard lines whose answer is known, for the log, in the order heard.
    fn settle_heard(&mut self) {
        let (done, waiting): (Vec<TalkLine>, Vec<TalkLine>) =
            std::mem::take(&mut self.heard_unlogged)
                .into_iter()
                .partition(|t| t.how != TalkHow::Waiting);
        self.heard_unlogged = waiting;
        for t in done {
            self.details.push(talk_detail(&t));
        }
    }

    /// The last line `player` said waits on how it is answered: now `how`.
    fn talk_answered(&mut self, player: &str, how: TalkHow) {
        self.talk_answered_with(player, how, None);
    }

    /// As [`Self::talk_answered`], with what Claude did besides.
    fn talk_answered_with(&mut self, player: &str, how: TalkHow, detail: Option<String>) {
        let k = line::key(player);
        if let Some(t) = self
            .talk
            .iter_mut()
            .rev()
            .find(|t| t.heard && line::key(&t.player) == k)
        {
            t.how = how;
            t.detail.clone_from(&detail);
        }
        if let Some(t) = self
            .heard_unlogged
            .iter_mut()
            .rev()
            .find(|t| line::key(&t.player) == k)
        {
            t.how = how;
            t.detail.clone_from(&detail);
        }
    }

    /// Lines due by `now` join the replies.
    fn release(&mut self, now: Duration) {
        if self.later.is_empty() {
            return;
        }
        self.later.sort_by_key(|(at, _)| *at);
        while self.later.first().is_some_and(|(at, _)| *at <= now) {
            let (_, told) = self.later.remove(0);
            if self.outbox.len() < OUTBOX_MAX {
                self.outbox.push_back(told);
            }
        }
    }

    fn note(&mut self, line: String) {
        if !self.shown.contains(&line) {
            self.notes.push(line.clone());
            self.shown.push(line);
            if self.shown.len() > 20 {
                self.shown.remove(0);
            }
        }
    }

    /// Where its post is now, in place of what was said of the post before.
    fn note_post(&mut self, line: String) {
        self.shown.retain(|l| !l.starts_with(POST_LINE));
        self.note(line);
    }

    /// A reply to `name`, within the limits.
    fn reply(&mut self, name: &str, text: String) {
        for told in tells(name, &text, TalkHow::Keyword) {
            self.send(told);
        }
    }

    /// `told` into the replies, unless they are full.
    fn send(&mut self, told: Told) {
        if self.outbox.len() >= OUTBOX_MAX {
            self.note(
                "Replies are coming faster than they can be sent, so some were dropped.".into(),
            );
            return;
        }
        self.outbox.push_back(told);
    }

    /// Whether `name` may draw another reply at `now`, counting it.
    fn may_reply(&mut self, name: &str, now: Duration) -> bool {
        let times = self.replies.entry(line::key(name)).or_default();
        while times
            .front()
            .is_some_and(|t| now.saturating_sub(*t) >= Duration::from_secs(60))
        {
            times.pop_front();
        }
        if times.len() >= REPLIES_PER_MINUTE {
            return false;
        }
        times.push_back(now);
        true
    }

    fn display(&self, key: &str) -> String {
        self.offers.iter().find(|o| o.key == key).map_or_else(
            || {
                self.s
                    .profile(key)
                    .map_or_else(|| key.to_owned(), |p| p.name.clone())
            },
            |o| o.name.clone(),
        )
    }

    /// How long the player at `place` (1 the next) waits, about.
    fn wait_for(&self, place: usize) -> Duration {
        let mut casts = self
            .serving
            .as_ref()
            .map_or(0, |s| s.spells.len().saturating_sub(s.next));
        for e in self.line.waiting.iter().take(place.saturating_sub(1)) {
            casts += self.plans.get(&e.profile).map_or(0, Vec::len);
        }
        self.s.cast_time * u32::try_from(casts).unwrap_or(u32::MAX)
    }

    /// Plan each profile's buffs and their components for the character now.
    fn plan_profiles(&mut self, c: &Character) {
        self.plans.clear();
        self.burns.clear();
        let casting = self.s.casting();
        let cat = &c.book.catalogue;
        let (offers, which) = offers(&self.s, Some(cat));
        self.offers = offers;
        self.which = which;
        for p in &self.offers {
            let (spells, burn) = plan_one(c, &casting, &p.families);
            self.burns.insert(p.key.clone(), burn);
            self.plans.insert(p.key.clone(), spells);
        }
        // Bundles with more masteries, asked for by players in line: planned again.
        let asked: Vec<String> = self
            .line
            .waiting
            .iter()
            .map(|e| e.profile.clone())
            .chain(self.serving.as_ref().map(|s| s.entry.profile.clone()))
            .collect();
        for key in asked {
            self.ensure(&key);
        }
    }

    /// A bundle asked for with masteries besides its weapon ("melee heavy shield"): an offer of
    /// its own, planned, while the character is known. Nothing for a key already planned.
    fn ensure(&mut self, key: &str) {
        if self.plans.contains_key(key) {
            return;
        }
        let words: Vec<&str> = key.split(' ').collect();
        let [bundle, rest @ ..] = words.as_slice() else {
            return;
        };
        // The bundle with its weapon, else the bundle's own word in a world with one weapon for it.
        let with = rest.first().map(|w| format!("{bundle} {w}"));
        let (base, skip) = match with.and_then(|k| self.offers.iter().find(|o| o.key == k)) {
            Some(o) => (o, 1),
            None => match self.offers.iter().find(|o| o.key == *bundle) {
                Some(o) => (o, 0),
                None => return,
            },
        };
        let mut families = base.families.clone();
        for extra in rest.iter().skip(skip) {
            let Some(e) = self.offers.iter().find(|o| o.key == *extra) else {
                return;
            };
            families.extend(e.families.iter().cloned());
        }
        let Some(c) = self.character.clone() else {
            return;
        };
        let (spells, burn) = plan_one(&c, &self.s.casting(), &families);
        self.burns.insert(key.to_owned(), burn);
        self.plans.insert(key.to_owned(), spells);
        self.offers.push(Offer {
            key: key.to_owned(),
            name: key.to_owned(),
            families,
            main: false,
        });
    }

    /// What a bundle and the words after it ask for: the key of its weapon and masteries, or the
    /// one tell saying what this world offers.
    fn resolve(&mut self, bundle: &str, rest: &[String]) -> Result<String, String> {
        let picks: Vec<String> = match self.which.iter().find(|(b, _)| b == bundle) {
            Some((_, p)) => p.clone(),
            None => Vec::new(),
        };
        let extras: Vec<String> = self
            .s
            .bundles
            .iter()
            .find(|b| b.name.eq_ignore_ascii_case(bundle))
            .map(|b| {
                b.extras
                    .iter()
                    .map(|e| e.to_lowercase())
                    .filter(|e| self.offers.iter().any(|o| o.key == *e))
                    .collect()
            })
            .unwrap_or_default();
        let named: Vec<&String> = rest.iter().filter(|w| picks.contains(w)).collect();
        let more: Vec<&String> = rest.iter().filter(|w| extras.contains(w)).collect();
        let bad = rest.len() != named.len() + more.len() || named.len() > 1;
        let options = || {
            let with = if extras.is_empty() {
                String::new()
            } else {
                format!(", and {}", any_of(&extras))
            };
            if picks.is_empty() {
                format!("Tell me {bundle}{with}.")
            } else {
                let what = if bundle == "mage" { "school" } else { "weapon" };
                format!(
                    "Tell me {bundle} with your {what}, one of {}{with}.",
                    or_list(&picks)
                )
            }
        };
        if bad {
            return Err(format!("I can't add that here. {}", options()));
        }
        let pick = match named.first() {
            Some(p) => Some((*p).clone()),
            None if picks.is_empty() => None,
            None => return Err(format!("Which one? {}", options())),
        };
        // The bundle's own word in a world with one weapon for it, or with its weapon.
        let mut key = match &pick {
            Some(p) => format!("{bundle} {p}"),
            None => bundle.to_owned(),
        };
        for e in &extras {
            if more.contains(&e) {
                key.push(' ');
                key.push_str(e);
            }
        }
        self.ensure(&key);
        if !self.offers.iter().any(|o| o.key == key) {
            return Err(format!("I can't add that here. {}", options()));
        }
        Ok(key)
    }

    /// The words in the help and the advert: the profiles and bundles this world offers.
    fn main_words(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .offers
            .iter()
            .filter(|o| o.main)
            .map(|o| o.key.clone())
            .collect();
        for (b, _) in &self.which {
            if !v.contains(b) {
                v.push(b.clone());
            }
        }
        let order = |w: &String| {
            self.s
                .bundles
                .iter()
                .position(|b| b.name.eq_ignore_ascii_case(w))
                .map(|i| i + self.s.profiles.len())
                .or_else(|| {
                    self.s
                        .profiles
                        .iter()
                        .position(|p| p.name.eq_ignore_ascii_case(w))
                })
                .unwrap_or(usize::MAX)
        };
        v.sort_by_key(order);
        v
    }

    /// "buffs, protections, melee, missile or mage".
    fn keyword_list(&self) -> String {
        or_list(&self.main_words())
    }

    /// The row's settings line, with the words this world offers.
    fn settings_line(&self) -> String {
        let minutes = self.s.rules.cooldown.as_secs().div_ceil(60);
        let mut words = self.main_words();
        words.extend(self.mastery_words());
        let words: Vec<String> = words.iter().map(|w| self.display(w)).collect();
        format!(
            "Profiles {}. One request per player every {}, at most {} in line.",
            buff::join(&words),
            minutes_words(minutes),
            self.s.rules.line_max
        )
    }

    /// What more masteries a bundle takes here, as a sentence after its line; empty for none.
    fn extras_words(&self, bundle: &str) -> String {
        let extras: Vec<String> = self
            .s
            .bundles
            .iter()
            .find(|b| b.name.eq_ignore_ascii_case(bundle))
            .map(|b| {
                b.extras
                    .iter()
                    .map(|e| e.to_lowercase())
                    .filter(|e| self.offers.iter().any(|o| o.key == *e))
                    .collect()
            })
            .unwrap_or_default();
        if extras.is_empty() {
            String::new()
        } else {
            format!(" Add {} after it.", any_of(&extras))
        }
    }

    /// The masteries alone this world offers: "heavy", "war".
    fn mastery_words(&self) -> Vec<String> {
        self.offers
            .iter()
            .filter(|o| !o.main && !o.key.contains(' '))
            .map(|o| o.key.clone())
            .collect()
    }

    /// Every word a tell may ask for, a bundle's with its second word too.
    fn ask_keys(&self) -> Vec<String> {
        self.offers.iter().map(|o| o.key.clone()).collect()
    }

    /// The bundles that need a second word, by name.
    fn bundle_names(&self) -> Vec<String> {
        self.s
            .bundles
            .iter()
            .map(|b| b.name.to_lowercase())
            .filter(|b| {
                self.which.iter().any(|(w, _)| w == b) || self.offers.iter().any(|o| o.key == *b)
            })
            .collect()
    }

    /// The offers the page and the list name: every word but a bundle with its second word.
    fn single_offers(&self) -> impl Iterator<Item = &Offer> {
        self.offers.iter().filter(|o| !o.key.contains(' '))
    }

    /// The burn of the line as it stands: the one being served and each one waiting.
    fn line_burn(&self) -> Vec<BTreeMap<u32, Burn>> {
        let mut v = Vec::new();
        if let Some(s) = &self.serving {
            if let Some(b) = self.burns.get(&s.entry.profile) {
                // The share of the round still to cast.
                let left = s.spells.len().saturating_sub(s.next);
                let share = if s.spells.is_empty() {
                    0.0
                } else {
                    #[allow(clippy::cast_precision_loss)]
                    let share = left as f64 / s.spells.len() as f64;
                    share
                };
                v.push(
                    b.iter()
                        .map(|(k, b)| {
                            (
                                *k,
                                Burn {
                                    mean: b.mean * share,
                                    variance: b.variance * share,
                                    most: b.most,
                                },
                            )
                        })
                        .collect(),
                );
            }
        }
        for e in &self.line.waiting {
            if let Some(b) = self.burns.get(&e.profile) {
                v.push(b.clone());
            }
        }
        v
    }

    /// Whether components cover the line and one more player of `profile`; the component short
    /// otherwise.
    fn room_for(&self, profile: &str, c: &Character) -> Result<(), u32> {
        if !c.components_required {
            return Ok(());
        }
        let mut rounds = self.line_burn();
        if let Some(b) = self.burns.get(profile) {
            rounds.push(b.clone());
        }
        components::covers(&c.components, &components::add(&rounds))
    }

    /// Whether components cover the round of the player about to be served, `profile`; the
    /// component short otherwise.
    fn room_for_turn(&self, profile: &str, c: &Character) -> Result<(), u32> {
        if !c.components_required {
            return Ok(());
        }
        let rounds: Vec<_> = self.burns.get(profile).cloned().into_iter().collect();
        components::covers(&c.components, &components::add(&rounds))
    }

    /// The worst burn per player of each component over the profiles.
    fn worst_burn(&self) -> BTreeMap<u32, Burn> {
        let mut out: BTreeMap<u32, Burn> = BTreeMap::new();
        for b in self.burns.values() {
            for (k, v) in b {
                let o = out.entry(*k).or_default();
                if v.mean > o.mean {
                    o.mean = v.mean;
                    o.variance = v.variance;
                }
                o.most = o.most.max(v.most);
            }
        }
        out
    }

    /// Look at the world once a tick: the character, its place, deaths, components used, the
    /// tells heard.
    fn look(&mut self, view: &View<'_>) {
        if self.looked_at == Some(view.now) {
            return;
        }
        self.looked_at = Some(view.now);
        let now = view.now;
        self.now = now;
        let w = view.world;
        self.server_advertise = w.server_advertise_minutes;
        self.here = w.position;
        if self.post.is_none() {
            if let Some(p) = w.position {
                self.post = Some(Post {
                    place: p,
                    label: None,
                });
                self.note_post("Its post is where it stood when it was turned on.".into());
            }
        }
        if let Some(p) = &w.people {
            self.people = Some(Arc::clone(p));
        }
        match self.deaths {
            Some(d) if w.deaths > d => {
                self.note("The character died. It goes back to its post and carries on.".into());
                if let Some(s) = self.serving.take() {
                    let name = s.entry.name.clone();
                    self.line.put_back(s.entry);
                    self.reply(
                        &name,
                        "I was killed. I will be back at my post shortly, and you are next.".into(),
                    );
                }
                self.hold = None;
                self.post_hold = None;
            }
            _ => {}
        }
        self.deaths = Some(w.deaths);
        if let Some(c) = &w.character {
            let fresh = self
                .character
                .as_ref()
                .is_none_or(|old| !Arc::ptr_eq(old, c));
            if fresh {
                for (comp, n) in &c.components {
                    if let Some(was) = self.carried.get(comp) {
                        if n < was && !self.restocking {
                            *self.used.entry(*comp).or_insert(0) += was - n;
                        }
                    }
                }
                self.carried.clone_from(&c.components);
                self.plan_profiles(c);
                self.character = Some(Arc::clone(c));
                self.need_mana = self.need_mana && c.mana.0 < c.mana.1;
            }
        }
        self.line.tidy(&self.s.rules, now);
        self.check_components(now);
        self.update_desk(now);
    }

    /// Stop taking requests before components run out, and ask for a restock.
    fn check_components(&mut self, _now: Duration) {
        let Some(c) = self.character.clone() else {
            return;
        };
        if !c.components_required {
            self.closed = None;
            return;
        }
        // Closed when even the line as it stands and the cheapest profile can't be covered.
        let cheapest = self
            .burns
            .iter()
            .filter(|(k, _)| self.plans.get(*k).is_some_and(|p| !p.is_empty()))
            .min_by(|a, b| {
                let m = |x: &BTreeMap<u32, Burn>| x.values().map(|b| b.mean).sum::<f64>();
                m(a.1).total_cmp(&m(b.1))
            })
            .map(|(k, _)| k.clone());
        self.closed = match cheapest.map(|k| self.room_for(&k, &c)) {
            Some(Err(comp)) => Some(Closed::Components(c.book.catalogue.component_name(comp))),
            _ => None,
        };
        let low = self.worst_burn().iter().any(|(comp, b)| {
            let have = c.components.get(comp).copied().unwrap_or(0);
            components::rounds_left(have, b).is_some_and(|r| r < f64::from(self.s.low_players))
        });
        if self.s.vendor.is_some() && !self.restocking {
            let idle = self.serving.is_none() && self.line.waiting.is_empty();
            self.restock_due = self.closed.is_some() || (low && idle);
        } else {
            self.restock_due = false;
        }
        if self.restock_due {
            let burn = self.worst_burn();
            let wanted = components::wanted_for(self.s.restock_players, &burn);
            let cat = &c.book.catalogue;
            let mut list: Vec<Restock> = wanted
                .iter()
                .filter_map(|(comp, n)| {
                    cat.components.get(comp).map(|name| Restock {
                        name: name.clone(),
                        count: *n,
                    })
                })
                .collect();
            list.extend(self.s.restock_extra.iter().cloned());
            self.restock_list = list;
        }
    }

    /// A tell heard: what it asks, answered.
    fn heard(&mut self, t: &Tell, now: Duration) {
        let me = self.character.as_ref().map(|c| (c.name.clone(), c.id));
        if me
            .as_ref()
            .is_some_and(|(n, id)| line::key(n) == line::key(&t.from) || t.id == Some(*id))
        {
            return;
        }
        if !request::tellable(&t.from) {
            return;
        }
        let k = line::key(&t.from);
        if self.s.rules.ignores(&t.from) {
            let seen = self
                .ignored_at
                .get(&k)
                .is_some_and(|at| now.saturating_sub(*at) < Duration::from_secs(600));
            if !seen {
                self.ignored_at.insert(k.clone(), now);
                self.notes.push(format!(
                    "{} is on the ignore list, so they had no answer.",
                    t.from
                ));
            }
            return;
        }
        self.last_tell = Some((t.from.clone(), now));
        let asked = request::read(&t.text, &self.ask_keys(), &self.bundle_names());
        let shown_words = crate::ai::clean::heard(&t.text);
        self.talked(
            &t.from,
            true,
            &shown_words,
            if asked == Asked::Unknown {
                TalkHow::Fixed
            } else {
                TalkHow::Keyword
            },
        );
        // Words the keywords can't place go to Claude while AI answers are on.
        // Why not, when it isn't asked, is on the page; the owner's log has its daily lines.
        if asked == Asked::Unknown && self.ai_live && self.ask_ai(t, now).is_none() {
            return;
        }
        if asked == Asked::Unknown {
            let again = self
                .puzzled
                .get(&k)
                .is_none_or(|at| now.saturating_sub(*at) >= PUZZLED_AGAIN);
            if !again {
                return;
            }
            self.puzzled.insert(k.clone(), now);
        }
        if !self.may_reply(&t.from, now) {
            self.note(format!(
                "{} is sending tells faster than it answers, so some had no answer.",
                t.from
            ));
            return;
        }
        let name = t.from.clone();
        let keys = self.keyword_list();
        match asked {
            Asked::Help => {
                let masteries = self.mastery_words();
                let more = if masteries.is_empty() {
                    String::new()
                } else {
                    format!(" Or one mastery: {}.", or_list(&masteries))
                };
                self.reply(
                    &name,
                    format!(
                        "Tell me {keys} to join the line.{more} Tell me list for the spells, place for your place, or cancel to leave."
                    ),
                );
            }
            Asked::Which(bundle) => {
                let picks = self
                    .which
                    .iter()
                    .find(|(b, _)| *b == bundle)
                    .map(|(_, p)| p.clone())
                    .unwrap_or_default();
                let what = if bundle == "mage" { "school" } else { "weapon" };
                self.reply(
                    &name,
                    format!(
                        "Which {what}? Tell me {bundle} and one of {}, such as {bundle} {}.",
                        or_list(&picks),
                        picks.first().cloned().unwrap_or_default()
                    ),
                );
            }
            Asked::Unknown if asks_for_armor(&t.text) => {
                let weapon = if self.offers.iter().any(|o| o.key == "weapon") {
                    " Tell me weapon for the buffs on what you hold."
                } else {
                    ""
                };
                self.reply(&name, format!("{ARMOR_OUT_OF_REACH}{weapon}"));
            }
            Asked::Unknown => self.reply(
                &name,
                format!(
                    "I can only cast buffs. Tell me {keys} to join the line, or help for more."
                ),
            ),
            Asked::List => {
                let mut lines: Vec<String> = self
                    .single_offers()
                    .map(|p| {
                        let spells = self.plans.get(&p.key);
                        match spells {
                            Some(v) if !v.is_empty() => {
                                let names: Vec<&str> = v.iter().map(|s| s.name.as_str()).collect();
                                format!("{}: {}.", p.name, names.join(", "))
                            }
                            _ => format!("{}: nothing I can cast right now.", p.name),
                        }
                    })
                    .collect();
                for (b, picks) in &self.which {
                    lines.push(format!(
                        "{b}: buffs and protections with the mastery you name, {}.{}",
                        or_list(picks),
                        self.extras_words(b)
                    ));
                }
                for l in lines {
                    self.reply(&name, l);
                }
            }
            Asked::Cancel => {
                if self.line.leave(&name) {
                    self.reply(&name, "You have left the line.".into());
                    self.notes.push(format!("{name} left the line."));
                } else if self.serving.as_ref().is_some_and(|s| s.entry.key() == k) {
                    if let Some(s) = self.serving.as_mut() {
                        s.cancelled = true;
                    }
                    self.reply(&name, "Stopping your buffs.".into());
                    self.notes
                        .push(format!("{name} asked to stop their buffs."));
                } else {
                    self.reply(&name, "You are not in the line.".into());
                }
            }
            Asked::Place => {
                if let Some(p) = self.line.place_of(&name) {
                    let wait = wait_words(self.wait_for(p));
                    self.reply(
                        &name,
                        format!("You are {} in line, {wait}.", request::ordinal(p)),
                    );
                } else if self.serving.as_ref().is_some_and(|s| s.entry.key() == k) {
                    self.reply(&name, "I am casting your buffs now.".into());
                } else {
                    self.reply(
                        &name,
                        format!("You are not in the line. Tell me {keys} to join it."),
                    );
                }
            }
            Asked::Profile(p) => self.request(t, &p, now),
            Asked::Combo(bundle, rest) => match self.resolve(&bundle, &rest) {
                Ok(key) => self.request(t, &key, now),
                Err(why) => self.reply(&name, why),
            },
        }
    }

    /// A request for profile `p`.
    fn request(&mut self, t: &Tell, p: &str, now: Duration) {
        let name = t.from.clone();
        let shown = self.display(p);
        let person = self
            .people
            .as_ref()
            .and_then(|pp| pp.find(&name, t.id).cloned());
        if let Some(why) = person.as_ref().and_then(|x| {
            self.s
                .rules
                .pk_refusal(x.player_killer)
                .or_else(|| self.s.rules.level_refusal(x.level))
        }) {
            self.reply(&name, why);
            self.notes.push(format!(
                "{name} asked for {shown} and was refused by the rules."
            ));
            return;
        }
        if self.plans.get(p).is_some_and(Vec::is_empty) {
            self.reply(
                &name,
                format!("I can't cast any of the {shown} buffs right now."),
            );
            return;
        }
        if let Some(c) = self.character.clone() {
            if let Err(comp) = self.room_for(p, &c) {
                let comp = c.book.catalogue.component_name(comp);
                self.reply(
                    &name,
                    format!(
                        "I am running low on {} and can't take more requests until I restock.",
                        buff::plural(&comp)
                    ),
                );
                self.notes.push(format!(
                    "{name} asked for {shown}, and was told no: too few {} for another player.",
                    buff::plural(&comp)
                ));
                return;
            }
        }
        let friend = self
            .s
            .friends
            .iter()
            .any(|f| line::key(f) == line::key(&name))
            || self.people.as_ref().is_some_and(|pp| pp.is_friend(&name));
        let idle = self.serving.is_none() && self.line.waiting.is_empty() && !self.restocking;
        let entry = Entry {
            name: name.clone(),
            id: t.id.or(person.map(|x| x.id)),
            profile: p.to_owned(),
            at: now,
            friend,
        };
        match self.line.join(entry, &self.s.rules, now) {
            Joined::At(place) => {
                self.notes.push(format!(
                    "{name} asked for {shown} and is {} in line.",
                    request::ordinal(place)
                ));
                let text = if self.restocking {
                    format!(
                        "I am buying components and will be back shortly. You are {} in line for {shown}.",
                        request::ordinal(place)
                    )
                } else if idle && place == 1 {
                    self.told_start.insert(line::key(&name));
                    format!("You are 1st in line for {shown}. Casting starts now.")
                } else {
                    format!(
                        "You are {} in line for {shown}, {}.",
                        request::ordinal(place),
                        wait_words(self.wait_for(place))
                    )
                };
                self.reply(&name, text);
            }
            Joined::Already(place) => self.reply(
                &name,
                format!("You are already {} in line.", request::ordinal(place)),
            ),
            Joined::BeingServed => self.reply(&name, "I am casting your buffs now.".into()),
            Joined::TooSoon(d) => self.reply(
                &name,
                format!(
                    "You had buffs a short while ago. Ask again in {}.",
                    wait_words(d)
                ),
            ),
            Joined::Full => {
                self.reply(
                    &name,
                    "The line is full. Ask again in a few minutes.".into(),
                );
                self.notes
                    .push(format!("{name} asked while the line was full."));
            }
        }
    }

    /// How often the advert may go: the owner's setting, never under five minutes nor the
    /// world's own limit.
    fn advertise_every(&self) -> Duration {
        let mins = self.s.advertise_minutes.max(self.server_advertise);
        Duration::from_secs(u64::from(mins) * 60).max(crate::shop::ADVERTISE_LEAST)
    }

    /// The advert: the owner's words, or what it casts and how to ask, as a line said aloud.
    fn advert(&self) -> String {
        let words = match self.s.advert.as_deref().map(str::trim) {
            Some(w) if !w.is_empty() => w.to_owned(),
            _ => format!(
                "I cast buffs on anyone who asks. Send me a tell saying {} to join the line.",
                self.keyword_list()
            ),
        };
        let line = if words.starts_with('/') {
            words
        } else {
            format!("/s {words}")
        };
        line.chars().take(400).collect()
    }

    /// Why no advert goes now, if one doesn't: Buff Others off, away from its post, buying
    /// components, or a fight.
    fn advert_held(&self, view: &View<'_>) -> Option<&'static str> {
        if self
            .looked_at
            .is_none_or(|t| view.now.saturating_sub(t) > Duration::from_secs(1))
        {
            return Some("Buff Others is off");
        }
        if view.world.fight.on() {
            return Some("a fight");
        }
        if self.restocking {
            return Some("buying components");
        }
        if self.post_distance().is_some_and(|d| d > self.s.post_reach) {
            return Some("away from its post");
        }
        None
    }

    /// Metres from the character to its post.
    fn post_distance(&self) -> Option<f32> {
        let (here, post) = (self.here?, self.post.as_ref()?);
        Some(distance(&here, &post.place))
    }

    /// Whether it should walk back to its post before the next player.
    fn walk_back_due(&self, now: Duration) -> bool {
        self.post_distance().is_some_and(|d| {
            d > self.s.post_reach
                && d <= self.s.walk_reach
                && self.post_hold.is_none_or(|t| now >= t)
        })
    }

    /// The headline and the page.
    fn update_desk(&mut self, now: Duration) {
        let at = self.post.as_ref().map(|p| match &p.label {
            Some(l) => format!("at {l}"),
            None => "at its post".to_owned(),
        });
        let away = self.post_distance().filter(|d| *d > self.s.post_reach);
        let mut taking = true;
        let headline = if let Some(Closed::Components(comp)) = &self.closed {
            taking = false;
            format!(
                "Not taking requests: too few {} for another player.",
                buff::plural(comp)
            )
        } else if self.restocking {
            "Buying components. Requests wait in line.".to_owned()
        } else if let Some(s) = &self.serving {
            format!(
                "Buffing {}: {} of {}.",
                s.entry.name,
                (s.next + 1).min(s.spells.len().max(1)),
                s.spells.len()
            )
        } else if let Some(d) = away {
            if d > self.s.walk_reach {
                format!(
                    "Its post is {} metres away, too far to walk back. Taking requests here.",
                    d.round()
                )
            } else {
                "Walking back to its post.".to_owned()
            }
        } else {
            match &at {
                Some(a) => format!("Taking requests {a}."),
                None => "Taking requests.".to_owned(),
            }
        };
        let mut line = Vec::new();
        if let Some(s) = &self.serving {
            line.push(Waiting {
                place: 0,
                name: s.entry.name.clone(),
                profile: self.display(&s.entry.profile),
                status: format!(
                    "casting {} of {}",
                    (s.next + 1).min(s.spells.len().max(1)),
                    s.spells.len()
                ),
            });
        }
        for (i, e) in self.line.waiting.iter().enumerate() {
            line.push(Waiting {
                place: i + 1,
                name: e.name.clone(),
                profile: self.display(&e.profile),
                status: wait_words(self.wait_for(i + 1)),
            });
        }
        let mut comps: Vec<(u32, ComponentRow)> = Vec::new();
        if let Some(c) = &self.character {
            if c.components_required {
                for (comp, b) in self.worst_burn() {
                    let carried = c.components.get(&comp).copied().unwrap_or(0);
                    let left = components::rounds_left(carried, &b);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let players = left.map(|r| r.floor().clamp(0.0, 1e6) as u32);
                    let out = carried < b.most.max(1);
                    let lasts = match players {
                        _ if out => "none left".to_owned(),
                        None => "lasts".to_owned(),
                        Some(1) => "enough for about 1 player".to_owned(),
                        Some(n) if n >= 1000 => "enough for over 1000 players".to_owned(),
                        Some(n) => format!("enough for about {n} players"),
                    };
                    comps.push((
                        if out { 0 } else { players.unwrap_or(u32::MAX) },
                        ComponentRow {
                            name: c.book.catalogue.component_name(comp),
                            carried,
                            lasts,
                            low: out || players.is_some_and(|n| n < self.s.low_players),
                            out,
                        },
                    ));
                }
            }
        }
        // The least lasting first.
        comps.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
        let comps: Vec<ComponentRow> = comps.into_iter().map(|(_, r)| r).collect();
        let restock = match (&self.s.vendor, &self.restock_line) {
            (Some(v), _) if self.restocking => format!("Buying components at {v}."),
            (Some(v), Some(l)) => format!(
                "Restocks at {v} when components last fewer than {} players. {l}",
                self.s.low_players
            ),
            (Some(v), None) => format!(
                "Restocks at {v} when components last fewer than {} players.",
                self.s.low_players
            ),
            (None, _) => "Restocking is off: no vendor is set.".to_owned(),
        };
        let count = |key: &str, families: usize| match &self.character {
            Some(_) => self.plans.get(key).map_or(0, Vec::len),
            // Before the character is read, the spells the profile names.
            None => families,
        };
        let mut profiles: Vec<(String, u32)> = self
            .single_offers()
            .map(|p| {
                let n = count(&p.key, p.families.len());
                (p.name.clone(), u32::try_from(n).unwrap_or(u32::MAX))
            })
            .collect();
        // A bundle that needs a mastery named: its own spells, the mastery besides.
        for (b, _) in &self.which {
            let base: usize = self
                .s
                .bundles
                .iter()
                .find(|x| x.name.eq_ignore_ascii_case(b))
                .map(|x| {
                    x.profiles
                        .iter()
                        .filter_map(|n| self.offers.iter().find(|o| o.key.eq_ignore_ascii_case(n)))
                        .map(|o| count(&o.key, o.families.len()))
                        .sum()
                })
                .unwrap_or(0);
            profiles.push((
                format!("{b} + mastery"),
                u32::try_from(base).unwrap_or(u32::MAX),
            ));
        }
        let used = self
            .used
            .iter()
            .filter_map(|(comp, n)| {
                self.character
                    .as_ref()
                    .map(|c| (c.book.catalogue.component_name(*comp), *n))
            })
            .collect();
        let last_tell = self
            .last_tell
            .as_ref()
            .map(|(n, at)| (n.clone(), ago(now.saturating_sub(*at))));
        // The card has the feature's line and the last tell already.
        let mut card = Vec::new();
        let names: Vec<String> = line.iter().map(|w| w.name.clone()).collect();
        card.push((
            "In line".to_owned(),
            match names.as_slice() {
                [] => "No one".to_owned(),
                [one] => one.clone(),
                [rest @ .., last] => format!("{}, then {last}", rest.join(", ")),
            },
        ));
        if let Some(r) = comps.first() {
            let all_fine = !r.low;
            card.push((
                "Components".to_owned(),
                if all_fine {
                    let mut s = r.lasts.clone();
                    if let Some(f) = s.get_mut(0..1) {
                        f.make_ascii_uppercase();
                    }
                    s
                } else {
                    format!("{} {}, {}", r.carried, buff::plural(&r.name), r.lasts)
                },
            ));
        }
        self.desk = Desk {
            headline: headline.clone(),
            taking,
            post: at,
            post_place: self.post.as_ref().map(Post::write),
            line,
            components: comps,
            restock,
            profiles,
            cooldown_minutes: u32::try_from(self.s.rules.cooldown.as_secs().div_ceil(60))
                .unwrap_or(u32::MAX),
            line_max: u32::try_from(self.s.rules.line_max).unwrap_or(u32::MAX),
            friends_first: self.s.rules.friends_first,
            advertise_minutes: self.s.advertise_minutes,
            advert: self.s.advert.clone().unwrap_or_default(),
            last_tell,
            served: self.served,
            buffs_cast: self.cast,
            buffs_failed: self.failed,
            used,
            card,
            ai: self
                .ai
                .as_ref()
                .map(crate::ai::Bridge::desk)
                .unwrap_or_default(),
            talk: self.talk.iter().cloned().collect(),
        };
        self.doing = Some(headline);
    }

    /// The turn of the player being served is over.
    fn finish_turn(&mut self) {
        let Some(s) = self.serving.take() else {
            return;
        };
        self.line.done();
        self.told_start.remove(&s.entry.key());
        let name = s.entry.name.clone();
        if s.cancelled {
            self.notes
                .push(format!("Stopped {name}'s buffs: {} were cast.", s.landed));
            self.served += 1;
            return;
        }
        self.served += 1;
        let total = s.spells.len();
        // The player's line names a few buffs; more are counted.
        let had = match s.had.len() {
            0 => String::new(),
            1..=3 => format!(" You already had {}.", buff::join(&s.had)),
            n => format!(" You already had {n} of them."),
        };
        if s.failed.is_empty() {
            self.reply(&name, format!("Done: {} buffs cast on you.{had}", s.landed));
            self.notes
                .push(format!("Buffed {name}: {} buffs.", s.landed));
        } else {
            let failed = buff::join(&s.failed);
            let not_cast = if s.failed.len() <= 3 {
                format!("Not cast: {failed}.")
            } else {
                format!("{} could not be cast.", s.failed.len())
            };
            self.reply(
                &name,
                format!("Done: {} of {total} buffs. {not_cast}{had}", s.landed),
            );
            self.notes.push(format!(
                "Buffed {name}: {} of {total} buffs. Not cast: {failed}.",
                s.landed
            ));
        }
    }

    /// The turn ends with a line to the player and the log, and no "Done".
    fn end_turn(&mut self, to_player: Option<String>, note: String) {
        let Some(s) = self.serving.take() else {
            return;
        };
        self.line.done();
        self.told_start.remove(&s.entry.key());
        if let Some(t) = to_player {
            self.reply(&s.entry.name, t);
        }
        self.notes.push(note);
    }
}

/// A profile's buffs split by what a player has on already: the ones to cast, and the names of
/// the ones on at their level or higher with more than the rebuff margin left.
fn already(
    c: &Character,
    planned: Vec<Planned>,
    on: Option<&[crate::follow::MateBuff]>,
) -> (Vec<Planned>, Vec<String>) {
    let Some(on) = on else {
        return (planned, Vec::new());
    };
    let cat = &c.book.catalogue;
    let mut had = Vec::new();
    let cast = planned
        .into_iter()
        .filter(|p| {
            let Some(sp) = cat.spells.get(&p.spell) else {
                return true;
            };
            let m = buff::margin(sp.duration, Duration::from_secs(300));
            let covered = on.iter().any(|b| {
                b.category == sp.family.category
                    && b.difficulty >= sp.difficulty
                    && b.left.is_none_or(|l| l > m)
            });
            if covered {
                had.push(p.name.clone());
            }
            !covered
        })
        .collect();
    (cast, had)
}

/// `text` to `name` as tells that each fit a chat line, its /tell included: whole sentences
/// where they fit, else cut between words. None to a name a tell can't reach.
pub(crate) fn tells(name: &str, text: &str, how: TalkHow) -> Vec<Told> {
    if !request::tellable(name) {
        return Vec::new();
    }
    let name = name.trim_start_matches('+');
    let room = CHAT_LINE_MAX
        .saturating_sub(tell_line(name, "").len())
        .max(40);
    fit_line(text, room)
        .into_iter()
        .map(|text| Told {
            name: name.to_owned(),
            text,
            how,
        })
        .collect()
}

/// `text` in pieces of at most `most` bytes: whole sentences together where they fit, a longer
/// sentence cut between words, a longer word cut where it must.
fn fit_line(text: &str, most: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for sentence in sentences(text) {
        if !cur.is_empty() && cur.len() + 1 + sentence.len() > most {
            out.push(std::mem::take(&mut cur));
        }
        if sentence.len() > most {
            for piece in split_line(&sentence, most) {
                if !cur.is_empty() && cur.len() + 1 + piece.len() > most {
                    out.push(std::mem::take(&mut cur));
                }
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(&piece);
            }
            continue;
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(&sentence);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// `text`'s sentences: each ends at a full stop, question or exclamation mark before a space.
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut words = text.split(' ').filter(|w| !w.is_empty()).peekable();
    while let Some(w) = words.next() {
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
        if w.ends_with(['.', '?', '!']) && words.peek().is_some() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// A conversation line as the log shows it, with how it was answered.
fn talk_detail(t: &TalkLine) -> String {
    let tag = match (&t.detail, t.how) {
        (None, how) => how.words().to_owned(),
        // A reason after a colon, what was done after a comma.
        (Some(d), TalkHow::Declined | TalkHow::Fixed) => format!("{}: {d}", t.how.words()),
        (Some(d), how) => format!("{}, {d}", how.words()),
    };
    if t.heard {
        format!("{} told it \"{}\" ({tag}).", t.player, t.text)
    } else {
        format!("Told {} \"{}\" ({tag}).", t.player, t.text)
    }
}

/// `text` cut into pieces of at most `most` bytes between its words, a longer word where it must.
fn split_line(text: &str, most: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        let mut word = word;
        // A word longer than a piece: cut at a character's edge.
        while word.len() > most {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            let mut at = most;
            while !word.is_char_boundary(at) {
                at -= 1;
            }
            out.push(word[..at].to_owned());
            word = &word[at..];
        }
        if !cur.is_empty() && cur.len() + 1 + word.len() > most {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

type Shared = Rc<RefCell<State>>;

/// Buff Others' activities, in the order the engine should hold them: the turns first, so its
/// row is the feature's.
#[must_use]
pub fn buff_others<C: From<Command> + 'static>(
    settings: BuffOthersSettings,
) -> Vec<Box<dyn Activity<C>>> {
    let clock: Arc<dyn crate::clock::Clock> = Arc::new(crate::clock::SystemClock::new(0));
    buff_others_with(settings, crate::ai::AiSettings::default(), clock).0
}

/// Buff Others with its AI answers on `ai`'s limits, its day read from `clock`, and the handle
/// the client keeps to tell it of the key and read what it spent.
pub fn buff_others_with<C: From<Command> + 'static>(
    settings: BuffOthersSettings,
    ai: crate::ai::AiSettings,
    clock: Arc<dyn crate::clock::Clock>,
) -> (Vec<Box<dyn Activity<C>>>, AiHandle) {
    let own = settings.own_buffs.then(|| BuffSettings {
        items: false,
        ..settings.casting()
    });
    let mana_below = settings.mana_below;
    let restock = SellSettings {
        junk: false,
        profile: false,
        free_slots: 0,
        burden_percent: 0,
        vendor: settings.vendor.clone(),
        restock: Vec::new(),
    };
    let mut state = State::new(settings);
    state.ai = Some(crate::ai::Bridge::new(BotFeature::BuffBotAi, ai, clock));
    let (o, w) = offers(&state.s, None);
    state.offers = o;
    state.which = w;
    state.update_desk(Duration::ZERO);
    let s: Shared = Rc::new(RefCell::new(state));
    let handle = AiHandle { s: Rc::clone(&s) };
    let mut v: Vec<Box<dyn Activity<C>>> = vec![
        Box::new(AiAnswers::new(Rc::clone(&s))),
        Box::new(Turns { s: Rc::clone(&s) }),
        Box::new(Replies {
            s: Rc::clone(&s),
            sending: None,
        }),
        Box::new(Mana {
            s: Rc::clone(&s),
            inner: AutoHeal::new(HealSettings {
                health_below: 0,
                stamina_below: 0,
                mana_below: Some(mana_below),
                ..HealSettings::fight_lines_only()
            }),
            line: mana_below,
        }),
    ];
    if let Some(casting) = own {
        v.push(Box::new(OwnBuffs {
            s: Rc::clone(&s),
            inner: AutoBuff::new(casting),
        }));
    }
    v.push(Box::new(BackToPost { s: Rc::clone(&s) }));
    v.push(Box::new(Advertising { s: Rc::clone(&s) }));
    v.push(Box::new(Restocking {
        s,
        inner: AutoSell::new(restock).buying_only(),
    }));
    (v, handle)
}

const NAME: &str = "Buff Others";

/// Advertising in local chat: what Buff Others casts and how to ask, every so often within the
/// world's own limit, only while Buff Others is on, at its post and not in a fight.
#[derive(Debug)]
pub struct Advertising {
    s: Shared,
}

impl<C: From<Command>> Activity<C> for Advertising {
    fn id(&self) -> &str {
        "buff-others-advertise"
    }

    fn name(&self) -> &str {
        "Advertising for Buff Others"
    }

    fn priority(&self) -> Priority {
        Priority::Errands
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBotAdvertise)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        if s.advert_held(view) == Some("Buff Others is off") {
            s.next_advert = None;
            return None;
        }
        let every = s.advertise_every();
        let due = *s.next_advert.get_or_insert(view.now + every);
        if view.now < due || s.advert_held(view).is_some() {
            return None;
        }
        Some(Want::because("It is time to say that it buffs."))
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let every = s.advertise_every();
        s.next_advert = Some(view.now + every);
        Step::Act(Action::say(s.advert(), "saying that it buffs"))
    }

    fn answered(&mut self, answer: &Answer, _: &View<'_>) -> After {
        if let Answer::Failed(why) | Answer::Refused(why) = answer {
            self.s
                .borrow_mut()
                .notes
                .push(format!("The advert did not go: {why}"));
            return After::Done(String::new());
        }
        After::Done("Advertised.".into())
    }

    fn reset(&mut self) {
        self.s.borrow_mut().next_advert = None;
    }
}

/// The turns of the line: each player's buffs in turn.
#[derive(Debug)]
pub struct Turns {
    s: Shared,
}

impl Turns {
    fn cast<C: From<Command>>(s: &mut State, c: &Character, now: Duration) -> Step<C> {
        let Some(sv) = s.serving.as_mut() else {
            return Step::Working;
        };
        let name = sv.entry.name.clone();
        if sv.cancelled || sv.next >= sv.spells.len() {
            s.finish_turn();
            return Step::Working;
        }
        let person = s
            .people
            .as_ref()
            .and_then(|p| p.find(&name, sv.entry.id).cloned());
        let Some(person) = person else {
            let since = *sv.gone_since.get_or_insert(now);
            if now.saturating_sub(since) >= GONE {
                s.end_turn(
                    None,
                    format!("{name} went out of sight, so their turn ended."),
                );
            }
            return Step::Working;
        };
        sv.gone_since = None;
        sv.entry.id = Some(person.id);
        // The rules again, now the player is in sight.
        let rules = s.s.rules.clone();
        if rules.min_level > 0 || rules.max_level.is_some() {
            match person.level {
                None if sv.appraised.is_none() => {
                    sv.appraised = Some(now);
                    sv.sent = Some(Sent::Appraise);
                    return Step::Act(
                        Action::command(
                            ActionKind::Use,
                            None,
                            C::from(Command::Appraise(person.id)),
                            format!("assessing {name} for the level rule"),
                        )
                        .routine(),
                    );
                }
                None if sv
                    .appraised
                    .is_some_and(|t| now.saturating_sub(t) < LEVEL_WAIT) =>
                {
                    return Step::Working;
                }
                level => {
                    if let Some(why) = rules.level_refusal(level) {
                        s.end_turn(Some(why), format!("{name} was refused by the level rule."));
                        return Step::Working;
                    }
                }
            }
        }
        if let Some(why) = rules.pk_refusal(person.player_killer) {
            s.end_turn(
                Some(why),
                format!("{name} was refused by the player killer rule."),
            );
            return Step::Working;
        }
        let far = match (s.here, person.place) {
            (Some(me), Some(them)) => distance(&me, &them) > s.s.range,
            _ => false,
        };
        let sv = s.serving.as_mut().expect("serving");
        if far {
            match sv.closer {
                None => {
                    sv.closer = Some(now + s.s.come_closer);
                    let range = s.s.range.round();
                    let secs = s.s.come_closer.as_secs();
                    s.reply(
                        &name,
                        format!(
                            "Please come within {range} metres of me. I will wait {secs} seconds."
                        ),
                    );
                }
                Some(t) if now >= t => {
                    s.end_turn(
                        Some(
                            "You did not come near enough. Tell me again when you are close."
                                .into(),
                        ),
                        format!("{name} did not come near enough, so their turn ended."),
                    );
                }
                Some(_) => {}
            }
            return Step::Working;
        }
        sv.closer = None;
        if c.busy {
            return Step::Working;
        }
        let p = sv.spells[sv.next].clone();
        if c.mana.0 < p.mana + 5 {
            s.need_mana = true;
            s.doing = Some("Getting mana back.".into());
            return Step::Working;
        }
        if c.stance != Stance::Magic {
            if c.caster.is_some() {
                sv.sent = Some(Sent::Stance);
                return Step::Act(Action::command(
                    ActionKind::Mode,
                    None,
                    C::from(Command::Fight(true)),
                    "going into the magic stance to cast",
                ));
            }
            let why = "Buff Others needs a wand, staff or orb held to cast.".to_owned();
            s.note(why.clone());
            s.hold = Some((now + Duration::from_secs(60), why));
            return Step::Working;
        }
        sv.sent = Some(Sent::Cast);
        Step::Act(Action::command(
            ActionKind::Cast,
            Some(AutoDomain::Support),
            C::from(Command::Cast {
                spell: p.spell,
                target: Some(p.target.unwrap_or(person.id)),
            }),
            format!("casting {} on {name}", p.name),
        ))
    }
}

impl<C: From<Command>> Activity<C> for Turns {
    fn id(&self) -> &str {
        "buff-others"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Combat
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn gives_way_to_heals(&self) -> bool {
        true
    }

    fn observe(&mut self, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        s.look(view);
        // Every tick's tells, even two ticks at one time.
        for t in &view.world.tells {
            s.heard(t, view.now);
        }
        if !view.world.tells.is_empty() {
            s.check_components(view.now);
            s.update_desk(view.now);
        }
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        let now = view.now;
        if s.hold.as_ref().is_some_and(|(t, _)| now < *t) || s.restocking {
            return None;
        }
        s.hold = None;
        if let Some(sv) = &s.serving {
            return Some(Want::because(format!("Buffing {}.", sv.entry.name)));
        }
        if s.line.waiting.is_empty() || s.walk_back_due(now) {
            return None;
        }
        let c = s.character.clone()?;
        // Before the next player: components for them, else the turn waits for a restock.
        let first = s.line.waiting.front()?.clone();
        if let Err(comp) = s.room_for_turn(&first.profile, &c) {
            if s.s.vendor.is_some() {
                return None;
            }
            let comp = c.book.catalogue.component_name(comp);
            s.line.leave(&first.name);
            s.reply(
                &first.name,
                format!(
                    "I have run too low on {} to buff you. Sorry.",
                    buff::plural(&comp)
                ),
            );
            return None;
        }
        Some(Want::because(format!("{} is next in line.", first.name)))
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let now = view.now;
        let Some(c) = s.character.clone() else {
            return Step::Working;
        };
        if s.serving.is_none() {
            let Some(e) = s.line.next(now) else {
                return Step::Working;
            };
            let planned = s.plans.get(&e.profile).cloned().unwrap_or_default();
            let shown = s.display(&e.profile);
            // What their own client says they have already is left out.
            let on = s
                .people
                .as_ref()
                .and_then(|p| p.find(&e.name, e.id))
                .and_then(|p| p.buffs.clone());
            let (spells, had) = already(&c, planned, on.as_deref());
            let person = s
                .people
                .as_ref()
                .and_then(|p| p.find(&e.name, e.id))
                .cloned();
            let (spells, empty_hands) = fit_to_hands(spells, person.as_ref(), &s.refused_items);
            if let Some(why) = empty_hands {
                let name = e.name.clone();
                s.reply(&name, format!("No weapon buffs for you: {why}."));
            }
            if spells.is_empty() && !had.is_empty() {
                let name = e.name.clone();
                s.line.done();
                s.reply(
                    &name,
                    format!(
                        "You already have every {shown} buff I cast, so there is nothing to add."
                    ),
                );
                s.notes
                    .push(format!("{name} already had every {shown} buff."));
                return Step::Working;
            }
            if spells.is_empty() {
                let name = e.name.clone();
                s.line.done();
                s.reply(
                    &name,
                    format!("I can't cast any of the {shown} buffs right now."),
                );
                return Step::Working;
            }
            if !s.told_start.contains(&e.key()) {
                s.reply(
                    &e.name,
                    format!("Your turn: casting {shown} now, {} buffs.", spells.len()),
                );
            }
            s.notes.push(format!(
                "Buffing {}: {shown}, {} buffs.",
                e.name,
                spells.len()
            ));
            s.serving = Some(Serving {
                entry: e,
                spells,
                next: 0,
                landed: 0,
                failed: Vec::new(),
                tries: 0,
                closer: None,
                gone_since: None,
                cancelled: false,
                sent: None,
                appraised: None,
                had,
            });
        }
        let step = Turns::cast(&mut s, &c, now);
        s.update_desk(now);
        step
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        let now = view.now;
        let tries = s.s.tries;
        let Some(sv) = s.serving.as_mut() else {
            return After::More;
        };
        let Some(sent) = sv.sent.take() else {
            return After::More;
        };
        // It goes again once the player or the activity it gave way to is done.
        if answer.gave_way() {
            return After::More;
        }
        match sent {
            Sent::Appraise => return After::More,
            Sent::Stance => {
                if let Answer::Refused(_) | Answer::Failed(_) = answer {
                    s.hold = Some((now + Duration::from_secs(10), String::new()));
                }
                return After::More;
            }
            Sent::Cast => {}
        }
        let spell = sv.spells.get(sv.next).cloned();
        let Some(spell) = spell else {
            return After::More;
        };
        match answer {
            Answer::Done => {
                sv.landed += 1;
                sv.next += 1;
                sv.tries = 0;
                s.cast += 1;
                s.need_mana = false;
            }
            Answer::Refused(why) => {
                let line = format!("Buff Others waits a minute: {why}");
                s.note(line.clone());
                s.hold = Some((now + Duration::from_secs(60), line));
            }
            Answer::Failed(_) | Answer::TimedOut => {
                let why = match answer {
                    Answer::Failed(w) => w.clone(),
                    _ => "no answer came".to_owned(),
                };
                let code = buff::code_of(&why);
                // An item that won't take the spell never will: left alone for the session.
                let item_refused = spell.target.is_some()
                    && (why.contains("cannot be cast on")
                        || why.contains("refused by the client")
                        || code == Some(0x03FF));
                if item_refused {
                    let item = spell.target;
                    if let Some(i) = item {
                        s.refused_items.insert(i);
                    }
                    let mut name = String::new();
                    if let Some(sv) = s.serving.as_mut() {
                        sv.failed.push(spell.name.clone());
                        // The rest aimed at that item go too.
                        sv.next += 1;
                        let mut i = sv.next;
                        while i < sv.spells.len() {
                            if sv.spells[i].target == item {
                                sv.spells.remove(i);
                            } else {
                                i += 1;
                            }
                        }
                        sv.tries = 0;
                        name.clone_from(&sv.entry.name);
                    }
                    s.failed += 1;
                    s.reply(
                        &name,
                        "What you hold can't take my spells, so I leave it be.".into(),
                    );
                } else if code == Some(0x0401) {
                    s.need_mana = true;
                } else if code.and_then(buff::hopeless).is_some() {
                    sv.failed.push(spell.name.clone());
                    sv.next += 1;
                    sv.tries = 0;
                    s.failed += 1;
                } else {
                    sv.tries += 1;
                    if sv.tries >= tries {
                        sv.failed.push(spell.name.clone());
                        sv.next += 1;
                        sv.tries = 0;
                        s.failed += 1;
                    }
                }
            }
        }
        if s.serving
            .as_ref()
            .is_some_and(|sv| sv.next >= sv.spells.len())
        {
            s.finish_turn();
        }
        s.update_desk(now);
        After::More
    }

    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        if let Some(sv) = s.serving.take() {
            s.line.put_back(sv.entry);
        }
        s.hold = None;
        s.need_mana = false;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.s.borrow_mut().notes)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        Report {
            settings: Some(s.settings_line()),
            doing: s.doing.clone(),
            warning: !s.desk.taking,
            notes: s.shown.iter().rev().take(3).rev().cloned().collect(),
            page: Some(Page::BuffOthers(Box::new(s.desk.clone()))),
            ..Report::default()
        }
    }

    fn set_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        let mut s = self.s.borrow_mut();
        let number = || {
            value
                .trim()
                .parse::<u32>()
                .map_err(|_| format!("{key} takes a whole number."))
        };
        let yes = || match value.trim() {
            "yes" | "on" | "true" => Ok(true),
            "no" | "off" | "false" => Ok(false),
            _ => Err(format!("{key} takes yes or no.")),
        };
        match key {
            "post" => match value.trim() {
                "clear" => s.post = None,
                v if v == "here" || v.starts_with("here|") => {
                    let here = s.here.ok_or("The character's place isn't known yet.")?;
                    let label = v
                        .strip_prefix("here|")
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .map(str::to_owned);
                    let line = match &label {
                        Some(l) => format!("Its post is set at {l}."),
                        None => "Its post is set where the character stands.".to_owned(),
                    };
                    s.post = Some(Post { place: here, label });
                    s.post_hold = None;
                    s.note_post(line);
                }
                v => {
                    let post = Post::read(v).ok_or("A post is a cell and a point.")?;
                    if s.post.as_ref() != Some(&post) {
                        s.note_post(match &post.label {
                            Some(l) => format!("Its post is set at {l}."),
                            None => "Its post is set where the character stood.".to_owned(),
                        });
                    }
                    s.post = Some(post);
                    s.post_hold = None;
                }
            },
            "cooldown_minutes" => {
                s.s.rules.cooldown = Duration::from_secs(u64::from(number()?.min(24 * 60)) * 60);
            }
            "line_max" => s.s.rules.line_max = usize::try_from(number()?.clamp(1, 50)).unwrap_or(8),
            "advertise_minutes" => {
                s.s.advertise_minutes = number()?.clamp(5, 24 * 60);
                s.next_advert = None;
            }
            "advert" => {
                let v = value.trim();
                if v.contains('\n') || v.chars().count() > 300 {
                    return Err("The advert is one line of at most 300 characters.".into());
                }
                s.s.advert = (!v.is_empty()).then(|| v.to_owned());
            }
            "friends_first" => s.s.rules.friends_first = yes()?,
            "pk" => s.s.rules.pk = PkRule::parse(value).ok_or("pk is everyone, non-pk or pk.")?,
            "min_level" => s.s.rules.min_level = number()?,
            "max_level" => {
                s.s.rules.max_level = match number()? {
                    0 => None,
                    n => Some(n),
                };
            }
            "ignore" => {
                s.s.rules.ignore = value
                    .split(',')
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            _ => return Err(format!("Buff Others has no setting {key}.")),
        }
        let now = s.looked_at.unwrap_or_default();
        s.update_desk(now);
        Ok(())
    }
}

/// Replies by tell, one line at a time within the chat limits.
#[derive(Debug)]
pub struct Replies {
    s: Shared,
    sending: Option<Told>,
}

/// What the client answers a line its chat limit holds back, which goes again.
pub const CHAT_LIMIT: &str = "the chat limit is reached";

/// A tell's line as the chat box takes it.
#[must_use]
pub fn tell_line(name: &str, text: &str) -> String {
    format!("/t {name}, {text}")
}

impl<C: From<Command>> Activity<C> for Replies {
    fn id(&self) -> &str {
        "buff-others-tells"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Vitals
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        s.release(view.now);
        let name = &s.outbox.front()?.name;
        Some(Want::because(format!("A reply to {name} waits.")))
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let Some(told) = s.outbox.pop_front() else {
            return Step::Working;
        };
        let line = tell_line(&told.name, &told.text);
        let name = told.name.clone();
        self.sending = Some(told);
        Step::Act(Action {
            kind: ActionKind::Chat,
            domain: Some(AutoDomain::Support),
            body: Body::Line(line),
            timeout: ActionKind::Chat.default_timeout(),
            what: format!("telling {name}"),
            routine: false,
            yields: false,
        })
    }

    fn answered(&mut self, answer: &Answer, _: &View<'_>) -> After {
        let sent = self.sending.take();
        match (answer, sent) {
            // The client's own chat limit held it: it goes again, first.
            (Answer::Failed(why), Some(line)) if why.contains(CHAT_LIMIT) => {
                self.s.borrow_mut().outbox.push_front(line);
            }
            // Sent: only now is it part of the conversation.
            (Answer::Done, Some(t)) => {
                self.s.borrow_mut().talked(&t.name, false, &t.text, t.how);
            }
            (Answer::Failed(why) | Answer::Refused(why), Some(t)) => {
                self.s
                    .borrow_mut()
                    .notes
                    .push(format!("A tell to {} did not go: {why}", t.name));
            }
            (Answer::TimedOut, Some(t)) => {
                self.s.borrow_mut().notes.push(format!(
                    "A tell to {} had no answer, so it may not have gone.",
                    t.name
                ));
            }
            _ => {}
        }
        After::More
    }

    fn reset(&mut self) {
        self.sending = None;
        self.s.borrow_mut().outbox.clear();
    }

    fn take_details(&mut self) -> Vec<String> {
        let mut s = self.s.borrow_mut();
        s.settle_heard();
        std::mem::take(&mut s.details)
    }
}

/// The character's own mana, by Auto-Heal's methods, under the line or when a cast needs it.
#[derive(Debug)]
pub struct Mana {
    s: Shared,
    inner: AutoHeal,
    line: u32,
}

impl<C: From<Command>> Activity<C> for Mana {
    fn id(&self) -> &str {
        "buff-others-mana"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Vitals
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn yields_to(&self) -> Option<BotFeature> {
        Some(BotFeature::Vitals)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let need = {
            let mut s = self.s.borrow_mut();
            s.look(view);
            s.need_mana
        };
        self.inner.settings.mana_below = Some(if need { 100 } else { self.line });
        Activity::<C>::want(&mut self.inner, view)
    }

    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C> {
        own_step(self.inner.next(view, budget), "Its own healing")
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        own_after(
            Activity::<C>::answered(&mut self.inner, answer, view),
            "Its own healing",
        )
    }

    fn reset(&mut self) {
        Activity::<C>::reset(&mut self.inner);
    }

    fn take_notes(&mut self) -> Vec<String> {
        own_notes(
            Activity::<C>::take_notes(&mut self.inner),
            "Auto-Heal",
            "Its own healing",
        )
    }
}

/// The profile name of Buff Others' own casting buffs.
const CASTING: &str = "Casting";

/// The self buffs that make casting for others work, of the families this era has: Focus,
/// Willpower, the mastery of each school `profiles` cast from, Mana Conversion while trained, and
/// mana renewal. Never an item buff.
#[must_use]
pub fn casting_families(c: &Character, profiles: &[Profile]) -> Vec<String> {
    let cat = &c.book.catalogue;
    let schools: BTreeSet<crate::character::School> = profiles
        .iter()
        .flat_map(|p| &p.families)
        .flat_map(|f| cat.family_named(f))
        .map(|k| k.school)
        .collect();
    let mut skills: Vec<&str> = schools.iter().map(|s| s.skill_name()).collect();
    if c.skills
        .values()
        .any(|s| s.trained && s.name == "Mana Conversion")
    {
        skills.push("Mana Conversion");
    }
    let mut out: Vec<String> = vec!["Focus Self".into(), "Willpower Self".into()];
    for skill in skills {
        if let Some(n) = buff::skill_buff_names(skill)
            .into_iter()
            .find(|n| !cat.family_named(n).is_empty())
        {
            out.push(n);
        }
    }
    out.push("Mana Renewal Self".into());
    out.retain(|n| cat.family_named(n).iter().any(|k| k.aim == Aim::Caster));
    out
}

/// The buffs its casting needs, kept up between players, beside Auto-Buff when that is on: a
/// buff either has up is up for both.
#[derive(Debug)]
pub struct OwnBuffs {
    s: Shared,
    inner: AutoBuff,
}

impl OwnBuffs {
    /// The casting families for the character as it is now, in the profile it keeps up; whether
    /// there is any.
    fn plan(&mut self, view: &View<'_>) -> bool {
        let Some(c) = view.world.character.as_ref() else {
            return false;
        };
        let families = casting_families(c, &self.s.borrow().s.profiles);
        if families.is_empty() {
            return false;
        }
        let st = &mut self.inner.settings;
        if st.profile != CASTING || st.chosen().families != families {
            st.profiles = vec![Profile {
                name: CASTING.to_owned(),
                families,
            }];
            st.profile = CASTING.to_owned();
        }
        true
    }
}

impl<C: From<Command>> Activity<C> for OwnBuffs {
    fn id(&self) -> &str {
        "buff-others-own"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Buffs
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn gives_way_to_heals(&self) -> bool {
        true
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::BuffLanded]
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        self.s.borrow_mut().look(view);
        if !self.plan(view) {
            return None;
        }
        Activity::<C>::want(&mut self.inner, view)
    }

    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C> {
        own_step(self.inner.next(view, budget), "Its own buffing")
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        own_after(
            Activity::<C>::answered(&mut self.inner, answer, view),
            "Its own buffing",
        )
    }

    fn reset(&mut self) {
        Activity::<C>::reset(&mut self.inner);
    }

    fn take_notes(&mut self) -> Vec<String> {
        own_notes(
            Activity::<C>::take_notes(&mut self.inner),
            "Auto-Buff",
            "Its own buffing",
        )
    }
}

/// Walking back to its post between players: after a cast that moved it, a death or a relog.
#[derive(Debug)]
pub struct BackToPost {
    s: Shared,
}

impl<C: From<Command>> Activity<C> for BackToPost {
    fn id(&self) -> &str {
        "buff-others-post"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Travel
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved]
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        if s.serving.is_some() || s.restocking || !s.walk_back_due(view.now) {
            return None;
        }
        let d = s.post_distance()?;
        Some(Want::because(format!(
            "Its post is {} metres away.",
            d.round()
        )))
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let s = self.s.borrow();
        let (Some(post), Some(d)) = (s.post.clone(), s.post_distance()) else {
            return Step::Working;
        };
        let secs = (d / 2.0 + 10.0).clamp(10.0, 240.0);
        Step::Act(
            Action::command(
                ActionKind::Move,
                Some(AutoDomain::Nav),
                C::from(Command::MoveTo {
                    object: None,
                    place: post.place,
                    range: 1.0,
                }),
                "walking back to its post".to_owned(),
            )
            .with_timeout(Duration::from_secs_f32(secs)),
        )
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        match answer {
            Answer::Done => s.post_hold = None,
            Answer::Refused(_) => {
                s.post_hold = Some(view.now + crate::player_yield());
            }
            Answer::Failed(why) => {
                let wait = if why.contains("interrupted") || why.contains("player_moving") {
                    crate::player_yield()
                } else {
                    s.note(format!(
                        "It could not walk back to its post ({why}). It takes requests where it stands and tries again in a minute."
                    ));
                    Duration::from_secs(60)
                };
                s.post_hold = Some(view.now + wait);
            }
            Answer::TimedOut => {
                s.post_hold = Some(view.now + Duration::from_secs(60));
            }
        }
        After::More
    }
}

/// Restocking components through Auto-Sell's vendor trip: a walk to the vendor, the buying and
/// a walk back. Each action needs the vendor trip feature's rule as well as Buff Others'.
#[derive(Debug)]
pub struct Restocking {
    s: Shared,
    inner: AutoSell,
}

impl<C: From<Command>> Activity<C> for Restocking {
    fn id(&self) -> &str {
        "buff-others-restock"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Errands
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::BuffBot)
    }

    fn also_gated_by(&self) -> &[BotFeature] {
        &[BotFeature::VendorTrip]
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved, Signal::QueueServed]
    }

    fn stall_after(&self) -> Duration {
        Duration::from_secs(90)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        if s.serving.is_some() {
            return None;
        }
        if !self.inner.on_trip() {
            if s.restocking {
                s.restocking = false;
                s.restock_line = self.inner.last_trip().map(str::to_owned);
                if let Some(l) = s.restock_line.clone() {
                    s.note(l);
                }
                s.update_desk(view.now);
            }
            if !s.restock_due || self.inner.held(view.now).is_some() {
                return None;
            }
            self.inner.settings.restock = s.restock_list.clone();
            self.inner.settings.vendor.clone_from(&s.s.vendor);
            self.inner.restock_now();
        }
        drop(s);
        let w = Activity::<C>::want(&mut self.inner, view);
        if w.is_some() {
            let mut s = self.s.borrow_mut();
            if !s.restocking {
                s.restocking = true;
                s.restock_due = false;
                if let Some((first, _)) = s.line.waiting.front().map(|e| (e.name.clone(), ())) {
                    s.reply(
                        &first,
                        "I am buying components and will be back shortly. You are next.".into(),
                    );
                }
                s.update_desk(view.now);
            }
        }
        w
    }

    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C> {
        own_step(self.inner.next(view, budget), "Its restocking trip")
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        own_after(
            Activity::<C>::answered(&mut self.inner, answer, view),
            "Its restocking trip",
        )
    }

    fn reset(&mut self) {
        Activity::<C>::reset(&mut self.inner);
        self.s.borrow_mut().restocking = false;
    }

    fn take_notes(&mut self) -> Vec<String> {
        own_notes(
            Activity::<C>::take_notes(&mut self.inner),
            "Auto-Sell",
            "Its restocking trip",
        )
    }
}

/// What one player of each profile burns of each component, by the profile's key, as the
/// character casts them now.
#[must_use]
pub fn profile_burns(
    c: &Character,
    settings: &BuffOthersSettings,
) -> BTreeMap<String, BTreeMap<u32, Burn>> {
    let mut st = State::new(settings.clone());
    st.plan_profiles(c);
    st.burns
}

/// A wrapped feature's lines said as Buff Others' own: "Auto-Heal waits for mana to cast." as
/// "Its own healing waits for mana to cast.", so the log never names a feature that may be off.
pub(crate) fn own_notes(notes: Vec<String>, inner: &str, words: &str) -> Vec<String> {
    notes
        .into_iter()
        .map(|n| match n.strip_prefix(inner) {
            Some(rest) => format!("{words}{rest}"),
            None => n,
        })
        .collect()
}

/// A wrapped feature's step, its why said as Buff Others' own.
fn own_step<C>(step: Step<C>, words: &str) -> Step<C> {
    match step {
        Step::Done(why) if !why.is_empty() => Step::Done(format!("{words}: {why}")),
        Step::Failed(why) if !why.is_empty() => Step::Failed(format!("{words}: {why}")),
        other => other,
    }
}

/// A wrapped feature's answer, its why said as Buff Others' own.
pub(crate) fn own_after(after: After, words: &str) -> After {
    match after {
        After::Done(why) if !why.is_empty() => After::Done(format!("{words}: {why}")),
        After::Failed(why) if !why.is_empty() => After::Failed(format!("{words}: {why}")),
        other => other,
    }
}
