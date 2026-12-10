//! Reading VTank-format navigation routes (`.nav` files), for `dereth.nav`'s import.
//!
//! The format is plain text, one value a line (the layout as UtilityBelt's MIT-licensed route
//! reader reads it; see `docs/plugins/THIRD-PARTY.md`):
//!
//! ```text
//! uTank2 NAV 1.2        header
//! 1                     route kind: 1 circular, 2 linear, 3 follow, 4 once
//! 3                     waypoints (a follow route has a name and an object id instead)
//! 0                     the first waypoint's type, then its lines
//! …
//! ```
//!
//! Every waypoint begins with its place: east-west and north-south map coordinates, the height
//! in map units (240 m), and one unused line. Then, by type:
//!
//! | type | name | more lines |
//! |---|---|---|
//! | 0 | point | none |
//! | 1 | portal (by object) | the portal's object id |
//! | 6 | portal | the portal's name, its object class, whether it is tied (`True`/`False`), its exit's east-west, north-south and height |
//! | 2 | recall | the recall spell's id |
//! | 3 | pause | milliseconds |
//! | 4 | chat | the line to say or command to type |
//! | 5 | vendor | the vendor's object id, its name |
//! | 7 | use_npc | the NPC's name, its object class, whether it is tied, its east-west, north-south and height |
//! | 8 | checkpoint | none |
//! | 9 | jump | heading, whether shift is held, milliseconds |
//!
//! A route is read the way RynthAi's `NavRouteParser.LoadFromLines` reads one. A waypoint that
//! does not read, or one of a type the reader does not know, ends the reading there: the points
//! before it are kept and the route carries a `warning` saying where it stopped. A count larger
//! than the file holds reads the points that are there, a negative count reads none, and a route
//! kind VTank never writes is kept as its number. Numbers may have spaces round them and a comma
//! for the decimal point ("33,6"). A height above 5 map units (1.2 km) was written in metres by an
//! older RynthAi and is read as metres. Each place also keeps its height in map units as written
//! (`nz`), so a route saved again writes it back as it was.

use pyreal_plugin_api::Value;

use crate::places::UNIT;

/// A number line of a route (RynthAi's `NavRouteParser.ParseNumber`): spaces round it allowed, and
/// a comma with no point in the line is the decimal point.
fn number(s: &str) -> Option<f64> {
    let s = s.trim();
    let fixed;
    let s = if s.contains(',') && !s.contains('.') {
        fixed = s.replace(',', ".");
        fixed.as_str()
    } else {
        s
    };
    s.parse::<f64>().ok()
}

/// A whole number line, spaces round it allowed.
fn whole(s: &str) -> Option<i64> {
    s.trim().parse::<i64>().ok()
}

/// A portal's tie flag (RynthAi's `ParseTieFlag`): `True` or `False` in any case, or `1`.
fn tie_flag(s: &str) -> bool {
    let t = s.trim();
    if t.eq_ignore_ascii_case("true") {
        return true;
    }
    t == "1"
}

/// A place as a route point keeps it: map coordinates, the height in metres, and the height in
/// map units as the file had it.
fn place(ns: f64, ew: f64, nz: f64) -> Value {
    Value::map()
        .with("ns", ns)
        .with("ew", ew)
        .with("z", nz * UNIT)
        .with("nz", nz)
}

/// A route read into the value `dereth.nav` works with: `{ kind, points = { … } }` or, for a
/// follow route, `{ kind = "follow", target = name, target_id = id }`. A route the reading
/// stopped short in has a `warning`.
///
/// # Errors
/// Not a route: no header, or a route kind or waypoint count that is not a whole number.
pub fn parse(text: &str) -> Result<Value, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.lines().collect();
    let header = lines.first().copied().unwrap_or_default();
    if !header.to_ascii_lowercase().contains("utank2 nav") {
        return Err(format!("{header:?} is not a route's header"));
    }
    let kind_line = lines.get(1).ok_or("the file ends before the route kind")?;
    let count_line = lines
        .get(2)
        .ok_or("the file ends before the waypoint count")?;
    // A follow route names the player in place of a waypoint count; the id after it may be
    // missing or not a number, which reads as 0.
    if whole(kind_line) == Some(3) && whole(count_line).is_none() {
        let id = lines
            .get(3)
            .and_then(|l| l.trim().parse::<u32>().ok())
            .unwrap_or(0);
        return Ok(Value::map()
            .with("kind", "follow")
            .with("target", count_line.trim())
            .with("target_id", i64::from(id)));
    }
    let k = whole(kind_line).ok_or_else(|| {
        format!(
            "{:?} is not a route kind: the header does not read",
            kind_line.trim()
        )
    })?;
    let count = whole(count_line).ok_or_else(|| {
        format!(
            "{:?} is not a waypoint count: the header does not read",
            count_line.trim()
        )
    })?;
    let kind = match k {
        1 => "circular".to_owned(),
        2 => "linear".to_owned(),
        3 => "follow".to_owned(),
        4 => "once".to_owned(),
        other => other.to_string(),
    };
    let mut points = Vec::new();
    let mut warning = None;
    let mut at = 3usize;
    for i in 0..count.max(0) {
        if at >= lines.len() {
            break;
        }
        let first = at;
        match waypoint(&lines, &mut at) {
            Ok(p) => points.push(p),
            Err(why) => {
                warning = Some(format!(
                    "Waypoint {} (line {}) {why}, so the route stops before it ({} {} read).",
                    i + 1,
                    first + 1,
                    points.len(),
                    if points.len() == 1 { "point" } else { "points" }
                ));
                break;
            }
        }
    }
    let mut route = Value::map()
        .with("kind", kind)
        .with("points", Value::List(points));
    if let Some(w) = warning {
        route = route.with("warning", w);
    }
    Ok(route)
}

/// The waypoint whose type line is `lines[*at]`, read; `at` moves past it.
fn waypoint(lines: &[&str], at: &mut usize) -> Result<Value, String> {
    let mut next = || -> Result<&str, String> {
        let l = lines
            .get(*at)
            .copied()
            .ok_or_else(|| "is cut off by the end of the file".to_owned())?;
        *at += 1;
        Ok(l)
    };
    let num = |s: &str, what: &str| number(s).ok_or_else(|| format!("has {s:?} for its {what}"));
    let int = |s: &str, what: &str| whole(s).ok_or_else(|| format!("has {s:?} for its {what}"));
    let ty = int(next()?, "type")?;
    if !matches!(ty, 0..=9) {
        return Err(format!("is of type {ty}, which the reader does not know"));
    }
    let ew = num(next()?, "east-west")?;
    let ns = num(next()?, "north-south")?;
    let mut nz = num(next()?, "height")?;
    // Heights in metres from an older RynthAi: no real point is 5 map units (1.2 km) high.
    if nz.abs() > 5.0 {
        nz /= UNIT;
    }
    next()?;
    let p = Value::map().with("position", place(ns, ew, nz));
    Ok(match ty {
        0 => p.with("kind", "point"),
        8 => p.with("kind", "checkpoint"),
        // The older portal waypoint names the portal by its object id alone, as the public
        // routes that carry one show.
        1 => p
            .with("kind", "portal")
            .with("id", int(next()?, "portal object id")?),
        // A portal and an NPC: the object's name, its class, the tie flag, and the object's
        // place east-west first, as every route VTank and RynthAi wrote has it. The object's
        // height is read as it is.
        6 | 7 => {
            let name = next()?.to_owned();
            let class = int(next()?, "object class")?;
            let tie = tie_flag(next()?);
            let ew = num(next()?, "object's east-west")?;
            let ns = num(next()?, "object's north-south")?;
            let z = num(next()?, "object's height")?;
            let p = if ty == 6 {
                p.with("kind", "portal")
                    .with("name", name)
                    .with("class", class)
                    .with("exit", place(ns, ew, z))
            } else {
                p.with("kind", "use_npc")
                    .with("name", name)
                    .with("class", class)
                    .with("at", place(ns, ew, z))
            };
            if tie {
                p.with("tie", true)
            } else {
                p
            }
        }
        2 => p
            .with("kind", "recall")
            .with("spell", int(next()?, "recall spell")?),
        3 => p.with("kind", "pause").with("ms", int(next()?, "pause")?),
        // The line as it is, spaces and all.
        4 => p.with("kind", "chat").with("text", next()?.to_owned()),
        5 => {
            let id = int(next()?, "vendor id")?;
            p.with("kind", "vendor")
                .with("id", id)
                .with("name", next()?.to_owned())
        }
        _ => {
            let heading = num(next()?, "jump heading")?;
            let shift = next()?.trim().eq_ignore_ascii_case("true");
            let ms = num(next()?, "jump time")?;
            p.with("kind", "jump")
                .with("heading", heading)
                .with("shift", shift)
                .with("ms", ms)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_route_reads_its_kind_and_each_waypoint_by_type() {
        let text = "uTank2 NAV 1.2\n2\n3\n0\n33.8\n42.2\n0.05\n0\n3\n33.9\n42.3\n0\n0\n1500\n\
                    4\n34\n42.4\n0\n0\n/say hi\n";
        let r = parse(text).expect("reads");
        assert_eq!(r.get("kind").as_str(), Some("linear"));
        let pts = r.get("points").as_list().expect("points");
        assert_eq!(pts.len(), 3);
        assert_eq!(pts[0].get("kind").as_str(), Some("point"));
        assert_eq!(pts[0].get("position").get("ns").as_f64(), Some(42.2));
        assert!((pts[0].get("position").get("z").as_f64().unwrap_or(0.0) - 12.0).abs() < 1e-9);
        assert_eq!(pts[1].get("ms").as_i64(), Some(1500));
        assert_eq!(pts[2].get("text").as_str(), Some("/say hi"));
    }

    #[test]
    fn an_older_portal_waypoint_names_its_portal_by_object_id() {
        let text = "uTank2 NAV 1.2
4
2
2
95.4
2.3
0.24
0
2931
                    1
95.4
2.3
0.24
0
2137530392
";
        let r = parse(text).expect("reads");
        let pts = r.get("points").as_list().expect("points");
        assert_eq!(pts[0].get("spell").as_i64(), Some(2931));
        assert_eq!(pts[1].get("kind").as_str(), Some("portal"));
        assert_eq!(pts[1].get("id").as_i64(), Some(2_137_530_392));
    }

    #[test]
    fn a_named_portal_reads_its_exit_east_west_first_and_writes_back_as_it_was() {
        // A portal step as RynthAi records one: the exit lies a few metres from the waypoint
        // read east-west first, and kilometres off the other way round.
        let text = "uTank2 NAV 1.2\r\n4\r\n1\r\n6\r\n-41.45\r\n87.3\r\n0\r\n0\r\n\
                    Portal to Mayoi\r\n14\r\nTrue\r\n-41.46\r\n87.31\r\n0\r\n";
        let r = parse(text).expect("reads");
        let p = &r.get("points").as_list().expect("points")[0];
        let (at, exit) = (p.get("position"), p.get("exit"));
        assert_eq!(exit.get("ew").as_f64(), Some(-41.46));
        assert_eq!(exit.get("ns").as_f64(), Some(87.31));
        let d = |k: &str| {
            (at.get(k).as_f64().unwrap_or(0.0) - exit.get(k).as_f64().unwrap_or(9.0)).abs()
        };
        assert!(d("ew") < 0.05 && d("ns") < 0.05);
        assert_eq!(p.get("tie").as_bool(), Some(true));
        let back = crate::automation::files::nav::write(&r).expect("writes");
        assert_eq!(back, text);
    }

    #[test]
    fn a_follow_route_names_its_target_and_a_broken_file_says_where() {
        let r = parse("uTank2 NAV 1.2\n3\nLeader\n1342177281\n").expect("reads");
        assert_eq!(r.get("target").as_str(), Some("Leader"));
        assert!(parse("not a route").is_err());
        // RynthAi keeps what was read before a broken or unknown waypoint and says where it
        // stopped; Pyreal used to refuse the whole file.
        let cut = parse("uTank2 NAV 1.2\n1\n1\n0\n1\n").expect("reads");
        assert_eq!(cut.get("points").as_list().map(<[_]>::len), Some(0));
        assert!(cut
            .get("warning")
            .as_str()
            .unwrap_or("")
            .contains("Waypoint 1"));
        let unknown = parse("uTank2 NAV 1.2\n1\n1\n99\n0\n0\n0\n0\n").expect("reads");
        assert!(unknown
            .get("warning")
            .as_str()
            .unwrap_or("")
            .contains("type 99"));
    }

    fn lines(ls: &[&str]) -> String {
        ls.join("\r\n") + "\r\n"
    }

    fn points(r: &pyreal_plugin_api::Value) -> &[pyreal_plugin_api::Value] {
        r.get("points").as_list().unwrap_or_default()
    }

    fn written(r: &pyreal_plugin_api::Value) -> String {
        crate::automation::files::nav::write(r).expect("writes")
    }

    // RynthAi's NavFormatTests fixtures, written by hand for its tests.
    #[rustfmt::skip]
    const CIRCULAR_HUNT: &[&str] = &[
        "uTank2 NAV 1.2", "1", "7",
        "0", "33.6012", "42.4987", "0.05", "0",
        "0", "33.6158", "42.5143", "0.0512", "0",
        "8", "33.6304", "42.5049", "0.0525", "0",
        "3", "33.6304", "42.5049", "0.0525", "0", "3000",
        "4", "33.6304", "42.5049", "0.0525", "0", "/vt opt set EnableLooting true",
        "9", "33.6221", "42.4913", "0.06", "0", "135.5", "False", "420",
        "0", "33.6087", "42.4901", "0.055", "0",
    ];
    #[rustfmt::skip]
    const ONCE_TOWN_RUN: &[&str] = &[
        "uTank2 NAV 1.2", "4", "6",
        "2", "33.6", "42.5", "0", "0", "1635",
        "0", "33.62", "42.53", "0.05", "0",
        "5", "33.625", "42.535", "0.05", "0", "2147484001", "Tinker Aldo",
        "6", "33.63", "42.54", "0.05", "0", "Town Network Portal", "14", "1", "33.631", "42.541", "0.052",
        "7", "-45.5", "90.2", "0.1", "0", "Guard Captain Ilsa", "37", "False", "-45.502", "90.203", "0.101",
        "2", "-45.5", "90.2", "0.1", "0", "48",
    ];

    #[test]
    fn a_hunting_route_reads_every_kind_and_writes_back_line_for_line() {
        // NavFormatTests.CircularFile and LinearFile.
        let r = parse(&lines(CIRCULAR_HUNT)).expect("reads");
        assert!(r.get("warning").is_nil());
        assert_eq!(r.get("kind").as_str(), Some("circular"));
        let p = points(&r);
        let kinds: Vec<&str> = p
            .iter()
            .map(|p| p.get("kind").as_str().unwrap_or(""))
            .collect();
        assert_eq!(
            kinds,
            [
                "point",
                "point",
                "checkpoint",
                "pause",
                "chat",
                "jump",
                "point"
            ]
        );
        assert_eq!(p[0].get("position").get("ew").as_f64(), Some(33.6012));
        assert_eq!(p[0].get("position").get("ns").as_f64(), Some(42.4987));
        assert_eq!(p[3].get("ms").as_i64(), Some(3000));
        assert_eq!(
            p[4].get("text").as_str(),
            Some("/vt opt set EnableLooting true")
        );
        assert_eq!(p[5].get("heading").as_f64(), Some(135.5));
        assert_eq!(p[5].get("shift").as_bool(), Some(false));
        assert_eq!(p[5].get("ms").as_f64(), Some(420.0));
        assert_eq!(written(&r), lines(CIRCULAR_HUNT));
        let linear = [
            "uTank2 NAV 1.2",
            "2",
            "3",
            "0",
            "-12.25",
            "8.75",
            "0.2",
            "0",
            "0",
            "-12.3",
            "8.8",
            "0.21",
            "0",
            "0",
            "-12.35",
            "8.85",
            "0.215",
            "0",
        ];
        assert_eq!(
            written(&parse(&lines(&linear)).expect("reads")),
            lines(&linear)
        );
    }

    #[test]
    fn a_town_run_reads_its_recalls_vendor_portal_and_npc() {
        // NavFormatTests.OnceFile: a numeric tie flag 1 reads as tied and is written back True.
        let r = parse(&lines(ONCE_TOWN_RUN)).expect("reads");
        let p = points(&r);
        assert_eq!(p.len(), 6);
        assert_eq!(p[0].get("spell").as_i64(), Some(1635));
        assert_eq!(p[2].get("id").as_i64(), Some(2_147_484_001));
        assert_eq!(p[2].get("name").as_str(), Some("Tinker Aldo"));
        assert_eq!(p[3].get("name").as_str(), Some("Town Network Portal"));
        assert_eq!(p[3].get("tie").as_bool(), Some(true));
        assert_eq!(p[3].get("exit").get("ns").as_f64(), Some(42.541));
        assert_eq!(p[4].get("kind").as_str(), Some("use_npc"));
        assert_eq!(p[4].get("class").as_i64(), Some(37));
        assert!(p[4].get("tie").is_nil());
        let again = parse(&written(&r)).expect("reads back");
        assert_eq!(again.get("points"), r.get("points"));
        let mut want = ONCE_TOWN_RUN.to_vec();
        let tie = want.iter().position(|l| *l == "1").expect("the tie line");
        want[tie] = "True";
        assert_eq!(written(&r), lines(&want));
    }

    #[test]
    fn an_npc_steps_tie_flag_is_written_as_it_was_read() {
        let text = lines(&[
            "uTank2 NAV 1.2",
            "4",
            "1",
            "7",
            "1",
            "2",
            "0",
            "0",
            "Guard",
            "37",
            "True",
            "1",
            "2",
            "0",
        ]);
        let r = parse(&text).expect("reads");
        assert_eq!(points(&r)[0].get("tie").as_bool(), Some(true));
        assert_eq!(written(&r), text);
    }

    #[test]
    fn a_follow_route_reads_with_or_without_its_id() {
        // NavFormatTests.FollowFile.
        let r = parse("uTank2 NAV 1.2\r\n3\r\nVessa Thornwood\r\n1342177301\r\n").expect("reads");
        assert_eq!(r.get("target").as_str(), Some("Vessa Thornwood"));
        assert_eq!(r.get("target_id").as_i64(), Some(1_342_177_301));
        let no_id = parse("uTank2 NAV 1.2\n3\nVessa Thornwood\n").expect("reads");
        assert_eq!(no_id.get("target_id").as_i64(), Some(0));
        let bad_id = parse("uTank2 NAV 1.2\n3\nVessa Thornwood\nnot-an-id\n").expect("reads");
        assert_eq!(bad_id.get("target_id").as_i64(), Some(0));
        assert!(bad_id.get("warning").is_nil());
        let blank = pyreal_plugin_api::Value::map().with("kind", "follow");
        assert_eq!(written(&blank), "uTank2 NAV 1.2\r\n3\r\n0\r\n");
    }

    #[test]
    fn spaces_crlf_a_byte_order_mark_and_comma_decimals_read() {
        // NavFormatTests.CrlfAndSave and PinnedOddities.
        let text = "\u{feff}uTank2 NAV 1.2\r\n 1 \r\n2\r\n0\r\n 10.5\r\n-20.25 \r\n0\r\n0\r\n\
                    4\r\n10.5\r\n-20.25\r\n0\r\n0\r\n  /ra nav load next\r\n";
        let r = parse(text).expect("reads");
        let p = points(&r);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].get("position").get("ew").as_f64(), Some(10.5));
        assert_eq!(p[0].get("position").get("ns").as_f64(), Some(-20.25));
        assert_eq!(p[1].get("text").as_str(), Some("  /ra nav load next"));
        assert!(written(&r).ends_with("\r\n  /ra nav load next\r\n"));
        let comma = parse("uTank2 NAV 1.2\n1\n1\n0\n33,6\n42,5\n0\n0\n").expect("reads");
        assert_eq!(
            points(&comma)[0].get("position").get("ew").as_f64(),
            Some(33.6)
        );
        assert!(comma.get("warning").is_nil());
        let lower = parse("utank2 nav 1.2\n1\n1\n0\n1\n2\n0\n0\n").expect("reads");
        assert_eq!(points(&lower).len(), 1);
    }

    #[test]
    fn a_short_or_negative_count_and_an_unknown_route_kind_read_without_a_warning() {
        // NavFormatTests.PinnedOddities.
        let short = parse("uTank2 NAV 1.2\n1\n5\n0\n1\n2\n0\n0\n0\n3\n4\n0\n0\n").expect("reads");
        assert_eq!(points(&short).len(), 2);
        assert!(short.get("warning").is_nil());
        let negative = parse("uTank2 NAV 1.2\n1\n-1\n0\n1\n2\n0\n0\n").expect("reads");
        assert_eq!(points(&negative).len(), 0);
        assert!(negative.get("warning").is_nil());
        let five = parse("uTank2 NAV 1.2\n5\n1\n0\n1\n2\n0\n0\n").expect("reads");
        assert_eq!(five.get("kind").as_str(), Some("5"));
        assert!(five.get("warning").is_nil());
        assert!(written(&five).starts_with("uTank2 NAV 1.2\r\n5\r\n1\r\n"));
        let zero = parse("uTank2 NAV 1.2\n1\n0\n").expect("reads");
        assert_eq!(points(&zero).len(), 0);
        assert!(zero.get("warning").is_nil());
    }

    #[test]
    fn a_height_above_five_map_units_is_read_as_metres() {
        // NavRouteParserTests.MetresZRepair and NavFormatTests.ZRepairBoundary.
        let r = parse(&lines(&[
            "uTank2 NAV 1.2",
            "4",
            "5",
            "0",
            "1",
            "2",
            "5",
            "0",
            "0",
            "1",
            "2",
            "5.01",
            "0",
            "0",
            "1",
            "2",
            "-120",
            "0",
            "0",
            "1",
            "2",
            "120",
            "0",
            "6",
            "1",
            "2",
            "0",
            "0",
            "Portal",
            "14",
            "True",
            "1",
            "2",
            "300",
        ]))
        .expect("reads");
        let nz = |i: usize| {
            points(&r)[i]
                .get("position")
                .get("nz")
                .as_f64()
                .unwrap_or(f64::NAN)
        };
        assert!((nz(0) - 5.0).abs() < 1e-12);
        assert!((nz(1) - 5.01 / 240.0).abs() < 1e-12);
        assert!((nz(2) + 0.5).abs() < 1e-12);
        assert!((nz(3) - 0.5).abs() < 1e-12);
        assert_eq!(points(&r)[4].get("exit").get("nz").as_f64(), Some(300.0));
    }

    #[test]
    fn flags_read_as_rynthai_reads_them() {
        // NavFormatTests.Flags: a tie flag of 1 is tied; a jump's shift of 1 is not.
        let tie = |f: &str| {
            let r = parse(&format!(
                "uTank2 NAV 1.2\n4\n1\n6\n1\n2\n0\n0\nP\n14\n{f}\n1\n2\n0\n"
            ))
            .expect("reads");
            points(&r)[0].get("tie").as_bool() == Some(true)
        };
        let shift = |f: &str| {
            let r = parse(&format!(
                "uTank2 NAV 1.2\n4\n1\n9\n1\n2\n0\n0\n90\n{f}\n500\n"
            ))
            .expect("reads");
            points(&r)[0].get("shift").as_bool() == Some(true)
        };
        assert!(tie("True") && tie("true") && tie("1") && tie(" 1 "));
        assert!(!tie("False") && !tie("0") && !tie("yes"));
        assert!(shift("True") && shift(" TRUE "));
        assert!(!shift("False") && !shift("1"));
    }

    #[test]
    fn a_broken_waypoint_keeps_the_points_before_it_and_says_which() {
        // NavFormatTests.Truncated, BadNumber and MalformedHeader.
        let truncated =
            parse("uTank2 NAV 1.2\n1\n3\n0\n10.5\n-20.25\n0\n0\n2\n10.6\n").expect("reads");
        assert_eq!(points(&truncated).len(), 1);
        assert!(truncated
            .get("warning")
            .as_str()
            .unwrap_or("")
            .contains("Waypoint 2"));
        let cut = parse("uTank2 NAV 1.2\n4\n2\n0\n1\n2\n0\n0\n6\n1\n2\n0\n0\nPortal\n14\nTrue\n")
            .expect("reads");
        assert_eq!(points(&cut).len(), 1);
        let bad = parse("uTank2 NAV 1.2\n1\n3\n0\n1\n2\n0\n0\n0\n1\nnorth\n0\n0\n0\n5\n6\n0\n0\n")
            .expect("reads");
        assert_eq!(points(&bad).len(), 1);
        assert!(bad
            .get("warning")
            .as_str()
            .unwrap_or("")
            .contains("Waypoint 2"));
        let recall =
            parse("uTank2 NAV 1.2\n4\n1\n2\n1\n2\n0\n0\nLifestone Recall\n").expect("reads");
        assert_eq!(points(&recall).len(), 0);
        assert!(!recall.get("warning").is_nil());
        assert!(parse("uTank2 NAV 1.2\ncircular\n1\n").is_err());
        assert!(parse("uTank2 NAV 1.2\n1\nmany\n").is_err());
    }

    #[test]
    fn numbers_are_written_as_dotnet_writes_a_double() {
        use crate::automation::files::nav::dotnet_number as n;
        assert_eq!(n(33.6012), "33.6012");
        assert_eq!(n(-0.5), "-0.5");
        assert_eq!(n(0.0001), "0.0001");
        assert_eq!(n(0.00001), "1E-05");
        assert_eq!(n(0.000_012_5), "1.25E-05");
        assert_eq!(n(1e14), "100000000000000");
        assert_eq!(n(1.5e15), "1.5E+15");
        assert_eq!(n(420.0), "420");
        assert_eq!(n(0.0), "0");
    }
}
