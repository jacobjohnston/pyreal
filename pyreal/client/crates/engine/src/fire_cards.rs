//! Bodies of fire as cards: the look of [`crate::body_fire`] that marches through nothing, drawn
//! for every body on Enhanced and for all but a few figures close by on Volumetric
//! ([`crate::effects::Method`], [`march`]).
//!
//! The march finds a body's fire along each pixel's view, 36 steps through up to 24 cones. Here
//! each cone is one card through its axis, turned to the eye (`fire_cards.wgsl`): a pixel finds
//! the cone's section in closed form and tears it with two looks into the vapour's baked noise
//! ([`crate::vapour::noise`]). The records are the march's own ([`crate::body_fire::frame_by`]):
//! a point carries how many records back its body's is and its share of the light where its
//! body's cones overlap ([`shares`]), in bits the march does not read. The lamps are the march's.
//! `firecards` in `diagnose.txt` ([`crate::diagnose`]) draws every body as cards on any method.

use crate::body_fire::{BodyFire, FirePoint, TRAIL};
use crate::flames::{Flame, FlameKind};

/// A hearth's sparks, a quad each after its own card (`fire_cards.wgsl`'s `FIRE_CARD_SPARKS`).
pub const SPARKS: u32 = 18;

/// A body's record's `object` when it is drawn as cards: a mark for [`first`], never drawn from.
pub const CARDS: u32 = u32::MAX;
/// The most bodies marched on Volumetric, and how far from the eye one is, metres.
pub const MARCHED: usize = 3;
pub const MARCH_WITHIN: f32 = 6.0;
/// The fewest parts a figure's flames ride.
const FIGURE_PARTS: usize = 6;

/// How many bodies of fire `method` marches: the nearest figures on Volumetric, none otherwise.
#[must_use]
pub fn march(method: crate::effects::Method) -> usize {
    if method.marched() && !crate::diagnose::get().fire_cards {
        MARCHED
    } else {
        0
    }
}

/// Whether `f` is a creature's whole burning figure, flames on many of its parts, which the
/// march merges into one body: not a hearth, a wreath, a whirling pillar, a wisp or a tongue.
#[must_use]
pub fn figure(f: &BodyFire) -> bool {
    if f.hearth.is_some() || f.object != 0 || f.spin != 0.0 {
        return false;
    }
    let mut parts: Vec<u32> = f.points.iter().map(|p| p.part).collect();
    parts.retain(|p| *p != TRAIL);
    parts.sort_unstable();
    parts.dedup();
    parts.len() >= FIGURE_PARTS
}

/// Where the records of the bodies drawn as cards start in a frame's `flames`: they follow the
/// flames on cards and the marched bodies.
#[must_use]
pub fn first(flames: &[Flame]) -> usize {
    flames
        .iter()
        .position(|f| {
            f.object == CARDS
                && matches!(
                    f.kind,
                    FlameKind::Body | FlameKind::Hearth | FlameKind::Wreath
                )
        })
        .unwrap_or(flames.len())
}

/// Each of a body's `points`' share of its light: cards add where the march merges, so a cone
/// gives less the more of it the others cover. A trail's length gives all of its own.
#[must_use]
pub fn shares(points: &[FirePoint]) -> Vec<f32> {
    points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if p.part == TRAIL {
                return 1.0;
            }
            let covered: f32 = points
                .iter()
                .enumerate()
                .filter(|(j, o)| *j != i && o.part != TRAIL)
                .map(|(_, o)| cover(p, o))
                .sum();
            1.0 / (1.0 + covered).sqrt()
        })
        .collect()
}

/// How much of cone `p` cone `o` covers, 0 to 1: how far their axes are apart against their
/// widths, times the share of `p`'s height `o` stands beside.
fn cover(p: &FirePoint, o: &FirePoint) -> f32 {
    let apart = (p.at - o.at).truncate().length();
    let across = (1.0 - apart / (p.radius + o.radius).max(1e-4)).clamp(0.0, 1.0);
    let beside = (p.at.z + p.height).min(o.at.z + o.height) - p.at.z.max(o.at.z);
    across * (beside / p.height.max(1e-4)).clamp(0.0, 1.0)
}

/// A share as a record's sixteen bits.
#[must_use]
pub fn share_bits(share: f32) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 65535
    {
        (share.clamp(0.0, 1.0) * 65535.0).round() as u32
    }
}
