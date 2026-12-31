//! Follow and Assist: follow a leader (a fellow, or one of the player's own characters in another
//! client on the machine), keep within range of it, and help it with heals and buffs.
//!
//! The feature is three activities over one shared state: following (travel priority), heals on
//! the leader (vitals priority) and buffs on the leader (buffs priority). A leader in view is
//! followed by one [`Command::Follow`] that runs until the leader stands next to the character or
//! goes out of view; out of view, by a move to its place. The world tells them who is about in a
//! [`Party`]: the fellows the fellowship panel lists, the characters the player's other clients
//! say they are, the one named to be followed, where each one is and, where known, its vitals and
//! buffs. The heals and buffs are given only with Assist switched on. Buffs are chosen as
//! Auto-Buff chooses its own ([`buff::choose`]), heals as Auto-Heal chooses its spells
//! ([`heal::spell_for_other`]).

#[cfg(any(test, feature = "test-support"))]
pub mod sample;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature, LogCat};

use crate::action::{Action, ActionKind};
use crate::activity::{Activity, After, Answer, Priority, Report, Signal, Step, View, Want};
use crate::buff::{self, BuffSettings};
use crate::character::{Aim, Character, FamilyKey, Stance};
use crate::clock::Budget;
use crate::command::Command;
use crate::heal::{self, Act, HealSettings, Vital};
use crate::world::Place;

/// A character's vitals, each `(current, most)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vitals {
    pub health: (u32, u32),
    pub stamina: (u32, u32),
    pub mana: (u32, u32),
}

impl Vitals {
    /// Its health is known and gone.
    #[must_use]
    pub const fn dead(&self) -> bool {
        self.health.1 > 0 && self.health.0 == 0
    }

    /// `v` as a whole percent of its most; none when the most is not known.
    #[must_use]
    pub fn percent(&self, v: Vital) -> Option<u32> {
        let (cur, most) = match v {
            Vital::Health => self.health,
            Vital::Stamina => self.stamina,
            Vital::Mana => self.mana,
        };
        (most > 0)
            .then(|| u32::try_from(u64::from(cur.min(most)) * 100 / u64::from(most)).unwrap_or(100))
    }
}

/// A buff on another character, as its own client tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MateBuff {
    pub category: u32,
    /// The spell table's power of the spell.
    pub difficulty: u32,
    /// Time left; `None` for one that does not run out.
    pub left: Option<Duration>,
}

/// Another character the world knows of: a fellow, or the player's own in another client.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mate {
    pub name: String,
    /// Its object, when the client has been told of it.
    pub id: Option<u32>,
    /// Where it is: from the client's own view of it, else from its own client.
    pub place: Option<Place>,
    /// The client sees its object now, so it can be followed and targeted.
    pub in_view: bool,
    /// Its vitals: from the fellowship panel or its own client.
    pub vitals: Option<Vitals>,
    /// The buffs on it, when its own client says (none for a fellow on another machine).
    pub buffs: Option<Vec<MateBuff>>,
    /// Its client says it leads.
    pub leads: bool,
    pub fellow: bool,
    /// It leads the fellowship.
    pub fellowship_leader: bool,
    /// One of the player's own characters in another client on this machine.
    pub local: bool,
    /// How long since its own client was last heard, for one that is local.
    pub quiet_for: Option<Duration>,
}

/// Who is about, for Follow and Assist: everyone but the character itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Party {
    pub mates: Vec<Mate>,
}

/// Follow and Assist's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct FollowSettings {
    /// The leader by its character's name; none for the fellowship's leader, else the one of the
    /// player's other characters that leads.
    pub leader: Option<String>,
    /// This client leads: it tells the others it does, and follows no one.
    pub lead: bool,
    /// How close to keep, in metres.
    pub range: f32,
    /// Beyond this many metres a leader the client doesn't see is out of reach.
    pub reach: f32,
    /// Heal the leader's vitals under these percents (0: never).
    pub heal_below: u32,
    pub stamina_below: u32,
    pub mana_below: u32,
    /// Heal and buff the leader at all.
    pub assist: bool,
    /// The buffs kept on the leader, by family name, in order.
    pub buffs: Vec<String>,
    /// Cast a buff again this long before it runs out.
    pub rebuff_before: Duration,
    /// Cast only spells the skill beats by this much.
    pub skill_margin: u32,
    pub max_level: Option<u32>,
    /// The host's follow takes the portal the leader takes: while the leader is out of view the
    /// follow is held on for it, [`PORTAL_HOLD`] at most.
    pub take_portals: bool,
}

impl Default for FollowSettings {
    fn default() -> Self {
        Self {
            leader: None,
            lead: false,
            range: 3.0,
            reach: 100.0,
            heal_below: 60,
            stamina_below: 30,
            mana_below: 30,
            assist: false,
            buffs: [
                "Strength Other",
                "Endurance Other",
                "Coordination Other",
                "Quickness Other",
                "Focus Other",
                "Willpower Other",
            ]
            .map(str::to_owned)
            .to_vec(),
            rebuff_before: Duration::from_secs(5 * 60),
            skill_margin: 20,
            max_level: None,
            take_portals: true,
        }
    }
}

impl FollowSettings {
    fn casting(&self) -> BuffSettings {
        BuffSettings {
            skill_margin: self.skill_margin,
            levels: None,
            max_level: self.max_level,
            ..BuffSettings::default()
        }
    }

    /// The row's settings line.
    #[must_use]
    pub fn line(&self) -> String {
        if self.lead {
            return "Leads. Your other characters with Follow and Assist follow this one."
                .to_owned();
        }
        let who = self
            .leader
            .clone()
            .unwrap_or_else(|| "the fellowship's leader, or your character that leads,".to_owned());
        let mut s = format!("Follows {who} within {} meters.", metres(self.range));
        if self.assist {
            if self.heal_below > 0 {
                s.push_str(&format!(" Heals under {} percent", self.heal_below));
                s.push_str(if self.buffs.is_empty() {
                    "."
                } else {
                    " and buffs."
                });
            } else if !self.buffs.is_empty() {
                s.push_str(" Buffs the leader.");
            }
        }
        s
    }
}

/// How many seconds of slack past the range before following starts again.
const SLACK: f32 = 2.0;
/// A local leader not heard from in this long is taken to have gone quiet.
const QUIET: Duration = Duration::from_secs(10);
/// A leader whose place jumps faster than this, in metres a second, went through a portal or
/// recalled.
const PORTAL_PACE: f32 = 40.0;
/// Failures in a row before a spell is left a while.
const TRIES: u32 = 5;
/// Spells on the leader wait until it is this close, in metres; following closes the rest.
const CAST_REACH: f32 = 20.0;
/// A leader that has not moved this many metres in this long stands: a follow next to it ends.
const STIR: f32 = 0.3;
const STILL: Duration = Duration::from_secs(2);
/// A follow that has not taken the character [`STUCK_STEP`] in this long, the leader out of range,
/// is stuck.
pub const STUCK: Duration = Duration::from_secs(6);
const STUCK_STEP: f32 = 1.0;
/// The way around to a leader is planned again once the leader is this far from where it leads,
/// and following takes over again this far from where it was stuck, metres.
const AROUND_AGAIN: f32 = 10.0;
/// A follow the server cut short, as for going to peace, is asked for again this soon; one cut
/// again within [`CUT_TWICE`] waits as for the player.
const CUT_AGAIN: Duration = Duration::from_millis(500);
const CUT_TWICE: Duration = Duration::from_secs(2);
/// A follow runs until stopped; past this it is asked for again.
const FOLLOW_FOR: Duration = Duration::from_secs(600);
/// How long a follow is held on after the leader goes out of view, when it takes the leader's
/// portal: the host's 40 s for the portal, and a moment to come out.
pub const PORTAL_HOLD: Duration = Duration::from_secs(45);

/// No one in view is farther off (RynthAi's `FlFarAwayYd`), nor is a place last seen walked to.
const FAR_AWAY: f32 = 300.0;
/// How often the place the leader was last seen at is walked to before it is given up.
const SIGHT_TRIES: u32 = 3;

/// A whole number of metres for a sentence.
fn metres(m: f32) -> String {
    format!("{:.0}", m.max(0.0))
}

/// A place in metres across the whole world: a landblock is 192 metres a side.
#[must_use]
pub fn global(p: &Place) -> (f32, f32, f32) {
    let lb = |shift: u32| f32::from(u8::try_from((p.cell >> shift) & 0xFF).unwrap_or(0));
    (lb(24) * 192.0 + p.x, lb(16) * 192.0 + p.y, p.z)
}

/// Metres between two places.
#[must_use]
pub fn distance(a: &Place, b: &Place) -> f32 {
    let (ax, ay, az) = global(a);
    let (bx, by, bz) = global(b);
    ((ax - bx).powi(2) + (ay - by).powi(2) + (az - bz).powi(2)).sqrt()
}

/// The leader `s` names among `party`.
#[must_use]
pub fn leader<'a>(party: &'a Party, s: &FollowSettings) -> Option<&'a Mate> {
    match &s.leader {
        Some(name) => party
            .mates
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(name.trim())),
        None => party
            .mates
            .iter()
            .find(|m| m.fellowship_leader)
            .or_else(|| {
                party
                    .mates
                    .iter()
                    .filter(|m| m.local && m.leads)
                    .min_by(|a, b| a.name.cmp(&b.name))
            }),
    }
}

/// The best spell of `family` the character casts reliably with the components it carries, past
/// the ones set aside.
fn next_best<'a>(
    c: &'a Character,
    family: FamilyKey,
    casting: &BuffSettings,
    held: &BTreeMap<u32, Duration>,
    now: Duration,
) -> Option<&'a crate::character::Spell> {
    let cat = &c.book.catalogue;
    let skill = c.skill(family.school.skill());
    cat.family(&family)?
        .spells
        .iter()
        .filter(|id| c.book.knows(**id) && held.get(id).is_none_or(|t| now >= *t))
        .filter_map(|id| cat.spells.get(id))
        .filter(|sp| casting.max_level.is_none_or(|m| sp.level <= m))
        .filter(|sp| skill.trained && skill.current >= sp.difficulty + casting.skill_margin)
        .filter(|sp| crate::components::lacking(c, sp.id).is_none())
        .max_by_key(|sp| (sp.difficulty, sp.level))
}

/// What the feature is about to cast on the leader.
#[derive(Debug, Clone, PartialEq)]
struct Planned {
    spell: u32,
    name: String,
    target: u32,
    family: Option<FamilyKey>,
    lasts: Option<Duration>,
}

/// The walk in flight.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Walk {
    /// A follow of the leader's object.
    Leader(u32),
    /// A move to the leader's place.
    Place,
    /// A move to the leader's place, there, by a planned way: the follow got no farther.
    Around(Place),
    /// A planned way to where the leader was last seen.
    LastSeen,
}

/// What the three activities share.
#[derive(Debug)]
struct State {
    settings: FollowSettings,
    /// The tick the leader was last looked for.
    looked_at: Option<Duration>,
    leader: Option<Mate>,
    /// Metres from the character to the leader, when both places are known.
    away: Option<f32>,
    /// Why following waits for the leader, if it does.
    waiting: Option<String>,
    /// The leader went through a portal or recalled, and is not back in reach.
    ported: bool,
    /// The leader's place at the last look, and when.
    last_seen: Option<(Place, Duration)>,
    /// Where the client last saw the leader itself, and the walks there that failed.
    sight: Option<(Place, u32)>,
    /// Where the leader last moved from, and when.
    still: Option<(Place, Duration)>,
    walk: Option<Walk>,
    /// Where the character last moved from while it follows, and when.
    stood: Option<(Place, Duration)>,
    /// Where a follow got no farther, until a planned way has led away from it.
    stuck_at: Option<Place>,
    /// When a follow was last cut short.
    cut_at: Option<Duration>,
    /// What the row says it is doing.
    doing: Option<String>,
    /// Lines for the log, and the row's notes.
    notes: Vec<String>,
    shown: Vec<String>,
    /// Buffs cast on others: when, and how long they last.
    cast_on: BTreeMap<(String, FamilyKey), (Duration, Option<Duration>)>,
    /// When following may start again after an interruption.
    move_again: Duration,
    /// Spells set aside until a time, and failures in a row.
    held: BTreeMap<u32, Duration>,
    fails: BTreeMap<u32, u32>,
    /// Casting waits until then (no caster, a refusal).
    cast_again: Duration,
    /// It waits for a caster, and one held ends the wait.
    no_caster: bool,
    heal: Option<Planned>,
    buff: Option<Planned>,
    /// A stance change was sent last.
    stance_sent: bool,
    /// Since when the follow is held on for the leader's portal, the leader out of view.
    portal_wait: Option<Duration>,
}

impl State {
    fn note(&mut self, line: String) {
        if !self.shown.contains(&line) {
            self.notes.push(line.clone());
            self.shown.push(line);
        }
    }

    /// Find the leader and where it is, once a tick.
    fn look(&mut self, view: &View<'_>) {
        if self.looked_at == Some(view.now) {
            return;
        }
        self.looked_at = Some(view.now);
        let party = view.world.party.as_deref();
        let mut found = party.and_then(|p| leader(p, &self.settings)).cloned();
        // One named that left view and is no fellow is the leader still.
        if found.is_none() && self.settings.leader.is_some() {
            found = self.leader.take().map(|m| Mate {
                in_view: false,
                place: None,
                ..m
            });
        }
        let me = view.world.position;
        self.away = None;
        let Some(mut m) = found else {
            self.waiting = Some(match &self.settings.leader {
                Some(n) => format!(
                    "Searching for {n}. No match was found among nearby players, fellowship members or your characters on other local clients."
                ),
                None => "Waiting for a fellowship leader or one of your characters designated as leader on another local client.".to_owned(),
            });
            self.leader = None;
            self.ported = false;
            self.last_seen = None;
            self.sight = None;
            self.still = None;
            return;
        };
        if !m.in_view && m.local && m.quiet_for.is_some_and(|q| q > QUIET) {
            m.place = None;
        }
        let Some(place) = m.place else {
            self.waiting = Some(format!("Waiting to hear where {} is.", m.name));
            self.leader = Some(m);
            return;
        };
        let jumped = self.last_seen.is_some_and(|(p, t)| {
            let d = distance(&p, &place);
            let secs = view.now.saturating_sub(t).as_secs_f32().max(0.25);
            d > 30.0 && d / secs > PORTAL_PACE
        });
        self.last_seen = Some((place, view.now));
        if self.still.is_none_or(|(p, _)| distance(&p, &place) > STIR) {
            self.still = Some((place, view.now));
        }
        let d = me.map(|me| distance(&me, &place));
        self.away = d;
        // Death takes its buffs.
        if m.vitals.is_some_and(|v| v.dead()) {
            let name = m.name.to_lowercase();
            self.cast_on.retain(|(n, _), _| *n != name);
        }
        // In view it is followed however far off it is; else its client's word goes this far.
        let in_sight = m.in_view && d.is_none_or(|d| d <= FAR_AWAY);
        if in_sight {
            self.sight = Some((place, 0));
        }
        let near = in_sight || d.is_some_and(|d| d <= self.settings.reach);
        self.ported = !near && (self.ported || jumped);
        if near {
            self.waiting = None;
        } else if self.ported {
            self.waiting = Some(format!(
                "{} entered a portal or recalled. Follow will resume when {} is within range.",
                m.name, m.name
            ));
        } else {
            self.waiting = Some(match d {
                Some(d) => format!(
                    "{} is {} meters away, out of reach. Following waits for {} to come back.",
                    m.name,
                    metres(d),
                    m.name
                ),
                None => format!("Waiting to hear where {} is.", m.name),
            });
        }
        self.leader = Some(m);
    }

    /// The leader, when it can be followed and helped.
    fn reachable(&self) -> Option<&Mate> {
        self.leader.as_ref().filter(|_| self.waiting.is_none())
    }

    /// Where the leader was last seen, while following waits for it and that is worth a walk.
    fn last_sight(&self, view: &View<'_>) -> Option<(Place, f32)> {
        self.waiting.as_ref()?;
        let (place, tries) = self.sight?;
        let d = distance(&view.world.position?, &place);
        let walks = tries < SIGHT_TRIES && d > self.settings.range + SLACK && d <= FAR_AWAY;
        walks.then_some((place, d))
    }

    /// The leader, when it can be followed and helped, or was seen.
    fn has_leader(&self) -> bool {
        !self.settings.lead && (self.settings.leader.is_some() || self.leader.is_some())
    }

    /// The leader stands, and has for a while.
    fn standing(&self, now: Duration) -> bool {
        self.still
            .is_some_and(|(_, t)| now.saturating_sub(t) >= STILL)
    }

    /// The follow in flight gets the character no farther, and the leader is not in range.
    fn stuck(&mut self, view: &View<'_>, d: f32) -> bool {
        let Some(me) = view.world.position else {
            return false;
        };
        if d <= self.settings.range + SLACK
            || self
                .stood
                .is_none_or(|(p, _)| distance(&p, &me) > STUCK_STEP)
        {
            self.stood = Some((me, view.now));
            return false;
        }
        let long = self
            .stood
            .is_some_and(|(_, t)| view.now.saturating_sub(t) >= STUCK);
        if long {
            self.stuck_at = Some(me);
        }
        long
    }

    /// The row's line while following, `d` metres from the leader.
    fn following(&mut self, name: &str, d: f32) {
        self.doing = Some(if d <= self.settings.range + SLACK {
            format!("Next to {name}.")
        } else {
            format!("Following {name}, {} meters behind.", metres(d))
        });
    }

    /// The leader's object, when it is in view and in reach.
    fn target(&self) -> Option<(&Mate, u32)> {
        self.reachable()
            .filter(|m| m.in_view)
            .and_then(|m| m.id.map(|id| (m, id)))
    }

    /// Casting on the leader waits.
    fn casts_wait(&mut self, view: &View<'_>) -> bool {
        let held = |c: &Character| c.caster.is_some();
        if self.no_caster && view.world.character.as_deref().is_some_and(held) {
            self.no_caster = false;
            self.cast_again = Duration::ZERO;
        }
        view.now < self.cast_again
    }

    /// How a cast at the leader starts: the magic stance first, then the spell.
    fn cast_step<C: From<Command>>(
        &mut self,
        c: &Character,
        p: &Planned,
        now: Duration,
    ) -> Step<C> {
        if c.busy {
            return Step::Working;
        }
        if c.stance != Stance::Magic {
            if c.caster.is_some() {
                self.stance_sent = true;
                return Step::Act(Action::command(
                    ActionKind::Mode,
                    None,
                    C::from(Command::Fight(true)),
                    "switching to magic mode to cast",
                ));
            }
            self.note(
                "Follow and Assist needs a wand, staff or orb held to cast on the leader."
                    .to_owned(),
            );
            self.cast_again = now + Duration::from_secs(60);
            self.no_caster = true;
            return Step::Working;
        }
        self.stance_sent = false;
        let leader = self.leader.as_ref().map_or("", |m| m.name.as_str());
        self.doing = Some(format!("Casting {} on {leader}.", p.name));
        Step::Act(Action::command(
            ActionKind::Cast,
            Some(AutoDomain::Support),
            C::from(Command::Cast {
                spell: p.spell,
                target: Some(p.target),
            }),
            format!("casting {} on {leader}", p.name),
        ))
    }

    /// The answer to a cast at the leader.
    fn cast_answered(&mut self, answer: &Answer, p: Option<&Planned>, now: Duration) -> After {
        if std::mem::take(&mut self.stance_sent) {
            if let Answer::Refused(_) | Answer::Failed(_) = answer {
                self.cast_again = now + Duration::from_secs(10);
            }
            return After::More;
        }
        let Some(p) = p else {
            return After::More;
        };
        match answer {
            Answer::Done => {
                self.fails.remove(&p.spell);
                if let (Some(f), Some(m)) = (p.family, &self.leader) {
                    self.cast_on
                        .insert((m.name.to_lowercase(), f), (now, p.lasts));
                }
            }
            Answer::Failed(_) | Answer::TimedOut => {
                let n = self.fails.entry(p.spell).or_insert(0);
                *n += 1;
                if *n >= TRIES {
                    self.fails.remove(&p.spell);
                    self.held.insert(p.spell, now + Duration::from_secs(120));
                    self.note(format!(
                        "{} failed {TRIES} consecutive times. Retrying in 2 minutes.",
                        p.name
                    ));
                }
            }
            Answer::Refused(why) => {
                self.cast_again = now + Duration::from_secs(60);
                self.note(format!("Casting on the leader waits a minute: {why}"));
            }
        }
        After::More
    }
}

type Shared = Rc<RefCell<State>>;

/// Follow and Assist's activities, in the order the engine should hold them: following first, so
/// its row is the feature's.
#[must_use]
pub fn follow_and_assist<C: From<Command> + 'static>(
    settings: FollowSettings,
) -> Vec<Box<dyn Activity<C>>> {
    let s: Shared = Rc::new(RefCell::new(State {
        settings,
        looked_at: None,
        leader: None,
        away: None,
        waiting: None,
        ported: false,
        last_seen: None,
        sight: None,
        still: None,
        walk: None,
        doing: None,
        notes: Vec::new(),
        shown: Vec::new(),
        cast_on: BTreeMap::new(),
        move_again: Duration::ZERO,
        held: BTreeMap::new(),
        fails: BTreeMap::new(),
        cast_again: Duration::ZERO,
        no_caster: false,
        heal: None,
        buff: None,
        stance_sent: false,
        portal_wait: None,
        stood: None,
        stuck_at: None,
        cut_at: None,
    }));
    vec![
        Box::new(Follow { s: Rc::clone(&s) }),
        Box::new(AssistHeal { s: Rc::clone(&s) }),
        Box::new(AssistBuff { s }),
    ]
}

/// Following the leader.
#[derive(Debug)]
pub struct Follow {
    s: Shared,
}

/// Heals on the leader.
#[derive(Debug)]
pub struct AssistHeal {
    s: Shared,
}

/// Buffs on the leader.
#[derive(Debug)]
pub struct AssistBuff {
    s: Shared,
}

const NAME: &str = "Follow and Assist";

impl<C: From<Command>> Activity<C> for Follow {
    fn log_cat(&self) -> LogCat {
        LogCat::Navigation
    }

    fn id(&self) -> &str {
        "follow"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Travel
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Follow)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved]
    }

    /// `range`: how near the leader is kept, in metres; `portals`: whether the follow takes the
    /// leader's portal, and `assist`: whether the leader is healed and buffed (`yes` or `no`);
    /// `leader`: whom to follow by name, empty for the fellowship's leader.
    fn set_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        if key == "leader" {
            let mut s = self.s.borrow_mut();
            let name = Some(value.trim().to_owned()).filter(|n| !n.is_empty());
            if name != s.settings.leader {
                s.settings.leader = name;
                s.leader = None;
                s.sight = None;
                s.last_seen = None;
                s.stuck_at = None;
                s.looked_at = None;
                s.ported = false;
            }
            return Ok(());
        }
        if key == "portals" || key == "assist" {
            let on = match value.trim().to_ascii_lowercase().as_str() {
                "yes" | "on" | "true" | "1" => true,
                "no" | "off" | "false" | "0" => false,
                _ => return Err(format!("{key} takes yes or no.")),
            };
            let settings = &mut self.s.borrow_mut().settings;
            if key == "portals" {
                settings.take_portals = on;
            } else {
                settings.assist = on;
            }
            return Ok(());
        }
        if key != "range" {
            return Err(format!("{NAME} has no setting {key}."));
        }
        let metres = value
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|m| m.is_finite())
            .ok_or_else(|| format!("{key} takes a number of meters."))?;
        self.s.borrow_mut().settings.range = metres.clamp(0.5, 30.0);
        Ok(())
    }

    fn gives_way(&self) -> bool {
        true
    }

    fn holds_travel(&self) -> bool {
        self.s.borrow().has_leader()
    }

    fn lets_go(&mut self, view: &View<'_>) -> bool {
        let mut s = self.s.borrow_mut();
        s.look(view);
        let Some(walk) = s.walk else {
            return false;
        };
        let target = s.target().map(|(_, id)| id);
        if walk == Walk::LastSeen {
            return s.settings.lead || s.reachable().is_some();
        }
        // The host goes after the leader through the portal it took: its follow is held on
        // while the leader is out of view.
        if s.settings.take_portals && matches!(walk, Walk::Leader(_)) && !s.settings.lead {
            if target.is_some() {
                s.portal_wait = None;
            } else {
                let since = *s.portal_wait.get_or_insert(view.now);
                if view.now.saturating_sub(since) < PORTAL_HOLD {
                    if let Some(m) = &s.leader {
                        s.doing = Some(format!(
                            "Following {} to their last known location.",
                            m.name
                        ));
                    }
                    return false;
                }
            }
        }
        let (name, d) = match (s.reachable(), s.away) {
            (Some(m), Some(d)) if !s.settings.lead => (m.name.clone(), d),
            _ => return true,
        };
        s.following(&name, d);
        match walk {
            // Out of view it goes to the leader's place instead; next to a leader that stands,
            // it stands.
            Walk::Leader(id) => {
                target != Some(id)
                    || (d <= s.settings.range + SLACK && s.standing(view.now))
                    || s.stuck(view, d)
            }
            Walk::Around(to) => s
                .last_seen
                .is_some_and(|(p, _)| distance(&p, &to) > AROUND_AGAIN),
            // Back in view: it follows the leader itself.
            Walk::Place | Walk::LastSeen => target.is_some(),
        }
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        if s.settings.lead {
            s.doing = None;
            return None;
        }
        if s.reachable().is_none() {
            s.doing = s.waiting.clone();
            let (_, d) = s.last_sight(view)?;
            if view.now < s.move_again {
                return None;
            }
            let name = s.leader.as_ref().map(|m| m.name.clone())?;
            return Some(Want::because(format!(
                "{name} was last seen {} meters away.",
                metres(d)
            )));
        }
        let (range, again) = (s.settings.range, s.move_again);
        let m = s.leader.clone()?;
        let d = s.away?;
        if d <= range + SLACK {
            if s.heal.is_none() && s.buff.is_none() {
                s.doing = Some(format!("Next to {}.", m.name));
            }
            return None;
        }
        if view.now < again {
            return None;
        }
        Some(Want::because(format!(
            "{} is {} meters away.",
            m.name,
            metres(d)
        )))
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let range = s.settings.range;
        if let Some((to, d)) = s.last_sight(view) {
            let name = s.leader.as_ref().map_or("the leader", |m| m.name.as_str());
            let doing = format!("Moving to the last known location of {name}.");
            let what = format!("moving to the last known location of {name}");
            s.doing = Some(doing);
            s.walk = Some(Walk::LastSeen);
            return Step::Act(
                Action::command(
                    ActionKind::Move,
                    Some(AutoDomain::Nav),
                    C::from(Command::Walk {
                        to,
                        within: range,
                        drops: true,
                    }),
                    what,
                )
                .with_timeout(Duration::from_secs_f32((d + 20.0).min(120.0))),
            );
        }
        let (Some(m), Some(d)) = (s.leader.clone(), s.away) else {
            return Step::Working;
        };
        let Some(place) = m.place else {
            return Step::Working;
        };
        s.doing = Some(format!(
            "Following {}, {} meters behind.",
            m.name,
            metres(d)
        ));
        let what = format!("following {}", m.name);
        let me = view.world.position;
        s.stuck_at = s
            .stuck_at
            .filter(|p| me.is_some_and(|me| distance(p, &me) <= AROUND_AGAIN));
        let around = s.stuck_at.is_some();
        // In view, one follow that steers and keeps pace; else a move to where it is.
        if let Some(object) = m.id.filter(|_| m.in_view && !around) {
            s.stood = None;
            s.walk = Some(Walk::Leader(object));
            return Step::Act(
                Action::command(
                    ActionKind::Move,
                    Some(AutoDomain::Nav),
                    C::from(Command::Follow { object, range }),
                    what,
                )
                .with_timeout(FOLLOW_FOR),
            );
        }
        let (walk, command, secs) = if around {
            // The walking route goes round walls and through doors, slowly at worst.
            let to = Command::Walk {
                to: place,
                within: range,
                drops: true,
            };
            (Walk::Around(place), to, (d + 20.0).min(120.0))
        } else {
            let to = Command::MoveTo {
                object: None,
                place,
                range,
                drops: true,
            };
            (Walk::Place, to, (d / 2.0 + 5.0).clamp(10.0, 60.0))
        };
        s.walk = Some(walk);
        Step::Act(
            Action::command(
                ActionKind::Move,
                Some(AutoDomain::Nav),
                C::from(command),
                what,
            )
            .with_timeout(Duration::from_secs_f32(secs)),
        )
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        let walk = s.walk.take();
        s.portal_wait = None;
        // Done, or no way was found: the follow has the next go.
        let cut = matches!(answer, Answer::Failed(why)
            if [crate::GAVE_WAY, crate::LET_GO].contains(&why.as_str()));
        if matches!(walk, Some(Walk::Around(_))) && !cut {
            s.stuck_at = None;
        }
        if walk == Some(Walk::LastSeen) && !cut {
            if let Some((_, tries)) = &mut s.sight {
                *tries = match answer {
                    Answer::Done => SIGHT_TRIES,
                    Answer::Failed(why)
                        if why.contains("player_moving")
                            || why.contains(crate::activity::INTERRUPTED) =>
                    {
                        *tries
                    }
                    _ => *tries + 1,
                };
            }
        }
        match answer {
            Answer::Done => {}
            Answer::Refused(_) => s.move_again = view.now + crate::player_yield(),
            Answer::Failed(why) => {
                // The player moving the character ends a movement; the engine holds the next one
                // until they let go.
                let wait = if why.contains("player_moving") {
                    crate::player_yield()
                } else if why.contains(crate::activity::INTERRUPTED) {
                    let again = s
                        .cut_at
                        .replace(view.now)
                        .is_some_and(|t| view.now.saturating_sub(t) < CUT_TWICE);
                    if again {
                        crate::player_yield()
                    } else {
                        CUT_AGAIN
                    }
                } else if [crate::GAVE_WAY, crate::LET_GO, "lost"].contains(&why.as_str()) {
                    Duration::ZERO
                } else {
                    Duration::from_secs(2)
                };
                s.move_again = view.now + wait;
            }
            // A follow that ran its time is asked for again at once.
            Answer::TimedOut if matches!(walk, Some(Walk::Leader(_))) => {}
            Answer::TimedOut => s.move_again = view.now + Duration::from_secs(2),
        }
        After::More
    }

    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        s.walk = None;
        s.stood = None;
        s.stuck_at = None;
        s.heal = None;
        s.buff = None;
        s.stance_sent = false;
        s.doing = None;
        s.portal_wait = None;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.s.borrow_mut().notes)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        Report {
            settings: Some(s.settings.line()),
            doing: if s.settings.lead {
                Some("Leading.".to_owned())
            } else {
                s.doing.clone().or_else(|| s.waiting.clone())
            },
            notes: s.shown.iter().rev().take(3).rev().cloned().collect(),
            ..Report::default()
        }
    }
}

impl<C: From<Command>> Activity<C> for AssistHeal {
    fn log_cat(&self) -> LogCat {
        LogCat::Healing
    }

    fn id(&self) -> &str {
        "assist-heal"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Vitals
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Follow)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        s.heal = None;
        if !s.settings.assist || s.settings.lead || s.casts_wait(view) {
            return None;
        }
        let c = view.world.character.clone()?;
        let (m, target) = s.target().map(|(m, id)| (m.clone(), id))?;
        if s.away.is_some_and(|d| d > CAST_REACH) {
            return None;
        }
        let Some(vitals) = m.vitals else {
            s.note(format!(
                "Healing requires access to the vital statistics of {}. The character must be in your fellowship or active on another local client.",
                m.name
            ));
            return None;
        };
        if vitals.dead() {
            return None;
        }
        let casting = HealSettings {
            skill_margin: s.settings.skill_margin,
            ..HealSettings::default()
        };
        for v in Vital::ALL {
            let below = match v {
                Vital::Health => s.settings.heal_below,
                Vital::Stamina => s.settings.stamina_below,
                Vital::Mana => s.settings.mana_below,
            };
            let Some(pct) = vitals.percent(v) else {
                continue;
            };
            if pct >= below {
                continue;
            }
            match heal::spell_for_other(&c, &casting, v) {
                Ok(choice) => {
                    let Act::Cast(spell) = choice.act else {
                        continue;
                    };
                    if s.held.get(&spell).is_some_and(|t| view.now < *t) {
                        continue;
                    }
                    s.heal = Some(Planned {
                        spell,
                        name: choice.what.clone(),
                        target,
                        family: None,
                        lasts: None,
                    });
                    return Some(Want::because(format!(
                        "{}'s {} is at {pct} percent.",
                        m.name,
                        v.name()
                    )));
                }
                Err(why) => s.note(why.sentence()),
            }
        }
        None
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let (Some(c), Some(p)) = (view.world.character.clone(), s.heal.clone()) else {
            return Step::Working;
        };
        s.cast_step(&c, &p, view.now)
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        let p = s.heal.take();
        s.cast_answered(answer, p.as_ref(), view.now)
    }
}

impl<C: From<Command>> Activity<C> for AssistBuff {
    fn log_cat(&self) -> LogCat {
        LogCat::Buffing
    }

    fn id(&self) -> &str {
        "assist-buff"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Buffs
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Follow)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::BuffLanded]
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        s.buff = None;
        if !s.settings.assist || s.settings.lead || s.casts_wait(view) {
            return None;
        }
        let c = view.world.character.clone()?;
        let (m, target) = s.target().map(|(m, id)| (m.clone(), id))?;
        if s.away.is_some_and(|d| d > CAST_REACH) {
            return None;
        }
        if m.vitals.is_some_and(|v| v.dead()) {
            return None;
        }
        let casting = s.settings.casting();
        let cat = &c.book.catalogue;
        let names = s.settings.buffs.clone();
        for name in &names {
            let Some(key) = cat
                .family_named(name)
                .into_iter()
                .find(|k| k.aim == Aim::Other)
            else {
                continue;
            };
            let sp = match buff::choose(&c, key, &casting) {
                Ok((sp, _)) if s.held.get(&sp.id).is_none_or(|t| view.now >= *t) => sp,
                Ok(_) => match next_best(&c, key, &casting, &s.held, view.now) {
                    Some(sp) => sp,
                    None => continue,
                },
                Err(skip) => {
                    s.note(skip.sentence());
                    continue;
                }
            };
            let margin = buff::margin(sp.duration, s.settings.rebuff_before);
            // Its own client's word first, else this client's record of its casts.
            let left = match &m.buffs {
                Some(on) => on
                    .iter()
                    .filter(|b| b.category == key.category && b.difficulty >= sp.difficulty)
                    .map(|b| b.left.unwrap_or(Duration::MAX))
                    .max(),
                None => s
                    .cast_on
                    .get(&(m.name.to_lowercase(), key))
                    .and_then(|(at, lasts)| {
                        let gone = view.now.saturating_sub(*at);
                        match lasts {
                            None => Some(Duration::MAX),
                            Some(l) => l.checked_sub(gone),
                        }
                    }),
            };
            if left.is_some_and(|l| l > margin) {
                continue;
            }
            let family = cat
                .family(&key)
                .map_or(name.as_str(), |f| f.name.as_str())
                .to_owned();
            s.buff = Some(Planned {
                spell: sp.id,
                name: sp.name.clone(),
                target,
                family: Some(key),
                lasts: sp.duration,
            });
            let why = match left {
                Some(l) => format!("{family} on {} runs out in {}.", m.name, buff::about(l)),
                None => format!("{} has no {family}.", m.name),
            };
            return Some(Want::because(why));
        }
        None
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let (Some(c), Some(p)) = (view.world.character.clone(), s.buff.clone()) else {
            return Step::Working;
        };
        s.cast_step(&c, &p, view.now)
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        let p = s.buff.take();
        s.cast_answered(answer, p.as_ref(), view.now)
    }
}
