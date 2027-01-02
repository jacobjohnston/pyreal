//! The Graphics page of the settings holds the experimental rendering effects' boxes and their
//! menus under its topics' headings: a box another box's choice rules out leaves the
//! page, one the device rules out is greyed and cannot be ticked, and the rest tick as any other.

use pyreal_client_contract::options::fidelity::{self, Availability};
use pyreal_client_contract::options::names::fidelity as names;
use pyreal_client_contract::options::sheet::Impact;
use pyreal_client_contract::options::store;
use pyreal_client_contract::view::PrefValue;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::front_door::FrontDoorView;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::options::{
    tab, PREVIEW_UPDATES_CAPTION, RARITY_COLOURS_CAPTION, SHOP_INVENTORY_CAPTION,
    VENDOR_TERMS_CAPTION,
};
use pyreal_horizon::ui::panels::WindowId;

use crate::Harness;

/// The Graphics page, scrolled to its end, with the device `hifi` reports, an art pack open and
/// every box off.
fn client_page(hifi: Availability) -> (Harness, GameState) {
    store::init();
    for o in &fidelity::OPTIONS {
        store::set_value(o.name, PrefValue::Bool(false));
    }
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        hifi,
        ..GameState::default()
    };
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = tab::GRAPHICS;
    h.frame(&state);
    h.ui.windows.options_page.scroll[tab::GRAPHICS] = 1.0e6;
    h.frame(&state);
    h.frame(&state);
    (h, state)
}

/// Scroll the Client page so the row captioned `caption` shows whole in its list, from the page's
/// top down a few pixels at a time; whether it was found. The effects' rows are more than the
/// list shows at once.
fn show(h: &mut Harness, state: &GameState, caption: &str) -> bool {
    show_on(h, state, tab::GRAPHICS, caption)
}

/// [`show`] on the tab at `at`.
fn show_on(h: &mut Harness, state: &GameState, at: usize, caption: &str) -> bool {
    let whole = |h: &Harness| {
        let page = &h.ui.windows.options_page;
        match (page.control("list"), page.control(caption)) {
            (Some(list), Some(r)) => r.y >= list.y && r.bottom() <= list.bottom(),
            _ => false,
        }
    };
    if whole(h) {
        return true;
    }
    h.ui.windows.options_page.tab = at;
    h.ui.windows.options_page.scroll[at] = 0.0;
    h.frame(state);
    for _ in 0..2000 {
        if whole(h) {
            return true;
        }
        h.ui.windows.options_page.scroll[at] += 6.0;
        h.frame(state);
    }
    false
}

/// Click the box of the row captioned `caption`, and what the click asked the game for.
fn tick(h: &mut Harness, state: &GameState, caption: &str) -> Vec<UiRequest> {
    assert!(show(h, state, caption), "no {caption} row");
    let r =
        h.ui.windows
            .options_page
            .control(caption)
            .unwrap_or_else(|| panic!("no {caption} row"));
    h.move_to(r.x + 10.0, r.y + r.h / 2.0);
    h.press();
    let mut out = h.frame(state).requests;
    h.release();
    out.extend(h.frame(state).requests);
    out
}

fn sets(requests: &[UiRequest], name: &str) -> Option<PrefValue> {
    requests.iter().find_map(|r| match r {
        UiRequest::SetPreference(n, v) if *n == name => Some(v.clone()),
        _ => None,
    })
}

fn caption(name: &str) -> &'static str {
    fidelity::find(name).expect("a box").caption
}

/// Whether the page has a row captioned `caption`, wherever it is scrolled to.
fn on_the_page(h: &mut Harness, state: &GameState, caption: &str) -> bool {
    show(h, state, caption)
}

const READY: Availability = Availability {
    built: true,
    widened: true,
    supported: true,
    rays: Some(false),
    active: false,
    failed: None,
};

#[test]
fn a_new_player_starts_with_the_effects_on() {
    store::init();
    for o in &fidelity::OPTIONS {
        assert_eq!(
            store::inq_value(o.name),
            Some(PrefValue::Bool(o.on_by_default)),
            "{}",
            o.name
        );
    }
}

#[test]
fn every_box_is_on_the_page_and_ticks() {
    let (mut h, state) = client_page(READY);
    for o in &fidelity::OPTIONS {
        // Effects Method stands where Volumetric Smoke and Living Flames stood.
        let shown = !fidelity::RETIRED.contains(&o.name);
        assert_eq!(
            on_the_page(&mut h, &state, o.caption),
            shown,
            "{}",
            o.caption
        );
    }
    assert!(!on_the_page(
        &mut h,
        &state,
        pyreal_client_contract::options::cloud_detail::CAPTION
    ));
    assert!(on_the_page(
        &mut h,
        &state,
        pyreal_client_contract::options::effects_method::CAPTION
    ));
    // What is always drawn has no box.
    for gone in [
        "Dynamic Lights",
        "Atmospheric Sky",
        "Water Reflections",
        "Slope Materials",
    ] {
        assert!(!on_the_page(&mut h, &state, gone), "{gone}");
    }
    let asked = tick(&mut h, &state, caption(names::AMBIENT_OCCLUSION));
    assert_eq!(
        sets(&asked, names::AMBIENT_OCCLUSION),
        Some(PrefValue::Bool(true))
    );
    let asked = tick(&mut h, &state, caption(names::SHADOWS));
    assert_eq!(sets(&asked, names::SHADOWS), Some(PrefValue::Bool(true)));
    let asked = tick(&mut h, &state, caption(names::WEATHER));
    assert_eq!(sets(&asked, names::WEATHER), Some(PrefValue::Bool(true)));
    // The bounced light ticked leaves the occlusion's box free: indoors it is the only effect.
    let asked = tick(&mut h, &state, caption(names::GLOBAL_ILLUMINATION));
    assert_eq!(
        sets(&asked, names::GLOBAL_ILLUMINATION),
        Some(PrefValue::Bool(true))
    );
    let asked = tick(&mut h, &state, caption(names::AMBIENT_OCCLUSION));
    assert_eq!(
        sets(&asked, names::AMBIENT_OCCLUSION),
        Some(PrefValue::Bool(false))
    );
}

/// God Rays starts at Medium, and is on the page.
#[test]
fn god_rays_start_at_medium_and_are_on_the_page() {
    let rays = pyreal_client_contract::options::god_rays::CAPTION;
    let (mut h, state) = client_page(READY);
    assert_eq!(
        store::inq_value(names::GOD_RAYS),
        Some(PrefValue::Int(
            pyreal_client_contract::options::god_rays::MEDIUM
        ))
    );
    assert!(on_the_page(&mut h, &state, rays));
}

/// Bloom starts at Medium, and is on the page.
#[test]
fn bloom_starts_at_medium_and_is_on_the_page() {
    let bloom = pyreal_client_contract::options::bloom::CAPTION;
    let (mut h, state) = client_page(READY);
    assert_eq!(store::inq_value(names::BLOOM), Some(PrefValue::Int(2)));
    assert!(on_the_page(&mut h, &state, bloom));
}

/// Render Scale starts at Dynamic and is on the page; the Dynamic Resolution Frame Rate shows only
/// while it is Dynamic; and Anti-Aliasing stays on the page at every scale.
#[test]
fn render_scale_shows_its_frame_rate_only_while_dynamic_and_keeps_anti_aliasing() {
    use pyreal_client_contract::options::dynamic_resolution;
    let (mut h, state) = client_page(READY);
    assert_eq!(
        store::inq_value(names::RENDER_SCALE),
        Some(PrefValue::Int(1))
    );
    assert!(on_the_page(&mut h, &state, fidelity::SCALE_CAPTION));
    assert!(on_the_page(&mut h, &state, dynamic_resolution::CAPTION));
    for share in [50, 100] {
        store::set_value(names::RENDER_SCALE, PrefValue::Int(share));
        h.frame(&state);
        assert!(
            !on_the_page(&mut h, &state, dynamic_resolution::CAPTION),
            "{share}"
        );
        assert!(
            on_the_page(&mut h, &state, caption(names::NO_ANTI_ALIASING)),
            "{share}"
        );
    }
}

/// A render scale saved off the menu shows as itself, and Limit Background FPS lists its rates.
#[test]
fn a_saved_render_scale_shows_as_itself_and_the_background_limit_lists_its_rates() {
    use pyreal_client_contract::options::background;
    let (mut h, state) = client_page(READY);
    for (share, at, shown) in [(90, 1, "90%"), (85, 7, "85%")] {
        store::set_value(names::RENDER_SCALE, PrefValue::Int(share));
        h.frame(&state);
        let (list, on) = list_shown(&mut h, &state, fidelity::SCALE_CAPTION);
        assert_eq!((on, list[on].as_str()), (at, shown), "{list:?}");
    }
    let (list, on) = list_shown(&mut h, &state, background::CAPTION);
    assert_eq!(
        (list, on),
        (vec!["Off".into(), "15 FPS".into(), "2 FPS".into()], 0)
    );
}

/// Open the Quality Preset menu's list ([`list_shown`]).
fn presets_shown(h: &mut Harness, state: &GameState) -> (Vec<String>, usize) {
    list_shown(h, state, fidelity::PRESET_CAPTION)
}

/// Open the list of the menu captioned `caption`: its names, and the one the box shows. The list
/// is closed again with that one chosen, which changes nothing.
fn list_shown(h: &mut Harness, state: &GameState, caption: &str) -> (Vec<String>, usize) {
    assert!(show(h, state, caption), "no {caption} row");
    let r = h.ui.windows.options_page.control(caption).expect("its box");
    h.move_to(r.x + 10.0, r.y + r.h / 2.0);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    let menu = h.ui.windows.options_page.menu.as_ref().expect("its list");
    let shown = (menu.names.clone(), menu.at);
    h.ui.windows.options_page.choose_in_open_list(shown.1);
    h.frame(state);
    shown
}

#[test]
fn a_quality_preset_sets_its_values_and_shows_until_a_box_changes() {
    let (mut h, state) = client_page(READY);
    // Every box off is no preset's.
    let (shown, at) = presets_shown(&mut h, &state);
    assert_eq!(
        shown,
        [
            "Old School",
            "Very Low",
            "Low",
            "Medium",
            "High",
            "Ultra",
            "Custom"
        ]
    );
    assert_eq!(at, 6);
    // High chosen: what it sets is set, and it is shown, though Medium sets the same.
    let r =
        h.ui.windows
            .options_page
            .control(fidelity::PRESET_CAPTION)
            .expect("its box");
    h.move_to(r.x + 10.0, r.y + r.h / 2.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.ui.windows.options_page.choose_in_open_list(4);
    let asked = h.frame(&state).requests;
    for (name, value) in fidelity::PRESETS[4].values() {
        assert_eq!(sets(&asked, name), Some(value), "{name}");
    }
    let (shown, at) = presets_shown(&mut h, &state);
    assert_eq!(
        shown,
        ["Old School", "Very Low", "Low", "Medium", "High", "Ultra"]
    );
    assert_eq!(at, 4);
    // A box of the preset's changed: the player's own settings.
    let asked = tick(&mut h, &state, caption(names::SHADOWS));
    assert_eq!(sets(&asked, names::SHADOWS), Some(PrefValue::Bool(false)));
    assert_eq!(presets_shown(&mut h, &state).1, 6);
}

#[test]
fn the_preset_suggested_for_the_graphics_card_is_set_by_its_button() {
    use pyreal_client_contract::options::auto_quality::{self, Adapter, Kind};
    let (mut h, mut state) = client_page(READY);
    state.graphics_adapter = Some(Adapter {
        name: "Apple M5 Pro".into(),
        vendor: 0,
        kind: Kind::Integrated,
    });
    h.frame(&state);
    let asked = tick(&mut h, &state, "Use High");
    for (name, value) in fidelity::PRESETS[4].values() {
        assert_eq!(sets(&asked, name), Some(value), "{name}");
    }
    assert_eq!(
        sets(&asked, auto_quality::CHOSEN_PRESET),
        Some(PrefValue::Int(3))
    );
    assert_eq!(presets_shown(&mut h, &state).1, 4);
    // In use, the button is greyed and sets nothing.
    let asked = tick(&mut h, &state, "Use High");
    assert_eq!(sets(&asked, auto_quality::CHOSEN_PRESET), None);
}

#[test]
fn anti_aliasing_and_wind_are_ticked_while_their_preferences_are_off() {
    let (mut h, state) = client_page(READY);
    for name in [names::NO_ANTI_ALIASING, names::NO_WIND] {
        store::set_value(name, PrefValue::Bool(false));
        h.frame(&state);
        assert_eq!(store::inq_value(name), Some(PrefValue::Bool(false)));
        let asked = tick(&mut h, &state, caption(name));
        assert_eq!(
            sets(&asked, name),
            Some(PrefValue::Bool(true)),
            "unticked: off"
        );
        h.frame(&state);
        let asked = tick(&mut h, &state, caption(name));
        assert_eq!(
            sets(&asked, name),
            Some(PrefValue::Bool(false)),
            "ticked: on"
        );
    }
}

/// The status lines the page drew in its last frame.
fn status(h: &Harness) -> Vec<String> {
    h.ui.windows
        .options_page
        .controls
        .iter()
        .map(|(l, _)| l.clone())
        .filter(|l| l.starts_with("Status: "))
        .collect()
}

/// Started without the effects there is nothing to say until a box is ticked, every box ticks,
/// and the status line says the restart applies them; after it they draw, and it says nothing.
#[test]
fn started_without_the_effects_a_tick_says_the_restart_applies_it() {
    let (mut h, mut state) = client_page(Availability {
        built: true,
        widened: false,
        supported: true,
        rays: Some(true),
        active: false,
        failed: None,
    });
    h.frame(&state);
    assert!(status(&h).is_empty(), "{:?}", status(&h));
    let asked = tick(&mut h, &state, caption(names::WEATHER));
    assert_eq!(sets(&asked, names::WEATHER), Some(PrefValue::Bool(true)));
    let asked = tick(&mut h, &state, caption(names::SHADOWS));
    assert_eq!(sets(&asked, names::SHADOWS), Some(PrefValue::Bool(true)));
    h.frame(&state);
    // The status line stands under the heading: the page scrolled up to it.
    for _ in 0..200 {
        if !status(&h).is_empty() {
            break;
        }
        h.ui.windows.options_page.scroll[tab::GRAPHICS] -= 10.0;
        h.frame(&state);
    }
    assert_eq!(status(&h), ["Status: Restart to apply"]);
    // Restarted with a box ticked: the device is asked for them, and they draw.
    state.hifi = Availability {
        widened: true,
        active: true,
        ..state.hifi.clone()
    };
    h.frame(&state);
    assert!(status(&h).is_empty(), "{:?}", status(&h));
}

/// An effect's note and its cost, shown while the pointer is over its caption, are drawn over the
/// rows under it: after every row of the page, and not cut to the page's list.
#[test]
fn an_effect_s_note_is_drawn_over_every_row_of_the_page() {
    let (mut h, state) = client_page(Availability {
        built: true,
        widened: true,
        supported: true,
        rays: Some(false),
        active: true,
        failed: None,
    });
    // The first box, with the others in the rows under it.
    let o = &fidelity::OPTIONS[0];
    assert!(show(&mut h, &state, o.caption), "the first effect's box");
    let page = &h.ui.windows.options_page;
    let list = page.control("list").expect("the page's list");
    let r = page.control(o.caption).expect("the first effect's box");
    let (x, y) = (list.x + 40.0, r.y + r.h / 2.0);
    h.move_to(x, y);
    h.frame(&state);
    let (title, lines) = h.ui.windows.tip().expect("the note");
    assert_eq!(title, o.caption);
    assert_eq!(lines[0], o.note);
    // Sun Shadows, one of the four costliest settings, says so last.
    assert_eq!(lines.last().map(String::as_str), Impact::High.line());
    // Its ground stands beside the pointer.
    let at = h
        .list
        .quads
        .iter()
        .position(|q| {
            q.tex.is_none()
                && (q.dst.x - (x + 18.0)).abs() < 0.5
                && (q.dst.y - (y + 18.0)).abs() < 0.5
        })
        .expect("the note's ground");
    h.assert_over_rows(at, list, "the note");
}

/// An effect's row the list shows only in part shows its note only over the part shown: the
/// pointer under the list, over the Defaults button, shows none.
#[test]
fn an_effect_s_note_shows_only_over_the_part_of_its_row_the_list_shows() {
    let (mut h, state) = client_page(Availability {
        built: true,
        widened: true,
        supported: true,
        rays: Some(false),
        active: true,
        failed: None,
    });
    // The last effect's box: far enough down the page to scroll back under its foot.
    let o = &fidelity::OPTIONS[fidelity::OPTIONS.len() - 1];
    assert!(show(&mut h, &state, o.caption), "the last effect's box");
    let page = &h.ui.windows.options_page;
    let list = page.control("list").expect("the page's list");
    let r = page.control(o.caption).expect("the last effect's box");
    // Scrolled back until the row's top is ten pixels above the list's foot.
    let row_top = r.y - 3.0;
    h.ui.windows.options_page.scroll[tab::GRAPHICS] -= list.bottom() - 10.0 - row_top;
    h.frame(&state);
    let r =
        h.ui.windows
            .options_page
            .control(o.caption)
            .expect("the row, in part");
    assert!(
        r.y < list.bottom() && r.bottom() > list.bottom(),
        "{r:?} {list:?}"
    );
    h.move_to(list.x + 40.0, list.bottom() + 8.0);
    h.frame(&state);
    assert_eq!(h.ui.windows.tip(), None);
    h.move_to(list.x + 40.0, list.bottom() - 4.0);
    h.frame(&state);
    assert_eq!(h.ui.windows.tip().map(|(t, _)| t.as_str()), Some(o.caption));
}

/// The Sound tab, every sound on.
fn sound_tab() -> (Harness, GameState) {
    store::init();
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = tab::SOUND;
    h.frame(&state);
    h.frame(&state);
    (h, state)
}

/// The rows `tab` shows once drawn from its top.
fn rows_on(h: &mut Harness, state: &GameState, at: usize) -> Vec<String> {
    h.ui.windows.options_page.tab = at;
    h.ui.windows.options_page.scroll[at] = 0.0;
    h.frame(state);
    h.frame(state);
    h.ui.windows
        .options_page
        .controls
        .iter()
        .map(|(c, _)| c.clone())
        .collect()
}

/// The Client page is three tabs: the interface's settings, the graphics' with the screen first,
/// and the sounds, none of them showing another's rows.
#[test]
fn the_client_page_is_an_interface_tab_a_graphics_tab_and_a_sound_tab() {
    use pyreal_client_contract::options::ui_effects::BLUR_CAPTION;
    use pyreal_horizon::ui::panels::options::RESOLUTION_CAPTION;
    let (mut h, state) = sound_tab();
    let has = |rows: &[String], c: &str| rows.iter().any(|r| r == c);
    let sound = rows_on(&mut h, &state, tab::SOUND);
    let interface = rows_on(&mut h, &state, tab::INTERFACE);
    let graphics = rows_on(&mut h, &state, tab::GRAPHICS);
    for row in ["Ambient Sounds", "Interface Sounds"] {
        assert!(has(&sound, row), "{row}");
        assert!(!has(&interface, row) && !has(&graphics, row), "{row}");
    }
    for row in [
        "Interface Scale",
        "Color Scheme",
        BLUR_CAPTION,
        "Color Items by Rarity",
        "Automatically Identify Loot",
    ] {
        assert!(has(&interface, row), "{row}");
        assert!(!has(&sound, row) && !has(&graphics, row), "{row}");
    }
    // Enable RynthSuite sits at the bottom of the Interface tab, past the first screenful.
    h.ui.windows.options_page.tab = tab::INTERFACE;
    h.ui.windows.options_page.scroll[tab::INTERFACE] = f32::MAX;
    h.frame(&state);
    h.frame(&state);
    let bottom: Vec<String> =
        h.ui.windows
            .options_page
            .controls
            .iter()
            .map(|(c, _)| c.clone())
            .collect();
    assert!(has(&bottom, "Enable RynthSuite"));
    assert!(!has(&sound, "Enable RynthSuite") && !has(&graphics, "Enable RynthSuite"));
    for row in [RESOLUTION_CAPTION, "VSync", fidelity::PRESET_CAPTION] {
        assert!(has(&graphics, row), "{row}");
        assert!(!has(&sound, row) && !has(&interface, row), "{row}");
    }
    // The screen opens the Graphics tab, the presets under it.
    let at = |c: &str| graphics.iter().position(|r| r == c).unwrap();
    assert!(at(RESOLUTION_CAPTION) < at("VSync"));
    assert!(at("VSync") < at(fidelity::PRESET_CAPTION));
}

/// What a press of the Defaults button on `tab` asks for: profile preferences, and this interface's
/// own settings.
fn defaults_on(
    h: &mut Harness,
    state: &GameState,
    at: usize,
) -> (Vec<&'static str>, Vec<(String, String)>) {
    rows_on(h, state, at);
    let r =
        h.ui.windows
            .options_page
            .control("Defaults")
            .expect("Defaults");
    h.move_to(r.x + 10.0, r.y + r.h / 2.0);
    h.press();
    let mut out = h.frame(state);
    h.release();
    let after = h.frame(state);
    out.requests.extend(after.requests);
    out.settings.extend(after.settings);
    let named = out
        .requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::SetPreference(n, _) => Some(*n),
            _ => None,
        })
        .collect();
    (named, out.settings)
}

/// Defaults puts back each tab's own rows alone: the sounds, the interface's settings with UI Blur
/// and the Performance Panel with its detail, or the graphics' without the hidden game camera's.
#[test]
fn each_tab_s_defaults_put_back_its_own_rows() {
    use pyreal_client_contract::options::names as all;
    let (mut h, state) = sound_tab();
    let (named, own) = defaults_on(&mut h, &state, tab::SOUND);
    assert!(named.iter().all(|n| n.starts_with("Sound.")), "{named:?}");
    assert!(!named.is_empty());
    assert!(own.is_empty(), "{own:?}");

    let (named, own) = defaults_on(&mut h, &state, tab::INTERFACE);
    assert_eq!(
        named,
        [
            all::UI_BLUR,
            all::PERFORMANCE_PANEL,
            all::PERFORMANCE_PANEL_DETAILED
        ]
    );
    let keys: Vec<&str> = own.iter().map(|(k, _)| k.as_str()).collect();
    for key in [
        "scale",
        "cursor-size",
        "colour-scheme",
        "status-bar-style",
        "party-list-size",
        "selection-highlight",
        "waypoints",
        "waypoint-beacon",
        "assess-on-hover",
        "assess-looted",
        "experience-tracker",
        "compare-worn",
        "skill-formulas",
        "effects-ending",
        "low-health",
        "spell-dimming",
        "combat-ammo",
        "bars-locked",
        "death-recap-opens",
        "rynthsuite",
        "combat-numbers",
        "combat-numbers-healing",
        "radar-rings",
        "radar-markers",
        "mini-map",
        "health-bars",
        "bar-debuffs",
        "own-bars",
    ] {
        assert!(keys.contains(&key), "{key} in {keys:?}");
    }
    assert!(own.contains(&("scale".to_owned(), "auto".to_owned())));
    assert!(own.contains(&("cursor-size".to_owned(), "100%".to_owned())));
    assert!(own.contains(&("colour-scheme".to_owned(), "horizon".to_owned())));
    for kept in ["movement", "chat-input", "gamepad", "minimap-rotates"] {
        assert!(!keys.contains(&kept), "{kept}");
    }

    // DreamWeave's options go back to their defaults where the page shows them.
    let server = pyreal_horizon::options::SERVER_KEYS;
    assert!(!server.iter().any(|k| keys.contains(k)), "{keys:?}");
    let dreamweave = GameState {
        connected: true,
        server_id: Some("dreamweave".into()),
        ..state.clone()
    };
    let (_, own) = defaults_on(&mut h, &dreamweave, tab::INTERFACE);
    for key in server {
        assert!(own.contains(&(key.to_owned(), "true".to_owned())), "{key}");
    }

    // So does Infinite Leaftide's, which starts off.
    let nearby = pyreal_horizon::ui::awareness::NEARBY_HEALTH_KEY;
    assert!(!own.iter().any(|(k, _)| k == nearby) && !keys.contains(&nearby));
    let leaftide = GameState {
        connected: true,
        server_id: Some("infinite-leaftide".into()),
        ..state.clone()
    };
    let (_, own) = defaults_on(&mut h, &leaftide, tab::INTERFACE);
    assert!(own.contains(&(nearby.to_owned(), "false".to_owned())));

    let (named, own) = defaults_on(&mut h, &state, tab::GRAPHICS);
    assert!(named.contains(&names::SHADOWS) && named.contains(&all::DISPLAY_FULL_SCREEN));
    for kept in [
        all::UI_BLUR,
        all::PERFORMANCE_PANEL,
        all::CAMERA_STIFFNESS,
        all::CAMERA_ALIGN_TO_SLOPE,
        all::FIELD_OF_VIEW,
        all::WIDE_SCREEN_VIEW,
    ] {
        assert!(!named.contains(&kept), "{kept}");
    }
    assert!(!named.iter().any(|n| n.starts_with("Sound.")), "{named:?}");
    assert!(own.is_empty(), "{own:?}");
}

/// The radar's rows stand on the Interface tab under Radar and Map; each opens its choices, but
/// one whose feature the world turns off is greyed and opens nothing.
#[test]
fn the_radar_rows_open_their_choices_unless_the_world_turns_the_feature_off() {
    use pyreal_plugin_api::{FeatureRule, WorldPolicy};
    let (mut h, mut state) = sound_tab();
    let open = |h: &mut Harness, state: &GameState, caption: &str| {
        // A list closed lets go of the screen it covered on the next frame.
        h.ui.windows.options_page.menu = None;
        h.frame(state);
        assert!(
            show_on(h, state, tab::INTERFACE, caption),
            "no {caption} row"
        );
        let r =
            h.ui.windows
                .options_page
                .control(caption)
                .unwrap_or_else(|| panic!("no {caption} row"));
        h.move_to(r.x + 10.0, r.y + r.h / 2.0);
        h.press();
        h.frame(state);
        h.release();
        h.frame(state);
        h.ui.windows
            .options_page
            .menu
            .as_ref()
            .map(|m| m.names.clone())
    };
    for caption in ["Radar Rings", "Markers", "Mini Map"] {
        assert!(open(&mut h, &state, caption).is_some(), "{caption} opens");
    }
    assert_eq!(
        open(&mut h, &state, "Radar Rings"),
        Some(vec![
            "Off".to_owned(),
            "10 m and 20 m".to_owned(),
            "25 m and 50 m".to_owned()
        ])
    );
    let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
    policy
        .features
        .insert("radar_styles".into(), FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    assert_eq!(open(&mut h, &state, "Markers"), None);
    assert!(open(&mut h, &state, "Mini Map").is_some());
}

/// Marker Visibility set to Custom, so its boxes show.
fn custom_markers(h: &mut Harness, state: &GameState) {
    h.ui.options.awareness.marker_visibility =
        Some(pyreal_horizon::ui::awareness::MarkerVisibility::Custom);
    h.frame(state);
}

/// Selection Highlight marks every selection, all but the player's own character, or none.
#[test]
fn selection_highlight_says_which_selections_are_marked() {
    use pyreal_horizon::ring::SelectionHighlight as H;
    use pyreal_primitives::ObjectId;
    let (me, drudge) = (Some(ObjectId(0x5000_0001)), Some(ObjectId(0x7000_0001)));
    for (highlight, own, other) in [
        (H::On, true, true),
        (H::OthersOnly, false, true),
        (H::Off, false, false),
    ] {
        assert_eq!(highlight.marks(me, me), own, "{highlight:?}");
        assert_eq!(highlight.marks(drudge, me), other, "{highlight:?}");
        assert!(highlight.marks(None, me) && highlight.marks(None, None));
    }
}

/// Selection Highlight lists its three choices, starts on, and is kept in the settings file.
#[test]
fn selection_highlight_lists_its_choices_and_is_kept() {
    use pyreal_horizon::ring::{SelectionHighlight, HIGHLIGHT_KEY};
    use pyreal_horizon::ui::panels::options::SELECTION_HIGHLIGHT_CAPTION as CAPTION;
    let (mut h, state) = sound_tab();
    assert!(show_on(&mut h, &state, tab::INTERFACE, CAPTION));
    let r = h.ui.windows.options_page.control(CAPTION).expect("its box");
    h.move_to(r.x + 10.0, r.y + r.h / 2.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    let menu = h.ui.windows.options_page.menu.as_ref().expect("its list");
    assert_eq!(menu.names, ["On", "Off for Your Character", "Off"]);
    assert_eq!(menu.at, 0);
    h.ui.windows.options_page.choose_in_open_list(1);
    let out = h.frame(&state);
    let chosen = (HIGHLIGHT_KEY.to_owned(), "others-only".to_owned());
    assert!(out.settings.contains(&chosen), "{:?}", out.settings);
    for choice in SelectionHighlight::ALL {
        let kept = HorizonOptions {
            selection_highlight: choice,
            ..HorizonOptions::default()
        };
        let read = HorizonOptions::parse(&kept.to_text());
        assert_eq!(read.selection_highlight, choice);
    }
}

/// Marker Visibility is All to start, every marker shown and no box listed; Custom lists a box
/// for each kind, and a box ticked keeps it Custom.
#[test]
fn marker_visibility_is_all_or_custom_and_lists_its_boxes_only_under_custom() {
    use pyreal_horizon::ui::awareness::{MarkerVisibility, MARKER_VISIBILITY_KEY};
    let (mut h, state) = sound_tab();
    assert!(show_on(&mut h, &state, tab::INTERFACE, "Marker Visibility"));
    assert!(h
        .ui
        .options
        .awareness
        .visible(pyreal_horizon::ui::awareness::Visible::YourCorpse));
    for v in pyreal_horizon::ui::awareness::Visible::ALL {
        assert!(
            h.ui.windows.options_page.control(v.caption()).is_none(),
            "no {} box under All",
            v.caption()
        );
    }
    let r =
        h.ui.windows
            .options_page
            .control("Marker Visibility")
            .expect("its dropdown");
    h.move_to(r.x + 10.0, r.y + r.h / 2.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    let names =
        h.ui.windows
            .options_page
            .menu
            .as_ref()
            .map(|m| m.names.clone());
    assert_eq!(names, Some(vec!["All".to_owned(), "Custom".to_owned()]));
    h.ui.windows.options_page.choose_in_open_list(1);
    let out = h.frame(&state);
    assert!(
        out.settings
            .iter()
            .any(|(k, v)| k == MARKER_VISIBILITY_KEY && v == "custom"),
        "{:?}",
        out.settings
    );
    custom_markers(&mut h, &state);
    assert_eq!(
        h.ui.options.awareness.marker_mode(),
        MarkerVisibility::Custom
    );
    assert!(
        show_on(&mut h, &state, tab::INTERFACE, "Your Corpse"),
        "the boxes under Custom"
    );
}

/// Marker Visibility stands between Markers and Mini Map with a box for each kind of marker,
/// ticked to start, and a box's press asks for that kind to be left out.
#[test]
fn marker_visibility_has_a_box_for_each_kind_of_marker() {
    let (mut h, state) = sound_tab();
    custom_markers(&mut h, &state);
    let y_of = |h: &mut Harness, caption: &str| {
        assert!(
            show_on(h, &state, tab::INTERFACE, caption),
            "no {caption} row"
        );
        let page = &h.ui.windows.options_page;
        page.control(caption).expect("shown").y + page.scroll[tab::INTERFACE]
    };
    let mut last = y_of(&mut h, "Markers");
    for v in pyreal_horizon::ui::awareness::Visible::ALL {
        let caption = v.caption();
        let y = y_of(&mut h, caption);
        assert!(y > last, "{caption} in order");
        last = y;
    }
    assert!(y_of(&mut h, "Mini Map") > last);
    assert!(show_on(&mut h, &state, tab::INTERFACE, "Monsters"));
    let monsters =
        h.ui.windows
            .options_page
            .control("Monsters")
            .expect("Monsters");
    h.move_to(monsters.x + 10.0, monsters.y + monsters.h / 2.0);
    h.press();
    let mut out = h.frame(&state);
    h.release();
    out.settings.extend(h.frame(&state).settings);
    assert!(
        out.settings
            .iter()
            .any(|(k, v)| k == "radar-show-monsters" && v == "false"),
        "{:?}",
        out.settings
    );
}

/// A map's Markers button opens the Interface tab from any other with the Markers row at the
/// list's top and Marker Visibility under it; under Custom its boxes follow, the first on the
/// page.
#[test]
fn show_marker_options_opens_the_interface_tab_at_the_markers() {
    let (mut h, state) = sound_tab();
    let opened = |h: &mut Harness| {
        h.ui.windows.close(WindowId::Options);
        h.frame(&state);
        h.ui.windows.show_marker_options(0.0);
        h.frame(&state);
        assert!(h.ui.windows.is_open(WindowId::Options));
        let page = &h.ui.windows.options_page;
        assert_eq!(page.tab, tab::INTERFACE);
        let list = page.control("list").expect("the list");
        let markers = page.control("Markers").expect("the Markers row");
        assert!(
            markers.y >= list.y && markers.y < list.y + 34.0,
            "{markers:?} at the top of {list:?}"
        );
        let visibility = page.control("Marker Visibility").expect("its dropdown");
        assert!(visibility.y > markers.y && visibility.bottom() <= list.bottom());
        list
    };
    opened(&mut h);
    custom_markers(&mut h, &state);
    let list = opened(&mut h);
    let first = pyreal_horizon::ui::awareness::Visible::ALL[0].caption();
    let r =
        h.ui.windows
            .options_page
            .control(first)
            .unwrap_or_else(|| panic!("{first}"));
    assert!(r.bottom() <= list.bottom(), "{first} shown");
    // Scrolled away, the page stays where the player puts it.
    h.ui.windows.options_page.scroll[tab::INTERFACE] = 0.0;
    h.frame(&state);
    assert_eq!(h.ui.windows.options_page.scroll[tab::INTERFACE], 0.0);
}

/// Each kind's row draws its marker before its name, in the game's colour for Classic and the
/// kind's own for Modern, and as Classic where the world turns the marker styles off.
#[test]
fn each_kind_s_row_shows_its_marker_in_the_chosen_style() {
    use pyreal_horizon::ui::awareness::{classic_look, mark_colour, Mark, RadarMarkers};
    use pyreal_plugin_api::{FeatureRule, WorldPolicy};
    let (mut h, mut state) = sound_tab();
    let colours = |h: &mut Harness, state: &GameState, style: RadarMarkers, caption: &str| {
        h.ui.options.awareness.radar_markers = style;
        h.ui.options.awareness.marker_visibility =
            Some(pyreal_horizon::ui::awareness::MarkerVisibility::Custom);
        h.ui.windows.options_page.awareness = h.ui.options.awareness;
        h.ui.windows.show_marker_options(0.0);
        h.frame(state);
        let at =
            h.ui.windows
                .options_page
                .control(&format!("{caption} marker"))
                .unwrap_or_else(|| panic!("{caption}'s marker"));
        h.list
            .quads
            .iter()
            .filter(|q| q.tex.is_none() && at.contains(q.dst.x + 0.5, q.dst.y + 0.5))
            .map(|q| q.colour)
            .collect::<Vec<_>>()
    };
    let monster = mark_colour(Mark::Monster, 0);
    let gold = classic_look(Mark::Monster).1;
    let modern = colours(&mut h, &state, RadarMarkers::Shapes, "Monsters");
    assert!(
        modern.contains(&monster) && !modern.contains(&gold),
        "{modern:x?}"
    );
    let classic = colours(&mut h, &state, RadarMarkers::Game, "Monsters");
    assert!(
        classic.contains(&gold) && !classic.contains(&monster),
        "{classic:x?}"
    );
    let portal = colours(&mut h, &state, RadarMarkers::Game, "Portals");
    assert!(
        portal.contains(&classic_look(Mark::Portal).1),
        "{portal:x?}"
    );
    let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
    policy
        .features
        .insert("radar_styles".into(), FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    let refused = colours(&mut h, &state, RadarMarkers::Shapes, "Monsters");
    assert!(refused.contains(&gold), "{refused:x?}");
    // Your Corpse shows the stone that marks it.
    let at =
        h.ui.windows
            .options_page
            .control("Your Corpse marker")
            .expect("Your Corpse's marker");
    assert!(h
        .list
        .quads
        .iter()
        .any(|q| q.tex.is_some() && at.contains(q.dst.x + q.dst.w / 2.0, q.dst.y + q.dst.h / 2.0)));
}

/// Weather Sounds is a row of the Sound tab, after Ambient Sounds, and its box turns
/// `Sound.WeatherSound` off.
#[test]
fn the_sound_tab_has_weather_sounds_after_ambient_sounds() {
    use pyreal_client_contract::options::weather_sound;
    let (mut h, state) = sound_tab();
    let page = &h.ui.windows.options_page;
    let ambient = page
        .control("Ambient Sounds")
        .expect("the Ambient Sounds row");
    let weather = page
        .control(weather_sound::CAPTION)
        .expect("the Weather Sounds row");
    let interface = page
        .control("Interface Sounds")
        .expect("the Interface Sounds row");
    assert!(ambient.y < weather.y && weather.y < interface.y);
    h.move_to(weather.x + 10.0, weather.y + weather.h / 2.0);
    h.press();
    let mut out = h.frame(&state).requests;
    h.release();
    out.extend(h.frame(&state).requests);
    assert_eq!(
        sets(&out, weather_sound::WEATHER_SOUND),
        Some(PrefValue::Bool(false))
    );
}

/// Chat Alerts is a row of the Sound tab, after Interface Sounds, off by default, and its box
/// turns `Sound.ChatAlert` on.
#[test]
fn the_sound_tab_has_chat_alerts_after_interface_sounds() {
    use pyreal_client_contract::options::chat_alert_sound;
    let (mut h, state) = sound_tab();
    let page = &h.ui.windows.options_page;
    let interface = page
        .control("Interface Sounds")
        .expect("the Interface Sounds row");
    let alerts = page
        .control(chat_alert_sound::CAPTION)
        .expect("the Chat Alerts row");
    assert!(interface.y < alerts.y);
    h.move_to(alerts.x + 10.0, alerts.y + alerts.h / 2.0);
    h.press();
    let mut out = h.frame(&state).requests;
    h.release();
    out.extend(h.frame(&state).requests);
    assert_eq!(
        sets(&out, chat_alert_sound::CHAT_ALERT),
        Some(PrefValue::Bool(true))
    );
}

/// Not a claim: draws the Client page scrolled to the experimental effects, with the interface's
/// own art, as the device draws them, with the pointer over the last effect's caption, and with the
/// Quality Preset's list open, into the PNG files `PYREAL_HORIZON_SHOT` names (`<path>-page.png`,
/// `<path>-note.png` and `<path>-list.png`, and the Render Scale and Sun Shadows notes in
/// `<path>-note-scale.png` and `<path>-note-shadows.png`), for a person to look at. The quads are
/// composited in software: nearest texels, straight alpha.
#[test]
#[ignore = "an instrument: set PYREAL_HORIZON_SHOT to an output path without its extension"]
fn draw_the_effects_section_for_a_person_to_look_at() {
    use pyreal_horizon::art::Art;
    use pyreal_horizon::draw::DrawList;
    use pyreal_horizon::ui::input::InputFrame;
    use pyreal_horizon::ui::HorizonUi;
    use std::sync::Arc;
    /// Where the pointer is when the picture is taken.
    #[derive(Clone, Copy)]
    enum Pointer {
        Away,
        /// Over the last effect's caption, its note shown.
        OverNote,
        /// Over the caption of the row named, its note shown.
        OverRow(&'static str),
        /// The Quality Preset's list opened.
        ListOpen,
    }
    let Some(path) = std::env::var_os("PYREAL_HORIZON_SHOT") else {
        return;
    };
    let path = std::path::PathBuf::from(path);
    let hifi = Availability {
        built: true,
        widened: true,
        supported: true,
        rays: Some(false),
        active: true,
        failed: None,
    };
    for (suffix, pointer) in [
        ("page", Pointer::Away),
        ("note", Pointer::OverNote),
        ("note-scale", Pointer::OverRow(fidelity::SCALE_CAPTION)),
        (
            "note-shadows",
            Pointer::OverRow(fidelity::OPTIONS[0].caption),
        ),
        ("list", Pointer::ListOpen),
    ] {
        store::init();
        store::set_value(names::SHADOWS, PrefValue::Bool(true));
        store::set_value(names::AMBIENT_OCCLUSION, PrefValue::Bool(true));
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            hifi: hifi.clone(),
            graphics_adapter: Some(pyreal_client_contract::options::auto_quality::Adapter {
                name: "NVIDIA GeForce RTX 4070 Laptop GPU".into(),
                vendor: 0x10DE,
                kind: pyreal_client_contract::options::auto_quality::Kind::Discrete,
            }),
            ..GameState::default()
        };
        let art = Arc::new(Art::new(Arc::new(
            pyreal_horizon::pieces::Pieces::built_in(),
        )));
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (1920.0, 1080.0),
        };
        h.frame(&state);
        h.ui.windows.open(WindowId::Options, 0.0);
        h.ui.windows.options_page.tab = tab::GRAPHICS;
        for _ in 0..3 {
            h.frame(&state);
        }
        h.ui.windows.options_page.scroll[tab::GRAPHICS] = 1.0e6;
        for _ in 0..30 {
            h.frame(&state);
        }
        let page = &h.ui.windows.options_page;
        let list = page.control("list").expect("the page's list");
        match pointer {
            Pointer::Away => {}
            Pointer::OverNote => {
                let r = page
                    .control(fidelity::OPTIONS[fidelity::OPTIONS.len() - 1].caption)
                    .expect("the last effect's box");
                h.move_to(list.x + 120.0, r.y + r.h / 2.0);
            }
            Pointer::OverRow(caption) => {
                assert!(show(&mut h, &state, caption), "no {caption} row");
                let list = h.ui.windows.options_page.control("list").expect("list");
                let r = h.ui.windows.options_page.control(caption).expect("its box");
                h.move_to(list.x + 40.0, r.y + r.h / 2.0);
            }
            Pointer::ListOpen => {
                assert!(
                    show(&mut h, &state, fidelity::PRESET_CAPTION),
                    "no Quality Preset row"
                );
                let r =
                    h.ui.windows
                        .options_page
                        .control(fidelity::PRESET_CAPTION)
                        .expect("its box");
                h.move_to(r.x + 10.0, r.y + r.h / 2.0);
                h.press();
                h.frame(&state);
                h.release();
            }
        }
        h.frame(&state);
        let (w, hgt) = (1920usize, 1080usize);
        let mut px = vec![[24.0f32, 26.0, 30.0]; w * hgt];
        for q in &h.list.quads {
            let image = q.tex.and_then(|t| art.pixels(t));
            let mut r = q.dst;
            if let Some(c) = q.clip {
                match r.intersect(&c) {
                    Some(v) => r = v,
                    None => continue,
                }
            }
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss
            )]
            for y in (r.y.max(0.0) as usize)..(r.bottom().min(hgt as f32).max(0.0) as usize) {
                for x in (r.x.max(0.0) as usize)..(r.right().min(w as f32).max(0.0) as usize) {
                    let ca = [
                        ((q.colour >> 16) & 0xFF) as f32 / 255.0,
                        ((q.colour >> 8) & 0xFF) as f32 / 255.0,
                        (q.colour & 0xFF) as f32 / 255.0,
                        ((q.colour >> 24) & 0xFF) as f32 / 255.0,
                    ];
                    let texel = match &image {
                        Some(img) => {
                            let u = q.src.x + (x as f32 + 0.5 - q.dst.x) / q.dst.w * q.src.w;
                            let v = q.src.y + (y as f32 + 0.5 - q.dst.y) / q.dst.h * q.src.h;
                            let tx = (u.max(0.0) as u32).min(img.width() - 1);
                            let ty = (v.max(0.0) as u32).min(img.height() - 1);
                            let b = img.pixel(tx, ty);
                            [
                                f32::from(b[2]) / 255.0,
                                f32::from(b[1]) / 255.0,
                                f32::from(b[0]) / 255.0,
                                f32::from(b[3]) / 255.0,
                            ]
                        }
                        None if q.tex.is_some() => continue,
                        None => [1.0, 1.0, 1.0, 1.0],
                    };
                    let a = texel[3] * ca[3];
                    let p = &mut px[y * w + x];
                    for k in 0..3 {
                        p[k] = p[k] * (1.0 - a) + 255.0 * texel[k] * ca[k] * a;
                    }
                }
            }
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let rgb: Vec<u8> = px
            .iter()
            .flat_map(|p| p.map(|c| c.clamp(0.0, 255.0) as u8))
            .collect();
        let out = path.with_file_name(format!(
            "{}-{suffix}.png",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("horizon")
        ));
        let file = std::fs::File::create(&out).expect("the picture's file");
        #[allow(clippy::cast_possible_truncation)]
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, hgt as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .and_then(|mut wr| wr.write_image_data(&rgb))
            .expect("the picture writes");
        eprintln!("wrote {}", out.display());
    }
}

/// Light Draw Distance starts at 1.5x, and is on the page.
#[test]
fn the_light_draw_distance_starts_at_one_and_a_half_and_is_on_the_page() {
    let lights = pyreal_client_contract::options::light_distance::CAPTION;
    let (mut h, state) = client_page(READY);
    assert_eq!(
        store::inq_value(names::LIGHT_DRAW_DISTANCE),
        Some(PrefValue::Int(150))
    );
    assert!(on_the_page(&mut h, &state, lights));
}

/// Dim Unready Spells is a row of the Interface tab, ticked by default, and unticking it saves
/// the setting off.
#[test]
fn dim_unready_spells_is_an_interface_row_that_saves_its_setting() {
    let (mut h, state) = sound_tab();
    assert!(show_on(
        &mut h,
        &state,
        tab::INTERFACE,
        "Dim Unready Spells"
    ));
    assert!(h.ui.windows.options_page.spell_dimming, "on by default");
    let r =
        h.ui.windows
            .options_page
            .control("Dim Unready Spells")
            .expect("shown");
    h.move_to(r.x + 10.0, r.y + r.h / 2.0);
    h.press();
    let mut out = h.frame(&state);
    h.release();
    out.settings.extend(h.frame(&state).settings);
    assert!(
        out.settings
            .iter()
            .any(|(k, v)| k == "spell-dimming" && v == "false"),
        "{:?}",
        out.settings
    );
}

/// Waypoint Beacon stands on the Interface tab, and its list turns it off or picks either look.
#[test]
fn waypoint_beacon_is_chosen_from_off_spiral_and_pillar() {
    use pyreal_horizon::ui::panels::options::BEACON_CAPTION;
    let (mut h, state) = sound_tab();
    assert!(show_on(&mut h, &state, tab::INTERFACE, BEACON_CAPTION));
    let r =
        h.ui.windows
            .options_page
            .control(BEACON_CAPTION)
            .expect("its list");
    h.move_to(r.x + 10.0, r.y + r.h / 2.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    let menu = h.ui.windows.options_page.menu.as_ref();
    let listed = ["Off", "Spiral", "Pillar"].map(str::to_owned).to_vec();
    assert_eq!(menu.map(|m| m.names.clone()), Some(listed));
    h.ui.windows.options_page.choose_in_open_list(2);
    let out = h.frame(&state).settings;
    assert_eq!(out, [("waypoint-beacon".to_owned(), "pillar".to_owned())]);
}

/// Navigation on Character and Navigation on Radar are a box each in place of the Waypoints list,
/// and each click writes the one waypoints setting both read.
#[test]
fn navigation_on_character_and_on_radar_each_have_a_box_writing_the_waypoints_setting() {
    use pyreal_horizon::ui::panels::options::{NAV_CHARACTER_CAPTION, NAV_RADAR_CAPTION};
    let (mut h, state) = sound_tab();
    let click = |h: &mut Harness, caption: &str| {
        assert!(
            show_on(h, &state, tab::INTERFACE, caption),
            "no {caption} row"
        );
        assert!(h.ui.windows.options_page.control("Waypoints").is_none());
        let r = h.ui.windows.options_page.control(caption).expect("its box");
        h.move_to(r.x + 10.0, r.y + r.h / 2.0);
        h.press();
        let mut out = h.frame(&state).settings;
        h.release();
        out.extend(h.frame(&state).settings);
        out
    };
    let out = click(&mut h, NAV_RADAR_CAPTION);
    assert_eq!(out, [("waypoints".to_owned(), "character".to_owned())]);
    // The test keeps the settings as they were: unticking the ring from both leaves the radar.
    let out = click(&mut h, NAV_CHARACTER_CAPTION);
    assert_eq!(out, [("waypoints".to_owned(), "radar".to_owned())]);
}

/// Settings open over the sign-in screen, and no session up.
fn over_the_sign_in(options: HorizonOptions) -> (Harness, GameState) {
    let state = GameState::default();
    let mut h = Harness::new(options);
    h.ui.front_door = Some(FrontDoorView::default());
    h.frame(&state);
    h.ui.windows.open(WindowId::Options, 0.0);
    h.frame(&state);
    (h, state)
}

/// The settings with each switch the other way from its default, as the settings file has them.
fn switched() -> HorizonOptions {
    let text = HorizonOptions::default().to_text();
    let other: Vec<String> = text
        .lines()
        .map(|l| match l.split_once('=') {
            Some((key, "true")) => format!("{key}=false"),
            Some((key, "false")) => format!("{key}=true"),
            _ => l.to_owned(),
        })
        .collect();
    HorizonOptions::parse(&other.join("\n"))
}

/// The Settings window shows the settings as they stand on the sign-in screen and in explore mode,
/// as it does in the world.
#[test]
fn settings_show_as_they_stand_on_each_screen_the_window_opens_over() {
    let page = |h: &mut Harness| {
        h.ui.windows.options_page.controls.clear();
        format!("{:#?}", h.ui.windows.options_page)
    };
    store::init();
    let in_world = GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    let exploring = GameState {
        explore: Some(pyreal_client_runtime::explore::ExploreView::default()),
        ..GameState::default()
    };
    for mut options in [HorizonOptions::default(), switched()] {
        // As after a first sign-in, which gives the chat tabs their channels.
        options.chat = pyreal_horizon::ui::chat::default_tabs();
        let opened = |state: &GameState| {
            let mut h = Harness::new(options.clone());
            h.frame(state);
            h.ui.windows.open(WindowId::Options, 0.0);
            h.frame(state);
            page(&mut h)
        };
        let want = opened(&in_world);
        let (mut h, _) = over_the_sign_in(options.clone());
        assert_eq!(page(&mut h), want, "the sign-in screen");
        assert_eq!(opened(&exploring), want, "explore mode");
    }
}

/// A box on the sign-in screen turns on with one click and off with the next.
#[test]
fn boxes_turn_on_and_off_over_the_sign_in_screen() {
    store::init();
    let (mut h, state) = over_the_sign_in(HorizonOptions::default());
    for (at, caption, key) in [
        (tab::INTERFACE, PREVIEW_UPDATES_CAPTION, "preview-updates"),
        (tab::INTERFACE, RARITY_COLOURS_CAPTION, "rarity-colours"),
        (tab::INTERFACE, VENDOR_TERMS_CAPTION, "vendor-terms"),
        (
            tab::INTERFACE,
            SHOP_INVENTORY_CAPTION,
            "shop-opens-inventory",
        ),
        (tab::CAMERA, "Reverse Vertical Turning", "reverse-y"),
    ] {
        let line = |h: &Harness| {
            let text = h.ui.options.to_text();
            let value = text
                .lines()
                .find_map(|l| l.strip_prefix(&format!("{key}=")));
            value.unwrap_or_else(|| panic!("no {key}")).to_owned()
        };
        let began = line(&h);
        let other = (began != "true").to_string();
        for want in [&other, &began] {
            assert!(show_on(&mut h, &state, at, caption), "no {caption} row");
            let r = h.ui.windows.options_page.control(caption).unwrap();
            h.move_to(r.x + 10.0, r.y + r.h / 2.0);
            h.press();
            let mut out = h.frame(&state).settings;
            h.release();
            out.extend(h.frame(&state).settings);
            assert_eq!(out, [(key.to_owned(), want.clone())], "{caption}");
            // Kept as the client keeps it.
            let text = h.ui.options.to_text();
            let (old, new) = (format!("{key}={}", line(&h)), format!("{key}={want}"));
            h.ui.options = HorizonOptions::parse(&text.replace(&old, &new));
            h.frame(&state);
        }
    }
}

/// The Character tab's boxes are a character's, kept by the server: with none in the world the tab
/// has no box to click.
#[test]
fn the_character_tab_has_no_boxes_over_the_sign_in_screen() {
    use pyreal_client_contract::view::PlayerOption as P;
    let row = pyreal_client_contract::options::sheet::row_of_option(P::SalvageMultiple)
        .expect("the salvage row");
    let (mut h, state) = over_the_sign_in(HorizonOptions::default());
    h.ui.windows.character_options = vec![(
        "Interface Behavior".to_owned(),
        vec![pyreal_horizon::ui::panels::CharacterOption {
            option: P::SalvageMultiple,
            label: row.caption.to_owned(),
            help: String::new(),
            needs: row.needs,
        }],
    )];
    h.ui.windows.options_page.tab = tab::CHARACTER;
    h.frame(&state);
    assert!(h.ui.windows.options_page.control(row.caption).is_none());
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        ..state
    };
    h.frame(&state);
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = tab::CHARACTER;
    h.frame(&state);
    assert!(h.ui.windows.options_page.control(row.caption).is_some());
}
