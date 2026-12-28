//! Light vapour: dust and whirls without the march, on Enhanced and on Volumetric alike
//! ([`crate::effects::Method`]).
//!
//! Every body of dust and whirl is summed ([`crate::vapour`]) at a small fixed cost, outside a
//! crowd's budget ([`crate::crowding`]), and dust's grains and mottle are laid over each body at
//! the frame's own size, a card a body. `diagnose.txt`'s `dustsummed` sums dust as it was in a
//! crowd's stead, without the card. Its `dustcards` draws each ball of a body as its own card: a
//! pixel finds how thick its ball is along the view in closed form ([`run`]) and wears it by the
//! summed vapour's baked noise, and the ball is lit once, in the vertex stage; cards cost by how
//! much of the screen they fill. Where no vapour is summed (`marched`, order-independent
//! translucency) the march still draws them. `shaders/light_vapour.wgsl` draws both.

use crate::puffs;

/// The kinds summed whole; under `dustcards` each is drawn as cards by a pipeline of its own.
pub const KINDS: [u8; 2] = [puffs::DUST, puffs::VORTEX];

/// A ball's thickness along a view that passes `1 - a` (squared, over its reach) from its middle,
/// up to `v` along it from its nearest point: `(a - v^2)^2` summed (`light_run`).
#[must_use]
pub fn run(a: f32, v: f32) -> f32 {
    let v2 = v * v;
    v * (a * a - v2 * (a * 2.0 / 3.0 - v2 * 0.2))
}

/// How thick a ball is along a view `a` from its middle (as [`run`]) with the eye `eye` along it
/// and the wall `wall` past the eye, over its reach: none where the view misses it or the wall
/// stands before it.
#[must_use]
pub fn thickness(a: f32, eye: f32, wall: f32) -> f32 {
    if a <= 0.0 {
        return 0.0;
    }
    let h = a.sqrt();
    let (from, to) = (eye.max(-h), (eye + wall).min(h));
    if to <= from {
        0.0
    } else {
        run(a, to) - run(a, from)
    }
}
