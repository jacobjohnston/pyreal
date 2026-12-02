//! Auto-Combat: fights the monsters near the character by the player's monster rules while the
//! player is at the keyboard, and Stay alive, which steps back when health falls fast.
//!
//! Every target, kill and monster left alone is kept by object id, never by name: two monsters
//! of one name are two fights, and each death the fights' events tell ends only that one's. The
//! rule for a monster's name says its priority (-1 leaves it alone), whether to attack it or only
//! debuff it, the damage type and the weapon, and the debuffs to cast first. A rule set to pick
//! its damage type asks [`Weaknesses`]; with nothing known it takes a fixed order.

pub mod rules;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use pyreal_plugin_api::combat::{CombatEvent, DamageType, Height, Side};
use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind};
use crate::activity::{Activity, After, Answer, Priority, Report, Signal, Step, View, Want};
use crate::character::{Character, School, Stance};
use crate::clock::Budget;
use crate::command::Command;
use crate::weakness::choose;
use crate::world::{Observation, Place};

pub use rules::{and_list, Debuff, MonsterRule, MonsterRules, WeaponChoice};

/// What a weapon is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arm {
    Melee,
    Missile,
    /// A wand, staff or orb.
    Caster,
    /// A thrown weapon or a grenade.
    Thrown,
}

/// A weapon or caster the character carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weapon {
    pub id: u32,
    pub name: String,
    pub arm: Arm,
    /// The damage type mask it strikes with, where known.
    pub damage: u32,
    /// The rending imbues it has (the game's imbue mask), where known.
    pub imbued: u32,
    /// It is in the character's hands.
    pub held: bool,
}

/// The shape of an attack spell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shape {
    Bolt,
    Streak,
    Arc,
    Ring,
}

/// What a combat spell does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpellKind {
    Attack(Shape, DamageType),
    /// A drain of the monster's health.
    Drain,
    /// A debuff; a vulnerability carries its type.
    Debuff(Debuff, Option<DamageType>),
}

/// A war, void or debuff spell the character knows.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatSpell {
    pub id: u32,
    pub name: String,
    pub kind: SpellKind,
    pub level: u32,
    pub difficulty: u32,
    pub school: School,
    pub mana: u32,
    /// How long a debuff lasts.
    pub duration: Option<Duration>,
}

/// A monster the client sees.
#[derive(Debug, Clone, PartialEq)]
pub struct Monster {
    pub id: u32,
    pub name: String,
    /// Metres from the character.
    pub distance: f32,
    /// Its health, 0 to 1, as the server last said.
    pub health: Option<f32>,
    /// Its most health, where an appraisal told it.
    pub max_health: Option<u32>,
    pub place: Option<Place>,
    /// Its weenie class id, as the server described it.
    pub wcid: Option<u32>,
    /// Its species (the game's creature type number), where an appraisal told it.
    pub species: Option<u32>,
    /// Whether a straight line from the character to it is clear of walls and objects, as a
    /// bolt or an arrow flies; `None` where the client can't tell.
    pub in_sight: Option<bool>,
}

impl Monster {
    /// In sight, or where that can't be told taken to be.
    #[must_use]
    pub fn seen(&self) -> bool {
        self.in_sight != Some(false)
    }
}

/// What a fixture on the way is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureKind {
    /// A door, standing open or shut.
    Door {
        open: bool,
    },
    /// A lever, which opens a door somewhere near.
    Lever,
    Portal,
}

/// A door, lever or portal near the character.
#[derive(Debug, Clone, PartialEq)]
pub struct Fixture {
    pub id: u32,
    pub name: String,
    pub kind: FixtureKind,
    pub place: Place,
    /// Metres from the character.
    pub distance: f32,
}

/// What the client sees of the fight this tick.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Field {
    /// The monsters within the client's sight, nearest first.
    pub monsters: Vec<Monster>,
    /// What the player has selected.
    pub selected: Option<u32>,
    pub weapons: Vec<Weapon>,
    /// The combat spells the character knows.
    pub spells: Vec<CombatSpell>,
    /// The doors, levers and portals near the character, nearest first.
    pub fixtures: Vec<Fixture>,
}

impl Field {
    #[must_use]
    pub fn monster(&self, id: u32) -> Option<&Monster> {
        self.monsters.iter().find(|m| m.id == id)
    }

    /// The weapon or caster held.
    #[must_use]
    pub fn held(&self) -> Option<&Weapon> {
        self.weapons
            .iter()
            .find(|w| w.held && w.arm != Arm::Caster)
            .or_else(|| self.weapons.iter().find(|w| w.held))
    }
}

/// What a weakness table says of a monster: the share of a blow of each damage type that gets
/// through its resistance and armour.
pub trait Weaknesses {
    /// The share of a blow of `damage` that gets through to `monster`, where it is known.
    fn share(&self, monster: &Monster, damage: DamageType) -> Option<f32>;

    /// The share of a spell of `damage`: its resistance alone, as armour does not stop a spell.
    fn spell_share(&self, monster: &Monster, damage: DamageType) -> Option<f32> {
        self.share(monster, damage)
    }

    /// The row in a sentence, for the Test button.
    fn says(&self, _monster: &Monster) -> Option<String> {
        None
    }
}

/// No table: every rule set to pick its damage type takes the fixed order.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTable;

impl Weaknesses for NoTable {
    fn share(&self, _: &Monster, _: DamageType) -> Option<f32> {
        None
    }
}

/// The damage type a rule set to pick fights `monster` with, of `can` (the types the character
/// can strike with): the one the table says gets through best, else the first of the fixed
/// order (nether first for a character of Void Magic and not War Magic).
#[must_use]
pub fn pick_damage(
    monster: &Monster,
    table: &dyn Weaknesses,
    can: &[DamageType],
    void_first: bool,
) -> Option<DamageType> {
    let order = choose::fixed_order(void_first);
    choose::best_type(can, &|t| table.share(monster, t), &order)
        .map(|p| p.damage)
        .or_else(|| order.into_iter().find(|t| can.contains(t)))
}

/// Auto-Combat's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatSettings {
    pub rules: MonsterRules,
    /// How far off a monster is fought, in metres.
    pub range: f32,
    pub height: Height,
    /// The power (melee) or accuracy (missile) of an attack, in percent.
    pub power: u8,
    /// The weapon fought with when a rule names none: by name, or what is held.
    pub weapon: Option<String>,
    /// The weapons a rule set to pick its weapon chooses from (every one carried when empty).
    pub weapons: Vec<String>,
    /// The caster taken up to debuff a monster fought with a weapon (the first carried when
    /// none is named).
    pub caster: Option<String>,
    /// Fight the monster the player selects first, unless one of higher priority is about.
    pub selected_first: bool,
    /// A spell is cast only when the skill is at least its difficulty and this much more.
    pub spell_margin: u32,
    /// Leave a monster alone whose health has not changed in this long of fighting it.
    pub give_up: Duration,
    /// Step back when health falls by this share of its most within `retreat_within`...
    pub retreat_drop: f32,
    pub retreat_within: Duration,
    /// ...and is under this share.
    pub retreat_under: f32,
    /// After stepping back, fight again once health is back over this share.
    pub resume_at: f32,
    /// How far to step back, in metres, when no calm place is known.
    pub retreat_metres: f32,
}

impl Default for CombatSettings {
    fn default() -> Self {
        Self {
            rules: MonsterRules::default(),
            range: 20.0,
            height: Height::High,
            power: 85,
            weapon: None,
            weapons: Vec::new(),
            caster: None,
            selected_first: true,
            spell_margin: 20,
            give_up: Duration::from_secs(60),
            retreat_drop: 0.25,
            retreat_within: Duration::from_secs(4),
            retreat_under: 0.6,
            resume_at: 0.8,
            retreat_metres: 20.0,
        }
    }
}

impl CombatSettings {
    /// The settings in a line, for the row.
    #[must_use]
    pub fn line(&self) -> String {
        let rules = match self.rules.named() {
            0 => "No monster rules.".to_owned(),
            1 => "1 monster rule.".to_owned(),
            n => format!("{n} monster rules."),
        };
        let d = self.rules.default_rule();
        let other = if d.ignores() {
            "Anything else: leave it alone."
        } else if d.attack {
            "Anything else: fight."
        } else {
            "Anything else: debuff only."
        };
        format!(
            "{rules} {other} Attacks {} at {} percent power within {} metres.",
            self.height.key(),
            self.power,
            self.range.round()
        )
    }
}

/// How long a debuff is taken to last when its spell does not say.
const DEBUFF_LASTS: Duration = Duration::from_secs(60);
/// A resisted debuff is tried again after this long.
const DEBUFF_RETRY: Duration = Duration::from_secs(5);
/// A monster that cannot be fought is left alone this long.
const LEAVE_FOR: Duration = Duration::from_secs(300);
/// Failed attacks in a row before a monster is left alone.
const TRIES: u32 = 3;
/// A place with no monster this near is calm, in metres.
const CALM: f32 = 15.0;
/// A gap this long between the fight's steps is a pause, not time spent on the monster.
const PAUSED: Duration = Duration::from_secs(5);
/// How far past an area's edge a monster is still fought, metres.
const BOUND_MARGIN: f32 = 5.0;
/// How near a monster out of sight a walk round to it comes, metres.
const APPROACH: f32 = 2.0;
/// After stepping back, the longest wait before fighting again.
const RECOVER_FOR: Duration = Duration::from_secs(30);

/// What the fight sent last, for its answer.
#[derive(Debug, Clone, PartialEq)]
enum Sent {
    Wield {
        id: u32,
        back: bool,
    },
    Ready,
    Attack(u32),
    Debuff {
        target: u32,
        spell: u32,
        debuff: Debuff,
    },
    Bolt(u32),
    Retreat,
    /// A weapon appraised to read its damage.
    Appraise(u32),
    /// A walk round to a monster out of sight.
    Approach(u32),
}

/// What Auto-Combat and Stay alive share.
struct State {
    settings: CombatSettings,
    table: Box<dyn Weaknesses>,
    target: Option<Target>,
    /// Monsters dead, by id.
    dead: BTreeSet<u32>,
    /// Monsters left alone, by id, until when and why.
    left: BTreeMap<u32, (Duration, String)>,
    /// Debuffs on each monster, by id, until when.
    debuffed: BTreeMap<u32, BTreeMap<Debuff, Duration>>,
    /// Debuffs resisted or failed on each monster, to cast again.
    retry: BTreeSet<(u32, Debuff)>,
    /// The weapon put away to debuff, to take up again.
    put_back: Option<u32>,
    /// A weapon just taken up, until the field shows it held, and since when.
    taking_up: Option<(u32, Duration)>,
    /// Weapons appraised for their damage, once each.
    appraised: BTreeSet<u32>,
    sent: Option<Sent>,
    /// The last debuff cast, for a resist that follows.
    last_debuff: Option<(u32, Debuff)>,
    kills: u64,
    /// Kills of the session, by id, newest last.
    killed: VecDeque<u32>,
    doing: Option<String>,
    warning: bool,
    notes: Vec<String>,
    shown: Vec<String>,
    /// Each kill's line for the log, said every time.
    kill_lines: Vec<String>,
    /// Health's share over the last few seconds.
    vitals: VecDeque<(Duration, f32)>,
    /// The last place with no monster near.
    calm: Option<Place>,
    /// Stepped back: fight again once recovered, or at this time.
    recovering: Option<Duration>,
    retreats: u32,
    /// When the fight's target was last killed, so the row says so a moment.
    killed_at: Option<Duration>,
    /// The area hunted: monsters farther across from its middle are not fought.
    bounds: Option<(Place, f32)>,
    /// Test Mode: say what would be fought, and fight nothing.
    test: bool,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("target", &self.target)
            .field("kills", &self.kills)
            .finish_non_exhaustive()
    }
}

/// The monster being fought.
#[derive(Debug, Clone, PartialEq)]
struct Target {
    id: u32,
    name: String,
    since: Duration,
    /// Its health and when it last changed.
    health: Option<f32>,
    health_at: Duration,
    /// When the fight last took a step against it.
    stepped: Duration,
    failed: u32,
}

type Shared = Rc<RefCell<State>>;

/// Auto-Combat's two activities on one shared state, and a handle the client keeps to change
/// the rules and to ask what a monster would get.
pub fn auto_combat<C: From<Command> + 'static>(
    settings: CombatSettings,
) -> (Vec<Box<dyn Activity<C>>>, CombatHandle) {
    let s: Shared = Rc::new(RefCell::new(State {
        settings,
        table: Box::new(NoTable),
        target: None,
        dead: BTreeSet::new(),
        left: BTreeMap::new(),
        debuffed: BTreeMap::new(),
        retry: BTreeSet::new(),
        put_back: None,
        taking_up: None,
        appraised: BTreeSet::new(),
        sent: None,
        last_debuff: None,
        kills: 0,
        killed: VecDeque::new(),
        doing: None,
        warning: false,
        notes: Vec::new(),
        shown: Vec::new(),
        kill_lines: Vec::new(),
        vitals: VecDeque::new(),
        calm: None,
        recovering: None,
        retreats: 0,
        killed_at: None,
        bounds: None,
        test: false,
    }));
    (
        vec![
            Box::new(StayAlive { s: Rc::clone(&s) }),
            Box::new(AutoCombat { s: Rc::clone(&s) }),
        ],
        CombatHandle { s },
    )
}

/// The client's hold on Auto-Combat: its rules, the weakness table, and the Test button.
#[derive(Debug, Clone)]
pub struct CombatHandle {
    s: Shared,
}

impl CombatHandle {
    #[must_use]
    pub fn settings(&self) -> CombatSettings {
        self.s.borrow().settings.clone()
    }

    /// The player changed the rules.
    pub fn set_rules(&self, rules: MonsterRules) {
        self.s.borrow_mut().settings.rules = rules;
    }

    pub fn set_settings(&self, settings: CombatSettings) {
        self.s.borrow_mut().settings = settings;
    }

    /// Where a rule set to pick its damage type looks.
    pub fn set_weaknesses(&self, table: Box<dyn Weaknesses>) {
        self.s.borrow_mut().table = table;
    }

    /// Fight only monsters within `radius` metres across of `centre`, or anywhere with `None`.
    pub fn set_bounds(&self, bounds: Option<(Place, f32)>) {
        self.s.borrow_mut().bounds = bounds;
    }

    /// Test Mode: say what would be fought, and fight nothing.
    pub fn set_test(&self, test: bool) {
        let mut s = self.s.borrow_mut();
        s.test = test;
        s.target = None;
    }

    #[must_use]
    pub fn testing(&self) -> bool {
        self.s.borrow().test
    }

    /// The monster being fought, by id.
    #[must_use]
    pub fn target(&self) -> Option<u32> {
        self.s.borrow().target.as_ref().map(|t| t.id)
    }

    /// The character's kills since Auto-Combat began, by id, newest last.
    #[must_use]
    pub fn killed(&self) -> Vec<u32> {
        self.s.borrow().killed.iter().copied().collect()
    }

    /// What Auto-Combat would do with `monster`, in sentences, for the Test button.
    #[must_use]
    pub fn test(&self, monster: &Monster, field: &Field, c: Option<&Character>) -> Vec<String> {
        let s = self.s.borrow();
        let rule = s.settings.rules.rule_for(&monster.name);
        let mut out = vec![format!(
            "{}: the rule for {} decides. {}",
            monster.name,
            rule.title(),
            rule.sentence()
        )];
        if rule.ignores() {
            return out;
        }
        if let Some((_, why)) = s.left.get(&monster.id) {
            out.push(format!("It is being left alone now: {why}"));
        }
        let damage = s.damage_for(monster, rule, field, c);
        let weapon = s.weapon_for(monster, rule, field, damage);
        match weapon.map(|w| (w, w.arm)) {
            Some((w, Arm::Caster)) => match damage.and_then(|d| s.attack_spell(d, field, c)) {
                Some(sp) => out.push(format!(
                    "It would be fought with {} from the {}.",
                    sp.name, w.name
                )),
                None => out.push(format!(
                    "The {} is held, and no attack spell you know is castable now.",
                    w.name
                )),
            },
            Some((w, _)) => out.push(format!(
                "It would be fought with the {}, {} at {} percent power.",
                w.name,
                rule.height.unwrap_or(s.settings.height).key(),
                rule.power.unwrap_or(s.settings.power)
            )),
            None => out.push("It would be fought with whatever is in your hands.".into()),
        }
        if let Some(d) = damage {
            let how = if rule.damage.is_some() {
                "as the rule says"
            } else if s.table.share(monster, d).is_some()
                || s.table.spell_share(monster, d).is_some()
            {
                "as the weakness table says"
            } else {
                "the first of the fixed order you can strike with"
            };
            out.push(format!("Damage: {}, {how}.", d.name().to_lowercase()));
        }
        if let Some(said) = s.table.says(monster) {
            out.push(format!("The weakness table: {said}"));
        }
        if rule.damage.is_none() {
            if let Some((b, _, _)) =
                choose::best_bomb(&field.weapons, &|t| s.table.share(monster, t))
            {
                out.push(format!("Its best bomb is the {}.", b.name));
            }
        }
        let debuffs = s.debuffs_due(monster, rule, field, c, Duration::ZERO, damage);
        if !debuffs.is_empty() {
            let names: Vec<&str> = debuffs.iter().map(|(_, sp)| sp.name.as_str()).collect();
            out.push(format!("First it would cast {}.", and_list(&names)));
        }
        out
    }
}

impl State {
    /// This tick's fight events read once: kills end fights, resists undo a debuff.
    fn read(&mut self, w: &Observation, now: Duration) {
        for e in &w.combat {
            match e {
                CombatEvent::Kill { id, name, own } => {
                    self.dead.insert(*id);
                    self.debuffed.remove(id);
                    if *own {
                        self.kills += 1;
                        self.kill_lines.push(format!("Killed {name}."));
                        self.killed.push_back(*id);
                        if self.killed.len() > 100 {
                            self.killed.pop_front();
                        }
                    }
                    if self.target.as_ref().is_some_and(|t| t.id == *id) {
                        self.target = None;
                        self.killed_at = Some(now);
                        self.doing = Some(if *own {
                            format!("Killed {name}.")
                        } else {
                            format!("{name} died.")
                        });
                    }
                }
                CombatEvent::Resisted {
                    side: Side::Dealt,
                    other: Some(id),
                    ..
                } => {
                    if let Some((m, d)) = self.last_debuff {
                        if m == *id {
                            self.debuffed
                                .entry(m)
                                .or_default()
                                .insert(d, now + DEBUFF_RETRY);
                            self.retry.insert((m, d));
                        }
                    }
                }
                CombatEvent::Health { id, fraction } if *fraction <= 0.0 => {
                    self.dead.insert(*id);
                }
                _ => {}
            }
        }
        // A monster gone from sight is forgotten, save that it died.
        if let Some(f) = &w.field {
            let seen: BTreeSet<u32> = f.monsters.iter().map(|m| m.id).collect();
            self.debuffed.retain(|id, _| seen.contains(id));
            self.retry.retain(|(id, _)| seen.contains(id));
            self.left
                .retain(|id, (until, _)| seen.contains(id) && now < *until);
            self.dead
                .retain(|id| seen.contains(id) || self.killed.contains(id));
        }
    }

    /// The monster to fight within range and the area hunted: the highest priority, of those
    /// one in a straight line of sight before one behind a wall, then the nearest; the one fought
    /// now stays unless one of higher priority comes, or it has gone out of sight and one of its
    /// priority is in sight; the player's selection first.
    fn choose(&self, field: &Field) -> Option<(Monster, i32)> {
        let rules = &self.settings.rules;
        let free = |m: &&Monster| {
            m.distance <= self.settings.range
                && !self.dead.contains(&m.id)
                && !self.left.contains_key(&m.id)
                && m.health.is_none_or(|h| h > 0.0)
                && self.bounds.as_ref().is_none_or(|(c, r)| {
                    m.place
                        .as_ref()
                        .is_none_or(|p| p.across(c) <= r + BOUND_MARGIN)
                })
        };
        let mut best: Option<(&Monster, i32)> = None;
        for m in field.monsters.iter().filter(free) {
            let p = rules.rule_for(&m.name).priority;
            if p < 0 {
                continue;
            }
            let better = best.is_none_or(|(b, bp)| {
                p > bp
                    || (p == bp && m.seen() && !b.seen())
                    || (p == bp
                        && m.seen() == b.seen()
                        && (m.distance < b.distance || (m.distance == b.distance && m.id < b.id)))
            });
            if better {
                best = Some((m, p));
            }
        }
        let (b, bp) = best?;
        if self.settings.selected_first {
            if let Some(sel) = field
                .selected
                .and_then(|id| field.monster(id))
                .filter(|m| free(m))
            {
                let p = rules.rule_for(&sel.name).priority;
                if p >= bp {
                    return Some((sel.clone(), p));
                }
            }
        }
        if let Some(cur) = self
            .target
            .as_ref()
            .and_then(|t| field.monster(t.id))
            .filter(|m| free(m))
        {
            let p = rules.rule_for(&cur.name).priority;
            if p > bp || (p == bp && (cur.seen() || !b.seen())) {
                return Some((cur.clone(), p));
            }
        }
        Some((b.clone(), bp))
    }

    /// The damage types the character can strike with now: its weapons' and its attack
    /// spells'.
    fn can_strike(&self, field: &Field, c: Option<&Character>) -> Vec<DamageType> {
        let mut out: Vec<DamageType> = Vec::new();
        for w in &field.weapons {
            if w.arm == Arm::Caster {
                continue;
            }
            for t in DamageType::ELEMENTS {
                if w.damage & t.mask() != 0 && !out.contains(&t) {
                    out.push(t);
                }
            }
        }
        for sp in &field.spells {
            if let SpellKind::Attack(_, t) = sp.kind {
                if self.castable(sp, c) && !out.contains(&t) {
                    out.push(t);
                }
            }
        }
        out
    }

    fn castable(&self, sp: &CombatSpell, c: Option<&Character>) -> bool {
        c.is_none_or(|c| {
            let k = c.skill(sp.school.skill());
            k.trained && k.current >= sp.difficulty + self.settings.spell_margin
        })
    }

    /// The damage type `monster` is fought with: the rule's, else picked.
    fn damage_for(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &Field,
        c: Option<&Character>,
    ) -> Option<DamageType> {
        if rule.damage.is_some() {
            return rule.damage;
        }
        if let Some(p) = self.by_row(monster, rule, field, c) {
            return Some(p.damage);
        }
        pick_damage(
            monster,
            self.table.as_ref(),
            &self.can_strike(field, c),
            Self::void_first(c),
        )
    }

    fn void_first(c: Option<&Character>) -> bool {
        c.is_some_and(|c| {
            !c.skill(School::War.skill()).trained && c.skill(School::Void.skill()).trained
        })
    }

    /// A rule set to pick, by the table's row for `monster`: with a caster, the castable
    /// element that gets through best; with a weapon, the type it strikes best with. `None` with
    /// no row or nothing in it to strike with.
    fn by_row(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &Field,
        c: Option<&Character>,
    ) -> Option<choose::Pick> {
        if rule.damage.is_some() {
            return None;
        }
        let order = choose::fixed_order(Self::void_first(c));
        let hit = |t| self.table.share(monster, t);
        match self.fought_with(monster, rule, field)? {
            w if w.arm == Arm::Caster => {
                let mut can: Vec<DamageType> = Vec::new();
                for sp in &field.spells {
                    if let SpellKind::Attack(Shape::Bolt | Shape::Streak, t) = sp.kind {
                        if self.castable(sp, c) && !can.contains(&t) {
                            can.push(t);
                        }
                    }
                }
                choose::best_type(&can, &|t| self.table.spell_share(monster, t), &order)
            }
            w => {
                let (damage, _) = choose::weapon_worth(w, &hit)?;
                let mut can: Vec<DamageType> = Vec::new();
                for w in field.weapons.iter().filter(|w| w.arm != Arm::Caster) {
                    for t in DamageType::ELEMENTS {
                        if w.damage & t.mask() != 0 && !can.contains(&t) {
                            can.push(t);
                        }
                    }
                }
                let p = choose::best_type(&can, &hit, &order)?;
                Some(choose::Pick {
                    damage,
                    share: hit(damage).unwrap_or(p.share),
                    clearly: p.clearly && p.damage == damage,
                })
            }
        }
    }

    /// The weapons a rule set to pick its weapon chooses from: the listed ones, or every one
    /// carried when none is listed.
    fn listed<'f>(&self, field: &'f Field) -> impl Iterator<Item = &'f Weapon> + use<'f, '_> {
        field.weapons.iter().filter(|w| {
            w.arm != Arm::Caster
                && (self.settings.weapons.is_empty()
                    || self
                        .settings
                        .weapons
                        .iter()
                        .any(|n| n.trim().eq_ignore_ascii_case(&w.name)))
        })
    }

    /// The weapon or caster a rule fights `monster` with before its damage type is known: the
    /// named one, the best listed one by the table's row, the settings' weapon, else what is held.
    fn fought_with<'f>(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &'f Field,
    ) -> Option<&'f Weapon> {
        let named = |n: &str| {
            field
                .weapons
                .iter()
                .find(|w| w.name.eq_ignore_ascii_case(n.trim()))
        };
        match &rule.weapon {
            WeaponChoice::Named(n) => named(n).or_else(|| field.held()),
            WeaponChoice::Auto => {
                choose::best_weapon(self.listed(field), &|t| self.table.share(monster, t))
                    .map(|(w, _, _)| w)
                    .or_else(|| field.held())
            }
            WeaponChoice::Default => self
                .settings
                .weapon
                .as_deref()
                .and_then(named)
                .or_else(|| field.held()),
        }
    }

    /// The weapon a rule fights with: the named one, the best of the list by the table's row
    /// (for a rule that picks its damage) or else for the damage, the settings' weapon, else
    /// what is held.
    fn weapon_for<'f>(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &'f Field,
        damage: Option<DamageType>,
    ) -> Option<&'f Weapon> {
        if rule.weapon == WeaponChoice::Auto {
            if rule.damage.is_none() {
                if let Some((w, _, _)) =
                    choose::best_weapon(self.listed(field), &|t| self.table.share(monster, t))
                {
                    return Some(w);
                }
            }
            let score = |w: &Weapon| {
                let m = damage.map_or(0, DamageType::mask);
                u32::from(w.damage & m != 0) * 2 + u32::from(w.imbued & m != 0) * 3
            };
            return self
                .listed(field)
                .max_by_key(|w| (score(w), w.held, std::cmp::Reverse(w.id)))
                .or_else(|| field.held());
        }
        self.fought_with(monster, rule, field)
    }

    /// The best attack spell of `damage` the character casts reliably now.
    fn attack_spell<'f>(
        &self,
        damage: DamageType,
        field: &'f Field,
        c: Option<&Character>,
    ) -> Option<&'f CombatSpell> {
        field
            .spells
            .iter()
            .filter(|sp| {
                matches!(sp.kind, SpellKind::Attack(Shape::Bolt | Shape::Streak, t) if t == damage)
                    && self.castable(sp, c)
            })
            .max_by_key(|sp| {
                (
                    sp.level,
                    sp.kind == SpellKind::Attack(Shape::Bolt, damage),
                    sp.id,
                )
            })
    }

    /// The caster to debuff with: the one held, the one the settings name, else the first.
    fn caster<'f>(&self, field: &'f Field) -> Option<&'f Weapon> {
        let casters = || field.weapons.iter().filter(|w| w.arm == Arm::Caster);
        casters()
            .find(|w| w.held)
            .or_else(|| {
                self.settings
                    .caster
                    .as_deref()
                    .and_then(|n| casters().find(|w| w.name.eq_ignore_ascii_case(n.trim())))
            })
            .or_else(|| casters().next())
    }

    /// The debuffs the rule wants on `monster` that are due, each with its spell, in the rule's
    /// order, the vulnerability first when the table's best type is clearly better.
    fn debuffs_due<'f>(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &'f Field,
        c: Option<&Character>,
        now: Duration,
        damage: Option<DamageType>,
    ) -> Vec<(Debuff, &'f CombatSpell)> {
        if rule.debuffs.is_empty()
            || (rule.debuff_over > 0 && monster.max_health.is_some_and(|h| h < rule.debuff_over))
        {
            return Vec::new();
        }
        let on = self.debuffed.get(&monster.id);
        // The vulnerability goes first when the table's best type is clearly better.
        let mut order = rule.debuffs.clone();
        if let Some(i) = order.iter().position(|d| *d == Debuff::Vulnerability) {
            if i > 0
                && self
                    .by_row(monster, rule, field, c)
                    .is_some_and(|p| p.clearly)
            {
                let v = order.remove(i);
                order.insert(0, v);
            }
        }
        order
            .iter()
            .filter(|d| on.and_then(|m| m.get(d)).is_none_or(|until| now >= *until))
            .filter_map(|d| {
                let want = d.family(damage.unwrap_or(DamageType::Fire))?;
                let sp = field
                    .spells
                    .iter()
                    .filter(|sp| {
                        matches!(sp.kind, SpellKind::Debuff(k, _) if k == *d)
                            && crate::character::base_name(&sp.name).eq_ignore_ascii_case(want)
                            && self.castable(sp, c)
                    })
                    .max_by_key(|sp| (sp.level, sp.id))?;
                Some((*d, sp))
            })
            .collect()
    }

    /// Whether a debuff of `wanted` on `id` waits to be cast again.
    fn retrying(&self, id: u32, wanted: &[Debuff]) -> bool {
        wanted.iter().any(|d| self.retry.contains(&(id, *d)))
    }

    fn note(&mut self, line: String) {
        if !self.notes.contains(&line) {
            self.notes.push(line);
        }
    }

    fn say(&mut self, doing: String, warning: bool) {
        self.doing = Some(doing);
        self.warning = warning;
    }

    /// Leave `id` alone a while, and why.
    fn leave(&mut self, id: u32, name: &str, now: Duration, why: &str) {
        self.left.insert(id, (now + LEAVE_FOR, why.to_owned()));
        if self.target.as_ref().is_some_and(|t| t.id == id) {
            self.target = None;
        }
        self.note(format!("{name} is left alone for 5 minutes: {why}"));
    }
}

/// Into the stance of what is held: from another fighting stance by way of peace, as asking
/// for combat while already in one changes nothing.
fn ready<C: From<Command>>(s: &mut State, c: Option<&Character>, what: &str) -> Action<C> {
    if c.is_some_and(|c| c.stance != Stance::Peace) {
        s.sent = Some(Sent::Ready);
        return act(
            ActionKind::Mode,
            AutoDomain::Combat,
            Command::Fight(false),
            "to peace, to change stance",
        );
    }
    s.sent = Some(Sent::Ready);
    act(ActionKind::Mode, AutoDomain::Combat, Command::Ready, what)
}

fn act<C: From<Command>>(
    kind: ActionKind,
    domain: AutoDomain,
    c: Command,
    what: &str,
) -> Action<C> {
    Action::command(kind, Some(domain), C::from(c), what)
}

/// Fighting by the monster rules.
#[derive(Debug)]
pub struct AutoCombat {
    s: Shared,
}

impl<C: From<Command>> Activity<C> for AutoCombat {
    fn id(&self) -> &str {
        "auto-combat"
    }

    fn name(&self) -> &str {
        "Auto-Combat"
    }

    fn priority(&self) -> Priority {
        Priority::Combat
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Combat)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::TargetHealth, Signal::Experience, Signal::Moved]
    }

    fn see(&mut self, view: &View<'_>) {
        self.s.borrow_mut().read(view.world, view.now);
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let field = view.world.field.clone()?;
        if let Some(until) = s.recovering {
            let health = view
                .world
                .character
                .as_ref()
                .map_or(1.0, |c| share(c.health));
            if health < s.settings.resume_at && now < until {
                s.say("Waiting to recover before fighting again.".into(), true);
                return None;
            }
            s.recovering = None;
        }
        let Some((m, p)) = s.choose(&field) else {
            if s.put_back.is_some() {
                return Some(Want::because("Taking up the weapon put away to debuff."));
            }
            let shown_kill = s
                .killed_at
                .is_some_and(|t| now.saturating_sub(t) < Duration::from_secs(3));
            s.target = None;
            if !shown_kill {
                let d = if field.monsters.is_empty() {
                    "No monsters in sight.".to_owned()
                } else {
                    "No monster in range to fight.".to_owned()
                };
                s.say(d, false);
            }
            return None;
        };
        if s.test {
            let seen = if m.seen() { "" } else { ", out of sight" };
            s.note(format!(
                "Test Mode: would fight {} (priority {p}{seen}).",
                m.name
            ));
            s.say(format!("Test Mode: would fight {}.", m.name), false);
            s.target = None;
            return None;
        }
        if s.target.as_ref().is_none_or(|t| t.id != m.id) {
            s.target = Some(Target {
                id: m.id,
                name: m.name.clone(),
                since: now,
                health: m.health,
                health_at: now,
                stepped: now,
                failed: 0,
            });
        }
        Some(Want::because(format!(
            "{} is {} metres off, priority {p}.",
            m.name,
            m.distance.round()
        )))
    }

    #[allow(clippy::too_many_lines)]
    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let Some(field) = view.world.field.clone() else {
            return Step::Working;
        };
        let c = view.world.character.clone();
        let c = c.as_deref();
        // Back to the weapon put away to debuff, once nothing is left to debuff with it.
        let Some(t) = s.target.clone() else {
            if let Some(back) = s.put_back {
                if c.is_none_or(|c| c.items_ready) {
                    s.sent = Some(Sent::Wield {
                        id: back,
                        back: true,
                    });
                    return Step::Act(act(
                        ActionKind::Use,
                        AutoDomain::Combat,
                        Command::Wield(back),
                        "taking up the weapon again",
                    ));
                }
                return Step::Working;
            }
            return Step::Done("no monster to fight".into());
        };
        let Some(m) = field.monster(t.id).cloned() else {
            s.target = None;
            return Step::Done(format!("{} is gone", t.name));
        };
        // A monster whose health never changes while it is fought is out of reach; a pause in
        // the fight (the player away, another activity's turn) is not time spent on it.
        if now.saturating_sub(t.stepped) > PAUSED {
            if let Some(tt) = s.target.as_mut() {
                tt.since = now;
                tt.health_at = now;
            }
        }
        if let Some(tt) = s.target.as_mut() {
            tt.stepped = now;
        }
        let t = s.target.clone().unwrap_or(t);
        if m.health != t.health {
            if let Some(tt) = s.target.as_mut() {
                tt.health = m.health;
                tt.health_at = now;
            }
        } else if now.saturating_sub(t.health_at) >= s.settings.give_up
            && now.saturating_sub(t.since) >= s.settings.give_up
        {
            let secs = s.settings.give_up.as_secs();
            s.leave(
                m.id,
                &m.name,
                now,
                &format!("its health has not changed in {secs} seconds."),
            );
            return Step::Done("gave up on the monster".into());
        }
        // What was just taken up shows held a moment later: until then nothing is decided on it.
        if let Some((id, since)) = s.taking_up {
            let shown = field.weapons.iter().any(|w| w.id == id && w.held);
            if !shown && now.saturating_sub(since) < Duration::from_secs(2) {
                return Step::Working;
            }
            s.taking_up = None;
        }
        // A monster behind a wall is walked round to until it is in sight: a bolt or an arrow
        // would hit the wall.
        if let (Some(false), Some(place)) = (m.in_sight, m.place) {
            s.sent = Some(Sent::Approach(m.id));
            s.say(format!("Going round to {}, out of sight.", m.name), false);
            return Step::Act(act(
                ActionKind::Move,
                AutoDomain::Nav,
                Command::Walk {
                    to: place,
                    within: APPROACH,
                },
                &format!("going round to {}", m.name),
            ));
        }
        let rule = s.settings.rules.rule_for(&m.name).clone();
        // A listed weapon whose damage is not known yet is appraised once, so the table can
        // choose among them.
        if (rule.damage.is_none() || rule.weapon == WeaponChoice::Auto)
            && DamageType::ELEMENTS
                .iter()
                .any(|t| s.table.share(&m, *t).is_some())
        {
            let unread = s
                .listed(&field)
                .find(|w| w.damage == 0 && !s.appraised.contains(&w.id))
                .map(|w| (w.id, w.name.clone()));
            if let Some((id, name)) = unread {
                s.appraised.insert(id);
                s.sent = Some(Sent::Appraise(id));
                s.say(format!("Reading the damage of the {name}."), false);
                return Step::Act(
                    Action::command(
                        ActionKind::Use,
                        None,
                        C::from(Command::Appraise(id)),
                        format!("reading the damage of the {name}"),
                    )
                    .routine(),
                );
            }
        }
        let damage = s.damage_for(&m, &rule, &field, c);
        let weapon = s.weapon_for(&m, &rule, &field, damage).cloned();
        // Debuffs first, from a caster.
        let due = s.debuffs_due(&m, &rule, &field, c, now, damage);
        // Debuffs wait for mana only on a monster the rule says only to debuff; any other is
        // fought without them meanwhile.
        let short = due
            .first()
            .is_some_and(|(_, sp)| c.is_some_and(|c| c.mana.0 < sp.mana));
        if short {
            if !rule.attack {
                s.say(format!("Waiting for mana to debuff {}.", m.name), true);
                return Step::Working;
            }
            s.note("Mana ran short for a debuff, so the monster is fought without it.".into());
        }
        if let Some((d, sp)) = due
            .first()
            .filter(|_| !short)
            .map(|(d, sp)| (*d, (*sp).clone()))
        {
            match s.caster(&field).cloned() {
                Some(caster) if !caster.held => {
                    if c.is_some_and(|c| !c.items_ready) {
                        return Step::Working;
                    }
                    if s.put_back.is_none() {
                        s.put_back = field.held().filter(|w| w.arm != Arm::Caster).map(|w| w.id);
                    }
                    s.say(
                        format!("Taking up the {} to debuff {}.", caster.name, m.name),
                        false,
                    );
                    s.sent = Some(Sent::Wield {
                        id: caster.id,
                        back: false,
                    });
                    return Step::Act(act(
                        ActionKind::Use,
                        AutoDomain::Combat,
                        Command::Wield(caster.id),
                        &format!("taking up the {} to debuff", caster.name),
                    ));
                }
                Some(_) => {
                    if c.is_some_and(|c| c.stance != Stance::Magic) {
                        return Step::Act(ready(&mut s, c, "into the magic stance"));
                    }
                    s.say(format!("Casting {} on {}.", sp.name, m.name), false);
                    s.sent = Some(Sent::Debuff {
                        target: m.id,
                        spell: sp.id,
                        debuff: d,
                    });
                    s.last_debuff = Some((m.id, d));
                    return Step::Act(act(
                        ActionKind::Cast,
                        AutoDomain::Combat,
                        Command::Cast {
                            spell: sp.id,
                            target: Some(m.id),
                        },
                        &format!("casting {} on {}", sp.name, m.name),
                    ));
                }
                None => {
                    let names: Vec<&str> = due.iter().map(|(d, _)| d.name()).collect();
                    s.note(format!(
                        "No caster is carried, so {} is not cast.",
                        and_list(&names)
                    ));
                }
            }
        }
        if !rule.attack {
            if (!due.is_empty() && !short) || s.retrying(m.id, &rule.debuffs) {
                s.say(format!("Waiting to debuff {} again.", m.name), false);
                return Step::Working;
            }
            s.leave(
                m.id,
                &m.name,
                now,
                "its rule says only to debuff it, and it is debuffed.",
            );
            return Step::Done("debuffed".into());
        }
        // The weapon this rule fights with, taken up (the one put away to debuff comes first).
        let want = s
            .put_back
            .and_then(|id| field.weapons.iter().find(|w| w.id == id).cloned())
            .filter(|_| rule.weapon == WeaponChoice::Default)
            .or(weapon);
        if let Some(w) = want.as_ref().filter(|w| !w.held) {
            if c.is_some_and(|c| !c.items_ready) {
                return Step::Working;
            }
            let back = s.put_back == Some(w.id);
            s.say(format!("Taking up the {} for {}.", w.name, m.name), false);
            s.sent = Some(Sent::Wield { id: w.id, back });
            return Step::Act(act(
                ActionKind::Use,
                AutoDomain::Combat,
                Command::Wield(w.id),
                &format!("taking up the {}", w.name),
            ));
        }
        let held = field.held().cloned();
        let stance_ok = c.is_none_or(|c| match held.as_ref().map(|w| w.arm) {
            Some(Arm::Caster) => c.stance == Stance::Magic,
            Some(Arm::Missile | Arm::Thrown) => c.stance == Stance::Missile,
            _ => c.stance == Stance::Melee,
        });
        if !stance_ok {
            return Step::Act(ready(&mut s, c, "into the combat stance"));
        }
        if held.as_ref().is_some_and(|w| w.arm == Arm::Caster) {
            let Some(sp) = damage.and_then(|d| s.attack_spell(d, &field, c)).cloned() else {
                s.leave(
                    m.id,
                    &m.name,
                    now,
                    "no attack spell you know is castable now.",
                );
                return Step::Done("no spell".into());
            };
            if c.is_some_and(|c| c.mana.0 < sp.mana) {
                s.say(format!("Waiting for mana to cast {}.", sp.name), true);
                return Step::Working;
            }
            s.say(format!("Casting {} at {}.", sp.name, m.name), false);
            s.sent = Some(Sent::Bolt(m.id));
            return Step::Act(act(
                ActionKind::Cast,
                AutoDomain::Combat,
                Command::Cast {
                    spell: sp.id,
                    target: Some(m.id),
                },
                &format!("casting {} at {}", sp.name, m.name),
            ));
        }
        let height = rule.height.unwrap_or(s.settings.height);
        let power = rule.power.unwrap_or(s.settings.power).min(100);
        let with = held
            .as_ref()
            .map_or_else(|| "bare hands".to_owned(), |w| format!("the {}", w.name));
        s.say(
            format!(
                "Fighting {} ({} metres) with {with}.",
                m.name,
                m.distance.round()
            ),
            false,
        );
        s.sent = Some(Sent::Attack(m.id));
        Step::Act(act(
            ActionKind::Attack,
            AutoDomain::Combat,
            Command::Attack {
                target: m.id,
                height,
                power: f32::from(power) / 100.0,
            },
            &format!("attacking {} {} at {power} percent", m.name, height.key()),
        ))
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let sent = s.sent.take();
        match (sent, answer) {
            (Some(Sent::Wield { id, back }), Answer::Done) => {
                if back {
                    s.put_back = None;
                }
                s.taking_up = Some((id, now));
                After::More
            }
            (
                Some(Sent::Debuff {
                    target,
                    spell,
                    debuff,
                }),
                Answer::Done,
            ) => {
                let lasts = view
                    .world
                    .field
                    .as_ref()
                    .and_then(|f| f.spells.iter().find(|sp| sp.id == spell))
                    .and_then(|sp| sp.duration)
                    .unwrap_or(DEBUFF_LASTS);
                s.debuffed
                    .entry(target)
                    .or_default()
                    .insert(debuff, now + lasts);
                s.retry.remove(&(target, debuff));
                After::More
            }
            (Some(Sent::Debuff { target, debuff, .. }), Answer::Failed(_) | Answer::TimedOut) => {
                s.debuffed
                    .entry(target)
                    .or_default()
                    .insert(debuff, now + DEBUFF_RETRY);
                s.retry.insert((target, debuff));
                After::More
            }
            (Some(Sent::Attack(id) | Sent::Bolt(id)), Answer::Done) => {
                if let Some(t) = s.target.as_mut().filter(|t| t.id == id) {
                    t.failed = 0;
                }
                After::More
            }
            (Some(Sent::Attack(id) | Sent::Bolt(id)), Answer::Failed(why)) => {
                let name = s
                    .target
                    .as_ref()
                    .map(|t| t.name.clone())
                    .unwrap_or_default();
                let failed = s.target.as_mut().filter(|t| t.id == id).map_or(TRIES, |t| {
                    t.failed += 1;
                    t.failed
                });
                if failed >= TRIES {
                    s.leave(id, &name, now, &format!("attacks keep failing ({why})."));
                }
                After::More
            }
            (Some(Sent::Approach(id)), Answer::Failed(why)) => {
                let name = s
                    .target
                    .as_ref()
                    .map(|t| t.name.clone())
                    .unwrap_or_default();
                let failed = s.target.as_mut().filter(|t| t.id == id).map_or(TRIES, |t| {
                    t.failed += 1;
                    t.failed
                });
                if failed >= TRIES {
                    s.leave(
                        id,
                        &name,
                        now,
                        &format!("no way round to it was found ({why})."),
                    );
                }
                After::More
            }
            (Some(Sent::Attack(id) | Sent::Approach(id)), Answer::TimedOut) => {
                let name = s
                    .target
                    .as_ref()
                    .map(|t| t.name.clone())
                    .unwrap_or_default();
                s.leave(id, &name, now, "it could not be reached.");
                After::More
            }
            (_, Answer::Refused(why)) => {
                s.say(format!("Held: {why}"), true);
                After::Failed(why.clone())
            }
            _ => After::More,
        }
    }

    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        s.sent = None;
        s.target = None;
    }

    fn take_notes(&mut self) -> Vec<String> {
        let mut s = self.s.borrow_mut();
        let fresh: Vec<String> = s
            .notes
            .iter()
            .filter(|n| !s.shown.contains(n))
            .cloned()
            .collect();
        s.shown.extend(fresh.iter().cloned());
        let mut fresh = fresh;
        fresh.append(&mut s.kill_lines);
        fresh
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        let mut doing = s.doing.clone();
        if s.kills > 0 {
            let k = if s.kills == 1 {
                "1 kill so far.".to_owned()
            } else {
                format!("{} kills so far.", s.kills)
            };
            doing = Some(doing.map_or(k.clone(), |d| format!("{d} {k}")));
        }
        Report {
            settings: Some(s.settings.line()),
            doing,
            warning: s.warning,
            notes: s.notes.iter().rev().take(4).rev().cloned().collect(),
            ..Report::default()
        }
    }
}

fn share((cur, most): (u32, u32)) -> f32 {
    if most == 0 {
        1.0
    } else {
        #[allow(clippy::cast_precision_loss)]
        let f = cur as f32 / most as f32;
        f
    }
}

/// Stepping back when health falls fast, so Auto-Heal and Auto-Buff can do their work.
#[derive(Debug)]
pub struct StayAlive {
    s: Shared,
}

impl StayAlive {
    /// Where to step back to: the last calm place, else away from the monsters near.
    fn retreat_to(s: &State, here: Place, field: &Field) -> Place {
        if let Some(calm) = s
            .calm
            .filter(|p| p.cell == here.cell || p.cell >> 16 == here.cell >> 16)
        {
            return calm;
        }
        let near: Vec<&Place> = field
            .monsters
            .iter()
            .filter(|m| m.distance <= CALM)
            .filter_map(|m| m.place.as_ref())
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let n = near.len().max(1) as f32;
        let (cx, cy) = near
            .iter()
            .fold((0.0, 0.0), |(x, y), p| (x + p.x / n, y + p.y / n));
        let (mut dx, mut dy) = if near.is_empty() {
            (0.0, -1.0)
        } else {
            (here.x - cx, here.y - cy)
        };
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        dx /= len;
        dy /= len;
        Place {
            x: (here.x + dx * s.settings.retreat_metres).clamp(1.0, 191.0),
            y: (here.y + dy * s.settings.retreat_metres).clamp(1.0, 191.0),
            ..here
        }
    }
}

impl<C: From<Command>> Activity<C> for StayAlive {
    fn id(&self) -> &str {
        "stay-alive"
    }

    fn name(&self) -> &str {
        "Stay alive"
    }

    fn priority(&self) -> Priority {
        Priority::Safety
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Combat)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved]
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let c = view.world.character.clone()?;
        let field = view.world.field.clone().unwrap_or_default();
        // Health only: mana and stamina fall with the character's own casts and swings, and
        // are Auto-Heal's to restore.
        let h = share(c.health);
        s.vitals.push_back((now, h));
        let within = s.settings.retreat_within;
        while s
            .vitals
            .front()
            .is_some_and(|(t, _)| now.saturating_sub(*t) > within)
        {
            s.vitals.pop_front();
        }
        if let Some(here) = view.world.position {
            if field.monsters.iter().all(|m| m.distance > CALM) {
                s.calm = Some(here);
            }
        }
        if s.recovering.is_some() {
            return None;
        }
        let top = s.vitals.iter().map(|v| v.1).fold(h, f32::max);
        let fell = top - h >= s.settings.retreat_drop && h < s.settings.retreat_under;
        let fighting = field.monsters.iter().any(|m| m.distance <= CALM);
        if !fell || !fighting || view.world.position.is_none() {
            return None;
        }
        Some(Want::because(format!(
            "Health fell fast, to {} percent.",
            (h * 100.0).round()
        )))
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let Some(here) = view.world.position else {
            return Step::Done("nowhere known".into());
        };
        let field = view.world.field.clone().unwrap_or_default();
        let to = Self::retreat_to(&s, here, &field);
        s.sent = Some(Sent::Retreat);
        s.retreats += 1;
        s.target = None;
        s.recovering = Some(view.now + RECOVER_FOR);
        s.vitals.clear();
        s.say("Stepping back to recover.".into(), true);
        s.note("Your health fell fast, so the fight stepped back to let you recover.".into());
        Step::Act(
            act(
                ActionKind::Move,
                AutoDomain::Nav,
                Command::MoveTo {
                    object: None,
                    place: to,
                    range: 2.0,
                },
                "stepping back from the fight",
            )
            .with_timeout(Duration::from_secs(15)),
        )
    }

    fn answered(&mut self, answer: &Answer, _view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        s.sent = None;
        match answer {
            Answer::Refused(why) => After::Failed(why.clone()),
            _ => After::Done("stepped back".into()),
        }
    }
}
