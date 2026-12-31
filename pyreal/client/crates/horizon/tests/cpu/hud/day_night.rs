//! RynthSuite's Day/Night timer on the HUD: `/ra daynight` shows and hides it, it is dragged and
//! sized where it stands, a right-click hides it, and its place and its look last a restart.

use pyreal_client_contract::view::DayClock;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::day_night::{ELEMENT, TITLE};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;

use crate::Harness;

fn night() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        day_clock: Some(DayClock {
            day: false,
            hour: "Gloaming".into(),
            next_hour: "Dawnsong".into(),
            left: 1_390,
        }),
        ..GameState::default()
    }
}

fn started(dir: Option<&std::path::Path>, state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = dir.map(Into::into);
    h.frame(state);
    h.frame(state);
    h
}

/// Where the timer stands, while it shows.
fn timer(h: &Harness) -> Option<Rect> {
    let mut outlines = h.ui.hud.layout.outlines.iter();
    outlines.find(|(n, _)| n == ELEMENT).map(|(_, r)| *r)
}

fn say(h: &mut Harness, state: &GameState, line: &str) -> Vec<String> {
    assert!(h.ui.hud.log.window_word(line), "{line}");
    let out: Outcome = h.frame(state);
    h.frame(state);
    let said = out.requests.iter().filter_map(|r| match r {
        UiRequest::DisplayChatText { text, .. } => Some(text.clone()),
        _ => None,
    });
    said.collect()
}

/// Press on the timer's middle and carry it by `(dx, dy)`.
fn drag(h: &mut Harness, state: &GameState, dx: f32, dy: f32) {
    let r = timer(h).expect("the timer");
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.move_to(x, y);
    h.frame(state);
    h.press();
    h.frame(state);
    h.move_to(x + dx, y + dy);
    h.frame(state);
    h.frame(state);
    h.release();
    h.frame(state);
}

fn near(a: Rect, x: f32, y: f32) {
    assert!(
        (a.x - x).abs() < 1.0 && (a.y - y).abs() < 1.0,
        "{a:?} at {x}, {y}"
    );
}

#[test]
fn the_word_shows_and_hides_it_and_says_the_time() {
    let state = night();
    let mut h = started(None, &state);
    assert_eq!(timer(&h), None, "off at first");
    const NOW: &str = "Night now (Gloaming). Day comes at Dawnsong, in 23 min 10 s of real time.";
    for (line, says, shown) in [
        ("/ra daynight", "shown", true),
        ("/ra daynight show", "shown", true),
        ("/ra daynight toggle", "hidden", false),
        ("/ra daynight on", "shown", true),
        ("/ra daynight hide", "hidden", false),
    ] {
        let said = say(&mut h, &state, line);
        assert_eq!(said, [format!("Day/Night timer {says}. {NOW}")], "{line}");
        assert_eq!(timer(&h).is_some(), shown, "{line}");
    }
    assert!(!h.ui.windows.is_open(WindowId::Map));
    assert_eq!(
        say(&mut h, &state, "/ra daynight soon"),
        ["/ra daynight takes show, hide, box or clear."]
    );
    // Before the world has given its time, the word shows the timer and says no time.
    let early = GameState {
        day_clock: None,
        ..night()
    };
    assert_eq!(
        say(&mut h, &early, "/ra daynight"),
        ["Day/Night timer shown."]
    );
    assert!(timer(&h).is_some());
}

#[test]
fn it_is_carried_kept_on_the_screen_and_its_place_and_look_last_a_restart() {
    let dir = std::env::temp_dir().join(format!("pyreal-day-night-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let state = night();
    let mut h = started(Some(&dir), &state);
    say(&mut h, &state, "/ra daynight show");
    say(&mut h, &state, "/ra daynight box");
    let was = timer(&h).unwrap();
    drag(&mut h, &state, -300.0, 200.0);
    near(timer(&h).unwrap(), was.x - 300.0, was.y + 200.0);
    // Let go, it stays there with the pointer gone.
    h.move_to(5.0, 900.0);
    h.frame(&state);
    let put = timer(&h).unwrap();
    near(put, was.x - 300.0, was.y + 200.0);

    let again = started(Some(&dir), &state);
    near(timer(&again).expect("still shown"), put.x, put.y);
    assert!(again.ui.windows.rynthai.state.prefs.day_night_box);

    // Carried past the edge it stops there, and comes back with the pointer.
    drag(&mut h, &state, -5_000.0, 0.0);
    let left = timer(&h).unwrap();
    near(left, 0.0, put.y);
    drag(&mut h, &state, 100.0, 0.0);
    near(timer(&h).unwrap(), 100.0, put.y);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ctrl_and_the_wheel_size_it_and_a_right_click_hides_it() {
    let state = night();
    let mut h = started(None, &state);
    say(&mut h, &state, "/ra daynight show");
    let was = timer(&h).unwrap();
    h.move_to(was.x + 20.0, was.y + 10.0);
    h.frame(&state);
    // The wheel alone is the camera's.
    h.input.wheel = 1.0;
    h.frame(&state);
    h.frame(&state);
    assert!((timer(&h).unwrap().w - was.w).abs() < 0.5);
    h.input.ctrl = true;
    h.input.wheel = 1.0;
    h.frame(&state);
    h.input.ctrl = false;
    h.frame(&state);
    let now = timer(&h).unwrap();
    assert!((now.w - was.w * 1.1).abs() < 1.0, "{was:?} to {now:?}");
    let (title, lines) = h.ui.hud.shown_tip().expect("a tooltip");
    assert_eq!(title, TITLE);
    assert!(lines[0].starts_with("Night now (Gloaming)."), "{lines:?}");

    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(&state);
    assert_eq!(timer(&h), None);
}

#[test]
fn it_goes_with_rynthsuite_and_the_layout_window_carries_it() {
    let state = night();
    let mut h = started(None, &state);
    say(&mut h, &state, "/ra daynight show");
    // While HUD Layout is open the timer is one of its boxes: a drag there waits for Save.
    h.ui.windows.open(WindowId::Layout, 0.0);
    h.frame(&state);
    let was = timer(&h).unwrap();
    drag(&mut h, &state, 0.0, 300.0);
    near(timer(&h).unwrap(), was.x, was.y + 300.0);
    assert!(h.ui.hud.layout.unsaved());
    h.ui.windows.close(WindowId::Layout);
    h.frame(&state);
    h.frame(&state);
    near(timer(&h).unwrap(), was.x, was.y);

    h.ui.options.rynthsuite = false;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(timer(&h), None);
}
