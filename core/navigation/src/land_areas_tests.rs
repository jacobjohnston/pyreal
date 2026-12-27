//! Behaviour: plugins.nav.a-journey-never-walks-up-cliffs-onto-closed-land
use super::*;
use pyreal_physics::globals::LAND_HEIGHT_TABLE_LEN;
use pyreal_physics::land::VERTEX_COUNT;
use pyreal_primitives::{CellId, Frame, Quat, Vec3};

/// Landblocks on a side of the made-up world.
const SIDE: u8 = 4;

/// The height index of the made-up world's vertex at global vertex `x, y`: a plateau 17 cells a
/// side closed by cliffs, a mound 3 cells a side and a ledge of one on the low land, and the low land.
fn height_at(x: u32, y: u32) -> u8 {
    let within = |lo: u32, hi: u32| (lo..=hi).contains(&x) && (lo..=hi).contains(&y);
    if within(6, 23) {
        100
    } else if ((26..=29).contains(&x) && (2..=5).contains(&y))
        || ((26..=27).contains(&x) && (12..=13).contains(&y))
    {
        60
    } else {
        0
    }
}

/// A height table two metres a step: a cell 24 metres across rising 120 or 200 is a cliff.
fn table() -> [f32; LAND_HEIGHT_TABLE_LEN] {
    #[allow(clippy::cast_precision_loss)]
    std::array::from_fn(|i| i as f32 * 2.0)
}

fn block(id: LandblockId) -> Option<Arc<LandblockCollision>> {
    if id.x() >= SIDE || id.y() >= SIDE {
        return None;
    }
    let (bx, by) = (u32::from(id.x()) * 8, u32::from(id.y()) * 8);
    let mut height = Box::new([0_u8; VERTEX_COUNT]);
    for i in 0..9 {
        for j in 0..9 {
            #[allow(clippy::cast_possible_truncation)]
            {
                height[i * 9 + j] = height_at(bx + i as u32, by + j as u32);
            }
        }
    }
    LandblockCollision::build(id, height, Box::new([0; VERTEX_COUNT]), false, 8, &table())
        .ok()
        .map(Arc::new)
}

/// A place at global metres `x, y`.
fn at(x: f32, y: f32) -> Position {
    let (bx, by) = (
        pyreal_primitives::num::floor_to_i32(x / BLOCK_LENGTH),
        pyreal_primitives::num::floor_to_i32(y / BLOCK_LENGTH),
    );
    #[allow(clippy::cast_sign_loss, clippy::cast_precision_loss)]
    Position::new(
        CellId(((bx as u32) << 24) | ((by as u32) << 16) | 0x0001),
        Frame::new(
            Vec3::new(
                x - bx as f32 * BLOCK_LENGTH,
                y - by as f32 * BLOCK_LENGTH,
                0.0,
            ),
            Quat::IDENTITY,
        ),
    )
}

fn areas() -> LandAreas {
    LandAreas::build(&mut block, true)
}

#[test]
fn a_plateau_closed_by_cliffs_is_an_area_apart_from_the_land_round_it() {
    let a = areas();
    let top = a.area_at(&at(14.0 * 24.0, 14.0 * 24.0)).expect("the top");
    let below = a.area_at(&at(2.0 * 24.0, 2.0 * 24.0)).expect("the land");
    assert_ne!(top, below);
    assert_eq!(a.count(), 3, "the top, the mound and the land");
    // Across the world, round the plateau: one area.
    assert_eq!(a.area_at(&at(90.0 * 0.5, 740.0)), Some(below));
    assert_eq!(a.area_at(&at(740.0, 90.0 * 0.5)), Some(below));
    // The top is 17 cells a side less the cliffs' edge: every flat triangle of it.
    assert_eq!(a.size(top), Some(2 * 17 * 17));
}

#[test]
fn a_pocket_and_a_cliff_take_the_nearest_area() {
    let a = areas();
    let below = a.area_at(&at(2.0 * 24.0, 2.0 * 24.0)).expect("the land");
    let top = a.area_at(&at(14.0 * 24.0, 14.0 * 24.0)).expect("the top");
    // On the ledge: a pocket, so the land round it.
    assert_eq!(a.area_at(&at(26.5 * 24.0, 12.5 * 24.0)), Some(below));
    // On the cliff, nearer the top's edge than the foot: the top; nearer the foot, the land.
    let cliff = 5.5 * 24.0;
    assert_eq!(a.area_at(&at(cliff + 10.0, 14.0 * 24.0)), Some(top));
    assert_eq!(a.area_at(&at(cliff - 10.0, 14.0 * 24.0)), Some(below));
}

#[test]
fn a_small_plateau_is_an_area_of_its_own_with_the_land_below_its_side() {
    let a = areas();
    let below = a.area_at(&at(2.0 * 24.0, 2.0 * 24.0)).expect("the land");
    let on = at(27.5 * 24.0, 3.5 * 24.0);
    let mound = a.area_at(&on).expect("the mound");
    assert_ne!(mound, below);
    assert_eq!(a.size(mound), Some(2 * 3 * 3));
    assert_eq!(a.off_small(&on), Some((mound, below)));
    // Neither the land nor the wide plateau is small.
    assert_eq!(a.off_small(&at(2.0 * 24.0, 2.0 * 24.0)), None);
    assert_eq!(a.off_small(&at(14.0 * 24.0, 14.0 * 24.0)), None);
}

#[test]
fn the_areas_built_a_few_landblocks_at_a_time_are_the_areas_built_at_once() {
    let mut build = LandAreaBuild::new(true);
    let mut steps = 0;
    let sliced = loop {
        steps += 1;
        if let Some(done) = build.advance(&mut block, 1000) {
            break done;
        }
    };
    assert!(steps > 60, "{steps}");
    assert_eq!(sliced, areas());
}

#[test]
fn no_land_is_no_area() {
    let a = LandAreas::build(&mut |_| None, true);
    assert_eq!(a.count(), 0);
    assert_eq!(a.area_at(&at(100.0, 100.0)), None);
}
