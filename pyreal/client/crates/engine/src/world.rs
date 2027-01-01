//! The dats into the engine: textures, materials and meshes loaded once each and cached by id,
//! and an area of landblocks (ground, statics, buildings and their rooms, dungeons, and scenery)
//! placed around a centre block.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use glam::{Affine3A, Vec3};
pub use pyreal_assets::Region;
use pyreal_assets::{CellLandblock, Decode, GfxObj, LandblockInfo, Scene as SceneRecord, Surface};
use pyreal_codecs::surface::surface_type as st;
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::DataId;
use pyreal_terrain::consts::{CELL_SIZE, ROAD_TERRAIN_TYPE};
use pyreal_terrain::land::merge::get_terrain_tex;
use pyreal_terrain::land::mesh::height_table;
use pyreal_terrain::land::water::drawn_words;
use pyreal_terrain::scenery::{generate_scenery, outside_cell_index, SceneryEnv, WithinBlockShape};
use pyreal_world_data::env_cells::{DecodedCell, EnvCellLoader};
use pyreal_world_data::landblock::{landblock_did, lbi_did};

#[cfg(feature = "natural-edges")]
use crate::asset::corners;
use crate::asset::material::{
    describe_surface, flags, KindTable, MaterialDesc, MaterialOverrides, MaterialRecord,
    NoOverrides, PackMaps, SurfaceKind, TextureKey, WATER_GROUNDS,
};
use crate::asset::mesh::cell_mesh;
use crate::asset::mesh::{gfxobj_mesh, Sides};
use crate::asset::object::{
    degrade_chain, frame_affine, near_mode, object_affine, object_parts, object_parts_scrolled,
};
use crate::asset::texture::{PaletteSwap, TexturePixels, TextureSource};
use crate::cells::{Cell, Portal, Volume, OUTSIDE};
use crate::eye_glow::EyeLight;
use crate::materials::MadeTexture;
use crate::models_ahead::ModelsAhead;
use crate::pack::{EnginePack, PackOverrides};
#[cfg(feature = "natural-edges")]
use crate::rounding::{RoomCorners, Rounding, Shell};
use crate::scene::{Instance, MeshId, PipelineKind};
use crate::terrain::{build_ring_block, GroundTextures};
use crate::Engine;
use pyreal_assets::fingerprint::Fingerprint;

/// A material by surface, sidedness, palette variant, the picture put in place of its own,
/// whether it is a shadow's smoke, whether it is polished metal ([`crate::spell_blade`]) and
/// how its eyes glow ([`crate::eye_glow`]).
type MaterialKey = (
    u32,
    bool,
    Option<PaletteSwap>,
    Option<u32>,
    bool,
    bool,
    Option<[u32; 2]>,
    Option<EyeLight>,
);
/// A surface made of a pack matter: the surface, its palette swap and picture, and the matter.
type MadeOfKey = (u32, Option<PaletteSwap>, Option<u32>, usize);

/// How a part is dressed: pictures put in place of others (an object description's texture
/// changes, by original texture), the palette its palette-indexed pictures are drawn in, whether
/// it is drawn as a shadow's smoke, the pack matter it is made of (its place in the pack's
/// matters, [`AssetLoader::matter_for`]), and how its pictures scroll ([`Dress::scrolling`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Dress {
    pub textures: Vec<(DataId, DataId)>,
    pub palette: Option<PaletteSwap>,
    pub smoke: bool,
    pub matter: Option<usize>,
    /// The bits of its pictures' repeats a second across and down.
    pub scroll: Option<[u32; 2]>,
    /// How its eyes glow, if they do ([`crate::eye_glow::lights`]).
    pub eyes: Option<EyeLight>,
}

impl Dress {
    /// A part's surface overrides as the animation code left them: its texture changes, and its
    /// shift palette with its sub-palette ranges (in the wire's units).
    #[must_use]
    pub fn of(overrides: Option<&pyreal_animation::parts::SurfaceOverrides>) -> Self {
        let Some(o) = overrides else {
            return Self::default();
        };
        let palette = o.shift_palette.map(|base| PaletteSwap {
            base,
            ranges: o
                .subpalettes
                .iter()
                .map(|r| (r.palette_set, r.offset, r.length))
                .collect(),
            wire: true,
        });
        Self {
            textures: o.texture_maps.clone(),
            palette,
            smoke: false,
            matter: None,
            scroll: None,
            eyes: None,
        }
    }

    /// A part's dress with its pictures scrolling `scroll` repeats a second (its setup's default
    /// script's texture velocity, [`crate::asset::object::script_scroll`]).
    #[must_use]
    pub fn scrolling(scroll: Option<[f32; 2]>) -> Self {
        Self {
            scroll: scroll.map(|s| s.map(f32::to_bits)),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn is_plain(&self) -> bool {
        self.textures.is_empty()
            && self.palette.is_none()
            && !self.smoke
            && self.matter.is_none()
            && self.scroll.is_none()
            && self.eyes.is_none()
    }
}

/// The palettes a picture is drawn in, which a pack material may be for alone: those a palette
/// swap's ranges lay over it (a look's, so `true`), else the swap's base, else the picture's own.
fn drawn_in(
    store: &RetailDatStore,
    swap: Option<&PaletteSwap>,
    texture: Option<DataId>,
) -> (Vec<DataId>, bool) {
    match swap {
        Some(s) if !s.ranges.is_empty() => (s.ranges.iter().map(|r| r.0).collect(), true),
        Some(s) => (vec![s.base], false),
        None => (
            texture
                .and_then(|t| TextureSource::new(store).own_palette(t))
                .into_iter()
                .collect(),
            false,
        ),
    }
}

/// What the loader has done, for the viewer's report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LoadStats {
    pub textures: usize,
    pub texture_failures: usize,
    pub materials: usize,
    pub meshes: usize,
    pub empty_meshes: usize,
    pub blocks: usize,
    pub statics: usize,
    pub buildings: usize,
    pub scenery: usize,
    pub instances: usize,
    /// Rooms placed, their furniture, and cells promised that would not load.
    pub cells: usize,
    pub cell_statics: usize,
    pub cell_failures: u64,
    /// Terrain cells with at least one room volume over them.
    pub cut_cells: usize,
    /// Objects drawn as the art pack's models, and their levels' meshes.
    pub pack_models: usize,
    pub pack_meshes: usize,
    /// Terrain types laid with the pack's ground.
    pub pack_grounds: usize,
    /// Retail surfaces drawn with one of the pack's materials.
    pub pack_surfaces: usize,
    /// Retail pictures and objects the pack has entries for, none made from this world's record
    /// of them (`docs/ERAS.md`), drawn as the world's files hold them.
    pub pack_unmatched: usize,
    /// Rooms drawn with a pack's model in place of some of their polygons (`[[variant.cell]]`).
    pub remade_cells: usize,
    /// Room slots drawn with End of Retail's picture beside an older world
    /// ([`crate::later_rooms`]).
    pub later_room_slots: usize,
    /// Parts of props drawn from End of Retail's files beside an older world
    /// ([`crate::later_models`]).
    pub later_model_parts: usize,
}

/// A mesh's stone's outside corners, to tell its makes apart (Natural Edges).
#[cfg(feature = "natural-edges")]
type CornerKey = Vec<corners::EdgeKey>;
#[cfg(not(feature = "natural-edges"))]
type CornerKey = ();

/// A room piece: its environment, cell structure, surfaces, End of Retail's surfaces in their
/// slots and whether those are tinted ([`AssetLoader::later_slots`]), its hidden surfaces and the
/// pack's local materials in its slots, the wear it takes (a dungeon's or a building's),
/// and its stone's outside corners.
type RoomKey = (
    u32,
    u16,
    Vec<u32>,
    Vec<u32>,
    bool,
    Vec<u32>,
    Vec<Option<usize>>,
    u32,
    CornerKey,
);
/// The world's surface, End of Retail's, two-sided, tinted.
type LaterMaterialKey = (u32, u32, bool, bool);
/// End of Retail's surface, two-sided, and its picture's tint.
type LaterModelKey = (u32, bool, Option<crate::later_rooms::FitKey>);

/// The caches between the dats and the engine: each texture, material and mesh is loaded once.
/// A material drawing a face or hair picture: plain until the picture's maps are made and a near
/// player draws it, plain again once none has for [`FACE_GRACE`].
#[derive(Debug, Clone)]
struct FaceMat {
    picture: DataId,
    full: MaterialDesc,
    plain: MaterialDesc,
    detailed: bool,
    /// When a near player last drew it, on the faces' clock.
    wanted: f64,
}

/// A picture's loaded maps: their texture slots (face map, edge map) and when last wanted.
#[derive(Debug, Clone, Copy)]
struct FaceMaps {
    slots: (u32, u32),
    wanted: f64,
}

/// A player head model shaped in full for the world: its mesh once made and dressed variants, and
/// when a near player last asked for it.
#[derive(Debug, Default)]
struct NearHead {
    base: Option<MeshId>,
    dressed: HashMap<Dress, Option<MeshId>>,
    wanted: f64,
}

/// How a player's head is drawn ([`AssetLoader::head_mesh`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeadLevel {
    /// As the dats make it (Detailed Faces off).
    Plain,
    /// Lightly rounded.
    Far,
    /// Shaped in full: its beard, brows, lips and eyes standing out.
    Near,
}

/// Within this many metres a player's head is shaped in full, once made; out past
/// [`HEAD_NEAR_OUT`] it goes back to the light one.
pub const HEAD_NEAR_IN: f32 = 6.0;
pub const HEAD_NEAR_OUT: f32 = 8.0;
/// Within this many metres a player's face and hair pictures are given their detail.
pub const FACE_REACH: f32 = 30.0;
/// How long, seconds, a face's detail is kept after the last near player drew it: a player who
/// steps away and back keeps theirs.
pub const FACE_GRACE: f64 = 45.0;
/// How long, seconds, a head shaped in full is kept after the last near player.
pub const HEAD_GRACE: f64 = 20.0;
/// The most made maps or heads taken onto the pools in one frame.
const FACE_TAKE: usize = 4;
/// Water faces of one part within this many metres of one another's height are one pool.
const WATER_STEP: f32 = 0.25;

/// `desc` (a face or hair picture's plain material) with picture `t`'s detail.
fn face_desc(desc: &MaterialDesc, t: DataId) -> MaterialDesc {
    let mut full = desc.clone();
    full.flags |= flags::FACE;
    full.face = Some([
        TextureKey::FaceMap { id: t },
        TextureKey::FaceEdges { id: t },
        TextureKey::FaceTile,
    ]);
    full
}

/// Face picture `t`'s description `full` lit by its eyes glowing in `colour`; an eye strip's
/// (`strip`) with their glow, and its plain one, `plain`, with it for a face drawn without its
/// detail (far off).
fn light_eyes(
    plain: &mut MaterialDesc,
    mut full: MaterialDesc,
    t: DataId,
    strip: bool,
    (light, colour): (EyeLight, [f32; 3]),
) -> MaterialDesc {
    full.eyes = Some((light, colour));
    if strip {
        let map = Some(TextureKey::EyeGlow { id: t, light });
        full.flags &= !flags::HAS_OCCLUSION;
        (full.glow_map, full.occlusion) = (None, map.clone());
        if plain.metal_map.is_none() && plain.clear_map.is_none() {
            (plain.glow_map, plain.emissive) = (map, light.far());
        }
    }
    full
}

pub struct AssetLoader {
    pub kinds: KindTable,
    overrides: Box<dyn MaterialOverrides>,
    /// The art pack, when one is drawn.
    pack: Option<Arc<EnginePack>>,
    /// Each pack model's near level, by retail id and look, and how the wind sways it.
    pack_meshes: HashMap<(u32, usize), Option<(MeshId, u32)>>,
    /// The `pack_meshes` keys whose model came from a pack other than the built-in one.
    pack_added: std::collections::HashSet<(u32, usize)>,
    /// The least scale a server's object is drawn at, by retail id and look, where its model
    /// names one.
    pack_least: HashMap<(u32, usize), f32>,
    /// Each pack body's materials, by its place in the pack, made once for every object.
    // ORDER-OK: looked up by place.
    skin_draws: HashMap<usize, Vec<Option<(u32, PipelineKind)>>>,
    /// The first material row of each pack vista laid so far ([`crate::vista::rows`]).
    vista_rows: HashMap<u32, u32>,
    /// The fingerprint of each world picture and object the pack was asked about, by id, and of
    /// each end-of-retail ground picture an older world lays ([`LaterGround`]) apart from those.
    prints: Mutex<HashMap<(u32, bool), Option<Fingerprint>>>,
    /// Each surface's ground in the pack ([`Self::ground_of`]).
    // ORDER-OK: looked up by surface.
    grounds: Mutex<HashMap<u32, Option<u8>>>,
    /// Each part's near mesh ([`crate::asset::object::near_mesh`]).
    // ORDER-OK: looked up by part.
    nears: HashMap<u32, Option<DataId>>,
    /// Parts read and shaped on worker threads ([`Self::parts_ready`]).
    ahead: ModelsAhead,
    /// End of retail's ground beside an older world, read once.
    later_ground: Option<Option<Arc<LaterGround>>>,
    /// End of Retail's rooms beside an older world, opened the first time a room is placed.
    later_rooms: Option<Option<crate::later_rooms::LaterRooms>>,
    /// Room surfaces drawn with End of Retail's picture: the world's surface, End of Retail's,
    /// two-sided, tinted.
    later_materials: HashMap<LaterMaterialKey, Option<(u32, u32)>>,
    /// Room surfaces drawn with the pack's local material: the surface, the material, two-sided.
    // ORDER-OK: looked up by key, never iterated.
    local_materials: HashMap<(u32, usize, bool), Option<(u32, u32)>>,
    /// End of Retail's props beside an older world, opened the first time one is placed.
    later_models: Option<Option<crate::later_models::LaterModels>>,
    /// Their meshes and materials, apart from the world's: the eras number surfaces differently
    /// and repainted some pictures under the same ids.
    /// Meshes by End of Retail's graphics object and the prop whose tints they take (`0` for
    /// none).
    later_model_meshes: HashMap<(u32, u32), Option<MeshId>>,
    later_model_materials: HashMap<LaterModelKey, Option<(u32, u32)>>,
    /// Where a pack model's level of pictures takes over from its last level of shape: its
    /// shape's own end where it has one, else this many times where that level began; zero
    /// keeps the shape to the horizon.
    pub cards_from: f32,
    /// Each pack model's level of pictures, by retail id, for the far trees.
    pack_cards: HashMap<(u32, usize), Option<MeshId>>,
    /// Each pack model that wakes in its pieces, by the same key ([`AssetLoader::pack_waking`]).
    pack_wakings: HashMap<(u32, usize), Option<crate::waking::WakingMeshes>>,
    /// Each terrain type's pack ground (picture slot, metres a repeat), when the pack has one.
    pack_grounds: HashMap<u32, Option<(u32, f32)>>,
    /// Each placed or server object's setup's basin water faces ([`crate::fountains::pool_faces`])
    /// and where its streams meet them ([`crate::fountains::spills`]), read once.
    // ORDER-OK: looked up by setup, never iterated.
    pool_faces: HashMap<u32, crate::fountains::Pools>,
    /// Each placed object's level faces of the pack's water ground, in its own space: each one's
    /// box (corners at its height), read once ([`Self::water_faces`]).
    // ORDER-OK: looked up by object, never iterated.
    water_faces: HashMap<u32, Vec<(Vec3, Vec3)>>,
    /// Each placed object's upward faces the pack names as land grounds, in its own space, and
    /// their terrain types, read once ([`Self::ground_faces`]).
    // ORDER-OK: looked up by object, never iterated.
    ground_faces: HashMap<u32, Vec<([Vec3; 3], u8)>>,
    /// The forges and fire pits of the room whose objects are being placed, each where
    /// ([`crate::flames::firebox_of`]); none outdoors, where a body of fire shows faintly by day
    /// and darkens the night round it as the eye adjusts to it.
    fireboxes: Vec<(u32, Affine3A)>,
    /// Each terrain type's ground colour (linear) once its picture is laid, for the cover's tint.
    ground_colours: [Option<[f32; 3]>; crate::cover::GROUND_TYPES],
    // ORDER-OK: these caches are looked up by key and never iterated.
    textures: HashMap<TextureKey, Option<u32>>,
    materials: HashMap<MaterialKey, Option<(u32, u32)>>,
    made_of: HashMap<MadeOfKey, Option<(u32, u32)>>,
    meshes: HashMap<u32, Option<MeshId>>,
    /// Graphics objects' meshes made while `wearing`: a building's shell, its stain marked.
    worn_meshes: HashMap<(u32, CornerKey), Option<MeshId>>,
    /// The corners of the building's shell being placed now ([`Rounding::shells`]).
    #[cfg(feature = "natural-edges")]
    shell: Shell,
    /// The Wear Patterns mark (`asset::mesh::WEAR_*`) of what is being placed now, 0 for none.
    wearing: u32,
    /// Dressed variants of a graphics object's mesh, by the object, the part model its shading
    /// is for (0 for none) and the dress.
    dressed: HashMap<(u32, u32, Dress), Option<MeshId>>,
    /// A graphics object's mesh worn in place of a part model, shaded where it keeps the part's
    /// own surfaces; `None` where nothing is shaded.
    shaded: HashMap<(u32, u32), Option<MeshId>>,
    /// A player's head as drawn beyond arm's length (crate::face_detail::far_head), plain and dressed.
    far_heads: HashMap<(u64, Dress), Option<MeshId>>,
    /// A player's head drawn plain (Detailed Faces off), dressed.
    plain_heads: HashMap<(u64, Dress), Option<MeshId>>,
    /// The skin a head model worn over a part model keeps (a hair style's or a hood's), shaded
    /// inside what covers it; empty where it keeps none or all. By head key.
    head_keeps: HashMap<u64, Vec<DataId>>,
    /// Player heads shaped in full for the world's near players, made off the frame.
    near_heads: HashMap<u64, NearHead>,
    /// The meshes drawn as a head near (shaped in full), whose next level is the far head.
    near_meshes: std::collections::HashSet<u32>,
    /// Face and hair pictures' detail made off the frame ([`crate::faces`]).
    faces: crate::faces::FaceWork,
    /// The materials drawing a face or hair picture, by index.
    face_mats: HashMap<u32, FaceMat>,
    /// The pictures whose maps are loaded, by picture.
    face_maps: HashMap<u32, FaceMaps>,
    /// The face pictures no maps can be made of.
    face_mapless: std::collections::HashSet<u32>,
    /// The faces' clock, seconds since the loader was made, and when it last let detail go.
    face_clock: (std::time::Instant, f64, f64),
    /// Faces given their detail on the frame (an offline view, where nothing waits), or off it.
    pub faces_now: bool,
    /// A Whirling Blade drawn as polished metal ([`crate::spell_blade`]).
    pub polish: bool,
    /// A ring spell's band drawn as a smooth curve ([`crate::spell_ring::round_band`]).
    pub round_rings: bool,
    /// The fireplaces retail leaves cold lit ([`crate::flames::LIT_HEARTHS`]).
    pub lit_hearths: bool,
    /// Whether stone's outside corners are found, to be drawn round ([`Self::round_corners`]).
    #[cfg(feature = "natural-edges")]
    round_corners: bool,
    /// What finds them, with a pack.
    #[cfg(feature = "natural-edges")]
    rounding: Option<Arc<Rounding>>,
    /// The world as far as retail drew it: objects on the blocks within [`RETAIL_OBJECT_BLOCKS`]
    /// alone, the rest bare ground on its coarser detail rings ([`load_area_smoothed`]), and each
    /// model's levels to their farthest switch, gone where they end in nothing.
    pub retail_reach: bool,
    /// A part's near mesh dressed: its pictures' mean linear luminance and their weight.
    lumas: HashMap<(u32, Dress), Option<(f32, f32)>>,
    /// Each loaded mesh's sub-meshes, which a variant draws with other materials.
    submeshes: HashMap<u32, Vec<crate::asset::mesh::SubMesh>>,
    /// A pack mesh's sub-meshes, the plain retail surface each draws where bound to one, and
    /// its own draws, for [`Self::pack_dressed`].
    #[allow(clippy::type_complexity)]
    pack_skins: HashMap<
        u32,
        (
            Vec<crate::asset::mesh::SubMesh>,
            Vec<Option<DataId>>,
            Vec<Option<(u32, PipelineKind)>>,
        ),
    >,
    /// [`Self::pack_dressed`]'s variants, by pack mesh and dress.
    pack_dressed: HashMap<(u32, Dress), Option<MeshId>>,
    /// The triangle each leaf picture's cards are drawn as.
    leaf_cards: crate::leaf_cards::Triangles,
    /// Whether a picture is palette-indexed, which a palette variant can change.
    palettised: HashMap<u32, bool>,
    /// Whether a setup is mostly the pack's clear crystal ([`Self::clear_body`]).
    clear_bodies: HashMap<u32, bool>,
    /// Each room piece's mesh by its surfaces and End of Retail's in their slots (beside an older
    /// world), and whether those are tinted.
    cell_meshes: HashMap<RoomKey, Option<MeshId>>,
    /// Meshes whose degrade levels are linked.
    linked: std::collections::HashSet<u32>,
    /// The static instances placed since this was last taken ([`Self::take_placed`]), so a
    /// block's can be taken out again.
    placed: Vec<u32>,
    /// Pictures decoded ahead by the land's planners.
    pub prefetch: Arc<Prefetch>,
    /// Pictures decoded on worker threads for objects dressed with [`Self::defer_pictures`].
    pictures: Pictures,
    terrain_material: Option<u32>,
    next_object: u32,
    /// Each object id's lamps.
    pub lamps: crate::lamps::LampCache,
    /// The cobweb cards' pictures and silk.
    webs: crate::webs::Weaver,
    /// Each cobweb mesh's other webs, by graphics object and variant ([`Self::web_variant`]).
    // ORDER-OK: looked up by key, never iterated in an order that matters.
    web_variants: HashMap<(u32, u32), Option<MeshId>>,
    pub stats: LoadStats,
    /// Today by the computer's own clock, year, month and day, for the pack's dated stand-ins;
    /// none draws none of them.
    pub today: Option<(i32, u8, u8)>,
    /// The terrain types whose ground is snow or ice ([`crate::weather::snowy_types`]), for the
    /// pack's bare-land looks; none draws none of them.
    pub snowy_types: Option<u32>,
    /// Dressed variants made so far, which the stream frees after when over its budget.
    pub dressed_made: u64,
}

impl std::fmt::Debug for AssetLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssetLoader")
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl Default for AssetLoader {
    fn default() -> Self {
        Self::new(Box::new(NoOverrides))
    }
}

fn decode<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

/// Where a pack model's level of pictures takes over: this many times where its last level of
/// shape began.
pub const CARDS_FROM: f32 = 1.0;
/// The solid shape a model's distant shadows are cast from: a level for the shadows alone that cuts
/// nothing out. The old levels of shape a baked card left for the shadows are none.
fn shadow_shape(model: &pyreal_art_pack::PackModel) -> Option<&crate::pack::PackLod> {
    model.lods.iter().find(|l| {
        l.shadows_only
            && !l.primitives.is_empty()
            && l.primitives
                .iter()
                .all(|p| p.material.alpha_cutoff.is_none())
    })
}

/// The least distance a level of shape is taken to begin at, metres a metre of scale; the card
/// is drawn from the level this leaves last ([`pyreal_art_pack::cards::CARD_LEAST`]).
const CARD_LEAST: f32 = pyreal_art_pack::cards::CARD_LEAST;
/// A mesh variant bit: a player's head as drawn beyond arm's length.
const FAR_HEAD: u32 = 1 << 31;
/// A mesh variant bit: a player's head as the dats make it.
const PLAIN_HEAD: u32 = 1 << 30;

/// The pipeline a material draws with.
#[must_use]
/// Surface `surface` of part `part` of retail object `id`: a setup's part, or a graphics object,
/// which is its own one part.
fn retail_surface_of(
    store: &RetailDatStore,
    id: DataId,
    part: u16,
    surface: u16,
) -> Option<DataId> {
    let gfx = if id.0 >> 24 == 0x02 {
        decode::<pyreal_assets::Setup>(store, DbType::Setup, id)?
            .parts
            .get(usize::from(part))
            .copied()?
    } else if part == 0 {
        id
    } else {
        return None;
    };
    decode::<GfxObj>(store, DbType::GfxObj, gfx)?
        .surfaces
        .get(usize::from(surface))
        .copied()
}

pub fn pipeline_for(material_flags: u32, sides: Sides) -> PipelineKind {
    if material_flags & flags::ICE != 0 {
        PipelineKind::Ice
    } else if material_flags & flags::POOL != 0 {
        PipelineKind::Pool
    } else if material_flags & flags::ADDITIVE != 0 {
        PipelineKind::Additive
    } else if material_flags & flags::TRANSLUCENT != 0 {
        PipelineKind::Translucent
    } else if material_flags & flags::TERRAIN != 0 {
        PipelineKind::Terrain
    } else if sides == Sides::Both {
        PipelineKind::TwoSided
    } else {
        PipelineKind::Opaque
    }
}

impl AssetLoader {
    /// The bytes of the art pack's pictures loaded into `materials`.
    #[must_use]
    pub fn pack_texture_bytes(&self, materials: &crate::materials::MaterialTable) -> u64 {
        self.textures
            .iter()
            .filter(|(k, _)| matches!(k, TextureKey::Pack(_)))
            .filter_map(|(_, slot)| *slot)
            .map(|slot| materials.slot_bytes(slot))
            .sum()
    }

    /// A loader whose materials take `overrides`' maps where it has them.
    #[must_use]
    pub fn new(overrides: Box<dyn MaterialOverrides>) -> Self {
        Self {
            kinds: KindTable::default(),
            overrides,
            pack: None,
            pack_meshes: HashMap::new(),
            pack_added: std::collections::HashSet::new(),
            pack_least: HashMap::new(),
            skin_draws: HashMap::new(),
            vista_rows: HashMap::new(),
            cards_from: CARDS_FROM,
            pack_cards: HashMap::new(),
            pack_wakings: HashMap::new(),
            prints: Mutex::new(HashMap::new()),
            grounds: Mutex::new(HashMap::new()),
            nears: HashMap::new(),
            ahead: ModelsAhead::default(),
            later_ground: None,
            later_rooms: None,
            later_materials: HashMap::new(),
            local_materials: HashMap::new(),
            later_models: None,
            later_model_meshes: HashMap::new(),
            later_model_materials: HashMap::new(),
            pack_grounds: HashMap::new(),
            pool_faces: HashMap::new(),
            water_faces: HashMap::new(),
            ground_faces: HashMap::new(),
            fireboxes: Vec::new(),
            ground_colours: [None; crate::cover::GROUND_TYPES],
            textures: HashMap::new(),
            materials: HashMap::new(),
            made_of: HashMap::new(),
            meshes: HashMap::new(),
            worn_meshes: HashMap::new(),
            #[cfg(feature = "natural-edges")]
            shell: Shell::new(),
            wearing: 0,
            dressed: HashMap::new(),
            far_heads: HashMap::new(),
            plain_heads: HashMap::new(),
            head_keeps: HashMap::new(),
            near_heads: HashMap::new(),
            near_meshes: std::collections::HashSet::new(),
            faces: crate::faces::FaceWork::default(),
            face_mats: HashMap::new(),
            face_maps: HashMap::new(),
            face_mapless: std::collections::HashSet::new(),
            face_clock: (std::time::Instant::now(), 0.0, 0.0),
            faces_now: false,
            polish: true,
            round_rings: true,
            lit_hearths: true,
            #[cfg(feature = "natural-edges")]
            round_corners: false,
            #[cfg(feature = "natural-edges")]
            rounding: None,
            retail_reach: false,
            shaded: HashMap::new(),
            lumas: HashMap::new(),
            submeshes: HashMap::new(),
            pack_skins: HashMap::new(),
            pack_dressed: HashMap::new(),
            leaf_cards: HashMap::new(),
            palettised: HashMap::new(),
            clear_bodies: HashMap::new(),
            cell_meshes: HashMap::new(),
            linked: std::collections::HashSet::new(),
            placed: Vec::new(),
            prefetch: Arc::new(Prefetch::default()),
            pictures: Pictures::default(),
            dressed_made: 0,
            terrain_material: None,
            next_object: 0,
            lamps: crate::lamps::LampCache::default(),
            webs: crate::webs::Weaver::default(),
            web_variants: HashMap::new(),
            stats: LoadStats::default(),
            today: None,
            snowy_types: None,
        }
    }

    /// A loader drawing `pack`: its materials' maps on the retail surfaces they stand for, its
    /// models in place of the retail objects, and its ground.
    #[must_use]
    pub fn with_pack(pack: EnginePack) -> Self {
        let pack = Arc::new(pack);
        let mut loader = Self::new(Box::new(PackOverrides(Arc::clone(&pack.pack))));
        loader.prefetch = Arc::new(Prefetch::with_pack(&pack));
        loader.pack = Some(pack);
        loader
    }

    /// Forgets what was placed (the counts), keeping every mesh, picture and material loaded: for
    /// [`Engine::clear_world`].
    pub fn clear_world(&mut self) {
        self.placed.clear();
        self.lumas.clear();
        self.stats = LoadStats::default();
    }

    /// Forgets the meshes, materials and textures [`crate::evict`] freed, so they are loaded again
    /// when next asked for.
    pub fn forget(
        &mut self,
        meshes: &std::collections::HashSet<u32>,
        materials: &std::collections::HashSet<u32>,
        textures: &std::collections::HashSet<u32>,
    ) {
        let mesh_gone = |m: &Option<MeshId>| m.is_some_and(|m| meshes.contains(&m.0));
        // A freed part is made ahead again if it comes back.
        let loaded = &self.meshes;
        self.ahead.parts.retain(|_, made| {
            !made
                .iter()
                .flatten()
                .any(|g| loaded.get(g).is_some_and(mesh_gone))
        });
        self.meshes.retain(|_, m| !mesh_gone(m));
        self.worn_meshes.retain(|_, m| !mesh_gone(m));
        self.dressed.retain(|_, m| !mesh_gone(m));
        self.far_heads.retain(|_, m| !mesh_gone(m));
        self.plain_heads.retain(|_, m| !mesh_gone(m));
        self.near_heads
            .retain(|_, h| !h.base.is_some_and(|m| meshes.contains(&m.0)));
        for h in self.near_heads.values_mut() {
            h.dressed.retain(|_, m| !mesh_gone(m));
        }
        self.near_meshes.retain(|m| !meshes.contains(m));
        self.face_mats.retain(|m, _| !materials.contains(m));
        self.face_maps
            .retain(|_, f| !textures.contains(&f.slots.0) && !textures.contains(&f.slots.1));
        self.shaded.retain(|_, m| !mesh_gone(m));
        // A freed part's dressed brightness is worked out again if it comes back.
        let (meshes_kept, worn_kept) = (&self.meshes, &self.worn_meshes);
        self.lumas
            .retain(|(g, _), _| meshes_kept.contains_key(g) || worn_kept.keys().any(|k| k.0 == *g));
        self.cell_meshes.retain(|_, m| !mesh_gone(m));
        self.pack_cards.retain(|_, m| !mesh_gone(m));
        self.pack_wakings.retain(|_, w| {
            !w.as_ref()
                .is_some_and(|w| mesh_gone(&Some(w.still)) || w.pieces.iter().any(&mesh_gone))
        });
        self.web_variants.retain(|_, m| !mesh_gone(m));
        self.pack_meshes
            .retain(|_, m| !m.is_some_and(|(m, _)| meshes.contains(&m.0)));
        self.pack_skins.retain(|m, _| !meshes.contains(m));
        self.pack_dressed
            .retain(|(base, _), m| !meshes.contains(base) && !mesh_gone(m));
        self.submeshes.retain(|m, _| !meshes.contains(m));
        self.linked.retain(|m| !meshes.contains(m));
        let material_gone = |m: &Option<(u32, u32)>| m.is_some_and(|(m, _)| materials.contains(&m));
        self.materials.retain(|_, m| !material_gone(m));
        self.local_materials.retain(|_, m| !material_gone(m));
        self.made_of.retain(|_, m| !material_gone(m));
        self.later_materials.retain(|_, m| !material_gone(m));
        self.later_model_materials.retain(|_, m| !material_gone(m));
        self.later_model_meshes.retain(|_, m| !mesh_gone(m));
        self.skin_draws.retain(|_, d| {
            !d.iter()
                .any(|d| d.is_some_and(|(m, _)| materials.contains(&m)))
        });
        self.webs.forget(materials);
        self.textures.retain(|k, t| {
            let gone = t.is_some_and(|t| textures.contains(&t));
            match (gone, k) {
                (
                    true,
                    TextureKey::Dat {
                        id,
                        clip_map,
                        swap: None,
                    },
                ) => self.prefetch.forget(*id, *clip_map),
                (true, TextureKey::Pack(name)) => self.prefetch.note_pack(name, false),
                _ => {}
            }
            !gone
        });
        self.pack_grounds
            .retain(|_, g| !g.is_some_and(|(t, _)| textures.contains(&t)));
    }

    /// The static instances placed since the last call.
    pub fn take_placed(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.placed)
    }

    /// The object number the next placement takes.
    #[must_use]
    pub fn object_mark(&self) -> u32 {
        self.next_object
    }

    /// Places a static instance, kept for [`Self::take_placed`].
    fn add_instance(&mut self, engine: &mut Engine, instance: Instance) -> bool {
        match engine.scene.add_instance(instance) {
            Ok(id) => {
                self.placed.push(id);
                true
            }
            Err(_) => false,
        }
    }

    /// [`Self::with_pack`] for a pack already opened and shared.
    #[must_use]
    pub fn with_shared_pack(pack: Arc<EnginePack>) -> Self {
        let mut loader = Self::new(Box::new(PackOverrides(Arc::clone(&pack.pack))));
        loader.prefetch = Arc::new(Prefetch::with_pack(&pack));
        loader.pack = Some(pack);
        loader
    }

    /// Colour the ground as `coloring` says from the next land laid
    /// ([`crate::ground_tint::set_coloring`]), its cover's colours taken again; whether it changed.
    pub fn set_ground_coloring(&mut self, coloring: crate::ground_tint::GroundColoring) -> bool {
        if !crate::ground_tint::set_coloring(coloring) {
            return false;
        }
        self.ground_colours = [None; crate::cover::GROUND_TYPES];
        true
    }

    /// The art pack drawn, if any: its lights, moons and cover are read from here.
    #[must_use]
    pub fn pack(&self) -> Option<&EnginePack> {
        self.pack.as_deref()
    }

    /// The pack's body for an object built on `setup` (its record read from `store` for its
    /// fingerprint) whose look lays `palettes`, and its place in the pack.
    #[must_use]
    pub fn skin_for(
        &self,
        store: Option<&RetailDatStore>,
        setup: DataId,
        palettes: &[DataId],
        wcid: u32,
    ) -> Option<(usize, &pyreal_art_pack::PackSkin)> {
        let pack = &self.pack.as_ref()?.pack;
        let skin = pack.skin_for(setup, || self.print_of(store, setup), palettes, wcid)?;
        let at = pack.skins.iter().position(|k| std::ptr::eq(k, skin))?;
        Some((at, skin))
    }

    /// The pack matter an object of weenie class `wcid` built on `setup` is made of, by its place
    /// in the pack's matters.
    #[must_use]
    pub fn matter_for(&self, setup: DataId, wcid: u32) -> Option<usize> {
        self.pack.as_ref()?.pack.matter_for(setup, wcid)
    }

    /// Whether the pack keeps an object of weenie class `wcid` as it is, `launcher` when it has
    /// held a launcher.
    #[must_use]
    pub fn keeps(&self, wcid: u32, launcher: bool) -> bool {
        self.pack
            .as_ref()
            .is_some_and(|p| p.pack.keep.contains(&wcid) || (launcher && p.pack.keep_launchers))
    }

    /// A mesh of its own for one object's body, the pack's `skin`th, posed at rest with the
    /// pack's materials; pinned, so it stays until freed.
    pub fn skin_mesh(
        &mut self,
        engine: &mut Engine,
        skin: usize,
        store: Option<&RetailDatStore>,
    ) -> Option<MeshId> {
        let pack = Arc::clone(&self.pack.as_ref()?.pack);
        let body = pack.skins.get(skin)?;
        let model = &body.model;
        let globals = model.rig.globals(&model.rig.rest(), &[]);
        let mut posed = Vec::new();
        model.pose(&model.rig.joint_matrices(&globals), &mut posed);
        let mut mesh = crate::skin::rest_mesh(model, &posed);
        if mesh.indices.is_empty() {
            return None;
        }
        // Room for the limbs as they move.
        mesh.radius *= crate::skin::REACH;
        if !self.skin_draws.contains_key(&skin) {
            let lod = crate::pack::PackLod {
                distance: f32::INFINITY,
                primitives: model
                    .primitives
                    .iter()
                    .zip(&body.materials)
                    .map(|(p, m)| pyreal_art_pack::PackPrimitive {
                        vertices: Vec::new().into(),
                        indices: p.indices.to_vec().into(),
                        material: *m,
                        piece: None,
                    })
                    .collect(),
                views: None,
                shadows_only: false,
            };
            let mut draws = self.pack_materials(engine, &lod, &mesh, false);
            // A primitive drawn with the setup's own retail surface, made of what it says.
            if let Some(store) = store {
                let setup = decode::<pyreal_assets::Setup>(store, DbType::Setup, body.setup);
                for (k, p) in model.primitives.iter().enumerate() {
                    let Some(r) = p.material.retail else {
                        continue;
                    };
                    let surface = setup
                        .as_ref()
                        .and_then(|st| st.parts.get(usize::from(r.part)).copied())
                        .and_then(|g| decode::<GfxObj>(store, DbType::GfxObj, g))
                        .and_then(|g| g.surfaces.get(usize::from(r.surface)).copied());
                    let both = mesh
                        .submeshes
                        .get(k)
                        .is_some_and(|s| s.sides == Sides::Both);
                    let made =
                        surface.and_then(|sf| self.skin_surface(engine, store, sf, both, r.matter));
                    if let (Some((m, f)), Some(sub), Some(d)) =
                        (made, mesh.submeshes.get(k), draws.get_mut(k))
                    {
                        *d = Some((m, pipeline_for(f, sub.sides)));
                    }
                }
            }
            self.skin_draws.insert(skin, draws);
        }
        let draws = self.skin_draws.get(&skin)?;
        let id = engine
            .scene
            .add_mesh(&engine.gpu, &mesh, |k| draws.get(k).copied().flatten())
            .ok()?;
        engine.scene.pin(id);
        Some(id)
    }

    /// Pack picture `name`'s pixels: read ahead by the land's planners, or read now.
    /// Dresses what follows with its dat and pack pictures decoded on worker threads (`store`
    /// to read them from), each given its slot at once, sampling white until uploaded
    /// ([`Self::pump_pictures`]); `None` makes them here again. The slots an object waits for
    /// are taken with [`Self::take_ticket`].
    pub fn defer_pictures(&mut self, store: Option<Arc<RetailDatStore>>) {
        self.pictures.store = store;
    }

    /// The picture slots what was dressed since the last call waits for.
    pub fn take_ticket(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.pictures.ticket)
    }

    /// Whether picture `slot` is still being made off the frame.
    #[must_use]
    pub fn picture_waiting(&self, slot: u32) -> bool {
        self.pictures.slots.contains(&slot)
    }

    /// Pictures still being made off the frame.
    #[must_use]
    pub fn pictures_waiting(&self) -> usize {
        self.pictures.slots.len()
    }

    /// Uploads the pictures made off the frame that are ready, oldest asked first, until `budget`
    /// is spent; with none, waits for and uploads every one.
    pub fn pump_pictures(&mut self, engine: &mut Engine, budget: Option<std::time::Duration>) {
        if self.pictures.waiting.is_empty() {
            return;
        }
        let began = std::time::Instant::now();
        let mut kept = std::collections::VecDeque::new();
        let mut made = Vec::new();
        while let Some(w) = self.pictures.waiting.pop_front() {
            if budget.is_some_and(|b| began.elapsed() >= b) {
                kept.push_back(w);
                continue;
            }
            let picture = if budget.is_some() {
                match w.job.try_take() {
                    Ok(p) => p,
                    Err(job) => {
                        kept.push_back(WaitingPicture { job, ..w });
                        continue;
                    }
                }
            } else {
                w.job.wait()
            };
            made.extend(self.made_picture(w.slot, w.pack.as_deref(), picture));
        }
        self.pictures.waiting = kept;
        engine.materials.place_textures(&engine.gpu, made);
    }

    /// Waits for and uploads each of `slots` still being made off the frame.
    pub fn finish_pictures(&mut self, engine: &mut Engine, slots: &[u32]) {
        if !slots.iter().any(|s| self.pictures.slots.contains(s)) {
            return;
        }
        let mut kept = std::collections::VecDeque::new();
        let mut made = Vec::new();
        while let Some(w) = self.pictures.waiting.pop_front() {
            if slots.contains(&w.slot) {
                let picture = w.job.wait();
                made.extend(self.made_picture(w.slot, w.pack.as_deref(), picture));
            } else {
                kept.push_back(w);
            }
        }
        self.pictures.waiting = kept;
        engine.materials.place_textures(&engine.gpu, made);
    }

    /// A picture made off the frame, for its slot; one that could not be made stays white.
    fn made_picture(
        &mut self,
        slot: u32,
        pack: Option<&str>,
        picture: Option<MadeTexture>,
    ) -> Option<(u32, MadeTexture)> {
        self.pictures.slots.remove(&slot);
        match (&picture, pack) {
            (Some(_), Some(name)) => self.prefetch.note_pack(name, true),
            (Some(_), None) => {}
            (None, _) => self.stats.texture_failures += 1,
        }
        Some((slot, picture?))
    }

    /// A slot found made: while dressing off the frame, one still being made is waited for by
    /// the object; otherwise it is finished here, so nothing drawn samples it white.
    fn wait_or_ticket(&mut self, engine: &mut Engine, slot: Option<u32>) {
        let Some(s) = slot.filter(|s| self.pictures.slots.contains(s)) else {
            return;
        };
        if self.pictures.store.is_some() {
            self.pictures.ticket.push(s);
        } else {
            self.finish_pictures(engine, &[s]);
        }
    }

    /// While dressing off the frame, picture `key` (a dat or pack picture) given a slot now and
    /// its decoding queued on the workers; `None` for a key made here.
    fn defer_texture(&mut self, engine: &mut Engine, key: &TextureKey) -> Option<Option<u32>> {
        let store = self.pictures.store.clone()?;
        let prefetch = Arc::clone(&self.prefetch);
        let (pixels, pack): (PixelsJob, Option<String>) = match key {
            TextureKey::Dat { id, clip_map, swap } => {
                let (id, clip_map, swap) = (*id, *clip_map, swap.clone());
                if swap.is_none() {
                    self.prefetch.note(id, clip_map);
                }
                let job: PixelsJob = Box::new(move || {
                    swap.is_none()
                        .then(|| prefetch.take(id, clip_map))
                        .flatten()
                        .or_else(|| {
                            let src = TextureSource::new(&store);
                            let palette = swap.as_ref().and_then(|s| src.compose(s));
                            src.decode(id, clip_map, palette.as_ref())
                                .ok()
                                .map(Arc::new)
                        })
                });
                (job, None)
            }
            TextureKey::Pack(name) => {
                let pack = self.pack.clone();
                let n = name.clone();
                let job: PixelsJob = Box::new(move || {
                    prefetch
                        .take_pack(&n)
                        .or_else(|| pack.as_ref()?.pixels(&n).map(Arc::new))
                });
                (job, Some(name.clone()))
            }
            _ => return None,
        };
        let Ok(slot) = engine.materials.reserve_texture() else {
            self.stats.texture_failures += 1;
            return Some(None);
        };
        self.stats.textures += 1;
        let device = engine.gpu.device.clone();
        let job = self
            .pictures
            .jobs()
            .run(move || MadeTexture::new(&device, &*pixels()?));
        self.pictures
            .waiting
            .push_back(WaitingPicture { slot, job, pack });
        self.pictures.slots.insert(slot);
        self.pictures.ticket.push(slot);
        Some(Some(slot))
    }

    fn pack_pixels(&self, name: &str) -> Option<Arc<TexturePixels>> {
        self.prefetch
            .take_pack(name)
            .or_else(|| self.pack.as_ref()?.pixels(name).map(Arc::new))
    }

    /// The texture slot of the pack picture `key`, uploading it the first time.
    fn pack_texture(&mut self, engine: &mut Engine, key: &TextureKey) -> Option<u32> {
        if let Some(slot) = self.textures.get(key).copied() {
            self.wait_or_ticket(engine, slot);
            return slot;
        }
        if let Some(slot) = self.defer_texture(engine, key) {
            self.textures.insert(key.clone(), slot);
            return slot;
        }
        let slot = match key {
            TextureKey::Pack(name) => self.pack_pixels(name).and_then(|px| {
                let slot = engine.materials.add_texture(&engine.gpu, &px).ok();
                self.prefetch.note_pack(name, slot.is_some());
                slot
            }),
            TextureKey::Dat { .. }
            | TextureKey::ClassicGround { .. }
            | TextureKey::LaterGround { .. }
            | TextureKey::LaterPicture { .. }
            | TextureKey::FaceMap { .. }
            | TextureKey::FaceEdges { .. }
            | TextureKey::FaceTile
            | TextureKey::EyeGlow { .. }
            | TextureKey::LaterModel { .. } => None,
        };
        if slot.is_some() {
            self.stats.textures += 1;
        } else {
            self.stats.texture_failures += 1;
        }
        self.textures.insert(key.clone(), slot);
        slot
    }

    /// The texture slot of `key`, decoding and uploading it the first time. `None` when it will
    /// not decode (the material then drops that map).
    pub fn texture(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        key: &TextureKey,
    ) -> Option<u32> {
        if let Some(slot) = self.textures.get(key).copied() {
            self.wait_or_ticket(engine, slot);
            return slot;
        }
        if let Some(slot) = self.defer_texture(engine, key) {
            self.textures.insert(key.clone(), slot);
            return slot;
        }
        let slot = match key {
            TextureKey::Dat { id, clip_map, swap } => {
                let decoded = swap
                    .is_none()
                    .then(|| self.prefetch.take(*id, *clip_map))
                    .flatten();
                let pixels = decoded.or_else(|| {
                    let src = TextureSource::new(store);
                    let palette = swap.as_ref().and_then(|s| src.compose(s));
                    src.decode(*id, *clip_map, palette.as_ref())
                        .ok()
                        .map(Arc::new)
                });
                if swap.is_none() {
                    self.prefetch.note(*id, *clip_map);
                }
                pixels.and_then(|p| engine.materials.add_texture(&engine.gpu, &p).ok())
            }
            TextureKey::Pack(name) => self.pack_pixels(name).and_then(|px| {
                let slot = engine.materials.add_texture(&engine.gpu, &px).ok();
                self.prefetch.note_pack(name, slot.is_some());
                slot
            }),
            TextureKey::ClassicGround { id, terrain_type } => crate::ground_tint::tint_for(
                crate::ground_tint::GroundColoring::Classic,
                *terrain_type,
            )
            .and_then(|tint| {
                TextureSource::new(store)
                    .decode_with(*id, |w, h, bgra| {
                        crate::ground_tint::apply(tint, w, h, bgra)
                    })
                    .ok()
            })
            .and_then(|px| engine.materials.add_texture(&engine.gpu, &px).ok()),
            TextureKey::LaterGround { id } => TextureSource::new(store)
                .decode(*id, false, None)
                .ok()
                .and_then(|px| engine.materials.add_texture(&engine.gpu, &px).ok()),
            TextureKey::FaceMap { id } => crate::face_detail::face_map(store, *id)
                .and_then(|px| engine.materials.add_texture(&engine.gpu, &px).ok()),
            TextureKey::FaceEdges { id } => crate::face_detail::edge_map(store, *id)
                .and_then(|px| engine.materials.add_texture(&engine.gpu, &px).ok()),
            TextureKey::FaceTile => engine
                .materials
                .add_texture(&engine.gpu, &crate::face_detail::tile())
                .ok(),
            TextureKey::EyeGlow { id, light } => crate::eye_glow::glow_map(store, *id, *light)
                .and_then(|px| engine.materials.add_texture(&engine.gpu, &px).ok()),
            TextureKey::LaterPicture { id, fit } => TextureSource::new(store)
                .decode_with(*id, |_, _, bgra| {
                    if let Some(f) = fit {
                        crate::later_rooms::Fit::from_key(*f).apply(bgra);
                    }
                })
                .ok()
                .and_then(|px| engine.materials.add_texture(&engine.gpu, &px).ok()),
            TextureKey::LaterModel { id, clip_map, fit } => {
                let src = TextureSource::new(store);
                match fit {
                    Some(f) => src.decode_keyed_with(*id, *clip_map, |_, _, bgra| {
                        crate::later_rooms::Fit::from_key(*f).apply(bgra);
                    }),
                    None => src.decode(*id, *clip_map, None),
                }
                .ok()
                .and_then(|px| engine.materials.add_texture(&engine.gpu, &px).ok())
            }
        };
        if slot.is_some() {
            self.stats.textures += 1;
        } else {
            self.stats.texture_failures += 1;
        }
        self.textures.insert(key.clone(), slot);
        slot
    }

    /// The material of `surface` drawn `two_sided` or not, and its flags.
    pub fn material(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        surface: DataId,
        two_sided: bool,
    ) -> Option<(u32, u32)> {
        self.material_variant(engine, store, surface, two_sided, None)
    }

    /// [`Self::material`] with its picture drawn in the palette `swap` describes (a clothing or
    /// creature tint), each variant made once and cached by the swap.
    pub fn material_variant(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        surface: DataId,
        two_sided: bool,
        swap: Option<PaletteSwap>,
    ) -> Option<(u32, u32)> {
        self.material_with(
            engine, store, surface, two_sided, swap, None, false, false, None, None,
        )
    }

    /// [`Self::material`] dressed as `dress` says: the surface's original picture replaced where
    /// a texture change names it, and the palette applied where the picture it ends up with is
    /// palette-indexed (a DXT picture is the same in every palette, so it shares one material).
    pub fn material_dressed(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        surface: DataId,
        two_sided: bool,
        dress: &Dress,
    ) -> Option<(u32, u32)> {
        if dress.is_plain() {
            return self.material(engine, store, surface, two_sided);
        }
        let orig = self.surface_texture(store, surface);
        let texture = orig.and_then(|o| {
            dress
                .textures
                .iter()
                .find(|(old, _)| *old == o)
                .map(|(_, new)| *new)
        });
        let effective = texture.or(orig);
        let swap = dress
            .palette
            .clone()
            .filter(|_| effective.is_some_and(|t| self.is_palettised(store, t)));
        if let Some(k) = dress.matter {
            let key = (surface.0, swap.clone(), texture.map(|t| t.0), k);
            if let Some(m) = self.made_of.get(&key) {
                return *m;
            }
            let matter = self.pack.as_ref()?.pack.matters.get(k)?.matter;
            let made =
                self.surface_made_of(engine, store, surface, two_sided, swap, texture, matter);
            self.made_of.insert(key, made);
            return made;
        }
        self.material_with(
            engine,
            store,
            surface,
            two_sided,
            swap,
            texture,
            dress.smoke,
            false,
            dress.scroll,
            dress.eyes.filter(|_| {
                effective.is_some_and(|t| crate::face_detail::is_face_picture(store, t))
            }),
        )
    }

    /// Part `gfxobj`'s near mesh dressed as `dress`: the mean linear luminance of what its
    /// opaque surfaces show and their triangles, worked out once a dress.
    pub fn dress_luma(
        &mut self,
        store: &RetailDatStore,
        gfxobj: DataId,
        dress: &Dress,
    ) -> Option<(f32, f32)> {
        let key = (gfxobj.0, dress.clone());
        if let Some(l) = self.lumas.get(&key) {
            return *l;
        }
        let made = self.measure_luma(store, gfxobj, dress);
        self.lumas.insert(key, made);
        made
    }

    fn measure_luma(
        &mut self,
        store: &RetailDatStore,
        gfxobj: DataId,
        dress: &Dress,
    ) -> Option<(f32, f32)> {
        let near = crate::asset::object::near_mesh(store, gfxobj)?;
        let obj = decode::<GfxObj>(store, DbType::GfxObj, near)?;
        let mesh = gfxobj_mesh(&obj);
        let src = TextureSource::new(store);
        let (mut sum, mut weight) = (0.0f32, 0.0f32);
        for s in &mesh.submeshes {
            let Some(rec) = s
                .surface
                .and_then(|f| decode::<Surface>(store, DbType::Surface, f))
            else {
                continue;
            };
            let ty = rec.surface_type;
            if ty & (st::TRANSLUCENT | st::ADDITIVE | st::ALPHA | st::INVALPHA) != 0 {
                continue;
            }
            let rgb = if ty & (st::BASE1_IMAGE | st::BASE1_CLIPMAP) != 0 {
                let Some(orig) = rec.orig_texture_id else {
                    continue;
                };
                let texture = dress
                    .textures
                    .iter()
                    .find(|(old, _)| *old == orig)
                    .map_or(orig, |(_, new)| *new);
                let palette = dress
                    .palette
                    .as_ref()
                    .filter(|_| self.is_palettised(store, texture))
                    .and_then(|p| src.compose(p));
                let clip = ty & st::BASE1_CLIPMAP != 0;
                src.average_dressed(texture, clip, palette.as_ref()).ok()
            } else {
                rec.color_value.map(|argb| {
                    let [b, g, r, _] = argb.to_le_bytes();
                    [r, g, b].map(crate::asset::material::srgb_to_linear)
                })
            };
            let Some([r, g, b]) = rgb else { continue };
            #[allow(clippy::cast_precision_loss)]
            let w = (s.index_count / 3).max(1) as f32;
            sum += (0.2126 * r + 0.7152 * g + 0.0722 * b) * w;
            weight += w;
        }
        (weight > 0.0).then(|| (sum / weight, weight))
    }

    fn surface_texture(&self, store: &RetailDatStore, surface: DataId) -> Option<DataId> {
        decode::<Surface>(store, DbType::Surface, surface).and_then(|s| s.orig_texture_id)
    }

    /// Whether most of setup `id`'s seen surfaces are clear in the pack (`Matter::clear`).
    fn clear_body(&mut self, store: &RetailDatStore, id: DataId) -> bool {
        if let Some(&c) = self.clear_bodies.get(&id.0) {
            return c;
        }
        let (mut seen, mut clear) = (0u32, 0u32);
        if let Some(setup) = decode::<pyreal_assets::Setup>(store, DbType::Setup, id) {
            for gid in &setup.parts {
                let Some(gfx) = decode::<GfxObj>(store, DbType::GfxObj, *gid) else {
                    continue;
                };
                for s in &gfx.surfaces {
                    let Some(surf) = decode::<Surface>(store, DbType::Surface, *s) else {
                        continue;
                    };
                    if surf.translucency >= 1.0 {
                        continue;
                    }
                    seen += 1;
                    let maps = self.overrides.maps(*s, surf.orig_texture_id);
                    clear += u32::from(maps.matter.clear.is_some());
                }
            }
        }
        let c = seen > 0 && clear * 2 >= seen;
        self.clear_bodies.insert(id.0, c);
        c
    }

    fn is_palettised(&mut self, store: &RetailDatStore, texture: DataId) -> bool {
        *self
            .palettised
            .entry(texture.0)
            .or_insert_with(|| TextureSource::new(store).is_palettised(texture))
    }

    /// Finds stone's outside corners from here on, to be drawn round, or stops: what is loaded
    /// stays as it is.
    #[cfg(feature = "natural-edges")]
    pub fn set_round_corners(&mut self, on: bool) {
        self.round_corners = on;
        self.rounding = self
            .pack
            .as_ref()
            .filter(|_| on)
            .map(|p| Arc::new(Rounding::new(Arc::clone(&p.pack))));
    }

    #[cfg(feature = "natural-edges")]
    #[must_use]
    pub fn round_corners(&self) -> bool {
        self.round_corners
    }

    /// What finds stone's corners, for the [`Planner`]s of the blocks it places.
    #[cfg(feature = "natural-edges")]
    #[must_use]
    pub fn rounding(&self) -> Option<Arc<Rounding>> {
        self.rounding.clone()
    }

    /// The fingerprint of the world's picture or object `id`, worked out once; with no `store`,
    /// only one already worked out.
    pub(crate) fn print_of(
        &self,
        store: Option<&RetailDatStore>,
        id: DataId,
    ) -> Option<Fingerprint> {
        self.print_in(store, id, false)
    }

    /// [`Self::print_of`] for a picture of `store`, which is end of retail's files beside an older
    /// world when `later` ([`LaterGround`]): those hold other pictures under the world's ids.
    fn print_in(
        &self,
        store: Option<&RetailDatStore>,
        id: DataId,
        later: bool,
    ) -> Option<Fingerprint> {
        let mut prints = self
            .prints
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(p) = prints.get(&(id.0, later)) {
            return *p;
        }
        let store = store?;
        let print = pyreal_art_pack::fingerprint::of_record(store, id);
        prints.insert((id.0, later), print);
        print
    }

    /// End of retail's ground beside the older world `store`, read the first time it is asked for.
    fn later_ground(&mut self, store: &RetailDatStore) -> Option<Arc<LaterGround>> {
        self.later_ground
            .get_or_insert_with(|| LaterGround::of(store).map(Arc::new))
            .clone()
    }

    /// Whether the pack has entries for picture `texture` and none drew on `maps`.
    fn unmatched(&self, texture: Option<DataId>, maps: &PackMaps) -> bool {
        *maps == PackMaps::default()
            && texture.is_some_and(|t| {
                self.pack
                    .as_ref()
                    .is_some_and(|p| p.pack.material_of(t).is_some())
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn material_with(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        surface: DataId,
        two_sided: bool,
        swap: Option<PaletteSwap>,
        texture: Option<DataId>,
        smoke: bool,
        polished: bool,
        scroll: Option<[u32; 2]>,
        eyes: Option<EyeLight>,
    ) -> Option<(u32, u32)> {
        let key = (
            surface.0,
            two_sided,
            swap,
            texture.map(|t| t.0),
            smoke,
            polished,
            scroll,
            eyes,
        );
        if let Some(m) = self.materials.get(&key) {
            return *m;
        }
        let made = decode::<Surface>(store, DbType::Surface, surface).and_then(|mut s| {
            if texture.is_some() {
                s.orig_texture_id = texture;
            }
            let (palettes, laid) = drawn_in(store, key.2.as_ref(), s.orig_texture_id);
            let mut pack =
                self.overrides
                    .maps_for(surface, s.orig_texture_id, &palettes, laid, &|t| {
                        self.print_of(Some(store), t)
                    });
            if self.unmatched(s.orig_texture_id, &pack) {
                self.stats.pack_unmatched += 1;
            }
            if let Some(c) = crate::asset::material::untextured_colour(&s) {
                pack = self.overrides.solid_maps(surface, c);
            }
            if crate::asset::material::molten_dress(s.orig_texture_id, &palettes, &|t| {
                self.print_of(Some(store), t)
            }) {
                pack.kind = Some(SurfaceKind::Molten);
            }
            if crate::asset::material::is_ooze(&s, &|t| self.print_of(Some(store), t)) {
                pack.kind = Some(SurfaceKind::Ooze);
            }
            if crate::asset::material::is_lava_sheet(&s, &|t| self.print_of(Some(store), t)) {
                pack.kind = Some(SurfaceKind::Lava);
            }
            if key.2.is_some() && !pack.painted_for_palettes {
                // A tinted picture is the dat's; the pack's would lose the tint, unless painted for it.
                pack.base = None;
            }
            if pack != PackMaps::default() {
                self.stats.pack_surfaces += 1;
            }
            let mut desc = describe_surface(&s, two_sided, key.2.clone(), &self.kinds, pack);
            // A shadow's smoke is drawn sorted with the translucent; what already blends stays.
            if smoke && desc.flags & (flags::TRANSLUCENT | flags::ICE) == 0 {
                desc.flags |= flags::SMOKE | flags::TRANSLUCENT;
            }
            if polished {
                crate::spell_blade::polish(&mut desc);
            }
            desc.scroll = scroll.map(|s| s.map(f32::from_bits));
            // A player's face or hair picture, drawn opaque: the shader lays skin and hair over it
            // once its maps are made (at once for an offline view; off the frame in the world,
            // drawn plain meanwhile).
            let face = s
                .orig_texture_id
                .filter(|t| crate::face_detail::is_face_picture(store, *t))
                .and_then(|t| {
                    let blends =
                        flags::TRANSLUCENT | flags::ADDITIVE | flags::ALPHA | flags::CUTOUT;
                    (desc.flags & blends == 0 && desc.base.is_some())
                        .then(|| (t, face_desc(&desc, t)))
                });
            let glow = eyes.and_then(|light| {
                let c = crate::eye_glow::colour(store, s.orig_texture_id?, key.2.as_ref())?;
                Some((light, c))
            });
            let face = match (face, glow) {
                (Some((t, full)), Some(c)) => {
                    let strip = crate::face_detail::is_eye_strip(store, t);
                    Some((t, light_eyes(&mut desc, full, t, strip, c)))
                }
                (f, _) => f,
            };
            let Some((t, full)) = face else {
                return self.add_material(engine, store, &desc);
            };
            let on = crate::face_detail::enabled();
            if self.faces_now {
                return self.add_material(engine, store, if on { &full } else { &desc });
            }
            let ready = on && self.face_maps.contains_key(&t.0);
            let made = self.add_material(engine, store, if ready { &full } else { &desc });
            if let Some((index, _)) = made {
                let now = self.face_clock.1;
                self.face_mats.insert(
                    index,
                    FaceMat {
                        picture: t,
                        full,
                        plain: desc,
                        detailed: ready,
                        wanted: now,
                    },
                );
            }
            made
        });
        if let Some((index, _)) = made.filter(|_| key.6.is_some()) {
            engine.scene.mark_scrolling(index);
        }
        self.materials.insert(key, made);
        made
    }

    /// The retail `surface` as a body's primitive made of what `matter` says: clear in its own
    /// colour (as a crystal creature's is), glossy, glowing, or solid.
    fn skin_surface(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        surface: DataId,
        two_sided: bool,
        matter: pyreal_art_pack::gltf::SkinMatter,
    ) -> Option<(u32, u32)> {
        self.surface_made_of(engine, store, surface, two_sided, None, None, matter)
    }

    /// Retail surface `surface`, in palette swap `swap` and with picture `texture` in place of
    /// its own where given, made of `matter`.
    #[allow(clippy::too_many_arguments)]
    fn surface_made_of(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        surface: DataId,
        two_sided: bool,
        swap: Option<PaletteSwap>,
        texture: Option<DataId>,
        matter: pyreal_art_pack::gltf::SkinMatter,
    ) -> Option<(u32, u32)> {
        let mut s = decode::<Surface>(store, DbType::Surface, surface)?;
        if texture.is_some() {
            s.orig_texture_id = texture;
        }
        let (palettes, laid) = drawn_in(store, swap.as_ref(), s.orig_texture_id);
        let mut pack = self
            .overrides
            .maps_for(surface, s.orig_texture_id, &palettes, laid, &|t| {
                self.print_of(Some(store), t)
            });
        if swap.is_some() && !pack.painted_for_palettes {
            // A tinted picture is the dat's; the pack's would lose the tint, unless painted for it.
            pack.base = None;
        }
        pack.matter.clear = matter.clear.filter(|_| !matter.solid);
        pack.matter.refraction = matter.refraction;
        pack.matter.metal = None;
        if matter.gloss.is_some() {
            pack.matter.gloss = matter.gloss;
        }
        let mut desc = describe_surface(&s, two_sided, swap, &self.kinds, pack);
        if let Some(c) = matter.colour {
            desc.base = None;
            desc.base_color = [c[0], c[1], c[2], desc.base_color[3]];
        }
        if let Some(glow) = matter.glow {
            desc.emissive = glow;
        }
        if matter.solid {
            desc.flags &= !(flags::TRANSLUCENT | flags::ICE | flags::TINTED_ICE | flags::ALPHA);
            desc.base_color[3] = 1.0;
        } else if desc.flags & flags::TINTED_ICE != 0 {
            // A creature's glow inside its clear body shows through it.
            desc.flags |= flags::SEE_THROUGH;
            // Clear ice keeps no metal map's brightening: the word carries the sugar or sparkle.
            if matter.sugar > 0.0 {
                desc.flags |= flags::SUGAR;
                desc.brighten = matter.sugar;
            } else if matter.sparkle > 0.0 {
                desc.flags |= flags::SPARKLE;
                desc.brighten = matter.sparkle;
            }
        }
        self.add_material(engine, store, &desc)
    }

    fn add_material(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        desc: &MaterialDesc,
    ) -> Option<(u32, u32)> {
        let record = MaterialRecord::new(desc, |k| self.texture(engine, store, k));
        let flags = record.flags;
        let index = engine.materials.add_material(record).ok()?;
        self.stats.materials += 1;
        Some((index, flags))
    }

    /// The material every block of ground draws with; its cells carry their own pictures.
    pub fn terrain_material(&mut self, engine: &mut Engine) -> Option<u32> {
        if self.terrain_material.is_none() {
            let (roughness, metal) = SurfaceKind::Earth.roughness_metal();
            let record = MaterialRecord {
                base_color: [1.0; 4],
                textures: [crate::asset::material::NO_TEXTURE; 6],
                flags: flags::TERRAIN,
                kind: SurfaceKind::Earth.index(),
                roughness,
                metal,
                ..MaterialRecord::default()
            };
            self.terrain_material = engine.materials.add_material(record).ok();
            if let Some(m) = self.terrain_material {
                engine.materials.pin_material(m);
            }
        }
        self.terrain_material
    }

    /// The mesh of graphics object `id`, loading it the first time. `foliage` marks its clip-mapped
    /// pictures as foliage when nothing has said what they are (scenery's leaves).
    pub fn mesh(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        foliage: bool,
    ) -> Option<MeshId> {
        #[cfg(feature = "natural-edges")]
        let corners = || {
            let edges = self.shell_of(id).iter();
            edges.map(corners::Edge::key).collect()
        };
        #[cfg(not(feature = "natural-edges"))]
        let corners = CornerKey::default;
        let worn = (self.wearing != 0).then(|| (id.0, corners()));
        let cached = match &worn {
            Some(key) => self.worn_meshes.get(key),
            None => self.meshes.get(&id.0),
        };
        if let Some(m) = cached {
            return *m;
        }
        let made = self.load_mesh(engine, store, id, foliage, 0, &[]);
        if let Some(m) = made.filter(|_| crate::face_detail::is_head(store, id)) {
            self.near_meshes.insert(m.0);
        }
        if made.is_some() {
            self.stats.meshes += 1;
        } else {
            self.stats.empty_meshes += 1;
        }
        match worn {
            Some(key) => self.worn_meshes.insert(key, made),
            None => self.meshes.insert(id.0, made),
        };
        made
    }

    /// The corners graphics object `id` rounds as part of the building being placed.
    #[cfg(feature = "natural-edges")]
    fn shell_of(&self, id: DataId) -> &[corners::Edge] {
        let part = self.shell.iter().find(|(g, _)| *g == id.0);
        part.map_or(&[], |(_, e)| e.as_slice())
    }

    /// Graphics object `id`'s mesh made anew, beside the one [`Self::mesh`] keeps.
    pub(crate) fn mesh_again(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
    ) -> Option<MeshId> {
        self.load_mesh(engine, store, id, false, 0, &[])
    }

    fn load_mesh(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        foliage: bool,
        variant: u32,
        shade: &[DataId],
    ) -> Option<MeshId> {
        // A ring's hoop: its band laid round a whole circle.
        if let Some((band, step)) = crate::spell_ring::hoop_of(id.0) {
            let obj = decode::<GfxObj>(store, DbType::GfxObj, DataId(band))?;
            let mesh =
                crate::spell_ring::hoop(&gfxobj_mesh(&obj), crate::spell_ring::hoop_radius(step))?;
            return self.upload_mesh(engine, store, DataId(band), mesh, false, 0);
        }
        let mut mesh = match self.ahead.meshes.remove(&id.0) {
            Some(made) => made,
            None => gfxobj_mesh(&decode::<GfxObj>(store, DbType::GfxObj, id)?),
        };
        if mesh.indices.is_empty() {
            return None;
        }
        if self.round_rings && crate::spell_ring::is_band(id.0) {
            if let Some(round) = crate::spell_ring::round_band(&mesh) {
                mesh = round;
            }
        }
        // Where the pack names its surfaces grounds of different types, their borders blend.
        if self.pack.is_some() {
            let grounds: Vec<Option<u8>> = mesh
                .submeshes
                .iter()
                .map(|s| s.surface.and_then(|f| self.ground_of(store, f)))
                .collect();
            if grounds.iter().flatten().any(|g| !WATER_GROUNDS.contains(g)) {
                let land: Vec<Option<u8>> = grounds
                    .into_iter()
                    .map(|g| g.filter(|g| !WATER_GROUNDS.contains(g)))
                    .collect();
                crate::ground_blend::blend(&mut mesh, &land);
            }
        }
        // A shaded mesh is made only where something is shaded.
        if !shade.is_empty()
            && !crate::asset::mesh::shade_inside(&mut mesh, shade, crate::asset::mesh::SHADE_REACH)
        {
            return None;
        }
        // A player's head, rounded, its face pictures where they were: shaped in full near, lightly
        // beyond (`FAR_HEAD`). Shaded as made first, its shade blended over the finer cut.
        if variant & PLAIN_HEAD == 0 && crate::face_detail::is_head(store, id) {
            mesh = if variant & FAR_HEAD != 0 {
                crate::face_detail::far_head(store, id, &mesh)
            } else {
                crate::face_detail::shape_head(store, id, &mesh)
            };
        }
        crate::asset::mesh::wear(&mut mesh, self.wearing);
        self.upload_mesh(
            engine,
            store,
            id,
            mesh,
            foliage,
            variant & !FAR_HEAD & !PLAIN_HEAD,
        )
    }

    /// `mesh` (graphics object `id`'s, as made) onto the pools with its materials.
    fn upload_mesh(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        mut mesh: crate::asset::mesh::MeshData,
        foliage: bool,
        variant: u32,
    ) -> Option<MeshId> {
        let webs = self.weave_webs(engine, store, &mut mesh, id, variant);
        let polished = self.polish && crate::spell_blade::is_blade(id);
        // Retail's acid and lava sheets, and which are lava: their bodies' open edges are rounded
        // down to the floor ([`crate::ooze`]).
        let acid: Vec<(usize, bool)> = mesh
            .submeshes
            .iter()
            .enumerate()
            .filter_map(|(k, s)| {
                let rec = decode::<Surface>(store, DbType::Surface, s.surface?)?;
                let print = |t| self.print_of(Some(store), t);
                if crate::asset::material::is_lava_sheet(&rec, &print) {
                    Some((k, true))
                } else {
                    crate::asset::material::is_ooze(&rec, &print).then_some((k, false))
                }
            })
            .collect();
        // Their outlines, whose bodies take one lip round their outer edge.
        let outlines: Vec<(usize, Vec<Vec<glam::Vec2>>, f32, bool)> = acid
            .iter()
            .filter_map(|&(k, lava)| {
                let (rings, height) = crate::ooze::outline(&mesh, k)?;
                let flat = rings
                    .iter()
                    .map(|r| {
                        r.iter()
                            .map(|v| glam::Vec2::new(v.position[0], v.position[1]))
                            .collect()
                    })
                    .collect();
                Some((k, flat, height, lava))
            })
            .collect();
        #[cfg(feature = "natural-edges")]
        let mut laid = Vec::new();
        #[cfg(feature = "natural-edges")]
        if let Some(r) = self
            .rounding
            .as_ref()
            .filter(|_| webs.is_none() && !self.shell_of(id).is_empty())
        {
            let stone = r.stone_of(store, &mesh);
            laid = corners::round(&mut mesh, &|k| stone[k], self.shell_of(id));
        }
        let mut draws = Vec::with_capacity(mesh.submeshes.len());
        for (k, s) in mesh.submeshes.iter().enumerate() {
            if let Some((silk, material, cards)) = &webs {
                if k == *silk {
                    draws.push(Some((*material, PipelineKind::Web)));
                    continue;
                }
                if let (true, Some(surface)) = (cards.contains(&k), s.surface) {
                    let m = self.web_card(engine, store, surface, s.sides == Sides::Both);
                    draws.push(m.map(|(index, f)| (index, pipeline_for(f, s.sides))));
                    continue;
                }
            }
            let Some(surface) = s.surface else {
                draws.push(None);
                continue;
            };
            if foliage {
                if let Some(rec) = decode::<Surface>(store, DbType::Surface, surface) {
                    let tex = rec.orig_texture_id;
                    if rec.surface_type & st::BASE1_CLIPMAP != 0
                        && self.kinds.kind(tex) == SurfaceKind::Plain
                    {
                        if let Some(t) = tex {
                            self.kinds.insert(t, SurfaceKind::Foliage);
                        }
                    }
                }
            }
            let two_sided = s.sides == Sides::Both;
            let m = if polished {
                self.material_with(
                    engine, store, surface, two_sided, None, None, false, true, None, None,
                )
            } else {
                self.material(engine, store, surface, two_sided)
            };
            draws.push(m.map(|(index, f)| (index, pipeline_for(f, s.sides))));
        }
        #[cfg(feature = "natural-edges")]
        {
            let drawn = drawn_with(&mesh, &draws);
            corners::lay(&mut mesh, &laid, |s| drawn.get(&s).copied());
        }
        let id = engine
            .scene
            .add_mesh(&engine.gpu, &mesh, |k| draws.get(k).copied().flatten())
            .ok()?;
        let parts: Vec<crate::ooze::SheetPart> = outlines
            .into_iter()
            .filter_map(|(k, rings, height, lava)| {
                let (material, pipeline) = draws.get(k).copied().flatten()?;
                Some(crate::ooze::SheetPart {
                    rings,
                    height,
                    lava,
                    material,
                    pipeline,
                })
            })
            .collect();
        if parts.is_empty() {
            engine.scene.sheets.remove(&id.0);
        } else {
            engine.scene.sheets.insert(id.0, parts);
        }
        self.submeshes.insert(id.0, mesh.submeshes);
        Some(id)
    }

    /// Spins webs to fit `mesh`'s cobweb cards ([`crate::webs`]), as variant `variant`: the
    /// silk's sub-mesh and material, and the cards' sub-meshes.
    fn weave_webs(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        mesh: &mut crate::asset::mesh::MeshData,
        id: DataId,
        variant: u32,
    ) -> Option<(usize, u32, Vec<usize>)> {
        let textures: Vec<Option<DataId>> = mesh
            .submeshes
            .iter()
            .map(|s| {
                s.surface
                    .and_then(|f| self.surface_texture(store, f))
                    .filter(|t| crate::webs::is_cobweb(*t))
            })
            .collect();
        let texture = textures.iter().flatten().next().copied()?;
        let cards: Vec<usize> = (0..textures.len())
            .filter(|&k| textures[k] == Some(texture))
            .collect();
        let picture = self.webs.picture(store, texture)?;
        let seed = id.0 ^ variant.wrapping_mul(0x9E37_79B9);
        let (woven, silk) = crate::webs::weave(mesh, &cards, &picture, texture.0, seed)?;
        let material = match self.webs.silk {
            Some(m) => m,
            None => {
                let m = engine
                    .materials
                    .add_material(crate::webs::Weaver::silk_record())
                    .ok()?;
                self.webs.silk = Some(m);
                m
            }
        };
        self.webs.woven.insert(id.0);
        *mesh = woven;
        Some((silk, material, cards))
    }

    /// The mesh of graphics object `id` placed at `at`: `mesh`, or for a cobweb one of its
    /// other webs, chosen by where it stands, so neighbouring webs differ.
    fn web_variant(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        mesh: MeshId,
        at: &Affine3A,
        foliage: bool,
    ) -> MeshId {
        if !self.webs.woven.contains(&id.0) {
            return mesh;
        }
        let p = at.translation * 4.0;
        let spot = [p.x, p.y, p.z].map(|v| pyreal_primitives::num::floor_to_i32(v).cast_unsigned());
        let variant = crate::webs::variant(spot);
        if variant == 0 {
            return mesh;
        }
        if let Some(m) = self.web_variants.get(&(id.0, variant)) {
            return m.unwrap_or(mesh);
        }
        let made = self.load_mesh(engine, store, id, foliage, variant, &[]);
        self.web_variants.insert((id.0, variant), made);
        made.unwrap_or(mesh)
    }

    /// A cobweb card's material: its own, left out while the silk is drawn.
    fn web_card(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        surface: DataId,
        two_sided: bool,
    ) -> Option<(u32, u32)> {
        let key = (surface.0, two_sided);
        if let Some(m) = self.webs.cards.get(&key) {
            return *m;
        }
        let made = decode::<Surface>(store, DbType::Surface, surface).and_then(|s| {
            let (palettes, laid) = drawn_in(store, None, s.orig_texture_id);
            let pack = self
                .overrides
                .maps_for(surface, s.orig_texture_id, &palettes, laid, &|t| {
                    self.print_of(Some(store), t)
                });
            let mut desc = describe_surface(&s, two_sided, None, &self.kinds, pack);
            desc.flags |= flags::WEB_CARD;
            self.add_material(engine, store, &desc)
        });
        self.webs.cards.insert(key, made);
        made
    }

    /// The mesh of graphics object `id` dressed as `dress` says: its own mesh's vertices drawn
    /// with the dressed materials, made once per dress.
    pub fn mesh_dressed(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        dress: &Dress,
    ) -> Option<MeshId> {
        let base = self.mesh(engine, store, id, false)?;
        self.dress_variant(engine, store, base, (id.0, 0), dress)
    }

    /// The mesh of graphics object `id` worn in place of the setup's own part model `own`, dressed
    /// as `dress` says: where it keeps some of `own`'s surfaces and adds others (a face in a hood),
    /// those are shaded by the rest round them ([`crate::asset::mesh::shade_inside`]); else
    /// [`Self::mesh_dressed`].
    pub fn mesh_worn(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        own: Option<DataId>,
        dress: &Dress,
    ) -> Option<MeshId> {
        let shaded = own
            .filter(|o| *o != id)
            .and_then(|o| Some((o, self.shaded_mesh(engine, store, id, o)?)));
        match shaded {
            Some((own, base)) => self.dress_variant(engine, store, base, (id.0, own.0), dress),
            None => self.mesh_dressed(engine, store, id, dress),
        }
    }

    /// [`Self::mesh_worn`]'s shaded mesh, made once.
    fn shaded_mesh(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        own: DataId,
    ) -> Option<MeshId> {
        if let Some(m) = self.shaded.get(&(id.0, own.0)) {
            return *m;
        }
        // A hair style's head is not shaded inside its hair: the skin its hair picture paints (a
        // forehead, a neck) would shade the face beside it as a hood would, a hard band.
        if crate::face_detail::is_bare_head(store, id) {
            self.shaded.insert((id.0, own.0), None);
            return None;
        }
        let keep = crate::face_detail::kept_skin(store, id, own);
        let made = if keep.is_empty() {
            None
        } else {
            self.load_mesh(engine, store, id, false, 0, &keep)
        };
        // A hooded player's head is shaped in full only near, as a bare one.
        if let Some(m) = made.filter(|_| crate::face_detail::is_head(store, id)) {
            self.near_meshes.insert(m.0);
        }
        self.shaded.insert((id.0, own.0), made);
        made
    }

    /// `base` (graphics object `key.0`'s mesh, shaded for part model `key.1`) drawn with the
    /// dressed materials, made once per dress.
    fn dress_variant(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        base: MeshId,
        key: (u32, u32),
        dress: &Dress,
    ) -> Option<MeshId> {
        if dress.is_plain() {
            return Some(base);
        }
        let key = (key.0, key.1, dress.clone());
        if let Some(m) = self.dressed.get(&key) {
            return *m;
        }
        let made = self.dress_mesh(engine, store, base, dress);
        if let Some(m) = made.filter(|_| self.near_meshes.contains(&base.0)) {
            self.near_meshes.insert(m.0);
        }
        self.dressed.insert(key, made);
        made
    }

    /// Player head `id` as drawn beyond arm's length, dressed as `dress` says.
    fn far_head(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        dress: &Dress,
    ) -> Option<MeshId> {
        self.head_variant(engine, store, id, None, dress, FAR_HEAD)
    }

    /// A head model's key: the model, and the part model it is worn over (none, or itself).
    fn head_key(id: DataId, own: Option<DataId>) -> u64 {
        let own = own.filter(|o| *o != id).map_or(0, |o| o.0);
        (u64::from(own) << 32) | u64::from(id.0)
    }

    /// The skin head model `id` keeps of part model `own` it is worn over, where it keeps some and
    /// covers it with more (a hair style, a hood); made once.
    fn head_keep(
        &mut self,
        store: &RetailDatStore,
        id: DataId,
        own: Option<DataId>,
    ) -> Vec<DataId> {
        let key = Self::head_key(id, own);
        if let Some(k) = self.head_keeps.get(&key) {
            return k.clone();
        }
        // Not a hair style's (see `shaded_mesh`).
        let own = own.filter(|_| !crate::face_detail::is_bare_head(store, id));
        let keep = own.filter(|o| *o != id).map_or_else(Vec::new, |own| {
            crate::face_detail::kept_skin(store, id, own)
        });
        self.head_keeps.insert(key, keep.clone());
        keep
    }

    /// Player head `id`, worn over part model `own`, made as variant bit `variant` says
    /// ([`FAR_HEAD`], [`PLAIN_HEAD`]) and shaded inside what covers its skin, dressed as `dress`
    /// says.
    fn head_variant(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        own: Option<DataId>,
        dress: &Dress,
        variant: u32,
    ) -> Option<MeshId> {
        let head = Self::head_key(id, own);
        let key = (head, dress.clone());
        if let Some(m) = self.head_cache(variant).get(&key) {
            return *m;
        }
        let plain = (head, Dress::default());
        let base = match self.head_cache(variant).get(&plain) {
            Some(m) => *m,
            None => {
                let keep = self.head_keep(store, id, own);
                let m = if keep.is_empty() {
                    None
                } else {
                    self.load_mesh(engine, store, id, false, variant, &keep)
                }
                .or_else(|| self.load_mesh(engine, store, id, false, variant, &[]));
                self.head_cache(variant).insert(plain, m);
                m
            }
        };
        let made = if dress.is_plain() {
            base
        } else {
            base.and_then(|b| self.dress_mesh(engine, store, b, dress))
        };
        self.head_cache(variant).insert(key, made);
        made
    }

    fn head_cache(&mut self, variant: u32) -> &mut HashMap<(u64, Dress), Option<MeshId>> {
        if variant == FAR_HEAD {
            &mut self.far_heads
        } else {
            &mut self.plain_heads
        }
    }

    /// The mesh player head part `gfxobj` (its near level) is drawn with `distance` metres from the
    /// eye, dressed as `dress`, and how: as the dats make it with Detailed Faces off; else shaped
    /// in full within [`HEAD_NEAR_IN`] (out to [`HEAD_NEAR_OUT`] when `was_near`) once made off the
    /// frame, the light head meanwhile and beyond. Its face and hair pictures are given their
    /// detail within [`FACE_REACH`]. Its degrade levels are linked.
    #[allow(clippy::too_many_arguments)]
    pub fn head_mesh(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        gfxobj: DataId,
        own: Option<DataId>,
        dress: &Dress,
        distance: f32,
        was_near: bool,
    ) -> Option<(MeshId, HeadLevel)> {
        if !crate::face_detail::enabled() {
            let m = self.head_variant(engine, store, gfxobj, own, dress, PLAIN_HEAD)?;
            self.link_degrades_dressed(engine, store, m, gfxobj, false, dress);
            return Some((m, HeadLevel::Plain));
        }
        let far = self.head_variant(engine, store, gfxobj, own, dress, FAR_HEAD)?;
        self.link_degrades_dressed(engine, store, far, gfxobj, false, dress);
        let head_key = Self::head_key(gfxobj, own);
        let mut out = (far, HeadLevel::Far);
        if distance
            < if was_near {
                HEAD_NEAR_OUT
            } else {
                HEAD_NEAR_IN
            }
        {
            let now = self.face_clock.1;
            let head = self.near_heads.entry(head_key).or_default();
            head.wanted = now;
            match head.base {
                Some(base) => {
                    let made = match head.dressed.get(dress) {
                        Some(m) => *m,
                        None => {
                            let m = if dress.is_plain() {
                                Some(base)
                            } else {
                                self.dress_mesh(engine, store, base, dress)
                            };
                            if let Some(m) = m {
                                self.near_meshes.insert(m.0);
                            }
                            self.near_heads
                                .entry(head_key)
                                .or_default()
                                .dressed
                                .insert(dress.clone(), m);
                            m
                        }
                    };
                    if let Some(near) = made {
                        self.link_degrades_dressed(engine, store, near, gfxobj, false, dress);
                        out = (near, HeadLevel::Near);
                    }
                }
                None => {
                    let keep = self.head_keep(store, gfxobj, own);
                    self.faces.ask_head(store, gfxobj, head_key, &keep);
                }
            }
        }
        if distance < FACE_REACH {
            self.want_faces(engine, store, out.0);
        }
        Some(out)
    }

    /// Marks `mesh`'s face and hair materials as drawn near now, giving those whose maps are made
    /// their detail and asking for the rest's maps; whether each has all the detail it will get.
    pub fn want_faces(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        mesh: MeshId,
    ) -> bool {
        if self.faces_now || !crate::face_detail::enabled() {
            return true;
        }
        let mut whole = true;
        let now = self.face_clock.1;
        let mats: Vec<u32> = engine
            .scene
            .mesh(mesh)
            .map(|m| m.draws.iter().map(|d| d.material).collect())
            .unwrap_or_default();
        for index in mats {
            let Some(fm) = self.face_mats.get_mut(&index) else {
                continue;
            };
            fm.wanted = now;
            let picture = fm.picture;
            if let Some(maps) = self.face_maps.get_mut(&picture.0) {
                maps.wanted = now;
                if !fm.detailed {
                    self.detail(engine, store, index);
                }
            } else if !self.face_mapless.contains(&picture.0) {
                self.faces.ask_maps(store, picture);
                whole = false;
            }
        }
        whole
    }

    /// How many face pictures drawn near still wait for their maps.
    #[must_use]
    pub fn faces_waiting(&self) -> usize {
        self.faces.maps_waiting()
    }

    /// Gives face material `index` its detail (its picture's maps loaded).
    fn detail(&mut self, engine: &mut Engine, store: &RetailDatStore, index: u32) {
        let Some(full) = self.face_mats.get(&index).map(|f| f.full.clone()) else {
            return;
        };
        let record = MaterialRecord::new(&full, |k| self.texture(engine, store, k));
        engine.materials.set_material(index, record);
        if let Some(f) = self.face_mats.get_mut(&index) {
            f.detailed = true;
        }
    }

    /// Takes face material `index`'s detail away.
    fn plain(&mut self, engine: &mut Engine, store: &RetailDatStore, index: u32) {
        let Some(plain) = self.face_mats.get(&index).map(|f| f.plain.clone()) else {
            return;
        };
        let record = MaterialRecord::new(&plain, |k| self.texture(engine, store, k));
        engine.materials.set_material(index, record);
        if let Some(f) = self.face_mats.get_mut(&index) {
            f.detailed = false;
        }
    }

    /// Once a frame: makes the lava's sparks' picture ready while there is lava drawn live
    /// ([`crate::lava::SPARK_PICTURE`]).
    pub fn tick_sparks(&mut self, engine: &mut Engine, store: &RetailDatStore) {
        if engine.particles.lava && !engine.particles.lava_pools.is_empty() {
            crate::particles::prepare_sprite(
                engine,
                self,
                store,
                DataId(crate::lava::SPARK_PICTURE),
            );
        }
    }

    /// Once a frame: takes what the faces' thread has made onto the pools (the faces near players
    /// draw given their detail, heads shaped in full ready to draw), and lets go of detail no near
    /// player has drawn for its grace: materials drawn plain again, maps and heads freed.
    pub fn tick_faces(&mut self, engine: &mut Engine, store: &RetailDatStore) {
        let now = self.face_clock.0.elapsed().as_secs_f64();
        self.face_clock.1 = now;
        let on = crate::face_detail::enabled();
        for made in self.faces.take(FACE_TAKE) {
            match made {
                crate::faces::Made::Maps(id, Some(face), Some(edges)) if on => {
                    let a = engine.materials.add_texture(&engine.gpu, &face).ok();
                    let b = engine.materials.add_texture(&engine.gpu, &edges).ok();
                    let (Some(a), Some(b)) = (a, b) else {
                        a.into_iter()
                            .chain(b)
                            .for_each(|t| engine.materials.free_texture(t));
                        continue;
                    };
                    self.textures.insert(TextureKey::FaceMap { id }, Some(a));
                    self.textures.insert(TextureKey::FaceEdges { id }, Some(b));
                    self.face_maps.insert(
                        id.0,
                        FaceMaps {
                            slots: (a, b),
                            wanted: now,
                        },
                    );
                    let waiting: Vec<u32> = self
                        .face_mats
                        .iter()
                        .filter(|(_, f)| {
                            f.picture == id && !f.detailed && now - f.wanted < FACE_GRACE
                        })
                        .map(|(i, _)| *i)
                        .collect();
                    for index in waiting {
                        self.detail(engine, store, index);
                    }
                }
                crate::faces::Made::Maps(id, ..) if on => {
                    self.face_mapless.insert(id.0);
                }
                crate::faces::Made::Head(id, key, Some(mesh)) if on => {
                    let base = self.upload_mesh(engine, store, id, mesh, false, 0);
                    if let Some(m) = base {
                        self.near_meshes.insert(m.0);
                    }
                    self.near_heads.entry(key).or_default().base = base;
                }
                _ => {}
            }
        }
        if now - self.face_clock.2 < 1.0 {
            return;
        }
        self.face_clock.2 = now;
        let stale: Vec<u32> = self
            .face_mats
            .iter()
            .filter(|(_, f)| f.detailed && (!on || now - f.wanted > FACE_GRACE))
            .map(|(i, _)| *i)
            .collect();
        for index in stale {
            self.plain(engine, store, index);
        }
        let detailed: std::collections::HashSet<u32> = self
            .face_mats
            .values()
            .filter(|f| f.detailed)
            .map(|f| f.picture.0)
            .collect();
        let gone: Vec<u32> = self
            .face_maps
            .iter()
            .filter(|(p, m)| !detailed.contains(p) && (!on || now - m.wanted > FACE_GRACE))
            .map(|(p, _)| *p)
            .collect();
        for p in gone {
            if let Some(m) = self.face_maps.remove(&p) {
                engine.materials.free_texture(m.slots.0);
                engine.materials.free_texture(m.slots.1);
                self.textures.remove(&TextureKey::FaceMap { id: DataId(p) });
                self.textures
                    .remove(&TextureKey::FaceEdges { id: DataId(p) });
            }
        }
        let old: Vec<u64> = self
            .near_heads
            .iter()
            .filter(|(_, h)| h.base.is_some() && now - h.wanted > HEAD_GRACE)
            .map(|(g, _)| *g)
            .collect();
        for g in old {
            let Some(head) = self.near_heads.get(&g) else {
                continue;
            };
            let meshes: Vec<MeshId> = head
                .dressed
                .values()
                .flatten()
                .copied()
                .filter(|m| Some(*m) != head.base)
                .chain(head.base)
                .collect();
            // Only once nothing draws any of them (the counts taken).
            if meshes
                .iter()
                .any(|m| engine.scene.drawn_by_any(*m) != Some(false))
            {
                continue;
            }
            for m in meshes {
                engine.scene.free_mesh(m);
                self.near_meshes.remove(&m.0);
                self.linked.remove(&m.0);
                self.submeshes.remove(&m.0);
            }
            self.near_heads.remove(&g);
        }
    }

    /// Sets the Detailed Faces option; whether faces are drawn differently now, so what draws
    /// players' heads should take them again ([`Self::head_mesh`]). Turned off, every face's detail
    /// is let go at the next [`Self::tick_faces`].
    pub fn set_face_detail(&mut self, store: Option<&RetailDatStore>, on: bool) -> bool {
        if !crate::face_detail::set_enabled(on) {
            return false;
        }
        // The heads made for a preview or an offline view, shaped or not as it was: made again.
        if let Some(store) = store {
            self.meshes
                .retain(|g, _| !crate::face_detail::is_player_head(store, DataId(*g)));
            self.dressed
                .retain(|(g, _, _), _| !crate::face_detail::is_player_head(store, DataId(*g)));
            self.shaded
                .retain(|(g, _), _| !crate::face_detail::is_player_head(store, DataId(*g)));
        }
        self.face_clock.2 = f64::NEG_INFINITY;
        true
    }

    /// `base` drawn with its surfaces dressed as `dress` says, made anew.
    fn dress_mesh(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        base: MeshId,
        dress: &Dress,
    ) -> Option<MeshId> {
        let subs = self.submeshes.get(&base.0).cloned().unwrap_or_default();
        let draws: Vec<Option<(u32, PipelineKind)>> = subs
            .iter()
            .map(|s| {
                let m = self.material_dressed(
                    engine,
                    store,
                    s.surface?,
                    s.sides == Sides::Both,
                    dress,
                )?;
                Some((m.0, pipeline_for(m.1, s.sides)))
            })
            .collect();
        let made = engine
            .scene
            .add_mesh_variant(base, &subs, |k| draws.get(k).copied().flatten())
            .ok();
        if let Some(m) = made {
            self.submeshes.insert(m.0, subs);
            self.dressed_made += 1;
        }
        made
    }

    /// Links `mesh` (graphics object `gfxobj`'s near level) to its coarser levels, once.
    fn link_degrades(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        mesh: MeshId,
        gfxobj: DataId,
        foliage: bool,
    ) {
        self.link_degrades_dressed(engine, store, mesh, gfxobj, foliage, &Dress::default());
    }

    /// [`Self::link_degrades`] with every level dressed as `dress` says. Where retail's chain
    /// ends in nothing the last level drawn stays out to the loaded land's edge: Object Detail
    /// picks a level, never whether the object is drawn.
    pub fn link_degrades_dressed(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        mesh: MeshId,
        gfxobj: DataId,
        foliage: bool,
        dress: &Dress,
    ) {
        if !self.linked.insert(mesh.0) {
            return;
        }
        engine.scene.set_billboard(mesh, near_mode(store, gfxobj));
        let mut at = mesh;
        // A player's head is shaped in full only near; beyond, lightly.
        if !foliage && self.near_meshes.contains(&mesh.0) {
            if let Some(far) = self.far_head(engine, store, gfxobj, dress) {
                engine
                    .scene
                    .set_lod(mesh, Some(far), crate::face_detail::NEAR_HEAD);
                engine.scene.set_billboard(far, near_mode(store, gfxobj));
                at = far;
            }
        }
        for level in degrade_chain(store, gfxobj) {
            let level = crate::asset::object::DegradeLevel {
                switch: if self.retail_reach {
                    level.last
                } else {
                    level.switch
                },
                ..level
            };
            if level.mesh.is_none() && self.retail_reach {
                engine.scene.set_lod(at, None, level.switch);
                break;
            }
            let Some(next) = level.mesh.and_then(|g| {
                if dress.is_plain() {
                    self.mesh(engine, store, g, foliage)
                } else {
                    self.mesh_dressed(engine, store, g, dress)
                }
            }) else {
                break;
            };
            engine.scene.set_lod(at, Some(next), level.switch);
            engine.scene.set_billboard(next, level.mode);
            at = next;
        }
    }

    /// Places object `id` (a setup or a graphics object) at `at` outdoors; the instances it made.
    pub fn place_object(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        at: Affine3A,
        foliage: bool,
    ) -> usize {
        self.place_object_in(engine, store, id, at, foliage, OUTSIDE)
    }

    /// The lights of the dated stand-in `look` names for object `id`, where it names one that has some.
    fn dated_lights(
        &self,
        id: DataId,
        look: Option<usize>,
    ) -> Option<Vec<pyreal_assets::art_pack::ManifestLight>> {
        let i = look?.checked_sub(crate::pack::DATED_LOOK)?;
        let m = self
            .pack
            .as_ref()?
            .pack
            .models
            .get(i)
            .filter(|m| m.id == id)?;
        (!m.lights.is_empty()).then(|| m.lights.clone())
    }

    /// A dated stand-in's own `lights` placed at `at` in cell slot `cell`, in place of its object's.
    fn place_dated_lamps(
        &mut self,
        engine: &mut Engine,
        lights: &[pyreal_assets::art_pack::ManifestLight],
        at: &Affine3A,
        cell: u32,
    ) {
        let object = self.next_object;
        let placed: Vec<crate::lamps::Lamp> = lights
            .iter()
            .filter(|l| l.place.takes(cell == OUTSIDE))
            .map(|l| {
                crate::lamps::fixture(crate::lamps::pack_source(l, Vec3::ZERO), cell != OUTSIDE)
            })
            .map(|s| crate::lamps::place(&s, at, cell, object))
            .collect();
        engine.lamps.extend(placed);
    }

    /// Object `id`'s lamps placed at `at` in cell slot `cell`: the pack's where it gives the object
    /// some there, else the dats'.
    pub fn place_lamps(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        at: &Affine3A,
        cell: u32,
    ) {
        let retail = self.lamps.sources(store, id).to_vec();
        let sources = self
            .pack
            .as_ref()
            .and_then(|p| crate::lamps::pack_sources(&p.pack, id, cell == OUTSIDE, &retail))
            .unwrap_or(retail)
            .into_iter()
            .map(|s| crate::lamps::fixture(s, cell != OUTSIDE));
        // The object number the placement about to be made takes.
        let object = self.next_object;
        let placed: Vec<crate::lamps::Lamp> = sources
            .map(|s| crate::lamps::place(&s, at, cell, object))
            .collect();
        // A prop drawn as End of Retail has it burns with End of Retail's fire.
        let later = crate::later_models::listed(id)
            .and_then(|_| {
                self.later_models
                    .get_or_insert_with(|| crate::later_models::LaterModels::of(store))
                    .as_mut()
            })
            .map(|l| l.flames(id).to_vec());
        let flames = later.unwrap_or_else(|| engine.flames.sources(store, id).to_vec());
        let (carded, beds): (Vec<_>, Vec<_>) = flames.iter().partition(|f| f.kind.carded());
        engine.flames.placed.extend(
            carded
                .iter()
                .map(|f| crate::flames::place(f, at, cell, object, &placed)),
        );
        // A hearth's fire is a body of fire flickering with its lamp, and throws its own light;
        // so is a forge's or a fire pit's.
        let mut glows = Vec::new();
        for f in beds
            .iter()
            .filter(|f| f.kind == crate::flames::FlameKind::Hearth)
        {
            let lamp = crate::flames::hearth_lamp_of(at.transform_point3(f.offset), &placed);
            engine.flames.hearths.push(crate::body_fire::hearth(
                f, at, cell, object, lamp.0, lamp.1,
            ));
            glows.push(crate::body_fire::hearth_lamp(f, at, cell, object, lamp));
        }
        for f in &beds {
            let Some((b, there)) = crate::flames::firebox_of(f, at, &self.fireboxes) else {
                continue;
            };
            let flicker = crate::flames::flicker_of(at.transform_point3(f.offset), &placed);
            let (fire, glow) = crate::body_fire::in_firebox(f, b, &there, cell, object, flicker);
            engine.flames.hearths.push(fire);
            glows.push(glow);
        }
        engine
            .particles
            .flamed
            .extend(carded.iter().map(|f| f.sprite));
        engine
            .particles
            .puffed
            .extend(beds.iter().map(|f| f.sprite));
        // A wreath's fire is a body of fire whirling round its object, flickering on its lamp's
        // seed. It brings its own light, so the lamp made up for its puffs, inside its object, goes.
        let mut placed = placed;
        for f in beds
            .iter()
            .filter(|f| f.kind == crate::flames::FlameKind::Wreath)
        {
            let base = at.transform_point3(f.offset);
            let (seed, _) = crate::flames::flicker_of(base, &placed);
            engine
                .flames
                .hearths
                .push(crate::body_fire::wreath(f, at, cell, object, seed));
            placed.retain(|l| {
                l.kind != crate::lamps::LampKind::Flame || l.position.distance(base) > 0.5
            });
        }
        engine.lamps.extend(placed);
        engine.lamps.extend(glows);
    }

    /// Object `id`'s lamps at `at` in cell slot `cell`, belonging to object number `object`: the
    /// pack's where it gives the object some there, else the dats', else a creature's glow (an
    /// acid creature's glow in place of its own; none for a body of clear crystal). For an object
    /// that moves, whose lamps are placed again each frame. Unless `lit` (its state word's
    /// `LIGHTING_ON_PS`), its setup's lights are off and the pack's stand-ins with them.
    #[allow(clippy::too_many_arguments)]
    pub fn lamps_at(
        &mut self,
        store: &RetailDatStore,
        id: DataId,
        at: &Affine3A,
        cell: u32,
        object: u32,
        creature: bool,
        lit: bool,
    ) -> Vec<crate::lamps::Lamp> {
        let retail = if lit {
            self.lamps.sources(store, id).to_vec()
        } else {
            Vec::new()
        };
        let sources = self
            .pack
            .as_ref()
            .filter(|_| lit)
            .and_then(|p| crate::lamps::pack_sources(&p.pack, id, cell == OUTSIDE, &retail))
            .unwrap_or(retail);
        // A body of clear crystal (an ice golem's) is lit, not a light: its luminosity is retail's ice.
        let sources = if creature
            && (sources.is_empty() || self.lamps.glows(store, id).iter().any(crate::lamps::acid))
        {
            if self.clear_body(store, id) {
                Vec::new()
            } else {
                self.lamps.glows(store, id).to_vec()
            }
        } else {
            sources
        };
        sources
            .iter()
            .map(|s| crate::lamps::place(s, at, cell, object))
            .collect()
    }

    /// Object `id`'s default script started at `at` in cell slot `cell`, as a particle host,
    /// when the engine has the animation assets and the script starts emitters; the placement
    /// about to be made takes the host's object number. A pack model's own fountain water
    /// (`fountain`) stands in for the object's basins and streams.
    pub fn place_particles(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        at: &Affine3A,
        cell: u32,
        fountain: Option<&pyreal_art_pack::gltf::Fountain>,
    ) -> Option<usize> {
        let assets = engine.particles.assets.clone()?;
        let sprites = engine.particles.setup_sprites(id);
        let animated = pyreal_dat::divine_type(id) == Some(DbType::Setup)
            && assets
                .setup(id)
                .is_some_and(|s| s.default_animation.is_some());
        let (pools, spills, spouts, hue) = match fountain {
            Some(f) => {
                let (pools, spouts, hue) = crate::fountains::own_water(f);
                (pools, Vec::new(), spouts, hue)
            }
            None => {
                let (pools, spills) = self.pools_of(store, id).clone();
                (pools, spills, Vec::new(), 0)
            }
        };
        let still = sprites.is_empty() && !animated;
        if still && spills.is_empty() && spouts.is_empty() {
            return None;
        }
        for g in sprites {
            crate::particles::prepare_sprite(engine, self, store, g);
        }
        let (scale, turn, t) = at.to_scale_rotation_translation();
        let frame = pyreal_primitives::Frame::new(
            pyreal_primitives::Vec3::new(t.x, t.y, t.z),
            pyreal_primitives::Quat {
                w: turn.w,
                x: turn.x,
                y: turn.y,
                z: turn.z,
            },
        );
        let object = self.next_object;
        let flames = engine.flames.sources(store, id);
        let wreath = flames
            .iter()
            .any(|f| f.kind == crate::flames::FlameKind::Wreath);
        let flamed = flames.iter().any(|f| f.kind.carded());
        let puffed = flames.iter().any(|f| !f.kind.carded());
        let hearth = flames.iter().any(|f| {
            f.kind == crate::flames::FlameKind::Hearth
                || crate::flames::firebox_of(f, at, &self.fireboxes).is_some()
        });
        let k = if still {
            engine.particles.hold(id, frame, scale.x, cell, object)
        } else {
            engine.particles.spawn(id, frame, scale.x, cell, object)
        }
        .then(|| engine.particles.hosts.len() - 1)?;
        engine.particles.hosts[k].flamed = flamed;
        engine.particles.hosts[k].puffed = puffed;
        engine.particles.hosts[k].pools = pools;
        engine.particles.hosts[k].spills = spills;
        engine.particles.hosts[k].spouts = spouts;
        engine.particles.hosts[k].spout_hue = hue;
        engine.particles.hosts[k].hearth = hearth || wreath;
        engine.particles.hosts[k].animated.then_some(k)
    }

    /// The ground (terrain type) the pack names retail surface `surface`'s picture as, if any.
    fn ground_of(&self, store: &RetailDatStore, surface: DataId) -> Option<u8> {
        let pack = self.pack.as_ref()?;
        let known = |g: &Mutex<HashMap<u32, Option<u8>>>| {
            let g = g.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            g.get(&surface.0).copied()
        };
        if let Some(g) = known(&self.grounds) {
            return g;
        }
        let made = crate::models_ahead::ground_of(&pack.pack, store, surface, |t| {
            self.print_of(Some(store), t)
        });
        self.grounds
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(surface.0, made);
        made
    }

    /// Part `gfxobj`'s near mesh ([`crate::asset::object::near_mesh`]), read once.
    pub fn near_of(&mut self, store: &RetailDatStore, gfxobj: DataId) -> Option<DataId> {
        *self
            .nears
            .entry(gfxobj.0)
            .or_insert_with(|| crate::asset::object::near_mesh(store, gfxobj))
    }

    /// How many reads of parts are still being made.
    pub fn parts_waiting(&mut self) -> usize {
        self.take_parts();
        self.ahead.waiting.len()
    }

    /// Whether `setup`'s lamps are known and `parts` (graphics objects) are read and shaped, for
    /// [`Self::mesh`] to put into the pools at once; those not are asked of the worker threads,
    /// and ready a frame or so later.
    pub fn parts_ready(
        &mut self,
        store: &Arc<RetailDatStore>,
        setup: Option<DataId>,
        parts: impl IntoIterator<Item = DataId>,
    ) -> bool {
        self.take_parts();
        let mut ready = true;
        let mut ask = Vec::new();
        let mut ask_lamps = None;
        for DataId(part) in setup.into_iter().chain(parts) {
            match self.ahead.parts.entry(part) {
                std::collections::hash_map::Entry::Occupied(e) => ready &= e.get().is_some(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(None);
                    match setup {
                        Some(s) if s.0 == part => ask_lamps = setup,
                        _ => ask.push(part),
                    }
                }
            }
        }
        if ask.is_empty() && ask_lamps.is_none() {
            return ready;
        }
        let (store, pack) = (Arc::clone(store), self.pack.clone());
        let job = self.ahead.jobs().run(move || {
            crate::models_ahead::make(&store, pack.as_deref().map(|p| &*p.pack), ask_lamps, &ask)
        });
        self.ahead.waiting.push(job);
        false
    }

    /// Lets go of what was made of `parts` and not drawn (the pack has models of its own).
    pub fn parts_drawn(&mut self, parts: impl IntoIterator<Item = DataId>) {
        if self.ahead.meshes.is_empty() {
            return;
        }
        for part in parts {
            for m in self
                .ahead
                .parts
                .get(&part.0)
                .into_iter()
                .flatten()
                .flatten()
            {
                self.ahead.meshes.remove(m);
            }
        }
    }

    /// Takes in what the workers have made of parts.
    fn take_parts(&mut self) {
        let mut waiting = Vec::new();
        for job in std::mem::take(&mut self.ahead.waiting) {
            let made = match job.try_take() {
                Ok(m) => m,
                Err(job) => {
                    waiting.push(job);
                    continue;
                }
            };
            self.grounds
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend(made.grounds);
            let prints = made.prints.into_iter().map(|(t, p)| ((t, false), p));
            self.prints
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend(prints);
            if let Some((setup, lamps)) = made.lamps {
                self.lamps.keep(setup, lamps);
                self.ahead.parts.insert(setup, Some(Vec::new()));
            }
            for (part, near, draws) in made.parts {
                self.nears.insert(part, near);
                self.ahead.parts.insert(part, Some(draws));
            }
            for (id, mesh) in made.meshes {
                if !self.meshes.contains_key(&id) {
                    self.ahead.meshes.insert(id, mesh);
                }
            }
        }
        self.ahead.waiting = waiting;
    }

    /// Object `id`'s level faces whose pictures the pack names as water ground, in its own space,
    /// those at one height on one part joined into one box (its corners at that height), read once.
    fn water_faces(&mut self, store: &RetailDatStore, id: DataId) -> &[(Vec3, Vec3)] {
        if !self.water_faces.contains_key(&id.0) {
            let mut out: Vec<(usize, Vec3, Vec3)> = Vec::new();
            let water = |s: &Surface| -> bool {
                let Some(t) = s.orig_texture_id else {
                    return false;
                };
                let Some(pack) = self.pack.as_ref() else {
                    return false;
                };
                pack.pack
                    .material_for(t, &[], false, || self.print_of(Some(store), t))
                    .and_then(|i| pack.pack.materials.get(i))
                    .and_then(|m| m.matter.ground)
                    .is_some_and(|g| crate::asset::material::WATER_GROUNDS.contains(&g))
            };
            for (k, part) in object_parts(store, id).iter().enumerate() {
                let Some(g) = decode::<GfxObj>(store, DbType::GfxObj, part.gfxobj) else {
                    continue;
                };
                let wet: Vec<bool> = g
                    .surfaces
                    .iter()
                    .map(|s| {
                        decode::<Surface>(store, DbType::Surface, *s).is_some_and(|s| water(&s))
                    })
                    .collect();
                for p in &g.polygons {
                    if !wet
                        .get(usize::from(p.pos_surface))
                        .copied()
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    let at: Vec<Vec3> = p
                        .vertex_ids
                        .iter()
                        .filter_map(|&v| g.vertex_array.vertices.get(usize::from(v)))
                        .map(|v| {
                            part.transform.transform_point3(Vec3::new(
                                v.position.x,
                                v.position.y,
                                v.position.z,
                            ))
                        })
                        .collect();
                    let [a, b, c, ..] = at[..] else {
                        continue;
                    };
                    // Level faces only: a stream's tumbling face is not a pool.
                    if (b - a).cross(c - a).normalize_or_zero().z.abs() < 0.9 {
                        continue;
                    }
                    let (lo, hi) = at
                        .iter()
                        .fold((a, a), |(lo, hi), q| (lo.min(*q), hi.max(*q)));
                    let z = (lo.z + hi.z) * 0.5;
                    match out
                        .iter_mut()
                        .find(|f| f.0 == k && ((f.1.z + f.2.z) * 0.5 - z).abs() <= WATER_STEP)
                    {
                        Some(f) => {
                            f.1 = f.1.min(lo);
                            f.2 = f.2.max(hi);
                        }
                        None => out.push((k, lo, hi)),
                    }
                }
            }
            let faces = out.into_iter().map(|(_, lo, hi)| (lo, hi)).collect();
            self.water_faces.insert(id.0, faces);
        }
        self.water_faces.get(&id.0).map_or(&[], Vec::as_slice)
    }

    /// Object `id`'s upward faces whose pictures the pack names as land grounds, in its own space,
    /// with their terrain types, read once.
    fn ground_faces(&mut self, store: &RetailDatStore, id: DataId) -> &[([Vec3; 3], u8)] {
        if !self.ground_faces.contains_key(&id.0) {
            let mut out = Vec::new();
            for part in &object_parts(store, id) {
                let Some(g) = decode::<GfxObj>(store, DbType::GfxObj, part.gfxobj) else {
                    continue;
                };
                let grounds: Vec<Option<u8>> = g
                    .surfaces
                    .iter()
                    .map(|s| {
                        self.ground_of(store, *s)
                            .filter(|t| !WATER_GROUNDS.contains(t))
                    })
                    .collect();
                if grounds.iter().all(Option::is_none) {
                    continue;
                }
                for p in &g.polygons {
                    let Some(ground) = grounds.get(usize::from(p.pos_surface)).copied().flatten()
                    else {
                        continue;
                    };
                    let at: Vec<Vec3> = p
                        .vertex_ids
                        .iter()
                        .filter_map(|&v| g.vertex_array.vertices.get(usize::from(v)))
                        .map(|v| {
                            part.transform.transform_point3(Vec3::new(
                                v.position.x,
                                v.position.y,
                                v.position.z,
                            ))
                        })
                        .collect();
                    // A polygon's fan of triangles.
                    for k in 1..at.len().saturating_sub(1) {
                        out.push(([at[0], at[k], at[k + 1]], ground));
                    }
                }
            }
            self.ground_faces.insert(id.0, out);
        }
        self.ground_faces.get(&id.0).map_or(&[], Vec::as_slice)
    }

    /// The pack's land grounds on object `id` placed at `at`, for the cover, as the object that
    /// is placed next.
    fn place_ground(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        at: &Affine3A,
    ) {
        if self.pack.is_none() {
            return;
        }
        let object = self.next_object;
        let faces = self.ground_faces(store, id).to_vec();
        engine
            .model_ground
            .extend(
                faces
                    .into_iter()
                    .map(|(t, ground)| crate::model_ground::GroundTri {
                        object,
                        at: t.map(|p| at.transform_point3(p)),
                        ground,
                    }),
            );
    }

    /// The pack's water ground on object `id` placed at `at`, for the ripples, as the object that
    /// is placed next.
    fn place_water(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        at: &Affine3A,
    ) {
        if self.pack.is_none() {
            return;
        }
        let object = self.next_object;
        let faces = self.water_faces(store, id).to_vec();
        for (lo, hi) in faces {
            let z = (lo.z + hi.z) * 0.5;
            let corners = [
                Vec3::new(lo.x, lo.y, z),
                Vec3::new(hi.x, lo.y, z),
                Vec3::new(lo.x, hi.y, z),
                Vec3::new(hi.x, hi.y, z),
            ]
            .map(|c| at.transform_point3(c));
            let (min, max) = corners.iter().fold(
                (corners[0].truncate(), corners[0].truncate()),
                |(lo, hi), c| (lo.min(c.truncate()), hi.max(c.truncate())),
            );
            engine.model_water.push(crate::water::ModelWater {
                object,
                min,
                max,
                level: corners.iter().map(|c| c.z).sum::<f32>() * 0.25,
            });
        }
    }

    /// Setup `id`'s basin water and where its own streams meet it, read once.
    pub fn pools_of(&mut self, store: &RetailDatStore, id: DataId) -> &crate::fountains::Pools {
        self.pool_faces.entry(id.0).or_insert_with(|| {
            let faces = crate::fountains::pool_faces(store, id);
            let spills = crate::fountains::spills(store, id, &faces);
            (faces, spills)
        })
    }

    /// A new object number, for selection.
    pub fn next_object(&mut self) -> u32 {
        let object = self.next_object;
        self.next_object += 1;
        object
    }

    /// The pack's model for retail object `id` (a setup or a graphics object), its levels linked:
    /// what a server's object or one of its parts is drawn as in place of the files' own. Where
    /// the pack has several looks for it, the object numbered `pick` is drawn as one of them; in
    /// landblock `block` (as `0xXXYY`, when known), as its local stand-in there if it has one.
    pub fn pack_object(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        pick: u32,
        block: Option<u16>,
    ) -> Option<MeshId> {
        let look = self.object_look(store, id, pick, block)?;
        self.pack_mesh(engine, Some(store), id, look)
            .map(|(m, _)| m)
    }

    /// [`Self::pack_object`], for a creature when `creature`: none where the model came from a
    /// pack other than the built-in one, which gives creatures nothing.
    pub fn pack_object_for(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        pick: u32,
        block: Option<u16>,
        creature: bool,
    ) -> Option<MeshId> {
        let mesh = self.pack_object(engine, store, id, pick, block)?;
        let look = self.object_look(store, id, pick, block)?;
        (!creature || !self.pack_added.contains(&(id.0, look))).then_some(mesh)
    }

    /// The least scale the object numbered `pick` in `block` is drawn at as the pack's model for
    /// retail object `id` ([`Self::pack_object`], which finds the model first); 0 where it names none.
    #[must_use]
    pub fn pack_least_scale(
        &self,
        store: &RetailDatStore,
        id: DataId,
        pick: u32,
        block: Option<u16>,
    ) -> f32 {
        self.object_look(store, id, pick, block)
            .and_then(|look| self.pack_least.get(&(id.0, look)).copied())
            .unwrap_or(0.0)
    }

    /// The look a server's object `id` numbered `pick` is drawn as: its local stand-in in `block`,
    /// else one of the pack's looks for it.
    fn object_look(
        &self,
        store: &RetailDatStore,
        id: DataId,
        pick: u32,
        block: Option<u16>,
    ) -> Option<usize> {
        let pack = self.pack.as_ref()?;
        Some(
            block
                .and_then(|b| self.local_look(store, id, b))
                .unwrap_or_else(|| pack.look_of(id, pick)),
        )
    }

    /// The near level of look `look` of the pack's model for retail object `id`, its coarser
    /// levels linked at the pack's distances and its level of pictures (an impostor) past its last
    /// level of shape ([`Self::cards_from`], none for one that [`wears_retail`]); made once. With
    /// it, how the wind sways it.
    fn pack_mesh(
        &mut self,
        engine: &mut Engine,
        store: Option<&RetailDatStore>,
        id: DataId,
        look: usize,
    ) -> Option<(MeshId, u32)> {
        // Made while wearing, its levels are marked: kept apart from the same model made clean.
        let key = (id.0, look | (self.wearing as usize) << WORN_LOOK_SHIFT);
        if let Some(m) = self.pack_meshes.get(&key) {
            return *m;
        }
        let pack = Arc::clone(self.pack.as_ref()?);
        let Some(model) = pack.model_for_look(id, || self.print_of(store, id), look) else {
            if pack.model(id).is_some() {
                self.stats.pack_unmatched += 1;
                self.pack_meshes.insert(key, None);
            }
            return None;
        };
        if model.least_scale > 0.0 {
            self.pack_least.insert((id.0, look), model.least_scale);
        }
        if pack.pack.is_added(model) {
            self.pack_added.insert((id.0, look));
        }
        // Levels drawn as geometry; a level of shadows alone is skipped, and a level of pictures
        // from round the model ends the chain.
        let mut lods: Vec<&crate::pack::PackLod> = model
            .lods
            .iter()
            .take_while(|l| l.views.is_none())
            .filter(|l| !l.shadows_only)
            .collect();
        let card = (self.cards_from > 0.0 && !lods.iter().any(|l| wears_retail(l)))
            .then(|| model.lods.iter().find(|l| l.views.is_some()))
            .flatten()
            .and_then(|l| self.pack_lod(engine, l, model.foliage, None, 0));
        // An open-ended last level the card takes over where it begins would never be drawn
        // alone: the level before crossfades to the card itself.
        let n = lods.len();
        if card.is_some()
            && self.cards_from <= 1.0
            && n > 1
            && !lods[n - 1].distance.is_finite()
            && lods[n - 2].distance >= CARD_LEAST
        {
            lods.pop();
        }
        let mut meshes = Vec::with_capacity(lods.len());
        for lod in &lods {
            meshes.push(self.pack_lod(
                engine,
                lod,
                model.foliage,
                store.map(|s| (s, id)),
                self.wearing,
            ));
        }
        if let Some(c) = card {
            engine.scene.set_billboard(c, crate::scene::IMPOSTOR_MODE);
        }
        self.pack_cards.insert((id.0, look), card);
        let first = meshes.first().copied().flatten();
        for (k, lod) in lods.iter().enumerate() {
            let Some(at) = meshes[k] else { continue };
            match meshes.get(k + 1) {
                Some(next) => engine.scene.set_lod(at, *next, lod.distance),
                None if card.is_some() => {
                    let begun = k
                        .checked_sub(1)
                        .map_or(CARD_LEAST, |j| lods[j].distance.max(CARD_LEAST));
                    let from = if lod.distance.is_finite() {
                        lod.distance
                    } else {
                        begun * self.cards_from
                    };
                    engine.scene.set_lod(at, card, from);
                }
                // Without a card the last level of shape stays out to the loaded land's edge.
                None => {}
            }
        }
        // The last level of shape gives way in the sun's shadows to the pack's light solid one.
        if let (Some(&Some(last)), Some(shape)) = (meshes.last(), shadow_shape(model)) {
            if let Some(m) = self.pack_lod(engine, shape, model.foliage, None, 0) {
                engine.scene.insert_shadow_shape(last, m, CARD_LEAST);
            }
        }
        if first.is_some() {
            self.stats.pack_models += 1;
        }
        // The wind's hold, by the near level's height.
        let height = meshes
            .first()
            .copied()
            .flatten()
            .and_then(|m| engine.scene.mesh(m))
            .map_or(0.0, |m| m.center.z + m.radius);
        let sway = if model.wind > 0.0 && height > 0.05 {
            crate::scene::sway(model.wind, height)
        } else {
            0
        };
        let out = first.map(|f| (f, sway));
        self.pack_meshes.insert(key, out);
        out
    }

    /// The pack's model for retail object `id` in the pieces it wakes by, picked as
    /// [`Self::pack_object`] picks it; `None` for a model that does not wake. Made once.
    pub fn pack_waking(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        pick: u32,
        block: Option<u16>,
    ) -> Option<crate::waking::WakingMeshes> {
        let look = self.object_look(store, id, pick, block)?;
        if let Some(w) = self.pack_wakings.get(&(id.0, look)) {
            return w.clone();
        }
        let pack = Arc::clone(self.pack.as_ref()?);
        let made = pack
            .model_for_look(id, || self.print_of(Some(store), id), look)
            .and_then(|model| {
                let waking = model.waking.as_ref()?;
                let still = self.pack_piece(engine, store, model, None)?;
                let pieces = (0..waking.pieces.len())
                    .map(|k| self.pack_piece(engine, store, model, u16::try_from(k).ok()))
                    .collect();
                Some(crate::waking::WakingMeshes {
                    model: Arc::clone(waking),
                    still,
                    pieces,
                })
            });
        self.pack_wakings.insert((id.0, look), made.clone());
        made
    }

    /// The primitives of `piece` of a pack model (none: what stands still), its levels linked.
    fn pack_piece(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        model: &pyreal_art_pack::PackModel,
        piece: Option<u16>,
    ) -> Option<MeshId> {
        let levels: Vec<(f32, Option<MeshId>)> = model
            .lods
            .iter()
            .take_while(|l| l.views.is_none())
            .filter(|l| !l.shadows_only)
            .map(|l| {
                let own = crate::pack::PackLod {
                    primitives: l
                        .primitives
                        .iter()
                        .filter(|p| p.piece == piece)
                        .cloned()
                        .collect(),
                    ..l.clone()
                };
                let mesh = self.pack_lod(engine, &own, model.foliage, Some((store, model.id)), 0);
                (l.distance, mesh)
            })
            .collect();
        for w in levels.windows(2) {
            if let Some(at) = w[0].1 {
                engine.scene.set_lod(at, w[1].1, w[0].0);
            }
        }
        levels.first()?.1
    }

    /// Pack mesh `base` drawn in a server object's dress: each primitive bound to a plain retail
    /// surface takes that surface in the object's palette and pictures, as retail's own part
    /// would; the rest keep the pack's materials. Made once per dress; its near level alone.
    pub fn pack_dressed(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        base: MeshId,
        dress: &Dress,
    ) -> MeshId {
        if dress.is_plain() || !self.pack_skins.contains_key(&base.0) {
            return base;
        }
        let key = (base.0, dress.clone());
        if let Some(m) = self.pack_dressed.get(&key) {
            return m.unwrap_or(base);
        }
        let (subs, skins, own) = self.pack_skins.get(&base.0).cloned().unwrap_or_default();
        let draws: Vec<Option<(u32, PipelineKind)>> = subs
            .iter()
            .enumerate()
            .map(|(k, sub)| {
                let mine = own.get(k).copied().flatten();
                let Some(sf) = skins.get(k).copied().flatten() else {
                    return mine;
                };
                self.material_dressed(engine, store, sf, sub.sides == Sides::Both, dress)
                    .map(|(m, f)| (m, pipeline_for(f, sub.sides)))
                    .or(mine)
            })
            .collect();
        let made = engine
            .scene
            .add_mesh_variant(base, &subs, |k| draws.get(k).copied().flatten())
            .ok();
        if made.is_some() {
            self.dressed_made += 1;
        }
        self.pack_dressed.insert(key, made);
        made.unwrap_or(base)
    }

    /// The level of pictures of the pack's model for retail object `id` (its first look), when it
    /// has one.
    fn far_card(&mut self, engine: &mut Engine, id: DataId) -> Option<MeshId> {
        if !self.pack_cards.contains_key(&(id.0, 0)) {
            self.pack_mesh(engine, None, id, 0)?;
        }
        self.pack_cards.get(&(id.0, 0)).copied().flatten()
    }

    /// One level of a pack model in the pools, each primitive with its own material; one whose
    /// material names a retail surface draws that surface of `retail`'s object.
    fn pack_lod(
        &mut self,
        engine: &mut Engine,
        lod: &crate::pack::PackLod,
        foliage: bool,
        retail: Option<(&RetailDatStore, DataId)>,
        wear: u32,
    ) -> Option<MeshId> {
        let mut mesh = crate::pack::lod_mesh(lod);
        if let (true, Some(pack)) = (foliage, self.pack.as_ref()) {
            crate::leaf_cards::trim(&mut mesh, lod, &pack.pack.images, &mut self.leaf_cards);
        }
        // A remade room's or a building's model takes Wear Patterns' stain as the retail one would.
        crate::asset::mesh::wear(&mut mesh, wear);
        if retail.is_some_and(|(_, id)| id == crate::police_box::SETUP) {
            crate::police_box::band(&mut mesh);
        }
        if mesh.indices.is_empty() {
            return None;
        }
        let mut draws = self.pack_materials(engine, lod, &mesh, foliage);
        let mut skins = vec![None; lod.primitives.len()];
        if let Some((store, id)) = retail {
            for (k, p) in lod.primitives.iter().enumerate() {
                let Some(r) = p.material.retail else {
                    continue;
                };
                let both = mesh
                    .submeshes
                    .get(k)
                    .is_some_and(|s| s.sides == Sides::Both);
                let surface =
                    r.id.map(DataId)
                        .or_else(|| retail_surface_of(store, id, r.part, r.surface));
                if !p.material.coverage && r.matter == pyreal_art_pack::gltf::SkinMatter::default()
                {
                    skins[k] = surface;
                }
                let mut made =
                    surface.and_then(|sf| self.skin_surface(engine, store, sf, both, r.matter));
                // An overlay drawing the surface is cut where it does not cover: a copy of the
                // surface's material drawn as a cut-out, which no ray meets.
                if p.material.coverage {
                    made = made.and_then(|(m, f)| {
                        let mut record = *engine.materials.material(m)?;
                        record.flags |= flags::CUTOUT;
                        record.alpha_cutoff = 0.0;
                        let copy = engine.materials.add_material(record).ok()?;
                        self.stats.materials += 1;
                        Some((copy, f | flags::CUTOUT))
                    });
                }
                if let (Some((m, f)), Some(sub), Some(d)) =
                    (made, mesh.submeshes.get(k), draws.get_mut(k))
                {
                    *d = Some((m, pipeline_for(f, sub.sides)));
                }
            }
        }
        let id = engine
            .scene
            .add_mesh(&engine.gpu, &mesh, |k| draws.get(k).copied().flatten())
            .ok()?;
        self.stats.pack_meshes += 1;
        if skins.iter().any(Option::is_some) {
            self.pack_skins.insert(id.0, (mesh.submeshes, skins, draws));
        }
        Some(id)
    }

    /// A level of ground cover in the pools, drawn by the cover pass rather than the cull's
    /// buckets: each primitive's material is written into its vertices, and its index range
    /// (pool-absolute) and material handed back. `pictures` stands in for the level's pictures
    /// (a card baked here, not in the pack): its colour and normal slots.
    pub fn cover_level(
        &mut self,
        engine: &mut Engine,
        lod: &crate::pack::PackLod,
        foliage: bool,
        pictures: Option<(u32, u32)>,
    ) -> Option<Vec<(u32, u32, u32)>> {
        let mut mesh = crate::pack::lod_mesh(lod);
        if mesh.indices.is_empty() {
            return None;
        }
        if let Some((colour, normal)) = pictures {
            // The baked card's pictures are no pack image: name them for the cache.
            for p in &lod.primitives {
                for (i, slot, part) in [
                    (p.material.base_color_image, colour, "colour"),
                    (p.material.normal_image, normal, "data"),
                ] {
                    if let Some(i) = i {
                        self.textures
                            .insert(TextureKey::Pack(format!("image:{i}:{part}")), Some(slot));
                    }
                }
            }
        }
        let draws = self.pack_materials(engine, lod, &mesh, foliage);
        let mut first_vertex = 0;
        for (k, p) in lod.primitives.iter().enumerate() {
            let n = p.vertices.len() / pyreal_art_pack::VERTEX_FLOATS;
            let material = draws.get(k).copied().flatten().map_or(0, |d| d.0);
            let colours = p
                .vertices
                .as_chunks::<{ pyreal_art_pack::VERTEX_FLOATS }>()
                .0;
            for (v, f) in mesh.vertices[first_vertex..first_vertex + n]
                .iter_mut()
                .zip(colours)
            {
                // Its vertex colour, as the card baked from it takes it.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let shade = (f[12..15].iter().sum::<f32>() / 3.0 * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u32;
                v.extra = [material, shade];
            }
            first_vertex += n;
        }
        let id = engine.scene.add_mesh(&engine.gpu, &mesh, |_| None).ok()?;
        // The cover pass draws it, never an instance: kept from eviction, with its materials.
        engine.scene.pin(id);
        for (m, _) in draws.iter().flatten() {
            engine.materials.pin_material(*m);
        }
        let base = u32::try_from(engine.scene.mesh(id)?.first_index).ok()?;
        self.stats.pack_meshes += 1;
        Some(
            mesh.submeshes
                .iter()
                .zip(&draws)
                .filter_map(|(s, d)| d.map(|(m, _)| (base + s.first_index, s.index_count, m)))
                .collect(),
        )
    }

    /// The first material row of the pack's vista `scene`, laid the first time.
    fn vista(&mut self, engine: &mut Engine, scene: u32) -> Option<u32> {
        if let Some(&first) = self.vista_rows.get(&scene) {
            return Some(first);
        }
        let v = self.pack.as_ref()?.pack.vistas.get(scene as usize)?;
        let first = engine.materials.add_rows(&crate::vista::rows(v)).ok()?;
        self.vista_rows.insert(scene, first);
        Some(first)
    }

    /// Each primitive of a pack level's material and the pipeline it draws with.
    fn pack_materials(
        &mut self,
        engine: &mut Engine,
        lod: &crate::pack::PackLod,
        mesh: &crate::asset::mesh::MeshData,
        foliage: bool,
    ) -> Vec<Option<(u32, PipelineKind)>> {
        let mut draws = Vec::with_capacity(lod.primitives.len());
        for (p, sub) in lod.primitives.iter().zip(&mesh.submeshes) {
            let (mut f, keys) = crate::pack::model_material(&p.material, foliage);
            let mut slot = |k: &Option<TextureKey>, bit: u32| -> u32 {
                match k.as_ref().and_then(|k| self.pack_texture(engine, k)) {
                    Some(s) => s,
                    None => {
                        f &= !bit;
                        crate::asset::material::NO_TEXTURE
                    }
                }
            };
            let textures = [
                slot(&keys[0], flags::HAS_BASE),
                slot(&keys[1], flags::HAS_NORMAL),
                slot(&keys[4], flags::HAS_HEIGHT),
                slot(&keys[2], flags::HAS_ROUGH_METAL),
                slot(&keys[3], flags::HAS_OCCLUSION),
                // Where it glows, as a pack material's glow map (`VIEWS_GLOW_MAP`).
                if lod.views.is_none() {
                    slot(&keys[5], 0)
                } else {
                    crate::asset::material::NO_TEXTURE
                },
            ];
            let glow_map = textures[5] != crate::asset::material::NO_TEXTURE;
            if let Some(v) = p.material.vista.filter(|_| lod.views.is_none()) {
                if let Some(first) = self.vista(engine, v.scene) {
                    let [seen, bent] = crate::pack::vista_pictures(&v)
                        .map(|k| k.and_then(|k| self.pack_texture(engine, &k)))
                        .map(|t| t.unwrap_or(crate::asset::material::NO_TEXTURE));
                    let none = crate::asset::material::NO_TEXTURE;
                    #[allow(clippy::cast_precision_loss)] // a row's number, far under 2^24
                    let record = MaterialRecord {
                        base_color: p.material.base_color,
                        emissive: [1.0, first as f32, 0.0, 0.0],
                        textures: [textures[0], bent, none, seen, none, none],
                        flags: f & (flags::HAS_BASE | flags::TWO_SIDED) | flags::LUMINOUS,
                        roughness: 1.0,
                        pad: crate::asset::material::VIEWS_VISTA,
                        ..MaterialRecord::default()
                    };
                    let material = engine.materials.add_material(record).ok();
                    self.stats.materials += usize::from(material.is_some());
                    draws.push(material.map(|m| (m, pipeline_for(record.flags, sub.sides))));
                    continue;
                }
            }
            let kind = if let Some(m) = p.material.mirror {
                SurfaceKind::of_mirror(m)
            } else if f & flags::FOLIAGE != 0 {
                SurfaceKind::Foliage
            } else {
                SurfaceKind::Plain
            };
            let views = lod.views.map_or(0, |v| {
                f |= flags::IMPOSTOR;
                v.count.min(255) | (v.columns.min(255) << 8)
            });
            // A glowing material is drawn as a luminous surface is, self-lit in its own colour; with
            // a picture of where it glows, past white there alone, and nowhere if that will not load.
            let emissive = if p.material.emissive_image.is_some() && !glow_map {
                0.0
            } else {
                p.material.emissive
            };
            if emissive > 0.0 && !glow_map {
                f |= flags::LUMINOUS;
            }
            // Still water is drawn as a fountain's basin is.
            if p.material.pool {
                f |= flags::POOL;
            }
            // A liquid that moves: its rainbow's seconds a turn, its swirl and its boil.
            let brew = p
                .material
                .brew
                .map_or([0.0; 3], |b| [b.rainbow, b.swirl, b.boil]);
            // A glow that blinks: the seconds of a blink, where it starts in it and its lit share.
            let blink = p
                .material
                .blink
                .filter(|_| p.material.brew.is_none() && emissive > 0.0);
            // A picture that runs on: its repeats a second across and down.
            let scroll = p
                .material
                .scroll
                .filter(|_| p.material.brew.is_none() && blink.is_none() && views == 0);
            let views = views
                | if p.material.brew.is_some() {
                    crate::asset::material::VIEWS_BREW
                } else if blink.is_some() {
                    crate::asset::material::VIEWS_BLINK
                } else if scroll.is_some() {
                    crate::asset::material::VIEWS_SCROLL
                } else {
                    0
                }
                | if glow_map {
                    crate::asset::material::VIEWS_GLOW_MAP
                } else {
                    0
                };
            let brew = blink.map_or(brew, |b| [b.period, b.phase, b.on]);
            let brew = scroll.map_or(brew, |[u, v]| [u, v, 0.0]);
            let record = MaterialRecord {
                base_color: p.material.base_color,
                emissive: [emissive, brew[0], brew[1], brew[2]],
                textures,
                flags: f,
                kind: kind.index(),
                roughness: p.material.roughness,
                metal: if p.material.mirror.is_some() {
                    1.0
                } else {
                    p.material.metallic
                },
                // An overlay with no cut of its own is cut by its coverage alone.
                alpha_cutoff: p.material.alpha_cutoff.unwrap_or(if p.material.coverage {
                    0.0
                } else {
                    0.5
                }),
                pad: views,
            };
            let material = engine.materials.add_material(record).ok();
            self.stats.materials += usize::from(material.is_some());
            if let Some(m) = material.filter(|_| scroll.is_some()) {
                engine.scene.mark_scrolling(m);
            }
            draws.push(material.map(|m| (m, pipeline_for(f, sub.sides))));
        }
        draws
    }

    /// An animated static's parts (setup `id`, whose host is `host`): instances moved each frame
    /// to where its animation puts them ([`crate::particles::Particles::pose`]).
    fn place_animated(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        host: usize,
        foliage: bool,
        cell: u32,
    ) -> usize {
        let object = self.next_object;
        self.next_object += 1;
        let Some(setup) = decode::<pyreal_assets::Setup>(store, DbType::Setup, id) else {
            return 0;
        };
        let mut placed = Vec::new();
        let scrolls = crate::asset::object::script_scroll(store, &setup);
        for (k, &g) in setup.parts.iter().enumerate() {
            let Some(gfx) = crate::asset::object::near_mesh(store, g) else {
                continue;
            };
            let scroll = scrolls.get(k).copied().flatten();
            let mesh = if scroll.is_some() {
                self.scrolled_mesh(engine, store, gfx, scroll)
            } else {
                self.mesh(engine, store, gfx, foliage).inspect(|&mesh| {
                    self.link_degrades(engine, store, mesh, gfx, foliage);
                })
            };
            let Some(mesh) = mesh else {
                continue;
            };
            let Some(p) = engine.particles.hosts[host].driver.part_array.parts.get(k) else {
                continue;
            };
            let transform = crate::body::part_affine(&p.pos, p.gfxobj_scale);
            if let Ok(i) = engine.scene.add_instance(Instance {
                mesh,
                transform,
                previous: transform,
                object,
                cell,
                sway: 0,
            }) {
                self.placed.push(i);
                placed.push((k, i));
            }
        }
        let n = placed.len();
        engine.particles.hosts[host].instances = placed;
        self.stats.instances += n;
        n
    }

    /// [`Self::place_object`] seen through cell slot `cell`.
    pub fn place_object_in(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        at: Affine3A,
        foliage: bool,
        cell: u32,
    ) -> usize {
        self.place_object_as(engine, store, id, at, foliage, cell, None)
    }

    /// The look of the pack's dated stand-in for object `id` placed `local` (block metres) in
    /// block `(bx, by)` today ([`crate::pack::EnginePack::dated_look`]), if there is one.
    #[must_use]
    pub fn dated_look(
        &self,
        store: &RetailDatStore,
        id: DataId,
        (bx, by): (i32, i32),
        local: glam::Vec3,
    ) -> Option<usize> {
        let today = self.today?;
        self.pack.as_ref()?.dated_look(
            id,
            || self.print_of(Some(store), id),
            block_id(bx, by),
            [local.x, local.y],
            today,
        )
    }

    /// The look of the pack's local stand-in for static `id` placed in landblock `block` (as
    /// `0xXXYY`, [`crate::pack::EnginePack::local_look`]), if there is one.
    #[must_use]
    pub fn local_look(&self, store: &RetailDatStore, id: DataId, block: u16) -> Option<usize> {
        self.pack
            .as_ref()?
            .local_look(id, || self.print_of(Some(store), id), block)
    }

    /// The look of object `id` placed `local` (block metres) in block `(bx, by)` where the pack
    /// has several: by where it stands in the world, so the block draws it alike each time.
    #[must_use]
    pub fn standing_look(
        &self,
        id: DataId,
        (bx, by): (i32, i32),
        local: glam::Vec3,
    ) -> Option<usize> {
        let pack = self.pack.as_ref()?;
        (pack.pack.looks(id) > 1).then(|| {
            let pick = u32::from(block_id(bx, by))
                ^ local.x.to_bits().rotate_left(5)
                ^ local.y.to_bits().rotate_left(16)
                ^ local.z.to_bits().rotate_left(27);
            pack.look_of(id, pick)
        })
    }

    /// The look of the pack's bare-land model for object `id` placed `local` (block metres) on
    /// `land`, where the ground under it is neither snow nor ice
    /// ([`crate::pack::EnginePack::bare_look`]).
    #[must_use]
    pub fn bare_look(
        &self,
        store: &RetailDatStore,
        id: DataId,
        land: Option<&crate::land::BlockLand>,
        local: glam::Vec3,
    ) -> Option<usize> {
        let snowy = self.snowy_types?;
        let look = self
            .pack
            .as_ref()?
            .bare_look(id, || self.print_of(Some(store), id))?;
        // The nearest of its block's vertices.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let v = |m: f32| ((m / CELL_SIZE).round().max(0.0) as usize).min(8);
        let word = land?.terrain[v(local.x) * 9 + v(local.y)];
        let t = pyreal_terrain::land::water::terrain_type(word);
        ((snowy >> t) & 1 == 0).then_some(look)
    }

    /// [`Self::place_object_in`] as look `look` of the pack's model where one is named (a dated
    /// stand-in or a bare-land look), else as the look where it stands picks.
    #[allow(clippy::too_many_arguments)]
    pub fn place_object_as(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        at: Affine3A,
        foliage: bool,
        cell: u32,
        look: Option<usize>,
    ) -> usize {
        self.place_water(engine, store, id, &at);
        self.place_ground(engine, store, id, &at);
        match self.dated_lights(id, look) {
            Some(lights) => self.place_dated_lamps(engine, &lights, &at, cell),
            None => self.place_lamps(engine, store, id, &at, cell),
        }
        // A static with several looks takes one by where it stands.
        let look = look.unwrap_or_else(|| {
            self.pack.as_ref().map_or(0, |p| {
                let t = at.translation;
                p.look_of(
                    id,
                    t.x.to_bits() ^ t.y.to_bits().rotate_left(11) ^ t.z.to_bits().rotate_left(22),
                )
            })
        });
        // The pack model drawn for it may bring its own fountain water.
        let fountain = self.pack.as_ref().and_then(|p| {
            p.model_for_look(id, || self.print_of(Some(store), id), look)
                .and_then(|m| m.fountain.clone())
        });
        let animated = self.place_particles(engine, store, id, &at, cell, fountain.as_ref());
        if let Some((mesh, sway)) = self
            .pack
            .is_some()
            .then(|| self.pack_mesh(engine, Some(store), id, look))
            .flatten()
        {
            let object = self.next_object();
            let placed = self.add_instance(
                engine,
                Instance {
                    sway: if cell == OUTSIDE { sway } else { 0 },
                    ..Instance::at(mesh, at, object, cell)
                },
            );
            self.stats.instances += usize::from(placed);
            return usize::from(placed);
        }
        if let Some(n) = self.place_later(engine, store, id, at, foliage, cell) {
            return n;
        }
        if let Some(host) = animated {
            return self.place_animated(engine, store, id, host, foliage, cell);
        }
        let object = self.next_object;
        self.next_object += 1;
        let parts = object_parts_scrolled(store, id);
        let plain: Vec<_> = parts.iter().map(|(p, _)| *p).collect();
        let wind = self.retail_wind(id, cell, &plain);
        let mut n = 0;
        for (part, scroll) in parts {
            let transform = at * part.transform;
            let mesh = if scroll.is_some() {
                self.scrolled_mesh(engine, store, part.gfxobj, scroll)
            } else {
                self.mesh(engine, store, part.gfxobj, foliage).map(|mesh| {
                    let mesh =
                        self.web_variant(engine, store, part.gfxobj, mesh, &transform, foliage);
                    self.link_degrades(engine, store, mesh, part.gfxobj, foliage);
                    mesh
                })
            };
            let Some(mesh) = mesh else {
                continue;
            };
            if self.add_instance(
                engine,
                Instance {
                    mesh,
                    transform,
                    previous: transform,
                    object,
                    cell,
                    sway: wind.map_or(0, |w| retail_sway(engine, mesh, w)),
                },
            ) {
                n += 1;
            }
        }
        self.stats.instances += n;
        n
    }

    /// Part `gfxobj`'s near mesh with its chain linked, every level's pictures scrolling `scroll`
    /// repeats a second ([`Dress::scrolling`]).
    fn scrolled_mesh(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        gfxobj: DataId,
        scroll: Option<[f32; 2]>,
    ) -> Option<MeshId> {
        let dress = Dress::scrolling(scroll);
        let mesh = self.mesh_dressed(engine, store, gfxobj, &dress)?;
        self.link_degrades_dressed(engine, store, mesh, gfxobj, false, &dress);
        Some(mesh)
    }

    /// How much the wind moves retail object `id` drawn with its own `parts` in cell slot `cell`:
    /// the pack's `[[sway]]` outdoors, where every part stands upright at the object's foot.
    fn retail_wind(
        &self,
        id: DataId,
        cell: u32,
        parts: &[crate::asset::object::Part],
    ) -> Option<f32> {
        if cell != OUTSIDE {
            return None;
        }
        let wind = self.pack.as_ref()?.pack.sway(id)?;
        parts
            .iter()
            .all(|p| {
                p.transform.translation.length() < 0.01 && p.transform.z_axis.normalize().z > 0.99
            })
            .then_some(wind)
    }
}

/// The sway word of a retail part drawn as `mesh` that the wind moves `wind`, by its height.
fn retail_sway(engine: &Engine, mesh: MeshId, wind: f32) -> u32 {
    let height = engine
        .scene
        .mesh(mesh)
        .map_or(0.0, |m| m.center.z + m.radius);
    if height > 0.05 {
        crate::scene::sway(wind, height)
    } else {
        0
    }
}

impl AssetLoader {
    /// Prop `id` drawn from End of Retail's files beside the older world `store`, where it is one
    /// of [`crate::later_models::MODELS`] and those files hold it: the instances it made. `None`
    /// leaves it to the world's own records.
    fn place_later(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        at: Affine3A,
        foliage: bool,
        cell: u32,
    ) -> Option<usize> {
        let tinted = crate::later_models::listed(id)?;
        let later = self
            .later_models
            .get_or_insert_with(|| crate::later_models::LaterModels::of(store))
            .as_mut()?;
        let parts = object_parts(later.store(), id);
        if parts.is_empty() {
            return None;
        }
        // Classic Ground Coloring keeps the older colours, as it does for End of Retail's rooms.
        let classic = crate::ground_tint::coloring() == crate::ground_tint::GroundColoring::Classic;
        let fits = (tinted && classic).then(|| later.fits(store, id));
        let later_store = later.store().clone();
        let object = self.next_object();
        let wind = self.retail_wind(id, cell, &parts);
        let mut n = 0;
        for part in parts {
            let tint = fits.as_deref().map(|f| (id, f));
            let Some(mesh) = self.later_mesh(engine, &later_store, part.gfxobj, foliage, tint)
            else {
                continue;
            };
            let transform = at * part.transform;
            if self.add_instance(
                engine,
                Instance {
                    mesh,
                    transform,
                    previous: transform,
                    object,
                    cell,
                    sway: wind.map_or(0, |w| retail_sway(engine, mesh, w)),
                },
            ) {
                n += 1;
            }
        }
        self.stats.instances += n;
        self.stats.later_model_parts += n;
        Some(n)
    }

    /// Part `gfxobj` of a server's object of setup `setup` drawn from End of Retail's files beside
    /// an older world, where the setup is one of [`crate::later_models::MODELS`] drawn untinted
    /// and those files hold the part; `None` leaves it to the world's own records.
    pub fn later_part(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        setup: DataId,
        gfxobj: DataId,
    ) -> Option<MeshId> {
        if crate::later_models::listed(setup)? {
            return None;
        }
        let later = self
            .later_models
            .get_or_insert_with(|| crate::later_models::LaterModels::of(store))
            .as_ref()?;
        let later_store = later.store().clone();
        let mesh = self.later_mesh(engine, &later_store, gfxobj, false, None)?;
        self.stats.later_model_parts += 1;
        Some(mesh)
    }

    /// End of Retail's graphics object `id` beside an older world, each picture tinted by the
    /// fit `tint` gives it (the prop and its fits by picture).
    fn later_mesh(
        &mut self,
        engine: &mut Engine,
        later: &RetailDatStore,
        id: DataId,
        foliage: bool,
        tint: Option<(DataId, &HashMap<u32, crate::later_rooms::Fit>)>,
    ) -> Option<MeshId> {
        let key = (id.0, tint.map_or(0, |t| t.0 .0));
        if let Some(m) = self.later_model_meshes.get(&key) {
            return *m;
        }
        let made = decode::<GfxObj>(later, DbType::GfxObj, id).and_then(|obj| {
            let mesh = gfxobj_mesh(&obj);
            if mesh.indices.is_empty() {
                return None;
            }
            let draws: Vec<Option<(u32, PipelineKind)>> = mesh
                .submeshes
                .iter()
                .map(|s| {
                    let surface = s.surface?;
                    let fit = tint.and_then(|(_, fits)| {
                        let picture = self.surface_texture(later, surface)?;
                        fits.get(&picture.0).map(crate::later_rooms::Fit::key)
                    });
                    let m = self.later_model_material(
                        engine,
                        later,
                        surface,
                        s.sides == Sides::Both,
                        foliage,
                        fit,
                    )?;
                    Some((m.0, pipeline_for(m.1, s.sides)))
                })
                .collect();
            let made = engine
                .scene
                .add_mesh(&engine.gpu, &mesh, |k| draws.get(k).copied().flatten())
                .ok()?;
            self.submeshes.insert(made.0, mesh.submeshes);
            Some(made)
        });
        if made.is_some() {
            self.stats.meshes += 1;
        } else {
            self.stats.empty_meshes += 1;
        }
        self.later_model_meshes.insert(key, made);
        made
    }

    /// End of Retail's surface `surface` beside an older world, with End of Retail's picture and
    /// the pack's material for it, the picture tinted by `fit`.
    fn later_model_material(
        &mut self,
        engine: &mut Engine,
        later: &RetailDatStore,
        surface: DataId,
        two_sided: bool,
        foliage: bool,
        fit: Option<crate::later_rooms::FitKey>,
    ) -> Option<(u32, u32)> {
        let key = (surface.0, two_sided, fit);
        if let Some(m) = self.later_model_materials.get(&key) {
            return *m;
        }
        let made = decode::<Surface>(later, DbType::Surface, surface).and_then(|s| {
            let picture = s.orig_texture_id;
            if foliage
                && s.surface_type & st::BASE1_CLIPMAP != 0
                && self.kinds.kind(picture) == SurfaceKind::Plain
            {
                if let Some(t) = picture {
                    self.kinds.insert(t, SurfaceKind::Foliage);
                }
            }
            let mut pack = self.overrides.maps_for(surface, picture, &[], false, &|t| {
                self.print_in(Some(later), t, true)
            });
            if let Some(c) = crate::asset::material::untextured_colour(&s) {
                pack = self.overrides.solid_maps(surface, c);
            }
            if fit.is_some() {
                // The picture is End of Retail's, tinted; the pack's own would lose the tint.
                pack.base = None;
            }
            if pack != PackMaps::default() {
                self.stats.pack_surfaces += 1;
            }
            let mut desc = describe_surface(&s, two_sided, None, &self.kinds, pack);
            // The world's files hold other pictures under some of these ids.
            if let Some(TextureKey::Dat { id, clip_map, .. }) = desc.base {
                desc.base = Some(TextureKey::LaterModel { id, clip_map, fit });
            }
            self.add_material(engine, later, &desc)
        });
        self.later_model_materials.insert(key, made);
        made
    }

    /// The mesh of a room: its cell structure against its surface list, its portals left open.
    /// Rooms of one building type share it.
    /// Room `d`'s slots drawn with End of Retail's picture beside an older world
    /// ([`crate::later_rooms`]); all `None` elsewhere.
    fn later_slots(
        &mut self,
        store: &RetailDatStore,
        d: &DecodedCell,
    ) -> Vec<Option<crate::later_rooms::LaterSlot>> {
        let rooms = self
            .later_rooms
            .get_or_insert_with(|| crate::later_rooms::LaterRooms::of(store));
        match rooms {
            Some(r) => r.slots(store, d),
            None => vec![None; d.cell.surfaces.len()],
        }
    }

    /// The world's room surface `surface` drawn with End of Retail's picture `later` (its pack
    /// material End of Retail's), `tinted` toward the older picture or not.
    fn later_material(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        surface: DataId,
        two_sided: bool,
        later: &crate::later_rooms::LaterSlot,
        tinted: bool,
    ) -> Option<(u32, u32)> {
        let key = (surface.0, later.surface.0, two_sided, tinted);
        if let Some(m) = self.later_materials.get(&key) {
            return *m;
        }
        let later_store = self.later_rooms.as_ref()?.as_ref()?.store().clone();
        let made = decode::<Surface>(store, DbType::Surface, surface).and_then(|s| {
            let mut pack =
                self.overrides
                    .maps_for(later.surface, Some(later.picture), &[], false, &|t| {
                        self.print_in(Some(&later_store), t, true)
                    });
            // The picture is End of Retail's, tinted; the pack's own would lose the tint.
            pack.base = None;
            if pack != PackMaps::default() {
                self.stats.pack_surfaces += 1;
            }
            // The world's surface keeps its kind, flags and translucency.
            let mut desc = describe_surface(&s, two_sided, None, &self.kinds, pack);
            desc.base = Some(TextureKey::LaterPicture {
                id: later.picture,
                fit: tinted.then(|| later.fit.key()),
            });
            self.stats.later_room_slots += 1;
            self.add_material(engine, &later_store, &desc)
        });
        self.later_materials.insert(key, made);
        made
    }

    /// The pack's local material for room surface `surface` in landblock `block`, if it has one.
    fn local_of(&self, store: &RetailDatStore, surface: DataId, block: u16) -> Option<usize> {
        let t = self.surface_texture(store, surface)?;
        self.pack
            .as_ref()?
            .pack
            .local_material_for(t, block, || self.print_of(Some(store), t))
    }

    /// The world's room surface `surface` drawn with the pack's local material `local`.
    fn local_material(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        surface: DataId,
        two_sided: bool,
        local: usize,
    ) -> Option<(u32, u32)> {
        let key = (surface.0, local, two_sided);
        if let Some(m) = self.local_materials.get(&key) {
            return *m;
        }
        let pack = self.pack.as_ref().map(|p| Arc::clone(&p.pack));
        let made = pack.and_then(|pack| {
            let s = decode::<Surface>(store, DbType::Surface, surface)?;
            self.stats.pack_surfaces += 1;
            let desc = describe_surface(
                &s,
                two_sided,
                None,
                &self.kinds,
                crate::pack::maps_of(&pack, local),
            );
            self.add_material(engine, store, &desc)
        });
        self.local_materials.insert(key, made);
        made
    }

    /// The pack's remade cell for room `d`, where its files build it as the entry was made for and
    /// it holds a picture the entry hides, or the entry hides none.
    fn remade(
        &self,
        store: &RetailDatStore,
        d: &DecodedCell,
    ) -> Option<pyreal_assets::art_pack::ManifestCell> {
        let c = self.pack.as_ref()?.remade_cell(
            DataId(d.id.0),
            d.cell.environment,
            d.cell.cell_struct,
        )?;
        (c.hide.is_empty()
            || d.cell.surfaces.iter().any(|s| {
                self.surface_texture(store, *s)
                    .is_some_and(|t| c.hide.contains(&t))
            }))
        .then(|| c.clone())
    }

    fn room_mesh(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        d: &DecodedCell,
        #[cfg(feature = "natural-edges")] rounded: Option<&RoomCorners>,
    ) -> Option<MeshId> {
        // The surfaces whose polygons a pack's remade cell draws in their place.
        let hidden: Vec<u32> = self.remade(store, d).map_or_else(Vec::new, |c| {
            d.cell
                .surfaces
                .iter()
                .filter(|s| {
                    self.surface_texture(store, **s)
                        .is_some_and(|t| c.hide.contains(&t))
                })
                .map(|s| s.0)
                .collect()
        });
        let later = self.later_slots(store, d);
        // The pack's local materials for the room's surfaces in its landblock, ahead of the rest.
        let block = d.id.landblock().0;
        let any_local = self
            .pack
            .as_ref()
            .is_some_and(|p| p.pack.materials.iter().any(|m| m.blocks.contains(&block)));
        let locals: Vec<Option<usize>> = d
            .cell
            .surfaces
            .iter()
            .map(|s| any_local.then(|| self.local_of(store, *s, block)).flatten())
            .collect();
        // Classic Ground Coloring tints the pairs drawn tinted; the others are End of Retail's own.
        let classic = crate::ground_tint::coloring() == crate::ground_tint::GroundColoring::Classic;
        let wear = room_wear(d);
        let key = (
            d.cell.environment.0,
            d.cell.cell_struct,
            d.cell.surfaces.iter().map(|s| s.0).collect::<Vec<_>>(),
            later
                .iter()
                .map(|l| l.map_or(0, |l| l.surface.0))
                .collect::<Vec<_>>(),
            classic && later.iter().any(|l| l.is_some_and(|l| l.tinted)),
            hidden.clone(),
            locals.clone(),
            wear,
            #[cfg(feature = "natural-edges")]
            rounded.map_or_else(Vec::new, |r| {
                r.edges.iter().map(corners::Edge::key).collect()
            }),
            #[cfg(not(feature = "natural-edges"))]
            (),
        );
        if let Some(m) = self.cell_meshes.get(&key) {
            return *m;
        }
        #[cfg(feature = "natural-edges")]
        let mut mesh = match rounded {
            Some(r) => r.room.mesh.clone(),
            None => cell_mesh(d.structure(), &d.cell.surfaces),
        };
        #[cfg(not(feature = "natural-edges"))]
        let mut mesh = cell_mesh(d.structure(), &d.cell.surfaces);
        crate::asset::mesh::wear(&mut mesh, wear);
        #[cfg(feature = "natural-edges")]
        let mut laid = Vec::new();
        #[cfg(feature = "natural-edges")]
        if let Some(r) = rounded {
            laid = corners::round(&mut mesh, &|k| r.room.stone[k], &r.edges);
        }
        // A slot's End of Retail picture, by the world's surface (the mesh names surfaces).
        let by_surface: HashMap<u32, crate::later_rooms::LaterSlot> = d
            .cell
            .surfaces
            .iter()
            .zip(&later)
            .filter_map(|(s, l)| Some((s.0, (*l)?)))
            .collect();
        let by_local: HashMap<u32, usize> = d
            .cell
            .surfaces
            .iter()
            .zip(&locals)
            .filter_map(|(s, l)| Some((s.0, (*l)?)))
            .collect();
        let made = (!mesh.indices.is_empty())
            .then(|| {
                let draws: Vec<Option<(u32, PipelineKind)>> = mesh
                    .submeshes
                    .iter()
                    .map(|s| {
                        let surface = s.surface?;
                        if hidden.contains(&surface.0) {
                            return None;
                        }
                        let two_sided = s.sides == Sides::Both;
                        if let Some(&i) = by_local.get(&surface.0) {
                            let m = self.local_material(engine, store, surface, two_sided, i)?;
                            return Some((m.0, pipeline_for(m.1, s.sides)));
                        }
                        let m = match by_surface.get(&surface.0) {
                            Some(l) => self
                                .later_material(
                                    engine,
                                    store,
                                    surface,
                                    two_sided,
                                    l,
                                    classic && l.tinted,
                                )
                                .or_else(|| self.material(engine, store, surface, two_sided)),
                            None => self.material(engine, store, surface, two_sided),
                        }?;
                        Some((m.0, pipeline_for(m.1, s.sides)))
                    })
                    .collect();
                #[cfg(feature = "natural-edges")]
                let drawn = drawn_with(&mesh, &draws);
                #[cfg(feature = "natural-edges")]
                corners::lay(&mut mesh, &laid, |s| {
                    // A room next door's, where this one has none of it.
                    drawn.get(&s).copied().or_else(|| {
                        let local = any_local.then(|| self.local_of(store, s, block)).flatten();
                        match local {
                            Some(i) => self.local_material(engine, store, s, false, i),
                            None => self.material(engine, store, s, false),
                        }
                        .map(|m| m.0)
                    })
                });
                engine
                    .scene
                    .add_mesh(&engine.gpu, &mesh, |k| draws.get(k).copied().flatten())
                    .ok()
            })
            .flatten();
        self.cell_meshes.insert(key, made);
        made
    }

    /// Places one room of a block whose south-west corner is at `origin`: its mesh with its
    /// corners `rounded`, its furniture,
    /// and its volume and portals in the engine's cell graph; its slot.
    pub fn place_cell(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        d: &DecodedCell,
        #[cfg(feature = "natural-edges")] rounded: Option<&RoomCorners>,
        origin: Vec3,
    ) -> u32 {
        let at_block = Affine3A::from_translation(origin);
        let at = at_block * frame_affine(&d.cell.frame);
        let cell = room_cell(d, origin);
        let volume = cell.volume.clone();
        let cuts = !cell.open_to_the_land();
        let slot = engine.cells.add(cell);
        if let Some(v) = volume.as_ref().filter(|_| cuts) {
            let mut words = Vec::new();
            v.write(f32::INFINITY, &mut words);
            if let Ok(first) = engine.scene.add_cut_volume(&engine.gpu, &words) {
                engine.cuts.push(Cut {
                    min: v.min,
                    max: v.max,
                    first,
                    len: u32::try_from(words.len()).unwrap_or(0),
                    slot,
                    written: f32::INFINITY,
                });
            }
        }
        if let Some(mesh) = self.room_mesh(
            engine,
            store,
            d,
            #[cfg(feature = "natural-edges")]
            rounded,
        ) {
            let object = self.next_object;
            self.next_object += 1;
            if self.add_instance(
                engine,
                Instance {
                    mesh,
                    transform: at,
                    previous: at,
                    object,
                    cell: slot,
                    sway: 0,
                },
            ) {
                self.stats.instances += 1;
            }
        }
        let first = self.placed.len();
        // A pack's model in place of the room's hidden polygons; its lamps light all of it.
        if let Some(c) = self.remade(store, d) {
            self.wearing = room_wear(d);
            let made = self.pack_mesh(engine, Some(store), c.model, 0);
            self.wearing = 0;
            if let Some((mesh, _)) = made {
                let top = engine
                    .scene
                    .mesh(mesh)
                    .map(|m| at.transform_point3(m.center).z + m.radius);
                let object = self.next_object;
                self.next_object += 1;
                if self.add_instance(
                    engine,
                    Instance {
                        mesh,
                        transform: at,
                        previous: at,
                        object,
                        cell: slot,
                        sway: 0,
                    },
                ) {
                    self.stats.instances += 1;
                    self.stats.remade_cells += 1;
                }
                if let (Some(top), Some(v)) = (top, &volume) {
                    engine.cells.light_above(slot, top - v.max.z);
                }
            }
        }
        self.stats.cells += 1;
        self.fireboxes = fireboxes_of(
            d.cell
                .static_objects
                .iter()
                .map(|o| (o.id, at_block * object_affine(&o.frame, 1.0))),
        );
        #[allow(clippy::cast_possible_truncation)] // a cell id's high half is its landblock
        let block = (d.cell.id.0 >> 16) as u16;
        for o in d.cell.static_objects.iter().filter(|o| o.id.0 != 0) {
            let placed = at_block * object_affine(&o.frame, 1.0);
            // A cold fireplace lit burns another's fire, as the object about to be placed.
            if let Some(h) =
                crate::flames::lit_hearth(d.cell.id.0, o.id.0).filter(|_| self.lit_hearths)
            {
                self.place_lamps(
                    engine,
                    store,
                    DataId(h.burns_as),
                    &(placed * h.frame()),
                    slot,
                );
            }
            let look = self.local_look(store, o.id, block);
            self.place_object_as(engine, store, o.id, placed, false, slot, look);
            self.stats.cell_statics += 1;
        }
        // The objects a pack's remade cell holds besides the room's own.
        for o in self.remade(store, d).map_or_else(Vec::new, |c| c.statics) {
            let placed = at
                * Affine3A::from_rotation_translation(
                    glam::Quat::from_rotation_z(o.turn),
                    Vec3::from(o.at),
                );
            let look = self.local_look(store, o.id, block);
            self.place_object_as(engine, store, o.id, placed, false, slot, look);
            self.stats.cell_statics += 1;
        }
        self.fireboxes.clear();
        // Furniture and the pack's model (a chandelier under a ceiling cell) reaching past the
        // room's walls are seen through the rooms they reach too.
        for &id in &self.placed[first..] {
            let Some((center, radius)) = engine.scene.instance(id).and_then(|i| {
                let m = engine.scene.mesh(i.mesh)?;
                let t = i.transform.matrix3;
                let scale = t
                    .x_axis
                    .length()
                    .max(t.y_axis.length())
                    .max(t.z_axis.length());
                Some((i.transform.transform_point3(m.center), m.radius * scale))
            }) else {
                continue;
            };
            let seen_through = engine.cells.furniture_slot(slot, center, radius);
            engine.scene.set_cell(id, seen_through);
        }
        slot
    }
}

/// The first words of the room volumes whose boxes overlap `lo..hi`.
fn cuts_over(engine: &Engine, lo: Vec3, hi: Vec3) -> Vec<u32> {
    engine
        .cuts
        .iter()
        .filter(|c| c.min.cmple(hi).all() && c.max.cmpge(lo).all())
        .map(|c| c.first)
        .collect()
}

/// Writes each room volume's reach for this frame (`reach_of`, by its slot), where it has changed.
pub(crate) fn write_cut_reaches(engine: &mut Engine, reach_of: impl Fn(u32) -> f32) {
    for k in 0..engine.cuts.len() {
        let c = engine.cuts[k];
        let reach = reach_of(c.slot);
        if reach.to_bits() == c.written.to_bits() {
            continue;
        }
        let word: Vec<u8> = [c.max.x, c.max.y, c.max.z, reach]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        engine
            .scene
            .cuts
            .write(&engine.gpu.queue, u64::from(c.first) + 1, &word);
        engine.cuts[k].written = reach;
    }
}

/// Takes the cut volumes of the rooms in `slots` out, freeing their words; their boxes.
fn remove_cuts(engine: &mut Engine, slots: &[u32]) -> Vec<(Vec3, Vec3)> {
    let mut gone = Vec::new();
    let mut cuts = std::mem::take(&mut engine.cuts);
    cuts.retain(|c| {
        if slots.contains(&c.slot) {
            engine.scene.cuts.free(u64::from(c.first), u64::from(c.len));
            gone.push((c.min, c.max));
            false
        } else {
            true
        }
    });
    engine.cuts = cuts;
    gone
}

/// Moves every cut volume by `delta`, its words written again from its room's volume.
pub(crate) fn translate_cuts(engine: &mut Engine, delta: Vec3) {
    for k in 0..engine.cuts.len() {
        engine.cuts[k].min += delta;
        engine.cuts[k].max += delta;
        let c = engine.cuts[k];
        let Some(v) = engine.cells.cell(c.slot).and_then(|r| r.volume.as_ref()) else {
            continue;
        };
        let mut words = Vec::new();
        v.write(c.written, &mut words);
        let bytes: Vec<u8> = words
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        engine
            .scene
            .cuts
            .write(&engine.gpu.queue, u64::from(c.first), &bytes);
    }
}

/// Threads decoding the pictures of objects dressed off the frame ([`AssetLoader::defer_pictures`]).
const PICTURE_THREADS: usize = 4;

/// Decodes one picture off the frame.
type PixelsJob = Box<dyn FnOnce() -> Option<Arc<TexturePixels>> + Send + 'static>;

/// A picture being decoded off the frame, its slot given out already.
#[derive(Debug)]
struct WaitingPicture {
    slot: u32,
    job: crate::jobs::Pending<Option<MadeTexture>>,
    /// The pack picture's name, noted as loaded once it is.
    pack: Option<String>,
}

/// The pictures being decoded off the frame, and while an object is dressed that way, the store
/// they are read from and the slots it waits for.
#[derive(Debug, Default)]
struct Pictures {
    jobs: Option<crate::jobs::Jobs>,
    store: Option<Arc<RetailDatStore>>,
    waiting: std::collections::VecDeque<WaitingPicture>,
    // ORDER-OK: looked up by slot.
    slots: std::collections::HashSet<u32>,
    ticket: Vec<u32>,
}

impl Pictures {
    fn jobs(&mut self) -> &crate::jobs::Jobs {
        self.jobs
            .get_or_insert_with(|| crate::jobs::Jobs::named(PICTURE_THREADS, "pictures"))
    }
}

/// Dat pictures decoded ahead of need by the land's planner threads (decoding is most of what
/// placing a block new to the journey costs), and a packed pack's model pictures read ahead, taken
/// by the loader as it meets them. The planners skip what the loader has (it notes each picture it
/// loads, and forgets what it frees).
#[derive(Debug, Default)]
pub struct Prefetch {
    // ORDER-OK: looked up by picture; iterated only to drop the old ones.
    /// Each picture with the age it was decoded at.
    ready: Mutex<HashMap<(u32, bool), Held>>,
    known: Mutex<std::collections::HashSet<(u32, bool)>>,
    /// Bumped at each switch of the square ([`Self::drop_unused`]).
    age: std::sync::atomic::AtomicU64,
    /// The pack's model pictures read ahead from its packed file, where it reads them as drawn.
    pack: Option<PackAhead>,
}

/// The pack's model pictures read ahead, by texture key ([`crate::pack::model_material`]).
#[derive(Debug)]
struct PackAhead {
    pack: Arc<EnginePack>,
    /// Each retail id's pack models, every look.
    // ORDER-OK: looked up by id, never iterated.
    models: HashMap<u32, Vec<usize>>,
    ready: Mutex<HashMap<String, Held>>,
    known: Mutex<std::collections::HashSet<String>>,
}

/// A picture decoded ahead: the age it was decoded at, and its pixels.
type Held = (u64, Arc<TexturePixels>);

/// Pictures held ready at most.
const PREFETCH_HELD: usize = 256;

/// Bytes of pack pictures held ready at most.
const PACK_PREFETCH_BYTES: usize = 192 << 20;

impl Prefetch {
    /// A prefetch that also reads `pack`'s model pictures ahead, where it reads them as drawn.
    #[must_use]
    pub fn with_pack(pack: &Arc<EnginePack>) -> Self {
        let images = &pack.pack.images;
        let lazy = (0..images.len()).any(|i| images.is_packed(i));
        let mut models: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, m) in pack.pack.models.iter().enumerate() {
            models.entry(m.id.0).or_default().push(i);
        }
        Self {
            pack: lazy.then(|| PackAhead {
                pack: Arc::clone(pack),
                models,
                ready: Mutex::new(HashMap::new()),
                known: Mutex::new(std::collections::HashSet::new()),
            }),
            ..Self::default()
        }
    }

    /// Reads the pictures of the pack's models for retail object `id` ahead, those not loaded or
    /// held already.
    fn pack_pictures(&self, id: u32) {
        let Some(ahead) = &self.pack else {
            return;
        };
        let Some(found) = ahead.models.get(&id) else {
            return;
        };
        for &i in found {
            let model = &ahead.pack.pack.models[i];
            for p in model.lods.iter().flat_map(|l| &l.primitives) {
                let (_, keys) = crate::pack::model_material(&p.material, model.foliage);
                let seen = p
                    .material
                    .vista
                    .iter()
                    .flat_map(crate::pack::vista_pictures);
                for key in keys.into_iter().chain(seen).flatten() {
                    let TextureKey::Pack(name) = key else {
                        continue;
                    };
                    let Ok(mut known) = ahead.known.lock() else {
                        return;
                    };
                    if !known.insert(name.clone()) {
                        continue;
                    }
                    drop(known);
                    let held: usize = ahead
                        .ready
                        .lock()
                        .map_or(usize::MAX, |r| r.values().map(|(_, p)| p.byte_size()).sum());
                    let read = (held < PACK_PREFETCH_BYTES)
                        .then(|| ahead.pack.pixels(&name))
                        .flatten();
                    match (read, ahead.ready.lock()) {
                        (Some(px), Ok(mut ready)) => {
                            let age = self.age.load(std::sync::atomic::Ordering::Relaxed);
                            ready.insert(name, (age, Arc::new(px)));
                        }
                        // Too much held, or it will not read: the loader reads it itself.
                        _ => {
                            if let Ok(mut known) = ahead.known.lock() {
                                known.remove(&name);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Takes pack picture `name` when it was read ahead.
    fn take_pack(&self, name: &str) -> Option<Arc<TexturePixels>> {
        let ahead = self.pack.as_ref()?;
        ahead.ready.lock().ok()?.remove(name).map(|r| r.1)
    }

    /// The loader has pack picture `name`, or (`false`) freed it.
    fn note_pack(&self, name: &str, loaded: bool) {
        let Some(Ok(mut known)) = self.pack.as_ref().map(|a| a.known.lock()) else {
            return;
        };
        if loaded {
            known.insert(name.to_owned());
        } else {
            known.remove(name);
        }
    }

    /// Decodes picture `id` ahead, unless it is loaded or held already; whether it did.
    pub fn decode(&self, store: &RetailDatStore, id: DataId, clip_map: bool) -> bool {
        let key = (id.0, clip_map);
        {
            let Ok(mut known) = self.known.lock() else {
                return false;
            };
            if !known.insert(key) {
                return false;
            }
        }
        let Ok(p) = TextureSource::new(store).decode(id, clip_map, None) else {
            return false;
        };
        if let Ok(mut ready) = self.ready.lock() {
            if ready.len() < PREFETCH_HELD {
                let age = self.age.load(std::sync::atomic::Ordering::Relaxed);
                ready.insert(key, (age, Arc::new(p)));
                return true;
            }
        }
        // Too many held: the loader decodes it itself.
        if let Ok(mut known) = self.known.lock() {
            known.remove(&key);
        }
        false
    }

    /// The pictures of `surfaces`, decoded ahead.
    pub fn surfaces(&self, store: &RetailDatStore, surfaces: impl IntoIterator<Item = DataId>) {
        for s in surfaces {
            let Some(rec) = decode::<Surface>(store, DbType::Surface, s) else {
                continue;
            };
            if let Some(t) = rec.orig_texture_id {
                self.decode(store, t, rec.surface_type & st::BASE1_CLIPMAP != 0);
            }
        }
    }

    /// The pictures `plan`'s objects, rooms and scenery draw, decoded ahead; `seen` holds the
    /// graphics objects already looked through on this thread.
    pub fn block(
        &self,
        store: &RetailDatStore,
        plan: &BlockPlan,
        seen: &mut std::collections::HashSet<u32>,
    ) {
        let mut objects: Vec<DataId> = Vec::new();
        if let Some(info) = &plan.info {
            objects.extend(info.objects.iter().map(|o| o.id));
            objects.extend(info.buildings.iter().map(|b| b.id));
        }
        for d in &plan.cells {
            self.surfaces(store, d.cell.surfaces.iter().copied());
            objects.extend(
                d.cell
                    .static_objects
                    .iter()
                    .map(|o| o.id)
                    .filter(|i| i.0 != 0),
            );
        }
        objects.extend(plan.scenery.iter().map(|s| s.0));
        for id in objects {
            self.pack_pictures(id.0);
            for part in object_parts(store, id) {
                self.pack_pictures(part.gfxobj.0);
                let chain = degrade_chain(store, part.gfxobj);
                let gfx = std::iter::once(part.gfxobj).chain(chain.iter().filter_map(|l| l.mesh));
                for g in gfx {
                    if !seen.insert(g.0) {
                        continue;
                    }
                    if let Some(obj) = decode::<GfxObj>(store, DbType::GfxObj, g) {
                        self.surfaces(store, obj.surfaces.iter().copied());
                    }
                }
            }
        }
    }

    /// Takes picture `id` when it was decoded ahead.
    fn take(&self, id: DataId, clip_map: bool) -> Option<Arc<TexturePixels>> {
        self.ready
            .lock()
            .ok()?
            .remove(&(id.0, clip_map))
            .map(|r| r.1)
    }

    /// The loader has picture `id`.
    fn note(&self, id: DataId, clip_map: bool) {
        if let Ok(mut k) = self.known.lock() {
            k.insert((id.0, clip_map));
        }
    }

    /// The loader freed picture `id`.
    fn forget(&self, id: DataId, clip_map: bool) {
        if let Ok(mut k) = self.known.lock() {
            k.remove(&(id.0, clip_map));
        }
    }

    /// At a switch of the square: drops the pictures decoded ahead two switches ago and never
    /// taken (their blocks were left behind, or the art pack draws those surfaces).
    pub fn drop_unused(&self) {
        let now = self.age.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Ok(mut ready) = self.ready.lock() else {
            return;
        };
        let old: Vec<(u32, bool)> = ready
            .iter()
            .filter(|(_, (age, _))| *age + 2 <= now)
            .map(|(k, _)| *k)
            .collect();
        if let Ok(mut known) = self.known.lock() {
            for k in &old {
                known.remove(k);
                ready.remove(k);
            }
        }
        drop(ready);
        let Some(ahead) = &self.pack else {
            return;
        };
        if let (Ok(mut ready), Ok(mut known)) = (ahead.ready.lock(), ahead.known.lock()) {
            ready.retain(|name, (age, _)| {
                let keep = *age + 2 > now;
                if !keep {
                    known.remove(name);
                }
                keep
            });
        }
    }

    /// Pictures held ready.
    #[must_use]
    pub fn held(&self) -> usize {
        self.ready.lock().map_or(0, |r| r.len())
    }
}

/// One room volume the ground is cut by: its box, its words in the cut pool, its room, and the
/// reach last written for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cut {
    min: Vec3,
    max: Vec3,
    first: u32,
    len: u32,
    slot: u32,
    written: f32,
}

/// A room of a block whose south-west corner is at `origin`, for the cell graph: its volume and its
/// portals in render space, each portal facing into the room.
#[must_use]
pub fn room_cell(d: &DecodedCell, origin: Vec3) -> Cell {
    let at = Affine3A::from_translation(origin) * frame_affine(&d.cell.frame);
    let local = |v: &pyreal_assets::SwVertex| {
        at.transform_point3(Vec3::new(v.position.x, v.position.y, v.position.z))
    };
    let vertices = &d.structure().vertex_array.vertices;
    let volume = room_volume(&d.structure().cell_bsp, &at);
    // Portals face the room: its volume's middle, else its vertices'.
    #[allow(clippy::cast_precision_loss)]
    let center = match &volume {
        Some(v) => v.center,
        None if vertices.is_empty() => at.translation.into(),
        None => vertices.iter().map(local).sum::<Vec3>() / vertices.len() as f32,
    };
    let block = d.id.0 & 0xFFFF_0000;
    let portals = d
        .cell
        .portals
        .iter()
        .filter_map(|p| {
            let poly = d.structure().polygons.get(usize::from(p.polygon_id))?;
            let points: Vec<Vec3> = poly
                .vertex_ids
                .iter()
                .filter_map(|&i| vertices.get(usize::from(i)))
                .map(local)
                .collect();
            let to = (p.other_cell_id != 0xFFFF_FFFF).then_some(block | (p.other_cell_id & 0xFFFF));
            (points.len() >= 3).then(|| Portal::new(points, center, to))
        })
        .collect();
    Cell {
        id: d.id.0,
        portals,
        volume,
        seen_outside: d.cell.flags & 1 != 0,
        cellar: false,
        reach: f32::INFINITY,
        lit_above: 0.0,
    }
}

/// How far retail draws an object before its every part has degraded to nothing (in degrade metres);
/// infinite when one never does.
#[must_use]
pub fn draw_reach(store: &RetailDatStore, id: DataId) -> f32 {
    object_parts(store, id)
        .iter()
        .map(|p| match degrade_chain(store, p.gfxobj).last() {
            Some(l) if l.mesh.is_none() => l.switch,
            _ => f32::INFINITY,
        })
        .fold(0.0, f32::max)
}

/// A building's walls as the cover keeps off them: the box, in its own frame, of its parts'
/// vertices within two metres of its lowest (so eaves and porch roofs do not push the plants
/// back).
#[must_use]
pub fn walls_of(store: &RetailDatStore, id: DataId) -> Option<(glam::Vec2, glam::Vec2)> {
    let mut points = Vec::new();
    for p in object_parts(store, id) {
        let Some(g) = decode::<GfxObj>(store, DbType::GfxObj, p.gfxobj) else {
            continue;
        };
        points.extend(g.vertex_array.vertices.iter().map(|v| {
            p.transform
                .transform_point3(Vec3::new(v.position.x, v.position.y, v.position.z))
        }));
    }
    let floor = points.iter().map(|v| v.z).fold(f32::INFINITY, f32::min);
    let (mut low, mut high) = (glam::Vec2::splat(f32::MAX), glam::Vec2::splat(f32::MIN));
    for v in points.iter().filter(|v| v.z <= floor + 2.0) {
        low = low.min(v.truncate());
        high = high.max(v.truncate());
    }
    (low.x <= high.x).then_some((low, high))
}

/// The radius of ground object `id` (a setup or a model) clears of cover at scale one
/// ([`crate::cover::clearing_radius`]): a setup's cylinders, else its bounding radius about its
/// spheres, else its physics polygons' reach at its foot when they stand in a compact patch (a
/// wall or a fence is no disc).
#[must_use]
pub fn ground_radius(store: &RetailDatStore, id: DataId) -> Option<f32> {
    let setup = (id.0 >> 24 == 0x02)
        .then(|| decode::<pyreal_assets::Setup>(store, DbType::Setup, id))
        .flatten();
    if let Some(s) = &setup {
        if !s.cylspheres.is_empty() || !s.spheres.is_empty() {
            let cylinders = s
                .cylspheres
                .iter()
                .map(|c| (Vec3::new(c.low_pt.x, c.low_pt.y, c.low_pt.z), c.radius));
            let bounding = (!s.spheres.is_empty()).then_some(s.radius);
            return crate::cover::clearing_radius(cylinders, bounding, 1.0);
        }
    }
    let mut points = Vec::new();
    for p in object_parts(store, id) {
        let Some(g) = decode::<GfxObj>(store, DbType::GfxObj, p.gfxobj) else {
            continue;
        };
        let corners = g.physics_polygons.iter().flat_map(|q| &q.vertex_ids);
        points.extend(
            corners
                .filter_map(|&v| g.vertex_array.vertices.get(usize::from(v)))
                .map(|v| {
                    p.transform.transform_point3(Vec3::new(
                        v.position.x,
                        v.position.y,
                        v.position.z,
                    ))
                }),
        );
    }
    let floor = points.iter().map(|v| v.z).fold(f32::INFINITY, f32::min);
    let foot: Vec<glam::Vec2> = points
        .iter()
        .filter(|v| v.z <= floor + crate::cover::CLEARING_BASE)
        .map(|v| v.truncate())
        .collect();
    let (low, high) = foot.iter().fold(
        (glam::Vec2::splat(f32::MAX), glam::Vec2::splat(f32::MIN)),
        |(l, h), v| (l.min(*v), h.max(*v)),
    );
    let size = high - low;
    if foot.is_empty() || size.max_element() > 2.0 * size.min_element().max(0.1) {
        return None;
    }
    let reach = foot.iter().map(|v| v.length()).fold(0.0, f32::max);
    crate::cover::clearing_radius([], Some(reach), 1.0)
}

/// A room's convex volume in render space: its cell BSP's chain of planes moved by `at`.
#[must_use]
pub fn room_volume(bsp: &pyreal_assets::common::BspTree, at: &Affine3A) -> Option<Volume> {
    let planes: Vec<glam::Vec4> = bsp
        .nodes
        .iter()
        .filter_map(|n| n.plane)
        .map(|p| {
            let n = at.transform_vector3(Vec3::new(p.normal.x, p.normal.y, p.normal.z));
            n.extend(p.d - n.dot(at.translation.into()))
        })
        .collect();
    if planes.is_empty() {
        return None;
    }
    // The box of the volume: the corners where three planes meet inside all the others.
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    let (mut sum, mut corners) = (Vec3::ZERO, 0u16);
    for (i, a) in planes.iter().enumerate() {
        for (j, b) in planes.iter().enumerate().skip(i + 1) {
            for c in planes.iter().skip(j + 1) {
                let m = glam::Mat3::from_cols(a.truncate(), b.truncate(), c.truncate()).transpose();
                if m.determinant().abs() < 1e-6 {
                    continue;
                }
                let p = m.inverse() * -Vec3::new(a.w, b.w, c.w);
                if planes.iter().all(|q| q.truncate().dot(p) + q.w >= -1e-3) {
                    lo = lo.min(p);
                    hi = hi.max(p);
                    sum += p;
                    corners = corners.saturating_add(1);
                }
            }
        }
    }
    (corners > 0).then(|| Volume {
        planes,
        min: lo,
        max: hi,
        center: sum / f32::from(corners),
    })
}

/// The ground textures of one area, through the loader.
struct Ground<'a> {
    loader: &'a mut AssetLoader,
    engine: &'a mut Engine,
    store: &'a RetailDatStore,
    region: &'a Region,
    later: Option<&'a LaterGround>,
}

/// End of retail's region and files beside an older world: its pictures lay the older world's
/// terrain types, which Ground Coloring tints toward 1999 as it does end of retail's own.
#[derive(Debug)]
pub struct LaterGround {
    store: RetailDatStore,
    region: Region,
}

impl LaterGround {
    /// `None` on a later world, or on an older one with no later files beside it.
    #[must_use]
    pub fn of(store: &RetailDatStore) -> Option<Self> {
        if store.era() != pyreal_dat::ContainerEra::Classic {
            return None;
        }
        let store = store.modern_files()?;
        let region = pyreal_world_data::landblock::load_region(&store).ok()?;
        Some(Self { store, region })
    }
}

/// The picture terrain type `terrain_type` is laid with and the files that hold it: end of
/// retail's beside an older world (`later`, and true), else the world's own.
fn ground_picture<'a>(
    store: &'a RetailDatStore,
    region: &'a Region,
    later: Option<&'a LaterGround>,
    terrain_type: u32,
) -> Option<(
    &'a RetailDatStore,
    &'a pyreal_assets::region::TerrainDesc,
    bool,
)> {
    let desc = |r: &'a Region| {
        r.land_surf
            .tex_merge
            .as_ref()
            .and_then(|tm| get_terrain_tex(tm, terrain_type))
    };
    if let Some(l) = later {
        if let Some(d) = desc(&l.region) {
            return Some((&l.store, d, true));
        }
    }
    Some((store, desc(region)?, false))
}

impl Ground<'_> {
    fn kind_of(&self, terrain_type: u32) -> SurfaceKind {
        if terrain_type == ROAD_TERRAIN_TYPE {
            return SurfaceKind::Stone;
        }
        self.region
            .terrain_types
            .get(terrain_type as usize)
            .map_or(SurfaceKind::Earth, |t| {
                SurfaceKind::of_terrain_name(&t.terrain_name)
            })
    }
}

impl Ground<'_> {
    /// Terrain type `terrain_type`'s ground colour, read once by `read`, for the cover's tint.
    fn note_colour(&mut self, terrain_type: u32, read: impl FnOnce(&Self) -> Option<[f32; 3]>) {
        let at = terrain_type as usize;
        if at >= crate::cover::GROUND_TYPES || self.loader.ground_colours[at].is_some() {
            return;
        }
        let Some(colour) = read(self) else {
            return;
        };
        self.loader.ground_colours[at] = Some(colour);
        if let Some(cover) = self.engine.renderer.cover.as_mut() {
            cover.set_ground(&self.engine.gpu, terrain_type, colour);
        }
    }

    /// A pack material's normal and surface (with its height) for the retail ground picture
    /// `texture` in `slot`, as the picture's companions, where the pack has one.
    fn pack_material_maps(
        &mut self,
        slot: u32,
        texture: DataId,
        store: &RetailDatStore,
        later: bool,
    ) {
        let Some(pack) = self.loader.pack.as_ref().map(Arc::clone) else {
            return;
        };
        let maps = PackOverrides(Arc::clone(&pack.pack)).maps_for(
            texture,
            Some(texture),
            &[],
            false,
            &|t| self.loader.print_in(Some(store), t, later),
        );
        if maps.normal.is_none() && maps.height.is_none() {
            return;
        }
        let none = crate::asset::material::NO_TEXTURE;
        let mut load = |k: &Option<TextureKey>| {
            k.as_ref()
                .and_then(|k| self.loader.texture(self.engine, self.store, k))
                .unwrap_or(none)
        };
        let normal = load(&maps.normal);
        let surface = load(&maps.height);
        self.engine
            .materials
            .set_companions(slot, [normal, surface, none, 0]);
        if surface != none && maps.packed_surface {
            self.engine
                .materials
                .set_height_in(slot, crate::materials::height_in::SURFACE);
        }
    }

    /// A normal and surface (with its height) worked out from the retail road picture `texture`
    /// in `slot`, as the picture's companions, where the pack gave it none.
    fn road_maps(&mut self, slot: u32, texture: DataId, store: &RetailDatStore) {
        let none = crate::asset::material::NO_TEXTURE;
        if self
            .engine
            .materials
            .companions(slot)
            .is_none_or(|c| c[0] != none || c[1] != none)
        {
            return;
        }
        let Ok((w, h, bgra)) = TextureSource::new(store).bgra(texture) else {
            return;
        };
        let rgba: Vec<u8> = bgra
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|t| [t[2], t[1], t[0], t[3]])
            .collect();
        let [normal, surface] = pyreal_art_pack::retail_road_maps(w, h, &rgba);
        let mut upload = |image| {
            crate::pack::image_pixels(&image, false)
                .and_then(|p| self.engine.materials.add_texture(&self.engine.gpu, &p).ok())
        };
        let (Some(normal), Some(surface)) = (upload(normal), upload(surface)) else {
            return;
        };
        self.loader.stats.textures += 2;
        self.engine
            .materials
            .set_companions(slot, [normal, surface, none, 0]);
        self.engine
            .materials
            .set_height_in(slot, crate::materials::height_in::SURFACE);
    }

    /// The fingerprint of the picture the region lays `terrain_type` with, which a pack ground
    /// must match to be drawn for it.
    fn ground_record(&self, terrain_type: u32) -> Option<Fingerprint> {
        let (store, desc, later) =
            ground_picture(self.store, self.region, self.later, terrain_type)?;
        self.loader.print_in(Some(store), desc.tex_gid, later)
    }

    /// The pack's ground for `terrain_type`: its picture's slot and metres a repeat, with its
    /// normal, surface and steep slopes' picture set as the picture's companions.
    fn pack_ground(&mut self, terrain_type: u32) -> Option<(u32, f32)> {
        if let Some(g) = self.loader.pack_grounds.get(&terrain_type) {
            return *g;
        }
        let record = self.ground_record(terrain_type);
        let made = (|| {
            let pack = Arc::clone(self.loader.pack.as_ref()?);
            let ground = if terrain_type == ROAD_TERRAIN_TYPE {
                pyreal_assets::art_pack::Ground::Road
            } else {
                pyreal_assets::art_pack::Ground::Type(u8::try_from(terrain_type).ok()?)
            };
            let mut laid = |steep: bool| -> Option<(u32, f32)> {
                let i = pack.ground_index(ground, steep, record.as_ref())?;
                let key = |part: &str| TextureKey::Pack(format!("ground:{i}:{part}"));
                let albedo = self
                    .loader
                    .texture(self.engine, self.store, &key("albedo"))?;
                let normal = self.loader.texture(self.engine, self.store, &key("normal"));
                let surface = self
                    .loader
                    .texture(self.engine, self.store, &key("surface"));
                let none = crate::asset::material::NO_TEXTURE;
                self.engine.materials.set_companions(
                    albedo,
                    [normal.unwrap_or(none), surface.unwrap_or(none), none, 0],
                );
                self.engine
                    .materials
                    .set_height_in(albedo, crate::materials::height_in::ALPHA);
                let g = &pack.pack.grounds[i];
                if g.detail.is_some() {
                    if let Some(d) = self.loader.texture(self.engine, self.store, &key("detail")) {
                        self.engine.materials.set_detail(
                            albedo,
                            d,
                            g.detail_size.max(0.01),
                            g.detail_strength,
                        );
                    }
                }
                Some((albedo, g.size.max(0.01)))
            };
            let flat = laid(false)?;
            if let Some((steep, size)) = laid(true) {
                let none = crate::asset::material::NO_TEXTURE;
                let normal = self.loader.texture(
                    self.engine,
                    self.store,
                    &TextureKey::Pack(format!(
                        "ground:{}:normal",
                        pack.ground_index(ground, false, record.as_ref())?
                    )),
                );
                let surface = self.loader.texture(
                    self.engine,
                    self.store,
                    &TextureKey::Pack(format!(
                        "ground:{}:surface",
                        pack.ground_index(ground, false, record.as_ref())?
                    )),
                );
                self.engine.materials.set_companions(
                    flat.0,
                    [
                        normal.unwrap_or(none),
                        surface.unwrap_or(none),
                        steep,
                        size.to_bits(),
                    ],
                );
            }
            self.loader.stats.pack_grounds += 1;
            Some(flat)
        })();
        self.loader.pack_grounds.insert(terrain_type, made);
        made
    }
}

impl Ground<'_> {
    /// Terrain type `terrain_type` laid as `worn`, the type whose ground it wears
    /// ([`crate::snowed::wears`]); its colour is noted only when laid as the region lays it.
    fn laid(&mut self, terrain_type: u32, worn: u32) -> Option<(u32, f32, u32)> {
        let as_laid = worn == crate::snowed::wears(self.region, terrain_type);
        let kind = self.kind_of(worn);
        if let Some((slot, size)) = self.pack_ground(worn) {
            if as_laid {
                self.note_colour(terrain_type, |g| {
                    let pack = g.loader.pack.as_ref()?;
                    let ground = pyreal_assets::art_pack::Ground::Type(u8::try_from(worn).ok()?);
                    let i = pack.ground_index(ground, false, g.ground_record(worn).as_ref())?;
                    crate::pack::image_mean(&pack.pack.grounds.get(i)?.albedo, 0)
                });
            }
            return Some((slot, -size, kind.index()));
        }
        let (store, desc, later) = ground_picture(self.store, self.region, self.later, worn)?;
        let tint = classic_tint(store, worn, desc.tex_gid);
        if as_laid {
            self.note_colour(terrain_type, |_| {
                let source = TextureSource::new(store);
                match tint {
                    Some(t) => {
                        let px = source
                            .decode_with(desc.tex_gid, |w, h, bgra| {
                                crate::ground_tint::apply(t, w, h, bgra)
                            })
                            .ok()?;
                        let texels = px.levels.first()?.as_chunks::<4>().0.iter();
                        crate::asset::texture::mean_linear(
                            texels.map(|p| [p[2], p[1], p[0], 255]),
                            0,
                        )
                    }
                    None => source.average_linear(desc.tex_gid).ok(),
                }
            });
        }
        // The world's own objects may name an id the later files hold other pictures under.
        if !later && as_laid {
            self.loader.kinds.insert(desc.tex_gid, kind);
        }
        let key = match tint {
            Some(_) => TextureKey::ClassicGround {
                id: desc.tex_gid,
                terrain_type: worn,
            },
            None if later => TextureKey::LaterGround { id: desc.tex_gid },
            None => TextureKey::Dat {
                id: desc.tex_gid,
                clip_map: false,
                swap: None,
            },
        };
        let slot = self.loader.texture(self.engine, store, &key)?;
        self.pack_material_maps(slot, desc.tex_gid, store, later);
        if terrain_type == ROAD_TERRAIN_TYPE {
            self.road_maps(slot, desc.tex_gid, store);
        }
        Some((
            slot,
            crate::terrain::tiling_f32(desc.tex_tiling.max(crate::terrain::LEAST_GROUND_REPEATS)),
            kind.index(),
        ))
    }
}

impl GroundTextures for Ground<'_> {
    fn ground(&mut self, terrain_type: u32) -> Option<(u32, f32, u32)> {
        self.laid(
            terrain_type,
            crate::snowed::wears(self.region, terrain_type),
        )
    }

    fn alpha(&mut self, id: DataId) -> Option<u32> {
        let key = TextureKey::Dat {
            id,
            clip_map: false,
            swap: None,
        };
        self.loader.texture(self.engine, self.store, &key)
    }

    fn shifted(&mut self, texture: DataId, swap: PaletteSwap, kind_of: u32) -> Option<(u32, u32)> {
        let key = TextureKey::Dat {
            id: texture,
            clip_map: false,
            swap: Some(swap),
        };
        let slot = self.loader.texture(self.engine, self.store, &key)?;
        Some((slot, self.kind_of(kind_of).index()))
    }

    fn own_palette(&mut self, texture: DataId) -> Option<DataId> {
        TextureSource::new(self.store).own_palette(texture)
    }
}

/// What a scenery placement asks of an object: its collision shape's outline.
fn within_block_shape(store: &RetailDatStore, id: DataId) -> Option<WithinBlockShape> {
    let mut stats = pyreal_world_data::setup::SetupPartStats::default();
    let g = pyreal_world_data::env_cells::static_geometry(store, id, &mut stats)?;
    Some(WithinBlockShape {
        physics_mesh: g.caches_physics_bsp(),
        cylinders: g.cyl_spheres.iter().map(|c| (c.low_pt, c.radius)).collect(),
        has_spheres: !g.spheres.is_empty(),
        sorting_sphere: (g.sorting_sphere.center, g.sorting_sphere.radius),
    })
}

/// How many blocks out from the centre retail gave rooms, buildings, objects and scenery, whatever
/// its Landscape Draw Distance: the ones it kept at full detail.
pub const RETAIL_OBJECT_BLOCKS: i32 = 1;

/// The landblocks around a centre, in the engine's render space: metres from the centre block's
/// south-west corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub center: u16,
    /// Blocks out from the centre on each side.
    pub radius: i32,
}

impl Area {
    /// The centre block's grid coordinates.
    #[must_use]
    pub fn center_block(&self) -> (i32, i32) {
        (i32::from(self.center >> 8), i32::from(self.center & 0xFF))
    }

    /// Where render space's origin (the centre block's south-west corner) lies in the world, metres.
    #[must_use]
    pub fn world_origin(&self) -> glam::Vec2 {
        let (cx, cy) = self.center_block();
        #[allow(clippy::cast_precision_loss)]
        glam::Vec2::new((cx * 192) as f32, (cy * 192) as f32)
    }

    /// Where block `(bx, by)`'s south-west corner sits in render space.
    #[must_use]
    pub fn block_origin(&self, bx: i32, by: i32) -> Vec3 {
        let (cx, cy) = (i32::from(self.center >> 8), i32::from(self.center & 0xFF));
        #[allow(clippy::cast_precision_loss)]
        Vec3::new(((bx - cx) * 192) as f32, ((by - cy) * 192) as f32, 0.0)
    }

    /// The blocks of the area that exist in the world grid.
    #[must_use]
    pub fn blocks(&self) -> Vec<(i32, i32)> {
        let (cx, cy) = (i32::from(self.center >> 8), i32::from(self.center & 0xFF));
        let mut out = Vec::new();
        for bx in cx - self.radius..=cx + self.radius {
            for by in cy - self.radius..=cy + self.radius {
                if (0..=0xFE).contains(&bx) && (0..=0xFE).contains(&by) {
                    out.push((bx, by));
                }
            }
        }
        out
    }
}

/// The ground's height at block-local `(x, y)` of `block`, on the retail triangles.
#[must_use]
pub fn ground_height(
    store: &RetailDatStore,
    region: &Region,
    block: u16,
    x: f32,
    y: f32,
) -> Option<f32> {
    let lb = decode::<CellLandblock>(store, DbType::LandBlock, landblock_did(block))?;
    let (bx, by) = (i32::from(block >> 8), i32::from(block & 0xFF));
    let land = pyreal_terrain::land::mesh::generate_landblock(
        &lb,
        region,
        bx,
        by,
        1,
        pyreal_terrain::land::mesh::Direction::InViewerBlock,
    );
    let plane = pyreal_terrain::scenery::find_terrain_poly(&land, outside_cell_index(x, y), x, y)?;
    pyreal_terrain::land::mesh::plane_set_height(plane, x, y)
}

fn block_id(bx: i32, by: i32) -> u16 {
    u16::try_from((bx << 8) | by).unwrap_or(0)
}

/// The far terrain's field `radius` blocks out around `area` (whose exact cells it leaves alone):
/// the dats' heights and each terrain type's colour, with no device, so it can be built away from
/// the frame.
#[must_use]
pub fn far_field(
    store: &RetailDatStore,
    region: &Region,
    area: Area,
    radius: i32,
) -> crate::far::FarField {
    far_field_round(store, region, area, area.center_block(), radius)
}

/// [`far_field`] round block `centre`, the exact cells covering `area.radius` blocks round it,
/// in `area`'s render space.
#[must_use]
pub fn far_field_round(
    store: &RetailDatStore,
    region: &Region,
    area: Area,
    (cx, cy): (i32, i32),
    radius: i32,
) -> crate::far::FarField {
    let (x, y) = (
        crate::far::near_blocks(cx, area.radius),
        crate::far::near_blocks(cy, area.radius),
    );
    let near = (
        area.block_origin(x.0, y.0).truncate(),
        area.block_origin(x.1, y.1).truncate(),
    );
    let later = LaterGround::of(store);
    let mut colour = |terrain_type: u32| -> [u8; 4] {
        let terrain_type = crate::snowed::wears(region, terrain_type);
        let picture = ground_picture(store, region, later.as_ref(), terrain_type).and_then(
            |(store, d, _)| {
                let src = TextureSource::new(store);
                match classic_tint(store, terrain_type, d.tex_gid) {
                    Some(t) => tinted_average(&src, d.tex_gid, t),
                    None => src.average(d.tex_gid).ok(),
                }
            },
        );
        let [r, g, b] = picture.unwrap_or_else(|| {
            let name = region
                .terrain_types
                .get(terrain_type as usize)
                .map_or("", |t| t.terrain_name.as_str());
            kind_colour(if terrain_type == ROAD_TERRAIN_TYPE {
                SurfaceKind::Stone
            } else {
                SurfaceKind::of_terrain_name(name)
            })
        });
        [r, g, b, 255]
    };
    crate::far::FarField::build(
        store,
        region,
        block_id(cx, cy),
        area.block_origin(cx, cy),
        radius,
        near,
        &mut colour,
    )
}

/// Puts `field` on the GPU as the far terrain, its finest level drawn out to `first_range` metres.
pub fn set_far(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
    field: crate::far::FarField,
    first_range: f32,
) {
    let material = loader.terrain_material(engine).unwrap_or(0);
    let grounds = far_grounds(engine, loader, store, region);
    engine.far = Some(crate::far::FarTerrain::new(
        &engine.gpu,
        &engine.renderer.frame_layout,
        &engine.materials.layout,
        field,
        first_range,
        material,
        &grounds,
        engine.far.as_ref().map(crate::far::FarTerrain::pipelines),
    ));
}

/// Builds the far terrain `radius` blocks out around `area` (whose exact cells it leaves alone),
/// its finest level drawn out to `first_range` metres; `smooth` draws it with Landscape Smoothing.
/// The landmarks `rule` draws stand on their own ground ([`landmark_footings`]).
#[allow(clippy::too_many_arguments)]
pub fn load_far(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
    area: Area,
    radius: i32,
    first_range: f32,
    smooth: bool,
    rule: crate::landmarks::Rule,
) {
    let mut field = far_field(store, region, area, radius);
    field.smooth = smooth;
    if rule != crate::landmarks::Rule::Off {
        let scenery = crate::landmarks::Scenery::of(store);
        let marks = landmark_footings(
            store,
            area,
            area.center_block(),
            radius,
            rule,
            &scenery,
            &mut HashMap::new(),
        );
        field.pin_landmarks(marks, first_range);
    }
    set_far(engine, loader, store, region, field, first_range);
}

/// Where the far landmarks `rule` draws as models stand round block `centre`, `radius` out past
/// `area`'s square, in its render space, with how far each is drawn: what
/// [`crate::far::FarField::pin_landmarks`] holds the ground up under.
#[must_use]
pub fn landmark_footings(
    store: &RetailDatStore,
    area: Area,
    (cx, cy): (i32, i32),
    radius: i32,
    rule: crate::landmarks::Rule,
    scenery: &crate::landmarks::Scenery,
    sizes: &mut HashMap<u32, crate::landmarks::Sizing>,
) -> Vec<(glam::Vec2, f32)> {
    let mut out = Vec::new();
    for bx in cx - radius..=cx + radius {
        for by in cy - radius..=cy + radius {
            if (bx - cx).abs().max((by - cy).abs()) <= area.radius {
                continue;
            }
            let origin = area.block_origin(bx, by).truncate();
            out.extend(
                crate::landmarks::gather(store, (bx, by), rule, scenery, sizes)
                    .into_iter()
                    .filter(|m| m.kind == crate::landmarks::Kind::Model)
                    .map(|m| (origin + m.at.translation.truncate(), m.reach)),
            );
        }
    }
    out
}

/// Each terrain type's ground picture for the far rings' grain, the road's last: its slot and
/// repeats a metre (as bits), pinned; [`crate::far::NO_GROUND_ENTRY`] where it has none.
fn far_grounds(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
) -> Vec<[u32; 4]> {
    let later = loader.later_ground(store);
    (0..u32::try_from(crate::far::GROUND_ENTRIES).unwrap_or(0))
        .map(|t| {
            let got = Ground {
                loader: &mut *loader,
                engine: &mut *engine,
                store,
                region,
                later: later.as_deref(),
            }
            .ground(t);
            match got {
                Some((slot, tiling, _)) => {
                    engine.materials.pin_texture(slot);
                    // A layer's tiling: repeats a cell, or (below nought) metres a repeat.
                    let per_m = if tiling >= 0.0 {
                        tiling / CELL_SIZE
                    } else {
                        -1.0 / tiling
                    };
                    [slot, per_m.to_bits(), 0, 0]
                }
                None => crate::far::NO_GROUND_ENTRY,
            }
        })
        .collect()
}

/// Terrain type `terrain_type`'s Classic tint for its picture `picture`, when the coloring in
/// force tints it: end of retail's pictures alone, the older files' being their own.
fn classic_tint(
    store: &RetailDatStore,
    terrain_type: u32,
    picture: DataId,
) -> Option<crate::ground_tint::Tint> {
    crate::ground_tint::tint_for(crate::ground_tint::coloring(), terrain_type)
        .filter(|_| store.era_of(picture) == pyreal_dat::ContainerEra::Modern)
}

/// The mean sRGB colour of `picture` in `tint`.
fn tinted_average(
    src: &TextureSource,
    picture: DataId,
    tint: crate::ground_tint::Tint,
) -> Option<[u8; 3]> {
    let px = src
        .decode_with(picture, |w, h, bgra| {
            crate::ground_tint::apply(tint, w, h, bgra)
        })
        .ok()?;
    let texels = px.levels.first()?.as_chunks::<4>().0;
    let mut sum = [0u64; 3];
    for t in texels {
        for (s, c) in sum.iter_mut().zip([t[2], t[1], t[0]]) {
            *s += u64::from(c);
        }
    }
    let n = (texels.len() as u64).max(1);
    Some(sum.map(|s| u8::try_from(s / n).unwrap_or(u8::MAX)))
}

/// A plain colour for ground the dats give no single picture (the older dats shift their
/// ground's palette per cell).
fn kind_colour(kind: SurfaceKind) -> [u8; 3] {
    match kind {
        SurfaceKind::Water => [40, 70, 90],
        SurfaceKind::Snow | SurfaceKind::Ice => [220, 225, 230],
        SurfaceKind::Stone | SurfaceKind::Molten => [110, 105, 95],
        SurfaceKind::Foliage => [80, 100, 45],
        _ => [115, 100, 70],
    }
}

/// How far the far trees reach past the loaded blocks at their full count, blocks.
pub const FAR_TREE_BLOCKS: i32 = 8;
/// The most rings of far trees, thinned past [`FAR_TREE_BLOCKS`] ([`far_tree_keep`]): about the
/// old presentation's six kilometres.
pub const FAR_TREE_MOST: i32 = 24;

/// The rings of far trees past a square of `radius` blocks with far terrain to `far`: as many as
/// the far terrain reaches, at least [`FAR_TREE_BLOCKS`] and a third of it, at most
/// [`FAR_TREE_MOST`].
#[must_use]
pub fn far_tree_rings(radius: i32, far: i32) -> i32 {
    let past = far - radius;
    past.min(FAR_TREE_BLOCKS.max(past / 3)).min(FAR_TREE_MOST)
}

/// The share of a far block's trees kept `ring` blocks past the loaded square: all within
/// [`FAR_TREE_BLOCKS`], thinning past it with the square of the distance, so each ring holds
/// about as many trees on the screen.
#[must_use]
pub fn far_tree_keep(ring: i32) -> f32 {
    if ring <= FAR_TREE_BLOCKS {
        1.0
    } else {
        #[allow(clippy::cast_precision_loss)]
        let k = FAR_TREE_BLOCKS as f32 / ring as f32;
        k * k
    }
}
/// The least a far tree is across, corner to corner, metres: smaller growth (flowers, ferns) is a
/// few pixels past the loaded blocks, and there is as much of it as of trees.
pub const FAR_TREE_LEAST: f32 = 3.0;
/// How far a far tree is sunk into the ground, metres: the far rings' coarser heights never
/// leave its foot floating.
const FAR_TREE_SINK: f32 = 1.5;

/// What a block's planning reads beyond the dats: the height table, the rooms' decoder and a
/// memo of the objects' outlines and reaches. One per thread that plans.
pub struct Planner {
    table: [f32; 256],
    cells: EnvCellLoader,
    // ORDER-OK: memos, looked up by id and never iterated.
    shapes: std::cell::RefCell<HashMap<u32, Option<WithinBlockShape>>>,
    reaches: HashMap<u32, f32>,
    walls: HashMap<u32, Option<(glam::Vec2, glam::Vec2)>>,
    grounds: HashMap<u32, Option<f32>>,
    /// Landscape Smoothing: each block's drawn offset worked out, with its knobs and a memo of
    /// the models' footprints and where they meet the ground.
    smooth: Option<pyreal_terrain::land::drawn::Knobs>,
    footprints: crate::drawn::PinMemo,
    /// Ground kept as retail has it besides: under the falls modelled ahead of time.
    kept: Arc<Vec<pyreal_terrain::land::drawn::Pin>>,
    /// Finds its rooms' stone corners, with Natural Edges.
    #[cfg(feature = "natural-edges")]
    rounding: Option<Arc<Rounding>>,
}

impl std::fmt::Debug for Planner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Planner").finish_non_exhaustive()
    }
}

/// Records `around` with their terrain words as drawn ([`drawn_words`]).
fn drawn_around(
    around: &[((i32, i32), Option<CellLandblock>)],
) -> Vec<((i32, i32), Option<CellLandblock>)> {
    around
        .iter()
        .map(|(b, r)| {
            let r = r.as_ref().map(|lb| CellLandblock {
                terrain: drawn_words(&lb.terrain, &lb.height),
                ..lb.clone()
            });
            (*b, r)
        })
        .collect()
}

/// One block's records, decoded and worked out with no device: what placing it takes.
#[derive(Debug, Clone)]
pub struct BlockPlan {
    pub block: (i32, i32),
    pub record: Option<CellLandblock>,
    /// Its own record and its eight neighbours', for the ground's normals across its edges.
    pub around: Vec<((i32, i32), Option<CellLandblock>)>,
    pub info: Option<LandblockInfo>,
    /// Its rooms, and how many it promised that would not load.
    pub cells: Vec<DecodedCell>,
    /// Its rooms' corners to round, in the order of `cells`; empty without Natural Edges.
    #[cfg(feature = "natural-edges")]
    pub corners: Vec<Option<RoomCorners>>,
    /// Its buildings' shells' the same, in its landblock information's order.
    #[cfg(feature = "natural-edges")]
    pub shells: Vec<Shell>,
    /// The ids of the rooms left out of `cells` as sealed off from outdoors, ascending; none in
    /// a block planned whole ([`Planner::block_for`]).
    pub sealed: Vec<pyreal_primitives::CellId>,
    pub cell_failures: u64,
    /// Its generated scenery: each object and where it stands in the block.
    pub scenery: Vec<(DataId, Affine3A)>,
    /// Each building's draw reach, in its landblock information's order.
    pub reaches: Vec<f32>,
    /// What the land field takes from it.
    pub land: Option<crate::land::BlockLand>,
    /// Its drawn offset, with Landscape Smoothing.
    pub drawn: Option<Arc<pyreal_terrain::land::drawn::BlockField>>,
    /// Its ground's triangles at that offset, with Landscape Smoothing.
    pub ground: Option<Arc<crate::terrain::DrawnGround>>,
    /// How far each of its statics is drawn above its frame, in its landblock information's
    /// order: a small one stands on the drawn ground ([`crate::drawn::small_static`]); empty
    /// without Landscape Smoothing.
    pub static_lifts: Vec<f32>,
    /// The detail ring its ground is laid on.
    pub ring: crate::terrain::Ring,
}

impl Planner {
    #[must_use]
    pub fn new(region: &Region) -> Self {
        Self {
            table: height_table(region),
            cells: EnvCellLoader::new(),
            shapes: std::cell::RefCell::new(HashMap::new()),
            reaches: HashMap::new(),
            walls: HashMap::new(),
            grounds: HashMap::new(),
            smooth: None,
            footprints: crate::drawn::PinMemo::default(),
            kept: Arc::default(),
            #[cfg(feature = "natural-edges")]
            rounding: None,
        }
    }

    /// The same, with Landscape Smoothing at strength `level` (0 off, 1 Low, 2 Medium, 3 High):
    /// each block's drawn offset worked out with it.
    #[must_use]
    pub fn smoothing(mut self, level: u8) -> Self {
        self.smooth = pyreal_terrain::land::drawn::Knobs::smoothing(level);
        self
    }

    /// The same, with Landscape Smoothing leaving the ground under `pins` (world metres) as
    /// retail has it.
    #[must_use]
    pub fn keeping(mut self, pins: Arc<Vec<pyreal_terrain::land::drawn::Pin>>) -> Self {
        self.kept = pins;
        self
    }

    /// The same, finding its rooms' stone corners with `rounding` ([`AssetLoader::rounding`]).
    #[cfg(feature = "natural-edges")]
    #[must_use]
    pub fn rounding(mut self, rounding: Option<Arc<Rounding>>) -> Self {
        self.rounding = rounding;
        self
    }

    /// Block `(bx, by)`'s drawn offset from its records `around` and the buildings and statics
    /// about it (`info` its own).
    fn drawn_field(
        &mut self,
        store: &RetailDatStore,
        (bx, by): (i32, i32),
        around: &[((i32, i32), Option<CellLandblock>)],
        info: Option<&LandblockInfo>,
    ) -> Option<pyreal_terrain::land::drawn::BlockField> {
        let knobs = self.smooth.as_ref()?;
        let infos: Vec<((i32, i32), Option<LandblockInfo>)> = around
            .iter()
            .map(|(b, _)| {
                let i = if *b == (bx, by) {
                    info.cloned()
                } else if (0..=0xFE).contains(&b.0) && (0..=0xFE).contains(&b.1) {
                    decode::<LandblockInfo>(store, DbType::Lbi, lbi_did(block_id(b.0, b.1)))
                } else {
                    None
                };
                (*b, i)
            })
            .collect();
        let mut pins = crate::drawn::pins(
            store,
            &self.table,
            (bx, by),
            &infos,
            &mut self.footprints,
            knobs,
        );
        pins.extend(self.kept.iter().copied());
        let src = crate::drawn::Around {
            records: around,
            table: &self.table,
        };
        pins.extend(crate::drawn::fall_pins(&src, (bx, by)));
        Some(crate::drawn::block_field(&src, (bx, by), &pins, knobs))
    }

    /// Block `(bx, by)`'s plan.
    pub fn block(
        &mut self,
        store: &RetailDatStore,
        region: &Region,
        (bx, by): (i32, i32),
    ) -> BlockPlan {
        self.block_for(store, region, (bx, by), true)
    }

    /// [`Self::block`], leaving out the rooms sealed off from outdoors unless `whole`: a block
    /// the player is not in has no use for its dungeon.
    pub fn block_for(
        &mut self,
        store: &RetailDatStore,
        region: &Region,
        (bx, by): (i32, i32),
        whole: bool,
    ) -> BlockPlan {
        let id = block_id(bx, by);
        let record = decode::<CellLandblock>(store, DbType::LandBlock, landblock_did(id));
        let mut around = Vec::with_capacity(9);
        for dx in -1..=1 {
            for dy in -1..=1 {
                let (nx, ny) = (bx + dx, by + dy);
                let r = if (dx, dy) == (0, 0) {
                    record.clone()
                } else if (0..=0xFE).contains(&nx) && (0..=0xFE).contains(&ny) {
                    decode::<CellLandblock>(
                        store,
                        DbType::LandBlock,
                        landblock_did(block_id(nx, ny)),
                    )
                } else {
                    None
                };
                around.push(((nx, ny), r));
            }
        }
        let info = decode::<LandblockInfo>(store, DbType::Lbi, lbi_did(id));
        let before = self.cells.stats;
        let mut cells = self.cells.load_block(store, id);
        let after = self.cells.stats;
        let sealed = match &info {
            Some(info) if !whole => {
                pyreal_world_data::env_cells::take_sealed_cells(id, &info.buildings, &mut cells)
            }
            _ => Vec::new(),
        };
        #[cfg(feature = "natural-edges")]
        let corners = self
            .rounding
            .as_ref()
            .map_or_else(Vec::new, |r| r.block(store, &cells));
        #[cfg(feature = "natural-edges")]
        let shells =
            self.rounding
                .as_ref()
                .zip(info.as_ref())
                .map_or_else(Vec::new, |(r, info)| {
                    r.shells(store, info, &|dx, dy| {
                        let (x, y) = (bx + dx, by + dy);
                        let there = (0..=0xFE).contains(&x) && (0..=0xFE).contains(&y);
                        let id = there.then(|| lbi_did(block_id(x, y)))?;
                        decode::<LandblockInfo>(store, DbType::Lbi, id)
                    })
                });
        let cell_failures = (after.missing + after.undecodable + after.no_environment)
            - (before.missing + before.undecodable + before.no_environment);
        let reaches = info
            .iter()
            .flat_map(|i| &i.buildings)
            .map(|b| {
                *self
                    .reaches
                    .entry(b.id.0)
                    .or_insert_with(|| draw_reach(store, b.id))
            })
            .collect();
        let mut scenery = record
            .as_ref()
            .map(|lb| self.scenery_of(store, region, lb, info.as_ref(), (bx, by)))
            .unwrap_or_default();
        // What the statics and the scenery clear of cover, the scenery where it grew.
        let statics = info
            .iter()
            .flat_map(|i| &i.objects)
            .map(|o| (o.id, object_affine(&o.frame, 1.0)));
        let grown = scenery.iter().map(|(id, at)| (*id, *at));
        let clearings = statics
            .chain(grown)
            .filter_map(|(id, at)| {
                let r = (*self
                    .grounds
                    .entry(id.0)
                    .or_insert_with(|| ground_radius(store, id)))?;
                let r = r * at.x_axis.length();
                (crate::cover::CLEARING_LEAST..=crate::cover::CLEARING_MOST)
                    .contains(&r)
                    .then(|| Vec3::from(at.translation).extend(r))
            })
            .collect();
        let drawn = record
            .as_ref()
            .and_then(|_| self.drawn_field(store, (bx, by), &drawn_around(&around), info.as_ref()))
            .map(Arc::new);
        let ground = record.as_ref().zip(drawn.as_ref()).map(|(lb, field)| {
            let heights = |gx: i32, gy: i32| -> Option<f32> {
                let b = (gx.div_euclid(8), gy.div_euclid(8));
                let (_, r) = around.iter().find(|(k, _)| *k == b)?;
                let i = usize::try_from(gx.rem_euclid(8) * 9 + gy.rem_euclid(8)).ok()?;
                Some(self.table[usize::from(r.as_ref()?.height[i])])
            };
            Arc::new(crate::terrain::DrawnGround::new(
                lb,
                region,
                &self.table,
                (bx, by),
                &heights,
                Arc::clone(field),
            ))
        });
        let mut static_lifts = Vec::new();
        if let (Some(ground), Some(knobs)) = (ground.as_ref(), self.smooth.as_ref()) {
            let field = &|x: f32, y: f32| ground.offset_at(x, y);
            let src = crate::drawn::Around {
                records: &around,
                table: &self.table,
            };
            for (_, at) in &mut scenery {
                let foot = Vec3::from(at.translation);
                at.translation.z += crate::drawn::scenery_lift(field, &src, (bx, by), foot, knobs);
            }
            static_lifts = info
                .iter()
                .flat_map(|i| &i.objects)
                .map(|o| {
                    let fp = *self
                        .footprints
                        .footprints
                        .entry(o.id.0)
                        .or_insert_with(|| crate::drawn::footprint(store, o.id));
                    if !fp.is_some_and(crate::drawn::small_static) {
                        return 0.0;
                    }
                    let foot = Vec3::new(o.frame.origin.x, o.frame.origin.y, o.frame.origin.z);
                    crate::drawn::scenery_lift(field, &src, (bx, by), foot, knobs)
                })
                .collect();
        }
        let footprints = info
            .iter()
            .flat_map(|i| &i.buildings)
            .filter_map(|b| {
                let (low, high) = (*self
                    .walls
                    .entry(b.id.0)
                    .or_insert_with(|| walls_of(store, b.id)))?;
                let x = object_affine(&b.frame, 1.0).x_axis;
                let axis = glam::Vec2::new(x.x, x.y).normalize_or(glam::Vec2::X);
                Some(crate::land::Footprint {
                    at: glam::Vec2::new(b.frame.origin.x, b.frame.origin.y),
                    axis,
                    low,
                    high,
                })
            })
            .collect();
        let land = record.as_ref().map(|lb| crate::land::BlockLand {
            footprints,
            clearings,
            block: (bx, by),
            heights: std::array::from_fn(|i| self.table[usize::from(lb.height[i])]),
            terrain: drawn_words(&lb.terrain, &lb.height),
            buildings: info
                .iter()
                .flat_map(|i| &i.buildings)
                .map(|b| {
                    let cell = |v: f32| pyreal_primitives::num::floor_to_i32(v / 24.0).clamp(0, 7);
                    usize::try_from(cell(b.frame.origin.x) * 8 + cell(b.frame.origin.y))
                        .unwrap_or(0)
                })
                .collect(),
            drawn: ground.as_ref().map(|g| Arc::new(g.offsets.clone())),
        });
        BlockPlan {
            block: (bx, by),
            record,
            around,
            info,
            cells,
            #[cfg(feature = "natural-edges")]
            corners,
            #[cfg(feature = "natural-edges")]
            shells,
            sealed,
            cell_failures,
            scenery,
            reaches,
            land,
            drawn,
            ground,
            static_lifts,
            ring: crate::terrain::FULL_DETAIL,
        }
    }

    /// Block `(bx, by)` as retail kept it past its full-detail ones: its ground alone, on detail
    /// ring `ring`.
    pub fn bare_block(
        store: &RetailDatStore,
        (bx, by): (i32, i32),
        ring: crate::terrain::Ring,
    ) -> BlockPlan {
        let around: Vec<_> = (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (bx + dx, by + dy)))
            .map(|(x, y)| {
                let real = (0..=0xFE).contains(&x) && (0..=0xFE).contains(&y);
                let did = || landblock_did(block_id(x, y));
                let r = real
                    .then(|| decode::<CellLandblock>(store, DbType::LandBlock, did()))
                    .flatten();
                ((x, y), r)
            })
            .collect();
        BlockPlan {
            block: (bx, by),
            record: around
                .iter()
                .find(|(b, _)| *b == (bx, by))
                .and_then(|(_, r)| r.clone()),
            around,
            info: None,
            cells: Vec::new(),
            #[cfg(feature = "natural-edges")]
            corners: Vec::new(),
            #[cfg(feature = "natural-edges")]
            shells: Vec::new(),
            sealed: Vec::new(),
            cell_failures: 0,
            scenery: Vec::new(),
            reaches: Vec::new(),
            land: None,
            drawn: None,
            ground: None,
            static_lifts: Vec::new(),
            ring,
        }
    }

    /// Block `(bx, by)`'s generated scenery alone (the far trees'): each object and where it
    /// stands in the block.
    /// Block `(bx, by)`'s scenery for the far trees: each object's foot lowered to the far
    /// terrain where its coarser `levels` ([`crate::far::levels_near`]) cut the ground under it.
    pub fn far_trees(
        &mut self,
        store: &RetailDatStore,
        region: &Region,
        (bx, by): (i32, i32),
        levels: std::ops::RangeInclusive<u32>,
    ) -> Vec<(DataId, Affine3A)> {
        let id = block_id(bx, by);
        let Some(lb) = decode::<CellLandblock>(store, DbType::LandBlock, landblock_did(id)) else {
            return Vec::new();
        };
        let info = decode::<LandblockInfo>(store, DbType::Lbi, lbi_did(id));
        let mut out = self.scenery_of(store, region, &lb, info.as_ref(), (bx, by));
        let h = |x: usize, y: usize| self.table[usize::from(lb.height[x.min(8) * 9 + y.min(8)])];
        for (_, at) in &mut out {
            let (x, y) = (at.translation.x, at.translation.y);
            // A level's vertices are every 2^k-th of the block's, from its corner.
            for k in levels.clone() {
                let s = 1usize << k.min(3);
                #[allow(clippy::cast_precision_loss)]
                let cell = 24.0 * s as f32;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let (gx, gy) = (
                    ((x / cell).floor().max(0.0) as usize * s).min(8 - s),
                    ((y / cell).floor().max(0.0) as usize * s).min(8 - s),
                );
                #[allow(clippy::cast_precision_loss)]
                let (fx, fy) = (
                    ((x - 24.0 * gx as f32) / cell).clamp(0.0, 1.0),
                    ((y - 24.0 * gy as f32) / cell).clamp(0.0, 1.0),
                );
                let mut low = h(gx, gy) * (1.0 - fx) * (1.0 - fy)
                    + h(gx + s, gy) * fx * (1.0 - fy)
                    + h(gx, gy + s) * (1.0 - fx) * fy
                    + h(gx + s, gy + s) * fx * fy;
                if self.smooth.is_some() {
                    // Landscape Smoothing's far rings: the Catmull-Rom surface (far.wgsl), from
                    // this block's vertices.
                    let (wx, wy) = (catmull(fx), catmull(fy));
                    let idx = |g: usize, k: usize| (g + k * s).saturating_sub(s).min(8);
                    let mut c = 0.0;
                    for (b, wb) in wy.iter().enumerate() {
                        for (a, wa) in wx.iter().enumerate() {
                            c += wa * wb * h(idx(gx, a), idx(gy, b));
                        }
                    }
                    low = low.min(c);
                }
                at.translation.z = at.translation.z.min(low);
            }
        }
        out
    }

    pub fn scenery(
        &mut self,
        store: &RetailDatStore,
        region: &Region,
        (bx, by): (i32, i32),
    ) -> Vec<(DataId, Affine3A)> {
        let id = block_id(bx, by);
        let Some(lb) = decode::<CellLandblock>(store, DbType::LandBlock, landblock_did(id)) else {
            return Vec::new();
        };
        let info = decode::<LandblockInfo>(store, DbType::Lbi, lbi_did(id));
        self.scenery_of(store, region, &lb, info.as_ref(), (bx, by))
    }

    fn scenery_of(
        &self,
        store: &RetailDatStore,
        region: &Region,
        lb: &CellLandblock,
        info: Option<&LandblockInfo>,
        (bx, by): (i32, i32),
    ) -> Vec<(DataId, Affine3A)> {
        let land = pyreal_terrain::land::mesh::generate_landblock_with_table(
            lb,
            region,
            &self.table,
            bx,
            by,
            1,
            pyreal_terrain::land::mesh::Direction::InViewerBlock,
        );
        let building_cells: Vec<u16> = info
            .iter()
            .flat_map(|i| &i.buildings)
            .map(|b| outside_cell_index(b.frame.origin.x, b.frame.origin.y))
            .collect();
        let env = SceneryEnv {
            scenes: &|id| decode::<SceneRecord>(store, DbType::Scene, id),
            has_building: &|cell| building_cells.contains(&cell),
            shape: &|id| {
                self.shapes
                    .borrow_mut()
                    .entry(id.0)
                    .or_insert_with(|| within_block_shape(store, id))
                    .clone()
            },
        };
        generate_scenery(lb, &land, region, bx, by, &env)
            .into_iter()
            .map(|p| (p.gfxobj, object_affine(&p.frame, p.scale)))
            .collect()
    }
}

/// Catmull-Rom weights at `t`.
fn catmull(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [
        0.5 * (-t3 + 2.0 * t2 - t),
        0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
        0.5 * (-3.0 * t3 + 4.0 * t2 + t),
        0.5 * (t3 - t2),
    ]
}

/// The pack's trees of one far block as cards alone (each scenery object the pack has a level of
/// pictures for, [`FAR_TREE_LEAST`] across or more), `scenery` as [`Planner::scenery`] gives it,
/// the block's corner at `origin`; the instances it placed. A share `keep` of them stands (the
/// same ones on every visit), each wider by the fourth root of what was left out.
pub fn place_far_trees(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    scenery: &[(DataId, Affine3A)],
    origin: Vec3,
    keep: f32,
) -> usize {
    if loader.pack.is_none() {
        return 0;
    }
    let at_block = Affine3A::from_translation(origin - Vec3::Z * FAR_TREE_SINK);
    let wider = Affine3A::from_scale(Vec3::splat(1.0 / keep.clamp(0.01, 1.0).sqrt().sqrt()));
    let mut placed = 0;
    for (gfxobj, local) in scenery {
        if keep < 1.0 && far_tree_hash(local.translation.truncate()) >= keep {
            continue;
        }
        let Some(card) = loader.far_card(engine, *gfxobj) else {
            continue;
        };
        let across = engine.scene.mesh(card).map_or(0.0, |m| m.radius * 2.0);
        if across * local.matrix3.z_axis.length() < FAR_TREE_LEAST {
            continue;
        }
        let local = &(*local * wider);
        let object = loader.next_object();
        if loader.add_instance(
            engine,
            Instance::at(card, at_block * *local, object, OUTSIDE),
        ) {
            placed += 1;
        }
    }
    loader.stats.instances += placed;
    placed
}

/// A far tree's lot by where it stands in its block (to the decimetre), in `[0, 1)`.
fn far_tree_hash(at: glam::Vec2) -> f32 {
    let (x, y) = (
        pyreal_primitives::num::to_i32((at.x * 10.0).round()),
        pyreal_primitives::num::to_i32((at.y * 10.0).round()),
    );
    #[allow(clippy::cast_sign_loss)]
    let mut h = (x as u32).wrapping_mul(0x8DA6_B343) ^ (y as u32).wrapping_mul(0xD816_3841);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    #[allow(clippy::cast_precision_loss)]
    let v = (h >> 8) as f32 / 16_777_216.0;
    v
}

/// The pack's trees on the far rings: for each block up to `rings` blocks past `area`, retail's
/// scenery generated as the client generates it, each object the pack has a level of pictures for
/// placed as that card alone, its foot on the far terrain whose first level is drawn to
/// `first_range` metres. The near blocks keep their own.
pub fn load_far_trees(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
    area: Area,
    rings: i32,
    first_range: f32,
) -> usize {
    if loader.pack.is_none() || rings <= 0 {
        return 0;
    }
    let mut planner = Planner::new(region);
    let (cx, cy) = area.center_block();
    let outer = area.radius + rings;
    let mut placed = 0;
    for bx in cx - outer..=cx + outer {
        for by in cy - outer..=cy + outer {
            let near = (bx - cx).abs() <= area.radius && (by - cy).abs() <= area.radius;
            if near || !(0..=0xFE).contains(&bx) || !(0..=0xFE).contains(&by) {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let d = glam::Vec2::new((bx - cx) as f32, (by - cy) as f32).length() * 192.0;
            let levels = crate::far::levels_near(first_range, d, 192.0);
            let scenery = planner.far_trees(store, region, (bx, by), levels);
            let ring = (bx - cx).abs().max((by - cy).abs()) - area.radius;
            placed += place_far_trees(
                engine,
                loader,
                &scenery,
                area.block_origin(bx, by),
                far_tree_keep(ring),
            );
        }
    }
    placed
}

/// Landmark `mark` of far block `block` (its corner at `origin`) placed as its model alone, the
/// look and degrade chain the near block draws it with, with no lights, particles or rooms, or as
/// its pack's far tree card; the instances it made.
pub fn place_landmark(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    block: (i32, i32),
    origin: Vec3,
    mark: &crate::landmarks::Landmark,
) -> Vec<u32> {
    if mark.kind == crate::landmarks::Kind::Card {
        let at = Affine3A::from_translation(origin) * mark.at;
        if let Some(card) = loader.far_card(engine, mark.id) {
            let object = loader.next_object();
            loader.add_instance(engine, Instance::at(card, at, object, OUTSIDE));
        }
        let placed = loader.take_placed();
        loader.stats.instances += placed.len();
        return placed;
    }
    let at = Affine3A::from_translation(origin) * mark.at;
    let local = mark.at.translation.into();
    let look = if mark.building {
        None
    } else {
        loader
            .dated_look(store, mark.id, block, local)
            .or_else(|| loader.local_look(store, mark.id, block_id(block.0, block.1)))
            .or_else(|| loader.standing_look(mark.id, block, local))
    };
    loader.place_model(engine, store, mark.id, at, look);
    let placed = loader.take_placed();
    loader.stats.instances += placed.len();
    placed
}

impl AssetLoader {
    /// Object `id`'s model alone at `at` outdoors, as [`Self::place_object_as`] draws it: the
    /// pack's in place of the files' (look `look`, else by where it stands), else its parts with
    /// their chains linked.
    fn place_model(
        &mut self,
        engine: &mut Engine,
        store: &RetailDatStore,
        id: DataId,
        at: Affine3A,
        look: Option<usize>,
    ) {
        let look = look.unwrap_or_else(|| {
            self.pack.as_ref().map_or(0, |p| {
                let t = at.translation;
                p.look_of(
                    id,
                    t.x.to_bits() ^ t.y.to_bits().rotate_left(11) ^ t.z.to_bits().rotate_left(22),
                )
            })
        });
        if let Some((mesh, _)) = self
            .pack
            .is_some()
            .then(|| self.pack_mesh(engine, Some(store), id, look))
            .flatten()
        {
            let object = self.next_object();
            self.add_instance(engine, Instance::at(mesh, at, object, OUTSIDE));
            return;
        }
        let object = self.next_object();
        for (part, scroll) in object_parts_scrolled(store, id) {
            let Some(mesh) = self.scrolled_mesh(engine, store, part.gfxobj, scroll) else {
                continue;
            };
            // Past the loaded land nothing draws what a stand-in level holds the place of (a
            // fall's water), so the level it stands in for is drawn from the start.
            let mesh = engine.scene.stands_in_for(mesh).unwrap_or(mesh);
            self.add_instance(
                engine,
                Instance::at(mesh, at * part.transform, object, OUTSIDE),
            );
        }
    }
}

/// The far landmarks round `area` under `rule`: for each block past it out to `far` blocks, the
/// landmarks whose reach takes them to the area's centre block, placed as
/// [`place_landmark`] places them. How many were placed.
pub fn load_far_landmarks(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    area: Area,
    far: i32,
    rule: crate::landmarks::Rule,
) -> usize {
    let (cx, cy) = area.center_block();
    let mut sizes = HashMap::new();
    let scenery = crate::landmarks::Scenery::of(store);
    let mut placed = 0;
    for bx in cx - far..=cx + far {
        for by in cy - far..=cy + far {
            if (bx - cx).abs().max((by - cy).abs()) <= area.radius {
                continue;
            }
            let origin = area.block_origin(bx, by);
            let centre = area.block_origin(cx, cy).truncate() + glam::Vec2::splat(96.0);
            let trees = crate::landmarks::tree_reach(area.radius, far);
            for m in crate::landmarks::gather(store, (bx, by), rule, &scenery, &mut sizes) {
                let at = origin.truncate() + m.at.translation.truncate();
                if crate::landmarks::seen(&m, at.distance(centre), far, trees) {
                    placed += usize::from(
                        !place_landmark(engine, loader, store, (bx, by), origin, &m).is_empty(),
                    );
                }
            }
        }
    }
    placed
}

/// The pack's ground cover kinds made ready for the cover pass: each kind's three levels of shape
/// in the pools, and a card baked from its near level (sixteen views round it) for the distance.
/// The roads it keeps off are `region`'s road alpha maps, read from `store`.
pub fn load_cover(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
) {
    let Some(pack) = loader.pack.as_ref().map(Arc::clone) else {
        return;
    };
    let mut kinds = Vec::new();
    for (k, c) in pack.pack.ground_cover.iter().enumerate() {
        let Some(model) = pack.model(c.id) else {
            continue;
        };
        let shapes: Vec<&crate::pack::PackLod> = model
            .lods
            .iter()
            .filter(|l| l.views.is_none() && !l.shadows_only)
            .take(crate::cover::LEVELS - 1)
            .collect();
        let Some(near) = shapes.first() else {
            continue;
        };
        let mut draws: [Vec<(u32, u32, u32)>; crate::cover::LEVELS] = Default::default();
        let mut ends = [0.0; crate::cover::LEVELS];
        let mut last = 0.0f32;
        for l in 0..crate::cover::LEVELS - 1 {
            // A kind with fewer levels keeps its last one on.
            let lod = shapes.get(l).copied().unwrap_or(shapes[shapes.len() - 1]);
            last = if lod.distance.is_finite() {
                lod.distance
            } else {
                last.max(10.0) * 1.5
            };
            ends[l] = last;
            if l < shapes.len() {
                draws[l] = loader
                    .cover_level(engine, lod, model.foliage, None)
                    .unwrap_or_default();
            } else {
                draws[l] = draws[l - 1].clone();
            }
        }
        ends[crate::cover::LEVELS - 1] = last * crate::cover::CARD_REACH;
        let mut albedo = 0.0;
        if let Some(card) = bake_card(&pack, near, model.foliage) {
            albedo = crate::pack::image_mean(&card.colour, 128)
                .map_or(0.0, |[r, g, b]| 0.2126 * r + 0.7152 * g + 0.0722 * b);
            let colour = crate::pack::image_pixels(&card.colour, true)
                .and_then(|p| engine.materials.add_texture(&engine.gpu, &p).ok());
            let normal = crate::pack::image_pixels(&card.normal, false)
                .and_then(|p| engine.materials.add_texture(&engine.gpu, &p).ok());
            for t in [colour, normal].into_iter().flatten() {
                engine.materials.pin_texture(t);
            }
            if let (Some(colour), Some(normal)) = (colour, normal) {
                let mut lod = card.lod;
                // Names the cache keeps for the baked pictures, past any the pack has.
                let at = u32::MAX - 2 * u32::try_from(k).unwrap_or(0) - 1;
                for p in &mut lod.primitives {
                    p.material.base_color_image = Some(at);
                    p.material.normal_image = Some(at - 1);
                }
                draws[crate::cover::LEVELS - 1] = loader
                    .cover_level(engine, &lod, model.foliage, Some((colour, normal)))
                    .unwrap_or_default();
            }
        }
        let (centre, radius) = model.bounds;
        kinds.push(crate::cover::CoverKind {
            id: c.id.0,
            grounds: c.grounds,
            density: c.density,
            scale: c.scale,
            steepest: c.steepest,
            height: (centre[2] + radius).max(0.05),
            radius: radius + (centre[0] * centre[0] + centre[1] * centre[1]).sqrt(),
            wind: model.wind,
            albedo,
            ends,
            draws,
        });
    }
    if !kinds.is_empty() {
        let source = TextureSource::new(store);
        let roads = crate::cover::road_fields(region.land_surf.tex_merge.as_ref(), &mut |id| {
            source.alpha(id, false).ok()
        });
        let mut cover =
            crate::cover::Cover::new(&engine.gpu, &engine.renderer.cover_pipelines, kinds, &roads);
        // The grounds whose pack material keeps the pebbles off, as the world's region lays them.
        let bare = |ground: pyreal_assets::art_pack::Ground, terrain_type: u32| {
            let record = region
                .land_surf
                .tex_merge
                .as_ref()
                .and_then(|tm| get_terrain_tex(tm, terrain_type))
                .and_then(|d| loader.print_of(Some(store), d.tex_gid));
            pack.ground_index(ground, false, record.as_ref())
                .is_some_and(|i| !pack.pack.grounds[i].pebbles)
        };
        let types = (0u8..32)
            .filter(|&t| {
                let worn = crate::snowed::wears(region, u32::from(t));
                u8::try_from(worn)
                    .is_ok_and(|w| bare(pyreal_assets::art_pack::Ground::Type(w), worn))
            })
            .fold(0u32, |m, t| m | 1 << t);
        let road = bare(pyreal_assets::art_pack::Ground::Road, ROAD_TERRAIN_TYPE);
        cover.keep_pebbles_off(types, road);
        cover.set_snowed(crate::snowed::snowed_types(region));
        if let Some((slot, per_m)) = stone_picture(engine, loader, store, region) {
            cover.set_stone_picture(slot, per_m);
        }
        for (t, c) in (0u32..).zip(&loader.ground_colours) {
            if let Some(c) = c {
                cover.set_ground(&engine.gpu, t, *c);
            }
        }
        engine.renderer.set_cover(&engine.gpu, cover);
    }
}

/// The picture the cover's stones are drawn with: the region's bare rock ground as the land draws
/// it (the pack's where it has one), pinned with its companions, and its repeats a metre.
fn stone_picture(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
) -> Option<(u32, f32)> {
    pinned_ground(engine, loader, store, region, "BarrenRock", 0)
}

/// Gives the bed under water drawn as water the region's mud ground as the land draws it (the
/// pack's where it has one), and steep ground under it its bare rock, once.
pub fn set_bed_picture(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
) {
    if engine.renderer.bed.is_none() {
        engine.renderer.bed = pinned_ground(engine, loader, store, region, "MudRichDirt", 5);
    }
    if engine.renderer.cliff_rock.is_none() {
        engine.renderer.cliff_rock = stone_picture(engine, loader, store, region);
    }
}

/// The region's ground named `name` (terrain type `fallback` where it names none) as the land
/// draws it, pinned with its companions so eviction never frees it, and its repeats a metre.
fn pinned_ground(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
    name: &str,
    fallback: usize,
) -> Option<(u32, f32)> {
    let terrain_type = region
        .terrain_types
        .iter()
        .position(|t| t.terrain_name.eq_ignore_ascii_case(name))
        .unwrap_or(fallback);
    let later = loader.later_ground(store);
    let terrain_type = u32::try_from(terrain_type).ok()?;
    // Its own ground, not the snow a winter region lays over it.
    let (slot, tiling, _) = Ground {
        loader,
        engine: &mut *engine,
        store,
        region,
        later: later.as_deref(),
    }
    .laid(terrain_type, terrain_type)?;
    let none = crate::asset::material::NO_TEXTURE;
    let companions = engine.materials.companions(slot).unwrap_or([none; 8]);
    for t in [slot, companions[0], companions[1]] {
        if t != none {
            engine.materials.pin_texture(t);
        }
    }
    // A layer's tiling: repeats a cell, or (below nought) metres a repeat.
    let per_m = if tiling >= 0.0 {
        tiling / CELL_SIZE
    } else {
        -1.0 / tiling
    };
    Some((slot, per_m))
}

/// Whether `lod` draws a retail surface with no picture of the pack's own: its card was baked
/// blank there, so the shape stays on in its place.
fn wears_retail(lod: &crate::pack::PackLod) -> bool {
    lod.primitives
        .iter()
        .any(|p| p.material.retail.is_some() && p.material.base_color_image.is_none())
}

/// A card of a pack level, drawn from round it with its base colour pictures (`pack`'s).
fn bake_card(
    pack: &EnginePack,
    lod: &crate::pack::PackLod,
    foliage: bool,
) -> Option<pyreal_art_pack::cards::Card> {
    use pyreal_art_pack::cards::{bake_parts, Part, Texels};
    let pictures: Vec<Option<Texels>> = lod
        .primitives
        .iter()
        .map(|p| {
            let image = pack
                .pack
                .images
                .get(p.material.base_color_image? as usize)?;
            let level = image.levels.first()?;
            let rgba = match image.format {
                Some(f) => pyreal_codecs::block_codec::decode(f, image.width, image.height, level),
                None => level.to_vec(),
            };
            Texels::new(image.width, image.height, rgba)
        })
        .collect();
    let parts: Vec<Part<'_>> = lod
        .primitives
        .iter()
        .zip(&pictures)
        .map(|(p, t)| Part {
            vertices: &p.vertices,
            indices: &p.indices,
            picture: t.as_ref(),
            base_color: p.material.base_color,
            cut: p.material.alpha_cutoff,
            double_sided: p.material.double_sided,
            roughness: p.material.roughness,
        })
        .collect();
    bake_parts(&parts, foliage, pyreal_art_pack::images::Blocks::Nearest)
}

/// A block's ground as it was placed: its mesh (drawn once an instance is made of it), its cells'
/// records in the terrain cell pool, and each cell's box and list of the room volumes cutting it.
#[derive(Debug, Clone)]
pub struct PlacedGround {
    pub mesh: MeshId,
    pub transform: Affine3A,
    pub cells_first: u32,
    pub records: Vec<crate::terrain::CellRecord>,
    pub boxes: Vec<(Vec3, Vec3)>,
}

impl PlacedGround {
    /// The block's ground as an instance.
    #[must_use]
    pub fn instance(&self) -> Instance {
        Instance::at(self.mesh, self.transform, u32::MAX, OUTSIDE)
    }

    /// Its box.
    #[must_use]
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.boxes
            .iter()
            .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), b| {
                (lo.min(b.0), hi.max(b.1))
            })
    }

    /// The textures its cells lay.
    pub fn textures(&self) -> impl Iterator<Item = u32> + '_ {
        self.records
            .iter()
            .flat_map(|r| &r.layers)
            .flat_map(|l| [l.texture, l.alpha])
    }

    /// Moves it by `delta`.
    pub fn translate(&mut self, delta: Vec3) {
        self.transform.translation += glam::Vec3A::from(delta);
        for b in &mut self.boxes {
            b.0 += delta;
            b.1 += delta;
        }
    }

    /// Frees its cut lists, its cell records and its mesh (its instance, if any, is gone).
    pub fn free(&self, engine: &mut Engine) {
        for r in &self.records {
            if r.cut_count > 0 {
                engine
                    .scene
                    .cut_lists
                    .free(u64::from(r.cut_first), u64::from(r.cut_count));
            }
        }
        engine
            .scene
            .free_terrain_cells(self.cells_first, self.records.len() as u64);
        engine.scene.free_mesh(self.mesh);
        engine.renderer.rays.forget(self.mesh);
    }
}

/// Places the rooms of `plan` (a block whose south-west corner is at `origin`) with their
/// furniture, and links their portals; their slots.
pub fn place_rooms(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    plan: &BlockPlan,
    origin: Vec3,
) -> Vec<u32> {
    let mut slots = Vec::with_capacity(plan.cells.len());
    place_rooms_run(
        engine,
        loader,
        store,
        plan,
        origin,
        0..plan.cells.len(),
        &mut slots,
    );
    slots
}

/// [`place_rooms`] a run at a time: rooms `range`, their slots added to `slots`; the portals are
/// linked once the last is placed.
pub fn place_rooms_run(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    plan: &BlockPlan,
    origin: Vec3,
    range: std::ops::Range<usize>,
    slots: &mut Vec<u32>,
) {
    let last = range.end >= plan.cells.len();
    for k in range.start..range.end.min(plan.cells.len()) {
        slots.push(loader.place_cell(
            engine,
            store,
            &plan.cells[k],
            #[cfg(feature = "natural-edges")]
            plan.corners.get(k).and_then(Option::as_ref),
            origin,
        ));
    }
    if last {
        engine.cells.link_slots(slots);
        loader.stats.cell_failures += plan.cell_failures;
    }
}

/// Takes the rooms in `slots` out of the cell graph and their volumes out of the cut pool; the
/// boxes of the volumes taken.
pub fn remove_rooms(engine: &mut Engine, slots: &[u32]) -> Vec<(Vec3, Vec3)> {
    let gone = remove_cuts(engine, slots);
    for &s in slots {
        engine.cells.remove(s);
    }
    gone
}

/// Builds `plan`'s ground (a block whose south-west corner is at `origin`): its mesh in the pools
/// and its cells' records, cut by the room volumes placed so far. No instance is made of it yet.
pub fn place_ground(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
    plan: &BlockPlan,
    origin: Vec3,
) -> Option<PlacedGround> {
    let lb = plan.record.as_ref()?;
    let table = height_table(region);
    let (bx, by) = plan.block;
    let heights = |gx: i32, gy: i32| -> Option<f32> {
        let (nbx, nby) = (gx.div_euclid(8), gy.div_euclid(8));
        let (vx, vy) = (gx.rem_euclid(8), gy.rem_euclid(8));
        let (_, r) = plan.around.iter().find(|(k, _)| *k == (nbx, nby))?;
        let r = r.as_ref()?;
        let i = usize::try_from(vx * 9 + vy).ok()?;
        Some(table[usize::from(r.height[i])])
    };
    let material = loader.terrain_material(engine)?;
    let ground = {
        let later = loader.later_ground(store);
        let mut g = Ground {
            loader: &mut *loader,
            engine: &mut *engine,
            store,
            region,
            later: later.as_deref(),
        };
        build_ring_block(
            lb,
            region,
            &table,
            bx,
            by,
            &heights,
            0,
            &mut g,
            plan.ground.as_deref(),
            plan.ring,
        )
    };
    let boxes: Vec<(Vec3, Vec3)> = ground
        .cell_vertices
        .iter()
        .map(|r| {
            ground
                .mesh
                .vertices
                .get(r.clone())
                .unwrap_or_default()
                .iter()
                .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| {
                    let p = origin + Vec3::from(v.position);
                    (lo.min(p), hi.max(p))
                })
        })
        .collect();
    let mut records = ground.cells.clone();
    for r in &mut records {
        r.cut_first = 0;
        r.cut_count = 0;
    }
    let mut cell_bytes = Vec::new();
    for c in &records {
        c.write(&mut cell_bytes);
    }
    let first = engine
        .scene
        .add_terrain_cells(&engine.gpu, &cell_bytes)
        .ok()?;
    let mut mesh = ground.mesh.clone();
    for v in &mut mesh.vertices {
        v.extra[0] += first;
    }
    let Ok(id) = engine.scene.add_mesh(&engine.gpu, &mesh, |_| {
        Some((material, PipelineKind::Terrain))
    }) else {
        engine.scene.free_terrain_cells(first, records.len() as u64);
        return None;
    };
    let mut placed = PlacedGround {
        mesh: id,
        transform: Affine3A::from_translation(origin),
        cells_first: first,
        records,
        boxes,
    };
    cut_ground(engine, loader, &mut placed);
    loader.stats.blocks += 1;
    Some(placed)
}

/// Works out again which room volumes cut each of `ground`'s cells (rooms came or went), and
/// writes its records.
pub fn cut_ground(engine: &mut Engine, loader: &mut AssetLoader, ground: &mut PlacedGround) {
    for r in &mut ground.records {
        if r.cut_count > 0 {
            engine
                .scene
                .cut_lists
                .free(u64::from(r.cut_first), u64::from(r.cut_count));
        }
        r.cut_first = 0;
        r.cut_count = 0;
    }
    for (rec, (lo, hi)) in ground.records.iter_mut().zip(&ground.boxes) {
        let list = cuts_over(engine, *lo - 0.1, *hi + 0.1);
        if list.is_empty() {
            continue;
        }
        if let Ok(first) = engine.scene.add_cut_list(&engine.gpu, &list) {
            rec.cut_first = first;
            rec.cut_count = u32::try_from(list.len()).unwrap_or(0);
            loader.stats.cut_cells += 1;
        }
    }
    let mut bytes = Vec::new();
    for c in &ground.records {
        c.write(&mut bytes);
    }
    engine
        .scene
        .terrain_cells
        .write(&engine.gpu.queue, u64::from(ground.cells_first), &bytes);
}

/// Places `plan`'s statics and buildings' shells (a block whose south-west corner is at
/// `origin`), limiting how far its rooms (placed first) are looked into to their buildings' reach.
pub fn place_statics(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    plan: &BlockPlan,
    origin: Vec3,
) {
    place_statics_run(engine, loader, store, plan, origin, 0..plan.statics());
}

impl BlockPlan {
    /// Its statics and buildings, together.
    #[must_use]
    pub fn statics(&self) -> usize {
        self.info
            .as_ref()
            .map_or(0, |i| i.objects.len() + i.buildings.len())
    }
}

/// [`place_statics`] a run at a time: statics `range` of [`BlockPlan::statics`] (its objects,
/// then its buildings).
pub fn place_statics_run(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    plan: &BlockPlan,
    origin: Vec3,
    range: std::ops::Range<usize>,
) {
    let Some(info) = &plan.info else {
        return;
    };
    let at_block = Affine3A::from_translation(origin);
    let base = u32::from(block_id(plan.block.0, plan.block.1)) << 16;
    let buildings: Vec<_> = info
        .buildings
        .iter()
        .map(|b| (b.id.0, b.frame.origin))
        .collect();
    for i in range {
        if let Some(o) = info.objects.get(i) {
            let hosts = engine.particles.hosts.len();
            let lift = plan.static_lifts.get(i).copied().unwrap_or(0.0);
            let o_at = o.frame.origin;
            let o_at = Vec3::new(o_at.x, o_at.y, o_at.z);
            let dated = loader
                .dated_look(store, o.id, plan.block, o_at)
                .or_else(|| loader.local_look(store, o.id, block_id(plan.block.0, plan.block.1)))
                .or_else(|| loader.bare_look(store, o.id, plan.land.as_ref(), o_at))
                .or_else(|| loader.standing_look(o.id, plan.block, o_at));
            loader.place_object_as(
                engine,
                store,
                o.id,
                at_block
                    * Affine3A::from_translation(Vec3::Z * lift)
                    * object_affine(&o.frame, 1.0),
                false,
                OUTSIDE,
                dated,
            );
            if let Some(part) = crate::beacons::is_beacon(o.id.0, o.frame.origin, &buildings) {
                for h in engine.particles.hosts.iter_mut().skip(hosts) {
                    h.beacon = Some(part);
                }
            }
            loader.stats.statics += 1;
            continue;
        }
        let k = i - info.objects.len();
        let Some(b) = info.buildings.get(k) else {
            continue;
        };
        // Its rooms are looked into only while retail would draw its shell.
        let reach = plan.reaches.get(k).copied().unwrap_or(f32::INFINITY);
        for p in &b.portals {
            for &c in p.stab_list.iter().chain(std::iter::once(&p.other_cell_id)) {
                engine.cells.limit_reach(base | u32::from(c), reach);
            }
        }
        // Its shell, its outside walls and roofs, takes the outside's stain (Wear Patterns).
        loader.wearing = crate::asset::mesh::WEAR_OUTSIDE;
        #[cfg(feature = "natural-edges")]
        {
            loader.shell = plan.shells.get(k).cloned().unwrap_or_default();
        }
        loader.place_object(
            engine,
            store,
            b.id,
            at_block * object_affine(&b.frame, 1.0),
            false,
        );
        loader.wearing = 0;
        #[cfg(feature = "natural-edges")]
        loader.shell.clear();
        loader.stats.buildings += 1;
    }
}

/// Where a pack model's wear (`AssetLoader::wearing`) rides in its `pack_meshes` key's look.
const WORN_LOOK_SHIFT: usize = 40;

/// The material each surface of `mesh`'s one-sided polygons is drawn with, by its `draws`.
#[cfg(feature = "natural-edges")]
fn drawn_with(
    mesh: &crate::asset::mesh::MeshData,
    draws: &[Option<(u32, PipelineKind)>],
) -> std::collections::BTreeMap<DataId, u32> {
    let one = mesh.submeshes.iter().zip(draws);
    one.filter(|(s, _)| s.sides == Sides::One)
        .filter_map(|(s, d)| Some((s.surface?, (*d)?.0)))
        .collect()
}

/// The Wear Patterns stain room `d` takes: a dungeon's where it is never seen from outside, else
/// a building's rooms'.
fn room_wear(d: &DecodedCell) -> u32 {
    if d.cell.flags & 1 == 0 {
        crate::asset::mesh::WEAR_DUNGEON
    } else {
        crate::asset::mesh::WEAR_INSIDE
    }
}

/// The forges and fire pits among a room's `objects` (each placed where), for
/// [`crate::flames::firebox_of`].
fn fireboxes_of(objects: impl Iterator<Item = (DataId, Affine3A)>) -> Vec<(u32, Affine3A)> {
    objects
        .filter(|(id, _)| crate::flames::holds_fire(id.0))
        .map(|(id, at)| (id.0, at))
        .collect()
}

/// Places `plan`'s scenery `range` (a block whose south-west corner is at `origin`).
pub fn place_scenery(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    plan: &BlockPlan,
    origin: Vec3,
    range: std::ops::Range<usize>,
) {
    let at_block = Affine3A::from_translation(origin);
    for (gfxobj, local) in plan.scenery.get(range).unwrap_or_default() {
        let dated = loader
            .dated_look(store, *gfxobj, plan.block, local.translation.into())
            .or_else(|| loader.local_look(store, *gfxobj, block_id(plan.block.0, plan.block.1)))
            .or_else(|| {
                loader.bare_look(store, *gfxobj, plan.land.as_ref(), local.translation.into())
            })
            .or_else(|| loader.standing_look(*gfxobj, plan.block, local.translation.into()));
        loader.place_object_as(
            engine,
            store,
            *gfxobj,
            at_block * *local,
            true,
            OUTSIDE,
            dated,
        );
        loader.stats.scenery += 1;
    }
}

/// The land field of the blocks `lands` lay, `blocks` blocks a side from block `first`, its first
/// vertex at `origin` in render space, with its water and shore field worked out.
#[must_use]
pub fn land_field(
    lands: &[&crate::land::BlockLand],
    first: (i32, i32),
    blocks: usize,
    origin: glam::Vec2,
) -> crate::land::LandField {
    let mut land = crate::land::LandField::new(first, (blocks, blocks), origin);
    for b in lands {
        land.add_block(b);
    }
    land.finish(&crate::water::WaterTable::default());
    land.shore = Some(std::sync::Arc::new(crate::shore::ShoreField::build(&land)));
    land
}

/// Puts `land` on the GPU beside the ground: the water's surface, the cover's and the wet ground's
/// reading of it.
pub fn set_land(engine: &mut Engine, land: crate::land::LandField) {
    engine.renderer.set_land(&engine.gpu, &land);
    engine.land = Some(land);
}

/// Places `area` into `engine`: its rooms first, then each block's ground with the rooms' volumes
/// cut out of it, its statics and buildings' shells from its landblock information, and its
/// generated scenery; then the land field, the cover and the ground's material.
pub fn load_area(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
    area: Area,
) {
    load_area_smoothed(engine, loader, store, region, area, 0);
}

/// [`load_area`] with Landscape Smoothing at strength `smoothing`.
pub fn load_area_smoothed(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    region: &Region,
    area: Area,
    smoothing: u8,
) {
    let kept = Arc::new(
        engine
            .fall_models
            .iter()
            .flat_map(crate::falls::FallModel::pins)
            .collect(),
    );
    let mut planner = Planner::new(region).smoothing(smoothing).keeping(kept);
    #[cfg(feature = "natural-edges")]
    {
        planner = planner.rounding(loader.rounding());
    }
    let (cx, cy) = area.center_block();
    let retail = loader.retail_reach;
    let furnished = |(bx, by): (i32, i32)| {
        !retail || (bx - cx).abs().max((by - cy).abs()) <= RETAIL_OBJECT_BLOCKS
    };
    let plans: Vec<BlockPlan> = area
        .blocks()
        .into_iter()
        .map(|b| {
            if furnished(b) {
                planner.block(store, region, b)
            } else {
                let ring = pyreal_landscape::block_orient(b.0 - cx, b.1 - cy);
                Planner::bare_block(store, b, ring)
            }
        })
        .collect();
    for p in plans.iter().filter(|p| furnished(p.block)) {
        place_rooms(
            engine,
            loader,
            store,
            p,
            area.block_origin(p.block.0, p.block.1),
        );
    }
    for p in &plans {
        let origin = area.block_origin(p.block.0, p.block.1);
        if let Some(g) = place_ground(engine, loader, store, region, p, origin) {
            let _ = engine.scene.add_instance(g.instance());
        }
        if furnished(p.block) {
            place_statics(engine, loader, store, p, origin);
            place_scenery(engine, loader, store, p, origin, 0..p.scenery.len());
        }
    }
    let _ = loader.take_placed();
    engine.renderer.world_origin = area.world_origin();
    if engine.renderer.cover.is_none() {
        load_cover(engine, loader, store, region);
    }
    let reach = if retail {
        area.radius.min(RETAIL_OBJECT_BLOCKS)
    } else {
        area.radius
    };
    let blocks = usize::try_from(reach * 2 + 1).unwrap_or(1);
    let lands: Vec<&crate::land::BlockLand> =
        plans.iter().filter_map(|p| p.land.as_ref()).collect();
    let land = land_field(
        &lands,
        (cx - reach, cy - reach),
        blocks,
        area.block_origin(cx - reach, cy - reach).truncate(),
    );
    set_land(engine, land);
    if let Some(m) = loader.terrain_material(engine) {
        engine.renderer.terrain_material = m;
    }
    set_bed_picture(engine, loader, store, region);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part's dressed brightness goes with its freed mesh and with a cleared world, so the memo
    /// stays bounded by what is loaded.
    #[test]
    fn dressed_brightness_is_let_go_with_its_mesh_and_the_world() {
        let mut loader = AssetLoader::default();
        let dress = Dress::default();
        loader.meshes.insert(7, Some(MeshId(70)));
        loader.meshes.insert(8, Some(MeshId(80)));
        loader.lumas.insert((7, dress.clone()), Some((0.5, 1.0)));
        loader.lumas.insert((8, dress.clone()), Some((0.25, 1.0)));
        let none = std::collections::HashSet::new();
        loader.forget(&std::iter::once(70).collect(), &none, &none);
        assert!(
            !loader.lumas.contains_key(&(7, dress.clone())),
            "freed with its mesh"
        );
        assert!(
            loader.lumas.contains_key(&(8, dress.clone())),
            "kept while its mesh is"
        );
        loader.clear_world();
        assert!(loader.lumas.is_empty(), "cleared with the world");
    }

    /// A pack read as drawn has its models' pictures read ahead once each, taken by the loader,
    /// and read ahead again once the loader frees them.
    #[test]
    fn a_packed_packs_model_pictures_are_read_ahead_once_until_freed() {
        const PNG: [u8; 70] = [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 56, 145,
            98, 244, 31, 0, 5, 180, 2, 94, 31, 58, 251, 203, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66,
            96, 130,
        ];
        let gltf = r#"{"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]}],
            "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
            "textures": [{"source": 0}], "images": [{"uri": "bark.png"}],
            "buffers": [{"uri": "tri.bin", "byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}]}"#;
        let bin: Vec<u8> = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 3.0, 0.0]
            .iter()
            .flat_map(|c| c.to_le_bytes())
            .collect();
        let files: HashMap<&str, Vec<u8>> = HashMap::from([
            ("tree/lod0.gltf", gltf.as_bytes().to_vec()),
            ("tree/tri.bin", bin),
            ("tree/bark.png", PNG.to_vec()),
        ]);
        let manifest = "[pack]\nname = \"Test\"\nformat = 1\n[[model]]\nid = \"0x02000258\"\n\
                        author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n\
                        [[model.lod]]\nfile = \"tree/lod0.gltf\"\n";
        let packed = pyreal_art_pack::packed::pack(
            manifest,
            &mut |p| files.get(p).cloned().ok_or_else(|| p.to_owned()),
            pyreal_art_pack::packed::PLAIN,
        )
        .expect("it packs");
        let file = Arc::new(
            pyreal_art_pack::packed::PackedFile::from_storage("test.dat", Box::new(packed.bytes))
                .expect("it opens"),
        );
        let pack = pyreal_art_pack::ArtPack::from_shared_packed(&file).expect("it opens");
        assert!(pack.images.is_packed(0));
        let prefetch = Prefetch::with_pack(&Arc::new(EnginePack::new(Arc::new(pack))));
        let name = "image:0:colour";
        prefetch.pack_pictures(0x0200_0258);
        assert!(prefetch.take_pack(name).is_some(), "read ahead");
        prefetch.note_pack(name, true);
        prefetch.pack_pictures(0x0200_0258);
        assert!(prefetch.take_pack(name).is_none(), "not again while loaded");
        prefetch.note_pack(name, false);
        prefetch.pack_pictures(0x0200_0258);
        assert!(prefetch.take_pack(name).is_some(), "again once freed");
    }

    /// The pack's skin and matter memos and the older world's End of Retail memos let go of a
    /// freed material or mesh, so a slot handed out again is never drawn as the old one.
    #[test]
    fn freed_slots_leave_every_memo_that_names_them() {
        let mut loader = AssetLoader::default();
        loader.made_of.insert((1, None, None, 0), Some((5, 0)));
        loader.made_of.insert((2, None, None, 0), Some((6, 0)));
        loader
            .later_materials
            .insert((1, 1, false, false), Some((5, 0)));
        loader
            .later_model_materials
            .insert((1, false, None), Some((5, 0)));
        loader.later_model_meshes.insert((1, 0), Some(MeshId(70)));
        loader.skin_draws.insert(
            0,
            vec![
                Some((6, PipelineKind::Opaque)),
                Some((5, PipelineKind::Opaque)),
            ],
        );
        loader
            .skin_draws
            .insert(1, vec![Some((6, PipelineKind::Opaque)), None]);
        for m in [70, 80] {
            loader.pack_skins.insert(m, Default::default());
        }
        for (base, made) in [(70, 81), (80, 70), (80, 82)] {
            let dress = Dress {
                matter: Some(made as usize),
                ..Dress::default()
            };
            loader
                .pack_dressed
                .insert((base, dress), Some(MeshId(made)));
        }
        let none = std::collections::HashSet::new();
        loader.forget(
            &std::iter::once(70).collect(),
            &std::iter::once(5).collect(),
            &none,
        );
        assert_eq!(
            loader.made_of.len(),
            1,
            "only the freed material's entry goes"
        );
        assert!(loader.later_materials.is_empty());
        assert!(loader.later_model_materials.is_empty());
        assert!(loader.later_model_meshes.is_empty());
        assert!(
            !loader.skin_draws.contains_key(&0),
            "a body drawing it is made again"
        );
        assert!(loader.skin_draws.contains_key(&1));
        assert_eq!(loader.pack_skins.keys().collect::<Vec<_>>(), [&80]);
        assert_eq!(
            loader.pack_dressed.values().collect::<Vec<_>>(),
            [&Some(MeshId(82))],
            "a dressed model goes with its own mesh and with the one it dresses"
        );
    }

    /// A server's object is drawn as the pack's local stand-in in that stand-in's landblocks
    /// alone, and as the files' own elsewhere or where its landblock isn't known.
    #[test]
    fn a_server_object_takes_its_local_stand_in_in_its_landblock() {
        let store = RetailDatStore::empty().expect("an empty store");
        let id = DataId(0x0200_19F0);
        let mut sign = crate::pack::tests::leaning_trunk(0.0, 0.5);
        sign.id = id;
        sign.blocks = vec![0x0007];
        let loader = AssetLoader::with_pack(EnginePack::new(Arc::new(pyreal_art_pack::ArtPack {
            models: vec![sign],
            ..pyreal_art_pack::ArtPack::default()
        })));
        let look = loader
            .object_look(&store, id, 3, Some(0x0007))
            .expect("a pack");
        let pack = loader.pack.as_ref().expect("a pack");
        assert!(
            pack.model_for_look(id, || None, look).is_some(),
            "the sign in 0x0007"
        );
        for block in [Some(0xA9B4), None] {
            let look = loader.object_look(&store, id, 3, block).expect("a pack");
            assert!(
                pack.model_for_look(id, || None, look).is_none(),
                "retail's sign"
            );
        }
    }
}
