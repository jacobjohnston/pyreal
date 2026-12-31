//! The bank: the currencies `/b` knows, the balances the server pushes, and what it says to a
//! move. The page is the servers' shared one ([`crate::ui::panels::servers::bank`]).

use std::sync::LazyLock;

use regex::Regex;

use super::re;
use crate::ui::panels::servers::bank::{Act, Bank, Currency, Move, Rules, Said, Takes};
use crate::ui::quiet::ServerAsk;

/// Reads the balances, for the Saved Experience the server does not push.
pub static ASK: ServerAsk = ServerAsk {
    key: "bank",
    reads: "Reading your bank",
    commands: &["/b"],
    aliases: &[("/bank", 0)],
    give_up: 10.0,
    rest: 5.0,
    answers: |text, _, so_far| {
        if so_far.is_empty() {
            return (text.trim() == HEADER).then_some(false);
        }
        let name = BALANCE.captures(text.trim())?;
        Some(&name[1] == "Enlightenment Tokens")
    },
};

const HEADER: &str = "[BANK] Your balances are:";

/// The trade notes the bank makes from banked pyreals, and the word `/b` knows each by.
const NOTES: [(&str, &str); 10] = [
    ("I (100)", "i"),
    ("V (500)", "v"),
    ("X (1,000)", "x"),
    ("L (5,000)", "l"),
    ("C (10,000)", "c"),
    ("D (50,000)", "d"),
    ("M (100,000)", "m"),
    ("MD (150,000)", "md"),
    ("MM (200,000)", "mm"),
    ("MMD (250,000)", "mmd"),
];

/// One that goes in whole and out by amount.
const WHOLE_IN: Currency = Currency {
    deposit: Takes::All,
    send: Takes::Amount,
    ..Currency::PLAIN
};

const fn whole_in(name: &'static str) -> Currency {
    Currency {
        name,
        line: name,
        ..WHOLE_IN
    }
}

const fn bound(name: &'static str) -> Currency {
    Currency {
        send: Takes::No,
        ..whole_in(name)
    }
}

const fn by_amount(name: &'static str) -> Currency {
    Currency {
        deposit: Takes::AmountOrAll,
        ..whole_in(name)
    }
}

/// One banked as something else, with no balance of its own.
const fn only_in(name: &'static str) -> Currency {
    Currency {
        name,
        deposit: Takes::All,
        withdraw: Takes::No,
        ..Currency::PLAIN
    }
}

static CURRENCIES: [Currency; 11] = [
    by_amount("Pyreals"),
    by_amount("Luminance"),
    whole_in("Legendary Keys"),
    whole_in("Mythical Keys"),
    whole_in("Enlightened Coins"),
    whole_in("Weakly Enlightened Coins"),
    bound("Prestige Coins"),
    bound("Enlightenment Tokens"),
    Currency {
        withdraw: Takes::Amount,
        sizes: &NOTES,
        most: Some(50_000),
        ..only_in("Trade Notes")
    },
    only_in("Pyreal Peas"),
    only_in("Luminance Tokens"),
];

/// Each currency's word in `/b`, and the Int64 property its balance is pushed as.
const KNOWN: [(&str, Option<u32>); 11] = [
    ("p", Some(9004)),
    ("l", Some(9005)),
    ("k", Some(9015)),
    ("mk", Some(9021)),
    ("e", Some(9020)),
    ("we", Some(9027)),
    ("pc", Some(50601)),
    ("et", Some(50602)),
    ("n", None),
    ("ps", None),
    ("lum", None),
];

pub static RULES: Rules = Rules {
    currencies: &CURRENCIES,
    also: &["Saved Experience"],
    send: "Send",
    everything: Some((
        "/b d",
        "Puts in the pyreals, trade notes, peas, luminance, keys and coins you carry.",
    )),
    wait: 5.0,
    leaves: 0,
    server_asks: false,
    note:
        "The server allows one move every 5 seconds. Trade notes and peas are banked as pyreals. \
        Prestige Coins and Enlightenment Tokens are bound to you.",
    command,
    said,
    reads: None,
};

/// The command that makes a move.
fn command(m: &Move) -> String {
    let (word, _) = KNOWN[m.currency];
    let n = m.amount.map_or_else(String::new, |n| format!(" {n}"));
    match m.act {
        Act::Deposit if word == "lum" => "/b lum".to_owned(),
        Act::Deposit => format!("/b d {word}{n}"),
        Act::Withdraw => {
            let size = m.size.map_or_else(String::new, |s| format!(" {s}"));
            format!("/b w {word}{size}{n}")
        }
        Act::Send => format!("/b t {word}{n} \"{}\"", m.to),
    }
}

/// Whether a line the player typed is a move, which the server's wait starts from.
pub fn moves(line: &str) -> bool {
    let mut words = line.split_whitespace().map(str::to_lowercase);
    let to_bank = matches!(
        words.next().as_deref(),
        Some("/b" | "/bank" | "@b" | "@bank")
    );
    let acts = ["d", "deposit", "w", "withdraw", "t", "transfer"];
    to_bank && words.next().is_some_and(|w| acts.contains(&w.as_str()))
}

/// Takes the balances the server pushed over those last read, `get` being the character's Int64
/// properties.
pub fn follow(bank: &mut Bank, get: impl Fn(u32) -> Option<i64>) {
    for (balance, (_, property)) in bank.balances.iter_mut().zip(KNOWN) {
        if let Some(n) = property.and_then(&get) {
            *balance = Some(n);
        }
    }
}

/// The currencies' balances the Overview shows, by their places.
pub const SHOWN: [usize; 4] = [0, 1, 4, 6];

/// The name of the currency at `at`.
#[must_use]
pub fn name(at: usize) -> &'static str {
    CURRENCIES[at].name
}

static BALANCE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^\[BANK\] (Pyreals|Luminance|Saved Experience|Legendary Keys|Mythical Keys|Enlightened Coins|Weakly Enlightened Coins|Prestige Coins|Enlightenment Tokens):\s*[\d,]*(?: \(.*\))?$",
    )
});
static DONE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:Deposited (?:all .+!|[\d,.]+[KMBTQ]? .+)|Withdrew [\d,.]+[KMBTQ]? .+|Transferred [\d,]+ .+ to .+|Received [\d,]+ .+ from .+)$",
    )
});
static WAIT: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^\[(?:Deposit|Withdraw|Transfer)\] This command may only be run once every ([\d.]+) seconds\.$",
    )
});
static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(?:You don't have enough .+ banked(?: to transfer)?\. Need .+",
        r"|No .+ (?:found|available) to deposit",
        r"|Not deposited \(left in your pack\): .+",
        r"|Character '.*' not found\.",
        r"|You cannot transfer currency to yourself\.",
        r"|.+ can't receive bank transfers right now\.",
        r"|.+ has not been luminance flagged yet and cannot receive luminance transfers\.",
        r"|You have not been luminance flagged yet\. .+",
        r"|You cannot hold any more luminance\. .+",
        r"|Transfer amount must be greater than zero\.",
        r"|Cannot deposit while teleporting or busy\. .+",
        r"|Invalid (?:amount|count|denomination)\. .+",
        r"|You need to provide a positive number to withdraw",
        r"|\[BANK\] Too many parameters, .+",
        r"|Failed to (?:create|add) .+ - check pack space\. .+",
        r"|Failed to create trade notes\. .+",
        r"|Warning: Requested [\d,]+ .+ but only [\d,]+ .+",
        r"|\[BANK\] .+ are bound to you and cannot be transferred\.",
        r"|Your bank is locked\.",
        r"|Bugs ain't got banks\.",
        r"|You are not permitted to use bank commands at this time\.)$",
    ))
});

/// What a line says of a move.
fn said(line: &str) -> Option<Said> {
    if let Some(c) = WAIT.captures(line) {
        return Some(Said::Wait(c[1].parse().ok()?));
    }
    if REFUSED.is_match(line) {
        return Some(Said::Refused);
    }
    DONE.is_match(line).then_some(Said::Moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLY: [&str; 10] = [
        "[BANK] Your balances are:",
        "[BANK] Pyreals: 1,204,551,000",
        "[BANK] Luminance: 88,412,900,000",
        "[BANK] Saved Experience: 5,000,000 (refills your unassigned experience automatically as you spend)",
        "[BANK] Legendary Keys: 41",
        "[BANK] Mythical Keys: ",
        "[BANK] Enlightened Coins: 312",
        "[BANK] Weakly Enlightened Coins: 9",
        "[BANK] Prestige Coins: 77 (bound to you - deposit / withdraw only)",
        "[BANK] Enlightenment Tokens: 3 (bound to you - deposit / withdraw only)",
    ];

    #[test]
    fn the_balances_are_read_and_the_last_line_known() {
        let mut so_far = Vec::new();
        for (i, l) in REPLY.iter().enumerate() {
            let last = i == REPLY.len() - 1;
            assert_eq!((ASK.answers)(l, 0, &so_far), Some(last), "{l}");
            so_far.push((*l).to_owned());
        }
        assert_eq!((ASK.answers)("[BANK] Hello", 0, &so_far), None);
        let mut b = Bank::new(&RULES);
        assert!(b.read(&so_far));
        let known: Vec<_> = b.balances.iter().map(|b| b.unwrap_or(-1)).collect();
        assert_eq!(known[..4], [1_204_551_000, 88_412_900_000, 41, 0]);
        assert_eq!(known[4..], [312, 9, 77, 3, -1, -1, -1]);
        assert_eq!(b.also[0].0, "Saved Experience");
        // The server leaves its line out once there is none.
        so_far.remove(3);
        assert!(b.read(&so_far) && b.also.is_empty());
    }

    #[test]
    fn a_pushed_balance_comes_before_the_one_last_read() {
        let mut b = Bank::new(&RULES);
        follow(&mut b, |_| None);
        assert!(!b.known());
        b.read(&REPLY.map(str::to_owned));
        follow(&mut b, |q| (q == 9015).then_some(40));
        assert_eq!(b.balances[2], Some(40));
        assert_eq!(b.balances[4], Some(312));
    }

    #[test]
    fn the_commands_are_the_servers() {
        let at = |word| KNOWN.iter().position(|(w, _)| *w == word).unwrap();
        let go = |act, word, amount, size, to: &str| {
            command(&Move {
                act,
                currency: at(word),
                size,
                amount,
                to: to.to_owned(),
            })
        };
        assert_eq!(
            go(Act::Deposit, "p", Some(10_000), None, ""),
            "/b d p 10000"
        );
        assert_eq!(go(Act::Deposit, "l", None, None, ""), "/b d l");
        assert_eq!(go(Act::Deposit, "n", None, None, ""), "/b d n");
        assert_eq!(go(Act::Deposit, "lum", None, None, ""), "/b lum");
        assert_eq!(go(Act::Withdraw, "et", Some(2), None, ""), "/b w et 2");
        assert_eq!(
            go(Act::Withdraw, "n", Some(4), Some("mmd"), ""),
            "/b w n mmd 4"
        );
        assert_eq!(
            go(Act::Send, "we", Some(3), None, "Borin the Bold"),
            "/b t we 3 \"Borin the Bold\""
        );
    }

    #[test]
    fn a_move_typed_by_hand_is_known_from_a_look_at_the_balances() {
        assert!(moves("/B d") && moves("@bank withdraw p 5") && moves(" /b t p 5 Borin"));
        assert!(!moves("/b") && !moves("/bonus") && !moves("b d"));
    }

    #[test]
    fn each_way_offers_what_the_server_takes() {
        let offers = |takes: fn(&Currency) -> Takes| {
            let all = CURRENCIES.iter().zip(KNOWN);
            let taken = all.filter(|(c, _)| takes(c) != Takes::No);
            taken.map(|(_, k)| k.0).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(offers(|c| c.deposit), "p l k mk e we pc et n ps lum");
        assert_eq!(offers(|c| c.withdraw), "p l k mk e we pc et n");
        assert_eq!(offers(|c| c.send), "p l k mk e we");
        assert_eq!(CURRENCIES[0].deposit, Takes::AmountOrAll);
        assert_eq!(
            CURRENCIES[2].deposit,
            Takes::All,
            "the server takes them all"
        );
        assert_eq!(SHOWN.map(name)[3], "Prestige Coins");
    }

    #[test]
    fn what_the_bank_says_to_a_move() {
        for l in [
            "Deposited 1,204 pyreals",
            "Deposited 250K Lum (250,000)",
            "Deposited all currencies!",
            "Deposited 3 tokens total: 1.5M Lum (1,500,000)",
            "Withdrew 5,000 Lum",
            "Withdrew 12 enlightened coins (partial - insufficient pack space for remaining 8 enlightened coins)",
            "Withdrew 4 MMD note(s) worth 1,000,000 pyreals",
            "Transferred 5 Legendary Keys to Borin (offline)",
            "Received 500 luminance from Borin",
        ] {
            assert_eq!(said(l), Some(Said::Moved), "{l}");
        }
        for l in [
            "You don't have enough legendary keys banked. Need 9 keys but only have 2.",
            "You don't have enough pyreals banked to transfer. Need 9 but only have 2.",
            "No mythical keys found to deposit",
            "No luminance available to deposit",
            "Character 'Nobody' not found.",
            "Borin can't receive bank transfers right now.",
            "[BANK] Prestige Coins are bound to you and cannot be transferred.",
            "Your bank is locked.",
            "Failed to create prestige coins - check pack space. Withdrawal cancelled.",
        ] {
            assert_eq!(said(l), Some(Said::Refused), "{l}");
        }
        for l in [
            "You deposit the coin.",
            "Withdrew from the duel",
            "[BANK] Hello",
        ] {
            assert_eq!(said(l), None, "{l}");
        }
        assert_eq!(
            said("[Withdraw] This command may only be run once every 10 seconds."),
            Some(Said::Wait(10.0))
        );
    }
}
