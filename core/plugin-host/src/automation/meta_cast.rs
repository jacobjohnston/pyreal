//! A meta's `actiontrycastbyid` from any stance, as RynthAi's `EnsureMagicModeForCast`: each ask
//! takes one bounded step (hold a wand, go into the magic stance) until the character can cast.
//! The run's turn is held between the asks, so Auto-Combat doesn't take its weapon back halfway.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use pyreal_automation::character::{Character, Stance};
use pyreal_automation::heal::FightDrain;
use pyreal_automation::{Activity, After, Answer, Budget, Command, Priority, Step, View, Want};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::{BotFeature, LogCat, Value};

use super::Native;

/// The activity that holds the run's turn while a meta's spell is on its way.
pub const HOLDER: &str = "meta-cast";
/// How long a wand asked for may take to be in hand (`CastWieldResolveTimeoutMs`).
const WIELD_WAIT: f64 = 2.5;
/// How long nothing is tried after a wand or the stance didn't come (`CastWieldCooldownMs`).
const REST: f64 = 5.0;
/// The wands tried before the weapon goes back in hand (`CastWieldFailMax`).
const WIELD_TRIES: u32 = 3;
/// How often the magic stance is asked for (`CastStanceFlipGateMs`).
const STANCE_WAIT: f64 = 1.2;
/// How long the magic stance may take (`CastStanceStuckRecoverMs`).
const STANCE_MOST: f64 = 8.0;
/// The turn is given up this long after the meta last asked.
const ASKED_LATELY: f64 = 1.5;
/// The turn is kept for the cast itself this long at least, and at most.
const CAST_LEAST: f64 = 0.5;
const CAST_MOST: f64 = 6.0;

struct Holder(Arc<AtomicBool>);

impl Activity<Command> for Holder {
    fn log_cat(&self) -> LogCat {
        LogCat::Meta
    }

    fn id(&self) -> &str {
        HOLDER
    }

    fn name(&self) -> &str {
        "Meta"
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
            .then(|| Want::because("The meta is casting a spell."))
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<Command> {
        Step::Working
    }

    fn answered(&mut self, _: &Answer, _: &View<'_>) -> After {
        After::More
    }
}

/// What an ask comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Cast,
    Wait,
    /// Wield the wand, or the weapon again after the wand wouldn't be held.
    Wield(u32),
    Stance,
    NoWand,
}

/// The way to a meta's spell, across its asks. Times are frame time.
#[derive(Debug, Default)]
pub(super) struct MetaCast {
    ready: Arc<AtomicBool>,
    /// The meta last asked, a step taken or waited for.
    asked: Option<f64>,
    /// The weapon the wand took the place of.
    weapon: Option<u32>,
    /// When the wand out was asked for.
    wield: Option<f64>,
    failed: u32,
    /// When the stance was first and last asked for.
    stance: Option<(f64, f64)>,
    rest_until: f64,
    /// The spell went, after steps of its own.
    sent: Option<f64>,
}

impl MetaCast {
    pub(super) fn holder(&self) -> Box<dyn Activity<Command>> {
        Box::new(Holder(Arc::clone(&self.ready)))
    }

    /// One ask. `turn`: nothing else has the run's turn.
    fn ask(&mut self, c: &Character, turn: bool, now: f64) -> Next {
        if c.stance == Stance::Magic {
            // The server drops a spell cast over another: the turn is taken for after it.
            if c.busy {
                self.asked = Some(now);
                return Next::Wait;
            }
            if self.asked.take().is_some() {
                self.sent = Some(now);
            }
            (self.weapon, self.wield, self.failed, self.stance) = (None, None, 0, None);
            self.rest_until = 0.0;
            return Next::Cast;
        }
        let wand = c.pack_casters.first().copied();
        if c.caster.is_none() && wand.is_none() {
            self.asked = None;
            return Next::NoWand;
        }
        if now < self.rest_until {
            return Next::Wait;
        }
        self.asked = Some(now);
        if !turn || c.busy {
            return Next::Wait;
        }
        if let (None, Some(wand)) = (c.caster, wand) {
            self.stance = None;
            if let Some(at) = self.wield {
                if now - at < WIELD_WAIT {
                    return Next::Wait;
                }
                self.wield = None;
                self.failed += 1;
                self.rest(now);
                if self.failed < WIELD_TRIES {
                    return Next::Wait;
                }
                self.failed = 0;
                let weapon = self.weapon.take().filter(|_| c.weapon.is_none());
                return weapon.map_or(Next::Wait, Next::Wield);
            }
            if !c.items_ready {
                return Next::Wait;
            }
            self.weapon = c.weapon.or(self.weapon);
            self.wield = Some(now);
            return Next::Wield(wand);
        }
        (self.wield, self.failed) = (None, 0);
        match self.stance {
            Some((first, _)) if now - first >= STANCE_MOST => {
                self.stance = None;
                self.rest(now);
                Next::Wait
            }
            Some((_, last)) if now - last < STANCE_WAIT => Next::Wait,
            s => {
                self.stance = Some((s.map_or(now, |(first, _)| first), now));
                Next::Stance
            }
        }
    }

    /// Nothing is tried for a while, and the others have the turn.
    fn rest(&mut self, now: f64) {
        self.rest_until = now + REST;
        self.asked = None;
    }

    /// Keep or give up the turn this frame.
    fn tick(&mut self, busy: bool, now: f64) {
        if self.asked.is_some_and(|t| now - t >= ASKED_LATELY) {
            self.asked = None;
            (self.wield, self.stance) = (None, None);
        }
        if self
            .sent
            .is_some_and(|t| now - t >= if busy { CAST_MOST } else { CAST_LEAST })
        {
            self.sent = None;
        }
        self.ready.store(
            self.asked.is_some() || self.sent.is_some(),
            Ordering::Relaxed,
        );
    }
}

impl Native {
    /// `automation.metas_cast(spell)`: what a meta's cast comes to now, `{ answer, wield, stance,
    /// wand, on_self }`. `answer` is RynthAi's: 0 not yet, 1 cast it, 2 it can't be cast.
    pub fn meta_cast(&mut self, frame: &HookFrame<'_>, spell: u32) -> Value {
        let answer = |n: i64| Value::map().with("answer", n);
        let unknown = frame
            .world
            .player_qualities()
            .and_then(|q| q.spell_book.as_ref())
            .is_some_and(|b| !b.contains_key(&spell));
        if spell == 0 || unknown {
            return answer(2);
        }
        let Some(c) = self.character(frame) else {
            return answer(0);
        };
        let running = self.engine.any_on()
            && matches!(self.engine.phase(), pyreal_automation::Phase::Running);
        let turn = !running || self.engine.current() == Some(HOLDER);
        let now = frame.local_time;
        let next = self.meta_casts.ask(&c, turn, now);
        self.meta_casts.tick(c.busy, now);
        match next {
            Next::Cast => answer(1).with(
                "on_self",
                frame.view.selection().is_none()
                    && frame
                        .view
                        .spell(spell)
                        .is_some_and(|s| crate::actions::lands_on_another(s.bitfield)),
            ),
            Next::Wait => answer(0),
            Next::NoWand => answer(0).with("wand", false),
            Next::Stance => answer(0).with("stance", true),
            Next::Wield(id) => {
                if let (Some(w), true) = (c.weapon, c.pack_casters.contains(&id)) {
                    self.combat.put_away(w, id);
                }
                answer(0).with("wield", i64::from(id))
            }
        }
    }

    /// Each frame: the turn is given up once the meta asks no more or its spell went.
    pub(super) fn meta_cast_step(&mut self, frame: &HookFrame<'_>) {
        self.meta_casts
            .tick(frame.world.magic.busy_count > 0, frame.local_time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAND: u32 = 0x5000_0001;
    const BOW: u32 = 0x5000_0002;

    fn archer() -> Character {
        Character {
            stance: Stance::Missile,
            weapon: Some(BOW),
            pack_casters: vec![WAND],
            items_ready: true,
            ..Character::default()
        }
    }

    fn holds(m: &mut MetaCast, now: f64) -> bool {
        m.tick(false, now);
        m.ready.load(Ordering::Relaxed)
    }

    #[test]
    fn a_wand_is_held_and_the_magic_stance_taken_before_the_cast() {
        let (mut m, mut c) = (MetaCast::default(), archer());
        // Another activity has the turn: it is asked for, and nothing is done yet.
        assert_eq!(m.ask(&c, false, 10.0), Next::Wait);
        assert!(holds(&mut m, 10.0));
        assert_eq!(m.ask(&c, true, 10.3), Next::Wield(WAND));
        assert_eq!(m.ask(&c, true, 10.6), Next::Wait);
        (c.caster, c.weapon, c.pack_casters) = (Some(WAND), None, Vec::new());
        assert_eq!(m.ask(&c, true, 11.0), Next::Stance);
        assert_eq!(m.ask(&c, true, 11.3), Next::Wait);
        assert_eq!(m.ask(&c, true, 12.3), Next::Stance);
        c.stance = Stance::Magic;
        assert_eq!(m.ask(&c, true, 12.6), Next::Cast);
        // The turn is kept while the spell goes, then given up.
        assert!(holds(&mut m, 12.8));
        assert!(!holds(&mut m, 13.2));
        // Another spell on its way is waited out, with the turn asked for.
        c.busy = true;
        assert_eq!(m.ask(&c, false, 15.0), Next::Wait);
        assert!(holds(&mut m, 15.0));
        c.busy = false;
        assert_eq!(m.ask(&c, false, 15.3), Next::Cast);
        assert!(!holds(&mut m, 16.0));
        // Already in the magic stance, no turn is asked for.
        assert_eq!(m.ask(&c, false, 20.0), Next::Cast);
        assert!(!holds(&mut m, 20.0));
    }

    #[test]
    fn a_wand_that_will_not_be_held_is_tried_three_times_and_the_weapon_goes_back() {
        let (mut m, mut c) = (MetaCast::default(), archer());
        let mut wields = Vec::new();
        let mut held = 0;
        for i in 0..100 {
            let now = f64::from(i) * 0.3;
            if let Next::Wield(id) = m.ask(&c, true, now) {
                wields.push(id);
                // The bow left the hand and no wand came.
                c.weapon = (id == BOW).then_some(BOW);
            }
            held += u32::from(holds(&mut m, now));
        }
        assert_eq!(wields[..4], [WAND, WAND, WAND, BOW]);
        assert!(held < 45, "the others have most of the time: {held}");
    }

    #[test]
    fn with_no_wand_or_no_more_asks_the_turn_is_not_held() {
        let (mut m, mut c) = (MetaCast::default(), archer());
        m.ask(&c, true, 1.0);
        assert!(holds(&mut m, 2.0));
        assert!(!holds(&mut m, 2.6));
        c.pack_casters.clear();
        assert_eq!(m.ask(&c, true, 3.0), Next::NoWand);
        assert!(!holds(&mut m, 3.0));
    }

    #[test]
    fn a_stance_that_never_comes_gives_the_turn_up_for_a_while() {
        let (mut m, mut c) = (MetaCast::default(), archer());
        (c.caster, c.weapon) = (Some(WAND), None);
        let mut held = 0;
        for i in 0..100 {
            let now = f64::from(i) * 0.3;
            m.ask(&c, true, now);
            held += u32::from(holds(&mut m, now));
        }
        assert!((50..75).contains(&held), "{held}");
    }
}
