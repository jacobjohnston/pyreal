//! The sun's and the sky's light as the frame has them.

use glam::Vec3;
use pyreal_engine::renderer::{
    floored_room, indoor_light, indoor_physical, outdoor_light, world_ambient, INDOOR_AMBIENT,
};
use pyreal_engine::SkyLight;

/// No sun where no outdoors is seen, and no sky's light either in a place sealed from it.
#[test]
fn a_sealed_place_has_no_sun_and_its_rooms_light_for_the_skys() {
    let (sun, sky, room) = (Vec3::splat(9.0), Vec3::splat(2.0), Vec3::splat(0.1));
    let seen = |outside, sealed| outdoor_light((sun, sky), room, outside, sealed);
    assert_eq!(
        seen(true, false),
        (sun, sky),
        "outdoors, or a doorway in view"
    );
    assert_eq!(
        seen(false, false),
        (Vec3::ZERO, sky),
        "a house, its door behind"
    );
    assert_eq!(seen(false, true), (Vec3::ZERO, room), "a dungeon");
}

/// A floor lifts a sealed room's own light, channel by channel, and one at the room's own level or
/// under it changes nothing; a room open to the sky takes the floored sky.
#[test]
fn a_floor_lifts_a_sealed_rooms_own_light() {
    let light = SkyLight::default();
    let own = Vec3::splat(INDOOR_AMBIENT);
    assert_eq!(world_ambient(&light, false), own);
    assert_eq!(world_ambient(&light, true), light.ambient);
    let under = light.floored(own);
    for lamps_lit in [true, false] {
        assert_eq!(
            indoor_light(&under, false, lamps_lit),
            indoor_light(&light, false, lamps_lit)
        );
        assert_eq!(
            indoor_physical(&under, false, lamps_lit),
            indoor_physical(&light, false, lamps_lit)
        );
    }
    let red = light.floored(Vec3::new(0.4, 0.1, 0.0));
    assert_eq!(indoor_light(&red, false, true), Vec3::new(0.4, 0.2, 0.2));
    assert_eq!(red.ambient, Vec3::new(0.4, 0.3, 0.3), "the sky's");
    assert_eq!(light.floored(Vec3::ZERO), light);
}

/// The physical look's rooms are drawn over the client's 0.2: a floor there keeps the room as it
/// is drawn, each brighter one brightens it, and a white one is its whole light.
#[test]
fn a_floor_brightens_the_physical_rooms_from_their_own_level() {
    for flat in [0.25, 0.52] {
        let at = |floor: f32| floored_room(flat, Vec3::splat(floor)).x;
        assert_eq!(at(0.0), flat);
        assert_eq!(at(INDOOR_AMBIENT), flat);
        assert!((at(1.0) - 1.0).abs() < 1e-6);
        let steps: Vec<f32> = [0.2, 0.25, 0.4, 0.6, 0.8, 1.0].map(at).to_vec();
        assert!(steps.windows(2).all(|w| w[1] > w[0]), "{steps:?}");
    }
}
