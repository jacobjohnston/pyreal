//! An animated body poses its parts where the client's animation code places them.

use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_animation::motion::MovementParameters;
use pyreal_animation::{step_animation, MotionCommand, MotionDriver};
use pyreal_engine::body::{part_affine, Body, QUANTUM};
use pyreal_primitives::{DataId, Frame, LocalTime, Quat, Vec3};
use pyreal_world_data::anim_assets::DatAnimAssets;

/// A drudge and the motion table it moves by.
const DRUDGE: DataId = DataId(0x0200_07DD);
const DRUDGE_MOTIONS: DataId = DataId(0x0900_0008);

/// A drudge walking, 0.37 s in, standing at a turn: each part's transform is the one the client's
/// own motion driver gives the same setup, table and motion stepped the way the world steps an
/// object; and the walk has moved its parts from where they stood when it began.
#[test]
fn an_animated_part_is_placed_where_the_clients_animation_places_it() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let half = 0.3f32;
    let frame = Frame::new(
        Vec3::new(10.0, 20.0, 5.0),
        Quat {
            w: pyreal_primitives::num::math::cosf(half),
            x: 0.0,
            y: 0.0,
            z: pyreal_primitives::num::math::sinf(half),
        },
    );
    let walk = MotionCommand::from_name("WalkForward").expect("a walk");
    let mut body = Body::new(Arc::clone(&assets), DRUDGE, None, frame).expect("a drudge");
    assert!(body.driver.set_motion_table(DRUDGE_MOTIONS));
    assert_eq!(body.command(walk), 0, "the walk is taken");
    let start = body.pose();
    body.advance(0.37);
    let pose = body.pose();

    // The client's: a motion driver set up and stepped as the world steps an object.
    let mut client = MotionDriver::new(Arc::clone(&assets));
    assert!(client.set_setup(assets.setup(DRUDGE).expect("the setup")));
    assert!(client.set_motion_table(DRUDGE_MOTIONS));
    assert_eq!(
        client.do_interpreted_motion(walk, &MovementParameters::default()),
        0
    );
    let (mut left, mut clock) = (0.37f64, 0.0f64);
    while left > 1e-9 {
        let q = left.min(QUANTUM);
        clock += q;
        step_animation(&mut client, q, LocalTime(clock));
        left -= q;
    }
    client.update_parts(&frame);
    assert_eq!(pose.len(), client.part_array.parts.len());
    for (k, (got, p)) in pose.iter().zip(&client.part_array.parts).enumerate() {
        let want = part_affine(&p.pos, p.gfxobj_scale);
        assert!(
            got.abs_diff_eq(want, 1e-5),
            "part {k}: {got:?} against {want:?}"
        );
    }
    let moved = start
        .iter()
        .zip(&pose)
        .filter(|(a, b)| a.translation.distance(b.translation) > 0.01)
        .count();
    assert!(moved > 3, "only {moved} parts moved");
}

/// The Cooking Forge's motion table turns its one part half round, so the pack's whole model of
/// it follows the part, as retail's part is drawn; the Fletching Forge's table leaves its part,
/// and its model, at the object's frame.
#[test]
fn a_one_part_objects_whole_model_follows_its_turned_part() {
    use pyreal_engine::body::{resting_part, whole_with_part};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let frame = Frame::new(Vec3::new(10.0, 20.0, 5.0), Quat::IDENTITY);
    let facing = |setup: u32, table: u32| {
        let mut body = Body::new(Arc::clone(&assets), DataId(setup), None, frame).expect("a forge");
        assert!(body.driver.set_motion_table(DataId(table)));
        body.pose();
        let rest = resting_part(&store, DataId(setup)).expect("one part");
        let at = whole_with_part(&body.driver, rest, 1.0).expect("one part");
        assert!(
            (glam::Vec3::from(at.translation) - glam::Vec3::new(10.0, 20.0, 5.0)).length() < 1e-3,
            "{setup:#X} stays where it stands"
        );
        at.transform_vector3(glam::Vec3::Y)
    };
    let cooking = facing(0x0200_124B, 0x0900_00CB);
    assert!(
        (cooking - glam::Vec3::NEG_Y).length() < 1e-3,
        "the cooking forge turns half round: {cooking}"
    );
    let fletching = facing(0x0200_1249, 0x0900_017D);
    assert!(
        (fletching - glam::Vec3::Y).length() < 1e-3,
        "the fletching forge keeps its heading: {fletching}"
    );
}

/// Stone Fists' and Demon Fists' strike body (the pack draws its setup whole as a boulder), at its
/// weenie's scale with its script table: its whole model shows as it flies and is hidden once the
/// impact's hide script makes its parts no-draw, as retail hides them.
#[test]
fn a_spell_piece_drawn_whole_is_hidden_at_its_impact() {
    const SHOCKWAVE_STRIKE: DataId = DataId(0x0200_087C);
    const ITS_TABLE: DataId = DataId(0x3400_0079);
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let at = Frame::new(Vec3::new(100.0, 100.0, 40.0), Quat::IDENTITY);
    let mut body = Body::new(Arc::clone(&assets), SHOCKWAVE_STRIKE, None, at).expect("the rock");
    body.driver.script_table = Some(ITS_TABLE);
    body.driver.scale = 18.8;
    body.driver
        .part_array
        .set_scale_internal(Vec3::new(18.8, 18.8, 18.8));
    assert!(body.driver.play_script_type(0x4, 1.0), "its launch plays");
    body.advance(0.1);
    assert!(
        !pyreal_engine::body::whole_hidden(&body.driver),
        "it shows in flight"
    );
    // The impact's hide (`0x5A` from February 2005 on, `0x59` before): NoDraw and lights off.
    assert!(body.driver.play_script_type(0x5A, 1.0), "its hide plays");
    body.advance(0.1);
    assert!(
        pyreal_engine::body::whole_hidden(&body.driver),
        "its model goes with its parts"
    );
}
