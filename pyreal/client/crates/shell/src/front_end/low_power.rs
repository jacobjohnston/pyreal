//! Low-Power Mode and the keep-awake hold, following the automation engine each frame: what runs
//! sets the frame's rate and the hold, and Low-Power Background Mode turns Low-Power on while the
//! window isn't the active one.

use pyreal_automation::{Phase, Status};
use pyreal_client_runtime::low_power::Running;
use pyreal_plugin_api::BotFeature;

use super::{plugins::host_mut, ClientShell, Cx};
use crate::platform::host::Host;

/// Whether a feature fights or moves the character, which ticks Low-Power ten times a second.
#[must_use]
pub const fn moves(f: BotFeature) -> bool {
    matches!(
        f,
        BotFeature::Combat
            | BotFeature::CombatRoute
            | BotFeature::CombatRoam
            | BotFeature::CombatUnattended
            | BotFeature::Follow
            | BotFeature::Loot
            | BotFeature::VendorTrip
    )
}

/// What runs, from the engine's status. Nothing runs once the engine has stopped, except a
/// log-out the stop set, which waits.
#[must_use]
pub fn running(status: &Status) -> Running {
    if !matches!(status.phase, Phase::Running | Phase::Paused { .. }) {
        return Running {
            moves: false,
            waits: status.log_out_at.is_some(),
        };
    }
    let on: Vec<BotFeature> = status
        .features
        .iter()
        .filter(|f| f.on)
        .map(|f| f.feature)
        .collect();
    Running {
        moves: on.iter().any(|f| moves(*f)),
        waits: on.iter().any(|f| !moves(*f)),
    }
}

impl<H: Host> ClientShell<H> {
    /// Each frame, after the engine ran: the hold, the frame's rate and Low-Power on by itself.
    pub(super) fn follow_low_power(&mut self, cx: &mut Cx<'_, H>) {
        // The switch is a character's, so it counts only with one in the world.
        let switch =
            cx.pregame().in_world
                && self.horizon.ui.as_ref().is_some_and(
                    pyreal_horizon::runtime::HorizonFrontEnd::automation_low_power_switch,
                );
        let status = host_mut(cx).and_then(|h| h.automation().map(|n| n.status()));
        let running = status.as_ref().map(running).unwrap_or_default();
        cx.follow_automation(running, switch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_automation::{ActivityState, FeatureStatus, GateKind};

    fn status(phase: Phase, on: &[BotFeature]) -> Status {
        Status {
            line: String::new(),
            paused: matches!(phase, Phase::Paused { .. }),
            held: None,
            controls_since: None,
            hold_left: None,
            log_out_at: None,
            phase,
            features: on
                .iter()
                .map(|&feature| FeatureStatus {
                    feature,
                    on: true,
                    gate: GateKind::Allowed,
                    sentence: None,
                    away: false,
                    state: ActivityState::Running,
                    report: pyreal_automation::Report::default(),
                    lease: None,
                    resting: None,
                    by_meta: false,
                })
                .collect(),
            activities: Vec::new(),
            log_file_error: None,
            context: Default::default(),
            meta: None,
            meta_gate: GateKind::Allowed,
            turn: None,
        }
    }

    /// Auto-Buff waits on spells, combat and looting move the character, a pause still runs and a
    /// stopped engine runs nothing.
    #[test]
    fn the_engines_status_names_the_rate_of_what_runs() {
        let buff = running(&status(Phase::Running, &[BotFeature::SelfBuff]));
        assert_eq!(buff.tick_ms(), 500);
        let hunt = running(&status(
            Phase::Running,
            &[BotFeature::Combat, BotFeature::CombatUnattended],
        ));
        assert_eq!(hunt.tick_ms(), 100);
        let fight = running(&status(Phase::Running, &[BotFeature::Combat]));
        assert_eq!(fight.tick_ms(), 100);
        let loot = running(&status(Phase::Running, &[BotFeature::Loot]));
        assert!(loot.any() && loot.moves);
        let paused = running(&status(
            Phase::Paused { until: None },
            &[BotFeature::SelfBuff],
        ));
        assert!(paused.any(), "a pause still runs");
        for phase in [Phase::Off, Phase::Stopped("Stopped by you.".into())] {
            assert!(!running(&status(phase, &[BotFeature::SelfBuff])).any());
        }
    }

    /// A watchdog stop that logs out later keeps the keep-awake hold and the Low-Power rate until
    /// the log-out goes.
    #[test]
    fn a_pending_log_out_keeps_the_computer_awake() {
        let mut stopped = status(Phase::Stopped("Stopped after a death.".into()), &[]);
        stopped.log_out_at = Some(std::time::Duration::from_secs(600));
        let r = running(&stopped);
        assert!(r.any());
        assert_eq!(r.tick_ms(), 500);
        stopped.log_out_at = None;
        assert!(!running(&stopped).any());
    }

    /// Low-Power Background Mode on: another window being active turns Low-Power on, whether or not
    /// anything runs, at the pace of what runs, so automation keeps its own rate. The window coming
    /// back leaves it on; leaving it and the row turned off end it; a pending log-out keeps its
    /// rate until it goes.
    #[test]
    fn rynthsuites_switch_follows_the_focus_and_paces_to_the_run() {
        use pyreal_client_runtime::low_power::{
            Change, LowPower, BUFF_TICK_MS, COMBAT_TICK_MS, IDLE_TICK_MS,
        };
        let clock: std::sync::Arc<dyn pyreal_automation::Clock> = std::sync::Arc::new(
            pyreal_automation::FakeClock::new(pyreal_automation::WallTime {
                unix_ms: 1_796_040_000_000,
                utc_offset_secs: 0,
            }),
        );
        let mut n = pyreal_plugin_host::automation::Native::with(
            clock,
            pyreal_automation::Log::in_memory(),
            "Ethangar",
            None,
        );
        let mut lp = LowPower::default();
        let mut now = 0.0;
        // One frame as the shell and the app follow it: the status, the switch, the focus.
        let mut frame = |lp: &mut LowPower, s: &Status, switch: bool, active: bool| {
            now += 1.0;
            lp.set_automatic(switch, running(s));
            lp.follow(active, now)
        };

        assert_eq!(
            frame(&mut lp, &n.status(), true, false),
            Some(Change::Began),
            "nothing runs"
        );
        assert_eq!(lp.tick_ms(), IDLE_TICK_MS);
        assert_eq!(frame(&mut lp, &n.status(), true, true), None, "in front");
        lp.leave();
        assert_eq!(frame(&mut lp, &n.status(), true, true), Some(Change::Ended));

        // Auto-Combat alone, in the background: Low-Power at the fight's own pace.
        n.engine
            .set_feature(&mut n.world, BotFeature::Combat, true)
            .expect("allowed");
        assert_eq!(frame(&mut lp, &n.status(), true, true), None, "in front");
        assert_eq!(
            frame(&mut lp, &n.status(), true, false),
            Some(Change::Began)
        );
        assert_eq!(lp.tick_ms(), COMBAT_TICK_MS);
        assert_eq!(lp.running_tick_ms(), Some(COMBAT_TICK_MS));

        // The window comes back and is left; it goes again; the row turned off and on.
        assert_eq!(frame(&mut lp, &n.status(), true, true), None);
        lp.leave();
        assert_eq!(frame(&mut lp, &n.status(), true, true), Some(Change::Ended));
        assert_eq!(
            frame(&mut lp, &n.status(), true, false),
            Some(Change::Began)
        );
        assert_eq!(
            frame(&mut lp, &n.status(), false, false),
            Some(Change::Ended),
            "the row turned off"
        );
        assert_eq!(
            frame(&mut lp, &n.status(), true, false),
            Some(Change::Began)
        );

        // Stop All leaves it on at the idle pace; Auto-Buff alone takes a buff bot's.
        n.engine.stop_all(&mut n.world);
        assert_eq!(frame(&mut lp, &n.status(), true, false), None);
        assert_eq!(lp.tick_ms(), IDLE_TICK_MS, "the run stopped");
        n.engine
            .set_feature(&mut n.world, BotFeature::SelfBuff, true)
            .expect("allowed");
        assert_eq!(frame(&mut lp, &n.status(), true, false), None);
        assert_eq!(lp.tick_ms(), BUFF_TICK_MS);

        // A watchdog stop with "log out after" set keeps the pace until the log-out goes.
        n.engine.stop_all(&mut n.world);
        let mut stopped = n.status();
        stopped.log_out_at = Some(std::time::Duration::from_secs(600));
        assert_eq!(frame(&mut lp, &stopped, true, false), None);
        assert_eq!(lp.tick_ms(), BUFF_TICK_MS, "still waiting");
        stopped.log_out_at = None;
        assert_eq!(frame(&mut lp, &stopped, true, false), None);
        assert_eq!(lp.tick_ms(), IDLE_TICK_MS, "the log-out went");
        assert_eq!(lp.running_tick_ms(), None);
    }
}
