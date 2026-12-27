//! RynthAi's Make kits, ported from `KitPlanner.cs` and `KitRunner.cs`: which kits the pack's
//! ingredients make, the next combine, and a run that makes them one combine at a time, waiting
//! for each result. Auto-Combat runs it (`combat::kitting`), by hand with the run off, or by
//! Make kits when low with it on, on the same rules as Make ammo when low.
//!
//! The recipes are retail's (ACE World Database, recipes 4022 to 4025): Treated Mandrake on
//! Treated Hyssop makes Combined Hyssop and Mandrake at Healing 100, and that on Soft Bandages
//! makes a Plentiful Healing Kit at Healing 200, either way round. A combine uses one of each
//! item whether it works or not. The chance is ACE's `SkillCheck.GetSkillChance` with factor
//! 0.03, which the Craftsman augmentation only raises, so it is the least the server gives.
//!
//! A run stops when the run goes on (by hand) or off (when low), the character leaves peace
//! mode, takes damage or moves 1.5 m, the pack runs out, a combine's chance is under the floor,
//! or the server refuses. It ends with one line: made, failed, lost, and why it stopped.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::combat::fletching::when_low::{StopKind, WhenLow};
use crate::world::Place;

/// The Healing skill, as the skill table numbers it.
pub const HEALING: u32 = 21;
/// The Min chance a new character starts with.
pub const DEFAULT_FLOOR: u32 = 90;
/// Make kits when low starts under this many kits, and makes up to the other.
pub const DEFAULT_BELOW: u32 = 2;
pub const DEFAULT_UP_TO: u32 = 5;
pub const MAX_BELOW: u32 = 50;
pub const MAX_UP_TO: u32 = 100;
/// The feature's name in its lines.
pub const WHEN_LOW: &str = "Make kits when low";

/// A combine's wait for its result, and the longer one while the player answers the dialog.
const STEP_TIMEOUT: Duration = Duration::from_secs(15);
const RETRY_DELAY: Duration = Duration::from_millis(1500);
const STEP_GAP: Duration = Duration::from_millis(600);
/// After the parts went, how long the product has to show before it is a failure.
const PRODUCT_GRACE: Duration = Duration::from_millis(1500);
const MAX_RETRIES: u32 = 3;
/// A result the counts showed before its chat line: that line, when it comes, is the old step's.
const LINE_OWED: Duration = Duration::from_secs(3);
/// Moving more than this from the start stops a run, metres.
pub const MOVE_TOLERANCE: f32 = 1.5;
/// Moving more than this between two ticks is moving, metres.
const MOVE_EPSILON: f32 = 0.15;

/// An item a recipe uses or makes: its weenie class, and its name for a match without one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub wcid: u32,
    pub name: &'static str,
}

/// One combine: `source` used on `target` makes `product`.
#[derive(Debug, PartialEq, Eq)]
pub struct Combine {
    pub label: &'static str,
    pub source: Part,
    pub target: Part,
    pub product: Part,
    pub skill: u32,
    pub difficulty: u32,
    pub success: &'static str,
    pub fail: &'static str,
}

/// A kit and the combines that make it. The last makes the kit, the earlier ones its parts.
#[derive(Debug, PartialEq, Eq)]
pub struct Recipe {
    pub id: &'static str,
    pub name: &'static str,
    pub product: Part,
    pub steps: &'static [Combine],
}

impl Recipe {
    #[must_use]
    pub fn last(&self) -> &'static Combine {
        &self.steps[self.steps.len() - 1]
    }

    /// The combine that makes `part`, none for an ingredient carried.
    #[must_use]
    pub fn producer(&self, part: Part) -> Option<&'static Combine> {
        self.steps.iter().find(|s| s.product.wcid == part.wcid)
    }

    /// The items carried for it, not made by an earlier step, in step order.
    #[must_use]
    pub fn ingredients(&self) -> Vec<Part> {
        let mut out: Vec<Part> = Vec::new();
        for s in self.steps {
            for p in [s.source, s.target] {
                if !out.iter().any(|q| q.wcid == p.wcid) {
                    out.push(p);
                }
            }
        }
        out
    }
}

pub const SOFT_BANDAGES: Part = Part {
    wcid: 22445,
    name: "Soft Bandages",
};
pub const COMBINED_HERBS: Part = Part {
    wcid: 22446,
    name: "Combined Hyssop and Mandrake",
};
pub const TREATED_HYSSOP: Part = Part {
    wcid: 22447,
    name: "Treated Hyssop",
};
pub const TREATED_MANDRAKE: Part = Part {
    wcid: 22448,
    name: "Treated Mandrake",
};
pub const PLENTIFUL_HEALING_KIT: Part = Part {
    wcid: 22449,
    name: "Plentiful Healing Kit",
};

/// The retail kit recipes.
pub static RECIPES: [Recipe; 1] = [Recipe {
    id: "plentiful-healing",
    name: "Plentiful Healing Kit",
    product: PLENTIFUL_HEALING_KIT,
    steps: &[
        Combine {
            label: "Combine the herbs",
            source: TREATED_MANDRAKE,
            target: TREATED_HYSSOP,
            product: COMBINED_HERBS,
            skill: HEALING,
            difficulty: 100,
            success: "You crumble the dried and treated leaves together.",
            fail: "You crumble the leaves and they become useless.",
        },
        Combine {
            label: "Pack the kit",
            source: COMBINED_HERBS,
            target: SOFT_BANDAGES,
            product: PLENTIFUL_HEALING_KIT,
            skill: HEALING,
            difficulty: 200,
            success:
                "You pack the bandages with the herbs. The odor is pungent and heady. The kit \
                      appears to be bulkier than any others you have seen.",
            fail: "The herbs spill out of the bandages onto the ground. The bandages are ruined \
                   as they unravel onto the dirt.",
        },
    ],
}];

/// A recipe by its id or name, the first for none.
#[must_use]
pub fn find(id: Option<&str>) -> Option<&'static Recipe> {
    let Some(t) = id.map(str::trim).filter(|t| !t.is_empty()) else {
        return RECIPES.first();
    };
    RECIPES
        .iter()
        .find(|r| r.id.eq_ignore_ascii_case(t) || r.name.eq_ignore_ascii_case(t))
}

/// The skill table's name of a recipe's skill.
#[must_use]
pub fn skill_name(skill: u32) -> String {
    if skill == HEALING {
        "Healing".into()
    } else {
        format!("skill {skill}")
    }
}

/// A stack carried, as the planner sees it. A weenie class of 0 is matched by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stack {
    pub id: u32,
    pub wcid: u32,
    pub name: String,
    pub count: u32,
}

/// A crafting skill: its buffed value and whether it is trained; `known` false while the skills
/// are not read yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Skill {
    pub known: bool,
    pub buffed: u32,
    pub trained: bool,
}

/// ACE's chance for a craft at `skill` against `difficulty`, 0 to 1.
#[must_use]
pub fn chance(skill: u32, difficulty: u32) -> f64 {
    crate::heal::skill_chance(skill, difficulty, 0.03)
}

/// The chance as the server's question shows it, a rounded percent.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 100.
pub fn percent(skill: u32, difficulty: u32) -> u32 {
    (chance(skill, difficulty) * 100.0).round() as u32
}

/// A step's percent at this skill, none while it can't be read.
#[must_use]
pub fn step_percent(step: &Combine, skill: &dyn Fn(u32) -> Skill) -> Option<u32> {
    let s = skill(step.skill);
    s.known.then(|| percent(s.buffed, step.difficulty))
}

fn matches(part: Part, s: &Stack) -> bool {
    if s.wcid != 0 {
        s.wcid == part.wcid
    } else {
        s.name.eq_ignore_ascii_case(part.name)
    }
}

/// How many of a part the pack holds.
#[must_use]
pub fn count(part: Part, pack: &[Stack]) -> u32 {
    pack.iter()
        .filter(|s| matches(part, s))
        .map(|s| s.count.max(1))
        .sum()
}

/// The first stack of a part.
#[must_use]
pub fn first_stack(part: Part, pack: &[Stack]) -> Option<u32> {
    pack.iter().find(|s| matches(part, s)).map(|s| s.id)
}

fn available(r: &Recipe, part: Part, pack: &[Stack], depth: u32) -> u32 {
    let have = count(part, pack);
    match r.producer(part).filter(|_| depth < 8) {
        Some(p) => have + makeable(r, p, pack, depth + 1),
        None => have,
    }
}

fn makeable(r: &Recipe, step: &Combine, pack: &[Stack], depth: u32) -> u32 {
    available(r, step.source, pack, depth).min(available(r, step.target, pack, depth))
}

/// Kits the pack makes if every combine works.
#[must_use]
pub fn can_make(r: &Recipe, pack: &[Stack]) -> u32 {
    makeable(r, r.last(), pack, 0)
}

/// One step's chance in a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepChance {
    pub label: &'static str,
    pub percent: Option<u32>,
    pub under_floor: bool,
}

/// What the pack makes of one kit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanRow {
    pub recipe: &'static Recipe,
    pub can_make: u32,
    /// Each item it uses, with the count carried.
    pub parts: Vec<(Part, u32)>,
    pub chances: Vec<StepChance>,
    /// Why no combine can go now, empty when one can.
    pub blocked: String,
}

/// The next combine, or why there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Next {
    pub step: Option<&'static Combine>,
    pub source: u32,
    pub target: u32,
    pub percent: Option<u32>,
    pub why: String,
}

impl Next {
    fn none(why: String) -> Self {
        Self {
            step: None,
            source: 0,
            target: 0,
            percent: None,
            why,
        }
    }
}

/// What the pack makes of each recipe, with the chances at this skill and floor.
#[must_use]
pub fn plan(pack: &[Stack], skill: &dyn Fn(u32) -> Skill, floor: u32) -> Vec<PlanRow> {
    RECIPES
        .iter()
        .map(|r| {
            let next = next(r, pack, skill, floor);
            PlanRow {
                recipe: r,
                can_make: can_make(r, pack),
                parts: r
                    .ingredients()
                    .into_iter()
                    .map(|p| (p, count(p, pack)))
                    .collect(),
                chances: r
                    .steps
                    .iter()
                    .map(|st| {
                        let p = step_percent(st, skill);
                        StepChance {
                            label: st.label,
                            percent: p,
                            under_floor: p.is_some_and(|p| p < floor),
                        }
                    })
                    .collect(),
                blocked: if next.step.is_none() {
                    next.why
                } else {
                    String::new()
                },
            }
        })
        .collect()
}

/// The next combine for `r`: the kit when its two parts are carried, else the earlier step that
/// makes the one missing. Nothing is combined that the kit can't use, and nothing when a step it
/// needs is under the floor, untrained, or its chance can't be read with a floor set.
#[must_use]
pub fn next(r: &'static Recipe, pack: &[Stack], skill: &dyn Fn(u32) -> Skill, floor: u32) -> Next {
    next_from(r, r.last(), pack, skill, floor.min(100), 0)
}

fn next_from(
    r: &'static Recipe,
    step: &'static Combine,
    pack: &[Stack],
    skill: &dyn Fn(u32) -> Skill,
    floor: u32,
    depth: u32,
) -> Next {
    if makeable(r, step, pack, 0) == 0 {
        return Next::none(format!("it is out of {}", missing(r, step, pack, 0)));
    }
    let s = skill(step.skill);
    let name = skill_name(step.skill);
    if s.known && !s.trained {
        return Next::none(format!(
            "{name} isn't trained, so the server refuses the combine"
        ));
    }
    let pct = s.known.then(|| percent(s.buffed, step.difficulty));
    match pct {
        None if floor > 0 => {
            return Next::none(format!(
                "your {name} skill can't be read to check the {floor}% floor. Set Min Chance to \
                 0 to go without it"
            ))
        }
        Some(p) if p < floor => {
            return Next::none(format!(
                "{} has a {p}% chance at {name} {}, under your {floor}% floor",
                step.label, s.buffed
            ))
        }
        _ => {}
    }
    if let (Some(source), Some(target)) = (
        first_stack(step.source, pack),
        first_stack(step.target, pack),
    ) {
        return Next {
            step: Some(step),
            source,
            target,
            percent: pct,
            why: String::new(),
        };
    }
    // A part has to be made first.
    let lacking = if first_stack(step.source, pack).is_none() {
        step.source
    } else {
        step.target
    };
    match r.producer(lacking).filter(|_| depth < 8) {
        Some(p) => next_from(r, p, pack, skill, floor, depth + 1),
        None => Next::none(format!("it is out of {}", lacking.name)),
    }
}

/// Whether `next`'s combine has a place for what it makes, with `room` free pack slots, `None` for
/// not known. The last of a stack used up leaves its own slot. The server drops what doesn't fit.
fn fits(next: &Next, pack: &[Stack], room: Option<u32>) -> bool {
    let last = |id: u32| pack.iter().any(|s| s.id == id && s.count <= 1);
    room != Some(0) || last(next.source) || last(next.target)
}

/// [`next`], or that the pack has no room for what it makes.
#[must_use]
pub fn next_that_fits(
    r: &'static Recipe,
    pack: &[Stack],
    skill: &dyn Fn(u32) -> Skill,
    floor: u32,
    room: Option<u32>,
) -> Next {
    let n = next(r, pack, skill, floor);
    match n.step {
        Some(s) if !fits(&n, pack, room) => Next::none(format!(
            "a free pack slot is required for the {}",
            s.product.name
        )),
        _ => n,
    }
}

/// The first item that runs out for a step: an ingredient carried, not a part made on the way.
fn missing(r: &Recipe, step: &Combine, pack: &[Stack], depth: u32) -> &'static str {
    for part in [step.source, step.target] {
        if available(r, part, pack, depth) > 0 {
            continue;
        }
        return match r.producer(part).filter(|_| depth < 8) {
            Some(p) => missing(r, p, pack, depth + 1),
            None => part.name,
        };
    }
    step.source.name
}

/// "Soft Bandages 3, Treated Hyssop 5, ...", what the pack holds for a row.
#[must_use]
pub fn parts_text(row: &PlanRow) -> String {
    row.parts
        .iter()
        .map(|(p, n)| format!("{} {n}", p.name))
        .collect::<Vec<_>>()
        .join(", ")
}

/// "Combine the herbs 99%, Pack the kit 95%", with "?" where the skill can't be read.
#[must_use]
pub fn chances_text(row: &PlanRow) -> String {
    row.chances
        .iter()
        .map(|c| match c.percent {
            Some(p) => format!("{} {p}%", c.label),
            None => format!("{} ?", c.label),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// `n` kits in words.
#[must_use]
pub fn kits_text(n: u32) -> String {
    if n == 1 {
        "1 kit".into()
    } else {
        format!("{n} kits")
    }
}

/// One line for a row, as `/ra kits` says it.
#[must_use]
pub fn line(row: &PlanRow) -> String {
    let mut s = format!(
        "{}: the pack makes {} ({}; chance {}).",
        row.recipe.name,
        kits_text(row.can_make),
        parts_text(row),
        chances_text(row)
    );
    if !row.blocked.is_empty() && row.can_make > 0 {
        s.push_str(&format!(" It can't start because {}.", row.blocked));
    }
    s
}

/// A run's closing line.
#[must_use]
pub fn summary(
    kit: &str,
    made: u32,
    failed: u32,
    lost: &BTreeMap<&'static str, u32>,
    why: &str,
) -> String {
    let made = if made == 1 {
        format!("Made 1 {kit}")
    } else {
        format!("Made {made} {kit}s")
    };
    let failed = match failed {
        0 => "no combine failed".to_owned(),
        1 => "1 combine failed".to_owned(),
        n => format!("{n} combines failed"),
    };
    let lost = if lost.is_empty() {
        String::new()
    } else {
        let l: Vec<String> = lost.iter().map(|(k, v)| format!("{v} {k}")).collect();
        format!(", losing {}", l.join(" and "))
    };
    format!("{made}, {failed}{lost}. It stopped because {why}.")
}

/// A craft question about one of the run's combines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question {
    pub context: u32,
    pub item: u32,
    pub target: u32,
    /// The chance it gives, in percent.
    pub percent: Option<u32>,
}

/// What a run sees this tick.
pub struct Look<'a> {
    pub now: Duration,
    pub pack: &'a [Stack],
    /// Free pack slots, `None` for not known.
    pub room: Option<u32>,
    pub skill: &'a dyn Fn(u32) -> Skill,
    pub peace: bool,
    pub health: Option<u32>,
    pub place: Option<Place>,
    /// The client waits on an action of its own.
    pub busy: bool,
    /// The run is going.
    pub run_on: bool,
    /// The chat lines since the last tick.
    pub lines: &'a [String],
    pub questions: &'a [Question],
}

impl std::fmt::Debug for Look<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Look")
            .field("now", &self.now)
            .field("pack", &self.pack)
            .field("peace", &self.peace)
            .field("run_on", &self.run_on)
            .finish_non_exhaustive()
    }
}

/// What a run sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    /// One item used on another.
    UseOn {
        item: u32,
        target: u32,
        what: String,
    },
    /// The server's chance question answered.
    Answer { question: u32, yes: bool },
}

/// A combine sent and waited on.
#[derive(Debug, Clone)]
struct Waiting {
    step: &'static Combine,
    source: u32,
    target: u32,
    at: Duration,
    parts_gone_at: Option<Duration>,
    before: (u32, u32, u32),
    answered: Option<u32>,
}

/// A run under way.
#[derive(Debug, Clone)]
struct Run {
    recipe: &'static Recipe,
    limit: u32,
    floor: u32,
    auto: bool,
    made: u32,
    failed: u32,
    retries: u32,
    lost: BTreeMap<&'static str, u32>,
    waiting: Option<Waiting>,
    next_at: Duration,
    start_place: Option<Place>,
    start_health: Option<u32>,
    line_owed_until: Option<Duration>,
}

/// Make kits and Make kits when low, as Auto-Combat keeps them.
#[derive(Debug, Clone)]
pub struct Kits {
    run: Option<Run>,
    status: String,
    last_summary: String,
    last_stop: StopKind,
    /// Make kits when low's rules.
    pub auto: WhenLow,
    /// Lines for the chat.
    pub lines: Vec<String>,
    last_health: Option<u32>,
    hurt_at: Option<Duration>,
    last_place: Option<Place>,
    moving: bool,
}

impl Default for Kits {
    fn default() -> Self {
        Self {
            run: None,
            status: "Idle.".into(),
            last_summary: String::new(),
            last_stop: StopKind::Other,
            auto: WhenLow::named(WHEN_LOW, "make kits", "run"),
            lines: Vec::new(),
            last_health: None,
            hurt_at: None,
            last_place: None,
            moving: false,
        }
    }
}

fn moved(a: Place, b: Place, by: f32) -> bool {
    let (dx, dy, dz) = (a.x - b.x, a.y - b.y, a.z - b.z);
    a.cell != b.cell || dx * dx + dy * dy + dz * dz > by * by
}

impl Kits {
    #[must_use]
    pub const fn running(&self) -> bool {
        self.run.is_some()
    }

    /// A run under way takes a changed floor at its next combine.
    pub fn set_floor(&mut self, floor: u32) {
        if let Some(r) = self.run.as_mut() {
            r.floor = floor;
        }
    }

    /// The run going was started by Make kits when low.
    #[must_use]
    pub fn auto_running(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.auto)
    }

    #[must_use]
    pub fn status(&self) -> &str {
        &self.status
    }

    /// The last run's closing line, empty before one ends.
    #[must_use]
    pub fn last_summary(&self) -> &str {
        &self.last_summary
    }

    #[must_use]
    pub const fn last_stop(&self) -> StopKind {
        self.last_stop
    }

    /// The run's kits made and its count, 0 for as many as the pack makes.
    #[must_use]
    pub fn made(&self) -> (u32, u32) {
        self.run.as_ref().map_or((0, 0), |r| (r.made, r.limit))
    }

    /// Since health last went down, none for not this session.
    #[must_use]
    pub fn since_hurt(&self, now: Duration) -> Option<Duration> {
        self.hurt_at.map(|t| now.saturating_sub(t))
    }

    /// The character moved since the last tick.
    #[must_use]
    pub const fn moving(&self) -> bool {
        self.moving
    }

    /// Every tick: a hit and a move noted.
    pub fn see(&mut self, health: Option<u32>, place: Option<Place>, now: Duration) {
        if let (Some(was), Some(h)) = (self.last_health, health) {
            if h > 0 && h < was {
                self.hurt_at = Some(now);
            }
        }
        self.last_health = health;
        self.moving =
            matches!((self.last_place, place), (Some(a), Some(b)) if moved(a, b, MOVE_EPSILON));
        self.last_place = place;
    }

    /// Why a run can't start now, empty when it can.
    #[must_use]
    pub fn can_start(
        &self,
        recipe: &'static Recipe,
        look: &Look<'_>,
        floor: u32,
        auto: bool,
    ) -> String {
        if self.running() {
            return "a kit run is already going".into();
        }
        if auto && !look.run_on {
            return "the run is stopped".into();
        }
        if !auto && look.run_on {
            return "kits are made only while the run is stopped, so stop it first".into();
        }
        if !look.peace {
            return "the character is not in peace mode".into();
        }
        let n = next_that_fits(recipe, look.pack, look.skill, floor, look.room);
        if n.step.is_none() {
            return n.why;
        }
        String::new()
    }

    /// Start making `recipe`, `limit` for as many as the pack makes. Returns why not, empty when
    /// it started.
    pub fn start(
        &mut self,
        recipe: &'static Recipe,
        limit: u32,
        floor: u32,
        auto: bool,
        look: &Look<'_>,
    ) -> String {
        let why = self.can_start(recipe, look, floor, auto);
        if !why.is_empty() {
            if !auto {
                self.status = format!("Idle, because {why}.");
            }
            return why;
        }
        let can = can_make(recipe, look.pack);
        let target = if limit > 0 { limit.min(can) } else { can };
        self.run = Some(Run {
            recipe,
            limit,
            floor,
            auto,
            made: 0,
            failed: 0,
            retries: 0,
            lost: BTreeMap::new(),
            waiting: None,
            next_at: Duration::ZERO,
            start_place: look.place,
            start_health: look.health,
            line_owed_until: None,
        });
        self.status = format!("Making {target} {}(s).", recipe.name);
        String::new()
    }

    /// End the run and say its line. Nothing when idle.
    pub fn stop(&mut self, why: &str, kind: StopKind, now: Duration) {
        let Some(run) = self.run.take() else {
            return;
        };
        self.last_stop = kind;
        let tail = if run.auto {
            self.auto.run_ended(now, kind, run.made)
        } else {
            String::new()
        };
        let line = summary(run.recipe.name, run.made, run.failed, &run.lost, why) + &tail;
        let who = if run.auto { WHEN_LOW } else { "Make kits" };
        self.lines.push(format!("{who}: {line}"));
        self.last_summary = line;
        self.status = format!("Idle, because {why}.");
    }

    /// Logged out: the run ends, and nothing carries over.
    pub fn logged_out(&mut self, now: Duration) {
        self.stop("you logged out", StopKind::Other, now);
        self.auto.off();
        self.last_health = None;
        self.hurt_at = None;
        self.last_place = None;
        self.moving = false;
    }

    /// Why the run must stop now, and how: the run going on or off, leaving peace mode, a hit, a
    /// move.
    fn stop_reason(run: &mut Run, look: &Look<'_>) -> Option<(&'static str, StopKind)> {
        if run.auto && !look.run_on {
            return Some(("the run was stopped", StopKind::MacroOff));
        }
        if !run.auto && look.run_on {
            return Some(("the run was started", StopKind::Other));
        }
        if !look.peace {
            return Some(("you left peace mode", StopKind::Danger));
        }
        if let (Some(was), Some(h)) = (run.start_health, look.health) {
            if h > 0 && h < was {
                return Some(("you took damage", StopKind::Danger));
            }
            if h > was {
                run.start_health = Some(h);
            }
        }
        if let (Some(a), Some(b)) = (run.start_place, look.place) {
            if moved(a, b, MOVE_TOLERANCE) {
                return Some(("you moved", StopKind::Danger));
            }
        }
        None
    }

    /// One tick of the run: what to send, if anything.
    pub fn tick(&mut self, look: &Look<'_>) -> Option<Do> {
        let now = look.now;
        let run = self.run.as_mut()?;
        if let Some((why, kind)) = Self::stop_reason(run, look) {
            self.stop(why, kind, now);
            return None;
        }
        if let Some(out) = self.hear(look) {
            return out;
        }
        let run = self.run.as_mut()?;
        if run.waiting.is_some() {
            return self.wait(look);
        }
        if now < run.next_at || look.busy {
            return None;
        }
        if run.limit > 0 && run.made >= run.limit {
            let why = format!("it made the {} asked for", run.limit);
            self.stop(&why, StopKind::Finished, now);
            return None;
        }
        let n = next_that_fits(run.recipe, look.pack, look.skill, run.floor, look.room);
        let Some(step) = n.step else {
            self.stop(&n.why, StopKind::Finished, now);
            return None;
        };
        run.waiting = Some(Waiting {
            step,
            source: n.source,
            target: n.target,
            at: now,
            parts_gone_at: None,
            before: (
                count(step.source, look.pack),
                count(step.target, look.pack),
                count(step.product, look.pack),
            ),
            answered: None,
        });
        let pct = n
            .percent
            .map(|p| format!(" at about {p}%"))
            .unwrap_or_default();
        self.status = format!("{}{pct}, with {} made.", step.label, run.made);
        Some(Do::UseOn {
            item: n.source,
            target: n.target,
            what: format!(
                "{}: {} on {}{pct}",
                step.label, step.source.name, step.target.name
            ),
        })
    }

    /// The use went out, or the client or server refused it.
    pub fn answered(&mut self, refused: Option<(&str, bool)>, now: Duration) {
        let Some((why, soft)) = refused else {
            return;
        };
        let Some(run) = self.run.as_mut() else {
            return;
        };
        if run.waiting.is_none() {
            return;
        }
        if soft {
            self.retry(now, why);
        } else {
            let label = run.waiting.as_ref().map_or("", |w| w.step.label);
            let line = format!("the server refused {label} ({why})");
            self.stop(&line, StopKind::Refused, now);
        }
    }

    fn retry(&mut self, now: Duration, why: &str) {
        let Some(run) = self.run.as_mut() else {
            return;
        };
        run.waiting = None;
        run.retries += 1;
        if run.retries > MAX_RETRIES {
            self.stop(&format!("it gave up after {why}"), StopKind::Refused, now);
            return;
        }
        run.next_at = now + RETRY_DELAY;
        self.status = format!(
            "Retrying after {why}, try {} of {MAX_RETRIES}.",
            run.retries
        );
    }

    fn finished(&mut self, worked: bool, by_line: bool, now: Duration) {
        let Some(run) = self.run.as_mut() else {
            return;
        };
        let Some(w) = run.waiting.take() else {
            return;
        };
        run.line_owed_until = (!by_line).then_some(now + LINE_OWED);
        run.retries = 0;
        run.next_at = now + STEP_GAP;
        if worked {
            let kit = std::ptr::eq(w.step, run.recipe.last());
            if kit {
                run.made += 1;
                self.status = format!("Made {} {}(s).", run.made, run.recipe.name);
            } else {
                self.status = format!("{} made.", w.step.product.name);
            }
        } else {
            run.failed += 1;
            for p in [w.step.source, w.step.target] {
                *run.lost.entry(p.name).or_default() += 1;
            }
            self.status = format!("{} failed, {} so far.", w.step.label, run.failed);
        }
    }

    /// The recipe's lines, and "cannot be used on". `Some` when the tick is decided.
    fn hear(&mut self, look: &Look<'_>) -> Option<Option<Do>> {
        let now = look.now;
        for t in look.lines {
            let t = t.trim();
            let heard = {
                let run = self.run.as_mut()?;
                let is_result = run
                    .recipe
                    .steps
                    .iter()
                    .any(|s| t == s.success || t == s.fail);
                if is_result && run.line_owed_until.take().is_some_and(|u| now < u) {
                    continue;
                }
                let Some(w) = run.waiting.as_ref() else {
                    continue;
                };
                if t == w.step.success {
                    Heard::Worked
                } else if t == w.step.fail {
                    Heard::Failed
                } else if t.starts_with("The ") && t.contains(" cannot be used on the ") {
                    Heard::NoRecipe(format!(
                        "this server has no such recipe ({} on {})",
                        w.step.source.name, w.step.target.name
                    ))
                } else {
                    continue;
                }
            };
            match heard {
                Heard::Worked => self.finished(true, true, now),
                Heard::Failed => self.finished(false, true, now),
                Heard::NoRecipe(why) => {
                    self.stop(&why, StopKind::Refused, now);
                    return Some(None);
                }
            }
        }
        None
    }

    fn wait(&mut self, look: &Look<'_>) -> Option<Do> {
        let now = look.now;
        let seen = {
            let run = self.run.as_mut()?;
            let floor = run.floor;
            let w = run.waiting.as_mut()?;
            let question = look.questions.iter().find(|q| {
                q.item == w.source && q.target == w.target && w.answered != Some(q.context)
            });
            if let Some(q) = question {
                // The server's chance question: Yes at the floor, else No, which uses nothing.
                w.answered = Some(q.context);
                let yes = q.percent.map_or(floor == 0, |p| p >= floor);
                let label = w.step.label;
                let why = (!yes).then(|| match q.percent {
                    Some(p) => format!(
                        "the server's chance for {label} is {p}%, under your {floor}% floor"
                    ),
                    None => format!("the server gave no chance for {label}"),
                });
                Seen::Asked(q.context, yes, why)
            } else {
                let step = w.step;
                let gone = count(step.source, look.pack) < w.before.0
                    && count(step.target, look.pack) < w.before.1;
                if count(step.product, look.pack) > w.before.2 {
                    // The product showing is a success.
                    Seen::Done(true)
                } else if gone
                    && w.parts_gone_at
                        .is_some_and(|t| now.saturating_sub(t) >= PRODUCT_GRACE)
                {
                    // Both parts went and no product came.
                    Seen::Done(false)
                } else {
                    if gone && w.parts_gone_at.is_none() {
                        w.parts_gone_at = Some(now);
                    }
                    if now.saturating_sub(w.at) > STEP_TIMEOUT {
                        Seen::TimedOut
                    } else {
                        Seen::Nothing
                    }
                }
            }
        };
        match seen {
            Seen::Asked(question, yes, why) => {
                if let Some(why) = why {
                    self.stop(&why, StopKind::Refused, now);
                }
                Some(Do::Answer { question, yes })
            }
            Seen::Done(worked) => {
                self.finished(worked, false, now);
                None
            }
            Seen::TimedOut => {
                self.retry(now, "no result came from the server");
                None
            }
            Seen::Nothing => None,
        }
    }
}

/// What a line said of the combine waited on.
enum Heard {
    Worked,
    Failed,
    NoRecipe(String),
}

/// What the wait saw this tick.
enum Seen {
    Asked(u32, bool, Option<String>),
    Done(bool),
    TimedOut,
    Nothing,
}

#[cfg(test)]
mod tests;
