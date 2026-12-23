//! RynthSuite's buff bot (RynthAi's `RynthAiPlugin.BuffBot`): a player tells this character a
//! keyword and is buffed with the other-cast versions of the buff list. The line and turns are in
//! `manager`; this is the client's share: the settings in `[buff_bot]` (Settings > Buffing > Buff
//! Bot), the players in view, the casts through the action queue, and the hold on the run's turn
//! while a player is buffed.
//!
//! It is off until the player turns it on, follows the world's `[bots] buff_bot` key, and waits
//! while automation fights.

mod manager;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use pyreal_automation::character::{Aim, Character, Stance};
use pyreal_automation::{
    buff, Activity, After, Answer, Budget, BuffSettings, Command, Priority, Step, View, Want,
};
use pyreal_client_runtime::frame_hook::{HookFrame, Outcome};
use pyreal_plugin_api::{tell_gate, BotFeature, LogCat, TellFeature, Value};
use pyreal_primitives::ObjectId;

use super::{Native, NATIVE};
use crate::trace::cat_log;

pub use manager::{is_keyword, BuffBot, Cast};

/// The character file's table.
pub const SECTION: &str = "buff_bot";
pub const DEFAULT_KEYWORD: &str = "buffs";
pub const RANGE_METRES: (f64, f64) = (2.0, 60.0);
pub const DEFAULT_RANGE: f64 = 20.0;
pub const MAX_QUEUE: u32 = 50;
pub const DEFAULT_QUEUE: u32 = 10;
/// The activity that holds the run's turn while a player is buffed.
pub const HOLDER: &str = "buff-bot";
/// The server's refusal of a cast there is not mana enough for.
const NO_MANA: u32 = 0x0401;
/// How long a cast of the bot's waits for its answer.
const CAST_TIMEOUT: f64 = 10.0;
/// How often the spells it casts are worked out again while a player is buffed.
const SPELLS_AGAIN: f64 = 10.0;

/// The buff bot's settings, as RynthAi's `BuffBotSettings`.
#[derive(Debug, Clone, PartialEq)]
pub struct BuffBotSettings {
    /// Off by default: nobody is buffed until the player turns it on.
    pub enabled: bool,
    /// The whole tell that asks for buffs.
    pub keyword: String,
    /// How close the asker must be, in metres, when asking and before each cast.
    pub range: f64,
    /// On: anyone in range may ask. Off: only the names listed, and fellows or the allegiance
    /// when ticked.
    pub anyone_may_ask: bool,
    pub allow: Vec<String>,
    pub allow_fellowship: bool,
    pub allow_allegiance: bool,
    /// Buff names ("Strength Self") or spell names, each cast in its other-cast version; empty
    /// for Auto-Buff's own.
    pub buffs: Vec<String>,
    /// The most waiting at once.
    pub max_queue: u32,
}

impl Default for BuffBotSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            keyword: DEFAULT_KEYWORD.to_owned(),
            range: DEFAULT_RANGE,
            anyone_may_ask: true,
            allow: Vec::new(),
            allow_fellowship: true,
            allow_allegiance: false,
            buffs: Vec::new(),
            max_queue: DEFAULT_QUEUE,
        }
    }
}

/// Names separated by commas, each once.
#[must_use]
pub fn split_names(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in text.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(n)) {
            out.push(n.to_owned());
        }
    }
    out
}

impl BuffBotSettings {
    #[must_use]
    pub fn keyword(&self) -> &str {
        let k = self.keyword.trim();
        if k.is_empty() {
            DEFAULT_KEYWORD
        } else {
            k
        }
    }

    #[must_use]
    pub fn range(&self) -> f64 {
        if self.range.is_finite() {
            self.range.clamp(RANGE_METRES.0, RANGE_METRES.1)
        } else {
            DEFAULT_RANGE
        }
    }

    #[must_use]
    pub fn queue_limit(&self) -> usize {
        usize::try_from(self.max_queue.clamp(1, MAX_QUEUE)).unwrap_or(1)
    }

    #[must_use]
    pub fn from_table(t: &toml::Table) -> Self {
        let d = Self::default();
        let flag = |k: &str, v: bool| t.get(k).and_then(toml::Value::as_bool).unwrap_or(v);
        let names = |k: &str| {
            t.get(k)
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(toml::Value::as_str)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        };
        Self {
            enabled: flag("enabled", d.enabled),
            keyword: t
                .get("keyword")
                .and_then(toml::Value::as_str)
                .map_or(d.keyword, str::to_owned),
            range: t
                .get("range")
                .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
                .unwrap_or(d.range),
            anyone_may_ask: flag("anyone_may_ask", d.anyone_may_ask),
            allow: names("allow"),
            allow_fellowship: flag("allow_fellowship", d.allow_fellowship),
            allow_allegiance: flag("allow_allegiance", d.allow_allegiance),
            buffs: names("buffs"),
            max_queue: t
                .get("max_queue")
                .and_then(toml::Value::as_integer)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(d.max_queue),
        }
    }

    #[must_use]
    pub fn to_table(&self) -> toml::Table {
        let d = Self::default();
        let mut t = toml::Table::new();
        for (k, v, dv) in [
            ("enabled", self.enabled, d.enabled),
            ("anyone_may_ask", self.anyone_may_ask, d.anyone_may_ask),
            (
                "allow_fellowship",
                self.allow_fellowship,
                d.allow_fellowship,
            ),
            (
                "allow_allegiance",
                self.allow_allegiance,
                d.allow_allegiance,
            ),
        ] {
            if v != dv {
                t.insert(k.into(), v.into());
            }
        }
        if self.keyword != d.keyword {
            t.insert("keyword".into(), self.keyword.clone().into());
        }
        if (self.range - d.range).abs() > f64::EPSILON {
            t.insert("range".into(), self.range.into());
        }
        if self.max_queue != d.max_queue {
            t.insert("max_queue".into(), i64::from(self.max_queue).into());
        }
        for (k, v) in [("allow", &self.allow), ("buffs", &self.buffs)] {
            if !v.is_empty() {
                t.insert(k.into(), v.clone().into());
            }
        }
        t
    }
}

/// While a player is buffed and nothing is fought, the run's turn is the buff bot's: walking,
/// looting and fighting wait, and Auto-Buff and Auto-Heal still go first.
struct Holder(Arc<AtomicBool>);

impl Activity<Command> for Holder {
    fn log_cat(&self) -> LogCat {
        LogCat::Buffing
    }

    fn id(&self) -> &str {
        HOLDER
    }

    fn name(&self) -> &str {
        "Buff Bot"
    }

    fn priority(&self) -> Priority {
        Priority::Buffs
    }

    fn class(&self) -> Priority {
        Priority::Combat
    }

    fn feature(&self) -> Option<BotFeature> {
        None
    }

    fn want(&mut self, _view: &View<'_>) -> Option<Want> {
        self.0
            .load(Ordering::Relaxed)
            .then(|| Want::because("Buff Bot is casting buffs for a player who requested them."))
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<Command> {
        Step::Working
    }

    fn answered(&mut self, _: &Answer, _: &View<'_>) -> After {
        After::More
    }
}

/// The buff bot's share of the client's automation.
#[derive(Debug, Default)]
pub(super) struct BuffBotHost {
    pub(super) settings: BuffBotSettings,
    bot: BuffBot,
    /// The host's id of the cast out, and when it went (frame time).
    waiting: Option<(i64, f64)>,
    /// The cast's answer, come since the last frame of the bot's.
    settled: Option<manager::Ended>,
    /// When the magic stance was last asked for.
    stance_at: Option<f64>,
    /// The caster taken from the pack for the casts.
    lent: buff::Lent,
    /// A job wants the run's turn.
    ready: Arc<AtomicBool>,
    /// The spells worked out for the job, and when.
    spells: Option<(f64, Vec<u32>)>,
    /// The buffs with no version for another player, as last logged.
    missing: Vec<String>,
    /// Why the world refuses it, as last told.
    refused: Option<String>,
    input_at: Option<f64>,
}

impl BuffBotHost {
    pub(super) fn new(doc: &super::files::layout::Doc) -> Self {
        Self {
            settings: BuffBotSettings::from_table(&doc.section(SECTION)),
            ..Self::default()
        }
    }

    pub(super) fn holder(&self) -> Box<dyn Activity<Command>> {
        Box::new(Holder(Arc::clone(&self.ready)))
    }

    /// Whether `missing` differs from what was last logged; it is kept as logged.
    fn newly_missing(&mut self, missing: &[String]) -> bool {
        if self.missing == missing {
            return false;
        }
        self.missing = missing.to_vec();
        !missing.is_empty()
    }

    pub(super) fn note_input(&mut self, now: f64) {
        self.input_at = Some(now);
    }
}

/// The family cast on another player for the buff `name`: its own when it is one, else the same
/// name with Self read as Other ("Strength Self" is "Strength Other"), else the family of the
/// same category and school cast on another. Item and fellowship buffs have none.
#[must_use]
pub fn other_family(
    cat: &pyreal_automation::Catalogue,
    name: &str,
) -> Option<pyreal_automation::FamilyKey> {
    let keys = cat.family_named(name);
    if let Some(k) = keys.iter().find(|k| k.aim == Aim::Other) {
        return Some(*k);
    }
    let other: String = name
        .split(' ')
        .map(|w| {
            if w.eq_ignore_ascii_case("self") {
                "Other"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if let Some(k) = cat
        .family_named(&other)
        .into_iter()
        .find(|k| k.aim == Aim::Other)
    {
        return Some(k);
    }
    let own = keys.iter().find(|k| k.aim == Aim::Caster)?;
    cat.families
        .keys()
        .find(|k| k.aim == Aim::Other && k.category == own.category && k.school == own.school)
        .copied()
}

/// The other-cast spell of each buff named, the best the character casts now; the names with
/// none.
#[must_use]
pub fn other_cast_spells(
    c: &Character,
    names: &[String],
    casting: &BuffSettings,
) -> (Vec<u32>, Vec<String>) {
    let cat = &c.book.catalogue;
    let mut out = Vec::new();
    let mut missing = Vec::new();
    for n in names {
        let Some(key) = other_family(cat, n) else {
            missing.push(n.clone());
            continue;
        };
        match buff::choose(c, key, casting) {
            Ok((sp, _)) if !out.contains(&sp.id) => out.push(sp.id),
            Ok(_) => {}
            Err(_) => missing.push(n.clone()),
        }
    }
    (out, missing)
}

/// The game as the bot sees it this frame.
struct FrameBot<'a, 'f> {
    frame: &'a HookFrame<'f>,
    actions: &'a mut crate::actions::ActionQueue,
    character: Option<&'a Character>,
    now: f64,
    fight: String,
    /// Not the bot's turn: what holds it.
    turn: Option<&'static str>,
    spells: &'a [u32],
    waiting: &'a mut Option<(i64, f64)>,
    stance_at: &'a mut Option<f64>,
    lent: &'a mut buff::Lent,
    /// A caster may be held from the pack, as Auto-Buff's own setting has it.
    swap: bool,
    tells: Vec<String>,
    logs: Vec<String>,
}

impl FrameBot<'_, '_> {
    fn weenie_named(&self, name: &str) -> Option<ObjectId> {
        let me = self.frame.world.player;
        self.frame
            .world
            .tables
            .weenies
            .iter()
            .find(|(id, w)| {
                Some(*id) != me
                    && w.is_player()
                    && w.pwd.name.trim().eq_ignore_ascii_case(name.trim())
            })
            .map(|(id, _)| id)
    }

    fn send(&mut self, name: &str, args: &Value) -> Result<i64, String> {
        crate::actions::plan(name, args, self.frame)
            .and_then(|p| self.actions.push(NATIVE, p, self.now))
            .map_err(|e| e.to_string())
    }

    fn ask(&mut self, command: Command) -> Result<(), String> {
        let plan = super::plan_of(command, self.frame)?;
        self.actions
            .push(NATIVE, plan, self.now)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The buffs over: what a caster took the place of goes back in hand, one item at a time.
    /// `true` while some of it is still to go. A fight takes up its own weapon.
    fn give_back(&mut self) -> bool {
        if !self.lent.out() || !self.fight.is_empty() {
            return false;
        }
        let Some(c) = self.character.filter(|c| !c.busy && self.turn.is_none()) else {
            return true;
        };
        if let Some(wield) = self.lent.back(c, secs(self.now)) {
            if let Err(why) = self.ask(wield) {
                self.logs.push(format!("Buff Bot: {why}."));
            }
        }
        self.lent.out()
    }
}

/// Frame time as the automation's.
fn secs(now: f64) -> std::time::Duration {
    std::time::Duration::from_secs_f64(now.max(0.0))
}

/// How a cast ended, by its answer: one with too little mana, or cut short by the character's own
/// death, did not go.
pub(super) const fn cast_ended(answer: manager::Ended, lacked: bool, dead: bool) -> manager::Ended {
    match answer {
        _ if lacked => manager::Ended::NoMana,
        manager::Ended::Went if dead => manager::Ended::Refused,
        _ => answer,
    }
}

/// Frame time in milliseconds.
fn millis(secs: f64) -> u64 {
    u64::try_from(pyreal_primitives::num::to_i64_f64((secs * 1000.0).max(0.0))).unwrap_or(0)
}

impl manager::Game for FrameBot<'_, '_> {
    fn now_ms(&self) -> u64 {
        millis(self.now)
    }

    fn find_player(&self, name: &str) -> u32 {
        self.weenie_named(name).map_or(0, |id| id.0)
    }

    fn distance_to(&self, id: u32) -> Option<f64> {
        let me = self.frame.places.player()?;
        let at = self.frame.places.object(ObjectId(id))?;
        Some(crate::places::distance(&me, &at))
    }

    fn is_fellow(&self, name: &str) -> bool {
        self.frame.world.fellowship.as_ref().is_some_and(|f| {
            f.members
                .values()
                .any(|m| m.name.trim().eq_ignore_ascii_case(name.trim()))
        })
    }

    fn is_allegiance_member(&self, id: u32) -> bool {
        let world = self.frame.world;
        let (Some(me), Some(them)) = (world.player, world.weenie(ObjectId(id))) else {
            return false;
        };
        let mine = world.weenie(me).and_then(|w| w.pwd.monarch);
        let theirs = them.pwd.monarch;
        if mine.is_none() && theirs.is_none() {
            return false;
        }
        // A monarch has no monarch of their own.
        mine.unwrap_or(me) == theirs.unwrap_or(ObjectId(id))
    }

    fn fight_reason(&self) -> String {
        self.fight.clone()
    }

    fn spells_to_cast(&mut self) -> Vec<u32> {
        self.spells.to_vec()
    }

    fn cast(&mut self, target: u32, spell: u32) -> (Cast, String) {
        let wait = |why: &str| (Cast::Wait, why.to_owned());
        if target == 0 {
            return (Cast::Failed, "no target was found".to_owned());
        }
        if self.waiting.is_some() || self.actions.casting(NATIVE) {
            return wait("the previous spell is still being cast");
        }
        if let Some(why) = self.turn {
            return (Cast::Held, why.to_owned());
        }
        let Some(c) = self.character else {
            return wait("character data is loading");
        };
        if c.busy {
            return wait("the client is busy");
        }
        if c.stance != Stance::Magic {
            if c.caster.is_none() {
                if !self.swap {
                    return (
                        Cast::Failed,
                        "a wand, staff or orb must be equipped".to_owned(),
                    );
                }
                let wield = match self.lent.hold(c, secs(self.now)) {
                    Ok(Some(wield)) => wield,
                    Ok(None) => return wait("equipping a wand, staff or orb"),
                    Err(why) => return (Cast::Failed, why.to_owned()),
                };
                return match self.ask(wield) {
                    Ok(()) => wait("equipping a wand, staff or orb"),
                    Err(why) => (Cast::Failed, why),
                };
            }
            self.lent.held();
            if self.stance_at.is_some_and(|t| self.now - t < 3.0) {
                return wait("going into the magic stance");
            }
            *self.stance_at = Some(self.now);
            return match self.ask(Command::Fight(true)) {
                Ok(()) => wait("going into the magic stance"),
                Err(why) => (Cast::Failed, why),
            };
        }
        let args = Value::map().with("spell", spell).with("target", target);
        match self.send("magic.cast", &args) {
            Ok(id) => {
                *self.waiting = Some((id, self.now));
                (Cast::Sent, String::new())
            }
            Err(why) => (Cast::Failed, why),
        }
    }

    fn cast_out(&self) -> bool {
        self.waiting.is_some()
    }

    fn spell_name(&self, spell: u32) -> String {
        self.character
            .and_then(|c| c.book.catalogue.spells.get(&spell))
            .map_or_else(|| format!("spell {spell}"), |s| s.name.clone())
    }

    fn tell(&mut self, to: &str, text: &str) {
        self.tells.push(format!("/tell {to}, {text}"));
    }

    fn log(&mut self, line: String) {
        self.logs.push(line);
    }
}

impl Native {
    /// Why the buff bot waits for a fight, or empty: automation fighting while it runs, or a
    /// melee or missile stance while it doesn't.
    fn buff_bot_fight(&self) -> String {
        let running = self.engine.any_on()
            && matches!(self.engine.phase(), pyreal_automation::Phase::Running);
        if running {
            if self.engine.current() == Some("auto-combat") {
                return "automation is in combat".to_owned();
            }
            if self.combat.target().is_some() {
                return "automation has a combat target".to_owned();
            }
            return String::new();
        }
        let stance = self
            .world
            .obs
            .character
            .as_ref()
            .map(|c| c.stance)
            .unwrap_or_default();
        if matches!(stance, Stance::Melee | Stance::Missile) {
            return "in combat mode".to_owned();
        }
        String::new()
    }

    /// Whether the buff bot or the Trade Shop is on, and needs the character read.
    pub(super) fn tell_features_on(&self) -> bool {
        self.buff_bot.settings.enabled || self.trade_shop.settings.enabled
    }

    /// The answer to the bot's cast.
    pub(super) fn buff_bot_settled(&mut self, host_id: i64, r: &Result<(), String>) {
        if self.buff_bot.waiting.is_some_and(|(id, _)| id == host_id) {
            self.buff_bot.waiting = None;
            let answer = r
                .as_ref()
                .map_or_else(|why| Answer::Failed(why.clone()), |()| Answer::Done);
            self.buff_bot.settled = Some(match answer {
                Answer::Done => manager::Ended::Went,
                a if a.code() == Some(NO_MANA) => manager::Ended::NoMana,
                a if a.is_soft() => manager::Ended::Soft,
                _ => manager::Ended::Refused,
            });
        }
    }

    /// One frame of the buff bot: the tells read, the line moved on, a cast sent when one is
    /// due, and the replies said.
    pub(super) fn buff_bot_step(
        &mut self,
        frame: &HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
        chat_out: &mut Vec<String>,
    ) {
        let now = frame.local_time;
        if self
            .buff_bot
            .waiting
            .is_some_and(|(_, at)| now - at > CAST_TIMEOUT)
        {
            self.buff_bot.waiting = None;
            self.buff_bot.settled = Some(manager::Ended::Refused);
        }
        let attended = self
            .buff_bot
            .input_at
            .is_some_and(|t| now - t < self.world.policy.bots.attended_for().as_secs_f64());
        let refused = if !self.engine.is_allowed() {
            Some("RynthSuite is disabled.".to_owned())
        } else {
            tell_gate(
                &self.world.policy,
                TellFeature::BuffBot,
                attended,
                self.world.obs.player_killer,
            )
        };
        if self.buff_bot.settings.enabled && refused.is_some() && refused != self.buff_bot.refused {
            if let Some(why) = &refused {
                self.tell(format!(
                    "Buff Bot is enabled but waiting ({}).",
                    why.trim_end_matches('.')
                ));
            }
        }
        self.buff_bot.refused.clone_from(&refused);
        let mut settings = self.buff_bot.settings.clone();
        settings.enabled &= refused.is_none();
        let fight = self.buff_bot_fight();
        let running = self.engine.any_on()
            && matches!(self.engine.phase(), pyreal_automation::Phase::Running);
        let turn = (running && self.engine.current() != Some(HOLDER))
            .then_some("another automation action has priority");
        // The spells, worked out once a job starts and again now and then.
        let character = self.world.obs.character.clone();
        let stale = self
            .buff_bot
            .spells
            .as_ref()
            .is_none_or(|(at, _)| now - at >= SPELLS_AGAIN);
        if settings.enabled && stale {
            if let Some(c) = character.as_deref() {
                let names = if settings.buffs.is_empty() {
                    buff::wanted(c, &self.in_force.buff)
                        .0
                        .into_iter()
                        .filter(|w| w.item.is_none() && w.armor.is_empty())
                        .map(|w| w.name)
                        .collect()
                } else {
                    settings.buffs.clone()
                };
                let (ids, missing) = other_cast_spells(c, &names, &self.in_force.buff);
                if self.buff_bot.newly_missing(&missing) {
                    cat_log!(
                        info,
                        "automation",
                        LogCat::Buffing,
                        "Buff Bot: {} has no version that can target another player.",
                        missing.join(", ")
                    );
                }
                self.buff_bot.spells = Some((now, ids));
            }
        }
        let spells = self
            .buff_bot
            .spells
            .as_ref()
            .map(|(_, s)| s.clone())
            .unwrap_or_default();
        let mut bot = std::mem::take(&mut self.buff_bot.bot);
        if let Some(ended) = self.buff_bot.settled.take() {
            let lacked = frame.outcomes.iter().any(|o| {
                matches!(
                    o,
                    Outcome::WeenieError { code: NO_MANA } | Outcome::UseDone { failure: NO_MANA }
                )
            });
            let dead = character.as_deref().is_some_and(Character::dead);
            bot.answered(millis(now), cast_ended(ended, lacked, dead));
        }
        let mut waiting = self.buff_bot.waiting;
        let mut stance_at = self.buff_bot.stance_at;
        let mut lent = self.buff_bot.lent;
        let mut g = FrameBot {
            frame,
            actions,
            character: character.as_deref(),
            now,
            fight,
            turn,
            spells: &spells,
            waiting: &mut waiting,
            stance_at: &mut stance_at,
            lent: &mut lent,
            swap: self.in_force.buff.swap_to_caster,
            tells: Vec::new(),
            logs: Vec::new(),
        };
        for l in frame.chat.iter().filter(|l| l.ty == 3) {
            bot.on_tell(&mut g, &settings, &l.body);
        }
        let mut holds = bot.tick(&mut g, &settings);
        if !holds {
            holds = g.give_back();
        }
        let (tells, logs) = (g.tells, g.logs);
        self.buff_bot.bot = bot;
        self.buff_bot.waiting = waiting;
        self.buff_bot.stance_at = stance_at;
        self.buff_bot.lent = lent;
        self.buff_bot.ready.store(holds, Ordering::Relaxed);
        chat_out.extend(tells);
        for line in logs {
            cat_log!(info, "automation", LogCat::Buffing, "{line}");
        }
    }

    /// The buff bot's settings as they are.
    #[must_use]
    pub fn buff_bot_settings(&self) -> BuffBotSettings {
        self.buff_bot.settings.clone()
    }

    /// The buff bot's settings put in force and into `[buff_bot]`.
    ///
    /// # Errors
    /// The character's file could not be written.
    pub fn set_buff_bot_settings(&mut self, s: BuffBotSettings) -> Result<(), String> {
        self.doc.set_section(SECTION, s.to_table());
        self.buff_bot.settings = s;
        self.keep_settings("Buff Bot")
    }

    /// What the buff bot is doing, and who waits, in one line.
    #[must_use]
    pub fn buff_bot_status(&self) -> String {
        if let (true, Some(why)) = (self.buff_bot.settings.enabled, &self.buff_bot.refused) {
            return format!("waiting: {}", why.trim_end_matches('.'));
        }
        self.buff_bot.bot.status().to_owned()
    }

    /// The players in the buff bot's line, the one being buffed first.
    #[must_use]
    pub fn buff_bot_line(&self) -> Vec<String> {
        self.buff_bot.bot.line()
    }
}
