//! Reconnecting after a lost connection: which endings of a session are tried again
//! ([`verdict`]), how long each try waits and how many there are ([`Reconnect`]), when a silent
//! link counts as lost ([`LinkWatch`]), and what the box says meanwhile ([`Reconnect::words`]).
//!
//! There is no clock, link or screen in it. The front door tells it what it saw and carries out
//! what [`Reconnect::tick`] answers; times are seconds on any steady clock.

use std::collections::VecDeque;

/// How long each try of one loss waits before it signs in.
pub const RESUME_WAITS: [f64; 9] = [2.0, 5.0, 10.0, 20.0, 30.0, 60.0, 60.0, 60.0, 60.0];
/// No more than [`WINDOW_TRIES`] tries in this long, over every loss.
pub const WINDOW: f64 = 600.0;
pub const WINDOW_TRIES: usize = 9;
/// A character still in the world is asked for again this often, this many times.
pub const STILL_IN_WORLD_EVERY: f64 = 3.0;
pub const STILL_IN_WORLD_ASKS: u32 = 25;
/// The waits while the server closes the account's last session.
pub const IN_USE_WAITS: [f64; 8] = [1.0, 2.0, 2.0, 3.0, 3.0, 4.0, 4.0, 4.0];
/// A link the server has said nothing on for this long is lost.
pub const QUIET_LIMIT: f64 = 40.0;
/// Two frames this far apart: the computer slept.
pub const SLEEP_GAP: f64 = 30.0;
/// How long the server has to say something after the computer woke.
pub const WAKE_GRACE: f64 = 6.0;
/// How long the lost session is kept, so the automation's watchdog notes the loss.
pub const LINGER: f64 = 1.5;
/// How old the server's last line may be to be shown with a session's end.
pub const LAST_LINE_AGE: f64 = 15.0;
/// How long a signed-in try may stand at character select before it is left there.
pub const ENTRY_WAIT: f64 = 60.0;

/// The box's title while a lost session is tried again.
const LOST_TITLE: &str = "Connection Lost";

/// The key a world's policy turns the feature off by.
pub const FEATURE: &str = "reconnect";

/// How DreamWeave's line begins when it logs a character off for its one-character-per-address
/// rule.
pub const ADDRESS_LOG_OFF: &str = "You have been logged out because";

/// Where a session stood when it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Before the character list.
    SigningIn,
    CharacterSelect,
    Entering,
    InWorld,
}

/// How a session ended, or its entry was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// The server stopped answering.
    LinkLost,
    /// The same, found after the computer slept.
    LinkLostAsleep,
    /// `0xF659`, with its code.
    CharacterError(u32),
    Booted,
    Banned,
    /// A sign-in nothing answered, or that could not be sent.
    Unanswered,
    /// A sign-in the server refused before the link was up.
    Refused,
    /// Anything else, the world's data refused among them.
    Other,
}

/// What an ending leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Sign in again after a wait.
    Resume,
    /// The server is closing the account's last session: sign in again shortly.
    AccountInUse,
    /// Ask to enter again on the same session.
    StillInWorld,
    Final,
}

/// What `ending` leads to for a session that stood at `stage`; `reconnecting` while a try is
/// under way, when a sign-in is the client's own.
#[must_use]
pub fn verdict(ending: Ending, stage: Stage, reconnecting: bool) -> Verdict {
    let by_hand = stage == Stage::SigningIn && !reconnecting;
    match ending {
        Ending::LinkLost | Ending::LinkLostAsleep | Ending::CharacterError(4 | 8) if !by_hand => {
            Verdict::Resume
        }
        Ending::Unanswered if reconnecting => Verdict::Resume,
        // In the world it is another client taking the account.
        Ending::CharacterError(1) if stage == Stage::SigningIn => Verdict::AccountInUse,
        Ending::CharacterError(13 | 16) if stage != Stage::InWorld => Verdict::StillInWorld,
        _ => Verdict::Final,
    }
}

/// Whether the server's last line says it logged the character off on purpose.
#[must_use]
pub fn deliberate_log_off(line: &str) -> bool {
    line.trim_start().starts_with(ADDRESS_LOG_OFF)
}

/// Whether automation waits for the player after a reconnect: it was not running when the link
/// was last up, or the world limits bots at all.
#[must_use]
pub const fn holds_automation(was_running: bool, bots_limited: bool) -> bool {
    !was_running || bots_limited
}

/// What the session a reconnect restores is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Target {
    pub world: String,
    /// The character to enter the world as; none ends at character select.
    pub character: Option<String>,
    /// The world is DreamWeave, which keeps one character per network address out in the world.
    pub dreamweave: bool,
}

/// What a session's end said: the game's sentence for it, and the server's last line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    pub reason: String,
    pub line: Option<String>,
}

/// Where a reconnect is.
#[derive(Debug, Clone, PartialEq)]
enum State {
    Idle,
    /// Waiting to sign in at `due`; the lost session is ended at `end_at`.
    Waiting {
        due: f64,
        end_at: f64,
        in_use: bool,
    },
    SigningIn,
    /// Signed in; the named character is entering.
    Entering {
        since: f64,
    },
    /// The entry is asked for again at `due`.
    StillInWorld {
        asked: u32,
        due: f64,
    },
    Failed(String),
}

/// What the front door does this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    /// End the lost session.
    EndSession,
    /// Sign in again, to enter as the target's character.
    SignIn,
    /// Ask to enter the world again on the session that is up.
    EnterAgain,
    /// The session is back: put the player's settings back.
    Restored,
}

/// The session as a frame finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct At {
    /// A session is up, lost or not.
    pub up: bool,
    /// Where a session with nothing wrong stands.
    pub stage: Option<Stage>,
    /// The target's character is on the account's list.
    pub listed: bool,
}

/// The box a reconnect shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub title: &'static str,
    pub text: String,
    /// Still trying, with a Cancel; else it has given up, with an OK.
    pub trying: bool,
    /// A wait the player can cut short.
    pub try_now: bool,
}

/// One client's reconnecting.
#[derive(Debug, Clone)]
pub struct Reconnect {
    state: State,
    target: Target,
    said: Said,
    /// The try of this loss, from 1, and the sign-ins made while the account was in use.
    try_no: usize,
    in_use: usize,
    asleep: bool,
    /// When each try of the last [`WINDOW`] signed in.
    tries: VecDeque<f64>,
}

impl Default for Reconnect {
    fn default() -> Self {
        Self {
            state: State::Idle,
            target: Target::default(),
            said: Said::default(),
            try_no: 0,
            in_use: 0,
            asleep: false,
            tries: VecDeque::new(),
        }
    }
}

impl Reconnect {
    /// Whether a reconnect is under way or has just given up.
    #[must_use]
    pub fn active(&self) -> bool {
        self.state != State::Idle
    }

    /// Whether a try is under way: a sign-in now is the client's own.
    #[must_use]
    pub fn trying(&self) -> bool {
        !matches!(self.state, State::Idle | State::Failed(_))
    }

    #[must_use]
    pub fn target(&self) -> &Target {
        &self.target
    }

    /// A session ended, or its entry was refused, at `stage`. `target` is what to restore, read
    /// while the session was whole; it is kept from the first loss on. Returns what it leads to;
    /// after [`Verdict::Final`] with nothing under way the old box stands.
    pub fn lost(
        &mut self,
        now: f64,
        ending: Ending,
        stage: Stage,
        target: &Target,
        said: Said,
    ) -> Verdict {
        let trying = self.trying();
        let mut v = verdict(ending, stage, trying);
        if said.line.as_deref().is_some_and(deliberate_log_off) && !trying {
            v = Verdict::Final;
        }
        if !trying {
            if v == Verdict::Final {
                self.state = State::Idle;
                return v;
            }
            self.target = target.clone();
            self.try_no = 0;
            self.in_use = 0;
        }
        // The first reason stays unless this ending is a new kind of trouble.
        if !trying || v != Verdict::Resume || self.said.reason.is_empty() {
            self.said = said;
        }
        if !trying {
            self.asleep = ending == Ending::LinkLostAsleep;
        }
        match v {
            Verdict::Resume => self.wait_for_next(now),
            Verdict::AccountInUse => match IN_USE_WAITS.get(self.in_use) {
                Some(wait) => {
                    self.in_use += 1;
                    self.state = State::Waiting {
                        due: now + wait,
                        end_at: now + LINGER.min(*wait),
                        in_use: true,
                    };
                }
                None => self.fail(format!(
                    "Pyreal signed in {} times and the account was still in use.",
                    IN_USE_WAITS.len()
                )),
            },
            Verdict::StillInWorld => match self.state {
                State::StillInWorld { asked, .. } if asked >= STILL_IN_WORLD_ASKS => {
                    let mut note = format!(
                        "Pyreal asked again for {}.",
                        seconds(STILL_IN_WORLD_EVERY * f64::from(STILL_IN_WORLD_ASKS))
                    );
                    if self.target.dreamweave {
                        note.push_str(
                            " On DreamWeave this also happens while another of your characters \
                             is out in the world from your network address.",
                        );
                    }
                    self.fail(note);
                }
                State::StillInWorld { .. } => {}
                _ => {
                    self.state = State::StillInWorld {
                        asked: 0,
                        due: now + STILL_IN_WORLD_EVERY,
                    };
                }
            },
            Verdict::Final => self.fail(String::new()),
        }
        v
    }

    /// The next try of this loss, when there is one left.
    fn wait_for_next(&mut self, now: f64) {
        while self.tries.front().is_some_and(|t| now - t >= WINDOW) {
            self.tries.pop_front();
        }
        if self.tries.len() >= WINDOW_TRIES {
            return self.fail(format!(
                "Pyreal signed in again {WINDOW_TRIES} times in ten minutes."
            ));
        }
        let Some(wait) = RESUME_WAITS.get(self.try_no) else {
            return self.fail(format!(
                "Pyreal tried to sign in again {} times.",
                RESUME_WAITS.len()
            ));
        };
        self.try_no += 1;
        self.state = State::Waiting {
            due: now + wait,
            end_at: now + LINGER,
            in_use: false,
        };
    }

    fn fail(&mut self, note: String) {
        let mut text = self.said.reason.trim().to_owned();
        if let Some(line) = self.said.line.as_deref() {
            text.push_str("\n\n");
            text.push_str(&last_line_words(line));
        }
        if !note.is_empty() {
            text.push_str("\n\n");
            text.push_str(&note);
        }
        self.state = State::Failed(text.trim().to_owned());
    }

    /// One frame: what the front door does now, if anything.
    pub fn tick(&mut self, now: f64, at: At) -> Option<Do> {
        match self.state {
            State::Waiting { due, end_at, .. } => {
                if at.up {
                    // The lost session goes first, a frame ahead of the sign-in.
                    return (now >= end_at.min(due)).then_some(Do::EndSession);
                }
                if now < due {
                    return None;
                }
                self.tries.push_back(now);
                self.state = State::SigningIn;
                Some(Do::SignIn)
            }
            // The try's session went without a word: the next try.
            State::SigningIn | State::Entering { .. } if !at.up => {
                self.wait_for_next(now);
                None
            }
            State::SigningIn | State::Entering { .. } => match at.stage {
                Some(Stage::InWorld) => self.restored(),
                Some(Stage::CharacterSelect) => {
                    let since = match self.state {
                        State::Entering { since } => since,
                        _ => now,
                    };
                    if self.target.character.is_none() || !at.listed || now - since >= ENTRY_WAIT {
                        return self.restored();
                    }
                    self.state = State::Entering { since };
                    None
                }
                _ => None,
            },
            State::StillInWorld { asked, due } => {
                if at.stage == Some(Stage::InWorld) {
                    return self.restored();
                }
                if !at.up {
                    // The session went some other way: nothing is left to ask.
                    self.state = State::Idle;
                    return Some(Do::Restored);
                }
                if now < due {
                    return None;
                }
                self.state = State::StillInWorld {
                    asked: asked + 1,
                    due: now + STILL_IN_WORLD_EVERY,
                };
                Some(Do::EnterAgain)
            }
            State::Idle | State::Failed(_) => None,
        }
    }

    fn restored(&mut self) -> Option<Do> {
        self.state = State::Idle;
        Some(Do::Restored)
    }

    /// The player cut the wait short.
    pub fn try_now(&mut self, now: f64) {
        if let State::Waiting { due, end_at, .. } = &mut self.state {
            *due = now;
            *end_at = now;
        }
    }

    /// The player called it off, or closed the box it gave up with.
    pub fn clear(&mut self) {
        self.state = State::Idle;
    }

    /// What the box says at `now`; none while nothing is under way.
    #[must_use]
    pub fn words(&self, now: f64) -> Option<Words> {
        let t = &self.target;
        let of = RESUME_WAITS.len();
        let k = self.try_no;
        let (title, plan, try_now) = match &self.state {
            State::Idle => return None,
            State::Failed(text) => {
                return Some(Words {
                    title: "Unable to Continue",
                    text: text.clone(),
                    trying: false,
                    try_now: false,
                })
            }
            State::Waiting {
                due, in_use: true, ..
            } => (
                "Account in Use",
                format!(
                    "The server is closing this account's last session. Pyreal will sign in \
                     again in {}.",
                    seconds(due - now)
                ),
                true,
            ),
            State::Waiting { due, .. } => {
                let who = t
                    .character
                    .as_deref()
                    .map_or_else(String::new, |c| format!(" as {c}"));
                (
                    LOST_TITLE,
                    format!(
                        "Pyreal will sign in to {} again{who} in {}. This is try {k} of {of}.",
                        t.world,
                        seconds(due - now)
                    ),
                    true,
                )
            }
            State::SigningIn => (
                LOST_TITLE,
                format!("Signing in to {} again. This is try {k} of {of}.", t.world),
                false,
            ),
            State::Entering { .. } => (
                LOST_TITLE,
                format!(
                    "Signed in to {}. Entering the world as {}.",
                    t.world,
                    t.character.as_deref().unwrap_or_default()
                ),
                false,
            ),
            State::StillInWorld { asked, .. } => {
                let left =
                    STILL_IN_WORLD_EVERY * f64::from(STILL_IN_WORLD_ASKS.saturating_sub(*asked));
                (
                    "Still in the World",
                    format!("Pyreal is asking again for up to {} more.", seconds(left)),
                    false,
                )
            }
        };
        let mut text = self.said.reason.trim().to_owned();
        if self.asleep {
            text.push_str(" The computer was asleep.");
        }
        if let Some(line) = self.said.line.as_deref() {
            text.push_str("\n\n");
            text.push_str(&last_line_words(line));
        }
        text.push_str("\n\n");
        text.push_str(&plan);
        Some(Words {
            title,
            text: text.trim().to_owned(),
            trying: true,
            try_now,
        })
    }
}

/// The server's last line, as a box shows it under the reason.
#[must_use]
pub fn last_line_words(line: &str) -> String {
    format!("The server's last message: {}", line.trim())
}

/// A wait in whole seconds, as words.
fn seconds(s: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: a wait of at most a few minutes, rounded up to a whole second.
    let n = s.max(0.0).ceil() as u64;
    if n == 1 {
        "1 second".to_owned()
    } else {
        format!("{n} seconds")
    }
}

/// Why [`LinkWatch`] calls a link lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    Quiet,
    AfterSleep,
}

/// Watches a link that is up for a server gone quiet, and for the computer's sleep.
#[derive(Debug, Clone, Copy, Default)]
pub struct LinkWatch {
    last_quiet: Option<f64>,
    /// The server has been heard on this link: a link new to the watch reads as silent since
    /// long ago until its first datagram.
    alive: bool,
    /// When the computer woke, until the server is heard again.
    woke: Option<f64>,
}

impl LinkWatch {
    /// One frame: `gap` seconds after the last one by the wall clock, with the server heard
    /// `quiet` seconds ago (none with no link to it).
    pub fn step(&mut self, now: f64, gap: f64, quiet: Option<f64>) -> Option<Lost> {
        self.step_within(now, gap, quiet, QUIET_LIMIT)
    }

    /// [`Self::step`] with a limit of the caller's own on the server's silence.
    pub fn step_within(
        &mut self,
        now: f64,
        gap: f64,
        quiet: Option<f64>,
        limit: f64,
    ) -> Option<Lost> {
        let Some(quiet) = quiet else {
            *self = Self::default();
            return None;
        };
        let heard = self.last_quiet.is_some_and(|last| quiet < last);
        self.last_quiet = Some(quiet);
        self.alive |= heard || quiet < limit;
        if !self.alive {
            return None;
        }
        if gap >= SLEEP_GAP {
            self.woke = Some(now);
            return None;
        }
        if let Some(woke) = self.woke {
            if heard {
                self.woke = None;
            } else if now - woke >= WAKE_GRACE {
                self.woke = None;
                return Some(Lost::AfterSleep);
            }
            return None;
        }
        (quiet >= limit).then_some(Lost::Quiet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lark() -> Target {
        Target {
            world: "Frostfell".into(),
            character: Some("Lark".into()),
            dreamweave: false,
        }
    }

    fn said(reason: &str) -> Said {
        Said {
            reason: reason.into(),
            line: None,
        }
    }

    const GONE: At = At {
        up: false,
        stage: None,
        listed: false,
    };

    fn at(stage: Stage) -> At {
        At {
            up: true,
            stage: Some(stage),
            listed: true,
        }
    }

    /// A lost session that is still up, with its notice standing.
    const DEAD: At = At {
        up: true,
        stage: None,
        listed: false,
    };

    #[test]
    fn a_lost_link_a_restart_and_a_sleep_are_tried_again_and_refusals_are_final() {
        use Ending::{Banned, Booted, CharacterError, LinkLost, LinkLostAsleep, Other, Refused};
        for stage in [Stage::InWorld, Stage::Entering, Stage::CharacterSelect] {
            for e in [
                LinkLost,
                LinkLostAsleep,
                CharacterError(4),
                CharacterError(8),
            ] {
                assert_eq!(
                    verdict(e, stage, false),
                    Verdict::Resume,
                    "{e:?} at {stage:?}"
                );
            }
            // Booted covers a wrong password and a wrong version; 21 is a full server.
            for e in [
                Booted,
                Banned,
                Refused,
                Other,
                CharacterError(21),
                CharacterError(3),
            ] {
                assert_eq!(
                    verdict(e, stage, false),
                    Verdict::Final,
                    "{e:?} at {stage:?}"
                );
                assert_eq!(
                    verdict(e, stage, true),
                    Verdict::Final,
                    "{e:?} at {stage:?}"
                );
            }
        }
    }

    #[test]
    fn a_sign_in_by_hand_is_not_tried_again_but_for_an_account_in_use() {
        let by_hand = |e| verdict(e, Stage::SigningIn, false);
        assert_eq!(by_hand(Ending::Unanswered), Verdict::Final);
        assert_eq!(by_hand(Ending::LinkLost), Verdict::Final);
        assert_eq!(by_hand(Ending::CharacterError(4)), Verdict::Final);
        assert_eq!(by_hand(Ending::CharacterError(1)), Verdict::AccountInUse);
        let own = |e| verdict(e, Stage::SigningIn, true);
        assert_eq!(own(Ending::Unanswered), Verdict::Resume);
        assert_eq!(own(Ending::CharacterError(4)), Verdict::Resume);
        assert_eq!(own(Ending::CharacterError(1)), Verdict::AccountInUse);
    }

    #[test]
    fn another_client_taking_the_account_is_final() {
        for stage in [Stage::InWorld, Stage::CharacterSelect, Stage::Entering] {
            assert_eq!(
                verdict(Ending::CharacterError(1), stage, false),
                Verdict::Final
            );
        }
    }

    #[test]
    fn a_character_still_in_the_world_is_asked_for_again_at_entry_only() {
        for code in [13, 16] {
            let e = Ending::CharacterError(code);
            assert_eq!(verdict(e, Stage::Entering, false), Verdict::StillInWorld);
            assert_eq!(verdict(e, Stage::Entering, true), Verdict::StillInWorld);
            assert_eq!(verdict(e, Stage::InWorld, false), Verdict::Final);
        }
    }

    /// Runs one unanswered try: the lost session ended, the sign-in made, nothing answering.
    fn unanswered_try(r: &mut Reconnect, now: &mut f64, wait: f64) {
        assert_eq!(r.tick(*now + wait - 0.1, GONE), None, "not before its time");
        *now += wait;
        assert_eq!(r.tick(*now, GONE), Some(Do::SignIn));
        // The 20 login requests go unanswered.
        *now += 40.0;
        r.lost(
            *now,
            Ending::Unanswered,
            Stage::SigningIn,
            &lark(),
            said("No answer."),
        );
    }

    #[test]
    fn a_loss_is_tried_nine_times_on_the_schedule_and_then_gives_up() {
        let mut r = Reconnect::default();
        let mut now = 100.0;
        let v = r.lost(
            now,
            Ending::LinkLost,
            Stage::InWorld,
            &lark(),
            said("Lost."),
        );
        assert_eq!(v, Verdict::Resume);
        // The lost session is kept a moment, then ended a frame ahead of the sign-in.
        assert_eq!(r.tick(now + 1.0, DEAD), None);
        assert_eq!(r.tick(now + LINGER, DEAD), Some(Do::EndSession));
        for (i, wait) in RESUME_WAITS.into_iter().enumerate() {
            let w = r.words(now).expect("a box");
            assert!(w.trying && w.try_now);
            assert!(
                w.text.contains(&format!("This is try {} of 9.", i + 1)),
                "{}",
                w.text
            );
            unanswered_try(&mut r, &mut now, wait);
        }
        let w = r.words(now).expect("the box it gives up with");
        assert!(!w.trying);
        assert_eq!(w.text, "Lost.\n\nPyreal tried to sign in again 9 times.");
        assert_eq!(r.tick(now + 600.0, GONE), None, "nothing more is tried");
        assert!(!r.trying());
    }

    #[test]
    fn a_try_that_gets_in_enters_as_the_character_and_puts_the_settings_back() {
        let mut r = Reconnect::default();
        r.lost(
            0.0,
            Ending::LinkLost,
            Stage::InWorld,
            &lark(),
            said("Lost."),
        );
        assert_eq!(r.tick(1.5, DEAD), Some(Do::EndSession));
        assert_eq!(r.tick(2.0, GONE), Some(Do::SignIn));
        assert_eq!(r.tick(3.0, at(Stage::SigningIn)), None);
        assert!(r
            .words(3.0)
            .expect("a box")
            .text
            .contains("Signing in to Frostfell again."));
        assert_eq!(r.tick(4.0, at(Stage::CharacterSelect)), None);
        assert!(r
            .words(4.0)
            .expect("a box")
            .text
            .ends_with("Signed in to Frostfell. Entering the world as Lark."));
        assert_eq!(r.tick(5.0, at(Stage::Entering)), None);
        assert_eq!(r.tick(9.0, at(Stage::InWorld)), Some(Do::Restored));
        assert!(!r.active());
        assert_eq!(r.words(9.0), None);
    }

    #[test]
    fn a_loss_at_character_select_ends_at_character_select() {
        let mut r = Reconnect::default();
        let target = Target {
            character: None,
            ..lark()
        };
        r.lost(
            0.0,
            Ending::LinkLost,
            Stage::CharacterSelect,
            &target,
            said("Lost."),
        );
        assert!(!r.words(0.0).expect("a box").text.contains(" as "));
        assert_eq!(r.tick(1.5, DEAD), Some(Do::EndSession));
        assert_eq!(r.tick(2.0, GONE), Some(Do::SignIn));
        assert_eq!(r.tick(4.0, at(Stage::CharacterSelect)), Some(Do::Restored));
    }

    #[test]
    fn a_character_gone_from_the_account_leaves_the_player_at_character_select() {
        let mut r = Reconnect::default();
        r.lost(
            0.0,
            Ending::LinkLost,
            Stage::InWorld,
            &lark(),
            said("Lost."),
        );
        r.tick(1.5, DEAD);
        r.tick(2.0, GONE);
        let unlisted = At {
            listed: false,
            ..at(Stage::CharacterSelect)
        };
        assert_eq!(r.tick(4.0, unlisted), Some(Do::Restored));
    }

    #[test]
    fn a_refusal_during_a_try_is_final_and_keeps_the_first_reason_for_a_plain_failure() {
        let mut r = Reconnect::default();
        r.lost(
            0.0,
            Ending::LinkLost,
            Stage::InWorld,
            &lark(),
            said("Lost."),
        );
        r.tick(1.5, DEAD);
        r.tick(2.0, GONE);
        // A wrong password is a boot.
        let v = r.lost(
            3.0,
            Ending::Booted,
            Stage::SigningIn,
            &lark(),
            said("You have been booted."),
        );
        assert_eq!(v, Verdict::Final);
        let w = r.words(3.0).expect("a box");
        assert!(!w.trying);
        assert_eq!(w.text, "You have been booted.");
        assert_eq!(r.tick(100.0, GONE), None);
    }

    #[test]
    fn a_final_ending_with_nothing_under_way_leaves_the_old_box() {
        let mut r = Reconnect::default();
        for e in [Ending::Booted, Ending::Banned, Ending::CharacterError(21)] {
            let v = r.lost(0.0, e, Stage::InWorld, &lark(), said("Gone."));
            assert_eq!(v, Verdict::Final);
            assert!(!r.active());
        }
    }

    #[test]
    fn a_deliberate_log_off_line_before_a_loss_makes_it_final() {
        let line = "You have been logged out because another character entered the world.";
        assert!(deliberate_log_off(line));
        assert!(!deliberate_log_off(
            "Broadcast from System> shutting down NOW!!!!"
        ));
        let mut r = Reconnect::default();
        let v = r.lost(
            0.0,
            Ending::LinkLost,
            Stage::InWorld,
            &lark(),
            Said {
                reason: "Lost.".into(),
                line: Some(line.into()),
            },
        );
        assert_eq!(v, Verdict::Final);
        assert!(!r.active());
        assert_eq!(r.tick(60.0, GONE), None);
    }

    #[test]
    fn the_servers_last_line_is_in_the_box() {
        let mut r = Reconnect::default();
        r.lost(
            0.0,
            Ending::CharacterError(4),
            Stage::InWorld,
            &lark(),
            Said {
                reason: "The server went down.".into(),
                line: Some("Broadcast from System> shutting down NOW!!!!".into()),
            },
        );
        assert_eq!(
            r.words(0.0).expect("a box").text,
            "The server went down.\n\nThe server's last message: Broadcast from System> \
             shutting down NOW!!!!\n\nPyreal will sign in to Frostfell again as Lark in 2 \
             seconds. This is try 1 of 9."
        );
    }

    #[test]
    fn a_character_still_in_the_world_is_asked_for_25_times_3_seconds_apart() {
        let mut r = Reconnect::default();
        let still = Ending::CharacterError(13);
        let mut now = 0.0;
        let v = r.lost(
            now,
            still,
            Stage::Entering,
            &lark(),
            said("Still in the world."),
        );
        assert_eq!(v, Verdict::StillInWorld);
        assert_eq!(
            r.words(now).expect("a box").text,
            "Still in the world.\n\nPyreal is asking again for up to 75 seconds more."
        );
        for _ in 0..STILL_IN_WORLD_ASKS {
            assert_eq!(r.tick(now + 2.9, DEAD), None);
            now += STILL_IN_WORLD_EVERY;
            assert_eq!(r.tick(now, DEAD), Some(Do::EnterAgain));
            r.lost(
                now + 0.2,
                still,
                Stage::Entering,
                &lark(),
                said("Still in the world."),
            );
        }
        assert!((now - 75.0).abs() < 1e-9);
        let w = r.words(now).expect("the box it gives up with");
        assert!(!w.trying);
        assert_eq!(
            w.text,
            "Still in the world.\n\nPyreal asked again for 75 seconds."
        );
    }

    #[test]
    fn a_character_let_in_on_a_later_ask_ends_the_asking() {
        let mut r = Reconnect::default();
        r.lost(
            0.0,
            Ending::CharacterError(13),
            Stage::Entering,
            &lark(),
            said("Still in the world."),
        );
        assert_eq!(r.tick(3.0, DEAD), Some(Do::EnterAgain));
        assert_eq!(r.tick(3.5, at(Stage::Entering)), None);
        assert_eq!(r.tick(5.0, at(Stage::InWorld)), Some(Do::Restored));
        assert!(!r.active());
    }

    #[test]
    fn dreamweaves_address_rule_is_named_when_the_asking_gives_up() {
        let mut r = Reconnect::default();
        let target = Target {
            dreamweave: true,
            ..lark()
        };
        let still = Ending::CharacterError(13);
        let mut now = 0.0;
        r.lost(
            now,
            still,
            Stage::Entering,
            &target,
            said("Still in the world."),
        );
        for _ in 0..STILL_IN_WORLD_ASKS {
            now += STILL_IN_WORLD_EVERY;
            r.tick(now, DEAD);
            r.lost(
                now,
                still,
                Stage::Entering,
                &target,
                said("Still in the world."),
            );
        }
        assert!(r
            .words(now)
            .expect("a box")
            .text
            .ends_with("out in the world from your network address."));
    }

    #[test]
    fn an_account_in_use_is_signed_in_to_again_shortly_eight_times() {
        let mut r = Reconnect::default();
        let in_use = Ending::CharacterError(1);
        let mut now = 0.0;
        for wait in IN_USE_WAITS {
            let v = r.lost(now, in_use, Stage::SigningIn, &lark(), said("In use."));
            assert_eq!(v, Verdict::AccountInUse);
            assert!(r
                .words(now)
                .expect("a box")
                .text
                .contains("closing this account's last session"));
            assert_eq!(r.tick(now + wait - 0.1, GONE), None);
            now += wait;
            assert_eq!(r.tick(now, GONE), Some(Do::SignIn));
        }
        r.lost(now, in_use, Stage::SigningIn, &lark(), said("In use."));
        assert!(!r.trying());
        assert_eq!(
            r.words(now).expect("a box").text,
            "In use.\n\nPyreal signed in 8 times and the account was still in use."
        );
    }

    #[test]
    fn a_session_that_keeps_dropping_stops_being_restored_after_nine_tries_in_ten_minutes() {
        let mut r = Reconnect::default();
        let mut now = 0.0;
        for _ in 0..WINDOW_TRIES {
            let v = r.lost(
                now,
                Ending::LinkLost,
                Stage::InWorld,
                &lark(),
                said("Lost."),
            );
            assert_eq!(v, Verdict::Resume);
            assert_eq!(r.tick(now + LINGER, DEAD), Some(Do::EndSession));
            now += RESUME_WAITS[0];
            assert_eq!(r.tick(now, GONE), Some(Do::SignIn));
            now += 5.0;
            assert_eq!(r.tick(now, at(Stage::InWorld)), Some(Do::Restored));
            now += 10.0;
        }
        r.lost(
            now,
            Ending::LinkLost,
            Stage::InWorld,
            &lark(),
            said("Lost."),
        );
        let w = r.words(now).expect("the box it gives up with");
        assert!(!w.trying);
        assert_eq!(
            w.text,
            "Lost.\n\nPyreal signed in again 9 times in ten minutes."
        );
        // Ten minutes on, a loss is tried again.
        r.clear();
        now += WINDOW;
        let v = r.lost(
            now,
            Ending::LinkLost,
            Stage::InWorld,
            &lark(),
            said("Lost."),
        );
        assert_eq!(v, Verdict::Resume);
        assert!(r.trying());
    }

    #[test]
    fn try_now_cuts_the_wait_short_and_cancel_ends_it() {
        let mut r = Reconnect::default();
        r.lost(
            0.0,
            Ending::LinkLost,
            Stage::InWorld,
            &lark(),
            said("Lost."),
        );
        r.try_now(0.5);
        // The lost session still goes a frame ahead of the sign-in.
        assert_eq!(r.tick(0.5, DEAD), Some(Do::EndSession));
        assert_eq!(r.tick(0.6, GONE), Some(Do::SignIn));
        r.clear();
        assert!(!r.active());
        assert_eq!(r.tick(100.0, GONE), None);
    }

    #[test]
    fn a_sleep_is_said_in_the_box() {
        let mut r = Reconnect::default();
        r.lost(
            0.0,
            Ending::LinkLostAsleep,
            Stage::InWorld,
            &lark(),
            said("The connection was lost."),
        );
        assert!(r
            .words(0.0)
            .expect("a box")
            .text
            .starts_with("The connection was lost. The computer was asleep."));
    }

    #[test]
    fn a_quiet_link_is_lost_after_forty_seconds() {
        let mut w = LinkWatch::default();
        let mut now = 0.0;
        let mut quiet = 0.0;
        while quiet < QUIET_LIMIT - 0.5 {
            assert_eq!(w.step(now, 0.5, Some(quiet)), None, "at {quiet}");
            now += 0.5;
            quiet += 0.5;
        }
        assert_eq!(w.step(now, 0.5, Some(QUIET_LIMIT)), Some(Lost::Quiet));
        // No link, nothing to watch.
        assert_eq!(w.step(now, 0.5, None), None);
    }

    #[test]
    fn a_link_the_server_has_not_spoken_on_yet_is_not_called_lost() {
        let mut w = LinkWatch::default();
        // A new connection's last datagram reads as the start of the clock.
        assert_eq!(w.step(0.0, 0.1, Some(900.0)), None);
        assert_eq!(w.step(0.1, 0.1, Some(900.1)), None);
        assert_eq!(w.step(0.2, 0.1, Some(0.0)), None, "its first datagram");
        assert_eq!(w.step(50.0, 0.1, Some(49.8)), Some(Lost::Quiet));
    }

    #[test]
    fn a_server_that_answers_after_a_sleep_keeps_its_session() {
        let mut w = LinkWatch::default();
        assert_eq!(w.step(0.0, 0.1, Some(1.0)), None);
        // An hour asleep: the quiet time is whatever the clock made of it.
        assert_eq!(w.step(1.0, 3600.0, Some(3601.0)), None);
        assert_eq!(w.step(2.0, 1.0, Some(3602.0)), None);
        assert_eq!(w.step(3.0, 1.0, Some(0.2)), None, "heard again");
        assert_eq!(w.step(20.0, 1.0, Some(3.0)), None);
    }

    #[test]
    fn a_server_that_says_nothing_for_six_seconds_after_a_sleep_is_lost() {
        let mut w = LinkWatch::default();
        assert_eq!(w.step(0.0, 0.1, Some(1.0)), None);
        assert_eq!(w.step(1.0, 120.0, Some(2.0)), None);
        assert_eq!(w.step(4.0, 3.0, Some(5.0)), None);
        assert_eq!(w.step(7.0, 3.0, Some(8.0)), Some(Lost::AfterSleep));
        assert_eq!(w.step(8.0, 1.0, Some(9.0)), None, "said once");
    }

    #[test]
    fn automation_waits_unless_it_was_running_on_a_world_with_no_bot_limits() {
        assert!(!holds_automation(true, false));
        assert!(holds_automation(false, false), "the player had stopped it");
        assert!(holds_automation(true, true), "the world limits bots");
    }
}
