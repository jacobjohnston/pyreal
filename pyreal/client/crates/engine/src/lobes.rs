//! Lobes: a body of snow drawn light, on every Effects Method but the original
//! ([`crate::effects`]).
//!
//! `shaders/lobes.wgsl` gathers a body's balls into three soft lobes up its height once a body,
//! with the sun's shadow and the lamps there, and a pixel crosses them in closed form with five
//! looks into the summed vapour's baked noise ([`crate::vapour`]): one card a body, no march and no
//! loop over its balls. Its flakes and glints ([`crate::rime`]) are drawn as before. Snow is never
//! marched nor held to a crowd's budget ([`crate::crowding`]); `marched` in `diagnose.txt`
//! ([`crate::diagnose`]), which bakes no noise, still marches it.

use crate::puffs;

/// Whether a kind is drawn by its light look.
#[must_use]
pub fn light(kind: u8) -> bool {
    kind == puffs::SNOW
}

/// Whether an emitter's kind stays retail's pictures on every method: a crystal cluster's cold
/// stars (0x020009DD), the one emitter [`puffs::steam_of`] reads as frost.
#[must_use]
pub fn pictured(kind: u8) -> bool {
    kind == puffs::FROST
}
