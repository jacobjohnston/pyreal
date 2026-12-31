//! A skin's art: its own pieces and fonts, as the host hands them over ([`crate::pieces`]), the
//! pictures made at run time, and the game's own icons through the source an interface puts
//! behind it ([`ArtSource`]).
//!
//! Every picture the kit draws has a [`TexId`] handed out here, and the drawing asks for its
//! pixels by that id the first time it draws it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::draw::Rect;
use crate::font::Font;

/// A picture, four bytes a pixel in blue, green, red, alpha order.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Image")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl Image {
    /// A picture of one colour.
    #[must_use]
    pub fn solid(width: u32, height: u32, bgra: [u8; 4]) -> Self {
        Self {
            width,
            height,
            bgra: bgra.repeat((width * height) as usize),
        }
    }

    /// The pixel at `(x, y)` as `[b, g, r, a]`, or transparent black outside the picture.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0; 4];
        }
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.bgra[i],
            self.bgra[i + 1],
            self.bgra[i + 2],
            self.bgra[i + 3],
        ]
    }
}

/// A picture all white, its texels differing only in alpha, one byte a texel: a glyph page, whose
/// alpha is the glyphs' coverage. A quarter of the size of the same picture as an [`Image`].
#[derive(Clone, PartialEq, Eq)]
pub struct Mask {
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

impl std::fmt::Debug for Mask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mask")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl Mask {
    /// The same picture four bytes a pixel, white with this alpha.
    #[must_use]
    pub fn to_image(&self) -> Image {
        Image {
            width: self.width,
            height: self.height,
            bgra: self
                .alpha
                .iter()
                .flat_map(|&a| [255, 255, 255, a])
                .collect(),
        }
    }
}

/// A picture's pixels as the art keeps them: four bytes a pixel, or one where the picture is all
/// white.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pixels {
    Colour(Arc<Image>),
    White(Arc<Mask>),
}

impl Pixels {
    /// The bytes its picture takes.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        match self {
            Self::Colour(im) => im.bgra.len() as u64,
            Self::White(m) => m.alpha.len() as u64,
        }
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        match self {
            Self::Colour(im) => im.width,
            Self::White(m) => m.width,
        }
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        match self {
            Self::Colour(im) => im.height,
            Self::White(m) => m.height,
        }
    }

    /// The pixel at `(x, y)` as `[b, g, r, a]`, or transparent black outside the picture.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        match self {
            Self::Colour(im) => im.pixel(x, y),
            Self::White(m) => {
                if x >= m.width || y >= m.height {
                    return [0; 4];
                }
                [255, 255, 255, m.alpha[(y * m.width + x) as usize]]
            }
        }
    }

    /// The pixels four bytes a pixel: the picture itself, or a white one made from the mask.
    #[must_use]
    pub fn to_image(&self) -> Arc<Image> {
        match self {
            Self::Colour(im) => Arc::clone(im),
            Self::White(m) => Arc::new(m.to_image()),
        }
    }

    /// The pixels as the device takes them: four bytes a pixel, or one for a mask, which the
    /// device draws white with that alpha.
    #[must_use]
    pub fn texture(&self) -> pyreal_primitives::TextureData {
        match self {
            Self::Colour(im) => pyreal_primitives::TextureData {
                width: im.width,
                height: im.height,
                format: pyreal_primitives::TextureFormat::Bgra8,
                levels: vec![im.bgra.clone()],
            },
            Self::White(m) => pyreal_primitives::TextureData {
                width: m.width,
                height: m.height,
                format: pyreal_primitives::TextureFormat::WhiteAlpha8,
                levels: vec![m.alpha.clone()],
            },
        }
    }
}

/// A picture the kit can draw.
pub type TexId = u32;

/// A picture as the kit uses it: its id, how many of its pixels make one layout unit, and its
/// size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TexRef {
    pub id: TexId,
    pub scale: f32,
    pub width: u32,
    pub height: u32,
}

/// A sprite: part of a texture, with its size in layout units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub tex: TexId,
    /// Where in the texture, in its own pixels.
    pub src: Rect,
    /// Its size in layout units.
    pub w: f32,
    pub h: f32,
    /// Texture pixels per layout unit.
    pub scale: f32,
}

impl Sprite {
    /// The sub-rectangle `(x, y, w, h)` of this sprite, in layout units: each axis by the
    /// sprite's own texels per unit along it, so a piece whose texels are not as many per unit
    /// down as across is cut from its own rows.
    #[must_use]
    pub fn sub(&self, x: f32, y: f32, w: f32, h: f32) -> Self {
        let across = if self.w > 0.0 {
            self.src.w / self.w
        } else {
            self.scale
        };
        let down = if self.h > 0.0 {
            self.src.h / self.h
        } else {
            self.scale
        };
        Self {
            tex: self.tex,
            src: Rect::new(
                self.src.x + x * across,
                self.src.y + y * down,
                w * across,
                h * down,
            ),
            w,
            h,
            scale: self.scale,
        }
    }

    /// The whole of picture `tex`, a pixel to a layout unit.
    #[must_use]
    pub fn whole(tex: &TexRef) -> Self {
        #[allow(clippy::cast_precision_loss)]
        let (w, h) = (tex.width as f32, tex.height as f32);
        Self {
            tex: tex.id,
            src: Rect::new(0.0, 0.0, w, h),
            w,
            h,
            scale: 1.0,
        }
    }
}

/// The font families the kit draws text in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    /// Body text.
    Body,
    /// Wide numerals and small caps.
    Numerals,
    /// Bar numbers.
    BarNumbers,
    /// Titles and headings.
    Heading,
    /// Banners and big numbers.
    Banner,
    /// Source code: every letter as wide as the next.
    Code,
}

impl Family {
    /// Every family.
    pub const ALL: [Self; 6] = [
        Self::Body,
        Self::Numerals,
        Self::BarNumbers,
        Self::Heading,
        Self::Banner,
        Self::Code,
    ];

    /// Its name in the font table.
    #[must_use]
    pub fn file_stem(self) -> &'static str {
        match self {
            Self::Body => "Body",
            Self::Numerals => "Numerals",
            Self::BarNumbers => "BarNumbers",
            Self::Heading => "Heading",
            Self::Banner => "Banner",
            Self::Code => "Code",
        }
    }
}

/// A loaded font: its table and the picture of each glyph page it draws from.
#[derive(Debug)]
pub struct Face {
    pub font: Font,
    /// Each page's picture.
    pages: Mutex<HashMap<u16, Option<TexId>>>,
}

impl Face {
    /// A face of `font`, its pages not yet looked up.
    #[must_use]
    pub fn new(font: Font) -> Self {
        Self {
            font,
            pages: Mutex::new(HashMap::new()),
        }
    }
}

/// The files a skin's art is read from, each by its name ([`crate::pieces`] names them).
pub trait ArtFiles: Send + Sync + std::fmt::Debug {
    /// File `name`'s bytes, its case aside.
    fn get(&self, name: &str) -> Option<&[u8]>;
}

/// What an interface puts behind the art for what only it can read: the game's own icons, from
/// the game's data. A source may keep pictures it made through the art (by their ids), so another
/// set of art takes a [`ArtSource::fresh`] copy that keeps none of them.
pub trait ArtSource: Send + Sync + std::fmt::Debug {
    /// The game's icon `did`, decoded, or `None` when the data has no such picture.
    fn icon(&self, did: u32) -> Option<Image>;
    /// The same source, keeping nothing it made for another set of art.
    fn fresh(&self) -> Arc<dyn ArtSource>;
    /// The source as itself, for the interface that put it there.
    fn as_any(&self) -> &dyn std::any::Any;
}

/// A font handed over whole, rather than read from the pieces' font table: one table, drawn for
/// every family at its own size, and its glyph pages' pictures (white, with the glyphs' coverage
/// as alpha).
#[derive(Debug, Clone)]
pub struct GivenFont {
    pub font: Font,
    pub pages: Vec<Arc<Image>>,
}

#[derive(Debug, Default)]
struct Inner {
    by_path: HashMap<String, Option<TexRef>>,
    images: Vec<Option<Pixels>>,
    fonts: HashMap<(Family, u32), Option<Arc<Face>>>,
    /// Pictures let go since the overlay last asked: their uploads go with them.
    forgotten: Vec<TexId>,
}

/// A skin's art.
pub struct Art {
    /// The skin's own pieces, when there are any behind the art.
    own: Option<Arc<dyn ArtFiles>>,
    /// What only the interface can read: the game's icons.
    source: Mutex<Option<Arc<dyn ArtSource>>>,
    inner: Mutex<Inner>,
    /// The skin's own pieces' manifest, read the first time a piece is asked for.
    pieces: std::sync::OnceLock<Option<Arc<crate::pieces::Manifest>>>,
    /// The skin's own fonts' table, read the first time text is drawn.
    own_fonts: std::sync::OnceLock<Option<Arc<crate::pieces::FontTable>>>,
    /// A font handed over whole, drawn for every family where the pieces have no font table.
    given_font: Option<Arc<GivenFont>>,
    /// How the widgets draw where the skin has no piece.
    palette: crate::palette::Palette,
    /// The colour scheme the pieces and plain fills are recoloured to; none draws them as made.
    scheme: Option<crate::scheme::Scheme>,
}

impl std::fmt::Debug for Art {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Art")
            .field("own", &self.own.is_some())
            .finish_non_exhaustive()
    }
}

impl Art {
    /// The art of a skin's own pieces, as the host handed them over.
    #[must_use]
    pub fn new(pieces: Arc<dyn ArtFiles>) -> Self {
        Self {
            own: Some(pieces),
            ..Self::empty()
        }
    }

    /// Art with no pieces, drawn plainly in `palette` with its text in `font`: a skin of a font
    /// handed over and plain drawing.
    #[must_use]
    pub fn plain(font: Option<GivenFont>, palette: crate::palette::Palette) -> Self {
        Self {
            given_font: font.map(Arc::new),
            palette,
            ..Self::empty()
        }
    }

    /// How the widgets draw where this skin has no piece.
    #[must_use]
    pub fn palette(&self) -> &crate::palette::Palette {
        &self.palette
    }

    /// The colour scheme the art is recoloured to, if any.
    #[must_use]
    pub fn scheme(&self) -> Option<&crate::scheme::Scheme> {
        self.scheme.as_ref()
    }

    /// The same art recoloured to `scheme` (none draws it as made), with nothing decoded yet.
    #[must_use]
    pub fn with_scheme(&self, scheme: Option<crate::scheme::Scheme>) -> Self {
        Self {
            scheme,
            ..self.reopened()
        }
    }

    /// `colour` as a plain fill is drawn in the art's scheme.
    #[must_use]
    pub fn fill_colour(&self, colour: crate::draw::Argb) -> crate::draw::Argb {
        self.scheme.map_or(colour, |s| s.recolour(colour))
    }

    /// `colour` as text is drawn in the art's scheme ([`crate::scheme::Scheme::recolour_text`]).
    #[must_use]
    pub fn text_colour(&self, colour: crate::draw::Argb) -> crate::draw::Argb {
        self.scheme.map_or(colour, |s| s.recolour_text(colour))
    }

    /// The same art, with nothing decoded yet: what reading it again starts from. The source
    /// comes with it, keeping nothing it made for this art.
    #[must_use]
    pub fn reopened(&self) -> Self {
        let art = Self {
            own: self.own.clone(),
            given_font: self.given_font.clone(),
            palette: self.palette,
            scheme: self.scheme,
            ..Self::empty()
        };
        if let Some(source) = self.source() {
            art.set_source(source.fresh());
        }
        art
    }

    /// Art with no pieces behind it: every lookup of them misses. For tests.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            own: None,
            source: Mutex::new(None),
            inner: Mutex::new(Inner::default()),
            pieces: std::sync::OnceLock::new(),
            own_fonts: std::sync::OnceLock::new(),
            given_font: None,
            palette: crate::palette::Palette::default(),
            scheme: None,
        }
    }

    fn read(&self, name: &str) -> Option<&[u8]> {
        self.own.as_deref()?.get(name)
    }

    /// Hand out an id for a picture made here rather than read (a font plane, a generated mask).
    pub fn add_image(&self, image: Image) -> TexId {
        self.add_pixels(Pixels::Colour(Arc::new(image)))
    }

    /// Hand out an id for a picture all white, kept a byte a pixel.
    pub fn add_mask(&self, mask: Mask) -> TexId {
        self.add_pixels(Pixels::White(Arc::new(mask)))
    }

    fn add_pixels(&self, pixels: Pixels) -> TexId {
        let mut inner = self.inner.lock().expect("art lock");
        inner.images.push(Some(pixels));
        u32::try_from(inner.images.len() - 1).unwrap_or(u32::MAX)
    }

    /// Put `image` in picture `id`'s place: the overlay lets the old upload go and uploads the new
    /// one the next time the picture is drawn. A picture let go stays let go.
    pub fn replace_image(&self, id: TexId, image: Image) {
        if let Ok(mut inner) = self.inner.lock() {
            let kept = match inner.images.get_mut(id as usize) {
                Some(slot @ Some(_)) => {
                    *slot = Some(Pixels::Colour(Arc::new(image)));
                    true
                }
                _ => false,
            };
            if kept {
                inner.forgotten.push(id);
            }
        }
    }

    /// The bytes the pictures held take.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.inner.lock().map_or(0, |inner| {
            inner.images.iter().flatten().map(Pixels::bytes).sum()
        })
    }

    /// Let picture `id` go: it is never drawn again, and the overlay lets its upload go.
    pub fn forget_image(&self, id: TexId) {
        if let Ok(mut inner) = self.inner.lock() {
            let gone = inner
                .images
                .get_mut(id as usize)
                .is_some_and(|slot| slot.take().is_some());
            if gone {
                inner.forgotten.push(id);
            }
        }
    }

    /// The pictures let go since the last call.
    pub fn take_forgotten(&self) -> Vec<TexId> {
        self.inner
            .lock()
            .map(|mut i| std::mem::take(&mut i.forgotten))
            .unwrap_or_default()
    }

    /// The pixels of picture `id`, four bytes a pixel: a mask's made white for the asking.
    #[must_use]
    pub fn image(&self, id: TexId) -> Option<Arc<Image>> {
        Some(self.pixels(id)?.to_image())
    }

    /// The pixels of picture `id`, as they are kept.
    #[must_use]
    pub fn pixels(&self, id: TexId) -> Option<Pixels> {
        self.inner
            .lock()
            .ok()?
            .images
            .get(id as usize)
            .cloned()
            .flatten()
    }

    /// Put `source` behind the art, for what only the interface can read.
    pub fn set_source(&self, source: Arc<dyn ArtSource>) {
        if let Ok(mut s) = self.source.lock() {
            *s = Some(source);
        }
    }

    /// What is behind the art, if anything.
    #[must_use]
    pub fn source(&self) -> Option<Arc<dyn ArtSource>> {
        self.source.lock().ok()?.clone()
    }

    /// What is kept under `key`: `None` when nothing is kept there yet, `Some(None)` when it is
    /// kept as missing.
    #[must_use]
    pub fn lookup(&self, key: &str) -> Option<Option<Sprite>> {
        let hit = *self.inner.lock().ok()?.by_path.get(key)?;
        Some(hit.as_ref().map(Sprite::whole))
    }

    /// The skin's file `name`, as it is.
    #[must_use]
    pub fn file(&self, name: &str) -> Option<&[u8]> {
        self.read(name)
    }

    /// Let go of the picture kept under `key`: the next ask makes it again.
    pub fn let_go(&self, key: &str) {
        let kept = self
            .inner
            .lock()
            .ok()
            .and_then(|mut i| i.by_path.remove(key));
        if let Some(Some(tex)) = kept {
            self.forget_image(tex.id);
        }
    }

    /// The picture kept under `key`, made by `make` the first time it is asked for (and kept as
    /// missing when `make` has none), as a sprite of the whole picture.
    pub fn cached(&self, key: &str, make: impl FnOnce() -> Option<Image>) -> Option<Sprite> {
        let hit = self.inner.lock().ok()?.by_path.get(key).copied();
        let tex = match hit {
            Some(t) => t,
            None => {
                let tex = make().map(|image| {
                    let (width, height) = (image.width, image.height);
                    TexRef {
                        id: self.add_image(image),
                        scale: 1.0,
                        width,
                        height,
                    }
                });
                self.inner.lock().ok()?.by_path.insert(key.to_owned(), tex);
                tex
            }
        }?;
        Some(Sprite::whole(&tex))
    }

    /// The game's icon `did`, alone, as its icon lists draw it: from the source behind the art,
    /// made once. `None` with no source behind the art, or no such icon.
    #[must_use]
    pub fn icon(&self, did: u32) -> Option<Sprite> {
        if did == 0 {
            return None;
        }
        let source = self.source()?;
        self.cached(&format!("icon:{did:08x}"), || source.icon(did))
    }

    /// The skin's own pieces' manifest, when the pieces are behind the art.
    fn manifest(&self) -> Option<Arc<crate::pieces::Manifest>> {
        self.pieces
            .get_or_init(|| {
                let bytes = self.read(crate::pieces::MANIFEST)?;
                match crate::pieces::Manifest::parse(bytes) {
                    Ok(m) => Some(Arc::new(m)),
                    Err(e) => {
                        tracing::warn!("{e}");
                        None
                    }
                }
            })
            .clone()
    }

    /// Whether the skin's own piece `name` is there to draw.
    #[must_use]
    pub fn has_piece(&self, name: &str) -> bool {
        self.manifest().is_some_and(|m| m.pieces.contains_key(name))
    }

    /// The skin's own piece `name`, from the atlas sharp enough for `px_per_unit` screen pixels
    /// a layout unit. Its size is in layout units.
    #[must_use]
    pub fn piece(&self, name: &str, px_per_unit: f32) -> Option<Sprite> {
        let manifest = self.manifest()?;
        let (scale, atlas, rect, ratio) = manifest.place(name, px_per_unit)?;
        let size = manifest.pieces.get(name)?.size;
        let tex = self.atlas(scale, atlas)?;
        #[allow(clippy::cast_precision_loss)]
        let src = Rect::new(
            rect[0] as f32,
            rect[1] as f32,
            rect[2] as f32,
            rect[3] as f32,
        );
        Some(Sprite {
            tex,
            src,
            w: size[0],
            h: size[1],
            scale: ratio,
        })
    }

    /// The pixels of piece `name` at its largest size, cut out of its atlas, for a picture the
    /// interface hands the world rather than draws itself. `None` when the art has no such piece.
    #[must_use]
    pub fn piece_picture(&self, name: &str) -> Option<pyreal_primitives::TextureData> {
        self.piece_pictures(&[name]).pop().flatten()
    }

    /// [`Self::piece_picture`] for each of `names`, each atlas decoded once; an atlas decoded
    /// only for these (the largest, where the interface draws from a smaller) is let go again.
    #[must_use]
    pub fn piece_pictures(&self, names: &[&str]) -> Vec<Option<pyreal_primitives::TextureData>> {
        let atlases = |inner: &Inner| -> Vec<String> {
            inner
                .by_path
                .keys()
                .filter(|k| k.starts_with("pieces:"))
                .cloned()
                .collect()
        };
        let held = self.inner.lock().map(|i| atlases(&i)).unwrap_or_default();
        let out = names.iter().map(|n| self.cut_piece(n)).collect();
        if let Ok(mut inner) = self.inner.lock() {
            for key in atlases(&inner) {
                if held.contains(&key) {
                    continue;
                }
                let Some(Some(tex)) = inner.by_path.remove(&key) else {
                    continue;
                };
                if inner
                    .images
                    .get_mut(tex.id as usize)
                    .is_some_and(|slot| slot.take().is_some())
                {
                    inner.forgotten.push(tex.id);
                }
            }
        }
        out
    }

    /// One piece's pixels at its largest size ([`Self::piece_picture`]).
    fn cut_piece(&self, name: &str) -> Option<pyreal_primitives::TextureData> {
        let sprite = self.piece(name, 4.0)?;
        let image = self.pixels(sprite.tex)?.to_image();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (x0, y0, w, h) = (
            sprite.src.x as u32,
            sprite.src.y as u32,
            sprite.src.w as u32,
            sprite.src.h as u32,
        );
        if w == 0 || h == 0 || x0 + w > image.width || y0 + h > image.height {
            return None;
        }
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for y in y0..y0 + h {
            let row = ((y * image.width + x0) * 4) as usize;
            bgra.extend_from_slice(&image.bgra[row..row + (w * 4) as usize]);
        }
        Some(pyreal_primitives::TextureData {
            width: w,
            height: h,
            format: pyreal_primitives::TextureFormat::Bgra8,
            levels: vec![bgra],
        })
    }

    /// The size of the skin's own piece `name`, in layout units, as its manifest gives it.
    #[must_use]
    pub fn piece_size(&self, name: &str) -> Option<(f32, f32)> {
        let size = self.manifest()?.pieces.get(name)?.size;
        Some((size[0], size[1]))
    }

    /// The value `name` the skin lays its own pieces out by (in layout units).
    #[must_use]
    pub fn piece_value(&self, name: &str) -> Option<Vec<f32>> {
        self.manifest()?.values.get(name).cloned()
    }

    /// Atlas `index` at `scale`, decoded once.
    fn atlas(&self, scale: u32, index: u32) -> Option<TexId> {
        let key = format!("pieces:{scale}:{index}");
        if let Some(hit) = self.inner.lock().ok()?.by_path.get(&key) {
            return hit.map(|t| t.id);
        }
        let path = crate::pieces::atlas_path(scale, index);
        let image = self.read(&path).and_then(|b| {
            crate::pieces::decode_png(b)
                .map_err(|e| tracing::warn!("{path}: {e}"))
                .ok()
        });
        let image = match (image, self.scheme, self.manifest()) {
            (Some(mut image), Some(scheme), Some(manifest)) => {
                recolour_atlas(&mut image, &scheme, &manifest, scale, index);
                Some(image)
            }
            (image, ..) => image,
        };
        let tex = image.map(|image| {
            let (width, height) = (image.width, image.height);
            TexRef {
                id: self.add_image(image),
                scale: 1.0,
                width,
                height,
            }
        });
        self.inner.lock().ok()?.by_path.insert(key, tex);
        tex.map(|t| t.id)
    }

    /// The skin's own fonts' table, when the pieces are behind the art.
    fn own_fonts(&self) -> Option<Arc<crate::pieces::FontTable>> {
        self.own_fonts
            .get_or_init(|| {
                let bytes = self.read(crate::pieces::FONTS)?;
                match crate::pieces::FontTable::parse(bytes) {
                    Ok(t) => Some(Arc::new(t)),
                    Err(e) => {
                        tracing::warn!("{e}");
                        None
                    }
                }
            })
            .clone()
    }

    /// The font of `family` nearest to `points`. A font handed over whole is drawn at its own
    /// size whatever is asked: its face answers as the size asked for, so it is never scaled.
    #[must_use]
    pub fn font(&self, family: Family, points: f32) -> Option<Arc<Face>> {
        let Some(table) = self.own_fonts() else {
            return self.given_face(family, points);
        };
        let (size, factor) = table.nearest(family.file_stem(), points)?;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let key = (family, size.size as u32);
        if let Some(hit) = self.inner.lock().ok()?.fonts.get(&key) {
            return hit.clone();
        }
        let face = Some(Arc::new(Face::new(size.font(factor))));
        self.inner.lock().ok()?.fonts.insert(key, face.clone());
        face
    }

    /// The font handed over, as a face answering as `points`.
    fn given_face(&self, family: Family, points: f32) -> Option<Arc<Face>> {
        let given = self.given_font.as_ref()?;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a text size in pixels, a few hundred at most, kept to a 64th.
        let key = (family, (points * 64.0).round().max(0.0) as u32);
        if let Some(hit) = self.inner.lock().ok()?.fonts.get(&key) {
            return hit.clone();
        }
        let mut font = given.font.clone();
        font.point_size = points;
        let face = Some(Arc::new(Face::new(font)));
        self.inner.lock().ok()?.fonts.insert(key, face.clone());
        face
    }

    /// The picture of a glyph page: white, with the page's coverage as its alpha, kept as a
    /// [`Mask`] (a byte a pixel). The page is shared by every face, so it is made once.
    #[must_use]
    pub fn font_page(&self, face: &Face, page: u16) -> Option<TexId> {
        if let Some(hit) = face.pages.lock().ok()?.get(&page) {
            return *hit;
        }
        let key = format!("pieces-font:{page}");
        let cached = self.inner.lock().ok()?.by_path.get(&key).copied();
        let id = match cached {
            Some(t) => t.map(|t| t.id),
            None => {
                let pixels = match (&self.own, &self.given_font) {
                    (None, Some(given)) => given
                        .pages
                        .get(usize::from(page))
                        .map(|p| Pixels::Colour(Arc::clone(p))),
                    _ => self
                        .read(&crate::pieces::font_page_path(page))
                        .and_then(|b| crate::pieces::decode_mask(b).ok())
                        .map(|m| Pixels::White(Arc::new(m))),
                };
                let tex = pixels.map(|pixels| {
                    let (width, height) = (pixels.width(), pixels.height());
                    TexRef {
                        id: self.add_pixels(pixels),
                        scale: 1.0,
                        width,
                        height,
                    }
                });
                self.inner.lock().ok()?.by_path.insert(key, tex);
                tex.map(|t| t.id)
            }
        };
        face.pages.lock().ok()?.insert(page, id);
        id
    }
}

/// Whether piece `name` is part of the windows' stone and metal, which a scheme recolours: not the
/// lights, the rings and markers drawn over the world, the pad's buttons or the pictures tinted
/// as they are drawn.
#[must_use]
pub fn takes_scheme(name: &str) -> bool {
    const KEPT: [&str; 14] = [
        "ring.",
        "gauge.fill",
        "cross.glow",
        "glyph.",
        "focus.",
        "minimap.mask",
        "minimap.cone",
        "target.",
        "ground.",
        "status.",
        "brand.",
        "notice.",
        "crest.",
        "quest.",
    ];
    !KEPT.iter().any(|k| name.starts_with(k))
}

/// How far the atlas repeats a piece's edge round it, for filtered sampling at its edge.
const PIECE_EDGE: u32 = 2;

/// The pieces of atlas `index` at `scale` that take a scheme, with their repeated edges,
/// recoloured to `scheme`, each pixel once; the other pieces' own pixels are kept.
fn recolour_atlas(
    image: &mut Image,
    scheme: &crate::scheme::Scheme,
    manifest: &crate::pieces::Manifest,
    scale: u32,
    index: u32,
) {
    let key = scale.to_string();
    let (w, h) = (image.width, image.height);
    // A piece off its atlas (a manifest that doesn't match it) has nothing to recolour.
    let rect = |&[_, x, y, pw, ph]: &[u32; 5], grow: u32| {
        (x < w && y < h).then(|| {
            (
                x.saturating_sub(grow),
                y.saturating_sub(grow),
                x.saturating_add(pw).saturating_add(grow).min(w),
                y.saturating_add(ph).saturating_add(grow).min(h),
            )
        })
    };
    let placed: Vec<(bool, &[u32; 5])> = manifest
        .pieces
        .iter()
        .filter_map(|(name, piece)| {
            let at = piece.at.get(&key)?;
            (at[0] == index).then_some((takes_scheme(name), at))
        })
        .collect();
    let mut take = vec![false; w as usize * h as usize];
    for (on, grow) in [(true, PIECE_EDGE), (false, 0)] {
        for (_, at) in placed.iter().filter(|(t, _)| *t == on) {
            let Some((x0, y0, x1, y1)) = rect(at, grow) else {
                continue;
            };
            for row in y0..y1 {
                let from = (row * w) as usize;
                take[from + x0 as usize..from + x1 as usize].fill(on);
            }
        }
    }
    // Each run of marked pixels at once.
    let mut i = 0;
    while i < take.len() {
        if !take[i] {
            i += 1;
            continue;
        }
        let end = take[i..]
            .iter()
            .position(|t| !t)
            .map_or(take.len(), |n| i + n);
        scheme.recolour_bgra(&mut image.bgra[i * 4..end * 4]);
        i = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A piece the manifest places off its atlas is passed over, not cut out of the picture.
    #[test]
    fn a_piece_off_its_atlas_is_not_recoloured() {
        let scheme = crate::scheme::Scheme {
            ground: 0xFF5A_2A14,
            ground_light: 0xFF9C_5C34,
            trim: 0xFFC4_9A48,
            trim_light: 0xFFFC_E49A,
            text: 0xFFF6_EAD2,
            dim: 0xFFC4_A88C,
            heading: 0xFFFF_E6A0,
            heading_edge: 0xFF2A_0E04,
            log: 0xFF53_1E08,
        };
        let piece = |at: [u32; 5]| crate::pieces::Piece {
            size: [1.0, 1.0],
            at: std::collections::BTreeMap::from([("1".to_owned(), at)]),
        };
        let manifest = crate::pieces::Manifest {
            scales: vec![1],
            pieces: std::collections::BTreeMap::from([
                ("ring.far".to_owned(), piece([0, 8, 0, 2, 2])),
                ("ring.wide".to_owned(), piece([0, 0, 1, u32::MAX, 1])),
            ]),
            values: std::collections::BTreeMap::new(),
        };
        let mut image = Image {
            width: 4,
            height: 4,
            bgra: vec![0x80; 64],
        };
        recolour_atlas(&mut image, &scheme, &manifest, 1, 0);
        assert_eq!(&image.bgra[..16], &[0x80; 16]);
    }

    /// A piece's repeated edge is recoloured with it, each pixel once, and a kept piece beside it
    /// keeps its own pixels.
    #[test]
    fn a_pieces_edge_is_recoloured_once_and_a_kept_neighbour_is_not() {
        let scheme = crate::scheme::Scheme {
            ground: 0xFF16_1719,
            ground_light: 0xFF4A_4D54,
            trim: 0xFFA4_A9B2,
            trim_light: 0xFFF0_F3F8,
            text: 0xFFF2_F4F7,
            dim: 0xFFA2_A7B0,
            heading: 0xFFE2_E7EF,
            heading_edge: 0xFF00_0000,
            log: 0xFF0D_0E10,
        };
        let piece = |at: [u32; 5]| crate::pieces::Piece {
            size: [1.0, 1.0],
            at: std::collections::BTreeMap::from([("1".to_owned(), at)]),
        };
        // Two frames side by side with their edges touching, and a ring two pixels on.
        let manifest = crate::pieces::Manifest {
            scales: vec![1],
            pieces: std::collections::BTreeMap::from([
                ("frame.a".to_owned(), piece([0, 2, 2, 2, 2])),
                ("frame.b".to_owned(), piece([0, 6, 2, 2, 2])),
                ("ring.near".to_owned(), piece([0, 10, 2, 2, 2])),
            ]),
            values: std::collections::BTreeMap::new(),
        };
        let bronze = [0x40, 0x74, 0x9A, 0xFF];
        let mut image = Image::solid(12, 6, bronze);
        recolour_atlas(&mut image, &scheme, &manifest, 1, 0);
        let once = scheme.recolour(0xFF9A_7440);
        let at = |x: usize, y: usize| {
            let p = &image.bgra[(y * 12 + x) * 4..][..4];
            u32::from(p[3]) << 24 | u32::from(p[2]) << 16 | u32::from(p[1]) << 8 | u32::from(p[0])
        };
        for (x, y) in [(0, 0), (2, 2), (4, 3), (5, 3), (9, 5)] {
            assert_eq!(at(x, y), once, "({x}, {y}) recoloured once");
        }
        for (x, y) in [(10, 2), (11, 3)] {
            assert_eq!(at(x, y), 0xFF9A_7440, "the ring's ({x}, {y}) kept");
        }
    }

    /// A font handed over is drawn unscaled at any size asked for, from its own pages.
    #[test]
    fn a_font_handed_over_answers_every_size_asked_and_draws_from_its_own_pages() {
        let mut font = Font {
            point_size: 9.0,
            line_height: 14,
            ascent: 11,
            ..Font::default()
        };
        font.glyphs.insert(
            'A',
            crate::font::Glyph {
                ch: 'A',
                page: 0,
                x: 0,
                y: 0,
                w: 6,
                h: 9,
                advance_adjust: 1,
                y_offset: 2,
                x_offset: 0,
            },
        );
        let page = Arc::new(Image::solid(16, 16, [255, 255, 255, 200]));
        let art = Art::plain(
            Some(GivenFont {
                font,
                pages: vec![Arc::clone(&page)],
            }),
            crate::palette::Palette::retail_plain(),
        );
        let face = art.font(Family::Heading, 23.0).expect("a face");
        assert!((face.font.point_size - 23.0).abs() < f32::EPSILON);
        assert_eq!(face.font.line_height, 14);
        let tex = art.font_page(&face, 0).expect("its page");
        assert_eq!(art.image(tex).as_deref(), Some(&*page));
        assert_eq!(art.font_page(&face, 1), None, "a page it has not");
        assert!(Art::empty().font(Family::Body, 13.0).is_none());
    }

    /// A piece cut at its largest size lets go of an atlas decoded only for the cut, and keeps
    /// one the interface draws from.
    #[test]
    fn a_cut_lets_go_of_an_atlas_only_it_decoded() {
        #[derive(Debug)]
        struct Files(HashMap<String, Vec<u8>>);
        impl ArtFiles for Files {
            fn get(&self, name: &str) -> Option<&[u8]> {
                self.0.get(name).map(Vec::as_slice)
            }
        }
        let png = |side: u32| {
            let mut bytes = Vec::new();
            let mut enc = png::Encoder::new(&mut bytes, side, side);
            enc.set_color(png::ColorType::Rgba);
            enc.write_header()
                .and_then(|mut w| w.write_image_data(&vec![200; (side * side * 4) as usize]))
                .expect("a picture");
            bytes
        };
        let manifest = br#"{"scales":[1,2],"pieces":{"ring":{"size":[2,2],
            "at":{"1":[0,0,0,2,2],"2":[0,0,0,4,4]}}}}"#;
        let art = Art::new(Arc::new(Files(HashMap::from([
            (crate::pieces::MANIFEST.to_owned(), manifest.to_vec()),
            (crate::pieces::atlas_path(1, 0), png(2)),
            (crate::pieces::atlas_path(2, 0), png(4)),
        ]))));
        let held = |key: &str| art.inner.lock().unwrap().by_path.contains_key(key);
        let drawn = art.piece("ring", 1.0).expect("drawn from the small atlas");
        let cut = art.piece_picture("ring").expect("cut from the large atlas");
        assert_eq!((cut.width, cut.height), (4, 4));
        assert!(held("pieces:1:0") && !held("pieces:2:0"));
        assert_eq!(
            art.take_forgotten().len(),
            1,
            "the large atlas's upload goes"
        );
        assert!(art.pixels(drawn.tex).is_some());
        art.piece("ring", 2.0).expect("drawn from the large atlas");
        assert!(art.piece_picture("ring").is_some());
        assert!(held("pieces:2:0"), "kept while drawn from");
        assert!(art.take_forgotten().is_empty());
    }

    /// A picture let go is drawn no more, and the overlay is told once.
    #[test]
    fn a_picture_let_go_is_gone_and_told_once() {
        let art = Art::empty();
        let id = art.add_image(Image::solid(2, 2, [1, 2, 3, 4]));
        art.forget_image(id);
        art.forget_image(id);
        assert!(art.image(id).is_none());
        assert_eq!(art.take_forgotten(), vec![id]);
        assert!(art.take_forgotten().is_empty());
    }
}
