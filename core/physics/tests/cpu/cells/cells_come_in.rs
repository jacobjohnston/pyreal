//! A body that reaches a landblock not loaded when it was registered is registered in it once the
//! landblock is loaded, and is solid there; a server's static object is left as it is.
//! Fixture: two flat landblocks, the southern of which loads later.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use pyreal_physics::geom::Sphere;
use pyreal_physics::globals::LAND_HEIGHT_TABLE_LEN;
use pyreal_physics::source::{BuildingGeometry, EnvCellGeometry};
use pyreal_physics::{
    LandSource, LandblockCollision, PhysHandle, PhysicsWorld, SetupGeometry, StaticLandSource,
};
use pyreal_primitives::{CellId, Frame, LandblockId, ObjectId, Position, Quat, Vec3};

const HOME: LandblockId = LandblockId(0xA9B4);
const SOUTH: LandblockId = LandblockId(0xA9B3);

/// Two flat blocks, [`SOUTH`] loaded only once `south` says so.
struct Land {
    inner: StaticLandSource,
    south: AtomicBool,
}

impl LandSource for Land {
    fn landblock(&self, id: LandblockId) -> Option<Arc<LandblockCollision>> {
        self.inner.landblock(id)
    }
    fn landblock_resident(&self, id: LandblockId) -> bool {
        id == HOME || (id == SOUTH && self.south.load(Ordering::Relaxed))
    }
    fn height_table(&self) -> &[f32; LAND_HEIGHT_TABLE_LEN] {
        self.inner.height_table()
    }
    fn env_cell(&self, cell: CellId) -> Option<Arc<EnvCellGeometry>> {
        self.inner.env_cell(cell)
    }
    fn building_cells(&self, cell: CellId) -> Vec<CellId> {
        self.inner.building_cells(cell)
    }
    fn building(&self, cell: CellId) -> Option<Arc<BuildingGeometry>> {
        self.inner.building(cell)
    }
}

/// A ball of 1 m half a metre north of the edge between the blocks.
fn ball(w: &mut PhysicsWorld, id: u32, fixed: bool) -> PhysHandle {
    let sphere = Sphere::new(Vec3::ZERO, 1.0);
    let geometry = Arc::new(SetupGeometry {
        spheres: vec![sphere],
        sorting_sphere: sphere,
        radius: 1.0,
        height: 1.0,
        ..SetupGeometry::default()
    });
    let h = w.create(ObjectId(id), geometry, !fixed);
    let cell = HOME.cell(1);
    w.enter_cell(h, cell);
    let o = w.get_mut(h).expect("live");
    o.position = Position::new(cell, Frame::new(Vec3::new(12.0, 0.5, 21.0), Quat::IDENTITY));
    w.calc_cross_cells(h, false);
    h
}

fn in_the_south(w: &PhysicsWorld, h: PhysHandle) -> bool {
    w.get(h)
        .expect("live")
        .shadow_objects
        .iter()
        .any(|s| s.cell_id.landblock() == SOUTH && s.cell_present)
}

#[test]
fn a_body_reaching_into_a_landblock_loaded_later_is_registered_there() {
    let mut inner = StaticLandSource::linear();
    inner.add_flat_block(HOME, 10);
    inner.add_flat_block(SOUTH, 10);
    let land = Arc::new(Land {
        inner,
        south: AtomicBool::new(false),
    });
    let mut w = PhysicsWorld::new(Arc::clone(&land) as Arc<dyn LandSource>);
    let moving = ball(&mut w, 7, false);
    let fixed = ball(&mut w, 8, true);
    assert!(!in_the_south(&w, moving) && !in_the_south(&w, fixed));
    assert_eq!(w.register_in_cells_come_in(), 0, "nothing has loaded");

    land.south.store(true, Ordering::Relaxed);
    assert_eq!(w.register_in_cells_come_in(), 1);
    assert!(in_the_south(&w, moving));
    assert!(
        !in_the_south(&w, fixed),
        "a server's static object is left as it is"
    );
    assert_eq!(w.register_in_cells_come_in(), 0, "once is enough");
}
