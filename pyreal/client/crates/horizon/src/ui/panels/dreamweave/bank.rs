//! DreamWeave's bank, read from the System lines that answer `/b` (DreamWeave's `/bank`), all
//! `[BANK] ...`: the balances, the alternate character bonus and the luminance deposits. DreamWeave
//! keeps the luminance a character earns in the bank, where the client never sees it rise, so the
//! bank's luminance less what deposits moved in is what Lum/hr counts there.

use std::sync::LazyLock;

use regex::Regex;

static LUMINANCE: LazyLock<Regex> = LazyLock::new(|| re(r"^\[BANK\]\s+Luminance:\s*([\d,]+)\s*$"));
// A balance's name has no digits or '.', so a deposit line isn't one; brackets and dashes for a
// name such as "Event Tokens [Dragon Coins] (non-transferable)".
static BALANCE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\[BANK\]\s+([A-Za-z][A-Za-z '()\[\]\-]*):\s*(\S.*?)\s*$"));
static HEADER: LazyLock<Regex> = LazyLock::new(|| re(r"^\[BANK\]\s+Your balances:\s*$"));
static ALT_BONUS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\[BANK\]\s+(Alternate Character Bonus\b.*?)\s*$"));
static CLOSING: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\[BANK\]\s+Type /bank for the full list of commands\.\s*$"));
static DEPOSIT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)^\[BANK\]\s+Deposited\s+([\d,]+)\s+luminance\.\s*Balance:\s*([\d,]+)")
});
static DEPOSIT_ALL: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)^\[BANK\]\s+Deposited all\..*\|\s*Luminance:\s*([\d,]+)\s*\|"));

/// A change the server tells of with no balance Pyreal reads from it: a deposit of anything but
/// luminance, a purchase paid from the bank, a withdrawal, a transfer.
static CHANGE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)^\[BANK\]\s+(?:Deposited|Debited|Withdrew|Transferred|Received|Credited)\b")
});

static PROCEEDS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\[BANK\]\s+Vendor auto-deposit is (?:now )?(ON|OFF)\b"));

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// A number the server writes with thousands' commas.
#[must_use]
pub fn number(text: &str) -> Option<i64> {
    text.replace(',', "").parse().ok()
}

/// Whether `line` is part of the `/b` reply, and whether it is its last line: for the quiet ask.
#[must_use]
pub fn reply_line(line: &str) -> Option<bool> {
    let line = line.trim();
    if CLOSING.is_match(line) {
        return Some(true);
    }
    let part = HEADER.is_match(line)
        || ALT_BONUS.is_match(line)
        || (BALANCE.is_match(line) && !DEPOSIT.is_match(line) && !DEPOSIT_ALL.is_match(line));
    part.then_some(false)
}

/// Whether DreamWeave banks what a vendor pays, as `/b ad` and its switch say it.
#[must_use]
pub fn proceeds_line(line: &str) -> Option<bool> {
    PROCEEDS.captures(line.trim()).map(|c| &c[1] == "ON")
}

/// Whether `line` says a balance changed in a way only a new `/b` shows.
#[must_use]
pub fn changed(line: &str) -> bool {
    let line = line.trim();
    CHANGE.is_match(line) && !DEPOSIT.is_match(line)
}

/// What the bank does with a currency for one of the form's actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// The server refuses it.
    No,
    /// The amount given.
    Amount,
    /// All that is carried, whatever amount is given.
    All,
}

/// What `/b` does with the currency of `letter` for action `act`: 0 deposit, 1 withdraw,
/// 2 transfer. Keys, notes and peas go in whole, luminance never comes out, and only pyreals,
/// keys and promissory notes move to another character.
#[must_use]
pub fn takes(act: usize, letter: &str) -> Takes {
    match (act, letter) {
        (0, "p" | "l" | "m") | (1, "p" | "k" | "pn" | "n" | "m") | (2, "p" | "k" | "pn") => {
            Takes::Amount
        }
        (0, "k" | "pn" | "n" | "pea") => Takes::All,
        _ => Takes::No,
    }
}

/// An amount as `/b` reads one: digits, a decimal point and a `k`, `m`, `b`, `t` or `q` at the
/// end, without the commas and spaces a player may type. `None` for anything else.
#[must_use]
pub fn amount(text: &str) -> Option<String> {
    let a: String = text
        .chars()
        .filter(|c| *c != ',' && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let digits = a.trim_end_matches(['k', 'm', 'b', 't', 'q']);
    let whole = a.len() - digits.len() <= 1
        && !digits.is_empty()
        && digits.chars().filter(|c| *c == '.').count() <= 1
        && digits.chars().any(|c| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.');
    whole.then_some(a)
}

/// The form's command for action `act` on the currency of `letter`, or `None` while it cannot go.
#[must_use]
pub fn form_command(act: usize, letter: &str, typed: &str, to: &str) -> Option<String> {
    let first = ["d", "w", "t"].get(act)?;
    match takes(act, letter) {
        Takes::No => None,
        Takes::All => Some(format!("/b {first} {letter}")),
        Takes::Amount => {
            let a = amount(typed)?;
            let to = to.trim();
            match act {
                2 if to.is_empty() => None,
                2 => Some(format!("/b t {letter} {a} {to}")),
                _ => Some(format!("/b {first} {letter} {a}")),
            }
        }
    }
}

/// The bank as last read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bank {
    /// Each balance as the server names it, in its order: `("Pyreals (shared by every character
    /// on this account)", "1,234")`.
    pub balances: Vec<(String, String)>,
    pub luminance: Option<i64>,
    /// Luminance deposited from the character this login, never counted as earned.
    pub moved_in: i64,
    pub alt_bonus: Option<String>,
    /// When it was read, on the interface's clock.
    pub read_at: Option<f64>,
    /// A `Your balances:` header started a new reply: the next balances replace the old.
    fresh: bool,
    /// What is shown came from an earlier login, until the bank is read again.
    pub saved: bool,
}

impl Bank {
    /// One server line at `now`; whether it was the bank's.
    pub fn hear(&mut self, line: &str, now: f64) -> bool {
        let line = line.trim();
        if HEADER.is_match(line) {
            self.fresh = true;
            self.saved = false;
            return true;
        }
        if let Some(c) = DEPOSIT.captures(line) {
            if let (Some(moved), Some(balance)) = (number(&c[1]), number(&c[2])) {
                self.moved_in += moved;
                self.read_luminance(balance, now);
            }
            return true;
        }
        if let Some(c) = DEPOSIT_ALL.captures(line) {
            // Only the new balance: what came in with it counts as earned once, as RynthSuite's
            // does, since earned luminance goes straight into the bank too.
            if let Some(balance) = number(&c[1]) {
                self.read_luminance(balance, now);
            }
            return true;
        }
        if let Some(c) = ALT_BONUS.captures(line) {
            self.alt_bonus = Some(c[1].to_owned());
            return true;
        }
        if CLOSING.is_match(line) {
            self.fresh = false;
            return true;
        }
        let Some(c) = BALANCE.captures(line) else {
            return false;
        };
        if std::mem::take(&mut self.fresh) {
            self.balances.clear();
            self.alt_bonus = None;
        }
        let (name, value) = (c[1].trim().to_owned(), c[2].to_owned());
        if let Some(lum) = LUMINANCE.captures(line).and_then(|c| number(&c[1])) {
            self.read_luminance(lum, now);
        }
        match self.balances.iter_mut().find(|(n, _)| *n == name) {
            Some(b) => b.1 = value,
            None => self.balances.push((name, value)),
        }
        self.read_at = Some(now);
        true
    }

    fn read_luminance(&mut self, lum: i64, now: f64) {
        self.saved = false;
        self.luminance = Some(lum);
        // Spent below what deposits brought in: those deposits are gone too.
        self.moved_in = self.moved_in.min(lum);
        self.read_at = Some(now);
    }

    /// The luminance Lum/hr counts: the bank less what deposits moved in. None for a bank kept
    /// from an earlier login, which would count what came between as earned now.
    #[must_use]
    pub fn earned_luminance(&self) -> Option<i64> {
        if self.saved {
            return None;
        }
        self.luminance.map(|l| l - self.moved_in)
    }
}

#[cfg(test)]
mod tests {
    use super::{reply_line, Bank};

    const REPLY: [&str; 8] = [
        "[BANK] Your balances:",
        "[BANK] Pyreals (shared by every character on this account): 1,234",
        "[BANK] Luminance: 8,904,758",
        "[BANK] Legendary Keys: 3",
        "[BANK] Promissory Notes: 0",
        "[BANK] Offline Bonus Time: 48m 31s",
        "[BANK] Alternate Character Bonus +25% until level 200",
        "[BANK] Type /bank for the full list of commands.",
    ];

    #[test]
    fn the_bank_reply_reads_every_balance_and_ends_on_its_closing_line() {
        let mut b = Bank::default();
        for (i, l) in REPLY.iter().enumerate() {
            assert!(b.hear(l, 1.0), "{l}");
            assert_eq!(reply_line(l), Some(i == REPLY.len() - 1), "{l}");
        }
        assert_eq!(b.luminance, Some(8_904_758));
        assert_eq!(b.balances.len(), 5);
        assert_eq!(b.balances[0].1, "1,234");
        assert_eq!(
            b.balances[4],
            ("Offline Bonus Time".into(), "48m 31s".into())
        );
        assert_eq!(
            b.alt_bonus.as_deref(),
            Some("Alternate Character Bonus +25% until level 200")
        );
        assert_eq!(b.read_at, Some(1.0));
    }

    #[test]
    fn deposits_are_taken_out_of_what_lum_per_hour_counts_and_copies_are_not_read() {
        let mut b = Bank::default();
        b.hear("[BANK] Luminance: 1,000", 0.0);
        assert!(b.hear("[BANK] Deposited 500 luminance. Balance: 1,500", 1.0));
        assert_eq!(
            (b.luminance, b.earned_luminance()),
            (Some(1_500), Some(1_000))
        );
        assert_eq!(
            reply_line("[BANK] Deposited 500 luminance. Balance: 1,500"),
            None
        );
        assert!(b.hear(
            "[BANK] Deposited all. Pyreals: 10 | Luminance: 2,500 | Keys: 0",
            2.0
        ));
        assert_eq!(b.earned_luminance(), Some(2_000));
        // Spent from the bank below what deposits brought.
        b.hear("[BANK] Luminance: 100", 3.0);
        assert_eq!(b.earned_luminance(), Some(0));
        for not in [
            "Borin says, \"[BANK] Luminance: 9,999,999\"",
            "You say, \"[BANK] Luminance: 1\"",
            "Luminance: 5",
        ] {
            assert!(!b.hear(not, 4.0), "{not}");
            assert_eq!(reply_line(not), None);
        }
        assert_eq!(b.luminance, Some(100));
    }

    #[test]
    fn a_balance_named_with_brackets_or_dashes_is_read() {
        let mut b = Bank::default();
        for l in [
            "[BANK] Your balances:",
            "[BANK] Pyreals: 6,657,446,353",
            "[BANK] Luminance: 9,497,890",
            "[BANK] Daily Transfer: 0 / 8,420,000 (+420,000 enlightenment)",
            "[BANK] Event Tokens [Dragon Coins] (non-transferable): 29",
            "[BANK] Conquest Coins (non-transferable): 6,271",
        ] {
            assert!(b.hear(l, 1.0), "{l}");
            assert_eq!(reply_line(l), Some(false), "{l}");
        }
        assert_eq!(b.luminance, Some(9_497_890));
        assert_eq!(
            b.balances[3],
            (
                "Event Tokens [Dragon Coins] (non-transferable)".into(),
                "29".into()
            )
        );
        assert!(!b.hear("You've banked 193 Luminance.", 2.0));
    }

    #[test]
    fn a_new_reply_replaces_the_balances_of_the_last() {
        let mut b = Bank::default();
        for l in REPLY {
            b.hear(l, 0.0);
        }
        b.hear("[BANK] Your balances:", 5.0);
        b.hear("[BANK] Luminance: 9", 5.0);
        assert_eq!(b.balances, [("Luminance".to_owned(), "9".to_owned())]);
        assert_eq!(b.alt_bonus, None);
    }
    #[test]
    fn the_form_sends_only_what_the_bank_takes() {
        use super::{amount, form_command, takes, Takes};
        // Keys, notes and peas go in whole: no amount is sent, whatever was typed.
        for letter in ["k", "pn", "n", "pea"] {
            assert_eq!(takes(0, letter), Takes::All, "{letter}");
            assert_eq!(
                form_command(0, letter, "5", ""),
                Some(format!("/b d {letter}"))
            );
        }
        assert_eq!(
            form_command(0, "p", "1,500", "").as_deref(),
            Some("/b d p 1500")
        );
        assert_eq!(
            form_command(0, "l", " 2.5M ", "").as_deref(),
            Some("/b d l 2.5m")
        );
        assert_eq!(form_command(1, "k", "10", "").as_deref(), Some("/b w k 10"));
        assert_eq!(form_command(1, "n", "3", "").as_deref(), Some("/b w n 3"));
        // Luminance never comes out, and only pyreals, keys and promissory notes are sent on.
        assert_eq!(takes(1, "l"), Takes::No);
        assert_eq!(takes(1, "pea"), Takes::No);
        for letter in ["l", "n", "m", "pea"] {
            assert_eq!(form_command(2, letter, "1", "Ann"), None, "{letter}");
        }
        assert_eq!(
            form_command(2, "pn", "4", " Ann ").as_deref(),
            Some("/b t pn 4 Ann")
        );
        assert_eq!(form_command(2, "p", "4", " "), None, "nobody named");
        for bad in ["", "k", "1.2.3", "12x", "1kk", "-5"] {
            assert_eq!(amount(bad), None, "{bad}");
        }
        assert_eq!(amount("7q").as_deref(), Some("7q"));
    }
    #[test]
    fn a_change_with_no_balance_read_from_it_asks_for_the_bank_again() {
        use super::changed;
        for line in [
            "[BANK] Deposited 1,500 pyreals to your bank. Balance: 32,119,117",
            "[BANK] Debited 250,000 pyreals from your bank.",
            "[BANK] Debited 2 Trade Notes (250,000) (500,000 pyreals) from your bank.",
            "[BANK] Debited 1 Class Ability Points from your bank.",
            "[BANK] Withdrew 12 use(s) of legendary keys as 1 durable (10 uses) + 2 aged (2 use). Balance: 40",
        ] {
            assert!(changed(line), "{line}");
        }
        // A luminance deposit carries its balance, and a balance is no change.
        assert!(!changed("[BANK] Deposited 500 luminance. Balance: 1,500"));
        assert!(!changed("[BANK] Luminance: 12,819"));
        assert!(!changed("You deposited your coins."));
    }
    #[test]
    fn the_sale_proceeds_switch_is_read_from_the_server_s_lines() {
        use super::proceeds_line;
        let on = "[BANK] Vendor auto-deposit is ON - sale proceeds go straight to your bank. Use /b ad off to be paid in coins instead.";
        let off = "[BANK] Vendor auto-deposit is now OFF. Sale proceeds arrive as coins in your pack, so you need free pack space; anything that will not fit is banked instead.";
        assert_eq!(proceeds_line(on), Some(true));
        assert_eq!(proceeds_line(off), Some(false));
        assert_eq!(
            proceeds_line("[BANK] Vendor auto-deposit is now ON."),
            Some(true)
        );
        assert_eq!(proceeds_line("[BANK] Your balances:"), None);
        assert_eq!(proceeds_line("Vendor auto-deposit is ON"), None);
    }
}
