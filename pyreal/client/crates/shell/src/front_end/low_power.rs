//! Low-Power Mode and the keep-awake hold, following the automation engine each frame: what runs
//! sets the frame's rate and the hold, and with the Automation window's switch ticked something
//! that runs on its own turns Low-Power on while the window isn't the active one. The card's own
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
/// for it: Auto-Buff, Buff Others, the Shop and Keep Hunting While I Am Away.
#[must_use]
pub const fn runs_unwatched(f: BotFeature) -> bool {
    matches!(
        f,
        BotFeature::SelfBuff
            | BotFeature::BuffBot
            | BotFeature::Shop
            | BotFeature::CombatUnattended
    )
}

/// What runs, from the engine's status, and whether something that runs unwatched is among it;
/// Auto-Buff kept on for Auto-Combat is watched with it. Nothing runs once the engine has stopped.
#[must_use]
pub fn running(status: &Status) -> (Running, bool) {
    if !matches!(status.phase, Phase::Running | Phase::Paused { .. }) {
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
        .any(|f| f.on && f.kept_for.is_none() && runs_unwatched(f.feature));
    (running, unwatched)
}

/// The card's rows from the engine: Buff Others' own rows (what it is doing, the line, the last
/// tell, the components), the Shop's (the trade in progress, today's sales, the lowest stock), and
/// what each other feature that is on can't do.
#[must_use]
pub fn card_rows(status: &Status) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for f in status.features.iter().filter(|f| f.on) {
        match &f.report.page {
            Some(pyreal_automation::Page::BuffOthers(d)) => rows.extend(d.card.iter().cloned()),
            Some(pyreal_automation::Page::Shop(d)) => rows.extend(d.card.iter().cloned()),
            None if !f.report.notes.is_empty() => {
                rows.push(("Note".to_owned(), f.report.notes.join(" ")));
            }
            None => {}
        }
    }
    rows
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
                    kept_for: None,
                    resting: None,
                    by_meta: false,
                })
                .collect(),
            activities: Vec::new(),
            log_file_error: None,
            context: Default::default(),
            meta: None,
            meta_gate: GateKind::Allowed,
        }
    }

    /// Auto-Buff and a buff bot wait on spells and players, combat moves the character; Auto-Buff,
    /// Buff Others and Keep Hunting While I Am Away run unwatched, and a stopped engine runs
    /// nothing.
    #[test]
    fn the_engines_status_names_the_rate_and_whether_it_runs_unwatched() {
        let buff = running(&status(Phase::Running, &[BotFeature::SelfBuff]));
        assert_eq!(buff.0.tick_ms(), 500);
        assert!(buff.1);
        let bot = running(&status(Phase::Running, &[BotFeature::BuffBot]));
        assert_eq!(bot.0.tick_ms(), 500);
        assert!(bot.1);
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
        let shop = running(&status(
            Phase::Running,
            &[BotFeature::Shop, BotFeature::Vitals],
        ));
        assert_eq!(shop.0.tick_ms(), 500);
        assert!(shop.1, "the Shop runs unwatched, as Buff Others does");
    }

    /// Buff Others switched on in the engine turns Low-Power on while the window is in the
    /// background with the switch ticked, off when the window comes back, and not at all once
    /// Buff Others is off or the switch is not ticked.
    #[test]
    fn buff_others_turns_low_power_on_in_the_background_and_off_when_it_stops() {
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
            "Aldric",
            None,
        );
        n.engine
            .set_feature(&mut n.world, BotFeature::BuffBot, true)
            .expect("allowed");
        let mut lp = LowPower::default();
        let follow = |lp: &mut LowPower, n: &pyreal_plugin_host::automation::Native, switch| {
            let (r, unwatched) = running(&n.status());
            lp.set_automatic(switch && unwatched, r);
        };
        follow(&mut lp, &n, true);
        assert_eq!(lp.tick_ms(), 500, "a buff bot waits on players");
        assert_eq!(lp.follow(false, 1.0), Some(Change::Began));
        assert_eq!(
            lp.follow(true, 2.0),
            Some(Change::Ended),
            "the window came back"
        );
        assert_eq!(lp.follow(false, 3.0), Some(Change::Began));
        follow(&mut lp, &n, false);
        assert_eq!(
            lp.follow(false, 4.0),
            Some(Change::Ended),
            "the switch unticked"
        );
        follow(&mut lp, &n, true);
        assert_eq!(lp.follow(false, 5.0), Some(Change::Began));
        n.engine
            .set_feature(&mut n.world, BotFeature::BuffBot, false)
            .expect("off");
        follow(&mut lp, &n, true);
        assert_eq!(
            lp.follow(false, 6.0),
            Some(Change::Ended),
            "Buff Others off"
        );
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
    fn buff_others_gives_the_card_its_own_rows() {
        let mut s = status(Phase::Running, &[BotFeature::BuffBot]);
        s.features[0].report.notes = vec!["A note the card leaves out.".into()];
        s.features[0].report.page = Some(pyreal_automation::Page::BuffOthers(Box::new(
            pyreal_automation::Desk {
                card: vec![
                    ("Buff Others".into(), "Taking requests".into()),
                    ("In line".into(), "Kaelis, then Borin".into()),
                ],
                ..pyreal_automation::Desk::default()
            },
        )));
        assert_eq!(
            card_rows(&s),
            [
                ("Buff Others".to_owned(), "Taking requests".to_owned()),
                ("In line".to_owned(), "Kaelis, then Borin".to_owned())
            ]
        );
    }

    /// The Shop turns Low-Power on as Buff Others does, and its card says the trade in progress,
    /// that it waits for the owner's click, today's sales and the lowest stock.
    #[test]
    fn the_shop_turns_low_power_on_in_the_background_and_gives_the_card_its_rows() {
        let mut s = status(Phase::Running, &[BotFeature::Shop]);
        assert!(running(&s).1, "the Shop runs unwatched");
        s.features[0].report.page = Some(pyreal_automation::Page::Shop(Box::new(
            pyreal_automation::ShopDesk {
                card: vec![
                    (
                        "Trading now".into(),
                        "Kaelis, 2 Sturdy Iron Keys, waiting for your click".into(),
                    ),
                    ("Today".into(), "11 sales, 6,420 pyreals".into()),
                    ("Lowest stock".into(), "Peerless Healing Kit, 3 left".into()),
                ],
                ..pyreal_automation::ShopDesk::default()
            },
        )));
        let rows = card_rows(&s);
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[0].1,
            "Kaelis, 2 Sturdy Iron Keys, waiting for your click"
        );
        let off = status(Phase::Running, &[BotFeature::Loot]);
        assert!(!running(&off).1, "Auto-Loot alone does not");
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
