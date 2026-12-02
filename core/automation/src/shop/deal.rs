//! The trade as the Shop sees it, and the check it runs on both sides: the goods on its own side
//! exactly as sold, and the buyer's payment counted by each coin's class and stack, never by its
//! name. An item the client can't read yet is never counted as paid.

use super::stock::{grouped, money, note_face, units, Coin, PYREAL};

/// One item on either side of the trade window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub id: u32,
    /// Its class; 0 while the client has not read it.
    pub class: u32,
    pub name: String,
    pub stack: u32,
}

impl Offered {
    fn known(&self) -> bool {
        self.class != 0
    }
}

/// The trade window as the client sees it this tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeSeen {
    pub open: bool,
    pub partner: Option<u32>,
    pub partner_name: String,
    /// The character's own side.
    pub mine: Vec<Offered>,
    /// The partner's side.
    pub theirs: Vec<Offered>,
    pub accepted: bool,
    pub partner_accepted: bool,
    /// Trades the server has finished since the client started.
    pub completed: u32,
}

impl TradeSeen {
    /// Both sides as they stand, to tell whether anything was taken out, added or swapped.
    #[must_use]
    pub fn sides(&self) -> Sides {
        let side = |v: &[Offered]| {
            let mut s: Vec<(u32, u32, u32)> = v.iter().map(|o| (o.id, o.class, o.stack)).collect();
            s.sort_unstable();
            s
        };
        Sides {
            mine: side(&self.mine),
            theirs: side(&self.theirs),
        }
    }
}

/// Both sides of a trade, by item, class and stack.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sides {
    pub mine: Vec<(u32, u32, u32)>,
    pub theirs: Vec<(u32, u32, u32)>,
}

/// What the buyer's side adds up to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tally {
    pub pyreals: u64,
    /// Trade notes, at their face value.
    pub notes: u64,
    /// Items that are not money, by name.
    pub other: Vec<String>,
    /// Items not read yet.
    pub unknown: u32,
}

impl Tally {
    /// Count the buyer's side.
    #[must_use]
    pub fn of(theirs: &[Offered]) -> Self {
        let mut t = Self::default();
        for o in theirs {
            if !o.known() {
                t.unknown += 1;
            } else if o.class == PYREAL {
                t.pyreals = t.pyreals.saturating_add(u64::from(o.stack.max(1)));
            } else if let Some(face) = note_face(o.class) {
                t.notes = t
                    .notes
                    .saturating_add(face.saturating_mul(u64::from(o.stack.max(1))));
            } else {
                t.other.push(o.name.clone());
            }
        }
        t
    }

    /// What it is, in words: "240 pyreals", "1,000 pyreals in trade notes and 50 pyreals".
    #[must_use]
    pub fn words(&self) -> String {
        let mut parts = Vec::new();
        if self.notes > 0 {
            parts.push(format!("{} in trade notes", money(self.notes)));
        }
        if self.pyreals > 0 {
            parts.push(money(self.pyreals));
        }
        if parts.is_empty() {
            "nothing".to_owned()
        } else {
            parts.join(" and ")
        }
    }
}

/// The sale a trade is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deal {
    pub buyer: String,
    /// The buyer's character, once seen.
    pub buyer_id: Option<u32>,
    pub name: String,
    pub class: u32,
    pub count: u32,
    /// The item put in the window, once there is one of exactly `count`.
    pub goods: Option<u32>,
    /// The whole price.
    pub total: u64,
    pub coin: Coin,
}

impl Deal {
    /// "2 Sturdy Iron Keys".
    #[must_use]
    pub fn goods_words(&self) -> String {
        units(&self.name, self.count)
    }

    /// "240 pyreals", "1,000 pyreals in trade notes".
    #[must_use]
    pub fn price_words(&self) -> String {
        match self.coin {
            Coin::Pyreals => money(self.total),
            Coin::TradeNotes => format!("{} in trade notes", money(self.total)),
        }
    }
}

/// What the check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// Both sides are right: the trade may be accepted.
    Ready,
    /// Not yet: the goods are not in, or the payment is short or not read. Why, for the buyer.
    Waiting(String),
    /// Something is wrong that the buyer must undo: the trade starts over. Why, for the buyer.
    Wrong(String),
}

/// Check both sides of `seen` for `deal`.
#[must_use]
pub fn check(deal: &Deal, seen: &TradeSeen) -> Check {
    if !seen.open {
        return Check::Wrong("The trade window closed.".into());
    }
    if deal.buyer_id.is_some() && seen.partner != deal.buyer_id {
        return Check::Wrong("This trade is with someone else.".into());
    }
    // The shop's own side: exactly the goods, of the class, name and count sold.
    match (deal.goods, seen.mine.as_slice()) {
        (_, []) => return Check::Waiting("The goods are not in the trade window yet.".into()),
        (Some(g), [one]) if one.id == g => {
            if one.class != deal.class || one.name != deal.name || one.stack.max(1) != deal.count {
                return Check::Wrong(format!(
                    "My side of the trade is not {} any more.",
                    deal.goods_words()
                ));
            }
        }
        _ => {
            return Check::Wrong(format!(
                "My side of the trade is not just {}.",
                deal.goods_words()
            ))
        }
    }
    let t = Tally::of(&seen.theirs);
    if let Some(first) = t.other.first() {
        return Check::Wrong(format!(
            "I take only {} for this. Take out the {first}.",
            coin_name(deal.coin)
        ));
    }
    let (right, wrong) = match deal.coin {
        Coin::Pyreals => (t.pyreals, t.notes),
        Coin::TradeNotes => (t.notes, t.pyreals),
    };
    if wrong > 0 {
        return Check::Wrong(format!(
            "I take only {} for this, not {}.",
            coin_name(deal.coin),
            coin_name(match deal.coin {
                Coin::Pyreals => Coin::TradeNotes,
                Coin::TradeNotes => Coin::Pyreals,
            })
        ));
    }
    if t.unknown > 0 {
        return Check::Waiting("I am still reading what you put in.".into());
    }
    if right > deal.total {
        return Check::Wrong(format!(
            "You put in {}, and the price is {}.",
            grouped(right),
            deal.price_words()
        ));
    }
    if right < deal.total {
        return Check::Waiting(if right == 0 {
            format!("Put in {} and accept.", deal.price_words())
        } else {
            format!("I see {} of {}.", grouped(right), deal.price_words())
        });
    }
    Check::Ready
}

/// "pyreals", "trade notes".
#[must_use]
pub const fn coin_name(c: Coin) -> &'static str {
    match c {
        Coin::Pyreals => "pyreals",
        Coin::TradeNotes => "trade notes",
    }
}

/// What changed between two looks at the trade, for the buyer: an item taken out, added or
/// swapped, on either side.
#[must_use]
pub fn changed(before: &Sides, now: &Sides) -> Option<String> {
    if before == now {
        return None;
    }
    let (b, n) = (&before.theirs, &now.theirs);
    let taken = b.iter().any(|x| !n.iter().any(|y| y.0 == x.0));
    let added = n.iter().any(|y| !b.iter().any(|x| x.0 == y.0));
    let swapped = n.iter().any(|y| b.iter().any(|x| x.0 == y.0 && x != y));
    let what = match (taken, added || swapped) {
        (true, true) => "Your offer was swapped",
        (true, false) => "Something was taken out of your offer",
        (false, true) if swapped => "Your offer changed",
        (false, true) => "Something was added to your offer",
        (false, false) => "My side changed",
    };
    Some(format!(
        "{what} after I checked it, so the trade has started over."
    ))
}
