//! The shipped lists read whole, and what they say about places the patrol tests know.

use super::*;

#[test]
fn every_row_of_each_list_reads() {
    for (world, file, rows) in [
        (
            HazardWorld::Launch,
            include_str!("../../data/hazards-launch.tsv"),
            421,
        ),
        (
            HazardWorld::Infiltration,
            include_str!("../../data/hazards-infiltration.tsv"),
            4041,
        ),
        (
            HazardWorld::Eor,
            include_str!("../../data/hazards-eor.tsv"),
            6164,
        ),
        (
            HazardWorld::Ac1999,
            include_str!("../../data/hazards-ac1999.tsv"),
            519,
        ),
    ] {
        let lines = file.lines().filter(|l| !l.starts_with('#')).count();
        assert_eq!(
            known_hazards(world).len(),
            lines,
            "{world:?}: every row reads"
        );
        assert_eq!(lines, rows, "{world:?}");
        assert!(known_hazards(world)
            .iter()
            .all(|h| h.cell & 0xFFFF >= 0x100));
    }
}

#[test]
fn a_world_speaking_the_1999_protocol_takes_ac1999s_list() {
    assert_eq!(HazardWorld::of(EraId::Launch, true), HazardWorld::Ac1999);
    assert_eq!(HazardWorld::of(EraId::Launch, false), HazardWorld::Launch);
    assert_eq!(
        HazardWorld::of(EraId::Infiltration, false),
        HazardWorld::Infiltration
    );
    assert_eq!(HazardWorld::of(EraId::Eor, false), HazardWorld::Eor);
}

#[test]
fn a_plate_under_a_trap_switch_is_named_for_its_trap() {
    let plates: Vec<_> = known_hazards(HazardWorld::Eor)
        .iter()
        .filter(|h| h.wcid == 2131)
        .collect();
    assert!(plates.len() > 100);
    assert!(plates
        .iter()
        .all(|h| h.kind == "spell" && h.name.to_lowercase().ends_with(" trap")));
}

#[test]
fn matron_hive_norths_acid_sheets_are_floors() {
    let cells = floor_cells(HazardWorld::Eor, &[], 0x6347);
    assert_eq!(cells.len(), 18);
    for low in [0x0139, 0x0153, 0x01BB, 0x0227] {
        assert!(cells.contains(&(0x6347_0000 | low)), "{low:04X}");
    }
    assert!(known_hazards(HazardWorld::Eor)
        .iter()
        .filter(|h| h.cell >> 16 == 0x6347 && h.covers_cell())
        .all(|h| h.kind == "acid" && h.name == "Acid"));
}

#[test]
fn a_spell_trap_is_a_circle_and_lava_a_floor() {
    let trap = spots(HazardWorld::Eor, &[], 0x0024)
        .into_iter()
        .find(|s| s.cell == 0x0024_010E)
        .expect("the Dispel All Trap");
    assert_eq!(trap.name, "Dispel All Trap");
    assert!((trap.radius - (1.12 + SPOT_CLEARANCE)).abs() < 1e-9);
    assert!(!floor_cells(HazardWorld::Eor, &[], 0x0024).contains(&0x0024_010E));
    let lava = known_hazards(HazardWorld::Eor)
        .iter()
        .find(|h| h.name == "\"Mag-Ma!\"")
        .expect("a lava sheet");
    assert!(lava.covers_cell() && lava.kind == "fire");
    assert!(floor_cells(
        HazardWorld::Eor,
        &[],
        u16::try_from(lava.cell >> 16).unwrap()
    )
    .contains(&lava.cell));
}

#[test]
fn a_hot_spots_own_hurt_line_tells_its_kind() {
    assert_eq!(
        hurt_kind("You suffer 12 damage from the liquid magma!"),
        Some("fire")
    );
    assert_eq!(
        hurt_kind("You suffer 1,204 damage from acid!"),
        Some("acid")
    );
    assert_eq!(
        hurt_kind(
            "You feel a tug at your foot and see a thin strand of Grievver silk catch the light \
             near the floor."
        ),
        Some("stamina")
    );
    assert_eq!(hurt_kind("You suffer  damage from acid!"), None);
    assert_eq!(
        hurt_kind("The Drudge Skulker bites you for 12 points of damage!"),
        None
    );
}

/// A spot learned once is kept and read back; one the server's list or an earlier one already
/// reaches is not learned again, nor one outdoors.
#[test]
fn a_learned_spot_is_kept_once_and_read_back() {
    let spot = |cell, x, radius| KnownHazard {
        cell,
        x,
        y: -40.0,
        z: 0.0,
        radius,
        kind: "fire".into(),
        wcid: 0,
        name: "hurt by fire".into(),
    };
    let mut learned = LearnedHazards::default();
    assert!(learned.learn(HazardWorld::Eor, spot(0x0007_0105, 10.0, HURT_REACH)));
    assert!(!learned.learn(HazardWorld::Eor, spot(0x0007_0105, 11.0, HURT_REACH)));
    assert!(learned.learn(HazardWorld::Eor, spot(0x0007_0105, 14.0, HURT_REACH)));
    assert!(!learned.learn(HazardWorld::Eor, spot(0x0007_0005, 10.0, HURT_REACH)));
    let trap = known_hazards(HazardWorld::Eor)
        .iter()
        .find(|h| h.name == "Dispel All Trap")
        .unwrap();
    let mut on_trap = spot(trap.cell, trap.x, HURT_REACH);
    on_trap.y = trap.y;
    assert!(!learned.learn(HazardWorld::Eor, on_trap));
    assert!(learned.learn(HazardWorld::Eor, spot(0x0007_0106, 10.0, FLOOR_REACH)));
    assert_eq!(learned.version(), 3);

    let back = LearnedHazards::read(&learned.text());
    assert_eq!(back.rows(), learned.rows());
    assert!(floor_cells(HazardWorld::Eor, back.rows(), 0x0007).contains(&0x0007_0106));
    let circles = spots(HazardWorld::Eor, back.rows(), 0x0007);
    assert_eq!(
        circles.iter().filter(|c| c.name == "hurt by fire").count(),
        2
    );
}
