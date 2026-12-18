//! Low-Power Mode: while nobody watches, the world isn't drawn. A small card is drawn once a
//! second in its place, frames tick at the rate of what runs (once a second for nothing), a datagram
//! wakes a slowed frame, and sound stops. Only the card's Leave Low-Power Mode button
//! ([`crate::low_power::LowPower::leave`]) brings the full view back, on the next frame: a click
//! on the window, a key or the window taking the focus leaves it on.
//!
//! On by hand ([`crate::low_power::LowPower::set_by_hand`]) it lasts until the player leaves it.
//! On by itself ([`crate::low_power::LowPower::set_automatic`], which the host sets from
//! RynthSuite's switch) it begins when the window stops being the active one and lasts until the
//! player leaves it or the switch goes off.

/// The frame a buff bot or a shop ticks at: about twice a second, enough to answer a tell and
/// start a cast.
pub const BUFF_TICK_MS: u32 = 500;

/// The frame a fight or a walk ticks at: about ten a second, for attack timing and the power bar.
pub const COMBAT_TICK_MS: u32 = 100;

/// The frame with nothing running: once a second, as often as the card is drawn.
pub const IDLE_TICK_MS: u32 = 1_000;

/// How often the card is drawn.
pub const CARD_MS: u32 = 1_000;

/// How long Low-Power shows before the presentation gives back what drawing the world holds
/// ([`crate::present::Presentation::rest`]): long enough that a look at another window and back
/// reloads nothing.
pub const REST_AFTER_SECS: f64 = 60.0;

/// What kind of automation runs, for the frame's rate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Running {
    /// Something that fights or moves the character: combat, following, looting, a vendor trip.
    pub moves: bool,
    /// Something that waits on other players or casts: a buff bot, a shop, self-buffs, vitals.
    pub waits: bool,
}

impl Running {
    /// Whether anything runs.
    #[must_use]
    pub const fn any(self) -> bool {
        self.moves || self.waits
    }

    /// The milliseconds between Low-Power frames for what runs: the fastest rate any of it needs.
    #[must_use]
    pub const fn tick_ms(self) -> u32 {
        if self.moves {
            COMBAT_TICK_MS
        } else if self.waits {
            BUFF_TICK_MS
        } else {
            IDLE_TICK_MS
        }
    }
}

/// What ended a Low-Power frame's wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Woken {
    /// Its time was up.
    Time,
    /// The window took the focus, or had a key, a click or the wheel.
    Window,
    /// A datagram reached the game socket.
    Packet,
}

/// The client's own counts of what Low-Power did, for the monitor and the power runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    /// Frames run while Low-Power showed.
    pub frames: u64,
    /// Frames whose world was drawn while Low-Power showed. Always 0.
    pub world_draws: u64,
    /// Frames that drew the card.
    pub card_draws: u64,
    /// Waits ended by their time, by the window and by a datagram.
    pub waited_out: u64,
    pub woken_by_window: u64,
    pub woken_by_packet: u64,
}

impl Counters {
    /// Count how a wait ended.
    pub fn woke(&mut self, woken: Woken) {
        match woken {
            Woken::Time => self.waited_out += 1,
            Woken::Window => self.woken_by_window += 1,
            Woken::Packet => self.woken_by_packet += 1,
        }
    }
}

/// A change of whether Low-Power shows, for the frame to start or end what goes with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Began,
    Ended,
}

/// Low-Power Mode's state, held by the application.
#[derive(Debug, Default)]
pub struct LowPower {
    /// Held on, and the frame's rate it is held at.
    held: Option<u32>,
    by_hand: bool,
    automatic: bool,
    /// On while the window isn't the active one, whatever runs.
    background: bool,
    /// The player left it: on by itself, it begins again only once the window has been the
    /// active one.
    left: bool,
    tick_ms: Option<u32>,
    /// Something runs ([`Running::any`]).
    running: bool,
    showing: bool,
    /// When the card was last drawn, on the frame clock.
    card_at: Option<f64>,
    /// When it began to show, on the frame clock.
    since: Option<f64>,
    /// The presentation was told to rest in this stretch ([`Self::take_rest`]).
    rested: bool,
    pub counters: Counters,
}

impl LowPower {
    /// Turn it on or off by hand. On, it shows until the player comes back to the window.
    pub fn set_by_hand(&mut self, on: bool) {
        self.by_hand = on;
    }

    /// Hold it on at `tick_ms` whatever the window's focus, until the player leaves it:
    /// `--low-power`, for the power runs. A faster rate for what runs still wins.
    pub fn set_held(&mut self, tick_ms: Option<u32>) {
        self.held = tick_ms;
    }

    /// Whether it shows while the window isn't the active one, whatever runs: Play Several's
    /// switch for its clients.
    pub fn set_in_background(&mut self, on: bool) {
        self.background = on;
    }

    /// Whether it shows while the window isn't the active one, whatever runs.
    #[must_use]
    pub const fn in_background(&self) -> bool {
        self.background
    }

    /// The rate it is held at by `--low-power`, if it is.
    #[must_use]
    pub const fn held_ms(&self) -> Option<u32> {
        self.held
    }

    /// Whether it was turned on by hand.
    #[must_use]
    pub const fn by_hand(&self) -> bool {
        self.by_hand
    }

    /// Whether it turns on by itself while the window isn't the active one: RynthSuite's `switch`.
    /// And the frame's rate for what runs.
    pub fn set_automatic(&mut self, switch: bool, running: Running) {
        self.automatic = switch;
        self.tick_ms = Some(running.tick_ms());
        self.running = running.any();
    }

    /// The rate of what runs, while something does: a frame slowed in the background is never
    /// slower.
    #[must_use]
    pub fn running_tick_ms(&self) -> Option<u32> {
        self.tick_ms.filter(|_| self.running)
    }

    /// The milliseconds between frames while it shows.
    #[must_use]
    pub fn tick_ms(&self) -> u32 {
        match (self.held, self.tick_ms) {
            (Some(held), Some(running)) => held.min(running),
            (held, running) => held.or(running).unwrap_or(IDLE_TICK_MS),
        }
    }

    /// Whether it shows for a window that is or isn't the active one. On by itself, it begins
    /// with another window active and, once showing, stays whatever the focus does.
    #[must_use]
    pub const fn wanted(&self, window_active: bool) -> bool {
        self.held.is_some()
            || self.by_hand
            || ((self.automatic || self.background)
                && !self.left
                && (self.showing || !window_active))
    }

    /// Whether it showed this frame.
    #[must_use]
    pub const fn showing(&self) -> bool {
        self.showing
    }

    /// When it began to show, on the frame clock.
    #[must_use]
    pub const fn since(&self) -> Option<f64> {
        self.since
    }

    /// The player left it: the card's Leave Low-Power Mode button, or the Clients list's Show.
    /// It ends, held or by hand; on by itself, it begins again once another window is active.
    pub fn leave(&mut self) {
        self.by_hand = false;
        self.held = None;
        self.left = true;
    }

    /// Draw the card on the next frame, so a press on it shows at once.
    pub fn draw_card_now(&mut self) {
        self.card_at = None;
    }

    /// Settle whether it shows this frame, at `now` on the frame clock. Answers a change.
    pub fn follow(&mut self, window_active: bool, now: f64) -> Option<Change> {
        let showing = self.wanted(window_active);
        if window_active && !showing {
            self.left = false;
        }
        if showing == self.showing {
            return None;
        }
        self.showing = showing;
        if showing {
            self.since = Some(now);
            self.card_at = None;
            self.rested = false;
            Some(Change::Began)
        } else {
            self.since = None;
            Some(Change::Ended)
        }
    }

    /// Whether the presentation rests now: once a stretch, [`REST_AFTER_SECS`] after it began.
    pub fn take_rest(&mut self, now: f64) -> bool {
        let due = !self.rested
            && self.showing
            && self.since.is_some_and(|at| now - at >= REST_AFTER_SECS);
        self.rested |= due;
        due
    }

    /// Whether the card is drawn this frame: on the first frame and once a second after.
    pub fn card_due(&mut self, now: f64) -> bool {
        let due = self
            .card_at
            .is_none_or(|at| now - at >= f64::from(CARD_MS) / 1_000.0 - 0.002);
        if due {
            self.card_at = Some(now);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The presentation rests once a stretch, a minute in, and again in the next stretch.
    #[test]
    fn it_rests_once_a_stretch_a_while_in() {
        let mut low = LowPower::default();
        low.set_by_hand(true);
        assert_eq!(low.follow(true, 10.0), Some(Change::Began));
        assert!(!low.take_rest(10.0 + REST_AFTER_SECS - 1.0));
        assert!(low.take_rest(10.0 + REST_AFTER_SECS));
        assert!(!low.take_rest(10.0 + REST_AFTER_SECS + 5.0), "once");
        low.leave();
        assert_eq!(low.follow(true, 200.0), Some(Change::Ended));
        assert!(!low.take_rest(400.0), "not while it isn't shown");
        low.set_by_hand(true);
        assert_eq!(low.follow(true, 500.0), Some(Change::Began));
        assert!(
            low.take_rest(500.0 + REST_AFTER_SECS),
            "again in a new stretch"
        );
    }

    /// A buff bot ticks twice a second, anything that moves ten times, nothing running once.
    #[test]
    fn each_kind_of_automation_ticks_at_its_own_rate() {
        assert_eq!(Running::default().tick_ms(), 1_000);
        let buff = Running {
            waits: true,
            moves: false,
        };
        assert_eq!(buff.tick_ms(), 500);
        let fight = Running {
            waits: false,
            moves: true,
        };
        assert_eq!(fight.tick_ms(), 100);
        let both = Running {
            waits: true,
            moves: true,
        };
        assert_eq!(both.tick_ms(), 100);
        let mut lp = LowPower::default();
        assert_eq!(lp.running_tick_ms(), None);
        lp.set_automatic(false, fight);
        assert_eq!(
            lp.running_tick_ms(),
            Some(100),
            "what runs paces the background"
        );
        lp.set_automatic(false, Running::default());
        assert_eq!(lp.running_tick_ms(), None, "nothing runs");
    }

    /// Play Several's switch: every background window goes Low-Power whatever runs, at the rate
    /// of what runs, and stays so with the focus back until the player leaves it; off, a
    /// background window draws on.
    #[test]
    fn the_background_switch_shows_it_whenever_the_window_is_not_active() {
        let mut lp = LowPower::default();
        lp.set_automatic(false, Running::default());
        assert_eq!(
            lp.follow(false, 0.0),
            None,
            "off, nothing runs: no Low-Power"
        );
        lp.set_in_background(true);
        assert!(lp.in_background());
        assert_eq!(lp.follow(true, 1.0), None, "the active window draws");
        assert_eq!(lp.follow(false, 2.0), Some(Change::Began));
        assert_eq!(lp.tick_ms(), IDLE_TICK_MS, "nothing runs: once a second");
        lp.set_automatic(
            false,
            Running {
                moves: false,
                waits: true,
            },
        );
        assert_eq!(lp.tick_ms(), BUFF_TICK_MS, "a buff bot keeps its rate");
        assert_eq!(lp.follow(true, 3.0), None, "the focus back leaves it on");
        lp.leave();
        assert!(lp.in_background(), "leaving keeps the switch");
        assert_eq!(lp.follow(true, 4.0), Some(Change::Ended));
        assert_eq!(lp.follow(true, 5.0), None);
        assert_eq!(lp.follow(false, 6.0), Some(Change::Began));
        lp.set_in_background(false);
        assert_eq!(lp.follow(false, 7.0), Some(Change::Ended));
    }

    /// On by itself it begins while the window is in the background, whatever runs, and lasts
    /// until the player leaves it or the switch goes off. On by hand it lasts until the player
    /// leaves it.
    #[test]
    fn it_shows_in_the_background_and_by_hand_until_the_player_leaves_it() {
        let mut lp = LowPower::default();
        assert_eq!(lp.follow(false, 0.0), None);
        lp.set_automatic(true, Running::default());
        assert_eq!(lp.follow(true, 0.5), None, "the active window draws");
        assert_eq!(lp.follow(false, 1.0), Some(Change::Began));
        assert_eq!(lp.since(), Some(1.0));
        assert_eq!(lp.tick_ms(), IDLE_TICK_MS, "nothing runs: once a second");
        let buff = Running {
            moves: false,
            waits: true,
        };
        lp.set_automatic(true, buff);
        assert_eq!(lp.follow(false, 2.0), None);
        assert_eq!(lp.tick_ms(), BUFF_TICK_MS);
        assert_eq!(lp.follow(true, 3.0), None, "the focus back leaves it on");
        lp.leave();
        assert_eq!(lp.follow(true, 3.5), Some(Change::Ended));
        assert_eq!(lp.follow(false, 4.0), Some(Change::Began));
        lp.set_automatic(false, Running::default());
        assert_eq!(lp.follow(true, 5.0), Some(Change::Ended), "the switch off");

        lp.set_by_hand(true);
        assert_eq!(lp.follow(true, 6.0), Some(Change::Began));
        assert_eq!(lp.follow(true, 6.5), None, "the active window stays");
        lp.leave();
        assert_eq!(lp.follow(true, 7.0), Some(Change::Ended));
        assert!(!lp.by_hand());

        // Held for a power run, it stays through the focus at its rate unless what runs needs a
        // faster one, until the player leaves it.
        lp.set_held(Some(BUFF_TICK_MS));
        assert_eq!(lp.follow(true, 8.0), Some(Change::Began));
        assert_eq!(lp.follow(true, 9.0), None);
        assert_eq!(lp.tick_ms(), BUFF_TICK_MS);
        lp.set_automatic(false, Running::default());
        assert_eq!(lp.tick_ms(), BUFF_TICK_MS);
        lp.set_automatic(
            false,
            Running {
                moves: true,
                waits: false,
            },
        );
        assert_eq!(lp.tick_ms(), COMBAT_TICK_MS);
        lp.leave();
        assert_eq!(lp.follow(true, 10.0), Some(Change::Ended));
        assert_eq!(lp.held_ms(), None);
    }

    /// Left with another window active, on by itself it waits for the window to be the active
    /// one and lose it again before it begins again.
    #[test]
    fn left_in_the_background_it_begins_again_only_after_the_window_was_active() {
        let mut lp = LowPower::default();
        lp.set_automatic(true, Running::default());
        assert_eq!(lp.follow(false, 0.0), Some(Change::Began));
        lp.leave();
        assert_eq!(lp.follow(false, 1.0), Some(Change::Ended));
        assert_eq!(lp.follow(false, 2.0), None, "still in the background");
        assert_eq!(lp.follow(true, 3.0), None);
        assert_eq!(lp.follow(false, 4.0), Some(Change::Began));
    }

    /// The card is drawn on the first frame and then once a second, at whatever rate frames run.
    #[test]
    fn the_card_is_drawn_once_a_second() {
        let mut lp = LowPower::default();
        lp.set_by_hand(true);
        lp.follow(false, 10.0);
        let drawn: Vec<bool> = (0..31)
            .map(|i| lp.card_due(10.0 + f64::from(i) * 0.1))
            .collect();
        assert_eq!(drawn.iter().filter(|d| **d).count(), 4, "{drawn:?}");
        assert!(drawn[0] && drawn[10] && drawn[20] && drawn[30]);
        // Begun again, it draws at once.
        lp.leave();
        lp.follow(false, 20.0);
        lp.set_by_hand(true);
        lp.follow(false, 20.05);
        assert!(lp.card_due(20.05));
        // A press on the window draws it on the next frame.
        assert!(!lp.card_due(20.2));
        lp.draw_card_now();
        assert!(lp.card_due(20.3));
    }
}
