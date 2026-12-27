//! Release Notes on the sign-in screen: the window lists each release, newest first, with
//! Download beside the newest only while it is newer than the player's; it says so while the
//! notes load and when they could not be read; and its buttons ask the client.

use std::sync::Arc;

use pyreal_horizon::draw::Rect;
use pyreal_horizon::front_door::{FrontDoorRequest, FrontDoorView, ReleaseNotesView, ReleaseRow};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::release_notes as window;

use crate::screens::sign_in::{kept, view as sign_in};
use crate::windows as panels;
use crate::Harness;
use panels::common::breaks_text_rules;

/// `count` releases, the newest 0.6.0, each with three notes, one of them long.
pub(crate) fn releases(count: usize) -> Arc<[ReleaseRow]> {
    (0..count)
        .map(|i| ReleaseRow {
            version: if i == 0 {
                "0.6.0".into()
            } else {
                format!("0.5.{}", count - i)
            },
            date: format!("2026-11-{:02}", count - i),
            notes: vec![
                "Thunderstorms have lightning bolts in the sky".into(),
                "RynthSuite can now stop and recall when you are carrying too much, running low on \
                 healing kits or ammunition, or have too much vitae"
                    .into(),
                "Fixed bugs and improved performance".into(),
            ],
        })
        .collect()
}

pub(crate) fn door(notes: ReleaseNotesView) -> FrontDoorView {
    FrontDoorView {
        release_notes: notes,
        ..sign_in(vec![kept("admin", true)])
    }
}

/// The window open over `notes` on a `screen`.
pub(crate) fn opened(notes: ReleaseNotesView, screen: (f32, f32)) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.screen = screen;
    h.ui.front_door = Some(door(notes));
    h.ui.worlds.release_notes.show();
    h.move_to(4.0, 4.0);
    for _ in 0..3 {
        h.frame(&GameState::default());
    }
    h
}

fn control(h: &Harness, name: &str) -> Option<Rect> {
    let drawn = &h.ui.worlds.release_notes.drawn;
    drawn
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn click(h: &mut Harness, name: &str) -> Vec<FrontDoorRequest> {
    let at = control(h, name).unwrap_or_else(|| panic!("no {name}"));
    let state = GameState::default();
    h.move_to(at.x + at.w / 2.0, at.y + at.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    std::mem::take(&mut h.ui.front_door_requests)
}

fn texts(h: &Harness) -> &[String] {
    &h.ui.worlds.release_notes.drawn.texts
}

#[test]
fn a_newer_release_has_download_beside_it_and_the_player_s_own_and_older_ones_do_not() {
    let notes = |newer: Option<&str>| ReleaseNotesView {
        releases: releases(3),
        newer: newer.map(str::to_owned),
        failed: false,
    };
    let mut h = opened(notes(Some("0.6.0")), (1920.0, 1080.0));
    let versions: Vec<&String> = texts(&h)
        .iter()
        .filter(|t| t.starts_with("Pyreal "))
        .collect();
    assert_eq!(versions, ["Pyreal 0.6.0", "Pyreal 0.5.2", "Pyreal 0.5.1"]);
    let buttons = |h: &Harness| {
        let drawn = &h.ui.worlds.release_notes.drawn;
        drawn
            .controls
            .iter()
            .filter(|(n, _)| n == window::DOWNLOAD)
            .count()
    };
    assert_eq!(buttons(&h), 1);
    assert_eq!(
        click(&mut h, window::DOWNLOAD),
        [FrontDoorRequest::OpenUpdate]
    );
    assert_eq!(
        buttons(&opened(notes(None), (1920.0, 1080.0))),
        0,
        "the newest is the player's own"
    );
}

#[test]
fn the_window_says_when_the_notes_load_or_failed_and_its_buttons_work() {
    let size = (1280.0, 800.0);
    let mut h = opened(ReleaseNotesView::default(), size);
    assert!(texts(&h).iter().any(|t| t == window::LOADING));
    h.ui.front_door = Some(door(ReleaseNotesView {
        failed: true,
        ..ReleaseNotesView::default()
    }));
    h.frame(&GameState::default());
    assert!(texts(&h).iter().any(|t| t == window::FAILED));
    assert_eq!(
        click(&mut h, window::WEBSITE),
        [FrontDoorRequest::OpenWebsite]
    );
    assert!(click(&mut h, "Done").is_empty());
    assert!(!h.ui.worlds.release_notes.open);
    h.ui.worlds.release_notes.show();
    h.input.keys.push(vk::ESCAPE);
    h.frame(&GameState::default());
    assert!(!h.ui.worlds.release_notes.open, "Escape closes it");
    for text in [
        window::TITLE,
        window::DOWNLOAD,
        window::WEBSITE,
        window::LOADING,
        window::FAILED,
    ] {
        assert_eq!(breaks_text_rules(text), None, "{text}");
    }
}

#[test]
fn the_wheel_brings_the_oldest_release_into_sight_and_the_window_opens_at_its_top_again() {
    for screen in [(640.0, 480.0), (800.0, 600.0), (3840.0, 2160.0)] {
        let notes = ReleaseNotesView {
            releases: releases(30),
            newer: Some("0.6.0".into()),
            failed: false,
        };
        let mut h = opened(notes.clone(), screen);
        let shows = |h: &Harness, version: &str| texts(h).iter().any(|t| t == version);
        let oldest = format!("Pyreal {}", notes.releases[29].version);
        assert!(!shows(&h, &oldest), "{screen:?}");
        h.move_to(screen.0 / 2.0, screen.1 / 2.0);
        for _ in 0..200 {
            h.input.wheel = -1.0;
            h.frame(&GameState::default());
        }
        assert!(
            shows(&h, &oldest) && !shows(&h, "Pyreal 0.6.0"),
            "{screen:?}"
        );
        h.ui.worlds.release_notes.show();
        h.frame(&GameState::default());
        assert!(shows(&h, "Pyreal 0.6.0"), "{screen:?}");
    }
}
