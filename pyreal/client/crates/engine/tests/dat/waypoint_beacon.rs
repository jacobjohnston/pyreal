//! The waypoint's beacon stands on the land's height, on the water's surface, and nowhere in a
//! dungeon's block.

use pyreal_dat::DbType;
use pyreal_engine::waypoint_beacon::ground;
use pyreal_engine::world::ground_height;
use pyreal_world_data::landblock::load_region;

#[test]
fn the_beacon_stands_on_the_land_and_on_the_water_and_not_in_a_dungeon() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = load_region(&store).expect("the region");
    // Holtburg's hill, dry: the ground itself.
    for (x, y) in [(96.0, 40.0), (100.5, 52.1), (180.0, 20.0)] {
        let land = ground_height(&store, &region, 0xA9B4, x, y).expect("the ground");
        let foot = ground(&store, &region, 0xA9B4, x, y).expect("a beacon");
        assert!((foot - land).abs() < 0.05, "{foot} on {land} at {x}, {y}");
    }
    // On the river north of the town: the water lies at the land's own height, over its drawn bed.
    for (x, y) in [(20.0, 60.0), (90.0, 100.0), (170.0, 150.0)] {
        let water = ground_height(&store, &region, 0xA9B5, x, y).expect("the ground");
        let foot = ground(&store, &region, 0xA9B5, x, y).expect("a beacon");
        assert!((foot - water).abs() < 0.05, "{foot} on {water} at {x}, {y}");
    }
    // A dungeon's block, and off the map's last block.
    assert!(store
        .read_typed(DbType::LandBlock, super::landblock_did(0x01D9))
        .is_ok());
    assert_eq!(ground(&store, &region, 0x01D9, 90.0, 90.0), None);
    assert_eq!(ground(&store, &region, 0xFFFF, 90.0, 90.0), None);
}
