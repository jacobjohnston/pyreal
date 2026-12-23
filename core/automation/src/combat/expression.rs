//! A monster rule's match expression, as VTank and RynthAi write them
//! (RynthAi's `MonsterMatchEvaluator`): `range>5 && name#drudge`.
//!
//! Values are text, as theirs are: a number where both sides read as one, else compared without
//! case. Operators, lowest first: `||`, `&&`, the comparisons `== != < > <= >=` (a single `=` is
//! `==`) and `#` (the left matches the regular expression on the right, without case), `+ -`,
//! `* / %`, and `( )`.
//! Variables: `true`, `false`, `name`, `species` (the creature type's name, empty where it is not
//! known; its number where it is compared with one, which RynthAi has not), `typeid` (its weenie
//! class), `maxhp`, `range` (metres), `hasshield` (always 0: a monster's wielded items are not
//! seen) and `metastate`. Anything else is itself; a quoted text is itself with spaces.

use std::fmt;
use std::sync::Arc;

use super::Monster;

/// What a `#` tests: whether `text` matches the regular expression `pattern`, without case;
/// `None` for a pattern that is no regular expression.
pub type Pattern = dyn Fn(&str, &str) -> Option<bool> + Send + Sync;

/// What an expression is read against besides the monster: the meta's state and the regular
/// expressions of `#`.
#[derive(Clone, Default)]
pub struct Matching {
    /// The meta state running; "Default" when none is.
    pub meta_state: String,
    /// The regular expressions; without them `#` asks whether the text holds the pattern.
    pub patterns: Option<Arc<Pattern>>,
}

impl fmt::Debug for Matching {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Matching")
            .field("meta_state", &self.meta_state)
            .field("patterns", &self.patterns.is_some())
            .finish()
    }
}

impl Matching {
    fn state(&self) -> &str {
        if self.meta_state.trim().is_empty() {
            "Default"
        } else {
            &self.meta_state
        }
    }

    fn matches(&self, text: &str, pattern: &str) -> bool {
        match &self.patterns {
            Some(p) => p(text, pattern).unwrap_or(false),
            None => text.to_lowercase().contains(&pattern.to_lowercase()),
        }
    }
}

/// Whether `expression` holds for `m`. An empty expression, or one that can't be read, holds for
/// nothing, as RynthAi's does.
#[must_use]
pub fn holds(expression: &str, m: &Monster, with: &Matching) -> bool {
    let s = expression.trim();
    if s.is_empty() {
        return false;
    }
    let mut r = Reader {
        s: s.as_bytes(),
        text: s,
        at: 0,
        depth: 0,
        m,
        with,
    };
    let value = r.or();
    r.depth <= MAX_DEPTH && truthy(&value)
}

/// The most brackets inside brackets an expression is read to.
const MAX_DEPTH: usize = 100;

fn truthy(s: &str) -> bool {
    !s.is_empty() && s != "0" && s != "false"
}

fn number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn shown(v: f64) -> String {
    if v == v.trunc() && v.abs() < 9.0e18 {
        // LINT-OK: a whole number in range, as RynthAi's (long) cast.
        #[allow(clippy::cast_possible_truncation)]
        let whole = v as i64;
        whole.to_string()
    } else {
        v.to_string()
    }
}

fn yes(b: bool) -> String {
    if b { "1" } else { "0" }.to_owned()
}

struct Reader<'a> {
    s: &'a [u8],
    text: &'a str,
    at: usize,
    /// The brackets open; past [`MAX_DEPTH`] it stays there and the rest is not read.
    depth: usize,
    m: &'a Monster,
    with: &'a Matching,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.at < self.s.len() && matches!(self.s[self.at], b' ' | b'\t') {
            self.at += 1;
        }
    }

    fn op(&mut self, op: &str) -> bool {
        self.space();
        if self.s[self.at..].starts_with(op.as_bytes()) {
            self.at += op.len();
            true
        } else {
            false
        }
    }

    fn char(&mut self, c: u8) -> bool {
        if self.s.get(self.at) == Some(&c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn or(&mut self) -> String {
        let mut left = self.and();
        while self.op("||") {
            let right = self.and();
            left = yes(truthy(&left) || truthy(&right));
        }
        left
    }

    fn and(&mut self) -> String {
        let mut left = self.comparison();
        while self.op("&&") {
            let right = self.comparison();
            left = yes(truthy(&left) && truthy(&right));
        }
        left
    }

    /// A sum, and whether it is `species` alone.
    fn operand(&mut self) -> (String, bool) {
        let start = self.at;
        let value = self.sum();
        let species = self.text[start..self.at]
            .trim()
            .eq_ignore_ascii_case("species");
        (value, species)
    }

    /// The creature type's number, 0 where it is not known.
    fn species_number(&self) -> String {
        self.m.kind().unwrap_or(0).to_string()
    }

    fn comparison(&mut self) -> String {
        let (mut left, left_species) = self.operand();
        self.space();
        let op = if self.op("==") {
            "=="
        } else if self.op("!=") {
            "!="
        } else if self.op(">=") {
            ">="
        } else if self.op("<=") {
            "<="
        } else if self.op("#") {
            "#"
        } else if self.char(b'>') {
            ">"
        } else if self.char(b'<') {
            "<"
        } else if self.char(b'=') {
            "=="
        } else {
            return left;
        };
        let (mut right, right_species) = self.operand();
        if op == "#" {
            return yes(self.with.matches(&left, &right));
        }
        // Rules written before `species` was a name compare it with a number.
        if left_species && number(&right).is_some() {
            left = self.species_number();
        } else if right_species && number(&left).is_some() {
            right = self.species_number();
        }
        let order = match (number(&left), number(&right)) {
            (Some(l), Some(r)) => l.partial_cmp(&r),
            _ => Some(left.to_lowercase().cmp(&right.to_lowercase())),
        };
        let Some(o) = order else {
            return yes(false);
        };
        yes(match op {
            "==" => o.is_eq(),
            "!=" => o.is_ne(),
            ">" => o.is_gt(),
            "<" => o.is_lt(),
            ">=" => o.is_ge(),
            _ => o.is_le(),
        })
    }

    fn sum(&mut self) -> String {
        let mut left = self.product();
        loop {
            self.space();
            if self.char(b'+') {
                let right = self.product();
                left = match (number(&left), number(&right)) {
                    (Some(l), Some(r)) => shown(l + r),
                    _ => left + &right,
                };
            } else if self.char(b'-') {
                let right = self.product();
                if let (Some(l), Some(r)) = (number(&left), number(&right)) {
                    left = shown(l - r);
                }
            } else {
                return left;
            }
        }
    }

    fn product(&mut self) -> String {
        let mut left = self.unary();
        loop {
            self.space();
            let Some(&c) = self.s.get(self.at) else {
                return left;
            };
            if !matches!(c, b'*' | b'/' | b'%') {
                return left;
            }
            self.at += 1;
            let right = self.unary();
            left = match (number(&left), number(&right)) {
                (Some(l), Some(r)) if c == b'*' => shown(l * r),
                (Some(l), Some(r)) if c == b'/' && r != 0.0 => shown(l / r),
                (Some(l), Some(r)) if c == b'%' && r.trunc() != 0.0 => shown(l.trunc() % r.trunc()),
                _ => "0".to_owned(),
            };
        }
    }

    fn unary(&mut self) -> String {
        self.space();
        if self.char(b'(') {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                self.at = self.s.len();
                return String::new();
            }
            let inner = self.or();
            if self.depth > MAX_DEPTH {
                return inner;
            }
            self.depth -= 1;
            self.space();
            self.char(b')');
            return inner;
        }
        self.atom()
    }

    fn atom(&mut self) -> String {
        self.space();
        let Some(&c) = self.s.get(self.at) else {
            return String::new();
        };
        if c == b'"' || c == b'\'' {
            self.at += 1;
            let start = self.at;
            while self.at < self.s.len() && self.s[self.at] != c {
                self.at += 1;
            }
            let v = self.text[start..self.at].to_owned();
            self.char(c);
            return v;
        }
        let start = self.at;
        while self.at < self.s.len() && !ends(self.s[self.at]) {
            self.at += 1;
        }
        let token = self.text[start..self.at].trim().to_owned();
        self.variable(&token)
    }

    fn variable(&self, token: &str) -> String {
        let m = self.m;
        match token.to_ascii_lowercase().as_str() {
            "" => String::new(),
            "true" => "1".to_owned(),
            "false" => "0".to_owned(),
            "name" => m.name.clone(),
            "metastate" => self.with.state().to_owned(),
            "range" => {
                if m.distance.is_finite() && m.distance >= 0.0 {
                    shown(f64::from(m.distance))
                } else {
                    "9999".to_owned()
                }
            }
            "maxhp" => m.max_health.unwrap_or(0).to_string(),
            "typeid" => m.wcid.unwrap_or(0).to_string(),
            // The type's name, as RynthAi's: `species==Drudge`, `species=="Phyntos Wasp"`.
            "species" => m.kind().map(super::creature_type::name).unwrap_or_default(),
            "hasshield" => "0".to_owned(),
            _ => token.to_owned(),
        }
    }
}

const fn ends(c: u8) -> bool {
    matches!(
        c,
        b'>' | b'<'
            | b'='
            | b'!'
            | b'&'
            | b'|'
            | b')'
            | b'('
            | b'#'
            | b'*'
            | b'/'
            | b'%'
            | b'+'
            | b' '
            | b'\t'
    )
}
