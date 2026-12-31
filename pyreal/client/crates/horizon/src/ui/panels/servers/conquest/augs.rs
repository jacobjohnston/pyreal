//! The Augmentations page: the levels and effects `/augs` answers with, what the next level should
//! cost and the experience bonuses of `/bonus`, and the view of the next enlightenment with the
//! perks of `/enl augs` ([`super::enlighten`]).

use std::sync::LazyLock;

use regex::Regex;

use super::super::asks::Want;
use super::super::bank::Bank;
use super::super::shell::{bar_room, View};
use super::super::Heard;
use super::{bank, commas, number, re};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::quiet::ServerAsk;

pub static ASK: ServerAsk = ServerAsk {
    key: "augs",
    reads: "Reading your augmentations",
    commands: &["/augs"],
    aliases: &[("/aug", 0)],
    give_up: 8.0,
    rest: 3.0,
    // Its closing line may come before some rows, so no line ends it.
    answers: |text, _, _| {
        let text = text.trim();
        let own = matches!(text, RULE | AUGS_HEADER | AUGS_CLOSING) || AUG.is_match(text);
        own.then_some(false)
    },
};

pub static PERKS_ASK: ServerAsk = ServerAsk {
    key: "enlightenment-augs",
    reads: "Reading your enlightenment augmentations",
    commands: &["/enl augs"],
    aliases: &[
        ("/enl aug", 0),
        ("/enlighten aug", 0),
        ("/enlighten augs", 0),
    ],
    give_up: 8.0,
    rest: 5.0,
    answers: |text, _, _| {
        let text = text.trim();
        if PERKS_WAIT.is_match(text) {
            return Some(true);
        }
        (matches!(text, RULE | PERKS_HEADER) || PERK.is_match(text)).then_some(false)
    },
};

pub static BONUS_ASK: ServerAsk = ServerAsk {
    key: "bonus",
    reads: "Reading your XP bonuses",
    commands: &["/bonus"],
    aliases: &[],
    give_up: 8.0,
    rest: 3.0,
    answers: |text, _, _| {
        let text = text.trim();
        (text == BONUS_HEADER || BONUS.is_match(text) || TOTAL.is_match(text)).then_some(false)
    },
};

const RULE: &str = "---------------------------";
const AUGS_HEADER: &str = "Advanced Augmentation Levels:";
const AUGS_CLOSING: &str = "Use /aug info for per-level effect details.";
const PERKS_HEADER: &str = "Enlightenment Augmentations:";
const BONUS_HEADER: &str = "=== XP Bonuses ===";

static AUG: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(Creature|Item|Life|War|Void|Duration|Specialization|Summon|Melee|Missile): ([\d,]+)\s+\((.*)\)$",
    )
});
static PERK: LazyLock<Regex> = LazyLock::new(|| re(r"^([A-Z][A-Za-z ]+): (\d+) \((\d+) max\)$"));
static BONUS: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(Quest|Enlightenment|PK Dungeon|Augmentation|Equipment) Bonus: (-?[\d,.]+%)(?: \((.*)\))?$",
    )
});
static TOTAL: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Total Bonus \((Kills|Quest/Lum)\): (-?[\d,.]+%)$"));
static PERKS_WAIT: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Please wait (\d+)s before using /enl augs again\.$"));
static BOUGHT: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^You have successfully increased your (\w+) augmentation by \+(\d+) \(now at ([\d,]+)\)\. You spent ([\d,]+) banked luminance\.$",
    )
});

/// What Pyreal reckons an augmentation costs.
#[derive(Debug, Clone, Copy)]
struct Price {
    name: &'static str,
    /// Conquest Coins for the gem.
    coins: i64,
    /// Luminance for the first level, and how much of it each level in a tier adds.
    base: f64,
    growth: f64,
}

const fn price(name: &'static str, coins: i64, base: f64, growth: f64) -> Price {
    Price {
        name,
        coins,
        base,
        growth,
    }
}

/// The server's source has the rule but not these figures, which are Oracle of Dereth's
/// (advis61/OracleOfDereth e1335075). Three were seen in the game: Creature at 25, Item at 5 and
/// Melee at 1. Missile's are taken to be Melee's.
const PRICES: [Price; 9] = [
    price("Creature", 25, 2_500_000.0, 0.003_825),
    price("Item", 100, 3_000_000.0, 0.006_825),
    price("Life", 75, 2_500_000.0, 0.009_5),
    price("War", 50, 1_750_000.0, 0.004_25),
    price("Void", 50, 1_800_000.0, 0.004_25),
    price("Duration", 30, 1_400_000.0, 0.006_25),
    price("Specialization", 125, 3_000_000.0, 0.02),
    price("Melee", 50, 1_750_000.0, 0.004_25),
    price("Missile", 50, 1_750_000.0, 0.004_25),
];

/// Where each tier begins and what it multiplies the first level's luminance by, highest first.
const TIERS: [(i64, f64); 5] = [(65, 30.0), (60, 12.0), (30, 4.8), (15, 2.4), (0, 1.0)];

/// What the next level should cost: an estimate, and the gem says the true price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Estimate {
    pub luminance: i64,
    pub coins: i64,
}

/// The estimate for the level after `level` of the augmentation `name`; `None` for one Pyreal has
/// no figures for.
#[must_use]
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub fn next_cost(name: &str, level: i64) -> Option<Estimate> {
    let p = PRICES.iter().find(|p| p.name == name)?;
    let (from, times) = TIERS.iter().find(|(from, _)| level >= *from)?;
    let luminance = p.base * times * (1.0 + (level - from) as f64 * p.growth);
    Some(Estimate {
        luminance: luminance.round() as i64,
        coins: p.coins,
    })
}

/// One augmentation as `/augs` gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aug {
    pub name: String,
    pub level: i64,
    /// What it does now, in the server's words.
    pub effect: String,
}

/// One enlightenment perk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Perk {
    pub name: String,
    pub level: u32,
    pub max: u32,
}

/// One source of extra experience, or a total.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bonus {
    pub name: String,
    pub percent: String,
    /// What the server adds: "50 quests", "kills only, 1 augs".
    pub note: String,
}

/// An augmentation gem used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bought {
    pub name: String,
    pub by: i64,
    /// The level it is at now.
    pub level: i64,
    pub spent: i64,
}

/// The line an augmentation gem says when used.
#[must_use]
pub fn bought(text: &str) -> Option<Bought> {
    let c = BOUGHT.captures(text.trim())?;
    Some(Bought {
        name: c[1].to_owned(),
        by: number(&c[2])?,
        level: number(&c[3])?,
        spent: number(&c[4])?,
    })
}

/// The table's heading line, in layout units.
const HEAD: f32 = 21.0;

/// The height of a row whose effect takes `lines`.
fn row_height(lines: &[String], k: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines a row.
    let lines = lines.len().max(1) as f32;
    (17.0 * lines + 5.0) * k
}

/// The page's view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Showing {
    #[default]
    Augmentations,
    Enlightenment,
}

/// What the three commands last answered, and the page.
#[derive(Debug, Default)]
pub struct Augs {
    pub view: Showing,
    pub augs: Vec<Aug>,
    pub perks: Vec<Perk>,
    pub bonuses: Vec<Bonus>,
    /// The bonus to a kill's experience, and to a quest's and to luminance.
    pub total_kills: Option<String>,
    pub total_quests: Option<String>,
    pub(super) scroll: f32,
    pub(super) perks_scroll: f32,
    /// The views' buttons drawn this frame, for tests.
    pub views_drawn: Vec<(Showing, Rect)>,
}

impl Augs {
    #[must_use]
    pub fn wants(&self) -> Vec<Want> {
        match self.view {
            Showing::Augmentations => vec![
                Want::new(&ASK),
                Want::new(&BONUS_ASK),
                Want::new(&bank::ASK),
            ],
            Showing::Enlightenment => vec![Want::new(&PERKS_ASK), Want::new(&bank::ASK)],
        }
    }

    /// Reads the answer to one of the three commands; `false` where it is a refusal.
    pub fn answered(&mut self, heard: &Heard<'_>) -> bool {
        let lines = heard.lines.iter().map(|l| l.trim());
        if *heard.ask == ASK {
            self.augs = lines.filter_map(aug).collect();
            return !self.augs.is_empty();
        }
        if *heard.ask == PERKS_ASK {
            let perks: Vec<Perk> = lines.filter_map(perk).collect();
            let read = !perks.is_empty();
            if read {
                self.perks = perks;
            }
            return read;
        }
        self.bonuses = lines.clone().filter_map(bonus).collect();
        for c in lines.filter_map(|l| TOTAL.captures(l)) {
            let total = Some(c[2].to_owned());
            if &c[1] == "Kills" {
                self.total_kills = total;
            } else {
                self.total_quests = total;
            }
        }
        true
    }

    /// A gem was used. The effect waits for the next `/augs`.
    pub fn bought(&mut self, b: &Bought) {
        if let Some(a) = self.augs.iter_mut().find(|a| a.name == b.name) {
            a.level = b.level;
        }
    }

    /// The level of the augmentation `name`, once read.
    #[must_use]
    pub fn level(&self, name: &str) -> Option<i64> {
        self.augs.iter().find(|a| a.name == name).map(|a| a.level)
    }

    pub fn draw(&mut self, v: &mut View<'_, '_, '_>, bank: &Bank, r: Rect) {
        self.views(v);
        match self.view {
            Showing::Augmentations => self.levels(v, bank, r),
            Showing::Enlightenment => self.enlightenment(v, bank, r),
        }
    }

    /// The two views' buttons on the strip.
    fn views(&mut self, v: &mut View<'_, '_, '_>) {
        let k = v.k();
        self.views_drawn.clear();
        let mut x = v.strip.x;
        for (showing, label) in [
            (Showing::Augmentations, "Augmentations"),
            (Showing::Enlightenment, "Enlightenment"),
        ] {
            let w = kit::button_label_width(v.p, label) + 24.0 * k;
            let b = Rect::new(x, v.strip.y, w, 24.0 * k);
            x = b.right() + 6.0 * k;
            self.views_drawn.push((showing, b));
            let on = self.view == showing;
            if kit::button_lit(v.p, v.ctx, b, label, true, on) && !on {
                self.view = showing;
                for want in self.wants() {
                    v.want(want);
                }
            }
        }
    }

    fn levels(&mut self, v: &mut View<'_, '_, '_>, bank: &Bank, r: Rect) {
        let k = v.k();
        let key = Want::new(&ASK).key();
        let effects: Vec<Vec<String>> = self
            .augs
            .iter()
            .map(|a| v.p.wrap(&v.st.text, &a.effect, (r.w - 16.0 * k) * 0.365))
            .collect();
        let mut h = r.h - 164.0 * k;
        if v.asks.read_at(key).is_some() {
            let rows: f32 = effects.iter().map(|e| row_height(e, k)).sum();
            h = h.min(rows + (HEAD + 8.0) * k);
        }
        let table = Rect::new(r.x, r.y, r.w, h.max(80.0 * k));
        kit::well(v.p, table);
        if !v.unread(key, table) {
            self.table(v, &effects, table);
        }
        let has = |i: usize| bank.balances[i];
        let holds = has(bank::LUMINANCE).zip(has(bank::COINS)).map(|(l, c)| {
            format!(
                " Your bank holds {} luminance and {} Conquest Coins.",
                commas(l),
                commas(c)
            )
        });
        let note = format!(
            "The next costs are estimates. The gem tells you its exact cost before you buy.{}",
            holds.unwrap_or_default()
        );
        let y = v.para(r.x, table.bottom() + 6.0 * k, r.w, &note) + 12.0 * k;
        self.tiles(v, Rect::new(r.x, y, r.w, r.bottom() - y));
    }

    fn table(&mut self, v: &mut View<'_, '_, '_>, effects: &[Vec<String>], r: Rect) {
        let k = v.k();
        let st = v.st;
        let line = 17.0 * k;
        let inner = Rect::new(r.x + 8.0 * k, r.y + 4.0 * k, r.w - 16.0 * k, r.h - 8.0 * k);
        let head = HEAD * k;
        let area = Rect::new(inner.x, inner.y + head, inner.w, inner.h - head);
        // Where each column begins and how wide it is, as parts of the row.
        let columns = [
            (0.0, 0.17, "Augmentation", Align::Left),
            (0.17, 0.07, "Level", Align::Right),
            (0.265, 0.375, "Effect Now", Align::Left),
            (0.64, 0.19, "Next Luminance", Align::Right),
            (0.83, 0.17, "Next Coins", Align::Right),
        ];
        let content: f32 = effects.iter().map(|e| row_height(e, k)).sum();
        let offset = kit::scroll(v.p, v.ctx, area, content, &mut self.scroll);
        let w = inner.w - bar_room(v.p, area, content);
        let cell = |i: usize, y: f32| {
            let (from, wide, ..) = columns[i];
            Rect::new(inner.x + w * from, y, w * wide - 6.0 * k, line)
        };
        for (i, (_, _, name, align)) in columns.iter().enumerate() {
            v.cut(&st.small, cell(i, inner.y + 2.0 * k), *align, name);
        }
        v.p.list.push_clip(area);
        let mut y = area.y - offset;
        for (i, (a, lines)) in self.augs.iter().zip(effects).enumerate() {
            let h = row_height(lines, k);
            if y + h > area.y && y < area.bottom() {
                if i % 2 == 0 {
                    v.p.fill(Rect::new(inner.x, y, w, h), 0x10FF_FFFF);
                }
                let at = y + 2.5 * k;
                v.cut(&st.text, cell(0, at), Align::Left, &a.name);
                v.p.text_in(&st.text, cell(1, at), Align::Right, &commas(a.level));
                for (n, l) in lines.iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines a row.
                    let at = cell(2, at + line * n as f32);
                    v.p.text_in(&st.text, at, Align::Left, l);
                }
                let [luminance, coins] = next_cost(&a.name, a.level).map_or_else(
                    || ["Not known".to_owned(), "Not known".to_owned()],
                    |e| [e.luminance, e.coins].map(|n| format!("about {}", commas(n))),
                );
                v.cut(&st.text, cell(3, at), Align::Right, &luminance);
                v.cut(&st.text, cell(4, at), Align::Right, &coins);
            }
            y += h;
        }
        v.p.list.pop_clip();
    }

    /// The experience bonuses, a tile each, and the totals.
    fn tiles(&self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        v.titled(r.x, r.y, "menu.character", "XP Bonuses");
        let y = r.y + 24.0 * k;
        let key = Want::new(&BONUS_ASK).key();
        let gap = 8.0 * k;
        let h = 60.0 * k;
        if v.asks.read_at(key).is_none() {
            let row = Rect::new(r.x, y, r.w, h);
            kit::well(v.p, row);
            v.unread(key, row);
            return;
        }
        #[allow(clippy::cast_precision_loss)] // LINT-OK: five of them.
        let n = self.bonuses.len().max(1) as f32;
        let w = (r.w - gap * (n - 1.0)) / n;
        let mut x = r.x;
        for b in &self.bonuses {
            let tile = Rect::new(x, y, w, h);
            x += w + gap;
            kit::well(v.p, tile);
            let at = |i: f32| {
                let y = tile.y + (4.0 + 17.0 * i) * k;
                Rect::new(tile.x + 10.0 * k, y, tile.w - 20.0 * k, 17.0 * k)
            };
            v.cut(&st.dim, at(0.0), Align::Left, &b.name);
            v.cut(&st.head, at(1.0), Align::Left, &b.percent);
            v.cut(&st.small, at(2.0), Align::Left, &b.note);
        }
        let mut x = r.x;
        let y = y + h + 6.0 * k;
        for (name, total) in [
            ("Total for kills", &self.total_kills),
            ("Total for quests and luminance", &self.total_quests),
        ] {
            let Some(total) = total else {
                continue;
            };
            v.p.text(&st.dim, x, y, name);
            x += v.p.measure(&st.dim, name) + 6.0 * k;
            v.p.text(&st.text, x, y - k, total);
            x += v.p.measure(&st.text, total) + 24.0 * k;
        }
    }
}

fn aug(line: &str) -> Option<Aug> {
    let c = AUG.captures(line)?;
    Some(Aug {
        name: c[1].to_owned(),
        level: number(&c[2])?,
        effect: c[3].to_owned(),
    })
}

fn perk(line: &str) -> Option<Perk> {
    let c = PERK.captures(line)?;
    Some(Perk {
        name: c[1].to_owned(),
        level: c[2].parse().ok()?,
        max: c[3].parse().ok()?,
    })
}

fn bonus(line: &str) -> Option<Bonus> {
    let c = BONUS.captures(line)?;
    Some(Bonus {
        name: c[1].to_owned(),
        percent: c[2].to_owned(),
        note: c.get(3).map_or("", |m| m.as_str()).to_owned(),
    })
}
