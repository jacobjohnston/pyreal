//! The Shop's stock: the owner's prices, which carried items can be listed, and the numbered
//! listings buyers ask for by name or number. A stack sells by the unit, so a stackable item's
//! price is kept for its kind (its class and name) and follows the stack as it is split or joined;
//! an item that does not stack keeps its own price.

use std::collections::{BTreeMap, BTreeSet};

use crate::inventory::{Inventory, Thing};

/// What a price is paid in. Payment is counted by the coin's class, never by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Coin {
    #[default]
    Pyreals,
    /// Trade notes, each at its face value in pyreals.
    TradeNotes,
}

impl Coin {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Pyreals => "pyreals",
            Self::TradeNotes => "notes",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "pyreals" | "p" | "pyreal" => Some(Self::Pyreals),
            "notes" | "n" | "trade notes" => Some(Self::TradeNotes),
            _ => None,
        }
    }
}

/// The class of a stack of pyreals.
pub const PYREAL: u32 = 273;

/// Each trade note's class and its face value in pyreals.
pub const NOTES: [(u32, u64); 14] = [
    (2621, 100),
    (2622, 500),
    (2623, 1_000),
    (2624, 5_000),
    (2625, 10_000),
    (7374, 15_000),
    (7375, 20_000),
    (7376, 25_000),
    (2626, 50_000),
    (7377, 75_000),
    (2627, 100_000),
    (20628, 150_000),
    (20629, 200_000),
    (20630, 250_000),
];

/// A trade note's face value, by its class.
#[must_use]
pub fn note_face(class: u32) -> Option<u64> {
    NOTES.iter().find(|(c, _)| *c == class).map(|(_, v)| *v)
}

/// Whether `class` is money: pyreals or a trade note.
#[must_use]
pub fn is_money(class: u32) -> bool {
    class == PYREAL || note_face(class).is_some()
}

/// The owner's price for one unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Price {
    /// In pyreals; trade notes count at their face value.
    pub amount: u64,
    pub coin: Coin,
}

impl Price {
    /// "120 pyreals", "5,000 pyreals in trade notes".
    #[must_use]
    pub fn words(&self, count: u32) -> String {
        let total = self.amount.saturating_mul(u64::from(count));
        match self.coin {
            Coin::Pyreals => money(total),
            Coin::TradeNotes => format!("{} in trade notes", money(total)),
        }
    }
}

/// What a price is kept on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PriceKey {
    /// Every stack of this class and name.
    Kind { class: u32, name: String },
    /// This one item.
    One(u32),
}

impl PriceKey {
    /// The key for `t`: its kind when it stacks, else the item itself.
    #[must_use]
    pub fn of(t: &Thing) -> Self {
        if t.max_stack > 1 {
            Self::Kind {
                class: t.class,
                name: t.name.clone(),
            }
        } else {
            Self::One(t.id)
        }
    }

    /// Whether it prices `t`.
    #[must_use]
    pub fn covers(&self, t: &Thing) -> bool {
        match self {
            Self::Kind { class, name } => (t.class == *class || *class == 0) && t.name == *name,
            Self::One(id) => t.id == *id,
        }
    }

    /// As kept in a file: `kind <class> <name>` or `one <id>`.
    #[must_use]
    pub fn write(&self) -> String {
        match self {
            Self::Kind { class, name } => format!("kind {class} {name}"),
            Self::One(id) => format!("one {id:08X}"),
        }
    }

    #[must_use]
    pub fn read(s: &str) -> Option<Self> {
        let (kind, rest) = s.trim().split_once(' ')?;
        match kind {
            "kind" => {
                let (class, name) = rest.split_once(' ')?;
                let name = name.trim();
                let class = class.parse().ok()?;
                (!name.is_empty()).then(|| Self::Kind {
                    class,
                    name: name.to_owned(),
                })
            }
            "one" => u32::from_str_radix(rest.trim(), 16).ok().map(Self::One),
            _ => None,
        }
    }
}

/// The owner's prices, as set in the Shop tab, and the items added to the stock with no price
/// yet, which are never offered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prices {
    pub rows: BTreeMap<PriceKey, Price>,
    pub unpriced: BTreeSet<PriceKey>,
}

impl Prices {
    /// The row that keeps `t` in the stock with no price yet: its own, else one of its name alone.
    #[must_use]
    pub fn unpriced_of(&self, t: &Thing) -> Option<&PriceKey> {
        self.unpriced.get(&PriceKey::of(t)).or_else(|| {
            self.unpriced.get(&PriceKey::Kind {
                class: 0,
                name: t.name.clone(),
            })
        })
    }

    /// The price on `t` and the row it comes from, if it is for sale: its own row, else a row of
    /// its name alone (class 0), as a list brought from another player names its stock.
    #[must_use]
    pub fn of(&self, t: &Thing) -> Option<(PriceKey, Price)> {
        let own = PriceKey::of(t);
        if let Some(p) = self.rows.get(&own) {
            return Some((own, *p));
        }
        let by_name = PriceKey::Kind {
            class: 0,
            name: t.name.clone(),
        };
        self.rows.get(&by_name).map(|p| (by_name, *p))
    }

    /// One row per line: `<key>\t<amount>\t<coin>`, an amount of 0 for an item with no price yet.
    #[must_use]
    pub fn write(&self) -> String {
        let mut s = String::new();
        for (k, p) in &self.rows {
            s.push_str(&format!("{}\t{}\t{}\n", k.write(), p.amount, p.coin.key()));
        }
        for k in self.unpriced.iter().filter(|k| !self.rows.contains_key(k)) {
            s.push_str(&format!("{}\t0\tpyreals\n", k.write()));
        }
        s
    }

    /// Rows as [`Prices::write`] wrote them; a row it can't read is passed over.
    #[must_use]
    pub fn read(text: &str) -> Self {
        let mut rows = BTreeMap::new();
        let mut unpriced = BTreeSet::new();
        for line in text.lines() {
            let mut f = line.split('\t');
            let (Some(k), Some(a), Some(c)) = (f.next(), f.next(), f.next()) else {
                continue;
            };
            let (Some(k), Ok(amount), Some(coin)) =
                (PriceKey::read(k), a.trim().parse::<u64>(), Coin::parse(c))
            else {
                continue;
            };
            if amount > 0 {
                rows.insert(k, Price { amount, coin });
            } else {
                unpriced.insert(k);
            }
        }
        unpriced.retain(|k| !rows.contains_key(k));
        Self { rows, unpriced }
    }
}

/// Why `t` can't be listed, if it can't.
#[must_use]
pub fn unlistable(t: &Thing) -> Option<&'static str> {
    if t.worn {
        Some("It is worn or wielded.")
    } else if t.attuned {
        Some("It is attuned, so it can't be traded.")
    } else if t.bonded {
        Some("It is bonded, so it can't be traded.")
    } else if t.pack {
        Some("A pack can't be listed.")
    } else if is_money(t.class) {
        Some("Money is what the shop takes, not what it sells.")
    } else {
        None
    }
}

/// One numbered listing, as buyers see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    /// Its number in the list, from 1.
    pub number: u32,
    pub key: PriceKey,
    pub name: String,
    pub class: u32,
    pub icon: u32,
    pub price: Price,
    /// Units carried, over every stack of it.
    pub count: u32,
    /// The carried items that hold it, the largest stack first.
    pub items: Vec<u32>,
    /// It sells by the unit.
    pub stacks: bool,
}

impl Listing {
    /// "2 Sturdy Iron Keys", "a Gold Sword".
    #[must_use]
    pub fn units(&self, n: u32) -> String {
        units(&self.name, n)
    }
}

/// The listings: each priced kind carried, and each priced item that does not stack, numbered in
/// name order. An item in the trade window is still carried, so it still counts.
#[must_use]
pub fn listings(inv: &Inventory, prices: &Prices) -> Vec<Listing> {
    let mut kinds: BTreeMap<PriceKey, Listing> = BTreeMap::new();
    for t in inv.carried() {
        if unlistable(t).is_some() {
            continue;
        }
        let Some((key, price)) = prices.of(t) else {
            continue;
        };
        let l = kinds.entry(key.clone()).or_insert_with(|| Listing {
            number: 0,
            key,
            name: t.name.clone(),
            class: t.class,
            icon: t.icon,
            price,
            count: 0,
            items: Vec::new(),
            stacks: t.max_stack > 1,
        });
        l.count = l.count.saturating_add(t.stack.max(1));
        l.items.push(t.id);
    }
    let mut out: Vec<Listing> = kinds.into_values().collect();
    for l in &mut out {
        l.items
            .sort_by_key(|id| std::cmp::Reverse(inv.items.get(id).map_or(0, |t| t.stack)));
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.key.cmp(&b.key))
    });
    for (i, l) in out.iter_mut().enumerate() {
        l.number = u32::try_from(i + 1).unwrap_or(u32::MAX);
    }
    out
}

/// What a buyer's name for an item finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found<'a> {
    One(&'a Listing),
    /// Several match: their names.
    Several(Vec<String>),
    None,
}

/// The words of a name, lower case, each singular.
fn name_words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(|w| singular(&w.to_lowercase()))
        .collect()
}

/// A word without its plural ending: "keys" to "key", "tapers" to "taper", "bodies" to "body".
fn singular(w: &str) -> String {
    if let Some(s) = w.strip_suffix("ies").filter(|s| s.len() > 1) {
        format!("{s}y")
    } else if let Some(s) = w
        .strip_suffix("es")
        .filter(|s| s.ends_with("sh") || s.ends_with("ch") || s.ends_with('x'))
    {
        s.to_owned()
    } else if let Some(s) = w
        .strip_suffix('s')
        .filter(|s| !s.ends_with('s') && s.len() > 1)
    {
        s.to_owned()
    } else {
        w.to_owned()
    }
}

/// The listing `asked` names: `#3` or `3` by number, else by name (plurals and case aside), else
/// the one listing whose name holds every word asked.
#[must_use]
pub fn find<'a>(list: &'a [Listing], asked: &str) -> Found<'a> {
    let asked = asked.trim();
    let digits = asked.strip_prefix('#').unwrap_or(asked);
    if let Ok(n) = digits.trim().parse::<u32>() {
        return list
            .iter()
            .find(|l| l.number == n)
            .map_or(Found::None, Found::One);
    }
    let want = name_words(asked);
    if want.is_empty() {
        return Found::None;
    }
    let exact: Vec<&Listing> = list
        .iter()
        .filter(|l| name_words(&l.name) == want)
        .collect();
    let holding: Vec<&Listing> = if exact.is_empty() {
        list.iter()
            .filter(|l| {
                let have = name_words(&l.name);
                want.iter().all(|w| have.contains(w))
            })
            .collect()
    } else {
        exact
    };
    match holding.as_slice() {
        [] => Found::None,
        [one] => Found::One(one),
        many => Found::Several(
            many.iter()
                .map(|l| format!("#{} {}", l.number, l.name))
                .collect(),
        ),
    }
}

/// A number with commas: 1,500.
#[must_use]
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// "1 pyreal", "1,500 pyreals".
#[must_use]
pub fn money(n: u64) -> String {
    if n == 1 {
        "1 pyreal".to_owned()
    } else {
        format!("{} pyreals", grouped(n))
    }
}

/// An item's name for more than one: "Sturdy Iron Keys", "Packs of Prismatic Tapers".
#[must_use]
pub fn plural(name: &str) -> String {
    if let Some((head, tail)) = name.split_once(" of ") {
        return format!("{} of {tail}", plural(head));
    }
    let lower = name.to_lowercase();
    if lower.ends_with('s')
        || lower.ends_with("sh")
        || lower.ends_with("ch")
        || lower.ends_with('x')
    {
        if lower.ends_with('s') && !lower.ends_with("ss") {
            return name.to_owned();
        }
        return format!("{name}es");
    }
    let vowel_y = ["ay", "ey", "oy", "uy"].iter().any(|e| lower.ends_with(e));
    match name.strip_suffix('y') {
        Some(stem) if !vowel_y => format!("{stem}ies"),
        _ => format!("{name}s"),
    }
}

/// `n` of `name`: "a Gold Sword", "an Iron Key", "2 Sturdy Iron Keys".
#[must_use]
pub fn units(name: &str, n: u32) -> String {
    if n == 1 {
        let an = name
            .chars()
            .next()
            .is_some_and(|c| "aeiouAEIOU".contains(c));
        format!("{} {name}", if an { "an" } else { "a" })
    } else {
        format!("{} {}", grouped(u64::from(n)), plural(name))
    }
}

/// The carried items added to the stock with no price yet: one item of each, its name, how many
/// and its icon.
#[must_use]
pub fn unpriced(inv: &Inventory, prices: &Prices) -> Vec<(u32, String, u32, u32)> {
    let mut by_key: BTreeMap<&PriceKey, (u32, String, u32, u32)> = BTreeMap::new();
    for t in inv.carried() {
        let Some(k) = prices.unpriced_of(t) else {
            continue;
        };
        if prices.of(t).is_some() || unlistable(t).is_some() {
            continue;
        }
        let row = by_key
            .entry(k)
            .or_insert_with(|| (t.id, t.name.clone(), 0, t.icon));
        row.2 = row.2.saturating_add(t.stack.max(1));
    }
    let mut out: Vec<_> = by_key.into_values().collect();
    out.sort_by_key(|a| a.1.to_lowercase());
    out
}

/// Every carried item that could be listed and is not yet, with why not for those that can't:
/// what the Shop tab offers to add.
#[must_use]
pub fn candidates(inv: &Inventory, prices: &Prices) -> Vec<(u32, String, Option<&'static str>)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for t in inv
        .items
        .values()
        .filter(|t| t.worn || inv.is_pack(t.container))
    {
        let key = PriceKey::of(t);
        if prices.of(t).is_some() || prices.unpriced_of(t).is_some() || !seen.insert(key) {
            continue;
        }
        out.push((t.id, t.name.clone(), unlistable(t)));
    }
    out
}
