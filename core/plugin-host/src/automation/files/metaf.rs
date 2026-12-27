//! Metas as Metaf text (`.af`, RynthAi's form), read into the value a `.met` reads into
//! ([`crate::metfile::parse`]), so either runs in the plugin host the same way.
//!
//! ```text
//! ~~ a comment
//! STATE: {Default} ~~ {
//!     IF:    All
//!                 MobsInDist_Name 3 5 {Drudge}
//!                 Not NoMobsInDist 10
//!         DO:    DoAll
//!                     Chat {/say ready}
//!                     SetState {Fight}
//! ~~ }
//! NAV: route1 linear ~~ {
//!     pnt 42.2 33.8 0.05
//!     rcl 42.2 33.8 0 {Lifestone Recall}
//! ~~ }
//! ```
//!
//! Indentation is tabs (shown here as spaces). A condition's children (of `All`, `Any`, `Not`) are the lines indented
//! deeper under it; `DoAll`'s likewise under its `DO:`. A text argument is in braces, which may
//! nest; numbers are bare. A `CreateView`'s XML may run over several lines inside its braces. `EmbedNav <tag>` names a `NAV:` (or RynthAi's `NAVDATA:`) block. The
//! grammar follows RynthSuite's MIT-licensed reader; no code of it is used.

use pyreal_plugin_api::Value;

/// The most rules, route points and lines read.
pub const MAX_RULES: usize = 100_000;
pub const MAX_POINTS: usize = 100_000;
/// How deep conditions and actions may nest.
pub const MAX_DEPTH: usize = 16;

/// A line's tabs and its text without them or a trailing comment.
struct Line<'a> {
    no: usize,
    tabs: usize,
    text: &'a str,
}

/// `text` without a trailing `~~` comment outside braces.
fn uncomment(text: &str) -> &str {
    let mut depth = 0i32;
    let b = text.as_bytes();
    for i in 0..b.len() {
        match b[i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'~' if depth <= 0 && b.get(i + 1) == Some(&b'~') => return text[..i].trim_end(),
            _ => {}
        }
    }
    text.trim_end()
}

/// The arguments after a keyword: bare words and brace groups, in order.
fn args(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some(&(i, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '{' {
            let mut depth = 0;
            let mut end = None;
            for (j, d) in text[i..].char_indices() {
                match d {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(i + j);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let end = end.ok_or_else(|| format!("a brace opened in {text:?} is never closed"))?;
            out.push(text[i + 1..end].to_owned());
            while chars.peek().is_some_and(|&(k, _)| k <= end) {
                chars.next();
            }
        } else {
            let start = i;
            let mut end = text.len();
            while let Some(&(k, d)) = chars.peek() {
                if d.is_whitespace() || d == '{' {
                    end = k;
                    break;
                }
                chars.next();
            }
            out.push(text[start..end].to_owned());
        }
    }
    Ok(out)
}

/// The arguments of a keyword whose last argument is text: `before` arguments read as [`args`]
/// does, then the text: a brace group, or, unbraced (`Expr getvar[a] == 1`), the rest of the line
/// whole rather than its first word.
fn args_then_text(text: &str, before: usize) -> Result<Vec<String>, String> {
    let mut rest = text.trim_start();
    let mut out = Vec::new();
    for _ in 0..before {
        if rest.is_empty() {
            return Ok(out);
        }
        let end = if rest.starts_with('{') {
            let mut depth = 0;
            let mut end = None;
            for (j, d) in rest.char_indices() {
                match d {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(j + 1);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            end.ok_or_else(|| format!("a brace opened in {text:?} is never closed"))?
        } else {
            rest.find(|c: char| c.is_whitespace() || c == '{')
                .unwrap_or(rest.len())
        };
        out.extend(args(&rest[..end])?);
        rest = rest[end..].trim_start();
    }
    if rest.starts_with('{') {
        out.extend(args(rest)?);
    } else if !rest.is_empty() {
        out.push(rest.trim_end().to_owned());
    }
    Ok(out)
}

/// How many arguments come before a keyword's text argument, for a keyword with one last; the
/// keyword in lower case.
fn text_after(kw: &str) -> Option<usize> {
    Some(match kw {
        "chatmatch" | "expr" | "setstate" | "chat" | "doexpr" | "chatexpr" | "destroyview" => 0,
        "itemcountle" | "itemcountge" => 1,
        "mobsindist_name" | "setwatchdog" => 2,
        _ => return None,
    })
}

/// A keyword's arguments, its text argument whole where it has one.
fn args_of(kw: &str, rest: &str) -> Result<Vec<String>, String> {
    match text_after(&kw.to_ascii_lowercase()) {
        Some(n) => args_then_text(rest, n),
        None => args(rest),
    }
}

/// The keyword and the rest of a line.
fn keyword(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| c.is_whitespace() || c == '{')
        .unwrap_or(text.len());
    (&text[..end], text[end..].trim_start())
}

fn int_of(s: &str, what: &str) -> Result<i64, String> {
    s.trim()
        .parse()
        .map_err(|_| format!("{s:?} is not a whole number ({what})"))
}

fn num_of(s: &str, what: &str) -> Result<f64, String> {
    s.trim()
        .parse()
        .map_err(|_| format!("{s:?} is not a number ({what})"))
}

/// Seconds, whole or with a fraction.
fn seconds_of(s: &str, what: &str) -> Result<Value, String> {
    int_of(s, what)
        .map(Value::Int)
        .or_else(|_| num_of(s, what).map(Value::Num))
}

/// A landblock or cell written in hex, as the meta keeps it: a landblock's four digits are its
/// top half.
fn hex_of(s: &str, block: bool) -> Result<i64, String> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    let v = u32::from_str_radix(t, 16).map_err(|_| format!("{s:?} is not a hex number"))?;
    Ok(i64::from(if block && v <= 0xFFFF { v << 16 } else { v }))
}

struct Want<'a> {
    a: Vec<String>,
    kw: &'a str,
}

impl Want<'_> {
    fn arg(&self, i: usize) -> Result<&str, String> {
        self.a
            .get(i)
            .map(String::as_str)
            .ok_or_else(|| format!("{} needs more arguments", self.kw))
    }

    /// The first argument of a keyword that takes text alone: nothing when it was left empty.
    fn text(&self) -> String {
        self.a.first().cloned().unwrap_or_default()
    }
}

/// The vital a RynthAi vital keyword names.
fn vital_of(k: &str) -> &'static str {
    if k.starts_with("mainmana") {
        "mana"
    } else if k.starts_with("mainstam") {
        "stamina"
    } else {
        "health"
    }
}

/// A condition's kind and data from its keyword and arguments (its children apart).
fn condition(kw: &str, rest: &str) -> Result<(String, Value), String> {
    let w = Want {
        a: args_of(kw, rest)?,
        kw,
    };
    let zero = Value::Int(0);
    let k = kw.to_ascii_lowercase();
    Ok(match k.as_str() {
        "never" => ("never".into(), zero),
        "always" => ("always".into(), zero),
        "chatmatch" => ("chat_match".into(), Value::from(w.text())),
        "mainslotsle" => ("pack_slots_le".into(), Value::Int(int_of(w.arg(0)?, kw)?)),
        "secsinstatege" => ("seconds_in_state_ge".into(), seconds_of(w.arg(0)?, kw)?),
        "psecsinstatege" => (
            "seconds_in_state_persist_ge".into(),
            seconds_of(w.arg(0)?, kw)?,
        ),
        "navempty" => ("route_empty".into(), zero),
        "death" => ("died".into(), zero),
        "vendoropen" => ("vendor_open".into(), zero),
        "vendorclosed" => ("vendor_closed".into(), zero),
        "itemcountle" | "itemcountge" => (
            if k == "itemcountle" {
                "item_count_le"
            } else {
                "item_count_ge"
            }
            .into(),
            Value::map()
                .with("n", w.arg(1)?.to_owned())
                .with("c", int_of(w.arg(0)?, kw)?),
        ),
        "mobsindist_name" => (
            "monster_count_within".into(),
            Value::map()
                .with("n", w.arg(2)?.to_owned())
                .with("c", int_of(w.arg(0)?, kw)?)
                .with("r", num_of(w.arg(1)?, kw)?),
        ),
        "mobsindist_priority" => (
            "monster_priority_count_within".into(),
            Value::map()
                .with("c", int_of(w.arg(0)?, kw)?)
                .with("r", num_of(w.arg(1)?, kw)?)
                // The least priority counted: Metaf's third number (none: any monster fought).
                .with(
                    "p",
                    match w.a.get(2) {
                        Some(p) => int_of(p, kw)?,
                        None => 0,
                    },
                ),
        ),
        "needtobuff" => ("need_to_buff".into(), zero),
        "nomobsindist" => (
            "no_monsters_within".into(),
            // One that is no number is RynthAi's 0, which it takes for 20 meters.
            Value::map().with("r", w.arg(0).and_then(|r| num_of(r, kw)).unwrap_or(0.0)),
        ),
        "blocke" => ("landblock".into(), Value::Int(hex_of(w.arg(0)?, true)?)),
        "celle" => ("landcell".into(), Value::Int(hex_of(w.arg(0)?, false)?)),
        "intoportal" => ("portal_entered".into(), zero),
        "exitportal" => ("portal_exited".into(), zero),
        "secsonspellge" => (
            "spell_time_ge".into(),
            Value::map()
                .with("sid", int_of(w.arg(0)?, kw)?)
                .with("sec", seconds_of(w.arg(1)?, kw)?),
        ),
        "bupercentge" => ("burden_ge".into(), Value::Int(int_of(w.arg(0)?, kw)?)),
        "disttortege" => (
            "route_distance_ge".into(),
            Value::Num(num_of(w.arg(0)?, kw)?),
        ),
        "secsonspellle" => (
            "spell_time_le".into(),
            Value::map()
                .with("sid", int_of(w.arg(0)?, kw)?)
                .with("sec", seconds_of(w.arg(1)?, kw)?),
        ),
        // RynthAi's own: a vital's value at most, its percent at least, the vitae penalty at
        // least, and minutes without a kill.
        "mainhealthle" | "mainstamle" | "mainmanale" => (
            "vital_value_le".into(),
            Value::map()
                .with("v", vital_of(&k))
                .with("n", int_of(w.arg(0)?, kw)?),
        ),
        "mainhealthphe" | "mainmanaphe" => (
            "vital_percent_ge".into(),
            Value::map()
                .with("v", vital_of(&k))
                .with("p", int_of(w.arg(0)?, kw)?),
        ),
        "vitaephe" => ("vitae_ge".into(), Value::Int(int_of(w.arg(0)?, kw)?)),
        "nokillsinmins" => {
            let m = num_of(&w.arg(0)?.replace(',', "."), kw)?;
            if !m.is_finite() || m < 0.0 {
                return Err(format!("{m} is not a number of minutes ({kw})"));
            }
            ("no_kills_for".into(), Value::Num(m))
        }
        "expr" => ("expr".into(), Value::map().with("e", w.text())),
        "chatcapture" => (
            "chat_capture".into(),
            Value::map()
                .with("p", w.arg(0)?.to_owned())
                .with("c", w.a.get(1).cloned().unwrap_or_default()),
        ),
        _ => (format!("unknown:{kw}"), Value::from(rest.to_owned())),
    })
}

/// An action's kind and data (its children apart). `navs` gives an embedded route's text by tag.
fn action(
    kw: &str,
    rest: &str,
    navs: &std::collections::BTreeMap<String, String>,
) -> Result<(String, Value), String> {
    let w = Want {
        a: args_of(kw, rest)?,
        kw,
    };
    let zero = Value::Int(0);
    Ok(match kw.to_ascii_lowercase().as_str() {
        "none" => ("none".into(), zero),
        "setstate" => ("set_state".into(), Value::from(w.arg(0)?.to_owned())),
        "chat" => ("chat".into(), Value::from(w.arg(0)?.to_owned())),
        "callstate" => (
            "call_state".into(),
            Value::map()
                .with("st", w.arg(0)?.to_owned())
                .with("ret", w.arg(1)?.to_owned()),
        ),
        "return" => ("return_state".into(), zero),
        "doexpr" => ("expr".into(), Value::map().with("e", w.arg(0)?.to_owned())),
        "chatexpr" => (
            "chat_expr".into(),
            Value::map().with("e", w.arg(0)?.to_owned()),
        ),
        "setwatchdog" => (
            "watchdog_set".into(),
            Value::map()
                .with("s", w.arg(2)?.to_owned())
                // One that is no number is RynthAi's 5 meters, 5 seconds.
                .with("r", num_of(w.arg(0)?, kw).unwrap_or(5.0))
                .with("t", num_of(w.arg(1)?, kw).unwrap_or(5.0)),
        ),
        "clearwatchdog" => ("watchdog_clear".into(), zero),
        "getopt" => (
            "get_option".into(),
            Value::map()
                .with("o", w.arg(0)?.to_owned())
                .with("v", w.arg(1)?.to_owned()),
        ),
        "setopt" => (
            "set_option".into(),
            Value::map()
                .with("o", w.arg(0)?.to_owned())
                .with("v", w.arg(1)?.to_owned()),
        ),
        "createview" => (
            "create_view".into(),
            Value::map()
                .with("n", w.arg(0)?.to_owned())
                .with("x", w.arg(1)?.to_owned()),
        ),
        "destroyview" => ("destroy_view".into(), Value::from(w.arg(0)?.to_owned())),
        "destroyallviews" => ("destroy_all_views".into(), zero),
        "embednav" => {
            let tag = embed_tag(rest, navs).map_or_else(|| w.arg(0).map(str::to_owned), Ok)?;
            // The brace's own name, else (a writer's "[none]") the tag's.
            let braced = match w.a.last() {
                Some(n) if w.a.len() > 1 && rest.trim_end().ends_with('}') => n.as_str(),
                _ => "",
            };
            let name = crate::automation::metas::clean_route_name(
                if braced.is_empty() || crate::automation::metas::is_no_route(braced) {
                    &tag
                } else {
                    braced
                },
            );
            // A route the meta does not carry is looked for in the routes folder by name when
            // the meta is chosen, as RynthAi's MetaManager does (metas::fill_routes).
            let Some(body) = navs.get(&nav_key(&tag)) else {
                return Ok(("walk".into(), Value::map().with("name", name)));
            };
            let read = match crate::navfile::parse(body) {
                Ok(r) => Value::map().with("name", name).with("route", r),
                Err(e) => Value::map().with("name", name).with("error", e),
            };
            ("walk".into(), read.with("text", body.clone()))
        }
        other => (format!("unknown:{other}"), Value::from(rest.to_owned())),
    })
}

/// How an embedded route's name is matched: cleaned and in any case, as RynthAi's.
fn nav_key(name: &str) -> String {
    crate::automation::metas::clean_route_name(name).to_lowercase()
}

/// The route an `EmbedNav` names: everything up to its brace, or, for a carried route with a brace
/// in its own name, up to the last one. `None` with nothing before the brace.
fn embed_tag(rest: &str, navs: &std::collections::BTreeMap<String, String>) -> Option<String> {
    let whole = rest.split('{').next().unwrap_or(rest).trim();
    let braced = rest
        .rfind('{')
        .map(|i| rest[..i].trim())
        .filter(|t| !navs.contains_key(&nav_key(whole)) && navs.contains_key(&nav_key(t)));
    Some(braced.unwrap_or(whole).to_owned()).filter(|t| !t.is_empty())
}

/// The recall spells a route's `rcl` names, by name. RynthAi reads some of them as other spells.
const RECALLS: [(&str, u32); 47] = [
    ("Primary Portal Recall", 48),
    ("Primary Portal", 48),
    ("Lifestone Recall", 1635),
    ("Lifestone", 1635),
    ("Lifestone Sending", 1635),
    ("Lifestone Tie", 1635),
    ("Recall the Sanctuary", 2023),
    ("Sanctuary Recall", 2023),
    ("Aerlinthe Recall", 2041),
    ("Aerlinthe", 2041),
    ("Lyceum Recall", 2358),
    ("Portal Recall", 2645),
    ("Secondary Portal Recall", 2647),
    ("Secondary Portal", 2647),
    ("Mount Lethe Recall", 2813),
    ("Recall Aphus Lassel", 2931),
    ("Aphus Lassel Recall", 2931),
    ("Ulgrim's Recall", 2941),
    ("Recall to the Singularity Caul", 2943),
    ("Glenden Wood Recall", 3865),
    ("Glenden Wood", 3865),
    ("Rossu Morta Chapterhouse Recall", 3929),
    ("Whispering Blade Chapterhouse Recall", 3930),
    ("Bur Recall", 4084),
    ("Call of the Mhoire Forge", 4128),
    ("Mhoire Forge", 4128),
    ("Paradox-touched Olthoi Infested Area Recall", 4198),
    ("Colosseum Recall", 4213),
    ("Colosseum", 4213),
    ("Return to the Keep", 4214),
    ("Celestial Hand Stronghold Recall", 4907),
    ("Eldrytch Web Stronghold Recall", 4908),
    ("Radiant Blood Stronghold Recall", 4909),
    ("Facility Hub Recall", 5175),
    ("Facility Hub", 5175),
    ("Gear Knight Invasion Area Camp Recall", 5330),
    ("Gear Knight Recall", 5330),
    ("Gear Knight", 5330),
    ("Lost City of Neftet Recall", 5541),
    ("Neftet Recall", 5541),
    ("Neftet", 5541),
    ("Rynthid Recall", 6150),
    ("Rynthid", 6150),
    ("Viridian Rise Recall", 6321),
    ("Viridian Rise", 6321),
    ("Viridian Rise Great Tree Recall", 6322),
    ("Viridian Rise Great Tree", 6322),
];

/// The spell an `rcl` names, 0 for a name that is none.
pub(crate) fn recall_spell(name: &str) -> u32 {
    let named = |(n, _): &&(&str, u32)| n.eq_ignore_ascii_case(name.trim());
    RECALLS.iter().find(named).map_or(0, |(_, id)| *id)
}

/// One `NAV:` block's point lines as a route's text, by the route kind word.
fn nav_text(kind: &str, points: &[(usize, &str)]) -> Result<String, String> {
    let k = match kind.to_ascii_lowercase().as_str() {
        "circular" | "" => 1,
        "linear" => 2,
        "follow" => 3,
        "once" => 4,
        other => return Err(format!("{other:?} is not a route kind")),
    };
    let mut lines: Vec<String> = Vec::new();
    let mut count = 0usize;
    if k == 3 {
        let (no, text) = points.first().ok_or("a follow route names no one")?;
        let (kw, rest) = keyword(text);
        let a = args(rest).map_err(|e| format!("line {no}: {e}"))?;
        if !kw.eq_ignore_ascii_case("flw") || a.len() < 2 {
            return Err(format!("line {no}: a follow route is flw <id> {{name}}"));
        }
        let id = i64::from_str_radix(a[0].trim_start_matches("0x"), 16)
            .or_else(|_| a[0].parse())
            .map_err(|_| format!("line {no}: {:?} is not an object id", a[0]))?;
        return Ok(format!("uTank2 NAV 1.2\n3\n{}\n{id}\n", a[1]));
    }
    for (no, text) in points {
        if count >= MAX_POINTS {
            return Err(format!("more than {MAX_POINTS} route points"));
        }
        let (kw, rest) = keyword(text);
        let a = args(rest).map_err(|e| format!("line {no}: {e}"))?;
        let at = |i: usize| -> Result<f64, String> {
            a.get(i)
                .ok_or_else(|| format!("line {no}: {kw} needs more arguments"))
                .and_then(|s| num_of(s, kw).map_err(|e| format!("line {no}: {e}")))
        };
        let (x, y, z) = (at(0)?, at(1)?, at(2)?);
        let place = |ty: i64| {
            vec![
                ty.to_string(),
                x.to_string(),
                y.to_string(),
                z.to_string(),
                "0".into(),
            ]
        };
        let text_at = |i: usize| -> Result<String, String> {
            a.get(i)
                .cloned()
                .ok_or_else(|| format!("line {no}: {kw} needs more arguments"))
        };
        let mut p = match kw.to_ascii_lowercase().as_str() {
            "pnt" => place(0),
            "chk" => place(8),
            "rcl" => {
                let mut p = place(2);
                p.push(recall_spell(&text_at(3)?).to_string());
                p
            }
            "pau" => {
                let mut p = place(3);
                p.push(
                    int_of(&text_at(3)?, "pause")
                        .map_err(|e| format!("line {no}: {e}"))?
                        .to_string(),
                );
                p
            }
            "cht" => {
                let mut p = place(4);
                p.push(text_at(3)?);
                p
            }
            "vnd" => {
                let id = text_at(3)?;
                let id = i64::from_str_radix(id.trim_start_matches("0x"), 16)
                    .map_err(|_| format!("line {no}: {id:?} is not an object id"))?;
                let mut p = place(5);
                p.push(id.to_string());
                p.push(text_at(4)?);
                p
            }
            "ptl" | "tlk" => {
                let (tx, ty, tz) = (at(3)?, at(4)?, at(5)?);
                let class = text_at(6)?
                    .parse::<i64>()
                    .unwrap_or(if kw == "ptl" { 14 } else { 37 });
                let name = text_at(7)?;
                if kw.eq_ignore_ascii_case("ptl") {
                    let mut p = place(6);
                    p.extend([
                        name,
                        class.to_string(),
                        "False".into(),
                        ty.to_string(),
                        tx.to_string(),
                        tz.to_string(),
                    ]);
                    p
                } else {
                    let mut p = place(7);
                    p.extend([
                        name,
                        class.to_string(),
                        "False".into(),
                        tx.to_string(),
                        ty.to_string(),
                        tz.to_string(),
                    ]);
                    p
                }
            }
            "jmp" => {
                let heading = at(3)?;
                let shift = text_at(4)?.trim().eq_ignore_ascii_case("true");
                let ms = at(5)?;
                let mut p = place(9);
                p.extend([
                    heading.to_string(),
                    (if shift { "True" } else { "False" }).into(),
                    ms.to_string(),
                ]);
                p
            }
            other => return Err(format!("line {no}: {other:?} is not a route point")),
        };
        // `place` wrote east-west then north-south: the route's lines are type, east-west,
        // north-south, height, then an unused line.
        lines.append(&mut p);
        count += 1;
    }
    Ok(format!(
        "uTank2 NAV 1.2\n{k}\n{count}\n{}\n",
        lines.join("\n")
    ))
}

/// How many braces `text` leaves open, a trailing comment apart.
fn open_braces(text: &str) -> i32 {
    braces(uncomment(text))
}

/// The braces `text` opens, less those it closes.
fn braces(text: &str) -> i32 {
    text.bytes().fold(0, |d, b| match b {
        b'{' => d + 1,
        b'}' => d - 1,
        _ => d,
    })
}

/// Whether a line is a `CreateView`, whose XML may run over several lines.
fn is_view(text: &str) -> bool {
    let (kw, rest) = keyword(text.trim());
    let kw = if kw.eq_ignore_ascii_case("DO:") {
        keyword(rest).0
    } else {
        kw
    };
    kw.eq_ignore_ascii_case("CreateView")
}

/// The lines of `text` with their numbers. A `CreateView` whose XML runs over several lines is
/// one line, up to the brace that closes it, with the XML's own line ends kept.
pub(crate) fn whole_lines(text: &str) -> Vec<(usize, &str)> {
    let mut spans = Vec::new();
    let mut at = 0;
    for piece in text.split_inclusive('\n') {
        let end = at + piece.len();
        spans.push((at, end - usize::from(piece.ends_with('\n'))));
        at = end;
    }
    // Each line's depth in braces from the start, and the lowest any line from it on comes to,
    // so a view that is never closed is known without reading to the end for it.
    let mut depths = Vec::with_capacity(spans.len());
    let mut d = 0i32;
    for &(s, e) in &spans {
        d += braces(&text[s..e]);
        depths.push(d);
    }
    let mut lowest = depths.clone();
    for k in (1..lowest.len()).rev() {
        lowest[k - 1] = lowest[k - 1].min(lowest[k]);
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < spans.len() {
        let (start, mut end) = spans[i];
        let mut next = i + 1;
        let mut depth = open_braces(&text[start..end]);
        let closes = lowest
            .get(next)
            .is_some_and(|low| depth + low - depths[i] <= 0);
        if depth > 0 && closes && is_view(&text[start..end]) {
            for (k, &(s, e)) in spans.iter().enumerate().skip(i + 1) {
                depth += braces(&text[s..e]);
                if depth <= 0 {
                    end = e;
                    next = k + 1;
                    break;
                }
            }
        }
        out.push((i + 1, &text[start..end]));
        i = next;
    }
    out
}

/// [`whole_lines`] with each one's tabs counted.
fn lines_of(text: &str) -> Vec<Line<'_>> {
    whole_lines(text)
        .into_iter()
        .map(|(no, l)| {
            let tabs = l.bytes().take_while(|b| *b == b'\t').count();
            Line {
                no,
                tabs,
                text: l[tabs..].trim_end_matches('\r'),
            }
        })
        .collect()
}

/// Read a meta's Metaf text into `{ rules = { { state, condition, action }, … } }`.
///
/// # Errors
/// Not a meta; the error says the line where it stopped making sense.
pub fn parse(text: &str) -> Result<Value, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let all = lines_of(text);
    // The routes first, so a rule may name one written after it.
    let mut navs = std::collections::BTreeMap::new();
    let mut i = 0;
    while i < all.len() {
        let t = all[i].text.trim();
        let (kw, rest) = keyword(t);
        if kw.eq_ignore_ascii_case("NAV:") || kw.eq_ignore_ascii_case("NAVDATA:") {
            let head = uncomment(rest);
            let words: Vec<&str> = head.split_whitespace().collect();
            let first = *words
                .first()
                .ok_or(format!("line {}: a route with no name", all[i].no))?;
            let data = kw.eq_ignore_ascii_case("NAVDATA:");
            // A NAVDATA's name is all before its line count, spaces included.
            let tag = match head.trim().rsplit_once(char::is_whitespace) {
                Some((name, _count)) if data => name,
                _ => first,
            };
            let start = i + 1;
            i += 1;
            while i < all.len() && all[i].text.trim() != "~~ }" {
                i += 1;
            }
            let body: Vec<(usize, &str)> = all[start..i.min(all.len())]
                .iter()
                .map(|l| (l.no, uncomment(l.text.trim())))
                .filter(|(_, t)| !t.is_empty())
                .collect();
            let route = if data {
                let mut s = body.iter().map(|(_, t)| *t).collect::<Vec<_>>().join("\n");
                s.push('\n');
                s
            } else {
                nav_text(words.get(1).copied().unwrap_or(""), &body)?
            };
            navs.insert(nav_key(tag), route);
        }
        i += 1;
    }
    let mut rules = Vec::new();
    let mut state: Option<String> = None;
    // RynthAi's `~~ @disabled` line before a rule: the rule is read but never runs.
    let mut disabled = false;
    let mut i = 0;
    while i < all.len() {
        let line = &all[i];
        let t = uncomment(line.text.trim());
        let (kw, rest) = keyword(t);
        if t.is_empty() || t.starts_with("~~") {
            if t == "~~ }" {
                state = None;
            }
            if line.text.trim() == "~~ }" {
                disabled = false;
            }
            if line.text.trim().eq_ignore_ascii_case("~~ @disabled") {
                disabled = true;
            }
            i += 1;
            continue;
        }
        if kw.eq_ignore_ascii_case("STATE:") {
            disabled = false;
            let a = args(rest).map_err(|e| format!("line {}: {e}", line.no))?;
            state = Some(
                a.into_iter()
                    .next()
                    .ok_or(format!("line {}: a state with no name", line.no))?,
            );
            i += 1;
            continue;
        }
        if kw.eq_ignore_ascii_case("NAV:") || kw.eq_ignore_ascii_case("NAVDATA:") {
            i += 1;
            while i < all.len() && all[i].text.trim() != "~~ }" {
                i += 1;
            }
            i += 1;
            continue;
        }
        if !kw.eq_ignore_ascii_case("IF:") {
            return Err(format!(
                "line {}: {t:?} is not a rule (IF:), a state or a route",
                line.no
            ));
        }
        let Some(st) = state.clone() else {
            return Err(format!("line {}: a rule outside a state", line.no));
        };
        if rules.len() >= MAX_RULES {
            return Err(format!("more than {MAX_RULES} rules"));
        }
        // The condition's lines: this one and those deeper, up to its DO:.
        let if_tabs = line.tabs;
        let mut j = i + 1;
        while j < all.len() {
            let (k, _) = keyword(all[j].text.trim());
            if k.eq_ignore_ascii_case("DO:")
                || k.eq_ignore_ascii_case("IF:")
                || all[j].text.trim().starts_with("~~ }")
            {
                break;
            }
            j += 1;
        }
        let cond_lines: Vec<(usize, usize, &str)> = std::iter::once((line.no, if_tabs, rest))
            .chain(
                all[i + 1..j]
                    .iter()
                    .map(|l| (l.no, l.tabs, uncomment(l.text.trim()))),
            )
            .filter(|(_, _, t)| !t.is_empty() && !t.starts_with("~~"))
            .collect();
        if cond_lines.is_empty() {
            return Err(format!("line {}: missing condition after IF:", line.no));
        }
        let mut at = 0;
        let cond = cond_tree(&cond_lines, &mut at, 0)?;
        let Some(do_line) = all
            .get(j)
            .filter(|l| keyword(l.text.trim()).0.eq_ignore_ascii_case("DO:"))
        else {
            return Err(format!("line {}: a rule with no DO:", line.no));
        };
        let (_, do_rest) = keyword(uncomment(do_line.text.trim()));
        let mut k = j + 1;
        while k < all.len() {
            let t = all[k].text.trim();
            let (kw, _) = keyword(t);
            if kw.eq_ignore_ascii_case("IF:")
                || kw.eq_ignore_ascii_case("STATE:")
                || kw.eq_ignore_ascii_case("NAV:")
                || t.starts_with("~~ }")
                || all[k].tabs <= do_line.tabs
            {
                break;
            }
            k += 1;
        }
        let act_lines: Vec<(usize, usize, &str)> =
            std::iter::once((do_line.no, do_line.tabs, do_rest))
                .chain(
                    all[j + 1..k]
                        .iter()
                        .map(|l| (l.no, l.tabs, uncomment(l.text.trim()))),
                )
                .filter(|(_, _, t)| !t.is_empty() && !t.starts_with("~~"))
                .collect();
        if act_lines.is_empty() {
            return Err(format!("line {}: missing action after DO:", do_line.no));
        }
        let mut at = 0;
        let act = act_tree(&act_lines, &mut at, 0, &navs)?;
        let mut rule = Value::map()
            .with("state", st)
            .with("condition", cond)
            .with("action", act);
        if std::mem::take(&mut disabled) {
            rule = rule.with("disabled", true);
        }
        rules.push(rule);
        i = k;
    }
    Ok(Value::map().with("rules", Value::List(rules)))
}

fn entry(kind: String, data: Value) -> Value {
    Value::map().with("kind", kind).with("data", data)
}

/// The condition at `lines[*at]` with its children, the lines after it indented deeper.
fn cond_tree(
    lines: &[(usize, usize, &str)],
    at: &mut usize,
    depth: usize,
) -> Result<Value, String> {
    let (no, tabs, text) = lines[*at];
    if depth > MAX_DEPTH {
        return Err(format!(
            "line {no}: conditions nested more than {MAX_DEPTH} deep"
        ));
    }
    *at += 1;
    let (kw, rest) = keyword(text);
    let kind = kw.to_ascii_lowercase();
    if matches!(kind.as_str(), "all" | "any" | "not") {
        let mut children = Vec::new();
        if kind == "not" && !rest.is_empty() {
            // The operand on the same line, with any children of its own after it.
            let mut inner = vec![(no, tabs, rest)];
            let mut k = *at;
            while k < lines.len() && lines[k].1 > tabs {
                inner.push(lines[k]);
                k += 1;
            }
            let mut a = 0;
            children.push(cond_tree(&inner, &mut a, depth + 1)?);
            *at = k;
        } else {
            while *at < lines.len() && lines[*at].1 > tabs {
                children.push(cond_tree(lines, at, depth + 1)?);
            }
        }
        let name = if kind == "not" { "no" } else { kind.as_str() };
        if kind == "not" && children.len() > 1 {
            return Err(format!("line {no}: Not takes one condition"));
        }
        return Ok(entry(name.to_owned(), Value::List(children)));
    }
    let (k, d) = condition(kw, rest).map_err(|e| format!("line {no}: {e}"))?;
    Ok(entry(k, d))
}

/// The action at `lines[*at]` with `DoAll`'s children.
fn act_tree(
    lines: &[(usize, usize, &str)],
    at: &mut usize,
    depth: usize,
    navs: &std::collections::BTreeMap<String, String>,
) -> Result<Value, String> {
    let (no, tabs, text) = lines[*at];
    if depth > MAX_DEPTH {
        return Err(format!(
            "line {no}: actions nested more than {MAX_DEPTH} deep"
        ));
    }
    *at += 1;
    let (kw, rest) = keyword(text);
    if kw.eq_ignore_ascii_case("DoAll") {
        let mut children = Vec::new();
        while *at < lines.len() && lines[*at].1 > tabs {
            children.push(act_tree(lines, at, depth + 1, navs)?);
        }
        return Ok(entry("multiple".into(), Value::List(children)));
    }
    let (k, d) = action(kw, rest, navs).map_err(|e| format!("line {no}: {e}"))?;
    Ok(entry(k, d))
}

/// Whether `text` reads as Metaf rather than a `.met`: its first line that is not blank or a
/// comment opens a state or a route.
#[must_use]
pub fn is_metaf(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("~~"))
        .is_some_and(|l| {
            l.starts_with("STATE:") || l.starts_with("NAV:") || l.starts_with("NAVDATA:")
        })
}
