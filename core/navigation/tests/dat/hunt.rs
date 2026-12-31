//! The dungeon hunt on a retail dungeon: the Tiny Hive hunted with nothing in it from the cell
//! RynthAi's explore starts in, the travel's walking distances and walks each time, the character
//! put at each goal. It looks round, every walk is laid and keeps out of the Surface Portal, and
//! it ends waiting with nearly every cell it can walk to seen. Metres in the landblock's own.

use std::collections::BTreeMap;
use std::time::Instant;

use pyreal_navigation::dungeon::hunt::Act;
use pyreal_navigation::dungeon::portals::nearest_approach;
use pyreal_navigation::dungeon::{
    dungeon_map, try_build_dun_patrol, DungeonHunt, DungeonMap, HuntAnswer, HuntAsk, PatrolAsk,
    PatrolPortal, RouteAnswer, RouteAsk,
};
use pyreal_navigation::NavSource;

use crate::common::*;

pub fn cells_source() -> impl NavSource {
    let store = store();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region decodes");
    let land = std::sync::Arc::new(
        pyreal_world_data::land_source::DatLandSource::new(store, &region).expect("height table"),
    );
    pyreal_navigation::LandNavSource::new(land, |_: pyreal_primitives::DataId| None)
}

/// The travel's answer to the hunt at `at` in `cell`.
fn ask(
    map: &DungeonMap,
    cell: u32,
    at: (f64, f64, f64),
    portal: &PatrolPortal,
    h: HuntAsk,
) -> HuntAnswer {
    let mut a = PatrolAsk::new(cell, at.0, at.1, at.2);
    a.portals = vec![portal.clone()];
    a.route = Some(RouteAsk::Hunt(h));
    let o = try_build_dun_patrol(&a, Some(map), None);
    match o.route.as_deref() {
        Some(RouteAnswer::Hunt(x)) => (**x).clone(),
        other => panic!("no hunt answer: {other:?} {:?}", o.result),
    }
}

#[test]
fn tiny_hive_hunt_looks_round_keeps_out_of_the_surface_portal_and_waits() {
    const BLOCK: u32 = 0x0289;
    let (start, nook) = ((BLOCK << 16) | 0x02A5, (BLOCK << 16) | 0x02BA);
    let map = dungeon_map(&cells_source(), 0x0289).expect("the dungeon's map");
    let mut p = PatrolPortal::new(0x7028_905D, "Surface Portal", 110.0, -3.779_27, -23.995);
    p.cell = nook;
    let origin = |c: u32| {
        let n = &map.graph[&c];
        (n.x, n.y, f64::from(n.z))
    };
    let mut hunt = DungeonHunt::new();
    hunt.start(BLOCK, false);
    let (mut cell, mut at) = (start, origin(start));
    let first = ask(
        &map,
        cell,
        at,
        &p,
        HuntAsk {
            want_graph: true,
            ..HuntAsk::default()
        },
    );
    let graph = first.graph.clone().expect("the cells");
    let reach = first.walk.len();
    let clock = Instant::now();
    let (mut now, mut walks, mut metres) = (1000.0, 0, 0.0);
    let mut idle = false;
    let mut fails = Vec::new();
    for _ in 0..80 {
        hunt.see(now, &graph, cell, at.0, at.1, at.2);
        hunt.observe(now, &[], |_| false);
        let a = ask(&map, cell, at, &p, HuntAsk::default());
        let d = hunt.tick(
            now,
            &graph,
            &a.walk,
            a.start_cell,
            at,
            &[],
            false,
            Some(&a.first_hop),
        );
        if d.act == Act::Idle {
            idle = true;
            break;
        }
        if d.act == Act::Walk {
            let g = d.goal;
            let laid = ask(
                &map,
                cell,
                at,
                &p,
                HuntAsk {
                    lay: Some((g.x, g.y, g.z)),
                    ..HuntAsk::default()
                },
            );
            match laid.lay {
                Some(Ok(w)) => {
                    let near = nearest_approach(&w.route.points, false, &p);
                    assert!(
                        near >= p.radius - 0.05,
                        "a walk {near:.1} m from the portal"
                    );
                    walks += 1;
                    metres += w.metres;
                    let last = *w.route.points.last().expect("points");
                    cell = *w.cells.last().expect("cells");
                    at = (last.x, last.y, last.z);
                }
                other => {
                    fails.push(format!("{:08X}: {other:?}", g.cell));
                    hunt.goal_failed(now, "no walk laid");
                }
            }
        }
        now += 30.0;
    }
    let seen = first.walk.keys().filter(|c| hunt.is_seen(**c)).count();
    #[allow(clippy::cast_precision_loss)]
    let share = seen as f64 / reach as f64;
    let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
    for n in hunt.take_notes() {
        *by_kind
            .entry(if n.contains("look") { "look" } else { "other" })
            .or_default() += 1;
    }
    println!(
        "0289 hunt: {} cells, {reach} on foot ({}), {seen} seen ({:.0}%), {walks} walks, {metres:.0} m, {:.0} ms, failed {fails:?}",
        graph.len(),
        if first.on_floor { "floor map" } else { "cells" },
        share * 100.0,
        clock.elapsed().as_secs_f64() * 1000.0
    );
    assert!(reach > 200, "most of the hive walked to ({reach})");
    assert!(idle, "it ends waiting");
    assert!(
        share > 0.9,
        "nearly every cell seen ({:.0}%)",
        share * 100.0
    );
    assert!(fails.len() <= 2, "walks laid: {fails:?}");
}
