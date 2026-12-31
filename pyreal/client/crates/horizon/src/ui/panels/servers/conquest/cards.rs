//! The Overview's cards.

use pyreal_client_contract::journal::short_time;

use super::super::asks::{Asks, Reading, Want};
use super::super::shell::{Card, Press};
use super::quests::{self, Filter, Status};
use super::{bank, commas, enlighten, Conquest, BANK, LEADERBOARDS, QUESTS};
use crate::ui::game::{GameState, NextSkillCredit};
use crate::ui::hud::grouped;

/// The cards' own buttons: Deposit Everything, and the Enlightenment view.
pub const DEPOSIT: u32 = 0;
pub const NEEDS: u32 = 1;

/// The boards whose ranks the Overview shows.
const RANKS: [(usize, &str); 3] = [(0, "Quest Bonus"), (1, "Level"), (5, "Total Augmentations")];

#[must_use]
pub fn cards(c: &Conquest, state: &GameState, asks: &Asks) -> Vec<Card> {
    let mut cards = vec![banked(c, asks), luminance(c), experience(state)];
    cards.extend(enlightenment(c, state));
    cards.extend([quest_card(state), ranks(c)]);
    cards
}

fn banked(c: &Conquest, asks: &Asks) -> Card {
    let absent = match asks.state(Want::new(&bank::ASK).key()) {
        Reading::Reading => "Reading",
        _ => "Not read yet",
    };
    let row = |(name, i): (&str, usize)| {
        let value = c.bank.balances[i].map_or_else(|| absent.to_owned(), commas);
        (name.to_owned(), value)
    };
    Card {
        title: "Bank",
        mark: "icon.coins",
        rows: [
            ("Pyreals", bank::PYREALS),
            ("Luminance", bank::LUMINANCE),
            ("Conquest Coins", bank::COINS),
            ("Legendary Keys", bank::KEYS),
        ]
        .map(row)
        .into(),
        buttons: vec![
            ("Deposit All", Press::Own(DEPOSIT)),
            ("Open Bank", Press::Go(BANK)),
        ],
        ..Card::default()
    }
}

fn luminance(c: &Conquest) -> Card {
    let l = &c.luminance;
    let hour = l.per_hour().map(|n| format!("{} an hour", commas(n)));
    let counted = if l.seconds() > 0.0 {
        short_time(l.seconds())
    } else {
        "Not known yet".to_owned()
    };
    Card {
        title: "Luminance",
        mark: "icon.luminance",
        big: Some(hour.unwrap_or_else(|| "Not known yet".to_owned())),
        rows: vec![
            ("Earned this session".to_owned(), commas(l.earned)),
            ("Counted over".to_owned(), counted),
        ],
        note: Some(bank::COUNTED.to_owned()),
        ..Card::default()
    }
}

fn experience(state: &GameState) -> Card {
    let mut rows = Vec::new();
    let mut gauge = None;
    if let (Some(into), Some(span)) = (state.xp_this, state.xp_next.filter(|n| *n > 0)) {
        let left = format!("{} XP", grouped(span.saturating_sub(into)));
        rows.push((format!("To level {}", state.level + 1), left));
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let full = (into as f64 / span as f64) as f32;
        gauge = Some(full);
    }
    let credit = match state.next_skill_credit {
        NextSkillCredit::Unknown => None,
        NextSkillCredit::At { level, .. } => Some(format!("Level {level}")),
        NextSkillCredit::None => Some("No more".to_owned()),
    };
    rows.extend(credit.map(|says| ("Next skill credit".to_owned(), says)));
    let top = state.server_facts().levels.and_then(|l| l.top);
    rows.extend(top.map(|top| ("Highest level".to_owned(), top.to_string())));
    Card {
        title: "Experience",
        mark: "menu.character",
        big: Some(format!("Level {}", state.level)),
        gauge,
        rows,
        ..Card::default()
    }
}

fn enlightenment(c: &Conquest, state: &GameState) -> Option<Card> {
    let (n, _) = enlighten::next(state)?;
    let needs = enlighten::needs(state, &c.bank);
    let ready = needs.iter().all(|n| n.met);
    let (coins, luminance) = enlighten::cost(n);
    let asks = state.server_facts().enlightenment?.level_after(n - 1);
    Some(Card {
        title: "Next Enlightenment",
        mark: "icon.stamp",
        big: Some(format!("Your {}", enlighten::nth(n))),
        rows: vec![
            ("Conquest Coins".to_owned(), commas(coins)),
            ("Luminance".to_owned(), commas(luminance)),
            ("Level".to_owned(), format!("{} of {asks}", state.level)),
        ],
        note: ready.then(|| "You have all it needs.".to_owned()),
        buttons: vec![("See What It Needs", Press::Own(NEEDS))],
        ..Card::default()
    })
}

fn quest_card(state: &GameState) -> Card {
    let j = &state.journal;
    let mut card = Card {
        title: "Quests",
        mark: "menu.journal",
        buttons: vec![("Open Quests", Press::Go(QUESTS))],
        ..Card::default()
    };
    if j.quests_read.is_none() {
        card.note = Some("Your quests have not been read yet.".to_owned());
        return card;
    }
    let [ready, waiting, done] = quests::counts(&j.quests, state.clock);
    card.rows = vec![
        ("Ready now".to_owned(), ready.to_string()),
        ("On a timer".to_owned(), waiting.to_string()),
        ("Done".to_owned(), done.to_string()),
    ];
    let next = quests::rows(&j.quests, Filter::Waiting, "", state.clock);
    if let Some((title, Status::In(s))) = next.first().map(|r| (&r.title, r.status)) {
        card.rows
            .push((title.clone(), format!("In {}", short_time(s))));
    }
    card
}

fn ranks(c: &Conquest) -> Card {
    let rows = RANKS.map(|(i, name)| {
        let says = match (c.boards.standing(i), c.boards.table(i)) {
            (Some(row), _) => enlighten::nth(row.rank),
            (None, Some(_)) => "Not ranked".to_owned(),
            (None, None) => "Not read yet".to_owned(),
        };
        (name.to_owned(), says)
    });
    Card {
        title: "Leaderboards",
        mark: "menu.allegiance",
        rows: rows.into(),
        buttons: vec![("Open Leaderboards", Press::Go(LEADERBOARDS))],
        ..Card::default()
    }
}
