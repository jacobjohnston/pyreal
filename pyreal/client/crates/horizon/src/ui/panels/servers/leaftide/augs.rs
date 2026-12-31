//! The augmentation counts the server pushes and `/aug` answers with, and how hunting adds to
//! them: numbers pushed only to a character that has reached the lands where it does.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;

use super::{commas, left, number, pushed, re, TOGETHER};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::servers::shell::{inside, View, GOLD, GREEN};
use crate::ui::quiet::ServerAsk;

/// Reads the counts the server does not push, and the gems carried.
pub static ASK: ServerAsk = ServerAsk {
    key: "aug",
    reads: "Reading your augmentations",
    commands: &["/aug"],
    aliases: &[("/augs", 0), ("/triune", 0)],
    give_up: 10.0,
    rest: 5.0,
    answers: |text, _, so_far| {
        let line = text.trim_end();
        // The first of its lines are other commands' too, so what follows waits for its heading.
        let headed = so_far.iter().take(2).any(|l| begins(l.trim_end()));
        (line == RULE || begins(line) || (headed && reply_line(line))).then_some(false)
    },
};

/// Whether `line` is the heading of the counts.
#[must_use]
pub fn begins(line: &str) -> bool {
    line == HEADER
}

/// Every count in `/aug`'s order, with the 64-bit quality the server pushes it as. The last three
/// are only in the answer.
pub const COUNTS: [(&str, Option<u32>); 10] = [
    ("Creature", Some(9007)),
    ("Item", Some(9008)),
    ("Life", Some(9009)),
    ("War", Some(9011)),
    ("Void", Some(9010)),
    ("Melee", Some(9022)),
    ("Missile", Some(9023)),
    ("Duration", None),
    ("Specialization", None),
    ("Summon", None),
];

const HEADER: &str = "Advanced Augmentation Levels:";
/// The line above the header, which other commands draw too.
const RULE: &str = "---------------------------";

static COUNT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(Creature|Item|Life|War|Void|Melee|Missile|Duration|Specialization|Summon): ([\d,]+)$")
});
static GEMS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Augmentation gems in your pack: (.+)\. /usegems uses them all\.$"));
static GREW: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Your ([A-Z][a-z]+) augmentations grow to ([\d,]+)\.$"));

/// What `/aug` last answered.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Augs {
    counts: BTreeMap<String, i64>,
    /// The augmentation gems carried, as the server lists them: "Creature 3, War 1".
    gems: BTreeMap<String, i64>,
    /// When its heading came.
    at: Option<f64>,
}

/// Whether `line` is one of those that follow the heading. None is always the last, since what
/// follows the counts depends on where the character stands.
fn reply_line(line: &str) -> bool {
    COUNT.is_match(line)
        || GEMS.is_match(line)
        || line.starts_with("Hunting rewards")
        || line.starts_with("Your augmentation gems make you T")
        || hunting_detail(line)
}

/// A line under the hunting heading, which the server sets in by two spaces or more.
fn hunting_detail(line: &str) -> bool {
    line.starts_with("  ") && !line.trim().is_empty() && !line.trim_start().starts_with('\'')
}

impl Augs {
    /// Reads a line; whether it was of the augmentations.
    pub fn hear(&mut self, line: &str, now: f64) -> bool {
        if let Some(c) = GREW.captures(line) {
            // A count pushed is fresher; this keeps the answer's own from falling behind.
            if let (Some(had), Some(n)) = (self.counts.get_mut(&c[1]), number(&c[2])) {
                *had = n;
                return true;
            }
            return false;
        }
        if line == HEADER {
            *self = Self {
                at: Some(now),
                ..Self::default()
            };
            return true;
        }
        if self.at.is_none_or(|at| now - at > TOGETHER) {
            return false;
        }
        if let Some((name, n)) = COUNT
            .captures(line)
            .and_then(|c| Some((c[1].to_owned(), number(&c[2])?)))
        {
            self.counts.insert(name, n);
        } else if let Some(c) = GEMS.captures(line) {
            let each = c[1].split(", ").filter_map(|g| {
                let (name, n) = g.rsplit_once(' ')?;
                Some((name.to_owned(), number(n)?))
            });
            self.gems = each.collect();
        } else {
            return reply_line(line);
        }
        true
    }

    /// The count of `name`: as pushed, `get` being the character's 64-bit qualities, or else as
    /// `/aug` gave it.
    pub fn count(&self, name: &str, get: impl Fn(u32) -> Option<i64>) -> Option<i64> {
        let (_, quality) = COUNTS.iter().find(|(n, _)| *n == name)?;
        quality
            .and_then(get)
            .or_else(|| self.counts.get(name).copied())
    }
}

/// How kills add to the counts where the character hunts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// They don't.
    #[default]
    None,
    /// All seven grow together, the ones furthest behind the most.
    Pool,
    /// So many kills a reward to Creature, Item or Life, and the attack skills beside them.
    Rewards,
    /// Each kill has a chance to add one.
    Chance,
}

/// Where a count begins and ends at the character's tier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Span {
    pub from: i64,
    pub to: i64,
}

impl Span {
    /// How far `count` is through it, 0 to 1; none where the server sends no end.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn part(&self, count: i64) -> Option<f32> {
        let whole = self.to - self.from;
        (whole > 0).then(|| ((count - self.from) as f32 / whole as f32).clamp(0.0, 1.0))
    }
}

/// Which stretch of the week's kills the next one falls in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stretch {
    /// The first, with the kills left in it.
    First(i64),
    /// The second, with the kills left in it.
    Second(i64),
    /// Past both, until the week starts again.
    Past,
    /// Kills have no weekly limit here.
    Unlimited,
}

/// The hunting numbers as pushed. Zero stands for none in all of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hunt {
    pub mode: Mode,
    /// The tier whose rewards are being taken.
    pub tier: i64,
    kills: i64,
    /// When the week starts again, in Unix seconds.
    pub resets_at: i64,
    /// The kills that end the first and the second stretch.
    pub ends: [i64; 2],
    /// Kills a reward, or the 1 in N of a chance, in the first and second stretch.
    pub per_reward: [i64; 2],
    /// Kills a reward to Creature, Item and Life where they keep a pace of their own.
    pub per_reward_magic: [i64; 2],
    /// Kills an attack skill takes to grow by one, in the first and second stretch.
    pub per_school: [i64; 2],
    /// The same past both stretches, or the 1 in N of a chance.
    pub schools_past: i64,
    /// How many of a thousand chances that hit go to the attack skills.
    pub to_schools: i64,
    /// What the seven still need, and what a kill adds in each stretch, where they grow together.
    pub pool_need: i64,
    pub pool_per_kill: [i64; 2],
    pub pool_whole: i64,
    pub creature: Span,
    /// Item and Life.
    pub item: Span,
    /// War, Void, Melee and Missile.
    pub school: Span,
}

impl Hunt {
    /// Reads the character's 64-bit qualities. `None` before the server has sent any of it.
    pub fn read(get: impl Fn(u32) -> Option<i64>) -> Option<Self> {
        let mode = match get(50678)? {
            1 => Mode::Pool,
            2 => Mode::Rewards,
            3 => Mode::Chance,
            _ => Mode::None,
        };
        let n = |id| get(id).unwrap_or(0).max(0);
        let entry = n(50689);
        // Attack skills start later than Item and Life where the server gives them a floor.
        let floor = if n(50682) > 0 { n(50682) } else { entry };
        Some(Self {
            mode,
            tier: n(50667),
            kills: n(50671),
            resets_at: n(50672),
            ends: [n(50673), n(50674)],
            per_reward: [n(50675), n(50676)],
            per_reward_magic: [n(50693), n(50694)],
            per_school: [n(50686), n(50687)],
            schools_past: n(50692),
            to_schools: n(50691),
            pool_need: n(50683),
            pool_per_kill: [n(50684), n(50685)],
            pool_whole: n(50690),
            creature: Span {
                from: n(50688),
                to: n(50679),
            },
            item: Span {
                from: entry,
                to: n(50680),
            },
            school: Span {
                from: floor,
                to: n(50681),
            },
        })
    }

    /// The week's kills at `unix` seconds: the server sends none when the week turns, so they are
    /// nothing once its end has passed.
    #[must_use]
    pub const fn week_kills(&self, unix: i64) -> i64 {
        if self.resets_at > 0 && unix >= self.resets_at {
            0
        } else {
            self.kills
        }
    }

    /// Where the next kill falls in the week.
    #[must_use]
    pub const fn stretch(&self, unix: i64) -> Stretch {
        let kills = self.week_kills(unix);
        let [first, second] = self.ends;
        if second == 0 {
            Stretch::Unlimited
        } else if kills < first {
            Stretch::First(first - kills)
        } else if kills < second {
            Stretch::Second(second - kills)
        } else {
            Stretch::Past
        }
    }

    /// The span of the count of `name`, if hunting grows it.
    #[must_use]
    pub fn span(&self, name: &str) -> Option<Span> {
        let span = match name {
            "Creature" => self.creature,
            "Item" | "Life" => self.item,
            "War" | "Void" | "Melee" | "Missile" => self.school,
            _ => return None,
        };
        (span.to > 0).then_some(span)
    }
}

/// How a count stands at the character's tier, in words.
fn to_go(count: i64, span: Span) -> String {
    match span.to - count {
        n if n <= 0 => "Full".to_owned(),
        n => format!("{} to go", commas(n)),
    }
}

/// What the Hunting Rewards card says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rewards {
    pub words: &'static str,
    /// The week's kills through its stretches, or the pool the seven grow from.
    pub gauge: Option<f32>,
    /// Each row's name and value, and whether it is where the next kill falls.
    pub rows: Vec<(String, String, bool)>,
}

/// The card's words before the character can earn any.
const NOT_YET: &str = "Hunting rewards start once you can fight in the Tier 11 lands.";

impl Hunt {
    /// What the card says at `unix` seconds, `full` being the counts that can grow no further.
    #[must_use]
    pub fn rewards(&self, unix: i64, full: &[&str]) -> Rewards {
        let row = |name: &str, value: String| (name.to_owned(), value, false);
        let mut rows = Vec::new();
        let mut gauge = None;
        let own_pace = self.per_reward_magic != [0, 0];
        let words = match self.mode {
            Mode::None => {
                return Rewards {
                    words: if self.tier < 11 {
                        NOT_YET
                    } else {
                        "Your kills earn no augmentations right now."
                    },
                    ..Rewards::default()
                }
            }
            Mode::Pool => {
                if self.pool_whole > 0 {
                    #[allow(clippy::cast_precision_loss)]
                    let part = 1.0 - self.pool_need as f32 / self.pool_whole as f32;
                    gauge = Some(part.clamp(0.0, 1.0));
                }
                let each = match self.stretch(unix) {
                    Stretch::First(_) | Stretch::Unlimited => self.pool_per_kill[0],
                    Stretch::Second(_) => self.pool_per_kill[1],
                    Stretch::Past => 0,
                };
                if each > 0 {
                    let kills = (self.pool_need + each - 1) / each;
                    rows.push(row("Kills until all are full", commas(kills)));
                }
                "Kills in lands of your tier raise all seven of your augmentations together."
            }
            Mode::Rewards => {
                "Kills in lands of your tier count toward a reward to Creature, Item or Life, and raise your attack skills beside them."
            }
            Mode::Chance if own_pace => {
                "Each kill in lands of your tier has a chance to add 1 to an attack skill. Creature, Item and Life have a pace of their own."
            }
            Mode::Chance => {
                "Each kill in lands of your tier has a chance to add 1 to one of your seven augmentations."
            }
        };
        let chance = |n: i64| match n {
            0 => "None".to_owned(),
            n => format!("1 in {}", commas(n)),
        };
        let kills = |n: i64| match n {
            0 => "None".to_owned(),
            n => format!("{} kills", commas(n)),
        };
        let stretch = self.stretch(unix);
        if stretch == Stretch::Unlimited {
            match self.mode {
                Mode::Chance => rows.push(row("Chance", chance(self.per_reward[0]))),
                Mode::Rewards => rows.push(row("Each reward takes", kills(self.per_reward[0]))),
                Mode::Pool | Mode::None => {}
            }
            rows.push(row("Weekly limit", "None".to_owned()));
        } else {
            let week = self.week_kills(unix);
            if self.mode != Mode::Pool {
                #[allow(clippy::cast_precision_loss)]
                let part = week as f32 / self.ends[1] as f32;
                gauge = Some(part.clamp(0.0, 1.0));
            }
            rows.insert(0, row("Kills this week", commas(week)));
            let pace = |i: usize| match self.mode {
                Mode::Chance => chance(self.per_reward[i]),
                Mode::Rewards => kills(self.per_reward[i]),
                Mode::Pool if self.pool_per_kill[i] == 0 => "None".to_owned(),
                Mode::Pool if i == 0 || self.pool_per_kill[0] == 0 => "Full pace".to_owned(),
                Mode::Pool | Mode::None => format!(
                    "{}% pace",
                    self.pool_per_kill[i] * 100 / self.pool_per_kill[0]
                ),
            };
            let past = match (self.mode, self.schools_past) {
                (Mode::Pool, _) | (_, 0) => "None".to_owned(),
                _ => "Attack skills only".to_owned(),
            };
            let [first, second] = self.ends;
            rows.extend([
                (
                    format!("First {}", commas(first)),
                    pace(0),
                    matches!(stretch, Stretch::First(_)),
                ),
                (
                    format!("Next {}", commas(second - first)),
                    pace(1),
                    matches!(stretch, Stretch::Second(_)),
                ),
                ("After that".to_owned(), past, stretch == Stretch::Past),
            ]);
        }
        let at = usize::from(matches!(stretch, Stretch::Second(_)));
        if self.mode == Mode::Rewards {
            let n = if stretch == Stretch::Past {
                self.schools_past
            } else {
                self.per_school[at]
            };
            rows.push(row("An attack skill takes", kills(n)));
        }
        if self.mode == Mode::Chance {
            if own_pace {
                let n = if stretch == Stretch::Past {
                    0
                } else {
                    self.per_reward_magic[at]
                };
                rows.push(row("Creature, Item or Life takes", kills(n)));
            } else if self.to_schools > 0 {
                let share = format!("{}%", self.to_schools / 10);
                rows.push(row("Go to attack skills", share));
            }
        }
        if !full.is_empty() {
            rows.push(row("Full this tier", full.join(", ")));
        }
        if self.ends[1] > 0 && self.resets_at > unix {
            #[allow(clippy::cast_precision_loss)]
            let seconds = (self.resets_at - unix) as f64;
            rows.push(row("Week resets", format!("in {}", left(seconds))));
        }
        Rewards { words, gauge, rows }
    }
}

/// The table's columns, by where each ends across it: Have, Gems, the bar, what is left, the end.
const ENDS: [f32; 5] = [0.35, 0.44, 0.66, 0.84, 1.0];
const ROW: f32 = 23.0;

impl Augs {
    /// The counts at their tier's end.
    #[must_use]
    pub fn full(&self, hunt: &Hunt, get: impl Fn(u32) -> Option<i64> + Copy) -> Vec<&'static str> {
        let done = |name: &&'static str| {
            let (count, span) = (self.count(name, get), hunt.span(name));
            count.zip(span).is_some_and(|(n, s)| n >= s.to)
        };
        COUNTS.iter().map(|(name, _)| *name).filter(done).collect()
    }

    /// Draws the page in `r`.
    pub fn draw(&self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let r = v.title("icon.luminance", "Your Augmentations", r);
        let get = pushed(v.state);
        let hunt = Hunt::read(get).unwrap_or_default();
        let card_w = 262.0 * k;
        let table = Rect::new(r.x, r.y, r.w - card_w - 12.0 * k, r.h);
        self.table(v, &hunt, table);
        let card = Rect::new(table.right() + 12.0 * k, r.y, card_w, r.h);
        self.card(v, &hunt, card);
    }

    fn table(&self, v: &mut View<'_, '_, '_>, hunt: &Hunt, r: Rect) {
        let k = v.k();
        let get = pushed(v.state);
        let st = v.st;
        let row_h = ROW * k;
        #[allow(clippy::cast_precision_loss)]
        let well = Rect::new(r.x, r.y, r.w, row_h * (COUNTS.len() + 1) as f32 + 12.0 * k);
        kit::well(v.p, well);
        let inner = Rect::new(
            well.x + 10.0 * k,
            well.y + 6.0 * k,
            well.w - 20.0 * k,
            row_h,
        );
        let cell = |i: usize, y: f32| {
            let from = if i == 0 { 0.22 } else { ENDS[i - 1] };
            let x = inner.x + inner.w * from + 6.0 * k;
            Rect::new(x, y, inner.x + inner.w * ENDS[i] - x, row_h)
        };
        let ends = match hunt.tier {
            t if t > 0 && hunt.mode != Mode::None => format!("Tier {t} End"),
            _ => String::new(),
        };
        v.p.text_in(&st.small, inner, Align::Left, "Augmentation");
        for (i, (text, align)) in [
            ("Have", Align::Right),
            ("Gems", Align::Right),
            ("This Tier", Align::Left),
            ("", Align::Right),
            (ends.as_str(), Align::Right),
        ]
        .into_iter()
        .enumerate()
        {
            let at = cell(i, inner.y);
            let at = if i == 2 {
                Rect::new(at.x + 8.0 * k, at.y, at.w, at.h)
            } else {
                at
            };
            v.cut(&st.small, at, align, text);
        }
        let mut y = inner.y;
        for (i, (name, _)) in COUNTS.iter().enumerate() {
            y += row_h;
            if i % 2 == 0 {
                let band = Rect::new(well.x + 4.0 * k, y, well.w - 8.0 * k, row_h);
                v.p.fill(band, 0x10FF_FFFF);
            }
            let at = Rect::new(inner.x, y, inner.w * 0.22, row_h);
            v.cut(&st.text, at, Align::Left, name);
            let count = self.count(name, get);
            let says = count.map_or_else(|| "Not read yet".to_owned(), commas);
            let style = if count.is_some() { st.text } else { st.small };
            v.cut(&style, cell(0, y), Align::Right, &says);
            if let Some(n) = self.gems.get(*name) {
                v.cut(&st.text, cell(1, y), Align::Right, &commas(*n));
            }
            let Some((n, span)) = count.zip(hunt.span(name)) else {
                continue;
            };
            if let Some(part) = span.part(n) {
                let bar = cell(2, y);
                let colour = if n >= span.to { GREEN } else { GOLD };
                let bar = Rect::new(bar.x + 8.0 * k, y + 7.0 * k, bar.w - 12.0 * k, 9.0 * k);
                kit::gauge(v.p, bar, part, colour);
            }
            v.cut(&st.text, cell(3, y), Align::Right, &to_go(n, span));
            v.cut(&st.dim, cell(4, y), Align::Right, &commas(span.to));
        }
        let foot = "Gems are the augmentation gems in your pack. /usegems uses them all.";
        v.para(r.x, well.bottom() + 8.0 * k, r.w, foot);
    }

    fn card(&self, v: &mut View<'_, '_, '_>, hunt: &Hunt, r: Rect) {
        let k = v.k();
        let st = v.st;
        #[allow(clippy::cast_possible_wrap)]
        let unix = v.state.wall as i64;
        let says = hunt.rewards(unix, &self.full(hunt, pushed(v.state)));
        let w = r.w - 28.0 * k;
        let words = v.p.wrap(&st.dim, says.words, w);
        let line = 18.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let h = 24.0 * k
            + 26.0 * k
            + if hunt.tier > 0 { 28.0 * k } else { 0.0 }
            + 16.0 * k * words.len() as f32
            + says.gauge.map_or(0.0, |_| 20.0 * k)
            + if says.rows.is_empty() { 0.0 } else { 8.0 * k }
            + line * says.rows.len() as f32;
        let card = Rect::new(r.x, r.y, r.w, h);
        kit::card(v.p, card);
        let c = inside(card, k);
        v.titled(c.x, c.y, "icon.swords", "Hunting Rewards");
        let mut y = c.y + 26.0 * k;
        if hunt.tier > 0 {
            v.p.text(&st.big, c.x, y, &format!("Tier {}", hunt.tier));
            y += 28.0 * k;
        }
        for l in &words {
            v.p.text(&st.dim, c.x, y, l);
            y += 16.0 * k;
        }
        if let Some(part) = says.gauge {
            y += 6.0 * k;
            kit::gauge(v.p, Rect::new(c.x, y, c.w, 10.0 * k), part, GOLD);
            y += 14.0 * k;
        }
        if !says.rows.is_empty() {
            y += 8.0 * k;
        }
        for (name, value, here) in &says.rows {
            let style = if *here { st.text.colour(GOLD) } else { st.text };
            let value_w = v.p.measure(&style, value).min(c.w * 0.6) + k;
            let at = Rect::new(c.x, y, c.w - value_w - 8.0 * k, line);
            let named = if *here { style } else { st.dim };
            v.cut(&named, at, Align::Left, name);
            let at = Rect::new(c.right() - value_w, y, value_w, line);
            v.cut(&style, at, Align::Right, value);
            y += line;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLY: [&str; 16] = [
        "---------------------------",
        "Advanced Augmentation Levels:",
        "Creature: 6,312",
        "Item: 4,298",
        "Life: 4,305",
        "War: 4,011",
        "Void: 12",
        "Melee: 0",
        "Missile: 0",
        "Duration: 5",
        "Specialization: 2",
        "Summon: 1",
        "Hunting rewards this week:",
        "  Kills this week: 12,400",
        "    First 33,600 kills:    1 reward per 134 kills   <- you are here (21,200 kills left)",
        "Augmentation gems in your pack: Creature 3, War 1. /usegems uses them all.",
    ];

    fn heard() -> Augs {
        let mut a = Augs::default();
        for l in REPLY {
            a.hear(l, 3.0);
        }
        a
    }

    #[test]
    fn the_answer_is_read_whole() {
        let a = heard();
        assert_eq!(a.count("Creature", |_| None), Some(6312));
        assert_eq!(a.count("Summon", |_| None), Some(1));
        assert_eq!((a.gems["Creature"], a.gems["War"]), (3, 1));
        let mut so_far = Vec::new();
        for l in REPLY {
            assert_eq!((ASK.answers)(l, 0, &so_far), Some(false), "{l}");
            so_far.push(l.to_owned());
        }
        for l in ["The Drudge dies.", "  'Hunters' led by Borin"] {
            assert_eq!((ASK.answers)(l, 0, &so_far), None, "{l}");
        }
        assert_eq!((ASK.answers)("Creature: 4", 0, &so_far[..1]), None);
    }

    #[test]
    fn a_pushed_count_comes_first() {
        let a = heard();
        assert_eq!(a.count("War", |q| (q == 9011).then_some(4012)), Some(4012));
        assert_eq!(a.count("Void", |q| (q == 9010).then_some(13)), Some(13));
        assert_eq!(a.count("Cooking", |_| Some(1)), None);
    }

    #[test]
    fn a_count_line_alone_is_not_an_answer() {
        let mut a = Augs::default();
        assert!(!a.hear("Creature: 6,312", 1.0));
        let mut a = heard();
        assert!(!a.hear("Creature: 9,999", 60.0));
        assert!(a.hear("Your Creature augmentations grow to 6,313.", 60.0));
        assert_eq!(a.count("Creature", |_| None), Some(6313));
    }

    fn pushed(q: u32) -> Option<i64> {
        Some(match q {
            50667 => 15,
            50671 => 12_400,
            50672 => 1_000_000,
            50673 => 33_600,
            50674 => 67_200,
            50675 => 134,
            50676 => 269,
            50686 | 50687 => 90,
            50692 => 180,
            50678 => 2,
            50679 => 6_500,
            50680 | 50681 => 4_500,
            50682 => 4_000,
            50688 => 6_000,
            50689 => 3_900,
            _ => 0,
        })
    }

    #[test]
    fn the_hunting_numbers_are_read() {
        let h = Hunt::read(pushed).unwrap();
        assert_eq!(h.mode, Mode::Rewards);
        assert_eq!(h.stretch(999_999), Stretch::First(21_200));
        assert_eq!(h.week_kills(1_000_000), 0, "the week has turned");
        assert_eq!(h.stretch(1_000_000), Stretch::First(33_600));
        assert_eq!(
            h.span("War"),
            Some(Span {
                from: 4_000,
                to: 4_500
            })
        );
        assert_eq!(
            h.span("Life"),
            Some(Span {
                from: 3_900,
                to: 4_500
            })
        );
        assert_eq!(h.span("Summon"), None);
        assert_eq!(h.span("Creature").unwrap().part(6_250), Some(0.5));
        assert_eq!(h.span("Creature").unwrap().part(9_000), Some(1.0));
        assert_eq!(Hunt::read(|_| None), None);
    }

    #[test]
    fn the_stretches_end_where_the_server_ends_them() {
        let at = |kills, ends: [i64; 2]| {
            Hunt {
                kills,
                ends,
                ..Hunt::default()
            }
            .stretch(0)
        };
        assert_eq!(at(33_600, [33_600, 67_200]), Stretch::Second(33_600));
        assert_eq!(at(67_200, [33_600, 67_200]), Stretch::Past);
        assert_eq!(at(5, [0, 0]), Stretch::Unlimited);
    }

    fn says(h: &Hunt, unix: i64) -> Vec<String> {
        let rows = h.rewards(unix, &["Missile"]).rows;
        let row = |(name, value, here): (String, String, bool)| {
            format!("{name}: {value}{}", if here { " <-" } else { "" })
        };
        rows.into_iter().map(row).collect()
    }

    #[test]
    fn the_card_says_where_the_week_stands() {
        let h = Hunt::read(pushed).unwrap();
        assert_eq!(
            says(&h, 1_000_000 - 3 * 86_400),
            [
                "Kills this week: 12,400",
                "First 33,600: 134 kills <-",
                "Next 33,600: 269 kills",
                "After that: Attack skills only",
                "An attack skill takes: 90 kills",
                "Full this tier: Missile",
                "Week resets: in 3d 0h",
            ]
        );
        let past = Hunt { kills: 70_000, ..h };
        let rows = says(&past, 0);
        assert_eq!(rows[3], "After that: Attack skills only <-");
        assert_eq!(rows[4], "An attack skill takes: 180 kills");
        assert_eq!(past.rewards(0, &[]).gauge, Some(1.0));
    }

    #[test]
    fn the_card_says_the_chance_a_kill_has() {
        let h = Hunt {
            mode: Mode::Chance,
            tier: 12,
            per_reward: [40, 0],
            to_schools: 800,
            ..Hunt::default()
        };
        assert_eq!(
            says(&h, 0),
            [
                "Chance: 1 in 40",
                "Weekly limit: None",
                "Go to attack skills: 80%",
                "Full this tier: Missile",
            ]
        );
        let own = Hunt {
            per_reward_magic: [134, 0],
            ..h
        };
        assert_eq!(says(&own, 0)[2], "Creature, Item or Life takes: 134 kills");
    }

    #[test]
    fn the_card_says_how_far_the_seven_are_together_and_when_there_is_nothing_to_earn() {
        let h = Hunt {
            mode: Mode::Pool,
            tier: 11,
            ends: [100, 200],
            pool_need: 250,
            pool_whole: 1000,
            pool_per_kill: [10, 5],
            ..Hunt::default()
        };
        assert_eq!(h.rewards(0, &[]).gauge, Some(0.75));
        assert_eq!(
            says(&h, 0)[..5],
            [
                "Kills this week: 0",
                "Kills until all are full: 25",
                "First 100: Full pace <-",
                "Next 100: 50% pace",
                "After that: None",
            ]
        );
        assert_eq!(Hunt::default().rewards(0, &[]).words, NOT_YET);
        assert_ne!(
            Hunt {
                tier: 13,
                ..Hunt::default()
            }
            .rewards(0, &[])
            .words,
            NOT_YET
        );
    }
}
