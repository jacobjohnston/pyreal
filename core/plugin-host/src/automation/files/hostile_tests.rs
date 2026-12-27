//! Damaged and hostile files: every reader of a player's file against seeded changes to good
//! ones. Nothing panics, hangs or allocates by a number in the file, and what reads is written
//! back steadily.

use std::path::Path;
use std::time::{Duration, Instant};

use pyreal_plugin_api::Value;

use super::bundle::WorldNames;
use super::{import, layout, nav, usd, utl};
use crate::automation::loot_edit;
use crate::automation::meta_edit::{af_read, af_write, met_read, LoadedMeta};

/// A tiny splitmix64: the same changes on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n.max(1) as u64).unwrap_or(0)
    }
}

/// What a line is swapped for.
const LINES: [&str; 24] = [
    "",
    " ",
    "0",
    "-1",
    "2147483647",
    "-2147483648",
    "4294967296",
    "9223372036854775807",
    "-9223372036854775808",
    "99999999999999999999999",
    "NaN",
    "inf",
    "-inf",
    "1e308",
    "1e-400",
    "0;1;2;-1;999",
    ";;;;",
    "{{{{",
    "}}}}",
    "~~ abcd\u{e9}f",
    "\t\t\t\tNot Not Not Any",
    "\u{feff}UTL",
    "\u{e9}\u{4e16}\u{1f409}",
    "[[a]]",
];

/// `bytes` with one to three changes.
fn changed(rng: &mut Rng, bytes: &[u8]) -> Vec<u8> {
    let mut b = bytes.to_vec();
    for _ in 0..=rng.below(3) {
        b = change(rng, b);
    }
    b
}

fn change(rng: &mut Rng, mut b: Vec<u8>) -> Vec<u8> {
    let kind = rng.below(12);
    if kind < 3 && !b.is_empty() {
        for _ in 0..=rng.below(4) {
            let i = rng.below(b.len());
            b[i] = match kind {
                0 => b[i] ^ (1 << rng.below(8)),
                1 => [0, 0xE9, 0xFF, b'{', b'}', b'-', b'\t', b'\r'][rng.below(8)],
                _ => b'0' + u8::try_from(rng.below(10)).unwrap_or(0),
            };
        }
        return b;
    }
    if kind == 3 {
        b.truncate(rng.below(b.len() + 1));
        return b;
    }
    if kind == 4 {
        let mut with = vec![0xEF, 0xBB, 0xBF];
        with.extend(b);
        return with;
    }
    let mut lines: Vec<Vec<u8>> = b.split(|c| *c == b'\n').map(<[u8]>::to_vec).collect();
    let (i, j) = (rng.below(lines.len()), rng.below(lines.len()));
    match kind {
        5 => {
            lines.remove(i);
        }
        6 => lines.insert(i, lines[j].clone()),
        7 => lines.swap(i, j),
        8 => {
            if lines[i].last() == Some(&b'\r') {
                lines[i].pop();
            } else {
                lines[i].push(b'\r');
            }
        }
        9 => lines.truncate(i),
        _ => {
            let mut l = LINES[rng.below(LINES.len())].as_bytes().to_vec();
            if lines[i].last() == Some(&b'\r') {
                l.push(b'\r');
            }
            lines[i] = l;
        }
    }
    lines.join(&b'\n')
}

/// The good files under `dir` (from the crate) of `ext`, name first.
fn good(dir: &str, ext: &str) -> Vec<(String, Vec<u8>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    let mut out: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
        .expect("folder")
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == ext))
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).expect("file"),
            )
        })
        .collect();
    out.sort();
    assert!(!out.is_empty(), "{}", dir.display());
    out
}

/// Runs `check` on each good file, on it cut at up to 24 places, and on `rounds` changes of it.
fn each(files: &[(String, Vec<u8>)], rounds: usize, mut check: impl FnMut(&str, &[u8])) {
    let mut rng = Rng(0xD6E8_FEB8_6659_FD93);
    let mut one = |what: &str, b: &[u8]| {
        let t = Instant::now();
        check(what, b);
        let took = t.elapsed();
        assert!(took < Duration::from_secs(5), "{what} took {took:?}");
    };
    for (name, bytes) in files {
        one(name, bytes);
        one("an empty file", b"");
        let ends: Vec<usize> = (0..bytes.len()).filter(|i| bytes[*i] == b'\n').collect();
        for i in 0..ends.len().min(24) {
            let at = ends[i * ends.len() / ends.len().min(24)];
            one(&format!("{name} cut at {at}"), &bytes[..at]);
        }
        for r in 0..rounds {
            one(&format!("{name} change {r}"), &changed(&mut rng, bytes));
        }
    }
}

fn text(b: &[u8]) -> String {
    loot_edit::decode(b).0
}

/// Every number in `v` is one.
fn finite(v: &Value) -> bool {
    match v {
        Value::Num(f) => f.is_finite(),
        Value::List(l) => l.iter().all(finite),
        Value::Map(m) => m.iter().all(|(_, v)| finite(v)),
        _ => true,
    }
}

struct Nobody;

impl WorldNames for Nobody {
    fn creature(&self, _: &str) -> Option<bool> {
        None
    }
    fn family(&self, _: &str) -> Option<bool> {
        None
    }
    fn family_of_spell(&self, _: i64) -> Option<String> {
        None
    }
    fn spell_of_family(&self, _: &str) -> Option<i64> {
        None
    }
    fn item_name(&self, _: i64) -> Option<String> {
        None
    }
    fn item_id(&self, _: &str) -> Option<i64> {
        None
    }
}

#[test]
fn a_damaged_route_reads_or_is_refused_and_writes_back_steadily() {
    each(&good("tests/fixtures/routes", "nav"), 60, |what, b| {
        let Ok(route) = crate::navfile::parse(&text(b)) else {
            return;
        };
        assert!(finite(&route), "{what}");
        let _ = crate::automation::hunt::route_of(&route, what);
        // A height past 1.2 km in map units, which only damage makes, is read as metres again.
        let high = |p: &Value| {
            p.get("position")
                .get("nz")
                .as_f64()
                .is_some_and(|z| z.abs() > 5.0)
        };
        if route
            .get("points")
            .as_list()
            .is_some_and(|l| l.iter().any(high))
        {
            return;
        }
        if let Ok(once) = nav::write(&route) {
            let back = crate::navfile::parse(&once).expect(what);
            assert_eq!(nav::write(&back).as_deref(), Ok(once.as_str()), "{what}");
        }
    });
}

#[test]
fn a_damaged_loot_profile_reads_or_is_refused_and_writes_back_steadily() {
    let mut files = good("tests/fixtures/loot", "utl");
    files.extend(good("../../docs/examples/loot", "utl"));
    files.retain(|(_, b)| b.len() < 40_000);
    each(&files, 60, |what, b| {
        let t = text(b);
        // The matcher compiles every pattern, so it takes the small files.
        if b.len() < 3_000 {
            let _ = crate::loot::Profile::read(&t);
        }
        if let Ok(u) = utl::read(&t) {
            let once = utl::write(&u);
            let back = utl::read(&once).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!(utl::write(&back), once, "{what}");
        }
    });
}

/// RynthAi's own slips in odd text (a double space, a `~~` in an expression) settle at the first
/// write; after it nothing changes.
fn meta_steady(what: &str, m: &LoadedMeta) {
    let again = |text: &str| {
        let m = af_read::read(text);
        af_write::write(&m.rules, &m.navs)
    };
    let once = again(&af_write::write(&m.rules, &m.navs));
    // Text with a brace left open or a `~~` reads back as other text, as in RynthAi.
    let slips = |l: &str| {
        let l = l.strip_suffix(" ~~ {").unwrap_or(l).trim();
        !l.starts_with("~~")
            && (l.contains("~~")
                || l.contains("  ")
                || l.matches('{').count() != l.matches('}').count())
    };
    if once.lines().any(slips) || m.rules.iter().any(|r| r.state.contains(['{', '}'])) {
        return;
    }
    let twice = again(&once);
    let at = once.lines().zip(twice.lines()).find(|(a, b)| a != b);
    assert!(once == twice, "{what}: {at:?}");
}

#[test]
fn a_damaged_af_reads_or_is_refused_and_writes_back_steadily() {
    let mut files = good("tests/fixtures/metas", "af");
    files.extend(good("tests/fixtures/files", "af"));
    each(&files, 80, |what, b| {
        let t = text(b);
        let _ = crate::automation::metas::parse(&t);
        meta_steady(what, &af_read::read(&t));
    });
}

#[test]
fn a_damaged_met_reads_or_is_refused_and_writes_back_steadily() {
    let mut files = good("tests/fixtures/metas", "met");
    files.extend(good("tests/fixtures/files", "met"));
    each(&files, 80, |what, b| {
        let _ = crate::automation::metas::parse(&text(b));
        meta_steady(what, &met_read::read(b));
    });
}

#[test]
fn a_damaged_settings_file_of_another_program_reads_or_is_refused() {
    let mut files = good("tests/fixtures/files", "usd");
    files.extend(good("tests/fixtures/files", "json"));
    each(&files, 60, |what, b| {
        let t = text(b);
        let _ = crate::usdfile::parse(&t);
        if let Ok(u) = usd::read(&t) {
            let once = usd::write(&u);
            let back = usd::read(&once).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!(usd::write(&back), once, "{what}");
        }
        for ext in ["usd", "json", "toml", "utl", "nav", "met", "af"] {
            let _ = import::read(&format!("x.{ext}"), b, &Nobody);
        }
    });
}

#[test]
fn a_damaged_settings_file_reads_or_is_refused() {
    let doc = b"format = 1\n[auto_combat]\nrange = 30.0\n[[auto_combat.monster]]\nname = \"Drudge\"\npriority = 2\n[auto_loot]\nprofile = \"a.utl\"\n[kept.automation]\non = [\"vitals\"]\n";
    each(&[("doc".to_owned(), doc.to_vec())], 600, |what, b| {
        let t = text(b);
        if let Ok(d) = layout::read_doc(&t) {
            let once = layout::write_doc(&d);
            let back = layout::read_doc(&once).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!(layout::write_doc(&back), once, "{what}");
        }
        let _ = super::seed::read(&t);
        let _ = crate::automation::per_day_file::read(&t, 0);
        let _ = crate::automation::combat::combat_settings(&t);
        let _ = crate::automation::buff_settings(&t);
        let _ = crate::automation::heal_settings(&t);
        let _ = crate::automation::follow_settings(&t);
    });
}

// ---- Large files ----

/// Runs `f`, which a file of hostile size must not hold up for long.
fn soon<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = f();
    let took = t.elapsed();
    assert!(took < Duration::from_secs(5), "{what} took {took:?}");
    out
}

#[test]
fn a_meta_of_views_that_are_never_closed_reads_soon() {
    let text = format!(
        "STATE: {{A}}\n{}",
        "\tIF:\tAlways\n\t\tDO:\tCreateView {v} {<view\n".repeat(20_000)
    );
    let _ = soon("the views", || crate::automation::metas::parse(&text));
}

#[test]
fn a_rule_with_nothing_after_its_if_or_do_is_refused() {
    for (rule, why) in [
        (
            "\tIF:\n\t\tDO:\tNone\n",
            "line 2: missing condition after IF:",
        ),
        (
            "\tIF:\t~~ later\n\t\tDO:\tNone\n",
            "line 2: missing condition after IF:",
        ),
        (
            "\tIF:\tAlways\n\t\tDO:\n",
            "line 3: missing action after DO:",
        ),
    ] {
        let text = format!("STATE: {{A}} ~~ {{\n{rule}~~ }}\n");
        let read = crate::automation::metas::parse(&text);
        assert!(read.is_err_and(|e| e.contains(why)), "{rule:?}");
    }
}

#[test]
fn a_met_table_of_no_columns_and_two_billion_rows_reads_soon() {
    let met = "1\nCondAct\n5\nCType\nAType\nCData\nAData\nState\nn\nn\nn\nn\nn\n1\ni\n1\ni\n0\nTABLE\n0\n2147483647\ni\n0\ns\nHunt\n";
    let meta = soon("the table", || met_read::read(met.as_bytes()));
    assert_eq!(meta.rules[0].state, "Hunt");
}

#[test]
fn a_long_list_of_hazard_pictures_reads_soon() {
    let s = std::env::temp_dir().join(format!("pyreal-hostile-{}.txt", std::process::id()));
    let ids: String = (0..60_000).map(|i| format!("0x{i:08X}\n")).collect();
    std::fs::write(&s, format!("{ids}{ids}")).expect("written");
    let read = soon("the list", || super::hazards::read_hazard_textures(&s));
    let _ = std::fs::remove_file(&s);
    assert_eq!(read.len(), 60_000, "each once, in order");
    assert!(read.is_sorted());
}

// ---- Loot profiles ----

/// A Keep Up To rule of 2 named `name`, on an item's class.
fn keep_two(name: &str) -> String {
    format!("{name}\n\n0;10;7\n2\n3\n1\n")
}

#[test]
fn rules_past_a_profile_s_count_are_read_as_rynthai_reads_them() {
    for text in [
        format!("UTL\n1\n1\n{}{}", keep_two("Maps"), keep_two("Rares")),
        "1\nMaps\n0;1;7\n1\nRares\n0;1;7\n2\n".to_owned(),
    ] {
        let u = utl::read(&text).expect("reads");
        assert_eq!(u.rules.len(), 2, "{text}");
        assert_eq!(u.rules[1].name, "Rares");
        let p = crate::loot::Profile::read(&text).expect("reads");
        assert_eq!(p.rules.len(), 2, "{text}");
    }
    // What only looks like a rule is no reason to refuse the profile.
    let text = format!("UTL\n1\n1\n{}Notes\n5\n1;1;7\nx\n", keep_two("Maps"));
    assert_eq!(utl::read(&text).expect("reads").rules.len(), 1);
    let p = crate::loot::Profile::read(&text).expect("reads");
    assert_eq!(p.rules.len(), 1);
}

#[test]
fn the_blocks_rynthai_writes_are_read_and_kept() {
    // RynthAi gives salvage combining no length, and ends it with a 0.
    for length in ["0", "1", "372"] {
        let text = format!(
            "UTL\n1\n1\n{}SalvageCombine\n{length}\n1\n1-6,7-10\n1\n67\n1-10\n0\nRynthKeepPerDay\n16\n1\n1\n0\nMaps\n48\n",
            keep_two("Maps")
        );
        let u = utl::read(&text).expect("reads");
        assert_eq!(u.blocks.len(), 2, "{length}: {:?}", u.blocks);
        assert_eq!(utl::per_day_hours(&u), [Some(48)], "{length}");
        let p = crate::loot::Profile::read(&text).expect("reads");
        assert_eq!(p.rules[0].per_day, Some(48), "{length}");
        let salvage = p.salvage_combine.expect("salvage combining");
        assert_eq!(salvage.materials.len(), 1);
        // Written back, both are there for Pyreal and in the lengths VTank reads.
        let back = utl::write(&u);
        assert_eq!(utl::read(&back).expect("reads"), u);
        let again = crate::loot::Profile::read(&back).expect("reads");
        assert_eq!(again.salvage_combine.as_ref(), Some(&salvage));
        assert_eq!(again.rules[0].per_day, Some(48));
    }
}

#[test]
fn a_length_counted_in_characters_or_in_bytes_ends_where_it_was_meant_to() {
    // Requirement 7777 is no one's: its body is two lines, by its length alone.
    let long = "\u{e9}".repeat(10);
    for length in [15, 25] {
        let text = format!(
            "UTL\n1\n1\nGems\n\n0;1;7777;1003\n{length}\n{long}\nx\n5\n100\nNote\n4\n1\n0\n"
        );
        let u = utl::read(&text).expect("reads");
        assert_eq!(u.rules[0].reqs[0], [long.as_str(), "x"], "{length}");
        assert_eq!(u.rules[0].reqs[1], ["100"], "{length}");
        let p = crate::loot::Profile::read(&text).expect("reads");
        assert_eq!(p.rules.len(), 1);
        // Written as VTank counts: characters.
        assert!(utl::write(&u).contains(&format!("\r\n15\r\n{long}\r\nx\r\n")));
    }
    // A length that fits no line's end: the body goes on to the next rule or block.
    let text =
        "UTL\n1\n2\nA\n\n0;1;7777\n999\nred\nblue\nB\n\n0;1;7777\n0\ngreen\nSalvageCombine\n5\n1\n1-10\n0\n";
    let u = utl::read(text).expect("reads");
    assert_eq!(u.rules[0].reqs, [["red", "blue"]]);
    assert_eq!(u.rules[1].reqs, [["green"]]);
    assert_eq!(u.blocks.len(), 1);
    let p = crate::loot::Profile::read(text).expect("reads");
    assert_eq!(p.rules.len(), 2);
    assert!(p.salvage_combine.is_some());
}

// ---- Routes ----

#[test]
fn a_number_that_is_none_ends_a_route_where_it_stands() {
    let point = |x: &str| format!("0\n33\n42\n{x}\n0\n");
    for bad in ["NaN", "inf", "-inf", "1e999"] {
        let text = format!("uTank2 NAV 1.2\n2\n2\n{}{}", point("0"), point(bad));
        let r = crate::navfile::parse(&text).expect("reads");
        assert_eq!(
            r.get("points").as_list().map(<[Value]>::len),
            Some(1),
            "{bad}"
        );
        assert!(r.get("warning").as_str().is_some(), "{bad}");
    }
}

#[test]
fn a_route_in_latin_1_is_walked_and_keeps_its_letters_when_it_is_edited() {
    let dir = std::env::temp_dir().join(format!("pyreal-hostile-latin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("folder");
    let route = b"uTank2 NAV 1.2\r\n4\r\n2\r\n0\r\n33\r\n42\r\n0\r\n0\r\n4\r\n33\r\n42\r\n0\r\n0\r\n/say caf\xE9\r\n";
    std::fs::write(dir.join("Old.nav"), route).expect("route");
    let walked = crate::automation::hunt::load_route(&dir, "Old.nav").expect("walked");
    assert_eq!(walked.points.len(), 2);
    let mut edit = crate::automation::route_edit::RouteEdit::default();
    edit.open_file(&dir, "Old.nav").expect("opens");
    edit.write_back(&dir).expect("written");
    let back = text(&std::fs::read(dir.join("Old.nav")).expect("route"));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(back.contains("/say caf\u{e9}"), "{back}");
}

#[test]
fn a_route_read_in_part_keeps_the_whole_beside_it_when_it_is_edited() {
    let dir = std::env::temp_dir().join(format!("pyreal-hostile-part-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("folder");
    let whole = "uTank2 NAV 1.2\n2\n3\n0\n33\n42\n0\n0\n77\n33\n42\n0\n0\n0\n34\n43\n0\n0\n";
    std::fs::write(dir.join("Long.nav"), whole).expect("route");
    let mut edit = crate::automation::route_edit::RouteEdit::default();
    edit.open_file(&dir, "Long.nav").expect("opens");
    edit.write_back(&dir).expect("written");
    edit.write_back(&dir).expect("written");
    let kept = std::fs::read_to_string(dir.join("Long.nav.bak")).unwrap_or_default();
    let now = std::fs::read_to_string(dir.join("Long.nav")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(kept, whole);
    assert!(now.contains("33"), "{now}");
}
