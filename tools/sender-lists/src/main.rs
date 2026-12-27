//! Writes `core/navigation/data/senders-<era>.tsv`: the people and things that send a character
//! somewhere when talked to or used, as edges of the navigation store's text.
//!
//! ```text
//! sender-lists <folder of world packs> <out folder>
//! ```
//!
//! The packs are the released Empyrean worlds named in [`WORLDS`], as `empyrean-import fetch`
//! caches them. A creature sends by its Use emotes: a spell with a fixed place, or a teleport to
//! one. Every way those can go is followed, through the tests they make. One is listed when it
//! stands in the world by itself, sends to one place, and does nothing more on any way than speak
//! and move about. The rest are counted by why they are left out: they pick at random, send to
//! several places, take or hold out for an item, ask a question, change quests or give things,
//! or send only while an event runs or for a fellowship.
//!
//! What a listed one asks is what the way that sends asks for: levels, a quest flag (`quest`) or
//! another test (`test`). A flag that must not be held is not written: the refusal says so.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use empyrean_content::models::world::{
    LandblockInstance, Spell, Weenie, WeeniePropertiesEmote, WeeniePropertiesEmoteAction,
};
use empyrean_content::pack::{Pack, TableId};

/// Each era's list and the released world it is written from. The launch worlds have nobody of the
/// kind.
const WORLDS: [(&str, &str, &str); 3] = [
    (
        "launch",
        "empyrean-world-cbaae6dd6fb882619c1764f133214f07.pack",
        "Launch: empyrean-world v0.1.2 (base).",
    ),
    (
        "infiltration",
        "empyrean-world-6a289cbfce4fc3cde1def4f6442a3fec.pack",
        "February 2005: empyrean-world v0.1.2 (2005-02-infiltration).",
    ),
    (
        "eor",
        "empyrean-world-f10e96940875087773a0ad68ff74bfa7.pack",
        "The end of retail: empyrean-world v0.1.2 (2014-05-may-patch), the same as ACE World Database v0.9.296.",
    ),
];

const NAME: u16 = 1;
const ITEM_TYPE: u16 = 1;
const CREATURE: i32 = 0x10;
/// `PropertyInt::Level`.
const LEVEL: i32 = 25;
/// The emote category of being used.
const USE: u32 = 7;
/// A level test's top that is no top.
const NO_TOP: i32 = 999;
/// Two places this near are one, metres.
const SAME_PLACE: f32 = 5.0;
/// How deep tests run other sets.
const DEPTH: usize = 16;

/// The emotes this reads, by ACE's `EmoteType`.
mod act {
    /// Speech, motion, sound and turning about: nothing kept once it is over.
    pub fn is_show(t: u32) -> bool {
        matches!(t, 1 | 4..=13 | 16..=18 | 52 | 57 | 64 | 65 | 87 | 88)
    }
    pub const CAST: [u32; 2] = [14, 19];
    pub const TELEPORT: u32 = 99;
    pub const GOTO: u32 = 67;
    pub const INQ_QUEST: u32 = 21;
    pub const INQ_INT: u32 = 36;
}

/// The categories a test runs when it passes and when it fails.
fn branches(t: u32) -> Option<(u32, u32)> {
    Some(match t {
        21 | 30 | 58 | 80 | 82 | 102..=105 => (12, 13),
        35..=46 | 71 | 75 | 76 | 89 | 114 | 121 => (22, 23),
        51 => (27, 28),
        59 => (33, 34),
        _ => return None,
    })
}

/// A place: a cell and the metres into its landblock.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spot {
    cell: u32,
    at: [f32; 3],
}

impl Spot {
    /// `None` for no cell. An outdoor place gets the land cell it is on.
    fn new(cell: u32, x: f32, y: f32, z: f32) -> Option<Self> {
        if cell == 0 {
            return None;
        }
        let cell = if cell & 0xFFFF < 0x0100 {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let of = |v: f32| (v / 24.0).floor().clamp(0.0, 7.0) as u32; // LINT-OK: clamped.
            (cell & 0xFFFF_0000) | (of(x) * 8 + of(y) + 1)
        } else {
            cell
        };
        Some(Self {
            cell,
            at: [x, y, z],
        })
    }

    fn is_near(&self, o: &Self) -> bool {
        self.cell >> 16 == o.cell >> 16
            && self
                .at
                .iter()
                .zip(o.at)
                .all(|(a, b)| (a - b).abs() < SAME_PLACE)
    }

    fn text(&self) -> String {
        let [x, y, z] = self.at;
        format!("0x{:08X} {x:.3} {y:.3} {z:.3}", self.cell)
    }
}

/// What a test on the way asked, and whether it passed.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    what: What,
    name: String,
    passed: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum What {
    Quest,
    Level(i32, i32),
    Test,
}

/// One way talking can go.
#[derive(Debug, Clone, Default)]
struct Way {
    asked: Vec<Asked>,
    to: Option<Spot>,
    seconds: f32,
}

struct Talk<'a> {
    weenie: &'a Weenie,
    sends: &'a BTreeMap<u32, Spot>,
}

impl Talk<'_> {
    fn sets(&self, category: u32, name: Option<&str>) -> Vec<&WeeniePropertiesEmote> {
        self.weenie
            .weenie_properties_emote
            .iter()
            .filter(|s| s.category == category)
            .filter(|s| {
                name.is_none_or(|n| s.quest.as_deref().unwrap_or("").eq_ignore_ascii_case(n))
            })
            .collect()
    }

    /// Where an action sends.
    fn sent(&self, a: &WeeniePropertiesEmoteAction) -> Option<Spot> {
        if act::CAST.contains(&a.r#type) {
            let spell = a.spell_id.and_then(|s| u32::try_from(s).ok())?;
            return self.sends.get(&spell).copied();
        }
        if a.r#type != act::TELEPORT {
            return None;
        }
        Spot::new(
            a.obj_cell_id?,
            a.origin_x.unwrap_or(0.0),
            a.origin_y.unwrap_or(0.0),
            a.origin_z.unwrap_or(0.0),
        )
    }

    /// The ways on from `way` through one of `sets`, or why the whole is left out.
    fn run(
        &self,
        sets: &[&WeeniePropertiesEmote],
        way: Way,
        depth: usize,
    ) -> Result<Vec<Way>, &'static str> {
        let set = match sets {
            [] => return Ok(vec![way]),
            [one] => one,
            _ => return Err("picks at random"),
        };
        if depth == 0 {
            return Err("runs in a circle");
        }
        let mut ways = vec![way];
        for a in &set.weenie_properties_emote_action {
            let mut next = Vec::new();
            for mut w in ways {
                #[allow(clippy::cast_possible_truncation)]
                {
                    w.seconds += a.delay as f32;
                }
                if w.to.is_some() {
                    // Past the send, only what it does is of interest.
                    if !act::is_show(a.r#type) {
                        return Err(why_not(a.r#type));
                    }
                    next.push(w);
                } else if let Some(to) = self.sent(a) {
                    w.to = Some(to);
                    next.push(w);
                } else if a.r#type == act::GOTO {
                    let name = a.message.as_deref().unwrap_or("");
                    next.extend(self.run(&self.sets(32, Some(name)), w, depth - 1)?);
                } else if let Some((yes, no)) = branches(a.r#type) {
                    next.extend(self.test(a, (yes, no), &w, depth)?);
                } else if act::is_show(a.r#type) || act::CAST.contains(&a.r#type) {
                    next.push(w);
                } else {
                    return Err(why_not(a.r#type));
                }
            }
            ways = next;
        }
        Ok(ways)
    }

    /// The ways on from `way` through the test `a`: passed and failed.
    fn test(
        &self,
        a: &WeeniePropertiesEmoteAction,
        (yes, no): (u32, u32),
        way: &Way,
        depth: usize,
    ) -> Result<Vec<Way>, &'static str> {
        let name = a.message.as_deref().unwrap_or("");
        let what = match a.r#type {
            act::INQ_QUEST | 30 | 102 | 103 => What::Quest,
            act::INQ_INT if a.stat == Some(LEVEL) => {
                What::Level(a.min.unwrap_or(0), a.max.unwrap_or(NO_TOP))
            }
            35..=46 | 114 => What::Test,
            t => return Err(why_not(t)),
        };
        // The part past `@` tells one test's sets from another's of the same flag.
        let flag = name.split('@').next().unwrap_or(name).to_owned();
        let known = way
            .asked
            .iter()
            .find(|k| k.what == what && k.name == flag && a.r#type == act::INQ_QUEST)
            .map(|k| k.passed);
        let mut out = Vec::new();
        for (passed, category) in [(true, yes), (false, no)] {
            if known.is_some_and(|k| k != passed) {
                continue;
            }
            let mut w = way.clone();
            // `InqQuestBitsOff` passes when the flag's bits are not set.
            w.asked.push(Asked {
                what: what.clone(),
                name: flag.clone(),
                passed: passed != (a.r#type == 103),
            });
            out.extend(self.run(&self.sets(category, Some(name)), w, depth - 1)?);
        }
        Ok(out)
    }
}

/// Why one that does this is left out.
fn why_not(t: u32) -> &'static str {
    match t {
        74 | 76 | 112 => "takes or asks for an item or luminance",
        75 => "asks a question",
        51 | 23 | 24 => "goes by an event",
        58..=61 => "is for a fellowship",
        20 | 22 | 31..=33 | 70 | 79..=86 | 106..=109 => "changes a quest",
        48 => "leaves vitae",
        _ => "gives or does something more",
    }
}

fn name(w: &Weenie) -> &str {
    w.weenie_properties_string
        .iter()
        .find(|s| s.r#type == NAME)
        .map_or("", |s| s.value.trim())
}

/// What the way that asks least asks, as the store's columns: lowest and highest level, and the
/// requirements.
fn asks(ways: &[Way]) -> (String, String, String) {
    let wants = |w: &Way| w.asked.iter().filter(|a| a.passed).count();
    let hard = |w: &Way| {
        w.asked
            .iter()
            .filter(|a| a.passed && !matches!(a.what, What::Level(..)))
            .count()
    };
    let Some(way) = ways
        .iter()
        .filter(|w| w.to.is_some())
        .min_by_key(|w| (hard(w), wants(w)))
    else {
        return ("-".into(), "-".into(), "-".into());
    };
    let (mut low, mut high) = (None, None);
    let mut terms: Vec<String> = Vec::new();
    for a in way.asked.iter().filter(|a| a.passed) {
        let escaped = a.name.replace('\\', "\\\\").replace(';', "\\;");
        let term = match a.what {
            What::Level(l, h) => {
                low = low.max((l > 1).then_some(l));
                high = (h < NO_TOP).then_some(h).or(high);
                continue;
            }
            What::Quest => format!("quest {escaped}"),
            What::Test => format!("test {escaped}"),
        };
        if !terms.contains(&term) {
            terms.push(term);
        }
    }
    let level = |v: Option<i32>| v.map_or_else(|| "-".to_owned(), |v| v.to_string());
    let terms = if terms.is_empty() {
        "-".to_owned()
    } else {
        terms.join(";")
    };
    (level(low), level(high), terms)
}

fn write(pack: &Path, source: &str, era: &str, out: &Path) -> Result<(), String> {
    let p = Pack::open(pack).map_err(|e| format!("{}: {e}", pack.display()))?;
    let err = |e: empyrean_content::error::PackError| e.to_string();
    let sends: BTreeMap<u32, Spot> = p
        .all::<Spell>(TableId::SPELL)
        .map_err(err)?
        .into_iter()
        .filter_map(|(_, s)| {
            let spot = Spot::new(
                s.position_obj_cell_id?,
                s.position_origin_x.unwrap_or(0.0),
                s.position_origin_y.unwrap_or(0.0),
                s.position_origin_z.unwrap_or(0.0),
            )?;
            Some((s.id, spot))
        })
        .collect();
    let mut stands: BTreeMap<u32, Vec<Spot>> = BTreeMap::new();
    for (_, block) in p
        .all::<Vec<LandblockInstance>>(TableId::LANDBLOCK_INSTANCE)
        .map_err(err)?
    {
        for i in block {
            let at = Spot::new(i.obj_cell_id, i.origin_x, i.origin_y, i.origin_z);
            stands.entry(i.weenie_class_id).or_default().extend(at);
        }
    }
    let mut lines: Vec<(u32, u32, String)> = Vec::new();
    let mut left: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let (mut kinds, mut longest) = (0, 0.0_f32);
    for (_, w) in p.all::<Weenie>(TableId::WEENIE).map_err(err)? {
        let creature = w
            .weenie_properties_int
            .iter()
            .any(|i| i.r#type == ITEM_TYPE && i.value == CREATURE);
        let talk = Talk {
            weenie: &w,
            sends: &sends,
        };
        let sends_at_all = w
            .weenie_properties_emote
            .iter()
            .filter(|s| [7, 12, 13, 22, 23, 27, 28, 32, 33, 34].contains(&s.category))
            .flat_map(|s| &s.weenie_properties_emote_action)
            .any(|a| talk.sent(a).is_some());
        let used = talk.sets(USE, None);
        if !creature || !sends_at_all || used.is_empty() {
            continue;
        }
        let mut leave = |why| {
            let named = format!("{} {}", w.class_id, name(&w));
            left.entry(why).or_default().push(named);
        };
        let ways = match talk.run(&used, Way::default(), DEPTH) {
            Ok(ways) => ways,
            Err(why) => {
                leave(why);
                continue;
            }
        };
        let to: Vec<Spot> = ways.iter().filter_map(|w| w.to).collect();
        let Some(first) = to.first() else {
            continue;
        };
        if to.iter().any(|t| !t.is_near(first)) {
            leave("sends to several places");
            continue;
        }
        let Some(places) = stands.get(&w.class_id) else {
            leave("is not placed in the world");
            continue;
        };
        kinds += 1;
        let (low, high, terms) = asks(&ways);
        for at in places {
            let line = format!(
                "portal\thint\t{}\t{}\t{}\t{}\t0\t0\t0\t{low}\t{high}\t-\t{terms}\tno-recall;sender",
                w.class_id,
                name(&w),
                at.text(),
                first.text(),
            );
            lines.push((at.cell, w.class_id, line));
        }
        longest = ways
            .iter()
            .filter(|w| w.to.is_some())
            .fold(longest, |m, w| m.max(w.seconds));
    }
    lines.sort();
    println!(
        "{era}: {kinds} kinds at {} places, the longest speech {longest:.1} s",
        lines.len()
    );
    for (why, who) in &left {
        println!("  left out, {why}: {}\n    {}", who.len(), who.join(", "));
    }
    if lines.is_empty() {
        return Ok(());
    }
    let mut text = format!(
        "dereth-navigation-store\t4\n# {source}\n# Written by tools/sender-lists: the people and things that send a character on when talked to or used.\n"
    );
    for (_, _, l) in &lines {
        let _ = writeln!(text, "{l}");
    }
    let file = out.join(format!("senders-{era}.tsv"));
    std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [packs, out] = args.as_slice() else {
        eprintln!("usage: sender-lists <folder of world packs> <out folder>");
        return ExitCode::FAILURE;
    };
    for (era, pack, source) in WORLDS {
        if let Err(e) = write(&Path::new(packs).join(pack), source, era, Path::new(out)) {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
