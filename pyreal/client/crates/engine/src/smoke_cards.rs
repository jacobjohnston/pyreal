//! A creature's smoke as lit cards: its look on Enhanced and on Volumetric ([`crate::effects`]).
//! Original draws retail's pictures, so no smoke body reaches the renderer there; the sum and the
//! march no longer draw smoke for a player.
//!
//! `shaders/smoke_cards.wgsl` draws a card a ball into [`crate::vapour`]'s small picture, lit by
//! its balls' table, and lays it over the frame as the sum is laid. The cards' bodies stand in the
//! table after the summed ones, in groups of their own ([`plan`]), so the sum never reads them.
//!
//! A Shadow's crown is cards too (`shaders/crown_cards.wgsl`), at the frame's own size in its place
//! among the translucent: its streams are too fine for the small picture.

use crate::particles::PuffRun;

/// The small picture's groups the cards take from the sum's while any are drawn.
pub const GROUPS: usize = 2;

/// Whether bodies of `kind` are drawn as cards: a creature's smoke, always.
#[must_use]
pub fn drawn(kind: u8) -> bool {
    kind == crate::puffs::SMOKE
}

/// How a card is laid into the small picture: its light over what is there, which shows by the
/// card's share.
pub const BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::SrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::SrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// A frame's bodies in the balls' table and the small picture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// The table's bodies in its columns' order ([`crate::vapour::map`]): the summed, then the cards'.
    pub mapped: Vec<(u32, u32)>,
    /// Each group's columns, from and to; a group's place here is its slot.
    pub draws: Vec<(u32, u32)>,
    /// The first group drawn as cards.
    pub cards_from: usize,
    /// In each group, the column its steam cards begin at, after its summed bodies
    /// ([`crate::puff_cards`]): the group's last column where it has none.
    pub inner_from: Vec<u32>,
    /// The run each of `mapped` is, by its place in the runs.
    pub order: Vec<usize>,
    /// Each run's group, none for a run the table does not hold.
    pub runs: Vec<Option<usize>>,
}

/// Where each of `runs` (farthest first) goes: `balls[k]` is how many of the run are balls (a
/// struck body's strike lines trail them and are none), `held[k]` says the table takes it,
/// `cards[k]` that it is drawn as cards in a group of the cards' own, and `inner[k]` that it is
/// drawn as cards over its group's summed bodies, after them in the table. `others` are the other
/// translucent draws' distances.
#[must_use]
pub fn plan(
    runs: &[PuffRun],
    balls: &[u32],
    held: &[bool],
    cards: &[bool],
    inner: &[bool],
    others: &[f32],
) -> Plan {
    let pick = |as_cards: bool| -> Vec<usize> {
        (0..runs.len())
            .filter(|&k| held[k] && cards[k] == as_cards)
            .collect()
    };
    let (summed, carded) = (pick(false), pick(true));
    let far = |of: &[usize]| -> Vec<f32> { of.iter().map(|&k| runs[k].2).collect() };
    // Each sort stands between the other's bodies, as any other translucent draw does.
    let between = |of: &[usize]| -> Vec<f32> {
        let mut all = others.to_vec();
        all.extend((0..runs.len()).filter(|&k| !held[k]).map(|k| runs[k].2));
        all.extend(far(of));
        all
    };
    let room = crate::vapour::GROUPS - if carded.is_empty() { 0 } else { GROUPS };
    let mut plan = Plan {
        runs: vec![None; runs.len()],
        ..Plan::default()
    };
    let mut column = 0;
    for (of, other, most) in [(&summed, &carded, room), (&carded, &summed, GROUPS)] {
        let base = plan.draws.len();
        if std::ptr::eq(of, &carded) {
            plan.cards_from = base;
        }
        let groups = crate::vapour::groups(&far(of), &between(other), most);
        // A group's summed bodies first and its cards after, so each is one run of columns.
        let mut order: Vec<usize> = (0..of.len()).collect();
        order.sort_by_key(|&n| (groups[n], inner[of[n]]));
        for n in order {
            let g = groups[n];
            let (first, count) = (runs[of[n]].0, balls[of[n]]);
            if plan.draws.len() <= base + g {
                plan.draws.push((column, column));
                plan.inner_from.push(column);
            }
            column += count;
            plan.draws[base + g].1 = column;
            if !inner[of[n]] {
                plan.inner_from[base + g] = column;
            }
            plan.runs[of[n]] = Some(base + g);
            plan.mapped.push((first, count));
            plan.order.push(of[n]);
        }
    }
    plan
}
