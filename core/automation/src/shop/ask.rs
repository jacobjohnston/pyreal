//! What a buyer's tell asks of the Shop: `list`, `price <item>`, `buy <item>` and
//! `buy <count> <item>`, with `help` and `cancel`. Anything else is not understood, and the shop
//! never says a buyer's words back.

/// What a tell asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    Help,
    /// The stock, from page 1.
    List(u32),
    /// One item's price, by its name or number as told.
    Price(String),
    /// Buy `count` of an item, by its name or number as told.
    Buy {
        count: u32,
        item: String,
    },
    /// Call off the buyer's sale, or leave the line.
    Cancel,
    Unknown,
}

/// The longest tell read: a longer one is not a command.
pub const LONGEST: usize = 120;
/// The most units one `buy` asks for.
pub const MOST_UNITS: u32 = 10_000;

/// Read a tell.
#[must_use]
pub fn read(text: &str) -> Asked {
    let text = text.trim();
    if text.chars().count() > LONGEST || text.chars().any(char::is_control) {
        return Asked::Unknown;
    }
    let text = text.trim_start_matches(['!', '/']).trim();
    let (verb, rest) = text.split_once(' ').unwrap_or((text, ""));
    let rest = rest.trim().trim_matches(['"', '\'']).trim();
    match verb.to_lowercase().as_str() {
        "help" | "?" | "hi" | "hello" | "shop" if rest.is_empty() => Asked::Help,
        "list" | "stock" | "menu" => match rest {
            "" => Asked::List(1),
            n => n
                .parse::<u32>()
                .ok()
                .filter(|p| *p >= 1)
                .map_or(Asked::Unknown, Asked::List),
        },
        "price" | "cost" if !rest.is_empty() => Asked::Price(rest.to_owned()),
        "buy" if !rest.is_empty() => {
            let (first, tail) = rest.split_once(' ').unwrap_or((rest, ""));
            let tail = tail.trim();
            match first.parse::<u32>() {
                // `buy 3 sturdy iron keys`; `buy 3` alone names no item.
                Ok(n) if !tail.is_empty() => {
                    if n == 0 || n > MOST_UNITS {
                        Asked::Unknown
                    } else {
                        Asked::Buy {
                            count: n,
                            item: tail.to_owned(),
                        }
                    }
                }
                Ok(_) => Asked::Unknown,
                Err(_) => Asked::Buy {
                    count: 1,
                    item: rest.to_owned(),
                },
            }
        }
        "cancel" | "stop" | "nevermind" | "nvm" if rest.is_empty() => Asked::Cancel,
        _ => Asked::Unknown,
    }
}
