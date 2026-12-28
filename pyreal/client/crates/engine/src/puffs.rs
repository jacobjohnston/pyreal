//! Puffs: a body's billowing particles drawn as one volume in place of their cards.
//!
//! An emitter whose particles make up a body of vapour (an acid elemental's churning green cloud)
//! is classified by its sprite and how its particles behave ([`kind_of`]); its particles are
//! drawn as [`crate::particles::Look::Puff`]. Each live particle is a soft ball of the volume at
//! its place, as wide as its picture and as thick as its strength, so the volume follows the
//! body's parts as the emitters do. `shaders/puffs.wgsl` draws a card per ball and marches the
//! body's whole volume once per pixel, by the first of its balls the view crosses: churned and
//! carved by noise, lit by the sun, the sky and the lamps, glowing of itself, blended over what
//! is behind it. A glowing kind lights its surroundings through the creature's glow lamp
//! ([`crate::lamps::glows`]).

use glam::Vec3;
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::DataId;

use crate::asset::texture::TextureSource;
use crate::lamps::{decode, Tone};
use crate::particles::{is_light_sprite, Sprite};

/// Acid: a glowing green cloud, denser and brighter at its heart, that bubbles and drips.
pub const ACID: u8 = 0;
/// Steam: white vapour that rises and rolls, lit by what is round it.
pub const STEAM: u8 = 1;
/// Frost mist: cold air that sinks, faintly blue (or its picture's colour, a pillar's cyan).
pub const FROST: u8 = 2;
/// A creature's smoke (dark, grey or tinted, as its picture) and dust (sandy, grainy, whirling):
/// `shaders/smoke.wgsl` marches these.
pub const SMOKE: u8 = 3;
pub const DUST: u8 = 4;
/// Smoke drawn into a whirl (Dark Vapor's, a Shadow Vortex's): a disc about its emitter's axis,
/// its arms spiralling in to a dark eye.
pub const VORTEX: u8 = 5;
/// Snow and ice (a frost elemental's): a cold core, rime at its edges and ice-blue deep, streaked
/// by the snow whirling round it, with flakes and glints of its own ([`crate::rime`]).
pub const SNOW: u8 = 6;
/// A portal in the world ([`crate::gates`]): an opening onto a tunnel of its colour along its axis.
/// `shaders/gates.wgsl` draws it.
pub const GATE: u8 = 7;
/// A dungeon room's haze ([`haze_of`]): a soft glow of its picture's colour that fills the room,
/// drifting and churning slowly, adding its light and hiding little.
pub const HAZE: u8 = 8;
/// A vent's gas ([`gas_of`]): a cloud of its picture's colour blown out and swelling, laid over
/// what is behind it, lit by the room's lamps.
pub const GAS: u8 = 9;
/// A grate's fume ([`fume_of`]): a column of its picture's colour rising and thinning, self-lit as
/// retail draws it and warmest at its foot, laid over what is behind it.
pub const FUME: u8 = 10;
/// A swamp vent's wisps ([`wisp_of`]): thin threads of its picture's colour rising from the vent,
/// curling and breaking up as they go, glowing faintly as retail adds its pictures.
pub const WISP: u8 = 11;
/// A Shadow heritage's crown smoke ([`crown_of`]): thin dark threads rising from the head, curling
/// and thinning as they go, laid over what is behind them. `shaders/smoke.wgsl` marches it.
pub const CROWN: u8 = 12;
/// An acid spell's wake drawn light ([`crate::spell_acid`]): each puff a soft card of the acid
/// cloud's glowing green, summed along the view in closed form, not marched.
pub const WAKE: u8 = 13;
/// Each kind's name, by its number.
///
/// Each kind is marched by a pipeline of its own (`puffs.wgsl`'s `PUFF_ONLY`), the others' code left
/// out of it: the shader that holds every kind's code hangs Radeon cards. A room's haze and a frost
/// elemental's snow in it reset an integrated Radeon (Vega), and a grate's fume an RX 6800 the moment
/// it came into view (the Castle of Baron Nuvillus's grates). A portal marched by it took an Intel
/// Arc 140V 15 ms at 1920x1080, and under 1 ms alone.
pub const KIND_NAMES: [&str; 14] = [
    "acid", "steam", "frost", "smoke", "dust", "vortex", "snow", "portal", "haze", "gas", "fume",
    "wisp", "crown", "wake",
];

/// Every kind, by its number.
pub fn kinds() -> impl Iterator<Item = u8> {
    (0u8..).take(KIND_NAMES.len())
}

/// A ball's reach over its transform's scale (`puffs.wgsl`'s `PUFF_SIZE`).
pub const PUFF_SIZE: f32 = 0.85;
/// How much wider a snow ball is than its particle: the few small puffs of a frost elemental's
/// emitters make one body of snow, as retail's added pictures do.
pub const SNOW_REACH: f32 = 1.35;

/// An acid body's glow lamp: its intensity (the client's units) and how far it reaches, metres.
pub const ACID_GLOW_INTENSITY: f32 = 8.0;
pub const ACID_GLOW_FALLOFF: f32 = 6.0;

/// Whether an emitter makes an acid cloud: a strong green additive sprite (`green`, `additive`)
/// riding its body (`local`), born endlessly, a few at a time, each living a second or more and
/// swelling as it goes. A flame puff recoloured green (`flame`, a green brazier's fire) is not, nor
/// a picture of light (`light`, a rift's green ball, [`crate::glow::glow_of`]).
#[must_use]
#[allow(clippy::fn_params_excessive_bools)] // an emitter's facts, as each caller reads them
#[allow(clippy::too_many_arguments)]
pub fn is_acid(
    green: bool,
    additive: bool,
    flame: bool,
    light: bool,
    endless: bool,
    local: bool,
    scales: (f32, f32),
    lifespan: f64,
    max_particles: i32,
) -> bool {
    green
        && additive
        && !flame
        && !light
        && endless
        && local
        && max_particles >= 3
        && lifespan >= 1.0
        && scales.1 >= scales.0 * 1.4
}

/// The kind of puff an emitter of `sprite` makes, if its particles are drawn as a volume.
#[must_use]
pub fn kind_of(sprite: &Sprite, e: &pyreal_animation::data::ParticleEmitterInfo) -> Option<u8> {
    is_acid(
        sprite.tone.green,
        sprite.additive(),
        sprite.fire.is_some(),
        sprite.glow.is_some(),
        e.total_particles <= 0 && e.total_seconds <= 0.0,
        e.is_parent_local != 0,
        (e.start_scale, e.final_scale),
        e.lifespan,
        e.max_particles,
    )
    .then_some(ACID)
    .or_else(|| steam_of(sprite.tone, sprite.additive(), &Stream::of(e)))
    .or_else(|| haze_of(sprite.tone, sprite.additive(), sprite.half, e))
    .or_else(|| gas_of(sprite.tone, sprite.additive(), e))
    .or_else(|| fume_of(sprite.tone, sprite.additive(), sprite.colour, e))
    .or_else(|| wisp_of(sprite.tone, sprite.additive(), e))
}

/// The least a haze's picture grows to across, metres.
const HAZE_WIDEST: f32 = 8.0;
/// Which of a haze's puffs its volume keeps: one in this many ([`stride_reach`] grows them).
pub const HAZE_STRIDE: u32 = 3;

/// A room's haze: an endless stream of flat additive pictures, coloured, that neither rise nor
/// fall and swell from a speck to many metres across over seconds (the dungeons' purple, blue and
/// warm hazes, 0x0100192C to 0x01001931). `half` is its picture's half width a unit of scale.
#[must_use]
pub fn haze_of(
    tone: Tone,
    additive: bool,
    half: f32,
    e: &pyreal_animation::data::ParticleEmitterInfo,
) -> Option<u8> {
    use pyreal_animation::data::ParticleType;
    let still = matches!(
        e.particle_type,
        ParticleType::Still | ParticleType::LocalVelocity | ParticleType::GlobalVelocity
    );
    let rise = Stream::of(e).rise;
    (additive
        && tone.flat
        && !tone.grey
        && still
        && rise.abs() <= 0.05
        && e.total_particles <= 0
        && e.total_seconds <= 0.0
        && e.max_particles >= 10
        && e.lifespan >= 4.0
        && e.start_scale <= 0.5
        && e.final_scale * half * 2.0 >= HAZE_WIDEST)
        .then_some(HAZE)
}

/// A vent's gas: an endless stream of laid-over (not added) puffs of a green, rounded picture that
/// swell over a second and a half or more and do not fall (the dungeons' gas vents 0x02000AB3,
/// 0x02000AB4, 0x0200028D and their kin, all of picture 0x01000FF9).
#[must_use]
pub fn gas_of(
    tone: Tone,
    additive: bool,
    e: &pyreal_animation::data::ParticleEmitterInfo,
) -> Option<u8> {
    let s = Stream::of(e);
    let swells = s.final_scale >= s.start_scale * 1.4 && s.start_scale.max(s.final_scale) >= 0.8;
    (!additive
        && tone.green
        && !tone.flat
        && s.endless
        && !s.light
        && swells
        && s.lifespan >= 1.5
        && s.rise > -1.0
        && e.max_particles >= 4)
        .then_some(GAS)
}

/// The most of one gas emitter's puffs its volume keeps whole: a larger one keeps one in two.
const GAS_MOST: i32 = 12;

/// Which of a gas emitter's puffs its volume keeps: one in this many ([`stride_reach`] grows them).
#[must_use]
pub fn gas_stride(e: &pyreal_animation::data::ParticleEmitterInfo) -> u32 {
    if e.max_particles > GAS_MOST {
        2
    } else {
        1
    }
}

/// How fast (metres a second) a gas emitter's puffs must fall to pour down and pool.
const GAS_POOLS_UNDER: f32 = -0.05;

/// Whether a gas emitter's puffs are heavy gas that pours down and spreads low as it ages (a
/// vent's falling jet), not its rising haze or a pit's cloud.
#[must_use]
pub fn gas_pools(e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    Stream::of(e).rise < GAS_POOLS_UNDER
}

/// A grate's fume: an endless stream of laid-over (not added) puffs of a warm, dim picture, born
/// faint, that rise and swell as they fade (the floor grate 0x02000469's brown haze, emitter
/// 0x3200021C of picture 0x01001318). `colour` is its picture's linear mean.
#[must_use]
pub fn fume_of(
    tone: Tone,
    additive: bool,
    colour: Vec3,
    e: &pyreal_animation::data::ParticleEmitterInfo,
) -> Option<u8> {
    let s = Stream::of(e);
    let warm = colour.x >= colour.z * 2.0 && colour.max_element() < 0.4;
    (!additive
        && warm
        && !tone.grey
        && !tone.green
        && !tone.cool
        && s.endless
        && !s.light
        && s.rise >= 0.3
        && s.final_scale >= s.start_scale * 2.0
        && e.start_trans >= 0.5
        && (1.0..=4.0).contains(&s.lifespan)
        && e.max_particles >= 8)
        .then_some(FUME)
}

/// How much wider a fume's ball is than its particle, the least scale of one, and how far above
/// its particle it stands, metres.
pub const FUME_REACH: f32 = 1.1;
pub const FUME_LEAST: f32 = 0.4;
pub const FUME_LIFT: f32 = 0.12;

/// A swamp vent's wisps: an endless stream of faint added pictures, coloured, rising a metre a
/// second or so for a few seconds and swelling from a speck to metres across (the swamp vents
/// 0x02000584 to 0x02000586, emitters 0x320002D0 to 0x320002D2).
#[must_use]
pub fn wisp_of(
    tone: Tone,
    additive: bool,
    e: &pyreal_animation::data::ParticleEmitterInfo,
) -> Option<u8> {
    let s = Stream::of(e);
    (additive
        && !tone.grey
        && !tone.flat
        && s.endless
        && !s.light
        && s.rise >= 0.5
        && s.final_scale >= s.start_scale * 10.0
        && s.final_scale >= 3.0
        && e.start_trans >= 0.5
        && (3.0..=6.0).contains(&s.lifespan)
        && e.max_particles >= 8)
        .then_some(WISP)
}

/// How tall a vent's column of wisps stands over its mouth, metres, and how many balls hold it.
pub const WISP_HEIGHT: f32 = 3.6;
pub const WISP_BALLS: usize = 6;
/// A wisp ball's scale at the vent's mouth and at the column's top: thin at the mouth, spread
/// above.
const WISP_FOOT: f32 = 0.45;
const WISP_TOP: f32 = 2.2;
/// How far the wind leans the column's top, metres a unit of breeze.
const WISP_LEAN: f32 = 0.6;

/// The balls of a vent's column of wisps standing on `foot`, leant by `wind`: each one's centre,
/// scale and height up the column (0 at the mouth, 1 at the top). Retail's few puffs come one
/// in three seconds; the column stands whole, and its threads rise through it in the shader.
#[must_use]
pub fn wisp_column(foot: Vec3, wind: Vec3) -> [(Vec3, f32, f32); WISP_BALLS] {
    std::array::from_fn(|k| {
        #[allow(clippy::cast_precision_loss)] // a few
        let u = (k as f32 + 0.5) / WISP_BALLS as f32;
        let lean = Vec3::new(wind.x, wind.y, 0.0) * WISP_LEAN * u * u;
        (
            foot + Vec3::Z * (u * WISP_HEIGHT) + lean,
            WISP_FOOT + (WISP_TOP - WISP_FOOT) * u,
            u,
        )
    })
}

/// The volume a placed object's emitter of picture `gfx` makes, if any, as [`kind_of`] reads its
/// sprite: steam, frost, snow, haze, gas, fume or wisps.
#[must_use]
pub fn placed_kind(
    store: &RetailDatStore,
    gfx: DataId,
    e: &pyreal_animation::data::ParticleEmitterInfo,
) -> Option<u8> {
    if crate::surge::is_picture(gfx.0) {
        return None;
    }
    let g = decode::<pyreal_assets::GfxObj>(store, DbType::GfxObj, gfx)?;
    let additive = g.surfaces.iter().any(|s| {
        decode::<pyreal_assets::Surface>(store, DbType::Surface, *s)
            .is_some_and(|s| s.surface_type & 0x1_0000 != 0)
    });
    let tone = crate::lamps::tone(store, gfx);
    steam_of(tone, additive, &Stream::of(e))
        .or_else(|| haze_of(tone, additive, picture_half(store, gfx), e))
        .or_else(|| gas_of(tone, additive, e))
        .or_else(|| fume_of(tone, additive, picture(store, gfx).1, e))
        .or_else(|| wisp_of(tone, additive, e))
}

/// The steam picture's half width (0x01000FC3's), metres a unit of scale, which the shader's
/// balls are sized for: other pictures' balls are as much wider or narrower as they are.
pub const STEAM_HALF: f32 = 0.72;

/// Picture `gfx`'s half width, metres a unit of scale ([`STEAM_HALF`] when it will not read).
#[must_use]
pub fn picture_half(store: &pyreal_dat::RetailDatStore, gfx: pyreal_primitives::DataId) -> f32 {
    let Some(g) =
        crate::lamps::decode::<pyreal_assets::GfxObj>(store, pyreal_dat::DbType::GfxObj, gfx)
    else {
        return STEAM_HALF;
    };
    let (lo, hi) = g
        .vertex_array
        .vertices
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), v| {
            let p = v.position;
            (lo.min(p.x.min(p.y).min(p.z)), hi.max(p.x.max(p.y).max(p.z)))
        });
    if hi > lo {
        (hi - lo) * 0.5
    } else {
        STEAM_HALF
    }
}

/// The share of a steam puff's life it takes to swell into being, and to fade before it dies.
const STEAM_SWELL: [f32; 2] = [0.15, 0.12];

/// How much of a steam puff its volume holds at `age` (0 to 1 of its life): none at its birth or
/// its death, so a puff born whole (a golem's, a pillar's) does not appear or vanish in a frame.
#[must_use]
pub fn swell(age: f32) -> f32 {
    let s = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    s(age / STEAM_SWELL[0]) * s((1.0 - age) / STEAM_SWELL[1])
}

/// What steam is told by of an emitter (the dats' and the animation's emitters alike).
#[derive(Debug, Clone, Copy)]
pub struct Stream {
    /// It never stops.
    pub endless: bool,
    pub lifespan: f64,
    pub start_scale: f32,
    pub final_scale: f32,
    /// One steady sprite standing for a light ([`is_light_sprite`]).
    pub light: bool,
    /// How fast its particles rise (falling below 0).
    pub rise: f32,
}

impl Stream {
    #[must_use]
    pub fn of(e: &pyreal_animation::data::ParticleEmitterInfo) -> Self {
        Self {
            endless: e.total_particles <= 0 && e.total_seconds <= 0.0,
            lifespan: e.lifespan,
            start_scale: e.start_scale,
            final_scale: e.final_scale,
            light: is_light_sprite(e),
            rise: rise(
                e.particle_type,
                [e.a.z * e.max_a, e.b.z * e.max_b, e.c.z * e.max_c],
            ),
        }
    }
}

/// How fast an emitter's particles rise from its `a`, `b` and `c` (each times its most), as the
/// emitter moves them: a velocity type moves by `a` alone, a parabolic one by `a` and `b` (its `c`
/// turns it), a swarm's `b` and `c` only swing it about its path, and a still one never moves.
#[must_use]
pub fn rise(ty: pyreal_animation::data::ParticleType, [a, b, c]: [f32; 3]) -> f32 {
    use pyreal_animation::data::ParticleType;
    match ty {
        ParticleType::Unknown | ParticleType::Still => 0.0,
        ParticleType::Swarm | ParticleType::LocalVelocity | ParticleType::GlobalVelocity => a,
        ParticleType::ParabolicLvga
        | ParticleType::ParabolicLvgagr
        | ParticleType::ParabolicLvla
        | ParticleType::ParabolicLvlalr
        | ParticleType::ParabolicGvga
        | ParticleType::ParabolicGvgagr => a + b,
        _ => a + b + c,
    }
}

/// Steam, frost mist and snow: an endless stream of soft additive puffs, white or cold, that swell
/// over a second or more. A white puff that sinks is a frost elemental's snow; one that rises,
/// vapour. A cold one only from a big puff (a pillar of frost's mist), since small cold ones are a
/// spirit's flames, a grey one too (the Emissary of Asheron's glow, 0x0100205C). White puffs half
/// a metre across are a pool's wisps; cold ones must be larger.
#[must_use]
pub fn steam_of(tone: Tone, additive: bool, e: &Stream) -> Option<u8> {
    let least = if tone.cool { 0.8 } else { 0.5 };
    let swells = e.final_scale >= e.start_scale * 1.4 && e.start_scale.max(e.final_scale) >= least;
    let cloud = if tone.cool {
        e.start_scale >= 2.0
    } else {
        tone.grey
    };
    if !additive || tone.flat || !e.endless || e.lifespan < 1.5 || !swells || !cloud || e.light {
        return None;
    }
    Some(if tone.cool {
        FROST
    } else if e.rise < 0.0 {
        SNOW
    } else {
        STEAM
    })
}

/// The part retail gives a body where nothing is drawn.
const NO_PART: DataId = DataId(0x0100_01EC);

/// Whether `driver` has a solid body under what its emitters draw (a Glacial Knight's), whose snow
/// ([`SNOW`]) is drawn as retail's pictures: a volume would hide the body. An elemental's one part
/// is its vapour's.
#[must_use]
pub fn solid_body(driver: &pyreal_animation::MotionDriver) -> bool {
    let parts = &driver.part_array.parts;
    parts.iter().filter(|p| p.gfxobj_id != NO_PART).count() > 1
}

/// What a placed vent's steam puffs' alpha is multiplied by: retail's opacity at their most. A
/// vent's puffs born three quarters clear make a veil half as thick (a ball's strength is the root
/// of its alpha), a creature's born whole a body.
#[must_use]
pub fn vent_strength(e: &pyreal_animation::data::ParticleEmitterInfo) -> f32 {
    (1.0 - e.start_trans.min(e.final_trans)).clamp(0.0, 1.0)
}

/// How fast a placed steam emitter's puffs rise at the least to be a jet (a geyser's), metres a
/// second.
pub const JET_RISE: f32 = 4.0;
/// How thick a jet's puff is beside a vent's of the same strength once it has spread: a veil the
/// light passes, its churn and shape a vent's (`puffs.wgsl` reads it from a ball's empty entry).
pub const JET_SHARE: f32 = 0.2;
/// The share of a jet puff's life over which it thins to [`JET_SHARE`]: whole at the vent, as
/// retail's are born.
const JET_THINS: f32 = 0.4;
/// The share of a jet puff's life it takes to swell into being: born small at the vent, it shows
/// at once, as retail's do.
const JET_SWELL: f32 = 0.02;

/// The largest a pool's steam puffs grow, scale: smaller than any vent's.
pub const POOL_LARGEST: f32 = 0.8;
/// How much wider a pool wisp's ball is than a vent's of its scale: as wide as retail's picture
/// shows, past the shader's thinning of small balls.
pub const POOL_REACH: f32 = 1.6;

/// Whether a placed steam emitter is a pool's wisps (0x0200086B's): small puffs that rise from it
/// whole and fade, shown from their birth as retail's are.
#[must_use]
pub fn is_pool(e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    !is_jet(e) && e.start_scale.max(e.final_scale) < POOL_LARGEST
}

/// Whether a placed steam emitter is a jet: its puffs thrown up fast from its foot (retail's
/// explode type), a geyser's.
#[must_use]
pub fn is_jet(e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    e.particle_type == pyreal_animation::data::ParticleType::Explode
        && Stream::of(e).rise >= JET_RISE
}

/// How thick a jet puff is beside its strength at `age` (0 to 1 of its life): whole at the vent,
/// a veil as it spreads.
#[must_use]
pub fn jet_share(age: f32) -> f32 {
    JET_SHARE + (1.0 - JET_SHARE) * (1.0 - ease(age / JET_THINS))
}

/// Whether a jet's host's emitter is its spray: an endless stream of the grey additive puffs
/// round its foot, which rise slowly or not at all (retail's flat pictures), drawn in its volume.
#[must_use]
pub fn is_spray(
    tone: Tone,
    additive: bool,
    e: &pyreal_animation::data::ParticleEmitterInfo,
) -> bool {
    tone.grey
        && additive
        && !tone.flat
        && e.total_particles <= 0
        && e.total_seconds <= 0.0
        && e.max_particles >= 4
        && e.lifespan >= 1.5
        && !is_jet(e)
}

/// How much stronger a jet's spray is than its pictures' opacity: retail's overlap, added, in a
/// bank round its foot.
pub const SPRAY_STRENGTH: f32 = 1.2;
/// How thick a jet's spray is beside its strength: shaped as a vent's, a veil.
pub const SPRAY_SHARE: f32 = 0.3;
/// How much wider a jet's ball is than a vent's of its scale: as wide as retail's picture shows.
pub const JET_REACH: f32 = 1.3;

/// A placed steam puff's alpha as the volume takes it from retail's opacity `alpha`, `age`
/// through its life: a vent's is [`vent_strength`] and [`swell`] as any steam's; a pool's wisp's
/// shows from its birth; a jet's spray
/// its own opacity, swelled; a jet's shows as soon as it is born and falls as the square of
/// retail's, so its stem is whole and its spreading top frays.
#[must_use]
pub fn placed_alpha(
    e: &pyreal_animation::data::ParticleEmitterInfo,
    alpha: f32,
    age: f32,
    spray: bool,
) -> f32 {
    if spray {
        return (alpha * SPRAY_STRENGTH).min(1.0) * swell(age);
    }
    if is_pool(e) {
        return alpha
            * vent_strength(e)
            * ease(age / JET_SWELL)
            * ease((1.0 - age) / STEAM_SWELL[1]);
    }
    if !is_jet(e) {
        return alpha * vent_strength(e) * swell(age);
    }
    alpha * alpha * ease(age / JET_SWELL) * ease((1.0 - age) / STEAM_SWELL[1])
}

/// Smoothstep over 0 to 1.
fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The least reach (metres) of a creature's puff drawn as smoke or dust, at its largest.
const SMOKE_LEAST: f32 = 0.5;
/// The brightest a smoke's picture is (its visible texels' linear mean): brighter is steam's.
const SMOKE_BRIGHTEST: f32 = 0.35;

/// The smoke or dust a creature's emitter makes, if any: a standing stream of four or more large
/// puffs, laid over (not added), in a dark or grey colour (smoke) or a dusty one (dust). Asked of
/// bodies only, so a chimney's smoke stays its own.
#[must_use]
pub fn smoke_of(sprite: &Sprite, e: &pyreal_animation::data::ParticleEmitterInfo) -> Option<u8> {
    if let Some(k) = crown_of(sprite.additive(), sprite.colour, sprite.size, e) {
        return Some(k);
    }
    let big = e.start_scale.max(e.final_scale) * sprite.size;
    if sprite.additive()
        || e.total_particles > 0
        || e.total_seconds > 0.0
        || e.max_particles < 4
        || big < SMOKE_LEAST
    {
        return None;
    }
    let c = sprite.colour;
    let (max, min) = (c.max_element(), c.min_element());
    let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
    let warm = c.x >= c.y && c.y >= c.z;
    let green = c.y > c.x && c.y > c.z;
    if warm && sat >= 0.3 && max > 0.1 {
        Some(DUST)
    } else if max <= SMOKE_BRIGHTEST && ((sat < 0.7 && !green) || max < 0.05) {
        Some(if is_vortex(e) { VORTEX } else { SMOKE })
    } else {
        None
    }
}

/// A Shadow heritage's crown smoke: an endless stream riding a body's part of twenty or more small,
/// dark, laid-over puffs that rise for a second or two, shrinking and fading as they go (the Umbraen
/// and Penumbraen heads' emitters 0x320009CE and 0x320009CF, picture 0x010043E5, and the other
/// Shadow bodies' black 0x320009CB and 0x320009CC, picture 0x010043E4). `colour` is its picture's
/// linear mean and `size` its half width a unit of scale.
#[must_use]
pub fn crown_of(
    additive: bool,
    colour: Vec3,
    size: f32,
    e: &pyreal_animation::data::ParticleEmitterInfo,
) -> Option<u8> {
    let s = Stream::of(e);
    let (max, min) = (colour.max_element(), colour.min_element());
    let grey = max <= SMOKE_BRIGHTEST && (max - min) <= 0.3 * max.max(1e-4);
    (!additive
        && grey
        && s.endless
        && !s.light
        && e.is_parent_local != 0
        && s.rise > 0.1
        && s.final_scale < s.start_scale * 0.5
        && e.final_trans > e.start_trans
        && s.lifespan <= 2.0
        && s.start_scale * size < SMOKE_LEAST
        && e.max_particles >= 20)
        .then_some(CROWN)
}

/// A crown smoke ball's reach over its puff's half width at its birth, at its birth and at its
/// death: it spreads as it rises, where retail's picture shrinks.
const CROWN_FOOT: f32 = 0.9;
const CROWN_TOP: f32 = 1.4;
/// The share of a crown puff's life it takes to come in at the head.
const CROWN_BIRTH: f32 = 0.08;

/// A crown smoke ball at `age` (0 to 1 of its life) of a puff `half` metres across at its birth
/// (its half width): its reach, metres, and how much of its retail strength it keeps (none at its
/// birth, so a ball does not appear in a frame).
#[must_use]
pub fn crown_ball(half: f32, age: f32) -> (f32, f32) {
    let age = age.clamp(0.0, 1.0);
    (
        half * (CROWN_FOOT + (CROWN_TOP - CROWN_FOOT) * age),
        ease(age / CROWN_BIRTH),
    )
}

/// Whether a smoke emitter's puffs are drawn into a whirl: each turning about its emitter
/// (retail's turning type) while it shrinks to a fraction of its birth size and darkens.
#[must_use]
pub fn is_vortex(e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    e.particle_type == pyreal_animation::data::ParticleType::ParabolicLvlalr
        && e.final_scale < e.start_scale * 0.3
        && e.final_trans < e.start_trans
}

/// The most of one smoke emitter's puffs drawn: a larger emitter's are thinned to a share kept for
/// each puff's whole life, chosen by its own seed, each grown to hold their volume.
const SMOKE_EMITTER_MOST: i32 = 20;

/// Which of an emitter's puffs smoke keeps: one in this many.
#[must_use]
pub fn stride(e: &pyreal_animation::data::ParticleEmitterInfo) -> u32 {
    u32::try_from((e.max_particles + SMOKE_EMITTER_MOST - 1) / SMOKE_EMITTER_MOST)
        .unwrap_or(1)
        .max(1)
}

/// How much larger a kept puff is drawn, so the thinned ones' volume is held.
#[must_use]
pub fn stride_reach(stride: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)] // a few
    pyreal_primitives::num::math::powf(stride as f32, 1.0 / 3.0)
}

/// The share of a smoke puff's life it takes to swell into being, and to fade before it dies:
/// slower than steam's, as a creature's smoke is born large and dark.
const SMOKE_SWELL: [f32; 2] = [0.35, 0.15];

/// How much of a smoke puff is drawn at `age` (0 to 1 of its life): none at its birth or its
/// death, so a puff born whole does not appear in a frame.
#[must_use]
pub fn smoke_swell(age: f32) -> f32 {
    let s = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    s(age / SMOKE_SWELL[0]) * s((1.0 - age) / SMOKE_SWELL[1])
}

/// A picture's half width (metres a unit of scale), the linear mean colour of its texels that
/// show, and whether it is slender (three times as long as it is wide: a bolt's).
#[must_use]
pub fn picture(store: &RetailDatStore, gid: DataId) -> (f32, Vec3, bool) {
    let Some(gfx) = decode::<pyreal_assets::GfxObj>(store, DbType::GfxObj, gid) else {
        return (0.5, Vec3::ZERO, false);
    };
    let (wide, long) = gfx
        .vertex_array
        .vertices
        .iter()
        .fold((0.0f32, 0.0f32), |(w, l), v| {
            (w.max(v.position.x.abs()), l.max(v.position.z.abs()))
        });
    let src = TextureSource::new(store);
    let (mut sum, mut n) = (Vec3::ZERO, 0.0);
    for s in &gfx.surfaces {
        let Some(surf) = decode::<pyreal_assets::Surface>(store, DbType::Surface, *s) else {
            continue;
        };
        let c = surf.orig_texture_id.and_then(|t| {
            src.average_dressed(t, true, None)
                .or_else(|_| src.average_linear(t))
                .ok()
        });
        if let Some(c) = c {
            sum += Vec3::from(c);
            n += 1.0;
        }
    }
    (
        wide.max(long).max(0.05),
        sum / f32::max(n, 1.0),
        long >= 3.0 * wide && long > 0.0,
    )
}

/// A smoke puff's colour as the GPU reads it: its picture's mean, gamma 2.2, 5:6:5.
#[must_use]
pub fn tint_bits(c: Vec3) -> u32 {
    let f = |v: f32, most: f32| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to `most`
        let q = (pyreal_primitives::num::math::powf(v.clamp(0.0, 1.0), 1.0 / 2.2) * most).round()
            as u32;
        q
    };
    f(c.x, 31.0) << 11 | f(c.y, 63.0) << 5 | f(c.z, 31.0)
}

/// How many vapour bodies at most are marched at half size a frame, each in its own slot of
/// [`half_size`]'s picture, half the frame's size, in rows of [`HALF_COLUMNS`].
pub const HALF_BODIES: usize = 8;
pub const HALF_COLUMNS: u32 = 4;
/// The least share of the screen a body's balls cover (the rectangle round them) for it to be
/// marched at half size: past it its march costs most.
pub const HALF_FROM: f32 = 1.0 / 16.0;
/// The fewest pixels of the frame (3840x2160's half) at which big bodies are marched at half size:
/// below it a full march costs little and a half one would show.
pub const HALF_PIXELS: u32 = 3840 * 2160 / 2;
/// Where a body marched at half size marks its run's word: its slot, one more ([`half_bodies`]).
pub const HALF_SHIFT: u32 = 28;
/// An octagon's corners out over the circle it holds (`puffs.wgsl`'s `PUFF_OUTLINE_WIDEN`).
pub const OUTLINE_WIDEN: f32 = 1.082_392_2;

/// Whether a kind of vapour may be marched at half size: soft vapour (steam, frost mist, haze, gas
/// and fume) and smoke, not acid's bubbles and drips, snow's grain, a vent's thin wisps, dust's
/// grains, a whirl's rim or a portal.
#[must_use]
pub fn halves(kind: u8) -> bool {
    matches!(kind, STEAM | FROST | HAZE | GAS | FUME | SMOKE)
}

/// The size of the picture the half-size bodies are marched into, for a frame `width` by `height`:
/// [`HALF_BODIES`] slots in rows of [`HALF_COLUMNS`], each half the frame's size rounded up.
#[must_use]
pub fn half_size(width: u32, height: u32) -> (u32, u32) {
    #[allow(clippy::cast_possible_truncation)] // a few
    let rows = (HALF_BODIES as u32).div_ceil(HALF_COLUMNS);
    (
        width.div_ceil(2).max(1) * HALF_COLUMNS,
        height.div_ceil(2).max(1) * rows,
    )
}

/// Where slot `slot` of [`half_size`]'s picture starts for a frame `width` by `height`, pixels.
#[must_use]
pub fn half_slot(width: u32, height: u32, slot: u32) -> (u32, u32) {
    let (w, h) = (width.div_ceil(2).max(1), height.div_ceil(2).max(1));
    (w * (slot % HALF_COLUMNS), h * (slot / HALF_COLUMNS))
}

/// The share of the screen (0 to 1) the rectangle round balls `balls` (centres and reaches) covers,
/// seen from `eye` through `view_proj`, as `puffs.wgsl`'s `puff_bounds` draws it: each ball by its
/// outline (none wholly behind the eye); all of it when the eye is in one or an outline reaches
/// from in front of the eye to behind it.
#[must_use]
pub fn screen_share(balls: &[(Vec3, f32)], eye: Vec3, view_proj: glam::Mat4) -> f32 {
    let (mut lo, mut hi) = (glam::Vec2::splat(1e9), glam::Vec2::splat(-1e9));
    for &(at, r) in balls.iter().filter(|(_, r)| *r > 0.0) {
        let to = at - eye;
        let d2 = to.length_squared();
        if d2 <= r * r * 1.0001 {
            return 1.0;
        }
        let d = d2.sqrt();
        let n = to / d;
        let centre = at - n * (r * r / d);
        let rho = r * (1.0 - r * r / d2).sqrt() * OUTLINE_WIDEN;
        use pyreal_primitives::num::math;
        let side = if n.z.abs() > 0.9 { Vec3::X } else { Vec3::Z };
        let across = n.cross(side).normalize();
        let up = n.cross(across);
        let corners: Vec<glam::Vec4> = (0..8u8)
            .map(|c| {
                let a = f32::from(c) * std::f32::consts::FRAC_PI_4;
                view_proj
                    * (centre + (across * math::cosf(a) + up * math::sinf(a)) * rho).extend(1.0)
            })
            .collect();
        if corners.iter().all(|h| h.w <= 0.0) {
            continue;
        }
        for h in corners {
            if h.w <= 0.05 {
                return 1.0;
            }
            let q = glam::Vec2::new(h.x, h.y) / h.w;
            lo = lo.min(q);
            hi = hi.max(q);
        }
    }
    let (lo, hi) = (lo.max(glam::Vec2::NEG_ONE), hi.min(glam::Vec2::ONE));
    if hi.x <= lo.x || hi.y <= lo.y {
        return 0.0;
    }
    (hi.x - lo.x) * (hi.y - lo.y) / 4.0
}

/// Which of the vapour bodies `bodies` (each its kind and its balls' centres and reaches) are marched
/// at half size, seen from `eye` through `view_proj` in a frame of `pixels`: those whose balls cover
/// [`HALF_FROM`] of the screen or more ([`screen_share`]), the largest first, at most
/// [`HALF_BODIES`]. Each is its index in `bodies` and the quarter it is marched into.
#[must_use]
pub fn half_bodies(
    bodies: &[(u8, Vec<(Vec3, f32)>)],
    eye: Vec3,
    view_proj: glam::Mat4,
    pixels: u32,
) -> Vec<(usize, u32)> {
    if pixels < HALF_PIXELS {
        return Vec::new();
    }
    let mut wide: Vec<(usize, f32)> = bodies
        .iter()
        .enumerate()
        .filter(|(_, (kind, _))| halves(*kind))
        .map(|(k, (_, balls))| (k, screen_share(balls, eye, view_proj)))
        .filter(|&(_, share)| share >= HALF_FROM)
        .collect();
    wide.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    wide.into_iter()
        .take(HALF_BODIES)
        .zip(0u32..)
        .map(|((k, _), quarter)| (k, quarter))
        .collect()
}

/// Whether a look's volume is drawn once for a setup placed more than once in one place, laid over
/// itself for each copy ([`crate::particles::twin_key`]): the volumes `puffs.wgsl` marches, not
/// smoke's, dust's, a whirl's, a crown's or a portal's.
#[must_use]
pub fn copies_laid(look: crate::particles::Look) -> bool {
    matches!(look, crate::particles::Look::Puff(k) if !matches!(k, SMOKE | DUST | VORTEX | GATE | CROWN))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_green_flame_is_no_acid_cloud() {
        let cloud = |flame| is_acid(true, true, flame, false, true, true, (0.1, 3.5), 4.0, 32);
        assert!(cloud(false), "an acid elemental's churning cloud");
        assert!(!cloud(true), "a green brazier's flame puffs");
    }

    #[test]
    fn a_green_ball_of_light_is_no_acid_cloud() {
        let cloud = |light| is_acid(true, true, false, light, true, true, (0.1, 5.0), 1.5, 15);
        assert!(cloud(false), "an acid elemental's churning cloud");
        assert!(!cloud(true), "a rift's green ball");
    }
}
