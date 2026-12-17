//! Low-Power Mode's place in the frame: what starts and stops with it, the automation it follows,
//! the keep-awake hold and the monitor's sample.

use super::*;
use crate::low_power::{Change, Running, Woken};

impl<S: Shell> App<S> {
    /// Follow what automation runs, once a frame, from the host: whether anything runs (the
    /// keep-awake hold and the asks after quiet monsters), the kind (the frame's rate) and whether
    /// Low-Power turns on by itself (RynthSuite's switch).
    pub fn follow_automation(&mut self, running: Running, switch: bool) {
        let now = self.clock.monotonic_secs();
        // `--low-power` stands for automation running in the power runs, so it takes the hold too.
        self.kept_awake
            .follow(running.any() || self.low_power.held_ms().is_some(), now);
        self.objects.ask_after_quiet_monsters_while(running.any());
        self.low_power.set_automatic(switch, running);
    }

    /// Low-Power while the window isn't the active one, whatever runs, or not: Play Several's
    /// switch for its clients.
    pub fn set_background_low_power(&mut self, on: bool) {
        self.low_power.set_in_background(on);
    }

    /// Low-Power now, until the player comes back to the window: the Clients list's Low-Power.
    pub fn low_power_now(&mut self) {
        self.low_power.set_by_hand(true);
    }

    /// Bring the window to the front, out of Low-Power on by hand: the Clients list's Show.
    pub fn bring_to_front(&mut self) {
        self.low_power.player_came_back();
        self.window.bring_to_front();
    }

    /// Settle whether Low-Power shows this frame, after the window's events, and start or stop
    /// what goes with it. Whether it shows.
    pub(super) fn low_power_use_time(&mut self) -> bool {
        let now = self.clock.monotonic_secs();
        match self.low_power.follow(self.pump.state.is_active_app, now) {
            Some(Change::Began) => {
                if let Some(audio) = self.audio.as_mut() {
                    audio.pause_output(true);
                }
                self.packet_watch = self
                    .window
                    .packet_waker()
                    .and_then(|wake| self.link.as_ref()?.watch_packets(wake));
                tracing::info!(
                    "Low-Power Mode began: frames every {} ms, a datagram {} wake them",
                    self.low_power.tick_ms(),
                    if self.packet_watch.is_some() {
                        "can"
                    } else {
                        "cannot"
                    }
                );
            }
            Some(Change::Ended) => {
                if let Some(audio) = self.audio.as_mut() {
                    audio.pause_output(false);
                }
                self.packet_watch = None;
                self.monitor.note_woke();
                tracing::info!("Low-Power Mode ended: {:?}", self.low_power.counters);
            }
            None => {}
        }
        if self.low_power.take_rest(now) {
            let before = self.present.graphics_memory();
            self.present.rest();
            self.monitor
                .note_rest(before, self.present.graphics_memory());
        }
        self.follow_slowed_packet_watch();
        self.low_power.showing()
    }

    /// Watch the socket while a background frame is slowed with automation running, so a datagram
    /// wakes it as it wakes a Low-Power frame.
    fn follow_slowed_packet_watch(&mut self) {
        let showing = self.low_power.showing();
        let slowed = !showing
            && !self.pump.state.is_active_app
            && self.low_power.running_tick_ms().is_some()
            && crate::platform::clock::slowed_in_background(false).is_some();
        if slowed && !self.slowed_watch {
            self.packet_watch = self
                .window
                .packet_waker()
                .and_then(|wake| self.link.as_ref()?.watch_packets(wake));
        } else if !slowed && !showing && self.slowed_watch {
            self.packet_watch = None;
        }
        self.slowed_watch = slowed;
    }

    /// After the frame read the socket: watch it again, so the next datagram wakes the frame.
    pub(super) fn rearm_packet_watch(&self) {
        if let Some(w) = &self.packet_watch {
            w.arm();
        }
    }

    /// A window event while Low-Power shows: the focus coming back is the player coming back. A
    /// key or a click wakes the frame's wait ([`Self::pace_low_power_frame`]).
    pub(super) fn low_power_window_event(&mut self, event: &HostEvent) {
        if self.low_power.showing() && matches!(event, HostEvent::Focused(true)) {
            self.low_power.player_came_back();
        }
    }

    /// Pace a Low-Power frame at its rate, quicker while a teleport is `arriving`, and count what
    /// woke it. A Travel trip or the run lock walks with nothing automated, at a mover's rate.
    pub(super) fn pace_low_power_frame(&mut self, arriving: bool) {
        let mut tick_ms = self.low_power.tick_ms();
        if self.travel.busy() || self.char_input.auto_run {
            tick_ms = tick_ms.min(crate::low_power::COMBAT_TICK_MS);
        }
        let (_, woken) = crate::platform::clock::pace_low_power_frame(
            self.pacer.as_mut(),
            self.window.as_ref(),
            tick_ms,
            arriving,
        );
        self.low_power.counters.woke(woken);
        if woken == Woken::Window {
            self.low_power.player_came_back();
        }
    }

    /// The monitor's part of the frame: the frame counted, and a sample once a second, its
    /// minute's line written to the log.
    pub(super) fn monitor_use_time(&mut self, drawn: bool) {
        let gpu_ms = drawn
            .then(|| self.present.frame_costs())
            .flatten()
            .map(|c| c.gpu.iter().map(|(_, ms)| ms).sum::<f32>());
        self.monitor.note_frame(drawn, gpu_ms);
        let now = self.clock.monotonic_secs();
        let showing = self.low_power.showing();
        let present = &self.present;
        if let Some(line) = self
            .monitor
            .tick(now, showing, &mut crate::monitor::read, &mut || {
                present.graphics_memory()
            })
        {
            let c = self.low_power.counters;
            tracing::info!(
                target: "pyreal::monitor",
                "{line}; low-power frames {}, cards {}, world draws {}, woken by a datagram {}, by the window {}, waited out {}",
                c.frames,
                c.card_draws,
                c.world_draws,
                c.woken_by_packet,
                c.woken_by_window,
                c.waited_out
            );
        }
    }
}
