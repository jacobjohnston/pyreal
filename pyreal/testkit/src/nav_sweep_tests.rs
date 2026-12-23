use super::*;

#[test]
fn a_journeys_dice_are_its_seed_and_number_alone() {
    let throw = |seed, index| {
        let mut d = Dice::of(seed, index);
        (0..4).map(|_| d.below(1000)).collect::<Vec<_>>()
    };
    assert_eq!(throw(7, 42), throw(7, 42));
    assert_ne!(throw(7, 42), throw(7, 43));
    assert_ne!(throw(7, 42), throw(8, 42));
}

#[test]
fn a_journeys_scenario_reads_back() {
    let place = |name: &str, cell| Place {
        kind: "town".into(),
        name: name.into(),
        at: Position::new(
            CellId(cell),
            Frame::new(Vec3::new(84.0, 7.1, 94.0), Quat::IDENTITY),
        ),
    };
    let trip = Trip {
        index: 12,
        who: WHO[0],
        from: place("Holtburg", 0xA9B4_0019),
        to: place("Qalaba'r \"south\"", 0x9722_003A),
        lifestone: None,
        portal: None,
    };
    let text = trip.scenario(7, "war-mage", 20.0, None);
    let p: crate::rynth_sim::party::Party = toml::from_str(&text).expect("reads");
    assert_eq!(p.players[0].at, "0xA9B40019 84.000 7.100 94.000");
    for a in p.players[0].steps.iter().flat_map(|s| &s.act) {
        crate::rynth_sim::party::script::Act::parse(a).expect("an act");
    }
}

#[test]
fn a_places_map_coordinates_lead_back_to_its_land_cell() {
    let p = Position::new(
        CellId(0xA9B4_0019),
        Frame::new(Vec3::new(84.0, 7.1, 94.0), Quat::IDENTITY),
    );
    let (ns, ew) = map_spot(&p);
    let back = map_position(ns, ew).expect("on the map");
    assert_eq!(back.cell, p.cell);
    assert!((back.frame.origin.x - 84.0).abs() < 0.01);
    assert!(back.frame.origin.z.abs() < 1e-6, "Navigate knows no height");
}
