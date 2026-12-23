//! The sun and the sky's light move evenly as the day goes.

use glam::Vec3;
use pyreal_engine::atmosphere::sky_sun;
use pyreal_engine::sky::SkyLight;

/// The angle between two unit vectors a little apart, degrees (their chord).
fn apart(a: Vec3, b: Vec3) -> f32 {
    (a - b).length().to_degrees()
}

/// Through dawn and dusk in every day group, across every stage of their data, the sky's
/// sun, the light's direction and the lights' brightness move a little each quarter second and
/// never jump: the sky's sun once rose in steps of 0.05 to 0.3 degrees. Left out is the day's
/// last eight seconds, where the dats swing the night's light from west to east.
#[test]
fn the_sun_and_its_light_move_without_steps() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let groups = region.sky_info.as_ref().map_or(0, |s| s.day_groups.len());
    assert!(groups > 9, "the region has its day groups");
    let quarter = 0.25 / f64::from(region.game_time.day_length);
    let luma = |c: Vec3| c.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    for group in 0..groups {
        for (from, to) in [(0.15, 0.31), (0.83, 0.998)] {
            #[allow(clippy::cast_possible_truncation)]
            let at = |time: f64| SkyLight::at(&region, group, time as f32);
            let mut last = at(from);
            let mut time = from;
            while time < to {
                time += quarter;
                let now = at(time);
                let here = format!("group {group} at {time:.5}");
                let sky = apart(sky_sun(&now), sky_sun(&last));
                assert!(sky < 0.04, "{here}: the sky's sun moved {sky} degrees");
                let light = apart(now.sun_dir, last.sun_dir);
                assert!(light < 0.04, "{here}: the light moved {light} degrees");
                for (what, a, b) in [
                    ("sun", now.sun_light, last.sun_light),
                    ("sky", now.sky_light, last.sky_light),
                    ("fog", now.fog, last.fog),
                ] {
                    let share = (luma(a) / luma(b) - 1.0).abs();
                    assert!(
                        share < 0.02,
                        "{here}: the {what}'s light changed by {share}"
                    );
                }
                last = now;
            }
        }
    }
}

/// The retail look keeps retail's colours, cut to whole bytes, under the same sun.
#[test]
fn the_retail_look_keeps_whole_byte_colours() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let (smooth, retail) = (
        SkyLight::at(&region, 0, 0.2234),
        SkyLight::at_retail(&region, 0, 0.2234),
    );
    assert_eq!(retail.sun_dir, smooth.sun_dir);
    let bytes = retail.sun / retail.sun_strength * 255.0;
    assert!(
        (bytes - bytes.round()).abs().max_element() < 1e-3,
        "{bytes}"
    );
    let cut = smooth.sun / smooth.sun_strength * 255.0 - bytes;
    assert!(
        cut.min_element() > -1e-3 && cut.max_element() < 1.0,
        "{cut}"
    );
}
