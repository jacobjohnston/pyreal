//! Which shader draws an object: one `fs_object`, compiled several times over with the parts a
//! surface never uses left out.
//!
//! A GPU sets registers aside for a shader's longest path, taken or not, so an effect a leaf never
//! shows still slows every leaf. Each effect of the object shader is therefore an [`Effect`], with
//! a gate of its own in WGSL ([`Effect::gate`]); what a surface needs is worked out from its
//! material ([`needs`]) and its polygons ([`marks`]), and the leanest [`ObjectShader`] that holds
//! all of it draws it. Anything these tables do not know goes to [`ObjectShader::Whole`]: a new
//! effect may cost time there, never its picture.
//!
//! To add an effect to the object shader:
//! 1. Add it to [`Effect`]; its gate appears in the shaders by itself ([`gates`]).
//! 2. Say what asks for it: a kind in [`of_kind`], a flag in [`FLAGS`], a bit of the views word in
//!    [`VIEWS`], a vertex mark in [`MARKS`]. A kind or flag left out does not compile, and a views
//!    bit left out fails `every_views_bit_is_sorted`.
//! 3. Put its code in `object_surface` behind its gate (`if (FX_…) { … }`, `FX_… && …`). A function
//!    the plainest shader reaches without one fails `the_plain_shader_stays_plain`.
//! 4. Add it to the shaders in [`ObjectShader::holds`] whose surfaces often have it. Left out, it
//!    is drawn by [`ObjectShader::Whole`] alone, which suits a rare one.

use crate::asset::material::{self, flags, MaterialRecord, SurfaceKind};

/// 1 with the corners' effect, their shaders and their mark (`natural-edges`), else 0.
const CORNERED: usize = cfg!(feature = "natural-edges") as usize;

/// A part of the object shader only some surfaces use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Effect {
    /// A far level's picture of its whole model, or a plant's card.
    FarPicture,
    /// Skin and hair detail.
    Face,
    /// A pack material laid along the world's axes.
    Projected,
    /// Depth mapping by a height picture.
    Height,
    /// Growth or grime laid over a surface.
    Overlay,
    /// A model's ground run over its neighbour's border.
    GroundCopy,
    /// Wear Patterns' stains.
    Wear,
    /// A cobweb card, hidden while its silk is drawn.
    WebCard,
    /// The side of live acid or lava.
    Lip,
    /// A liquid that swirls and boils.
    Brew,
    /// A picture opening onto a void.
    Void,
    /// A room seen through a pane.
    Vista,
    /// Molten rock's hot texels.
    Molten,
    /// Lava drawn live.
    Lava,
    /// Acid drawn live.
    Ooze,
    MetalMap,
    OcclusionMap,
    GlowMap,
    /// A glow that blinks.
    Blink,
    /// A window lit by night.
    NightGlow,
    /// Metal that shines with what it mirrors.
    Polish,
    /// A stone wall's outside corners, rounded.
    #[cfg(feature = "natural-edges")]
    Corner,
}

impl Effect {
    pub const ALL: [Self; 21 + CORNERED] = [
        Self::FarPicture,
        Self::Face,
        Self::Projected,
        Self::Height,
        Self::Overlay,
        Self::GroundCopy,
        Self::Wear,
        Self::WebCard,
        Self::Lip,
        Self::Brew,
        Self::Void,
        Self::Vista,
        Self::Molten,
        Self::Lava,
        Self::Ooze,
        Self::MetalMap,
        Self::OcclusionMap,
        Self::GlowMap,
        Self::Blink,
        Self::NightGlow,
        Self::Polish,
        #[cfg(feature = "natural-edges")]
        Self::Corner,
    ];

    /// The WGSL `override` its code stands behind.
    #[must_use]
    pub const fn gate(self) -> &'static str {
        match self {
            Self::FarPicture => "FX_FAR_PICTURE",
            Self::Face => "FX_FACE",
            Self::Projected => "FX_PROJECTED",
            Self::Height => "FX_HEIGHT",
            Self::Overlay => "FX_OVERLAY",
            Self::GroundCopy => "FX_GROUND_COPY",
            Self::Wear => "FX_WEAR",
            Self::WebCard => "FX_WEB_CARD",
            Self::Lip => "FX_LIP",
            Self::Brew => "FX_BREW",
            Self::Void => "FX_VOID",
            Self::Vista => "FX_VISTA",
            Self::Molten => "FX_MOLTEN",
            Self::Lava => "FX_LAVA",
            Self::Ooze => "FX_OOZE",
            Self::MetalMap => "FX_METAL_MAP",
            Self::OcclusionMap => "FX_OCCLUSION_MAP",
            Self::GlowMap => "FX_GLOW_MAP",
            Self::Blink => "FX_BLINK",
            Self::NightGlow => "FX_NIGHT_GLOW",
            Self::Polish => "FX_POLISH",
            #[cfg(feature = "natural-edges")]
            Self::Corner => "FX_CORNER",
        }
    }
}

/// A set of [`Effect`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Effects(u32);

impl Effects {
    pub const NONE: Self = Self(0);
    /// Every effect, those no table knows with them.
    pub const ALL: Self = Self(u32::MAX);

    #[must_use]
    pub const fn of(effects: &[Effect]) -> Self {
        let (mut bits, mut i) = (0, 0);
        while i < effects.len() {
            bits |= 1 << effects[i] as u32;
            i += 1;
        }
        Self(bits)
    }

    #[must_use]
    pub const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn but(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// The gates of the effects it lacks, shut.
    fn shut_others(self) -> Vec<(&'static str, f64)> {
        Effect::ALL
            .into_iter()
            .filter(|&e| !self.has(e))
            .map(|e| (e.gate(), 0.0))
            .collect()
    }

    #[must_use]
    pub const fn holds(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    #[must_use]
    pub const fn has(self, effect: Effect) -> bool {
        self.holds(Self::of(&[effect]))
    }

    pub fn iter(self) -> impl Iterator<Item = Effect> {
        Effect::ALL.into_iter().filter(move |&e| self.has(e))
    }
}

/// The object shaders, leanest first; the last draws anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ObjectShader {
    /// A surface with nothing beyond its pictures: leaves, bark, most small things.
    Plain,
    /// Far levels' pictures.
    FarPicture,
    /// Walls, floors and props: depth mapping, wear and a map's shade.
    Built,
    /// Built stone with corners to round.
    #[cfg(feature = "natural-edges")]
    Cornered,
    /// Built surfaces with the commoner extras.
    Dressed,
    /// The same with corners to round.
    #[cfg(feature = "natural-edges")]
    DressedCornered,
    Whole,
}

impl ObjectShader {
    pub const ALL: [Self; 5 + 2 * CORNERED] = [
        Self::Plain,
        Self::FarPicture,
        Self::Built,
        #[cfg(feature = "natural-edges")]
        Self::Cornered,
        Self::Dressed,
        #[cfg(feature = "natural-edges")]
        Self::DressedCornered,
        Self::Whole,
    ];

    /// The effects it keeps.
    #[must_use]
    pub const fn holds(self) -> Effects {
        use Effect as E;
        const BUILT: Effects = Effects::of(&[E::Height, E::Wear, E::OcclusionMap]);
        const DRESSED: Effects = BUILT.and(Effects::of(&[
            E::Overlay,
            E::GroundCopy,
            E::WebCard,
            E::MetalMap,
            E::GlowMap,
            E::NightGlow,
            E::Polish,
        ]));
        #[cfg(feature = "natural-edges")]
        const CORNER: Effects = Effects::of(&[E::Corner]);
        match self {
            Self::Plain => Effects::NONE,
            Self::FarPicture => Effects::of(&[E::FarPicture]),
            Self::Built => BUILT,
            #[cfg(feature = "natural-edges")]
            Self::Cornered => BUILT.and(CORNER),
            Self::Dressed => DRESSED,
            #[cfg(feature = "natural-edges")]
            Self::DressedCornered => DRESSED.and(CORNER),
            Self::Whole => Effects::ALL,
        }
    }

    /// The leanest one that draws a surface needing `needs`.
    #[must_use]
    pub fn for_needs(needs: Effects) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.holds().holds(needs))
            .unwrap_or(Self::Whole)
    }

    /// Its fragment entry: a rounded corner's writes the arc's own depth.
    #[must_use]
    pub const fn entry(self) -> &'static str {
        match self {
            #[cfg(feature = "natural-edges")]
            Self::Cornered | Self::DressedCornered => "fs_corner",
            _ => "fs_object",
        }
    }

    /// Its pipelines' constants: the gates of the effects it leaves out, shut.
    #[must_use]
    pub fn constants(self) -> Vec<(&'static str, f64)> {
        self.holds().shut_others()
    }

    /// [`Self::constants`] for the ground cover's plants, never a face nor a retail surface's stone.
    /// Stone reads the picture at a second place, which an RX 6800 faulted on in the cover.
    #[must_use]
    pub fn cover_constants(self) -> Vec<(&'static str, f64)> {
        let never = Effects::of(&[Effect::Face, Effect::Projected]);
        self.holds().but(never).shut_others()
    }
}

/// The gates' WGSL, each open unless a pipeline shuts it.
#[must_use]
pub fn gates() -> String {
    Effect::ALL
        .iter()
        .map(|e| format!("override {}: bool = true;\n", e.gate()))
        .collect()
}

/// What the object shader needs for each material flag. One it reads in every surface, or never,
/// needs nothing.
pub const FLAGS: [(u32, Effects); 32] = {
    use Effect as E;
    const NOTHING: Effects = Effects::NONE;
    [
        (flags::CUTOUT, NOTHING),
        (flags::TRANSLUCENT, NOTHING),
        (flags::TWO_SIDED, NOTHING),
        (flags::WATER, NOTHING),
        (flags::FOLIAGE, NOTHING),
        (flags::ADDITIVE, NOTHING),
        (flags::LUMINOUS, NOTHING),
        (flags::TERRAIN, NOTHING),
        (flags::HAS_BASE, NOTHING),
        (flags::HAS_NORMAL, NOTHING),
        (flags::HAS_HEIGHT, Effects::of(&[E::Height])),
        (flags::HAS_ROUGH_METAL, NOTHING),
        // But in a packed surface, whose occlusion is its own (`needs`).
        (flags::HAS_OCCLUSION, Effects::of(&[E::OcclusionMap])),
        (flags::HAS_METAL, Effects::of(&[E::MetalMap])),
        (flags::PACKED_SURFACE, NOTHING),
        (flags::IMPOSTOR, Effects::of(&[E::FarPicture])),
        (flags::ALPHA, NOTHING),
        (flags::WEB_CARD, Effects::of(&[E::WebCard])),
        (flags::ICE, NOTHING),
        (flags::SMOKE, NOTHING),
        (flags::TINTED_ICE, NOTHING),
        (flags::POOL, NOTHING),
        (flags::FACE, Effects::of(&[E::Face])),
        (flags::PROJECTED, Effects::of(&[E::Projected])),
        (flags::HAS_CLEAR, NOTHING),
        (flags::POLISHED, Effects::of(&[E::Polish])),
        (flags::SPARKLE, NOTHING),
        (flags::SEE_THROUGH, NOTHING),
        (flags::SUGAR, NOTHING),
        (flags::NIGHT_GLOW, Effects::of(&[E::NightGlow])),
        (flags::BODY, NOTHING),
        (flags::STREAM, NOTHING),
    ]
};

// Every flag bit is in the table once.
const _: () = {
    let (mut seen, mut i) = (0u32, 0);
    while i < FLAGS.len() {
        assert!(FLAGS[i].0.is_power_of_two() && seen & FLAGS[i].0 == 0);
        seen |= FLAGS[i].0;
        i += 1;
    }
    assert!(seen == u32::MAX);
};

/// What each bit of the views word needs, where it holds marks (`MaterialRecord::pad`).
pub const VIEWS: [(u32, Effects); 7] = [
    (material::VIEWS_BREW, Effects::of(&[Effect::Brew])),
    // The vertex shader's.
    (material::VIEWS_SCROLL, Effects::NONE),
    (material::VIEWS_BLINK, Effects::of(&[Effect::Blink])),
    (material::VIEWS_LIP, Effects::of(&[Effect::Lip])),
    (material::VIEWS_GLOW_MAP, Effects::of(&[Effect::GlowMap])),
    (material::VIEWS_VOID, Effects::of(&[Effect::Void])),
    (material::VIEWS_VISTA, Effects::of(&[Effect::Vista])),
];

/// What a polygon's marks need, by the bits of its vertices' second word.
pub const MARKS: [(u32, Effects); 5 + CORNERED] = [
    // Its baked shade and its share.
    (0xFFFF, Effects::NONE),
    (crate::ground_blend::FLIP, Effects::NONE),
    (crate::pack::COVERAGE, Effects::of(&[Effect::Overlay])),
    (
        crate::ground_blend::COPY,
        Effects::of(&[Effect::GroundCopy]),
    ),
    (
        crate::asset::mesh::WEAR_OUTSIDE,
        Effects::of(&[Effect::Wear]),
    ),
    #[cfg(feature = "natural-edges")]
    (crate::asset::corners::MARK, Effects::of(&[Effect::Corner])),
];

/// What a surface of `kind` needs.
#[must_use]
pub const fn of_kind(kind: SurfaceKind) -> Effects {
    use SurfaceKind as K;
    match kind {
        K::Plain
        | K::Stone
        | K::Wood
        | K::Metal
        | K::Cloth
        | K::Earth
        | K::Foliage
        | K::Water
        | K::Snow
        | K::Ice
        | K::Mirror
        | K::PlainMirror => Effects::NONE,
        K::Molten => Effects::of(&[Effect::Molten]),
        // Molten rock's picture while it is not drawn live.
        K::Lava => Effects::of(&[Effect::Lava, Effect::Molten]),
        K::Ooze => Effects::of(&[Effect::Ooze]),
    }
}

/// What the table `rows` gives the bits of `word`; everything for a bit it does not know.
fn sorted(word: u32, rows: &[(u32, Effects)]) -> Effects {
    let (known, needs) = rows.iter().fold((0, Effects::NONE), |(known, needs), r| {
        let asked = word & r.0 != 0;
        (known | r.0, if asked { needs.and(r.1) } else { needs })
    });
    if word & !known == 0 {
        needs
    } else {
        Effects::ALL
    }
}

/// What a surface of material `m` needs of the object shader.
#[must_use]
pub fn needs(m: &MaterialRecord) -> Effects {
    let mut flagged = m.flags;
    if flagged & flags::PACKED_SURFACE != 0 {
        flagged &= !flags::HAS_OCCLUSION;
    }
    let kind = usize::try_from(m.kind)
        .ok()
        .and_then(|k| SurfaceKind::ALL.get(k))
        .map_or(Effects::ALL, |&k| of_kind(k));
    // An impostor's and a face's views word holds no marks; a body of water's, its type too.
    let views = if m.flags & (flags::IMPOSTOR | flags::FACE) != 0 {
        Effects::NONE
    } else if m.flags & flags::BODY != 0 {
        sorted(m.pad & !0xFF, &VIEWS)
    } else {
        sorted(m.pad, &VIEWS)
    };
    sorted(flagged, &FLAGS).and(kind).and(views)
}

/// What the marks of a polygon with vertices of second word `word` need.
#[must_use]
pub fn marks(word: u32) -> Effects {
    sorted(word, &MARKS)
}

/// How the scene's draws are sorted: each set of needs with its shader, its draws and the
/// triangles they have room for, the most drawn first. For choosing what a shader should hold.
#[must_use]
pub fn tally(
    scene: &crate::scene::Scene,
    materials: &crate::materials::MaterialTable,
) -> Vec<(ObjectShader, Effects, usize, u64)> {
    let mut by_needs = std::collections::HashMap::new();
    for b in scene.buckets().iter().filter(|b| b.draw.pipeline.faded()) {
        let all = materials.needs(b.draw.material).and(b.draw.marks);
        let sum: &mut (usize, u64) = by_needs.entry(all).or_default();
        sum.0 += 1;
        sum.1 += u64::from(b.capacity) * u64::from(b.draw.index_count / 3);
    }
    let mut out: Vec<_> = by_needs
        .into_iter()
        .map(|(n, (draws, room))| (ObjectShader::for_needs(n), n, draws, room))
        .collect();
    out.sort_by_key(|t| std::cmp::Reverse((t.3, t.2)));
    out
}
