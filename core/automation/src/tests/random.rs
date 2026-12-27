//! Random runs: thousands of ticks of input, policy changes, switches and answers, with the
//! engine's rules checked after every tick.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::{gate, AutoDomain, BotFeature, BotRule, DomainRule, GateContext};

use super::{action, Rig, Shared, TestActivity};
use crate::{ActionKind, Clock, InputKind, Priority};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick(&mut self, n: usize) -> usize {
        usize::try_from(self.below(n as u64)).unwrap_or(0)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

const ACTIVITIES: [(&str, Priority, BotFeature, ActionKind); 4] = [
    (
        "heal",
        Priority::Vitals,
        BotFeature::Vitals,
        ActionKind::Use,
    ),
    (
        "buff",
        Priority::Buffs,
        BotFeature::SelfBuff,
        ActionKind::Cast,
    ),
    (
        "fight",
        Priority::Combat,
        BotFeature::Combat,
        ActionKind::Attack,
    ),
    (
        "walk",
        Priority::Travel,
        BotFeature::Follow,
        ActionKind::Move,
    ),
];

fn set_policy(r: &mut Rig, which: u64) {
    match which {
        0 => {
            r.world.policy = pyreal_plugin_api::WorldPolicy::unpublished();
            r.world.origin = pyreal_plugin_api::PolicyOrigin::unpublished();
        }
        1 => r
            .world
            .set_policy(&[(BotFeature::SelfBuff, BotRule::Deny)], &[]),
        2 => {
            r.world
                .set_policy(&[(BotFeature::Combat, BotRule::Attended)], &[]);
            r.world.policy.bots.attended_minutes = 1;
        }
        3 => r
            .world
            .set_policy(&[], &[(AutoDomain::Nav, DomainRule::Deny)]),
        4 => {
            r.world
                .set_policy(&[], &[(AutoDomain::Heal, DomainRule::InteractiveOnly)]);
            r.world.policy.bots.attended_minutes = 2;
        }
        _ => {
            r.world.set_policy(&[], &[]);
            r.world.policy.pk_automation = false;
        }
    }
}

#[test]
fn random_runs_keep_every_rule_of_the_controller() {
    for seed in 1..=24u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut r = Rig::new();
        let mut scripts: Vec<Shared> = Vec::new();
        let mut feature_of = BTreeMap::new();
        for (id, p, f, kind) in ACTIVITIES {
            scripts.push(r.add(
                TestActivity::new(id, p, Some(f)),
                Some("wants a turn"),
                Some(action(kind, id)),
            ));
            feature_of.insert(id.to_owned(), f);
        }
        let mut last_input = Duration::ZERO;
        let mut last_takeover: Option<Duration> = None;
        let mut paused: Option<Option<Duration>> = None;
        let mut sends: BTreeMap<ActionKind, Vec<Duration>> = BTreeMap::new();
        for step in 0..1500 {
            let now = r.clock.now();
            // The player and the world do something.
            if rng.chance(8) {
                let kind = [
                    InputKind::Movement,
                    InputKind::WorldClick,
                    InputKind::Command,
                    InputKind::Camera,
                    InputKind::Other,
                ][rng.pick(5)];
                r.auto.note_input(kind);
                last_input = now;
                if kind.takes_controls() {
                    last_takeover = Some(now);
                }
            }
            if rng.chance(4) {
                set_policy(&mut r, rng.below(6));
            }
            if rng.chance(2) {
                r.world.obs.player_killer = !r.world.obs.player_killer;
            }
            if rng.chance(6) {
                let f = ACTIVITIES[rng.pick(4)].2;
                let on = !r.auto.is_on(f);
                let _ = r.auto.set_feature(&mut r.world, f, on);
                last_input = now;
                if ACTIVITIES.iter().all(|a| !r.auto.is_on(a.2)) {
                    paused = None;
                }
            }
            match rng.below(100) {
                0 => {
                    r.auto.pause(&mut r.world);
                    if !r.auto.status().features.iter().all(|f| !f.on) {
                        paused = Some(None);
                    }
                }
                1 => {
                    r.auto
                        .pause_for(&mut r.world, Duration::from_secs(rng.below(20) + 1));
                    paused = match r.auto.phase() {
                        crate::Phase::Paused { until } => Some(until),
                        _ => None,
                    };
                }
                2 | 3 => {
                    r.auto.resume();
                    paused = None;
                }
                4 => {
                    r.auto.stop_all(&mut r.world);
                    paused = None;
                }
                5 => {
                    r.auto.panic(&mut r.world);
                    paused = None;
                }
                _ => {}
            }
            for s in &scripts {
                if rng.chance(10) {
                    let mut b = s.borrow_mut();
                    b.want = if b.want.is_some() {
                        None
                    } else {
                        Some("wants a turn".into())
                    };
                }
            }
            if !r.world.outstanding.is_empty() && rng.chance(40) {
                let id = *r.world.outstanding.iter().next().unwrap();
                r.world
                    .answer(id, if rng.chance(80) { Ok(()) } else { Err("no") });
            }

            // The tick, after a random time.
            let dt = Duration::from_millis(50 + rng.below(1500));
            r.clock.advance(dt);
            let now = r.clock.now();
            if let Some(Some(until)) = paused {
                if now >= until {
                    paused = None;
                }
            }
            let before = r.world.sent.len();
            r.tick();
            if ACTIVITIES.iter().all(|a| !r.auto.is_on(a.2)) {
                paused = None;
            }
            let new = &r.world.sent[before..];
            assert!(
                new.len() <= 1,
                "seed {seed} step {step}: one decision a tick"
            );
            let Some((_, a)) = new.first() else {
                continue;
            };
            let ctx = format!(
                "seed {seed} step {step} at {now:?}: {} {:?}",
                a.what, a.kind
            );
            assert!(paused.is_none(), "{ctx}: sent while paused");
            assert!(r.auto.in_flight(), "{ctx}: one action in flight");
            let f = feature_of[&a.what];
            assert!(r.auto.is_on(f), "{ctx}: its feature is on");
            let gctx = GateContext {
                player_killer: r.world.obs.player_killer,
                running_for: Duration::ZERO,
            };
            let g = gate(&r.world.policy, &r.world.origin, f, a.domain, &gctx);
            assert!(!g.is_refused(), "{ctx}: refused by the policy: {g:?}");
            if let pyreal_plugin_api::Gate::AtTheKeyboard { .. } = g {
                assert!(
                    now - last_input < r.world.policy.bots.attended_for(),
                    "{ctx}: sent while the player was away"
                );
            }
            // Auto-Combat's own attacks, heals and buffs go on while the player moves.
            let goes_on = (f == BotFeature::Combat && a.domain == Some(AutoDomain::Combat))
                || matches!(f, BotFeature::Vitals | BotFeature::SelfBuff);
            if a.kind.yields_to_player() && !goes_on {
                if let Some(t) = last_takeover {
                    assert!(
                        now - t >= crate::player_yield(),
                        "{ctx}: sent while the player had the controls"
                    );
                }
            }
            let times = sends.entry(a.kind).or_default();
            times.push(now);
            let (most, window) = match a.kind {
                ActionKind::Use | ActionKind::Attack => (2, 1000),
                ActionKind::Cast => (1, 400),
                ActionKind::Move => (4, 1000),
                _ => unreachable!(),
            };
            let recent = times
                .iter()
                .filter(|t| now - **t < Duration::from_millis(window))
                .count();
            assert!(recent <= most, "{ctx}: over its rate limit");
        }
        assert!(
            r.world.sent.len() > 50,
            "seed {seed}: the run did something"
        );
    }
}
