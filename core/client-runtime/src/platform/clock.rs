//! The clock: where the client's time comes from, the one frame limiter, and the timer every
//! consumer reads once a frame.
//!
//! `Clock` is the time source and `Pacer` the frame limiter; `SystemClock` is both on the
//! windowed path, and `FixedStepClock` is the headless run's simulated time source. `Timer` is
//! the retail timer's arithmetic over whichever clock it is handed.
//!
//! The local zone is the host's: `localtime`'s answer on Windows needs the OS calendar, which is
//! not reachable from here, so the host installs its answer (`install_local_utc_offset`) and both
//! clocks report it. With nothing installed a date is formatted in UTC, which is also what the
//! host's own answer is when it cannot tell.

use std::time::Duration;

/// Where the client's time comes from.
///
/// Three readings and nothing else: the monotonic one `Timer` is driven by, the wall-clock one
/// the six `localtime` surfaces and the two RNG seeds read, and the local zone's shift for a given
/// instant (which is `pyreal_desktop::platform::clock::local_utc_offset_secs`).
///
/// `App` holds one of these as a `Box<dyn Clock>` and hands it to the timer update once
/// per frame. That update takes the only monotonic reading, and every consumer reads
/// the same current time. Sampling the clock more than once per frame changes physics results.
pub trait Clock {
    /// Seconds since the clock was created, from the high-resolution counter the client samples
    /// once per frame.
    fn monotonic_secs(&self) -> f64;

    /// `timeGetTime()` -- a millisecond counter that **wraps**, which is why
    /// `pyreal_client_contract::window_proc::frame_sleep_ms` subtracts with `wrapping_sub`.
    fn tick_ms(&self) -> u32;

    /// `time(NULL)`, unrounded and undecided: `None` when the host clock is before the epoch,
    /// which is not representable and is not a case this build has to render.
    ///
    /// The raw reading rather than a number, because the five sites that take it each carry their
    /// own retail fallback -- `0` for the chat stamp and the ban notice, `1` for both RNG seeds --
    /// and those are the CRT's, not this module's.
    fn unix_time(&self) -> Option<Duration>;

    /// `time(NULL)` as the ban notice and the chat stamp take it: seconds, `0` when the host
    /// cannot answer.
    fn unix_secs(&self) -> i64 {
        self.unix_time()
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
    }

    /// The shift from UTC that the CRT's `localtime` would apply to `at`.
    ///
    /// Required, with no default body: the natural default,
    /// `pyreal_desktop::platform::clock::local_utc_offset_secs`, is the
    /// `windows::Globalization::Calendar` call, and a default body naming the `windows` crate
    /// would tie this trait to `pyreal-client`. Both implementations call that function; an
    /// implementation that wants UTC has to say so.
    fn utc_offset_secs(&self, at: i64) -> i32;

    /// The simulated step a `--headless` run advances by, or `None` on the
    /// windowed path, which reads the real clock. See
    /// `pyreal_client_runtime::platform::clock::FixedStepClock`.
    fn fixed_step(&self) -> Option<f64> {
        None
    }
}

/// **the only frame limiter there is**, and inventing another
/// changes the timestep and therefore the physics.
pub trait Pacer {
    /// Sleep this frame's share and return the milliseconds slept, for the recorder.
    fn frame_sleep(&mut self, is_active_app: bool) -> u32;

    /// Rest the frame until `frame_ms` after the last one: a window that can't be seen, which
    /// nothing else spaces, or one slowed in the background. It leaves the timestep to the clock,
    /// as any slower display would.
    fn spaced_frame_sleep(&mut self, _frame_ms: u32) -> u32 {
        self.frame_sleep(true)
    }

    /// [`Self::spaced_frame_sleep`] for a frame slowed in the background, waiting through `wait`,
    /// which is handed what is left and answers whether the window woke the frame early.
    fn woken_frame_sleep(&mut self, frame_ms: u32, _wait: &mut dyn FnMut(Duration) -> bool) -> u32 {
        self.spaced_frame_sleep(frame_ms)
    }
}

/// The milliseconds a frame of a window that can't be seen is spaced to. A tablet runs on its
/// battery, and automation keeps up at about fifteen a second.
const fn hidden_rest_ms() -> u32 {
    if cfg!(target_os = "android") {
        66
    } else {
        HIDDEN_FRAME_MS
    }
}

/// The milliseconds a frame is spaced to, 0 for full speed: the slower of a hidden window's rest
/// and Limit Background FPS's rate (`background_ms`) while the window isn't the active one,
/// that rate no slower than running automation's (`automation_ms`).
#[must_use]
pub fn paced_frame_ms(
    is_active_app: bool,
    window_hidden: bool,
    background_ms: Option<u32>,
    automation_ms: Option<u32>,
) -> u32 {
    let hidden = if window_hidden { hidden_rest_ms() } else { 0 };
    let background = match (is_active_app, background_ms) {
        (false, Some(ms)) => automation_ms.map_or(ms, |a| ms.min(a)),
        _ => 0,
    };
    hidden.max(background)
}

/// How far apart, in milliseconds, frames come at the world list, character select and character
/// creation: about sixty a second. Unpaced, those screens queued GPU work faster than it was done.
pub const SCREENS_BEFORE_WORLD_FRAME_MS: u32 = 16;

/// Pace one frame: at full rate while the window is the active one; a window that can't be seen
/// rests, and one in the background is slowed by Limit Background FPS, which is
/// read every frame, unless a teleport is `arriving` (its destination loads a few milliseconds a
/// frame). While automation runs at `automation_ms` a slowed frame is no slower. No frame comes
/// sooner than `least_ms` after the last. A slowed frame waits on `window`, so taking the focus or
/// a datagram ends the wait. Returns the milliseconds slept.
pub fn pace_frame(
    pacer: &mut dyn Pacer,
    window: &dyn crate::platform::window::WindowHost,
    is_active_app: bool,
    window_hidden: bool,
    arriving: bool,
    automation_ms: Option<u32>,
    least_ms: u32,
) -> u32 {
    let background_ms = slowed_in_background(arriving, window_hidden);
    let ms = paced_frame_ms(is_active_app, window_hidden, background_ms, automation_ms);
    let ms = if arriving {
        ms.min(HIDDEN_FRAME_MS)
    } else {
        ms
    };
    match ms.max(least_ms) {
        0 => pacer.frame_sleep(true),
        ms if ms > HIDDEN_FRAME_MS => {
            pacer.woken_frame_sleep(ms, &mut |left| window.wait_for_wake(left).is_some())
        }
        ms => pacer.spaced_frame_sleep(ms),
    }
}

/// Limit Background FPS's rate, a window's that can't be seen the least, `None` while it is off or
/// a teleport is `arriving`.
#[must_use]
pub fn slowed_in_background(arriving: bool, window_hidden: bool) -> Option<u32> {
    pyreal_client_contract::options::background::frame_ms(window_hidden).filter(|_| !arriving)
}

/// Pace one Low-Power frame: `tick_ms` after the last, or a hidden window's rest while a teleport
/// is `arriving`, waiting on `window`, so taking the focus, a key, a click or a datagram ends the
/// wait. Returns the milliseconds slept and what ended it.
pub fn pace_low_power_frame(
    pacer: &mut dyn Pacer,
    window: &dyn crate::platform::window::WindowHost,
    tick_ms: u32,
    arriving: bool,
) -> (u32, crate::low_power::Woken) {
    let tick_ms = if arriving {
        tick_ms.min(HIDDEN_FRAME_MS)
    } else {
        tick_ms
    };
    let mut woken = crate::low_power::Woken::Time;
    let slept = pacer.woken_frame_sleep(tick_ms, &mut |left| match window.wait_for_wake(left) {
        Some(w) => {
            woken = w;
            true
        }
        None => false,
    });
    (slept, woken)
}

/// Read wall-clock Unix time, leaving each caller's fallback and integer conversion to that caller.
#[must_use]
pub fn system_unix_time() -> Option<Duration> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
}

/// The host's answer to "what shift from UTC would the C runtime's `localtime` apply to this
/// instant", in seconds — installed once by the host (the platform owns the zone database), read
/// by the model wherever the client formats a local date: the chat stamp, the house panel, the
/// fellowship and the `@loadfile` date.
static LOCAL_UTC_OFFSET: std::sync::OnceLock<fn(i64) -> i32> = std::sync::OnceLock::new();

/// Install the host's local-offset answer. The first installation stands; later ones are the
/// same function and are ignored.
pub fn install_local_utc_offset(f: fn(i64) -> i32) {
    let _ = LOCAL_UTC_OFFSET.set(f);
}

/// The shift from UTC the host's `localtime` would apply to `unix_secs`, in seconds; `0` (UTC)
/// before the host has installed its answer, which is what the host's own answer is when it
/// cannot tell.
///
/// The host is asked once for each UTC quarter hour ([`OffsetCache`]), and what the asking cost is
/// added up until [`take_offset_cost`].
#[must_use]
pub fn local_utc_offset_secs(unix_secs: i64) -> i32 {
    let Some(host) = LOCAL_UTC_OFFSET.get() else {
        return 0;
    };
    let mut held = OFFSETS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (cache, cost) = &mut *held;
    let started = std::time::Instant::now();
    cache.answer(unix_secs, cost, *host, &mut || {
        started.elapsed().as_secs_f64()
    })
}

/// The answers [`local_utc_offset_secs`] has kept, and what asking cost since it was last taken.
static OFFSETS: std::sync::Mutex<(OffsetCache, OffsetCost)> =
    std::sync::Mutex::new((OffsetCache::new(), OffsetCost::new()));

/// What the local offset was asked for since the last take, and what the host's answers cost; the
/// count and the time start again from nothing.
pub fn take_offset_cost() -> OffsetCost {
    let mut held = OFFSETS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::take(&mut held.1)
}

/// How many times the local offset was asked for, how many of those the host answered (the rest
/// were kept answers), and the seconds the host's answers took.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OffsetCost {
    pub calls: u32,
    pub asked: u32,
    pub secs: f64,
}

impl OffsetCost {
    const fn new() -> Self {
        Self {
            calls: 0,
            asked: 0,
            secs: 0.0,
        }
    }
}

/// The seconds in a quarter hour. Every zone's offset from UTC is a whole number of quarter hours,
/// and every change of a zone's offset (into or out of daylight saving, or a new rule) falls on a
/// local hour or half or quarter hour, which is a UTC quarter hour too. So every instant of one UTC
/// quarter hour has the same offset, and an answer for one is the answer for all of them.
pub const OFFSET_BUCKET_SECS: i64 = 900;

/// How many quarter hours' answers are kept: the present one and the few fixed instants an
/// interface formats every frame (a character's birth, a house's dates).
const OFFSET_ANSWERS: usize = 8;

/// The local offset's answers, kept by UTC quarter hour ([`OFFSET_BUCKET_SECS`]); the oldest kept
/// answer makes room for a new one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OffsetCache {
    answers: [(i64, i32); OFFSET_ANSWERS],
    held: usize,
    next: usize,
}

impl Default for OffsetCache {
    fn default() -> Self {
        Self::new()
    }
}

impl OffsetCache {
    /// No answers kept.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            answers: [(0, 0); OFFSET_ANSWERS],
            held: 0,
            next: 0,
        }
    }

    /// The offset for `unix_secs`: the answer kept for its quarter hour, or `host`'s, kept. The
    /// call is counted in `cost`, and so are the host's answer and the seconds it took on `clock`
    /// (read before and after).
    pub fn answer(
        &mut self,
        unix_secs: i64,
        cost: &mut OffsetCost,
        host: impl FnOnce(i64) -> i32,
        clock: &mut dyn FnMut() -> f64,
    ) -> i32 {
        cost.calls = cost.calls.saturating_add(1);
        let bucket = unix_secs.div_euclid(OFFSET_BUCKET_SECS);
        if let Some((_, offset)) = self.answers[..self.held].iter().find(|(b, _)| *b == bucket) {
            return *offset;
        }
        let before = clock();
        let offset = host(unix_secs);
        cost.secs += (clock() - before).max(0.0);
        cost.asked = cost.asked.saturating_add(1);
        self.answers[self.next] = (bucket, offset);
        self.next = (self.next + 1) % OFFSET_ANSWERS;
        self.held = (self.held + 1).min(OFFSET_ANSWERS);
        offset
    }
}

/// Today on the computer's own clock, in its own time zone: year, month and day; none when the
/// clock reads before 1970.
#[must_use]
pub fn local_date() -> Option<(i32, u8, u8)> {
    let unix = i64::try_from(system_unix_time()?.as_secs()).ok()?;
    let local = unix + i64::from(local_utc_offset_secs(unix));
    Some(pyreal_assets::art_pack::civil_from_days(
        local.div_euclid(86_400),
    ))
}

/// The simulated step a headless run advances by, one per frame.
///
/// 1/30 s is exactly [`pyreal_physics::globals::MIN_QUANTUM`], so every headless frame opens the
/// physics gate once and the state after *n* frames is the state after *n* sub-steps: a clock
/// added up in thirtieths lands a hair under the quantum on some frames, which the gate's
/// tolerance absorbs. It is **not** a frame rate and it is **not** the gate: see
/// [`Clock::fixed_step`].
pub const HEADLESS_STEP: f64 = pyreal_physics::globals::MIN_QUANTUM;

use std::time::Instant;

use pyreal_client_contract::window_proc::{frame_sleep_ms, spaced_frame_sleep_ms, HIDDEN_FRAME_MS};

/// System clock: monotonic elapsed time, wall-clock Unix time, and frame pacing through
/// the platform sleep adapter.
#[derive(Debug)]
pub struct SystemClock {
    start: Instant,
    /// The frame-sleep stamp -- `timeGetTime()` of the previous frame pace.
    last_frame_tick_ms: u32,
    /// The time a test moves by hand, read in place of the machine's.
    #[cfg(test)]
    by_hand: Option<std::rc::Rc<std::cell::Cell<Duration>>>,
}

impl SystemClock {
    /// Start the system clock from the current monotonic `Instant`
    /// and initialize the last-frame tick to zero.
    #[must_use]
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            last_frame_tick_ms: 0,
            #[cfg(test)]
            by_hand: None,
        }
    }

    /// The time since the clock was created.
    fn elapsed(&self) -> Duration {
        #[cfg(test)]
        if let Some(time) = &self.by_hand {
            return time.get();
        }
        self.start.elapsed()
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn monotonic_secs(&self) -> f64 {
        self.elapsed().as_secs_f64()
    }

    fn tick_ms(&self) -> u32 {
        #[allow(clippy::cast_possible_truncation)]
        // LINT-OK: the deliberate 32-bit wrap `timeGetTime` has, not a float conversion.
        {
            self.elapsed().as_millis() as u32
        }
    }

    fn unix_time(&self) -> Option<Duration> {
        system_unix_time()
    }

    /// The host's zone for that instant, through the answer the host installed.
    fn utc_offset_secs(&self, at: i64) -> i32 {
        local_utc_offset_secs(at)
    }
}

impl Pacer for SystemClock {
    /// Returns the milliseconds slept, for the recorder.
    ///
    /// Active: `Sleep(0)` — a bare yield, no frame limiter. Inactive: frames are spaced at least
    /// 99 ms apart. **Past a hidden or background window's spacing, there is no other limiter**:
    /// inventing one changes the timestep and therefore the physics.
    fn frame_sleep(&mut self, is_active_app: bool) -> u32 {
        let ms = frame_sleep_ms(is_active_app, self.tick_ms(), self.last_frame_tick_ms);
        self.sleep_and_stamp(ms)
    }

    fn spaced_frame_sleep(&mut self, frame_ms: u32) -> u32 {
        let ms = spaced_frame_sleep_ms(frame_ms, self.tick_ms(), self.last_frame_tick_ms);
        self.sleep_and_stamp(ms)
    }

    fn woken_frame_sleep(&mut self, frame_ms: u32, wait: &mut dyn FnMut(Duration) -> bool) -> u32 {
        let ms = spaced_frame_sleep_ms(frame_ms, self.tick_ms(), self.last_frame_tick_ms);
        let start = self.elapsed();
        let end = start + Duration::from_millis(u64::from(ms));
        loop {
            let left = end.saturating_sub(self.elapsed());
            if left.is_zero() || wait(left) {
                break;
            }
        }
        self.last_frame_tick_ms = self.tick_ms();
        u32::try_from((self.elapsed() - start).as_millis()).unwrap_or(u32::MAX)
    }
}

impl SystemClock {
    fn sleep_and_stamp(&mut self, ms: u32) -> u32 {
        if ms == 0 {
            std::thread::yield_now();
        } else {
            std::thread::sleep(Duration::from_millis(u64::from(ms)));
        }
        self.last_frame_tick_ms = self.tick_ms();
        ms
    }
}

/// **Rebuild-only, and only for `--headless`.** The clock whose monotonic reading advances by a
/// fixed step instead of following the wall clock.
///
/// This is not a frame-rate cap and it is not the 30 Hz physics gate: it is what makes the
/// headless capture a *regression test*. The character is stepped by elapsed time, so a capture
/// taken after one wall-clock frame would show the body wherever that machine's scheduler left it.
/// The windowed path uses `SystemClock` and reads the real clock, exactly as
/// the client does.
///
/// It implements `Clock` and **not** `Pacer`: a headless run still paces through a
/// `SystemClock`, because the frame pace's `Sleep(0)` is a yield and not a simulated quantity.
/// [`Self::monotonic_secs`] is still the wall clock, because under a fixed
/// step, local time deliberately remains real so network cadence is independent of frame rate.
#[derive(Debug)]
pub struct FixedStepClock {
    start: Instant,
    step: f64,
}

impl FixedStepClock {
    #[must_use]
    pub fn new(step: f64) -> Self {
        Self {
            start: Instant::now(),
            step,
        }
    }
}

impl Clock for FixedStepClock {
    fn monotonic_secs(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn tick_ms(&self) -> u32 {
        #[allow(clippy::cast_possible_truncation)]
        // LINT-OK: the deliberate 32-bit wrap `timeGetTime` has, not a float conversion.
        {
            self.start.elapsed().as_millis() as u32
        }
    }

    fn unix_time(&self) -> Option<Duration> {
        system_unix_time()
    }

    fn fixed_step(&self) -> Option<f64> {
        Some(self.step)
    }

    /// The host's zone for that instant, through the answer the host installed.
    fn utc_offset_secs(&self, at: i64) -> i32 {
        local_utc_offset_secs(at)
    }
}

/// The `1e-09` second dead band used by both server-time corrections.
///
/// It is not a tolerance on *accepting* a sync -- that is the `external_time < S` gate -- it is
/// the band inside which an accepted sync changes nothing, so a sync that lands within a nanosecond
/// of the clock leaves `external_offset` exactly as it was.
pub const EXTERNAL_TIME_EPSILON: f64 = 1e-09;

/// `Timer` — the one clock, sampled once per frame.
///
/// The timer is sampled once per frame and every consumer reads that sample. Sampling the clock
/// more than once per frame changes physics results.
#[derive(Debug, Default)]
pub struct Timer {
    /// Server-adjusted current time, a double published from [`Self::external_time`] and never
    /// written directly.
    pub cur_time: f64,
    /// Local current time, published from [`Self::elapsed_time`].
    pub local_time: f64,
    /// Server time minus local time.
    ///
    /// **Zero until a `TimeSync` datagram arrives**, and the only thing that ever changes it is
    /// [`Self::set_time`]. That is what keeps a `--headless` run deterministic without the clock
    /// having to special-case the network: with no sync the offset stays 0, so `cur_time` *is*
    /// `elapsed_time` and every fixed-step capture is reproducible.
    external_offset: f64,
    /// The monotonic local watermark.
    ///
    /// Frame-time update raises it and never lowers it; the **only** thing that can move it
    /// backwards is [`Self::set_time`]'s second correction branch.
    elapsed_time: f64,
    /// `elapsed_time + external_offset`, the server-adjusted time.
    external_time: f64,
}

impl Timer {
    /// Initialize all timer state to zero, including elapsed and server-adjusted time.
    /// The caller supplies a clock when updating this state.
    #[must_use]
    pub fn init() -> Self {
        Self {
            cur_time: 0.0,
            local_time: 0.0,
            // The constructor zeroes the offset, the elapsed time and the external time in that
            // order, and zeroes both globals.
            external_offset: 0.0,
            elapsed_time: 0.0,
            external_time: 0.0,
        }
    }

    /// The frame clock the timer advanced to at this frame's sample: seconds since the client
    /// started, stepped by the fixed quantum in a fixed-step run and read from the monotonic clock
    /// otherwise. Unlike [`Self::local_time`] it is simulated whenever the frame is, so a timer
    /// measured against it fires on the same frame of a replay every time.
    #[must_use]
    pub fn elapsed(&self) -> f64 {
        self.elapsed_time
    }

    /// Compute elapsed time from the performance counter.
    ///
    /// Under `FixedStepClock` there is no time source to sample: the simulated clock advances
    /// only in [`Self::update_time`], so a resample taken between two frames must return the same
    /// reading -- which is what the real function returns when no wall time has passed, via its
    /// last-sample watermark. This is what stops [`Self::set_time`] stealing a step.
    fn compute_elapsed_time(&self, clock: &dyn Clock) -> f64 {
        match clock.fixed_step() {
            Some(_) => self.elapsed_time,
            None => clock.monotonic_secs(),
        }
    }

    /// The final two publication stores:
    /// `local_time = elapsed_time; cur_time = external_time`.
    ///
    /// The one deviation is `local_time` under `FixedStepClock`, and it is deliberate -- see
    /// the note in [`Self::update_time`].
    fn publish(&mut self, clock: &dyn Clock) {
        self.local_time = match clock.fixed_step() {
            Some(_) => clock.monotonic_secs(),
            None => self.elapsed_time,
        };
        self.cur_time = self.external_time;
    }

    /// Step 1 of the frame timer update: sample the elapsed time; if it did not move past the
    /// previous `elapsed_time`, keep the previous value, otherwise store it and set
    /// `external_time = t + external_offset`; then publish `local_time` and `cur_time`.
    ///
    /// **This is the only thing that moves the clock forward.** Server synchronization can only change
    /// the *offset*, or in its second branch pull `elapsed_time` back; it never advances it.
    pub fn update_time(&mut self, clock: &dyn Clock) {
        let prev = self.elapsed_time;
        let t = match clock.fixed_step() {
            Some(step) => prev + step,
            None => self.compute_elapsed_time(clock),
        };
        self.elapsed_time = t;
        if t <= prev {
            self.elapsed_time = prev;
        } else {
            self.external_time = t + self.external_offset;
        }
        // `local_time` is the **raw** timer: frame update writes it from
        // `elapsed_time` and `cur_time` from `external_time`, so the two are equal only while
        // the server correction is zero. The distinction is dead weight in an offline slice and
        // load-bearing in a connected one: the network's cadences (including the 2 s poll,
        // the connect-response resend's 0.333333333 s, the 140 s no-data timeout) all run off
        // `local_time`, and `--headless` deliberately steps `cur_time` by a fixed quantum so a
        // capture is reproducible. Stepping the *network's* clock with it would make a login
        // attempt's timeout depend on the frame rate. So under `fixed_step` -- and only then --
        // `local_time` reads the wall clock while `elapsed_time` and `cur_time` are simulated.
        self.publish(clock);
    }

    /// Apply an authoritative server time.
    ///
    /// This is not an unconditional hard set. It first compares `S` with the existing external
    /// time and returns after publishing when `S <= external_time`; correction is forward-gated.
    ///
    /// Inside the gate it re-runs `update_time`'s watermark step and then corrects, using `1e-09`
    /// on both sides. If the server is more than `1e-09` ahead, the offset becomes
    /// `S - elapsed_time` and `external_time` becomes `S` (`cur_time` jumps, `local_time` is
    /// untouched). If instead the timer overshot `S` by more than `1e-09` between syncs,
    /// `elapsed_time` is pulled back by the overshoot and `external_time` becomes `S` (`local_time`
    /// goes **backwards**, `cur_time` is smooth).
    ///
    /// The second branch is reachable despite the gate because the gate tests the *old*
    /// `external_time` and the watermark step then advances it past `S`.
    ///
    /// Its only production caller is the `TimeSync` handler, which is why a missing synchronization
    /// leaves the map's date and day/night cycle on a process-local epoch.
    pub fn set_time(&mut self, clock: &dyn Clock, server_time: f64) {
        let s = server_time;
        if self.external_time < s {
            let prev = self.elapsed_time;
            let t = self.compute_elapsed_time(clock);
            self.elapsed_time = t;
            if t <= prev {
                self.elapsed_time = prev;
            } else {
                self.external_time = t + self.external_offset;
            }
            if self.external_time + EXTERNAL_TIME_EPSILON < s {
                self.external_offset = s - self.elapsed_time;
                self.external_time = s;
            } else if s + EXTERNAL_TIME_EPSILON < self.external_time {
                self.elapsed_time -= self.external_time - s;
                self.external_time = s;
            }
        }
        self.publish(clock);
    }

    /// `external_offset` -- server time minus local time. `0.0` means "never synchronised".
    #[must_use]
    pub fn external_offset(&self) -> f64 {
        self.external_offset
    }

    /// `elapsed_time` -- the monotonic local watermark `local_time` is published from.
    #[must_use]
    pub fn elapsed_time(&self) -> f64 {
        self.elapsed_time
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FixedStepClock, OffsetCache, OffsetCost, Pacer as _, SystemClock, Timer,
        EXTERNAL_TIME_EPSILON, HEADLESS_STEP, OFFSET_BUCKET_SECS,
    };
    use pyreal_client_contract::window_proc::{
        frame_sleep_ms, hidden_frame_sleep_ms, spaced_frame_sleep_ms,
    };
    use std::time::Duration;

    /// The host is asked for the local offset once a UTC quarter hour: every other instant of the
    /// quarter hour has its answer, so the hour a clock changes is still exact, and each call and
    /// each of the host's answers is counted with the time the host took.
    #[test]
    fn the_local_offset_is_asked_once_a_quarter_hour_and_its_cost_is_counted() {
        // A zone an hour east that goes to two hours at 1:00 UTC on day 0.
        let zone = |t: i64| if t < 3600 { 3600 } else { 7200 };
        let mut cache = OffsetCache::new();
        let mut cost = OffsetCost::default();
        let asked = std::cell::RefCell::new(Vec::new());
        // The clock reads 10.0 then 10.25 around each answer the host gives.
        let mut reads = [10.0, 10.25].into_iter().cycle();
        let mut clock = || reads.next().unwrap_or(0.0);
        let mut ask = |t: i64| {
            cache.answer(
                t,
                &mut cost,
                |t| {
                    asked.borrow_mut().push(t);
                    zone(t)
                },
                &mut clock,
            )
        };
        // The last quarter hour before the change, three times; then the first one after it.
        assert_eq!(ask(2700), 3600);
        assert_eq!(ask(3000), 3600);
        assert_eq!(ask(3599), 3600);
        assert_eq!(ask(3600), 7200);
        assert_eq!(ask(4499), 7200);
        assert_eq!(
            *asked.borrow(),
            [2700, 3600],
            "the host is asked once a quarter hour"
        );
        // An instant before 1970 has its own quarter hour.
        assert_eq!(ask(-1), 3600);
        assert_eq!(asked.borrow().last(), Some(&-1));
        assert_eq!(cost.calls, 6);
        assert_eq!(cost.asked, 3);
        assert!((cost.secs - 0.75).abs() < 1e-9, "{cost:?}");
    }

    /// The answers kept are the newest eight quarter hours asked about; an older one is asked
    /// again.
    #[test]
    fn the_oldest_kept_offset_makes_room_for_a_new_one() {
        let mut cache = OffsetCache::new();
        let mut cost = OffsetCost::default();
        let mut clock = || 0.0;
        for q in 0..9_i64 {
            cache.answer(q * OFFSET_BUCKET_SECS, &mut cost, |_| 0, &mut clock);
        }
        assert_eq!(cost.asked, 9);
        // Quarter hour 8 is kept; quarter hour 0 made room for it.
        cache.answer(8 * OFFSET_BUCKET_SECS, &mut cost, |_| 0, &mut clock);
        assert_eq!(cost.asked, 9);
        cache.answer(0, &mut cost, |_| 0, &mut clock);
        assert_eq!(cost.asked, 10);
    }

    // Oracle: the verified device/window frame-pacing behavior.
    #[test]
    fn the_frame_pace_is_the_documented_one_and_nothing_else() {
        let mut c = SystemClock::new();
        // Active: Sleep(0), a bare yield.
        assert_eq!(c.frame_sleep(true), 0);
        // Inactive with a fresh tick: at most 99 ms, and the wrap is the original's.
        assert_eq!(frame_sleep_ms(false, 0, 0), 99);
        assert_eq!(frame_sleep_ms(false, 50, 0), 49);
        assert_eq!(frame_sleep_ms(false, 99, 0), 0);
        assert_eq!(frame_sleep_ms(false, 200, 0), 0);
        // "The original subtracts two DWORDs, so the arithmetic wraps rather than saturating."
        assert_eq!(
            frame_sleep_ms(false, 9, u32::MAX),
            89,
            "9 - 0xFFFFFFFF wraps to 10"
        );
        assert_eq!(
            frame_sleep_ms(true, 0, 0),
            0,
            "the foreground has no frame limiter at all"
        );
    }

    /// A frame nobody can see rests out what is left of its seventeen milliseconds, and a slow one
    /// doesn't rest at all, across the millisecond counter's wrap as well.
    #[test]
    fn a_hidden_frame_rests_out_a_sixtieth_of_a_second_and_a_slow_one_not_at_all() {
        assert_eq!(hidden_frame_sleep_ms(1_000, 1_000), 17);
        assert_eq!(hidden_frame_sleep_ms(1_010, 1_000), 7);
        assert_eq!(hidden_frame_sleep_ms(1_040, 1_000), 0);
        assert_eq!(hidden_frame_sleep_ms(4, u32::MAX - 5), 7);
    }

    /// A frame keeps the full rate while the window is the active one. A hidden window rests 17 ms,
    /// a background one is slowed to 500 ms while Limit Background FPS is on and no teleport
    /// is arriving, and the slower of the two wins. Only a slowed frame waits on the window.
    #[test]
    fn a_frame_is_paced_for_a_focused_a_background_and_a_hidden_window() {
        use super::{pace_frame, paced_frame_ms, Pacer};
        use crate::platform::window::NullWindow;
        use pyreal_client_contract::options::{background, store};
        use pyreal_client_contract::view::PrefValue;

        assert_eq!(paced_frame_ms(true, false, None, None), 0);
        assert_eq!(paced_frame_ms(true, false, Some(500), None), 0);
        assert_eq!(paced_frame_ms(false, false, None, None), 0);
        assert_eq!(paced_frame_ms(false, false, Some(500), None), 500);
        assert_eq!(paced_frame_ms(true, true, Some(500), None), 17);
        assert_eq!(paced_frame_ms(false, true, None, None), 17);
        assert_eq!(paced_frame_ms(false, true, Some(500), None), 500);
        assert_eq!(paced_frame_ms(false, true, Some(10), None), 17);

        /// The frame pace over a clock that stands still. It answers without sleeping, a slowed
        /// frame as a negative of what it waits.
        struct StoppedClock;
        impl Pacer for StoppedClock {
            fn frame_sleep(&mut self, is_active_app: bool) -> u32 {
                frame_sleep_ms(is_active_app, 1_000, 1_000)
            }
            fn spaced_frame_sleep(&mut self, frame_ms: u32) -> u32 {
                spaced_frame_sleep_ms(frame_ms, 1_000, 1_000)
            }
            fn woken_frame_sleep(
                &mut self,
                frame_ms: u32,
                _wait: &mut dyn FnMut(Duration) -> bool,
            ) -> u32 {
                10_000 + spaced_frame_sleep_ms(frame_ms, 1_000, 1_000)
            }
        }

        let mut pacer = StoppedClock;
        let window = NullWindow::new(64, 64);
        store::init();
        // Off, as at first: full rate in the background, a hidden window rests.
        assert_eq!(
            pace_frame(&mut pacer, &window, false, false, false, None, 0),
            0
        );
        assert_eq!(
            pace_frame(&mut pacer, &window, true, false, false, None, 0),
            0
        );
        assert_eq!(
            pace_frame(&mut pacer, &window, false, true, false, None, 0),
            17
        );
        // On: a background frame waits on the window, a focused one doesn't, on the next frame.
        assert!(store::set_value(
            background::SLOW_DOWN_IN_BACKGROUND,
            PrefValue::Int(background::LEAST)
        ));
        assert_eq!(
            pace_frame(&mut pacer, &window, false, false, false, None, 0),
            10_500
        );
        assert_eq!(
            pace_frame(&mut pacer, &window, false, true, false, None, 0),
            10_500
        );
        assert_eq!(
            pace_frame(&mut pacer, &window, true, false, false, None, 0),
            0
        );
        assert_eq!(
            pace_frame(&mut pacer, &window, true, true, false, None, 0),
            17
        );
        assert_eq!(
            pace_frame(
                &mut SystemClock::new(),
                &window,
                true,
                false,
                false,
                None,
                0
            ),
            0
        );
        // 15 FPS: a window in view waits a fifteenth of a second, one that can't be seen as long as
        // before, and neither the focus nor an arrival waits.
        assert!(store::set_value(
            background::SLOW_DOWN_IN_BACKGROUND,
            PrefValue::Int(background::WATCHED)
        ));
        for (active, hidden, arriving, ms) in [
            (false, false, false, 10_067),
            (false, true, false, 10_500),
            (true, false, false, 0),
            (false, false, true, 0),
        ] {
            assert_eq!(
                pace_frame(&mut pacer, &window, active, hidden, arriving, None, 0),
                ms
            );
        }
        assert!(store::set_value(
            background::SLOW_DOWN_IN_BACKGROUND,
            PrefValue::Int(background::LEAST)
        ));
        // A teleport arriving is never slowed: full rate, or a hidden window's rest.
        assert_eq!(
            pace_frame(&mut pacer, &window, false, false, true, None, 0),
            0
        );
        assert_eq!(
            pace_frame(&mut pacer, &window, false, true, true, None, 0),
            17
        );
        // The screens before the world are spaced even in front; a slower pace still wins.
        let least = super::SCREENS_BEFORE_WORLD_FRAME_MS;
        assert_eq!(
            pace_frame(&mut pacer, &window, true, false, false, None, least),
            16
        );
        assert_eq!(
            pace_frame(&mut pacer, &window, true, true, false, None, least),
            17
        );
        assert_eq!(
            pace_frame(&mut pacer, &window, false, false, false, None, least),
            10_500
        );
        store::clear();
    }

    /// The time of a [`SystemClock`] that only the test moves, so a busy machine changes nothing.
    #[derive(Default)]
    struct ByHand(std::rc::Rc<std::cell::Cell<Duration>>);
    impl ByHand {
        fn clock(&self) -> SystemClock {
            SystemClock {
                by_hand: Some(std::rc::Rc::clone(&self.0)),
                ..SystemClock::new()
            }
        }
        fn pass(&self, time: Duration) {
            self.0.set(self.0.get() + time);
        }
        fn pass_ms(&self, ms: u64) {
            self.pass(Duration::from_millis(ms));
        }
    }

    /// A slowed frame waits on the window until its time after the last frame is up, asking again
    /// for what is left when a wait ends short, and ends early when the window says it took the
    /// focus.
    #[test]
    fn a_slowed_frame_waits_until_its_time_or_the_focus_comes_back() {
        let time = ByHand::default();
        let mut c = time.clock();
        let mut asked = Vec::new();
        let slept = c.woken_frame_sleep(500, &mut |left| {
            asked.push(left.as_millis());
            time.pass_ms(3);
            asked.len() == 3
        });
        assert_eq!(asked, [500, 497, 494], "woken on the third wait");
        assert_eq!(slept, 9, "a wake ends the frame");

        // The frame itself took 10 of its 60 ms, and the first wait ends 30 ms short.
        time.pass_ms(10);
        asked.clear();
        let slept = c.woken_frame_sleep(60, &mut |left| {
            asked.push(left.as_millis());
            time.pass_ms(if asked.len() == 1 { 20 } else { 30 });
            false
        });
        assert_eq!(asked, [50, 30]);
        assert_eq!(slept, 50, "waited out");

        // A frame that took longer than its time doesn't wait.
        time.pass_ms(61);
        let slept = c.woken_frame_sleep(60, &mut |_| panic!("no time left to wait"));
        assert_eq!(slept, 0);
    }

    /// A window whose waits end as scripted, so many ms in, and otherwise last as long as asked.
    #[derive(Default)]
    struct Scripted {
        time: ByHand,
        wakes: std::cell::RefCell<std::collections::VecDeque<(u64, crate::low_power::Woken)>>,
    }
    impl Scripted {
        fn wake_after(&self, ms: u64, woken: crate::low_power::Woken) {
            self.wakes.borrow_mut().push_back((ms, woken));
        }
    }
    impl crate::platform::window::WindowHost for Scripted {
        fn client_size(&self) -> (u32, u32) {
            (64, 64)
        }
        fn screen_metrics(
            &self,
            _frame: (i32, i32, i32),
        ) -> pyreal_client_contract::window::ScreenMetrics {
            crate::platform::window::headless_screen_metrics()
        }
        fn wait_for_wake(&self, timeout: Duration) -> Option<crate::low_power::Woken> {
            let Some((ms, woken)) = self.wakes.borrow_mut().pop_front() else {
                self.time.pass(timeout);
                return None;
            };
            self.time.pass_ms(ms);
            Some(woken)
        }
    }

    /// A frame slowed in the background while automation runs is spaced at the automation's rate
    /// when that is quicker, keeps the full rate with the option off, and a datagram ends its wait.
    #[test]
    fn running_automation_is_never_slowed_past_its_rate_and_a_datagram_wakes_it() {
        use super::{pace_frame, paced_frame_ms};
        use crate::low_power::{Woken, BUFF_TICK_MS, COMBAT_TICK_MS};
        use pyreal_client_contract::options::{background, store};
        use pyreal_client_contract::view::PrefValue;

        let fight = Some(COMBAT_TICK_MS);
        assert_eq!(paced_frame_ms(false, false, Some(500), fight), 100);
        assert_eq!(paced_frame_ms(false, true, Some(500), fight), 100);
        assert_eq!(
            paced_frame_ms(false, false, Some(500), Some(BUFF_TICK_MS)),
            500
        );
        assert_eq!(paced_frame_ms(false, false, None, fight), 0);
        assert_eq!(paced_frame_ms(false, false, Some(67), fight), 67);
        assert_eq!(paced_frame_ms(true, false, Some(500), fight), 0);
        assert_eq!(paced_frame_ms(false, true, Some(500), Some(10)), 17);

        let window = Scripted::default();
        let mut c = window.time.clock();
        store::init();
        assert!(store::set_value(
            background::SLOW_DOWN_IN_BACKGROUND,
            PrefValue::Int(background::LEAST)
        ));
        let _ = c.frame_sleep(true);
        let slept = pace_frame(&mut c, &window, false, false, false, fight, 0);
        assert_eq!(slept, 100, "a fight's frame");
        window.wake_after(4, Woken::Packet);
        let slept = pace_frame(&mut c, &window, false, false, false, Some(BUFF_TICK_MS), 0);
        assert_eq!(slept, 4, "a datagram ended the wait");
        store::clear();
    }

    /// A Low-Power frame waits its tick on the window, twice a second for a buff bot and ten
    /// times for combat, a hidden window's rest while a teleport arrives, and ends early on a
    /// datagram or the window, saying which.
    #[test]
    fn a_low_power_frame_waits_its_tick_and_says_what_woke_it() {
        use super::pace_low_power_frame;
        use crate::low_power::{Woken, BUFF_TICK_MS, COMBAT_TICK_MS};
        let window = Scripted::default();
        let mut c = window.time.clock();
        let _ = c.frame_sleep(true);
        for tick in [COMBAT_TICK_MS, BUFF_TICK_MS] {
            let (slept, woken) = pace_low_power_frame(&mut c, &window, tick, false);
            assert_eq!((slept, woken), (tick, Woken::Time));
        }
        // A teleport arriving ticks at a hidden window's rest.
        let (slept, _) = pace_low_power_frame(&mut c, &window, BUFF_TICK_MS, true);
        assert_eq!(slept, 17, "an arrival's tick");
        for wake in [Woken::Packet, Woken::Window] {
            window.wake_after(4, wake);
            let (slept, woken) = pace_low_power_frame(&mut c, &window, BUFF_TICK_MS, false);
            assert_eq!((slept, woken), (4, wake));
        }
    }

    /// A datagram on a real socket ends a Low-Power frame's wait through the packet watch, before
    /// its tick; with none the frame waits out its tick.
    #[test]
    fn a_datagram_on_the_socket_wakes_a_low_power_frame() {
        use super::pace_low_power_frame;
        use crate::low_power::Woken;
        use std::sync::{Arc, Condvar, Mutex};

        /// How long a broken watch is waited for before the test fails.
        const GIVE_UP: Duration = Duration::from_secs(30);

        /// A window whose wait a packet waker ends, as the desktop's event loop proxy does. The
        /// peer's datagram, if it has one, is sent 60 ms into the wait.
        struct Woke {
            time: ByHand,
            woke: Arc<(Mutex<bool>, Condvar)>,
            peer: std::cell::RefCell<Option<std::net::UdpSocket>>,
        }
        impl crate::platform::window::WindowHost for Woke {
            fn client_size(&self) -> (u32, u32) {
                (64, 64)
            }
            fn screen_metrics(
                &self,
                _frame: (i32, i32, i32),
            ) -> pyreal_client_contract::window::ScreenMetrics {
                crate::platform::window::headless_screen_metrics()
            }
            fn wait_for_wake(&self, timeout: Duration) -> Option<Woken> {
                let (lock, cv) = &*self.woke;
                let sent = self.peer.take().map(|peer| {
                    self.time.pass_ms(60);
                    peer.send(b"Alba tells you").unwrap();
                });
                let woke = lock.lock().unwrap();
                let real = sent.map_or(Duration::ZERO, |()| GIVE_UP);
                let (mut woke, _) = cv.wait_timeout_while(woke, real, |w| !*w).unwrap();
                if std::mem::take(&mut *woke) {
                    return Some(Woken::Packet);
                }
                self.time.pass(timeout);
                None
            }
            fn packet_waker(&self) -> Option<crate::platform::window::PacketWaker> {
                let pair = Arc::clone(&self.woke);
                Some(Box::new(move || {
                    *pair.0.lock().unwrap() = true;
                    pair.1.notify_all();
                }))
            }
        }

        let me = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        peer.connect(me.local_addr().unwrap()).unwrap();
        let window = Woke {
            time: ByHand::default(),
            woke: Arc::default(),
            peer: std::cell::RefCell::default(),
        };
        let watch = pyreal_client_net::watch::PacketWatch::start(
            me.try_clone().unwrap(),
            crate::platform::window::WindowHost::packet_waker(&window).unwrap(),
        )
        .unwrap();
        let mut c = window.time.clock();
        let _ = c.frame_sleep(true);
        let waited = pace_low_power_frame(&mut c, &window, 200, false);
        assert_eq!(waited, (200, Woken::Time));
        assert_eq!(watch.woken(), 0);

        window.peer.replace(Some(peer));
        let waited = pace_low_power_frame(&mut c, &window, 1_000, false);
        assert_eq!(waited, (60, Woken::Packet), "woken by the datagram");
        assert_eq!(watch.woken(), 1);
    }

    #[test]
    fn the_clock_is_sampled_once_and_both_globals_agree() {
        let clock = SystemClock::new();
        let mut c = Timer::init();
        c.update_time(&clock);
        let t = c.cur_time;
        assert_eq!(c.local_time, t);
        assert!(t >= 0.0);
    }

    /// `--headless` simulates `cur_time` and leaves `local_time` on the wall clock, because the
    /// network's cadences run off `local_time` and must not be a function of the frame rate.
    /// Oracle: the timer update writes `local_time` from the raw timer and derives `cur_time` from
    /// the server-adjusted value.
    #[test]
    fn a_fixed_step_moves_only_the_simulated_clock() {
        let wall = std::time::Instant::now();
        let clock = FixedStepClock::new(HEADLESS_STEP);
        let mut c = Timer::init();
        for i in 1..=5 {
            c.update_time(&clock);
            assert!((c.cur_time - HEADLESS_STEP * f64::from(i)).abs() < 1e-12);
        }
        // However long the frames took: the local clock has moved no further than the wall clock
        // (where the simulated one, a sixth of a second on, would have on any machine not
        // stalled for that long).
        let waited = wall.elapsed().as_secs_f64();
        assert!(
            c.local_time <= waited,
            "the local clock is the wall clock: {} s, after {waited} s",
            c.local_time
        );
    }

    /// The forward-only gate and the fact that the forward correction moves the
    /// *offset* and leaves `elapsed_time` alone.
    #[test]
    fn set_time_accepts_a_later_server_time_by_moving_only_the_offset() {
        let clock = FixedStepClock::new(HEADLESS_STEP);
        let mut c = Timer::init();
        c.update_time(&clock);
        let local = c.elapsed_time;

        c.set_time(&clock, 1_000.0);
        assert_eq!(c.cur_time, 1_000.0, "cur_time is the server's time exactly");
        assert_eq!(
            c.elapsed_time, local,
            "elapsed_time is untouched by a forward correction"
        );
        assert_eq!(
            c.external_offset,
            1_000.0 - local,
            "external_offset = S - elapsed_time"
        );

        // And the step still drives it afterwards: cur_time = elapsed + offset.
        c.update_time(&clock);
        assert!((c.cur_time - (1_000.0 + HEADLESS_STEP)).abs() < 1e-9);
    }

    /// `S <= external_time` -> fall through to the publishing stores only.
    #[test]
    fn set_time_rejects_an_earlier_or_equal_server_time_outright() {
        let clock = FixedStepClock::new(HEADLESS_STEP);
        let mut c = Timer::init();
        c.update_time(&clock);
        c.set_time(&clock, 1_000.0);
        let (offset, elapsed) = (c.external_offset, c.elapsed_time);

        for stale in [999.999_999, 500.0, 0.0, -1.0, 1_000.0] {
            c.set_time(&clock, stale);
            assert_eq!(
                c.cur_time, 1_000.0,
                "a sync at {stale} must not move cur_time"
            );
            assert_eq!(c.external_offset, offset, "nor external_offset");
            assert_eq!(c.elapsed_time, elapsed, "nor elapsed_time");
        }
    }

    /// **The second `1e-09` branch, which the gate does not make unreachable.**
    ///
    /// The gate tests the *old* `external_time`; the watermark step then advances it, and if
    /// that lands past `S`, the correction runs backward as
    /// `elapsed_time -= external_time - S`. This is the **only** path on which local time goes
    /// backward, and the whole reason the two globals are not
    /// interchangeable: `cur_time` lands smoothly on `S` while `local_time` is rewound.
    ///
    /// It needs the wall-clock time source, because under a fixed step `compute_elapsed_time` never
    /// returns more than `elapsed_time` and so can never overshoot. Set up as the timer instance
    /// is laid out -- `elapsed_time` behind the real reading, a large `external_offset` -- and
    /// then a sync that clears the old external time but not the advanced one.
    #[test]
    fn set_time_pulls_the_local_clock_back_when_the_timer_overshoots_the_server() {
        let clock = SystemClock::new();
        let mut c = Timer::init();
        c.elapsed_time = 0.0;
        c.external_offset = 1_000.0;
        c.external_time = 1_000.0; // elapsed + offset, as `update_time` would leave it

        // Let the real time source get ahead of `elapsed_time`.
        std::thread::sleep(Duration::from_millis(4));
        let t = c.compute_elapsed_time(&clock);
        assert!(t > 1e-6, "the wall clock moved: {t}");

        // Strictly between `prev + offset` (1000.0) and `t + offset`, so the gate admits it and the
        // advanced `external_time` then overshoots it.
        let s = 1_000.0 + t / 2.0;
        c.set_time(&clock, s);

        assert_eq!(c.external_time, s, "external_time = S");
        assert_eq!(c.cur_time, s, "published");
        assert_eq!(
            c.external_offset, 1_000.0,
            "a backward correction leaves the offset alone"
        );
        // `elapsed = t' - ((t' + 1000) - (1000 + t/2)) = t/2`, for any `t'` the resample returns --
        // the extra microseconds between the sample above and the one inside cancel exactly.
        assert!(
            (c.elapsed_time - t / 2.0).abs() < 1e-6,
            "elapsed_time was pulled back to t/2: {} vs {}",
            c.elapsed_time,
            t / 2.0
        );
        assert!(
            c.local_time < t,
            "local_time went backwards, which only this branch can do"
        );
    }

    /// Both `1e-09` dead bands: accepted by the gate, corrected by neither branch.
    #[test]
    fn a_sync_inside_the_dead_band_is_accepted_and_corrects_nothing() {
        let clock = FixedStepClock::new(0.0);
        let mut c = Timer::init();
        c.elapsed_time = 100.0;
        c.external_offset = 900.0;
        c.external_time = 1_000.0;

        c.set_time(&clock, 1_000.0 + EXTERNAL_TIME_EPSILON / 2.0);
        assert_eq!(
            c.external_offset, 900.0,
            "no forward correction inside the band"
        );
        assert_eq!(c.elapsed_time, 100.0, "no backward correction either");
        assert_eq!(
            c.external_time, 1_000.0,
            "external_time is not even set to S"
        );
        assert_eq!(c.cur_time, 1_000.0, "and the publishing stores still ran");
    }
}
