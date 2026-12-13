//! What a Dereth Network world is told: the features running and whether the player is at the
//! keyboard, and the outbox that sends it on change and at most once every 10 seconds.

use std::time::Duration;

use pyreal_plugin_api::{BotFeature, BotRule};

use super::{Rig, TestActivity};
use crate::{Clock, InputKind, Phase, Priority, ServerStatus, Status, StatusOutbox};

const GAP: Duration = StatusOutbox::GAP;

fn status(running: &[BotFeature], at_keyboard: bool) -> ServerStatus {
    ServerStatus {
        running: running.to_vec(),
        at_keyboard,
    }
}

fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}

/// A rig with one activity for every feature.
fn rig() -> Rig {
    let mut r = Rig::new();
    for f in BotFeature::ALL {
        r.add(
            TestActivity::new(f.key(), Priority::Idle, Some(f)),
            None,
            None,
        );
    }
    r
}

/// The server status read off the window's own snapshot.
fn from_window(st: &Status, at_keyboard: bool) -> ServerStatus {
    let running = if st.phase == Phase::Running {
        st.features
            .iter()
            .filter(|f| f.on && !f.away)
            .map(|f| f.feature)
            .collect()
    } else {
        Vec::new()
    };
    status(&running, at_keyboard)
}

// ---- the mapping ---------------------------------------------------------------------------------

#[test]
fn each_feature_turned_on_is_running_by_its_policy_key_and_off_is_not() {
    for f in BotFeature::ALL {
        let mut r = rig();
        r.auto.note_input(InputKind::Other);
        assert_eq!(r.auto.server_status(), status(&[], true), "{f:?} before");
        r.on(f).unwrap_or_else(|e| panic!("{f:?}: {e}"));
        r.tick();
        // Keep Hunting While I Am Away and hunting an area run Auto-Combat with them, and
        // Auto-Combat and a route bring Auto-Heal.
        let combat = f == BotFeature::Combat || f.goes_with() == Some(BotFeature::Combat);
        let with: Vec<BotFeature> = BotFeature::ALL
            .into_iter()
            .filter(|w| {
                *w == f
                    || f.brings().contains(w)
                    || (combat
                        && (*w == BotFeature::Combat || BotFeature::Combat.brings().contains(w)))
            })
            .collect();
        let s = r.auto.server_status();
        assert_eq!(s.running, with, "{f:?}");
        assert_eq!(
            s.keys(),
            with.iter().map(|w| w.key()).collect::<Vec<_>>(),
            "{f:?}"
        );
        for w in with.iter().rev() {
            let _ = r.auto.set_feature(&mut r.world, *w, false);
        }
        r.tick();
        assert!(r.auto.server_status().running.is_empty(), "{f:?} off");
    }
}

#[test]
fn several_features_are_named_in_the_policy_document_s_order() {
    let mut r = rig();
    for f in [BotFeature::Combat, BotFeature::Loot, BotFeature::SelfBuff] {
        r.on(f).unwrap();
    }
    r.tick();
    assert_eq!(
        r.auto.server_status().keys(),
        ["self_buff", "vitals", "loot", "combat"]
    );
}

#[test]
fn a_paused_or_stopped_run_has_nothing_running() {
    let mut r = rig();
    r.on(BotFeature::SelfBuff).unwrap();
    r.on(BotFeature::Loot).unwrap();
    r.tick();
    // Auto-Heal came with them.
    assert_eq!(r.auto.server_status().running.len(), 3);
    r.auto.pause(&mut r.world);
    assert!(r.auto.server_status().running.is_empty(), "paused");
    r.auto.resume();
    r.tick();
    assert_eq!(r.auto.server_status().running.len(), 3, "resumed");
    r.auto.stop_all(&mut r.world);
    r.tick();
    assert!(r.auto.server_status().running.is_empty(), "stopped");
}

#[test]
fn stop_all_with_every_switch_off_still_ends_a_pause() {
    let mut r = rig();
    r.auto.pause(&mut r.world);
    r.auto.stop_all(&mut r.world);
    r.on(BotFeature::Loot).unwrap();
    r.tick();
    // Auto-Looting, and Auto-Heal with it.
    assert_eq!(r.auto.server_status().running.len(), 2, "not still paused");
}

#[test]
fn at_the_keyboard_is_input_within_the_policy_s_attended_minutes() {
    let mut r = rig();
    r.world
        .set_policy(&[(BotFeature::Combat, BotRule::Attended)], &[]);
    r.tick();
    assert!(!r.auto.server_status().at_keyboard, "no input yet");
    r.auto.note_input(InputKind::Camera);
    assert!(r.auto.server_status().at_keyboard);
    let attended = r.world.policy.bots.attended_for();
    r.after(attended.as_secs_f64() - 1.0);
    assert!(r.auto.server_status().at_keyboard, "a second inside");
    r.after(1.0);
    assert!(!r.auto.server_status().at_keyboard, "the time is up");
    r.auto.note_input(InputKind::Movement);
    assert!(r.auto.server_status().at_keyboard, "back");
}

#[test]
fn an_attended_feature_waiting_for_the_player_is_not_running_and_any_input_runs_it_again() {
    let mut r = rig();
    r.world
        .set_policy(&[(BotFeature::Combat, BotRule::Attended)], &[]);
    r.on(BotFeature::Combat).unwrap();
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    let all = [BotFeature::SelfBuff, BotFeature::Vitals, BotFeature::Combat];
    assert_eq!(r.auto.server_status(), status(&all, true));
    let attended = r.world.policy.bots.attended_for();
    r.after(attended.as_secs_f64() + 1.0);
    assert_eq!(
        r.auto.server_status(),
        status(&[BotFeature::SelfBuff, BotFeature::Vitals], false),
        "Auto-Combat waits for the player; Auto-Buff and Auto-Heal go on"
    );
    r.auto.note_input(InputKind::Other);
    r.tick();
    assert_eq!(r.auto.server_status(), status(&all, true));
}

#[test]
fn the_server_status_agrees_with_the_window_s_snapshot_through_a_random_run() {
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut r = rig();
    r.world.set_policy(
        &[
            (BotFeature::Combat, BotRule::Attended),
            (BotFeature::Follow, BotRule::Attended),
        ],
        &[],
    );
    let attended = r.world.policy.bots.attended_for();
    for _ in 0..3000 {
        let f = BotFeature::ALL[usize::try_from(next()).unwrap_or(0) % BotFeature::ALL.len()];
        match next() % 10 {
            0 | 1 => {
                let _ = r.on(f);
            }
            2 => {
                let _ = r.auto.set_feature(&mut r.world, f, false);
            }
            3 => r.auto.pause(&mut r.world),
            4 => r.auto.resume(),
            5 => r.auto.note_input(InputKind::Other),
            6 => r.auto.stop_all(&mut r.world),
            _ => {}
        }
        let step = if next() % 50 == 0 {
            attended.as_secs_f64()
        } else {
            0.5
        };
        r.after(step);
        let s = r.auto.server_status();
        assert_eq!(s, from_window(&r.auto.status(), s.at_keyboard));
    }
}

// ---- the outbox ----------------------------------------------------------------------------------

#[test]
fn nothing_is_sent_until_a_feature_runs_and_the_keyboard_alone_sends_nothing_then() {
    let mut o = StatusOutbox::new();
    assert_eq!(o.offer(secs(0.0), &status(&[], false)), None);
    assert_eq!(o.offer(secs(30.0), &status(&[], true)), None);
    assert_eq!(o.offer(secs(60.0), &status(&[], false)), None);
    assert_eq!(o.last_sent(), None);
}

#[test]
fn a_change_is_sent_at_once_and_the_same_state_never_twice() {
    let mut o = StatusOutbox::new();
    let buffing = status(&[BotFeature::SelfBuff], true);
    assert_eq!(o.offer(secs(5.0), &buffing), Some(buffing.clone()));
    for t in 1..100 {
        assert_eq!(o.offer(secs(5.0 + f64::from(t)), &buffing), None);
    }
    let away = status(&[BotFeature::SelfBuff], false);
    assert_eq!(o.offer(secs(200.0), &away), Some(away.clone()));
    let off = status(&[], false);
    assert_eq!(
        o.offer(secs(300.0), &off),
        Some(off.clone()),
        "everything stopped"
    );
    assert_eq!(
        o.offer(secs(400.0), &status(&[], true)),
        None,
        "idle keyboard"
    );
}

#[test]
fn a_change_inside_ten_seconds_waits_and_the_last_state_arrives() {
    let mut o = StatusOutbox::new();
    let a = status(&[BotFeature::SelfBuff], true);
    let b = status(&[BotFeature::SelfBuff, BotFeature::Loot], true);
    let c = status(&[BotFeature::Loot], true);
    assert_eq!(o.offer(secs(0.0), &a), Some(a));
    assert_eq!(o.offer(secs(1.0), &b), None);
    assert_eq!(o.offer(secs(2.0), &c), None);
    assert_eq!(o.offer(secs(9.999), &c), None);
    assert_eq!(o.offer(secs(10.0), &c), Some(c.clone()), "the last, not b");
}

#[test]
fn a_state_that_goes_back_to_the_one_last_sent_inside_the_gap_is_not_sent() {
    let mut o = StatusOutbox::new();
    let a = status(&[BotFeature::Combat], true);
    let b = status(&[BotFeature::Combat], false);
    assert_eq!(o.offer(secs(0.0), &a), Some(a.clone()));
    assert_eq!(o.offer(secs(3.0), &b), None);
    assert_eq!(o.offer(secs(12.0), &a), None, "the world already has it");
}

#[test]
fn rapid_changes_send_at_most_once_in_ten_seconds_and_the_last_state_always_arrives() {
    for seed in 1..=24u64 {
        let mut x = seed.wrapping_mul(0x2545_F491_4F6C_DD1D);
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut o = StatusOutbox::new();
        let mut now = Duration::ZERO;
        let mut sends: Vec<(Duration, ServerStatus)> = Vec::new();
        let mut current = ServerStatus::default();
        for _ in 0..2000 {
            now += Duration::from_millis(1 + next() % 200);
            if next() % 3 == 0 {
                let running = BotFeature::ALL
                    .into_iter()
                    .filter(|_| next() % 4 == 0)
                    .collect::<Vec<_>>();
                current = status(&running, next() % 2 == 0);
            }
            if let Some(s) = o.offer(now, &current) {
                sends.push((now, s));
            }
        }
        // Settle: offered every frame with no more changes.
        let last_change = now;
        for _ in 0..(11 * 60) {
            now += Duration::from_millis(1000 / 60);
            if let Some(s) = o.offer(now, &current) {
                sends.push((now, s));
            }
        }
        assert!(sends.len() > 10, "seed {seed}: {} sends", sends.len());
        for w in sends.windows(2) {
            assert!(w[1].0 - w[0].0 >= GAP, "seed {seed}: two inside 10 s");
            assert_ne!(w[0].1, w[1].1, "seed {seed}: the same state twice");
        }
        let (at, last) = sends.last().cloned().expect("sends");
        let quiet = |s: &ServerStatus| s.running.is_empty();
        assert!(
            last == current || (quiet(&last) && quiet(&current)),
            "seed {seed}: the last state never arrived"
        );
        assert!(at <= last_change + GAP, "seed {seed}: it arrived late");
    }
}

#[test]
fn the_engine_and_the_outbox_on_a_fake_clock_tell_each_change_and_hold_back_the_rest() {
    let mut r = rig();
    let mut o = StatusOutbox::new();
    let mut sent: Vec<(Duration, ServerStatus)> = Vec::new();
    let mut frame = |r: &mut Rig, o: &mut StatusOutbox, secs: f64| {
        r.after(secs);
        let now = r.clock.now();
        if let Some(s) = o.offer(now, &r.auto.server_status()) {
            sent.push((now, s));
        }
    };
    r.auto.note_input(InputKind::Other);
    frame(&mut r, &mut o, 0.1);
    r.on(BotFeature::SelfBuff).unwrap();
    frame(&mut r, &mut o, 0.1);
    // Five switches inside two seconds: only what is on at the end is told, 10 s after the first.
    for (f, on) in [
        (BotFeature::Loot, true),
        (BotFeature::Vitals, true),
        (BotFeature::Loot, false),
        (BotFeature::Vitals, false),
        (BotFeature::Combat, true),
    ] {
        r.auto.set_feature(&mut r.world, f, on).unwrap();
        frame(&mut r, &mut o, 0.4);
    }
    for _ in 0..200 {
        frame(&mut r, &mut o, 0.1);
    }
    let told: Vec<Vec<String>> = sent.iter().map(|(_, s)| s.keys()).collect();
    assert_eq!(
        told,
        [
            vec!["self_buff", "vitals"],
            vec!["self_buff", "vitals", "combat"]
        ]
    );
    assert!(sent[1].0 - sent[0].0 >= GAP);
    assert!(sent[1].0 - sent[0].0 < GAP + Duration::from_millis(150));
    assert!(sent.iter().all(|(_, s)| s.at_keyboard));
}
