//! Spell filtering, favorite placement and what keeps a spell from being cast.
use crate::UiRequest;
use pyreal_primitives::EraId;

/// The default spell-filter setting when section `0x0020` is absent — every
/// school and every level. The protocol decoder uses the same
/// number; it is repeated here because this crate does not depend on `pyreal-protocol`.
pub const DEFAULT_SPELL_FILTERS: u32 = 0x3FFF;

/// The **first** formula slot, decrypted — subtracts the key
/// from every non-zero slot in place, so slot 0 keeps its position and a zero slot stays zero.
///
/// `pyreal_assets::tables::SpellBase::comps` drops the zero slots, which loses that position; the
/// power component has to be read off `raw_comps[0]` and the key.
#[must_use]
pub const fn power_component(raw_comp0: u32, comp_key: u32) -> u32 {
    if raw_comp0 == 0 {
        0
    } else {
        raw_comp0.wrapping_sub(comp_key)
    }
}

/// Whether two spell names are the same name, case aside: the rule [`crate::GameView::spells_named`]
/// matches by. Letters fold as Unicode lowercases them.
#[must_use]
pub fn same_spell_name(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

/// The school and level masks use different, disjoint bits.
#[must_use]
pub const fn school_mask(school: u32) -> u32 {
    match school {
        1 => 8,
        2 => 4,
        3 => 2,
        4 => 1,
        5 => 0x2000,
        _ => 0,
    }
}
/// The ninth level has a persisted bit even when no control exposes it.
#[must_use]
pub const fn level_mask(level: u32) -> u32 {
    if level >= 1 && level <= 9 {
        0x10 << (level - 1)
    } else {
        0
    }
}
#[must_use]
pub const fn accepts(filters: u32, school: u32, level: u32) -> bool {
    filters & school_mask(school) != 0 && filters & level_mask(level) != 0
}
/// What a spell is about, as the Spellbook's filters for one school sort them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpellTopic {
    Slashing,
    Piercing,
    Bludgeoning,
    Fire,
    Cold,
    Acid,
    Lightning,
    /// A Life spell of no element: heals, drains, transfers, Armor and the like.
    NoElement,
    Attribute,
    Skill,
    Weapon,
    Armor,
    Portal,
    Lock,
    NetherDamage,
    DamageOverTime,
    Weakening,
}

/// The spell's category in the later eras' numbering: the 1999 table's numbers run lower, as
/// categories were added between the others afterwards.
#[must_use]
pub const fn later_category(era: EraId, category: u32) -> u32 {
    if !matches!(era, EraId::Launch) {
        return category;
    }
    match category {
        0..=12 => category,
        13..=80 => category + 4,
        81..=169 => category + 6,
        _ => category + 22,
    }
}

/// What a spell of `school` and `category`, as the world's own spell table numbers it, is about;
/// `None` for one its school's filters have no place for, such as a dispel.
#[must_use]
pub const fn spell_topic(era: EraId, school: u32, category: u32) -> Option<SpellTopic> {
    use SpellTopic as T;
    /// The order each run of seven elements has in the table.
    const ELEMENTS: [SpellTopic; 7] = [
        T::Acid,
        T::Bludgeoning,
        T::Cold,
        T::Lightning,
        T::Fire,
        T::Piercing,
        T::Slashing,
    ];
    // The 1999 Hide Value and True Value, whose places the weapon spells took later.
    if matches!((era, school, category), (EraId::Launch, 3, 172 | 173)) {
        return None;
    }
    let c = later_category(era, category);
    Some(match (school, c) {
        // Bolts and arcs, blasts, volleys, rings, walls, strikes and streaks.
        (1, 117..=123) => ELEMENTS[(c - 117) as usize],
        (1, 131..=137) => ELEMENTS[(c - 131) as usize],
        (1, 207..=213) => ELEMENTS[(c - 207) as usize],
        (1, 222..=249) => ELEMENTS[((c - 222) % 7) as usize],
        // Protections and vulnerabilities in turn.
        (2, 101..=114) => ELEMENTS[((c - 101) / 2) as usize],
        (2, _) => T::NoElement,
        (3, 152..=159 | 194 | 195 | 695) => T::Weapon,
        (3, 160..=175) => T::Armor,
        (3, 200..=203 | 214 | 215) => T::Portal,
        (3, 192 | 193) => T::Lock,
        (4, 1..=12) => T::Attribute,
        (4, 250) => return None,
        (4, _) => T::Skill,
        (5, 636..=638) => T::DamageOverTime,
        (5, 642 | 643) => T::Weakening,
        (5, _) => T::NetherDamage,
        _ => return None,
    })
}

/// A move removes only a displayed row. Duplicate refusal inspects the stored bank instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FavoritePlan {
    pub remove: bool,
    pub index: i32,
}
impl FavoritePlan {
    #[must_use]
    pub fn new(
        raw: &[u32],
        rows: &[u32],
        spell: u32,
        mut index: i32,
        move_allowed: bool,
    ) -> Option<Self> {
        if spell == 0 || (!move_allowed && raw.contains(&spell)) {
            return None;
        }
        let old = rows.iter().position(|id| *id == spell);
        if old.is_some_and(|i| i32::try_from(i).unwrap_or(i32::MAX) < index) {
            index -= 1;
        }
        if index == -1 {
            index = i32::try_from(rows.len() + 1 - usize::from(old.is_some())).unwrap_or(i32::MAX);
        }
        Some(Self {
            remove: old.is_some(),
            index,
        })
    }
    #[must_use]
    pub fn requests(self, spell_id: u32, tab: usize) -> Vec<UiRequest> {
        let mut requests = Vec::new();
        if self.remove {
            requests.push(UiRequest::RemoveSpellFavorite { spell_id, tab });
        }
        requests.push(UiRequest::AddSpellFavorite {
            spell_id,
            index: self.index,
            tab,
        });
        requests
    }
}

/// Why a spell cannot be cast now, as the spell bar shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpellUnready {
    /// The player carries none of a component the formula needs: its name, when the component
    /// table has it.
    MissingComponent(Option<String>),
    /// The selected target stands past the spell's reach.
    OutOfRange,
}

impl SpellUnready {
    /// The sentence a slot's tooltip gives for it.
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::MissingComponent(Some(name)) => {
                format!("A required spell component is missing: {name}.")
            }
            Self::MissingComponent(None) => "This spell requires missing components.".into(),
            Self::OutOfRange => "Your target is out of range.".into(),
        }
    }
}
