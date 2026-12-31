//! What multiplies a character's experience (`/bonus`), the bonuses and community goals running
//! on the server (`/bonuses`), and the quest bonus count and list (`/qb`, `/qb list`).

use std::sync::LazyLock;

use regex::Regex;

use super::{commas, left, number, re, ENLIGHTENMENT, TOGETHER};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::servers::asks::Want;
use crate::ui::panels::servers::shell::{bar_room, View};
use crate::ui::quiet::ServerAsk;

/// Reads the character's multipliers.
pub static ASK: ServerAsk = ServerAsk {
    key: "bonus",
    reads: "Reading your experience bonus",
    commands: &["/bonus"],
    aliases: &[],
    give_up: 10.0,
    rest: 5.0,
    answers: |text, _, _| match read(text)? {
        Said::Part(..) | Said::Total(_) => Some(false),
        Said::Weapon(_) => Some(true),
        _ => None,
    },
};

/// Reads the bonuses and community goals running on the server.
pub static RUNNING_ASK: ServerAsk = ServerAsk {
    key: "bonuses",
    reads: "Reading what is running now",
    commands: &["/bonuses"],
    aliases: &[],
    give_up: 10.0,
    rest: 5.0,
    answers: |text, _, _| match read(text)? {
        Said::NoneRunning | Said::Running(_) | Said::Cap(_) | Said::Goal(_) => Some(false),
        _ => None,
    },
};

/// Reads how many quests count.
pub static QUESTS_ASK: ServerAsk = ServerAsk {
    key: "qb",
    reads: "Reading your quest bonus",
    commands: &["/qb"],
    aliases: &[],
    give_up: 10.0,
    rest: 5.0,
    answers: |text, _, _| matches!(read(text)?, Said::Quests(_)).then_some(true),
};

/// Lists the quests that count. The server answers it once a minute.
pub static QUEST_LIST_ASK: ServerAsk = ServerAsk {
    key: "qb-list",
    reads: "Listing your bonus quests",
    commands: &["/qb list"],
    aliases: &[],
    give_up: 20.0,
    rest: 60.0,
    answers: |text, _, so_far| match read(text) {
        Some(Said::Quests(_) | Said::DoneQuests | Said::OpenQuests) => Some(false),
        Some(Said::ListWait(_)) => Some(true),
        Some(_) => None,
        None => {
            let listing = so_far.iter().take(2).any(|l| begins_list(l));
            (listing && is_quest(text.trim())).then_some(false)
        }
    },
};

/// Whether `line` begins the list of quests.
#[must_use]
pub fn begins_list(line: &str) -> bool {
    line.trim() == DONE_QUESTS
}

/// Whether `text` can be a quest's name in the list. The server's names are single words.
fn is_quest(text: &str) -> bool {
    !text.is_empty() && !text.contains(char::is_whitespace)
}

static PART: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^\[BONUS\] Your XP multiplier from (Quests|Equipment|Enlightenment) is: x([\d,.]+)$")
});
static TOTAL: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\[BONUS\] Your Total XP multiplier is: x([\d,.]+)$"));
static WEAPON: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^\[BONUS\] Your kill XP multiplier from weapon traits is: x([\d,.]+) \(on top of the total, kill XP only\)$",
    )
});
static RUNNING: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(.+): (.+) - ends in ((?:\d+d )?(?:\d+h ?)?(?:\d+m)?)\.$"));
static CAP: LazyLock<Regex> = LazyLock::new(|| re(r"^Bonuses stack up to x([\d.]+) in total\.$"));
static GOAL: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Community goal (.+?): ([\d,]+) / ([\d,]+) - (.+)$"));
static QUESTS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Your current quest bonus count: ([\d,]+)$"));
static LIST_WAIT: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\[QB\] This command may only be run once every ([\d.]+) seconds\.$"));

const NONE: &str = "No bonuses are running right now.";
const DONE_QUESTS: &str = "Your completed quest bonus list:";
const OPEN_QUESTS: &str = "Your incomplete quest bonus list:";

/// A character's experience multipliers, as the server works them out.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Multipliers {
    pub quests: Option<f64>,
    pub equipment: Option<f64>,
    pub enlightenment: Option<f64>,
    pub total: Option<f64>,
    /// From the weapon's traits, on top of the total and for kills only.
    pub weapon: Option<f64>,
}

/// A bonus running on the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub name: String,
    /// What it raises: "Kill luminance (T11+) x2, Shiny spawn chance x3".
    pub what: String,
    /// How long it had left when the server said so, in seconds.
    pub left: u32,
}

impl Running {
    /// How long it has left, `ago` seconds after it was read.
    #[must_use]
    pub fn left_after(&self, ago: f64) -> f64 {
        (f64::from(self.left) - ago).max(0.0)
    }
}

/// Something the whole server is collecting for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Goal {
    pub name: String,
    pub have: i64,
    pub want: i64,
    /// What it asks for and gives, in the server's words.
    pub text: String,
}

/// The quests that count for the bonus, by the server's own names for them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestList {
    pub done: Vec<String>,
    pub open: Vec<String>,
}

/// What a line says.
#[derive(Debug, Clone, PartialEq)]
enum Said {
    Part(String, f64),
    Total(f64),
    Weapon(f64),
    Running(Running),
    Cap(f64),
    NoneRunning,
    Goal(Goal),
    Quests(i64),
    DoneQuests,
    OpenQuests,
    ListWait(f64),
}

/// `2d 5h`, `3h 4m` or `12m` in seconds.
fn span(text: &str) -> Option<u32> {
    let mut all = 0u32;
    for word in text.split_whitespace() {
        let each = match word.chars().last()? {
            'd' => 86_400,
            'h' => 3_600,
            'm' => 60,
            _ => return None,
        };
        let n: u32 = word[..word.len() - 1].parse().ok()?;
        all = all.checked_add(n.checked_mul(each)?)?;
    }
    (all > 0).then_some(all)
}

fn times(text: &str) -> Option<f64> {
    text.replace(',', "").parse().ok()
}

fn read(line: &str) -> Option<Said> {
    let line = line.trim();
    match line {
        NONE => return Some(Said::NoneRunning),
        DONE_QUESTS => return Some(Said::DoneQuests),
        OPEN_QUESTS => return Some(Said::OpenQuests),
        _ => {}
    }
    if let Some(c) = PART.captures(line) {
        return Some(Said::Part(c[1].to_owned(), times(&c[2])?));
    }
    if let Some(c) = TOTAL.captures(line) {
        return Some(Said::Total(times(&c[1])?));
    }
    if let Some(c) = WEAPON.captures(line) {
        return Some(Said::Weapon(times(&c[1])?));
    }
    if let Some(c) = QUESTS.captures(line) {
        return Some(Said::Quests(number(&c[1])?));
    }
    if let Some(c) = LIST_WAIT.captures(line) {
        return Some(Said::ListWait(times(&c[1])?));
    }
    if let Some(c) = CAP.captures(line) {
        return Some(Said::Cap(times(&c[1])?));
    }
    if let Some(c) = GOAL.captures(line) {
        return Some(Said::Goal(Goal {
            name: c[1].to_owned(),
            have: number(&c[2])?,
            want: number(&c[3])?,
            text: c[4].to_owned(),
        }));
    }
    let c = RUNNING.captures(line)?;
    Some(Said::Running(Running {
        name: c[1].to_owned(),
        what: c[2].to_owned(),
        left: span(&c[3])?,
    }))
}

/// The bonuses as last heard.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bonuses {
    pub multipliers: Multipliers,
    pub multipliers_at: Option<f64>,
    pub running: Vec<Running>,
    pub goals: Vec<Goal>,
    /// The most the running bonuses multiply by together.
    pub cap: Option<f64>,
    pub running_at: Option<f64>,
    /// When the last line about them came, for telling one answer from the next.
    running_heard: f64,
    pub quests: Option<i64>,
    pub list: QuestList,
    pub list_at: Option<f64>,
    /// When the server answers `/qb list` again.
    list_ready_at: f64,
    /// Which half of the list its next names go to, and when its last line came.
    listing: Option<(bool, f64)>,
    page: PageState,
    /// List Quests' place this frame, for tests.
    pub list_button: Option<Rect>,
}

/// What the player has the page set to.
#[derive(Debug, Clone, Default, PartialEq)]
struct PageState {
    /// The quests done are listed, not those to do.
    done: bool,
    filter: String,
    running: f32,
    quests: f32,
}

impl Bonuses {
    /// Reads a line; whether it was about bonuses.
    pub fn hear(&mut self, line: &str, now: f64) -> bool {
        let Some(said) = read(line) else {
            return self.quest_name(line, now);
        };
        match said {
            Said::Part(from, x) => {
                let m = &mut self.multipliers;
                match from.as_str() {
                    // The first of its lines; the weapon's is only there with one that has a trait.
                    "Quests" => {
                        *m = Multipliers {
                            quests: Some(x),
                            ..Multipliers::default()
                        }
                    }
                    "Equipment" => m.equipment = Some(x),
                    _ => m.enlightenment = Some(x),
                }
                self.multipliers_at = Some(now);
            }
            Said::Total(x) => {
                self.multipliers.total = Some(x);
                self.multipliers_at = Some(now);
            }
            Said::Weapon(x) => self.multipliers.weapon = Some(x),
            Said::NoneRunning => self.about_running(now),
            Said::Running(r) => {
                self.about_running(now);
                self.running
                    .retain(|o| (&o.name, &o.what) != (&r.name, &r.what));
                self.running.push(r);
            }
            Said::Cap(x) => {
                self.about_running(now);
                self.cap = Some(x);
            }
            Said::Goal(g) => {
                self.about_running(now);
                self.goals.retain(|o| o.name != g.name);
                self.goals.push(g);
            }
            Said::Quests(n) => self.quests = Some(n),
            Said::DoneQuests => {
                self.list = QuestList::default();
                self.list_at = Some(now);
                self.listing = Some((true, now));
            }
            Said::OpenQuests => {
                self.list.open.clear();
                self.listing = Some((false, now));
            }
            Said::ListWait(s) => self.list_ready_at = now + s,
        }
        true
    }

    /// Starts the running bonuses afresh for the first line of an answer.
    fn about_running(&mut self, now: f64) {
        if self.running_at.is_none() || now - self.running_heard > TOGETHER {
            self.running.clear();
            self.goals.clear();
            self.cap = None;
            self.running_at = Some(now);
        }
        self.running_heard = now;
    }

    /// A quest's name while the list comes in.
    fn quest_name(&mut self, line: &str, now: f64) -> bool {
        let Some((done, last)) = self.listing else {
            return false;
        };
        if now - last > TOGETHER {
            self.listing = None;
            return false;
        }
        let name = line.trim();
        if !is_quest(name) {
            return false;
        }
        let half = if done {
            &mut self.list.done
        } else {
            &mut self.list.open
        };
        half.push(name.to_owned());
        self.listing = Some((done, now));
        true
    }
}

const FILTER_FIELD: u32 = 0x0D58_0101;
const ROW: f32 = 21.0;

/// A row of the Experience table: its name, what the player has for it, and the multiplier.
type Part = (&'static str, String, Option<f64>);

/// A multiplier as the server writes one.
#[must_use]
pub fn times_said(x: f64) -> String {
    format!("x{x:.2}")
}

impl Bonuses {
    /// The Experience table's rows, the total last, for a character of `enlightenments`.
    fn parts(&self, enlightenments: i64) -> Vec<Part> {
        let m = &self.multipliers;
        let many = |n: i64, what: &str| {
            let end = if n == 1 { "" } else { "s" };
            format!("{} {what}{end}", commas(n))
        };
        let quests = self
            .quests
            .map_or_else(String::new, |n| format!("{} done", many(n, "quest")));
        let mut rows = vec![
            ("Quests", quests, m.quests),
            ("Equipment", String::new(), m.equipment),
            (
                "Enlightenment",
                many(enlightenments, "enlightenment"),
                m.enlightenment,
            ),
            ("Total", String::new(), m.total),
        ];
        if m.weapon.is_some() {
            let what = "On top of the total, for kills only".to_owned();
            rows.push(("Weapon", what, m.weapon));
        }
        rows
    }

    /// What runs now, then the goals: each one's name, what it does and how it stands.
    #[must_use]
    pub fn now_running(&self, now: f64) -> Vec<(String, String, String)> {
        let ago = self.running_at.map_or(0.0, |at| now - at);
        let bonuses = self.running.iter().map(|b| {
            let time = format!("ends in {}", left(b.left_after(ago)));
            (b.name.clone(), b.what.clone(), time)
        });
        let goals = self.goals.iter().map(|g| {
            let stands = format!("{} of {}", commas(g.have), commas(g.want));
            (
                g.name.clone(),
                format!("Community goal: {}", g.text),
                stands,
            )
        });
        bonuses.chain(goals).collect()
    }

    /// Draws the page in `r`.
    pub fn draw(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let r = v.title("menu.character", "Experience", r);
        let y = self.experience(v, r) + 10.0 * k;
        v.titled(r.x, y, "icon.hourglass", "Running Now");
        if let Some(cap) = self.cap.filter(|_| self.running.len() > 1) {
            let line = Rect::new(r.x, y, r.w, 18.0 * k);
            let says = format!("Bonuses stack up to {}", times_said(cap));
            v.p.text_in(&v.st.small, line, Align::Right, &says);
        }
        let y = self.running(v, Rect::new(r.x, y + 24.0 * k, r.w, r.h)) + 10.0 * k;
        self.quests(v, Rect::new(r.x, y, r.w, r.bottom() - y));
    }

    /// The multipliers from `r`'s top; where they end.
    fn experience(&self, v: &mut View<'_, '_, '_>, r: Rect) -> f32 {
        let k = v.k();
        let st = v.st;
        let row_h = ROW * k;
        let enlightenments = v.state.own_properties.ints.get(&ENLIGHTENMENT);
        let rows = self.parts(enlightenments.copied().unwrap_or(0).into());
        #[allow(clippy::cast_precision_loss)]
        let well = Rect::new(r.x, r.y, r.w, row_h * (rows.len() + 1) as f32 + 10.0 * k);
        kit::well(v.p, well);
        if v.unread((&ASK, 0), well) {
            return well.bottom();
        }
        let line = |y: f32| Rect::new(well.x + 10.0 * k, y, well.w - 20.0 * k, row_h);
        let what = |y: f32| Rect::new(well.x + well.w * 0.36, y, well.w * 0.46, row_h);
        let mut y = well.y + 5.0 * k;
        v.p.text_in(&st.small, line(y), Align::Left, "From");
        v.p.text_in(&st.small, what(y), Align::Left, "What You Have");
        v.p.text_in(&st.small, line(y), Align::Right, "Multiplier");
        for (name, have, x) in &rows {
            y += row_h;
            if *name == "Total" {
                let band = Rect::new(well.x + 4.0 * k, y, well.w - 8.0 * k, row_h);
                v.p.fill(band, 0x40C8_A862);
            }
            v.p.text_in(&st.text, line(y), Align::Left, name);
            v.cut(&st.dim, what(y), Align::Left, have);
            let says = x.map_or_else(String::new, times_said);
            v.p.text_in(&st.text, line(y), Align::Right, &says);
        }
        well.bottom()
    }

    /// What runs now from `r`'s top; where it ends.
    fn running(&mut self, v: &mut View<'_, '_, '_>, r: Rect) -> f32 {
        let k = v.k();
        let st = v.st;
        let row_h = ROW * k;
        let rows = self.now_running(v.now());
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows.len() as f32;
        // Four at most are in view, and the rest scroll.
        let h = content.clamp(row_h, 4.0 * row_h);
        let well = Rect::new(r.x, r.y, r.w, h + 10.0 * k);
        kit::well(v.p, well);
        if v.unread((&RUNNING_ASK, 0), well) {
            return well.bottom();
        }
        if rows.is_empty() {
            v.p.text_in(&st.dim, well, Align::Centre, NONE);
            return well.bottom();
        }
        let area = Rect::new(well.x + 6.0 * k, well.y + 5.0 * k, well.w - 12.0 * k, h);
        let offset = kit::scroll(v.p, v.ctx, area, content, &mut self.page.running);
        let w = area.w - bar_room(v.p, area, content) - 8.0 * k;
        let x = area.x + 4.0 * k;
        v.p.list.push_clip(area);
        let mut y = area.y - offset;
        for (name, what, stands) in &rows {
            if y + row_h > area.y && y < area.bottom() {
                let at = Rect::new(x, y, w * 0.26, row_h);
                v.cut(&st.text, at, Align::Left, name);
                let at = Rect::new(x + w * 0.28, y, w * 0.5, row_h);
                v.cut(&st.dim, at, Align::Left, what);
                let at = Rect::new(x + w * 0.8, y, w * 0.2, row_h);
                v.cut(&st.text, at, Align::Right, stands);
            }
            y += row_h;
        }
        v.p.list.pop_clip();
        well.bottom()
    }

    /// The bonus quests with their filter and List Quests.
    fn quests(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        let now = v.now();
        v.titled(r.x, r.y + 3.0 * k, "icon.scroll", "Bonus Quests");
        let want = Want::new(&QUEST_LIST_ASK);
        let key = want.key();
        let wait = v.asks.wait(key, now).max(self.list_ready_at - now);
        let label = if wait > 0.0 {
            format!("Wait {:.0}s", wait.ceil())
        } else {
            "List Quests".to_owned()
        };
        let b = Rect::new(r.right() - 104.0 * k, r.y, 104.0 * k, 24.0 * k);
        self.list_button = Some(b);
        if kit::button(v.p, v.ctx, b, &label, wait <= 0.0 && !v.asks.reading(key)) {
            v.want(want);
        }
        let well = Rect::new(r.x, r.y + 30.0 * k, r.w, r.h - 30.0 * k);
        kit::well(v.p, well);
        if v.asks.read_at(key).is_none() {
            if v.asks.state(key) == crate::ui::panels::servers::asks::Reading::None {
                let says = "Select List Quests to see which quests still add to your bonus.";
                v.p.text_in(&st.dim, well, Align::Centre, says);
            } else {
                v.unread(key, well);
            }
            return;
        }
        let x = r.x + 130.0 * k;
        let names = [
            format!("To Do {}", commas(self.list.open.len() as i64)),
            format!("Done {}", commas(self.list.done.len() as i64)),
        ];
        let names = names.each_ref().map(String::as_str);
        let radios = Rect::new(x, r.y + k, 230.0 * k, 22.0 * k);
        let at = Some(usize::from(self.page.done));
        if let Some(i) = kit::radios(v.p, v.ctx, radios, &names, at) {
            self.page.done = i == 1;
            self.page.quests = 0.0;
        }
        let from = radios.right() + 8.0 * k;
        let filter = Rect::new(from, r.y, (b.x - 10.0 * k - from).min(240.0 * k), 24.0 * k);
        let text = &mut self.page.filter;
        kit::filter_box(v.p, v.ctx, filter, text, v.typing, FILTER_FIELD, "Filter");
        let half = if self.page.done {
            &self.list.done
        } else {
            &self.list.open
        };
        let shown = matching(half, &self.page.filter);
        let row_h = ROW * k;
        let area = Rect::new(
            well.x + 6.0 * k,
            well.y + 5.0 * k,
            well.w - 12.0 * k,
            well.h - 10.0 * k,
        );
        if shown.is_empty() {
            let says = if half.is_empty() {
                "No quests here."
            } else {
                "No quest matches the filter."
            };
            v.p.text_in(&st.dim, area, Align::Centre, says);
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * shown.len() as f32;
        let offset = kit::scroll(v.p, v.ctx, area, content, &mut self.page.quests);
        let w = area.w - bar_room(v.p, area, content);
        v.p.list.push_clip(area);
        #[allow(clippy::cast_precision_loss)]
        for (i, name) in shown.iter().enumerate() {
            let y = area.y - offset + row_h * i as f32;
            if y + row_h > area.y && y < area.bottom() {
                if i % 2 == 0 {
                    v.p.fill(Rect::new(area.x, y, w, row_h), 0x10FF_FFFF);
                }
                let at = Rect::new(area.x + 4.0 * k, y, w - 8.0 * k, row_h);
                v.cut(&st.text, at, Align::Left, name);
            }
        }
        v.p.list.pop_clip();
    }
}

/// The names with `filter` in them, whatever their case.
fn matching<'a>(names: &'a [String], filter: &str) -> Vec<&'a str> {
    let filter = filter.trim().to_lowercase();
    let has = |n: &&'a str| filter.is_empty() || n.to_lowercase().contains(&filter);
    names.iter().map(String::as_str).filter(has).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hear(b: &mut Bonuses, lines: &[&str], now: f64) {
        for l in lines {
            assert!(b.hear(l, now), "{l}");
        }
    }

    #[test]
    fn the_multipliers_are_read() {
        let mut b = Bonuses::default();
        let lines = [
            "[BONUS] Your XP multiplier from Quests is: x1.45",
            "[BONUS] Your XP multiplier from Equipment is: x1.10",
            "[BONUS] Your XP multiplier from Enlightenment is: x2.00",
            "[BONUS] Your Total XP multiplier is: x3.19",
            "[BONUS] Your kill XP multiplier from weapon traits is: x1.25 (on top of the total, kill XP only)",
        ];
        hear(&mut b, &lines, 4.0);
        assert_eq!(b.multipliers.total, Some(3.19));
        assert_eq!(b.multipliers.weapon, Some(1.25));
        assert_eq!(b.multipliers_at, Some(4.0));
        // The weapon put away, its line is gone from the next answer.
        hear(&mut b, &lines[..4], 90.0);
        assert_eq!(b.multipliers.weapon, None);
        assert_eq!(b.multipliers.enlightenment, Some(2.0));
        assert_eq!((ASK.answers)(lines[3], 0, &[]), Some(false));
        assert_eq!((ASK.answers)(lines[4], 0, &[]), Some(true));
        assert_eq!((QUESTS_ASK.answers)(lines[0], 0, &[]), None);
        let says: Vec<_> = b.parts(1).into_iter().map(|p| p.1).collect();
        assert_eq!(says, ["", "", "1 enlightenment", ""]);
    }

    #[test]
    fn the_running_bonuses_and_goals_are_read() {
        let mut b = Bonuses::default();
        hear(
            &mut b,
            &[
                "Lum Week: Kill luminance (T11+) x2, Shiny spawn chance x3 - ends in 2d 5h.",
                "Event: the Hunt: Bounty kills x1.5 - ends in 12m.",
                "Bonuses stack up to x4 in total.",
                "Community goal Rebuild the Bridge: 12,500 / 50,000 - bring Oak Planks to the Mason.",
            ],
            10.0,
        );
        assert_eq!(b.running.len(), 2);
        assert_eq!(b.running[0].name, "Lum Week");
        assert_eq!(b.running[0].left, 2 * 86_400 + 5 * 3_600);
        assert!((b.running[1].left_after(60.0) - 660.0).abs() < 1e-9);
        assert_eq!(b.running[1].name, "Event: the Hunt");
        assert_eq!(b.cap, Some(4.0));
        assert_eq!((b.goals[0].have, b.goals[0].want), (12_500, 50_000));
        let rows = b.now_running(130.0);
        assert_eq!(rows[1].2, "ends in 10m");
        assert_eq!(rows[2].1, "Community goal: bring Oak Planks to the Mason.");
        assert_eq!(rows[2].2, "12,500 of 50,000");
        // Asked again at once, nothing is listed twice.
        hear(
            &mut b,
            &["Event: the Hunt: Bounty kills x1.5 - ends in 11m."],
            11.0,
        );
        assert_eq!((b.running.len(), b.running[1].left), (2, 660));
        hear(&mut b, &["No bonuses are running right now."], 100.0);
        assert!(b.running.is_empty() && b.goals.is_empty() && b.cap.is_none());
    }

    #[test]
    fn the_quest_count_and_list_are_read() {
        let mut b = Bonuses::default();
        hear(
            &mut b,
            &[
                "Your current quest bonus count: 1,204",
                "Your completed quest bonus list:",
                "AerlintheRecall",
                "Gaerlan_Done",
                "Your incomplete quest bonus list:",
                "BlackMarrow",
            ],
            1.0,
        );
        assert_eq!(b.quests, Some(1204));
        assert_eq!(b.list.done, ["AerlintheRecall", "Gaerlan_Done"]);
        assert_eq!(b.list.open, ["BlackMarrow"]);
        assert_eq!(matching(&b.list.done, " done "), ["Gaerlan_Done"]);
        assert!(!b.hear("The Drudge dies.", 1.5));
        assert!(!b.hear("Hello", 30.0), "the list is long over");
        assert!(b.hear(
            "[QB] This command may only be run once every 60 seconds.",
            31.0
        ));
        assert!((b.list_ready_at - 91.0).abs() < f64::EPSILON);
    }

    #[test]
    fn spans_are_the_servers() {
        assert_eq!(span("2d 5h"), Some(190_800));
        assert_eq!(span("3h 4m"), Some(11_040));
        assert_eq!(span("12m"), Some(720));
        assert_eq!(span(""), None);
        assert_eq!(read("Lum Week: x2 - ends in ."), None);
    }

    #[test]
    fn the_quest_list_s_ask_takes_its_names_and_no_chatter() {
        let mut so_far = Vec::new();
        let takes = |text: &str, so_far: &[String]| (QUEST_LIST_ASK.answers)(text, 0, so_far);
        assert_eq!(takes("AerlintheRecall", &so_far), None);
        assert_eq!(takes(DONE_QUESTS, &so_far), Some(false));
        so_far.push(DONE_QUESTS.to_owned());
        assert_eq!(takes("AerlintheRecall", &so_far), Some(false));
        assert_eq!(takes(OPEN_QUESTS, &so_far), Some(false));
        assert_eq!(takes("The Drudge dies.", &so_far), None);
        let wait = "[QB] This command may only be run once every 60 seconds.";
        assert_eq!(takes(wait, &[]), Some(true));
        assert!(!begins_list(wait), "a refusal");
    }
}
