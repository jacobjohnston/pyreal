//! RynthAi's `MetFileParser`: a VTank `.met` into rules and embedded routes, step for step,
//! byte counts and slips included, so a `.met` turns into the `.af` RynthAi turns it into. Two
//! things follow main's reader, so a `.met` main runs still runs. A file whose lines end in a
//! lone line feed reads by its counts of Windows line ends, and VTank's client dialog condition
//! is kept for the runner.

use super::{Act, Cond, LoadedMeta, MetaRule, Navs};
use crate::automation::files::nav::dotnet_number;
use crate::automation::loot_edit::decode;

/// VTank's number for its client dialog condition.
const DIALOG_POPUP: i32 = 27;

/// VTank's condition numbers in RynthAi's terms; 27 (a client dialog) is Never.
const CTYPES: [Option<Cond>; 29] = [
    Some(Cond::Never),
    Some(Cond::Always),
    Some(Cond::All),
    Some(Cond::Any),
    Some(Cond::ChatMessage),
    Some(Cond::PackSlotsLe),
    Some(Cond::SecondsInStateGe),
    Some(Cond::NavEmpty),
    Some(Cond::CharacterDeath),
    Some(Cond::AnyVendorOpen),
    Some(Cond::VendorClosed),
    Some(Cond::ItemCountLe),
    Some(Cond::ItemCountGe),
    Some(Cond::MobsByName),
    Some(Cond::MobsByPriority),
    Some(Cond::NeedToBuff),
    Some(Cond::NoMobsWithin),
    Some(Cond::LandblockEq),
    Some(Cond::LandcellEq),
    Some(Cond::PortalEntered),
    Some(Cond::PortalExited),
    Some(Cond::Not),
    Some(Cond::SecondsInStatePGe),
    Some(Cond::SpellTimeGe),
    Some(Cond::BurdenGe),
    Some(Cond::RouteDistGe),
    Some(Cond::Expression),
    None,
    Some(Cond::ChatCapture),
];

/// VTank's action numbers in RynthAi's terms.
const ATYPES: [Act; 16] = [
    Act::None,
    Act::SetState,
    Act::Chat,
    Act::DoAll,
    Act::EmbedNav,
    Act::CallState,
    Act::Return,
    Act::Expression,
    Act::ChatExpression,
    Act::SetWatchdog,
    Act::ClearWatchdog,
    Act::GetOption,
    Act::SetOption,
    Act::CreateView,
    Act::DestroyView,
    Act::DestroyAllViews,
];

fn ctype(n: i32) -> Cond {
    usize::try_from(n)
        .ok()
        .and_then(|i| CTYPES.get(i).copied().flatten())
        .unwrap_or(Cond::Never)
}

fn atype(n: i32) -> Act {
    usize::try_from(n)
        .ok()
        .and_then(|i| ATYPES.get(i).copied())
        .unwrap_or(Act::None)
}

/// How deep tables may nest. A meta's rules nest a few levels.
const MAX_DEPTH: usize = 16;

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    /// Tables open around the one being read.
    depth: usize,
    /// A table nested past [`MAX_DEPTH`] ended the reading.
    cut: bool,
    /// What did not read in the rule being read, for its warnings.
    unknown: Vec<String>,
}

impl Reader<'_> {
    fn more(&self) -> bool {
        self.pos < self.data.len()
    }

    /// Opens a table's rows. False past [`MAX_DEPTH`], where nothing more is read.
    fn enter(&mut self) -> bool {
        if self.depth >= MAX_DEPTH {
            self.pos = self.data.len();
            self.cut = true;
            return false;
        }
        self.depth += 1;
        true
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    /// The condition numbered `n`, noted when VTank's number is not one RynthAi knows.
    fn cond(&mut self, n: i32) -> Cond {
        let known = usize::try_from(n).is_ok_and(|i| matches!(CTYPES.get(i), Some(Some(_))));
        if n == DIALOG_POPUP {
            self.unknown
                .push("VTank's client dialog condition, which RynthSuite never matches".to_owned());
        } else if !known {
            self.unknown.push(format!(
                "the unknown condition number {n}, which never matches"
            ));
        }
        ctype(n)
    }

    /// The action numbered `n`, noted when VTank's number is not one RynthAi knows.
    fn act(&mut self, n: i32) -> Act {
        if usize::try_from(n).map_or(true, |i| i >= ATYPES.len()) {
            self.unknown
                .push(format!("the unknown action number {n}, which does nothing"));
        }
        atype(n)
    }

    fn line(&mut self) -> String {
        if self.pos >= self.data.len() {
            return String::new();
        }
        let start = self.pos;
        while self.pos < self.data.len() && self.data[self.pos] != b'\n' {
            self.pos += 1;
        }
        let mut end = self.pos;
        if self.pos < self.data.len() {
            self.pos += 1;
        }
        if end > start && self.data[end - 1] == b'\r' {
            end -= 1;
        }
        decode(&self.data[start..end]).0
    }

    fn peek(&self) -> String {
        if self.pos >= self.data.len() {
            return String::new();
        }
        let mut p = self.pos;
        while p < self.data.len() && self.data[p] != b'\n' {
            p += 1;
        }
        let mut end = p;
        if end > self.pos && self.data[end - 1] == b'\r' {
            end -= 1;
        }
        decode(&self.data[self.pos..end]).0
    }

    /// Where a run of `n` counted bytes ends. The count is of Windows line ends, so a lone line
    /// feed counts as two, as main's reader counts it.
    fn run_end(&self, n: usize) -> usize {
        let mut at = self.pos;
        let mut counted = 0;
        while counted < n && at < self.data.len() {
            let lone = self.data[at] == b'\n' && (at == 0 || self.data[at - 1] != b'\r');
            counted += if lone { 2 } else { 1 };
            at += 1;
        }
        at
    }

    fn skip(&mut self, n: usize) {
        self.pos = self.run_end(n);
    }

    fn bytes_string(&mut self, n: usize) -> String {
        if self.pos >= self.data.len() {
            return String::new();
        }
        let end = self.run_end(n);
        let s = decode(&self.data[self.pos..end]).0;
        self.pos = end;
        s
    }

    fn bytes_lines(&mut self, n: usize) -> Vec<String> {
        if self.pos >= self.data.len() {
            return Vec::new();
        }
        let end = self.run_end(n);
        let mut out = Vec::new();
        while self.pos < end {
            let start = self.pos;
            while self.pos < end && self.data[self.pos] != b'\n' {
                self.pos += 1;
            }
            let mut le = self.pos;
            if self.pos < end {
                self.pos += 1;
            }
            if le > start && self.data[le - 1] == b'\r' {
                le -= 1;
            }
            out.push(decode(&self.data[start..le]).0);
        }
        out
    }

    /// Skips a table's column names and types; its row count.
    fn table_head(&mut self) -> (usize, usize) {
        let cols = count(&self.line());
        for _ in 0..cols.saturating_mul(2) {
            if !self.more() {
                break;
            }
            self.line();
        }
        (cols, count(&self.line()))
    }

    fn int(&mut self) -> i32 {
        if !self.more() {
            return 0;
        }
        let t = self.line();
        let t = t.trim();
        if t == "n" || !self.more() {
            return 0;
        }
        match t {
            "i" => self.line().trim().parse().unwrap_or(0),
            "d" => cast_int(self.line().trim().parse().unwrap_or(0.0)),
            _ => {
                self.line();
                0
            }
        }
    }

    fn double(&mut self) -> f64 {
        if !self.more() {
            return 0.0;
        }
        let t = self.line();
        let t = t.trim();
        if t == "n" || !self.more() {
            return 0.0;
        }
        if t == "d" || t == "i" {
            return self.line().trim().parse().unwrap_or(0.0);
        }
        self.line();
        0.0
    }

    fn string(&mut self) -> String {
        if !self.more() {
            return String::new();
        }
        let t = self.line();
        let t = t.trim();
        if t == "n" || !self.more() {
            return String::new();
        }
        match t {
            "s" => self.line(),
            // A `b` is an option's value in a `.met` main runs; RynthAi reads none.
            "i" | "d" | "b" => self.line().trim().to_owned(),
            "ba" => {
                let n = count(&self.line());
                self.bytes_string(n)
            }
            "TABLE" => {
                self.skip_table();
                String::new()
            }
            _ => {
                self.line();
                String::new()
            }
        }
    }

    fn skip_value(&mut self) {
        if !self.more() {
            return;
        }
        let t = self.line();
        match t.trim() {
            "n" => {}
            "i" | "s" | "d" => {
                self.line();
            }
            "ba" => {
                let n = count(&self.line());
                self.skip(n);
            }
            "TABLE" => self.skip_table(),
            _ => {
                if self.more() {
                    self.line();
                }
            }
        }
    }

    fn skip_table(&mut self) {
        let (cols, rows) = self.table_head();
        if !self.enter() {
            return;
        }
        // Rows of no columns take no lines, however many there are said to be.
        let rows = if cols == 0 { 0 } else { rows };
        'rows: for _ in 0..rows {
            for _ in 0..cols {
                if !self.more() {
                    break 'rows;
                }
                self.skip_value();
            }
        }
        self.leave();
    }

    /// A number kept as an int or a double.
    fn int_or_double(&mut self) -> f64 {
        if self.peek().trim() == "d" {
            self.double()
        } else {
            f64::from(self.int())
        }
    }

    fn is_table(&self) -> bool {
        self.peek().trim() == "TABLE"
    }
}

/// `int.TryParse`, 0 when it does not read; a count below 0 is none.
fn count(s: &str) -> usize {
    usize::try_from(s.trim().parse::<i32>().unwrap_or(0)).unwrap_or(0)
}

#[allow(clippy::cast_possible_truncation)]
fn cast_int(d: f64) -> i32 {
    d as i32 // LINT-OK: .NET's cast.
}

/// A `.met` file's bytes as RynthAi reads them.
#[must_use]
pub fn read(data: &[u8]) -> LoadedMeta {
    let mut out = LoadedMeta::default();
    let mut r = Reader {
        data,
        pos: 0,
        depth: 0,
        cut: false,
        unknown: Vec::new(),
    };
    let mut counter = 0;
    r.line();
    r.line();
    let cols = count(&r.line());
    for _ in 0..cols.saturating_mul(2) {
        if !r.more() {
            break;
        }
        r.line();
    }
    let rows = r.line().trim().parse::<i32>().unwrap_or(0);
    let mut row = 0;
    while row < rows && r.more() {
        let c = r.int();
        let a = r.int();
        let mut rule = MetaRule {
            condition: r.cond(c),
            action: r.act(a),
            dialog_popup: c == DIALOG_POPUP,
            ..MetaRule::default()
        };
        condition_data(&mut rule, c, &mut r);
        action_data(&mut rule, a, &mut r, &mut out.navs, &mut counter);
        rule.state = r.string();
        // Each number that did not read names its rule by its place in the state.
        let nth = 1 + out.rules.iter().filter(|o| o.state == rule.state).count();
        for w in r.unknown.drain(..) {
            out.warnings
                .push(format!("Rule {nth} of state {} has {w}.", rule.state));
        }
        out.rules.push(rule);
        row += 1;
    }
    if r.cut {
        out.warnings.push(format!(
            "A table in the .met is nested more than {MAX_DEPTH} deep, so the rest of the file was not read."
        ));
    }
    out
}

fn condition_data(rule: &mut MetaRule, c: i32, r: &mut Reader<'_>) {
    match c {
        2 | 3 | 21 => {
            if !r.is_table() {
                r.skip_value();
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            rule.children = Vec::new();
            if !r.enter() {
                return;
            }
            let mut i = 0;
            while i < rows && r.more() {
                let cc = r.int();
                let mut child = MetaRule {
                    condition: r.cond(cc),
                    state: rule.state.clone(),
                    dialog_popup: cc == DIALOG_POPUP,
                    ..MetaRule::default()
                };
                condition_data(&mut child, cc, r);
                rule.children.push(child);
                i += 1;
            }
            r.leave();
        }
        26 => rule.condition_data = expression_table(r),
        28 => {
            if !r.is_table() {
                rule.condition_data = r.string();
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            let mut i = 0;
            while i < rows && r.more() {
                match r.string().as_str() {
                    "p" => rule.condition_data = r.string(),
                    "c" => rule.chat_colors = r.string(),
                    _ => r.skip_value(),
                }
                i += 1;
            }
        }
        4 => rule.condition_data = r.string(),
        11 | 12 => {
            if !r.is_table() {
                rule.condition_data = r.string();
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            let (mut name, mut n) = (String::new(), 0);
            let mut i = 0;
            while i < rows && r.more() {
                match r.string().as_str() {
                    "n" => name = r.string(),
                    "c" => n = cast_int(r.int_or_double()),
                    _ => r.skip_value(),
                }
                i += 1;
            }
            rule.condition_data = format!("{name},{n}");
        }
        13 => {
            if !r.is_table() {
                rule.condition_data = r.string();
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            let (mut name, mut dist, mut n) = (String::new(), 0.0, 0);
            let mut i = 0;
            while i < rows && r.more() {
                match r.string().as_str() {
                    "n" => name = r.string(),
                    "r" => dist = r.int_or_double(),
                    "c" => n = cast_int(r.int_or_double()),
                    _ => r.skip_value(),
                }
                i += 1;
            }
            rule.condition_data = format!("{name},{},{n}", dotnet_number(dist));
        }
        14 => {
            if !r.is_table() {
                rule.condition_data = r.string();
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            let (mut n, mut dist) = (0, 0.0);
            let mut i = 0;
            while i < rows && r.more() {
                match r.string().as_str() {
                    "r" => dist = r.int_or_double(),
                    "c" => n = cast_int(r.int_or_double()),
                    _ => r.skip_value(),
                }
                i += 1;
            }
            rule.condition_data = format!("{n},{}", dotnet_number(dist));
        }
        23 => {
            if !r.is_table() {
                rule.condition_data = if r.peek().trim() == "d" {
                    dotnet_number(r.double())
                } else {
                    r.int().to_string()
                };
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            let (mut spell, mut secs) = (0u32, 0.0);
            let mut i = 0;
            while i < rows && r.more() {
                match r.string().as_str() {
                    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
                    // LINT-OK: .NET's (uint) cast.
                    "sid" => spell = r.int_or_double() as i64 as u32,
                    "sec" => secs = r.int_or_double(),
                    _ => r.skip_value(),
                }
                i += 1;
            }
            rule.condition_data = format!("{spell},{}", dotnet_number(secs));
        }
        17 | 18 => {
            let t = r.peek();
            let raw: Option<u32> = match t.trim() {
                #[allow(clippy::cast_sign_loss)] // LINT-OK: .NET's unchecked cast.
                "i" => Some(r.int() as u32),
                #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
                // LINT-OK: .NET's (uint)(long) cast.
                "d" => Some(r.double() as i64 as u32),
                _ => None,
            };
            rule.condition_data = match raw {
                Some(u) if rule.condition == Cond::LandblockEq => format!("{:04X}", u >> 16),
                Some(u) => format!("{u:08X}"),
                None => r.string(),
            };
        }
        16 | 5 | 6 | 22 | 24 | 25 => rule.condition_data = numeric_or_table(r),
        _ => r.skip_value(),
    }
}

fn expression_table(r: &mut Reader<'_>) -> String {
    if !r.is_table() {
        return r.string();
    }
    r.line();
    let (_, rows) = r.table_head();
    let mut e = String::new();
    let mut i = 0;
    while i < rows && r.more() {
        let k = r.string();
        let v = r.string();
        if k == "e" {
            e = v;
        }
        i += 1;
    }
    e
}

fn numeric_or_table(r: &mut Reader<'_>) -> String {
    let t = r.peek();
    match t.trim() {
        "d" => dotnet_number(r.double()),
        "i" => r.int().to_string(),
        "TABLE" => {
            r.line();
            let (_, rows) = r.table_head();
            let mut value = 0.0;
            let mut i = 0;
            while i < rows && r.more() {
                r.string();
                let v = if r.peek().trim() == "d" {
                    r.double()
                } else {
                    f64::from(r.int())
                };
                if i == 0 {
                    value = v;
                }
                i += 1;
            }
            dotnet_number(value)
        }
        _ => {
            r.skip_value();
            "0".into()
        }
    }
}

fn action_data(
    rule: &mut MetaRule,
    a: i32,
    r: &mut Reader<'_>,
    navs: &mut Navs,
    counter: &mut u32,
) {
    match a {
        3 => {
            if !r.is_table() {
                r.skip_value();
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            rule.action_children = Vec::new();
            if !r.enter() {
                return;
            }
            let mut i = 0;
            while i < rows && r.more() {
                let ca = r.int();
                let mut child = MetaRule {
                    action: r.act(ca),
                    state: rule.state.clone(),
                    ..MetaRule::default()
                };
                action_data(&mut child, ca, r, navs, counter);
                rule.action_children.push(child);
                i += 1;
            }
            r.leave();
        }
        1 | 2 => rule.action_data = r.string(),
        5 => {
            if !r.is_table() {
                rule.action_data = r.string();
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            let mut i = 0;
            while i < rows && r.more() {
                match r.string().as_str() {
                    "st" => rule.action_data = r.string(),
                    "ret" => rule.call_return_state = r.string(),
                    _ => r.skip_value(),
                }
                i += 1;
            }
        }
        4 => embed_nav(rule, r, navs, counter),
        7 | 8 => rule.action_data = expression_table(r),
        9 => {
            if !r.is_table() {
                r.skip_value();
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            let (mut state, mut range, mut time) = ("Default".to_owned(), 10.0, 60.0);
            let mut i = 0;
            while i < rows && r.more() {
                match r.string().as_str() {
                    "s" => state = r.string(),
                    "r" => range = r.int_or_double(),
                    "t" => time = r.int_or_double(),
                    _ => r.skip_value(),
                }
                i += 1;
            }
            rule.action_data = format!("{state};{};{}", dotnet_number(range), dotnet_number(time));
        }
        11 | 12 => {
            if !r.is_table() {
                rule.action_data = r.string();
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            let (mut option, mut value) = (String::new(), String::new());
            let mut i = 0;
            while i < rows && r.more() {
                match r.string().as_str() {
                    "o" => option = r.string(),
                    "v" => value = r.string(),
                    _ => r.skip_value(),
                }
                i += 1;
            }
            rule.action_data = if a == 12 {
                format!("{option};{value}")
            } else {
                format!("{value};{option}")
            };
        }
        13 => {
            if !r.is_table() {
                r.skip_value();
                return;
            }
            r.line();
            let (_, rows) = r.table_head();
            let (mut name, mut xml) = (String::new(), String::new());
            let mut i = 0;
            while i < rows && r.more() {
                match r.string().as_str() {
                    "n" => name = r.string(),
                    "x" => {
                        xml = if r.peek().trim() == "ba" {
                            r.line();
                            if r.more() {
                                let n = count(&r.line());
                                r.bytes_string(n)
                            } else {
                                String::new()
                            }
                        } else {
                            r.string()
                        };
                    }
                    _ => r.skip_value(),
                }
                i += 1;
            }
            rule.action_data = format!("{name};{xml}");
        }
        14 => {
            rule.action_data = if r.is_table() {
                expression_table(r)
            } else {
                r.string()
            };
        }
        _ => r.skip_value(),
    }
}

fn embed_nav(rule: &mut MetaRule, r: &mut Reader<'_>, navs: &mut Navs, counter: &mut u32) {
    if r.peek().trim() != "ba" {
        r.skip_value();
        return;
    }
    r.line();
    let n = count(&r.line());
    let lines = r.bytes_lines(n);
    if lines.len() < 3 {
        return;
    }
    let Some(start) = lines.iter().skip(1).position(|l| l.contains("uTank2 NAV")) else {
        return;
    };
    let start = start + 1;
    let mut clean = lines[0].trim_matches(['[', ']', ' ']).to_owned();
    // By bytes: a name with a letter outside ASCII has no character boundary 4 bytes from its end.
    if clean.len() >= 4 && clean.as_bytes()[clean.len() - 4..].eq_ignore_ascii_case(b".nav") {
        clean.truncate(clean.len() - 4);
    }
    clean = strip_nav_prefix(&clean);
    let name = if !clean.is_empty() && !clean.eq_ignore_ascii_case("None") {
        clean
            .chars()
            .map(|c| if invalid_file_char(c) { '_' } else { c })
            .collect()
    } else {
        let n = format!("Route{counter}");
        *counter += 1;
        n
    };
    let content: Vec<String> = lines[start..].to_vec();
    if content.len() < 3 || content[2] == "0" {
        return;
    }
    navs.set(&name, content);
    rule.action_data = name;
}

/// "nav12_" and the like at the front, as the regex `^nav\d+_+` takes it.
fn strip_nav_prefix(s: &str) -> String {
    let Some(rest) = s.strip_prefix("nav") else {
        return s.to_owned();
    };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return s.to_owned();
    }
    let rest = &rest[digits..];
    let unders = rest.chars().take_while(|c| *c == '_').count();
    if unders == 0 {
        return s.to_owned();
    }
    rest[unders..].to_owned()
}

/// Windows' `Path.GetInvalidFileNameChars`.
fn invalid_file_char(c: char) -> bool {
    (c as u32) < 32 || matches!(c, '"' | '<' | '>' | '|' | ':' | '*' | '?' | '\\' | '/')
}
