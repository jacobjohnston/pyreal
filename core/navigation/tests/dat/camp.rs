//! Camp in a retail dungeon: in the Tiny Hive a mark and a room's sightings become spots whose
//! stand points are on clear floor, and the travel lays a walk to each that ends there.

use pyreal_navigation::dungeon::camp::StandMemo;
use pyreal_navigation::dungeon::{
    dungeon_map, try_build_dun_patrol, CampAnswer, CampAsk, CampPoint, CampSpotData, CampSpotKind,
    PatrolAsk, RouteAnswer, RouteAsk,
};

use crate::hunt::cells_source;

#[test]
fn tiny_hive_spots_stand_on_clear_floor_and_a_walk_ends_at_each() {
    const BLOCK: u32 = 0x0289;
    let start = (BLOCK << 16) | 0x02A5;
    let map = dungeon_map(&cells_source(), 0x0289).expect("the dungeon's map");
    let origin = |c: u32| {
        let n = &map.graph[&c];
        (n.x, n.y, f64::from(n.z))
    };
    let world = |c: u32| {
        let (x, y, z) = origin(c);
        CampPoint::from_local(c, x, y, z)
    };
    // Four cells well apart: one marked, the others where monsters appeared again and again.
    let mut far = vec![start];
    for &c in map.graph.keys() {
        if far.len() < 5 && far.iter().all(|f| world(*f).distance(world(c)) > 35.0) {
            far.push(c);
        }
    }
    assert!(far.len() > 2, "{far:?}");
    let mut data = CampSpotData::default();
    assert!(data.mark(world(far[1]), far[1], "The nook"));
    for c in &far[2..] {
        for _ in 0..6 {
            data.add_sighting(world(*c), *c);
        }
    }
    let ask = |camp| {
        let at = origin(start);
        let mut a = PatrolAsk::new(start, at.0, at.1, at.2);
        a.route = Some(RouteAsk::Camp(Box::new(camp)));
        match try_build_dun_patrol(&a, Some(&map), None).route.as_deref() {
            Some(RouteAnswer::Camp(x)) => (**x).clone(),
            other => panic!("no camp answer: {other:?}"),
        }
    };
    let built = ask(CampAsk::Spots {
        data: Box::new(data),
        stands: StandMemo::default(),
    });
    let CampAnswer::Spots {
        spots, map: true, ..
    } = built
    else {
        panic!("{built:?}");
    };
    assert_eq!(spots.len(), far.len() - 1);
    assert_eq!(spots[0].kind, CampSpotKind::Marked);
    let mut walked = 0;
    for s in &spots {
        println!("{}: {}", s.label(), s.note);
        assert!(s.stand.distance(s.centre) <= 12.0, "{s:?}");
        let laid = ask(CampAsk::Walk {
            to: s.stand,
            doors: Vec::new(),
            locked: false,
        });
        match laid {
            CampAnswer::Walk(Ok(w)) => {
                let end = w.route.points.last().expect("a point");
                let end = CampPoint::from_local(start, end.x, end.y, end.z);
                assert!(end.flat_distance(s.stand) < 1.5, "{end:?} {s:?}");
                println!("  {} points, {:.0} m", w.route.points.len(), w.metres);
                walked += 1;
            }
            CampAnswer::Walk(Err(e)) => println!("  no walk: {}", e.why),
            other => panic!("{other:?}"),
        }
    }
    assert!(walked >= 2, "walks to {walked} of {}", spots.len());
}
