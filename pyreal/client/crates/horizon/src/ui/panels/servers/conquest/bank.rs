//! Conquest's bank as the shared page's rules, and the luminance its readings show was earned.
//! Most of its change lines carry no `[BANK]` tag and no balance, so a change reads `/b` again.

use std::sync::LazyLock;

use regex::Regex;

use super::super::bank::{Act, Currency, Move, Rules, Said, Takes};
use super::super::shell::{inside, View};
use super::{commas, number, re, wait_seconds};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::quiet::ServerAsk;

pub static ASK: ServerAsk = ServerAsk {
    key: "bank",
    reads: "Reading your bank",
    commands: &["/b"],
    aliases: &[
        ("/b b", 0),
        ("/b balance", 0),
        ("/bank b", 0),
        ("/bank balance", 0),
    ],
    give_up: 8.0,
    rest: 3.0,
    // No line of it is known to be the last.
    answers: |text, _, _| ROW.is_match(text.trim()).then_some(false),
};

/// The trade notes it pays out, with the word its command takes for each.
const NOTES: [(&str, &str); 14] = [
    ("250,000 (MMD)", "MMD"),
    ("200,000 (MM)", "MM"),
    ("150,000 (MD)", "MD"),
    ("100,000 (M)", "M"),
    ("75,000 (DCCL)", "DCCL"),
    ("50,000 (D)", "D"),
    ("25,000 (CCL)", "CCL"),
    ("20,000 (CC)", "CC"),
    ("15,000 (CL)", "CL"),
    ("10,000 (C)", "C"),
    ("5,000 (L)", "L"),
    ("1,000 (X)", "X"),
    ("500 (V)", "V"),
    ("100 (I)", "I"),
];

/// Each currency's letter in the commands: the words the server's help gives do nothing.
const LETTERS: [&str; 7] = ["p", "l", "c", "e", "s", "k", "n"];

/// The places of what the Overview and the Augmentations page show.
pub const PYREALS: usize = 0;
pub const LUMINANCE: usize = 1;
pub const COINS: usize = 2;
pub const KEYS: usize = 5;

pub static RULES: Rules = Rules {
    currencies: &[
        Currency {
            name: "Pyreals",
            line: "Pyreals",
            send: Takes::Amount,
            ..Currency::PLAIN
        },
        Currency {
            name: "Luminance",
            line: "Luminance",
            withdraw: Takes::No,
            send: Takes::Amount,
            ..Currency::PLAIN
        },
        Currency {
            name: "Conquest Coins",
            line: "Conquest Coins",
            deposit: Takes::All,
            ..Currency::PLAIN
        },
        Currency {
            name: "Event Tokens (Dragon Coins)",
            line: "Event Tokens",
            deposit: Takes::All,
            ..Currency::PLAIN
        },
        Currency {
            name: "Soul Fragments",
            line: "Soul Fragments",
            deposit: Takes::All,
            ..Currency::PLAIN
        },
        Currency {
            name: "Legendary Keys",
            line: "Legendary Keys",
            deposit: Takes::All,
            send: Takes::Amount,
            ..Currency::PLAIN
        },
        // Notes go in only with everything else, as the pyreals they are worth.
        Currency {
            name: "Trade Notes",
            deposit: Takes::No,
            sizes: &NOTES,
            ..Currency::PLAIN
        },
    ],
    also: &["Daily Transfer", "Daily Receive"],
    send: "Transfer",
    everything: Some((
        "/b d",
        "Deposits the pyreals, trade notes, peas, luminance, coins, tokens, fragments and keys you carry.",
    )),
    wait: 5.0,
    leaves: 1,
    server_asks: false,
    note: "Pyreals, luminance and legendary keys can go to another character. Coins, tokens and fragments stay with you. Luminance cannot be withdrawn.",
    command,
    said,
    reads: Some(&ASK),
};

fn command(m: &Move) -> String {
    let letter = LETTERS[m.currency];
    let n = m.amount.map_or_else(String::new, |n| format!(" {n}"));
    let size = m.size.map_or_else(String::new, |s| format!(" {s}"));
    match m.act {
        Act::Deposit => format!("/b d {letter}{n}"),
        Act::Withdraw => format!("/b w {letter}{size}{n}"),
        // The server takes the name between quotes as one word.
        Act::Send => format!("/b t {letter}{n} \"{}\"", m.to),
    }
}

/// Whether the typed `line` is one the server's wait starts from: it takes these words in lower
/// case alone, and showing the balances starts none.
pub fn moves(line: &str) -> bool {
    let Some(line) = line.trim().strip_prefix(['/', '@']) else {
        return false;
    };
    let mut words = line.split_whitespace();
    words
        .next()
        .is_some_and(|w| ["b", "bank"].iter().any(|c| w.eq_ignore_ascii_case(c)))
        && matches!(
            words.next(),
            Some("d" | "deposit" | "w" | "withdraw" | "t" | "transfer")
        )
}

static ROW: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^\[BANK\] (?:Your balances:|[A-Z][A-Za-z '()\[\]\-]*: -?[\d,]+(?: / .*)?)$")
});
static BANKED: LazyLock<Regex> = LazyLock::new(|| re(r"^\[BANK\] Luminance: (-?[\d,]+)$"));
/// Luminance that a line tells of: in, or out to another.
static MOVED_IN: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:Deposited|Received) ([\d,]+) luminance(?: from .+)?$"));
static MOVED_OUT: LazyLock<Regex> = LazyLock::new(|| re(r"^Transferred ([\d,]+) Luminance to .+$"));
static CHANGED: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(?:Deposited [\d,]+ (?:pyreals|pyreal peas|pyreals worth of trade notes|luminance",
        r"|legendary keys|Conquest Coins|Soul Fragments|Dragon Coins)$",
        r"|Deposited all (?:pyreals|luminance|event tokens|conquest coins|soul fragments",
        r"|Pyreals, Trade Notes, .* and Keys)!$",
        r"|Withdrew [\d,]+ (?:pyreals|legendary keys|Conquest Coins|soul fragments|Dragon Coins)",
        r"(?:$| as \(| - | \(partial - )",
        r"|\[BANK\] Withdrew [\d,]+ [\d,]+ pyreal trade notes ",
        r"|Transferred [\d,]+ (?:Pyreals|Luminance|Legendary Keys) to ",
        r"|Received [\d,]+ (?:Pyreals|luminance|Legendary Keys) from )"
    ))
});
static WAIT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^You must wait (-?\d+) more second\(s\) before using this bank command again\.$")
});
static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(?:Insufficient banked |Transfer failed: |Daily transfer limit: ",
        r"|Character '.*' not found\.$|.+ can only receive [\d,]+ more luminance today ",
        r"|You don't have enough .* banked|You cannot transfer .* to yourself\.$",
        r"|.* luminance flagged yet|Failed to (?:create|add) .* check pack space",
        r"|Luminance cannot be withdrawn\.|Invalid amount\. |Amount must be ",
        r"|Specify (?:amount|number of) |Cannot deposit while busy\.|Warning: Requested ",
        r"|\[BANK\] (?:Error creating|Inventory full|Too many parameters))"
    ))
});

/// What a line says of a move. One that found nothing of a kind to deposit says nothing here:
/// depositing everything has one for each kind that was not carried.
fn said(text: &str) -> Option<Said> {
    let text = text.trim();
    if CHANGED.is_match(text) {
        return Some(Said::Moved);
    }
    if let Some(c) = WAIT.captures(text) {
        return Some(Said::Wait(wait_seconds(number(&c[1])?)));
    }
    REFUSED.is_match(text).then_some(Said::Refused)
}

/// The luminance the bank's readings show was earned: the server banks it unseen, so nothing
/// after the last reading is in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Luminance {
    /// When it was first read, and the last reading with when.
    first: Option<f64>,
    last: Option<(i64, f64)>,
    /// What moved in and out since the last reading.
    moved: i64,
    pub earned: i64,
}

impl Luminance {
    /// One server line at `now`.
    pub fn hear(&mut self, text: &str, now: f64) {
        let text = text.trim();
        let n = |c: &regex::Captures<'_>| number(&c[1]).unwrap_or(0);
        if let Some(c) = BANKED.captures(text) {
            self.read(n(&c), now);
        } else if let Some(c) = MOVED_IN.captures(text) {
            self.moved += n(&c);
        } else if let Some(c) = MOVED_OUT.captures(text) {
            self.moved -= n(&c);
        }
    }

    /// Paid from the bank.
    pub const fn spent(&mut self, n: i64) {
        self.moved -= n;
    }

    fn read(&mut self, n: i64, now: f64) {
        if let Some((last, _)) = self.last {
            // Less than what moved explains was spent, which is not earned less.
            self.earned += (n - last - self.moved).max(0);
        }
        self.moved = 0;
        self.first.get_or_insert(now);
        self.last = Some((n, now));
    }

    /// Seconds from the first reading to the last.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        self.first
            .zip(self.last)
            .map_or(0.0, |(first, (_, last))| last - first)
    }

    /// Luminance an hour, once the readings are a minute apart.
    #[must_use]
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    pub fn per_hour(&self) -> Option<i64> {
        let seconds = self.seconds();
        (seconds >= 60.0).then(|| (self.earned as f64 * 3600.0 / seconds).round() as i64)
    }

    /// Its card under the balances, in `r`.
    pub fn draw(&self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let note = v.p.wrap(&v.st.dim, COUNTED, r.w - 28.0 * k);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
        let h = 24.0 * k + 40.0 * k + 16.0 * k * note.len() as f32;
        if r.h < h + 24.0 * k {
            return;
        }
        v.titled(r.x, r.y, "icon.luminance", "Luminance");
        let card = Rect::new(r.x, r.y + 24.0 * k, r.w, h);
        kit::card(v.p, card);
        let c = inside(card, k);
        let mut y = c.y;
        for (name, value) in self.rows() {
            let at = Rect::new(c.x, y, c.w, 18.0 * k);
            v.p.text_in(&v.st.dim, at, Align::Left, &name);
            v.p.text_in(&v.st.text, at, Align::Right, &value);
            y += 18.0 * k;
        }
        v.para(c.x, y + 4.0 * k, c.w, COUNTED);
    }

    /// What it says of itself, on the Bank page and the Overview.
    #[must_use]
    pub fn rows(&self) -> [(String, String); 2] {
        let hour = self
            .per_hour()
            .map_or_else(|| "Not known yet".to_owned(), commas);
        [
            ("Earned this session".to_owned(), commas(self.earned)),
            ("Per hour".to_owned(), hour),
        ]
    }
}

/// How the luminance is counted.
pub const COUNTED: &str =
    "Counted from your first bank reading to your latest. Press Refresh for a new reading.";
