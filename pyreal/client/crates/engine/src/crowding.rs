//! A crowd's volumes held to a budget: past it the farther bodies of dust, whirls and snow are
//! drawn with the soft vapour, summed at one small cost ([`crate::vapour`]), in place of marched
//! one by one.
//!
//! Under the budget nothing changes. A body goes from one drawing to the other over
//! [`EASE_SECONDS`], both drawn meanwhile, so none pops.

use std::collections::HashMap;

use crate::puffs;

/// How much of the screen's area marched bodies may cover between them, as dust counts it. A
/// screenful of dust takes about 20 ms where a frame takes 17 without it.
pub const BUDGET: f32 = 0.3;
/// The fewest marched bodies that make a crowd: one or two are always drawn whole.
pub const CROWD: usize = 3;
/// How long a body takes from one drawing to the other, seconds.
pub const EASE_SECONDS: f64 = 0.6;
/// How much cheaper and nearer a body drawn whole counts than one that is not, so a body at the
/// budget's edge stays as it is.
const HOLD: f32 = 0.8;

/// What a screenful of `kind` costs beside a screenful of dust, for the kinds the summed pass can
/// stand in for; `None` for the rest.
#[must_use]
pub fn weight(kind: u8) -> Option<f32> {
    match kind {
        puffs::DUST => Some(1.0),
        puffs::VORTEX => Some(0.75),
        puffs::SNOW => Some(1.75),
        _ => None,
    }
}

/// What a ball's opacity is multiplied by so its volume is `share` as strong: snow is as strong as
/// its opacity's 0.3rd power (`puff_weight`).
#[must_use]
pub fn fade(kind: u8, share: f32) -> f32 {
    if kind == puffs::SNOW {
        pyreal_primitives::num::math::powf(share, 1.0 / 0.3)
    } else {
        share
    }
}

/// A marched body this frame: who it is, its cost (its share of the screen by [`weight`]) and how
/// far it is, metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub key: u64,
    pub cost: f32,
    pub distance: f32,
}

/// How far each body seen lately is from its whole drawing (0) to the summed one (1).
#[derive(Debug, Default)]
pub struct Crowd {
    // ORDER-OK: looked up by body, never iterated for what is drawn.
    eased: HashMap<u64, f32>,
    at: f64,
}

impl Crowd {
    /// How far each of `bodies` is toward the summed drawing at `now` seconds.
    pub fn settle(&mut self, now: f64, bodies: &[Body]) -> Vec<f32> {
        #[allow(clippy::cast_possible_truncation)] // 0 to 1
        let step = ((now - self.at) / EASE_SECONDS).clamp(0.0, 1.0) as f32;
        self.at = now;
        let was: Vec<Option<f32>> = bodies
            .iter()
            .map(|b| self.eased.get(&b.key).copied())
            .collect();
        let whole = whole(bodies, &was);
        let eased: Vec<f32> = whole
            .iter()
            .zip(&was)
            .map(|(&whole, was)| {
                let to = if whole { 0.0 } else { 1.0 };
                was.map_or(to, |w| w + (to - w).clamp(-step, step))
            })
            .collect();
        self.eased.clear();
        self.eased
            .extend(bodies.iter().zip(&eased).map(|(b, &e)| (b.key, e)));
        eased
    }
}

/// Which of `bodies` are drawn whole: all of them where they are few or fit [`BUDGET`], else the
/// nearest that fit.
fn whole(bodies: &[Body], was: &[Option<f32>]) -> Vec<bool> {
    let hold = |k: usize| {
        if was[k].is_some_and(|w| w < 0.5) {
            HOLD
        } else {
            1.0
        }
    };
    let total: f32 = (0..bodies.len()).map(|k| bodies[k].cost * hold(k)).sum();
    if bodies.len() < CROWD || total <= BUDGET {
        return vec![true; bodies.len()];
    }
    let mut order: Vec<usize> = (0..bodies.len()).collect();
    order.sort_by(|&a, &b| {
        (bodies[a].distance * hold(a))
            .total_cmp(&(bodies[b].distance * hold(b)))
            .then(bodies[a].key.cmp(&bodies[b].key))
    });
    let mut out = vec![false; bodies.len()];
    let mut spent = 0.0;
    for k in order {
        let cost = bodies[k].cost * hold(k);
        if spent + cost <= BUDGET {
            spent += cost;
            out[k] = true;
        }
    }
    out
}

/// How many of each body's balls (`balls`, one a body) are drawn so all of them fit `room`: every
/// one where they do, else an even share of each body's, at least one.
#[must_use]
pub fn thinned(balls: &[usize], room: usize) -> Vec<usize> {
    let all: usize = balls.iter().sum();
    if all <= room {
        return balls.to_vec();
    }
    balls
        .iter()
        .map(|&n| (n * room / all).max(1).min(n))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crowd(n: u64, cost: f32) -> Vec<Body> {
        #[allow(clippy::cast_precision_loss)] // a few
        (0..n)
            .map(|k| Body {
                key: k,
                cost,
                distance: 5.0 + k as f32,
            })
            .collect()
    }

    #[test]
    fn a_few_bodies_or_a_small_cost_are_drawn_whole() {
        assert_eq!(Crowd::default().settle(1.0, &crowd(2, 1.0)), [0.0; 2]);
        assert_eq!(Crowd::default().settle(1.0, &crowd(20, 0.01)), [0.0; 20]);
    }

    #[test]
    fn past_the_budget_the_nearest_that_fit_stay_whole() {
        let eased = Crowd::default().settle(1.0, &crowd(6, 0.1));
        assert_eq!(eased, [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn a_body_eases_over_and_back_and_never_jumps() {
        let mut c = Crowd::default();
        let few = crowd(3, 0.09);
        assert_eq!(c.settle(1.0, &few), [0.0; 3]);
        let many: Vec<Body> = crowd(6, 0.2);
        let half = c.settle(1.0 + EASE_SECONDS / 2.0, &many);
        assert!((half[2] - 0.5).abs() < 1e-3, "{half:?}");
        let over = c.settle(1.0 + EASE_SECONDS, &many);
        assert!((over[2] - 1.0).abs() < 1e-3, "{over:?}");
        let back = c.settle(1.0 + EASE_SECONDS * 1.5, &few);
        assert!((back[2] - 0.5).abs() < 1e-3, "{back:?}");
    }

    #[test]
    fn a_body_at_the_budgets_edge_stays_as_it_is() {
        let mut c = Crowd::default();
        assert_eq!(c.settle(1.0, &crowd(3, 0.099)), [0.0; 3]);
        assert_eq!(c.settle(9.0, &crowd(3, 0.12)), [0.0; 3]);
        assert_eq!(c.settle(18.0, &crowd(3, 0.13))[2], 1.0);
        assert_eq!(c.settle(27.0, &crowd(3, 0.12))[2], 1.0);
        assert_eq!(c.settle(36.0, &crowd(3, 0.099)), [0.0; 3]);
    }

    #[test]
    fn a_fade_there_and_back_adds_up_to_the_whole() {
        for share in [0.1f32, 0.5, 0.9] {
            let snow = |s: f32| pyreal_primitives::num::math::powf(fade(puffs::SNOW, s), 0.3);
            assert!((snow(share) + snow(1.0 - share) - 1.0).abs() < 1e-3);
            assert_eq!(fade(puffs::DUST, share), share);
        }
    }

    #[test]
    fn balls_past_the_room_are_thinned_evenly() {
        assert_eq!(thinned(&[24, 12], 40), [24, 12]);
        assert_eq!(thinned(&[24, 12, 1], 18), [11, 5, 1]);
    }
}
