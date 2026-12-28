//! Fogs: a body of haze, gas or fume drawn as one closed-form cloud, and a swamp vent's wisps as
//! one column. The enhanced look beside the sum ([`crate::vapour`]) and the march
//! ([`crate::puffs`]).
//!
//! `shaders/fogs.wgsl` fits a body's balls by one cloud as heavy as they are together ([`fit`]),
//! draws a card round it, and crosses it in closed form a pixel, worn by a look or two into the
//! baked noise and lit by its body's one light: no march and no loop over balls a pixel. Haze
//! and fume are drawn so on every method that draws vapour ([`RETIRED`]), gas and wisps where the
//! method keeps no sum or march ([`drawn`]); a pipeline a kind, and not under order-independent
//! translucency.

use glam::Vec3;

use crate::effects::Method;
use crate::puffs;

/// The kinds drawn so.
pub const KINDS: [u8; 4] = [puffs::HAZE, puffs::GAS, puffs::FUME, puffs::WISP];

/// Whether `kind` is among [`KINDS`].
#[must_use]
pub fn light(kind: u8) -> bool {
    KINDS.contains(&kind)
}

/// The kinds whose sum and march are retired: fogs on every method.
pub const RETIRED: [u8; 2] = [puffs::HAZE, puffs::FUME];

/// Whether `method` draws `kind` as fogs: the retired kinds always, the others where the method
/// keeps no sum or march, and all of [`KINDS`] where `forced`.
#[must_use]
pub fn drawn_by(kind: u8, method: Method, forced: bool) -> bool {
    light(kind) && (forced || RETIRED.contains(&kind) || !method.marched())
}

/// [`drawn_by`], forced where `diagnose.txt` says `fogs`.
#[must_use]
pub fn drawn(kind: u8, method: Method) -> bool {
    drawn_by(kind, method, crate::diagnose::get().fogs)
}

/// A ball of a body: its middle, its spread across and up, and how thick it is a metre there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ball {
    pub middle: Vec3,
    pub across: f32,
    pub up: f32,
    pub thick: f32,
}

/// How heavy a ball is, over a constant every ball shares.
#[must_use]
pub fn mass(b: &Ball) -> f32 {
    b.thick * b.across * b.across * b.up
}

/// The one cloud standing for `balls` (`fogs.wgsl`'s `fog_of`): at their middle by weight, spread
/// as they and their own spreads are, and as heavy as all of them. None without weight.
#[must_use]
pub fn fit(balls: &[Ball]) -> Option<Ball> {
    let total: f32 = balls.iter().map(mass).sum();
    if total <= 1e-9 {
        return None;
    }
    let middle = balls.iter().map(|b| b.middle * mass(b)).sum::<Vec3>() / total;
    let (mut wide, mut high) = (0.0, 0.0);
    for b in balls {
        let d = b.middle - middle;
        wide += (d.truncate().length_squared() * 0.5 + b.across * b.across) * mass(b);
        high += (d.z * d.z + b.up * b.up) * mass(b);
    }
    let across = (wide / total).max(1e-4).sqrt();
    let up = (high / total).max(1e-4).sqrt();
    Some(Ball {
        middle,
        across,
        up,
        thick: total / (across * across * up),
    })
}
