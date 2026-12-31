//! The bundled lists' reader: one record a line, RFC 4180 quoting.

use std::collections::HashMap;

/// Header names (lower case, trimmed) to column index.
pub(crate) struct Columns(HashMap<String, usize>);

impl Columns {
    pub(crate) fn of(header: &str) -> Self {
        let mut map = HashMap::new();
        for (i, name) in parse_line(header).iter().enumerate() {
            let name = name.trim().trim_start_matches('\u{feff}').to_lowercase();
            if !name.is_empty() {
                map.entry(name).or_insert(i);
            }
        }
        Self(map)
    }

    /// The first of `names` the header has.
    pub(crate) fn find(&self, names: &[&str]) -> Option<usize> {
        names.iter().find_map(|n| self.0.get(*n).copied())
    }
}

/// A field, trimmed: empty when the row has no such column.
pub(crate) fn field(fields: &[String], index: Option<usize>) -> &str {
    index.and_then(|i| fields.get(i)).map_or("", |f| f.trim())
}

/// A field that is a number, else nothing.
pub(crate) fn number<T: std::str::FromStr>(fields: &[String], index: Option<usize>) -> Option<T> {
    field(fields, index).parse().ok()
}

/// One CSV line: commas separate, double quotes enclose, `""` is a quote.
pub(crate) fn parse_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    fields.push(cur);
    fields
}

pub(crate) fn is_true(s: &str) -> bool {
    ["true", "yes", "1", "verified"]
        .iter()
        .any(|t| s.eq_ignore_ascii_case(t))
}

/// The header's columns and the rows after it, blank lines left out.
pub(crate) fn rows(text: &str) -> (Columns, impl Iterator<Item = Vec<String>> + '_) {
    let mut lines = text.lines();
    let columns = Columns::of(lines.next().unwrap_or_default());
    let rows = lines.filter(|l| !l.trim().is_empty()).map(parse_line);
    (columns, rows)
}
