//! Far landmarks: a block's big statics and buildings drawn past the loaded square, at the level
//! their degrade chain reaches there, out to their coarsest level's distance.
//!
//! - **The choice** ([`Sizing::of`], [`Rule::choose`]) is by size and degrade alone: a static or
//!   a building whose bounding sphere is over [`LANDMARK_RADIUS`], or whose chain reaches past
//!   [`LANDMARK_REACH`]. With [`Rule::Buildings`] every building counts too. Foliage (an object
//!   the land's scenery uses ([`Scenery`]), or one mostly drawn in cut-out pictures ([`LEAFY`]))
//!   placed as a static is its far tree card, as the scenery's trees are.
//! - **The gather** ([`gather`]) reads a far block's landblock information on a planner; the
//!   stream places what it gives when the block comes in range and takes it out when it leaves.
//! - **The draw** is the object's own model alone (no rooms, lights, particles or collision),
//!   walking the same chain as the near draw, so nothing changes as the eye crosses the square's
//!   edge; or the card the near draw hands a pack tree to at the edge. A near level too small to
//!   see is left out for the level it stands in for ([`crate::scene::Scene::stands_in_for`]): what
//!   it holds the place of (a waterfall's falling water) is drawn in the loaded land alone. The
//!   lighting pass fogs it with the far terrain round it.

use glam::{Affine3A, Vec3};
use pyreal_assets::{Decode, GfxObj, GfxObjDegradeInfo, LandblockInfo, Scene, Surface};
use pyreal_codecs::surface::surface_type::BASE1_CLIPMAP;
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::DataId;
use pyreal_world_data::landblock::lbi_did;

use crate::asset::object::{object_affine, object_parts};

/// A bounding sphere past this, metres, makes a static a landmark.
pub const LANDMARK_RADIUS: f32 = 20.0;
/// A coarsest level drawn past this, metres, makes a static a landmark: about the loaded square's
/// edge at its default four blocks.
pub const LANDMARK_REACH: f32 = 800.0;
/// How far a landmark is drawn for each metre of its bounding sphere, where its chain does not
/// reach past [`LANDMARK_REACH`]: retail's chains end within a few hundred metres.
pub const SIZE_REACH: f32 = 120.0;

/// The share of an object's polygons drawn in cut-out pictures past which it is foliage: retail's
/// static-only pines are about half, its mesas' grass tops under two fifths.
pub const LEAFY: f32 = 0.45;

/// Which far statics are drawn past the loaded square.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rule {
    /// None, as retail.
    Off,
    /// The big ones alone.
    #[default]
    Landmarks,
    /// The big ones and every building.
    Buildings,
}

/// What the choice reads of an object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizing {
    /// Its near parts' bounding sphere, metres from its origin.
    pub radius: f32,
    /// How far its coarsest level is drawn, metres (infinite when its chain never ends; 0 when
    /// it has no chain).
    pub reach: f32,
    /// The share of its polygons drawn in cut-out pictures (leaves), 0 to 1.
    pub leafy: f32,
}

fn decode<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

/// How far graphics object `gfxobj`'s coarsest drawn level reaches: its last real entry's ideal
/// distance; infinite past `f32::MAX / 2`; 0 with no degrade record.
#[must_use]
pub fn chain_reach(store: &RetailDatStore, gfxobj: DataId) -> f32 {
    let Some(info) = decode::<GfxObj>(store, DbType::GfxObj, gfxobj)
        .and_then(|o| o.did_degrade)
        .and_then(|did| decode::<GfxObjDegradeInfo>(store, DbType::DegradeInfo, did))
    else {
        return 0.0;
    };
    let Some(last) = info.degrades.iter().rev().find(|e| e.gfxobj_id.0 != 0) else {
        return 0.0;
    };
    // A chain ending in nothing ends where its last real level gives way.
    let end = info
        .degrades
        .iter()
        .position(|e| e.gfxobj_id.0 == 0)
        .and_then(|k| k.checked_sub(1))
        .map_or(last.ideal_dist, |k| info.degrades[k].ideal_dist);
    if !end.is_finite() || end >= f32::MAX / 2.0 {
        f32::INFINITY
    } else {
        end
    }
}

impl Sizing {
    /// Object `id`'s (a setup or a graphics object) at scale one.
    #[must_use]
    pub fn of(store: &RetailDatStore, id: DataId) -> Self {
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        let mut reach = 0.0f32;
        let (mut polygons, mut cut) = (0usize, 0usize);
        for p in object_parts(store, id) {
            reach = reach.max(chain_reach(store, p.gfxobj));
            let Some(g) = decode::<GfxObj>(store, DbType::GfxObj, p.gfxobj) else {
                continue;
            };
            let clipped: Vec<bool> = g
                .surfaces
                .iter()
                .map(|&s| {
                    decode::<Surface>(store, DbType::Surface, s)
                        .is_some_and(|s| s.surface_type & BASE1_CLIPMAP != 0)
                })
                .collect();
            polygons += g.polygons.len();
            cut += g
                .polygons
                .iter()
                .filter(|q| clipped.get(usize::from(q.pos_surface)) == Some(&true))
                .count();
            for v in &g.vertex_array.vertices {
                let at = p.transform.transform_point3(Vec3::new(
                    v.position.x,
                    v.position.y,
                    v.position.z,
                ));
                lo = lo.min(at);
                hi = hi.max(at);
            }
        }
        let radius = if lo.x <= hi.x {
            ((hi - lo) * 0.5).length()
        } else {
            0.0
        };
        #[allow(clippy::cast_precision_loss)] // polygon counts
        let leafy = if polygons > 0 {
            cut as f32 / polygons as f32
        } else {
            0.0
        };
        Self {
            radius,
            reach,
            leafy,
        }
    }
}

impl Rule {
    /// How an object sized `s` is drawn past the square (a building when `building`; one the
    /// land's scenery uses when `scenery`), and how far, metres; `None` when it is not.
    ///
    /// - A chain reaching past [`LANDMARK_REACH`] is a landmark to its end, whatever it is.
    /// - Foliage (used by the scenery, or [`LEAFY`]) is its far tree card, out to the far trees'
    ///   reach.
    /// - Else a bounding sphere over [`LANDMARK_RADIUS`] (or, with [`Self::Buildings`], any
    ///   building) is a landmark out to [`SIZE_REACH`] metres a metre of it.
    #[must_use]
    pub fn choose(self, s: Sizing, building: bool, scenery: bool) -> Option<(Kind, f32)> {
        if self == Self::Off {
            None
        } else if s.reach > LANDMARK_REACH {
            Some((Kind::Model, s.reach))
        } else if !building && (scenery || s.leafy > LEAFY) {
            Some((Kind::Card, f32::INFINITY))
        } else if s.radius > LANDMARK_RADIUS || (building && self == Self::Buildings) {
            Some((Kind::Model, s.radius * SIZE_REACH))
        } else {
            None
        }
    }
}

/// How a landmark is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Its own model, walking its chain.
    Model,
    /// The art pack's far tree card for it, as the far trees are drawn; nothing without one.
    Card,
}

/// The objects the land's scenery uses: every object any scene record places.
#[derive(Debug, Clone, Default)]
pub struct Scenery(std::collections::HashSet<u32>);

impl Scenery {
    /// `store`'s.
    #[must_use]
    pub fn of(store: &RetailDatStore) -> Self {
        Self(
            store
                .ids_of(DbType::Scene)
                .iter()
                .filter_map(|&id| decode::<Scene>(store, DbType::Scene, id))
                .flat_map(|s| s.objects.into_iter().map(|o| o.obj_id.0))
                .collect(),
        )
    }

    /// Whether the scenery uses object `id`.
    #[must_use]
    pub fn uses(&self, id: DataId) -> bool {
        self.0.contains(&id.0)
    }
}

/// One landmark of a far block: what to place and where.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Landmark {
    pub id: DataId,
    /// In its block, metres from its south-west corner.
    pub at: Affine3A,
    /// How far it is drawn, metres.
    pub reach: f32,
    pub building: bool,
    pub kind: Kind,
}

/// Block `(bx, by)`'s landmarks under `rule`, its landblock information's statics then buildings,
/// leaving out what `scenery` uses, with `sizes` a memo of each object's [`Sizing`].
pub fn gather(
    store: &RetailDatStore,
    (bx, by): (i32, i32),
    rule: Rule,
    scenery: &Scenery,
    sizes: &mut std::collections::HashMap<u32, Sizing>,
) -> Vec<Landmark> {
    if rule == Rule::Off || !(0..=0xFE).contains(&bx) || !(0..=0xFE).contains(&by) {
        return Vec::new();
    }
    let id = u16::try_from((bx << 8) | by).unwrap_or(0);
    let Some(info) = decode::<LandblockInfo>(store, DbType::Lbi, lbi_did(id)) else {
        return Vec::new();
    };
    let objects = info.objects.iter().map(|o| (o.id, &o.frame, false));
    let buildings = info.buildings.iter().map(|b| (b.id, &b.frame, true));
    objects
        .chain(buildings)
        .filter_map(|(id, frame, building)| {
            let s = *sizes.entry(id.0).or_insert_with(|| Sizing::of(store, id));
            let (kind, reach) = rule.choose(s, building, scenery.uses(id))?;
            Some(Landmark {
                id,
                at: object_affine(frame, 1.0),
                reach,
                building,
                kind,
            })
        })
        .collect()
}

/// Whether landmark `m` is drawn `distance` metres from the eye with far terrain to `far` blocks
/// and far trees to `trees` metres: within its reach and the far terrain's, and a card within the
/// far trees'.
#[must_use]
pub fn seen(m: &Landmark, distance: f32, far: i32, trees: f32) -> bool {
    #[allow(clippy::cast_precision_loss)]
    let land = far as f32 * 192.0;
    let reach = match m.kind {
        Kind::Model => m.reach,
        Kind::Card => m.reach.min(trees),
    };
    distance <= reach.min(land)
}

/// How far the far trees reach round a square of `radius` blocks with far terrain to `far`,
/// metres from its centre block's middle, along a side.
#[must_use]
pub fn tree_reach(radius: i32, far: i32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let r = (radius + crate::world::far_tree_rings(radius, far)) as f32 * 192.0 + 96.0;
    r
}
