//! A cast the server never finishes: the engine turns to its target, jumps and goes to peace while
//! nothing else starts, and a slow cast or one "too busy" answer changes nothing.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use super::{action, Rig, Shared, TestActivity};
use crate::activity::TOO_BUSY;
use crate::character::{Character, Stance};
use crate::{ActionKind, Answer, InputKind, LineKind, OpenCast, Place, Priority};

/// A character in the magic stance facing north, casting for ever at a drudge to the east.
fn caster() -> (Rig, Shared) {
    let mut r = Rig::new();
    let s = r.add(
        TestActivity::new("combat", Priority::Combat, Some(BotFeature::Combat)).stall(600),
        Some("a drudge"),
        Some(action(ActionKind::Cast, "casting Flame Bolt").with_timeout(Duration::from_secs(7))),
    );
    stance(&mut r, Stance::Magic);
    r.world.obs.heading = Some(0.0);
    r.on(BotFeature::Combat).unwrap();
    r.tick();
    assert_eq!(r.world.sent.len(), 1);
    (r, s)
}

fn stance(r: &mut Rig, stance: Stance) {
    r.world.obs.character = Some(std::sync::Arc::new(Character {
        stance,
        ..Character::default()
    }));
}

/// Tick for `secs` with the first cast open, sent as this begins at `from` seconds old.
fn open_for(r: &mut Rig, from: f64, secs: f64) {
    let mut t = from;
    while t < from + secs - 1e-9 {
        t += 0.1;
        r.world.obs.open_cast = Some(cast(t, None));
        r.after(0.1);
    }
}

fn cast(age: f64, answered: Option<u32>) -> OpenCast {
    OpenCast {
        serial: 1,
        spell: 27,
        scarabs: 1,
        target: Some(Place {
            x: 10.0,
            ..Place::default()
        }),
        age: Duration::from_secs_f64(age),
        answered,
    }
}

/// The breaker's own calls, in order.
fn calls(r: &Rig) -> Vec<&str> {
    r.world
        .calls
        .iter()
        .map(String::as_str)
        .filter(|c| c.starts_with("face") || ["jump", "peace"].contains(c))
        .collect()
}

#[test]
fn a_cast_the_server_never_finishes_is_turned_jumped_and_ended_by_peace() {
    let (mut r, _) = caster();
    open_for(&mut r, 0.0, 3.8);
    assert_eq!(calls(&r), [""; 0]);
    open_for(&mut r, 3.8, 0.4);
    assert_eq!(calls(&r), ["face 90"]);
    open_for(&mut r, 4.2, 2.6);
    assert_eq!(calls(&r), ["face 90", "jump"]);
    open_for(&mut r, 6.8, 4.0);
    assert_eq!(calls(&r), ["face 90", "jump", "peace"]);
    assert_eq!(r.world.sent.len(), 1, "nothing else goes meanwhile");
    let notes = r.lines(LineKind::Note);
    assert!(
        notes
            .iter()
            .any(|l| l.contains("Jumping to interrupt the cast")),
        "{notes:?}"
    );
}

#[test]
fn the_jumps_answer_lets_casting_go_on() {
    let (mut r, s) = caster();
    r.world.obs.heading = Some(90.0);
    open_for(&mut r, 0.0, 5.2);
    assert_eq!(calls(&r), ["jump"], "it faces the drudge already");
    r.world.obs.open_cast = Some(cast(5.3, Some(crate::activity::FIZZLED)));
    r.world.answer_last(Err("Your spell fizzled."));
    r.after(0.1);
    r.world.obs.open_cast = None;
    r.run(2.0, 0.1);
    assert_eq!(calls(&r), ["jump"]);
    assert_eq!(s.borrow().answers.len(), 1);
    assert!(r.world.sent.len() >= 2, "{:?}", r.world.whats());
}

#[test]
fn a_slow_cast_that_is_answered_changes_nothing() {
    let (mut r, s) = caster();
    open_for(&mut r, 0.0, 3.8);
    r.world.obs.open_cast = Some(cast(3.9, Some(0)));
    r.world.answer_last(Ok(()));
    r.after(0.1);
    r.world.obs.open_cast = None;
    r.run(1.0, 0.1);
    assert_eq!(calls(&r), [""; 0]);
    assert_eq!(s.borrow().answers, [Answer::Done]);
    assert_eq!(r.world.sent.len(), 2);
}

#[test]
fn set_to_zero_no_cast_is_broken() {
    let (mut r, _) = caster();
    r.auto.set_stuck_cast_break(Duration::ZERO);
    open_for(&mut r, 0.0, 19.0);
    assert_eq!(calls(&r), [""; 0]);
}

#[test]
fn the_player_at_the_controls_is_never_turned_or_jumped() {
    let (mut r, _) = caster();
    let mut t = 0.0;
    while t < 12.0 {
        r.auto.note_input(InputKind::Movement);
        open_for(&mut r, t, 0.5);
        t += 0.5;
    }
    assert_eq!(calls(&r), [""; 0]);
}

/// The last cast answered with the server's "too busy", and `secs` go by.
fn too_busy(r: &mut Rig, secs: f64) {
    r.world.answer_last(Err(&format!("{TOO_BUSY:#06x}")));
    r.run(secs, 0.1);
}

#[test]
fn one_too_busy_answer_changes_nothing() {
    let (mut r, _) = caster();
    too_busy(&mut r, 3.0);
    r.world.answer_last(Ok(()));
    r.run(1.0, 0.1);
    assert_eq!(calls(&r), [""; 0]);
}

#[test]
fn a_stance_that_answers_only_too_busy_is_left_once() {
    let (mut r, _) = caster();
    // Casts go out again after each refusal; the server refuses them all.
    for _ in 0..30 {
        too_busy(&mut r, 1.0);
    }
    assert_eq!(calls(&r), ["peace"]);
    assert!(r
        .lines(LineKind::Note)
        .iter()
        .any(|l| l.contains("repeatedly reported that your character was busy")));
}
