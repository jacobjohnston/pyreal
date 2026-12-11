//! What a day group's sky drops: snow from a sky object whose setup's script spawns falling
//! particle emitters, the way AC1999's Sudden Season Region hangs its snowfall in the sky. No
//! shipped region has one; their days snow only by name ([`pyreal_assets::region::DaySnow`]).

use pyreal_animation::data::{AnimAssets, ParticleEmitterInfo};
use pyreal_animation::HookKind;
use pyreal_assets::region::{DaySnow, Snowfall};
use pyreal_assets::Region;
use pyreal_primitives::DataId;

/// Particles a second, all of a setup's emitters together, under which its snow is flurries.
pub const FLURRY_RATE: f64 = 20.0;
/// Particles a second at and over which its snow is a blizzard.
pub const BLIZZARD_RATE: f64 = 130.0;
/// Sideways speed, metres a second, at and over which it is a blizzard however thin.
pub const BLIZZARD_WIND: f32 = 5.0;
/// How fast an emitter's particles must head down, metres a second, to count as falling.
const FALL_SPEED: f32 = 1.0;

/// The snow sky object `id` drops: a setup whose default script, or a particle script (a later
/// sky object's second slot), spawns endless emitters heading down, sorted by how many flakes a
/// second they make and how hard they blow. None for a graphics object, or one that drops
/// nothing.
#[must_use]
pub fn snowfall(assets: &dyn AnimAssets, id: DataId) -> Option<Snowfall> {
    let script = match id.0 >> 24 {
        0x02 => assets.script(assets.setup(id)?.default_script?)?,
        0x33 => assets.script(id)?,
        _ => return None,
    };
    let mut rate = 0.0;
    let mut wind = 0.0_f32;
    let mut falls = false;
    for step in &script.steps {
        let (HookKind::CreateParticle(h) | HookKind::CreateBlockingParticle(h)) = step.hook.kind
        else {
            continue;
        };
        let Some(e) = assets.emitter_info(h.emitter_info_id) else {
            continue;
        };
        let (down, sideways) = drift(&e);
        if e.total_particles > 0 || e.total_seconds > 0.0 || down > -FALL_SPEED {
            continue;
        }
        falls = true;
        if e.birthrate > 0.0 {
            rate += 1.0 / e.birthrate;
        }
        wind = wind.max(sideways);
    }
    let fall = if rate >= BLIZZARD_RATE || wind >= BLIZZARD_WIND {
        Snowfall::Blizzard
    } else if rate < FLURRY_RATE {
        Snowfall::Flurries
    } else {
        Snowfall::Snow
    };
    falls.then_some(fall)
}

/// An emitter's particles' speed at the most of each range: down (negative falls) and sideways.
fn drift(e: &ParticleEmitterInfo) -> (f32, f32) {
    let at = |f: fn(&pyreal_primitives::Vec3) -> f32| {
        f(&e.a) * e.max_a + f(&e.b) * e.max_b + f(&e.c) * e.max_c
    };
    let (x, y) = (at(|v| v.x), at(|v| v.y));
    (at(|v| v.z), pyreal_primitives::num::math::hypotf(x, y))
}

/// Each of `region`'s day groups' snow, in order, its sky read through `assets`.
#[must_use]
pub fn day_snows(assets: &dyn AnimAssets, region: &Region) -> Vec<Option<DaySnow>> {
    region
        .sky_info
        .as_ref()
        .map(|sky| {
            sky.day_groups
                .iter()
                .map(|g| DaySnow::of(g, |id| snowfall(assets, id)))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_animation::data::{MapAssets, PhysicsScriptData, ScriptStep, SetupData};
    use pyreal_animation::AnimHook;
    use pyreal_assets::region::{SkyDayPreset, SkyObject};
    use pyreal_primitives::records::HookCreateParticle;
    use pyreal_primitives::Vec3;
    use std::sync::Arc;

    /// A sky setup `setup` whose script makes four emitters of `velocity`, a particle every
    /// `seconds` each, as AC1999's Sudden Season snowfalls are built.
    fn sky_snow(assets: &mut MapAssets, setup: u32, velocity: Vec3, seconds: f64) {
        let (script, emitter) = (
            0x3300_0000 | (setup & 0xFFFF),
            0x3200_0000 | (setup & 0xFFFF),
        );
        assets.emitters.insert(
            emitter,
            Arc::new(ParticleEmitterInfo {
                birthrate: seconds,
                a: velocity,
                min_a: 0.7,
                max_a: 1.3,
                b: Vec3::ZERO,
                c: Vec3::ZERO,
                ..ParticleEmitterInfo::default()
            }),
        );
        let hook = |emitter_id| AnimHook {
            direction: 0,
            kind: HookKind::CreateParticle(HookCreateParticle {
                emitter_info_id: DataId(emitter),
                part_index: 0,
                offset: Default::default(),
                emitter_id,
            }),
        };
        assets.scripts.insert(
            script,
            Arc::new(PhysicsScriptData {
                steps: (0..4)
                    .map(|i| ScriptStep {
                        start_time: 0.0,
                        hook: hook(i),
                    })
                    .collect(),
                length: 0.0,
            }),
        );
        assets.setups.insert(
            setup,
            Arc::new(SetupData {
                default_script: Some(DataId(script)),
                ..SetupData::default()
            }),
        );
    }

    /// Sudden Season's three snowfalls: steady snow, flurries and a blizzard.
    const SNOW: u32 = 0x0200_FE01;
    const FLURRIES: u32 = 0x0200_FE02;
    const BLIZZARD: u32 = 0x0200_FE03;

    fn sudden_season() -> MapAssets {
        let mut assets = MapAssets::default();
        sky_snow(&mut assets, SNOW, Vec3::new(0.3, -0.8, -3.0), 0.08);
        sky_snow(&mut assets, FLURRIES, Vec3::new(0.2, -0.5, -2.0), 0.5);
        sky_snow(&mut assets, BLIZZARD, Vec3::new(9.0, -3.0, -7.0), 0.012);
        // Lightning: a setup whose sparks don't fall.
        sky_snow(&mut assets, 0x0200_0588, Vec3::new(0.0, 0.0, 4.0), 0.05);
        assets
    }

    fn object(gfx: u32, begin: f32, end: f32) -> SkyObject {
        SkyObject {
            begin_time: begin,
            end_time: end,
            begin_angle: 0.0,
            end_angle: 0.0,
            tex_velocity: (0.0, 0.0),
            default_gfx_object: DataId(gfx),
            default_pes_object: DataId(0),
            properties: 1,
        }
    }

    fn group(name: &str, objects: Vec<SkyObject>) -> SkyDayPreset {
        SkyDayPreset {
            chance_of_occur: 1.0,
            day_name: name.into(),
            sky_objects: objects,
            sky_time: Vec::new(),
        }
    }

    #[test]
    fn the_sudden_season_snowfall_setups_are_read_as_snow_flurries_and_a_blizzard() {
        let assets = sudden_season();
        let fall = |id| snowfall(&assets, DataId(id));
        assert_eq!(fall(SNOW), Some(Snowfall::Snow));
        assert_eq!(fall(FLURRIES), Some(Snowfall::Flurries));
        assert_eq!(fall(BLIZZARD), Some(Snowfall::Blizzard));
        assert_eq!(fall(0x0200_0588), None, "sparks that rise are no snow");
        assert_eq!(fall(0x0100_1642), None, "a graphics object drops nothing");
        assert_eq!(
            fall(0x0200_0001),
            None,
            "a setup the files lack drops nothing"
        );
    }

    #[test]
    fn the_renamed_groups_and_cloudy_days_snow_from_their_sky() {
        let assets = sudden_season();
        let snow = |g: &SkyDayPreset| DaySnow::of(g, |id| snowfall(&assets, id));
        // The migration hangs the snowfall first and keeps the clouds after it.
        let snowy = group(
            "Snowy",
            vec![object(SNOW, 0.0, 0.0), object(0x0100_0001, 0.0, 0.0)],
        );
        let blizzard = group("Blizzard", vec![object(BLIZZARD, 0.0, 0.0)]);
        let cloudy = group(
            "Cloudy",
            vec![object(FLURRIES, 0.3, 0.6), object(0x0100_0002, 0.0, 0.0)],
        );
        assert_eq!(
            snow(&snowy),
            Some(DaySnow {
                fall: Snowfall::Snow,
                window: None
            })
        );
        assert_eq!(
            snow(&blizzard),
            Some(DaySnow {
                fall: Snowfall::Blizzard,
                window: None
            })
        );
        let flurries = snow(&cloudy).expect("a cloudy day with a snowfall in its sky snows");
        assert_eq!(flurries.fall, Snowfall::Flurries);
        assert_eq!(flurries.window, Some((0.3, 0.6)));
        for (time, falls) in [
            (0.1, false),
            (0.3, false),
            (0.45, true),
            (0.6, false),
            (0.9, false),
        ] {
            assert_eq!(flurries.falls_at(time), falls, "{time}");
        }
        assert!(snow(&snowy).is_some_and(|s| s.falls_at(0.0) && s.falls_at(0.99)));
    }

    #[test]
    fn a_later_sky_objects_particle_script_snows_too() {
        let assets = sudden_season();
        // The particle-script slot of a later sky object, with no graphics: BLIZZARD's script.
        let mut o = object(0, 0.25, 0.75);
        o.default_pes_object = DataId(0x3300_0000 | (BLIZZARD & 0xFFFF));
        let snow = DaySnow::of(&group("Overcast", vec![o]), |id| snowfall(&assets, id));
        assert_eq!(
            snow,
            Some(DaySnow {
                fall: Snowfall::Blizzard,
                window: Some((0.25, 0.75))
            })
        );
        assert_eq!(snowfall(&assets, DataId(0x3300_FE01)), Some(Snowfall::Snow));
    }

    #[test]
    fn a_sky_that_holds_no_snowfall_snows_by_its_name_alone() {
        let assets = sudden_season();
        let snow = |name: &str| {
            DaySnow::of(&group(name, vec![object(0x0100_0001, 0.0, 0.0)]), |id| {
                snowfall(&assets, id)
            })
            .map(|s| (s.fall, s.window))
        };
        assert_eq!(snow("Snowy"), Some((Snowfall::Snow, None)));
        assert_eq!(snow("Blizzard"), Some((Snowfall::Blizzard, None)));
        assert_eq!(snow("Flurries"), Some((Snowfall::Flurries, None)));
        for shipped in ["Sunny", "Clear", "Cloudy", "Rainy", "Default"] {
            assert_eq!(snow(shipped), None, "{shipped}");
        }
        // Rain is rain, whatever its sky holds.
        let rainy = group("Rainy", vec![object(SNOW, 0.0, 0.0)]);
        assert_eq!(DaySnow::of(&rainy, |id| snowfall(&assets, id)), None);
    }

    // Oracle: the three shipped regions, whose days are named Sunny, Clear, Cloudy and Rainy and
    // whose skies hang graphics objects and (End of Retail's) particle scripts, none a snowfall.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn no_shipped_region_snows_on_any_day() {
        let sets = [
            ("End of Retail", pyreal_dat::testing::open_store_or_fail()),
            ("2005", pyreal_dat::testing::open_classic_store_or_fail()),
            ("1999", pyreal_dat::testing::open_launch_store_or_fail()),
        ];
        for (set, store) in sets {
            let store = Arc::new(store);
            let region = crate::landblock::load_region(&store).expect("the region decodes");
            let assets = crate::anim_assets::DatAnimAssets::new(store.clone());
            let groups = &region.sky_info.as_ref().expect("a sky").day_groups;
            let snows = day_snows(&assets, &region);
            assert_eq!(snows.len(), groups.len(), "{set}");
            for (g, snow) in groups.iter().zip(&snows) {
                assert_eq!(*snow, None, "{set}: {}", g.day_name);
                // Rainy days too: neither a graphics object nor a particle script falls as snow.
                for o in &g.sky_objects {
                    for id in [o.default_gfx_object, o.default_pes_object] {
                        assert_eq!(
                            snowfall(&assets, id),
                            None,
                            "{set}: {} {:08X}",
                            g.day_name,
                            id.0
                        );
                    }
                }
            }
        }
    }

    /// An era's own assets with a server's winter records laid over them.
    struct Winter<'a> {
        era: &'a dyn AnimAssets,
        winter: MapAssets,
    }

    impl AnimAssets for Winter<'_> {
        fn motion_table(&self, id: DataId) -> Option<Arc<pyreal_animation::data::MotionTableData>> {
            self.era.motion_table(id)
        }
        fn animation(&self, id: DataId) -> Option<Arc<pyreal_animation::data::AnimationData>> {
            self.era.animation(id)
        }
        fn setup(&self, id: DataId) -> Option<Arc<SetupData>> {
            self.winter.setup(id).or_else(|| self.era.setup(id))
        }
        fn script(&self, id: DataId) -> Option<Arc<PhysicsScriptData>> {
            self.winter.script(id).or_else(|| self.era.script(id))
        }
        fn script_table(
            &self,
            id: DataId,
        ) -> Option<Arc<pyreal_animation::data::PhysicsScriptTableData>> {
            self.era.script_table(id)
        }
        fn emitter_info(&self, id: DataId) -> Option<Arc<ParticleEmitterInfo>> {
            self.winter
                .emitter_info(id)
                .or_else(|| self.era.emitter_info(id))
        }
        fn degrade_info(&self, id: DataId) -> Option<Arc<pyreal_animation::data::DegradeInfo>> {
            self.era.degrade_info(id)
        }
    }

    /// A falling emitter all three eras ship (a fall of drifting flakes), the template a server
    /// clones its snowfall from.
    const TEMPLATE: u32 = 0x3200_018D;

    /// The winter a server pushes to an era's world, built from `era`'s own falling emitter:
    /// snow, flurries and a blizzard as setups with scripts of four emitters each.
    fn winter_records(era: &dyn AnimAssets) -> MapAssets {
        let template = era
            .emitter_info(DataId(TEMPLATE))
            .expect("every era ships the template emitter");
        let mut winter = MapAssets::default();
        for (setup, seconds, sideways) in [
            (0x0200_FF01, 0.08, 0.3),
            (0x0200_FF02, 0.5, 0.2),
            (0x0200_FF03, 0.012, 9.0),
        ] {
            assert!(
                era.setup(DataId(setup)).is_none(),
                "{setup:08X} is free in the era"
            );
            sky_snow(&mut winter, setup, Vec3::new(sideways, 0.0, -3.0), seconds);
            // The clone keeps the era's flake and its looks; only its fall and rate are tuned.
            let id = 0x3200_0000 | (setup & 0xFFFF);
            let e = winter.emitters[&id].clone();
            winter.emitters.insert(
                id,
                Arc::new(ParticleEmitterInfo {
                    birthrate: e.birthrate,
                    a: e.a,
                    min_a: e.min_a,
                    max_a: e.max_a,
                    b: Vec3::ZERO,
                    c: Vec3::ZERO,
                    ..*template
                }),
            );
        }
        winter
    }

    /// How a day group should snow, and in what window.
    type Wanted = (Snowfall, Option<(f32, f32)>);

    /// `region` made wintry as a server would: its rainy days renamed Snowy and the last
    /// Blizzard, each with its snowfall hung first in its sky (in the particle-script slot when
    /// `pes`), and its cloudy days given flurries for 30 to 60% of the day. Returns the names
    /// each day group should snow as.
    fn make_winter(region: &mut Region, pes: bool) -> Vec<Option<Wanted>> {
        let groups = &mut region.sky_info.as_mut().expect("a sky").day_groups;
        let rainy: Vec<usize> = (0..groups.len())
            .filter(|&i| groups[i].day_name.contains("Rain"))
            .collect();
        assert!(rainy.len() >= 2, "rainy days to rename");
        let hang = |g: &mut SkyDayPreset, setup: u32, window: (f32, f32)| {
            let mut o = object(setup, window.0, window.1);
            if pes {
                // A later sky object carries a particle script: the setup's own.
                o.default_pes_object = DataId(0x3300_0000 | (setup & 0xFFFF));
                o.default_gfx_object = DataId(0);
            }
            g.sky_objects.insert(0, o);
        };
        let mut want = vec![None; groups.len()];
        for (k, &i) in rainy.iter().enumerate() {
            let blizzard = k + 1 == rainy.len();
            let g = &mut groups[i];
            g.day_name = if blizzard { "Blizzard" } else { "Snowy" }.into();
            hang(
                g,
                if blizzard { 0x0200_FF03 } else { 0x0200_FF01 },
                (0.0, 0.0),
            );
            want[i] = Some((
                if blizzard {
                    Snowfall::Blizzard
                } else {
                    Snowfall::Snow
                },
                None,
            ));
        }
        for (i, g) in groups.iter_mut().enumerate() {
            if g.day_name == "Cloudy" {
                hang(g, 0x0200_FF02, (0.3, 0.6));
                want[i] = Some((Snowfall::Flurries, Some((0.3, 0.6))));
            }
        }
        want
    }

    // Oracle: each era's own Region and template emitter; the winter laid over them is this
    // test's, as a server's winter push would build it.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_winter_pushed_to_any_era_snows_from_its_sky() {
        let sets = [
            (
                "End of Retail",
                pyreal_dat::testing::open_store_or_fail(),
                true,
            ),
            (
                "End of Retail",
                pyreal_dat::testing::open_store_or_fail(),
                false,
            ),
            (
                "2005",
                pyreal_dat::testing::open_classic_store_or_fail(),
                false,
            ),
            (
                "1999",
                pyreal_dat::testing::open_launch_store_or_fail(),
                false,
            ),
        ];
        for (set, store, pes) in sets {
            let store = Arc::new(store);
            let era = crate::anim_assets::DatAnimAssets::new(store.clone());
            let assets = Winter {
                era: &era,
                winter: winter_records(&era),
            };
            let mut region = crate::landblock::load_region(&store).expect("the region decodes");
            let want = make_winter(&mut region, pes);
            let got: Vec<_> = day_snows(&assets, &region)
                .into_iter()
                .map(|s| s.map(|s| (s.fall, s.window)))
                .collect();
            assert_eq!(got, want, "{set} (particle-script slot: {pes})");
            assert!(
                want.iter()
                    .any(|w| matches!(w, Some((Snowfall::Flurries, _)))),
                "{set}"
            );
            // By name alone, with none of the winter records, the renamed days still snow.
            let named: Vec<_> = day_snows(&era, &region)
                .into_iter()
                .map(|s| s.map(|s| s.fall))
                .collect();
            let by_name: Vec<_> = want
                .iter()
                .map(|w| w.and_then(|(f, window)| window.is_none().then_some(f)))
                .collect();
            assert_eq!(named, by_name, "{set}");
        }
    }
}
