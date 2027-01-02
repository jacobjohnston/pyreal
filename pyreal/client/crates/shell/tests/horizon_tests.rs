//! The Horizon interface: brought up as the client starts on the art the host hands over, waiting
//! while the art loads and staying down, with the host's reason, while the host cannot get it; and
//! the game as the player plays it there.

use super::*;
use crate::{
    app::CoreApp,
    platform::{
        host::{Host, NullHost},
        window::HostEvent,
    },
};

struct Client {
    app: CoreApp<NullHost>,
    shell: ClientShell<NullHost>,
}

/// The client on host `H` a couple of frames after it starts, its settings kept in `state`.
fn started<H: Host>(state: &std::path::Path) -> (CoreApp<H>, ClientShell<H>) {
    let cfg = pyreal_client_runtime::config::Config {
        headless: true,
        connect: false,
        sound: false,
        world: false,
        width: 800,
        height: 600,
        dat_dir: pyreal_dat::testing::dat_dir(),
        preferences_file: state.join("prefs.ini"),
        ..Default::default()
    };
    let mut app = CoreApp::<H>::bring_up_with_store(
        cfg,
        None,
        |_| Ok(pyreal_client_runtime::app::Platform::headless(800, 600)),
        |_, _, _, _| Ok(Box::new(crate::present::NullPresentation::new(800, 600))),
    )
    .expect("real tables and a device-free presentation");
    let mut shell = ClientShell::with_window_events(app.window.raw_handle(), Default::default());
    app.start_shell(&mut shell).expect("real input and UI");
    for _ in 0..2 {
        assert!(app.frame(&mut shell));
    }
    (app, shell)
}

impl Client {
    /// The client with the Horizon interface at its game screen.
    fn new(state: &std::path::Path) -> Self {
        Self::with(state, pyreal_horizon::options::HorizonOptions::default())
    }

    /// The client at the Horizon interface's character list, as it starts.
    fn before_the_world(state: &std::path::Path) -> Self {
        let (app, shell) = started::<NullHost>(state);
        Self { app, shell }
    }

    /// The client with the Horizon interface at its game screen with `options`.
    fn with(state: &std::path::Path, options: pyreal_horizon::options::HorizonOptions) -> Self {
        let mut c = Self::before_the_world(state);
        c.install_horizon_with(options);
        c
    }

    /// The Horizon interface brought up again at its game screen with `options`, with no art
    /// behind it, and a frame for it.
    fn install_horizon_with(&mut self, options: pyreal_horizon::options::HorizonOptions) {
        let mut cx = self.app.ui_context();
        let mut ui = pyreal_horizon::runtime::HorizonFrontEnd::new(
            std::sync::Arc::new(pyreal_horizon::art::Art::empty()),
            pyreal_horizon::options::HorizonOptions {
                screen: pyreal_horizon::options::StartScreen::Game,
                ..options
            },
            None,
        );
        ui.start(&mut cx);
        self.shell.horizon.ui = Some(ui);
        self.shell.enter_horizon(&mut cx);
        self.frame();
    }

    fn frame(&mut self) {
        assert!(self.app.frame(&mut self.shell));
    }

    fn finish(self) {
        let Self { app, mut shell } = self;
        app.shutdown(&mut shell);
    }
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_interface_draws_its_hud_through_the_shared_overlay() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-draw-{}", std::process::id()));
    // With no server, the HUD over a sample character.
    let mut c = Client::new(&state);
    for _ in 0..3 {
        c.frame();
    }
    let horizon = c.shell.horizon.ui.as_ref().expect("the Horizon interface");
    assert!(
        !horizon.overlay_items().is_empty(),
        "the Horizon interface composes an overlay"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_interface_comes_up_as_the_client_starts_on_its_own_art() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-own-art-{}", std::process::id()));
    let mut c = Client::before_the_world(&state);
    let ui = c.shell.horizon.ui.as_ref().expect("brought up");
    assert!(
        ui.ui.art.has_piece("window.tl"),
        "its own pieces are behind it"
    );
    for _ in 0..3 {
        c.frame();
    }
    assert!(c.shell.horizon.ui.is_some(), "it stays up");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// The version the Horizon interface's pre-game screens show is the one the host names the
/// client by, as `@version` prints it.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_interface_reads_the_client_s_version_the_host_names() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-version-{}", std::process::id()));
    let mut c = Client::before_the_world(&state);
    c.app.interaction.client_build_id = "pyreal-client 9.8.7";
    let read = pyreal_horizon::state::snapshot(&c.app.ui_context(), Vec::new());
    assert_eq!(read.client_version, "9.8.7");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// The Shadow of the Seventh Mule used in play: the server says the character holds eight packs
/// (property 7), and the Inventory window's state has the eighth place at once.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_interface_has_the_eighth_pack_place_as_soon_as_the_server_gives_it() {
    use pyreal_client_model::qualities::{StatKey, StatType, StatValue};
    use pyreal_primitives::ObjectId;
    let me = ObjectId(0x5000_0001);
    let state = std::env::temp_dir().join(format!("pyreal-horizon-packs-{}", std::process::id()));
    let mut c = Client::before_the_world(&state);
    let mut player = pyreal_client_model::Weenie::new(me);
    player.pwd.items_capacity = Some(102);
    player.pwd.containers_capacity = Some(7);
    player.valid = true;
    let world = &mut c.app.objects.world;
    world.tables.weenies.insert(me, player);
    world.player = Some(me);
    c.app.host_state.in_world = true;
    let shown = |c: &mut Client| {
        let read = pyreal_horizon::state::snapshot(&c.app.ui_context(), Vec::new());
        (read.pack_capacity, read.side_pack_places)
    };
    assert_eq!(shown(&mut c), (Some(102), Some(7)));
    assert!(c.app.objects.world.apply_stat_update(
        me,
        StatKey::new(StatType::Int, 7),
        StatValue::Int(8),
        1,
        &mut pyreal_client_model::RecordingSink::default(),
    ));
    assert_eq!(
        shown(&mut c),
        (Some(102), Some(8)),
        "the main pack is as it was"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_line_the_horizon_interface_sends_reaches_the_game_and_its_answer_reaches_the_chat() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-line-{}", std::process::id()));
    let mut c = Client::new(&state);
    let ui = c.shell.horizon.ui.as_mut().unwrap();
    ui.outbox.emit(pyreal_client_contract::UiRequest::ChatLine {
        text: "@version".into(),
        window: 0,
    });
    // Handed on between frames: with no server the game screen's chat is the sample player's.
    ui.hand_on_requests(&mut c.app.ui_context(), pyreal_primitives::LocalTime(0.0));
    assert!(ui.outbox.take().is_empty(), "every request was handed on");
    assert!(
        c.app
            .objects
            .world
            .scroll
            .pending()
            .iter()
            .any(|l| l.body.contains("Client version")),
        "the game answered the line in the chat"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_spellbook_filter_sent_through_the_horizon_interface_is_the_game_s_filter() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-filter-{}", std::process::id()));
    let mut c = Client::new(&state);
    let mask = pyreal_client_contract::spellbook::DEFAULT_SPELL_FILTERS
        & !pyreal_client_contract::spellbook::level_mask(1);
    c.shell
        .horizon
        .ui
        .as_mut()
        .unwrap()
        .outbox
        .emit(pyreal_client_contract::UiRequest::SetSpellbookFilter { mask });
    for _ in 0..3 {
        c.frame();
    }
    assert_eq!(c.app.objects.world.player_system.spell_filters, mask);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Ctrl+Shift+P, the performance panel's key, pressed and released with a frame after each edge;
/// whether the panel's option flipped.
fn performance_key_flips(c: &mut Client) -> bool {
    use pyreal_input::keys::Key;
    let was = pyreal_client_contract::options::performance::shown();
    let mut key = |vk, scan, pressed| {
        c.shell.queue_window_event(HostEvent::KeyboardInput {
            key: Key::new(vk, scan),
            pressed,
            text: None,
        });
        c.frame();
    };
    for pressed in [true, false] {
        let keys = [(0xA2, 0x1D), (0xA0, 0x2A), (0x50, 0x19)];
        if pressed {
            keys.into_iter().for_each(|(vk, scan)| key(vk, scan, true));
        } else {
            keys.into_iter()
                .rev()
                .for_each(|(vk, scan)| key(vk, scan, false));
        }
    }
    pyreal_client_contract::options::performance::shown() != was
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn ctrl_shift_p_shows_the_performance_panel_on_every_screen_but_not_from_a_text_box() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-perf-{}", std::process::id()));
    let mut c = Client::before_the_world(&state);
    assert!(performance_key_flips(&mut c), "before the world");

    c.install_horizon_with(pyreal_horizon::options::HorizonOptions::default());
    assert!(performance_key_flips(&mut c), "in the game");
    // Enter opens the chat line, which keeps the keys.
    tap(&mut c, 0x0D, 0x1C, None);
    assert!(c.shell.horizon.ui.as_ref().unwrap().ui.text_focus);
    assert!(!performance_key_flips(&mut c), "from the chat line");
    tap(&mut c, 0x1B, 0x01, None);
    c.finish();

    // Explore, from the screens before the world.
    let mut c = Client::before_the_world(&state);
    c.app
        .begin_explore(
            &mut c.shell,
            &pyreal_client_runtime::explore::ExploreStart {
                dat_dir: pyreal_dat::testing::dat_dir(),
                ..Default::default()
            },
        )
        .expect("explore begins");
    c.frame();
    c.frame();
    assert!(c.shell.horizon.ui.as_ref().unwrap().exploring());
    assert!(performance_key_flips(&mut c), "in explore");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// A key `vk` (scan code `scan`) pressed and released over two frames, typing `text` if any.
fn tap(c: &mut Client, vk: usize, scan: u16, text: Option<&str>) {
    use pyreal_input::keys::Key;
    c.shell.queue_window_event(HostEvent::KeyboardInput {
        key: Key::new(vk, scan),
        pressed: true,
        text: text.map(str::to_owned),
    });
    c.frame();
    c.shell.queue_window_event(HostEvent::KeyboardInput {
        key: Key::new(vk, scan),
        pressed: false,
        text: None,
    });
    c.frame();
}

/// How many actions the device input has handed the game while W is held for a few frames.
fn actions_while_walking(c: &mut Client) -> u64 {
    use pyreal_input::keys::Key;
    let before = c.app.actions.stats().submitted;
    c.shell.queue_window_event(HostEvent::KeyboardInput {
        key: Key::new(0x57, 0x11),
        pressed: true,
        text: Some("w".into()),
    });
    for _ in 0..5 {
        c.frame();
    }
    c.shell.queue_window_event(HostEvent::KeyboardInput {
        key: Key::new(0x57, 0x11),
        pressed: false,
        text: None,
    });
    for _ in 0..2 {
        c.frame();
    }
    c.app.actions.stats().submitted - before
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn after_a_line_is_typed_and_sent_in_the_horizon_chat_the_movement_keys_reach_the_game_again() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-walk-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    let walking = actions_while_walking(&mut c);
    assert!(walking > 0, "W walks before the chat is touched");
    // Enter opens the line, a letter is typed, Enter sends it.
    tap(&mut c, 0x0D, 0x1C, None);
    tap(&mut c, 0x48, 0x23, Some("h"));
    tap(&mut c, 0x49, 0x17, Some("i"));
    tap(&mut c, 0x0D, 0x1C, None);
    for _ in 0..2 {
        c.frame();
    }
    assert!(
        !c.shell.horizon.ui.as_ref().unwrap().ui.text_focus,
        "the chat line gave the keyboard back"
    );
    let after = actions_while_walking(&mut c);
    assert!(after > 0, "W walks after a line was sent");
    // The line opened and typed in, then a click in the world: the keyboard goes back.
    tap(&mut c, 0x0D, 0x1C, None);
    tap(&mut c, 0x48, 0x23, Some("h"));
    assert!(
        c.shell.horizon.ui.as_ref().unwrap().ui.text_focus,
        "the line has the keyboard"
    );
    c.shell
        .queue_window_event(HostEvent::CursorMoved { x: 400.0, y: 250.0 });
    c.frame();
    for pressed in [true, false] {
        c.shell.queue_window_event(HostEvent::MouseInput {
            button: crate::platform::keys::MouseButton::Left,
            pressed,
        });
        c.frame();
    }
    c.frame();
    assert!(
        !c.shell.horizon.ui.as_ref().unwrap().ui.text_focus,
        "a click in the world let the keyboard go"
    );
    assert!(
        actions_while_walking(&mut c) > 0,
        "W walks after a click away"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_game_screen_takes_the_game_s_keys() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-keys-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    // I, the Horizon layout's inventory key.
    tap(&mut c, 0x49, 0x17, None);
    assert!(
        c.shell
            .horizon
            .ui
            .as_ref()
            .unwrap()
            .ui
            .windows
            .is_open(pyreal_horizon::ui::panels::WindowId::Inventory),
        "the inventory key opens the inventory"
    );
    assert!(actions_while_walking(&mut c) > 0, "W walks");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_power_bar_fills_as_an_attack_builds_and_empties_when_it_ends() {
    use pyreal_client_model::combat::PowerBarMode;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-power-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    let combat = &mut c.app.objects.world.combat;
    combat.begin_power_bar(PowerBarMode::Combat, true, 0);
    combat.set_power_bar_level(0.4);
    c.frame();
    let power = || c.shell.horizon.ui.as_ref().unwrap().power();
    assert_eq!(power(), Some(0.4), "the attack's level fills the bar");
    c.app.objects.world.combat.hide_power_bar();
    c.frame();
    assert_eq!(
        c.shell.horizon.ui.as_ref().unwrap().power(),
        None,
        "the attack's end empties it"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_bare_channel_command_sent_from_the_horizon_chat_switches_the_talk_focus_and_it_stays() {
    use pyreal_client_model::chat::TalkFocus;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-cg-{}", std::process::id()));
    let mut c = Client::new(&state);
    // The player is in the General channel.
    c.app
        .objects
        .world
        .chat
        .set_talk_focus_enabled(TalkFocus::General, true);
    for _ in 0..2 {
        c.frame();
    }
    let type_cg = |c: &mut Client, space: bool| {
        tap(c, 0x0D, 0x1C, None);
        tap(c, 0xBF, 0x35, Some("/"));
        tap(c, 0x43, 0x2E, Some("c"));
        tap(c, 0x47, 0x22, Some("g"));
        if space {
            tap(c, 0x20, 0x39, Some(" "));
        }
        tap(c, 0x0D, 0x1C, None);
        for _ in 0..3 {
            c.frame();
        }
    };
    for space in [true, false] {
        c.app.objects.world.chat.talk_focus = TalkFocus::All;
        type_cg(&mut c, space);
        assert_eq!(
            c.app.objects.world.chat.talk_focus,
            TalkFocus::General,
            "/cg{} and Enter",
            if space { " " } else { "" }
        );
        assert_eq!(
            c.app
                .objects
                .world
                .chat
                .entries
                .get(&pyreal_client_contract::chat::interface::window::MAIN)
                .map(|e| e.text.as_str()),
            Some(""),
            "the command is not left in the line"
        );
    }
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_screens_before_the_world_keep_the_player_s_size() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-size-{}", std::process::id()));
    let mut c = Client::before_the_world(&state);
    for _ in 0..2 {
        c.frame();
    }
    assert!(
        !c.app.uses_forced_resolution(),
        "the Horizon character list runs at the player's size"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn an_item_the_horizon_interface_drops_on_the_world_is_picked_for_where_it_was_let_go() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-drop-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    let horizon = c.shell.horizon.ui.as_mut().unwrap();
    horizon.frame_input.mouse = (412.0, 233.0);
    horizon
        .outbox
        .emit(pyreal_client_contract::UiRequest::DragDrop {
            item: pyreal_primitives::ObjectId(0x8000_0042),
            target: pyreal_client_contract::view::DropTarget::World,
        });
    c.frame();
    assert_eq!(c.app.interaction.cursor(), (412, 233));
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_keep_item_the_horizon_interface_drops_on_the_world_is_picked_on_yes_where_it_was_let_go() {
    let state =
        std::env::temp_dir().join(format!("pyreal-horizon-keep-drop-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    let horizon = c.shell.horizon.ui.as_mut().unwrap();
    // The Keep question for a drop let go at (412, 233), answered with the pointer elsewhere.
    horizon
        .ui
        .windows
        .keep_asked
        .push(pyreal_horizon::ui::panels::marks::KeepAsked {
            request: pyreal_client_contract::UiRequest::DragDrop {
                item: pyreal_primitives::ObjectId(0x8000_0042),
                target: pyreal_client_contract::view::DropTarget::World,
            },
            title: "Keep",
            text: "Ivory Long Sword is marked Keep. Do you still want to give or drop it?".into(),
            at: (412.0, 233.0),
            key: None,
        });
    horizon.frame_input.mouse = (600.0, 400.0);
    c.frame();
    let horizon = c.shell.horizon.ui.as_mut().unwrap();
    assert_eq!(
        horizon.ui.windows.keep_asked.len(),
        1,
        "asked, not yet answered"
    );
    horizon
        .frame_input
        .keys
        .push(pyreal_horizon::ui::input::vk::ENTER);
    c.frame();
    assert!(c
        .shell
        .horizon
        .ui
        .as_ref()
        .unwrap()
        .ui
        .windows
        .keep_asked
        .is_empty());
    assert_eq!(c.app.interaction.cursor(), (412, 233));
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn with_nothing_selected_horizon_lays_no_ring_on_the_ground() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-ring-{}", std::process::id()));
    let mut c = Client::new(&state);
    let marker = |c: &Client| {
        c.app
            .present
            .as_any()
            .downcast_ref::<crate::present::NullPresentation>()
            .expect("the headless presentation")
            .ground_markers()
            .first()
            .copied()
    };
    for _ in 0..2 {
        c.frame();
    }
    assert_eq!(
        marker(&c),
        None,
        "the Horizon game screen with no selection"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Whether `scan` (a key's scan code, unmodified) does `name` in the input map the key pages list
/// it in, in the key map in use.
fn key_does(c: &Client, scan: u16, name: &str) -> bool {
    let input = c.shell.shared.input.as_ref().expect("input");
    let action = pyreal_client_contract::actions::names::action_for_enum_name(name).expect(name);
    let map = pyreal_input::presentation::rows_of(action)
        .next()
        .expect("a row")
        .input_map();
    let key = pyreal_input::scheme::keyboard_key(&input.manager.keymap, scan, 0).expect("a key");
    input
        .keys_for_action(action, map)
        .iter()
        .any(|k| k.is_exactly_equal(&key))
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn in_horizon_a_press_is_the_whole_attack() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-attacks-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    assert!(c.app.press_attacks);
    // And every attack repeats, the player's own option left as it is.
    let combat = &c.app.objects.world.combat;
    assert!(combat.always_repeat);
    assert!(combat.advanced_combat_refused);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn under_horizon_escape_is_still_the_games_own_escape_for_what_the_interface_hands_on() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-escape-{}", std::process::id()));
    // Escape, unmodified, in the game's interface map: the game's own Escape.
    let escapes = |c: &Client| {
        let input = c.shell.shared.input.as_ref().expect("input");
        let key = pyreal_input::scheme::keyboard_key(&input.manager.keymap, 0x01, 0)
            .expect("the Escape key");
        input
            .manager
            .keymap
            .section(pyreal_input::maps::UI)
            .is_some_and(|s| {
                s.bindings().iter().any(|(k, a)| {
                    k.is_exactly_equal(&key)
                        && *a == pyreal_client_contract::actions::mapped::ESCAPE_KEY
                })
            })
    };
    for start in [Client::new, classic] {
        let mut c = start(&state);
        c.frame();
        assert!(
            escapes(&c),
            "Escape stops an attack charging or repeating, which the interface hands on"
        );
        c.finish();
        let _ = std::fs::remove_dir_all(&state);
    }
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_interface_plays_with_its_own_keys_and_camera() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-keys2-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    // The Horizon layout: Q and E step sideways, R locks the run, I is the inventory, V the front view.
    assert!(key_does(&c, 0x10, "MovementStrafeLeft"));
    assert!(key_does(&c, 0x12, "MovementStrafeRight"));
    assert!(key_does(&c, 0x13, "MovementRunLock"));
    assert!(key_does(&c, 0x17, "ToggleInventoryPanel"));
    assert!(key_does(&c, 0x2F, "LookAtFront"));
    assert!(!key_does(&c, 0x10, "MovementRunLock"));
    assert!(c.app.orbit.is_some(), "the interface's own camera");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn under_camera_based_movement_back_runs_forward_and_under_character_based_it_backs_up() {
    use pyreal_client_contract::actions::{movement as a, Action};
    let state = std::env::temp_dir().join(format!("pyreal-horizon-back-{}", std::process::id()));
    let mut c = Client::new(&state);
    // Camera-based: chosen, the keyboard's own default being character-based.
    let movement = |c: &mut Client, m| {
        c.shell
            .horizon
            .ui
            .as_mut()
            .unwrap()
            .ui
            .options
            .orbit
            .movement = m;
    };
    movement(&mut c, pyreal_client_runtime::orbit::MovementMode::Camera);
    c.frame();
    assert_eq!(
        c.app.orbit.map(|o| o.movement),
        Some(pyreal_client_runtime::orbit::MovementMode::Camera)
    );
    c.app.inject_action(Action::begin(a::MOVE_BACKWARD));
    c.frame();
    assert!(c.app.char_input.forward && !c.app.char_input.back);
    assert!(c.app.orbit_keys.held.away(), "faced away from the camera");
    c.app.inject_action(Action::end(a::MOVE_BACKWARD));
    c.frame();
    assert!(!c.app.char_input.forward);
    // Character-based: the game's own.
    movement(
        &mut c,
        pyreal_client_runtime::orbit::MovementMode::Character,
    );
    c.frame();
    c.app.inject_action(Action::begin(a::MOVE_BACKWARD));
    c.frame();
    assert!(c.app.char_input.back && !c.app.char_input.forward);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_slash_key_opens_the_horizon_chat_line_with_one_slash() {
    use pyreal_client_model::chat::TalkFocus;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-slash-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.app
        .objects
        .world
        .chat
        .set_talk_focus_enabled(TalkFocus::General, true);
    for _ in 0..2 {
        c.frame();
    }
    // "/" opens the line; "cg " after it is the General channel's command only with one slash.
    tap(&mut c, 0xBF, 0x35, Some("/"));
    tap(&mut c, 0x43, 0x2E, Some("c"));
    tap(&mut c, 0x47, 0x22, Some("g"));
    tap(&mut c, 0x20, 0x39, Some(" "));
    assert_eq!(c.app.objects.world.chat.talk_focus, TalkFocus::General);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_target_the_horizon_interface_gives_ends_the_use_cursor() {
    use pyreal_client_runtime::interaction::TargetMode;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-target-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    let horizon = c.shell.horizon.ui.as_mut().unwrap();
    horizon
        .outbox
        .emit(pyreal_client_contract::UiRequest::SetTargetMode(
            pyreal_client_contract::TargetMode::Use,
        ));
    c.frame();
    assert_eq!(c.app.interaction.target_mode(), TargetMode::Use);
    c.shell.horizon.ui.as_mut().unwrap().outbox.emit(
        pyreal_client_contract::UiRequest::ExecuteTargetItem(pyreal_primitives::ObjectId(
            0x5000_0001,
        )),
    );
    c.frame();
    assert_eq!(c.app.interaction.target_mode(), TargetMode::None);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn escape_cancels_a_use_waiting_for_its_target_in_both_layouts() {
    use pyreal_client_runtime::interaction::TargetMode;
    let state = std::env::temp_dir().join(format!("pyreal-escape-use-{}", std::process::id()));
    for start in [Client::new, classic] {
        let mut c = start(&state);
        c.frame();
        let horizon = c.shell.horizon.ui.as_mut().unwrap();
        horizon
            .outbox
            .emit(pyreal_client_contract::UiRequest::SetTargetMode(
                pyreal_client_contract::TargetMode::Use,
            ));
        for _ in 0..2 {
            c.frame();
        }
        assert_eq!(c.app.interaction.target_mode(), TargetMode::Use);
        tap(&mut c, 0x1B, 0x01, None);
        assert_eq!(c.app.interaction.target_mode(), TargetMode::None);
        c.finish();
        let _ = std::fs::remove_dir_all(&state);
    }
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_interface_keeps_the_game_view_s_clock_running_between_messages() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-clock-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    let before = c.app.hud.now.0;
    std::thread::sleep(std::time::Duration::from_millis(30));
    c.frame();
    assert!(
        c.app.hud.now.0 > before,
        "{} then {}",
        before,
        c.app.hud.now.0
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_layout_turns_the_camera_with_the_arrows_and_uses_with_f_and_the_full_stop() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-keys2-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    assert!(key_does(&c, 0xCB, "CameraRotateLeft"));
    assert!(key_does(&c, 0xCD, "CameraRotateRight"));
    assert!(key_does(&c, 0xC8, "CameraRotateUp"));
    assert!(key_does(&c, 0xD0, "CameraRotateDown"));
    assert!(key_does(&c, 0x21, "USE"));
    assert!(key_does(&c, 0x34, "USE"));
    // F is only Use, and Shift+F picks up.
    {
        use crate::input::horizon_scheme::SHIFT;
        let input = c.shell.shared.input.as_ref().expect("input");
        let live = &input.manager.keymap;
        assert_eq!(bindings_of(live, live, 0x21, 0), ["USE"], "F");
        assert_eq!(
            bindings_of(live, live, 0x21, SHIFT),
            ["SelectionPickUp"],
            "Shift+F"
        );
    }
    // F1 to F9 are the interface's own: the game's map gives them nothing.
    let input = c.shell.shared.input.as_ref().expect("input");
    for scan in [0x3B, 0x43] {
        let key =
            pyreal_input::scheme::keyboard_key(&input.manager.keymap, scan, 0).expect("a key");
        assert!(
            pyreal_input::scheme::keyboard_bindings(&input.manager.keymap)
                .all(|(_, k, _)| !k.is_exactly_equal(&key)),
            "scan {scan:#x} is unbound"
        );
    }
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn both_mouse_buttons_held_over_the_world_run_forward_in_the_horizon_interface() {
    use crate::platform::keys::MouseButton;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-steer-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    c.shell
        .queue_window_event(HostEvent::CursorMoved { x: 400.0, y: 250.0 });
    c.frame();
    let press = |c: &mut Client, button, pressed| {
        c.shell
            .queue_window_event(HostEvent::MouseInput { button, pressed });
        c.frame();
        c.frame();
    };
    press(&mut c, MouseButton::Left, true);
    assert!(
        !c.app.char_input.forward,
        "one button turns the camera only"
    );
    press(&mut c, MouseButton::Right, true);
    assert!(c.app.char_input.forward, "both run");
    assert!(c.app.mouse_look, "and still turn the camera");
    press(&mut c, MouseButton::Left, false);
    assert!(!c.app.char_input.forward, "one let go stops the run");
    assert!(c.app.mouse_look, "the other still turns the camera");
    press(&mut c, MouseButton::Right, false);
    assert!(!c.app.mouse_look);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn under_character_based_movement_the_turning_keys_turn_with_the_left_button_and_step_with_the_right(
) {
    use crate::platform::keys::MouseButton;
    use pyreal_client_contract::actions::{movement as a, Action};
    let state =
        std::env::temp_dir().join(format!("pyreal-horizon-charturn-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.shell
        .horizon
        .ui
        .as_mut()
        .unwrap()
        .ui
        .options
        .orbit
        .movement = pyreal_client_runtime::orbit::MovementMode::Character;
    c.frame();
    c.shell
        .queue_window_event(HostEvent::CursorMoved { x: 400.0, y: 250.0 });
    c.frame();
    let press = |c: &mut Client, button, pressed| {
        c.shell
            .queue_window_event(HostEvent::MouseInput { button, pressed });
        c.frame();
        c.frame();
    };
    // The left button held: the turning key still turns the player.
    press(&mut c, MouseButton::Left, true);
    c.app.inject_action(Action::begin(a::TURN_LEFT));
    c.frame();
    assert!(c.app.char_input.turn_left && !c.app.char_input.step_left);
    press(&mut c, MouseButton::Left, false);
    // The right button steers: the same key held now steps sideways.
    press(&mut c, MouseButton::Right, true);
    assert!(
        c.app.char_input.step_left && !c.app.char_input.turn_left,
        "a step while the mouse steers"
    );
    press(&mut c, MouseButton::Right, false);
    assert!(
        c.app.char_input.turn_left && !c.app.char_input.step_left,
        "a turn again once it is let go"
    );
    c.app.inject_action(Action::end(a::TURN_LEFT));
    c.frame();
    assert!(!c.app.char_input.turn_left && !c.app.char_input.step_left);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_layout_keeps_the_game_s_spell_and_shortcut_keys_and_inherits_none_of_its_others() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-own-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    let input = c.shell.shared.input.as_mut().expect("input");
    let defaults = input.horizon_defaults();
    let actions_of = |scan: u16| -> Vec<u32> {
        let Some(key) = pyreal_input::scheme::keyboard_key(&defaults, scan, 0) else {
            return Vec::new();
        };
        pyreal_input::scheme::keyboard_bindings(&defaults)
            .filter(|(_, k, _)| k.is_exactly_equal(&key))
            .map(|(_, _, a)| a.0)
            .collect()
    };
    let named = |name: &str| {
        pyreal_client_contract::actions::names::action_for_enum_name(name)
            .unwrap()
            .0
    };
    // Kept: the spell keys, the shortcut keys.
    assert!(
        actions_of(0xD2).contains(&named("CombatPrevSpellTab")),
        "Insert"
    );
    assert!(
        actions_of(0xC9).contains(&named("CombatNextSpellTab")),
        "Page Up"
    );
    assert!(actions_of(0x02).contains(&named("UseQuickSlot_1")), "1");
    // The left arrow turns the camera, and still moves the cursor in a text box.
    assert!(
        actions_of(0xCB).contains(&named("CameraRotateLeft")),
        "left arrow"
    );
    assert!(
        actions_of(0xCB).contains(&named("CursorCharLeft")),
        "cursor left"
    );
    // Not inherited: F12 (the game's inventory key, the layout's screenshot), Z (the game's
    // sidestep).
    assert_eq!(actions_of(0x58), [named("CaptureScreenshot")], "F12");
    assert!(actions_of(0x2C).is_empty(), "Z: {:?}", actions_of(0x2C));
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_saved_horizon_key_map_loses_the_game_s_keys_it_inherited_and_keeps_the_player_s_own() {
    use crate::input::horizon_scheme::drop_inherited;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-drop-{}", std::process::id()));
    let mut c = Client::new(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    let shipped_maps = input.manager.shipped_maps.clone().expect("shipped");
    let shipped = [&shipped_maps.0, &shipped_maps.1];
    let template = input.manager.keymap.clone();
    let defaults = input.horizon_defaults();
    let game = pyreal_input::InputManager::load_over_defaults(None, &shipped, None);
    let key = |scan| pyreal_input::scheme::keyboard_key(&template, scan, 0).expect("a key");
    let actions = |map: &pyreal_input::MasterInputMap, scan| -> Vec<u32> {
        pyreal_input::scheme::keyboard_bindings(map)
            .filter(|(_, k, _)| k.is_exactly_equal(&key(scan)))
            .map(|(_, _, a)| a.0)
            .collect()
    };
    // A map saved when the layout still inherited the game's F12, with the player's own Z.
    let mut saved = defaults.clone();
    for (m, k, a) in pyreal_input::scheme::keyboard_bindings(&game)
        .filter(|(_, k, _)| k.is_exactly_equal(&key(0x58)))
        .collect::<Vec<_>>()
    {
        saved.create_input_map(m).add_mapping(k, a);
    }
    let inventory =
        pyreal_client_contract::actions::names::action_for_enum_name("ToggleInventoryPanel")
            .expect("an action");
    saved
        .create_input_map(pyreal_input::InputMapId(0x1000_0009))
        .add_mapping(key(0x2C), inventory);
    // Saved when the layout's arrows took the text box's cursor keys too.
    for section in &mut saved.sections {
        if section.input_map_id == pyreal_input::InputMapId(7) {
            section.unbind_by_key(&key(0xCB));
        }
    }
    let cursor_left =
        pyreal_client_contract::actions::names::action_for_enum_name("CursorCharLeft")
            .expect("an action");
    assert!(!actions(&saved, 0xCB).contains(&cursor_left.0));
    assert!(!actions(&saved, 0x58).is_empty());
    drop_inherited(&mut saved, &shipped, &defaults);
    assert!(
        actions(&saved, 0xCB).contains(&cursor_left.0),
        "the cursor key is back"
    );
    assert!(
        actions(&saved, 0x58).is_empty(),
        "the inherited F12 is gone"
    );
    assert_eq!(actions(&saved, 0x2C), [inventory.0], "the player's Z stays");
    assert_eq!(
        actions(&saved, 0xD2),
        actions(&defaults, 0xD2),
        "a kept key of the game's stays"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn in_the_horizon_interface_ctrl_c_is_not_c() {
    use pyreal_horizon::ui::panels::WindowId;
    use pyreal_input::keys::Key;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-ctrlc-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    let open = |c: &Client| {
        c.shell
            .horizon
            .ui
            .as_ref()
            .unwrap()
            .ui
            .windows
            .is_open(WindowId::Character)
    };
    let ctrl = |c: &mut Client, pressed: bool| {
        c.shell.queue_window_event(HostEvent::KeyboardInput {
            key: Key::new(0x11, 0x1D),
            pressed,
            text: None,
        });
        c.frame();
    };
    ctrl(&mut c, true);
    tap(&mut c, 0x43, 0x2E, None);
    ctrl(&mut c, false);
    assert!(!open(&c), "Ctrl+C opens nothing");
    tap(&mut c, 0x43, 0x2E, Some("c"));
    assert!(open(&c), "C opens the character window");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_saved_horizon_key_map_older_than_its_layout_takes_the_layout_s_new_keys_but_keeps_a_rebinding()
{
    use crate::input::horizon_scheme::bring_up_to_date;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-older-{}", std::process::id()));
    let mut c = Client::new(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    let shipped_maps = input.manager.shipped_maps.clone().expect("shipped");
    let shipped = [&shipped_maps.0, &shipped_maps.1];
    let template = input.manager.keymap.clone();
    let defaults = input.horizon_defaults();
    let game = pyreal_input::InputManager::load_over_defaults(None, &shipped, None);
    let key = |scan| pyreal_input::scheme::keyboard_key(&template, scan, 0).expect("a key");
    let actions = |map: &pyreal_input::MasterInputMap, scan| -> Vec<u32> {
        pyreal_input::scheme::keyboard_bindings(map)
            .filter(|(_, k, _)| k.is_exactly_equal(&key(scan)))
            .map(|(_, _, a)| a.0)
            .collect()
    };
    let rotate_left =
        pyreal_client_contract::actions::names::action_for_enum_name("CameraRotateLeft")
            .expect("an action")
            .0;
    // A map saved before the layout named the arrows: the left arrow as the game binds it, and
    // the player's own choice for Q.
    let mut saved = defaults.clone();
    for scan in [0xCB_u16, 0x10] {
        for section in &mut saved.sections {
            section.unbind_by_key(&key(scan));
        }
    }
    for (m, k, a) in pyreal_input::scheme::keyboard_bindings(&game)
        .filter(|(_, k, _)| k.is_exactly_equal(&key(0xCB)))
        .collect::<Vec<_>>()
    {
        saved.create_input_map(m).add_mapping(k, a);
    }
    let jump = pyreal_client_contract::actions::names::action_for_enum_name("MovementJump")
        .expect("an action");
    saved
        .create_input_map(pyreal_input::InputMapId(0x1000_0001))
        .add_mapping(key(0x10), jump);
    let turn_left =
        pyreal_client_contract::actions::names::action_for_enum_name("MovementTurnLeft")
            .expect("an action")
            .0;
    assert!(
        actions(&saved, 0xCB).contains(&turn_left),
        "the old map: the arrow turns the player too"
    );
    bring_up_to_date(&mut saved, &template, &shipped, &defaults);
    assert_eq!(
        actions(&saved, 0xCB),
        actions(&defaults, 0xCB),
        "the arrow turns the camera, not the player"
    );
    assert!(actions(&saved, 0xCB).contains(&rotate_left));
    assert!(!actions(&saved, 0xCB).contains(&turn_left));
    assert_eq!(
        actions(&saved, 0x10),
        [jump.0],
        "the player's own binding stays"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_wheel_over_the_world_zooms_the_horizon_camera() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-wheel-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    // The pointer over the world, clear of every window.
    c.shell
        .queue_window_event(HostEvent::CursorMoved { x: 400.0, y: 250.0 });
    c.frame();
    let before = c.app.actions.stats().submitted;
    c.shell
        .queue_window_event(HostEvent::MouseWheel { notches: 1.0 });
    for _ in 0..2 {
        c.frame();
    }
    // A notch of zoom: the game's zoom begun and let go.
    assert_eq!(c.app.actions.stats().submitted - before, 2);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn in_the_horizon_layout_x_stops_and_g_examines_and_nothing_else() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-xg-{}", std::process::id()));
    let mut c = Client::new(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    let template = input.manager.keymap.clone();
    let defaults = input.horizon_defaults();
    assert_eq!(
        bindings_of(&defaults, &template, 0x2D, 0),
        ["MovementStop"],
        "X"
    );
    assert_eq!(
        bindings_of(&defaults, &template, 0x22, 0),
        ["SelectionExamine"],
        "G"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// What the key `scan` held with `meta` does in `map`: the action in each input map it is bound
/// in, by name, in order.
fn bindings_of(
    map: &pyreal_input::MasterInputMap,
    template: &pyreal_input::MasterInputMap,
    scan: u16,
    meta: u32,
) -> Vec<String> {
    let key = pyreal_input::scheme::keyboard_key(template, scan, meta).expect("a key");
    let mut out: Vec<String> = pyreal_input::scheme::keyboard_bindings(map)
        .filter(|(_, k, _)| k.is_exactly_equal(&key))
        .map(|(_, _, a)| pyreal_client_contract::actions::names::enum_name_for_action(a))
        .collect();
    out.sort();
    out
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_layout_binds_the_chat_keys_the_last_slots_the_item_keys_and_the_screenshot() {
    use crate::input::horizon_scheme::{CTRL, SHIFT};
    let state = std::env::temp_dir().join(format!("pyreal-horizon-layout-{}", std::process::id()));
    let mut c = Client::new(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    let template = input.manager.keymap.clone();
    let defaults = input.horizon_defaults();
    let does = |scan, meta| bindings_of(&defaults, &template, scan, meta);
    // Enter and `/` open the chat line as the game's own actions, so the page shows them; Enter
    // still accepts a text box's line.
    assert!(
        does(0x1C, 0).contains(&"EnterChatMode".to_owned()),
        "{:?}",
        does(0x1C, 0)
    );
    assert!(
        does(0x1C, 0).contains(&"AcceptInput".to_owned()),
        "{:?}",
        does(0x1C, 0)
    );
    assert_eq!(does(0x35, 0), ["START_COMMAND"]);
    // 0, - and =: the tenth to twelfth shortcuts, and the spell bar's in a spell stance.
    for (scan, n) in [(0x0B, 10), (0x0C, 11), (0x0D, 12)] {
        assert_eq!(
            does(scan, 0),
            [format!("UseQuickSlot_{n}"), format!("UseSpellSlot_{n}")],
            "{scan:#x}"
        );
        // With Ctrl, the shortcut's, as Ctrl with 1 to 9 is.
        assert_eq!(
            does(scan, CTRL),
            [format!("UseQuickSlot_{n}")],
            "Ctrl {scan:#x}"
        );
    }
    // The number row with Alt, Shift, Ctrl+Alt and Alt+Shift: the spell bar's second to fifth rows.
    let alt = 0x2000_0000;
    for (i, scan) in (0x02..=0x0D).enumerate() {
        for (meta, first) in [(alt, 13), (SHIFT, 25), (CTRL | alt, 37), (alt | SHIFT, 49)] {
            assert_eq!(
                does(scan, meta),
                [format!("UseSpellSlot_{}", first + i)],
                "{meta:#x} {scan:#x}"
            );
        }
    }
    // The layout's Ctrl is the key map's own: the left Ctrl key's bit.
    let left_ctrl =
        pyreal_input::spec::ControlCode::new(0, pyreal_input::spec::SubControlIndex::None, 0x1D);
    assert_eq!(template.meta_mode_from_key(left_ctrl), CTRL);
    // Alt with 1 to 9 reach no shortcut: not the tenth to twelfth, which 0, - and = are, nor the
    // thirteenth to eighteenth, which keep no key.
    let alt = 0x2000_0000;
    for scan in 0x02..=0x0A {
        assert!(
            !does(scan, alt)
                .iter()
                .any(|a| a.starts_with("UseQuickSlot_1")),
            "Alt {scan:#x}: {:?}",
            does(scan, alt)
        );
    }
    // Backslash, [ and ]: the closest, the previous and the next item.
    assert_eq!(does(0x2B, 0), ["SelectionClosestItem"]);
    assert_eq!(does(0x1A, 0), ["SelectionPreviousItem"]);
    assert_eq!(does(0x1B, 0), ["SelectionNextItem"]);
    // Tab and Shift+Tab: the next and the previous creature.
    assert_eq!(does(0x0F, 0), ["SelectionNextMonster"]);
    assert_eq!(does(0x0F, SHIFT), ["SelectionPreviousMonster"]);
    // Shift held walks, bound as the game's own map binds it; Shift+R walks no more.
    assert_eq!(does(0x2A, 0), ["MovementWalkMode"], "Shift");
    assert!(
        does(0x13, SHIFT).is_empty(),
        "Shift+R: {:?}",
        does(0x13, SHIFT)
    );
    let shipped = input.manager.shipped_maps.clone().expect("shipped");
    let game =
        pyreal_input::InputManager::load_over_defaults(None, &[&shipped.0, &shipped.1], None);
    assert_eq!(
        bindings_of(&game, &template, 0x2A, 0),
        ["MovementWalkMode"],
        "the game's Shift"
    );
    assert_eq!(does(0x58, 0), ["CaptureScreenshot"]);
    // Dropped: Shift+Escape's end of the session.
    assert!(
        !does(0x01, 1).contains(&"LOGOUT".to_owned()),
        "Shift+Escape: {:?}",
        does(0x01, 1)
    );
    let nowhere = |name: &str| {
        let action = pyreal_client_contract::actions::names::action_for_enum_name(name).unwrap();
        defaults
            .sections
            .iter()
            .all(|s| s.bindings().iter().all(|(_, a)| *a != action))
    };
    for name in [
        "LOGOUT",
        "CreateShortcut",
        "ToggleFriendsPanel",
        "MovementHoldSidestep",
        "UseQuickSlot_13",
        "UseQuickSlot_14",
        "UseQuickSlot_15",
        "UseQuickSlot_16",
        "UseQuickSlot_17",
        "UseQuickSlot_18",
    ] {
        assert!(nowhere(name), "{name} is bound");
    }
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_wheel_is_the_horizon_camera_s_zoom_in_its_key_map() {
    let state =
        std::env::temp_dir().join(format!("pyreal-horizon-wheelmap-{}", std::process::id()));
    let mut c = Client::new(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    let defaults = input.horizon_defaults();
    let camera = pyreal_input::InputMapId(5);
    for (name, wheel, keypad) in [
        ("CameraMoveToward", 0x0008_0101, 0x4A),
        ("CameraMoveAway", 0x0008_0201, 0x4E),
    ] {
        let action = pyreal_client_contract::actions::names::action_for_enum_name(name).unwrap();
        let keys = defaults
            .section(camera)
            .map(|s| s.keys_for_action(action))
            .unwrap_or_default();
        let keypad = pyreal_input::scheme::keyboard_key(&defaults, keypad, 0).expect("a key");
        // The wheel and the number pad's key.
        assert_eq!(keys.len(), 2, "{name}: {keys:?}");
        for control in [pyreal_input::spec::ControlCode(wheel), keypad.control] {
            assert!(
                keys.iter().any(|k| k.control == control),
                "{name}: {keys:?}"
            );
        }
    }
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_saved_horizon_key_map_gives_up_the_earlier_layout_s_x_and_o_but_keeps_the_player_s() {
    use crate::input::horizon_scheme::{bring_up_to_date, drop_inherited};
    let state = std::env::temp_dir().join(format!("pyreal-horizon-retired-{}", std::process::id()));
    let mut c = Client::new(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    let shipped_maps = input.manager.shipped_maps.clone().expect("shipped");
    let shipped = [&shipped_maps.0, &shipped_maps.1];
    let template = input.manager.keymap.clone();
    let defaults = input.horizon_defaults();
    let key = |scan| pyreal_input::scheme::keyboard_key(&template, scan, 0).expect("a key");
    let named = |n| pyreal_client_contract::actions::names::action_for_enum_name(n).unwrap();
    let ui = pyreal_input::InputMapId(0x1000_0009);
    let camera = pyreal_input::InputMapId(5);
    // Written by an earlier layout: X examined, O opened the friends list and the wheel was not in
    // the map; the player put J on the inventory.
    let mut saved = defaults.clone();
    for scan in [0x2D_u16, 0x18, 0x24] {
        for section in &mut saved.sections {
            section.unbind_by_key(&key(scan));
        }
    }
    saved
        .create_input_map(ui)
        .add_mapping(key(0x2D), named("SelectionExamine"));
    saved
        .create_input_map(ui)
        .add_mapping(key(0x18), named("ToggleFriendsPanel"));
    saved
        .create_input_map(ui)
        .add_mapping(key(0x24), named("ToggleInventoryPanel"));
    let wheel = |s: &pyreal_input::MasterInputMap| {
        s.section(camera)
            .map(|s| s.keys_for_action(named("CameraMoveToward")))
            .unwrap_or_default()
            .iter()
            .any(|k| k.control == pyreal_input::spec::ControlCode(0x0008_0101))
    };
    if let Some(s) = saved.sections.iter_mut().find(|s| s.input_map_id == camera) {
        s.retain(|k, _| k.control != pyreal_input::spec::ControlCode(0x0008_0101));
    }
    assert!(!wheel(&saved));
    // Read back as the client reads a saved file: over the layout, then brought up to date.
    let mut loaded = pyreal_input::InputManager::load_over_defaults(
        Some(&saved.to_keymap_text()),
        &[&defaults],
        Some(&input.manager.action_map),
    );
    bring_up_to_date(&mut loaded, &template, &shipped, &defaults);
    drop_inherited(&mut loaded, &shipped, &defaults);
    let does = |scan| bindings_of(&loaded, &template, scan, 0);
    assert_eq!(does(0x2D), ["MovementStop"], "X");
    assert_eq!(does(0x18), ["ToggleSocialPanel"], "O");
    assert_eq!(does(0x24), ["ToggleInventoryPanel"], "the player's J stays");
    assert!(wheel(&loaded), "the wheel zooms");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn with_no_world_the_game_screen_asks_for_no_chat_channel() {
    use pyreal_client_model::player::options::option;
    let state =
        std::env::temp_dir().join(format!("pyreal-horizon-channels-{}", std::process::id()));
    // No server: the game screen draws a sample player, and a character's options are not its.
    let mut c = Client::new(&state);
    let channels = [
        option::HEAR_GENERAL_CHAT,
        option::HEAR_TRADE_CHAT,
        option::HEAR_LFG_CHAT,
        option::HEAR_ROLEPLAY_CHAT,
        option::HEAR_SOCIETY_CHAT,
    ];
    let listening = |c: &Client| channels.map(|o| c.app.objects.world.player_system.options.get(o));
    c.app.objects.world.player_system.module = Some(Default::default());
    for o in channels {
        c.app.objects.world.player_system.options.set(o, false);
    }
    c.app
        .objects
        .world
        .player_system
        .options
        .set(option::HEAR_GENERAL_CHAT, true);
    for _ in 0..3 {
        c.frame();
    }
    assert_eq!(listening(&c), [true, false, false, false, false]);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn while_the_hud_is_laid_out_no_drag_wheel_or_key_reaches_the_game_and_escape_closes_the_layout() {
    use crate::platform::keys::MouseButton;
    use pyreal_horizon::ui::panels::WindowId;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-laying-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    let laying_out = |c: &Client| {
        c.shell
            .horizon
            .ui
            .as_ref()
            .unwrap()
            .ui
            .windows
            .is_open(WindowId::Layout)
    };
    c.shell
        .horizon
        .ui
        .as_mut()
        .unwrap()
        .ui
        .windows
        .open(WindowId::Layout, 0.0);
    c.frame();
    assert!(laying_out(&c));
    // On the minimap's outline, to drag it.
    let r = c
        .shell
        .horizon
        .ui
        .as_ref()
        .unwrap()
        .ui
        .hud
        .layout
        .outlines
        .iter()
        .find(|(name, _)| *name == "minimap")
        .map(|(_, r)| *r)
        .expect("the minimap's outline");
    let (x, y) = (f64::from(r.x + r.w / 2.0), f64::from(r.y + r.h / 2.0));
    c.shell.queue_window_event(HostEvent::CursorMoved { x, y });
    c.frame();
    let before = c.app.actions.stats().submitted;
    // Both buttons held and dragged: no camera turn, no run.
    for (button, pressed) in [(MouseButton::Left, true), (MouseButton::Right, true)] {
        c.shell
            .queue_window_event(HostEvent::MouseInput { button, pressed });
        c.frame();
    }
    c.shell.queue_window_event(HostEvent::CursorMoved {
        x: x - 60.0,
        y: y + 40.0,
    });
    c.frame();
    assert!(!c.app.mouse_look, "a drag does not turn the camera");
    assert!(!c.app.char_input.forward, "both buttons do not run");
    for button in [MouseButton::Left, MouseButton::Right] {
        c.shell.queue_window_event(HostEvent::MouseInput {
            button,
            pressed: false,
        });
        c.frame();
    }
    // The wheel: no zoom.
    c.shell
        .queue_window_event(HostEvent::MouseWheel { notches: 1.0 });
    c.frame();
    c.frame();
    assert_eq!(
        c.app.actions.stats().submitted - before,
        0,
        "the buttons and the wheel reach nothing of the game"
    );
    assert_eq!(actions_while_walking(&mut c), 0, "W does not walk");
    tap(&mut c, 0x1B, 0x01, None);
    assert!(!laying_out(&c), "Escape closes the layout");
    assert!(actions_while_walking(&mut c) > 0, "W walks again");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn in_the_horizon_interface_o_opens_the_social_window() {
    use pyreal_horizon::ui::panels::WindowId;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-social-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    tap(&mut c, 0x4F, 0x18, Some("o"));
    assert!(c
        .shell
        .horizon
        .ui
        .as_ref()
        .unwrap()
        .ui
        .windows
        .is_open(WindowId::Social));
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_saved_horizon_key_map_loses_the_game_s_alt_keys_for_the_last_shortcuts_gains_ctrl_and_keeps_the_player_s_own(
) {
    use crate::input::horizon_scheme::{CTRL, HORIZON_KEYMAP_FILE};
    let state = std::env::temp_dir().join(format!("pyreal-horizon-alt-{}", std::process::id()));
    modern_player(&state);
    let mut c = Client::new(&state);
    let named = |n| pyreal_client_contract::actions::names::action_for_enum_name(n).expect(n);
    let alt = 0x2000_0000;
    let input = c.shell.shared.input.as_mut().expect("input");
    let template = input.manager.keymap.clone();
    let key =
        |scan, meta| pyreal_input::scheme::keyboard_key(&template, scan, meta).expect("a key");
    // A map saved by the earlier layout: Alt+1, Alt+2 and Alt+4 as the game gave them, no
    // Ctrl+0, and Alt+3 the player's own, on the fifth shortcut.
    let mut saved = input.horizon_defaults();
    // The shortcuts' keys' own map, where the layout binds them.
    let quick = saved
        .sections
        .iter()
        .find(|s| {
            s.bindings()
                .iter()
                .any(|(_, a)| *a == named("UseQuickSlot_10"))
        })
        .expect("the shortcuts' map")
        .input_map_id;
    for section in &mut saved.sections {
        section.unbind_by_key(&key(0x0B, CTRL));
    }
    saved
        .create_input_map(quick)
        .add_mapping(key(0x02, alt), named("UseQuickSlot_10"));
    saved
        .create_input_map(quick)
        .add_mapping(key(0x03, alt), named("UseQuickSlot_11"));
    saved
        .create_input_map(quick)
        .add_mapping(key(0x04, alt), named("UseQuickSlot_5"));
    saved
        .create_input_map(quick)
        .add_mapping(key(0x05, alt), named("UseQuickSlot_13"));
    c.finish();
    std::fs::write(state.join(HORIZON_KEYMAP_FILE), saved.to_keymap_text()).expect("written");
    // The client started next reads it.
    let c = Client::new(&state);
    let does = |c: &Client, k: &pyreal_input::ControlChord, n| {
        c.shell
            .shared
            .input
            .as_ref()
            .expect("input")
            .keys_for_action(named(n), quick)
            .iter()
            .any(|x| x.is_exactly_equal(k))
    };
    assert!(!does(&c, &key(0x02, alt), "UseQuickSlot_10"));
    assert!(!does(&c, &key(0x03, alt), "UseQuickSlot_11"));
    assert!(!does(&c, &key(0x05, alt), "UseQuickSlot_13"));
    assert!(does(&c, &key(0x0B, CTRL), "UseQuickSlot_10"));
    assert!(
        does(&c, &key(0x04, alt), "UseQuickSlot_5"),
        "the player's own key"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_saved_horizon_key_map_with_freed_movement_arrows_and_an_earlier_shift_still_turns_the_camera_and_shifts(
) {
    use crate::input::horizon_scheme::{HORIZON_KEYMAP_FILE, SHIFT};
    use pyreal_input::binding::DO_NOTHING;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-mend-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&state);
    let mut c = Client::new(&state);
    let named = |n| pyreal_client_contract::actions::names::action_for_enum_name(n).expect(n);
    let home = |n| {
        pyreal_input::presentation::rows_of(named(n))
            .next()
            .expect("a row")
            .input_map()
    };
    let input = c.shell.shared.input.as_mut().expect("input");
    let template = input.manager.keymap.clone();
    let key =
        |scan, meta| pyreal_input::scheme::keyboard_key(&template, scan, meta).expect("a key");
    // The layout's Shift is the key map's own: the left Shift key's bit.
    let left_shift =
        pyreal_input::spec::ControlCode::new(0, pyreal_input::spec::SubControlIndex::None, 0x2A);
    assert_eq!(template.meta_mode_from_key(left_shift), SHIFT);
    // The left arrow freed in the movement keys, as a Restore Defaults left it, and Shift+Tab
    // and Shift+F given with the bottom bit an earlier layout took for Shift.
    let mut saved = input.horizon_defaults();
    for section in &mut saved.sections {
        for scan in [0x0F, 0x21] {
            section.unbind_by_key(&key(scan, SHIFT));
        }
    }
    saved
        .create_input_map(home("MovementTurnLeft"))
        .add_mapping(key(0xCB, 0), DO_NOTHING);
    saved
        .create_input_map(home("SelectionPreviousMonster"))
        .add_mapping(key(0x0F, 1), named("SelectionPreviousMonster"));
    saved
        .create_input_map(home("SelectionPickUp"))
        .add_mapping(key(0x21, 1), DO_NOTHING);
    saved
        .create_input_map(home("SelectionPickUp"))
        .add_mapping(key(0x21, SHIFT), named("SelectionPickUp"));
    c.finish();
    std::fs::write(state.join(HORIZON_KEYMAP_FILE), saved.to_keymap_text()).expect("written");
    // The client started next reads it.
    let mut c = Client::new(&state);
    let does = |c: &Client, k: &pyreal_input::ControlChord, n| {
        c.shell
            .shared
            .input
            .as_ref()
            .expect("input")
            .keys_for_action(named(n), home(n))
            .iter()
            .any(|x| x.is_exactly_equal(k))
    };
    assert!(does(&c, &key(0x0F, SHIFT), "SelectionPreviousMonster"));
    assert!(does(&c, &key(0x21, SHIFT), "SelectionPickUp"));
    assert!(!does(&c, &key(0x0F, 1), "SelectionPreviousMonster"));
    // The left arrow, held, turns the camera.
    c.shell.queue_window_event(HostEvent::KeyboardInput {
        key: pyreal_input::keys::Key::new(0x25, 0xE04B),
        pressed: true,
        text: None,
    });
    c.frame();
    assert!(c.app.input.look_left, "the left arrow turns the camera");
    c.shell.queue_window_event(HostEvent::KeyboardInput {
        key: pyreal_input::keys::Key::new(0x25, 0xE04B),
        pressed: false,
        text: None,
    });
    c.frame();
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_layout_gives_b_and_l_their_windows_and_ctrl_tab_the_radar_and_a_saved_map_takes_them(
) {
    use crate::input::horizon_scheme::{bring_up_to_date, drop_inherited, CTRL, SHIFT};
    let state = std::env::temp_dir().join(format!("pyreal-horizon-bltab-{}", std::process::id()));
    let mut c = Client::new(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    let shipped_maps = input.manager.shipped_maps.clone().expect("shipped");
    let shipped = [&shipped_maps.0, &shipped_maps.1];
    let template = input.manager.keymap.clone();
    let defaults = input.horizon_defaults();
    let does =
        |map: &pyreal_input::MasterInputMap, scan, meta| bindings_of(map, &template, scan, meta);
    assert_eq!(does(&defaults, 0x30, 0), ["ToggleInventoryPanel"], "B");
    assert_eq!(does(&defaults, 0x26, 0), ["ToggleJournalPanel"], "L");
    assert_eq!(
        does(&defaults, 0x0F, CTRL),
        ["SelectionNextCompassItem"],
        "Ctrl+Tab"
    );
    assert_eq!(
        does(&defaults, 0x0F, CTRL | SHIFT),
        ["SelectionPreviousCompassItem"],
        "Ctrl+Shift+Tab"
    );
    assert_eq!(does(&defaults, 0x0F, 0), ["SelectionNextMonster"], "Tab");
    assert_eq!(
        does(&defaults, 0x0F, SHIFT),
        ["SelectionPreviousMonster"],
        "Shift+Tab"
    );
    // Saved before the layout gave these keys, with the player's own L on the map.
    let key =
        |scan, meta| pyreal_input::scheme::keyboard_key(&template, scan, meta).expect("a key");
    let mut saved = defaults.clone();
    for (scan, meta) in [(0x30, 0), (0x26, 0), (0x0F, CTRL), (0x0F, CTRL | SHIFT)] {
        for section in &mut saved.sections {
            section.unbind_by_key(&key(scan, meta));
        }
    }
    let map = pyreal_client_contract::actions::names::action_for_enum_name("ToggleMapPanel")
        .expect("an action");
    saved
        .create_input_map(pyreal_input::InputMapId(0x1000_0009))
        .add_mapping(key(0x26, 0), map);
    let mut loaded = pyreal_input::InputManager::load_over_defaults(
        Some(&saved.to_keymap_text()),
        &[&defaults],
        Some(&input.manager.action_map),
    );
    bring_up_to_date(&mut loaded, &template, &shipped, &defaults);
    drop_inherited(&mut loaded, &shipped, &defaults);
    assert_eq!(does(&loaded, 0x30, 0), ["ToggleInventoryPanel"], "B, saved");
    assert_eq!(
        does(&loaded, 0x26, 0),
        ["ToggleMapPanel"],
        "the player's L stays"
    );
    assert_eq!(
        does(&loaded, 0x0F, CTRL),
        ["SelectionNextCompassItem"],
        "Ctrl+Tab, saved"
    );
    assert_eq!(
        does(&loaded, 0x0F, CTRL | SHIFT),
        ["SelectionPreviousCompassItem"],
        "Ctrl+Shift+Tab, saved"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn in_the_horizon_interface_tab_with_each_of_its_modifiers_does_only_its_own_action() {
    use pyreal_input::fire::ControlType;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-tabs-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    let input = c.shell.shared.input.as_mut().expect("input");
    let control = |input: &crate::input::InputShell, scan| {
        pyreal_input::scheme::keyboard_key(&input.manager.keymap, scan, 0)
            .expect("a key")
            .control
    };
    let mut time = 1000_u32;
    let mut press = |input: &mut crate::input::InputShell, scans: &[u16]| -> Vec<String> {
        let _ = input.manager.take_events();
        for scan in scans {
            time += 300;
            let cs = control(input, *scan);
            input
                .manager
                .fire_input_event(cs, ControlType::Button, 0x80, time);
        }
        let fired: Vec<String> = input
            .manager
            .take_events()
            .iter()
            .filter(|e| e.start)
            .map(|e| pyreal_client_contract::actions::names::enum_name_for_action(e.action))
            .collect();
        for scan in scans.iter().rev() {
            time += 300;
            let cs = control(input, *scan);
            input
                .manager
                .fire_input_event(cs, ControlType::Button, 0, time);
        }
        let _ = input.manager.take_events();
        fired
    };
    assert_eq!(press(input, &[0x0F]), ["SelectionNextMonster"], "Tab");
    // Shift itself walks while it is held.
    assert_eq!(
        press(input, &[0x2A, 0x0F]),
        ["MovementWalkMode", "SelectionPreviousMonster"],
        "Shift+Tab"
    );
    assert_eq!(
        press(input, &[0x1D, 0x0F]),
        ["SelectionNextCompassItem"],
        "Ctrl+Tab"
    );
    // Shift pressed with Ctrl held is part of the Ctrl chord and does not walk.
    assert_eq!(
        press(input, &[0x1D, 0x2A, 0x0F]),
        ["SelectionPreviousCompassItem"],
        "Ctrl+Shift+Tab"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// The actions `scans` start, pressed in order and let go in reverse, by name in the order fired.
fn fired_by(input: &mut crate::input::InputShell, scans: &[u16], time: &mut u32) -> Vec<String> {
    use pyreal_input::fire::ControlType;
    let control = |input: &crate::input::InputShell, scan| {
        pyreal_input::scheme::keyboard_key(&input.manager.keymap, scan, 0)
            .expect("a key")
            .control
    };
    let _ = input.manager.take_events();
    for scan in scans {
        *time += 300;
        let cs = control(input, *scan);
        input
            .manager
            .fire_input_event(cs, ControlType::Button, 0x80, *time);
    }
    let fired = input
        .manager
        .take_events()
        .iter()
        .filter(|e| e.start)
        .map(|e| pyreal_client_contract::actions::names::enum_name_for_action(e.action))
        .collect();
    for scan in scans.iter().rev() {
        *time += 300;
        let cs = control(input, *scan);
        input
            .manager
            .fire_input_event(cs, ControlType::Button, 0, *time);
    }
    let _ = input.manager.take_events();
    fired
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn in_the_modern_layout_shift_walks_and_its_chords_still_do_their_own_actions() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-shift-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    let input = c.shell.shared.input.as_mut().expect("input");
    assert_eq!(
        input.horizon_layout(),
        pyreal_horizon::options::KeyLayout::Modern
    );
    let mut time = 1000_u32;
    let mut press = |scans: &[u16]| fired_by(input, scans, &mut time);
    let walk = "MovementWalkMode";
    assert_eq!(press(&[0x2A]), [walk], "Shift");
    assert_eq!(press(&[0x2A, 0x11]), [walk, "MovementForward"], "Shift+W");
    assert_eq!(press(&[0x2A, 0x39]), [walk, "MovementJump"], "Shift+Space");
    assert_eq!(press(&[0x2A, 0x21]), [walk, "SelectionPickUp"], "Shift+F");
    assert_eq!(
        press(&[0x2A, 0x0F]),
        [walk, "SelectionPreviousMonster"],
        "Shift+Tab"
    );
    assert_eq!(
        press(&[0x1D, 0x2A, 0x0F]),
        ["SelectionPreviousCompassItem"],
        "Ctrl+Shift+Tab"
    );
    assert_eq!(press(&[0x2A, 0x02]), [walk, "UseSpellSlot_25"], "Shift+1");
    assert_eq!(press(&[0x2A, 0x0D]), [walk, "UseSpellSlot_36"], "Shift+=");
    assert_eq!(
        press(&[0x38, 0x2A, 0x02]),
        ["UseSpellSlot_49"],
        "Alt+Shift+1"
    );
    assert_eq!(
        press(&[0x38, 0x2A, 0x0D]),
        ["UseSpellSlot_60"],
        "Alt+Shift+="
    );
    assert_eq!(
        press(&[0x1D, 0x2A, 0x1E]),
        ["ToggleAdminWindow"],
        "Ctrl+Shift+A"
    );
    assert_eq!(
        press(&[0x1D, 0x2A, 0x19]),
        ["TogglePerformancePanel"],
        "Ctrl+Shift+P"
    );
    // Shift+R runs on, as R does.
    assert_eq!(press(&[0x2A, 0x13]), [walk, "MovementRunLock"], "Shift+R");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn in_the_modern_layout_holding_shift_walks_and_letting_go_runs_again() {
    use pyreal_input::keys::Key;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-hold-{}", std::process::id()));
    let mut c = Client::new(&state);
    // Run as Default Movement on, as a new character has it.
    let _ = c.app.objects.world.player_system.options.set(
        pyreal_client_model::player::options::option::TOGGLE_RUN,
        true,
    );
    for _ in 0..2 {
        c.frame();
    }
    let key = |c: &mut Client, vk, scan, pressed| {
        c.shell.queue_window_event(HostEvent::KeyboardInput {
            key: Key::new(vk, scan),
            pressed,
            text: None,
        });
        c.frame();
        c.frame();
    };
    let (w, shift, space) = ((0x57, 0x11), (0xA0, 0x2A), (0x20, 0x39));
    // Moving forward, Shift pressed drops to a walk and let go runs again.
    key(&mut c, w.0, w.1, true);
    assert!(c.app.char_input.forward, "W moves");
    key(&mut c, shift.0, shift.1, true);
    assert!(
        c.app.char_input.forward && !c.app.char_input.run,
        "Shift walks"
    );
    key(&mut c, shift.0, shift.1, false);
    assert!(c.app.char_input.run, "let go, it runs");
    key(&mut c, w.0, w.1, false);
    // Shift held before W walks from the first step.
    key(&mut c, shift.0, shift.1, true);
    key(&mut c, w.0, w.1, true);
    assert!(
        c.app.char_input.forward && !c.app.char_input.run,
        "Shift+W walks"
    );
    // A jump with Shift held is a walking jump.
    key(&mut c, space.0, space.1, true);
    assert!(!c.app.char_input.run, "Shift+Space jumps walking");
    key(&mut c, space.0, space.1, false);
    key(&mut c, w.0, w.1, false);
    key(&mut c, shift.0, shift.1, false);
    assert!(c.app.char_input.run, "Shift let go, it runs");
    // The right Shift is the same key.
    key(&mut c, 0xA1, 0x36, true);
    assert!(!c.app.char_input.run, "the right Shift walks");
    key(&mut c, 0xA1, 0x36, false);
    assert!(c.app.char_input.run, "let go, it runs");
    // A pad's walk button switches at each press.
    c.app.ui_context().orbit_toggle_walk();
    c.frame();
    assert!(!c.app.char_input.run, "the pad's walk");
    c.app.ui_context().orbit_toggle_walk();
    c.frame();
    assert!(c.app.char_input.run, "pressed again, it runs");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_saved_modern_key_map_gains_shift_to_walk_loses_shift_r_and_keeps_the_player_s_own_shift() {
    use crate::input::horizon_scheme::{bring_up_to_date, drop_inherited, SHIFT};
    use pyreal_input::binding::DO_NOTHING;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-oldwalk-{}", std::process::id()));
    let mut c = Client::new(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    let shipped_maps = input.manager.shipped_maps.clone().expect("shipped");
    let shipped = [&shipped_maps.0, &shipped_maps.1];
    let template = input.manager.keymap.clone();
    let defaults = input.horizon_defaults();
    let named = |n| pyreal_client_contract::actions::names::action_for_enum_name(n).expect(n);
    let movement = pyreal_input::presentation::rows_of(named("MovementWalkMode"))
        .next()
        .expect("a row")
        .input_map();
    let key =
        |scan, meta| pyreal_input::scheme::keyboard_key(&template, scan, meta).expect("a key");
    // Saved by the earlier layout: Shift+R walks and Shift is not named.
    let earlier = |shift: Option<pyreal_input::ActionId>| {
        let mut saved = defaults.clone();
        for section in &mut saved.sections {
            section.unbind_by_key(&key(0x2A, 0));
        }
        saved
            .create_input_map(movement)
            .add_mapping(key(0x13, SHIFT), named("MovementWalkMode"));
        if let Some(action) = shift {
            saved
                .create_input_map(movement)
                .add_mapping(key(0x2A, 0), action);
        }
        let mut loaded = pyreal_input::InputManager::load_over_defaults(
            Some(&saved.to_keymap_text()),
            &[&defaults],
            Some(&input.manager.action_map),
        );
        bring_up_to_date(&mut loaded, &template, &shipped, &defaults);
        drop_inherited(&mut loaded, &shipped, &defaults);
        loaded
    };
    let loaded = earlier(None);
    assert_eq!(
        bindings_of(&loaded, &template, 0x2A, 0),
        ["MovementWalkMode"],
        "Shift walks"
    );
    assert!(
        bindings_of(&loaded, &template, 0x13, SHIFT).is_empty(),
        "Shift+R: {:?}",
        bindings_of(&loaded, &template, 0x13, SHIFT)
    );
    // A Shift the player bound or cleared stays as they left it.
    let loaded = earlier(Some(named("MovementJump")));
    assert_eq!(
        bindings_of(&loaded, &template, 0x2A, 0),
        ["MovementJump"],
        "the player's Shift"
    );
    let loaded = earlier(Some(DO_NOTHING));
    assert!(
        bindings_of(&loaded, &template, 0x2A, 0).is_empty(),
        "the player's cleared Shift: {:?}",
        bindings_of(&loaded, &template, 0x2A, 0)
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn in_the_horizon_interface_s_and_a_through_a_cast_step_by_the_camera_and_turn_by_the_character() {
    use pyreal_client_contract::actions::{movement as a, Action};
    use pyreal_client_runtime::orbit::MovementMode;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-slide-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    for movement in MovementMode::ALL {
        c.shell
            .horizon
            .ui
            .as_mut()
            .unwrap()
            .ui
            .options
            .orbit
            .movement = movement;
        c.frame();
        let input = |c: &Client| {
            let i = c.app.char_input;
            (i.forward, i.back, i.turn_left, i.step_left)
        };
        // Not casting: S and A run the way they point (camera-based) or back up and turn.
        c.app.inject_action(Action::begin(a::MOVE_BACKWARD));
        c.app.inject_action(Action::begin(a::TURN_LEFT));
        c.frame();
        assert!(
            !input(&c).3,
            "{movement:?}: not casting, A does not step: {:?}",
            input(&c)
        );
        c.app.inject_action(Action::end(a::TURN_LEFT));
        c.app.inject_action(Action::end(a::MOVE_BACKWARD));
        c.frame();
        // Casting: they back up and step left (camera-based) or turn left, as the original game's
        // do, and keep doing so after the cast while held.
        let turns = movement.by_character();
        let asked = (false, true, turns, !turns);
        c.app.objects.world.magic.casting = true;
        c.frame();
        c.app.inject_action(Action::begin(a::MOVE_BACKWARD));
        c.app.inject_action(Action::begin(a::TURN_LEFT));
        c.frame();
        assert_eq!(
            input(&c),
            asked,
            "{movement:?}: casting, back and a step or a turn left, and no run"
        );
        c.app.objects.world.magic.casting = false;
        c.frame();
        assert_eq!(
            input(&c),
            asked,
            "{movement:?}: the cast over, the keys held go on as they were"
        );
        c.app.inject_action(Action::end(a::TURN_LEFT));
        c.app.inject_action(Action::end(a::MOVE_BACKWARD));
        c.frame();
        assert_eq!(input(&c), (false, false, false, false), "{movement:?}");
        // Casting, S alone backs up.
        c.app.objects.world.magic.casting = true;
        c.frame();
        c.app.inject_action(Action::begin(a::MOVE_BACKWARD));
        c.frame();
        assert_eq!(
            input(&c),
            (false, true, false, false),
            "{movement:?}: S backs up"
        );
        c.app.inject_action(Action::end(a::MOVE_BACKWARD));
        c.app.objects.world.magic.casting = false;
        c.frame();
        c.frame();
    }
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// A frame hook that notes whether each of its frames saw the player move the character, and asks
/// once for the run lock when told to.
#[derive(Debug, Default)]
struct MovementWatch {
    seen: std::rc::Rc<std::cell::RefCell<Vec<bool>>>,
    run: std::rc::Rc<std::cell::Cell<bool>>,
}

impl pyreal_client_runtime::frame_hook::FrameHook for MovementWatch {
    fn step(&mut self, frame: &mut pyreal_client_runtime::frame_hook::HookFrame<'_>) {
        self.seen.borrow_mut().push(frame.player_input);
        if self.run.take() {
            frame.nav(pyreal_client_runtime::frame_hook::NavRequest::Autorun(true));
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// What a [`MovementWatch`] saw, and its switch for the run lock.
type Watched = (
    std::rc::Rc<std::cell::RefCell<Vec<bool>>>,
    std::rc::Rc<std::cell::Cell<bool>>,
);

impl Client {
    /// The Horizon interface shown on its game screen under `movement`, with a [`MovementWatch`]
    /// installed.
    fn horizon_with_watch(
        &mut self,
        movement: pyreal_client_runtime::orbit::MovementMode,
    ) -> Watched {
        self.shell
            .horizon
            .ui
            .as_mut()
            .unwrap()
            .ui
            .options
            .orbit
            .movement = movement;
        let watch = MovementWatch::default();
        let seen = std::rc::Rc::clone(&watch.seen);
        let run = std::rc::Rc::clone(&watch.run);
        self.app.install_frame_hook(Box::new(watch));
        self.frame();
        self.frame();
        seen.borrow_mut().clear();
        (seen, run)
    }
}

/// Under either of Horizon's movements, a pad's stick and both mouse buttons held are the player's
/// own movement: the frame hook hears of them as it hears of a movement key, and its own run lock
/// is not the player's.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_horizon_stick_and_mouse_run_are_the_players_own_movement_to_a_frame_hook() {
    use crate::platform::keys::MouseButton;
    use pyreal_client_runtime::orbit::MovementMode;
    for movement in MovementMode::ALL {
        let state = std::env::temp_dir().join(format!(
            "pyreal-horizon-watch-{movement:?}-{}",
            std::process::id()
        ));
        let mut c = Client::new(&state);
        let (seen, run) = c.horizon_with_watch(movement);
        c.app
            .ui_context()
            .orbit_sticks(Some((0.0, 1.0)), (0.0, 0.0));
        c.frame();
        c.frame();
        assert!(
            seen.borrow().iter().any(|s| *s),
            "{movement:?}: the stick pushed is the player's movement: {:?}",
            seen.borrow()
        );
        c.app.ui_context().orbit_sticks(None, (0.0, 0.0));
        c.frame();
        c.frame();
        seen.borrow_mut().clear();
        // The hook's own run lock is the client's steering, not the player's movement.
        run.set(true);
        for _ in 0..4 {
            c.frame();
        }
        assert!(
            c.app.char_input.auto_run,
            "{movement:?}: the run lock is on"
        );
        assert!(
            seen.borrow().iter().all(|s| !*s),
            "{movement:?}: the hook's own run lock is not the player's: {:?}",
            seen.borrow()
        );
        // Both mouse buttons held over the world.
        c.shell
            .queue_window_event(HostEvent::CursorMoved { x: 400.0, y: 250.0 });
        c.frame();
        seen.borrow_mut().clear();
        for button in [MouseButton::Left, MouseButton::Right] {
            c.shell.queue_window_event(HostEvent::MouseInput {
                button,
                pressed: true,
            });
            c.frame();
        }
        c.frame();
        assert!(
            seen.borrow().iter().any(|s| *s),
            "{movement:?}: both buttons held run the player: {:?}",
            seen.borrow()
        );
        c.finish();
        let _ = std::fs::remove_dir_all(&state);
    }
}

/// A journey's steering under Horizon is the game's own movement:
/// its turning key turns the player (camera-based movement would make it a run to the side), its
/// forward key runs the way the player faces, and neither is the player's own movement.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_journeys_steering_under_horizon_is_the_games_own_movement() {
    use pyreal_client_contract::actions::{movement as a, Action};
    use pyreal_client_runtime::orbit::MovementMode;
    for movement in MovementMode::ALL {
        let state = std::env::temp_dir().join(format!(
            "pyreal-horizon-steer2-{movement:?}-{}",
            std::process::id()
        ));
        let mut c = Client::new(&state);
        let (seen, _) = c.horizon_with_watch(movement);
        c.app.actions.steer(Action::begin(a::TURN_RIGHT));
        c.frame();
        let input = c.app.char_input;
        assert!(
            input.turn_right && !input.step_right && !input.forward,
            "{movement:?}: a turn, not a run or a step: {input:?}"
        );
        c.app.actions.steer(Action::end(a::TURN_RIGHT));
        c.app.actions.steer(Action::begin(a::MOVE_FORWARD));
        c.frame();
        assert!(c.app.char_input.forward && !c.app.char_input.turn_right);
        assert!(
            !c.app.orbit_keys.held.forward,
            "{movement:?}: not read as the player's key"
        );
        c.app.actions.steer(Action::end(a::MOVE_FORWARD));
        c.frame();
        c.frame();
        assert!(!c.app.char_input.forward);
        assert!(
            seen.borrow().iter().all(|s| !*s),
            "{movement:?}: the journey's keys are not the player's: {:?}",
            seen.borrow()
        );
        c.finish();
        let _ = std::fs::remove_dir_all(&state);
    }
}

/// The client with the Horizon interface at its game screen in the Classic key layout.
fn classic(state: &std::path::Path) -> Client {
    Client::with(
        state,
        pyreal_horizon::options::HorizonOptions {
            key_layout: Some(pyreal_horizon::options::KeyLayout::Classic),
            ..pyreal_horizon::options::HorizonOptions::default()
        },
    )
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_classic_layout_binds_the_original_game_s_keys_and_the_interface_s_own_on_free_ones() {
    use crate::input::horizon_scheme::{CTRL, SHIFT};
    const ALT: u32 = 0x2000_0000;
    let state = std::env::temp_dir().join(format!("pyreal-classic-keys-{}", std::process::id()));
    let mut c = classic(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    assert_eq!(
        input.horizon_layout(),
        pyreal_horizon::options::KeyLayout::Classic
    );
    let live = input.manager.keymap.clone();
    let does = |scan, meta| bindings_of(&live, &live, scan, meta);
    // Movement as the original game: Z and C step sideways, X backs up, S stops, Q runs on.
    assert_eq!(does(0x2C, 0), ["MovementStrafeLeft"], "Z");
    assert_eq!(does(0x2E, 0), ["MovementStrafeRight"], "C");
    assert_eq!(does(0x2D, 0), ["MovementBackup"], "X");
    assert_eq!(does(0x1F, 0), ["MovementStop"], "S");
    assert_eq!(does(0x10, 0), ["MovementRunLock"], "Q");
    assert_eq!(does(0x2A, 0), ["MovementWalkMode"], "Shift");
    assert_eq!(does(0x1E, ALT), ["MovementStrafeLeft"], "Alt+A");
    assert!(does(0xC8, 0).contains(&"MovementForward".into()), "Up");
    // E examines, R uses, F picks up, K points.
    assert_eq!(does(0x12, 0), ["SelectionExamine"], "E");
    assert_eq!(does(0x13, 0), ["USE"], "R");
    assert_eq!(does(0x21, 0), ["SelectionPickUp"], "F");
    assert_eq!(does(0x25, 0), ["PointState"], "K");
    // The original windows' F-keys open the interface's windows; F1 is not the game's.
    assert_eq!(does(0x3E, 0), ["ToggleSocialPanel"], "F4");
    assert_eq!(does(0x41, 0), ["ToggleJournalPanel"], "F7");
    assert_eq!(does(0x42, 0), ["ToggleCharacterInfoPanel"], "F8");
    assert_eq!(does(0x44, 0), ["ToggleMapPanel"], "F10");
    assert_eq!(does(0x58, 0), ["ToggleInventoryPanel"], "F12");
    assert!(does(0x3B, 0).is_empty(), "F1: {:?}", does(0x3B, 0));
    assert_eq!(does(0x14, 0), ["SelectionSplitStack"], "T");
    assert_eq!(does(0x0F, 0), ["EnterChatMode"], "Tab");
    // `-` is the compass key, and the spell slot in a spell stance; Alt with the number row is
    // the spell bar's second row, and Ctrl+0 the tenth shortcut.
    assert_eq!(
        does(0x0C, 0),
        ["SelectionPreviousCompassItem", "UseSpellSlot_11"],
        "-"
    );
    assert_eq!(does(0x02, ALT), ["UseSpellSlot_13"], "Alt+1");
    assert_eq!(does(0x0B, CTRL), ["UseQuickSlot_10"], "Ctrl+0");
    // The interface's own keys, on keys the game left free.
    assert_eq!(does(0x2C, ALT), ["HideInterface"], "Alt+Z");
    assert_eq!(does(0x58, SHIFT), ["ToggleBugReport"], "Shift+F12");
    assert_eq!(does(0x13, CTRL), ["ToggleRynthSuite"], "Ctrl+R");
    assert_eq!(does(0x20, CTRL), ["ToggleDreamWeave"], "Ctrl+D");
    assert_eq!(does(0x58, CTRL), ["CaptureScreenshot"], "Ctrl+F12");
    assert_eq!(does(0x25, CTRL), ["MarkKeep"], "Ctrl+K");
    assert_eq!(does(0x2F, 0), ["LookAtFront"], "V");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn in_the_classic_layout_minus_casts_in_a_spell_stance_and_steps_the_compass_otherwise() {
    use pyreal_input::fire::ControlType;
    let state = std::env::temp_dir().join(format!("pyreal-classic-minus-{}", std::process::id()));
    let mut c = classic(&state);
    for _ in 0..2 {
        c.frame();
    }
    let input = c.shell.shared.input.as_mut().expect("input");
    let mut time = 1000_u32;
    let mut press = |input: &mut crate::input::InputShell, scan| -> Vec<String> {
        let cs = pyreal_input::scheme::keyboard_key(&input.manager.keymap, scan, 0)
            .expect("a key")
            .control;
        let _ = input.manager.take_events();
        time += 300;
        input
            .manager
            .fire_input_event(cs, ControlType::Button, 0x80, time);
        let fired = input
            .manager
            .take_events()
            .iter()
            .filter(|e| e.start)
            .map(|e| pyreal_client_contract::actions::names::enum_name_for_action(e.action))
            .collect();
        time += 300;
        input
            .manager
            .fire_input_event(cs, ControlType::Button, 0, time);
        let _ = input.manager.take_events();
        fired
    };
    assert_eq!(press(input, 0x0C), ["SelectionPreviousCompassItem"]);
    input.set_combat_input_maps(pyreal_input::combat::mode::MAGIC);
    assert_eq!(press(input, 0x0C), ["UseSpellSlot_11"]);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// The key bound to Jump in the movement map, and whether `key` is one of its keys now.
fn jumps_on(input: &crate::input::InputShell, key: &pyreal_input::ControlChord) -> bool {
    let jump =
        pyreal_client_contract::actions::names::action_for_enum_name("MovementJump").unwrap();
    let map = pyreal_input::presentation::rows_of(jump)
        .next()
        .unwrap()
        .input_map();
    input
        .keys_for_action(jump, map)
        .iter()
        .any(|k| k.is_exactly_equal(key))
}

/// Put Jump on Y as the key page would, and keep the file.
fn jump_on_y(input: &mut crate::input::InputShell) -> pyreal_input::ControlChord {
    let jump =
        pyreal_client_contract::actions::names::action_for_enum_name("MovementJump").unwrap();
    let map = pyreal_input::presentation::rows_of(jump)
        .next()
        .unwrap()
        .input_map();
    let y = pyreal_input::scheme::keyboard_key(&input.manager.keymap, 0x15, 0).unwrap();
    assert!(input.set_binding(map, jump, None, y));
    input.save_active_keymap();
    assert_eq!(input.take_unsaved_keys_notice(), None, "saved");
    y
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn using_a_layout_s_defaults_sets_every_key_to_that_layout_s() {
    use pyreal_horizon::options::KeyLayout;
    use pyreal_horizon::ui::game::KeyRequest;
    let state = std::env::temp_dir().join(format!("pyreal-key-layouts-{}", std::process::id()));
    std::fs::create_dir_all(&state).unwrap();
    let mut c = Client::new(&state);
    let y = jump_on_y(c.shell.shared.input.as_mut().expect("input"));
    // The page's answer to Use Classic Defaults: the layout, then every row to its defaults.
    let answer = |c: &mut Client, layout| {
        let ui = c.shell.horizon.ui.as_mut().unwrap();
        ui.ui.options.key_layout = Some(layout);
        ui.key_requests.push(KeyRequest::RestoreDefaults);
        c.frame();
    };
    answer(&mut c, KeyLayout::Classic);
    let input = c.shell.shared.input.as_ref().expect("input");
    assert_eq!(input.horizon_layout(), KeyLayout::Classic);
    let live = input.manager.keymap.clone();
    assert_eq!(bindings_of(&live, &live, 0x15, 0), ["Ready"], "Y stands");
    assert_eq!(bindings_of(&live, &live, 0x2C, 0), ["MovementStrafeLeft"]);
    let saved =
        std::fs::read_to_string(state.join(crate::input::horizon_scheme::HORIZON_KEYMAP_FILE))
            .expect("the key map is kept");
    assert!(saved.contains("MovementStrafeLeft [ \"\" [ 0 DIK_Z ] ]"));
    // Use Modern Defaults: Modern's keys, the player's Y gone.
    answer(&mut c, KeyLayout::Modern);
    let input = c.shell.shared.input.as_ref().expect("input");
    assert_eq!(input.horizon_layout(), KeyLayout::Modern);
    assert!(!jumps_on(input, &y));
    let live = input.manager.keymap.clone();
    assert!(bindings_of(&live, &live, 0x2C, 0).is_empty(), "Z");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// A key the player changes on the key page while the key map cannot be written works for this
/// run, and the chat says once that it cannot be saved, naming the key map: again only when the
/// file has been written since. A file that is not read-only but cannot be written is told too.
/// Behaviour: keymap.storage.a-key-map-that-cannot-be-written-is-told-once-by-its-name
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_key_that_cannot_be_saved_is_told_once_by_the_name_of_its_key_map() {
    use pyreal_horizon::ui::game::KeyRequest;
    let state = std::env::temp_dir().join(format!("pyreal-unsaved-keys-{}", std::process::id()));
    std::fs::create_dir_all(&state).expect("the settings folder");
    let mut c = Client::new(&state);
    let path = state.join(crate::input::horizon_scheme::HORIZON_KEYMAP_FILE);
    let action =
        pyreal_client_contract::actions::names::action_for_enum_name("UseQuickSlot_1").unwrap();
    let map = pyreal_input::presentation::rows_of(action)
        .next()
        .expect("a row")
        .map;
    let mut told: Vec<String> = Vec::new();
    let mut change = |c: &mut Client, request| {
        c.shell
            .horizon
            .ui
            .as_mut()
            .unwrap()
            .key_requests
            .push(request);
        for _ in 0..3 {
            c.frame();
            let said = c.app.objects.world.scroll.pending();
            told.extend(
                said.iter()
                    .map(|l| l.body.clone())
                    .filter(|b| b.starts_with("Your keys can't be saved")),
            );
        }
        told.dedup();
        std::mem::take(&mut told)
    };
    let clear = || KeyRequest::Clear {
        map: map.0,
        action: action.0,
        slot: 0,
    };
    let name = crate::input::horizon_scheme::HORIZON_KEYMAP_FILE;
    let read_only = format!("Your keys can't be saved: the key map {name} is read-only.");
    let set_read_only = |on: bool| {
        let mut flags = std::fs::metadata(&path).expect("its flags").permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        flags.set_readonly(on);
        std::fs::set_permissions(&path, flags).expect("its flags set");
    };

    assert!(
        change(&mut c, KeyRequest::RestoreDefaults).is_empty(),
        "the key map was saved"
    );
    let saved = std::fs::read(&path).expect("the key map");

    set_read_only(true);
    let keys = |c: &Client| {
        let input = c.shell.shared.input.as_ref().expect("the input");
        input.keys_for_action(action, map).len()
    };
    let before = keys(&c);
    let first = change(&mut c, clear());
    assert_eq!(keys(&c), before - 1, "the change works for this run");
    let mut more = change(&mut c, KeyRequest::RestoreDefaults);
    more.extend(change(&mut c, clear()));
    let left = std::fs::read(&path).expect("the key map");
    set_read_only(false);
    assert_eq!(first, [read_only.as_str()]);
    assert!(more.is_empty(), "once, not for every key: {more:?}");
    assert_eq!(left, saved, "the file is as it was");

    let written = change(&mut c, KeyRequest::RestoreDefaults);
    assert!(written.is_empty(), "nothing to say of a key that was saved");
    set_read_only(true);
    let again = change(&mut c, clear());
    set_read_only(false);
    assert_eq!(
        again,
        [read_only.as_str()],
        "told again when it fails again"
    );

    change(&mut c, KeyRequest::RestoreDefaults);
    std::fs::remove_dir_all(&state).expect("the settings folder goes");
    assert_eq!(
        change(&mut c, clear()),
        [format!(
            "Your keys can't be saved: the key map {name} can't be written."
        )]
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Keypad Enter opens the map view in both layouts, and for a player whose key map was saved before
/// it did.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn keypad_enter_is_the_map_view_in_both_layouts_and_over_an_older_saved_key_map() {
    use pyreal_horizon::options::{HorizonOptions, KeyLayout};
    for layout in [KeyLayout::Modern, KeyLayout::Classic] {
        let state = std::env::temp_dir().join(format!("pyreal-map-key-{}", std::process::id()));
        // The layout is in the settings file, as a change of layout puts its own keys back.
        std::fs::create_dir_all(&state).unwrap();
        let options = HorizonOptions {
            key_layout: Some(layout),
            ..HorizonOptions::default()
        };
        std::fs::write(
            state.join(pyreal_horizon::options::FILE_NAME),
            options.to_text(),
        )
        .unwrap();
        let start = || Client::with(&state, options.clone());
        let mut c = start();
        assert!(key_does(&c, 0x9C, "CameraViewMapMode"), "{layout:?}");
        assert!(key_does(&c, 0x52, "CameraViewDefault"), "{layout:?}");
        let input = c.shell.shared.input.as_mut().expect("input");
        assert!(input.save_horizon_keymap().unwrap());
        c.finish();
        let file = state.join(crate::input::horizon_scheme::HORIZON_KEYMAP_FILE);
        let saved = std::fs::read_to_string(&file).unwrap();
        let older: Vec<&str> = saved
            .lines()
            .filter(|l| !l.contains("CameraViewMapMode"))
            .collect();
        assert!(older.len() < saved.lines().count(), "it was saved");
        std::fs::write(&file, older.join("\n")).unwrap();
        let c = start();
        assert!(key_does(&c, 0x9C, "CameraViewMapMode"), "{layout:?}, older");
        c.finish();
        let _ = std::fs::remove_dir_all(&state);
    }
}

/// A player who gave keypad Enter something of their own keeps it there, and off the map view.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_player_s_own_keypad_enter_is_not_taken_by_the_map_view() {
    use pyreal_horizon::options::{HorizonOptions, KeyLayout};
    let named = |n| pyreal_client_contract::actions::names::action_for_enum_name(n).expect(n);
    for layout in [KeyLayout::Modern, KeyLayout::Classic] {
        let state = std::env::temp_dir().join(format!("pyreal-map-own-{}", std::process::id()));
        // The layout is in the settings file, as a change of layout puts its own keys back.
        std::fs::create_dir_all(&state).unwrap();
        let options = HorizonOptions {
            key_layout: Some(layout),
            ..HorizonOptions::default()
        };
        std::fs::write(
            state.join(pyreal_horizon::options::FILE_NAME),
            options.to_text(),
        )
        .unwrap();
        let start = || Client::with(&state, options.clone());
        let mut c = start();
        let input = c.shell.shared.input.as_mut().expect("input");
        assert!(input.save_horizon_keymap().unwrap());
        c.finish();
        let file = state.join(crate::input::horizon_scheme::HORIZON_KEYMAP_FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        let mut saved = pyreal_input::keymap::MasterInputMap::from_keymap_text(&text).unwrap();
        let key = pyreal_input::scheme::keyboard_key(&saved, 0x9C, 0).expect("a key");
        for section in &mut saved.sections {
            section.unbind_by_key(&key);
        }
        let home = pyreal_input::presentation::rows_of(named("USE"))
            .next()
            .expect("a row")
            .input_map();
        saved.create_input_map(home).add_mapping(key, named("USE"));
        std::fs::write(&file, saved.to_keymap_text()).unwrap();
        let c = start();
        assert!(key_does(&c, 0x9C, "USE"), "{layout:?}");
        assert!(!key_does(&c, 0x9C, "CameraViewMapMode"), "{layout:?}");
        c.finish();
        let _ = std::fs::remove_dir_all(&state);
    }
}

/// Keypad Enter sends the chat line as Enter does, without opening the map view.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn keypad_enter_sends_a_chat_line_and_opens_the_map_view_only_with_the_line_shut() {
    let state = std::env::temp_dir().join(format!("pyreal-map-chat-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    // The actions a press of `scan` sends on to the game.
    let sent = |c: &mut Client, scan| {
        let before = c.app.actions.stats().submitted;
        tap(c, 0x0D, scan, None);
        c.app.actions.stats().submitted - before
    };
    for scan in [0x1C, 0x9C] {
        tap(&mut c, 0x0D, 0x1C, None);
        tap(&mut c, 0x48, 0x23, Some("h"));
        assert_eq!(chat_line(&c), (true, true));
        assert_eq!(sent(&mut c, scan), 0, "{scan:#x} only sends the line");
        assert_eq!(chat_line(&c), (false, false), "{scan:#x} sends it");
    }
    assert!(sent(&mut c, 0x9C) > 0, "with the line shut it goes on");
    assert_eq!(chat_line(&c), (false, false), "and opens no line");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_classic_player_s_own_keys_are_read_back_at_the_next_start() {
    let state = std::env::temp_dir().join(format!("pyreal-classic-again-{}", std::process::id()));
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join(pyreal_horizon::options::FILE_NAME),
        "key-layout=classic\n",
    )
    .unwrap();
    let mut c = classic(&state);
    let y = jump_on_y(c.shell.shared.input.as_mut().expect("input"));
    c.finish();
    let c = classic(&state);
    let input = c.shell.shared.input.as_ref().expect("input");
    assert_eq!(
        input.horizon_layout(),
        pyreal_horizon::options::KeyLayout::Classic
    );
    assert!(jumps_on(input, &y), "Y still jumps");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_modern_layout_keeps_alt_z_shift_f12_ctrl_r_and_ctrl_d() {
    use crate::input::horizon_scheme::{CTRL, SHIFT};
    let state = std::env::temp_dir().join(format!("pyreal-modern-own-{}", std::process::id()));
    let mut c = Client::new(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    let live = input.manager.keymap.clone();
    assert_eq!(
        bindings_of(&live, &live, 0x2C, 0x2000_0000),
        ["HideInterface"]
    );
    assert_eq!(bindings_of(&live, &live, 0x58, SHIFT), ["ToggleBugReport"]);
    assert_eq!(bindings_of(&live, &live, 0x13, CTRL), ["ToggleRynthSuite"]);
    assert_eq!(
        bindings_of(&live, &live, 0x13, 0),
        ["MovementRunLock"],
        "R alone"
    );
    assert_eq!(bindings_of(&live, &live, 0x20, CTRL), ["ToggleDreamWeave"]);
    assert_eq!(
        bindings_of(&live, &live, 0x20, 0),
        ["MovementTurnRight"],
        "D alone"
    );
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// A colour scheme chosen while the interface is up is drawn from the next frame: its art is
/// read again in the scheme's colours and its text takes them, and choosing Horizon again draws
/// the art as made.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_colour_scheme_chosen_while_playing_is_drawn_from_the_next_frame() {
    use pyreal_horizon::ui::scheme::ColourScheme;
    let state = std::env::temp_dir().join(format!("pyreal-horizon-scheme-{}", std::process::id()));
    let mut c = Client::before_the_world(&state);
    let ui = c.shell.horizon.ui.as_mut().expect("brought up");
    assert!(ui.ui.art.scheme().is_none());
    ui.ui.options.colour_scheme = ColourScheme::EmpyreanBlue;
    c.frame();
    let ui = &c.shell.horizon.ui.as_ref().expect("up").ui;
    assert_eq!(
        ui.art.scheme(),
        ColourScheme::EmpyreanBlue.scheme().as_ref()
    );
    assert!(
        ui.art.has_piece("window.tl"),
        "its own pieces are still behind it"
    );
    assert_eq!(
        ui.colours.heading(),
        ColourScheme::EmpyreanBlue.colours().heading()
    );
    c.shell
        .horizon
        .ui
        .as_mut()
        .expect("up")
        .ui
        .options
        .colour_scheme = ColourScheme::Horizon;
    c.frame();
    assert!(c
        .shell
        .horizon
        .ui
        .as_ref()
        .expect("up")
        .ui
        .art
        .scheme()
        .is_none());
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn with_inverted_camera_keys_the_modern_arrows_and_both_keypads_turn_the_other_ways() {
    let state = std::env::temp_dir().join(format!("pyreal-inverted-keys-{}", std::process::id()));
    let inverted = |layout| pyreal_horizon::options::HorizonOptions {
        key_layout: Some(layout),
        inverted_camera_keys: true,
        ..pyreal_horizon::options::HorizonOptions::default()
    };
    let c = Client::with(&state, inverted(pyreal_horizon::options::KeyLayout::Modern));
    assert!(key_does(&c, 0xCB, "CameraRotateRight"), "left arrow");
    assert!(key_does(&c, 0xCD, "CameraRotateLeft"), "right arrow");
    assert!(key_does(&c, 0xC8, "CameraRotateDown"), "up arrow");
    assert!(key_does(&c, 0xD0, "CameraRotateUp"), "down arrow");
    assert!(key_does(&c, 0x4B, "CameraRotateRight"), "keypad 4");
    assert!(key_does(&c, 0x4D, "CameraRotateLeft"), "keypad 6");
    assert!(key_does(&c, 0x48, "CameraRotateDown"), "keypad 8");
    assert!(key_does(&c, 0x50, "CameraRotateUp"), "keypad 2");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
    let c = Client::with(
        &state,
        inverted(pyreal_horizon::options::KeyLayout::Classic),
    );
    let input = c.shell.shared.input.as_ref().expect("input");
    let live = input.manager.keymap.clone();
    let does = |scan| bindings_of(&live, &live, scan, 0);
    assert_eq!(does(0x4B), ["CameraRotateRight"], "keypad 4");
    assert_eq!(does(0x4D), ["CameraRotateLeft"], "keypad 6");
    assert_eq!(does(0x48), ["CameraRotateDown"], "keypad 8");
    assert_eq!(does(0x50), ["CameraRotateUp"], "keypad 2");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Press or let go of the key at `scan`.
fn hold(c: &mut Client, scan: u16, pressed: bool) {
    c.shell.queue_window_event(HostEvent::KeyboardInput {
        key: pyreal_input::keys::Key::new(0, scan),
        pressed,
        text: None,
    });
    c.frame();
}

/// The ways the look keys turn and tilt the view while `scan` is held: left, right, up, down.
fn looks_while_held(c: &mut Client, scan: u16) -> [bool; 4] {
    let looks = |c: &Client| {
        let i = c.app.input;
        [i.look_left, i.look_right, i.look_up, i.look_down]
    };
    hold(c, scan, true);
    let held = looks(c);
    hold(c, scan, false);
    assert_eq!(looks(c), [false; 4], "{scan:#x} let go");
    held
}

/// The original game's 4 moved the camera left, so the view turned right, and its 8 raised it, so
/// the view tilted down ([`crate::input::horizon_scheme::moves_the_camera`]).
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_classic_keypad_moves_the_camera_as_the_original_game_did_under_each_movement() {
    use pyreal_client_runtime::orbit::MovementMode;
    use pyreal_horizon::options::{HorizonOptions, KeyLayout};
    const LEFT: [bool; 4] = [true, false, false, false];
    const RIGHT: [bool; 4] = [false, true, false, false];
    const UP: [bool; 4] = [false, false, true, false];
    const DOWN: [bool; 4] = [false, false, false, true];
    let state = std::env::temp_dir().join(format!("pyreal-keypad-ways-{}", std::process::id()));
    let start = |layout, movement, inverted| {
        let mut options = HorizonOptions {
            key_layout: Some(layout),
            inverted_camera_keys: inverted,
            ..HorizonOptions::default()
        };
        options.orbit.movement = movement;
        Client::with(&state, options)
    };
    let keypad = [0x4B, 0x4D, 0x48, 0x50];
    for movement in MovementMode::ALL {
        for (inverted, ways) in [
            (false, [RIGHT, LEFT, DOWN, UP]),
            (true, [LEFT, RIGHT, UP, DOWN]),
        ] {
            let mut c = start(KeyLayout::Classic, movement, inverted);
            for (scan, way) in keypad.into_iter().zip(ways) {
                assert_eq!(
                    looks_while_held(&mut c, scan),
                    way,
                    "{scan:#x} under {movement:?}, inverted {inverted}"
                );
            }
            c.finish();
            let _ = std::fs::remove_dir_all(&state);
        }
    }
    // With keypad / held the arrows are the same camera keys and the pointer turns the camera; let
    // go, the arrows are the movement's again.
    let mut c = start(KeyLayout::Classic, MovementMode::Classic, false);
    for key in [0xB5, 0x3C] {
        hold(&mut c, key, true);
        assert!(c.app.mouse_look, "{key:#x}");
        assert_eq!(looks_while_held(&mut c, 0xCB), RIGHT, "and the left arrow");
        assert_eq!(looks_while_held(&mut c, 0xC8), DOWN, "and the up arrow");
        // A button let go meanwhile leaves the key holding the camera.
        c.app.ui_context().orbit_button(true, true);
        c.app.ui_context().orbit_button(true, false);
        assert!(c.app.mouse_look, "{key:#x}");
        hold(&mut c, key, false);
        assert!(!c.app.mouse_look, "{key:#x}");
        assert_eq!(looks_while_held(&mut c, 0xCB), [false; 4], "an arrow alone");
    }
    // A key held as the layout changes is let go.
    hold(&mut c, 0x4B, true);
    assert!(c.app.input.look_right);
    let options = &mut c.shell.horizon.ui.as_mut().expect("up").ui.options;
    options.key_layout = Some(KeyLayout::Modern);
    c.frame();
    c.frame();
    assert!(!c.app.input.look_right && !c.app.input.look_left);
    // Modern's arrows turn the view the way they point.
    assert_eq!(looks_while_held(&mut c, 0xCB), LEFT, "Modern's left arrow");
    assert_eq!(looks_while_held(&mut c, 0xC8), UP, "Modern's up arrow");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Classic's number pad has the original game's keys, and so has F2, the alternate camera's other.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_classic_number_pad_has_the_original_game_s_keys() {
    let state = std::env::temp_dir().join(format!("pyreal-keypad-names-{}", std::process::id()));
    let c = Client::with(
        &state,
        pyreal_horizon::options::HorizonOptions {
            key_layout: Some(pyreal_horizon::options::KeyLayout::Classic),
            ..pyreal_horizon::options::HorizonOptions::default()
        },
    );
    let input = c.shell.shared.input.as_ref().expect("input");
    let live = &input.manager.keymap;
    let maps = input.manager.shipped_maps.as_ref().expect("shipped");
    for (scan, original) in [
        (0x52, "CameraViewDefault"),
        (0x4F, ""),
        (0x50, "CameraRotateDown"),
        (0x51, ""),
        (0x4B, "CameraRotateLeft"),
        (0x4C, "CameraViewLookDown"),
        (0x4D, "CameraRotateRight"),
        (0x47, ""),
        (0x48, "CameraRotateUp"),
        (0x49, ""),
        (0x53, "CameraViewFirstPerson"),
        (0x9C, "CameraViewMapMode"),
        (0x4E, "CameraMoveAway"),
        (0x4A, "CameraMoveToward"),
        (0x37, "CaptureScreenshot"),
        (0xB5, "CameraActivateAlternateMode"),
        (0x3C, "CameraActivateAlternateMode"),
        (0x45, ""),
    ] {
        let named = if original.is_empty() {
            vec![]
        } else {
            vec![original]
        };
        let mut shipped = bindings_of(&maps.0, live, scan, 0);
        shipped.extend(bindings_of(&maps.1, live, scan, 0));
        assert_eq!(shipped, named, "{scan:#x} in the original game");
        assert_eq!(bindings_of(live, live, scan, 0), named, "{scan:#x}");
    }
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// A Classic key map saved before the interface had the floor view and the alternate camera takes
/// their keys, but not one the player has given something else.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn an_older_classic_key_map_takes_the_floor_view_and_the_alternate_camera_and_keeps_its_own_keys() {
    use crate::input::horizon_scheme::HORIZON_KEYMAP_FILE;
    let state = std::env::temp_dir().join(format!("pyreal-keypad-older-{}", std::process::id()));
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join(pyreal_horizon::options::FILE_NAME),
        "key-layout=classic\n",
    )
    .unwrap();
    let mut c = classic(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    assert!(input.save_horizon_keymap().unwrap());
    c.finish();
    // As an earlier Pyreal saved it, with jump on keypad 5.
    let file = state.join(HORIZON_KEYMAP_FILE);
    let text = std::fs::read_to_string(&file).unwrap();
    let mut saved = pyreal_input::keymap::MasterInputMap::from_keymap_text(&text).unwrap();
    let named = |n| pyreal_client_contract::actions::names::action_for_enum_name(n).expect(n);
    let (floor, alternate) = (
        named("CameraViewLookDown"),
        named("CameraActivateAlternateMode"),
    );
    for section in &mut saved.sections {
        let arrows = section.input_map_id == pyreal_input::ALTERNATE_CAMERA_MAP;
        section.retain(|_, a| !arrows && a != floor && a != alternate);
    }
    let five = pyreal_input::scheme::keyboard_key(&saved, 0x4C, 0).unwrap();
    let home = pyreal_input::presentation::rows_of(named("MovementJump"))
        .next()
        .unwrap()
        .input_map();
    saved
        .create_input_map(home)
        .add_mapping(five, named("MovementJump"));
    std::fs::write(&file, saved.to_keymap_text()).unwrap();
    let mut c = classic(&state);
    assert!(key_does(&c, 0xB5, "CameraActivateAlternateMode"));
    assert!(!key_does(&c, 0x4C, "CameraViewLookDown"));
    let input = c.shell.shared.input.as_ref().expect("input");
    assert!(jumps_on(input, &five));
    hold(&mut c, 0xB5, true);
    assert_eq!(
        looks_while_held(&mut c, 0xCB),
        [false, true, false, false],
        "/ and the left arrow"
    );
    hold(&mut c, 0xB5, false);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// A Classic player who had turned Inverted Camera Keys on for the original game's directions keeps
/// them with it off, whether or not the settings are saved, and a key of their own stays theirs.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn an_inverted_classic_player_keeps_the_original_s_directions_and_their_own_keys() {
    use pyreal_horizon::options::{HorizonOptions, KeyLayout};
    let state = std::env::temp_dir().join(format!("pyreal-keypad-keep-{}", std::process::id()));
    std::fs::create_dir_all(&state).unwrap();
    let options = |inverted, earlier| HorizonOptions {
        key_layout: Some(KeyLayout::Classic),
        inverted_camera_keys: inverted,
        earlier_classic_inversion: earlier,
        ..HorizonOptions::default()
    };
    // Their settings are in the file, as a change of layout puts its own keys back.
    std::fs::write(
        state.join(pyreal_horizon::options::FILE_NAME),
        options(true, false).to_text(),
    )
    .unwrap();
    // Their saved map: the inverted keypad, with jump on its 2.
    let mut c = Client::with(&state, options(true, false));
    let input = c.shell.shared.input.as_mut().expect("input");
    let jump =
        pyreal_client_contract::actions::names::action_for_enum_name("MovementJump").unwrap();
    let map = pyreal_input::presentation::rows_of(jump)
        .next()
        .unwrap()
        .input_map();
    let two = pyreal_input::scheme::keyboard_key(&input.manager.keymap, 0x50, 0).unwrap();
    assert!(input.set_binding(map, jump, None, two));
    assert!(key_does(&c, 0x4B, "CameraRotateRight"));
    let input = c.shell.shared.input.as_mut().expect("input");
    assert!(input.save_horizon_keymap().unwrap());
    c.finish();
    for start in 0..2 {
        let mut c = Client::with(&state, options(true, true));
        let ui = &c.shell.horizon.ui.as_ref().expect("up").ui;
        assert!(!ui.options.inverted_camera_keys, "start {start}");
        assert!(key_does(&c, 0x4B, "CameraRotateLeft"), "start {start}");
        assert_eq!(
            looks_while_held(&mut c, 0x4B),
            [false, true, false, false],
            "start {start}"
        );
        assert!(jumps_on(
            c.shell.shared.input.as_ref().expect("input"),
            &two
        ));
        c.finish();
    }
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn turning_inverted_camera_keys_on_turns_the_arrows_round_keeps_a_rebound_one_and_is_saved() {
    let state = std::env::temp_dir().join(format!("pyreal-invert-live-{}", std::process::id()));
    std::fs::create_dir_all(&state).unwrap();
    let mut c = Client::new(&state);
    let set = |c: &mut Client, on| {
        c.shell
            .horizon
            .ui
            .as_mut()
            .expect("up")
            .ui
            .options
            .inverted_camera_keys = on;
        c.frame();
    };
    // Jump on the down arrow, as the key page would.
    let down = {
        let input = c.shell.shared.input.as_mut().expect("input");
        let jump =
            pyreal_client_contract::actions::names::action_for_enum_name("MovementJump").unwrap();
        let map = pyreal_input::presentation::rows_of(jump)
            .next()
            .unwrap()
            .input_map();
        let down = pyreal_input::scheme::keyboard_key(&input.manager.keymap, 0xD0, 0).unwrap();
        assert!(input.set_binding(map, jump, None, down));
        down
    };
    set(&mut c, true);
    assert!(c
        .shell
        .shared
        .input
        .as_ref()
        .expect("input")
        .camera_keys_inverted());
    assert!(key_does(&c, 0xCB, "CameraRotateRight"), "left arrow");
    assert!(key_does(&c, 0xC8, "CameraRotateDown"), "up arrow");
    assert!(key_does(&c, 0x4B, "CameraRotateRight"), "keypad 4");
    assert!(key_does(&c, 0x50, "CameraRotateUp"), "keypad 2");
    assert!(!key_does(&c, 0xD0, "CameraRotateUp"), "the rebound arrow");
    assert!(jumps_on(
        c.shell.shared.input.as_ref().expect("input"),
        &down
    ));
    let saved =
        std::fs::read_to_string(state.join(crate::input::horizon_scheme::HORIZON_KEYMAP_FILE))
            .expect("the key map is kept");
    assert!(
        saved
            .lines()
            .any(|l| l.trim_start().starts_with("CameraRotateRight") && l.contains("DIK_LEFT")),
        "the left arrow turns right in the file"
    );
    // Off again: the arrows as they were.
    set(&mut c, false);
    assert!(key_does(&c, 0xCB, "CameraRotateLeft"), "left arrow");
    assert!(key_does(&c, 0xC8, "CameraRotateUp"), "up arrow");
    assert!(key_does(&c, 0x4B, "CameraRotateLeft"), "keypad 4");
    assert!(jumps_on(
        c.shell.shared.input.as_ref().expect("input"),
        &down
    ));
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Keyboard settings stay on this computer: no change to them is a request to the server or a
/// change to the settings saved there, and what the server holds about the keyboard is not read.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn no_keyboard_setting_goes_to_the_server_or_comes_from_it() {
    use pyreal_client_contract::{PlayerOption, UiRequest};
    use pyreal_client_model::Request;
    use pyreal_horizon::options::KeyLayout;
    use pyreal_horizon::ui::game::KeyRequest;
    use pyreal_protocol::property::{BaseProperty, BasePropertyValue, PackObjPropertyCollection};
    /// `UI_Keyboard_KeymapFilename`, retail's one text property about the keyboard.
    const KEYMAP_FILENAME: u32 = 0x1000_0020;
    let state = std::env::temp_dir().join(format!("pyreal-keys-local-{}", std::process::id()));
    std::fs::create_dir_all(&state).unwrap();
    let mut c = Client::new(&state);
    let keys = |c: &Client| {
        let input = c.shell.shared.input.as_ref().expect("input");
        (
            input.manager.keymap.to_keymap_text(),
            input.horizon_layout(),
        )
    };
    let before = keys(&c);
    let mut gameplay = PackObjPropertyCollection::default();
    gameplay.properties.entries.push((
        KEYMAP_FILENAME,
        BaseProperty {
            name: KEYMAP_FILENAME,
            value: Some(BasePropertyValue::String("dereth-modern.keymap".into())),
        },
    ));
    c.app
        .objects
        .world
        .player_system
        .apply_player_module(&pyreal_protocol::login::PlayerModule {
            gameplay_options: Some(gameplay),
            ..Default::default()
        });
    let module = c.app.objects.world.player_system.client_packed_module();
    assert!(module.is_some());

    /// A few frames, and every request the client made to the server in them.
    fn sent(c: &mut Client) -> Vec<Request> {
        let mut all = Vec::new();
        for _ in 0..3 {
            c.frame();
            all.extend(c.app.interaction.last_sent.iter().cloned());
        }
        all
    }
    assert!(sent(&mut c).is_empty(), "nothing goes on its own");
    assert!(keys(&c) == before, "the server's keyboard text is not read");

    type Change = fn(&mut Client);
    let changes: [(&str, Change); 7] = [
        ("a rebound key", |c| {
            jump_on_y(c.shell.shared.input.as_mut().expect("input"));
        }),
        ("the Classic layout", |c| {
            let ui = c.shell.horizon.ui.as_mut().expect("up");
            ui.ui.options.key_layout = Some(KeyLayout::Classic);
        }),
        ("the layout's defaults", |c| {
            let ui = c.shell.horizon.ui.as_mut().expect("up");
            ui.key_requests.push(KeyRequest::RestoreDefaults);
        }),
        ("the Modern layout", |c| {
            let ui = c.shell.horizon.ui.as_mut().expect("up");
            ui.ui.options.key_layout = Some(KeyLayout::Modern);
        }),
        ("Inverted Camera Keys", |c| {
            let ui = c.shell.horizon.ui.as_mut().expect("up");
            ui.ui.options.inverted_camera_keys = true;
        }),
        ("the mouse-turning keys", |c| {
            let ui = c.shell.horizon.ui.as_mut().expect("up");
            ui.key_requests.push(KeyRequest::MouseTurningKeys);
        }),
        ("a RynthSuite hotkey", |c| {
            let ui = c.shell.horizon.ui.as_mut().expect("up");
            ui.ui.windows.hotkeys.command("add F5 macro", None);
            assert_eq!(ui.ui.windows.hotkeys.bindings().len(), 1);
        }),
    ];
    for (what, change) in changes {
        change(&mut c);
        let went = sent(&mut c);
        assert!(went.is_empty(), "{what} sent {went:?}");
        let player = &c.app.objects.world.player_system;
        assert!(!player.is_dirty(), "{what} waits to be saved");
        assert_eq!(player.client_packed_module(), module, "{what}");
    }
    assert!(keys(&c) != before, "the changes were made");
    assert!(state
        .join(crate::input::horizon_scheme::HORIZON_KEYMAP_FILE)
        .is_file());
    assert!(state.join(pyreal_horizon::ui::hotkeys::FILE_NAME).is_file());

    // An option of the character's own does go, so the frames above would have shown a request.
    c.app.submit_requests(vec![UiRequest::SetPlayerOption(
        PlayerOption::IgnoreAllegianceRequests,
        true,
    )]);
    assert!(!sent(&mut c).is_empty(), "a shared option is sent");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Whether the Horizon chat line is open, and whether it has the keyboard.
fn chat_line(c: &Client) -> (bool, bool) {
    let ui = &c.shell.horizon.ui.as_ref().expect("up").ui;
    (ui.hud.log.typing(), ui.text_focus)
}

/// The left (`0`) or right button pressed at `from`, moved to `to` over a few frames and let go.
fn mouse_drag(c: &mut Client, right: bool, from: (f64, f64), to: (f64, f64)) {
    let button = if right {
        crate::platform::keys::MouseButton::Right
    } else {
        crate::platform::keys::MouseButton::Left
    };
    c.shell.queue_window_event(HostEvent::CursorMoved {
        x: from.0,
        y: from.1,
    });
    c.frame();
    c.shell.queue_window_event(HostEvent::MouseInput {
        button,
        pressed: true,
    });
    c.frame();
    for step in 1..=6 {
        let t = f64::from(step) / 6.0;
        c.shell.queue_window_event(HostEvent::CursorMoved {
            x: from.0 + (to.0 - from.0) * t,
            y: from.1 + (to.1 - from.1) * t,
        });
        c.shell.queue_window_event(HostEvent::PointerMotion {
            dx: (to.0 - from.0) / 6.0,
            dy: (to.1 - from.1) / 6.0,
        });
        c.frame();
    }
    c.shell.queue_window_event(HostEvent::MouseInput {
        button,
        pressed: false,
    });
    for _ in 0..3 {
        c.frame();
    }
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn enter_opens_the_horizon_chat_line_with_the_keyboard_every_time() {
    let state = std::env::temp_dir().join(format!("pyreal-horizon-enter-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    let enter = |c: &mut Client| tap(c, 0x0D, 0x1C, None);
    for round in 0..3 {
        enter(&mut c);
        assert_eq!(chat_line(&c), (true, true), "round {round}: Enter opens it");
        tap(&mut c, 0x48, 0x23, Some("h"));
        enter(&mut c);
        assert_eq!(chat_line(&c), (false, false), "round {round}: Enter sends");
    }
    // Escape shuts it, and Enter opens it again.
    enter(&mut c);
    tap(&mut c, 0x1B, 0x01, None);
    assert_eq!(chat_line(&c), (false, false), "Escape shuts it");
    enter(&mut c);
    assert_eq!(chat_line(&c), (true, true), "Enter after Escape");
    tap(&mut c, 0x1B, 0x01, None);
    // A click on the world, a camera turn with the right button and a drag with the left.
    c.shell
        .queue_window_event(HostEvent::CursorMoved { x: 400.0, y: 250.0 });
    c.frame();
    for pressed in [true, false] {
        c.shell.queue_window_event(HostEvent::MouseInput {
            button: crate::platform::keys::MouseButton::Left,
            pressed,
        });
        c.frame();
    }
    enter(&mut c);
    assert_eq!(
        chat_line(&c),
        (true, true),
        "Enter after a click on the world"
    );
    tap(&mut c, 0x1B, 0x01, None);
    mouse_drag(&mut c, true, (400.0, 250.0), (520.0, 300.0));
    enter(&mut c);
    assert_eq!(chat_line(&c), (true, true), "Enter after a camera turn");
    tap(&mut c, 0x1B, 0x01, None);
    mouse_drag(&mut c, false, (400.0, 250.0), (520.0, 300.0));
    enter(&mut c);
    assert_eq!(
        chat_line(&c),
        (true, true),
        "Enter after a drag on the world"
    );
    tap(&mut c, 0x1B, 0x01, None);
    // The line open, a quick click on the world lets it go, and Enter on the next frame.
    enter(&mut c);
    tap(&mut c, 0x48, 0x23, Some("h"));
    for pressed in [true, false] {
        c.shell.queue_window_event(HostEvent::MouseInput {
            button: crate::platform::keys::MouseButton::Left,
            pressed,
        });
    }
    c.frame();
    enter(&mut c);
    assert_eq!(chat_line(&c), (true, true), "Enter just after a click away");
    tap(&mut c, 0x1B, 0x01, None);
    // Enter held down over several frames, as the keyboard repeats it, opens the line once.
    for _ in 0..4 {
        c.shell.queue_window_event(HostEvent::KeyboardInput {
            key: pyreal_input::keys::Key::new(0x0D, 0x1C),
            pressed: true,
            text: None,
        });
        c.frame();
    }
    c.shell.queue_window_event(HostEvent::KeyboardInput {
        key: pyreal_input::keys::Key::new(0x0D, 0x1C),
        pressed: false,
        text: None,
    });
    c.frame();
    c.frame();
    assert_eq!(chat_line(&c), (true, true), "a held Enter");
    tap(&mut c, 0x1B, 0x01, None);
    enter(&mut c);
    assert_eq!(chat_line(&c), (true, true), "Enter after a held Enter");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Under the Horizon interface, selecting a thing on the ground that is no one's asks the server
/// nothing about it, and selecting a creature the player may attack asks for its health once, as
/// the final client's selection asks.
///
/// Behaviour: selection.query.what-the-client-asks-about-a-selected-thing-has-four-outcomes
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn under_horizon_a_thing_on_the_ground_is_not_asked_about_and_a_creature_is() {
    use pyreal_primitives::ObjectId;
    // `pyreal_rules::weenie`'s item types and bitfield bits, which this crate does not depend on.
    const CREATURE: u32 = 0x0000_0010;
    const MISC: u32 = 0x0000_0080;
    const PLAYER: u32 = 0x0000_0008;
    const ATTACKABLE: u32 = 0x0000_0010;
    let state =
        std::env::temp_dir().join(format!("pyreal-horizon-selection-{}", std::process::id()));
    let mut c = Client::new(&state);
    c.frame();
    let put = |c: &mut Client, id: u32, obj_type: u32, bits: u32| {
        let mut o = pyreal_client_model::weenie::Weenie::new(ObjectId(id));
        o.pwd = pyreal_protocol::types::PublicWeenieDesc {
            name: format!("subject {id:#x}"),
            obj_type,
            bitfield: bits,
            ..Default::default()
        };
        c.app.objects.world.tables.weenies.insert(ObjectId(id), o);
        ObjectId(id)
    };
    // The player, whom the attack rule reads, a lantern of no one's, and a drudge.
    let me = put(&mut c, 0x5000_0001, CREATURE, PLAYER);
    c.app.objects.world.player = Some(me);
    // The end of retail's rules, which ask a thing of no one's for nothing.
    c.app.objects.world.world_rules.selection_asks_any_mana = false;
    let lantern = put(&mut c, 0x7000_0005, MISC, 0);
    let drudge = put(&mut c, 0x7000_0001, CREATURE, ATTACKABLE);
    let select = |c: &mut Client, id: ObjectId| {
        let mut out = pyreal_client_model::RecordingSink::default();
        c.app
            .objects
            .world
            .set_selected_object(Some(id), false, &mut out);
        c.frame();
        c.frame();
    };
    let asked = |c: &Client| c.app.interaction.stats.vital_queries;
    let before = asked(&c);
    select(&mut c, lantern);
    assert_eq!(asked(&c), before, "the lantern is not asked about");
    select(&mut c, drudge);
    assert_eq!(
        asked(&c),
        before + 1,
        "the drudge is asked for its health, once"
    );
    c.frame();
    assert_eq!(asked(&c), before + 1, "and only once");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Settings as an existing Modern player's: the key map is read in Modern from the start.
fn modern_player(state: &std::path::Path) {
    std::fs::create_dir_all(state).unwrap();
    std::fs::write(
        state.join(pyreal_horizon::options::FILE_NAME),
        "key-layout=modern\n",
    )
    .unwrap();
}

/// Bind `name` to the key with `scan` and `meta` as the key page would, beside its other keys,
/// and keep the file.
fn bind_and_keep(
    input: &mut crate::input::InputShell,
    name: &str,
    scan: u16,
    meta: u32,
) -> pyreal_input::ControlChord {
    let action = pyreal_client_contract::actions::names::action_for_enum_name(name).unwrap();
    let map = pyreal_input::presentation::rows_of(action)
        .next()
        .unwrap()
        .input_map();
    let key = pyreal_input::scheme::keyboard_key(&input.manager.keymap, scan, meta).unwrap();
    assert!(input.set_binding(map, action, None, key), "{name}");
    input.save_active_keymap();
    assert_eq!(input.take_unsaved_keys_notice(), None, "saved");
    key
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_modern_player_s_own_keys_are_read_back_at_the_next_start_even_the_original_game_s() {
    let state = std::env::temp_dir().join(format!("pyreal-modern-again-{}", std::process::id()));
    modern_player(&state);
    let mut c = Client::new(&state);
    let input = c.shell.shared.input.as_mut().expect("input");
    // The original game's keys for actions Modern leaves without them or gives other keys, and X
    // to examine, as an earlier Modern layout had it.
    let chosen = [
        ("MovementStrafeLeft", 0x2C, 0),
        ("SelectionPreviousMonster", 0x26, 0),
        ("SelectionLastAttacker", 0xC7, 0),
        ("MovementRunLock", 0x10, 0),
        ("MovementStop", 0x1F, 0),
        ("SelectionClosestPlayer", 0x35, 0),
        ("SelectionExamine", 0x2D, 0),
    ];
    for (name, scan, meta) in chosen {
        bind_and_keep(input, name, scan, meta);
    }
    c.finish();
    let saved =
        std::fs::read_to_string(state.join(crate::input::horizon_scheme::HORIZON_KEYMAP_FILE))
            .expect("the key map is kept");
    assert!(saved.contains(crate::input::horizon_scheme::HORIZON_KEYMAP_NAME));
    for _ in 0..2 {
        let c = Client::new(&state);
        let live = c
            .shell
            .shared
            .input
            .as_ref()
            .expect("input")
            .manager
            .keymap
            .clone();
        for (name, scan, meta) in chosen {
            assert!(
                bindings_of(&live, &live, scan, meta).contains(&name.to_owned()),
                "{name} on {scan:#04X}: {:?}",
                bindings_of(&live, &live, scan, meta)
            );
        }
        c.finish();
    }
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn both_layouts_select_the_closest_monster_with_the_apostrophe_as_the_original_game() {
    let state = std::env::temp_dir().join(format!("pyreal-closest-monster-{}", std::process::id()));
    for c in [Client::new(&state), classic(&state)] {
        let live = c
            .shell
            .shared
            .input
            .as_ref()
            .expect("input")
            .manager
            .keymap
            .clone();
        assert_eq!(
            bindings_of(&live, &live, 0x28, 0),
            ["SelectionClosestMonster"]
        );
        c.finish();
    }
    let _ = std::fs::remove_dir_all(&state);
}

/// The keys Modern has for what the original game has a key for: scan code, modifiers, action.
const MODERN_FROM_THE_ORIGINAL: &[(u16, u32, &str)] = {
    const ALT: u32 = 0x2000_0000;
    &[
        (0x4B, 0, "CameraRotateLeft"),
        (0x4D, 0, "CameraRotateRight"),
        (0x48, 0, "CameraRotateUp"),
        (0x50, 0, "CameraRotateDown"),
        (0x4A, 0, "CameraMoveToward"),
        (0x4E, 0, "CameraMoveAway"),
        (0x4C, 0, "CameraViewLookDown"),
        (0xB5, 0, "CameraActivateAlternateMode"),
        (0x37, 0, "CaptureScreenshot"),
        (0x2F, ALT, "CameraViewDefault"),
        (0x14, 0, "SelectionSplitStack"),
        (0xC7, 0, "SelectionLastAttacker"),
        (0x0E, 0, "SelectionClosestCompassItem"),
        (0x19, ALT, "SelectionPreviousSelection"),
        (0x35, ALT, "SelectionClosestPlayer"),
        (0x33, 0, "SelectionPreviousPlayer"),
        (0x33, ALT, "SelectionPreviousPlayer"),
        (0x34, ALT, "SelectionNextPlayer"),
        (0x31, 0, "SelectionPreviousFellow"),
        (0x31, ALT, "SelectionPreviousFellow"),
        (0x32, ALT, "SelectionNextFellow"),
        (0x15, 0, "Ready"),
        (0x23, 0, "Crouch"),
        (0x22, ALT, "Sitting"),
        (0x30, ALT, "Sleeping"),
        (0x24, ALT, "Wave"),
        (0x17, ALT, "Laugh"),
        (0x25, ALT, "PointState"),
        (0x18, ALT, "Cheer"),
        (0x16, ALT, "Cry"),
    ]
};

/// What the key does in the maps the key page lists, leaving out the text boxes' own keys.
fn plays(map: &pyreal_input::MasterInputMap, scan: u16, meta: u32) -> Vec<String> {
    let key = pyreal_input::scheme::keyboard_key(map, scan, meta).expect("a key");
    pyreal_input::scheme::keyboard_bindings(map)
        .filter(|(m, k, _)| {
            k.is_exactly_equal(&key) && pyreal_input::presentation::ROWS.iter().any(|r| r.map == *m)
        })
        .map(|(_, _, a)| pyreal_client_contract::actions::names::enum_name_for_action(a))
        .collect()
}

/// The key map in use.
fn live(c: &Client) -> pyreal_input::MasterInputMap {
    let input = c.shell.shared.input.as_ref().expect("input");
    input.manager.keymap.clone()
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn modern_has_the_original_game_s_number_pad_and_other_keys_each_doing_one_thing() {
    let state = std::env::temp_dir().join(format!("pyreal-modern-pad-{}", std::process::id()));
    let c = Client::new(&state);
    let map = live(&c);
    for (scan, meta, name) in MODERN_FROM_THE_ORIGINAL {
        assert_eq!(plays(&map, *scan, *meta), [*name], "{meta:#x} {scan:#x}");
    }
    // The keys Alt is held with still do their own thing alone.
    for (scan, name) in [
        (0x2F, "LookAtFront"),
        (0x35, "START_COMMAND"),
        (0x34, "USE"),
        (0x32, "ToggleMapPanel"),
        (0x19, "ToggleSpellbookPanel"),
        (0x22, "SelectionExamine"),
        (0x30, "ToggleInventoryPanel"),
    ] {
        assert_eq!(plays(&map, scan, 0), [name], "{scan:#x}");
    }
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn modern_has_a_key_for_all_the_original_game_does_but_the_thirteenth_to_eighteenth_shortcuts() {
    let state = std::env::temp_dir().join(format!("pyreal-modern-all-{}", std::process::id()));
    let c = Client::new(&state);
    let input = c.shell.shared.input.as_ref().expect("input");
    let shipped = input.manager.shipped_maps.as_ref().expect("shipped");
    let has = |map: &pyreal_input::MasterInputMap, row: &pyreal_input::presentation::Row| {
        map.section(row.map)
            .is_some_and(|s| !s.keys_for_action(row.action()).is_empty())
    };
    let without: Vec<&str> = pyreal_input::presentation::page_rows()
        .filter(|r| has(&shipped.0, r) || has(&shipped.1, r))
        .filter(|r| !has(&input.manager.keymap, r))
        .map(|r| r.action_name)
        .collect();
    let slots: Vec<String> = (13..=18).map(|n| format!("UseQuickSlot_{n}")).collect();
    assert_eq!(without, slots);
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Modern's number pad turns and tilts the view the way its arrows do, and / held is the alternate
/// camera.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_modern_keypad_turns_the_camera_as_the_arrows_do() {
    for inverted in [false, true] {
        let state = std::env::temp_dir().join(format!("pyreal-modern-ways-{}", std::process::id()));
        let mut c = Client::with(
            &state,
            pyreal_horizon::options::HorizonOptions {
                inverted_camera_keys: inverted,
                ..pyreal_horizon::options::HorizonOptions::default()
            },
        );
        for (arrow, keypad) in [(0xCB, 0x4B), (0xCD, 0x4D), (0xC8, 0x48), (0xD0, 0x50)] {
            let way = looks_while_held(&mut c, arrow);
            assert_eq!(way.iter().filter(|w| **w).count(), 1, "{arrow:#x}");
            assert_eq!(looks_while_held(&mut c, keypad), way, "{keypad:#x}");
        }
        let left = looks_while_held(&mut c, 0xCB);
        hold(&mut c, 0xB5, true);
        assert!(c.app.mouse_look, "/ held");
        assert_eq!(looks_while_held(&mut c, 0xCB), left, "/ and the left arrow");
        assert_eq!(looks_while_held(&mut c, 0x4B), left, "/ and keypad 4");
        hold(&mut c, 0xB5, false);
        assert!(!c.app.mouse_look, "/ let go");
        c.finish();
        let _ = std::fs::remove_dir_all(&state);
    }
}

/// None of the added keys acts on the game while the chat line is open.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn typing_in_chat_uses_none_of_the_original_game_s_keys_in_modern() {
    let state = std::env::temp_dir().join(format!("pyreal-modern-chat-{}", std::process::id()));
    let mut c = Client::new(&state);
    for _ in 0..2 {
        c.frame();
    }
    tap(&mut c, 0x0D, 0x1C, None);
    tap(&mut c, 0x48, 0x23, Some("h"));
    assert_eq!(chat_line(&c), (true, true));
    let before = c.app.actions.stats().submitted;
    for (vk, scan, text) in [
        (0x54, 0x14, Some("t")),
        (0x59, 0x15, Some("y")),
        (0x4E, 0x31, Some("n")),
        (0xBC, 0x33, Some(",")),
        (0x64, 0x4B, Some("4")),
        (0x6D, 0x4A, Some("-")),
        (0x08, 0x0E, None),
        (0x24, 0xC7, None),
    ] {
        tap(&mut c, vk, scan, text);
        assert_eq!(chat_line(&c), (true, true), "{scan:#x}");
    }
    assert_eq!(c.app.actions.stats().submitted, before, "only typed");
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// Write `c`'s key map as a Pyreal before Modern had the original game's other keys saved it, with
/// each of `own` put on a key by the player.
fn save_as_earlier(c: Client, state: &std::path::Path, own: &[(u16, u32, &str)]) {
    let mut saved = live(&c);
    c.finish();
    saved.name = crate::input::horizon_scheme::HORIZON_KEYMAP_NAME.to_owned();
    let key = |map: &pyreal_input::MasterInputMap, scan, meta| {
        pyreal_input::scheme::keyboard_key(map, scan, meta).expect("a key")
    };
    for (scan, meta, _) in MODERN_FROM_THE_ORIGINAL {
        let key = key(&saved, *scan, *meta);
        for section in &mut saved.sections {
            let id = section.input_map_id;
            if pyreal_input::presentation::ROWS.iter().any(|r| r.map == id) {
                section.unbind_by_key(&key);
            }
        }
    }
    for (scan, meta, name) in own {
        let action = pyreal_client_contract::actions::names::action_for_enum_name(name).unwrap();
        let map = pyreal_input::presentation::rows_of(action)
            .next()
            .expect("a row")
            .input_map();
        let key = key(&saved, *scan, *meta);
        saved.create_input_map(map).add_mapping(key, action);
    }
    std::fs::write(
        state.join(crate::input::horizon_scheme::HORIZON_KEYMAP_FILE),
        saved.to_keymap_text(),
    )
    .unwrap();
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn an_earlier_modern_key_map_takes_the_new_keys_but_none_the_player_uses() {
    const ALT: u32 = 0x2000_0000;
    let state = std::env::temp_dir().join(format!("pyreal-modern-older-{}", std::process::id()));
    // Keys of the player's own on keys the layout has since taken, and one on a key it has not.
    let own = [
        (0x4C, 0, "MovementJump"),
        (0x15, 0, "MovementRunLock"),
        (0xC7, 0, "SelectionClosestPlayer"),
        (0x4B, 0, "SelectionNextFellow"),
        (0x14, 0, "SelectionExamine"),
        (0x24, ALT, "ToggleMapPanel"),
        (0x2C, 0, "MovementJump"),
    ];
    for own in [&own[..0], &own[..]] {
        modern_player(&state);
        let c = Client::new(&state);
        let defaults = live(&c);
        save_as_earlier(c, &state, own);
        // Read again at a second start, from the file the first one saved.
        for start in 0..2 {
            let mut c = Client::new(&state);
            let map = live(&c);
            for (scan, meta, name) in own {
                assert_eq!(
                    plays(&map, *scan, *meta),
                    [*name],
                    "{scan:#x}, start {start}"
                );
            }
            for (scan, meta, name) in MODERN_FROM_THE_ORIGINAL {
                if !own.iter().any(|(s, m, _)| (s, m) == (scan, meta)) {
                    assert_eq!(
                        plays(&map, *scan, *meta),
                        [*name],
                        "{scan:#x}, start {start}"
                    );
                }
            }
            if own.is_empty() {
                let sorted = |map: &pyreal_input::MasterInputMap| {
                    let mut keys: Vec<_> = pyreal_input::scheme::keyboard_bindings(map)
                        .map(|(m, k, a)| format!("{m:?} {k:?} {a:?}"))
                        .collect();
                    keys.sort();
                    keys
                };
                assert_eq!(sorted(&map), sorted(&defaults), "a new player's keys");
            }
            let input = c.shell.shared.input.as_mut().expect("input");
            assert!(input.save_horizon_keymap().unwrap());
            c.finish();
        }
        let _ = std::fs::remove_dir_all(&state);
    }
}

/// A player with Inverted Camera Keys on gets the number pad turned round like the arrows.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn an_earlier_inverted_modern_key_map_takes_the_keypad_inverted() {
    let state = std::env::temp_dir().join(format!("pyreal-modern-turned-{}", std::process::id()));
    std::fs::create_dir_all(&state).unwrap();
    let options = pyreal_horizon::options::HorizonOptions {
        key_layout: Some(pyreal_horizon::options::KeyLayout::Modern),
        inverted_camera_keys: true,
        ..pyreal_horizon::options::HorizonOptions::default()
    };
    std::fs::write(
        state.join(pyreal_horizon::options::FILE_NAME),
        options.to_text(),
    )
    .unwrap();
    save_as_earlier(Client::with(&state, options.clone()), &state, &[]);
    let c = Client::with(&state, options);
    for (arrow, keypad, name) in [
        (0xCB, 0x4B, "CameraRotateRight"),
        (0xCD, 0x4D, "CameraRotateLeft"),
        (0xC8, 0x48, "CameraRotateDown"),
        (0xD0, 0x50, "CameraRotateUp"),
    ] {
        assert!(key_does(&c, arrow, name), "{arrow:#x}");
        assert!(key_does(&c, keypad, name), "{keypad:#x}");
    }
    c.finish();
    let _ = std::fs::remove_dir_all(&state);
}

/// A key of the layout cleared on the key page stays cleared at the next start.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_cleared_key_from_the_original_game_stays_cleared_in_modern() {
    use pyreal_horizon::ui::game::KeyRequest;
    let state = std::env::temp_dir().join(format!("pyreal-modern-cleared-{}", std::process::id()));
    modern_player(&state);
    let mut c = Client::new(&state);
    for name in ["Crouch", "CameraViewLookDown"] {
        let action = pyreal_client_contract::actions::names::action_for_enum_name(name).unwrap();
        let map = pyreal_input::presentation::rows_of(action)
            .next()
            .expect("a row")
            .map;
        let ui = c.shell.horizon.ui.as_mut().expect("up");
        ui.key_requests.push(KeyRequest::Clear {
            map: map.0,
            action: action.0,
            slot: 0,
        });
        c.frame();
    }
    c.finish();
    for _ in 0..2 {
        let c = Client::new(&state);
        assert!(!key_does(&c, 0x23, "Crouch"));
        assert!(!key_does(&c, 0x4C, "CameraViewLookDown"));
        assert!(key_does(&c, 0x15, "Ready"), "the others are there");
        c.finish();
    }
    let _ = std::fs::remove_dir_all(&state);
}

/// A Classic key map saved before T split a stack and Escape reached the game takes both, but not a
/// T the player uses.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn an_earlier_classic_key_map_takes_split_selected_and_escape() {
    let state = std::env::temp_dir().join(format!("pyreal-classic-older-{}", std::process::id()));
    for own in [None, Some("SelectionExamine")] {
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(
            state.join(pyreal_horizon::options::FILE_NAME),
            "key-layout=classic\n",
        )
        .unwrap();
        let c = classic(&state);
        let mut saved = live(&c);
        c.finish();
        saved.name = crate::input::horizon_scheme::HORIZON_KEYMAP_NAME.to_owned();
        let key = |scan| pyreal_input::scheme::keyboard_key(&saved, scan, 0).expect("a key");
        let (t, escape) = (key(0x14), key(0x01));
        for section in &mut saved.sections {
            section.unbind_by_key(&t);
            if section.input_map_id == pyreal_input::maps::UI {
                section.unbind_by_key(&escape);
            }
        }
        if let Some(name) = own {
            let action =
                pyreal_client_contract::actions::names::action_for_enum_name(name).unwrap();
            let map = pyreal_input::presentation::rows_of(action)
                .next()
                .expect("a row")
                .input_map();
            saved.create_input_map(map).add_mapping(t, action);
        }
        std::fs::write(
            state.join(crate::input::horizon_scheme::HORIZON_KEYMAP_FILE),
            saved.to_keymap_text(),
        )
        .unwrap();
        let c = classic(&state);
        let map = live(&c);
        assert_eq!(plays(&map, 0x14, 0), [own.unwrap_or("SelectionSplitStack")]);
        assert_eq!(plays(&map, 0x01, 0), ["EscapeKey"]);
        c.finish();
        let _ = std::fs::remove_dir_all(&state);
    }
}
