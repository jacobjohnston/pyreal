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
}
