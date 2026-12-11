//! Land a world's region lays with snow's or ice's ground ([`pyreal_engine::snowed`]), in each
//! era's region.

use pyreal_dat::RetailDatStore;
use pyreal_engine::{snowed, weather};
use pyreal_world_data::landblock::{load_region, HARDWARE_REGION, PYREAL_REGION};

/// Opens one dat set's store.
type Open = fn() -> RetailDatStore;

/// Each era's dat set.
const ERAS: [(&str, Open); 3] = [
    ("End of Retail", pyreal_dat::testing::open_store_or_fail),
    (
        "February 2005",
        pyreal_dat::testing::open_classic_store_or_fail,
    ),
    (
        "October 1999",
        pyreal_dat::testing::open_launch_store_or_fail,
    ),
];

fn named(region: &pyreal_assets::Region, name: &str) -> u32 {
    let k = region
        .terrain_types
        .iter()
        .position(|t| t.terrain_name.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("terrain type {name}"));
    u32::try_from(k).expect("a type index")
}

/// Each era's own region snows over nothing, so its land draws and settles as before.
#[test]
fn no_retail_region_snows_over_its_land() {
    for (era, open) in ERAS {
        let store = open();
        let region = load_region(&store).expect("the region");
        // The ground's record: before Throne of Destiny the 3D card's, after it the one region.
        let id = if era == "End of Retail" {
            PYREAL_REGION
        } else {
            HARDWARE_REGION
        };
        assert_eq!(region.id, id, "{era}");
        assert!(
            region.land_surf.tex_merge.is_some(),
            "{era}: a texture merge"
        );
        assert_eq!(
            (named(&region, "Snow"), named(&region, "Ice")),
            (15, 2),
            "{era}"
        );
        for t in 0..33 {
            assert_eq!(
                snowed::wears(&region, t),
                t,
                "{era}: type {t} wears its own ground"
            );
        }
        assert_eq!(snowed::snowed_types(&region), 0, "{era}");
    }
}

/// The types whose picture a winter region changed from the era's own and made a snowy type's.
fn changed_to_snow(base: &pyreal_assets::Region, winter: &pyreal_assets::Region) -> u32 {
    let picture = |r: &pyreal_assets::Region, t: u32| {
        r.land_surf.tex_merge.as_ref().and_then(|tm| {
            tm.terrain_desc
                .iter()
                .find(|d| d.terrain_type == t)
                .map(|d| d.tex_gid)
        })
    };
    let snowy = weather::snowy_types(base);
    (0u32..32)
        .filter(|&t| {
            picture(winter, t) != picture(base, t)
                && (0..32).any(|s| snowy & 1 << s != 0 && picture(winter, s) == picture(winter, t))
        })
        .fold(0, |m, t| m | 1 << t)
}

/// Over each era's region, a winter that lays its land with Snow's ground, and its rock with
/// Ice's, makes that land snowy: Grassland soft snow, BarrenRock hard ice, rock-strewn sand snow,
/// the water and obsidian as they were. The land made snowy is just the land whose picture the
/// winter changed from the era's own to a snowy type's.
#[test]
fn a_winter_region_makes_each_eras_land_snowy() {
    for (era, open) in ERAS {
        let base = load_region(&open()).expect("the region");
        let mut region = base.clone();
        let before = (weather::snowy_types(&base), weather::soft_types(&base));
        let land = snowed::land_types(&region);
        snowed::lay_snow(&mut region, &land);
        let (snow, ice) = (named(&region, "Snow"), named(&region, "Ice"));
        let (grass, rock) = (named(&region, "Grassland"), named(&region, "BarrenRock"));
        let sand = named(&region, "sand-rockStrewn");
        assert_eq!(snowed::wears(&region, grass), snow, "{era}");
        assert_eq!(snowed::wears(&region, rock), ice, "{era}");
        assert_eq!(
            snowed::wears(&region, sand),
            snow,
            "{era}: rock-strewn sand is snow"
        );
        let (snowy, soft) = (weather::snowy_types(&region), weather::soft_types(&region));
        assert_ne!(snowy & 1 << grass, 0, "{era}: Grassland is snowy");
        assert_ne!(soft & 1 << grass, 0, "{era}: Grassland takes prints");
        assert_ne!(snowy & 1 << rock, 0, "{era}: BarrenRock is snowy");
        assert_eq!(
            soft & 1 << rock,
            0,
            "{era}: BarrenRock is ice, which takes none"
        );
        for name in ["WaterRunning", "ObsidianPlain"] {
            let t = named(&region, name);
            assert_eq!(
                snowed::wears(&region, t),
                t,
                "{era}: {name} keeps its ground"
            );
            assert_eq!(snowy & 1 << t, before.0 & 1 << t, "{era}: {name}");
        }
        let made = snowed::snowed_types(&region);
        assert_eq!(made, changed_to_snow(&base, &region), "{era}");
        assert_eq!(snowy, before.0 | made, "{era}");
        assert_eq!(
            soft & !before.1,
            made & !(1 << rock | 1 << 13 | 1 << 14),
            "{era}"
        );
        assert_eq!(made.count_ones() as usize, land.len(), "{era}");
    }
}
