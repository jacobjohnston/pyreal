//! Land a world's region lays with snow's or ice's ground, as a server's winter does: it keeps
//! each terrain type's name and index and gives the type Snow's or Ice's picture in the texture
//! merge. Such a type is drawn as the snowy type whose picture it wears ([`wears`]), counts as
//! snowy for the weather ([`types_wearing`]), and the grass and the pack's cover thin out on it.
//! A region that gives no other type a snowy type's picture changes nothing.

use crate::world::Region;
use pyreal_primitives::DataId;

/// The words a snowy terrain type is named by.
const SNOWY: [&str; 2] = ["snow", "ice"];

/// Whether terrain type `terrain_type` is named by one of `words`.
fn named(region: &Region, terrain_type: u32, words: &[&str]) -> bool {
    region
        .terrain_types
        .get(terrain_type as usize)
        .is_some_and(|t| {
            let n = t.terrain_name.to_ascii_lowercase();
            words.iter().any(|w| n.contains(w))
        })
}

/// The picture the region's texture merge lays `terrain_type` with.
fn picture(region: &Region, terrain_type: u32) -> Option<DataId> {
    region
        .land_surf
        .tex_merge
        .as_ref()?
        .terrain_desc
        .iter()
        .find(|d| d.terrain_type == terrain_type)
        .map(|d| d.tex_gid)
}

/// The terrain type whose ground `terrain_type` wears: the first snowy type (named snow or ice)
/// the region lays with the same picture, where `terrain_type` is not snowy itself; else itself.
#[must_use]
pub fn wears(region: &Region, terrain_type: u32) -> u32 {
    if named(region, terrain_type, &SNOWY) {
        return terrain_type;
    }
    let Some(own) = picture(region, terrain_type) else {
        return terrain_type;
    };
    (0..region.terrain_types.len().min(32))
        .filter_map(|s| u32::try_from(s).ok())
        .find(|&s| named(region, s, &SNOWY) && picture(region, s) == Some(own))
        .unwrap_or(terrain_type)
}

/// The terrain types (bits 0 to 31) not named snowy that wear the ground of a type named by one
/// of `words` ([`wears`]).
#[must_use]
pub fn types_wearing(region: &Region, words: &[&str]) -> u32 {
    (0u32..)
        .zip(region.terrain_types.iter().take(32))
        .filter(|&(t, _)| {
            let w = wears(region, t);
            w != t && named(region, w, words)
        })
        .fold(0, |m, (t, _)| m | (1 << t))
}

/// The terrain types the region has made snowy: those wearing Snow's or Ice's ground.
#[must_use]
pub fn snowed_types(region: &Region) -> u32 {
    types_wearing(region, &SNOWY)
}

/// The land a winter snows over: every terrain type but the snowy ones, water, lava, roads and
/// obsidian, by their names.
#[must_use]
pub fn land_types(region: &Region) -> Vec<u32> {
    const KEPT: [&str; 7] = [
        "snow", "ice", "water", "volcano", "road", "obsidian", "lava",
    ];
    (0u32..)
        .zip(region.terrain_types.iter().take(32))
        .filter(|&(t, _)| !named(region, t, &KEPT))
        .map(|(t, _)| t)
        .collect()
}

/// Lays `types` with the first snow type's ground, those named rock (not sand) with the first ice
/// type's, keeping their names and indices, as a winter region does: for tests and engine-view.
pub fn lay_snow(region: &mut Region, types: &[u32]) {
    let first = |r: &Region, word: &str| {
        (0u32..)
            .zip(r.terrain_types.iter().take(32))
            .find(|&(t, _)| named(r, t, &[word]))
            .map(|(t, _)| t)
    };
    let (snow, ice) = (first(region, "snow"), first(region, "ice"));
    let Some(tm) = region.land_surf.tex_merge.as_mut() else {
        return;
    };
    let desc = |t: Option<u32>| {
        t.and_then(|t| {
            tm.terrain_desc
                .iter()
                .find(|d| d.terrain_type == t)
                .copied()
        })
    };
    let (snow, ice) = (desc(snow), desc(ice));
    let rock: Vec<bool> = types
        .iter()
        .map(|&t| {
            region
                .terrain_types
                .get(t as usize)
                .map(|n| n.terrain_name.to_ascii_lowercase())
                .is_some_and(|n| n.contains("rock") && !n.contains("sand"))
        })
        .collect();
    for (&t, rock) in types.iter().zip(rock) {
        let Some(mut worn) = (if rock { ice.or(snow) } else { snow }) else {
            continue;
        };
        worn.terrain_type = t;
        if let Some(d) = tm.terrain_desc.iter_mut().find(|d| d.terrain_type == t) {
            *d = worn;
        }
    }
}
