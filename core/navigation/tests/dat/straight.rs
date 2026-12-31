//! The straight-walk test a hunt's walk is sent by, through real dungeon cells: a body sphere
//! swept at the knees and the head, and the floor looked for under the line
//! ([`Sight::walkable`]), checked against the body walked through the same world by its own
//! movement.

use std::sync::Arc;

use pyreal_client_runtime::sight::{Sight, Snag};
use pyreal_navigation::{Region, SegmentCheck};
use pyreal_primitives::{ObjectId, Position};

use crate::common::*;
use crate::sightlines::{dungeons_of, sight, walls};

/// What stops a body at `a` walking straight to `b`, as the hunt asks it.
pub fn straight(d: &mut Dungeon, a: &Position, b: &Position) -> Option<Result<(), Snag>> {
    let handle = d
        .world
        .create(ObjectId(0x5000_0004), Arc::clone(&d.player), true);
    let answer = Sight::new(&mut d.world, handle).straight(a, b);
    d.world.destroy(handle);
    answer
}

/// Whether the body, put down at `a`, walks straight to `b` by its own movement; `None` where it
/// cannot be put down there.
pub fn walked(d: &mut Dungeon, a: &Position, b: &Position) -> Option<bool> {
    let mut w = d.walker();
    w.place(a).then(|| w.walk(b).reached)
}

/// Dungeon 5B48's pit, six metres down with no way back up on foot: a straight run to a monster in
/// it goes off its ledge. A run along the floor beside it does not.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_run_off_a_pits_edge_is_told_from_one_beside_it() {
    use pyreal_primitives::{CellId, Frame, Quat, Vec3};
    let at = |cell: u32, x: f32, y: f32, z: f32| {
        Position::new(CellId(cell), Frame::new(Vec3::new(x, y, z), Quat::IDENTITY))
    };
    let (ledge, pit) = (
        at(0x5B48_01B3, 125.75, -85.0, -11.995),
        at(0x5B48_011B, 125.5, -80.4, -17.995),
    );
    let (a, b) = (
        at(0x5B48_01B1, 131.0, -68.5, -11.995),
        at(0x5B48_01B1, 129.0, -66.0, -11.995),
    );
    let mut d = dungeon_of(Era::EndOfRetail, 0x5B48);
    let handle = d
        .world
        .create(ObjectId(0x5000_0004), Arc::clone(&d.player), true);
    let sight = Sight::new(&mut d.world, handle);
    let off = sight.straight(&ledge, &pit);
    assert_eq!(sight.ledge(&ledge, &pit), Some(true), "{off:?}");
    // Short of the monster, at the height the run begins, as a fight asks it.
    let level = at(0x5B48_01B3, 125.5, -80.4, -11.995);
    let off = sight.straight(&ledge, &level);
    assert_eq!(sight.ledge(&ledge, &level), Some(true), "{off:?}");
    assert_eq!(sight.ledge(&a, &b), Some(false));
}

/// Straight lines from clear places of `region` to clear places 3 to 12 metres off on about
/// the same floor, two of eight directions from each, up to `n`, in a fixed order.
pub fn lines(region: &Region, n: usize) -> Vec<(Position, Position)> {
    let clear: Vec<u32> = region.places().filter(|&i| region.is_clear(i)).collect();
    let stride = (clear.len() / (n / 2).max(1)).max(1);
    let mut out = Vec::new();
    for (k, &a) in clear.iter().enumerate().step_by(stride) {
        let pa = region.place(a);
        let reach = 12 + i32::try_from(k % 37).unwrap_or(0);
        for (dx, dy) in [
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
            (0, -1),
            (1, -1),
        ]
        .into_iter()
        .skip(k % 8)
        .take(2)
        {
            let Some(b) = region
                .column(pa.ix + dx * reach, pa.iy + dy * reach)
                .find(|&j| region.is_clear(j) && (region.place(j).z - pa.z).abs() <= 1.0)
            else {
                continue;
            };
            out.push((region.position(a), region.position(b)));
        }
        if out.len() >= n {
            break;
        }
    }
    out
}

/// Of the lines of dungeon `block` in `era` the body can be put down at the start of: how many
/// the test lets go straight, of those how many the body does not walk, and of the lines clear at
/// the eye that the body does not walk, how many there are and how many the test refuses.
fn tally(era: Era, block: u16) -> (usize, usize, usize, usize) {
    let mut d = dungeon_of(era, block);
    let lines = lines(d.nav.region(d.first_cell()).expect("built"), 300);
    let (mut allowed, mut wrong, mut eye_wrong, mut caught) = (0, 0, 0, 0);
    for (a, b) in &lines {
        let Some(truth) = walked(&mut d, a, b) else {
            continue;
        };
        let judged = straight(&mut d, a, b).is_some_and(|r| r.is_ok());
        if judged {
            allowed += 1;
            wrong += usize::from(!truth);
        }
        if !truth && sight(&mut d, a, b) == Some(true) {
            eye_wrong += 1;
            caught += usize::from(!judged);
        }
    }
    (allowed, wrong, eye_wrong, caught)
}

#[test]
fn a_straight_walk_the_body_test_allows_is_one_the_body_walks_in_each_era() {
    for era in Era::ALL {
        for &block in dungeons_of(era) {
            let (allowed, wrong, ..) = tally(era, block);
            assert!(
                allowed >= 20,
                "{} {block:04X}: {allowed} lines let go straight",
                era.name()
            );
            assert!(
                wrong * 50 <= allowed,
                "{} {block:04X}: the body did not walk {wrong} of {allowed} lines let go straight",
                era.name()
            );
        }
    }
}

#[test]
fn a_line_clear_at_the_eye_the_body_cannot_walk_is_not_a_straight_walk_in_each_era() {
    for era in Era::ALL {
        let (mut eye_wrong, mut caught) = (0, 0);
        for &block in dungeons_of(era) {
            let (.., e, c) = tally(era, block);
            eye_wrong += e;
            caught += c;
        }
        assert!(
            eye_wrong >= 5,
            "{}: {eye_wrong} lines clear at the eye the body does not walk",
            era.name()
        );
        assert!(
            caught * 10 >= eye_wrong * 9,
            "{}: of {eye_wrong} lines clear at the eye the body does not walk, {caught} refused",
            era.name()
        );
    }
}

#[test]
fn a_line_through_a_wall_is_not_a_straight_walk_in_each_era() {
    for era in Era::ALL {
        for &block in dungeons_of(era) {
            let mut d = dungeon_of(era, block);
            let w: Vec<(Position, Position)> = {
                let region = d.nav.region(d.first_cell()).expect("built");
                walls(region, 20)
                    .into_iter()
                    .map(|(a, b)| (region.position(a), region.position(b)))
                    .collect()
            };
            for (a, b) in &w {
                assert!(
                    matches!(straight(&mut d, a, b), Some(Err(_))),
                    "{} {block:04X}: {a:?} to {b:?} through a wall",
                    era.name()
                );
            }
        }
    }
}

#[test]
#[ignore = "instrument: the lines the test and the body disagree on, with why"]
fn show_where_the_straight_walk_test_and_the_body_disagree() {
    for &block in dungeons_of(Era::EndOfRetail) {
        let mut d = dungeon_of(Era::EndOfRetail, block);
        let lines = lines(d.nav.region(d.first_cell()).expect("built"), 300);
        for (a, b) in &lines {
            let why = straight(&mut d, a, b);
            let Some(truth) = walked(&mut d, a, b) else {
                continue;
            };
            if why.is_some_and(|w| w.is_ok()) != truth {
                println!(
                    "{block:04X} {:08X} {:?} -> {:08X} {:?}: {why:?}, walked {truth}",
                    a.cell.0, a.frame.origin, b.cell.0, b.frame.origin
                );
            }
        }
    }
}
