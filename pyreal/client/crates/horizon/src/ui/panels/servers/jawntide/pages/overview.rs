//! The Overview's cards, and what was heard since the character signed in.

use super::{clock, commas, empty, players, short, table, ROW};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::paint::Align;
use crate::ui::panels::servers::asks::{Asks, Key, Reading};
use crate::ui::panels::servers::jawntide::arena::Kind;
use crate::ui::panels::servers::jawntide::towns::{Owner, Town};
use crate::ui::panels::servers::jawntide::{
    arena, bank, towns, JawnTide, ARENA, BANK, MULE, TOWNS,
};
use crate::ui::panels::servers::shell::{Card, Press, View};
use crate::ui::panels::servers::Page;

/// What a card says while nothing was read for `key`.
fn unread(asks: &Asks, key: Key) -> Option<String> {
    Some(match asks.state(key) {
        Reading::At(_) => return None,
        Reading::Reading => "Reading".to_owned(),
        Reading::Failed(why) => why.to_owned(),
        Reading::None => "Not read yet".to_owned(),
    })
}

impl JawnTide {
    pub(in super::super) fn overview_cards(&self, _state: &GameState, asks: &Asks) -> Vec<Card> {
        let go = |label, page| vec![(label, Press::Go(Page::Own(page)))];
        let has = &self.bank.form.balances;
        let held = |i: usize| has[i].map(|n| (bank::CURRENCIES[i].name.to_owned(), commas(n)));
        let banked = has[bank::PYREALS];
        let bank = Card {
            title: "Bank",
            mark: "icon.coins",
            big: banked.map(|n| format!("{} pyreals", commas(n))),
            rows: [held(1), held(2)].into_iter().flatten().collect(),
            note: banked
                .is_none()
                .then(|| unread(asks, (&bank::BANK, 0)))
                .flatten(),
            buttons: go("Open Bank", BANK),
            ..Card::default()
        };
        let info = self.arena.info.as_ref();
        let waiting = info.map(|i| i.queues.iter().map(|q| q.players).sum::<u32>());
        let queues = info.into_iter().flat_map(|i| {
            let busy = Kind::ALL.into_iter().zip(&i.queues);
            busy.filter(|(_, q)| q.players > 0).map(|(kind, q)| {
                let longest = short(f64::from(q.longest));
                (
                    format!("{}, longest {longest}", kind.label()),
                    q.players.to_string(),
                )
            })
        });
        let fought = info.map(|i| i.matches.len()).filter(|n| *n > 0);
        let fought = fought.map(|n| ("Matches now".to_owned(), n.to_string()));
        let arena = Card {
            title: "Arena",
            mark: "icon.swords",
            big: waiting.map(|n| format!("{} waiting", players(n))),
            rows: fought.into_iter().chain(queues).collect(),
            note: match self.arena.queued {
                Some(kind) => Some(format!("You are in the {} queue.", kind.label())),
                None if info.is_none() => unread(asks, (&arena::INFO, 0)),
                None => None,
            },
            buttons: go("Open Arena", ARENA),
            ..Card::default()
        };
        let owned = Town::ALL.into_iter().zip(&self.towns.owners);
        let owned: Vec<_> = owned
            .filter_map(|(town, owner)| {
                let who = match owner.as_ref()? {
                    Owner::Nobody => "Nobody",
                    Owner::Monarch(name) => name,
                };
                Some((town.name().to_owned(), who.to_owned()))
            })
            .collect();
        let towns = Card {
            title: "Towns",
            mark: "icon.flag",
            note: owned
                .is_empty()
                .then(|| unread(asks, (&towns::OWNERS, 0)))
                .flatten(),
            rows: owned,
            buttons: go("Open Towns", TOWNS),
            ..Card::default()
        };
        let used = self.mule.storage;
        #[allow(clippy::cast_precision_loss)] // LINT-OK: thousands of slots.
        let full = used.map(|(n, of)| n as f32 / of.max(1) as f32);
        let mule = Card {
            title: "Mule",
            mark: "icon.chest",
            big: used.map(|(n, of)| format!("{} of {} slots", commas(n.into()), commas(of.into()))),
            gauge: full,
            note: Some(
                if self.mule.open {
                    "Your mule is open. Search it on the Mule page."
                } else {
                    "Use your My Mule gem to summon your mule, then open it to search."
                }
                .to_owned(),
            ),
            buttons: go("Open Mule", MULE),
            ..Card::default()
        };
        vec![bank, arena, towns, mule]
    }

    /// What was heard since the character signed in, the latest first.
    pub(in super::super) fn news_list(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        v.titled(
            r.x,
            r.y + 2.0 * k,
            "icon.scroll",
            "Heard Since You Signed In",
        );
        let list = Rect::new(r.x, r.y + 26.0 * k, r.w, r.h - 26.0 * k);
        if self.news.is_empty() {
            let text = "No arena match, battle or gift has been announced yet.";
            empty(v, list, text);
            return;
        }
        let columns = [
            ("Time", 0.14, Align::Left),
            ("What Happened", 0.86, Align::Left),
        ];
        let (now, st, state) = (v.now(), v.st, v.state);
        let rows = (self.news.len(), ROW * k);
        let news = &self.news;
        table(
            v,
            list,
            &columns,
            rows,
            &mut self.ui.news,
            &mut |v, i, c, _| {
                let (at, words) = &news[news.len() - 1 - i];
                v.p.text_in(&st.small, c[0], Align::Left, &clock(state, now, *at));
                v.cut(&st.text, c[1], Align::Left, words);
            },
        );
    }
}
