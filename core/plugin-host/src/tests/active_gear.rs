//! RynthAi's Active Gear (its `ActiveGearTests`): what `/ra gear` says of the worn items, and
//! Check Items asking about them one at a time.

use super::*;
use pyreal_client_contract::UiRequest;
use pyreal_client_model::qualities::Qualities;
use pyreal_client_model::Weenie;
use pyreal_protocol::archive::PackedHash;
use pyreal_protocol::types::appraisal::AppraisalProfile;
use pyreal_protocol::types::qualities::{PropertyTables, StatMod};
use pyreal_rules::enchant::{Enchantment, EnchantmentRegistry};

const ME: ObjectId = ObjectId(0x5000_0001);
const RING: ObjectId = ObjectId(0x8000_0010);
const COAT: ObjectId = ObjectId(0x8000_0011);
const AMULET: ObjectId = ObjectId(0x8000_0012);
/// Worn with no spells, and carried in the pack.
const SHIRT: ObjectId = ObjectId(0x8000_0013);
const SPARE: ObjectId = ObjectId(0x8000_0014);
const STRENGTH: u16 = 2576;
const IMPEN: u32 = 1483;

/// An appraisal with these spells, and mana of so much out of 2,000 burning 0.5 a second.
fn read(spells: &[u32], mana: Option<i32>) -> AppraisalProfile {
    let hash = |entries| PackedHash {
        table_size: 1,
        entries,
    };
    AppraisalProfile {
        success_flag: 1,
        spell_book: Some(spells.to_vec()),
        tables: PropertyTables {
            ints: mana.map(|m| hash(vec![(107, m), (108, 2000)])),
            floats: mana.map(|_| PackedHash {
                table_size: 1,
                entries: vec![(5, -0.5)],
            }),
            ..PropertyTables::default()
        },
        ..AppraisalProfile::default()
    }
}

/// A ring whose spell is on the player, a coat out of mana, an amulet not identified and a plain
/// shirt worn, and a ring in the pack.
fn dressed() -> Harness {
    let mut h = Harness::new(Vec::new());
    h.world.player = Some(ME);
    h.world.appraisal.kept.wall = 1000;
    for (id, name, slot) in [
        (RING, "Ring of Testing", 0x0004_0000),
        (COAT, "Testing Coat", 0x0000_1E00),
        (AMULET, "Amulet", 0x0000_8000),
        (SHIRT, "Shirt", 0x0000_0002),
        (SPARE, "Spare Ring", 0),
    ] {
        let mut w = Weenie::new(id);
        w.pwd.name = name.into();
        w.pwd.wielder_id = (slot != 0).then_some(ME);
        w.pwd.location = (slot != 0).then_some(slot);
        w.valid = true;
        h.world.tables.weenies.insert(id, w);
    }
    let mut me = Weenie::new(ME);
    me.valid = true;
    me.qualities = Some(Qualities {
        enchantments: EnchantmentRegistry {
            add_list: vec![Enchantment {
                id: STRENGTH.into(),
                spell_category: 1,
                power_level: 1,
                start_time: 0.0,
                duration: -1.0,
                caster: RING,
                degrade_modifier: 0.0,
                degrade_limit: 0.0,
                last_time_degraded: 0.0,
                smod: StatMod::default(),
                spell_set_id: None,
            }],
            ..EnchantmentRegistry::default()
        },
        ..Qualities::default()
    });
    h.world.tables.weenies.insert(ME, me);
    let a = &mut h.world.appraisal;
    a.set(RING, read(&[STRENGTH.into()], Some(370)));
    a.set(COAT, read(&[IMPEN], Some(0)));
    a.set(SHIRT, read(&[], None));
    h.login();
    h
}

/// What `/ra <args>` says in the chat.
fn said(h: &mut Harness, args: &str) -> Vec<String> {
    h.printed.clear();
    h.frame_with(0.05, &[], &[typed("ra", args)]);
    h.frame();
    h.printed_text()
}

/// The items asked about over `n` frames of half a second.
fn asked(h: &mut Harness, n: u32) -> Vec<Option<ObjectId>> {
    let mut all = Vec::new();
    for _ in 0..n {
        h.frame_with(0.5, &[], &[]);
        let ids = h.requests.iter().filter_map(|(r, _)| match r {
            UiRequest::Appraise(id) => Some(*id),
            _ => None,
        });
        let ids: Vec<_> = ids.collect();
        assert!(ids.len() <= 1, "one at a time: {ids:?}");
        all.push(ids.first().copied());
    }
    all
}

#[test]
fn ra_gear_says_the_summary_and_a_line_for_each_item_and_opens_the_window() {
    let mut h = dressed();
    let summary = "Active gear: 1 of 3 items active, 1 unknown, off: Chest (out of mana), \
                   lowest: Left Ring 12 min";
    assert_eq!(said(&mut h, "gear"), [summary]);
    assert_eq!(h.host.take_gear_window(), Some(true));
    assert_eq!(h.host.take_gear_window(), None);
    assert_eq!(
        said(&mut h, "gear list"),
        [
            summary,
            "Chest, Testing Coat: No (out of mana), mana 0 / 2,000, 0 min left, 0/1 spells on",
            "Neck, Amulet: ? (not identified yet)",
            "Left Ring, Ring of Testing: Yes, mana 370 / 2,000, 12 min left, 1/1 spells on",
        ]
    );
    assert_eq!(h.host.take_gear_window(), None, "a list opens nothing");
    assert_eq!(
        said(&mut h, "gear hide"),
        ["[Plugins] Active Gear window closed."]
    );
    assert_eq!(h.host.take_gear_window(), Some(false));
    let why = said(&mut h, "gear polish").join(" ");
    assert!(
        why.contains("unknown option 'polish'") && why.contains("/ra gear"),
        "{why}"
    );
}

#[test]
fn check_items_asks_about_one_item_at_a_time_and_the_unidentified_first() {
    let mut h = dressed();
    h.host.show_gear(true);
    h.frame_with(1.0, &[], &[]);
    let seen = |h: &Harness| h.host.automation().and_then(|n| n.gear_view().cloned());
    assert_eq!(seen(&h).expect("the view").checking, None);

    h.printed.clear();
    h.host.check_gear();
    let first = asked(&mut h, 1);
    assert_eq!(first, [Some(AMULET)]);
    assert_eq!(seen(&h).expect("the view").checking, Some((1, 3)));
    // The gap is a second and a half, whatever is answered sooner.
    assert_eq!(asked(&mut h, 3), [None, None, Some(COAT)]);
    // Taken off, the ring is not asked about.
    let ring = h.world.tables.weenies.get_mut(RING).expect("the ring");
    ring.pwd.wielder_id = None;
    ring.pwd.location = None;
    assert_eq!(asked(&mut h, 6), [None; 6]);
    assert_eq!(seen(&h).expect("the view").checking, None);
    assert!(h.printed.is_empty(), "the window's button says nothing");

    assert_eq!(
        said(&mut h, "gear check"),
        ["Active gear: identifying 2 worn items, one every 1.5 s."]
    );
}

#[test]
fn the_gear_is_read_while_the_window_shows_and_time_runs_from_the_last_mana_told() {
    let mut h = dressed();
    h.frame_with(3.0, &[], &[]);
    let left = |h: &Harness| {
        let v = h.host.automation().and_then(|n| n.gear_view())?;
        let ring = v.rows.iter().find(|r| r.id == RING.0)?;
        ring.verdict.seconds_left
    };
    assert_eq!(left(&h), None, "the window is closed");
    h.host.show_gear(true);
    h.world.appraisal.kept.wall += 100;
    h.frame_with(3.0, &[], &[]);
    assert_eq!(left(&h), Some(640.0), "370 at 0.5 a second, 100 seconds on");
    // The server tells its mana now, with no appraisal.
    h.world.appraisal.counted_down(RING, 107, 300);
    h.frame_with(3.0, &[], &[]);
    assert_eq!(left(&h), Some(600.0));
    h.host.show_gear(false);
    h.frame();
    assert_eq!(left(&h), None);
}
