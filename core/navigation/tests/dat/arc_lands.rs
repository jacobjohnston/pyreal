//! Arc spells through real rooms, each checked against what became of the same shot in the server's
//! own launch and flight.

use std::collections::HashMap;
use std::sync::Arc;

use pyreal_client_runtime::flight::{ARC_SPELL_RADIUS, ARC_SPELL_SPEED};
use pyreal_client_runtime::sight::{ArcShot, Sight};
use pyreal_navigation::NavConfig;
use pyreal_primitives::{CellId, DataId, Frame, ObjectId, Position, Quat, Vec3};
use pyreal_world_data::env_cells::static_geometry;
use pyreal_world_data::setup::SetupPartStats;

use crate::common::*;

/// The caster's cell and feet, the target's, the target's setup and scale, and whether the
/// server's Flame Arc VII hit it. The straight line is clear in each.
#[allow(clippy::type_complexity)]
#[rustfmt::skip]
const SHOTS: &[(u32, [f32; 3], u32, [f32; 3], u32, f32, bool)] = &[
    (0xDD340103, [155.494, 85.7207, 139.73099], 0xDD340100, [153.708, 96.829, 134.815], 0x0200049A, 1.5, false),
    (0xDD340100, [157.41, 96.576, 134.805], 0xDD340103, [155.494, 85.7207, 139.81468], 0x0200049A, 1.5, false),
    (0xDD340103, [154.70142, 86.79738, 140.12901], 0xDD340100, [157.41, 96.576, 134.815], 0x0200049A, 1.5, false),
    (0xDD340100, [158.72415, 100.10955, 134.805], 0xDD340100, [153.708, 96.829, 134.815], 0x0200049A, 1.5, true),
    (0x998D0100, [157.336, 46.9468, 104.805], 0x998D0103, [156.065, 34.76913, 110.13659], 0x02000004, 1.2, false),
    (0x998D0103, [156.065, 33.4358, 110.12913], 0x998D0100, [157.336, 46.9468, 104.8126], 0x02000004, 1.2, false),
    (0x998D0100, [157.38684, 45.782394, 104.805], 0x998D0100, [154.808, 50.6586, 104.8126], 0x02000004, 1.2, true),
    (0x998D0103, [156.065, 33.4358, 110.12913], 0x998D0100, [154.813, 44.1326, 104.8126], 0x02000004, 1.2, true),
    (0x3C400100, [121.25077, 56.436996, 74.805], 0x3C400103, [105.227, 59.8735, 80.13414], 0x02000A0B, 1.0, false),
    (0x3C400103, [105.227, 59.8735, 80.12914], 0x3C400100, [121.123, 57.0656, 74.81], 0x02000A0B, 1.0, false),
    (0x3C400100, [121.123, 57.0656, 74.805], 0x3C400100, [122.182, 63.109, 74.81], 0x02000A0B, 1.0, true),
    (0x02C3014A, [79.36609, -41.854713, -29.995], 0x02C30148, [80.0, -20.0, -30.018002], 0x020004D6, 1.8, false),
    (0x02C30145, [70.0, -60.0, -29.995], 0x02C3012E, [30.0, -60.0, -30.018002], 0x020004D6, 1.8, false),
    (0x02C3011E, [127.044716, -80.83232, -41.995], 0x02C3011A, [115.555, -72.9579, -42.018], 0x020004D6, 1.8, true),
    (0x02C30148, [80.0, -20.0, -29.995], 0x02C30146, [80.0, 0.0, -30.018002], 0x020004D6, 1.8, true),
];

fn place(cell: u32, [x, y, z]: [f32; 3]) -> Position {
    Position::new(CellId(cell), Frame::new(Vec3::new(x, y, z), Quat::IDENTITY))
}

#[test]
fn an_arc_lands_where_the_servers_own_flight_lands_it() {
    let store = store();
    let mut blocks: HashMap<u16, Dungeon> = HashMap::new();
    let shot = ArcShot {
        speed: ARC_SPELL_SPEED,
        room: 0.0,
        radius: ARC_SPELL_RADIUS,
    };
    let (me, target) = (ObjectId(0x5000_0002), ObjectId(0x7000_0000));
    for (k, &(from, a, to, b, setup, scale, lands)) in SHOTS.iter().enumerate() {
        let block = u16::try_from(from >> 16).expect("a landblock");
        let d = blocks
            .entry(block)
            .or_insert_with(|| load(&[block], true, NavConfig::default()));
        let mover = d.world.create(me, Arc::clone(&d.player), true);
        let body = static_geometry(&store, DataId(setup), &mut SetupPartStats::default());
        let h = d
            .world
            .create(target, Arc::new(body.expect("a setup")), true);
        d.world.get_mut(h).expect("the target").scale = scale;
        let told =
            Sight::new(&mut d.world, mover).arc_lands(&place(from, a), &place(to, b), target, shot);
        d.world.destroy(h);
        d.world.destroy(mover);
        assert_eq!(told, Some(lands), "shot {k}");
    }
}
