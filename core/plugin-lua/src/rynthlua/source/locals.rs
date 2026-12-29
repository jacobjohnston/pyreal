//! A file with more locals of its own than Luau lets a function have: those past the 180th are
//! kept in a table, each name read by the scope it is in.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use super::{tokens, Kind, Token};

/// The file's own locals that stay locals. Luau's limit is 200, and blocks inside need some.
const KEPT: usize = 180;

/// How deep statements and expressions may be inside each other.
const MAX_DEPTH: usize = 150;

const KEYWORDS: [&str; 21] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in", "local",
    "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

/// `source` with its many locals moved. It is left as it is when it has few, and when it has
/// something this does not read.
pub(super) fn moved(source: Cow<'_, str>) -> Cow<'_, str> {
    let names = source.matches("local").count() + source.matches(',').count();
    if names <= KEPT {
        return source;
    }
    let tokens = tokens(&source);
    let mut table = "_locals".to_owned();
    while tokens.iter().any(|t| t.text == table) {
        table.push('_');
    }
    let mut reader = Reader {
        tokens: &tokens,
        i: 0,
        depth: 0,
        bound: HashMap::new(),
        scopes: vec![Vec::new()],
        own: 0,
        fields: HashSet::new(),
        edits: Vec::new(),
        table,
    };
    if reader.block().is_none() || reader.i < tokens.len() || reader.fields.is_empty() {
        return source;
    }
    let mut edits = reader.edits;
    edits.sort_by_key(|e| e.0);
    let mut out = String::with_capacity(source.len() + edits.len() * 12);
    let mut from = 0;
    for (start, end, text) in edits {
        out.push_str(&source[from..start]);
        out.push_str(&text);
        from = end;
    }
    out.push_str(&source[from..]);
    Cow::Owned(out)
}

/// Reads Lua, each function answering nothing at what it does not know.
struct Reader<'a> {
    tokens: &'a [Token<'a>],
    i: usize,
    depth: usize,
    /// What each name is, the innermost last: a local, or a field of the table.
    bound: HashMap<&'a str, Vec<Option<String>>>,
    /// The names each open scope has.
    scopes: Vec<Vec<&'a str>>,
    /// The file's own locals so far, and the fields taken.
    own: usize,
    fields: HashSet<String>,
    edits: Vec<(usize, usize, String)>,
    table: String,
}

impl<'a> Reader<'a> {
    fn peek(&self) -> &'a str {
        self.ahead(0)
    }

    fn ahead(&self, n: usize) -> &'a str {
        self.tokens.get(self.i + n).map_or("", |t| t.text)
    }

    /// The next token when it is `text`.
    fn take(&mut self, text: &str) -> bool {
        let yes = self.peek() == text;
        self.i += usize::from(yes);
        yes
    }

    fn expect(&mut self, text: &str) -> Option<()> {
        self.take(text).then_some(())
    }

    fn name(&mut self) -> Option<Token<'a>> {
        let t = *self.tokens.get(self.i)?;
        (t.kind == Kind::Name && !KEYWORDS.contains(&t.text)).then(|| {
            self.i += 1;
            t
        })
    }

    fn bind(&mut self, name: &'a str, field: Option<String>) {
        self.bound.entry(name).or_default().push(field);
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(name);
        }
    }

    fn close(&mut self) {
        for name in self.scopes.pop().unwrap_or_default() {
            if let Some(b) = self.bound.get_mut(name) {
                b.pop();
            }
        }
    }

    /// A name read or written.
    fn refer(&mut self, t: Token<'a>) {
        if let Some(Some(field)) = self.bound.get(t.text).and_then(|b| b.last()) {
            let text = format!("{}.{field}", self.table);
            self.edits.push((t.at, t.end(), text));
        }
    }

    /// Statements up to what ends a block, in a scope of their own unless one is open for them.
    fn scoped(&mut self) -> Option<()> {
        self.scopes.push(Vec::new());
        self.block()?;
        self.close();
        Some(())
    }

    fn block(&mut self) -> Option<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        while !matches!(self.peek(), "" | "end" | "else" | "elseif" | "until") {
            self.statement()?;
        }
        self.depth -= 1;
        Some(())
    }

    fn statement(&mut self) -> Option<()> {
        match self.peek() {
            ";" | "break" => self.i += 1,
            "continue" if matches!(self.ahead(1), "end" | ";") => self.i += 1,
            "local" => self.local()?,
            "function" => {
                self.i += 1;
                let t = self.name()?;
                self.refer(t);
                let mut method = false;
                while !method && matches!(self.peek(), "." | ":") {
                    method = self.peek() == ":";
                    self.i += 1;
                    self.name()?;
                }
                self.function(method)?;
            }
            "if" => {
                loop {
                    self.i += 1;
                    self.expression()?;
                    self.expect("then")?;
                    self.scoped()?;
                    if self.peek() != "elseif" {
                        break;
                    }
                }
                if self.take("else") {
                    self.scoped()?;
                }
                self.expect("end")?;
            }
            "while" => {
                self.i += 1;
                self.expression()?;
                self.expect("do")?;
                self.scoped()?;
                self.expect("end")?;
            }
            "do" => {
                self.i += 1;
                self.scoped()?;
                self.expect("end")?;
            }
            "for" => {
                self.i += 1;
                let names = self.names()?;
                if !self.take("=") {
                    self.expect("in")?;
                }
                self.expressions()?;
                self.expect("do")?;
                self.scopes.push(Vec::new());
                for t in names {
                    self.bind(t.text, None);
                }
                self.block()?;
                self.close();
                self.expect("end")?;
            }
            "repeat" => {
                self.i += 1;
                self.scopes.push(Vec::new());
                self.block()?;
                self.expect("until")?;
                // Its condition knows the body's locals.
                self.expression()?;
                self.close();
            }
            "return" => {
                self.i += 1;
                if !matches!(self.peek(), "" | ";" | "end" | "else" | "elseif" | "until") {
                    self.expressions()?;
                }
            }
            _ => {
                self.expressions()?;
                if self.take("=") {
                    self.expressions()?;
                }
            }
        }
        Some(())
    }

    /// `local a, b = ...` and `local function f`, moved when the file has enough locals.
    fn local(&mut self) -> Option<()> {
        let start = self.tokens[self.i];
        self.i += 1;
        let function = self.take("function");
        let names = if function {
            vec![self.name()?]
        } else {
            self.names()?
        };
        let mut fields = vec![None; names.len()];
        if self.scopes.len() == 1 {
            self.own += names.len();
            if self.own > KEPT {
                let first = self.fields.is_empty();
                for (t, field) in names.iter().zip(&mut fields) {
                    let mut to = t.text.to_owned();
                    let mut n = self.fields.len();
                    while !self.fields.insert(to.clone()) {
                        n += 1;
                        to = format!("{}_{n}", t.text);
                    }
                    let text = format!("{}.{to}", self.table);
                    self.edits.push((t.at, t.end(), text));
                    *field = Some(to);
                }
                let table = if first {
                    format!("local {} = {{}}", self.table)
                } else {
                    String::new()
                };
                self.edits.push((start.at, start.end(), table));
            }
        }
        if function {
            let field = fields.pop()?;
            self.bind(names[0].text, field);
            return self.function(false);
        }
        if self.take("=") {
            // The names are not there yet for what they are given.
            self.expressions()?;
        } else if fields[0].is_some() {
            let end = names.last()?.end();
            self.edits.push((end, end, " = nil".to_owned()));
        }
        for (t, field) in names.iter().zip(fields) {
            self.bind(t.text, field);
        }
        Some(())
    }

    fn names(&mut self) -> Option<Vec<Token<'a>>> {
        let mut out = vec![self.name()?];
        while self.take(",") {
            out.push(self.name()?);
        }
        Some(out)
    }

    /// A function from its parameters to its `end`.
    fn function(&mut self, method: bool) -> Option<()> {
        self.scopes.push(Vec::new());
        if method {
            self.bind("self", None);
        }
        self.expect("(")?;
        while !self.take(")") {
            if !self.take("...") {
                let t = self.name()?;
                self.bind(t.text, None);
            }
            if self.peek() != ")" {
                self.expect(",")?;
            }
        }
        self.block()?;
        self.close();
        self.expect("end")
    }

    fn expressions(&mut self) -> Option<()> {
        self.expression()?;
        while self.take(",") {
            self.expression()?;
        }
        Some(())
    }

    fn expression(&mut self) -> Option<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        loop {
            while matches!(self.peek(), "-" | "#" | "not") {
                self.i += 1;
            }
            self.operand()?;
            if !matches!(
                self.peek(),
                "+" | "-"
                    | "*"
                    | "/"
                    | "%"
                    | "^"
                    | ".."
                    | "=="
                    | "~="
                    | "<"
                    | ">"
                    | "<="
                    | ">="
                    | "and"
                    | "or"
            ) {
                break;
            }
            self.i += 1;
        }
        self.depth -= 1;
        Some(())
    }

    fn operand(&mut self) -> Option<()> {
        let t = *self.tokens.get(self.i)?;
        match (t.kind, t.text) {
            (Kind::Number | Kind::Text, _) | (_, "nil" | "true" | "false" | "...") => self.i += 1,
            (_, "function") => {
                self.i += 1;
                return self.function(false);
            }
            (_, "{") => return self.table(),
            (_, "(") => {
                self.i += 1;
                self.expression()?;
                self.expect(")")?;
            }
            _ => {
                let t = self.name()?;
                self.refer(t);
            }
        }
        // Its fields, indexes and calls.
        while let Some(t) = self.tokens.get(self.i) {
            match (t.kind, t.text) {
                (_, "." | ":") => {
                    self.i += 1;
                    self.name()?;
                }
                (_, "[") => {
                    self.i += 1;
                    self.expression()?;
                    self.expect("]")?;
                }
                (_, "(") => {
                    self.i += 1;
                    if !self.take(")") {
                        self.expressions()?;
                        self.expect(")")?;
                    }
                }
                (_, "{") => self.table()?,
                (Kind::Text, _) => self.i += 1,
                _ => break,
            }
        }
        Some(())
    }

    fn table(&mut self) -> Option<()> {
        self.expect("{")?;
        while !self.take("}") {
            if self.take("[") {
                self.expression()?;
                self.expect("]")?;
                self.expect("=")?;
            } else if self.ahead(1) == "=" {
                self.name()?;
                self.i += 1;
            }
            self.expression()?;
            if self.peek() != "}" && !self.take(",") {
                self.expect(";")?;
            }
        }
        Some(())
    }
}
