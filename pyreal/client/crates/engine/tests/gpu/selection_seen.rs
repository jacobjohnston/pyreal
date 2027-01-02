//! A frame says whether it held a part of the selected object, which keeps a far selection, and
//! draws no mark on a selection left unmarked.

use std::sync::Arc;

use glam::Vec3;
use pyreal_engine::body::Body;
use pyreal_engine::renderer::Selection;
use pyreal_engine::world::{ground_height, load_area, Area, AssetLoader};
use pyreal_engine::{Camera, SkyLight};
use pyreal_primitives::{DataId, Frame, Quat, Vec3 as DVec3};
use pyreal_world_data::anim_assets::DatAnimAssets;

/// A drudge, a body that moves as a server's creature does.
const DRUDGE: DataId = DataId(0x0200_07DD);

/// A drudge on Holtburg's ground, selected: seen with the camera on it, unseen with the camera
/// turned away, and nothing reported with nothing selected. Left unmarked it is still seen, and
/// drawn as if it were not selected.
#[test]
fn a_frame_says_whether_it_held_the_selection() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    let mut loader = AssetLoader::default();
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area {
            center: 0xA9B4,
            radius: 1,
        },
    );
    let at = Vec3::new(
        96.0,
        90.0,
        ground_height(&store, &region, 0xA9B4, 96.0, 90.0).expect("the ground"),
    );
    let mut drudge = Body::new(
        Arc::new(DatAnimAssets::new(Arc::clone(&store))),
        DRUDGE,
        None,
        Frame::new(DVec3::new(at.x, at.y, at.z), Quat::IDENTITY),
    )
    .expect("a drudge");
    assert!(drudge.place(&mut engine, &mut loader, &store) > 5);
    let light = SkyLight::at(&region, 0, 0.5);
    let mut frame = |yaw: f32, selected: Option<u32>, unmarked: bool| {
        engine.renderer.clock = 1.0;
        engine.renderer.selection = Selection {
            selected,
            ring: selected.map(|_| (at, 0.8)),
            unmarked,
            ..Selection::default()
        };
        let camera = Camera {
            position: at + Vec3::new(0.0, -8.0, 2.0),
            yaw,
            far: 300.0,
            ..Camera::default()
        };
        let mut rgba = Vec::new();
        for _ in 0..3 {
            rgba = engine
                .render_to_rgba(&camera, &light, (160, 120))
                .expect("a frame");
        }
        (engine.renderer.selected_drawn, rgba)
    };
    let (ahead, behind) = (0.0, std::f32::consts::PI);
    let drudge = Some(drudge.object);
    let (seen, marked) = frame(ahead, drudge, false);
    assert!(seen, "the drudge ahead is seen");
    assert!(!frame(behind, drudge, false).0, "the drudge behind is not");
    let (seen, plain) = frame(ahead, None, false);
    assert!(!seen, "nothing selected is never seen");
    let (seen, unmarked) = frame(ahead, drudge, true);
    assert!(seen, "a selection left unmarked is seen all the same");
    let differ = |a: &[u8], b: &[u8]| a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 8).count();
    let (on, off) = (differ(&marked, &plain), differ(&unmarked, &plain));
    eprintln!("marked differs in {on} bytes, unmarked in {off}");
    assert!(on > 300, "its marks show");
    assert_eq!(off, 0, "and none of them while it is unmarked");
}
