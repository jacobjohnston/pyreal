//! Combat events: what the character's fights did, typed and keyed by object id.
//!
//! The host decodes them from the server's combat messages (hits, evades, the killer's notice, a
//! creature's death motion, its health) and hands them to its own automation and, as
//! `combat.*` events, to plugins. A monster is named by its object id wherever the host can tell
//! which one was meant, so two monsters of one name are two monsters.

use crate::value::Value;

/// A damage type, from the game's damage type mask (its lowest named bit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DamageType {
    Slash,
    Pierce,
    Bludgeon,
    Cold,
    Fire,
    Acid,
    Lightning,
    Nether,
    /// Health, stamina or mana taken by a drain or harm spell.
    Drain,
    /// Anything else, by its mask.
    Other(u32),
}

impl DamageType {
    /// The eight elements, in the order a rule set to auto tries them when nothing says better.
    pub const ELEMENTS: [Self; 8] = [
        Self::Fire,
        Self::Lightning,
        Self::Cold,
        Self::Acid,
        Self::Slash,
        Self::Pierce,
        Self::Bludgeon,
        Self::Nether,
    ];

    /// The type a damage type mask names: its lowest named bit.
    #[must_use]
    pub const fn from_mask(mask: u32) -> Self {
        if mask & 0x1 != 0 {
            Self::Slash
        } else if mask & 0x2 != 0 {
            Self::Pierce
        } else if mask & 0x4 != 0 {
            Self::Bludgeon
        } else if mask & 0x8 != 0 {
            Self::Cold
        } else if mask & 0x10 != 0 {
            Self::Fire
        } else if mask & 0x20 != 0 {
            Self::Acid
        } else if mask & 0x40 != 0 {
            Self::Lightning
        } else if mask & 0x400 != 0 {
            Self::Nether
        } else if mask & 0x380 != 0 {
            Self::Drain
        } else {
            Self::Other(mask)
        }
    }

    /// Its bit in the damage type mask (0 for drains and others).
    #[must_use]
    pub const fn mask(self) -> u32 {
        match self {
            Self::Slash => 0x1,
            Self::Pierce => 0x2,
            Self::Bludgeon => 0x4,
            Self::Cold => 0x8,
            Self::Fire => 0x10,
            Self::Acid => 0x20,
            Self::Lightning => 0x40,
            Self::Nether => 0x400,
            Self::Drain | Self::Other(_) => 0,
        }
    }

    /// Its word in events and settings ("fire").
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Slash => "slash",
            Self::Pierce => "pierce",
            Self::Bludgeon => "bludgeon",
            Self::Cold => "cold",
            Self::Fire => "fire",
            Self::Acid => "acid",
            Self::Lightning => "lightning",
            Self::Nether => "nether",
            Self::Drain => "drain",
            Self::Other(_) => "other",
        }
    }

    /// The type a word names; "blunt" and "electric" as the old tools wrote them.
    #[must_use]
    pub fn from_key(word: &str) -> Option<Self> {
        Some(match word.trim().to_ascii_lowercase().as_str() {
            "slash" | "slashing" | "blade" => Self::Slash,
            "pierce" | "piercing" => Self::Pierce,
            "bludgeon" | "bludgeoning" | "blunt" => Self::Bludgeon,
            "cold" | "frost" => Self::Cold,
            "fire" | "flame" => Self::Fire,
            "acid" => Self::Acid,
            "lightning" | "electric" => Self::Lightning,
            "nether" => Self::Nether,
            _ => return None,
        })
    }

    /// Its name for the player ("Fire").
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Slash => "Slashing",
            Self::Pierce => "Piercing",
            Self::Bludgeon => "Bludgeoning",
            Self::Cold => "Cold",
            Self::Fire => "Fire",
            Self::Acid => "Acid",
            Self::Lightning => "Lightning",
            Self::Nether => "Nether",
            Self::Drain => "Drain",
            Self::Other(_) => "Other",
        }
    }
}

/// Whose side of a blow: the character's own blow, or one at the character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The character struck (or cast at) the other.
    Dealt,
    /// The other struck (or cast at) the character.
    Taken,
}

impl Side {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Dealt => "dealt",
            Self::Taken => "taken",
        }
    }
}

/// How the character attacked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackKind {
    Melee,
    Missile,
    Magic,
}

impl AttackKind {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Melee => "melee",
            Self::Missile => "missile",
            Self::Magic => "magic",
        }
    }
}

/// Where a blow is aimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Height {
    High,
    #[default]
    Medium,
    Low,
}

impl Height {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    /// The game's attack height: 1 high, 2 medium, 3 low.
    #[must_use]
    pub const fn from_wire(h: u32) -> Self {
        match h {
            1 => Self::High,
            3 => Self::Low,
            _ => Self::Medium,
        }
    }

    #[must_use]
    pub fn from_key(word: &str) -> Option<Self> {
        Some(match word.trim().to_ascii_lowercase().as_str() {
            "high" => Self::High,
            "medium" | "mid" => Self::Medium,
            "low" => Self::Low,
            _ => return None,
        })
    }
}

/// One thing a fight did.
#[derive(Debug, Clone, PartialEq)]
pub enum CombatEvent {
    /// The character attacked `target`: a swing or a shot at its power, or a spell cast at it.
    Attack {
        target: u32,
        kind: AttackKind,
        height: Option<Height>,
        power: Option<f32>,
        spell: Option<u32>,
    },
    /// A blow landed: `other` is the monster hit or the one hitting (its id when the host can
    /// tell which of that name it was), `name` its name.
    Damage {
        side: Side,
        other: Option<u32>,
        name: String,
        amount: u32,
        damage_type: DamageType,
        critical: bool,
        /// The share of the target's health it took, where the server says (0 to 1).
        share: Option<f64>,
        /// The body part hit, for a blow taken.
        location: Option<u32>,
        /// The spell, for a blow by magic.
        spell: Option<String>,
    },
    /// A blow missed: the monster evaded the character's, or the character evaded its.
    Evaded {
        side: Side,
        other: Option<u32>,
        name: String,
    },
    /// A spell was resisted: the monster resisted the character's, or the character resisted its.
    Resisted {
        side: Side,
        other: Option<u32>,
        name: String,
    },
    /// The character's spell landed on a monster (a debuff, not a blow).
    Landed {
        other: Option<u32>,
        name: String,
        spell: String,
    },
    /// A creature's health as the server last said, 0 to 1.
    Health { id: u32, fraction: f32 },
    /// A creature died: `own` when it was the character's kill.
    Kill { id: u32, name: String, own: bool },
}

impl CombatEvent {
    /// The event a plugin hears for it: its name and its table.
    #[must_use]
    pub fn to_event(&self) -> crate::Event {
        let id = |v: Option<u32>| v.map_or(Value::Nil, Value::from);
        let (name, data) = match self {
            Self::Attack {
                target,
                kind,
                height,
                power,
                spell,
            } => {
                let mut d = Value::map()
                    .with("target", *target)
                    .with("kind", kind.key());
                if let Some(h) = height {
                    d = d.with("height", h.key());
                }
                if let Some(p) = power {
                    d = d.with("power", f64::from(*p));
                }
                if let Some(s) = spell {
                    d = d.with("spell", *s);
                }
                ("combat.attack", d)
            }
            Self::Damage {
                side,
                other,
                name,
                amount,
                damage_type,
                critical,
                share,
                location,
                spell,
            } => {
                let mut d = Value::map()
                    .with("side", side.key())
                    .with("id", id(*other))
                    .with("name", name.as_str())
                    .with("amount", *amount)
                    .with("type", damage_type.key())
                    .with("critical", *critical);
                if let Some(s) = share {
                    d = d.with("share", *s);
                }
                if let Some(l) = location {
                    d = d.with("location", *l);
                }
                if let Some(s) = spell {
                    d = d.with("spell", s.as_str());
                }
                ("combat.damage", d)
            }
            Self::Evaded { side, other, name } => (
                "combat.evaded",
                Value::map()
                    .with("side", side.key())
                    .with("id", id(*other))
                    .with("name", name.as_str()),
            ),
            Self::Resisted { side, other, name } => (
                "combat.resisted",
                Value::map()
                    .with("side", side.key())
                    .with("id", id(*other))
                    .with("name", name.as_str()),
            ),
            Self::Landed { other, name, spell } => (
                "combat.landed",
                Value::map()
                    .with("id", id(*other))
                    .with("name", name.as_str())
                    .with("spell", spell.as_str()),
            ),
            Self::Health { id, fraction } => (
                "combat.health",
                Value::map()
                    .with("id", *id)
                    .with("fraction", f64::from(*fraction)),
            ),
            Self::Kill { id, name, own } => (
                "combat.kill",
                Value::map()
                    .with("id", *id)
                    .with("name", name.as_str())
                    .with("own", *own),
            ),
        };
        crate::Event::new(name, data)
    }

    /// The monster it is about, where the host could tell.
    #[must_use]
    pub const fn monster(&self) -> Option<u32> {
        match self {
            Self::Attack { target, .. } => Some(*target),
            Self::Damage { other, .. }
            | Self::Evaded { other, .. }
            | Self::Resisted { other, .. }
            | Self::Landed { other, .. } => *other,
            Self::Health { id, .. } | Self::Kill { id, .. } => Some(*id),
        }
    }
}

/// The names of the combat events, as [`CombatEvent::to_event`] gives them.
pub const COMBAT_EVENTS: [&str; 7] = [
    "combat.attack",
    "combat.damage",
    "combat.evaded",
    "combat.resisted",
    "combat.landed",
    "combat.health",
    "combat.kill",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_names_its_lowest_damage_type_and_words_read_back() {
        assert_eq!(DamageType::from_mask(0x10), DamageType::Fire);
        assert_eq!(DamageType::from_mask(0x3), DamageType::Slash);
        assert_eq!(DamageType::from_mask(0x400), DamageType::Nether);
        assert_eq!(DamageType::from_mask(0x80), DamageType::Drain);
        assert_eq!(DamageType::from_mask(0), DamageType::Other(0));
        for t in DamageType::ELEMENTS {
            assert_eq!(DamageType::from_key(t.key()), Some(t));
            assert_eq!(DamageType::from_mask(t.mask()), t);
        }
        assert_eq!(DamageType::from_key("blunt"), Some(DamageType::Bludgeon));
        assert_eq!(
            DamageType::from_key("electric"),
            Some(DamageType::Lightning)
        );
        assert_eq!(Height::from_wire(1), Height::High);
        assert_eq!(Height::from_wire(3), Height::Low);
    }

    #[test]
    fn every_event_is_named_in_the_list_and_carries_its_monster() {
        let events = [
            CombatEvent::Attack {
                target: 5,
                kind: AttackKind::Melee,
                height: Some(Height::High),
                power: Some(0.5),
                spell: None,
            },
            CombatEvent::Damage {
                side: Side::Dealt,
                other: Some(5),
                name: "Drudge".into(),
                amount: 12,
                damage_type: DamageType::Fire,
                critical: false,
                share: Some(0.2),
                location: None,
                spell: None,
            },
            CombatEvent::Evaded {
                side: Side::Taken,
                other: Some(5),
                name: "Drudge".into(),
            },
            CombatEvent::Resisted {
                side: Side::Dealt,
                other: Some(5),
                name: "Drudge".into(),
            },
            CombatEvent::Landed {
                other: Some(5),
                name: "Drudge".into(),
                spell: "Imperil Other I".into(),
            },
            CombatEvent::Health {
                id: 5,
                fraction: 0.5,
            },
            CombatEvent::Kill {
                id: 5,
                name: "Drudge".into(),
                own: true,
            },
        ];
        for e in &events {
            let ev = e.to_event();
            assert!(COMBAT_EVENTS.contains(&ev.name.as_str()), "{}", ev.name);
            assert_eq!(e.monster(), Some(5));
        }
        let d = events[1].to_event();
        assert_eq!(d.data.get("type").as_str(), Some("fire"));
        assert_eq!(d.data.get("side").as_str(), Some("dealt"));
        assert_eq!(d.data.get("id").as_i64(), Some(5));
        assert_eq!(events[6].to_event().data.get("own").as_bool(), Some(true));
    }
}
