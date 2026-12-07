//! Only the player's input starts the player's hold: automation's own actions never do.

use pyreal_plugin_api::BotFeature;

use super::{action, Rig, TestActivity};
use crate::{ActionKind, Hold, InputKind, LineKind, Priority, Step};

#[test]
fn no_hold_without_input() {
    let mut r = Rig::new();
    let kinds = [
        ActionKind::Move,
        ActionKind::Use,
        ActionKind::Cast,
        ActionKind::Mode,
    ];
    let a = r.add(
        TestActivity::new("a", Priority::Combat, Some(BotFeature::Combat)),
        Some("a drudge is near"),
        None,
    );
    a.borrow_mut().steps = (0..400)
        .map(|i| {
            let kind = kinds[i % kinds.len()];
            Step::Act(action(kind, &format!("doing a {}", kind.name())))
        })
        .collect();
    r.on(BotFeature::Combat).unwrap();
    // A minute of steady time, every action answered a quarter second after it went.
    for _ in 0..240 {
        r.after(0.25);
        assert_ne!(r.auto.hold(), Some(Hold::PlayerHasControls));
        assert_eq!(r.auto.status().controls_since, None);
        let out: Vec<_> = r.world.outstanding.iter().copied().collect();
        for id in out {
            r.world.answer(id, Ok(()));
        }
    }
    for kind in kinds {
        assert!(
            r.world.sent.iter().any(|(_, s)| s.kind == kind),
            "{kind:?} was sent"
        );
    }
    let held: Vec<_> = r
        .auto
        .log()
        .lines()
        .map(|l| l.text.clone())
        .filter(|t| {
            t.contains("gave way to you")
                || t.contains("while you have the controls")
                || t.contains("took the controls")
        })
        .collect();
    assert!(held.is_empty(), "{held:?}");
}

#[test]
fn each_hold_names_what_started_it_once() {
    let mut r = Rig::new();
    r.add(
        TestActivity::new("a", Priority::Combat, Some(BotFeature::Combat)),
        Some("a drudge is near"),
        Some(action(ActionKind::Move, "walking")),
    );
    r.on(BotFeature::Combat).unwrap();
    r.tick();
    let held = InputKind::Movement.from_source("you are holding Strafe Left");
    // Held for 20 seconds, the hold goes on with one line.
    for _ in 0..20 {
        r.auto.note_input(held.clone());
        r.after(1.0);
    }
    // Over, the next hold has a line of its own.
    r.after(11.0);
    r.auto
        .note_input(InputKind::Movement.from_source("you turned your character with the mouse"));
    r.after(0.1);
    let said: Vec<_> = r
        .lines(LineKind::Note)
        .into_iter()
        .filter(|l| l.starts_with("You took the controls"))
        .collect();
    assert_eq!(
        said,
        [
            "You took the controls: you are holding Strafe Left.",
            "You took the controls: you turned your character with the mouse.",
        ]
    );
    // Input that leaves the controls with automation says nothing.
    r.after(11.0);
    for input in [InputKind::Camera, InputKind::Other, InputKind::Command] {
        r.auto.note_input(input);
        r.after(0.1);
    }
    assert_eq!(
        r.lines(LineKind::Note)
            .iter()
            .filter(|l| l.starts_with("You took the controls"))
            .count(),
        2
    );
}
