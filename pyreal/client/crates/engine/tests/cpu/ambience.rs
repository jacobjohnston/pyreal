//! An art pack's ambience: held on its landblocks, faded in over the land round them, and drawn as
//! nothing at all where it does not hold.

use glam::{Vec2, Vec3};
use pyreal_assets::art_pack::{AmbienceLook, AmbienceSky, Credit, ManifestAmbience, RoomLight};
use pyreal_engine::ambience::{
    apply, outline, room_words, weight, weight_outline, weight_round, Ambience, Now, BLOCK,
    ROOM_AMBIENT,
};

/// The Graveyard's landblocks, as the pack lists them.
const GRAVEYARD: [u16; 5] = [0x482C, 0x482D, 0x482E, 0x482F, 0x492D];
const EDGE: f32 = 96.0;

/// World metres east and north of a point `x`, `y` metres into landblock `block`.
fn at(block: u16, x: f32, y: f32) -> Vec2 {
    Vec2::new(
        f32::from(block >> 8) * BLOCK + x,
        f32::from(block & 0xFF) * BLOCK + y,
    )
}

/// On its landblocks it holds wholly, to their very edge; past them it eases out to nothing at
/// `edge` metres, half in at half of it, and the nearer the more.
#[test]
fn an_ambience_holds_on_its_blocks_and_fades_out_over_its_edge() {
    assert_eq!(weight(&GRAVEYARD, EDGE, at(0x482E, 51.5, 121.9)), 1.0);
    assert_eq!(weight(&GRAVEYARD, EDGE, at(0x482E, 0.01, 0.01)), 1.0);
    // West of 0x482E lies 0x472E, which it does not hold.
    let west = |metres: f32| weight(&GRAVEYARD, EDGE, at(0x472E, BLOCK - metres, 100.0));
    assert!(
        (west(EDGE / 2.0) - 0.5).abs() < 1e-4,
        "{}",
        west(EDGE / 2.0)
    );
    assert_eq!(west(EDGE), 0.0);
    assert_eq!(west(EDGE + 30.0), 0.0);
    let steps: Vec<f32> = (0..=12).map(|k| west(EDGE - 8.0 * k as f32)).collect();
    assert!(steps.windows(2).all(|w| w[0] <= w[1]), "{steps:?}");
    assert!(steps[12] > 0.99, "{steps:?}");
    // Off a corner, the distance is to the corner.
    let corner = weight(&GRAVEYARD, EDGE, at(0x472B, BLOCK - 30.0, BLOCK - 40.0));
    let straight = 1.0 - 50.0 / EDGE;
    assert!(
        (corner - straight * straight * (3.0 - 2.0 * straight)).abs() < 1e-4,
        "{corner}"
    );
    // With no edge it stops at its border.
    assert_eq!(weight(&GRAVEYARD, 0.0, at(0x472E, BLOCK - 1.0, 100.0)), 0.0);
}

fn look() -> AmbienceLook {
    AmbienceLook {
        sky: Some(AmbienceSky {
            zenith: [0.0; 3],
            horizon: [0.2158605, 0.0, 0.2158605],
            swirl: 0.6,
        }),
        clouds: Some((0.8, [0.0; 3])),
        fog: Some(([0.0; 3], 260.0)),
        light: Some((0.5, [1.0, 0.5, 1.0])),
        mist: Some((0.02, 4.0, [0.2158605; 3])),
        grade: Some((0.5, [1.0, 0.8, 1.0], -1.0)),
        glow: Some(([0.6, 0.0, 1.0], 1.5)),
        rooms: None,
    }
}

/// Half faded in, each part of the look is drawn half way: the sky's share, the grade's colour
/// and saturation, the stops, the mist's density and the cover the clouds close to; the clouds'
/// colour comes in later, as the square of how far in.
#[test]
fn half_faded_in_its_look_is_drawn_half_way() {
    let half = Now {
        look: look(),
        weight: 0.5,
        centre: glam::Vec2::ZERO,
    };
    let [zenith, horizon, grade, clouds] = half.frame_words();
    assert_eq!(zenith[3], 0.5);
    assert!((horizon[0] - 1.0).abs() < 1e-5 && horizon[1] == 0.0 && horizon[3] == 0.6);
    let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
    assert!(near(grade, [1.0, 0.9, 1.0, 0.75]), "{grade:?}");
    assert!((clouds[3] - 0.4).abs() < 1e-6);
    assert_eq!(clouds[0], 0.75);
    assert_eq!(half.stops(), -0.5);
    assert_eq!(half.mist().map(|m| m.0), Some(0.01));
    let light = pyreal_engine::sky::SkyLight {
        sun: Vec3::ONE,
        ambient: Vec3::ONE,
        sun_light: Vec3::ONE,
        sky_light: Vec3::ONE,
        fog: Vec3::splat(0.5),
        ..test_light()
    };
    let lit = apply(&light, &half);
    assert_eq!(lit.sun_light, Vec3::new(0.75, 0.625, 0.75));
    assert_eq!(lit.fog, Vec3::splat(0.25));
}

/// Wholly out, nothing changes: the frame's words are those with no ambience, and the light is
/// as the region gives it.
#[test]
fn faded_out_it_changes_nothing() {
    let out = Now {
        look: look(),
        weight: 0.0,
        centre: glam::Vec2::ZERO,
    };
    let none = Now::none_words();
    assert_eq!(out.frame_words()[0][3], none[0][3]);
    assert_eq!(out.frame_words()[2], none[2]);
    assert_eq!(out.frame_words()[3], none[3]);
    assert_eq!(out.stops(), 0.0);
    let light = test_light();
    assert_eq!(apply(&light, &out), light);
}

fn test_light() -> pyreal_engine::sky::SkyLight {
    pyreal_engine::sky::SkyLight {
        sun_dir: Vec3::Z,
        sun: Vec3::splat(0.8),
        ambient: Vec3::splat(0.3),
        sun_strength: 0.8,
        fog: Vec3::new(0.4, 0.5, 0.6),
        fog_start: 50.0,
        fog_end: 400.0,
        daylight: 1.0,
        sun_light: Vec3::splat(10.0),
        sky_light: Vec3::splat(2.0),
        group: 0,
        time: 0.5,
        weather: pyreal_engine::sky::Weather::Sunny,
        turning: None,
        floor: Vec3::ZERO,
    }
}

/// Held round places, it holds wholly within reach of the nearest, half at half its edge past
/// that, and not at all past its edge or with no places.
#[test]
fn an_ambience_round_its_places_holds_within_reach_and_fades_past_it() {
    let stones = [Vec2::new(100.0, 100.0), Vec2::new(160.0, 100.0)];
    let w = |x: f32, y: f32| weight_round(&stones, 30.0, 40.0, Vec2::new(x, y));
    assert_eq!(
        w(130.0, 100.0),
        1.0,
        "between the two, within reach of both"
    );
    assert_eq!(w(100.0, 129.9), 1.0);
    assert!((w(100.0, 150.0) - 0.5).abs() < 1e-4, "{}", w(100.0, 150.0));
    assert_eq!(w(100.0, 170.0), 0.0);
    assert_eq!(w(30.0, 100.0), 0.0);
    assert_eq!(weight_round(&[], 30.0, 40.0, Vec2::new(100.0, 100.0)), 0.0);
    assert_eq!(
        weight_round(&stones, 30.0, 0.0, Vec2::new(100.0, 131.0)),
        0.0
    );
}

/// Wholly in, a lamp lights in the glow's colour at its own brightness, the client's light as well
/// as its own, times the glow's strength; and a candle's flame burns in it. Wholly out, nothing
/// changes and the flame burns as fire.
#[test]
fn its_glow_colours_the_lamps_and_their_flames() {
    let luma = |c: Vec3| c.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    let mut lamp = pyreal_engine::lamps::viewer_lamp(Vec3::ZERO, 0);
    lamp.colour = Vec3::new(1.0, 0.6, 0.3);
    lamp.candela = 10.0;
    lamp.retail = glam::Vec4::new(2.0, 1.2, 0.6, 6.0);
    let before = lamp;
    let full = Now {
        look: look(),
        weight: 1.0,
        centre: glam::Vec2::ZERO,
    };
    full.lamp(&mut lamp);
    assert!((luma(lamp.colour) - luma(before.colour)).abs() < 1e-5);
    assert!(
        lamp.colour.z > lamp.colour.x && lamp.colour.y.abs() < 1e-6,
        "{}",
        lamp.colour
    );
    assert_eq!(lamp.candela, 15.0);
    assert!((luma(lamp.retail.truncate()) - 1.5 * luma(before.retail.truncate())).abs() < 1e-4);
    assert_eq!(lamp.retail.w, 6.0, "its reach is kept");
    assert_eq!(full.flame_colour(), 0x00FF_0099);
    let out = Now {
        look: look(),
        weight: 0.0,
        centre: glam::Vec2::ZERO,
    };
    let mut kept = before;
    out.lamp(&mut kept);
    assert_eq!(kept, before);
    assert_eq!(out.flame_colour(), 0);
}

/// Whether `p` lies inside `polygon` or on its sides.
fn holds(polygon: &[Vec2], p: Vec2) -> bool {
    weight_outline(polygon, 0.01, 0.0, p) == 1.0
}

/// Whether no two sides of `polygon` that do not meet at a corner cross.
fn simple(polygon: &[Vec2]) -> bool {
    let n = polygon.len();
    let side = |k: usize| (polygon[k], polygon[(k + 1) % n]);
    let cross = |a: Vec2, b: Vec2, c: Vec2, d: Vec2| {
        let o = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
        o(a, b, c) * o(a, b, d) < 0.0 && o(c, d, a) * o(c, d, b) < 0.0
    };
    (0..n).all(|i| {
        (i + 2..n).filter(|&j| !(i == 0 && j == n - 1)).all(|j| {
            let ((a, b), (c, d)) = (side(i), side(j));
            !cross(a, b, c, d)
        })
    })
}

/// An L of places, a row along and a row up, 10 metres apart: its outline is one simple polygon
/// holding every place, the L's own shape with short sides, and not the hollow of the L, which its
/// convex hull would hold. With a longest side past the L's size it is the convex hull.
#[test]
fn an_outline_is_one_polygon_through_the_outermost_places() {
    let mut places: Vec<Vec2> = (0..=10).map(|k| Vec2::new(10.0 * k as f32, 0.0)).collect();
    places.extend((1..=10).map(|k| Vec2::new(0.0, 10.0 * k as f32)));
    places.extend((0..=10).map(|k| Vec2::new(10.0 * k as f32, 3.0)));
    places.extend((1..=10).map(|k| Vec2::new(3.0, 10.0 * k as f32)));
    let ring = outline(&places, 15.0);
    assert!(ring.len() >= 6, "{ring:?}");
    assert!(simple(&ring), "{ring:?}");
    assert!(places.iter().all(|&p| holds(&ring, p)));
    let longest = (0..ring.len())
        .map(|k| ring[k].distance(ring[(k + 1) % ring.len()]))
        .fold(0.0, f32::max);
    assert!(longest <= 15.0, "{longest}");
    assert!(
        !holds(&ring, Vec2::new(60.0, 60.0)),
        "the hollow of the L is out"
    );
    let hull = outline(&places, 1000.0);
    assert!(
        holds(&hull, Vec2::new(40.0, 40.0)),
        "the hull holds the hollow"
    );
    assert!(outline(&places[..2], 15.0).is_empty());
}

/// Round its outline it holds wholly inside and within reach, half at half its edge past that,
/// and not past its edge.
#[test]
fn an_ambience_in_its_outline_holds_inside_and_within_reach() {
    let square = [
        Vec2::new(0.0, 0.0),
        Vec2::new(100.0, 0.0),
        Vec2::new(100.0, 100.0),
        Vec2::new(0.0, 100.0),
    ];
    let w = |x: f32, y: f32| weight_outline(&square, 30.0, 40.0, Vec2::new(x, y));
    assert_eq!(w(50.0, 50.0), 1.0);
    assert_eq!(w(129.0, 50.0), 1.0);
    assert!((w(150.0, 50.0) - 0.5).abs() < 1e-4, "{}", w(150.0, 50.0));
    assert_eq!(w(50.0, -71.0), 0.0);
}

/// Rooms lit by their lamps hold only where an ambience with rooms does: on its landblocks, from
/// the land or from a room's landblock with no land, fading out over its edge. Everywhere else the
/// frame's rooms rows are the world's own light.
#[test]
fn rooms_are_lit_by_their_lamps_only_where_an_ambience_says() {
    let zone = |name: &str, rooms: Option<RoomLight>| ManifestAmbience {
        name: name.to_owned(),
        blocks: vec![0x482E],
        around: Vec::new(),
        reach: 0.0,
        outline: 0.0,
        edge: EDGE,
        replaces: Vec::new(),
        look: AmbienceLook {
            rooms,
            ..AmbienceLook::default()
        },
        credit: Credit::default(),
    };
    let lit = RoomLight::LAMP_LIT;
    let mut amb = Ambience {
        zones: vec![zone("Plain", None), zone("Lamps", Some(lit))],
        ..Ambience::default()
    };
    assert_eq!(
        amb.rooms(Some(at(0x482E, 90.0, 90.0)), None),
        Some((lit, 1.0))
    );
    assert_eq!(amb.rooms(None, Some(0x482E)), Some((lit, 1.0)));
    assert_eq!(amb.rooms(None, Some(0x482F)), None);
    assert_eq!(amb.rooms(Some(at(0x4830, 90.0, 90.0)), None), None);
    let (_, half) = amb
        .rooms(Some(at(0x482F, 90.0, EDGE / 2.0)), None)
        .expect("near its edge");
    assert!((half - 0.5).abs() < 1e-4, "{half}");
    // No ambience with rooms: none at all.
    amb.zones.pop();
    assert_eq!(amb.rooms(Some(at(0x482E, 90.0, 90.0)), Some(0x482E)), None);

    assert_eq!(room_words(None), [[ROOM_AMBIENT, 1.0, 0.0, 1.0], [0.0; 4]]);
    let [whole, sway] = room_words(Some((lit, 1.0)));
    assert_eq!(whole, [lit.ambient, lit.between, lit.core, lit.flicker]);
    assert_eq!(sway[0], lit.sway);
    let [halfway, _] = room_words(Some((lit, 0.5)));
    assert!((halfway[0] - (ROOM_AMBIENT + lit.ambient) / 2.0).abs() < 1e-6);
    assert!(halfway[2] > lit.core, "a core still wider half faded in");
}

/// Steady lamps flicker only by an ambience's `lamps` share, faded in with its weight.
#[test]
fn steady_lamps_flicker_only_where_an_ambience_says() {
    let lit = RoomLight::LAMP_LIT;
    assert_eq!(room_words(None)[1][1], 0.0);
    assert_eq!(room_words(Some((lit, 1.0)))[1][1], 0.0);
    let mild = RoomLight { lamps: 0.4, ..lit };
    assert!((room_words(Some((mild, 1.0)))[1][1] - 0.4).abs() < 1e-6);
    assert!((room_words(Some((mild, 0.5)))[1][1] - 0.2).abs() < 1e-6);
}
