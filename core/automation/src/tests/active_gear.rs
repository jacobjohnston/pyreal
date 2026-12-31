//! RynthAi's `GearActivationTests`: whether a worn item's magic is on, why not, and how long its
//! mana lasts.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::active_gear::{
    seconds_left, slot_name, slot_order, summary, time_text, GearActive, GearFacts, GearRow, AMMO,
    ON_ITEM,
};

const STRENGTH: u32 = 2576;
const ENDURANCE: u32 = 2577;
const IMPEN: u32 = 1483;
const LEFT_RING: u32 = 0x0004_0000;
const NECK: u32 = 0x0000_8000;
const COAT: u32 = 0x0000_1E00;

#[allow(clippy::unnecessary_wraps)]
fn on(spells: &[u32]) -> Option<Arc<BTreeSet<u32>>> {
    Some(Arc::new(spells.iter().copied().collect()))
}

/// A ring identified a minute ago and worn for an hour, with none of `spells` seen on.
fn ring(spells: &[u32]) -> GearFacts {
    GearFacts {
        name: "Ring".into(),
        slot: LEFT_RING,
        identified: true,
        raw_spells: spells.to_vec(),
        mana: Some(1800),
        max_mana: Some(2000),
        mana_rate: Some(-0.5),
        read_age: Some(60.0),
        worn_for: Some(3600.0),
        on_player: on(&[]),
        ..GearFacts::default()
    }
}

#[test]
fn a_spell_on_the_player_with_no_end_time_is_active() {
    let f = GearFacts {
        on_player: on(&[STRENGTH, ENDURANCE]),
        ..ring(&[STRENGTH, ENDURANCE])
    };
    let v = f.judge();
    assert_eq!((v.active, v.reason.as_str()), (GearActive::Yes, ""));
    assert_eq!(v.spells_on(), 2);

    let v = GearFacts {
        on_player: on(&[STRENGTH]),
        ..f.clone()
    }
    .judge();
    assert_eq!(v.active, GearActive::Yes);
    assert_eq!(v.reason, "1 of 2 spells seen");
    assert_eq!(v.spells, [(STRENGTH, true), (ENDURANCE, false)]);

    // A mana read of 0 from before a stone refilled it doesn't beat a spell seen now.
    let v = GearFacts {
        mana: Some(0),
        ..f.clone()
    }
    .judge();
    assert_eq!(v.active, GearActive::Yes);
    assert!(v.reason.contains("older"), "{}", v.reason);

    let v = GearFacts {
        on_player: None,
        ..f
    }
    .judge();
    assert_eq!(v.active, GearActive::Unknown);
}

#[test]
fn a_spell_marked_on_the_item_itself_is_active() {
    let v = GearFacts {
        slot: COAT,
        ..ring(&[IMPEN, IMPEN | ON_ITEM])
    }
    .judge();
    assert_eq!(v.active, GearActive::Yes);
    assert_eq!(v.spells, [(IMPEN, true)]);

    // An enchantment someone else cast on it is not one of its spells.
    let v = GearFacts {
        mana: Some(0),
        ..ring(&[IMPEN, 1616 | ON_ITEM])
    }
    .judge();
    assert_eq!(v.active, GearActive::No);
    assert_eq!(v.spells, [(IMPEN, false)]);
}

#[test]
fn no_mana_and_no_spell_seen_is_out_of_mana() {
    let v = GearFacts {
        mana: Some(0),
        ..ring(&[STRENGTH])
    }
    .judge();
    assert_eq!(
        (v.active, v.reason.as_str()),
        (GearActive::No, "out of mana")
    );
    assert_eq!((v.mana_percent, v.seconds_left), (Some(0), Some(0.0)));
}

#[test]
fn too_little_arcane_lore_or_activation_skill_is_off_with_the_numbers() {
    let needs = |lore, worn_for| GearFacts {
        lore_needed: 300,
        lore,
        worn_for,
        ..ring(&[STRENGTH])
    };
    let v = needs(Some(250), Some(3600.0)).judge();
    assert_eq!(v.active, GearActive::No);
    assert_eq!(v.reason, "needs Arcane Lore 300, you have 250");
    let v = needs(Some(320), Some(3600.0)).judge();
    assert_eq!(v.reason, "none of its spells is on you or on it");
    assert_eq!(needs(None, None).judge().active, GearActive::Unknown);

    let v = GearFacts {
        skill_name: "Heavy Weapons".into(),
        skill_needed: 375,
        skill: Some(300),
        ..ring(&[STRENGTH])
    }
    .judge();
    assert_eq!(v.active, GearActive::No);
    assert_eq!(v.reason, "needs Heavy Weapons 375, you have 300");
}

#[test]
fn an_appraisal_from_while_worn_with_no_spell_seen_is_off() {
    let v = ring(&[STRENGTH]).judge();
    assert_eq!((v.active, v.spells_on()), (GearActive::No, 0));
}

#[test]
fn what_cannot_be_told_is_unknown() {
    let v = GearFacts {
        name: "Amulet".into(),
        slot: NECK,
        on_player: on(&[]),
        ..GearFacts::default()
    }
    .judge();
    assert_eq!(v.active, GearActive::Unknown);
    assert_eq!(v.reason, "not identified yet");
    assert_eq!((v.seconds_left, v.mana_percent), (None, None));

    // Identified in the pack an hour ago and worn for ten minutes.
    let v = GearFacts {
        read_age: Some(3600.0),
        worn_for: Some(600.0),
        ..ring(&[IMPEN])
    }
    .judge();
    assert_eq!(v.active, GearActive::Unknown);
    assert!(v.reason.contains("Check Items"), "{}", v.reason);

    let v = GearFacts {
        read_age: None,
        ..ring(&[STRENGTH])
    }
    .judge();
    assert_eq!(v.active, GearActive::Unknown);
    let v = GearFacts {
        on_player: None,
        ..ring(&[STRENGTH])
    }
    .judge();
    assert_eq!(v.reason, "your enchantments can't be read yet");
    assert_eq!(ring(&[]).judge().reason, "no spells read");
}

#[test]
fn a_spell_seen_only_in_an_appraisal_that_has_since_run_dry_is_unknown() {
    let old = |f: GearFacts| GearFacts {
        mana: Some(100),
        mana_rate: Some(-0.1),
        read_age: Some(5000.0),
        ..f
    };
    let v = old(ring(&[IMPEN, IMPEN | ON_ITEM])).judge();
    assert_eq!(v.active, GearActive::Unknown);
    assert!(v.reason.contains("run out"), "{}", v.reason);
    let v = old(GearFacts {
        on_player: on(&[STRENGTH]),
        ..ring(&[STRENGTH])
    })
    .judge();
    assert_eq!(v.active, GearActive::Yes);
}

#[test]
fn time_left_is_the_mana_over_its_rate_less_the_reads_age() {
    for (mana, rate, age, left) in [
        (Some(1800), Some(-0.5), Some(0.0), Some(3600.0)),
        (Some(1800), Some(-0.5), Some(600.0), Some(3000.0)),
        (Some(1800), Some(0.5), None, Some(3600.0)),
        (Some(100), Some(-0.5), Some(1000.0), Some(0.0)),
        (Some(1800), Some(0.0), Some(0.0), None),
        (Some(1800), None, Some(0.0), None),
        (None, Some(-0.5), Some(0.0), None),
        (Some(1800), Some(f64::NAN), Some(0.0), None),
    ] {
        assert_eq!(seconds_left(mana, rate, age), left, "{mana:?} {rate:?}");
    }
    let f = GearFacts {
        on_player: on(&[STRENGTH]),
        ..ring(&[STRENGTH])
    };
    let v = f.judge();
    assert_eq!((v.seconds_left, v.mana_percent), (Some(3540.0), Some(90)));
    // Mana the server told after the appraisal is as old as that telling.
    let v = GearFacts {
        mana_age: Some(0.0),
        ..f
    }
    .judge();
    assert_eq!(v.seconds_left, Some(3600.0));
}

#[test]
fn times_read_in_minutes_hours_and_days() {
    for (s, text) in [
        (None, "-"),
        (Some(0.0), "0 min"),
        (Some(30.0), "<1 min"),
        (Some(779.0), "12 min"),
        (Some(10_800.0), "3 h"),
        (Some(11_100.0), "3 h 5 min"),
        (Some(187_200.0), "2 d 4 h"),
        (Some(259_200.0), "3 d"),
    ] {
        assert_eq!(time_text(s), text);
    }
}

#[test]
fn the_slots_the_listing_and_the_summary() {
    assert_eq!(slot_name(LEFT_RING), "Left Ring");
    assert_eq!(slot_name(COAT), "Chest");
    assert_eq!(slot_name(0), "Worn");
    assert!(slot_order(COAT) < slot_order(LEFT_RING));

    let unread = GearFacts::default();
    assert!(unread.listed());
    let plain = GearFacts {
        identified: true,
        ..GearFacts::default()
    };
    assert!(!plain.listed());
    assert!(ring(&[STRENGTH]).listed());
    let arrows = GearFacts {
        slot: AMMO,
        ..GearFacts::default()
    };
    assert!(!arrows.listed());

    let said = |items: &[&GearFacts]| {
        let judged: Vec<_> = items.iter().map(|f| (*f, f.judge())).collect();
        summary(judged.iter().map(|(f, v)| (*f, v)))
    };
    let short = GearFacts {
        on_player: on(&[STRENGTH]),
        mana: Some(360),
        read_age: Some(0.0),
        ..ring(&[STRENGTH])
    };
    let neck = GearFacts {
        slot: NECK,
        on_player: on(&[STRENGTH]),
        ..ring(&[STRENGTH])
    };
    assert_eq!(
        said(&[&short, &neck]),
        "2 of 2 items active, lowest: Left Ring 12 min"
    );
    let dry = GearFacts {
        slot: COAT,
        mana: Some(0),
        ..ring(&[ENDURANCE])
    };
    let amulet = GearFacts {
        slot: NECK,
        ..GearFacts::default()
    };
    assert_eq!(
        said(&[&short, &neck, &dry, &amulet]),
        "2 of 4 items active, 1 unknown, off: Chest (out of mana), lowest: Left Ring 12 min"
    );
    assert_eq!(said(&[]), "No worn items with spells.");
    let no_rate = GearFacts {
        on_player: on(&[STRENGTH]),
        mana_rate: None,
        mana: Some(100),
        ..ring(&[STRENGTH])
    };
    assert_eq!(
        said(&[&no_rate]),
        "1 of 1 item active, lowest: Left Ring 5% mana"
    );
}

#[test]
fn a_proc_is_not_looked_for_on_the_wearer() {
    const SURGE: u32 = 5753;
    const ON_STRIKE: u32 = 3020;
    let cloak = GearFacts {
        slot: 0x0800_0000,
        mana: None,
        max_mana: None,
        mana_rate: None,
        ..ring(&[SURGE])
    };
    let v = cloak.judge();
    assert_eq!(v.active, GearActive::Yes);
    assert_eq!(v.reason, "casts its spell when it triggers");
    assert_eq!(v.spells, [(SURGE, true)]);
    let v = GearFacts {
        slot: 0x1000_0000,
        proc_spell: SURGE,
        ..cloak.clone()
    }
    .judge();
    assert_eq!(v.active, GearActive::Yes);
    let v = GearFacts {
        lore_needed: 300,
        lore: Some(200),
        ..cloak
    }
    .judge();
    assert_eq!(v.active, GearActive::No);

    // A weapon's wield spell decides, and its cast on strike is not counted.
    let weapon = GearFacts {
        slot: 0x0010_0000,
        proc_spell: ON_STRIKE,
        on_player: on(&[STRENGTH]),
        ..ring(&[STRENGTH, ON_STRIKE])
    };
    let v = weapon.judge();
    assert_eq!((v.active, v.reason.as_str()), (GearActive::Yes, ""));
    assert_eq!(v.spells_on(), 2);
    let v = GearFacts {
        on_player: on(&[]),
        ..weapon
    }
    .judge();
    assert_eq!(v.active, GearActive::No);

    // A ring's lone spell is no proc, and a proc that is not in the book changes nothing.
    assert_eq!(ring(&[SURGE]).judge().active, GearActive::No);
    let v = GearFacts {
        proc_spell: SURGE,
        ..ring(&[STRENGTH])
    }
    .judge();
    assert_eq!(v.active, GearActive::No);
}

#[test]
fn a_row_reads_as_a_line_in_chat() {
    let row = |facts: GearFacts| GearRow {
        verdict: facts.judge(),
        facts,
        ..GearRow::default()
    };
    let r = row(GearFacts {
        on_player: on(&[STRENGTH]),
        mana: Some(370),
        read_age: Some(0.0),
        ..ring(&[STRENGTH])
    });
    assert_eq!(r.mana(), "370 / 2,000");
    assert_eq!(r.spells(), "1/1 on");
    assert_eq!(
        r.line(),
        "Left Ring, Ring: Yes, mana 370 / 2,000, 12 min left, 1/1 spells on"
    );
    let r = row(GearFacts {
        slot: NECK,
        ..GearFacts::default()
    });
    assert_eq!(
        (r.mana(), r.time_left(), r.spells()),
        ("?".into(), "?".into(), "?".into())
    );
    assert_eq!(r.line(), "Neck, (no name): ? (not identified yet)");
}
