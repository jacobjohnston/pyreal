//! Behaviour: plugins.nav.a-journey-never-walks-up-cliffs-onto-closed-land
//! The land's areas over the retail dats: the Crystalline Crag's top apart from the land round
//! it, the common walks in one area, and a journey up onto the Crag by a portal.

use std::sync::{Arc, OnceLock};

use pyreal_navigation::{
    plan_journey, EdgeSource, JourneyConfig, LandAreas, Leg, PortalEdge, Realm,
};
use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
use pyreal_world_data::land_source::DatLandSource;

use crate::common::{store_of, Era};

/// An era's land areas, worked out once per test binary.
fn areas(era: Era) -> Arc<LandAreas> {
    type Once = OnceLock<Arc<LandAreas>>;
    static EOR: Once = OnceLock::new();
    static FEB: Once = OnceLock::new();
    static LAUNCH: Once = OnceLock::new();
    let cell = match era {
        Era::EndOfRetail => &EOR,
        Era::Feb2005 => &FEB,
        Era::Launch1999 => &LAUNCH,
    };
    Arc::clone(cell.get_or_init(|| {
        let store = store_of(era);
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = DatLandSource::new(Arc::clone(&store), &region).expect("height table");
        let clock = std::time::Instant::now();
        let areas = LandAreas::build(&mut |id| land.landblock_unkept(id), true);
        eprintln!(
            "{}: {} areas in {:.0} ms",
            era.name(),
            areas.count(),
            clock.elapsed().as_secs_f64() * 1000.0
        );
        Arc::new(areas)
    }))
}

fn at(cell: u32, x: f32, y: f32) -> Position {
    Position::new(
        CellId(cell),
        Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
    )
}

/// The outdoor position at map coordinates `ns`, `ew` (south and west negative).
fn map(ns: f32, ew: f32) -> Position {
    let gx = (ew + 101.95) * 240.0;
    let gy = (ns + 101.95) * 240.0;
    let (bx, by) = ((gx / 192.0).floor(), (gy / 192.0).floor());
    let (lx, ly) = (gx - bx * 192.0, gy - by * 192.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cell = ((bx as u32) << 24)
        | ((by as u32) << 16)
        | ((lx / 24.0).floor() as u32 * 8 + (ly / 24.0).floor() as u32 + 1);
    Position::new(
        CellId(cell),
        Frame::new(Vec3::new(lx, ly, 0.0), Quat::IDENTITY),
    )
}

/// The Crystalline Portal on the Crag's top.
fn crystalline_portal() -> Position {
    at(0x326A_0032, 164.486, 35.906)
}

/// Where the Resonant Portal stands, at the Crag's foot: 14.6S 62.2W.
fn resonant_portal() -> Position {
    map(-14.6, -62.2)
}

#[test]
fn the_crystalline_crags_top_is_an_area_apart_from_the_land_round_it() {
    let a = areas(Era::EndOfRetail);
    let top = a.area_at(&crystalline_portal()).expect("the top");
    let foot = a.area_at(&resonant_portal()).expect("the foot");
    eprintln!(
        "top {top} ({:?} triangles), foot {foot} ({:?} triangles)",
        a.size(top),
        a.size(foot)
    );
    assert_ne!(top, foot);
    // Round the Crag, a couple of landblocks off each way: not the top.
    for (ns, ew) in [
        (-14.6, -64.0),
        (-14.6, -60.0),
        (-12.6, -62.0),
        (-16.6, -62.0),
    ] {
        let round = a.area_at(&map(ns, ew));
        eprintln!("{ns} {ew}: {round:?}");
        assert_ne!(round, Some(top), "{ns} {ew}");
    }
}

#[test]
fn the_common_walks_round_holtburg_and_to_far_claw_stay_in_one_area() {
    for era in Era::ALL {
        let a = areas(era);
        let holtburg = a.area_at(&at(0xA9B4_0019, 84.0, 7.1)).expect("Holtburg");
        for (name, p) in [
            ("Glenden Wood", at(0xA0A4_0025, 96.3, 119.8)),
            ("Lytelthorpe", at(0xC080_0007, 11.7, 155.6)),
            ("Rithwic", at(0xC98C_0028, 113.7, 190.3)),
            ("Holtburg's lifestone", at(0xA9B4_0021, 96.0, 96.0)),
        ] {
            assert_eq!(a.area_at(&p), Some(holtburg), "{}: {name}", era.name());
        }
        // Arwic, and the waypoint just south of Far Claw Villas.
        let arwic = a.area_at(&map(33.6, 56.2)).expect("Arwic");
        assert_eq!(
            a.area_at(&map(51.8, 59.8)),
            Some(arwic),
            "{}: Far Claw",
            era.name()
        );
        assert_eq!(arwic, holtburg, "{}: one mainland", era.name());
    }
}

/// The land's realm by its areas; an interior cell is its landblock's dungeon.
fn realm(a: &LandAreas, p: &Position) -> Option<Realm> {
    if p.cell.0 & 0xFFFF < 0x0100 {
        return Some(a.area_at(p).map_or(Realm::Outdoors, Realm::Land));
    }
    u16::try_from(p.cell.0 >> 16).ok().map(Realm::Dungeon)
}

/// Where Aun Mareura the Collector stands, 30 m above the Gate Keeper at the cliffs' foot.
#[test]
fn the_small_plateau_of_timaru_is_an_area_apart_from_its_foot() {
    for era in [Era::EndOfRetail, Era::Feb2005] {
        let a = areas(era);
        let collector = at(0x1DB6_0033, 154.257, 66.701);
        let top = a.area_at(&collector).expect("the top");
        let foot = a.area_at(&at(0x1DB6_001E, 76.621, 134.649));
        assert_ne!(Some(top), foot, "{}", era.name());
        // Where the Gate Keeper sends.
        assert_eq!(a.area_at(&at(0x1DB6_0025, 98.5, 98.1)), Some(top));
        assert_eq!(a.off_small(&collector).map(|(_, round)| round), foot);
    }
}

#[test]
fn a_journey_onto_the_crag_takes_the_portal_up_and_without_it_finds_none() {
    let a = areas(Era::EndOfRetail);
    let realm = |p: &Position| realm(&a, p);
    let up = PortalEdge {
        source: EdgeSource::Published,
        wcid: None,
        name: String::from("Resonant Portal"),
        from: resonant_portal(),
        to: Some(at(0x326A_0032, 150.0, 30.0)),
        verified: 0,
        uses: 0,
        failures: 0,
        levels: (Some(50), None),
        retired: None,
        requires: Vec::new(),
        traits: Vec::new(),
    };
    let config = JourneyConfig::default();
    // From a couple of landblocks off the Crag's foot.
    let start = map(-14.6, -63.0);
    let j = plan_journey(&start, &crystalline_portal(), &[&up], &[], &realm, &config)
        .expect("by the Resonant Portal");
    assert!(
        matches!(
            j.legs.as_slice(),
            [Leg::Walk { .. }, Leg::Portal { edge }, Leg::Walk { .. }] if edge.name == "Resonant Portal"
        ),
        "{:?}",
        j.legs
    );
    assert!(plan_journey(&start, &crystalline_portal(), &[], &[], &realm, &config).is_none());
}
