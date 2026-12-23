//! The Trade Shop's settings and its listings (RynthAi's `TradeShopSettings`), kept in the
//! character file's `[trade_shop]` table. The shop's switch is never kept: each login starts with
//! the shop off.

use super::money::Rates;

pub const MIN_ADVERTISE_SECS: u32 = 300;
pub const MAX_ADVERTISE_SECS: u32 = 3600;
pub const DEFAULT_ADVERTISE_SECS: u32 = 600;

/// How a sale is handed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// The item is in this character's pack, and the shop puts it in the trade window.
    #[default]
    Stock,
    /// A listing another character holds: the shop checks the payment, the player accepts by
    /// hand and hands the item over.
    Text,
}

impl Mode {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Stock => "stock",
            Self::Text => "text",
        }
    }
}

/// Where the shop advertises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Channel {
    #[default]
    Trade,
    General,
    Lfg,
    Roleplay,
    Society,
    Local,
}

impl Channel {
    pub const ALL: [Self; 6] = [
        Self::Trade,
        Self::General,
        Self::Lfg,
        Self::Roleplay,
        Self::Society,
        Self::Local,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Trade => "Trade",
            Self::General => "General",
            Self::Lfg => "LFG",
            Self::Roleplay => "Roleplay",
            Self::Society => "Society",
            Self::Local => "Local",
        }
    }

    /// The chat command its lines go by; none for saying it where the character stands.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Trade => "/ct ",
            Self::General => "/cg ",
            Self::Lfg => "/clfg ",
            Self::Roleplay => "/crp ",
            Self::Society => "/cs ",
            Self::Local => "",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(
            match s
                .trim()
                .trim_start_matches('/')
                .to_ascii_lowercase()
                .as_str()
            {
                "trade" | "ct" => Self::Trade,
                "general" | "cg" => Self::General,
                "lfg" | "clfg" => Self::Lfg,
                "roleplay" | "rp" | "crp" => Self::Roleplay,
                "society" | "cs" => Self::Society,
                "local" | "say" | "s" => Self::Local,
                _ => return None,
            },
        )
    }
}

/// One listing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    /// The item's name when it was listed, or the name typed for a text listing.
    pub name: String,
    /// A text listing's words to the buyer once they have paid.
    pub description: String,
    pub price: u64,
    /// The item it was listed from, the only one it sells; 0 for a text listing.
    pub object: u32,
    /// Its class when listed; 0 asks only the name to match.
    pub class: u32,
    /// The stack's size when listed; 0 for one that does not stack. The stack sold is that size.
    pub stack: u32,
    /// For a text listing, who holds it (the seller sees it).
    pub held_by: String,
    /// Off: listed but not for sale.
    pub enabled: bool,
}

impl Listing {
    #[must_use]
    pub fn label(&self) -> String {
        let name = if self.name.is_empty() {
            "(unnamed)"
        } else {
            self.name.as_str()
        };
        if self.stack > 1 {
            format!("{name} (stack of {})", self.stack)
        } else {
            name.to_owned()
        }
    }
}

/// The shop's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopSettings {
    /// The shop is on. Never kept.
    pub enabled: bool,
    pub mode: Mode,
    /// On: the shop readies each sale and waits for the player's Accept Sale. Off: it accepts a
    /// checked sale of an item in the pack itself.
    pub confirm_each_sale: bool,
    pub rates: Rates,
    pub listings: Vec<Listing>,
    pub advertise: bool,
    pub channel: Channel,
    pub advertise_secs: u32,
    pub prefix: String,
}

impl Default for ShopSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: Mode::Stock,
            confirm_each_sale: true,
            rates: Rates::default(),
            listings: Vec::new(),
            advertise: false,
            channel: Channel::Trade,
            advertise_secs: DEFAULT_ADVERTISE_SECS,
            prefix: String::new(),
        }
    }
}

#[must_use]
pub fn clamp_advertise_secs(secs: u32) -> u32 {
    secs.clamp(MIN_ADVERTISE_SECS, MAX_ADVERTISE_SECS)
}

impl ShopSettings {
    /// The listings for sale now: on, priced and named.
    #[must_use]
    pub fn for_sale(&self) -> Vec<Listing> {
        self.listings
            .iter()
            .filter(|l| l.enabled && l.price > 0 && !l.name.trim().is_empty())
            .cloned()
            .collect()
    }

    /// The settings from the character file's table.
    #[must_use]
    pub fn from_table(t: &toml::Table) -> Self {
        let mut s = Self::default();
        let int = |t: &toml::Table, k: &str| {
            t.get(k)
                .and_then(toml::Value::as_integer)
                .and_then(|n| u64::try_from(n).ok())
        };
        let text = |t: &toml::Table, k: &str| {
            t.get(k)
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let flag = |t: &toml::Table, k: &str, d: bool| {
            t.get(k).and_then(toml::Value::as_bool).unwrap_or(d)
        };
        if t.get("mode").and_then(toml::Value::as_str) == Some(Mode::Text.key()) {
            s.mode = Mode::Text;
        }
        s.confirm_each_sale = flag(t, "confirm_each_sale", true);
        s.rates.pyreals = flag(t, "pyreals", true);
        s.rates.notes = flag(t, "notes", true);
        s.rates.keys = flag(t, "keys", true);
        if let Some(k) = int(t, "pyreals_per_key") {
            s.rates.per_key = k;
        }
        s.advertise = flag(t, "advertise", false);
        if let Some(c) = t
            .get("channel")
            .and_then(toml::Value::as_str)
            .and_then(Channel::parse)
        {
            s.channel = c;
        }
        if let Some(secs) = int(t, "advertise_seconds") {
            s.advertise_secs = clamp_advertise_secs(u32::try_from(secs).unwrap_or(u32::MAX));
        }
        s.prefix = text(t, "prefix");
        s.listings = t
            .get("listing")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_table)
            .map(|r| Listing {
                name: text(r, "name"),
                description: text(r, "description"),
                price: int(r, "price").unwrap_or(0),
                object: int(r, "object")
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0),
                class: int(r, "class")
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0),
                stack: int(r, "stack")
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0),
                held_by: text(r, "held_by"),
                enabled: flag(r, "enabled", true),
            })
            .collect();
        s
    }

    /// The table kept in the character file: what differs from the defaults, and the listings.
    #[must_use]
    pub fn to_table(&self) -> toml::Table {
        let d = Self::default();
        let mut t = toml::Table::new();
        let num = |v: u64| toml::Value::Integer(i64::try_from(v).unwrap_or(i64::MAX));
        if self.mode != d.mode {
            t.insert("mode".into(), self.mode.key().into());
        }
        for (k, v, dv) in [
            ("pyreals", self.rates.pyreals, true),
            ("notes", self.rates.notes, true),
            ("keys", self.rates.keys, true),
            ("advertise", self.advertise, false),
            ("confirm_each_sale", self.confirm_each_sale, true),
        ] {
            if v != dv {
                t.insert(k.into(), v.into());
            }
        }
        if self.rates.per_key != d.rates.per_key {
            t.insert("pyreals_per_key".into(), num(self.rates.per_key));
        }
        if self.channel != d.channel {
            t.insert(
                "channel".into(),
                self.channel.name().to_ascii_lowercase().into(),
            );
        }
        if self.advertise_secs != d.advertise_secs {
            t.insert(
                "advertise_seconds".into(),
                num(u64::from(self.advertise_secs)),
            );
        }
        if !self.prefix.is_empty() {
            t.insert("prefix".into(), self.prefix.clone().into());
        }
        let rows: Vec<toml::Value> = self
            .listings
            .iter()
            .map(|l| {
                let mut r = toml::Table::new();
                r.insert("name".into(), l.name.clone().into());
                r.insert("price".into(), num(l.price));
                for (k, v) in [("description", &l.description), ("held_by", &l.held_by)] {
                    if !v.is_empty() {
                        r.insert(k.into(), v.clone().into());
                    }
                }
                for (k, v) in [("object", l.object), ("class", l.class), ("stack", l.stack)] {
                    if v != 0 {
                        r.insert(k.into(), num(u64::from(v)));
                    }
                }
                if !l.enabled {
                    r.insert("enabled".into(), false.into());
                }
                toml::Value::Table(r)
            })
            .collect();
        if !rows.is_empty() {
            t.insert("listing".into(), rows.into());
        }
        t
    }
}
