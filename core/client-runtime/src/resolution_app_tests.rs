//! The real display-request consumer and host resize callback, without a graphics device: the
//! Resolution list's pick, a drag over it, and full screen.
use super::*;
use pyreal_client_contract::{options::store, PrefValue, UiRequest};
use std::cell::Cell;
use std::rc::Rc;

struct Window {
    granted: Rc<Cell<(u32, u32)>>,
    requests: Rc<Cell<u32>>,
    /// Whether the player sizes it; the client's own window on macOS and Windows, and no other.
    player_sizes: bool,
    /// Whether the window system has made it full screen by itself.
    full_screen_of_its_own: Rc<Cell<bool>>,
}
impl crate::platform::window::WindowHost for Window {
    fn has_window(&self) -> bool {
        true
    }
    fn screen_metrics(
        &self,
        _frame: (i32, i32, i32),
    ) -> pyreal_client_contract::window_proc::ScreenMetrics {
        crate::platform::window::headless_screen_metrics()
    }
    fn client_size(&self) -> (u32, u32) {
        self.granted.get()
    }
    fn request_inner_size(&self, _w: u32, _h: u32) -> (u32, u32) {
        self.requests.set(self.requests.get() + 1);
        self.granted.get()
    }
    fn player_sizes_window(&self) -> bool {
        self.player_sizes
    }
    fn full_screen_of_its_own(&self) -> bool {
        self.full_screen_of_its_own.get()
    }
}
fn app() -> App<NullShell> {
    store::init();
    let cfg = Config {
        headless: true,
        connect: false,
        sound: false,
        ui: false,
        width: 800,
        height: 600,
        dat_dir: pyreal_dat::testing::dat_dir(),
        ..Config::default()
    };
    let mut a = App::<NullShell>::bring_up_with_store(
        cfg,
        Some(std::sync::Arc::new(
            pyreal_dat::testing::open_store().expect("retail data"),
        )),
        |_| Ok(Platform::headless(800, 600)),
        |_, _, _, _| Ok(Box::new(crate::present::NullPresentation::new(800, 600))),
    )
    .unwrap();
    a.use_forced_resolution = false;
    a.applied_resolution = (800, 600);
    a.cfg.width = 800;
    a.cfg.height = 600;
    store::set_value("Display.Resolution", PrefValue::Int((800 << 16) | 600));
    a
}
/// The Resolution row's pick of `size`, as the options page makes it: kept, then asked for.
fn pick(a: &mut App<NullShell>, size: (u32, u32)) {
    let packed = PrefValue::Int(store::mode_desc(size.0, size.1));
    store::set_value(store::DISPLAY_RESOLUTION, packed.clone());
    assert!(a
        .apply_display_preference_requests(
            &NullShell,
            vec![UiRequest::SetPreference(store::DISPLAY_RESOLUTION, packed)],
        )
        .is_empty());
    a.apply_changed_display_presentation(&mut NullShell);
}
fn pref() -> Option<PrefValue> {
    store::inq_value("Display.Resolution")
}

fn resized(a: &mut App<NullShell>, width: u32, height: u32) {
    a.handle_window_event(&mut NullShell, &HostEvent::Resized { width, height }, 0);
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail data: --features retail-dats"
)]
fn a_window_the_player_does_not_size_keeps_no_size_for_the_next_start() {
    let mut a = app();
    a.window = Box::new(Window {
        granted: Rc::new(Cell::new((800, 600))),
        requests: Rc::default(),
        player_sizes: false,
        full_screen_of_its_own: Rc::default(),
    });
    resized(&mut a, 1000, 700);
    assert_eq!(a.windowed_size, None);
    let mut ini = pyreal_client_contract::persist::preferences::UserPreferences::default();
    a.save_window_size(&mut ini, false);
    assert_eq!(ini.get(crate::config::DISPLAY_WINDOW_SIZE), None);
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail data: --features retail-dats"
)]
fn a_full_screen_the_window_system_made_is_not_the_size_it_reopens_at() {
    let mut a = app();
    let of_its_own = Rc::new(Cell::new(false));
    a.window = Box::new(Window {
        granted: Rc::new(Cell::new((1000, 700))),
        requests: Rc::default(),
        player_sizes: true,
        full_screen_of_its_own: of_its_own.clone(),
    });
    resized(&mut a, 1000, 700);
    assert_eq!(a.windowed_size, Some((1000, 700)));
    // The green button: the picture follows the window, and the size to reopen at stays.
    of_its_own.set(true);
    resized(&mut a, 1512, 982);
    assert_eq!(a.present.size(), (1512, 982));
    assert_eq!(a.windowed_size, Some((1000, 700)));
    // Back out, and dragged again.
    of_its_own.set(false);
    resized(&mut a, 1000, 700);
    resized(&mut a, 1100, 750);
    assert_eq!(a.windowed_size, Some((1100, 750)));
    let mut ini = pyreal_client_contract::persist::preferences::UserPreferences::default();
    a.save_window_size(&mut ini, false);
    assert_eq!(
        ini.get(crate::config::DISPLAY_WINDOW_SIZE),
        Some("1100x750")
    );
}

/// A window that goes by points and a picture that goes by pixels: the size it reopens at is the
/// window's own, not the picture's.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_window_drawn_at_its_own_pixels_reopens_at_its_points() {
    struct TwicePoints(Window);
    impl crate::platform::window::WindowHost for TwicePoints {
        fn client_size(&self) -> (u32, u32) {
            self.0.client_size()
        }
        fn screen_metrics(
            &self,
            frame: (i32, i32, i32),
        ) -> pyreal_client_contract::window::ScreenMetrics {
            self.0.screen_metrics(frame)
        }
        fn player_sizes_window(&self) -> bool {
            self.0.player_sizes_window()
        }
        fn full_screen_of_its_own(&self) -> bool {
            self.0.full_screen_of_its_own()
        }
        fn window_size_of(&self, (width, height): (u32, u32)) -> (u32, u32) {
            (width / 2, height / 2)
        }
    }
    let mut a = app();
    a.window = Box::new(TwicePoints(Window {
        granted: Rc::new(Cell::new((1000, 700))),
        requests: Rc::default(),
        player_sizes: true,
        full_screen_of_its_own: Rc::default(),
    }));
    resized(&mut a, 2200, 1500);
    assert_eq!(
        a.present.size(),
        (2200, 1500),
        "the picture follows the pixels"
    );
    assert_eq!(
        a.windowed_size,
        Some((1100, 750)),
        "the window keeps its points"
    );
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail data: --features retail-dats"
)]
fn a_dragged_size_survives_full_screen_and_the_saved_resolution_can_still_be_chosen() {
    let mut a = app();
    let granted = Rc::new(Cell::new((1000, 700)));
    let requests = Rc::new(Cell::new(0));
    a.window = Box::new(Window {
        granted: granted.clone(),
        requests: requests.clone(),
        player_sizes: true,
        full_screen_of_its_own: Rc::default(),
    });
    resized(&mut a, 1000, 700);
    a.apply_changed_display_presentation(&mut NullShell);
    assert_eq!(a.present.size(), (1000, 700));
    assert_eq!(requests.get(), 0, "the drag is not undone");

    // The saved resolution is still 800x600: choosing it asks the window for it.
    pick(&mut a, (800, 600));
    assert_eq!(requests.get(), 1, "the size the window left is asked for");

    resized(&mut a, 1000, 700);
    a.pump.state.full_screen = true;
    granted.set((1920, 1080));
    a.apply_changed_display_presentation(&mut NullShell);
    assert_eq!(a.present.size(), (1920, 1080));
    a.pump.state.full_screen = false;
    granted.set((1000, 700));
    a.apply_changed_display_presentation(&mut NullShell);
    assert_eq!((a.cfg.width, a.cfg.height), (1000, 700));
    assert_eq!(a.present.size(), (1000, 700));
    assert_eq!(
        pref(),
        Some(PrefValue::Int((800 << 16) | 600)),
        "a drag is not the saved resolution"
    );
}

/// A size from the Resolution list resizes the window at once, with no question, and is kept; a
/// drag after it overrides it, and the window reopens at the dragged size.
///
/// Behaviour: presentation.window.the-resolution-list-sets-the-size-and-a-drag-overrides-it
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail data: --features retail-dats"
)]
fn a_size_picked_from_the_list_is_applied_and_kept_and_a_drag_overrides_it() {
    let mut a = app();
    let granted = Rc::new(Cell::new((1000, 700)));
    let requests = Rc::new(Cell::new(0));
    a.window = Box::new(Window {
        granted: granted.clone(),
        requests: requests.clone(),
        player_sizes: true,
        full_screen_of_its_own: Rc::default(),
    });
    resized(&mut a, 1000, 700);
    granted.set((1280, 720));
    pick(&mut a, (1280, 720));
    assert_eq!(requests.get(), 1);
    assert_eq!(a.present.size(), (1280, 720));
    assert_eq!(pref(), Some(PrefValue::Int(store::mode_desc(1280, 720))));
    let sizes = crate::ui_context::UiContext::new(&mut a).window_sizes();
    assert_eq!(sizes.size, (1280, 720));
    assert!(!sizes.full_screen);
    assert_eq!(
        pyreal_client_contract::resolution::choices(&sizes).2,
        pyreal_client_contract::resolution::offered(sizes.usable)
            .iter()
            .position(|s| *s == (1280, 720))
            .unwrap(),
        "the row shows the size picked"
    );

    // The edges dragged: the row shows the dragged size, and the next start opens at it.
    granted.set((1300, 811));
    resized(&mut a, 1300, 811);
    let sizes = crate::ui_context::UiContext::new(&mut a).window_sizes();
    assert_eq!(sizes.size, (1300, 811));
    let (names, _, at) = pyreal_client_contract::resolution::choices(&sizes);
    assert_eq!(names[at], "Custom (1300 \u{d7} 811)");
    let mut ini = pyreal_client_contract::persist::preferences::UserPreferences::default();
    a.save_window_size(&mut ini, false);
    assert_eq!(
        ini.get(crate::config::DISPLAY_WINDOW_SIZE),
        Some("1300x811")
    );
    assert_eq!(pref(), Some(PrefValue::Int(store::mode_desc(1280, 720))));
}

/// Full screen is the screen's own size, which the Resolution row shows and cannot change; leaving
/// it goes back to the size picked.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail data: --features retail-dats"
)]
fn full_screen_shows_the_screens_size_and_leaving_it_goes_back_to_the_size_picked() {
    let mut a = app();
    let granted = Rc::new(Cell::new((800, 600)));
    a.window = Box::new(Window {
        granted: granted.clone(),
        requests: Rc::default(),
        player_sizes: true,
        full_screen_of_its_own: Rc::default(),
    });
    granted.set((1600, 900));
    pick(&mut a, (1600, 900));
    a.pump.state.full_screen = true;
    granted.set((1920, 1080));
    a.apply_changed_display_presentation(&mut NullShell);
    let sizes = crate::ui_context::UiContext::new(&mut a).window_sizes();
    assert!(sizes.full_screen);
    assert_eq!(
        pyreal_client_contract::resolution::choices(&sizes),
        (vec!["1920 \u{d7} 1080".to_owned()], vec![(1920, 1080)], 0)
    );
    a.pump.state.full_screen = false;
    granted.set((1600, 900));
    a.apply_changed_display_presentation(&mut NullShell);
    assert_eq!((a.cfg.width, a.cfg.height), (1600, 900));
    assert_eq!(a.present.size(), (1600, 900));
}

/// A size picked for a window that goes by points, and is drawn at twice as many pixels: the
/// window is asked for the points picked, never the pixels, and the row reads it in points.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_size_picked_in_points_is_asked_for_in_points() {
    struct TwicePoints {
        drawn: Rc<Cell<(u32, u32)>>,
        asked: Rc<Cell<Vec<(u32, u32)>>>,
    }
    impl crate::platform::window::WindowHost for TwicePoints {
        fn has_window(&self) -> bool {
            true
        }
        fn screen_metrics(
            &self,
            frame: (i32, i32, i32),
        ) -> pyreal_client_contract::window_proc::ScreenMetrics {
            let _ = frame;
            crate::platform::window::headless_screen_metrics()
        }
        fn client_size(&self) -> (u32, u32) {
            self.drawn.get()
        }
        fn request_inner_size(&self, w: u32, h: u32) -> (u32, u32) {
            let mut asked = self.asked.take();
            asked.push((w, h));
            self.asked.set(asked);
            self.drawn.set((w * 2, h * 2));
            self.drawn.get()
        }
        fn player_sizes_window(&self) -> bool {
            true
        }
        fn window_size_of(&self, (width, height): (u32, u32)) -> (u32, u32) {
            (width / 2, height / 2)
        }
        fn usable_window_size(&self) -> Option<(u32, u32)> {
            Some((1470, 840))
        }
    }
    let mut a = app();
    let asked = Rc::new(Cell::new(Vec::new()));
    a.window = Box::new(TwicePoints {
        drawn: Rc::new(Cell::new((1600, 1200))),
        asked: asked.clone(),
    });
    resized(&mut a, 1600, 1200);
    pick(&mut a, (1280, 720));
    assert_eq!(
        a.present.size(),
        (2560, 1440),
        "the picture follows the pixels"
    );
    assert_eq!(pref(), Some(PrefValue::Int(store::mode_desc(1280, 720))));
    assert_eq!(
        asked.take(),
        vec![(1280, 720)],
        "the window is asked for the points picked, and only for them"
    );
    let sizes = crate::ui_context::UiContext::new(&mut a).window_sizes();
    assert_eq!(sizes.size, (1280, 720));
    assert_eq!(sizes.usable, Some((1470, 840)));
}

/// A saved resolution larger than the screen the window opens on, as a client that took pixels
/// for points could save: a window the player sizes opens no larger than the screen holds.
///
/// Behaviour: presentation.window.a-saved-size-is-cut-to-the-monitor-it-opens-on
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_saved_resolution_larger_than_the_screen_opens_no_larger_than_it() {
    struct OnAScreen;
    impl crate::platform::window::WindowHost for OnAScreen {
        fn has_window(&self) -> bool {
            true
        }
        fn screen_metrics(
            &self,
            _frame: (i32, i32, i32),
        ) -> pyreal_client_contract::window_proc::ScreenMetrics {
            crate::platform::window::headless_screen_metrics()
        }
        fn client_size(&self) -> (u32, u32) {
            (800, 600)
        }
        fn player_sizes_window(&self) -> bool {
            true
        }
        fn largest_client_size(&self) -> Option<(u32, u32)> {
            Some((3360, 1380))
        }
    }
    store::init();
    let mut cfg = Config {
        headless: true,
        connect: false,
        sound: false,
        ui: false,
        width: 6720,
        height: 1292,
        dat_dir: pyreal_dat::testing::dat_dir(),
        ..Config::default()
    };
    cfg.display.resolution = (6720 << 16) | 1292;
    let a = App::<NullShell>::bring_up_with_store(
        cfg,
        Some(std::sync::Arc::new(
            pyreal_dat::testing::open_store().expect("retail data"),
        )),
        |_| {
            let mut p = Platform::headless(800, 600);
            p.window = Box::new(OnAScreen);
            Ok(p)
        },
        |_, _, _, _| Ok(Box::new(crate::present::NullPresentation::new(800, 600))),
    )
    .unwrap();
    assert_eq!(a.unforced_resolution, (3360, 1292));
}

/// A window that stands at a place on the desktop, for its place to be kept.
struct Placed {
    size: (u32, u32),
    at: (i32, i32),
}
impl crate::platform::window::WindowHost for Placed {
    fn has_window(&self) -> bool {
        true
    }
    fn screen_metrics(
        &self,
        _frame: (i32, i32, i32),
    ) -> pyreal_client_contract::window_proc::ScreenMetrics {
        crate::platform::window::headless_screen_metrics()
    }
    fn client_size(&self) -> (u32, u32) {
        self.size
    }
    fn request_inner_size(&self, _w: u32, _h: u32) -> (u32, u32) {
        self.size
    }
    fn player_sizes_window(&self) -> bool {
        true
    }
    fn window_rect(&self) -> Option<pyreal_client_contract::window::Rect> {
        Some(pyreal_client_contract::window::Rect {
            left: self.at.0,
            top: self.at.1,
            right: self.at.0 + 1000,
            bottom: self.at.1 + 700,
        })
    }
}

/// Each Play Several character keeps its window's place in its own file: two characters on one
/// world come back where each was left, and the player's own preferences keep theirs.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail data: --features retail-dats"
)]
fn each_characters_window_place_round_trips_through_its_own_file() {
    let dir = std::env::temp_dir().join(format!("pyreal-places-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = |name: &str| dir.join("eor").join("acct").join(format!("{name}.ini"));
    for (name, size, at) in [
        ("aldric", (1000, 700), (40, 60)),
        ("mira", (1200, 800), (1100, 60)),
    ] {
        let mut a = app();
        a.window = Box::new(Placed { size, at });
        resized(&mut a, size.0, size.1);
        assert!(a.save_window_place_file(&file(name)));
    }
    // Saved over again, a file keeps one place.
    let mut a = app();
    a.window = Box::new(Placed {
        size: (1000, 700),
        at: (40, 60),
    });
    resized(&mut a, 1000, 700);
    assert!(a.save_window_place_file(&file("aldric")));
    let read = |name: &str| {
        let mut cfg = Config::default();
        // The player's own place in their preferences is not a character's.
        cfg.display.window_position = Some((900, 900));
        cfg.display.window_size = Some((1600, 1000));
        cfg.use_window_place_file(file(name));
        (
            cfg.display.window_size,
            cfg.display.window_position,
            cfg.display.place_of_its_own,
        )
    };
    assert_eq!(read("aldric"), (Some((1000, 700)), Some((40, 60)), true));
    assert_eq!(read("mira"), (Some((1200, 800)), Some((1100, 60)), true));
    // A character with no file yet opens where the system puts it.
    assert_eq!(read("borin"), (None, None, true));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Play Several's switch given on the command line holds from the first frame: Low-Power shows
/// while the window isn't the active one, whatever runs.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail data: --features retail-dats"
)]
fn the_background_switch_on_the_command_line_holds_from_the_start() {
    store::init();
    let cfg = Config {
        headless: true,
        connect: false,
        sound: false,
        ui: false,
        background_low_power: true,
        dat_dir: pyreal_dat::testing::dat_dir(),
        ..Config::default()
    };
    let a = App::<NullShell>::bring_up_with_store(
        cfg,
        Some(std::sync::Arc::new(
            pyreal_dat::testing::open_store().expect("retail data"),
        )),
        |_| Ok(Platform::headless(800, 600)),
        |_, _, _, _| Ok(Box::new(crate::present::NullPresentation::new(800, 600))),
    )
    .unwrap();
    assert!(a.low_power.in_background());
    assert!(a.low_power.wanted(false));
    assert!(!a.low_power.wanted(true));
}

/// A window the player sizes on a screen at twice the ordinary scaling, which counts its pixels.
struct TwiceScaled {
    usable: (u32, u32),
}
impl crate::platform::window::WindowHost for TwiceScaled {
    fn screen_metrics(
        &self,
        _frame: (i32, i32, i32),
    ) -> pyreal_client_contract::window_proc::ScreenMetrics {
        crate::platform::window::headless_screen_metrics()
    }
    fn client_size(&self) -> (u32, u32) {
        (800, 600)
    }
    fn player_sizes_window(&self) -> bool {
        true
    }
    fn scaled_for_screen(&self, (width, height): (u32, u32)) -> (u32, u32) {
        (width * 2, height * 2)
    }
    fn usable_window_size(&self) -> Option<(u32, u32)> {
        Some(self.usable)
    }
}

/// With no size of its own, a window at the login size opens at the screen's scaling, cut to the
/// screen; a saved size and a chosen resolution open as they are.
#[test]
fn a_window_with_no_size_of_its_own_opens_at_the_screens_scaling() {
    use crate::config::{DisplayPrefs, FORCED_LOGIN_SIZE};
    let screen = TwiceScaled {
        usable: (3840, 2100),
    };
    let none = DisplayPrefs::default();
    let open =
        |display: &DisplayPrefs, from_preference: bool, size: (u32, u32), window: &TwiceScaled| {
            super::startup::restore_window_place(window, display, from_preference, size)
        };
    assert_eq!(open(&none, false, FORCED_LOGIN_SIZE, &screen), (1600, 1200));
    assert_eq!(open(&none, true, FORCED_LOGIN_SIZE, &screen), (1600, 1200));
    let short = TwiceScaled {
        usable: (1920, 1040),
    };
    assert_eq!(open(&none, false, FORCED_LOGIN_SIZE, &short), (1600, 1040));
    let kept = DisplayPrefs {
        window_size: Some((1000, 700)),
        ..DisplayPrefs::default()
    };
    assert_eq!(open(&kept, true, FORCED_LOGIN_SIZE, &screen), (1000, 700));
    assert_eq!(open(&none, true, (1280, 1024), &screen), (1280, 1024));
    assert_eq!(open(&none, false, (1280, 1024), &screen), (1280, 1024));
}
