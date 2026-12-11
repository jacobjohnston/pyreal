//! Low-Power Mode and the keep-awake hold, following the automation engine each frame: what runs
//! sets the frame's rate and the hold, and with the Low-Power switch ticked something that runs
//! on its own turns Low-Power on while the window isn't the active one. The card's own
//! rows come from the engine's status.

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

/// Whether a feature keeps running with nobody at the window, so the switch may turn Low-Power on
/// for it: Auto-Buff and Keep Hunting While I Am Away.
#[must_use]
pub const fn runs_unwatched(f: BotFeature) -> bool {
    matches!(f, BotFeature::SelfBuff | BotFeature::CombatUnattended)
}

/// What runs, from the engine's status, and whether something that runs unwatched is among it;
/// Auto-Buff kept on for Auto-Combat is watched with it. Nothing runs once the engine has stopped,
/// except a log-out the stop set, which waits unwatched.
#[must_use]
pub fn running(status: &Status) -> (Running, bool) {
    if !matches!(status.phase, Phase::Running | Phase::Paused { .. }) {
        if status.log_out_at.is_some() {
            let waits = Running {
                moves: false,
                waits: true,
            };
            return (waits, true);
        }
        return (Running::default(), false);
    }
    let on: Vec<BotFeature> = status
        .features
        .iter()
        .filter(|f| f.on)
        .map(|f| f.feature)
        .collect();
    let running = Running {
        moves: on.iter().any(|f| moves(*f)),
        waits: on.iter().any(|f| !moves(*f)),
    };
    let unwatched = status
        .features
        .iter()
        .any(|f| f.on && runs_unwatched(f.feature));
    (running, unwatched)
}

/// The card's rows from the engine: what each feature that is on can't do.
#[must_use]
pub fn card_rows(status: &Status) -> Vec<(String, String)> {
    status
        .features
        .iter()
        .filter(|f| f.on && !f.report.notes.is_empty())
        .map(|f| ("Note".to_owned(), f.report.notes.join(" ")))
        .collect()
}

impl<H: Host> ClientShell<H> {
    /// Each frame, after the engine ran: the hold, the frame's rate, Low-Power on by itself, and
    /// the card's rows.
    pub(super) fn follow_low_power(&mut self, cx: &mut Cx<'_, H>) {
        let switch = self
            .horizon
            .ui
            .as_ref()
            .is_some_and(pyreal_horizon::runtime::HorizonFrontEnd::automation_low_power_switch);
        let status = host_mut(cx).and_then(|h| h.automation().map(|n| n.status()));
        let (running, unwatched) = status.as_ref().map(running).unwrap_or_default();
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.set_low_power_rows(status.as_ref().map(card_rows).unwrap_or_default());
        }
        cx.follow_automation(running, unwatched, switch);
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

    /// Auto-Buff waits on spells, combat moves the character; Auto-Buff and Keep Hunting While I
    /// Am Away run unwatched, and a stopped engine runs nothing.
    #[test]
    fn the_engines_status_names_the_rate_and_whether_it_runs_unwatched() {
        let buff = running(&status(Phase::Running, &[BotFeature::SelfBuff]));
        assert_eq!(buff.0.tick_ms(), 500);
        assert!(buff.1);
        let hunt = running(&status(
            Phase::Running,
            &[BotFeature::Combat, BotFeature::CombatUnattended],
        ));
        assert_eq!(hunt.0.tick_ms(), 100);
        assert!(hunt.1);
        let fight = running(&status(Phase::Running, &[BotFeature::Combat]));
        assert_eq!(fight.0.tick_ms(), 100);
        assert!(!fight.1, "attended combat does not go Low-Power by itself");
        let paused = running(&status(
            Phase::Paused { until: None },
            &[BotFeature::SelfBuff],
        ));
        assert!(paused.0.any() && paused.1, "a pause still runs");
        for phase in [Phase::Off, Phase::Stopped("Stopped by you.".into())] {
            let stopped = running(&status(phase, &[BotFeature::SelfBuff]));
            assert!(!stopped.0.any() && !stopped.1);
        }
        let loot = running(&status(Phase::Running, &[BotFeature::Loot]));
        assert!(!loot.1, "Auto-Loot alone does not run unwatched");
    }

    /// A watchdog stop that logs out later keeps the keep-awake hold and the Low-Power rate until
    /// the log-out goes.
    #[test]
    fn a_pending_log_out_keeps_the_computer_awake() {
        let mut stopped = status(Phase::Stopped("Stopped after a death.".into()), &[]);
        stopped.log_out_at = Some(std::time::Duration::from_secs(600));
        let (r, unwatched) = running(&stopped);
        assert!(r.any() && unwatched);
        assert_eq!(r.tick_ms(), 500);
        stopped.log_out_at = None;
        assert!(!running(&stopped).0.any());
    }

    /// Keep Hunting While I Am Away, turned on in the client's engine, turns Low-Power on in the
    /// background with the switch ticked, at combat's rate; Auto-Combat alone does not, and the
    /// run's stop ends it.
    #[test]
    fn keep_hunting_turns_low_power_on_in_the_background_and_its_stop_turns_it_off() {
        use pyreal_client_runtime::low_power::{Change, LowPower};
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
        let follow = |lp: &mut LowPower, n: &pyreal_plugin_host::automation::Native, switch| {
            let (r, unwatched) = running(&n.status());
            lp.set_automatic(switch && unwatched, r);
        };
        n.engine
            .set_feature(&mut n.world, BotFeature::Combat, true)
            .expect("allowed");
        follow(&mut lp, &n, true);
        assert_eq!(lp.follow(false, 1.0), None, "Auto-Combat alone is watched");
        n.engine
            .set_feature(&mut n.world, BotFeature::CombatUnattended, true)
            .expect("allowed");
        follow(&mut lp, &n, true);
        assert_eq!(lp.tick_ms(), 100, "it fights, so ten times a second");
        assert_eq!(lp.follow(false, 2.0), Some(Change::Began));
        assert_eq!(
            lp.follow(true, 3.0),
            Some(Change::Ended),
            "the window came back"
        );
        assert_eq!(lp.follow(false, 4.0), Some(Change::Began));
        n.engine.stop_all(&mut n.world);
        follow(&mut lp, &n, true);
        assert_eq!(
            lp.follow(false, 5.0),
            Some(Change::Ended),
            "the run stopped"
        );
        n.engine
            .set_feature(&mut n.world, BotFeature::CombatUnattended, true)
            .expect("allowed");
        follow(&mut lp, &n, false);
        assert_eq!(lp.follow(false, 6.0), None, "the switch not ticked");
    }

    #[test]
    fn the_cards_rows_are_what_a_running_feature_cannot_do() {
        let mut s = status(Phase::Running, &[BotFeature::SelfBuff, BotFeature::Vitals]);
        s.features[0].report.notes = vec!["This round is short of Hyssop.".into()];
        assert_eq!(
            card_rows(&s),
            [(
                "Note".to_owned(),
                "This round is short of Hyssop.".to_owned()
            )]
        );
    }
}
