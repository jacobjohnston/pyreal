//! A body in a preview space stands whole in the view its reach frames: the plain DreamWeave
//! mule and bodies tall, wide and very large, drawn by the device at four turns in a wide frame
//! and a tall one, never reach the frame's edge and fill it one way or the other. With
//! `PYREAL_UI_SHOTS` naming a folder the pictures are kept there. Fixture: the retail dats
//! (`PYREAL_TEST_DAT_DIR`) and a graphics device; a missing input fails.

#![cfg(gpu)]

use pyreal_client::app::App;
use pyreal_client_contract::overlay::{OverlayItem, PreviewReach, PreviewSpace};
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::present::Presentation as _;
use pyreal_primitives::{DataId, Vec3, Viewport};
use {pyreal_client_runtime::scene::SceneConfig, pyreal_world_data::landblock::DEFAULT_LANDBLOCK};

use crate::common::gpu_lock;

/// The plain DreamWeave mule as it stood in the world: a Lugian's body at half size, dressed.
const MULE: &str = "S:02000A0B H:0 Z:0.5 L:0 M:09000006 P:040010C6 p:0:01002123 p:2:010020FE \
     p:5:010020FE p:7:010020FB p:9:01002125 p:12:01002125 p:19:01002128 p:20:01002129 \
     t:0:05001BE8:05001BE6 t:0:05001BEF:05001BED t:2:05001BE2:05001BE0 t:5:05001BE2:05001BE0 \
     t:7:05001BEB:05001BEA t:7:05001BDE:05001BDC t:9:05001BE2:05001BE0 t:12:05001BE2:05001BE0 \
     t:19:05001BF8:05001BF8 t:20:05001BF8:05001BF8 s:040010CB:0:0";

/// A body of setup `setup` as it comes, undressed and at its own size.
fn plain(setup: u32) -> pyreal_horizon::looks::Look {
    pyreal_horizon::looks::Look {
        setup: DataId(setup),
        desc: pyreal_animation::parts::ObjDesc::default(),
        heritage: 0,
        scale: 1.0,
        level: 0,
        motion_table: DataId(0),
    }
}

/// The setups that name an idle of their own, as creatures' do, and give off no particles: the
/// four tallest, the four that reach furthest out, the two widest for their height and the two
/// smallest.
fn spread(
    space: &mut pyreal_scene::previews::Space,
    assets: &pyreal_world_data::anim_assets::DatAnimAssets,
    store: &pyreal_dat::RetailDatStore,
) -> Vec<u32> {
    use pyreal_animation::data::AnimAssets as _;
    let mut all: Vec<(u32, PreviewReach)> = Vec::new();
    for raw in 0x0200_0001..=0x0200_2400_u32 {
        let named = assets.setup(DataId(raw)).is_some_and(|d| {
            // A body that gives off particles (a glow, smoke) draws past its parts, which
            // is the frame's to cut: only its parts are framed.
            d.default_motion_table.is_some() && d.default_script.is_none() && d.parts.len() >= 6
        });
        if !named {
            continue;
        }
        space.remove_all_objects();
        if space.add_object(DataId(raw), None) != Some(0) {
            continue;
        }
        if let Some(r) = space.reach(0, store).filter(|r| r.high - r.low > 0.05) {
            all.push((raw, r));
        }
    }
    space.remove_all_objects();
    let mut picked: Vec<u32> = Vec::new();
    let mut take = |all: &mut Vec<(u32, PreviewReach)>, n: usize, by: fn(&PreviewReach) -> f32| {
        all.sort_by(|a, b| by(&b.1).total_cmp(&by(&a.1)));
        for (id, _) in all.iter().take(n) {
            if !picked.contains(id) {
                picked.push(*id);
            }
        }
    };
    take(&mut all, 4, |r| r.high - r.low);
    take(&mut all, 4, |r| r.out);
    take(&mut all, 2, |r| r.out / (r.high - r.low));
    take(&mut all, 2, |r| -(r.high - r.low).max(r.out));
    picked
}

/// The frame's pixels inside `rect` that differ from the same frame drawn with no preview, as
/// `(left, top, right, bottom)`, and how many there are.
fn drawn(
    rgba: &[u8],
    bare: &[u8],
    width: usize,
    rect: Viewport,
) -> Option<((usize, usize, usize, usize), usize)> {
    let (x0, y0) = (rect.x as usize, rect.y as usize);
    let (x1, y1) = (x0 + rect.width as usize, y0 + rect.height as usize);
    let mut found: Option<(usize, usize, usize, usize)> = None;
    let mut count = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let at = (y * width + x) * 4;
            let (p, q) = (&rgba[at..][..3], &bare[at..][..3]);
            if p.iter().zip(q).any(|(a, b)| a.abs_diff(*b) > 10) {
                count += 1;
                let b = found.get_or_insert((x, y, x, y));
                *b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            }
        }
    }
    found.map(|b| (b, count))
}

#[test]
fn bodies_tall_wide_and_huge_stand_whole_in_their_frame_however_they_are_turned() {
    let _gpu = gpu_lock();
    let shots = std::env::var_os("PYREAL_UI_SHOTS").map(std::path::PathBuf::from);
    if let Some(dir) = &shots {
        std::fs::create_dir_all(dir).expect("the pictures' folder");
    }
    let mut app = App::new(Config {
        headless: true,
        width: 480,
        height: 400,
        sound: false,
        ui: false,
        dat_dir: pyreal_dat::testing::dat_dir(),
        ..Default::default()
    })
    .expect("a headless App over the retail dats");
    app.start_shell().expect("the input shell starts");
    // A world for the previews to be drawn over, with nothing in it that moves.
    app.load_static_scene(SceneConfig {
        landblock: DEFAULT_LANDBLOCK,
        character: false,
        land_radius: 1,
        scenery_radius: 0,
        ..Default::default()
    })
    .expect("real terrain");
    for _ in 0..2 {
        assert!(app.frame());
    }
    let bare = {
        let r = app.renderer_mut();
        let mut frame = || {
            r.start_frame().expect("a frame starts");
            r.draw_overlay(&[]).expect("the overlay draws");
            r.end_frame().expect("the frame draws");
            r.capture_rgba().expect("a frame").2
        };
        let (first, second) = (frame(), frame());
        assert!(first == second, "the world under the previews holds still");
        second
    };
    let store = std::sync::Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = std::sync::Arc::new(pyreal_world_data::anim_assets::DatAnimAssets::new(
        std::sync::Arc::clone(&store),
    ));
    let space = PreviewSpace::Examine;
    let frames = [
        // As the mule's frame in the DreamWeave window stands, and a column as a doll's.
        (
            "wide",
            Viewport {
                x: 20,
                y: 20,
                width: 380,
                height: 184,
            },
        ),
        (
            "tall",
            Viewport {
                x: 20,
                y: 20,
                width: 200,
                height: 340,
            },
        ),
    ];
    let mut bodies = vec![
        (
            "mule".to_owned(),
            pyreal_horizon::looks::decode(MULE).expect("the mule's look"),
        ),
        ("person".to_owned(), plain(0x0200_0001)),
        // The tallest and the widest of all the bodies of many parts in the last files.
        ("tallest".to_owned(), plain(0x0200_1B78)),
        ("widest".to_owned(), plain(0x0200_1A91)),
    ];
    {
        let r = app.renderer_mut();
        r.ensure_preview(space, &assets);
        let s = r.preview_mut(space).expect("the space");
        bodies.extend(
            spread(s, &assets, &store)
                .into_iter()
                .map(|id| (format!("{id:08x}"), plain(id))),
        );
    }
    assert!(bodies.len() >= 8, "a spread of bodies: {}", bodies.len());
    // Those that draw nothing (a body of effects alone) say nothing of the framing.
    let mut framed = 0;
    for (name, look) in bodies {
        let mut seen = false;
        for (shape, rect) in frames {
            for turn in [205.0_f32, 115.0, 25.0, 295.0] {
                let r = app.renderer_mut();
                assert!(r.ensure_preview(space, &assets) || r.preview_mut(space).is_some());
                let s = r.preview_mut(space).expect("the space");
                s.remove_all_objects();
                assert_eq!(
                    s.add_object(look.setup, Some(&look.desc)),
                    Some(0),
                    "{name}"
                );
                let idle = pyreal_horizon::runtime::idle_cycle(&*assets, look.motion_table);
                for (n, anim) in idle.iter().enumerate() {
                    s.set_sequence_animation(
                        0,
                        anim.anim_id,
                        n == 0,
                        anim.low_frame,
                        anim.framerate,
                    );
                }
                s.set_scale(0, look.scale);
                let reach = s.reach(0, &store).expect("its reach");
                s.set_heading(0, turn);
                // A second and a half into what it plays, so the pose is not its first.
                s.use_time(1.5);
                #[allow(clippy::cast_precision_loss)]
                let aspect = rect.width as f32 / rect.height as f32;
                let (back, up) = reach.camera(PreviewReach::FOV, aspect, PreviewReach::ROOM);
                s.mode.set_fov(PreviewReach::FOV);
                s.mode.set_camera_position(Vec3::new(0.0, -back, up));
                s.mode.set_camera_direction(Vec3::new(0.0, 0.0, 0.0));
                r.start_frame().expect("a frame starts");
                r.draw_overlay(&[OverlayItem::Preview { space, rect }])
                    .expect("the overlay draws");
                r.end_frame().expect("the frame draws");
                let (w, _, rgba) = r.capture_rgba().expect("a frame");
                if let Some(dir) = &shots {
                    let file = dir.join(format!("fit-{name}-{shape}-{turn:.0}.png"));
                    r.capture_png(&file).expect("the picture");
                }
                let what = format!("{name} in the {shape} frame turned {turn}");
                let Some(((l, t, rt, b), _)) = drawn(&rgba, &bare, w as usize, rect) else {
                    assert!(
                        !seen,
                        "{what}: nothing drawn, though it was at another turn"
                    );
                    continue;
                };
                seen = true;
                let (x0, y0) = (rect.x as usize, rect.y as usize);
                let (x1, y1) = (x0 + rect.width as usize - 1, y0 + rect.height as usize - 1);
                assert!(
                    l > x0 + 1 && t > y0 + 1 && rt < x1 - 1 && b < y1 - 1,
                    "{what}: drawn from ({l}, {t}) to ({rt}, {b}) in ({x0}, {y0}) to ({x1}, {y1})"
                );
                // It is no smaller than it need be: its turning round fills most of the frame
                // one way or the other, though a turn may show a long body end on.
                #[allow(clippy::cast_precision_loss)]
                let (high, across) = (
                    (b - t) as f32 / rect.height as f32,
                    (rt - l) as f32 / rect.width as f32,
                );
                assert!(
                    high.max(across) > 0.3,
                    "{what}: it takes {high} of the height and {across} of the width"
                );
            }
        }
        framed += u32::from(seen);
    }
    assert!(framed >= 8, "{framed} bodies were drawn and framed");
}
