//! `@weather` carried out on the world (CD-039).
//!
//! The weather asked for is kept with the world. The sky reads it every frame to choose the kind
//! of day it is drawn as, and the Weather effect to choose whether that day's rain falls as rain
//! or as snow, and whether it storms. The calendar is never touched, so `reset` returns at once to
//! the day's own weather, and nothing is sent.

use pyreal_client_model::cmd::weather::{self, WeatherCommand};

/// The weather asked for, as the world keeps it and the scene reads it.
pub use pyreal_client_model::cmd::weather::Weather;

use crate::world_state::WorldState;

/// Carry out `command` on the world, and return the sentence that answers it.
pub fn apply(ws: &mut WorldState, command: WeatherCommand) -> String {
    if let WeatherCommand::Set(asked) = command {
        ws.weather = asked;
        // The land's light and the fog are read from the sky on their ticks. Make both due,
        // as a new world starts them, so the next frame draws the land under the new sky
        // rather than up to a light tick later.
        ws.next_tick = 0.0;
        ws.next_light_tick = 0.0;
    }
    weather::describe(ws.weather, days_own(ws))
}

/// The share of the calendar's rainy days this client draws as storms: one in this many.
pub const STORM_ONE_IN: u64 = 8;

/// What the day's own weather sends now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaysFall {
    Clear,
    Cloudy,
    Rain,
    /// Rain the roll made stormy.
    Storm,
    /// Snow from the day's group ([`pyreal_assets::region::DaySnow`]), inside its window.
    Snow(Snowfall),
}

pub use pyreal_assets::region::Snowfall;

/// The day's own weather now: rain on a rainy day (storm on one the roll made stormy), the
/// day's snow while it falls, cloudy on a cloudy day and clear on any other. A region with no
/// days draws no weather, which is clear.
#[must_use]
pub fn days_fall(ws: &WorldState) -> DaysFall {
    use pyreal_assets::region::DayKind;
    let snow = ws
        .clock
        .present_day_snow()
        .filter(|s| s.falls_at(ws.clock.present_time_of_day));
    match (ws.clock.present_day_name(), snow) {
        (Some(name), _) if DayKind::Rainy.names(name) => {
            if day_storms(ws.storm_seed, ws.clock.current_year, ws.clock.current_day) {
                DaysFall::Storm
            } else {
                DaysFall::Rain
            }
        }
        (_, Some(s)) => DaysFall::Snow(s.fall),
        (Some(name), None) if !DayKind::Clear.names(name) => DaysFall::Cloudy,
        _ => DaysFall::Clear,
    }
}

/// The day's own weather, as the answer names it ([`days_fall`]).
#[must_use]
pub fn days_own(ws: &WorldState) -> &'static str {
    match days_fall(ws) {
        DaysFall::Clear => "clear",
        DaysFall::Cloudy => "cloudy",
        DaysFall::Rain => "rain",
        DaysFall::Storm => "storm",
        DaysFall::Snow(Snowfall::Flurries) => "flurries",
        DaysFall::Snow(Snowfall::Snow) => "snow",
        DaysFall::Snow(Snowfall::Blizzard) => "blizzard",
    }
}

/// Whether the sky drawn now storms: asked for with `@weather storm`, the day's own rain rolled
/// into a storm, or the day's blizzard. Only this client rolls a storm; the server's day is a
/// rainy one.
#[must_use]
pub fn storms(ws: &WorldState) -> bool {
    match ws.weather {
        Weather::Storm => true,
        Weather::Auto => matches!(
            days_fall(ws),
            DaysFall::Storm | DaysFall::Snow(Snowfall::Blizzard)
        ),
        Weather::Clear | Weather::Rain | Weather::Snow => false,
    }
}

/// Whether this session's roll made the day's own rain a storm, which a report names so it
/// replays; a blizzard is the day's own and replays with its date.
#[must_use]
pub fn rolled_storm(ws: &WorldState) -> bool {
    ws.weather == Weather::Auto && days_fall(ws) == DaysFall::Storm
}

/// The roll for one rainy day: one in [`STORM_ONE_IN`], the same all day for one `seed`.
#[must_use]
pub fn day_storms(seed: u64, year: u32, day: u32) -> bool {
    let mut x = seed ^ (u64::from(year) << 32 | u64::from(day));
    // splitmix64's finish, so neighbouring days roll apart.
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    x.is_multiple_of(STORM_ONE_IN)
}

/// A salt for the storm roll that differs from one session to the next.
#[must_use]
pub fn session_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(0x0053_544f_524d);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_one_rainy_day_in_eight_storms_and_a_day_rolls_the_same_all_day() {
        for seed in [0, 1, 0xdead_beef, u64::MAX] {
            let stormy = (0..360 * 20)
                .filter(|d| day_storms(seed, d / 360, d % 360))
                .count();
            // 900 expected over twenty years of days.
            assert!((750..1050).contains(&stormy), "{seed:#x}: {stormy}");
            assert_eq!(day_storms(seed, 3, 40), day_storms(seed, 3, 40));
        }
        assert_ne!(
            (0..64).map(|d| day_storms(1, 0, d)).collect::<Vec<_>>(),
            (0..64).map(|d| day_storms(2, 0, d)).collect::<Vec<_>>(),
            "another session's salt storms on other days"
        );
    }

    fn retail_region() -> pyreal_assets::Region {
        let store = pyreal_dat::testing::open_store().unwrap_or_else(|| {
            panic!(
                "the retail region is this test's fixture and the dats are not under {} -- \
                 set PYREAL_TEST_DAT_DIR",
                pyreal_dat::testing::dat_dir().display()
            )
        });
        pyreal_world_data::landblock::load_region(&store).expect("the retail region decodes")
    }

    fn retail_world() -> WorldState {
        WorldState::new(&retail_region(), &crate::scene::SceneConfig::default())
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn weather_is_kept_with_the_world_and_the_land_is_relit_on_the_next_frame() {
        let mut ws = retail_world();
        let now = 1_234_567.0;
        ws.clock.use_time(now);
        let (year, day, hour) = (
            ws.clock.current_year,
            ws.clock.current_day,
            ws.clock.present_time_of_day,
        );
        assert_eq!(
            ws.weather,
            Weather::Auto,
            "a world starts with the day's own"
        );
        for asked in [
            Weather::Rain,
            Weather::Storm,
            Weather::Snow,
            Weather::Clear,
            Weather::Auto,
        ] {
            ws.next_tick = now + 0.8;
            ws.next_light_tick = now + 15.0;
            apply(&mut ws, WeatherCommand::Set(asked));
            assert_eq!(ws.weather, asked);
            assert!(
                ws.next_tick <= now && ws.next_light_tick <= now,
                "{asked:?}: the land is relit on the next frame, not a tick later"
            );
            // The calendar is the server's throughout: only the kind of day drawn changes.
            assert_eq!(
                (
                    ws.clock.current_year,
                    ws.clock.current_day,
                    ws.clock.present_time_of_day
                ),
                (year, day, hour),
                "{asked:?}"
            );
            assert!(!ws.clock.is_adjusted(), "{asked:?}");
        }
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn the_answer_names_the_days_own_weather_and_a_weather_set_here_as_forced() {
        let region = retail_region();
        let mut ws = WorldState::new(&region, &crate::scene::SceneConfig::default());
        let day_length = f64::from(region.game_time.day_length);
        // A day at a time through a year of the calendar, until a rainy day, a cloudy one and a
        // clear one have all been seen.
        let mut seen = [false; 3];
        for d in 0..360 {
            ws.clock.use_time(1_000_000.0 + f64::from(d) * day_length);
            let name = ws
                .clock
                .present_day_name()
                .expect("the shipped region names its days")
                .to_owned();
            let lower = name.to_ascii_lowercase();
            let (want, kind) = if lower.contains("rain") {
                let year = ws.clock.current_year;
                let day = ws.clock.current_day;
                let rolled = day_storms(ws.storm_seed, year, day);
                (if rolled { "storm" } else { "rain" }, 0)
            } else if lower.contains("cloud") {
                ("cloudy", 1)
            } else {
                ("clear", 2)
            };
            seen[kind] = true;
            for command in [WeatherCommand::Show, WeatherCommand::Set(Weather::Auto)] {
                assert_eq!(
                    apply(&mut ws, command),
                    format!("Current weather: {want}"),
                    "{name}"
                );
            }
            // Whatever the day, a weather set here is named as forced.
            for (asked, word) in [
                (Weather::Rain, "rain"),
                (Weather::Storm, "storm"),
                (Weather::Snow, "snow"),
                (Weather::Clear, "clear"),
            ] {
                assert_eq!(
                    apply(&mut ws, WeatherCommand::Set(asked)),
                    format!("Current weather: {word} (forced)"),
                    "{name}"
                );
                assert_eq!(
                    apply(&mut ws, WeatherCommand::Show),
                    format!("Current weather: {word} (forced)"),
                    "{name}"
                );
            }
            apply(&mut ws, WeatherCommand::Set(Weather::Auto));
            if seen.iter().all(|s| *s) {
                return;
            }
        }
        panic!("a year of days without rainy, cloudy and clear ones: {seen:?}");
    }

    /// A sky object of `gfx`, up from `begin` to `end` of the day (all day when they match).
    fn sky_object(gfx: u32, begin: f32, end: f32) -> pyreal_assets::region::SkyObject {
        pyreal_assets::region::SkyObject {
            begin_time: begin,
            end_time: end,
            begin_angle: 0.0,
            end_angle: 0.0,
            tex_velocity: (0.0, 0.0),
            default_gfx_object: pyreal_primitives::DataId(gfx),
            default_pes_object: pyreal_primitives::DataId(0),
            properties: 1,
        }
    }

    /// A region whose days are `days` (name and sky objects), a hundred seconds long.
    fn region_of(
        days: Vec<(&str, Vec<pyreal_assets::region::SkyObject>)>,
    ) -> pyreal_assets::Region {
        use pyreal_assets::region::{SkyDayPreset, SkyInfo, TimeOfDay};
        let mut region = pyreal_audio::testing::test_region();
        region.game_time.day_length = 100.0;
        region.game_time.days_per_year = 360;
        region.game_time.times_of_day = vec![TimeOfDay {
            begin: 0.0,
            is_night: 0,
            name: "Darktide".into(),
        }];
        region.sky_info = Some(SkyInfo {
            tick_size: 1.0,
            light_tick_size: 1.0,
            day_groups: days
                .into_iter()
                .map(|(name, sky_objects)| SkyDayPreset {
                    chance_of_occur: 1.0,
                    day_name: name.into(),
                    sky_objects,
                    sky_time: Vec::new(),
                })
                .collect(),
        });
        region
    }

    /// Sudden Season's snowfall setups, as `pyreal_world_data::sky_fall::snowfall` reads them.
    fn sudden_season_sky(id: pyreal_primitives::DataId) -> Option<Snowfall> {
        match id.0 {
            0x0200_FE01 => Some(Snowfall::Snow),
            0x0200_FE02 => Some(Snowfall::Flurries),
            0x0200_FE03 => Some(Snowfall::Blizzard),
            _ => None,
        }
    }

    /// AC1999's Sudden Season Region: the three Rainy days become Snowy, Snowy and Blizzard,
    /// each with its snowfall hung first in the sky, and Cloudy days snow lightly through 30 to
    /// 60% of the day.
    fn sudden_season() -> pyreal_assets::Region {
        let clouds = sky_object(0x0100_0002, 0.0, 0.0);
        region_of(vec![
            ("Sunny", vec![sky_object(0x0100_0001, 0.0, 0.0)]),
            (
                "Cloudy",
                vec![sky_object(0x0200_FE02, 0.3, 0.6), clouds.clone()],
            ),
            (
                "Snowy",
                vec![sky_object(0x0200_FE01, 0.0, 0.0), clouds.clone()],
            ),
            ("Clear", Vec::new()),
            (
                "Snowy",
                vec![sky_object(0x0200_FE01, 0.0, 0.0), clouds.clone()],
            ),
            ("Blizzard", vec![sky_object(0x0200_FE03, 0.0, 0.0), clouds]),
        ])
    }

    /// The day's own weather at each of three times of every day of a year, by the day's name
    /// and the time of day it falls at: what it is called, whether it storms, and whether that
    /// is this session's roll.
    fn year_of_weather(ws: &mut WorldState) -> Vec<(String, f32, &'static str, bool, bool)> {
        let mut out = Vec::new();
        for d in 0..360 {
            for f in [10.0, 45.0, 80.0] {
                ws.clock.use_time(f64::from(d) * 100.0 + f);
                let name = ws.clock.present_day_name().unwrap_or_default().to_owned();
                let time = ws.clock.present_time_of_day;
                out.push((name, time, days_own(ws), storms(ws), rolled_storm(ws)));
            }
        }
        out
    }

    #[test]
    fn snowy_and_blizzard_days_snow_and_cloudy_days_have_flurries_in_their_skys_window() {
        let region = sudden_season();
        let mut ws = WorldState::new(&region, &crate::scene::SceneConfig::default());
        ws.clock.see_sky_snow(
            region
                .sky_info
                .as_ref()
                .unwrap()
                .day_groups
                .iter()
                .map(|g| pyreal_assets::region::DaySnow::of(g, sudden_season_sky))
                .collect(),
        );
        let mut seen = std::collections::BTreeSet::new();
        for (name, time, own, storm, rolled) in year_of_weather(&mut ws) {
            let want = match name.as_str() {
                "Snowy" => "snow",
                "Blizzard" => "blizzard",
                "Cloudy" if 0.3 < time && time < 0.6 => "flurries",
                "Cloudy" => "cloudy",
                _ => "clear",
            };
            assert_eq!(own, want, "{name} at {time}");
            assert_eq!(storm, own == "blizzard", "{name}: only a blizzard storms");
            // The rolled storm is rain's alone: a report replays a blizzard by its date.
            assert!(!rolled, "{name}");
            seen.insert(want);
        }
        assert_eq!(
            seen.len(),
            5,
            "every kind of day comes round in a year: {seen:?}"
        );
    }

    #[test]
    fn without_the_sky_read_the_renamed_days_snow_by_name_and_cloudy_stays_cloudy() {
        let mut ws = WorldState::new(&sudden_season(), &crate::scene::SceneConfig::default());
        for (name, _, own, _, _) in year_of_weather(&mut ws) {
            let want = match name.as_str() {
                "Snowy" => "snow",
                "Blizzard" => "blizzard",
                "Cloudy" => "cloudy",
                _ => "clear",
            };
            assert_eq!(own, want, "{name}");
        }
    }

    #[test]
    fn the_shipped_day_names_keep_their_weather() {
        let mut ws = WorldState::new(
            &region_of(vec![
                ("Sunny", Vec::new()),
                ("Clear", Vec::new()),
                ("Cloudy", Vec::new()),
                ("Rainy", Vec::new()),
                ("Default", Vec::new()),
            ]),
            &crate::scene::SceneConfig::default(),
        );
        let mut seen = std::collections::BTreeSet::new();
        for (name, _, own, storm, rolled) in year_of_weather(&mut ws) {
            let want = match name.as_str() {
                "Rainy" if storm => "storm",
                "Rainy" => "rain",
                "Cloudy" => "cloudy",
                _ => "clear",
            };
            assert_eq!(own, want, "{name}");
            assert_eq!(rolled, want == "storm", "{name}");
            seen.insert(want);
        }
        assert_eq!(
            seen.len(),
            4,
            "rain, a storm, cloudy and clear in a year: {seen:?}"
        );
    }

    /// Each era's store: End of Retail, February 2005 and the 1999 launch.
    fn era_stores() -> [(&'static str, pyreal_dat::RetailDatStore); 3] {
        [
            ("End of Retail", pyreal_dat::testing::open_store_or_fail()),
            ("2005", pyreal_dat::testing::open_classic_store_or_fail()),
            ("1999", pyreal_dat::testing::open_launch_store_or_fail()),
        ]
    }

    /// The day's own weather at three times of each day of a year of `region`'s calendar: the
    /// day's name, the time and what it is called.
    fn era_year(
        region: &pyreal_assets::Region,
        ws: &mut WorldState,
    ) -> Vec<(String, f32, &'static str, bool)> {
        let day = f64::from(region.game_time.day_length);
        let mut out = Vec::new();
        for d in 0..360 {
            for f in [0.1, 0.45, 0.8] {
                ws.clock.use_time(1_000_000.0 + (f64::from(d) + f) * day);
                let name = ws.clock.present_day_name().unwrap_or_default().to_owned();
                out.push((name, ws.clock.present_time_of_day, days_own(ws), storms(ws)));
            }
        }
        out
    }

    // Oracle: each era's own Region, its days named Sunny, Clear, Cloudy and Rainy, read as
    // before snow days were added: rain (or the rolled storm) on a rainy day, cloudy on a cloudy
    // one, clear otherwise, with the sky's records read as a world entry reads them.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn every_eras_shipped_days_keep_their_weather() {
        for (set, store) in era_stores() {
            let store = std::sync::Arc::new(store);
            let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
            let mut ws = WorldState::new(&region, &crate::scene::SceneConfig::default());
            ws.clock
                .see_sky_snow(pyreal_world_data::sky_fall::day_snows(
                    &pyreal_world_data::anim_assets::DatAnimAssets::new(store.clone()),
                    &region,
                ));
            let mut seen = std::collections::BTreeSet::new();
            for (name, _, own, storm) in era_year(&region, &mut ws) {
                let lower = name.to_ascii_lowercase();
                let want = if lower.contains("rain") {
                    if storm {
                        "storm"
                    } else {
                        "rain"
                    }
                } else if lower.contains("cloud") {
                    "cloudy"
                } else {
                    "clear"
                };
                assert_eq!(own, want, "{set}: {name}");
                assert_eq!(storm, want == "storm", "{set}: {name}");
                seen.insert(want);
            }
            assert!(
                seen.contains("rain") && seen.contains("clear"),
                "{set}: {seen:?}"
            );
        }
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_winter_on_any_eras_calendar_snows_on_its_snowy_days() {
        use pyreal_assets::region::DaySnow;
        for (set, store) in era_stores() {
            let mut region = pyreal_world_data::landblock::load_region(&store).expect("the region");
            // A server's winter: rainy days renamed, the last a blizzard, each with its
            // snowfall first in the sky; cloudy days with flurries for 30 to 60% of the day.
            let groups = &mut region.sky_info.as_mut().expect("a sky").day_groups;
            let rainy: Vec<usize> = (0..groups.len())
                .filter(|&i| groups[i].day_name.contains("Rain"))
                .collect();
            for (k, &i) in rainy.iter().enumerate() {
                let blizzard = k + 1 == rainy.len();
                groups[i].day_name = if blizzard { "Blizzard" } else { "Snowy" }.into();
                let setup = if blizzard { 0x0200_FE03 } else { 0x0200_FE01 };
                groups[i].sky_objects.insert(0, sky_object(setup, 0.0, 0.0));
            }
            for g in groups.iter_mut().filter(|g| g.day_name == "Cloudy") {
                g.sky_objects.insert(0, sky_object(0x0200_FE02, 0.3, 0.6));
            }
            let mut ws = WorldState::new(&region, &crate::scene::SceneConfig::default());
            ws.clock.see_sky_snow(
                region
                    .sky_info
                    .as_ref()
                    .unwrap()
                    .day_groups
                    .iter()
                    .map(|g| DaySnow::of(g, sudden_season_sky))
                    .collect(),
            );
            let mut seen = std::collections::BTreeSet::new();
            for (name, time, own, storm) in era_year(&region, &mut ws) {
                let want = match name.as_str() {
                    "Snowy" => "snow",
                    "Blizzard" => "blizzard",
                    "Cloudy" if 0.3 < time && time < 0.6 => "flurries",
                    "Cloudy" => "cloudy",
                    _ => "clear",
                };
                assert_eq!(own, want, "{set}: {name} at {time}");
                assert_eq!(storm, want == "blizzard", "{set}: {name}");
                seen.insert(want);
            }
            assert!(
                ["snow", "blizzard", "flurries", "cloudy", "clear"]
                    .iter()
                    .all(|w| seen.contains(w)),
                "{set}: every kind of winter day comes round in a year: {seen:?}"
            );
        }
    }
}
