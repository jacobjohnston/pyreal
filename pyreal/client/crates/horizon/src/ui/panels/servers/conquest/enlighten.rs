//! The Augmentations page's Enlightenment view: what the next enlightenment needs, by the
//! planner's own rules and the bank's balances, and the perks bought with its tokens.

use super::super::asks::Want;
use super::super::bank::Bank;
use super::super::shell::{bar_room, View, GOLD, GREEN};
use super::augs::{Augs, PERKS_ASK};
use super::{bank, commas};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::enlighten::{self, Need};

/// The Conquest Coins and the luminance enlightenment number `n` takes from the bank.
#[must_use]
pub const fn cost(n: u32) -> (i64, i64) {
    let tenths = match n {
        75.. => 75,
        50.. => 50,
        25.. => 25,
        _ => 10,
    };
    let n = n as i64;
    (n * 10 * tenths, n * 100_000 * tenths)
}

/// A number's place in a row of them: 1st, 2nd, 13th.
#[must_use]
pub fn nth(n: u32) -> String {
    let end = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{end}")
}

/// The next enlightenment's number, how many are done and the most there are; `None` once the
/// character has them all.
#[must_use]
pub fn next(state: &GameState) -> Option<(u32, u32)> {
    let rules = state.server_facts().enlightenment.as_ref()?;
    let done = enlighten::times(state, rules);
    let most = rules.most.unwrap_or(u32::MAX);
    (done < most).then_some((done + 1, most))
}

/// What the next one needs, as the planner and the bank's balances have it.
#[must_use]
pub fn needs(state: &GameState, balances: &Bank) -> Vec<Need> {
    let (Some(rules), Some((n, _))) = (state.server_facts().enlightenment.as_ref(), next(state))
    else {
        return Vec::new();
    };
    let (coins, luminance) = cost(n);
    let paid = |place: usize, asks: i64, what: &str| {
        let has = balances.balances[place];
        Need {
            met: has.is_some_and(|h| h >= asks),
            what: format!("{} {what}", commas(asks)),
            stands: has.map_or_else(|| "Not read yet".to_owned(), commas),
        }
    };
    let mut needs = enlighten::needs(state, rules);
    let asked = [
        paid(bank::COINS, coins, "banked Conquest Coins"),
        paid(bank::LUMINANCE, luminance, "banked luminance"),
    ];
    // Under the level, the first of the planner's.
    needs.splice(1..1, asked);
    // The heading says how many times of how many.
    needs.retain(|n| !n.what.starts_with("Enlightened fewer"));
    let vitae = state.vitae.is_some_and(|v| v < 1.0);
    needs.push(Need {
        met: !vitae,
        what: "No vitae penalty".to_owned(),
        stands: if vitae { "You have one" } else { "None" }.to_owned(),
    });
    needs
}

impl Augs {
    pub(super) fn enlightenment(&mut self, v: &mut View<'_, '_, '_>, bank: &Bank, r: Rect) {
        let k = v.k();
        let st = v.st;
        let row_h = 21.0 * k;
        let Some((n, most)) = next(v.state) else {
            v.titled(r.x, r.y, "icon.luminance", "Enlightenment");
            let says = "You have been enlightened as often as this server allows.";
            v.para(r.x, r.y + 26.0 * k, r.w, says);
            let y = r.y + 56.0 * k;
            self.perks(v, Rect::new(r.x, y, r.w, r.bottom() - y));
            return;
        };
        let title = format!("Your {} Enlightenment", nth(n));
        v.titled(r.x, r.y, "icon.luminance", &title);
        let done = format!("You have been enlightened {} times of {most}.", n - 1);
        let line = Rect::new(r.x, r.y, r.w, 18.0 * k);
        v.p.text_in(&st.dim, line, Align::Right, &done);
        let needs = needs(v.state, bank);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of needs.
        let h = row_h * (needs.len() + 1) as f32 + 8.0 * k;
        let card = Rect::new(r.x, r.y + 24.0 * k, r.w, h);
        kit::well(v.p, card);
        let inner = Rect::new(card.x + 8.0 * k, card.y + 4.0 * k, card.w - 16.0 * k, row_h);
        let cells = |y: f32| {
            [
                Rect::new(inner.x + 4.0 * k, y, inner.w * 0.48, row_h),
                Rect::new(inner.x + inner.w * 0.5, y, inner.w * 0.32, row_h),
                Rect::new(inner.x + inner.w * 0.85, y, inner.w * 0.15, row_h),
            ]
        };
        let [what, stands, _] = cells(inner.y);
        v.p.text_in(&st.small, what, Align::Left, "What It Needs");
        v.p.text_in(&st.small, stands, Align::Right, "You Have");
        let mut y = inner.y;
        for (i, need) in needs.iter().enumerate() {
            y += row_h;
            if i % 2 == 0 {
                v.p.fill(Rect::new(inner.x, y, inner.w, row_h), 0x10FF_FFFF);
            }
            let [what, stands, ready] = cells(y);
            v.cut(&st.text, what, Align::Left, &need.what);
            v.cut(&st.text, stands, Align::Right, &need.stands);
            let (says, colour) = if need.met {
                ("Ready", GREEN)
            } else {
                ("Not yet", GOLD)
            };
            v.p.text_in(&st.text.colour(colour), ready, Align::Left, says);
        }
        let facts = v.state.server_facts().enlightenment.as_ref();
        let place = facts.map_or("", |f| f.place);
        let says = format!("Enlightening takes you back to level 1. {place}");
        let y = v.para(r.x, card.bottom() + 8.0 * k, r.w, &says) + 10.0 * k;
        self.perks(v, Rect::new(r.x, y, r.w, r.bottom() - y));
    }

    /// The perks two to a row, each with its level as a bar.
    fn perks(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        let row_h = 19.0 * k;
        v.titled(r.x, r.y, "icon.stamp", "Enlightenment Augmentations");
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of perks.
        let content = row_h * self.perks.len().div_ceil(2) as f32;
        let mut card = Rect::new(r.x, r.y + 24.0 * k, r.w, r.h - 24.0 * k);
        if v.asks.read_at(Want::new(&PERKS_ASK).key()).is_some() {
            card.h = card.h.min(content + 12.0 * k);
        }
        kit::well(v.p, card);
        if v.unread(Want::new(&PERKS_ASK).key(), card) {
            return;
        }
        let area = Rect::new(
            card.x + 10.0 * k,
            card.y + 6.0 * k,
            card.w - 20.0 * k,
            card.h - 12.0 * k,
        );
        let offset = kit::scroll(v.p, v.ctx, area, content, &mut self.perks_scroll);
        let gap = 24.0 * k;
        let w = (area.w - bar_room(v.p, area, content) - gap) / 2.0;
        v.p.list.push_clip(area);
        for (i, perk) in self.perks.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of perks.
            let at = Rect::new(
                area.x + (w + gap) * (i % 2) as f32,
                area.y - offset + row_h * (i / 2) as f32,
                w,
                row_h,
            );
            if at.bottom() < area.y || at.y > area.bottom() {
                continue;
            }
            let full = perk.level >= perk.max;
            let name = Rect::new(at.x, at.y, w * 0.5, row_h);
            v.cut(&st.text, name, Align::Left, &perk.name);
            let bar = Rect::new(
                at.x + w * 0.52,
                at.y + row_h / 2.0 - 4.0 * k,
                w * 0.28,
                8.0 * k,
            );
            #[allow(clippy::cast_precision_loss)] // LINT-OK: levels up to ten.
            let part = perk.level as f32 / perk.max.max(1) as f32;
            kit::gauge(v.p, bar, part, GREEN);
            let says = format!("{} of {}", perk.level, perk.max);
            let style = if full { st.text.colour(GREEN) } else { st.text };
            v.p.text_in(&style, at, Align::Right, &says);
        }
        v.p.list.pop_clip();
    }
}
