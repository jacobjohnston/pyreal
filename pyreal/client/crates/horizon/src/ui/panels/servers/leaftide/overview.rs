//! The Overview's cards.

use super::{augs, bank, bonuses, commas, pushed, Leaftide, ENLIGHTENMENT, TIER};
use super::{AUGMENTATIONS, BANK, BONUSES, BOUNTIES};
use crate::ui::game::GameState;
use crate::ui::panels::servers::asks::{Asks, Reading};
use crate::ui::panels::servers::shell::{Card, Press};
use crate::ui::panels::servers::Page;
use crate::ui::quiet::ServerAsk;

/// How many bounties, and how much running now, a card lists.
const MOST: usize = 3;

pub(super) fn cards(l: &Leaftide, state: &GameState, asks: &Asks) -> Vec<Card> {
    vec![
        level(state),
        bounties(l),
        balances(l),
        hunting(l, state),
        experience(l, asks),
        running(l, asks),
    ]
}

fn open(page: usize) -> Vec<(&'static str, Press)> {
    vec![("Open", Press::Go(Page::Own(page)))]
}

/// How an ask nothing was read for stands, in words; `None` once it was read.
fn unread(asks: &Asks, ask: &'static ServerAsk) -> Option<String> {
    if asks.read_at((ask, 0)).is_some() {
        return None;
    }
    Some(match asks.state((ask, 0)) {
        Reading::Reading => "Reading".to_owned(),
        Reading::Failed(why) => why.to_owned(),
        _ => "Not read yet".to_owned(),
    })
}

fn level(state: &GameState) -> Card {
    let own = |id| state.own_properties.ints.get(&id).copied().unwrap_or(0);
    let mut rows = Vec::new();
    let mut gauge = None;
    if let (Some(into), Some(span)) = (state.xp_this, state.xp_next.filter(|n| *n > 0)) {
        #[allow(clippy::cast_precision_loss)]
        let part = into as f32 / span as f32;
        gauge = Some(part);
        #[allow(clippy::cast_possible_wrap)]
        let left = span.saturating_sub(into) as i64;
        rows.push((
            format!("To level {}", commas((state.level + 1).into())),
            commas(left),
        ));
    }
    if own(TIER) > 0 {
        rows.push(("Tier".to_owned(), own(TIER).to_string()));
    }
    rows.push((
        "Enlightenments".to_owned(),
        commas(own(ENLIGHTENMENT).into()),
    ));
    Card {
        title: "Level",
        mark: "menu.character",
        big: Some(commas(state.level.into())),
        gauge,
        rows,
        ..Card::default()
    }
}

fn bounties(l: &Leaftide) -> Card {
    let slots = l.bounties.slots.as_deref().unwrap_or_default();
    let going = slots.iter().filter_map(|s| s.bounty.as_ref());
    let (n, all) = l.bounties.in_use();
    let note = match (n, all - n) {
        (0, _) => "You have no bounties going.".to_owned(),
        (n, 0) => format!("{n} going, no slot free"),
        (n, 1) => format!("{n} going, 1 slot free"),
        (n, free) => format!("{n} going, {free} slots free"),
    };
    Card {
        title: "Bounties",
        mark: "icon.target",
        rows: going
            .take(MOST)
            .map(|b| (b.name.clone(), b.kills_said()))
            .collect(),
        note: Some(note),
        buttons: open(BOUNTIES),
        ..Card::default()
    }
}

fn balances(l: &Leaftide) -> Card {
    let row = |i: usize| {
        let has = l.bank.balances[i];
        let says = has.map_or_else(|| "Not read yet".to_owned(), commas);
        (bank::name(i).to_owned(), says)
    };
    Card {
        title: "Bank",
        mark: "icon.coins",
        rows: bank::SHOWN.map(row).into(),
        buttons: open(BANK),
        ..Card::default()
    }
}

fn hunting(l: &Leaftide, state: &GameState) -> Card {
    let get = pushed(state);
    let hunt = augs::Hunt::read(get).unwrap_or_default();
    let mut card = Card {
        title: "Hunting Rewards",
        mark: "icon.swords",
        buttons: open(AUGMENTATIONS),
        ..Card::default()
    };
    if hunt.mode == augs::Mode::None {
        card.note = Some(hunt.rewards(0, &[]).words.to_owned());
        return card;
    }
    card.big = Some(format!("Tier {}", hunt.tier));
    // The one nearest its tier's end that can still grow.
    let mut next: Option<(f32, &str, i64, i64)> = None;
    for (name, _) in augs::COUNTS {
        let Some((n, span)) = l.augs.count(name, get).zip(hunt.span(name)) else {
            continue;
        };
        let part = span.part(n).filter(|p| *p < 1.0);
        if let Some(part) = part.filter(|p| next.is_none_or(|best| *p > best.0)) {
            next = Some((part, name, n, span.to));
        }
    }
    if let Some((part, name, n, end)) = next {
        card.gauge = Some(part);
        let stands = format!("{} of {}", commas(n), commas(end));
        card.rows = vec![(name.to_owned(), stands)];
        card.note = Some("Closest to this tier's end".to_owned());
    } else {
        card.note = Some("All seven are full for this tier.".to_owned());
    }
    card
}

fn experience(l: &Leaftide, asks: &Asks) -> Card {
    let m = &l.bonuses.multipliers;
    let mut rows = Vec::new();
    if let Some(x) = m.weapon {
        rows.push(("Weapon, for kills".to_owned(), bonuses::times_said(x)));
    }
    let from = "From quests, equipment and enlightenment".to_owned();
    Card {
        title: "Experience Bonus",
        mark: "icon.plus",
        big: m.total.map(bonuses::times_said),
        rows,
        note: Some(unread(asks, &bonuses::ASK).unwrap_or(from)),
        buttons: open(BONUSES),
        ..Card::default()
    }
}

fn running(l: &Leaftide, asks: &Asks) -> Card {
    let rows = l.bonuses.now_running(l.now);
    let more = rows.len().saturating_sub(MOST);
    let note = match rows.len() {
        0 => Some("Nothing is running right now.".to_owned()),
        _ if more > 0 => Some(format!("{more} more")),
        _ => None,
    };
    Card {
        title: "Running Now",
        mark: "icon.hourglass",
        rows: rows
            .into_iter()
            .take(MOST)
            .map(|(name, _, stands)| (name, stands))
            .collect(),
        note: unread(asks, &bonuses::RUNNING_ASK).or(note),
        buttons: open(BONUSES),
        ..Card::default()
    }
}
