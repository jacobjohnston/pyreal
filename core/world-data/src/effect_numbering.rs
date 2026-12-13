//! The data files' physics script and sound numbers.
//!
//! A physics script table and a sound table key their rows by a number, and a message or a spell
//! names a row by that number. `portal.dat` files number them differently from the `client_*.dat`
//! files: they have no row for script 30 (a later file's second black skill drop), so every later
//! script from 31 up is one lower in them, and their sounds from raising a stat to the last
//! trigger sounds sit 0x15 lower. A client looks up what it receives as sent, so whoever names a
//! later number on such files says it in their numbering first: a server working in later numbers
//! when it sends, the client for the scripts it asks for itself.

use pyreal_primitives::ContainerEra;

/// The client's mark on a script it plays for a Bludgeoning spell, which shares Armor's look
/// (`pyreal_animation::MotionDriver::mark_next_script`).
pub const MARK_BLUDGEONING: u8 = 1;

/// The client's mark on a script it plays for a weapon aura or an armor bane or lure, which share
/// their looks by colour: `MARK_AURA` plus what the spell changes ([`aura_of`]).
pub const MARK_AURA: u8 = 0x10;
/// What a weapon aura changes: its damage, its elemental damage, its attack, its defense, its
/// speed or its mana conversion; what a bane or lure changes: its armor's resistance to fire,
/// cold, lightning, acid, piercing, slashing or bludgeoning; anything else (a lock, a dispel).
pub const AURA_DAMAGE: u8 = 0;
pub const AURA_ELEMENTAL: u8 = 1;
pub const AURA_ATTACK: u8 = 2;
pub const AURA_DEFENSE: u8 = 3;
pub const AURA_SPEED: u8 = 4;
pub const AURA_MANA: u8 = 5;
pub const BANE_FIRE: u8 = 6;
pub const BANE_COLD: u8 = 7;
pub const BANE_ELECTRIC: u8 = 8;
pub const BANE_ACID: u8 = 9;
pub const BANE_PIERCING: u8 = 10;
pub const BANE_SLASHING: u8 = 11;
pub const BANE_BLUDGEONING: u8 = 12;
pub const AURA_OTHER: u8 = 13;
/// Impenetrability and Brittlemail: an armor's armor value raised or lowered.
pub const ARMOR_UP: u8 = 14;
pub const ARMOR_DOWN: u8 = 15;

/// What an item spell with `description` changes, by the words every rank of it uses; `None` for
/// a spell on no weapon, caster or armor.
#[must_use]
pub fn aura_of(description: &str) -> Option<u8> {
    let d = description.to_lowercase();
    if d.contains("resistance to picking") || d.starts_with("dispels") {
        return Some(AURA_OTHER);
    }
    if d.contains("armor's armor value") || d.starts_with("boosts a piece of armor") {
        return Some(if d.starts_with("worsens") {
            ARMOR_DOWN
        } else {
            ARMOR_UP
        });
    }
    if d.contains("shield or piece of armor's resistance to") {
        let banes = [
            ("fire", BANE_FIRE),
            ("cold", BANE_COLD),
            ("electric", BANE_ELECTRIC),
            ("acid", BANE_ACID),
            ("piercing", BANE_PIERCING),
            ("slashing", BANE_SLASHING),
            ("bludgeoning", BANE_BLUDGEONING),
        ];
        return banes.iter().find(|(w, _)| d.contains(w)).map(|&(_, k)| k);
    }
    let auras = [
        ("weapon's damage value", AURA_DAMAGE),
        ("bow's damage modifier", AURA_DAMAGE),
        ("elemental damage bonus", AURA_ELEMENTAL),
        ("attack skill modifier", AURA_ATTACK),
        ("melee defense skill modifier of a weapon", AURA_DEFENSE),
        ("weapon's speed", AURA_SPEED),
        ("mana conversion bonus", AURA_MANA),
    ];
    auras.iter().find(|(w, _)| d.contains(w)).map(|&(_, k)| k)
}

/// The script number `portal.dat` files have no row for.
const SCRIPT_MISSING: u32 = 30;
/// The sounds that sit lower in `portal.dat` files.
const FIRST_MOVED_SOUND: u32 = 0x8B;
const LAST_MOVED_SOUND: u32 = 0x9A;
/// How far lower they sit.
const SOUND_SHIFT: u32 = 0x15;

/// The number files of `era` give the later script `script`; `None` when they have no such row.
#[must_use]
pub const fn script_in_files(era: ContainerEra, script: u32) -> Option<u32> {
    match era {
        ContainerEra::Modern => Some(script),
        ContainerEra::Classic => {
            if script < SCRIPT_MISSING {
                Some(script)
            } else if script == SCRIPT_MISSING {
                None
            } else {
                Some(script - 1)
            }
        }
    }
}

/// The later number of the script that files of `era` number `script`.
#[must_use]
pub const fn script_from_files(era: ContainerEra, script: u32) -> u32 {
    match era {
        ContainerEra::Classic if script >= SCRIPT_MISSING => script + 1,
        _ => script,
    }
}

/// The number files of `era` give the later sound `sound`.
#[must_use]
pub const fn sound_in_files(era: ContainerEra, sound: u32) -> u32 {
    match era {
        ContainerEra::Classic if FIRST_MOVED_SOUND <= sound && sound <= LAST_MOVED_SOUND => {
            sound - SOUND_SHIFT
        }
        _ => sound,
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn an_item_spell_names_what_it_changes() {
        let of = aura_of;
        assert_eq!(
            of("Increases a weapon's damage value by 2 points."),
            Some(AURA_DAMAGE)
        );
        assert_eq!(
            of("Decreases a weapon's damage value by 2 points."),
            Some(AURA_DAMAGE)
        );
        assert_eq!(
            of("Increases the elemental damage bonus of an elemental magic caster by 1%."),
            Some(AURA_ELEMENTAL)
        );
        assert_eq!(
            of("Increases a weapon's Attack Skill modifier by 2 percentage points."),
            Some(AURA_ATTACK)
        );
        assert_eq!(
            of("Decreases the Melee Defense skill modifier of a weapon or magic caster by 3%."),
            Some(AURA_DEFENSE)
        );
        assert_eq!(
            of("Worsens a weapon's speed by 10 points."),
            Some(AURA_SPEED)
        );
        assert_eq!(
            of("Increases a magic casting implement's mana conversion bonus by 5%."),
            Some(AURA_MANA)
        );
        assert_eq!(
            of("Increases a shield or piece of armor's resistance to Fire damage by 10%."),
            Some(BANE_FIRE)
        );
        assert_eq!(
            of("Decreases a shield or piece of armor's resistance to electric damage by 10%."),
            Some(BANE_ELECTRIC)
        );
        assert_eq!(
            of("Increases a shield or piece of armor's resistance to bludgeoning damage by 10%."),
            Some(BANE_BLUDGEONING)
        );
        assert_eq!(
            of("Increases a lock's resistance to picking by 10 points."),
            Some(AURA_OTHER)
        );
        assert_eq!(
            of("Improves a shield or piece of armor's armor value by 20 points."),
            Some(ARMOR_UP)
        );
        assert_eq!(
            of("Worsens a shield or piece of armor's armor value by 20 points."),
            Some(ARMOR_DOWN)
        );
        assert_eq!(
            of("Dispels 1-3 positive Item Magic enchantments of level 7 or lower from the target."),
            Some(AURA_OTHER)
        );
        // An armor spell on the body is no aura's.
        assert_eq!(
            of("Reduces damage the target takes from Bludgeoning by 10%."),
            None
        );
    }

    use super::*;

    #[test]
    fn later_files_keep_every_number() {
        for n in [0, 30, 31, 0x73, 0x8F, 0xCC] {
            assert_eq!(script_in_files(ContainerEra::Modern, n), Some(n));
            assert_eq!(script_from_files(ContainerEra::Modern, n), n);
            assert_eq!(sound_in_files(ContainerEra::Modern, n), n);
        }
    }

    #[test]
    fn older_files_have_no_script_30_and_number_the_later_ones_one_lower() {
        let classic = ContainerEra::Classic;
        assert_eq!(script_in_files(classic, 29), Some(29));
        assert_eq!(script_in_files(classic, 30), None);
        assert_eq!(script_in_files(classic, 31), Some(30));
        assert_eq!(script_in_files(classic, 0x73), Some(0x72));
        for later in [0, 29, 31, 0x73, 0x8D] {
            let files = script_in_files(classic, later).expect("a row");
            assert_eq!(script_from_files(classic, files), later);
        }
    }

    #[test]
    fn older_files_number_the_stat_to_trigger_sounds_0x15_lower() {
        let classic = ContainerEra::Classic;
        assert_eq!(sound_in_files(classic, 0x8A), 0x8A);
        assert_eq!(sound_in_files(classic, 0x8B), 0x76);
        assert_eq!(sound_in_files(classic, 0x8F), 0x7A);
        assert_eq!(sound_in_files(classic, 0x97), 0x82);
        assert_eq!(sound_in_files(classic, 0x9A), 0x85);
        assert_eq!(sound_in_files(classic, 0x9B), 0x9B);
    }
}
