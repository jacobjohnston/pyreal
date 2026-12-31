//! JawnTide's account bank: the replies to `/bank`, its log and its two vendor switches, the lines
//! that tell of a change, `/top bank`, and what the shared bank form ([`form`]) is told of it.

use std::sync::LazyLock;

use regex::Regex;

use super::{number, re, too_soon, REST};
use crate::ui::panels::servers::asks::{Asks, Want};
use crate::ui::panels::servers::bank as form;
use crate::ui::panels::servers::bank::{Act, Currency, Said, Takes};
use crate::ui::quiet::ServerAsk;

pub const PYREALS: usize = 0;
const COINS: usize = 6;
const NOTES: usize = 7;

/// A key: it comes out, but is never deposited or sent.
const fn key(name: &'static str) -> Currency {
    Currency {
        name,
        line: name,
        deposit: Takes::No,
        most: Some(100),
        ..Currency::PLAIN
    }
}

const fn money(name: &'static str) -> Currency {
    Currency {
        name,
        line: name,
        send: Takes::Amount,
        ..Currency::PLAIN
    }
}

/// What the bank holds, in the order `/bank` lists it, then the other ways pyreals go in and out.
pub static CURRENCIES: [Currency; 8] = [
    money("Pyreals"),
    money("PK Trophies"),
    money("Luminance"),
    key("Darkbeat's Lost Storage Key"),
    key("Hera's Vault Key"),
    key("Shimmering Skeleton Key"),
    Currency {
        name: "Pyreals as Coins",
        deposit: Takes::No,
        most: Some(2_500_000),
        ..Currency::PLAIN
    },
    Currency {
        name: "Trade Notes",
        deposit: Takes::All,
        sizes: &[
            ("250,000", "250000"),
            ("200,000", "200000"),
            ("150,000", "150000"),
            ("100,000", "100000"),
            ("75,000", "75000"),
            ("50,000", "50000"),
            ("25,000", "25000"),
            ("20,000", "20000"),
            ("15,000", "15000"),
            ("10,000", "10000"),
            ("5,000", "5000"),
            ("1,000", "1000"),
            ("500", "500"),
            ("100", "100"),
        ],
        most: Some(2_000),
        ..Currency::PLAIN
    },
];

/// How many of them have a balance of their own.
pub const HELD: usize = 6;
/// Each one's name in commands.
const WORDS: [&str; HELD] = [
    "pyreals",
    "trophies",
    "luminance",
    "darkbeat",
    "hera",
    "skeleton",
];

/// The command that makes a move.
fn command(m: &form::Move) -> String {
    let n = m.amount.map_or_else(String::new, |n| format!(" {n}"));
    let word = WORDS.get(m.currency).copied().unwrap_or("pyreals");
    match (m.act, m.currency) {
        (Act::Deposit, NOTES) => "/bank deposit notes".to_owned(),
        (Act::Deposit, _) => format!("/bank deposit {word}{n}"),
        (Act::Send, _) => format!("/bank send {word}{n} {}", m.to),
        (Act::Withdraw, COINS) => format!("/bank withdraw pyreals{n} coins"),
        // The bank takes the pyreals the notes are worth.
        (Act::Withdraw, NOTES) => {
            let size = m.size.unwrap_or("250000");
            let worth = m.amount.unwrap_or(1) * size.parse::<i64>().unwrap_or(0);
            format!("/bank withdraw pyreals {worth} notes {size}")
        }
        (Act::Withdraw, _) => format!("/bank withdraw {word}{n}"),
    }
}

pub static RULES: form::Rules = form::Rules {
    currencies: &CURRENCIES,
    also: &[],
    send: "Send",
    everything: Some((
        "/bank deposit",
        "Deposits the pyreal coins and PK Trophies you carry.",
    )),
    wait: 0.0,
    leaves: 0,
    server_asks: true,
    note: "Withdrawn pyreals come as trade notes, with the rest as coins. JawnTide asks you before a send goes.",
    command,
    // Its own lines are read here, with the balance each one gives.
    said: |_| None::<Said>,
    reads: Some(&BANK),
};

pub static BANK: ServerAsk = ServerAsk {
    key: "bank",
    reads: "Reading your bank",
    commands: &["/bank"],
    aliases: &[("/b", 0), ("/bank balance", 0), ("/b balance", 0)],
    give_up: 8.0,
    rest: REST,
    answers: |text, _, _| (balances(text).is_some() || unreachable(text)).then_some(true),
};

pub static LOG: ServerAsk = ServerAsk {
    key: "bank-log",
    reads: "Reading your bank's recent entries",
    commands: &["/bank log 20"],
    aliases: &[],
    give_up: 8.0,
    rest: REST,
    answers: |text, _, _| (log(text).is_some() || unreachable(text)).then_some(true),
};

pub static SALES: ServerAsk = ServerAsk {
    key: "bank-sales",
    reads: "Reading where vendor sales go",
    commands: &["/bank sales"],
    aliases: &[("/b sales", 0)],
    give_up: 8.0,
    rest: REST,
    answers: |text, _, _| sales(text).map(|_| true),
};

pub static PURCHASES: ServerAsk = ServerAsk {
    key: "bank-purchases",
    reads: "Reading how vendors are paid",
    commands: &["/bank purchases"],
    aliases: &[("/b purchases", 0)],
    give_up: 8.0,
    rest: REST,
    answers: |text, _, _| purchases(text).map(|_| true),
};

/// The richest banks, a board for each of the first [`RANKED`] currencies. The server reads each
/// anew once a minute.
pub static RICHEST: ServerAsk = ServerAsk {
    key: "richest",
    reads: "Reading the richest banks",
    commands: &[
        "/top bank pyreals",
        "/top bank trophies",
        "/top bank luminance",
    ],
    aliases: &[("/top bank", 0)],
    give_up: 8.0,
    rest: 60.0,
    answers: |text, which, _| {
        let own = richest(text).is_some_and(|(of, _)| of == which);
        (own || unreachable(text) || too_soon(text).is_some()).then_some(true)
    },
};

/// The currencies `/top bank` ranks.
pub const RANKED: usize = 3;

static LOG_ROW: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(\d\d)-(\d\d) (\d\d):(\d\d) ([^:]+): (.+?) ([+-]?[\d,]+) (\D.*?) \(balance (-?[\d,]+)\)$")
});
static RICHEST_ROW: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d+)\. (.+): ([\d,]+)$"));
// Every change the server gives a new balance with.
static CHANGE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:(?:Deposited|Withdrew|Sent|Paid)|(.+?) sent) ([\d,]+) (Pyreals|PK Trophies|Luminance|Darkbeat's Lost Storage Key|Hera's Vault Key|Shimmering Skeleton Key)\b.* Bank balance: ([\d,]+)\.$",
    )
});
static SALE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^([\d,]+) pyreals from the sale went into your bank\. Bank balance: ([\d,]+)\.")
});
// Changes told with no balance.
static UNTOLD: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"went back into your bank\.$|couldn't be put back; it has been logged|refund couldn't be recorded",
    )
});
static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(?:Your bank has been closed by the staff\.|You can't use the bank |",
        r"The bank is closed to you |The bank can't be used |Finish your trade before using the bank\.|",
        r"Your last bank request is still being processed\.|The bank couldn't be reached\.|",
        r"Your bank doesn't have |You have nothing to deposit\.|You have no .+ to deposit\.|",
        r"You're in the middle of something\. Deposit again|",
        r"You only have [\d,]+ (?:pyreal coins|unused |luminance|PK Trophies|Pyreals)|",
        r"You only have room for [\d,]+ more luminance\.|You can't hold luminance yet\.|",
        r"You can withdraw up to |There's no [\d,]+ trade note\.|That's more than 2,000 notes at once\.|",
        r"The part that doesn't fit the note size |That withdrawal couldn't be made\.|",
        r"You're carrying too much to take that out\.|You don't have enough pack space for that |",
        r"There's no character named |.+ is on your account and already shares this bank\.|",
        r"You already have a question waiting\.|.+ can't be (?:sent through|deposited in) the bank\.)",
    ))
});

fn of_name(name: &str) -> Option<usize> {
    CURRENCIES[..HELD].iter().position(|c| c.name == name)
}

/// The balances of a `/bank` reply, in the order of [`CURRENCIES`].
#[must_use]
pub fn balances(text: &str) -> Option<[Option<i64>; HELD]> {
    let mut lines = text.trim_end().lines();
    if lines.next()?.trim() != "Your bank (shared by every character on your account):" {
        return None;
    }
    let mut out = [None; HELD];
    for line in lines {
        if let Some((name, amount)) = line.trim().rsplit_once(": ") {
            if let Some(i) = of_name(name) {
                out[i] = number(amount);
            }
        }
    }
    out.iter().any(Option::is_some).then_some(out)
}

/// One line of the bank's log, its time as the server gives it, in UTC and without a year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub who: String,
    /// What was done, as the server words it: `deposit`, `send to Brannoc`.
    pub what: String,
    /// More than 0 for what came in.
    pub amount: i64,
    pub currency: String,
    pub balance: i64,
}

impl Entry {
    /// What the entry says was done, for its row.
    #[must_use]
    pub fn label(&self) -> String {
        if let Some(who) = self.what.strip_prefix("send to ") {
            return format!("To {who}");
        }
        if let Some(who) = self.what.strip_prefix("receive from ") {
            return format!("From {who}");
        }
        let mut chars = self.what.chars();
        chars.next().map_or_else(String::new, |c| {
            c.to_uppercase().collect::<String>() + chars.as_str()
        })
    }
}

/// The entries of a `/bank log` reply, newest first; none for a bank with no history.
#[must_use]
pub fn log(text: &str) -> Option<Vec<Entry>> {
    let text = text.trim();
    if text == "Your bank has no history yet." {
        return Some(Vec::new());
    }
    let mut lines = text.lines();
    let head = lines.next()?;
    if !(head.starts_with("Your last ") && head.ends_with(" bank entries (newest first, UTC):")) {
        return None;
    }
    Some(
        lines
            .filter_map(|line| {
                let c = LOG_ROW.captures(line.trim())?;
                Some(Entry {
                    month: c[1].parse().ok()?,
                    day: c[2].parse().ok()?,
                    hour: c[3].parse().ok()?,
                    minute: c[4].parse().ok()?,
                    who: c[5].to_owned(),
                    what: c[6].to_owned(),
                    amount: number(c[7].trim_start_matches('+'))?,
                    currency: c[8].to_owned(),
                    balance: number(&c[9])?,
                })
            })
            .collect(),
    )
}

/// A place among the richest banks: an account, by its highest character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rich {
    pub rank: u32,
    pub name: String,
    pub amount: i64,
}

/// The currency and rows of a `/top bank` reply; no rows while nobody has any.
#[must_use]
pub fn richest(text: &str) -> Option<(usize, Vec<Rich>)> {
    let mut lines = text.trim_end().lines();
    let currency = of_name(lines.next()?.strip_prefix("Top banks: ")?.trim())?;
    let rows = lines
        .filter_map(|line| {
            let c = RICHEST_ROW.captures(line.trim())?;
            Some(Rich {
                rank: c[1].parse().ok()?,
                name: c[2].to_owned(),
                amount: number(&c[3])?,
            })
        })
        .collect();
    Some((currency, rows))
}

/// Whether what vendors pay goes into the bank, as `/bank sales` and its switch say it.
#[must_use]
pub fn sales(text: &str) -> Option<bool> {
    let text = text.trim();
    if text.starts_with("Vendor sales go into your bank.")
        || text.starts_with("Vendor sales now go straight into your bank.")
    {
        return Some(true);
    }
    text.starts_with("Vendor sales pay you in coins")
        .then_some(false)
}

/// What happens when the pack is short at a vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purchases {
    /// The bank pays the rest without asking, as the server starts out.
    Auto,
    /// The server asks first.
    Ask,
    /// Only the pack pays.
    Off,
}

impl Purchases {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Ask, Self::Off];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Pay from the bank",
            Self::Ask => "Ask me first",
            Self::Off => "Never use the bank",
        }
    }

    /// The command that chooses it.
    #[must_use]
    pub const fn command(self) -> &'static str {
        match self {
            Self::Auto => "/bank purchases auto",
            Self::Ask => "/bank purchases ask",
            Self::Off => "/bank purchases off",
        }
    }
}

/// The command that sends what vendors pay to the bank, or gives it as coins.
#[must_use]
pub const fn sales_command(to_bank: bool) -> &'static str {
    if to_bank {
        "/bank sales bank"
    } else {
        "/bank sales coins"
    }
}

/// How a short pack is paid for, as `/bank purchases` and its switch say it.
#[must_use]
pub fn purchases(text: &str) -> Option<Purchases> {
    let text = text.trim();
    if text.starts_with("Vendors don't use your bank.")
        || text.starts_with("Vendors won't use your bank;")
    {
        return Some(Purchases::Off);
    }
    let rest = text.strip_prefix("When your pack is short at a vendor, ")?;
    if rest.starts_with("the rest is paid from your bank without asking") {
        Some(Purchases::Auto)
    } else if rest.starts_with("you're asked whether")
        || rest.starts_with("you'll be asked whether")
    {
        Some(Purchases::Ask)
    } else {
        None
    }
}

/// Whether `text` says the bank could not be read.
#[must_use]
pub fn unreachable(text: &str) -> bool {
    text.trim() == "The bank couldn't be reached. Try again in a moment."
}

/// The bank as last read, and its form.
#[derive(Debug)]
pub struct Bank {
    pub form: form::Bank,
    pub log: Option<Vec<Entry>>,
    pub sales: Option<bool>,
    pub purchases: Option<Purchases>,
    pub richest: [Option<Vec<Rich>>; RANKED],
    /// The currency whose richest banks are shown.
    pub board: usize,
    pub log_scroll: f32,
    pub board_scroll: f32,
}

impl Default for Bank {
    fn default() -> Self {
        Self {
            form: form::Bank::new(&RULES),
            log: None,
            sales: None,
            purchases: None,
            richest: [None, None, None],
            board: 0,
            log_scroll: 0.0,
            board_scroll: 0.0,
        }
    }
}

impl Bank {
    /// What the page is read with. The switches are read once: a change of theirs says itself.
    #[must_use]
    pub fn wants(&self) -> Vec<Want> {
        let mut out = vec![
            Want::new(&BANK),
            Want::new(&LOG),
            Want::of(&RICHEST, self.board),
        ];
        if self.sales.is_none() {
            out.push(Want::new(&SALES));
        }
        if self.purchases.is_none() {
            out.push(Want::new(&PURCHASES));
        }
        out
    }

    /// One System message at `now`; whether it was the bank's. A change has the log read again
    /// while the page is `shown`.
    pub fn hear(&mut self, text: &str, now: f64, shown: bool, asks: &mut Asks) -> bool {
        let text = text.trim();
        if balances(text).is_some() {
            self.form.read(&[text.to_owned()]);
        } else if let Some(entries) = log(text) {
            self.log = Some(entries);
        } else if let Some((i, rows)) = richest(text) {
            if let Some(board) = self.richest.get_mut(i) {
                *board = Some(rows);
            }
        } else if let Some(to_bank) = sales(text) {
            self.sales = Some(to_bank);
        } else if let Some(how) = purchases(text) {
            self.purchases = Some(how);
        } else if let Some((i, balance)) = change(text) {
            self.form.balances[i] = Some(balance);
            self.moved(text, now);
            if shown {
                asks.after_change(Want::new(&LOG), now);
            }
        } else if UNTOLD.is_match(text) {
            self.moved(text, now);
            asks.after_change(Want::new(&BANK), now);
        } else if REFUSED.is_match(text) {
            self.form.refused = Some(text.to_owned());
        } else {
            return false;
        }
        true
    }

    fn moved(&mut self, text: &str, now: f64) {
        self.form.refused = None;
        self.form.said.push_front((now, text.to_owned()));
        self.form.said.truncate(50);
    }
}

/// The currency and new balance of a line that tells of a change.
fn change(text: &str) -> Option<(usize, i64)> {
    if let Some(c) = SALE.captures(text) {
        return Some((PYREALS, number(&c[2])?));
    }
    let c = CHANGE.captures(text)?;
    Some((of_name(&c[3])?, number(&c[4])?))
}

#[cfg(test)]
mod tests {
    use super::{form, log, richest, Act, Asks, Bank, Purchases, BANK, CURRENCIES, LOG, RULES};

    const REPLY: &str = "Your bank (shared by every character on your account):\n  Pyreals: 4,812,500\n  PK Trophies: 318\n  Luminance: 12,400,000\n  Darkbeat's Lost Storage Key: 0\n  Hera's Vault Key: 2\n  Shimmering Skeleton Key: 0";

    #[test]
    fn one_reply_reads_all_six_balances() {
        let mut b = Bank::default();
        assert!(b.hear(REPLY, 4.0, false, &mut Asks::default()));
        assert_eq!(
            b.form.balances,
            [
                Some(4_812_500),
                Some(318),
                Some(12_400_000),
                Some(0),
                Some(2),
                Some(0),
                None,
                None
            ]
        );
        // Without the header a balance means nothing.
        for not in ["Luminance: 5", "  Pyreals: 1", "[BANK] Luminance: 5"] {
            assert!(!b.hear(not, 5.0, false, &mut Asks::default()), "{not}");
        }
        assert_eq!(b.form.balances[2], Some(12_400_000));
    }

    #[test]
    fn a_change_line_moves_its_own_balance_and_the_open_page_reads_the_log() {
        let mut b = Bank::default();
        b.hear(REPLY, 0.0, false, &mut Asks::default());
        b.hear(
            "Your bank has no history yet.",
            0.0,
            false,
            &mut Asks::default(),
        );
        for (line, i, balance) in [
            ("Deposited 5 PK Trophies. Bank balance: 323.", 1, 323),
            (
                "Deposited 500,000 Pyreals in trade notes. Bank balance: 5,312,500.",
                0,
                5_312_500,
            ),
            ("Withdrew 1 Hera's Vault Key. Bank balance: 1.", 4, 1),
            (
                "Withdrew 3 Pyreals. 2 didn't fit and went back into the bank. Bank balance: 90.",
                0,
                90,
            ),
            ("Sent 25 PK Trophies to Sel of Arwic. Bank balance: 7.", 1, 7),
            (
                "Ondrick sent 25 PK Trophies to your bank. Bank balance: 32.",
                1,
                32,
            ),
            ("Paid 60 Pyreals from your bank. Bank balance: 30.", 0, 30),
            ("1,000 pyreals from the sale went into your bank. Bank balance: 1,030. (/bank sales coins to get coins instead)", 0, 1_030),
        ] {
            let mut asks = Asks::default();
            assert!(b.hear(line, 1.0, true, &mut asks), "{line}");
            assert_eq!(b.form.balances[i], Some(balance), "{line}");
            assert!(asks.reading((&LOG, 0)), "{line}");
            assert!(!asks.reading((&BANK, 0)), "the balance came with it: {line}");
            let mut asks = Asks::default();
            b.hear(line, 1.0, false, &mut asks);
            assert_eq!(asks.busy(), None, "nothing is asked with the page closed");
        }
        let mut asks = Asks::default();
        let line = "The purchase was cancelled (no room). 60 Pyreals went back into your bank.";
        assert!(b.hear(line, 2.0, false, &mut asks));
        assert!(asks.reading((&BANK, 0)), "no balance came with it");
    }

    #[test]
    fn the_log_reads_who_did_what_and_what_was_left() {
        let entries = log("Your last 3 bank entries (newest first, UTC):\n  12-26 18:12 Ansel Reed: withdraw -250,000 Pyreals (balance 4,812,500)\n  12-26 17:30 Ansel Reed: receive from Ondrick +25 PK Trophies (balance 318)\n  12-25 09:05 Wren Reed: send to Sel of Arwic -10 PK Trophies (balance 293)").expect("a log");
        assert_eq!(entries.len(), 3);
        let first = &entries[0];
        assert_eq!(
            (first.month, first.day, first.hour, first.minute),
            (12, 26, 18, 12)
        );
        assert_eq!((first.who.as_str(), first.amount), ("Ansel Reed", -250_000));
        assert_eq!(
            (first.currency.as_str(), first.balance),
            ("Pyreals", 4_812_500)
        );
        assert_eq!(
            entries.iter().map(super::Entry::label).collect::<Vec<_>>(),
            ["Withdraw", "From Ondrick", "To Sel of Arwic"]
        );
        let market = log("Your last 1 bank entries (newest first, UTC):\n  12-26 18:12 Ansel Reed: market bid -5 PK Trophies (balance 0)").expect("a log");
        assert_eq!(
            (market[0].what.as_str(), market[0].amount),
            ("market bid", -5)
        );
        assert_eq!(log("Your bank has no history yet."), Some(Vec::new()));
        assert_eq!(log("Your last chance"), None);
    }

    #[test]
    fn the_richest_banks_are_read_by_currency() {
        let (of, rows) =
            richest("Top banks: PK Trophies\n   1. Corvane: 2,418\n  25. Sel of Arwic: 90")
                .expect("a board");
        assert_eq!(CURRENCIES[of].name, "PK Trophies");
        assert_eq!((rows[1].rank, rows[1].name.as_str()), (25, "Sel of Arwic"));
        assert_eq!(rows[0].amount, 2_418);
        assert_eq!(
            richest("Top banks: Luminance\n  (nobody yet)"),
            Some((2, Vec::new()))
        );
        assert_eq!(richest("Top banks: Gold"), None);
    }

    #[test]
    fn the_vendor_switches_are_read_when_asked_and_when_changed() {
        let mut b = Bank::default();
        for (line, on) in [
            ("Vendor sales go into your bank. /bank sales coins pays you in coins again.", true),
            ("Vendor sales pay you in coins (the default). /bank sales bank sends them to your bank instead.", false),
            ("Vendor sales now go straight into your bank. (/bank sales coins to get coins in your pack again)", true),
            ("Vendor sales pay you in coins, in your pack (the default). (/bank sales bank to send them to your bank instead)", false),
        ] {
            assert!(b.hear(line, 0.0, false, &mut Asks::default()), "{line}");
            assert_eq!(b.sales, Some(on), "{line}");
        }
        for (line, how) in [
            ("Vendors don't use your bank. /bank purchases ask (with a popup) or /bank purchases auto (no popup) turns it on.", Purchases::Off),
            ("When your pack is short at a vendor, the rest is paid from your bank without asking (the default). /bank purchases ask for a popup, /bank purchases off: never.", Purchases::Auto),
            ("When your pack is short at a vendor, you're asked whether to pay the rest from your bank. /bank purchases auto: no popup, /bank purchases off: never.", Purchases::Ask),
            ("Vendors won't use your bank; purchases use only what's in your pack. (/bank purchases ask or /bank purchases auto to turn it back on)", Purchases::Off),
            ("When your pack is short at a vendor, you'll be asked whether to pay the rest from your bank. (/bank purchases auto: no popup, /bank purchases off: never)", Purchases::Ask),
        ] {
            assert!(b.hear(line, 0.0, false, &mut Asks::default()), "{line}");
            assert_eq!(b.purchases, Some(how), "{line}");
        }
    }

    #[test]
    fn a_refusal_is_kept_until_the_bank_moves_something() {
        let mut b = Bank::default();
        for line in [
            "The bank is closed to you while you're PK tagged.",
            "The bank can't be used in an arena.",
            "Your bank doesn't have 5 PK Trophies. Nothing was sent.",
            "Hera's Vault Key can't be deposited in the bank. Any you already banked can still be withdrawn.",
            "You don't have enough pack space for that (12 slots needed).",
            "Wren Reed is on your account and already shares this bank.",
        ] {
            assert!(b.hear(line, 0.0, false, &mut Asks::default()), "{line}");
            assert_eq!(b.form.refused.as_deref(), Some(line));
        }
        b.hear(
            "Deposited 5 PK Trophies. Bank balance: 5.",
            1.0,
            false,
            &mut Asks::default(),
        );
        assert_eq!(b.form.refused, None);
        assert!(!b.hear("You only have 3 arrows.", 2.0, false, &mut Asks::default()));
    }

    #[test]
    fn the_form_sends_only_what_the_bank_takes() {
        let mut b = form::Bank::new(&RULES);
        b.read(&[REPLY.to_owned()]);
        let mut go = |act, name: &str, typed: &str, size, to: &str| {
            b.currency = CURRENCIES
                .iter()
                .position(|c| c.name == name)
                .expect("a currency");
            (b.act, b.amount, b.size, b.to) = (act, typed.into(), size, to.into());
            b.ready().map(|m| (RULES.command)(&m))
        };
        for (act, name, typed, size, to, sent) in [
            (
                Act::Deposit,
                "PK Trophies",
                "25",
                0,
                "",
                "/bank deposit trophies 25",
            ),
            (Act::Deposit, "Pyreals", "", 0, "", "/bank deposit pyreals"),
            (
                Act::Deposit,
                "Trade Notes",
                "",
                0,
                "",
                "/bank deposit notes",
            ),
            (
                Act::Withdraw,
                "Pyreals",
                "2m",
                0,
                "",
                "/bank withdraw pyreals 2000000",
            ),
            (
                Act::Withdraw,
                "Pyreals as Coins",
                "50k",
                0,
                "",
                "/bank withdraw pyreals 50000 coins",
            ),
            (
                Act::Withdraw,
                "Trade Notes",
                "5",
                3,
                "",
                "/bank withdraw pyreals 500000 notes 100000",
            ),
            (
                Act::Withdraw,
                "Hera's Vault Key",
                "2",
                0,
                "",
                "/bank withdraw hera 2",
            ),
            (
                Act::Send,
                "PK Trophies",
                "25",
                0,
                " Sel  of Arwic ",
                "/bank send trophies 25 Sel of Arwic",
            ),
        ] {
            assert_eq!(go(act, name, typed, size, to).as_deref(), Ok(sent));
        }
        for key in &CURRENCIES[3..6] {
            assert!(go(Act::Deposit, key.name, "1", 0, "").is_err());
            assert!(go(Act::Send, key.name, "1", 0, "Ondrick").is_err());
        }
        assert!(go(Act::Send, "PK Trophies", "25", 0, " ").is_err());
        assert!(go(Act::Withdraw, "Pyreals as Coins", "2,500,001", 0, "").is_err());
        assert!(go(Act::Withdraw, "Trade Notes", "2,001", 0, "").is_err());
    }
}
