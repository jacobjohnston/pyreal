//! Arc spells and missiles through real rooms and over land, each checked against what became of the same shot in the server's
//! own launch and flight.

use std::collections::HashMap;
use std::sync::Arc;

use pyreal_client_runtime::flight::{ARC_SPELL_RADIUS, ARC_SPELL_SPEED, MISSILE_RADIUS};
use pyreal_client_runtime::sight::{ArcShot, MissileShot, Sight};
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

/// The missile's speed and the share of the target's height it is aimed at, then as [`SHOTS`],
/// with whether the server's arrow hit it.
#[allow(clippy::type_complexity)]
#[rustfmt::skip]
const MISSILES: &[(f32, f32, u32, [f32; 3], u32, [f32; 3], u32, f32, bool)] = &[
    // Indoors: past corners, up a stair and off a ledge, then into a doorway's top and a ceiling.
    (26.0, 1.0, 0x00E0_023C, [151.94873, -31.04409, 6.005], 0x00E0_0236, [143.108, -28.3429, 6.005], 0x0200_0001, 1.0, true),
    (26.0, 0.5, 0x13B2_010B, [42.0, 67.0, 7.0], 0x13B2_0101, [35.0, 55.0, 12.604], 0x0200_0992, 1.0, true),
    (26.0, 1.0, 0x029A_021E, [49.6608, -126.225, 6.005], 0x029A_0164, [47.9994, -112.176, 0.011], 0x0200_0964, 1.0, true),
    (26.0, 0.5, 0x1343_0100, [106.317, 177.798, 60.005], 0x1343_0100, [105.825, 182.527, 60.00455], 0x0200_07DD, 1.3, false),
    (20.0, 0.5, 0x0046_02E5, [422.044, -211.05, 24.005], 0x0046_02E9, [420.845, -239.126, 24.0], 0x0200_0AAA, 1.3, false),
    (20.0, 0.5, 0x02C9_01B0, [118.158, -388.953, -29.995], 0x02C9_01A9, [119.361, -350.408, -29.971], 0x0200_0041, 1.0, false),
    // Past the reach of a slow weapon.
    (20.0, 0.5, 0x0277_0180, [110.0, -40.0, 0.005], 0x0277_0185, [114.47, -94.3791, 0.0], 0x0200_1157, 1.0, false),
    (20.0, 0.5, 0xB89E_0034, [149.223, 88.8848, 67.41207], 0xB89E_0036, [156.336, 129.461, 70.424576], 0x0200_07DD, 0.95, false),
    // Over a rise in the land, and into one.
    (40.0, 0.5, 0x1C13_002E, [121.305, 132.458, 70.005], 0x1C13_0037, [166.361, 166.833, 70.201], 0x0200_13FF, 1.3, true),
    (26.0, 1.0, 0x67DE_0013, [53.93236, 71.862495, 74.92535], 0x67DE_001A, [79.2175, 35.1821, 75.592674], 0x0200_08DA, 1.0, true),
    (26.0, 1.0 / 3.0, 0x4154_0007, [19.8987, 145.026, 40.005], 0x4154_0006, [20.6565, 127.702, 40.005], 0x0200_0001, 1.0, false),
    (40.0, 0.5, 0x8076_001D, [78.68669, 116.25301, 15.253994], 0x8076_0014, [49.01044, 91.18337, 14.97345], 0x0200_003D, 2.3, false),
];

#[test]
fn a_missile_lands_where_the_servers_own_flight_lands_it() {
    let store = store();
    let (me, target) = (ObjectId(0x5000_0002), ObjectId(0x7000_0000));
    for (k, &(speed, aim, from, a, to, b, setup, scale, lands)) in MISSILES.iter().enumerate() {
        let block = u16::try_from(from >> 16).expect("a landblock");
        let mut d = if from & 0xFFFF < 0x100 {
            outdoors(block, 1)
        } else {
            load(&[block], true, NavConfig::default())
        };
        let mover = d.world.create(me, Arc::clone(&d.player), true);
        let body = static_geometry(&store, DataId(setup), &mut SetupPartStats::default());
        let h = d
            .world
            .create(target, Arc::new(body.expect("a setup")), true);
        d.world.get_mut(h).expect("the target").scale = scale;
        let shot = MissileShot {
            speed,
            aim,
            room: 0.0,
            radius: MISSILE_RADIUS,
        };
        let sight = Sight::new(&mut d.world, mover);
        let told = sight.missile_lands(&place(from, a), &place(to, b), target, shot);
        assert_eq!(told, Some(lands), "shot {k}");
    }
}

/// The Drudge Fort's walls are creatures, which a line of sight passes; looked at as walls, their
/// own model's polygons stop it.
#[test]
fn a_line_of_sight_meets_a_wall_that_is_a_creature_only_when_told_of_it() {
    const BLOCK: u16 = 0xA9B4;
    let mut d = outdoors(BLOCK, 0);
    let mover = (d.world).create(ObjectId(0x5000_0002), Arc::clone(&d.player), true);
    let model = static_geometry(
        &store(),
        DataId(0x0200_16F7),
        &mut SetupPartStats::default(),
    );
    let wall = ObjectId(0x7000_0000);
    let h = (d.world).create(wall, Arc::new(model.expect("the wall's setup")), true);
    let weenie = pyreal_physics::obj::WeenieRestrictions {
        is_creature: true,
        ..Default::default()
    };
    d.world.get_mut(h).expect("the wall").weenie = Some(weenie);
    let at = ground(&d, BLOCK, 100.0, 100.0);
    d.world.force_into_cell(h, &at);
    // Through its middle both ways, then well beside it.
    let clear = |solid: &[ObjectId], d: &mut Dungeon| {
        let lines = [(0.0, 4.0, 0.0), (0.0, 0.0, 4.0), (30.0, 4.0, 0.0)].map(|(off, x, y)| {
            let eye = |s: f32| {
                let mut p = ground(d, BLOCK, 100.0 - off + s * x, 100.0 - off + s * y);
                p.frame.origin.z += 1.0;
                p
            };
            (eye(-1.0), eye(1.0))
        });
        let sight = Sight::new(&mut d.world, mover);
        lines.map(|(a, b)| sight.clear_of(&a, &b, solid) == Some(true))
    };
    assert_eq!(clear(&[], &mut d), [true; 3]);
    assert_eq!(clear(&[wall], &mut d), [false, false, true]);
    assert_eq!(clear(&[], &mut d), [true; 3], "a creature again");
}
