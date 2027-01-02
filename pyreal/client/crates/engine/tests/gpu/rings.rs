//! The selection's target ring lies on the ground round its object's feet, never on another
//! body or a thing standing in it, and turns; the waypoint's ring lies on the ground and turns; its
//! beacon stands in the sky over what hides its foot.

use std::sync::Arc;

use glam::{Affine3A, Vec3};
use pyreal_engine::body::Body;
use pyreal_engine::renderer::{Exposure, Selection, WaypointMark};
use pyreal_engine::world::{ground_height, load_area, Area, AssetLoader};
use pyreal_engine::{Camera, SkyLight};
use pyreal_primitives::{DataId, Frame, Quat, Vec3 as DVec3};
use pyreal_world_data::anim_assets::DatAnimAssets;

/// A drudge, a body that moves as a server's creature does.
const DRUDGE: DataId = DataId(0x0200_07DD);
/// A Holtburg door: a static object, upright.
const DOOR: DataId = DataId(0x0200_19FF);

/// Two drudges side by side on Holtburg's ground with a door beside them, the left one selected
/// with a ring wide enough to reach both: the ring tints the ground round its feet, and the other
/// drudge's pixels and the door's face are as they were with no ring.
#[test]
fn the_selection_ring_lies_on_the_ground_and_not_on_what_stands_in_it() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    engine.renderer.exposure = Exposure::Manual(1.0);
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
    // Render space is the middle block's own.
    let ground = |x: f32, y: f32| {
        Vec3::new(
            x,
            y,
            ground_height(&store, &region, 0xA9B4, x, y).expect("the ground"),
        )
    };
    let middle = ground(96.0, 90.0);
    let stand = |at: Vec3| {
        Body::new(
            Arc::new(DatAnimAssets::new(Arc::clone(&store))),
            DRUDGE,
            None,
            Frame::new(DVec3::new(at.x, at.y, at.z), Quat::IDENTITY),
        )
        .expect("a drudge")
    };
    let mut selected = stand(middle);
    let mut other = stand(ground(96.9, 90.0));
    assert!(selected.place(&mut engine, &mut loader, &store) > 5);
    assert!(other.place(&mut engine, &mut loader, &store) > 5);
    let door = loader.object_mark();
    let door_at = ground(95.0, 90.2);
    assert!(
        loader.place_object(
            &mut engine,
            &store,
            DOOR,
            Affine3A::from_translation(door_at),
            false
        ) > 0
    );
    let camera = Camera {
        position: middle + Vec3::new(0.0, -5.0, 2.4),
        pitch: -0.4,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let size = (240, 160);
    let mut frame = |ring: Option<(Vec3, f32)>, clock: f64| {
        engine.renderer.clock = clock;
        engine.renderer.selection = Selection {
            selected: Some(selected.object),
            hovered: None,
            ring,
            ..Selection::default()
        };
        let mut rgba = Vec::new();
        for _ in 0..3 {
            rgba = engine
                .render_to_rgba(&camera, &light, size)
                .expect("a frame");
        }
        let objects: Vec<u32> = pyreal_engine::read_texture(
            &engine.gpu,
            engine
                .renderer
                .objects_texture()
                .expect("the objects target"),
            4,
        )
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect();
        (rgba, objects)
    };
    let (bare, objects) = frame(None, 0.0);
    let (ringed, _) = frame(Some((middle, 1.0)), 0.0);
    // A quarter of the way round the stars' 8 s turn.
    let (turned, _) = frame(Some((middle, 1.0)), 1.0);
    let changed = |i: usize| {
        (0..3)
            .map(|c| bare[i * 4 + c].abs_diff(ringed[i * 4 + c]))
            .max()
            .unwrap_or(0)
    };
    let pixels = |id: u32| -> Vec<usize> {
        (0..objects.len())
            .filter(|&i| objects[i] == id + 1)
            .collect()
    };
    let ground_tinted = (0..objects.len())
        .filter(|&i| objects[i] == 0 && changed(i) > 24)
        .count();
    let other_px = pixels(other.object);
    let door_px = pixels(door);
    let other_tinted = other_px.iter().filter(|&&i| changed(i) > 6).count();
    let door_tinted = door_px.iter().filter(|&&i| changed(i) > 6).count();
    eprintln!(
        "ground tinted {ground_tinted}; other drudge {other_tinted} of {}; door {door_tinted} of {}",
        other_px.len(),
        door_px.len()
    );
    assert!(ground_tinted > 40, "the ring is not on the ground");
    let moved = (0..objects.len())
        .filter(|&i| (0..3).any(|c| ringed[i * 4 + c].abs_diff(turned[i * 4 + c]) > 24))
        .count();
    eprintln!("the ring turning a second moved {moved} pixels");
    assert!(moved > 10, "the ring does not turn");
    assert!(
        other_px.len() > 100 && door_px.len() > 100,
        "nothing stands in the ring"
    );
    assert_eq!(other_tinted, 0, "the ring climbs the other drudge");
    // At most the door's bottom edge, where it meets the ringed ground.
    assert!(
        door_tinted * 100 < door_px.len(),
        "the ring climbs the door"
    );
}

/// The waypoint's ring on Holtburg's ground, its arrow east: it lies on the ground, the arrow
/// beyond its rim lights more of the ground east of it than west, and a second later its stars have turned.
#[test]
fn the_waypoint_ring_lies_on_the_ground_with_its_arrow_east_and_turns() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    engine.renderer.exposure = Exposure::Manual(1.0);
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
    let middle = Vec3::new(
        96.0,
        90.0,
        ground_height(&store, &region, 0xA9B4, 96.0, 90.0).expect("the ground"),
    );
    let camera = Camera {
        position: middle + Vec3::new(0.0, -5.0, 2.4),
        pitch: -0.4,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let size = (240, 160);
    let mut frame = |ring: bool, clock: f64| {
        engine.renderer.clock = clock;
        engine.renderer.waypoint = ring.then_some(WaypointMark {
            at: middle,
            radius: 1.6,
            way: glam::Vec2::X,
            around: None,
        });
        let mut rgba = Vec::new();
        for _ in 0..3 {
            rgba = engine
                .render_to_rgba(&camera, &light, size)
                .expect("a frame");
        }
        rgba
    };
    let bare = frame(false, 0.0);
    let ringed = frame(true, 0.0);
    let turned = frame(true, 1.0);
    let (w, _) = size;
    let changed =
        |a: &[u8], b: &[u8], i: usize| (0..3).any(|c| a[i * 4 + c].abs_diff(b[i * 4 + c]) > 24);
    let lit: Vec<usize> = (0..bare.len() / 4)
        .filter(|&i| changed(&bare, &ringed, i))
        .collect();
    let moved = (0..bare.len() / 4)
        .filter(|&i| changed(&ringed, &turned, i))
        .count();
    // The ring's middle is the frame's middle across; the arrow lies east, to its right.
    let side = |east: bool| {
        lit.iter()
            .filter(|&&i| (i % w as usize > w as usize / 2) == east)
            .count()
    };
    let (east, west) = (side(true), side(false));
    eprintln!(
        "ring {} pixels, {east} east and {west} west; turning a second moved {moved}",
        lit.len()
    );
    assert!(lit.len() > 200, "the ring is not on the ground");
    assert!(east > west + 20, "no arrow east of the ring");
    assert!(moved > 10, "the ring does not turn");
}

/// The waypoint's beacon two kilometres north of Holtburg: a narrow pillar in the sky, its foot
/// hidden by the land before it, every other pixel as it was; it moves; and at hand it is gone.
#[test]
fn the_waypoint_beacon_stands_over_the_land_that_hides_its_foot() {
    use pyreal_engine::waypoint_beacon::WaypointBeacon;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    engine.renderer.exposure = Exposure::Manual(1.0);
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
    let ground = ground_height(&store, &region, 0xA9B4, 96.0, 40.0).expect("the ground");
    let camera = Camera {
        position: Vec3::new(96.0, 40.0, ground + 2.0),
        far: 600.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let (w, h) = (320usize, 200usize);
    let mut frame = |north: Option<f32>, clock: f64| {
        engine.renderer.clock = clock;
        engine.renderer.beacon = north.map(|n| WaypointBeacon {
            at: Vec3::new(96.0, 40.0 + n, ground - 40.0),
            shown: 1.0,
            spiral: false,
        });
        let mut rgba = Vec::new();
        for _ in 0..3 {
            rgba = engine
                .render_to_rgba(&camera, &light, (320, 200))
                .expect("a frame");
        }
        let target = engine.renderer.depth_texture().expect("the depth target");
        let depth: Vec<f32> = pyreal_engine::read_texture(&engine.gpu, target, 4)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        (rgba, depth)
    };
    let (bare, depth) = frame(None, 0.0);
    let (far, _) = frame(Some(2000.0), 0.0);
    let (later, _) = frame(Some(2000.0), 3.0);
    let (bare_later, _) = frame(None, 3.0);
    let (at_hand, _) = frame(Some(3.0), 0.0);
    let off = |a: &[u8], b: &[u8], i: usize| {
        (0..3)
            .map(|c| a[i * 4 + c].abs_diff(b[i * 4 + c]))
            .max()
            .unwrap_or(0)
    };
    let lit: Vec<usize> = (0..w * h).filter(|&i| off(&bare, &far, i) > 8).collect();
    let on_land = lit.iter().filter(|&&i| depth[i] > 0.0).count();
    let aside = lit.iter().filter(|&&i| (i % w).abs_diff(w / 2) > 6).count();
    eprintln!("lit {}, on land {on_land}, aside {aside}", lit.len());
    assert!(lit.len() > 60, "no pillar in the sky");
    assert!(on_land * 20 < lit.len(), "it shows through the land");
    assert_eq!(aside, 0, "the scenery beside it changed");
    // Its rise over the horizon: a sixth of the view's height at least.
    let rows: std::collections::BTreeSet<usize> = lit.iter().map(|i| i / w).collect();
    assert!(rows.len() > h / 6, "{} rows", rows.len());
    let moved = (0..w * h)
        .filter(|&i| off(&far, &later, i) > off(&bare, &bare_later, i) + 3)
        .count();
    assert!(moved > 10, "it stands still");
    // Three metres off only its soft light on the ground is left, none over the sky.
    let sky = (0..w * h)
        .filter(|&i| depth[i] <= 0.0 && off(&bare, &at_hand, i) > 4)
        .count();
    assert_eq!(sky, 0, "it covers the view at hand");
}

/// Three navigation marks on Holtburg's ground going north, the next teal, a portal purple and a
/// jump green: they light the ground in their own colours, the trail between them lights more,
/// and with none laid the frame is as it was. With `PYREAL_NAV_MARKS_RGBA` set, the frame with
/// the marks is written there, raw RGBA rows, for a picture of it.
#[test]
fn the_navigation_marks_lie_on_the_ground_in_their_colours_joined_by_a_trail() {
    use pyreal_engine::renderer::{nav_glyph, NavMarkDraw};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    engine.renderer.exposure = Exposure::Manual(1.0);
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
    let ground = |x: f32, y: f32| {
        Vec3::new(
            x,
            y,
            ground_height(&store, &region, 0xA9B4, x, y).expect("the ground"),
        )
    };
    let middle = ground(96.0, 90.0);
    let camera = Camera {
        position: middle + Vec3::new(0.0, -5.0, 2.4),
        pitch: -0.4,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let size = (320, 200);
    // Packed 0xAABBGGRR: teal, purple, green.
    let laid = [
        (middle, 1.2, 0xFFD2_F22E, nav_glyph::POINT, true),
        (
            ground(98.2, 91.6),
            0.9,
            0xFFFF_6B9A,
            nav_glyph::PORTAL,
            false,
        ),
        (ground(94.0, 92.4), 0.9, 0xFF3C_F09C, nav_glyph::JUMP, false),
    ];
    let mut frame = |marks: bool, joined: bool| {
        engine.renderer.clock = 0.0;
        engine.renderer.nav.clear();
        if marks {
            for (i, &(at, radius, colour, glyph, next)) in laid.iter().enumerate() {
                assert!(engine.renderer.nav.push(NavMarkDraw {
                    at,
                    radius,
                    colour,
                    glyph,
                    heading: std::f32::consts::FRAC_PI_2,
                    next,
                    joined: joined && i > 0,
                    draped: false,
                    along: 0.0,
                    ring_weight: 1.0,
                    trail_weight: 1.0,
                }));
            }
        }
        let mut rgba = Vec::new();
        for _ in 0..3 {
            rgba = engine
                .render_to_rgba(&camera, &light, size)
                .expect("a frame");
        }
        rgba
    };
    let bare = frame(false, false);
    let rings = frame(true, false);
    let trail = frame(true, true);
    let again = frame(false, false);
    let changed =
        |a: &[u8], b: &[u8], i: usize| (0..3).any(|c| a[i * 4 + c].abs_diff(b[i * 4 + c]) > 24);
    let lit = |shown: &[u8]| -> Vec<usize> {
        (0..bare.len() / 4)
            .filter(|&i| changed(&bare, shown, i))
            .collect()
    };
    let ringed = lit(&rings);
    let trailed = lit(&trail);
    let px = |i: usize| {
        let p = &trail[i * 4..i * 4 + 3];
        (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]))
    };
    let teal = trailed
        .iter()
        .filter(|&&i| {
            let (r, g, b) = px(i);
            g > r + 40 && b > r + 20
        })
        .count();
    let purple = trailed
        .iter()
        .filter(|&&i| {
            let (r, g, b) = px(i);
            b > g + 30 && r > g
        })
        .count();
    let green = trailed
        .iter()
        .filter(|&&i| {
            let (r, g, b) = px(i);
            g > b + 60 && g > r + 20
        })
        .count();
    let left = lit(&again).len();
    eprintln!(
        "rings {} pixels, with the trail {}; teal {teal}, purple {purple}, green {green}; \
         none laid again {left}",
        ringed.len(),
        trailed.len()
    );
    if let Some(path) = std::env::var_os("PYREAL_NAV_MARKS_RGBA") {
        std::fs::write(path, &trail).expect("the frame written");
    }
    assert!(ringed.len() > 300, "the marks are not on the ground");
    assert!(teal > 30, "the next mark is not teal");
    assert!(purple > 20, "the portal mark is not purple");
    assert!(green > 20, "the jump mark is not green");
    assert!(
        trailed.len() > ringed.len() + 40,
        "no trail between the marks"
    );
    assert_eq!(left, 0, "the marks stay after they are taken away");
}

/// The same marks on a grassy stretch of the meadow west of Holtburg seen low across it, with the cover's grass grown
/// over them: the light they add is most of what it is on the bare meadow, the grass over them
/// drawn veiled rather than hiding them.
#[test]
fn the_navigation_marks_show_through_the_grass() {
    use pyreal_engine::renderer::{nav_glyph, NavMarkDraw};
    const MEADOW: u16 = 0xA9B3;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    // The light the marks add, summed over the frame (each pixel's largest change), and the frame
    // without them.
    let render = |grass: bool| -> (u64, Vec<u8>) {
        let mut engine = super::engine();
        engine.renderer.exposure = Exposure::Manual(1.0);
        let mut loader = if grass {
            AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(
                super::cover::grass_pack(),
            )))
        } else {
            AssetLoader::default()
        };
        load_area(
            &mut engine,
            &mut loader,
            &store,
            &region,
            Area {
                center: MEADOW,
                radius: 1,
            },
        );
        let ground = |x: f32, y: f32| {
            Vec3::new(
                x,
                y,
                ground_height(&store, &region, MEADOW, x, y).expect("the ground"),
            )
        };
        let middle = ground(40.0, 140.0);
        let camera = Camera {
            position: middle + Vec3::new(0.0, -6.0, 1.2),
            pitch: -0.2,
            far: 300.0,
            ..Camera::default()
        };
        let light = SkyLight::at(&region, 0, 0.5);
        let laid = [
            (middle, 1.2, 0xFFD2_F22E, nav_glyph::POINT, true),
            (
                ground(42.2, 141.6),
                0.9,
                0xFFA6_B41F,
                nav_glyph::POINT,
                false,
            ),
            (
                ground(38.0, 142.4),
                0.9,
                0xFF3C_F09C,
                nav_glyph::JUMP,
                false,
            ),
        ];
        let mut frame = |marks: bool| {
            engine.renderer.clock = 0.0;
            engine.renderer.nav.clear();
            if marks {
                for (i, &(at, radius, colour, glyph, next)) in laid.iter().enumerate() {
                    assert!(engine.renderer.nav.push(NavMarkDraw {
                        at,
                        radius,
                        colour,
                        glyph,
                        heading: 0.0,
                        next,
                        joined: i > 0,
                        draped: false,
                        along: 0.0,
                        ring_weight: 1.0,
                        trail_weight: 1.0,
                    }));
                }
            }
            let mut rgba = Vec::new();
            for _ in 0..3 {
                rgba = engine
                    .render_to_rgba(&camera, &light, (320, 200))
                    .expect("a frame");
            }
            rgba
        };
        let bare = frame(false);
        let marked = frame(true);
        let added = (0..bare.len() / 4)
            .map(|i| {
                (0..3)
                    .map(|c| u64::from(bare[i * 4 + c].abs_diff(marked[i * 4 + c])))
                    .max()
                    .unwrap_or(0)
            })
            .sum();
        if let Some(dir) = std::env::var_os("PYREAL_NAV_GRASS_RGBA") {
            let name = if grass { "grass.rgba" } else { "bare.rgba" };
            std::fs::write(std::path::Path::new(&dir).join(name), &marked).expect("written");
        }
        (added, bare)
    };
    let (open, meadow) = render(false);
    let (grown, grass) = render(true);
    let covered = (0..meadow.len() / 4)
        .filter(|&i| (0..3).any(|c| meadow[i * 4 + c].abs_diff(grass[i * 4 + c]) > 24))
        .count();
    eprintln!("the marks add {open} on the bare meadow, {grown} in the grass; grass over {covered} pixels");
    assert!(
        covered > 320 * 200 / 8,
        "too little grass grew to cover the marks: {covered}"
    );
    assert!(open > 100_000, "the marks are not on the meadow: {open}");
    // Hidden by the grass they kept about seven tenths.
    assert!(
        grown * 10 > open * 9,
        "the grass hides the marks: {grown} of {open}"
    );
}

/// A guide line to a point far off over the meadow west of Holtburg, its far end well above the
/// land: laid on the land it runs along the ground into the distance, where along the straight
/// line between its ends it leaves the ground within a few metres.
#[test]
fn a_draped_guide_line_lies_on_the_land_however_far_its_end() {
    use pyreal_engine::renderer::{nav_glyph, NavMarkDraw};
    const MEADOW: u16 = 0xA9B3;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    engine.renderer.exposure = Exposure::Manual(1.0);
    let mut loader = AssetLoader::default();
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area {
            center: MEADOW,
            radius: 1,
        },
    );
    let here = Vec3::new(
        40.0,
        60.0,
        ground_height(&store, &region, MEADOW, 40.0, 60.0).expect("the ground"),
    );
    let far = Vec3::new(-60.0, 900.0, here.z + 150.0);
    let camera = Camera {
        position: here + Vec3::new(0.0, -2.0, 1.8),
        pitch: -0.15,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let mut frame = |guide: Option<bool>| {
        engine.renderer.clock = 0.0;
        engine.renderer.nav.clear();
        if let Some(draped) = guide {
            for (at, joined) in [(here, false), (far, true)] {
                assert!(engine.renderer.nav.push(NavMarkDraw {
                    at,
                    radius: 0.0,
                    colour: 0xFF2E_F2D2,
                    glyph: nav_glyph::POINT,
                    heading: 0.0,
                    next: false,
                    joined,
                    draped: draped && joined,
                    along: 0.0,
                    ring_weight: 1.0,
                    trail_weight: 1.0,
                }));
            }
        }
        let mut rgba = Vec::new();
        for _ in 0..3 {
            rgba = engine
                .render_to_rgba(&camera, &light, (320, 200))
                .expect("a frame");
        }
        rgba
    };
    let bare = frame(None);
    let straight = frame(Some(false));
    let draped = frame(Some(true));
    if let Some(dir) = std::env::var_os("PYREAL_NAV_GUIDE_RGBA") {
        let dir = std::path::Path::new(&dir);
        std::fs::write(dir.join("straight.rgba"), &straight).expect("written");
        std::fs::write(dir.join("draped.rgba"), &draped).expect("written");
    }
    // The pixels the line lights on the ground from about 15 m out to the horizon, where the
    // straight line has long left it.
    let lit = |marked: &[u8]| {
        (80..130)
            .flat_map(|y| (0..320).map(move |x| (y * 320 + x) * 4))
            .filter(|&i| (0..3).any(|c| bare[i + c].abs_diff(marked[i + c]) > 24))
            .count()
    };
    let (straight, draped) = (lit(&straight), lit(&draped));
    eprintln!("the guide lights {straight} far pixels straight, {draped} laid on the land");
    assert!(draped > 60, "the guide is not on the far ground: {draped}");
    assert!(
        draped > straight * 4,
        "the guide runs no further on the land: {draped} against {straight}"
    );
}

/// A trail laid in two stretches, the second's dashes starting as far along as it does, is the
/// trail laid in one.
#[test]
fn a_trails_dashes_run_on_past_its_corners() {
    use pyreal_engine::renderer::{nav_glyph, NavMarkDraw};
    const MEADOW: u16 = 0xA9B3;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    engine.renderer.exposure = Exposure::Manual(1.0);
    let mut loader = AssetLoader::default();
    let area = Area {
        center: MEADOW,
        radius: 1,
    };
    load_area(&mut engine, &mut loader, &store, &region, area);
    let ground = ground_height(&store, &region, MEADOW, 40.0, 60.0).expect("the ground");
    let at = |along: f32| Vec3::new(37.0 + along, 64.0, ground);
    let camera = Camera {
        position: Vec3::new(40.0, 60.0, ground + 2.5),
        pitch: -0.5,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    // Each mark `(along the line, where its trail starts)`.
    let mut frame = |marks: &[(f32, f32)]| {
        engine.renderer.clock = 0.0;
        engine.renderer.nav.clear();
        for (i, &(to, along)) in marks.iter().enumerate() {
            assert!(engine.renderer.nav.push(NavMarkDraw {
                at: at(to),
                radius: 0.0,
                colour: 0xFF2E_F2D2,
                glyph: nav_glyph::POINT,
                heading: 0.0,
                next: false,
                joined: i > 0,
                draped: true,
                along,
                ring_weight: 1.0,
                trail_weight: 1.0,
            }));
        }
        let mut rgba = Vec::new();
        for _ in 0..3 {
            rgba = engine
                .render_to_rgba(&camera, &light, (320, 200))
                .expect("a frame");
        }
        rgba
    };
    let whole = frame(&[(0.0, 0.0), (6.0, 0.0)]);
    let run_on = frame(&[(0.0, 0.0), (2.5, 0.0), (6.0, 2.5)]);
    let anew = frame(&[(0.0, 0.0), (2.5, 0.0), (6.0, 0.0)]);
    let differ = |a: &[u8]| {
        a.chunks(4)
            .zip(whole.chunks(4))
            .filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) > 24))
            .count()
    };
    let (run_on, anew) = (differ(&run_on), differ(&anew));
    eprintln!("pixels off the whole trail: {run_on} run on, {anew} begun anew");
    assert!(anew > 60, "the trail is not seen: {anew}");
    assert!(run_on * 10 < anew, "{run_on} against {anew}");
}

/// The same guide on the land seen running away towards the horizon: it narrows with distance as
/// the ground does, and grows no wider where the ground is seen at a slant far off.
#[test]
fn the_guide_line_grows_no_wider_towards_the_horizon() {
    use pyreal_engine::renderer::{nav_glyph, NavMarkDraw};
    const MEADOW: u16 = 0xA9B3;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    engine.renderer.exposure = Exposure::Manual(1.0);
    let mut loader = AssetLoader::default();
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area {
            center: MEADOW,
            radius: 1,
        },
    );
    let here = Vec3::new(
        40.0,
        60.0,
        ground_height(&store, &region, MEADOW, 40.0, 60.0).expect("the ground"),
    );
    let far = Vec3::new(-60.0, 900.0, here.z);
    let camera = Camera {
        position: here + Vec3::new(0.0, -2.0, 1.8),
        pitch: -0.15,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let mut frame = |guide: bool| {
        engine.renderer.clock = 0.0;
        engine.renderer.nav.clear();
        if guide {
            for (at, joined) in [(here, false), (far, true)] {
                assert!(engine.renderer.nav.push(NavMarkDraw {
                    at,
                    radius: 0.0,
                    colour: 0xFF2E_F2D2,
                    glyph: nav_glyph::POINT,
                    heading: 0.0,
                    next: false,
                    joined,
                    draped: joined,
                    along: 0.0,
                    ring_weight: 1.0,
                    trail_weight: 1.0,
                }));
            }
        }
        let mut rgba = Vec::new();
        for _ in 0..3 {
            rgba = engine
                .render_to_rgba(&camera, &light, (320, 200))
                .expect("a frame");
        }
        rgba
    };
    let bare = frame(false);
    let guided = frame(true);
    if let Some(dir) = std::env::var_os("PYREAL_NAV_GUIDE_RGBA") {
        std::fs::write(std::path::Path::new(&dir).join("width.rgba"), &guided).expect("written");
    }
    // Each row's lit pixels, from the farthest the line reaches down to the foot of the frame.
    let widths: Vec<usize> = (0..200)
        .map(|y| {
            (0..320)
                .filter(|x| {
                    let i = (y * 320 + x) * 4;
                    (0..3).any(|c| bare[i + c].abs_diff(guided[i + c]) > 24)
                })
                .count()
        })
        .skip_while(|&w| w == 0)
        .collect();
    eprintln!("the guide's width by row, far to near: {widths:?}");
    assert!(
        widths.len() > 60,
        "the guide is not on the land: {widths:?}"
    );
    // The far half of the line is no wider than the rows nearer the eye.
    let (far, near) = widths[..60].split_at(30);
    let widest = |rows: &[usize]| rows.iter().copied().max().unwrap_or(0);
    let (far, near) = (widest(far), widest(near));
    assert!(
        far <= near,
        "the guide widens far off: {far} pixels far against {near} near"
    );
}
