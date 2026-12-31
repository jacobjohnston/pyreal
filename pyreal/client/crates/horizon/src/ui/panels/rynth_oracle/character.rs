//! The Character tab, and the Skills, Attributes and Progress tabs.

use pyreal_rynth_oracle::time;
use pyreal_rynth_oracle::void::{
    groups, CLOAKED_IN_SKILL, SURGE_OF_DESTRUCTION, SURGE_OF_PROTECTION, SURGE_OF_REGENERATION,
};
use pyreal_rynthai_panel::flat::Look;
use pyreal_rynthai_panel::theme::fixed;

use super::page::{Column, Page};
use crate::draw::Rect;
use crate::ui::game::{Effect, GameState, NextSkillCredit};
use crate::ui::session_rates::Rates;

/// A buff lasts longer than this, in seconds.
const BUFF: f64 = 900.0;
/// How long a rare's spell lasts and how long the next one waits, in seconds.
const RARE_LASTS: i64 = 900;
const RARE_WAITS: i64 = 180;
const MELEE_DEFENSE: u32 = 6;
const LOCKPICK: u32 = 23;
const LIFE_MAGIC: u32 = 33;
const SUMMONING: u32 = 54;

/// What the player raises with experience or skill credits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Raise {
    /// `xp` on a trained skill, whose next raise costs `cost`.
    Skill { id: u32, xp: u32, cost: u32 },
    /// Train a skill, once the player says yes.
    Train { id: u32, credits: u32, name: String },
    /// `xp` on an attribute or a vital.
    Stat {
        id: u32,
        vital: bool,
        xp: u32,
        cost: u32,
    },
}

/// Seconds left, whole and up.
fn whole(secs: f64) -> i64 {
    pyreal_primitives::num::to_i64_f64(secs.max(0.0).ceil())
}

/// The soonest and the last to end of the effects `these` picks, and how many there are.
fn soonest(g: &GameState, these: impl Fn(&Effect) -> bool) -> Option<(i64, i64, usize)> {
    let mut left: Vec<i64> = g
        .effects
        .iter()
        .filter(|e| these(e))
        .filter_map(|e| e.remaining.map(whole))
        .collect();
    left.sort_unstable();
    Some((*left.first()?, *left.last()?, left.len()))
}

fn buffs(g: &GameState) -> String {
    let lasts = |id: u32| {
        g.spell_table
            .as_ref()
            .and_then(|t| t.spells.get(&id)?.duration)
            .map_or(0.0, |(secs, _, _)| secs)
    };
    soonest(g, |e| {
        !e.harmful
            && lasts(e.spell) > BUFF
            && !groups::is_beer(e.spell)
            && !groups::is_not_buff(e.spell)
    })
    .map_or_else(
        || "-".into(),
        |(first, _, n)| format!("{} ({n})", time::clock(first)),
    )
}

fn group(g: &GameState, of: fn(u32) -> bool, counted: bool) -> String {
    match soonest(g, |e| of(e.spell)) {
        None => "-".into(),
        Some((first, _, n)) if counted => format!("{} ({n})", time::clock(first)),
        Some((first, ..)) => time::clock(first),
    }
}

/// One spell's time left: "on" for one that doesn't end.
pub(super) fn one(g: &GameState, spell: u32) -> String {
    let mut of = g.effects.iter().filter(|e| e.spell == spell).peekable();
    if of.peek().is_none() {
        return "-".into();
    }
    of.filter_map(|e| e.remaining.map(whole))
        .min()
        .map_or_else(|| "on".into(), time::clock)
}

fn rares(g: &GameState) -> String {
    soonest(g, |e| groups::is_rare(e.spell)).map_or_else(
        || "-".into(),
        |(first, last, n)| {
            let wait = RARE_WAITS - (RARE_LASTS - last);
            let wait = if wait > 0 {
                format!(" {wait}s")
            } else {
                String::new()
            };
            format!("{} ({n}){wait}", time::clock(first))
        },
    )
}

/// A trained skill's value; Cloaked in Skill adds to it unseen by the game's own number.
fn skill(g: &GameState, id: u32) -> Option<u32> {
    let cloaked = g.effects.iter().any(|e| e.spell == CLOAKED_IN_SKILL);
    g.skills
        .iter()
        .find(|s| s.id == id && s.training >= 2)
        .map(|s| s.value + if cloaked { 20 } else { 0 })
}

fn skill_text(g: &GameState, id: u32) -> String {
    skill(g, id).map_or_else(|| "-".into(), |v| v.to_string())
}

/// Lockpick with the picks Viridian Rise takes at that skill.
fn lockpick(g: &GameState) -> String {
    let Some(v) = skill(g, LOCKPICK) else {
        return "-".into();
    };
    let (a, b) = match v {
        575.. => (3, 10),
        570.. => (4, 11),
        565.. => (5, 12),
        550.. => (6, 13),
        525.. => (6, 14),
        500.. => (7, 15),
        _ => return v.to_string(),
    };
    format!("{v} (VR {a}/{b})")
}

fn number(n: u64) -> String {
    time::number(i64::try_from(n).unwrap_or(i64::MAX))
}

/// "1,234 (5,678/h)".
fn rate(n: u64, per_hour: Option<f64>) -> String {
    let per = per_hour.map_or_else(
        || "0".into(),
        |r| time::number(pyreal_primitives::num::to_i64_f64(r.max(0.0).round())),
    );
    format!("{} ({per}/h)", number(n))
}

impl Page<'_, '_, '_, '_> {
    pub fn character(&mut self) {
        let g = self.g;
        let t = self.t();
        self.section(&g.name);
        self.fields(&[
            ("Level", g.level.to_string()),
            ("Total experience", number(g.total_xp)),
        ]);
        self.level_bar();
        let luminance = if g.luminance.1 > 0 {
            format!(
                "{} / {}",
                time::number(g.luminance.0),
                time::number(g.luminance.1)
            )
        } else {
            "not unlocked".into()
        };
        let mut pairs = vec![
            ("Unassigned XP", number(g.unassigned_xp)),
            ("Skill credits", g.skill_credits.to_string()),
            ("Luminance", luminance),
            ("Deaths", g.deaths.unwrap_or(0).to_string()),
        ];
        let vitae = g.vitae.map_or(0, |v| {
            pyreal_primitives::num::to_i32(((1.0 - v).max(0.0) * 100.0).round())
        });
        let enlightened = g
            .character_info
            .as_ref()
            .and_then(|i| i.enlightenment)
            .unwrap_or(0);
        if enlightened > 0 || vitae > 0 {
            pairs.push(("Enlightenment", enlightened.to_string()));
            let vitae = if vitae > 0 {
                format!("{vitae}%")
            } else {
                "none".into()
            };
            pairs.push(("Vitae", vitae));
        }
        self.fields(&pairs);

        self.section("Status");
        self.fields(&[
            ("Buffs", buffs(g)),
            ("House", group(g, groups::is_house, true)),
            ("Beers", group(g, groups::is_beer, false)),
            ("Pages", group(g, groups::is_page, false)),
            ("Rares", rares(g)),
            ("Cloaked", one(g, CLOAKED_IN_SKILL)),
            ("Destruction", one(g, SURGE_OF_DESTRUCTION)),
            ("Protection", one(g, SURGE_OF_PROTECTION)),
            ("Regen", one(g, SURGE_OF_REGENERATION)),
            ("Lockpick", lockpick(g)),
            ("Life", skill_text(g, LIFE_MAGIC)),
            ("Melee D", skill_text(g, MELEE_DEFENSE)),
            ("Summoning", skill_text(g, SUMMONING)),
        ]);

        self.section("Session");
        self.session();

        let mut list: Vec<&Effect> = g.effects.iter().collect();
        list.sort_by_key(|e| e.remaining.map_or(i64::MAX, whole));
        let name = format!("Buffs and debuffs ({})", list.len());
        if self.fold("buffs", &name, true) {
            if list.is_empty() {
                self.line(t.dim, "None.");
            }
            let at = self.columns(&[Column("", 0.0), Column("", 90.0)]);
            for (i, e) in list.iter().enumerate() {
                let name = format!("effect {}", e.layered);
                if let Some((y, _)) = self.table_row(&name, i, false) {
                    let color = if e.harmful { fixed::HP_TEXT } else { t.text };
                    self.cell(&at[0], y, color, &e.name);
                    let left = e
                        .remaining
                        .map_or_else(|| "-".into(), |s| time::clock(whole(s)));
                    self.cell(&at[1], y, t.text, &left);
                }
            }
        }
    }

    /// How far the character is into its level.
    fn level_bar(&mut self) {
        let g = self.g;
        match (g.xp_this, g.xp_next) {
            (Some(into), Some(span)) if !g.xp_capped && span > 0 => {
                #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
                // LINT-OK: a share of a bar.
                let share = (into as f64 / span as f64) as f32;
                let left = number(span.saturating_sub(into));
                self.bar(share, &format!("{left} to level {}", g.level + 1), "");
            }
            _ => self.bar(1.0, "Maximum level", ""),
        }
    }

    fn session(&mut self) {
        let t = self.t();
        let Some(r) = self.o.pages.rates.clone() else {
            self.line(t.dim, "This server has turned the session's numbers off.");
            return;
        };
        let so_far = time::clock(whole(r.elapsed));
        self.line(
            t.dim,
            &format!("{so_far} so far, as the Experience Tracker counts it."),
        );
        let Rates {
            xp,
            xp_per_hour,
            luminance,
            luminance_per_hour,
            kills,
            kills_per_hour,
            luminance_recent,
            ..
        } = r;
        self.fields(&[
            ("XP", rate(xp, xp_per_hour)),
            ("Luminance", rate(luminance, luminance_per_hour)),
            ("Kills", rate(kills.into(), kills_per_hour)),
            ("Lum, 5 min", number(luminance_recent)),
        ]);
    }

    /// `+1` and `+10` in `at`: how many to raise by and what they cost.
    fn raise_keys(
        &mut self,
        name: &str,
        (at, y): (&Rect, f32),
        cost: u32,
        ten: (u32, u32),
    ) -> Option<u32> {
        if cost == 0 {
            return None;
        }
        let mut chosen = None;
        let (w, gap) = (self.u(30.0), self.u(4.0));
        for (i, (cost, n)) in [(cost, 1), ten].into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: 0 or 1.
            let r = Rect::new(at.x + (w + gap) * i as f32, y + 1.0, w, at.h - 2.0);
            if n == 0 || i == 1 && n == 1 {
                continue;
            }
            let able = u64::from(cost) <= self.g.unassigned_xp;
            let look = if able {
                Look::Plain
            } else {
                Look::Off("You don't have the unassigned experience.")
            };
            let label = format!("+{n}");
            let tip = format!(
                "Raises {name} by {n} for {} experience.",
                number(cost.into())
            );
            let key = format!("raise {name} {label}");
            if pyreal_rynthai_panel::flat::key_tip(&mut self.ui, &key, r, &label, look, &tip) {
                chosen = Some(cost);
            }
        }
        chosen
    }

    fn spendable(&mut self) {
        let t = self.t();
        let says = format!(
            "{} unassigned experience, {} skill credits",
            number(self.g.unassigned_xp),
            self.g.skill_credits
        );
        self.line(t.text, &says);
        self.gap(4.0);
    }

    pub fn skills(&mut self) {
        let g = self.g;
        let t = self.t();
        self.spendable();
        let columns = [
            Column("Skill", 0.0),
            Column("Value", 60.0),
            Column("Next", 110.0),
            Column("", 76.0),
        ];
        let at = self.columns(&columns);
        for (class, name) in [(3, "Specialized"), (2, "Trained"), (1, "Untrained")] {
            let mut of: Vec<_> = g
                .skills
                .iter()
                .filter(|s| s.training.clamp(1, 3) == class)
                .collect();
            if of.is_empty() {
                continue;
            }
            of.sort_by(|a, b| a.name.cmp(&b.name));
            self.section(name);
            self.table_head(&columns, &at);
            for (i, s) in of.into_iter().enumerate() {
                let Some(y) = self.keyed_row(i, false) else {
                    continue;
                };
                self.cell(&at[0], y, t.text, &s.name);
                let color = match s.modifiers.colour() {
                    1 => fixed::ST_TEXT,
                    2 => fixed::HP_TEXT,
                    _ => t.text,
                };
                self.cell(&at[1], y, color, &s.value.to_string());
                if class > 1 {
                    if s.cost > 0 {
                        self.cell(&at[2], y, t.dim, &number(s.cost.into()));
                    }
                    let ten = (s.cost_10, s.count_10);
                    if let Some(xp) = self.raise_keys(&s.name, (&at[3], y), s.cost, ten) {
                        self.raise = Some(Raise::Skill {
                            id: s.id,
                            xp,
                            cost: s.cost,
                        });
                    }
                } else if s.cost > 0 {
                    self.cell(&at[2], y, t.dim, &format!("{} credits", s.cost));
                    let r = Rect::new(at[3].x, y + 1.0, self.u(64.0), at[3].h - 2.0);
                    let look = if i64::from(s.cost) <= g.skill_credits {
                        Look::Plain
                    } else {
                        Look::Off("You don't have the skill credits.")
                    };
                    let key = format!("train {}", s.name);
                    if pyreal_rynthai_panel::flat::key(&mut self.ui, &key, r, "Train", look) {
                        self.raise = Some(Raise::Train {
                            id: s.id,
                            credits: s.cost,
                            name: s.name.clone(),
                        });
                    }
                }
                let lines = s.modifiers.lines();
                let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
                self.row_tip(y, &s.name, &lines);
            }
        }
    }

    pub fn attributes(&mut self) {
        let g = self.g;
        let t = self.t();
        self.spendable();
        let columns = [
            Column("Name", 0.0),
            Column("Value", 100.0),
            Column("Next", 110.0),
            Column("", 76.0),
        ];
        let at = self.columns(&columns);
        for (vital, name) in [(false, "Attributes"), (true, "Vitals")] {
            self.section(name);
            self.table_head(&columns, &at);
            let of = g.stats.iter().filter(|s| s.vital == vital);
            for (i, s) in of.enumerate() {
                let Some(y) = self.keyed_row(i, false) else {
                    continue;
                };
                self.cell(&at[0], y, t.text, &s.name);
                self.cell(&at[1], y, t.text, &s.shown);
                if s.cost > 0 {
                    self.cell(&at[2], y, t.dim, &number(s.cost.into()));
                }
                let ten = (s.cost_10, s.count_10);
                if let Some(xp) = self.raise_keys(&s.name, (&at[3], y), s.cost, ten) {
                    self.raise = Some(Raise::Stat {
                        id: s.wire,
                        vital,
                        xp,
                        cost: s.cost,
                    });
                }
                let lines = s.modifiers.lines();
                let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
                self.row_tip(y, &s.name, &lines);
            }
        }
    }

    /// What comes next: the level, the skill credits, and when at the session's rate.
    pub fn progress(&mut self) {
        let g = self.g;
        let t = self.t();
        self.section("Level");
        self.level_bar();
        let r = self.o.pages.rates.clone();
        let at_rate = |secs: Option<f64>| {
            secs.map_or_else(
                || "not known yet".into(),
                |s| format!("{} at this session's rate", time::friendly(whole(s))),
            )
        };
        if !g.xp_capped {
            let when = at_rate(r.as_ref().and_then(|r| r.level_in));
            self.field("Next level", t.text, &when);
        }
        match g.next_skill_credit {
            NextSkillCredit::At { level, credits } => {
                let says = format!("{credits} at level {level}");
                self.field("Skill credits", t.text, &says);
                let total = usize::try_from(level)
                    .ok()
                    .and_then(|l| g.level_totals.get(l));
                if let Some(total) = total {
                    let left = total.saturating_sub(g.total_xp);
                    let hour = r.as_ref().and_then(|r| r.xp_per_hour).filter(|h| *h > 0.0);
                    #[allow(clippy::cast_precision_loss)] // LINT-OK: a time in words.
                    let when = at_rate(hour.map(|h| left as f64 / h * 3600.0));
                    self.field(
                        "",
                        t.dim,
                        &format!("{} experience to go, {when}", number(left)),
                    );
                }
            }
            NextSkillCredit::None => {
                self.field("Skill credits", t.text, "no later level gives any")
            }
            NextSkillCredit::Unknown => {}
        }
        if g.luminance.1 > 0 {
            self.section("Luminance");
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            // LINT-OK: a share of a bar.
            let share = (g.luminance.0 as f64 / g.luminance.1 as f64) as f32;
            let says = format!(
                "{} of {}",
                time::number(g.luminance.0),
                time::number(g.luminance.1)
            );
            self.bar(share, &says, "");
        }
        self.section("Session");
        self.session();
    }
}
