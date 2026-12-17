//! A dungeon is no shortcut: from Glenden Wood (29.9N 26.4E) to 32.02N 22.92E, about 965 m on
//! foot, a journey once went down Glenden Wood Dungeon (`0x01E3`), through its North Glenden
//! Prison portal into the prison (`0x01E4`, level 80 and up) and out by the prison's Surface
//! portal, its walk inside priced as the straight line. The prison portal stands in the caves,
//! past the doors the dungeon's first three keys open.

use pyreal_navigation::{
    global_distance, plan_journey_or_drop, unmeasured, EdgeSource, Journey, JourneyConfig, Leg,
    PortalEdge, Requirement, WalkLength,
};
use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

use crate::common::*;

fn at(cell: u32, x: f32, y: f32, z: f32) -> Position {
    Position::new(CellId(cell), Frame::new(Vec3::new(x, y, z), Quat::IDENTITY))
}

fn edge(wcid: u32, name: &str, from: Position, to: Position, min: Option<i32>) -> PortalEdge {
    PortalEdge {
        source: EdgeSource::Published,
        wcid: Some(wcid),
        name: name.to_owned(),
        from,
        to: Some(to),
        verified: 0,
        uses: 0,
        failures: 0,
        levels: (min, None),
        retired: None,
        requires: Vec::new(),
        traits: Vec::new(),
    }
}

/// The portals of the two dungeons as the end-of-retail world publishes them.
fn glenden_portals() -> Vec<PortalEdge> {
    let prison = at(0x01E4_01FE, 42.0, -14.0, 6.005);
    vec![
        edge(
            1307,
            "Glenden Wood Dungeon",
            at(0xA0A4_001F, 75.6, 166.0, 68.0),
            at(0x01E3_033D, 161.0, -150.0, 0.0),
            None,
        ),
        edge(
            1308,
            "Surface",
            at(0x01E3_0332, 149.704, -162.547, 0.0),
            at(0xA0A4_001F, 76.1, 158.7, 67.2),
            None,
        ),
        edge(
            1311,
            "North Glenden Prison",
            at(0x01E3_0105, 82.411, -36.904, -29.583),
            prison,
            Some(80),
        ),
        edge(
            1312,
            "Surface",
            at(0x01E4_0206, 50.567, -6.543, 5.937),
            at(0x9FA7_001A, 89.7, 31.0, 65.1),
            None,
        ),
        edge(
            1311,
            "North Glenden Prison",
            at(0x9FA7_0012, 65.527, 43.103, 68.0),
            prison,
            Some(80),
        ),
    ]
}

/// Glenden Wood, at the dungeon's mouth.
fn glenden_wood() -> Position {
    at(0xA0A4_001F, 84.0, 156.0, 68.0)
}

/// 32.02N 22.92E.
fn goal() -> Position {
    at(0x9CA7_0004, 16.8, 88.8, 60.0)
}

fn plan(
    d: &Dungeon,
    portals: &[PortalEdge],
    length: WalkLength<'_>,
    config: &JourneyConfig,
) -> Journey {
    let portals: Vec<&PortalEdge> = portals.iter().collect();
    let realm = |p: &Position| d.nav.realm(p);
    plan_journey_or_drop(
        &glenden_wood(),
        &goal(),
        &portals,
        &[],
        &[],
        Vec::new,
        &realm,
        length,
        config,
    )
    .expect("a journey")
}

fn walked(j: &Journey) -> bool {
    j.legs.iter().all(|l| matches!(l, Leg::Walk { .. }))
}

#[test]
fn glenden_wood_to_the_west_is_walked_not_taken_through_the_north_glenden_prison() {
    let d = load(
        &[0x01E3, 0x01E4],
        false,
        pyreal_navigation::NavConfig::default(),
    );
    let portals = glenden_portals();
    let (down, prison) = (portals[0].to.expect("lands"), portals[2].from);
    let measured = d.nav.dungeon_walk(&down, &prison).expect("the cells join");
    let straight = global_distance(&down, &prison);
    assert!(
        measured > 1.5 * straight,
        "{measured} m against {straight} m"
    );
    let config = JourneyConfig::default();
    let by_cells = |a: &Position, b: &Position| d.nav.dungeon_walk(a, b);
    // The way through the cells, and where it is not known, the straight line far longer.
    for (name, length) in [
        ("measured", &by_cells as WalkLength<'_>),
        ("unmeasured", &unmeasured),
    ] {
        let j = plan(&d, &portals, length, &config);
        assert!(walked(&j), "{name}: {:?}", j.legs);
    }
    // As it was priced, the straight line through the dungeon: the prison.
    let old = JourneyConfig {
        dungeon_detour: config.detour,
        ..JourneyConfig::default()
    };
    let j = plan(&d, &portals, &unmeasured, &old);
    assert!(
        j.legs
            .iter()
            .any(|l| matches!(l, Leg::Portal { edge } if edge.name == "North Glenden Prison")),
        "premise: {:?}",
        j.legs
    );
    // A portal past a locked door is no shortcut even at those prices.
    let mut locked = portals;
    locked[2].requires.push(Requirement::PastLock);
    assert!(walked(&plan(&d, &locked, &unmeasured, &old)));
}
