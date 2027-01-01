//! The art pack in the engine: opened by `pyreal-art-pack`, the reader the
//! client's presentation uses, and turned into what the engine draws.
//!
//! - **Materials**: a pack material names the retail pictures it stands for; a surface drawn
//!   with one of them takes the material's maps ([`PackOverrides`]), each optional, and keeps
//!   the dat's for any it lacks. A material's surface map packs roughness, occlusion and height
//!   in red, green and blue ([`flags::PACKED_SURFACE`](crate::asset::material::flags)); its kind
//!   (for its metal) comes from its grit ([`material_kind`]), and its metal map says where it is
//!   a metal ([`flags::HAS_METAL`](crate::asset::material::flags)).
//! - **Models**: a pack model is drawn in place of the retail object of the same id, its levels of
//!   detail linked as a degrade chain at the pack's distances.
//! - **Ground**: a pack ground material's picture is laid for the terrain types it covers, at its
//!   own size in metres; its normal and surface, and a steep material's picture, go with it.
//! - **The rest** is the open pack's ([`EnginePack::pack`]): its lights ([`crate::lamps`]),
//!   moons ([`crate::heavens`]) and ground cover ([`crate::cover`]) are drawn.
//!
//! No pack draws from the dats alone, and every surface still looks as retail draws it.

use std::collections::HashMap;
use std::sync::Arc;

use pyreal_art_pack::images::{BlockFormat, Image};
pub use pyreal_art_pack::{ArtPack, MaterialPart, PackLod, PackMaterial, PackModel};
use pyreal_assets::art_pack::{DrawsOn, Fingerprint, Ground};
use pyreal_primitives::DataId;

use crate::asset::material::{flags, MaterialOverrides, PackMaps, SurfaceKind, TextureKey};
use crate::asset::mesh::{MeshData, Sides, SubMesh, Vertex};
use crate::asset::texture::{PixelLayout, TexturePixels};

/// The side of the normal and surface pictures a pack material without them is given: flat
/// defaults, which the engine treats as missing.
const FLAT_SIDE: u32 = 4;

/// Where [`EnginePack::dated_look`]'s, [`EnginePack::local_look`]'s and [`EnginePack::bare_look`]'s looks begin: a pack model by
/// its index, past any object's own looks.
pub const DATED_LOOK: usize = 1 << 24;

/// The pack at `path`, its models' arrays shared with the other clients that open it where a
/// folder is named for them ([`pyreal_art_pack::shared`]), and how that went.
fn opened_shared(
    path: &std::path::Path,
) -> Result<
    (
        ArtPack,
        Result<Option<pyreal_art_pack::shared::Sharing>, String>,
    ),
    String,
> {
    let mut pack = ArtPack::open_path(path)?;
    let sharing = pyreal_art_pack::shared::dir().map_or(Ok(None), |dir| pack.share_arrays(dir));
    Ok((pack, sharing))
}

/// An open art pack, indexed for the engine.
#[derive(Debug)]
pub struct EnginePack {
    pub pack: Arc<ArtPack>,
    // ORDER-OK: looked up by retail id, never iterated.
    models: HashMap<u32, usize>,
    /// Whether its models' arrays are shared with other clients as it opened: the file they are
    /// read from, none where no folder was named, or why they are kept by this client alone.
    pub sharing: Result<Option<pyreal_art_pack::shared::Sharing>, String>,
}

impl EnginePack {
    #[must_use]
    pub fn new(pack: Arc<ArtPack>) -> Self {
        let mut models = HashMap::new();
        for (i, m) in pack.models.iter().enumerate() {
            if m.dated.is_none() && m.blocks.is_empty() {
                models.entry(m.id.0).or_insert(i);
            }
        }
        Self {
            pack,
            models,
            sharing: Ok(None),
        }
    }

    /// The waterfalls it carries modelled ahead of time: the first to stand for a landblock
    /// draws there (the pack's own before its base's), and a file that is not one is left out.
    #[must_use]
    pub fn fall_models(&self) -> Vec<crate::falls::FallModel> {
        let mut models: Vec<crate::falls::FallModel> = Vec::new();
        for bytes in &self.pack.falls {
            let Some(m) = crate::falls::FallModel::decode(bytes) else {
                continue;
            };
            if !models
                .iter()
                .any(|o| o.blocks.iter().any(|b| m.blocks.contains(b)))
            {
                models.push(m);
            }
        }
        models
    }

    /// Opens the pack at `path` (a folder, or the file it was packed into).
    ///
    /// # Errors
    /// The pack will not open.
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        let (pack, sharing) = opened_shared(path)?;
        Ok(Self {
            sharing,
            ..Self::new(Arc::new(pack))
        })
    }

    /// Opens the pack at `path` drawn over `base`, or alone without one: as a pack other than
    /// the built-in one when `added` ([`ArtPack::over`], [`ArtPack::added_alone`]), else as the
    /// built-in one ([`ArtPack::over_as_built_in`]). Its models' arrays are shared with the other
    /// clients that open it ([`pyreal_art_pack::shared`]).
    ///
    /// # Errors
    /// The pack will not open.
    pub fn open_over(
        path: &std::path::Path,
        base: Option<&ArtPack>,
        added: bool,
    ) -> Result<Self, String> {
        let (pack, sharing) = opened_shared(path)?;
        Ok(Self {
            sharing,
            ..Self::new(Arc::new(match base {
                Some(base) if added => pack.over(base),
                Some(base) => pack.over_as_built_in(base),
                None if added => pack.added_alone(),
                None => pack,
            }))
        })
    }

    /// The pack's remade cell `cell`, where it is built from `environment`'s cell shape `shape`.
    #[must_use]
    pub fn remade_cell(
        &self,
        cell: DataId,
        environment: DataId,
        shape: u16,
    ) -> Option<&pyreal_assets::art_pack::ManifestCell> {
        self.pack
            .cells
            .iter()
            .find(|c| c.cell == cell && c.environment == environment && c.shape == shape)
    }

    /// The pack's first model for retail object `id`.
    #[must_use]
    pub fn model(&self, id: DataId) -> Option<&PackModel> {
        self.models.get(&id.0).map(|&i| &self.pack.models[i])
    }

    /// Whether the pack gives retail object `id` lights of its own.
    #[must_use]
    pub fn lights(&self, id: DataId) -> bool {
        self.pack.lights.iter().any(|l| l.object == id)
    }

    /// The seconds the brew of the pack's model for retail object `id` takes to turn once
    /// through the rainbow, where it has one that does ([`brew_colour`]).
    #[must_use]
    pub fn rainbow(&self, id: DataId) -> Option<f32> {
        self.model(id)?
            .lods
            .first()?
            .primitives
            .iter()
            .find_map(|p| p.material.brew.map(|b| b.rainbow).filter(|&r| r > 0.0))
    }

    /// The pack's model drawn in place of retail object `id`, whose fingerprint `record` gives
    /// when asked ([`ArtPack::model_for`]).
    #[must_use]
    pub fn model_for(
        &self,
        id: DataId,
        record: impl FnOnce() -> Option<Fingerprint>,
    ) -> Option<&PackModel> {
        if !self.models.contains_key(&id.0) {
            return None;
        }
        self.pack
            .model_for(id, record)
            .map(|i| &self.pack.models[i])
    }

    /// Which of the pack's looks for retail object `id` the object `pick` names is drawn as
    /// ([`ArtPack::look_of`]); 0 for an object with one look.
    #[must_use]
    pub fn look_of(&self, id: DataId, pick: u32) -> usize {
        match self.pack.looks(id) {
            0 | 1 => 0,
            n => ArtPack::look_of(pick, n),
        }
    }

    /// The look [`Self::model_for_look`] draws the dated stand-in for object `id`, whose
    /// fingerprint `record` gives when asked, placed `local` (block metres) in landblock `block`
    /// on `today` (year, month, day) with, if the pack has one ([`ArtPack::dated_for`]).
    #[must_use]
    pub fn dated_look(
        &self,
        id: DataId,
        record: impl FnOnce() -> Option<Fingerprint>,
        block: u16,
        local: [f32; 2],
        today: (i32, u8, u8),
    ) -> Option<usize> {
        self.pack
            .dated_for(id, record, block, local, today)
            .map(|i| DATED_LOOK + i)
    }

    /// The look [`Self::model_for_look`] draws static `id`, whose fingerprint `record` gives when
    /// asked, placed in landblock `block` with, if the pack has a local stand-in for it there
    /// ([`ArtPack::local_for`]).
    #[must_use]
    pub fn local_look(
        &self,
        id: DataId,
        record: impl FnOnce() -> Option<Fingerprint>,
        block: u16,
    ) -> Option<usize> {
        self.pack
            .local_for(id, record, block)
            .map(|i| DATED_LOOK + i)
    }

    /// The look [`Self::model_for_look`] draws object `id`, whose fingerprint `record` gives when
    /// asked, with where it stands on land without snow, if the pack has one
    /// ([`ArtPack::bare_for`]).
    #[must_use]
    pub fn bare_look(
        &self,
        id: DataId,
        record: impl FnOnce() -> Option<Fingerprint>,
    ) -> Option<usize> {
        self.pack.bare_for(id, record).map(|i| DATED_LOOK + i)
    }

    /// [`Self::model_for`]'s model, or look `look` of it ([`ArtPack::model_for_look`]); a look
    /// from [`Self::dated_look`], [`Self::local_look`] or [`Self::bare_look`] is its stand-in.
    #[must_use]
    pub fn model_for_look(
        &self,
        id: DataId,
        record: impl FnOnce() -> Option<Fingerprint>,
        look: usize,
    ) -> Option<&PackModel> {
        if let Some(i) = look.checked_sub(DATED_LOOK) {
            return self.pack.models.get(i).filter(|m| m.id == id);
        }
        if !self.models.contains_key(&id.0) {
            return None;
        }
        self.pack
            .model_for_look(id, record, look)
            .map(|i| &self.pack.models[i])
    }

    /// The pixels of the picture `key` names, or `None` when it names none of the pack's.
    #[must_use]
    pub fn pixels(&self, key: &str) -> Option<TexturePixels> {
        let (what, rest) = key.split_once(':')?;
        let (index, part) = rest.split_once(':').unwrap_or((rest, ""));
        let i: usize = index.parse().ok()?;
        let p = &self.pack;
        let material = match (what, part) {
            ("material", "albedo") => Some((MaterialPart::Albedo, true)),
            ("material", "normal") => Some((MaterialPart::Normal, false)),
            ("material", "surface") => Some((MaterialPart::Surface, false)),
            ("material", "metal") => Some((MaterialPart::Metal, false)),
            ("material", "clear") => Some((MaterialPart::Clear, false)),
            ("material", "glow") => Some((MaterialPart::Glow, false)),
            _ => None,
        };
        if let Some((part, srgb)) = material {
            return image_pixels(&p.material_picture(i, part)?, srgb);
        }
        if (what, part) == ("material", "metalglow") {
            return metal_glow_pixels(
                &p.material_picture(i, MaterialPart::Metal)?,
                &p.material_picture(i, MaterialPart::Glow)?,
            );
        }
        if what == "image" {
            let image = p.images.get(i)?;
            if part == "colour" && matted(&image) {
                return filled_pixels(&image);
            }
            return image_pixels(&image, part == "colour");
        }
        let (image, srgb) = match (what, part) {
            ("ground", "albedo") => (&p.grounds.get(i)?.albedo, true),
            ("ground", "normal") => (&p.grounds.get(i)?.normal, false),
            ("ground", "surface") => (&p.grounds.get(i)?.surface, false),
            ("ground", "detail") => (p.grounds.get(i)?.detail.as_ref()?, false),
            _ => return None,
        };
        image_pixels(image, srgb)
    }

    /// The pack's ground material for `ground` (flat or `steep`), by index: the first drawn on
    /// `record`, the fingerprint of the picture the world's region lays that ground with.
    #[must_use]
    pub fn ground_index(
        &self,
        ground: Ground,
        steep: bool,
        record: Option<&Fingerprint>,
    ) -> Option<usize> {
        self.pack.grounds.iter().position(|g| {
            g.steep == steep
                && g.grounds.contains(&ground)
                && DrawsOn::Matching.draws(g.fingerprint.as_ref(), record)
        })
    }
}

/// A pack picture as the engine uploads it; `srgb` reads colour as colour.
#[must_use]
pub fn image_pixels(image: &Image, srgb: bool) -> Option<TexturePixels> {
    let layout = match image.format {
        None => PixelLayout::Rgba8 { srgb },
        Some(BlockFormat::Bc4) => PixelLayout::Bc4,
        Some(BlockFormat::Bc5) => PixelLayout::Bc5,
        Some(BlockFormat::Bc7) => PixelLayout::Bc7 { srgb },
    };
    if image.levels.is_empty() || image.width == 0 || image.height == 0 {
        return None;
    }
    Some(TexturePixels {
        width: image.width,
        height: image.height,
        layout,
        levels: image.levels.iter().map(|l| l.as_ref().clone()).collect(),
    })
}

/// A metal map and a glow map as one RGBA8 picture of the metal map's size and levels: the metal
/// in red, the glow (nearest texel of its level of that number) in green.
#[must_use]
pub fn metal_glow_pixels(metal: &Image, glow: &Image) -> Option<TexturePixels> {
    let mut levels = Vec::with_capacity(metal.levels.len());
    for k in 0..metal.levels.len() {
        let (w, h, m) = decoded(metal, k)?;
        let (gw, gh, g) = decoded(glow, k.min(glow.levels.len().checked_sub(1)?))?;
        let mut out = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            let gy = (y * gh / h) as usize;
            for x in 0..w {
                let gx = (x * gw / w) as usize;
                let at = ((y * w + x) * 4) as usize;
                out[at] = m[at];
                out[at + 1] = g[(gy * gw as usize + gx) * 4];
                out[at + 3] = 255;
            }
        }
        levels.push(out);
    }
    (!levels.is_empty() && metal.width > 0 && metal.height > 0).then_some(TexturePixels {
        width: metal.width,
        height: metal.height,
        layout: PixelLayout::Rgba8 { srgb: false },
        levels,
    })
}

/// A level's texels as red, green, blue, alpha bytes.
pub(crate) fn decoded(image: &Image, k: usize) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h) = ((image.width >> k).max(1), (image.height >> k).max(1));
    let level = image.levels.get(k)?;
    let rgba = match image.format {
        Some(f) => pyreal_codecs::block_codec::decode(f, w, h, level),
        None => level.to_vec(),
    };
    (rgba.len() >= (w * h * 4) as usize).then_some((w, h, rgba))
}

/// Whether a cut-out colour picture's cut-away texels hold a colour of their own, unlike its
/// leaves' (a sheet of leaves on a pale ground): filtering mixes that colour into each edge as a
/// rim that shimmers as the plant sways. Read from its first level no wider than 256.
fn matted(image: &Image) -> bool {
    let Some(k) = image
        .levels
        .iter()
        .enumerate()
        .position(|(k, _)| (image.width >> k) <= 256 || k + 1 == image.levels.len())
    else {
        return false;
    };
    let Some((_, _, rgba)) = decoded(image, k) else {
        return false;
    };
    let texels = rgba.as_chunks::<4>().0;
    let cut = texels.iter().filter(|t| t[3] < 8).count();
    if cut * 50 < texels.len() || cut == texels.len() {
        return false;
    }
    let most = texels.iter().map(|t| t[3]).max().unwrap_or(0);
    let mean = |keep: &dyn Fn(u8) -> bool| {
        crate::asset::texture::mean_linear(
            texels
                .iter()
                .map(|t| [t[0], t[1], t[2], u8::from(keep(t[3])) * 255]),
            255,
        )
    };
    let (Some(ground), Some(leaves)) = (mean(&|a| a < 8), mean(&|a| a >= most / 2 + most / 4))
    else {
        return false;
    };
    ground
        .iter()
        .zip(&leaves)
        .any(|(g, l)| (g - l).abs() > 0.06)
}

/// A matted picture ([`matted`]) as RGBA8, each level's edge and cut-away texels coloured as its
/// nearest leaves (pushed down and pulled back up its own pyramid), its alpha kept.
fn filled_pixels(image: &Image) -> Option<TexturePixels> {
    let mut levels = Vec::with_capacity(image.levels.len());
    for k in 0..image.levels.len() {
        let (w, h, mut rgba) = decoded(image, k)?;
        rgba.truncate((w * h * 4) as usize);
        fill_matte(&mut rgba, w as usize, h as usize);
        levels.push(rgba);
    }
    Some(TexturePixels {
        width: image.width,
        height: image.height,
        layout: PixelLayout::Rgba8 { srgb: true },
        levels,
    })
}

/// Colours every texel of `rgba` (`w` by `h`) not well inside a leaf (alpha under three quarters
/// of the level's most) as the leaves about it: a push-pull fill, the known colours summed down a
/// pyramid by halves and each unknown texel taking the first level over it that knows any.
fn fill_matte(rgba: &mut [u8], w: usize, h: usize) {
    let most = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|t| t[3])
        .max()
        .unwrap_or(0);
    if most < 8 {
        return;
    }
    let inside = u16::from(most) * 3 / 4;
    let mut pyramid: Vec<(usize, usize, Vec<[f32; 4]>)> = Vec::new();
    let base: Vec<[f32; 4]> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|t| {
            if u16::from(t[3]) >= inside {
                [f32::from(t[0]), f32::from(t[1]), f32::from(t[2]), 1.0]
            } else {
                [0.0; 4]
            }
        })
        .collect();
    pyramid.push((w, h, base));
    while let Some((pw, ph, prev)) = pyramid.last().filter(|(pw, ph, _)| *pw > 1 || *ph > 1) {
        let (nw, nh) = (pw.div_ceil(2), ph.div_ceil(2));
        let mut next = vec![[0.0f32; 4]; nw * nh];
        for y in 0..*ph {
            for x in 0..*pw {
                let s = prev[y * pw + x];
                let d = &mut next[(y / 2) * nw + x / 2];
                for (a, b) in d.iter_mut().zip(s) {
                    *a += b;
                }
            }
        }
        pyramid.push((nw, nh, next));
    }
    // Each level's texels that know nothing take their parent's colour, from the top down.
    let mut above: Option<(usize, Vec<[f32; 3]>)> = None;
    for (lw, _, level) in pyramid.iter().rev() {
        let resolved: Vec<[f32; 3]> = level
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if c[3] > 0.0 {
                    [c[0] / c[3], c[1] / c[3], c[2] / c[3]]
                } else if let Some((uw, up)) = &above {
                    up[(i / lw / 2) * uw + (i % lw) / 2]
                } else {
                    [128.0; 3]
                }
            })
            .collect();
        above = Some((*lw, resolved));
    }
    let Some((_, colours)) = above else { return };
    for (t, c) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(colours) {
        if u16::from(t[3]) < inside {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            for (b, v) in t.iter_mut().zip(c) {
                *b = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// A colour picture's mean in linear light, of its texels whose alpha is at least `cut`, read from
/// its first level no wider than 256.
#[must_use]
pub fn image_mean(image: &Image, cut: u8) -> Option<[f32; 3]> {
    let k = image
        .levels
        .iter()
        .enumerate()
        .position(|(k, _)| (image.width >> k) <= 256 || k + 1 == image.levels.len())?;
    let (w, h) = ((image.width >> k).max(1), (image.height >> k).max(1));
    let level = image.levels.get(k)?;
    let rgba = match image.format {
        Some(f) => pyreal_codecs::block_codec::decode(f, w, h, level),
        None => level.to_vec(),
    };
    crate::asset::texture::mean_linear(rgba.as_chunks::<4>().0.iter().copied(), cut)
}

/// Whether a material's map is a real one rather than the flat default it was given.
fn real(image: &Image) -> bool {
    image.width > FLAT_SIDE || image.height > FLAT_SIDE
}

/// What a pack material for a retail picture is made of, for the metal its surface map does not
/// hold: by its sheen (cloth), else by the grit laid over it (`grit/metal.png` and so on).
#[must_use]
pub fn material_kind(pack: &ArtPack, material: usize) -> Option<SurfaceKind> {
    let m = pack.materials.get(material)?;
    if m.sheen > 0.0 {
        return Some(SurfaceKind::Cloth);
    }
    let grit = pack.grit_names.get(m.grit?)?;
    let name = grit.rsplit('/').next().unwrap_or(grit);
    match name.split('.').next().unwrap_or(name) {
        "metal" => Some(SurfaceKind::Metal),
        "rock" | "stone" | "clay" | "plaster" => Some(SurfaceKind::Stone),
        "fibre" => Some(SurfaceKind::Wood),
        "lava" | "magma" => Some(SurfaceKind::Molten),
        _ => None,
    }
}

/// The maps of `pack`'s material `i` for a retail picture, each only where the material has it.
#[must_use]
pub fn maps_of(pack: &ArtPack, i: usize) -> PackMaps {
    let Some(m) = pack.materials.get(i) else {
        return PackMaps::default();
    };
    let key = |part: &str| Some(TextureKey::Pack(format!("material:{i}:{part}")));
    let surface = real(&m.surface).then(|| key("surface")).flatten();
    PackMaps {
        base: m.albedo.as_ref().and_then(|_| key("albedo")),
        painted_for_palettes: m.albedo.is_some()
            && !(m.palettes.is_empty() && m.laid_palettes.is_empty()),
        normal: real(&m.normal).then(|| key("normal")).flatten(),
        height: surface.clone(),
        roughness_metal: surface.clone(),
        occlusion: surface.clone(),
        // A metal map with a glow map is one picture, metal in red and glow in green.
        metal: m.metal.as_ref().and_then(|_| {
            key(if m.glow.is_some() {
                "metalglow"
            } else {
                "metal"
            })
        }),
        clear: m.clear.as_ref().and_then(|_| key("clear")),
        glow: m.glow.as_ref().and_then(|_| {
            key(if m.metal.is_some() {
                "metalglow"
            } else {
                "glow"
            })
        }),
        kind: material_kind(pack, i),
        packed_surface: surface.is_some(),
        ice: m.ice,
        #[cfg(feature = "natural-edges")]
        rounds: m.rounds,
        void: m.void,
        matter: m.matter,
        projected: None,
    }
}

/// The art pack's maps for retail surfaces: a surface whose picture a pack material stands for
/// takes that material's base colour, normal and surface maps, each only where the pack has it.
#[derive(Debug, Clone)]
pub struct PackOverrides(pub Arc<ArtPack>);

impl MaterialOverrides for PackOverrides {
    fn maps(&self, surface: DataId, texture: Option<DataId>) -> PackMaps {
        self.maps_for(surface, texture, &[], false, &|_| None)
    }

    fn maps_for(
        &self,
        _surface: DataId,
        texture: Option<DataId>,
        palettes: &[DataId],
        laid: bool,
        record: &dyn Fn(DataId) -> Option<Fingerprint>,
    ) -> PackMaps {
        texture
            .and_then(|t| self.0.material_for(t, palettes, laid, || record(t)))
            .map_or_else(PackMaps::default, |i| maps_of(&self.0, i))
    }

    fn solid_maps(&self, surface: DataId, colour: u32) -> PackMaps {
        let Some((i, size)) = self.0.solid_for(surface, colour) else {
            return PackMaps::default();
        };
        let m = &self.0.materials[i];
        let key = |part: &str| Some(TextureKey::Pack(format!("material:{i}:{part}")));
        let surface = real(&m.surface).then(|| key("surface")).flatten();
        PackMaps {
            base: m.albedo.as_ref().and_then(|_| key("albedo")),
            painted_for_palettes: false,
            normal: real(&m.normal).then(|| key("normal")).flatten(),
            // Laid along the world's axes, it has no depth to map.
            height: None,
            roughness_metal: surface.clone(),
            occlusion: surface.clone(),
            metal: None,
            clear: None,
            glow: None,
            kind: material_kind(&self.0, i),
            packed_surface: surface.is_some(),
            ice: false,
            #[cfg(feature = "natural-edges")]
            rounds: false,
            matter: m.matter,
            projected: Some(size),
            void: None,
        }
    }
}

/// The trunk each tree of `pack` drawn on any world stands on, by retail object id, for collision
/// with what is drawn ([`pyreal_world_data::env_cells::set_drawn_trunks`]): in each of
/// [`pyreal_world_data::env_cells::TRUNK_BANDS`], the middle and median radius of the trunk
/// nearest its middle where a plane through the middle of the band cuts its nearest level's solid
/// parts, so a leaning or tapering trunk is followed and a grove's other trees are left out. A band
/// the plane finds nothing in takes the band under it; a model with nothing solid and thicker than
/// a stalk in its lowest band (a bush, a tuft of grass), or one the pack does not mark as growth
/// (`trunk = true`), has none and keeps retail's collision.
/// Measured once, when the pack is put in use; four short cylinders a tree, so collision stays cheap.
#[must_use]
pub fn drawn_trunks(
    pack: &ArtPack,
) -> std::collections::BTreeMap<u32, pyreal_world_data::env_cells::DrawnTrunk> {
    use pyreal_world_data::env_cells::{DrawnTrunk, TRUNK_BANDS};
    let mut out = std::collections::BTreeMap::new();
    for model in &pack.models {
        if model.draws_on != DrawsOn::Any || !model.trunk {
            continue;
        }
        let Some(lod) = model
            .lods
            .iter()
            .find(|l| l.views.is_none() && !l.shadows_only)
        else {
            continue;
        };
        let solid = solid_primitives(lod);
        let mut bands = [(0.0, 0.0, 0.0); 4];
        for (k, &(b0, b1)) in TRUNK_BANDS.iter().enumerate() {
            match trunk_ring(&solid, (b0 + b1) / 2.0) {
                Some(r) => bands[k] = r,
                None if k > 0 => bands[k] = bands[k - 1],
                None => {}
            }
        }
        if bands[0].2 > 0.0 {
            out.insert(model.id.0, DrawnTrunk { bands });
        }
    }
    out
}

/// The solid pieces each model of `pack` drawn on any world is made of, one a primitive of its
/// nearest level, by retail object id, for the camera's caps
/// ([`pyreal_world_data::camera_caps::set_drawn_pieces`]); none for a model that has no cap, nor
/// for one that stands for no retail object (a remade cell, a kind of ground cover).
#[must_use]
pub fn drawn_pieces(
    pack: &ArtPack,
) -> std::collections::BTreeMap<u32, pyreal_world_data::camera_caps::Pieces> {
    use pyreal_world_data::camera_caps::may_have_cap;
    let mut out = std::collections::BTreeMap::new();
    for model in &pack.models {
        if model.draws_on == DrawsOn::Nothing
            || model.id.0 >= pyreal_assets::art_pack::GROUND_COVER_IDS
        {
            continue;
        }
        let Some(lod) = model
            .lods
            .iter()
            .find(|l| l.views.is_none() && !l.shadows_only)
        else {
            continue;
        };
        let pieces = pieces(&solid_primitives(lod));
        let pieces = if may_have_cap(&pieces) {
            pieces
        } else {
            Vec::new()
        };
        out.insert(model.id.0, pieces);
    }
    out
}

/// A level's primitives drawn whole: not cut out, not see-through.
fn solid_primitives(lod: &PackLod) -> Vec<&pyreal_art_pack::PackPrimitive> {
    lod.primitives
        .iter()
        .filter(|p| p.material.alpha_cutoff.is_none() && p.material.base_color[3] >= 1.0)
        .collect()
}

/// The triangles of `solid`, one piece a primitive.
fn pieces(solid: &[&pyreal_art_pack::PackPrimitive]) -> pyreal_world_data::camera_caps::Pieces {
    use pyreal_art_pack::VERTEX_FLOATS;
    solid
        .iter()
        .map(|p| {
            let v = p.vertices.as_chunks::<VERTEX_FLOATS>().0;
            let at = |i: u32| {
                v.get(i as usize)
                    .map(|a| pyreal_primitives::Vec3::new(a[0], a[1], a[2]))
            };
            p.indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|t| Some([at(t[0])?, at(t[1])?, at(t[2])?]))
                .collect()
        })
        .collect()
}

/// A cut loop thinner than this is a blade or a stalk, not a trunk.
const TRUNK_LEAST: f32 = 0.1;
/// Loops this close at their edges are one trunk (a banyan's pillars); farther, another tree's.
const TRUNK_GAP: f32 = 0.5;

/// Where a plane at height `h` cuts `solid`'s triangles: the middle and median radius of the trunk
/// nearest the model's middle (the cut's loops within [`TRUNK_GAP`] of that one, leaving out ones
/// thinner than [`TRUNK_LEAST`]), or `None` where nothing that thick is cut.
fn trunk_ring(solid: &[&pyreal_art_pack::PackPrimitive], h: f32) -> Option<(f32, f32, f32)> {
    use pyreal_art_pack::VERTEX_FLOATS;
    use pyreal_primitives::num::{math::hypotf, to_i32};
    let mut segs: Vec<[(f32, f32); 2]> = Vec::new();
    for p in solid {
        let v = p.vertices.as_chunks::<VERTEX_FLOATS>().0;
        for t in p.indices.as_chunks::<3>().0 {
            let mut ends = [(0.0, 0.0); 2];
            let mut n = 0;
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (Some(a), Some(b)) = (v.get(a as usize), v.get(b as usize)) else {
                    continue;
                };
                if (a[2] - h) * (b[2] - h) >= 0.0 || n == 2 {
                    continue;
                }
                // The same edge cut from either triangle gives the same point.
                let (a, b) = if (b[0], b[1], b[2]) < (a[0], a[1], a[2]) {
                    (b, a)
                } else {
                    (a, b)
                };
                let f = (h - a[2]) / (b[2] - a[2]);
                ends[n] = (a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f);
                n += 1;
            }
            if n == 2 {
                segs.push(ends);
            }
        }
    }
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    // Pieces meeting within a millimetre are one loop.
    let mut up: Vec<usize> = (0..segs.len()).collect();
    let mut at = HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        for &(x, y) in s {
            let k = (to_i32((x * 1000.0).round()), to_i32((y * 1000.0).round()));
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(&j) = at.get(&(k.0.saturating_add(dx), k.1.saturating_add(dy))) {
                        let (ri, rj) = (root(&mut up, i), root(&mut up, j));
                        up[ri] = rj;
                    }
                }
            }
            at.insert(k, i);
        }
    }
    let mut loops: std::collections::BTreeMap<usize, Vec<(f32, f32)>> =
        std::collections::BTreeMap::new();
    for (i, s) in segs.iter().enumerate() {
        loops
            .entry(root(&mut up, i))
            .or_default()
            .extend_from_slice(s);
    }
    let ring = |cut: &[(f32, f32)]| {
        #[allow(clippy::cast_precision_loss)]
        let n = cut.len() as f32;
        let x = cut.iter().map(|c| c.0).sum::<f32>() / n;
        let y = cut.iter().map(|c| c.1).sum::<f32>() / n;
        let mut d: Vec<f32> = cut.iter().map(|c| hypotf(c.0 - x, c.1 - y)).collect();
        d.sort_by(f32::total_cmp);
        (x, y, d[d.len() / 2])
    };
    let loops: Vec<_> = loops
        .into_values()
        .filter(|c| c.len() >= 6)
        .map(|c| (ring(&c), c))
        .filter(|(r, _)| r.2 >= TRUNK_LEAST)
        .collect();
    let near = (0..loops.len()).min_by(|&i, &j| {
        let d = |k: usize| hypotf(loops[k].0 .0, loops[k].0 .1);
        d(i).total_cmp(&d(j))
    })?;
    let mut group: Vec<usize> = (0..loops.len()).collect();
    for i in 0..loops.len() {
        for j in 0..i {
            let ((xi, yi, ri), (xj, yj, rj)) = (loops[i].0, loops[j].0);
            if hypotf(xi - xj, yi - yj) <= ri + rj + TRUNK_GAP {
                let (gi, gj) = (root(&mut group, i), root(&mut group, j));
                group[gi] = gj;
            }
        }
    }
    let trunk = root(&mut group, near);
    let cut: Vec<(f32, f32)> = (0..loops.len())
        .filter(|&i| root(&mut group, i) == trunk)
        .flat_map(|i| loops[i].1.iter().copied())
        .collect();
    Some(ring(&cut))
}

/// One level of a pack model as an engine mesh: its primitives' triangles, one sub-mesh each in
/// order, with positions, normals and texture coordinates (tangents and colours are not drawn).
#[must_use]
pub fn lod_mesh(lod: &PackLod) -> MeshData {
    use pyreal_art_pack::VERTEX_FLOATS;
    let mut mesh = MeshData::default();
    for (k, p) in lod.primitives.iter().enumerate() {
        let base = u32::try_from(mesh.vertices.len()).unwrap_or(0);
        for v in p.vertices.as_chunks::<VERTEX_FLOATS>().0 {
            // An overlay's share of its surface, from the vertex colour's alpha.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let cover = if p.material.coverage {
                COVERAGE | (((v[15].clamp(0.0, 1.0) * 255.0).round() as u32) << 8)
            } else {
                0
            };
            mesh.vertices.push(Vertex {
                position: [v[0], v[1], v[2]],
                normal: [v[3], v[4], v[5]],
                uv: [v[10], v[11]],
                extra: [0, cover],
            });
        }
        let first = u32::try_from(mesh.indices.len()).unwrap_or(0);
        mesh.indices.extend(p.indices.iter().map(|i| i + base));
        mesh.submeshes.push(SubMesh {
            surface_index: u16::try_from(k).unwrap_or(u16::MAX),
            surface: None,
            sides: if p.material.double_sided {
                Sides::Both
            } else {
                Sides::One
            },
            first_index: first,
            index_count: u32::try_from(p.indices.len()).unwrap_or(0),
        });
    }
    mesh.fit_bounds();
    mesh
}

/// The bit of a vertex's second word that marks an overlay's vertex, its share of the surface
/// (0 to 255) in the byte above (`vs_main` in `gbuffer.wgsl`).
pub const COVERAGE: u32 = 1 << 18;

/// What a pack model's material asks of the engine's material record: the flags and the keys of
/// its pictures (colour, normal, metal-roughness, occlusion, height, where it glows). `foliage`
/// marks a cut-out material of growth.
#[must_use]
pub fn model_material(m: &PackMaterial, foliage: bool) -> (u32, [Option<TextureKey>; 6]) {
    let image = |i: Option<u32>, colour: bool| {
        i.map(|i| {
            TextureKey::Pack(format!(
                "image:{i}:{}",
                if colour { "colour" } else { "data" }
            ))
        })
    };
    let mut f = 0;
    let keys = [
        image(m.base_color_image, true),
        image(m.normal_image, false),
        image(m.metal_rough_image, false),
        image(m.occlusion_image, false),
        image(m.height_image, false),
        image(m.emissive_image.filter(|_| m.emissive > 0.0), false),
    ];
    for (k, bit) in keys.iter().zip([
        flags::HAS_BASE,
        flags::HAS_NORMAL,
        flags::HAS_ROUGH_METAL,
        flags::HAS_OCCLUSION,
        flags::HAS_HEIGHT,
    ]) {
        if k.is_some() {
            f |= bit;
        }
    }
    // An overlay is cut where it does not cover, so it is drawn as a cut-out is, and no ray meets it.
    if m.alpha_cutoff.is_some() || m.coverage {
        f |= flags::CUTOUT;
        if foliage {
            f |= flags::FOLIAGE;
        }
    }
    if m.double_sided {
        f |= flags::TWO_SIDED;
    }
    (f, keys)
}

/// The pictures of a room seen through a pane: its tiles' and their normals'.
#[must_use]
pub fn vista_pictures(v: &pyreal_art_pack::PackVista) -> [Option<TextureKey>; 2] {
    [(v.picture, "colour"), (v.normal, "data")]
        .map(|(i, holds)| i.map(|i| TextureKey::Pack(format!("image:{i}:{holds}"))))
}

/// A brew's own green, which its rainbow turns from.
const BREW_GREEN: glam::Vec3 = glam::Vec3::new(0.15, 0.85, 0.25);

/// The colour a brew `period` seconds a turn shows at the renderer's `clock`, as its shader turns
/// its picture ([`hue_turn`] on the same ten-minute wrap), brightest part 1.
#[must_use]
pub fn brew_colour(clock: f64, period: f32) -> glam::Vec3 {
    #[allow(clippy::cast_possible_truncation)] // seconds within ten minutes
    let t = (clock % 600.0) as f32;
    let c = hue_turn(BREW_GREEN, std::f32::consts::TAU * t / period.max(1.0));
    c / c.max_element().max(1e-4)
}

/// `c` turned `a` radians round the hues, its brightness kept: the brew shader's turn in YIQ.
#[must_use]
pub fn hue_turn(c: glam::Vec3, a: f32) -> glam::Vec3 {
    let y = c.dot(glam::Vec3::new(0.299, 0.587, 0.114));
    let i = c.dot(glam::Vec3::new(0.596, -0.274, -0.322));
    let q = c.dot(glam::Vec3::new(0.211, -0.523, 0.312));
    let (sn, cs) = (
        pyreal_primitives::num::math::sinf(a),
        pyreal_primitives::num::math::cosf(a),
    );
    let (i, q) = (i * cs - q * sn, i * sn + q * cs);
    glam::Vec3::new(
        y + 0.956 * i + 0.621 * q,
        y - 0.272 * i - 0.647 * q,
        y - 1.106 * i + 1.703 * q,
    )
    .max(glam::Vec3::ZERO)
}

/// Smoke of colour `own` in the colour `c` of the brew under it: its hue, a little lighter than
/// its own grey.
#[must_use]
pub fn smoke_of(c: glam::Vec3, own: glam::Vec3) -> glam::Vec3 {
    let light = own.dot(glam::Vec3::new(0.299, 0.587, 0.114));
    (c * (0.3 + light)).min(glam::Vec3::ONE)
}

/// A flame in the colour `c` of the brew under it, its heart paler.
#[must_use]
pub fn flame_of(c: glam::Vec3) -> glam::Vec3 {
    c.lerp(glam::Vec3::ONE, 0.25)
}

#[cfg(test)]
pub(crate) mod tests {
    /// A brew's colour starts at its own green, turns through the rainbow and comes round again
    /// after its period, as the shader's turn on the same clock does.
    #[test]
    fn a_brew_turns_once_round_the_rainbow_each_period() {
        let start = super::brew_colour(0.0, 30.0);
        assert!(
            start.y > 0.9 && start.x < 0.5 && start.z < 0.5,
            "green: {start}"
        );
        let again = super::brew_colour(30.0, 30.0);
        assert!((again - start).length() < 1e-3, "round again: {again}");
        let wrapped = super::brew_colour(600.0 + 7.0, 30.0);
        assert!((wrapped - super::brew_colour(7.0, 30.0)).length() < 1e-3);
        let half = super::brew_colour(15.0, 30.0);
        assert!(half.y < 0.6, "far from green half way round: {half}");
        let hues: Vec<_> = (0..6)
            .map(|k| super::brew_colour(f64::from(k) * 5.0, 30.0))
            .collect();
        for c in &hues {
            assert!(
                (c.max_element() - 1.0).abs() < 1e-4,
                "brightest part one: {c}"
            );
        }
        assert!(hues.iter().any(|c| c.x > 0.9) && hues.iter().any(|c| c.z > 0.9));
    }

    /// Smoke and a flame over a brew take its colour, the smoke a little lighter than its own
    /// grey and the flame's heart paler.
    #[test]
    fn smoke_and_flame_take_the_brews_colour() {
        let c = glam::Vec3::new(1.0, 0.0, 0.5);
        let smoke = super::smoke_of(c, glam::Vec3::splat(0.2));
        assert!(smoke.x > smoke.z && smoke.y.abs() < 1e-6);
        let flame = super::flame_of(c);
        assert!(flame.y > 0.2 && flame.x <= 1.0);
    }

    use super::*;
    use pyreal_art_pack::{PackLod, PackMaterial, PackPrimitive, VERTEX_FLOATS};

    /// A twelve-sided trunk 3 m tall leaning `lean` metres east a metre, `r` round, as one level.
    /// A dated look draws its stand-in, which is never one of its id's own looks, and the
    /// stand-in's own model stays the first look of the id.
    #[test]
    fn a_dated_look_draws_its_stand_in() {
        let mut spruce = leaning_trunk(0.0, 0.5);
        spruce.id = DataId(0x0200_12FB);
        let mut tree = spruce.clone();
        tree.wind = 0.3;
        tree.dated = Some(pyreal_assets::art_pack::Dated {
            block: 0x72D2,
            at: [76.32, 188.14],
            within: 2.0,
            from: pyreal_assets::art_pack::Day::Weekday {
                month: 11,
                weekday: 3,
                nth: 4,
                after: 1,
            },
            until: pyreal_assets::art_pack::Day::Date(12, 30),
        });
        let pack = EnginePack::new(Arc::new(ArtPack {
            models: vec![tree, spruce],
            ..ArtPack::default()
        }));
        let id = DataId(0x0200_12FB);
        let first = pack.model_for_look(id, || None, 0).expect("the spruce");
        assert_eq!(first.wind, 0.0, "the stand-in is not the id's first model");
        assert_eq!(pack.look_of(id, 7), 0);
        // 2026's Thanksgiving is the 26th.
        assert_eq!(
            pack.dated_look(id, || None, 0x72D2, [76.0, 188.5], (2026, 11, 26)),
            None
        );
        let look = pack
            .dated_look(id, || None, 0x72D2, [76.0, 188.5], (2026, 11, 27))
            .expect("the day after");
        let drawn = pack
            .model_for_look(id, || None, look)
            .expect("the stand-in");
        assert_eq!(drawn.wind, 0.3);
        assert!(drawn.dated.is_some());
    }

    /// A local look draws its stand-in in its landblocks alone; with no other model of its id,
    /// the object elsewhere is the files' own.
    #[test]
    fn a_local_look_draws_its_stand_in_in_its_landblocks() {
        let mut bookcase = leaning_trunk(0.0, 0.5);
        bookcase.id = DataId(0x0200_0183);
        bookcase.blocks = vec![0x0007];
        let pack = EnginePack::new(Arc::new(ArtPack {
            models: vec![bookcase],
            ..ArtPack::default()
        }));
        let id = DataId(0x0200_0183);
        assert!(pack.model_for_look(id, || None, 0).is_none());
        assert_eq!(pack.local_look(id, || None, 0xA9B4), None);
        let look = pack.local_look(id, || None, 0x0007).expect("a local look");
        assert_eq!(
            pack.model_for_look(id, || None, look)
                .map(|m| m.blocks.clone()),
            Some(vec![0x0007])
        );
    }

    #[test]
    fn a_bare_look_draws_its_snowless_model() {
        let mut pine = leaning_trunk(0.0, 0.5);
        pine.id = DataId(0x0200_0BC9);
        let mut bare = pine.clone();
        bare.wind = 0.3;
        bare.bare = true;
        let pack = EnginePack::new(Arc::new(ArtPack {
            models: vec![bare, pine],
            ..ArtPack::default()
        }));
        let id = DataId(0x0200_0BC9);
        assert_eq!(
            pack.model_for_look(id, || None, 0).expect("the pine").wind,
            0.0
        );
        let look = pack.bare_look(id, || None).expect("a bare look");
        assert_eq!(
            pack.model_for_look(id, || None, look).expect("bare").wind,
            0.3
        );
        assert_eq!(pack.bare_look(DataId(1), || None), None);
    }

    /// A static of several looks takes one by its block and place in it, and an object of one
    /// look is left to the placing.
    #[test]
    fn a_static_s_look_goes_by_its_block_and_place() {
        let mut rock = leaning_trunk(0.0, 0.5);
        rock.id = DataId(0x0200_0100);
        let mut other = rock.clone();
        other.alike = true;
        let loader = crate::world::AssetLoader::with_pack(EnginePack::new(Arc::new(ArtPack {
            models: vec![rock, other],
            ..ArtPack::default()
        })));
        let id = DataId(0x0200_0100);
        let looks: Vec<usize> = (0..16)
            .map(|k| {
                #[allow(clippy::cast_precision_loss)]
                let at = glam::Vec3::new(10.0 + k as f32 * 7.3, 50.0, 2.0);
                loader.standing_look(id, (0x7D, 0x64), at).expect("a look")
            })
            .collect();
        assert!(looks.contains(&0) && looks.contains(&1), "{looks:?}");
        let at = glam::Vec3::new(10.0, 50.0, 2.0);
        assert_eq!(
            loader.standing_look(id, (0x7D, 0x64), at),
            loader.standing_look(id, (0x7D, 0x64), at)
        );
        assert_eq!(loader.standing_look(DataId(1), (0x7D, 0x64), at), None);
    }

    pub(crate) fn leaning_trunk(lean: f32, r: f32) -> PackModel {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let sides = 12u32;
        for ring in 0..=6u32 {
            #[allow(clippy::cast_precision_loss)]
            let z = ring as f32 * 0.5;
            for s in 0..sides {
                #[allow(clippy::cast_precision_loss)]
                let a = s as f32 / sides as f32 * std::f32::consts::TAU;
                let mut v = [0.0; VERTEX_FLOATS];
                v[0] = lean * z + r * pyreal_primitives::num::math::cosf(a);
                v[1] = r * pyreal_primitives::num::math::sinf(a);
                v[2] = z;
                vertices.extend_from_slice(&v);
            }
        }
        for ring in 0..6u32 {
            for s in 0..sides {
                let (a, b) = (ring * sides + s, ring * sides + (s + 1) % sides);
                indices.extend_from_slice(&[a, b, a + sides, b, b + sides, a + sides]);
            }
        }
        PackModel {
            id: DataId(0x0200_071F),
            foliage: true,
            wind: 0.0,
            trunk: true,
            far: true,
            lods: vec![PackLod {
                distance: f32::INFINITY,
                primitives: vec![PackPrimitive {
                    vertices: vertices.into(),
                    indices: indices.into(),
                    material: PackMaterial {
                        base_color: [1.0; 4],
                        base_color_image: None,
                        normal_image: None,
                        normal_scale: 1.0,
                        metal_rough_image: None,
                        metallic: 0.0,
                        roughness: 1.0,
                        occlusion_image: None,
                        occlusion_strength: 1.0,
                        alpha_cutoff: None,
                        double_sided: false,
                        emissive: 0.0,
                        emissive_image: None,
                        brew: None,
                        blink: None,
                        scroll: None,
                        pool: false,
                        retail: None,
                        height_image: None,
                        coverage: false,
                        mirror: None,
                        vista: None,
                    },
                    piece: None,
                }],
                views: None,
                shadows_only: false,
            }],
            bounds: ([0.0, 0.0, 1.5], 3.0),
            fingerprint: None,
            draws_on: DrawsOn::Any,
            alike: false,
            least_scale: 0.0,
            dated: None,
            bare: false,
            blocks: Vec::new(),
            lights: Vec::new(),
            fountain: None,
            waking: None,
            credit: pyreal_assets::art_pack::Credit::default(),
        }
    }

    /// A model the pack does not mark as growth (a portal platform) gets no trunk, beside a tree.
    #[test]
    fn a_model_not_marked_as_growth_gets_no_drawn_trunk() {
        let tree = leaning_trunk(0.0, 0.5);
        let mut platform = leaning_trunk(0.0, 0.5);
        platform.id = DataId(0x0200_19E3);
        platform.trunk = false;
        let trunks = drawn_trunks(&ArtPack {
            models: vec![tree.clone(), platform],
            ..ArtPack::default()
        });
        assert!(trunks.contains_key(&tree.id.0));
        assert!(!trunks.contains_key(&0x0200_19E3));
    }

    /// A remade cell's model is never asked for caps, so its pieces are not made.
    #[test]
    fn a_remade_cell_gets_no_drawn_pieces() {
        let tree = leaning_trunk(0.0, 0.5);
        let mut cell = leaning_trunk(0.0, 0.5);
        cell.id = DataId(pyreal_assets::art_pack::CELL_MODEL_IDS);
        let pieces = drawn_pieces(&ArtPack {
            models: vec![tree.clone(), cell],
            ..ArtPack::default()
        });
        assert!(pieces.contains_key(&tree.id.0));
        assert!(!pieces.contains_key(&pyreal_assets::art_pack::CELL_MODEL_IDS));
    }

    #[test]
    fn a_leaning_trunk_is_measured_in_bands_that_follow_it() {
        let solid: Vec<&PackPrimitive> = Vec::new();
        assert!(trunk_ring(&solid, 0.9).is_none());
        let model = leaning_trunk(0.4, 0.5);
        let prims: Vec<&PackPrimitive> = model.lods[0].primitives.iter().collect();
        let low = trunk_ring(&prims, 0.3).expect("a ring at the foot");
        let high = trunk_ring(&prims, 2.1).expect("a ring higher up");
        assert!(
            (low.0 - 0.12).abs() < 0.05 && (high.0 - 0.84).abs() < 0.05,
            "{low:?} {high:?}"
        );
        assert!(
            (low.2 - 0.5).abs() < 0.05 && (high.2 - 0.5).abs() < 0.05,
            "{low:?} {high:?}"
        );
    }

    /// `leaning_trunk`'s mesh, upright with radius `r`, standing at (`x`, `y`).
    fn trunk_at(x: f32, y: f32, r: f32) -> PackPrimitive {
        let mut p = leaning_trunk(0.0, r).lods[0].primitives[0].clone();
        let mut v = p.vertices.to_vec();
        for v in v.as_chunks_mut::<VERTEX_FLOATS>().0 {
            v[0] += x;
            v[1] += y;
        }
        p.vertices = v.into();
        p
    }

    /// A grove's trunk is its middle tree's alone, not one round all three.
    #[test]
    fn a_grove_is_measured_by_its_middle_tree() {
        let grove = [
            trunk_at(0.0, 0.0, 0.7),
            trunk_at(-3.0, 9.0, 0.6),
            trunk_at(2.0, -9.0, 0.6),
        ];
        let prims: Vec<&PackPrimitive> = grove.iter().collect();
        let (x, y, r) = trunk_ring(&prims, 0.3).expect("the middle tree");
        assert!(
            x.abs() < 0.05 && y.abs() < 0.05 && (r - 0.7).abs() < 0.05,
            "{x} {y} {r}"
        );
    }

    /// Pillars close together are one trunk; a stalk, a blade or a root tip far off are none.
    #[test]
    fn close_pillars_are_one_trunk_and_stalks_are_none() {
        let stalk = [trunk_at(0.0, 0.0, 0.05)];
        assert!(trunk_ring(&stalk.iter().collect::<Vec<_>>(), 0.3).is_none());
        let banyan = [
            trunk_at(-0.4, 0.0, 0.3),
            trunk_at(0.4, 0.0, 0.3),
            trunk_at(4.0, 0.0, 0.04),
        ];
        let (x, y, r) = trunk_ring(&banyan.iter().collect::<Vec<_>>(), 0.3).expect("the pillars");
        assert!(
            x.abs() < 0.05 && y.abs() < 0.05 && r > 0.4 && r < 0.8,
            "{x} {y} {r}"
        );
    }

    /// A metal map and a glow map make one picture: the metal in red, the glow in green, at the
    /// metal map's size whatever the glow map's.
    #[test]
    fn a_metal_map_and_a_glow_map_are_one_picture_metal_red_glow_green() {
        use std::sync::Arc;
        let image = |side: u32, texel: &dyn Fn(u32, u32) -> u8| super::Image {
            width: side,
            height: side,
            srgb: false,
            levels: vec![Arc::new(
                (0..side * side)
                    .flat_map(|i| {
                        let v = texel(i % side, i / side);
                        [v, v, v, 255]
                    })
                    .collect(),
            )],
            format: None,
        };
        let metal = image(4, &|x, _| if x < 2 { 255 } else { 0 });
        let glow = image(2, &|_, y| if y == 1 { 200 } else { 0 });
        let p = super::metal_glow_pixels(&metal, &glow).expect("made");
        assert_eq!((p.width, p.height, p.levels.len()), (4, 4, 1));
        let at = |x: usize, y: usize| &p.levels[0][(y * 4 + x) * 4..][..4];
        assert_eq!(at(0, 0), [255, 0, 0, 255]);
        assert_eq!(at(3, 0), [0, 0, 0, 255]);
        assert_eq!(at(1, 3), [255, 200, 0, 255]);
        assert_eq!(at(2, 2), [0, 200, 0, 255]);
    }
}
