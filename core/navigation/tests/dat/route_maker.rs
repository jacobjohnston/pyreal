//! RynthAi's dungeon route maker on a retail dungeon (`DunRouteTests.TinyHiveRealDats`): in the
//! Tiny Hive 0x0289 the route to the exit stops at the edge of the Surface Portal and ends with a
//! step that uses it, and the route to the far end is long and keeps out of that portal. Each is
//! asked of the travel as the client asks it, with the patrol's lap saved as a route and a saved
//! route described beside them.

use pyreal_navigation::dungeon::portals::nearest_approach;
use pyreal_navigation::dungeon::route_maker::info_outcome;
use pyreal_navigation::dungeon::{
    dungeon_map, try_build_dun_patrol, DunTarget, InfoPoint, NavToAnswer, PatrolAsk, PatrolOutcome,
    PatrolPortal, RouteAnswer, RouteAsk, RouteExtras, StepKind,
};
use pyreal_navigation::NavSource;

use crate::common::*;

const LB: u16 = 0x0289;
const START: u32 = 0x0289_02A5;
const NOOK: u32 = 0x0289_02BA;

/// The retail dungeon cells alone, with no placed objects, as RynthAi's test reads them.
fn cells_source() -> impl NavSource {
    let store = store();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region decodes");
    let land = std::sync::Arc::new(
        pyreal_world_data::land_source::DatLandSource::new(store, &region).expect("height table"),
    );
    pyreal_navigation::LandNavSource::new(land, |_: pyreal_primitives::DataId| None)
}

/// The Surface Portal (weenie 11218, 0x7028905D) in the nook, in the landblock's space.
fn surface() -> PatrolPortal {
    let mut p = PatrolPortal::new(0x7028_905D, "Surface Portal", 110.0, -3.779_27, -23.995);
    p.cell = NOOK;
    p
}

fn answer(o: &PatrolOutcome) -> &RouteAnswer {
    o.route.as_deref().unwrap_or_else(|| {
        panic!(
            "no answer: {:?}; {}",
            o.result.as_ref().err(),
            o.log.join(" | ")
        )
    })
}

#[test]
fn tiny_hive_routes_to_the_exit_and_the_far_end() {
    let src = cells_source();
    let map = dungeon_map(&src, LB).expect("the dungeon's map");
    assert!(
        map.graph.len() > 400,
        "Tiny Hive loaded ({} cells)",
        map.graph.len()
    );
    let s = &map.graph[&START];
    let p = surface();
    let ask = |route: RouteAsk| {
        let mut a = PatrolAsk::new(START, s.x, s.y, f64::from(s.z));
        a.portals = vec![surface()];
        a.route = Some(route);
        a
    };
    let to = |target: DunTarget| {
        let o = try_build_dun_patrol(
            &ask(RouteAsk::To {
                target,
                extras: RouteExtras::default(),
            }),
            Some(&map),
            None,
        );
        match answer(&o) {
            RouteAnswer::Route(Ok(b)) => b.clone(),
            other => panic!("not laid: {other:?}"),
        }
    };

    let exit = to(DunTarget::Exit);
    assert_eq!(
        exit.portal.as_ref().map(|p| p.name.as_str()),
        Some("Surface Portal")
    );
    let step = exit.portal_step.as_ref().expect("a portal step at the end");
    let last = exit.points[exit.points.len() - 1];
    assert_eq!((step.at.0, step.at.1), (last.x, last.y));
    let d = ((last.x - p.x).powi(2) + (last.y - p.y).powi(2)).sqrt();
    assert!(
        d >= p.radius - 0.05 && d < p.radius + 1.0,
        "the walk stops at its edge ({d:.2} m)"
    );
    println!(
        "exit: {} points, {:.1} m, {} cells, {} doorway(s)",
        exit.points.len() + 1,
        exit.meters,
        exit.path_cells,
        exit.doorways
    );

    let far = to(DunTarget::Far);
    assert!(
        far.meters > 100.0 && far.path_cells > 10,
        "the far end is a long way ({:.0} m, {} cells)",
        far.meters,
        far.path_cells
    );
    let near = nearest_approach(&far.points, false, &p);
    assert!(
        near >= p.radius - 0.05,
        "and keeps out of the Surface Portal on its level ({near:.1} m)"
    );
    println!(
        "far: cell {:08X}, {} points, {:.0} m",
        far.goal_cell,
        far.points.len(),
        far.meters
    );

    // The patrol's lap, as dunpatrol-save saves it, and what it leaves out. At 1.0 m from walls:
    // since the floor map (2026-12-14) a lap point is a doorway's where the floor round it is
    // tighter than 1.2 m, and the lap pulled 2.5 m from walls (the default now) keeps clear of
    // every such spot in the Tiny Hive, so it has none (213 lap points at 1.0 m, 292 before).
    let mut save = ask(RouteAsk::PatrolSave);
    save.options.wall_clearance = 1.0;
    let o = try_build_dun_patrol(&save, Some(&map), None);
    let RouteAnswer::PatrolSave {
        cells,
        reachable,
        covered,
    } = answer(&o)
    else {
        panic!("not the lap's answer");
    };
    let b = o.result.as_ref().expect("the patrol");
    assert!(
        !b.lap.is_empty() && b.lap.iter().any(|q| q.doorway),
        "a lap with doorway points"
    );
    assert_eq!(*cells, map.graph.len());
    assert!(
        reachable <= cells && covered <= reachable && *covered > 0,
        "{covered} of {reachable} of {cells}"
    );
    println!(
        "lap: {} points, {covered} of {reachable} reachable cells of {cells}",
        b.lap.len()
    );

    // The exit route described as info reads the saved file: this dungeon's.
    let (ox, oy) = (f64::from(LB >> 8) * 192.0, f64::from(LB & 0xFF) * 192.0);
    let mut points: Vec<InfoPoint> = exit
        .points
        .iter()
        .map(|q| InfoPoint {
            kind: StepKind::Point,
            x: ox + q.x,
            y: oy + q.y,
            z: q.z,
        })
        .collect();
    points.push(InfoPoint {
        kind: StepKind::Portal,
        x: ox + step.at.0,
        y: oy + step.at.1,
        z: step.at.2,
    });
    let o = info_outcome(&ask(RouteAsk::PatrolSave), &points, false, &src);
    let RouteAnswer::Info(info) = answer(&o) else {
        panic!("not info");
    };
    assert_eq!(
        info.landblock,
        Some(LB),
        "the Tiny Hive's, though its cells lie in 0288's square"
    );
    assert_eq!(info.dungeon, Some(true));
    assert_eq!(info.for_this_dungeon, "yes", "{:?}", info.notes);
    assert_eq!(info.start_cell, START);
    assert_eq!(info.steps["portal"], 1);

    // dunnav-to the nook's cell, any floor: the walk there.
    let o = try_build_dun_patrol(
        &ask(RouteAsk::NavTo {
            goal_cell: NOOK,
            dest: (0.0, 0.0, 0.0),
            by_cell: true,
        }),
        Some(&map),
        None,
    );
    let RouteAnswer::NavTo(NavToAnswer::Laid {
        route, start, goal, ..
    }) = answer(&o)
    else {
        panic!("no walk: {:?}", answer(&o));
    };
    assert_eq!((*start, *goal), (START, NOOK));
    assert!(route.points.len() > 2, "{} points", route.points.len());
}
