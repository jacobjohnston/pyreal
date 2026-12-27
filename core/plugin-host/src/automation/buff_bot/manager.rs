//! The buff bot's line and turns (RynthAi's `BuffBotManager`). A player tells the keyword, is
//! checked (allowed, in range, not while automation fights, room in the line), queued, told their
//! place, and buffed in turn with the other-cast versions of the buff list; told when it's done,
//! or why not. It waits while automation fights, and checks the player is still in range before
//! each cast, so it never casts on someone who walked away.
//!
//! Its replies go at most one each 1.2 seconds and 30 a minute, 12 a minute to one player, as
//! the Trade Shop's do.

use std::collections::{BTreeMap, VecDeque};

use super::super::trade_shop::limiter::{self, Limiter};
use super::super::trade_shop::parse;
use super::BuffBotSettings;

/// A job is given up after this long, and the player told.
pub const JOB_TIMEOUT_MS: u64 = 5 * 60_000;
/// A second ask from the same player within this long gets no second answer.
pub const REPEAT_TELL_MS: u64 = 5_000;
/// A spell that keeps waiting this long is skipped.
pub const SPELL_WAIT_MS: u64 = 20_000;
/// A spell the server refused for mana is tried again this much later.
pub const MANA_AGAIN_MS: u64 = 5_000;
/// A spell refused otherwise is tried again this much later, a fizzle or a busy character's sooner.
pub const REFUSED_AGAIN_MS: u64 = 4_000;
pub const SOFT_AGAIN_MS: u64 = 500;
/// Refusals in a row before the spell is skipped. The next one then has a single try.
pub const REFUSALS: u32 = 5;
/// The least time between two replies.
pub const TELL_GAP_MS: u64 = 1_200;

/// What a cast attempt did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cast {
    Sent,
    /// Not now (the last cast is still going, the wand is coming out): asked again next tick.
    Wait,
    /// Other automation has the turn (Auto-Buff, Auto-Heal): the spell's wait has not begun.
    Held,
    /// It can't go: the spell is skipped.
    Failed,
}

/// How the last cast ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Went,
    NoMana,
    /// It fizzled, or the character was busy.
    Soft,
    /// Refused (the player is dead), broken off or never answered.
    Refused,
}

/// What the buff bot needs of the game.
pub trait Game {
    fn now_ms(&self) -> u64;
    /// A player in view with this name (any case); 0 for none.
    fn find_player(&self, name: &str) -> u32;
    /// Metres to the object; none when not known.
    fn distance_to(&self, id: u32) -> Option<f64>;
    fn is_fellow(&self, name: &str) -> bool;
    /// The player is in the character's allegiance (the same monarch); false when not known.
    fn is_allegiance_member(&self, id: u32) -> bool;
    /// Why buffing waits now (automation is fighting), or empty.
    fn fight_reason(&self) -> String;
    /// The spells to cast on another player now, in order; empty for none.
    fn spells_to_cast(&mut self) -> Vec<u32>;
    fn cast(&mut self, target: u32, spell: u32) -> (Cast, String);
    /// The last cast has no answer yet.
    fn cast_out(&self) -> bool;
    fn spell_name(&self, spell: u32) -> String;
    fn tell(&mut self, to: &str, text: &str);
    fn log(&mut self, line: String);
}

#[derive(Debug)]
struct Job {
    name: String,
    started: u64,
    spells: Vec<u32>,
    index: usize,
    sent: u32,
    failed: u32,
    spell_since: u64,
    /// Since when the spell due is refused for mana.
    mana_since: Option<u64>,
    /// Refusals in a row for another reason.
    refusals: u32,
    /// When a refused spell is tried again, and what it waits for.
    again: u64,
    wait: &'static str,
}

/// The line and the player being buffed.
#[derive(Debug, Default)]
pub struct BuffBot {
    queue: Vec<String>,
    last_ask: BTreeMap<String, u64>,
    job: Option<Job>,
    status: String,
    out: VecDeque<(String, String)>,
    next_tell_at: u64,
    limiter: Limiter,
    /// A job holds the bot: it wants the turn.
    pub holds: bool,
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Whether `message` is the keyword: any case, with a `!` before it or `!`, `?`, `.` after it.
#[must_use]
pub fn is_keyword(message: &str, keyword: &str) -> bool {
    let m = message.trim();
    let m = m.strip_prefix('!').unwrap_or(m).trim();
    let m = m.trim_end_matches(['!', '?', '.', ' ']);
    let k = keyword.trim().trim_start_matches('!');
    !k.is_empty() && m.eq_ignore_ascii_case(k)
}

/// Why `name` may not ask, or none when they may.
pub fn not_allowed(
    s: &BuffBotSettings,
    name: &str,
    is_fellow: &dyn Fn(&str) -> bool,
    is_allegiance: &dyn Fn() -> bool,
) -> Option<&'static str> {
    if s.anyone_may_ask
        || s.allow.iter().any(|a| same(a, name))
        || (s.allow_fellowship && is_fellow(name))
        || (s.allow_allegiance && is_allegiance())
    {
        return None;
    }
    Some("your character is not authorized to request buffs")
}

impl BuffBot {
    /// One line for the settings and `/ra buffbot status`.
    #[must_use]
    pub fn status(&self) -> &str {
        if self.status.is_empty() {
            "off"
        } else {
            &self.status
        }
    }

    /// The names waiting, in order, the one being buffed first.
    #[must_use]
    pub fn line(&self) -> Vec<String> {
        self.job
            .iter()
            .map(|j| j.name.clone())
            .chain(self.queue.iter().cloned())
            .collect()
    }

    /// A chat line: only a tell of the keyword does anything.
    pub fn on_tell(&mut self, g: &mut dyn Game, s: &BuffBotSettings, line: &str) {
        if !s.enabled {
            return;
        }
        let Some((from, words)) = parse::tell(line) else {
            return;
        };
        if is_keyword(&words, s.keyword()) {
            self.ask(g, s, &from);
        }
    }

    fn ask(&mut self, g: &mut dyn Game, s: &BuffBotSettings, name: &str) {
        let now = g.now_ms();
        let key = name.to_ascii_lowercase();
        if self
            .last_ask
            .get(&key)
            .is_some_and(|t| now.saturating_sub(*t) < REPEAT_TELL_MS)
        {
            return;
        }
        self.last_ask.insert(key, now);
        if self.last_ask.len() >= 200 {
            self.last_ask
                .retain(|_, t| now.saturating_sub(*t) <= REPEAT_TELL_MS);
        }
        let place = self.place(name);
        if place > 0 {
            self.reply(
                name,
                &if place == 1 {
                    "Your buffs are already in progress.".to_owned()
                } else {
                    format!("You are already in the queue at position {place}.")
                },
            );
            return;
        }
        let id = g.find_player(name);
        let fellow = |n: &str| g.is_fellow(n);
        let allegiance = || g.is_allegiance_member(id);
        if let Some(no) = not_allowed(s, name, &fellow, &allegiance) {
            self.refuse(name, no);
            return;
        }
        if !g.fight_reason().is_empty() {
            self.refuse(name, "combat is in progress. Try again after combat");
            return;
        }
        if let Err(far) = self.in_range(g, s, name) {
            self.refuse(name, &far);
            return;
        }
        if self.queue.len() >= s.queue_limit() {
            self.refuse(name, "the buff queue is full. Try again later");
            return;
        }
        self.queue.push(name.to_owned());
        let place = self.place(name);
        self.reply(
            name,
            &if place == 1 {
                "Buffing has started. Stay within range.".to_owned()
            } else {
                format!("Your queue position is {place}. Stay within range.")
            },
        );
        g.log(format!(
            "Buff Bot: {name} joined the queue at position {place}."
        ));
    }

    fn place(&self, name: &str) -> usize {
        self.line()
            .iter()
            .position(|n| same(n, name))
            .map_or(0, |i| i + 1)
    }

    fn in_range(&self, g: &dyn Game, s: &BuffBotSettings, name: &str) -> Result<(), String> {
        let id = g.find_player(name);
        let Some(d) = (id != 0).then(|| g.distance_to(id)).flatten() else {
            return Err("your location is unavailable".to_owned());
        };
        let range = s.range();
        if d > range {
            // Rounded up, so it never reads as within the range.
            return Err(format!(
                "you are {:.0} m away and must be within {range:.0} m",
                d.ceil()
            ));
        }
        Ok(())
    }

    /// The answer to the last cast. One that didn't go is due again, and skipped as any spell that
    /// waits too long is, or after a few refusals.
    pub fn answered(&mut self, now: u64, ended: Ended) {
        let Some(job) = self.job.as_mut() else {
            return;
        };
        if ended == Ended::Went {
            job.mana_since = None;
            job.refusals = 0;
            return;
        }
        if job.sent == 0 {
            return;
        }
        job.sent -= 1;
        if ended == Ended::NoMana {
            job.index -= 1;
            job.spell_since = *job.mana_since.get_or_insert(now);
            (job.again, job.wait) = (now + MANA_AGAIN_MS, "insufficient mana");
            return;
        }
        job.refusals += 1;
        if job.refusals >= REFUSALS {
            job.failed += 1;
            return;
        }
        job.index -= 1;
        job.spell_since = now;
        let wait = if ended == Ended::Soft {
            SOFT_AGAIN_MS
        } else {
            REFUSED_AGAIN_MS
        };
        (job.again, job.wait) = (now + wait, "the previous cast failed");
    }

    /// One tick: true while a job holds the bot.
    pub fn tick(&mut self, g: &mut dyn Game, s: &BuffBotSettings) -> bool {
        self.holds = self.tick_inner(g, s);
        self.drain(g);
        self.holds
    }

    fn tick_inner(&mut self, g: &mut dyn Game, s: &BuffBotSettings) -> bool {
        if !s.enabled {
            if self.job.is_some() || !self.queue.is_empty() {
                for n in self.line() {
                    self.reply(&n, "Buff Bot has been disabled.");
                }
                self.job = None;
                self.queue.clear();
            }
            "off".clone_into(&mut self.status);
            return false;
        }
        let fight = g.fight_reason();
        if !fight.is_empty() {
            // The fight is no wait of the spell's.
            let now = g.now_ms();
            if let Some(job) = self.job.as_mut() {
                job.spell_since = now;
                job.mana_since = None;
            }
            self.status = format!("Waiting ({fight}). Players queued: {}", self.line().len());
            return false;
        }
        if self.job.is_none() && !self.start_next(g, s) {
            return false;
        }
        let now = g.now_ms();
        let Some(job) = self.job.as_ref() else {
            return false;
        };
        let (name, sent, failed) = (job.name.clone(), job.sent, job.failed);
        if now.saturating_sub(job.started) > JOB_TIMEOUT_MS {
            self.finish(
                g,
                &format!("Buffing timed out after {sent} buffs. Request buffs again if needed."),
            );
            return false;
        }
        if job.index >= job.spells.len() {
            // The last one's answer first, as it may have been refused.
            if g.cast_out() {
                return true;
            }
            let done = if failed == 0 {
                format!("Buffing complete. Buffs sent: {sent}.")
            } else {
                format!("Buffing complete. Buffs sent: {sent}. Failed or skipped: {failed}.")
            };
            self.finish(g, &done);
            return false;
        }
        // Never a cast on someone who walked away: checked before each one.
        if let Err(far) = self.in_range(g, s, &name) {
            self.finish(
                g,
                &format!("Buffing stopped because {far}. Move closer and request buffs again."),
            );
            return false;
        }
        let spell = job.spells[job.index];
        let id = g.find_player(&name);
        let (r, why) = if now < job.again {
            (Cast::Wait, job.wait.to_owned())
        } else {
            g.cast(id, spell)
        };
        let waiting = self.queue.len();
        let Some(job) = self.job.as_mut() else {
            return false;
        };
        match r {
            Cast::Sent => {
                job.sent += 1;
                job.index += 1;
                job.spell_since = now;
            }
            Cast::Failed => {
                job.failed += 1;
                job.index += 1;
                job.spell_since = now;
                job.mana_since = None;
                g.log(format!(
                    "Buff Bot: {} failed on {name} ({why}).",
                    g.spell_name(spell)
                ));
            }
            Cast::Held => {
                job.spell_since = now;
                job.mana_since = None;
            }
            Cast::Wait => {
                if now.saturating_sub(job.spell_since) > SPELL_WAIT_MS {
                    job.failed += 1;
                    job.index += 1;
                    job.spell_since = now;
                    job.mana_since = None;
                    g.log(format!(
                        "Buff Bot: {} timed out on {name} ({why}). Spell skipped.",
                        g.spell_name(spell)
                    ));
                }
            }
        }
        self.status = format!(
            "Buffing {name} ({}/{}). Players waiting: {waiting}",
            job.index,
            job.spells.len()
        );
        true
    }

    fn start_next(&mut self, g: &mut dyn Game, s: &BuffBotSettings) -> bool {
        while !self.queue.is_empty() {
            let name = self.queue.remove(0);
            if let Err(far) = self.in_range(g, s, &name) {
                self.reply(
                    &name,
                    &format!(
                        "Your turn was skipped because {far}. Move closer and request buffs again."
                    ),
                );
                continue;
            }
            let spells = g.spells_to_cast();
            if spells.is_empty() {
                self.reply(&name, "No buffs are currently available for other players.");
                continue;
            }
            let now = g.now_ms();
            g.log(format!(
                "Buff Bot: Casting buffs on {name} ({} spells).",
                spells.len()
            ));
            self.job = Some(Job {
                name,
                started: now,
                spells,
                index: 0,
                sent: 0,
                failed: 0,
                spell_since: now,
                mana_since: None,
                refusals: 0,
                again: 0,
                wait: "",
            });
            for (i, n) in self.queue.clone().iter().enumerate() {
                self.reply(n, &format!("Your queue position is now {}.", i + 2));
            }
            return true;
        }
        "Enabled. Waiting for a tell.".clone_into(&mut self.status);
        false
    }

    fn finish(&mut self, g: &mut dyn Game, message: &str) {
        let Some(job) = self.job.take() else {
            return;
        };
        self.reply(&job.name, message);
        g.log(format!("Buff Bot: {}: {message}", job.name));
        self.status = self.queue.first().map_or_else(
            || "Enabled. Waiting for a tell.".to_owned(),
            |n| format!("Next: {n}"),
        );
    }

    fn refuse(&mut self, name: &str, why: &str) {
        self.reply(name, &format!("Request declined because {why}."));
    }

    fn reply(&mut self, name: &str, text: &str) {
        if parse::safe_name(name) && self.out.len() < limiter::MAX_OUT_QUEUE {
            self.out.push_back((name.to_owned(), text.to_owned()));
        }
    }

    /// One reply, when its time has come and the limits have room; one past its player's share
    /// this minute is dropped.
    pub(super) fn drain(&mut self, g: &mut dyn Game) {
        let now = g.now_ms();
        if now < self.next_tell_at {
            return;
        }
        while let Some((to, text)) = self.out.front().cloned() {
            if !self.limiter.take_out(&to, now, false) {
                if self.limiter.sent_last_minute(now) >= limiter::MAX_OUT_PER_MINUTE {
                    return;
                }
                self.out.pop_front();
                continue;
            }
            self.out.pop_front();
            g.tell(&to, &text);
            self.next_tell_at = now + TELL_GAP_MS;
            return;
        }
    }
}
