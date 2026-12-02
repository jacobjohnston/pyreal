//! Reads the statements of a world database dump in ACE's SQL form: `CREATE TABLE` for each
//! table's columns, `INSERT INTO ... VALUES` rows (with or without a column list, one or many
//! rows, comments between them) and `DELETE FROM ... WHERE col = n`. Everything else is skipped.

use std::collections::HashMap;

/// One value of a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    /// A number as written.
    Number(String),
    /// A quoted string, its escapes undone, as bytes.
    Text(Vec<u8>),
}

impl Value {
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(n) => n.parse().ok(),
            Self::Text(t) => std::str::from_utf8(t).ok()?.trim().parse().ok(),
            Self::Null => None,
        }
    }

    #[must_use]
    pub fn id(&self) -> Option<u32> {
        match self {
            Self::Number(n) => n.trim().parse().ok(),
            Self::Text(t) => std::str::from_utf8(t).ok()?.trim().parse().ok(),
            Self::Null => None,
        }
    }

    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Text(t) => String::from_utf8_lossy(t).into_owned(),
            Self::Number(n) => n.clone(),
            Self::Null => String::new(),
        }
    }

    /// A bit column: a byte 1, `1` or `true`.
    #[must_use]
    pub fn truth(&self) -> bool {
        match self {
            Self::Text(t) => matches!(t.as_slice(), [1] | b"1") || t.eq_ignore_ascii_case(b"true"),
            Self::Number(n) => n.parse::<f64>().is_ok_and(|v| v != 0.0),
            Self::Null => false,
        }
    }
}

/// What a statement does to a table.
#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    /// Rows, each by column name.
    Insert {
        table: String,
        columns: Vec<String>,
        rows: Vec<Vec<Value>>,
    },
    /// `DELETE FROM table WHERE column = value`.
    Delete {
        table: String,
        column: String,
        value: Value,
    },
}

/// A reader over one dump.
pub struct Reader<'a> {
    b: &'a [u8],
    i: usize,
    /// Each table's columns, from its `CREATE TABLE`.
    columns: HashMap<String, Vec<String>>,
    /// Only rows of these tables are kept.
    wanted: &'a [&'a str],
}

impl std::fmt::Debug for Reader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader")
            .field("at", &self.i)
            .finish_non_exhaustive()
    }
}

impl<'a> Reader<'a> {
    /// A reader keeping rows of `wanted` tables, with the columns of tables created earlier.
    #[must_use]
    pub fn new(b: &'a [u8], wanted: &'a [&'a str], columns: HashMap<String, Vec<String>>) -> Self {
        Self {
            b,
            i: 0,
            columns,
            wanted,
        }
    }

    /// The columns learned so far, for the next dump.
    #[must_use]
    pub fn into_columns(self) -> HashMap<String, Vec<String>> {
        self.columns
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn starts(&self, word: &[u8]) -> bool {
        self.b.len() >= self.i + word.len()
            && self.b[self.i..self.i + word.len()].eq_ignore_ascii_case(word)
    }

    /// Past spaces and comments (`-- ...`, `# ...` and `/* ... */`).
    fn space(&mut self) {
        loop {
            while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
                self.i += 1;
            }
            if self.starts(b"/*") {
                match find(self.b, self.i + 2, b"*/") {
                    Some(e) => self.i = e + 2,
                    None => self.i = self.b.len(),
                }
            } else if self.starts(b"--") || self.starts(b"#") {
                self.line_end();
            } else {
                return;
            }
        }
    }

    fn line_end(&mut self) {
        while let Some(c) = self.peek() {
            self.i += 1;
            if c == b'\n' {
                break;
            }
        }
    }

    /// Past the end of a statement: its `;` outside quotes and comments.
    fn statement_end(&mut self) {
        while let Some(c) = self.peek() {
            match c {
                b';' => {
                    self.i += 1;
                    return;
                }
                b'\'' | b'"' => {
                    let _ = self.quoted();
                }
                b'/' if self.starts(b"/*") => self.space(),
                _ => self.i += 1,
            }
        }
    }

    /// A name, with or without backticks.
    fn name(&mut self) -> String {
        self.space();
        if self.peek() == Some(b'`') {
            self.i += 1;
            let s = self.i;
            while self.peek().is_some_and(|c| c != b'`') {
                self.i += 1;
            }
            let n = String::from_utf8_lossy(&self.b[s..self.i]).into_owned();
            self.i += 1;
            return n;
        }
        let s = self.i;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.b[s..self.i]).into_owned()
    }

    fn quoted(&mut self) -> Vec<u8> {
        let q = self.b[self.i];
        self.i += 1;
        let mut out = Vec::new();
        while let Some(c) = self.peek() {
            self.i += 1;
            if c == b'\\' {
                let Some(e) = self.peek() else { break };
                self.i += 1;
                out.push(match e {
                    b'0' => 0,
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    b'Z' => 26,
                    other => other,
                });
            } else if c == q {
                if self.peek() == Some(q) {
                    self.i += 1;
                    out.push(q);
                } else {
                    break;
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    fn value(&mut self) -> Value {
        self.space();
        match self.peek() {
            Some(b'\'' | b'"') => Value::Text(self.quoted()),
            _ => {
                let s = self.i;
                while self
                    .peek()
                    .is_some_and(|c| !matches!(c, b',' | b')' | b';') && !c.is_ascii_whitespace())
                {
                    self.i += 1;
                }
                let t = String::from_utf8_lossy(&self.b[s..self.i]).into_owned();
                if t.eq_ignore_ascii_case("null") {
                    Value::Null
                } else {
                    Value::Number(t)
                }
            }
        }
    }

    /// A parenthesised list of values.
    fn tuple(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        self.i += 1;
        loop {
            self.space();
            if self.peek() == Some(b')') {
                self.i += 1;
                return out;
            }
            out.push(self.value());
            self.space();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b')') => {
                    self.i += 1;
                    return out;
                }
                _ => return out,
            }
        }
    }

    fn create(&mut self) {
        let table = self.name();
        self.space();
        if self.peek() != Some(b'(') {
            self.statement_end();
            return;
        }
        self.i += 1;
        let mut cols = Vec::new();
        // Each line of the body that opens with a backticked name is a column.
        let mut depth = 1;
        let mut at_start = true;
        while let Some(c) = self.peek() {
            match c {
                b'(' => {
                    depth += 1;
                    self.i += 1;
                }
                b')' => {
                    depth -= 1;
                    self.i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'\'' | b'"' => {
                    let _ = self.quoted();
                }
                b',' => {
                    at_start = true;
                    self.i += 1;
                }
                b'`' if at_start && depth == 1 => {
                    cols.push(self.name());
                    at_start = false;
                }
                c if c.is_ascii_whitespace() => self.i += 1,
                _ => {
                    at_start = false;
                    self.i += 1;
                }
            }
        }
        self.statement_end();
        self.columns.insert(table, cols);
    }

    fn insert(&mut self) -> Option<Statement> {
        self.space();
        if self.starts(b"INTO") {
            self.i += 4;
        }
        let table = self.name();
        self.space();
        let columns = if self.peek() == Some(b'(') {
            self.tuple()
                .iter()
                .map(|v| v.text().trim_matches('`').to_owned())
                .collect()
        } else {
            self.columns.get(&table).cloned().unwrap_or_default()
        };
        if !self.wanted.contains(&table.as_str()) {
            self.statement_end();
            return None;
        }
        self.space();
        if !self.starts(b"VALUES") {
            self.statement_end();
            return None;
        }
        self.i += 6;
        let mut rows = Vec::new();
        loop {
            self.space();
            match self.peek() {
                Some(b'(') => rows.push(self.tuple()),
                Some(b',') => self.i += 1,
                Some(b';') => {
                    self.i += 1;
                    break;
                }
                None => break,
                _ => {
                    self.statement_end();
                    break;
                }
            }
        }
        Some(Statement::Insert {
            table,
            columns,
            rows,
        })
    }

    fn delete(&mut self) -> Option<Statement> {
        self.space();
        if self.starts(b"FROM") {
            self.i += 4;
        }
        let table = self.name();
        self.space();
        if !self.starts(b"WHERE") || !self.wanted.contains(&table.as_str()) {
            self.statement_end();
            return None;
        }
        self.i += 5;
        let column = self.name();
        self.space();
        if self.peek() != Some(b'=') {
            self.statement_end();
            return None;
        }
        self.i += 1;
        let value = self.value();
        self.statement_end();
        Some(Statement::Delete {
            table,
            column,
            value,
        })
    }
}

impl Iterator for Reader<'_> {
    type Item = Statement;

    fn next(&mut self) -> Option<Statement> {
        loop {
            self.space();
            self.peek()?;
            if self.starts(b"CREATE TABLE") {
                self.i += 12;
                self.space();
                if self.starts(b"IF NOT EXISTS") {
                    self.i += 13;
                }
                self.create();
            } else if self.starts(b"INSERT") {
                self.i += 6;
                if let Some(s) = self.insert() {
                    return Some(s);
                }
            } else if self.starts(b"DELETE") {
                self.i += 6;
                if let Some(s) = self.delete() {
                    return Some(s);
                }
            } else {
                self.statement_end();
            }
        }
    }
}

fn find(b: &[u8], from: usize, what: &[u8]) -> Option<usize> {
    b.get(from..)?
        .windows(what.len())
        .position(|w| w == what)
        .map(|p| p + from)
}
